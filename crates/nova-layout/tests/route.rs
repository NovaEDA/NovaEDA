//! The tools that draw on a board.

use std::collections::BTreeSet;

use nova_core::{
    Barred, Command, Contour, CustomRule, Footprint, History, Id, InkShape, Keepout, Land,
    LandKind, Layer, NetClass, Object, Part, PenKind, Plane, Point, Project, Quantity, Rules, Side,
    Size, Sizes, Span, Track, Via, Zone,
};
use nova_layout::{Blob, BoardEditor, BoardItem, BoardTool, DrawnAs, Owner, RouteMode, Step};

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

/// A design with its board, and how it is worked on.
struct Bench {
    project: Project,
    editor: BoardEditor,
    revision: u64,
}

impl Bench {
    /// A board of 60 by 40 millimeters with two layers. `R1` is at 10, 10 and
    /// `R2` at 30, 20; pads `1` are 2 mm left of that and on the net `A`, pads
    /// `2` right of it and on `B`. Pads `3` go through the board, 4 mm below
    /// the middle, and are on `C`.
    fn new() -> Self {
        let mut project = Project::default();
        let land = |number: &str, at, kind| Land {
            number: number.into(),
            kind,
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
            name: "THREE".into(),
            lands: vec![
                land("1", mm(-2, 0), LandKind::Smd),
                land("2", mm(2, 0), LandKind::Smd),
                land("3", mm(0, 4), LandKind::Thru),
            ],
            ..Footprint::default()
        });
        let board = &mut project.board;
        board.outline = Some(Contour::rectangle(mm(0, 0), mm(60, 40)));
        for (number, at) in [(1, mm(10, 10)), (2, mm(30, 20))] {
            let nets = [("1", "A"), ("2", "B"), ("3", "C")];
            let part = Part {
                footprint: Some("THREE".into()),
                reference: format!("R{number}"),
                at,
                nets: (nets.map(|(land, net)| (land.to_string(), net.to_string()))).into(),
                ..Part::default()
            };
            board.parts.insert(id(number), part);
        }
        board.rules.defaults = Sizes {
            clearance: MM / 5,
            width: MM / 4,
            via: MM,
            drill: MM / 2,
        };
        let mut editor = BoardEditor::new(&project, 0);
        editor.set_mode(RouteMode::Stop);
        Bench {
            editor,
            project,
            revision: 0,
        }
    }

    /// The same, with other copper on it, where tracks go around that.
    fn around(objects: Vec<Object>) -> Self {
        let mut bench = Bench::new();
        let commands = objects.into_iter().enumerate();
        let commands = commands.map(|(at, object)| Command::Add(id(100 + at as u128), object));
        bench.take(Step {
            name: String::new(),
            commands: commands.collect(),
        });
        bench.editor.set_mode(RouteMode::Around);
        bench
    }

    /// The tracks of a net.
    fn of(&self, net: &str) -> Vec<&Track> {
        let mut tracks = self.tracks();
        tracks.retain(|track| track.net.as_deref() == Some(net));
        tracks
    }

    /// Fails if copper is nearer to other copper or to the edge than it may
    /// be.
    fn check(&self) {
        let metal = &self.editor.scene().metal;
        let edges: Vec<Blob> = (Contour::rectangle(mm(0, 0), mm(60, 40)).points().windows(2))
            .map(|ends| Blob::line(ends[0], ends[1], 0))
            .collect();
        let limits = self.project.board.rules.limits;
        for (number, one) in metal.copper.iter().enumerate() {
            for two in &metal.copper[number + 1..] {
                if one.net != two.net && !one.layers.common(two.layers).is_empty() {
                    let gap = one.blob.gap(&two.blob).width;
                    assert!(
                        gap >= (MM / 5) as f64 - 1_000.0,
                        "{one:?} and {two:?}: {gap}"
                    );
                }
            }
            if !matches!(one.owner, Owner::Land(..)) {
                for edge in &edges {
                    let gap = one.blob.gap(edge).width;
                    assert!(gap >= limits.edge_clearance as f64 - 1_000.0);
                }
            }
        }
        for (number, one) in metal.bores.iter().enumerate() {
            for two in &metal.bores[number + 1..] {
                let gap = one.blob.gap(&two.blob).width;
                assert!(
                    gap >= limits.hole_gap as f64 - 1_000.0,
                    "{one:?} and {two:?}"
                );
            }
        }
    }

    fn with(object: Object) -> Self {
        let mut bench = Bench::new();
        bench.take(Step {
            name: String::new(),
            commands: vec![Command::Add(id(100), object)],
        });
        bench
    }

    fn take(&mut self, step: Step) {
        let mut history = History::default();
        (history.execute_group(&mut self.project, step.name, step.commands)).unwrap();
        self.revision += 1;
        self.editor.follow(&self.project, self.revision);
    }

    /// Changes the rules of the board.
    fn rule(&mut self, change: impl FnOnce(&mut Rules)) {
        let mut rules = self.project.board.rules.clone();
        change(&mut rules);
        self.take(Step {
            name: String::new(),
            commands: vec![Command::SetRules(rules)],
        });
    }

    /// Clicks, and does what comes of it.
    fn click(&mut self, at: Point) -> Result<Option<String>, String> {
        let step = self.editor.click(&self.project, at, 0, false)?;
        Ok(self.done(step))
    }

    fn done(&mut self, step: Option<Step>) -> Option<String> {
        let step = step?;
        let name = step.name.clone();
        self.take(step);
        Some(name)
    }

    fn route(&mut self) {
        self.editor.set_tool(BoardTool::Route(None));
    }

    fn tracks(&self) -> Vec<&Track> {
        self.project.board.tracks.values().collect()
    }

    /// How many connections of a net are open.
    fn open(&self, net: &str) -> usize {
        let scene = self.editor.scene();
        let number = scene.metal.net(net);
        let air = scene.air.iter();
        air.filter(|air| Some(air.net) == number).count()
    }
}

