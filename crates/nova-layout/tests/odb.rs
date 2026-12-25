//! The files in the ODB++ format. They are held against what version 8.1 of the
//! format says, and read again to see whether they say what the board is.

#[path = "common/full.rs"]
mod full;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;

use flate2::read::GzDecoder;
use full::{MM, assert_alike, bought, id, land, made, net, part, project, t};
use nova_core::{
    Contour, Footprint, LandKind, LandShape, Layer, Point, Project, Side, Size, Track, beside,
};
use nova_layout::fab::{Fabrication, Form, Sheet, pack_tar};
use nova_layout::{Blob, Island, Place};

/// The files of a board, by their paths in the folder that has them all.
struct Tree(BTreeMap<String, String>);

impl Tree {
    fn new(project: &Project) -> Self {
        let files = Fabrication::new(project).odb("Demo", made());
        let count = files.len();
        let files: BTreeMap<String, String> = (files.into_iter())
            .map(|(path, text)| (path.strip_prefix("demo/").unwrap().to_string(), text))
            .collect();
        assert_eq!(files.len(), count);
        Tree(files)
    }

    fn file(&self, path: &str) -> &str {
        self.0.get(path).unwrap_or_else(|| panic!("no {path}"))
    }

    /// A file of a layer.
    fn of(&self, layer: &str, file: &str) -> &str {
        self.file(&format!("steps/pcb/layers/{layer}/{file}"))
    }

    fn layers(&self) -> Vec<BTreeMap<String, String>> {
        let rows = arrays(self.file("matrix/matrix")).into_iter();
        rows.filter(|(name, _)| name == "LAYER")
            .map(|(_, values)| values)
            .collect()
    }

    fn features(&self, layer: &str) -> Vec<Feature> {
        self.read(self.of(layer, "features"))
    }

    fn read(&self, text: &str) -> Vec<Feature> {
        let (symbols, names) = (table(text, '$'), table(text, '@'));
        let mut features: Vec<Feature> = Vec::new();
        let mut lines = records(text);
        while let Some(line) = lines.next() {
            if !["L ", "P ", "A ", "S "]
                .iter()
                .any(|start| line.starts_with(start))
            {
                continue;
            }
            let (record, set) = line.split_once(';').unwrap_or((line, ""));
            let words: Vec<&str> = record.split_whitespace().collect();
            let attributes = set.split(',').filter(|one| !one.is_empty()).map(|one| {
                let (number, value) = one.split_once('=').unwrap_or((one, ""));
                (
                    names[number.parse::<usize>().unwrap()].clone(),
                    value.to_string(),
                )
            });
            let symbol = |at: usize| symbols[words[at].parse::<usize>().unwrap()].as_str();
            let at = |from: usize| on_board(number(words[from]), number(words[from + 1]));
            let (polarity, form) = match words[0] {
                "L" => {
                    assert_eq!(words.len(), 8, "{line}");
                    let form = Form::Line {
                        points: vec![at(1), at(3)],
                        width: width(symbol(5)),
                    };
                    (words[6], form)
                }
                "A" => {
                    assert_eq!(words.len(), 11, "{line}");
                    let mut points = vec![at(1)];
                    points.extend(arc(at(1), at(3), at(5), words[10] == "Y"));
                    let width = width(symbol(7));
                    (words[8], Form::Line { points, width })
                }
                "P" => {
                    assert_eq!((words.len(), words[6]), (8, "8"), "{line}");
                    let turn = (number(words[7]) * 1_000.0).round() as u32;
                    assert!(turn < 360_000, "{line}");
                    (words[4], self.symbol(symbol(3), at(1), 360_000 - turn))
                }
                _ => {
                    assert_eq!(words.len(), 3, "{line}");
                    (words[1], Form::Area(area(&mut lines)))
                }
            };
            features.push(Feature {
                kind: words[0].to_string(),
                is_clear: ["P", "N"].iter().position(|own| *own == polarity).unwrap() == 1,
                attributes: attributes.collect(),
                tool: words.get(5).map_or(0, |tool| tool.parse().unwrap_or(0)),
                form,
            });
        }
        let count = records(text).find_map(|line| line.strip_prefix("F "));
        assert_eq!(count.unwrap(), features.len().to_string());
        features
    }

    /// A form by its name, turned counter-clockwise and put somewhere.
    fn symbol(&self, name: &str, at: Point, turn: u32) -> Form {
        let flash = |x: i64, y: i64, radius: i64| {
            let corners = [(-x, -y), (x, -y), (x, y), (-x, y)];
            let corners = corners.map(|(x, y)| beside(at, turn, x, y));
            let (core, radius) = (corners.to_vec(), radius);
            Form::Flash(Blob { core, radius })
        };
        let sizes = |text: &str| -> Vec<i64> {
            text.split('x')
                .map(|size| (number(size.trim_start_matches('r')) * 1_000.0).round() as i64)
                .collect()
        };
        if let Some(sizes) = name.strip_prefix("rect").map(sizes) {
            let radius = sizes.get(2).copied().unwrap_or(0);
            return flash(sizes[0] / 2 - radius, sizes[1] / 2 - radius, radius);
        }
        if let Some(sizes) = name.strip_prefix("oval").map(sizes) {
            assert!(sizes[0] >= sizes[1], "{name}");
            return flash((sizes[0] - sizes[1]) / 2, 0, sizes[1] / 2);
        }
        if name.starts_with('r') {
            return flash(0, 0, width(name) / 2);
        }
        let own = self.file(&format!("symbols/{name}/features"));
        let [
            Feature {
                form: Form::Area(island),
                ..
            },
        ] = &self.read(own)[..]
        else {
            panic!("{own}");
        };
        let points = |line: &Vec<Point>| {
            let points = line.iter().map(|point| beside(at, turn, point.x, point.y));
            points.collect()
        };
        Form::Area(Island {
            outline: points(&island.outline),
            holes: island.holes.iter().map(points).collect(),
        })
    }
}

