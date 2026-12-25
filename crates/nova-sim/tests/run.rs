//! What ngspice works out, against the theory. They do nothing where it is not
//! installed.

use std::f64::consts::PI;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use nova_core::{Analysis, Role, Spice};
use nova_sim::{Engine, Limits, SimulationError, Unit, Values};

mod common;

use common::{Design, engine, filter, time};

/// The time constant of the filter, in seconds.
const TAU: f64 = 1e-3;

fn real(values: &Values) -> &[f64] {
    match values {
        Values::Real(values) => values,
        Values::Complex(_) => panic!("{values:?}"),
    }
}

fn close(found: f64, expected: f64, tolerance: f64, what: &str) {
    let off = (found - expected).abs();
    assert!(off <= tolerance, "{what}: {found} instead of {expected}");
}

#[test]
fn a_filter_charges_as_in_theory() {
    let Some(engine) = engine() else { return };
    let mut design = filter("PULSE(0 5V 0)", time("5ms"));
    design.probes(&[
        "V(OUT)",
        "I(C1)",
        "I(VIN)",
        "V(IN,OUT)",
        "I(R1,2)",
        "V(GND)",
    ]);
    let outcome = design.run(&engine).unwrap();
    assert_eq!(outcome.notes, []);
    let axis = outcome.waves.axis.unwrap();
    assert_eq!((axis.name.as_str(), axis.unit), ("time", Unit::Second));
    assert!(axis.values.len() >= 1000, "{}", axis.values.len());
    assert!((axis.values.last().unwrap() - 5e-3).abs() < 1e-9);
    let traces = &outcome.waves.traces;
    for (at, time) in axis.values.iter().enumerate() {
        // The rise takes 5 ns, which is nothing beside 1 ms.
        let left = if *time > 1e-8 {
            (-time / TAU).exp()
        } else {
            continue;
        };
        let expected = [
            (5.0 * (1.0 - left), 5e-3),
            (5e-3 * left, 5e-6),
            (5e-3 * left, 5e-6),
            (5.0 * left, 5e-3),
            (-5e-3 * left, 5e-6),
            (0.0, 0.0),
        ];
        for (trace, (expected, tolerance)) in traces.iter().zip(expected) {
            let found = real(&trace.values)[at];
            close(
                found,
                expected,
                tolerance,
                &format!("{} at {time}", trace.name),
            );
        }
    }
    assert_eq!((traces[0].unit, traces[1].unit), (Unit::Volt, Unit::Ampere));
}

#[test]
fn waves_look_as_they_are_written() {
    let Some(engine) = engine() else { return };
    let sine = |time: f64| 1.0 + 2.0 * (2.0 * PI * 1e3 * time).sin();
    let rise = |time: f64| 5.0 * (1.0 - (-time / TAU).exp());
    let waves: [(&str, &dyn Fn(f64) -> f64); 8] = [
        ("3", &|_| 3.0),
        ("3 PULSE(0 5)", &|_| 5.0),
        ("PULSE(1 5 1ms)", &|time| {
            if time > 1e-3 { 5.0 } else { 1.0 }
        }),
        ("PULSE(1 5 0 0 0 1ms)", &|time| {
            if time < 1e-3 { 5.0 } else { 1.0 }
        }),
        ("PULSE(1 5 0 0 0 1ms 2ms 2)", &|time| match time {
            0.0..1e-3 | 2e-3..3e-3 => 5.0,
            _ => 1.0,
        }),
        ("SIN(1 2 1k)", &sine),
        ("EXP(0 5 0 1m)", &rise),
        ("PWL(0 0 2m 4)", &|time| (2e3 * time).min(4.0)),
    ];
    for (drive, expected) in waves {
        let mut design = filter(drive, time("5ms"));
        design.probes(&["V(IN)"]);
        let waves = design.run(&engine).unwrap().waves;
        let times = waves.axis.unwrap().values;
        for (time, found) in times.iter().zip(real(&waves.traces[0].values)) {
            // Edges are not looked at. They are at whole milliseconds.
            let from_edge = (time * 1e3 - (time * 1e3).round()).abs();
            if from_edge > 1e-4 {
                close(*found, expected(*time), 1e-3, &format!("{drive} at {time}"));
            }
        }
    }
}

