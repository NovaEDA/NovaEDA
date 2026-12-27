//! What the menus, buttons and keys do.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Event, Popup, ViewportCommand, ViewportId};
use nova_core::{Alike, Arrangement, Command, Id, LabelKind, Layer, Measure, PenKind, Point};
use nova_layout::{DrawnAs, FanOut, Film, FootprintTool, PieceId, RouteMode, Twin};
use nova_schematic::{Editor, PinStep, SymbolTool, Tool};

use super::{Dialog, Export, NovaApp, Window};
use crate::board::{ToolKind, Typed};
use crate::canvas::Gesture;
use crate::chooser::{Chooser, Purpose};
use crate::keys::Place;
use crate::panels::{Part, Problems};
use crate::scene::Angle;

/// Something the user asked for, by a menu, a button or a key.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    New,
    Open,
    /// Makes a project of a design of another program.
    Import,
    OpenPath(PathBuf),
    Save,
    CloseProject,
    /// Closes the window of the schematic or of the board.
    CloseWindow,
    Quit,
    /// Asks how the program is to look and behave.
    Settings,
    /// Shows which keys do what.
    ListKeys,
    /// Shows what there is to do about the standard library.
    ShowLibrary,
    Export(Export),
    /// Asks which files to make for the factory.
    Fabricate,
    /// Asks what is shown of the board on paper.
    Print,
    /// Asks for a drawing of another program, to place it.
    BringIn,
    /// Asks for another project, to add it to this one.
    AddProject,
    /// Asks where to save what is selected as a project.
    SaveSelected,
    /// Asks how the board is written as a solid body.
    Shape,
    /// Looks at Gerber files.
    OpenPlots,
    /// Looks at the Gerber files of a folder.
    OpenPlotFolder,
    /// Shows or hides one of the files that are looked at.
    ShowPlot(usize, bool),
    /// Shows or hides all of them.
    ShowPlots(bool),
    /// Shows only this one, or all if it is so already.
    ShowOnlyPlot(usize),
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    /// Selects everything that is like what is selected.
    SelectAlike(Alike),
    /// Looks for parts and nets by what is written on them.
    Find,
    Rotate,
    Flip,
    /// Lines up what is selected, or spreads it evenly.
    Arrange(Arrangement),
    /// Locks the selected parts of the board, or lets them go.
    Lock,
    /// Takes the ruler in hand, or puts it away.
    Measure,
    Cancel,
    Tool(Tool),
    ChooseSymbol,
    Annotate,
    /// Shows a sheet of the schematic.
    ShowSheet(Id),
    /// Shows the sheet after the shown one, or the one before it.
    SheetBeside(bool),
    /// Asks what a new sheet is called.
    NewSheet,
    /// Asks for the paper of the sheets and what is in their title block.
    ChoosePaper,
    RenameSheet(Id),
    /// Moves a sheet to a place in the list.
    MoveSheet(Id, usize),
    DeleteSheet(Id),
    /// Moves what is selected to another sheet.
    MoveToSheet(Id),
    /// Asks which sheet a new block is to show.
    NewBlock,
    /// Shows the sheet of the selected block.
    GoIn,
    /// Shows the sheet that the block of the shown one is on.
    GoOut,
    /// Gives the selected blocks a pin for each port of their sheets.
    UpdatePins,
    /// Moves a pin of a block, counted from 0.
    MovePin(Id, usize, PinStep),
    /// Draws wires out of a bus, beginning with the net of this name.
    TakeOut(Id, String),
    /// Lays out other blocks as the one of the selected part.
    CopyLayout(Vec<Twin>),
    Check,
    ZoomIn,
    ZoomOut,
    ZoomToFit,
    /// Goes to where this many steps were taken.
    GoTo(usize),
    /// Highlights the net under the pointer.
    Highlight,
    /// Asks how the pins of what is selected are led out.
    LeadOut,
    /// Asks for the class of the net under the pointer, or of the one with
    /// this name.
    AskClass(Option<String>),
    /// Selects and shows these.
    Show(Vec<Id>),
    /// Shows everything about a symbol.
    Details(Id),
    /// Opens a link of a library symbol: the symbol and the target.
    OpenLink(String, String),
    NewSymbol,
    /// Opens a library symbol to draw it.
    EditSymbol(String),
    NewFootprint,
    /// Asks for the numbers a new footprint is made from.
    GenerateFootprint,
    /// Opens a footprint to draw it.
    EditFootprint(String),
    /// Asks which footprint of a library to draw.
    ChooseFootprint,
    /// Saves what is drawn in the place of the sheet under another name.
    SaveAs,
    /// Goes back to the sheet.
    ClosePage,
    /// Takes a tool for drawing a symbol in hand.
    SymbolTool(SymbolTool),
    /// Selects a shape of the symbol.
    SelectShape(usize),
    /// Draws this unit of the symbol, or what all of them show.
    ShowUnit(Option<usize>),
    /// Adds a unit to the symbol, empty or as a copy of the one that is drawn.
    AddUnit(bool),
    DeleteUnit(usize),
    /// Moves the selected shapes of the symbol to another unit, or to all.
    MoveToUnit(Option<usize>),
    /// Lets a symbol or a unit on the sheet show another unit of its part.
    SetUnit(Id, String),
    /// Takes a tool for drawing a footprint in hand.
    FootprintTool(FootprintTool),
    /// Selects a piece of the footprint.
    SelectPiece(PieceId),
    /// Draws the footprint or the board on another grid.
    SetGrid(i64),
    /// Opens a window, or brings it to the front.
    ShowWindow(Window),
    /// Goes from the schematic to the board, or back.
    ToggleBoard,
    /// Shows the schematic and the board side by side.
    ShowBoth,
    /// Shows the board in three dimensions, or goes back from there.
    ToggleScene,
    /// Looks at the board from somewhere else.
    LookFrom(Angle),
    /// Shows or hides the parts on the board in three dimensions.
    ShowParts(bool),
    /// Asks whether to bring the board up to date with the schematic.
    UpdateBoard,
    /// Asks for the layers and the rules of the board.
    SetUpBoard,
    /// Works on another layer of the board.
    WorkOn(Layer),
    /// Takes a tool for laying out the board in hand.
    BoardTool(ToolKind),
    /// Takes a pen for texts and figures of the sheet in hand.
    Draw(PenKind),
    /// Draws something else on the board.
    DrawAs(DrawnAs),
    /// Writes such sizes on the board, printed or not.
    MeasureAs(Measure, bool),
    /// Bends tracks in another way to make nets longer.
    BendAs(Typed),
    /// Lists how long the nets of the board are, or stops that.
    ListLengths,
    /// Makes new tracks this wide, or as the rules say.
    SetWidth(Option<i64>),
    /// Chooses what tracks do where something is in their way.
    SetMode(RouteMode),
    /// Lets a track bend at the other end of its way.
    Bend,
    /// Ends a track where it is.
    Finish,
    /// Selects and shows what a problem is about, which has this place among
    /// all that were found.
    ShowProblem(usize),
    /// Leads the track that is begun to its end.
    Complete,
    /// Leads the pads of the selected parts out to vias.
    FanOut(FanOut),
    /// Makes what is selected a group.
    Group,
    /// Takes what is selected out of its groups.
    Ungroup,
    /// Makes a step of this name.
    Step(&'static str, Vec<Command>),
    /// Shows or hides what is on a film of the board.
    ShowFilm(Film, bool),
    /// Asks how often to repeat what is selected of the symbol or the
    /// footprint.
    Repeat,
    /// Shows all pins of the symbol in a table.
    EditPins,
    /// Asks which footprint the symbol, or every selected part, has.
    PickFootprint,
    /// Asks which symbol of a library every selected part is shown by.
    PickSymbol,
    /// Says whether the selected parts are put on the board.
    SetFitted(bool),
    /// Shows the design as it is built in a variant, or as it is.
    SetVariant(Option<String>),
    /// Asks which variants there are.
    ListVariants,
    /// Shows what is written about all parts in a table.
    ListParts,
    /// Asks how the bill of materials is laid out, and writes it.
    ListBom,
    /// Shows the simulations of the design, or goes back from there.
    ToggleSimulation,
    /// Works out the simulation that is looked at.
    Simulate,
    /// Stops that before it is done.
    StopSimulation,
    /// Writes the results of a simulation to a file.
    SaveWaves,
}

