//! How long the nets of a board should be.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{Project, Quantity};

use super::Scene;
use crate::NetLength;
use crate::check::SLACK;

/// How long rules want a net to be, in nanometers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LengthGoal {
    /// The least that is enough.
    pub least: Option<i64>,
    /// What it becomes if it is matched. There is none if a rule only says how
    /// long it may be at most.
    pub target: Option<i64>,
    /// The most that it may be.
    pub most: Option<i64>,
}

/// Whether a net is as long as it should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It is, or nothing says how long it should be.
    Fine,
    /// It is too short by this.
    Short(i64),
    /// It is too long by this.
    Long(i64),
}

/// A net with how long it is and how long it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetRow {
    /// Its name.
    pub net: String,
    /// How long it is.
    pub length: NetLength,
    /// Whether something of it is not connected yet.
    pub is_open: bool,
    /// How long rules want it to be, if there are some for it.
    pub goal: Option<LengthGoal>,
}

impl NetRow {
    /// Whether it is as long as it should be.
    pub fn standing(&self) -> Standing {
        let goal = self.goal.unwrap_or_default();
        let length = self.length.total();
        let slack = SLACK as i64;
        match (goal.least, goal.most) {
            (Some(least), _) if length + slack < least => Standing::Short(least - length),
            (_, Some(most)) if length > most + slack => Standing::Long(length - most),
            _ => Standing::Fine,
        }
    }
}

/// The lengths of nets, by their numbers.
pub(super) type Lengths = BTreeMap<u32, NetLength>;

/// How long a net is of which there may be nothing yet.
pub(super) fn total(lengths: &Lengths, net: u32) -> i64 {
    lengths.get(&net).copied().unwrap_or_default().total()
}

impl Scene {
    /// All nets that have tracks or vias, or that a rule says something about,
    /// by their names.
    pub fn net_rows(&self, project: &Project) -> Vec<NetRow> {
        let lengths = self.metal.lengths(project);
        let goals = self.goals(project, &lengths, true);
        let open: BTreeSet<u32> = self.air.iter().map(|air| air.net).collect();
        let numbers: BTreeSet<u32> = lengths.keys().chain(goals.keys()).copied().collect();
        let rows = numbers.into_iter().map(|net| NetRow {
            net: self.metal.nets[net as usize].clone(),
            length: lengths.get(&net).copied().unwrap_or_default(),
            is_open: open.contains(&net),
            goal: goals.get(&net).copied(),
        });
        let mut rows: Vec<NetRow> = rows.collect();
        rows.sort_by(|a, b| a.net.cmp(&b.net));
        rows
    }

    /// How long the nets should be that rules say something about. What the
    /// two nets of a pair want of each other can be left out.
    pub(super) fn goals(
        &self,
        project: &Project,
        lengths: &Lengths,
        with_skew: bool,
    ) -> BTreeMap<u32, LengthGoal> {
        let custom = &project.board.rules.custom;
        let demands = self.metal.demands();
        let asked = |quantity: Quantity| {
            let is_asked = custom
                .iter()
                .any(|rule| rule.values.contains_key(&quantity));
            let nets = self.metal.nets.iter().enumerate();
            let asked = nets
                .filter(move |_| is_asked)
                .filter_map(move |(net, name)| {
                    let demand = demands.of_net(quantity, name);
                    Some((net as u32, demand.rule?, demand))
                });
            asked.collect::<Vec<_>>()
        };
        let mut goals: BTreeMap<u32, LengthGoal> = BTreeMap::new();
        for (net, rule, _) in asked(Quantity::Length) {
            let span = custom[rule].values[&Quantity::Length];
            let middle = span
                .least
                .zip(span.most)
                .map(|(least, most)| least + (most - least) / 2);
            let goal = LengthGoal {
                least: span.least,
                target: span.usual.or(middle).or(span.least),
                most: span.most,
            };
            goals.insert(net, goal);
        }
        // The others of a group come up to the longest one.
        let mut groups: BTreeMap<usize, Vec<(u32, i64)>> = BTreeMap::new();
        for (net, rule, demand) in asked(Quantity::Spread) {
            let group = groups.entry(rule).or_default();
            group.extend(demand.most.map(|most| (net, most)));
        }
        let mut groups: Vec<Vec<(u32, i64)>> = groups.into_values().collect();
        if with_skew {
            let skews = asked(Quantity::Skew).into_iter();
            let skews: BTreeMap<u32, i64> = skews
                .filter_map(|(net, _, demand)| Some((net, demand.most?)))
                .collect();
            for pair in demands.pairs() {
                let most = pair.nets.iter().filter_map(|net| skews.get(net)).min();
                groups.extend(most.map(|most| pair.nets.map(|net| (net, *most)).to_vec()));
            }
        }
        for group in groups {
            let own = group.iter().map(|(net, _)| total(lengths, *net));
            let Some(longest) = own.max().filter(|longest| *longest > 0) else {
                continue;
            };
            for (net, most) in group {
                let goal = goals.entry(net).or_insert(LengthGoal {
                    most: Some(longest),
                    ..LengthGoal::default()
                });
                goal.least = goal.least.max(Some(longest - most));
                let target = goal.target.max(Some(longest));
                let limit = goal.most.unwrap_or(i64::MAX);
                goal.target = target.map(|target| target.min(limit));
            }
        }
        goals
    }
}
