//! The window in which the user chooses how the program looks and behaves,
//! and which keys do what.

use eframe::egui::color_picker::{Alpha, color_edit_button_srgba};
use eframe::egui::{
    self, Button, ComboBox, Grid, RichText, Role, ScrollArea, TextEdit, ThemePreference, WidgetInfo,
};
use nova_layout::Film;

use super::choose_grid;
use crate::board::{film_name, modes};
use crate::canvas::Colors;
use crate::keys::{Deed, Section, pressed, shown};
use crate::language::Texts;
use crate::popup::popup;
use crate::settings::Settings;

/// After how many minutes a copy of changes can be made.
const MINUTES: [u64; 6] = [0, 1, 2, 5, 10, 30];

/// A part of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Part {
    General,
    Colors,
    Keys,
}

/// The settings while they are changed.
#[derive(Debug)]
pub(crate) struct Changing {
    pub settings: Settings,
    part: Part,
    /// What the next key that is pressed is for.
    waits: Option<Deed>,
    /// What became of the last key.
    note: String,
    /// What is looked for in the list of keys.
    search: String,
}

/// How changing went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Changed {
    /// The window stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be as chosen.
    So,
}

impl Changing {
    pub(crate) fn new(settings: Settings, part: Part) -> Self {
        Changing {
            settings,
            part,
            waits: None,
            note: String::new(),
            search: String::new(),
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Changed {
        self.take_key(ctx, texts);
        let words = &texts.settings;
        let shown = popup(ctx, "settings", |ui| {
            ui.set_width(520.0);
            ui.heading(&words.title);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (part, name) in [
                    (Part::General, &words.general),
                    (Part::Colors, &words.colors),
                    (Part::Keys, &words.keys),
                ] {
                    if ui.selectable_label(part == self.part, name).clicked() {
                        self.part = part;
                        self.waits = None;
                    }
                }
            });
            ui.separator();
            if self.part == Part::Keys {
                self.search_field(ui, texts);
            }
            // As high for each part, so that the buttons stay where they are.
            let area = ScrollArea::vertical().id_salt(self.part as u8);
            area.auto_shrink(false)
                .min_scrolled_height(380.0)
                .max_height(380.0)
                .show(ui, |ui| match self.part {
                    Part::General => self.general(ui, texts),
                    Part::Colors => self.colors(ui, texts),
                    Part::Keys => self.keys(ui, texts),
                });
            ui.separator();
            ui.horizontal(|ui| {
                let ok = ui.button(&texts.buttons.ok).clicked();
                let cancel = ui.button(&texts.buttons.cancel).clicked();
                if self.part == Part::Keys && ui.button(&words.reset_all).clicked() {
                    self.settings.keys = Default::default();
                    self.note.clear();
                }
                (ok, cancel)
            })
            .inner
        });
        let (ok, cancel) = shown.inner;
        match () {
            () if ok => Changed::So,
            () if cancel || shown.should_close() => Changed::Nothing,
            () => Changed::Open,
        }
    }

    /// Gives what waits for a key the one that was pressed.
    fn take_key(&mut self, ctx: &egui::Context, texts: &Texts) {
        let words = &texts.settings;
        let Some(deed) = self.waits else {
            return;
        };
        let Some(keys) = pressed(ctx) else {
            return;
        };
        self.waits = None;
        if keys.logical_key == egui::Key::Escape {
            return;
        }
        self.note = match self.settings.keys.give(deed, keys) {
            Ok(None) => String::new(),
            Ok(Some(other)) => words.taken.replace("{name}", other.name(texts)),
            Err(other) => (words.fixed)
                .replace("{key}", &shown(ctx, keys))
                .replace("{name}", other.name(texts)),
        };
    }

