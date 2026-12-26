//! Measuring how far things are apart.

use eframe::egui::{self, Align2, Color32, FontId, PointerButton, Pos2, Stroke, Vec2};
use nova_core::units::format_mm;
use nova_core::{Point, distance};

use crate::app::{Action, NovaApp};
use crate::canvas::View;
use crate::language::Texts;

/// How long the lines across the ends are to each side, in points.
const END: f32 = 6.0;

/// A way that is measured, once it has begun and ended.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Ruler {
    from: Option<Point>,
    to: Option<Point>,
}

impl Ruler {
    /// Lets the pointer say where to measure, by two clicks or by a drag.
    /// `spot` finds what is meant near a point. Returns where that is for the
    /// pointer.
    pub(crate) fn follow(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: &View,
        spot: impl Fn(Point) -> Point,
    ) -> Option<Point> {
        let near = |position: Pos2| spot(view.to_sheet(position));
        let cursor = response.hover_pos().map(near);
        let at = response.interact_pointer_pos().map(near);
        if response.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|input| input.pointer.press_origin());
            *self = Ruler {
                from: origin.map(near),
                to: None,
            };
        } else if response.drag_stopped_by(PointerButton::Primary) {
            self.to = at.filter(|at| Some(*at) != self.from);
        } else if response.clicked_by(PointerButton::Primary) {
            *self = match self {
                Ruler {
                    from: Some(from),
                    to: None,
                } => Ruler {
                    from: Some(*from),
                    to: at,
                },
                _ => Ruler { from: at, to: None },
            };
        }
        cursor.or(at)
    }

    /// Gives up what is measured. Returns whether there was something.
    fn clear(&mut self) -> bool {
        std::mem::take(self) != Ruler::default()
    }

    /// The way from its begin to its end, or to the pointer.
    fn way(&self, cursor: Option<Point>) -> Option<(Point, Point)> {
        Some((self.from?, self.to.or(cursor)?))
    }

    /// How long the way is that was measured last.
    pub(crate) fn result(&self, texts: &Texts) -> Option<String> {
        self.way(None).map(|(from, to)| written(from, to, texts))
    }

    /// Draws the way, and where a click would be.
    pub(crate) fn paint(
        &self,
        painter: &egui::Painter,
        view: &View,
        cursor: Option<Point>,
        texts: &Texts,
    ) {
        let color = Color32::from_rgb(0x2a, 0x9d, 0xf4);
        let stroke = Stroke::new(1.5, color);
        if let Some(cursor) = cursor.filter(|_| self.way(None).is_none()) {
            painter.circle_stroke(view.to_screen(cursor), 4.0, stroke);
        }
        let Some((from, to)) = self.way(cursor) else {
            return;
        };
        let ends = [view.to_screen(from), view.to_screen(to)];
        painter.line_segment(ends, stroke);
        let across = (ends[1] - ends[0]).normalized().rot90() * END;
        for end in ends {
            painter.line_segment([end - across, end + across], stroke);
        }
        let font = FontId::proportional(13.0);
        let text = painter.layout_no_wrap(written(from, to, texts), font, Color32::WHITE);
        let at = ends[1] + Vec2::new(14.0, -14.0);
        let area = Align2::LEFT_BOTTOM.anchor_size(at, text.size());
        // It stays in sight at the ends of the canvas.
        let seen = painter.clip_rect().shrink(6.0);
        let left = area.min.x.min(seen.right() - area.width()).max(seen.left());
        let top = area.min.y.max(seen.top());
        let area = area.translate(Pos2::new(left, top) - area.min);
        painter.rect_filled(area.expand(4.0), 3.0, Color32::from_black_alpha(210));
        painter.galley(area.min, text, Color32::WHITE);
    }
}

/// How long a way is, also along each axis, and where it leads.
fn written(from: Point, to: Point, texts: &Texts) -> String {
    let length = |length: i64| format_mm(length).replace("mm", "");
    let [x, y] = [to.x.saturating_sub(from.x), to.y.saturating_sub(from.y)];
    // To a tenth of a micrometer, as roots do not end.
    let away = (distance(from, to) / 100.0).round() as i64 * 100;
    // Counter-clockwise from the right, as things are turned.
    let angle = (-y as f64).atan2(x as f64).to_degrees();
    let angle = format!("{:.1}", if angle < 0.0 { angle + 360.0 } else { angle });
    (texts.ruler.result)
        .replace("{length}", &length(away))
        .replace("{x}", &length(x.saturating_abs()))
        .replace("{y}", &length(y.saturating_abs()))
        .replace("{angle}", angle.trim_end_matches('0').trim_end_matches('.'))
}

impl NovaApp {
    /// Takes the ruler in hand or puts it away. Returns `false` if the action
    /// is about something else, which may need the pointer for itself.
    pub(crate) fn perform_on_ruler(&mut self, action: &Action) -> bool {
        match action {
            Action::Measure => {
                self.here.ruler = match self.here.ruler {
                    None => Some(Ruler::default()),
                    Some(_) => None,
                };
                return true;
            }
            Action::Cancel => {
                let Some(ruler) = &mut self.here.ruler else {
                    return false;
                };
                if !ruler.clear() {
                    self.here.ruler = None;
                }
                return true;
            }
            Action::Tool(_)
            | Action::ChooseSymbol
            | Action::NewBlock
            | Action::TakeOut(..)
            | Action::BoardTool(_)
            | Action::Draw(_)
            | Action::DrawAs(_)
            | Action::MeasureAs(..)
            | Action::SymbolTool(_)
            | Action::FootprintTool(_)
            | Action::EditSymbol(_)
            | Action::EditFootprint(_)
            | Action::ClosePage => self.here.ruler = None,
            _ => {}
        }
        false
    }

    /// Draws what is measured on a canvas.
    pub(crate) fn paint_ruler(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: &View,
        cursor: Option<Point>,
    ) {
        if let Some(ruler) = &self.here.ruler {
            let painter = ui.painter_at(response.rect);
            ruler.paint(&painter, view, cursor, &self.texts);
        }
    }

    /// Whether the pointer measures.
    pub(crate) fn is_measuring(&self) -> bool {
        self.here.ruler.is_some()
    }
}
