//! The variants of a design: which one is shown, the popup that lists them,
//! and what is different in them.

use std::rc::Rc;

use eframe::egui::{self, Checkbox, ComboBox, Grid, Key, Response, ScrollArea, TextEdit, Vec2};
use nova_core::{Id, Variant};

use super::inspector::turned_arrow;
use crate::app::{Action, Dialog, NovaApp};
use crate::chooser::{Chooser, Purpose};
use crate::language::Texts;

/// How wide the fields for the names and for the descriptions are.
const WIDTHS: [f32; 2] = [140.0, 250.0];

/// The variants while they are listed in a popup.
#[derive(Debug)]
pub(crate) struct Listing {
    /// Each with the name of the one it is made from.
    rows: Vec<(Variant, Option<String>)>,
    /// Why they cannot be like this.
    pub error: Option<String>,
    /// The row to put the cursor into when it is there.
    focus: Option<usize>,
}

/// How changing them went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Listed {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// They are to be like this.
    So,
}

/// What is to be done with a row.
enum Asked {
    Copy,
    Swap(usize),
    Remove,
}

impl Listing {
    fn new(variants: &[Variant]) -> Self {
        let rows = variants.iter();
        Listing {
            rows: rows
                .map(|variant| (variant.clone(), Some(variant.name.clone())))
                .collect(),
            error: None,
            focus: None,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Listed {
        let words = &texts.variants;
        let modal = egui::Modal::new(egui::Id::unique("variants"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(600.0);
            ui.heading(words.ask.trim_end_matches('…'));
            ui.weak(&words.about);
            ui.add_space(4.0);
            let list = ScrollArea::vertical().max_height(360.0);
            list.show(ui, |ui| self.table(ui, texts));
            if ui.button(&words.add).clicked() {
                self.insert(self.rows.len(), Variant::default(), None);
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let is_so = ui.button(&texts.buttons.ok).clicked();
                (is_so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        let (is_so, cancel) = shown.inner;
        if cancel || pressed(Key::Escape) {
            Listed::Nothing
        } else if is_so || pressed(Key::Enter) {
            Listed::So
        } else {
            Listed::Open
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.variants;
        if self.rows.is_empty() {
            return;
        }
        let mut asked = None;
        let count = self.rows.len();
        let focus = self.focus.take();
        let grid = Grid::new("variants").num_columns(6).min_col_width(0.0);
        grid.show(ui, |ui| {
            let titles = [&texts.properties.name, &texts.details.description];
            for title in titles {
                ui.weak(title);
            }
            ui.end_row();
            for (number, (variant, _)) in self.rows.iter_mut().enumerate() {
                let height = ui.spacing().interact_size.y;
                let fields = [&mut variant.name, &mut variant.about];
                for (column, text) in fields.into_iter().enumerate() {
                    let field = TextEdit::singleline(text);
                    let field = ui.add_sized(Vec2::new(WIDTHS[column], height), field);
                    if column == 0 && focus == Some(number) {
                        field.request_focus();
                        field.scroll_to_me(None);
                    }
                    call(&field, &format!("{} {}", titles[column], number + 1));
                }
                let name = match variant.name.trim() {
                    "" => &texts.setup.unnamed,
                    name => name,
                };
                let up = words.up.replace("{name}", name);
                let down = words.down.replace("{name}", name);
                for (title, way, is_possible) in [
                    (up, Vec2::UP, number > 0),
                    (down, Vec2::DOWN, number + 1 < count),
                ] {
                    let arrow = ui.add_enabled_ui(is_possible, |ui| turned_arrow(ui, &title, way));
                    if arrow.inner.clicked() {
                        let other = if way == Vec2::UP {
                            number - 1
                        } else {
                            number + 1
                        };
                        asked = Some((number, Asked::Swap(other)));
                    }
                }
                for (title, about, what) in [
                    (&texts.menu.copy, &words.copy, Asked::Copy),
                    (&texts.symbol.remove, &words.remove, Asked::Remove),
                ] {
                    let button = ui.button(title);
                    call(&button, &about.replace("{name}", name));
                    if button.clicked() {
                        asked = Some((number, what));
                    }
                }
                ui.end_row();
            }
        });
        match asked {
            Some((number, Asked::Copy)) => {
                let (variant, from) = self.rows[number].clone();
                let copy = Variant {
                    name: words.copied.replace("{name}", &variant.name),
                    ..variant
                };
                self.insert(number + 1, copy, from);
            }
            Some((number, Asked::Swap(other))) => self.rows.swap(number, other),
            Some((number, Asked::Remove)) => {
                self.rows.remove(number);
            }
            None => {}
        }
    }

    fn insert(&mut self, number: usize, variant: Variant, from: Option<String>) {
        self.rows.insert(number, (variant, from));
        self.focus = Some(number);
    }

    /// The variants as they were typed.
    fn read(&self) -> Vec<(Variant, Option<String>)> {
        let rows = self.rows.iter().map(|(variant, from)| {
            let variant = Variant {
                name: variant.name.trim().to_string(),
                about: variant.about.trim().to_string(),
            };
            (variant, from.clone())
        });
        rows.collect()
    }
}

/// Gives something a name for who does not see where it is.
fn call(widget: &Response, name: &str) {
    let context = &widget.ctx;
    context.accesskit_node_builder(widget.id, |node| node.set_label(name));
}

impl NovaApp {
    /// Does what is about the variants. Returns whether it was that.
    pub(crate) fn perform_on_variants(&mut self, action: &Action) -> bool {
        match action {
            Action::SetVariant(name) => {
                // What was typed is for the one that was shown.
                self.commit_fields();
                if let Some(editor) = self.editor_mut() {
                    editor.set_variant(name.as_deref());
                }
            }
            Action::ListVariants => {
                self.commit_fields();
                if let Some(editor) = self.editor() {
                    let listing = Listing::new(&editor.project().schematic.variants);
                    self.dialog = Some(Dialog::Variants(listing));
                }
            }
            Action::SetFitted(is_fitted) => {
                self.commit_fields();
                self.edit(|editor| {
                    let ids = editor.selection().clone();
                    editor.set_fitted(ids, *is_fitted)
                });
            }
            Action::PickSymbol => {
                self.commit_fields();
                let Some(editor) = self.editor() else {
                    return true;
                };
                let symbols = &editor.page().symbols;
                let selected = editor.selection().iter();
                let mut selected = selected.filter_map(|id| symbols.get(id));
                let chosen = selected.find_map(|symbol| symbol.lib.clone());
                let catalog = self.symbol_catalog();
                let chooser = Chooser::new(catalog, Purpose::TakeSymbol, chosen);
                self.dialog = Some(Dialog::Choose(chooser));
            }
            _ => return false,
        }
        true
    }

    /// Gives the design the variants that are in the popup.
    pub(crate) fn set_variants(&mut self, listing: &Listing) -> Result<(), String> {
        let Some(editor) = self.editor_mut() else {
            return Ok(());
        };
        (editor.set_variants(&listing.read())).map_err(|error| error.to_string())
    }

    /// Uses the symbol of a library for every selected one.
    pub(crate) fn take_symbol(&mut self, lib: &str) {
        self.edit(|editor| {
            let ids = editor.selection().clone();
            editor.set_symbol(ids, lib)
        });
    }

    /// Chooses which variant is shown, if the design has any.
    pub(crate) fn choose_variant(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let variants = &editor.project().schematic.variants;
        if variants.is_empty() {
            return;
        }
        let words = &self.texts.variants;
        let shown = editor.variant();
        ui.separator();
        let title = ui.label(&words.variant).id;
        ComboBox::from_id_salt("variant")
            .selected_text(shown.unwrap_or(&words.none))
            .show_ui(ui, |ui| {
                let mut line = |name: Option<&str>, about: &str| {
                    let line = ui.selectable_label(name == shown, name.unwrap_or(&words.none));
                    let line = match about {
                        "" => line,
                        about => line.on_hover_text(about),
                    };
                    if line.clicked() && name != shown {
                        actions.push(Action::SetVariant(name.map(str::to_string)));
                    }
                };
                line(None, "");
                for variant in variants {
                    line(Some(&variant.name), &variant.about);
                }
            })
            .response
            .labelled_by(title);
    }

    /// Whether each selected symbol or block is put on the board.
    fn selected_fitted(&self) -> Vec<bool> {
        let Some(editor) = self.editor() else {
            return Vec::new();
        };
        let ids = editor.selection().iter();
        ids.filter_map(|id| is_fitted(editor, *id)).collect()
    }

    /// Says whether what is selected is put on the board, and lets it be
    /// changed.
    pub(super) fn fitted_box(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let fitted = self.selected_fitted();
        if fitted.is_empty() {
            return;
        }
        let mut are_all = fitted.iter().all(|is_fitted| *is_fitted);
        let is_mixed = !are_all && fitted.contains(&true);
        let field = Checkbox::new(&mut are_all, &self.texts.variants.fitted);
        if ui.add(field.indeterminate(is_mixed)).changed() {
            actions.push(Action::SetFitted(are_all));
        }
    }

    /// The lines of a menu that put what is selected on the board or not.
    pub(super) fn fitted_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Rc::clone(&self.texts);
        let fitted = self.selected_fitted();
        for (is_fitted, name) in [
            (true, &texts.variants.leave_out),
            (false, &texts.variants.fit),
        ] {
            if fitted.contains(&is_fitted) {
                self.entry(ui, actions, name, Action::SetFitted(!is_fitted));
            }
        }
    }
}

/// Whether a symbol or a block is put on the board in the variant that is
/// shown, or `None` for something else.
pub(crate) fn is_fitted(editor: &nova_schematic::Editor, id: Id) -> Option<bool> {
    let schematic = &editor.project().schematic;
    let symbol = schematic.symbols.get(&id).map(|symbol| &symbol.build);
    let build = symbol.or_else(|| schematic.blocks.get(&id).map(|block| &block.build))?;
    Some(!build.is_left_out_in(editor.variant()))
}
