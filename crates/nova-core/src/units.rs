//! Lengths and angles as written in Nova files.
//!
//! Files hold readable text such as `0.825mm` and `90deg`, while the program
//! computes with integers: lengths in **nanometers** (`i64`) and angles in
//! **millidegrees** (`u32`). Floating point is never used, so a value read
//! from a file and written back is exactly the same.
//!
//! | Text | Integer |
//! |---|---|
//! | `25.4mm` | `25_400_000` nm |
//! | `-1.48mm` | `-1_480_000` nm |
//! | `90deg` | `90_000` mdeg |
//!
//! Files always use `mm`. [`parse_length`] also reads `mil` and `in`, for
//! values typed by the user.

/// A position in a design file, in nanometers.
///
/// `x` grows to the right and `y` grows downward.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Point {
    /// Distance to the right of the origin.
    pub x: i64,
    /// Distance below the origin.
    pub y: i64,
}

/// Decimal places of a millimeter value: one nanometer is `0.000001mm`.
const MM_DECIMALS: u32 = 6;

/// Decimal places of a degree value: one millidegree is `0.001deg`.
const DEG_DECIMALS: u32 = 3;

/// Nanometers in one millimeter, one mil (1/1000 inch) and one inch.
const NM_PER_MM: i128 = 1_000_000;
const NM_PER_MIL: i128 = 25_400;
const NM_PER_INCH: i128 = 25_400_000;

/// One full turn in millidegrees.
const FULL_TURN: i128 = 360_000;

/// Reads a length such as `"0.825mm"` and returns it in nanometers.
///
/// The text is an optional `-`, digits, optionally a `.` followed by one to
/// six digits, and the suffix `mm`. There are no spaces, no `+` and no
/// exponent.
///
/// Returns `None` if the text has another form, is finer than one nanometer,
/// or does not fit in an `i64`. A value is never rounded.
///
/// # Examples
///
/// ```
/// use nova_core::units::parse_mm;
///
/// assert_eq!(parse_mm("0.825mm"), Some(825_000));
/// assert_eq!(parse_mm("-1.48mm"), Some(-1_480_000));
/// assert_eq!(parse_mm("0.825"), None); // the unit is required
/// assert_eq!(parse_mm("0.0000001mm"), None); // finer than 1 nm
/// ```
pub fn parse_mm(text: &str) -> Option<i64> {
    let value = parse_fixed(text.strip_suffix("mm")?, MM_DECIMALS)?;
    i64::try_from(value).ok()
}

/// Writes a length in nanometers as millimeter text.
///
/// Trailing zeros and an unneeded decimal point are left out, so every value
/// has exactly one spelling. [`parse_mm`] reads the result back unchanged.
///
/// # Examples
///
/// ```
/// use nova_core::units::format_mm;
///
/// assert_eq!(format_mm(25_400_000), "25.4mm");
/// assert_eq!(format_mm(-500_000), "-0.5mm");
/// assert_eq!(format_mm(0), "0mm");
/// ```
pub fn format_mm(nanometers: i64) -> String {
    format_fixed(nanometers < 0, nanometers.unsigned_abs(), MM_DECIMALS, "mm")
}

/// Reads a length typed by the user in `mm`, `mil` or `in`, and returns it
/// in nanometers.
///
/// The number has the same form as for [`parse_mm`], with at most six
/// decimal places, and the unit follows it without a space.
///
/// Returns `None` if the unit is missing or unknown, if the length is not a
/// whole number of nanometers (nothing is rounded), or if it does not fit in
/// an `i64`.
///
/// Use this for input fields only. When reading a Nova file, use
/// [`parse_mm`], which accepts `mm` alone.
///
/// # Examples
///
/// ```
/// use nova_core::units::parse_length;
///
/// // The same length in all three units.
/// assert_eq!(parse_length("2.54mm"), Some(2_540_000));
/// assert_eq!(parse_length("100mil"), Some(2_540_000));
/// assert_eq!(parse_length("0.1in"), Some(2_540_000));
/// ```
pub fn parse_length(text: &str) -> Option<i64> {
    let units = [("mil", NM_PER_MIL), ("mm", NM_PER_MM), ("in", NM_PER_INCH)];
    let (number, per_unit) = units
        .into_iter()
        .find_map(|(suffix, per_unit)| Some((text.strip_suffix(suffix)?, per_unit)))?;

    // The number is read scaled by 10^6, so that fractions stay integers,
    // and the scale is divided out after converting to nanometers.
    let scale = 10_i128.pow(MM_DECIMALS);
    let scaled = parse_fixed(number, MM_DECIMALS)?.checked_mul(per_unit)?;
    if scaled % scale != 0 {
        return None;
    }
    i64::try_from(scaled / scale).ok()
}

