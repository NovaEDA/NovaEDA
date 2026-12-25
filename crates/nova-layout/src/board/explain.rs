//! What the rules say about something on the board, and who says it.

use nova_core::{InkShape, Project, Quantity};

use super::{BoardItem, Scene};
use crate::copper::{Case, is_same_net};
use crate::{Blob, By, Demand, Fill, Layers, Owner};

/// What is wanted of a quantity of something, or between two things.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explained {
    /// What it is about.
    pub quantity: Quantity,
    /// What is wanted.
    pub demand: Demand,
    /// Who says so.
    pub by: By,
    /// What it is now, if that is known.
    pub is: Option<i64>,
}

/// A piece of something: copper, a hole or the copper of a zone.
struct Piece<'s> {
    owner: Owner,
    layers: Layers,
    net: Option<u32>,
    case: &'s Case,
    form: Form<'s>,
    /// Whether it is a hole, and if so whether there is copper in it.
    hole: Option<bool>,
}

#[derive(Clone, Copy)]
enum Form<'s> {
    Blob(&'s Blob),
    Fill(&'s Fill),
}

/// How far zones are looked at for something, in nanometers.
const FAR: i64 = 20_000_000;

impl Form<'_> {
    /// How far two are apart, if that is not too far to say.
    fn gap(self, other: Form) -> Option<f64> {
        let gap = match (self, other) {
            (Form::Blob(one), Form::Blob(two)) => one.gap(two).width,
            (Form::Fill(fill), Form::Blob(blob)) | (Form::Blob(blob), Form::Fill(fill)) => {
                fill.coast.gap(blob, FAR)
            }
            (Form::Fill(one), Form::Fill(two)) => one.coast.narrowest(&two.coast, FAR)?.0,
        };
        gap.is_finite().then_some(gap)
    }
}

impl Scene {
    /// What the rules say about something, or between it and another thing.
    /// What does not matter for them is left out.
    pub fn explain(
        &self,
        project: &Project,
        one: BoardItem,
        other: Option<BoardItem>,
    ) -> Vec<Explained> {
        let one = self.pieces(project, one);
        let found = Quantity::ALL
            .into_iter()
            .filter_map(|quantity| match other {
                None => self.alone(project, quantity, &one),
                Some(other) => self.apart(quantity, &one, &self.pieces(project, other)),
            });
        found.collect()
    }

    /// All that something is made of.
    fn pieces(&self, project: &Project, item: BoardItem) -> Vec<Piece<'_>> {
        let (metal, id) = (&self.metal, item.id());
        let is_of = |owner: Owner| Some(owner.id()) == id;
        let copper = metal.copper.iter().enumerate();
        let copper = copper.filter(|(_, copper)| is_of(copper.owner));
        let copper = copper.map(|(number, copper)| Piece {
            owner: copper.owner,
            layers: copper.layers,
            net: copper.net,
            case: metal.copper_case(number),
            form: Form::Blob(&copper.blob),
            hole: None,
        });
        let bores = metal.bores.iter().enumerate();
        let bores = bores.filter(|(_, bore)| is_of(bore.owner));
        let bores = bores.map(|(number, bore)| Piece {
            owner: bore.owner,
            layers: bore.layers,
            net: bore.net,
            case: metal.bore_case(number),
            form: Form::Blob(&bore.blob),
            hole: Some(bore.is_plated),
        });
        let fills = self.fills.iter().filter(|fill| Some(fill.zone) == id);
        let fills = fills.map(|fill| Piece {
            owner: Owner::Zone(fill.zone),
            layers: Layers::only(&project.board, fill.layer),
            net: fill.net,
            case: metal.zone_case(fill.zone),
            form: Form::Fill(fill),
            hole: None,
        });
        copper.chain(bores).chain(fills).collect()
    }

    /// The names of the nets of two pieces.
    fn by(&self, quantity: Quantity, demand: &Demand, nets: [Option<u32>; 2]) -> By {
        let metal = &self.metal;
        let nets = nets.map(|net| net.map(|net| &*metal.nets[net as usize]));
        metal.demands().by(quantity, demand, nets)
    }

    fn alone(&self, project: &Project, quantity: Quantity, all: &[Piece]) -> Option<Explained> {
        let is_of_net = matches!(
            quantity,
            Quantity::Uncoupled | Quantity::Length | Quantity::Skew | Quantity::Spread
        );
        let mut found: Option<(Demand, By)> = None;
        let mut is: Option<i64> = None;
        for piece in all {
            let now = match self.size_of(project, quantity, piece, all) {
                Size::None => continue,
                Size::Unknown => None,
                Size::Is(size) => Some(size),
            };
            is = is.into_iter().chain(now).min();
            let demands = self.metal.demands();
            let demand = match piece.net {
                Some(net) if is_of_net => demands.of_net(quantity, &self.metal.nets[net as usize]),
                _ => demands.of(quantity, piece.case, piece.layers),
            };
            // Only custom rules say something about whole nets.
            if is_of_net && demand.rule.is_none() {
                continue;
            }
            let by = self.by(quantity, &demand, [piece.net, None]);
            // The strictest one of all pieces is told.
            found = Some(match found {
                None => (demand, by),
                Some((known, _)) if demand.least > known.least => (known.and(demand), by),
                Some((known, by)) => (known.and(demand), by),
            });
        }
        found.map(|(demand, by)| Explained {
            quantity,
            demand,
            by,
            is,
        })
    }

    fn apart(&self, quantity: Quantity, ones: &[Piece], others: &[Piece]) -> Option<Explained> {
        if !quantity.is_between() {
            return None;
        }
        let mut worst: Option<(f64, Explained)> = None;
        for one in ones {
            for two in others {
                let layers = one.layers.common(two.layers);
                let is_meant = match (quantity, one.hole, two.hole) {
                    (Quantity::Clearance, None, None) => one.net != two.net,
                    (Quantity::HoleGap, Some(_), Some(_)) => true,
                    (Quantity::HoleClearance, None, Some(is_plated))
                    | (Quantity::HoleClearance, Some(is_plated), None) => {
                        !(is_plated && is_same_net(one.net, two.net))
                    }
                    _ => false,
                };
                if !is_meant || layers.is_empty() {
                    continue;
                }
                let demands = self.metal.demands();
                let demand = demands.between(quantity, one.case, two.case, layers);
                let gap = one.form.gap(two.form);
                // The place that is the nearest to be wrong is told.
                let left = gap.unwrap_or(f64::INFINITY) - demand.least as f64;
                if worst.as_ref().is_none_or(|(known, _)| left < *known) {
                    let explained = Explained {
                        quantity,
                        demand,
                        by: self.by(quantity, &demand, [one.net, two.net]),
                        is: gap.map(|gap| gap.round() as i64),
                    };
                    worst = Some((left, explained));
                }
            }
        }
        worst.map(|(_, explained)| explained)
    }
}

