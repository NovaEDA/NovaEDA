//! The board of the design, which is shown in the place of the sheet.

mod canvas;
mod fields;
mod panels;
mod update;

use nova_core::Project;
use nova_layout::{BoardEditor, BoardItem, Step};

use crate::app::{Action, NovaApp};
use crate::canvas::{Gesture, View};
use crate::language::Texts;
use crate::panels::Values;

use canvas::Pictures;

pub(crate) use update::{Updated, Updating};

/// The board as it is shown. It stays as it is while the sheet is in front.
#[derive(Debug)]
pub(crate) struct BoardPage {
    is_shown: bool,
    editor: BoardEditor,
    pub(crate) view: View,
    pictures: Pictures,
    values: Values<BoardItem>,
}

impl NovaApp {
    /// The board, while it is in front.
    pub(crate) fn board_page(&self) -> Option<&BoardPage> {
        let is_covered = self.page.is_some();
        (self.board.as_ref()).filter(|page| page.is_shown && !is_covered)
    }

    /// What is done to the board, while it is in front.
    pub fn board_editor(&self) -> Option<&BoardEditor> {
        self.board_page().map(|page| &page.editor)
    }

    /// Goes to the board or back to the sheet.
    fn show_board(&mut self, is_shown: bool) {
        let Some(document) = &self.document else {
            return;
        };
        if is_shown && self.board.is_none() {
            let editor = &document.editor;
            let editor = BoardEditor::new(editor.project(), editor.revision());
            let mut view = View::new(editor.grid());
            view.fit_pending = true;
            self.board = Some(BoardPage {
                is_shown,
                editor,
                view,
                pictures: Pictures::default(),
                values: Values::default(),
            });
        }
        self.commit_fields();
        if let Some(page) = &mut self.board {
            page.is_shown = is_shown;
        }
        self.gesture = Gesture::None;
        self.cursor = None;
    }

    /// Makes a step of what the editor of the board says.
    fn change_board(&mut self, change: impl FnOnce(&mut BoardEditor, &Project) -> Option<Step>) {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return;
        };
        if let Err(error) = page.change(&mut document.editor, change) {
            self.message = error;
        }
    }

    /// Puts what was typed in the panel on the board. Returns whether that was
    /// possible, and says why if it was not.
    pub(crate) fn commit_board(&mut self) -> bool {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return true;
        };
        if let Err(error) = page.commit(&mut document.editor, &self.texts) {
            self.message = error;
            return false;
        }
        true
    }

    /// Does what was asked for to the board. Returns `false` if that is not in
    /// front, or if it is about something else.
    pub(crate) fn perform_on_board(&mut self, action: &Action) -> bool {
        if *action == Action::ToggleBoard {
            self.show_board(self.board_page().is_none());
            return true;
        }
        if *action == Action::UpdateBoard {
            self.ask_to_update();
            return true;
        }
        if self.board_page().is_none() {
            return false;
        }
        if *action != Action::Cancel && !self.commit_board() {
            // Said why; doing more would hide it.
            return true;
        }
        let Some(page) = &mut self.board else {
            return false;
        };
        match action {
            Action::Rotate => self.change_board(BoardEditor::rotate),
            Action::Flip => self.change_board(BoardEditor::flip),
            Action::Delete => self.change_board(|board, project| board.delete_selection(project)),
            Action::SelectAll => page.editor.select_all(),
            Action::Cancel => {
                // What is being dragged is put back first.
                if std::mem::take(&mut self.gesture) == Gesture::None {
                    page.editor.cancel();
                }
            }
            Action::ZoomIn => page.view.zoom(1.25),
            Action::ZoomOut => page.view.zoom(0.8),
            Action::ZoomToFit => page.view.fit_pending = true,
            Action::SetGrid(grid) => page.editor.set_grid(*grid),
            Action::WorkOn(layer) => page.editor.set_layer(*layer),
            Action::ShowFilm(film, is_shown) => page.editor.show(*film, *is_shown),
            // These are about the sheet, which is out of sight.
            Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::Duplicate
            | Action::Tool(_)
            | Action::ChooseSymbol
            | Action::Annotate
            | Action::Check
            | Action::Highlight
            | Action::Show(_) => {}
            _ => return false,
        }
        true
    }
}

impl BoardPage {
    /// Puts what was typed in the panel on the board.
    fn commit(&mut self, editor: &mut nova_schematic::Editor, texts: &Texts) -> Result<(), String> {
        let step = fields::commit(&mut self.values, &self.editor, editor.project(), texts)?;
        self.change(editor, |_, _| step)
    }

    /// Makes a step of what the editor of the board says.
    fn change(
        &mut self,
        editor: &mut nova_schematic::Editor,
        change: impl FnOnce(&mut BoardEditor, &Project) -> Option<Step>,
    ) -> Result<(), String> {
        self.editor.follow(editor.project(), editor.revision());
        let Some(step) = change(&mut self.editor, editor.project()) else {
            return Ok(());
        };
        (editor.execute(step.name, step.commands)).map_err(|error| error.to_string())?;
        self.editor.follow(editor.project(), editor.revision());
        Ok(())
    }
}
