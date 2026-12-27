//! What is typed in the panel beside the board.

use std::collections::BTreeSet;

use nova_core::{
    Barred, Board, Caption, Command, Dimension, Drawing, Hatch, Hole, Joint, Keepout, Layer,
    Measure, Object, Part, Plane, Project, Side, Size, Track, Via, Zone, whole,
};
use nova_layout::{BoardEditor, BoardItem, Step, caption_of};
use nova_parser::parser::pcb_parser::serialize_pcb;

use super::tools::measure_name;
use crate::footprint::{read_ink, rows_of_ink, shape_name};
use crate::language::{BoardTexts, Texts};
use crate::panels::{Reader, Rows, Values};

const SIDES: [Side; 2] = [Side::Top, Side::Bottom];

/// Where a dimension can be.
const PRINTED: [Plane; 3] = [Plane::Ink(Side::Top), Plane::Ink(Side::Bottom), Plane::Note];

/// The bridges that lead to a pad if nothing else is said.
const SPOKE: i64 = 250_000;

/// The lines that a zone is filled with are at least that wide if nothing else
/// is said.
const LINE: i64 = 250_000;

/// What the panel calls a layer of copper.
pub(super) fn layer_name(layer: Layer, texts: &BoardTexts) -> String {
    match layer {
        Layer::Top => texts.top.clone(),
        Layer::Bottom => texts.bottom.clone(),
        Layer::Inner(number) => texts.inner.replace("{number}", &number.to_string()),
    }
}

/// The ways in which a zone goes to its pads, without their sizes.
const JOINTS: [Joint; 3] = [
    Joint::Solid,
    Joint::Thermal { gap: 0, spoke: 0 },
    Joint::Apart,
];

fn kind_of(joint: Joint) -> Joint {
    match joint {
        Joint::Thermal { .. } => Joint::Thermal { gap: 0, spoke: 0 },
        other => other,
    }
}

/// Where a drawing can be.
fn planes(board: &Board) -> Vec<Plane> {
    let ink = SIDES.map(Plane::Ink);
    let copper = board.copper().map(Plane::Copper);
    copper.chain(ink).chain([Plane::Note]).collect()
}

fn plane_name(plane: Plane, texts: &BoardTexts) -> String {
    match plane {
        Plane::Copper(layer) => layer_name(layer, texts),
        Plane::Ink(Side::Top) => texts.ink_top.clone(),
        Plane::Ink(Side::Bottom) => texts.ink_bottom.clone(),
        Plane::Note => texts.note.clone(),
    }
}

/// The heading of the panel for an item.
pub(super) fn title(project: &Project, item: BoardItem, texts: &Texts) -> String {
    let words = &texts.board;
    let object = match item {
        BoardItem::Outline => return words.outline.clone(),
        BoardItem::Caption(id) => {
            let reference = (project.board.parts.get(&id)).map_or("", |part| &part.reference);
            return words.reference.replace("{name}", reference);
        }
        BoardItem::Object(id) => nova_layout::object_of(&project.board, id),
    };
    match object {
        Some(Object::Part(part)) => words.part.replace("{name}", &part.reference),
        Some(Object::Track(_)) => words.track.clone(),
        Some(Object::Via(_)) => words.via.clone(),
        Some(Object::Zone(_)) => words.zone.clone(),
        Some(Object::Keepout(area)) if area.barred.is_empty() => {
            words.area.replace("{name}", &area.name)
        }
        Some(Object::Keepout(_)) => words.keepout.clone(),
        Some(Object::Hole(_)) => texts.footprint.hole.clone(),
        Some(Object::Cut(_)) => words.cut.clone(),
        Some(Object::Drawing(drawing)) => shape_name(&drawing.ink.shape, texts).to_string(),
        Some(Object::Dimension(_)) => words.dimension.clone(),
        _ => texts.group.title.clone(),
    }
}

