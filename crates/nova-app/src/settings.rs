//! What the user chose for the window, which is kept in a file.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use eframe::egui::{Color32, ThemePreference};
use nova_core::units::{format_mm, parse_mm};
use nova_layout::{Film, RouteMode};
use nova_parser::utils::fs::write_replacing;
use serde::{Deserialize, Serialize};

use crate::canvas::Colors;
use crate::keys::{Deed, Keymap};

/// The name of the file in the folder for the settings.
const FILE: &str = "settings.yaml";

/// The grid of a new board and a new footprint, in nanometers.
const GRID: i64 = 100_000;

/// What the user can choose.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub theme: ThemePreference,
    /// How many minutes changes stay without a copy. None is made if this is
    /// zero.
    pub autosave: u64,
    /// The grid that boards and footprints are opened with.
    pub grid: i64,
    /// Whether tracks go along with a part that is moved.
    pub is_trailing: bool,
    /// What tracks do where something is in their way.
    pub mode: RouteMode,
    /// The program that simulates. Empty if it is found by itself.
    pub ngspice: String,
    /// Whether the user did not want the standard library when it was offered.
    pub is_library_declined: bool,
    pub keys: Keymap,
    pub colors: Colors,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemePreference::System,
            autosave: 5,
            grid: GRID,
            is_trailing: true,
            mode: RouteMode::default(),
            ngspice: String::new(),
            is_library_declined: false,
            keys: Keymap::default(),
            colors: Colors::default(),
        }
    }
}

/// The settings as they are in the file. What is left out is as at first.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(skip_serializing_if = "Option::is_none")]
    theme: Option<Theme>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dark_sheet: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    autosave_minutes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracks_follow: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    in_the_way: Option<InTheWay>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ngspice: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    without_library: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    keys: BTreeMap<Deed, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    colors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Theme {
    Light,
    Dark,
}

/// What tracks do where something is in their way, as it is in the file.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum InTheWay {
    Stop,
    Around,
    Push,
}

impl Settings {
    /// Reads the settings that are kept in a folder. Returns those that there
    /// are at first if there are none, together with why if the file is wrong.
    pub(crate) fn load(folder: Option<&Path>) -> (Self, Option<String>) {
        let file = folder.map(|folder| folder.join(FILE));
        let text = file.and_then(|file| std::fs::read_to_string(file).ok());
        match text.as_deref().map(Settings::read) {
            None => (Settings::default(), None),
            Some(Ok(settings)) => (settings, None),
            Some(Err(error)) => (Settings::default(), Some(format!("{FILE}: {error}"))),
        }
    }

    /// Keeps the settings in a folder.
    pub(crate) fn save(&self, folder: Option<&Path>) -> Result<(), String> {
        let Some(folder) = folder else {
            return Ok(());
        };
        let write = || {
            std::fs::create_dir_all(folder)?;
            write_replacing(&folder.join(FILE), self.write())
        };
        write().map_err(|error| format!("{FILE}: {error}"))
    }

    /// How long changes stay without a copy.
    pub(crate) fn autosave(&self) -> Option<Duration> {
        (self.autosave > 0).then(|| Duration::from_secs(60 * self.autosave))
    }

