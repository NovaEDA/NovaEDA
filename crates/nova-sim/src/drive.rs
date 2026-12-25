//! What a source gives.

use crate::spice::number;
use crate::value::{Unit, read_value};

/// How many points a drawn wave has at most.
const MOST_POINTS: usize = 100_000;

/// What a source gives: a steady value, a small signal, and a wave over time.
///
/// It is written as in SPICE, with numbers as in [`read_value`]:
///
/// | Text | What it gives |
/// |---|---|
/// | `5` or `DC 5V` | 5 V all the time |
/// | `AC 1` or `AC 1 90` | a small signal for a sweep of the frequency, with its phase |
/// | `SIN(0 1 1k)` | middle, height, frequency, then delay, damping and phase |
/// | `PULSE(0 5 1m 1u 1u 5m 10m)` | low, high, delay, rise, fall, width, period, then how many |
/// | `EXP(0 5 0 1m 5m 1m)` | first, second, start and time of the rise, then of the fall |
/// | `PWL(0 0 1m 5 2m 0)` | the value at each time, with straight lines between |
///
/// A steady value, a small signal and one wave can follow one another, as in
/// `2.5 AC 1 SIN(2.5 1 1k)`. What is left out at the end of a wave does not
/// happen: `PULSE(0 5)` rises at once and stays there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    /// The steady value.
    pub steady: Option<f64>,
    /// The size and the phase of the small signal.
    pub signal: Option<(f64, f64)>,
    wave: Option<(Wave, Vec<f64>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wave {
    Sine,
    Pulse,
    Exponential,
    Points,
}

/// The names of the waves, and how many numbers they need.
const WAVES: [(&str, Wave, usize); 5] = [
    ("SIN", Wave::Sine, 3),
    ("SINE", Wave::Sine, 3),
    ("PULSE", Wave::Pulse, 2),
    ("EXP", Wave::Exponential, 4),
    ("PWL", Wave::Points, 2),
];

impl Wave {
    fn name(self) -> &'static str {
        match self {
            Wave::Sine => "SIN",
            Wave::Pulse => "PULSE",
            Wave::Exponential => "EXP",
            Wave::Points => "PWL",
        }
    }

    /// What its number at a place is of. `unit` is that of the source.
    fn unit(self, at: usize, unit: Unit) -> Option<Unit> {
        use Unit::{Degree, Hertz, None as Plain, Second};
        let units: &[Unit] = match self {
            Wave::Sine => &[unit, unit, Hertz, Second, Plain, Degree],
            Wave::Pulse => &[unit, unit, Second, Second, Second, Second, Second, Plain],
            Wave::Exponential => &[unit, unit, Second, Second, Second, Second],
            Wave::Points => return Some([Second, unit][at % 2]),
        };
        units.get(at).copied()
    }
}

impl Drive {
    /// Reads what a source gives. `unit` is what it is a source of.
    ///
    /// # Errors
    ///
    /// Returns what is wrong, to show to the user.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_sim::{Drive, Unit};
    ///
    /// let drive = Drive::read("2.5 AC 1 SIN(2.5 1 1kHz)", Unit::Volt)?;
    /// assert_eq!((drive.steady, drive.signal), (Some(2.5), Some((1.0, 0.0))));
    /// assert!(Drive::read("SIN(0 1)", Unit::Volt).is_err());
    /// # Ok::<(), String>(())
    /// ```
    pub fn read(text: &str, unit: Unit) -> Result<Drive, String> {
        if text.trim().is_empty() {
            return Err("it does not say what it gives".to_string());
        }
        let mut drive = Drive::default();
        if let Some(value) = read_value(text, unit) {
            drive.steady = Some(value);
            return Ok(drive);
        }
        let spaced = text.replace(['(', ')', ','], " ");
        let mut words = spaced.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let mut take = |unit: Unit| {
                let value = read_value(words.peek()?, unit)?;
                words.next();
                Some(value)
            };
            if word.eq_ignore_ascii_case("dc") {
                let value = take(unit).ok_or("a number has to follow `DC`")?;
                set(&mut drive.steady, value, "steady value")?;
            } else if word.eq_ignore_ascii_case("ac") {
                let size = take(unit).unwrap_or(1.0);
                let phase = take(Unit::Degree).unwrap_or(0.0);
                set(&mut drive.signal, (size, phase), "`AC` part")?;
            } else if let Some((_, wave, least)) =
                (WAVES.iter()).find(|(name, ..)| word.eq_ignore_ascii_case(name))
            {
                let mut numbers = Vec::new();
                while let Some(unit) = wave.unit(numbers.len(), unit)
                    && let Some(number) = take(unit)
                {
                    numbers.push(number);
                }
                if numbers.len() < *least {
                    let name = wave.name();
                    return Err(format!("`{name}` needs at least {least} numbers"));
                }
                wave.check(&numbers)?;
                set(&mut drive.wave, (*wave, numbers), "wave")?;
            } else if let Some(value) = read_value(word, unit) {
                set(&mut drive.steady, value, "steady value")?;
            } else {
                return Err(format!("{word:?} is not understood"));
            }
        }
        Ok(drive)
    }

    /// As it is written for ngspice. `stop` is when a simulation over time
    /// ends, if it is one.
    pub(crate) fn spice(&self, stop: Option<f64>) -> String {
        let mut parts = Vec::new();
        // Over time everything would start as if the wave had this value.
        let is_waving = stop.is_some() && self.wave.is_some();
        if let Some(value) = self.steady.filter(|_| !is_waving) {
            parts.push(format!("DC {}", number(value)));
        }
        if let Some((size, phase)) = self.signal {
            parts.push(format!("AC {} {}", number(size), number(phase)));
        }
        if let Some((wave, numbers)) = &self.wave {
            let numbers = wave.complete(numbers, stop.unwrap_or(1.0));
            let numbers: Vec<String> = numbers.into_iter().map(number).collect();
            parts.push(format!("{}({})", wave.name(), numbers.join(" ")));
        }
        parts.join(" ")
    }
}