/// Whether a track goes along the grid or halfway between.
fn is_neat(track: &Track) -> bool {
    let (x, y) = (
        track.from.x.abs_diff(track.to.x),
        track.from.y.abs_diff(track.to.y),
    );
    (x == 0 || y == 0 || x == y) && x + y > 0
}

#[test]
fn a_route_goes_from_pad_to_pad() {
    let mut bench = Bench::new();
    assert_eq!(bench.open("A"), 1);
    bench.route();
    // Beside the middle of the pad is as good.
    let near = Point {
        x: 8 * MM + 200_000,
        y: 10 * MM - 300_000,
    };
    assert_eq!(bench.click(near), Ok(None));
    assert!(bench.editor.is_routing());
    assert_eq!(bench.click(mm(28, 20)), Ok(Some("Route A".into())));
    assert!(!bench.editor.is_routing());
    assert_eq!(bench.open("A"), 0);
    let tracks = bench.tracks();
    assert_eq!(tracks.len(), 2);
    for track in tracks {
        assert!(is_neat(track), "{track:?}");
        assert_eq!((track.width, track.layer), (MM / 4, Layer::Top));
        assert_eq!(track.net.as_deref(), Some("A"));
    }
}

#[test]
fn clicks_on_the_way_fix_what_is_drawn() {
    let mut bench = Bench::new();
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    assert_eq!(bench.click(mm(8, 25)), Ok(None));
    assert_eq!(bench.click(mm(8, 30)), Ok(None));
    // The last one is taken back, and set elsewhere.
    assert!(bench.editor.step_back());
    assert_eq!(bench.click(mm(20, 28)), Ok(None));
    assert!(bench.click(mm(28, 20)).unwrap().is_some());
    let tracks = bench.tracks();
    let passes = |point: Point| {
        tracks
            .iter()
            .any(|track| track.from == point || track.to == point)
    };
    assert!(passes(mm(8, 25)) && passes(mm(20, 28)) && !passes(mm(8, 30)));
    assert!(tracks.iter().all(|track| is_neat(track)));
    assert_eq!(bench.open("A"), 0);
}

