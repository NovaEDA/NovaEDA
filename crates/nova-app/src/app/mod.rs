//! The state of the window and what can be done in it.

mod action;
mod blocks;
mod files;
mod link;
mod page;
mod rescue;
mod sheets;
mod standard;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};
use nova_core::{FIRST_SHEET, Finding, Id, LabelKind, LinkKind, NetPin, Point};
use nova_parser::utils::open::{link_location, open_document};
use nova_parser::utils::path::is_url;
use nova_schematic::{EditError, Editor};

use crate::board::{BoardPage, Fabricating, Setup, Updating};
use crate::canvas::{Gesture, View};
use crate::chooser::{Choice, Chooser};
use crate::details::Details;
use crate::find::Finder;
use crate::footprint::Making;
use crate::panels::{Changing, Listing, Naming, NetPins, NewBlock, Part, Repeat, Target, Values};
use crate::plots::PlotPage;
use crate::ruler::Ruler;
use crate::scene::{Graphics, ScenePage};
use crate::settings::Settings;
use crate::simulation::SimulationPage;
use crate::symbol::PinTable;
use crate::{Document, Recent, Texts};

pub(crate) use action::Action;
pub use files::Export;
pub(crate) use files::is_design_file;
use link::Picked;
pub(crate) use link::parts_of;
pub(crate) use page::Page;
use standard::Standard;

/// A question or message that is in the way until answered.
#[derive(Debug)]
pub(crate) enum Dialog {
    /// The design has unsaved changes and the action would lose them.
    Unsaved(Action),
    Error(String),
    /// What an import left out or changed.
    Notes(String),
    /// What to do with changes that were not saved the last time.
    Lost,
    /// Everything about one symbol.
    Symbol(Box<Details>),
    /// Which symbol to place, or which footprint to draw.
    Choose(Chooser),
    /// Where a symbol or a footprint that is drawn goes.
    Target(Target),
    /// What a sheet is called.
    Sheet(Naming),
    /// What a new block shows.
    Block(NewBlock),
    /// The pins of a symbol.
    Pins(PinTable),
    /// How often to repeat a part of a symbol or a footprint.
    Repeat(Repeat),
    /// What the board lacks of the schematic.
    Update(Box<Updating>),
    /// The layers and the rules of the board.
    Setup(Box<Setup>),
    /// The numbers a new footprint is made from.
    Make(Box<Making>),
    /// Which files to make for the factory.
    Fabrication(Box<Fabricating>),
    /// Which variants there are.
    Variants(Listing),
    /// How the program looks and behaves.
    Settings(Box<Changing>),
}

/// The texts of the properties panel while they are being edited.
#[derive(Debug)]
pub(crate) struct Fields {
    /// What they are of, and the state of the design they were read from.
    pub of: Option<(Id, u64)>,
    pub reference: String,
    pub value: String,
    pub footprint: String,
    pub name: String,
    pub kind: LabelKind,
    /// Whether the user typed something that is not yet in the design.
    pub typed: bool,
    /// The value typed for several symbols, and which they are.
    pub many: Option<(Vec<Id>, String)>,
    /// The values of a text, a figure or a block of the sheet.
    pub drawn: Values<Id>,
}

impl Default for Fields {
    fn default() -> Self {
        Fields {
            of: None,
            reference: String::new(),
            value: String::new(),
            footprint: String::new(),
            name: String::new(),
            kind: LabelKind::Signal,
            typed: false,
            many: None,
            drawn: Values::default(),
        }
    }
}

