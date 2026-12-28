//! Loading the standard library from where it is published.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::TempDir;
use common::server::Server;
use common::window::{Window, button, press, shows, window};
use eframe::egui::{Key, Vec2};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_app::Window as View;
use nova_app::library::{Depot, Halt, Phase};
use nova_parser::parser::shelf::{Shelf, loaded_folder};

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
/// How high the line at the bottom of the window is at least.
const STATUS: f32 = 20.0;

const PART: &str = "R_0603/Resistor/0603";

const FILES: [(&str, &str); 4] = [
    ("NOTICE.txt", "where they are from"),
    ("std/Resistor/SMD/R_0603.nva_mod", MODULES),
    ("std/Resistor/SMD/r_0603.step", "ISO-10303-21;"),
    ("std/Resistor/SMD/run.sh", "echo no part"),
];

fn depot(dir: &TempDir, server: &Server) -> Depot {
    Depot {
        data: dir.path("data"),
        source: server.address.clone(),
    }
}

fn load(depot: &Depot) -> Result<PathBuf, Halt> {
    depot.load().unwrap().end()
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

fn as_is(note: String) -> String {
    note
}

#[test]
fn the_newest_library_is_loaded_once() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    server.publish("2026.12.27-1", &FILES, as_is);
    let folder = load(&depot).unwrap();
    assert_eq!(depot.version().as_deref(), Some("2026.12.27-1"));
    assert_eq!(loaded_folder(&depot.data), Some(folder.clone()));
    let shelf = Shelf::open(&folder);
    assert!(shelf.symbol(PART).is_some());
    // The model is beside it, but nothing that is no part.
    let parts = folder.join("Resistor/SMD");
    assert_eq!(names(&parts), ["R_0603.nva_mod", "r_0603.step"]);
    assert!(folder.with_file_name("NOTICE.txt").is_file());
    let loads = dir.path("data/library");
    assert_eq!(names(&loads), ["current", "lock", "parts-2026.12.27-1"]);

    // It is not loaded again, and a newer one takes its place.
    assert_eq!(load(&depot).as_ref(), Ok(&folder));
    let packed = |path: &String| path.ends_with(".zst");
    assert_eq!(server.asked().iter().filter(|path| packed(path)).count(), 1);
    server.publish("2026.12.28-2", &FILES[1..2], as_is);
    load(&depot).unwrap();
    assert_eq!(depot.version().as_deref(), Some("2026.12.28-2"));
    // The other one can still be in use until this is asked for.
    assert!(folder.is_dir());
    fs::write(loads.join("mine.txt"), "").unwrap();
    depot.tidy();
    let left = ["current", "lock", "mine.txt", "parts-2026.12.28-2"];
    assert_eq!(names(&loads), left);
}

#[test]
fn what_did_not_arrive_well_is_not_used() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    server.publish("1", &FILES, as_is);
    load(&depot).unwrap();
    let failure = |what: &str| {
        let Err(Halt::Failed(message)) = load(&depot) else {
            panic!("{what} was loaded");
        };
        // The one that was there stays.
        assert_eq!(depot.version().as_deref(), Some("1"), "{what}");
        let left = names(&dir.path("data/library"));
        assert_eq!(left, ["current", "lock", "parts-1"], "{what}");
        message
    };

    server.publish("2", &FILES, |note| {
        note.replace(r#""sha256": ""#, r#""sha256": "0"#)
    });
    assert!(failure("another hash").contains("did not arrive"));
    server.publish("2", &FILES, |note| {
        note.replace(r#""size": "#, r#""size": 1"#)
    });
    assert!(failure("another size").contains("did not arrive"));
    server.publish("2", &FILES, |note| {
        note.replace(r#""files": 4"#, r#""files": 3"#)
    });
    assert!(failure("more files").contains("larger than it should be"));
    server.publish("2", &FILES, |note| {
        note.replace(r#""files": 4"#, r#""files": 5"#)
    });
    assert!(failure("fewer files").contains("is missing"));
    server.publish("2", &FILES[..1], as_is);
    assert!(failure("no parts").contains("no parts"));
    server.publish("../2", &FILES, as_is);
    assert!(failure("a path for a version").contains("is no version"));
    server.publish("2", &FILES, |_| "nothing".into());
    failure("no description");
}

#[test]
fn nothing_is_unpacked_outside_of_the_folder() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    let header = |path: &str, kind: tar::EntryType, size: u64| {
        let mut header = tar::Header::new_gnu();
        // Written as it is, as the checked way takes no such paths.
        header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_entry_type(kind);
        header.set_size(size);
        header.set_mode(0o644);
        header
    };
    for path in ["../out.txt", "/out.txt", "std/../../out.txt", "std/a:b.txt"] {
        let mut archive = tar::Builder::new(Vec::new());
        let mut header = header(path, tar::EntryType::Regular, 2);
        header.set_cksum();
        archive.append(&header, "no".as_bytes()).unwrap();
        server.publish_archive("1", &archive.into_inner().unwrap(), (1, 2), as_is);
        let Err(Halt::Failed(message)) = load(&depot) else {
            panic!("{path} was unpacked");
        };
        assert!(message.contains("is no file of a library"), "{message}");
    }
    let mut archive = tar::Builder::new(Vec::new());
    let mut link = header("std/link.txt", tar::EntryType::Symlink, 0);
    link.set_link_name("/etc").unwrap();
    link.set_cksum();
    archive.append(&link, [].as_slice()).unwrap();
    server.publish_archive("1", &archive.into_inner().unwrap(), (1, 0), as_is);
    let Err(Halt::Failed(message)) = load(&depot) else {
        panic!("a link was unpacked");
    };
    assert!(message.contains("more than files"), "{message}");
    assert_eq!(names(&dir.path("")), ["data"]);
    assert_eq!(names(&dir.path("data/library")), ["lock"]);
}

#[test]
fn long_names_are_read_up_to_a_limit() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    // As git writes them.
    let archive = |name: &str| {
        let mut archive = tar::Builder::new(Vec::new());
        let path = format!("std/{name}.nva_mod");
        let said = [("path", path.as_bytes())];
        archive.append_pax_extensions(said).unwrap();
        let mut header = tar::Header::new_ustar();
        header.set_size(MODULES.len() as u64);
        header.set_mode(0o644);
        header.set_path("cut.data").unwrap();
        header.set_cksum();
        archive.append(&header, MODULES.as_bytes()).unwrap();
        archive.into_inner().unwrap()
    };
    let name = "R".repeat(120);
    server.publish_archive("1", &archive(&name), (1, MODULES.len()), as_is);
    let folder = load(&depot).unwrap();
    assert_eq!(names(&folder), [format!("{name}.nva_mod")]);

    server.publish_archive("2", &archive(&"R".repeat(5000)), (1, MODULES.len()), as_is);
    let Err(Halt::Failed(message)) = load(&depot) else {
        panic!("a name of any length was read");
    };
    assert!(message.contains("a name is too long"), "{message}");
}

#[test]
fn a_load_can_be_stopped_and_only_one_goes_on() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    server.publish("1", &FILES, as_is);
    server.hold(true);
    let first = depot.load().unwrap();
    while !matches!(first.seen(), (Phase::Loading, done) if done > 0.0) {
        std::thread::sleep(Duration::from_millis(5));
    }
    // The others wait for it, and can be stopped while they do.
    let (second, third) = (depot.load().unwrap(), depot.load().unwrap());
    std::thread::sleep(Duration::from_millis(100));
    assert!(!second.is_done() && !third.is_done());
    assert_eq!(server.asked().len(), 2);
    third.stop();
    assert_eq!(third.end(), Err(Halt::Stopped));

    first.stop();
    server.hold(false);
    assert_eq!(first.end(), Err(Halt::Stopped));
    let folder = second.end().unwrap();
    assert_eq!(loaded_folder(&depot.data), Some(folder));
    let left = names(&dir.path("data/library"));
    assert_eq!(left, ["current", "lock", "parts-1"]);
}

