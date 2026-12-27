//! The popup with everything about one placed symbol.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Button, Grid, Key, Modifiers, RichText, ScrollArea, TextEdit, Vec2};
use nova_core::reference::natural_cmp;
use nova_core::units::format_mm;
use nova_core::{
    Fields, Id, LinkKind, MAKER, PART_NUMBER, PinKind, Project, Spice, SymbolInfo, is_field_name,
    nets,
};
use nova_schematic::Editor;

use crate::language::{PartTexts, PinTypes, Texts};
use crate::panels::{Rows, is_fitted};
use crate::popup::popup;
use crate::spice;

/// Every type a pin can have.
pub(crate) const PIN_KINDS: [PinKind; 9] = [
    PinKind::Passive,
    PinKind::Input,
    PinKind::Output,
    PinKind::Bidirectional,
    PinKind::PowerIn,
    PinKind::PowerOut,
    PinKind::OpenDrain,
    PinKind::TriState,
    PinKind::Unconnected,
];

/// What is known of a symbol, and the texts that can be changed.
#[derive(Debug)]
pub(crate) struct Details {
    pub id: Id,
    pub reference: String,
    pub value: String,
    pub footprint: String,
    /// What else is known about it, by name.
    fields: Vec<(String, String)>,
    /// What one more of these is to be called.
    new_field: String,
    /// Whether it is put on the board.
    pub is_fitted: bool,
    /// What it is in a simulation.
    spice: Rows,
    /// The variant that it is changed in.
    variant: Option<String>,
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
    links: Vec<(String, String, String)>,
    pins: Vec<PinRow>,
}

#[derive(Debug)]
struct PinRow {
    number: String,
    name: String,
    kind: String,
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
    /// To change it, and then to draw its library symbol.
    Draw,
    /// To open the document at this link.
    OpenLink(String),
}

