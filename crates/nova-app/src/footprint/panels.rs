//! The values of the footprint that is drawn, and the list of its pads.

use std::sync::Arc;

use eframe::egui::{self, Button};
use nova_core::Land;
use nova_core::reference::natural_cmp;
use nova_layout::{Piece, PieceId};

use crate::app::{Action, NovaApp, Page};
use crate::panels::numbered_list;

use super::FootprintPage;
use super::fields::{kind_name, rows_of, shape_name};

impl NovaApp {
    /// The values of the selected piece, or of the footprint if none is.
    pub(crate) fn footprint_values(&mut self, ui: &mut egui::Ui) {
        let Some(page) = self.footprint_page() else {
            return;
        };
        let mut selected = page.editor.selection().iter().copied();
        let (id, more) = (selected.next(), selected.next().is_some());
        if more {
            self.commit_page();
            let count = (self.footprint_editor()).map_or(0, |editor| editor.selection().len());
            let many = &self.texts.footprint.many;
            ui.heading(&self.texts.properties.title);
            ui.weak(many.replace("{count}", &count.to_string()));
            return;
        }
        if !page.values.is_of(id) {
            self.commit_page();
        }
        let texts = Arc::clone(&self.texts);
        let Some(Page::Footprint(FootprintPage { editor, values, .. })) = &mut self.here.page
        else {
            return;
        };
        let words = &texts.footprint;
        ui.heading(match id.and_then(|id| editor.piece(id)) {
            None => &words.properties,
            Some(Piece::Land(_)) => &words.pad,
            Some(Piece::Hole(_)) => &words.hole,
            Some(Piece::Keepout(_)) => &words.courtyard,
            Some(Piece::Ink(ink)) => shape_name(&ink.shape, &texts),
        });
        let read = || rows_of(editor, id, &texts);
        if values.show(ui, editor.revision(), id, read) {
            self.commit_page();
        }
    }

    /// Every pad by its number. A click on one selects it.
    pub(crate) fn pad_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.footprint_editor() else {
            return;
        };
        let mut pads: Vec<(usize, &Land)> = editor.footprint().lands.iter().enumerate().collect();
        pads.sort_by(|(_, a), (_, b)| natural_cmp(&a.number, &b.number));
        let words = &self.texts.footprint;
        numbered_list(ui, &words.pads, &words.no_pads, pads.len(), |ui, row| {
            let (index, land) = pads[row];
            let id = PieceId::Land(index);
            let kind = kind_name(land.kind, &self.texts);
            let name = format!("{}  {kind}", land.number);
            let selected = editor.selection().contains(&id);
            let line = Button::selectable(selected, name).truncate();
            if ui.add(line).clicked() {
                actions.push(Action::SelectPiece(id));
            }
        });
    }
}
