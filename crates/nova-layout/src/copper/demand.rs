//! What the rules of a board want of its copper and its holes.

use std::collections::{BTreeMap, HashMap};

use nova_core::{
    Area, Board, Id, Kind, Layer, NetClass, Project, Quantity, Rules, Sizes, Span, Thing, Which,
    is_inside,
};

use super::{Layers, Owner};
use crate::Blob;
use crate::shape::touches;

/// What is wanted of a quantity, in nanometers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Demand {
    /// The least that is enough.
    pub least: i64,
    /// What it is unless it is chosen otherwise.
    pub usual: i64,
    /// The most that it may be, if there is one.
    pub most: Option<i64>,
    /// The place in [`Rules::custom`] of the rule that says so. Without one it
    /// is the classes and the limits.
    pub rule: Option<usize>,
}

/// Who says what is wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// A custom rule with this name, or with this number if it has none.
    Rule(String),
    /// The class with this name.
    Class(String),
    /// What counts for nets that no class has.
    Defaults,
    /// The limits of the board.
    Limits,
}

impl Demand {
    /// Whether less is enough for the other one, or as much but it may be
    /// more.
    fn is_stricter(&self, other: &Demand) -> bool {
        let most = |demand: &Demand| demand.most.unwrap_or(i64::MAX);
        (self.least, -most(self)) > (other.least, -most(other))
    }

    /// What is enough for both.
    pub(crate) fn and(self, other: Demand) -> Demand {
        let mosts = self.most.into_iter().chain(other.most);
        Demand {
            least: self.least.max(other.least),
            usual: self.usual.max(other.usual),
            most: mosts.min(),
            rule: match other.is_stricter(&self) {
                true => other.rule,
                false => self.rule,
            },
        }
    }
}

/// What the rules ask about something, as far as it was found out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Case {
    /// The sizes for its net.
    sizes: Sizes,
    /// The number of the pair that its net is of, and whether it is the
    /// positive one.
    pair: Option<(u32, bool)>,
    /// A bit for each custom rule that is for it.
    one: Vec<u64>,
    /// A bit for each custom rule that measures distances to it.
    other: Vec<u64>,
}

fn has_bit(bits: &[u64], number: usize) -> bool {
    (bits.get(number / 64)).is_some_and(|word| word & 1 << (number % 64) != 0)
}

/// An area that rules can be about.
#[derive(Debug, Clone)]
struct Named {
    name: String,
    layers: Layers,
    blob: Blob,
    /// The rectangle around it.
    around: Area,
}

/// Two nets that carry a signal together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pair {
    /// The name of the signal.
    pub(crate) name: String,
    /// The numbers of the positive one and of the other one.
    pub(crate) nets: [u32; 2],
}

/// The rules of a board, ready to be asked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Demands {
    rules: Rules,
    layers: Vec<Layer>,
    areas: Vec<Named>,
    /// The custom rules that say something about a quantity.
    about: BTreeMap<Quantity, Vec<usize>>,
    /// Whether some of them are only for single pads.
    is_about_pads: bool,
    pairs: Vec<Pair>,
    /// The number of the pair of a net, and whether it is the positive one.
    pair_of: HashMap<String, (u32, bool)>,
}

