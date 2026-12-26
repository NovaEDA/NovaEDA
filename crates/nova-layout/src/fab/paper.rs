//! The board as a drawing for people: an SVG picture, or a PDF document for
//! printing. Both show what the files for the factory have in them.

use std::borrow::Cow;
use std::fmt::{self, Write};

use nova_core::paper::{Document, POINTS_PER_MM, Page, TooLarge, svg_text};
use nova_core::{Area, Layer, Plane, Point, Side};

use super::levels::is_there;
use super::picture::{closed, drawn};
use super::{Fabrication, Form, Picture, Sheet, decimal, layer_number, side_name};
use crate::Place;
use crate::draw::THIN;
use crate::shape::grown;

/// The empty border around an SVG picture.
const BORDER: i64 = 1_000_000;

/// The empty border of a page, in millimeters.
const MARGIN: f64 = 10.0;

/// The width and the height of the pages from A4 to A0, in millimeters.
const PAGES: [(f64, f64); 5] = [
    (210.0, 297.0),
    (297.0, 420.0),
    (420.0, 594.0),
    (594.0, 841.0),
    (841.0, 1189.0),
];

/// How long a side of a page can be, in millimeters. Readers take no more.
const LONGEST: f64 = 5_080.0;

/// How far straight lines are from what is round, in nanometers.
const ERROR: f64 = 1_000.0;

/// The colors of the layers inside of a board, which are used again after the
/// last one.
const INNER: [[u8; 3]; 8] = [
    [0x4f, 0xa8, 0x4f],
    [0xce, 0x7d, 0x2c],
    [0x2f, 0xa6, 0xa6],
    [0xdb, 0x62, 0x8b],
    [0x85, 0x82, 0xb0],
    [0x28, 0x90, 0x72],
    [0x9a, 0x6f, 0xd6],
    [0x9a, 0xa2, 0x30],
];

const BLACK: [u8; 3] = [0; 3];
const WHITE: [u8; 3] = [0xff; 3];

/// What can be shown of a board on paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Overlay {
    /// A picture that the board is made from. Copper is shown with its holes,
    /// and the edge with those that have no copper inside.
    Sheet(Sheet),
    /// What is only drawn for the reader.
    Notes,
}

impl Overlay {
    /// The side of the board that it is on, if it is on one.
    pub fn side(self) -> Option<Side> {
        match self {
            Overlay::Sheet(Sheet::Copper(layer)) => layer.side(),
            Overlay::Sheet(Sheet::Mask(side) | Sheet::Paste(side) | Sheet::Ink(side)) => Some(side),
            Overlay::Sheet(Sheet::Edge) | Overlay::Notes => None,
        }
    }

    /// Whether it goes with all others and has no page of its own.
    fn is_edge(self) -> bool {
        self == Overlay::Sheet(Sheet::Edge)
    }

    /// Its color. What covers much of the board is lighter if there are others
    /// with it, so that all of them can be told apart.
    fn color(self, has_others: bool) -> [u8; 3] {
        let color = self.own_color();
        let is_wide = matches!(
            self,
            Overlay::Sheet(Sheet::Copper(_) | Sheet::Mask(_) | Sheet::Paste(_))
        );
        match has_others && is_wide {
            true => color.map(|part| 0xff - (0xff - part) / 5 * 2),
            false => color,
        }
    }

