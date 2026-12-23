//! Strings as they are written in Nova S-expression files.
//!
//! A string in a `.nva_sch`, `.nva_pcb`, `.nva_sym` or `.nva_fp` file is
//! wrapped in `"` and stays on one line. Five characters are written with a
//! backslash:
//!
//! | Character | Written as |
//! |---|---|
//! | `"` | `\"` |
//! | `\` | `\\` |
//! | new line | `\n` |
//! | tab | `\t` |
//! | carriage return | `\r` |
//!
//! Every other character, including Korean text and symbols such as `Ω`, is
//! written as it is.
//!
//! This is not used for TOML (`.nva_prj`) or JSON (`.nva_mod`) files, whose
//! libraries handle strings themselves.

/// Wraps `text` in quotes and escapes it, ready to be written to a file.
///
/// The result never contains a line break, so one object stays on one line.
/// [`unquote`] returns the original text.
///
/// # Examples
///
/// ```
/// use nova_parser::utils::text::quote;
///
/// assert_eq!(quote("R1"), r#""R1""#);
/// assert_eq!(quote("5\" display"), r#""5\" display""#);
/// assert_eq!(quote("two\nlines"), r#""two\nlines""#);
/// ```
pub fn quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quote_into(text, &mut quoted);
    quoted
}

/// Like [`quote`], but appends to `out` without a string of its own.
pub(crate) fn quote_into(text: &str, out: &mut String) {
    out.push('"');
    // Runs of ordinary characters are copied in one piece.
    let mut copied = 0;
    for (at, character) in text.char_indices() {
        let escape = match character {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\t' => "\\t",
            '\r' => "\\r",
            _ => continue,
        };
        out.push_str(&text[copied..at]);
        out.push_str(escape);
        copied = at + 1; // Every escaped character is one byte long.
    }
    out.push_str(&text[copied..]);
    out.push('"');
}

/// Reads a quoted string, including its two quotes, and returns the text.
///
/// This is the inverse of [`quote`]. It returns `None` if
///
/// - `quoted` does not start and end with `"`,
/// - there is a `"` inside without a backslash before it,
/// - a backslash is followed by anything other than `"`, `\`, `n`, `t` or
///   `r`, or
/// - the last quote is itself escaped, as in `"abc\"`.
///
/// Unknown escapes are rejected, not kept, so that a typing mistake such as
/// `"C:\docs"` is reported instead of silently changing the text.
///
/// # Examples
///
/// ```
/// use nova_parser::utils::text::unquote;
///
/// assert_eq!(unquote(r#""5\" display""#).as_deref(), Some("5\" display"));
/// assert_eq!(unquote("R1"), None); // no quotes
/// assert_eq!(unquote(r#""C:\docs""#), None); // `\d` is not an escape
/// ```
pub fn unquote(quoted: &str) -> Option<String> {
    let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
    // Most strings have nothing to resolve.
    if !inner.contains(['"', '\\']) {
        return Some(inner.to_string());
    }
    let mut text = String::with_capacity(inner.len());
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => return None,
            '\\' => text.push(match characters.next()? {
                '"' => '"',
                '\\' => '\\',
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                _ => return None,
            }),
            other => text.push(other),
        }
    }
    Some(text)
}
