//! The standard library: parts that every project can take.
//!
//! It is a folder of library files, which can be in folders inside one another
//! to any depth. A [`Shelf`] holds what is in it. A project does not use the
//! shelf itself: it gets a copy of the parts it needs with [`Shelf::take`], so
//! that it can be opened where there is no such folder, and does not change
//! when the shelf does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nova_core::{Footprint, Module, ModuleLibrary, SOLID_ENDINGS, SymbolInfo, SymbolLibrary};

use crate::parser::check_parse::Problem;
use crate::parser::fp_parser::serialize_fp;
use crate::parser::mod_parser::serialize_mod;
use crate::parser::project::{
    Library, LibraryFile, library_folders, load_libraries, read_libraries,
};
use crate::parser::sym_parser::{save_sym, serialize_sym};
use crate::utils::fs::{check_inside, write_new, write_replacing};
use crate::utils::path::is_valid_file_name;

/// The environment variable that names the folder of the standard library, in
/// the place of the one that comes with the program or was loaded. If it is
/// empty there is none.
pub const FOLDER_VARIABLE: &str = "NOVA_LIBRARY";

/// Where the standard library is, beside or above the program.
const FOLDER: &str = "library/std";

/// How many folders above the program are looked into. A program that was just
/// built is this far below the folder of its source.
const NEAR: usize = 4;

/// The file that says which of the libraries that were loaded is used.
const CURRENT: &str = "current";

/// The folder of the standard library, if there is one: the one that
/// [`FOLDER_VARIABLE`] names, or else the one that comes with the program, or
/// else the one that was loaded.
pub fn standard_folder() -> Option<PathBuf> {
    match std::env::var_os(FOLDER_VARIABLE) {
        Some(folder) if folder.is_empty() => None,
        Some(folder) => Some(folder.into()),
        None => {
            let program = std::env::current_exe();
            let program = program.and_then(|program| program.canonicalize()).ok();
            let near = program.and_then(|program| folder_near(&program));
            near.or_else(|| loaded_folder(&data_folder()?))
        }
    }
}

/// Where the program keeps what it loads: large files that it can load again.
pub fn data_folder() -> Option<PathBuf> {
    let variable = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(target_os = "windows") {
        // Not the one that goes along to other computers.
        Some(variable("LOCALAPPDATA")?.join("Nova"))
    } else if cfg!(target_os = "macos") {
        Some(variable("HOME")?.join("Library/Application Support/Nova"))
    } else {
        let data = variable("XDG_DATA_HOME");
        let data = data.or_else(|| Some(variable("HOME")?.join(".local/share")));
        Some(data?.join("nova"))
    }
}

/// The folder in that of [`data_folder`] in which each library that is loaded
/// has a folder of its own.
pub fn loads_folder(data: &Path) -> PathBuf {
    data.join("library")
}

/// The standard library that was loaded, if there is one, which
/// [`use_loaded`] says.
pub fn loaded_folder(data: &Path) -> Option<PathBuf> {
    let loads = loads_folder(data);
    let name = std::fs::read_to_string(loads.join(CURRENT)).ok()?;
    let name = Some(name.trim()).filter(|name| is_valid_file_name(name))?;
    Some(loads.join(name).join("std")).filter(|folder| folder.is_dir())
}

/// Makes a library that was loaded the standard library. `name` is that of its
/// folder in [`loads_folder`], and its parts are in the folder `std` of that.
///
/// The one that was used before is used until this is done, also if the
/// program ends in between.
///
/// # Errors
///
/// Returns the error of writing that down.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use nova_parser::parser::shelf::{loaded_folder, use_loaded};
///
/// let data = Path::new("data");
/// use_loaded(data, "parts-1")?;
/// assert_eq!(loaded_folder(data), Some("data/library/parts-1/std".into()));
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn use_loaded(data: &Path, name: &str) -> std::io::Result<()> {
    write_replacing(&loads_folder(data).join(CURRENT), name)
}

/// The folder `library/std` in the folder of a program or in one above it.
pub fn folder_near(program: &Path) -> Option<PathBuf> {
    (program.ancestors().skip(1).take(NEAR))
        .map(|folder| folder.join(FOLDER))
        .find(|folder| folder.is_dir())
}

/// What is in a folder of libraries, found by name.
#[derive(Debug, Default)]
pub struct Shelf {
    folder: PathBuf,
    files: Vec<LibraryFile>,
    problems: Vec<Problem>,
    /// The file of each symbol library and module, and which module of it.
    libraries: HashMap<String, (usize, usize)>,
    /// The same for footprints, which can be those of modules.
    footprints: HashMap<String, (usize, usize)>,
}

