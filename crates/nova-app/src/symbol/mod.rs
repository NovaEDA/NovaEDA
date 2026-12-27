//! Drawing a symbol of a library, in the place of the sheet.

mod canvas;
mod fields;
mod panels;
mod pins;

use nova_core::{Direction, PenKind, SymbolInfo, SymbolLibrary};
use nova_schematic::{SymbolEditor, SymbolTool};

use crate::app::{Action, Dialog, NovaApp, Page};
use crate::canvas::View;
use crate::chooser::{Chooser, Purpose};
use crate::keys::Deed;
use crate::language::Texts;
use crate::panels::{Target, ToolButton, Values};

pub(crate) use pins::{PinTable, Typed};

/// The symbol that is open, and where it is saved.
#[derive(Debug)]
pub(crate) struct SymbolPage {
    pub editor: SymbolEditor,
    pub library: String,
    /// The path of the groups it is in, empty for none.
    pub group: String,
    pub view: View,
    values: Values<usize>,
}

impl SymbolPage {
    /// What a placed symbol calls it, such as `std/Passive/R`.
    pub(crate) fn lib(&self) -> String {
        lib_name(&self.library, &self.group, &self.editor.symbol().name)
    }

    /// Puts what was typed in the panel into the symbol.
    pub(crate) fn commit(&mut self, texts: &Texts) -> Result<(), String> {
        fields::commit(&mut self.values, &mut self.editor, texts)
    }

    /// The drawing tools, in the order they are listed.
    pub(crate) fn tools<'t>(&self, texts: &'t Texts) -> Vec<ToolButton<'t>> {
        let present = ToolKind::of(self.editor.tool());
        let tools = TOOLS.iter().map(|(deed, kind)| ToolButton {
            deed: *deed,
            name: kind.name(texts),
            is_present: *kind == present,
            action: Action::SymbolTool(kind.tool(&self.editor)),
        });
        tools.collect()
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
        self.symbol_page().map(|page| &page.editor)
    }

    fn symbol_page(&self) -> Option<&SymbolPage> {
        match &self.here.page {
            Some(Page::Symbol(page)) => Some(page),
            _ => None,
        }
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
        self.show_page(Page::Symbol(SymbolPage {
            editor: SymbolEditor::new(symbol, inherited),
            library,
            group,
            view: View::default(),
            values: Values::default(),
        }));
    }

    /// Opens a new symbol at the place the user named, or saves the open one
    /// there.
    pub(crate) fn go_to_symbol(&mut self, target: &Target) -> Result<(), String> {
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
        } else if let Some(Page::Symbol(page)) = &mut self.here.page {
            page.editor.move_to(name, inherited);
            page.library = library;
            page.group = group;
            self.save_page();
        }
        Ok(())
    }

    /// Writes the open symbol into its library. Returns whether it is saved.
    pub(crate) fn save_symbol(&mut self) -> bool {
        let (Some(document), Some(Page::Symbol(page))) = (&mut self.document, &mut self.here.page)
        else {
            return false;
        };
        let symbol = page.editor.symbol().clone();
        if let Err(error) = document.save_symbol(&page.library, &page.group, symbol) {
            self.report(error);
            return false;
        }
        page.editor.mark_saved();
        let lib = page.lib();
        self.here.message = self.texts.files.saved.replace("{name}", &lib);
        self.catalog = None;
        self.last_symbol = Some(lib);
        true
    }

    /// Does what was asked for to the open symbol. Returns `false` if there is
    /// none, or if it is about something else.
    pub(crate) fn perform_on_symbol(&mut self, action: &Action) -> bool {
        let is_of_unit = matches!(
            action,
            Action::ShowUnit(_)
                | Action::AddUnit(_)
                | Action::DeleteUnit(_)
                | Action::MoveToUnit(_)
        );
        // What was typed is about the unit that is still drawn.
        if is_of_unit && !self.commit_page() {
            return true;
        }
        let Some(Page::Symbol(SymbolPage { editor, .. })) = &mut self.here.page else {
            return false;
        };
        match action {
            Action::SymbolTool(tool) => editor.set_tool(tool.clone()),
            Action::SelectShape(index) => {
                editor.set_tool(SymbolTool::Select);
                editor.select([*index]);
            }
            Action::ShowUnit(unit) => editor.show_unit(*unit),
            Action::AddUnit(is_copy) => editor.add_unit(*is_copy),
            Action::DeleteUnit(unit) => editor.delete_unit(*unit),
            Action::MoveToUnit(unit) => editor.move_to_unit(*unit),
            Action::EditPins => self.ask_for_pins(),
            Action::PickFootprint => self.pick_footprint(),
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
        let target = Target::of_symbol(library, group, String::new(), false);
        self.here.dialog = Some(Dialog::Target(target));
    }

    /// Asks which footprint the symbol that is drawn, or else every selected
    /// part, has.
    pub(crate) fn pick_footprint(&mut self) {
        self.commit_fields();
        let Some(editor) = self.editor() else {
            return;
        };
        let chosen = match self.symbol_editor() {
            Some(drawn) => drawn.symbol().footprint.clone(),
            None => (editor.selection().iter())
                .filter_map(|id| editor.symbol_of(*id))
                .find_map(|id| editor.project().schematic.symbols[&id].footprint.clone()),
        };
        let catalog = self.footprint_catalog();
        let chooser = Chooser::new(catalog, Purpose::TakeFootprint, chosen);
        self.here.dialog = Some(Dialog::Choose(chooser));
    }

    /// Gives the footprint to what it was chosen for.
    pub(crate) fn take_footprint(&mut self, name: &str) {
        if let Some(Page::Symbol(page)) = &mut self.here.page {
            let mut symbol = page.editor.symbol().clone();
            symbol.footprint = Some(name.to_string());
            page.editor.set_properties(symbol);
        } else {
            self.edit(|editor| editor.set_footprints(name));
        }
    }

    /// Opens a symbol to draw it, or says why it cannot be.
    pub(crate) fn edit_symbol(&mut self, lib: &str) {
        if let Err(error) = self.open_symbol(lib) {
            self.report(error);
        }
    }
}

