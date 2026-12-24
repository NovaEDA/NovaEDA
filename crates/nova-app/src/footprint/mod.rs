//! Drawing a footprint of a library, in the place of the sheet.

mod canvas;
mod fields;
mod make;
mod panels;

use nova_core::{Footprint, LandKind, PenKind};
use nova_layout::{FootprintEditor, FootprintTool, PieceId, packages};

use crate::app::{Action, Dialog, NovaApp, Page};
use crate::canvas::View;
use crate::chooser::{Chooser, Purpose};
use crate::keys::Deed;
use crate::language::Texts;
use crate::panels::{Target, ToolButton, Values};

pub(crate) use fields::{read_ink, rows_of_ink, shape_name};
pub(crate) use make::{Made, Making};

/// What says how large footprints are shown at first, `0.1mm`.
pub(crate) const UNIT: i64 = 100_000;

/// The footprint that is open.
#[derive(Debug)]
pub(crate) struct FootprintPage {
    pub editor: FootprintEditor,
    /// The one it was made from, whose folder it is saved in.
    beside: Option<String>,
    pub view: View,
    values: Values<PieceId>,
}

impl FootprintPage {
    /// Puts what was typed in the panel into the footprint.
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
            action: Action::FootprintTool(kind.tool(&self.editor)),
        });
        tools.collect()
    }
}

impl NovaApp {
    /// The footprint being drawn, if one is open.
    pub fn footprint_editor(&self) -> Option<&FootprintEditor> {
        self.footprint_page().map(|page| &page.editor)
    }

    fn footprint_page(&self) -> Option<&FootprintPage> {
        match &self.page {
            Some(Page::Footprint(page)) => Some(page),
            _ => None,
        }
    }

    fn footprint(&self, name: &str) -> Option<&Footprint> {
        self.editor()?.project().libraries.footprint(name)
    }

    /// Opens a footprint to draw it, or says why it cannot be.
    pub(crate) fn edit_footprint(&mut self, name: &str) {
        if let Err(error) = self.open_footprint(name) {
            self.report(error);
        }
    }

    fn open_footprint(&mut self, name: &str) -> Result<(), String> {
        let missing = || self.texts.footprint.missing.replace("{name}", name);
        let document = self.document.as_ref().ok_or_else(missing)?;
        document.check_footprint(name)?;
        let footprint = self.footprint(name).ok_or_else(missing)?.clone();
        self.show_footprint(footprint);
        Ok(())
    }

    fn show_footprint(&mut self, footprint: Footprint) {
        let mut editor = FootprintEditor::new(footprint);
        editor.set_grid(self.settings.grid);
        self.show_page(Page::Footprint(FootprintPage {
            editor,
            beside: None,
            view: View::new(UNIT),
            values: Values::default(),
        }));
    }

    /// Asks for the name of a new footprint.
    pub(crate) fn ask_for_new_footprint(&mut self) {
        let target = Target::of_footprint(String::new(), false);
        self.dialog = Some(Dialog::Target(target));
    }

    /// Asks which footprint to draw, with that of the only selected part
    /// chosen.
    pub(crate) fn choose_footprint(&mut self) {
        self.commit_fields();
        let Some(editor) = self.editor() else {
            return;
        };
        let symbols = &editor.project().schematic.symbols;
        let mut selected = editor.selection().iter();
        let chosen = match (selected.next(), selected.next()) {
            (Some(only), None) => symbols.get(only).and_then(|part| part.footprint.clone()),
            _ => None,
        };
        let libraries = &editor.project().libraries;
        let purpose = Purpose::DrawFootprint;
        let chooser = Chooser::of_footprints(libraries, purpose, chosen, &self.texts);
        self.dialog = Some(Dialog::Choose(chooser));
    }

    /// Checks that a footprint of this name can be added to the project.
    fn check_new_footprint(&self, name: &str) -> Result<(), String> {
        if self.footprint(name).is_some() {
            return Err(self.texts.footprint.taken.replace("{name}", name));
        }
        let Some(document) = &self.document else {
            return Err(self.texts.files.no_project.clone());
        };
        document.check_footprint(name)
    }

    /// Adds a footprint that comes with the program to the project, unless
    /// there is one of its name. Returns whether it is there.
    pub(crate) fn bring_footprint(&mut self, name: &str) -> bool {
        if self.footprint(name).is_some() {
            return true;
        }
        let (Some(footprint), Some(document)) = (packages::find(name), &mut self.document) else {
            return false;
        };
        if let Err(error) = document.save_footprint(footprint.clone(), None) {
            self.report(error);
            return false;
        }
        true
    }