impl Demands {
    /// The rules of a board that has these nets.
    pub(crate) fn new(board: &Board, nets: &[&str]) -> Self {
        let rules = &board.rules;
        let numbers: HashMap<&str, u32> = nets.iter().copied().zip(0..).collect();
        let (mut pairs, mut pair_of) = (Vec::new(), HashMap::new());
        for (name, [positive, negative]) in nova_core::pairs(nets.iter().copied()) {
            let number = pairs.len() as u32;
            pair_of.insert(positive.to_string(), (number, true));
            pair_of.insert(negative.to_string(), (number, false));
            pairs.push(Pair {
                name,
                nets: [positive, negative].map(|net| numbers[net]),
            });
        }
        let mut about: BTreeMap<Quantity, Vec<usize>> = BTreeMap::new();
        for (number, rule) in rules.custom.iter().enumerate() {
            for quantity in rule.values.keys() {
                about.entry(*quantity).or_default().push(number);
            }
        }
        // Only custom rules ask for areas.
        let named = board.keepouts.values();
        let named = named.filter(|area| !area.name.is_empty() && !about.is_empty());
        let areas = named.map(|area| {
            let blob = Blob::polygon(area.contour.points());
            Named {
                name: area.name.clone(),
                layers: Layers::of(board, &area.layers),
                around: blob.area(),
                blob,
            }
        });
        let mut which = rules
            .custom
            .iter()
            .flat_map(|rule| [&rule.one, &rule.other]);
        Demands {
            is_about_pads: which.any(Which::is_about_pads),
            areas: areas.collect(),
            rules: rules.clone(),
            layers: board.copper().collect(),
            about,
            pairs,
            pair_of,
        }
    }

    /// The numbers of the areas that something is in, if only by a part of it.
    fn areas_at(&self, blob: &Blob, layers: Layers) -> Vec<usize> {
        let areas = self.areas.iter().enumerate();
        let around = blob.area();
        let at = areas.filter(|(_, area)| {
            !area.layers.common(layers).is_empty()
                && touches(&area.around, &around)
                && area.blob.gap(blob).width <= 0.0
        });
        at.map(|(number, _)| number).collect()
    }

    /// The numbers of the areas that all of a zone is in.
    fn areas_around(&self, zone: &Blob, layers: Layers) -> Vec<usize> {
        let areas = self.areas.iter().enumerate();
        let around = areas.filter(|(_, area)| {
            !area.layers.common(layers).is_empty()
                && zone.core.iter().all(|at| is_inside(*at, &area.blob.core))
        });
        around.map(|(number, _)| number).collect()
    }

    fn names(&self, areas: &[usize]) -> Vec<&str> {
        let names = areas.iter().map(|area| &*self.areas[*area].name);
        names.collect()
    }

    /// The nets that carry a signal together.
    pub(crate) fn pairs(&self) -> &[Pair] {
        &self.pairs
    }

    /// The signal that a net carries together with another one.
    fn signal(&self, net: Option<&str>) -> Option<&str> {
        let (number, _) = self.pair_of.get(net?)?;
        Some(&self.pairs[*number as usize].name)
    }

    /// Finds out what the rules ask about something.
    fn case(&self, thing: &Thing, class: Option<&NetClass>) -> Case {
        let mut case = Case {
            pair: thing.net.and_then(|net| self.pair_of.get(net).copied()),
            sizes: class.map_or(self.rules.defaults, |class| class.sizes),
            ..Case::default()
        };
        for (number, rule) in self.rules.custom.iter().enumerate() {
            for (bits, which) in [(&mut case.one, &rule.one), (&mut case.other, &rule.other)] {
                if number % 64 == 0 {
                    bits.push(0);
                }
                bits[number / 64] |= u64::from(which.has(thing)) << (number % 64);
            }
        }
        case
    }

    /// The same for copper of a net that belongs to no part and is made of
    /// these pieces.
    pub(crate) fn case_of(
        &self,
        kind: Kind,
        net: Option<&str>,
        blobs: &[Blob],
        layers: Layers,
    ) -> Case {
        let class = net.and_then(|net| self.rules.class_of(net));
        let areas = blobs.iter().flat_map(|blob| self.areas_at(blob, layers));
        let areas: Vec<usize> = areas.collect();
        let thing = Thing {
            kind,
            net,
            pair: self.signal(net),
            class: class.map(|class| &*class.name),
            part: None,
            pad: None,
            areas: self.names(&areas),
        };
        self.case(&thing, class)
    }

