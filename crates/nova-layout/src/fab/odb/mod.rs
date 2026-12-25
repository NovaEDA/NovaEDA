//! Writing all of a board into a folder of files, in the format ODB++. What is
//! in them is what the specification of version 8.1 says.

mod data;
mod features;
mod names;

use std::cmp::Reverse;
use std::fmt::Write;
use std::time::SystemTime;

use nova_core::{Align, Contour, Point, Side, Text, is_inside};

use super::levels::{
    Known, Level, copper_layer, diameter, is_core, is_there, levels, of_kind, sheet_name,
    thicknesses,
};
use super::numbers::{Micron, Mm};
use super::stamp::Stamp;
use super::{Fabrication, Form, Piece, Role, Sheet, civil_time, decimal};
use crate::letters::letters;
use crate::{Bore, Owner};
use data::{Data, Links};
use features::{Attributes, Features, Look, Symbols, ring, rings, symbol_name};
use names::legal;

/// What the board is called in its folder. A panel would be another step.
const STEP: &str = "pcb";

/// The number of the step, which that of each layer is above.
const STEP_ID: usize = 1;

/// How high the letters are.
const LETTER: i64 = 200_000;

/// A row of the list of layers.
struct Row {
    name: String,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    /// The parts on a side.
    Parts(Side),
    Level(Level),
}

/// The files, by their paths in the folder that has them all.
pub(super) fn odb(fab: &Fabrication, name: &str, made: SystemTime) -> Vec<(String, String)> {
    let job = legal(name, "board");
    let rows = rows(fab);
    let mut files: Vec<(String, String)> = Vec::new();
    let mut put = |path: String, text: String| files.push((format!("{job}/{path}"), text));
    put("matrix/matrix".to_string(), matrix(fab, &rows));
    let last = STEP_ID + rows.len();
    put("misc/info".to_string(), info(&job, made, last));
    put("fonts/standard".to_string(), font());
    let step = |file: &str| format!("steps/{STEP}/{file}");
    put(step("stephdr"), step_head());
    let whole = Micron(fab.project.board.rules.making.thickness);
    let about = format!("UNITS=MM\n.board_thickness = {whole}\n");
    put(step("attrlist"), about);
    if let Some(text) = profile(fab) {
        put(step("profile"), text);
    }

    let mut symbols = Symbols(Known::new());
    let mut links = Links::new();
    // Those that nets are on.
    let mut layers: Vec<&str> = Vec::new();
    for row in &rows {
        let of = |file: &str| step(&format!("layers/{}/{file}", row.name));
        let mut features = Features::new();
        match row.kind {
            Kind::Parts(_) => {}
            Kind::Level(Level::Gap(number)) => {
                let thickness = Mm(thicknesses(fab).1[number - 1]);
                let about = format!("UNITS=MM\n.layer_dielectric = {thickness}\n");
                put(of("attrlist"), about);
            }
            Kind::Level(Level::Sheet(sheet)) => {
                let is_copper = matches!(sheet, Sheet::Copper(_));
                let layer = is_copper.then_some(layers.len());
                if is_copper {
                    layers.push(&row.name);
                    let copper = Micron(thicknesses(fab).0);
                    let about = format!("UNITS=MM\n.copper_weight = {copper}\n");
                    put(of("attrlist"), about);
                }
                let pictures = fab.pictures.iter().filter(|own| own.sheet == sheet);
                for piece in pictures.flat_map(|picture| &picture.pieces) {
                    draw(&mut features, &mut symbols, &mut links, piece, layer);
                }
            }
            Kind::Level(Level::Holes(at, is_slot)) => {
                let layer = layers.len();
                layers.push(&row.name);
                let mut tools: Known<(i64, usize)> = Known::new();
                for bore in of_kind(&fab.drillings[at], is_slot) {
                    let first = features.count;
                    drill(&mut features, &mut symbols, &mut tools, bore);
                    if let Some(link) = links.get_mut(&bore.owner) {
                        link.at = bore.blob.middle();
                        link.hole = Some(2 * bore.blob.radius);
                        let own = first..features.count;
                        link.features
                            .extend(own.map(|number| (true, layer, number)));
                    }
                }
                if !is_slot {
                    put(of("tools"), tool_list(fab, &tools.all));
                }
            }
        }
        put(of("features"), features.text());
    }
    let data = Data::new(fab, &links);
    for row in &rows {
        if let Kind::Parts(side) = row.kind {
            let path = step(&format!("layers/{}/components", row.name));
            put(path, data.components(side));
        }
    }
    put(step("eda/data"), data.eda(&layers));
    put(step("netlists/cadnet/netlist"), data.netlist(fab, &links));
    for (number, islands) in symbols.0.all.iter().enumerate() {
        let mut features = Features::new();
        for island in islands {
            features.area(Look::default(), |text| rings(text, island));
        }
        let path = format!("symbols/{}/features", symbol_name(number));
        put(path, features.text());
    }
    files
}

