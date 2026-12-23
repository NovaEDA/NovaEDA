//! The popup with everything about one placed symbol.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Grid, Key, RichText, ScrollArea, TextEdit, Vec2};
use nova_core::reference::natural_cmp;
use nova_core::units::format_mm;
use nova_core::{Id, LinkKind, PinKind, Project, Shape, nets};

/// What is known of a symbol, and the texts that can be changed.
#[derive(Debug)]
pub(crate) struct Details {
    pub id: Id,
    pub reference: String,
    pub value: String,
    pub footprint: String,
    /// Why the last thing the user asked for could not be done.
    pub error: Option<String>,
    /// What the library symbol is called.
    pub lib: Option<String>,
    title: String,
    /// The footprint it has if it is given none of its own.
    library_footprint: Option<String>,
    placement: Vec<(String, String)>,
    library: Vec<(String, String)>,
    /// The name of each link's kind, what to show and where it leads.
    links: Vec<(&'static str, String, String)>,
    pins: Vec<PinRow>,
}

#[derive(Debug)]
struct PinRow {
    number: String,
    name: String,
    kind: &'static str,
    net: String,
}

/// What was asked for in the popup.
#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    /// Nothing yet.
    Open,
    /// To change the symbol to the texts.
    Change,
    /// To leave it as it was.
    Cancel,
    /// To open the document at this link.
    OpenLink(String),
}

