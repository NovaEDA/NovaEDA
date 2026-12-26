//! Driving the window without a screen.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Role, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::Point;
use nova_schematic::GRID;

use super::TempDir;

pub type Window = Harness<'static, NovaApp>;

/// The window of the schematic if a project is open, or else the one to start
/// from.
pub fn window(mut app: NovaApp) -> Window {
    app.open_window(nova_app::Window::Schematic);
    let mut window = Harness::builder()
        .with_size(Vec2::new(1280.0, 800.0))
        // Opening a project lays out several new panels at once.
        .with_max_steps(20)
        // Fast enough for two clicks to be a double click.
        .with_step_dt(0.01)
        .build_eframe(move |_| app);
    window.run();
    window
}

/// A window with a new project called `blink`.
pub fn project(dir: &TempDir) -> Window {
    let mut app = NovaApp::new(None);
    app.create(&dir.path("blink"));
    assert!(app.editor().is_some(), "{}", app.message());
    window(app)
}

/// A point so many grid steps right of and below the origin.
pub fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

pub fn screen(window: &Window, point: Point) -> Pos2 {
    window.state().screen_position(point)
}

pub fn click_at(window: &mut Window, at: Pos2) {
    window.hover_at(at);
    window.drag_at(at);
    window.drop_at(at);
    window.run();
}

/// Opens the menu of what is at a point of the screen.
pub fn right_click_at(window: &mut Window, at: Pos2) {
    window.hover_at(at);
    for pressed in [true, false] {
        window.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    window.run();
}

pub fn drag(window: &mut Window, from: Pos2, to: Pos2) {
    window.hover_at(from);
    window.drag_at(from);
    window.step();
    window.hover_at(from + (to - from) / 2.0);
    window.step();
    window.hover_at(to);
    window.step();
    window.drop_at(to);
    window.run();
}

pub fn press(window: &mut Window, key: Key) {
    window.key_press(key);
    window.run();
}

pub fn command(window: &mut Window, key: Key) {
    window.key_press_modifiers(Modifiers::COMMAND, key);
    window.run();
}

pub fn button(window: &mut Window, label: &str) {
    window.get_by_label(label).click();
    window.run();
}

/// Whether some widget's text holds `part`.
pub fn shows(window: &Window, part: &str) -> bool {
    window.query_all_by_label_contains(part).next().is_some()
}

pub fn is_dialog_open(window: &Window) -> bool {
    window.query_by_role(Role::Dialog).is_some()
}

/// Puts `text` into the field called `label`, in the place of what is there.
pub fn retype(window: &mut Window, label: &str, text: &str) {
    let of_lines = window.query_by_role_and_label(Role::MultilineTextInput, label);
    let role = match of_lines.is_some() {
        true => Role::MultilineTextInput,
        false => Role::TextInput,
    };
    window.get_by_role_and_label(role, label).focus();
    window.run();
    command(window, Key::A);
    press(window, Key::Backspace);
    window.get_by_role_and_label(role, label).type_text(text);
    window.run();
}
