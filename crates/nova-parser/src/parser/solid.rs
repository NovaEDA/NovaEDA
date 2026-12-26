//! Linking footprints to the 3D models of their parts.
//!
//! A footprint names the file of its model by a path that is relative to the
//! folder of the footprint's own file, which is a `.nva_fp` file or the
//! `.nva_mod` file that its module is in. One that names none has the model
//! that lies beside that file under the same name.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use nova_core::{Footprint, Id, Libraries, Project, SOLID_ENDINGS};

use crate::parser::check_parse::FileKind;
use crate::parser::fp_parser::{parse_fp, save_fp};
use crate::parser::mod_parser::{parse_mod, save_mod};
use crate::parser::project::{Library, LibraryFile};
use crate::utils::path::{is_valid_file_name, relative_path};

/// The name of the model that lies beside the file `file` and has the name of a
/// footprint in it. If the footprint is the only one in the file, the model can
/// have the name of the file as well.
///
/// ```no_run
/// use std::path::Path;
/// use nova_parser::parser::solid::solid_beside;
///
/// let model = solid_beside(Path::new("lib/chip.nva_mod"), "SO_8", true);
/// // It is looked for as `lib/SO_8.step` and then as `lib/chip.step`.
/// println!("{model:?}");
/// ```
pub fn solid_beside(file: &Path, footprint: &str, is_only: bool) -> Option<String> {
    let folder = file.parent()?;
    let own = file.file_stem()?.to_str().filter(|_| is_only);
    let names = [Some(footprint), own].into_iter().flatten();
    let names = names.filter(|name| is_valid_file_name(name));
    SOLID_ENDINGS.iter().find_map(|ending| {
        let mut names = names.clone().map(|name| format!("{name}.{ending}"));
        names.find(|name| folder.join(name).is_file())
    })
}

/// Gives the footprints of a library file that name no model the one beside
/// the file, if there is one.
pub(crate) fn find_solids(file: &Path, library: &mut Library) {
    let find = |footprint: &mut Footprint, is_only: bool| {
        if footprint.solid.is_none() {
            footprint.solid = solid_beside(file, &footprint.name, is_only);
        }
    };
    match library {
        Library::Symbols(_) => {}
        Library::Footprint(footprint) => find(footprint, true),
        Library::Modules(modules) => {
            let is_only = modules.len() == 1;
            for module in modules {
                find(&mut module.footprint, is_only);
            }
        }
    }
}

/// The path by which a footprint in the folder `folder` names the model in the
/// file `model`.
///
/// # Errors
///
/// Returns what to tell the user: the file is not there, it is not in a format
/// for models, or there is no relative path to it, as to another drive.
pub fn solid_path(model: &Path, folder: &Path) -> Result<String, String> {
    let wrong = |what: String| format!("{}: {what}", model.display());
    let ending = model.extension().unwrap_or_default().to_string_lossy();
    if !SOLID_ENDINGS.contains(&&*ending.to_lowercase()) {
        let known = SOLID_ENDINGS.join(", ");
        return Err(wrong(format!("not a 3D model, which ends in {known}")));
    }
    let about = std::fs::metadata(model).map_err(|error| wrong(error.to_string()))?;
    if !about.is_file() {
        return Err(wrong("this is not a file".to_string()));
    }

    // A folder can have several names, as `/tmp` has on a Mac. The way between
    // the real ones is only taken if it is the shorter one.
    let absolute = |path: &Path| std::path::absolute(path).ok();
    let as_named = || relative_path(&absolute(model)?, &absolute(folder)?);
    let as_real = || {
        let beside = absolute(model)?.parent()?.canonicalize().ok()?;
        let folder = absolute(folder)?.canonicalize().ok()?;
        relative_path(&beside.join(model.file_name()?), &folder)
    };
    let ups = |path: &String| path.split('/').filter(|part| *part == "..").count();
    let paths = [as_named(), as_real()].into_iter().flatten();
    (paths.min_by_key(ups)).ok_or_else(|| {
        wrong(format!(
            "there is no relative path from {}",
            folder.display()
        ))
    })
}

/// Links the footprint `name` in a `.nva_fp` or `.nva_mod` file to the model in
/// the file `model`, or to none, and saves the file. Returns what is in it now,
/// with the models that lie beside it.
///
/// # Errors
///
/// Returns what to tell the user: what [`solid_path`] says, there is no such
/// footprint, or the file cannot be read or written. It is then as it was.
pub fn link_solid(file: &Path, name: &str, model: Option<&Path>) -> Result<Library, String> {
    let wrong = |what: String| format!("{}: {what}", file.display());
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let solid = model.map(|model| solid_path(model, folder)).transpose()?;
    let missing = || wrong(format!("there is no footprint {name:?}"));
    let mut library = match FileKind::from_path(file) {
        Some(FileKind::Footprint) => {
            let mut footprint = parse_fp(file).map_err(|error| wrong(error.to_string()))?;
            if footprint.name != name {
                return Err(missing());
            }
            if footprint.solid != solid {
                footprint.solid = solid;
                save_fp(file, &footprint).map_err(|error| wrong(error.to_string()))?;
            }
            Library::Footprint(footprint)
        }
        Some(FileKind::Module) => {
            let mut library = parse_mod(file).map_err(|error| wrong(error.to_string()))?;
            let module = library
                .modules
                .iter_mut()
                .find(|module| module.name == name);
            let Footprint { solid: known, .. } = &mut module.ok_or_else(missing)?.footprint;
            if *known != solid {
                *known = solid;
                save_mod(file, &library).map_err(|error| wrong(error.to_string()))?;
            }
            Library::Modules(library.modules)
        }
        _ => return Err(wrong("not a .nva_fp or .nva_mod file".to_string())),
    };
    find_solids(file, &mut library);
    Ok(library)
}