/// What is known of a quantity of a piece.
enum Size {
    /// It has none.
    None,
    /// It has one that depends on others.
    Unknown,
    Is(i64),
}

impl Scene {
    fn size_of(&self, project: &Project, quantity: Quantity, piece: &Piece, all: &[Piece]) -> Size {
        let board = &project.board;
        let is_hole = piece.hole.is_some();
        let is_led = matches!(piece.owner, Owner::Track(_) | Owner::Via(_)) && !is_hole;
        let pairs = self.metal.demands().pairs();
        let is_in_pair = piece
            .net
            .is_some_and(|net| pairs.iter().any(|pair| pair.nets.contains(&net)));
        match (quantity, piece.owner, piece.form) {
            (Quantity::Clearance, ..) if !is_hole => Size::Unknown,
            // The copper around a hole is nearer to the edge.
            (Quantity::EdgeClearance, ..) if piece.hole != Some(true) => Size::Unknown,
            (Quantity::HoleGap | Quantity::HoleClearance, ..) if is_hole => Size::Unknown,
            (Quantity::Width, Owner::Track(id), _) => Size::Is(board.tracks[&id].width),
            (Quantity::Width, Owner::Drawing(id), _) => {
                let ink = &board.drawings[&id].ink;
                match ink.shape.is_filled() || matches!(ink.shape, InkShape::Text(_)) {
                    true => Size::None,
                    false => Size::Is(ink.width),
                }
            }
            (Quantity::Width, Owner::Zone(id), _) => Size::Is(board.zones[&id].width),
            (Quantity::Via, Owner::Via(id), _) if !is_hole => Size::Is(board.vias[&id].size),
            (Quantity::Drill, _, Form::Blob(blob)) if is_hole => Size::Is(2 * blob.radius),
            (Quantity::Ring, owner, Form::Blob(hole)) if piece.hole == Some(true) => {
                let mut around = all.iter().filter(|one| one.hole.is_none());
                let around = around.find(|one| one.owner == owner).map(|one| one.form);
                match around {
                    Some(Form::Blob(around)) => Size::Is(around.margin(hole).round() as i64),
                    _ => Size::Unknown,
                }
            }
            (Quantity::PairGap, Owner::Track(_), _) if is_in_pair => Size::Unknown,
            (Quantity::Length, ..) if is_led => {
                let length = |net| self.metal.length(project, net).total();
                piece.net.map_or(Size::None, |net| Size::Is(length(net)))
            }
            (Quantity::Uncoupled | Quantity::Skew, ..) if is_led && is_in_pair => Size::Unknown,
            (Quantity::Spread, ..) if is_led && piece.net.is_some() => Size::Unknown,
            _ => Size::None,
        }
    }
}
