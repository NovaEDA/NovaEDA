//! The frame of a sheet that is on paper, with the title block in its corner.

use nova_core::{Area, Place, Point, Project, Sheet, text_width};

use crate::draw::{Anchor, Drawing, Figure, Item, Layer};

const MM: i64 = 1_000_000;

/// How far the outer line of the frame is from the edge of the paper.
const MARGIN: i64 = 10 * MM;

/// How far the inner line is from the outer one. The marks are between them.
const BORDER: i64 = 2 * MM;

/// How far about it is from one mark to the next.
const ZONE: i64 = 50 * MM;

/// The height of the marks and of the words over what is written.
const SMALL: i64 = 1_300_000;

/// The width of the title block.
const WIDTH: i64 = 110 * MM;

/// How far texts are from the lines around them.
const GAP: i64 = 1_200_000;

/// The height of a line of notes.
const NOTE: i64 = 4 * MM;

/// What is inside the frame of paper that takes this area.
pub(crate) fn inside(paper: Area) -> Area {
    shrunk(paper, MARGIN + BORDER)
}

fn shrunk(area: Area, by: i64) -> Area {
    Area {
        from: at(area.from.x + by, area.from.y + by),
        to: at(area.to.x - by, area.to.y - by),
    }
}

fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

/// Puts the frame and the title block of the sheet at a place under what is
/// drawn there, if it is on paper. `places` are all of the design with their
/// titles.
pub(crate) fn add_frame(
    drawing: &mut Drawing,
    project: &Project,
    places: &[(Place, String)],
    place: &Place,
) {
    let sheet = project.schematic.sheet(place.sheet);
    let Some((sheet, frame)) = sheet.and_then(|sheet| Some((sheet, sheet.frame?))) else {
        return;
    };
    let paper = frame.area();
    let mut pen = Pen::default();
    pen.frame(paper);
    let number = places.iter().position(|(known, _)| known == place);
    let number = number.unwrap_or_default();
    let title = places.get(number).map_or(sheet.title(), |(_, title)| title);
    let rows = rows(project, sheet, title, (number + 1, places.len().max(1)));
    pen.title_block(inside(paper), &project.schematic.heading.notes, &rows);
    drawing.paper = Some(paper);
    drawing.items.splice(0..0, pen.items);
}

/// A cell of the title block.
struct Cell {
    /// What is said in it.
    name: &'static str,
    text: String,
    /// How many hundredths of the row it takes.
    share: i64,
}

/// Cells beside each other.
struct Row {
    height: i64,
    /// The height of what is written.
    size: i64,
    cells: Vec<Cell>,
}

/// The rows of the title block from the lowest one up. `place` is which of how
/// many sheets it is.
fn rows(project: &Project, sheet: &Sheet, title: &str, place: (usize, usize)) -> Vec<Row> {
    let heading = &project.schematic.heading;
    let cell = |name, text: &str, share| Cell {
        name,
        // It is one line, whatever is in it.
        text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        share,
    };
    let row = |cells| Row {
        height: 8 * MM,
        size: 2 * MM,
        cells,
    };
    let paper = sheet.frame.map(|frame| frame.paper_name());
    let of = format!("{} of {}", place.0, place.1);
    let shown = match heading.title.trim() {
        "" => &project.name,
        title => title,
    };
    let mut rows = vec![
        row(vec![
            cell("Date", &heading.date, 30),
            cell("Revision", &heading.revision, 20),
            cell("Paper", &paper.unwrap_or_default(), 30),
            cell("Page", &of, 20),
        ]),
        row(vec![
            cell("Sheet", title, 50),
            cell("File", &sheet.file, 50),
        ]),
        Row {
            height: 11 * MM,
            size: 4 * MM,
            cells: vec![cell("Title", shown, 100)],
        },
    ];
    if !heading.company.trim().is_empty() {
        rows.push(row(vec![cell("Company", &heading.company, 100)]));
    }
    rows
}

#[derive(Default)]
struct Pen {
    items: Vec<Item>,
}

impl Pen {
    fn put(&mut self, figure: Figure) {
        self.items.push(Item {
            id: None,
            pin: None,
            layer: Layer::Frame,
            width: 0,
            figure,
        });
    }

    fn line(&mut self, from: Point, to: Point) {
        self.put(Figure::Line { from, to });
    }

    fn rectangle(&mut self, area: Area) {
        let Area { from, to } = area;
        self.put(Figure::Path {
            points: vec![from, at(to.x, from.y), to, at(from.x, to.y)],
            closed: true,
            filled: false,
        });
    }

