//! Loading the standard library from where it is published.
//!
//! A release has two files: `library.json`, which says what the other one is,
//! and that one, in which the library is packed. It is loaded into a new
//! folder of its own and only used once all of it is there and as it should
//! be, so that a load that fails or is stopped changes nothing.

mod fetch;
mod unpack;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nova_parser::parser::shelf::{
    FOLDER_VARIABLE, data_folder, loaded_folder, loads_folder, standard_folder, use_loaded,
};
use nova_parser::utils::fs::{Lock, try_lock};

/// Where the releases of the standard library are.
pub const SOURCE: &str = "https://github.com/NovaEDA/Nova-Library/releases";

/// What the names of all folders and files begin with that are made here. No
/// others are ever removed.
const PREFIX: &str = "parts-";

/// Where the standard library is loaded from, and into which folder.
#[derive(Debug, Clone)]
pub struct Depot {
    /// The one of
    /// [`data_folder`](nova_parser::parser::shelf::data_folder).
    pub data: PathBuf,
    pub source: String,
}

/// What is done for a library that is being loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Asking which one is the newest.
    Asking,
    Loading,
    Unpacking,
}

/// How far a load is, which the window can look at while it goes on.
#[derive(Debug, Default)]
struct Progress {
    phase: AtomicU8,
    done: AtomicU64,
    all: AtomicU64,
    is_stopped: AtomicBool,
}

/// Why a load did not end well.
#[derive(Debug, PartialEq, Eq)]
pub enum Halt {
    /// The user stopped it.
    Stopped,
    /// With what to tell the user.
    Failed(String),
}

impl From<String> for Halt {
    fn from(message: String) -> Self {
        Halt::Failed(message)
    }
}

/// A library that is being loaded. It is stopped when this is dropped.
#[derive(Debug)]
pub struct Load {
    progress: Arc<Progress>,
    worker: Option<JoinHandle<Result<PathBuf, Halt>>>,
}

impl Progress {
    fn begin(&self, phase: Phase, all: u64) {
        self.done.store(0, Ordering::Relaxed);
        self.all.store(all, Ordering::Relaxed);
        self.phase.store(phase as u8, Ordering::Relaxed);
    }

    /// Counts what was done, unless the user stopped it.
    fn add(&self, amount: u64) -> Result<(), Halt> {
        self.done.fetch_add(amount, Ordering::Relaxed);
        match self.is_stopped.load(Ordering::Relaxed) {
            true => Err(Halt::Stopped),
            false => Ok(()),
        }
    }
}

impl Load {
    /// What is done now, and how much of that is done, from 0 to 1.
    pub fn seen(&self) -> (Phase, f32) {
        let phases = [Phase::Asking, Phase::Loading, Phase::Unpacking];
        let phase = phases[usize::from(self.progress.phase.load(Ordering::Relaxed)).min(2)];
        let done = self.progress.done.load(Ordering::Relaxed) as f64;
        let all = self.progress.all.load(Ordering::Relaxed).max(1) as f64;
        (phase, (done / all).min(1.0) as f32)
    }

    pub fn is_done(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn stop(&self) {
        self.progress.is_stopped.store(true, Ordering::Relaxed);
    }

    /// The folder of the newest library, which is used from now on, or why it
    /// could not be loaded. It is waited until the load has ended.
    ///
    /// # Errors
    ///
    /// Returns that it was stopped, or what to tell the user.
    pub fn end(mut self) -> Result<PathBuf, Halt> {
        let end = self.worker.take().and_then(|worker| worker.join().ok());
        end.unwrap_or_else(|| Err(Halt::Failed("loading the library broke down".into())))
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Depot {
    /// The one that the program uses. There is none if another library than
    /// one that was loaded is the standard library.
    pub fn usual() -> Option<Self> {
        let depot = Depot {
            data: data_folder()?,
            source: SOURCE.to_string(),
        };
        let is_named = std::env::var_os(FOLDER_VARIABLE).is_some();
        let is_other = is_named || standard_folder() != loaded_folder(&depot.data);
        (!is_other).then_some(depot)
    }

    /// Begins to load the newest library, unless it is there already.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user if the system does not let it begin.
    pub fn load(&self) -> Result<Load, String> {
        let (depot, progress) = (self.clone(), Arc::new(Progress::default()));
        let seen = Arc::clone(&progress);
        let worker = thread::Builder::new().name("library".into());
        let worker = worker.spawn(move || depot.run(&seen));
        Ok(Load {
            progress,
            worker: Some(worker.map_err(|error| error.to_string())?),
        })
    }

    /// The version of the library that is used, if one was loaded.
    pub fn version(&self) -> Option<String> {
        let name = self.current()?;
        Some(name.strip_prefix(PREFIX)?.to_string())
    }

    /// The folder of the library that is used, in the one for all of them.
    fn current(&self) -> Option<String> {
        let folder = loaded_folder(&self.data)?;
        let name = folder.parent()?.file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// Removes the libraries that are not used any more, and what is left of
    /// loads that did not end. Nothing is done while one is loaded.
    pub fn tidy(&self) {
        let loads = loads_folder(&self.data);
        if let Ok(Some(_lock)) = try_lock(&loads.join("lock")) {
            self.clear(&loads);
        }
    }

    fn clear(&self, loads: &Path) {
        let current = self.current();
        for entry in fs::read_dir(loads).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(PREFIX) || Some(&name) == current.as_ref() {
                continue;
            }
            // What cannot be removed now is tried again the next time.
            let _ = match entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                true => fs::remove_dir_all(entry.path()),
                false => fs::remove_file(entry.path()),
            };
        }
    }

    fn run(&self, progress: &Progress) -> Result<PathBuf, Halt> {
        progress.begin(Phase::Asking, 0);
        let loads = loads_folder(&self.data);
        fs::create_dir_all(&loads).map_err(|error| shown(&loads, error))?;
        let _lock = self.wait_for_others(&loads, progress)?;

        let source = fetch::Source::new(&self.source);
        let release = source.newest()?;
        progress.add(0)?;
        let name = format!("{PREFIX}{}", release.version);
        if self.current().as_ref() == Some(&name)
            && let Some(folder) = loaded_folder(&self.data)
        {
            return Ok(folder);
        }
        self.clear(&loads);

        let (packed, new) = (loads.join(format!("{name}.packed")), loads.join(&name));
        let result = (source.fetch(&release, &packed, progress))
            .and_then(|()| unpack::unpack(&packed, &release, &new, progress))
            .and_then(|()| match new.join("std").is_dir() {
                true => Ok(use_loaded(&self.data, &name).map_err(|error| shown(&loads, error))?),
                false => Err(Halt::Failed("there are no parts in the library".into())),
            });
        let _ = fs::remove_file(&packed);
        if let Err(halt) = result {
            let _ = fs::remove_dir_all(&new);
            return Err(halt);
        }
        Ok(new.join("std"))
    }

    /// Lets only one program at a time change what is there. Another one may
    /// load the same library, which is then used here too.
    fn wait_for_others(&self, loads: &Path, progress: &Progress) -> Result<Lock, Halt> {
        let path = loads.join("lock");
        loop {
            let lock = try_lock(&path).map_err(|error| shown(&path, error))?;
            if let Some(lock) = lock {
                return Ok(lock);
            }
            progress.add(0)?;
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// What to tell the user about a file that could not be used.
fn shown(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}
