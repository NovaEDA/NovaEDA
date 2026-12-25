//! What a finished board looks like from outside.

#[path = "common/full.rs"]
mod full;

use std::collections::BTreeSet;

use full::{MM, id, is_near_edge, is_there, project, t};
use nova_core::{Area, Contour, Point, Project, Side, is_inside};
use nova_layout::fab::{Fabrication, Form, Sheet};
use nova_layout::{Cover, Island, Look};

fn look(project: &Project) -> Look {
    Look::new(project, &BTreeSet::new())
}

fn is_on(islands: &[Island], point: Point) -> bool {
    islands.iter().any(|island| {
        is_inside(point, &island.outline) && !island.holes.iter().any(|hole| is_inside(point, hole))
    })
}

/// What is at a point of a side, without the print.
fn cover_at(look: &Look, side: Side, point: Point) -> Vec<Cover> {
    let covers = look.side(side).iter();
    let covers = covers.filter(|(cover, islands)| *cover != Cover::Ink && is_on(islands, point));
    covers.map(|(cover, _)| *cover).collect()
}

#[test]
fn every_place_has_what_the_pictures_for_the_factory_say() {
    let project = project();
    let look = look(&project);
    let fab = Fabrication::new(&project);
    for side in [Side::Top, Side::Bottom] {
        let pieces = |sheet: Sheet| -> Vec<(bool, &Form)> {
            let mut pictures = fab.pictures.iter();
            let picture = pictures.find(|picture| picture.sheet == sheet).unwrap();
            let pieces = picture.pieces.iter();
            pieces.map(|piece| (piece.is_clear, &piece.form)).collect()
        };
        let copper = pieces(Sheet::Copper(side.into()));
        let (mask, ink) = (pieces(Sheet::Mask(side)), pieces(Sheet::Ink(side)));
        let print = &look.side(side).last().unwrap().1;
        let mut seen = BTreeSet::new();
        for x in (-1_000_000..31_000_000).step_by(170_003) {
            for y in (-3_000_000..21_000_000).step_by(130_007) {
                let point = Point { x, y };
                let covers = cover_at(&look, side, point);
                if !is_on(&look.body, point) {
                    assert_eq!(covers, [], "{point:?}");
                    assert!(!is_on(print, point), "{point:?}");
                    continue;
                }
                if [&copper, &mask, &ink]
                    .into_iter()
                    .any(|own| is_near_edge(own, point))
                {
                    continue;
                }
                let wanted = match (is_there(&copper, point), is_there(&mask, point)) {
                    (false, true) => Cover::Base,
                    (false, false) => Cover::Mask,
                    (true, false) => Cover::MaskedCopper,
                    (true, true) => Cover::Copper,
                };
                assert_eq!(covers, [wanted], "{point:?}");
                assert_eq!(is_on(print, point), is_there(&ink, point), "{point:?}");
                seen.insert(wanted);
            }
        }
        assert_eq!(seen.len(), 4, "{side:?}: {seen:?}");
    }
}

#[test]
fn nothing_is_there_twice_and_nothing_is_missing() {
    let look = look(&project());
    let size = |islands: &[Island]| islands.iter().map(Island::size).sum::<f64>();
    let whole = size(&look.body);
    for side in [Side::Top, Side::Bottom] {
        let covers = look.side(side).iter().filter(|(own, _)| *own != Cover::Ink);
        let sum: f64 = covers.map(|(_, islands)| size(islands)).sum();
        // Where lines are cut, places are rounded to whole nanometers.
        assert!(
            (sum / whole - 1.0).abs() < 1e-6,
            "{side:?}: {sum} of {whole}"
        );
    }
}

#[test]
fn only_holes_that_are_open_are_seen() {
    let mut project = project();
    let via = t(120, 90);
    let (screw, land) = (t(200, 150), t(50, 80));
    let before = look(&project);
    assert!(is_on(&before.body, via));
    assert!(!is_on(&before.body, screw) && !is_on(&before.body, land));
    project.board.rules.making.open_vias = true;
    let after = look(&project);
    assert!(!is_on(&after.body, via));
    // One that ends inside of the board does not go through it.
    assert!(is_on(&after.body, t(150, 90)));
}

#[test]
fn the_walls_go_around_the_board_and_have_copper_in_plated_holes() {
    let look = look(&project());
    let near = |wall: &&nova_layout::Wall, at: Point, by: i64| {
        (wall.from.x - at.x).abs() <= by && (wall.from.y - at.y).abs() <= by
    };
    let of = |at: Point, by: i64| -> Vec<bool> {
        let walls = look.walls.iter().filter(|wall| near(wall, at, by));
        walls.map(|wall| wall.is_plated).collect()
    };
    let screw = of(t(200, 150), 16 * MM / 10);
    assert!(screw.len() > 20 && screw.iter().all(|is_plated| !is_plated));
    let land = of(t(50, 80), 7 * MM / 10);
    assert!(land.len() > 8 && land.iter().all(|is_plated| *is_plated));
    // Each piece begins where another one ends.
    let ends: BTreeSet<_> = look
        .walls
        .iter()
        .map(|wall| (wall.to.x, wall.to.y))
        .collect();
    let is_closed = |wall: &nova_layout::Wall| ends.contains(&(wall.from.x, wall.from.y));
    assert!(look.walls.iter().all(is_closed));
}

#[test]
fn a_board_without_an_outline_is_as_large_as_what_is_on_it() {
    let mut project = project();
    project.board.outline = None;
    project.board.cuts.clear();
    let look = look(&project);
    assert!(look.notes.iter().any(|note| note.contains("no outline")));
    let Area { from, to } = look.area().unwrap();
    // The zone goes from 0.5 mm to 29 mm.
    assert!(from.x <= -MM / 2 && to.x >= 30 * MM, "{from:?} {to:?}");
    assert!(to.x < 32 * MM);

    let nothing = Look::new(&Project::default(), &BTreeSet::new());
    assert_eq!((nothing.area(), nothing.walls.len()), (None, 0));
}

#[test]
fn parts_take_the_room_that_their_footprint_says() {
    let mut project = project();
    let parts = |project: &Project, left_out: &[u128]| {
        let left_out = left_out.iter().map(|number| id(*number)).collect();
        Look::new(project, &left_out).parts
    };
    let all = parts(&project, &[]);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|bulk| bulk.height >= 2 * MM), "{all:?}");
    let some = parts(&project, &[2]);
    let ids: Vec<_> = some.iter().map(|bulk| bulk.part).collect();
    assert_eq!(ids, [id(1), id(3)]);
    assert_eq!(some[1].place.side, Side::Bottom);

    // A little smaller than what others have to stay out of.
    let footprint = &mut project.libraries.footprints[0];
    footprint.keepout = Some(Contour::rectangle(t(-20, -30), t(40, 50)));
    let bulk = &parts(&project, &[])[0];
    let quarter = MM / 4;
    let from = Point {
        x: -2 * MM + quarter,
        y: -3 * MM + quarter,
    };
    assert_eq!(bulk.area.from, from);
    // What has one land is a mark or a place to measure.
    project.libraries.footprints[0].lands.truncate(1);
    assert_eq!(parts(&project, &[]), []);
}