impl Action {
    /// Whether it is about whole files or the program itself, and so makes
    /// sense whatever is looked at.
    pub(crate) fn is_of_program(&self) -> bool {
        matches!(
            self,
            Action::New
                | Action::Open
                | Action::Import
                | Action::OpenPath(_)
                | Action::Save
                | Action::CloseProject
                | Action::CloseWindow
                | Action::ShowWindow(_)
                | Action::ToggleBoard
                | Action::ShowBoth
                | Action::Quit
                | Action::Settings
                | Action::ListKeys
                | Action::ShowLibrary
                | Action::OpenPlots
                | Action::OpenPlotFolder
        )
    }
}

impl NovaApp {
    /// Runs the action, or first asks about unsaved changes it would lose.
    pub(crate) fn request(&mut self, action: Action, ctx: &egui::Context) {
        if !self.has_to_wait(&action) {
            self.perform(action, ctx);
        }
    }

    /// Asks about changes that an action would lose. Returns whether it has to
    /// wait for the answer.
    fn has_to_wait(&mut self, action: &Action) -> bool {
        let leaves_project = matches!(
            action,
            Action::New
                | Action::Open
                | Action::Import
                | Action::OpenPath(_)
                | Action::CloseProject
                | Action::Quit
        );
        let is_in_front =
            self.here.plots.is_some() || self.here.scene.is_some() || self.is_simulating();
        let leaves_page =
            *action == Action::CloseWindow || (*action == Action::ClosePage && !is_in_front);
        if !leaves_project && !leaves_page {
            return false;
        }
        self.commit_fields();
        let here = self.window;
        let others = Window::ALL
            .into_iter()
            .filter(|it| leaves_project && *it != here);
        for window in std::iter::once(here).chain(others) {
            self.enter(window);
            let is_right = self.commit_page();
            // If it is not, that is said in the window; the value has to be
            // looked at first.
            let has_to_wait = !is_right || self.is_page_changed();
            if is_right && has_to_wait {
                self.here.dialog = Some(Dialog::Unsaved(action.clone()));
            }
            self.enter(here);
            if has_to_wait {
                if window != here {
                    self.open_window(window);
                }
                return true;
            }
        }
        if leaves_project && self.is_changed() {
            self.here.dialog = Some(Dialog::Unsaved(action.clone()));
            return true;
        }
        false
    }

