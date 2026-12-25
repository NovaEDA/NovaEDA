//! Writing text for ngspice that means only what it is to mean.
//!
//! ngspice can run commands and read files, and a text of a design could ask it
//! to. So no text of a design gets into a netlist: only numbers, names made
//! here, and [models](crate::Models) whose every line was looked at.

use std::collections::{HashMap, HashSet};

/// The file that is made of a circuit starts with this line, which ngspice
/// takes for a title whatever it is.
pub(crate) const TITLE: &str = "Nova";

/// A number as ngspice reads it.
pub(crate) fn number(value: f64) -> String {
    format!("{value:e}")
}

/// A text for the reader in a comment. ngspice also looks for commands in some
/// comments, but only right after the star.
pub(crate) fn comment(text: &str) -> String {
    let plain = text.chars().map(|letter| match letter {
        ' '..='~' => letter,
        _ => '?',
    });
    format!("* {}", plain.collect::<String>())
}

/// The names of the devices of a circuit. The first letter says what each is,
/// and no two are the same, not even in small letters.
#[derive(Debug, Default)]
pub(crate) struct Names {
    used: HashSet<String>,
    /// What each device is called in the design.
    meant: HashMap<String, String>,
}

impl Names {
    /// A name for a device of this kind that the design calls `meant`, close to
    /// that if possible.
    pub(crate) fn take(&mut self, kind: char, meant: &str) -> String {
        let is_plain = !meant.is_empty()
            && meant.len() <= 32
            && meant.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let mut name = match is_plain && meant.starts_with(kind) {
            true => meant.to_string(),
            false if is_plain => format!("{kind}{meant}"),
            false => format!("{kind}x"),
        };
        let start = name.clone();
        let mut count = 1;
        while !self.used.insert(name.to_ascii_lowercase()) {
            count += 1;
            name = format!("{start}_{count}");
        }
        self.meant
            .insert(name.to_ascii_lowercase(), meant.to_string());
        name
    }

    /// What the design calls a device, by the name that ngspice has for it.
    pub(crate) fn meant(&self, name: &str) -> Option<&str> {
        let meant = self.meant.get(&name.to_ascii_lowercase())?;
        Some(meant)
    }
}