/// The value that the symbol of a part has in a variant, if it is on a sheet.
fn value_of(project: &Project, part: &Part, variant: Option<&str>) -> Option<String> {
    let id = part.symbol?;
    if let Some(symbol) = project.schematic.symbols.get(&id) {
        return Some(symbol.value_in(variant).to_string());
    }
    // One on a sheet that a block shows has another ID there.
    let whole = whole(&project.schematic);
    let symbol = whole.schematic.symbols.get(&id)?;
    Some(symbol.value_in(variant).to_string())
}

/// The values of an item, of which that of a part is the one in a variant.
pub(super) fn rows_of(
    project: &Project,
    item: BoardItem,
    variant: Option<&str>,
    texts: &Texts,
) -> Rows {
    let mut rows = Rows::default();
    let board = &project.board;
    let words = &texts.board;
    let object = match item {
        BoardItem::Outline => {
            if let Some(outline) = &board.outline {
                rows.corners(outline);
            }
            return rows;
        }
        BoardItem::Caption(id) => {
            if let Some(caption) = board.parts.get(&id).and_then(|part| part.caption) {
                rows.point("X", "Y", caption.at);
                rows.length(&texts.values.size, caption.size);
                rows.angle(&texts.values.turn, caption.turn);
            }
            return rows;
        }
        BoardItem::Object(id) => {
            if let Some(group) = board.groups.get(&id) {
                rows.text(&texts.group.name, &group.name);
                return rows;
            }
            nova_layout::object_of(board, id)
        }
    };
    match object {
        Some(Object::Part(part)) => {
            rows.text(&texts.properties.reference, &*part.reference);
            if let Some(value) = value_of(project, &part, variant) {
                rows.text(&texts.properties.value, value);
            }
            rows.point("X", "Y", part.at);
            rows.angle(&texts.values.turn, part.turn);
            side_row(&mut rows, part.side, words);
            rows.flag(&words.print_reference, part.caption.is_some());
            rows.flag(&words.locked, part.locked);
        }
        Some(Object::Track(track)) => {
            net_row(&mut rows, &track.net, texts);
            layer_row(&mut rows, &words.layer, track.layer, board, words);
            rows.length(&texts.footprint.width, track.width);
            rows.point("X1", "Y1", track.from);
            rows.point("X2", "Y2", track.to);
        }
        Some(Object::Via(via)) => {
            net_row(&mut rows, &via.net, texts);
            rows.point("X", "Y", via.at);
            rows.length(&texts.values.size, via.size);
            rows.length(&texts.footprint.hole, via.drill);
            layer_row(&mut rows, &words.from_layer, via.from, board, words);
            layer_row(&mut rows, &words.to_layer, via.to, board, words);
        }
        Some(Object::Zone(zone)) => rows_of_zone(&mut rows, &zone, board, texts),
        Some(Object::Keepout(keepout)) => {
            rows.text(&texts.setup.name, &*keepout.name);
            layer_flags(&mut rows, &keepout.layers, board, words);
            for barred in Barred::ALL {
                rows.flag(barred_name(barred, words), keepout.barred.contains(&barred));
            }
            rows.corners(&keepout.contour);
        }
        Some(Object::Hole(hole)) => {
            rows.point("X", "Y", hole.at);
            rows.length(&texts.footprint.width, hole.drill.width);
            rows.length(&texts.footprint.height, hole.drill.height);
            rows.angle(&texts.values.turn, hole.turn);
        }
        Some(Object::Cut(contour)) => rows.corners(&contour),
        Some(Object::Drawing(drawing)) => {
            plane_row(&mut rows, drawing.plane, &planes(board), words);
            if let Plane::Copper(_) = drawing.plane {
                net_row(&mut rows, &drawing.net, texts);
            }
            rows_of_ink(&mut rows, &drawing.ink, texts);
        }
        Some(Object::Dimension(dimension)) => {
            plane_row(&mut rows, dimension.plane, &PRINTED, words);
            let measure = &dimension.measure;
            rows.choice(&words.measures, measure, &Measure::ALL, |measure| {
                measure_name(*measure, words)
            });
            rows.point("X1", "Y1", dimension.from);
            rows.point("X2", "Y2", dimension.to);
            rows.length(&words.away, dimension.away);
            rows.length(&words.letters, dimension.size);
            rows.length(&texts.footprint.line_width, dimension.width);
        }
        _ => {}
    }
    rows
}

