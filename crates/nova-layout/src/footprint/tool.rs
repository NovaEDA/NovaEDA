//! What a click on the drawing of a footprint does.

use nova_core::{Contour, Hole, Ink, InkShape, Land, LandKind, Pen, PenKind, Point, snap};

use super::piece::{even, marks_of};
use super::{FootprintEditor, MM, Piece, PieceId};
use crate::{Mark, Place};

/// How wide a new line of ink is, if there is none to go by.
const INK: i64 = 120_000;

/// The tool for drawing a footprint that is in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum FootprintTool {
    /// Selects what is clicked.
    #[default]
    Select,
    /// Places lands like this one, numbered one after the other. See
    /// [`FootprintEditor::land_tool`].
    Land(Land),
    /// Places holes without copper.
    Hole,
    /// Draws figures. See [`FootprintEditor::pen_tool`].
    Draw {
        /// What draws them.
        pen: Pen,
        /// Whether the figure is the area that the part takes, and not ink.
        keepout: bool,
    },
}

impl FootprintEditor {
    /// The tool in hand.
    pub fn tool(&self) -> &FootprintTool {
        &self.tool
    }

    /// Takes a tool in hand.
    pub fn set_tool(&mut self, tool: FootprintTool) {
        self.tool = tool;
    }

    /// The tool that places lands like the last one of a kind.
    pub fn land_tool(&self, kind: LandKind) -> FootprintTool {
        FootprintTool::Land(self.next_land(kind))
    }

    /// The tool that draws figures with ink, or the area of the part. Letters
    /// are as high as those of the last text.
    pub fn pen_tool(&self, kind: PenKind, keepout: bool) -> FootprintTool {
        let mut texts = (self.footprint().ink.iter()).filter_map(|ink| match &ink.shape {
            InkShape::Text(text) => Some(text.size),
            _ => None,
        });
        FootprintTool::Draw {
            pen: Pen::new(kind, texts.next_back().unwrap_or(MM)),
            keepout,
        }
    }

    /// Clicks at a point with the tool in hand. `tolerance` is how near counts
    /// as on, and `add` adds to the selection or takes from it.
    pub fn click(&mut self, at: Point, tolerance: i64, add: bool) {
        let on_grid = snap(at, self.grid());
        let piece = match &mut self.tool {
            FootprintTool::Select => {
                let hit = self.hit(at, tolerance);
                let mut selection = match add {
                    true => self.selection().clone(),
                    false => Default::default(),
                };
                if let Some(id) = hit
                    && !selection.remove(&id)
                {
                    selection.insert(id);
                }
                self.select(selection);
                return;
            }
            FootprintTool::Draw { pen, keepout } => {
                let keepout = *keepout;
                pen.click(on_grid)
                    .and_then(|shape| self.drawn(shape, keepout))
            }
            FootprintTool::Land(land) => Some(Piece::Land(Land {
                at: on_grid,
                ..land.clone()
            })),
            FootprintTool::Hole => Some(Piece::Hole(self.next_hole(on_grid))),
        };
        // Every piece that a tool makes can be saved.
        let Some(Ok(id)) = piece.map(|piece| self.add(piece)) else {
            return;
        };
        // Its values can then be changed right away.
        if matches!(id, PieceId::Land(_) | PieceId::Hole(_)) {
            self.select([id]);
        }
    }

    /// What a click at the cursor would put there, to show under it.
    pub fn preview(&self, cursor: Point) -> Vec<Mark> {
        let at = snap(cursor, self.grid());
        let pieces = match &self.tool {
            FootprintTool::Select => Vec::new(),
            FootprintTool::Land(land) => vec![Piece::Land(Land { at, ..land.clone() })],
            FootprintTool::Hole => vec![Piece::Hole(self.next_hole(at))],
            // The lines to the points that there are show as ink.
            FootprintTool::Draw { pen, .. } => (pen.preview(at).into_iter())
                .filter_map(|shape| self.drawn(shape, false))
                .collect(),
        };
        (pieces.iter())
            .flat_map(|piece| marks_of(piece, &Place::LIBRARY))
            .collect()
    }

    /// Steps back: gives up the figure that is begun, or else puts the tool
    /// away, or else clears the selection.
    pub fn cancel(&mut self) {
        if let FootprintTool::Draw { pen, .. } = &mut self.tool
            && pen.cancel()
        {
            return;
        }
        if std::mem::take(&mut self.tool) == FootprintTool::Select {
            self.select([]);
        }
    }

    /// The piece that a figure makes.
    fn drawn(&self, shape: InkShape, keepout: bool) -> Option<Piece> {
        if keepout {
            return match shape {
                InkShape::Polygon { contour, .. } => Some(Piece::Keepout(contour)),
                InkShape::Circle { at, radius, .. } => {
                    Some(Piece::Keepout(Contour::circle(at, radius)))
                }
                _ => None,
            };
        }
        let last = self.footprint().ink.iter().rfind(|ink| ink.width > 0);
        let width = last.map_or(INK, |ink| ink.width);
        Some(Piece::Ink(Ink { shape, width }))
    }

    fn next_hole(&self, at: Point) -> Hole {
        let last = self.footprint().holes.last().copied();
        let hole = last.unwrap_or(Hole {
            at,
            drill: even(MM),
            turn: 0,
        });
        Hole { at, ..hole }
    }
}
