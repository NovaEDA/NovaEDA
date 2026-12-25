//! The results of a simulation as curves: how they are drawn, and how the
//! pointer goes along them.

use eframe::egui::{
    self, Align2, Color32, FontId, PointerButton, Pos2, Rect, Role, Sense, Shape, Stroke, Vec2,
    WidgetInfo,
};
use nova_sim::{Unit, Waves, write_value};

use super::axis::{Range, Ticks, ticks, ticks_of_powers, written};
use super::curve::{Curve, clipped};

/// The colors of the curves on a light and on a dark ground. Those that follow
/// one another differ for everyone, also for who sees few colors.
const COLORS: [[u32; 2]; 8] = [
    [0x25_7d_e0, 0x33_8c_ed],
    [0xf4_72_30, 0xe7_66_24],
    [0x00_b8_94, 0x00_a8_88],
    [0xf2_a6_00, 0xd2_8e_05],
    [0xee_7f_ac, 0xe2_4d_8b],
    [0x00_8a_17, 0x0a_ac_23],
    [0x6a_4c_e2, 0x98_87_ef],
    [0xec_46_47, 0xeb_62_63],
];

/// The room for what is written on the left of the curves and below them.
const LEFT: f32 = 58.0;
const BELOW: f32 = 38.0;
/// The room on the other sides, and between curves of other units.
const APART: f32 = 12.0;

/// How far the pointer goes at least to choose a part.
const LEAST_DRAG: f32 = 12.0;

/// How close to the marker a click takes it away.
const CLOSE: f32 = 5.0;

/// Something that was looked at.
#[derive(Debug)]
pub(super) struct Line {
    pub name: String,
    pub is_shown: bool,
}

/// Curves along the same axis. Those of the same unit are drawn together, and
/// others below them.
#[derive(Debug)]
pub(super) struct Plot {
    /// What the axis is, such as `time`.
    name: String,
    unit: Unit,
    /// Whether [`Plot::along`] has the powers of ten of the values.
    is_logarithmic: bool,
    /// The values of the axis. They grow.
    along: Vec<f64>,
    whole: Range,
    range: Range,
    pub lines: Vec<Line>,
    curves: Vec<Curve>,
    /// The part that is shown of the values of a unit, if it is not all.
    heights: Vec<(Unit, Range)>,
    /// The place that is compared with where the pointer is.
    marker: Option<f64>,
    pointer: Option<f64>,
    /// Where the pointer began to choose a part.
    start: Option<Pos2>,
}

/// The curves of one unit on the screen.
#[derive(Debug, Clone, Copy)]
struct Pane {
    unit: Unit,
    area: Rect,
    range: Range,
}

/// The part of the axis and of the values of a unit that is to be shown.
type Part = (Option<Range>, Option<(Unit, Range)>);

impl Plot {
    /// The curves of results, if they are along something.
    pub(super) fn new(waves: &Waves) -> Option<Self> {
        let axis = waves.axis.as_ref()?;
        let is_logarithmic = axis.is_logarithmic();
        let is_falling = axis.values.last() < axis.values.first();
        let in_order = |mut values: Vec<f64>| {
            if is_falling {
                values.reverse();
            }
            values
        };
        let along = match is_logarithmic {
            true => axis.values.iter().map(|value| value.log10()).collect(),
            false => axis.values.clone(),
        };
        let along = in_order(along);
        let whole = Range::of(along.iter().copied())?;
        let whole = match whole.width() > 0.0 {
            true => whole,
            false => whole.with_room(),
        };
        let mut lines = Vec::new();
        let mut curves = Vec::new();
        for (number, trace) in waves.traces.iter().enumerate() {
            lines.push(Line {
                name: trace.name.clone(),
                // More could not be told apart by their colors.
                is_shown: number < COLORS.len(),
            });
            let phases = trace.values.phases();
            let unit = match phases {
                Some(_) => Unit::Decibel,
                None => trace.unit,
            };
            let sizes = in_order(trace.values.sizes());
            curves.push(Curve::new(number, unit, sizes));
            if let Some(phases) = phases {
                curves.push(Curve::new(number, Unit::Degree, in_order(phases)));
            }
        }
        Some(Plot {
            name: axis.name.clone(),
            unit: axis.unit,
            is_logarithmic,
            along,
            whole,
            range: whole,
            lines,
            curves,
            heights: Vec::new(),
            marker: None,
            pointer: None,
            start: None,
        })
    }

