//! A schematic of several sheets in the window.

mod common;

use common::TempDir;
use common::window::{
    Window, button, command, g, press, project, retype, right_click_at, screen, shows,
};
use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{FIRST_SHEET, Id, LabelKind};
use nova_schematic::Editor;

const R: &str = "std/Passive/R";

fn editor(window: &mut Window) -> &mut Editor {
    window.state_mut().editor_mut().unwrap()
}

fn titles(window: &Window) -> Vec<&str> {
    let sheets = &window.state().editor().unwrap().project().schematic.sheets;
    sheets.iter().map(|sheet| sheet.title()).collect()
}

fn shown(window: &Window) -> &str {
    let editor = window.state().editor().unwrap();
    let schematic = &editor.project().schematic;
    schematic.sheet(editor.sheet()).unwrap().title()
}

/// The tab of a sheet, below the drawing.
fn tab<'a>(window: &'a Window, name: &'a str) -> egui_kittest::Node<'a> {
    window.get_by_role_and_label(Role::Button, name)
}

fn go_to(window: &mut Window, name: &str) {
    tab(window, name).click();
    window.run();
}

fn add_sheet(window: &mut Window, name: &str) {
    button(window, "New sheet");
    retype(window, "Name", name);
    button(window, "Create");
}

/// Two sheets with a part each, of which the second one is shown.
fn two_sheets(dir: &TempDir) -> (Window, [Id; 2]) {
    let mut window = project(dir);
    let first = editor(&mut window).place_symbol(R, g(0, 0), 0, false);
    window.run();
    add_sheet(&mut window, "Supply");
    let second = editor(&mut window).place_symbol(R, g(10, 5), 0, false);
    window.run();
    (window, [first.unwrap(), second.unwrap()])
}

#[test]
fn sheets_are_added_and_gone_to_by_their_tabs() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    assert_eq!(titles(&window), ["blink", "Supply"]);
    assert_eq!(shown(&window), "Supply");
    go_to(&mut window, "blink");
    assert_eq!(shown(&window), "blink");
    press(&mut window, Key::PageDown);
    assert_eq!(shown(&window), "Supply");
    // The next one after the last is the first.
    press(&mut window, Key::PageDown);
    assert_eq!(shown(&window), "blink");
    press(&mut window, Key::PageUp);
    assert_eq!(shown(&window), "Supply");

    // A name that is taken is said, and the question stays.
    button(&mut window, "New sheet");
    retype(&mut window, "Name", "supply");
    button(&mut window, "Create");
    assert!(shows(&window, "another sheet is called"));
    button(&mut window, "Cancel");
    assert_eq!(titles(&window).len(), 2);
}

#[test]
fn each_sheet_is_seen_as_it_was_left() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    command(&mut window, Key::Plus);
    command(&mut window, Key::Plus);
    let left = screen(&window, g(10, 5));
    let beside = screen(&window, g(11, 5));
    go_to(&mut window, "blink");
    assert_ne!(
        screen(&window, g(11, 5)) - screen(&window, g(10, 5)),
        beside - left
    );
    go_to(&mut window, "Supply");
    assert_eq!(screen(&window, g(10, 5)), left);
    assert_eq!(screen(&window, g(11, 5)), beside);
}

#[test]
fn the_menu_of_a_tab_changes_the_sheet() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    add_sheet(&mut window, "Audio");
    let menu = |window: &mut Window, tab_name: &str, entry: &str| {
        let at = tab(window, tab_name).rect().center();
        right_click_at(window, at);
        button(window, entry);
    };
    menu(&mut window, "Audio", "Move left");
    assert_eq!(titles(&window), ["blink", "Audio", "Supply"]);
    menu(&mut window, "Audio", "Move right");
    assert_eq!(titles(&window), ["blink", "Supply", "Audio"]);
    menu(&mut window, "Audio", "Rename sheet…");
    retype(&mut window, "Name", "Sound");
    button(&mut window, "OK");
    assert_eq!(titles(&window), ["blink", "Supply", "Sound"]);
    menu(&mut window, "Supply", "Delete sheet");
    assert_eq!(titles(&window), ["blink", "Sound"]);
    // It says where what was on it can still be found.
    assert!(
        window.state().message().contains("Undo"),
        "{}",
        window.state().message()
    );
    command(&mut window, Key::Z);
    assert_eq!(titles(&window), ["blink", "Supply", "Sound"]);
}

