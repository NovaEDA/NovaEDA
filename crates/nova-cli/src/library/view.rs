//! `nova lib list`, `search` and `show`.

use std::path::Path;

use nova_core::units::{format_deg, format_mm};
use nova_core::{Footprint, Land, LandShape, Size};
use nova_parser::parser::sexpr::Keyword;
use serde_json::{Value, json};

use super::{Catalog, Part};
use crate::{Outcome, cell, count, labeled, point_json, point_text, table};

/// Lists every part and footprint.
pub(crate) fn list(path: &Path) -> Result<Outcome, String> {
    let catalog = Catalog::load(path)?;
    let summary = format!(
        "{}, {}",
        count(catalog.parts.len(), "part"),
        count(catalog.footprints.len(), "footprint")
    );
    Ok(rows(&catalog, summary))
}

/// Lists the parts and footprints that have `query` in their name, which
/// includes their groups, in their description or in a tag. Without a path,
/// those of the standard library follow those of the current folder.
pub(crate) fn search(query: &str, path: Option<&Path>) -> Result<Outcome, String> {
    let mut catalog = Catalog::load(path.unwrap_or(Path::new(".")))?;
    let mut standard = match path {
        Some(_) => Catalog::default(),
        None => catalog.beyond(),
    };
    let query = query.to_lowercase();
    let matches = |text: &str| text.to_lowercase().contains(&query);
    for catalog in [&mut catalog, &mut standard] {
        catalog.parts.retain(|part| {
            matches(&part.name)
                || part.info.about.as_deref().is_some_and(matches)
                || part.info.tags.iter().any(|tag| matches(tag))
        });
        catalog.footprints.retain(|(_, footprint)| {
            matches(&footprint.name) || footprint.about.as_deref().is_some_and(matches)
        });
    }
    let of_standard = standard.parts.len() + standard.footprints.len();
    catalog.parts.append(&mut standard.parts);
    catalog.footprints.append(&mut standard.footprints);
    let mut summary = count(catalog.parts.len() + catalog.footprints.len(), "result");
    if of_standard > 0 {
        summary.push_str(&format!(", {of_standard} of them in the standard library"));
    }
    Ok(rows(&catalog, summary))
}

/// Shows all about the parts and footprints called `name`. Without a path,
/// what is not in the current folder is looked for in the standard library.
pub(crate) fn show(name: &str, path: Option<&Path>) -> Result<Outcome, String> {
    let keep = |mut catalog: Catalog| {
        catalog.parts.retain(|part| part.name == name);
        (catalog.footprints).retain(|(_, footprint)| footprint.name == name);
        catalog
    };
    let is_empty = |catalog: &Catalog| catalog.parts.is_empty() && catalog.footprints.is_empty();
    let mut catalog = keep(Catalog::load(path.unwrap_or(Path::new(".")))?);
    if is_empty(&catalog) && path.is_none() {
        catalog = keep(catalog.beyond());
    }
    if is_empty(&catalog) {
        return Err(format!("no part or footprint named {name:?}"));
    }

    let parts = catalog.parts.iter().map(part_lines);
    let footprints = catalog
        .footprints
        .iter()
        .map(|(file, footprint)| footprint_lines(file, footprint));
    let blocks: Vec<_> = parts.chain(footprints).collect();
    Ok(Outcome {
        lines: blocks.join(&String::new()),
        summary: String::new(),
        json: json!({
            "parts": catalog.parts.iter().map(part_json).collect::<Vec<_>>(),
            "footprints": (catalog.footprints.iter())
                .map(|(file, footprint)| footprint_json(file, footprint))
                .collect::<Vec<_>>(),
        }),
        found: false,
    })
}

/// One line for each part, then one for each footprint.
fn rows(catalog: &Catalog, summary: String) -> Outcome {
    let parts: Vec<_> = (catalog.parts.iter())
        .map(|part| {
            vec![
                part.name.clone(),
                cell(part.info.footprint.as_deref()),
                part.info.about.clone().unwrap_or_default(),
            ]
        })
        .collect();
    // The file tells footprints of the same name apart.
    let footprints: Vec<_> = (catalog.footprints.iter())
        .map(|(file, footprint)| {
            let file = file.file_name().unwrap_or_default().to_string_lossy();
            vec![
                "footprint".to_string(),
                footprint.name.clone(),
                cell(footprint.about.as_deref()),
                file.into_owned(),
            ]
        })
        .collect();
    let mut lines = table(&parts);
    lines.extend(table(&footprints));

    Outcome {
        lines,
        summary,
        json: json!({
            "parts": catalog.parts.iter().map(|part| json!({
                "name": part.name,
                "footprint": part.info.footprint,
                "about": part.info.about,
                "tags": part.info.tags,
                "file": part.file.display().to_string(),
            })).collect::<Vec<_>>(),
            "footprints": catalog.footprints.iter().map(|(file, footprint)| json!({
                "name": footprint.name,
                "about": footprint.about,
                "file": file.display().to_string(),
            })).collect::<Vec<_>>(),
        }),
        found: false,
    }
}

/// A word of the files without the `:` some start with.
fn word(value: impl Keyword) -> &'static str {
    value.as_str().trim_start_matches(':')
}

