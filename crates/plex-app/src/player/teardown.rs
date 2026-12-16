//! Background destruction of finished mpv cores, with a bounded wait.
//!
//! `mpv_destroy` can block for seconds on a stalled stream, so it runs off the
//! UI thread. The handles are kept rather than detached: a new item waits
//! (briefly) for the old core to be gone before opening its own, and app exit
//! waits so the process does not end in the middle of libmpv's shutdown.
//!
//! The new item's wait never blocks the UI thread: it sits in a [`StartQueue`]
//! that the frame loop polls, and opens on the first frame that finds the old
//! cores gone or the wait's budget spent.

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

    /// How many are still running, without waiting; finished ones are joined
    /// and forgotten.
    pub(super) fn poll(&mut self) -> usize {
        self.wait(Duration::ZERO)
    }
}

/// One start held back while an earlier core is still being destroyed.
///
/// Two cores at once double the decoder, audio-device and VRAM load and can
/// fight over the audio device, so a new item waits for the old core - but
/// only up to a budget, and never on the UI thread: the frame loop asks
/// [`StartQueue::take_ready`] each frame and the window keeps drawing its
/// loading screen meanwhile.
pub(super) struct StartQueue<T> {
    held: Option<(T, Instant)>,
}

impl<T> StartQueue<T> {
    /// Nothing held.
    pub(super) const fn new() -> Self {
        Self { held: None }
    }

    /// Hold `item`, queued at `now`. Only the newest start is wanted: one held
    /// already is handed back, never opened.
    pub(super) fn hold(&mut self, item: T, now: Instant) -> Option<T> {
        self.held.replace((item, now)).map(|(old, _)| old)
    }

    /// Drop what is held (the user stopped before it opened).
    pub(super) fn clear(&mut self) -> Option<T> {
        self.held.take().map(|(item, _)| item)
    }

    /// The held item, if any.
    pub(super) fn peek(&self) -> Option<&T> {
        self.held.as_ref().map(|(item, _)| item)
    }

    /// The held item once it may open: no earlier core is still `pending`, or
    /// it has waited `budget` since it was queued (a core stuck on a dead
    /// stream is then left to finish on its own). The flag says whether the
    /// budget ran out with cores still pending, which is worth a log line.
    pub(super) fn take_ready(
        &mut self,
        pending: usize,
        now: Instant,
        budget: Duration,
    ) -> Option<(T, bool)> {
        let (_, since) = self.held.as_ref()?;
        let waited_out = now.saturating_duration_since(*since) >= budget;
        if pending > 0 && !waited_out {
            return None;
        }
        self.held.take().map(|(item, _)| (item, pending > 0))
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
    fn polling_never_waits_and_forgets_finished_teardowns() {
        let release = Arc::new(Barrier::new(2));
        let held = Arc::clone(&release);
        let mut all = Teardowns::default();
        all.push(Teardown::spawn(move || {
            held.wait();
        }));
        let started = Instant::now();
        assert_eq!(all.poll(), 1);
        assert!(started.elapsed() < Duration::from_secs(1));
        release.wait();
        assert_eq!(all.wait(Duration::from_secs(5)), 0);
        assert_eq!(all.poll(), 0);
    }

    const BUDGET: Duration = Duration::from_secs(2);

    #[test]
    fn a_start_with_no_core_pending_opens_at_once() {
        let now = Instant::now();
        let mut queue = StartQueue::new();
        assert!(queue.hold(1, now).is_none());
        assert_eq!(queue.take_ready(0, now, BUDGET), Some((1, false)));
        assert!(queue.peek().is_none(), "taken once");
        assert_eq!(queue.take_ready(0, now, BUDGET), None);
    }

    #[test]
    fn a_start_waits_for_the_old_core_then_opens_when_it_is_gone() {
        let now = Instant::now();
        let mut queue = StartQueue::new();
        queue.hold(1, now);
        let later = now + Duration::from_millis(300);
        assert_eq!(queue.take_ready(1, later, BUDGET), None);
        assert_eq!(queue.peek(), Some(&1), "still held for the next frame");
        assert_eq!(queue.take_ready(0, later, BUDGET), Some((1, false)));
    }

    #[test]
    fn a_stuck_core_holds_the_start_back_only_for_the_budget() {
        let now = Instant::now();
        let mut queue = StartQueue::new();
        queue.hold(1, now);
        let almost = now + BUDGET - Duration::from_millis(1);
        assert_eq!(queue.take_ready(1, almost, BUDGET), None);
        assert_eq!(queue.take_ready(1, now + BUDGET, BUDGET), Some((1, true)));
    }

    #[test]
    fn only_the_newest_start_is_kept_and_its_wait_starts_again() {
        let now = Instant::now();
        let mut queue = StartQueue::new();
        queue.hold(1, now);
        let later = now + Duration::from_millis(1500);
        assert_eq!(
            queue.hold(2, later),
            Some(1),
            "the older start is handed back"
        );
        assert_eq!(queue.take_ready(1, now + BUDGET, BUDGET), None);
        assert_eq!(queue.take_ready(1, later + BUDGET, BUDGET), Some((2, true)));
    }

    #[test]
    fn a_cleared_start_never_opens() {
        let now = Instant::now();
        let mut queue = StartQueue::new();
        queue.hold(1, now);
        assert_eq!(queue.clear(), Some(1));
        assert_eq!(queue.take_ready(0, now + BUDGET, BUDGET), None);
    }

    #[test]
    fn a_panicking_teardown_counts_as_finished() {
        let mut all = Teardowns::default();
        all.push(Teardown::spawn(|| panic!("destroy failed")));
        assert_eq!(all.wait(Duration::from_secs(5)), 0);
    }
}