struct Feature {
    kind: String,
    form: Form,
    is_clear: bool,
    attributes: BTreeMap<String, String>,
    tool: usize,
}

/// The lines of a file without its comments.
fn records(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.starts_with('#'))
}

/// The entries of a list of names, which are numbered from zero.
fn table(text: &str, sign: char) -> Vec<String> {
    let lines = records(text).filter_map(|line| line.strip_prefix(sign));
    let entries = lines.enumerate().map(|(number, line)| {
        let (own, name) = line.split_once(' ').unwrap();
        assert_eq!(own, number.to_string());
        name.to_string()
    });
    entries.collect()
}

/// The values of a file outside of its arrays.
fn values(text: &str) -> BTreeMap<String, String> {
    let mut depth = 0;
    let mut values = BTreeMap::new();
    for line in records(text) {
        depth += i32::from(line.ends_with('{'));
        if let (0, Some((name, value))) = (depth, line.split_once('=')) {
            let before = values.insert(name.trim().to_string(), value.trim().to_string());
            assert_eq!(before, None, "{line}");
        }
        depth -= i32::from(line == "}");
    }
    values
}

/// The arrays of a file, by their names.
fn arrays(text: &str) -> Vec<(String, BTreeMap<String, String>)> {
    let mut found: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    let mut is_open = false;
    for line in records(text) {
        if let Some(name) = line.strip_suffix(" {") {
            assert!(!is_open, "{line}");
            is_open = true;
            found.push((name.to_string(), BTreeMap::new()));
        } else if line == "}" {
            assert!(is_open);
            is_open = false;
        } else if is_open {
            let (name, value) = line.trim().split_once('=').unwrap();
            let own = &mut found.last_mut().unwrap().1;
            assert_eq!(own.insert(name.to_string(), value.to_string()), None);
        }
    }
    found
}

fn number(text: &str) -> f64 {
    assert!(!text.contains(['e', 'E', '+']), "{text}");
    text.parse().unwrap_or_else(|_| panic!("{text}"))
}

/// A point of a file as one of the board, where `y` grows downward.
fn on_board(x: f64, y: f64) -> Point {
    let length = |value: f64| (value * MM as f64).round() as i64;
    Point {
        x: length(x),
        y: length(-y),
    }
}

/// How wide a round symbol is.
fn width(symbol: &str) -> i64 {
    (number(symbol.strip_prefix('r').unwrap()) * 1_000.0).round() as i64
}

/// The points of an arc without its start.
fn arc(from: Point, to: Point, middle: Point, is_clockwise: bool) -> Vec<Point> {
    let angle = |point: Point| {
        let (x, y) = (point.x - middle.x, middle.y - point.y);
        (y as f64).atan2(x as f64)
    };
    let radius = ((from.x - middle.x) as f64).hypot((from.y - middle.y) as f64);
    let full = std::f64::consts::TAU;
    let mut way = (angle(to) - angle(from)).rem_euclid(full);
    if is_clockwise {
        way -= full;
    }
    let points = (1..100).map(|part| {
        let at = angle(from) + way * f64::from(part) / 100.0;
        Point {
            x: middle.x + (radius * at.cos()).round() as i64,
            y: middle.y - (radius * at.sin()).round() as i64,
        }
    });
    points.chain([to]).collect()
}

/// Reads the lines of an area up to its end, and sees that they are closed and
/// go around the right way.
fn area<'t>(lines: &mut impl Iterator<Item = &'t str>) -> Island {
    let mut found: Vec<Vec<Point>> = Vec::new();
    let mut steps = 0;
    loop {
        let line = lines.next().unwrap();
        let words: Vec<&str> = line.split_whitespace().collect();
        let at = |from: usize| on_board(number(words[from]), number(words[from + 1]));
        match words[0] {
            "OB" => {
                assert_eq!(words[3], if found.is_empty() { "I" } else { "H" });
                found.push(vec![at(1)]);
                steps = 0;
            }
            "OS" | "OC" => {
                let line = found.last_mut().unwrap();
                let from = *line.last().unwrap();
                assert_ne!(from, at(1));
                steps += 1;
                if words[0] == "OS" {
                    line.push(at(1));
                } else {
                    line.extend(arc(from, at(1), at(3), words[5] == "Y"));
                }
            }
            "OE" => {
                let number = found.len();
                let line = found.last_mut().unwrap();
                assert_eq!(line.first(), line.last());
                line.pop();
                assert!(steps > 2);
                // Up is less here, so what is clockwise to see is above zero.
                let next = line.iter().cycle().skip(1);
                let size: i128 = (line.iter().zip(next))
                    .map(|(a, b)| {
                        i128::from(a.x) * i128::from(b.y) - i128::from(b.x) * i128::from(a.y)
                    })
                    .sum();
                assert_eq!(size > 0, number == 1);
            }
            "SE" => break,
            other => panic!("{other}"),
        }
    }
    let mut found = found.into_iter();
    Island {
        outline: found.next().unwrap(),
        holes: found.collect(),
    }
}

/// Whether a name can be that of a layer, of a symbol or of the whole.
fn is_legal(name: &str) -> bool {
    let known = |letter: char| {
        letter.is_ascii_lowercase() || letter.is_ascii_digit() || "-_.+".contains(letter)
    };
    (1..=64).contains(&name.len())
        && name.chars().all(known)
        && !name.starts_with(['.', '-', '+'])
        && !name.ends_with('.')
}

