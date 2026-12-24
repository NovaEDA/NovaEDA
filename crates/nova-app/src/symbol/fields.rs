//! The values of a symbol, or of one of its shapes, as they are typed.

use nova_core::units::{format_mm, parse_length, parse_mm};
use nova_core::{
    Direction, Entry, Link, LinkKind, Order, Pin, PinKind, Point, Shape, SymbolInfo, SymbolLibrary,
};
use nova_parser::parser::sym_parser::serialize_sym;
use nova_schematic::SymbolEditor;

use crate::language::Texts;

/// The texts of the panel on the right while they are being edited.
#[derive(Debug, Default)]
pub(super) struct Fields {
    /// The state of the symbol they were read from, and the shape they are of
    /// if they are not of the symbol itself.
    of: Option<(u64, Option<usize>)>,
    pub form: Form,
    /// Whether something was typed that is not yet in the symbol.
    pub typed: bool,
}

/// The texts of one thing.
#[derive(Debug, Clone)]
pub(super) enum Form {
    Symbol(SymbolForm),
    Pin(PinForm),
    /// The ends of a line or the corners of a box: `x` and `y` of each.
    Ends([String; 4]),
}

#[derive(Debug, Clone, Default)]
pub(super) struct SymbolForm {
    pub prefix: String,
    pub about: String,
    pub footprint: String,
    /// The words to search by, with commas between them.
    pub tags: String,
    pub data_sheet: String,
    pub maker: String,
    pub code: String,
}

#[derive(Debug, Clone)]
pub(super) struct PinForm {
    pub number: String,
    pub name: String,
    pub kind: PinKind,
    pub toward: Direction,
    pub x: String,
    pub y: String,
    pub length: String,
}

impl Default for Form {
    fn default() -> Self {
        Form::Symbol(SymbolForm::default())
    }
}

impl Fields {
    /// Reads the values of a shape, or of the symbol, unless they are here
    /// already.
    pub(super) fn follow(&mut self, editor: &SymbolEditor, shape: Option<usize>) {
        let of = Some((editor.revision(), shape));
        if self.of == of {
            return;
        }
        self.of = of;
        self.typed = false;
        self.form = match shape.and_then(|index| editor.shapes().get(index)) {
            Some(Shape::Pin(pin)) => Form::Pin(PinForm::read(pin)),
            Some(Shape::Box { from, to } | Shape::Stroke { from, to }) => {
                Form::Ends([from.x, from.y, to.x, to.y].map(format_mm))
            }
            None => Form::Symbol(SymbolForm::read(editor.symbol())),
        };
    }

    /// Whether they are of this shape, or with `None` of the symbol.
    pub(super) fn is_of(&self, shape: Option<usize>) -> bool {
        self.of.is_some_and(|(_, of)| of == shape)
    }

    /// Gives up what was typed.
    pub(super) fn forget(&mut self) {
        self.of = None;
        self.typed = false;
    }

    /// Puts what was typed into the symbol.
    pub(super) fn commit(
        &mut self,
        editor: &mut SymbolEditor,
        texts: &Texts,
    ) -> Result<(), String> {
        if !std::mem::take(&mut self.typed) {
            return Ok(());
        }
        // Read again after the change, and if it cannot be made too.
        let Some((revision, shape)) = self.of.take() else {
            return Ok(());
        };
        if revision != editor.revision() {
            return Ok(());
        }
        let changed = match (&self.form, shape) {
            (Form::Symbol(form), _) => return form.write(editor),
            (_, None) => return Ok(()),
            (Form::Pin(form), Some(index)) => (index, Shape::Pin(form.write(texts)?)),
            (Form::Ends(ends), Some(index)) => {
                let point = |x: &str, y: &str| -> Result<Point, String> {
                    Ok(Point {
                        x: length(x, texts)?,
                        y: length(y, texts)?,
                    })
                };
                let [x1, y1, x2, y2] = ends;
                let (from, to) = (point(x1, y1)?, point(x2, y2)?);
                let shape = match editor.shapes().get(index) {
                    Some(Shape::Box { .. }) => Shape::Box { from, to },
                    _ => Shape::Stroke { from, to },
                };
                (index, shape)
            }
        };
        let (index, shape) = changed;
        (editor.set_shape(index, shape)).map_err(|error| error.to_string())
    }
}

/// Reads a length, which is in millimeters if it has no unit.
fn length(text: &str, texts: &Texts) -> Result<i64, String> {
    let text = text.trim();
    let found = parse_length(text).or_else(|| parse_mm(&format!("{text}mm")));
    found.ok_or_else(|| texts.symbol.no_length.replace("{text}", text))
}

/// The text without the space around it, if there is any.
fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The first data sheet of a symbol.
pub(super) fn data_sheet(symbol: &SymbolInfo) -> Option<&Link> {
    let mut links = symbol.links.iter();
    links.find(|link| link.kind == LinkKind::Datasheet)
}

impl SymbolForm {
    fn read(symbol: &SymbolInfo) -> Self {
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        let order = symbol.order.as_ref();
        SymbolForm {
            prefix: text(&symbol.prefix),
            about: text(&symbol.about),
            footprint: text(&symbol.footprint),
            tags: symbol.tags.join(", "),
            data_sheet: data_sheet(symbol).map_or(String::new(), |link| link.target.clone()),
            maker: order.map_or(String::new(), |order| order.maker.clone()),
            code: order.map_or(String::new(), |order| order.code.clone()),
        }
    }

    fn write(&self, editor: &mut SymbolEditor) -> Result<(), String> {
        let mut symbol = editor.symbol().clone();
        symbol.prefix = given(&self.prefix);
        symbol.about = given(&self.about);
        symbol.footprint = given(&self.footprint);
        symbol.tags = self.tags.split(',').filter_map(given).collect();
        // Other links, and what is said about this one, stay.
        let known = (symbol.links.iter()).position(|link| link.kind == LinkKind::Datasheet);
        match (given(&self.data_sheet), known) {
            (Some(target), Some(at)) => symbol.links[at].target = target,
            (Some(target), None) => symbol.links.insert(
                0,
                Link {
                    kind: LinkKind::Datasheet,
                    target,
                    about: None,
                },
            ),
            (None, Some(at)) => {
                symbol.links.remove(at);
            }
            (None, None) => {}
        }
        let (maker, code) = (given(&self.maker), given(&self.code));
        symbol.order = (maker.is_some() || code.is_some()).then(|| Order {
            maker: maker.unwrap_or_default(),
            code: code.unwrap_or_default(),
        });
        // What a file cannot hold is said now, and not when it is saved.
        let library = SymbolLibrary {
            name: symbol.name.clone(),
            entries: vec![Entry::Symbol(symbol.clone())],
        };
        serialize_sym(&library).map_err(|error| error.to_string())?;
        editor.set_properties(symbol);
        Ok(())
    }
}

impl PinForm {
    fn read(pin: &Pin) -> Self {
        PinForm {
            number: pin.number.clone(),
            name: pin.name.clone().unwrap_or_default(),
            kind: pin.kind,
            toward: pin.toward,
            x: format_mm(pin.at.x),
            y: format_mm(pin.at.y),
            length: format_mm(pin.length),
        }
    }

    fn write(&self, texts: &Texts) -> Result<Pin, String> {
        Ok(Pin {
            number: self.number.trim().to_string(),
            kind: self.kind,
            name: given(&self.name),
            at: Point {
                x: length(&self.x, texts)?,
                y: length(&self.y, texts)?,
            },
            length: length(&self.length, texts)?,
            toward: self.toward,
        })
    }
}
