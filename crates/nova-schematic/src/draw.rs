//! A schematic as lines, circles and texts.

use std::collections::{BTreeMap, HashMap};

use nova_core::reference::{natural_cmp, unit_reference};
use nova_core::{
    Align, Area, Block, Direction, Id, Ink, InkShape, Label, LabelKind, Libraries, Place,
    PlacedSymbol, Point, PointIndex, Project, Schematic, Shape, Sheet, ShownUnit, SymbolInfo, Text,
    Wire, arc_points, beside, places, text_width,
};

use crate::frame::add_frame;

/// One millimeter in nanometers.
const MM: i64 = 1_000_000;

/// The height of references, values and labels.
pub(crate) const TEXT: i64 = 1_270_000;

/// The height of the names and numbers of pins.
pub(crate) const PIN_TEXT: i64 = 900_000;

/// The radius of the dot where wires join.
const DOT: i64 = 350_000;

/// The width of the line of a bus.
pub(crate) const BUS: i64 = 450_000;

/// What a figure is part of, which says how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// A wire.
    Wire,
    /// The dot where wires join.
    Junction,
    /// A bus.
    Bus,
    /// The outline of a block that shows a sheet.
    Block,
    /// The body of a symbol.
    Symbol,
    /// A pin.
    Pin,
    /// The name or number of a pin.
    PinText,
    /// A reference designator.
    Reference,
    /// A value.
    Value,
    /// The name of a signal.
    Label,
    /// A supply or ground symbol and its name.
    Power,
    /// A no-connect mark.
    NoConnect,
    /// A text or a figure for the reader.
    Sketch,
    /// The cross over what is not put on the board.
    LeftOut,
    /// The frame of the paper and the title block.
    Frame,
}

impl Layer {
    /// The color the layer is shown in on white, as red, green and blue.
    pub fn color(self) -> [u8; 3] {
        match self {
            Layer::Wire | Layer::Junction => [0x00, 0x72, 0x2c],
            Layer::Symbol | Layer::Pin | Layer::Power => [0x8a, 0x1c, 0x1c],
            Layer::Bus => [0x1d, 0x4a, 0x9e],
            Layer::Block => [0x7a, 0x2a, 0x7a],
            Layer::PinText => [0x55, 0x55, 0x55],
            Layer::Reference | Layer::Value => [0x1a, 0x2e, 0x8c],
            Layer::Label => [0x00, 0x00, 0x00],
            Layer::NoConnect => [0x1d, 0x4e, 0xd8],
            Layer::Sketch => [0x5b, 0x4b, 0x8a],
            Layer::LeftOut => [0xd0, 0x3a, 0x3a],
            Layer::Frame => [0x4a, 0x50, 0x5a],
        }
    }
}

/// Which point of a line of text its position is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// The left end.
    Start,
    /// The middle.
    Middle,
    /// The right end.
    End,
}

/// A shape to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Figure {
    /// A straight line.
    Line {
        /// One end.
        from: Point,
        /// The other end.
        to: Point,
    },
    /// A circle.
    Circle {
        /// The middle.
        center: Point,
        /// The distance to the edge.
        radius: i64,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// Straight lines from point to point.
    Path {
        /// The points.
        points: Vec<Point>,
        /// Whether the last one leads back to the first.
        closed: bool,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// A line of text.
    Text {
        /// A point on the line the letters stand on.
        at: Point,
        /// The text.
        text: String,
        /// The height of the letters.
        size: i64,
        /// Which point of the text `at` is.
        anchor: Anchor,
        /// Rotation about `at` in millidegrees, counter-clockwise.
        turn: u32,
    },
}

impl Figure {
    /// The top left and bottom right corners around the figure.
    pub fn bounds(&self) -> (Point, Point) {
        match self {
            Figure::Line { from, to } => (
                Point {
                    x: from.x.min(to.x),
                    y: from.y.min(to.y),
                },
                Point {
                    x: from.x.max(to.x),
                    y: from.y.max(to.y),
                },
            ),
            Figure::Circle { center, radius, .. } => (
                offset(*center, -radius, -radius),
                offset(*center, *radius, *radius),
            ),
            Figure::Path { points, .. } => {
                let area = Area::around(points.iter().copied());
                area.map_or_else(Default::default, |area| (area.from, area.to))
            }
            Figure::Text {
                at,
                text,
                size,
                anchor,
                turn,
            } => {
                let width = text_width(text, *size);
                let left = match anchor {
                    Anchor::Start => 0,
                    Anchor::Middle => width / 2,
                    Anchor::End => width,
                };
                let (right, top, bottom) = (width - left, -size, size / 4);
                if *turn == 0 {
                    return (offset(*at, -left, top), offset(*at, right, bottom));
                }
                let corners = [(-left, top), (right, top), (right, bottom), (-left, bottom)];
                let corners = corners.map(|(x, y)| beside(*at, *turn, x, y));
                let area = Area::around(corners).expect("there are four corners");
                (area.from, area.to)
            }
        }
    }
}

/// A figure and the object of the schematic it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The object. Dots where wires join have none.
    pub id: Option<Id>,
    /// Which pin of the symbol it shows, counted from 0 in drawing order.
    /// Only the lines and texts of pins have one.
    pub pin: Option<usize>,
    /// What the figure is part of.
    pub layer: Layer,
    /// How wide its lines are, or 0 for lines like the others.
    pub width: i64,
    /// The shape.
    pub figure: Figure,
}

