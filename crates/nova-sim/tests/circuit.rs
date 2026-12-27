use nova_core::{Analysis, Entry, Id, PlacedUnit, Plain, Role, Spice, SymbolUnit};

mod common;

use common::{Design, filter, time};

#[test]
fn a_filter_becomes_a_circuit() {
    let mut design = filter("PULSE(0 5)", time("5ms"));
    design.probes(&["V(OUT)", "I(VIN)", "I(R1)", "V(IN,OUT)"]);
    assert_eq!(
        design.lines(),
        [
            "C1 OUT GND 1e-6",
            "VR1 IN m1 GND",
            "R1 m1 OUT 1e3",
            "VIN_2 m2 IN GND",
            "VIN m2 GND PULSE(0e0 5e0 0e0 5e-9 5e-9 5e0 1.000000001e1)",
            ".save i(VIN_2) i(VR1) v(OUT) v(IN)",
            ".tran 5e-6 5e-3 0e0 5e-6",
        ]
    );
}

#[test]
fn every_analysis_has_its_line() {
    let last = |analysis: Analysis| {
        let design = filter("AC 1", analysis);
        design.circuit().map(|_| design.lines().pop().unwrap())
    };
    let wrong = |analysis: Analysis| last(analysis).unwrap_err()[0].message.clone();
    let sweep = |source: &str, from: &str, to: &str, step: &str| Analysis::Sweep {
        source: source.into(),
        from: from.into(),
        to: to.into(),
        step: step.into(),
    };
    let frequency = |from: &str, to: &str, points: &str| Analysis::Frequency {
        from: from.into(),
        to: to.into(),
        points: points.into(),
    };
    let steps = |stop: &str, step: &str| Analysis::Time {
        stop: stop.into(),
        step: step.into(),
    };
    assert_eq!(last(Analysis::Point).unwrap(), ".op");
    assert_eq!(
        last(sweep("VIN", "0", "5V", "100mV")).unwrap(),
        ".dc VIN 0e0 5e0 1e-1"
    );
    assert_eq!(
        last(sweep("VIN", "5", "0", "1")).unwrap(),
        ".dc VIN 5e0 0e0 -1e0"
    );
    assert_eq!(
        last(frequency("1", "1MHz", "")).unwrap(),
        ".ac dec 5e1 1e0 1e6"
    );
    assert_eq!(last(steps("1s", "2s")).unwrap(), ".tran 1e0 1e0 0e0 1e0");
    for (analysis, says) in [
        (sweep("V9", "0", "1", "1"), "there is no source \"V9\""),
        (
            sweep("VIN", "0", "1", "0"),
            "the step has to be more than 0",
        ),
        (sweep("VIN", "0", "1", "1n"), "more than 1000000 steps"),
        (sweep("VIN", "", "1", "1"), "the first value is missing"),
        (frequency("0", "1k", ""), "has to be more than 0"),
        (frequency("1k", "10", ""), "above the lowest"),
        (frequency("1", "1kg", ""), "no number with a fitting unit"),
        (steps("", ""), "the end is missing"),
        (steps("1", "1n"), "more than 1000000 steps"),
    ] {
        let message = wrong(analysis);
        assert!(message.contains(says), "{message}");
    }
    let mut steady = filter("5", frequency("1", "10", ""));
    assert!(steady.wrong()[0].contains("add `AC 1`"));
    steady.simulation.sources[0].drive = "5 AC 1".into();
    assert!(steady.circuit().is_ok());
}

#[test]
fn parts_are_what_they_say() {
    let mut design = Design::new();
    design.models.add(
        "parts.lib",
        ".model 1N4148 D(IS=1n)\n.model BC547 NPN(BF=300)\n.model Chip NMOS(VTO=1)\n\
         .model Power VDMOS(VTO=1)\n.subckt Amp in out vcc\nR1 in out 1k\nR2 vcc out 1k\n.ends",
    );
    design.part("V1", "5", "1=A 2=GND");
    design.part("D1", "1N4148", "1:K=GND 2:A=A");
    design.part("Q1", "bc547", "1:B=A 2:C=A 3:E=GND");
    design.part("Q2", "Power", "1:G=A 2:D=A 3:S=GND");
    let chip = design.part("Q3", "x", "1:G=A 2:D=A 3:S=GND");
    let role = Role::Model("chip".into());
    let value = Some("W=2u L=180n".to_string());
    design.spice(
        chip,
        Spice {
            role,
            value,
            ..Spice::default()
        },
    );
    design.part("U1", "Amp", "1:VCC=A 2:IN=B 3:OUT=A");
    let odd = design.part("RN1", "4k7", "1=A 2= 3= 4=B");
    design.spice(
        odd,
        Spice {
            role: Role::Plain(Plain::Resistor),
            pins: vec!["4".into(), "1".into()],
            ..Spice::default()
        },
    );
    design.part("J1", "Plug", "1=A 2=B");
    let lamp = design.part("LA1", "Lamp", "1=A 2=B");
    design.spice(
        lamp,
        Spice {
            role: Role::Nothing,
            ..Spice::default()
        },
    );
    design.part("G1", "Logo", "");
    let out = design.part("R7", "1k", "1=A 2=B");
    design
        .project
        .schematic
        .symbols
        .get_mut(&out)
        .unwrap()
        .build
        .is_left_out = true;
    assert_eq!(
        design.lines()[..7],
        [
            "D1 A GND 1N4148",
            "Q1 A A GND BC547",
            "MQ2 A A GND Power",
            "MQ3 A A GND GND Chip W=2e-6 L=1.8e-7",
            "RN1 B A 4.7e3",
            "XU1 B A A Amp",
            "V1 A GND DC 5e0",
        ]
    );
}

