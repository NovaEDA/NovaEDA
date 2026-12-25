//! Nets that are too short or too long, by themselves or next to others.

use std::collections::{BTreeMap, HashSet};

use nova_core::Quantity;
use nova_core::units::format_mm;

use super::{Check, Fault, Rule, is_less, is_more, less, more};
use crate::Owner;
use crate::copper::Demand;

/// Nets with what a rule wants of them and how long they are.
type Measured = BTreeMap<u32, (Demand, i64)>;

impl Check<'_> {
    /// The nets that custom rules want something of. How long the others are
    /// is not found out, since most boards have no such rules.
    fn measured(&self, quantity: Quantity) -> Measured {
        let is_asked = |rule: &nova_core::CustomRule| rule.values.contains_key(&quantity);
        if !self.board.rules.custom.iter().any(is_asked) {
            return Measured::new();
        }
        let lengths = self.metal.lengths(self.project).into_iter();
        let wanted = lengths.filter_map(|(net, length)| {
            let demand = (self.metal.demands()).of_net(quantity, &self.metal.nets[net as usize]);
            demand.rule.map(|_| (net, (demand, length.total())))
        });
        wanted.collect()
    }

    /// The nets that are not connected yet.
    fn unfinished(&self) -> HashSet<u32> {
        self.scene.air.iter().map(|air| air.net).collect()
    }

    /// The tracks and the vias of a net.
    fn led(&self, net: u32) -> Vec<Owner> {
        let copper = self.metal.copper.iter();
        let copper = copper.filter(|copper| copper.net == Some(net));
        let owners = copper.map(|copper| copper.owner);
        owners
            .filter(|owner| matches!(owner, Owner::Track(_) | Owner::Via(_)))
            .collect()
    }

    fn net_name(&self, net: u32) -> &str {
        &self.metal.nets[net as usize]
    }

    /// One net that is too long next to another one, or too short.
    fn apart(&self, rule: Rule, net: u32, what: &str, other: u32, by: (i64, &Demand)) -> Fault {
        let (length, wanted) = by;
        let most = wanted.most.unwrap_or(i64::MAX);
        let message = format!(
            "The net {} is {what} than {}: by {} where {} is the most{}",
            self.net_name(net),
            self.net_name(other),
            format_mm(length),
            format_mm(most),
            self.by(wanted)
        );
        Fault::new(rule, message).of(self.led(net))
    }
}

/// Nets that are not as long as a rule wants them.
pub(super) fn lengths(check: &Check) -> Vec<Fault> {
    let unfinished = check.unfinished();
    let measured = check.measured(Quantity::Length).into_iter();
    let faults = measured.filter_map(|(net, (wanted, length))| {
        let (name, by) = (check.net_name(net), check.by(&wanted));
        let length = length as f64;
        let message = if is_more(length, &wanted) {
            format!(
                "Too long: the net {name}, {}{by}",
                more(length, wanted.most?)
            )
        } else if is_less(length, wanted.least) && !unfinished.contains(&net) {
            // Until it is connected it can still become longer.
            format!(
                "Too short: the net {name}, {}{by}",
                less(length, wanted.least)
            )
        } else {
            return None;
        };
        Some(Fault::new(Rule::Length, message).of(check.led(net)))
    });
    faults.collect()
}

/// Pairs of nets of which one is much longer than the other one.
pub(super) fn skews(check: &Check) -> Vec<Fault> {
    let (measured, unfinished) = (check.measured(Quantity::Skew), check.unfinished());
    let pairs = check.metal.demands().pairs().iter();
    let faults = pairs.filter_map(|pair| {
        let [(wanted, one), (also, two)] =
            [measured.get(&pair.nets[0])?, measured.get(&pair.nets[1])?];
        if pair.nets.iter().any(|net| unfinished.contains(net)) {
            return None;
        }
        let wanted = wanted.and(*also);
        let [short, long] = match one > two {
            true => [pair.nets[1], pair.nets[0]],
            false => pair.nets,
        };
        let skew = (one - two).abs();
        is_more(skew as f64, &wanted)
            .then(|| check.apart(Rule::Skew, long, "longer", short, (skew, &wanted)))
    });
    faults.collect()
}

/// Nets that are much shorter than the longest one that the same rule is for.
pub(super) fn spreads(check: &Check) -> Vec<Fault> {
    let unfinished = check.unfinished();
    let mut groups: BTreeMap<Option<usize>, Vec<(u32, Demand, i64)>> = BTreeMap::new();
    for (net, (wanted, length)) in check.measured(Quantity::Spread) {
        if !unfinished.contains(&net) {
            let group = groups.entry(wanted.rule).or_default();
            group.push((net, wanted, length));
        }
    }
    let mut faults = Vec::new();
    for group in groups.values() {
        // The first of those that are as long, so that it is always the same.
        let longest = group.iter().rev().max_by_key(|(.., length)| length);
        let Some((longest, _, most)) = longest else {
            continue;
        };
        for (net, wanted, length) in group {
            let missing = most - length;
            if is_more(missing as f64, wanted) {
                let by = (missing, wanted);
                faults.push(check.apart(Rule::Spread, *net, "shorter", *longest, by));
            }
        }
    }
    faults
}
