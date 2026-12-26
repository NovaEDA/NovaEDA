//! What is typed in the panel beside the symbol.

use nova_core::{Direction, Entry, Link, LinkKind, Order, Pin, Shape, SymbolInfo, SymbolLibrary};
use nova_parser::parser::sym_parser::serialize_sym;
use nova_schematic::SymbolEditor;

use crate::details::{PIN_KINDS, type_name};
use crate::language::Texts;
use crate::panels::{Reader, Rows, Values};
use crate::spice;

pub(super) const DIRECTIONS: [Direction; 4] = [
    Direction::Right,
    Direction::Left,
    Direction::Up,
    Direction::Down,
];

/// The values of a shape, or of the symbol and the unit that is drawn.
pub(super) fn rows_of(editor: &SymbolEditor, shape: Option<usize>, texts: &Texts) -> Rows {
    if let Some(shape) = shape.and_then(|index| editor.shapes().get(index)) {
        return rows_of_shape(shape, texts);
    }
    let mut rows = Rows::default();
    if let Some(unit) = editor.unit() {
        rows.text(&texts.units.unit, &*editor.units()[unit].name);
    }
    rows_of_symbol(&mut rows, editor.symbol(), editor.inherited(), texts);
    rows
}

/// Puts what was typed into the symbol.
pub(super) fn commit(
    values: &mut Values<usize>,
    editor: &mut SymbolEditor,
    texts: &Texts,
) -> Result<(), String> {
    let Some((shape, rows)) = values.take(editor.revision()) else {
        return Ok(());
    };
    let mut form = rows.read(texts);
    let Some(index) = shape else {
        if let Some(unit) = editor.unit() {
            let name = form.text();
            (editor.rename_unit(unit, name)).map_err(|error| error.to_string())?;
        }
        let symbol = read_symbol(&mut form, editor.symbol())?;
        editor.set_properties(symbol);
        return Ok(());
    };
    let Some(known) = editor.shapes().get(index) else {
        return Ok(());
    };
    let shape = read_shape(&mut form, known)?;
    (editor.set_shape(index, shape)).map_err(|error| error.to_string())
}

/// The text without the space around it, if there is any.
fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The first data sheet of a symbol.
fn data_sheet(symbol: &SymbolInfo) -> &str {
    let mut links = symbol.links.iter();
    let sheet = links.find(|link| link.kind == LinkKind::Datasheet);
    sheet.map_or("", |link| &link.target)
}

/// What the symbol leaves out it takes over, which is shown as a hint.
fn rows_of_symbol(rows: &mut Rows, symbol: &SymbolInfo, inherited: &SymbolInfo, texts: &Texts) {
    fn text(text: &Option<String>) -> &str {
        text.as_deref().unwrap_or_default()
    }
    let (words, titles) = (&texts.symbol, &texts.details);
    let order = symbol.order.as_ref();
    // What a part is called without a prefix.
    let prefix = inherited.prefix.as_deref().unwrap_or("U");
    let tags = |symbol: &SymbolInfo| symbol.tags.join(", ");
    rows.hinted(&words.prefix, text(&symbol.prefix), prefix);
    rows.text(&titles.description, text(&symbol.about));
    let title = &texts.properties.footprint;
    rows.hinted(title, text(&symbol.footprint), text(&inherited.footprint));
    rows.hinted(&titles.keywords, tags(symbol), &tags(inherited));
    let title = &titles.data_sheet;
    rows.hinted(title, data_sheet(symbol), data_sheet(inherited));
    rows.text(&words.maker, order.map_or("", |order| &order.maker));
    rows.text(&words.order_code, order.map_or("", |order| &order.code));
    spice::add_rows(rows, &symbol.spice, &inherited.spice, texts);
}

