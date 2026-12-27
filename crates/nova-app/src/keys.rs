//! The keys that do something, which the user can change.

use std::collections::BTreeMap;

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use nova_core::{LabelKind, PenKind};
use nova_layout::{DrawnAs, FanOut};
use nova_schematic::Tool;
use serde::{Deserialize, Serialize};

use crate::app::{Action, NovaApp, Page, Window};
use crate::board::ToolKind;
use crate::language::Texts;

/// What is worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Sheet,
    Board,
    Symbol,
    Footprint,
    /// Files for a factory.
    Plots,
    /// The board in three dimensions.
    Scene,
    /// The simulations of the design.
    Simulation,
}

const EVERYWHERE: &[Place] = &[
    Place::Sheet,
    Place::Board,
    Place::Symbol,
    Place::Footprint,
    Place::Plots,
    Place::Scene,
    Place::Simulation,
];
const DESIGN: &[Place] = &[Place::Sheet, Place::Board];
/// The design, and what is shown of it in the place of its drawings.
const ALL_DESIGN: &[Place] = &[Place::Sheet, Place::Board, Place::Scene, Place::Simulation];
const DRAWN: &[Place] = &[Place::Board, Place::Symbol, Place::Footprint];
const ALL_DRAWN: &[Place] = &[Place::Sheet, Place::Board, Place::Symbol, Place::Footprint];

/// What keys are listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    /// Files and the window. These work while something is typed, and with
    /// nothing open.
    Files,
    /// The sheet and the board. These work while something is typed.
    Design,
    Edit,
    Sheet,
    Board,
    Draw,
}

impl Section {
    pub(crate) const ALL: [Section; 6] = [
        Section::Files,
        Section::Design,
        Section::Edit,
        Section::Sheet,
        Section::Board,
        Section::Draw,
    ];

    pub(crate) fn name(self, texts: &Texts) -> &str {
        let (words, menu) = (&texts.settings, &texts.menu);
        match self {
            Section::Files => &words.files,
            Section::Design => &menu.design,
            Section::Edit => &menu.edit,
            Section::Sheet => &texts.sheet.name,
            Section::Board => &texts.board.canvas,
            Section::Draw => &words.drawing,
        }
    }
}

/// Makes the list of everything that can have a key: its name in the settings,
/// what it is listed under, where it works, and its keys at first.
macro_rules! deeds {
    ($($deed:ident: $section:ident, $places:expr, [$($keys:literal),*];)*) => {
        /// Something that can have a key.
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum Deed {
            $($deed,)*
        }

        impl Deed {
            pub(crate) const ALL: &[Deed] = &[$(Deed::$deed,)*];

            pub(crate) fn section(self) -> Section {
                match self {
                    $(Deed::$deed => Section::$section,)*
                }
            }

            fn places(self) -> &'static [Place] {
                match self {
                    $(Deed::$deed => $places,)*
                }
            }

            /// Its keys if the user did not say otherwise.
            fn first_keys(self) -> Vec<KeyboardShortcut> {
                let keys: &[&str] = match self {
                    $(Deed::$deed => &[$($keys),*],)*
                };
                keys.iter().filter_map(|keys| read(keys)).collect()
            }
        }
    };
}