#[test]
fn straight_lines_become_one_track() {
    let mut bench = Bench::new();
    bench.route();
    for y in [10, 15, 20, 25] {
        bench.click(mm(8, y)).unwrap();
    }
    // A second click in one place ends it there.
    assert_eq!(bench.click(mm(8, 25)), Ok(Some("Route A".into())));
    let tracks = bench.tracks();
    assert_eq!(tracks.len(), 1);
    assert_eq!((tracks[0].from, tracks[0].to), (mm(8, 10), mm(8, 25)));
}

#[test]
fn a_route_is_ended_or_given_up() {
    let mut bench = Bench::new();
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 25)).unwrap();
    let step = bench.editor.finish(&bench.project);
    assert_eq!(bench.done(step), Some("Route A".into()));
    assert_eq!(bench.tracks().len(), 1);

    bench.click(mm(8, 25)).unwrap();
    bench.click(mm(20, 25)).unwrap();
    bench.editor.cancel();
    assert!(!bench.editor.is_routing());
    // The tool stays in hand until the next time.
    assert!(matches!(bench.editor.tool(), BoardTool::Route(None)));
    bench.editor.cancel();
    assert!(matches!(bench.editor.tool(), BoardTool::Select));
    assert_eq!(bench.tracks().len(), 1);
    assert_eq!(bench.editor.finish(&bench.project), None);
}

#[test]
fn a_via_leads_to_another_layer() {
    let mut bench = Bench::new();
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let to = Layer::Bottom;
    (bench.editor.go_to_layer(&bench.project, mm(8, 25), 0, to)).unwrap();
    assert_eq!(bench.editor.layer(), Layer::Bottom);
    bench.click(mm(28, 25)).unwrap();
    // The pad is on the front only, so the end is not at it.
    assert_eq!(bench.click(mm(28, 20)), Ok(None));
    (bench
        .editor
        .go_to_layer(&bench.project, mm(28, 23), 0, Layer::Top))
    .unwrap();
    assert!(bench.click(mm(28, 20)).unwrap().is_some());
    let vias: Vec<&Via> = bench.project.board.vias.values().collect();
    assert_eq!(vias.len(), 2);
    for via in vias {
        assert_eq!((via.size, via.drill), (MM, MM / 2));
        assert_eq!((via.from, via.to), (Layer::Top, Layer::Bottom));
        assert_eq!(via.net.as_deref(), Some("A"));
    }
    assert!(
        bench
            .tracks()
            .iter()
            .any(|track| track.layer == Layer::Bottom)
    );
    assert_eq!(bench.open("A"), 0);
}

#[test]
fn a_route_begins_on_the_layer_of_what_is_there() {
    let mut bench = Bench::new();
    bench.route();
    bench.editor.set_layer(Layer::Bottom);
    // Through pads are on every layer, others are not.
    bench.click(mm(10, 14)).unwrap();
    assert_eq!(bench.editor.layer(), Layer::Bottom);
    bench.editor.cancel();
    bench.click(mm(8, 10)).unwrap();
    assert_eq!(bench.editor.layer(), Layer::Top);
}

/// A track of the net `B` from top to bottom, right of `R1`.
fn fence(layer: Layer) -> Object {
    Object::Track(Track {
        from: mm(20, 1),
        to: mm(20, 39),
        width: MM,
        layer,
        net: Some("B".into()),
    })
}

#[test]
fn what_is_too_near_to_others_is_refused() {
    let mut bench = Bench::with(fence(Layer::Top));
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 15)).unwrap();
    let error = bench.click(mm(28, 20)).unwrap_err();
    assert!(error.contains("track (B)"), "{error}");
    // It can go on, up to where it is far enough: half of each width and the
    // clearance.
    assert!(bench.editor.is_routing());
    bench.click(mm(8, 30)).unwrap();
    let nearest = 20 * MM - MM / 2 - MM / 8 - MM / 5;
    let at = |x| Point { x, y: 30 * MM };
    bench.editor.set_grid(1);
    assert!(bench.click(at(nearest + 2_000)).is_err());
    assert_eq!(bench.click(at(nearest)), Ok(None));
    // On the other side nothing is in the way.
    let mut bench = Bench::with(fence(Layer::Bottom));
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    assert!(bench.click(mm(28, 20)).unwrap().is_some());
}

