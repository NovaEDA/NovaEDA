//! The pictures that a board is made from, as shapes.

use std::borrow::Cow;
use std::collections::HashMap;

use nova_core::{
    Area, Contour, Footprint, Id, Ink, Land, LandKind, LandShape, Layer, Plane, Point, Project,
    Side, is_inside,
};

use super::one_line;
use crate::board::scene::caption_mark;
use crate::copper::{Fill, Layers, Metal};
use crate::draw::{THIN, ink_figure};
use crate::letters::letters_on;
use crate::shape::{Clip, Tree, grow, grown};
use crate::{Blob, Figure, Island, Owner, Place, land as land_copper};

/// What a picture is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sheet {
    /// A layer of copper.
    Copper(Layer),
    /// Where the solder mask on a side is open.
    Mask(Side),
    /// The solder paste on a side.
    Paste(Side),
    /// What is printed on a side.
    Ink(Side),
    /// The lines that the board is cut along.
    Edge,
}

/// What a piece of a picture is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// The copper of a zone.
    Zone,
    /// A track.
    Track,
    /// Something drawn.
    Drawing,
    /// The copper around a via.
    Via,
    /// A land with a hole through the board.
    ThruPad,
    /// A land on a side.
    SmdPad,
}

/// The form of a piece.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// One that is put there at once.
    Flash(Blob),
    /// What a round pen draws from point to point.
    Line {
        /// The points.
        points: Vec<Point>,
        /// How wide the pen is.
        width: i64,
    },
    /// Everything inside of a line, except for its holes.
    Area(Island),
    /// What a round pen draws around something.
    Around {
        /// The line with its arcs.
        contour: Contour,
        /// How wide the pen is.
        width: i64,
    },
}

impl Form {
    /// The rectangle around it.
    pub fn area(&self) -> Option<Area> {
        let (points, by) = match self {
            Form::Flash(blob) => return Some(blob.area()),
            Form::Line { points, width } => (points.clone(), width / 2),
            Form::Area(island) => (island.outline.clone(), 0),
            Form::Around { contour, width } => (contour.points(), width / 2),
        };
        Area::around(points).map(|area| grown(area, by))
    }

    /// Lines that go around all of it, no further than `error` from what is
    /// round. They can overlap.
    pub(crate) fn lines(&self, error: f64) -> Box<dyn Iterator<Item = Vec<Point>> + '_> {
        let around = move |blob: &Blob| blob.outlines(error, false).into_iter();
        // One after the other, as all of them together can be very many.
        let drawn = |points, width| strokes(points, width).flat_map(move |blob| around(&blob));
        match self {
            Form::Flash(blob) => Box::new(around(blob)),
            Form::Line { points, width } => Box::new(drawn(points.into(), *width)),
            Form::Area(island) => Box::new(std::iter::once(one_line(island))),
            Form::Around { contour, width } => {
                Box::new(drawn(closed(contour.points()).into(), *width))
            }
        }
    }

    /// Whether there is something of it at a point.
    pub fn has(&self, point: Point) -> bool {
        let on_line = |points: &[Point], width: i64| {
            let ends = points.windows(2).map(|ends| (ends[0], ends[1]));
            let dot = points.first().map(|only| (*only, *only));
            (ends.chain(dot)).any(|(a, b)| Blob::line(a, b, width).distance(point) <= 0.0)
        };
        match self {
            Form::Flash(blob) => blob.distance(point) <= 0.0,
            Form::Line { points, width } => on_line(points, *width),
            Form::Area(Island { outline, holes }) => {
                is_inside(point, outline) && !holes.iter().any(|hole| is_inside(point, hole))
            }
            Form::Around { contour, width } => on_line(&closed(contour.points()), *width),
        }
    }
}