/// A schematic as figures, in the order they are drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    /// The figures.
    pub items: Vec<Item>,
    /// The paper that it is on, if it is on one. Its frame is among the
    /// figures.
    pub paper: Option<Area>,
}

impl Drawing {
    /// The corners around everything and the paper it is on, or `None` if
    /// there is neither.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let paper = self.paper.map(|paper| (paper.from, paper.to));
        let drawn = self.items.iter().map(|item| item.figure.bounds());
        joined(drawn.chain(paper))
    }

    /// The corners around what shows one object.
    pub fn bounds_of(&self, id: Id) -> Option<(Point, Point)> {
        around(self.items.iter().filter(|item| item.id == Some(id)))
    }
}

pub(crate) fn around<'a>(items: impl Iterator<Item = &'a Item>) -> Option<(Point, Point)> {
    joined(items.map(|item| item.figure.bounds()))
}

/// The corners around several areas.
fn joined(areas: impl Iterator<Item = (Point, Point)>) -> Option<(Point, Point)> {
    areas.reduce(|(low, high), (a, b)| {
        let low = Point {
            x: low.x.min(a.x),
            y: low.y.min(a.y),
        };
        let high = Point {
            x: high.x.max(b.x),
            y: high.y.max(b.y),
        };
        (low, high)
    })
}

fn offset(point: Point, x: i64, y: i64) -> Point {
    Point {
        x: point.x.saturating_add(x),
        y: point.y.saturating_add(y),
    }
}

/// Draws a sheet of the schematic with the references that its symbols have at
/// this place: texts and figures, wires, symbols, blocks, dots, labels and
/// marks. If it is on paper, the frame of that and the title block are under
/// them.
///
/// To draw all sheets, [`draw_sheets`] is quicker.
///
/// # Examples
///
/// ```
/// use nova_core::{Place, Project};
/// use nova_schematic::draw;
///
/// assert!(draw(&Project::default(), &Place::default()).items.is_empty());
/// ```
pub fn draw(project: &Project, place: &Place) -> Drawing {
    draw_at(project, &places(&project.schematic), place)
}

/// Draws every sheet of the schematic at each place where it is, with its title
/// there, in their order. Each is drawn when it is asked for.
///
/// # Examples
///
/// ```
/// use nova_core::Project;
/// use nova_schematic::draw_sheets;
///
/// let project = Project::default();
/// let titles: Vec<String> = draw_sheets(&project).map(|(title, _)| title).collect();
/// assert_eq!(titles, ["Main"]);
/// ```
pub fn draw_sheets(project: &Project) -> impl Iterator<Item = (String, Drawing)> {
    let places = places(&project.schematic);
    (0..places.len()).map(move |number| {
        let (place, title) = &places[number];
        (title.clone(), draw_at(project, &places, place))
    })
}

fn draw_at(project: &Project, places: &[(Place, String)], place: &Place) -> Drawing {
    let schematic = &project.schematic;
    let (page, units) = (schematic.page_at(place), schematic.units_at(place));
    draw_page(project, &page, &units, places, place)
}

