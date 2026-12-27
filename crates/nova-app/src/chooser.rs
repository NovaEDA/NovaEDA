//! The popup in which a symbol or a footprint is chosen: a search, the
//! libraries and a picture.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::collapsing_header::paint_default_icon;
use eframe::egui::{self, Align, Button, Key, Label, Layout, RichText, ScrollArea, Sense, Vec2};
use nova_core::reference::natural_cmp;
use nova_core::{Footprint, Libraries, PlacedSymbol, SymbolInfo, SymbolLibrary};
use nova_layout::{Place, area_of, footprint_marks, packages};
use nova_parser::parser::project::Library;
use nova_parser::parser::shelf::Shelf;
use nova_schematic::{Drawing, GRID, symbol_items};

use crate::canvas::{BOARD, Colors, View, is_double_click, paint_drawing, paint_marks};
use crate::footprint::UNIT;
use crate::language::Texts;
use crate::popup::popup;

/// How much further in the contents of a group are.
const INDENT: f32 = 14.0;

/// A symbol or a footprint that can be chosen.
#[derive(Debug)]
pub(crate) struct Choice {
    /// What a placed symbol calls it, such as `std/Passive/R` or `R_0603`.
    lib: String,
    /// The library and the groups it is in, joined by `/`. A footprint is in
    /// none.
    group: String,
    name: String,
    /// The name in lower case.
    lower_name: String,
    /// Lower-case text that a search looks through.
    search: String,
    origin: Origin,
}

/// Where something that can be chosen is. What a search finds is in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Project,
    /// The standard library, from which it can be taken.
    Standard,
    /// It comes with the program.
    BuiltIn,
}

impl Choice {
    fn new(lib: String, group: String, name: String, about: &str) -> Self {
        Choice {
            lower_name: name.to_lowercase(),
            search: format!("{lib} {about}").to_lowercase(),
            lib,
            group,
            name,
            origin: Origin::Project,
        }
    }

    /// The same as a part of the standard library, in one of its folders, which
    /// can be looked for as well.
    fn standard(mut self, place: &str) -> Self {
        self.origin = Origin::Standard;
        self.search = format!("{} {}", self.search, place.to_lowercase());
        self
    }
}

/// Every symbol: those of the standard library in the folders of their files,
/// under a heading, and those of the project in their order.
pub(crate) fn symbol_choices(
    libraries: &Libraries,
    shelf: Option<&Shelf>,
    heading: &str,
) -> Arc<[Choice]> {
    let modules = libraries.modules.modules.iter();
    let modules = modules.map(|module| (&module.name, &module.symbols));
    let symbols = libraries.symbols.iter();
    let known: Vec<Choice> = (symbols.map(|library| (&library.name, library)))
        .chain(modules)
        .flat_map(|(name, library)| choices(name, library, name))
        .collect();
    let names: HashSet<&str> = known.iter().map(|choice| choice.lib.as_str()).collect();

    let mut standard = Vec::new();
    for (place, file) in shelf.iter().flat_map(|shelf| shelf.files()) {
        let folder = join(heading, &place);
        let mut add = |found: Vec<Choice>| {
            let new = found.into_iter();
            let new = new.filter(|choice| !names.contains(choice.lib.as_str()));
            standard.extend(new.map(|choice| choice.standard(&place)));
        };
        match &file.library {
            Library::Symbols(library) => {
                // Named by the file, so that it is one with the folder beside
                // it that has its modules.
                let stem = file.path.file_stem().unwrap_or_default();
                let group = join(&folder, &stem.to_string_lossy());
                add(choices(&library.name, library, &group));
            }
            Library::Modules(modules) => {
                for module in modules {
                    let mut found = choices(&module.name, &module.symbols, "");
                    if let [only] = found.as_mut_slice() {
                        // The groups in it would say nothing more.
                        only.group.clone_from(&folder);
                        only.name.clone_from(&module.name);
                        only.lower_name = module.name.to_lowercase();
                    } else {
                        for choice in &mut found {
                            choice.name = join(&choice.group, &choice.name);
                            choice.lower_name = choice.name.to_lowercase();
                            choice.group = join(&folder, &module.name);
                        }
                    }
                    add(found);
                }
            }
            Library::Footprint(_) => {}
        }
    }
    drop(names);
    sort_by_folder(&mut standard);
    standard.into_iter().chain(known).collect()
}