impl Details {
    /// Gathers what there is to know about the part of a symbol or a unit, if
    /// it is one.
    pub(crate) fn of(editor: &Editor, id: Id, texts: &Texts) -> Option<Self> {
        let project = editor.project();
        let (all, pin_types) = (texts, &texts.pin_types);
        let texts = &texts.details;
        let symbol = editor.part(id)?;
        let info = symbol
            .lib
            .as_deref()
            .and_then(|lib| project.libraries.symbol(lib));

        let mut spice = Rows::default();
        let inherited = info.as_ref().map(|info| info.spice.clone());
        let inherited = inherited.unwrap_or_default();
        spice::add_rows(&mut spice, &symbol.spice, &inherited, all);

        let row = |name: &str, value: String| (name.to_string(), value);
        let at = format!("{}, {}", format_mm(symbol.at.x), format_mm(symbol.at.y));
        let turn = f64::from(symbol.turn) / 1000.0;
        let mirrored = if symbol.flip { &texts.yes } else { &texts.no };
        let mut placement = vec![
            row(&texts.position, at),
            row(&texts.rotation, format!("{turn}°")),
            row(&texts.mirrored, mirrored.clone()),
        ];
        let unit = info.as_ref();
        let unit = unit.and_then(|info| info.unit_name(symbol.unit.as_deref()));
        placement.extend(unit.map(|unit| row(&all.units.unit, unit.to_string())));
        if !symbol.swaps.is_empty() {
            placement.push(row(&texts.swapped, symbol.swaps.to_string()));
        }

        let mut library = Vec::new();
        let mut links = Vec::new();
        let mut pins = Vec::new();
        let mut library_footprint = None;
        if let Some(info) = info {
            let about = info.about.as_ref();
            library.extend(about.map(|about| row(&texts.description, about.clone())));
            if !info.tags.is_empty() {
                library.push(row(&texts.keywords, info.tags.join(", ")));
            }
            for link in &info.links {
                let kind = match link.kind {
                    LinkKind::Datasheet => &texts.data_sheet,
                    LinkKind::Note => &texts.note,
                };
                let text = match &link.about {
                    Some(about) => format!("{about} ({})", link.target),
                    None => link.target.clone(),
                };
                links.push((kind.clone(), text, link.target.clone()));
            }

            let whole_id = editor.whole_symbol(id);
            let nets = nets_of(project, whole_id);
            let marked = marked_pins(editor, whole_id, &info.swapped(&symbol.swaps));
            for pin in info.pins() {
                let net = match nets.get(&pin.number) {
                    Some(net) => net.clone(),
                    None if marked.contains(&*pin.number) => texts.marked.clone(),
                    None => texts.not_connected.clone(),
                };
                pins.push(PinRow {
                    name: pin.name.clone().unwrap_or_default(),
                    kind: type_name(pin.kind, pin_types).to_string(),
                    number: pin.number.clone(),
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
            fields: fields_of(editor, id),
            new_field: String::new(),
            is_fitted: is_fitted(editor, id).unwrap_or(true),
            spice,
            variant: editor.variant().map(str::to_string),
            error: None,
            lib: symbol.lib.clone(),
            library_footprint,
            placement,
            library,
            links,
            pins,
        })
    }

    /// What is known about it, as it was typed.
    pub(crate) fn fields(&self) -> Fields {
        self.fields.iter().cloned().collect()
    }

    /// What it is in a simulation, as it was typed.
    pub(crate) fn spice(&self, texts: &Texts) -> Spice {
        spice::read(&mut self.spice.read(texts))
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Answer {
        let mut answer = Answer::Open;
        let (ok, cancel, draw) = popup(ctx, "symbol details", |ui| {
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            ui.set_width(room.x.min(520.0));
            ui.heading(&self.title);
            if let Some(variant) = &self.variant {
                ui.weak(texts.variants.shown.replace("{name}", variant));
            }
            ScrollArea::vertical()
                .max_height(room.y.min(640.0) - 90.0)
                .show(ui, |ui| {
                    self.facts(ui, texts, &mut answer);
                    ui.add_space(8.0);
                    ui.strong(&texts.spice.title);
                    self.spice.show(ui, self.id);
                    self.pin_table(ui, texts);
                });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            let buttons = &texts.buttons;
            ui.horizontal(|ui| {
                let ok = ui.button(&buttons.ok).clicked();
                let cancel = ui.button(&buttons.cancel).clicked();
                ui.separator();
                let draw = Button::new(&texts.menu.edit_symbol);
                let draw = ui.add_enabled(self.lib.is_some(), draw).clicked();
                (ok, cancel, draw)
            })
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
        } else if draw {
            Answer::Draw
        } else if ok || enter {
            Answer::Change
        } else {
            Answer::Open
        }
    }

    fn facts(&mut self, ui: &mut egui::Ui, texts: &Texts, answer: &mut Answer) {
        let (words, fitted) = (&texts.parts, &texts.variants.fitted);
        let (texts, titles) = (&texts.details, &texts.properties);
        Grid::new("facts")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                let hint = self.library_footprint.as_deref().unwrap_or_default();
                for (name, text, hint) in [
                    (&titles.reference, &mut self.reference, ""),
                    (&titles.value, &mut self.value, ""),
                    (&titles.footprint, &mut self.footprint, hint),
                ] {
                    let title = ui.label(name);
                    let field = TextEdit::singleline(text).hint_text(hint);
                    ui.add(field.desired_width(f32::INFINITY))
                        .labelled_by(title.id);
                    ui.end_row();
                }
                ui.label("");
                ui.checkbox(&mut self.is_fitted, fitted);
                ui.end_row();
                for (name, text) in &mut self.fields {
                    let title = ui.label(&*name);
                    ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY))
                        .labelled_by(title.id);
                    ui.end_row();
                }
                self.ask_for_field(ui, words);
                ui.end_row();
                for (name, value) in &self.placement {
                    fact(ui, name, value);
                }
                let lib = self.lib.as_deref().unwrap_or(&texts.no_library_symbol);
                fact(ui, &texts.library_symbol, lib);
                if let Some(footprint) = &self.library_footprint {
                    fact(ui, &texts.library_footprint, footprint);
                }
                for (name, value) in &self.library {
                    fact(ui, name, value);
                }
                for (kind, text, target) in &self.links {
                    ui.label(kind);
                    if ui.link(text).clicked() {
                        *answer = Answer::OpenLink(target.clone());
                    }
                    ui.end_row();
                }
            });
    }

