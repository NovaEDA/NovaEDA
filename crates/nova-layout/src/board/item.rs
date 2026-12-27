//! What a board is made of, and what can be done to it.

use nova_core::{
    Board, Caption, Command, Contour, Dimension, Drawing, Hole, Id, InkShape, Layer, Object, Part,
    Plane, Point, Side, Track, Via, beside,
};

use crate::Place;
use crate::draw::FULL_TURN;

/// Something of a board that can be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoardItem {
    /// The outer edge.
    Outline,
    /// The reference that is printed beside the part with this id.
    Caption(Id),
    /// Anything that has an id.
    Object(Id),
}

impl BoardItem {
    /// The object that it is, if it is one of its own.
    pub fn id(self) -> Option<Id> {
        match self {
            BoardItem::Object(id) => Some(id),
            BoardItem::Outline | BoardItem::Caption(_) => None,
        }
    }
}

/// What is done to every point of something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Change {
    /// Everything goes this far.
    Move(Point),
    /// Counter-clockwise about a point, in millidegrees.
    Turn(Point, u32),
    /// To the other side of the board, mirrored left to right at a point.
    Flip(Point),
    /// The point `from` goes to `to`, and everything turns about it,
    /// counter-clockwise in millidegrees.
    Put { from: Point, to: Point, turn: u32 },
}

impl Change {
    pub(super) fn point(self, point: Point) -> Point {
        let from = |pivot: Point| {
            let x = point.x.saturating_sub(pivot.x);
            (x, point.y.saturating_sub(pivot.y))
        };
        match self {
            Change::Move(by) => Point {
                x: point.x.saturating_add(by.x),
                y: point.y.saturating_add(by.y),
            },
            Change::Turn(pivot, angle) => {
                let (x, y) = from(pivot);
                beside(pivot, angle, x, y)
            }
            Change::Flip(pivot) => {
                let (x, y) = from(pivot);
                beside(pivot, 0, x.saturating_neg(), y)
            }
            Change::Put {
                from: pivot,
                to,
                turn,
            } => {
                let (x, y) = from(pivot);
                beside(to, turn, x, y)
            }
        }
    }

    /// What becomes of an angle, in millidegrees.
    fn turn(self, turn: u32) -> u32 {
        match self {
            Change::Move(_) => turn,
            Change::Turn(_, angle) | Change::Put { turn: angle, .. } => {
                (turn % FULL_TURN + angle % FULL_TURN) % FULL_TURN
            }
            Change::Flip(_) => (FULL_TURN - turn % FULL_TURN) % FULL_TURN,
        }
    }

    fn side(self, side: Side) -> Side {
        match self {
            Change::Flip(_) => side.other(),
            _ => side,
        }
    }

    /// The layer on the other side is as far from the middle.
    fn layer(self, layer: Layer, board: &Board) -> Layer {
        let Change::Flip(_) = self else {
            return layer;
        };
        match layer {
            Layer::Top => Layer::Bottom,
            Layer::Bottom => Layer::Top,
            Layer::Inner(number) => {
                let inner = board.layers.saturating_sub(1);
                Layer::Inner(inner.saturating_sub(number).max(1))
            }
        }
    }

    fn contour(self, contour: &Contour) -> Contour {
        contour.map(|point| self.point(point))
    }
}

/// The object of a board with an id, copied.
pub fn object_of(board: &Board, id: Id) -> Option<Object> {
    let copper = || {
        let part = board.parts.get(&id).cloned().map(Object::Part);
        let track = || board.tracks.get(&id).cloned().map(Object::Track);
        let via = || board.vias.get(&id).cloned().map(Object::Via);
        let zone = || board.zones.get(&id).cloned().map(Object::Zone);
        part.or_else(track).or_else(via).or_else(zone)
    };
    let others = || {
        let keepout = board.keepouts.get(&id).cloned().map(Object::Keepout);
        let hole = || board.holes.get(&id).copied().map(Object::Hole);
        let cut = || board.cuts.get(&id).cloned().map(Object::Cut);
        let drawing = || board.drawings.get(&id).cloned().map(Object::Drawing);
        keepout.or_else(hole).or_else(cut).or_else(drawing)
    };
    let dimension = || board.dimensions.get(&id).cloned().map(Object::Dimension);
    copper().or_else(others).or_else(dimension)
}

/// What a step calls an item.
pub(super) fn name(board: &Board, item: BoardItem) -> String {
    let id = match item {
        BoardItem::Outline => return "outline".to_string(),
        BoardItem::Caption(id) => {
            let part = board.parts.get(&id);
            let reference = part.map_or("", |part| &part.reference);
            return format!("reference {reference}");
        }
        BoardItem::Object(id) => id,
    };
    object_of(board, id).map_or_default(|object| object_name(&object))
}

/// What a step calls an object of a board.
pub(super) fn object_name(object: &Object) -> String {
    let of = |kind: &str, net: &Option<String>| match net {
        Some(net) => format!("{kind} {net}"),
        None => kind.to_string(),
    };
    match object {
        Object::Part(part) => part.reference.clone(),
        Object::Track(track) => of("track", &track.net),
        Object::Via(via) => of("via", &via.net),
        Object::Zone(zone) => of("zone", &zone.net),
        Object::Keepout(_) => "keepout".to_string(),
        Object::Hole(_) => "hole".to_string(),
        Object::Cut(_) => "cut".to_string(),
        Object::Drawing(drawing) => match drawing.ink.shape {
            InkShape::Text(_) => "text".to_string(),
            _ => "drawing".to_string(),
        },
        Object::Dimension(_) => "dimension".to_string(),
        _ => String::new(),
    }
}