    /// Opens a new footprint of the name the user gave, or saves the open one
    /// under it.
    pub(crate) fn go_to_footprint(&mut self, target: &Target) -> Result<(), String> {
        let name = target.name.trim();
        self.check_new_footprint(name)?;
        if !target.is_move {
            self.show_footprint(Footprint {
                name: name.to_string(),
                ..Footprint::default()
            });
        } else if let Some(Page::Footprint(page)) = &mut self.page {
            let known = page.editor.footprint().name.clone();
            page.beside.get_or_insert(known);
            page.editor.rename(name);
            self.save_page();
        }
        Ok(())
    }

    /// Writes the open footprint. Returns whether it is saved.
    pub(crate) fn save_footprint(&mut self) -> bool {
        let (Some(document), Some(Page::Footprint(page))) = (&mut self.document, &mut self.page)
        else {
            return false;
        };
        let footprint = page.editor.footprint().clone();
        let name = footprint.name.clone();
        if let Err(error) = document.save_footprint(footprint, page.beside.as_deref()) {
            self.report(error);
            return false;
        }
        page.beside = None;
        page.editor.mark_saved();
        self.message = self.texts.files.saved.replace("{name}", &name);
        true
    }

    /// Does what was asked for to the open footprint. Returns `false` if there
    /// is none, or if it is about something else.
    pub(crate) fn perform_on_footprint(&mut self, action: &Action) -> bool {
        let Some(Page::Footprint(FootprintPage { editor, .. })) = &mut self.page else {
            return false;
        };
        match action {
            Action::FootprintTool(tool) => editor.set_tool(tool.clone()),
            Action::SelectPiece(id) => {
                editor.set_tool(FootprintTool::Select);
                editor.select([*id]);
            }
            Action::SetGrid(grid) => editor.set_grid(*grid),
            _ => return false,
        }
        true
    }
}

/// The drawing tools with their keys, in the order they are listed.
const TOOLS: [(Deed, ToolKind); 11] = [
    (Deed::Cancel, ToolKind::Select),
    (Deed::Pad, ToolKind::Land(LandKind::Smd)),
    (Deed::ThroughPad, ToolKind::Land(LandKind::Thru)),
    (Deed::Hole, ToolKind::Hole),
    (Deed::Line, ToolKind::Pen(PenKind::Line)),
    (Deed::Arc, ToolKind::Pen(PenKind::Arc)),
    (Deed::Circle, ToolKind::Pen(PenKind::Circle)),
    (Deed::Box, ToolKind::Pen(PenKind::Box)),
    (Deed::Polygon, ToolKind::Pen(PenKind::Polygon)),
    (Deed::Text, ToolKind::Pen(PenKind::Text)),
    (Deed::Courtyard, ToolKind::Courtyard),
];

/// What a tool is for, whatever is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ToolKind {
    Select,
    Land(LandKind),
    Hole,
    Pen(PenKind),
    Courtyard,
}

impl ToolKind {
    fn of(tool: &FootprintTool) -> Self {
        match tool {
            FootprintTool::Select => ToolKind::Select,
            FootprintTool::Land(land) => ToolKind::Land(land.kind),
            FootprintTool::Hole => ToolKind::Hole,
            FootprintTool::Draw { keepout: true, .. } => ToolKind::Courtyard,
            FootprintTool::Draw { pen, .. } => ToolKind::Pen(pen.kind()),
        }
    }

    /// Such a tool, which goes on from what there is.
    fn tool(self, editor: &FootprintEditor) -> FootprintTool {
        match self {
            ToolKind::Select => FootprintTool::Select,
            ToolKind::Land(kind) => editor.land_tool(kind),
            ToolKind::Hole => FootprintTool::Hole,
            ToolKind::Pen(kind) => editor.pen_tool(kind, false),
            ToolKind::Courtyard => editor.pen_tool(PenKind::Box, true),
        }
    }

    fn name(self, texts: &Texts) -> &str {
        let words = &texts.footprint;
        match self {
            ToolKind::Select => &texts.tools.select,
            ToolKind::Land(LandKind::Thru) => &words.through_pad,
            ToolKind::Land(_) => &words.pad,
            ToolKind::Hole => &words.hole,
            ToolKind::Pen(kind) => texts.shapes.of(kind),
            ToolKind::Courtyard => &words.courtyard,
        }
    }
}
