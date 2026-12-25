//! STEP files: solid parts by the exact surfaces around them.
//!
//! What is in a file is in shape representations, each with its own units.
//! Some are the same thing twice, and some are put into others, once or more
//! than once, as parts are into an assembly.

mod color;
mod curve;
mod face;
mod file;
mod solid;
mod space;
mod spline;
mod surface;
mod unit;
mod work;

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use self::file::{File, Record};
use self::solid::Solids;
use self::space::{Frame, Place};
use self::unit::Units;
use super::{MOST, Model, ModelError, PLAIN, broken, check_place};
use crate::vector::times;
use crate::{Corner, Mesh};

/// How deep assemblies may be in each other.
const DEEPEST: usize = 50;

pub(super) fn read(bytes: &[u8]) -> Result<Model, ModelError> {
    let file = File::new(bytes)?;
    let mut assembly = Assembly::new(&file)?;
    let mut problem = assembly.fill(&file)?;
    let mut model = Model {
        left_out: assembly.left_out,
        ..Model::default()
    };
    let is_child: BTreeSet<usize> = assembly.steps().map(|step| step.child).collect();
    let roots = (0..assembly.groups.len()).filter(|group| !is_child.contains(group));
    for root in roots {
        assembly.place(root, &Frame::HERE, 0, &mut model.mesh, &file)?;
    }
    match problem.take() {
        Some(problem) if model.mesh.triangles.is_empty() => Err(problem),
        _ => Ok(model),
    }
}

/// Shape representations that are the same thing.
#[derive(Debug, Default)]
struct Group {
    representations: Vec<u64>,
    mesh: Mesh,
    /// What is put into it.
    steps: Vec<Step>,
}

/// One group that is put into another.
#[derive(Debug, Clone, Copy)]
struct Step {
    child: usize,
    /// Where the child is, in millimeters.
    frame: Frame,
}

/// What is said about two representations.
struct Relation {
    id: u64,
    both: [u64; 2],
    /// How to get from one to the other, unless they are the same.
    way: Option<u64>,
}

#[derive(Debug)]
struct Assembly {
    groups: Vec<Group>,
    /// In which group each representation is.
    numbers: HashMap<u64, usize>,
    /// How many faces cannot be shown.
    left_out: usize,
}

impl Assembly {
    fn new(file: &File) -> Result<Self, ModelError> {
        let all = file.of_kinds(|name| name.ends_with("SHAPE_REPRESENTATION"));
        // This is one too by its name, but it only says where one belongs.
        let other: BTreeSet<u64> = file
            .of_kind("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")
            .collect();
        let mut numbers: HashMap<u64, usize> = HashMap::new();
        let mut groups: Vec<Group> = Vec::new();
        for id in all.into_iter().filter(|id| !other.contains(id)) {
            numbers.insert(id, groups.len());
            groups.push(Group {
                representations: vec![id],
                ..Group::default()
            });
        }

        let relations = relations(file)?;
        for relation in relations.iter().filter(|relation| relation.way.is_none()) {
            let [Some(&a), Some(&b)] = relation.both.map(|id| numbers.get(&id)) else {
                continue;
            };
            // The fewer ones are moved, so that none is moved often.
            let size = |group: usize| groups[group].representations.len();
            let (from, to) = match size(a).cmp(&size(b)).then(b.cmp(&a)) {
                Ordering::Less => (a, b),
                _ => (b, a),
            };
            if from != to {
                let moved = std::mem::take(&mut groups[from].representations);
                numbers.extend(moved.iter().map(|id| (*id, to)));
                groups[to].representations.extend(moved);
            }
        }
        let mut assembly = Assembly {
            groups,
            numbers,
            left_out: 0,
        };
        let products = Products::new(file, &assembly.numbers);
        for relation in &relations {
            if let Some(way) = relation.way {
                assembly.add_step(file, &products, relation, way)?;
            }
        }
        Ok(assembly)
    }

