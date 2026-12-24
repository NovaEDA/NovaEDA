//! The states of one thing that is edited, such as a symbol.

/// Something with the named steps that changed it, which can be undone. Each
/// step keeps the whole thing, so it is for small ones.
///
/// # Examples
///
/// ```
/// use nova_core::Steps;
///
/// let mut steps = Steps::new(1);
/// steps.take("Double".into(), 2);
/// assert_eq!((*steps.now(), steps.undo_names().next()), (2, Some("Double")));
/// steps.undo();
/// assert_eq!((*steps.now(), steps.is_changed()), (1, false));
/// ```
#[derive(Debug, Clone)]
pub struct Steps<T> {
    /// The thing before the first step and after every one, each with the name
    /// of the step that led to it.
    states: Vec<(String, T)>,
    /// Which of the states is the current one.
    position: usize,
    /// Which of them was saved, unless it was dropped.
    saved: Option<usize>,
}

impl<T: PartialEq> Steps<T> {
    /// Starts with a thing as it was saved.
    pub fn new(thing: T) -> Self {
        Steps {
            states: vec![(String::new(), thing)],
            position: 0,
            saved: Some(0),
        }
    }

    /// The thing after the steps in effect.
    pub fn now(&self) -> &T {
        &self.states[self.position].1
    }

    /// Takes a step to a changed thing. Those that were undone are dropped.
    /// Returns `false`, and is no step, if nothing is changed.
    pub fn take(&mut self, name: String, changed: T) -> bool {
        if changed == *self.now() {
            return false;
        }
        self.states.truncate(self.position + 1);
        if self.saved.is_some_and(|saved| saved > self.position) {
            self.saved = None;
        }
        self.states.push((name, changed));
        self.position += 1;
        true
    }

    /// Changes the thing in every state, which is not a step but has to be
    /// saved.
    pub fn change_all(&mut self, change: impl FnMut(&mut T)) {
        (self.states.iter_mut().map(|(_, thing)| thing)).for_each(change);
        self.saved = None;
    }

    /// The steps that can be undone, the last one first.
    pub fn undo_names(&self) -> impl Iterator<Item = &str> {
        let done = &self.states[1..=self.position];
        done.iter().rev().map(|(name, _)| name.as_str())
    }

    /// The steps that can be made again, the next one first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        let undone = &self.states[self.position + 1..];
        undone.iter().map(|(name, _)| name.as_str())
    }

    /// The number of steps in effect.
    pub fn position(&self) -> usize {
        self.position
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.position > 0 && self.go_to(self.position - 1)
    }

    /// Takes a step that was taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.go_to(self.position + 1)
    }

    /// Goes to where `position` steps were taken, back or forth. A position
    /// past the last step means the last step. Returns whether that is
    /// somewhere else.
    pub fn go_to(&mut self, position: usize) -> bool {
        let position = position.min(self.states.len() - 1);
        std::mem::replace(&mut self.position, position) != position
    }

    /// Whether the thing differs from the one that was saved.
    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.position)
    }

    /// Records that the thing as it is now was saved.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_saved_is_known_until_it_is_dropped() {
        let mut steps = Steps::new("a");
        assert!(!steps.take("Nothing".into(), "a"));
        assert!(steps.take("B".into(), "b") && steps.take("C".into(), "c"));
        steps.mark_saved();
        assert!(steps.undo() && steps.is_changed());
        assert_eq!(steps.redo_names().collect::<Vec<_>>(), ["C"]);
        assert!(steps.redo() && !steps.is_changed() && !steps.redo());
        assert!(steps.go_to(0) && !steps.undo());
        assert_eq!(steps.redo_names().collect::<Vec<_>>(), ["B", "C"]);
        // The saved one is not there any more.
        steps.take("D".into(), "d");
        assert!(steps.is_changed() && !steps.go_to(9));
        assert_eq!(steps.undo_names().collect::<Vec<_>>(), ["D"]);
    }
}
