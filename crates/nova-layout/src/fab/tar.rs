//! Putting files together into a packed tar file.

use std::io::Write;
use std::time::SystemTime;

use flate2::Compression;
use flate2::write::GzEncoder;

/// All of a tar file is made of blocks of this size.
const BLOCK: usize = 512;

/// How long the name of a file and of the folders that it is in can be.
const NAME: usize = 100;
const FOLDERS: usize = 155;

/// Puts files, by their names, into a tar file that is packed with gzip. It
/// says when they were made.
///
/// # Panics
///
/// If a name is too long: the folders in it can have up to 155 letters
/// together, and what comes after them 100.
pub fn pack_tar<C: AsRef<[u8]>>(files: &[(String, C)], made: SystemTime) -> Vec<u8> {
    let made = made.duration_since(SystemTime::UNIX_EPOCH);
    let made = made.map_or(0, |since| since.as_secs());
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    // Writing into memory does not fail.
    for (name, content) in files {
        let content = content.as_ref();
        _ = packed.write_all(&head(name, content.len(), made));
        _ = packed.write_all(content);
        let rest = content.len().next_multiple_of(BLOCK) - content.len();
        _ = packed.write_all(&[0; BLOCK][..rest]);
    }
    _ = packed.write_all(&[0; 2 * BLOCK]);
    packed.finish().unwrap_or_default()
}

/// The block before a file, which says what it is.
fn head(name: &str, size: usize, made: u64) -> [u8; BLOCK] {
    let (folders, name) = parted(name);
    let mut head = [0; BLOCK];
    let mut put = |at: usize, text: &[u8]| head[at..at + text.len()].copy_from_slice(text);
    put(0, name.as_bytes());
    // It can be read by all and changed by its owner, who is not told.
    put(100, b"0000644\0");
    put(108, b"0000000\0");
    put(116, b"0000000\0");
    put(124, format!("{size:011o}\0").as_bytes());
    put(136, format!("{made:011o}\0").as_bytes());
    // The sum of all is made with spaces where it will be.
    put(148, b"        ");
    put(156, b"0");
    put(257, b"ustar\x0000");
    put(345, folders.as_bytes());
    let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    head
}

/// The folders of a name, if it is too long to be in one piece, and the rest.
fn parted(name: &str) -> (&str, &str) {
    if name.len() <= NAME {
        return ("", name);
    }
    let places = name.match_indices('/').map(|(at, _)| at);
    let fits = |at: &usize| *at <= FOLDERS && name.len() - at - 1 <= NAME;
    let at = { places }.find(fits);
    let at = at.expect("no name is so long");
    (&name[..at], &name[at + 1..])
}
