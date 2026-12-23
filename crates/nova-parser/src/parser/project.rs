//! Opening a whole project: its schematic, board and libraries.
//!
//! [`parse_prj`] reads only the project file. [`open_project`] also reads what
//! it names, into the [`Project`] that editors change.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use nova_core::{Board, Footprint, Libraries, Module, Project, Schematic, SymbolLibrary};

use crate::parser::check_parse::{
    FileKind, Problem, file_problems, mod_problems, prj_problems, walk,
};
use crate::parser::fp_parser::parse_fp;
use crate::parser::mod_parser::parse_mod;
use crate::parser::pcb_parser::parse_pcb;
use crate::parser::prj_parser::{self, ProjectLibraries, parse_prj};
use crate::parser::sch_parser::parse_sch;
use crate::parser::sym_parser::parse_sym;
use crate::utils::parallel;

/// A project that was opened from disk.
#[derive(Debug)]
pub struct Opened {
    /// The design.
    pub project: Project,
    /// The project file, with its settings and the paths of the documents.
    pub file: prj_parser::Project,
}

/// Why a project could not be opened: everything that is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError {
    /// The problems, each with its file.
    pub problems: Vec<Problem>,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, problem) in self.problems.iter().enumerate() {
            if index > 0 {
                f.write_str("\n")?;
            }
            problem.fmt(f)?;
        }
        Ok(())
    }
}

impl std::error::Error for OpenError {}

/// Opens a project, given its folder or its `.nva_prj` file.
///
/// The schematic and the board are read, and every `.nva_sym`, `.nva_fp` and
/// `.nva_mod` file below the library folders. A library folder that does not
/// exist is left out.
///
/// # Errors
///
/// Returns [`OpenError`] with every problem found, so that they can be fixed
/// together:
///
/// - The folder does not hold exactly one `.nva_prj` file.
/// - A file is missing or cannot be read or parsed.
/// - Two symbol libraries, footprints or modules have the same name.
/// - The project has several schematic sheets, which is not supported yet.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::project::open_project;
///
/// let opened = open_project("example/files")?;
/// println!("{} symbols", opened.project.schematic.symbols.len());
/// # Ok::<(), nova_parser::parser::project::OpenError>(())
/// ```
pub fn open_project(path: impl AsRef<Path>) -> Result<Opened, OpenError> {
    let path = project_file(path.as_ref())?;
    let file = match parse_prj(&path) {
        Ok(file) => file,
        Err(error) => {
            // Read again only to say where the mistake is.
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let problems = prj_problems(&path, &text, error);
            return Err(OpenError { problems });
        }
    };
    let manifest = file.manifest();
    let documents = &manifest.documents;
    let below_root = |path: &Path| file.root().join(path.strip_prefix(".").unwrap_or(path));

    let mut problems = Vec::new();
    let main = &documents.main_schematic;
    if documents.schematics.iter().any(|sheet| sheet != main) {
        let message = "several schematic sheets are not supported yet";
        problems.push(Problem::new(&path, message));
    }

    // One list of everything to read, so that the schematic, the board and the
    // libraries are read at the same time.
    let mut files = vec![
        (FileKind::Schematic, below_root(main)),
        (FileKind::Board, below_root(&documents.board)),
    ];
    let mut walk_problems = Vec::new();
    files.extend(library_files(
        &manifest.libraries,
        &below_root,
        &mut walk_problems,
    ));
    let read = parallel::map(&files, usize::MAX, |(kind, file)| read_file(*kind, file));

    let mut schematic = Schematic::default();
    let mut board = Board::default();
    let mut libraries = Libraries::default();
    // The file that first used each name in the libraries.
    let mut names = BTreeMap::new();
    for ((_, file), content) in files.iter().zip(read) {
        let mut is_new = |kind: &'static str, name: &str, problems: &mut Vec<Problem>| {
            let first = *names.entry((kind, name.to_string())).or_insert(file);
            if first != file {
                let message = format!("{kind} {name:?} is also in {}", first.display());
                problems.push(Problem::new(file, message));
            }
            first == file
        };
        match content {
            Ok(Content::Schematic(content)) => schematic = content,
            Ok(Content::Board(content)) => board = content,
            Ok(Content::Symbols(library)) => {
                if is_new("symbol library", &library.name, &mut problems) {
                    libraries.symbols.push(library);
                }
            }
            Ok(Content::Footprint(footprint)) => {
                if is_new("footprint", &footprint.name, &mut problems) {
                    libraries.footprints.push(footprint);
                }
            }
            Ok(Content::Modules(modules)) => {
                for module in modules {
                    if is_new("module", &module.name, &mut problems) {
                        libraries.modules.modules.push(module);
                    }
                }
            }
            Err(found) => problems.extend(found),
        }
    }
    problems.extend(walk_problems);

    if !problems.is_empty() {
        return Err(OpenError { problems });
    }
    let project = Project {
        id: manifest.project.project_id,
        name: manifest.project.name.clone(),
        schematic,
        board,
        libraries,
    };
    Ok(Opened { project, file })
}

