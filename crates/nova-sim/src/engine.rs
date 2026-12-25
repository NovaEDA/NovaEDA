//! Running ngspice.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use nova_core::Id;

use crate::circuit::{Circuit, Trouble};
use crate::raw::Raw;
use crate::report;
use crate::waves::Waves;

/// The variable that says where ngspice is.
const VARIABLE: &str = "NOVA_NGSPICE";

/// What the program is called.
const PROGRAMS: &[&str] = match cfg!(windows) {
    // The first one writes to a console instead of a window.
    true => &["ngspice_con.exe", "ngspice.exe"],
    false => &["ngspice"],
};

/// Where it often is. A program that is started from the desktop does not know
/// the folders that a terminal does.
const FOLDERS: &[&str] = match cfg!(windows) {
    // Not `C:\Spice64`, as every user of the computer can make such a folder and
    // put another program there.
    true => &[
        r"C:\Program Files\Spice64\bin",
        r"C:\Program Files\ngspice\bin",
    ],
    false => &[
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/opt/local/bin",
        "/usr/bin",
    ],
};

/// What ngspice is told before it reads a circuit: to take models that were
/// made for LTspice and PSpice too, as those of most makers are. As this file
/// is there, it does not read the one that its user may have.
const SETTINGS: &str = "set ngbehavior=ltpsa\n";

/// How much of what ngspice writes for its user is read.
const MOST_SAID: u64 = 200_000;

/// An ngspice that is installed on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    program: PathBuf,
}

/// How far a simulation may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long it may take.
    pub time: Duration,
    /// How many bytes its results may have.
    pub bytes: u64,
}

impl Default for Limits {
    /// A minute, and half a gigabyte.
    fn default() -> Self {
        Limits {
            time: Duration::from_secs(60),
            bytes: 500_000_000,
        }
    }
}

/// What came out of a simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The results.
    pub waves: Waves,
    /// What may be wrong with them.
    pub notes: Vec<Trouble>,
}

/// Why there are no results.
#[derive(Debug)]
pub enum SimulationError {
    /// ngspice could not be started.
    Start(PathBuf, io::Error),
    /// A file for ngspice could not be written or read.
    Files(io::Error),
    /// It was stopped.
    Stopped,
    /// It took longer than it may.
    TooLong(Duration),
    /// The results have more bytes than they may.
    TooMuch(u64),
    /// ngspice could not work it out.
    Failed(Vec<Trouble>),
}

impl std::fmt::Display for SimulationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SimulationError::Start(program, error) => {
                write!(f, "cannot start {}: {error}", program.display())
            }
            SimulationError::Files(error) => write!(f, "cannot pass files to ngspice: {error}"),
            SimulationError::Stopped => f.write_str("the simulation was stopped"),
            SimulationError::TooLong(time) => write!(
                f,
                "the simulation took longer than {} s and was stopped",
                time.as_secs()
            ),
            SimulationError::TooMuch(bytes) => write!(
                f,
                "the results had more than {} MB, and the simulation was stopped",
                bytes / 1_000_000
            ),
            SimulationError::Failed(troubles) => {
                let messages = troubles.iter().map(|trouble| trouble.message.as_str());
                f.write_str(&messages.collect::<Vec<_>>().join("\n"))
            }
        }
    }
}

impl std::error::Error for SimulationError {}

