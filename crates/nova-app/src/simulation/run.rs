//! Running a simulation beside the window.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use nova_core::{Project, Simulation};
use nova_parser::parser::models::model_files;
use nova_sim::{Engine, Limits, Models, SimulationError, Trouble, Waves, circuit};

use super::plot::Plot;

/// How long a simulation may take. The user can stop it before.
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

/// A simulation to run.
pub(super) struct Job {
    /// The schematic as it is in the shown variant, and the libraries.
    pub project: Project,
    /// The file of the project, beside which the models are.
    pub manifest: PathBuf,
    pub simulation: Simulation,
    pub engine: Engine,
}

/// What came out of a simulation.
#[derive(Debug)]
pub(super) struct Outcome {
    pub waves: Waves,
    /// The curves, if there are any.
    pub plot: Option<Plot>,
    /// What may be wrong with them.
    pub notes: Vec<Trouble>,
}

/// How a simulation ended.
#[derive(Debug)]
pub(super) enum End {
    /// The user stopped it.
    Stopped,
    Failed(Vec<Trouble>),
    Done(Box<Outcome>),
}

/// A simulation that is being worked out. It is stopped when this is dropped.
#[derive(Debug)]
pub(super) struct Running {
    stop: Arc<AtomicBool>,
    end: Receiver<(Job, End)>,
    worker: Option<JoinHandle<()>>,
    pub start: Instant,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Job({:?})", self.simulation.name)
    }
}

impl Running {
    /// Starts to work a simulation out. The window that `ctx` draws now is told
    /// when it has ended.
    pub(super) fn new(job: Job, ctx: &egui::Context) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, end) = channel();
        let (stopped, ctx) = (Arc::clone(&stop), ctx.clone());
        let window = ctx.viewport_id();
        let work = move || {
            let end = job.run(&stopped);
            // Nobody waits for it any more if the page was closed.
            let _ = sender.send((job, end));
            ctx.request_repaint_of(window);
        };
        let worker = thread::Builder::new().name("simulation".into());
        Ok(Running {
            stop,
            end,
            worker: Some(worker.spawn(work)?),
            start: Instant::now(),
        })
    }

    /// How it ended, once it has. The job is not there if it broke down.
    pub(super) fn end(&self) -> Option<(Option<Job>, End)> {
        match self.end.try_recv() {
            Ok((job, end)) => Some((Some(job), end)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                let trouble = Trouble {
                    message: "the simulation broke down".to_string(),
                    ids: Vec::new(),
                };
                Some((None, End::Failed(vec![trouble])))
            }
        }
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
        // Waited for, as ngspice would go on alone if the program ends now.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Job {
    fn run(&self, stop: &AtomicBool) -> End {
        let failed = |message: String| {
            let ids = Vec::new();
            End::Failed(vec![Trouble { message, ids }])
        };
        let is_stopped = || stop.load(Ordering::Relaxed);
        let files = match model_files(&self.manifest) {
            Ok(files) => files,
            Err(error) => return failed(error.to_string()),
        };
        let mut models = Models::default();
        for file in files {
            if is_stopped() {
                return End::Stopped;
            }
            models.add(&file.name, &file.text);
        }
        let circuit = match circuit(&self.project, &self.simulation, &models) {
            Ok(circuit) => circuit,
            Err(troubles) => return End::Failed(troubles),
        };
        let limits = Limits {
            time: LONGEST,
            ..Limits::default()
        };
        match self.engine.run(&circuit, limits, stop) {
            Ok(outcome) => End::Done(Box::new(Outcome {
                plot: Plot::new(&outcome.waves),
                waves: outcome.waves,
                notes: outcome.notes,
            })),
            Err(SimulationError::Stopped) => End::Stopped,
            Err(SimulationError::Failed(troubles)) => End::Failed(troubles),
            Err(error) => failed(error.to_string()),
        }
    }
}