    /// What is wanted of something, or between it and whatever there is.
    pub(crate) fn of(&self, quantity: Quantity, one: &Case, layers: Layers) -> Demand {
        let usual = self.usual(quantity, one, None);
        self.first(quantity, layers, usual, |number| {
            let rule = &self.rules.custom[number];
            let is_for = has_bit(&one.one, number);
            if !quantity.is_between() {
                return is_for;
            }
            let is_to = has_bit(&one.other, number);
            (is_for && rule.other.is_all()) || (is_to && rule.one.is_all())
        })
    }

    /// Who says so.
    pub(crate) fn by(&self, quantity: Quantity, demand: &Demand, nets: [Option<&str>; 2]) -> By {
        if let Some(number) = demand.rule {
            return By::Rule(match &*self.rules.custom[number].name {
                "" => (number + 1).to_string(),
                name => name.to_string(),
            });
        }
        if quantity != Quantity::Clearance || demand.least <= self.least(quantity) {
            return By::Limits;
        }
        let signals = nets.map(|net| self.signal(net));
        let is_pair = signals[0].is_some() && signals[0] == signals[1];
        let classes = nets
            .into_iter()
            .flatten()
            .map(|net| self.rules.class_of(net));
        let mut classes = classes.flatten();
        let class = classes.find(|class| {
            let sizes = &class.sizes;
            sizes.clearance == demand.least || is_pair && sizes.gap_in_pair() == demand.least
        });
        class.map_or(By::Defaults, |class| By::Class(class.name.clone()))
    }

    /// What is wanted between two things.
    pub(crate) fn between(
        &self,
        quantity: Quantity,
        one: &Case,
        two: &Case,
        layers: Layers,
    ) -> Demand {
        let usual = self.usual(quantity, one, Some(two));
        let demand = self.first(quantity, layers, usual, |rule| {
            let is_for = |a: &Case, b: &Case| has_bit(&a.one, rule) && has_bit(&b.other, rule);
            is_for(one, two) || is_for(two, one)
        });
        let is_pair = match (one.pair, two.pair) {
            (Some((one, one_is)), Some((two, two_is))) => one == two && one_is != two_is,
            _ => false,
        };
        if quantity != Quantity::Clearance || !is_pair {
            return demand;
        }
        // The two nets of a pair may be as near as their gap wants it.
        let [one, two] = [one, two].map(|case| self.of(Quantity::PairGap, case, layers));
        let gap = one.and(two);
        let is_said = gap.rule.is_some_and(|rule| {
            let span = self.rules.custom[rule].values[&Quantity::PairGap];
            span.least.is_some()
        });
        if gap.least >= demand.least || !(is_said || demand.rule.is_none()) {
            return demand;
        }
        Demand {
            least: gap.least,
            usual: gap.least,
            most: None,
            rule: gap.rule.filter(|_| is_said),
        }
    }

    /// What is wanted of a whole net.
    pub(crate) fn of_net(&self, quantity: Quantity, net: &str) -> Demand {
        let layers = Layers(u32::MAX);
        let case = self.case_of(Kind::Track, Some(net), &[], layers);
        self.of(quantity, &case, layers)
    }

    /// How the copper of a net is drawn.
    pub(crate) fn sizes(&self, one: &Case, layers: Layers) -> Sizes {
        let demand = |quantity| self.of(quantity, one, layers);
        let ring = demand(Quantity::Ring).least;
        let drill = demand(Quantity::Drill).usual;
        let via = demand(Quantity::Via);
        // There is enough copper around the hole, unless the rules say so.
        let enough = via.usual.max(drill + 2 * ring);
        Sizes {
            clearance: one.sizes.clearance.max(self.rules.limits.clearance),
            width: demand(Quantity::Width).usual,
            via: via.most.map_or(enough, |most| enough.min(most)),
            drill,
            pair_width: Some(self.in_pair(one, layers).usual),
            pair_gap: Some(demand(Quantity::PairGap).usual),
        }
    }