/// What a round pen leaves on each straight way between points.
fn strokes(points: Cow<'_, [Point]>, width: i64) -> impl Iterator<Item = Blob> + '_ {
    let is_dot = points.windows(2).all(|ends| ends[0] == ends[1]);
    let dot = points.first().copied().filter(|_| is_dot);
    let dot = dot.map(|only| Blob::dot(only, width / 2));
    let ways = (1..points.len()).map(move |at| (points[at - 1], points[at]));
    let ways = ways.filter(|(from, to)| from != to);
    dot.into_iter()
        .chain(ways.map(move |(from, to)| Blob::line(from, to, width)))
}

/// A piece of a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Its form.
    pub form: Form,
    /// What it is for.
    pub role: Role,
    /// The number of its net in [`Fabrication::nets`](super::Fabrication::nets).
    pub net: Option<u32>,
    /// What it belongs to, if that is in copper.
    pub owner: Option<Owner>,
    /// Whether it is taken away from what is there before it.
    pub is_clear: bool,
}

/// One picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// What it is of.
    pub sheet: Sheet,
    /// The pieces, of which later ones are on top of others.
    pub pieces: Vec<Piece>,
}

/// The parts of a board: their references and footprints.
pub(super) type Parts<'p> = HashMap<Id, (&'p str, Option<&'p Footprint>)>;

/// All pictures of a board, in the order that a factory lists them.
pub(super) fn pictures(
    project: &Project,
    metal: &Metal,
    fills: &[Fill],
    parts: &Parts,
) -> Vec<Picture> {
    let board = &project.board;
    let mut pictures = Vec::new();
    for (number, layer) in board.copper().enumerate() {
        let sheet = Sheet::Copper(layer);
        let pieces = copper(project, metal, fills, layer, number);
        pictures.push(Picture { sheet, pieces });
    }
    let sides = [Side::Top, Side::Bottom];
    let masks = sides.map(|side| mask(project, metal, parts, side));
    let pastes = sides.map(|side| paste(project, parts, side));
    let prints = [0, 1].map(|at| print(project, parts, sides[at], &masks[at]));
    for (of, all) in [
        (Sheet::Mask as fn(Side) -> Sheet, masks),
        (Sheet::Paste, pastes),
        (Sheet::Ink, prints),
    ] {
        for (side, pieces) in sides.into_iter().zip(all) {
            let sheet = of(side);
            pictures.push(Picture { sheet, pieces });
        }
    }
    let edges = board.edges().map(|(_, contour)| {
        let form = Form::Around {
            contour: contour.clone(),
            width: 2 * THIN,
        };
        plain(form)
    });
    let pieces: Vec<Piece> = edges.collect();
    if !pieces.is_empty() {
        let sheet = Sheet::Edge;
        pictures.push(Picture { sheet, pieces });
    }
    pictures
}

/// A piece without a net.
fn plain(form: Form) -> Piece {
    Piece {
        form,
        role: Role::Drawing,
        net: None,
        owner: None,
        is_clear: false,
    }
}

/// The way back to the first point as well.
pub(super) fn closed(mut points: Vec<Point>) -> Vec<Point> {
    points.extend(points.first().copied());
    points
}

