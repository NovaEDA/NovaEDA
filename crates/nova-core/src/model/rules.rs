//! What the copper and the holes of a board have to keep to.

use std::ops::RangeInclusive;

use super::{CustomRule, Levels};

/// The rules of a board. Everything is in nanometers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    /// What nets are drawn with that no class has.
    pub defaults: Sizes,
    /// Nets that are drawn otherwise. A class that names a net counts before
    /// one that only has a pattern for it, and otherwise the first one.
    pub classes: Vec<NetClass>,
    /// What counts instead for some of the copper and the holes. The first one
    /// that says something about a quantity counts.
    pub custom: Vec<CustomRule>,
    /// What nothing may go below, whatever a class says.
    pub limits: Limits,
    /// How the board is made.
    pub making: Making,
    /// How bad it is to be against some of what the board is checked for.
    pub levels: Levels,
}

/// How the copper of a net is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sizes {
    /// How far it stays from the copper of other nets.
    pub clearance: i64,
    /// The width of its tracks.
    pub width: i64,
    /// The diameter of its vias.
    pub via: i64,
    /// The diameter of the holes in its vias.
    pub drill: i64,
    /// The width of its tracks where two nets carry a signal together, if that
    /// is another one.
    pub pair_width: Option<i64>,
    /// How far the tracks of two such nets are apart, if it is not as far as
    /// from others.
    pub pair_gap: Option<i64>,
}

impl Default for Sizes {
    fn default() -> Self {
        Sizes {
            clearance: 200_000,
            width: 250_000,
            via: 600_000,
            drill: 300_000,
            pair_width: None,
            pair_gap: None,
        }
    }
}

impl Sizes {
    /// The width of the tracks of two nets that carry a signal together.
    pub fn width_in_pair(&self) -> i64 {
        self.pair_width.unwrap_or(self.width)
    }

    /// How far such tracks are apart.
    pub fn gap_in_pair(&self) -> i64 {
        self.pair_gap.unwrap_or(self.clearance)
    }
}

/// Nets that are drawn alike.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetClass {
    /// What it is called.
    pub name: String,
    /// The names of its nets. A `*` in one stands for any letters and a `?`
    /// for a single one.
    pub nets: Vec<String>,
    /// How they are drawn.
    pub sizes: Sizes,
}

/// What a board can be made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Between copper that is not connected.
    pub clearance: i64,
    /// The width of a track.
    pub width: i64,
    /// The diameter of a via.
    pub via: i64,
    /// The diameter of a hole.
    pub drill: i64,
    /// The copper around a hole.
    pub ring: i64,
    /// From one hole to the next.
    pub hole_gap: i64,
    /// From a hole to copper that does not belong to it.
    pub hole_clearance: i64,
    /// From copper to the edge of the board.
    pub edge_clearance: i64,
    /// How much further than a land the opening in the solder mask goes.
    pub mask: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            clearance: 150_000,
            width: 150_000,
            via: 450_000,
            drill: 200_000,
            ring: 100_000,
            hole_gap: 250_000,
            hole_clearance: 200_000,
            edge_clearance: 300_000,
            mask: 50_000,
        }
    }
}

/// How a board is made, apart from what is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Making {
    /// From the front to the back, more than zero.
    pub thickness: i64,
    /// How much further inside than the edge of a land the solder paste ends.
    pub paste: i64,
    /// Whether vias are left out of the solder mask, which else covers them.
    pub open_vias: bool,
    /// Where tracks get wider.
    pub teardrops: Teardrops,
}

/// Copper that makes tracks wider where they come out of a land or a via, so
/// that they hold better. It is made where there is room for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Teardrops {
    /// Whether lands have it.
    pub pads: bool,
    /// Whether vias have it.
    pub vias: bool,
    /// How far it goes out, in percent of how wide the land or the via is
    /// where it is narrow.
    pub length: u32,
    /// How wide it is there, in percent of the same.
    pub width: u32,
}

impl Teardrops {
    /// The lengths there can be.
    pub const LENGTHS: RangeInclusive<u32> = 1..=400;

    /// The widths there can be.
    pub const WIDTHS: RangeInclusive<u32> = 1..=100;
}

impl Default for Teardrops {
    fn default() -> Self {
        Teardrops {
            pads: false,
            vias: false,
            length: 50,
            width: 90,
        }
    }
}

impl Default for Making {
    fn default() -> Self {
        Making {
            thickness: 1_600_000,
            paste: 0,
            open_vias: false,
            teardrops: Teardrops::default(),
        }
    }
}

impl Rules {
    /// The class that has a net of this name, if one has.
    pub fn class_of(&self, net: &str) -> Option<&NetClass> {
        let with = |has: fn(&str, &str) -> bool| {
            let mut classes = self.classes.iter();
            classes.find(|class| class.nets.iter().any(|name| has(name, net)))
        };
        with(|name, net| name == net).or_else(|| with(is_name_like))
    }

