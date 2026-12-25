//! Opening a whole project: its schematic, board and libraries.
//!
//! [`parse_prj`] reads only the project file. [`open_project`] also reads what
//! it names, into the [`Project`] that editors change, and [`save_schematic`]
//! writes the sheets of its schematic. [`load_libraries`] reads libraries alone.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use nova_core::{
    Analysis, Board, FIRST_SHEET, Footprint, Id, Libraries, Module, Project, Schematic, Sheet,
    Simulation, Source, SymbolLibrary, Variant, parallel,
};

use crate::parser::check_parse::{
    FileKind, Problem, file_problems, mod_problems, prj_problems, walk,
};
use crate::parser::fp_parser::parse_fp;
use crate::parser::mod_parser::parse_mod;
use crate::parser::pcb_parser::parse_pcb;
use crate::parser::prj_parser::{
    self, ProjectAnalysis, ProjectDocuments, ProjectLibraries, ProjectManifest, ProjectSimulation,
    ProjectSource, ProjectVariant, SourceKind, parse_prj, save_prj,
};
use crate::parser::sch_parser::{parse_sch, serialize_sheet};
use crate::parser::solid::find_solids;
use crate::parser::sym_parser::parse_sym;
use crate::utils::fs::{check_inside, write_replacing};

/// A project that was opened from disk.
#[derive(Debug)]
pub struct Opened {
    /// The design.
    pub project: Project,
    /// The project file, with its settings and the paths of the documents.
    pub file: prj_parser::Project,
}

impl Opened {
    /// Where the first sheet of the schematic is.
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
/// Every sheet of the schematic and the board are read, and every `.nva_sym`,
/// `.nva_fp` and `.nva_mod` file below the library folders. A library folder
/// that does not exist is left out.
///
/// # Errors
///
/// Returns [`OpenError`] with every problem found, so that they can be fixed
/// together:
///
/// - The folder does not hold exactly one `.nva_prj` file.
/// - A file is missing or cannot be read or parsed.
/// - Two symbol libraries, footprints or modules have the same name.
/// - Two sheets use one ID.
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

    // One list of everything to read, so that the sheets, the board and the
    // libraries are read at the same time.
    let mut problems = Vec::new();
    let sheets = sheet_files(documents);
    let mut files: Vec<(FileKind, PathBuf)> = (sheets.iter())
        .map(|sheet| (FileKind::Schematic, file.root().join(sheet)))
        .collect();
    files.push((FileKind::Board, below_root(&documents.board)));
    let mut walk_problems = Vec::new();
    files.extend(library_files(
        &manifest.libraries,
        &below_root,
        &mut walk_problems,
    ));
    let read = parallel::map(&files, usize::MAX, |(kind, file)| read_file(*kind, file));

