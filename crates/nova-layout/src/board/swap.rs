//! Letting pads change places, where the schematic allows it.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{Command, Id, Object, Point, Project, swap_pins};

use super::net::lands;
use super::{BoardEditor, Preview, Step};
use crate::draw::THIN;
use crate::{Copper, Figure, Film, Mark, Owner};

/// A pad, by its part and its number.
pub type PadId = (Id, String);

impl BoardEditor {
    /// The step that lets two pads change their nets with each other, and that
    /// changes the schematic so that it says the same. If the pads are of gates
    /// that are alike, all pads of the gates do.
    ///
    /// Tracks, vias and drawings that lead to nothing but such pads go on to
    /// the new net.
    ///
    /// # Errors
    ///
    /// Says why they cannot. See [`swap_pins`].
    pub fn swap_pads(&self, project: &Project, one: &PadId, other: &PadId) -> Result<Step, String> {
        let swap = swap_pins(project, (one.0, &one.1), (other.0, &other.1));
        let swap = swap.map_err(|error| error.to_string())?;
        let mut commands = swap.commands;
        commands.extend(self.following(project, &swap.lands));
        Ok(Step {
            name: swap.name,
            commands,
        })
    }

    /// The commands that take copper along that is connected to these lands
    /// only, each pair of which changes its nets.
    fn following(&self, project: &Project, pairs: &[[PadId; 2]]) -> Vec<Command> {
        let (metal, links) = (&self.scene.metal, &self.scene.links);
        // The new net of each land that has one.
        let mut new_nets: BTreeMap<(Id, &str), Option<&str>> = BTreeMap::new();
        for [one, other] in pairs {
            for ((part, number), (from, land)) in [(one, other), (other, one)] {
                let from = project.board.parts.get(from);
                let net = from.and_then(|part| part.nets.get(land));
                new_nets.insert((*part, number), net.map(String::as_str));
            }
        }
        let mut groups: BTreeMap<u32, BTreeSet<Option<&str>>> = BTreeMap::new();
        let mut fixed: BTreeSet<u32> = BTreeSet::new();
        for (at, copper) in metal.copper.iter().enumerate() {
            let Owner::Land(part, land) = copper.owner else {
                continue;
            };
            let number = lands(project, part).and_then(|(_, lands)| lands.get(land));
            let net = number.and_then(|land| new_nets.get(&(part, land.number.as_str())));
            match net {
                Some(net) => {
                    groups.entry(links.group(at)).or_default().insert(*net);
                }
                None => {
                    fixed.insert(links.group(at));
                }
            }
        }
        for (number, fill) in self.scene.fills.iter().enumerate() {
            let islands = 0..fill.islands.len();
            fixed.extend(islands.map(|island| links.island_group(number, island)));
        }
        let mut changed: BTreeMap<Id, Object> = BTreeMap::new();
        for (at, copper) in metal.copper.iter().enumerate() {
            let group = links.group(at);
            let net = groups.get(&group).filter(|_| !fixed.contains(&group));
            // Pads that were connected may come to different nets.
            let Some(net) = net.filter(|nets| nets.len() == 1).and_then(BTreeSet::first) else {
                continue;
            };
            if copper.net.map(|own| &*metal.nets[own as usize]) == *net {
                continue;
            }
            let id = copper.owner.id();
            let net = net.map(str::to_string);
            let board = &project.board;
            let object = match copper.owner {
                Owner::Track(_) => board.tracks.get(&id).cloned().map(|mut track| {
                    track.net = net;
                    Object::Track(track)
                }),
                Owner::Via(_) => board.vias.get(&id).cloned().map(|mut via| {
                    via.net = net;
                    Object::Via(via)
                }),
                Owner::Drawing(_) => board.drawings.get(&id).cloned().map(|mut drawing| {
                    drawing.net = net;
                    Object::Drawing(drawing)
                }),
                _ => None,
            };
            changed.extend(object.map(|object| (id, object)));
        }
        let changed = changed.into_iter();
        changed
            .map(|(id, object)| Command::Replace(id, object))
            .collect()
    }

    /// What a click would do that lets the pad under the cursor change places
    /// with one that was clicked before.
    pub(super) fn swap_preview(
        &self,
        project: &Project,
        first: Option<&PadId>,
        cursor: Point,
        reach: i64,
    ) -> Preview {
        let here = self.pad_at(project, cursor, reach);
        let shown = first.into_iter().chain(&here);
        let pads = shown.flat_map(|pad| self.copper_of(project, pad));
        let mut marks: Vec<Mark> = pads
            .map(|copper| Mark {
                film: Film::Thru,
                figure: Figure::Blob(copper.blob.clone()),
            })
            .collect();
        let mut preview = Preview::default();
        if let Some(first) = first {
            let middle = |pad: &PadId| {
                let mut copper = self.copper_of(project, pad);
                copper.next().map(|copper| copper.blob.middle())
            };
            let other = here.as_ref().filter(|here| *here != first);
            let to = other.and_then(middle).unwrap_or(cursor);
            marks.extend(middle(first).map(|from| Mark {
                film: Film::Air,
                figure: Figure::Path {
                    points: vec![from, to],
                    closed: false,
                    filled: false,
                    width: THIN,
                },
            }));
            match other.map(|other| self.swap_pads(project, first, other)) {
                Some(Ok(step)) => preview.note = Some(step.name),
                Some(Err(clash)) => preview.clash = Some(clash),
                None => {}
            }
        }
        Preview { marks, ..preview }
    }

    /// The copper of a pad.
    fn copper_of<'a>(
        &'a self,
        project: &'a Project,
        (part, number): &'a PadId,
    ) -> impl Iterator<Item = &'a Copper> {
        let lands = lands(project, *part).map_or(&[][..], |(_, lands)| lands);
        self.scene.metal.copper.iter().filter(move |copper| {
            let Owner::Land(own, land) = copper.owner else {
                return false;
            };
            own == *part && lands.get(land).is_some_and(|land| land.number == *number)
        })
    }
}
