//! The window to start from, and the ones for the schematic and the board.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::TempDir;
use common::window::{button, g, shows};
use eframe::egui::{
    self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, ViewportCommand,
    ViewportEvent, ViewportId, ViewportInfo,
};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nova_app::Window::{Board, Schematic, Start};
use nova_app::{Desktop, NovaApp, Window};
use nova_core::{Command, Footprint, Id, Land, Object, Part, Point, Size};
use nova_layout::BoardItem;
use nova_parser::parser::fp_parser::save_fp;
use nova_schematic::Editor;

const R: &str = "std/Passive/R";

const MM: i64 = 1_000_000;

/// Where the first part is on the board.
const FIRST: Point = Point {
    x: 10 * MM,
    y: 10 * MM,
};

/// How large the screen is.
const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);

type Show = Arc<dyn Fn(&mut egui::Ui) + Send + Sync>;

/// The program with all of its windows, without a screen.
struct Desk {
    ctx: egui::Context,
    desktop: Desktop,
    time: f64,
    /// The window that has the keys.
    focused: Window,
    /// What draws the windows that are open besides the first one.
    shown: HashMap<ViewportId, Show>,
    /// What the windows say and where, as a screen reader knows it.
    words: HashMap<ViewportId, Vec<(String, Rect)>>,
    /// What the system was told to do since the last look.
    commands: Vec<(ViewportId, ViewportCommand)>,
    /// How the windows are opened.
    places: HashMap<ViewportId, (Option<Pos2>, Option<Vec2>)>,
    /// The windows to be drawn again.
    due: Arc<Mutex<BTreeSet<u64>>>,
    /// How many times each window was drawn.
    drawn: HashMap<ViewportId, usize>,
}

impl Desk {
    fn new(app: NovaApp) -> Self {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.enable_accesskit();
        let due = Arc::new(Mutex::new(BTreeSet::new()));
        let asked = Arc::clone(&due);
        ctx.set_request_repaint_callback(move |info| {
            if info.delay < Duration::from_millis(100) {
                asked.lock().unwrap().insert(info.viewport_id.0.value());
            }
        });
        let mut desk = Desk {
            ctx,
            desktop: Desktop::new(app),
            time: 0.0,
            focused: Start,
            shown: HashMap::new(),
            words: HashMap::new(),
            commands: Vec::new(),
            places: HashMap::new(),
            due,
            drawn: HashMap::new(),
        };
        desk.frame(Start, Vec::new(), false);
        desk.settle();
        desk
    }

    fn is_open(&self, window: Window) -> bool {
        window == Start || self.shown.contains_key(&window.viewport())
    }

