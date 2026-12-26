//! Whether a board can be made as it is, and does what the schematic says.
//!
//! Every rule is looked at by a function of its own, which returns what is
//! against it.

mod edges;
mod ends;
mod lengths;
mod metal;
mod names;
mod pairs;
mod parts;
mod print;
mod sizes;

use std::collections::{BTreeSet, HashMap};

use nova_core::units::format_mm;
use nova_core::{
    Board, Exception, FindingKind, Footprint, Found, Id, Layer, Level, Limits, Point, Project,
    Quantity, Review, names_on, parallel,
};

use crate::copper::{Case, Copper, Demand, Metal, Owner};
use crate::{BoardItem, Filler, Layers, Scene};

/// How much less than what is asked for is still enough, in nanometers. Places
/// are rounded, here and in the files of others.
pub(crate) const SLACK: f64 = 500.0;

/// What a board is checked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// The board has an edge, which does not cross itself.
    Outline,
    /// Everything is inside of the edge.
    Outside,
    /// Copper of different nets does not touch.
    Short,
    /// Copper of different nets stays apart.
    Clearance,
    /// Copper stays away from the holes of others.
    HoleClearance,
    /// Holes stay away from each other.
    HoleGap,
    /// Copper and holes stay away from the edge.
    EdgeClearance,
    /// Copper is wide enough.
    Width,
    /// Vias are large enough.
    ViaSize,
    /// Holes are large enough.
    Drill,
    /// There is enough copper around holes.
    Ring,
    /// The tracks of a pair of nets are as far apart as they should be.
    PairGap,
    /// The tracks of a pair of nets are side by side.
    Uncoupled,
    /// Nets are as long as they should be.
    Length,
    /// The two nets of a pair are as long as each other.
    Skew,
    /// Nets that belong together are about as long.
    Spread,
    /// Nothing is where it is kept out.
    Keepout,
    /// Parts do not overlap.
    Courtyard,
    /// Everything on a net is connected.
    Open,
    /// The design says nothing that cannot be.
    Design(FindingKind),
    /// No pins come out where a part is on the other side.
    PinBelow,
    /// Tracks go from something to something.
    LooseEnd,
    /// Vias connect layers.
    LooseVia,
    /// Zones have copper.
    EmptyZone,
    /// It is said which of two zones comes first.
    ZoneRank,
    /// A pad in a zone does not hang on one spoke.
    Spokes,
    /// There is solder mask between pads.
    MaskBridge,
    /// Nothing is printed on pads or over the edge.
    Print,
    /// The rules of nets do not go below the limits.
    Limits,
    /// What rules are about is there.
    UnknownName,
    /// The board is as the schematic says.
    Schematic,
}

impl Rule {
    /// Every rule but those of the design, from the worst to the least.
    pub fn all() -> impl Iterator<Item = Rule> {
        [
            Rule::Outline,
            Rule::Outside,
            Rule::Short,
            Rule::Clearance,
            Rule::HoleClearance,
            Rule::HoleGap,
            Rule::EdgeClearance,
            Rule::Width,
            Rule::ViaSize,
            Rule::Drill,
            Rule::Ring,
            Rule::PairGap,
            Rule::Uncoupled,
            Rule::Length,
            Rule::Skew,
            Rule::Spread,
            Rule::Keepout,
            Rule::Courtyard,
            Rule::Open,
            Rule::PinBelow,
            Rule::LooseEnd,
            Rule::LooseVia,
            Rule::EmptyZone,
            Rule::ZoneRank,
            Rule::Spokes,
            Rule::MaskBridge,
            Rule::Print,
            Rule::Limits,
            Rule::UnknownName,
            Rule::Schematic,
        ]
        .into_iter()
    }

    /// How bad it is to be against it, if the design says nothing about it.
    pub fn level(self) -> Level {
        match self {
            Rule::Outline
            | Rule::Outside
            | Rule::Short
            | Rule::Clearance
            | Rule::HoleClearance
            | Rule::HoleGap
            | Rule::EdgeClearance
            | Rule::Width
            | Rule::ViaSize
            | Rule::Drill
            | Rule::Ring
            | Rule::PairGap
            | Rule::Uncoupled
            | Rule::Length
            | Rule::Skew
            | Rule::Spread
            | Rule::Keepout
            | Rule::Courtyard
            | Rule::Open => Level::Error,
            Rule::Design(kind) => kind.level(),
            Rule::PinBelow
            | Rule::LooseEnd
            | Rule::LooseVia
            | Rule::EmptyZone
            | Rule::ZoneRank
            | Rule::Spokes
            | Rule::MaskBridge
            | Rule::Print
            | Rule::Limits
            | Rule::UnknownName
            | Rule::Schematic => Level::Warning,
        }
    }

