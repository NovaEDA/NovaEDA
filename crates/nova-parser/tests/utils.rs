use std::fs;
use std::path::Path;

use nova_parser::utils::fs::{write_new, write_replacing};
use nova_parser::utils::path::{
    is_absolute_link, is_inside_folder, is_url, is_valid_file_name, relative_path,
};
use nova_parser::utils::reference::{natural_cmp, next_reference, split_reference};
use nova_parser::utils::text::{quote, unquote};
use nova_parser::utils::units::{format_deg, format_mm, parse_deg, parse_length, parse_mm};
use uuid::Uuid;

#[test]
fn lengths_convert_exactly() {
    for (nm, text) in [
        (0, "0mm"),
        (1, "0.000001mm"),
        (825_000, "0.825mm"),
        (25_400_000, "25.4mm"),
        (-1_480_000, "-1.48mm"),
        (i64::MAX, "9223372036854.775807mm"),
        (i64::MIN, "-9223372036854.775808mm"),
    ] {
        assert_eq!(format_mm(nm), text);
        assert_eq!(parse_mm(text), Some(nm), "{text}");
    }
    for bad in [
        "",
        "1",
        "mm",
        "-mm",
        ".5mm",
        "1.mm",
        "+1mm",
        "1 mm",
        "1e3mm",
        "1.0000001mm",
        "1.2.3mm",
        "--1mm",
        "9223372036854.775808mm",
        "99999999999999999999999999999999999999999mm",
    ] {
        assert_eq!(parse_mm(bad), None, "{bad:?}");
    }
}

#[test]
fn angles_are_below_a_full_turn() {
    for (mdeg, text) in [
        (0, "0deg"),
        (90_000, "90deg"),
        (1, "0.001deg"),
        (359_999, "359.999deg"),
    ] {
        assert_eq!(format_deg(mdeg), text);
        assert_eq!(parse_deg(text), Some(mdeg));
    }
    for bad in ["360deg", "-90deg", "1.0001deg", "90", "deg"] {
        assert_eq!(parse_deg(bad), None, "{bad:?}");
    }
}

#[test]
fn recognizes_file_names_urls_and_inner_paths() {
    assert!(is_valid_file_name("my board µ v1.2"));
    for bad in ["", "  ", ".", "..", "a/b", "a\\b", "a\0b"] {
        assert!(!is_valid_file_name(bad), "{bad:?}");
    }
    assert!(is_url("https://example.com/a.pdf") && is_url("HTTP://x"));
    assert!(!is_url("docs/http.pdf") && !is_url("ftp://x") && !is_url("file:///x"));
    assert!(is_inside_folder(Path::new("./lib/a")));
    for bad in ["", ".", "../a", "a/../b", "/a"] {
        assert!(!is_inside_folder(Path::new(bad)), "{bad:?}");
    }
}

#[test]
fn makes_paths_relative() {
    let rel = |t: &str, b: &str| relative_path(Path::new(t), Path::new(b));
    assert_eq!(
        rel("/p/lib/docs/a.pdf", "/p/lib").as_deref(),
        Some("docs/a.pdf")
    );
    assert_eq!(
        rel("/p/docs/a.pdf", "/p/lib").as_deref(),
        Some("../docs/a.pdf")
    );
    assert_eq!(rel("/p/x/../lib/a", "/p/./lib").as_deref(), Some("a"));
    assert_eq!(rel("/p", "/p").as_deref(), Some("."));
    assert_eq!(rel("a/b", "a/c").as_deref(), Some("../b"));
    assert_eq!(rel("/a", "a"), None);
    assert_eq!(rel("a", "../b"), None);
}

#[test]
fn writes_files_safely() {
    let dir = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("a.txt");

    write_new(&file, "one").unwrap();
    assert!(write_new(&file, "two").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "one");

    write_replacing(&file, "three").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "three");

    fs::create_dir(dir.join("folder")).unwrap();
    assert!(write_replacing(&dir.join("folder"), "x").is_err());
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        2,
        "no temporary file is left"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reads_lengths_in_any_unit() {
    for (text, nm) in [
        ("2.54mm", 2_540_000),
        ("100mil", 2_540_000),
        ("0.1in", 2_540_000),
        ("-1mil", -25_400),
        ("0.005mil", 127),
    ] {
        assert_eq!(parse_length(text), Some(nm), "{text}");
    }
    // Not a whole number of nanometers, no unit, or too large.
    for bad in ["0.00001mil", "100", "mil", "1cm", "1 mm", "999999999999in"] {
        assert_eq!(parse_length(bad), None, "{bad:?}");
    }
}

#[test]
fn quotes_strings_and_reads_them_back() {
    assert_eq!(quote("R1"), r#""R1""#);
    assert_eq!(quote("a\"b\\c\n"), r#""a\"b\\c\n""#);
    for text in ["", "résistance (330\u{2126})", "\"\\\n\t\r", "C:\\new"] {
        let quoted = quote(text);
        assert!(!quoted.contains('\n'), "stays on one line");
        assert_eq!(unquote(&quoted).as_deref(), Some(text));
    }
    for bad in ["", "\"", "abc", "\"abc", r#""a"b""#, r#""a\q""#, r#""a\""#] {
        assert_eq!(unquote(bad), None, "{bad:?}");
    }
}

#[test]
fn handles_reference_designators() {
    assert_eq!(split_reference("R12"), Some(("R", 12)));
    assert_eq!(split_reference("IC2_007"), Some(("IC2_", 7)));
    for bad in ["", "R", "R?", "12", "U3A", "R99999999999"] {
        assert_eq!(split_reference(bad), None, "{bad:?}");
    }

    assert_eq!(next_reference("R", []), "R1");
    assert_eq!(
        next_reference("R", ["R1", "R2", "R4", "C3", "RV3", "R?"]),
        "R3"
    );
    assert_eq!(next_reference("C", ["C2", "C1", "C01"]), "C3");
}

#[test]
fn sorts_numbers_by_value() {
    let mut names = ["R10", "R2", "C1", "R01", "RV1", "R1", "R", "0603", "0402"];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(
        names,
        ["0402", "0603", "C1", "R", "R01", "R1", "R2", "R10", "RV1"]
    );
    assert!(natural_cmp("R1", "R1").is_eq());
    assert!(natural_cmp("R99999999999999999999", "R100000000000000000000").is_lt());
}

#[test]
fn recognizes_absolute_links() {
    for link in [
        "/a.pdf",
        "\\\\server\\a.pdf",
        "C:\\a.pdf",
        "c:/a.pdf",
        "C:a.pdf",
    ] {
        assert!(is_absolute_link(link), "{link:?}");
    }
    for link in ["", "docs/a.pdf", "../a.pdf", "https://x/a.pdf", "1:a"] {
        assert!(!is_absolute_link(link), "{link:?}");
    }
}