    /// Shows the same part of the same curves as another plot, as far as they
    /// are there.
    pub(super) fn look_as(&mut self, other: Plot) {
        let names = |plot: &Plot| plot.lines.iter().map(|line| line.name.clone()).collect();
        let (own, others): (Vec<String>, Vec<String>) = (names(self), names(&other));
        if own != others || self.name != other.name {
            return;
        }
        self.lines = other.lines;
        self.heights = other.heights;
        self.marker = other.marker;
        if other.range != other.whole {
            self.range = other.range.inside(self.whole);
        }
    }

    /// Shows everything.
    pub(super) fn fit(&mut self) {
        self.range = self.whole;
        self.heights.clear();
    }

    /// Shows so many times as much of the axis.
    pub(super) fn zoom(&mut self, times: f64) {
        let about = self.pointer.unwrap_or(self.range.at(0.5));
        self.range = self.range.zoomed(about, times).inside(self.whole);
    }

    /// Takes the marker away.
    pub(super) fn unmark(&mut self) {
        self.marker = None;
    }

    fn is_shown(&self, curve: &Curve) -> bool {
        self.lines[curve.trace].is_shown
    }

    /// The areas for the units of what is shown, one below the other.
    fn panes(&self, rect: Rect) -> Vec<Pane> {
        let mut panes: Vec<(Unit, Option<Range>)> = Vec::new();
        for curve in self.curves.iter().filter(|curve| self.is_shown(curve)) {
            match panes.iter_mut().find(|(unit, _)| *unit == curve.unit) {
                Some((_, range)) => {
                    let both = [*range, curve.range].into_iter().flatten();
                    *range = both.reduce(Range::with);
                }
                None => panes.push((curve.unit, curve.range)),
            }
        }
        let count = panes.len() as f32;
        let inside = Rect::from_min_max(
            rect.min + Vec2::new(LEFT, APART),
            rect.max - Vec2::new(APART, BELOW),
        );
        let height = (inside.height() - (count - 1.0) * APART) / count;
        if inside.width() < 1.0 || height < 1.0 {
            return Vec::new();
        }
        let areas = panes.into_iter().zip(0_u16..);
        let areas = areas.map(|((unit, range), number)| {
            let top = inside.top() + f32::from(number) * (height + APART);
            let chosen = self.heights.iter().find(|(known, _)| *known == unit);
            let whole = range.unwrap_or(Range { from: 0.0, to: 0.0 });
            Pane {
                unit,
                area: Rect::from_min_size(
                    Pos2::new(inside.left(), top),
                    Vec2::new(inside.width(), height),
                ),
                range: chosen.map_or(whole.with_room(), |(_, range)| *range),
            }
        });
        areas.collect()
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, name: &str) {
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, name));
        let panes = self.panes(rect);
        self.follow_pointer(ui, &response, &panes);
        // What was done is seen at once.
        self.paint(ui, rect, &self.panes(rect));
    }

    /// Where on the axis a place of the screen is.
    fn along_at(&self, area: Rect, x: f32) -> f64 {
        let part = (x - area.left()) / area.width();
        self.range.at(f64::from(part))
    }

    fn across(&self, area: Rect, along: f64) -> f32 {
        area.left() + (self.range.place(along) * f64::from(area.width())) as f32
    }

    fn follow_pointer(&mut self, ui: &egui::Ui, response: &egui::Response, panes: &[Pane]) {
        self.pointer = None;
        let Some(Pane { area, .. }) = panes.first().copied() else {
            return;
        };
        let pane_at = |y: f32| {
            let below = panes.iter().rev().find(|pane| y >= pane.area.top());
            *below.unwrap_or(&panes[0])
        };
        if let Some(at) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            let times = f64::from(zoom * (scroll.y / 200.0).exp()).recip();
            if at.x < area.left() {
                let pane = pane_at(at.y);
                let value = pane.value_at(at.y);
                if times != 1.0 {
                    self.set_height(pane.unit, pane.range.zoomed(value, times));
                }
            } else {
                let about = self.along_at(area, at.x);
                let part = -f64::from(scroll.x / area.width());
                let range = self.range.zoomed(about, times).shifted(part);
                self.range = range.inside(self.whole);
            }
        }
        let is_moving = [PointerButton::Secondary, PointerButton::Middle]
            .into_iter()
            .any(|button| response.dragged_by(button));
        if is_moving {
            let moved = response.drag_delta();
            let part = -f64::from(moved.x / area.width());
            self.range = self.range.shifted(part).inside(self.whole);
            let at = ui.input(|input| input.pointer.press_origin());
            if let Some(pane) = at.map(|at| pane_at(at.y))
                && self.heights.iter().any(|(unit, _)| *unit == pane.unit)
            {
                let part = f64::from(moved.y / pane.area.height());
                self.set_height(pane.unit, pane.range.shifted(part));
            }
        }
        if response.drag_started_by(PointerButton::Primary) {
            self.start = ui.input(|input| input.pointer.press_origin());
        }
        if response.drag_stopped_by(PointerButton::Primary)
            && let Some(start) = self.start.take()
            && let Some(end) = ui.input(|input| input.pointer.latest_pos())
        {
            let (range, height) = self.chosen(pane_at(start.y), start, end);
            if let Some(range) = range {
                self.range = range.inside(self.whole);
            }
            if let Some((unit, range)) = height {
                self.set_height(unit, range);
            }
        }
        if let Some(at) = response.hover_pos().filter(|at| at.x >= area.left()) {
            let is_clicked = response.clicked_by(PointerButton::Primary);
            let place = self.along_at(area, at.x);
            self.pointer = (at.x <= area.right()).then_some(place);
            let known = self.marker.map(|marker| self.across(area, marker));
            let is_close = known.is_some_and(|x| (x - at.x).abs() <= CLOSE);
            if is_clicked {
                self.marker = self.pointer.filter(|_| !is_close);
            }
        }
        if response.double_clicked() {
            self.fit();
        }
    }

    fn set_height(&mut self, unit: Unit, range: Range) {
        self.heights.retain(|(known, _)| *known != unit);
        self.heights.push((unit, range));
    }

    /// What is chosen if the pointer goes from one point to another. If it
    /// only went along one of the axes, the other one stays as it is.
    fn chosen(&self, pane: Pane, start: Pos2, end: Pos2) -> Part {
        let area = pane.area;
        let (start, end) = (area.clamp(start), area.clamp(end));
        let chosen = Rect::from_two_pos(start, end);
        let range = Range {
            from: self.along_at(area, chosen.left()),
            to: self.along_at(area, chosen.right()),
        };
        let height = Range {
            from: pane.value_at(chosen.bottom()),
            to: pane.value_at(chosen.top()),
        };
        (
            (chosen.width() >= LEAST_DRAG).then_some(range),
            (chosen.height() >= LEAST_DRAG).then_some((pane.unit, height)),
        )
    }

    fn paint(&self, ui: &egui::Ui, rect: Rect, panes: &[Pane]) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
        let Some(last) = panes.last() else {
            return;
        };
        let text = visuals.weak_text_color();
        let grid = visuals.widgets.noninteractive.bg_stroke.color;
        let (strong, faint) = (
            Stroke::new(1.0, grid),
            Stroke::new(1.0, grid.gamma_multiply(0.5)),
        );
        let font = FontId::proportional(11.0);

        let along = self.ticks_along(last.area.width());
        for pane in panes {
            let area = pane.area;
            for at in &along.between {
                painter.vline(self.across(area, *at), area.y_range(), faint);
            }
            for (at, _) in &along.lines {
                painter.vline(self.across(area, *at), area.y_range(), strong);
            }
            let most = (area.height() / 34.0) as usize;
            let up = ticks(pane.range, pane.unit, most.clamp(2, 10));
            for (value, written) in &up.lines {
                let y = pane.height_of(*value);
                painter.hline(area.x_range(), y, strong);
                let at = Pos2::new(area.left() - 6.0, y);
                painter.text(at, Align2::RIGHT_CENTER, written, font.clone(), text);
            }
            painter.rect_stroke(area, 0.0, strong, egui::StrokeKind::Outside);
            for curve in &self.curves {
                if curve.unit == pane.unit && self.is_shown(curve) {
                    let color = color(curve.trace, visuals.dark_mode);
                    self.paint_curve(&painter, *pane, curve, color);
                }
            }
            let corner = area.left_top() + Vec2::new(6.0, 4.0);
            painter.text(corner, Align2::LEFT_TOP, &up.unit, font.clone(), text);
        }
        let bottom = last.area.bottom();
        for (at, written) in &along.lines {
            let written = painter.layout_no_wrap(written.clone(), font.clone(), text);
            let x = self.across(last.area, *at) - written.size().x / 2.0;
            // The last one would not end inside.
            let x = x.min(rect.right() - written.size().x - 2.0);
            painter.galley(Pos2::new(x, bottom + 5.0), written, text);
        }
        let title = match &*along.unit {
            "" => self.name.clone(),
            unit => format!("{} ({unit})", self.name),
        };
        let at = Pos2::new(last.area.center().x, rect.bottom() - 4.0);
        painter.text(at, Align2::CENTER_BOTTOM, title, font, text);
        self.paint_places(ui, &painter, panes);
    }

    fn ticks_along(&self, width: f32) -> Ticks {
        let most = ((width / 80.0) as usize).max(2);
        match self.is_logarithmic {
            true => ticks_of_powers(self.range, self.unit, most),
            false => ticks(self.range, self.unit, most),
        }
    }

    fn paint_curve(&self, painter: &egui::Painter, pane: Pane, curve: &Curve, color: Color32) {
        let area = pane.area;
        let points = curve.outline(&self.along, self.range, area.width().ceil() as usize);
        // Counted from the corner, as a number of the screen is not exact
        // enough for what is far outside.
        let (width, height) = (f64::from(area.width()), f64::from(area.height()));
        let points = points.into_iter().map(|[at, value]| {
            let up = pane.range.place(value);
            [self.range.place(at) * width, (1.0 - up) * height]
        });
        let points: Vec<[f64; 2]> = points.collect();
        let stroke = Stroke::new(1.6, color);
        for line in clipped(&points, [0.0, 0.0], [width, height]) {
            let line = line.into_iter();
            let line = line.map(|[x, y]| area.min + Vec2::new(x as f32, y as f32));
            draw(painter, line.collect(), stroke, curve.trace);
        }
    }

    /// The marker, where the pointer is, and the part it is choosing.
    fn paint_places(&self, ui: &egui::Ui, painter: &egui::Painter, panes: &[Pane]) {
        let visuals = ui.visuals();
        let line = Stroke::new(1.0, visuals.text_color());
        for Pane { area, .. } in panes {
            if let Some(marker) = self.marker {
                let x = self.across(*area, marker);
                if area.x_range().contains(x) {
                    let ends = [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())];
                    painter.extend(Shape::dashed_line(&ends, line, 5.0, 4.0));
                }
            }
        }
        if let Some(start) = self.start {
            let from = |y: f32| panes.iter().rev().find(move |pane| y >= pane.area.top());
            let pane = from(start.y).unwrap_or(&panes[0]);
            if let Some(end) = ui.input(|input| input.pointer.latest_pos()) {
                let (range, height) = self.chosen(*pane, start, end);
                let mut chosen = pane.area;
                if let Some(Range { from, to }) = range {
                    chosen.min.x = self.across(pane.area, from);
                    chosen.max.x = self.across(pane.area, to);
                }
                if let Some((_, Range { from, to })) = height {
                    chosen.min.y = pane.height_of(to);
                    chosen.max.y = pane.height_of(from);
                }
                if range.is_some() || height.is_some() {
                    let fill = visuals.selection.bg_fill.gamma_multiply(0.35);
                    painter.rect_filled(chosen, 0.0, fill);
                }
            }
            return;
        }
        let Some(pointer) = self.pointer else {
            return;
        };
        for pane in panes {
            let x = self.across(pane.area, pointer);
            painter.vline(x, pane.area.y_range(), line);
            for curve in self.curves.iter().filter(|curve| self.is_shown(curve)) {
                let value = curve.at(&self.along, pointer);
                let value = value.filter(|value| value.is_finite());
                let Some(value) = value.filter(|_| curve.unit == pane.unit) else {
                    continue;
                };
                let y = pane.height_of(value);
                if pane.area.y_range().contains(y) {
                    let at = Pos2::new(x, y);
                    painter.circle_filled(at, 5.5, visuals.extreme_bg_color);
                    let color = color(curve.trace, visuals.dark_mode);
                    painter.circle_filled(at, 4.0, color);
                }
            }
        }
    }

    /// The value of the axis at a place, and how much one dot more or less is.
    fn real(&self, along: f64) -> (f64, f64) {
        let dot = self.range.width() / 1000.0;
        match self.is_logarithmic {
            true => {
                let value = 10_f64.powf(along);
                (value, value * (10_f64.powf(dot) - 1.0))
            }
            false => (along, dot),
        }
    }

    /// Where the pointer is, or else the marker, such as `1.250 ms`.
    pub(super) fn place(&self) -> Option<String> {
        let (value, dot) = self.real(self.pointer.or(self.marker)?);
        Some(written(value, dot, self.unit))
    }

    /// Whether there is a marker.
    pub(super) fn is_marked(&self) -> bool {
        self.marker.is_some()
    }

    /// How far the pointer is from the marker. Of a time, also how often that
    /// is in a second.
    pub(super) fn distance(&self) -> Option<String> {
        let (from, _) = self.real(self.marker?);
        let (to, dot) = self.real(self.pointer?);
        let text = written(to - from, dot, self.unit);
        Some(match self.unit {
            Unit::Second if to != from => {
                let often = write_value((to - from).abs().recip(), Unit::Hertz);
                format!("{text} ({often})")
            }
            _ => text,
        })
    }

    fn curves_of(&self, line: usize) -> impl Iterator<Item = &Curve> {
        self.curves.iter().filter(move |curve| curve.trace == line)
    }

    /// The values of a line where the pointer is, or else the marker.
    pub(super) fn values(&self, line: usize) -> Option<String> {
        let place = self.pointer.or(self.marker)?;
        let values = self.curves_of(line).map(|curve| {
            let value = curve.at(&self.along, place)?;
            Some(write_value(value, curve.unit))
        });
        Some(values.collect::<Option<Vec<_>>>()?.join(", "))
    }

    /// How much more the values are where the pointer is than at the marker.
    pub(super) fn differences(&self, line: usize) -> Option<String> {
        let (from, to) = (self.marker?, self.pointer?);
        let values = self.curves_of(line).map(|curve| {
            let value = curve.at(&self.along, to)? - curve.at(&self.along, from)?;
            Some(write_value(value, curve.unit))
        });
        Some(values.collect::<Option<Vec<_>>>()?.join(", "))
    }

    /// The lowest and the highest value of a line.
    pub(super) fn extremes(&self, line: usize) -> Option<(String, String)> {
        let curve = self.curves_of(line).next()?;
        let Range { from, to } = curve.range?;
        Some((write_value(from, curve.unit), write_value(to, curve.unit)))
    }
}