    /// The width of the tracks of two nets that carry a signal together.
    fn in_pair(&self, one: &Case, layers: Layers) -> Demand {
        let limit = self.least(Quantity::Width);
        let usual = Demand {
            least: limit,
            usual: one.sizes.width_in_pair().max(limit),
            most: None,
            rule: None,
        };
        self.first(Quantity::Width, layers, usual, |rule| {
            has_bit(&one.one, rule)
        })
    }

    /// How far copper has to stay from others by its class.
    pub(super) fn clearance_of(&self, case: &Case) -> i64 {
        case.sizes.clearance
    }

    /// The most that two things ever have to stay apart, without the classes.
    pub(crate) fn most(&self, quantity: Quantity) -> i64 {
        let numbers = self.about.get(&quantity).into_iter().flatten();
        let spans = numbers.map(|number| self.rules.custom[*number].values[&quantity]);
        let leasts = spans.filter_map(|span| span.least);
        leasts.fold(self.least(quantity), i64::max)
    }

    /// The limit of a quantity.
    fn least(&self, quantity: Quantity) -> i64 {
        let limits = &self.rules.limits;
        match quantity {
            Quantity::Clearance => limits.clearance,
            Quantity::Width => limits.width,
            Quantity::Via => limits.via,
            Quantity::Drill => limits.drill,
            Quantity::Ring => limits.ring,
            Quantity::HoleGap => limits.hole_gap,
            Quantity::HoleClearance => limits.hole_clearance,
            Quantity::EdgeClearance => limits.edge_clearance,
            Quantity::PairGap => limits.clearance,
            Quantity::Uncoupled | Quantity::Length | Quantity::Skew | Quantity::Spread => 0,
        }
    }

    /// What the classes and the limits say.
    fn usual(&self, quantity: Quantity, one: &Case, two: Option<&Case>) -> Demand {
        let limit = self.least(quantity);
        let (least, usual) = match quantity {
            Quantity::Clearance => {
                let two = two.map_or(0, |two| two.sizes.clearance);
                let wanted = one.sizes.clearance.max(two).max(limit);
                (wanted, wanted)
            }
            Quantity::Width => (limit, one.sizes.width.max(limit)),
            Quantity::Via => (limit, one.sizes.via.max(limit)),
            Quantity::Drill => (limit, one.sizes.drill.max(limit)),
            Quantity::PairGap => {
                let gap = one.sizes.gap_in_pair().max(limit);
                (gap.min(one.sizes.clearance).max(limit), gap)
            }
            _ => (limit, limit),
        };
        Demand {
            least,
            usual,
            most: None,
            rule: None,
        }
    }

    /// What the first custom rule says that is for something, which is enough
    /// for all layers, or else what is usual.
    fn first(
        &self,
        quantity: Quantity,
        layers: Layers,
        usual: Demand,
        is_for: impl Fn(usize) -> bool,
    ) -> Demand {
        let Some(rules) = self.about.get(&quantity) else {
            return usual;
        };
        let rules = rules.iter().copied().filter(|rule| is_for(*rule));
        let rules: Vec<usize> = rules.collect();
        let on = |layer: Layer| {
            let mut rules = rules.iter().copied();
            let rule = rules.find(|rule| self.rules.custom[*rule].is_on(layer));
            rule.map_or(usual, |rule| {
                let span = self.rules.custom[rule].values[&quantity];
                let demand = with_span(usual, span);
                Demand {
                    rule: Some(rule),
                    ..demand
                }
            })
        };
        let all = self.layers.iter().enumerate();
        let asked = all.filter(|(number, _)| layers.has(*number));
        let demands = asked.map(|(_, layer)| on(*layer));
        demands.reduce(Demand::and).unwrap_or(usual)
    }
}

