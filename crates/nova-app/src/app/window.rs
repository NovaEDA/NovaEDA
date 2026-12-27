//! The windows of the program: one to start from, and one each for the
//! schematic and the board, which can be on the screen at the same time.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui::{self, Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use nova_core::{NetPin, Point};

use super::link::Picked;
use super::{Action, Dialog, NovaApp, Page};
use crate::canvas::Gesture;
use crate::find::Finder;
use crate::plots::PlotPage;
use crate::ruler::Ruler;
use crate::scene::ScenePage;

/// What is left free around windows that are put side by side: the bars of the
/// system, and the title of the window itself.
const BARS: f32 = 140.0;

/// How far below a bar at the top of the screen such windows begin.
const TOP: f32 = 32.0;

/// How far a window is from the one that it is opened beside.
const BESIDE: Vec2 = Vec2::splat(36.0);

/// One of the windows of the program.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Where projects are opened, and the other windows from there. The program
    /// ends with it.
    #[default]
    Start,
    /// The sheets of the schematic.
    Schematic,
    /// The board.
    Board,
}

impl Window {
    pub(crate) const ALL: [Window; 3] = [Window::Start, Window::Schematic, Window::Board];

    /// The windows that a design is worked on in.
    const OF_DESIGN: [Window; 2] = [Window::Schematic, Window::Board];

    /// What the system knows it by.
    pub fn viewport(self) -> ViewportId {
        match self {
            Window::Start => ViewportId::ROOT,
            Window::Schematic => ViewportId::from_hash_of("schematic"),
            Window::Board => ViewportId::from_hash_of("board"),
        }
    }

    /// How large it is at first.
    fn size(self) -> Vec2 {
        match self {
            Window::Start => Vec2::new(940.0, 620.0),
            Window::Schematic | Window::Board => Vec2::new(1280.0, 800.0),
        }
    }

    /// How it is opened if nothing else is known.
    pub fn builder(self) -> ViewportBuilder {
        ViewportBuilder::default()
            .with_inner_size(self.size())
            .with_min_inner_size([640.0, 400.0])
            .with_title("Nova")
            .with_icon(icon())
            // What the desktop file for Linux is called.
            .with_app_id("nova-eda")
    }
}

/// The picture of a window where windows have one. On macOS the program keeps
/// the one of its bundle.
fn icon() -> egui::IconData {
    match cfg!(target_os = "macos") {
        true => egui::IconData::default(),
        false => picture(),
    }
}

fn picture() -> egui::IconData {
    let picture = include_bytes!("../../icons/nova.png");
    eframe::icon_data::from_png_bytes(picture).unwrap_or_default()
}

/// What a window has for itself. The design is the same in all of them.
#[derive(Default)]
pub(crate) struct WindowState {
    is_open: bool,
    /// Whether the system has it. It comes a little after it is opened.
    is_there: bool,
    /// Where it is on the screen, with its frame, and how large it is without.
    place: Option<(Rect, Vec2)>,
    /// Where it was opened.
    opened_at: Option<(Pos2, Vec2)>,
    /// What is drawn in the place of the sheet or the board.
    pub page: Option<Page>,
    /// Files for a factory that are looked at, in front of all the rest.
    pub plots: Option<PlotPage>,
    /// The board in three dimensions, in front of all the rest too. Only the
    /// window of the board has it.
    pub scene: Option<ScenePage>,
    pub gesture: Gesture,
    /// What happened last, shown at the bottom.
    pub message: String,
    pub dialog: Option<Dialog>,
    /// Where the pointer is on the drawing.
    pub cursor: Option<Point>,
    /// What is looked for, while the window for that is open.
    pub finder: Option<Finder>,
    /// What the pointer measures with, instead of what it does else.
    pub ruler: Option<Ruler>,
    /// Where the menu of what is on a drawing was opened.
    pub menu_at: Option<Point>,
    pub title: String,
}

impl WindowState {
    /// Leaves all that is of the project.
    pub(super) fn leave_project(&mut self) {
        self.page = None;
        self.plots = None;
        self.scene = None;
        self.gesture = Gesture::None;
        self.cursor = None;
    }
}

/// What the windows show of one another. They are drawn again once it is
/// different.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Shared {
    /// Counts what is changed other than by a step in the design.
    changes: u64,
    revision: Option<u64>,
    is_changed: bool,
    picked: Picked,
    pin: Option<NetPin>,
    variant: Option<String>,
    is_asking: bool,
    is_open: [bool; 3],
}