#[test]
fn a_filter_lets_low_frequencies_through() {
    let Some(engine) = engine() else { return };
    let mut design = filter(
        "AC 2",
        Analysis::Frequency {
            from: "1Hz".into(),
            to: "100kHz".into(),
            points: "20".into(),
        },
    );
    design.probes(&["V(OUT)"]);
    let waves = design.run(&engine).unwrap().waves;
    let axis = waves.axis.as_ref().unwrap();
    assert!(axis.is_logarithmic());
    assert_eq!(axis.values.len(), 101);
    let (sizes, phases) = (
        waves.traces[0].values.sizes(),
        waves.traces[0].values.phases(),
    );
    for ((frequency, size), phase) in axis.values.iter().zip(sizes).zip(phases.unwrap()) {
        let ratio = 2.0 * PI * frequency * TAU;
        let expected = 20.0 * (2.0 / (1.0 + ratio * ratio).sqrt()).log10();
        close(size, expected, 1e-3, &format!("size at {frequency}"));
        let expected = -ratio.atan().to_degrees();
        close(phase, expected, 1e-2, &format!("phase at {frequency}"));
    }
}

#[test]
fn a_divider_divides() {
    let Some(engine) = engine() else { return };
    let mut design = Design::new();
    design.part("V1", "12", "1:+=IN 2:-=GND");
    design.part("R1", "2k", "1=IN 2=OUT");
    design.part("R2", "1k", "1=OUT 2=GND");
    design.probes(&["OUT", "I(R1)", "I(V1)"]);
    let waves = design.run(&engine).unwrap().waves;
    assert_eq!(waves.axis, None);
    let found: Vec<f64> = waves
        .traces
        .iter()
        .map(|trace| real(&trace.values)[0])
        .collect();
    for (found, expected) in found.iter().zip([4.0, 4e-3, -4e-3]) {
        close(*found, expected, 1e-6, "divider");
    }

    // The same source stepped, down as well as up.
    for (from, to) in [("0", "6"), ("6", "0")] {
        design.simulation.analysis = Analysis::Sweep {
            source: "V1".into(),
            from: from.into(),
            to: to.into(),
            step: "1.5".into(),
        };
        let waves = design.run(&engine).unwrap().waves;
        let axis = waves.axis.unwrap();
        assert_eq!((axis.name.as_str(), axis.unit), ("V1", Unit::Volt));
        assert_eq!(axis.values.len(), 5);
        close(axis.values[0], from.parse().unwrap(), 1e-9, "start");
        for (volts, out) in axis.values.iter().zip(real(&waves.traces[0].values)) {
            close(*out, volts / 3.0, 1e-6, "stepped");
        }
    }
}

#[test]
fn models_work() {
    let Some(engine) = engine() else { return };
    let mut design = Design::new();
    design.models.add(
        "maker.lib",
        "* Models as makers write them\n\
         .model 1N4148 D(IS=2.52n RS=.568 N=1.752 CJO=4p M=.4 TT=20n)\n\
         .model Fast NPN(IS=1E-14 BF=200)\n\
         .model Power VDMOS(VTO=2 KP=5 RD=0.01)\n\
         .param g=2\n\
         .subckt Amp in out PARAMS: extra=1\n\
         E1 out 0 value={V(in)*g*extra}\n\
         .ends Amp",
    );
    design.source("VCC", "VCC", "5");
    design.part("R1", "1k", "1=VCC 2=A");
    design.part("D1", "1N4148", "1:K=GND 2:A=A");
    design.part("R2", "430k", "1=VCC 2=B");
    design.part("R3", "1k", "1=VCC 2=C");
    design.part("Q1", "Fast", "1:B=B 2:E=GND 3:C=C");
    design.part("Q2", "Power", "1:G=VCC 2:D=D 3:S=GND");
    design.part("R4", "5", "1=VCC 2=D");
    let amp = design.part("U1", "Amp", "1:IN=A 2:OUT=E");
    let value = Some("extra=3".to_string());
    design.spice(
        amp,
        Spice {
            role: Role::Automatic,
            value,
            ..Spice::default()
        },
    );
    design.part("R5", "1k", "1=E 2=GND");
    design.probes(&["V(A)", "I(Q1,3)", "I(Q1,1)", "V(D)", "V(E)"]);
    let outcome = design.run(&engine).unwrap();
    let found: Vec<f64> = (outcome.waves.traces.iter())
        .map(|trace| real(&trace.values)[0])
        .collect();
    assert!((0.55..0.75).contains(&found[0]), "{found:?}");
    close(found[1], 200.0 * found[2], 1e-4, "current gain");
    assert!((1.5e-3..2.5e-3).contains(&found[1]), "{found:?}");
    assert!((0.0..0.2).contains(&found[3]), "{found:?}");
    close(found[4], 6.0 * found[0], 1e-6, "amplifier");
}

