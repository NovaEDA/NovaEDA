//! What is shown of a board, and moving what is on it.

use std::collections::BTreeSet;

use nova_core::{
    Alike, Arrangement, Array, Caption, Command, Contour, Drawing, FIRST_SHEET, Footprint, History,
    Id, Ink, InkShape, Keepout, Land, LandKind, LandShape, Layer, Object, Part, PlacedSymbol,
    Plane, Point, Project, Side, Size, Text, Track, Via, Zone,
};
use nova_layout::{
    ArrayError, BoardEditor, BoardItem, BoardTool, Figure, Film, Place, Step, UpdateOptions,
    films_of, object_of, update_board,
};

const MM: i64 = 1_000_000;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn item(number: u128) -> BoardItem {
    BoardItem::Object(id(number))
}

const TRACK: u128 = 1;
const VIA: u128 = 2;
const ZONE: u128 = 3;
const PART: u128 = 4;
const NOTE: u128 = 5;
const BACK_TRACK: u128 = 6;
const KEEPOUT: u128 = 7;

/// A board of four layers, 40 by 40 millimeters, with one thing of each kind
/// and a part `R1` at 20, 20 whose two pads are 2 mm apart from it.
fn project() -> Project {
    let mut project = Project::default();
    let land = |number: &str, at, kind| Land {
        number: number.into(),
        kind,
        shape: LandShape::Rect,
        at,
        size: Size {
            width: MM,
            height: MM,
        },
        drill: (kind == LandKind::Thru).then_some(Size {
            width: MM / 2,
            height: MM / 2,
        }),
        ..Land::default()
    };
    project.libraries.footprints.push(Footprint {
        name: "TWO".into(),
        lands: vec![
            land("1", mm(-2, 0), LandKind::Smd),
            land("2", mm(2, 0), LandKind::Thru),
        ],
        keepout: Some(Contour::rectangle(mm(-3, -1), mm(3, 1))),
        ..Footprint::default()
    });
    let board = &mut project.board;
    board.layers = 4;
    board.outline = Some(Contour::rectangle(mm(0, 0), mm(40, 40)));
    let track = |from, to, layer| Track {
        from,
        to,
        width: MM / 4,
        layer,
        net: Some("SDA".into()),
    };
    let tracks = [
        (id(TRACK), track(mm(5, 5), mm(10, 5), Layer::Top)),
        (id(BACK_TRACK), track(mm(8, 2), mm(8, 9), Layer::Inner(1))),
    ];
    board.tracks.extend(tracks);
    let via = Via {
        at: mm(10, 5),
        size: MM,
        drill: MM / 2,
        net: Some("SDA".into()),
        ..Via::default()
    };
    board.vias.insert(id(VIA), via);
    let zone = Zone {
        net: Some("GND".into()),
        layers: BTreeSet::from([Layer::Top, Layer::Inner(2)]),
        contour: Contour::rectangle(mm(1, 1), mm(39, 39)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    };
    board.zones.insert(id(ZONE), zone);
    let keepout = Keepout {
        contour: Contour::rectangle(mm(30, 30), mm(35, 35)),
        layers: BTreeSet::from([Layer::Bottom]),
        ..Keepout::default()
    };
    board.keepouts.insert(id(KEEPOUT), keepout);
    let part = Part {
        footprint: Some("TWO".into()),
        reference: "R1".into(),
        at: mm(20, 20),
        caption: Some(Caption {
            at: mm(0, -3),
            size: MM,
            turn: 0,
        }),
        nets: [("1", "/amp/IN"), ("2", "GND")]
            .map(|(land, net)| (land.to_string(), net.to_string()))
            .into(),
        ..Part::default()
    };
    board.parts.insert(id(PART), part);
    let note = Drawing {
        plane: Plane::Note,
        net: None,
        ink: Ink {
            shape: InkShape::Line {
                from: mm(5, 35),
                to: mm(10, 35),
            },
            width: 0,
        },
    };
    board.drawings.insert(id(NOTE), note);
    project
}

/// A design with its history and the editor of its board.
struct Desk {
    project: Project,
    history: History,
    editor: BoardEditor,
    revision: u64,
}

impl Desk {
    /// Clicks with the tool that selects.
    fn pick(&mut self, at: Point, add: bool) {
        let step = self.editor.click(&self.project, at, 0, add);
        assert_eq!(step, Ok(None));
    }

    fn new(project: Project) -> Self {
        Desk {
            editor: BoardEditor::new(&project, 0),
            project,
            history: History::default(),
            revision: 0,
        }
    }

    /// Does what the editor says, and returns the name of the step.
    fn take(&mut self, step: impl FnOnce(&mut BoardEditor, &Project) -> Option<Step>) -> String {
        let step = step(&mut self.editor, &self.project).expect("a step");
        (self.history)
            .execute_group(&mut self.project, step.name.clone(), step.commands)
            .expect("commands that fit the design");
        self.revision += 1;
        self.editor.follow(&self.project, self.revision);
        step.name
    }

    fn part(&self) -> &Part {
        &self.project.board.parts[&id(PART)]
    }
}

fn texts_on(desk: &Desk, film: Film) -> Vec<String> {
    let marks = desk.editor.scene().on(film).iter();
    let texts = marks.filter_map(|mark| match &mark.mark.figure {
        Figure::Text(text) | Figure::Letters { text, .. } => Some(text.text.clone()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn everything_is_on_its_film() {
    let desk = Desk::new(project());
    let scene = desk.editor.scene();
    let items = |film: Film| -> BTreeSet<BoardItem> {
        scene.on(film).iter().map(|mark| mark.item).collect()
    };
    let set = |items: &[BoardItem]| items.iter().copied().collect::<BTreeSet<_>>();
    let top = Film::Copper(Layer::Top);
    assert_eq!(items(top), set(&[item(TRACK), item(PART)]));
    let inner = Film::Copper(Layer::Inner(1));
    assert_eq!(items(inner), set(&[item(BACK_TRACK)]));
    assert_eq!(items(Film::Thru), set(&[item(VIA), item(PART)]));
    assert_eq!(items(Film::Drill), set(&[item(VIA), item(PART)]));
    assert_eq!(items(Film::Zone(Layer::Top)), set(&[item(ZONE)]));
    assert_eq!(items(Film::Zone(Layer::Inner(2))), set(&[item(ZONE)]));
    assert_eq!(items(Film::Zone(Layer::Bottom)), set(&[]));
    assert_eq!(items(Film::Barred(Layer::Bottom)), set(&[item(KEEPOUT)]));
    assert_eq!(items(Film::Edge), set(&[BoardItem::Outline]));
    assert_eq!(items(Film::Note), set(&[item(NOTE)]));
    assert_eq!(
        items(Film::Ink(Side::Top)),
        set(&[BoardItem::Caption(id(PART))])
    );
    // The zone is filled on both of its layers.
    assert_eq!(scene.fills.len(), 2);
    // The pads and the tracks have no other copper of their nets to go to.
    assert_eq!(scene.air.len(), 1, "{:?}", scene.air);
}

#[test]
fn lands_show_their_number_and_net() {
    let desk = Desk::new(project());
    let mut smd = texts_on(&desk, Film::Number(Some(Layer::Top)));
    smd.sort();
    assert_eq!(smd, ["1", "IN"]);
    let mut thru = texts_on(&desk, Film::Number(None));
    thru.sort();
    assert_eq!(thru, ["2", "GND"]);
}

#[test]
fn a_part_without_its_footprint_still_shows() {
    let mut project = project();
    project.libraries.footprints.clear();
    let desk = Desk::new(project);
    assert_eq!(texts_on(&desk, Film::Ink(Side::Top)), ["R1", "R1"]);
    assert_eq!(desk.editor.hit(mm(20, 20), 0), Some(item(PART)));
}

#[test]
fn the_layer_worked_on_is_drawn_above_the_others() {
    let mut desk = Desk::new(project());
    let order = |editor: &BoardEditor| -> Vec<Layer> {
        let copper = editor.films().filter_map(|film| match film {
            Film::Copper(layer) => Some(layer),
            _ => None,
        });
        copper.collect()
    };
    let (top, bottom) = (Layer::Top, Layer::Bottom);
    let (one, two) = (Layer::Inner(1), Layer::Inner(2));
    assert_eq!(order(&desk.editor), [bottom, two, one, top]);
    desk.editor.set_layer(one);
    assert_eq!(order(&desk.editor), [bottom, two, top, one]);
    desk.editor.set_layer(bottom);
    assert_eq!(order(&desk.editor), [top, one, two, bottom]);
    // Seen from the back, what is printed there is above the copper.
    let films = films_of([top, bottom].into_iter(), bottom);
    let place = |film: Film| films.iter().position(|other| *other == film);
    assert!(place(Film::Ink(Side::Bottom)) > place(Film::Copper(bottom)));
    assert!(place(Film::Ink(Side::Top)) < place(Film::Copper(top)));
}

#[test]
fn the_copper_worked_on_is_hit_first() {
    let mut desk = Desk::new(project());
    // Here two tracks cross.
    let crossing = mm(8, 5);
    assert_eq!(desk.editor.hit(crossing, 0), Some(item(TRACK)));
    desk.editor.set_layer(Layer::Inner(1));
    assert_eq!(desk.editor.hit(crossing, 0), Some(item(BACK_TRACK)));
    // A via is above the end of a track, on every layer.
    assert_eq!(desk.editor.hit(mm(10, 5), 0), Some(item(VIA)));
    // A part is hit on its pads and between them, but not beside it.
    assert_eq!(desk.editor.hit(mm(18, 20), 0), Some(item(PART)));
    assert_eq!(desk.editor.hit(mm(20, 20), 0), Some(item(PART)));
    assert_eq!(desk.editor.hit(mm(25, 25), 0), None);
    let caption = Some(BoardItem::Caption(id(PART)));
    assert_eq!(desk.editor.hit(mm(20, 17), 0), caption);
    // An area is hit at its edge, and so is the board.
    assert_eq!(desk.editor.hit(mm(1, 20), 0), Some(item(ZONE)));
    assert_eq!(desk.editor.hit(mm(0, 20), 0), Some(BoardItem::Outline));
    assert_eq!(desk.editor.hit(mm(10, 4), MM), Some(item(VIA)));
}

#[test]
fn clicks_select_one_thing_or_add_to_the_others() {
    let mut desk = Desk::new(project());
    let selected = |desk: &Desk| desk.editor.selection().iter().copied().collect::<Vec<_>>();
    desk.pick(mm(20, 20), false);
    assert_eq!(selected(&desk), [item(PART)]);
    desk.pick(mm(10, 5), true);
    assert_eq!(selected(&desk), [item(VIA), item(PART)]);
    desk.pick(mm(20, 20), true);
    assert_eq!(selected(&desk), [item(VIA)]);
    desk.pick(mm(25, 25), true);
    assert_eq!(selected(&desk), [item(VIA)]);
    desk.pick(mm(25, 25), false);
    assert_eq!(selected(&desk), []);
}

#[test]
fn what_is_hidden_cannot_be_hit_or_stay_selected() {
    let mut desk = Desk::new(project());
    desk.editor.select([item(TRACK), item(VIA)]);
    desk.editor.show(Film::Copper(Layer::Top), false);
    assert!(!desk.editor.is_shown(Film::Fill(Layer::Top)));
    assert!(!desk.editor.is_shown(Film::Number(Some(Layer::Top))));
    assert_eq!(desk.editor.selection(), &BTreeSet::from([item(VIA)]));
    assert_eq!(desk.editor.hit(mm(6, 5), 0), None);
    let all = desk.editor.hit_box(mm(-1, -1), mm(41, 41));
    assert!(!all.contains(&item(TRACK)));
    // The zone is still seen on its other layer, and the part by its hole.
    assert!(all.contains(&item(ZONE)) && all.contains(&item(PART)));
    // Working on a layer shows it.
    desk.editor.set_layer(Layer::Top);
    assert!(desk.editor.is_shown(Film::Copper(Layer::Top)));
}

#[test]
fn a_box_takes_what_is_inside_or_what_it_touches() {
    let desk = Desk::new(project());
    let (a, b) = (mm(4, 4), mm(9, 6));
    assert_eq!(desk.editor.hit_box(a, b), []);
    let mut touched = desk.editor.hit_box(b, a);
    touched.sort();
    // The zone is around the box, which counts as touching its rectangle.
    assert_eq!(
        touched,
        [
            BoardItem::Outline,
            item(TRACK),
            item(ZONE),
            item(BACK_TRACK)
        ]
    );
    assert_eq!(desk.editor.hit_box(a, mm(11, 6)), [item(TRACK), item(VIA)]);
}

#[test]
fn moving_goes_by_steps_of_the_grid() {
    let mut desk = Desk::new(project());
    desk.editor.select([item(PART)]);
    desk.editor.set_grid(MM);
    let by = Point {
        x: 2 * MM + 10,
        y: -400_000,
    };
    let name = desk.take(|editor, project| editor.move_selection(project, by));
    assert_eq!(name, "Move R1");
    assert_eq!(desk.part().at, mm(22, 20));
    // What was moved stays selected, and less than half a step is none.
    assert_eq!(desk.editor.selection().len(), 1);
    let by = Point { x: 400_000, y: 0 };
    assert_eq!(desk.editor.move_selection(&desk.project, by), None);

    desk.editor.select([item(TRACK), item(VIA)]);
    let name = desk.take(|editor, project| editor.move_selection(project, mm(0, 3)));
    assert_eq!(name, "Move 2 items");
    assert_eq!(desk.project.board.tracks[&id(TRACK)].from, mm(5, 8));
    assert_eq!(desk.project.board.vias[&id(VIA)].at, mm(10, 8));
    assert_eq!(desk.project.board.tracks[&id(BACK_TRACK)].from, mm(8, 2));
}

#[test]
fn four_turns_lead_back() {
    let mut desk = Desk::new(project());
    let before = desk.project.board.clone();
    let everything: Vec<BoardItem> = desk.editor.hit_box(mm(-1, -1), mm(41, 41));
    desk.editor.select(everything);
    assert_eq!(desk.editor.selection().len(), 9);
    desk.take(BoardEditor::rotate);
    assert_eq!(desk.part().turn, 90_000);
    assert_ne!(desk.project.board, before);
    for _ in 0..3 {
        desk.take(BoardEditor::rotate);
    }
    assert_eq!(desk.project.board, before);
    // A part alone turns about its origin.
    desk.editor.select([item(PART)]);
    let name = desk.take(BoardEditor::rotate);
    assert_eq!(name, "Rotate R1");
    assert_eq!((desk.part().at, desk.part().turn), (mm(20, 20), 90_000));
}

#[test]
fn flipping_changes_the_side_and_the_layers() {
    let mut desk = Desk::new(project());
    let before = desk.project.board.clone();
    desk.editor
        .select([item(PART), item(TRACK), item(BACK_TRACK), item(ZONE)]);
    // The same middle is kept for the way back.
    desk.take(BoardEditor::flip);
    let board = &desk.project.board;
    assert_eq!(board.parts[&id(PART)].side, Side::Bottom);
    assert_eq!(board.tracks[&id(TRACK)].layer, Layer::Bottom);
    assert_eq!(board.tracks[&id(BACK_TRACK)].layer, Layer::Inner(2));
    let layers = BTreeSet::from([Layer::Inner(1), Layer::Bottom]);
    assert_eq!(board.zones[&id(ZONE)].layers, layers);
    desk.take(BoardEditor::flip);
    assert_eq!(desk.project.board, before);
}

#[test]
fn the_pads_of_a_flipped_part_are_where_its_picture_was_mirrored() {
    let mut desk = Desk::new(project());
    let pads = |desk: &Desk| -> Vec<Point> {
        let place = Place::from(desk.part());
        [mm(-2, 0), mm(2, 1)].map(|at| place.point(at)).into()
    };
    desk.project.board.parts.get_mut(&id(PART)).unwrap().turn = 90_000;
    desk.editor.follow(&desk.project, 99);
    let before = pads(&desk);
    desk.editor.select([item(PART)]);
    desk.take(BoardEditor::flip);
    let mirrored: Vec<Point> = (before.iter())
        .map(|point| Point {
            x: 2 * mm(20, 0).x - point.x,
            y: point.y,
        })
        .collect();
    assert_eq!(pads(&desk), mirrored);
}

#[test]
fn a_reference_goes_where_it_is_moved_to() {
    let caption = BoardItem::Caption(id(PART));
    for side in [Side::Top, Side::Bottom] {
        let mut project = project();
        let part = project.board.parts.get_mut(&id(PART)).unwrap();
        (part.turn, part.side) = (270_000, side);
        let mut desk = Desk::new(project);
        let place = |desk: &Desk| {
            let at = desk.part().caption.unwrap().at;
            Place::from(desk.part()).point(at)
        };
        let before = place(&desk);
        desk.editor.select([caption]);
        let name = desk.take(|editor, project| editor.move_selection(project, mm(4, 1)));
        assert_eq!(name, "Move reference R1");
        let after = Point {
            x: before.x + 4 * MM,
            y: before.y + MM,
        };
        assert_eq!(place(&desk), after);
        assert_eq!(desk.part().at, mm(20, 20));
        // Its letters turn counter-clockwise as seen from the front.
        let turn = |desk: &Desk| {
            let marks = desk.editor.scene().on(Film::Ink(side)).iter();
            let mut text = marks.filter_map(|mark| match &mark.mark.figure {
                Figure::Letters { text, .. } => Some(text.clone()),
                _ => None,
            });
            let Text { turn, .. } = text.next_back().unwrap();
            turn
        };
        let first = turn(&desk);
        desk.take(BoardEditor::rotate);
        assert_eq!((turn(&desk) + 360_000 - first) % 180_000, 90_000);
    }
}

#[test]
fn references_go_with_their_parts() {
    let mut desk = Desk::new(project());
    let caption = BoardItem::Caption(id(PART));
    desk.editor.select([item(PART), caption]);
    let name = desk.take(|editor, project| editor.move_selection(project, mm(1, 0)));
    assert_eq!(name, "Move R1");
    assert_eq!(desk.part().caption.unwrap().at, mm(0, -3));
    // Taking away only the reference leaves the part.
    desk.editor.select([caption]);
    let name = desk.take(|editor, project| editor.delete_selection(project));
    assert_eq!(name, "Delete reference R1");
    assert_eq!(desk.part().caption, None);
    assert!(desk.editor.selection().is_empty());
    desk.editor.select([item(PART), BoardItem::Outline]);
    let name = desk.take(|editor, project| editor.delete_selection(project));
    assert_eq!(name, "Delete 2 items");
    assert!(desk.project.board.parts.is_empty() && desk.project.board.outline.is_none());
    assert_eq!(desk.editor.delete_selection(&desk.project), None);
}

#[test]
fn the_editor_follows_the_design() {
    let mut desk = Desk::new(project());
    desk.editor.set_layer(Layer::Inner(2));
    desk.editor.select([item(VIA)]);
    (desk.history)
        .execute_group(
            &mut desk.project,
            "Two layers",
            vec![Command::SetLayers(2), Command::Remove(id(VIA))],
        )
        .unwrap();
    // The same state is not looked at twice.
    desk.editor.follow(&desk.project, 0);
    assert_eq!(desk.editor.layers().len(), 4);
    desk.editor.follow(&desk.project, 1);
    assert_eq!(desk.editor.layers(), [Layer::Top, Layer::Bottom]);
    assert_eq!(desk.editor.layer(), Layer::Top);
    assert!(desk.editor.selection().is_empty());
}

#[test]
fn the_values_of_an_item_are_set_in_a_step() {
    let mut project = project();
    let editor = BoardEditor::new(&project, 0);
    let track = Track {
        width: MM,
        ..project.board.tracks[&id(TRACK)].clone()
    };
    let command = Command::Replace(id(TRACK), nova_core::Object::Track(track));
    let step = editor.set(&project, item(TRACK), command.clone()).unwrap();
    assert_eq!(step.name, "Change track SDA");
    (History::default().execute_group(&mut project, step.name, step.commands)).unwrap();
    assert_eq!(project.board.tracks[&id(TRACK)].width, MM);
    assert_eq!(editor.set(&project, item(999), command), None);
}

#[test]
fn a_net_is_shown_apart_from_the_others() {
    let mut project = project();
    let part = project.board.parts.get_mut(&id(PART)).unwrap();
    part.symbol = Some(id(77));
    part.nets = [("1".to_string(), "IN".to_string())].into();
    let mut editor = BoardEditor::new(&project, 0);
    let pad = part_of(&project).at;
    let one = Point {
        x: pad.x - 2 * MM,
        ..pad
    };
    assert_eq!(editor.net_at(&project, one, MM / 10).as_deref(), Some("IN"));
    assert_eq!(
        editor.pad_at(&project, one, MM / 10),
        Some((id(PART), "1".to_string()))
    );
    assert_eq!(
        editor.pad_area(&project, id(PART), "1").unwrap().from.x,
        one.x - MM / 2
    );
    assert_eq!(editor.pad_at(&project, pad, MM / 10), None);
    assert_eq!(editor.pad_area(&project, id(PART), "9"), None);

    editor.set_tool(BoardTool::Highlight);
    editor.click(&project, one, MM / 10, false).unwrap();
    assert_eq!(editor.highlight(), Some("IN"));
    assert!(editor.selection().is_empty());
    // It stays through changes, and goes once nothing else is to be put away.
    editor.follow(&project, 1);
    editor.cancel();
    assert_eq!(
        (editor.tool(), editor.highlight()),
        (&BoardTool::Select, Some("IN"))
    );
    editor.cancel();
    assert_eq!(editor.highlight(), None);
}

/// The board of [`project`] with two more parts beside `R1`.
fn three_parts() -> Desk {
    let mut project = project();
    let first = project.board.parts[&id(PART)].clone();
    for (number, reference, at) in [(11, "R2", mm(9, 12)), (12, "R3", mm(33, 14))] {
        let part = Part {
            reference: reference.into(),
            at,
            ..first.clone()
        };
        project.board.parts.insert(id(number), part);
    }
    Desk::new(project)
}

fn places(desk: &Desk) -> [Point; 3] {
    [PART, 11, 12].map(|number| desk.project.board.parts[&id(number)].at)
}

#[test]
fn parts_are_lined_up_and_spread() {
    let mut desk = three_parts();
    desk.editor.select([item(PART), item(11), item(12)]);
    let name = desk.take(|editor, project| editor.arrange(project, Arrangement::Top));
    assert_eq!(name, "Align 3 items");
    assert_eq!(places(&desk), [mm(20, 12), mm(9, 12), mm(33, 12)]);
    let name = desk.take(|editor, project| editor.arrange(project, Arrangement::Across));
    assert_eq!(name, "Spread 3 items");
    assert_eq!(places(&desk), [mm(21, 12), mm(9, 12), mm(33, 12)]);
    let again = desk.editor.arrange(&desk.project, Arrangement::Across);
    assert_eq!(again, None);
}

#[test]
fn a_locked_part_stays_where_it_is() {
    let mut desk = three_parts();
    desk.editor.select([item(PART), item(11)]);
    assert_eq!(
        desk.take(|editor, project| editor.toggle_lock(project)),
        "Lock 2 parts"
    );
    desk.editor.select([item(11)]);
    assert_eq!(
        desk.take(|editor, project| editor.toggle_lock(project)),
        "Unlock R2"
    );
    // One of two is locked, so both are after that.
    desk.editor.select([item(PART), item(11)]);
    let both = desk.editor.toggle_lock(&desk.project).unwrap();
    assert_eq!(
        (both.name.as_str(), both.commands.len()),
        ("Lock 2 parts", 1)
    );

    assert!(!desk.editor.is_all_held());
    desk.take(|editor, project| editor.move_selection(project, mm(1, 1)));
    assert_eq!(places(&desk), [mm(20, 20), mm(10, 13), mm(33, 14)]);
    desk.editor.select([item(PART)]);
    assert!(desk.editor.is_all_held());
    let editor = &mut desk.editor;
    assert_eq!(editor.move_selection(&desk.project, mm(1, 1)), None);
    assert_eq!(editor.rotate(&desk.project), None);
    assert_eq!(editor.flip(&desk.project), None);
    assert_eq!(editor.delete_selection(&desk.project), None);
    // Its reference can still be moved.
    editor.select([BoardItem::Caption(id(PART))]);
    assert!(editor.move_selection(&desk.project, mm(1, 1)).is_some());
}

#[test]
fn others_are_lined_up_with_a_part_that_is_locked() {
    let mut desk = three_parts();
    desk.editor.select([item(PART)]);
    desk.take(|editor, project| editor.toggle_lock(project));
    desk.editor.select([item(PART), item(11), item(12)]);
    desk.take(|editor, project| editor.arrange(project, Arrangement::Left));
    assert_eq!(places(&desk), [mm(20, 20), mm(20, 12), mm(20, 14)]);
}

/// The part `R1` with a track from its first pad, on the net of that, to 10,
/// 20 and from there on to 10, 30, and one from its second pad down to 22, 30.
fn wired() -> Desk {
    let mut project = project();
    let track = |from, to, net: &str| Track {
        from,
        to,
        width: MM / 4,
        layer: Layer::Top,
        net: Some(net.into()),
    };
    let tracks = [
        (id(20), track(mm(18, 20), mm(10, 20), "/amp/IN")),
        (id(21), track(mm(10, 20), mm(10, 30), "/amp/IN")),
        (id(22), track(mm(22, 30), mm(22, 20), "GND")),
    ];
    project.board.tracks.extend(tracks);
    Desk::new(project)
}

/// The ends of all tracks that are not of the net `SDA`, the left or upper
/// one of each first, in tenths of a millimeter.
fn ways(desk: &Desk) -> BTreeSet<[(i64, i64); 2]> {
    let tracks = desk.project.board.tracks.values();
    let tracks = tracks.filter(|track| track.net.as_deref() != Some("SDA"));
    let ends = tracks.map(|track| {
        let mut ends = [track.from, track.to].map(|at| (at.x / 100_000, at.y / 100_000));
        ends.sort_unstable();
        ends
    });
    ends.collect()
}

#[test]
fn tracks_go_along_with_the_part_that_they_end_at() {
    let mut desk = wired();
    desk.editor.select([item(PART)]);
    let name = desk.take(|editor, project| editor.move_selection(project, mm(2, 3)));
    assert_eq!(name, "Move R1");
    // They go on from where they came, and bend where they have to.
    let expected = [
        [(100, 200), (170, 200)],
        [(170, 200), (200, 230)],
        [(100, 200), (100, 300)],
        [(220, 250), (220, 300)],
        [(220, 250), (240, 230)],
    ];
    assert_eq!(ways(&desk), expected.into());
    let tracks = &desk.project.board.tracks;
    assert!(tracks.contains_key(&id(20)) && tracks.contains_key(&id(22)));
    assert!(tracks.values().all(|track| track.width == MM / 4));
    // One step takes all of it back.
    desk.history.undo(&mut desk.project).unwrap();
    assert_eq!(desk.project, wired().project);
}

#[test]
fn tracks_go_along_with_a_turned_part_and_a_moved_via() {
    let mut desk = wired();
    desk.editor.select([item(PART)]);
    desk.take(BoardEditor::rotate);
    // The first pad is below the part now, and the second one above.
    assert!(ways(&desk).iter().any(|[_, to]| *to == (200, 220)));
    assert!(ways(&desk).iter().any(|[from, _]| *from == (200, 180)));

    let mut desk = Desk::new(project());
    desk.editor.select([item(VIA)]);
    desk.take(|editor, project| editor.move_selection(project, mm(5, 0)));
    let track = &desk.project.board.tracks[&id(TRACK)];
    assert_eq!((track.from, track.to), (mm(5, 5), mm(15, 5)));
    assert_eq!(desk.project.board.tracks.len(), 2);
}

#[test]
fn a_track_between_two_things_that_move_goes_with_them() {
    let mut desk = wired();
    let via = Via {
        at: mm(10, 20),
        size: MM,
        drill: MM / 2,
        net: Some("/amp/IN".into()),
        ..Via::default()
    };
    desk.project.board.vias.insert(id(30), via);
    desk.editor = BoardEditor::new(&desk.project, 0);
    desk.editor.select([item(PART), item(30)]);
    let trails = desk.editor.trails(&desk.project, mm(1, 0));
    assert_eq!(trails[&id(20)].len(), 1);
    let track = &trails[&id(20)][0];
    assert_eq!((track.from, track.to), (mm(19, 20), mm(11, 20)));
    // A track that nothing is left of is taken away.
    desk.editor.select([item(PART)]);
    let trails = desk.editor.trails(&desk.project, mm(-8, 0));
    assert!(trails[&id(20)].is_empty());

    desk.editor.set_trailing(false);
    assert!(desk.editor.trails(&desk.project, mm(1, 0)).is_empty());
    desk.take(|editor, project| editor.move_selection(project, mm(1, 0)));
    assert_eq!(ways(&desk), ways(&wired()));
}

#[test]
fn all_that_is_alike_is_selected() {
    let mut desk = three_parts();
    for (number, value) in [(PART, "10k"), (11, "10k"), (12, "1k")] {
        let symbol = PlacedSymbol {
            value: value.into(),
            ..symbol()
        };
        (desk.project.schematic.symbols).insert(id(100 + number), symbol);
        let part = desk.project.board.parts.get_mut(&id(number)).unwrap();
        part.symbol = Some(id(100 + number));
    }
    let other = desk.project.board.parts.get_mut(&id(11)).unwrap();
    other.footprint = None;
    desk.editor = BoardEditor::new(&desk.project, 0);
    desk.editor.select([item(PART)]);
    desk.editor.select_alike(&desk.project, Alike::Value);
    assert_eq!(*desk.editor.selection(), [item(PART), item(11)].into());
    desk.editor.select([item(PART)]);
    desk.editor.select_alike(&desk.project, Alike::Footprint);
    assert_eq!(*desk.editor.selection(), [item(PART), item(12)].into());

    desk.editor.select([item(TRACK)]);
    desk.editor.select_alike(&desk.project, Alike::Net);
    let net = [item(TRACK), item(VIA), item(BACK_TRACK)];
    assert_eq!(*desk.editor.selection(), net.into());
}

fn symbol() -> PlacedSymbol {
    PlacedSymbol {
        sheet: FIRST_SHEET,
        lib: None,
        unit: None,
        reference: "R1".into(),
        value: String::new(),
        footprint: None,
        fields: Default::default(),
        at: Point::default(),
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    }
}

#[test]
fn a_ruler_finds_middles_ends_and_corners() {
    let desk = Desk::new(project());
    let near = |x, y| Point {
        x: x * MM + 230_000,
        y: y * MM - 170_000,
    };
    for place in [
        mm(18, 20),
        mm(22, 20),
        mm(5, 5),
        mm(10, 5),
        mm(0, 0),
        mm(40, 40),
    ] {
        let at = near(place.x / MM, place.y / MM);
        assert_eq!(desk.editor.spot(&desk.project, at, MM / 2), place);
    }
    let nothing = near(15, 30);
    let on_grid = Point {
        x: 15_200_000,
        y: 29_800_000,
    };
    assert_eq!(desk.editor.spot(&desk.project, nothing, MM / 2), on_grid);
}

fn part_of(project: &Project) -> &Part {
    &project.board.parts[&id(PART)]
}

#[test]
fn a_change_beside_the_board_does_not_look_at_it_again() {
    let mut project = project();
    let mut editor = BoardEditor::new(&project, 0);
    let place = |editor: &BoardEditor| std::ptr::from_ref(&editor.scene().marks()[0]);
    let before = place(&editor);
    project.name = "other".into();
    editor.follow(&project, 1);
    assert_eq!(editor.revision(), 1);
    assert_eq!(place(&editor), before);
    // A footprint that it uses is a part of it.
    project.libraries.footprints[0].lands.pop();
    let count = editor.scene().marks().len();
    editor.follow(&project, 2);
    assert!(editor.scene().marks().len() < count);
}

/// The objects that the last step put on the board.
fn selected(desk: &Desk) -> Vec<Object> {
    let ids = desk.editor.selection().iter().filter_map(|item| item.id());
    let objects = ids.map(|id| object_of(&desk.project.board, id).expect("it is there"));
    objects.collect()
}

#[test]
fn copper_is_pasted_with_its_net_where_the_pointer_is() {
    let mut desk = Desk::new(project());
    // Without anything selected there is nothing to copy, nor to paste.
    assert_eq!(desk.editor.copy(), 0);
    assert_eq!(desk.editor.paste(&desk.project, mm(0, 0)), None);
    assert_eq!(desk.editor.duplicate(&desk.project), None);

    desk.editor.select([item(TRACK), item(VIA)]);
    assert_eq!(desk.editor.copy(), 2);
    // The outline and a reference alone cannot be copied, so the others stay.
    desk.editor
        .select([BoardItem::Outline, BoardItem::Caption(id(PART))]);
    assert_eq!(desk.editor.copy(), 0);
    let before = desk.project.clone();
    let name = desk.take(|editor, project| editor.paste(project, mm(15, 25)));
    assert_eq!(name, "Paste 2 items");

    // The upper edge of the via and the left end of the track were the corner.
    let by = |point: Point| Point {
        x: point.x + 10 * MM + MM / 10,
        y: point.y + 20 * MM + MM / 2,
    };
    let track = Object::Track(Track {
        from: by(mm(5, 5)),
        to: by(mm(10, 5)),
        ..before.board.tracks[&id(TRACK)].clone()
    });
    let via = Object::Via(Via {
        at: by(mm(10, 5)),
        ..before.board.vias[&id(VIA)].clone()
    });
    let pasted = selected(&desk);
    assert_eq!(pasted.len(), 2);
    assert!(pasted.contains(&track) && pasted.contains(&via));
    assert_eq!(desk.project.board.tracks.len(), 3);
    // It is one step.
    desk.history.undo(&mut desk.project).unwrap();
    assert_eq!(desk.project, before);
}

#[test]
fn a_duplicate_is_beside_the_original() {
    let mut desk = Desk::new(project());
    for (of, name) in [
        (NOTE, "Duplicate drawing"),
        (ZONE, "Duplicate zone GND"),
        (KEEPOUT, "Duplicate keepout"),
        (PART, "Duplicate R2"),
    ] {
        desk.editor.select([item(of)]);
        let before = desk.editor.scene().area_of(item(of)).unwrap();
        assert_eq!(desk.take(BoardEditor::duplicate), name);
        let copy = *desk.editor.selection().first().unwrap();
        assert_ne!(copy, item(of));
        let after = desk.editor.scene().area_of(copy).unwrap();
        assert_eq!(after.from.y, before.from.y, "{name}");
        let apart = after.from.x - before.to.x;
        assert!((MM..=MM + 100_000).contains(&apart), "{name}: {apart}");
    }
    // What was copied before is not touched by it.
    assert_eq!(desk.editor.paste(&desk.project, mm(0, 0)), None);
}

fn grid(columns: usize, rows: usize, pitch: Point) -> Array {
    Array::Grid {
        columns,
        rows,
        pitch,
    }
}

#[test]
fn copper_is_repeated_in_columns_and_rows() {
    let mut desk = Desk::new(project());
    let before = desk.project.clone();
    let array = grid(3, 2, mm(2, 3));
    assert_eq!(desk.editor.repeat(&desk.project, &array), Ok(None));
    desk.editor.select([item(VIA), BoardItem::Outline]);
    let name = desk.take(|editor, project| editor.repeat(project, &array).unwrap());
    assert_eq!(name, "Repeat via SDA");
    let vias = desk.project.board.vias.values();
    let mut places: Vec<Point> = vias.map(|via| via.at).collect();
    places.sort_by_key(|at| (at.y, at.x));
    let at = before.board.vias[&id(VIA)].at;
    let expected = [(0, 0), (2, 0), (4, 0), (0, 3), (2, 3), (4, 3)].map(|(x, y)| Point {
        x: at.x + x * MM,
        y: at.y + y * MM,
    });
    assert_eq!(places, expected);
    assert!((desk.project.board.vias.values()).all(|via| via.net.as_deref() == Some("SDA")));
    // The first one is one of them.
    assert_eq!(desk.editor.selection().len(), 7);
    desk.history.undo(&mut desk.project).unwrap();
    assert_eq!(desk.project, before);

    let many = desk.editor.repeat(&desk.project, &grid(200, 200, mm(1, 1)));
    assert_eq!(many, Err(ArrayError::TooMany));
}

#[test]
fn parts_are_repeated_around_a_point() {
    let mut desk = Desk::new(project());
    desk.editor.select([item(PART)]);
    let array = |turns| Array::Circle {
        center: mm(20, 10),
        count: 4,
        step: None,
        turns,
    };
    let name = desk.take(|editor, project| editor.repeat(project, &array(true)).unwrap());
    assert_eq!(name, "Repeat R1");
    let places = |desk: &Desk| {
        let parts = desk.project.board.parts.values();
        let places = parts.map(|part| (part.reference.clone(), part.at, part.turn));
        let mut places: Vec<_> = places.collect();
        places.sort_by(|a, b| a.0.cmp(&b.0));
        places
    };
    let first = desk.part().turn;
    let expected = [
        ("R1".to_string(), mm(20, 20), first),
        ("R2".to_string(), mm(30, 10), first + 90_000),
        ("R3".to_string(), mm(20, 0), first + 180_000),
        ("R4".to_string(), mm(10, 10), first + 270_000),
    ];
    assert_eq!(places(&desk), expected);

    desk.history.undo(&mut desk.project).unwrap();
    desk.editor = BoardEditor::new(&desk.project, 0);
    desk.editor.select([item(PART)]);
    desk.take(|editor, project| editor.repeat(project, &array(false)).unwrap());
    let expected = expected.map(|(name, at, _)| (name, at, first));
    assert_eq!(places(&desk), expected);
}

/// Some more parts `R2`, `R10` and `R9`, of which the last is locked.
fn with_more_parts() -> Desk {
    let mut project = project();
    let first = project.board.parts[&id(PART)].clone();
    for (number, reference, at) in [
        (60, "R2", mm(3, 30)),
        (61, "R10", mm(9, 31)),
        (62, "R9", mm(30, 30)),
    ] {
        let part = Part {
            reference: reference.into(),
            at,
            locked: reference == "R9",
            ..first.clone()
        };
        project.board.parts.insert(id(number), part);
    }
    Desk::new(project)
}

#[test]
fn parts_are_put_in_the_order_of_their_references() {
    let mut desk = with_more_parts();
    let place = |desk: &Desk, number| {
        let part = &desk.project.board.parts[&id(number)];
        (part.at, part.turn)
    };
    let turn = desk.part().turn;
    desk.editor.select([PART, 60, 61, 62, VIA].map(item));
    let few = desk.editor.lay_out(&desk.project, &grid(3, 1, mm(1, 1)));
    let error = few.unwrap_err();
    assert_eq!(error.to_string(), "there is room for only 3 of the 4 parts");
    let array = grid(2, 2, mm(8, 5));
    let name = desk.take(|editor, project| editor.lay_out(project, &array).unwrap());
    assert_eq!(name, "Arrange 4 items");
    assert_eq!(place(&desk, PART), (mm(20, 20), turn));
    assert_eq!(place(&desk, 60), (mm(28, 20), turn));
    // The locked one keeps its place, and `R10` comes after it.
    assert_eq!(place(&desk, 62), (mm(30, 30), turn));
    assert_eq!(place(&desk, 61), (mm(28, 25), turn));
    assert_eq!(desk.project.board.parts.len(), 4);

    // Around a point they turn as the first one does, however they were.
    let parts = &mut desk.project.board.parts;
    parts.get_mut(&id(60)).unwrap().turn = 45_000;
    parts.get_mut(&id(61)).unwrap().turn = 300_000;
    desk.editor = BoardEditor::new(&desk.project, 0);
    desk.editor.select([PART, 60, 61].map(item));
    let circle = Array::Circle {
        center: mm(20, 10),
        count: 3,
        step: Some(90_000),
        turns: true,
    };
    desk.take(|editor, project| editor.lay_out(project, &circle).unwrap());
    assert_eq!(place(&desk, 60), (mm(30, 10), turn + 90_000));
    assert_eq!(place(&desk, 61), (mm(20, 0), turn + 180_000));
}

#[test]
fn tracks_go_along_with_parts_that_are_put_in_order() {
    let mut desk = with_more_parts();
    let track = Track {
        // From the left pad of `R2`.
        from: mm(1, 30),
        to: mm(1, 35),
        width: MM / 4,
        layer: Layer::Top,
        net: Some("/amp/IN".into()),
    };
    desk.project.board.tracks.insert(id(70), track);
    desk.editor = BoardEditor::new(&desk.project, 0);
    desk.editor.select([PART, 60].map(item));
    let turn = desk.part().turn;
    assert_eq!((turn, desk.editor.is_trailing()), (0, true));
    desk.take(|editor, project| editor.lay_out(project, &grid(2, 1, mm(8, 5))).unwrap());
    let tracks = &desk.project.board.tracks;
    let new: Vec<&Track> = tracks
        .values()
        .filter(|track| track.net.as_deref() == Some("/amp/IN"))
        .collect();
    let ends = new.iter().flat_map(|track| [track.from, track.to]);
    assert!(ends.clone().any(|end| end == mm(26, 20)), "{new:?}");
    assert!(ends.clone().any(|end| end == mm(1, 35)), "{new:?}");
}

#[test]
fn a_symbol_has_one_part_on_the_board() {
    let mut desk = Desk::new(project());
    let symbols = &mut desk.project.schematic.symbols;
    symbols.insert(id(50), symbol());
    // The number is taken, although it has no part.
    let other = PlacedSymbol {
        reference: "R2".into(),
        ..symbol()
    };
    symbols.insert(id(51), other);
    desk.project.board.parts.get_mut(&id(PART)).unwrap().symbol = Some(id(50));
    desk.editor = BoardEditor::new(&desk.project, 0);
    let original = desk.part().clone();

    // Beside the original, a copy is of the board alone.
    desk.editor.select([item(PART)]);
    assert_eq!(desk.editor.copy(), 1);
    let name = desk.take(|editor, project| editor.paste(project, mm(5, 25)));
    assert_eq!(name, "Paste R3");
    let [Object::Part(copy)] = &selected(&desk)[..] else {
        panic!("a part");
    };
    let expected = Part {
        symbol: None,
        reference: "R3".into(),
        at: copy.at,
        ..original.clone()
    };
    assert_eq!(*copy, expected);
    // The schematic has nothing to say about it.
    let update = update_board(&desk.project, UpdateOptions::default());
    let about: Vec<Option<Id>> = update.changes.iter().map(|change| change.part).collect();
    let ids: Vec<Option<Id>> = desk.editor.selection().iter().map(|it| it.id()).collect();
    assert!(!about.contains(&ids[0]), "{:?}", update.changes);

    // What was cut out comes back as what it was, once.
    desk.editor
        .select([item(PART), BoardItem::Caption(id(PART))]);
    assert_eq!(desk.take(BoardEditor::cut), "Cut R1");
    assert!(!desk.project.board.parts.contains_key(&id(PART)));
    for (name, symbol) in [("Paste R1", Some(id(50))), ("Paste R4", None)] {
        assert_eq!(
            desk.take(|editor, project| editor.paste(project, mm(5, 5))),
            name
        );
        let [Object::Part(part)] = &selected(&desk)[..] else {
            panic!("a part");
        };
        assert_eq!((part.symbol, &part.nets), (symbol, &original.nets));
    }
}

#[test]
fn what_is_locked_is_copied_but_not_cut() {
    let mut desk = three_parts();
    desk.editor.select([item(PART)]);
    desk.take(|editor, project| editor.toggle_lock(project));
    assert_eq!(desk.editor.cut(&desk.project), None);
    desk.editor
        .select([item(PART), item(11), BoardItem::Outline]);
    assert_eq!(desk.take(BoardEditor::cut), "Cut R2");
    assert!(desk.part().locked && desk.project.board.outline.is_some());

    desk.editor.select([item(PART)]);
    assert_eq!(desk.take(BoardEditor::duplicate), "Duplicate R2");
    let [Object::Part(copy)] = &selected(&desk)[..] else {
        panic!("a part");
    };
    // It would else be in the way for good.
    assert!(!copy.locked);
}
