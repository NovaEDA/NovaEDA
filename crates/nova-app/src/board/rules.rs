//! The page for a rule that is for some of the copper, and the list of the
//! rules that count for what is selected.

use std::collections::BTreeSet;

use eframe::egui::{self, CollapsingHeader, Grid, Response, ScrollArea, TextEdit};
use nova_core::units::format_mm;
use nova_core::{CustomRule, Kind, Layer, Quantity, Span, Which};
use nova_layout::{By, Demand, Explained};

use super::BoardPage;
use super::fields::layer_name;
use crate::app::NovaApp;
use crate::language::Texts;
use crate::panels::read_length;

/// How wide the fields for the names are.
const NAMES: f32 = 230.0;

/// How wide the fields for the lengths are.
const LENGTH: f32 = 90.0;

/// A rule as it is typed.
#[derive(Debug)]
pub(super) struct RuleForm {
    name: String,
    one: WhichForm,
    other: WhichForm,
    layers: BTreeSet<Layer>,
    /// The least, the usual and the most of every quantity.
    values: [[String; 3]; Quantity::ALL.len()],
}

/// What a rule is for, as it is typed.
#[derive(Debug)]
struct WhichForm {
    kinds: BTreeSet<Kind>,
    /// The names of nets, pairs, classes, parts and areas, with commas between
    /// them.
    names: [String; 5],
}

impl WhichForm {
    fn new(which: &Which) -> Self {
        let names = [
            &which.nets,
            &which.pairs,
            &which.classes,
            &which.parts,
            &which.areas,
        ];
        WhichForm {
            kinds: which.kinds.clone(),
            names: names.map(|names| names.join(", ")),
        }
    }

    fn read(&self) -> Which {
        let [nets, pairs, classes, parts, areas] = self.names.each_ref().map(|names| {
            let names = names.split(',').map(str::trim);
            let names = names.filter(|name| !name.is_empty());
            names.map(String::from).collect()
        });
        Which {
            kinds: self.kinds.clone(),
            nets,
            pairs,
            classes,
            parts,
            areas,
        }
    }
}

impl RuleForm {
    pub(super) fn new(rule: &CustomRule) -> Self {
        let values = Quantity::ALL.map(|quantity| {
            let span = rule.values.get(&quantity).copied().unwrap_or_default();
            let lengths = [span.least, span.usual, span.most];
            lengths.map(|length| length.map(format_mm).unwrap_or_default())
        });
        RuleForm {
            name: rule.name.clone(),
            one: WhichForm::new(&rule.one),
            other: WhichForm::new(&rule.other),
            layers: rule.layers.clone(),
            values,
        }
    }

    /// What it is called.
    pub(super) fn name(&self) -> &str {
        self.name.trim()
    }

    pub(super) fn read(&self, texts: &Texts) -> Result<CustomRule, String> {
        let words = &texts.rules;
        let mut rule = CustomRule {
            name: self.name().to_string(),
            one: self.one.read(),
            other: self.other.read(),
            layers: self.layers.clone(),
            ..CustomRule::default()
        };
        for (quantity, lengths) in Quantity::ALL.into_iter().zip(&self.values) {
            let read = |text: &String, is_least: bool| {
                if text.trim().is_empty() {
                    return Ok(None);
                }
                match read_length(text.trim(), texts)? {
                    length if length > 0 || (is_least && length == 0) => Ok(Some(length)),
                    _ if is_least => Err(texts.values.no_gap.clone()),
                    _ => Err(texts.values.no_size.clone()),
                }
            };
            let [least, usual, most] = lengths;
            let span = Span {
                least: read(least, true)?,
                usual: read(usual, false)?,
                most: read(most, false)?,
            };
            if !span.is_in_order() {
                let name = quantity_name(quantity, texts);
                return Err(words.not_in_order.replace("{name}", name));
            }
            rule.set(quantity, span);
        }
        match rule.values.is_empty() {
            true => Err(words.no_length.clone()),
            false => Ok(rule),
        }
    }

    /// Shows the fields. Returns whether something was typed.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, texts: &Texts, layers: &[Layer]) -> bool {
        let area = ScrollArea::vertical().id_salt("rule").auto_shrink(false);
        area.show(ui, |ui| {
            let mut fields = Fields {
                texts,
                typed: false,
            };
            fields.which(ui, self);
            ui.separator();
            fields.layers(ui, &mut self.layers, layers);
            ui.separator();
            fields.lengths(ui, &mut self.values);
            fields.typed
        })
        .inner
    }
}