#[test]
fn the_other_bend_is_taken_if_one_is_blocked() {
    for (post, otherwise) in [(mm(18, 15), false), (mm(18, 20), true)] {
        let post = Object::Via(Via {
            at: post,
            size: MM,
            drill: MM / 2,
            net: Some("B".into()),
            ..Via::default()
        });
        let mut bench = Bench::with(post);
        bench.route();
        bench.click(mm(8, 10)).unwrap();
        bench.click(mm(8, 15)).unwrap();
        if otherwise {
            bench.editor.bend_otherwise();
        }
        assert!(bench.click(mm(28, 20)).unwrap().is_some());
    }
}

#[test]
fn the_bend_can_be_chosen() {
    let mut corners = Vec::new();
    for turns in 0..3 {
        let mut bench = Bench::new();
        bench.route();
        bench.click(mm(8, 10)).unwrap();
        for _ in 0..turns {
            bench.editor.bend_otherwise();
        }
        bench.click(mm(3, 30)).unwrap();
        let step = bench.editor.finish(&bench.project).unwrap();
        bench.take(step);
        let from = mm(8, 10);
        let first = bench.tracks().into_iter().find(|track| track.from == from);
        corners.push(first.unwrap().to);
    }
    assert_eq!(corners, [mm(8, 25), mm(3, 15), mm(8, 25)]);
}

#[test]
fn edges_holes_and_keepouts_stop_a_track() {
    let mut bench = Bench::new();
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let error = bench.click(mm(8, 50)).unwrap_err();
    assert!(error.contains("edge"), "{error}");
    let keepout = |barred| {
        Object::Keepout(Keepout {
            contour: Contour::rectangle(mm(1, 20), mm(59, 21)),
            layers: BTreeSet::from([Layer::Top]),
            barred: BTreeSet::from([barred]),
            ..Keepout::default()
        })
    };
    for (barred, stops) in [(Barred::Tracks, true), (Barred::Vias, false)] {
        let mut bench = Bench::with(keepout(barred));
        bench.route();
        bench.click(mm(8, 10)).unwrap();
        assert_eq!(bench.click(mm(8, 30)).is_err(), stops, "{barred:?}");
        // A via there is the other way around.
        bench.editor.set_tool(BoardTool::Via);
        assert_eq!(bench.click(mm(50, 20)).is_err(), !stops);
    }
}

#[test]
fn widths_come_from_the_rules_or_the_user() {
    let mut bench = Bench::new();
    let power = NetClass {
        name: "Power".into(),
        sizes: Sizes {
            clearance: MM / 5,
            width: MM / 2,
            via: 2 * MM,
            drill: MM,
        },
        nets: vec!["A".into()],
    };
    bench.rule(|rules| rules.classes.push(power));
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(28, 20)).unwrap();
    assert!(bench.tracks().iter().all(|track| track.width == MM / 2));
    let mut bench = Bench::new();
    bench.editor.set_width(Some(MM / 10));
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(28, 20)).unwrap();
    assert!(bench.tracks().iter().all(|track| track.width == MM / 10));
}

/// A rule for the net `A`.
fn custom(quantity: Quantity, span: Span) -> CustomRule {
    let mut rule = CustomRule::default();
    rule.one.nets.push("A".into());
    rule.set(quantity, span);
    rule
}

fn usual(length: i64) -> Span {
    Span {
        usual: Some(length),
        ..Span::default()
    }
}

