//! A project on disk that is being edited, and the list of recent ones.

use std::path::{Path, PathBuf};

use nova_core::Board;
use nova_parser::import::{import_design, save_design};
use nova_parser::parser::pcb_parser::save_pcb;
use nova_parser::parser::prj_parser::create_prj;
use nova_parser::parser::project::{lock_path, open_project};
use nova_parser::parser::sch_parser::save_sch;
use nova_parser::utils::fs::{Lock, try_lock, write_new, write_replacing};
use nova_parser::utils::path::is_valid_file_name;
use nova_schematic::{DEFAULT_SYMBOLS, Editor};

/// How many projects the recent list keeps.
const MOST_RECENT: usize = 10;

/// An open project. No other window or command can change it while it is.
#[derive(Debug)]
pub struct Document {
    /// The design and its history.
    pub editor: Editor,
    manifest: PathBuf,
    schematic: PathBuf,
    board: PathBuf,
    /// The board as it is on disk, which is only written when it changes.
    saved_board: Board,
    _lock: Lock,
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
        Ok(Document {
            manifest: opened.file.manifest_path().to_path_buf(),
            schematic: opened.schematic_path(),
            board: opened.board_path(),
            saved_board: opened.project.board.clone(),
            editor: Editor::new(opened.project),
            _lock: lock,
        })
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

    /// Writes the schematic, and the board if it was changed.
    ///
    /// # Errors
    ///
    /// Returns the file that could not be written and why. The design then
    /// still counts as changed.
    pub fn save(&mut self) -> Result<(), String> {
        let project = self.editor.project();
        let shown = |path: &Path, error| format!("{}: {error}", path.display());
        save_sch(&self.schematic, &project.schematic)
            .map_err(|error| shown(&self.schematic, error))?;
        if project.board != self.saved_board {
            save_pcb(&self.board, &project.board).map_err(|error| shown(&self.board, error))?;
            self.saved_board = project.board.clone();
        }
        self.editor.mark_saved();
        Ok(())
    }

    /// The name of the project.
    pub fn name(&self) -> &str {
        &self.editor.project().name
    }

    /// The `.nva_prj` file.
    pub fn manifest(&self) -> &Path {
        &self.manifest
    }

    /// The folder of the project.
    pub fn folder(&self) -> &Path {
        self.manifest.parent().unwrap_or(Path::new("."))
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