/// The fields of a rule while they are shown.
struct Fields<'t> {
    texts: &'t Texts,
    /// Whether something was typed or clicked in one of them.
    typed: bool,
}

impl Fields<'_> {
    /// Calls a field what its row and its column say together.
    fn named(&mut self, field: Response, row: &str, column: &str) {
        self.typed |= field.changed();
        let name = (self.texts.rules.in_column)
            .replace("{row}", row)
            .replace("{column}", column);
        (field.ctx).accesskit_node_builder(field.id, |node| node.set_label(name));
    }

    /// What the rule is for on the left, and what it is measured to on the
    /// right.
    fn which(&mut self, ui: &mut egui::Ui, form: &mut RuleForm) {
        let words = &self.texts.rules;
        Grid::new("which").num_columns(3).show(ui, |ui| {
            let title = ui.label(&self.texts.setup.name).id;
            let name = field(ui, &mut form.name, "", NAMES).labelled_by(title);
            self.typed |= name.changed();
            ui.end_row();
            ui.label("");
            ui.strong(&words.one);
            ui.strong(&words.other);
            ui.end_row();
            ui.label(&words.kinds);
            let columns = [&words.one, &words.other];
            for (which, column) in [&mut form.one, &mut form.other].into_iter().zip(columns) {
                Grid::new(column).num_columns(3).show(ui, |ui| {
                    for (number, kind) in Kind::ALL.into_iter().enumerate() {
                        let mut is_in = which.kinds.contains(&kind);
                        let name = kind_name(kind, self.texts);
                        let field = ui.checkbox(&mut is_in, name);
                        if field.changed() {
                            match is_in {
                                true => which.kinds.insert(kind),
                                false => which.kinds.remove(&kind),
                            };
                        }
                        self.named(field, name, column);
                        if number % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
            }
            ui.end_row();
            let rows = [
                &self.texts.setup.nets,
                &words.pairs,
                &words.classes,
                &words.parts,
                &words.areas,
            ];
            for (number, row) in rows.into_iter().enumerate() {
                ui.label(row);
                for (which, column) in [&mut form.one, &mut form.other].into_iter().zip(columns) {
                    let field = field(ui, &mut which.names[number], &words.all, NAMES);
                    self.named(field.on_hover_text(&words.names_hint), row, column);
                }
                ui.end_row();
            }
        });
    }

    /// The layers of the board. The rule is for all of them if none is given.
    fn layers(&mut self, ui: &mut egui::Ui, given: &mut BTreeSet<Layer>, layers: &[Layer]) {
        ui.horizontal_wrapped(|ui| {
            ui.label(&self.texts.rules.layers);
            for layer in layers {
                let mut is_in = given.contains(layer);
                let name = layer_name(*layer, &self.texts.board);
                let field = ui.checkbox(&mut is_in, &name);
                if field.changed() {
                    self.typed = true;
                    match is_in {
                        true => given.insert(*layer),
                        false => given.remove(layer),
                    };
                }
                let name = self.texts.board.on_layer.replace("{name}", &name);
                (field.ctx).accesskit_node_builder(field.id, |node| node.set_label(name));
            }
        });
    }

    fn lengths(&mut self, ui: &mut egui::Ui, values: &mut [[String; 3]]) {
        let words = &self.texts.rules;
        let columns = [&words.least, &words.usual, &words.most];
        Grid::new("lengths").num_columns(4).show(ui, |ui| {
            ui.label("");
            for column in columns {
                ui.strong(column);
            }
            ui.end_row();
            for (quantity, lengths) in Quantity::ALL.into_iter().zip(values) {
                let row = quantity_name(quantity, self.texts);
                ui.label(row);
                let is_there = |number: usize| quantity.has()[number];
                for (number, length) in lengths.iter_mut().enumerate() {
                    if is_there(number) {
                        let field = field(ui, length, "", LENGTH);
                        self.named(field, row, columns[number]);
                    }
                }
                ui.end_row();
            }
        });
    }
}

/// A field for a line of text, as wide as this in every column of a grid.
fn field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let height = ui.spacing().interact_size.y;
    ui.add_sized([width, height], TextEdit::singleline(text).hint_text(hint))
}

fn quantity_name(quantity: Quantity, texts: &Texts) -> &str {
    let words = &texts.setup;
    match quantity {
        Quantity::Clearance => &words.clearance,
        Quantity::Width => &words.width,
        Quantity::Via => &words.via,
        Quantity::Drill => &words.drill,
        Quantity::Ring => &words.ring,
        Quantity::HoleGap => &words.hole_gap,
        Quantity::HoleClearance => &words.hole_clearance,
        Quantity::EdgeClearance => &words.edge_clearance,
        Quantity::PairGap => &words.pair_gap,
        Quantity::Uncoupled => &texts.rules.uncoupled,
        Quantity::Length => &texts.rules.length,
        Quantity::Skew => &texts.rules.skew,
        Quantity::Spread => &texts.rules.spread,
    }
}

fn kind_name(kind: Kind, texts: &Texts) -> &str {
    match kind {
        Kind::Track => &texts.board.track,
        Kind::Via => &texts.board.via,
        Kind::Pad => &texts.footprint.pad,
        Kind::Zone => &texts.board.zone,
        Kind::Drawing => &texts.rules.drawing,
        Kind::Hole => &texts.footprint.hole,
    }
}

/// The rules that count for what is selected, and what they are about.
#[derive(Debug, PartialEq)]
pub(super) struct Counting {
    /// The state of the design it was looked up in.
    revision: u64,
    selected: Vec<nova_layout::BoardItem>,
    all: Vec<Explained>,
}

impl NovaApp {
    /// Lists the rules that count for one thing, or between two.
    pub(super) fn counting_rules(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let BoardPage {
            editor, counting, ..
        } = page;
        let selection = editor.selection();
        if !(1..=2).contains(&selection.len()) {
            return;
        }
        let texts = &self.texts;
        ui.add_space(4.0);
        CollapsingHeader::new(&texts.rules.counting).show(ui, |ui| {
            let is_known = counting.as_ref().is_some_and(|known| {
                known.revision == editor.revision() && known.selected.iter().eq(selection)
            });
            if !is_known {
                let selected: Vec<_> = selection.iter().copied().collect();
                let (project, scene) = (document.editor.project(), editor.scene());
                *counting = Some(Counting {
                    revision: editor.revision(),
                    all: scene.explain(project, selected[0], selected.get(1).copied()),
                    selected,
                });
            }
            let all = counting.as_ref().map_or(&[][..], |counting| &counting.all);
            if all.is_empty() {
                ui.weak(&texts.rules.nothing);
            }
            let is_pair = selection.len() == 2;
            for one in all {
                ui.label(quantity_name(one.quantity, texts));
                ui.indent(one.quantity, |ui| {
                    let mut text = demand_text(one.quantity, &one.demand, texts);
                    if let Some(is) = one.is.filter(|_| is_pair) {
                        let is = texts.rules.it_is.replace("{length}", &format_mm(is.max(0)));
                        text = format!("{text}, {is}");
                    }
                    match is_kept(one) {
                        true => ui.label(text),
                        false => ui.colored_label(ui.visuals().error_fg_color, text),
                    };
                    ui.weak(match &one.by {
                        By::Rule(name) => texts.rules.by_rule.replace("{name}", name),
                        By::Class(name) => texts.rules.by_class.replace("{name}", name),
                        By::Defaults => texts.setup.defaults.clone(),
                        By::Limits => texts.rules.by_limits.clone(),
                    });
                });
            }
        });
    }
}

/// Whether something is as it is wanted, as far as that is known.
fn is_kept(one: &Explained) -> bool {
    let most = one.demand.most.unwrap_or(i64::MAX);
    one.is.is_none_or(|is| {
        // What touches is wrong even if nothing is wanted.
        (is > 0 || !one.quantity.is_between()) && (one.demand.least..=most).contains(&is)
    })
}

/// Such as `0.1mm to 0.5mm, usually 0.2mm`.
fn demand_text(quantity: Quantity, demand: &Demand, texts: &Texts) -> String {
    let words = &texts.rules;
    let least = format_mm(demand.least);
    let [has_least, has_usual, _] = quantity.has();
    let span = match demand.most {
        Some(most) if !has_least => words.at_most.replace("{most}", &format_mm(most)),
        Some(most) => (words.from_to)
            .replace("{least}", &least)
            .replace("{most}", &format_mm(most)),
        None => words.at_least.replace("{least}", &least),
    };
    if !has_usual {
        return span;
    }
    let usual = words.usually.replace("{length}", &format_mm(demand.usual));
    format!("{span}, {usual}")
}
