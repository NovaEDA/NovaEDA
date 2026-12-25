//! In what the numbers of a file are measured.

use super::file::{File, Record};

/// How deep units may be made of others.
const DEEPEST: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Units {
    /// What a length is in millimeters.
    pub length: f64,
    /// What an angle is in radians.
    pub angle: f64,
}

impl Units {
    /// Those of a context. What it does not say is in millimeters and radians.
    pub(super) fn read(file: &File, context: Option<u64>) -> Self {
        let mut units = Units {
            length: 1.0,
            angle: 1.0,
        };
        let context = context.and_then(|id| file.record(id).ok());
        let assigned = context.as_ref();
        let assigned = assigned.and_then(|it| it.part("GLOBAL_UNIT_ASSIGNED_CONTEXT"));
        let all = assigned.and_then(|part| part.links(0).ok());
        for id in all.unwrap_or_default() {
            let Ok(unit) = file.record(id) else {
                continue;
            };
            let Some(much) = much(file, &unit, 0) else {
                continue;
            };
            if unit.part("LENGTH_UNIT").is_some() {
                units.length = much * 1000.0;
            } else if unit.part("PLANE_ANGLE_UNIT").is_some() {
                units.angle = much;
            }
        }
        units
    }
}

/// How many meters or radians a unit is.
fn much(file: &File, unit: &Record, depth: usize) -> Option<f64> {
    if let Some(part) = unit.part("SI_UNIT") {
        return prefix(part.values.first()?.word());
    }
    let measure = unit.part("CONVERSION_BASED_UNIT")?.link(1).ok()?;
    let measure = file.record(measure).ok()?;
    let part = measure.parts.iter().find(|part| part.values.len() == 2)?;
    let (number, of) = (part.number(0).ok()?, file.record(part.link(1).ok()?).ok()?);
    let much = (depth < DEEPEST).then(|| much(file, &of, depth + 1))??;
    Some(number * much).filter(|much| *much > 0.0)
}

fn prefix(name: Option<&str>) -> Option<f64> {
    Some(match name {
        None => 1.0,
        Some("KILO") => 1e3,
        Some("HECTO") => 1e2,
        Some("DECA") => 1e1,
        Some("DECI") => 1e-1,
        Some("CENTI") => 1e-2,
        Some("MILLI") => 1e-3,
        Some("MICRO") => 1e-6,
        Some("NANO") => 1e-9,
        Some(_) => return None,
    })
}
