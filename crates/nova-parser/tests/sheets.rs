//! Designs with several schematic sheets, a file for each.

use std::fs;
use std::path::{Path, PathBuf};

use nova_core::{
    Analysis, BomColumn, BomLayout, FIRST_SHEET, Frame, Heading, Id, Label, LabelKind, NoConnect,
    Point, Schematic, Sheet, Simulation, Size, Source, Variant,
};
use nova_parser::parser::prj_parser::create_prj;
use nova_parser::parser::project::{OpenError, join_sheets, open_project, save_schematic};
use nova_parser::parser::sch_parser::{parse_sch_str, serialize_sch, serialize_sheet};

struct TempDir(PathBuf);

impl TempDir {
    /// A new project named `blink`.
    fn project() -> Self {
        let path = std::env::temp_dir().join(format!("nova-{}", Id::new_v4()));
        create_prj(&path, "blink").unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    /// Lists further sheets in the project file.
    fn list(&self, sheets: &str) {
        let text = self.read("blink.nva_prj");
        assert!(text.contains("schematics = []"));
        let new = format!("# The other sheets.\nschematics = [{sheets}]");
        self.write("blink.nva_prj", &text.replace("schematics = []", &new));
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A sheet with a label. `name` is the name of the sheet.
fn sheet(name: &str, number: u128, label: &str) -> String {
    let id = Id::from_u128(number);
    format!(
        "(schematic\n  (format 1)\n  (name \"{name}\")\n  \
         (label \"{id}\" :name \"{label}\" :kind global :at 1mm 2mm))\n"
    )
}

fn problems(path: &Path) -> Vec<String> {
    match open_project(path) {
        Err(OpenError { problems }) => problems.iter().map(ToString::to_string).collect(),
        Ok(opened) => panic!("opened {:?}", opened.project.name),
    }
}

#[test]
fn a_sheet_can_have_a_name() {
    let text = sheet("Power", 1, "VCC");
    let schematic = parse_sch_str(&text).unwrap();
    assert_eq!(schematic.sheets[0].name, "Power");
    assert_eq!(schematic.sheets[0].id, FIRST_SHEET);
    assert_eq!(serialize_sch(&schematic).unwrap(), text);

    let twice = text.replace("(name \"Power\")", "(name \"Power\") (name \"Audio\")");
    let error = parse_sch_str(&twice).unwrap_err().to_string();
    assert!(error.contains("`name` is there twice"), "{error}");
    let empty = text.replace("\"Power\"", "\"\"");
    let error = parse_sch_str(&empty).unwrap_err().to_string();
    assert!(error.contains("must not be empty"), "{error}");
}

#[test]
fn a_sheet_can_be_on_paper() {
    let frame = Frame {
        at: Point {
            x: -10_000_000,
            y: 0,
        },
        size: Size {
            width: 210_000_000,
            height: 297_000_000,
        },
    };
    let paper = "  (paper :at -10mm 0mm :size 210mm 297mm)\n";
    let on_paper = |number| {
        let name = "(name \"Power\")\n";
        sheet("Power", number, "VCC").replace(name, &format!("{name}{paper}"))
    };
    let text = on_paper(1);
    let schematic = parse_sch_str(&text).unwrap();
    assert_eq!(schematic.sheets[0].frame, Some(frame));
    assert_eq!(serialize_sch(&schematic).unwrap(), text);
    let pages = [1, 2].map(|number| {
        let page = parse_sch_str(&on_paper(number)).unwrap();
        (format!("{number}.nva_sch"), page)
    });
    let (joined, wrong) = join_sheets(pages);
    let frames: Vec<_> = joined.sheets.iter().map(|sheet| sheet.frame).collect();
    assert_eq!(frames, [Some(frame), Some(frame)], "{wrong:?}");

    for (new, says) in [
        (format!("{paper}{paper}"), "`paper` is there twice"),
        (paper.replace("210mm", "10mm"), "between 50mm and 5000mm"),
        (paper.replace("210mm", "-210mm"), "between 50mm and 5000mm"),
        (paper.replace(" :size 210mm 297mm", ""), "needs `:size`"),
        (paper.replace("-10mm", "-9000000000000mm"), "too far away"),
    ] {
        let error = parse_sch_str(&text.replace(paper, &new)).unwrap_err();
        assert!(error.to_string().contains(says), "{new}: {error}");
    }
}

#[test]
fn a_label_can_be_for_every_sheet() {
    let schematic = parse_sch_str(&sheet("Power", 1, "VCC")).unwrap();
    let kinds: Vec<LabelKind> = schematic.labels.values().map(|label| label.kind).collect();
    assert_eq!(kinds, [LabelKind::Global]);
}

#[test]
fn opens_every_sheet_that_the_project_lists() {
    let dir = TempDir::project();
    // The first one may be listed again, and any of them twice.
    dir.list("\"./power.nva_sch\", \"blink.nva_sch\", \"more/audio.nva_sch\", \"power.nva_sch\"");
    dir.write("blink.nva_sch", &sheet("Top", 1, "A"));
    dir.write("power.nva_sch", &sheet("Power", 2, "B"));
    dir.write("more/audio.nva_sch", &sheet("Audio", 3, "C"));
    let schematic = open_project(&dir.0).unwrap().project.schematic;
    let sheets: Vec<(&str, &str)> = (schematic.sheets.iter())
        .map(|sheet| (sheet.name.as_str(), sheet.file.as_str()))
        .collect();
    assert_eq!(
        sheets,
        [
            ("Top", "blink.nva_sch"),
            ("Power", "power.nva_sch"),
            ("Audio", "more/audio.nva_sch"),
        ]
    );
    assert_eq!(schematic.sheets[0].id, FIRST_SHEET);
    let labels: Vec<(&str, Id)> = (schematic.labels.values())
        .map(|label| (label.name.as_str(), label.sheet))
        .collect();
    let id = |index: usize| schematic.sheets[index].id;
    assert_eq!(labels, [("A", id(0)), ("B", id(1)), ("C", id(2))]);
}

#[test]
fn reports_what_is_wrong_with_the_sheets() {
    let dir = TempDir::project();
    dir.list("\"power.nva_sch\", \"missing.nva_sch\"");
    dir.write("blink.nva_sch", &sheet("Top", 7, "A"));
    dir.write("power.nva_sch", &sheet("Power", 7, "B"));
    let found = problems(&dir.0);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("missing.nva_sch"), "{found:?}");
    let id = Id::from_u128(7);
    assert!(
        found[1].contains("power.nva_sch")
            && found[1].contains(&format!("the ID {id} is also used on another sheet")),
        "{found:?}"
    );
}

#[test]
fn saves_every_sheet_in_its_file() {
    let dir = TempDir::project();
    dir.list("\"./power.nva_sch\"");
    dir.write("blink.nva_sch", &sheet("Top", 1, "A"));
    dir.write("power.nva_sch", &sheet("Power", 2, "B"));
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    let manifest = dir.read("blink.nva_prj");
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("blink.nva_prj"), manifest, "nothing is different");
    assert_eq!(dir.read("power.nva_sch"), sheet("Power", 2, "B"));

    let audio = Sheet::new("Audio", "sheets/audio.nva_sch");
    let label = Label {
        sheet: audio.id,
        name: "C".into(),
        kind: LabelKind::Global,
        at: Point {
            x: 1_000_000,
            y: 2_000_000,
        },
    };
    schematic.labels.insert(Id::from_u128(3), label);
    schematic.sheets.insert(1, audio);
    schematic.sheets[2].name = "Supply".into();
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("sheets/audio.nva_sch"), sheet("Audio", 3, "C"));
    assert_eq!(dir.read("power.nva_sch"), sheet("Supply", 2, "B"));
    let manifest = dir.read("blink.nva_prj");
    assert!(manifest.contains("# The other sheets."), "{manifest}");
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);

    // The file of a sheet that is taken away stays, in case it is wanted.
    schematic.labels.remove(&Id::from_u128(3));
    schematic.sheets.remove(1);
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);
    assert_eq!(dir.read("sheets/audio.nva_sch"), sheet("Audio", 3, "C"));
}

