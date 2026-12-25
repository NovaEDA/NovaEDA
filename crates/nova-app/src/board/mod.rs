//! The board of the design, which is shown in the place of the sheet.

mod canvas;
mod check;
mod fabricate;
mod fields;
mod lengths;
mod panels;
mod rules;
mod setup;
mod tools;
mod update;

use std::collections::BTreeSet;

use eframe::egui::{self, Popup};
use nova_core::{Id, Layer, Point, Project, left_out_parts};
use nova_layout::{BoardEditor, BoardItem, DrawnAs, Step, copy_layout};

use crate::app::{Action, NovaApp};
use crate::canvas::{Gesture, View};
use crate::language::Texts;
use crate::panels::Values;
use crate::settings::Settings;

use canvas::Pictures;
use check::Faults;
use lengths::Lengths;
use tools::Last;

pub(crate) use fabricate::{Fabricated, Fabricating, sheet_name};
pub(crate) use lengths::Typed;
pub(crate) use panels::film_name;
use rules::Counting;
pub(crate) use setup::{SetUp, Setup};
pub(crate) use tools::{ToolKind, modes};
pub(crate) use update::{Updated, Updating};

/// The board as it is shown. It stays as it is while the sheet is in front.
#[derive(Debug)]
pub(crate) struct BoardPage {
    is_shown: bool,
    editor: BoardEditor,
    pub(crate) view: View,
    pictures: Pictures,
    values: Values<BoardItem>,
    last: Last,
    /// What is wrong with the board, once that was asked for.
    faults: Option<Faults>,
    /// How long the nets are, while that is listed.
    lengths: Option<Lengths>,
    /// How tracks are bent, as it was typed.
    typed: Typed,
    /// The rules that count for what is selected, once they were shown.
    counting: Option<Counting>,
    /// The parts that are not put on it, and the state of the design then.
    left_out: Option<(u64, BTreeSet<Id>)>,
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

    /// Looks at the board, whether it is in front or not.
    fn prepare_board(&mut self) {
        let Some(document) = &self.document else {
            return;
        };
        if self.board.is_none() {
            let editor = &document.editor;
            let mut editor = BoardEditor::new(editor.project(), editor.revision());
            editor.set_grid(self.settings.grid);
            editor.set_trailing(self.settings.is_trailing);
            editor.set_mode(self.settings.mode);
            let mut view = View::new(editor.grid());
            view.fit_pending = true;
            self.board = Some(BoardPage {
                is_shown: false,
                editor,
                view,
                pictures: Pictures::default(),
                values: Values::default(),
                counting: None,
                left_out: None,
                last: Last::default(),
                faults: None,
                lengths: None,
                typed: Typed::default(),
            });
        }
    }

    /// Goes to the board or back to the sheet.
    fn show_board(&mut self, is_shown: bool) {
        if self.document.is_none() {
            return;
        }
        self.prepare_board();
        self.commit_fields();
        self.link_sides();
        if let Some(page) = &mut self.board {
            page.is_shown = is_shown;
        }
        self.know_picked();
        self.gesture = Gesture::None;
        self.cursor = None;
    }

    /// Works on the other one of the sheet and the board, while both are
    /// shown, once it is clicked.
    pub(crate) fn change_sides(&mut self, ctx: &egui::Context) {
        let is_covered = self.page.is_some() || self.plots.is_some() || self.dialog.is_some();
        if !self.is_split || is_covered || Popup::is_any_open(ctx) {
            return;
        }
        let Some(page) = &self.board else {
            return;
        };
        let behind = match page.is_shown {
            true => &self.view,
            false => &page.view,
        };
        let pressed = ctx.input(|input| {
            let pointer = &input.pointer;
            pointer
                .any_pressed()
                .then(|| pointer.interact_pos())
                .flatten()
        });
        if pressed.is_some_and(|at| behind.rect().contains(at)) {
            self.show_board(!page.is_shown);
        }
    }

    /// Makes a step of what the editor of the board says.
    fn change_board(&mut self, change: impl FnOnce(&mut BoardEditor, &Project) -> Option<Step>) {
        self.act_on_board(|board, project| Ok(change(board, project)));
    }