/// The drawing tools with their keys, in the order they are listed.
const TOOLS: [(Deed, ToolKind); 8] = [
    (Deed::Cancel, ToolKind::Select),
    (Deed::Pin, ToolKind::Pin),
    (Deed::Line, ToolKind::Pen(PenKind::Line)),
    (Deed::Arc, ToolKind::Pen(PenKind::Arc)),
    (Deed::Circle, ToolKind::Pen(PenKind::Circle)),
    (Deed::Box, ToolKind::Pen(PenKind::Box)),
    (Deed::Polygon, ToolKind::Pen(PenKind::Polygon)),
    (Deed::Text, ToolKind::Pen(PenKind::Text)),
];

/// What a tool is for, whatever is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ToolKind {
    Select,
    Pin,
    Pen(PenKind),
}

impl ToolKind {
    fn of(tool: &SymbolTool) -> Self {
        match tool {
            SymbolTool::Select => ToolKind::Select,
            SymbolTool::Pin { .. } => ToolKind::Pin,
            SymbolTool::Draw(pen) => ToolKind::Pen(pen.kind()),
        }
    }

    /// Such a tool, which goes on from what there is.
    fn tool(self, editor: &SymbolEditor) -> SymbolTool {
        let toward = Direction::Right;
        match self {
            ToolKind::Select => SymbolTool::Select,
            ToolKind::Pin => SymbolTool::Pin { toward },
            ToolKind::Pen(kind) => editor.pen_tool(kind),
        }
    }

    fn name(self, texts: &Texts) -> &str {
        match self {
            ToolKind::Select => &texts.tools.select,
            ToolKind::Pin => &texts.symbol.pin,
            ToolKind::Pen(kind) => texts.shapes.of(kind),
        }
    }
}