fn read_symbol(form: &mut Reader, known: &SymbolInfo) -> Result<SymbolInfo, String> {
    let mut symbol = SymbolInfo {
        prefix: form.given(),
        about: form.given(),
        footprint: form.given(),
        tags: form.text().split(',').filter_map(given).collect(),
        ..known.clone()
    };
    // Other links, and what is said about this one, stay.
    let at = (symbol.links.iter()).position(|link| link.kind == LinkKind::Datasheet);
    match (form.given(), at) {
        (Some(target), Some(at)) => symbol.links[at].target = target,
        (Some(target), None) => {
            let sheet = Link {
                kind: LinkKind::Datasheet,
                target,
                about: None,
            };
            symbol.links.insert(0, sheet);
        }
        (None, Some(at)) => {
            symbol.links.remove(at);
        }
        (None, None) => {}
    }
    let (maker, code) = (form.given(), form.given());
    symbol.order = (maker.is_some() || code.is_some()).then(|| Order {
        maker: maker.unwrap_or_default(),
        code: code.unwrap_or_default(),
    });
    symbol.spice = spice::read(form);
    // What a file cannot hold is said now, and not when it is saved.
    let library = SymbolLibrary {
        name: symbol.name.clone(),
        entries: vec![Entry::Symbol(symbol.clone())],
    };
    serialize_sym(&library).map_err(|error| error.to_string())?;
    Ok(symbol)
}

fn rows_of_shape(shape: &Shape, texts: &Texts) -> Rows {
    let (words, titles) = (&texts.symbol, &texts.details);
    let filled = &texts.values.filled;
    let mut rows = Rows::default();
    match shape {
        Shape::Box { from, to } | Shape::Stroke { from, to } => {
            rows.point("X1", "Y1", *from);
            rows.point("X2", "Y2", *to);
        }
        Shape::Arc { from, over, to } => {
            rows.point("X1", "Y1", *from);
            rows.point("X2", "Y2", *over);
            rows.point("X3", "Y3", *to);
        }
        Shape::Circle {
            at,
            radius,
            filled: is_filled,
        } => {
            rows.point("X", "Y", *at);
            rows.length(&texts.values.radius, *radius);
            rows.flag(filled, *is_filled);
        }
        Shape::Polygon {
            contour,
            filled: is_filled,
        } => {
            rows.flag(filled, *is_filled);
            rows.corners(contour);
        }
        Shape::Text(text) => rows.written(text, texts),
        Shape::Pin(pin) => {
            rows.text(&titles.number, &*pin.number);
            rows.text(&titles.name, pin.name.as_deref().unwrap_or_default());
            rows.choice(&titles.kind, &pin.kind, &PIN_KINDS, |kind| {
                type_name(*kind, &texts.pin_types)
            });
            rows.choice(
                &words.direction,
                &pin.toward,
                &DIRECTIONS,
                |toward| match toward {
                    Direction::Right => &words.right,
                    Direction::Left => &words.left,
                    Direction::Up => &words.up,
                    Direction::Down => &words.down,
                },
            );
            rows.point("X", "Y", pin.at);
            rows.length(&words.length, pin.length);
        }
    }
    rows
}

fn read_shape(form: &mut Reader, known: &Shape) -> Result<Shape, String> {
    Ok(match known {
        Shape::Box { .. } => Shape::Box {
            from: form.point()?,
            to: form.point()?,
        },
        Shape::Stroke { .. } => Shape::Stroke {
            from: form.point()?,
            to: form.point()?,
        },
        Shape::Arc { .. } => Shape::Arc {
            from: form.point()?,
            over: form.point()?,
            to: form.point()?,
        },
        Shape::Circle { .. } => Shape::Circle {
            at: form.point()?,
            radius: form.size()?,
            filled: form.flag(),
        },
        Shape::Polygon { contour, .. } => Shape::Polygon {
            filled: form.flag(),
            contour: form.corners(contour)?,
        },
        Shape::Text(_) => Shape::Text(form.written()?),
        Shape::Pin(_) => Shape::Pin(Pin {
            number: form.text().to_string(),
            name: form.given(),
            kind: form.choice(&PIN_KINDS),
            toward: form.choice(&DIRECTIONS),
            at: form.point()?,
            length: form.length()?,
        }),
    })
}
