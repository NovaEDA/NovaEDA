use nova_parser::parser::fp_parser::parse_fp_str;
use nova_parser::parser::netlist::serialize_netlist;
use nova_parser::parser::sch_parser::parse_sch_str;
use nova_parser::parser::sym_parser::parse_sym_str;

const SYMBOLS: &str = r#"(symbols "basic"
  (format 1)
  (symbol "J" :prefix "J"
    (pin 1 :passive :at 0mm 0mm :len 1mm :toward left)
    (pin 2 :passive :at 0mm 10mm :len 1mm :toward left))
  (symbol "R" :prefix "R" :footprint "R_0603"
    (pin 1 :passive :at 0mm -2mm :len 1mm :toward down)
    (pin 2 :passive :at 0mm 2mm :len 1mm :toward up))
  (symbol "LED" :prefix "D"
    (pin 1 :passive :name "K" :at 0mm 2mm :len 1mm :toward up)
    (pin 2 :passive :name "A" :at 0mm -2mm :len 1mm :toward down)))
"#;

/// A connector that feeds an LED through a resistor.
fn circuit() -> nova_core::Project {
    let symbol = |number: u8, lib: &str, reference: &str, value: &str, rest: &str| {
        format!(
            "(symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"basic/{lib}\" \
             :ref \"{reference}\" :value \"{value}\"{rest} :turn 0deg)"
        )
    };
    let label = |number: u8, name: &str, kind: &str, at: &str| {
        format!(
            "(label \"11111111-0000-4000-8000-{number:012}\" :name \"{name}\" :kind {kind} :at {at})"
        )
    };
    let text = format!(
        "(schematic (format 1) {} {} {} {} {} {} {} \
         (wire \"22222222-0000-4000-8000-000000000001\" :from 10mm 2mm :to 20mm 8mm))",
        symbol(1, "J", "J1", "power", " :at 0mm 0mm"),
        symbol(2, "R", "R1", "330", " :at 10mm 0mm"),
        symbol(
            3,
            "LED",
            "D1",
            "red",
            " :footprint \"LED_0603\" :at 20mm 10mm"
        ),
        label(1, "VCC", "power", "0mm 0mm"),
        label(2, "VCC", "power", "10mm -2mm"),
        label(3, "GND", "ground", "0mm 10mm"),
        label(4, "GND", "ground", "20mm 12mm"),
    );
    let mut project = nova_core::Project {
        schematic: parse_sch_str(&text).unwrap(),
        ..nova_core::Project::default()
    };
    project
        .libraries
        .symbols
        .push(parse_sym_str(SYMBOLS).unwrap());
    for name in ["R_0603", "LED_0603"] {
        let text = format!("(footprint \"{name}\" (format 1))");
        let footprint = parse_fp_str(&text).unwrap();
        project.libraries.footprints.push(footprint);
    }
    project
}

#[test]
fn the_netlist_of_an_led_circuit_is_as_expected() {
    let project = circuit();
    assert_eq!(nova_core::erc(&project), []);
    assert_eq!(
        serialize_netlist(&project),
        r#"(netlist
  (format 1)
  (part "D1" :value "red" :symbol "basic/LED" :footprint "LED_0603")
  (part "J1" :value "power" :symbol "basic/J")
  (part "R1" :value "330" :symbol "basic/R" :footprint "R_0603")
  (net "GND"
    (pin "D1" "1")
    (pin "J1" "2"))
  (net "N_D1_2"
    (pin "D1" "2")
    (pin "R1" "2"))
  (net "VCC"
    (pin "J1" "1")
    (pin "R1" "1")))
"#
    );
}