deeds! {
    New: Files, EVERYWHERE, ["Ctrl+N"];
    Open: Files, EVERYWHERE, ["Ctrl+O"];
    Save: Files, EVERYWHERE, ["Ctrl+S"];
    CloseWindow: Files, EVERYWHERE, ["Ctrl+W"];
    Quit: Files, EVERYWHERE, ["Ctrl+Q"];
    Settings: Files, EVERYWHERE, ["Ctrl+Comma"];
    Keys: Files, EVERYWHERE, ["F1"];

    Find: Design, DESIGN, ["Ctrl+F"];
    ShowBoard: Design, EVERYWHERE, ["Ctrl+B"];
    ShowBoth: Design, EVERYWHERE, ["Ctrl+Shift+B"];
    ShowScene: Design, ALL_DESIGN, ["Alt+3"];
    ShowSimulation: Design, ALL_DESIGN, ["Alt+4"];
    Simulate: Design, &[Place::Simulation], ["F5"];
    UpdateBoard: Design, DESIGN, ["F8"];
    Check: Design, DESIGN, [];
    ListParts: Design, DESIGN, [];
    ListBom: Design, DESIGN, [];
    Fabricate: Design, DESIGN, [];
    Print: Design, &[Place::Board], [];
    BringIn: Design, DESIGN, [];
    AddProject: Design, &[Place::Sheet], [];
    SaveSelected: Design, &[Place::Sheet], [];
    Shape: Design, &[Place::Board], [];

    Undo: Edit, EVERYWHERE, ["Ctrl+Z"];
    Redo: Edit, EVERYWHERE, ["Ctrl+Shift+Z", "Ctrl+Y"];
    Cut: Edit, DESIGN, ["Ctrl+X"];
    Copy: Edit, DESIGN, ["Ctrl+C"];
    Paste: Edit, DESIGN, ["Ctrl+V"];
    Duplicate: Edit, ALL_DRAWN, ["Ctrl+D"];
    Repeat: Edit, DRAWN, ["Ctrl+T"];
    Delete: Edit, EVERYWHERE, ["Delete", "Backspace"];
    SelectAll: Edit, EVERYWHERE, ["Ctrl+A"];
    Group: Edit, DESIGN, ["Ctrl+G"];
    Ungroup: Edit, DESIGN, ["Ctrl+Shift+G"];
    Rotate: Edit, EVERYWHERE, ["R"];
    Flip: Edit, EVERYWHERE, ["F"];
    Cancel: Edit, EVERYWHERE, ["Escape"];
    Measure: Edit, EVERYWHERE, ["M"];
    Highlight: Edit, DESIGN, ["Backtick"];
    ZoomIn: Edit, EVERYWHERE, ["Ctrl+Plus", "Ctrl+Equals"];
    ZoomOut: Edit, EVERYWHERE, ["Ctrl+Minus"];
    Fit: Edit, EVERYWHERE, ["Home"];

    Symbol: Sheet, &[Place::Sheet], ["P"];
    Wire: Sheet, &[Place::Sheet], ["W"];
    Label: Sheet, &[Place::Sheet], ["L"];
    GlobalLabel: Sheet, &[Place::Sheet], ["Shift+L"];
    Power: Sheet, &[Place::Sheet], [];
    Ground: Sheet, &[Place::Sheet], [];
    Port: Sheet, &[Place::Sheet], ["Shift+P"];
    NoConnect: Sheet, &[Place::Sheet], ["Q"];
    Bus: Sheet, &[Place::Sheet], ["Shift+W"];
    Block: Sheet, &[Place::Sheet], ["S"];
    GoIn: Sheet, &[Place::Sheet], ["Alt+Down"];
    GoOut: Sheet, &[Place::Sheet], ["Alt+Up"];
    Number: Sheet, DESIGN, [];
    LeadOut: Sheet, &[Place::Sheet], ["O"];
    NewSheet: Sheet, &[Place::Sheet], [];
    ChoosePaper: Sheet, &[Place::Sheet], [];
    NextSheet: Sheet, &[Place::Sheet], ["PageDown"];
    SheetBefore: Sheet, &[Place::Sheet], ["PageUp"];
    SheetLine: Sheet, &[Place::Sheet], ["I"];
    SheetText: Sheet, &[Place::Sheet], ["T"];

    Route: Board, &[Place::Board], ["X"];
    Pair: Board, &[Place::Board], ["Shift+X"];
    Tune: Board, &[Place::Board], ["U"];
    Via: Board, &[Place::Board], ["V"];
    Bend: Board, &[Place::Board], ["Slash"];
    Complete: Board, &[Place::Board], ["E"];
    Finish: Board, &[Place::Board], ["Enter"];
    FanOut: Board, &[Place::Board], ["O"];
    Swap: Board, &[Place::Board], ["S"];
    FrontLayer: Board, &[Place::Board], ["PageUp"];
    BackLayer: Board, &[Place::Board], ["PageDown"];
    NextLayer: Board, &[Place::Board], ["Plus"];
    LayerBefore: Board, &[Place::Board], ["Minus"];
    Lock: Board, &[Place::Board], ["K"];
    BoardText: Board, &[Place::Board], ["T"];
    Dimension: Board, &[Place::Board], ["D"];

    Line: Draw, DRAWN, ["L"];
    Arc: Draw, ALL_DRAWN, ["A"];
    Circle: Draw, ALL_DRAWN, ["C"];
    Box: Draw, ALL_DRAWN, ["B"];
    Polygon: Draw, ALL_DRAWN, ["G"];
    Text: Draw, &[Place::Symbol, Place::Footprint], ["X"];
    Hole: Draw, &[Place::Board, Place::Footprint], ["H"];
    Pin: Draw, &[Place::Symbol], ["P"];
    Pad: Draw, &[Place::Footprint], ["P"];
    ThroughPad: Draw, &[Place::Footprint], ["T"];
    Courtyard: Draw, &[Place::Footprint], ["K"];
}

