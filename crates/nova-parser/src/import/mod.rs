//! Taking over designs of other programs.
//!
//! [`import_design`] reads the files of another program into a Nova
//! [`Project`], and [`save_design`] writes that as a new Nova project.
//!
//! | Program | Files |
//! |---|---|
//! | EAGLE 6 and newer | `.sch`, `.brd` |
//! | KiCad 6 and newer | `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, and footprints from `.pretty` folders of the project |
//!
//! Nova does not know everything these programs do. What had to be left out
//! or changed is listed in [`ImportedDesign::notes`]. In all of them:
//!
//! - The sheets of a schematic are put side by side on one. Names that belong
//!   to one sheet get the name of the sheet in front, such as `Supply/EN`.
//! - The units of a part that are placed apart become one symbol, drawn with
//!   the units where they were.
//! - Power symbols become power labels.
//! - Curves become straight pieces.

mod build;
mod curves;
mod eagle;
pub mod kicad;

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use nova_core::Project;

use crate::parser::fp_parser::serialize_fp;
use crate::parser::pcb_parser::save_pcb;
use crate::parser::prj_parser::{self, create_prj};
use crate::parser::sch_parser::save_sch;
use crate::parser::sym_parser::serialize_sym;
use crate::utils::fs::write_new;

/// A design of another program as a Nova project.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedDesign {
    /// The design. It is named after the file it is from.
    pub project: Project,
    /// What was left out or changed, for the user to read.
    pub notes: Vec<String>,
}

/// Why a design could not be taken over or saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportError {
    /// The file that is to blame.
    pub file: PathBuf,
    /// What is wrong with it.
    pub message: String,
}

impl ImportError {
    fn new(file: &Path, message: impl fmt::Display) -> Self {
        ImportError {
            file: file.to_path_buf(),
            message: message.to_string(),
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file.display(), self.message)
    }
}

impl std::error::Error for ImportError {}

/// Reads a design of another program.
///
/// `path` is a file of the design, or a folder with one KiCad project. The
/// schematic and the board are looked for beside it, under the same name, and
/// both are read if both are there.
///
/// # Errors
///
/// Returns [`ImportError`] if no program that is known writes such a file, or
/// if a file cannot be read or understood.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::import::{import_design, save_design};
///
/// let design = import_design("old/blink.kicad_pro")?;
/// for note in &design.notes {
///     println!("{note}");
/// }
/// save_design("blink", "blink", &design.project)?;
/// # Ok::<(), nova_parser::import::ImportError>(())
/// ```
pub fn import_design(path: impl AsRef<Path>) -> Result<ImportedDesign, ImportError> {
    let path = path.as_ref();
    let found;
    let file = if path.is_dir() {
        found = kicad_project(path)?;
        &found
    } else {
        path
    };
    let extension = file.extension().and_then(|extension| extension.to_str());
    let extension = extension.unwrap_or_default().to_ascii_lowercase();
    match extension.as_str() {
        "kicad_pro" | "kicad_sch" | "kicad_pcb" => kicad::import(file),
        "sch" | "brd" => eagle::import(file),
        "pro" => Err(ImportError::new(file, kicad::TOO_OLD)),
        _ => Err(ImportError::new(
            file,
            "not a design that can be taken over; it can be a .kicad_pro, .kicad_sch or \
             .kicad_pcb file of KiCad, or a .sch or .brd file of EAGLE",
        )),
    }
}

/// The one KiCad project in a folder.
fn kicad_project(folder: &Path) -> Result<PathBuf, ImportError> {
    let fail = |message: String| ImportError::new(folder, message);
    let entries =
        std::fs::read_dir(folder).map_err(|error| fail(format!("cannot read: {error}")))?;
    let mut found: Vec<PathBuf> = (entries.flatten())
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|name| name == "kicad_pro"))
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(fail("no KiCad project in the folder; name a file".into())),
        _ => Err(fail("several KiCad projects; name the one to read".into())),
    }
}

/// Reads a file as text.
fn read(file: &Path) -> Result<String, ImportError> {
    std::fs::read_to_string(file).map_err(|error| ImportError::new(file, error))
}

/// Writes a design as the new project `name` in `folder`, which is made if it
/// is not there. The libraries go into its folder `lib`.
///
/// # Errors
///
/// Returns [`ImportError`] if a file is in the way or cannot be written. What
/// was written until then stays.
pub fn save_design(
    folder: impl AsRef<Path>,
    name: &str,
    design: &Project,
) -> Result<prj_parser::Project, ImportError> {
    let folder = folder.as_ref();
    let project = create_prj(folder, name).map_err(|error| ImportError::new(folder, error))?;

    let file = folder.join(format!("{name}.nva_sch"));
    save_sch(&file, &design.schematic).map_err(|error| ImportError::new(&file, error))?;
    let file = folder.join(format!("{name}.nva_pcb"));
    save_pcb(&file, &design.board).map_err(|error| ImportError::new(&file, error))?;

    let library = folder.join("lib");
    let mut names = HashSet::new();
    for symbols in &design.libraries.symbols {
        let file = library.join(file_name(&mut names, &symbols.name, "nva_sym"));
        let text = serialize_sym(symbols).map_err(|error| ImportError::new(&file, error))?;
        write_new(&file, &text).map_err(|error| ImportError::new(&file, error))?;
    }
    if design.libraries.footprints.is_empty() {
        return Ok(project);
    }
    let footprints = library.join("footprints");
    std::fs::create_dir_all(&footprints).map_err(|error| ImportError::new(&footprints, error))?;
    for footprint in &design.libraries.footprints {
        let file = footprints.join(file_name(&mut names, &footprint.name, "nva_fp"));
        let text = serialize_fp(footprint).map_err(|error| ImportError::new(&file, error))?;
        write_new(&file, &text).map_err(|error| ImportError::new(&file, error))?;
    }
    Ok(project)
}

/// A file name for something called `name`, which no other file has. Systems
/// that take `a` and `A` for one name are thought of.
fn file_name(names: &mut HashSet<String>, name: &str, extension: &str) -> String {
    let safe: String = (name.chars())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        // Most systems allow 255 bytes.
        .scan(0, |length, c| {
            *length += c.len_utf8();
            (*length <= 200).then_some(c)
        })
        .collect();
    let safe = match safe.trim_matches(['.', ' ']) {
        "" => "unnamed",
        safe => safe,
    };
    let mut file = format!("{safe}.{extension}");
    let mut number = 1;
    while !names.insert(file.to_lowercase()) {
        number += 1;
        file = format!("{safe}_{number}.{extension}");
    }
    file
}