/// Draws a page of the schematic, with what its units are drawn as. It is at
/// `place`, which is one of `places`.
pub(crate) fn draw_page(
    project: &Project,
    page: &Schematic,
    units: &BTreeMap<Id, ShownUnit>,
    places: &[(Place, String)],
    place: &Place,
) -> Drawing {
    let items = draw_objects(&project.libraries, page, units, &project.schematic.sheets);
    let mut drawing = Drawing { items, paper: None };
    add_frame(&mut drawing, project, places, place);
    drawing
}

/// Draws what is on a schematic of one sheet, without its frame. `sheets` are
/// all of the design.
pub(crate) fn draw_objects(
    libraries: &Libraries,
    schematic: &Schematic,
    units: &BTreeMap<Id, ShownUnit>,
    sheets: &[Sheet],
) -> Vec<Item> {
    let mut items = Vec::new();

    // What is connected is drawn over what is filled.
    for (id, sketch) in &schematic.sketches {
        ink_items(Some(*id), &sketch.ink, &mut items);
    }
    for (id, wire) in &schematic.wires {
        let figure = Figure::Line {
            from: wire.from,
            to: wire.to,
        };
        push(&mut items, Some(*id), Layer::Wire, figure);
    }
    for (id, bus) in &schematic.buses {
        items.push(bus_item(Some(*id), bus.from, bus.to));
    }

    // Many parts share a symbol, which is then resolved once.
    let mut known: HashMap<&str, Option<SymbolInfo>> = HashMap::new();
    let mut parts: Vec<_> = parts_of(schematic, units).collect();
    parts.sort_by(|(_, a), (_, b)| {
        natural_cmp(&a.reference, &b.reference).then_with(|| a.unit.cmp(&b.unit))
    });
    let mut pin_ends = Vec::new();
    for (id, symbol) in parts {
        let info = symbol.lib.as_deref().and_then(|lib| {
            known
                .entry(lib)
                .or_insert_with(|| libraries.symbol(lib))
                .as_ref()
        });
        let info = info.map(|info| info.swapped(&symbol.swaps));
        if let Some(info) = &info {
            let pins = info.pins_of(symbol.unit.as_deref());
            pin_ends.extend(pins.filter_map(|pin| symbol.place(pin.at)));
        }
        symbol_items(info.as_deref(), symbol, Some(id), &mut items);
    }
    for (id, block) in &schematic.blocks {
        let sheet = sheets.iter().find(|sheet| sheet.file == block.file);
        let title = sheet.map_or(block.file.as_str(), Sheet::title);
        block_items(Some(*id), block, title, &mut items);
        pin_ends.extend(block.pins.iter().map(|pin| pin.at));
    }

    for point in junctions(schematic.buses.values(), &[]) {
        let figure = Figure::Circle {
            center: point,
            radius: DOT,
            filled: true,
        };
        push(&mut items, None, Layer::Bus, figure);
    }
    for point in junctions(schematic.wires.values(), &pin_ends) {
        let figure = Figure::Circle {
            center: point,
            radius: DOT,
            filled: true,
        };
        push(&mut items, None, Layer::Junction, figure);
    }

    for (id, label) in &schematic.labels {
        label_items(Some(*id), label, &mut items);
    }
    for (id, mark) in &schematic.no_connects {
        mark_items(Some(*id), mark.at, &mut items);
    }
    items
}

/// Everything of parts that is on a page: its symbols and its further units.
pub(crate) fn parts_of<'a>(
    page: &'a Schematic,
    units: &'a BTreeMap<Id, ShownUnit>,
) -> impl Iterator<Item = (Id, &'a PlacedSymbol)> {
    let symbols = page.symbols.iter().map(|(id, symbol)| (*id, symbol));
    symbols.chain(units.iter().map(|(id, unit)| (*id, &unit.part)))
}

/// A line of a bus.
pub(crate) fn bus_item(id: Option<Id>, from: Point, to: Point) -> Item {
    Item {
        id,
        pin: None,
        layer: Layer::Bus,
        width: BUS,
        figure: Figure::Line { from, to },
    }
}

