//! What is typed in the panel beside the footprint.

use nova_core::{Footprint, Hole, Ink, InkShape, Land, LandKind, LandShape, Size};
use nova_layout::{FootprintEditor, Piece, PieceId};
use nova_parser::parser::fp_parser::serialize_fp;

use crate::language::Texts;
use crate::panels::{Reader, Rows, Values};

const KINDS: [LandKind; 3] = [LandKind::Smd, LandKind::Back, LandKind::Thru];

const SHAPES: [LandShape; 4] = [
    LandShape::Rect,
    LandShape::Circle,
    LandShape::Oval,
    LandShape::Polygon,
];

/// What the panel calls a kind of pad.
pub(super) fn kind_name(kind: LandKind, texts: &Texts) -> &str {
    let texts = &texts.footprint;
    match kind {
        LandKind::Smd => &texts.surface,
        LandKind::Back => &texts.back,
        LandKind::Thru => &texts.through,
    }
}

/// The values of a piece, or of the footprint.
pub(super) fn rows_of(editor: &FootprintEditor, id: Option<PieceId>, texts: &Texts) -> Rows {
    let mut rows = Rows::default();
    match id.and_then(|id| editor.piece(id)) {
        None => {
            let footprint = editor.footprint();
            let text = |text: &Option<String>| text.clone().unwrap_or_default();
            rows.text(&texts.details.description, text(&footprint.about));
            rows.text(&texts.footprint.model, text(&footprint.solid));
        }
        Some(Piece::Land(land)) => rows_of_land(&mut rows, &land, texts),
        Some(Piece::Hole(hole)) => {
            rows.point("X", "Y", hole.at);
            size_rows(&mut rows, hole.drill, texts);
            rows.angle(&texts.values.turn, hole.turn);
        }
        Some(Piece::Ink(ink)) => rows_of_ink(&mut rows, &ink, texts),
        Some(Piece::Keepout(contour)) => rows.corners(&contour),
    }
    rows
}

fn size_rows(rows: &mut Rows, size: Size, texts: &Texts) {
    rows.length(&texts.footprint.width, size.width);
    rows.length(&texts.footprint.height, size.height);
}

fn rows_of_land(rows: &mut Rows, land: &Land, texts: &Texts) {
    let words = &texts.footprint;
    rows.text(&texts.details.number, &*land.number);
    rows.choice(&texts.details.kind, &land.kind, &KINDS, |kind| {
        kind_name(*kind, texts)
    });
    rows.choice(&words.shape, &land.shape, &SHAPES, |shape| match shape {
        LandShape::Rect => &words.rectangle,
        LandShape::Circle => &words.round,
        LandShape::Oval => &words.oval,
        LandShape::Polygon => &texts.shapes.polygon,
    });
    rows.point("X", "Y", land.at);
    rows.angle(&texts.values.turn, land.turn);
    if land.shape != LandShape::Polygon {
        size_rows(rows, land.size, texts);
    }
    if land.shape == LandShape::Rect {
        rows.length(&words.corner, land.corner);
    }
    if let Some(drill) = land.drill {
        rows.length(&words.hole_width, drill.width);
        rows.length(&words.hole_height, drill.height);
    }
    rows.corners(&land.outline);
}

pub(crate) fn rows_of_ink(rows: &mut Rows, ink: &Ink, texts: &Texts) {
    let filled = &texts.values.filled;
    if !matches!(ink.shape, InkShape::Text(_)) {
        rows.length(&texts.footprint.line_width, ink.width);
    }
    match &ink.shape {
        InkShape::Line { from, to } => {
            rows.point("X1", "Y1", *from);
            rows.point("X2", "Y2", *to);
        }
        InkShape::Arc { from, over, to } => {
            rows.point("X1", "Y1", *from);
            rows.point("X2", "Y2", *over);
            rows.point("X3", "Y3", *to);
        }
        InkShape::Circle {
            at,
            radius,
            filled: is_filled,
        } => {
            rows.point("X", "Y", *at);
            rows.length(&texts.values.radius, *radius);
            rows.flag(filled, *is_filled);
        }
        InkShape::Polygon {
            contour,
            filled: is_filled,
        } => {
            rows.flag(filled, *is_filled);
            rows.corners(contour);
        }
        InkShape::Text(text) => rows.written(text, texts),
    }
}

