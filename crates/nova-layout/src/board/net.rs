//! Nets and pads of a board: what is where, and one net shown apart from the
//! others.

use nova_core::{Area, Id, Land, Part, Point, Project};

use super::BoardEditor;
use crate::{Copper, Fill, Owner, Place, land as land_copper};

impl BoardEditor {
    /// The net of the copper within `reach` of a point, or of the zone there.
    pub fn net_at(&self, project: &Project, point: Point, reach: i64) -> Option<String> {
        self.via_at(project, point, reach).1
    }

    /// Shows a net apart from the others, or all alike again.
    pub fn set_highlight(&mut self, net: Option<String>) {
        self.highlight = net;
    }

    /// The net that is shown apart from the others.
    pub fn highlight(&self) -> Option<&str> {
        self.highlight.as_deref()
    }

    /// The copper of the net that is highlighted, without that of zones, and
    /// the fills of its zones. There is none if the board does not have it.
    pub fn highlighted(&self) -> Option<(Vec<&Copper>, Vec<&Fill>)> {
        let scene = self.scene();
        let net = Some(scene.metal.net(self.highlight()?)?);
        let copper = scene.metal.copper.iter().filter(|copper| copper.net == net);
        let fills = scene.fills.iter().filter(|fill| fill.net == net);
        Some((copper.collect(), fills.collect()))
    }

    /// The part that has a pad within `reach` of a point, and the number of
    /// the pad.
    pub fn pad_at(&self, project: &Project, point: Point, reach: i64) -> Option<(Id, String)> {
        let metal = &self.scene().metal;
        let here = Area {
            from: point,
            to: point,
        };
        let near = metal.copper_near(&here, reach).into_iter();
        let near = near.filter_map(|number| {
            let copper = &metal.copper[number];
            let Owner::Land(part, land) = copper.owner else {
                return None;
            };
            let away = copper.blob.distance(point);
            // Of two on different sides, the one on the layer worked on.
            let is_there = copper.layers.has(metal.layer_number(self.layer()));
            (away <= reach as f64).then_some((away, !is_there, part, land))
        });
        let (.., part, land) = near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        let number = &lands(project, part)?.1.get(land)?.number;
        Some((part, number.clone()))
    }

    /// The rectangle around the pads of a part that have this number.
    pub fn pad_area(&self, project: &Project, part: Id, number: &str) -> Option<Area> {
        let (part, lands) = lands(project, part)?;
        let place = Place::from(part);
        let pads = lands.iter().filter(|land| land.number == number);
        let areas = pads.map(|land| land_copper(land, &place).area());
        Area::around(areas.flat_map(|area| [area.from, area.to]))
    }
}

/// A part and the lands of its footprint.
pub(super) fn lands(project: &Project, part: Id) -> Option<(&Part, &[Land])> {
    let part = project.board.parts.get(&part)?;
    let footprint = project.libraries.footprint(part.footprint.as_deref()?)?;
    Some((part, &footprint.lands))
}
