//! The printed circuit board: its outline, layers, parts and copper.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::Rules;
use crate::units::Point;
use crate::{Bundles, Contour, Dimension, Exception, Hole, Id, Ink};

/// A side of the board, written like `:side top`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The front.
    #[default]
    Top,
    /// The back.
    Bottom,
}

impl Side {
    /// The other side.
    pub fn other(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

/// A layer of copper. The order is that from the front to the back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// The one on the front.
    #[default]
    Top,
    /// One inside of the board, counted from `1` below the front.
    Inner(u8),
    /// The one on the back.
    Bottom,
}

impl From<Side> for Layer {
    fn from(side: Side) -> Self {
        match side {
            Side::Top => Layer::Top,
            Side::Bottom => Layer::Bottom,
        }
    }
}

impl fmt::Display for Layer {
    /// Writes it as the files do, such as `inner1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Layer::Top => f.write_str("top"),
            Layer::Inner(number) => write!(f, "inner{number}"),
            Layer::Bottom => f.write_str("bottom"),
        }
    }
}

impl Layer {
    /// The side of the board that it is on, if it is not inside.
    pub fn side(self) -> Option<Side> {
        match self {
            Layer::Top => Some(Side::Top),
            Layer::Inner(_) => None,
            Layer::Bottom => Some(Side::Bottom),
        }
    }
}

/// The contents of one `.nva_pcb` file. An ID is used by one object only.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// How many layers of copper it has, at least two.
    pub layers: u8,
    /// What its copper has to keep to.
    pub rules: Rules,
    /// The line that the board is cut along.
    pub outline: Option<Contour>,
    /// Further lines that it is cut along. One inside of the outline cuts
    /// something out, and one beside it is around another board that is made
    /// together with this one.
    pub cuts: BTreeMap<Id, Contour>,
    /// The parts placed on the board.
    pub parts: BTreeMap<Id, Part>,
    /// Straight pieces of copper.
    pub tracks: BTreeMap<Id, Track>,
    /// Holes with copper that connect layers.
    pub vias: BTreeMap<Id, Via>,
    /// Areas that are filled with copper.
    pub zones: BTreeMap<Id, Zone>,
    /// Areas that something has to stay out of.
    pub keepouts: BTreeMap<Id, Keepout>,
    /// Holes without copper, such as those for screws.
    pub holes: BTreeMap<Id, Hole>,
    /// Lines, figures and texts that belong to no part.
    pub drawings: BTreeMap<Id, Drawing>,
    /// Sizes that are written on it.
    pub dimensions: BTreeMap<Id, Dimension>,
    /// Which of these go together.
    pub groups: Bundles,
    /// What is against its rules and fine as it is.
    pub exceptions: BTreeMap<Id, Exception>,
}

impl Default for Board {
    fn default() -> Self {
        Board {
            layers: Board::LEAST_LAYERS,
            rules: Rules::default(),
            outline: None,
            cuts: BTreeMap::new(),
            parts: BTreeMap::new(),
            tracks: BTreeMap::new(),
            vias: BTreeMap::new(),
            zones: BTreeMap::new(),
            keepouts: BTreeMap::new(),
            holes: BTreeMap::new(),
            drawings: BTreeMap::new(),
            dimensions: BTreeMap::new(),
            groups: Bundles::new(),
            exceptions: BTreeMap::new(),
        }
    }
}

impl Board {
    /// Whether something that can be in a [group](crate::Bundle) has this ID.
    pub fn has(&self, id: Id) -> bool {
        self.parts.contains_key(&id)
            || self.tracks.contains_key(&id)
            || self.vias.contains_key(&id)
            || self.zones.contains_key(&id)
            || self.keepouts.contains_key(&id)
            || self.holes.contains_key(&id)
            || self.cuts.contains_key(&id)
            || self.drawings.contains_key(&id)
            || self.dimensions.contains_key(&id)
    }

    /// How many layers of copper a board has if nothing is said about it.
    pub const LEAST_LAYERS: u8 = 2;
    /// How many it can have.
    pub const MOST_LAYERS: u8 = 32;

    /// Its layers of copper from the front to the back.
    pub fn copper(&self) -> impl DoubleEndedIterator<Item = Layer> + use<> {
        let inner = (1..self.layers.saturating_sub(1)).map(Layer::Inner);
        [Layer::Top].into_iter().chain(inner).chain([Layer::Bottom])
    }