impl Shelf {
    /// Reads every library file in a folder and in all folders inside it.
    ///
    /// Files that cannot be read are left out, and of two libraries or
    /// footprints with the same name the later one; [`Shelf::problems`] says
    /// so.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use nova_parser::parser::shelf::Shelf;
    ///
    /// let shelf = Shelf::open("library/std");
    /// if let Some(symbol) = shelf.symbol("R_0603/Resistor/0603") {
    ///     println!("{:?}", symbol.about);
    /// }
    /// ```
    pub fn open(folder: impl AsRef<Path>) -> Self {
        let folder = folder.as_ref();
        let mut problems = Vec::new();
        let files = read_libraries(folder, &mut problems).unwrap_or_else(|error| {
            problems.extend(error.problems);
            Vec::new()
        });
        let mut shelf = Shelf {
            folder: folder.to_path_buf(),
            problems,
            ..Shelf::default()
        };
        for (at, file) in files.iter().enumerate() {
            let (libraries, footprints) = (&mut shelf.libraries, &mut shelf.footprints);
            match &file.library {
                Library::Symbols(library) => {
                    libraries.entry(library.name.clone()).or_insert((at, 0));
                }
                Library::Footprint(footprint) => {
                    (footprints.entry(footprint.name.clone())).or_insert((at, 0));
                }
                Library::Modules(modules) => {
                    for (nth, module) in modules.iter().enumerate() {
                        (libraries.entry(module.name.clone())).or_insert((at, nth));
                        (footprints.entry(module.footprint.name.clone())).or_insert((at, nth));
                    }
                }
            }
        }
        shelf.files = files;
        shelf
    }

    /// The folder that was read.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// What could not be read, or has a name that was there already.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Every library file, in path order, with the folder it is in: a path
    /// below that of the shelf, such as `Resistor/SMD`, which is empty for a
    /// file that is in no other folder.
    pub fn files(&self) -> impl Iterator<Item = (String, &LibraryFile)> {
        self.files.iter().map(|file| {
            let folder = file.path.parent().unwrap_or(Path::new(""));
            let place = folder.strip_prefix(&self.folder).unwrap_or(folder);
            let names: Vec<_> = (place.components())
                .map(|name| name.as_os_str().to_string_lossy())
                .collect();
            (names.join("/"), file)
        })
    }

    /// The symbol with the name that a schematic gives it, with what it takes
    /// over from its groups.
    pub fn symbol(&self, lib: &str) -> Option<SymbolInfo> {
        let (name, path) = lib.split_once('/')?;
        match self.library(name)? {
            Found::Symbols(library) => library.resolve(path),
            Found::Module(module, _) => module.symbols.resolve(path),
        }
    }

    /// The footprint of this name, which can be that of a module.
    pub fn footprint(&self, name: &str) -> Option<&Footprint> {
        let (at, nth) = *self.footprints.get(name)?;
        match &self.files[at].library {
            Library::Footprint(footprint) => Some(footprint),
            Library::Modules(modules) => modules.get(nth).map(|module| &module.footprint),
            Library::Symbols(_) => None,
        }
    }