#[test]
fn the_files_that_have_to_be_there_are() {
    for project in [project(), bought(), Project::default()] {
        let tree = Tree::new(&project);
        for path in [
            "matrix/matrix",
            "misc/info",
            "fonts/standard",
            "steps/pcb/stephdr",
        ] {
            tree.file(path);
        }
        let mut names = HashSet::new();
        for layer in tree.layers() {
            let name = &layer["NAME"];
            assert!(is_legal(name), "{name}");
            assert!(names.insert(name.clone()), "{name}");
            tree.features(name);
        }
        for (path, text) in &tree.0 {
            assert!(text.is_ascii(), "{path}");
            assert!(text.ends_with('\n'), "{path}");
            assert!(text.lines().all(|line| line.len() <= 1_400), "{path}");
            if let Some(rest) = path.strip_prefix("steps/pcb/layers/") {
                assert!(names.contains(rest.split('/').next().unwrap()), "{path}");
            }
            let has_units = !["matrix/matrix", "fonts/standard"].contains(&path.as_str());
            let count = text.lines().filter(|line| *line == "UNITS=MM").count();
            assert_eq!(count, usize::from(has_units), "{path}");
        }
    }
}

#[test]
fn the_matrix_lists_the_layers_from_the_front_to_the_back() {
    let tree = Tree::new(&project());
    let steps = arrays(tree.file("matrix/matrix"));
    let steps: Vec<_> = steps.iter().filter(|(name, _)| name == "STEP").collect();
    assert_eq!(steps.len(), 1);
    assert_eq!((&*steps[0].1["COL"], &*steps[0].1["NAME"]), ("1", "pcb"));
    let layers = tree.layers();
    let about: Vec<[&str; 5]> = (layers.iter())
        .map(|layer| ["NAME", "TYPE", "CONTEXT", "START_NAME", "END_NAME"].map(|key| &*layer[key]))
        .collect();
    let board = |name, kind| [name, kind, "BOARD", "", ""];
    let wanted = [
        board("comp_+_top", "COMPONENT"),
        board("paste_top", "SOLDER_PASTE"),
        board("print_top", "SILK_SCREEN"),
        board("mask_top", "SOLDER_MASK"),
        board("top", "SIGNAL"),
        board("dielectric_1", "DIELECTRIC"),
        board("inner1", "SIGNAL"),
        board("dielectric_2", "DIELECTRIC"),
        board("inner2", "SIGNAL"),
        board("dielectric_3", "DIELECTRIC"),
        board("bottom", "SIGNAL"),
        board("mask_bottom", "SOLDER_MASK"),
        board("print_bottom", "SILK_SCREEN"),
        board("paste_bottom", "SOLDER_PASTE"),
        board("comp_+_bot", "COMPONENT"),
        ["drill_1-4", "DRILL", "BOARD", "top", "bottom"],
        ["drill_1-4_unplated", "DRILL", "BOARD", "top", "bottom"],
        ["drill_1-2", "DRILL", "BOARD", "top", "inner1"],
        ["drill_2-3", "DRILL", "BOARD", "inner1", "inner2"],
        ["slot_1-4", "ROUT", "BOARD", "top", "bottom"],
        ["outline", "DOCUMENT", "MISC", "", ""],
    ];
    assert_eq!(about, wanted);
    let mut ids = HashSet::from([steps[0].1["ID"].parse::<u32>().unwrap()]);
    for (number, layer) in layers.iter().enumerate() {
        assert_eq!(layer["ROW"], (number + 1).to_string());
        assert_eq!(layer["POLARITY"], "POSITIVE");
        assert!(ids.insert(layer["ID"].parse().unwrap()));
    }
    let info = values(tree.file("misc/info"));
    assert_eq!(info["MAX_UID"], ids.iter().max().unwrap().to_string());
    // What belongs to which copper is said by its number.
    let id = |name: &str| {
        let mut own = layers.iter().filter(|layer| layer["NAME"] == name);
        own.next().unwrap()["ID"].clone()
    };
    for layer in &layers {
        let is_front = layer["NAME"].ends_with("_top") && layer["TYPE"] != "COMPONENT";
        let is_back = layer["NAME"].ends_with("_bottom");
        let wanted = match (is_front, is_back) {
            (true, _) => Some(id("top")),
            (_, true) => Some(id("bottom")),
            _ => None,
        };
        assert_eq!(layer.get("REF").cloned(), wanted, "{layer:?}");
        let copper = ["CU_TOP", "CU_BOTTOM"].map(|key| layer.get(key).cloned());
        if layer["NAME"] == "dielectric_2" {
            assert_eq!(copper, [Some(id("inner1")), Some(id("inner2"))]);
            assert_eq!(layer["DIELECTRIC_TYPE"], "CORE");
        } else if layer["TYPE"] != "DIELECTRIC" {
            assert_eq!(copper, [None, None]);
        }
    }
}

#[test]
fn layers_show_what_is_drawn() {
    let project = project();
    let fab = Fabrication::new(&project);
    let tree = Tree::new(&project);
    for picture in &fab.pictures {
        let name = match picture.sheet {
            Sheet::Copper(Layer::Top) => "top",
            Sheet::Copper(Layer::Inner(1)) => "inner1",
            Sheet::Copper(Layer::Inner(_)) => "inner2",
            Sheet::Copper(Layer::Bottom) => "bottom",
            Sheet::Mask(Side::Top) => "mask_top",
            Sheet::Mask(Side::Bottom) => "mask_bottom",
            Sheet::Paste(Side::Top) => "paste_top",
            Sheet::Paste(Side::Bottom) => "paste_bottom",
            Sheet::Ink(Side::Top) => "print_top",
            Sheet::Ink(Side::Bottom) => "print_bottom",
            Sheet::Edge => "outline",
        };
        let read = tree.features(name);
        let read: Vec<(bool, &Form)> = (read.iter())
            .map(|feature| (feature.is_clear, &feature.form))
            .collect();
        let own: Vec<(bool, &Form)> = (picture.pieces.iter())
            .map(|piece| (piece.is_clear, &piece.form))
            .collect();
        assert_alike(name, &own, &read);
    }
}

