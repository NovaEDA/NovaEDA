//! The geometry of copper: what shapes it has, where they meet, and what is
//! left of an area when others are taken from it.

mod blob;
mod cells;
mod clip;
mod grow;
mod tree;

pub(crate) use blob::grown;
pub use blob::{Blob, Gap};
pub use clip::Island;
pub(crate) use clip::common;
#[cfg(test)]
pub(crate) use clip::tests;
pub(crate) use clip::{Clip, doubled_size};
pub(crate) use grow::grow;
pub(crate) use tree::{Tree, touches};
