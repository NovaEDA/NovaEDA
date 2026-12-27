//! The pieces of a footprint, and what can be done to one.

use nova_core::{
    Area, Contour, Footprint, Hole, Ink, InkShape, Land, LandKind, LandShape, Point, Size, beside,
    is_pin_number,
};

use crate::draw::{courtyard_mark, hole_mark, ink_mark, land_marks};
use crate::{Mark, Place};

/// Why a footprint cannot be changed like this. It is then as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FootprintError {
    /// The number of a land is empty or has a space, a bracket or a quote, or
    /// starts with a colon.
    #[error("{0:?} cannot be the number of a pad")]
    BadNumber(String),
    /// A width, a height, a radius or a drill is not more than zero.
    #[error("a size must be more than zero")]
    NoSize,
    /// The corners of a land are rounder than its size allows.
    #[error("a corner must not be larger than half of the pad")]
    Corner,
    /// A closed line has too few corners.
    #[error("the line encloses nothing")]
    NoInside,
    /// There would be more pieces than is sensible.
    #[error("these would be too many")]
    TooMany,
    /// The piece to change is not there.
    #[error("there is no such piece")]
    Missing,
}

/// Which piece of a footprint, by its place in the list of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PieceId {
    /// One of the lands.
    Land(usize),
    /// One of the holes without copper.
    Hole(usize),
    /// Something printed.
    Ink(usize),
    /// The area that the part takes.
    Keepout,
}

/// A piece of a footprint.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Copper for a pin.
    Land(Land),
    /// A hole without copper.
    Hole(Hole),
    /// Something printed.
    Ink(Ink),
    /// The area that the part takes.
    Keepout(Contour),
}

impl Piece {
    /// What a step calls it.
    pub(super) fn name(&self) -> String {
        match self {
            Piece::Land(land) => format!("pad {}", land.number),
            Piece::Hole(_) => "hole".to_string(),
            Piece::Ink(ink) => ink_name(&ink.shape).to_string(),
            Piece::Keepout(_) => "courtyard".to_string(),
        }
    }

    /// Checks that a file can hold it.
    pub(super) fn check(&self) -> Result<(), FootprintError> {
        let is_flat = |size: Size| size.width <= 0 || size.height <= 0;
        let is_closed = |contour: &Contour| {
            let is_round = contour.corners.iter().any(|corner| corner.over.is_some());
            contour.corners.len() >= if is_round { 2 } else { 3 }
        };
        match self {
            Piece::Land(land) => {
                let is_polygon = land.shape == LandShape::Polygon;
                let corners = 0..=land.size.width.min(land.size.height) / 2;
                if !is_pin_number(&land.number) {
                    Err(FootprintError::BadNumber(land.number.clone()))
                } else if is_polygon && !is_closed(&land.outline) {
                    Err(FootprintError::NoInside)
                } else if (!is_polygon && is_flat(land.size)) || land.drill.is_some_and(is_flat) {
                    Err(FootprintError::NoSize)
                } else if !is_polygon && !corners.contains(&land.corner) {
                    Err(FootprintError::Corner)
                } else {
                    Ok(())
                }
            }
            Piece::Hole(hole) if is_flat(hole.drill) => Err(FootprintError::NoSize),
            Piece::Ink(ink) => match &ink.shape {
                InkShape::Circle { radius: ..=0, .. } => Err(FootprintError::NoSize),
                InkShape::Text(text) if text.size <= 0 => Err(FootprintError::NoSize),
                InkShape::Polygon { contour, .. } if !is_closed(contour) => {
                    Err(FootprintError::NoInside)
                }
                shape if ink.width < 0 || (ink.width == 0 && !shape.is_filled()) => {
                    Err(FootprintError::NoSize)
                }
                _ => Ok(()),
            },
            Piece::Keepout(contour) if !is_closed(contour) => Err(FootprintError::NoInside),
            _ => Ok(()),
        }
    }

    /// The piece with every point at another place.
    fn map(self, point: impl Fn(Point) -> Point) -> Self {
        match self {
            Piece::Land(land) => Piece::Land(Land {
                at: point(land.at),
                ..land
            }),
            Piece::Hole(hole) => Piece::Hole(Hole {
                at: point(hole.at),
                ..hole
            }),
            Piece::Ink(ink) => Piece::Ink(Ink {
                shape: ink.shape.map(point),
                ..ink
            }),
            Piece::Keepout(contour) => Piece::Keepout(contour.map(point)),
        }
    }

    pub(super) fn moved(self, by: Point) -> Self {
        self.map(|point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        })
    }

    /// Turns it counter-clockwise by an angle in millidegrees.
    pub(super) fn turned(self, pivot: Point, angle: u32) -> Self {
        let mut piece = self.map(|point| {
            let (x, y) = from(pivot, point);
            beside(pivot, angle, x, y)
        });
        match &mut piece {
            Piece::Land(Land { turn, .. }) | Piece::Hole(Hole { turn, .. }) => {
                *turn = (*turn + angle) % 360_000;
            }
            Piece::Ink(Ink {
                shape: InkShape::Text(text),
                ..
            }) => *text = text.turned(angle, false),
            _ => {}
        }
        piece
    }

    /// Mirrors it left to right.
    pub(super) fn mirrored(self, pivot: Point) -> Self {
        let mut piece = self.map(|point| {
            let (x, y) = from(pivot, point);
            beside(pivot, 0, x.saturating_neg(), y)
        });
        match &mut piece {
            Piece::Land(land) => {
                land.turn = (360_000 - land.turn) % 360_000;
                land.outline = land.outline.map(|point| Point {
                    x: point.x.saturating_neg(),
                    y: point.y,
                });
            }
            Piece::Hole(hole) => hole.turn = (360_000 - hole.turn) % 360_000,
            Piece::Ink(Ink {
                shape: InkShape::Text(text),
                ..
            }) => *text = text.turned(0, true),
            _ => {}
        }
        piece
    }
}

