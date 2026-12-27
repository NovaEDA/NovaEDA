//! The board as a solid body for programs that design housings, in the format
//! STEP (ISO 10303-214).

mod file;
mod part;
mod rim;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::SystemTime;

use nova_core::{Area, Id, Point, Project, Side};

use crate::copper::Metal;
use crate::fab::{few, unknown_footprints};
use crate::look::bulks;
use crate::{Bore, Bulk, Owner, Place};

use file::{File, Pose, Product};
use part::Foreign;
use rim::{Origin, Plate, Rim, plates};

/// The color of the board, as that of its solder mask.
const BOARD: [u8; 3] = [0x0e, 0x4e, 0x2c];

/// The color of the boxes that stand for parts.
const PART: [u8; 3] = [0x3a, 0x3d, 0x44];

/// What is wanted of a board as a solid body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepOptions {
    /// Whether the origin is in the middle of the board. Else it is that of the
    /// design, so that the board stays where it is if its outline changes.
    pub is_centered: bool,
    /// Whether there are boxes for the parts without a model. How high they are
    /// is a guess.
    pub with_boxes: bool,
}

/// The board as a solid body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepBoard {
    /// What is in the file.
    pub text: String,
    /// How many parts are on the board in it.
    pub parts: usize,
    /// What is missing or not as it will be.
    pub notes: Vec<String>,
}

/// Makes a STEP file of the board of a design with its parts, but for those
/// that are left out. `made` is when that is, which the file has to say.
///
/// The back of the board is at `z` 0 and its front as high as it is thick; `x`
/// goes to the right and `y` to the back, as in Gerber files. It has its holes,
/// but not those of vias. `models` are other STEP files, each with a name for
/// the user, and `model_of` says by a number which of them a footprint has. All
/// that is in them is taken over as it is.
///
/// # Errors
///
/// Returns what to tell the user if the board has no outline.
///
/// # Examples
///
/// ```
/// use std::collections::BTreeSet;
/// use std::time::SystemTime;
///
/// use nova_core::{Contour, Point, Project};
/// use nova_layout::{StepOptions, board_step};
///
/// let mut project = Project::default();
/// let far = Point { x: 50_000_000, y: 30_000_000 };
/// project.board.outline = Some(Contour::rectangle(Point::default(), far));
/// let (left_out, options) = (BTreeSet::new(), StepOptions::default());
/// let made = SystemTime::now();
/// let board = board_step(&project, &left_out, options, made, &[], |_| None)?;
/// assert!(board.text.starts_with("ISO-10303-21;"));
/// # Ok::<(), String>(())
/// ```
pub fn board_step(
    project: &Project,
    left_out: &BTreeSet<Id>,
    options: StepOptions,
    made: SystemTime,
    models: &[(String, Vec<u8>)],
    model_of: impl Fn(&str) -> Option<usize>,
) -> Result<StepBoard, String> {
    let board = &project.board;
    let edges = board.edges().flat_map(|(_, contour)| contour.points());
    let area = Area::around(edges).filter(|_| board.outline.is_some());
    let Some(Area { from, to }) = area else {
        return Err("The board has no outline".to_string());
    };
    let origin = Origin(match options.is_centered {
        true => Point {
            x: from.x + (to.x - from.x) / 2,
            y: from.y + (to.y - from.y) / 2,
        },
        false => Point::default(),
    });
    let metal = Metal::new(project);
    let last = board.copper().count() - 1;
    let is_seen = |bore: &&Bore| {
        !matches!(bore.owner, Owner::Via(_)) && bore.layers.ends() == Some((0, last))
    };
    let bores: Vec<&Bore> = metal.bores.iter().filter(is_seen).collect();
    let plates = plates(board, &bores, origin);
    if plates.is_empty() {
        return Err("There is nothing inside of the outline of the board".to_string());
    }

    let thickness = board.rules.making.thickness as f64 / 1e6;
    let mut file = File::new(&project.name, made);
    let name = format!("{} board", project.name);
    let body = file.body(name.trim(), &plates, [0.0, thickness], BOARD);
    let mut parts = vec![("Board".to_string(), body, Pose::HERE)];
    let mut shapes = Shapes {
        models,
        known: HashMap::new(),
        boxes: HashMap::new(),
        problems: BTreeMap::new(),
    };
    let mut without = Vec::new();
    let bulks = bulks(project, left_out);
    for bulk in &bulks {
        let Some(part) = board.parts.get(&bulk.part) else {
            continue;
        };
        let footprint = part.footprint.as_deref().unwrap_or_default();
        let number = model_of(footprint);
        let mut products = number.map_or(Vec::new(), |number| shapes.model(&mut file, number));
        if products.is_empty() {
            without.push(part.reference.as_str());
            if options.with_boxes {
                products.push(shapes.guess(&mut file, footprint, bulk));
            }
        }
        let pose = pose(&bulk.place, origin, thickness);
        let named = products.into_iter();
        parts.extend(named.map(|product| (part.reference.clone(), product, pose)));
    }
    let name = match project.name.trim() {
        "" => "Board with parts",
        name => name,
    };
    file.assembly(name, &parts);

    let mut missing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let wanted = board.parts.iter().filter(|(id, _)| !left_out.contains(id));
    for (_, part) in wanted {
        let name = part.footprint.as_deref();
        if let Some(name) = name.filter(|name| project.libraries.footprint(name).is_none()) {
            missing.entry(name).or_default().push(&part.reference);
        }
    }
    let mut notes = unknown_footprints(&missing);
    notes.extend(shapes.problems.into_values());
    if !without.is_empty() {
        let names = few(&without);
        notes.push(match options.with_boxes {
            true => format!("Boxes with a guessed height stand for parts without a model: {names}"),
            false => format!("Parts without a STEP model are left out: {names}"),
        });
    }
    let shown = match options.with_boxes {
        true => bulks.len(),
        false => bulks.len() - without.len(),
    };
    Ok(StepBoard {
        text: file.finish(),
        parts: shown,
        notes,
    })
}