    fn own_color(self) -> [u8; 3] {
        match self {
            Overlay::Sheet(Sheet::Copper(Layer::Top)) => [0xc8, 0x34, 0x34],
            Overlay::Sheet(Sheet::Copper(Layer::Bottom)) => [0x4d, 0x7f, 0xc4],
            Overlay::Sheet(Sheet::Copper(Layer::Inner(number))) => {
                INNER[usize::from(number).saturating_sub(1) % INNER.len()]
            }
            Overlay::Sheet(Sheet::Mask(Side::Top)) => [0xc7, 0x8f, 0xdc],
            Overlay::Sheet(Sheet::Mask(Side::Bottom)) => [0x7c, 0xc4, 0xba],
            Overlay::Sheet(Sheet::Paste(Side::Top)) => [0x9c, 0x94, 0x8c],
            Overlay::Sheet(Sheet::Paste(Side::Bottom)) => [0x8c, 0x98, 0xa4],
            Overlay::Sheet(Sheet::Ink(Side::Top)) => [0x3c, 0x3c, 0x3c],
            Overlay::Sheet(Sheet::Ink(Side::Bottom)) => [0x7a, 0x54, 0x7e],
            Overlay::Sheet(Sheet::Edge) => BLACK,
            Overlay::Notes => [0x2f, 0x7d, 0x5b],
        }
    }
}

/// What is on each page of a document: all together, or each for itself. The
/// outline is on every page, and has one of its own only if it is alone.
///
/// # Examples
///
/// ```
/// use nova_core::Side;
/// use nova_layout::fab::{Overlay, Sheet, on_pages};
///
/// let edge = Overlay::Sheet(Sheet::Edge);
/// let print = Overlay::Sheet(Sheet::Ink(Side::Top));
/// let pages = on_pages(&[print, edge, Overlay::Notes], false);
/// assert_eq!(pages, [[print, edge], [Overlay::Notes, edge]]);
/// ```
pub fn on_pages(overlays: &[Overlay], is_together: bool) -> Vec<Vec<Overlay>> {
    let own = overlays.iter().copied().filter(|own| !own.is_edge());
    let own: Vec<Overlay> = own.collect();
    if is_together || own.is_empty() {
        return vec![overlays.to_vec()];
    }
    let edge = overlays.iter().copied().find(|own| own.is_edge());
    let pages = own.into_iter().map(|own| [own].into_iter().chain(edge));
    pages.map(Iterator::collect).collect()
}

impl fmt::Display for Overlay {
    /// Writes it as the names of the files do, such as `copper-top`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Overlay::Sheet(Sheet::Copper(layer)) => write!(f, "copper-{layer}"),
            Overlay::Sheet(Sheet::Mask(side)) => write!(f, "mask-{}", side_name(*side)),
            Overlay::Sheet(Sheet::Paste(side)) => write!(f, "paste-{}", side_name(*side)),
            Overlay::Sheet(Sheet::Ink(side)) => write!(f, "print-{}", side_name(*side)),
            Overlay::Sheet(Sheet::Edge) => f.write_str("outline"),
            Overlay::Notes => f.write_str("notes"),
        }
    }
}

/// Which pictures of the board are seen as from the back, where what is
/// printed on that side can be read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mirror {
    /// None. All are as seen from the front, and lie on each other.
    #[default]
    None,
    /// Those with something on the back and nothing on the front.
    Back,
    /// All of them.
    All,
}

impl Mirror {
    fn is_for(self, overlays: &[Overlay]) -> bool {
        let is_on = |side| overlays.iter().any(|own| own.side() == Some(side));
        match self {
            Mirror::None => false,
            Mirror::Back => is_on(Side::Bottom) && !is_on(Side::Top),
            Mirror::All => true,
        }
    }
}

/// How large a board is on paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scale {
    /// So many times as large as it is. The page is as large as that needs, A4
    /// or more.
    Times(f64),
    /// As large as A4 has room for.
    Fit,
}

/// How a board is shown on paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    /// Which pictures are seen from the back.
    pub mirror: Mirror,
    /// Whether all is black, as it is for making a board at home.
    pub is_black: bool,
    /// How large it is on a page.
    pub scale: Scale,
}

impl Default for Paper {
    /// In colors, from the front and in its true size.
    fn default() -> Self {
        Paper {
            mirror: Mirror::None,
            is_black: false,
            scale: Scale::Times(1.0),
        }
    }
}