    /// Draws one window.
    fn frame(&mut self, window: Window, events: Vec<Event>, is_closing: bool) {
        let id = window.viewport();
        assert!(self.is_open(window), "{window:?} is not open");
        self.due.lock().unwrap().remove(&id.0.value());
        *self.drawn.entry(id).or_default() += 1;
        self.time += 0.02;
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 760.0));
        let place = rect.translate(Vec2::splat(20.0));
        let info = |of: Window| ViewportInfo {
            parent: (of != Start).then_some(ViewportId::ROOT),
            events: match is_closing && of == window {
                true => vec![ViewportEvent::Close],
                false => Vec::new(),
            },
            native_pixels_per_point: Some(1.0),
            monitor_size: Some(SCREEN),
            inner_rect: Some(place),
            outer_rect: Some(place),
            focused: Some(self.focused == of),
            ..ViewportInfo::default()
        };
        let there = [Start, Schematic, Board].into_iter();
        let there = there.filter(|window| self.is_open(*window));
        let input = RawInput {
            viewport_id: id,
            viewports: there.map(|of| (of.viewport(), info(of))).collect(),
            screen_rect: Some(rect),
            time: Some(self.time),
            focused: self.focused == window,
            events,
            ..RawInput::default()
        };
        let (show, desktop) = (self.shown.get(&id).cloned(), &self.desktop);
        let output = self.ctx.run_ui(input, |ui| match &show {
            Some(show) => show(ui),
            None => desktop.show(ui),
        });
        let update = output.platform_output.accesskit_update.as_ref();
        let words = update
            .expect("a tree")
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let bounds = node.bounds()?;
                let rect = Rect::from_min_max(
                    Pos2::new(bounds.x0 as f32, bounds.y0 as f32),
                    Pos2::new(bounds.x1 as f32, bounds.y1 as f32),
                );
                Some((node.label().or(node.value())?.to_string(), rect))
            });
        self.words.insert(id, words.collect());
        self.shown.clear();
        for (id, window) in &output.viewport_output {
            if let Some(show) = &window.viewport_ui_cb {
                self.shown.insert(*id, Arc::clone(show));
            }
            let builder = &window.builder;
            self.places
                .insert(*id, (builder.position, builder.inner_size));
            let commands = window.commands.iter().cloned();
            self.commands.extend(commands.map(|command| (*id, command)));
        }
        output.drop_without_applying_deltas();
        // One that is opened again is new to the system.
        let shown = &self.shown;
        let is_there = |id: &ViewportId| *id == ViewportId::ROOT || shown.contains_key(id);
        self.drawn.retain(|id, _| is_there(id));
    }

    /// Draws all windows that ask for it, until none does.
    fn settle(&mut self) {
        for _ in 0..60 {
            let due = std::mem::take(&mut *self.due.lock().unwrap());
            let mut is_quiet = true;
            for window in [Start, Schematic, Board] {
                let is_due = due.contains(&window.viewport().0.value());
                let is_new = !self.drawn.contains_key(&window.viewport());
                if self.is_open(window) && (is_due || is_new) {
                    self.frame(window, Vec::new(), false);
                    is_quiet = false;
                }
            }
            if is_quiet {
                return;
            }
        }
        panic!("the windows are drawn again and again");
    }

    fn act(&mut self, window: Window, events: Vec<Event>) {
        self.focused = window;
        self.frame(window, events, false);
        self.settle();
    }

    fn close(&mut self, window: Window) {
        self.focused = window;
        self.frame(window, Vec::new(), true);
        self.settle();
    }

    fn key(&mut self, window: Window, modifiers: Modifiers, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.act(window, vec![event(true), event(false)]);
    }

    fn click(&mut self, window: Window, label: &str) {
        let said = &self.words[&window.viewport()];
        let found = said.iter().find(|(word, _)| word == label);
        let at = match found {
            Some((_, rect)) => rect.center(),
            None => panic!("{window:?} does not say {label}: {said:?}"),
        };
        self.click_at(window, at);
    }

    fn click_at(&mut self, window: Window, at: Pos2) {
        self.press_at(window, at, PointerButton::Primary);
    }

    fn press_at(&mut self, window: Window, at: Pos2, button: PointerButton) {
        self.act(window, vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let event = Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.act(window, vec![event]);
        }
        // The next one is not the second of a double click.
        self.time += 1.0;
    }

    fn says(&self, window: Window, part: &str) -> bool {
        let said = self.words.get(&window.viewport()).into_iter().flatten();
        said.into_iter().any(|(word, _)| word.contains(part))
    }

    fn drawn(&self, window: Window) -> usize {
        self.drawn[&window.viewport()]
    }

    /// What is selected on the sheet.
    fn on_sheet(&self) -> Vec<Id> {
        let app = self.desktop.app();
        app.editor().unwrap().selection().iter().copied().collect()
    }

    /// What is selected on the board, whose window has to be the last drawn.
    fn on_board(&mut self) -> Vec<BoardItem> {
        self.frame(Board, Vec::new(), false);
        let app = self.desktop.app();
        let editor = app.board_editor().expect("the board");
        editor.selection().iter().copied().collect()
    }

    /// Where a point of the drawing of a window is on it.
    fn place(&mut self, window: Window, point: Point) -> Pos2 {
        self.frame(window, Vec::new(), false);
        self.desktop.app().screen_position(point)
    }

    /// The names of what the windows were told, for one of them.
    fn told(&mut self, window: Window) -> Vec<ViewportCommand> {
        let commands = std::mem::take(&mut self.commands).into_iter();
        let of = commands.filter(|(id, _)| *id == window.viewport());
        of.map(|(_, command)| command).collect()
    }
}

