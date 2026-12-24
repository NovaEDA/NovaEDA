//! Drawing a symbol of a library, in the place of the sheet.

mod canvas;
mod fields;
mod panels;
mod target;

use nova_core::{SymbolInfo, SymbolLibrary};
use nova_schematic::{SymbolEditor, SymbolTool};

use crate::app::{Action, Dialog, NovaApp};
use crate::canvas::{Gesture, View};
use crate::chooser::catalog;

use fields::Fields;

pub(crate) use target::{Target, Targeted};

/// The symbol that is open, and where it is saved.
#[derive(Debug)]
pub(crate) struct SymbolPage {
    pub editor: SymbolEditor,
    library: String,
    /// The path of the groups it is in, empty for none.
    group: String,
    pub view: View,
    fields: Fields,
}

impl SymbolPage {
    /// What a placed symbol calls it, such as `std/Passive/R`.
    pub(crate) fn lib(&self) -> String {
        lib_name(&self.library, &self.group, &self.editor.symbol().name)
    }
}

/// The parts of the name of a library symbol, joined.
fn lib_name(library: &str, group: &str, name: &str) -> String {
    match group {
        "" => format!("{library}/{name}"),
        _ => format!("{library}/{group}/{name}"),
    }
}

/// The library and the groups that a library symbol is in.
fn split_lib(lib: &str) -> Option<(&str, &str)> {
    let (library, path) = lib.split_once('/')?;
    Some((
        library,
        path.rsplit_once('/').map_or("", |(group, _)| group),
    ))
}

impl NovaApp {
    /// The symbol being drawn, if one is open.
    pub fn symbol_editor(&self) -> Option<&SymbolEditor> {
        self.symbol.as_ref().map(|page| &page.editor)
    }

    /// Whether a symbol with changes that are not saved is open.
    pub(crate) fn is_symbol_changed(&self) -> bool {
        self.symbol_editor().is_some_and(SymbolEditor::is_changed)
    }

    fn library(&self, name: &str) -> Option<&SymbolLibrary> {
        let libraries = &self.editor()?.project().libraries.symbols;
        libraries.iter().find(|library| library.name == name)
    }

    /// Opens a symbol to draw it.
    fn open_symbol(&mut self, lib: &str) -> Result<(), String> {
        let missing = || self.texts.symbol.missing.replace("{name}", lib);
        let (library, group) = split_lib(lib).ok_or_else(missing)?;
        let document = self.document.as_ref().ok_or_else(missing)?;
        document.check_library(library)?;
        let known = self.library(library).ok_or_else(missing)?;
        let symbol = known.get(&lib[library.len() + 1..]);
        let symbol = symbol.ok_or_else(missing)?.clone();
        let inherited = known.inherited(group);
        self.show_symbol(library.to_string(), group.to_string(), symbol, inherited);
        Ok(())
    }

    fn show_symbol(
        &mut self,
        library: String,
        group: String,
        symbol: SymbolInfo,
        inherited: SymbolInfo,
    ) {
        self.commit_fields();
        self.gesture = Gesture::None;
        self.cursor = None;
        self.message.clear();
        let mut view = View::default();
        view.fit_pending = true;
        self.symbol = Some(SymbolPage {
            editor: SymbolEditor::new(symbol, inherited),
            library,
            group,
            view,
            fields: Fields::default(),
        });
    }

    /// Goes back to the sheet.
    pub(crate) fn leave_symbol(&mut self) {
        if self.symbol.take().is_some() {
            self.gesture = Gesture::None;
            self.cursor = None;
        }
    }