    fn steps(&self) -> impl Iterator<Item = &Step> {
        self.groups.iter().flat_map(|group| &group.steps)
    }

    /// Adds a representation that is put into another one.
    fn add_step(
        &mut self,
        file: &File,
        products: &Products,
        relation: &Relation,
        way: u64,
    ) -> Result<(), ModelError> {
        let [Some(&first), Some(&second)] = relation.both.map(|id| self.numbers.get(&id)) else {
            return Ok(());
        };
        if first == second {
            return Ok(());
        }
        let sides = [0, 1].map(|at| Side::new(file, relation.both[at]));
        let [a, b] = sides;
        let sides = [a?, b?];
        let part = file.part(way)?;
        // The first is put into the second one, unless the products say that it
        // is the other way around.
        let [child, parent] = match products.is_turned(relation.id, [first, second]) {
            true => [1, 0],
            false => [0, 1],
        };
        let frame = match part.name {
            "ITEM_DEFINED_TRANSFORMATION" => {
                let mut items = [part.link(2)?, part.link(3)?];
                let has = |side: usize, item: u64| sides[side].items.contains(&item);
                if !has(0, items[0]) && has(1, items[0]) && has(0, items[1]) {
                    items.reverse();
                }
                let frame = |side: usize| sides[side].frame(file, items[side]);
                frame(parent)?.then(&frame(child)?.back())
            }
            _ => sides[parent].frame(file, way)?,
        };
        let numbers = [first, second];
        self.groups[numbers[parent]].steps.push(Step {
            child: numbers[child],
            frame,
        });
        Ok(())
    }

    /// Makes the surfaces of all groups. Returns the first thing that was
    /// wrong with a face that is left out.
    fn fill(&mut self, file: &File) -> Result<Option<ModelError>, ModelError> {
        let colors = color::read(file);
        let mut problem = None;
        for number in 0..self.groups.len() {
            let mut known = BTreeSet::new();
            for id in self.groups[number].representations.clone() {
                let side = Side::new(file, id)?;
                let color = colors.get(&id).copied().unwrap_or(PLAIN);
                let mut solids = Solids::new(file, &colors, side.units);
                for item in &side.items {
                    if !known.insert(*item) {
                        continue;
                    }
                    let part = file.part(*item);
                    match part.as_ref().map(|part| part.name) {
                        Ok("MAPPED_ITEM") => {
                            if let Some(step) = self.mapped(file, &side, *item)? {
                                self.groups[number].steps.push(step);
                            }
                        }
                        _ => solids.add(*item, color)?,
                    }
                }
                self.left_out += solids.left_out;
                problem = problem.or(solids.problem);
                self.groups[number].mesh.append(solids.mesh);
            }
        }
        Ok(problem)
    }

    /// One representation that is shown in another as an item of it.
    fn mapped(&self, file: &File, side: &Side, id: u64) -> Result<Option<Step>, ModelError> {
        let item = file.part(id)?;
        let map = file.part_of(item.link(1)?, "REPRESENTATION_MAP")?;
        let shown = map.link(1)?;
        let Some(&child) = self.numbers.get(&shown) else {
            return Ok(None);
        };
        let origin = Side::new(file, shown)?.frame(file, map.link(0)?)?;
        let target = side.frame(file, item.link(2)?)?;
        Ok(Some(Step {
            child,
            frame: target.then(&origin.back()),
        }))
    }