#[test]
fn a_part_in_units_is_one_part() {
    let mut design = Design::new();
    design
        .models
        .add("amp.lib", ".subckt Amp in out\nR1 in out 1k\n.ends");
    design.part("V1", "5", "1=A 2=GND");
    let id = design.part("U1", "Amp", "1:IN=A 2:OUT=GND");
    let library = &mut design.project.libraries.symbols[0];
    let Some(Entry::Symbol(info)) = library.entries.last_mut() else {
        panic!("the symbol of the last part");
    };
    let names = ["A", "B"].into_iter();
    let units = std::mem::take(&mut info.shapes).into_iter().zip(names);
    let units = units.map(|(pin, name)| SymbolUnit {
        name: name.into(),
        shapes: vec![pin],
    });
    info.units = units.collect();
    // Without its second unit nothing is known of that pin.
    assert_eq!(design.lines()[0], "XU1 A N_U1_2 Amp");
    let schematic = &mut design.project.schematic;
    let part = &schematic.symbols[&id];
    let unit = PlacedUnit {
        sheet: part.sheet,
        symbol: id,
        unit: "B".into(),
        at: part.at,
        turn: 0,
        flip: false,
    };
    schematic.units.insert(Id::from_u128(77), unit);
    assert_eq!(design.lines()[0], "XU1 A GND Amp");
}

#[test]
fn models_are_written_so_that_nothing_is_taken_for_something_else() {
    for (line, expected) in [
        (".MODEL M D(IS={1n*(1+1)})", ".model M D (IS={1n*(1+1)})"),
        (".model  M ( D (IS=1n) )", ".model M D (IS=1n)"),
        (".model M(D IS=1n)", ".model M D IS=1n"),
        (".model M D", ".model M D"),
    ] {
        let mut design = Design::new();
        design.models.add("m.lib", line);
        let circuit = format!(".subckt N a\nD1 a 0 M\n{line}\n.ends");
        design.models.add("n.lib", &circuit);
        design.part("V1", "5", "1=A 2=GND");
        design.part("D1", "M", "1:A=A 2:K=GND");
        design.part("U1", "N", "1:a=A");
        let lines = design.lines();
        let count = lines.iter().filter(|line| line.trim() == expected).count();
        assert_eq!(count, 2, "{lines:#?}");
    }
}

#[test]
fn circuits_in_one_another_have_an_end() {
    // Deeper than any stack, and more often than there is memory for.
    let chain = |count: usize, uses: usize| {
        let mut design = Design::new();
        let mut text = String::from(".subckt N0 a\nR1 a 0 1k\n.ends\n");
        for level in 1..=count {
            text += &format!(".subckt N{level} a\n");
            for place in 0..uses {
                text += &format!("X{place} a N{}\n", level - 1);
            }
            text += ".ends\n";
        }
        design.models.add("n.lib", &text);
        design.part("U1", &format!("N{count}"), "1:a=A");
        design.part("V1", "5", "1=A 2=GND");
        design
    };
    assert!(chain(50, 1).circuit().is_ok());
    for design in [chain(20_000, 1), chain(40, 10)] {
        let expected = "the models are too large, or a circuit uses itself";
        assert_eq!(design.wrong(), [expected]);
    }
}

