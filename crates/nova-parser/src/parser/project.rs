//! Opening a whole project: its schematic, board and libraries.
//!
//! [`parse_prj`] reads only the project file. [`open_project`] also reads what
//! it names, into the [`Project`] that editors change. [`load_libraries`] reads
//! libraries alone.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use nova_core::{Board, Footprint, Libraries, Module, Project, Schematic, SymbolLibrary, parallel};

use crate::parser::check_parse::{
    FileKind, Problem, file_problems, mod_problems, prj_problems, walk,
};
use crate::parser::fp_parser::parse_fp;
use crate::parser::mod_parser::parse_mod;
use crate::parser::pcb_parser::parse_pcb;
use crate::parser::prj_parser::{self, ProjectLibraries, parse_prj};
use crate::parser::sch_parser::parse_sch;
use crate::parser::sym_parser::parse_sym;

/// A project that was opened from disk.
#[derive(Debug)]
pub struct Opened {
    /// The design.
    pub project: Project,
    /// The project file, with its settings and the paths of the documents.
    pub file: prj_parser::Project,
}

impl Opened {
    /// Where the schematic is.
    pub fn schematic_path(&self) -> PathBuf {
        let documents = &self.file.manifest().documents;
        below(self.file.root(), &documents.main_schematic)
    }

    /// Where the board is.
    pub fn board_path(&self) -> PathBuf {
        let documents = &self.file.manifest().documents;
        below(self.file.root(), &documents.board)
    }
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

/// One library file and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryFile {
    /// The file.
    pub path: PathBuf,
    /// What is in it.
    pub library: Library,
}

