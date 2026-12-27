//! A project on disk that is being edited, and the list of recent ones.

mod copies;
mod pieces;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nova_core::{Board, Footprint, Id, Schematic, Sheet, SymbolInfo, SymbolLibrary};
use nova_parser::import::{import_design, save_design};
use nova_parser::parser::fp_parser::{save_fp, serialize_fp};
use nova_parser::parser::pcb_parser::save_pcb;
use nova_parser::parser::prj_parser::{Project as ProjectFile, create_prj};
use nova_parser::parser::project::{
    Library, LibraryFile, load_libraries, lock_path, open_project, save_schematic,
};
use nova_parser::parser::shelf::Shelf;
use nova_parser::parser::sym_parser::{parse_sym, save_sym, serialize_sym};
use nova_parser::utils::fs::{Lock, check_inside, try_lock, write_new, write_replacing};
use nova_parser::utils::path::is_valid_file_name;
use nova_schematic::{DEFAULT_SYMBOLS, EditError, Editor};

pub use copies::Lost;
pub use pieces::Piece;

/// How many projects the recent list keeps.
const MOST_RECENT: usize = 10;

/// An open project. No other window or command can change it while it is.
#[derive(Debug)]
pub struct Document {
    /// The design and its history.
    pub editor: Editor,
    /// The project file, which lists the sheets.
    file: ProjectFile,
    board: PathBuf,
    /// The board as it is on disk, which is only written when it changes.
    saved_board: Board,
    /// The schematic as it is on disk.
    saved_schematic: Schematic,
    libraries: Vec<LibraryPlace>,
    /// Where new symbol libraries go, if the project has a folder for them.
    symbol_folder: Option<PathBuf>,
    /// The same for new footprints.
    footprint_folder: Option<PathBuf>,
    /// The state of the design of which there is a copy beside the files.
    copied: Option<u64>,
    /// The copies that are beside the files.
    copies: BTreeSet<PathBuf>,
    /// What was not saved the last time.
    lost: Option<Lost>,
    _lock: Lock,
}

/// Where a library is.
#[derive(Debug)]
struct LibraryPlace {
    name: String,
    file: PathBuf,
    kind: LibraryKind,
}

/// What is in a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryKind {
    Symbols,
    Footprint,
    /// Symbols with their footprint.
    Module,
}

impl Document {
    /// Opens a project, given its folder or its `.nva_prj` file.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: the problems in its files, or that it is
    /// open already.
    pub fn open(path: &Path) -> Result<Self, String> {
        // Locked before reading, so that nothing changes what was read.
        let lock_file = lock_path(path).map_err(|error| error.to_string())?;
        let lock = try_lock(&lock_file)
            .map_err(|error| format!("{}: {error}", lock_file.display()))?
            .ok_or_else(|| format!("{}: the project is already open", path.display()))?;
        let opened = open_project(path).map_err(|error| error.to_string())?;
        let folders = &opened.file.manifest().libraries;
        let first = |folders: &[PathBuf]| {
            let folder = folders.first()?;
            Some(opened.file.root().join(folder))
        };
        let mut document = Document {
            libraries: library_places(path)?,
            symbol_folder: first(&folders.symbols),
            footprint_folder: first(&folders.footprints),
            board: opened.board_path(),
            file: opened.file,
            saved_board: opened.project.board.clone(),
            saved_schematic: opened.project.schematic.clone(),
            editor: Editor::new(opened.project),
            copied: None,
            copies: BTreeSet::new(),
            lost: None,
            _lock: lock,
        };
        document.find_lost();
        Ok(document)
    }

    /// Creates a project in a new folder, named after the folder and with the
    /// default symbols, and opens it.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: the name cannot be used, something is in
    /// the way, or a file cannot be written.
    pub fn create(folder: &Path) -> Result<Self, String> {
        let name = new_name(folder)?;
        create_prj(folder, name).map_err(|error| error.to_string())?;
        add_default_symbols(folder)?;
        Self::open(folder)
    }

    /// Makes a project of a design of another program, in a new folder after
    /// which it is named, and opens it. Also returns what was left out or
    /// changed, for the user to read.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: `file` cannot be read, or why the
    /// project cannot be created.
    pub fn import(file: &Path, folder: &Path) -> Result<(Self, Vec<String>), String> {
        let name = new_name(folder)?;
        let design = import_design(file).map_err(|error| error.to_string())?;
        save_design(folder, name, &design.project).map_err(|error| error.to_string())?;
        add_default_symbols(folder)?;
        Ok((Self::open(folder)?, design.notes))
    }