/// A project with two resistors, each with its part on the board.
fn design(dir: &TempDir) -> (NovaApp, [Id; 2]) {
    let mut app = NovaApp::new(None);
    app.create(&dir.path("blink"));
    let pad = |number: &str, x| Land {
        number: number.into(),
        at: Point { x: x * MM, y: 0 },
        size: Size {
            width: MM,
            height: MM,
        },
        ..Land::default()
    };
    let chip = Footprint {
        name: "CHIP".into(),
        lands: vec![pad("1", -2), pad("2", 2)],
        ..Footprint::default()
    };
    save_fp(dir.path("blink/lib/CHIP.nva_fp"), &chip).unwrap();
    app.open(&dir.path("blink"));
    let editor = app.editor_mut().expect("the project opens");
    let symbols = [0, 10].map(|x| editor.place_symbol(R, g(x, 0), 0, false).unwrap());
    let parts = [("R1", 1, 10), ("R2", 2, 30)].into_iter().zip(symbols);
    let parts = parts.map(|((reference, number, x), symbol)| {
        let part = Part {
            symbol: Some(symbol),
            footprint: Some("CHIP".into()),
            reference: reference.into(),
            at: Point {
                x: x * MM,
                y: 10 * MM,
            },
            nets: BTreeMap::new(),
            ..Part::default()
        };
        Command::Add(Id::from_u128(number), Object::Part(part))
    });
    editor.execute("Put parts", parts.collect()).unwrap();
    app.save();
    (app, symbols)
}

fn part(number: u128) -> BoardItem {
    BoardItem::Object(Id::from_u128(number))
}

#[test]
fn both_windows_are_opened_from_the_first_one() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    // A project that is opened stays in the first window until more is asked.
    assert!(!desk.is_open(Schematic) && !desk.is_open(Board));
    desk.click(Start, "Show schematic");
    assert!(desk.is_open(Schematic) && !desk.is_open(Board));
    desk.click(Start, "Show board");
    assert!(desk.is_open(Schematic) && desk.is_open(Board));
    assert!(desk.says(Schematic, "Wire"));
    assert!(desk.says(Board, "Board drawing"));
    assert!(!desk.says(Schematic, "Board drawing"));
    // The first one is still there.
    assert!(desk.says(Start, "New project…"));
}

#[test]
fn a_window_that_is_open_comes_to_the_front() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show board");
    desk.told(Board);
    desk.click(Start, "Show board");
    assert!(desk.told(Board).contains(&ViewportCommand::Focus));
    // And from the other one.
    desk.key(Board, Modifiers::COMMAND, Key::B);
    assert!(desk.is_open(Schematic));
    desk.told(Board);
    desk.key(Schematic, Modifiers::COMMAND, Key::B);
    assert!(desk.told(Board).contains(&ViewportCommand::Focus));
}

#[test]
fn what_is_picked_in_one_window_is_seen_in_the_other() {
    let dir = TempDir::new();
    let (app, [first, second]) = design(&dir);
    let mut desk = Desk::new(app);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    let at = desk.place(Schematic, g(10, 0));
    desk.click_at(Schematic, at);
    assert_eq!(desk.on_sheet(), [second]);
    assert_eq!(desk.on_board(), [part(2)]);
    let at = desk.place(Board, FIRST);
    desk.click_at(Board, at);
    assert_eq!(desk.on_board(), [part(1)]);
    assert_eq!(desk.on_sheet(), [first]);
}

