//! The popup that asks how a net is to be drawn on the board.

use std::sync::Arc;

use eframe::egui::{self, Key, ScrollArea, TextEdit};
use nova_core::Rules;

use crate::app::{Dialog, NovaApp};
use crate::language::Texts;
use crate::popup::popup;

/// The class that a net gets, as far as it was chosen.
#[derive(Debug)]
pub(crate) struct Classing {
    net: String,
    /// The names of the classes that there are.
    classes: Vec<String>,
    chosen: Chosen,
    /// What a new class is called.
    name: String,
    error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    None,
    /// The place in the list of classes.
    Class(usize),
    New,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Classed {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The net gets the class that is chosen.
    So,
}

impl Classing {
    fn new(net: String, rules: &Rules) -> Self {
        let classes: Vec<String> = (rules.classes.iter())
            .map(|class| class.name.clone())
            .collect();
        let known = rules.class_of(&net);
        let known = known.and_then(|known| classes.iter().position(|name| *name == known.name));
        Classing {
            net,
            chosen: known.map_or(Chosen::None, Chosen::Class),
            classes,
            name: String::new(),
            error: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Classed {
        let words = &texts.net;
        let shown = popup(ctx, "net class", |ui| {
            ui.set_width(300.0);
            ui.heading(words.class_of.replace("{name}", &self.net));
            ui.add_space(4.0);
            ui.radio_value(&mut self.chosen, Chosen::None, &words.no_class);
            ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for (number, name) in self.classes.iter().enumerate() {
                    ui.radio_value(&mut self.chosen, Chosen::Class(number), name);
                }
            });
            ui.horizontal(|ui| {
                let title = ui.radio_value(&mut self.chosen, Chosen::New, &words.new_class);
                let field = TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY);
                let field = ui.add(field).labelled_by(title.id);
                if title.clicked() {
                    field.request_focus();
                }
                if field.changed() {
                    self.chosen = Chosen::New;
                }
            });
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
            Classed::Nothing
        } else if so || ctx.input(|i| i.key_pressed(Key::Enter)) {
            Classed::So
        } else {
            Classed::Open
        }
    }

    /// The name of the class that is chosen, if one is.
    fn class(&self, texts: &Texts) -> Result<Option<String>, String> {
        let name = match self.chosen {
            Chosen::None => return Ok(None),
            Chosen::Class(number) => self.classes[number].clone(),
            Chosen::New => self.name.trim().to_string(),
        };
        match (name.is_empty(), self.chosen) {
            (true, _) => Err(texts.setup.no_name.clone()),
            (false, Chosen::New) if self.classes.contains(&name) => {
                Err(texts.setup.taken.replace("{name}", &name))
            }
            _ => Ok(Some(name)),
        }
    }
}

impl NovaApp {
    /// Asks for the class of a net.
    pub(crate) fn ask_for_class(&mut self, net: Option<String>) {
        let Some(document) = &self.document else {
            return;
        };
        let Some(net) = net else {
            self.here.message = self.texts.net.no_net.clone();
            return;
        };
        let rules = &document.editor.project().board.rules;
        self.here.dialog = Some(Dialog::NetClass(Classing::new(net, rules)));
    }

    /// Shows the popup that asks for it, and does what was chosen.
    pub(super) fn class_dialog(&mut self, ctx: &egui::Context, mut asking: Classing) {
        let texts = Arc::clone(&self.texts);
        match asking.show(ctx, &texts) {
            Classed::Open => {}
            Classed::Nothing => return,
            Classed::So => match self.put_in_class(&asking) {
                Ok(()) => return,
                Err(error) => asking.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::NetClass(asking));
    }

    fn put_in_class(&mut self, asking: &Classing) -> Result<(), String> {
        let class = asking.class(&self.texts)?;
        let Some(document) = &mut self.document else {
            return Ok(());
        };
        let (editor, net) = (&mut document.editor, &asking.net);
        let done = editor.set_net_class(net, class.as_deref());
        done.map_err(|error| error.to_string())?;
        // Its name can be one of many that a class has.
        let rules = &editor.project().board.rules;
        if let (None, Some(still)) = (class, rules.class_of(net)) {
            let still = self.texts.net.still_in.replace("{class}", &still.name);
            self.here.message = still.replace("{name}", net);
        }
        Ok(())
    }
}