/// A block: its outline, its name above and the title of its sheet below, and
/// its pins with their names inside.
pub(crate) fn block_items(id: Option<Id>, block: &Block, title: &str, items: &mut Vec<Item>) {
    let (from, to) = (block.at, block.end());
    let corners = vec![
        from,
        Point { x: to.x, y: from.y },
        to,
        Point { x: from.x, y: to.y },
    ];
    let outline = Figure::Path {
        points: corners,
        closed: true,
        filled: false,
    };
    push(items, id, Layer::Block, outline);
    if block.build.is_left_out {
        cross(from, to, id, items);
    }
    let gap = MM / 2;
    for (y, text, layer) in [
        (-gap, block.name.as_str(), Layer::Reference),
        (
            block.size.height.saturating_add(gap + TEXT),
            title,
            Layer::Value,
        ),
    ] {
        if !text.is_empty() {
            let at = offset(from, 0, y);
            push(
                items,
                id,
                layer,
                text_figure(at, text.to_string(), TEXT, Anchor::Start),
            );
        }
    }
    for (number, pin) in block.pins.iter().enumerate() {
        let of_pin = |layer, figure| Item {
            id,
            pin: Some(number),
            layer,
            width: 0,
            figure,
        };
        // Which way is into the block.
        let (x, y) = match pin.at {
            at if at.x == from.x => (1, 0),
            at if at.x == to.x => (-1, 0),
            at if at.y == from.y => (0, 1),
            _ => (0, -1),
        };
        // A mark that is as deep as it is wide, with its tip at the edge.
        let half = PIN_TEXT / 2;
        let point = |deep: i64, side: i64| offset(pin.at, x * deep + y * side, y * deep + x * side);
        let mark = Figure::Path {
            points: vec![
                point(0, 0),
                point(half, half),
                point(2 * half, 0),
                point(half, -half),
            ],
            closed: true,
            filled: false,
        };
        items.push(of_pin(Layer::Pin, mark));
        let start = offset(pin.at, x * (2 * half + MM / 4), y * (2 * half + MM / 4));
        let name = Figure::Text {
            at: match y {
                0 => offset(start, 0, PIN_TEXT / 3),
                _ => offset(start, PIN_TEXT / 3, 0),
            },
            text: pin.name.clone(),
            size: PIN_TEXT,
            anchor: match (x, y) {
                (1, _) | (_, -1) => Anchor::Start,
                _ => Anchor::End,
            },
            turn: if y == 0 { 0 } else { 90_000 },
        };
        items.push(of_pin(Layer::PinText, name));
    }
}

/// A text or a figure for the reader.
pub(crate) fn ink_items(id: Option<Id>, ink: &Ink, items: &mut Vec<Item>) {
    let first = items.len();
    match &ink.shape {
        InkShape::Line { from, to } => {
            let (from, to) = (*from, *to);
            push(items, id, Layer::Sketch, Figure::Line { from, to });
        }
        InkShape::Arc { from, over, to } => {
            let figure = Figure::Path {
                points: arc_points(*from, *over, *to),
                closed: false,
                filled: false,
            };
            push(items, id, Layer::Sketch, figure);
        }
        InkShape::Circle { at, radius, filled } => {
            let figure = Figure::Circle {
                center: *at,
                radius: *radius,
                filled: *filled,
            };
            push(items, id, Layer::Sketch, figure);
        }
        InkShape::Polygon { contour, filled } => {
            let figure = Figure::Path {
                points: contour.points(),
                closed: true,
                filled: *filled,
            };
            push(items, id, Layer::Sketch, figure);
        }
        InkShape::Text(text) => {
            for figure in text_figures(text) {
                push(items, id, Layer::Sketch, figure);
            }
        }
    }
    for item in &mut items[first..] {
        item.width = ink.width;
    }
}

/// The lines of a text.
fn text_figures(text: &Text) -> impl Iterator<Item = Figure> {
    // A line of text is higher than its capital letters.
    let size = text.line_size();
    text.lines().map(move |line| Figure::Text {
        // Its middle is at the point, and it stands half its height below that.
        at: beside(line.at, line.turn, 0, line.size / 2),
        text: line.text,
        size,
        anchor: match line.align {
            Align::Left => Anchor::Start,
            Align::Middle => Anchor::Middle,
            Align::Right => Anchor::End,
        },
        turn: line.turn,
    })
}

/// A cross over the end of a pin.
pub(crate) fn mark_items(id: Option<Id>, at: Point, items: &mut Vec<Item>) {
    let arm = 635_000;
    for side in [arm, -arm] {
        let figure = Figure::Line {
            from: offset(at, -arm, -side),
            to: offset(at, arm, side),
        };
        push(items, id, Layer::NoConnect, figure);
    }
}