impl Fabrication<'_> {
    /// What can be shown of the board, in the order in which a factory lists
    /// it, and whether there is something in it.
    pub fn overlays(&self) -> Vec<(Overlay, bool)> {
        let sheets = self.pictures.iter().map(|picture| {
            let is_any = picture.pieces.iter().any(|piece| is_there(&piece.form));
            (Overlay::Sheet(picture.sheet), is_any)
        });
        let notes = (Overlay::Notes, !self.noted().is_empty());
        sheets.chain([notes]).collect()
    }

    /// The board as an SVG picture in its true size. Each of the overlays is a
    /// group with its name, like a film that lies on the others.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Project;
    /// use nova_layout::fab::{Fabrication, Paper};
    ///
    /// let project = Project::default();
    /// let fab = Fabrication::new(&project);
    /// assert!(fab.svg(&[], &Paper::default()).starts_with("<svg "));
    /// ```
    pub fn svg(&self, overlays: &[Overlay], paper: &Paper) -> String {
        let area = grown(self.shown_area(overlays), BORDER);
        let (low, high) = (area.from, area.to);
        let [left, top, width, height] = [
            low.x,
            low.y,
            high.x.saturating_sub(low.x),
            high.y.saturating_sub(low.y),
        ]
        .map(millimeters);
        let title = svg_text(&self.project.name);
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}mm\" height=\"{height}mm\" \
             viewBox=\"{left} {top} {width} {height}\">\n\
             <title>{title}</title>\n\
             <rect x=\"{left}\" y=\"{top}\" width=\"{width}\" height=\"{height}\" fill=\"#ffffff\"/>\n"
        );
        let turned = match paper.mirror.is_for(overlays) {
            // Writing to a string cannot fail.
            true => {
                let sum = millimeters(low.x.saturating_add(high.x));
                format!(" transform=\"matrix(-1 0 0 1 {sum} 0)\"")
            }
            false => String::new(),
        };
        let _ = writeln!(
            svg,
            "<g{turned} stroke-width=\"0\" stroke-linecap=\"round\" stroke-linejoin=\"round\">"
        );
        let ordered = self.ordered(overlays);
        let has_others = !is_one(&ordered);
        for overlay in ordered {
            let mut pen = SvgPen {
                svg: &mut svg,
                last: None,
            };
            let _ = writeln!(
                pen.svg,
                "<g id=\"{overlay}\" style=\"mix-blend-mode:multiply\">"
            );
            self.draw(overlay, color_of(overlay, has_others, paper), &mut pen);
            pen.end();
            svg.push_str("</g>\n");
        }
        svg.push_str("</g>\n</svg>\n");
        svg
    }

    /// The board as a PDF document with these pages, each with its title and
    /// what is shown on it. The board is at the same place on all of them.
    ///
    /// # Errors
    ///
    /// Returns [`TooLarge`] if there would be more than about 200 MB.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Project;
    /// use nova_layout::fab::{Fabrication, Paper};
    ///
    /// let project = Project::default();
    /// let fab = Fabrication::new(&project);
    /// let page = ("Empty".to_string(), Vec::new());
    /// let pdf = fab.pdf(&[page], &Paper::default())?;
    /// assert!(pdf.starts_with("%PDF-1.4"));
    /// # Ok::<(), nova_core::paper::TooLarge>(())
    /// ```
    pub fn pdf(&self, pages: &[(String, Vec<Overlay>)], paper: &Paper) -> Result<String, TooLarge> {
        let all: Vec<Overlay> = pages.iter().flat_map(|(_, own)| own).copied().collect();
        let area = self.shown_area(&all);
        let frame = Frame::new(area, paper.scale);
        let mut document = Document::default();
        for (title, overlays) in pages {
            let mut page = Page {
                title: format!("{title}, {}", ratio(frame.scale)),
                size: frame.size,
                content: frame.matrix(paper.mirror.is_for(overlays)),
                overlays: Vec::new(),
            };
            let overlays = self.ordered(overlays);
            let has_others = !is_one(&overlays);
            for overlay in overlays {
                let mut pen = PdfPen::default();
                self.draw(overlay, color_of(overlay, has_others, paper), &mut pen);
                if !has_others {
                    page.content.push_str(&pen.content);
                    continue;
                }
                let index = page.overlays.len();
                let _ = writeln!(page.content, "/Film gs /X{index} Do");
                page.overlays.push(nova_core::paper::Overlay {
                    area: [area.from.x, area.from.y, area.to.x, area.to.y]
                        .map(|length| length as f64 / 1e6),
                    content: pen.content,
                });
            }
            page.content.push_str("Q\n");
            page.write_title(MARGIN);
            document.add(page)?;
        }
        Ok(document.write())
    }

    /// The overlays from the lowest to the highest, each once.
    fn ordered(&self, overlays: &[Overlay]) -> Vec<Overlay> {
        let height = |overlay: &Overlay| match overlay {
            Overlay::Sheet(Sheet::Paste(Side::Bottom)) => 0,
            Overlay::Sheet(Sheet::Ink(Side::Bottom)) => 1,
            Overlay::Sheet(Sheet::Mask(Side::Bottom)) => 2,
            Overlay::Sheet(Sheet::Copper(layer)) => {
                3 + self.layers - layer_number(*layer, self.layers).min(self.layers)
            }
            Overlay::Sheet(Sheet::Mask(Side::Top)) => self.layers + 4,
            Overlay::Sheet(Sheet::Ink(Side::Top)) => self.layers + 5,
            Overlay::Sheet(Sheet::Paste(Side::Top)) => self.layers + 6,
            Overlay::Notes => self.layers + 7,
            Overlay::Sheet(Sheet::Edge) => self.layers + 8,
        };
        let mut overlays = overlays.to_vec();
        overlays.sort_by_key(|overlay| (height(overlay), *overlay));
        overlays.dedup();
        overlays
    }

    /// What is only drawn for the reader.
    fn noted(&self) -> Vec<Form> {
        let board = &self.project.board;
        let drawings = board.drawings.values();
        let drawings = drawings.filter(|own| own.plane == Plane::Note);
        let mut inks: Vec<_> = drawings.map(|own| Cow::Borrowed(&own.ink)).collect();
        let dimensions = board.dimensions.values();
        for dimension in dimensions.filter(|own| own.plane == Plane::Note) {
            inks.extend(dimension.inks().into_iter().map(Cow::Owned));
        }
        (inks.iter())
            .flat_map(|ink| drawn(ink, &Place::LIBRARY, Side::Top))
            .collect()
    }

    /// The rectangle around the board and all that it is made from, and around
    /// the notes if they are shown. It is the same for all layers, so that
    /// pictures of them fit on each other.
    fn shown_area(&self, overlays: &[Overlay]) -> Area {
        let pieces = self.pictures.iter().flat_map(|picture| &picture.pieces);
        let pieces = pieces.filter(|piece| !piece.is_clear && is_there(&piece.form));
        let mut areas: Vec<Area> = pieces.filter_map(|piece| piece.form.area()).collect();
        if overlays.contains(&Overlay::Notes) {
            areas.extend(self.noted().iter().filter_map(Form::area));
        }
        let bores = self.drillings.iter().flat_map(|drilling| &drilling.bores);
        areas.extend(bores.map(|bore| grown(bore.blob.area(), THIN)));
        Area::around(areas.iter().flat_map(|area| [area.from, area.to])).unwrap_or(Area {
            from: Point::default(),
            to: Point::default(),
        })
    }

    fn picture(&self, sheet: Sheet) -> Option<&Picture> {
        self.pictures.iter().find(|picture| picture.sheet == sheet)
    }

    fn draw(&self, overlay: Overlay, color: [u8; 3], pen: &mut impl Pen) {
        pen.take(color);
        let Overlay::Sheet(sheet) = overlay else {
            for form in &self.noted() {
                draw_form(form, pen);
            }
            return;
        };
        let mut is_clear = false;
        for piece in self.picture(sheet).into_iter().flat_map(|own| &own.pieces) {
            if piece.is_clear != is_clear {
                is_clear = piece.is_clear;
                pen.take(if is_clear { WHITE } else { color });
            }
            draw_form(&piece.form, pen);
        }
        match sheet {
            Sheet::Copper(layer) => {
                pen.take(WHITE);
                let number = layer_number(layer, self.layers);
                let through = self.drillings.iter();
                let through = through.filter(|own| (own.from..=own.to).contains(&number));
                for bore in through.flat_map(|drilling| &drilling.bores) {
                    draw_form(&Form::Flash(bore.blob.clone()), pen);
                }
            }
            Sheet::Edge => {
                let bare = self.drillings.iter().filter(|own| !own.is_plated);
                for bore in bare.flat_map(|drilling| &drilling.bores) {
                    for line in bore.blob.outlines(ERROR, false) {
                        pen.line(&closed(line), 2 * THIN);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether no more than one of them is shown, beside the edge.
fn is_one(overlays: &[Overlay]) -> bool {
    overlays.iter().filter(|own| !own.is_edge()).count() < 2
}

fn color_of(overlay: Overlay, has_others: bool, paper: &Paper) -> [u8; 3] {
    match paper.is_black {
        true => BLACK,
        false => overlay.color(has_others),
    }
}

/// How the lines that something is inside of are to be understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// All that they go around is inside.
    All,
    /// The first goes around it, and the others around its holes.
    Holes,
}

/// What draws with a color, which stays until another is taken.
trait Pen {
    fn take(&mut self, color: [u8; 3]);

    /// Draws a round dot.
    fn dot(&mut self, at: Point, width: i64);

    /// Draws from point to point, with round ends and corners.
    fn line(&mut self, points: &[Point], width: i64);

    /// Fills what is inside of closed lines, and draws along them if the width
    /// is not zero.
    fn fill<'a>(&mut self, lines: impl Iterator<Item = &'a [Point]>, width: i64, rule: Rule);
}

fn draw_form(form: &Form, pen: &mut impl Pen) {
    if !is_there(form) {
        return;
    }
    match form {
        Form::Flash(blob) => match blob.core.as_slice() {
            [at] => pen.dot(*at, 2 * blob.radius),
            [from, to] => draw_line(&[*from, *to], 2 * blob.radius, pen),
            core => pen.fill([core].into_iter(), 2 * blob.radius, Rule::All),
        },
        Form::Line { points, width } => draw_line(points, *width, pen),
        Form::Area(island) => {
            let lines = island.lines().map(Vec::as_slice);
            pen.fill(lines, 0, Rule::Holes);
        }
        Form::Around { contour, width } => draw_line(&closed(contour.points()), *width, pen),
    }
}

fn draw_line(points: &[Point], width: i64, pen: &mut impl Pen) {
    match points {
        [] => {}
        // Not all readers show a line that goes nowhere.
        [first, rest @ ..] if rest.iter().all(|point| point == first) => pen.dot(*first, width),
        points => pen.line(points, width),
    }
}

/// A length in millimeters without its unit, as exact as paper can be.
fn millimeters(length: i64) -> String {
    decimal(length.saturating_add(50).div_euclid(100) * 100, 0)
}

struct SvgPen<'s> {
    svg: &'s mut String,
    /// The color of the group that is open.
    last: Option<[u8; 3]>,
}

impl SvgPen<'_> {
    fn way(&mut self, points: &[Point]) {
        for (at, point) in points.iter().enumerate() {
            let start = match at {
                0 => "M",
                1 => "L",
                _ => " ",
            };
            let (x, y) = (millimeters(point.x), millimeters(point.y));
            let _ = write!(self.svg, "{start}{x} {y}");
        }
    }

    fn end(&mut self) {
        if self.last.take().is_some() {
            self.svg.push_str("</g>\n");
        }
    }
}

impl Pen for SvgPen<'_> {
    fn take(&mut self, color: [u8; 3]) {
        if self.last != Some(color) {
            self.end();
            self.last = Some(color);
            let [red, green, blue] = color;
            let color = format!("#{red:02x}{green:02x}{blue:02x}");
            let _ = writeln!(self.svg, "<g fill=\"{color}\" stroke=\"{color}\">");
        }
    }

    fn dot(&mut self, at: Point, width: i64) {
        let (x, y, r) = (millimeters(at.x), millimeters(at.y), millimeters(width / 2));
        let _ = writeln!(self.svg, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\"/>");
    }

    fn line(&mut self, points: &[Point], width: i64) {
        self.svg.push_str("<path d=\"");
        self.way(points);
        let wide = millimeters(width);
        let _ = writeln!(self.svg, "\" fill=\"none\" stroke-width=\"{wide}\"/>");
    }

    fn fill<'a>(&mut self, lines: impl Iterator<Item = &'a [Point]>, width: i64, rule: Rule) {
        self.svg.push_str("<path d=\"");
        for line in lines {
            self.way(line);
            self.svg.push('Z');
        }
        self.svg.push('"');
        if rule == Rule::Holes {
            self.svg.push_str(" fill-rule=\"evenodd\"");
        }
        if width > 0 {
            let _ = write!(self.svg, " stroke-width=\"{}\"", millimeters(width));
        }
        self.svg.push_str("/>\n");
    }
}