/// Reads an angle such as `"90deg"` and returns it in millidegrees.
///
/// The angle must be at least `0deg` and less than `360deg`, with at most
/// three decimal places. Returns `None` otherwise. Angles are not wrapped
/// around: `"450deg"` in a file is treated as a mistake.
///
/// # Examples
///
/// ```
/// use nova_core::units::parse_deg;
///
/// assert_eq!(parse_deg("90deg"), Some(90_000));
/// assert_eq!(parse_deg("360deg"), None);
/// assert_eq!(parse_deg("-90deg"), None);
/// ```
pub fn parse_deg(text: &str) -> Option<u32> {
    let value = parse_fixed(text.strip_suffix("deg")?, DEG_DECIMALS)?;
    if !(0..FULL_TURN).contains(&value) {
        return None;
    }
    u32::try_from(value).ok()
}

/// Writes an angle in millidegrees as degree text.
///
/// The value is written as given. Keep it below `360_000`, or [`parse_deg`]
/// will not read it back.
///
/// # Examples
///
/// ```
/// use nova_core::units::format_deg;
///
/// assert_eq!(format_deg(90_000), "90deg");
/// assert_eq!(format_deg(22_500), "22.5deg");
/// ```
pub fn format_deg(millidegrees: u32) -> String {
    format_fixed(false, u64::from(millidegrees), DEG_DECIMALS, "deg")
}

/// Reads a decimal number as an integer scaled by `10^decimals`.
fn parse_fixed(number: &str, decimals: u32) -> Option<i128> {
    let (sign, digits) = match number.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, number),
    };
    let (whole, fraction) = match digits.split_once('.') {
        // A point must be followed by at least one digit.
        Some((_, "")) => return None,
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    // `str::parse` would accept a sign, so the digits are checked first.
    let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !all_digits(whole) || !all_digits(fraction) {
        return None;
    }

    let places = u32::try_from(fraction.len()).ok()?;
    let missing = decimals.checked_sub(places)?;
    let whole: i128 = whole.parse().ok()?;
    let fraction: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().ok()?
    };
    let scaled = whole
        .checked_mul(10_i128.pow(decimals))?
        .checked_add(fraction * 10_i128.pow(missing))?;
    Some(sign * scaled)
}

/// The inverse of [`parse_fixed`], in the shortest form, followed by `unit`.
///
/// Files hold many coordinates, so the digits are written by hand, which takes
/// a fraction of the time of `write!`, into a single allocation.
fn format_fixed(negative: bool, magnitude: u64, decimals: u32, unit: &str) -> String {
    // Enough for the longest value, `-9223372036854.775808`. The digits are
    // made from the last one, so it is filled from the end.
    let mut number = [0_u8; 24];
    let mut start = number.len();
    let mut put = |character| {
        start -= 1;
        number[start] = character;
    };
    let digit = |value: u64| b'0' + (value % 10) as u8;

    let scale = 10_u64.pow(decimals);
    let (mut whole, mut fraction) = (magnitude / scale, magnitude % scale);
    if fraction != 0 {
        let mut places = decimals;
        while fraction.is_multiple_of(10) {
            fraction /= 10;
            places -= 1;
        }
        for _ in 0..places {
            put(digit(fraction));
            fraction /= 10;
        }
        put(b'.');
    }
    loop {
        put(digit(whole));
        whole /= 10;
        if whole == 0 {
            break;
        }
    }
    if negative {
        put(b'-');
    }

    let number = &number[start..];
    let mut text = String::with_capacity(number.len() + unit.len());
    text.extend(number.iter().copied().map(char::from));
    text.push_str(unit);
    text
}
