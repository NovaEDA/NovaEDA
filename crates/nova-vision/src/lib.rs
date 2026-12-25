//! The finished board in three dimensions: what it is made of, from where it
//! is looked at, and drawing it.
//!
//! Lengths are in millimeters from the middle of the board: `x` to the right
//! and `y` to the back, as the front is seen, and `z` out of the front.

#![warn(missing_docs)]

mod camera;
mod mesh;
mod model;
mod render;
mod scene;
mod vector;

pub use camera::Camera;
pub use mesh::{Bounds, Corner, Mesh};
pub use model::{Model, ModelError};
pub use render::{Renderer, TooLarge};
pub use scene::{Body, Pose, Scene};
