//! Drawing footprints.

use nova_core::{
    Align, Arrangement, Array, Contour, Footprint, Hole, Ink, InkShape, Land, LandKind, LandShape,
    PenKind, Point, Size, Text, distance,
};
use nova_layout::{FootprintEditor, FootprintError, FootprintTool, Piece, PieceId};
use nova_parser::parser::fp_parser::{parse_fp_str, serialize_fp};

const MM: i64 = 1_000_000;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn editor() -> FootprintEditor {
    FootprintEditor::new(Footprint {
        name: "X".into(),
        ..Footprint::default()
    })
}

/// Two pads beside each other, 1 and 2, with a line of ink above them.
fn chip() -> FootprintEditor {
    let land = |number: &str, x: i64| Land {
        number: number.into(),
        at: mm(x, 0),
        ..Land::default()
    };
    let line = InkShape::Line {
        from: mm(-3, -2),
        to: mm(3, -2),
    };
    FootprintEditor::new(Footprint {
        name: "CHIP".into(),
        lands: vec![land("1", -2), land("2", 2)],
        ink: vec![Ink {
            shape: line,
            width: MM / 5,
        }],
        ..Footprint::default()
    })
}

fn names(editor: &FootprintEditor) -> Vec<&str> {
    editor.steps().undo_names().collect()
}

#[test]
fn pads_are_placed_with_the_next_number_and_the_form_of_the_last_one() {
    let mut editor = editor();
    editor.set_tool(editor.land_tool(LandKind::Smd));
    editor.click(mm(1, 2), 0, false);
    editor.click(mm(4, 2), 0, false);
    let size = Size {
        width: 2 * MM,
        height: MM,
    };
    let mut second = editor.footprint().lands[1].clone();
    assert_eq!((&*second.number, second.at), ("2", mm(4, 2)));
    second.size = size;
    editor.set(PieceId::Land(1), Piece::Land(second)).unwrap();
    editor.click(mm(7, 2), 0, false);
    let third = &editor.footprint().lands[2];
    assert_eq!((&*third.number, third.size), ("3", size));
    assert_eq!(
        names(&editor),
        ["Place pad 3", "Change pad 2", "Place pad 2", "Place pad 1"]
    );
    // One in a hole is of a kind of its own.
    editor.set_tool(editor.land_tool(LandKind::Thru));
    editor.click(mm(9, 2), 0, false);
    let land = &editor.footprint().lands[3];
    assert_eq!((land.kind, land.shape), (LandKind::Thru, LandShape::Circle));
    assert!(
        land.drill
            .is_some_and(|drill| drill.width < land.size.width)
    );
    let text = serialize_fp(editor.footprint()).unwrap();
    assert_eq!(&parse_fp_str(&text).unwrap(), editor.footprint());
}

#[test]
fn figures_are_drawn_with_ink_and_the_area_of_the_part_with_the_same_tools() {
    let mut editor = editor();
    editor.set_tool(editor.pen_tool(PenKind::Box, false));
    editor.click(mm(-1, -1), 0, false);
    assert!(!editor.preview(mm(3, 3)).is_empty());
    editor.click(mm(1, 1), 0, false);
    assert!(matches!(
        &editor.footprint().ink[..],
        [Ink { shape: InkShape::Polygon { filled: false, .. }, width }] if *width > 0
    ));
    for size in [2, 3] {
        editor.set_tool(editor.pen_tool(PenKind::Box, true));
        editor.click(mm(-size, -size), 0, false);
        editor.click(mm(size, size), 0, false);
    }
    // There is one such area, the last one.
    let area = Contour::rectangle(mm(-3, -3), mm(3, 3));
    assert_eq!(editor.footprint().keepout, Some(area));
    assert_eq!(editor.footprint().ink.len(), 1);
    assert_eq!(names(&editor)[..2], ["Change courtyard", "Draw courtyard"]);
    // Escape first ends what is begun, then puts the tool away.
    editor.set_tool(editor.pen_tool(PenKind::Line, false));
    editor.click(mm(0, 0), 0, false);
    editor.cancel();
    assert!(matches!(editor.tool(), FootprintTool::Draw { .. }));
    editor.cancel();
    assert_eq!(*editor.tool(), FootprintTool::Select);
}