    /// A sheet that is not in the schematic yet, and for which there is no
    /// file.
    ///
    /// # Errors
    ///
    /// Returns an error if the name is empty or another sheet has it.
    pub fn new_sheet(&self, name: &str) -> Result<Sheet, EditError> {
        let root = self.file.root();
        let is_taken = |file: &str| root.join(file).symlink_metadata().is_ok();
        self.editor.new_sheet(name, is_taken)
    }

    /// Adds a sheet to the schematic, for which there is no file yet.
    ///
    /// # Errors
    ///
    /// Returns an error if the name is empty or another sheet has it.
    pub fn add_sheet(&mut self, name: &str) -> Result<Id, EditError> {
        let root = self.file.root();
        let is_taken = |file: &str| root.join(file).symlink_metadata().is_ok();
        self.editor.add_sheet(name, is_taken)
    }

    /// Writes the sheets that were changed, and the board if that was.
    ///
    /// # Errors
    ///
    /// Returns the file that could not be written and why. The design then
    /// still counts as changed.
    pub fn save(&mut self) -> Result<(), String> {
        let project = self.editor.project();
        let shown = |path: &Path, error| format!("{}: {error}", path.display());
        save_schematic(&mut self.file, &project.schematic).map_err(|error| error.to_string())?;
        self.saved_schematic = project.schematic.clone();
        if project.board != self.saved_board {
            save_pcb(&self.board, &project.board).map_err(|error| shown(&self.board, error))?;
            self.saved_board = project.board.clone();
        }
        self.editor.mark_saved();
        self.let_go();
        Ok(())
    }

    /// The libraries with symbols, or else those with footprints.
    fn places(&self, of_symbols: bool) -> impl Iterator<Item = &LibraryPlace> {
        let other = match of_symbols {
            true => LibraryKind::Footprint,
            false => LibraryKind::Symbols,
        };
        (self.libraries.iter()).filter(move |place| place.kind != other)
    }

    /// The symbol libraries that symbols can be saved in.
    pub fn symbol_libraries(&self) -> impl Iterator<Item = &str> {
        let libraries = self.places(true);
        let libraries = libraries.filter(|place| self.check_place(place).is_ok());
        libraries.map(|place| place.name.as_str())
    }

    /// Checks that symbols can be saved in a library, which may be a new one.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: it is a module, its name cannot be that
    /// of a file, or it is outside of the project.
    pub fn check_library(&self, name: &str) -> Result<(), String> {
        match self.places(true).find(|place| place.name == name) {
            Some(place) if place.kind == LibraryKind::Module => {
                Err(format!("{name}: symbols of a module cannot be changed"))
            }
            Some(place) => self.check_place(place),
            None => self.new_library(name).map(|_| ()),
        }
    }

    /// Checks that a footprint of this name can be saved. It may be a new one.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: it is a part of a module, its name cannot
    /// be that of a file, or it is outside of the project.
    pub fn check_footprint(&self, name: &str) -> Result<(), String> {
        match self.places(false).find(|place| place.name == name) {
            Some(place) if place.kind == LibraryKind::Module => {
                Err(format!("{name}: footprints of a module cannot be changed"))
            }
            Some(place) => self.check_place(place),
            None => self.new_footprint(name, None).map(|_| ()),
        }
    }

    fn check_place(&self, place: &LibraryPlace) -> Result<(), String> {
        match place.kind {
            LibraryKind::Module => Err(format!("{}: a module cannot be changed", place.name)),
            _ => self.check_inside(&place.file),
        }
    }

    /// The file of a footprint that is yet to be made, in the folder of the
    /// one called `beside`, if it is known.
    fn new_footprint(&self, name: &str, beside: Option<&str>) -> Result<PathBuf, String> {
        if !is_valid_file_name(name) {
            return Err(format!("{name:?}: not a usable footprint name"));
        }
        let known = beside.and_then(|name| self.places(false).find(|place| place.name == name));
        let folder = known.and_then(|place| place.file.parent());
        let folder = folder.or(self.footprint_folder.as_deref());
        let folder = folder.ok_or("the project file names no folder for footprints")?;
        let file = folder.join(format!("{name}.nva_fp"));
        self.check_inside(&file)?;
        Ok(file)
    }