fn part_lines(part: &Part) -> Vec<String> {
    let info = &part.info;
    let mut lines = vec![labeled("name", &part.name)];
    for (label, value) in [
        ("prefix", &info.prefix),
        ("about", &info.about),
        ("footprint", &info.footprint),
    ] {
        lines.extend(value.iter().map(|value| labeled(label, value)));
    }
    if !info.tags.is_empty() {
        lines.push(labeled("tags", &info.tags.join(", ")));
    }
    if let Some(order) = &info.order {
        lines.push(labeled("order", &format!("{} {}", order.maker, order.code)));
    }
    for field in &info.fields {
        let text = format!("{} = {}", field.name, field.value);
        lines.push(labeled("field", &text));
    }
    for link in &info.links {
        let text = match &link.about {
            Some(about) => format!("{} ({about})", link.target),
            None => link.target.clone(),
        };
        lines.push(labeled(word(link.kind), &text));
    }
    for pin in pins(part) {
        let name = pin.name.as_deref().map(|name| format!(" {name}"));
        let name = name.unwrap_or_default();
        let text = format!("{} {}{name}", pin.number, word(pin.kind));
        lines.push(labeled("pin", &text));
    }
    lines.push(labeled("file", &part.file.display().to_string()));
    lines
}

fn part_json(part: &Part) -> Value {
    let info = &part.info;
    json!({
        "name": part.name,
        "prefix": info.prefix,
        "about": info.about,
        "footprint": info.footprint,
        "tags": info.tags,
        "order": info.order.as_ref().map(|order| json!({
            "maker": order.maker,
            "code": order.code,
        })),
        "fields": info.fields.iter().map(|field| json!({
            "name": field.name,
            "value": field.value,
        })).collect::<Vec<_>>(),
        "links": info.links.iter().map(|link| json!({
            "kind": word(link.kind),
            "target": link.target,
            "about": link.about,
        })).collect::<Vec<_>>(),
        "pins": pins(part).map(|pin| json!({
            "number": pin.number,
            "kind": word(pin.kind),
            "name": pin.name,
        })).collect::<Vec<_>>(),
        "file": part.file.display().to_string(),
    })
}

fn pins(part: &Part) -> impl Iterator<Item = &nova_core::Pin> {
    part.info.shapes.iter().filter_map(|shape| match shape {
        nova_core::Shape::Pin(pin) => Some(pin),
        _ => None,
    })
}

fn footprint_lines(file: &Path, footprint: &Footprint) -> Vec<String> {
    let mut lines = vec![labeled("name", &footprint.name)];
    lines.extend(footprint.about.iter().map(|text| labeled("about", text)));
    lines.extend(
        footprint
            .lands
            .iter()
            .map(|land| labeled("land", &land_text(land))),
    );
    for hole in &footprint.holes {
        let text = format!("at {} drill {}", point_text(hole.at), size_text(hole.drill));
        lines.push(labeled("hole", &text));
    }
    if let Some(contour) = &footprint.keepout {
        let text = match contour.as_rectangle() {
            Some(area) => format!("{} to {}", point_text(area.from), point_text(area.to)),
            None => count(contour.corners.len(), "corner"),
        };
        lines.push(labeled("keepout", &text));
    }
    lines.extend(footprint.solid.iter().map(|path| labeled("solid", path)));
    lines.push(labeled("file", &file.display().to_string()));
    lines
}

/// The size of a hole: only its diameter if it is round.
fn size_text(size: Size) -> String {
    let width = format_mm(size.width);
    match size.width == size.height {
        true => width,
        false => format!("{width} {}", format_mm(size.height)),
    }
}

/// Such as `1 smd rect at 0mm 0mm size 0.8mm 0.95mm`.
fn land_text(land: &Land) -> String {
    let (kind, shape) = (word(land.kind), word(land.shape));
    let mut text = format!("{} {kind} {shape} at {}", land.number, point_text(land.at));
    match land.shape {
        LandShape::Polygon => {
            text.push(' ');
            text.push_str(&count(land.outline.corners.len(), "corner"));
        }
        _ => {
            let (width, height) = (format_mm(land.size.width), format_mm(land.size.height));
            text.push_str(&format!(" size {width} {height}"));
        }
    }
    if land.corner > 0 {
        text.push_str(&format!(" corner {}", format_mm(land.corner)));
    }
    if land.turn > 0 {
        text.push_str(&format!(" turn {}", format_deg(land.turn)));
    }
    if let Some(drill) = land.drill {
        text.push_str(&format!(" drill {}", size_text(drill)));
    }
    text
}

fn size_json(size: Size) -> Value {
    json!([format_mm(size.width), format_mm(size.height)])
}

fn footprint_json(file: &Path, footprint: &Footprint) -> Value {
    json!({
        "name": footprint.name,
        "about": footprint.about,
        "lands": footprint.lands.iter().map(|land| json!({
            "number": land.number,
            "kind": word(land.kind),
            "shape": word(land.shape),
            "at": point_json(land.at),
            "size": size_json(land.size),
            "corner": format_mm(land.corner),
            "turn": format_deg(land.turn),
            "drill": land.drill.map(size_json),
        })).collect::<Vec<_>>(),
        "holes": footprint.holes.iter().map(|hole| json!({
            "at": point_json(hole.at),
            "drill": size_json(hole.drill),
        })).collect::<Vec<_>>(),
        "solid": footprint.solid,
        "file": file.display().to_string(),
    })
}
