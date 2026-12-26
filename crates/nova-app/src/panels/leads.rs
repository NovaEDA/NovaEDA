//! The popup that asks how the pins of what is selected are led out.

use std::sync::Arc;

use eframe::egui::{self, Key};
use nova_core::LabelKind;
use nova_schematic::{Editor, LeadEnd, Leads};

use super::form::Rows;
use crate::app::{Dialog, NovaApp};
use crate::language::Texts;
use crate::popup::popup;

/// How the pins are to be led out, as far as it was chosen.
#[derive(Debug)]
pub(crate) struct Leading {
    /// How many pins there are.
    pins: usize,
    rows: Rows,
    error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Answer {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The pins are to be led out.
    So,
}

const ENDS: [LeadEnd; 5] = [
    LeadEnd::Label(LabelKind::Signal),
    LeadEnd::Label(LabelKind::Global),
    LeadEnd::Label(LabelKind::Port),
    LeadEnd::Open,
    LeadEnd::NoConnect,
];

impl Leading {
    fn new(editor: &Editor, texts: &Texts) -> Self {
        let words = &texts.leads;
        let mut rows = Rows::default();
        rows.choice(&words.end, &ENDS[0], &ENDS, |end| match end {
            LeadEnd::Label(LabelKind::Global) => &texts.tools.global_label,
            LeadEnd::Label(LabelKind::Port) => &texts.tools.port,
            LeadEnd::Label(_) => &texts.tools.label,
            LeadEnd::Open => &words.open,
            LeadEnd::NoConnect => &texts.tools.no_connect,
        });
        // Labels of one name would join the pins of the parts.
        rows.flag(&words.with_part, !editor.is_one_part_open());
        rows.hinted(&words.length, "", &words.as_needed);
        Leading {
            pins: editor.open_pins(),
            rows,
            error: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Answer {
        let words = &texts.leads;
        let shown = popup(ctx, "leads", |ui| {
            ui.set_width(300.0);
            ui.heading(words.title.trim_end_matches('…'));
            ui.weak(words.pins.replace("{count}", &self.pins.to_string()));
            ui.add_space(4.0);
            self.rows.show(ui, "leads");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&texts.buttons.ok).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (so, cancel) = shown.inner;
        if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            Answer::Nothing
        } else if so || ctx.input(|i| i.key_pressed(Key::Enter)) {
            Answer::So
        } else {
            Answer::Open
        }
    }

    fn read(&self, editor: &Editor, texts: &Texts) -> Result<Leads, String> {
        let mut form = self.rows.read(texts);
        let (end, with_part) = (form.choice(&ENDS), form.flag());
        let length = form.gap_if_given()?;
        Ok(Leads {
            length: length.unwrap_or_else(|| editor.lead_length(with_part)),
            end,
            with_part,
        })
    }
}

impl NovaApp {
    /// Asks how the pins of what is selected are led out.
    pub(crate) fn ask_to_lead_out(&mut self) {
        self.commit_fields();
        let Some(document) = &self.document else {
            return;
        };
        let leading = Leading::new(&document.editor, &self.texts);
        if leading.pins == 0 {
            self.here.message = self.texts.leads.none.clone();
            return;
        }
        self.here.dialog = Some(Dialog::Leads(leading));
    }

    /// Shows the popup that asks for it, and does what was chosen.
    pub(super) fn leads_dialog(&mut self, ctx: &egui::Context, mut leading: Leading) {
        let texts = Arc::clone(&self.texts);
        match leading.show(ctx, &texts) {
            Answer::Open => {}
            Answer::Nothing => return,
            Answer::So => match self.lead_out(&leading) {
                Ok(()) => return,
                Err(error) => leading.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Leads(leading));
    }

    fn lead_out(&mut self, leading: &Leading) -> Result<(), String> {
        let texts = Arc::clone(&self.texts);
        let Some(editor) = self.editor_mut() else {
            return Ok(());
        };
        let leads = leading.read(editor, &texts)?;
        let led = editor.lead_out(leads).map_err(|error| error.to_string())?;
        if led.left > 0 {
            let left = &texts.leads.left;
            self.here.message = left.replace("{count}", &led.left.to_string());
        }
        Ok(())
    }
}
