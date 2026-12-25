//! Undo and redo, with a name for every step.

use crate::{Command, CommandError, Project};

/// The changes made to a design, which can be taken back and made again.
///
/// Every step has a short name. [`undo_names`](History::undo_names) and
/// [`redo_names`](History::redo_names) list them nearest first, like the
/// drop-down lists beside the undo and redo buttons of an office program, and
/// [`go_to`](History::go_to) jumps to any of them.
///
/// The *position* is the number of steps in effect: 0 is the design as it was
/// opened. Clicking entry `n` (from 0) of the undo list is
/// `go_to(position - n - 1)`, and of the redo list `go_to(position + n + 1)`.
///
/// A history belongs to one [`Project`]. Do not change that project except
/// through it.
///
/// # Examples
///
/// ```
/// use nova_core::{FIRST_SHEET, Command, History, Id, Object, Point, Project, Wire};
///
/// let mut project = Project::default();
/// let mut history = History::default();
/// let wire = Wire {
///     sheet: FIRST_SHEET,
///     from: Point { x: 0, y: 0 },
///     to: Point { x: 1_000_000, y: 0 },
/// };
/// history.execute(&mut project, Command::Add(Id::from_u128(1), Object::Wire(wire)))?;
/// assert_eq!(history.undo_names().next(), Some("Add wire"));
///
/// history.go_to(&mut project, 0)?;
/// assert!(project.schematic.wires.is_empty());
/// assert_eq!(history.redo_names().next(), Some("Add wire"));
/// # Ok::<(), nova_core::CommandError>(())
/// ```
#[derive(Debug, Clone)]
pub struct History {
    /// Steps in effect, oldest first. Their commands take them back.
    done: Vec<Step>,
    /// Steps taken back, the next one to redo last. Their commands make them
    /// again.
    undone: Vec<Step>,
    /// The position at the last save, or `None` if the saved design cannot be
    /// reached any more.
    saved: Option<usize>,
}

/// One entry of the lists.
#[derive(Debug, Clone)]
struct Step {
    name: String,
    /// What leads away from the current design, in the order to apply it.
    commands: Vec<Command>,
}

/// An empty history of a design that is as saved.
impl Default for History {
    fn default() -> Self {
        History {
            done: Vec::new(),
            undone: Vec::new(),
            saved: Some(0),
        }
    }
}

impl History {
    /// Applies a command as one step, named by [`Command::name`].
    ///
    /// Steps that were taken back are dropped. A command that changes nothing,
    /// such as moving a symbol to where it is, is not a step and drops nothing.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Command::apply`] and changes nothing.
    pub fn execute(&mut self, project: &mut Project, command: Command) -> Result<(), CommandError> {
        let name = command.name(project);
        self.execute_group(project, name, vec![command])
    }

    /// Applies several commands as one step called `name`, such as
    /// `Delete 3 objects`. Either all of them are applied or none.
    ///
    /// # Errors
    ///
    /// Returns the error of the first command that cannot be applied, after
    /// taking back the ones before it.
    pub fn execute_group(
        &mut self,
        project: &mut Project,
        name: impl Into<String>,
        commands: Vec<Command>,
    ) -> Result<(), CommandError> {
        let commands = apply_all(project, &commands)?;
        if commands.is_empty() {
            return Ok(());
        }
        // The saved design was among the steps that are dropped now.
        if self.saved.is_some_and(|saved| saved > self.done.len()) {
            self.saved = None;
        }
        self.undone.clear();
        self.done.push(Step {
            name: name.into(),
            commands,
        });
        Ok(())
    }

    /// Takes back the last step. Returns `false` if there is none.
    ///
    /// # Errors
    ///
    /// Fails only if the project was changed without this history. The step is
    /// then kept and nothing is changed.
    pub fn undo(&mut self, project: &mut Project) -> Result<bool, CommandError> {
        shift(project, &mut self.done, &mut self.undone)
    }

    /// Makes the last step taken back again. Returns `false` if there is none.
    ///
    /// # Errors
    ///
    /// As [`History::undo`].
    pub fn redo(&mut self, project: &mut Project) -> Result<bool, CommandError> {
        shift(project, &mut self.undone, &mut self.done)
    }

    /// Undoes or redoes until `position` steps are in effect. A position past
    /// the last step means the last step.
    ///
    /// # Errors
    ///
    /// As [`History::undo`]. The steps before the failing one stay undone or
    /// redone, and [`History::position`] tells how far it got.
    pub fn go_to(&mut self, project: &mut Project, position: usize) -> Result<(), CommandError> {
        let position = position.min(self.len());
        while self.position() > position {
            self.undo(project)?;
        }
        while self.position() < position {
            self.redo(project)?;
        }
        Ok(())
    }

    /// Names of the steps that can be taken back, the last one first.
    pub fn undo_names(&self) -> impl Iterator<Item = &str> {
        self.done.iter().rev().map(|step| step.name.as_str())
    }

    /// Names of the steps that can be made again, the next one first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        self.undone.iter().rev().map(|step| step.name.as_str())
    }

    /// The number of steps in effect.
    pub fn position(&self) -> usize {
        self.done.len()
    }

    /// The number of steps, including those taken back.
    pub fn len(&self) -> usize {
        self.done.len() + self.undone.len()
    }

    /// Whether there is no step to undo or redo.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Notes that the design is saved as it is now.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.position());
    }

    /// Whether the design differs from the one last saved. Undoing back to the
    /// saved design makes it unchanged again.
    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.position())
    }
}

/// Applies the commands in order and returns what takes them back, in the order
/// to apply that. Those that change nothing are left out. If one fails, the
/// ones before it are taken back.
fn apply_all(project: &mut Project, commands: &[Command]) -> Result<Vec<Command>, CommandError> {
    let mut inverses = Vec::with_capacity(commands.len());
    for command in commands {
        if !command.changes(project) {
            continue;
        }
        match command.apply(project) {
            Ok(inverse) => inverses.push(inverse),
            Err(error) => {
                for inverse in inverses.iter().rev() {
                    // What takes back a command just applied always applies.
                    let _ = inverse.apply(project);
                }
                return Err(error);
            }
        }
    }
    inverses.reverse();
    Ok(inverses)
}

/// Applies the last step of `from` and moves it, reversed, to `to`. Returns
/// whether there was one.
fn shift(
    project: &mut Project,
    from: &mut Vec<Step>,
    to: &mut Vec<Step>,
) -> Result<bool, CommandError> {
    let Some(step) = from.pop() else {
        return Ok(false);
    };
    match apply_all(project, &step.commands) {
        Ok(commands) => {
            to.push(Step { commands, ..step });
            Ok(true)
        }
        Err(error) => {
            from.push(step);
            Err(error)
        }
    }
}