/// What draws figures on the sheet, in the order it is listed.
pub(crate) const SHEET_PENS: [(Deed, PenKind); 6] = [
    (Deed::SheetLine, PenKind::Line),
    (Deed::Arc, PenKind::Arc),
    (Deed::Circle, PenKind::Circle),
    (Deed::Box, PenKind::Box),
    (Deed::Polygon, PenKind::Polygon),
    (Deed::SheetText, PenKind::Text),
];

impl Deed {
    /// What an action is called here, if it can have a key.
    pub(crate) fn of(action: &Action) -> Option<Self> {
        Some(match action {
            Action::New => Deed::New,
            Action::Open => Deed::Open,
            Action::Save => Deed::Save,
            Action::Quit => Deed::Quit,
            Action::Settings => Deed::Settings,
            Action::ListKeys => Deed::Keys,
            Action::Find => Deed::Find,
            Action::ToggleBoard => Deed::ShowBoard,
            Action::ShowBoth => Deed::ShowBoth,
            Action::CloseWindow => Deed::CloseWindow,
            Action::ToggleScene => Deed::ShowScene,
            Action::ToggleSimulation => Deed::ShowSimulation,
            Action::Simulate => Deed::Simulate,
            Action::UpdateBoard => Deed::UpdateBoard,
            Action::Check => Deed::Check,
            Action::ListParts => Deed::ListParts,
            Action::ListBom => Deed::ListBom,
            Action::Fabricate => Deed::Fabricate,
            Action::Print => Deed::Print,
            Action::BringIn => Deed::BringIn,
            Action::AddProject => Deed::AddProject,
            Action::SaveSelected => Deed::SaveSelected,
            Action::Shape => Deed::Shape,
            Action::Undo => Deed::Undo,
            Action::Redo => Deed::Redo,
            Action::Cut => Deed::Cut,
            Action::Copy => Deed::Copy,
            Action::Paste => Deed::Paste,
            Action::Duplicate => Deed::Duplicate,
            Action::Repeat => Deed::Repeat,
            Action::Delete => Deed::Delete,
            Action::SelectAll => Deed::SelectAll,
            Action::Group => Deed::Group,
            Action::Ungroup => Deed::Ungroup,
            Action::Rotate => Deed::Rotate,
            Action::Flip => Deed::Flip,
            Action::Cancel => Deed::Cancel,
            Action::Measure => Deed::Measure,
            Action::Highlight => Deed::Highlight,
            Action::ZoomIn => Deed::ZoomIn,
            Action::ZoomOut => Deed::ZoomOut,
            Action::ZoomToFit => Deed::Fit,
            Action::Annotate => Deed::Number,
            Action::LeadOut => Deed::LeadOut,
            Action::Complete => Deed::Complete,
            Action::FanOut(FanOut::Open) => Deed::FanOut,
            Action::NewSheet => Deed::NewSheet,
            Action::ChoosePaper => Deed::ChoosePaper,
            Action::NewBlock => Deed::Block,
            Action::GoIn => Deed::GoIn,
            Action::GoOut => Deed::GoOut,
            Action::SheetBeside(false) => Deed::NextSheet,
            Action::SheetBeside(true) => Deed::SheetBefore,
            Action::Lock => Deed::Lock,
            _ => return None,
        })
    }