/// The contents of a library file.
#[derive(Debug, Clone, PartialEq)]
pub enum Library {
    /// From a `.nva_sym` file.
    Symbols(SymbolLibrary),
    /// From a `.nva_fp` file.
    Footprint(Footprint),
    /// From a `.nva_mod` file.
    Modules(Vec<Module>),
}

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
    let file = read_project(path.as_ref())?;
    let manifest = file.manifest();
    let documents = &manifest.documents;
    let below_root = |path: &Path| below(file.root(), path);

    let mut problems = Vec::new();
    let main = &documents.main_schematic;
    if documents.schematics.iter().any(|sheet| sheet != main) {
        let message = "several schematic sheets are not supported yet";
        problems.push(Problem::new(file.manifest_path(), message));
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
    let mut names = Names::new();
    for ((_, file), content) in files.iter().zip(read) {
        match content {
            Ok(Content::Schematic(content)) => schematic = content,
            Ok(Content::Board(content)) => board = *content,
            Ok(Content::Library(library)) => {
                match keep_new(library, file, &mut names, &mut problems) {
                    Some(Library::Symbols(library)) => libraries.symbols.push(library),
                    Some(Library::Footprint(footprint)) => libraries.footprints.push(footprint),
                    Some(Library::Modules(modules)) => libraries.modules.modules.extend(modules),
                    None => {}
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

/// Where the lock of a project is: beside its `.nva_prj` file, with the
/// extension `.nva_lck`. `path` is as for [`open_project`].
///
/// Lock it with [`try_lock`](crate::utils::fs::try_lock) before changing the
/// project, so that two programs do not save over each other.
///
/// # Errors
///
/// Returns [`OpenError`] if the folder does not hold exactly one `.nva_prj`
/// file.
pub fn lock_path(path: impl AsRef<Path>) -> Result<PathBuf, OpenError> {
    Ok(project_file(path.as_ref())?.with_extension("nva_lck"))
}

/// Reads libraries alone, without the design that uses them.
///
/// `path` is a project, as for [`open_project`], and then its library folders
/// are read; or another folder, and then every library file below it; or one
/// library file. The files are in path order.
///
/// # Errors
///
/// Returns [`OpenError`] with every problem found: a file that cannot be read
/// or parsed, or two symbol libraries, footprints or modules with one name.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::project::load_libraries;
///
/// let files = load_libraries("example/files")?;
/// println!("{} library files", files.len());
/// # Ok::<(), nova_parser::parser::project::OpenError>(())
/// ```
pub fn load_libraries(path: impl AsRef<Path>) -> Result<Vec<LibraryFile>, OpenError> {
    let mut problems = Vec::new();
    let found = read_libraries(path.as_ref(), &mut problems)?;
    if problems.is_empty() {
        Ok(found)
    } else {
        Err(OpenError { problems })
    }
}

/// Reads libraries as [`load_libraries`] does, but leaves out what has a
/// problem.
///
/// # Errors
///
/// Returns [`OpenError`] if `path` cannot be read or holds no libraries.
pub(crate) fn read_libraries(
    path: &Path,
    problems: &mut Vec<Problem>,
) -> Result<Vec<LibraryFile>, OpenError> {
    let files = find_libraries(path, problems)?;
    let read = parallel::map(&files, usize::MAX, |(kind, file)| read_file(*kind, file));

    let mut found = Vec::new();
    let mut names = Names::new();
    for ((_, file), content) in files.iter().zip(read) {
        match content {
            Ok(Content::Library(library)) => {
                let kept = keep_new(library, file, &mut names, problems);
                found.extend(kept.map(|library| LibraryFile {
                    path: file.clone(),
                    library,
                }));
            }
            // Only library files are on the list.
            Ok(Content::Schematic(_) | Content::Board(_)) => {}
            Err(wrong) => problems.extend(wrong),
        }
    }
    Ok(found)
}

/// Where the libraries of a project are, and new ones go.
pub(crate) struct LibraryFolders {
    /// The folder of the project.
    pub root: PathBuf,
    /// The first folder for symbols.
    pub symbols: Option<PathBuf>,
    /// The first folder for footprints.
    pub footprints: Option<PathBuf>,
}

/// The library folders of a project, which is named as for [`open_project`].
pub(crate) fn library_folders(path: &Path) -> Result<LibraryFolders, OpenError> {
    let file = read_project(path)?;
    let first = |folders: &[PathBuf]| Some(below(file.root(), folders.first()?));
    let folders = &file.manifest().libraries;
    Ok(LibraryFolders {
        root: file.root().to_path_buf(),
        symbols: first(&folders.symbols),
        footprints: first(&folders.footprints),
    })
}

/// The library files `path` stands for.
fn find_libraries(
    path: &Path,
    problems: &mut Vec<Problem>,
) -> Result<Vec<(FileKind, PathBuf)>, OpenError> {
    let fail = |message: String| OpenError {
        problems: vec![Problem::new(path, message)],
    };
    let metadata =
        std::fs::metadata(path).map_err(|error| fail(format!("cannot read: {error}")))?;
    let is_library = |kind: &FileKind| {
        matches!(
            kind,
            FileKind::SymbolLibrary | FileKind::Footprint | FileKind::Module
        )
    };
    if is_project(path) {
        let file = read_project(path)?;
        let below_root = |folder: &Path| below(file.root(), folder);
        let folders = &file.manifest().libraries;
        return Ok(library_files(folders, &below_root, problems));
    }
    if metadata.is_dir() {
        let mut files = BTreeMap::new();
        walk(path, problems, &mut |file| {
            if let Some(kind) = FileKind::from_path(&file).filter(is_library) {
                files.insert(file, kind);
            }
        });
        return Ok(files.into_iter().map(|(file, kind)| (kind, file)).collect());
    }
    match FileKind::from_path(path).filter(is_library) {
        Some(kind) => Ok(vec![(kind, path.to_path_buf())]),
        None => Err(fail("not a library file".into())),
    }
}

/// Whether the path is a project file or a folder holding one.
fn is_project(path: &Path) -> bool {
    let is_manifest = |path: &Path| FileKind::from_path(path) == Some(FileKind::Project);
    match std::fs::read_dir(path) {
        Ok(entries) => entries.flatten().any(|entry| is_manifest(&entry.path())),
        Err(_) => is_manifest(path),
    }
}

/// Reads the project file that `path` names or holds.
fn read_project(path: &Path) -> Result<prj_parser::Project, OpenError> {
    let path = project_file(path)?;
    parse_prj(&path).map_err(|error| {
        // Read again only to say where the mistake is.
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        OpenError {
            problems: prj_problems(&path, &text, error),
        }
    })
}

/// A path of the project file, which is relative to the project folder.
fn below(root: &Path, path: &Path) -> PathBuf {
    root.join(path.strip_prefix(".").unwrap_or(path))
}

/// Each name in the libraries with the file that used it first.
type Names<'a> = BTreeMap<(&'static str, String), &'a Path>;

/// The library without what has a name another file used, which is a problem.
fn keep_new<'a>(
    library: Library,
    file: &'a Path,
    names: &mut Names<'a>,
    problems: &mut Vec<Problem>,
) -> Option<Library> {
    let mut is_new = |kind: &'static str, name: &str| {
        let first = *names.entry((kind, name.to_string())).or_insert(file);
        if first != file {
            let message = format!("{kind} {name:?} is also in {}", first.display());
            problems.push(Problem::new(file, message));
        }
        first == file
    };
    match library {
        Library::Symbols(library) => {
            is_new("symbol library", &library.name).then_some(Library::Symbols(library))
        }
        Library::Footprint(footprint) => {
            is_new("footprint", &footprint.name).then_some(Library::Footprint(footprint))
        }
        Library::Modules(mut modules) => {
            modules.retain(|module| is_new("module", &module.name));
            Some(Library::Modules(modules))
        }
    }
}

/// The `.nva_prj` file that `path` names, or that is in the folder it names.
///
/// # Errors
///
/// Returns [`OpenError`] if a folder does not hold exactly one `.nva_prj` file.
pub fn project_file(path: impl AsRef<Path>) -> Result<PathBuf, OpenError> {
    let path = path.as_ref();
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
    Board(Box<Board>),
    Library(Library),
}

/// Reads a document or a library file. The project file is not read here.
fn read_file(kind: FileKind, file: &Path) -> Result<Content, Vec<Problem>> {
    let problems = |error| file_problems(file, error);
    match kind {
        FileKind::Schematic => parse_sch(file).map(Content::Schematic).map_err(problems),
        FileKind::Board => (parse_pcb(file).map(Box::new))
            .map(Content::Board)
            .map_err(problems),
        FileKind::SymbolLibrary => parse_sym(file)
            .map(|library| Content::Library(Library::Symbols(library)))
            .map_err(problems),
        FileKind::Footprint => parse_fp(file)
            .map(|footprint| Content::Library(Library::Footprint(footprint)))
            .map_err(problems),
        FileKind::Module => parse_mod(file)
            .map(|library| Content::Library(Library::Modules(library.modules)))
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
