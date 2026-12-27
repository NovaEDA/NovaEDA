//! What is seen of a finished board from outside.

use std::collections::BTreeSet;

use nova_core::{Area, Footprint, Id, LandKind, Point, Project, Side, parallel};

use crate::fab::{Fabrication, Form, Picture, Sheet};
use crate::shape::{Clip, Tree, grown};
use crate::{Bore, Island, Owner, Place};

/// How far straight lines are from what is round, in nanometers.
const ERROR: f64 = 2_000.0;

/// How far around everything a board without an outline goes.
const MARGIN: i64 = 1_000_000;

/// How much smaller than the area it occupies a part is on each side.
const ROOM: i64 = 250_000;

/// What a place on a side of a board ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cover {
    /// The bare board, where the solder mask is open.
    Base,
    /// Solder mask on the board.
    Mask,
    /// Solder mask on copper.
    MaskedCopper,
    /// Copper, where the solder mask is open.
    Copper,
    /// Print, which is on top of the solder mask.
    Ink,
}

/// A straight piece of the wall between the front and the back of a board. The
/// board is on the same side of all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wall {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
    /// Whether there is copper on it.
    pub is_plated: bool,
}

/// About how much room a part takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Bulk {
    /// The part.
    pub part: Id,
    /// Where it is.
    pub place: Place,
    /// The rectangle that it stands on, as in the drawing of its footprint.
    pub area: Area,
    /// How high it is. No file says that, so it is a guess by its size.
    pub height: i64,
}

/// A finished board as it is seen from outside. Nothing overlaps on a side but
/// the print, which is on top of the rest.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// How thick the board is.
    pub thickness: i64,
    /// The board without its holes. Those that are covered with solder mask
    /// are not seen and not there.
    pub body: Vec<Island>,
    /// The walls of the board and of its holes.
    pub walls: Vec<Wall>,
    /// What is on the front.
    pub top: Vec<(Cover, Vec<Island>)>,
    /// What is on the back, in the same coordinates.
    pub bottom: Vec<(Cover, Vec<Island>)>,
    /// The parts that are put on the board.
    pub parts: Vec<Bulk>,
    /// What is missing or not shown as it will be.
    pub notes: Vec<String>,
}

impl Look {
    /// Works out what the board of a design looks like without the parts that
    /// are left out.
    pub fn new(project: &Project, left_out: &BTreeSet<Id>) -> Self {
        let fabrication = Fabrication::new(project);
        let picture = |sheet| {
            let mut pictures = fabrication.pictures.iter();
            pictures.find(|picture| picture.sheet == sheet)
        };
        let bores = seen_bores(project, &fabrication);
        let body = body(project, &fabrication, &bores);
        let mut sides = parallel::map(&[Side::Top, Side::Bottom], 2, |&side| {
            covers(
                &body,
                picture(Sheet::Copper(side.into())),
                picture(Sheet::Mask(side)),
                picture(Sheet::Ink(side)),
            )
        })
        .into_iter();
        Look {
            thickness: project.board.rules.making.thickness,
            walls: walls(&body, &bores),
            top: sides.next().unwrap_or_default(),
            bottom: sides.next().unwrap_or_default(),
            parts: bulks(project, left_out),
            notes: fabrication.notes.clone(),
            body,
        }
    }

    /// What is on a side.
    pub fn side(&self, side: Side) -> &[(Cover, Vec<Island>)] {
        match side {
            Side::Top => &self.top,
            Side::Bottom => &self.bottom,
        }
    }

    /// The rectangle around the board.
    pub fn area(&self) -> Option<Area> {
        Area::around(self.body.iter().flat_map(|island| &island.outline).copied())
    }
}

/// The holes through the whole board that no solder mask covers.
fn seen_bores<'f>(project: &Project, fabrication: &'f Fabrication) -> Vec<&'f Bore> {
    let last = project.board.copper().count() - 1;
    let open_vias = project.board.rules.making.open_vias;
    let through = fabrication
        .drillings
        .iter()
        .filter(|drilling| (drilling.from, drilling.to) == (0, last));
    let bores = through.flat_map(|drilling| &drilling.bores);
    bores
        .filter(|bore| open_vias || !matches!(bore.owner, Owner::Via(_)))
        .collect()
}

/// Adds everything that a form covers.
fn add(clip: &mut Clip, group: usize, form: &Form) {
    match form {
        Form::Area(island) if !island.holes.is_empty() => {
            island.lines().for_each(|line| clip.add(group, line));
        }
        form => (form.lines(ERROR)).for_each(|line| clip.add_around(group, &line)),
    }
}

fn add_islands(clip: &mut Clip, group: usize, islands: &[Island]) {
    let lines = islands.iter().flat_map(Island::lines);
    lines.for_each(|line| clip.add(group, line));
}

/// The board without its holes.
fn body(project: &Project, fabrication: &Fabrication, bores: &[&Bore]) -> Vec<Island> {
    let mut clip = Clip::default();
    for (_, contour) in project.board.edges() {
        clip.add_around(0, &contour.points());
    }
    if project.board.outline.is_none() {
        // As large as what is on it.
        let pieces = fabrication.pictures.iter().flat_map(|own| &own.pieces);
        let areas = pieces.filter_map(|piece| piece.form.area());
        let Some(area) = Area::around(areas.flat_map(|area| [area.from, area.to])) else {
            return Vec::new();
        };
        let Area { from, to } = grown(area, MARGIN);
        let corner = |x, y| Point { x, y };
        let corners = [from, corner(to.x, from.y), to, corner(from.x, to.y)];
        clip = Clip::default();
        clip.add_around(0, &corners);
    }
    for bore in bores {
        let lines = bore.blob.outlines(ERROR, false);
        lines.iter().for_each(|line| clip.add_around(1, line));
    }
    clip.islands(|counts| counts[0] % 2 != 0 && counts[1] == 0)
}