#[test]
fn the_edge_goes_around_the_board_and_around_what_is_cut_out() {
    let tree = Tree::new(&project());
    let read = tree.read(tree.file("steps/pcb/profile"));
    let [
        Feature {
            form: Form::Area(island),
            ..
        },
    ] = &read[..]
    else {
        panic!("one area");
    };
    assert_eq!(island.holes.len(), 1);
    let has = |x, y| Form::Area(island.clone()).has(t(x, y));
    // It is round above, where it is up to 2 mm higher.
    assert!(has(150, -18) && !has(150, -22) && !has(10, -18));
    assert!(has(255, 100) && !has(262, 100) && !has(278, 100) && !has(301, 100));
    // A board without an edge has no such file.
    let tree = Tree::new(&Project::default());
    assert!(!tree.0.contains_key("steps/pcb/profile"));
}

#[test]
fn a_board_beside_the_first_is_an_area_of_its_own() {
    let mut project = Project::default();
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(t(0, 0), t(100, 100)));
    let square = |from: i64, size: i64| {
        let corner = t(from + size, 50 + size);
        Contour::rectangle(t(from, 50), corner)
    };
    // A hole in the second board, that board, and a hole in the first one.
    board.cuts.insert(id(1), square(220, 5));
    board.cuts.insert(id(2), square(200, 40));
    board.cuts.insert(id(3), square(20, 10));
    let tree = Tree::new(&project);
    let lines = records(tree.file("steps/pcb/profile"));
    let starts = lines.filter(|line| line.starts_with("OB "));
    let starts: Vec<&str> = starts.collect();
    let ends: Vec<char> = (starts.iter())
        .map(|line| line.chars().last().unwrap())
        .collect();
    assert_eq!(ends, ['I', 'I', 'H', 'H'], "{starts:?}");
    assert!(starts[0].starts_with("OB 0 ") || starts[0].starts_with("OB 10 "));
    assert!(starts[1].starts_with("OB 20 ") || starts[1].starts_with("OB 24 "));
}

/// The components of a side: each with its record, and those of its pins.
fn components(tree: &Tree, layer: &str) -> Vec<(Vec<String>, Vec<Vec<String>>)> {
    let mut found: Vec<(Vec<String>, Vec<Vec<String>>)> = Vec::new();
    for line in records(tree.of(layer, "components")) {
        let words = || line.split_whitespace().map(str::to_string).collect();
        if line.starts_with("CMP ") {
            found.push((words(), Vec::new()));
        } else if line.starts_with("TOP ") {
            found.last_mut().unwrap().1.push(words());
        }
    }
    found
}

/// The packages: each with its record, and those of its pins.
fn packages(tree: &Tree) -> Vec<(Vec<String>, Vec<Vec<String>>)> {
    let mut found: Vec<(Vec<String>, Vec<Vec<String>>)> = Vec::new();
    for line in records(tree.file("steps/pcb/eda/data")) {
        let words = || line.split_whitespace().map(str::to_string).collect();
        if line.starts_with("PKG ") {
            found.push((words(), Vec::new()));
        } else if line.starts_with("PIN ") {
            found.last_mut().unwrap().1.push(words());
        }
    }
    found
}

#[test]
fn a_package_that_is_put_on_the_board_has_its_pins_where_they_are() {
    let project = project();
    let tree = Tree::new(&project);
    let packages = packages(&tree);
    assert_eq!(packages.len(), 1);
    let pins = &packages[0].1;
    let names: Vec<&str> = pins.iter().map(|pin| &*pin[1]).collect();
    assert_eq!(names, ["1", "2", "A,1", "3", "4"]);
    let kinds: Vec<[&str; 3]> = (pins.iter())
        .map(|pin| [&*pin[2], &*pin[6], &*pin[7]])
        .collect();
    let (flat, thru) = (["S", "E", "S"], ["T", "E", "T"]);
    assert_eq!(kinds, [flat, flat, thru, flat, flat]);

    let mut seen = Vec::new();
    for (layer, side, sign) in [
        ("comp_+_top", Side::Top, "N"),
        ("comp_+_bot", Side::Bottom, "M"),
    ] {
        for (component, tops) in components(&tree, layer) {
            assert_eq!((&*component[1], &*component[5]), ("0", sign));
            let own = project.board.parts.values();
            let own = own.clone().find(|part| part.reference == component[6]);
            let own = own.unwrap();
            assert_eq!(own.side, side);
            let at = |words: &[String], from: usize| {
                on_board(number(&words[from]), number(&words[from + 1]))
            };
            assert_eq!(at(&component, 2), own.at);
            let turn = number(&component[4]);
            assert_eq!(tops.len(), pins.len());
            for (number_, (top, pin)) in tops.iter().zip(pins).enumerate() {
                assert_eq!((&top[1], &top[8]), (&number_.to_string(), &pin[1]));
                assert_eq!((&top[4], &top[5]), (&component[4], &component[5]));
                // First turned clockwise, and then mirrored left to right.
                let (sin, cos) = turn.to_radians().sin_cos();
                let (x, y) = (number(&pin[3]), number(&pin[4]));
                let (x, y) = (x * cos + y * sin, y * cos - x * sin);
                let x = if sign == "M" { -x } else { x };
                let wanted = on_board(number(&component[2]) + x, number(&component[3]) + y);
                let there = at(top, 2);
                let is_near = |a: i64, b: i64| (a - b).abs() < 10;
                assert!(
                    is_near(wanted.x, there.x) && is_near(wanted.y, there.y),
                    "{component:?} {top:?}"
                );
            }
            seen.push(component[6].clone());
        }
    }
    assert_eq!(seen, ["U1", "U2", "U3"]);
}