    /// Lets one more thing be said about it.
    fn ask_for_field(&mut self, ui: &mut egui::Ui, words: &PartTexts) {
        let title = ui.label(&words.new_column).id;
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(&mut self.new_field).desired_width(160.0);
            let field = ui.add(field).labelled_by(title);
            let name = self.new_field.trim();
            let is_new = !self.fields.iter().any(|(own, _)| own == name);
            let is_possible = is_new && is_field_name(name);
            let add = ui.add_enabled(is_possible, Button::new(&words.add));
            // Enter is for this field then, and not for the whole popup.
            let enter = || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if add.clicked() || (is_possible && field.lost_focus() && enter()) {
                self.fields.push((name.to_string(), String::new()));
                self.new_field.clear();
            }
        });
    }

    fn pin_table(&self, ui: &mut egui::Ui, texts: &Texts) {
        let texts = &texts.details;
        ui.add_space(8.0);
        if self.pins.is_empty() {
            ui.weak(&texts.no_pins);
            return;
        }
        let count = self.pins.len().to_string();
        ui.strong(texts.pins.replace("{count}", &count));
        Grid::new("pins")
            .num_columns(4)
            .striped(true)
            .spacing([24.0, 4.0])
            .show(ui, |ui| {
                for title in [&texts.number, &texts.name, &texts.kind, &texts.net] {
                    ui.weak(title);
                }
                ui.end_row();
                for pin in &self.pins {
                    ui.label(&pin.number);
                    ui.label(&pin.name);
                    ui.label(&pin.kind);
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

/// What is known about a part: who makes it, how it is ordered and all else.
fn fields_of(editor: &Editor, id: Id) -> Vec<(String, String)> {
    let texts = editor.texts_of(id).unwrap_or_default();
    let mut others = texts.fields;
    let first = [MAKER, PART_NUMBER].map(|name| {
        let text = others.remove(name).unwrap_or_default();
        (name.to_string(), text)
    });
    first.into_iter().chain(others).collect()
}

/// The numbers of the pins of a part that have a no-connect mark on the shown
/// sheet.
fn marked_pins(editor: &Editor, symbol: Id, info: &SymbolInfo) -> HashSet<String> {
    let marks: HashSet<(i64, i64)> = (editor.page().no_connects.values())
        .map(|mark| (mark.at.x, mark.at.y))
        .collect();
    let units = editor.parts();
    let units = units.filter(|(id, _)| editor.whole_symbol(*id) == symbol);
    let pins = units.flat_map(|(_, part)| {
        let pins = info.pins_of(part.unit.as_deref());
        pins.map(move |pin| (part.place(pin.at), pin))
    });
    let marked = pins.filter(|(end, _)| end.is_some_and(|end| marks.contains(&(end.x, end.y))));
    marked.map(|(_, pin)| pin.number.clone()).collect()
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

pub(crate) fn type_name(kind: PinKind, texts: &PinTypes) -> &str {
    match kind {
        PinKind::Passive => &texts.passive,
        PinKind::Input => &texts.input,
        PinKind::Output => &texts.output,
        PinKind::Bidirectional => &texts.bidirectional,
        PinKind::PowerIn => &texts.power_input,
        PinKind::PowerOut => &texts.power_output,
        PinKind::OpenDrain => &texts.open_drain,
        PinKind::TriState => &texts.tri_state,
        PinKind::Unconnected => &texts.unconnected,
    }
}
