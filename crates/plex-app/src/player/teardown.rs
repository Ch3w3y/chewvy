//! Background destruction of finished mpv cores, with a bounded wait.
//!
//! `mpv_destroy` can block for seconds on a stalled stream, so it runs off the
//! UI thread. The handles are kept rather than detached: a new item waits
//! (briefly) for the old core to be gone before opening its own, and app exit
//! waits so the process does not end in the middle of libmpv's shutdown.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// One core being destroyed on its own thread.
pub(super) struct Teardown {
    /// `None` when no thread could be started and the work ran inline.
    thread: Option<JoinHandle<()>>,
    /// Disconnects when the work has finished (or panicked): the sender is
    /// dropped as the thread's closure ends.
    done: Receiver<()>,
}

impl Teardown {
    /// Run `work` on an `mpv-teardown` thread.
    pub(super) fn spawn(work: impl FnOnce() + Send + 'static) -> Self {
        let (tx, done) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("mpv-teardown".to_owned())
            .spawn(move || {
                work();
                drop(tx);
            });
        match thread {
            Ok(handle) => Self {
                thread: Some(handle),
                done,
            },
            Err(err) => {
                // `spawn` drops the closure - and the core inside it - itself
                // when no thread could be created, so that destroy already ran.
                log::debug!("mpv core destroyed on this thread instead: {err}");
                Self { thread: None, done }
            }
        }
    }

    /// Wait until `deadline` for the work to finish; `true` once it has.
    fn wait_until(&mut self, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(Instant::now());
        match self.done.recv_timeout(left) {
            Err(RecvTimeoutError::Timeout) => false,
            // Nothing is ever sent: a disconnect is the only "finished".
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(thread) = self.thread.take() {
                    if thread.join().is_err() {
                        log::warn!("mpv teardown thread panicked");
                    }
                }
                true
            }
        }
    }
}

/// Every core still being destroyed.
#[derive(Default)]
pub(super) struct Teardowns {
    pending: Vec<Teardown>,
}

impl Teardowns {
    /// None pending.
    pub(super) const fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    /// Track one more teardown.
    pub(super) fn push(&mut self, teardown: Teardown) {
        self.pending.push(teardown);
    }

    /// Wait up to `budget` in total for the pending teardowns; returns how many
    /// are still running. Those stay tracked for the next wait.
    pub(super) fn wait(&mut self, budget: Duration) -> usize {
        let deadline = Instant::now() + budget;
        self.pending.retain_mut(|t| !t.wait_until(deadline));
        self.pending.len()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Barrier};

    #[test]
    fn a_quick_teardown_is_waited_for_and_joined() {
        let ran = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&ran);
        let mut all = Teardowns::default();
        all.push(Teardown::spawn(move || flag.store(true, Ordering::SeqCst)));
        assert_eq!(all.wait(Duration::from_secs(5)), 0);
        assert!(
            ran.load(Ordering::SeqCst),
            "the work finished before wait returned"
        );
        assert_eq!(all.wait(Duration::ZERO), 0, "nothing left to wait for");
    }

    /// A core stuck in `mpv_destroy` costs the caller the budget, not more,
    /// and is still waited for the next time.
    #[test]
    fn a_stuck_teardown_costs_only_the_budget_and_stays_tracked() {
        let release = Arc::new(Barrier::new(2));
        let held = Arc::clone(&release);
        let mut all = Teardowns::default();
        all.push(Teardown::spawn(move || {
            held.wait();
        }));
        let started = Instant::now();
        assert_eq!(all.wait(Duration::from_millis(50)), 1);
        assert!(started.elapsed() < Duration::from_secs(5));
        release.wait();
        assert_eq!(all.wait(Duration::from_secs(5)), 0);
    }

    #[test]
    fn a_panicking_teardown_counts_as_finished() {
        let mut all = Teardowns::default();
        all.push(Teardown::spawn(|| panic!("destroy failed")));
        assert_eq!(all.wait(Duration::from_secs(5)), 0);
    }
}