    let mut pages = Vec::new();
    let mut board = Board::default();
    let mut libraries = Libraries::default();
    let mut names = Names::new();
    // The sheets are the first files.
    let mut sheets = sheets.into_iter();
    for ((_, file), content) in files.iter().zip(read) {
        let sheet = sheets.next();
        match content {
            Ok(Content::Schematic(content)) => pages.extend(sheet.map(|sheet| (sheet, content))),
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
    let (mut schematic, wrong) = join_sheets(pages);
    take_lists(&mut schematic, manifest);
    problems.extend(
        (wrong.into_iter()).map(|(sheet, message)| Problem::new(&file.root().join(sheet), message)),
    );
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

/// The files of the sheets of a design, the first one first, as
/// [`Sheet::file`] has them.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::prj_parser::ProjectDocuments;
/// use nova_parser::parser::project::sheet_files;
///
/// let documents = ProjectDocuments {
///     main_schematic: "./blink.nva_sch".into(),
///     schematics: vec!["./power.nva_sch".into()],
///     board: "./blink.nva_pcb".into(),
/// };
/// assert_eq!(sheet_files(&documents), ["blink.nva_sch", "power.nva_sch"]);
/// ```
pub fn sheet_files(documents: &ProjectDocuments) -> Vec<String> {
    let mut files = Vec::new();
    let mut known = HashSet::new();
    for path in [&documents.main_schematic]
        .into_iter()
        .chain(&documents.schematics)
    {
        let file = plain_path(path);
        if known.insert(file.clone()) {
            files.push(file);
        }
    }
    files
}

/// A relative path without a `.` in it, with `/` between its parts.
fn plain_path(path: &Path) -> String {
    let parts = path.components().filter(|part| *part != Component::CurDir);
    let parts = parts.map(|part| part.as_os_str().to_string_lossy());
    parts.collect::<Vec<_>>().join("/")
}

/// Puts sheets that were read one by one, each with its file, together as one
/// schematic. The first one is the first sheet.
///
/// Also returns what is wrong, with the file: a sheet has an ID that a sheet
/// before it uses. Of that sheet nothing is taken over.
pub fn join_sheets(
    pages: impl IntoIterator<Item = (String, Schematic)>,
) -> (Schematic, Vec<(String, String)>) {
    let mut pages = pages.into_iter();
    let mut wrong = Vec::new();
    let Some((file, mut schematic)) = pages.next() else {
        return (Schematic::default(), wrong);
    };
    for sheet in &mut schematic.sheets {
        sheet.file.clone_from(&file);
    }
    let mut used: HashSet<Id> = schematic.ids().collect();
    for (file, page) in pages {
        if let Some(id) = page.ids().find(|id| used.contains(id)) {
            wrong.push((file, format!("the ID {id} is also used on another sheet")));
            continue;
        }
        used.extend(page.ids());
        let name = page.sheets.first().map(|sheet| sheet.name.clone());
        let sheet = Sheet::new(name.unwrap_or_default(), file);
        schematic.add_page(sheet.id, page);
        schematic.sheets.push(sheet);
    }
    (schematic, wrong)
}

/// Gives a schematic what its project file lists: the variants and the
/// simulations.
pub fn take_lists(schematic: &mut Schematic, manifest: &ProjectManifest) {
    schematic.variants = listed_variants(manifest);
    schematic.simulations = manifest.simulations.iter().map(simulation_of).collect();
}

/// The variants of a design, which its project file lists.
fn listed_variants(manifest: &ProjectManifest) -> Vec<Variant> {
    let variants = manifest.variants.iter().map(|variant| Variant {
        name: variant.name.clone(),
        about: variant.description.clone(),
    });
    variants.collect()
}

fn simulation_of(listed: &ProjectSimulation) -> Simulation {
    let analysis = match listed.analysis.clone() {
        ProjectAnalysis::Point => Analysis::Point,
        ProjectAnalysis::Sweep {
            source,
            from,
            to,
            step,
        } => Analysis::Sweep {
            source,
            from,
            to,
            step,
        },
        ProjectAnalysis::Frequency { from, to, points } => Analysis::Frequency { from, to, points },
        ProjectAnalysis::Time { stop, step } => Analysis::Time { stop, step },
    };
    let sources = listed.sources.iter().cloned().map(|source| Source {
        name: source.name,
        is_current: source.kind == SourceKind::Current,
        plus: source.plus,
        minus: source.minus,
        drive: source.drive,
    });
    Simulation {
        name: listed.name.clone(),
        analysis,
        ground: listed.ground.clone(),
        sources: sources.collect(),
        probes: listed.probes.clone(),
    }
}

/// The opposite of [`simulation_of`].
fn listed_simulation(simulation: &Simulation) -> ProjectSimulation {
    let analysis = match simulation.analysis.clone() {
        Analysis::Point => ProjectAnalysis::Point,
        Analysis::Sweep {
            source,
            from,
            to,
            step,
        } => ProjectAnalysis::Sweep {
            source,
            from,
            to,
            step,
        },
        Analysis::Frequency { from, to, points } => ProjectAnalysis::Frequency { from, to, points },
        Analysis::Time { stop, step } => ProjectAnalysis::Time { stop, step },
    };
    let sources = simulation.sources.iter().cloned();
    let sources = sources.map(|source| ProjectSource {
        name: source.name,
        kind: match source.is_current {
            true => SourceKind::Current,
            false => SourceKind::Voltage,
        },
        plus: source.plus,
        minus: source.minus,
        drive: source.drive,
    });
    ProjectSimulation {
        name: simulation.name.clone(),
        analysis,
        ground: simulation.ground.clone(),
        probes: simulation.probes.clone(),
        sources: sources.collect(),
    }
}

/// Lists the sheets, the variants and the simulations of a schematic in what a
/// project file says. Sheets that were listed keep their spelling, and the file of the first
/// one stays the same.
///
/// Returns whether that changed something.
///
/// # Examples
///
/// ```
/// use nova_core::{Schematic, Sheet};
/// use nova_parser::parser::prj_parser::parse_prj_str;
/// use nova_parser::parser::project::list_schematic;
///
/// let mut manifest = parse_prj_str(r#"
///     format_version = "1.0.0"
///     [project]
///     id = "550e8400-e29b-41d4-a716-446655440000"
///     name = "blink"
///     version = "0.1.0"
///     license = "MIT"
///     [settings]
///     coordinate_resolution = "1nm"
///     language = "en-US"
///     [documents]
///     main-schematic = "./blink.nva_sch"
///     board = "./blink.nva_pcb"
///     [libraries]
/// "#)?;
/// let mut schematic = Schematic::default();
/// schematic.sheets.push(Sheet::new("Power", "power.nva_sch"));
/// assert!(list_schematic(&mut manifest, &schematic));
/// assert_eq!(manifest.documents.schematics, ["./power.nva_sch"].map(std::path::PathBuf::from));
/// assert!(!list_schematic(&mut manifest, &schematic));
/// # Ok::<(), nova_parser::parser::prj_parser::ProjectError>(())
/// ```
pub fn list_schematic(manifest: &mut ProjectManifest, schematic: &Schematic) -> bool {
    let simulations = schematic.simulations.iter().map(listed_simulation);
    let simulations: Vec<_> = simulations.collect();
    let mut is_other = simulations != manifest.simulations;
    manifest.simulations = simulations;
    if listed_variants(manifest) != schematic.variants {
        is_other = true;
        let variants = schematic.variants.iter().map(|variant| ProjectVariant {
            name: variant.name.clone(),
            description: variant.about.clone(),
        });
        manifest.variants = variants.collect();
    }
    list_sheets(&mut manifest.documents, schematic) || is_other
}

fn list_sheets(documents: &mut ProjectDocuments, schematic: &Schematic) -> bool {
    let further = schematic.sheets.iter().skip(1).map(|sheet| &sheet.file);
    if further.clone().eq(sheet_files(documents).iter().skip(1)) {
        return false;
    }
    let old = &documents.schematics;
    let spelled = |name: &String| {
        let old = old.iter().find(|path| plain_path(path) == *name);
        old.cloned().unwrap_or_else(|| format!("./{name}").into())
    };
    documents.schematics = further.map(spelled).collect();
    true
}

/// Writes the schematic of a project, each sheet into its file, and lists the
/// sheets, the variants and the simulations in the project file. Files in which
/// nothing changes are not touched.
///
/// The file of a sheet that is not there any more stays, but is no longer
/// listed.
///
/// # Errors
///
/// Returns the file that cannot be written and why. What was written before it
/// stays written.
pub fn save_schematic(
    file: &mut prj_parser::Project,
    schematic: &Schematic,
) -> Result<(), Problem> {
    let known: HashSet<Id> = schematic.sheets.iter().map(|sheet| sheet.id).collect();
    if !schematic.sheets_in_use().is_subset(&known) {
        let message = "cannot save: something is on no sheet of the schematic";
        return Err(Problem::new(file.manifest_path(), message));
    }
    let mut manifest = file.manifest().clone();
    let is_other_list = list_schematic(&mut manifest, schematic);
    for (sheet, name) in schematic
        .sheets
        .iter()
        .zip(sheet_files(&manifest.documents))
    {
        let path = file.root().join(name);
        let wrong = |error: String| Problem::new(&path, error);
        let text =
            serialize_sheet(schematic, sheet.id).map_err(|error| wrong(error.to_string()))?;
        if std::fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
            continue;
        }
        if sheet.id != FIRST_SHEET {
            // The first one is wherever the user keeps it.
            check_inside(&path, file.root())
                .map_err(|error| Problem::new(file.manifest_path(), error))?;
        }
        (path.parent().map_or(Ok(()), std::fs::create_dir_all))
            .and_then(|()| write_replacing(&path, &text))
            .map_err(|error| wrong(error.to_string()))?;
    }
    if !is_other_list {
        return Ok(());
    }
    // Written last, so that it never names a sheet that is missing.
    *file.manifest_mut() = manifest;
    save_prj(file).map_err(|error| Problem::new(file.manifest_path(), error.to_string()))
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

/// The folder of a project, which is named as for [`open_project`], and every
/// folder that it lists for anything of a library.
pub(crate) fn all_library_folders(path: &Path) -> Result<(PathBuf, Vec<PathBuf>), OpenError> {
    let file = read_project(path)?;
    let lists = &file.manifest().libraries;
    let folders = [&lists.symbols, &lists.footprints, &lists.models];
    let folders = folders.into_iter().flatten();
    let folders = folders.map(|folder| below(file.root(), folder)).collect();
    Ok((file.root().to_path_buf(), folders))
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
    let library = |mut library| {
        find_solids(file, &mut library);
        Content::Library(library)
    };
    match kind {
        FileKind::Schematic => parse_sch(file).map(Content::Schematic).map_err(problems),
        FileKind::Board => (parse_pcb(file).map(Box::new))
            .map(Content::Board)
            .map_err(problems),
        FileKind::SymbolLibrary => parse_sym(file)
            .map(|symbols| library(Library::Symbols(symbols)))
            .map_err(problems),
        FileKind::Footprint => parse_fp(file)
            .map(|footprint| library(Library::Footprint(footprint)))
            .map_err(problems),
        FileKind::Module => parse_mod(file)
            .map(|modules| library(Library::Modules(modules.modules)))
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