/// An amplifier in two units, each with one pin.
const DUAL: &str = "(symbols \"mine\" (format 1)
  (symbol \"DUAL\" :prefix \"U\" :footprint \"CHIP\"
    (unit \"A\" (box :from -2.54mm -2.54mm :to 2.54mm 2.54mm))
    (unit \"B\" (box :from -2.54mm -2.54mm :to 2.54mm 2.54mm))))
";

#[test]
fn every_unit_leads_to_its_part_on_the_board() {
    let dir = TempDir::new();
    let (mut app, _) = design(&dir);
    std::fs::write(dir.path("blink/lib/mine.nva_sym"), DUAL).unwrap();
    app.open(&dir.path("blink"));
    let editor = app.editor_mut().unwrap();
    let place = |editor: &mut Editor| editor.place_symbol("mine/DUAL", g(0, 20), 0, false);
    let symbol = place(editor).unwrap();
    let unit = editor.place_unit(symbol, "B", g(20, 20), 0, false).unwrap();
    let part = Part {
        symbol: Some(symbol),
        footprint: Some("CHIP".into()),
        reference: "U1".into(),
        at: Point {
            x: 50 * MM,
            y: 10 * MM,
        },
        ..Part::default()
    };
    let add = Command::Add(Id::from_u128(3), Object::Part(part));
    editor.execute("Put part", vec![add]).unwrap();
    let mut desk = Desk::new(app);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    let at = desk.place(Schematic, g(20, 20));
    desk.click_at(Schematic, at);
    assert_eq!(desk.on_sheet(), [unit]);
    assert_eq!(desk.on_board(), [self::part(3)]);
    // All units of a part belong to what is picked on the board.
    let at = desk.place(Board, FIRST);
    desk.click_at(Board, at);
    let at = desk.place(
        Board,
        Point {
            x: 50 * MM,
            y: 10 * MM,
        },
    );
    desk.click_at(Board, at);
    let both: BTreeSet<Id> = desk.on_sheet().into_iter().collect();
    assert_eq!(both, BTreeSet::from([symbol, unit]));
}

#[test]
fn a_change_is_seen_in_all_windows() {
    let dir = TempDir::new();
    let (app, _) = design(&dir);
    let mut desk = Desk::new(app);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    desk.commands.clear();
    let at = desk.place(Schematic, g(10, 0));
    desk.click_at(Schematic, at);
    desk.key(Schematic, Modifiers::NONE, Key::Delete);
    let titles = |desk: &mut Desk| {
        let commands = std::mem::take(&mut desk.commands).into_iter();
        let titles = commands.filter_map(|(_, command)| match command {
            ViewportCommand::Title(title) => Some(title),
            _ => None,
        });
        titles.collect::<BTreeSet<_>>()
    };
    let expected = [
        "blink* - Board - Nova",
        "blink* - Nova",
        "blink* - Schematic - Nova",
    ];
    assert_eq!(titles(&mut desk), expected.map(String::from).into());
    // It is saved from any of them.
    desk.key(Board, Modifiers::COMMAND, Key::S);
    let expected = expected.map(|title| title.replace('*', ""));
    assert_eq!(titles(&mut desk), expected.into());
    assert!(!desk.desktop.app().editor().unwrap().is_changed());
}

#[test]
fn a_window_is_not_drawn_for_a_pointer_in_another_one() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    let at = desk.place(Board, Point::default());
    desk.act(Board, vec![Event::PointerMoved(at)]);
    let before = (desk.drawn(Schematic), desk.drawn(Start), desk.drawn(Board));
    for step in 1..20 {
        let at = at + Vec2::splat(step as f32);
        desk.act(Board, vec![Event::PointerMoved(at)]);
    }
    assert_eq!(
        (desk.drawn(Schematic), desk.drawn(Start)),
        (before.0, before.1)
    );
    assert!(desk.drawn(Board) >= before.2 + 19);
}

#[test]
fn closing_a_window_leaves_the_rest_as_it_is() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    desk.close(Schematic);
    assert!(!desk.is_open(Schematic) && desk.is_open(Board));
    desk.key(Board, Modifiers::COMMAND, Key::W);
    assert!(!desk.is_open(Board));
    // Nothing else may be left to see.
    assert!(desk.told(Start).contains(&ViewportCommand::Focus));
    assert!(desk.desktop.app().editor().is_some());
    desk.commands.clear();
    desk.click(Start, "Show board");
    assert!(desk.is_open(Board));
    // The system knows it as another one than before.
    let title = ViewportCommand::Title("blink - Board - Nova".into());
    assert!(desk.told(Board).contains(&title));
}

/// Opens the symbol of the resistors and takes everything out of it.
fn change_symbol(desk: &mut Desk) {
    let at = desk.place(Schematic, g(10, 0));
    desk.click_at(Schematic, at);
    desk.click(Schematic, "Design");
    desk.click(Schematic, "Edit symbol…");
    desk.key(Schematic, Modifiers::COMMAND, Key::A);
    desk.key(Schematic, Modifiers::NONE, Key::Delete);
}

#[test]
fn a_symbol_that_is_changed_is_not_lost_with_its_window() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    change_symbol(&mut desk);
    // The other window goes without a question.
    desk.close(Board);
    assert!(!desk.is_open(Board));
    desk.close(Schematic);
    assert!(desk.says(Schematic, "Save the changes to std/Passive/R?"));
    desk.click(Schematic, "Cancel");
    assert!(desk.is_open(Schematic));

    // The whole program asks where the symbol is seen.
    desk.commands.clear();
    desk.close(Start);
    assert!(desk.says(Schematic, "Save the changes to std/Passive/R?"));
    assert!(!desk.says(Start, "Save the changes"));
    assert!(desk.told(Schematic).contains(&ViewportCommand::Focus));
    desk.click(Schematic, "Discard");
    assert!(desk.told(Start).contains(&ViewportCommand::Close));
}

