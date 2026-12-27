//! One net shown apart from the others.

use std::collections::{HashMap, HashSet};

use nova_core::{Id, Net, NetPin, PlacedSymbol, Point, PointIndex, Project, nets, whole};

use crate::editor::object_of;
use crate::pick::distance_from;
use crate::{Editor, Figure, Layer};

/// A net that is shown apart from the others: its wires, labels and dots, and
/// the pins it joins.
#[derive(Debug)]
pub struct Highlight {
    net: Net,
    /// What was clicked, to find the net again when the design has changed.
    from: Part,
    /// For each item of the drawing whether it is part of the net.
    items: Vec<bool>,
}

/// A part of a net, by its ID in the whole design.
#[derive(Debug, Clone, PartialEq)]
enum Part {
    Wire(Id),
    Label(Id),
    Pin(NetPin),
}

impl Highlight {
    /// The net.
    pub fn net(&self) -> &Net {
        &self.net
    }

    /// Whether the item with this place in the
    /// [drawing](Editor::drawing) shows a part of the net.
    pub fn contains(&self, item: usize) -> bool {
        self.items.get(item).copied().unwrap_or(false)
    }

    fn new(editor: &Editor, net: Net, from: Part) -> Self {
        let items = items_of(editor, &net);
        Highlight { net, from, items }
    }
}

impl Editor {
    /// Highlights the net of the wire, label or pin within `tolerance` of a
    /// point. Without one there, nothing is highlighted any more. Returns
    /// whether there was one.
    pub fn highlight_at(&mut self, point: Point, tolerance: i64) -> bool {
        self.highlight = self.part_at(point, tolerance).and_then(|from| {
            let net = (nets(self.project()).into_iter()).find(|net| has(net, &from))?;
            Some(Highlight::new(self, net, from))
        });
        self.highlight.is_some()
    }

    /// Highlights the net of a name. Without one of it, nothing is highlighted
    /// any more. Returns whether there was one.
    pub fn highlight_net(&mut self, name: &str) -> bool {
        let net = (nets(self.project()).into_iter()).find(|net| net.name == name);
        self.highlight = net.and_then(|net| {
            let from = parts(&net).next()?;
            Some(Highlight::new(self, net, from))
        });
        self.highlight.is_some()
    }

    /// Highlights the net of a name as [`Editor::highlight_net`] does. If
    /// nothing of it is on the shown sheet, a sheet with something is shown.
    pub fn show_net(&mut self, name: &str) -> bool {
        self.highlight_net(name);
        let Some(net) = self.highlight().map(Highlight::net) else {
            return false;
        };
        let whole = whole(&self.project().schematic);
        let pins = net.pins.iter().map(|pin| self.shown_by(&whole, pin));
        let ids = pins.chain(net.wires.iter().chain(&net.labels).copied());
        let sheets: Vec<Id> = ids
            .filter_map(|id| object_of(&whole.schematic, id)?.sheet())
            .collect();
        if let Some(first) = sheets.first().copied()
            && !sheets.contains(&self.place().id())
        {
            drop(whole);
            self.show_sheet(first);
        }
        true
    }

    /// The nearest pin of a symbol within `tolerance` of a point, as it is in
    /// the nets of the design.
    pub fn pin_at(&self, point: Point, tolerance: i64) -> Option<NetPin> {
        let pins = (self.drawing().items.iter()).filter(|item| item.layer == Layer::Pin);
        let near =
            pins.filter_map(|item| Some((item.id?, item.pin?, distance_from(&item.figure, point))));
        let (symbol, pin, _) = near
            .filter(|(.., distance)| *distance <= tolerance)
            .min_by_key(|(.., distance)| *distance)?;
        self.pin_of(symbol, pin)
    }

    /// Where the end of a pin is that wires are connected to, if it is on the
    /// shown sheet.
    pub fn pin_end(&self, pin: &NetPin) -> Option<Point> {
        let own = self
            .parts()
            .filter(|(id, _)| self.whole_symbol(*id) == pin.symbol);
        let mut ends = own.filter_map(|(_, part)| {
            let info = self.project().libraries.symbol(part.lib.as_deref()?)?;
            let info = info.swapped(&part.swaps);
            let mut pins = info.pins_of(part.unit.as_deref());
            part.place(pins.find(|known| known.number == pin.number)?.at)
        });
        ends.next()
    }

