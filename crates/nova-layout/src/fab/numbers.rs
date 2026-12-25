//! Numbers as the formats write them that have all of a board in one.

use std::fmt::{self, Display};

use super::decimal;

/// A length in millimeters.
pub(super) struct Mm(pub i64);

impl Display for Mm {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&decimal(self.0, 0))
    }
}

/// A length in thousandths of a millimeter.
pub(super) struct Micron(pub i64);

impl Display for Micron {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&decimal(self.0.saturating_mul(1_000), 0))
    }
}

/// An angle in degrees, given in millidegrees.
pub(super) struct Degrees(pub u32);

impl Display for Degrees {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&decimal(i64::from(self.0) * 1_000, 0))
    }
}

/// How far up something is that is so far down.
pub(super) fn up(y: i64) -> Mm {
    Mm(y.saturating_neg())
}
