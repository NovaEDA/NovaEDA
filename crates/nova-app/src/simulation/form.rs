//! What is typed about a simulation.

use eframe::egui::{self, ComboBox, Grid, Popup, ScrollArea, TextEdit};
use nova_core::reference::natural_cmp;
use nova_core::{Analysis, Project, Simulation, Source, nets_of, whole};

use crate::language::{SimulationTexts, Texts};
use crate::panels::{Edited, arrow_button, call, text_field};

/// The kinds of simulations, in the order they are listed.
pub(super) fn kinds() -> [Analysis; 4] {
    let text = |text: &str| text.to_string();
    [
        Analysis::Point,
        Analysis::Sweep {
            source: String::new(),
            from: text("0"),
            to: text("5"),
            step: text("0.1"),
        },
        Analysis::Frequency {
            from: text("1Hz"),
            to: text("1MHz"),
            points: String::new(),
        },
        Analysis::Time {
            stop: text("10ms"),
            step: String::new(),
        },
    ]
}

/// What a kind of simulation is called.
pub(super) fn kind_name<'t>(analysis: &Analysis, words: &'t SimulationTexts) -> &'t str {
    match analysis {
        Analysis::Point => &words.point,
        Analysis::Sweep { .. } => &words.sweep,
        Analysis::Frequency { .. } => &words.frequency,
        Analysis::Time { .. } => &words.time,
    }
}

/// A name that no other one has: `name`, or with a number after it.
pub(super) fn own_name<'n>(name: &str, others: impl Iterator<Item = &'n str> + Clone) -> String {
    let is_free = |name: &str| others.clone().all(|other| other != name);
    if is_free(name) {
        return name.to_string();
    }
    let names = (2..).map(|number| format!("{name} {number}"));
    let mut free = names.filter(|name| is_free(name));
    free.next().unwrap_or_default()
}

/// The names that can be chosen instead of typed.
#[derive(Debug)]
struct Known {
    nets: Vec<String>,
    parts: Vec<String>,
}

impl Known {
    fn of(project: &Project) -> Self {
        let whole = whole(&project.schematic);
        // Those that the user gave a name come first.
        let mut nets: Vec<_> = nets_of(&whole, &project.libraries)
            .into_iter()
            .filter(|net| !net.name.is_empty())
            .map(|net| (net.labels.is_empty(), net.name))
            .collect();
        nets.sort_by(|(is_made, name), (is_other_made, other)| {
            is_made.cmp(is_other_made).then(natural_cmp(name, other))
        });
        let symbols = whole.schematic.symbols.values();
        let parts = symbols.map(|symbol| symbol.reference.clone());
        let mut parts: Vec<String> = parts.filter(|name| !name.is_empty()).collect();
        parts.sort_by(|a, b| natural_cmp(a, b));
        Known {
            nets: nets.into_iter().map(|(_, name)| name).collect(),
            parts,
        }
    }
}

/// A simulation while it is changed.
#[derive(Debug)]
pub(super) struct Draft {
    /// Its place in the list, and the state of the design it was read from.
    pub of: (usize, u64),
    pub simulation: Simulation,
    /// What is looked at, one in each line.
    probes: String,
    /// Whether something was changed that is not yet in the design.
    pub is_typed: bool,
    known: Option<Known>,
}

/// What a field can be filled with from a list.
#[derive(Clone, Copy, PartialEq)]
enum Choices {
    Nets,
    /// The voltages of nets, and the currents of parts and sources.
    Probes,
    /// What sources can give.
    Drives,
    /// The sources there are.
    Sources,
}

impl Draft {
    pub(super) fn new(of: (usize, u64), simulation: Simulation) -> Self {
        Draft {
            of,
            probes: simulation.probes.join("\n"),
            simulation,
            is_typed: false,
            known: None,
        }
    }

    /// The simulation as it was typed, without the space around the texts.
    pub(super) fn read(&self) -> Simulation {
        let text = |text: &String| text.trim().to_string();
        let mut read = self.simulation.clone();
        for typed in texts_of(&mut read) {
            *typed = text(typed);
        }
        let probes = self.probes.lines().map(str::trim);
        let probes = probes.filter(|probe| !probe.is_empty());
        read.probes = probes.map(str::to_string).collect();
        read
    }

