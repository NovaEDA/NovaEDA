//! The popup in which a symbol is chosen: a search, the libraries and a
//! picture of the symbol.

use std::collections::HashSet;

use eframe::egui::collapsing_header::paint_default_icon;
use eframe::egui::{self, Align, Button, Color32, Key, Layout, RichText, ScrollArea, Sense, Vec2};
use nova_core::{Libraries, PlacedSymbol, Point, SymbolInfo, SymbolLibrary};
use nova_schematic::{Drawing, symbol_items};

use crate::canvas::{View, is_double_click, paint_drawing};
use crate::language::Texts;

/// How much further in the contents of a group are.
const INDENT: f32 = 14.0;

/// A symbol that can be placed.
#[derive(Debug)]
pub(crate) struct Choice {
    /// What a placed symbol calls it, such as `std/Passive/R`.
    lib: String,
    /// The library and the groups it is in, joined by `/`.
    group: String,
    name: String,
    /// The name in lower case.
    lower_name: String,
    /// Lower-case text that a search looks through.
    search: String,
}

/// Every symbol of the libraries, in their order.
pub(crate) fn catalog(libraries: &Libraries) -> Vec<Choice> {
    let modules = libraries.modules.modules.iter();
    let modules = modules.map(|module| (&module.name, &module.symbols));
    let symbols = libraries.symbols.iter();
    (symbols.map(|library| (&library.name, library)))
        .chain(modules)
        .flat_map(|(name, library)| choices(name, library))
        .collect()
}

fn choices(library: &str, symbols: &SymbolLibrary) -> Vec<Choice> {
    (symbols.resolve_all().into_iter())
        .map(|(path, info)| {
            let lib = format!("{library}/{path}");
            let (group, name) = lib.rsplit_once('/').unwrap_or(("", &lib));
            let about = info.about.as_deref().unwrap_or_default();
            Choice {
                group: group.to_string(),
                name: name.to_string(),
                lower_name: name.to_lowercase(),
                search: format!("{lib} {about} {}", info.tags.join(" ")).to_lowercase(),
                lib,
            }
        })
        .collect()
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// A library or a group, by its whole name.
    Group(String),
    /// A symbol, by its place in the catalog.
    Symbol(usize),
}

/// What the popup shows.
#[derive(Debug)]
pub(crate) struct Chooser {
    search: String,
    rows: Vec<Row>,
    folded: HashSet<String>,
    chosen: Option<String>,
    /// Whether to put the cursor into the search when it is there.
    focus: bool,
    /// Whether to scroll to the chosen symbol.
    reveal: bool,
}

/// How choosing went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Chosen {
    /// The popup stays.
    Open,
    /// It was closed without a symbol.
    Nothing,
    /// This symbol is to be placed.
    Symbol(String),
    /// This symbol is to be drawn.
    Draw(String),
    /// A new symbol is to be made.
    New,
}

impl Chooser {
    /// Opens with every symbol listed, and `chosen` marked.
    pub(crate) fn new(catalog: &[Choice], chosen: Option<String>) -> Self {
        let mut chooser = Chooser {
            search: String::new(),
            rows: Vec::new(),
            folded: HashSet::new(),
            reveal: chosen.is_some(),
            chosen,
            focus: true,
        };
        chooser.list(catalog);
        chooser
    }

    /// Lists the symbols in their groups, or what the search finds with the
    /// best names first.
    fn list(&mut self, catalog: &[Choice]) {
        self.rows.clear();
        let wanted = self.search.to_lowercase();
        let words: Vec<&str> = wanted.split_whitespace().collect();
        if !words.is_empty() {
            let mut found: Vec<usize> = (0..catalog.len())
                .filter(|&at| words.iter().all(|word| catalog[at].search.contains(word)))
                .collect();
            found.sort_by_key(|&at| rank(&catalog[at].lower_name, &words));
            self.rows.extend(found.into_iter().map(Row::Symbol));
            return;
        }
        let mut last = "";
        for (at, choice) in catalog.iter().enumerate() {
            if choice.group != last {
                // Every group that begins here, the outer ones first.
                let ends = (choice.group.match_indices('/').map(|(end, _)| end))
                    .chain([choice.group.len()]);
                for group in ends.map(|end| &choice.group[..end]) {
                    let begun = last
                        .strip_prefix(group)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
                    if !begun && !self.is_inside_folded(group) {
                        self.rows.push(Row::Group(group.to_string()));
                    }
                }
                last = &choice.group;
            }
            if !self.folded.contains(&choice.group) && !self.is_inside_folded(&choice.group) {
                self.rows.push(Row::Symbol(at));
            }
        }
    }

