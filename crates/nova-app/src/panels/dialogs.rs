//! The windows that are in the way until answered.

use std::sync::Arc;

use eframe::egui::{self, ScrollArea};
use nova_schematic::Tool;

use crate::app::{Action, Dialog, NovaApp};
use crate::board::{Fabricated, Printed, SetUp, Shaped, Updated, ask_for_body};
use crate::chooser::{Chooser, Chosen, Purpose, Stock};
use crate::details::{Answer, Details};
use crate::footprint::Made;
use crate::language::Texts;

use super::{BlockAsked, Changed, Listed, Named, Repeated, Target, Targeted};
use crate::popup::popup;
use crate::symbol::Typed;

impl NovaApp {
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        // Taken out, and put back if it stays open.
        let Some(dialog) = self.here.dialog.take() else {
            return;
        };
        let texts = Arc::clone(&self.texts);
        match dialog {
            Dialog::Error(error) => {
                if !is_read(ctx, &texts, None, &error) {
                    self.here.dialog = Some(Dialog::Error(error));
                }
            }
            Dialog::Notes(notes) => {
                if !is_read(ctx, &texts, Some(&texts.files.left_out), &notes) {
                    self.here.dialog = Some(Dialog::Notes(notes));
                }
            }
            Dialog::Unsaved(action) => self.ask_to_save(ctx, action),
            Dialog::Lost => self.ask_about_lost(ctx, &texts),
            Dialog::Symbol(details) => self.details_dialog(ctx, &texts, details),
            Dialog::Choose(chooser) => self.chooser_dialog(ctx, &texts, chooser),
            Dialog::Target(target) => self.target_dialog(ctx, &texts, target),
            Dialog::Update(mut updating) => {
                let Some(document) = &self.document else {
                    return;
                };
                match updating.show(ctx, &texts, document.editor.project()) {
                    Updated::Open => self.here.dialog = Some(Dialog::Update(updating)),
                    Updated::Nothing => {}
                    Updated::So => self.update_board(*updating),
                }
            }
            Dialog::Setup(mut setup) => {
                let Some(document) = &self.document else {
                    return;
                };
                match setup.show(ctx, &texts, &document.editor.project().board) {
                    SetUp::Open => self.here.dialog = Some(Dialog::Setup(setup)),
                    SetUp::Nothing => {}
                    SetUp::So => self.set_up(*setup),
                }
            }
            Dialog::Fabrication(mut asking) => match asking.show(ctx, &texts) {
                Fabricated::Open => self.here.dialog = Some(Dialog::Fabrication(asking)),
                answer => self.fabricate(asking, answer),
            },
            Dialog::Paper(mut printing) => match printing.show(ctx, &texts) {
                Printed::Open => self.here.dialog = Some(Dialog::Paper(printing)),
                answer => self.print_board(printing, answer),
            },
            Dialog::Body(mut options) => match ask_for_body(ctx, &texts, &mut options) {
                Shaped::Open => self.here.dialog = Some(Dialog::Body(options)),
                answer => self.write_body(options, answer),
            },
            Dialog::Left(notes) => {
                if !is_read(ctx, &texts, Some(&texts.body.left_out), &notes) {
                    self.here.dialog = Some(Dialog::Left(notes));
                }
            }
            Dialog::Sheet(mut naming) => match naming.show(ctx, &texts) {
                Named::Open => self.here.dialog = Some(Dialog::Sheet(naming)),
                Named::Nothing => {}
                Named::So => {
                    if let Err(error) = self.name_sheet(&naming) {
                        naming.error = Some(error);
                        self.here.dialog = Some(Dialog::Sheet(naming));
                    }
                }
            },
            Dialog::Block(mut asking) => match asking.show(ctx, &texts) {
                BlockAsked::Open => self.here.dialog = Some(Dialog::Block(asking)),
                BlockAsked::Nothing => {}
                BlockAsked::So => {
                    if let Err(error) = self.draw_block(&asking) {
                        asking.error = Some(error);
                        self.here.dialog = Some(Dialog::Block(asking));
                    }
                }
            },
            Dialog::Pins(mut table) => match table.show(ctx, &texts) {
                Typed::Open => self.here.dialog = Some(Dialog::Pins(table)),
                Typed::Nothing => {}
                Typed::So => {
                    if let Err(error) = self.set_pins(&table) {
                        table.error = Some(error);
                        self.here.dialog = Some(Dialog::Pins(table));
                    }
                }
            },
            Dialog::Make(mut making) => match making.show(ctx, &texts, &self.settings.colors) {
                Made::Open => self.here.dialog = Some(Dialog::Make(making)),
                Made::Nothing => {}
                Made::So => {
                    if let Err(error) = self.make_footprint(&making) {
                        making.error = Some(error);
                        self.here.dialog = Some(Dialog::Make(making));
                    }
                }
            },
            Dialog::Variants(mut listing) => match listing.show(ctx, &texts) {
                Listed::Open => self.here.dialog = Some(Dialog::Variants(listing)),
                Listed::Nothing => {}
                Listed::So => {
                    if let Err(error) = self.set_variants(&listing) {
                        listing.error = Some(error);
                        self.here.dialog = Some(Dialog::Variants(listing));
                    }
                }
            },
            Dialog::Parts(table) => self.parts_dialog(ctx, table),
            Dialog::Bom(billing) => self.bom_dialog(ctx, &texts, billing),
            Dialog::Settings(mut changing) => match changing.show(ctx, &texts) {
                Changed::Open => self.here.dialog = Some(Dialog::Settings(changing)),
                Changed::Nothing => {}
                Changed::So => self.change_settings(changing.settings),
            },
            Dialog::Leads(leading) => self.leads_dialog(ctx, leading),
            Dialog::Heading(papering) => self.heading_dialog(ctx, papering),
            Dialog::Artwork(bringing) => self.artwork_dialog(ctx, bringing),
            Dialog::Piece(adding) => self.piece_dialog(ctx, adding),
            Dialog::NetClass(asking) => self.class_dialog(ctx, asking),
            Dialog::Numbering(asking) => self.numbering_dialog(ctx, asking),
            Dialog::Repeat(mut repeat) => match repeat.show(ctx, &texts) {
                Repeated::Open => self.here.dialog = Some(Dialog::Repeat(repeat)),
                Repeated::Nothing => {}
                Repeated::So => {
                    if let Err(error) = self.repeat_selected(&repeat) {
                        repeat.error = Some(error);
                        self.here.dialog = Some(Dialog::Repeat(repeat));
                    }
                }
            },
        }
    }

    /// Shows everything about a symbol, and changes it as answered.
    fn details_dialog(&mut self, ctx: &egui::Context, texts: &Texts, mut details: Box<Details>) {
        let answer = details.show(ctx, texts);
        let draws = answer == Answer::Draw;
        let done = match answer {
            Answer::Open => Ok(false),
            Answer::Cancel => Ok(true),
            Answer::OpenLink(target) => {
                let lib = details.lib.as_deref().unwrap_or_default();
                self.open_link(lib, &target, ctx).map(|()| false)
            }
            Answer::Change | Answer::Draw => self.editor_mut().map_or(Ok(true), |editor| {
                let (id, footprint) = (details.id, Some(details.footprint.clone()));
                editor
                    .set_properties(id, &details.reference, &details.value, footprint)
                    .and_then(|()| editor.set_fitted([id], details.is_fitted))
                    .and_then(|()| editor.set_spice(id, details.spice(texts)))
                    .and_then(|()| editor.set_fields(id, details.fields()))
                    .map(|()| true)
                    .map_err(|error| error.to_string())
            }),
        };
        match done {
            Ok(true) => {
                if let Some(lib) = details.lib.filter(|_| draws) {
                    self.edit_symbol(&lib);
                }
                return;
            }
            Ok(false) => {}
            Err(error) => details.error = Some(error),
        }
        self.here.dialog = Some(Dialog::Symbol(details));
    }

    /// Lets something of a library be chosen, and does what it is chosen for.
    fn chooser_dialog(&mut self, ctx: &egui::Context, texts: &Texts, mut chooser: Chooser) {
        let Some(document) = &self.document else {
            return;
        };
        let libraries = &document.editor.project().libraries;
        let purpose = chooser.purpose();
        let of_footprints = purpose.is_of_footprints();
        let colors = &self.settings.colors;
        let stock = Stock::new(libraries, self.standard.shelf());
        match chooser.show(ctx, texts, &stock, colors) {
            Chosen::Open => self.here.dialog = Some(Dialog::Choose(chooser)),
            Chosen::Nothing => {}
            Chosen::This(name) if purpose == Purpose::TakeFootprint => {
                if self.bring_footprint(&name) {
                    self.take_footprint(&name);
                }
            }
            Chosen::This(lib) if purpose == Purpose::TakeSymbol => {
                if self.bring_symbol(&lib) {
                    self.take_symbol(&lib);
                }
            }
            Chosen::New if of_footprints => self.ask_for_new_footprint(),
            Chosen::This(name) | Chosen::Draw(name) if of_footprints => {
                if !self.is_fixed(&name) && self.bring_footprint(&name) {
                    self.edit_footprint(&name);
                }
            }
            Chosen::This(lib) => {
                if !self.bring_symbol(&lib) {
                    return;
                }
                self.last_symbol = Some(lib.clone());
                let tool = Tool::Place {
                    lib,
                    turn: 0,
                    flip: false,
                };
                self.perform(Action::Tool(tool), ctx);
            }
            Chosen::Draw(lib) => {
                if !self.is_fixed(&lib) && self.bring_symbol(&lib) {
                    self.edit_symbol(&lib);
                }
            }
            Chosen::New => self.ask_for_new_symbol(),
        }
    }

    /// Asks where a symbol or a footprint that is drawn goes.
    fn target_dialog(&mut self, ctx: &egui::Context, texts: &Texts, mut target: Target) {
        let Some(document) = &self.document else {
            return;
        };
        let libraries = &document.editor.project().libraries.symbols;
        let libraries: Vec<_> = (document.symbol_libraries())
            .filter_map(|name| libraries.iter().find(|library| library.name == name))
            .collect();
        match target.show(ctx, texts, &libraries) {
            Targeted::Open => {}
            Targeted::Nothing => return,
            Targeted::There => match self.go_to_target(&target) {
                Ok(()) => return,
                Err(error) => target.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Target(target));
    }

    fn ask_to_save(&mut self, ctx: &egui::Context, action: Action) {
        // What is in the place of the sheet first, then the design.
        let of_page = self.is_page_changed();
        let name = match &self.here.page {
            Some(page) if of_page => page.name(),
            _ => (self.document.as_ref()).map_or(String::new(), |d| d.name().to_string()),
        };
        let question = self.texts.files.save_changes.replace("{name}", &name);
        let buttons = &self.texts.buttons;
        let shown = popup(ctx, "unsaved", |ui| {
            ui.label(question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let save = ui.button(&buttons.save).clicked();
                let discard = ui.button(&buttons.discard).clicked();
                let cancel = ui.button(&buttons.cancel).clicked();
                (save, discard, cancel)
            })
            .inner
        });
        let (save, discard, cancel) = shown.inner;
        if of_page && (discard || (save && self.save_page())) {
            if discard {
                self.leave_page();
            }
            self.request(action, ctx);
        } else if !of_page && (discard || (save && self.save())) {
            self.perform(action, ctx);
        } else if !save && !cancel && !shown.should_close() {
            self.here.dialog = Some(Dialog::Unsaved(action));
        }
    }
}

/// Shows a message. Returns whether the user closed it.
fn is_read(ctx: &egui::Context, texts: &Texts, heading: Option<&str>, message: &str) -> bool {
    let shown = popup(ctx, "message", |ui| {
        ui.set_max_width(480.0);
        if let Some(heading) = heading {
            ui.heading(heading);
            ui.add_space(4.0);
        }
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.label(message);
        });
        ui.button(&texts.buttons.close).clicked()
    });
    shown.inner || shown.should_close()
}
