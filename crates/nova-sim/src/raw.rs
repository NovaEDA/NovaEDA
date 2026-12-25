//! Reading the file that ngspice writes its results into.
//!
//! It starts with lines that say what is in it. After the line `Binary:` come
//! the numbers, for one point after the other, each with eight bytes. Results
//! for a frequency have two numbers, the real and the imaginary part.

use std::collections::HashMap;

/// The results for one kind of analysis.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Raw {
    /// Where each result is among those of a point, by its name.
    names: HashMap<String, usize>,
    count: usize,
    /// How many numbers a result has.
    width: usize,
    numbers: Vec<f64>,
}

/// The most results of one point. More are never asked for.
const MOST_RESULTS: usize = 1_000_000;

impl Raw {
    /// Reads the first analysis of a file. What is missing at its end, as
    /// ngspice was stopped, is left out.
    pub(crate) fn read(bytes: &[u8]) -> Option<Raw> {
        let mut rest = bytes;
        let mut line = || {
            let end = rest.iter().position(|byte| *byte == b'\n')?;
            let (line, after) = rest.split_at(end);
            rest = &after[1..];
            Some(String::from_utf8_lossy(line).trim_end().to_string())
        };
        let (mut count, mut width) = (0, 1);
        loop {
            let line = line()?;
            let (key, value) = line.split_once(':')?;
            let value = value.trim();
            match key {
                "Flags" => width = 1 + usize::from(value.contains("complex")),
                "No. Variables" => count = value.parse().ok()?,
                "Variables" => break,
                _ => {}
            }
        }
        if count > MOST_RESULTS {
            return None;
        }
        let mut names = HashMap::new();
        for at in 0..count {
            let line = line()?;
            let name = line.split_whitespace().nth(1)?;
            names.insert(name.to_ascii_lowercase(), at);
        }
        if line()? != "Binary:" {
            return None;
        }
        let (numbers, _) = rest.as_chunks::<8>();
        let whole = numbers.len() / (count * width).max(1) * (count * width);
        let numbers = numbers[..whole]
            .iter()
            .map(|bytes| f64::from_le_bytes(*bytes));
        Some(Raw {
            names,
            count,
            width,
            numbers: numbers.collect(),
        })
    }

    /// How many points there are.
    pub(crate) fn len(&self) -> usize {
        self.numbers.len() / (self.count * self.width).max(1)
    }

    /// Whether the results have an imaginary part.
    pub(crate) fn is_complex(&self) -> bool {
        self.width == 2
    }

    /// Where a result is, by its name in small letters.
    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// The real and the imaginary part of a result at each point.
    pub(crate) fn all(&self, result: usize) -> impl Iterator<Item = [f64; 2]> {
        let points = self.numbers.chunks_exact((self.count * self.width).max(1));
        points.map(move |point| {
            let at = result * self.width;
            [point[at], if self.width == 2 { point[at + 1] } else { 0.0 }]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Raw;

    fn file(flags: &str, numbers: &[f64]) -> Vec<u8> {
        let head = format!(
            "Title: nova\nPlotname: x\nFlags: {flags}\nNo. Variables: 2\nNo. Points: 9     \n\
             Variables:\n\t0\tfrequency\tfrequency grid=3\n\t1\tV(n1)\tvoltage\nBinary:\n"
        );
        let numbers = numbers.iter().flat_map(|number| number.to_le_bytes());
        head.into_bytes().into_iter().chain(numbers).collect()
    }

    #[test]
    fn reads_what_is_there() {
        let raw = Raw::read(&file("real", &[1.0, 2.0, 3.0, 4.0, 5.0])).unwrap();
        assert_eq!((raw.len(), raw.is_complex()), (2, false));
        let at = raw.find("v(n1)").unwrap();
        assert_eq!(raw.all(at).collect::<Vec<_>>(), [[2.0, 0.0], [4.0, 0.0]]);

        let raw = Raw::read(&file("complex", &[1.0, 0.0, 2.0, 3.0])).unwrap();
        let at = raw.find("v(n1)").unwrap();
        assert_eq!(raw.all(at).collect::<Vec<_>>(), [[2.0, 3.0]]);
    }

    #[test]
    fn does_not_trust_the_file() {
        let good = file("real", &[1.0, 2.0]);
        let head = good.len() - 16;
        for end in 0..head {
            assert_eq!(Raw::read(&good[..end]), None, "{end}");
        }
        assert_eq!(Raw::read(&good[..head]).unwrap().len(), 0);
        let text = String::from_utf8_lossy(&good).to_string();
        for (old, new) in [("Variables: 2", "Variables: 99999999999"), (": 2", ": -1")] {
            assert_eq!(Raw::read(text.replace(old, new).as_bytes()), None);
        }
        let none = text.replace("Variables: 2", "Variables: 0");
        assert_eq!(Raw::read(none.as_bytes()), None);
    }
}
