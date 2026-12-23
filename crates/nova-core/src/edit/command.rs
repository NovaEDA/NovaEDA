//! One change to a design, and the short name it is listed under.

use std::mem;

use crate::{Area, Id, Label, NoConnect, Part, PlacedSymbol, Project, Track, Wire};

/// Something on the schematic or the board that has an [`Id`].
#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    /// A symbol on the schematic.
    Symbol(PlacedSymbol),
    /// A wire on the schematic.
    Wire(Wire),
    /// A label on the schematic.
    Label(Label),
    /// A no-connect mark on the schematic.
    NoConnect(NoConnect),
    /// A part on the board.
    Part(Part),
    /// A track on the board.
    Track(Track),
}

/// One change to a design.
///
/// Editors do not change a [`Project`] directly. They give commands to a
/// [`History`](crate::History), so that every change can be taken back.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Puts a new object into the design.
    Add(Id, Object),
    /// Takes an object out.
    Remove(Id),
    /// Puts another state of an object in place of the current one, to move,
    /// turn or edit it.
    Replace(Id, Object),
    /// Sets or removes the outline of the board.
    SetOutline(Option<Area>),
}

/// Why a command cannot be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// An object is added with an id that another object has.
    #[error("the id {0} is already in use")]
    DuplicateId(Id),
    /// The object to remove or replace does not exist.
    #[error("there is no object with the id {0}")]
    NotFound(Id),
    /// An object is replaced by one of another kind.
    #[error("the object with the id {0} is of another kind")]
    KindMismatch(Id),
}

impl Command {
    /// Applies the command and returns the command that takes it back.
    ///
    /// Editors use [`History::execute`](crate::History::execute), which keeps
    /// that command.
    ///
    /// # Errors
    ///
    /// Returns a [`CommandError`], and changes nothing, if the ids or kinds do
    /// not fit the design.
    pub fn apply(&self, project: &mut Project) -> Result<Command, CommandError> {
        match self {
            Command::Add(id, object) => {
                if find(project, *id).is_some() {
                    return Err(CommandError::DuplicateId(*id));
                }
                insert(project, *id, object.clone());
                Ok(Command::Remove(*id))
            }
            Command::Remove(id) => {
                let object = take(project, *id).ok_or(CommandError::NotFound(*id))?;
                Ok(Command::Add(*id, object))
            }
            Command::Replace(id, object) => match exchange(project, *id, object) {
                Some(old) => Ok(Command::Replace(*id, old)),
                None if find(project, *id).is_some() => Err(CommandError::KindMismatch(*id)),
                None => Err(CommandError::NotFound(*id)),
            },
            Command::SetOutline(outline) => {
                let old = mem::replace(&mut project.board.outline, *outline);
                Ok(Command::SetOutline(old))
            }
        }
    }

    /// Whether applying the command would leave the design different. One that
    /// cannot be applied counts, so that its error is not lost.
    pub(crate) fn changes(&self, project: &Project) -> bool {
        match self {
            Command::Replace(id, object) => !holds(project, *id, object),
            Command::SetOutline(outline) => project.board.outline != *outline,
            Command::Add(..) | Command::Remove(_) => true,
        }
    }

    /// A short name for a list of steps, such as `Move symbol R1`.
    ///
    /// `project` is the design before the command is applied, which tells what
    /// the command changes.
    pub fn name(&self, project: &Project) -> String {
        match self {
            Command::Add(_, object) => format!("Add {}", label(object)),
            Command::Remove(id) => match find(project, *id) {
                Some(object) => format!("Delete {}", label(&object)),
                None => "Delete".into(),
            },
            Command::Replace(id, new) => match find(project, *id) {
                Some(old) => change_name(&old, new),
                None => format!("Edit {}", label(new)),
            },
            Command::SetOutline(new) => match (project.board.outline, new) {
                (None, _) => "Add outline".into(),
                (Some(_), None) => "Delete outline".into(),
                (Some(_), Some(_)) => "Change outline".into(),
            },
        }
    }
}