/// The nets: each with its name and what it is made of, with the features.
type Subnet = (String, Vec<(String, usize, usize)>);

fn nets(tree: &Tree) -> Vec<(String, Vec<Subnet>)> {
    let mut found: Vec<(String, Vec<Subnet>)> = Vec::new();
    for line in records(tree.file("steps/pcb/eda/data")) {
        if let Some(name) = line.strip_prefix("NET ") {
            found.push((name.to_string(), Vec::new()));
        } else if let Some(kind) = line.strip_prefix("SNT ") {
            let own = &mut found.last_mut().unwrap().1;
            own.push((kind.to_string(), Vec::new()));
        } else if let Some(feature) = line.strip_prefix("FID ") {
            let words: Vec<&str> = feature.split(' ').collect();
            let numbers = [1, 2].map(|at| words[at].parse().unwrap());
            let own = &mut found.last_mut().unwrap().1.last_mut().unwrap().1;
            own.push((words[0].to_string(), numbers[0], numbers[1]));
        }
    }
    found
}

#[test]
fn nets_are_made_of_what_is_on_the_layers() {
    let project = project();
    let tree = Tree::new(&project);
    let data = tree.file("steps/pcb/eda/data");
    assert!(records(data).next().unwrap().starts_with("HDR Nova"));
    let layers = records(data).find_map(|line| line.strip_prefix("LYR "));
    let layers: Vec<&str> = layers.unwrap().split(' ').collect();
    let nets = nets(&tree);
    let names: Vec<&str> = nets.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["$NONE$", "GND", "IN*OUT"]);

    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (own_net, (net, subnets)) in nets.iter().enumerate() {
        for (at, (kind, features)) in subnets.iter().enumerate() {
            let words: Vec<&str> = kind.split(' ').collect();
            *kinds.entry(words[0].to_string()).or_default() += 1;
            let forms: Vec<(&str, Form)> = (features.iter())
                .map(|(what, layer, feature)| {
                    assert!(seen.insert((*layer, *feature)));
                    let layer = layers[*layer];
                    let is_hole = layer.starts_with("drill") || layer.starts_with("slot");
                    assert_eq!(what, if is_hole { "H" } else { "C" });
                    (layer, tree.features(layer).swap_remove(*feature).form)
                })
                .collect();
            match words[0] {
                "TOP" => {
                    let [part, pin] = [2, 3].map(|at| words[at].parse::<usize>().unwrap());
                    let side = ["comp_+_top", "comp_+_bot"][usize::from(words[1] == "B")];
                    let (_, pins) = components(&tree, side).swap_remove(part);
                    let own = &pins[pin];
                    // They name each other.
                    assert_eq!((&own[6], &own[7]), (&own_net.to_string(), &at.to_string()));
                    let there = on_board(number(&own[2]), number(&own[3]));
                    // The one with a bay is not there in its middle.
                    let beside = Point {
                        x: there.x,
                        y: there.y + 1_000,
                    };
                    assert!(!forms.is_empty());
                    let is_odd = own[8] == "3";
                    assert!(is_odd || forms.iter().all(|(_, form)| form.has(beside)));
                    let wanted = if own[8] == "A,1" { 5 } else { 1 };
                    assert_eq!(forms.len(), wanted, "{own:?}");
                }
                // The pads and the hole.
                "VIA" => assert!(forms.len() == 5 || forms.len() == 3, "{}", forms.len()),
                "TRC" => assert_eq!((net.as_str(), forms.len()), ("GND", 1)),
                "PLN" => assert_eq!((words[1..].join(" "), forms.len()), ("S E 0".into(), 1)),
                other => panic!("{other}"),
            }
        }
    }
    assert_eq!(kinds["TOP"], 3 * 5);
    assert_eq!((kinds["VIA"], kinds["TRC"]), (3, 1));
    assert!(kinds["PLN"] >= 2);
}

#[test]
fn pads_say_what_they_are_for() {
    let tree = Tree::new(&project());
    let count = |layer: &str, name: &str, value: &str| {
        let features = tree.features(layer);
        let has = |feature: &&Feature| feature.attributes.get(name).is_some_and(|own| own == value);
        features.iter().filter(has).count()
    };
    // The one on the back has only the pad of its other side here, and the one
    // that goes through.
    assert_eq!(count("top", ".pad_usage", "0"), 4 + 4 + 2);
    assert_eq!(count("top", ".smd", ""), 3 + 3 + 1);
    assert_eq!(count("top", ".pad_usage", "1"), 2);
    assert_eq!(count("inner1", ".pad_usage", "1"), 3);
    assert_eq!(count("inner1", ".smd", ""), 0);
}