    pub(crate) fn perform(&mut self, action: Action, ctx: &egui::Context) {
        if action == Action::Cancel && !self.is_covered() && self.here.finder.take().is_some() {
            return;
        }
        if self.perform_on_simulation(&action, ctx)
            || self.perform_on_scene(&action)
            || self.perform_on_ruler(&action)
            || self.perform_on_plots(&action)
            || self.perform_on_page(&action)
            || self.perform_on_sheets(&action)
            || self.perform_on_blocks(&action)
            || self.perform_on_variants(&action)
            || self.perform_on_parts(&action)
            || self.perform_on_units(&action)
            || self.perform_on_board(&action, ctx)
            || self.perform_on_windows(&action, ctx)
            || self.perform_on_files(&action, ctx)
            // The rest is about a drawing.
            || self.window == Window::Start
        {
            return;
        }
        match action {
            Action::Undo => {
                self.commit_fields();
                if let Some(editor) = self.editor_mut() {
                    editor.undo();
                }
            }
            Action::Redo => {
                if let Some(editor) = self.editor_mut() {
                    editor.redo();
                }
            }
            Action::Find => self.ask_to_find(),
            Action::GoTo(position) => self.edit(|editor| editor.go_to(position)),
            Action::Copy => self.copy(ctx),
            Action::Cut => {
                self.copy(ctx);
                self.edit(Editor::cut);
            }
            Action::Paste => {
                let at = self.here.cursor.unwrap_or_else(|| self.view.middle());
                let at = nova_schematic::snap(at, nova_schematic::GRID);
                self.edit(|editor| editor.paste(at));
            }
            Action::Duplicate => self.edit(Editor::duplicate),
            Action::Delete => self.edit(Editor::delete_selection),
            Action::Rotate => self.edit(Editor::rotate),
            Action::Flip => self.edit(Editor::flip),
            Action::Arrange(how) => self.edit(|editor| editor.arrange_selection(how)),
            Action::Group | Action::Ungroup => self.group_on_sheet(action == Action::Group),
            Action::SelectAll => {
                if let Some(editor) = self.editor_mut() {
                    editor.select_all();
                }
            }
            Action::SelectAlike(how) => {
                if let Some(editor) = self.editor_mut() {
                    editor.select_alike(how);
                }
            }
            Action::Details(id) => self.show_details(id),
            Action::Cancel => {
                // What is being dragged is put back first.
                if std::mem::take(&mut self.here.gesture) == Gesture::None
                    && let Some(editor) = self.editor_mut()
                {
                    editor.cancel();
                }
            }
            Action::Tool(tool) => self.take_tool(tool),
            Action::Draw(kind) => {
                if let Some(editor) = self.editor_mut() {
                    editor.set_tool(editor.pen_tool(kind));
                }
            }
            Action::ChooseSymbol => {
                self.commit_fields();
                let catalog = self.symbol_catalog();
                let chooser = Chooser::new(catalog, Purpose::Place, self.last_symbol.clone());
                self.here.dialog = Some(Dialog::Choose(chooser));
            }
            Action::Annotate => self.edit(|editor| editor.annotate(false)),
            Action::Check => {
                if let Some(editor) = self.editor() {
                    let review = nova_core::review_erc(editor.project());
                    let found = Problems::new(editor.revision(), review);
                    self.here.message = self.texts.problems.found(found.count());
                    self.findings = Some(found);
                }
            }
            Action::Highlight => {
                let reach = self.view.reach();
                let cursor = self.here.cursor;
                if let (Some(editor), Some(at)) = (self.editor_mut(), cursor) {
                    editor.highlight_at(at, reach);
                }
            }
            Action::LeadOut => self.ask_to_lead_out(),
            Action::AskClass(net) => {
                let reach = self.view.reach();
                let cursor = self.here.cursor;
                let net = net.or_else(|| {
                    let editor = self.editor_mut()?;
                    editor.highlight_at(cursor?, reach);
                    Some(editor.highlight()?.net().name.clone())
                });
                self.ask_for_class(net);
            }
            Action::ZoomIn => self.view.zoom(1.25),
            Action::ZoomOut => self.view.zoom(0.8),
            Action::ZoomToFit => self.view.fit_pending = true,
            Action::Show(ids) => self.show_things(ids),
            Action::ShowProblem(number) => {
                let problems = self.findings.as_mut();
                if let Some(finding) = problems.and_then(|problems| problems.look_at(number)) {
                    self.show_things(finding.ids);
                }
            }
            Action::Step(name, commands) => self.edit(|editor| editor.execute(name, commands)),
            Action::OpenLink(lib, target) => {
                if let Err(error) = self.open_link(&lib, &target, ctx) {
                    self.report(error);
                }
            }
            Action::NewSymbol => self.ask_for_new_symbol(),
            Action::EditSymbol(lib) => self.edit_symbol(&lib),
            Action::NewFootprint => self.ask_for_new_footprint(),
            Action::GenerateFootprint => self.ask_to_make_footprint(),
            Action::EditFootprint(name) => self.edit_footprint(&name),
            Action::ChooseFootprint => self.choose_footprint(),
            Action::PickFootprint => self.pick_footprint(),
            // Done above.
            Action::New
            | Action::Open
            | Action::Import
            | Action::OpenPath(_)
            | Action::Save
            | Action::CloseProject
            | Action::CloseWindow
            | Action::ShowWindow(_)
            | Action::ToggleBoard
            | Action::ShowBoth
            | Action::Quit
            | Action::Settings
            | Action::ListKeys
            | Action::ShowLibrary
            | Action::Export(_)
            | Action::Fabricate
            | Action::Print
            | Action::BringIn
            | Action::AddProject
            | Action::SaveSelected
            | Action::Shape
            | Action::OpenPlots
            | Action::OpenPlotFolder => {}
            // About a symbol, a footprint or the board, which is not open.
            Action::SaveAs
            | Action::Lock
            | Action::Measure
            | Action::ClosePage
            | Action::SymbolTool(_)
            | Action::SelectShape(_)
            | Action::ShowUnit(_)
            | Action::AddUnit(_)
            | Action::DeleteUnit(_)
            | Action::MoveToUnit(_)
            | Action::SetUnit(..)
            | Action::FootprintTool(_)
            | Action::SelectPiece(_)
            | Action::SetGrid(_)
            | Action::UpdateBoard
            | Action::SetUpBoard
            | Action::WorkOn(_)
            | Action::BoardTool(_)
            | Action::DrawAs(_)
            | Action::MeasureAs(..)
            | Action::BendAs(_)
            | Action::ListLengths
            | Action::ShowSheet(_)
            | Action::SheetBeside(_)
            | Action::NewSheet
            | Action::ChoosePaper
            | Action::RenameSheet(_)
            | Action::MoveSheet(..)
            | Action::DeleteSheet(_)
            | Action::MoveToSheet(_)
            | Action::NewBlock
            | Action::GoIn
            | Action::GoOut
            | Action::UpdatePins
            | Action::MovePin(..)
            | Action::TakeOut(..)
            | Action::CopyLayout(_)
            | Action::PickSymbol
            | Action::SetFitted(_)
            | Action::SetVariant(_)
            | Action::ListVariants
            | Action::ListParts
            | Action::ListBom
            | Action::ToggleSimulation
            | Action::Simulate
            | Action::StopSimulation
            | Action::SaveWaves
            | Action::SetWidth(_)
            | Action::SetMode(_)
            | Action::Bend
            | Action::Finish
            | Action::Complete
            | Action::FanOut(_)
            | Action::ShowFilm(..)
            | Action::EditPins
            | Action::Repeat
            | Action::ShowPlot(..)
            | Action::ShowPlots(_)
            | Action::ShowOnlyPlot(_)
            | Action::ToggleScene
            | Action::LookFrom(_)
            | Action::ShowParts(_) => {}
        }
    }