    fn general(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.settings;
        let theme = |theme| match theme {
            ThemePreference::System => &words.system,
            ThemePreference::Light => &words.light,
            ThemePreference::Dark => &words.dark,
        };
        let minutes = |minutes: u64| match minutes {
            0 => words.never.clone(),
            1 => words.one_minute.clone(),
            count => words.minutes.replace("{count}", &count.to_string()),
        };
        let settings = &mut self.settings;
        ui.horizontal(|ui| {
            let title = ui.label(&words.theme).id;
            ComboBox::from_id_salt("theme")
                .selected_text(theme(settings.theme))
                .show_ui(ui, |ui| {
                    for choice in [
                        ThemePreference::System,
                        ThemePreference::Light,
                        ThemePreference::Dark,
                    ] {
                        ui.selectable_value(&mut settings.theme, choice, theme(choice));
                    }
                })
                .response
                .labelled_by(title);
        });
        ui.horizontal(|ui| {
            if let Some(grid) = choose_grid(ui, &texts.footprint.grid, settings.grid) {
                settings.grid = grid;
            }
            ui.weak(&words.grid_note);
        });
        ui.horizontal(|ui| {
            let title = ui.label(&words.autosave).id;
            ComboBox::from_id_salt("autosave")
                .selected_text(minutes(settings.autosave))
                .show_ui(ui, |ui| {
                    for choice in MINUTES {
                        ui.selectable_value(&mut settings.autosave, choice, minutes(choice));
                    }
                })
                .response
                .labelled_by(title);
        });
        ui.checkbox(&mut settings.is_trailing, &words.trailing);
        ui.horizontal(|ui| {
            let title = ui.label(&words.in_the_way).id;
            let list = ComboBox::from_id_salt("mode");
            modes(ui, list, title, &mut settings.mode, &texts.board);
        });
        ui.horizontal(|ui| {
            let title = ui.label(&words.ngspice).id;
            let field = TextEdit::singleline(&mut settings.ngspice).hint_text(&words.found);
            ui.add(field.desired_width(260.0)).labelled_by(title);
            if ui.button(&words.choose).clicked()
                && let Some(program) = rfd::FileDialog::new().pick_file()
            {
                settings.ngspice = program.display().to_string();
            }
        });
    }

    fn colors(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.settings;
        let colors = &mut self.settings.colors;
        ui.checkbox(&mut colors.is_sheet_dark, &words.dark_sheet);
        ui.separator();
        Grid::new("colors").num_columns(3).show(ui, |ui| {
            for film in Colors::FILMS {
                let name = match film {
                    // The number of lines means nothing here.
                    Film::Air => words.air.clone(),
                    film => film_name(film, &texts.board),
                };
                let title = ui.label(&name).id;
                let mut color = colors.mark(film, false);
                let button = color_edit_button_srgba(ui, &mut color, Alpha::Opaque);
                if button.labelled_by(title).changed() {
                    colors.set(film, color);
                }
                if colors.is_changed(film) && reset_button(ui, texts, &name) {
                    colors.reset(film);
                }
                ui.end_row();
            }
        });
    }

    fn search_field(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        ui.horizontal(|ui| {
            let title = ui.label(&texts.symbols.search).id;
            let field = TextEdit::singleline(&mut self.search).desired_width(160.0);
            ui.add(field).labelled_by(title);
            ui.label(match self.waits {
                Some(_) => &texts.settings.press,
                None => &self.note,
            });
        });
        ui.add_space(4.0);
    }

    fn keys(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.settings;
        let search = self.search.trim().to_lowercase();
        for section in Section::ALL {
            let deeds = Deed::ALL.iter().copied().filter(|deed| {
                deed.section() == section && deed.name(texts).to_lowercase().contains(&search)
            });
            let mut deeds = deeds.peekable();
            if deeds.peek().is_none() {
                continue;
            }
            ui.add_space(4.0);
            ui.strong(section.name(texts));
            let list = Grid::new(("keys", section as u8)).num_columns(3);
            list.min_col_width(170.0).striped(true).show(ui, |ui| {
                for deed in deeds {
                    self.key(ui, texts, deed, words);
                    ui.end_row();
                }
            });
        }
    }

    /// One line of the list of keys.
    fn key(
        &mut self,
        ui: &mut egui::Ui,
        texts: &Texts,
        deed: Deed,
        words: &crate::language::SettingsTexts,
    ) {
        let name = deed.name(texts);
        ui.label(name);
        let keys = self.settings.keys.of(deed).into_iter();
        let keys: Vec<String> = keys.map(|keys| shown(ui.ctx(), keys)).collect();
        let is_waiting = self.waits == Some(deed);
        let (text, spoken) = match keys.is_empty() {
            true => ("–".to_string(), words.no_key.clone()),
            false => (keys.join("  "), keys.join(", ")),
        };
        let text = if is_waiting { "…".to_string() } else { text };
        let button = Button::selectable(is_waiting, RichText::new(text).monospace());
        let is_free = !deed.is_fixed();
        let button = ui.add_enabled(is_free, button.min_size([170.0, 0.0].into()));
        let spoken = format!("{name}: {spoken}");
        button.widget_info(|| WidgetInfo::labeled(Role::Button, is_free, &spoken));
        if button.clicked() {
            self.waits = (!is_waiting).then_some(deed);
            self.note.clear();
        }
        if self.settings.keys.is_changed(deed) && reset_button(ui, texts, name) {
            self.settings.keys.reset(deed);
            self.note.clear();
        }
    }
}

/// A button that makes something as it was at first.
fn reset_button(ui: &mut egui::Ui, texts: &Texts, name: &str) -> bool {
    let words = &texts.settings;
    let button = ui.button(&words.reset);
    let spoken = format!("{} {name}", words.reset);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    button.clicked()
}
