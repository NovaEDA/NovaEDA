//! Groups, and what of a sheet or a board can be picked.

use std::sync::Arc;

use eframe::egui::{self, CollapsingHeader};
use nova_core::Id;
use nova_layout::BoardKind;
use nova_schematic::SheetKind;

use crate::app::{Action, NovaApp};
use crate::language::{PickTexts, Texts};

/// What a kind of thing on the board is called.
fn board_kind(kind: BoardKind, words: &PickTexts) -> &str {
    match kind {
        BoardKind::Part => &words.parts,
        BoardKind::LockedPart => &words.locked_parts,
        BoardKind::Reference => &words.references,
        BoardKind::Track => &words.tracks,
        BoardKind::Via => &words.vias,
        BoardKind::Zone => &words.zones,
        BoardKind::Keepout => &words.keepouts,
        BoardKind::Hole => &words.holes,
        BoardKind::Drawing => &words.drawings,
        BoardKind::Dimension => &words.dimensions,
        BoardKind::Edge => &words.edges,
    }
}

/// What a kind of thing on a sheet is called.
fn sheet_kind(kind: SheetKind, words: &PickTexts) -> &str {
    match kind {
        SheetKind::Symbol => &words.symbols,
        SheetKind::Wire => &words.wires,
        SheetKind::Label => &words.labels,
        SheetKind::Block => &words.blocks,
        SheetKind::Drawing => &words.drawings,
    }
}

/// Every kind with a box to say whether it can be picked. Returns what is to be
/// changed.
fn boxes<K: Copy>(
    ui: &mut egui::Ui,
    kinds: &[(K, &str, bool)],
    words: &PickTexts,
) -> Vec<(K, bool)> {
    let off = kinds.iter().filter(|(.., is_on)| !is_on).count();
    let title = match off {
        0 => words.title.clone(),
        off => words.title_off.replace("{count}", &off.to_string()),
    };
    let mut changes = Vec::new();
    let header = CollapsingHeader::new(title).id_salt("what can be picked");
    header.show(ui, |ui| {
        ui.weak(&words.about);
        for (kind, name, is_on) in kinds {
            let mut is_on = *is_on;
            if ui.checkbox(&mut is_on, *name).changed() {
                changes.push((*kind, is_on));
            }
        }
        let all = egui::Button::new(&words.all);
        if ui.add_enabled(off > 0, all).clicked() {
            changes.extend(kinds.iter().map(|(kind, ..)| (*kind, true)));
        }
    });
    changes
}

impl NovaApp {
    /// What can be picked of the board, or else of the sheet.
    pub(crate) fn pick_boxes(&mut self, ui: &mut egui::Ui) {
        let texts = Arc::clone(&self.texts);
        let words = &texts.pick;
        if self.board_page().is_some() {
            let Some(page) = &mut self.board else {
                return;
            };
            let editor = page.editor_mut();
            let kinds = BoardKind::ALL;
            let kinds = kinds.map(|kind| (kind, board_kind(kind, words), editor.is_pickable(kind)));
            for (kind, is_on) in boxes(ui, &kinds, words) {
                editor.set_pickable(kind, is_on);
            }
        } else if let Some(editor) = self.editor_mut() {
            let kinds = SheetKind::ALL;
            let kinds = kinds.map(|kind| (kind, sheet_kind(kind, words), editor.is_pickable(kind)));
            for (kind, is_on) in boxes(ui, &kinds, words) {
                editor.set_pickable(kind, is_on);
            }
        }
    }

    /// The group that is selected on the board, or else on the sheet.
    pub(crate) fn selected_group(&self) -> Option<Id> {
        let group = match self.board_page() {
            Some(page) => page.editor().group(),
            None => self.editor()?.group(),
        };
        group.map(|(id, _)| id)
    }

    /// Whether anything that is selected is in a group.
    fn is_in_group(&self) -> bool {
        let Some(editor) = self.editor() else {
            return false;
        };
        let board = &editor.project().board.groups;
        match self.board_page() {
            Some(page) => {
                let selected = page.editor().selection().iter();
                let mut ids = selected.filter_map(|item| item.id());
                ids.any(|id| nova_core::Bundle::of(board, id).is_some())
            }
            None => {
                let groups = &editor.page().groups;
                let mut ids = editor.selection().iter();
                ids.any(|id| nova_core::Bundle::of(groups, *id).is_some())
            }
        }
    }

    /// What makes a group of what is selected and takes it apart, as far as
    /// that is possible.
    pub(crate) fn group_entries(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let words = &self.texts.group;
        let can_group = self.selected_count() > 1 && self.selected_group().is_none();
        ui.add_enabled_ui(can_group, |ui| {
            self.entry(ui, actions, &words.make, Action::Group);
        });
        ui.add_enabled_ui(self.is_in_group(), |ui| {
            self.entry(ui, actions, &words.undo, Action::Ungroup);
        });
    }

    /// Says why no group was made or taken apart.
    pub(crate) fn no_group(texts: &Texts, is_making: bool) -> String {
        match is_making {
            true => texts.group.too_few.clone(),
            false => texts.group.none.clone(),
        }
    }
}
