//! Pages for printing: a PDF document around what is drawn on them.
//!
//! A [`Page`] is drawn on with the operators of PDF. Text is in Helvetica,
//! which every reader has built in; letters it lacks, such as Korean ones,
//! become `?`.

use std::fmt::Write;

use crate::text_width;

/// PDF lengths are 72ths of an inch.
pub const POINTS_PER_MM: f64 = 72.0 / 25.4;

/// How many bytes the pages of a document have at most, about.
const MOST_BYTES: usize = 200_000_000;

/// The pages are more than a document holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is too large for one document")]
pub struct TooLarge;

/// A picture that a page can show, also over others.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overlay {
    /// The lowest x and y and the highest ones of what is drawn.
    pub area: [f64; 4],
    /// The operators that draw it.
    pub content: String,
}

/// A page of a document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    /// Its title, which a reader lists if there are several pages.
    pub title: String,
    /// Its width and its height in millimeters.
    pub size: (f64, f64),
    /// The operators that draw it. They have the font `/F1`, the overlays
    /// `/X0`, `/X1` and so on, and `/Film gs`, after which what is drawn is
    /// like a film on what is there: it only makes it darker.
    pub content: String,
    /// The pictures that it shows with `Do`.
    pub overlays: Vec<Overlay>,
}

impl Page {
    /// Writes the title of the page at its bottom right, `margin` millimeters
    /// from the edge.
    pub fn write_title(&mut self, margin: f64) {
        const SIZE: f64 = 9.0;
        let title = readable(&self.title);
        let wide = text_width(&title, 1000) as f64 / 1000.0 * SIZE;
        let x = (self.size.0 - margin) * POINTS_PER_MM - wide;
        let y = margin / 2.0 * POINTS_PER_MM;
        let text = pdf_text(&title);
        // Writing to a string cannot fail.
        let _ = writeln!(
            self.content,
            "0 0 0 rg BT /F1 {SIZE} Tf {x:.2} {y:.2} Td ({text}) Tj ET"
        );
    }

    /// About how many bytes it is in the document.
    fn bytes(&self) -> usize {
        let overlays = self.overlays.iter().map(|overlay| overlay.content.len());
        self.content.len() + overlays.sum::<usize>()
    }
}

/// A PDF document that is being made.
///
/// # Examples
///
/// ```
/// use nova_core::paper::{Document, Page};
///
/// let mut document = Document::default();
/// document.add(Page { size: (297.0, 210.0), ..Page::default() })?;
/// assert!(document.write().starts_with("%PDF-1.4"));
/// # Ok::<(), nova_core::paper::TooLarge>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct Document {
    pages: Vec<Page>,
    bytes: usize,
}

impl Document {
    /// Adds a page after the others.
    ///
    /// # Errors
    ///
    /// Returns [`TooLarge`] if there would be more than about 200 MB.
    pub fn add(&mut self, page: Page) -> Result<(), TooLarge> {
        self.bytes += page.bytes();
        if self.bytes > MOST_BYTES {
            return Err(TooLarge);
        }
        self.pages.push(page);
        Ok(())
    }

    /// The text of the document. It is ASCII if the pages are.
    pub fn write(self) -> String {
        let pages = self.pages;
        // The first objects are for all pages. Then there are for each page
        // itself, its content and its overlays, and at last the list of the
        // titles.
        let mut next = 4;
        let numbers: Vec<usize> = (pages.iter())
            .map(|page| {
                let own = next;
                next += 2 + page.overlays.len();
                own
            })
            .collect();
        let has_titles = pages.len() > 1;
        let outlines = match has_titles {
            true => format!(" /Outlines {next} 0 R /PageMode /UseOutlines"),
            false => String::new(),
        };
        let kids: Vec<String> = numbers.iter().map(|own| format!("{own} 0 R")).collect();

        let mut objects = Objects::new(self.bytes);
        objects.write(&format!("<< /Type /Catalog /Pages 2 0 R{outlines} >>"));
        objects.write(&format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ));
        objects.write(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        );
        for (page, own) in pages.iter().zip(&numbers) {
            objects.write_page(page, *own);
        }
        if has_titles {
            let titles: Vec<&str> = pages.iter().map(|page| page.title.as_str()).collect();
            objects.write_titles(&titles, &numbers, next);
        }
        objects.finish()
    }
}

/// The objects of a document, each with its number, which count from one.
struct Objects {
    pdf: String,
    offsets: Vec<usize>,
}

impl Objects {
    fn new(bytes: usize) -> Self {
        let mut pdf = String::with_capacity(bytes + bytes / 64 + 4096);
        pdf.push_str("%PDF-1.4\n");
        Objects {
            pdf,
            offsets: Vec::new(),
        }
    }