/// All layers, in the order in which the format wants them.
fn rows(fab: &Fabrication) -> Vec<Row> {
    let row = |level: Level| Row {
        name: level.name(fab).to_ascii_lowercase(),
        kind: Kind::Level(level),
    };
    let parts = |side| Row {
        name: match side {
            Side::Top => "comp_+_top".to_string(),
            Side::Bottom => "comp_+_bot".to_string(),
        },
        kind: Kind::Parts(side),
    };
    let (mut holes, levels): (Vec<Level>, Vec<Level>) =
        (levels(fab).into_iter()).partition(|level| matches!(level, Level::Holes(..)));
    // From above, and there the deepest first.
    holes.sort_by_key(|level| match level {
        Level::Holes(at, is_slot) => {
            let own = &fab.drillings[*at];
            (*is_slot, own.from, Reverse(own.to), !own.is_plated)
        }
        Level::Sheet(_) | Level::Gap(_) => (false, 0, Reverse(0), false),
    });
    let (edge, levels): (Vec<Level>, Vec<Level>) = levels
        .into_iter()
        .partition(|level| *level == Level::Sheet(Sheet::Edge));
    let mut rows = vec![parts(Side::Top)];
    rows.extend(levels.into_iter().map(row));
    rows.push(parts(Side::Bottom));
    rows.extend(holes.into_iter().chain(edge).map(row));
    rows
}

/// The list of the layers.
fn matrix(fab: &Fabrication, rows: &[Row]) -> String {
    let copper = |number| {
        let sheet = Sheet::Copper(copper_layer(number, fab.layers));
        sheet_name(sheet, fab.layers).to_ascii_lowercase()
    };
    let outer = |side: Side| match side {
        Side::Top => copper(0),
        Side::Bottom => copper(fab.layers - 1),
    };
    let id = |name: &str| {
        let at = rows.iter().position(|row| row.name == name);
        STEP_ID + 1 + at.unwrap_or(0)
    };
    let mut text = format!("STEP {{\n    COL=1\n    ID={STEP_ID}\n    NAME={STEP}\n}}\n");
    for (at, row) in rows.iter().enumerate() {
        let kind = match row.kind {
            Kind::Parts(_) => "COMPONENT",
            Kind::Level(Level::Gap(_)) => "DIELECTRIC",
            Kind::Level(Level::Holes(_, false)) => "DRILL",
            Kind::Level(Level::Holes(_, true)) => "ROUT",
            Kind::Level(Level::Sheet(sheet)) => match sheet {
                Sheet::Copper(_) => "SIGNAL",
                Sheet::Mask(_) => "SOLDER_MASK",
                Sheet::Paste(_) => "SOLDER_PASTE",
                Sheet::Ink(_) => "SILK_SCREEN",
                Sheet::Edge => "DOCUMENT",
            },
        };
        let context = if kind == "DOCUMENT" { "MISC" } else { "BOARD" };
        let (mut start, mut end) = (String::new(), String::new());
        text += "LAYER {\n";
        let mut put = |name: &str, value: &dyn std::fmt::Display| {
            _ = writeln!(text, "    {name}={value}");
        };
        put("ROW", &(at + 1));
        put("CONTEXT", &context);
        put("TYPE", &kind);
        put("ID", &(STEP_ID + 1 + at));
        put("NAME", &row.name);
        // Also that of a solder mask, which shows where it is open.
        put("POLARITY", &"POSITIVE");
        match row.kind {
            Kind::Level(Level::Gap(number)) => {
                let is_core = is_core(number, fab.layers);
                let kind = if is_core { "CORE" } else { "PREPREG" };
                put("DIELECTRIC_TYPE", &kind);
                put("FORM", &"RIGID");
                if is_core {
                    put("CU_TOP", &id(&copper(number - 1)));
                    put("CU_BOTTOM", &id(&copper(number)));
                }
            }
            Kind::Level(Level::Sheet(Sheet::Copper(_))) => put("FORM", &"RIGID"),
            Kind::Level(Level::Sheet(
                Sheet::Mask(side) | Sheet::Paste(side) | Sheet::Ink(side),
            )) => put("REF", &id(&outer(side))),
            Kind::Level(Level::Holes(at, _)) => {
                let own = &fab.drillings[at];
                (start, end) = (copper(own.from), copper(own.to));
            }
            Kind::Parts(_) | Kind::Level(Level::Sheet(Sheet::Edge)) => {}
        }
        put("START_NAME", &start);
        put("END_NAME", &end);
        put("OLD_NAME", &"");
        put("ADD_TYPE", &"");
        put("COLOR", &0);
        text += "}\n";
    }
    text
}

