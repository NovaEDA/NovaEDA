//! Nets that carry one signal together.

use std::collections::BTreeMap;

/// The signal that a net carries one half of, and whether it is the positive
/// one. The names of such nets end with `+` and `-`, with `_P` and `_N`, or
/// with `DP` and `DM` or `DN`. A number can follow the letters.
///
/// # Examples
///
/// ```
/// use nova_core::pair_of;
///
/// assert_eq!(pair_of("USB_D+"), Some(("USB_D".to_string(), true)));
/// assert_eq!(pair_of("USB_DM"), Some(("USB_D".to_string(), false)));
/// assert_eq!(pair_of("TX_N3"), Some(("TX_3".to_string(), false)));
/// assert_eq!(pair_of("GND"), None);
/// ```
pub fn pair_of(net: &str) -> Option<(String, bool)> {
    let is_said = |name: &str| !name.is_empty() && !name.ends_with('/');
    for (end, is_positive) in [('+', true), ('-', false)] {
        if let Some(name) = net.strip_suffix(end) {
            return is_said(name).then(|| (name.to_string(), is_positive));
        }
    }
    let letters = net.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let number = &net[letters.len()..];
    let (name, is_positive) = match letters.chars().next_back()? {
        'P' | 'p' => (&letters[..letters.len() - 1], true),
        'N' | 'n' | 'M' | 'm' => (&letters[..letters.len() - 1], false),
        _ => return None,
    };
    let is_minus = letters.ends_with(['M', 'm']);
    let name = match name.strip_suffix('_') {
        Some(name) if !is_minus => name,
        None if name.ends_with(['D', 'd']) => name,
        _ => return None,
    };
    let name = match number {
        "" => name.to_string(),
        _ => format!("{name}_{number}"),
    };
    is_said(&name).then_some((name, is_positive))
}

/// The nets that carry a signal together, by the name of the signal. The
/// positive one comes first.
///
/// # Examples
///
/// ```
/// let pairs = nova_core::pairs(["GND", "TX_N", "TX_P", "RX_P"]);
/// assert_eq!(pairs["TX"], ["TX_P", "TX_N"]);
/// assert_eq!(pairs.len(), 1);
/// ```
pub fn pairs<'n>(nets: impl IntoIterator<Item = &'n str>) -> BTreeMap<String, [&'n str; 2]> {
    let mut halves: BTreeMap<String, [Option<&str>; 2]> = BTreeMap::new();
    for net in nets {
        if let Some((name, is_positive)) = pair_of(net) {
            let half = &mut halves.entry(name).or_default()[usize::from(!is_positive)];
            half.get_or_insert(net);
        }
    }
    let both = halves
        .into_iter()
        .filter_map(|(name, halves)| match halves {
            [Some(positive), Some(negative)] => Some((name, [positive, negative])),
            _ => None,
        });
    both.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_pairs_are_found() {
        for (net, expected) in [
            ("D+", Some(("D", true))),
            ("usb/D-", Some(("usb/D", false))),
            ("CLK_P", Some(("CLK", true))),
            ("clk_n", Some(("clk", false))),
            ("USB_DP", Some(("USB_D", true))),
            ("USB_DN", Some(("USB_D", false))),
            ("USB_DP2", Some(("USB_D_2", true))),
            ("TX1_P0", Some(("TX1_0", true))),
            ("TX_P10", Some(("TX_10", true))),
            ("STEP", None),
            ("VIN", None),
            ("COM", None),
            ("ADC_M", None),
            ("+", None),
            ("a/+", None),
            ("_P", None),
            ("P", None),
            ("12", None),
            ("", None),
        ] {
            let found = pair_of(net);
            let found = found
                .as_ref()
                .map(|(name, is_positive)| (&**name, *is_positive));
            assert_eq!(found, expected, "{net}");
        }
    }

    #[test]
    fn a_pair_needs_both_nets() {
        let nets = ["V+", "D_P", "D_N", "D-", "X_N", "X_N"];
        let pairs = pairs(nets);
        assert_eq!(
            pairs.into_iter().collect::<Vec<_>>(),
            [("D".to_string(), ["D_P", "D_N"])]
        );
    }
}