    /// What it is called in the output for other programs, such as
    /// `hole-clearance`.
    pub fn name(self) -> &'static str {
        match self {
            Rule::Outline => "outline",
            Rule::Outside => "outside",
            Rule::Short => "short",
            Rule::Clearance => "clearance",
            Rule::HoleClearance => "hole-clearance",
            Rule::HoleGap => "hole-gap",
            Rule::EdgeClearance => "edge-clearance",
            Rule::Width => "width",
            Rule::ViaSize => "via-size",
            Rule::Drill => "drill",
            Rule::Ring => "ring",
            Rule::PairGap => "pair-gap",
            Rule::Uncoupled => "uncoupled",
            Rule::Length => "length",
            Rule::Skew => "skew",
            Rule::Spread => "spread",
            Rule::Keepout => "keepout",
            Rule::Courtyard => "courtyard",
            Rule::Open => "open",
            Rule::Design(kind) => kind.name(),
            Rule::PinBelow => "pin-below",
            Rule::LooseEnd => "loose-end",
            Rule::LooseVia => "loose-via",
            Rule::EmptyZone => "empty-zone",
            Rule::ZoneRank => "zone-rank",
            Rule::Spokes => "spokes",
            Rule::MaskBridge => "mask-bridge",
            Rule::Print => "print",
            Rule::Limits => "limits",
            Rule::UnknownName => "unknown-name",
            Rule::Schematic => "schematic",
        }
    }
}

/// Something on a board that is against a rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    /// The rule.
    pub rule: Rule,
    /// What it is about.
    pub items: Vec<BoardItem>,
    /// Where to look, if it is at one place.
    pub at: Option<Point>,
    /// The layer of copper that it is on, if it is on one.
    pub layer: Option<Layer>,
    /// What is wrong, to show to the user.
    pub message: String,
}

impl Fault {
    /// A fault without a place.
    fn new(rule: Rule, message: String) -> Self {
        Fault {
            rule,
            items: Vec::new(),
            at: None,
            layer: None,
            message,
        }
    }

    /// The same about things that copper and holes belong to.
    fn of(mut self, owners: impl IntoIterator<Item = Owner>) -> Self {
        for owner in owners {
            let item = BoardItem::Object(owner.id());
            if !self.items.contains(&item) {
                self.items.push(item);
            }
        }
        self
    }

    /// The same at a place.
    fn at(mut self, at: Point) -> Self {
        self.at = Some(at);
        self
    }

    /// The same on a layer.
    fn on(mut self, layer: Option<Layer>) -> Self {
        self.layer = layer;
        self
    }
}

impl Found for Fault {
    fn rule(&self) -> &'static str {
        self.rule.name()
    }

    fn level(&self) -> Level {
        self.rule.level()
    }

    fn about(&self) -> BTreeSet<Id> {
        match self.rule {
            // About whole nets, which get other tracks all the time.
            Rule::Uncoupled | Rule::Length | Rule::Skew | Rule::Spread => BTreeSet::new(),
            _ => (self.items.iter())
                .filter_map(|item| match item {
                    BoardItem::Outline => None,
                    BoardItem::Caption(id) | BoardItem::Object(id) => Some(*id),
                })
                .collect(),
        }
    }

    fn message(&self) -> &str {
        &self.message
    }
}

/// Finds everything on the board of a design that is against a rule. Errors
/// come before warnings, and what is against the same rule is together. The
/// order is the same every time. What the design says about its checks is not
/// looked at, see [`review_drc`].
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Project, Via};
/// use nova_layout::{Rule, drc};
///
/// let mut project = Project::default();
/// assert!(drc(&project).is_empty());
/// project.board.vias.insert(Id::new_v4(), Via::default());
/// assert_eq!(drc(&project)[0].rule, Rule::Outline);
/// ```
pub fn drc(project: &Project) -> Vec<Fault> {
    Scene::new(project, &mut Filler::default()).check(project)
}

/// The same, sorted by what the board says about it: what has to be looked at,
/// and what is fine as it is.
pub fn review_drc(project: &Project) -> Review<Fault> {
    review_faults(project, drc(project))
}

/// Sorts what [`drc`] found as [`review_drc`] does.
pub fn review_faults(project: &Project, faults: Vec<Fault>) -> Review<Fault> {
    let board = &project.board;
    let (exceptions, levels) = (&board.exceptions, &board.rules.levels);
    Review::new(faults, exceptions, levels, names_on(board))
}

/// Says that something [`drc`] found is fine as it is, and why.
pub fn drc_exception(board: &Board, fault: &Fault, note: impl Into<String>) -> Exception {
    Exception::new(fault, note, names_on(board))
}