/// What the files are of, and when they were made. Nothing is told about the
/// user.
fn info(job: &str, made: SystemTime, last: usize) -> String {
    let [year, month, day, hour, minute, second] = civil_time(made);
    let made = format!("{year:04}{month:02}{day:02}.{hour:02}{minute:02}{second:02}");
    let version = env!("CARGO_PKG_VERSION");
    let mut text = "UNITS=MM\n".to_string();
    for (name, value) in [
        ("PRODUCT_MODEL_NAME", job),
        ("ODB_VERSION_MAJOR", "8"),
        ("ODB_VERSION_MINOR", "1"),
        ("ODB_SOURCE", "Nova"),
        ("CREATION_DATE", &made),
        ("SAVE_DATE", &made),
        ("SAVE_APP", &format!("Nova {version}")),
        ("MAX_UID", &last.to_string()),
    ] {
        _ = writeln!(text, "{name}={value}");
    }
    text
}

/// Where the board is in its step, and that nothing is around it.
fn step_head() -> String {
    let mut text = "UNITS=MM\n".to_string();
    for name in [
        "X_DATUM",
        "Y_DATUM",
        "X_ORIGIN",
        "Y_ORIGIN",
        "TOP_ACTIVE",
        "BOTTOM_ACTIVE",
        "RIGHT_ACTIVE",
        "LEFT_ACTIVE",
    ] {
        _ = writeln!(text, "{name}=0");
    }
    text += "AFFECTING_BOM=\nAFFECTING_BOM_CHANGED=0\n";
    text
}

/// The edge of the board, with what is cut out of it. What is not inside of the
/// board is another one beside it.
fn profile(fab: &Fabrication) -> Option<String> {
    let board = &fab.project.board;
    board.outline.as_ref()?;
    let edges = board
        .edges()
        .map(|(_, contour)| (contour, contour.points()));
    let edges: Vec<(&Contour, Vec<Point>)> = edges.collect();
    let depth = |own: usize| {
        let start = edges[own].1.first();
        let around = edges.iter().enumerate().filter(|(other, (_, points))| {
            *other != own && start.is_some_and(|start| is_inside(*start, points))
        });
        around.count()
    };
    let mut order: Vec<(usize, usize)> = (0..edges.len()).map(|own| (depth(own), own)).collect();
    // Each area comes before the holes in it.
    order.sort_unstable();
    let mut features = Features::new();
    features.area(Look::default(), |text| {
        for (depth, own) in order {
            ring(text, edges[own].0, depth % 2 == 0);
        }
    });
    Some(features.text())
}