    /// Opens and closes windows. Returns whether the action was about that.
    fn perform_on_windows(&mut self, action: &Action, ctx: &egui::Context) -> bool {
        match action {
            Action::ShowWindow(window) => self.open_window(*window),
            Action::ToggleBoard => self.open_window(self.window.other()),
            Action::ShowBoth => self.show_both(ctx),
            Action::CloseWindow => self.close_window(),
            _ => return false,
        }
        true
    }

    /// Performs what is about whole files and about the program itself. Returns
    /// whether the action was one of those.
    fn perform_on_files(&mut self, action: &Action, ctx: &egui::Context) -> bool {
        let texts = Arc::clone(&self.texts);
        let files = &texts.files;
        let ask = |title: &str| rfd::FileDialog::new().set_title(title);
        match action {
            Action::New => {
                let dialog = ask(&files.new_project).set_file_name(&files.untitled);
                if let Some(folder) = dialog.save_file() {
                    self.create(&folder);
                }
            }
            Action::Open => {
                let dialog = ask(&files.open_project).add_filter(&files.project, &["nva_prj"]);
                if let Some(file) = dialog.pick_file() {
                    self.open(&file);
                }
            }
            Action::Import => {
                let endings = ["kicad_pro", "kicad_sch", "kicad_pcb", "sch", "brd"];
                let dialog = ask(&files.import).add_filter(&files.importable, &endings);
                let Some(file) = dialog.pick_file() else {
                    return true;
                };
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                let dialog = ask(&files.new_project).set_file_name(name);
                if let Some(folder) = dialog.save_file() {
                    self.import(&file, &folder);
                }
            }
            Action::OpenPath(path) => self.open(path),
            Action::Save => {
                self.save();
            }
            Action::CloseProject => {
                self.close_design_windows();
                self.close_document();
                self.here.message.clear();
            }
            Action::Quit => {
                self.is_quitting = true;
                if let Some(document) = &mut self.document {
                    document.let_go();
                }
                // The others go with it.
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            Action::Settings => self.ask_for_settings(Part::General),
            Action::ListKeys => self.ask_for_settings(Part::Keys),
            Action::ShowLibrary => self.show_library(),
            Action::Export(kind) => {
                let Some(document) = &self.document else {
                    return true;
                };
                let name = format!("{}.{}", document.name(), kind.extension());
                let dialog = ask(&files.export)
                    .set_directory(document.folder())
                    .set_file_name(name);
                if let Some(file) = dialog.save_file() {
                    self.export(*kind, &file);
                }
            }
            Action::Fabricate => self.ask_to_fabricate(),
            Action::Print => self.ask_to_print(),
            Action::BringIn => {
                let words = &texts.artwork;
                let title = words.ask.trim_end_matches('…');
                let dialog = ask(title).add_filter(&words.files, &["dxf", "svg"]);
                if let Some(file) = dialog.pick_file() {
                    self.bring_in(&file);
                }
            }
            Action::AddProject => {
                let title = texts.pieces.ask.trim_end_matches('…');
                let dialog = ask(title).add_filter(&files.project, &["nva_prj"]);
                if let Some(file) = dialog.pick_file() {
                    self.add_project(&file);
                }
            }
            Action::SaveSelected => {
                let words = &texts.pieces;
                let title = words.save.trim_end_matches('…');
                let dialog = ask(title).set_file_name(&words.part);
                if let Some(folder) = dialog.save_file() {
                    self.save_selected(&folder);
                }
            }
            Action::Shape => self.ask_for_body(),
            Action::OpenPlots => {
                if let Some(files) = ask(&texts.plots.title).pick_files() {
                    self.open_plots(&files);
                }
            }
            Action::OpenPlotFolder => {
                if let Some(folder) = ask(&texts.plots.title).pick_folder() {
                    self.open_plots(&[folder]);
                }
            }
            _ => return false,
        }
        true
    }

    /// Takes a tool in hand. One for labels gets the name that is likely.
    fn take_tool(&mut self, tool: Tool) {
        let tool = match tool {
            Tool::Label { kind, .. } => {
                let name = match kind {
                    LabelKind::Power => "VCC".to_string(),
                    LabelKind::Ground => "GND".to_string(),
                    LabelKind::Signal | LabelKind::Global | LabelKind::Port => {
                        self.label_name.clone()
                    }
                };
                self.focus_label = name.is_empty();
                Tool::Label { name, kind }
            }
            other => other,
        };
        if let Some(editor) = self.editor_mut() {
            editor.set_tool(tool);
        }
    }

    /// Selects things and brings the first of them to the middle.
    fn show_things(&mut self, ids: Vec<Id>) {
        let Some(editor) = self.editor_mut() else {
            return;
        };
        editor.show(ids);
        self.follow_sheet();
        let bounds = self.editor().and_then(|editor| {
            let first = editor.selection().iter().next()?;
            editor.drawing().bounds_of(*first)
        });
        if let Some((low, high)) = bounds {
            self.view.center_on(Point {
                x: low.x / 2 + high.x / 2,
                y: low.y / 2 + high.y / 2,
            });
        }
    }

    /// Copies what is selected, on the board if that is in sight.
    pub(crate) fn copy(&mut self, ctx: &egui::Context) {
        let count = if let Some(board) = self.board_editor_mut() {
            board.copy()
        } else if let Some(editor) = self.editor_mut()
            && editor.copy()
        {
            editor.selection().len()
        } else {
            0
        };
        if count > 0 {
            // With nothing on the clipboard of the system, its paste key
            // would not reach the program.
            let count = count.to_string();
            ctx.copy_text(self.texts.files.copied.replace("{count}", &count));
        }
    }

    /// Turns keys into actions. Keys typed into a text field are left to it.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        // An open popup or menu takes the keys itself.
        if self.here.dialog.is_some() || Popup::is_any_open(ctx) {
            return;
        }
        let mut actions = self.asked_by_keys(ctx);
        let is_on_design = matches!(self.place(), Some(Place::Sheet | Place::Board));
        if is_on_design && !ctx.text_edit_focused() {
            // The system gives these instead of the keys.
            ctx.input(|input| {
                for event in &input.events {
                    match event {
                        Event::Copy => actions.push(Action::Copy),
                        Event::Cut => actions.push(Action::Cut),
                        Event::Paste(_) => actions.push(Action::Paste),
                        _ => {}
                    }
                }
            });
        }
        for action in actions {
            self.request(action, ctx);
        }
    }
}
