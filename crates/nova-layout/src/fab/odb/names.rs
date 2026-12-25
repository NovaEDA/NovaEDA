//! The names and the texts that the format ODB++ can have.

/// The most letters of a layer, of a symbol and of the whole.
const LEGAL: usize = 64;

/// The most letters of a text and of a word, so that no line gets too long.
const TEXT: usize = 1_000;
const WORD: usize = 200;

/// The name of the whole: small letters, digits and few signs.
pub(super) fn legal(name: &str, or: &str) -> String {
    let known = |letter: char| match letter {
        '-' | '.' | '+' => letter,
        _ if letter.is_ascii_alphanumeric() => letter.to_ascii_lowercase(),
        _ => '_',
    };
    let name: String = name.trim().chars().map(known).collect();
    let name = name.trim_start_matches(['.', '-', '+']);
    let name = name[..name.len().min(LEGAL)].trim_end_matches('.');
    match name.contains(|letter: char| letter.is_ascii_alphanumeric()) {
        true => name.to_string(),
        false => or.to_string(),
    }
}

/// A text in the letters that the files can have.
pub(super) fn plain(text: &str) -> String {
    let mut plain = String::new();
    for letter in text.trim().chars() {
        match letter {
            ' '..='~' => plain.push(letter),
            '\u{b5}' | '\u{3bc}' => plain.push('u'),
            '\u{3a9}' | '\u{2126}' => plain.push_str("Ohm"),
            '\u{b1}' => plain.push_str("+/-"),
            '\u{d7}' => plain.push('x'),
            '\u{2013}' | '\u{2014}' | '\u{2212}' => plain.push('-'),
            _ if letter.is_whitespace() || letter.is_control() => plain.push(' '),
            _ => plain.push('_'),
        }
    }
    plain.truncate(TEXT);
    plain
}

/// A name of a part, of a pin or of a net, which is one word, or another one if
/// there is none.
pub(super) fn word(name: &str, or: &str) -> String {
    let mut word = plain(name).replace([' ', ';'], "_");
    word.truncate(WORD);
    if word.is_empty() {
        word.push_str(or);
    }
    word
}