    fn text(&mut self, at: Point, text: &str, size: i64, anchor: Anchor) {
        self.put(Figure::Text {
            at,
            text: text.to_string(),
            size,
            anchor,
            turn: 0,
        });
    }

    /// Two lines around the paper with numbers and letters between them, by
    /// which one tells another where to look.
    fn frame(&mut self, paper: Area) {
        let (outer, inner) = (shrunk(paper, MARGIN), inside(paper));
        self.rectangle(outer);
        self.rectangle(inner);
        // The letters stand on a line that is a bit under their middle.
        let low = SMALL * 36 / 100;
        let middle = BORDER / 2;

        let ends = zones(inner.from.x, inner.to.x);
        for (number, zone) in ends.windows(2).enumerate() {
            let x = zone[0].midpoint(zone[1]);
            let name = (number + 1).to_string();
            for y in [outer.from.y + middle, inner.to.y + middle] {
                self.text(at(x, y + low), &name, SMALL, Anchor::Middle);
            }
        }
        for &x in ends.iter().skip(1).rev().skip(1) {
            self.line(at(x, outer.from.y), at(x, inner.from.y));
            self.line(at(x, inner.to.y), at(x, outer.to.y));
        }
        let ends = zones(inner.from.y, inner.to.y);
        for (number, zone) in ends.windows(2).enumerate() {
            let y = zone[0].midpoint(zone[1]);
            let name = letters(number);
            for x in [outer.from.x + middle, inner.to.x + middle] {
                self.text(at(x, y + low), &name, SMALL, Anchor::Middle);
            }
        }
        for &y in ends.iter().skip(1).rev().skip(1) {
            self.line(at(outer.from.x, y), at(inner.from.x, y));
            self.line(at(inner.to.x, y), at(outer.to.x, y));
        }
    }

    /// Draws the rows from the bottom up in the lower right corner of `room`,
    /// and over them the notes, as many as there is room for.
    fn title_block(&mut self, room: Area, notes: &[String], rows: &[Row]) {
        let right = room.to.x;
        let left = room.from.x.max(right - WIDTH);
        let width = right - left;
        let mut bottom = room.to.y;
        for row in rows {
            let top = bottom - row.height;
            if top < room.from.y {
                break;
            }
            self.line(at(left, top), at(right, top));
            let mut share = 0;
            for cell in &row.cells {
                let from = left + width * share / 100;
                share += cell.share;
                let to = left + width * share / 100;
                if from > left {
                    self.line(at(from, top), at(from, bottom));
                }
                let over = at(from + GAP, top + GAP + SMALL * 3 / 4);
                self.text(over, cell.name, SMALL, Anchor::Start);
                self.fitted(at(from + GAP, bottom - GAP), &cell.text, row.size, to);
            }
            bottom = top;
        }
        let fits = ((bottom - room.from.y - GAP) / NOTE).max(0);
        let count = notes.len().min(fits as usize);
        if count > 0 {
            let top = bottom - NOTE * count as i64 - GAP;
            self.line(at(left, top), at(right, top));
            for (number, note) in notes.iter().take(count).enumerate() {
                let y = top + NOTE * (number as i64 + 1);
                self.fitted(at(left + GAP, y), note, 2 * MM, right);
            }
            bottom = top;
        }
        self.line(at(left, bottom), at(left, room.to.y));
    }

    /// A text that starts at a point, smaller if it would come near `right`.
    fn fitted(&mut self, at: Point, text: &str, size: i64, right: i64) {
        let (wide, room) = (text_width(text, size), right - GAP - at.x);
        let size = match wide > room {
            true => (i128::from(size) * i128::from(room) / i128::from(wide)) as i64,
            false => size,
        };
        if !text.is_empty() && size > 0 {
            self.text(at, text, size, Anchor::Start);
        }
    }
}

/// Where the zones of a side begin and end. They are all as long.
fn zones(from: i64, to: i64) -> Vec<i64> {
    let count = ((to - from + ZONE / 2) / ZONE).max(1);
    let ends = (0..=count).map(|number| from + (to - from) * number / count);
    ends.collect()
}

/// `A` to `Z`, then `AA` and so on.
fn letters(mut number: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (number % 26) as u8));
        match number / 26 {
            0 => return name,
            more => number = more - 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_go_on_after_the_last_one() {
        assert_eq!([0, 25, 26, 52].map(letters), ["A", "Z", "AA", "BA"]);
    }

    #[test]
    fn zones_are_about_as_long_as_wished() {
        assert_eq!(zones(0, 273 * MM).len(), 6);
        assert_eq!(zones(5, 25), [5, 25]);
    }
}
