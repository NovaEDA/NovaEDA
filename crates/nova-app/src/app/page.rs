//! What is drawn in the place of the sheet or the board: a symbol or a
//! footprint of a library.

use nova_core::{Array, Point, Steps};
use nova_schematic::GRID;

use super::{Action, Dialog, NovaApp, Window};
use crate::canvas::{Gesture, View};
use crate::footprint::FootprintPage;
use crate::panels::{Offer, Repeat, Target, Wanted};
use crate::symbol::SymbolPage;

/// What is open in the place of the sheet or the board.
#[derive(Debug)]
pub(crate) enum Page {
    Symbol(SymbolPage),
    Footprint(FootprintPage),
}

/// Does the same with the editor of any page.
macro_rules! with_editor {
    ($page:expr, $editor:ident => $body:expr) => {
        match $page {
            Page::Symbol(SymbolPage {
                editor: $editor, ..
            }) => $body,
            Page::Footprint(FootprintPage {
                editor: $editor, ..
            }) => $body,
        }
    };
}

impl Page {
    /// What the project calls it.
    pub(crate) fn name(&self) -> String {
        match self {
            Page::Symbol(page) => page.lib(),
            Page::Footprint(page) => page.editor.footprint().name.clone(),
        }
    }

    /// Whether it is of the same thing as another one.
    fn is_same(&self, other: &Page) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other) && self.name() == other.name()
    }

    pub(crate) fn view(&self) -> &View {
        match self {
            Page::Symbol(page) => &page.view,
            Page::Footprint(page) => &page.view,
        }
    }

    fn view_mut(&mut self) -> &mut View {
        match self {
            Page::Symbol(page) => &mut page.view,
            Page::Footprint(page) => &mut page.view,
        }
    }

    pub(crate) fn is_changed(&self) -> bool {
        with_editor!(self, editor => editor.steps().is_changed())
    }

    /// How many of its pieces are selected.
    pub(crate) fn selected_count(&self) -> usize {
        with_editor!(self, editor => editor.selection().len())
    }

    /// The names of its steps in the order they were taken, and how many of
    /// them are in effect.
    pub(crate) fn steps(&self) -> (Vec<&str>, usize) {
        fn names<T: PartialEq>(steps: &Steps<T>) -> (Vec<&str>, usize) {
            let mut names: Vec<&str> = steps.undo_names().collect();
            names.reverse();
            names.extend(steps.redo_names());
            (names, steps.position())
        }
        with_editor!(self, editor => names(editor.steps()))
    }

    /// Where it goes under another name, to begin with.
    fn target(&self) -> Target {
        match self {
            Page::Symbol(page) => {
                let name = page.editor.symbol().name.clone();
                Target::of_symbol(page.library.clone(), page.group.clone(), name, true)
            }
            Page::Footprint(page) => {
                Target::of_footprint(page.editor.footprint().name.clone(), true)
            }
        }
    }
}

impl NovaApp {
    /// Whether something with changes that are not saved is open in the place
    /// of the sheet.
    pub(crate) fn is_page_changed(&self) -> bool {
        self.here.page.as_ref().is_some_and(Page::is_changed)
    }

    /// Opens something in the place of the sheet or the board. Something that
    /// is open in another window already is only shown there, as what is saved
    /// in one of them would be lost by the other.
    pub(crate) fn show_page(&mut self, mut page: Page) {
        self.commit_fields();
        let others = Window::ALL.into_iter().filter(|it| *it != self.window);
        let holder = others.into_iter().find(|window| {
            let open = self.state(*window).page.as_ref();
            open.is_some_and(|open| open.is_same(&page))
        });
        if let Some(holder) = holder {
            self.open_window(holder);
            return;
        }
        self.here.gesture = Gesture::None;
        self.here.cursor = None;
        self.here.message.clear();
        page.view_mut().fit_pending = true;
        self.here.page = Some(page);
    }

    /// Goes back to the sheet.
    pub(crate) fn leave_page(&mut self) {
        if self.here.page.take().is_some() {
            self.here.gesture = Gesture::None;
            self.here.cursor = None;
        }
    }

    /// Puts what was typed in the panel into what is open in the place of the
    /// sheet. Returns whether that was possible, and says why if it was not.
    pub(crate) fn commit_page(&mut self) -> bool {
        let result = match &mut self.here.page {
            None => Ok(()),
            Some(Page::Symbol(page)) => page.commit(&self.texts),
            Some(Page::Footprint(page)) => page.commit(&self.texts),
        };
        if let Err(error) = result {
            self.here.message = error;
            return false;
        }
        true
    }