    pub(crate) fn name(self, texts: &Texts) -> &str {
        let (menu, tools, board) = (&texts.menu, &texts.tools, &texts.board);
        match self {
            Deed::New => &menu.new,
            Deed::Open => &menu.open,
            Deed::Save => &menu.save,
            Deed::CloseWindow => &texts.windows.close,
            Deed::Quit => &menu.quit,
            Deed::Settings => &texts.settings.ask,
            Deed::Keys => &texts.settings.ask_keys,
            Deed::Find => &texts.find.ask,
            Deed::ShowBoard => &board.show_board,
            Deed::ShowBoth => &board.show_both,
            Deed::ShowScene => &texts.scene.title,
            Deed::ShowSimulation => &texts.simulation.title,
            Deed::Simulate => &texts.simulation.run,
            Deed::UpdateBoard => &texts.update.ask,
            Deed::Check => &menu.check,
            Deed::ListParts => &texts.parts.ask,
            Deed::ListBom => &texts.bom.ask,
            Deed::Fabricate => &texts.fab.ask,
            Deed::Print => &texts.paper.ask,
            Deed::BringIn => &texts.artwork.ask,
            Deed::AddProject => &texts.pieces.ask,
            Deed::SaveSelected => &texts.pieces.save,
            Deed::Shape => &texts.body.ask,
            Deed::Undo => &menu.undo,
            Deed::Redo => &menu.redo,
            Deed::Cut => &menu.cut,
            Deed::Copy => &menu.copy,
            Deed::Paste => &menu.paste,
            Deed::Duplicate => &menu.duplicate,
            Deed::Repeat => &texts.repeat.title,
            Deed::Delete => &menu.delete,
            Deed::SelectAll => &menu.select_all,
            Deed::Group => &texts.group.make,
            Deed::Ungroup => &texts.group.undo,
            Deed::Rotate => &menu.rotate,
            Deed::Flip => &menu.flip,
            Deed::Cancel => &tools.select,
            Deed::Measure => &texts.ruler.measure,
            Deed::Highlight => &texts.net.highlight,
            Deed::ZoomIn => &menu.zoom_in,
            Deed::ZoomOut => &menu.zoom_out,
            Deed::Fit => &menu.zoom_to_fit,
            Deed::Symbol => &tools.symbol,
            Deed::Wire => &tools.wire,
            Deed::Label => &tools.label,
            Deed::GlobalLabel => &tools.global_label,
            Deed::Power => &tools.power,
            Deed::Ground => &tools.ground,
            Deed::Port => &tools.port,
            Deed::NoConnect => &tools.no_connect,
            Deed::Bus => &tools.bus,
            Deed::Block => &tools.block,
            Deed::GoIn => &texts.block.go_in,
            Deed::GoOut => &texts.block.go_out,
            Deed::Number => &menu.number,
            Deed::LeadOut => &texts.leads.title,
            Deed::NewSheet => &texts.sheet.new,
            Deed::ChoosePaper => &texts.heading.ask,
            Deed::NextSheet => &texts.sheet.next,
            Deed::SheetBefore => &texts.sheet.before,
            Deed::Route => &board.route,
            Deed::Pair => &board.route_pair,
            Deed::Tune => &board.match_length,
            Deed::Via => &board.add_via,
            Deed::Bend => &board.bend,
            Deed::Finish => &board.finish,
            Deed::Complete => &board.complete,
            Deed::FanOut => &board.fan_out,
            Deed::Swap => &board.swap_pins,
            Deed::FrontLayer => &board.front_layer,
            Deed::BackLayer => &board.back_layer,
            Deed::NextLayer => &board.next_layer,
            Deed::LayerBefore => &board.layer_before,
            Deed::Lock => &board.lock,
            Deed::Dimension => &board.dimension,
            Deed::SheetText | Deed::BoardText | Deed::Text => texts.shapes.of(PenKind::Text),
            Deed::SheetLine | Deed::Line => texts.shapes.of(PenKind::Line),
            Deed::Arc => texts.shapes.of(PenKind::Arc),
            Deed::Circle => texts.shapes.of(PenKind::Circle),
            Deed::Box => texts.shapes.of(PenKind::Box),
            Deed::Polygon => texts.shapes.of(PenKind::Polygon),
            Deed::Hole => &board.add_hole,
            Deed::Pin => &texts.symbol.pin,
            Deed::Pad => &texts.footprint.pad,
            Deed::ThroughPad => &texts.footprint.through_pad,
            Deed::Courtyard => &texts.footprint.courtyard,
        }
    }