#[test]
fn a_rule_says_how_wide_a_track_is_where_it_goes() {
    let area = Keepout {
        name: "fine".into(),
        contour: Contour::rectangle(mm(14, 5), mm(18, 35)),
        layers: BTreeSet::from([Layer::Top]),
        ..Keepout::default()
    };
    let mut bench = Bench::with(Object::Keepout(area));
    let mut fine = custom(Quantity::Width, usual(3 * MM / 20));
    fine.one.areas.push("fine".into());
    let mut wide = custom(Quantity::Width, usual(MM));
    wide.layers.insert(Layer::Bottom);
    bench.rule(|rules| rules.custom = vec![fine, wide]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 16)).unwrap();
    bench.click(mm(25, 16)).unwrap();
    let editor = &mut bench.editor;
    (editor.go_to_layer(&bench.project, mm(25, 16), 0, Layer::Bottom)).unwrap();
    bench.click(mm(25, 30)).unwrap();
    bench.click(mm(25, 30)).unwrap();
    let mut widths: Vec<(Layer, i64)> = Vec::new();
    for track in bench.tracks() {
        widths.push((track.layer, track.width));
    }
    widths.sort_unstable();
    let expected = [
        (Layer::Top, 3 * MM / 20),
        (Layer::Top, MM / 4),
        (Layer::Bottom, MM),
    ];
    assert_eq!(widths, expected);
}

#[test]
fn a_rule_says_what_a_track_stays_away_from() {
    // Between the pads of R2, which leaves 1.5 mm on each side.
    let across = |bench: &mut Bench| {
        bench.route();
        bench.click(mm(30, 10)).unwrap();
        let result = bench.click(mm(30, 21));
        bench.editor.cancel();
        result
    };
    let mut bench = Bench::new();
    assert_eq!(across(&mut bench), Ok(None));
    let clearance = |least| {
        let mut rule = custom(Quantity::Clearance, Span::from(least));
        rule.other.nets.push("!A".into());
        rule
    };
    bench.rule(|rules| rules.custom = vec![clearance(2 * MM)]);
    let clash = across(&mut bench).unwrap_err();
    assert_eq!(clash, "Only 1.375mm from R2.1 (A), which takes 2mm");
    // The first rule counts.
    bench.rule(|rules| rules.custom.insert(0, clearance(MM)));
    assert_eq!(across(&mut bench), Ok(None));
}

#[test]
fn a_rule_says_how_large_a_via_is() {
    let mut bench = Bench::new();
    let largest = Span {
        most: Some(4 * MM / 5),
        ..Span::default()
    };
    let rules = vec![
        custom(Quantity::Via, largest),
        custom(Quantity::Drill, usual(3 * MM / 10)),
    ];
    bench.rule(|rules_now| rules_now.custom = rules);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let editor = &mut bench.editor;
    (editor.go_to_layer(&bench.project, mm(8, 30), 0, Layer::Bottom)).unwrap();
    bench.click(mm(20, 30)).unwrap();
    bench.click(mm(20, 30)).unwrap();
    let via = bench.project.board.vias.values().next().unwrap();
    assert_eq!((via.size, via.drill), (4 * MM / 5, 3 * MM / 10));
}

#[test]
fn what_is_drawn_is_shown_before_it_is_set() {
    let mut bench = Bench::with(fence(Layer::Top));
    bench.route();
    assert!(
        bench
            .editor
            .preview(&bench.project, mm(9, 9), 0)
            .marks
            .is_empty()
    );
    bench.click(mm(8, 10)).unwrap();
    let preview = bench.editor.preview(&bench.project, mm(8, 30), 0);
    assert!(!preview.marks.is_empty() && preview.clash.is_none());
    bench.click(mm(8, 15)).unwrap();
    let preview = bench.editor.preview(&bench.project, mm(28, 20), 0);
    let clash = preview.clash.expect("it would cross a track");
    assert!(clash.contains("track (B)"));
}

