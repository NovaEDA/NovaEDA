//! Pads that change their nets with each other.

mod common;

use common::{Bench, MM, id, mm, track, via};
use nova_core::{
    Direction, Entry, FIRST_SHEET, Id, Label, LabelKind, Layer, Object, Pin, PinKind, PlacedSymbol,
    Point, Shape, SymbolInfo, SymbolLibrary, Zone,
};
use nova_layout::{BoardTool, UpdateOptions, update_board};

/// Where the pins of a symbol are.
const PINS: [(&str, i64); 3] = [("1", 0), ("2", 2), ("3", 4)];

/// The two parts of the bench with a symbol for each. The pads of `R1` are on
/// `A`, `B` and `C`, those of `R2` on `D`, `E` and `F`.
fn bench(objects: Vec<Object>) -> Bench {
    let mut bench = Bench::around(objects);
    let mut project = bench.project.clone();
    let pins = PINS.map(|(number, y)| {
        Shape::Pin(Pin {
            number: number.into(),
            kind: PinKind::Passive,
            name: None,
            at: mm(0, y),
            length: 0,
            toward: Direction::Down,
        })
    });
    project.libraries.symbols.push(SymbolLibrary {
        name: "own".into(),
        entries: vec![Entry::Symbol(SymbolInfo {
            name: "THREE".into(),
            shapes: pins.into(),
            ..SymbolInfo::default()
        })],
    });
    let mut labels = 20_u128..;
    for (number, nets) in [(1, ["A", "B", "C"]), (2, ["D", "E", "F"])] {
        let at = mm(10 * number as i64, 0);
        let symbol = PlacedSymbol {
            lib: Some("own/THREE".into()),
            reference: format!("R{number}"),
            footprint: Some("THREE".into()),
            at,
            ..PlacedSymbol::default()
        };
        let symbols = &mut project.schematic.symbols;
        symbols.insert(id(10 + number), symbol);
        let part = project.board.parts.get_mut(&id(number)).unwrap();
        part.symbol = Some(id(10 + number));
        for ((land, y), net) in PINS.into_iter().zip(nets) {
            part.nets.insert(land.into(), net.into());
            let label = Label {
                sheet: FIRST_SHEET,
                name: net.into(),
                kind: LabelKind::Signal,
                at: Point {
                    x: at.x,
                    y: at.y + y * MM,
                },
            };
            let labels = labels.next().unwrap();
            project.schematic.labels.insert(id(labels), label);
        }
    }
    bench.show(project);
    assert_eq!(missing(&bench), [""; 0]);
    bench.editor.set_tool(BoardTool::Swap(None));
    bench
}

/// What the board says otherwise than the sheets.
fn missing(bench: &Bench) -> Vec<String> {
    let update = update_board(&bench.project, UpdateOptions::default());
    assert_eq!(update.problems, [""; 0]);
    update
        .changes
        .into_iter()
        .map(|change| change.what)
        .collect()
}

fn nets(bench: &Bench, part: u128) -> String {
    let nets = bench.project.board.parts[&id(part)].nets.values();
    nets.cloned().collect::<Vec<_>>().join(" ")
}

fn net_of(bench: &Bench, track: Id) -> Option<&str> {
    bench.project.board.tracks[&track].net.as_deref()
}

#[test]
fn two_pads_of_a_part_change_their_nets() {
    let mut bench = bench(Vec::new());
    assert_eq!(bench.click(mm(8, 10)), Ok(None));
    let first = BoardTool::Swap(Some((id(1), "1".into())));
    assert_eq!(*bench.editor.tool(), first);
    let name = "Swap pins 1 and 2 of R1".to_string();
    let preview = bench.editor.preview(&bench.project, mm(12, 10), 0);
    assert_eq!(preview.note.as_ref(), Some(&name));
    assert_eq!(preview.marks.len(), 3, "both pads and a line between them");

    assert_eq!(bench.click(mm(12, 10)), Ok(Some(name)));
    assert_eq!(nets(&bench, 1), "B A C");
    assert_eq!(missing(&bench), [""; 0]);
    assert_eq!(*bench.editor.tool(), BoardTool::Swap(None));
}

