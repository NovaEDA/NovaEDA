//! The tables of parts in the window: what is written about them, and the bill
//! of materials.

mod common;

use common::TempDir;
use common::window::{
    Window, button, click_at, g, is_dialog_open, press, project, retype, screen, shows,
};
use eframe::egui::{Event, Key, Role};
use egui_kittest::kittest::Queryable;
use nova_core::{BomLayout, Fields, Id, MAKER, PART_NUMBER, PlacedSymbol};
use nova_schematic::Editor;

const R: &str = "std/Passive/R";
const C: &str = "std/Passive/C";

fn editor(window: &mut Window) -> &mut Editor {
    window.state_mut().editor_mut().unwrap()
}

/// `R1` and `R2` of 1k, `R3` of 2k and `C1` of 1u.
fn design(dir: &TempDir) -> (Window, [Id; 4]) {
    let mut window = project(dir);
    let drawn = editor(&mut window);
    let mut place = |lib: &str, x: i64, value: &str| {
        let id = drawn.place_symbol(lib, g(x, 0), 0, false).unwrap();
        drawn.set_value(id, value).unwrap();
        id
    };
    let ids = [
        place(R, 0, "1k"),
        place(R, 10, "1k"),
        place(R, 20, "2k"),
        place(C, 30, "1u"),
    ];
    drawn.select([]);
    window.run();
    press(&mut window, Key::Home);
    (window, ids)
}

fn symbol(window: &mut Window, id: Id) -> &PlacedSymbol {
    &editor(window).project().schematic.symbols[&id]
}

fn fields<const N: usize>(fields: [(&str, &str); N]) -> Fields {
    let fields = fields.map(|(name, text)| (name.to_string(), text.to_string()));
    fields.into()
}

fn steps(window: &mut Window) -> usize {
    editor(window).history().undo_names().count()
}

fn open(window: &mut Window, menu: &str, entry: &str) {
    button(window, menu);
    button(window, entry);
    assert!(is_dialog_open(window));
}

fn text(window: &Window, label: &str) -> String {
    let field = window.get_by_role_and_label(Role::TextInput, label);
    field.value().unwrap_or_default()
}

fn has_field(window: &Window, label: &str) -> bool {
    let field = window.query_by_role_and_label(Role::TextInput, label);
    field.is_some()
}

fn check(window: &mut Window, label: &str) {
    window.get_by_role_and_label(Role::CheckBox, label).click();
    window.run();
}

#[test]
fn parts_are_written_about_in_a_table() {
    let dir = TempDir::new();
    let (mut window, [first, second, third, capacitor]) = design(&dir);
    let before = steps(&mut window);
    open(&mut window, "Design", "Table of parts…");
    // Those that are alike share a line.
    assert!(shows(&window, "R1 R2"));
    let values = ["Value 1", "Value 2", "Value 3"].map(|label| text(&window, label));
    assert_eq!(values, ["1u", "1k", "2k"]);
    assert!(!has_field(&window, "Value 4"));

    retype(&mut window, "Part number 2", "RC0603-1K");
    // Enter goes on with the line below.
    press(&mut window, Key::Enter);
    window.event(Event::Text("RC0603-2K".into()));
    window.run();
    assert_eq!(text(&window, "Part number 3"), "RC0603-2K");
    retype(&mut window, "Value 3", "2.2k");
    assert_eq!(steps(&mut window), before, "nothing is done before OK");
    // One key does not throw all of that away.
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    assert!(is_dialog_open(&window));

    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    assert_eq!(steps(&mut window), before + 1);
    for id in [first, second] {
        let wanted = fields([(PART_NUMBER, "RC0603-1K")]);
        assert_eq!(symbol(&mut window, id).fields, wanted);
    }
    assert_eq!(symbol(&mut window, third).value, "2.2k");
    assert!(symbol(&mut window, capacitor).fields.is_empty());

    // Nothing was typed, so there is nothing to lose or to do.
    open(&mut window, "Design", "Table of parts…");
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    open(&mut window, "Design", "Table of parts…");
    button(&mut window, "OK");
    assert_eq!(steps(&mut window), before + 1);
}

#[test]
fn the_table_gets_more_columns_and_fewer_lines() {
    let dir = TempDir::new();
    let (mut window, [first, second, ..]) = design(&dir);
    editor(&mut window)
        .set_fields(first, fields([("Tolerance", "5%")]))
        .unwrap();
    open(&mut window, "Design", "Table of parts…");
    // They are not the same in this.
    assert_eq!(text(&window, "Tolerance 2"), "");
    check(&mut window, "Parts that are alike on one line");
    assert_eq!(text(&window, "Tolerance 2"), "5%");
    assert_eq!(text(&window, "Tolerance 3"), "");
    assert!(has_field(&window, "Value 4"));

    retype(&mut window, "New property", "Value");
    button(&mut window, "Add");
    assert!(shows(&window, "A property cannot be called \"Value\""));
    retype(&mut window, "New property", "Stock");
    button(&mut window, "Add");
    // It has the cursor.
    window.event(Event::Text("12".into()));
    window.run();
    assert_eq!(text(&window, "Stock 1"), "12");

    retype(&mut window, "Filter", "r2");
    assert!(has_field(&window, "Value 1") && !has_field(&window, "Value 2"));
    retype(&mut window, "Stock 1", "7");
    retype(&mut window, "Filter", "no such part");
    assert!(shows(&window, "There are no such parts"));
    button(&mut window, "OK");
    let wanted = fields([("Stock", "7")]);
    assert_eq!(symbol(&mut window, second).fields, wanted);
}