/// What does a change to an item, if it is there.
pub(super) fn changed(board: &Board, item: BoardItem, change: Change) -> Option<Command> {
    match item {
        BoardItem::Outline => {
            let outline = board.outline.as_ref()?;
            Some(Command::SetOutline(Some(change.contour(outline))))
        }
        BoardItem::Caption(id) => {
            let mut part = board.parts.get(&id)?.clone();
            let place = Place::from(&part);
            let caption = part.caption.as_mut()?;
            *caption = changed_caption(*caption, &place, change);
            Some(Command::Replace(id, Object::Part(part)))
        }
        BoardItem::Object(id) => {
            let object = changed_object(board, object_of(board, id)?, change);
            Some(Command::Replace(id, object))
        }
    }
}

/// A caption that is moved or turned by itself. It stays on its side.
fn changed_caption(caption: Caption, place: &Place, change: Change) -> Caption {
    let at = place.point(caption.at);
    match change {
        Change::Move(_) => Caption {
            at: place.point_in(change.point(at)),
            ..caption
        },
        // About itself, as it belongs to its part.
        Change::Turn(_, angle) | Change::Put { turn: angle, .. } => {
            let turn = match place.side {
                Side::Top => angle % FULL_TURN,
                Side::Bottom => FULL_TURN - angle % FULL_TURN,
            };
            Caption {
                turn: (caption.turn % FULL_TURN + turn) % FULL_TURN,
                ..caption
            }
        }
        Change::Flip(_) => caption,
    }
}

pub(crate) fn changed_object(board: &Board, object: Object, change: Change) -> Object {
    let point = |at: Point| change.point(at);
    let layer = |layer: Layer| change.layer(layer, board);
    match object {
        Object::Part(part) => Object::Part(Part {
            at: point(part.at),
            turn: change.turn(part.turn),
            side: change.side(part.side),
            ..part
        }),
        Object::Track(track) => Object::Track(Track {
            from: point(track.from),
            to: point(track.to),
            layer: layer(track.layer),
            ..track
        }),
        Object::Via(via) => {
            let (from, to) = (layer(via.from), layer(via.to));
            Object::Via(Via {
                at: point(via.at),
                from: from.min(to),
                to: from.max(to),
                ..via
            })
        }
        Object::Zone(mut zone) => {
            zone.contour = change.contour(&zone.contour);
            zone.layers = zone.layers.into_iter().map(layer).collect();
            Object::Zone(zone)
        }
        Object::Keepout(mut keepout) => {
            keepout.contour = change.contour(&keepout.contour);
            keepout.layers = keepout.layers.into_iter().map(layer).collect();
            Object::Keepout(keepout)
        }
        Object::Hole(hole) => Object::Hole(Hole {
            at: point(hole.at),
            turn: change.turn(hole.turn),
            ..hole
        }),
        Object::Cut(contour) => Object::Cut(change.contour(&contour)),
        Object::Drawing(drawing) => Object::Drawing(changed_drawing(board, drawing, change)),
        Object::Dimension(dimension) => Object::Dimension(changed_dimension(&dimension, change)),
        other => other,
    }
}

fn changed_drawing(board: &Board, mut drawing: Drawing, change: Change) -> Drawing {
    drawing.ink.shape = drawing.ink.shape.map(|at| change.point(at));
    if let InkShape::Text(text) = &mut drawing.ink.shape {
        match change {
            Change::Move(_) => {}
            Change::Turn(_, angle) | Change::Put { turn: angle, .. } => {
                *text = text.turned(angle, false);
            }
            Change::Flip(_) => *text = text.turned(0, true),
        }
    }
    drawing.plane = match drawing.plane {
        Plane::Copper(layer) => Plane::Copper(change.layer(layer, board)),
        Plane::Ink(side) => Plane::Ink(change.side(side)),
        Plane::Note => Plane::Note,
    };
    drawing
}

fn changed_dimension(dimension: &Dimension, change: Change) -> Dimension {
    let mut changed = match change {
        Change::Move(by) => dimension.moved(by),
        Change::Turn(pivot, angle) => dimension.turned(pivot, angle),
        Change::Flip(pivot) => dimension.mirrored(pivot.x),
        Change::Put { from, to, turn } => dimension.turned(from, turn).moved(Point {
            x: to.x.saturating_sub(from.x),
            y: to.y.saturating_sub(from.y),
        }),
    };
    if let Plane::Ink(side) = changed.plane {
        changed.plane = Plane::Ink(change.side(side));
    }
    changed
}

/// What takes an item away, if it is there.
pub(super) fn removed(board: &Board, item: BoardItem) -> Option<Command> {
    match item {
        BoardItem::Outline => board.outline.as_ref().map(|_| Command::SetOutline(None)),
        BoardItem::Caption(id) => {
            let mut part = board.parts.get(&id)?.clone();
            part.caption.take()?;
            Some(Command::Replace(id, Object::Part(part)))
        }
        BoardItem::Object(id) => object_of(board, id).map(|_| Command::Remove(id)),
    }
}
