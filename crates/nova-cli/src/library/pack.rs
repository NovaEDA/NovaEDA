//! `nova lib pack` and `unpack`: making modules and taking them apart.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use nova_core::{Entry, Footprint, Module, ModuleLibrary};
use nova_parser::parser::check_parse::FileKind;
use nova_parser::parser::fp_parser::{parse_fp, serialize_fp};
use nova_parser::parser::mod_parser::{parse_mod, serialize_mod};
use nova_parser::parser::solid::solid_beside;
use nova_parser::parser::sym_parser::{parse_sym, serialize_sym};
use nova_parser::utils::fs::{write_new, write_replacing};
use nova_parser::utils::path::{is_url, is_valid_file_name, relative_path};
use serde_json::json;

use crate::{Outcome, count};

/// Puts a symbol library and a footprint into the module file `output`, as a
/// module named after the footprint. The file may hold other modules.
pub(crate) fn pack(symbols: &Path, footprint: &Path, output: &Path) -> Result<Outcome, String> {
    let shown = output.display();
    if FileKind::from_path(output) != Some(FileKind::Module) {
        return Err(format!("{shown}: the output must be a .nva_mod file"));
    }
    let mut library = parse_sym(symbols).map_err(|error| at(symbols, error))?;
    let mut land = parse_fp(footprint).map_err(|error| at(footprint, error))?;
    let to = folder_of(output);
    rebase_links(&mut library.entries, folder_of(symbols), to)?;
    rebase_solid(&mut land, footprint, true, to)?;

    let exists = output.try_exists().map_err(|error| at(output, error))?;
    let mut modules = match exists {
        true => parse_mod(output).map_err(|error| at(output, error))?,
        false => ModuleLibrary::default(),
    };
    let name = land.name.clone();
    if modules.modules.iter().any(|module| module.name == name) {
        return Err(format!("{shown}: already has a module named {name:?}"));
    }
    modules.modules.push(Module {
        name: name.clone(),
        symbols: library,
        footprint: land,
    });
    let text = serialize_mod(&modules).map_err(|error| error.to_string())?;
    let written = match exists {
        true => write_replacing(output, &text),
        false => write_new(output, &text),
    };
    written.map_err(|error| at(output, error))?;

    Ok(Outcome {
        lines: Vec::new(),
        summary: format!("packed {name} into {shown}"),
        json: json!({ "module": name, "file": shown.to_string() }),
        found: false,
    })
}

/// Writes each module of a file as a symbol library and a footprint in the
/// folder `output`, both named after the module. Nothing is written if one of
/// the files is there already.
pub(crate) fn unpack(file: &Path, output: &Path) -> Result<Outcome, String> {
    let modules = parse_mod(file).map_err(|error| at(file, error))?.modules;
    let from = folder_of(file);
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut names = HashSet::new();
    for module in &modules {
        // The name comes from the file, so it must not lead out of the folder.
        let name = &module.name;
        // On Windows `C:x` is a file on another drive, and `a:x` part of `a`.
        if !is_valid_file_name(name) || name.contains(':') {
            return Err(format!("module {name:?} cannot be used as a file name"));
        }
        // Some file systems do not tell the cases apart.
        if !names.insert(name.to_lowercase()) {
            return Err(format!(
                "two modules would be written to the same files: {name}"
            ));
        }

        let mut symbols = module.symbols.clone();
        // A schematic then finds the symbols under the same names as before.
        symbols.name.clone_from(name);
        rebase_links(&mut symbols.entries, from, output)?;
        let mut footprint = module.footprint.clone();
        rebase_solid(&mut footprint, file, modules.len() == 1, output)?;
        let symbols = serialize_sym(&symbols).map_err(|error| error.to_string())?;
        let footprint = serialize_fp(&footprint).map_err(|error| error.to_string())?;
        files.push((output.join(format!("{name}.nva_sym")), symbols));
        files.push((output.join(format!("{name}.nva_fp")), footprint));
    }

    if let Some((taken, _)) = files
        .iter()
        .find(|(path, _)| path.symlink_metadata().is_ok())
    {
        let taken = taken.display();
        return Err(format!("{taken} already exists; nothing was written"));
    }
    std::fs::create_dir_all(output).map_err(|error| at(output, error))?;
    for (path, text) in &files {
        write_new(path, text).map_err(|error| at(path, error))?;
    }

    let written: Vec<_> = (files.iter())
        .map(|(path, _)| path.display().to_string())
        .collect();
    let unpacked = count(modules.len(), "module");
    Ok(Outcome {
        lines: written.clone(),
        summary: format!("unpacked {unpacked} into {}", output.display()),
        json: json!({ "files": written }),
        found: false,
    })
}

fn at(path: &Path, error: impl ToString) -> String {
    format!("{}: {}", path.display(), error.to_string())
}

/// The folder a file is in.
fn folder_of(file: &Path) -> &Path {
    match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

/// Rewrites a path that is relative to the folder `from`, so that it leads to
/// the same file from the folder `to`.
fn rebase(path: &str, from: &Path, to: &Path) -> Result<String, String> {
    let absolute = |path: &Path| std::path::absolute(path).map_err(|error| at(path, error));
    let target = absolute(&from.join(path))?;
    relative_path(&target, &absolute(to)?)
        .ok_or_else(|| format!("{path}: there is no relative path from {}", to.display()))
}

/// Rebases the path of the 3D model of a footprint in the file `file`, which can
/// also be one that lies beside the file.
fn rebase_solid(
    footprint: &mut Footprint,
    file: &Path,
    is_only: bool,
    to: &Path,
) -> Result<(), String> {
    let solid = footprint.solid.take();
    let solid = solid.or_else(|| solid_beside(file, &footprint.name, is_only));
    footprint.solid = solid
        .map(|solid| rebase(&solid, folder_of(file), to))
        .transpose()?;
    Ok(())
}

/// Rebases the file links of every symbol and group.
fn rebase_links(entries: &mut [Entry], from: &Path, to: &Path) -> Result<(), String> {
    for entry in entries {
        let info = match entry {
            Entry::Group(group) => {
                rebase_links(&mut group.entries, from, to)?;
                &mut group.info
            }
            Entry::Symbol(info) => info,
        };
        for link in &mut info.links {
            if !is_url(&link.target) {
                link.target = rebase(&link.target, from, to)?;
            }
        }
    }
    Ok(())
}
