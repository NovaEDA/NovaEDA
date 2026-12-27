//! What parts on the board are called, which goes back to the schematic.

use std::collections::BTreeSet;

use nova_core::{Id, Part, Project, Renumbering, change_part, rename_parts, renumber};

use super::{BoardEditor, Step};

impl BoardEditor {
    /// The references that the parts get if they are numbered by where they
    /// are, all of them or those that are selected. See [`renumber`].
    pub fn renumbered(
        &self,
        project: &Project,
        how: &Renumbering,
        is_selected_only: bool,
    ) -> Vec<(Id, String)> {
        let selected: BTreeSet<Id> = self.selection.iter().filter_map(|item| item.id()).collect();
        renumber(project, how, is_selected_only.then_some(&selected))
    }

    /// Gives parts other references, and their symbols the same.
    pub fn rename_parts(&self, project: &Project, names: &[(Id, String)]) -> Option<Step> {
        (!names.is_empty()).then(|| Step {
            name: format!("Number {} parts by place", names.len()),
            commands: rename_parts(project, names),
        })
    }

    /// Changes a part, and writes its reference on its symbol if that is
    /// another one. With a `value` the symbol gets that too, in the variant that
    /// comes with it or else in the design itself.
    pub fn set_part(
        &self,
        project: &Project,
        id: Id,
        part: Part,
        value: Option<(&str, Option<&str>)>,
    ) -> Option<Step> {
        let old = project.board.parts.get(&id)?;
        let name = match (part.reference != old.reference, value) {
            (true, _) => format!("Rename {} to {}", old.reference, part.reference),
            (false, Some((_, Some(variant)))) => {
                format!("Change value of {} in {variant}", old.reference)
            }
            (false, Some(_)) => format!("Change value of {}", old.reference),
            (false, None) => format!("Change {}", old.reference),
        };
        Some(Step {
            name,
            commands: change_part(project, id, part, value),
        })
    }
}