    /// Whether a group around this one is folded.
    fn is_inside_folded(&self, group: &str) -> bool {
        (group.match_indices('/')).any(|(end, _)| self.folded.contains(&group[..end]))
    }

    /// Where the chosen symbol is in the list.
    fn position(&self, catalog: &[Choice]) -> Option<usize> {
        let chosen = self.chosen.as_deref()?;
        (self.rows.iter())
            .position(|row| matches!(row, Row::Symbol(at) if catalog[*at].lib == chosen))
    }

    /// Chooses the next symbol of the list, or the one before.
    fn step(&mut self, catalog: &[Choice], back: bool) {
        let symbol = |row: &Row| match row {
            Row::Symbol(at) => Some(catalog[*at].lib.clone()),
            Row::Group(_) => None,
        };
        let position = self.position(catalog);
        let next = match (back, position) {
            (false, Some(at)) => self.rows[at + 1..].iter().find_map(symbol),
            (true, Some(at)) => self.rows[..at].iter().rev().find_map(symbol),
            (_, None) => self.rows.iter().find_map(symbol),
        };
        if next.is_some() {
            self.chosen = next;
            self.reveal = true;
        }
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        texts: &Texts,
        catalog: &[Choice],
        libraries: &Libraries,
    ) -> Chosen {
        let mut taken = false;
        let (mut draw, mut new) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("choose symbol"));
        let shown = modal.show(ctx, |ui| {
            // As large as is useful, but never larger than the window.
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            let size = Vec2::new(room.x.min(720.0), room.y.min(480.0));
            ui.set_width(size.x);
            ui.heading(&texts.symbols.title);
            self.search_field(ui, texts, catalog);
            // Of a set size, with the line between the columns: a popup that
            // grew with what is in it would move from under the pointer.
            let height = size.y - 100.0;
            let column = Layout::top_down(Align::Min);
            let columns = Layout::left_to_right(Align::Min);
            ui.allocate_ui_with_layout(Vec2::new(size.x, height), columns, |ui| {
                let list = Vec2::new(size.x * 0.42, height);
                ui.allocate_ui_with_layout(list, column, |ui| {
                    ui.set_min_size(list);
                    ui.set_max_size(list);
                    taken = self.list_ui(ui, texts, catalog);
                });
                ui.separator();
                let picture = Vec2::new(ui.available_width(), height);
                ui.allocate_ui_with_layout(picture, column, |ui| {
                    ui.set_min_size(picture);
                    ui.set_max_size(picture);
                    self.picture(ui, texts, libraries);
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let place = Button::new(&texts.buttons.place);
                taken |= ui.add_enabled(self.chosen.is_some(), place).clicked();
                let cancel = ui.button(&texts.buttons.cancel).clicked();
                ui.separator();
                let edit = Button::new(&texts.menu.edit_symbol);
                draw = ui.add_enabled(self.chosen.is_some(), edit).clicked();
                new = ui.button(&texts.menu.new_symbol).clicked();
                cancel
            })
            .inner
        });
        if shown.inner || shown.should_close() {
            return Chosen::Nothing;
        }
        match &self.chosen {
            _ if new => Chosen::New,
            Some(lib) if draw => Chosen::Draw(lib.clone()),
            Some(lib) if taken || ctx.input(|i| i.key_pressed(Key::Enter)) => {
                Chosen::Symbol(lib.clone())
            }
            _ => Chosen::Open,
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, texts: &Texts, catalog: &[Choice]) {
        let field = egui::TextEdit::singleline(&mut self.search).hint_text(&texts.symbols.search);
        let field = ui.add(field.desired_width(f32::INFINITY));
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        if field.changed() {
            self.list(catalog);
            // The best that was found; without a search, what was chosen stays.
            if !self.search.trim().is_empty() {
                self.chosen = None;
                self.step(catalog, false);
            }
            self.reveal = true;
        }
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if up || down {
            self.step(catalog, up);
        }
    }

    /// Returns whether a symbol was double-clicked.
    fn list_ui(&mut self, ui: &mut egui::Ui, texts: &Texts, catalog: &[Choice]) -> bool {
        if self.rows.is_empty() {
            ui.weak(&texts.symbols.nothing);
            return false;
        }
        let height = ui.spacing().interact_size.y;
        let mut area = ScrollArea::vertical().id_salt("symbols").auto_shrink(false);
        if std::mem::take(&mut self.reveal)
            && let Some(position) = self.position(catalog)
        {
            let row = height + ui.spacing().item_spacing.y;
            let middle = position as f32 * row - (ui.available_height() - row) / 2.0;
            area = area.vertical_scroll_offset(middle.max(0.0));
        }
        let searching = !self.search.trim().is_empty();
        let mut clicked = None;
        let mut taken = false;
        // Only the rows in sight are made: a library can have thousands.
        area.show_rows(ui, height, self.rows.len(), |ui, rows| {
            for at in rows {
                let row = &self.rows[at];
                // Named by its place, so that scrolling does not mix them up.
                ui.push_id(at, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(height);
                        let (response, is_symbol) = match row {
                            Row::Group(group) => {
                                ui.add_space(INDENT * group.matches('/').count() as f32);
                                let open = !self.folded.contains(group);
                                (group_ui(ui, group, open), false)
                            }
                            Row::Symbol(at) => {
                                let choice = &catalog[*at];
                                if !searching {
                                    let depth = choice.group.matches('/').count() + 1;
                                    ui.add_space(INDENT * depth as f32);
                                }
                                let selected = self.chosen.as_ref() == Some(&choice.lib);
                                let name = Button::selectable(selected, &choice.name);
                                let response = ui.add(name.truncate());
                                if searching {
                                    ui.weak(&choice.group);
                                }
                                (response, true)
                            }
                        };
                        if response.clicked() {
                            clicked = Some(row.clone());
                        }
                        taken |= is_symbol && is_double_click(&response);
                    })
                });
            }
        });
        match clicked {
            Some(Row::Symbol(at)) => self.chosen = Some(catalog[at].lib.clone()),
            Some(Row::Group(group)) => {
                if !self.folded.remove(&group) {
                    self.folded.insert(group);
                }
                self.list(catalog);
            }
            None => {}
        }
        taken
    }

    /// What the chosen symbol looks like and is for.
    fn picture(&self, ui: &mut egui::Ui, texts: &Texts, libraries: &Libraries) {
        let size = Vec2::new(ui.available_width(), ui.available_height() - 96.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::WHITE);
        let Some(lib) = &self.chosen else {
            return;
        };
        let Some(info) = libraries.symbol(lib) else {
            return;
        };
        let drawing = drawing_of(lib, &info);
        let view = View::fitting(rect, drawing.bounds());
        paint_drawing(&painter, &view, &drawing);
        ui.strong(lib);
        let area = ScrollArea::vertical().id_salt("about").auto_shrink(false);
        area.show(ui, |ui| {
            if let Some(about) = &info.about {
                ui.label(about);
            }
            if !info.tags.is_empty() {
                ui.weak(info.tags.join(", "));
            }
            if let Some(footprint) = &info.footprint {
                ui.weak(texts.symbols.footprint.replace("{name}", footprint));
            }
        });
    }
}

