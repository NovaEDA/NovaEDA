//! Opening, saving and exporting projects.

use std::path::{Path, PathBuf};

use nova_parser::parser::netlist::serialize_netlist;
use nova_parser::parser::project::{Library, load_libraries, lock_path};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::{to_pdf, to_svg};

use super::{Dialog, Fields, NovaApp};
use crate::Document;
use crate::canvas::{Gesture, View};
use crate::chooser::catalog;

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

impl NovaApp {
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
        self.message = self.texts.files.opened.replace("{name}", document.name());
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
                self.message = self.texts.files.saved.replace("{name}", document.name());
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
            Ok(()) => {
                let file = path.display().to_string();
                self.message = self.texts.files.wrote.replace("{file}", &file);
            }
            Err(error) => self.report(error),
        }
    }

    fn try_export(&self, kind: Export, path: &Path) -> Result<(), String> {
        let texts = &self.texts.files;
        let editor = self.editor().ok_or(&*texts.no_project)?;
        let extension = path.extension().and_then(|found| found.to_str());
        if extension.is_some_and(|found| found.to_ascii_lowercase().starts_with("nva")) {
            let file = path.display().to_string();
            return Err(texts.over_design.replace("{file}", &file));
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
                    return Err(format!("{}\n{}", texts.not_written, messages.join("\n")));
                }
                serialize_netlist(editor.project())
            }
        };
        write_replacing(path, &text).map_err(|error| format!("{}: {error}", path.display()))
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
