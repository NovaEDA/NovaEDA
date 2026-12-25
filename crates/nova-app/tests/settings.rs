//! What the user can choose for the window, and that it is still so in the
//! next one.

mod common;

use std::path::PathBuf;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, g, is_dialog_open, press, retype, right_click_at, screen,
    shows, window,
};
use eframe::egui::{Key, Modifiers, Role, Theme};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_layout::RouteMode;
use nova_schematic::Tool;

/// A window with a project called `blink`, and with what is kept in `config`.
fn project(dir: &TempDir) -> Window {
    let mut app = NovaApp::new(Some(config(dir)));
    let folder = dir.path("blink");
    match folder.exists() {
        true => app.open(&folder),
        false => app.create(&folder),
    }
    assert!(app.editor().is_some(), "{}", app.message());
    window(app)
}

fn config(dir: &TempDir) -> PathBuf {
    dir.path("config")
}

/// What is in the file.
fn kept(dir: &TempDir) -> String {
    std::fs::read_to_string(config(dir).join("settings.yaml")).unwrap_or_default()
}

fn keep(dir: &TempDir, text: &str) {
    std::fs::create_dir_all(config(dir)).unwrap();
    std::fs::write(config(dir).join("settings.yaml"), text).unwrap();
}

fn tool(window: &Window) -> Tool {
    window.state().editor().unwrap().tool().clone()
}

/// Chooses `name` in the list called `list`.
fn choose(window: &mut Window, list: &str, name: &str) {
    (window.get_by_role_and_label(Role::ComboBox, list)).click();
    window.run();
    button(window, name);
}

/// Lists only the keys of what has `text` in its name.
fn search(window: &mut Window, text: &str) {
    retype(window, "Search", text);
}

/// Gives what is shown as `row` another key.
fn give(window: &mut Window, row: &str, key: Key) {
    button(window, row);
    press(window, key);
}

#[test]
fn what_is_chosen_is_so_in_the_next_window() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    command(&mut window, Key::Comma);
    assert!(is_dialog_open(&window));
    choose(&mut window, "Theme", "Dark");
    choose(&mut window, "Grid", "0.05 mm");
    choose(&mut window, "Keep a copy of changes every", "10 minutes");
    button(&mut window, "Tracks follow parts that are moved");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    assert_eq!(window.ctx.theme(), Theme::Dark);
    let text = kept(&dir);
    for part in [
        "theme: dark",
        "grid: 0.05mm",
        "autosave_minutes: 10",
        "tracks_follow: false",
    ] {
        assert!(text.contains(part), "{part} in\n{text}");
    }
    drop(window);

    let mut window = project(&dir);
    assert_eq!(window.ctx.theme(), Theme::Dark);
    button(&mut window, "Show board");
    let editor = window.state().board_editor().unwrap();
    assert_eq!(editor.grid(), 50_000);
    assert!(!editor.is_trailing());
}

#[test]
fn a_board_that_is_open_follows_the_settings() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Show board");
    assert!(window.state().board_editor().unwrap().is_trailing());
    command(&mut window, Key::Comma);
    button(&mut window, "Tracks follow parts that are moved");
    button(&mut window, "OK");
    assert!(!window.state().board_editor().unwrap().is_trailing());
}

#[test]
fn what_tracks_do_with_others_is_kept() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Show board");
    button(&mut window, "Route");
    choose(&mut window, "In its way", "Push");
    assert_eq!(kept(&dir), "in_the_way: push\n");
    drop(window);

    let mut window = project(&dir);
    button(&mut window, "Show board");
    let mode = |window: &Window| window.state().board_editor().unwrap().mode();
    assert_eq!(mode(&window), RouteMode::Push);
    command(&mut window, Key::Comma);
    choose(&mut window, "What is in the way of a track", "Stop");
    button(&mut window, "OK");
    assert_eq!(mode(&window), RouteMode::Stop);
}

#[test]
fn what_is_given_up_changes_nothing() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let before = window.ctx.theme();
    command(&mut window, Key::Comma);
    choose(
        &mut window,
        "Theme",
        if before == Theme::Dark {
            "Light"
        } else {
            "Dark"
        },
    );
    button(&mut window, "Cancel");
    assert_eq!(window.ctx.theme(), before);
    assert_eq!(kept(&dir), "");
}

#[test]
fn every_key_is_listed_with_what_it_does() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::F1);
    assert!(is_dialog_open(&window));
    for row in ["Wire: W", "Rotate: R", "Route: X", "Add hole: H"] {
        window.get_by_label(row);
    }
    // Only what fits what is typed.
    search(&mut window, "wire");
    window.get_by_label("Wire: W");
    assert!(window.query_by_label("Rotate: R").is_none());
}