    /// Opens a new symbol at the place the user named, or saves the open one
    /// there.
    pub(crate) fn go_to_target(&mut self, target: &Target) -> Result<(), String> {
        let (library, group) = (target.library.trim(), target.group.trim());
        let name = target.name.trim();
        let Some(document) = &self.document else {
            return Err(self.texts.files.no_project.clone());
        };
        document.check_library(library)?;
        let mut known = self.library(library).cloned().unwrap_or(SymbolLibrary {
            name: library.to_string(),
            entries: Vec::new(),
        });
        let lib = lib_name(library, group, name);
        if known.get(&lib[library.len() + 1..]).is_some() {
            return Err(self.texts.symbol.taken.replace("{name}", &lib));
        }
        let inherited = known.inherited(group);
        let symbol = SymbolInfo {
            name: name.to_string(),
            ..SymbolInfo::default()
        };
        // Tried first, so that a name that cannot be is said right here.
        (known.put(group, symbol.clone())).map_err(|error| error.to_string())?;

        let (library, group) = (library.to_string(), group.to_string());
        if !target.is_move {
            self.show_symbol(library, group, symbol, inherited);
        } else if let Some(page) = &mut self.symbol {
            page.editor.move_to(name, inherited);
            page.library = library;
            page.group = group;
            self.save_symbol();
        }
        Ok(())
    }

    /// Writes the open symbol into its library. Returns whether it is saved.
    pub fn save_symbol(&mut self) -> bool {
        if !self.commit_symbol() {
            return false;
        }
        let (Some(document), Some(page)) = (&mut self.document, &mut self.symbol) else {
            return false;
        };
        let symbol = page.editor.symbol().clone();
        if let Err(error) = document.save_symbol(&page.library, &page.group, symbol) {
            self.report(error);
            return false;
        }
        page.editor.mark_saved();
        let lib = page.lib();
        self.message = self.texts.files.saved.replace("{name}", &lib);
        self.catalog = catalog(&document.editor.project().libraries);
        self.last_symbol = Some(lib);
        true
    }

    /// Does what was asked for to the open symbol. Returns `false` if there is
    /// none, or if it is not about the symbol.
    pub(crate) fn perform_on_symbol(&mut self, action: &Action) -> bool {
        if self.symbol.is_none() {
            return false;
        }
        if !matches!(action, Action::Cancel) && !self.commit_symbol() {
            // Said why; doing more would hide it.
            return true;
        }
        let Some(page) = &mut self.symbol else {
            return false;
        };
        let editor = &mut page.editor;
        match action {
            Action::Undo => {
                editor.undo();
            }
            Action::Redo => {
                editor.redo();
            }
            Action::GoTo(position) => editor.go_to(*position),
            Action::Delete => editor.delete_selection(),
            Action::SelectAll => editor.select_all(),
            Action::Rotate => editor.rotate(),
            Action::Flip => editor.flip(),
            Action::SymbolTool(tool) => editor.set_tool(tool.clone()),
            Action::SelectShape(index) => {
                editor.set_tool(SymbolTool::Select);
                editor.select([*index]);
            }
            Action::Cancel => match std::mem::take(&mut self.gesture) {
                Gesture::None | Gesture::Draw => editor.cancel(),
                // What is being dragged is put back first.
                Gesture::Move { .. } | Gesture::Box { .. } => {}
            },
            Action::ZoomIn => page.view.zoom(1.25),
            Action::ZoomOut => page.view.zoom(0.8),
            Action::ZoomToFit => page.view.fit_pending = true,
            Action::Save => {
                self.save_symbol();
            }
            Action::SaveSymbolAs => {
                let name = editor.symbol().name.clone();
                let target = Target::new(page.library.clone(), page.group.clone(), name, true);
                self.dialog = Some(Dialog::Target(target));
            }
            Action::CloseSymbol => self.leave_symbol(),
            _ => return false,
        }
        true
    }

    /// Asks where a new symbol goes.
    pub(crate) fn ask_for_new_symbol(&mut self) {
        let Some(document) = &self.document else {
            return;
        };
        // Beside the one used last, or in the library added last.
        let last = self.last_symbol.as_deref().and_then(split_lib);
        let last = last.filter(|(library, _)| document.check_library(library).is_ok());
        let (library, group) = match last {
            Some((library, group)) => (library.to_string(), group.to_string()),
            None => {
                let library = document.symbol_libraries().last().unwrap_or_default();
                (library.to_string(), String::new())
            }
        };
        let target = Target::new(library, group, String::new(), false);
        self.dialog = Some(Dialog::Target(target));
    }

    /// Opens a symbol to draw it, or says why it cannot be.
    pub(crate) fn edit_symbol(&mut self, lib: &str) {
        if let Err(error) = self.open_symbol(lib) {
            self.report(error);
        }
    }
}
