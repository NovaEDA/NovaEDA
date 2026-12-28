//! A small server on this computer, in the place of the one that the standard
//! library is published on.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// What is published, and what was asked for.
#[derive(Default)]
struct Shelves {
    files: HashMap<String, Vec<u8>>,
    asked: Vec<String>,
    /// Whether answers stop in the middle until this is taken back.
    is_held: bool,
}

pub struct Server {
    pub address: String,
    shelves: Arc<(Mutex<Shelves>, Condvar)>,
}

impl Server {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/releases", listener.local_addr().unwrap());
        let shelves = Arc::new((Mutex::default(), Condvar::new()));
        let shared = Arc::clone(&shelves);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || answer(stream, &shared));
            }
        });
        Server { address, shelves }
    }

    /// Publishes `files` as the newest release, with what is said about them
    /// changed by `change`.
    pub fn publish(
        &self,
        version: &str,
        files: &[(&str, &str)],
        change: impl Fn(String) -> String,
    ) {
        let mut archive = tar::Builder::new(Vec::new());
        for (path, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            archive
                .append_data(&mut header, path, text.as_bytes())
                .unwrap();
        }
        let unpacked = files.iter().map(|(_, text)| text.len()).sum();
        let archive = archive.into_inner().unwrap();
        self.publish_archive(version, &archive, (files.len(), unpacked), change);
    }

    /// Publishes a tar file with so many files and bytes in it.
    pub fn publish_archive(
        &self,
        version: &str,
        archive: &[u8],
        (files, unpacked): (usize, usize),
        change: impl Fn(String) -> String,
    ) {
        let packed = zstd::encode_all(archive, 3).unwrap();
        let hash = Sha256::digest(&packed);
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        let size = packed.len();
        let note = format!(
            r#"{{"version": "{version}", "size": {size}, "sha256": "{hash}", "files": {files}, "unpacked": {unpacked}}}"#
        );
        let mut shelves = self.shelves.0.lock().unwrap();
        let path = "/releases/latest/download/library.json".to_string();
        shelves.files.insert(path, change(note).into_bytes());
        let path = format!("/releases/download/{version}/library.tar.zst");
        shelves.files.insert(path, packed);
    }

    /// Has answers stop in the middle, or go on.
    pub fn hold(&self, is_held: bool) {
        self.shelves.0.lock().unwrap().is_held = is_held;
        self.shelves.1.notify_all();
    }

    pub fn asked(&self) -> Vec<String> {
        self.shelves.0.lock().unwrap().asked.clone()
    }
}

fn answer(mut stream: TcpStream, (shelves, changed): &(Mutex<Shelves>, Condvar)) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let first = lines.next().and_then(Result::ok).unwrap_or_default();
    // The rest of the question ends with an empty line.
    while lines
        .next()
        .and_then(Result::ok)
        .is_some_and(|line| !line.is_empty())
    {}
    let path = first.split(' ').nth(1).unwrap_or_default().to_string();
    let file = {
        let mut shelves = shelves.lock().unwrap();
        shelves.asked.push(path.clone());
        shelves.files.get(&path).cloned()
    };
    let (status, body) = match file {
        Some(file) => ("200 OK", file),
        None => ("404 Not Found", Vec::new()),
    };
    let size = body.len();
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
    let (start, rest) = body.split_at(size / 2);
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(start).and_then(|()| stream.flush());
    if path.ends_with(".zst") {
        let held = shelves.lock().unwrap();
        let time = Duration::from_secs(20);
        let is_held = |shelves: &mut Shelves| shelves.is_held;
        drop(changed.wait_timeout_while(held, time, is_held).unwrap());
    }
    let _ = stream.write_all(rest);
}