/// The window of the editor.
pub struct NovaApp {
    pub(crate) document: Option<Document>,
    /// The board, once it was shown.
    pub(crate) board: Option<BoardPage>,
    /// What is drawn in the place of the sheet or the board.
    pub(crate) page: Option<Page>,
    /// Files for a factory that are looked at, in front of all the rest.
    pub(crate) plots: Option<PlotPage>,
    /// The board in three dimensions, in front of all the rest too.
    pub(crate) scene: Option<ScenePage>,
    /// The simulations and their results, in front of the design while they
    /// are looked at.
    pub(crate) simulation: Option<SimulationPage>,
    /// What draws the board, once the window is there.
    pub(crate) graphics: Option<Graphics>,
    pub(crate) recent: Recent,
    /// What the user chose for the window.
    pub(crate) settings: Settings,
    /// The folder that is kept in, if it is kept at all.
    config: Option<PathBuf>,
    /// What the window says, in its language.
    pub(crate) texts: Rc<Texts>,
    /// How the shown sheet is seen.
    pub(crate) view: View,
    /// The sheet that it is of.
    viewed: Id,
    /// How the other sheets were seen last.
    views: HashMap<Id, View>,
    pub(crate) gesture: Gesture,
    /// What happened last, shown at the bottom.
    pub(crate) message: String,
    pub(crate) dialog: Option<Dialog>,
    /// The pins of the highlighted net, as they are listed.
    pub(crate) net_pins: Option<NetPins>,
    /// What the rules check found, and the state of the design then.
    pub(crate) findings: Option<(u64, Vec<Finding>)>,
    /// The library that every project can take parts from.
    pub(crate) standard: Standard,
    /// The symbols that can be placed, once they were listed.
    pub(crate) catalog: Option<Rc<[Choice]>>,
    /// The library symbol that was placed last.
    pub(crate) last_symbol: Option<String>,
    /// The name the label tool places.
    pub(crate) label_name: String,
    pub(crate) focus_label: bool,
    pub(crate) fields: Fields,
    /// Where the pointer is on the sheet.
    pub(crate) cursor: Option<Point>,
    quitting: bool,
    title: String,
    /// How long changes stay without a copy, if copies are made.
    autosave: Option<Duration>,
    /// When the next copy is to be made, if something changed.
    copy_due: Option<Instant>,
    /// Whether the sheet and the board are shown side by side.
    pub(crate) is_split: bool,
    /// What was taken over last between them.
    linked: Picked,
    /// The pin that was clicked last.
    pub(crate) picked_pin: Option<NetPin>,
    /// What is looked for, while the window for that is open.
    pub(crate) finder: Option<Finder>,
    /// What the pointer measures with, instead of what it does else.
    pub(crate) ruler: Option<Ruler>,
    /// Where the menu of what is on a drawing was opened.
    pub(crate) menu_at: Option<Point>,
}

impl NovaApp {
    /// A window in English with nothing open. `config` is the folder for the
    /// settings and the list of recent projects; without one they are
    /// forgotten at the end.
    pub fn new(config: Option<PathBuf>) -> Self {
        let (settings, error) = Settings::load(config.as_deref());
        let recent = config.as_ref().map(|folder| folder.join("recent"));
        NovaApp {
            document: None,
            board: None,
            page: None,
            plots: None,
            scene: None,
            simulation: None,
            graphics: None,
            recent: Recent::load(recent),
            texts: Rc::default(),
            view: View::default(),
            viewed: FIRST_SHEET,
            views: HashMap::new(),
            gesture: Gesture::None,
            message: error.unwrap_or_default(),
            dialog: None,
            net_pins: None,
            findings: None,
            standard: Standard::default(),
            catalog: None,
            last_symbol: None,
            label_name: String::new(),
            focus_label: false,
            fields: Fields::default(),
            cursor: None,
            quitting: false,
            title: String::new(),
            autosave: settings.autosave(),
            copy_due: None,
            is_split: false,
            linked: Picked::default(),
            picked_pin: None,
            finder: None,
            ruler: None,
            menu_at: None,
            settings,
            config,
        }
    }

    /// Shows the window in another language than English.
    pub fn set_language(&mut self, texts: Texts) {
        self.texts = Rc::new(texts);
    }

    /// Asks how the program is to look and behave.
    pub(crate) fn ask_for_settings(&mut self, part: Part) {
        self.commit_fields();
        let changing = Changing::new(self.settings.clone(), part);
        self.dialog = Some(Dialog::Settings(Box::new(changing)));
    }

    /// Takes over what the user chose, and keeps it.
    pub(crate) fn change_settings(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.set_autosave(settings.autosave());
        if let Some(page) = &mut self.board {
            page.editor_mut().set_trailing(settings.is_trailing);
            page.editor_mut().set_mode(settings.mode);
        }
        self.settings = settings;
        if let Err(error) = self.settings.save(self.config.as_deref()) {
            self.report(error);
        }
    }

    /// The design being edited.
    pub fn editor(&self) -> Option<&Editor> {
        self.document.as_ref().map(|document| &document.editor)
    }