#[test]
fn a_symbol_that_is_changed_is_asked_about_before_the_design() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    change_symbol(&mut desk);
    let mut app = desk.desktop.app();
    let editor = app.editor_mut().unwrap();
    editor.place_symbol(R, g(0, 8), 0, false).unwrap();
    drop(app);
    desk.click(Start, "Close project");
    assert!(desk.says(Schematic, "Save the changes to std/Passive/R?"));
    desk.click(Schematic, "Discard");
    assert!(desk.says(Schematic, "Save the changes to blink?"));
    desk.click(Schematic, "Discard");
    assert!(!desk.is_open(Schematic));
    assert!(desk.says(Start, "No project is open"));
}

#[test]
fn a_footprint_is_open_in_one_window_only() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    desk.click(Schematic, "Design");
    desk.click(Schematic, "Edit footprint…");
    desk.click(Schematic, "CHIP");
    desk.click(Schematic, "Edit");
    assert!(desk.says(Schematic, "Footprint drawing"));
    desk.commands.clear();
    let at = desk.place(Board, FIRST);
    desk.press_at(Board, at, PointerButton::Secondary);
    desk.click(Board, "Edit footprint…");
    assert!(!desk.says(Board, "Footprint drawing"));
    assert!(desk.told(Schematic).contains(&ViewportCommand::Focus));
}

#[test]
fn the_simulation_and_the_view_in_space_have_their_windows() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Simulation");
    assert!(desk.is_open(Schematic) && !desk.is_open(Board));
    assert!(desk.says(Schematic, "Run"));
    desk.click(Start, "3D view");
    assert!(desk.is_open(Board));
    assert!(desk.says(Board, "Tilted") && !desk.says(Schematic, "Tilted"));
    // Asked in the other window, each is still shown in its own.
    desk.key(Board, Modifiers::ALT, Key::Num3);
    assert!(!desk.says(Board, "Tilted"));
    desk.key(Schematic, Modifiers::ALT, Key::Num3);
    assert!(desk.says(Board, "Tilted") && !desk.says(Schematic, "Tilted"));
    desk.key(Schematic, Modifiers::ALT, Key::Num4);
    assert!(!desk.says(Schematic, "Run"));
    desk.key(Board, Modifiers::ALT, Key::Num4);
    assert!(desk.says(Schematic, "Run") && desk.says(Board, "Tilted"));

    // From both, the other window is one key away.
    for (window, other) in [(Board, Schematic), (Schematic, Board)] {
        desk.commands.clear();
        desk.key(window, Modifiers::COMMAND, Key::B);
        assert!(desk.told(other).contains(&ViewportCommand::Focus));
    }
}

#[test]
fn closing_the_first_window_asks_and_ends_the_program() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    let at = desk.place(Schematic, g(10, 0));
    desk.click_at(Schematic, at);
    desk.key(Schematic, Modifiers::NONE, Key::Delete);
    desk.told(Start);
    desk.close(Start);
    let told = desk.told(Start);
    assert!(told.contains(&ViewportCommand::CancelClose));
    assert!(!told.contains(&ViewportCommand::Close));
    assert!(desk.says(Start, "Save the changes to blink?"));

    // Nothing is done in the other window until that is answered.
    desk.key(Schematic, Modifiers::COMMAND, Key::Z);
    assert!(desk.desktop.app().editor().unwrap().is_changed());
    desk.click_at(Schematic, Pos2::new(600.0, 400.0));
    assert!(desk.told(Start).contains(&ViewportCommand::Focus));

    desk.click(Start, "Discard");
    assert!(desk.told(Start).contains(&ViewportCommand::Close));
}

