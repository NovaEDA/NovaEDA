//! Numbers with a unit, such as `4k7`, `100nF` or `3V3`.
//!
//! They are read as they are written beside parts. So `M` stands for a million
//! and `m` for a thousandth, unlike in SPICE, where both are a thousandth.

/// What a number is a number of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Nothing special.
    None,
    /// Voltage.
    Volt,
    /// Current.
    Ampere,
    /// Resistance.
    Ohm,
    /// Capacitance.
    Farad,
    /// Inductance.
    Henry,
    /// Frequency.
    Hertz,
    /// Time.
    Second,
    /// Phase.
    Degree,
    /// How much larger a signal is.
    Decibel,
}

impl Unit {
    /// Its sign, such as `V`. Empty for [`Unit::None`].
    pub fn sign(self) -> &'static str {
        match self {
            Unit::None => "",
            Unit::Volt => "V",
            Unit::Ampere => "A",
            Unit::Ohm => "Ω",
            Unit::Farad => "F",
            Unit::Henry => "H",
            Unit::Hertz => "Hz",
            Unit::Second => "s",
            Unit::Degree => "°",
            Unit::Decibel => "dB",
        }
    }

    /// What is taken for the unit in a text, in small letters.
    fn words(self) -> &'static [&'static str] {
        match self {
            Unit::None => &[],
            Unit::Volt => &["v"],
            Unit::Ampere => &["a"],
            // The Greek letter, and the sign that looks the same.
            Unit::Ohm => &["ω", "\u{2126}", "ohm", "ohms", "r"],
            Unit::Farad => &["f"],
            Unit::Henry => &["h"],
            Unit::Hertz => &["hz"],
            Unit::Second => &["s"],
            Unit::Degree => &["°", "deg"],
            Unit::Decibel => &["db"],
        }
    }
}

/// The letters that make a number larger or smaller, with the power of ten.
const PREFIXES: [(&str, i32); 15] = [
    ("f", -15),
    ("p", -12),
    ("P", -12),
    ("n", -9),
    ("N", -9),
    ("u", -6),
    ("U", -6),
    ("\u{b5}", -6),
    ("\u{3bc}", -6),
    ("m", -3),
    ("k", 3),
    ("K", 3),
    ("M", 6),
    ("G", 9),
    ("T", 12),
];

/// Reads a number that is all there is in the text.
///
/// # Examples
///
/// ```
/// use nova_sim::{Unit, read_value};
///
/// assert_eq!(read_value("4k7", Unit::Ohm), Some(4700.0));
/// assert_eq!(read_value("0.1 \u{b5}F", Unit::Farad), Some(1e-7));
/// assert_eq!(read_value("3V3", Unit::Volt), Some(3.3));
/// assert_eq!(read_value("1M", Unit::Hertz), Some(1e6));
/// assert_eq!(read_value("5V", Unit::Ohm), None);
/// ```
pub fn read_value(text: &str, unit: Unit) -> Option<f64> {
    let (value, rest) = split(text, unit)?;
    rest.trim().is_empty().then_some(value)
}

/// Reads the number that the value of a part starts with. More may follow
/// after a space or a sign, such as the voltage it stands.
///
/// # Examples
///
/// ```
/// use nova_sim::{Unit, read_part_value};
///
/// assert_eq!(read_part_value("100nF/50V X7R", Unit::Farad), Some(1e-7));
/// assert_eq!(read_part_value("4,7k", Unit::Ohm), None);
/// ```
pub fn read_part_value(text: &str, unit: Unit) -> Option<f64> {
    let (value, rest) = split(text, unit)?;
    let mut rest = rest.chars();
    let is_apart = match rest.next() {
        None => true,
        Some(',') => !rest.next().is_some_and(|next| next.is_ascii_digit()),
        Some(sign) => sign.is_whitespace() || "/;(\u{b1}".contains(sign),
    };
    is_apart.then_some(value)
}

