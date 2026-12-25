//! How wide text is, so that it can be placed and hit without a screen.

/// Widths of Helvetica from space to `~`, in thousandths of the text size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278,
    278, // ' ' to '/'
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584,
    556, // '0' to '?'
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722,
    778, // '@' to 'O'
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469,
    556, // 'P' to '_'
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556,
    556, // '`' to 'o'
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, // 'p' to '~'
];

/// The width of a line of text of the given size, in the same unit. It is
/// that of Helvetica; other fonts come close.
///
/// # Examples
///
/// ```
/// use nova_core::text_width;
///
/// assert_eq!(text_width("11", 1000), 1112);
/// ```
pub fn text_width(text: &str, size: i64) -> i64 {
    let thousandths: i64 = (text.chars())
        .map(|character| {
            let index = u32::from(character).wrapping_sub(u32::from(' '));
            match WIDTHS.get(index as usize) {
                Some(&width) => i64::from(width),
                // Characters of East Asian scripts are about square.
                None if u32::from(character) >= 0x1100 => 1000,
                None => 556,
            }
        })
        .sum();
    thousandths.saturating_mul(size) / 1000
}