#[test]
fn points_are_on_the_grid_that_is_set() {
    let mut editor = editor();
    editor.set_grid(MM / 2);
    editor.set_tool(FootprintTool::Hole);
    let near = Point {
        x: 1_600_000,
        y: 200_000,
    };
    editor.click(near, 0, false);
    let at = Point { x: 1_500_000, y: 0 };
    assert_eq!(editor.footprint().holes[0].at, at);
    editor.select([PieceId::Hole(0)]);
    editor.move_selection(near);
    assert_eq!(editor.footprint().holes[0].at, mm(3, 0));
}

#[test]
fn a_pad_is_found_before_what_is_around_it() {
    let mut editor = chip();
    let around = Contour::rectangle(mm(-4, -3), mm(4, 3));
    editor
        .set(PieceId::Keepout, Piece::Keepout(around))
        .unwrap();
    let hit = |at, reach| editor.hit(at, reach);
    assert_eq!(hit(mm(-2, 0), 0), Some(PieceId::Land(0)));
    assert_eq!(hit(mm(0, -2), 1000), Some(PieceId::Ink(0)));
    assert_eq!(hit(mm(4, 0), 1000), Some(PieceId::Keepout));
    assert_eq!(hit(mm(0, 0), 1000), None);
    // From left to right only what is wholly inside, else what is touched.
    let inside = editor.hit_box(mm(-3, -1), mm(0, 1));
    assert_eq!(inside, [PieceId::Land(0)]);
    let touched = editor.hit_box(mm(2, 0), mm(-4, -2));
    assert_eq!(touched.len(), 4);
}

#[test]
fn what_is_selected_is_moved_turned_and_mirrored() {
    let mut editor = chip();
    editor.select_all();
    editor.rotate();
    // About the middle of all, on the grid.
    let ends: Vec<Point> = editor
        .footprint()
        .lands
        .iter()
        .map(|land| land.at)
        .collect();
    assert_eq!(ends[0].x, ends[1].x);
    assert_eq!(ends[0].y - ends[1].y, 4 * MM);
    assert!(
        editor
            .footprint()
            .lands
            .iter()
            .all(|land| land.turn == 90_000)
    );
    for _ in 0..3 {
        editor.rotate();
    }
    assert_eq!(editor.footprint(), chip().footprint());

    editor.flip();
    let ends: Vec<i64> = editor
        .footprint()
        .lands
        .iter()
        .map(|land| land.at.x)
        .collect();
    assert_eq!(ends, [2 * MM, -2 * MM]);
    editor.select([PieceId::Land(0)]);
    editor.move_selection(mm(0, 1));
    assert_eq!(names(&editor)[..2], ["Move pad 1", "Flip 3 pieces"]);
    editor.delete_selection();
    assert_eq!(editor.footprint().lands.len(), 1);
    assert!(editor.selection().is_empty());
}

#[test]
fn mirroring_turns_what_is_turned_the_other_way() {
    let corners = [mm(0, 0), mm(2, 0), mm(0, 1)];
    let mut editor = editor();
    let land = Land {
        number: "1".into(),
        shape: LandShape::Polygon,
        outline: Contour::polygon(corners),
        turn: 30_000,
        ..Land::default()
    };
    editor.add(Piece::Land(land.clone())).unwrap();
    editor.select_all();
    let before = editor.marks(PieceId::Land(0)).to_vec();
    editor.flip();
    let turned = &editor.footprint().lands[0];
    assert_eq!(turned.turn, 330_000);
    // Every corner is as far on the other side as it was on this one.
    let area = |marks: &[nova_layout::Mark]| marks[0].area();
    let (was, is) = (area(&before), area(editor.marks(PieceId::Land(0))));
    let pivot = (turned.at.x + land.at.x) / 2;
    assert!(
        (is.from.x - (2 * pivot - was.to.x)).abs() <= 2,
        "{was:?} {is:?}"
    );
    assert!((is.from.y - was.from.y).abs() <= 2);
    editor.flip();
    assert_eq!(editor.footprint().lands[0], land);
}