    /// Shows all of it. What was changed is put into the design once a field
    /// is left.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, project: &Project, texts: &Texts) -> Edited {
        let words = &texts.simulation;
        let of = self.of.0;
        let mut edited = Edited::default();
        // Taken out, so that the names of its sources can be looked up.
        let mut simulation = std::mem::take(&mut self.simulation);
        let sources = simulation.sources.iter().map(|source| source.name.clone());
        let sources: Vec<String> = sources.collect();
        let mut lists = Lists {
            project,
            known: &mut self.known,
            sources: &sources,
            words,
        };
        Grid::new(("simulation", of)).num_columns(2).show(ui, |ui| {
            let name = &texts.properties.name;
            edited.add(text_field(ui, of, name, &mut simulation.name, ""));
            edited.add(kind_field(ui, &mut simulation.analysis, &sources, words));
            match &mut simulation.analysis {
                Analysis::Point => {}
                Analysis::Sweep {
                    source,
                    from,
                    to,
                    step,
                } => {
                    let choices = Choices::Sources;
                    edited.add(lists.row(ui, of, &words.source, source, "", choices));
                    edited.add(text_field(ui, of, &words.from, from, ""));
                    edited.add(text_field(ui, of, &words.to, to, ""));
                    edited.add(text_field(ui, of, &words.step, step, ""));
                }
                Analysis::Frequency { from, to, points } => {
                    edited.add(text_field(ui, of, &words.from, from, ""));
                    edited.add(text_field(ui, of, &words.to, to, ""));
                    let hint = &words.by_itself;
                    edited.add(text_field(ui, of, &words.points, points, hint));
                }
                Analysis::Time { stop, step } => {
                    edited.add(text_field(ui, of, &words.until, stop, ""));
                    let hint = &words.by_itself;
                    edited.add(text_field(ui, of, &words.longest_step, step, hint));
                }
            }
            let (ground, hint) = (&mut simulation.ground, &words.by_label);
            edited.add(lists.row(ui, of, &words.ground, ground, hint, Choices::Nets));
            edited.add(lists.probes(ui, of, &mut self.probes));
        });
        ui.add_space(8.0);
        ui.strong(&words.sources);
        ui.weak(&words.sources_about);
        let mut removed = None;
        for (number, source) in simulation.sources.iter_mut().enumerate() {
            let shown = ui.push_id(number, |ui| lists.source(ui, (of, number), source, texts));
            let (changed, is_removed) = shown.inner;
            edited.add(changed);
            if is_removed {
                removed = Some(number);
            }
        }
        if let Some(number) = removed {
            simulation.sources.remove(number);
            edited.add(Edited::at_once(true));
        }
        if ui.button(&words.add_source).clicked() {
            let names = sources.iter().map(String::as_str);
            simulation.sources.push(Source {
                name: own_source_name(names),
                drive: "5".to_string(),
                ..Source::default()
            });
            edited.add(Edited::at_once(true));
        }
        self.simulation = simulation;
        self.is_typed |= edited.typed;
        edited
    }
}

/// All texts of a simulation besides those of its probes.
fn texts_of(simulation: &mut Simulation) -> Vec<&mut String> {
    let mut texts = vec![&mut simulation.name, &mut simulation.ground];
    texts.extend(match &mut simulation.analysis {
        Analysis::Point => vec![],
        Analysis::Sweep {
            source,
            from,
            to,
            step,
        } => vec![source, from, to, step],
        Analysis::Frequency { from, to, points } => vec![from, to, points],
        Analysis::Time { stop, step } => vec![stop, step],
    });
    for source in &mut simulation.sources {
        let Source {
            name,
            plus,
            minus,
            drive,
            is_current: _,
        } = source;
        texts.extend([name, plus, minus, drive]);
    }
    texts
}