impl Scene {
    /// As [`drc`], for a design whose board is already looked at.
    pub fn check(&self, project: &Project) -> Vec<Fault> {
        let check = Check::new(project, self);
        let rules: [fn(&Check) -> Vec<Fault>; 25] = [
            edges::outline,
            edges::outside,
            edges::clearance,
            metal::clearance,
            metal::zones,
            metal::hole_gap,
            sizes::copper,
            sizes::holes,
            sizes::limits,
            pairs::gaps,
            pairs::uncoupled,
            lengths::lengths,
            lengths::skews,
            lengths::spreads,
            names::unknown,
            parts::keepouts,
            parts::courtyards,
            parts::design,
            ends::open,
            ends::tracks,
            ends::vias,
            ends::zones,
            ends::spokes,
            print::mask,
            print::print,
        ];
        let mut faults: Vec<Fault> =
            parallel::map(&rules, usize::MAX, |rule| rule(&check)).concat();
        // What is against one rule stays in the order it was found in.
        let order: HashMap<&str, usize> = (Rule::all().map(Rule::name)).zip(0..).collect();
        faults.sort_by_key(|fault| {
            let of_rule = order.get(fault.rule.name()).copied();
            // Those of the design are the last of the errors.
            (fault.level(), of_rule.unwrap_or(usize::MAX))
        });
        faults
    }
}

/// A board while it is checked.
struct Check<'p> {
    project: &'p Project,
    board: &'p Board,
    limits: &'p Limits,
    scene: &'p Scene,
    metal: &'p Metal,
    /// The footprints of the parts that have one.
    footprints: HashMap<Id, &'p Footprint>,
}

impl<'p> Check<'p> {
    fn new(project: &'p Project, scene: &'p Scene) -> Self {
        let board = &project.board;
        // Many parts share a footprint, which is then looked up once.
        let mut known: HashMap<&str, Option<&Footprint>> = HashMap::new();
        let mut footprints = HashMap::new();
        for (id, part) in &board.parts {
            if let Some(name) = part.footprint.as_deref()
                && let Some(footprint) =
                    *(known.entry(name)).or_insert_with(|| project.libraries.footprint(name))
            {
                footprints.insert(*id, footprint);
            }
        }
        Check {
            project,
            board,
            limits: &board.rules.limits,
            scene,
            metal: &scene.metal,
            footprints,
        }
    }

    fn name(&self, owner: Owner) -> String {
        owner.name(self.project)
    }

    /// What a hole is called: that of a via is not the via itself.
    fn hole_name(&self, owner: Owner) -> String {
        match owner {
            Owner::PartHole(..) | Owner::Hole(_) => self.name(owner),
            _ => format!("the hole of {}", self.name(owner)),
        }
    }

    /// What is wanted between two things.
    fn between(&self, quantity: Quantity, one: &Case, two: &Case, layers: Layers) -> Demand {
        self.metal.demands().between(quantity, one, two, layers)
    }

    /// What is wanted of something.
    fn of(&self, quantity: Quantity, one: &Case, layers: Layers) -> Demand {
        self.metal.demands().of(quantity, one, layers)
    }

    /// The most that this quantity is anywhere.
    fn most(&self, quantity: Quantity) -> i64 {
        self.metal.demands().most(quantity)
    }

    /// Which rule wants something, as it is added to a message.
    fn by(&self, demand: &Demand) -> String {
        let name = demand.rule.map(|rule| self.rule_name(rule));
        name.map_or(String::new(), |name| format!(" (rule {name})"))
    }

    /// What a custom rule is called, which is its number if it has no name.
    fn rule_name(&self, number: usize) -> String {
        match &*self.board.rules.custom[number].name {
            "" => (number + 1).to_string(),
            name => name.to_string(),
        }
    }

    /// The first of some layers, from the front.
    fn layer(&self, layers: Layers) -> Option<Layer> {
        let mut copper = self.board.copper().enumerate();
        copper.find_map(|(number, layer)| layers.has(number).then_some(layer))
    }

    /// The number of the pin that a land is for.
    fn pin(&self, owner: Owner) -> Option<(Id, &str)> {
        let Owner::Land(id, at) = owner else {
            return None;
        };
        let land = self.footprints.get(&id)?.lands.get(at)?;
        Some((id, &land.number))
    }

    /// Whether two pieces of copper may touch.
    fn belong_together(&self, one: &Copper, two: &Copper) -> bool {
        match (one.net, two.net) {
            (None, None) => match (self.pin(one.owner), self.pin(two.owner)) {
                // Two pins that nothing is said about are not the same.
                (Some(one), Some(two)) => one == two,
                _ => true,
            },
            (one, two) => one == two,
        }
    }
}

/// Such as `0.3mm where 0.2mm is the most`, for what is more than it may be.
fn more(is: f64, most: i64) -> String {
    let is = format_mm(is.round() as i64);
    format!("{is} where {} is the most", format_mm(most))
}

/// Whether something is more than it may be.
fn is_more(is: f64, demand: &Demand) -> bool {
    demand.most.is_some_and(|most| is > most as f64 + SLACK)
}

/// Such as `0.1mm of 0.2mm`, for what is less than it has to be.
fn less(is: f64, wanted: i64) -> String {
    let is = (is.round() as i64).max(0);
    format!("{} of {}", format_mm(is), format_mm(wanted))
}

/// Whether something is less than it has to be.
fn is_less(is: f64, wanted: i64) -> bool {
    is + SLACK < wanted as f64
}