/// The object with `id`, copied.
fn find(project: &Project, id: Id) -> Option<Object> {
    let (schematic, board) = (&project.schematic, &project.board);
    (schematic.symbols.get(&id).cloned().map(Object::Symbol))
        .or_else(|| schematic.wires.get(&id).copied().map(Object::Wire))
        .or_else(|| schematic.labels.get(&id).cloned().map(Object::Label))
        .or_else(|| {
            schematic
                .no_connects
                .get(&id)
                .copied()
                .map(Object::NoConnect)
        })
        .or_else(|| board.parts.get(&id).cloned().map(Object::Part))
        .or_else(|| board.tracks.get(&id).copied().map(Object::Track))
}

/// Whether the design has exactly `object` under `id`.
fn holds(project: &Project, id: Id, object: &Object) -> bool {
    let (schematic, board) = (&project.schematic, &project.board);
    match object {
        Object::Symbol(symbol) => schematic.symbols.get(&id) == Some(symbol),
        Object::Wire(wire) => schematic.wires.get(&id) == Some(wire),
        Object::Label(label) => schematic.labels.get(&id) == Some(label),
        Object::NoConnect(mark) => schematic.no_connects.get(&id) == Some(mark),
        Object::Part(part) => board.parts.get(&id) == Some(part),
        Object::Track(track) => board.tracks.get(&id) == Some(track),
    }
}

/// Puts `object` in place of the one with `id` and returns that one. Returns
/// `None`, and changes nothing, if there is no object of the same kind.
fn exchange(project: &mut Project, id: Id, object: &Object) -> Option<Object> {
    let (schematic, board) = (&mut project.schematic, &mut project.board);
    Some(match object {
        Object::Symbol(new) => {
            let old = schematic.symbols.get_mut(&id)?;
            Object::Symbol(mem::replace(old, new.clone()))
        }
        Object::Wire(new) => Object::Wire(mem::replace(schematic.wires.get_mut(&id)?, *new)),
        Object::Label(new) => {
            let old = schematic.labels.get_mut(&id)?;
            Object::Label(mem::replace(old, new.clone()))
        }
        Object::NoConnect(new) => {
            let old = schematic.no_connects.get_mut(&id)?;
            Object::NoConnect(mem::replace(old, *new))
        }
        Object::Part(new) => {
            let old = board.parts.get_mut(&id)?;
            Object::Part(mem::replace(old, new.clone()))
        }
        Object::Track(new) => Object::Track(mem::replace(board.tracks.get_mut(&id)?, *new)),
    })
}

/// Removes the object with `id` and returns it.
fn take(project: &mut Project, id: Id) -> Option<Object> {
    let (schematic, board) = (&mut project.schematic, &mut project.board);
    (schematic.symbols.remove(&id).map(Object::Symbol))
        .or_else(|| schematic.wires.remove(&id).map(Object::Wire))
        .or_else(|| schematic.labels.remove(&id).map(Object::Label))
        .or_else(|| schematic.no_connects.remove(&id).map(Object::NoConnect))
        .or_else(|| board.parts.remove(&id).map(Object::Part))
        .or_else(|| board.tracks.remove(&id).map(Object::Track))
}

/// Stores `object` under `id`, in place of an object of the same kind.
fn insert(project: &mut Project, id: Id, object: Object) {
    match object {
        Object::Symbol(symbol) => {
            project.schematic.symbols.insert(id, symbol);
        }
        Object::Wire(wire) => {
            project.schematic.wires.insert(id, wire);
        }
        Object::Label(label) => {
            project.schematic.labels.insert(id, label);
        }
        Object::NoConnect(mark) => {
            project.schematic.no_connects.insert(id, mark);
        }
        Object::Part(part) => {
            project.board.parts.insert(id, part);
        }
        Object::Track(track) => {
            project.board.tracks.insert(id, track);
        }
    }
}