fn copper(
    project: &Project,
    metal: &Metal,
    fills: &[Fill],
    layer: Layer,
    number: usize,
) -> Vec<Piece> {
    let board = &project.board;
    let mut pieces = Vec::new();
    for fill in fills.iter().filter(|fill| fill.layer == layer) {
        pieces.extend(fill.islands.iter().map(|island| Piece {
            form: Form::Area(island.clone()),
            role: Role::Zone,
            net: fill.net,
            owner: Some(Owner::Zone(fill.zone)),
            is_clear: false,
        }));
    }
    let thru = Layers::all(board);
    for copper in metal
        .copper
        .iter()
        .filter(|copper| copper.layers.has(number))
    {
        let blob = copper.blob.clone();
        let (form, role) = match copper.owner {
            Owner::Track(_) => {
                let width = 2 * blob.radius;
                let points = blob.core;
                (Form::Line { points, width }, Role::Track)
            }
            Owner::Via(_) => (Form::Flash(blob), Role::Via),
            Owner::Land(..) if copper.layers == thru => (Form::Flash(blob), Role::ThruPad),
            Owner::Land(..) => (Form::Flash(blob), Role::SmdPad),
            // A text is only a rectangle there.
            _ => continue,
        };
        pieces.push(Piece {
            form,
            role,
            net: copper.net,
            owner: Some(copper.owner),
            is_clear: false,
        });
    }
    let drops = metal.drops.iter().filter(|drop| drop.layers.has(number));
    pieces.extend(drops.map(|drop| {
        let form = Form::Area(Island {
            outline: drop.blob.core.clone(),
            holes: Vec::new(),
        });
        Piece {
            role: Role::Track,
            net: drop.net,
            owner: Some(drop.owner),
            ..plain(form)
        }
    }));
    let side = layer.side().unwrap_or_default();
    for (id, drawing) in &board.drawings {
        if drawing.plane == Plane::Copper(layer) {
            let net = drawing.net.as_deref().and_then(|net| metal.net(net));
            let forms = drawn(&drawing.ink, &Place::LIBRARY, side);
            pieces.extend(forms.into_iter().map(|form| Piece {
                net,
                owner: Some(Owner::Drawing(*id)),
                ..plain(form)
            }));
        }
    }
    pieces.sort_by_key(|piece| (piece.role, piece.net, piece.owner));
    pieces
}

/// The lands of all parts that are open on a side, with where they are.
fn lands<'p>(
    project: &'p Project,
    parts: &'p Parts<'p>,
    side: Side,
) -> impl Iterator<Item = (Owner, &'p Land, Place)> {
    project.board.parts.iter().flat_map(move |(id, part)| {
        let place = Place::from(part);
        let footprint = parts.get(id).and_then(|(_, footprint)| *footprint);
        let lands = footprint.into_iter().flat_map(|footprint| &footprint.lands);
        let own = lands.enumerate().filter(move |(_, land)| match land.kind {
            LandKind::Smd => part.side == side,
            LandKind::Back => part.side != side,
            LandKind::Thru => true,
        });
        own.map(move |(number, land)| (Owner::Land(*id, number), land, place))
    })
}

/// Where the solder mask is open.
fn mask(project: &Project, metal: &Metal, parts: &Parts, side: Side) -> Vec<Piece> {
    let board = &project.board;
    let wider = board.rules.limits.mask.max(0);
    let open = |blob: &Blob, owner: Owner| Piece {
        owner: Some(owner),
        ..plain(Form::Flash(blob.inflated(wider)))
    };
    let mut pieces: Vec<Piece> = lands(project, parts, side)
        .map(|(owner, land, place)| open(&land_copper(land, &place), owner))
        .collect();
    let bores = metal.bores.iter().filter(|bore| !bore.is_plated);
    pieces.extend(bores.map(|bore| open(&bore.blob, bore.owner)));
    if board.rules.making.open_vias {
        let outer = match side {
            Side::Top => 0,
            Side::Bottom => board.copper().count().saturating_sub(1),
        };
        let vias = metal
            .copper
            .iter()
            .filter(|copper| matches!(copper.owner, Owner::Via(_)) && copper.layers.has(outer));
        pieces.extend(vias.map(|via| open(&via.blob, via.owner)));
    }
    pieces
}

/// The solder paste, on lands without a hole.
fn paste(project: &Project, parts: &Parts, side: Side) -> Vec<Piece> {
    let by = project.board.rules.making.paste;
    let lands = lands(project, parts, side)
        .filter(|(_, land, _)| land.kind != LandKind::Thru && land.drill.is_none());
    let mut pieces = Vec::new();
    for (owner, land, place) in lands {
        pieces.extend(shrunk(land, &place, by).into_iter().map(|form| Piece {
            owner: Some(owner),
            ..plain(form)
        }));
    }
    pieces
}

