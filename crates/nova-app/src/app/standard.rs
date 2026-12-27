//! The standard library, from which every project can take parts.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use nova_layout::packages;
use nova_parser::parser::shelf::Shelf;

use super::NovaApp;
use crate::chooser::{Choice, footprint_choices, symbol_choices};

/// The standard library, which is read while the window is already there.
#[derive(Debug, Default)]
pub(crate) enum Standard {
    #[default]
    None,
    Reading(JoinHandle<Shelf>),
    Here(Shelf),
}

impl Standard {
    /// What is in it, if it was read.
    pub(crate) fn shelf(&self) -> Option<&Shelf> {
        match self {
            Standard::Here(shelf) => Some(shelf),
            _ => None,
        }
    }
}

impl NovaApp {
    /// Lets projects take parts from the library files in a folder and in all
    /// folders inside it, for which see
    /// [`standard_folder`](nova_parser::parser::shelf::standard_folder).
    pub fn use_library(&mut self, folder: PathBuf) {
        self.standard = Standard::Reading(std::thread::spawn(move || Shelf::open(folder)));
        self.catalog = None;
    }

    /// Waits until the standard library is read, and says what could not be.
    fn wait_for_library(&mut self) {
        if !matches!(self.standard, Standard::Reading(_)) {
            return;
        }
        let Standard::Reading(reading) = std::mem::take(&mut self.standard) else {
            return;
        };
        let Ok(shelf) = reading.join() else {
            return;
        };
        if let [first, ..] = shelf.problems() {
            let text = &self.texts.symbols.left_out;
            let text = text.replace("{count}", &shelf.problems().len().to_string());
            self.here.message = text.replace("{problem}", &first.to_string());
        }
        self.standard = Standard::Here(shelf);
    }

    /// Every symbol that can be placed: those of the project and those it can
    /// take.
    pub(crate) fn symbol_catalog(&mut self) -> Arc<[Choice]> {
        self.wait_for_library();
        if let Some(catalog) = &self.catalog {
            return Arc::clone(catalog);
        }
        let Some(document) = &self.document else {
            return Arc::default();
        };
        let libraries = &document.editor.project().libraries;
        let heading = &self.texts.symbols.standard;
        let catalog = symbol_choices(libraries, self.standard.shelf(), heading);
        Arc::clone(self.catalog.insert(catalog))
    }

    /// Every footprint that can be used: those of the project and those it can
    /// take.
    pub(crate) fn footprint_catalog(&mut self) -> Arc<[Choice]> {
        self.wait_for_library();
        let Some(document) = &self.document else {
            return Arc::default();
        };
        let libraries = &document.editor.project().libraries;
        footprint_choices(libraries, self.standard.shelf(), &self.texts)
    }

    /// Adds a symbol of the standard library to the project, unless it is
    /// there. Returns whether it is.
    pub(crate) fn bring_symbol(&mut self, lib: &str) -> bool {
        let known = |app: &Self| {
            let project = app.editor().map(|editor| editor.project());
            project.is_some_and(|project| project.libraries.symbol(lib).is_some())
        };
        self.wait_for_library();
        known(self) || (self.take(lib) && known(self))
    }

    /// Adds a footprint of the standard library, or one that comes with the
    /// program, to the project, unless there is one of its name. Returns
    /// whether it is there.
    pub(crate) fn bring_footprint(&mut self, name: &str) -> bool {
        if self.footprint(name).is_some() {
            return true;
        }
        self.wait_for_library();
        let shelf = self.standard.shelf();
        if shelf.is_some_and(|shelf| shelf.footprint(name).is_some()) {
            return self.take(name);
        }
        let (Some(footprint), Some(document)) = (packages::find(name), &mut self.document) else {
            return false;
        };
        if let Err(error) = document.save_footprint(footprint.clone(), None) {
            self.report(error);
            return false;
        }
        true
    }

    fn take(&mut self, name: &str) -> bool {
        let (Some(shelf), Some(document)) = (self.standard.shelf(), &mut self.document) else {
            return false;
        };
        let taken = document.take(name, shelf);
        self.catalog = None;
        if let Err(error) = taken {
            self.report(error);
            return false;
        }
        true
    }

    /// Whether what is to be drawn is yet to be taken, but could not be changed
    /// then, as it is in a module. That is reported.
    pub(crate) fn is_fixed(&mut self, name: &str) -> bool {
        self.wait_for_library();
        let Some(document) = &self.document else {
            return false;
        };
        let libraries = &document.editor.project().libraries;
        let is_known = libraries.symbol(name).is_some() || libraries.footprint(name).is_some();
        let shelf = self.standard.shelf();
        if is_known || !shelf.is_some_and(|shelf| shelf.is_in_module(name)) {
            return false;
        }
        let library = name.split('/').next().unwrap_or(name);
        self.report(format!("{library}: a module cannot be changed"));
        true
    }
}