/// What a rule wants, with what it does not say as it is usual.
fn with_span(usual: Demand, span: Span) -> Demand {
    let least = span.least.unwrap_or(match span.most {
        Some(most) => usual.least.min(most),
        None => usual.least,
    });
    let chosen = span.usual.unwrap_or(usual.usual).max(least);
    Demand {
        least,
        usual: span.most.map_or(chosen, |most| chosen.min(most)),
        most: span.most,
        rule: None,
    }
}

/// The cases of all copper and holes of a board. Those that are alike for the
/// rules share one.
pub(super) struct Cases<'p> {
    demands: &'p Demands,
    project: &'p Project,
    nets: &'p [&'p str],
    /// The class of each net.
    classes: Vec<Option<&'p NetClass>>,
    known: HashMap<Alike, u32>,
    pub(super) all: Vec<Case>,
}

/// What the rules can tell apart.
#[derive(PartialEq, Eq, Hash)]
struct Alike {
    net: Option<u32>,
    about: Option<About>,
}

/// What custom rules can ask about something besides its net.
#[derive(PartialEq, Eq, Hash)]
struct About {
    kind: Kind,
    part: Option<Id>,
    /// The place of its land in the footprint, if rules ask for that.
    land: Option<usize>,
    /// The numbers of the areas it is in.
    areas: Vec<usize>,
}

impl<'p> Cases<'p> {
    pub(super) fn new(demands: &'p Demands, project: &'p Project, nets: &'p [&'p str]) -> Self {
        let board = &project.board;
        Cases {
            demands,
            project,
            nets,
            classes: nets.iter().map(|net| board.rules.class_of(net)).collect(),
            known: HashMap::new(),
            all: Vec::new(),
        }
    }

    /// The number of the case of something.
    pub(super) fn number(
        &mut self,
        owner: Owner,
        net: Option<u32>,
        blob: &Blob,
        layers: Layers,
    ) -> u32 {
        // Without custom rules only the net counts.
        let about = (!self.demands.rules.custom.is_empty()).then(|| {
            let (kind, part) = match owner {
                Owner::Land(part, _) => (Kind::Pad, Some(part)),
                Owner::PartHole(part, _) => (Kind::Hole, Some(part)),
                Owner::Track(_) => (Kind::Track, None),
                Owner::Via(_) => (Kind::Via, None),
                Owner::Drawing(_) => (Kind::Drawing, None),
                Owner::Zone(_) => (Kind::Zone, None),
                Owner::Hole(_) => (Kind::Hole, None),
            };
            let areas = match kind {
                Kind::Zone => self.demands.areas_around(blob, layers),
                _ => self.demands.areas_at(blob, layers),
            };
            let land = match owner {
                Owner::Land(_, number) if self.demands.is_about_pads => Some(number),
                _ => None,
            };
            About {
                kind,
                part,
                land,
                areas,
            }
        });
        let alike = Alike { net, about };
        if let Some(number) = self.known.get(&alike) {
            return *number;
        }
        let class = net.and_then(|net| self.classes[net as usize]);
        let about = alike.about.as_ref();
        let part = about.and_then(|about| self.project.board.parts.get(&about.part?));
        let footprint = part.and_then(|part| part.footprint.as_deref());
        let footprint = footprint.and_then(|name| self.project.libraries.footprint(name));
        let land = about.and_then(|about| footprint?.lands.get(about.land?));
        let thing = Thing {
            kind: about.map_or(Kind::Track, |about| about.kind),
            net: net.map(|net| self.nets[net as usize]),
            pair: (self.demands).signal(net.map(|net| self.nets[net as usize])),
            class: class.map(|class| &*class.name),
            part: part.map(|part| &*part.reference),
            pad: land.map(|land| &*land.number),
            areas: about.map_or(Vec::new(), |about| self.demands.names(&about.areas)),
        };
        let number = self.all.len() as u32;
        self.all.push(self.demands.case(&thing, class));
        self.known.insert(alike, number);
        number
    }
}