    /// The symbol library or the module of this name.
    fn library(&self, name: &str) -> Option<Found<'_>> {
        let (at, nth) = *self.libraries.get(name)?;
        match &self.files[at].library {
            Library::Symbols(library) => Some(Found::Symbols(library)),
            Library::Modules(modules) => {
                (modules.get(nth)).map(|module| Found::Module(module, &self.files[at].path))
            }
            Library::Footprint(_) => None,
        }
    }

    /// Whether a symbol or a footprint, by the name that [`Shelf::take`] knows
    /// it by, is a part of a module.
    pub fn is_in_module(&self, name: &str) -> bool {
        match name.split_once('/') {
            Some((library, _)) => matches!(self.library(library), Some(Found::Module(..))),
            None => self.module_of(name).is_some(),
        }
    }

    /// The module that the footprint of this name is in.
    fn module_of(&self, footprint: &str) -> Option<&Module> {
        let (at, nth) = *self.footprints.get(footprint)?;
        match &self.files[at].library {
            Library::Modules(modules) => modules.get(nth),
            _ => None,
        }
    }

    /// Copies a part into the library folder of a project: a symbol, by the
    /// name a schematic gives it, or a footprint. Returns the files that were
    /// written, with all that is in them.
    ///
    /// A symbol of a symbol library is taken alone, into a library of the same
    /// name, and one of a module with the module. The footprint that a symbol
    /// names comes along if the shelf has it, and the 3D model of a footprint
    /// as a file beside it. What the project has already is left as it is.
    ///
    /// `project` is a folder or a `.nva_prj` file. Lock it first if another
    /// program could have it open.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user: there is no such part, the libraries of
    /// the project cannot be read, something else there has the name, or a
    /// file cannot be written.
    pub fn take(&self, name: &str, project: &Path) -> Result<Vec<LibraryFile>, String> {
        let known = load_libraries(project).map_err(|error| error.to_string())?;
        let folders = library_folders(project).map_err(|error| error.to_string())?;
        let mut receiver = Receiver {
            root: folders.root,
            symbols: folders.symbols,
            footprints: folders.footprints,
            shelf: self.folder.clone(),
            known,
        };
        let mut taken = Vec::new();
        if receiver.has(name) {
            return Ok(taken);
        }
        let mut wanted = Some(name.to_string());
        while let Some(name) = wanted.take() {
            let file = self.take_one(&name, &mut receiver)?;
            let footprint = self.symbol(&name).and_then(|symbol| symbol.footprint);
            receiver.known.retain(|known| known.path != file.path);
            receiver.known.push(file.clone());
            taken.push(file);
            wanted = footprint
                .filter(|footprint| self.footprint(footprint).is_some())
                .filter(|footprint| !receiver.has(footprint));
        }
        Ok(taken)
    }

    /// Copies one part without what belongs to it.
    fn take_one(&self, name: &str, receiver: &mut Receiver) -> Result<LibraryFile, String> {
        let missing = || format!("no part or footprint named {name:?} in the standard library");
        let Some((library, path)) = name.split_once('/') else {
            let (at, _) = *self.footprints.get(name).ok_or_else(missing)?;
            if let Some(module) = self.module_of(name) {
                return receiver.add_module(module, &self.files[at].path);
            }
            let footprint = self.footprint(name).ok_or_else(missing)?;
            return receiver.add_footprint(footprint, &self.files[at].path);
        };
        let symbol = self.symbol(name).ok_or_else(missing)?;
        match self.library(library).ok_or_else(missing)? {
            Found::Module(module, file) => receiver.add_module(module, file),
            Found::Symbols(_) => {
                let group = path.rsplit_once('/').map_or("", |(group, _)| group);
                receiver.add_symbol(library, group, symbol)
            }
        }
    }
}

/// What has symbols.
enum Found<'a> {
    Symbols(&'a SymbolLibrary),
    /// A module and the file it is in.
    Module(&'a Module, &'a Path),
}

/// A project that parts are copied into.
struct Receiver {
    root: PathBuf,
    /// Where new symbol libraries and modules go.
    symbols: Option<PathBuf>,
    /// Where new footprints go.
    footprints: Option<PathBuf>,
    /// What the parts come from.
    shelf: PathBuf,
    known: Vec<LibraryFile>,
}

impl Receiver {
    /// Whether there is a symbol or a footprint of this name.
    fn has(&self, name: &str) -> bool {
        self.known.iter().any(|file| match &file.library {
            Library::Footprint(footprint) => footprint.name == name,
            Library::Symbols(library) => (name.split_once('/'))
                .is_some_and(|(first, path)| library.name == first && library.get(path).is_some()),
            Library::Modules(modules) => modules.iter().any(|module| match name.split_once('/') {
                Some((first, path)) => module.name == first && module.symbols.get(path).is_some(),
                None => module.footprint.name == name,
            }),
        })
    }

    /// The file with a symbol library, a module or a footprint of this name.
    fn holder(&self, name: &str) -> Option<&LibraryFile> {
        self.known.iter().find(|file| match &file.library {
            Library::Symbols(library) => library.name == name,
            Library::Footprint(footprint) => footprint.name == name,
            Library::Modules(modules) => modules.iter().any(|module| module.name == name),
        })
    }

    /// Fails if something in the project has the name.
    fn check_free(&self, name: &str) -> Result<(), String> {
        match self.holder(name) {
            Some(file) => Err(in_the_way(name, file)),
            None => Ok(()),
        }
    }

    /// Adds a module of the file `from`.
    fn add_module(&self, module: &Module, from: &Path) -> Result<LibraryFile, String> {
        self.check_free(&module.name)?;
        let mut module = module.clone();
        let name = module.name.clone();
        let folder = self.symbols.as_ref().or(self.footprints.as_ref());
        let solid = self.add_solid(&mut module.footprint, from, folder)?;
        let modules = ModuleLibrary {
            modules: vec![module],
        };
        let path = serialize_mod(&modules)
            .map_err(|error| error.to_string())
            .and_then(|text| self.write(folder, &name, "nva_mod", &text));
        let path = path.inspect_err(|_| remove(solid))?;
        let library = Library::Modules(modules.modules);
        Ok(LibraryFile { path, library })
    }

