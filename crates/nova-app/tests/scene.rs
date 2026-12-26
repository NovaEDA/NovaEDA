//! The board in three dimensions.

mod common;

use common::TempDir;
use common::window::{Window, button, drag, is_dialog_open, press, project, shows, window};
use eframe::egui::{Key, Modifiers, Role, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{
    Command, Contour, Drawing, Footprint, Id, Ink, InkShape, Land, Layer, Object, Part, Plane,
    Point, Side, Size, Text, Track, Via,
};
use nova_parser::parser::fp_parser::save_fp;

const MM: i64 = 1_000_000;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

/// A pyramid of 4 by 2 millimeters that is 3 millimeters high.
const PYRAMID: &str = "solid pyramid
facet normal 0 0 0 outer loop vertex -2 -1 0 vertex 2 -1 0 vertex 0 0 3 endloop endfacet
facet normal 0 0 0 outer loop vertex 2 -1 0 vertex 2 1 0 vertex 0 0 3 endloop endfacet
facet normal 0 0 0 outer loop vertex 2 1 0 vertex -2 1 0 vertex 0 0 3 endloop endfacet
facet normal 0 0 0 outer loop vertex -2 1 0 vertex -2 -1 0 vertex 0 0 3 endloop endfacet
endsolid pyramid
";

/// A sheet of 4 by 2 millimeters, and a face on a surface that cannot be shown.
const SHEET: &str = "ISO-10303-21;
DATA;
#1=CARTESIAN_POINT('',(-2.,-1.,1.));
#2=CARTESIAN_POINT('',(2.,-1.,1.));
#3=CARTESIAN_POINT('',(2.,1.,1.));
#4=CARTESIAN_POINT('',(-2.,1.,1.));
#5=POLY_LOOP('',(#1,#2,#3,#4));
#6=FACE_OUTER_BOUND('',#5,.T.);
#7=AXIS2_PLACEMENT_3D('',#1,$,$);
#8=PLANE('',#7);
#9=ADVANCED_FACE('',(#6),#8,.T.);
#10=OFFSET_SURFACE('',#8,1.,.F.);
#11=ADVANCED_FACE('',(#6),#10,.T.);
#12=OPEN_SHELL('',(#9,#11));
#13=SHELL_BASED_SURFACE_MODEL('',(#12));
#14=MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',(#13),$);
ENDSEC;
END-ISO-10303-21;
";

/// The program with a board of 40 by 30 millimeters, on which there is a part
/// for each of `solids`, the models that their footprints name.
fn design(dir: &TempDir, solids: &[Option<&str>]) -> NovaApp {
    let mut app = NovaApp::new(None);
    app.create(&dir.path("blink"));
    let land = |number: &str, x| Land {
        number: number.into(),
        at: mm(x, 0),
        size: Size {
            width: MM,
            height: MM,
        },
        ..Land::default()
    };
    let mut commands = vec![Command::SetOutline(Some(Contour::rectangle(
        mm(0, 0),
        mm(40, 30),
    )))];
    for (number, solid) in (1..).zip(solids) {
        let name = format!("CHIP{number}");
        let footprint = Footprint {
            name: name.clone(),
            lands: vec![land("1", -2), land("2", 2)],
            solid: solid.map(str::to_string),
            ..Footprint::default()
        };
        save_fp(dir.path(&format!("blink/lib/{name}.nva_fp")), &footprint).unwrap();
        let part = Part {
            footprint: Some(name),
            reference: format!("R{number}"),
            at: mm(8 * number, 10),
            ..Part::default()
        };
        let id = Id::from_u128(number as u128);
        commands.push(Command::Add(id, Object::Part(part)));
    }
    let track = Track {
        from: mm(5, 20),
        to: mm(30, 20),
        width: MM,
        layer: Layer::Top,
        net: Some("A".into()),
    };
    let via = Via {
        at: mm(30, 20),
        size: 2 * MM,
        drill: MM,
        net: Some("A".into()),
        ..Via::default()
    };
    let text = Text {
        at: mm(20, 26),
        text: "NOVA".into(),
        size: 3 * MM,
        ..Text::default()
    };
    let drawing = Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            shape: InkShape::Text(text),
            width: MM / 3,
        },
    };
    commands.extend([
        Command::Add(Id::from_u128(101), Object::Track(track)),
        Command::Add(Id::from_u128(102), Object::Via(via)),
        Command::Add(Id::from_u128(103), Object::Drawing(drawing)),
    ]);
    app.open(&dir.path("blink"));
    let editor = app.editor_mut().expect("the project opens");
    editor.execute("Lay out", commands).unwrap();
    app
}

fn show(window: &mut Window) {
    button(window, "View");
    // The keys are written beside the name.
    window.get_by_label_contains("3D view").click();
    window.run();
}

fn is_shown(window: &Window) -> bool {
    window
        .query_by_role_and_label(Role::Canvas, "3D view")
        .is_some()
}

