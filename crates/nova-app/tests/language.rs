//! The language of the window, which is read from YAML.

use eframe::egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nova_app::{NovaApp, Texts, Window};

mod common;

use common::TempDir;

fn window(app: NovaApp) -> Harness<'static, NovaApp> {
    let mut window = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        .with_max_steps(20)
        .build_eframe(move |_| app);
    window.run();
    window
}

#[test]
fn the_window_is_in_english_unless_told_otherwise() {
    let window = window(NovaApp::new(None));
    window.get_by_label("File");
    window.get_by_label("New project…");
}

#[test]
fn another_language_replaces_the_texts_it_has() {
    let dir = TempDir::new();
    let yaml =
        "menu:\n  file: Datei\ntools:\n  wire: Leitung\nfiles:\n  opened: '{name} ist offen'\n";
    let mut app = NovaApp::new(None);
    app.set_language(Texts::parse(yaml).unwrap());
    app.create(&dir.path("blink"));
    assert_eq!(app.message(), "blink ist offen");
    app.open_window(Window::Schematic);

    let window = window(app);
    window.get_by_label("Datei");
    window.get_by_label("Leitung");
    // The rest stays in English.
    window.get_by_label("Edit");
    window.get_by_label("No connect");
    assert!(window.query_by_label("File").is_none());
}

#[test]
fn a_language_with_mistakes_is_refused() {
    let error = |yaml| Texts::parse(yaml).unwrap_err();
    assert_eq!(
        error("menu:\n  fiel: Datei\n"),
        "menu.fiel: there is no such text"
    );
    assert_eq!(error("menu:\n  file: 5\n"), "menu.file: not a text");
    assert_eq!(error("menu: Datei\n"), "menu: not a group of texts");
    assert_eq!(error("5: x\n"), "5: there is no such text");
    assert!(error("menu: [").contains("at line"), "{}", error("menu: ["));
    assert_eq!(error("just words"), "not a file of texts");
    // What English fills in, the other language has to fill in too.
    assert_eq!(
        error("files:\n  opened: offen\n"),
        "files.opened: `{name}` is missing"
    );
}
