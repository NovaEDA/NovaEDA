//! The variants of a design in the window.

mod common;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, g, is_dialog_open, press, project, retype, right_click_at,
    screen, shows, window,
};
use eframe::egui::{Event, Key, Role};
use egui_kittest::kittest::Queryable;
use nova_app::{Export, NovaApp};
use nova_core::{
    Command, Contour, Footprint, Id, Land, Object, Part, PlacedSymbol, Point, Size, Variant,
};
use nova_parser::parser::fp_parser::save_fp;
use nova_schematic::{Editor, Layer};

const R: &str = "std/Passive/R";
const C: &str = "std/Passive/C";

fn editor(window: &mut Window) -> &mut Editor {
    window.state_mut().editor_mut().unwrap()
}

fn variant(name: &str) -> Variant {
    Variant {
        name: name.into(),
        about: String::new(),
    }
}

/// `R1` and `R2` of 1k, and the variants `Lite` and `Pro`.
fn design(dir: &TempDir) -> (Window, [Id; 2]) {
    let mut app = NovaApp::new(None);
    app.create(&dir.path("blink"));
    let pad = |number: &str, x: i64| Land {
        number: number.into(),
        at: Point { x, y: 0 },
        size: Size {
            width: 1_000_000,
            height: 1_500_000,
        },
        ..Land::default()
    };
    let chip = Footprint {
        name: "CHIP".into(),
        lands: vec![pad("1", -2_000_000), pad("2", 2_000_000)],
        ..Footprint::default()
    };
    save_fp(dir.path("blink/lib/CHIP.nva_fp"), &chip).unwrap();
    app.open(&dir.path("blink"));
    let mut window = window(app);
    let drawn = editor(&mut window);
    let ids = [0, 10].map(|x| drawn.place_symbol(R, g(x, 0), 0, false).unwrap());
    drawn.set_values(ids, "1k").unwrap();
    let variants = ["Lite", "Pro"].map(|name| (variant(name), None));
    drawn.set_variants(&variants).unwrap();
    drawn.select([]);
    window.run();
    command(&mut window, Key::Num0);
    press(&mut window, Key::Home);
    (window, ids)
}

fn symbol(window: &mut Window, id: Id) -> &PlacedSymbol {
    &editor(window).project().schematic.symbols[&id]
}

fn last_step(window: &Window) -> &str {
    let history = window.state().editor().unwrap().history();
    history.undo_names().next().unwrap()
}

fn choose(window: &mut Window, name: &str) {
    let list = window.get_by_role_and_label(Role::ComboBox, "Variant");
    list.click();
    window.run();
    // The list is below what the field shows.
    let entries = window.get_all_by_label(name);
    entries.last().unwrap().click();
    window.run();
}

fn menu(window: &mut Window, point: Point, entry: &str) {
    let at = screen(window, point);
    right_click_at(window, at);
    let entries = window.get_all_by_label_contains(entry);
    entries.last().unwrap().click();
    window.run();
}

fn names(window: &mut Window) -> Vec<(String, String)> {
    let variants = editor(window).project().schematic.variants.iter();
    variants
        .map(|variant| (variant.name.clone(), variant.about.clone()))
        .collect()
}

#[test]
fn a_value_is_typed_for_a_variant() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = design(&dir);
    let at = screen(&window, g(0, 0));
    click_at(&mut window, at);
    // What is typed is for the variant that was shown then.
    window
        .get_by_role_and_label(Role::TextInput, "Value")
        .focus();
    window.run();
    retype(&mut window, "Value", "2k");
    choose(&mut window, "Pro");
    assert_eq!(symbol(&mut window, first).value, "2k");
    assert_eq!(editor(&mut window).variant(), Some("Pro"));
    retype(&mut window, "Value", "10k");
    press(&mut window, Key::Enter);
    assert_eq!(last_step(&window), "Change value of R1 in Pro");
    assert_eq!(symbol(&mut window, first).value, "2k");
    choose(&mut window, "Main design");
    assert_eq!(editor(&mut window).variant(), None);
    let value = window.get_by_role_and_label(Role::TextInput, "Value");
    assert_eq!(value.value().as_deref(), Some("2k"));
}

