//! `nova export board`: the board as a drawing for people.

use nova_core::Project;
use nova_layout::fab::{Fabrication, Mirror, Overlay, Paper, Scale, on_pages};
use serde_json::json;

use super::write_new_output;
use crate::args::{BoardExport, Mirrored};
use crate::{Outcome, count, open};

/// Writes the board as an SVG picture or a PDF document, as the name of the
/// file says.
pub(crate) fn board(asked: &BoardExport) -> Result<Outcome, String> {
    let output = asked.output.as_path();
    let shown = output.display();
    let ending = output.extension().map(|own| own.to_ascii_lowercase());
    let is_pdf = match ending.as_deref().and_then(|own| own.to_str()) {
        Some("svg") => false,
        Some("pdf") => true,
        _ => return Err(format!("{shown}: the name has to end with .svg or .pdf")),
    };
    if !is_pdf && asked.scale.is_some() {
        return Err("--scale is only for PDF; an SVG picture has its true size".to_string());
    }
    let paper = Paper {
        mirror: match asked.mirror {
            Mirrored::None => Mirror::None,
            Mirrored::Back => Mirror::Back,
            Mirrored::All => Mirror::All,
        },
        is_black: asked.black,
        scale: asked.scale.unwrap_or(Scale::Times(1.0)),
    };
    let project = open(&asked.path)?;
    let fab = Fabrication::new(&project);
    let overlays = wanted(&fab, asked.layers.as_deref())?;
    let pages = on_pages(&overlays, asked.together || !is_pdf);
    let text = match is_pdf {
        true => {
            let pages: Vec<_> = (pages.iter().cloned())
                .map(|own| (title(&project, &own, asked.together), own))
                .collect();
            fab.pdf(&pages, &paper).map_err(|error| error.to_string())?
        }
        false => fab.svg(&overlays, &paper),
    };
    write_new_output(output, text)?;
    let names =
        |overlays: &[Overlay]| -> Vec<String> { overlays.iter().map(Overlay::to_string).collect() };
    let size = match is_pdf {
        true => count(pages.len(), "page"),
        false => count(overlays.len(), "layer"),
    };
    let pages: Vec<_> = pages.iter().map(|own| names(own)).collect();
    Ok(Outcome {
        lines: fab.notes.clone(),
        summary: format!("wrote {shown}: {size}"),
        json: json!({ "file": shown.to_string(), "pages": pages, "notes": fab.notes }),
        found: false,
    })
}

/// The layers with these names, or without any those that have something in
/// them.
fn wanted(fab: &Fabrication, names: Option<&[String]>) -> Result<Vec<Overlay>, String> {
    let known = fab.overlays();
    let Some(names) = names else {
        let known = known.into_iter().filter(|(_, is_any)| *is_any);
        return Ok(known.map(|(overlay, _)| overlay).collect());
    };
    let names = names.iter().map(|name| name.trim());
    let mut wanted = Vec::new();
    for name in names.filter(|name| !name.is_empty()) {
        let mut same = known.iter().map(|(overlay, _)| *overlay);
        let found = same.find(|overlay| overlay.to_string() == name.to_lowercase());
        wanted.push(found.ok_or_else(|| {
            let known: Vec<String> = (known.iter())
                .map(|(overlay, _)| overlay.to_string())
                .collect();
            format!("there is no layer {name:?}, only {}", known.join(", "))
        })?);
    }
    match wanted.is_empty() {
        true => Err("--layers names no layer".to_string()),
        false => Ok(wanted),
    }
}

/// What is written on a page.
fn title(project: &Project, page: &[Overlay], is_together: bool) -> String {
    match page.first() {
        Some(first) if !is_together => format!("{}, {first}", project.name),
        _ => project.name.clone(),
    }
}
