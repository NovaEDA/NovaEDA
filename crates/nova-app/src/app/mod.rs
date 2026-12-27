//! The state of the program and what can be done in its windows.

mod action;
mod blocks;
mod files;
mod link;
mod page;
mod rescue;
mod sheets;
mod standard;
mod window;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use nova_core::{FIRST_SHEET, Finding, Id, LabelKind, LinkKind, NetPin, Point};
use nova_layout::StepOptions;
use nova_parser::utils::open::{link_location, open_document};
use nova_parser::utils::path::is_url;
use nova_schematic::{EditError, Editor};

use crate::board::{BoardPage, Fabricating, Numbering, Printing, Setup, Updating};
use crate::canvas::View;
use crate::chooser::{Choice, Chooser};
use crate::details::Details;
use crate::footprint::Making;
use crate::panels::{
    Adding, Billing, Bringing, Changing, Classing, Leading, Listing, Naming, NetPins, NewBlock,
    Papering, Part, PartTable, Problems, Repeat, Supply, Target, Values,
};
use crate::scene::Graphics;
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
pub use window::{Desktop, Window};
use window::{Shared, WindowState};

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
    /// The paper of the sheets, and what is in their title block.
    Heading(Box<Papering>),
    /// A drawing of another program that is to be placed.
    Artwork(Box<Bringing>),
    /// Another project that is to be added to this one.
    Piece(Box<Adding>),
    /// What a new block shows.
    Block(NewBlock),
    /// The pins of a symbol.
    Pins(PinTable),
    /// How often to repeat what is selected.
    Repeat(Repeat),
    /// How the pins of what is selected are led out.
    Leads(Leading),
    /// The class that a net gets.
    NetClass(Classing),
    /// What the board lacks of the schematic.
    Update(Box<Updating>),
    /// How the parts are numbered by where they are.
    Numbering(Box<Numbering>),
    /// The layers and the rules of the board.
    Setup(Box<Setup>),
    /// The numbers a new footprint is made from.
    Make(Box<Making>),
    /// Which files to make for the factory.
    Fabrication(Box<Fabricating>),
    /// What is shown of the board on paper.
    Paper(Box<Printing>),
    /// How the board is written as a solid body.
    Body(StepOptions),
    /// What is not in the file with it.
    Left(String),
    /// Which variants there are.
    Variants(Listing),
    /// What is written about all parts.
    Parts(Box<PartTable>),
    /// How the bill of materials is laid out.
    Bom(Box<Billing>),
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

/// The editor, whose windows show one design.
pub struct NovaApp {
    pub(crate) document: Option<Document>,
    /// The board, once it was shown.
    pub(crate) board: Option<BoardPage>,
    /// The simulations and their results, which are in front of the schematic
    /// while they are looked at.
    pub(crate) simulation: Option<SimulationPage>,
    /// The window that is drawn now.
    pub(crate) window: Window,
    /// What that has for itself.
    pub(crate) here: WindowState,
    /// What the other windows have, each at its place in the list of them.
    away: [WindowState; 3],
    /// The window that the user went to last.
    front: Window,
    /// The one for the design that the user was in last.
    pub(crate) worked_on: Window,
    /// The one that the system gives the keys.
    focused: Option<Window>,
    /// The one that is to come to the front.
    raised: Option<Window>,
    /// What the windows know of one another.
    shared: Shared,
    /// Counts what is changed other than by a step in the design.
    pub(crate) changes: u64,
    /// The picture of the program, once it was shown.
    logo: Option<egui::TextureHandle>,
    /// What draws the board, once the window is there.
    pub(crate) graphics: Option<Graphics>,
    pub(crate) recent: Recent,
    /// What the user chose for the program.
    pub(crate) settings: Settings,
    /// The folder that is kept in, if it is kept at all.
    config: Option<PathBuf>,
    /// Loading the standard library, if it can be loaded.
    pub(crate) supply: Option<Supply>,
    /// What the windows say, in their language.
    pub(crate) texts: Arc<Texts>,
    /// How the shown sheet is seen.
    pub(crate) view: View,
    /// The sheet that it is of.
    viewed: Id,
    /// How the other sheets were seen last.
    views: HashMap<Id, View>,
    /// The pins of the highlighted net, as they are listed.
    pub(crate) net_pins: Option<NetPins>,
    /// What is wrong with the schematic, once that was asked for.
    pub(crate) findings: Option<Problems<Finding>>,
    /// The library that every project can take parts from.
    pub(crate) standard: Standard,
    /// The symbols that can be placed, once they were listed.
    pub(crate) catalog: Option<Arc<[Choice]>>,
    /// The library symbol that was placed last.
    pub(crate) last_symbol: Option<String>,
    /// The name the label tool places.
    pub(crate) label_name: String,
    pub(crate) focus_label: bool,
    pub(crate) fields: Fields,
    is_quitting: bool,
    /// Whether the start window was to be closed while it could not ask.
    is_leaving: bool,
    /// How long changes stay without a copy, if copies are made.
    autosave: Option<Duration>,
    /// When the next copy is to be made, if something changed.
    copy_due: Option<Instant>,
    /// What was taken over last between them.
    linked: Picked,
    /// The pin that was clicked last.
    pub(crate) picked_pin: Option<NetPin>,
}