    /// Adds a footprint of the file `from`.
    fn add_footprint(&self, footprint: &Footprint, from: &Path) -> Result<LibraryFile, String> {
        self.check_free(&footprint.name)?;
        let mut footprint = footprint.clone();
        let folder = self.footprints.as_ref();
        let solid = self.add_solid(&mut footprint, from, folder)?;
        let path = serialize_fp(&footprint)
            .map_err(|error| error.to_string())
            .and_then(|text| self.write(folder, &footprint.name, "nva_fp", &text));
        let path = path.inspect_err(|_| remove(solid))?;
        let library = Library::Footprint(footprint);
        Ok(LibraryFile { path, library })
    }

    /// Copies the 3D model of a footprint, which is of the file `from`, into the
    /// folder that the footprint goes to, and lets the footprint name it there.
    /// A model of the project that has its name is taken in its place. Returns
    /// the file that was made.
    fn add_solid(
        &self,
        footprint: &mut Footprint,
        from: &Path,
        folder: Option<&PathBuf>,
    ) -> Result<Option<PathBuf>, String> {
        let beside = from.parent().unwrap_or(Path::new(""));
        let solid = footprint.solid.as_ref().map(|solid| beside.join(solid));
        // One that is not there is named as before. So is one somewhere else, as
        // a library must not bring any file of the computer into a project.
        let is_here = |solid: &PathBuf| solid.is_file() && check_inside(solid, &self.shelf).is_ok();
        let Some(solid) = solid.filter(is_here) else {
            return Ok(None);
        };
        let ending = solid.extension().unwrap_or_default().to_string_lossy();
        let is_known = SOLID_ENDINGS.contains(&&*ending.to_lowercase());
        if !is_known || !is_valid_file_name(&footprint.name) {
            return Ok(None);
        }
        let name = format!("{}.{ending}", footprint.name);
        let made = if folder.is_some_and(|folder| folder.join(&name).is_file()) {
            None
        } else {
            let bytes = std::fs::read(&solid);
            let bytes = bytes.map_err(|error| format!("{}: {error}", solid.display()))?;
            Some(self.write(folder, &footprint.name, &ending, bytes)?)
        };
        footprint.solid = Some(name);
        Ok(made)
    }

    /// Adds a symbol to the library of this name, or to a new one.
    fn add_symbol(
        &self,
        name: &str,
        group: &str,
        symbol: SymbolInfo,
    ) -> Result<LibraryFile, String> {
        let is_library = |file: &&LibraryFile| matches!(&file.library, Library::Symbols(library) if library.name == name);
        if let Some(file) = self.known.iter().find(is_library) {
            let mut file = file.clone();
            if let Library::Symbols(library) = &mut file.library {
                check_inside(&file.path, &self.root)?;
                (library.put(group, symbol)).map_err(|error| error.to_string())?;
                save_sym(&file.path, library)
                    .map_err(|error| format!("{}: {error}", file.path.display()))?;
            }
            return Ok(file);
        }
        self.check_free(name)?;
        let mut library = SymbolLibrary {
            name: name.to_string(),
            entries: Vec::new(),
        };
        (library.put(group, symbol)).map_err(|error| error.to_string())?;
        let text = serialize_sym(&library).map_err(|error| error.to_string())?;
        let path = self.write(self.symbols.as_ref(), name, "nva_sym", &text)?;
        let library = Library::Symbols(library);
        Ok(LibraryFile { path, library })
    }

    /// Writes a new file in one of the folders of the project.
    fn write(
        &self,
        folder: Option<&PathBuf>,
        name: &str,
        extension: &str,
        text: impl AsRef<[u8]>,
    ) -> Result<PathBuf, String> {
        if !is_valid_file_name(name) {
            return Err(format!("{name:?} cannot be the name of a file"));
        }
        let folder = folder.ok_or("the project file names no folder for libraries")?;
        let path = folder.join(format!("{name}.{extension}"));
        check_inside(&path, &self.root)?;
        (std::fs::create_dir_all(folder))
            .and_then(|()| write_new(&path, text))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(path)
    }
}

/// Removes a file that was made for something that could not be written.
fn remove(made: Option<PathBuf>) {
    if let Some(made) = made {
        // The first error is the useful one; a failed cleanup is ignored.
        let _ = std::fs::remove_file(made);
    }
}

fn in_the_way(name: &str, file: &LibraryFile) -> String {
    format!(
        "{name:?} is something else in this project: {}",
        file.path.display()
    )
}
