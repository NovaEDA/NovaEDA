//! Copies of changes that are not saved, for when the program ends before
//! they are.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use nova_core::{Command, Project};
use nova_parser::parser::pcb_parser::{parse_pcb, save_pcb};
use nova_parser::parser::sch_parser::{parse_sch, save_sch};

use super::Document;

/// Changes that were not saved when the project was open last.
#[derive(Debug)]
pub struct Lost {
    /// In how many places they differ from what is saved.
    pub changes: usize,
    /// When the copy was made, if the system knows.
    pub at: Option<SystemTime>,
    commands: Vec<Command>,
}

impl Document {
    /// The copies of the schematic and of the board, beside the files.
    fn copies(&self) -> [PathBuf; 2] {
        [&self.schematic, &self.board].map(|file| {
            let mut name = file.clone().into_os_string();
            name.push(".autosave");
            PathBuf::from(name)
        })
    }

    /// Whether there are changes of which no copy was made yet, or a copy of
    /// changes that are not there any more.
    pub fn lacks_copy(&self) -> bool {
        match self.editor.is_changed() {
            true => self.copied != Some(self.editor.revision()),
            false => self.copied.is_some(),
        }
    }

    /// Writes the design with its changes beside the files, which stay as they
    /// are. If there are no changes, there is no copy either.
    ///
    /// # Errors
    ///
    /// Returns the copy that could not be written and why.
    pub fn keep_copy(&mut self) -> Result<(), String> {
        if !self.editor.is_changed() {
            self.let_go();
            return Ok(());
        }
        let [schematic, board] = self.copies();
        let project = self.editor.project();
        let shown = |path: &Path, error| format!("{}: {error}", path.display());
        // Also if only one can be written there is something to remove.
        self.copied = Some(self.editor.revision());
        save_pcb(&board, &project.board).map_err(|error| shown(&board, error))?;
        save_sch(&schematic, &project.schematic).map_err(|error| shown(&schematic, error))
    }

    /// Removes the copies if this program made them.
    pub(crate) fn let_go(&mut self) {
        if self.copied.is_some() {
            self.forget_copy();
        }
    }

    /// Removes the copies, whoever made them.
    pub fn forget_copy(&mut self) {
        self.copied = None;
        self.lost = None;
        for copy in self.copies() {
            // Mostly there is none; nothing can be done about another error.
            let _ = std::fs::remove_file(copy);
        }
    }

    /// The changes that were not saved when the project was open last.
    pub fn lost(&self) -> Option<&Lost> {
        self.lost.as_ref()
    }

    /// Makes the changes that were lost, as one step of this name.
    ///
    /// # Errors
    ///
    /// Returns why they do not fit the design. It is then unchanged.
    pub fn recover(&mut self, name: &str) -> Result<(), String> {
        let Some(lost) = self.lost.take() else {
            return Ok(());
        };
        (self.editor.execute(name, lost.commands)).map_err(|error| error.to_string())?;
        self.copied = Some(self.editor.revision());
        Ok(())
    }

    /// Looks for copies that are left of the last time.
    pub(super) fn find_lost(&mut self) {
        let [schematic, board] = self.copies();
        let is_there = |copy: &Path| copy.symlink_metadata().is_ok();
        if !is_there(&schematic) && !is_there(&board) {
            return;
        }
        let project = self.editor.project();
        // One that is missing has no changes; one that cannot be read may be
        // of use to someone who looks into it.
        let schematic_then = match is_there(&schematic) {
            true => match parse_sch(&schematic) {
                Ok(schematic) => schematic,
                Err(_) => return,
            },
            false => project.schematic.clone(),
        };
        let board_then = match is_there(&board) {
            true => match parse_pcb(&board) {
                Ok(board) => board,
                Err(_) => return,
            },
            false => project.board.clone(),
        };
        let found = Project {
            schematic: schematic_then,
            board: board_then,
            ..Project::default()
        };
        let commands = Command::between(project, &found);
        if commands.is_empty() {
            self.forget_copy();
            return;
        }
        let written = [schematic, board].map(|copy| copy.metadata().ok()?.modified().ok());
        self.lost = Some(Lost {
            changes: commands.len(),
            at: written.into_iter().flatten().max(),
            commands,
        });
    }
}