    /// The same for what may not be possible, which is then said.
    fn act_on_board(
        &mut self,
        act: impl FnOnce(&mut BoardEditor, &Project) -> Result<Option<Step>, String>,
    ) {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return;
        };
        if let Err(error) = page.act(&mut document.editor, act) {
            self.message = error;
        }
    }

    /// Works on another layer of the board. A route that is begun goes on
    /// there from where the pointer is.
    fn work_on(&mut self, layer: Layer) {
        let Some(page) = &self.board else {
            return;
        };
        let end = page.editor.led_to();
        let at: Point = self.cursor.or(end).unwrap_or_default();
        let reach = page.view.reach();
        self.act_on_board(|board, project| {
            board.go_to_layer(project, at, reach, layer)?;
            Ok(None)
        });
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
        if *action == Action::ToggleSplit {
            self.is_split = !self.is_split;
            self.prepare_board();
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
        let (is_routing, layer) = (page.editor.is_routing(), page.editor.layer());
        match action {
            Action::Undo | Action::Delete if is_routing => {
                page.editor.step_back();
            }
            Action::BoardTool(ToolKind::Via) if is_routing => self.work_on(tools::beyond(layer)),
            Action::BoardTool(kind) => {
                let last = page.last;
                self.change_board(|board, project| {
                    board.set_tool(kind.tool(board, project, last));
                    None
                });
            }
            Action::DrawAs(what) => {
                page.last.drawn_as = *what;
                let last = page.last;
                self.change_board(|board, project| {
                    let kind = ToolKind::for_drawing(board.tool(), *what);
                    board.set_tool(kind.tool(board, project, last));
                    None
                });
            }
            Action::MeasureAs(measure, is_ink) => {
                (page.last.measure, page.last.is_ink) = (*measure, *is_ink);
                let tool = page.editor.measure_tool(*measure, *is_ink);
                page.editor.set_tool(tool);
            }
            Action::BendAs(typed) => self.bend_as(typed),
            Action::ListLengths => self.list_lengths(),
            Action::SetWidth(width) => page.editor.set_width(*width),
            Action::SetMode(mode) => self.change_settings(Settings {
                mode: *mode,
                ..self.settings.clone()
            }),
            Action::Bend => page.editor.bend_otherwise(),
            Action::Finish => self.change_board(BoardEditor::finish),
            Action::Rotate | Action::Flip | Action::Delete if page.editor.is_all_held() => {
                self.message = page.held(&self.texts);
            }
            Action::Rotate => self.change_board(BoardEditor::rotate),
            Action::Flip => self.change_board(BoardEditor::flip),
            Action::Delete => self.change_board(|board, project| board.delete_selection(project)),
            Action::Arrange(how) => {
                self.change_board(|board, project| board.arrange(project, *how));
            }
            Action::Lock => self.change_board(|board, project| board.toggle_lock(project)),
            Action::CopyLayout(twins) => self.change_board(|board, project| {
                let part = board.selection().iter().next()?.id()?;
                copy_layout(project, part, twins)
            }),
            Action::SelectAll => page.editor.select_all(),
            Action::SelectAlike(how) => {
                if let Some(document) = &self.document {
                    page.editor.select_alike(document.editor.project(), *how);
                }
            }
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
            Action::WorkOn(layer) => self.work_on(*layer),
            Action::ShowFilm(film, is_shown) => page.editor.show(*film, *is_shown),
            Action::Highlight => {
                let (at, reach) = (self.cursor, page.view.reach());
                if let (Some(at), Some(document)) = (at, &self.document) {
                    let project = document.editor.project();
                    let net = page.editor.net_at(project, at, reach);
                    page.editor.set_highlight(net);
                }
            }
            Action::Check => self.check_the_board(),
            Action::SetUpBoard => self.ask_to_set_up(),
            Action::ShowFault(number) => page.go_to_fault(*number),
            // These are about the sheet, which is out of sight.
            Action::Cut
            | Action::Copy
            | Action::Paste
            | Action::Duplicate
            | Action::Tool(_)
            | Action::Draw(_)
            | Action::ChooseSymbol
            | Action::Annotate
            | Action::Details(_)
            | Action::Show(_) => {}
            _ => return false,
        }
        true
    }
}

impl BoardPage {
    /// What figures that are drawn become.
    pub(crate) fn drawn_as(&self) -> DrawnAs {
        self.last.drawn_as
    }

    /// Whether it is worked on, if nothing covers it.
    pub(crate) fn is_in_front(&self) -> bool {
        self.is_shown
    }

    pub(crate) fn editor(&self) -> &BoardEditor {
        &self.editor
    }

    pub(crate) fn editor_mut(&mut self) -> &mut BoardEditor {
        &mut self.editor
    }

    /// Says that what is selected is locked.
    fn held(&self, texts: &Texts) -> String {
        match self.editor.selection().len() {
            1 => texts.board.held.clone(),
            _ => texts.board.all_held.clone(),
        }
    }

    /// Looks at the design as it is now.
    pub(crate) fn follow(&mut self, editor: &nova_schematic::Editor) {
        self.editor.follow(editor.project(), editor.revision());
        let revision = editor.revision();
        if (self.left_out.as_ref()).is_none_or(|(of, _)| *of != revision) {
            let project = editor.project().in_variant(editor.variant());
            self.left_out = Some((revision, left_out_parts(&project)));
        }
    }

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
        self.act(editor, |board, project| Ok(change(board, project)))
    }

    /// The same for what may not be possible.
    fn act(
        &mut self,
        editor: &mut nova_schematic::Editor,
        act: impl FnOnce(&mut BoardEditor, &Project) -> Result<Option<Step>, String>,
    ) -> Result<(), String> {
        self.editor.follow(editor.project(), editor.revision());
        let Some(step) = act(&mut self.editor, editor.project())? else {
            return Ok(());
        };
        (editor.execute(step.name, step.commands)).map_err(|error| error.to_string())?;
        self.editor.follow(editor.project(), editor.revision());
        Ok(())
    }
}