impl Engine {
    /// The ngspice that the variable `NOVA_NGSPICE` names, or else the first
    /// one in the folders where programs are.
    pub fn find() -> Option<Engine> {
        if let Some(program) = std::env::var_os(VARIABLE).filter(|name| !name.is_empty()) {
            return Some(Engine::at(program));
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders = std::env::split_paths(&path).chain(FOLDERS.iter().map(PathBuf::from));
        // A relative one could lead into a design of someone else.
        let mut programs = folders
            .filter(|folder| folder.is_absolute())
            .flat_map(|folder| PROGRAMS.iter().map(move |name| folder.join(name)));
        let program = programs.find(|program| program.is_file())?;
        Some(Engine { program })
    }

    /// The one at a path.
    pub fn at(program: impl Into<PathBuf>) -> Engine {
        Engine {
            program: program.into(),
        }
    }

    /// Where it is.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Works a circuit out. It takes a while, so do this beside other things,
    /// and set `stop` to end it early.
    ///
    /// # Errors
    ///
    /// Returns [`SimulationError`] if there are no results.
    pub fn run(
        &self,
        circuit: &Circuit,
        limits: Limits,
        stop: &AtomicBool,
    ) -> Result<Outcome, SimulationError> {
        let folder = Folder::new().map_err(SimulationError::Files)?;
        fs::write(folder.0.join(".spiceinit"), SETTINGS)
            .and_then(|()| fs::write(folder.0.join("circuit.cir"), circuit.text()))
            .map_err(SimulationError::Files)?;
        let status = self.wait(&folder, limits, stop)?;

        let said = folder.said().map_err(SimulationError::Files)?;
        let troubles = report::troubles(circuit, &said);
        let failed = |mut troubles: Vec<Trouble>| {
            if troubles.is_empty() {
                let message = format!("ngspice failed without saying why ({status})");
                troubles.push(Trouble::new(message, []));
            }
            Err(SimulationError::Failed(troubles))
        };
        if !status.success() {
            return failed(troubles);
        }
        let raw = match fs::read(folder.0.join("out.raw")) {
            Ok(bytes) => Raw::read(&bytes).filter(|raw| raw.len() > 0),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(SimulationError::Files(error)),
        };
        let Some(raw) = raw else {
            return failed(troubles);
        };
        match Waves::new(circuit, &raw) {
            Ok(waves) => Ok(Outcome {
                waves,
                notes: troubles,
            }),
            Err(message) => {
                let missing = Trouble::new(message, []);
                failed(troubles.into_iter().chain([missing]).collect())
            }
        }
    }

    /// Starts ngspice in a folder and waits until it has ended.
    fn wait(
        &self,
        folder: &Folder,
        limits: Limits,
        stop: &AtomicBool,
    ) -> Result<ExitStatus, SimulationError> {
        let start = Instant::now();
        let output = |name: &str| File::create(folder.0.join(name)).map(Stdio::from);
        let (out, err) = output("out.txt")
            .and_then(|out| Ok((out, output("err.txt")?)))
            .map_err(SimulationError::Files)?;
        let mut command = Command::new(&self.program);
        command
            .args(["-b", "-r", "out.raw", "circuit.cir"])
            .current_dir(&folder.0)
            .env_remove("SPICE_USERINIT_DIR")
            .env_remove("NGSPICE_INPUT_DIR")
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        without_window(&mut command);
        let child = command.spawn();
        let mut running =
            Running(child.map_err(|error| SimulationError::Start(self.program.clone(), error))?);
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = running.0.try_wait().map_err(SimulationError::Files)? {
                return Ok(status);
            }
            if stop.load(Ordering::Relaxed) {
                return Err(SimulationError::Stopped);
            }
            if start.elapsed() > limits.time {
                return Err(SimulationError::TooLong(limits.time));
            }
            if folder.size() > limits.bytes {
                return Err(SimulationError::TooMuch(limits.bytes));
            }
            thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(50));
        }
    }
}

/// Keeps a black window from showing up for a moment.
#[cfg(windows)]
fn without_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn without_window(_: &mut Command) {}

/// A program that is ended when nobody waits for it any more.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // It may have ended already. Nothing can be done about other errors.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A folder that only this user can look into. It is removed with all that is
/// in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> io::Result<Folder> {
        let mut name = OsString::from("nova-sim-");
        name.push(Id::new_v4().to_string());
        let path = std::env::temp_dir().join(name);
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        // It fails if something is there already.
        builder.create(&path)?;
        Ok(Folder(path))
    }

    /// How many bytes its files have.
    fn size(&self) -> u64 {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let sizes = files.filter_map(|file| Some(file.metadata().ok()?.len()));
        sizes.sum()
    }

    /// What ngspice wrote for its user about what is wrong.
    fn said(&self) -> io::Result<String> {
        let mut bytes = Vec::new();
        let file = File::open(self.0.join("err.txt"))?;
        file.take(MOST_SAID).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // One that stays behind does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}