#[derive(Default)]
struct PdfPen {
    content: String,
    /// The width that lines have.
    width: Option<i64>,
}

impl PdfPen {
    fn way(&mut self, points: &[Point]) {
        for (at, point) in points.iter().enumerate() {
            let operator = if at == 0 { "m" } else { "l" };
            let (x, y) = (millimeters(point.x), millimeters(point.y));
            let _ = writeln!(self.content, "{x} {y} {operator}");
        }
    }

    fn widen(&mut self, width: i64) {
        if self.width != Some(width) {
            self.width = Some(width);
            let _ = writeln!(self.content, "{} w", millimeters(width));
        }
    }
}

impl Pen for PdfPen {
    fn take(&mut self, color: [u8; 3]) {
        let [red, green, blue] = color.map(|part| f64::from(part) / 255.0);
        let _ = writeln!(
            self.content,
            "{red:.3} {green:.3} {blue:.3} RG {red:.3} {green:.3} {blue:.3} rg"
        );
    }

    fn dot(&mut self, at: Point, width: i64) {
        // A line without a length and with round ends.
        self.widen(width);
        let (x, y) = (millimeters(at.x), millimeters(at.y));
        let _ = writeln!(self.content, "{x} {y} m {x} {y} l S");
    }

    fn line(&mut self, points: &[Point], width: i64) {
        self.widen(width);
        self.way(points);
        self.content.push_str("S\n");
    }