#[test]
fn what_is_found_is_shown_on_its_sheet() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = two_sheets(&dir);
    command(&mut window, Key::F);
    retype(&mut window, "Look for", "R1");
    window.run();
    // The line says which sheet it is on.
    assert!(shows(&window, "blink"));
    press(&mut window, Key::Enter);
    assert_eq!(shown(&window), "blink");
    let editor = window.state().editor().unwrap();
    assert_eq!(*editor.selection(), [first].into());
    let at = screen(&window, g(0, 0));
    assert!(
        at.x > 110.0 && at.x < 1000.0 && at.y > 60.0 && at.y < 760.0,
        "{at}"
    );
}

#[test]
fn a_problem_is_shown_on_its_sheet() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    button(&mut window, "Check");
    let problem = window
        .get_all_by_label_contains("R1: pin 1")
        .next()
        .unwrap();
    problem.click();
    window.run();
    assert_eq!(shown(&window), "blink");
}

#[test]
fn a_part_on_the_board_leads_to_the_sheet_of_its_symbol() {
    let dir = TempDir::new();
    let (mut window, [first, second]) = two_sheets(&dir);
    command(&mut window, Key::B);
    command(&mut window, Key::F);
    // Only what is on the board is found there, which is empty.
    press(&mut window, Key::Escape);
    let project = editor(&mut window).project().clone();
    let part = |symbol: Id| nova_core::Part {
        symbol: Some(symbol),
        reference: project.schematic.symbols[&symbol].reference.clone(),
        at: g(0, 0),
        ..nova_core::Part::default()
    };
    let ids = [Id::from_u128(1), Id::from_u128(2)];
    let commands = vec![
        nova_core::Command::Add(ids[0], nova_core::Object::Part(part(first))),
        nova_core::Command::Add(ids[1], nova_core::Object::Part(part(second))),
    ];
    editor(&mut window).execute("Put parts", commands).unwrap();
    window.run();
    command(&mut window, Key::F);
    retype(&mut window, "Look for", "R1");
    window.run();
    press(&mut window, Key::Enter);
    press(&mut window, Key::Escape);
    window.run();
    assert_eq!(shown(&window), "blink");
}

#[test]
fn what_is_selected_goes_to_another_sheet_by_its_menu() {
    let dir = TempDir::new();
    let (mut window, [_, second]) = two_sheets(&dir);
    editor(&mut window).select([second]);
    window.run();
    let at = screen(&window, g(10, 5));
    right_click_at(&mut window, at);
    button(&mut window, "Move to sheet");
    let entries: Vec<_> = window.get_all_by_label("blink").collect();
    entries.last().unwrap().click();
    drop(entries);
    window.run();
    assert_eq!(shown(&window), "blink");
    let schematic = &editor(&mut window).project().schematic;
    assert_eq!(schematic.symbols[&second].sheet, FIRST_SHEET);
}

#[test]
fn a_global_label_has_a_tool_and_a_kind() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Global label");
    retype(&mut window, "Net name", "BUS");
    let at = screen(&window, g(5, 5));
    common::window::click_at(&mut window, at);
    let label = |window: &mut Window| {
        let labels = &editor(window).project().schematic.labels;
        labels.iter().next().map(|(id, label)| (*id, label.kind))
    };
    let (id, kind) = label(&mut window).unwrap();
    assert_eq!(kind, LabelKind::Global);
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    editor(&mut window).select([id]);
    window.run();
    window
        .get_by_role_and_label(Role::RadioButton, "Signal")
        .click();
    window.run();
    assert_eq!(label(&mut window), Some((id, LabelKind::Signal)));
    window
        .get_by_role_and_label(Role::RadioButton, "Global")
        .click();
    window.run();
    assert_eq!(label(&mut window), Some((id, LabelKind::Global)));
}