#[test]
fn a_via_takes_the_net_of_what_is_there() {
    let zone = Zone {
        net: Some("C".into()),
        layers: BTreeSet::from([Layer::Bottom]),
        contour: Contour::rectangle(mm(1, 1), mm(59, 39)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    };
    let mut bench = Bench::with(Object::Zone(zone));
    bench.editor.set_tool(BoardTool::Via);
    assert_eq!(bench.click(mm(50, 30)), Ok(Some("Place via C".into())));
    let via = bench.project.board.vias.values().next().unwrap();
    assert_eq!((via.at, via.net.as_deref()), (mm(50, 30), Some("C")));
    // Not on top of another one.
    let error = bench.click(mm(50, 30)).unwrap_err();
    assert!(error.contains("via (C)"), "{error}");
}

#[test]
fn a_via_connects_a_zone_that_has_no_copper_yet() {
    let zone = Zone {
        net: Some("A".into()),
        layers: BTreeSet::from([Layer::Bottom]),
        contour: Contour::rectangle(mm(1, 1), mm(59, 39)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    };
    let mut bench = Bench::with(Object::Zone(zone));
    // The pads of the net are on the other side.
    let fills = &bench.editor.scene().fills;
    assert!(fills.iter().all(|fill| fill.islands.is_empty()));
    bench.editor.set_tool(BoardTool::Via);
    assert_eq!(bench.click(mm(50, 30)), Ok(Some("Place via A".into())));
    assert_eq!(bench.editor.scene().fills[0].islands.len(), 1);
}

/// The object that was added last.
fn drawn(bench: &Bench) -> BoardItem {
    let selected: Vec<_> = bench.editor.selection().iter().collect();
    assert_eq!(selected.len(), 1, "what is new is selected");
    *selected[0]
}

fn draw(bench: &mut Bench, kind: PenKind, what: DrawnAs, points: &[Point]) -> Option<String> {
    let tool = bench.editor.pen_tool(&bench.project, kind, what);
    bench.editor.set_tool(tool);
    let done = points.iter().map(|point| bench.click(*point).unwrap());
    done.collect::<Vec<_>>().pop().flatten()
}

#[test]
fn zones_are_drawn() {
    let mut bench = Bench::new();
    let square = [mm(2, 2), mm(50, 2), mm(50, 38), mm(2, 38), mm(2, 2)];
    let name = draw(&mut bench, PenKind::Polygon, DrawnAs::Zone, &square);
    let BoardItem::Object(first) = drawn(&bench) else {
        panic!("a zone has an id");
    };
    let zone = bench.project.board.zones[&first].clone();
    assert_eq!(
        name,
        Some(format!("Draw zone {}", zone.net.as_deref().unwrap()))
    );
    assert_eq!(zone.layers, BTreeSet::from([Layer::Top]));
    assert_eq!(zone.contour, Contour::polygon(square[..4].to_vec()));
    assert!(zone.width > 0 && zone.clearance > 0);
    // The next one is like it, on the layer that is worked on, and one inside
    // of another comes first.
    let mut like = zone.clone();
    like.clearance = MM;
    like.net = Some("C".into());
    bench.take(Step {
        name: String::new(),
        commands: vec![Command::Replace(first, Object::Zone(like))],
    });
    let small = [mm(40, 30), mm(45, 30), mm(45, 35), mm(40, 30)];
    draw(&mut bench, PenKind::Polygon, DrawnAs::Zone, &small);
    let BoardItem::Object(second) = drawn(&bench) else {
        panic!("a zone has an id");
    };
    let zone = &bench.project.board.zones[&second];
    assert_eq!((zone.clearance, zone.net.as_deref()), (MM, Some("C")));
    assert_eq!(zone.rank, 1);
}

#[test]
fn edges_and_keepouts_are_drawn() {
    let mut bench = Bench::new();
    bench.project.board.outline = None;
    let edge = DrawnAs::Edge;
    let name = draw(&mut bench, PenKind::Box, edge, &[mm(0, 0), mm(50, 40)]);
    assert_eq!(name.as_deref(), Some("Draw outline"));
    let outline = Contour::rectangle(mm(0, 0), mm(50, 40));
    assert_eq!(bench.project.board.outline, Some(outline));
    // Inside of it is a cut-out; around it is a new outline.
    let name = draw(&mut bench, PenKind::Circle, edge, &[mm(40, 10), mm(42, 10)]);
    assert_eq!(name.as_deref(), Some("Cut out"));
    assert_eq!(bench.project.board.cuts.len(), 1);
    draw(&mut bench, PenKind::Box, edge, &[mm(-5, -5), mm(60, 60)]);
    let outline = Contour::rectangle(mm(-5, -5), mm(60, 60));
    assert_eq!(bench.project.board.outline, Some(outline));

    let area = [mm(40, 30), mm(45, 35)];
    draw(&mut bench, PenKind::Box, DrawnAs::Keepout, &area);
    let keepout = bench.project.board.keepouts.values().next().unwrap();
    assert_eq!(keepout.layers, BTreeSet::from([Layer::Top]));
    assert!(keepout.barred.contains(&Barred::Tracks));
}

#[test]
fn ink_and_holes_are_drawn() {
    let mut bench = Bench::new();
    draw(&mut bench, PenKind::Text, DrawnAs::Ink, &[mm(30, 5)]);
    let drawing = bench.project.board.drawings.values().next().unwrap();
    assert_eq!(drawing.plane, Plane::Ink(Side::Top));
    assert!(matches!(&drawing.ink.shape, InkShape::Text(text) if text.at == mm(30, 5)));
    assert!(drawing.ink.width > 0);
    bench.editor.set_layer(Layer::Bottom);
    let line = [mm(30, 5), mm(40, 5)];
    let name = draw(&mut bench, PenKind::Line, DrawnAs::Ink, &line);
    assert_eq!(name.as_deref(), Some("Draw line"));
    let mut drawings = bench.project.board.drawings.values();
    assert!(drawings.any(|drawing| drawing.plane == Plane::Ink(Side::Bottom)));
    bench.editor.set_tool(BoardTool::Hole);
    assert_eq!(bench.click(mm(55, 35)), Ok(Some("Place hole".into())));
    let hole = bench.project.board.holes.values().next().unwrap();
    assert!(hole.at == mm(55, 35) && hole.drill.width > 0);
}

/// How long tracks are together, in millimeters.
fn length(tracks: &[&Track]) -> f64 {
    let lengths = tracks.iter().map(|track| {
        let (x, y) = (track.to.x - track.from.x, track.to.y - track.from.y);
        (x as f64).hypot(y as f64) / MM as f64
    });
    lengths.sum()
}

/// A track of the net `B`.
fn wall(from: Point, to: Point) -> Object {
    Object::Track(Track {
        from,
        to,
        width: MM,
        layer: Layer::Top,
        net: Some("B".into()),
    })
}

#[test]
fn a_track_goes_around_what_is_in_its_way() {
    let mut bench = Bench::around(vec![wall(mm(20, 5), mm(20, 25))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let preview = bench.editor.preview(&bench.project, mm(28, 20), 0);
    assert_eq!(preview.clash, None);
    assert_eq!(bench.click(mm(28, 20)), Ok(Some("Route A".into())));
    assert_eq!(bench.open("A"), 0);
    let tracks = bench.of("A");
    assert!(tracks.iter().all(|track| is_neat(track)), "{tracks:?}");
    // Below it is the shorter way: down by 15.825 mm, of which 11.658 mm are
    // halfway between, along the end of it, and 5.825 mm up again.
    let length = length(&tracks);
    assert!(length < 31.41, "{length}: {tracks:?}");
    assert_eq!(tracks.len(), 4, "{tracks:?}");
    bench.check();
}

#[test]
fn a_track_finds_its_way_out_of_a_corner() {
    // A box around the pad that is open on the far side.
    let walls = vec![
        wall(mm(13, 5), mm(13, 17)),
        wall(mm(13, 17), mm(4, 17)),
        wall(mm(13, 5), mm(4, 5)),
    ];
    let mut bench = Bench::around(walls);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    assert!(bench.click(mm(28, 20)).unwrap().is_some());
    assert_eq!(bench.open("A"), 0);
    bench.check();
}

#[test]
fn a_track_that_has_no_way_says_what_is_there() {
    let mut bench = Bench::around(vec![fence(Layer::Top)]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 15)).unwrap();
    let error = bench.click(mm(28, 20)).unwrap_err();
    assert!(error.contains("track (B)"), "{error}");
    let preview = bench.editor.preview(&bench.project, mm(28, 20), 0);
    assert_eq!(preview.clash, Some(error));
}

#[test]
fn a_track_goes_as_near_as_it_can() {
    let mut bench = Bench::around(vec![wall(mm(20, 5), mm(20, 25))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    // On the wall, a little left of its middle.
    let at = Point {
        x: 20 * MM - 1,
        y: 15 * MM,
    };
    assert_eq!(bench.click(at), Ok(None));
    let end = bench.editor.route().unwrap().end();
    assert_eq!((end.x, end.y), (20 * MM - 825_000, 15 * MM));
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
}

#[test]
fn a_click_is_taken_back_with_all_that_it_led_around() {
    let mut bench = Bench::around(vec![wall(mm(20, 5), mm(20, 25))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 12)).unwrap();
    assert_eq!(bench.click(mm(30, 12)), Ok(None));
    assert!(bench.editor.step_back());
    assert_eq!(bench.editor.route().unwrap().end(), mm(8, 12));
    assert!(bench.editor.step_back());
    assert_eq!(bench.editor.route().unwrap().end(), mm(8, 10));
}

#[test]
fn nothing_that_was_led_around_is_too_near() {
    let mut seed = 11;
    let mut accepted = 0;
    for _ in 0..20 {
        let posts = (0..12).map(|_| {
            Object::Via(Via {
                at: Point {
                    x: 14 * MM + random(&mut seed, 12) * MM,
                    y: 3 * MM + random(&mut seed, 34) * MM,
                },
                size: MM,
                drill: MM / 2,
                net: Some("B".into()),
                ..Via::default()
            })
        });
        let mut bench = Bench::around(posts.collect());
        for (from, to) in [(mm(8, 10), mm(28, 20)), (mm(10, 14), mm(30, 24))] {
            bench.route();
            bench.click(from).unwrap();
            accepted += usize::from(bench.click(to).is_ok());
        }
        let metal = &bench.editor.scene().metal;
        let own = metal
            .copper
            .iter()
            .filter(|copper| matches!(copper.owner, Owner::Track(_)));
        for one in own {
            for two in metal.copper.iter().filter(|two| two.net != one.net) {
                let gap = one.blob.gap(&two.blob).width;
                let is_apart = one.layers.common(two.layers).is_empty();
                assert!(is_apart || gap >= (MM / 5) as f64 - 1_000.0, "{gap}");
            }
        }
    }
    assert!(accepted > 30, "{accepted}");
}

/// Numbers that look random and are the same every time.
fn random(seed: &mut u64, below: i64) -> i64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*seed >> 33) as i64) % below
}

#[test]
fn nothing_that_is_accepted_is_too_near() {
    let mut seed = 7;
    let (mut accepted, mut refused) = (0, 0);
    for _ in 0..40 {
        let mut bench = Bench::new();
        bench.editor.set_grid(1);
        for _ in 0..6 {
            bench.route();
            let start = [mm(8, 10), mm(12, 10), mm(10, 14)][random(&mut seed, 3) as usize];
            bench.click(start).unwrap();
            for _ in 0..4 {
                let at = Point {
                    x: random(&mut seed, 60 * MM),
                    y: random(&mut seed, 40 * MM),
                };
                match random(&mut seed, 4) {
                    0 => {
                        let layer = bench.editor.layer();
                        let other = [Layer::Top, Layer::Bottom]
                            .into_iter()
                            .find(|l| *l != layer);
                        let went = bench
                            .editor
                            .go_to_layer(&bench.project, at, 0, other.unwrap());
                        refused += usize::from(went.is_err());
                    }
                    _ => match bench.click(at) {
                        Ok(_) => accepted += 1,
                        Err(_) => refused += 1,
                    },
                }
                if !bench.editor.is_routing() {
                    break;
                }
            }
            let step = bench.editor.finish(&bench.project);
            bench.done(step);
        }
        bench.check();
    }
    assert!(accepted > 100 && refused > 100, "{accepted} and {refused}");
}