    fn fill<'a>(&mut self, lines: impl Iterator<Item = &'a [Point]>, width: i64, rule: Rule) {
        if width > 0 {
            self.widen(width);
        }
        for line in lines {
            self.way(line);
            self.content.push_str("h\n");
        }
        self.content.push_str(match (width > 0, rule) {
            (false, Rule::All) => "f\n",
            (false, Rule::Holes) => "f*\n",
            (true, Rule::All) => "B\n",
            (true, Rule::Holes) => "B*\n",
        });
    }
}

/// Where the board is on its pages.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    /// The width and the height of a page in millimeters.
    size: (f64, f64),
    /// How much larger the board is there.
    scale: f64,
    /// The middle of what is shown, in millimeters.
    middle: (f64, f64),
}

impl Frame {
    fn new(area: Area, scale: Scale) -> Self {
        let mm = |length: i64| length as f64 / 1e6;
        let (left, top) = (mm(area.from.x), mm(area.from.y));
        let (right, bottom) = (mm(area.to.x), mm(area.to.y));
        let (width, height) = (right - left, bottom - top);
        // The page lies on its side if the board is wider than it is high.
        let turned = |(short, long): (f64, f64)| match width > height {
            true => (long, short),
            false => (short, long),
        };
        let room = |(wide, high): (f64, f64)| {
            let (wide, high) = (wide - 2.0 * MARGIN, high - 2.0 * MARGIN);
            (wide / width).min(high / height)
        };
        let least = turned(PAGES[0]);
        let (size, scale) = match scale {
            // Nothing is as large as one likes.
            Scale::Fit if width <= 0.0 && height <= 0.0 => (least, 1.0),
            Scale::Fit => (least, room(least)),
            Scale::Times(times) => {
                let mut pages = PAGES.into_iter().map(turned);
                let own = |length: f64| (length * times + 2.0 * MARGIN).min(LONGEST);
                let size = pages.find(|size| room(*size) >= times);
                let size = size.unwrap_or_else(|| (own(width), own(height)));
                (size, times.min(room(size)))
            }
        };
        Frame {
            size,
            scale,
            middle: ((left + right) / 2.0, (top + bottom) / 2.0),
        }
    }