fn plane_row(rows: &mut Rows, plane: Plane, planes: &[Plane], words: &BoardTexts) {
    let names: Vec<String> = planes
        .iter()
        .map(|plane| plane_name(*plane, words))
        .collect();
    let name = |plane: &Plane| {
        let place = planes.iter().position(|known| known == plane);
        place.map_or("", |place| names[place].as_str())
    };
    rows.choice(&words.layer, &plane, planes, name);
}

fn net_row(rows: &mut Rows, net: &Option<String>, texts: &Texts) {
    rows.text(&texts.details.net, net.clone().unwrap_or_default());
}

fn side_row(rows: &mut Rows, side: Side, words: &BoardTexts) {
    rows.choice(&words.side, &side, &SIDES, |side| match side {
        Side::Top => &words.top,
        Side::Bottom => &words.bottom,
    });
}

fn layer_row(rows: &mut Rows, title: &str, layer: Layer, board: &Board, words: &BoardTexts) {
    let layers: Vec<Layer> = board.copper().collect();
    let names: Vec<String> = layers
        .iter()
        .map(|layer| layer_name(*layer, words))
        .collect();
    let name = |layer: &Layer| {
        let place = layers.iter().position(|known| known == layer);
        place.map_or("", |place| names[place].as_str())
    };
    rows.choice(title, &layer, &layers, name);
}

fn layer_flags(rows: &mut Rows, on: &BTreeSet<Layer>, board: &Board, words: &BoardTexts) {
    for layer in board.copper() {
        let name = layer_name(layer, words);
        let title = words.on_layer.replace("{name}", &name);
        rows.flag(&title, on.contains(&layer));
    }
}

fn barred_name(barred: Barred, words: &BoardTexts) -> &str {
    match barred {
        Barred::Tracks => &words.no_tracks,
        Barred::Vias => &words.no_vias,
        Barred::Lands => &words.no_pads,
        Barred::Fill => &words.no_fill,
        Barred::Parts => &words.no_parts,
    }
}

fn rows_of_zone(rows: &mut Rows, zone: &Zone, board: &Board, texts: &Texts) {
    let words = &texts.board;
    net_row(rows, &zone.net, texts);
    layer_flags(rows, &zone.layers, board, words);
    rows.length(&words.clearance, zone.clearance);
    rows.length(&words.least_width, zone.width);
    let joint = kind_of(zone.joint);
    rows.choice(&words.pads, &joint, &JOINTS, |joint| match joint {
        Joint::Solid => &words.solid,
        Joint::Thermal { .. } => &words.thermal,
        Joint::Apart => &words.apart,
    });
    if let Joint::Thermal { gap, spoke } = zone.joint {
        rows.length(&words.gap, gap);
        rows.length(&words.spoke, spoke);
    }
    rows.text(&words.rank, zone.rank.to_string());
    rows.flag(&words.hatched, zone.hatch.is_some());
    if let Some(hatch) = zone.hatch {
        rows.length(&words.line_width, hatch.width);
        rows.length(&words.line_gap, hatch.gap);
        rows.angle(&words.line_turn, hatch.turn);
    }
    rows.corners(&zone.contour);
}

/// What puts the values that were typed on the board, if any were.
pub(super) fn commit(
    values: &mut Values<BoardItem>,
    editor: &BoardEditor,
    project: &Project,
    variant: Option<&str>,
    texts: &Texts,
) -> Result<Option<Step>, String> {
    let Some((Some(item), rows)) = values.take(editor.revision()) else {
        return Ok(None);
    };
    let mut form = rows.read(texts);
    if let Some(id) = item.id().filter(|id| project.board.groups.contains_key(id)) {
        return Ok(editor.rename_group(project, id, form.text()));
    }
    let part = item.id().and_then(|id| project.board.parts.get(&id));
    if let Some(part) = part.filter(|_| matches!(item, BoardItem::Object(_))) {
        return commit_part(&mut form, editor, project, (item, part), variant, texts);
    }
    let Some(command) = read(&mut form, project, item, texts)? else {
        return Ok(None);
    };
    check(&command, project)?;
    Ok(editor.set(project, item, command))
}

