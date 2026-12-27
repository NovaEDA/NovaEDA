//! What is picked on the sheet and on the board, each taken over to the other
//! window.

use std::collections::BTreeSet;

use nova_core::{Area, Id, NetPin, Point, Project, whole};
use nova_layout::BoardItem;

use super::{NovaApp, Window};

/// What is picked in the window that is worked in.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Picked {
    /// The symbols, or the symbols of the parts.
    symbols: BTreeSet<Id>,
    /// The net that is highlighted.
    net: Option<String>,
}

impl NovaApp {
    /// The pin that was clicked last, itself or its pad, while its part is
    /// selected.
    pub fn picked_pin(&self) -> Option<&NetPin> {
        self.picked_pin.as_ref()
    }

    /// Remembers the pin or the pad at a point that was clicked in this window.
    pub(crate) fn pick_pin(&mut self, at: Point, reach: i64) {
        self.picked_pin = match (&self.board_page(), self.editor()) {
            (Some(page), Some(editor)) => {
                let project = editor.project();
                let pad = page.editor().pad_at(project, at, reach);
                pad.and_then(|(part, number)| {
                    let symbol = symbol_of(project, part)?;
                    Some(NetPin { symbol, number })
                })
            }
            (None, Some(editor)) => editor.pin_at(at, reach),
            _ => None,
        };
    }

    /// Takes what was picked since the last time over to the other window, and
    /// goes there on it.
    pub(crate) fn link_sides(&mut self) {
        let picked = self.picked();
        if picked == self.linked {
            return;
        }
        let (is_other, is_other_net) = (
            picked.symbols != self.linked.symbols,
            picked.net != self.linked.net,
        );
        if (self.picked_pin.as_ref()).is_some_and(|pin| !picked.symbols.contains(&pin.symbol)) {
            self.picked_pin = None;
        }
        let pin = self.picked_pin.clone();
        let is_on_board = self.worked_on == Window::Board;
        if !self.is_open(self.worked_on.other()) {
            // It is taken over once the other is opened.
            return;
        }
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return;
        };
        self.linked = picked.clone();
        let editor = &mut document.editor;
        page.follow(editor);
        if is_on_board {
            if is_other_net {
                match &picked.net {
                    Some(net) => _ = editor.show_net(net),
                    None => editor.clear_highlight(),
                }
            }
            if is_other {
                editor.show_parts(&picked.symbols);
                if let Some(pin) = pin.as_ref().filter(|pin| editor.pin_end(pin).is_none()) {
                    editor.show_pin(pin);
                }
                let areas = editor.selection().iter();
                let areas = areas.filter_map(|id| editor.drawing().bounds_of(*id));
                let end = pin.and_then(|pin| editor.pin_end(&pin));
                let area = match end {
                    Some(end) => Some(Area { from: end, to: end }),
                    None => Area::around(areas.flat_map(|(low, high)| [low, high])),
                };
                self.follow_sheet();
                self.view.bring(area);
            }
            self.follow_sheet();
            return;
        }
        if is_other_net {
            page.editor_mut().set_highlight(picked.net);
        }
        if is_other {
            let project = editor.project();
            let parts = parts_of(project, &picked.symbols);
            let items: Vec<BoardItem> = parts.into_iter().map(BoardItem::Object).collect();
            let scene = page.editor().scene();
            let areas = items.iter().filter_map(|item| scene.area_of(*item));
            let around = Area::around(areas.flat_map(|area| [area.from, area.to]));
            page.editor_mut().select(items);
            page.view.bring(around);
        }
    }

    /// Takes what is picked in the window that is worked in as known, so that
    /// only what is picked from now on is taken over.
    pub(crate) fn know_picked(&mut self) {
        self.linked = self.picked();
    }

    fn picked(&self) -> Picked {
        let Some(editor) = self.editor() else {
            return Picked::default();
        };
        let project = editor.project();
        let board = self.board.as_ref();
        match board.filter(|_| self.worked_on == Window::Board) {
            Some(page) => Picked {
                symbols: (page.editor().selection().iter())
                    .filter_map(|item| match item {
                        BoardItem::Object(id) => symbol_of(project, *id),
                        _ => None,
                    })
                    .collect(),
                net: page.editor().highlight().map(str::to_string),
            },
            None => Picked {
                symbols: (editor.selection().iter())
                    .filter(|id| editor.part(**id).is_some())
                    .map(|id| editor.whole_symbol(*id))
                    .collect(),
                net: editor.highlight().map(|shown| shown.net().name.clone()),
            },
        }
    }
}

/// The symbol of the whole design that a part of the board is of.
fn symbol_of(project: &Project, part: Id) -> Option<Id> {
    let part = project.board.parts.get(&part)?;
    if part.symbol.is_some() {
        return part.symbol;
    }
    // One that was put on the board without a schematic has only its name.
    let whole = whole(&project.schematic);
    let mut symbols = whole.schematic.symbols.iter();
    let same = symbols.find(|(_, symbol)| symbol.reference == part.reference)?;
    Some(*same.0)
}

/// The parts of the board that are of some symbols of the whole design.
pub(crate) fn parts_of(project: &Project, symbols: &BTreeSet<Id>) -> Vec<Id> {
    let parts = &project.board.parts;
    // Only a part without a symbol is found by its name.
    let is_linked = parts.values().all(|part| part.symbol.is_some());
    let whole = (!is_linked).then(|| whole(&project.schematic));
    let known = whole.as_ref().map(|whole| &whole.schematic.symbols);
    let references: BTreeSet<&str> = (symbols.iter())
        .filter_map(|id| known?.get(id))
        .map(|symbol| symbol.reference.as_str())
        .collect();
    let same = parts.iter().filter(|(_, part)| match &part.symbol {
        Some(symbol) => symbols.contains(symbol),
        None => references.contains(part.reference.as_str()),
    });
    same.map(|(id, _)| *id).collect()
}
