use nova_sim::{Drive, Unit, read_part_value, read_value, write_value};

#[test]
fn reads_values_as_they_are_written_beside_parts() {
    for (text, unit, expected) in [
        ("330", Unit::Ohm, 330.0),
        ("330R", Unit::Ohm, 330.0),
        ("0R1", Unit::Ohm, 0.1),
        ("4k7", Unit::Ohm, 4700.0),
        ("4.7k", Unit::Ohm, 4700.0),
        ("4.7 k\u{3a9}", Unit::Ohm, 4700.0),
        ("4.7k\u{2126}", Unit::Ohm, 4700.0),
        ("10 kOhm", Unit::Ohm, 1e4),
        ("2M2", Unit::Ohm, 2.2e6),
        ("1Meg", Unit::Ohm, 1e6),
        ("1megohm", Unit::Ohm, 1e6),
        ("5m", Unit::Ohm, 5e-3),
        ("100n", Unit::Farad, 1e-7),
        ("100nF", Unit::Farad, 1e-7),
        ("0.1uF", Unit::Farad, 1e-7),
        ("2u2", Unit::Farad, 2.2e-6),
        ("22p", Unit::Farad, 2.2e-11),
        ("1F", Unit::Farad, 1.0),
        ("10\u{3bc}H", Unit::Henry, 1e-5),
        ("3V3", Unit::Volt, 3.3),
        ("-12V", Unit::Volt, -12.0),
        ("+.5", Unit::Volt, 0.5),
        ("1e-3", Unit::Second, 1e-3),
        ("1E3m", Unit::Second, 1.0),
        ("20ms", Unit::Second, 0.02),
        ("1MHz", Unit::Hertz, 1e6),
        ("1mHz", Unit::Hertz, 1e-3),
        ("20mA", Unit::Ampere, 0.02),
        ("90\u{b0}", Unit::Degree, 90.0),
        ("2.", Unit::None, 2.0),
    ] {
        assert_eq!(read_value(text, unit), Some(expected), "{text}");
        assert_eq!(read_part_value(text, unit), Some(expected), "{text}");
    }
    for text in [
        "",
        " ",
        "k",
        "abc",
        ".",
        "-",
        "1.2.3",
        "1.5k5",
        "10V",
        "10kF",
        "4,7k",
        "1e999",
        "1kk",
        "10kx",
        "1 2",
        "1\u{e9}",
        "\u{b5}",
        "1e99999999999",
        "1e2147483647k",
        "NaN",
        "inf",
        "0x10",
        "1k5.5",
    ] {
        assert_eq!(read_value(text, Unit::Ohm), None, "{text}");
    }
    for (text, expected) in [
        ("10k 1%", Some(1e4)),
        ("10k/0.1W", Some(1e4)),
        ("10k\u{b1}1%", Some(1e4)),
        ("10k, thin film", Some(1e4)),
        ("10k,5", None),
        ("10kV", None),
        ("10-20k", None),
    ] {
        assert_eq!(read_part_value(text, Unit::Ohm), expected, "{text}");
    }
}

#[test]
fn writes_values_that_can_be_read_back() {
    for (value, unit, text) in [
        (999.96, Unit::Volt, "1 kV"),
        (1000.0, Unit::Volt, "1 kV"),
        (0.0009999, Unit::Second, "999.9 \u{b5}s"),
        (12.345678, Unit::Volt, "12.35 V"),
        (1e-30, Unit::Volt, "0 V"),
        (1e18, Unit::Hertz, "1000000 THz"),
        (-0.001, Unit::Degree, "0 \u{b0}"),
        (5.0, Unit::None, "5"),
        (f64::INFINITY, Unit::Volt, "inf V"),
        (f64::NEG_INFINITY, Unit::Decibel, "-inf dB"),
    ] {
        assert_eq!(write_value(value, unit), text);
    }
    let mut value = 1.234e-15;
    while value < 1e14 {
        let text = write_value(value, Unit::Ohm);
        let read = read_value(&text, Unit::Ohm).unwrap();
        assert!((read / value - 1.0).abs() < 1e-3, "{value}: {text}");
        value *= 1.7;
    }
}

#[test]
fn reads_what_sources_give() {
    let read = |text: &str| Drive::read(text, Unit::Volt);
    for text in [
        "5",
        "3.3 V",
        "DC 5V AC 1 90",
        "ac",
        "2.5 AC 100m SIN(2.5 1 1kHz)",
        "sine ( 0 , 1 , 1k , 1m , 0 , 90 )",
        "PULSE(0 5V 1ms 1us 1us 5ms 10ms 3)",
        "EXP(0 5 0 1m)",
        "PWL(0 0 1ms 5V 2ms 0)",
    ] {
        assert!(read(text).is_ok(), "{text}: {:?}", read(text));
    }
    for (text, says) in [
        ("", "does not say"),
        ("five", "not understood"),
        ("DC", "has to follow"),
        ("5 6", "only one steady value"),
        ("AC 1 AC 2", "only one `AC` part"),
        ("SIN(0 1)", "at least 3"),
        ("SIN(0 1 0)", "more than 0"),
        ("SIN(0 1 1k) PULSE(0 1)", "only one wave"),
        ("PULSE(0 5 -1)", "less than 0"),
        ("PULSE(0 5 0 0 0 5 1)", "shorter than one pulse"),
        ("EXP(0 5 -1 1)", "less than 0"),
        ("EXP(0 5 0 0)", "more than 0"),
        ("EXP(0 5 0 1 2)", "time of the fall"),
        ("EXP(0 5 3 1 2 1)", "before the rise"),
        ("PWL(0 0 1)", "a value for each time"),
        ("PWL(1 0 0 1)", "later than the one before"),
        ("PWL(0 0 0 1)", "later than the one before"),
        ("PWL file=\"/etc/passwd\"", "at least 2"),
        ("5; .control", "not understood"),
        ("5V 3A", "not understood"),
    ] {
        let message = read(text).unwrap_err();
        assert!(message.contains(says), "{text}: {message}");
    }
}