    /// The pin with this place in the drawing of a symbol or a further unit.
    fn pin_of(&self, id: Id, pin: usize) -> Option<NetPin> {
        let numbers = pin_numbers(self.project(), self.part(id)?);
        let number = numbers.into_iter().nth(pin)?;
        let symbol = self.whole_symbol(id);
        Some(NetPin { symbol, number })
    }

    /// What of a net a pin of a block is connected to on the shown sheet.
    fn part_beside(&self, at: Point) -> Option<Part> {
        let mut wires = self.page.wires.iter();
        if let Some((id, _)) = wires.find(|(_, wire)| wire.contains(at)) {
            return Some(Part::Wire(self.whole_id(*id)));
        }
        let mut labels = self.page.labels.iter();
        if let Some((id, _)) = labels.find(|(_, label)| label.at == at) {
            return Some(Part::Label(self.whole_id(*id)));
        }
        let (id, pin) = self.parts().find_map(|(id, _)| {
            let ends = self.index.pins.get(&id)?;
            Some((id, ends.iter().position(|end| *end == at)?))
        })?;
        self.pin_of(id, pin).map(Part::Pin)
    }

    /// The net that is highlighted.
    pub fn highlight(&self) -> Option<&Highlight> {
        self.highlight.as_ref()
    }

    /// Shows every net alike again.
    pub fn clear_highlight(&mut self) {
        self.highlight = None;
    }

    /// Finds the highlighted net again after a change of the design: by what
    /// was clicked, or if that is gone, by what else was in the net.
    pub(crate) fn follow_highlight(&mut self) {
        let Some(Highlight { net: old, from, .. }) = self.highlight.take() else {
            return;
        };
        let nets = nets(self.project());
        let found = ([from].into_iter().chain(parts(&old)))
            .find_map(|part| Some((nets.iter().find(|net| has(net, &part))?, part)));
        if let Some((net, from)) = found {
            let shown = Highlight::new(self, net.clone(), from);
            self.highlight = Some(shown);
        }
    }

    /// The nearest part of a net within `tolerance` of a point.
    fn part_at(&self, point: Point, tolerance: i64) -> Option<Part> {
        let (item, _) = (self.drawing().items.iter())
            .filter(|item| {
                let layer = item.layer;
                matches!(
                    layer,
                    Layer::Wire | Layer::Label | Layer::Power | Layer::Pin
                )
            })
            .map(|item| (item, distance_from(&item.figure, point)))
            .filter(|(_, distance)| *distance <= tolerance)
            .min_by_key(|(_, distance)| *distance)?;
        let id = item.id?;
        match (item.layer, item.pin) {
            (Layer::Wire, _) => Some(Part::Wire(self.whole_id(id))),
            (Layer::Pin, Some(pin)) => match self.page.blocks.get(&id) {
                Some(block) => self.part_beside(block.pins.get(pin)?.at),
                None => self.pin_of(id, pin).map(Part::Pin),
            },
            _ => Some(Part::Label(self.whole_id(id))),
        }
    }
}

/// What a net is made of, pins first.
fn parts(net: &Net) -> impl Iterator<Item = Part> {
    (net.pins.iter().cloned().map(Part::Pin))
        .chain(net.labels.iter().copied().map(Part::Label))
        .chain(net.wires.iter().copied().map(Part::Wire))
}

fn has(net: &Net, part: &Part) -> bool {
    match part {
        Part::Wire(id) => net.wires.contains(id),
        Part::Label(id) => net.labels.contains(id),
        Part::Pin(pin) => net.pins.contains(pin),
    }
}

/// The numbers of the pins of a part that are shown, in drawing order.
fn pin_numbers(project: &Project, part: &PlacedSymbol) -> Vec<String> {
    let lib = part.lib.as_deref();
    let info = lib.and_then(|lib| project.libraries.symbol(lib));
    let info = info.unwrap_or_default();
    let info = info.swapped(&part.swaps);
    let pins = info.pins_of(part.unit.as_deref());
    pins.map(|pin| pin.number.clone()).collect()
}

