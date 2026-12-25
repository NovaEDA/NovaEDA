//! The numbers of pins and lands.

/// Whether a file can hold this as the number of a pin or a land: it is not
/// empty and has no space, bracket or quote, nor a colon at its start.
pub fn is_pin_number(text: &str) -> bool {
    let is_bad = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"');
    !text.is_empty() && !text.starts_with(':') && !text.contains(is_bad)
}

/// The number after the highest one, or `1`. Numbers such as `A1` do not
/// count.
///
/// # Examples
///
/// ```
/// use nova_core::next_pin_number;
///
/// assert_eq!(next_pin_number(["3", "1", "A7"]), "4");
/// ```
pub fn next_pin_number<'n>(numbers: impl IntoIterator<Item = &'n str>) -> String {
    let (mut highest, mut count) = (0, 0);
    for number in numbers {
        count += 1;
        highest = highest.max(number.parse().unwrap_or(0u32));
    }
    // Past the highest there is, letters keep it apart from the others.
    match highest.checked_add(1) {
        Some(next) => next.to_string(),
        None => format!("P{}", count + 1),
    }
}