    /// Whether its key cannot be another one: the system has a word in it, or
    /// it is the way out of everything.
    pub(crate) fn is_fixed(self) -> bool {
        matches!(self, Deed::Cut | Deed::Copy | Deed::Paste | Deed::Cancel)
    }

    /// Whether it works where the user is.
    fn works_at(self, place: Option<Place>, is_typing: bool) -> bool {
        let is_there = place.is_some_and(|place| self.places().contains(&place));
        match self.section() {
            Section::Files => true,
            Section::Design => is_there,
            _ => is_there && !is_typing,
        }
    }

    /// Whether one key could mean this or the other.
    fn meets(self, other: Deed) -> bool {
        self.places().iter().any(|at| other.places().contains(at))
    }
}

/// Which keys do what.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Keymap {
    /// The keys of what the user changed.
    changed: BTreeMap<Deed, Vec<KeyboardShortcut>>,
}

impl Keymap {
    pub(crate) fn of(&self, deed: Deed) -> Vec<KeyboardShortcut> {
        let changed = self.changed.get(&deed).cloned();
        changed.unwrap_or_else(|| deed.first_keys())
    }

    pub(crate) fn is_changed(&self, deed: Deed) -> bool {
        self.changed.contains_key(&deed)
    }

    pub(crate) fn set(&mut self, deed: Deed, keys: Vec<KeyboardShortcut>) {
        match keys == deed.first_keys() {
            true => self.changed.remove(&deed),
            false => self.changed.insert(deed, keys),
        };
    }

    /// Gives something the keys that it had at first.
    pub(crate) fn reset(&mut self, deed: Deed) {
        for keys in deed.first_keys() {
            self.take_from_others(deed, keys);
        }
        self.changed.remove(&deed);
    }

    /// Gives something another key, and takes that from what had it. Returns
    /// what that was, or why it is not possible.
    pub(crate) fn give(
        &mut self,
        deed: Deed,
        keys: KeyboardShortcut,
    ) -> Result<Option<Deed>, Deed> {
        let has = |other: &&Deed| self.of(**other).contains(&keys) && deed.meets(**other);
        let holder = Deed::ALL.iter().find(|other| **other != deed && has(other));
        if let Some(holder) = holder.filter(|holder| holder.is_fixed()) {
            return Err(*holder);
        }
        let holder = holder.copied();
        self.take_from_others(deed, keys);
        self.set(deed, vec![keys]);
        Ok(holder)
    }

    fn take_from_others(&mut self, deed: Deed, keys: KeyboardShortcut) {
        for &other in Deed::ALL {
            let mut own = self.of(other);
            if other != deed && deed.meets(other) && own.contains(&keys) {
                own.retain(|known| *known != keys);
                self.set(other, own);
            }
        }
    }

    /// The keys of something as they are shown, only the first if there are
    /// several.
    pub(crate) fn text(&self, ctx: &egui::Context, deed: Deed) -> String {
        let first = self.of(deed).first().copied();
        first.map_or(String::new(), |keys| shown(ctx, keys))
    }