#[test]
fn what_ngspice_says_is_put_in_the_words_of_the_design() {
    let Some(engine) = engine() else { return };
    // Nothing but a capacitor leads to the net between the two.
    let mut design = Design::new();
    design.part("C1", "1u", "1=IN 2=MID");
    design.part("C2", "1u", "1=MID 2=GND");
    design.source("VIN", "IN", "5");
    let messages: Vec<String> = match design.run(&engine) {
        Ok(outcome) => outcome.notes.into_iter().map(|note| note.message).collect(),
        Err(SimulationError::Failed(troubles)) => troubles
            .into_iter()
            .map(|trouble| trouble.message)
            .collect(),
        Err(error) => panic!("{error}"),
    };
    assert!(messages[0].contains("the voltage of MID"), "{messages:?}");

    let mut design = Design::new();
    design.part("V1", "5", "1=A 2=GND");
    let second = design.part("V2", "3", "1=A 2=GND");
    let Err(SimulationError::Failed(troubles)) = design.run(&engine) else {
        panic!("two sources on one net");
    };
    assert!(
        troubles[0].message.contains("the current of V"),
        "{troubles:?}"
    );
    assert!(!troubles[0].ids.is_empty() && troubles[0].ids[0] <= second);

    // Something in the model that only ngspice finds.
    let mut design = Design::new();
    design
        .models
        .add("a.lib", ".subckt Amp a b\nR1 a b {nothing}\n.ends");
    let id = design.part("U1", "Amp", "1:a=A 2:b=GND");
    design.source("VIN", "A", "5");
    match design.run(&engine) {
        Err(SimulationError::Failed(troubles)) => {
            assert!(
                troubles[0].message.contains("nothing"),
                "{troubles:#?} {id}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_run_can_be_stopped_and_has_limits() {
    let Some(engine) = engine() else { return };
    let mut long = filter("SIN(0 1 1MEG)", time("1"));
    long.simulation.analysis = Analysis::Time {
        stop: "1".into(),
        step: "1us".into(),
    };
    let circuit = long.circuit().unwrap();
    let start = Instant::now();
    let limits = Limits {
        time: Duration::from_millis(100),
        ..Limits::default()
    };
    let error = engine
        .run(&circuit, limits, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(error, SimulationError::TooLong(_)), "{error}");

    let limits = Limits {
        bytes: 10_000,
        ..Limits::default()
    };
    let error = engine
        .run(&circuit, limits, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(error, SimulationError::TooMuch(_)), "{error}");

    let error = engine
        .run(&circuit, Limits::default(), &AtomicBool::new(true))
        .unwrap_err();
    assert!(matches!(error, SimulationError::Stopped), "{error}");
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_missing_program_is_told() {
    let engine = Engine::at("/nowhere/ngspice");
    let error = filter("5", Analysis::Point).run(&engine).unwrap_err();
    assert!(error.to_string().starts_with("cannot start"), "{error}");
}