impl Pane {
    fn height_of(self, value: f64) -> f32 {
        let up = self.range.place(value) * f64::from(self.area.height());
        self.area.bottom() - up as f32
    }

    fn value_at(self, y: f32) -> f64 {
        let up = (self.area.bottom() - y) / self.area.height();
        self.range.at(f64::from(up))
    }
}

/// Draws a part of a line. Where the colors begin again, it is dashed.
fn draw(painter: &egui::Painter, points: Vec<Pos2>, stroke: Stroke, line: usize) {
    let (dash, gap) = match line / COLORS.len() {
        0 => {
            painter.add(Shape::line(points, stroke));
            return;
        }
        1 => (6.0, 3.0),
        _ => (2.0, 3.0),
    };
    painter.extend(Shape::dashed_line(&points, stroke, dash, gap));
}

/// Shows what a line looks like.
pub(super) fn paint_key(painter: &egui::Painter, area: Rect, line: usize, is_dark: bool) {
    let stroke = Stroke::new(2.5, color(line, is_dark));
    draw(
        painter,
        vec![area.left_center(), area.right_center()],
        stroke,
        line,
    );
}

/// The color of a line, which stays the same whichever others are shown.
fn color(line: usize, is_dark: bool) -> Color32 {
    let [_, red, green, blue] = COLORS[line % COLORS.len()][usize::from(is_dark)].to_be_bytes();
    Color32::from_rgb(red, green, blue)
}
