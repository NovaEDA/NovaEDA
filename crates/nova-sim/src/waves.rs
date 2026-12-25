//! The results of a simulation.

use std::fmt::Write;

use crate::circuit::{Along, Circuit};
use crate::raw::Raw;
use crate::value::Unit;

/// The results of a simulation: what was looked at, for each time, frequency or
/// value of a source.
#[derive(Debug, Clone, PartialEq)]
pub struct Waves {
    /// What the results go along. `None` if there is just one of each.
    pub axis: Option<Axis>,
    /// What was looked at, in the order that was asked for.
    pub traces: Vec<Trace>,
}

/// What results go along.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// What it is, such as `time` or the name of a source.
    pub name: String,
    /// Its unit.
    pub unit: Unit,
    /// Its values, one after the other. They grow, or for a source that is
    /// stepped down get smaller.
    pub values: Vec<f64>,
}

impl Axis {
    /// Whether it is best drawn with the same width for each ten times as much.
    pub fn is_logarithmic(&self) -> bool {
        self.unit == Unit::Hertz
    }
}

/// Something that was looked at.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    /// What was asked for, such as `V(OUT)`.
    pub name: String,
    /// Its unit.
    pub unit: Unit,
    /// Its value at each point of the axis.
    pub values: Values,
}

/// The values of a [`Trace`].
#[derive(Debug, Clone, PartialEq)]
pub enum Values {
    /// Just numbers.
    Real(Vec<f64>),
    /// How a small signal of each frequency comes through, with the real and
    /// the imaginary part.
    Complex(Vec<[f64; 2]>),
}

impl Values {
    /// How many there are.
    pub fn len(&self) -> usize {
        match self {
            Values::Real(values) => values.len(),
            Values::Complex(values) => values.len(),
        }
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The numbers to draw: of a small signal, its size in decibels.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_sim::Values;
    ///
    /// let values = Values::Complex(vec![[0.0, 10.0]]);
    /// assert_eq!(values.sizes(), [20.0]);
    /// assert_eq!(values.phases(), Some(vec![90.0]));
    /// ```
    pub fn sizes(&self) -> Vec<f64> {
        match self {
            Values::Real(values) => values.clone(),
            Values::Complex(values) => {
                let sizes = values.iter().map(|[re, im]| 20.0 * re.hypot(*im).log10());
                sizes.collect()
            }
        }
    }

    /// The phases of a small signal in degrees. They do not jump by a whole
    /// turn from one to the next.
    pub fn phases(&self) -> Option<Vec<f64>> {
        let Values::Complex(values) = self else {
            return None;
        };
        let mut last = 0.0;
        let phases = values.iter().map(|[re, im]| {
            let phase = im.atan2(*re).to_degrees();
            last = phase - 360.0 * ((phase - last) / 360.0).round();
            last
        });
        Some(phases.collect())
    }
}

impl Waves {
    /// Takes what a circuit asks for out of the results.
    pub(crate) fn new(circuit: &Circuit, raw: &Raw) -> Result<Waves, String> {
        let find = |name: &Option<String>| match name {
            Some(name) => match raw.find(&name.to_ascii_lowercase()) {
                Some(at) => Ok(Some(at)),
                None => Err(format!("ngspice gave no result for {name}")),
            },
            None => Ok(None),
        };
        let axis = match &circuit.along {
            Along::Nothing => None,
            along => {
                let (name, unit) = match along {
                    Along::Source(name, unit) => (name.as_str(), *unit),
                    Along::Frequency => ("frequency", Unit::Hertz),
                    _ => ("time", Unit::Second),
                };
                Some(Axis {
                    name: name.to_string(),
                    unit,
                    // It is always the first result.
                    values: raw.all(0).map(|[value, _]| value).collect(),
                })
            }
        };
        let mut traces = Vec::with_capacity(circuit.wanted.len());
        for wanted in &circuit.wanted {
            let (plus, minus) = (find(&wanted.plus)?, find(&wanted.minus)?);
            let mut values = vec![[0.0; 2]; raw.len()];
            for (result, sign) in [(plus, 1.0), (minus, -1.0)] {
                if let Some(result) = result {
                    for (sum, value) in values.iter_mut().zip(raw.all(result)) {
                        *sum = [sum[0] + sign * value[0], sum[1] + sign * value[1]];
                    }
                }
            }
            traces.push(Trace {
                name: wanted.name.clone(),
                unit: wanted.unit,
                values: match raw.is_complex() {
                    true => Values::Complex(values),
                    false => Values::Real(values.into_iter().map(|[value, _]| value).collect()),
                },
            });
        }
        Ok(Waves { axis, traces })
    }

    /// The results as a table for other programs, with a comma between the
    /// columns. A small signal has two of them, its size in decibels and its
    /// phase in degrees.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_sim::{Axis, Trace, Unit, Values, Waves};
    ///
    /// let values = vec![0.0, 0.001];
    /// let axis = Axis { name: "time".into(), unit: Unit::Second, values };
    /// let values = Values::Real(vec![0.5, 2.0]);
    /// let trace = Trace { name: "V(A,B)".into(), unit: Unit::Volt, values };
    /// let waves = Waves { axis: Some(axis), traces: vec![trace] };
    /// assert_eq!(waves.csv(), "time (s),\"V(A,B) (V)\"\n0,0.5\n0.001,2\n");
    /// ```
    pub fn csv(&self) -> String {
        let mut columns: Vec<(String, Vec<f64>)> = Vec::new();
        let titled = |name: &str, unit: Unit| cell(&format!("{name} ({})", unit.sign()));
        if let Some(axis) = &self.axis {
            columns.push((titled(&axis.name, axis.unit), axis.values.clone()));
        }
        for trace in &self.traces {
            match trace.values.phases() {
                Some(phases) => {
                    let sizes = trace.values.sizes();
                    columns.push((titled(&trace.name, Unit::Decibel), sizes));
                    columns.push((titled(&trace.name, Unit::Degree), phases));
                }
                None => columns.push((titled(&trace.name, trace.unit), trace.values.sizes())),
            }
        }
        let titles: Vec<&str> = columns.iter().map(|(title, _)| title.as_str()).collect();
        let mut text = titles.join(",") + "\n";
        let rows = columns.iter().map(|(_, values)| values.len()).min();
        for row in 0..rows.unwrap_or(0) {
            for (at, (_, values)) in columns.iter().enumerate() {
                let comma = if at > 0 { "," } else { "" };
                // Writing to a text cannot fail.
                let _ = write!(text, "{comma}{}", values[row]);
            }
            text.push('\n');
        }
        text
    }
}

/// A text as a field of a table. One that a spreadsheet would work out is
/// marked as a text.
fn cell(text: &str) -> String {
    let marked = match text.starts_with(['=', '+', '-', '@']) {
        true => format!("'{text}"),
        false => text.to_string(),
    };
    match marked.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", marked.replace('"', "\"\"")),
        false => marked,
    }
}
