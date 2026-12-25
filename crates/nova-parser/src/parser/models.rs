//! Finding the files with models for simulations, as the makers of parts
//! publish them.
//!
//! They lie in the library folders of a project, such as beside the symbols
//! that need them. What is in them is not looked at here.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use crate::parser::check_parse::{Problem, walk};
use crate::parser::project::{OpenError, all_library_folders};

/// The endings that these files have, in small letters.
const ENDINGS: [&str; 11] = [
    "lib", "mod", "mdl", "model", "sub", "subckt", "cir", "ckt", "spice", "sp", "spi",
];

/// How many bytes a file has at most. The largest that makers publish have a
/// few million.
const MOST_BYTES: u64 = 50_000_000;

/// A file with models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    /// Its path below the folder of the project, with `/` between the parts.
    pub name: String,
    /// What is in it.
    pub text: String,
}

/// Reads the files with models in the library folders of a project, which is
/// named as for [`open_project`](crate::parser::project::open_project). They
/// are in the order of their names.
///
/// # Errors
///
/// Returns [`OpenError`] if the project file, a folder or a file cannot be
/// read.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::models::model_files;
///
/// for file in model_files("example/files")? {
///     println!("{}: {} bytes", file.name, file.text.len());
/// }
/// # Ok::<(), nova_parser::parser::project::OpenError>(())
/// ```
pub fn model_files(project: impl AsRef<Path>) -> Result<Vec<ModelFile>, OpenError> {
    let (root, folders) = all_library_folders(project.as_ref())?;
    let mut problems = Vec::new();
    // A set, so that folders inside one another do not give a file twice.
    let mut paths = BTreeSet::new();
    for folder in folders {
        if !matches!(folder.try_exists(), Ok(false)) {
            walk(&folder, &mut problems, &mut |file| {
                let ending = file.extension().unwrap_or_default().to_string_lossy();
                if ENDINGS.contains(&&*ending.to_ascii_lowercase()) {
                    paths.insert(file);
                }
            });
        }
    }
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        match read(&path) {
            Ok(text) => {
                let below = path.strip_prefix(&root).unwrap_or(&path);
                let parts = below.iter().map(|part| part.to_string_lossy());
                files.push(ModelFile {
                    name: parts.collect::<Vec<_>>().join("/"),
                    text,
                });
            }
            Err(message) => problems.push(Problem::new(&path, message)),
        }
    }
    match problems.is_empty() {
        true => Ok(files),
        false => Err(OpenError { problems }),
    }
}

/// Reads a file, which can be older than Unicode.
fn read(path: &Path) -> Result<String, String> {
    let cannot_read = |error: std::io::Error| format!("cannot read: {error}");
    let about = std::fs::metadata(path).map_err(cannot_read)?;
    if !about.is_file() {
        return Err("this is not a file".to_string());
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(cannot_read)?;
    (file.take(MOST_BYTES + 1).read_to_end(&mut bytes)).map_err(cannot_read)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(format!("larger than {} MB", MOST_BYTES / 1_000_000));
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        // Each byte is a letter, as in the usual files of Windows.
        Err(error) => error
            .as_bytes()
            .iter()
            .map(|byte| char::from(*byte))
            .collect(),
    })
}
