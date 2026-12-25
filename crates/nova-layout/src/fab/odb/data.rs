//! The parts and the nets of a board, in the format ODB++.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use nova_core::{Area, Contour, Footprint, Land, LandKind, Point, Side};

use super::features::{list, ring, rings};
use super::names::{plain, word};
use crate::draw::{FULL_TURN, THIN};
use crate::fab::Fabrication;
use crate::fab::assembly::{Assembly, Mount, Names, Placed, pins};
use crate::fab::numbers::{Degrees, Mm, up};
use crate::fab::stamp::{Shape, Stamp, covered, is_nothing};
use crate::{Owner, Place, area_of, footprint_marks, land as land_copper};

/// The net of what has none.
const NO_NET: &str = "$NONE$";

/// How wide a drill is where there is no hole, as the format wants it.
const NO_HOLE: i64 = 2_000;

/// A feature: whether it is a hole, the number of its layer, and its own.
type Feature = (bool, usize, usize);

/// What there is on the layers of one thing.
#[derive(Default)]
pub(super) struct Link {
    /// Its net.
    pub net: Option<u32>,
    /// Where it can be reached to test it.
    pub at: Point,
    /// How wide its hole is, if it has one.
    pub hole: Option<i64>,
    pub features: Vec<Feature>,
}

pub(super) type Links = BTreeMap<Owner, Link>;

/// A footprint that parts have, which can be missing in the libraries.
struct Package<'p> {
    name: String,
    footprint: Option<&'p Footprint>,
    pins: Vec<&'p Land>,
}

/// A net with what it is made of: what kind each is of, and its features.
struct Net {
    name: String,
    subnets: Vec<(String, Vec<Feature>)>,
}

/// All parts and nets.
pub(super) struct Data<'p> {
    assembly: Assembly<'p>,
    packages: Vec<Package<'p>>,
    /// The place of its package for each part.
    package_of: Vec<usize>,
    /// The names of the parts, and of what is bought.
    parts: Vec<String>,
    items: Vec<String>,
    nets: Vec<Net>,
    /// For the pins of each part their net, and the place in this.
    pins: Vec<Vec<(usize, usize)>>,
}

impl<'p> Data<'p> {
    pub fn new(fab: &Fabrication<'p>, links: &Links) -> Self {
        let assembly = Assembly::new(fab.project, &fab.parts);
        let mut names = Names::default();
        let mut net_names = vec![names.give(NO_NET)];
        net_names.extend(fab.nets.iter().map(|net| names.give(&word(net, "NET"))));
        let nets = net_names.into_iter().map(|name| Net {
            name,
            subnets: Vec::new(),
        });
        let mut names = Names::default();
        let parts = assembly.placed.iter();
        let parts = parts.map(|placed| names.give(&word(&placed.part.reference, "PART")));
        let parts = parts.collect();
        let mut names = Names::default();
        let items = assembly.items.iter();
        let items = items.map(|item| names.give(&word(&item.name(), "PART")));
        let items = items.collect();

        let mut names = Names::default();
        let mut packages: Vec<Package> = Vec::new();
        let mut known: HashMap<&str, usize> = HashMap::new();
        let package_of = assembly.placed.iter().map(|placed| {
            let name = placed.part.footprint.as_deref().unwrap_or_default();
            *known.entry(name).or_insert_with(|| {
                packages.push(Package {
                    name: names.give(&word(name, "PACKAGE")),
                    footprint: placed.footprint,
                    pins: placed.footprint.map(pins).unwrap_or_default(),
                });
                packages.len() - 1
            })
        });
        let package_of = package_of.collect();
        let mut data = Data {
            package_of,
            packages,
            parts,
            items,
            nets: nets.collect(),
            pins: Vec::new(),
            assembly,
        };
        data.connect(links);
        data
    }

    /// The parts on a side, in the order in which they are numbered there.
    fn on(&self, side: Side) -> impl Iterator<Item = (usize, &Placed<'p>)> {
        let placed = self.assembly.placed.iter().enumerate();
        placed.filter(move |(_, placed)| placed.part.side == side)
    }