    /// The keys that the user changed, as they are kept in a file.
    pub(crate) fn written(&self) -> BTreeMap<Deed, Vec<String>> {
        let changed = self.changed.iter();
        let words = changed.map(|(deed, keys)| (*deed, keys.iter().map(write).collect()));
        words.collect()
    }

    /// Reads what [`Keymap::written`] gave.
    pub(crate) fn read(words: BTreeMap<Deed, Vec<String>>) -> Result<Self, String> {
        let mut keymap = Keymap::default();
        for (deed, words) in words.into_iter().filter(|(deed, _)| !deed.is_fixed()) {
            let keys = words.iter().map(|keys| {
                let error = || format!("{keys:?} are no keys");
                read(keys).ok_or_else(error)
            });
            keymap.set(deed, keys.collect::<Result<_, _>>()?);
        }
        Ok(keymap)
    }
}

/// Reads keys such as `Ctrl+Shift+Z`.
fn read(text: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut words = text.split('+').map(str::trim).peekable();
    while let Some(word) = words.next() {
        if words.peek().is_none() {
            return Some(KeyboardShortcut::new(modifiers, Key::from_name(word)?));
        }
        match word {
            "Ctrl" => modifiers |= Modifiers::COMMAND,
            "Alt" => modifiers.alt = true,
            "Shift" => modifiers.shift = true,
            _ => return None,
        }
    }
    None
}

/// The keys as [`read`] reads them.
fn write(keys: &KeyboardShortcut) -> String {
    let mut text = String::new();
    for (is_held, name) in [
        (keys.modifiers.command, "Ctrl+"),
        (keys.modifiers.alt, "Alt+"),
        (keys.modifiers.shift, "Shift+"),
    ] {
        if is_held {
            text.push_str(name);
        }
    }
    text + keys.logical_key.name()
}

/// Keys as this system writes them, such as `⌘S` on a Mac.
pub(crate) fn shown(ctx: &egui::Context, keys: KeyboardShortcut) -> String {
    if !keys.modifiers.is_none() {
        return ctx.format_shortcut(&keys);
    }
    let name = match keys.logical_key {
        Key::Escape => "Esc",
        Key::Delete => "Del",
        // On every keyboard, and not only a sign that looks like it.
        Key::Minus => "-",
        key => key.symbol_or_name(),
    };
    name.to_string()
}

/// The keys that were pressed just now, if any that can do something.
pub(crate) fn pressed(ctx: &egui::Context) -> Option<KeyboardShortcut> {
    ctx.input_mut(|input| {
        let at = input
            .events
            .iter()
            .position(|event| matches!(event, egui::Event::Key { pressed: true, .. }))?;
        let egui::Event::Key { key, modifiers, .. } = input.events.remove(at) else {
            return None;
        };
        let modifiers = Modifiers {
            alt: modifiers.alt,
            shift: modifiers.shift,
            command: modifiers.command || modifiers.ctrl,
            ..Modifiers::NONE
        };
        Some(KeyboardShortcut::new(modifiers, key))
    })
}

impl NovaApp {
    /// What is worked on, if something is open.
    pub(crate) fn place(&self) -> Option<Place> {
        if self.here.plots.is_some() {
            return Some(Place::Plots);
        }
        if self.here.scene.is_some() {
            return Some(Place::Scene);
        }
        if self.is_simulating() {
            return Some(Place::Simulation);
        }
        if self.document.is_none() || self.window == Window::Start {
            return None;
        }
        Some(match &self.here.page {
            Some(Page::Symbol(_)) => Place::Symbol,
            Some(Page::Footprint(_)) => Place::Footprint,
            None if self.board_page().is_some() => Place::Board,
            None => Place::Sheet,
        })
    }

