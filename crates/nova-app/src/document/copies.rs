//! Copies of changes that are not saved, for when the program ends before
//! they are.
//!
//! Each sheet that is changed, the project file if there are other sheets, and
//! the board are written beside the files, under their names with `.autosave`
//! at the end.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use nova_core::{Command, Id, Project, Schematic};
use nova_parser::parser::pcb_parser::{parse_pcb, serialize_pcb};
use nova_parser::parser::prj_parser::{parse_prj_str, serialize_prj};
use nova_parser::parser::project::{join_sheets, list_schematic, sheet_files, take_lists};
use nova_parser::parser::sch_parser::{parse_sch, serialize_sheet};
use nova_parser::utils::fs::{check_inside, write_replacing};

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

/// Where the copy of a file is.
fn copy_of(file: &Path) -> PathBuf {
    let mut name = file.to_path_buf().into_os_string();
    name.push(".autosave");
    PathBuf::from(name)
}

fn is_there(copy: &Path) -> bool {
    copy.symlink_metadata().is_ok()
}

impl Document {
    /// Whether there are changes of which no copy was made yet, or a copy of
    /// changes that are not there any more.
    pub fn lacks_copy(&self) -> bool {
        match self.editor.is_changed() {
            true => self.copied != Some(self.editor.revision()),
            false => self.copied.is_some(),
        }
    }

    /// Writes what is changed of the design beside the files, which stay as
    /// they are. If there are no changes, there is no copy either.
    ///
    /// # Errors
    ///
    /// Returns the copy that could not be written and why.
    pub fn keep_copy(&mut self) -> Result<(), String> {
        if !self.editor.is_changed() {
            self.let_go();
            return Ok(());
        }
        // Also if only some can be written there is something to remove.
        self.copied = Some(self.editor.revision());
        let mut kept = BTreeSet::new();
        for (file, text) in self.changed_files()? {
            let copy = copy_of(&file);
            let shown = |error: String| format!("{}: {error}", copy.display());
            check_inside(&copy, self.file.root())?;
            (copy.parent().map_or(Ok(()), std::fs::create_dir_all))
                .and_then(|()| write_replacing(&copy, &text))
                .map_err(|error| shown(error.to_string()))?;
            self.copies.insert(copy.clone());
            kept.insert(copy);
        }
        // What was changed before may be as it was again.
        for copy in self.copies.difference(&kept) {
            let _ = std::fs::remove_file(copy);
        }
        self.copies = kept;
        Ok(())
    }

    /// The files that would be written now to save the design, with what they
    /// would hold.
    fn changed_files(&self) -> Result<Vec<(PathBuf, String)>, String> {
        let (project, root) = (self.editor.project(), self.file.root());
        let shown = |path: &Path, error: String| format!("{}: {error}", path.display());
        let mut files = Vec::new();
        let schematic = &project.schematic;
        let changed = schematic.sheets_changed(&self.saved_schematic);
        for sheet in &schematic.sheets {
            if changed.contains(&sheet.id) {
                let path = root.join(&sheet.file);
                let text = serialize_sheet(schematic, sheet.id)
                    .map_err(|error| shown(&path, error.to_string()))?;
                files.push((path, text));
            }
        }
        // After the sheets, so that it never names one that is missing.
        let mut manifest = self.file.manifest().clone();
        if list_schematic(&mut manifest, schematic) {
            let path = self.manifest().to_path_buf();
            let text = serialize_prj(&manifest).map_err(|error| shown(&path, error.to_string()))?;
            files.push((path, text));
        }
        if project.board != self.saved_board {
            let text = serialize_pcb(&project.board)
                .map_err(|error| shown(&self.board, error.to_string()))?;
            files.push((self.board.clone(), text));
        }
        Ok(files)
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
        for copy in std::mem::take(&mut self.copies) {
            // Nothing can be done about an error.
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
        // One that cannot be read may be of use to someone who looks into it.
        let Some((found, copies)) = self.read_copies().filter(|(_, copies)| !copies.is_empty())
        else {
            return;
        };
        let commands = Command::between(self.editor.project(), &found);
        let written = copies
            .iter()
            .map(|copy| copy.metadata().ok()?.modified().ok());
        let at = written.flatten().max();
        self.copies = copies;
        if commands.is_empty() {
            self.forget_copy();
            return;
        }
        self.lost = Some(Lost {
            changes: commands.len(),
            at,
            commands,
        });
    }

    /// The design as the copies say, and which copies there are. Of what has
    /// no copy, it is as saved. `None` if a copy cannot be read.
    fn read_copies(&self) -> Option<(Project, BTreeSet<PathBuf>)> {
        let project = self.editor.project();
        let mut copies = BTreeSet::new();
        let mut manifest = self.file.manifest().clone();
        let own_files = sheet_files(&manifest.documents);
        let list = copy_of(self.manifest());
        if is_there(&list) {
            let text = std::fs::read_to_string(&list).ok()?;
            let copy = parse_prj_str(&text).ok()?;
            manifest.documents.schematics = copy.documents.schematics;
            manifest.variants = copy.variants;
            manifest.simulations = copy.simulations;
            manifest.bom = copy.bom;
            manifest.heading = copy.heading;
            copies.insert(list);
        }

        let mut pages: Vec<(String, Schematic)> = Vec::new();
        for file in sheet_files(&manifest.documents) {
            let copy = copy_of(&self.file.root().join(&file));
            let page = if is_there(&copy) {
                let page = parse_sch(&copy).ok()?;
                copies.insert(copy);
                page
            } else {
                let sheets = &project.schematic.sheets;
                let own: Option<Id> =
                    (sheets.iter().find(|sheet| sheet.file == file)).map(|sheet| sheet.id);
                project.schematic.page(own?)
            };
            pages.push((file, page));
        }
        // A copy of a sheet that is not listed any more is of no use.
        for file in own_files {
            let copy = copy_of(&self.file.root().join(file));
            if is_there(&copy) {
                copies.insert(copy);
            }
        }
        let (mut schematic, wrong) = join_sheets(pages);
        take_lists(&mut schematic, &manifest);
        if !wrong.is_empty() {
            return None;
        }

        let copy = copy_of(&self.board);
        let board = match is_there(&copy) {
            true => {
                let board = parse_pcb(&copy).ok()?;
                copies.insert(copy);
                board
            }
            false => project.board.clone(),
        };
        let found = Project {
            schematic,
            board,
            ..Project::default()
        };
        Some((found, copies))
    }
}
