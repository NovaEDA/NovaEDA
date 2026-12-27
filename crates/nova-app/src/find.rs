//! Finding parts and nets of the design by what is written on them.

use std::cmp::Reverse;
use std::sync::Arc;

use eframe::egui::{self, Align2, Button, Key, RichText, ScrollArea, Vec2};
use nova_core::reference::{natural_cmp, unit_reference};
use nova_core::{Area, Id, Point, Project, nets, whole};
use nova_layout::{BoardEditor, BoardItem};
use nova_schematic::GRID;

use crate::app::NovaApp;
use crate::language::Texts;

/// How much is seen at most around what is gone to, on the sheet and on the
/// board, in nanometers.
const AROUND: [i64; 2] = [100 * GRID, 30_000_000];

/// Something that can be gone to.
#[derive(Debug, Clone, PartialEq)]
enum Place {
    /// A symbol or a unit of the sheet, or a part of the board.
    Part(Id),
    /// A net by its name.
    Net(String),
    /// All that is in a group.
    Group(Vec<Id>),
}

/// One line of the list.
#[derive(Debug)]
struct Hit {
    place: Place,
    title: String,
    about: String,
}

/// What is looked for and what was found.
#[derive(Debug, Default)]
pub(crate) struct Finder {
    search: String,
    hits: Vec<Hit>,
    /// The state of the design that was searched, and whether on the board.
    of: Option<(u64, bool)>,
    /// The one that was gone to last.
    at: Option<usize>,
    /// Whether to put the cursor into the search.
    pub(crate) focus: bool,
}

/// What is asked for in the window with the list.
#[derive(Debug, PartialEq)]
enum Asked {
    Nothing,
    GoTo(usize),
    SelectAll,
    Close,
}

impl Finder {
    /// Looks through the design again.
    fn list(&mut self, project: &Project, board: Option<&BoardEditor>) {
        let wanted = self.search.to_lowercase();
        let words: Vec<&str> = wanted.split_whitespace().collect();
        self.hits.clear();
        self.at = None;
        if words.is_empty() {
            return;
        }
        let mut found: Vec<((u8, Reverse<bool>), Hit)> = Vec::new();
        let mut look = |place: Place, title: &str, about: String| {
            let name = title.to_lowercase();
            let text = format!("{name} {}", about.to_lowercase());
            if !words.iter().all(|word| text.contains(word)) {
                return;
            }
            let rank = match name.find(words[0]) {
                Some(_) if name == wanted.trim() => 0,
                Some(0) => 1,
                Some(_) => 2,
                None => 3,
            };
            let is_part = Reverse(matches!(place, Place::Part(_)));
            let title = title.to_string();
            let hit = Hit {
                place,
                title,
                about,
            };
            found.push(((rank, is_part), hit));
        };
        let groups = match board {
            Some(_) => &project.board.groups,
            None => &project.schematic.groups,
        };
        for group in groups.values() {
            let members = group.members.iter().copied().collect();
            look(Place::Group(members), &group.name, String::new());
        }
        let whole = whole(&project.schematic);
        let symbols = &whole.schematic.symbols;
        let written = |value: &str, more: Option<&str>| {
            let parts = [value, more.unwrap_or_default()];
            let parts = parts.into_iter().filter(|text| !text.is_empty());
            parts.collect::<Vec<_>>().join("  ")
        };
        match board {
            Some(board) => {
                for (id, part) in &project.board.parts {
                    let symbol = part.symbol.and_then(|symbol| symbols.get(&symbol));
                    let value = symbol.map_or("", |symbol| &symbol.value);
                    let about = written(value, part.footprint.as_deref());
                    look(Place::Part(*id), &part.reference, about);
                }
                for net in &board.scene().metal.nets {
                    look(Place::Net(net.clone()), net, String::new());
                }
            }
            None => {
                let schematic = &whole.schematic;
                let own = symbols.iter().map(|(id, symbol)| {
                    let info = symbol.lib.as_deref();
                    let info = info.and_then(|lib| project.libraries.symbol(lib));
                    let unit = symbol.unit.as_deref();
                    let unit = info.as_ref().and_then(|info| info.unit_name(unit));
                    let name = unit_reference(&symbol.reference, unit);
                    (*id, symbol, name, symbol.sheet)
                });
                let further = schematic.units.iter().filter_map(|(id, unit)| {
                    let symbol = symbols.get(&unit.symbol)?;
                    let name = unit_reference(&symbol.reference, Some(&unit.unit));
                    Some((*id, symbol, name, unit.sheet))
                });
                for (id, symbol, name, sheet) in own.chain(further) {
                    let more = symbol.footprint.as_deref().or(symbol.lib.as_deref());
                    let mut about = written(&symbol.value, more);
                    // With only one sheet there is nothing to say.
                    if let Some(sheet) = schematic.sheet(sheet)
                        && schematic.sheets.len() > 1
                    {
                        about = written(&about, Some(sheet.title()));
                    }
                    look(Place::Part(id), &name, about);
                }
                // A pin that is not connected is no net to look for.
                let nets = nets(project).into_iter();
                for net in nets.filter(|net| !net.wires.is_empty() || !net.labels.is_empty()) {
                    look(Place::Net(net.name.clone()), &net.name, String::new());
                }
            }
        }
        found.sort_by(|(a, one), (b, two)| {
            a.cmp(b)
                .then_with(|| natural_cmp(&one.title, &two.title))
                .then_with(|| one.about.cmp(&two.about))
        });
        self.hits = found.into_iter().map(|(_, hit)| hit).collect();
    }