/// `VIN`, or with a number if there is one.
fn own_source_name<'n>(others: impl Iterator<Item = &'n str> + Clone) -> String {
    let is_free = |name: &String| others.clone().all(|other| other != name);
    let mut names = (1..).map(|number: u32| match number {
        1 => "VIN".to_string(),
        number => format!("VIN{number}"),
    });
    names.find(is_free).unwrap_or_default()
}

fn kind_field(
    ui: &mut egui::Ui,
    analysis: &mut Analysis,
    sources: &[String],
    words: &SimulationTexts,
) -> Edited {
    let title = ui.label(&words.kind).id;
    let mut chosen = None;
    ComboBox::from_id_salt("kind")
        .width(150.0)
        .selected_text(kind_name(analysis, words))
        .show_ui(ui, |ui| {
            for kind in kinds() {
                let is_present = kind.name() == analysis.name();
                let line = ui.selectable_label(is_present, kind_name(&kind, words));
                if line.clicked() && !is_present {
                    chosen = Some(kind);
                }
            }
        })
        .response
        .labelled_by(title);
    ui.end_row();
    let Some(mut kind) = chosen else {
        return Edited::default();
    };
    if let (Analysis::Sweep { source, .. }, Some(first)) = (&mut kind, sources.first()) {
        source.clone_from(first);
    }
    *analysis = kind;
    Edited::at_once(true)
}

/// The names that fields are filled with.
struct Lists<'l> {
    project: &'l Project,
    known: &'l mut Option<Known>,
    sources: &'l [String],
    words: &'l SimulationTexts,
}

