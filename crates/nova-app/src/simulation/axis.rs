//! The part of an axis that is shown, and what is written along it.

use nova_sim::{Unit, write_value};

/// How small a part of the numbers on an axis can be shown, as more could not
/// be told apart.
const SMALLEST: f64 = 1e-9;

/// From where to where an axis is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Range {
    pub from: f64,
    pub to: f64,
}

impl Range {
    /// What holds these values. Those that are no number do not count. `None`
    /// if there are none.
    pub(super) fn of(values: impl IntoIterator<Item = f64>) -> Option<Range> {
        let values = values.into_iter().filter(|value| value.is_finite());
        values.fold(None, |range, value| {
            Some(match range {
                None => Range {
                    from: value,
                    to: value,
                },
                Some(Range { from, to }) => Range {
                    from: from.min(value),
                    to: to.max(value),
                },
            })
        })
    }

    /// What holds both.
    pub(super) fn with(self, other: Range) -> Range {
        Range {
            from: self.from.min(other.from),
            to: self.to.max(other.to),
        }
    }

    pub(super) fn width(self) -> f64 {
        self.to - self.from
    }

    /// The same with some room, so that a curve does not touch the edge. One
    /// that is flat is then in the middle.
    pub(super) fn with_room(self) -> Range {
        let size = self.from.abs().max(self.to.abs());
        let room = match self.width() > size * SMALLEST {
            true => self.width() * 0.06,
            false if size > 0.0 => size * 0.1,
            false => 1.0,
        };
        Range {
            from: self.from - room,
            to: self.to + room,
        }
    }

    /// Where a value is, from 0 at the beginning to 1 at the end.
    pub(super) fn place(self, value: f64) -> f64 {
        (value - self.from) / self.width()
    }

    /// The value at a place.
    pub(super) fn at(self, place: f64) -> f64 {
        self.from + place * self.width()
    }

    /// The range that is so many times as large, in which `value` stays where
    /// it is.
    pub(super) fn zoomed(self, value: f64, times: f64) -> Range {
        let smallest = self.from.abs().max(self.to.abs()) * SMALLEST;
        let width = (self.width() * times).max(smallest);
        if !width.is_finite() || width <= 0.0 {
            return self;
        }
        let from = value - self.place(value) * width;
        Range {
            from,
            to: from + width,
        }
    }

    /// The same further on, by a part of its width.
    pub(super) fn shifted(self, part: f64) -> Range {
        let by = part * self.width();
        Range {
            from: self.from + by,
            to: self.to + by,
        }
    }

    /// The same moved so that it is inside another one, or that one if it is
    /// larger.
    pub(super) fn inside(self, whole: Range) -> Range {
        if self.width() >= whole.width() {
            return whole;
        }
        let from = self.from.clamp(whole.from, whole.to - self.width());
        Range {
            from,
            to: from + self.width(),
        }
    }
}

/// The lines along an axis.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Ticks {
    /// Where each is, and what is written there.
    pub lines: Vec<(f64, String)>,
    /// Thinner ones between them.
    pub between: Vec<f64>,
    /// The unit of all that is written, with its prefix, such as `mV`.
    pub unit: String,
}

/// The lines for a range, about `most` of them.
pub(super) fn ticks(range: Range, unit: Unit, most: usize) -> Ticks {
    let most = most.max(1) as f64;
    let step = step(range.width() / most, unit);
    if step.is_nan() || step <= 0.0 || !step.is_finite() {
        return Ticks::default();
    }
    let (scale, digits) = scale(range.from.abs().max(range.to.abs()), step, unit);
    let first = (range.from / step - 1e-9).ceil();
    let count = ((range.to / step + 1e-9).floor() - first).clamp(-1.0, 1000.0) as i64;
    let lines = (0..=count).map(|number| {
        let value = (first + number as f64) * step;
        (value, digits_of(value / scale, digits))
    });
    Ticks {
        lines: lines.collect(),
        between: Vec::new(),
        unit: sign(scale, unit),
    }
}