/// The most bytes that one file with a model may have.
pub const LARGEST_SOLID: u64 = 1 << 26;

/// The most bytes that the models of one board may have together.
const MOST_BYTES: u64 = 1 << 28;

/// A file with a model that footprints name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolidFile {
    /// Where it is.
    pub path: PathBuf,
    /// How the first of the footprints names it.
    pub name: String,
    /// The footprints that have this model.
    pub footprints: Vec<String>,
}

/// The files with the models of footprints with these names. `folder_of` says
/// in which folder the file of a footprint is. A model is there once, however
/// many footprints name it and however they do so.
pub fn solid_files<'n, 'f>(
    libraries: &Libraries,
    names: impl IntoIterator<Item = &'n str>,
    folder_of: impl Fn(&str) -> Option<&'f Path>,
) -> Vec<SolidFile> {
    let mut files: BTreeMap<PathBuf, SolidFile> = BTreeMap::new();
    let mut known = HashSet::new();
    for name in names.into_iter().filter(|name| known.insert(*name)) {
        let footprint = libraries.footprint(name);
        let Some(solid) = footprint.and_then(|footprint| footprint.solid.as_ref()) else {
            continue;
        };
        let path = folder_of(name).unwrap_or(Path::new("")).join(solid);
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        let file = files.entry(real).or_insert_with(|| SolidFile {
            path,
            name: solid.clone(),
            footprints: Vec::new(),
        });
        file.footprints.push(name.to_string());
    }
    files.into_values().collect()
}

/// In which folder the file of each footprint is.
pub fn footprint_folders(files: &[LibraryFile]) -> HashMap<&str, &Path> {
    let folders = files.iter().flat_map(|file| {
        let names: Vec<&str> = match &file.library {
            Library::Symbols(_) => Vec::new(),
            Library::Footprint(footprint) => vec![&footprint.name],
            Library::Modules(modules) => modules.iter().map(|module| &*module.name).collect(),
        };
        let folder = file.path.parent().unwrap_or(Path::new(""));
        names.into_iter().map(move |name| (name, folder))
    });
    folders.collect()
}

/// How many bytes a file with a model has.
///
/// # Errors
///
/// Returns what to tell the user if it is not there, no file or too large.
pub fn solid_size(path: &Path) -> Result<u64, String> {
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("this is not a file".to_string());
    }
    match about.len() {
        size if size > LARGEST_SOLID => {
            Err(format!("it is larger than {} MB", LARGEST_SOLID >> 20))
        }
        size => Ok(size),
    }
}

/// Reads a file that had this many bytes when they were counted.
///
/// # Errors
///
/// Returns what to tell the user if it cannot be read or is longer now.
pub fn read_solid(path: &Path, size: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|error| error.to_string())?;
    let read = file.take(size + 1).read_to_end(&mut bytes);
    read.map_err(|error| error.to_string())?;
    match bytes.len() as u64 > size {
        true => Err("it is being written".to_string()),
        false => Ok(bytes),
    }
}

/// The models of footprints that are in the format STEP.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepSolids {
    /// The files, each with how a footprint names it.
    pub files: Vec<(String, Vec<u8>)>,
    /// Which of them each footprint has.
    pub numbers: HashMap<String, usize>,
    /// Why others are not there.
    pub problems: Vec<String>,
}

/// Reads the models of the parts on a board that are in the format STEP, other
/// than of those in `left_out`. `folder_of` says in which folder the file of a
/// footprint is. What cannot be read is left out, and so is what is too much
/// for one board.
pub fn step_solids<'f>(
    project: &Project,
    left_out: &BTreeSet<Id>,
    folder_of: impl Fn(&str) -> Option<&'f Path>,
) -> StepSolids {
    let parts = project.board.parts.iter();
    let parts = parts.filter(|(id, _)| !left_out.contains(id));
    let names = parts.filter_map(|(_, part)| part.footprint.as_deref());
    let files = solid_files(&project.libraries, names, folder_of);
    let mut solids = StepSolids::default();
    let mut left = MOST_BYTES;
    for SolidFile {
        path,
        name,
        footprints,
    } in files
    {
        let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
        let read = match ending == "step" || ending == "stp" {
            false => Err("only models in the format STEP can be written".to_string()),
            true => solid_size(&path).and_then(|size| match size <= left {
                true => read_solid(&path, size),
                false => Err("the models of this board are too much together".to_string()),
            }),
        };
        match read {
            Ok(bytes) => {
                left = left.saturating_sub(bytes.len() as u64);
                let number = solids.files.len();
                solids.files.push((name, bytes));
                let numbers = footprints.into_iter().map(|name| (name, number));
                solids.numbers.extend(numbers);
            }
            Err(error) => solids.problems.push(format!("{name}: {error}")),
        }
    }
    solids
}
