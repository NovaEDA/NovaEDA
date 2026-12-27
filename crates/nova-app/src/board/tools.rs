//! The tools of the board, in the column on its left.

use eframe::egui::{self, Button, ComboBox};
use nova_core::units::format_mm;
use nova_core::{Layer, Measure, PenKind, Project};
use nova_layout::{BoardEditor, BoardTool, DrawnAs, RouteMode, Tuning};

use crate::app::{Action, NovaApp};
use crate::keys::Deed;
use crate::language::{BoardTexts, Texts};
use crate::panels::on_hover;

/// The tools with their keys, in the order they are listed.
const TOOLS: [(Deed, ToolKind); 15] = [
    (Deed::Cancel, ToolKind::Select),
    (Deed::Route, ToolKind::Route),
    (Deed::Pair, ToolKind::Pair),
    (Deed::Tune, ToolKind::Tune),
    (Deed::Via, ToolKind::Via),
    (Deed::Hole, ToolKind::Hole),
    (Deed::Swap, ToolKind::Swap),
    (Deed::Highlight, ToolKind::Highlight),
    (Deed::Dimension, ToolKind::Dimension),
    (Deed::Line, ToolKind::Pen(PenKind::Line)),
    (Deed::Arc, ToolKind::Pen(PenKind::Arc)),
    (Deed::Circle, ToolKind::Pen(PenKind::Circle)),
    (Deed::Box, ToolKind::Pen(PenKind::Box)),
    (Deed::Polygon, ToolKind::Pen(PenKind::Polygon)),
    (Deed::BoardText, ToolKind::Pen(PenKind::Text)),
];

/// What a figure can become, in the order it is listed.
const DRAWN: [DrawnAs; 5] = [
    DrawnAs::Ink,
    DrawnAs::Note,
    DrawnAs::Zone,
    DrawnAs::Keepout,
    DrawnAs::Edge,
];

/// The widths of tracks there are to choose from, in nanometers.
const WIDTHS: [i64; 13] = [
    100_000, 127_000, 150_000, 200_000, 250_000, 300_000, 400_000, 500_000, 800_000, 1_000_000,
    1_500_000, 2_000_000, 3_000_000,
];

/// What the tools did last, which they do again.
#[derive(Debug, Clone, Copy)]
pub(super) struct Last {
    /// What became of figures that were drawn.
    pub drawn_as: DrawnAs,
    /// What dimensions measured.
    pub measure: Measure,
    /// Whether they were printed.
    pub is_ink: bool,
    /// How tracks were bent.
    pub how: Tuning,
}

impl Default for Last {
    fn default() -> Self {
        Last {
            drawn_as: DrawnAs::Ink,
            measure: Measure::default(),
            is_ink: false,
            how: Tuning::default(),
        }
    }
}

/// What a tool is for, whatever is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ToolKind {
    Select,
    Route,
    Pair,
    Tune,
    Via,
    Hole,
    Swap,
    Highlight,
    Dimension,
    Pen(PenKind),
}

impl ToolKind {
    fn of(tool: &BoardTool) -> Self {
        match tool {
            BoardTool::Select => ToolKind::Select,
            BoardTool::Route(_) => ToolKind::Route,
            BoardTool::Pair(_) => ToolKind::Pair,
            BoardTool::Tune { .. } => ToolKind::Tune,
            BoardTool::Via => ToolKind::Via,
            BoardTool::Hole => ToolKind::Hole,
            BoardTool::Swap(_) => ToolKind::Swap,
            BoardTool::Highlight => ToolKind::Highlight,
            BoardTool::Measure { .. } => ToolKind::Dimension,
            BoardTool::Draw { pen, .. } => ToolKind::Pen(pen.kind()),
        }
    }