#[test]
fn rows_of_pads_are_made_of_one() {
    let mut editor = editor();
    editor.set_tool(editor.land_tool(LandKind::Smd));
    editor.click(mm(0, 0), 0, false);
    editor.select([PieceId::Land(0)]);
    let grid = |columns, rows, pitch| Array::Grid {
        columns,
        rows,
        pitch,
    };
    editor.repeat(&grid(3, 2, mm(2, 5))).unwrap();
    let lands: Vec<(&str, Point)> = (editor.footprint().lands.iter())
        .map(|land| (&*land.number, land.at))
        .collect();
    let expected = [
        ("1", mm(0, 0)),
        ("2", mm(2, 0)),
        ("3", mm(4, 0)),
        ("4", mm(0, 5)),
        ("5", mm(2, 5)),
        ("6", mm(4, 5)),
    ];
    assert_eq!(lands, expected);
    assert_eq!(names(&editor)[0], "Repeat pad 1");
    assert_eq!(editor.selection().len(), 6);
    let error = editor.repeat(&grid(1000, 1000, mm(1, 1))).unwrap_err();
    assert_eq!(error, FootprintError::TooMany);

    editor.select([PieceId::Land(5)]);
    editor.duplicate();
    assert_eq!(editor.footprint().lands[6].number, "7");
    let selected: Vec<_> = editor.selection().iter().copied().collect();
    assert_eq!(selected, [PieceId::Land(6)]);
}

#[test]
fn pads_are_made_around_a_point() {
    let mut editor = editor();
    editor.set_tool(editor.land_tool(LandKind::Smd));
    editor.click(mm(5, 0), 0, false);
    editor.select([PieceId::Land(0)]);
    let circle = Array::Circle {
        center: mm(0, 0),
        count: 8,
        step: None,
        turns: true,
    };
    editor.repeat(&circle).unwrap();
    let lands = &editor.footprint().lands;
    let turns: Vec<u32> = lands.iter().map(|land| land.turn).collect();
    let expected: Vec<u32> = (0..8).map(|number| number * 45_000).collect();
    assert_eq!(turns, expected);
    assert_eq!((lands[2].at, &*lands[2].number), (mm(0, -5), "3"));
    assert_eq!(lands[4].at, mm(-5, 0));
    // Each is as far from the point as the first one.
    let away = |land: &Land| distance(land.at, mm(0, 0));
    assert!(lands.iter().all(|land| (away(land) - 5e6).abs() < 1.0));
    editor.undo();
    assert_eq!(editor.footprint().lands.len(), 1);
}

#[test]
fn a_pad_that_changes_its_kind_gets_what_that_needs() {
    let mut editor = chip();
    let land = editor.footprint().lands[0].clone();
    let thru = Land {
        kind: LandKind::Thru,
        ..land.clone()
    };
    editor.set(PieceId::Land(0), Piece::Land(thru)).unwrap();
    let drill = editor.footprint().lands[0].drill.unwrap();
    assert!(drill.width > 0 && drill.width < land.size.width);
    let polygon = Land {
        shape: LandShape::Polygon,
        ..land.clone()
    };
    editor.set(PieceId::Land(0), Piece::Land(polygon)).unwrap();
    let is = &editor.footprint().lands[0];
    assert_eq!((is.drill, is.outline.corners.len()), (None, 4));
    let back = Land {
        shape: LandShape::Rect,
        ..is.clone()
    };
    editor.set(PieceId::Land(0), Piece::Land(back)).unwrap();
    assert_eq!(editor.footprint().lands[0], land);
}