#[test]
fn holes_have_tools_and_slots_are_milled() {
    let tree = Tree::new(&project());
    let holes = |layer: &str| -> Vec<(String, i64, Point)> {
        let text = tree.of(layer, "tools");
        assert_eq!(values(text)["THICKNESS"], "1.6");
        let tools: BTreeMap<usize, BTreeMap<String, String>> = (arrays(text).into_iter())
            .map(|(name, tool)| {
                assert_eq!((&*name, &*tool["TYPE2"]), ("TOOLS", "STANDARD"));
                (tool["NUM"].parse().unwrap(), tool)
            })
            .collect();
        let features = tree.features(layer).into_iter();
        features
            .map(|hole| {
                let Form::Flash(blob) = &hole.form else {
                    panic!("a slot in {layer}");
                };
                let tool = &tools[&hole.tool];
                assert_eq!(hole.kind, "P");
                assert_eq!(number(&tool["FINISH_SIZE"]) * 500.0, blob.radius as f64);
                let kinds = ["PLATED", "NON_PLATED", "VIA"];
                let kind: usize = hole.attributes[".drill"].parse().unwrap();
                assert_eq!(tool["TYPE"], kinds[kind]);
                (tool["TYPE"].clone(), blob.radius * 2, blob.core[0])
            })
            .collect()
    };
    let via = |x, y| ("VIA".to_string(), 3 * MM / 10, t(x, y));
    assert_eq!(holes("drill_1-4"), [via(120, 90)]);
    assert_eq!(holes("drill_1-2"), [via(150, 90)]);
    assert_eq!(holes("drill_2-3"), [via(160, 90)]);
    let bare = holes("drill_1-4_unplated");
    assert_eq!(bare.len(), 4);
    assert!(bare.contains(&("NON_PLATED".to_string(), 3 * MM, t(200, 150))));

    let slots = tree.features("slot_1-4");
    assert_eq!(slots.len(), 3);
    for slot in &slots {
        assert_eq!(slot.kind, "L");
        assert_eq!(slot.attributes[".drill"], "0");
        assert!(slot.attributes.contains_key(".rout_plated"));
    }
    let has = |x, y| slots.iter().any(|slot| slot.form.has(Point { x, y }));
    // 1.2 mm long and 0.3 mm wide around 5, 8.
    assert!(has(5_590_000, 8 * MM) && has(4_410_000, 8 * MM));
    assert!(!has(5_610_000, 8 * MM) && !has(5 * MM, 8_160_000));
}

#[test]
fn points_to_test_are_listed_with_their_nets() {
    let tree = Tree::new(&project());
    let text = tree.file("steps/pcb/netlists/cadnet/netlist");
    let mut lines = records(text);
    assert_eq!(lines.next(), Some("H optimize n staggered n"));
    assert_eq!(table(text, '$'), ["$NONE$", "GND", "IN*OUT"]);
    let points: Vec<Vec<&str>> = records(text)
        .filter(|line| line.starts_with(|letter: char| letter.is_ascii_digit()))
        .map(|line| line.split(' ').collect())
        .collect();
    let find = |x: &str, y: &str| -> Vec<&Vec<&str>> {
        let points = points.iter();
        points.filter(|own| own[2..4] == [x, y]).collect()
    };
    // A pad, and a via under the solder mask: through, and from the front.
    let end = ["staggered", "0", "0", "0"];
    let line = |start: &[&'static str], more: &[&'static str]| [start, &end, more].concat();
    let pad = line(&["1", "0.002", "5", "-5", "T", "e", "e"], &[]);
    assert_eq!(find("5", "-5"), [&pad]);
    let thru = line(&["1", "0.15", "12", "-9", "B", "m", "c"], &["v"]);
    assert_eq!(find("12", "-9"), [&thru]);
    let blind = line(&["1", "0.15", "15", "-9", "T", "m", "c"], &["v"]);
    assert_eq!(find("15", "-9"), [&blind]);
    // One that is inside cannot be reached.
    assert_eq!(find("16", "-9").len(), 0);
    // Pads of the back, those through the board, and those without a net.
    let of = |net: &str, side: &str| {
        let points = points.iter();
        points.filter(|own| own[0] == net && own[4] == side).count()
    };
    assert_eq!((of("1", "T"), of("1", "D"), of("1", "B")), (3, 1, 1));
    assert_eq!((of("2", "T"), of("2", "D"), of("2", "B")), (0, 0, 3));
    assert_eq!(of("0", "T") + of("0", "D"), 9);
}

#[test]
fn what_is_bought_is_said_of_each_part() {
    let tree = Tree::new(&bought());
    let text = tree.of("comp_+_top", "components");
    assert_eq!(table(text, '@'), [".comp_mount_type", ".no_pop"]);
    let parts: Vec<&str> = text.split("# CMP ").skip(1).collect();
    let start = |number: usize| parts[number].lines().nth(1).unwrap();
    assert_eq!(start(0), "CMP 0 20 -15 0 N G1 Logo ;0=0");
    assert_eq!(start(1), "CMP 1 8 -5 0 N R2 10k_R_0603 ;0=1");
    // It is there, but not put on the board.
    assert_eq!(start(2), "CMP 1 12 -5 0 N R3 10k_R_0603 ;0=1,1");
    assert_eq!(start(3), "CMP 1 4 -5 0 N R10 10k_R_0603 ;0=1");
    assert_eq!(start(4), "CMP 1 16 -5 0 N U1 AB<12> ;0=1");
    for line in [
        "PRP VALUE 'Chip'",
        "PRP FOOTPRINT 'R_0603'",
        "PRP MANUFACTURER 'Some & Co'",
        "PRP PART_NUMBER 'AB<12>'",
        "CPN AB<12>",
        "VND Some & Co",
        "MPN 0 Y AB<12>",
    ] {
        assert!(
            parts[4].lines().any(|own| own == line),
            "{line} in {}",
            parts[4]
        );
    }
    assert!(!parts[1].contains("MPN"), "{}", parts[1]);
    // The distance of the two pins, and what is around all.
    let packages = packages(&tree);
    let names: Vec<&str> = packages.iter().map(|(package, _)| &*package[1]).collect();
    assert_eq!(names, ["Logo", "R_0603"]);
    assert_eq!((&*packages[0].0[2], &*packages[1].0[2]), ("0", "1.6"));
    let numbers = |package: &[String]| -> Vec<f64> {
        package[3..7].iter().map(|text| number(text)).collect()
    };
    let around = numbers(&packages[1].0);
    assert!(around[0] <= -1.3 && around[1] <= -0.3 && around[2] >= 1.3 && around[3] >= 0.3);
    assert!(numbers(&packages[0].0)[0] < numbers(&packages[0].0)[2]);
}