/// The number at the start of a text with its unit, and what follows it.
fn split(text: &str, unit: Unit) -> Option<(f64, &str)> {
    let text = text.trim();
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let sign = usize::from(text.starts_with(['+', '-']));
    let whole = digits(&text[sign..]);
    let mut end = sign + whole;
    let mut is_whole = true;
    if text[end..].starts_with('.') {
        let part = digits(&text[end + 1..]);
        if whole + part == 0 {
            return None;
        }
        end += 1 + part;
        is_whole = false;
    } else if whole == 0 {
        return None;
    }
    let mut mantissa = text[..end].to_string();
    let mut power = 0;
    if let Some(after) = text[end..].strip_prefix(['e', 'E']) {
        let sign = usize::from(after.starts_with(['+', '-']));
        let count = digits(&after[sign..]);
        if count > 0 {
            power = after[..sign + count].parse::<i32>().ok()?;
            end += 1 + sign + count;
            is_whole = false;
        }
    }

    // A letter that says how large the number is. In `4k7`, `4R7` and `3V3` it
    // stands where the point would be.
    let after = text[end..].trim_start();
    let is_mega = (after.get(..3)).is_some_and(|word| word.eq_ignore_ascii_case("meg"));
    let is_unit = match unit {
        Unit::Ohm => after.starts_with(['R', 'r']),
        Unit::Volt => after.starts_with(['V', 'v']),
        _ => false,
    };
    let prefix = (PREFIXES.iter()).find(|(prefix, _)| after.starts_with(prefix));
    let (length, more) = match prefix {
        _ if is_mega => (3, 6),
        _ if is_unit => (1, 0),
        Some((prefix, more)) => (prefix.len(), *more),
        None => (0, 0),
    };
    let mut rest = &after[length..];
    let part = digits(rest);
    if part > 0 {
        if !is_whole || length == 0 {
            return None;
        }
        mantissa = format!("{mantissa}.{}", &rest[..part]);
        rest = &rest[part..];
    }
    if !is_unit {
        rest = without_unit(rest, unit);
    }
    let power = power.saturating_add(more);
    let value: f64 = format!("{mantissa}e{power}").parse().ok()?;
    value.is_finite().then_some((value, rest))
}

/// What follows the unit, if it is there.
fn without_unit(text: &str, unit: Unit) -> &str {
    let after = text.trim_start();
    let end = after.find(|letter: char| !letter.is_alphabetic() && letter != '°');
    let (word, rest) = after.split_at(end.unwrap_or(after.len()));
    match unit.words().contains(&word.to_lowercase().as_str()) {
        true => rest,
        false => text,
    }
}

/// Writes a number with four digits and a fitting prefix, such as `4.7 kΩ`.
///
/// # Examples
///
/// ```
/// use nova_sim::{Unit, write_value};
///
/// assert_eq!(write_value(4700.0, Unit::Ohm), "4.7 kΩ");
/// assert_eq!(write_value(-0.0316228, Unit::Volt), "-31.62 mV");
/// assert_eq!(write_value(-3.0103, Unit::Decibel), "-3.01 dB");
/// assert_eq!(write_value(0.0, Unit::Second), "0 s");
/// ```
pub fn write_value(value: f64, unit: Unit) -> String {
    const SIGNS: [&str; 10] = ["f", "p", "n", "µ", "m", "", "k", "M", "G", "T"];
    let sign = unit.sign();
    if !value.is_finite() {
        return format!("{value} {sign}").trim_end().to_string();
    }
    if matches!(unit, Unit::Degree | Unit::Decibel) {
        return format!("{} {sign}", trimmed(format!("{value:.2}")));
    }
    let mut thousands = (value.abs().log10() / 3.0).floor();
    // What rounds to a thousand is one of the next.
    if value.abs() / 1000_f64.powf(thousands) >= 999.95 {
        thousands += 1.0;
    }
    // Below the smallest prefix there is only noise.
    if value == 0.0 || thousands < -5.0 {
        return format!("0 {sign}").trim_end().to_string();
    }
    let index = (thousands as i32 + 5).min(SIGNS.len() as i32 - 1) as usize;
    let scaled = value / 1000_f64.powi(index as i32 - 5);
    let digits = match scaled.abs() {
        size if size >= 99.995 => 1,
        size if size >= 9.9995 => 2,
        _ => 3,
    };
    let number = trimmed(format!("{scaled:.digits$}"));
    let text = format!("{number} {}{sign}", SIGNS[index]);
    text.trim_end().to_string()
}

/// Without zeros after the point that say nothing.
fn trimmed(number: String) -> String {
    let short = match number.contains('.') {
        true => number.trim_end_matches('0').trim_end_matches('.'),
        false => &number,
    };
    match short {
        "-0" => "0".to_string(),
        short => short.to_string(),
    }
}