#[test]
fn leaves_files_alone_that_are_not_different() {
    let dir = TempDir::project();
    dir.list("\"power.nva_sch\"");
    dir.write("power.nva_sch", &sheet("Power", 2, "B"));
    let mut opened = open_project(&dir.0).unwrap();
    let time = || {
        fs::metadata(dir.0.join("power.nva_sch"))
            .unwrap()
            .modified()
    };
    let before = time().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    save_schematic(&mut opened.file, &opened.project.schematic).unwrap();
    assert_eq!(time().unwrap(), before);
}

#[test]
fn does_not_lose_what_is_on_no_sheet() {
    let dir = TempDir::project();
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    let mark = NoConnect {
        sheet: Id::from_u128(5),
        at: Point::default(),
    };
    schematic.no_connects.insert(Id::from_u128(1), mark);
    let error = save_schematic(&mut opened.file, &schematic).unwrap_err();
    assert!(error.to_string().contains("on no sheet"), "{error}");
}

#[test]
fn sheets_are_put_together_from_their_texts() {
    let read = |text: String| parse_sch_str(&text).unwrap();
    let files = vec![
        ("a.nva_sch".to_string(), read(sheet("Top", 1, "A"))),
        ("b.nva_sch".to_string(), read(sheet("Power", 2, "B"))),
    ];
    let (schematic, wrong) = join_sheets(files);
    assert_eq!(wrong, []);
    assert_eq!(schematic.sheets[1], Sheet::new("Power", "b.nva_sch"));
    let id = schematic.sheets[1].id;
    assert_eq!(
        serialize_sheet(&schematic, id).unwrap(),
        sheet("Power", 2, "B")
    );
    let first = serialize_sheet(&schematic, FIRST_SHEET).unwrap();
    assert_eq!(first, sheet("Top", 1, "A"));
    // A text is that of one sheet.
    assert!(serialize_sch(&schematic).is_err());
    assert_eq!(join_sheets(Vec::new()).0, Schematic::default());
}