#[test]
fn what_cannot_be_saved_is_refused() {
    let mut editor = chip();
    let land = editor.footprint().lands[0].clone();
    let mut fails = |land: Land| editor.set(PieceId::Land(0), Piece::Land(land)).unwrap_err();
    let number = |number: &str| Land {
        number: number.into(),
        ..land.clone()
    };
    for bad in ["", "a b", ":x"] {
        assert_eq!(fails(number(bad)), FootprintError::BadNumber(bad.into()));
    }
    let size = Size {
        width: 0,
        height: MM,
    };
    let flat = Land {
        size,
        ..land.clone()
    };
    assert_eq!(fails(flat), FootprintError::NoSize);
    let round = Land {
        corner: MM,
        ..land.clone()
    };
    assert_eq!(fails(round), FootprintError::Corner);
    assert_eq!(names(&editor), Vec::<&str>::new());
    let hole = Piece::Hole(Hole {
        at: mm(0, 0),
        drill: size,
        turn: 0,
    });
    assert_eq!(editor.add(hole).unwrap_err(), FootprintError::NoSize);
    let missing = editor.set(PieceId::Land(7), Piece::Land(land));
    assert_eq!(missing.unwrap_err(), FootprintError::Missing);
}

#[test]
fn texts_and_holes_are_drawn_where_they_are() {
    let mut editor = editor();
    let text = Text {
        text: "IN".into(),
        at: mm(5, 5),
        align: Align::Left,
        size: MM,
        turn: 0,
    };
    let ink = Ink {
        shape: InkShape::Text(text),
        width: MM / 10,
    };
    editor.add(Piece::Ink(ink)).unwrap();
    let area = editor.marks(PieceId::Ink(0))[0].area();
    assert_eq!(area.from.x, 5 * MM);
    assert!(area.from.y < 5 * MM && area.to.y > 5 * MM);
    let slot = Hole {
        at: mm(0, 0),
        drill: Size {
            width: 3 * MM,
            height: MM,
        },
        turn: 90_000,
    };
    editor.add(Piece::Hole(slot)).unwrap();
    let area = editor.marks(PieceId::Hole(0))[0].area();
    assert_eq!((area.to.x, area.to.y), (MM / 2, 3 * MM / 2));
    assert!(editor.area().is_some_and(|all| all.to.x > 5 * MM));
}

#[test]
fn pads_are_lined_up_and_spread() {
    let mut editor = editor();
    editor.set_tool(editor.land_tool(LandKind::Smd));
    for at in [mm(0, 0), mm(4, 1), mm(10, 3)] {
        editor.click(at, 0, false);
    }
    editor.set_tool(FootprintTool::Select);
    editor.select_all();
    editor.arrange(Arrangement::Middle);
    editor.arrange(Arrangement::Across);
    let places: Vec<Point> = editor
        .footprint()
        .lands
        .iter()
        .map(|land| land.at)
        .collect();
    let half = |x| Point {
        x: x * MM,
        y: 3 * MM / 2,
    };
    assert_eq!(places, [half(0), half(5), half(10)]);
    assert_eq!(names(&editor)[..2], ["Spread 3 pieces", "Align 3 pieces"]);
}

#[test]
fn a_ruler_finds_the_middles_of_pads_and_the_ends_of_lines() {
    let editor = chip();
    let near = |x: i64, y: i64| Point {
        x: x * MM + 120_000,
        y: y * MM + 60_000,
    };
    assert_eq!(editor.spot(near(-2, 0), MM / 4), mm(-2, 0));
    assert_eq!(editor.spot(near(3, -2), MM / 4), mm(3, -2));
    let on_grid = Point {
        x: 5_100_000,
        y: 5_100_000,
    };
    assert_eq!(editor.spot(near(5, 5), MM / 4), on_grid);
}

#[test]
fn the_name_and_the_texts_about_it_can_be_changed() {
    let mut editor = chip();
    editor.mark_saved();
    editor.set_about(Some("A chip".into()), Some("chip.step".into()));
    assert_eq!(names(&editor), ["Change properties"]);
    editor.undo();
    editor.rename("OTHER");
    assert!(editor.steps().is_changed());
    editor.redo();
    let footprint = editor.footprint();
    assert_eq!(
        (&*footprint.name, footprint.about.as_deref()),
        ("OTHER", Some("A chip"))
    );
}
