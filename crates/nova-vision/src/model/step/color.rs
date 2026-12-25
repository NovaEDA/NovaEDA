//! The colors that things in a file have.

use std::collections::HashMap;

use super::file::{File, Part, Value};
use crate::model::PLAIN;

/// How deep a color may be in a style.
const DEEPEST: usize = 10;

/// How many things a style may be made of.
const MOST: usize = 100;

/// Finds the color of everything that has one.
pub(super) fn read(file: &File) -> HashMap<u64, [u8; 4]> {
    // Many things have the same style.
    let mut styles: HashMap<u64, Option<[u8; 4]>> = HashMap::new();
    let mut colors = HashMap::new();
    // Those that take the place of others are last.
    let all = file.of_kind("STYLED_ITEM");
    let all = all.chain(file.of_kind("OVER_RIDING_STYLED_ITEM"));
    for id in all {
        let Ok(item) = file.part(id) else {
            continue;
        };
        let (Ok(all), Ok(thing)) = (item.links(1), item.link(2)) else {
            continue;
        };
        let color = all.into_iter().find_map(|style| {
            let find = || find(file, style, 0, &mut MOST.clone());
            *styles.entry(style).or_insert_with(find)
        });
        if let Some(color) = color {
            colors.insert(thing, color);
        }
    }
    colors
}

/// Looks for a color in a style and all that it is made of.
fn find(file: &File, id: u64, depth: usize, left: &mut usize) -> Option<[u8; 4]> {
    *left = left.checked_sub(1)?;
    let part = file.part(id).ok()?;
    match part.name {
        "COLOUR_RGB" => rgb(&part),
        "DRAUGHTING_PRE_DEFINED_COLOUR" | "PRE_DEFINED_COLOUR" => match part.values.first()? {
            Value::Text(name) => named(name),
            _ => None,
        },
        // These are of lines, points and texts.
        "CURVE_STYLE" | "POINT_STYLE" | "TEXT_STYLE" | "SYMBOL_STYLE" => None,
        "SURFACE_STYLE_BOUNDARY" | "SURFACE_STYLE_PARAMETER_LINE" => None,
        "SURFACE_STYLE_CONTROL_GRID" | "SURFACE_STYLE_SEGMENTATION_CURVE" => None,
        "SURFACE_STYLE_SILHOUETTE" => None,
        _ if depth < DEEPEST => (part.values.iter()).find_map(|value| match value {
            Value::Link(id) => find(file, *id, depth + 1, left),
            Value::List(values) => {
                let mut links = values.iter().filter_map(Value::link);
                links.find_map(|id| find(file, id, depth + 1, left))
            }
            _ => None,
        }),
        _ => None,
    }
}

fn rgb(part: &Part) -> Option<[u8; 4]> {
    let byte = |at| {
        let part = part.number(at).ok()?;
        Some((part.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    Some([byte(1)?, byte(2)?, byte(3)?, PLAIN[3]])
}

/// The colors that the format has names for.
fn named(name: &[u8]) -> Option<[u8; 4]> {
    let [red, green, blue] = match name {
        b"black" => [0x00, 0x00, 0x00],
        b"red" => [0xff, 0x00, 0x00],
        b"green" => [0x00, 0xff, 0x00],
        b"blue" => [0x00, 0x00, 0xff],
        b"yellow" => [0xff, 0xff, 0x00],
        b"magenta" => [0xff, 0x00, 0xff],
        b"cyan" => [0x00, 0xff, 0xff],
        b"white" => [0xff, 0xff, 0xff],
        _ => return None,
    };
    Some([red, green, blue, PLAIN[3]])
}
