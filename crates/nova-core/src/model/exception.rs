//! What a check finds and somebody says is fine, and how bad it is to be
//! against a rule.

use std::collections::{BTreeMap, BTreeSet};

use crate::Id;

/// How bad something is that a check finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// The design cannot be made, or does not work.
    Error,
    /// It may be meant like that.
    Warning,
}

/// How bad it is to be against some rules in this design, by the names of the
/// rules. `None` is for a rule that is not to be looked at. The others are as
/// bad as they are in every design.
pub type Levels = BTreeMap<String, Option<Level>>;

/// Something that a check finds and that is fine as it is.
///
/// It is for one finding only. If that says something else some day, for
/// example because a gap got even smaller, it has to be looked at again. See
/// [`Review`](crate::Review).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exception {
    /// The name of the rule, such as `loose-end`.
    pub rule: String,
    /// The objects that the finding is about.
    pub about: BTreeSet<Id>,
    /// What the finding says. In the place of the reference of one of these
    /// objects there is its number in their order, such as `{1}`, so that the
    /// parts can be numbered anew.
    pub says: String,
    /// Why it is fine. It may be empty.
    pub note: String,
}