    /// The file of a library that is yet to be made.
    fn new_library(&self, name: &str) -> Result<PathBuf, String> {
        if !is_valid_file_name(name) {
            return Err(format!("{name:?}: not a usable library name"));
        }
        let folder =
            (self.symbol_folder.as_ref()).ok_or("the project file names no folder for symbols")?;
        let file = folder.join(format!("{name}.nva_sym"));
        self.check_inside(&file)?;
        Ok(file)
    }

    /// Checks that a file, which may be yet to be made, is in the folder of the
    /// project. A project of someone else may name any folder for its
    /// libraries, or have a link to one: those are read, but not written to.
    fn check_inside(&self, file: &Path) -> Result<(), String> {
        check_inside(file, self.folder())
    }

    /// The folder of the library or module with this name, which the links in
    /// it are relative to.
    pub fn library_folder(&self, name: &str) -> Option<&Path> {
        let place = self.places(true).find(|place| place.name == name)?;
        place.file.parent()
    }

    /// The folder of the footprint with this name, which the path of its model
    /// is relative to.
    pub fn footprint_folder(&self, name: &str) -> Option<&Path> {
        let place = self.places(false).find(|place| place.name == name)?;
        place.file.parent()
    }

    /// Puts a symbol into a symbol library of the project, in the group named
    /// by the path `group`, and writes the library. One that is not there is
    /// made. The parts on the sheet are then shown as the library says now.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: a name cannot be used, or the library
    /// cannot be read or written. It is then as it was.
    pub fn save_symbol(
        &mut self,
        library: &str,
        group: &str,
        symbol: SymbolInfo,
    ) -> Result<(), String> {
        let shown = |path: &Path, error: String| format!("{}: {error}", path.display());
        self.check_library(library)?;
        let place = self.places(true).find(|place| place.name == library);
        let library = match place {
            Some(place) => {
                // Read again, so that what was changed by hand is kept.
                let file = &place.file;
                let mut found = parse_sym(file).map_err(|error| shown(file, error.to_string()))?;
                found
                    .put(group, symbol)
                    .map_err(|error| error.to_string())?;
                save_sym(file, &found).map_err(|error| shown(file, error.to_string()))?;
                found
            }
            None => {
                let file = self.new_library(library)?;
                let mut new = SymbolLibrary {
                    name: library.to_string(),
                    entries: Vec::new(),
                };
                new.put(group, symbol).map_err(|error| error.to_string())?;
                let text = serialize_sym(&new).map_err(|error| shown(&file, error.to_string()))?;
                (file.parent().map_or(Ok(()), std::fs::create_dir_all))
                    .and_then(|()| write_new(&file, &text))
                    .map_err(|error| shown(&file, error.to_string()))?;
                self.libraries.push(LibraryPlace {
                    name: library.to_string(),
                    file,
                    kind: LibraryKind::Symbols,
                });
                new
            }
        };
        self.editor.set_library(library);
        Ok(())
    }

    /// Writes a footprint of the project. One that is not there is made, in
    /// the folder of the one called `beside`, from which its links lead to the
    /// same files.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: the name cannot be used, or the file
    /// cannot be written. It is then as it was.
    pub fn save_footprint(
        &mut self,
        footprint: Footprint,
        beside: Option<&str>,
    ) -> Result<(), String> {
        let name = &footprint.name;
        self.check_footprint(name)?;
        let shown = |path: &Path, error: String| format!("{}: {error}", path.display());
        let place = self.places(false).find(|place| place.name == *name);
        match place {
            Some(place) => save_fp(&place.file, &footprint)
                .map_err(|error| shown(&place.file, error.to_string()))?,
            None => {
                let file = self.new_footprint(name, beside)?;
                let text =
                    serialize_fp(&footprint).map_err(|error| shown(&file, error.to_string()))?;
                (file.parent().map_or(Ok(()), std::fs::create_dir_all))
                    .and_then(|()| write_new(&file, &text))
                    .map_err(|error| shown(&file, error.to_string()))?;
                self.libraries.push(LibraryPlace {
                    name: name.clone(),
                    file,
                    kind: LibraryKind::Footprint,
                });
            }
        }
        self.editor.set_library_footprint(footprint);
        Ok(())
    }