#[test]
fn letters_that_are_not_known_are_written_in_others() {
    let mut project = bought();
    for (number, name) in [(1, "R 1;\u{b5}"), (2, "R 1;\u{3bc}"), (3, "\u{3b1}")] {
        let part = project.board.parts.get_mut(&id(number)).unwrap();
        part.reference = name.into();
        part.nets = [("1".to_string(), format!("N {number}\u{b1}"))].into();
        let symbol = project.schematic.symbols.get_mut(&id(100 + number));
        symbol.unwrap().value = "4.7\u{b5}F 'x'\n10k\u{3a9}".into();
    }
    let tree = Tree::new(&project);
    let parts = components(&tree, "comp_+_top");
    let names: BTreeSet<&str> = parts.iter().map(|(part, _)| &*part[6]).collect();
    assert_eq!(names, BTreeSet::from(["G1", "R_1_u", "R_1_u_2", "_", "U1"]));
    let text = tree.of("comp_+_top", "components");
    assert!(text.contains("PRP VALUE '4.7uF 'x' 10kOhm'\n"), "{text}");
    let nets = nets(&tree);
    let nets: BTreeSet<&str> = nets.iter().map(|(name, _)| name.as_str()).collect();
    let wanted = ["$NONE$", "N_1+/-", "N_2+/-", "N_3+/-"];
    assert_eq!(nets, BTreeSet::from(wanted));
}

#[test]
fn a_part_whose_footprint_is_not_known_is_there_too() {
    let mut project = bought();
    project.libraries.footprints.clear();
    let tree = Tree::new(&project);
    let packages = packages(&tree);
    let names: Vec<&str> = packages.iter().map(|(package, _)| &*package[1]).collect();
    assert_eq!(names, ["Logo", "R_0603"]);
    let parts = components(&tree, "comp_+_top");
    let of: Vec<&str> = parts.iter().map(|(part, _)| &*part[1]).collect();
    assert_eq!(of, ["0", "1", "1", "1", "1"]);
}

#[test]
fn lands_with_the_same_number_are_one_pin() {
    let mut project = Project::default();
    project.libraries.footprints.push(Footprint {
        name: "Twice".into(),
        lands: vec![
            land("1", LandKind::Smd, LandShape::Rect, t(0, 0)),
            land("1", LandKind::Smd, LandShape::Circle, t(30, 0)),
            land("", LandKind::Smd, LandShape::Circle, t(60, 0)),
        ],
        ..Footprint::default()
    });
    let mut own = part("J1", "Twice", None, t(50, 50));
    own.nets = [("1".to_string(), "A".to_string())].into();
    project.board.parts.insert(id(1), own);
    let tree = Tree::new(&project);
    assert_eq!(packages(&tree)[0].1.len(), 1);
    let nets = nets(&tree);
    assert_eq!(nets[1].0, "A");
    // The first on the layer is the one without a net.
    let wanted = vec![("C".to_string(), 0, 1), ("C".to_string(), 0, 2)];
    assert_eq!(nets[1].1, [("TOP T 0 0".to_string(), wanted)]);
    // The one without a number is on the layer all the same.
    assert_eq!(tree.features("top").len(), 3);
    let data = tree.file("steps/pcb/eda/data");
    let pin = data.split("\nPIN ").nth(1).unwrap();
    assert_eq!(pin.matches("OB ").count() + pin.matches("CR ").count(), 2);
}

#[test]
fn drops_at_pads_are_named_as_such() {
    let mut project = project();
    let drops = &mut project.board.rules.making.teardrops;
    (drops.pads, drops.vias) = (true, true);
    let track = Track {
        from: t(150, 90),
        to: t(200, 90),
        width: MM / 5,
        layer: Layer::Top,
        net: net("GND"),
    };
    project.board.tracks.insert(id(11), track);
    let tree = Tree::new(&project);
    let features = tree.features("top");
    let drops = features
        .iter()
        .filter(|own| own.attributes.contains_key(".tear_drop"));
    assert!(drops.clone().count() > 0);
    assert!(drops.clone().all(|own| own.kind == "S"));
}

#[test]
fn the_files_say_what_they_are_of() {
    let tree = Tree::new(&project());
    let info = values(tree.file("misc/info"));
    let get = |name: &str| info[name].as_str();
    assert_eq!(get("PRODUCT_MODEL_NAME"), "demo");
    assert_eq!(
        (get("ODB_VERSION_MAJOR"), get("ODB_VERSION_MINOR")),
        ("8", "1")
    );
    assert_eq!(get("CREATION_DATE"), "20240229.235959");
    assert_eq!(get("SAVE_DATE"), "20240229.235959");
    assert!(get("ODB_SOURCE").starts_with("Nova"));
    // Who made it is not told.
    assert!(!info.contains_key("SAVE_USER"));

    let step = values(tree.file("steps/pcb/attrlist"));
    assert_eq!(step[".board_thickness"], "1600");
    let head = values(tree.file("steps/pcb/stephdr"));
    assert_eq!((&*head["X_DATUM"], &*head["Y_DATUM"]), ("0", "0"));
    // The layers are as thick as the board.
    let mut whole = 0.0;
    for layer in tree.layers() {
        let own = match layer["TYPE"].as_str() {
            "SIGNAL" => (".copper_weight", 0.001),
            "DIELECTRIC" => (".layer_dielectric", 1.0),
            _ => continue,
        };
        let attributes = values(tree.of(&layer["NAME"], "attrlist"));
        whole += number(&attributes[own.0]) * own.1;
    }
    assert!((whole - 1.6_f64).abs() < 1e-9, "{whole}");
}

