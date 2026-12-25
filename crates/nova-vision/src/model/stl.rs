//! STL files: only triangles.

use super::{ModelError, PLAIN, add};
use crate::Mesh;

/// How long the head of a file of numbers is, with the count after it.
const HEAD: usize = 84;

/// How long a triangle is in it: the way it faces, its corners and two bytes
/// that mean nothing.
const TRIANGLE: usize = 50;

pub(super) fn read(bytes: &[u8]) -> Result<Mesh, ModelError> {
    match count(bytes) {
        // Files of numbers can begin with `solid` too.
        Some(count) if (bytes.len() - HEAD) / TRIANGLE >= count => numbers(&bytes[HEAD..], count),
        _ if bytes.trim_ascii_start().starts_with(b"solid") => text(bytes),
        _ => Err(ModelError::Broken("the file ends too soon".to_string())),
    }
}

/// How many triangles there are if it is a file of numbers.
fn count(bytes: &[u8]) -> Option<usize> {
    let count = bytes.get(HEAD - 4..HEAD)?;
    usize::try_from(u32::from_le_bytes(count.try_into().ok()?)).ok()
}

fn numbers(bytes: &[u8], count: usize) -> Result<Mesh, ModelError> {
    let mut mesh = Mesh::default();
    for triangle in bytes.as_chunks::<TRIANGLE>().0.iter().take(count) {
        let number = |at: usize| {
            let at = 12 + at * 4;
            let bytes = [0, 1, 2, 3].map(|byte| triangle[at + byte]);
            f32::from_le_bytes(bytes)
        };
        let corner = |at: usize| [0, 1, 2].map(|axis| number(at * 3 + axis));
        add(&mut mesh, [0, 1, 2].map(corner), PLAIN)?;
    }
    Ok(mesh)
}

fn text(bytes: &[u8]) -> Result<Mesh, ModelError> {
    let text = String::from_utf8_lossy(bytes);
    let mut mesh = Mesh::default();
    let mut corners = Vec::new();
    let mut words = text.split_ascii_whitespace();
    while let Some(word) = words.next() {
        match word {
            "vertex" => {
                let mut number = || words.next()?.parse::<f32>().ok();
                let place = number().zip(number()).zip(number());
                let ((x, y), z) = place.ok_or_else(|| {
                    ModelError::Broken("`vertex` without three numbers".to_string())
                })?;
                corners.push([x, y, z]);
            }
            "endloop" => {
                let places = std::mem::take(&mut corners).try_into();
                let places = places.map_err(|_| {
                    ModelError::Broken("a facet that is not a triangle".to_string())
                })?;
                add(&mut mesh, places, PLAIN)?;
            }
            _ => {}
        }
    }
    Ok(mesh)
}
