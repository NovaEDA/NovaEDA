//! Doing independent work on several processors.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{panic, thread};

/// Applies `f` to every item, on at most `most` threads at once, and returns
/// the results in the order of `items`.
///
/// Starting a thread takes time, so give a small `most` for little work. Below
/// 2, everything is done on the calling thread.
///
/// # Examples
///
/// ```
/// use nova_core::parallel;
///
/// let squares = parallel::map(&[1, 2, 3], usize::MAX, |number| number * number);
/// assert_eq!(squares, [1, 4, 9]);
/// ```
pub fn map<T: Sync, R: Send>(items: &[T], most: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let most = most.min(items.len());
    if most < 2 {
        return items.iter().map(f).collect();
    }
    let workers = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(most);
    let next = AtomicUsize::new(0);
    // Each worker takes the next item that no other has taken, so that one
    // large item does not hold up the rest.
    let work = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };
            done.push((index, f(item)));
        }
    };
    let mut done = thread::scope(|scope| {
        // This thread is one of the workers. A thread that cannot be started
        // is done without.
        let others: Vec<_> = (1..workers)
            .filter_map(|_| thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        let mut done = work();
        for other in others {
            match other.join() {
                Ok(theirs) => done.extend(theirs),
                Err(panic) => panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}