    /// All lines that it is cut along, the outline first. A place is on the
    /// board if it is inside of an odd number of them.
    pub fn edges(&self) -> impl Iterator<Item = (Option<Id>, &Contour)> {
        let cuts = self.cuts.iter().map(|(id, contour)| (Some(*id), contour));
        self.outline
            .iter()
            .map(|outline| (None, outline))
            .chain(cuts)
    }

    /// Whether it has this layer.
    pub fn has_layer(&self, layer: Layer) -> bool {
        match layer {
            Layer::Top | Layer::Bottom => true,
            Layer::Inner(number) => number > 0 && number < self.layers.saturating_sub(1),
        }
    }

    /// How many layers of copper it has to have at least, so that everything
    /// on it has its layers.
    pub fn layers_in_use(&self) -> u8 {
        let inner = self.on_layers().map(|(.., layer)| match layer {
            Layer::Inner(number) => number,
            Layer::Top | Layer::Bottom => 0,
        });
        inner.max().unwrap_or(0).saturating_add(Board::LEAST_LAYERS)
    }

    /// Every layer that something is on, with what that is.
    pub(crate) fn on_layers(&self) -> impl Iterator<Item = (Id, &'static str, Layer)> {
        let tracks = self.tracks.iter();
        let tracks = tracks.map(|(id, track)| (*id, "track", track.layer));
        let vias = (self.vias.iter())
            .flat_map(|(id, via)| [via.from, via.to].map(|layer| (*id, "via", layer)));
        let zones = (self.zones.iter())
            .flat_map(|(id, zone)| zone.layers.iter().map(|layer| (*id, "zone", *layer)));
        let keepouts = self.keepouts.iter().flat_map(|(id, keepout)| {
            let layers = keepout.layers.iter();
            layers.map(|layer| (*id, "keepout", *layer))
        });
        let drawings = (self.drawings.iter()).filter_map(|(id, drawing)| match drawing.plane {
            Plane::Copper(layer) => Some((*id, "drawing", layer)),
            _ => None,
        });
        tracks
            .chain(vias)
            .chain(zones)
            .chain(keepouts)
            .chain(drawings)
    }
}

/// A part placed on the board.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    /// ID of the schematic symbol this part stands for.
    pub symbol: Option<Id>,
    /// Name of the footprint.
    pub footprint: Option<String>,
    /// Reference designator, such as `R1`.
    pub reference: String,
    /// Position of the footprint's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`.
    pub turn: u32,
    /// The side the part is mounted on.
    pub side: Side,
    /// Where the reference is printed, unless it is not.
    pub caption: Option<Caption>,
    /// The nets that its lands belong to, by the numbers of the lands.
    pub nets: BTreeMap<String, String>,
    /// Whether it is to stay where it is.
    pub locked: bool,
}

/// How the reference of a part is printed beside it. It is placed as in the
/// drawing of the footprint, and turned and mirrored with the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caption {
    /// Its middle, from the origin of the footprint.
    pub at: Point,
    /// The height of its capital letters in nanometers, more than zero.
    pub size: i64,
    /// Rotation in millidegrees, below `360_000`.
    pub turn: u32,
}

/// A straight piece of copper.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
    /// Width in nanometers, more than zero.
    pub width: i64,
    /// The layer it is on.
    pub layer: Layer,
    /// The net it belongs to.
    pub net: Option<String>,
}

/// A hole with copper around it that connects layers.
#[derive(Debug, Clone, PartialEq)]
pub struct Via {
    /// Its middle.
    pub at: Point,
    /// The diameter of its copper in nanometers, more than zero.
    pub size: i64,
    /// The diameter of its hole in nanometers, more than zero.
    pub drill: i64,
    /// The layer nearest to the front that it goes to.
    pub from: Layer,
    /// The layer nearest to the back that it goes to.
    pub to: Layer,
    /// The net it belongs to.
    pub net: Option<String>,
}

impl Default for Via {
    fn default() -> Self {
        Via {
            at: Point::default(),
            size: 0,
            drill: 0,
            from: Layer::Top,
            to: Layer::Bottom,
            net: None,
        }
    }
}

impl Via {
    /// Whether it goes through this layer.
    pub fn reaches(&self, layer: Layer) -> bool {
        (self.from..=self.to).contains(&layer)
    }

    /// Whether it goes through the whole board.
    pub fn is_through(&self) -> bool {
        (self.from, self.to) == (Layer::Top, Layer::Bottom)
    }
}