#[test]
fn cells_of_a_spreadsheet_are_pasted() {
    let dir = TempDir::new();
    let (mut window, [first, _, third, capacitor]) = design(&dir);
    open(&mut window, "Design", "Table of parts…");
    let cell = |window: &Window, label: &str| {
        window.get_by_role_and_label(Role::TextInput, label).focus();
    };
    cell(&window, "Manufacturer 1");
    window.run();
    let pasted = "Acme\tC-1\r\nBest\tR-1\r\nBest\tR-2\t too much\r\nmore\r\n";
    window.event(Event::Paste(pasted.into()));
    window.run();
    // One text is put into the field that has the cursor.
    cell(&window, "Value 1");
    window.run();
    window.event(Event::Paste("0".into()));
    window.run();
    button(&mut window, "OK");
    let of = |window: &mut Window, id| symbol(window, id).fields.clone();
    let line = |maker, number| fields([(MAKER, maker), (PART_NUMBER, number)]);
    assert_eq!(of(&mut window, capacitor), line("Acme", "C-1"));
    assert_eq!(of(&mut window, first), line("Best", "R-1"));
    assert_eq!(of(&mut window, third), line("Best", "R-2"));
    assert!(symbol(&mut window, capacitor).value.contains('0'));
}

#[test]
fn one_part_is_written_about_in_its_own_popup() {
    let dir = TempDir::new();
    let (mut window, [first, ..]) = design(&dir);
    let at = screen(&window, g(0, 0));
    click_at(&mut window, at);
    click_at(&mut window, at);
    assert!(is_dialog_open(&window));
    retype(&mut window, "Manufacturer", "Acme");
    retype(&mut window, "New property", "Stock");
    // This is not yet for the popup as a whole.
    press(&mut window, Key::Enter);
    assert!(is_dialog_open(&window));
    retype(&mut window, "Stock", "7");
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    let wanted = fields([(MAKER, "Acme"), ("Stock", "7")]);
    assert_eq!(symbol(&mut window, first).fields, wanted);
}

#[test]
fn the_bill_of_materials_is_laid_out() {
    let dir = TempDir::new();
    let (mut window, [first, ..]) = design(&dir);
    editor(&mut window)
        .set_fields(first, fields([("Stock", "7")]))
        .unwrap();
    open(&mut window, "File", "Bill of materials…");
    assert!(shows(&window, "4 parts in 3 lines"));
    for name in ["Footprint", "Symbol", "Manufacturer", "Part number"] {
        check(&mut window, name);
    }
    check(&mut window, "Stock");
    check(&mut window, "Same in a line Stock");
    assert!(shows(&window, "4 parts in 4 lines"));
    retype(&mut window, "Title Quantity", " Count ");
    button(&mut window, "Move Quantity up");
    button(&mut window, "OK");
    let layout = editor(&mut window).project().schematic.bom.clone();
    let columns = layout.columns.iter();
    let columns: Vec<_> = columns.map(|own| (&*own.name, own.title())).collect();
    let wanted = [
        ("Quantity", "Count"),
        ("References", "References"),
        ("Value", "Value"),
        ("Stock", "Stock"),
    ];
    assert_eq!(columns, wanted);
    let common = [&BomLayout::default().group_by[..], &["Stock".into()]].concat();
    assert_eq!(layout.group_by, common);

    let file = dir.path("bom.csv");
    window.state_mut().export_bom(&file);
    let table = std::fs::read_to_string(&file).unwrap();
    let wanted = "Count,References,Value,Stock\n1,C1,1u,\n1,R1,1k,7\n1,R2,1k,\n1,R3,2k,\n";
    assert_eq!(table, wanted);

    // A file gets what is chosen in the popup, and so does the design.
    open(&mut window, "File", "Bill of materials…");
    button(&mut window, "Set back");
    let before = steps(&mut window);
    window.state_mut().export_bom(&file);
    window.run();
    assert!(!is_dialog_open(&window));
    assert_eq!(steps(&mut window), before + 1);
    let layout = &editor(&mut window).project().schematic.bom;
    assert_eq!(*layout, BomLayout::default());
    let table = std::fs::read_to_string(&file).unwrap();
    assert!(table.starts_with("References,Quantity,Value,"), "{table}");
    window
        .state_mut()
        .export_bom(&dir.path("blink/blink.nva_sch"));
    window.run();
    assert!(is_dialog_open(&window), "not over the design");
}

/// Writes pictures of the popups to look at. Does nothing unless the variable
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_tables() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let (mut window, [first, second, third, _]) = design(&dir);
    let about = |maker, stock| fields([(MAKER, maker), (PART_NUMBER, "RC-1"), ("Stock", stock)]);
    let drawn = editor(&mut window);
    drawn.set_fields(first, about("Acme", "7")).unwrap();
    drawn.set_fields(second, about("Acme", "9")).unwrap();
    drawn.set_fields(third, about("Best", "")).unwrap();
    for number in 0..40 {
        let id = drawn.place_symbol(R, g(number, 20), 0, false).unwrap();
        drawn.set_value(id, &format!("{number}k")).unwrap();
    }
    window.run();
    let picture = |window: &mut Window, name: &str| {
        let picture = window.render().unwrap();
        picture.save(folder.join(name)).unwrap();
    };
    open(&mut window, "Design", "Table of parts…");
    picture(&mut window, "parts.png");
    button(&mut window, "Cancel");
    open(&mut window, "File", "Bill of materials…");
    picture(&mut window, "bom.png");
    button(&mut window, "Cancel");
    press(&mut window, Key::Home);
    let at = screen(&window, g(0, 0));
    click_at(&mut window, at);
    click_at(&mut window, at);
    picture(&mut window, "part.png");
}
