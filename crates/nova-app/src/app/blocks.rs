//! Going into blocks and out of them, and changing them and buses.

use nova_core::{Id, Sheet};

use super::{Action, Dialog, NovaApp};
use crate::panels::NewBlock;

impl NovaApp {
    /// Does what is about blocks or buses. Returns whether it was that.
    pub(super) fn perform_on_blocks(&mut self, action: &Action) -> bool {
        match action {
            Action::NewBlock => {
                self.commit_fields();
                let sheets = self.sheets_for_blocks();
                self.here.dialog = Some(Dialog::Block(NewBlock::new(sheets)));
            }
            Action::GoIn => self.go_in(),
            Action::GoOut => {
                self.commit_fields();
                if self.editor_mut().is_some_and(|editor| editor.leave()) {
                    self.follow_sheet();
                    self.bring_selected();
                }
            }
            Action::UpdatePins => {
                self.commit_fields();
                for id in self.selected_blocks() {
                    self.edit(|editor| editor.update_pins(id));
                }
            }
            Action::MovePin(block, pin, step) => {
                self.commit_fields();
                self.edit(|editor| editor.move_pin(*block, *pin, *step));
            }
            Action::TakeOut(bus, name) => self.edit(|editor| editor.take_out(*bus, name)),
            _ => return false,
        }
        true
    }

    fn selected_blocks(&self) -> Vec<Id> {
        self.editor().map_or(Vec::new(), |editor| {
            let blocks = &editor.page().blocks;
            let selected = editor.selection().iter().copied();
            selected.filter(|id| blocks.contains_key(id)).collect()
        })
    }

    fn go_in(&mut self) {
        self.commit_fields();
        let [block] = self.selected_blocks()[..] else {
            return;
        };
        match self.editor_mut().is_some_and(|editor| editor.enter(block)) {
            true => self.follow_sheet(),
            false => self.here.message.clone_from(&self.texts.block.no_sheet),
        }
    }

    /// The sheets that a block on the shown one can show.
    fn sheets_for_blocks(&self) -> Vec<Sheet> {
        self.editor().map_or(Vec::new(), |editor| {
            let sheets = editor.project().schematic.sheets.iter();
            // The name is asked for only then.
            let is_possible = |sheet: &&Sheet| editor.block_tool("", (*sheet).clone()).is_ok();
            sheets.filter(is_possible).cloned().collect()
        })
    }

    /// Takes the tool in hand that draws a block as it was asked for.
    pub(crate) fn draw_block(&mut self, asked: &NewBlock) -> Result<(), String> {
        let Some(document) = &mut self.document else {
            return Ok(());
        };
        let (sheet, name) = asked.read(&self.texts);
        let tool = match sheet {
            Some(sheet) => document.editor.block_tool(&name, sheet),
            None => (document.new_sheet(&name))
                .and_then(|sheet| document.editor.block_tool(&name, sheet)),
        };
        document
            .editor
            .set_tool(tool.map_err(|error| error.to_string())?);
        Ok(())
    }
}
