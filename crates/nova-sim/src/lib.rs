//! Simulating a design with ngspice.
//!
//! [`circuit()`] makes a circuit of a schematic for one of its
//! [simulations](nova_core::Simulation), with the [`Models`] that the makers of
//! its parts publish. An [`Engine`] is an ngspice that is installed on the
//! computer. It works the circuit out, and gives the [`Waves`] to look at.
//!
//! ngspice is a program of its own, which is started and not built in. So it
//! can take as long as it wants and even crash, and nobody has to install it
//! who does not simulate. Its input is made to be harmless: a design of someone
//! else cannot make it run commands or read files.

mod circuit;
mod drive;
mod engine;
mod models;
mod probe;
mod raw;
mod report;
mod spice;
mod value;
mod waves;

pub use circuit::{Circuit, Trouble, circuit};
pub use drive::Drive;
pub use engine::{Engine, Limits, Outcome, SimulationError};
pub use models::{Kind, Model, Models};
pub use probe::Probe;
pub use value::{Unit, read_part_value, read_value, write_value};
pub use waves::{Axis, Trace, Values, Waves};