    /// Writes the open symbol or footprint into the libraries of the project.
    /// Returns whether it is saved.
    pub fn save_page(&mut self) -> bool {
        self.commit_page()
            && match self.here.page {
                None => false,
                Some(Page::Symbol(_)) => self.save_symbol(),
                Some(Page::Footprint(_)) => self.save_footprint(),
            }
    }

    /// Does what was asked for to what is open in the place of the sheet.
    /// Returns `false` if there is nothing, or if it is about something else.
    pub(super) fn perform_on_page(&mut self, action: &Action) -> bool {
        if self.here.page.is_none() {
            return false;
        }
        if *action != Action::Cancel && !self.commit_page() {
            // Said why; doing more would hide it.
            return true;
        }
        if self.perform_on_symbol(action) || self.perform_on_footprint(action) {
            return true;
        }
        let Some(page) = &mut self.here.page else {
            return false;
        };
        match action {
            Action::Undo => {
                with_editor!(page, editor => editor.undo());
            }
            Action::Redo => {
                with_editor!(page, editor => editor.redo());
            }
            Action::GoTo(position) => {
                with_editor!(page, editor => editor.go_to(*position));
            }
            Action::Duplicate => with_editor!(page, editor => editor.duplicate()),
            Action::Repeat if with_editor!(page, editor => editor.selection().is_empty()) => {
                self.here.message = self.texts.properties.nothing.clone();
            }
            Action::Repeat => {
                let square = |pitch| Point { x: pitch, y: pitch };
                let (columns, rows, pitch, center) = match page {
                    // Pins are one below the other, and never around a point.
                    Page::Symbol(_) => (1, 2, 2 * GRID, None),
                    Page::Footprint(_) => (2, 1, GRID, Some(Point::default())),
                };
                let repeat = Repeat::new(Offer {
                    columns,
                    rows,
                    pitch: square(pitch),
                    center,
                    parts: 0,
                    is_all_parts: false,
                });
                self.here.dialog = Some(Dialog::Repeat(repeat));
            }
            Action::Delete => with_editor!(page, editor => editor.delete_selection()),
            Action::SelectAll => with_editor!(page, editor => editor.select_all()),
            Action::Rotate => with_editor!(page, editor => editor.rotate()),
            Action::Flip => with_editor!(page, editor => editor.flip()),
            Action::Arrange(how) => with_editor!(page, editor => editor.arrange(*how)),
            Action::Cancel => match std::mem::take(&mut self.here.gesture) {
                Gesture::None | Gesture::Draw => with_editor!(page, editor => editor.cancel()),
                // What is being dragged is put back first.
                Gesture::Move { .. } | Gesture::Box { .. } => {}
            },
            Action::ZoomIn => page.view_mut().zoom(1.25),
            Action::ZoomOut => page.view_mut().zoom(0.8),
            Action::ZoomToFit => page.view_mut().fit_pending = true,
            Action::Save => {
                self.save_page();
            }
            Action::SaveAs => self.here.dialog = Some(Dialog::Target(page.target())),
            Action::ClosePage => self.leave_page(),
            _ => return false,
        }
        true
    }

    /// Repeats what is selected as often as the user said, or puts it there.
    pub(crate) fn repeat_selected(&mut self, repeat: &Repeat) -> Result<(), String> {
        let wanted = repeat.read(&self.texts)?;
        let Wanted { array, .. } = wanted;
        match (&mut self.here.page, array) {
            (None, _) => self.repeat_on_board(wanted),
            (Some(Page::Footprint(page)), _) => {
                (page.editor.repeat(&array)).map_err(|error| error.to_string())
            }
            (
                Some(Page::Symbol(page)),
                Array::Grid {
                    columns,
                    rows,
                    pitch,
                },
            ) => (page.editor.repeat(columns, rows, pitch)).map_err(|error| error.to_string()),
            (Some(Page::Symbol(_)), Array::Circle { .. }) => Ok(()),
        }
    }

    /// Goes where the user said: opens something new there, or saves there
    /// what is open.
    pub(crate) fn go_to_target(&mut self, target: &Target) -> Result<(), String> {
        match target.is_footprint {
            true => self.go_to_footprint(target),
            false => self.go_to_symbol(target),
        }
    }
}
