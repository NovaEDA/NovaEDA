//! Reading the XML files of other programs.

use roxmltree::{Document, ParsingOptions};

/// How many bytes a file can grow by when its short names for longer texts are
/// written out. A small file could fill the memory that way without a limit.
const MOST_GROWTH: usize = 100_000_000;

/// The most things that a file can have.
const MOST_NODES: u32 = 20_000_000;

/// Reads a file that may name a DTD, which itself is not read.
pub(super) fn parse(text: &str) -> Result<Document<'_>, String> {
    if growth(text) > MOST_GROWTH {
        return Err("it uses its short names for longer texts too often".into());
    }
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: MOST_NODES,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|error| error.to_string())
}

/// The most bytes that a file can grow by.
fn growth(text: &str) -> usize {
    /// How many names the reader follows inside of another one.
    const MOST_INSIDE: usize = 256;
    let (longest, is_nested) = longest_name(text.as_bytes());
    let inside = if is_nested { MOST_INSIDE } else { 1 };
    let uses = text.bytes().filter(|byte| *byte == b'&').count();
    longest.saturating_mul(inside).saturating_mul(uses)
}

/// How long the longest text is that has a short name, and whether such a text
/// has short names in it.
///
/// The text is what is between the first quote after `<!ENTITY` and the next
/// one of its kind, whatever else is in it. All places are looked at that could
/// give a name, even those in remarks.
fn longest_name(text: &[u8]) -> (usize, bool) {
    let end = text.len();
    // From the end, so that each place knows what comes after it.
    let (mut double, mut single, mut name) = (end, end, end);
    let mut value = end..end;
    let (mut longest, mut is_nested) = (0, false);
    for (at, byte) in text.iter().enumerate().rev() {
        match byte {
            b'"' => value = at + 1..std::mem::replace(&mut double, at),
            b'\'' => value = at + 1..std::mem::replace(&mut single, at),
            b'&' => name = at,
            b'<' if text[at..].starts_with(b"<!ENTITY") => {
                longest = longest.max(value.len());
                // The next `&` can be before the text, which is no matter.
                is_nested |= name < value.end;
            }
            _ => {}
        }
    }
    (longest, is_nested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_written_out_within_a_limit() {
        let file = |name: &str, uses: usize| {
            let uses = "&a;".repeat(uses);
            format!("<!DOCTYPE x [<!ENTITY a \"{name}\">]><x>{uses}</x>")
        };
        let short = file("http://www.w3.org/2000/svg", 3);
        let document = parse(&short).unwrap();
        let text = document.root_element().text().unwrap_or_default();
        assert!(text.starts_with("http://www.w3.org/2000/svghttp"));
        assert!(parse(&file(&"x".repeat(100_000), 2_000)).is_err());
        // Without such names it can be as large as it is.
        assert_eq!(growth("<x>&amp;&lt;</x>"), 0);
    }

    #[test]
    fn a_short_name_ends_only_at_its_quote() {
        let of = |text: &str| longest_name(text.as_bytes());
        assert_eq!(
            of(r#"[<!ENTITY a "12]>45">]><x y="1234567890"/>"#),
            (6, false)
        );
        assert_eq!(of(r#"[<!ENTITY a '12"<!ENTITY'>]>"#), (11, false));
        assert_eq!(of(r#"[<!ENTITY a "1"><!ENTITY b "&a;&a;">]>"#), (6, true));
        assert_eq!(of(r#"[<!ENTITY a "1">]><x>&a;</x>"#), (1, false));
        assert_eq!(of(r#"[<!ENTITY a "never closed"#), (12, false));
        let text = "]>".repeat(50_000);
        let uses = "&a;".repeat(2_000);
        let file = format!("<!DOCTYPE x [<!ENTITY a \"{text}\">]><x>{uses}</x>");
        assert!(parse(&file).is_err());
    }
}
