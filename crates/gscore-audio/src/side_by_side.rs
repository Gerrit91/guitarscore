//! Runs independent renders (the stems of a song) on several cores at once.

use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Cores left free, so the window and playback stay smooth meanwhile.
const CORES_LEFT: usize = 2;

/// Runs `job` for each number below `jobs`, as many at once as there are cores to spare,
/// starting them in order (put the longest first). After a failure no further job starts;
/// the first failure is returned once the running ones have ended.
pub fn side_by_side<E: Send>(
    jobs: usize,
    job: impl Fn(usize) -> Result<(), E> + Sync,
) -> Result<(), E> {
    let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
    let workers = cores.saturating_sub(CORES_LEFT).clamp(1, jobs.max(1));
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let failure = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= jobs {
                        break;
                    }
                    if let Err(error) = job(index) {
                        stop.store(true, Ordering::Relaxed);
                        failure
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .get_or_insert(error);
                    }
                }
            });
        }
    });
    failure
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_runs_once_and_a_failure_starts_no_more() {
        let runs: Vec<AtomicUsize> = (0..40).map(|_| AtomicUsize::new(0)).collect();
        let done: Result<(), ()> = side_by_side(runs.len(), |index| {
            runs[index].fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        assert_eq!(done, Ok(()));
        assert!(runs.iter().all(|run| run.load(Ordering::Relaxed) == 1));
        assert_eq!(side_by_side(0, |_| Err("none runs")), Ok(()));

        let started = AtomicUsize::new(0);
        let failed = side_by_side(100_000, |_| {
            started.fetch_add(1, Ordering::Relaxed);
            Err("full disk")
        });
        assert_eq!(failed, Err("full disk"));
        assert!(started.load(Ordering::Relaxed) < 100_000);
    }
}