    /// The one after or before the one that was gone to last.
    fn next(&self, back: bool) -> Asked {
        let count = self.hits.len();
        if count == 0 {
            return Asked::Nothing;
        }
        Asked::GoTo(match (self.at, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        })
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> (Asked, bool) {
        let words = &texts.find;
        let (mut asked, mut is_other) = (Asked::Nothing, false);
        let mut is_open = true;
        egui::Window::new(&words.title)
            .open(&mut is_open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_TOP, Vec2::new(-280.0, 64.0))
            .show(ctx, |ui| {
                ui.set_width(300.0);
                let title = ui.label(&words.what).id;
                let field = egui::TextEdit::singleline(&mut self.search);
                let field = field.hint_text(&words.hint).desired_width(f32::INFINITY);
                let field = ui.add(field).labelled_by(title);
                if std::mem::take(&mut self.focus) {
                    field.request_focus();
                }
                is_other = field.changed();
                let pressed = |key| ui.input(|input| input.key_pressed(key));
                if field.lost_focus() && pressed(Key::Enter) {
                    asked = self.next(ui.input(|input| input.modifiers.shift));
                    self.focus = true;
                } else if field.lost_focus() && pressed(Key::Escape) {
                    asked = Asked::Close;
                } else if field.has_focus() && pressed(Key::ArrowDown) {
                    asked = self.next(false);
                } else if field.has_focus() && pressed(Key::ArrowUp) {
                    asked = self.next(true);
                }
                if self.search.trim().is_empty() {
                    return;
                }
                let parts = self.hits.iter();
                let parts = parts.filter(|hit| matches!(hit.place, Place::Part(_)));
                let parts = parts.count();
                ui.horizontal(|ui| {
                    let count = self.hits.len().to_string();
                    ui.weak(words.found.replace("{count}", &count));
                    let all = Button::new(&words.select_all);
                    if ui.add_enabled(parts > 0, all).clicked() {
                        asked = Asked::SelectAll;
                    }
                });
                let list = ScrollArea::vertical().max_height(320.0);
                list.show_rows(ui, 18.0, self.hits.len(), |ui, rows| {
                    ui.set_min_width(ui.available_width());
                    for number in rows {
                        let hit = &self.hits[number];
                        let mut text = egui::text::LayoutJob::default();
                        let style = ui.style();
                        let (font, align) = (egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(&hit.title).append_to(&mut text, style, font.clone(), align);
                        let about = match &hit.place {
                            Place::Part(_) => &hit.about,
                            Place::Net(_) => &words.net,
                            Place::Group(_) => &words.group,
                        };
                        let about = RichText::new(format!("  {about}")).weak();
                        about.append_to(&mut text, style, font, align);
                        let line = Button::selectable(self.at == Some(number), text).truncate();
                        if ui.add(line).clicked() {
                            asked = Asked::GoTo(number);
                        }
                    }
                });
            });
        if !is_open {
            asked = Asked::Close;
        }
        (asked, is_other)
    }
}

impl NovaApp {
    /// Opens the window for finding something, or goes on in it.
    pub(crate) fn ask_to_find(&mut self) {
        let finder = self.here.finder.get_or_insert_default();
        finder.focus = true;
    }

    /// Shows the window for finding something, if it is open.
    pub(crate) fn find(&mut self, ctx: &egui::Context) {
        let is_covered = self.is_covered() || self.here.dialog.is_some() || self.is_waiting();
        let Some(mut finder) = self.here.finder.take() else {
            return;
        };
        if self.document.is_none() {
            return;
        }
        if is_covered {
            self.here.finder = Some(finder);
            return;
        }
        let texts = Arc::clone(&self.texts);
        let (asked, is_other) = finder.show(ctx, &texts);
        if asked == Asked::Close {
            return;
        }
        if let Some(editor) = self.editor() {
            let board = self.board_page().map(|page| page.editor());
            let of = Some((editor.revision(), board.is_some()));
            if is_other || finder.of != of {
                finder.of = of;
                let project = editor.project().in_variant(editor.variant());
                finder.list(&project, board);
                // What was found is seen in the next frame.
                ctx.request_repaint();
            }
        }
        match asked {
            Asked::GoTo(number) => {
                if let Some(hit) = finder.hits.get(number) {
                    self.go_to(&hit.place);
                    finder.at = Some(number);
                }
            }
            Asked::SelectAll => {
                let parts = finder.hits.iter().filter_map(|hit| match hit.place {
                    Place::Part(id) => Some(id),
                    Place::Net(_) | Place::Group(_) => None,
                });
                self.pick_parts(parts.collect());
            }
            Asked::Nothing | Asked::Close => {}
        }
        self.here.finder = Some(finder);
    }

    /// Selects symbols of a sheet, or parts of the board if that is worked
    /// on, and shows them.
    pub(crate) fn pick_parts(&mut self, ids: Vec<Id>) {
        self.commit_fields();
        let is_on_board = self.board_page().is_some();
        if is_on_board && let Some(page) = &mut self.board {
            let items: Vec<BoardItem> = ids.into_iter().map(BoardItem::Object).collect();
            let scene = page.editor().scene();
            let areas = items.iter().filter_map(|item| scene.area_of(*item));
            let around = Area::around(areas.flat_map(|area| [area.from, area.to]));
            page.editor_mut().select(items);
            page.view.bring(around);
        } else if let Some(document) = &mut self.document {
            document.editor.show(ids);
            self.follow_sheet();
            self.bring_selected();
        }
    }

    fn go_to(&mut self, place: &Place) {
        let is_on_board = self.board_page().is_some();
        let area = match place {
            Place::Part(id) => {
                self.pick_parts(vec![*id]);
                self.selected_area()
            }
            Place::Group(ids) => {
                self.pick_parts(ids.clone());
                self.selected_area()
            }
            Place::Net(name) if is_on_board => self.board.as_mut().and_then(|page| {
                page.editor_mut().set_highlight(Some(name.clone()));
                let (copper, _) = page.editor().highlighted()?;
                let areas = copper.iter().map(|copper| copper.blob.area());
                Area::around(areas.flat_map(|area| [area.from, area.to]))
            }),
            Place::Net(name) => self.editor_mut().and_then(|editor| {
                editor.show_net(name);
                let net = editor.highlight()?;
                let items = editor.drawing().items.iter().enumerate();
                let items = items.filter(|(number, _)| net.contains(*number));
                let areas = items.map(|(_, item)| item.figure.bounds());
                Area::around(areas.flat_map(|(low, high)| [low, high]))
            }),
        };
        self.follow_sheet();
        let Some(area) = area else {
            return;
        };
        let middle = Point {
            x: area.from.x.midpoint(area.to.x),
            y: area.from.y.midpoint(area.to.y),
        };
        let view = match self.board.as_mut().filter(|_| is_on_board) {
            Some(page) => &mut page.view,
            None => &mut self.view,
        };
        let size = (area.to.x - area.from.x).max(area.to.y - area.from.y);
        view.look_at(middle, (2 * size).max(AROUND[usize::from(is_on_board)]));
        // A large net may not fit in where the view was.
        view.bring(Some(area));
    }

    /// The rectangle around what is selected on the side that is worked on.
    fn selected_area(&self) -> Option<Area> {
        let corners: Vec<Point> = match self.board_page() {
            Some(page) => {
                let editor = page.editor();
                let items = editor.selection().iter();
                let areas = items.filter_map(|item| editor.scene().area_of(*item));
                areas.flat_map(|area| [area.from, area.to]).collect()
            }
            None => {
                let editor = self.editor()?;
                let ids = editor.selection().iter();
                let areas = ids.filter_map(|id| editor.drawing().bounds_of(*id));
                areas.flat_map(|(from, to)| [from, to]).collect()
            }
        };
        Area::around(corners)
    }
}