/// The symbols of a library, in their groups inside of `group`.
fn choices(library: &str, symbols: &SymbolLibrary, group: &str) -> Vec<Choice> {
    (symbols.resolve_all().into_iter())
        .map(|(path, info)| {
            let (inner, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let about = info.about.as_deref().unwrap_or_default();
            let about = format!("{about} {}", info.tags.join(" "));
            let lib = format!("{library}/{path}");
            Choice::new(lib, join(group, inner), name.to_string(), &about)
        })
        .collect()
}

/// Every footprint by its name: those of the project, those of the standard
/// library in the folders of their files, and those that come with the
/// program.
pub(crate) fn footprint_choices(
    libraries: &Libraries,
    shelf: Option<&Shelf>,
    texts: &Texts,
) -> Arc<[Choice]> {
    let choice = |footprint: &Footprint, group: &str| {
        let name = &footprint.name;
        let about = footprint.about.as_deref().unwrap_or_default();
        Choice::new(name.clone(), group.to_string(), name.clone(), about)
    };
    let known = libraries.all_footprints();
    let mut choices: Vec<Choice> = known.map(|footprint| choice(footprint, "")).collect();
    choices.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    let mut names: HashSet<String> = choices.iter().map(|choice| choice.name.clone()).collect();

    let mut standard = Vec::new();
    for (place, file) in shelf.iter().flat_map(|shelf| shelf.files()) {
        let folder = join(&texts.symbols.standard, &place);
        let mut add = |footprint: &Footprint| {
            if names.insert(footprint.name.clone()) {
                standard.push(choice(footprint, &folder).standard(&place));
            }
        };
        match &file.library {
            Library::Footprint(footprint) => add(footprint),
            Library::Modules(modules) => modules.iter().for_each(|module| add(&module.footprint)),
            Library::Symbols(_) => {}
        }
    }
    sort_by_folder(&mut standard);
    choices.append(&mut standard);

    let others = packages::built_in().iter();
    let others = others.filter(|footprint| !names.contains(&footprint.name));
    choices.extend(others.map(|footprint| Choice {
        origin: Origin::BuiltIn,
        ..choice(footprint, &texts.footprint.built_in)
    }));
    choices.into()
}

/// Two names of groups as one path. Either can be empty.
fn join(group: &str, name: &str) -> String {
    match (group, name) {
        ("", name) => name.to_string(),
        (group, "") => group.to_string(),
        (group, name) => format!("{group}/{name}"),
    }
}

/// Sorts by the folders and then by the names. In each folder, those inside it
/// come first.
fn sort_by_folder(choices: &mut [Choice]) {
    choices.sort_by(|a, b| {
        let (mut ours, mut theirs) = (a.group.split('/'), b.group.split('/'));
        loop {
            match (ours.next(), theirs.next()) {
                (Some(ours), Some(theirs)) if ours == theirs => {}
                (Some(ours), Some(theirs)) => {
                    return natural_cmp(ours, theirs).then_with(|| ours.cmp(theirs));
                }
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => return natural_cmp(&a.name, &b.name),
            }
        }
    });
}

/// What the parts that can be chosen are looked up in: the project, and what it
/// can take.
pub(crate) struct Stock<'a> {
    libraries: &'a Libraries,
    shelf: Option<&'a Shelf>,
}

impl<'a> Stock<'a> {
    pub(crate) fn new(libraries: &'a Libraries, shelf: Option<&'a Shelf>) -> Self {
        Stock { libraries, shelf }
    }

