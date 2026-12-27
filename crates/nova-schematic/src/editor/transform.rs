//! Moving, turning and flipping what is selected.

use std::collections::{BTreeMap, HashMap};

use nova_core::{
    Area, Arrangement, Command, Id, InkShape, Object, Point, Text, Wire, arrange, snap,
};

use super::{EditError, Editor, FULL_TURN, GRID, map_points, points_of};
use crate::Layer;

impl Editor {
    /// Moves what is selected. Wires on the pins of moved symbols and on the
    /// ends of moved wires go along, keeping level and upright, and so do
    /// labels and marks on moved pins.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn move_selection(&mut self, by: Point) -> Result<(), EditError> {
        if by == Point::default() {
            return Ok(());
        }
        let moves = self.selection.iter().map(|id| (*id, by)).collect();
        let name = self.step_name("Move");
        self.move_each(name, &moves)
    }

    /// Lines up the selected symbols, labels, marks and drawings, or spreads them
    /// evenly. They stay on the grid, and what is on their pins goes along.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn arrange_selection(&mut self, how: Arrangement) -> Result<(), EditError> {
        let framed = self.selection.iter();
        let framed = framed.filter_map(|id| Some((*id, self.frame_of(*id)?)));
        let (ids, areas): (Vec<Id>, Vec<Area>) = framed.unzip();
        let moves = arrange(&areas, how).into_iter().map(|by| snap(by, GRID));
        let moves: BTreeMap<Id, Point> = (ids.into_iter().zip(moves))
            .filter(|(_, by)| *by != Point::default())
            .collect();
        if moves.is_empty() {
            return Ok(());
        }
        let name = self.step_name(how.verb());
        self.move_each(name, &moves)
    }

    /// What of an object is lined up with others: a symbol or a block without
    /// its texts, all of a drawing, and of a label or a mark where it is.
    fn frame_of(&self, id: Id) -> Option<Area> {
        let at = match self.object(id)? {
            Object::Symbol(_) | Object::Unit(_) => {
                let items = self.drawing.items.iter();
                let body = items.filter(|item| {
                    item.id == Some(id) && matches!(item.layer, Layer::Symbol | Layer::Pin)
                });
                let ends = body.map(|item| item.figure.bounds());
                let area = Area::around(ends.flat_map(|(low, high)| [low, high]));
                return area.or(Area::around([self.part(id)?.at]));
            }
            Object::Block(block) => return Area::around([block.at, block.end()]),
            Object::Label(label) => label.at,
            Object::NoConnect(mark) => mark.at,
            Object::Sketch(_) => {
                let bounds = self.drawing.bounds_of(id);
                return bounds.map(|(from, to)| Area { from, to });
            }
            _ => return None,
        };
        Area::around([at])
    }

    /// Moves objects, each by its own way, together with what is on them.
    fn move_each(&mut self, name: String, moves: &BTreeMap<Id, Point>) -> Result<(), EditError> {
        let moved = |point: Point, by: Point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        };
        // How far the pins and the ends of wires go that are at a place.
        let mut pins = HashMap::new();
        let mut ends = HashMap::new();
        let mut commands = Vec::new();
        for (id, by) in moves {
            let Some(object) = self.object(*id) else {
                continue;
            };
            match &object {
                Object::Symbol(_) | Object::Unit(_) | Object::Block(_) => {
                    let ends = self.index.pins.get(id).into_iter().flatten();
                    pins.extend(ends.map(|point| ((point.x, point.y), *by)));
                }
                Object::Wire(wire) | Object::Bus(wire) => {
                    ends.extend([wire.from, wire.to].map(|point| ((point.x, point.y), *by)));
                }
                _ => {}
            }
            let object = map_points(object, &|point| moved(point, *by));
            commands.push(Command::Replace(*id, object));
        }
        ends.extend(pins.iter().map(|(place, by)| (*place, *by)));

        let schematic = &self.page;
        let stays = |id: &&Id| !moves.contains_key(id);
        let wires = schematic.wires.iter();
        let wires = wires.map(|(id, wire)| (id, *wire, Object::Wire as fn(Wire) -> Object));
        let buses = schematic.buses.iter();
        let buses = buses.map(|(id, bus)| (id, *bus, Object::Bus as fn(Wire) -> Object));
        for (id, wire, object) in wires.chain(buses).filter(|(id, ..)| stays(id)) {
            let way = |point: Point| ends.get(&(point.x, point.y)).copied();
            let (from, to) = (way(wire.from), way(wire.to));
            if from.is_none() && to.is_none() {
                continue;
            }
            let new = Wire {
                sheet: wire.sheet,
                from: moved(wire.from, from.unwrap_or_default()),
                to: moved(wire.to, to.unwrap_or_default()),
            };
            let bent = new.from.x != new.to.x && new.from.y != new.to.y;
            let level = wire.from.y == wire.to.y;
            let upright = wire.from.x == wire.to.x;
            if new.from == new.to {
                commands.push(Command::Remove(*id));
            } else if bent && (level || upright) && from != to {
                // Go on from the end that stays as before, then turn.
                let (fixed, end) = match from {
                    Some(_) => (new.to, new.from),
                    None => (new.from, new.to),
                };
                let corner = if level {
                    Point {
                        x: end.x,
                        y: fixed.y,
                    }
                } else {
                    Point {
                        x: fixed.x,
                        y: end.y,
                    }
                };
                let first = Wire {
                    sheet: wire.sheet,
                    from: fixed,
                    to: corner,
                };
                let second = Wire {
                    sheet: wire.sheet,
                    from: corner,
                    to: end,
                };
                commands.push(Command::Replace(*id, object(first)));
                commands.push(Command::Add(Id::new_v4(), object(second)));
            } else {
                commands.push(Command::Replace(*id, object(new)));
            }
        }
        let pin_at = |point: Point| pins.get(&(point.x, point.y)).copied();
        for id in schematic.labels.keys().filter(stays) {
            let label = &schematic.labels[id];
            if let Some(by) = pin_at(label.at) {
                let label = map_points(Object::Label(label.clone()), &|at| moved(at, by));
                commands.push(Command::Replace(*id, label));
            }
        }
        for id in schematic.no_connects.keys().filter(stays) {
            let mark = schematic.no_connects[id];
            if let Some(by) = pin_at(mark.at) {
                let mark = map_points(Object::NoConnect(mark), &|at| moved(at, by));
                commands.push(Command::Replace(*id, mark));
            }
        }
        self.execute(name, commands)
    }

    /// The point the selection turns about: the origin of a lone symbol, or
    /// else the grid point nearest the middle of it all.
    fn selection_pivot(&self) -> Point {
        let selected = self.selected();
        if let [(_, object @ (Object::Symbol(_) | Object::Unit(_)))] = selected.as_slice() {
            return points_of(object)[0];
        }
        let points = selected.iter().flat_map(|(_, object)| points_of(object));
        let bounds = points.fold(None, |bounds, point: Point| {
            let (low, high) = bounds.unwrap_or((point, point));
            let low = Point {
                x: low.x.min(point.x),
                y: low.y.min(point.y),
            };
            let high = Point {
                x: high.x.max(point.x),
                y: high.y.max(point.y),
            };
            Some((low, high))
        });
        let (low, high) = bounds.unwrap_or_default();
        let middle = Point {
            x: low.x / 2 + high.x / 2,
            y: low.y / 2 + high.y / 2,
        };
        snap(middle, GRID)
    }

    fn transform(
        &mut self,
        verb: &str,
        point: impl Fn(Point, Point) -> Point,
        part: impl Fn(&mut u32, &mut bool),
        text: impl Fn(&Text) -> Text,
    ) -> Result<(), EditError> {
        let pivot = self.pivot.unwrap_or_else(|| self.selection_pivot());
        let commands = (self.selected().into_iter())
            .map(|(id, object)| {
                let mut object = map_points(object, &|at| point(at, pivot));
                match &mut object {
                    Object::Symbol(symbol) => part(&mut symbol.turn, &mut symbol.flip),
                    Object::Unit(unit) => part(&mut unit.turn, &mut unit.flip),
                    Object::Sketch(sketch) => {
                        if let InkShape::Text(says) = &mut sketch.ink.shape {
                            *says = text(says);
                        }
                    }
                    _ => {}
                }
                Command::Replace(id, object)
            })
            .collect();
        let name = self.step_name(verb);
        self.execute(name, commands)?;
        self.pivot = Some(pivot);
        Ok(())
    }

    /// Turns what is selected a quarter counter-clockwise.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn rotate_selection(&mut self) -> Result<(), EditError> {
        self.transform(
            "Rotate",
            |at, pivot| Point {
                x: pivot.x.saturating_add(at.y.saturating_sub(pivot.y)),
                y: pivot.y.saturating_sub(at.x.saturating_sub(pivot.x)),
            },
            |turn, _| *turn = (*turn + 90_000) % FULL_TURN,
            |text| text.turned(90_000, false),
        )
    }

    /// Mirrors what is selected left to right.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn flip_selection(&mut self) -> Result<(), EditError> {
        self.transform(
            "Flip",
            |at, pivot| Point {
                x: pivot.x.saturating_sub(at.x.saturating_sub(pivot.x)),
                y: at.y,
            },
            // Mirroring a turned drawing is turning the mirrored one back.
            |turn, flip| {
                *turn = (FULL_TURN - *turn % FULL_TURN) % FULL_TURN;
                *flip = !*flip;
            },
            |text| text.turned(0, true),
        )
    }
}
