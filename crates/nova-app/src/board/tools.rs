//! The tools of the board, in the column on its left.

use eframe::egui::{self, Button, ComboBox, Key, Modifiers};
use nova_core::units::format_mm;
use nova_core::{Layer, PenKind, Project};
use nova_layout::{BoardEditor, BoardTool, DrawnAs};

use crate::app::{Action, NovaApp};
use crate::language::Texts;

/// The tools with their keys, in the order they are listed.
const TOOLS: [(&str, ToolKind); 11] = [
    ("Esc", ToolKind::Select),
    ("X", ToolKind::Route),
    ("V", ToolKind::Via),
    ("H", ToolKind::Hole),
    ("`", ToolKind::Highlight),
    ("L", ToolKind::Pen(PenKind::Line)),
    ("A", ToolKind::Pen(PenKind::Arc)),
    ("C", ToolKind::Pen(PenKind::Circle)),
    ("B", ToolKind::Pen(PenKind::Box)),
    ("G", ToolKind::Pen(PenKind::Polygon)),
    ("T", ToolKind::Pen(PenKind::Text)),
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

/// What a tool is for, whatever is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ToolKind {
    Select,
    Route,
    Via,
    Hole,
    Highlight,
    Pen(PenKind),
}

impl ToolKind {
    fn of(tool: &BoardTool) -> Self {
        match tool {
            BoardTool::Select => ToolKind::Select,
            BoardTool::Route(_) => ToolKind::Route,
            BoardTool::Via => ToolKind::Via,
            BoardTool::Hole => ToolKind::Hole,
            BoardTool::Highlight => ToolKind::Highlight,
            BoardTool::Draw { pen, .. } => ToolKind::Pen(pen.kind()),
        }
    }

    /// Such a tool.
    pub(super) fn tool(self, editor: &BoardEditor, project: &Project, what: DrawnAs) -> BoardTool {
        match self {
            ToolKind::Select => BoardTool::Select,
            ToolKind::Route => BoardTool::Route(None),
            ToolKind::Via => BoardTool::Via,
            ToolKind::Hole => BoardTool::Hole,
            ToolKind::Highlight => BoardTool::Highlight,
            ToolKind::Pen(kind) => editor.pen_tool(project, kind, what),
        }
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
    pub(super) fn can_draw(self, what: DrawnAs) -> bool {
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
            ToolKind::Via => &words.add_via,
            ToolKind::Hole => &words.add_hole,
            ToolKind::Highlight => &texts.tools.highlight,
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

/// The layer on the other side, to which a via leads.
pub(super) fn beyond(layer: Layer) -> Layer {
    match layer {
        Layer::Bottom => Layer::Top,
        _ => Layer::Bottom,
    }
}

impl NovaApp {
    /// The keys that only a board has.
    pub(crate) fn board_keys(&self) -> Vec<(Modifiers, Key, Action)> {
        let Some(page) = self.board_page() else {
            return Vec::new();
        };
        let layers = page.editor.layers();
        let present = (layers.iter()).position(|layer| *layer == page.editor.layer());
        let present = present.unwrap_or_default();
        let next = (present + 1) % layers.len();
        let before = (present + layers.len() - 1) % layers.len();
        let keys = [
            (Key::PageUp, Action::WorkOn(layers[0])),
            (Key::PageDown, Action::WorkOn(layers[layers.len() - 1])),
            (Key::Plus, Action::WorkOn(layers[next])),
            (Key::Minus, Action::WorkOn(layers[before])),
            (Key::Slash, Action::Bend),
            (Key::Enter, Action::Finish),
            // What is under the pointer, without the tool of this key.
            (Key::Backtick, Action::Highlight),
            (Key::K, Action::Lock),
        ];
        let tools = TOOLS.iter().filter_map(|(key, kind)| {
            // Escape does more than to put the tool away.
            let key = Key::from_name(key).filter(|key| *key != Key::Escape)?;
            (kind.can_draw(page.drawn_as)).then_some((key, Action::BoardTool(*kind)))
        });
        let keys = keys.into_iter().chain(tools);
        keys.map(|(key, action)| (Modifiers::NONE, key, action))
            .collect()
    }

    pub(super) fn board_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = self.board_page() else {
            return;
        };
        let texts = &self.texts;
        let present = (!self.is_measuring()).then(|| ToolKind::of(page.editor.tool()));
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (key, kind) in TOOLS {
                if kind == ToolKind::Pen(PenKind::Line) {
                    self.measure_button(ui, actions);
                    ui.separator();
                    let title = ui.label(&texts.board.draw_as).id;
                    ComboBox::from_id_salt("drawn")
                        .width(ui.available_width())
                        .selected_text(drawn_name(page.drawn_as, texts))
                        .show_ui(ui, |ui| {
                            for what in DRAWN {
                                let name = drawn_name(what, texts);
                                if ui.selectable_label(what == page.drawn_as, name).clicked() {
                                    actions.push(Action::DrawAs(what));
                                }
                            }
                        })
                        .response
                        .labelled_by(title);
                }
                let button = Button::selectable(Some(kind) == present, kind.name(texts));
                let button = ui.add_enabled(kind.can_draw(page.drawn_as), button);
                if button.on_hover_text(key).clicked() {
                    actions.push(Action::BoardTool(kind));
                }
            }
        });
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