    /// Adds a group and all that is in it where it is.
    fn place(
        &self,
        group: usize,
        frame: &Frame,
        depth: usize,
        all: &mut Mesh,
        file: &File,
    ) -> Result<(), ModelError> {
        if depth > DEEPEST {
            return Err(broken("an assembly is in itself"));
        }
        let Group { mesh, steps, .. } = &self.groups[group];
        file.work.spend(1 + mesh.corners.len())?;
        if all.triangles.len() + mesh.triangles.len() > MOST {
            return Err(ModelError::TooLarge);
        }
        let mut copy = mesh.clone();
        if *frame != Frame::HERE {
            for Corner { place, normal, .. } in &mut copy.corners {
                *place = frame.place(place.map(f64::from)).map(|part| part as f32);
                *normal = frame.turn(normal.map(f64::from)).map(|part| part as f32);
                check_place(*place)?;
            }
        }
        all.append(copy);
        for step in steps {
            self.place(step.child, &frame.then(&step.frame), depth + 1, all, file)?;
        }
        Ok(())
    }
}

/// What a representation has in it, and in which units.
struct Side {
    items: Vec<u64>,
    units: Units,
}

impl Side {
    fn new(file: &File, id: u64) -> Result<Self, ModelError> {
        let part = file.part(id)?;
        Ok(Side {
            items: part.links(1)?,
            units: Units::read(file, part.link(2).ok()),
        })
    }

    /// Where something is that is put here, in millimeters.
    fn frame(&self, file: &File, id: u64) -> Result<Frame, ModelError> {
        let frame = solid::frame(file, id)?;
        let at: Place = times(frame.at, self.units.length);
        Ok(Frame { at, ..frame })
    }
}

/// Everything that is said about two representations, in the order of the file.
fn relations(file: &File) -> Result<Vec<Relation>, ModelError> {
    let kinds = [
        "REPRESENTATION_RELATIONSHIP",
        "SHAPE_REPRESENTATION_RELATIONSHIP",
    ];
    let relation = |id: u64| {
        let Record { parts } = file.record(id)?;
        let named = |name: &str| parts.iter().find(|part| part.name == name);
        // One of several kinds says each thing where it belongs.
        let both = parts.iter().find(|part| part.values.len() >= 4);
        let both = both.ok_or_else(|| broken(format!("#{id} is about nothing")))?;
        let way = named("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION");
        Ok(Relation {
            id,
            both: [both.link(2)?, both.link(3)?],
            way: way.map(|part| part.link(0)).transpose()?,
        })
    };
    let ids = file.of_kinds(|name| kinds.contains(&name));
    ids.into_iter().map(relation).collect()
}

/// Which products the groups are, and which of them are in which others.
struct Products {
    /// The products of each group.
    of_groups: BTreeSet<(usize, u64)>,
    /// For relations, the product that is put into the other one.
    uses: HashMap<u64, [u64; 2]>,
}

impl Products {
    fn new(file: &File, numbers: &HashMap<u64, usize>) -> Self {
        // What a shape is of: a product, or the use of one in another.
        let shape_of = |id: u64| {
            file.part_of(id, "PRODUCT_DEFINITION_SHAPE")
                .ok()?
                .link(2)
                .ok()
        };
        let said = file.of_kind("SHAPE_DEFINITION_REPRESENTATION");
        let of_groups = said.filter_map(|id| {
            let part = file.part(id).ok()?;
            let group = numbers.get(&part.link(1).ok()?)?;
            Some((*group, shape_of(part.link(0).ok()?)?))
        });
        let said = file.of_kind("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION");
        let uses = said.filter_map(|id| {
            let part = file.part(id).ok()?;
            let product = file.part(shape_of(part.link(1).ok()?)?).ok()?;
            let both = [product.link(4).ok()?, product.link(3).ok()?];
            Some((part.link(0).ok()?, both))
        });
        Products {
            of_groups: of_groups.collect(),
            uses: uses.collect(),
        }
    }

    /// Whether the second of two groups is put into the first one.
    fn is_turned(&self, relation: u64, [first, second]: [usize; 2]) -> bool {
        let is = |group: usize, product: u64| self.of_groups.contains(&(group, product));
        self.uses.get(&relation).is_some_and(|[child, parent]| {
            let is_right = is(first, *child) || is(second, *parent);
            !is_right && (is(first, *parent) || is(second, *child))
        })
    }
}