fn push(items: &mut Vec<Item>, id: Option<Id>, layer: Layer, figure: Figure) {
    items.push(Item {
        id,
        pin: None,
        layer,
        width: 0,
        figure,
    });
}

/// The points where three or more ends of wires and pins meet, counting a wire
/// that runs through a point as two.
fn junctions<'a>(wires: impl Iterator<Item = &'a Wire> + Clone, pin_ends: &[Point]) -> Vec<Point> {
    let wire_ends = wires.clone().flat_map(|wire| [wire.from, wire.to]);
    let mut all: Vec<Point> = wire_ends.chain(pin_ends.iter().copied()).collect();
    all.sort_unstable_by_key(|point| (point.x, point.y));
    // Each point with how many lines leave it.
    let mut ends: Vec<(Point, usize)> = (all.chunk_by(|a, b| a == b))
        .map(|same| (same[0], same.len()))
        .collect();
    let numbers = (ends.iter().enumerate()).map(|(number, (point, _))| (*point, number));
    let index = PointIndex::new(numbers);
    for wire in wires {
        for (point, number) in index.on(wire) {
            if point != wire.from && point != wire.to {
                ends[number].1 += 2;
            }
        }
    }
    (ends.into_iter())
        .filter(|(_, count)| *count >= 3)
        .map(|(point, _)| point)
        .collect()
}

/// Where a point of the symbol's drawing is shown. Pins connect only at
/// quarter turns, but a symbol at another angle is still drawn there.
fn shown(symbol: &PlacedSymbol, point: Point) -> Point {
    symbol.place(point).unwrap_or_else(|| {
        let x = match symbol.flip {
            true => point.x.saturating_neg(),
            false => point.x,
        };
        beside(symbol.at, symbol.turn, x, point.y)
    })
}

/// Adds the figures of one symbol: its drawing, pins, reference and value. Of
/// a part in units it is the one that the symbol says. Without `info`, as for
/// a symbol no library has, and for a unit that is not in it, a box with its
/// name is drawn.
pub fn symbol_items(
    info: Option<&SymbolInfo>,
    symbol: &PlacedSymbol,
    id: Option<Id>,
    items: &mut Vec<Item>,
) {
    let first = items.len();
    let mut texts = Vec::new();
    let unit = symbol.unit.as_deref();
    let info = info.filter(|info| info.has_unit(unit));
    match info {
        Some(info) => {
            let mut pins = 0;
            for shape in info.shapes_of(unit) {
                shape_items(shape, pins, symbol, id, items, &mut texts);
                pins += usize::from(matches!(shape, Shape::Pin(_)));
            }
        }
        None => {
            let half = 2 * MM + MM / 2;
            let corners = [(-half, -half), (half, -half), (half, half), (-half, half)]
                .map(|(x, y)| offset(symbol.at, x, y));
            outline(corners, id, items);
            let name = symbol.lib.clone().unwrap_or_else(|| "?".to_string());
            let name = text_figure(symbol.at, name, PIN_TEXT, Anchor::Middle);
            push(&mut texts, id, Layer::PinText, name);
        }
    }
    if symbol.build.is_left_out {
        let lines = items[first..].iter();
        let body = around(lines.filter(|item| item.layer == Layer::Symbol));
        if let Some((from, to)) = body.or(around(items[first..].iter())) {
            cross(from, to, id, items);
        }
    }
    // The reference and value are put clear of the lines.
    let body = around(items[first..].iter());
    items.append(&mut texts);
    let unit = info.map_or(unit, |info| info.unit_name(unit));
    title_items(symbol, unit, id, body, items);
}

