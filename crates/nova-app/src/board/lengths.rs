//! How long the nets of the board are, and how tracks are bent to make them
//! longer.

use std::sync::Arc;

use eframe::egui::{self, Button, RichText, ScrollArea, TextEdit};
use nova_core::Project;
use nova_core::units::format_mm;
use nova_layout::{BoardEditor, BoardTool, NetRow, Standing, Tuning};

use super::check::{ERROR, WARNING};
use crate::app::{Action, NovaApp};
use crate::keys::Deed;
use crate::language::Texts;
use crate::panels::read_length;

/// All nets with how long they are.
#[derive(Debug)]
pub(super) struct Lengths {
    /// The state of the design that they are of.
    revision: u64,
    rows: Vec<NetRow>,
    /// Whether those are listed that no rule is for.
    has_all: bool,
}

impl Lengths {
    fn new(editor: &BoardEditor, project: &Project) -> Self {
        let rows = editor.scene().net_rows(project);
        Lengths {
            revision: editor.revision(),
            // Without a rule there would be nothing to see.
            has_all: rows.iter().all(|row| row.goal.is_none()),
            rows,
        }
    }

    /// Measures again if the design is another one now.
    fn follow(&mut self, editor: &BoardEditor, project: &Project) {
        if self.revision != editor.revision() {
            let has_all = self.has_all;
            *self = Lengths::new(editor, project);
            self.has_all |= has_all;
        }
    }
}

/// How tracks are bent, as it was typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Typed {
    target: String,
    height: String,
    gap: String,
    is_one_sided: bool,
    is_alone: bool,
}

impl Typed {
    /// What it says. A length that cannot be read is as if there was none.
    pub(super) fn read(&self, texts: &Texts) -> Tuning {
        let length = |text: &str| {
            let length = read_length(text.trim(), texts).ok();
            length.filter(|length| *length > 0)
        };
        Tuning {
            target: length(&self.target),
            height: length(&self.height).unwrap_or(Tuning::default().height),
            gap: length(&self.gap),
            is_one_sided: self.is_one_sided,
            is_alone: self.is_alone,
        }
    }
}

/// A length for reading, without single nanometers.
fn shown(length: i64) -> String {
    format_mm((length + 500).div_euclid(1_000) * 1_000)
}

/// Such as `CLK: 40mm of 50mm`.
fn line_of(row: &NetRow, texts: &Texts) -> String {
    let words = &texts.lengths;
    let target = row.goal.and_then(|goal| goal.target.or(goal.most));
    let line = match target {
        Some(target) => words.row.replace("{target}", &shown(target)),
        None => words.free.clone(),
    };
    let line = line
        .replace("{net}", &row.net)
        .replace("{length}", &shown(row.length.total()));
    match row.is_open {
        true => format!("{line} {}", words.open),
        false => line,
    }
}

/// What more there is to say about a net.
fn details_of(row: &NetRow, texts: &Texts) -> String {
    let words = &texts.lengths;
    let mut lines = vec![
        words
            .parts
            .replace("{tracks}", &shown(row.length.tracks))
            .replace("{vias}", &shown(row.length.vias)),
    ];
    let goal = row.goal.unwrap_or_default();
    lines.extend(
        goal.least
            .map(|least| words.at_least.replace("{length}", &shown(least))),
    );
    lines.extend(
        goal.most
            .map(|most| words.at_most.replace("{length}", &shown(most))),
    );
    match row.standing() {
        Standing::Fine => {}
        Standing::Short(by) => lines.push(words.short.replace("{length}", &shown(by))),
        Standing::Long(by) => lines.push(words.long.replace("{length}", &shown(by))),
    }
    lines.join("\n")
}

impl NovaApp {
    /// Lists how long the nets are, or does not any more.
    pub(super) fn list_lengths(&mut self) {
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let project = document.editor.project();
        page.editor.follow(project, document.editor.revision());
        page.lengths = match page.lengths {
            Some(_) => None,
            None => Some(Lengths::new(&page.editor, project)),
        };
    }

    /// How long the nets are, once that was asked for. A click on one shows it
    /// apart from the others.
    pub(super) fn length_list(&mut self, ui: &mut egui::Ui) {
        let texts = Arc::clone(&self.texts);
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let Some(lengths) = &mut page.lengths else {
            return;
        };
        lengths.follow(&page.editor, document.editor.project());
        let words = &texts.lengths;
        let mut picked: Option<Option<String>> = None;
        egui::CollapsingHeader::new(&words.title)
            .id_salt("lengths")
            .default_open(true)
            .show(ui, |ui| {
                ui.checkbox(&mut lengths.has_all, &words.all);
                let rows = lengths.rows.iter();
                let rows = rows.filter(|row| lengths.has_all || row.goal.is_some());
                let rows: Vec<&NetRow> = rows.collect();
                if rows.is_empty() {
                    ui.weak(&words.none);
                }
                ScrollArea::vertical()
                    .id_salt("length-list")
                    .max_height(240.0)
                    .show_rows(ui, 18.0, rows.len(), |ui, seen| {
                        for row in &rows[seen] {
                            let is_seen = page.editor.highlight() == Some(&*row.net);
                            let mut text = RichText::new(line_of(row, &texts));
                            let color = match row.standing() {
                                Standing::Fine => None,
                                // It can still become longer.
                                Standing::Short(_) if row.is_open => Some(WARNING),
                                _ => Some(ERROR),
                            };
                            if let Some(color) = color.filter(|_| !is_seen) {
                                text = text.color(color);
                            }
                            let line = Button::selectable(is_seen, text).truncate();
                            let line = ui.add(line).on_hover_text(details_of(row, &texts));
                            if line.clicked() {
                                picked = Some((!is_seen).then(|| row.net.clone()));
                            }
                        }
                    });
            });
        ui.separator();
        if let Some(net) = picked {
            page.editor.set_highlight(net);
        }
    }

    /// How tracks are bent by the tool in hand.
    pub(super) fn choose_bends(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = self.board_page() else {
            return;
        };
        let (texts, words) = (&self.texts, &self.texts.lengths);
        let mut typed = page.typed.clone();
        let height = format_mm(Tuning::default().height);
        for (name, text, hint) in [
            (&words.target, &mut typed.target, &*texts.board.by_rules),
            (&words.height, &mut typed.height, &*height),
            (&words.gap, &mut typed.gap, &*words.twice),
        ] {
            let title = ui.label(name).id;
            let is_wrong = !text.trim().is_empty() && read_length(text.trim(), texts).is_err();
            let mut field = TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(f32::INFINITY);
            if is_wrong {
                field = field.text_color(ERROR);
            }
            ui.add(field).labelled_by(title);
        }
        let keys = self.settings.keys.text(ui.ctx(), Deed::Bend);
        ui.checkbox(&mut typed.is_one_sided, &words.one_side)
            .on_hover_text(words.other_side.replace("{key}", &keys));
        ui.checkbox(&mut typed.is_alone, &words.alone)
            .on_hover_text(&words.alone_hint);
        if typed != page.typed {
            actions.push(Action::BendAs(typed));
        }
    }

    /// Bends tracks in another way from now on.
    pub(super) fn bend_as(&mut self, typed: &Typed) {
        let Some(page) = &mut self.board else {
            return;
        };
        page.typed = typed.clone();
        page.last.how = typed.read(&self.texts);
        if let BoardTool::Tune { from, .. } = page.editor.tool() {
            let from = *from;
            page.editor.set_tool(BoardTool::Tune {
                how: page.last.how,
                from,
            });
        }
    }
}