    fn write(&mut self, object: &str) {
        self.offsets.push(self.pdf.len());
        let _ = writeln!(self.pdf, "{} 0 obj\n{object}\nendobj", self.offsets.len());
    }

    /// Operators, with what is said about them.
    fn write_stream(&mut self, about: &str, content: &str) {
        self.offsets.push(self.pdf.len());
        let (number, length) = (self.offsets.len(), content.len());
        let _ = writeln!(
            self.pdf,
            "{number} 0 obj\n<< {about}/Length {length} >>\nstream\n{content}endstream\nendobj"
        );
    }

    fn write_page(&mut self, page: &Page, number: usize) {
        const GROUP: &str = "/Group << /S /Transparency /CS /DeviceRGB";
        let (width, height) = page.size;
        let (width, height) = (width * POINTS_PER_MM, height * POINTS_PER_MM);
        let (mut own, mut group) = (String::new(), String::new());
        if !page.overlays.is_empty() {
            own.push_str(" /ExtGState << /Film << /BM /Multiply >> >> /XObject <<");
            for index in 0..page.overlays.len() {
                let _ = write!(own, " /X{index} {} 0 R", number + 2 + index);
            }
            own.push_str(" >>");
            group = format!(" {GROUP} >>");
        }
        self.write(&format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
             /Resources << /Font << /F1 3 0 R >>{own} >>{group} /Contents {} 0 R >>",
            number + 1
        ));
        self.write_stream("", &page.content);
        for overlay in &page.overlays {
            let [left, low, right, high] = overlay.area;
            let about = format!(
                "/Type /XObject /Subtype /Form /BBox [{left:.4} {low:.4} {right:.4} {high:.4}] \
                 {GROUP} /I true >> "
            );
            self.write_stream(&about, &overlay.content);
        }
    }

    /// The list of the titles, whose first object has this number.
    fn write_titles(&mut self, titles: &[&str], pages: &[usize], number: usize) {
        let title_number = |index: usize| number + 1 + index;
        let last = titles.len() - 1;
        self.write(&format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            title_number(0),
            title_number(last),
            titles.len()
        ));
        for (index, title) in titles.iter().enumerate() {
            let mut links = String::new();
            if index > 0 {
                let _ = write!(links, " /Prev {} 0 R", title_number(index - 1));
            }
            if index < last {
                let _ = write!(links, " /Next {} 0 R", title_number(index + 1));
            }
            // Titles can have every letter.
            let units = title.encode_utf16();
            let title: String = units.map(|unit| format!("{unit:04X}")).collect();
            self.write(&format!(
                "<< /Title <FEFF{title}> /Parent {number} 0 R{links} /Dest [{} 0 R /Fit] >>",
                pages[index]
            ));
        }
    }

    fn finish(self) -> String {
        let Objects { mut pdf, offsets } = self;
        let start = pdf.len();
        let count = offsets.len() + 1;
        let _ = writeln!(pdf, "xref\n0 {count}\n0000000000 65535 f ");
        for offset in offsets {
            let _ = writeln!(pdf, "{offset:010} 00000 n ");
        }
        let _ = write!(
            pdf,
            "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
        );
        pdf
    }
}

/// The text with what the font of a document lacks written another way.
///
/// # Examples
///
/// ```
/// assert_eq!(nova_core::paper::readable("4.7 k\u{3a9}"), "4.7 kOhm");
/// ```
pub fn readable(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\u{3a9}' | '\u{2126}' => "Ohm".to_string(),
            '\u{3bc}' => "\u{b5}".to_string(),
            ' '..='~' | '\u{a0}'..='\u{ff}' => character.to_string(),
            _ => "?".to_string(),
        })
        .collect()
}

/// Text that is [`readable`] as the inside of a string of a PDF document.
///
/// # Examples
///
/// ```
/// assert_eq!(nova_core::paper::pdf_text("1 \u{b5}F (X7R)"), "1 \\265F \\(X7R\\)");
/// ```
pub fn pdf_text(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '(' | ')' | '\\' => {
                encoded.push('\\');
                encoded.push(character);
            }
            ' '..='~' => encoded.push(character),
            _ => {
                let _ = write!(encoded, "\\{:03o}", u32::from(character));
            }
        }
    }
    encoded
}

/// Text as SVG has it between and inside of its tags.
///
/// # Examples
///
/// ```
/// assert_eq!(nova_core::paper::svg_text("R&D <1>"), "R&amp;D &lt;1&gt;");
/// ```
pub fn svg_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            // XML has no way to hold most control characters.
            _ if character.is_control() => escaped.push('?'),
            _ => escaped.push(character),
        }
    }
    escaped
}