#[test]
fn the_font_has_every_letter() {
    let tree = Tree::new(&project());
    let font = tree.file("fonts/standard");
    let mut lines = font.lines();
    for name in ["XSIZE", "YSIZE", "OFFSET"] {
        let (own, size) = lines.next().unwrap().split_once(' ').unwrap();
        assert_eq!(own, name);
        assert!(number(size) >= 0.0);
    }
    let mut letters = String::new();
    let mut strokes = 0;
    for line in lines {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "CHAR" => {
                letters.push_str(words[1]);
                strokes = 0;
            }
            "LINE" => {
                assert_eq!(words[5..7], ["P", "R"]);
                let points = words[1..5].iter().chain(&words[7..]);
                assert!(
                    points
                        .map(|word| number(word))
                        .all(|size| size.abs() <= 2.0)
                );
                strokes += 1;
            }
            "ECHAR" => assert!(strokes > 0, "{letters}"),
            other => panic!("{other}"),
        }
    }
    let wanted: String = ('!'..='~').collect();
    assert_eq!(letters, wanted);
}

#[test]
fn names_of_boards_are_made_legal() {
    let project = Project::default();
    let fab = Fabrication::new(&project);
    for (name, wanted) in [
        ("Drone v2.1", "drone_v2.1"),
        ("..+Bo\u{e4}rd.", "bo_rd"),
        ("", "board"),
        ("../..", "board"),
        (&*"x".repeat(80), &*"x".repeat(64)),
    ] {
        let files = fab.odb(name, made());
        let start = format!("{wanted}/");
        assert!(
            files.iter().all(|(path, _)| path.starts_with(&start)),
            "{name}"
        );
        assert!(is_legal(wanted));
    }
}

/// The files of a tar file, as other programs read it.
fn untar(packed: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    GzDecoder::new(packed).read_to_end(&mut all).unwrap();
    assert_eq!(all.len() % 512, 0);
    assert!(all[all.len() - 1_024..].iter().all(|byte| *byte == 0));
    let mut files = Vec::new();
    let mut at = 0;
    while all[at] != 0 {
        let head = &all[at..at + 512];
        let text = |from: usize, to: usize| {
            let own = head[from..to].split(|byte| *byte == 0).next().unwrap();
            String::from_utf8(own.to_vec()).unwrap()
        };
        let octal = |from, to| u64::from_str_radix(text(from, to).trim(), 8).unwrap();
        // The sum is made with spaces where it is written.
        let sum = head.iter().enumerate().map(|(at, byte)| match at {
            148..156 => u64::from(b' '),
            _ => u64::from(*byte),
        });
        assert_eq!(octal(148, 156), sum.sum::<u64>());
        assert_eq!((&head[257..265], head[156]), (&b"ustar\x0000"[..], b'0'));
        assert_eq!((octal(100, 108), octal(136, 148)), (0o644, 1_709_251_199));
        let name = match text(345, 500).as_str() {
            "" => text(0, 100),
            folder => format!("{folder}/{}", text(0, 100)),
        };
        let size = octal(124, 136) as usize;
        files.push((name, all[at + 512..at + 512 + size].to_vec()));
        at += 512 + size.div_ceil(512) * 512;
    }
    files
}

#[test]
fn the_files_are_put_into_one() {
    let project = project();
    let files = Fabrication::new(&project).odb(&"long".repeat(16), made());
    let packed = pack_tar(&files, made());
    let read = untar(&packed);
    assert_eq!(read.len(), files.len());
    for ((name, text), (own, content)) in files.iter().zip(&read) {
        assert_eq!((name, text.as_bytes()), (own, &content[..]));
    }
    // The same files are always packed the same.
    assert_eq!(pack_tar(&files, made()), packed);
    // A name that is too long for its place is parted.
    let deep = format!("{}/{}/features", "a".repeat(100), "b".repeat(64));
    let read = untar(&pack_tar(&[(deep.clone(), "x")], made()));
    assert_eq!(read, [(deep, b"x".to_vec())]);
}

#[test]
fn a_hole_is_where_it_is_drilled_through_its_pad() {
    let mut long = land("1", LandKind::Thru, LandShape::Polygon, t(5, 5));
    long.outline = Contour::rectangle(t(-10, -5), t(30, 5));
    long.drill = Some(Size {
        width: MM / 2,
        height: MM / 2,
    });
    let mut project = Project::default();
    project.libraries.footprints.push(Footprint {
        name: "Long".into(),
        lands: vec![long.clone()],
        ..Footprint::default()
    });
    let mut own = part("J1", "Long", None, t(100, 50));
    (own.turn, own.side) = (30_000, Side::Bottom);
    let place = Place {
        at: own.at,
        turn: own.turn,
        side: own.side,
    };
    project.board.parts.insert(id(1), own);
    let tree = Tree::new(&project);
    let hole = tree.features("drill_1-2").swap_remove(0).form;
    let Form::Flash(hole) = hole else {
        panic!("{hole:?}");
    };
    assert_eq!(hole.core[0], place.point(long.at));
    // It is tested there and not in the middle of the pad.
    let points = tree.file("steps/pcb/netlists/cadnet/netlist");
    let point = records(points).last().unwrap();
    let words: Vec<&str> = point.split(' ').collect();
    let there = on_board(number(words[2]), number(words[3]));
    assert_eq!((words[1], there), ("0.25", place.point(long.at)));
    for layer in ["top", "bottom"] {
        let pad = tree.features(layer).swap_remove(0).form;
        for (x, is) in [(-9, true), (-11, false), (29, true), (31, false)] {
            let at = Point {
                x: long.at.x + x * MM / 10,
                y: long.at.y,
            };
            assert_eq!(pad.has(place.point(at)), is, "{layer} {x}");
        }
    }
}
