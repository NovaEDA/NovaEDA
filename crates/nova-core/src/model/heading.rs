//! The paper that sheets are drawn on, and what is written on it.

use crate::units::format_mm;
use crate::{Area, Point, Size};

const MM: i64 = 1_000_000;

/// The paper that a sheet is drawn on. It is printed with a frame, and with
/// the [`Heading`] in its bottom right corner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Frame {
    /// Its top left corner on the sheet.
    pub at: Point,
    /// How wide and how high it is.
    pub size: Size,
}

/// The size of a paper that lies on its long side, in micrometers.
const fn paper(width: i64, height: i64) -> Size {
    Size {
        width: width * 1_000,
        height: height * 1_000,
    }
}

impl Frame {
    /// The sizes of paper that have names, on their long sides.
    pub const PAPERS: [(&'static str, Size); 12] = [
        ("A5", paper(210_000, 148_000)),
        ("A4", paper(297_000, 210_000)),
        ("A3", paper(420_000, 297_000)),
        ("A2", paper(594_000, 420_000)),
        ("A1", paper(841_000, 594_000)),
        ("A0", paper(1_189_000, 841_000)),
        ("Letter", paper(279_400, 215_900)),
        ("Legal", paper(355_600, 215_900)),
        ("Tabloid", paper(431_800, 279_400)),
        ("ANSI C", paper(558_800, 431_800)),
        ("ANSI D", paper(863_600, 558_800)),
        ("ANSI E", paper(1_117_600, 863_600)),
    ];

    /// Whether paper can have this size: each side is between 5 centimeters
    /// and 5 meters, which is as much as readers of documents take.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Frame, Size};
    ///
    /// assert!(Frame::is_possible(Frame::PAPERS[0].1));
    /// assert!(!Frame::is_possible(Size { width: 10_000_000, height: 210_000_000 }));
    /// ```
    pub fn is_possible(size: Size) -> bool {
        let sides = [size.width, size.height];
        sides
            .iter()
            .all(|side| (50 * MM..=5_000 * MM).contains(side))
    }

    /// The name of its size, whichever side it lies on, or else its width and
    /// its height.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Frame, Size};
    ///
    /// let of = |width: i64, height: i64| {
    ///     let size = Size { width: width * 1_000_000, height: height * 1_000_000 };
    ///     Frame { size, ..Frame::default() }.paper_name()
    /// };
    /// assert_eq!(of(297, 210), "A4");
    /// assert_eq!(of(210, 297), "A4");
    /// assert_eq!(of(300, 200), "300mm x 200mm");
    /// ```
    pub fn paper_name(&self) -> String {
        let Size { width, height } = self.size;
        let turned = Size {
            width: height,
            height: width,
        };
        let known = Frame::PAPERS.iter();
        let mut known = known.filter(|(_, size)| *size == self.size || *size == turned);
        match known.next() {
            Some((name, _)) => (*name).to_string(),
            None => format!("{} x {}", format_mm(width), format_mm(height)),
        }
    }

    /// The rectangle that it takes.
    pub fn area(&self) -> Area {
        Area {
            from: self.at,
            to: Point {
                x: self.at.x.saturating_add(self.size.width),
                y: self.at.y.saturating_add(self.size.height),
            },
        }
    }
}

/// What is written in the title block of every sheet. What is empty is left
/// out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Heading {
    /// The title. If it is empty, it is the name of the project.
    pub title: String,
    /// Who made the design.
    pub company: String,
    /// Which state of the design it is, such as `B`.
    pub revision: String,
    /// When that was made, written as one likes.
    pub date: String,
    /// More to say, each on a line of its own.
    pub notes: Vec<String>,
}
