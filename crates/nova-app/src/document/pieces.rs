//! Putting other projects into the open one, and saving a part of it as a
//! project of its own.

use std::collections::BTreeSet;
use std::path::Path;

use nova_core::{Footprint, Libraries, Project};
use nova_layout::{board_of, check_layers, join_board};
use nova_parser::import::save_design;
use nova_parser::parser::project::open_project;
use nova_parser::parser::shelf::Shelf;
use nova_schematic::Joining;

use super::{Document, new_name};

/// Another project that is to be put into the open one.
#[derive(Debug)]
pub struct Piece {
    /// Its design.
    pub project: Project,
    /// Its libraries, from which the parts are copied.
    shelf: Shelf,
}

impl Piece {
    /// Reads a project, given its folder or its `.nva_prj` file. It can be open
    /// at the same time, and is then as it was saved.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: the problems in its files.
    pub fn read(path: &Path) -> Result<Self, String> {
        let opened = open_project(path).map_err(|error| error.to_string())?;
        Ok(Piece {
            shelf: Shelf::open(opened.file.root()),
            project: opened.project,
        })
    }

    /// The parts that these libraries have under the same name, but as
    /// something else. Those are used then.
    pub fn others(&self, own: &Libraries) -> Vec<String> {
        let libraries = &self.project.libraries;
        // Where the 3D model is does not matter.
        let bare = |footprint: &Footprint| Footprint {
            solid: None,
            ..footprint.clone()
        };
        let is_other = |name: &String| match name.contains('/') {
            true => {
                let both = libraries.symbol(name).zip(own.symbol(name));
                both.is_some_and(|(new, known)| new != known)
            }
            false => {
                let both = libraries.footprint(name).zip(own.footprint(name));
                both.is_some_and(|(new, known)| bare(new) != bare(known))
            }
        };
        used_parts(&self.project)
            .into_iter()
            .filter(is_other)
            .collect()
    }
}

/// The symbols and the footprints that a design uses, by the names that
/// [`Shelf::take`] knows them by.
fn used_parts(project: &Project) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for symbol in project.schematic.symbols.values() {
        used.extend(symbol.lib.clone());
        used.extend(symbol.footprint.clone());
        let variations = symbol.build.variants.values();
        used.extend(variations.filter_map(|variation| variation.lib.clone()));
    }
    let symbols: Vec<_> = (used.iter())
        .filter_map(|name| project.libraries.symbol(name)?.footprint)
        .collect();
    used.extend(symbols);
    let parts = project.board.parts.values();
    used.extend(parts.filter_map(|part| part.footprint.clone()));
    used
}

/// Whether libraries have a symbol or a footprint of this name.
fn has(libraries: &Libraries, name: &str) -> bool {
    match name.contains('/') {
        true => libraries.symbol(name).is_some(),
        false => libraries.footprint(name).is_some(),
    }
}

impl Document {
    /// Puts another project into this one, in one step: its sheets as `how`
    /// says, and if `with_board`, its board beside this one. The parts that it
    /// uses are copied into the libraries of this project before, where those
    /// have no part of the name. What is new on the shown sheet is selected.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: why the sheets or the board do not go
    /// into this design, or that a part cannot be copied.
    pub fn join(&mut self, piece: &Piece, how: &Joining, with_board: bool) -> Result<(), String> {
        let shown = |error: &dyn std::fmt::Display| error.to_string();
        let root = self.file.root();
        let is_taken = |file: &str| root.join(file).symlink_metadata().is_ok();
        let joined = self.editor.joined(&piece.project.schematic, how, is_taken);
        let mut joined = joined.map_err(|error| shown(&error))?;
        if with_board {
            check_layers(self.editor.project(), &piece.project).map_err(|error| shown(&error))?;
        }
        for name in used_parts(&piece.project) {
            let is_missing = !has(&self.editor.project().libraries, &name);
            if is_missing && has(&piece.project.libraries, &name) {
                self.take(&name, &piece.shelf)?;
            }
        }
        if with_board {
            let mut project = self.editor.project().clone();
            for command in &joined.commands {
                command.apply(&mut project).map_err(|error| shown(&error))?;
            }
            let name = how.name.trim();
            let board = join_board(&project, &piece.project, &joined.symbols, name);
            joined
                .commands
                .extend(board.map_err(|error| shown(&error))?);
        }
        if joined.commands.is_empty() {
            return Ok(());
        }
        let step = format!("Add {}", piece.project.name);
        (self.editor.execute(step, joined.commands)).map_err(|error| shown(&error))?;
        self.editor.select(joined.added);
        Ok(())
    }

    /// Saves what is selected on the shown sheet as a project in a new folder,
    /// after which it is named: with the sheets that its blocks show, what
    /// there is of it on the board, and the parts that it uses.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: nothing is selected, the name cannot be
    /// used, or a file cannot be written. What was written until then stays.
    pub fn save_selected(&self, folder: &Path) -> Result<(), String> {
        let name = new_name(folder)?;
        let excerpt = self.editor.excerpt().ok_or("nothing is selected")?;
        let own = self.editor.project();
        let project = Project {
            board: board_of(own, &excerpt.symbols),
            schematic: excerpt.schematic,
            ..Project::default()
        };
        save_design(folder, name, &project).map_err(|error| error.to_string())?;
        let shelf = Shelf::open(self.folder());
        let project = Project {
            libraries: own.libraries.clone(),
            ..project
        };
        for name in used_parts(&project) {
            if has(&own.libraries, &name) {
                shelf.take(&name, folder)?;
            }
        }
        Ok(())
    }
}
