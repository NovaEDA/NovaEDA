use nova_core::LabelKind;
use nova_parser::parser::sch_parser::{parse_sch_str, serialize_sch};

const TEXT: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (symbol "11111111-1111-4111-8111-111111111111" :lib "a/b" :ref "R1" :value "1" :footprint "R_0402" :at 0mm 0mm :turn 90deg :flip yes)"#,
    "\n",
    r#"  (label "22222222-2222-4222-8222-222222222222" :name "VCC" :kind power :at 1mm 0mm)"#,
    "\n",
    r#"  (label "33333333-3333-4333-8333-333333333333" :name "OUT" :at 2mm 0mm)"#,
    "\n",
    r#"  (nc "44444444-4444-4444-8444-444444444444" :at 3mm 0mm))"#,
    "\n",
);

#[test]
fn labels_marks_and_new_properties_read_and_save_the_same() {
    let schematic = parse_sch_str(TEXT).unwrap();
    let symbol = schematic.symbols.values().next().unwrap();
    assert!(symbol.flip);
    assert_eq!(symbol.footprint.as_deref(), Some("R_0402"));
    let kinds: Vec<_> = schematic.labels.values().map(|label| label.kind).collect();
    assert_eq!(kinds, [LabelKind::Power, LabelKind::Signal]);
    assert_eq!(schematic.no_connects.len(), 1);
    assert_eq!(serialize_sch(&schematic).unwrap(), TEXT);
}

#[test]
fn refuses_what_a_label_or_flag_cannot_be() {
    let id = "\"22222222-2222-4222-8222-222222222222\"";
    for (item, message) in [
        (format!("(label {id} :name \"\" :at 0mm 0mm)"), "empty"),
        (
            format!("(label {id} :name \"A\" :kind x :at 0mm 0mm)"),
            "signal, global, port, power, ground",
        ),
        (format!("(label {id} :at 0mm 0mm)"), ":name"),
        (
            format!("(nc {id} :at 0mm 0mm) (wire {id} :from 0mm 0mm :to 1mm 0mm)"),
            "used twice",
        ),
        (
            format!("(symbol {id} :ref \"R1\" :value \"\" :at 0mm 0mm :turn 0deg :flip no)"),
            "yes",
        ),
    ] {
        let text = format!("(schematic (format 1) {item})");
        let error = parse_sch_str(&text).unwrap_err().to_string();
        assert!(error.contains(message), "{item}: {error}");
    }
}

const HIERARCHY: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (bus "11111111-1111-4111-8111-111111111111" :from 0mm 0mm :to 0mm 10mm)"#,
    "\n",
    r#"  (label "22222222-2222-4222-8222-222222222222" :name "D[0..7]" :kind port :at 0mm 0mm)"#,
    "\n",
    r#"  (block "33333333-3333-4333-8333-333333333333" :name "Left" :sheet "sheets/Channel.nva_sch" :at 10mm 0mm :size 20mm 15mm"#,
    "\n",
    r#"    (pin "IN" :at 10mm 5mm)"#,
    "\n",
    r#"    (ref "R7" "55555555-5555-4555-8555-555555555555")"#,
    "\n",
    r#"    (ref "R8" "66666666-6666-4666-8666-666666666666" "55555555-5555-4555-8555-555555555555"))"#,
    "\n",
    r#"  (block "44444444-4444-4444-8444-444444444444" :sheet "a.nva_sch" :at 40mm 0mm :size 5mm 5mm))"#,
    "\n",
);

#[test]
fn buses_ports_and_blocks_read_and_save_the_same() {
    let schematic = parse_sch_str(HIERARCHY).unwrap();
    assert_eq!(schematic.buses.len(), 1);
    let label = schematic.labels.values().next().unwrap();
    assert_eq!(label.kind, LabelKind::Port);
    let blocks: Vec<_> = schematic.blocks.values().collect();
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        (blocks[0].name.as_str(), blocks[0].file.as_str()),
        ("Left", "sheets/Channel.nva_sch")
    );
    assert_eq!(
        (blocks[0].size.width, blocks[0].size.height),
        (20_000_000, 15_000_000)
    );
    assert_eq!(blocks[0].pins[0].name, "IN");
    let references: Vec<_> = (blocks[0].references.iter())
        .map(|(path, reference)| (path.len(), reference.as_str()))
        .collect();
    assert_eq!(references, [(1, "R7"), (2, "R8")]);
    assert_eq!(blocks[1].name, "");
    assert_eq!(serialize_sch(&schematic).unwrap(), HIERARCHY);
}

#[test]
fn refuses_what_a_block_cannot_be() {
    let id = "\"22222222-2222-4222-8222-222222222222\"";
    for (more, message) in [
        (":sheet \"\" :size 1mm 1mm", "must not be empty"),
        (":sheet \"a\" :size 0mm 1mm", "more than zero"),
        (
            ":sheet \"a\" :size 1mm 1mm (pin \"\" :at 0mm 0mm)",
            "must not be empty",
        ),
        (":sheet \"a\" :size 1mm 1mm (ref \"R1\")", "ID"),
        (
            ":sheet \"a\" :size 1mm 1mm (net \"R1\")",
            "unknown entry `net`",
        ),
        (
            &format!(":sheet \"a\" :size 1mm 1mm (ref \"R1\" {id}) (ref \"R2\" {id})"),
            "twice",
        ),
    ] {
        let text = format!("(schematic (format 1) (block {id} :at 0mm 0mm {more}))");
        let error = parse_sch_str(&text).unwrap_err().to_string();
        assert!(error.contains(message), "{more}: {error}");
    }
}
