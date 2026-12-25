//! How much is done for one file, so that a small one cannot keep a computer
//! busy for long.

use std::cell::Cell;

use crate::model::ModelError;

/// The most that is done, which takes some seconds. Real files need a tenth of
/// it at the most.
const MOST: usize = 500_000_000;

/// How much was done.
#[derive(Debug, Default)]
pub(super) struct Work(Cell<usize>);

impl Work {
    /// Is told what is going to be done, and refuses it if that is too much.
    pub(super) fn spend(&self, much: usize) -> Result<(), ModelError> {
        let sum = self.0.get().saturating_add(much);
        self.0.set(sum);
        match sum <= MOST {
            true => Ok(()),
            false => Err(ModelError::TooLarge),
        }
    }
}