/// What an object is called in a name: its kind, and its reference if it has
/// one.
fn label(object: &Object) -> String {
    let (kind, reference) = match object {
        Object::Symbol(symbol) => ("symbol", symbol.reference.as_str()),
        Object::Wire(_) => ("wire", ""),
        Object::Label(label) => ("label", label.name.as_str()),
        Object::NoConnect(_) => ("no-connect mark", ""),
        Object::Part(part) => ("part", part.reference.as_str()),
        Object::Track(_) => ("track", ""),
    };
    match reference {
        "" => kind.to_string(),
        _ => format!("{kind} {reference}"),
    }
}

/// The name of a change from `old` to `new`. It says what differs, if that is
/// one thing: `new` is then equal to `old` with that one thing taken over.
fn change_name(old: &Object, new: &Object) -> String {
    let edit = || format!("Edit {}", label(old));
    match (old, new) {
        (Object::Symbol(a), Object::Symbol(b)) => {
            let reference = || match a.reference.as_str() {
                "" => "symbol",
                reference => reference,
            };
            if (PlacedSymbol {
                at: b.at,
                ..a.clone()
            }) == *b
            {
                format!("Move {}", label(old))
            } else if (PlacedSymbol {
                at: b.at,
                turn: b.turn,
                ..a.clone()
            }) == *b
            {
                format!("Rotate {}", label(old))
            } else if (PlacedSymbol {
                at: b.at,
                turn: b.turn,
                flip: b.flip,
                ..a.clone()
            }) == *b
            {
                format!("Flip {}", label(old))
            } else if (PlacedSymbol {
                footprint: b.footprint.clone(),
                ..a.clone()
            }) == *b
            {
                format!("Change footprint of {}", reference())
            } else if (PlacedSymbol {
                value: b.value.clone(),
                ..a.clone()
            }) == *b
            {
                format!("Change value of {}", reference())
            } else if (PlacedSymbol {
                reference: b.reference.clone(),
                ..a.clone()
            }) == *b
            {
                format!("Rename {} to {}", reference(), b.reference)
            } else {
                edit()
            }
        }
        (Object::Part(a), Object::Part(b)) => {
            let reference = || match a.reference.as_str() {
                "" => "part",
                reference => reference,
            };
            let (at, turn, side) = (b.at, b.turn, b.side);
            if (Part { at, ..a.clone() }) == *b {
                format!("Move {}", label(old))
            } else if (Part {
                at,
                turn,
                ..a.clone()
            }) == *b
            {
                format!("Rotate {}", label(old))
            } else if (Part {
                at,
                turn,
                side,
                ..a.clone()
            }) == *b
            {
                format!("Flip {}", label(old))
            } else if (Part {
                footprint: b.footprint.clone(),
                ..a.clone()
            }) == *b
            {
                format!("Change footprint of {}", reference())
            } else if (Part {
                reference: b.reference.clone(),
                ..a.clone()
            }) == *b
            {
                format!("Rename {} to {}", reference(), b.reference)
            } else {
                edit()
            }
        }
        (Object::Wire(_), Object::Wire(_)) => "Move wire".into(),
        (Object::Label(a), Object::Label(b)) => {
            if a.name == b.name && a.kind == b.kind {
                format!("Move {}", label(old))
            } else if a.at == b.at && a.name != b.name {
                format!("Rename label {} to {}", a.name, b.name)
            } else {
                edit()
            }
        }
        (Object::NoConnect(_), Object::NoConnect(_)) => "Move no-connect mark".into(),
        (Object::Track(a), Object::Track(b)) => {
            if (Track {
                width: b.width,
                ..*a
            }) == *b
            {
                "Change track width".into()
            } else if (Track {
                from: b.from,
                to: b.to,
                ..*a
            }) == *b
            {
                "Move track".into()
            } else {
                edit()
            }
        }
        _ => edit(),
    }
}
