//! Writing holes in the Excellon format.

use std::collections::BTreeMap;
use std::fmt::Write;

use nova_core::Point;

use super::{Drilling, Fabrication, decimal};
use crate::Owner;

/// Lengths are rounded to this, which is more than any machine can do.
const STEP: i64 = 100;

/// What the name of a file ends with.
pub(super) fn file_end(drilling: &Drilling, layers: usize) -> String {
    let what = match drilling.is_plated {
        true => "plated",
        false => "unplated",
    };
    match (drilling.from, drilling.to) {
        (0, to) if to + 1 == layers => format!("{what}.drl"),
        (from, to) => format!("{what}-{}-{}.drl", from + 1, to + 1),
    }
}

pub(super) fn drill(fab: &Fabrication, drilling: &Drilling) -> String {
    let (from, to) = (drilling.from + 1, drilling.to + 1);
    let ways = match (drilling.is_plated, from == 1, to == fab.layers) {
        (false, ..) => "NPTH",
        (true, true, true) => "PTH",
        (true, false, false) => "Buried",
        _ => "Blind",
    };
    let plated = match drilling.is_plated {
        true => "Plated",
        false => "NonPlated",
    };
    // The places by the width of the hole and by what it is for.
    let mut tools: BTreeMap<(i64, bool), Vec<&[Point]>> = BTreeMap::new();
    for bore in &drilling.bores {
        let is_via = matches!(bore.owner, Owner::Via(_));
        let tool = (2 * bore.blob.radius, !is_via);
        tools.entry(tool).or_default().push(&bore.blob.core);
    }

    let version = env!("CARGO_PKG_VERSION");
    let mut text = format!(
        "M48\n\
         ; #@! TF.GenerationSoftware,Nova,Nova Layout,{version}\n\
         ; #@! TF.SameCoordinates,Original\n\
         ; #@! TF.FileFunction,{plated},{from},{to},{ways}\n\
         FMAT,2\nMETRIC\n"
    );
    for (number, ((width, is_part), _)) in tools.iter().enumerate() {
        let what = if *is_part {
            "ComponentDrill"
        } else {
            "ViaDrill"
        };
        let (number, width) = (number + 1, decimal(rounded(*width), 3));
        _ = writeln!(text, "; #@! TA.AperFunction,{plated},{ways},{what}");
        _ = writeln!(text, "T{number}C{width}");
    }
    text += "%\nG90\nG05\n";
    for (number, places) in tools.values_mut().enumerate() {
        _ = writeln!(text, "T{}", number + 1);
        places.sort_unstable_by_key(|core| (core.first().map(|at| (at.x, at.y)), core.len()));
        for core in places {
            match core {
                [at] => _ = writeln!(text, "{}", place(*at)),
                [from, to, ..] => {
                    let (from, to) = (place(*from), place(*to));
                    _ = writeln!(text, "G00{from}\nM15\nG01{to}\nM16\nG05");
                }
                [] => {}
            }
        }
    }
    text += "T0\nM30\n";
    text
}

fn rounded(length: i64) -> i64 {
    (length.saturating_add(length.signum() * STEP / 2)) / STEP * STEP
}

/// `X1.5Y-2.0`. The format has `y` grow upward.
fn place(point: Point) -> String {
    let (x, y) = (rounded(point.x), rounded(point.y.saturating_neg()));
    format!("X{}Y{}", decimal(x, 1), decimal(y, 1))
}