    /// Copies a symbol or a footprint of the standard library into the project,
    /// with what belongs to it, as [`Shelf::take`] does.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: why it cannot be copied.
    pub fn take(&mut self, name: &str, shelf: &Shelf) -> Result<(), String> {
        for file in shelf.take(name, self.file.manifest_path())? {
            (self.libraries).retain(|place| place.file != file.path);
            self.libraries.extend(places_in(&file));
            match file.library {
                Library::Symbols(library) => self.editor.set_library(library),
                Library::Footprint(footprint) => self.editor.set_library_footprint(footprint),
                Library::Modules(modules) => {
                    (modules.into_iter()).for_each(|module| self.editor.set_library_module(module));
                }
            }
        }
        Ok(())
    }

    /// The name of the project.
    pub fn name(&self) -> &str {
        &self.editor.project().name
    }

    /// The `.nva_prj` file.
    pub fn manifest(&self) -> &Path {
        self.file.manifest_path()
    }

    /// The folder of the project.
    pub fn folder(&self) -> &Path {
        self.manifest().parent().unwrap_or(Path::new("."))
    }
}

/// Where each library of a project is.
fn library_places(project: &Path) -> Result<Vec<LibraryPlace>, String> {
    let files = load_libraries(project).map_err(|error| error.to_string())?;
    Ok(files.iter().flat_map(places_in).collect())
}

/// The libraries in a file.
fn places_in(file: &LibraryFile) -> Vec<LibraryPlace> {
    let place = |name: &str, kind| LibraryPlace {
        name: name.to_string(),
        file: file.path.clone(),
        kind,
    };
    match &file.library {
        Library::Symbols(library) => vec![place(&library.name, LibraryKind::Symbols)],
        Library::Modules(modules) => (modules.iter())
            .map(|module| place(&module.name, LibraryKind::Module))
            .collect(),
        Library::Footprint(footprint) => vec![place(&footprint.name, LibraryKind::Footprint)],
    }
}

/// The name of a project in a folder that is yet to be made.
fn new_name(folder: &Path) -> Result<&str, String> {
    let name = folder.file_name().and_then(|name| name.to_str());
    let name = name
        .filter(|name| is_valid_file_name(name))
        .ok_or_else(|| format!("{}: not a usable project name", folder.display()))?;
    // A link that leads nowhere is in the way as much as a folder is.
    if folder.symlink_metadata().is_ok() {
        return Err(format!("{} already exists", folder.display()));
    }
    Ok(name)
}

/// Writes the symbols every project starts with.
fn add_default_symbols(folder: &Path) -> Result<(), String> {
    let file = folder.join("lib").join("std.nva_sym");
    write_new(&file, DEFAULT_SYMBOLS).map_err(|error| format!("{}: {error}", file.display()))
}

/// The projects opened lately, the newest first.
#[derive(Debug, Default)]
pub struct Recent {
    file: Option<PathBuf>,
    paths: Vec<PathBuf>,
}

impl Recent {
    /// Reads the list kept in `file`. Without a file, or if it cannot be read,
    /// the list starts empty.
    pub fn load(file: Option<PathBuf>) -> Self {
        let text = file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok());
        let paths = (text.as_deref().unwrap_or_default().lines())
            .filter(|line| !line.is_empty())
            .take(MOST_RECENT)
            .map(PathBuf::from)
            .collect();
        Recent { file, paths }
    }

    /// The projects, the newest first.
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// Puts a project at the top of the list and saves the list. That it
    /// cannot be saved is no reason to bother the user.
    pub fn add(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.paths.retain(|known| *known != path);
        self.paths.insert(0, path);
        self.paths.truncate(MOST_RECENT);

        let Some(file) = &self.file else {
            return;
        };
        let text: String = (self.paths.iter())
            .filter_map(|path| path.to_str())
            .map(|path| format!("{path}\n"))
            .collect();
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = write_replacing(file, &text);
    }
}

/// Where Nova keeps its settings for this user.
pub fn config_folder() -> Option<PathBuf> {
    let variable = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(target_os = "windows") {
        Some(variable("APPDATA")?.join("Nova"))
    } else if cfg!(target_os = "macos") {
        Some(variable("HOME")?.join("Library/Application Support/Nova"))
    } else {
        let config = variable("XDG_CONFIG_HOME");
        let config = config.or_else(|| Some(variable("HOME")?.join(".config")));
        Some(config?.join("nova"))
    }
}
