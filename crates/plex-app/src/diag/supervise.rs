//! Restarting a long-lived thread's body after it panics.
//!
//! The app's one worker thread answers every command the window sends. If it
//! died, every later command would vanish and the window would wait forever.
//! [`supervise`] runs the body under `catch_unwind`, reports each panic, and
//! runs it again while [`RestartBudget`] allows; a body that keeps panicking
//! is given up on, so a bug that fires on every start does not spin.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

/// At most `max` restarts within any `window`.
#[derive(Debug)]
pub struct RestartBudget {
    max: usize,
    window: Duration,
    recent: VecDeque<Instant>,
}

impl RestartBudget {
    /// A budget of `max` restarts per `window`.
    #[must_use]
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            max,
            window,
            recent: VecDeque::new(),
        }
    }

    /// Record a failure at `now`; true when another restart is allowed.
    pub fn allow(&mut self, now: Instant) -> bool {
        while self
            .recent
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) > self.window)
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= self.max {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

/// How a supervised body ended for good.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The body returned on its own (its input closed).
    Returned,
    /// It panicked more often than the budget allows.
    GaveUp,
}

/// Run `body` until it returns, restarting it after a panic while `budget`
/// allows. `on_panic` hears the panic message and whether a restart follows
/// (the panic hook has already logged the backtrace).
pub fn supervise(
    budget: &mut RestartBudget,
    mut body: impl FnMut(),
    mut on_panic: impl FnMut(&str, bool),
) -> Ended {
    loop {
        // The body's state is rebuilt from scratch on a restart, so nothing it
        // half-updated is observed again.
        match catch_unwind(AssertUnwindSafe(&mut body)) {
            Ok(()) => return Ended::Returned,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "(no message)".to_owned());
                let again = budget.allow(Instant::now());
                on_panic(&message, again);
                if !again {
                    return Ended::GaveUp;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_refuses_a_burst_and_recovers_after_the_window() {
        let mut budget = RestartBudget::new(2, Duration::from_secs(60));
        let t0 = Instant::now();
        assert!(budget.allow(t0));
        assert!(budget.allow(t0 + Duration::from_secs(1)));
        assert!(!budget.allow(t0 + Duration::from_secs(2)));
        assert!(budget.allow(t0 + Duration::from_secs(62)));
    }

    #[test]
    fn a_panicking_body_is_restarted_then_returns() {
        let mut runs = 0;
        let mut heard = Vec::new();
        let mut budget = RestartBudget::new(3, Duration::from_secs(60));
        let ended = supervise(
            &mut budget,
            || {
                runs += 1;
                assert!(runs > 2, "boom {runs}");
            },
            |message, again| heard.push((message.to_owned(), again)),
        );
        assert_eq!(ended, Ended::Returned);
        assert_eq!(runs, 3);
        assert_eq!(heard.len(), 2);
        assert!(heard.iter().all(|(m, again)| m.contains("boom") && *again));
    }

    #[test]
    fn a_body_that_always_panics_is_given_up_on() {
        let mut budget = RestartBudget::new(2, Duration::from_secs(60));
        let mut last = None;
        let ended = supervise(
            &mut budget,
            || panic!("always"),
            |_, again| last = Some(again),
        );
        assert_eq!(ended, Ended::GaveUp);
        assert_eq!(last, Some(false));
    }
}
