//! Reading and saving `.nva_mod` module files.
//!
//! A module is one part: a symbol library and the footprint its symbols use. A
//! file holds any number of them as JSON, with the `.nva_sym` and `.nva_fp`
//! text of each split into lines:
//!
//! ```text
//! {
//!   "format_version": "1.0.0",
//!   "modules": [
//!     {
//!       "name": "R_0603",
//!       "sym": ["(symbols \"basic\"", "  (format 1)", …],
//!       "fp": ["(footprint \"R_0603\"", "  (format 1)", …]
//!     }
//!   ]
//! }
//! ```
//!
//! Within a module, the name, the footprint's name and the `:footprint` of
//! every symbol are the same. A schematic names a symbol as
//! `module/group/symbol`, which [`ModuleLibrary::resolve`] looks up.
//!
//! [`parse_mod`] reads a file and [`save_mod`] writes one.

use std::collections::HashSet;
use std::io;
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::parser::fp_parser::{Footprint, fp_text, parse_fp_str};
use crate::parser::sexpr::ParseError;
use crate::parser::sym_parser::{SymbolInfo, SymbolLibrary, parse_sym_str, sym_text};
use crate::utils::fs::write_replacing;
use crate::utils::parallel;

/// The format version written by this program.
const CURRENT_FORMAT: Version = Version::new(1, 0, 0);

/// Modules are read on several threads, one for each this many bytes of text.
/// Less is read sooner than a thread is started.
const BYTES_PER_THREAD: usize = 32 * 1024;

/// Likewise for writing, where the size of the text is not yet known.
const MODULES_PER_THREAD: usize = 8;

/// The contents of one `.nva_mod` file. Module names are unique within it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModuleLibrary {
    /// The modules, in file order.
    pub modules: Vec<Module>,
}

/// One part.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// Name of the part and of its footprint. It is not empty and has no `/`.
    pub name: String,
    /// The symbols, from `sym`.
    pub symbols: SymbolLibrary,
    /// The footprint, from `fp`.
    pub footprint: Footprint,
}

/// Errors of reading and saving a `.nva_mod` file.
#[derive(Debug, thiserror::Error)]
pub enum ModError {
    /// Reading or writing the file failed.
    #[error("File I/O error: {0}")]
    Io(#[from] io::Error),

    /// The text is not JSON of the expected shape.
    #[error("{0}")]
    Parse(#[from] ParseError),

    /// `format_version` names a version this program does not know.
    #[error("Unsupported module format version: {0}")]
    UnsupportedVersion(String),

    /// Modules break the rules. Everything that is wrong is listed.
    #[error("{}", .0.join("\n"))]
    Modules(Vec<String>),

    /// The data to save would not make a readable file.
    #[error("Cannot save: {0}")]
    Invalid(String),
}

impl ModuleLibrary {
    /// Looks up a symbol by the name a schematic gives in `:lib`, such as
    /// `R_0603/Resistor/0603`: the module, then the path inside its symbols.
    ///
    /// Returns the module, which holds the footprint, and the symbol with what
    /// it takes over from its groups.
    pub fn resolve(&self, lib: &str) -> Option<(&Module, SymbolInfo)> {
        let (name, path) = lib.split_once('/')?;
        let module = self.modules.iter().find(|module| module.name == name)?;
        Some((module, module.symbols.resolve(path)?))
    }
}

/// The JSON of a file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileText {
    format_version: Version,
    modules: Vec<ModuleText>,
}

/// The JSON of a module.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleText {
    name: String,
    sym: Vec<String>,
    fp: Vec<String>,
}

/// Reads a module file.
///
/// # Errors
///
/// Returns [`ModError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_mod_str`].
pub fn parse_mod(path: impl AsRef<Path>) -> Result<ModuleLibrary, ModError> {
    parse_mod_str(&std::fs::read_to_string(path)?)
}