    /// Finds what the nets are made of.
    fn connect(&mut self, links: &Links) {
        // The number that each part has on its side.
        let mut numbers = vec![0; self.assembly.placed.len()];
        for side in [Side::Top, Side::Bottom] {
            let own: Vec<usize> = self.on(side).map(|(at, _)| at).collect();
            for (number, at) in own.into_iter().enumerate() {
                numbers[at] = number;
            }
        }
        let mut seen: BTreeSet<Owner> = BTreeSet::new();
        for (at, placed) in self.assembly.placed.iter().enumerate() {
            let side = match placed.part.side {
                Side::Top => 'T',
                Side::Bottom => 'B',
            };
            let own = &self.packages[self.package_of[at]].pins;
            let mut lands: HashMap<&str, Vec<&Link>> = HashMap::new();
            let all = placed.footprint.map_or(&[][..], |own| &own.lands);
            for (index, land) in all.iter().enumerate() {
                let owner = Owner::Land(placed.id, index);
                if let Some(link) = links.get(&owner).filter(|_| !land.number.is_empty()) {
                    lands.entry(&land.number).or_default().push(link);
                    seen.insert(owner);
                }
            }
            let mut toes = Vec::new();
            for (pin, land) in own.iter().enumerate() {
                // Lands with the same number are one pin, so it has one net.
                let links = lands.remove(land.number.as_str()).unwrap_or_default();
                let net = links.iter().find_map(|link| link.net);
                let net = net.map_or(0, |net| net as usize + 1);
                let features = links.iter().flat_map(|link| &link.features);
                let subnets = &mut self.nets[net].subnets;
                toes.push((net, subnets.len()));
                let kind = format!("TOP {side} {} {pin}", numbers[at]);
                subnets.push((kind, features.copied().collect()));
            }
            self.pins.push(toes);
        }
        for (owner, link) in links {
            let net = link.net.map_or(0, |net| net as usize + 1);
            let subnets = &mut self.nets[net].subnets;
            let kind = match owner {
                Owner::Via(_) => "VIA",
                Owner::Track(_) => "TRC",
                Owner::Drawing(_) if net > 0 => "TRC",
                Owner::Zone(_) => {
                    // Each piece of it is an area of its own.
                    let pieces = link.features.iter();
                    subnets.extend(pieces.map(|piece| ("PLN S E 0".to_string(), vec![*piece])));
                    continue;
                }
                Owner::Land(..) if net > 0 && !seen.contains(owner) => "TRC",
                Owner::Land(..) | Owner::Drawing(_) | Owner::PartHole(..) | Owner::Hole(_) => {
                    continue;
                }
            };
            subnets.push((kind.to_string(), link.features.clone()));
        }
    }

    /// The nets and the packages. The layers are those that the features are
    /// on.
    pub fn eda(&self, layers: &[&str]) -> String {
        let version = env!("CARGO_PKG_VERSION");
        let mut text = format!("HDR Nova {version}\nUNITS=MM\nLYR");
        for layer in layers {
            _ = write!(text, " {layer}");
        }
        text.push('\n');
        for (number, net) in self.nets.iter().enumerate() {
            _ = writeln!(text, "# NET {number}\nNET {}", net.name);
            for (kind, features) in &net.subnets {
                _ = writeln!(text, "SNT {kind}");
                for (is_hole, layer, feature) in features {
                    let kind = if *is_hole { 'H' } else { 'C' };
                    _ = writeln!(text, "FID {kind} {layer} {feature}");
                }
            }
        }
        for (number, package) in self.packages.iter().enumerate() {
            _ = writeln!(text, "# PKG {number}");
            package.write(&mut text);
        }
        text
    }

    /// The parts on a side.
    pub fn components(&self, side: Side) -> String {
        let mut text = "UNITS=MM\n".to_string();
        list(
            &mut text,
            "Attributes",
            '@',
            &[".comp_mount_type", ".no_pop"],
        );
        for (number, (at, placed)) in self.on(side).enumerate() {
            self.component(&mut text, number, at, placed);
        }
        text
    }

    fn component(&self, text: &mut String, number: usize, at: usize, placed: &Placed) {
        let part = placed.part;
        // A turn is clockwise here, and what comes of it is mirrored.
        let turn = part.turn % FULL_TURN;
        let (turn, mirror) = match part.side {
            Side::Top => ((FULL_TURN - turn) % FULL_TURN, 'N'),
            Side::Bottom => (turn, 'M'),
        };
        let turn = Degrees(turn);
        let mount = match Mount::of(placed.footprint) {
            Mount::Other => 0,
            Mount::Surface => 1,
            Mount::Through => 2,
        };
        let left_out = if placed.is_fitted { "" } else { ",1" };
        let package = self.package_of[at];
        let (x, y) = (Mm(part.at.x), up(part.at.y));
        let (name, bought) = (&self.parts[at], &self.items[placed.item]);
        _ = writeln!(text, "# CMP {number}");
        _ = write!(text, "CMP {package} {x} {y} {turn} {mirror} ");
        _ = writeln!(text, "{name} {bought} ;0={mount}{left_out}");
        let item = &self.assembly.items[placed.item];
        for (name, value) in &item.about {
            let name = name.to_uppercase().replace(' ', "_");
            _ = writeln!(text, "PRP {name} '{}'", plain(value));
        }
        let place = Place {
            at: part.at,
            turn: part.turn,
            side: part.side,
        };
        let package = &self.packages[package];
        for (pin, land) in package.pins.iter().enumerate() {
            let at_board = place.point(land.at);
            let (x, y) = (Mm(at_board.x), up(at_board.y));
            let (net, subnet) = self.pins[at][pin];
            let name = word(&land.number, "PIN");
            _ = write!(text, "TOP {pin} {x} {y} {turn} {mirror} ");
            _ = writeln!(text, "{net} {subnet} {name}");
        }
        let code = plain(item.get("Part number"));
        if code.is_empty() {
            return;
        }
        *text += "# BOM DATA\n";
        for (name, value) in [
            ("CPN", bought.as_str()),
            ("PKG", &package.name),
            ("IPN", ""),
            ("DSC", &plain(item.get("Value"))),
            ("VPL_VND", ""),
            ("VPL_MPN", ""),
            ("VND", &plain(item.get("Manufacturer"))),
            // Nobody has looked whether it is good, but it is the one to take.
            ("MPN 0 Y", &code),
        ] {
            let space = if value.is_empty() { "" } else { " " };
            _ = writeln!(text, "{name}{space}{value}");
        }
    }

