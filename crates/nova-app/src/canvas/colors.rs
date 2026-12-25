//! The colors of the drawings, which the user can change.

use std::collections::BTreeMap;

use eframe::egui::Color32;
use nova_core::{Layer, Side};
use nova_layout::Film;
use nova_schematic::Item;

/// What is around the copper.
pub(crate) const BOARD: Color32 = Color32::from_rgb(0x10, 0x18, 0x22);

/// The colors of the layers inside of a board, which are used again after
/// the last one.
const INNER: [Color32; 8] = [
    Color32::from_rgb(0x7f, 0xc8, 0x7f),
    Color32::from_rgb(0xce, 0x7d, 0x2c),
    Color32::from_rgb(0x4f, 0xcb, 0xcb),
    Color32::from_rgb(0xdb, 0x62, 0x8b),
    Color32::from_rgb(0xa7, 0xa5, 0xc6),
    Color32::from_rgb(0x28, 0xb0, 0x8a),
    Color32::from_rgb(0x9a, 0x6f, 0xd6),
    Color32::from_rgb(0xb8, 0xc0, 0x4a),
];

/// The colors of sheets, symbols, footprints and boards.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Colors {
    /// Whether sheets and symbols are drawn on black, and not on white.
    pub is_sheet_dark: bool,
    /// Those that the user changed.
    changed: BTreeMap<Film, Color32>,
}

impl Colors {
    /// What can have another color.
    pub(crate) const FILMS: [Film; 18] = [
        Film::Copper(Layer::Top),
        Film::Copper(Layer::Inner(1)),
        Film::Copper(Layer::Inner(2)),
        Film::Copper(Layer::Inner(3)),
        Film::Copper(Layer::Inner(4)),
        Film::Copper(Layer::Inner(5)),
        Film::Copper(Layer::Inner(6)),
        Film::Copper(Layer::Inner(7)),
        Film::Copper(Layer::Inner(8)),
        Film::Copper(Layer::Bottom),
        Film::Thru,
        Film::Ink(Side::Top),
        Film::Ink(Side::Bottom),
        Film::Courtyard(Side::Top),
        Film::Courtyard(Side::Bottom),
        Film::Edge,
        Film::Note,
        Film::Air,
    ];

    /// The color of what is on a film, and that of what is selected there.
    pub(crate) fn mark(&self, film: Film, selected: bool) -> Color32 {
        let film = match film {
            Film::Drill => return BOARD,
            Film::Number(_) if selected => return BOARD,
            Film::Number(_) => return Color32::WHITE,
            Film::Fill(layer) | Film::Zone(layer) | Film::Barred(layer) => Film::Copper(layer),
            film => film,
        };
        let film = match film {
            Film::Copper(Layer::Inner(number)) => {
                let place = usize::from(number).saturating_sub(1) % INNER.len();
                Film::Copper(Layer::Inner(place as u8 + 1))
            }
            film => film,
        };
        let color = self.changed.get(&film).copied();
        let color = color.unwrap_or_else(|| first(film));
        match selected {
            true => color.lerp_to_gamma(Color32::WHITE, 0.65),
            false => color,
        }
    }

    pub(crate) fn set(&mut self, film: Film, color: Color32) {
        match color == first(film) {
            true => self.changed.remove(&film),
            false => self.changed.insert(film, color),
        };
    }

    /// Gives something the color that it had at first.
    pub(crate) fn reset(&mut self, film: Film) {
        self.changed.remove(&film);
    }

    pub(crate) fn is_changed(&self, film: Film) -> bool {
        self.changed.contains_key(&film)
    }

    /// What sheets and symbols are drawn on.
    pub(crate) fn sheet(&self) -> Color32 {
        match self.is_sheet_dark {
            true => Color32::from_rgb(0x14, 0x17, 0x1c),
            false => Color32::WHITE,
        }
    }

    /// The dots of a grid on a sheet. The higher the strength, the better
    /// they are seen.
    pub(crate) fn dot(&self, strength: u8) -> Color32 {
        match self.is_sheet_dark {
            true => Color32::from_gray(0x14 + strength),
            false => Color32::from_gray(0xff - strength),
        }
    }

    /// The color of a part of a schematic or a symbol.
    pub(crate) fn item(&self, item: &Item, alpha: u8) -> Color32 {
        let mut color = item.layer.color();
        if self.is_sheet_dark {
            // As far from black as it is from white else.
            let lighter = 0xff - color.into_iter().max().unwrap_or_default();
            color = color.map(|part| (f32::from(part + lighter) * 0.88) as u8);
        }
        let [red, green, blue] = color;
        Color32::from_rgba_unmultiplied(red, green, blue, alpha)
    }
}

/// The color of something before it was changed.
fn first(film: Film) -> Color32 {
    match film {
        Film::Copper(Layer::Top) => Color32::from_rgb(0xc8, 0x34, 0x34),
        Film::Copper(Layer::Bottom) => Color32::from_rgb(0x4d, 0x7f, 0xc4),
        Film::Copper(Layer::Inner(number)) => {
            INNER[usize::from(number).saturating_sub(1) % INNER.len()]
        }
        Film::Thru => Color32::from_rgb(0xb8, 0x98, 0x38),
        Film::Ink(Side::Top) => Color32::from_rgb(0xe6, 0xe2, 0xc4),
        Film::Ink(Side::Bottom) => Color32::from_rgb(0xd8, 0xa2, 0x98),
        Film::Courtyard(Side::Top) => Color32::from_rgb(0xe0, 0x40, 0xc8),
        Film::Courtyard(Side::Bottom) => Color32::from_rgb(0x40, 0xc8, 0xe0),
        Film::Edge => Color32::from_rgb(0xf0, 0xe0, 0x50),
        Film::Air => Color32::from_rgb(0xd8, 0xe4, 0xf0),
        _ => Color32::from_rgb(0x9a, 0xa6, 0xb4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_on_a_layer_has_its_color() {
        let mut colors = Colors::default();
        let red = Color32::from_rgb(1, 2, 3);
        colors.set(Film::Copper(Layer::Inner(2)), red);
        assert_eq!(colors.mark(Film::Zone(Layer::Inner(2)), false), red);
        // There are more layers than colors.
        assert_eq!(colors.mark(Film::Copper(Layer::Inner(10)), false), red);
        assert_ne!(colors.mark(Film::Copper(Layer::Inner(1)), false), red);
        colors.set(Film::Copper(Layer::Inner(2)), INNER[1]);
        assert_eq!(colors, Colors::default());
    }

    #[test]
    fn a_dark_sheet_has_light_lines() {
        let ends = Default::default();
        let item = Item {
            id: None,
            pin: None,
            layer: nova_schematic::Layer::Label,
            width: 0,
            figure: nova_schematic::Figure::Line {
                from: ends,
                to: ends,
            },
        };
        let mut colors = Colors::default();
        assert_eq!(colors.item(&item, 255), Color32::BLACK);
        colors.is_sheet_dark = true;
        assert!(colors.item(&item, 255).intensity() > 0.7);
        assert!(colors.sheet().intensity() < 0.1);
    }
}