/// What numbers of a size are divided by, as their unit gets a prefix, and how
/// many digits after the point tell apart two of them that differ by `step`.
fn scale(size: f64, step: f64, unit: Unit) -> (f64, usize) {
    let thousands = match unit {
        Unit::Decibel | Unit::Degree => 0,
        // What is just below the next prefix does not get it.
        _ => ((size.log10() + 1e-9) / 3.0).floor().clamp(-5.0, 4.0) as i32,
    };
    let scale = 1000_f64.powi(thousands);
    let digits = -(step / scale).log10() - 1e-9;
    (scale, digits.ceil().clamp(0.0, 12.0) as usize)
}

/// A unit with the prefix for numbers that are divided by `scale`.
fn sign(scale: f64, unit: Unit) -> String {
    let text = write_value(scale, unit);
    text.split_once(' ')
        .map_or(String::new(), |(_, unit)| unit.to_string())
}

fn digits_of(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    match text.trim_matches(['-', '0', '.']).is_empty() {
        true => "0".to_string(),
        false => text,
    }
}

/// A value with its unit, and as many digits as are needed to tell it from one
/// that differs by `step`.
pub(super) fn written(value: f64, step: f64, unit: Unit) -> String {
    let is_known = value.is_finite() && step.is_finite() && step > 0.0;
    if !is_known || value.abs() < step / 2.0 {
        let value = if is_known { 0.0 } else { value };
        return write_value(value, unit);
    }
    let (scale, digits) = scale(value.abs(), step, unit);
    let number = digits_of(value / scale, digits);
    let text = format!("{number} {}", sign(scale, unit));
    text.trim_end().to_string()
}

/// A round number that is not less than another one.
fn step(least: f64, unit: Unit) -> f64 {
    const TURNS: [f64; 7] = [10.0, 15.0, 30.0, 45.0, 90.0, 180.0, 360.0];
    if unit == Unit::Degree
        && least > 5.0
        && let Some(step) = TURNS.iter().find(|step| **step >= least)
    {
        return *step;
    }
    let ten = 10_f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 5.0].map(|times| times * ten);
    let enough = steps.into_iter().find(|step| *step >= least * (1.0 - 1e-9));
    enough.unwrap_or(10.0 * ten)
}