#[test]
fn it_is_said_that_nothing_is_published() {
    let (dir, server) = (TempDir::new(), Server::new());
    let Err(Halt::Failed(message)) = load(&depot(&dir, &server)) else {
        panic!("something was loaded");
    };
    assert!(message.contains("404"), "{message}");
}

#[test]
fn the_start_window_offers_the_library() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    server.publish("2026.12.27-1", &FILES, as_is);
    let mut window = start(&dir, &depot);
    assert!(shows(&window, "More than 37,000 parts"));
    // Nothing is asked before the user wants it.
    assert!(server.asked().is_empty());
    server.hold(true);
    window.get_by_label("Download").click();
    wait(&mut window, "Downloading…");
    window.get_by_label("Cancel").click();
    window.step();
    server.hold(false);
    wait(&mut window, "Download");
    window.get_by_label("Download").click();
    wait(&mut window, "Version 2026.12.27-1 is on this computer.");

    // Its parts can be used at once.
    window.state_mut().create(&dir.path("blink"));
    window.state_mut().open_window(View::Schematic);
    window.run();
    press(&mut window, Key::P);
    assert!(shows(&window, "Standard library"));
    press(&mut window, Key::Escape);
    window.state_mut().open_window(View::Start);
    window.run();
    button(&mut window, "Look for a newer one");
    wait(
        &mut window,
        "Version 2026.12.27-1 is on this computer. It is the newest one.",
    );
    button(&mut window, "Hide");
    assert!(!shows(&window, "Parts library"));

    // It is not offered any more, but can be asked for.
    let mut window = start(&dir, &depot);
    assert!(!shows(&window, "Parts library"));
    button(&mut window, "File");
    button(&mut window, "Parts library…");
    assert!(shows(&window, "Version 2026.12.27-1 is on this computer."));
}

#[test]
fn the_library_is_not_offered_again_to_who_did_not_want_it() {
    let (dir, server) = (TempDir::new(), Server::new());
    let depot = depot(&dir, &server);
    let mut window = start(&dir, &depot);
    // Nothing is published.
    window.get_by_label("Download").click();
    wait(&mut window, "The parts library could not be downloaded");
    assert!(shows(&window, "404"));
    // The panel gets as high as what it says, also if that takes more lines.
    window.set_size(Vec2::new(640.0, 400.0));
    window.run();
    let bottom = window.get_by_label("Not now").rect().bottom();
    assert!(bottom < 400.0 - STATUS, "{bottom}");
    button(&mut window, "Not now");
    assert!(!shows(&window, "Parts library"));
    let window = start(&dir, &depot);
    assert!(!shows(&window, "Parts library"));
    assert!(
        dir.read("config/settings.yaml")
            .contains("without_library: true")
    );
}

/// The window to start from, of a program that keeps its settings.
fn start(dir: &TempDir, depot: &Depot) -> Window {
    let mut app = NovaApp::new(Some(dir.path("config")));
    app.use_depot(depot.clone());
    window(app)
}

/// Goes on until the window shows a text.
fn wait(window: &mut Window, text: &str) {
    for _ in 0..1000 {
        window.step();
        if window.query_by_label(text).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{text} is not shown");
}
