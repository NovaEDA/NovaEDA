//! One change to a design, and the short name it is listed under.

use std::mem;

use crate::{
    Block, BomLayout, Bundle, Contour, Dimension, Drawing, Exception, Heading, Hole, Id, Keepout,
    Label, Levels, NoConnect, Part, PlacedSymbol, PlacedUnit, Project, Rules, Sheet, Simulation,
    Sketch, Track, Variant, Via, Wire, Zone,
};

/// Makes [`Object`] of the kinds of things a design has, and the functions that
/// find them where they are kept.
macro_rules! objects {
    ($($(#[doc = $doc:literal])+ $kind:ident($of:ty) in $($place:ident).+;)+) => {
        /// Something on the schematic or the board that has an [`Id`].
        #[derive(Debug, Clone, PartialEq)]
        pub enum Object {
            $($(#[doc = $doc])+ $kind($of),)+
        }

        /// Whether something in the design has this id.
        fn is_known(project: &Project, id: Id) -> bool {
            $(project.$($place).+.contains_key(&id))||+
        }

        /// The object with `id`, copied.
        fn find(project: &Project, id: Id) -> Option<Object> {
            $(if let Some(object) = project.$($place).+.get(&id) {
                return Some(Object::$kind(object.clone()));
            })+
            None
        }

        /// Whether the design has exactly `object` under `id`.
        fn holds(project: &Project, id: Id, object: &Object) -> bool {
            match object {
                $(Object::$kind(object) => project.$($place).+.get(&id) == Some(object),)+
            }
        }

        /// Puts `object` in place of the one with `id` and returns that one.
        /// Returns `None`, and changes nothing, if there is no object of the
        /// same kind.
        fn exchange(project: &mut Project, id: Id, object: &Object) -> Option<Object> {
            match object {
                $(Object::$kind(new) => {
                    let old = project.$($place).+.get_mut(&id)?;
                    Some(Object::$kind(mem::replace(old, new.clone())))
                })+
            }
        }

        /// Removes the object with `id` and returns it.
        fn take(project: &mut Project, id: Id) -> Option<Object> {
            $(if let Some(object) = project.$($place).+.remove(&id) {
                return Some(Object::$kind(object));
            })+
            None
        }

        /// What makes the objects of `from` those of `to`.
        fn differences(from: &Project, to: &Project) -> Vec<Command> {
            // First those that go, as another kind of object can have the ID.
            let mut commands = Vec::new();
            $(for id in from.$($place).+.keys() {
                if !to.$($place).+.contains_key(id) {
                    commands.push(Command::Remove(*id));
                }
            })+
            $(for (id, object) in &to.$($place).+ {
                let object = || Object::$kind(object.clone());
                match from.$($place).+.get(id) {
                    Some(old) if *old == to.$($place).+[id] => {}
                    Some(_) => commands.push(Command::Replace(*id, object())),
                    None => commands.push(Command::Add(*id, object())),
                }
            })+
            commands
        }

        /// Stores `object` under `id`, in place of an object of the same kind.
        fn insert(project: &mut Project, id: Id, object: Object) {
            match object {
                $(Object::$kind(object) => {
                    project.$($place).+.insert(id, object);
                })+
            }
        }
    };
}

objects! {
    /// A symbol on the schematic.
    Symbol(PlacedSymbol) in schematic.symbols;
    /// A further unit of a symbol.
    Unit(PlacedUnit) in schematic.units;
    /// A wire on the schematic.
    Wire(Wire) in schematic.wires;
    /// A line that stands for several nets.
    Bus(Wire) in schematic.buses;
    /// A label on the schematic.
    Label(Label) in schematic.labels;
    /// A no-connect mark on the schematic.
    NoConnect(NoConnect) in schematic.no_connects;
    /// A sheet that is a part of another one.
    Block(Block) in schematic.blocks;
    /// A text or a figure on the schematic.
    Sketch(Sketch) in schematic.sketches;
    /// A part on the board.
    Part(Part) in board.parts;
    /// A track on the board.
    Track(Track) in board.tracks;
    /// A via on the board.
    Via(Via) in board.vias;
    /// An area of copper on the board.
    Zone(Zone) in board.zones;
    /// An area of the board that something has to stay out of.
    Keepout(Keepout) in board.keepouts;
    /// A hole in the board.
    Hole(Hole) in board.holes;
    /// A line that the board is cut along, besides its outline.
    Cut(Contour) in board.cuts;
    /// Something drawn on the board.
    Drawing(Drawing) in board.drawings;
    /// A size that is written on the board.
    Dimension(Dimension) in board.dimensions;
    /// Things on the schematic that go together.
    Group(Bundle) in schematic.groups;
    /// Things on the board that go together.
    BoardGroup(Bundle) in board.groups;
    /// What is against an electrical rule and fine as it is.
    ErcException(Exception) in schematic.exceptions;
    /// What is against a rule of the board and fine as it is.
    DrcException(Exception) in board.exceptions;
}

impl Object {
    /// The sheet of the schematic it is on. What is on the board has none.
    pub fn sheet(&self) -> Option<Id> {
        match self {
            Object::Symbol(symbol) => Some(symbol.sheet),
            Object::Unit(unit) => Some(unit.sheet),
            Object::Wire(wire) | Object::Bus(wire) => Some(wire.sheet),
            Object::Block(block) => Some(block.sheet),
            Object::Label(label) => Some(label.sheet),
            Object::NoConnect(mark) => Some(mark.sheet),
            Object::Sketch(sketch) => Some(sketch.sheet),
            Object::Group(group) => Some(group.sheet),
            _ => None,
        }
    }

    /// Puts it on another sheet, if it is of the schematic.
    pub fn set_sheet(&mut self, sheet: Id) {
        match self {
            Object::Symbol(symbol) => symbol.sheet = sheet,
            Object::Unit(unit) => unit.sheet = sheet,
            Object::Wire(wire) | Object::Bus(wire) => wire.sheet = sheet,
            Object::Block(block) => block.sheet = sheet,
            Object::Label(label) => label.sheet = sheet,
            Object::NoConnect(mark) => mark.sheet = sheet,
            Object::Sketch(sketch) => sketch.sheet = sheet,
            Object::Group(group) => group.sheet = sheet,
            _ => {}
        }
    }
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
    /// Sets which sheets the schematic has, and their order. What is on a sheet
    /// has to be removed with it by commands of its own.
    SetSheets(Vec<Sheet>),
    /// Sets which variants the design has, and their order. What is different in
    /// them is changed by commands of its own, see
    /// [`variant_commands`](crate::variant_commands).
    SetVariants(Vec<Variant>),
    /// Sets which simulations the design has, and their order.
    SetSimulations(Vec<Simulation>),
    /// Sets how bad it is to be against some of the electrical rules.
    SetLevels(Levels),
    /// Sets how the bill of materials is laid out.
    SetBom(BomLayout),
    /// Sets what is written in the title block of the sheets.
    SetHeading(Heading),
    /// Sets or removes the outline of the board.
    SetOutline(Option<Contour>),
    /// Sets how many layers of copper the board has.
    SetLayers(u8),
    /// Sets what the copper of the board has to keep to.
    SetRules(Rules),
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
    /// The commands that make the schematic and the board of one design those
    /// of another one. There are none if they are the same.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Command, Project};
    ///
    /// let (from, mut to) = (Project::default(), Project::default());
    /// to.board.layers = 4;
    /// assert_eq!(Command::between(&from, &to), [Command::SetLayers(4)]);
    /// ```
    pub fn between(from: &Project, to: &Project) -> Vec<Command> {
        let mut commands = differences(from, to);
        commands.extend([
            Command::SetSheets(to.schematic.sheets.clone()),
            Command::SetVariants(to.schematic.variants.clone()),
            Command::SetSimulations(to.schematic.simulations.clone()),
            Command::SetLevels(to.schematic.levels.clone()),
            Command::SetBom(to.schematic.bom.clone()),
            Command::SetHeading(to.schematic.heading.clone()),
            Command::SetOutline(to.board.outline.clone()),
            Command::SetLayers(to.board.layers),
            Command::SetRules(to.board.rules.clone()),
        ]);
        commands.retain(|command| command.changes(from));
        commands
    }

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
                if is_known(project, *id) {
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
                None if is_known(project, *id) => Err(CommandError::KindMismatch(*id)),
                None => Err(CommandError::NotFound(*id)),
            },
            Command::SetSheets(sheets) => {
                let old = mem::replace(&mut project.schematic.sheets, sheets.clone());
                Ok(Command::SetSheets(old))
            }
            Command::SetVariants(variants) => {
                let old = mem::replace(&mut project.schematic.variants, variants.clone());
                Ok(Command::SetVariants(old))
            }
            Command::SetSimulations(simulations) => {
                let old = mem::replace(&mut project.schematic.simulations, simulations.clone());
                Ok(Command::SetSimulations(old))
            }
            Command::SetLevels(levels) => {
                let old = mem::replace(&mut project.schematic.levels, levels.clone());
                Ok(Command::SetLevels(old))
            }
            Command::SetBom(bom) => {
                let old = mem::replace(&mut project.schematic.bom, bom.clone());
                Ok(Command::SetBom(old))
            }
            Command::SetHeading(heading) => {
                let old = mem::replace(&mut project.schematic.heading, heading.clone());
                Ok(Command::SetHeading(old))
            }
            Command::SetOutline(outline) => {
                let old = mem::replace(&mut project.board.outline, outline.clone());
                Ok(Command::SetOutline(old))
            }
            Command::SetLayers(layers) => {
                let old = mem::replace(&mut project.board.layers, *layers);
                Ok(Command::SetLayers(old))
            }
            Command::SetRules(rules) => {
                let old = mem::replace(&mut project.board.rules, rules.clone());
                Ok(Command::SetRules(old))
            }
        }
    }

    /// Whether applying the command would leave the design different. One that
    /// cannot be applied counts, so that its error is not lost.
    pub(crate) fn changes(&self, project: &Project) -> bool {
        match self {
            Command::Replace(id, object) => !holds(project, *id, object),
            Command::SetSheets(sheets) => project.schematic.sheets != *sheets,
            Command::SetVariants(variants) => project.schematic.variants != *variants,
            Command::SetSimulations(simulations) => project.schematic.simulations != *simulations,
            Command::SetLevels(levels) => project.schematic.levels != *levels,
            Command::SetBom(bom) => project.schematic.bom != *bom,
            Command::SetHeading(heading) => project.schematic.heading != *heading,
            Command::SetOutline(outline) => project.board.outline != *outline,
            Command::SetLayers(layers) => project.board.layers != *layers,
            Command::SetRules(rules) => project.board.rules != *rules,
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
            Command::SetSheets(_) => "Change the sheets".into(),
            Command::SetVariants(_) => "Change the variants".into(),
            Command::SetSimulations(_) => "Change the simulations".into(),
            Command::SetLevels(_) => "Change the electrical rules".into(),
            Command::SetBom(_) => "Change the bill of materials".into(),
            Command::SetHeading(_) => "Change the title block".into(),
            Command::SetOutline(new) => match (&project.board.outline, new) {
                (None, _) => "Add outline".into(),
                (Some(_), None) => "Delete outline".into(),
                (Some(_), Some(_)) => "Change outline".into(),
            },
            Command::SetLayers(layers) => format!("Change the board to {layers} layers"),
            Command::SetRules(_) => "Change the rules of the board".into(),
        }
    }
}

/// What an object is called in a name: its kind, and its reference if it has
/// one.
fn label(object: &Object) -> String {
    let (kind, reference) = match object {
        Object::Symbol(symbol) => ("symbol", symbol.reference.as_str()),
        Object::Unit(unit) => ("unit", unit.unit.as_str()),
        Object::Wire(_) => ("wire", ""),
        Object::Bus(_) => ("bus", ""),
        Object::Block(block) => ("block", block.name.as_str()),
        Object::Label(label) => ("label", label.name.as_str()),
        Object::NoConnect(_) => ("no-connect mark", ""),
        Object::Part(part) => ("part", part.reference.as_str()),
        Object::Track(_) => ("track", ""),
        Object::Via(_) => ("via", ""),
        Object::Zone(_) => ("zone", ""),
        Object::Keepout(_) => ("keepout", ""),
        Object::Hole(_) => ("hole", ""),
        Object::Cut(_) => ("cut", ""),
        Object::Drawing(_) | Object::Sketch(_) => ("drawing", ""),
        Object::Dimension(_) => ("dimension", ""),
        Object::Group(group) | Object::BoardGroup(group) => ("group", group.name.as_str()),
        Object::ErcException(exception) | Object::DrcException(exception) => {
            ("exception to", exception.rule.as_str())
        }
    };
    match reference {
        "" => kind.to_string(),
        _ => format!("{kind} {reference}"),
    }
}

/// Whether `new` is what comes out when `take` takes something of it over into
/// `old`.
fn differs_in<T: Clone + PartialEq>(old: &T, new: &T, take: impl FnOnce(&mut T, &T)) -> bool {
    let mut changed = old.clone();
    take(&mut changed, new);
    changed == *new
}

/// The name of a change from `old` to `new`. It says what differs, if that is
/// one thing.
fn change_name(old: &Object, new: &Object) -> String {
    let name = match (old, new) {
        (Object::Symbol(a), Object::Symbol(b)) => symbol_change(a, b, &label(old)),
        (Object::Part(a), Object::Part(b)) => part_change(a, b, &label(old)),
        (Object::Unit(a), Object::Unit(b)) => unit_change(a, b, &label(old)),
        (Object::Wire(_), Object::Wire(_)) => Some("Move wire".into()),
        (Object::Bus(_), Object::Bus(_)) => Some("Move bus".into()),
        (Object::Block(a), Object::Block(b)) => {
            let is_moved = a.clone().moved_to(b.at) == *b;
            is_moved.then(|| format!("Move {}", label(old)))
        }
        (Object::Label(a), Object::Label(b)) => {
            if a.name == b.name && a.kind == b.kind {
                Some(format!("Move {}", label(old)))
            } else if a.at == b.at && a.name != b.name {
                Some(format!("Rename label {} to {}", a.name, b.name))
            } else {
                None
            }
        }
        (Object::NoConnect(_), Object::NoConnect(_)) => Some("Move no-connect mark".into()),
        (Object::Track(a), Object::Track(b)) => {
            if differs_in(a, b, |old, new| old.width = new.width) {
                Some("Change track width".into())
            } else if differs_in(a, b, |old, new| (old.from, old.to) = (new.from, new.to)) {
                Some("Move track".into())
            } else {
                None
            }
        }
        (Object::Via(a), Object::Via(b)) => {
            differs_in(a, b, |old, new| old.at = new.at).then(|| "Move via".into())
        }
        (Object::Hole(a), Object::Hole(b)) => {
            differs_in(a, b, |old, new| old.at = new.at).then(|| "Move hole".into())
        }
        _ => None,
    };
    name.unwrap_or_else(|| format!("Edit {}", label(old)))
}

/// The name of a change of a symbol that is called `label`, if one thing
/// differs.
fn symbol_change(old: &PlacedSymbol, new: &PlacedSymbol, label: &str) -> Option<String> {
    let is_in = |take: fn(&mut PlacedSymbol, &PlacedSymbol)| differs_in(old, new, take);
    let reference = match old.reference.as_str() {
        "" => "symbol",
        reference => reference,
    };
    if is_in(|old, new| old.at = new.at) {
        Some(format!("Move {label}"))
    } else if is_in(|old, new| (old.at, old.turn) = (new.at, new.turn)) {
        Some(format!("Rotate {label}"))
    } else if is_in(|old, new| (old.at, old.turn, old.flip) = (new.at, new.turn, new.flip)) {
        Some(format!("Flip {label}"))
    } else if is_in(|old, new| old.footprint.clone_from(&new.footprint)) {
        Some(format!("Change footprint of {reference}"))
    } else if is_in(|old, new| old.value.clone_from(&new.value)) {
        Some(format!("Change value of {reference}"))
    } else if is_in(|old, new| old.reference.clone_from(&new.reference)) {
        Some(format!("Rename {reference} to {}", new.reference))
    } else {
        None
    }
}

/// The name of a change of where a unit that is called `label` is.
fn unit_change(old: &PlacedUnit, new: &PlacedUnit, label: &str) -> Option<String> {
    let is_in = |take: fn(&mut PlacedUnit, &PlacedUnit)| differs_in(old, new, take);
    if is_in(|old, new| old.at = new.at) {
        Some(format!("Move {label}"))
    } else if is_in(|old, new| (old.at, old.turn) = (new.at, new.turn)) {
        Some(format!("Rotate {label}"))
    } else if is_in(|old, new| (old.at, old.turn, old.flip) = (new.at, new.turn, new.flip)) {
        Some(format!("Flip {label}"))
    } else {
        None
    }
}

/// The name of a change of a part that is called `label`, if one thing differs.
fn part_change(old: &Part, new: &Part, label: &str) -> Option<String> {
    let is_in = |take: fn(&mut Part, &Part)| differs_in(old, new, take);
    let reference = match old.reference.as_str() {
        "" => "part",
        reference => reference,
    };
    if is_in(|old, new| old.at = new.at) {
        Some(format!("Move {label}"))
    } else if is_in(|old, new| (old.at, old.turn) = (new.at, new.turn)) {
        Some(format!("Rotate {label}"))
    } else if is_in(|old, new| (old.at, old.turn, old.side) = (new.at, new.turn, new.side)) {
        Some(format!("Flip {label}"))
    } else if is_in(|old, new| old.footprint.clone_from(&new.footprint)) {
        Some(format!("Change footprint of {reference}"))
    } else if is_in(|old, new| old.reference.clone_from(&new.reference)) {
        Some(format!("Rename {reference} to {}", new.reference))
    } else {
        None
    }
}