    /// The design being edited, to change it.
    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.document.as_mut().map(|document| &mut document.editor)
    }

    /// What happened last.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The title of the window.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Where a point of the sheet, or of what is open in its place, is on the
    /// screen.
    pub fn screen_position(&self, point: Point) -> egui::Pos2 {
        let board = self.board_page().map_or(&self.view, |board| &board.view);
        let view = self.page.as_ref().map_or(board, Page::view);
        view.to_screen(point)
    }

    /// Where a point of the board is on the screen, while that is shown.
    pub fn board_position(&self, point: Point) -> Option<egui::Pos2> {
        let is_seen = self.page.is_none() && self.is_split;
        let page = self
            .board_page()
            .or(self.board.as_ref().filter(|_| is_seen))?;
        Some(page.view.to_screen(point))
    }

    /// Whether the sheet and the board are out of sight.
    pub(crate) fn is_covered(&self) -> bool {
        let is_in_front = self.plots.is_some() || self.scene.is_some();
        is_in_front || self.page.is_some() || self.is_simulating()
    }

    fn is_changed(&self) -> bool {
        self.editor().is_some_and(Editor::is_changed)
    }

    /// Shows an error until the user closes it.
    pub(crate) fn report(&mut self, error: String) {
        self.message = error.lines().next().unwrap_or_default().to_string();
        self.dialog = Some(Dialog::Error(error));
    }

    /// Runs an edit and says why if it cannot be made.
    pub(crate) fn edit(&mut self, edit: impl FnOnce(&mut Editor) -> Result<(), EditError>) {
        let Some(document) = &mut self.document else {
            return;
        };
        if let Err(error) = edit(&mut document.editor) {
            self.message = error.to_string();
        }
    }

    /// Puts what was typed in the properties panel into the design.
    pub(crate) fn commit_fields(&mut self) {
        self.commit_board();
        self.commit_simulation();
        if let Some((ids, value)) = self.fields.many.take() {
            self.edit(|editor| editor.set_values(ids, &value));
        }
        self.commit_drawn();
        if !std::mem::take(&mut self.fields.typed) {
            return;
        }
        let Some((id, _)) = self.fields.of else {
            return;
        };
        // Read again after the edit.
        self.fields.of = None;
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        let schematic = &editor.project().schematic;
        let result = if schematic.symbols.contains_key(&id) {
            let footprint = Some(self.fields.footprint.clone());
            editor.set_properties(id, &self.fields.reference, &self.fields.value, footprint)
        } else if schematic.labels.contains_key(&id) {
            editor.set_label(id, &self.fields.name, self.fields.kind)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            self.message = error.to_string();
        }
    }

    /// Shows the document that a library symbol links to.
    pub(crate) fn open_link(
        &self,
        lib: &str,
        target: &str,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let library = lib.split('/').next().unwrap_or_default();
        let folder = (self.document.as_ref())
            .and_then(|document| document.library_folder(library))
            .unwrap_or(Path::new(""));
        let location = link_location(target, folder)?;
        if is_url(&location) {
            ctx.open_url(egui::OpenUrl::new_tab(location));
            return Ok(());
        }
        open_document(&location)
    }

    /// The links to data sheets of a library symbol.
    pub(crate) fn datasheets(&self, lib: &str) -> Vec<String> {
        let info = self
            .editor()
            .and_then(|editor| editor.project().libraries.symbol(lib));
        (info.into_iter())
            .flat_map(|info| info.links)
            .filter(|link| link.kind == LinkKind::Datasheet)
            .map(|link| link.target)
            .collect()
    }

    /// Keeps the title, and asks before closing loses changes.
    fn watch_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested()) && !self.quitting {
            self.commit_fields();
            if !self.commit_page() {
                // Why is said below; the value has to be looked at first.
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if self.is_page_changed() || self.is_changed() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(Action::Quit));
            } else if let Some(document) = &mut self.document {
                document.let_go();
            }
        }
    }

    fn show_title(&mut self, ctx: &egui::Context) {
        let title = match &self.document {
            Some(document) => {
                let mark = if document.editor.is_changed() {
                    "*"
                } else {
                    ""
                };
                let design = format!("{}{mark} - Nova", document.name());
                match &self.page {
                    Some(page) if page.is_changed() => format!("{}* - {design}", page.name()),
                    Some(page) => format!("{} - {design}", page.name()),
                    None => design,
                }
            }
            None => "Nova".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for NovaApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.know_graphics(frame.wgpu_render_state());
        ctx.set_theme(self.settings.theme);
        self.watch_window(&ctx);
        self.shortcuts(&ctx);
        self.change_sides(&ctx);
        self.follow_sheet();
        let mut actions = Vec::new();
        self.panels(ui, &mut actions);
        for action in actions {
            self.request(action, &ctx);
        }
        self.find(&ctx);
        self.link_sides();
        self.dialogs(&ctx);
        self.keep_copy(&ctx);
        self.show_title(&ctx);
    }
}