/// A land with its edge further in. A narrow one can fall apart.
fn shrunk(land: &Land, place: &Place, by: i64) -> Vec<Form> {
    if by <= 0 {
        return vec![Form::Flash(land_copper(land, place))];
    }
    if land.shape != LandShape::Polygon {
        let mut land = land.clone();
        land.size.width -= 2 * by;
        land.size.height -= 2 * by;
        land.corner = (land.corner - by).max(0);
        let is_left = land.size.width > 0 && land.size.height > 0;
        let form = is_left.then(|| Form::Flash(land_copper(&land, place)));
        return form.into_iter().collect();
    }
    let whole = areas(&land_copper(land, place).core);
    let mut clip = Clip::default();
    for line in grow(whole.iter().flat_map(Island::lines), -by as f64, 1_000.0) {
        clip.add(0, &line);
    }
    let left = clip.islands(|counts| counts[0] > 0);
    left.into_iter().map(Form::Area).collect()
}

/// What is inside of a line, which can go over itself.
fn areas(line: &[Point]) -> Vec<Island> {
    let mut clip = Clip::default();
    clip.add_around(0, line);
    clip.islands(|counts| counts[0] != 0)
}

/// What is printed, except for where the mask is open.
fn print(project: &Project, parts: &Parts, side: Side, mask: &[Piece]) -> Vec<Piece> {
    let board = &project.board;
    let mut forms = Vec::new();
    for (id, part) in board.parts.iter().filter(|(_, part)| part.side == side) {
        let place = Place::from(part);
        let footprint = parts.get(id).and_then(|(_, footprint)| *footprint);
        for ink in footprint.into_iter().flat_map(|footprint| &footprint.ink) {
            forms.extend(drawn(ink, &place, side));
        }
        if let Some(mark) = caption_mark(part) {
            forms.extend(figure_forms(mark.figure));
        }
    }
    let drawings = board.drawings.values();
    for drawing in drawings.filter(|drawing| drawing.plane == Plane::Ink(side)) {
        forms.extend(drawn(&drawing.ink, &Place::LIBRARY, side));
    }
    let dimensions = board.dimensions.values();
    for dimension in dimensions.filter(|own| own.plane == Plane::Ink(side)) {
        for ink in dimension.inks() {
            forms.extend(drawn(&ink, &Place::LIBRARY, side));
        }
    }
    let areas: Vec<Area> = forms.iter().filter_map(Form::area).collect();
    let tree = Tree::new(&areas);
    let mut pieces: Vec<Piece> = forms.into_iter().map(plain).collect();
    for open in mask {
        let mut is_near = false;
        if let Some(area) = open.form.area() {
            tree.near(&area, |_| is_near = true);
        }
        if is_near {
            pieces.push(Piece {
                is_clear: true,
                ..open.clone()
            });
        }
    }
    pieces
}

/// What a pen drew.
pub(super) fn drawn(ink: &Ink, place: &Place, side: Side) -> Vec<Form> {
    let mut figure = ink_figure(ink, place);
    if let Figure::Letters { side: own, .. } = &mut figure {
        *own = side;
    }
    figure_forms(figure)
}

fn figure_forms(figure: Figure) -> Vec<Form> {
    // Without a width they are as wide as on the screen.
    let pen = |width: i64| if width > 0 { width } else { THIN };
    match figure {
        Figure::Blob(Blob { core, radius }) if core.len() == 2 => vec![Form::Line {
            points: core,
            width: pen(2 * radius),
        }],
        Figure::Blob(blob) => vec![Form::Flash(blob)],
        Figure::Path {
            points,
            closed: is_closed,
            filled,
            width,
        } => {
            let mut forms = Vec::new();
            if filled {
                forms.extend(areas(&points).into_iter().map(Form::Area));
            }
            if !filled || width > 0 {
                forms.push(Form::Line {
                    points: if is_closed { closed(points) } else { points },
                    width: pen(width),
                });
            }
            forms
        }
        Figure::Letters { text, width, side } => (letters_on(&text, side).into_iter())
            .map(|points| Form::Line {
                points,
                width: pen(width),
            })
            .collect(),
        // Only on the screen.
        Figure::Text(_) => Vec::new(),
    }
}
