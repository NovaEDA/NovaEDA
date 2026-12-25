use nova_sim::{Kind, Models};

fn trouble(text: &str) -> String {
    let mut models = Models::default();
    models.add("x.lib", text);
    match models.find("X") {
        Ok(model) => panic!("{model:?}"),
        Err(message) => message,
    }
}

/// A circuit with one more line in it.
fn with(line: &str) -> String {
    format!(".subckt X a b\nR1 a b 1k\n{line}\n.ends X")
}

#[test]
fn reads_files_as_makers_write_them() {
    let mut models = Models::default();
    models.add(
        "maker.lib",
        "* A file\n\
         .MODEL Fast NPN (IS=1E-14 ; saturation\n\
         * in between\n\
         + BF=200 $ gain\n\
         + CJE=1\u{b5})\n\
         .param g = 3\n\
         .SUBCKT AMP/NS in out vcc vee PARAMS: gain=2\n\
         E1 out 0 in 0 {gain*g}\n\
         .ends AMP/NS\n\
         .subckt Two a b size = 4\n\
         X1 a b 0 0 AMP/NS\n\
         .ends\n\
         .include other.lib\n\
         .end\n\
         .model Late D(IS=1)",
    );
    let names: Vec<(&str, Kind)> = (models.all())
        .map(|model| (model.name.as_str(), model.kind))
        .collect();
    let expected = [
        ("AMP/NS", Kind::Circuit),
        ("Fast", Kind::Bipolar),
        ("Two", Kind::Circuit),
    ];
    assert_eq!(names, expected);
    assert_eq!(
        models.find("amp/ns").unwrap().nodes,
        ["in", "out", "vcc", "vee"]
    );
    assert_eq!(models.find(" two ").unwrap().nodes, ["a", "b"]);
    assert!(models.has("FAST") && !models.has("Late"));
    let missing = models.find("Late").unwrap_err();
    assert_eq!(missing, "no file of the libraries has the model \"Late\"");
}

#[test]
fn what_could_do_harm_makes_a_model_useless() {
    for line in [
        ".include /etc/passwd",
        ".lib secret.lib",
        ".control",
        ".end",
        ".csparam x=1",
        "A1 [a] [b] process",
        "N1 a b osdi",
        "V1 a b PWL file=x.txt",
        "V1 a b PWL FILE = x.txt",
        "B1 a b v=\"x\"",
        "R1 a b `ls`",
        "R1 a b x$path",
        "R1 a b \\x",
        ".model y d_process(process_file=\"x\")",
        ".model y filesource(file=x)",
        ".model y d_cosim(simulation=x)",
        ".model y",
        ".model y,d_cosim d(simulation=x)",
        ".model y,d_process d(is=1)",
        ".model y=d_process d(is=1)",
        ".model y)d_process d(is=1)",
        ".model y{d_process} d(is=1)",
        ".model y'd_process' d(is=1)",
        ".model y d(sim_args=1)",
        ".subckt",
        "!ls",
        "R1 a b \u{7}",
        "R1 a b \u{202e}",
        ".subckt inner a\nR1 a 0 1\n.ends",
    ] {
        let message = trouble(&with(line));
        assert!(message.contains("cannot be used"), "{line}: {message}");
    }
    // Comments do nothing, even those that ngspice takes for commands.
    let mut models = Models::default();
    models.add(
        "x.lib",
        &with("*# shell ls\n*ng_script\n$ shell ls\nR2 a b 1 ; .control"),
    );
    assert!(models.find("X").is_ok());
}

#[test]
fn broken_files_are_told() {
    assert!(trouble(".subckt X a b\nR1 a b 1").contains("`.ends` is missing"));
    assert!(trouble(".subckt X\nR1 a b 1\n.ends").contains("no nodes"));
    assert!(trouble(".model X").contains("the kind \"\" is not known"));
    assert!(trouble(".subckt X a,b\nR1 a b 1\n.ends").contains("no name"));
    assert!(trouble(".model X SW(VT=1)").contains("no part by itself"));
    assert!(trouble(".model X D(IS=1)\n.model X D(IS=2)").contains("x.lib has two models"));
    for odd in [
        "",
        "+",
        "+ a",
        ".model",
        ".subckt",
        ".ends",
        ".ends\n.ends",
        "\0",
        "((((",
        ".model ( (",
    ] {
        Models::default().add("x.lib", odd);
    }
    // What is the same everywhere is no trouble.
    let mut models = Models::default();
    models.add("a.lib", ".model X D(IS=1)");
    models.add("b.lib", "* Another file\n.model X D(IS=1)");
    assert!(models.find("X").is_ok());
}
