//! What the start window says about loading the standard library.

use std::time::Duration;

use eframe::egui::{self, ProgressBar, RichText};

use crate::app::NovaApp;
use crate::language::Texts;
use crate::library::{Depot, Halt, Load, Phase};

/// How often it is looked how far a load is.
const LOOK: Duration = Duration::from_millis(100);

/// How wide the bar is that shows how far a load is.
const BAR: f32 = 320.0;

/// Loading the standard library, as the start window shows it.
#[derive(Debug)]
pub(crate) struct Supply {
    depot: Depot,
    /// The version that is there, if one was loaded.
    version: Option<String>,
    /// Whether there is anything about it in the start window.
    is_shown: bool,
    /// How high that was when it was drawn last.
    height: f32,
    load: Option<Load>,
    end: Option<End>,
}

/// How the last load ended.
#[derive(Debug)]
enum End {
    /// It was the newest one that is there already.
    Same,
    Failed(String),
}

/// What the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    Load,
    Stop,
    Hide,
}

impl Supply {
    fn show(&self, ui: &mut egui::Ui, texts: &Texts) -> Option<Wish> {
        let words = &texts.library;
        ui.add_space(8.0);
        ui.label(RichText::new(&words.title).strong());
        let mut wish = None;
        let mut button = |ui: &mut egui::Ui, name: &str, asked: Wish| {
            if ui.button(name).clicked() {
                wish = Some(asked);
            }
        };
        if let Some(load) = &self.load {
            let (phase, done) = load.seen();
            let text = match phase {
                Phase::Asking => &words.asking,
                Phase::Loading => &words.loading,
                Phase::Unpacking => &words.unpacking,
            };
            ui.label(text);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(ProgressBar::new(done).desired_width(BAR).show_percentage());
                button(ui, &texts.buttons.cancel, Wish::Stop);
            });
            ui.ctx().request_repaint_after(LOOK);
        } else {
            let here = |version: &String| words.here.replace("{version}", version);
            let is_here = self.version.is_some();
            match (&self.end, &self.version) {
                (Some(End::Failed(error)), _) => {
                    ui.colored_label(ui.visuals().error_fg_color, &words.failed);
                    ui.weak(error);
                }
                (Some(End::Same), Some(version)) => {
                    ui.label(format!("{} {}", here(version), words.newest));
                }
                (_, Some(version)) => {
                    ui.label(here(version));
                }
                (_, None) => {
                    ui.label(&words.offer);
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let load = match (&self.end, is_here) {
                    (Some(End::Failed(_)), _) => &words.again,
                    (_, true) => &words.look,
                    (_, false) => &words.load,
                };
                button(ui, load, Wish::Load);
                let hide = if is_here { &words.hide } else { &words.later };
                button(ui, hide, Wish::Hide);
            });
        }
        ui.add_space(8.0);
        wish
    }

    fn begin(&mut self) {
        self.end = None;
        match self.depot.load() {
            Ok(load) => self.load = Some(load),
            Err(error) => self.end = Some(End::Failed(error)),
        }
    }
}

impl NovaApp {
    /// Lets the user load the standard library. If none was loaded yet, the
    /// start window offers it until the user does not want it. Nothing is asked
    /// of the source before that is accepted.
    pub fn use_depot(&mut self, depot: Depot) {
        let version = depot.version();
        self.supply = Some(Supply {
            is_shown: version.is_none() && !self.settings.is_library_declined,
            version,
            depot,
            height: 0.0,
            load: None,
            end: None,
        });
    }

    /// Shows in the start window what there is to do about the standard
    /// library.
    pub(crate) fn show_library(&mut self) {
        if let Some(supply) = &mut self.supply {
            supply.is_shown = true;
            self.changes += 1;
            self.open_window(crate::app::Window::Start);
        }
    }

    pub(super) fn library_panel(&mut self, ui: &mut egui::Ui) {
        let Some(supply) = self.supply.as_ref().filter(|supply| supply.is_shown) else {
            return;
        };
        let shown = egui::Panel::bottom("library").show(ui, |ui| {
            let wish = supply.show(ui, &self.texts);
            (wish, ui.min_rect().height())
        });
        let (wish, height) = shown.inner;
        let Some(supply) = &mut self.supply else {
            return;
        };
        if std::mem::replace(&mut supply.height, height) != height {
            // The panel is only as high as that when it is drawn again.
            ui.ctx().request_repaint();
        }
        match wish {
            Some(Wish::Load) => supply.begin(),
            Some(Wish::Stop) => {
                if let Some(load) = &supply.load {
                    load.stop();
                }
            }
            Some(Wish::Hide) => {
                supply.is_shown = false;
                supply.end = None;
                if supply.version.is_none() {
                    let mut settings = self.settings.clone();
                    settings.is_library_declined = true;
                    self.change_settings(settings);
                }
            }
            None => return,
        }
        ui.ctx().request_repaint();
    }

    /// Uses the standard library that was being loaded, once it is there.
    pub(crate) fn follow_library(&mut self) {
        let Some(supply) = &mut self.supply else {
            return;
        };
        let Some(load) = supply.load.take_if(|load| load.is_done()) else {
            return;
        };
        let end = load.end();
        let before = std::mem::replace(&mut supply.version, supply.depot.version());
        let is_new = supply.version != before;
        self.changes += 1;
        match end {
            Ok(folder) if is_new => self.use_library(folder),
            Ok(_) => supply.end = Some(End::Same),
            Err(Halt::Stopped) => {}
            Err(Halt::Failed(error)) => supply.end = Some(End::Failed(error)),
        }
    }
}