    fn symbol(&self, lib: &str) -> Option<SymbolInfo> {
        (self.libraries.symbol(lib)).or_else(|| self.shelf?.symbol(lib))
    }

    fn footprint(&self, name: &str) -> Option<&Footprint> {
        (self.libraries.footprint(name))
            .or_else(|| self.shelf?.footprint(name))
            .or_else(|| packages::find(name))
    }
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// A library or a group, by its whole name.
    Group(String),
    /// What can be chosen, by its place in the catalog.
    Choice(usize),
}

/// What is done with what is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Purpose {
    /// The symbol is placed.
    Place,
    /// The footprint is opened to draw it.
    DrawFootprint,
    /// The symbol that is drawn, or every selected part, gets the footprint.
    TakeFootprint,
    /// Every selected part is shown by the symbol.
    TakeSymbol,
}

impl Purpose {
    /// Whether it is a footprint that is chosen.
    pub(crate) fn is_of_footprints(self) -> bool {
        matches!(self, Purpose::DrawFootprint | Purpose::TakeFootprint)
    }
}

/// What the popup shows.
#[derive(Debug)]
pub(crate) struct Chooser {
    catalog: Arc<[Choice]>,
    purpose: Purpose,
    search: String,
    rows: Vec<Row>,
    folded: HashSet<String>,
    chosen: Option<String>,
    /// Whether to put the cursor into the search when it is there.
    focus: bool,
    /// Whether to scroll to what is chosen.
    reveal: bool,
}

/// How choosing went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Chosen {
    /// The popup stays.
    Open,
    /// It was closed without a choice.
    Nothing,
    /// This is what was looked for.
    This(String),
    /// This is to be drawn.
    Draw(String),
    /// A new one is to be made.
    New,
}

impl Chooser {
    /// Opens with all of the catalog listed, and `chosen` marked. The standard
    /// library is folded, as it can be far larger than all the rest.
    pub(crate) fn new(catalog: Arc<[Choice]>, purpose: Purpose, chosen: Option<String>) -> Self {
        let mut folded = HashSet::new();
        for choice in &*catalog {
            if choice.origin != Origin::Standard {
                continue;
            }
            for group in with_outer(&choice.group) {
                if !folded.contains(group) {
                    folded.insert(group.to_string());
                }
            }
        }
        if let Some(choice) = (catalog.iter()).find(|choice| Some(&choice.lib) == chosen.as_ref()) {
            for group in with_outer(&choice.group) {
                folded.remove(group);
            }
        }
        let mut chooser = Chooser {
            catalog,
            purpose,
            search: String::new(),
            rows: Vec::new(),
            folded,
            reveal: chosen.is_some(),
            chosen,
            focus: true,
        };
        chooser.list();
        chooser
    }

    pub(crate) fn purpose(&self) -> Purpose {
        self.purpose
    }

