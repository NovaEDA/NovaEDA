use nova_parser::parser::sexpr::{MAX_DEPTH, Node, Value, parse, write};

#[test]
fn writes_a_fixed_layout() {
    let text = "(a\n  (b 1 -2)\n  (c \"x\"))\n";
    assert_eq!(write(&parse("(a (b 1 -2)(c \"x\"))").unwrap()), text);
    assert_eq!(write(&parse(text).unwrap()), text);
    assert_eq!(
        write(&parse("(a \"n\" :k 1 (b (c)) d)").unwrap()),
        "(a \"n\" :k 1\n  (b\n    (c))\n  d)\n"
    );
}

#[test]
fn strings_round_trip() {
    let node = Node::string("Ω é \"A\" \\ (1)\n\t\r");
    assert_eq!(parse(&write(&node)).unwrap(), node);
}

#[test]
fn accepts_a_byte_order_mark_and_windows_line_endings() {
    let node = parse("\u{feff}(a\r\n  (b \"c\"))\r\n").unwrap();
    assert_eq!(write(&node), "(a\n  (b \"c\"))\n");
}

#[test]
fn records_where_each_node_starts() {
    let node = parse("(a\n  (b µΩ))").unwrap();
    let Value::List(items) = &node.value else {
        panic!("not a list")
    };
    let Value::List(inner) = &items[1].value else {
        panic!("not a list")
    };
    assert_eq!((items[1].line, items[1].column), (2, 3));
    assert_eq!((inner[1].line, inner[1].column), (2, 6));
}

#[test]
fn rejects_broken_input() {
    for bad in [
        "",
        "  ",
        "(a",
        "a)",
        ")",
        "(a) (b)",
        "\"x",
        "\"\\q\"",
        "(a \"x\ny\")",
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    let error = parse("(a\n  \"x").unwrap_err();
    assert_eq!((error.line, error.column), (2, 3));
    assert_eq!(parse("(a\n(b)").unwrap_err().line, 1, "where it was opened");
}

#[test]
fn limits_nesting() {
    let nested = |depth: usize| "(".repeat(depth) + &")".repeat(depth);
    assert!(parse(&nested(MAX_DEPTH)).is_ok());
    assert!(parse(&nested(MAX_DEPTH + 1)).is_err());
    assert!(parse(&"(".repeat(1_000_000)).is_err());
}

#[test]
fn counts_columns_in_characters() {
    for (bad, column) in [
        ("(\u{b5}\u{3a9} \"x", 5),
        ("(\u{b5}\u{3a9} \"\\\u{b5}\")", 5),
        ("(\u{b5}\u{3a9})\u{3000}x", 6),
    ] {
        let error = parse(bad).unwrap_err();
        assert_eq!((error.line, error.column), (1, column), "{bad:?}");
    }
}

#[test]
fn splits_words_at_brackets_quotes_and_any_space() {
    let text = "(a\"b\"c\u{3000}d\te)";
    assert_eq!(write(&parse(text).unwrap()), "(a \"b\" c d e)\n");
    assert!(
        parse("\"a\\\nb\"").is_err(),
        "a backslash does not join lines"
    );
}