impl NovaApp {
    /// The program in English with nothing open. `config` is the folder for the
    /// settings and the list of recent projects; without one they are
    /// forgotten at the end.
    pub fn new(config: Option<PathBuf>) -> Self {
        let (settings, error) = Settings::load(config.as_deref());
        let recent = config.as_ref().map(|folder| folder.join("recent"));
        let mut here = WindowState::default();
        here.message = error.unwrap_or_default();
        NovaApp {
            document: None,
            board: None,
            simulation: None,
            window: Window::Start,
            here,
            away: Default::default(),
            front: Window::Start,
            worked_on: Window::Schematic,
            focused: None,
            raised: None,
            shared: Shared::default(),
            changes: 0,
            logo: None,
            graphics: None,
            recent: Recent::load(recent),
            texts: Arc::default(),
            view: View::default(),
            viewed: FIRST_SHEET,
            views: HashMap::new(),
            net_pins: None,
            findings: None,
            standard: Standard::default(),
            catalog: None,
            last_symbol: None,
            label_name: String::new(),
            focus_label: false,
            fields: Fields::default(),
            is_quitting: false,
            is_leaving: false,
            autosave: settings.autosave(),
            copy_due: None,
            linked: Picked::default(),
            picked_pin: None,
            settings,
            config,
            supply: None,
        }
    }

    /// Shows the windows in another language than English.
    pub fn set_language(&mut self, texts: Texts) {
        self.texts = Arc::new(texts);
    }

    /// Asks how the program is to look and behave.
    pub(crate) fn ask_for_settings(&mut self, part: Part) {
        self.commit_fields();
        let changing = Changing::new(self.settings.clone(), part);
        self.here.dialog = Some(Dialog::Settings(Box::new(changing)));
    }

    /// Takes over what the user chose, and keeps it.
    pub(crate) fn change_settings(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.changes += 1;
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

    /// What happened last in the window that was drawn last.
    pub fn message(&self) -> &str {
        &self.here.message
    }

    /// The title of that window.
    pub fn title(&self) -> &str {
        &self.here.title
    }

    /// Where a point of the sheet, or of what is open in its place, is on the
    /// screen.
    pub fn screen_position(&self, point: Point) -> egui::Pos2 {
        let board = self.board_page().map_or(&self.view, |board| &board.view);
        let view = self.here.page.as_ref().map_or(board, Page::view);
        view.to_screen(point)
    }

    /// Whether the drawing of this window is out of sight.
    pub(crate) fn is_covered(&self) -> bool {
        let is_in_front = self.here.plots.is_some() || self.here.scene.is_some();
        is_in_front || self.here.page.is_some() || self.is_simulating()
    }

    fn is_changed(&self) -> bool {
        self.editor().is_some_and(Editor::is_changed)
    }

    /// Shows an error until the user closes it.
    pub(crate) fn report(&mut self, error: String) {
        self.here.message = error.lines().next().unwrap_or_default().to_string();
        self.here.dialog = Some(Dialog::Error(error));
    }

    /// Runs an edit and says why if it cannot be made.
    pub(crate) fn edit(&mut self, edit: impl FnOnce(&mut Editor) -> Result<(), EditError>) {
        let Some(document) = &mut self.document else {
            return;
        };
        if let Err(error) = edit(&mut document.editor) {
            self.here.message = error.to_string();
        }
    }

    /// Makes what is selected on the sheet a group, or takes it out of its
    /// groups.
    pub(super) fn group_on_sheet(&mut self, is_making: bool) {
        self.commit_fields();
        let mut is_done = true;
        self.edit(|editor| {
            is_done = match is_making {
                true => editor.make_group()?,
                false => editor.ungroup()?,
            };
            Ok(())
        });
        if !is_done {
            self.here.message = NovaApp::no_group(&self.texts, is_making);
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
        let result = if editor.symbol_of(id).is_some() {
            let footprint = Some(self.fields.footprint.clone());
            editor.set_properties(id, &self.fields.reference, &self.fields.value, footprint)
        } else if schematic.labels.contains_key(&id) {
            editor.set_label(id, &self.fields.name, self.fields.kind)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            self.here.message = error.to_string();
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
}