#[test]
fn a_key_can_be_changed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::F1);
    search(&mut window, "wire");
    give(&mut window, "Wire: W", Key::H);
    window.get_by_label("Wire: H");
    button(&mut window, "OK");
    press(&mut window, Key::W);
    assert_eq!(tool(&window), Tool::Select);
    press(&mut window, Key::H);
    assert_eq!(tool(&window), Tool::Wire { from: None });
    assert!(kept(&dir).contains("wire:\n  - H"), "{}", kept(&dir));
    drop(window);

    let mut window = project(&dir);
    press(&mut window, Key::H);
    assert_eq!(tool(&window), Tool::Wire { from: None });
    press(&mut window, Key::Escape);
    press(&mut window, Key::F1);
    search(&mut window, "wire");
    button(&mut window, "Reset Wire");
    window.get_by_label("Wire: W");
    button(&mut window, "OK");
    assert_eq!(kept(&dir), "");
}

#[test]
fn a_key_that_is_taken_goes_over() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::F1);
    search(&mut window, "wire");
    give(&mut window, "Wire: W", Key::L);
    assert!(shows(&window, "That was the key of Label"));
    search(&mut window, "label");
    window.get_by_label("Label: none");
    search(&mut window, "wire");
    // The way out of everything stays what it is, and gives up here too.
    give(&mut window, "Wire: L", Key::Escape);
    assert!(is_dialog_open(&window));
    window.get_by_label("Wire: L");
    button(&mut window, "Reset all");
    window.get_by_label("Wire: W");
    search(&mut window, "label");
    window.get_by_label("Label: L");
}

#[test]
fn a_key_with_others_held_is_not_the_one_without() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::F1);
    search(&mut window, "wire");
    button(&mut window, "Wire: W");
    window.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::R);
    window.run();
    button(&mut window, "OK");
    press(&mut window, Key::R);
    assert_eq!(tool(&window), Tool::Select);
    window.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::R);
    window.run();
    assert_eq!(tool(&window), Tool::Wire { from: None });
}

#[test]
fn menus_show_the_keys_that_there_are() {
    let dir = TempDir::new();
    keep(&dir, "keys:\n  measure: [F7]\n");
    let mut window = project(&dir);
    let at = screen(&window, g(3, 3));
    right_click_at(&mut window, at);
    window.get_by_label_contains("F7");
}

#[test]
fn colors_are_listed_and_can_be_reset() {
    let dir = TempDir::new();
    keep(&dir, "colors:\n  front: '#102030'\n");
    let mut window = project(&dir);
    command(&mut window, Key::Comma);
    button(&mut window, "Colors");
    button(&mut window, "Dark sheet");
    button(&mut window, "Reset Top");
    assert!(window.query_by_label("Reset Top").is_none());
    button(&mut window, "OK");
    assert_eq!(kept(&dir).trim(), "dark_sheet: true");
}

#[test]
fn a_file_that_is_wrong_is_said_and_kept() {
    let dir = TempDir::new();
    keep(&dir, "theme: purple\n");
    let mut app = NovaApp::new(Some(config(&dir)));
    assert!(app.message().contains("settings.yaml"), "{}", app.message());
    app.create(&dir.path("blink"));
    let mut window = window(app);
    let at = screen(&window, g(0, 0));
    click_at(&mut window, at);
    assert_eq!(kept(&dir), "theme: purple\n");
}

/// Writes pictures of the settings to look at, if `NOVA_PICTURES` names a
/// folder for them.
#[test]
fn pictures_of_the_settings() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    keep(
        &dir,
        "theme: dark\ndark_sheet: true\ncolors: {front: '#ff8020'}\n",
    );
    let mut window = project(&dir);
    let editor = window.state_mut().editor_mut().unwrap();
    for (lib, at) in [("std/Power/Battery", g(-12, 4)), ("std/Diode/LED", g(8, 8))] {
        editor.place_symbol(lib, at, 0, false).unwrap();
    }
    editor.add_wire(g(-12, -7), g(8, -7)).unwrap();
    editor
        .add_label("OUT", nova_core::LabelKind::Signal, g(-2, -7))
        .unwrap();
    window.run();
    write(&mut window, "dark_sheet.png");
    command(&mut window, Key::Comma);
    write(&mut window, "settings.png");
    button(&mut window, "Colors");
    write(&mut window, "settings_colors.png");
    button(&mut window, "Shortcuts");
    write(&mut window, "settings_keys.png");
}