    /// Such a tool, which does what was done with it last.
    pub(super) fn tool(self, editor: &BoardEditor, project: &Project, last: Last) -> BoardTool {
        match self {
            ToolKind::Select => BoardTool::Select,
            ToolKind::Route => BoardTool::Route(None),
            ToolKind::Pair => BoardTool::Pair(None),
            ToolKind::Tune => BoardTool::Tune {
                how: last.how,
                from: None,
            },
            ToolKind::Via => BoardTool::Via,
            ToolKind::Hole => BoardTool::Hole,
            ToolKind::Swap => BoardTool::Swap(None),
            ToolKind::Highlight => BoardTool::Highlight,
            ToolKind::Dimension => editor.measure_tool(last.measure, last.is_ink),
            ToolKind::Pen(kind) => editor.pen_tool(project, kind, last.drawn_as),
        }
    }

    /// The tool that something with a key takes in hand.
    pub(crate) fn with_key(deed: Deed) -> Option<Self> {
        let tool = TOOLS.iter().find(|(own, _)| *own == deed)?;
        Some(tool.1)
    }

    /// The tool to go on with if figures become something else from now on.
    pub(super) fn for_drawing(tool: &BoardTool, what: DrawnAs) -> Self {
        match ToolKind::of(tool) {
            kind @ ToolKind::Pen(_) if kind.can_draw(what) => kind,
            _ if what.is_area() => ToolKind::Pen(PenKind::Polygon),
            _ => ToolKind::Pen(PenKind::Line),
        }
    }

    /// Whether what it draws can become this.
    pub(crate) fn can_draw(self, what: DrawnAs) -> bool {
        let is_closed = !matches!(
            self,
            ToolKind::Pen(PenKind::Line | PenKind::Arc | PenKind::Text)
        );
        is_closed || !what.is_area()
    }

    fn name(self, texts: &Texts) -> &str {
        let words = &texts.board;
        match self {
            ToolKind::Select => &texts.tools.select,
            ToolKind::Route => &words.route,
            ToolKind::Pair => &words.route_pair,
            ToolKind::Tune => &words.match_length,
            ToolKind::Via => &words.add_via,
            ToolKind::Hole => &words.add_hole,
            ToolKind::Swap => &words.swap_pins,
            ToolKind::Highlight => &texts.tools.highlight,
            ToolKind::Dimension => &words.dimension,
            ToolKind::Pen(kind) => texts.shapes.of(kind),
        }
    }
}

fn drawn_name(what: DrawnAs, texts: &Texts) -> &str {
    let words = &texts.board;
    match what {
        DrawnAs::Ink => &words.print,
        DrawnAs::Note => &words.a_note,
        DrawnAs::Edge => &words.edge,
        DrawnAs::Zone => &words.zone,
        DrawnAs::Keepout => &words.keepout,
    }
}

/// What the panel says that a dimension measures.
pub(super) fn measure_name(measure: Measure, words: &BoardTexts) -> &str {
    match measure {
        Measure::Level => &words.level,
        Measure::Upright => &words.upright,
        Measure::Direct => &words.direct,
        Measure::Radius => &words.radius,
        Measure::Diameter => &words.diameter,
    }
}

/// The layer on the other side, to which a via leads.
pub(super) fn beyond(layer: Layer) -> Layer {
    match layer {
        Layer::Bottom => Layer::Top,
        _ => Layer::Bottom,
    }
}

