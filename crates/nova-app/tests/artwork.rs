//! Drawings of other programs that are put on a board or a sheet.

mod common;

use common::TempDir;
use common::window::{Window, button, is_dialog_open, press, project, retype, shows};
use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use nova_core::{Board, Plane, Schematic, Side};

const MM: i64 = 1_000_000;

/// A ring of 20 millimeters with a bar in it.
const LOGO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20">
<path fill-rule="evenodd" d="M10 0A10 10 0 1 1 9.99 0ZM10 2A8 8 0 1 0 10.01 2Z"/>
<rect x="5" y="8" width="10" height="4"/>
</svg>"#;

/// A plate of 60 by 40 millimeters with a hole, and a line on another layer.
fn plate() -> String {
    let line = |layer: &str, from: (i64, i64), to: (i64, i64)| {
        let (x, y) = from;
        let (to_x, to_y) = to;
        format!("0\nLINE\n8\n{layer}\n10\n{x}\n20\n{y}\n11\n{to_x}\n21\n{to_y}\n")
    };
    let corners = [(0, 0), (60, 0), (60, 40), (0, 40), (0, 0)];
    let edge = corners
        .windows(2)
        .map(|ends| line("EDGE", ends[0], ends[1]));
    let edge: String = edge.collect();
    let hole = "0\nCIRCLE\n8\nEDGE\n10\n10\n20\n10\n40\n2\n";
    let axis = line("AXIS", (-20, 20), (80, 20));
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{edge}{hole}{axis}0\nENDSEC\n0\nEOF\n"
    )
}

fn board(window: &Window) -> &Board {
    &window.state().editor().unwrap().project().board
}

fn schematic(window: &Window) -> &Schematic {
    &window.state().editor().unwrap().project().schematic
}

fn bring_in(window: &mut Window, dir: &TempDir, name: &str) {
    window.state_mut().bring_in(&dir.path(name));
    window.run();
}

fn choose(window: &mut Window, list: &str, entry: &str) {
    let list = window.get_by_role_and_label(Role::ComboBox, list);
    list.click();
    window.run();
    button(window, entry);
}

fn save_picture(window: &mut Window, name: &str) {
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        let picture = window.render().unwrap();
        let path = std::path::Path::new(&folder).join(name);
        picture.save(path).unwrap();
    }
}

#[test]
fn a_logo_is_printed_on_the_back_in_the_size_that_was_typed() {
    let dir = TempDir::new();
    dir.write("logo.svg", LOGO);
    let mut window = project(&dir);
    button(&mut window, "Show board");
    bring_in(&mut window, &dir, "logo.svg");
    assert!(shows(&window, "Place logo"));
    assert!(shows(&window, "20.00 mm x 20.00 mm"));
    choose(&mut window, "As", "Print on the back");
    retype(&mut window, "Width", "10");
    assert!(shows(&window, "10.00 mm x 10.00 mm"));
    choose(&mut window, "Where", "Top left at");
    retype(&mut window, "x", "5");
    retype(&mut window, "y", "7");
    save_picture(&mut window, "logo-dialog.png");
    button(&mut window, "Place");
    assert!(!is_dialog_open(&window));

    let drawings: Vec<_> = board(&window).drawings.values().collect();
    assert_eq!(drawings.len(), 2);
    let planes = drawings.iter().map(|drawing| drawing.plane);
    assert!(
        planes
            .into_iter()
            .all(|plane| plane == Plane::Ink(Side::Bottom))
    );
    let names = board(&window).groups.values().map(|group| &*group.name);
    assert_eq!(names.collect::<Vec<_>>(), ["logo"]);
    let editor = window.state().board_editor().unwrap();
    assert_eq!(editor.selection().len(), 2);
    let areas = editor.selection().iter();
    let areas = areas.filter_map(|item| editor.scene().area_of(*item));
    let (from, to) = areas.fold(((i64::MAX, i64::MAX), (0, 0)), |(from, to), area| {
        (
            (area.from.x.min(from.0), area.from.y.min(from.1)),
            (area.to.x.max(to.0), area.to.y.max(to.1)),
        )
    });
    let is_near = |value: i64, wanted: i64| (value - wanted * MM).abs() < MM / 20;
    assert!(is_near(from.0, 5) && is_near(from.1, 7), "{from:?}");
    assert!(is_near(to.0, 15) && is_near(to.1, 17), "{to:?}");
    save_picture(&mut window, "logo.png");

    // It is one step.
    assert!(window.state_mut().editor_mut().unwrap().undo());
    window.run();
    assert!(board(&window).drawings.is_empty() && board(&window).groups.is_empty());
}

#[test]
fn a_board_is_cut_along_a_drawing() {
    let dir = TempDir::new();
    dir.write("plate.dxf", &plate());
    let mut window = project(&dir);
    button(&mut window, "Show board");
    bring_in(&mut window, &dir, "plate.dxf");
    choose(&mut window, "As", "Outline of the board");
    assert!(shows(&window, "It takes the place of the outline"));
    // The line of the other layer does not close, which is said.
    button(&mut window, "Place");
    assert!(is_dialog_open(&window) && board(&window).outline.is_none());
    save_picture(&mut window, "plate-error.png");
    assert!(shows(&window, "do not close"));
    button(&mut window, "AXIS");
    assert!(!shows(&window, "do not close"));
    assert!(shows(&window, "60.00 mm x 40.00 mm"));
    choose(&mut window, "Where", "Top left at");
    button(&mut window, "Place");
    assert!(!is_dialog_open(&window));

    let outline = board(&window).outline.as_ref().unwrap();
    let points = outline.points();
    let sides = |of: fn(&nova_core::Point) -> i64| {
        let values = points.iter().map(of);
        (values.clone().min().unwrap(), values.max().unwrap())
    };
    assert_eq!(sides(|point| point.x), (0, 60 * MM));
    assert_eq!(sides(|point| point.y), (0, 40 * MM));
    assert_eq!(board(&window).cuts.len(), 1);
    save_picture(&mut window, "plate.png");
}

#[test]
fn a_logo_is_put_on_a_sheet() {
    let dir = TempDir::new();
    dir.write("logo.svg", LOGO);
    dir.write("broken.svg", "<svg><path");
    let mut window = project(&dir);
    bring_in(&mut window, &dir, "logo.svg");
    // A sheet has only one place to draw on.
    let list = window.query_by_role_and_label(Role::ComboBox, "As");
    assert!(list.is_none());
    retype(&mut window, "Width", "0");
    button(&mut window, "Place");
    assert!(shows(&window, "the width has to be more than zero"));
    retype(&mut window, "Width", "30");
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    assert_eq!(schematic(&window).sketches.len(), 2);
    assert_eq!(schematic(&window).groups.len(), 1);
    save_picture(&mut window, "logo-sheet.png");

    // Nothing is placed if the popup is given up or the file cannot be read.
    bring_in(&mut window, &dir, "logo.svg");
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    bring_in(&mut window, &dir, "broken.svg");
    assert!(shows(&window, "broken.svg"));
    assert_eq!(schematic(&window).sketches.len(), 2);
}