/// The same for a part, whose reference and value go to its symbol too.
fn commit_part(
    form: &mut Reader,
    editor: &BoardEditor,
    project: &Project,
    (item, part): (BoardItem, &Part),
    variant: Option<&str>,
    texts: &Texts,
) -> Result<Option<Step>, String> {
    let reference = form.text().trim().to_string();
    if reference.is_empty() && !part.reference.is_empty() {
        return Err(texts.board.no_reference.clone());
    }
    let before = value_of(project, part, variant);
    let value = before.as_ref().map(|_| form.text().to_string());
    let value = value.filter(|value| Some(value) != before.as_ref());
    let Some(Command::Replace(id, Object::Part(part))) = read(form, project, item, texts)? else {
        return Ok(None);
    };
    let part = Part { reference, ..part };
    check(&Command::Replace(id, Object::Part(part.clone())), project)?;
    let value = value.as_deref().map(|value| (value, variant));
    Ok(editor.set_part(project, id, part, value))
}

/// What a file cannot hold is said now, and not when the board is saved.
fn check(command: &Command, project: &Project) -> Result<(), String> {
    let mut board = Board {
        layers: project.board.layers,
        ..Board::default()
    };
    match command.clone() {
        Command::SetOutline(outline) => board.outline = outline,
        Command::Replace(id, object) => match object {
            Object::Part(part) => drop(board.parts.insert(id, part)),
            Object::Track(track) => drop(board.tracks.insert(id, track)),
            Object::Via(via) => drop(board.vias.insert(id, via)),
            Object::Zone(zone) => drop(board.zones.insert(id, zone)),
            Object::Keepout(keepout) => drop(board.keepouts.insert(id, keepout)),
            Object::Hole(hole) => drop(board.holes.insert(id, hole)),
            Object::Cut(contour) => drop(board.cuts.insert(id, contour)),
            Object::Drawing(drawing) => drop(board.drawings.insert(id, drawing)),
            Object::Dimension(dimension) => drop(board.dimensions.insert(id, dimension)),
            _ => {}
        },
        _ => {}
    }
    match serialize_pcb(&board) {
        Ok(_) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn read(
    form: &mut Reader,
    project: &Project,
    item: BoardItem,
    texts: &Texts,
) -> Result<Option<Command>, String> {
    let board = &project.board;
    let id = match item {
        BoardItem::Outline => {
            let Some(outline) = &board.outline else {
                return Ok(None);
            };
            return Ok(Some(Command::SetOutline(Some(form.corners(outline)?))));
        }
        BoardItem::Caption(id) => {
            let Some(part) = board.parts.get(&id) else {
                return Ok(None);
            };
            let caption = Caption {
                at: form.point()?,
                size: form.size()?,
                turn: form.angle()?,
            };
            let part = Part {
                caption: Some(caption),
                ..part.clone()
            };
            return Ok(Some(Command::Replace(id, Object::Part(part))));
        }
        BoardItem::Object(id) => id,
    };
    let layers: Vec<Layer> = board.copper().collect();
    let object = match nova_layout::object_of(board, id) {
        Some(Object::Part(part)) => {
            let part = Part {
                at: form.point()?,
                turn: form.angle()?,
                side: form.choice(&SIDES),
                caption: match (form.flag(), part.caption) {
                    (false, _) => None,
                    (true, Some(caption)) => Some(caption),
                    (true, None) => Some(caption_of(project, &part)),
                },
                locked: form.flag(),
                ..part
            };
            Object::Part(part)
        }
        Some(Object::Track(_)) => Object::Track(Track {
            net: form.given(),
            layer: form.choice(&layers),
            width: form.size()?,
            from: form.point()?,
            to: form.point()?,
        }),
        Some(Object::Via(_)) => Object::Via(read_via(form, &layers, texts)?),
        Some(Object::Zone(zone)) => Object::Zone(read_zone(form, &zone, &layers, texts)?),
        Some(Object::Keepout(known)) => {
            let keepout = Keepout {
                name: form.text().to_string(),
                layers: read_layers(form, &layers, texts)?,
                barred: (Barred::ALL.into_iter()).filter(|_| form.flag()).collect(),
                contour: form.corners(&known.contour)?,
            };
            if keepout.barred.is_empty() && keepout.name.is_empty() {
                return Err(texts.board.bars_nothing.clone());
            }
            Object::Keepout(keepout)
        }
        Some(Object::Hole(_)) => Object::Hole(Hole {
            at: form.point()?,
            drill: Size {
                width: form.size()?,
                height: form.size()?,
            },
            turn: form.angle()?,
        }),
        Some(Object::Cut(contour)) => Object::Cut(form.corners(&contour)?),
        Some(Object::Drawing(drawing)) => {
            let plane = form.choice(&planes(board));
            let net = match drawing.plane {
                Plane::Copper(_) => form.given(),
                _ => None,
            };
            Object::Drawing(Drawing {
                plane,
                net: net.filter(|_| matches!(plane, Plane::Copper(_))),
                ink: read_ink(form, drawing.ink)?,
            })
        }
        Some(Object::Dimension(_)) => Object::Dimension(Dimension {
            plane: form.choice(&PRINTED),
            measure: form.choice(&Measure::ALL),
            from: form.point()?,
            to: form.point()?,
            away: form.length()?,
            size: form.size()?,
            width: form.size()?,
        }),
        _ => return Ok(None),
    };
    Ok(Some(Command::Replace(id, object)))
}

fn read_layers(
    form: &mut Reader,
    layers: &[Layer],
    texts: &Texts,
) -> Result<BTreeSet<Layer>, String> {
    let on: BTreeSet<Layer> = layers.iter().copied().filter(|_| form.flag()).collect();
    match on.is_empty() {
        true => Err(texts.board.no_layer.clone()),
        false => Ok(on),
    }
}

fn read_via(form: &mut Reader, layers: &[Layer], texts: &Texts) -> Result<Via, String> {
    let net = form.given();
    let at = form.point()?;
    let (size, drill) = (form.size()?, form.size()?);
    if drill >= size {
        return Err(texts.board.wide_hole.clone());
    }
    let (from, to) = (form.choice(layers), form.choice(layers));
    if from == to {
        return Err(texts.board.same_layer.clone());
    }
    Ok(Via {
        at,
        size,
        drill,
        from: from.min(to),
        to: from.max(to),
        net,
    })
}

fn read_zone(
    form: &mut Reader,
    known: &Zone,
    layers: &[Layer],
    texts: &Texts,
) -> Result<Zone, String> {
    let net = form.given();
    let on = read_layers(form, layers, texts)?;
    let (clearance, width) = (form.gap()?, form.size()?);
    let kind = form.choice(&JOINTS);
    let sizes = match known.joint {
        Joint::Thermal { .. } => Some((form.size()?, form.size()?)),
        _ => None,
    };
    let joint = match kind {
        Joint::Thermal { .. } => {
            let (gap, spoke) = sizes.unwrap_or((clearance.max(1), width.max(SPOKE)));
            Joint::Thermal { gap, spoke }
        }
        other => other,
    };
    let rank = form.text().to_string();
    let is_hatched = form.flag();
    let hatch = match known.hatch {
        Some(_) => Hatch {
            width: form.size()?,
            gap: form.size()?,
            turn: form.angle()?,
        },
        None => Hatch {
            width: width.max(LINE),
            gap: 2 * width.max(LINE),
            turn: 45_000,
        },
    };
    let no_rank = || texts.board.no_rank.replace("{text}", &rank);
    Ok(Zone {
        net,
        layers: on,
        clearance,
        width,
        joint,
        rank: rank.parse().map_err(|_| no_rank())?,
        hatch: is_hatched.then_some(hatch),
        contour: form.corners(&known.contour)?,
    })
}