impl Details {
    /// Gathers what there is to know about a symbol, if it is one.
    pub(crate) fn of(project: &Project, id: Id) -> Option<Self> {
        let symbol = project.schematic.symbols.get(&id)?;
        let info = symbol
            .lib
            .as_deref()
            .and_then(|lib| project.libraries.symbol(lib));

        let row = |name: &str, value: String| (name.to_string(), value);
        let at = format!("{}, {}", format_mm(symbol.at.x), format_mm(symbol.at.y));
        let turn = f64::from(symbol.turn) / 1000.0;
        let mirrored = if symbol.flip { "Yes" } else { "No" };
        let placement = vec![
            row("Position", at),
            row("Rotation", format!("{turn}°")),
            row("Mirrored", mirrored.to_string()),
        ];

        let mut library = Vec::new();
        let mut links = Vec::new();
        let mut pins = Vec::new();
        let mut library_footprint = None;
        if let Some(info) = info {
            library.extend(info.about.map(|about| row("Description", about)));
            if !info.tags.is_empty() {
                library.push(row("Keywords", info.tags.join(", ")));
            }
            if let Some(order) = &info.order {
                library.push(row("Order", format!("{} {}", order.maker, order.code)));
            }
            library.extend(info.fields.into_iter().map(|f| (f.name, f.value)));
            for link in info.links {
                let kind = match link.kind {
                    LinkKind::Datasheet => "Data sheet",
                    LinkKind::Note => "Note",
                };
                let text = match link.about {
                    Some(about) => format!("{about} ({})", link.target),
                    None => link.target.clone(),
                };
                links.push((kind, text, link.target));
            }

            let nets = nets_of(project, id);
            let marks: HashSet<(i64, i64)> = (project.schematic.no_connects.values())
                .map(|mark| (mark.at.x, mark.at.y))
                .collect();
            for shape in info.shapes {
                let Shape::Pin(pin) = shape else {
                    continue;
                };
                let marked = symbol
                    .place(pin.at)
                    .is_some_and(|end| marks.contains(&(end.x, end.y)));
                let net = match nets.get(&pin.number) {
                    Some(net) => net.clone(),
                    None if marked => "Marked no-connect".to_string(),
                    None => "Not connected".to_string(),
                };
                pins.push(PinRow {
                    name: pin.name.unwrap_or_default(),
                    kind: kind_name(pin.kind),
                    number: pin.number,
                    net,
                });
            }
            pins.sort_by(|a, b| natural_cmp(&a.number, &b.number));
            library_footprint = info.footprint;
        }

        Some(Details {
            id,
            title: symbol.reference.clone(),
            reference: symbol.reference.clone(),
            value: symbol.value.clone(),
            footprint: symbol.footprint.clone().unwrap_or_default(),
            error: None,
            lib: symbol.lib.clone(),
            library_footprint,
            placement,
            library,
            links,
            pins,
        })
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Answer {
        let mut answer = Answer::Open;
        let modal = egui::Modal::new(egui::Id::unique("symbol details"));
        let (ok, cancel) = modal
            .show(ctx, |ui| {
                let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
                ui.set_width(room.x.min(520.0));
                ui.heading(&self.title);
                ScrollArea::vertical()
                    .max_height(room.y.min(640.0) - 90.0)
                    .show(ui, |ui| {
                        self.facts(ui, &mut answer);
                        self.pin_table(ui);
                    });
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                ui.horizontal(|ui| (ui.button("OK").clicked(), ui.button("Cancel").clicked()))
                    .inner
            })
            .inner;
        // A click beside the popup does not close it: that would lose what
        // was typed.
        let (enter, escape) =
            ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if cancel || escape {
            Answer::Cancel
        } else if answer != Answer::Open {
            answer
        } else if ok || enter {
            Answer::Change
        } else {
            Answer::Open
        }
    }

    fn facts(&mut self, ui: &mut egui::Ui, answer: &mut Answer) {
        Grid::new("facts")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                let hint = self.library_footprint.as_deref().unwrap_or_default();
                for (name, text, hint) in [
                    ("Reference", &mut self.reference, ""),
                    ("Value", &mut self.value, ""),
                    ("Footprint", &mut self.footprint, hint),
                ] {
                    let title = ui.label(name);
                    let field = TextEdit::singleline(text).hint_text(hint);
                    ui.add(field.desired_width(f32::INFINITY))
                        .labelled_by(title.id);
                    ui.end_row();
                }
                for (name, value) in &self.placement {
                    fact(ui, name, value);
                }
                let lib = self.lib.as_deref().unwrap_or("None");
                fact(ui, "Library symbol", lib);
                if let Some(footprint) = &self.library_footprint {
                    fact(ui, "Library footprint", footprint);
                }
                for (name, value) in &self.library {
                    fact(ui, name, value);
                }
                for (kind, text, target) in &self.links {
                    ui.label(*kind);
                    if ui.link(text).clicked() {
                        *answer = Answer::OpenLink(target.clone());
                    }
                    ui.end_row();
                }
            });
    }

    fn pin_table(&self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        if self.pins.is_empty() {
            ui.weak("No library of the project has pins for this symbol");
            return;
        }
        ui.strong(format!("Pins ({})", self.pins.len()));
        Grid::new("pins")
            .num_columns(4)
            .striped(true)
            .spacing([24.0, 4.0])
            .show(ui, |ui| {
                for title in ["Number", "Name", "Type", "Net"] {
                    ui.weak(title);
                }
                ui.end_row();
                for pin in &self.pins {
                    ui.label(&pin.number);
                    ui.label(&pin.name);
                    ui.label(pin.kind);
                    ui.label(&pin.net);
                    ui.end_row();
                }
            });
    }
}

fn fact(ui: &mut egui::Ui, name: &str, value: &str) {
    ui.label(name);
    ui.add(egui::Label::new(RichText::new(value).strong()).wrap());
    ui.end_row();
}

/// The net of each pin of a symbol that is connected to something.
fn nets_of(project: &Project, id: Id) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for net in nets(project) {
        if net.pins.len() < 2 && net.labels.is_empty() {
            continue;
        }
        for pin in net.pins.into_iter().filter(|pin| pin.symbol == id) {
            found.insert(pin.number, net.name.clone());
        }
    }
    found
}

fn kind_name(kind: PinKind) -> &'static str {
    match kind {
        PinKind::Passive => "Passive",
        PinKind::Input => "Input",
        PinKind::Output => "Output",
        PinKind::Bidirectional => "Bidirectional",
        PinKind::PowerIn => "Power input",
        PinKind::PowerOut => "Power output",
        PinKind::OpenDrain => "Open drain",
        PinKind::TriState => "Tri-state",
        PinKind::Unconnected => "Unconnected",
    }
}