/// Adds the lines of one shape of a symbol to `items`, and what is written at
/// a pin to `texts`. `pin` is which pin it is, if it is one.
pub(crate) fn shape_items(
    shape: &Shape,
    pin: usize,
    symbol: &PlacedSymbol,
    id: Option<Id>,
    items: &mut Vec<Item>,
    texts: &mut Vec<Item>,
) {
    match shape {
        Shape::Box { from, to } => {
            let corners = [
                *from,
                Point { x: to.x, y: from.y },
                *to,
                Point { x: from.x, y: to.y },
            ];
            outline(corners.map(|corner| shown(symbol, corner)), id, items);
        }
        Shape::Stroke { from, to } => {
            let figure = Figure::Line {
                from: shown(symbol, *from),
                to: shown(symbol, *to),
            };
            push(items, id, Layer::Symbol, figure);
        }
        Shape::Arc { from, over, to } => {
            let [from, over, to] = [from, over, to].map(|point| shown(symbol, *point));
            let figure = Figure::Path {
                points: arc_points(from, over, to),
                closed: false,
                filled: false,
            };
            push(items, id, Layer::Symbol, figure);
        }
        Shape::Circle { at, radius, filled } => {
            let figure = Figure::Circle {
                center: shown(symbol, *at),
                radius: *radius,
                filled: *filled,
            };
            push(items, id, Layer::Symbol, figure);
        }
        Shape::Polygon { contour, filled } => {
            let figure = Figure::Path {
                points: contour.map(|point| shown(symbol, point)).points(),
                closed: true,
                filled: *filled,
            };
            push(items, id, Layer::Symbol, figure);
        }
        Shape::Text(text) => {
            let at = shown(symbol, text.at);
            let text = Text {
                at,
                ..text.turned(symbol.turn, symbol.flip)
            };
            for figure in text_figures(&text) {
                push(items, id, Layer::Symbol, figure);
            }
        }
        Shape::Pin(info) => {
            let (x, y) = match info.toward {
                Direction::Up => (0, -1),
                Direction::Down => (0, 1),
                Direction::Left => (-1, 0),
                Direction::Right => (1, 0),
            };
            let body = offset(info.at, x * info.length, y * info.length);
            let (end, body) = (shown(symbol, info.at), shown(symbol, body));
            let of_pin = |layer, figure| Item {
                id,
                pin: Some(pin),
                layer,
                width: 0,
                figure,
            };
            let line = Figure::Line {
                from: end,
                to: body,
            };
            items.push(of_pin(Layer::Pin, line));
            let written = pin_texts(end, body, &info.number, info.name.as_deref());
            texts.extend((written.into_iter()).map(|figure| of_pin(Layer::PinText, figure)));
        }
    }
}

/// Adds the four lines between the corners of the body of a symbol.
fn outline(corners: [Point; 4], id: Option<Id>, items: &mut Vec<Item>) {
    for index in 0..4 {
        let figure = Figure::Line {
            from: corners[index],
            to: corners[(index + 1) % 4],
        };
        push(items, id, Layer::Symbol, figure);
    }
}

/// Crosses out what is within a rectangle.
fn cross(from: Point, to: Point, id: Option<Id>, items: &mut Vec<Item>) {
    let ends = [
        (from, to),
        (Point { x: from.x, y: to.y }, Point { x: to.x, y: from.y }),
    ];
    for (from, to) in ends {
        push(items, id, Layer::LeftOut, Figure::Line { from, to });
    }
}

/// Adds the reference and value of a symbol, or of a `unit` of a part, clear of
/// what is within `body`.
pub(crate) fn title_items(
    symbol: &PlacedSymbol,
    unit: Option<&str>,
    id: Option<Id>,
    body: Option<(Point, Point)>,
    items: &mut Vec<Item>,
) {
    let (low, high) = body.unwrap_or((symbol.at, symbol.at));
    let (wide, tall) = (high.x - low.x, high.y - low.y);
    let gap = MM / 2;
    let (reference, value, anchor) = if wide > tall {
        let middle = low.x + wide / 2;
        let above = Point {
            x: middle,
            y: low.y - gap,
        };
        let below = Point {
            x: middle,
            y: high.y + gap + TEXT,
        };
        (above, below, Anchor::Middle)
    } else {
        let middle = low.y + tall / 2;
        let x = high.x + gap;
        let upper = Point {
            x,
            y: middle - TEXT / 4,
        };
        let lower = Point {
            x,
            y: middle + TEXT,
        };
        (upper, lower, Anchor::Start)
    };
    // Without a reference the unit alone would be taken for one.
    let unit = unit.filter(|_| !symbol.reference.is_empty());
    let called = unit_reference(&symbol.reference, unit);
    for (at, text, layer) in [
        (reference, called, Layer::Reference),
        (value, symbol.value.clone(), Layer::Value),
    ] {
        if !text.is_empty() {
            push(items, id, layer, text_figure(at, text, TEXT, anchor));
        }
    }
}

fn text_figure(at: Point, text: String, size: i64, anchor: Anchor) -> Figure {
    Figure::Text {
        at,
        text,
        size,
        anchor,
        turn: 0,
    }
}