#[test]
fn parts_are_left_out_and_fitted_again() {
    let dir = TempDir::new();
    let (mut window, [first, second]) = design(&dir);
    menu(&mut window, g(0, 0), "Do not fit");
    assert!(symbol(&mut window, first).build.is_left_out);
    menu(&mut window, g(0, 0), "Fit on the board");
    assert!(!symbol(&mut window, first).build.is_left_out);

    choose(&mut window, "Lite");
    press(&mut window, Key::Escape);
    command(&mut window, Key::A);
    window
        .get_by_role_and_label(Role::CheckBox, "Fitted")
        .click();
    window.run();
    assert_eq!(last_step(&window), "Leave out 2 parts in Lite");
    for id in [first, second] {
        assert!(symbol(&mut window, id).build.is_left_out_in(Some("Lite")));
    }

    // In the popup about one of them.
    let at = screen(&window, g(0, 0));
    click_at(&mut window, at);
    click_at(&mut window, at);
    assert!(is_dialog_open(&window));
    let fitted = window.get_all_by_role_and_label(Role::CheckBox, "Fitted");
    fitted.last().unwrap().click();
    window.run();
    let steps = editor(&mut window).history().undo_names().count();
    button(&mut window, "OK");
    assert_eq!(last_step(&window), "Fit R1 in Lite");
    let after = editor(&mut window).history().undo_names().count();
    assert_eq!(after, steps + 1, "nothing else is changed");
}

#[test]
fn another_symbol_is_chosen_for_a_variant() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = design(&dir);
    choose(&mut window, "Pro");
    menu(&mut window, g(0, 0), "Change symbol…");
    assert!(shows(&window, "Choose a symbol"));
    // The search has the cursor.
    window.event(Event::Text(C.into()));
    window.run();
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    assert_eq!(last_step(&window), "Change symbol of R1 in Pro");
    assert_eq!(symbol(&mut window, first).lib.as_deref(), Some(R));
    let shown = &editor(&mut window).page().symbols[&first];
    assert_eq!(shown.lib.as_deref(), Some(C));
}

#[test]
fn variants_are_made_and_renamed_in_a_popup() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    assert!(
        window
            .query_by_role_and_label(Role::ComboBox, "Variant")
            .is_none()
    );
    let part = editor(&mut window)
        .place_symbol(R, g(0, 0), 0, false)
        .unwrap();
    let open = |window: &mut Window| {
        button(window, "Design");
        button(window, "Variants…");
        assert!(is_dialog_open(window));
    };
    open(&mut window);
    button(&mut window, "New variant");
    // It needs a name.
    button(&mut window, "OK");
    assert!(shows(&window, "must not be empty"));
    retype(&mut window, "Name 1", "Lite");
    retype(&mut window, "Description 1", "Without the radio");
    press(&mut window, Key::Enter);
    let lite = ("Lite".to_string(), "Without the radio".to_string());
    assert_eq!(names(&mut window), [lite]);

    choose(&mut window, "Lite");
    editor(&mut window).set_fitted([part], false).unwrap();
    open(&mut window);
    button(&mut window, "Copy Lite");
    retype(&mut window, "Name 2", "Lite");
    button(&mut window, "OK");
    assert!(shows(&window, "another variant is called"));
    retype(&mut window, "Name 2", "Pro");
    retype(&mut window, "Name 1", "Small");
    button(&mut window, "Move Pro up");
    button(&mut window, "OK");
    let named = names(&mut window);
    assert_eq!([&*named[0].0, &*named[1].0], ["Pro", "Small"]);
    // The shown one is still shown, and the copy leaves out the same.
    assert_eq!(editor(&mut window).variant(), Some("Small"));
    let build = symbol(&mut window, part).build.clone();
    assert!(build.is_left_out_in(Some("Pro")) && build.is_left_out_in(Some("Small")));

    open(&mut window);
    button(&mut window, "Remove Small");
    press(&mut window, Key::Escape);
    assert_eq!(names(&mut window).len(), 2);
    open(&mut window);
    button(&mut window, "Remove Small");
    button(&mut window, "OK");
    assert_eq!(names(&mut window).len(), 1);
    assert_eq!(editor(&mut window).variant(), None);
    command(&mut window, Key::Z);
    assert_eq!(names(&mut window).len(), 2);
}

