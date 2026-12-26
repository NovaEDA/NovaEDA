//! Telling what a check found, and what the design says about it.

use std::collections::BTreeMap;

use nova_core::{Exception, Found, Id, Level, Review};
use serde_json::{Value, json};

use crate::{Outcome, count, table};

/// What of a review is told.
#[derive(Clone, Copy)]
pub(crate) struct Told {
    /// Leaves out what is only a warning.
    pub(crate) only_errors: bool,
    /// Also lists what is fine as it is.
    pub(crate) verbose: bool,
}

/// Lists what a check found.
///
/// `cells` are the columns of a line after how bad it is, and `json` the same
/// for other programs, where the list is called `name`. Only what is not fine
/// as it is counts as a problem.
pub(crate) fn outcome<T: Found>(
    mut review: Review<T>,
    exceptions: &BTreeMap<Id, Exception>,
    told: Told,
    name: &str,
    cells: impl Fn(&T) -> Vec<String>,
    json: impl Fn(&T) -> Value,
) -> Outcome {
    if told.only_errors {
        review.open.retain(|(level, _)| *level == Level::Error);
    }
    let note = |id: &Id| &*exceptions[id].note;
    let row = |word: &str, found: &T| {
        let word = [word.to_string()].into_iter();
        word.chain(cells(found)).collect::<Vec<_>>()
    };
    let open = review.open.iter();
    let mut rows: Vec<_> = open
        .map(|(level, found)| row(level_name(*level), found))
        .collect();
    if told.verbose {
        rows.extend(review.accepted.iter().map(|(id, found)| {
            let mut row = row("accepted", found);
            if let Some(message) = row.last_mut()
                && !note(id).is_empty()
            {
                *message += &format!(" ({})", note(id));
            }
            row
        }));
    }
    let mut lines = table(&rows);
    if told.verbose {
        let unused = review.unused.iter();
        lines.extend(unused.map(|(id, text)| format!("exception {id} is not needed: {text}")));
    }

    let accepted = review.accepted.iter().map(|(id, found)| {
        let mut value = json(found);
        value["exception"] = json!(id.to_string());
        value["note"] = json!(note(id));
        value
    });
    let accepted: Vec<Value> = accepted.collect();
    let unused = review.unused.iter();
    let unused = unused.map(|(id, text)| json!({ "exception": id.to_string(), "message": text }));
    let unused: Vec<Value> = unused.collect();
    let open = review.open.iter();
    let open = open.map(|(level, found)| with_level(json(found), *level));
    Outcome {
        lines,
        summary: summary(&review),
        json: json!({
            name: open.collect::<Vec<_>>(),
            "accepted": accepted,
            "unused_exceptions": unused,
        }),
        found: !review.open.is_empty(),
    }
}

/// How much was found, such as `1 error, 2 warnings, 1 accepted`.
pub(crate) fn summary<T: Found>(review: &Review<T>) -> String {
    let errors = review.errors().count();
    let warnings = review.open.len() - errors;
    let accepted = review.accepted.len();
    let unused = review.unused.len();
    let mut counts = Vec::new();
    if review.open.is_empty() {
        counts.push("no problems".to_string());
    }
    let more = [
        (errors, count(errors, "error")),
        (warnings, count(warnings, "warning")),
        (accepted, format!("{accepted} accepted")),
        (unused, count(unused, "exception") + " not needed"),
    ];
    let more = more.into_iter().filter(|(number, _)| *number > 0);
    counts.extend(more.map(|(_, text)| text));
    counts.join(", ")
}

/// Adds how bad a finding is.
pub(crate) fn with_level(mut finding: Value, level: Level) -> Value {
    finding["level"] = json!(level_name(level));
    finding
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Error => "error",
        Level::Warning => "warning",
    }
}