    /// Lists all in their groups, or what the search finds with the
    /// best names first.
    fn list(&mut self) {
        let catalog = Arc::clone(&self.catalog);
        self.rows.clear();
        let wanted = self.search.to_lowercase();
        let words: Vec<&str> = wanted.split_whitespace().collect();
        if !words.is_empty() {
            let mut found: Vec<usize> = (0..catalog.len())
                .filter(|&at| words.iter().all(|word| catalog[at].search.contains(word)))
                .collect();
            found.sort_by_key(|&at| {
                let choice = &catalog[at];
                (rank(&choice.lower_name, &words), choice.origin)
            });
            self.rows.extend(found.into_iter().map(Row::Choice));
            return;
        }
        let mut last = "";
        for (at, choice) in catalog.iter().enumerate() {
            if choice.group != last {
                // Every group that begins here, the outer ones first.
                for group in with_outer(&choice.group) {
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
                self.rows.push(Row::Choice(at));
            }
        }
    }

    /// Whether a group around this one is folded.
    fn is_inside_folded(&self, group: &str) -> bool {
        (group.match_indices('/')).any(|(end, _)| self.folded.contains(&group[..end]))
    }

    /// Where what is chosen is in the list.
    fn position(&self) -> Option<usize> {
        let chosen = self.chosen.as_deref()?;
        (self.rows.iter())
            .position(|row| matches!(row, Row::Choice(at) if self.catalog[*at].lib == chosen))
    }

    /// Chooses the next one of the list, or the one before.
    fn step(&mut self, back: bool) {
        let choice = |row: &Row| match row {
            Row::Choice(at) => Some(self.catalog[*at].lib.clone()),
            Row::Group(_) => None,
        };
        let position = self.position();
        let next = match (back, position) {
            (false, Some(at)) => self.rows[at + 1..].iter().find_map(choice),
            (true, Some(at)) => self.rows[..at].iter().rev().find_map(choice),
            (_, None) => self.rows.iter().find_map(choice),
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
        stock: &Stock,
        colors: &Colors,
    ) -> Chosen {
        let (title, take, edit, make) = match self.purpose {
            Purpose::Place => (
                &texts.symbols.title,
                &texts.buttons.place,
                Some(&texts.menu.edit_symbol),
                Some(&texts.menu.new_symbol),
            ),
            Purpose::DrawFootprint => (
                &texts.footprint.choose,
                &texts.buttons.edit,
                None,
                Some(&texts.menu.new_footprint),
            ),
            // Drawing another one would leave what is being drawn.
            Purpose::TakeFootprint => (&texts.footprint.choose, &texts.buttons.choose, None, None),
            Purpose::TakeSymbol => (&texts.symbols.title, &texts.buttons.choose, None, None),
        };
        let mut taken = false;
        let (mut draw, mut new) = (false, false);
        let shown = popup(ctx, "choose symbol", |ui| {
            // As large as is useful, but never larger than the window.
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            let size = Vec2::new(room.x.min(720.0), room.y.min(480.0));
            ui.set_width(size.x);
            ui.heading(title);
            self.search_field(ui, texts);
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
                    taken = self.list_ui(ui, texts);
                });
                ui.separator();
                let picture = Vec2::new(ui.available_width(), height);
                ui.allocate_ui_with_layout(picture, column, |ui| {
                    ui.set_min_size(picture);
                    ui.set_max_size(picture);
                    self.picture(ui, texts, stock, colors);
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let take = Button::new(take);
                taken |= ui.add_enabled(self.chosen.is_some(), take).clicked();
                let cancel = ui.button(&texts.buttons.cancel).clicked();
                if let Some(edit) = edit {
                    ui.separator();
                    let edit = Button::new(edit);
                    draw = ui.add_enabled(self.chosen.is_some(), edit).clicked();
                }
                if let Some(make) = make {
                    ui.separator();
                    new = ui.button(make).clicked();
                }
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
                Chosen::This(lib.clone())
            }
            _ => Chosen::Open,
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let field = egui::TextEdit::singleline(&mut self.search).hint_text(&texts.symbols.search);
        let field = ui.add(field.desired_width(f32::INFINITY));
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        if field.changed() {
            self.list();
            // The best that was found; without a search, what was chosen stays.
            if !self.search.trim().is_empty() {
                self.chosen = None;
                self.step(false);
            }
            self.reveal = true;
        }
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if up || down {
            self.step(up);
        }
    }

    /// Returns whether one was double-clicked.
    fn list_ui(&mut self, ui: &mut egui::Ui, texts: &Texts) -> bool {
        if self.rows.is_empty() {
            ui.weak(&texts.symbols.nothing);
            return false;
        }
        let height = ui.spacing().interact_size.y;
        let mut area = ScrollArea::vertical().id_salt("symbols").auto_shrink(false);
        if std::mem::take(&mut self.reveal)
            && let Some(position) = self.position()
        {
            let row = height + ui.spacing().item_spacing.y;
            let middle = position as f32 * row - (ui.available_height() - row) / 2.0;
            area = area.vertical_scroll_offset(middle.max(0.0));
        }
        let catalog = Arc::clone(&self.catalog);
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
                        let (response, is_choice) = match row {
                            Row::Group(group) => {
                                ui.add_space(INDENT * group.matches('/').count() as f32);
                                let open = !self.folded.contains(group);
                                (group_ui(ui, group, open), false)
                            }
                            Row::Choice(at) => {
                                let choice = &catalog[*at];
                                if !searching {
                                    let depth = choice.group.matches('/').count() + 1;
                                    ui.add_space(INDENT * depth as f32);
                                }
                                let selected = self.chosen.as_ref() == Some(&choice.lib);
                                let name = Button::selectable(selected, &choice.name);
                                let response = ui.add(name.truncate());
                                if searching {
                                    let group = RichText::new(&choice.group).weak();
                                    ui.add(Label::new(group).truncate());
                                }
                                (response, true)
                            }
                        };
                        if response.clicked() {
                            clicked = Some(row.clone());
                        }
                        taken |= is_choice && is_double_click(&response);
                    })
                });
            }
        });
        // Typing goes on in the search.
        self.focus |= clicked.is_some();
        match clicked {
            Some(Row::Choice(at)) => self.chosen = Some(catalog[at].lib.clone()),
            Some(Row::Group(group)) => {
                if !self.folded.remove(&group) {
                    self.folded.insert(group);
                }
                self.list();
            }
            None => {}
        }
        taken
    }

    /// What the chosen one looks like and is for.
    fn picture(&self, ui: &mut egui::Ui, texts: &Texts, stock: &Stock, colors: &Colors) {
        let size = Vec2::new(ui.available_width(), ui.available_height() - 96.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        let of_footprints = self.purpose.is_of_footprints();
        let paper = if of_footprints { BOARD } else { colors.sheet() };
        painter.rect_filled(rect, 4.0, paper);
        let Some(lib) = &self.chosen else {
            return;
        };
        if of_footprints {
            if let Some(footprint) = stock.footprint(lib) {
                let marks = footprint_marks(footprint, &Place::LIBRARY);
                let bounds = area_of(&marks).map(|area| (area.from, area.to));
                let view = View::fitting(rect, bounds, UNIT);
                paint_marks(&painter, &view, &marks, colors);
                ui.strong(lib);
                ui.label(footprint.about.as_deref().unwrap_or_default());
            }
            return;
        }
        let Some(info) = stock.symbol(lib) else {
            return;
        };
        let drawing = drawing_of(lib, &info);
        let view = View::fitting(rect, drawing.bounds(), GRID);
        paint_drawing(&painter, &view, &drawing, colors);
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

/// A group after those that it is in, the outermost first.
fn with_outer(group: &str) -> impl Iterator<Item = &str> {
    let ends = group.match_indices('/').map(|(end, _)| end);
    ends.chain([group.len()]).map(|end| &group[..end])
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

/// The symbol as it would be placed, with its units side by side.
fn drawing_of(lib: &str, info: &SymbolInfo) -> Drawing {
    let mut symbol = PlacedSymbol {
        lib: Some(lib.to_string()),
        reference: format!("{}?", info.prefix.as_deref().unwrap_or("U")),
        value: info.name.clone(),
        ..PlacedSymbol::default()
    };
    let mut all = Drawing::default();
    symbol_items(Some(info), &symbol, None, &mut all.items);
    for unit in info.units.iter().skip(1) {
        symbol.unit = Some(unit.name.clone());
        let mut own = Drawing::default();
        symbol_items(Some(info), &symbol, None, &mut own.items);
        let (Some((_, before)), Some((low, _))) = (all.bounds(), own.bounds()) else {
            continue;
        };
        // Drawn again, right of those before it.
        symbol.at.x = before.x.saturating_sub(low.x).saturating_add(2 * GRID);
        symbol_items(Some(info), &symbol, None, &mut all.items);
        symbol.at.x = 0;
    }
    all
}