impl NovaApp {
    /// Opens a window, or brings it to the front if it is open. The schematic
    /// and the board are only there while a project is.
    pub fn open_window(&mut self, window: Window) {
        if window != Window::Start {
            if self.document.is_none() {
                return;
            }
            if window == Window::Board {
                self.prepare_board();
            }
            self.place_window(window);
            self.take_up(window);
        }
        self.front = window;
        self.raised = Some(window);
    }

    /// Whether a window is on the screen.
    pub fn is_open(&self, window: Window) -> bool {
        window == Window::Start || (self.document.is_some() && self.state(window).is_open)
    }

    /// What a window has for itself.
    pub(crate) fn state(&self, window: Window) -> &WindowState {
        match window == self.window {
            true => &self.here,
            false => &self.away[window as usize],
        }
    }

    pub(crate) fn state_mut(&mut self, window: Window) -> &mut WindowState {
        match window == self.window {
            true => &mut self.here,
            false => &mut self.away[window as usize],
        }
    }

    /// Makes `here` that of another window.
    pub(super) fn enter(&mut self, window: Window) {
        let left = self.window as usize;
        std::mem::swap(&mut self.here, &mut self.away[left]);
        std::mem::swap(&mut self.here, &mut self.away[window as usize]);
        self.window = window;
    }

    /// Opens a window where it was the last time, or else near the other one.
    fn place_window(&mut self, window: Window) {
        if self.state(window).is_open {
            return;
        }
        let mut others = Window::OF_DESIGN.into_iter().filter(|other| {
            let other = self.state(*other);
            other.is_open && other.place.is_some()
        });
        let beside = others.next().and_then(|other| self.state(other).place);
        let state = self.state_mut(window);
        let place = state.place.map(|(frame, size)| (frame.min, size));
        state.opened_at = place.or(beside.map(|(frame, size)| (frame.min + BESIDE, size)));
        state.is_open = true;
        // The system knows nothing of what it was called before.
        state.title.clear();
    }

    /// Closes the window that is drawn. What is changed in it is given up.
    pub(super) fn close_window(&mut self) {
        if self.window == Window::Start {
            return;
        }
        if self.is_simulating() {
            self.leave_simulation();
        }
        self.here = WindowState {
            place: self.here.place,
            ..WindowState::default()
        };
        self.front = match Window::OF_DESIGN
            .into_iter()
            .find(|other| self.is_open(*other))
        {
            Some(other) => other,
            None => {
                // It can be hidden, and then nothing would be left to see.
                self.raised = Some(Window::Start);
                Window::Start
            }
        };
    }

    /// Closes the windows of the design.
    pub(super) fn close_design_windows(&mut self) {
        let here = self.window;
        for window in Window::OF_DESIGN {
            self.enter(window);
            self.close_window();
        }
        self.enter(here);
        self.open_window(Window::Start);
    }

    /// Opens the schematic and the board, each on one half of the screen.
    pub(super) fn show_both(&mut self, ctx: &egui::Context) {
        if self.document.is_none() {
            return;
        }
        let (screen, frame) = ctx.input(|input| {
            let viewport = input.viewport();
            (viewport.monitor_size, viewport.outer_rect)
        });
        let halves = screen.map(|screen| halves(screen, frame));
        // The one that is worked on stays in front of the start window too.
        let last = self.worked_on;
        let first = last.other();
        for window in [first, last] {
            let half = halves.map(|halves| halves[usize::from(window == Window::Board)]);
            self.open_window(window);
            let state = self.state_mut(window);
            let Some((at, size)) = half else {
                continue;
            };
            if state.is_there {
                let id = window.viewport();
                for command in [
                    ViewportCommand::Maximized(false),
                    ViewportCommand::OuterPosition(at),
                    ViewportCommand::InnerSize(size),
                    ViewportCommand::Focus,
                ] {
                    ctx.send_viewport_cmd_to(id, command);
                }
            } else {
                state.opened_at = half;
            }
        }
    }

    /// Works on the design in another window from now on. What is picked in the
    /// one before is taken over to it.
    fn take_up(&mut self, window: Window) {
        if self.worked_on == window {
            return;
        }
        self.commit_elsewhere();
        self.link_sides();
        self.worked_on = window;
        self.know_picked();
    }

    /// Puts what was typed in the window that was worked in into the design.
    fn commit_elsewhere(&mut self) {
        let here = self.window;
        self.enter(self.worked_on);
        self.commit_fields();
        self.enter(here);
    }