/// For each item of the drawing whether it shows a part of the net.
fn items_of(editor: &Editor, net: &Net) -> Vec<bool> {
    let (project, drawing) = (editor.project(), editor.drawing());
    // What of the net is on the shown sheet, with the IDs that it has there.
    let page = &editor.page;
    let own: HashMap<Id, Id> = page.ids().map(|id| (editor.whole_id(id), id)).collect();
    let lines = net.wires.iter().chain(&net.labels);
    let objects: HashSet<Id> = lines.filter_map(|id| own.get(id).copied()).collect();
    // Many parts share a symbol, which is then resolved once.
    let mut known: HashMap<(&str, Option<&str>), Vec<String>> = HashMap::new();
    let mut parts: HashMap<Id, Vec<(Id, &PlacedSymbol)>> = HashMap::new();
    for (id, part) in editor.parts() {
        let shown = parts.entry(editor.whole_symbol(id)).or_default();
        shown.push((id, part));
    }
    let mut pins: HashSet<(Id, usize)> = HashSet::new();
    for pin in &net.pins {
        for (id, part) in parts.get(&pin.symbol).into_iter().flatten() {
            let kind = (part.lib.as_deref().unwrap_or(""), part.unit.as_deref());
            let swapped = (!part.swaps.is_empty()).then(|| pin_numbers(project, part));
            let numbers = match &swapped {
                Some(numbers) => numbers,
                None => (known.entry(kind)).or_insert_with(|| pin_numbers(project, part)),
            };
            if let Some(at) = numbers.iter().position(|number| *number == pin.number) {
                pins.insert((*id, at));
            }
        }
    }
    let wires: Vec<_> = objects.iter().filter_map(|id| page.wires.get(id)).collect();

    // The pins of blocks that something of the net is at.
    let of_blocks = page.blocks.iter().flat_map(|(id, block)| {
        let pins = block.pins.iter().enumerate();
        pins.map(move |(number, pin)| (pin.at, (*id, number)))
    });
    let of_blocks: Vec<_> = of_blocks.collect();
    if !of_blocks.is_empty() {
        let labels = objects.iter().filter_map(|id| page.labels.get(id));
        let ends = pins
            .iter()
            .filter_map(|(id, pin)| editor.index.pins.get(id)?.get(*pin));
        let beside: HashSet<Point> = labels.map(|label| label.at).chain(ends.copied()).collect();
        let index = PointIndex::new(of_blocks.iter().copied());
        let on_wires = wires.iter().flat_map(|wire| index.on(wire));
        let on_wires: Vec<_> = on_wires.map(|(_, pin)| pin).collect();
        pins.extend(on_wires);
        pins.extend(
            (of_blocks.into_iter()).filter_map(|(at, pin)| beside.contains(&at).then_some(pin)),
        );
    }

    let mut items: Vec<bool> = (drawing.items.iter())
        .map(|item| match (item.id, item.pin) {
            (Some(id), Some(pin)) => pins.contains(&(id, pin)),
            (Some(id), None) => objects.contains(&id),
            (None, _) => false,
        })
        .collect();

    // Dots are of no object: they are where something of the net passes.
    let dots = drawing.items.iter().enumerate();
    let dots = dots.filter_map(|(number, item)| match (item.layer, &item.figure) {
        (Layer::Junction, Figure::Circle { center, .. }) => Some((*center, number)),
        _ => None,
    });
    let dots: HashMap<Point, usize> = dots.collect();
    let index = PointIndex::new(dots.iter().map(|(&at, &number)| (at, number)));
    for wire in wires {
        for (_, number) in index.on(wire) {
            items[number] = true;
        }
    }
    for number in 0..items.len() {
        if let (true, Layer::Pin, Figure::Line { from, .. }) = (
            items[number],
            drawing.items[number].layer,
            &drawing.items[number].figure,
        ) && let Some(&dot) = dots.get(from)
        {
            items[dot] = true;
        }
    }
    items
}