    /// Puts a net into the class of this name, and takes it out of the others.
    /// A class that is not there yet is made, with the usual sizes. With `None`
    /// no class names the net any more, but one can still have a pattern for
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Rules;
    ///
    /// let mut rules = Rules::default();
    /// rules.set_class("VCC", Some("power"));
    /// assert_eq!(rules.class_of("VCC").unwrap().name, "power");
    /// rules.set_class("VCC", None);
    /// assert_eq!(rules.class_of("VCC"), None);
    /// ```
    pub fn set_class(&mut self, net: &str, class: Option<&str>) {
        for class in &mut self.classes {
            class.nets.retain(|name| name != net);
        }
        let Some(name) = class else {
            return;
        };
        let nets = vec![net.to_string()];
        match self.classes.iter_mut().find(|class| class.name == name) {
            Some(class) => class.nets.extend(nets),
            None => self.classes.push(NetClass {
                name: name.to_string(),
                nets,
                sizes: self.defaults,
            }),
        }
    }

    /// How the copper of a net is drawn.
    pub fn sizes_of(&self, net: Option<&str>) -> Sizes {
        (net.and_then(|net| self.class_of(net))).map_or(self.defaults, |class| class.sizes)
    }
}

/// Whether a name is like the pattern, in which `*` stands for any letters and
/// `?` for one.
///
/// # Examples
///
/// ```
/// assert!(nova_core::is_name_like("GND*", "GNDA"));
/// assert!(!nova_core::is_name_like("GND?", "GND"));
/// ```
pub fn is_name_like(pattern: &str, name: &str) -> bool {
    let (mut pattern, mut name) = (pattern.chars(), name.chars());
    // Where to go on if what follows the last `*` is not like the name.
    let mut last_star = None;
    loop {
        let rest = name.clone();
        match (pattern.next(), name.next()) {
            (Some('*'), _) => {
                last_star = Some((pattern.clone(), rest.clone()));
                name = rest;
            }
            (None, None) => return true,
            (Some('?'), Some(_)) => {}
            (Some(wanted), Some(found)) if wanted == found => {}
            _ => {
                // The star takes one letter more.
                let Some((after, from)) = &mut last_star else {
                    return false;
                };
                if from.next().is_none() {
                    return false;
                }
                (pattern, name) = (after.clone(), from.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_stands_for_many_names() {
        for (pattern, name, expected) in [
            ("GND", "GND", true),
            ("GND", "GNDA", false),
            ("GND*", "GNDA", true),
            ("GND*", "GND", true),
            ("*", "", true),
            ("", "", true),
            ("", "A", false),
            ("?", "", false),
            ("D?", "D1", true),
            ("D?", "D10", false),
            ("*_P", "USB_P_P", true),
            ("*_P", "USB_N", false),
            ("*a*b", "xaxbxab", true),
            ("*a*b", "xaxbxa", false),
            ("**x", "x", true),
        ] {
            assert_eq!(is_name_like(pattern, name), expected, "{pattern} {name}");
        }
        // Many stars do not make it slow.
        let stars = "*a".repeat(200) + "b";
        assert!(!is_name_like(&stars, &"a".repeat(2_000)));
    }

    #[test]
    fn a_class_that_names_a_net_counts_and_then_the_first_one() {
        let class = |name: &str, net: &str, width| NetClass {
            name: name.into(),
            nets: vec![net.into()],
            sizes: Sizes {
                width,
                ..Sizes::default()
            },
        };
        let rules = Rules {
            classes: vec![
                class("power", "V*", 5),
                class("rest", "VBAT", 7),
                class("more", "VB*", 9),
            ],
            ..Rules::default()
        };
        assert_eq!(rules.sizes_of(Some("VBAT")).width, 7);
        assert_eq!(rules.sizes_of(Some("VBUS")).width, 5);
        assert_eq!(rules.sizes_of(Some("GND")), Sizes::default());
        assert_eq!(rules.sizes_of(None), Sizes::default());
        assert_eq!(rules.class_of("VCC").unwrap().name, "power");
    }

    #[test]
    fn a_net_is_named_by_one_class_at_most() {
        let mut rules = Rules::default();
        rules.defaults.width = 7;
        let names = |rules: &Rules| -> Vec<(String, Vec<String>)> {
            let classes = rules.classes.iter();
            classes
                .map(|class| (class.name.clone(), class.nets.clone()))
                .collect()
        };
        rules.set_class("CLK", Some("fast"));
        rules.set_class("D*", Some("fast"));
        rules.set_class("CLK", Some("slow"));
        rules.set_class("CLK", Some("slow"));
        let expected = [("fast", "D*"), ("slow", "CLK")];
        let expected = expected.map(|(name, net)| (name.to_string(), vec![net.to_string()]));
        assert_eq!(names(&rules), expected);
        assert_eq!(rules.sizes_of(Some("CLK")).width, 7);
        // A class stays without nets, as its sizes were set by hand.
        rules.set_class("CLK", None);
        assert_eq!(rules.classes.len(), 2);
        rules.set_class("D1", None);
        assert_eq!(rules.class_of("D1").unwrap().name, "fast");
    }
}
