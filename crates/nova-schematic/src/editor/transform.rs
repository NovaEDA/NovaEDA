//! Moving, turning and flipping what is selected.

use std::collections::HashSet;

use nova_core::{Command, Id, Object, PlacedSymbol, Point, Wire, snap};

use super::{EditError, Editor, FULL_TURN, GRID, map_points};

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
        let moved = |point: Point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        };
        let selected = self.selected();
        let mut pins = HashSet::new();
        let mut ends = HashSet::new();
        for (id, object) in &selected {
            match object {
                Object::Symbol(_) => {
                    let ends = self.index.pins.get(id).into_iter().flatten();
                    pins.extend(ends.map(|point| (point.x, point.y)));
                }
                Object::Wire(wire) => {
                    ends.extend([wire.from, wire.to].map(|point| (point.x, point.y)));
                }
                _ => {}
            }
        }
        ends.extend(pins.iter().copied());

        let mut commands: Vec<Command> = (selected.into_iter())
            .map(|(id, object)| Command::Replace(id, map_points(object, &moved)))
            .collect();

        let schematic = &self.project.schematic;
        let unselected = |id: &&Id| !self.selection.contains(id);
        for id in schematic.wires.keys().filter(unselected) {
            let wire = schematic.wires[id];
            let goes = |point: Point| ends.contains(&(point.x, point.y));
            let (from, to) = (goes(wire.from), goes(wire.to));
            if !from && !to {
                continue;
            }
            let new = Wire {
                from: if from { moved(wire.from) } else { wire.from },
                to: if to { moved(wire.to) } else { wire.to },
            };
            let bent = new.from.x != new.to.x && new.from.y != new.to.y;
            let level = wire.from.y == wire.to.y;
            let upright = wire.from.x == wire.to.x;
            if new.from == new.to {
                commands.push(Command::Remove(*id));
            } else if bent && (level || upright) && from != to {
                // Go on from the end that stays as before, then turn.
                let (fixed, end) = if from {
                    (new.to, new.from)
                } else {
                    (new.from, new.to)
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
                    from: fixed,
                    to: corner,
                };
                let second = Wire {
                    from: corner,
                    to: end,
                };
                commands.push(Command::Replace(*id, Object::Wire(first)));
                commands.push(Command::Add(Id::new_v4(), Object::Wire(second)));
            } else {
                commands.push(Command::Replace(*id, Object::Wire(new)));
            }
        }
        let on_pin = |point: Point| pins.contains(&(point.x, point.y));
        for id in schematic.labels.keys().filter(unselected) {
            let label = &schematic.labels[id];
            if on_pin(label.at) {
                let label = map_points(Object::Label(label.clone()), &moved);
                commands.push(Command::Replace(*id, label));
            }
        }
        for id in schematic.no_connects.keys().filter(unselected) {
            let mark = schematic.no_connects[id];
            if on_pin(mark.at) {
                let mark = map_points(Object::NoConnect(mark), &moved);
                commands.push(Command::Replace(*id, mark));
            }
        }

        let name = self.step_name("Move");
        self.execute(name, commands)
    }

    /// The point the selection turns about: the middle of a lone symbol, or
    /// else the grid point nearest the middle of it all.
    fn selection_pivot(&self) -> Point {
        let selected = self.selected();
        if let [(_, Object::Symbol(symbol))] = selected.as_slice() {
            return symbol.at;
        }
        let points = selected.iter().flat_map(|(_, object)| match object {
            Object::Wire(wire) => vec![wire.from, wire.to],
            Object::Symbol(symbol) => vec![symbol.at],
            Object::Label(label) => vec![label.at],
            Object::NoConnect(mark) => vec![mark.at],
            _ => Vec::new(),
        });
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
        symbol: impl Fn(&mut PlacedSymbol),
    ) -> Result<(), EditError> {
        let pivot = self.pivot.unwrap_or_else(|| self.selection_pivot());
        let commands = (self.selected().into_iter())
            .map(|(id, object)| {
                let mut object = map_points(object, &|at| point(at, pivot));
                if let Object::Symbol(placed) = &mut object {
                    symbol(placed);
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
            |symbol| symbol.turn = (symbol.turn + 90_000) % FULL_TURN,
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
            |symbol| {
                symbol.turn = (FULL_TURN - symbol.turn % FULL_TURN) % FULL_TURN;
                symbol.flip = !symbol.flip;
            },
        )
    }
}
