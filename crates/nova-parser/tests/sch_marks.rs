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
            "signal, global, power, ground",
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