/// How far right of and below a point another one is.
fn from(pivot: Point, point: Point) -> (i64, i64) {
    (
        point.x.saturating_sub(pivot.x),
        point.y.saturating_sub(pivot.y),
    )
}

/// What a step calls something that is drawn with a pen.
pub(crate) fn ink_name(shape: &InkShape) -> &'static str {
    match shape {
        InkShape::Line { .. } => "line",
        InkShape::Arc { .. } => "arc",
        InkShape::Circle { .. } => "circle",
        InkShape::Polygon { .. } => "polygon",
        InkShape::Text(_) => "text",
    }
}

/// As wide as high.
pub(super) fn even(size: i64) -> Size {
    Size {
        width: size,
        height: size,
    }
}

/// The land with what its kind and shape need, taken from what it was.
pub(super) fn fitted(mut land: Land, known: &Land) -> Land {
    if land.shape != known.shape {
        let box_of = |contour: &Contour| Area::around(contour.points()).unwrap_or_default();
        if land.shape == LandShape::Polygon && land.outline.corners.is_empty() {
            let (x, y) = (land.size.width / 2, land.size.height / 2);
            land.outline = Contour::rectangle(Point { x: -x, y: -y }, Point { x, y });
            land.size = Size::default();
        } else if known.shape == LandShape::Polygon {
            let area = box_of(&land.outline);
            land.size = Size {
                width: area.to.x - area.from.x,
                height: area.to.y - area.from.y,
            };
            land.outline = Contour::default();
        }
        if land.shape != LandShape::Rect {
            land.corner = 0;
        }
    }
    match (land.kind, land.drill) {
        (LandKind::Thru, None) => {
            let area = Area::around(land.outline.points());
            let size = area.map_or(land.size, |area| Size {
                width: area.to.x - area.from.x,
                height: area.to.y - area.from.y,
            });
            land.drill = Some(even((size.width.min(size.height) / 2).max(1)));
        }
        (LandKind::Smd | LandKind::Back, Some(_)) => land.drill = None,
        _ => {}
    }
    land
}

/// Every piece of a footprint.
pub(super) fn ids(footprint: &Footprint) -> impl Iterator<Item = PieceId> + use<> {
    let lands = (0..footprint.lands.len()).map(PieceId::Land);
    let holes = (0..footprint.holes.len()).map(PieceId::Hole);
    let ink = (0..footprint.ink.len()).map(PieceId::Ink);
    let keepout = footprint.keepout.is_some().then_some(PieceId::Keepout);
    lands.chain(holes).chain(ink).chain(keepout)
}

pub(super) fn get(footprint: &Footprint, id: PieceId) -> Option<Piece> {
    match id {
        PieceId::Land(at) => footprint.lands.get(at).cloned().map(Piece::Land),
        PieceId::Hole(at) => footprint.holes.get(at).copied().map(Piece::Hole),
        PieceId::Ink(at) => footprint.ink.get(at).cloned().map(Piece::Ink),
        PieceId::Keepout => footprint.keepout.clone().map(Piece::Keepout),
    }
}

/// Puts a piece in the place of another one of its kind.
pub(super) fn put(
    footprint: &mut Footprint,
    id: PieceId,
    piece: Piece,
) -> Result<(), FootprintError> {
    fn swap<T>(list: &mut [T], at: usize, new: T) -> Result<(), FootprintError> {
        *list.get_mut(at).ok_or(FootprintError::Missing)? = new;
        Ok(())
    }
    match (id, piece) {
        (PieceId::Land(at), Piece::Land(land)) => swap(&mut footprint.lands, at, land),
        (PieceId::Hole(at), Piece::Hole(hole)) => swap(&mut footprint.holes, at, hole),
        (PieceId::Ink(at), Piece::Ink(ink)) => swap(&mut footprint.ink, at, ink),
        (PieceId::Keepout, Piece::Keepout(contour)) => {
            footprint.keepout = Some(contour);
            Ok(())
        }
        _ => Err(FootprintError::Missing),
    }
}

/// Puts a piece at the end of the list of its kind.
pub(super) fn add(footprint: &mut Footprint, piece: Piece) -> PieceId {
    match piece {
        Piece::Land(land) => {
            footprint.lands.push(land);
            PieceId::Land(footprint.lands.len() - 1)
        }
        Piece::Hole(hole) => {
            footprint.holes.push(hole);
            PieceId::Hole(footprint.holes.len() - 1)
        }
        Piece::Ink(ink) => {
            footprint.ink.push(ink);
            PieceId::Ink(footprint.ink.len() - 1)
        }
        Piece::Keepout(contour) => {
            footprint.keepout = Some(contour);
            PieceId::Keepout
        }
    }
}

/// What is shown of a piece.
pub(super) fn marks_of(piece: &Piece, place: &Place) -> Vec<Mark> {
    match piece {
        Piece::Land(land) => land_marks(land, place),
        Piece::Hole(hole) => vec![hole_mark(hole, place)],
        Piece::Ink(ink) => vec![ink_mark(ink, place)],
        Piece::Keepout(contour) => vec![courtyard_mark(contour, place)],
    }
}