/// The heading of a library or a group, which folds it.
fn group_ui(ui: &mut egui::Ui, group: &str, open: bool) -> egui::Response {
    let (_, arrow) = ui.allocate_exact_size(Vec2::splat(INDENT), Sense::click());
    // Drawn, as not every font has arrows.
    paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &arrow);
    let name = group.rsplit('/').next().unwrap_or(group);
    let name = Button::new(RichText::new(name).strong()).frame(false);
    arrow | ui.add(name.truncate())
}

/// How well a name fits the search: the same, its start, a part of it, or
/// found by something else.
fn rank(name: &str, words: &[&str]) -> u8 {
    (words.iter())
        .map(|word| match name.find(word) {
            Some(0) if name.len() == word.len() => 0,
            Some(0) => 1,
            Some(_) => 2,
            None => 3,
        })
        .min()
        .unwrap_or(3)
}

/// The symbol as it would be placed.
fn drawing_of(lib: &str, info: &SymbolInfo) -> Drawing {
    let symbol = PlacedSymbol {
        lib: Some(lib.to_string()),
        reference: format!("{}?", info.prefix.as_deref().unwrap_or("U")),
        value: info.name.clone(),
        footprint: None,
        at: Point::default(),
        turn: 0,
        flip: false,
    };
    let mut items = Vec::new();
    symbol_items(Some(info), &symbol, None, &mut items);
    Drawing { items }
}