/// The shapes of parts that are in the file. Each is there once, however many
/// parts have it.
struct Shapes<'m> {
    models: &'m [(String, Vec<u8>)],
    /// The products of each model, or none if it cannot be used.
    known: HashMap<usize, Vec<Product>>,
    /// The boxes of footprints.
    boxes: HashMap<String, Product>,
    /// Why models cannot be used.
    problems: BTreeMap<usize, String>,
}

impl Shapes<'_> {
    /// The products of a model, or none if it cannot be used.
    fn model(&mut self, file: &mut File, number: usize) -> Vec<Product> {
        if let Some(known) = self.known.get(&number) {
            return known.clone();
        }
        let read = match self.models.get(number) {
            Some((name, text)) => Foreign::new(text)
                .and_then(|foreign| foreign.put_into(file))
                .map_err(|error| format!("{name}: {error}")),
            None => Ok(Vec::new()),
        };
        let products = read.unwrap_or_else(|error| {
            self.problems.insert(number, error);
            Vec::new()
        });
        self.known.insert(number, products.clone());
        products
    }

    /// A box that is about as large as a part.
    fn guess(&mut self, file: &mut File, footprint: &str, bulk: &Bulk) -> Product {
        let known = self.boxes.entry(footprint.to_string());
        *known.or_insert_with(|| {
            // Up in a footprint is less.
            let origin = Origin(Point::default());
            let (from, to) = (origin.at(bulk.area.from), origin.at(bulk.area.to));
            let plate = Plate {
                outline: Rim::rectangle([from[0], to[1]], [to[0], from[1]]),
                holes: Vec::new(),
            };
            let height = bulk.height as f64 / 1e6;
            let name = format!("Box for {footprint}");
            file.body(&name, &[plate], [0.0, height], PART)
        })
    }
}

/// Where a part is, whose shape stands on a board at `z` 0.
fn pose(place: &Place, origin: Origin, thickness: f64) -> Pose {
    let [x, y] = origin.at(place.at);
    let (sin, cos) = turn(place.turn);
    let (side, z) = match place.side {
        Side::Top => (1.0, thickness),
        // Turned over the line from the front to the back.
        Side::Bottom => (-1.0, 0.0),
    };
    Pose {
        at: [x, y, z],
        up: [0.0, 0.0, side],
        right: [side * cos, side * sin, 0.0],
    }
}

/// The sine and the cosine of a turn in millidegrees, which are whole for the
/// usual ones.
fn turn(turn: u32) -> (f64, f64) {
    match turn % 360_000 {
        0 => (0.0, 1.0),
        90_000 => (1.0, 0.0),
        180_000 => (0.0, -1.0),
        270_000 => (-1.0, 0.0),
        turn => (f64::from(turn) / 1000.0).to_radians().sin_cos(),
    }
}
