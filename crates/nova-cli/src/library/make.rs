//! `nova lib new`: starting a library.

use std::path::Path;

use clap::ValueEnum;
use nova_core::{Entry, Footprint, Module, ModuleLibrary, SymbolInfo, SymbolLibrary};
use nova_layout::packages::find;
use nova_parser::parser::fp_parser::serialize_fp;
use nova_parser::parser::mod_parser::serialize_mod;
use nova_parser::parser::sym_parser::serialize_sym;
use nova_parser::utils::fs::write_new;
use nova_parser::utils::path::is_valid_file_name;
use serde_json::json;

use crate::Outcome;

/// The kinds of libraries that can be started.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum Kind {
    Symbol,
    Footprint,
    Module,
}

/// Creates a library called `name` in the current folder, with one part to
/// start from. A footprint that comes with the program has all its lands.
pub(crate) fn run(kind: Kind, name: &str) -> Result<Outcome, String> {
    if !is_valid_file_name(name) {
        return Err(format!("{name:?} cannot be used as a library name"));
    }
    let symbols = |footprint: Option<&str>| SymbolLibrary {
        name: name.to_string(),
        entries: vec![Entry::Symbol(SymbolInfo {
            name: name.to_string(),
            prefix: Some("U".to_string()),
            footprint: footprint.map(str::to_string),
            ..SymbolInfo::default()
        })],
    };
    let footprint = find(name).cloned().unwrap_or_else(|| Footprint {
        name: name.to_string(),
        ..Footprint::default()
    });
    let (extension, text) = match kind {
        Kind::Symbol => ("nva_sym", serialize_sym(&symbols(None)).map_err(text)?),
        Kind::Footprint => ("nva_fp", serialize_fp(&footprint).map_err(text)?),
        Kind::Module => {
            let module = Module {
                name: name.to_string(),
                symbols: symbols(Some(name)),
                footprint,
            };
            let library = ModuleLibrary {
                modules: vec![module],
            };
            ("nva_mod", serialize_mod(&library).map_err(text)?)
        }
    };
    let file = format!("{name}.{extension}");
    write_new(Path::new(&file), &text).map_err(|error| format!("{file}: {error}"))?;
    Ok(Outcome {
        lines: Vec::new(),
        summary: format!("created {file}"),
        json: json!({ "file": file }),
        found: false,
    })
}

fn text(error: impl ToString) -> String {
    error.to_string()
}
