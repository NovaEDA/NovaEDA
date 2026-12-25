//! Calculating with places and directions.

use std::ops::{Add, Mul, Sub};

pub(crate) type Vector = [f32; 3];

pub(crate) fn plus<T: Copy + Add<Output = T>>(a: [T; 3], b: [T; 3]) -> [T; 3] {
    std::array::from_fn(|at| a[at] + b[at])
}

pub(crate) fn minus<T: Copy + Sub<Output = T>>(a: [T; 3], b: [T; 3]) -> [T; 3] {
    std::array::from_fn(|at| a[at] - b[at])
}

pub(crate) fn times<T: Copy + Mul<Output = T>>(a: [T; 3], by: T) -> [T; 3] {
    a.map(|part| part * by)
}

pub(crate) fn dot<T: Copy + Add<Output = T> + Mul<Output = T>>(a: [T; 3], b: [T; 3]) -> T {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross<T: Copy + Sub<Output = T> + Mul<Output = T>>(a: [T; 3], b: [T; 3]) -> [T; 3] {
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