#[test]
fn the_board_is_shown_in_front_of_the_design_until_it_is_closed() {
    let dir = TempDir::new();
    let mut window = window(design(&dir, &[None, None]));
    show(&mut window);
    assert!(is_shown(&window));
    assert!(shows(&window, "40 × 30 × 1.6 mm"));
    assert!(shows(&window, "shown as boxes: 2"));
    // There is nothing to draw with in this window, which is no reason to end.
    for name in ["Back", "Front", "Tilted", "Fit"] {
        button(&mut window, name);
    }
    window
        .get_by_role_and_label(Role::CheckBox, "Parts")
        .click();
    window.run();
    let canvas = window.get_by_role_and_label(Role::Canvas, "3D view");
    let middle = canvas.rect().center();
    drag(&mut window, middle, middle + Vec2::new(80.0, 30.0));

    // The design is out of reach.
    press(&mut window, Key::Delete);
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.run();
    let parts = |window: &Window| {
        let editor = window.state().editor().unwrap();
        editor.project().board.parts.len()
    };
    assert_eq!(parts(&window), 2);
    assert!(window.query_by_label("Edit").is_none());

    // It is looked at in the window of the board.
    button(&mut window, "Close");
    assert!(!is_shown(&window));
    assert!(shows(&window, "Show schematic"));
    assert!(!is_dialog_open(&window));
}

#[test]
fn a_key_shows_it_and_goes_back_to_where_it_was_asked() {
    let dir = TempDir::new();
    let mut window = window(design(&dir, &[None]));
    button(&mut window, "Show board");
    for is_there in [true, false, true] {
        window.key_press_modifiers(Modifiers::ALT, Key::Num3);
        window.run();
        assert_eq!(is_shown(&window), is_there);
    }
    button(&mut window, "Close");
    assert!(shows(&window, "Show schematic"));
}

#[test]
fn a_design_without_a_board_has_nothing_to_show() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    show(&mut window);
    assert!(is_shown(&window));
    assert!(shows(&window, "There is nothing on the board yet"));
}

#[test]
fn models_are_read_from_beside_the_footprints() {
    let dir = TempDir::new();
    let solids = [
        Some("models/pyramid.stl"),
        Some("models/missing.stl"),
        Some("models/broken.wrl"),
        Some("models/chip.iges"),
        Some("models"),
        None,
        Some("models/sheet.step"),
        // This is a file that there is already.
        Some("models/../models/pyramid.stl"),
    ];
    let app = design(&dir, &solids);
    dir.write("blink/lib/models/pyramid.stl", PYRAMID);
    dir.write("blink/lib/models/broken.wrl", "Shape {");
    dir.write("blink/lib/models/sheet.step", SHEET);
    let mut window = window(app);
    show(&mut window);
    assert!(shows(&window, "shown as boxes: 5"));
    assert!(!shows(&window, "pyramid.stl"));
    for problem in [
        "models/missing.stl: ",
        "models/broken.wrl: ",
        "models/chip.iges: models in the format `iges` cannot be shown yet",
        "models/sheet.step: faces that cannot be shown: 1",
    ] {
        assert!(shows(&window, problem), "{problem}");
    }
}

#[test]
fn a_model_with_the_name_of_the_footprint_is_shown() {
    let dir = TempDir::new();
    let mut app = design(&dir, &[None, None]);
    assert!(app.save(), "{}", app.message());
    dir.write("blink/lib/CHIP2.stl", PYRAMID);
    app.open(&dir.path("blink"));
    let mut window = window(app);
    show(&mut window);
    assert!(shows(&window, "shown as boxes: 1"));
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder. The project that `NOVA_BOARD` names is in some too.
#[test]
fn pictures_of_the_board() {
    let variable = |name| std::env::var_os(name).map(std::path::PathBuf::from);
    let Some(folder) = variable("NOVA_PICTURES") else {
        return;
    };
    let dir = TempDir::new();
    let app = design(&dir, &[Some("pyramid.stl"), None, Some("sheet.step")]);
    dir.write("blink/lib/pyramid.stl", PYRAMID);
    dir.write("blink/lib/sheet.step", SHEET);
    let look = |mut app: NovaApp, name: &str| {
        app.open_window(nova_app::Window::Schematic);
        let mut window: Window = Harness::builder()
            .with_size(Vec2::new(1280.0, 800.0))
            .with_max_steps(20)
            .with_step_dt(0.01)
            .wgpu()
            .build_eframe(move |_| app);
        window.run();
        let save = |window: &mut Window, view: &str| {
            let picture = window.render().expect("a picture");
            let name = format!("scene-{name}-{view}.png");
            picture.save(folder.join(name)).unwrap();
        };
        button(&mut window, "View");
        save(&mut window, "menu");
        window.get_by_label_contains("3D view").click();
        window.run();
        save(&mut window, "tilted");
        for view in ["Front", "Back"] {
            button(&mut window, view);
            save(&mut window, &view.to_lowercase());
        }
        let canvas = window.get_by_role_and_label(Role::Canvas, "3D view");
        let middle = canvas.rect().center();
        drag(&mut window, middle, middle + Vec2::new(150.0, -120.0));
        window
            .get_by_role_and_label(Role::CheckBox, "Parts")
            .click();
        window.run();
        save(&mut window, "turned");
        // What was drawn with is given back, and made anew.
        button(&mut window, "Close");
        show(&mut window);
        window.set_size(Vec2::new(900.0, 700.0));
        window.run();
        save(&mut window, "again");
    };
    look(app, "small");
    if let Some(board) = variable("NOVA_BOARD") {
        let mut app = NovaApp::new(None);
        app.open(&board);
        look(app, "real");
    }
}
