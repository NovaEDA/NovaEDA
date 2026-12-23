//! `nova lib`: the parts that can be used.

pub(crate) mod check;
pub(crate) mod datasheet;
pub(crate) mod import;
pub(crate) mod make;
pub(crate) mod pack;
pub(crate) mod view;

use std::path::{Path, PathBuf};

use nova_core::{Footprint, SymbolInfo, SymbolLibrary};
use nova_parser::parser::project::{Library, LibraryFile, load_libraries};

/// A part, under the name a schematic gives it.
struct Part {
    /// Such as `basic/Resistor/0603`.
    name: String,
    /// With what it takes over from its groups.
    info: SymbolInfo,
    file: PathBuf,
}

/// Everything in some libraries, in the order of the files.
#[derive(Default)]
struct Catalog {
    parts: Vec<Part>,
    /// Each with its file. Those of modules are among them.
    footprints: Vec<(PathBuf, Footprint)>,
}

impl Catalog {
    fn load(path: &Path) -> Result<Self, String> {
        let mut catalog = Catalog::default();
        let files = load_libraries(path).map_err(|error| error.to_string())?;
        for LibraryFile {
            path: file,
            library,
        } in files
        {
            match library {
                Library::Symbols(library) => catalog.add(&library.name, &library, &file),
                Library::Footprint(footprint) => catalog.footprints.push((file, footprint)),
                Library::Modules(modules) => {
                    for module in modules {
                        catalog.add(&module.name, &module.symbols, &file);
                        catalog.footprints.push((file.clone(), module.footprint));
                    }
                }
            }
        }
        Ok(catalog)
    }

    fn add(&mut self, library: &str, symbols: &SymbolLibrary, file: &Path) {
        let parts = symbols.resolve_all().into_iter().map(|(path, info)| Part {
            name: format!("{library}/{path}"),
            info,
            file: file.to_path_buf(),
        });
        self.parts.extend(parts);
    }
}
