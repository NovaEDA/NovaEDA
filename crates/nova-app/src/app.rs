//! The state of the window and what can be done in it.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Event, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use nova_core::{Finding, Id, LabelKind, LinkKind, Point};
use nova_parser::parser::netlist::serialize_netlist;
use nova_parser::parser::project::{Library, load_libraries, lock_path};
use nova_parser::utils::fs::write_replacing;
use nova_parser::utils::open::{link_location, open_document};
use nova_parser::utils::path::is_url;
use nova_schematic::{EditError, Editor, Tool, to_pdf, to_svg};

use crate::canvas::{Gesture, View};
use crate::chooser::{Choice, Chooser, catalog};
use crate::details::Details;
use crate::{Document, Recent};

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
    Quit,
    Export(Export),
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Rotate,
    Flip,
    Cancel,
    Tool(Tool),
    ChooseSymbol,
    Annotate,
    Check,
    ZoomIn,
    ZoomOut,
    ZoomToFit,
    /// Goes to where this many steps were taken.
    GoTo(usize),
    /// Selects and shows what a finding is about.
    Show(Vec<Id>),
    /// Opens a link of a library symbol: the symbol and the target.
    OpenLink(String, String),
}

/// What a schematic can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    /// A vector picture.
    Svg,
    /// A page to print.
    Pdf,
    /// The parts and what connects them.
    Netlist,
}

impl Export {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Export::Svg => "svg",
            Export::Pdf => "pdf",
            Export::Netlist => "net",
        }
    }
}

/// A question or message that is in the way until answered.
#[derive(Debug)]
pub(crate) enum Dialog {
    /// The design has unsaved changes and the action would lose them.
    Unsaved(Action),
    Error(String),
    /// What an import left out or changed.
    Notes(String),
    /// Everything about one symbol.
    Symbol(Box<Details>),
    /// Which symbol to place.
    Choose(Chooser),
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
        }
    }
}

/// The window of the editor.
pub struct NovaApp {
    pub(crate) document: Option<Document>,
    pub(crate) recent: Recent,
    pub(crate) view: View,
    pub(crate) gesture: Gesture,
    /// What happened last, shown at the bottom.
    pub(crate) message: String,
    pub(crate) dialog: Option<Dialog>,
    /// What the rules check found, and the state of the design then.
    pub(crate) findings: Option<(u64, Vec<Finding>)>,
    pub(crate) catalog: Vec<Choice>,
    /// The folder of each library, for data sheets named by a path.
    library_folders: Vec<(String, PathBuf)>,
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
}