impl Wave {
    /// All numbers of a wave, for a simulation that ends at `stop`. ngspice has
    /// values of its own for those that are left out, which end a wave as soon
    /// as it began.
    fn complete(self, numbers: &[f64], stop: f64) -> Vec<f64> {
        let mut numbers = numbers.to_vec();
        let never = 1000.0 * stop;
        match self {
            Wave::Pulse => {
                numbers.resize(numbers.len().max(5), 0.0);
                for time in &mut numbers[3..5] {
                    // Nothing can jump at once. This is too short to be seen.
                    *time = if *time > 0.0 { *time } else { stop * 1e-6 };
                }
                if numbers.len() < 6 {
                    numbers.push(never);
                }
                if numbers.len() < 7 {
                    numbers.push(numbers[3..6].iter().sum::<f64>() + never);
                }
            }
            Wave::Exponential => {
                if numbers.len() < 6 {
                    numbers.extend([numbers[2] + never, numbers[3]]);
                }
                // It would take no delay for one of a whole step.
                numbers[2] = numbers[2].max(stop * 1e-9);
            }
            _ => {}
        }
        numbers
    }

    /// Checks what ngspice would take for something else.
    fn check(self, numbers: &[f64]) -> Result<(), String> {
        let wrong = match self {
            Wave::Sine if numbers[2] <= 0.0 => "the frequency has to be more than 0",
            Wave::Pulse if numbers[2..].iter().any(|time| *time < 0.0) => {
                "a time cannot be less than 0"
            }
            Wave::Pulse if numbers.len() > 6 && numbers[6] < numbers[3..6].iter().sum() => {
                "the period of `PULSE` is shorter than one pulse"
            }
            Wave::Exponential if numbers[2] < 0.0 => "a time cannot be less than 0",
            Wave::Exponential if numbers.len() == 5 => "`EXP` needs the time of the fall too",
            Wave::Exponential if numbers[3] <= 0.0 || numbers.last() <= Some(&0.0) => {
                "the times of `EXP` have to be more than 0"
            }
            Wave::Exponential if numbers.len() > 5 && numbers[4] < numbers[2] => {
                "the fall of `EXP` cannot start before the rise"
            }
            Wave::Points if numbers.len() % 2 == 1 => "`PWL` needs a value for each time",
            Wave::Points if numbers.len() > 2 * MOST_POINTS => "`PWL` has too many points",
            Wave::Points if numbers[0] < 0.0 => "a time cannot be less than 0",
            Wave::Points if !(numbers.iter().step_by(2)).is_sorted_by(|a, b| a < b) => {
                "each time of `PWL` has to be later than the one before"
            }
            _ => return Ok(()),
        };
        Err(wrong.to_string())
    }
}

/// Keeps something that can be given once.
fn set<T>(slot: &mut Option<T>, value: T, what: &str) -> Result<(), String> {
    match slot.replace(value) {
        Some(_) => Err(format!("there can be only one {what}")),
        None => Ok(()),
    }
}