impl Lists<'_> {
    /// A named text with a list beside it.
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        of: usize,
        title: &str,
        text: &mut String,
        hint: &str,
        choices: Choices,
    ) -> Edited {
        let label = ui.label(title).id;
        let width = ui.available_width();
        let edited = self.field(ui, (of, label), title, text, hint, choices, width);
        ui.end_row();
        edited
    }

    /// A text called `title` with a list beside it, so wide together.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &mut self,
        ui: &mut egui::Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        title: &str,
        text: &mut String,
        hint: &str,
        choices: Choices,
        width: f32,
    ) -> Edited {
        let shown = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let field = TextEdit::singleline(text).id_salt(id).hint_text(hint);
            let field = ui.add(field.desired_width(width - 28.0));
            call(&field, title);
            let done = field.lost_focus();
            let mut edited = Edited {
                typed: field.changed(),
                done,
                given_up: done && ui.input(|input| input.key_pressed(egui::Key::Escape)),
            };
            if let Some(chosen) = self.list(ui, title, choices) {
                *text = chosen;
                edited.add(Edited::at_once(true));
            }
            edited
        });
        shown.inner
    }

    /// What is looked at, with a list to add to it.
    fn probes(&mut self, ui: &mut egui::Ui, of: usize, text: &mut String) -> Edited {
        let words = self.words;
        let title = ui.label(&words.probes).id;
        let shown = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let width = ui.available_width() - 28.0;
            let field = TextEdit::multiline(text).id_salt((of, title));
            let field = field.hint_text(&words.all_nets).desired_rows(3);
            let area = ScrollArea::vertical().id_salt(title).max_height(120.0);
            let area = area.max_width(width).show(ui, |ui| {
                ui.add(field.desired_width(width)).labelled_by(title)
            });
            let field = area.inner;
            let mut edited = Edited {
                typed: field.changed(),
                done: field.lost_focus(),
                given_up: false,
            };
            if let Some(chosen) = self.list(ui, &words.probes, Choices::Probes) {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&chosen);
                edited.add(Edited::at_once(true));
            }
            edited
        });
        ui.end_row();
        shown.inner
    }

    /// A small button that opens a list. Returns what was chosen there.
    fn list(&mut self, ui: &mut egui::Ui, title: &str, choices: Choices) -> Option<String> {
        let name = self.words.choose.replace("{name}", title);
        let arrow = arrow_button(ui, &name);
        let mut chosen = None;
        Popup::menu(&arrow).show(|ui| {
            ui.set_min_width(200.0);
            let area = ScrollArea::vertical().max_height(320.0);
            area.show(ui, |ui| {
                for (title, text) in self.choices(choices) {
                    if ui.button(title).clicked() {
                        chosen = Some(text);
                    }
                }
            });
        });
        chosen
    }

    /// What can be chosen, each with the text that it stands for.
    fn choices(&mut self, choices: Choices) -> Vec<(String, String)> {
        let words = self.words;
        // This goes through the whole design, so only if it is asked for.
        let project = self.project;
        let known = self.known.get_or_insert_with(|| Known::of(project));
        let same = |text: String| (text.clone(), text);
        match choices {
            Choices::Nets => known.nets.iter().cloned().map(same).collect(),
            Choices::Sources => {
                // Those of the schematic can be stepped too.
                let parts = known
                    .parts
                    .iter()
                    .filter(|name| name.starts_with(['V', 'I']));
                self.sources
                    .iter()
                    .chain(parts)
                    .cloned()
                    .map(same)
                    .collect()
            }
            Choices::Probes => {
                let nets = known.nets.iter().map(|net| format!("V({net})"));
                let parts = self.sources.iter().chain(&known.parts);
                let parts = parts.map(|part| format!("I({part})"));
                nets.chain(parts).map(same).collect()
            }
            Choices::Drives => {
                let drives = [
                    (&words.steady, "5"),
                    (&words.signal, "AC 1"),
                    (&words.sine, "SIN(0 1 1kHz)"),
                    (&words.pulse, "PULSE(0 5 0 1us 1us 1ms 2ms)"),
                    (&words.exponential, "EXP(0 5 0 1ms)"),
                    (&words.points_of_wave, "PWL(0 0 1ms 5 2ms 0)"),
                ];
                let drives = drives.into_iter();
                let drives = drives.map(|(name, text)| (format!("{name}: {text}"), text.into()));
                drives.collect()
            }
        }
    }

    /// Everything about a source, and whether it is to be removed.
    fn source(
        &mut self,
        ui: &mut egui::Ui,
        id: (usize, usize),
        source: &mut Source,
        texts: &Texts,
    ) -> (Edited, bool) {
        let words = self.words;
        let mut edited = Edited::default();
        let mut is_removed = false;
        let called = match source.name.trim() {
            "" => texts.setup.unnamed.clone(),
            name => name.to_string(),
        };
        let titled = |title: &str| format!("{title}, {called}");
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let remove = &texts.symbol.remove;
                let room = ui.available_width() - 190.0;
                let field = TextEdit::singleline(&mut source.name).id_salt((id, "name"));
                let field = ui.add(field.desired_width(room.max(60.0)));
                call(&field, &titled(&texts.properties.name));
                edited.add(Edited {
                    typed: field.changed(),
                    done: field.lost_focus(),
                    given_up: false,
                });
                let before = source.is_current;
                let name = |is_current| match is_current {
                    true => &words.current,
                    false => &words.voltage,
                };
                let list = ComboBox::from_id_salt((id, "kind")).width(90.0);
                let list = list.selected_text(name(before));
                let list = list.show_ui(ui, |ui| {
                    for is_current in [false, true] {
                        let text = name(is_current);
                        ui.selectable_value(&mut source.is_current, is_current, text);
                    }
                });
                call(&list.response, &titled(&words.kind));
                edited.add(Edited::at_once(source.is_current != before));
                let button = ui.button(remove);
                call(&button, &format!("{remove} {called}"));
                is_removed = button.clicked();
            });
            Grid::new((id, "source")).num_columns(2).show(ui, |ui| {
                for (title, text, hint, choices) in [
                    (&words.plus, &mut source.plus, "", Choices::Nets),
                    (
                        &words.minus,
                        &mut source.minus,
                        &*words.ground,
                        Choices::Nets,
                    ),
                    (&words.drive, &mut source.drive, "", Choices::Drives),
                ] {
                    ui.label(title);
                    let width = ui.available_width();
                    let title = titled(title);
                    edited.add(self.field(ui, (id, &title), &title, text, hint, choices, width));
                    ui.end_row();
                }
            });
        });
        (edited, is_removed)
    }
}