    /// What the keys that were pressed ask for.
    pub(crate) fn asked_by_keys(&self, ctx: &egui::Context) -> Vec<Action> {
        let place = self.place();
        let is_typing = ctx.text_edit_focused();
        let deeds = Deed::ALL.iter().copied();
        let deeds = deeds.filter(|deed| deed.works_at(place, is_typing));
        let keys = deeds.flat_map(|deed| {
            self.settings
                .keys
                .of(deed)
                .into_iter()
                .map(move |k| (k, deed))
        });
        let mut keys: Vec<(KeyboardShortcut, Deed)> = keys.collect();
        // Those with more keys held come first, as a key matches without them
        // too.
        keys.sort_by_key(|(keys, _)| {
            let Modifiers {
                alt,
                shift,
                command,
                ..
            } = keys.modifiers;
            std::cmp::Reverse(u8::from(alt) + u8::from(shift) + u8::from(command))
        });
        let mut actions = Vec::new();
        for (keys, deed) in keys {
            // The system gives these as words of its own.
            let is_given = matches!(deed, Deed::Cut | Deed::Copy | Deed::Paste);
            if !is_given
                && ctx.input_mut(|input| input.consume_shortcut(&keys))
                && let Some(action) = self.action_of(deed)
            {
                actions.push(action);
            }
        }
        actions
    }

    /// What something with a key does where the user is.
    fn action_of(&self, deed: Deed) -> Option<Action> {
        let label = |kind| {
            Action::Tool(Tool::Label {
                name: String::new(),
                kind,
            })
        };
        Some(match deed {
            Deed::New => Action::New,
            Deed::Open => Action::Open,
            Deed::Save => Action::Save,
            Deed::Quit => Action::Quit,
            Deed::Settings => Action::Settings,
            Deed::Keys => Action::ListKeys,
            Deed::Find => Action::Find,
            Deed::ShowBoard => Action::ToggleBoard,
            Deed::ShowBoth => Action::ShowBoth,
            Deed::CloseWindow => Action::CloseWindow,
            Deed::ShowScene => Action::ToggleScene,
            Deed::ShowSimulation => Action::ToggleSimulation,
            Deed::Simulate => Action::Simulate,
            Deed::UpdateBoard => Action::UpdateBoard,
            Deed::Check => Action::Check,
            Deed::ListParts => Action::ListParts,
            Deed::ListBom => Action::ListBom,
            Deed::Fabricate => Action::Fabricate,
            Deed::Print => Action::Print,
            Deed::BringIn => Action::BringIn,
            Deed::AddProject => Action::AddProject,
            Deed::SaveSelected => Action::SaveSelected,
            Deed::Shape => Action::Shape,
            Deed::Undo => Action::Undo,
            Deed::Redo => Action::Redo,
            Deed::Cut => Action::Cut,
            Deed::Copy => Action::Copy,
            Deed::Paste => Action::Paste,
            Deed::Duplicate => Action::Duplicate,
            Deed::Repeat => Action::Repeat,
            Deed::Delete => Action::Delete,
            Deed::SelectAll => Action::SelectAll,
            Deed::Group => Action::Group,
            Deed::Ungroup => Action::Ungroup,
            Deed::Rotate => Action::Rotate,
            Deed::Flip => Action::Flip,
            Deed::Cancel => Action::Cancel,
            Deed::Measure => Action::Measure,
            Deed::Highlight => Action::Highlight,
            Deed::ZoomIn => Action::ZoomIn,
            Deed::ZoomOut => Action::ZoomOut,
            Deed::Fit => Action::ZoomToFit,
            Deed::Symbol => Action::ChooseSymbol,
            Deed::Wire => Action::Tool(Tool::Wire { from: None }),
            Deed::Label => label(LabelKind::Signal),
            Deed::GlobalLabel => label(LabelKind::Global),
            Deed::Power => label(LabelKind::Power),
            Deed::Ground => label(LabelKind::Ground),
            Deed::Port => label(LabelKind::Port),
            Deed::NoConnect => Action::Tool(Tool::NoConnect),
            Deed::Bus => Action::Tool(Tool::Bus { from: None }),
            Deed::Block => Action::NewBlock,
            Deed::GoIn => Action::GoIn,
            Deed::GoOut => Action::GoOut,
            Deed::LeadOut => Action::LeadOut,
            Deed::Number => Action::Annotate,
            Deed::NewSheet => Action::NewSheet,
            Deed::ChoosePaper => Action::ChoosePaper,
            Deed::NextSheet => Action::SheetBeside(false),
            Deed::SheetBefore => Action::SheetBeside(true),
            Deed::Bend => Action::Bend,
            Deed::Finish => Action::Finish,
            Deed::Complete => Action::Complete,
            Deed::FanOut => Action::FanOut(FanOut::Open),
            Deed::Lock => Action::Lock,
            Deed::FrontLayer | Deed::BackLayer | Deed::NextLayer | Deed::LayerBefore => {
                let editor = self.board_editor()?;
                let layers = editor.layers();
                let present = layers.iter().position(|layer| *layer == editor.layer());
                let (present, count) = (present.unwrap_or_default(), layers.len());
                Action::WorkOn(match deed {
                    Deed::FrontLayer => layers[0],
                    Deed::BackLayer => layers[count - 1],
                    Deed::NextLayer => layers[(present + 1) % count],
                    _ => layers[(present + count - 1) % count],
                })
            }
            // The tools of what is drawn.
            _ => return self.tool_action(deed),
        })
    }

