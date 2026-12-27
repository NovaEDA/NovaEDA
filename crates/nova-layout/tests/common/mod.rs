//! A small board that tracks are led on.

#![allow(dead_code)]

use nova_core::{
    Command, Contour, Footprint, History, Id, Land, LandKind, Layer, Object, Part, Point, Project,
    Rules, Size, Sizes, Track, Via,
};
use nova_layout::{Blob, BoardEditor, BoardTool, Owner, RouteMode, Step};

pub const MM: i64 = 1_000_000;

pub fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

pub fn id(number: u128) -> Id {
    Id::from_u128(number)
}

/// A design with its board, and how it is worked on.
pub struct Bench {
    pub project: Project,
    pub editor: BoardEditor,
    revision: u64,
}

impl Bench {
    /// A board of 60 by 40 millimeters with two layers. `R1` is at 10, 10 and
    /// `R2` at 30, 20; pads `1` are 2 mm left of that and on the net `A`, pads
    /// `2` right of it and on `B`. Pads `3` go through the board, 4 mm below
    /// the middle, and are on `C`.
    pub fn new() -> Self {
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
            ..Sizes::default()
        };
        let mut editor = BoardEditor::new(&project, 0);
        editor.set_mode(RouteMode::Stop);
        Bench {
            editor,
            project,
            revision: 0,
        }
    }

    /// Any other design.
    pub fn of_project(project: Project) -> Self {
        Bench {
            editor: BoardEditor::new(&project, 0),
            project,
            revision: 0,
        }
    }

    /// The same, with other copper on it, where tracks go around that.
    pub fn around(objects: Vec<Object>) -> Self {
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
    pub fn of(&self, net: &str) -> Vec<&Track> {
        let mut tracks = self.tracks();
        tracks.retain(|track| track.net.as_deref() == Some(net));
        tracks
    }

    /// Fails if copper is nearer to other copper or to the edge than it may
    /// be.
    pub fn check(&self) {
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

    pub fn with(object: Object) -> Self {
        let mut bench = Bench::new();
        bench.take(Step {
            name: String::new(),
            commands: vec![Command::Add(id(100), object)],
        });
        bench
    }

    pub fn take(&mut self, step: Step) {
        let mut history = History::default();
        (history.execute_group(&mut self.project, step.name, step.commands)).unwrap();
        self.revision += 1;
        self.editor.follow(&self.project, self.revision);
    }

    /// Looks at a design that something else has changed.
    pub fn show(&mut self, project: Project) {
        self.project = project;
        self.revision += 1;
        self.editor.follow(&self.project, self.revision);
    }

    /// Changes the rules of the board.
    pub fn rule(&mut self, change: impl FnOnce(&mut Rules)) {
        let mut rules = self.project.board.rules.clone();
        change(&mut rules);
        self.take(Step {
            name: String::new(),
            commands: vec![Command::SetRules(rules)],
        });
    }

    /// Clicks, and does what comes of it.
    pub fn click(&mut self, at: Point) -> Result<Option<String>, String> {
        let step = self.editor.click(&self.project, at, 0, false)?;
        Ok(self.done(step))
    }

    pub fn done(&mut self, step: Option<Step>) -> Option<String> {
        let step = step?;
        let name = step.name.clone();
        self.take(step);
        Some(name)
    }

    pub fn route(&mut self) {
        self.editor.set_tool(BoardTool::Route(None));
    }

    pub fn tracks(&self) -> Vec<&Track> {
        self.project.board.tracks.values().collect()
    }

    /// How many connections of a net are open.
    pub fn open(&self, net: &str) -> usize {
        let scene = self.editor.scene();
        let number = scene.metal.net(net);
        let air = scene.air.iter();
        air.filter(|air| Some(air.net) == number).count()
    }
}

/// Whether a track goes along the grid or halfway between.
pub fn is_neat(track: &Track) -> bool {
    let (x, y) = (
        track.from.x.abs_diff(track.to.x),
        track.from.y.abs_diff(track.to.y),
    );
    (x == 0 || y == 0 || x == y) && x + y > 0
}

/// A track of the net `B` from top to bottom, right of `R1`.
pub fn fence(layer: Layer) -> Object {
    Object::Track(Track {
        from: mm(20, 1),
        to: mm(20, 39),
        width: MM,
        layer,
        net: Some("B".into()),
    })
}

/// How long tracks are together, in millimeters.
pub fn length(tracks: &[&Track]) -> f64 {
    let lengths = tracks.iter().map(|track| {
        let (x, y) = (track.to.x - track.from.x, track.to.y - track.from.y);
        (x as f64).hypot(y as f64) / MM as f64
    });
    lengths.sum()
}

/// A track of the net `B`.
pub fn wall(from: Point, to: Point) -> Object {
    Object::Track(Track {
        from,
        to,
        width: MM,
        layer: Layer::Top,
        net: Some("B".into()),
    })
}

/// Numbers that look random and are the same every time.
pub fn random(seed: &mut u64, below: i64) -> i64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*seed >> 33) as i64) % below
}

/// Whether tracks of a net lead from one point to another, end to end.
pub fn is_led(bench: &Bench, net: &str, from: Point, to: Point) -> bool {
    let tracks = bench.of(net);
    let vias = bench.project.board.vias.values();
    let vias: Vec<Point> = vias.map(|via| via.at).collect();
    let mut reached = vec![(from, None)];
    let mut next = 0;
    while let Some(&(at, layer)) = reached.get(next) {
        next += 1;
        if at == to {
            return true;
        }
        for track in &tracks {
            if layer.is_some_and(|layer| layer != track.layer) && !vias.contains(&at) {
                continue;
            }
            for (start, end) in [(track.from, track.to), (track.to, track.from)] {
                let place = (end, Some(track.layer));
                if start == at && !reached.contains(&place) {
                    reached.push(place);
                }
            }
        }
    }
    false
}

/// A narrow track on the front.
pub fn track(net: &str, from: Point, to: Point) -> Object {
    Object::Track(Track {
        from,
        to,
        width: MM / 4,
        layer: Layer::Top,
        net: Some(net.into()),
    })
}

pub fn via(net: &str, at: Point) -> Object {
    Object::Via(Via {
        at,
        size: MM,
        drill: MM / 2,
        net: Some(net.into()),
        ..Via::default()
    })
}