#[test]
fn closing_a_project_closes_its_windows() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show schematic");
    desk.click(Start, "Show board");
    desk.click(Start, "Close project");
    assert!(!desk.is_open(Schematic) && !desk.is_open(Board));
    assert!(desk.says(Start, "No project is open"));
    // Those of the next one are not open by themselves.
    desk.desktop.app().open(&dir.path("blink"));
    desk.act(Start, Vec::new());
    assert!(!desk.is_open(Schematic) && !desk.is_open(Board));
}

#[test]
fn both_windows_are_put_side_by_side() {
    let dir = TempDir::new();
    let mut desk = Desk::new(design(&dir).0);
    desk.click(Start, "Show side by side");
    assert!(desk.is_open(Schematic) && desk.is_open(Board));
    let place = |window: Window| {
        let (at, size) = desk.places[&window.viewport()];
        Rect::from_min_size(at.expect("a place"), size.expect("a size"))
    };
    let (sheet, board) = (place(Schematic), place(Board));
    assert!(sheet.max.x <= board.min.x);
    assert!(sheet.min.x >= 0.0 && board.max.x <= SCREEN.x);
    assert!(sheet.max.y <= SCREEN.y && sheet.height() > SCREEN.y / 2.0);

    // Those that are open are moved there.
    desk.commands.clear();
    let modifiers = Modifiers::COMMAND | Modifiers::SHIFT;
    desk.key(Board, modifiers, Key::B);
    let told = desk.told(Schematic);
    assert!(told.contains(&ViewportCommand::OuterPosition(sheet.min)));
    assert!(told.contains(&ViewportCommand::InnerSize(sheet.size())));
}

#[test]
fn the_first_window_offers_the_windows_of_the_project() {
    let dir = TempDir::new();
    let (app, _) = design(&dir);
    let mut window = Harness::builder()
        .with_size(Vec2::new(940.0, 620.0))
        .with_max_steps(20)
        .build_eframe(move |_| app);
    window.run();
    // There is nothing to draw on in it.
    assert!(window.query_by_label("Edit").is_none());
    assert!(!shows(&window, "Board drawing"));
    button(&mut window, "3D view");
    window.get_by_label("Close");
    button(&mut window, "Close");
    window.get_by_label("Board drawing");
}

/// Writes pictures of the first window to look at, if `NOVA_PICTURES` names a
/// folder for them. The project that `NOVA_BOARD` names is in one too.
#[test]
fn pictures_of_the_first_window() {
    let variable = |name| std::env::var_os(name).map(std::path::PathBuf::from);
    let Some(folder) = variable("NOVA_PICTURES") else {
        return;
    };
    let dir = TempDir::new();
    let known = |app: &mut NovaApp| {
        app.create(&dir.path("Power supply"));
        app.create(&dir.path("Blinking light"));
    };
    let look = |app: NovaApp, name: &str| {
        let mut window = Harness::builder()
            .with_size(Vec2::new(940.0, 620.0))
            .with_pixels_per_point(2.0)
            .with_max_steps(20)
            .wgpu()
            .build_eframe(move |_| app);
        window.run();
        let picture = window.render().expect("a picture");
        let name = format!("start-{name}.png");
        picture.save(folder.join(name)).unwrap();
    };
    look(NovaApp::new(None), "empty");
    let mut app = NovaApp::new(Some(dir.path("config")));
    known(&mut app);
    look(app, "new");
    let mut app = NovaApp::new(Some(dir.path("config")));
    let (_, _) = design(&dir);
    app.open(&dir.path("blink"));
    look(app, "small");
    if let Some(board) = variable("NOVA_BOARD") {
        let mut app = NovaApp::new(Some(dir.path("config")));
        app.open(&board);
        look(app, "large");
    }
}