/// What the panel calls something that is drawn.
pub(crate) fn shape_name<'t>(shape: &InkShape, texts: &'t Texts) -> &'t str {
    let shapes = &texts.shapes;
    match shape {
        InkShape::Line { .. } => &shapes.line,
        InkShape::Arc { .. } => &shapes.arc,
        InkShape::Circle { .. } => &shapes.circle,
        InkShape::Polygon { .. } => &shapes.polygon,
        InkShape::Text(_) => &shapes.text,
    }
}

/// Puts what was typed into the footprint.
pub(super) fn commit(
    values: &mut Values<PieceId>,
    editor: &mut FootprintEditor,
    texts: &Texts,
) -> Result<(), String> {
    let Some((id, rows)) = values.take(editor.revision()) else {
        return Ok(());
    };
    let mut form = rows.read(texts);
    let Some(id) = id else {
        let (about, solid) = (form.given(), form.given());
        // What a file cannot hold is said now, and not when it is saved.
        let footprint = Footprint {
            about: about.clone(),
            solid: solid.clone(),
            ..editor.footprint().clone()
        };
        serialize_fp(&footprint).map_err(|error| error.to_string())?;
        editor.set_about(about, solid);
        return Ok(());
    };
    let Some(known) = editor.piece(id) else {
        return Ok(());
    };
    let piece = read_piece(&mut form, known)?;
    (editor.set(id, piece)).map_err(|error| error.to_string())
}

fn read_size(form: &mut Reader) -> Result<Size, String> {
    Ok(Size {
        width: form.length()?,
        height: form.length()?,
    })
}

fn read_piece(form: &mut Reader, known: Piece) -> Result<Piece, String> {
    Ok(match known {
        Piece::Land(land) => Piece::Land(read_land(form, land)?),
        Piece::Hole(_) => Piece::Hole(Hole {
            at: form.point()?,
            drill: read_size(form)?,
            turn: form.angle()?,
        }),
        Piece::Ink(ink) => Piece::Ink(read_ink(form, ink)?),
        Piece::Keepout(contour) => Piece::Keepout(form.corners(&contour)?),
    })
}

fn read_land(form: &mut Reader, known: Land) -> Result<Land, String> {
    Ok(Land {
        number: form.text().to_string(),
        kind: form.choice(&KINDS),
        shape: form.choice(&SHAPES),
        at: form.point()?,
        turn: form.angle()?,
        size: match known.shape {
            LandShape::Polygon => known.size,
            _ => read_size(form)?,
        },
        corner: match known.shape {
            LandShape::Rect => form.length()?,
            _ => known.corner,
        },
        drill: match known.drill {
            Some(_) => Some(read_size(form)?),
            None => None,
        },
        outline: form.corners(&known.outline)?,
    })
}

pub(crate) fn read_ink(form: &mut Reader, known: Ink) -> Result<Ink, String> {
    let ink = read_sketch(form, known)?;
    // Only what is filled can do without a line around it.
    if !ink.shape.is_filled() {
        form.is_more(ink.width)?;
    }
    Ok(ink)
}

/// The same for a sheet, on which a line of no width is as wide as others.
pub(crate) fn read_sketch(form: &mut Reader, known: Ink) -> Result<Ink, String> {
    let width = match known.shape {
        InkShape::Text(_) => known.width,
        _ => form.gap()?,
    };
    let shape = match known.shape {
        InkShape::Line { .. } => InkShape::Line {
            from: form.point()?,
            to: form.point()?,
        },
        InkShape::Arc { .. } => InkShape::Arc {
            from: form.point()?,
            over: form.point()?,
            to: form.point()?,
        },
        InkShape::Circle { .. } => InkShape::Circle {
            at: form.point()?,
            radius: form.size()?,
            filled: form.flag(),
        },
        InkShape::Polygon { contour, .. } => InkShape::Polygon {
            filled: form.flag(),
            contour: form.corners(&contour)?,
        },
        InkShape::Text(_) => InkShape::Text(form.written()?),
    };
    Ok(Ink { shape, width })
}