    /// Learns which window the user is in.
    fn follow_focus(&mut self, ctx: &egui::Context) {
        let (has_focus, is_pressed) = ctx.input(|input| {
            let has_focus = input.viewport().focused == Some(true);
            (has_focus, input.pointer.any_pressed())
        });
        let is_new = has_focus && self.focused != Some(self.window);
        if has_focus {
            self.focused = Some(self.window);
        }
        if !is_new && !is_pressed {
            return;
        }
        self.front = self.window;
        match self.window {
            Window::Start => self.commit_elsewhere(),
            window => self.take_up(window),
        }
    }

    /// The picture of the program.
    pub(crate) fn logo(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        let load = || {
            let egui::IconData {
                rgba,
                width,
                height,
            } = picture();
            let size = [width as usize, height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
            ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
        };
        self.logo.get_or_insert_with(load).clone()
    }

    /// Another window with a question, which has to be answered before
    /// anything is done here.
    fn asking(&self) -> Option<Window> {
        let mut others = Window::ALL.into_iter().filter(|it| *it != self.window);
        others.find(|window| self.is_asking(*window))
    }

    /// Whether nothing can be done in this window until a question in another
    /// one is answered.
    pub(crate) fn is_waiting(&self) -> bool {
        self.asking().is_some()
    }

    /// Shows a window, in all the room of `ui`.
    pub fn show(&mut self, window: Window, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.enter(window);
        self.here.is_there = true;
        self.here.place = ctx.input(|input| {
            let viewport = input.viewport();
            Some((viewport.outer_rect?, viewport.inner_rect?.size()))
        });
        ctx.set_theme(self.settings.theme);
        self.follow_library();
        self.follow_focus(&ctx);
        self.watch_window(&ctx);
        if let Some(asking) = self.asking() {
            // Shown as it is, but only the other window can be used.
            ui.disable();
            if ctx.input(|input| input.pointer.any_pressed()) {
                self.raised = Some(asking);
            }
        } else {
            self.shortcuts(&ctx);
        }
        self.follow_sheet();
        let mut actions = Vec::new();
        self.panels(ui, &mut actions);
        for action in actions {
            self.request(action, &ctx);
        }
        self.find(&ctx);
        if self.worked_on == window {
            self.link_sides();
        }
        self.dialogs(&ctx);
        self.keep_copy(&ctx);
        self.show_title(&ctx);
        self.tell_others(&ctx);
    }

    /// Shows only the window that is in front, where a program has no more than
    /// one. A question of another one comes first.
    fn show_front(&mut self, ui: &mut egui::Ui) {
        let window = self.in_front();
        self.show(window, ui);
        self.raised = None;
        if self.in_front() != window {
            ui.ctx().request_repaint();
        }
    }

    /// Which window is to be seen if there is room for only one.
    fn in_front(&self) -> Window {
        let mut windows = Window::ALL.into_iter();
        let asking = windows.find(|window| self.is_asking(*window));
        asking.unwrap_or(self.front)
    }

    fn is_asking(&self, window: Window) -> bool {
        self.is_open(window) && self.state(window).dialog.is_some()
    }

    /// Has the other windows drawn again if they show something that is
    /// different now, and brings one of them to the front if that was asked
    /// for.
    fn tell_others(&mut self, ctx: &egui::Context) {
        let editor = self.editor();
        let shared = Shared {
            changes: self.changes,
            revision: editor.map(nova_schematic::Editor::revision),
            is_changed: editor.is_some_and(nova_schematic::Editor::is_changed),
            picked: self.linked.clone(),
            pin: self.picked_pin.clone(),
            variant: editor.and_then(|editor| editor.variant().map(str::to_string)),
            is_asking: Window::ALL.into_iter().any(|window| self.is_asking(window)),
            is_open: Window::ALL.map(|window| self.is_open(window)),
        };
        if ctx.embed_viewports() {
            self.shared = shared;
            return;
        }
        if shared != self.shared {
            self.shared = shared;
            for window in Window::ALL {
                if window != self.window && self.is_reachable(window) {
                    ctx.request_repaint_of(window.viewport());
                }
            }
        }
        // One that is not there yet comes to the front by itself.
        if let Some(window) = self.raised.take()
            && self.is_reachable(window)
        {
            let id = window.viewport();
            ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
            ctx.request_repaint_of(id);
        }
    }

    /// Whether the system has a window, so that it can be told something.
    fn is_reachable(&self, window: Window) -> bool {
        window == Window::Start || (self.is_open(window) && self.state(window).is_there)
    }

    /// Ends the program with the start window and closes the others, unless
    /// that would lose something.
    fn watch_window(&mut self, ctx: &egui::Context) {
        let is_closing = ctx.input(|input| input.viewport().close_requested());
        // Where there is only one window, that is the one of the program.
        if ctx.viewport_id() != ViewportId::ROOT {
            if is_closing {
                self.request(Action::CloseWindow, ctx);
            }
            return;
        }
        let is_closing = is_closing || std::mem::take(&mut self.is_leaving);
        if is_closing && !self.is_quitting {
            // It is closed by the action, once nothing is lost by it.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request(Action::Quit, ctx);
        }
    }

    fn show_title(&mut self, ctx: &egui::Context) {
        let words = &self.texts.windows;
        let title = match &self.document {
            Some(document) => {
                let mark = match document.editor.is_changed() {
                    true => "*",
                    false => "",
                };
                let name = document.name();
                let design = match self.window {
                    Window::Start => format!("{name}{mark} - Nova"),
                    Window::Schematic => format!("{name}{mark} - {} - Nova", words.schematic),
                    Window::Board => format!("{name}{mark} - {} - Nova", words.board),
                };
                match &self.here.page {
                    Some(page) if page.is_changed() => format!("{}* - {design}", page.name()),
                    Some(page) => format!("{} - {design}", page.name()),
                    None => design,
                }
            }
            None => "Nova".to_string(),
        };
        if title != self.here.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.here.title = title;
        }
    }