/// Reads modules from text.
///
/// # Errors
///
/// - [`ModError::UnsupportedVersion`] if the major number of `format_version`
///   is not 1.
/// - [`ModError::Parse`], with line and column, if the text is not JSON of the
///   expected shape.
/// - [`ModError::Modules`] for wrong `sym` or `fp` text, names that do not
///   match, a name used twice, and a name that is empty or has a `/`. A line
///   number inside it counts the strings of `sym` or `fp`.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::mod_parser::parse_mod_str;
///
/// let library = parse_mod_str(r#"{"format_version": "1.0.0", "modules": []}"#)?;
/// assert!(library.modules.is_empty());
/// # Ok::<(), nova_parser::parser::mod_parser::ModError>(())
/// ```
pub fn parse_mod_str(text: &str) -> Result<ModuleLibrary, ModError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let file: FileText = match serde_json::from_str(text) {
        Ok(file) => file,
        Err(error) => {
            // A newer format may not have this shape at all, and then its
            // version says more than the mismatch.
            let version = serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .and_then(|json| Version::parse(json.get("format_version")?.as_str()?).ok());
            if let Some(version) = version {
                check_version(&version)?;
            }
            return Err(json_error(&error).into());
        }
    };
    check_version(&file.format_version)?;

    let mut library = ModuleLibrary::default();
    let mut problems = Vec::new();
    let mut names = HashSet::new();
    // Modules do not depend on each other, so large files are read on several
    // threads. The results are in file order.
    let threads = text.len() / BYTES_PER_THREAD;
    let read = parallel::map(&file.modules, threads, read_module);
    for (module, (found, wrong)) in file.modules.iter().zip(read) {
        if !names.insert(module.name.as_str()) {
            let name = &module.name;
            problems.push(format!("module \"{name}\": the name is used twice"));
        }
        problems.extend(wrong);
        library.modules.extend(found);
    }
    if problems.is_empty() {
        Ok(library)
    } else {
        Err(ModError::Modules(problems))
    }
}

/// Writes modules as `.nva_mod` text.
///
/// # Errors
///
/// Returns [`ModError::Invalid`] if the text could not be read back as the same
/// modules, for example if a footprint is not named like its module.
pub fn serialize_mod(library: &ModuleLibrary) -> Result<String, ModError> {
    let lines = |text: String| -> Vec<String> { text.lines().map(str::to_string).collect() };
    // The texts are not checked one by one: the whole file is, below.
    let threads = library.modules.len() / MODULES_PER_THREAD;
    let modules = parallel::map(&library.modules, threads, |module| ModuleText {
        name: module.name.clone(),
        sym: lines(sym_text(&module.symbols)),
        fp: lines(fp_text(&module.footprint)),
    });
    let file = FileText {
        format_version: CURRENT_FORMAT,
        modules,
    };
    let mut text = serde_json::to_string_pretty(&file)
        .map_err(|error| ModError::Invalid(error.to_string()))?;
    text.push('\n');

    // Every save is read back, as for the other file types.
    match parse_mod_str(&text) {
        Ok(read) if read == *library => Ok(text),
        Ok(_) => Err(ModError::Invalid(
            "the file would not read back the same".to_string(),
        )),
        Err(error) => Err(ModError::Invalid(error.to_string())),
    }
}

/// Saves modules, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_mod`], and [`ModError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_mod(path: impl AsRef<Path>, library: &ModuleLibrary) -> Result<(), ModError> {
    let text = serialize_mod(library)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}

fn check_version(version: &Version) -> Result<(), ModError> {
    if version.major != CURRENT_FORMAT.major {
        return Err(ModError::UnsupportedVersion(version.to_string()));
    }
    Ok(())
}

fn json_error(error: &serde_json::Error) -> ParseError {
    let text = error.to_string();
    // The place is kept apart from the message.
    let message = text
        .rsplit_once(" at line ")
        .map_or(text.as_str(), |(message, _)| message);
    ParseError {
        line: error.line(),
        column: error.column(),
        message: message.to_string(),
    }
}

/// Reads one module. Returns it, if both of its texts can be read, and what is
/// wrong with it.
fn read_module(module: &ModuleText) -> (Option<Module>, Vec<String>) {
    let name = module.name.as_str();
    let mut problems = Vec::new();
    let mut report = |message: String| problems.push(format!("module \"{name}\": {message}"));
    if name.is_empty() || name.contains('/') {
        report("the name must not be empty or contain `/`".to_string());
    }

    // A line of an error is the number of the string in the list.
    let footprint = parse_fp_str(&module.fp.join("\n"))
        .map_err(|error| report(format!("`fp`: {error}")))
        .ok();
    if let Some(found) = footprint.as_ref().map(|footprint| &footprint.name)
        && found != name
    {
        report(format!("the footprint in `fp` is named \"{found}\""));
    }

    let symbols = parse_sym_str(&module.sym.join("\n"))
        .map_err(|error| report(format!("`sym`: {error}")))
        .ok();
    if let Some(library) = &symbols {
        let mut count = 0;
        library.for_each_footprint(&mut |path, found| {
            count += 1;
            if found != Some(name) {
                let symbol = path.join("/");
                report(format!(
                    "symbol {symbol} in `sym` does not name the footprint \"{name}\""
                ));
            }
        });
        if count == 0 {
            report("`sym` has no symbol".to_string());
        }
    }

    let read = symbols.zip(footprint).map(|(symbols, footprint)| Module {
        name: name.to_string(),
        symbols,
        footprint,
    });
    (read, problems)
}