#[test]
fn what_is_said_about_the_checks_is_in_the_first_sheet() {
    let rules = |number: u128, note: &str, level: &str| {
        let id = Id::from_u128(number);
        format!(
            "  (level \"bus-mismatch\" {level})\n  \
             (exception \"{id}\" :rule \"off-the-bus\" :says \"it is\" :note \"{note}\"))\n"
        )
    };
    let bare = |name: &str| format!("(schematic\n  (format 1)\n  (name \"{name}\")\n");
    let dir = TempDir::project();
    dir.list("\"power.nva_sch\"");
    dir.write("blink.nva_sch", &(bare("Top") + &rules(1, "Fine", "off")));
    dir.write(
        "power.nva_sch",
        &(bare("Power") + &rules(2, "Too", "error")),
    );
    let mut opened = open_project(&dir.0).unwrap();
    let schematic = opened.project.schematic.clone();
    assert_eq!(schematic.exceptions.len(), 2);
    assert_eq!(schematic.levels, [("bus-mismatch".into(), None)].into());

    save_schematic(&mut opened.file, &schematic).unwrap();
    let power = dir.read("power.nva_sch");
    assert!(!power.contains("exception") && !power.contains("level"));
    assert_eq!(dir.read("blink.nva_sch").matches("(exception").count(), 2);
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link_out_of_the_project() {
    let (dir, other) = (TempDir::project(), TempDir::project());
    let text = sheet("Power", 7, "VBUS");
    other.write("power.nva_sch", &text);
    std::os::unix::fs::symlink(&other.0, dir.0.join("sheets")).unwrap();
    dir.list("\"./sheets/power.nva_sch\"");
    let mut opened = open_project(&dir.0).unwrap();
    let schematic = &mut opened.project.schematic;

    // As long as it stays the same, it is none of our business.
    save_schematic(&mut opened.file, schematic).unwrap();
    schematic.labels.values_mut().next().unwrap().name = "VCC".into();
    let error = save_schematic(&mut opened.file, schematic).unwrap_err();
    assert!(
        error.to_string().contains("outside of the project"),
        "{error}"
    );
    assert_eq!(other.read("power.nva_sch"), text);
}

#[test]
fn the_project_file_lists_the_variants() {
    let dir = TempDir::project();
    let before = dir.read("blink.nva_prj");
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    assert!(schematic.variants.is_empty());
    let variant = |name: &str, about: &str| Variant {
        name: name.into(),
        about: about.into(),
    };
    schematic.variants = vec![variant("Pro", ""), variant("Lite", "Without the radio")];
    save_schematic(&mut opened.file, &schematic).unwrap();
    let text = dir.read("blink.nva_prj");
    assert!(
        text.contains("[[variants]]\nname = \"Lite\"\ndescription = \"Without the radio\"\n"),
        "{text}"
    );
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);

    let twice = text.replace("\"Lite\"", "\"Pro\"");
    dir.write("blink.nva_prj", &twice);
    let found = problems(&dir.0);
    assert!(
        found[0].contains("two variants are called \"Pro\""),
        "{found:?}"
    );
    dir.write("blink.nva_prj", &text.replace("\"Lite\"", "\" \""));
    let found = problems(&dir.0);
    assert!(found[0].contains("a variant needs a name"), "{found:?}");

    dir.write("blink.nva_prj", &text);
    schematic.variants.clear();
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("blink.nva_prj"), before);
}

