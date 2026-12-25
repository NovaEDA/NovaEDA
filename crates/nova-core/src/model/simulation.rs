//! What a design is in a simulation, and which simulations it has.

use std::fmt;

/// What a symbol is in a simulation. What is not said here is as the library
/// symbol says, and otherwise as its reference and value say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spice {
    /// What it is.
    pub role: Role,
    /// The value to use instead of the one that is shown beside the part. For
    /// a model these are its parameters, such as `W=2u L=180n`.
    pub value: Option<String>,
    /// The numbers of its pins in the order of the model, such as the anode
    /// and then the cathode of a diode. Empty if they are found by their
    /// names.
    pub pins: Vec<String>,
}

/// What kind of thing a symbol is in a simulation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Role {
    /// It is found by the reference and the value of the symbol.
    #[default]
    Automatic,
    /// It is not there, as if nothing was connected to its pins.
    Nothing,
    /// One of the parts that a value is enough for.
    Plain(Plain),
    /// What the model of this name describes, which is in a file of the
    /// library folders.
    Model(String),
}

/// A part that a value is enough for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plain {
    /// A resistor.
    Resistor,
    /// A capacitor.
    Capacitor,
    /// An inductor.
    Inductor,
    /// A source of voltage.
    Voltage,
    /// A source of current.
    Current,
}

impl Plain {
    /// All of them.
    pub const ALL: [Plain; 5] = [
        Plain::Resistor,
        Plain::Capacitor,
        Plain::Inductor,
        Plain::Voltage,
        Plain::Current,
    ];

    /// What it is called in files, such as `resistor`.
    pub fn name(self) -> &'static str {
        match self {
            Plain::Resistor => "resistor",
            Plain::Capacitor => "capacitor",
            Plain::Inductor => "inductor",
            Plain::Voltage => "voltage",
            Plain::Current => "current",
        }
    }
}

impl Spice {
    /// Whether it says nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Role, Spice};
    ///
    /// assert!(Spice::default().is_empty());
    /// let role = Role::Nothing;
    /// assert!(!Spice { role, ..Spice::default() }.is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        *self == Spice::default()
    }

    /// This one, with what it does not say taken from another one, such as
    /// that of the library symbol.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Role, Spice};
    ///
    /// let pins = vec!["2".to_string(), "1".to_string()];
    /// let library = Spice { pins: pins.clone(), ..Spice::default() };
    /// let role = Role::Model("1N4148".into());
    /// let own = Spice { role: role.clone(), ..Spice::default() };
    /// assert_eq!(own.or(&library), Spice { role, value: None, pins });
    /// ```
    pub fn or(&self, other: &Spice) -> Spice {
        let role = match self.role {
            Role::Automatic => &other.role,
            _ => &self.role,
        };
        let pins = match self.pins.is_empty() {
            true => &other.pins,
            false => &self.pins,
        };
        Spice {
            role: role.clone(),
            value: self.value.clone().or_else(|| other.value.clone()),
            pins: pins.clone(),
        }
    }
}

impl fmt::Display for Spice {
    /// In a few words, such as `model 1N4148, pins 2 1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let role = match &self.role {
            Role::Automatic => None,
            Role::Nothing => Some("nothing".to_string()),
            Role::Plain(plain) => Some(plain.name().to_string()),
            Role::Model(name) => Some(format!("model {name}")),
        };
        let value = self.value.as_ref().map(|value| format!("value {value}"));
        let pins = (!self.pins.is_empty()).then(|| format!("pins {}", self.pins.join(" ")));
        let parts: Vec<String> = [role, value, pins].into_iter().flatten().collect();
        f.write_str(&parts.join(", "))
    }
}

/// A simulation of a design: what is worked out, what is connected to the
/// design for it, and what is looked at.
///
/// All numbers are kept as they were typed, such as `10k` or `5ms`. `nova-sim`
/// reads them, and says so if one is wrong.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Simulation {
    /// What it is called, such as `Step`. No two have the same name.
    pub name: String,
    /// What is worked out.
    pub analysis: Analysis,
    /// The net that has 0 V. Empty for the one with a ground label.
    pub ground: String,
    /// What feeds the design, besides the sources that are parts of it.
    pub sources: Vec<Source>,
    /// What is looked at, such as `V(OUT)` or `I(R1)`. Empty for the voltages
    /// of all nets that have a label.
    pub probes: Vec<String>,
}

/// What a [`Simulation`] works out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Analysis {
    /// The voltages and currents that everything settles at.
    #[default]
    Point,
    /// The same for each step of a source.
    Sweep {
        /// The name of the source, or the reference of one on the schematic.
        source: String,
        /// Its first value.
        from: String,
        /// Its last value.
        to: String,
        /// How far one value is from the next.
        step: String,
    },
    /// How small signals of many frequencies come through.
    Frequency {
        /// The lowest frequency.
        from: String,
        /// The highest frequency.
        to: String,
        /// How many frequencies there are from one to ten times as much. Empty
        /// for a good number of them.
        points: String,
    },
    /// What happens over time.
    Time {
        /// When it ends.
        stop: String,
        /// The longest step. Empty for one that is short enough to see
        /// everything.
        step: String,
    },
}

impl Analysis {
    /// What it is called in files, such as `time`.
    pub fn name(&self) -> &'static str {
        match self {
            Analysis::Point => "point",
            Analysis::Sweep { .. } => "sweep",
            Analysis::Frequency { .. } => "frequency",
            Analysis::Time { .. } => "time",
        }
    }
}

/// A source that is only there in a simulation, between two nets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    /// What it is called, such as `VIN`. No two of a simulation have the same
    /// name.
    pub name: String,
    /// Whether it gives a current instead of a voltage.
    pub is_current: bool,
    /// The net at its positive end, which the current comes out of.
    pub plus: String,
    /// The net at its other end. Empty for the ground.
    pub minus: String,
    /// What it gives, such as `5`, `AC 1` or `SIN(0 1 1k)`.
    pub drive: String,
}