/// Puts the two parts on a board of 40 by 40 millimeters.
fn lay_out(window: &mut Window, ids: [Id; 2]) {
    let mm = |x: i64, y: i64| Point {
        x: x * 1_000_000,
        y: y * 1_000_000,
    };
    let part = |number: usize| {
        let part = Part {
            symbol: Some(ids[number]),
            footprint: Some("CHIP".into()),
            reference: format!("R{}", number + 1),
            at: mm(10 + 20 * number as i64, 20),
            ..Part::default()
        };
        Command::Add(Id::from_u128(number as u128 + 1), Object::Part(part))
    };
    let outline = Contour::rectangle(mm(0, 0), mm(40, 40));
    let commands = vec![Command::SetOutline(Some(outline)), part(0), part(1)];
    editor(window).execute("Lay out", commands).unwrap();
    window.run();
}

#[test]
fn files_are_made_of_the_shown_variant() {
    let dir = TempDir::new();
    let (mut window, [first, second]) = design(&dir);
    lay_out(&mut window, [first, second]);
    let app: &mut NovaApp = window.state_mut();
    let drawn = app.editor_mut().unwrap();
    drawn.set_variant(Some("Lite"));
    drawn.set_fitted([second], false).unwrap();
    drawn.set_value(first, "47k").unwrap();
    let folder = dir.path("out");
    app.export_fabrication(&folder, false);
    let files = std::fs::read_dir(&folder).unwrap();
    let files = files.map(|file| file.unwrap().path());
    let tables: Vec<String> = files
        .filter(|path| path.extension().is_some_and(|end| end == "csv"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    assert_eq!(tables.len(), 2, "{}", app.message());
    for table in tables {
        assert!(table.contains("R1") && table.contains("47k"), "{table}");
        assert!(!table.contains("R2"), "{table}");
    }
    let pdf = dir.path("a.pdf");
    app.export(Export::Pdf, &pdf);
    let text = String::from_utf8_lossy(&std::fs::read(&pdf).unwrap()).into_owned();
    assert!(text.contains("47k"));

    window.run();
    button(&mut window, "File");
    button(&mut window, "Export fabrication files…");
    assert!(shows(&window, "Variant Lite"));
}

/// Writes pictures of the window to look at. Does nothing unless the variable
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_variants() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let (mut window, [first, second]) = design(&dir);
    let sheet = editor(&mut window).new_sheet("Radio", |_| false).unwrap();
    let block = editor(&mut window).add_block("Radio", sheet, g(0, 10), g(10, 18));
    lay_out(&mut window, [first, second]);
    let drawn = editor(&mut window);
    drawn.set_variant(Some("Lite"));
    drawn.set_fitted([second, block.unwrap()], false).unwrap();
    drawn.set_value(first, "47k").unwrap();
    let crosses = drawn.drawing().items.iter();
    let crosses = crosses.filter(|item| item.layer == Layer::LeftOut);
    assert_eq!(crosses.count(), 4);
    drawn.select([second]);
    window.run();
    press(&mut window, Key::Home);
    let picture = |window: &mut Window, name: &str| {
        let picture = window.render().unwrap();
        picture.save(folder.join(name)).unwrap();
    };
    picture(&mut window, "variants-sheet.png");
    button(&mut window, "Design");
    button(&mut window, "Variants…");
    picture(&mut window, "variants-popup.png");
    press(&mut window, Key::Escape);
    button(&mut window, "Show board");
    press(&mut window, Key::Home);
    picture(&mut window, "variants-board.png");
}
