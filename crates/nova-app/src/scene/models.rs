//! Reading the models of the parts on a board.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_core::{Project, parallel};
use nova_layout::fab::Allowance;
use nova_layout::{Bulk, Look};
use nova_vision::{Model, ModelError};

use crate::document::Document;

/// The most bytes that one file may have.
const LARGEST: u64 = 1 << 26;

/// How many files are read at once. Each can need a lot of memory.
const AT_ONCE: usize = 4;

/// What is said about a model that is one too many.
const TOO_MUCH: &str = "the models of this board are too much to show together";

/// How much the models of one board may be together. A board can be from
/// anyone, and looking at it is not to stop the computer.
#[derive(Debug, Clone, Copy)]
struct Limits {
    files: usize,
    bytes: u64,
    triangles: usize,
    /// How long the files are read. The ones that were begun are finished.
    time: Duration,
}

/// Far more than a real board needs.
const LIMITS: Limits = Limits {
    files: 1000,
    bytes: 1 << 28,
    triangles: 5_000_000,
    time: Duration::from_secs(20),
};

/// A file that footprints name.
#[derive(Debug)]
struct Named {
    path: PathBuf,
    /// How the first footprint names it.
    solid: String,
    footprints: Vec<String>,
}

/// The models of the parts on a board.
#[derive(Debug, Default)]
pub(super) struct Models {
    pub models: Vec<Model>,
    /// Which of them each footprint has.
    pub numbers: HashMap<String, usize>,
    /// Why some cannot be shown.
    pub problems: Vec<String>,
}

impl Models {
    /// Reads the models of the parts. `left_out` is how the user is told that
    /// some faces of one cannot be shown.
    pub fn read(document: &Document, project: &Project, look: &Look, left_out: &str) -> Self {
        // A file is read once, however many footprints name it, and however
        // they do so.
        let mut files: BTreeMap<PathBuf, Named> = BTreeMap::new();
        for bulk in &look.parts {
            let Some(name) = footprint_of(project, bulk) else {
                continue;
            };
            let footprint = project.libraries.footprint(name);
            let Some(solid) = footprint.and_then(|footprint| footprint.solid.as_ref()) else {
                continue;
            };
            let folder = document.footprint_folder(name).unwrap_or(Path::new(""));
            let path = folder.join(solid);
            let known = path.canonicalize().unwrap_or_else(|_| path.clone());
            let file = files.entry(known).or_insert_with(|| Named {
                path,
                solid: solid.clone(),
                footprints: Vec::new(),
            });
            if !file.footprints.iter().any(|known| known == name) {
                file.footprints.push(name.to_string());
            }
        }
        let files: Vec<_> = files.into_values().collect();
        let paths: Vec<&Path> = files.iter().map(|file| &*file.path).collect();
        let read = read_all(&paths, LIMITS);

        let mut models = Models::default();
        for (
            Named {
                solid, footprints, ..
            },
            read,
        ) in files.into_iter().zip(read)
        {
            match read {
                Ok(model) => {
                    if model.left_out > 0 {
                        let count = model.left_out.to_string();
                        let problem = left_out.replace("{count}", &count);
                        models.problems.push(format!("{solid}: {problem}"));
                    }
                    let number = models.models.len();
                    models.models.push(model);
                    let numbers = footprints.into_iter().map(|name| (name, number));
                    models.numbers.extend(numbers);
                }
                Err(error) => models.problems.push(format!("{solid}: {error}")),
            }
        }
        models
    }

    pub fn of(&self, project: &Project, bulk: &Bulk) -> Option<usize> {
        number_of(&self.numbers, project, bulk)
    }
}

fn footprint_of<'p>(project: &'p Project, bulk: &Bulk) -> Option<&'p str> {
    project.board.parts.get(&bulk.part)?.footprint.as_deref()
}

/// The number of the model that a part has.
pub(super) fn number_of(
    numbers: &HashMap<String, usize>,
    project: &Project,
    bulk: &Bulk,
) -> Option<usize> {
    numbers.get(footprint_of(project, bulk)?).copied()
}