    fn tool_action(&self, deed: Deed) -> Option<Action> {
        if self.place() == Some(Place::Sheet) {
            let kind = SHEET_PENS.iter().find(|(own, _)| *own == deed)?.1;
            return Some(Action::Draw(kind));
        }
        if let Some(what) = self.drawn_as() {
            let kind = ToolKind::with_key(deed)?;
            return kind.can_draw(what).then_some(Action::BoardTool(kind));
        }
        let mut tools = self.page_tools().into_iter();
        Some(tools.find(|tool| tool.deed == deed)?.action)
    }

    /// What figures become on the board, while that is in front.
    fn drawn_as(&self) -> Option<DrawnAs> {
        self.board_page().map(|page| page.drawn_as())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_they_are_written() {
        for &deed in Deed::ALL {
            for keys in deed.first_keys() {
                assert_eq!(read(&write(&keys)), Some(keys), "{deed:?}");
            }
        }
        assert_eq!(
            read("Ctrl+Alt+Shift+Plus")
                .map(|keys| write(&keys))
                .as_deref(),
            Some("Ctrl+Alt+Shift+Plus")
        );
        for wrong in ["", "Ctrl", "Ctrl+", "Strg+S", "Ctrl+Nothing"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn no_two_things_have_one_key_at_first() {
        for (at, &deed) in Deed::ALL.iter().enumerate() {
            for &other in &Deed::ALL[..at] {
                let keys = other.first_keys();
                let is_same = deed.first_keys().iter().any(|own| keys.contains(own));
                assert!(!is_same || !deed.meets(other), "{deed:?} and {other:?}");
            }
        }
    }

    #[test]
    fn a_key_goes_from_one_thing_to_another() {
        let mut keymap = Keymap::default();
        let keys = |text: &str| read(text).unwrap();
        // The tools of a footprint are never there together with those of the
        // sheet.
        assert_eq!(keymap.give(Deed::Wire, keys("H")), Ok(None));
        assert_eq!(keymap.give(Deed::Route, keys("L")), Ok(Some(Deed::Line)));
        assert!(keymap.of(Deed::Line).is_empty());
        assert_eq!(keymap.give(Deed::Route, keys("Escape")), Err(Deed::Cancel));
        assert_eq!(keymap.of(Deed::Route), [keys("L")]);

        let read = Keymap::read(keymap.written()).unwrap();
        assert_eq!(read, keymap);
        keymap.reset(Deed::Line);
        assert!(keymap.of(Deed::Route).is_empty());
        assert_eq!(keymap.of(Deed::Line), [keys("L")]);
        keymap.reset(Deed::Route);
        keymap.reset(Deed::Wire);
        assert_eq!(keymap, Keymap::default());
        let wrong = BTreeMap::from([(Deed::Wire, vec!["Ctrl".to_string()])]);
        assert_eq!(Keymap::read(wrong), Err("\"Ctrl\" are no keys".into()));
    }
}