#[test]
fn the_project_file_has_the_columns_of_the_bill() {
    let dir = TempDir::project();
    let before = dir.read("blink.nva_prj");
    assert!(!before.contains("bom"), "{before}");
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    let number = BomColumn {
        name: "Part number".into(),
        title: "MPN".into(),
    };
    schematic.bom = BomLayout {
        columns: vec![BomColumn::new("References"), number],
        group_by: vec!["Value".into(), "Tolerance".into()],
    };
    save_schematic(&mut opened.file, &schematic).unwrap();
    let text = dir.read("blink.nva_prj");
    assert!(text.contains("[bom]\n"), "{text}");
    assert!(text.contains("title = \"MPN\""), "{text}");
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);

    let table = "[bom]\ncolumns = [\"Value\", { name = \"Part number\", title = \"MPN\" }]\n\
                 group_by = []\n";
    dir.write("blink.nva_prj", &format!("{before}\n{table}"));
    let written = open_project(&dir.0).unwrap().project.schematic.bom;
    assert_eq!(written.columns[1].title(), "MPN");
    assert!(written.group_by.is_empty());
    for (old, new, says) in [
        ("\"Value\"", "\"Part number\"", "two columns are called"),
        ("\"Value\"", "\"\"", "a column needs a name"),
        (
            "group_by = []",
            "group_by = [\"\"]",
            "a column needs a name",
        ),
        ("group_by = []", "", "missing field `group_by`"),
        (", title = \"MPN\"", "", "ProjectBomColumn"),
    ] {
        assert!(table.contains(old), "{old}");
        let table = table.replace(old, new);
        dir.write("blink.nva_prj", &format!("{before}\n{table}"));
        let found = problems(&dir.0);
        assert!(found[0].contains(says), "{new}: {found:?}");
    }

    dir.write("blink.nva_prj", &text);
    schematic.bom = BomLayout::default();
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("blink.nva_prj"), before);
}