    /// The places at which each net can be reached to test it.
    pub fn netlist(&self, fab: &Fabrication, links: &Links) -> String {
        let mut text = "H optimize n staggered n\nUNITS=MM\n".to_string();
        let names: Vec<&str> = self.nets.iter().map(|net| net.name.as_str()).collect();
        list(&mut text, "Nets", '$', &names);
        text += "# Points\n";
        let last = fab.layers - 1;
        let is_open = fab.project.board.rules.making.open_vias;
        let mut points: Vec<(usize, String)> = Vec::new();
        for (owner, link) in links {
            let is_via = matches!(owner, Owner::Via(_));
            if !is_via && !matches!(owner, Owner::Land(..)) {
                continue;
            }
            let has = |outer| (link.features.iter()).any(|own| (own.0, own.1) == (false, outer));
            let side = match (has(0), last > 0 && has(last)) {
                (true, true) => 'B',
                (true, false) => 'T',
                (false, true) => 'D',
                (false, false) => continue,
            };
            let net = link.net.map_or(0, |net| net as usize + 1);
            let radius = Mm(link.hole.map_or(NO_HOLE, |width| width / 2));
            let (x, y) = (Mm(link.at.x), up(link.at.y));
            let node = if is_via { 'm' } else { 'e' };
            let mask = if is_via && !is_open { 'c' } else { 'e' };
            let via = if is_via { " v" } else { "" };
            let point =
                format!("{net} {radius} {x} {y} {side} {node} {mask} staggered 0 0 0{via}\n");
            points.push((net, point));
        }
        points.sort_by_key(|(net, _)| *net);
        text.extend(points.into_iter().map(|(_, point)| point));
        text
    }
}

impl Package<'_> {
    /// Writes what it looks like, before it is put anywhere.
    fn write(&self, text: &mut String) {
        let outline = (self.footprint).and_then(|footprint| footprint.keepout.clone());
        let outline = outline.unwrap_or_else(|| {
            let marks = self
                .footprint
                .map(|own| footprint_marks(own, &Place::LIBRARY));
            let area = marks.and_then(|marks| area_of(&marks)).unwrap_or_default();
            // One without anything is a dot that can still be seen.
            let (from, mut to) = (area.from, area.to);
            to.x = to.x.max(from.x + THIN);
            to.y = to.y.max(from.y + THIN);
            Contour::rectangle(from, to)
        });
        let around = Area::around(outline.points()).unwrap_or_default();
        let pitch = pitch_of(&self.pins);
        _ = write!(text, "PKG {} {pitch} ", self.name);
        // What is lowest here is what is highest there.
        let (left, low) = (Mm(around.from.x), up(around.to.y));
        let (right, high) = (Mm(around.to.x), up(around.from.y));
        _ = writeln!(text, "{left} {low} {right} {high}");
        *text += "CT\n";
        ring(text, &outline, true);
        *text += "CE\n";
        let lands = self.footprint.map_or(&[][..], |own| &own.lands);
        for pin in &self.pins {
            let (kind, mount) = match pin.kind {
                LandKind::Thru => ('T', 'T'),
                LandKind::Smd | LandKind::Back => ('S', 'S'),
            };
            let (x, y) = (Mm(pin.at.x), up(pin.at.y));
            let name = word(&pin.number, "PIN");
            _ = writeln!(text, "PIN {name} {kind} {x} {y} 0 E {mount}");
            for land in lands.iter().filter(|land| land.number == pin.number) {
                let blob = land_copper(land, &Place::LIBRARY);
                if is_nothing(&blob) {
                    continue;
                }
                let stamp = Stamp::new(&blob);
                if let Shape::Round(width) = stamp.shape {
                    let (x, y) = (Mm(stamp.at.x), up(stamp.at.y));
                    _ = writeln!(text, "CR {x} {y} {}", Mm(width / 2));
                    continue;
                }
                for island in covered(&blob, Point::default()) {
                    *text += "CT\n";
                    rings(text, &island);
                    *text += "CE\n";
                }
            }
        }
    }
}

/// How far the middles of the two pins are apart that are nearest.
fn pitch_of(pins: &[&Land]) -> Mm {
    let mut places: Vec<(i64, i64)> = pins.iter().map(|pin| (pin.at.x, pin.at.y)).collect();
    places.sort_unstable();
    let mut best = f64::INFINITY;
    for (at, a) in places.iter().enumerate() {
        for b in &places[at + 1..] {
            let (x, y) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
            if x >= best {
                break;
            }
            let far = x.hypot(y);
            if far > 0.0 {
                best = best.min(far);
            }
        }
    }
    Mm(if best.is_finite() {
        best.round() as i64
    } else {
        0
    })
}