/// The project file that `path` names or holds.
fn project_file(path: &Path) -> Result<PathBuf, OpenError> {
    if !path.is_dir() {
        return Ok(path.to_path_buf());
    }
    let fail = |message: String| OpenError {
        problems: vec![Problem::new(path, message)],
    };
    let cannot_read = |error| fail(format!("cannot read the folder: {error}"));
    let mut found = Vec::new();
    for entry in std::fs::read_dir(path).map_err(cannot_read)? {
        let file = entry.map_err(cannot_read)?.path();
        if FileKind::from_path(&file) == Some(FileKind::Project) {
            found.push(file);
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(fail("no `.nva_prj` file in the folder".into())),
        _ => Err(fail(
            "several `.nva_prj` files; name the one to open".into(),
        )),
    }
}

/// The contents of one file of a project.
enum Content {
    Schematic(Schematic),
    Board(Board),
    Symbols(SymbolLibrary),
    Footprint(Footprint),
    Modules(Vec<Module>),
}

/// Reads a document or a library file. The project file is not read here.
fn read_file(kind: FileKind, file: &Path) -> Result<Content, Vec<Problem>> {
    let problems = |error| file_problems(file, error);
    match kind {
        FileKind::Schematic => parse_sch(file).map(Content::Schematic).map_err(problems),
        FileKind::Board => parse_pcb(file).map(Content::Board).map_err(problems),
        FileKind::SymbolLibrary => parse_sym(file).map(Content::Symbols).map_err(problems),
        FileKind::Footprint => parse_fp(file).map(Content::Footprint).map_err(problems),
        FileKind::Module => parse_mod(file)
            .map(|library| Content::Modules(library.modules))
            .map_err(|error| mod_problems(file, error)),
        FileKind::Project => Err(vec![Problem::new(file, "not a document or a library")]),
    }
}

/// The library files below the listed folders, in path order, each once.
fn library_files(
    folders: &ProjectLibraries,
    below_root: &impl Fn(&Path) -> PathBuf,
    problems: &mut Vec<Problem>,
) -> Vec<(FileKind, PathBuf)> {
    // What each folder is listed for: symbols, footprints or both.
    let mut wanted = BTreeMap::<PathBuf, (bool, bool)>::new();
    for folder in &folders.symbols {
        wanted.entry(below_root(folder)).or_default().0 = true;
    }
    for folder in &folders.footprints {
        wanted.entry(below_root(folder)).or_default().1 = true;
    }

    // A map, so that folders inside one another do not give a file twice.
    let mut files = BTreeMap::new();
    for (folder, (symbols, footprints)) in wanted {
        if matches!(folder.try_exists(), Ok(false)) {
            continue;
        }
        walk(&folder, problems, &mut |file| {
            let Some(kind) = FileKind::from_path(&file) else {
                return;
            };
            let listed = match kind {
                FileKind::SymbolLibrary => symbols,
                FileKind::Footprint => footprints,
                FileKind::Module => true,
                _ => false,
            };
            if listed {
                files.insert(file, kind);
            }
        });
    }
    files.into_iter().map(|(file, kind)| (kind, file)).collect()
}
