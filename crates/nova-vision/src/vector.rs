//! Calculating with places and directions.

pub(crate) type Vector = [f32; 3];

pub(crate) fn plus(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|at| a[at] + b[at])
}

pub(crate) fn minus(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|at| a[at] - b[at])
}

pub(crate) fn times(a: Vector, by: f32) -> Vector {
    a.map(|part| part * by)
}

pub(crate) fn dot(a: Vector, b: Vector) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(crate) fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The same direction with the length 1, or straight up for one without a
/// length.
pub(crate) fn unit(a: Vector) -> Vector {
    let length = dot(a, a).sqrt();
    match length > 0.0 && length.is_finite() {
        true => times(a, 1.0 / length),
        false => [0.0, 0.0, 1.0],
    }
}