#[test]
fn a_saved_project_has_a_file_for_each_sheet() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    command(&mut window, Key::S);
    let read = |name: &str| std::fs::read_to_string(dir.path(name)).unwrap();
    assert!(read("blink/sheets/Supply.nva_sch").contains(":ref \"R2\""));
    assert!(!read("blink/blink.nva_sch").contains(":ref \"R2\""));
    assert!(read("blink/blink.nva_prj").contains("./sheets/Supply.nva_sch"));
    let mut app = NovaApp::new(None);
    drop(window);
    app.open(&dir.path("blink"));
    let window = common::window::window(app);
    assert_eq!(titles(&window), ["blink", "Supply"]);
    assert_eq!(shown(&window), "blink");
}

/// Writes pictures of the window to look at. Does nothing unless the variable
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_several_sheets() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    add_sheet(&mut window, "Audio");
    let drawn = editor(&mut window);
    drawn.place_symbol(R, g(0, 0), 0, false).unwrap();
    drawn.add_wire(g(0, -3), g(6, -3)).unwrap();
    drawn
        .add_label("AUDIO_OUT", LabelKind::Global, g(6, -3))
        .unwrap();
    drawn.add_wire(g(0, 3), g(6, 3)).unwrap();
    drawn
        .add_label("LOCAL", LabelKind::Signal, g(6, 3))
        .unwrap();
    window.run();
    let at = tab(&window, "Audio").rect().center();
    right_click_at(&mut window, at);
    let picture = window.render().unwrap();
    picture.save(folder.join("sheets.png")).unwrap();
}

#[test]
fn a_sheet_is_put_on_paper_with_a_title_block() {
    let dir = TempDir::new();
    let (mut window, _) = two_sheets(&dir);
    let choose = |window: &mut Window, paper: &str| {
        window
            .get_by_role_and_label(Role::ComboBox, "Paper")
            .click();
        window.run();
        button(window, paper);
    };
    let sizes = |window: &Window| -> Vec<Option<String>> {
        let editor = window.state().editor().unwrap();
        let sheets = editor.project().schematic.sheets.iter();
        let names = sheets.map(|sheet| sheet.frame.map(|frame| frame.paper_name()));
        names.collect()
    };
    button(&mut window, "Design");
    button(&mut window, "Paper and title block…");
    choose(&mut window, "A4");
    retype(&mut window, "Title", "Motor driver");
    retype(&mut window, "Revision", "B");
    window.get_by_label("Notes").click();
    window.run();
    window.get_by_label("Notes").type_text("first");
    window.run();
    press(&mut window, Key::Enter);
    window.get_by_label("Notes").type_text("second");
    window.run();
    // Only the shown sheet, as the box for all is not set.
    window.get_by_label("For all sheets").click();
    window.run();
    window.get_by_label("Upright").click();
    window.run();
    button(&mut window, "OK");
    assert_eq!(sizes(&window), [None, Some("A4".into())]);
    let schematic = &window.state().editor().unwrap().project().schematic;
    let size = schematic.sheets[1].frame.unwrap().size;
    assert!(size.height > size.width);
    assert_eq!(schematic.heading.title, "Motor driver");
    assert_eq!(schematic.heading.revision, "B");
    assert_eq!(schematic.heading.notes, ["first", "second"]);
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        press(&mut window, Key::Home);
        let picture = window.render().unwrap();
        picture
            .save(std::path::Path::new(&folder).join("paper.png"))
            .unwrap();
    }

    // What was chosen is there again, and both sheets can get another size.
    button(&mut window, "Design");
    button(&mut window, "Paper and title block…");
    choose(&mut window, "Own size");
    retype(&mut window, "Width", "30");
    retype(&mut window, "Height", "250");
    window.get_by_label("For all sheets").click();
    window.run();
    button(&mut window, "OK");
    assert!(shows(
        &window,
        "the sides of the paper must be between 50 mm and 5 m"
    ));
    retype(&mut window, "Width", "300");
    button(&mut window, "OK");
    assert_eq!(
        sizes(&window),
        [Some("300mm x 250mm".into()), Some("300mm x 250mm".into())]
    );
    let undone = window.state_mut().editor_mut().unwrap().undo();
    assert!(undone);
    assert_eq!(sizes(&window), [None, Some("A4".into())]);
}