/// The number over the middle of a pin, and the name past its inner end.
fn pin_texts(end: Point, body: Point, number: &str, name: Option<&str>) -> Vec<Figure> {
    let (dx, dy) = (body.x - end.x, body.y - end.y);
    let middle = offset(end, dx / 2, dy / 2);
    let level = dx.abs() >= dy.abs();
    let gap = 250_000;
    let number_figure = if level {
        text_figure(
            offset(middle, 0, -gap),
            number.to_string(),
            PIN_TEXT,
            Anchor::Middle,
        )
    } else {
        text_figure(
            offset(middle, -gap, PIN_TEXT / 2),
            number.to_string(),
            PIN_TEXT,
            Anchor::End,
        )
    };
    let mut figures = vec![number_figure];
    // A pin named `~` has no name.
    if let Some(name) = name.filter(|name| !name.is_empty() && *name != "~") {
        let (at, anchor) = match (level, dx >= 0, dy >= 0) {
            (true, true, _) => (offset(body, gap, PIN_TEXT / 3), Anchor::Start),
            (true, false, _) => (offset(body, -gap, PIN_TEXT / 3), Anchor::End),
            (false, _, true) => (offset(body, 0, gap + PIN_TEXT), Anchor::Middle),
            (false, _, false) => (offset(body, 0, -gap), Anchor::Middle),
        };
        figures.push(text_figure(at, name.to_string(), PIN_TEXT, anchor));
    }
    figures
}

/// A signal's name beside its point, in a flag if it is for every sheet, or
/// the symbol of a supply or of ground.
pub(crate) fn label_items(id: Option<Id>, label: &Label, items: &mut Vec<Item>) {
    let at = label.at;
    let line = |from: (i64, i64), to: (i64, i64), items: &mut Vec<Item>| {
        let figure = Figure::Line {
            from: offset(at, from.0, from.1),
            to: offset(at, to.0, to.1),
        };
        push(items, id, Layer::Power, figure);
    };
    let (layer, position, anchor) = match label.kind {
        LabelKind::Signal => {
            let figure = Figure::Circle {
                center: at,
                radius: DOT / 2,
                filled: false,
            };
            push(items, id, Layer::Label, figure);
            (Layer::Label, offset(at, MM / 3, -MM / 3), Anchor::Start)
        }
        LabelKind::Global => {
            // Letters stand on their line, and a few go below it.
            let (half, wide) = (TEXT, text_width(&label.name, TEXT) + MM / 2);
            let corners = [
                (0, 0),
                (half, -half),
                (half + wide, -half),
                (half + wide, half),
                (half, half),
            ];
            let figure = Figure::Path {
                points: corners.map(|(x, y)| offset(at, x, y)).to_vec(),
                closed: true,
                filled: false,
            };
            push(items, id, Layer::Label, figure);
            (
                Layer::Label,
                offset(at, half + MM / 4, TEXT / 3),
                Anchor::Start,
            )
        }
        LabelKind::Port => {
            // A small flag before the name, which leads out of the sheet.
            let half = TEXT / 2;
            let corners = [
                (0, 0),
                (half, -half),
                (3 * half, -half),
                (3 * half, half),
                (half, half),
            ];
            let figure = Figure::Path {
                points: corners.map(|(x, y)| offset(at, x, y)).to_vec(),
                closed: true,
                filled: false,
            };
            push(items, id, Layer::Label, figure);
            let start = offset(at, 3 * half + MM / 4, TEXT / 3);
            (Layer::Label, start, Anchor::Start)
        }
        LabelKind::Power => {
            line((0, 0), (0, -TEXT), items);
            line((-MM, -TEXT), (MM, -TEXT), items);
            (Layer::Power, offset(at, 0, -TEXT - MM / 3), Anchor::Middle)
        }
        LabelKind::Ground => {
            line((0, 0), (0, TEXT), items);
            for (half, drop) in [(1_270_000, 0), (762_000, 508_000), (254_000, 1_016_000)] {
                line((-half, TEXT + drop), (half, TEXT + drop), items);
            }
            (Layer::Power, offset(at, 0, 2 * TEXT + TEXT), Anchor::Middle)
        }
    };
    let figure = text_figure(position, label.name.clone(), TEXT, anchor);
    push(items, id, layer, figure);
}