/// The walls of the board, and which of them have copper on them.
fn walls(body: &[Island], bores: &[&Bore]) -> Vec<Wall> {
    let plated: Vec<&Bore> = (bores.iter().copied())
        .filter(|bore| bore.is_plated)
        .collect();
    // Places are rounded to whole nanometers.
    let areas: Vec<Area> = (plated.iter())
        .map(|bore| grown(bore.blob.area(), 2))
        .collect();
    let tree = Tree::new(&areas);
    let is_plated = |from: Point, to: Point| {
        let middle = Point {
            x: from.x + (to.x - from.x) / 2,
            y: from.y + (to.y - from.y) / 2,
        };
        let mut is_plated = false;
        let here = Area {
            from: middle,
            to: middle,
        };
        tree.near(&here, |at| {
            is_plated |= plated[at].blob.distance(middle) <= 2.0;
        });
        is_plated
    };
    let lines = body.iter().flat_map(Island::lines);
    let ends = lines.flat_map(|line| line.iter().zip(line.iter().cycle().skip(1)));
    ends.map(|(from, to)| Wall {
        from: *from,
        to: *to,
        is_plated: is_plated(*from, *to),
    })
    .collect()
}

/// What is on one side of a board.
fn covers(
    body: &[Island],
    copper: Option<&Picture>,
    mask: Option<&Picture>,
    ink: Option<&Picture>,
) -> Vec<(Cover, Vec<Island>)> {
    let pieces = |picture: Option<&Picture>, clip: &mut Clip, group| {
        let pieces = picture.into_iter().flat_map(|picture| &picture.pieces);
        // Print is only taken away where the mask is open, which is known.
        for piece in pieces.filter(|piece| !piece.is_clear) {
            add(clip, group, &piece.form);
        }
    };
    let mut clip = Clip::default();
    add_islands(&mut clip, 0, body);
    pieces(copper, &mut clip, 1);
    pieces(mask, &mut clip, 2);
    let [base, masked, masked_copper, bare_copper] = clip.parted([
        |counts| counts[0] != 0 && counts[1] == 0 && counts[2] != 0,
        |counts| counts[0] != 0 && counts[1] == 0 && counts[2] == 0,
        |counts| counts[0] != 0 && counts[1] != 0 && counts[2] == 0,
        |counts| counts[0] != 0 && counts[1] != 0 && counts[2] != 0,
    ]);
    let mut clip = Clip::default();
    add_islands(&mut clip, 0, body);
    pieces(ink, &mut clip, 1);
    pieces(mask, &mut clip, 2);
    let print = clip.islands(|counts| counts[0] != 0 && counts[1] != 0 && counts[2] == 0);
    vec![
        (Cover::Base, base),
        (Cover::Mask, masked),
        (Cover::MaskedCopper, masked_copper),
        (Cover::Copper, bare_copper),
        (Cover::Ink, print),
    ]
}

/// The parts that are put on a board.
pub(crate) fn bulks(project: &Project, left_out: &BTreeSet<Id>) -> Vec<Bulk> {
    let parts = project.board.parts.iter();
    let parts = parts.filter(|(id, _)| !left_out.contains(id));
    parts
        .filter_map(|(id, part)| {
            let footprint = project.libraries.footprint(part.footprint.as_deref()?)?;
            let (area, height) = bulk(footprint)?;
            Some(Bulk {
                part: *id,
                place: Place::from(part),
                area,
                height,
            })
        })
        .collect()
}

/// Where a part stands and about how high it is. What has less than two lands
/// is a hole for a screw, a mark or a place to measure, with nothing on it,
/// unless there is a model of it.
fn bulk(footprint: &Footprint) -> Option<(Area, i64)> {
    if footprint.lands.len() < 2 && footprint.solid.is_none() {
        return None;
    }
    let smaller = |area: Area| {
        let area = grown(area, -ROOM);
        (area.from.x < area.to.x && area.from.y < area.to.y).then_some(area)
    };
    let kept = (footprint.keepout.as_ref()).and_then(|line| Area::around(line.points()));
    let lands = || {
        let lands = footprint.lands.iter();
        let areas = lands.map(|land| crate::land(land, &Place::LIBRARY).area());
        Area::around(areas.flat_map(|area| [area.from, area.to]))
    };
    let area = kept.and_then(smaller).or_else(lands);
    let area = match footprint.solid {
        Some(_) => area.unwrap_or_default(),
        None => area?,
    };
    let least = (area.to.x - area.from.x).min(area.to.y - area.from.y);
    let is_thru = (footprint.lands.iter()).any(|land| land.kind == LandKind::Thru);
    let height = match is_thru {
        true => (least / 5 * 4).clamp(2_000_000, 10_000_000),
        false => (least / 5 * 2).clamp(400_000, 3_000_000),
    };
    Some((area, height))
}