    fn read(text: &str) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Ok(Settings::default());
        }
        let written: Written = serde_yaml_ng::from_str(text).map_err(|error| error.to_string())?;
        let first = Settings::default();
        let grid = match written.grid {
            None => first.grid,
            Some(grid) => (parse_mm(&grid).filter(|grid| *grid > 0))
                .ok_or_else(|| format!("{grid:?} is no grid"))?,
        };
        let mut colors = Colors::default();
        colors.is_sheet_dark = written.dark_sheet.unwrap_or_default();
        for (name, color) in written.colors {
            let film = Colors::FILMS
                .into_iter()
                .find(|film| film_name(*film) == name);
            let film = film.ok_or_else(|| format!("{name:?} has no color"))?;
            let read = Color32::from_hex(&color).map_err(|_| format!("{color:?} is no color"))?;
            colors.set(film, read);
        }
        Ok(Settings {
            theme: match written.theme {
                None => ThemePreference::System,
                Some(Theme::Light) => ThemePreference::Light,
                Some(Theme::Dark) => ThemePreference::Dark,
            },
            autosave: written.autosave_minutes.unwrap_or(first.autosave),
            grid,
            is_trailing: written.tracks_follow.unwrap_or(first.is_trailing),
            mode: match written.in_the_way {
                None => first.mode,
                Some(InTheWay::Stop) => RouteMode::Stop,
                Some(InTheWay::Around) => RouteMode::Around,
                Some(InTheWay::Push) => RouteMode::Push,
            },
            ngspice: written.ngspice,
            is_library_declined: written.without_library.unwrap_or_default(),
            keys: Keymap::read(written.keys)?,
            colors,
        })
    }

    /// What is not as at first, for the file.
    fn write(&self) -> String {
        let first = Settings::default();
        let changed = |film: &Film| self.colors.is_changed(*film);
        let colors = Colors::FILMS.into_iter().filter(changed).map(|film| {
            let [red, green, blue, _] = self.colors.mark(film, false).to_array();
            let color = format!("#{red:02x}{green:02x}{blue:02x}");
            (film_name(film), color)
        });
        let written = Written {
            theme: match self.theme {
                ThemePreference::System => None,
                ThemePreference::Light => Some(Theme::Light),
                ThemePreference::Dark => Some(Theme::Dark),
            },
            dark_sheet: Some(self.colors.is_sheet_dark).filter(|is_dark| *is_dark),
            autosave_minutes: Some(self.autosave).filter(|time| *time != first.autosave),
            grid: Some(self.grid)
                .filter(|grid| *grid != first.grid)
                .map(format_mm),
            tracks_follow: Some(self.is_trailing).filter(|follow| !follow),
            in_the_way: Some(self.mode)
                .filter(|mode| *mode != first.mode)
                .map(|mode| match mode {
                    RouteMode::Stop => InTheWay::Stop,
                    RouteMode::Around => InTheWay::Around,
                    RouteMode::Push => InTheWay::Push,
                }),
            ngspice: self.ngspice.trim().to_string(),
            without_library: self.is_library_declined.then_some(true),
            keys: self.keys.written(),
            colors: colors.collect(),
        };
        match serde_yaml_ng::to_string(&written) {
            // Nothing in it at all is written like this.
            Ok(text) if text.trim() == "{}" => String::new(),
            Ok(text) => text,
            Err(_) => String::new(),
        }
    }
}

/// What a film is called in the file.
fn film_name(film: Film) -> String {
    use nova_core::{Layer, Side};
    match film {
        Film::Copper(Layer::Top) => "front",
        Film::Copper(Layer::Bottom) => "back",
        Film::Copper(Layer::Inner(number)) => return format!("inner_{number}"),
        Film::Thru => "through_pads",
        Film::Ink(Side::Top) => "print_front",
        Film::Ink(Side::Bottom) => "print_back",
        Film::Courtyard(Side::Top) => "courtyard_front",
        Film::Courtyard(Side::Bottom) => "courtyard_back",
        Film::Note => "notes",
        Film::Edge => "outline",
        Film::Air => "air_wires",
        _ => "",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_as_they_are_written() {
        let mut settings = Settings::default();
        assert_eq!(settings.write(), "");
        assert_eq!(Settings::read(""), Ok(settings.clone()));

        settings.theme = ThemePreference::Dark;
        settings.colors.is_sheet_dark = true;
        settings.is_library_declined = true;
        settings.autosave = 0;
        settings.grid = 50_000;
        settings.is_trailing = false;
        settings.mode = RouteMode::Push;
        settings.ngspice = "/opt/ngspice".to_string();
        settings
            .colors
            .set(Film::Note, Color32::from_rgb(1, 2, 0xff));
        let text = settings.write();
        assert!(text.contains("notes: '#0102ff'"), "{text}");
        assert_eq!(Settings::read(&text), Ok(settings));
    }

    #[test]
    fn what_is_wrong_in_the_file_is_said() {
        for (text, error) in [
            ("grid: 5 apples", "\"5 apples\" is no grid"),
            ("grid: 0mm", "\"0mm\" is no grid"),
            ("colors: {front: red}", "\"red\" is no color"),
            ("colors: {inner_40: '#000000'}", "\"inner_40\" has no color"),
            ("keys: {wire: [Strg+W]}", "\"Strg+W\" are no keys"),
        ] {
            assert_eq!(Settings::read(text), Err(error.to_string()));
        }
        assert!(Settings::read("teme: dark").is_err());
    }
}