/// Adds what is drawn, and remembers what it belongs to if this is a layer of
/// copper.
fn draw(
    features: &mut Features,
    symbols: &mut Symbols,
    links: &mut Links,
    piece: &Piece,
    layer: Option<usize>,
) {
    if !is_there(&piece.form) {
        return;
    }
    let attributes: Attributes = match (layer.and(Some(piece.role)), &piece.form) {
        (Some(Role::Via), _) => &[(".pad_usage", Some(1))],
        (Some(Role::ThruPad), _) => &[(".pad_usage", Some(0))],
        (Some(Role::SmdPad), _) => &[(".pad_usage", Some(0)), (".smd", None)],
        (Some(Role::Track), Form::Area(_)) => &[(".tear_drop", None)],
        _ => &[],
    };
    let look = Look {
        is_clear: piece.is_clear,
        attributes,
        ..Look::default()
    };
    let first = features.count;
    features.add(&piece.form, look, symbols);
    if let (Some(layer), Some(owner)) = (layer, piece.owner) {
        let link = links.entry(owner).or_default();
        if let (Form::Flash(blob), true) = (&piece.form, link.features.is_empty()) {
            link.at = Stamp::new(blob).at;
        }
        link.net = link.net.or(piece.net);
        let own = first..features.count;
        (link.features).extend(own.map(|number| (false, layer, number)));
    }
}

/// How the inside of a hole is made, by the place in the list that the format
/// has for it.
fn inside(bore: &Bore) -> usize {
    match bore.owner {
        Owner::Via(_) => 2,
        _ if bore.is_plated => 0,
        _ => 1,
    }
}

/// Adds a hole or a slot, and the tool that it needs.
fn drill(
    features: &mut Features,
    symbols: &mut Symbols,
    tools: &mut Known<(i64, usize)>,
    bore: &Bore,
) {
    let inside = inside(bore);
    if let Some(width) = diameter(bore) {
        let look = Look {
            tool: tools.number((width, inside)) + 1,
            attributes: match inside {
                0 => &[(".drill", Some(0))],
                1 => &[(".drill", Some(1))],
                _ => &[(".drill", Some(2))],
            },
            ..Look::default()
        };
        features.stamp(&Stamp::new(&bore.blob), look, symbols);
        return;
    }
    let look = Look {
        attributes: match bore.is_plated {
            true => &[(".drill", Some(0)), (".rout_plated", None)],
            false => &[(".drill", Some(1))],
        },
        ..Look::default()
    };
    let way = Form::Line {
        points: bore.blob.core.clone(),
        width: 2 * bore.blob.radius,
    };
    features.add(&way, look, symbols);
}

/// The tools of a layer, each with its width and what its holes are like.
fn tool_list(fab: &Fabrication, tools: &[(i64, usize)]) -> String {
    let whole = Mm(fab.project.board.rules.making.thickness);
    let mut text = format!("UNITS=MM\nTHICKNESS={whole}\nUSER_PARAMS=\n");
    for (at, (width, inside)) in tools.iter().enumerate() {
        let kind = ["PLATED", "NON_PLATED", "VIA"][*inside];
        let width = Micron(*width);
        _ = writeln!(text, "TOOLS {{\n    NUM={}\n    TYPE={kind}", at + 1);
        text += "    TYPE2=STANDARD\n    MIN_TOL=0\n    MAX_TOL=0\n    BIT=\n";
        _ = writeln!(text, "    FINISH_SIZE={width}\n    DRILL_SIZE={width}\n}}");
    }
    text
}

/// The letters that texts are written with. There has to be a file of them,
/// though all texts of the board are drawn as lines.
fn font() -> String {
    let size = |length: i64| decimal(length, 6);
    let mut text = String::new();
    for (name, length) in [("XSIZE", LETTER), ("YSIZE", LETTER), ("OFFSET", 0)] {
        _ = writeln!(text, "{name} {}", size(length));
    }
    for letter in '!'..='~' {
        _ = writeln!(text, "CHAR {letter}");
        let own = letters(&Text {
            text: letter.to_string(),
            // Its lower left corner is the origin.
            at: Point {
                x: 0,
                y: -LETTER / 2,
            },
            align: Align::Left,
            size: LETTER,
            turn: 0,
        });
        for ends in own.iter().flat_map(|line| line.windows(2)) {
            let places = [ends[0].x, -ends[0].y, ends[1].x, -ends[1].y].map(size);
            _ = writeln!(text, "LINE {} P R {}", places.join(" "), size(LETTER / 8));
        }
        text += "ECHAR\n";
    }
    text
}