    /// The operators after which things are drawn in millimeters on the board,
    /// with round pens.
    fn matrix(&self, is_mirrored: bool) -> String {
        let up = self.scale * POINTS_PER_MM;
        let right = if is_mirrored { -up } else { up };
        let x = self.size.0 / 2.0 * POINTS_PER_MM - self.middle.0 * right;
        let y = self.size.1 / 2.0 * POINTS_PER_MM + self.middle.1 * up;
        // The y of a page grows upward.
        format!("q {right:.6} 0 0 -{up:.6} {x:.4} {y:.4} cm 1 J 1 j\n")
    }
}

/// How much larger something is on paper, such as `2:1`.
fn ratio(scale: f64) -> String {
    let number = |number: f64| {
        let text = format!("{number:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match scale < 1.0 {
        true => format!("1:{}", number(1.0 / scale)),
        false => format!("{}:1", number(scale)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: i64, height: i64) -> Area {
        let from = Point { x: 0, y: 0 };
        let to = Point {
            x: width * 1_000_000,
            y: height * 1_000_000,
        };
        Area { from, to }
    }

    #[test]
    fn pages_are_as_large_as_the_board_needs() {
        let page = |width, height, scale| {
            let frame = Frame::new(area(width, height), scale);
            (frame.size, frame.scale)
        };
        let once = Scale::Times(1.0);
        assert_eq!(page(50, 40, once), ((297.0, 210.0), 1.0));
        assert_eq!(page(40, 50, once), ((210.0, 297.0), 1.0));
        assert_eq!(page(277, 190, once), ((297.0, 210.0), 1.0));
        assert_eq!(page(278, 190, once), ((420.0, 297.0), 1.0));
        assert_eq!(page(100, 80, Scale::Times(3.0)), ((420.0, 297.0), 3.0));
        // Larger than any page, and than what readers take.
        assert_eq!(page(2000, 100, once), ((2020.0, 120.0), 1.0));
        let (size, scale) = page(6000, 100, once);
        assert_eq!(size, (5080.0, 120.0));
        assert!((scale - 5060.0 / 6000.0).abs() < 1e-9, "{scale}");
        assert_eq!(page(10, 19, Scale::Fit), ((210.0, 297.0), 277.0 / 19.0));
        assert_eq!(page(0, 0, Scale::Fit), ((210.0, 297.0), 1.0));
        assert_eq!(page(0, 0, once), ((210.0, 297.0), 1.0));
    }

    #[test]
    fn a_ratio_is_said_in_few_places() {
        assert_eq!(ratio(1.0), "1:1");
        assert_eq!(ratio(2.5), "2.5:1");
        assert_eq!(ratio(0.5), "1:2");
        assert_eq!(ratio(13.8499), "13.85:1");
        assert_eq!(ratio(100.0), "100:1");
    }

    #[test]
    fn lengths_are_rounded_to_what_paper_shows() {
        assert_eq!(millimeters(1_234_549), "1.2345");
        assert_eq!(millimeters(-1_234_551), "-1.2346");
        assert_eq!(millimeters(-49), "0");
        assert_eq!(millimeters(100_000_000), "100");
    }
}
