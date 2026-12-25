//! Areas with holes, such as the copper of zones, on the screen.

use std::sync::Arc;

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape};
use nova_core::{Point, slabs_while};
use nova_layout::Island;

use super::View;

/// Areas cut into pieces that can be drawn. That takes much longer than to draw
/// them.
#[derive(Debug)]
pub(crate) struct Areas {
    pieces: Vec<[Point; 4]>,
    /// The pieces on the screen, and how the drawing was shown then.
    mesh: Option<(View, Color32, Arc<Mesh>)>,
}

impl Areas {
    pub(crate) fn new(islands: &[Island]) -> Self {
        Areas::new_while(islands, |_| true).unwrap_or(Areas::EMPTY)
    }

    /// Nothing.
    pub(crate) const EMPTY: Areas = Areas {
        pieces: Vec::new(),
        mesh: None,
    };

    /// Gives up as soon as `goes_on`, which is told how much was done since the
    /// last time, returns `false`.
    pub(crate) fn new_while(
        islands: &[Island],
        mut goes_on: impl FnMut(usize) -> bool,
    ) -> Option<Self> {
        let mut pieces = Vec::new();
        for island in islands {
            let lines: Vec<_> = island.lines().collect();
            pieces.extend(slabs_while(&lines, &mut goes_on)?);
        }
        Some(Areas { pieces, mesh: None })
    }

    pub(crate) fn paint(&mut self, painter: &egui::Painter, view: &View, color: Color32) {
        let known = self.mesh.as_ref();
        let known = known.filter(|(of, was, _)| of == view && *was == color);
        let mesh = match known {
            Some((.., mesh)) => Arc::clone(mesh),
            None => {
                let mesh = Arc::new(mesh_of(&self.pieces, view, color));
                self.mesh = Some((*view, color, Arc::clone(&mesh)));
                mesh
            }
        };
        painter.add(Shape::Mesh(mesh));
    }
}

/// The pieces that are in sight, on the screen.
fn mesh_of(pieces: &[[Point; 4]], view: &View, color: Color32) -> Mesh {
    let seen = view.seen();
    let mut mesh = Mesh::default();
    for piece in pieces {
        let (top, bottom) = (piece[0].y.min(piece[1].y), piece[2].y.max(piece[3].y));
        if bottom < seen.from.y || top > seen.to.y {
            continue;
        }
        let corners: [Pos2; 4] = piece.map(|corner| view.to_screen(corner));
        if !Rect::from_points(&corners).intersects(view.rect()) {
            continue;
        }
        let first = mesh.vertices.len() as u32;
        for corner in corners {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}