impl NovaApp {
    /// A window with nothing open. `config` is the folder for the list of
    /// recent projects; without one the list is forgotten at the end.
    pub fn new(config: Option<PathBuf>) -> Self {
        NovaApp {
            document: None,
            recent: Recent::load(config.map(|folder| folder.join("recent"))),
            view: View::default(),
            gesture: Gesture::None,
            message: String::new(),
            dialog: None,
            findings: None,
            catalog: Vec::new(),
            library_folders: Vec::new(),
            last_symbol: None,
            label_name: String::new(),
            focus_label: false,
            fields: Fields::default(),
            cursor: None,
            quitting: false,
            title: String::new(),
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

    /// Where a point of the sheet is on the screen.
    pub fn screen_position(&self, point: Point) -> egui::Pos2 {
        self.view.to_screen(point)
    }

    fn is_changed(&self) -> bool {
        self.editor().is_some_and(Editor::is_changed)
    }

    /// Shows an error until the user closes it.
    fn report(&mut self, error: String) {
        self.message = error.lines().next().unwrap_or_default().to_string();
        self.dialog = Some(Dialog::Error(error));
    }

    /// Opens a project, given its folder or its `.nva_prj` file.
    pub fn open(&mut self, path: &Path) {
        // Opening the open project reads it again, which needs its lock.
        let open = self.document.as_ref().map(|document| {
            let lock = lock_path(document.manifest()).ok();
            lock.and_then(|lock| lock.canonicalize().ok())
        });
        let wanted = lock_path(path)
            .ok()
            .and_then(|lock| lock.canonicalize().ok());
        if wanted.is_some() && open == Some(wanted) {
            self.document = None;
        }
        match Document::open(path) {
            Ok(document) => self.adopt(document),
            Err(error) => self.report(error),
        }
    }

    /// Creates a project in a new folder and opens it.
    pub fn create(&mut self, folder: &Path) {
        match Document::create(folder) {
            Ok(document) => self.adopt(document),
            Err(error) => self.report(error),
        }
    }

    /// Makes a project of a design of another program in a new folder, opens
    /// it and shows what was left out.
    pub fn import(&mut self, file: &Path, folder: &Path) {
        match Document::import(file, folder) {
            Ok((document, notes)) => {
                self.adopt(document);
                if !notes.is_empty() {
                    self.dialog = Some(Dialog::Notes(notes.join("\n")));
                }
            }
            Err(error) => self.report(error),
        }
    }

    fn adopt(&mut self, document: Document) {
        self.recent.add(document.manifest());
        self.catalog = catalog(&document.editor.project().libraries);
        self.library_folders = library_folders(&document);
        self.last_symbol = None;
        self.message = format!("Opened {}", document.name());
        self.document = Some(document);
        self.findings = None;
        self.fields = Fields::default();
        self.gesture = Gesture::None;
        self.view = View::default();
        self.view.fit_pending = true;
    }

    /// Saves the open project. Returns whether it is saved.
    pub fn save(&mut self) -> bool {
        self.commit_fields();
        let Some(document) = &mut self.document else {
            return false;
        };
        match document.save() {
            Ok(()) => {
                self.message = format!("Saved {}", document.name());
                true
            }
            Err(error) => {
                self.report(error);
                false
            }
        }
    }

    /// Writes the schematic to `path` in another form.
    pub fn export(&mut self, kind: Export, path: &Path) {
        match self.try_export(kind, path) {
            Ok(()) => self.message = format!("Wrote {}", path.display()),
            Err(error) => self.report(error),
        }
    }

    fn try_export(&self, kind: Export, path: &Path) -> Result<(), String> {
        let editor = self.editor().ok_or("no project is open")?;
        let extension = path.extension().and_then(|found| found.to_str());
        if extension.is_some_and(|found| found.to_ascii_lowercase().starts_with("nva")) {
            return Err(format!(
                "{}: an export must not be written over a design file",
                path.display()
            ));
        }
        let text = match kind {
            Export::Svg => to_svg(editor.drawing()),
            Export::Pdf => to_pdf(editor.drawing()),
            Export::Netlist => {
                let problems = nova_core::netlist_errors(editor.project());
                if !problems.is_empty() {
                    let messages: Vec<&str> = (problems.iter())
                        .map(|finding| finding.message.as_str())
                        .collect();
                    return Err(format!("Not written:\n{}", messages.join("\n")));
                }
                serialize_netlist(editor.project())
            }
        };
        write_replacing(path, &text).map_err(|error| format!("{}: {error}", path.display()))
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

    /// Runs the action, or first asks about unsaved changes it would lose.
    pub(crate) fn request(&mut self, action: Action, ctx: &egui::Context) {
        let discards = matches!(
            action,
            Action::New
                | Action::Open
                | Action::Import
                | Action::OpenPath(_)
                | Action::CloseProject
                | Action::Quit
        );
        if discards {
            self.commit_fields();
            if self.is_changed() {
                self.dialog = Some(Dialog::Unsaved(action));
                return;
            }
        }
        self.perform(action, ctx);
    }

    pub(crate) fn perform(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::New => {
                let dialog = rfd::FileDialog::new()
                    .set_title("New project: a folder of this name is made")
                    .set_file_name("untitled");
                if let Some(folder) = dialog.save_file() {
                    self.create(&folder);
                }
            }
            Action::Open => {
                let dialog = rfd::FileDialog::new()
                    .set_title("Open project")
                    .add_filter("Nova project", &["nva_prj"]);
                if let Some(file) = dialog.pick_file() {
                    self.open(&file);
                }
            }
            Action::Import => {
                let endings = ["kicad_pro", "kicad_sch", "kicad_pcb", "sch", "brd"];
                let dialog = rfd::FileDialog::new()
                    .set_title("Import a design of KiCad or EAGLE")
                    .add_filter("KiCad and EAGLE", &endings);
                let Some(file) = dialog.pick_file() else {
                    return;
                };
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                let dialog = rfd::FileDialog::new()
                    .set_title("New project: a folder of this name is made")
                    .set_file_name(name);
                if let Some(folder) = dialog.save_file() {
                    self.import(&file, &folder);
                }
            }
            Action::OpenPath(path) => self.open(&path),
            Action::Save => {
                self.save();
            }
            Action::CloseProject => {
                self.document = None;
                self.message.clear();
            }
            Action::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Action::Export(kind) => {
                let Some(document) = &self.document else {
                    return;
                };
                let name = format!("{}.{}", document.name(), kind.extension());
                let dialog = rfd::FileDialog::new()
                    .set_title("Export")
                    .set_directory(document.folder())
                    .set_file_name(name);
                if let Some(file) = dialog.save_file() {
                    self.export(kind, &file);
                }
            }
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
            Action::GoTo(position) => self.edit(|editor| editor.go_to(position)),
            Action::Copy => self.copy(ctx),
            Action::Cut => {
                self.copy(ctx);
                self.edit(Editor::cut);
            }
            Action::Paste => {
                let at = self.cursor.unwrap_or_else(|| self.view.middle());
                let at = nova_schematic::snap(at, nova_schematic::GRID);
                self.edit(|editor| editor.paste(at));
            }
            Action::Duplicate => self.edit(Editor::duplicate),
            Action::Delete => self.edit(Editor::delete_selection),
            Action::Rotate => self.edit(Editor::rotate),
            Action::Flip => self.edit(Editor::flip),
            Action::SelectAll => {
                if let Some(editor) = self.editor_mut() {
                    editor.select_all();
                }
            }
            Action::Cancel => {
                // What is being dragged is put back first.
                if std::mem::take(&mut self.gesture) == Gesture::None
                    && let Some(editor) = self.editor_mut()
                {
                    editor.cancel();
                }
            }
            Action::Tool(tool) => {
                let tool = match tool {
                    Tool::Label { kind, .. } => {
                        let name = match kind {
                            LabelKind::Power => "VCC".to_string(),
                            LabelKind::Ground => "GND".to_string(),
                            LabelKind::Signal => self.label_name.clone(),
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
            Action::ChooseSymbol => {
                self.commit_fields();
                let chooser = Chooser::new(&self.catalog, self.last_symbol.clone());
                self.dialog = Some(Dialog::Choose(chooser));
            }
            Action::Annotate => self.edit(|editor| editor.annotate(false)),
            Action::Check => {
                let checked = (self.editor())
                    .map(|editor| (editor.revision(), nova_core::erc(editor.project())));
                if let Some((_, found)) = &checked {
                    self.message = match found.len() {
                        0 => "No problems found".to_string(),
                        1 => "1 problem found".to_string(),
                        count => format!("{count} problems found"),
                    };
                    self.findings = checked;
                }
            }
            Action::ZoomIn => self.view.zoom(1.25),
            Action::ZoomOut => self.view.zoom(0.8),
            Action::ZoomToFit => self.view.fit_pending = true,
            Action::Show(ids) => {
                let Some(editor) = self.editor_mut() else {
                    return;
                };
                editor.select(ids);
                let selected: Vec<Id> = editor.selection().iter().copied().collect();
                let middle = selected
                    .first()
                    .and_then(|&id| editor.drawing().bounds_of(id));
                if let Some((low, high)) = middle {
                    self.view.center_on(Point {
                        x: low.x / 2 + high.x / 2,
                        y: low.y / 2 + high.y / 2,
                    });
                }
            }
            Action::OpenLink(lib, target) => {
                if let Err(error) = self.open_link(&lib, &target, ctx) {
                    self.report(error);
                }
            }
        }
    }

    fn copy(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.editor_mut() else {
            return;
        };
        if editor.copy() {
            // With nothing on the clipboard of the system, its paste key
            // would not reach the program.
            let count = editor.selection().len();
            ctx.copy_text(format!("{count} objects copied in Nova"));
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
        let folder = (self.library_folders.iter())
            .find(|(name, _)| name == library)
            .map_or(Path::new(""), |(_, folder)| folder);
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

    /// Turns keys into actions. Keys typed into a text field are left to it.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        const COMMAND: Modifiers = Modifiers::COMMAND;
        const SHIFT_COMMAND: Modifiers = Modifiers {
            shift: true,
            ..Modifiers::COMMAND
        };
        // Those with Shift come first, as a key without it matches them too.
        let files = [
            (SHIFT_COMMAND, Key::Z, Action::Redo),
            (COMMAND, Key::N, Action::New),
            (COMMAND, Key::O, Action::Open),
            (COMMAND, Key::S, Action::Save),
            (COMMAND, Key::Q, Action::Quit),
        ];
        let mut actions = Vec::new();
        let mut take = |ctx: &egui::Context, keys: &[(Modifiers, Key, Action)]| {
            for (modifiers, key, action) in keys {
                let shortcut = KeyboardShortcut::new(*modifiers, *key);
                if ctx.input_mut(|input| input.consume_shortcut(&shortcut)) {
                    actions.push(action.clone());
                }
            }
        };
        take(ctx, &files);
        let typing = ctx.text_edit_focused();
        if !typing && self.document.is_some() {
            let label = |kind| {
                Action::Tool(Tool::Label {
                    name: String::new(),
                    kind,
                })
            };
            let none = Modifiers::NONE;
            take(
                ctx,
                &[
                    (COMMAND, Key::Z, Action::Undo),
                    (COMMAND, Key::Y, Action::Redo),
                    (COMMAND, Key::A, Action::SelectAll),
                    (COMMAND, Key::D, Action::Duplicate),
                    (COMMAND, Key::Plus, Action::ZoomIn),
                    (COMMAND, Key::Equals, Action::ZoomIn),
                    (COMMAND, Key::Minus, Action::ZoomOut),
                    (none, Key::Escape, Action::Cancel),
                    (none, Key::Delete, Action::Delete),
                    (none, Key::Backspace, Action::Delete),
                    (none, Key::Home, Action::ZoomToFit),
                    (none, Key::W, Action::Tool(Tool::Wire { from: None })),
                    (none, Key::L, label(LabelKind::Signal)),
                    (none, Key::Q, Action::Tool(Tool::NoConnect)),
                    (none, Key::R, Action::Rotate),
                    (none, Key::F, Action::Flip),
                    (none, Key::P, Action::ChooseSymbol),
                ],
            );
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

    /// Keeps the title, and asks before closing loses changes.
    fn watch_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested()) && !self.quitting {
            self.commit_fields();
            if self.is_changed() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(Action::Quit));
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
                format!("{}{mark} - Nova", document.name())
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.watch_window(&ctx);
        self.shortcuts(&ctx);
        let mut actions = Vec::new();
        self.panels(ui, &mut actions);
        for action in actions {
            self.request(action, &ctx);
        }
        self.dialogs(&ctx);
        self.show_title(&ctx);
    }
}

/// The folder of each library of the project, by the name of the library.
fn library_folders(document: &Document) -> Vec<(String, PathBuf)> {
    // The project was just read, so this reads fine as well.
    let files = load_libraries(document.manifest()).unwrap_or_default();
    let mut folders = Vec::new();
    for file in files {
        let folder = file
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        match file.library {
            Library::Symbols(library) => folders.push((library.name, folder)),
            Library::Modules(modules) => {
                let names = modules.into_iter().map(|module| module.name);
                folders.extend(names.map(|name| (name, folder.clone())));
            }
            Library::Footprint(_) => {}
        }
    }
    folders
}