    /// How a window of the design is opened.
    fn builder(&self, window: Window) -> ViewportBuilder {
        let builder = window.builder();
        match self.state(window).opened_at {
            Some((at, size)) => builder.with_position(at).with_inner_size(size),
            None => builder,
        }
    }
}

impl Window {
    /// The other one of the two for a design.
    pub(crate) fn other(self) -> Window {
        match self {
            Window::Board => Window::Schematic,
            _ => Window::Board,
        }
    }
}

/// The two halves of a screen, as the places of windows. `frame` is that of a
/// window on it.
fn halves(screen: Vec2, frame: Option<Rect>) -> [(Pos2, Vec2); 2] {
    // Screens left and right of the first one begin elsewhere. How far is only
    // known if all are as wide.
    let middle = frame.map_or(0.0, |frame| frame.center().x);
    let left = (middle / screen.x).floor() * screen.x;
    let size = Vec2::new(screen.x / 2.0, (screen.y - BARS).max(400.0));
    [left, left + size.x].map(|x| (Pos2::new(x, TOP), size))
}

impl eframe::App for NovaApp {
    /// Shows one window at a time in the only one there is.
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.know_graphics(frame.wgpu_render_state());
        self.show_front(ui);
    }
}

/// The program with a window of its own for the schematic and the board.
pub struct Desktop {
    app: Arc<Mutex<NovaApp>>,
}

impl Desktop {
    pub fn new(app: NovaApp) -> Self {
        Desktop {
            app: Arc::new(Mutex::new(app)),
        }
    }

    /// What all windows show.
    pub fn app(&self) -> MutexGuard<'_, NovaApp> {
        lock(&self.app)
    }

    /// Shows the start window, and has the others shown that are open.
    pub fn show(&self, ui: &mut egui::Ui) {
        let mut app = self.app();
        app.show(Window::Start, ui);
        for window in Window::OF_DESIGN {
            if !app.is_open(window) {
                continue;
            }
            let shared = Arc::clone(&self.app);
            let show = move |ui: &mut egui::Ui, _| {
                let mut app = lock(&shared);
                // It can be drawn once more after it was closed.
                if app.is_open(window) {
                    app.show(window, ui);
                }
            };
            let ctx = ui.ctx();
            ctx.show_viewport_deferred(window.viewport(), app.builder(window), show);
        }
    }
}

/// A window that broke down has said so already.
fn lock(app: &Mutex<NovaApp>) -> MutexGuard<'_, NovaApp> {
    app.lock().unwrap_or_else(PoisonError::into_inner)
}

impl eframe::App for Desktop {
    /// Asks about unsaved changes also if the window is closed while nothing of
    /// the program can be seen, when nothing is drawn.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let is_unseen = ctx.input(|input| {
            let viewport = input.viewport();
            viewport.close_requested() && viewport.visible() == Some(false)
        });
        let mut app = self.app();
        if is_unseen && !app.is_quitting {
            app.is_leaving = true;
            for command in [
                ViewportCommand::CancelClose,
                ViewportCommand::Minimized(false),
                ViewportCommand::Focus,
            ] {
                ctx.send_viewport_cmd(command);
            }
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if ui.ctx().embed_viewports() {
            return self.app().ui(ui, frame);
        }
        self.app().know_graphics(frame.wgpu_render_state());
        self.show(ui);
    }
}