#[test]
fn everything_that_is_wrong_is_told() {
    let mut design = Design::new();
    design.models.add(
        "a.lib",
        ".model Two D(IS=1)\n.model Bad Q(IS=1)\n.model Sw SW(VT=1)\n.subckt Amp 1 2\nR1 1 2 1\n.ends",
    );
    design.models.add("b.lib", ".model Two D(IS=2)");
    let first = design.part("R1", "abc", "1=A 2=GND");
    design.part("R2", "", "1=A 2=GND");
    design.part("R3", "1k", "1=A 2=GND 3=A");
    design.part("C4", "0", "1=A 2=GND");
    design.part("D5", "1N4148", "1=A 2=GND");
    design.part("D6", "Two", "1=A 2=GND");
    design.part("D7", "Bad", "1=A 2=GND");
    design.part("U8", "Amp", "1=A 2=GND");
    design.part("V9", "SIN(1)", "1=A 2=GND");
    let lost = design.part("R10", "1k", "1=A 2=GND");
    design.project.schematic.symbols.get_mut(&lost).unwrap().lib = Some("t/None".into());
    design.source("VX", "LOST", "5");
    design.source("VY", "A", "");
    design.probes(&["P(A)", "V(LOST)"]);
    let troubles = design.circuit().unwrap_err();
    let of_first = troubles.iter().find(|trouble| trouble.ids == [first]);
    assert!(of_first.unwrap().message.starts_with("R1: "));
    let wrong = design.wrong();
    let expected = [
        "\"P(A)\" is neither like",
        "C4: its value has to be more than 0",
        "D5: there is no model for \"1N4148\"",
        "D6: a.lib and b.lib have different models \"Two\"",
        "D7: the model \"Bad\" of a.lib cannot be used: a model of the kind \"Q\" is not known",
        "R1: \"abc\" is not the value of a resistor",
        "R2: it has no value",
        "R3: say which two of its pins the resistor has",
        "R10: no library has its symbol",
        "U8: say which of its pins go to `1 2` of the model \"Amp\"",
        "V9: `SIN` needs at least 3 numbers",
        "VX: there is no net \"LOST\"",
        "VY: it does not say what it gives",
    ];
    assert_eq!(wrong.len(), expected.len(), "{wrong:#?}");
    for (message, start) in wrong.iter().zip(expected) {
        assert!(
            message.contains(start) || message.starts_with(start),
            "{message}"
        );
    }

    let design = Design::new();
    assert!(design.wrong()[0].contains("put a ground label"));
    let mut design = filter("5", Analysis::Point);
    design.probes(&["V(OUT)", "V(NONE)", "I(R9)", "I(R1,7)"]);
    assert_eq!(design.wrong(), ["V(NONE): there is no net \"NONE\""]);
    design.probes(&["I(R1,7)"]);
    assert_eq!(
        design.wrong(),
        ["I(R1,7): no pin 7 of R1 is in the simulation"]
    );
}

#[test]
fn the_ground_has_to_be_clear() {
    let mut design = filter("5", Analysis::Point);
    design.part("R2", "1k", "1=OUT 2=AGND");
    // `GND` is the usual one of several.
    assert!(design.circuit().unwrap().text().contains("* 0 = GND\n"));
    design.part("R3", "1k", "1=OUT 2=DGND");
    let labels = &mut design.project.schematic.labels;
    for label in labels.values_mut().filter(|label| label.name == "GND") {
        label.name = "XGND".into();
    }
    assert_eq!(
        design.wrong(),
        ["there are several grounds, XGND, AGND, DGND: say which one has 0 V"]
    );
    design.simulation.ground = "AGND".into();
    let text = design.circuit().unwrap().text().to_string();
    assert!(text.contains("* 0 = AGND\n"), "{text}");
    design.simulation.ground = "NONE".into();
    assert_eq!(design.wrong(), ["there is no net \"NONE\" for the ground"]);

    let mut design = filter("5", Analysis::Point);
    design.part("R8", "1k", "1=X 2=Y");
    assert_eq!(design.wrong(), ["nothing connects the net X to the ground"]);
}

#[test]
fn a_design_cannot_say_anything_to_ngspice() {
    let evil = "x\n*# shell touch /tmp/x\n.include /etc/passwd";
    let mut design = filter("5", Analysis::Point);
    for symbol in design.project.schematic.symbols.values_mut() {
        symbol.reference = format!("{}{evil}", symbol.reference);
    }
    for label in design.project.schematic.labels.values_mut() {
        label.name = match label.name.as_str() {
            "GND" => "GND".into(),
            name => format!("{name}{evil}"),
        };
    }
    design.simulation.sources[0].name = evil.into();
    design.simulation.sources[0].plus = format!("IN{evil}");
    let probe = format!("V(OUT{evil})");
    design.probes(&[&probe, "I(R1)"]);
    design.simulation.probes[1] = format!("I(R1{evil})");
    let circuit = design.circuit().unwrap();
    for line in circuit.text().lines() {
        let is_ours = line.starts_with("* ")
            || line == "Nova"
            || line.split(' ').all(|word| {
                word.len() < 24 && !word.contains("shell") && !word.contains("include")
            });
        assert!(is_ours, "{line}");
        assert!(!line.starts_with("*#"), "{line}");
        assert!(!line.starts_with(".include"), "{line}");
    }
    for (value, says) in [
        ("W=1 .control", "is not like"),
        ("W=1\n.control", "is not like"),
        ("W={x}", "is not like"),
        ("1W=1", "is not like"),
    ] {
        let mut design = Design::new();
        design.models.add("m.lib", ".model N NMOS(VTO=1)");
        let id = design.part("Q1", "N", "1:G=A 2:D=A 3:S=GND");
        let value = Some(value.to_string());
        design.spice(
            id,
            Spice {
                value,
                ..Spice::default()
            },
        );
        assert!(design.wrong()[0].contains(says), "{:?}", design.wrong());
    }
}
