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
    let given = text.split("<!ENTITY").skip(1);
    // Up to the next one is more than long enough.
    let given = given.map(|given| given.split_once("]>").map_or(given, |(given, _)| given));
    let (longest, is_nested) = given.fold((0, false), |(longest, is_nested), given| {
        (longest.max(given.len()), is_nested || given.contains('&'))
    });
    let inside = if is_nested { MOST_INSIDE } else { 1 };
    let uses = text.bytes().filter(|byte| *byte == b'&').count();
    longest.saturating_mul(inside).saturating_mul(uses)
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
}