/// An area that is filled with copper, except around that of other nets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Zone {
    /// The net it belongs to.
    pub net: Option<String>,
    /// The layers that are filled.
    pub layers: BTreeSet<Layer>,
    /// The line around it.
    pub contour: Contour,
    /// How far the copper stays from that of other nets, unless a rule wants
    /// more.
    pub clearance: i64,
    /// Where the copper would be narrower than this there is none.
    pub width: i64,
    /// How it is connected to the lands of its net.
    pub joint: Joint,
    /// Where zones overlap, the one with the higher rank is filled.
    pub rank: u32,
    /// The lines that it is filled with, or `None` if it is filled all over.
    pub hatch: Option<Hatch>,
}

/// How a zone is filled with lines that go across one another, such as on a
/// board that is to bend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hatch {
    /// The width of the lines, more than zero. They are never narrower than the
    /// least width of the zone.
    pub width: i64,
    /// How far the lines are apart from edge to edge, more than zero.
    pub gap: i64,
    /// How far the lines are turned counter-clockwise, in millidegrees. Without
    /// a turn they are level and upright.
    pub turn: u32,
}

/// How the copper of a zone goes to a land.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Joint {
    /// The copper goes over the land.
    #[default]
    Solid,
    /// Narrow bridges lead to the land, so that it can be soldered.
    Thermal {
        /// How far the copper stays from the land.
        gap: i64,
        /// The width of the bridges, more than zero.
        spoke: i64,
    },
    /// The copper stays away from the land.
    Apart,
}

/// What can be kept out of an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Barred {
    /// Tracks.
    Tracks,
    /// Vias.
    Vias,
    /// The lands of parts.
    Lands,
    /// The copper of zones.
    Fill,
    /// Whole parts.
    Parts,
}

impl Barred {
    /// All of them.
    pub const ALL: [Barred; 5] = [
        Barred::Tracks,
        Barred::Vias,
        Barred::Lands,
        Barred::Fill,
        Barred::Parts,
    ];
}

/// An area that something has to stay out of, or that has rules of its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keepout {
    /// What rules call it, or nothing if none is about it.
    pub name: String,
    /// The line around it.
    pub contour: Contour,
    /// The layers it is on.
    pub layers: BTreeSet<Layer>,
    /// What has to stay out.
    pub barred: BTreeSet<Barred>,
}

/// Where something is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Plane {
    /// In copper.
    Copper(Layer),
    /// Printed on a side of the board.
    Ink(Side),
    /// Only in the file, for people. The board is made without it.
    Note,
}

/// Something drawn on the board that belongs to no part.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    /// Where it is drawn.
    pub plane: Plane,
    /// The net it belongs to, if it is in copper.
    pub net: Option<String>,
    /// What is drawn.
    pub ink: Ink,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_on_the_board_needs_its_layers() {
        let mut board = Board {
            layers: 6,
            ..Board::default()
        };
        assert_eq!(board.layers_in_use(), 2);
        let layers = BTreeSet::from([Layer::Top, Layer::Inner(1)]);
        let zone = Zone {
            layers: layers.clone(),
            ..Zone::default()
        };
        board.zones.insert(Id::from_u128(1), zone);
        assert_eq!(board.layers_in_use(), 3);
        let track = Track {
            layer: Layer::Inner(2),
            ..Track::default()
        };
        board.tracks.insert(Id::from_u128(2), track);
        assert_eq!(board.layers_in_use(), 4);
        // One from the front to the back goes through whatever is between.
        board.vias.insert(Id::from_u128(3), Via::default());
        assert_eq!(board.layers_in_use(), 4);
        let via = Via {
            to: Layer::Inner(3),
            ..Via::default()
        };
        board.vias.insert(Id::from_u128(3), via);
        assert_eq!(board.layers_in_use(), 5);
    }

    #[test]
    fn the_layers_go_from_the_front_to_the_back() {
        let mut board = Board::default();
        assert!(board.copper().eq([Layer::Top, Layer::Bottom]));
        board.layers = 4;
        let layers: Vec<Layer> = board.copper().collect();
        let inner = [Layer::Inner(1), Layer::Inner(2)];
        assert_eq!(layers, [Layer::Top, inner[0], inner[1], Layer::Bottom]);
        assert!(layers.is_sorted());
        assert!(layers.iter().all(|layer| board.has_layer(*layer)));
        assert!(!board.has_layer(Layer::Inner(3)) && !board.has_layer(Layer::Inner(0)));

        let via = Via {
            from: Layer::Inner(1),
            ..Via::default()
        };
        let reached = layers.iter().filter(|layer| via.reaches(**layer));
        assert_eq!(reached.count(), 3);
        assert!(!via.is_through() && Via::default().is_through());
    }
}