/// The lines for a range of powers of ten, each with its unit.
pub(super) fn ticks_of_powers(range: Range, unit: Unit, most: usize) -> Ticks {
    if range.width() < 1.0 {
        // There may be no power of ten in it.
        let real = Range {
            from: 10_f64.powf(range.from),
            to: 10_f64.powf(range.to),
        };
        let mut ticks = ticks(real, unit, most);
        for (value, text) in &mut ticks.lines {
            *text = format!("{text} {}", ticks.unit);
            *value = value.log10();
        }
        ticks.unit.clear();
        return ticks;
    }
    let first = range.from.floor() as i32;
    let last = range.to.floor() as i32;
    let each = (range.width() / most.max(1) as f64).ceil().max(1.0) as i32;
    let mut ticks = Ticks::default();
    let is_inside = |at: &f64| (range.from - 1e-9..=range.to + 1e-9).contains(at);
    for power in first..=last {
        let at = f64::from(power);
        if is_inside(&at) {
            if power.rem_euclid(each) == 0 {
                let text = write_value(10_f64.powi(power), unit);
                ticks.lines.push((at, text));
            } else {
                ticks.between.push(at);
            }
        }
        if each == 1 {
            let more = (2..10).map(|times| at + f64::from(times).log10());
            ticks.between.extend(more.filter(is_inside));
        }
    }
    ticks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(from: f64, to: f64) -> Range {
        Range { from, to }
    }

    fn texts(ticks: &Ticks) -> Vec<&str> {
        ticks.lines.iter().map(|(_, text)| text.as_str()).collect()
    }

    #[test]
    fn numbers_along_an_axis_are_round() {
        let time = ticks(range(0.0, 5e-3), Unit::Second, 6);
        assert_eq!(texts(&time), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!(time.unit, "ms");
        let volts = ticks(range(-0.3, 5.3), Unit::Volt, 12);
        assert_eq!(texts(&volts)[..3], ["0", "0.5", "1.0"]);
        assert_eq!(volts.unit, "V");
        // Far from zero they still differ.
        let close = ticks(range(1.2345e-3, 1.2346e-3), Unit::Second, 2);
        assert_eq!(texts(&close), ["1.23450", "1.23455", "1.23460"]);
        let small = ticks(range(-2e-6, 1e-6), Unit::Ampere, 3);
        assert_eq!(
            (texts(&small), &*small.unit),
            (vec!["-2", "-1", "0", "1"], "µA")
        );
        let phase = ticks(range(-93.0, 4.0), Unit::Degree, 4);
        assert_eq!(
            (texts(&phase), &*phase.unit),
            (vec!["-90", "-60", "-30", "0"], "°")
        );
        let size = ticks(range(-60.0, 0.0), Unit::Decibel, 3);
        assert_eq!(texts(&size), ["-60", "-40", "-20", "0"]);
    }

    #[test]
    fn powers_of_ten_are_as_far_apart_as_there_is_room() {
        let all = ticks_of_powers(range(0.0, 6.0), Unit::Hertz, 10);
        assert_eq!(texts(&all)[..4], ["1 Hz", "10 Hz", "100 Hz", "1 kHz"]);
        assert_eq!((all.lines.len(), all.between.len()), (7, 48));
        let few = ticks_of_powers(range(0.0, 6.0), Unit::Hertz, 3);
        assert_eq!(texts(&few), ["1 Hz", "100 Hz", "10 kHz", "1 MHz"]);
        assert_eq!(few.between, [1.0, 3.0, 5.0]);
        let close = ticks_of_powers(range(2.05, 2.5), Unit::Hertz, 5);
        assert_eq!(texts(&close), ["150 Hz", "200 Hz", "250 Hz", "300 Hz"]);
        assert!((close.lines[1].0 - 200_f64.log10()).abs() < 1e-12);
    }

    #[test]
    fn a_value_has_the_digits_that_can_be_seen() {
        assert_eq!(written(1.234567e-3, 1e-8, Unit::Second), "1.23457 ms");
        assert_eq!(written(1.234567e-3, 1e-5, Unit::Second), "1.23 ms");
        assert_eq!(written(-2e-9, 1e-6, Unit::Volt), "0 V");
        assert_eq!(written(1500.0, 10.0, Unit::Hertz), "1.50 kHz");
        assert_eq!(written(-45.04, 0.1, Unit::Degree), "-45.0 °");
        assert_eq!(written(f64::NAN, 1.0, Unit::Volt), "NaN V");
    }

    #[test]
    fn strange_ranges_have_no_lines() {
        for (from, to) in [(1.0, 1.0), (0.0, f64::INFINITY), (f64::NAN, 1.0)] {
            assert!(ticks(range(from, to), Unit::Volt, 5).lines.is_empty());
        }
    }

    #[test]
    fn a_range_is_moved_and_zoomed() {
        let whole = range(0.0, 10.0);
        let part = whole.zoomed(2.0, 0.5);
        assert_eq!(part, range(1.0, 6.0));
        assert_eq!(part.shifted(-1.0).inside(whole), range(0.0, 5.0));
        assert_eq!(part.shifted(9.0).inside(whole), range(5.0, 10.0));
        assert_eq!(part.zoomed(2.0, 4.0).inside(whole), whole);
        // It never gets too small to count with.
        let close = whole.zoomed(5.0, 1e-30);
        assert!(close.width() > 0.0 && close.place(5.0).is_finite());
        let values = [f64::NAN, 3.0, f64::NEG_INFINITY, -1.0];
        assert_eq!(Range::of(values), Some(range(-1.0, 3.0)));
        assert_eq!(Range::of([f64::NAN]), None);
        assert_eq!(range(0.0, 0.0).with_room(), range(-1.0, 1.0));
        assert_eq!(range(5.0, 5.0).with_room(), range(4.5, 5.5));
    }
}