impl NovaApp {
    pub(super) fn board_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = self.board_page() else {
            return;
        };
        let texts = &self.texts;
        let present = (!self.is_measuring()).then(|| ToolKind::of(page.editor.tool()));
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (deed, kind) in TOOLS {
                if kind == ToolKind::Pen(PenKind::Line) {
                    self.measure_button(ui, actions);
                    ui.separator();
                    let title = ui.label(&texts.board.draw_as).id;
                    ComboBox::from_id_salt("drawn")
                        .width(ui.available_width())
                        .selected_text(drawn_name(page.last.drawn_as, texts))
                        .show_ui(ui, |ui| {
                            for what in DRAWN {
                                let name = drawn_name(what, texts);
                                if ui
                                    .selectable_label(what == page.last.drawn_as, name)
                                    .clicked()
                                {
                                    actions.push(Action::DrawAs(what));
                                }
                            }
                        })
                        .response
                        .labelled_by(title);
                }
                let button = Button::selectable(Some(kind) == present, kind.name(texts));
                let button = ui.add_enabled(kind.can_draw(page.last.drawn_as), button);
                let keys = self.settings.keys.text(ui.ctx(), deed);
                if on_hover(button, &keys).clicked() {
                    actions.push(Action::BoardTool(kind));
                }
                if Some(kind) == present && kind == ToolKind::Dimension {
                    self.choose_measure(ui, actions);
                }
                if Some(kind) == present && matches!(kind, ToolKind::Route | ToolKind::Pair) {
                    self.choose_mode(ui, actions);
                }
                if Some(kind) == present && kind == ToolKind::Tune {
                    self.choose_bends(ui, actions);
                }
            }
        });
    }

    /// What the dimensions that are written measure, and whether they are
    /// printed. It is in the column of the tools, as the board would move if
    /// the row above it became longer.
    fn choose_measure(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(BoardTool::Measure {
            measure, is_ink, ..
        }) = self.board_editor().map(BoardEditor::tool)
        else {
            return;
        };
        let texts = &self.texts.board;
        let title = ui.label(&texts.measure_as).id;
        ComboBox::from_id_salt("measures")
            .width(ui.available_width())
            .selected_text(measure_name(*measure, texts))
            .show_ui(ui, |ui| {
                for other in Measure::ALL {
                    let name = measure_name(other, texts);
                    if ui.selectable_label(other == *measure, name).clicked() {
                        actions.push(Action::MeasureAs(other, *is_ink));
                    }
                }
            })
            .response
            .labelled_by(title);
        let mut is_ink = *is_ink;
        if ui.checkbox(&mut is_ink, &texts.printed).changed() {
            actions.push(Action::MeasureAs(*measure, is_ink));
        }
    }

    /// What a track does where something is in its way.
    fn choose_mode(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let title = ui.label(&self.texts.board.in_its_way).id;
        let mut mode = self.settings.mode;
        let list = ComboBox::from_id_salt("mode").width(ui.available_width());
        if modes(ui, list, title, &mut mode, &self.texts.board) {
            actions.push(Action::SetMode(mode));
        }
    }

    /// A list of widths for new tracks.
    pub(super) fn choose_width(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.board_editor() else {
            return;
        };
        let texts = &self.texts.board;
        // With a space before the unit, for reading.
        let name = |width: Option<i64>| match width {
            Some(width) => format_mm(width).replace("mm", " mm"),
            None => texts.by_rules.clone(),
        };
        let title = ui.label(&texts.track_width).id;
        ComboBox::from_id_salt("width")
            .width(96.0)
            // All of them are seen at once.
            .height(400.0)
            .selected_text(name(editor.width()))
            .show_ui(ui, |ui| {
                for width in [None].into_iter().chain(WIDTHS.map(Some)) {
                    if (ui.selectable_label(width == editor.width(), name(width))).clicked() {
                        actions.push(Action::SetWidth(width));
                    }
                }
            })
            .response
            .labelled_by(title);
    }
}

/// A list of all that a track can do where something is in its way. Returns
/// whether another one was chosen.
pub(crate) fn modes(
    ui: &mut egui::Ui,
    list: ComboBox,
    title: egui::Id,
    mode: &mut RouteMode,
    texts: &BoardTexts,
) -> bool {
    let name = |mode: RouteMode| match mode {
        RouteMode::Stop => &texts.stop,
        RouteMode::Around => &texts.go_around,
        RouteMode::Push => &texts.push_aside,
    };
    let before = *mode;
    list.selected_text(name(before))
        .show_ui(ui, |ui| {
            for other in [RouteMode::Stop, RouteMode::Around, RouteMode::Push] {
                ui.selectable_value(mode, other, name(other));
            }
        })
        .response
        .labelled_by(title);
    *mode != before
}