#[test]
fn parts_that_are_alike_change_places_on_the_sheet() {
    let mut bench = bench(Vec::new());
    bench.click(mm(8, 10)).unwrap();
    let name = bench.click(mm(28, 20)).unwrap();
    assert_eq!(name.as_deref(), Some("Swap R1 and R2"));
    assert_eq!(
        (nets(&bench, 1), nets(&bench, 2)),
        ("D E F".into(), "A B C".into())
    );
    assert_eq!(missing(&bench), [""; 0]);
}

#[test]
fn copper_that_leads_nowhere_else_goes_along() {
    let mut bench = bench(vec![
        // From pad 1 to a via and on, and from pad 2 to a zone.
        track("A", mm(8, 10), mm(8, 6)),
        via("A", mm(8, 6)),
        track("B", mm(12, 10), mm(12, 6)),
        // From pad 3 to nothing that is changed.
        track("C", mm(10, 14), mm(10, 18)),
    ]);
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(12, 10)).unwrap();
    assert_eq!(net_of(&bench, id(100)), Some("B"));
    assert_eq!(bench.project.board.vias[&id(101)].net.as_deref(), Some("B"));
    assert_eq!(net_of(&bench, id(102)), Some("A"));
    assert_eq!(net_of(&bench, id(103)), Some("C"));
    assert_eq!(missing(&bench), [""; 0]);
}

#[test]
fn copper_that_leads_to_others_stays() {
    let area = nova_core::Contour::rectangle(mm(11, 5), mm(16, 8));
    let mut bench = bench(vec![
        track("A", mm(8, 10), mm(28, 20)),
        track("B", mm(12, 10), mm(12, 6)),
        Object::Zone(Zone {
            net: Some("B".into()),
            contour: area,
            layers: [Layer::Top].into(),
            width: MM / 4,
            ..Zone::default()
        }),
    ]);
    // Now the first pad of the other part is on this net too.
    let mut project = bench.project.clone();
    let labels = project.schematic.labels.values_mut();
    labels
        .filter(|label| label.name == "D")
        .for_each(|label| label.name = "A".into());
    let part = project.board.parts.get_mut(&id(2)).unwrap();
    part.nets.insert("1".into(), "A".into());
    bench.show(project);
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(12, 10)).unwrap();
    assert_eq!(nets(&bench, 1), "B A C");
    assert_eq!(net_of(&bench, id(100)), Some("A"));
    assert_eq!(net_of(&bench, id(101)), Some("B"));
}

#[test]
fn a_pad_is_let_go_again() {
    let mut bench = bench(Vec::new());
    let taken = |bench: &Bench| *bench.editor.tool() != BoardTool::Swap(None);
    assert_eq!(bench.click(mm(20, 30)), Ok(None));
    assert!(!taken(&bench), "there is no pad");
    // With another click on it, beside all pads, and with Escape.
    for next in [mm(8, 10), mm(20, 30)] {
        bench.click(mm(8, 10)).unwrap();
        assert!(taken(&bench));
        assert_eq!(bench.click(next), Ok(None));
        assert!(!taken(&bench));
    }
    bench.click(mm(8, 10)).unwrap();
    bench.editor.cancel();
    assert_eq!(*bench.editor.tool(), BoardTool::Swap(None));
    bench.editor.cancel();
    assert_eq!(*bench.editor.tool(), BoardTool::Select);
}

#[test]
fn it_is_said_why_pads_cannot() {
    let mut bench = bench(Vec::new());
    let mut project = bench.project.clone();
    project.board.parts.get_mut(&id(2)).unwrap().symbol = None;
    bench.show(project);
    bench.click(mm(8, 10)).unwrap();
    let says = "R2 stands for no symbol on a sheet";
    let preview = bench.editor.preview(&bench.project, mm(28, 20), 0);
    assert_eq!(preview.clash.as_deref(), Some(says));
    assert_eq!(bench.click(mm(28, 20)), Err(says.to_string()));
    // The first is still in hand, for another try.
    let first = BoardTool::Swap(Some((id(1), "1".into())));
    assert_eq!(*bench.editor.tool(), first);
}