#[test]
fn the_project_file_has_the_simulations() {
    let dir = TempDir::project();
    let before = dir.read("blink.nva_prj");
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    let source = Source {
        name: "VIN".into(),
        is_current: false,
        plus: "IN".into(),
        minus: String::new(),
        drive: "PULSE(0 5)".into(),
    };
    let load = Source {
        name: "LOAD".into(),
        is_current: true,
        plus: "OUT".into(),
        minus: "IN".into(),
        drive: "1mA".into(),
    };
    let simulation = |name: &str, analysis| Simulation {
        name: name.into(),
        analysis,
        ..Simulation::default()
    };
    let text = |text: &str| text.to_string();
    let step = Analysis::Time {
        stop: text("5ms"),
        step: String::new(),
    };
    schematic.simulations = vec![
        Simulation {
            ground: "AGND".into(),
            sources: vec![source, load],
            probes: vec!["V(OUT)".into(), "I(R1)".into()],
            ..simulation("Step", step)
        },
        simulation("Rest", Analysis::Point),
        simulation(
            "Filter",
            Analysis::Frequency {
                from: text("1Hz"),
                to: text("1MHz"),
                points: text("50"),
            },
        ),
        simulation(
            "Curve",
            Analysis::Sweep {
                source: text("VIN"),
                from: text("0"),
                to: text("5"),
                step: text("0.1"),
            },
        ),
    ];
    save_schematic(&mut opened.file, &schematic).unwrap();
    let written = dir.read("blink.nva_prj");
    let expected = "[[simulations]]\n\
                    name = \"Step\"\n\
                    analysis = \"time\"\n\
                    stop = \"5ms\"\n\
                    ground = \"AGND\"\n";
    assert!(written.contains(expected), "{written}");
    assert!(written.contains("kind = \"current\""), "{written}");
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);

    for (old, new, says) in [
        (
            "\"Rest\"",
            "\"Step\"",
            "two simulations are called \"Step\"",
        ),
        ("\"Rest\"", "\"\"", "a simulation needs a name"),
        ("\"LOAD\"", "\"VIN\"", "two sources are called \"VIN\""),
        ("\"point\"", "\"noise\"", "unknown variant"),
        ("stop = \"5ms\"\n", "", "missing field `stop`"),
    ] {
        assert!(written.contains(old), "{old}: {written}");
        dir.write("blink.nva_prj", &written.replace(old, new));
        let found = problems(&dir.0);
        assert!(found[0].contains(says), "{new}: {found:?}");
    }

    dir.write("blink.nva_prj", &written);
    schematic.simulations.clear();
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("blink.nva_prj"), before);
}

#[test]
fn the_project_file_has_the_title_block() {
    let dir = TempDir::project();
    let before = dir.read("blink.nva_prj");
    assert!(!before.contains("heading"), "{before}");
    let mut opened = open_project(&dir.0).unwrap();
    let mut schematic = opened.project.schematic.clone();
    schematic.heading = Heading {
        title: "Motor \"driver\"".into(),
        company: "Acme".into(),
        revision: "B".into(),
        date: "2026-12-27".into(),
        notes: vec!["For the test only".into()],
    };
    save_schematic(&mut opened.file, &schematic).unwrap();
    let text = dir.read("blink.nva_prj");
    assert!(text.contains("[heading]\n"), "{text}");
    assert_eq!(open_project(&dir.0).unwrap().project.schematic, schematic);

    dir.write(
        "blink.nva_prj",
        &format!("{before}\n[heading]\nrevision = 2\n"),
    );
    let found = problems(&dir.0);
    assert!(found[0].contains("expected a string"), "{found:?}");

    dir.write("blink.nva_prj", &text);
    schematic.heading = Heading::default();
    save_schematic(&mut opened.file, &schematic).unwrap();
    assert_eq!(dir.read("blink.nva_prj"), before);
}