/// Reads the models in some files, or says why one cannot be shown.
fn read_all(paths: &[&Path], limits: Limits) -> Vec<Result<Model, String>> {
    // Which files are too much does not depend on which is read first.
    let mut left = limits.bytes;
    let sizes = paths.iter().enumerate().map(|(number, path)| {
        let size = size_of(path)?;
        if number >= limits.files || size > left {
            return Err(TOO_MUCH.to_string());
        }
        left -= size;
        Ok(size)
    });
    let files: Vec<_> = paths.iter().zip(sizes).collect();

    let triangles = Allowance::new(limits.triangles);
    let end = Instant::now() + limits.time;
    parallel::map(&files, AT_ONCE, |(path, size)| {
        let size = size.clone()?;
        if Instant::now() >= end || !triangles.spend(0) {
            return Err(TOO_MUCH.to_string());
        }
        let model = read_model(path, size)?;
        match triangles.spend(model.mesh.triangles.len()) {
            true => Ok(model),
            false => Err(TOO_MUCH.to_string()),
        }
    })
}

/// How many bytes a file with a model has.
fn size_of(path: &Path) -> Result<u64, String> {
    // One that cannot be read anyway need not be there.
    if let Err(error @ ModelError::Unknown(_)) = Model::read(&name_of(path), b"") {
        return Err(error.to_string());
    }
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("this is not a file".to_string());
    }
    match about.len() {
        size if size > LARGEST => Err(format!("it is larger than {} MB", LARGEST >> 20)),
        size => Ok(size),
    }
}

/// Reads a file that had this many bytes when they were counted.
fn read_model(path: &Path, size: u64) -> Result<Model, String> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|error| error.to_string())?;
    let read = file.take(size + 1).read_to_end(&mut bytes);
    read.map_err(|error| error.to_string())?;
    if bytes.len() as u64 > size {
        return Err("it is being written".to_string());
    }
    Model::read(&name_of(path), &bytes).map_err(|error| error.to_string())
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: &str = "solid a
facet normal 0 0 1 outer loop vertex 0 0 1 vertex 2 0 1 vertex 0 2 1 endloop endfacet
endsolid a
";

    /// Reads four files with a triangle each, and returns which can be shown.
    fn shown(name: &str, limits: Limits) -> Vec<bool> {
        let folder = format!("nova-models-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let paths = [0, 1, 2, 3].map(|number| folder.join(format!("{number}.stl")));
        for path in &paths {
            std::fs::write(path, TRIANGLE).unwrap();
        }
        let read = read_all(&paths.each_ref().map(|path| &**path), limits);
        std::fs::remove_dir_all(&folder).unwrap();
        for error in read.iter().filter_map(|read| read.as_ref().err()) {
            assert_eq!(error, TOO_MUCH);
        }
        read.iter().map(Result::is_ok).collect()
    }

    #[test]
    fn models_are_shown_until_there_is_too_much() {
        assert_eq!(shown("all", LIMITS), [true; 4]);
        let files = Limits { files: 3, ..LIMITS };
        assert_eq!(shown("files", files), [true, true, true, false]);
        let bytes = Limits {
            bytes: 2 * TRIANGLE.len() as u64 + 1,
            ..LIMITS
        };
        assert_eq!(shown("bytes", bytes), [true, true, false, false]);
        let time = Limits {
            time: Duration::ZERO,
            ..LIMITS
        };
        assert_eq!(shown("time", time), [false; 4]);
        // Here it does matter which one is ready first.
        let triangles = Limits {
            triangles: 2,
            ..LIMITS
        };
        let shown = shown("triangles", triangles);
        assert_eq!(shown.iter().filter(|is_shown| **is_shown).count(), 2);
    }

    #[test]
    fn no_more_is_read_of_a_file_than_it_had() {
        let path = std::env::temp_dir().join(format!("nova-grown-{}.stl", std::process::id()));
        std::fs::write(&path, TRIANGLE).unwrap();
        let size = size_of(&path).unwrap();
        assert!(read_model(&path, size).is_ok());
        assert!(read_model(&path, size - 1).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
