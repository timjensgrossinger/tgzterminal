//! `agent_ui.auto_continue`: when an agent's turn ends on a temporary API
//! error (overloaded, a server error, a timeout), type `continue` into its
//! pane after a short wait, a few times at most.
//!
//! The decision is pure ([`Tracker::observe`]) so the back-off, the cap and
//! the reset are testable without a window. The caller supplies the gate:
//! `auto_continue`, `enable_control_actions` and trusted evidence for the pane
//! (process or user var, never screen text), the same as Stop and Resume.

use mux::pane::PaneId;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Retries per run of consecutive failures. A turn that fails this often in a
/// row is left for a human.
pub const MAX_ATTEMPTS: u32 = 3;
/// Wait before the first retry; each later one waits twice as long.
const FIRST_BACKOFF: Duration = Duration::from_secs(20);

/// What to do about one pane now.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to do, now or later.
    Nothing,
    /// Come back at this time.
    Wait(Instant),
    /// Type `continue` now. Carries the attempt number, from 1.
    Send(u32),
    /// The cap was just reached: say so once, and send nothing more.
    GiveUp,
}

#[derive(Debug)]
struct Entry {
    /// The failed record being answered.
    error_id: String,
    /// Retries sent in this run of failures.
    attempts: u32,
    due: Instant,
    /// `continue` was sent for `error_id`, or the run was given up.
    done: bool,
    /// The cap was reached; quiet until the run ends.
    gave_up: bool,
}

#[derive(Debug, Default)]
pub struct Tracker {
    by_pane: HashMap<PaneId, Entry>,
}

fn backoff(attempts: u32) -> Duration {
    FIRST_BACKOFF * 2u32.saturating_pow(attempts.min(6))
}

impl Tracker {
    /// Feed what the pane's transcript says now: the id of a retryable
    /// failure it ended on, or `None` when it did not.
    ///
    /// `None` ends the run: the agent got past the error, or a human typed
    /// something. A new failure id after a retry continues the run, so the cap
    /// counts consecutive failures, not one record.
    pub fn observe(&mut self, pane: PaneId, error_id: Option<&str>, now: Instant) -> Step {
        let Some(error_id) = error_id else {
            self.by_pane.remove(&pane);
            return Step::Nothing;
        };
        let entry = self.by_pane.entry(pane).or_insert_with(|| Entry {
            error_id: error_id.to_string(),
            attempts: 0,
            due: now + backoff(0),
            done: false,
            gave_up: false,
        });
        if entry.gave_up {
            return Step::Nothing;
        }
        if entry.error_id != error_id {
            // The retry failed again.
            entry.error_id = error_id.to_string();
            if entry.attempts >= MAX_ATTEMPTS {
                entry.done = true;
                entry.gave_up = true;
                return Step::GiveUp;
            }
            entry.done = false;
            entry.due = now + backoff(entry.attempts);
        }
        if entry.done {
            return Step::Nothing;
        }
        if now < entry.due {
            return Step::Wait(entry.due);
        }
        entry.done = true;
        entry.attempts += 1;
        Step::Send(entry.attempts)
    }

    /// Forget panes that are gone.
    pub fn retain(&mut self, mut keep: impl FnMut(PaneId) -> bool) {
        self.by_pane.retain(|pane, _| keep(*pane));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_then_sends_once_per_failure() {
        let mut t = Tracker::default();
        let start = Instant::now();
        assert_eq!(
            t.observe(1, Some("e1"), start),
            Step::Wait(start + backoff(0))
        );
        assert_eq!(
            t.observe(1, Some("e1"), start + Duration::from_secs(5)),
            Step::Wait(start + backoff(0))
        );
        let due = start + backoff(0);
        assert_eq!(t.observe(1, Some("e1"), due), Step::Send(1));
        // The same record is never answered twice.
        assert_eq!(t.observe(1, Some("e1"), due + backoff(3)), Step::Nothing);
    }

    #[test]
    fn consecutive_failures_back_off_and_stop_at_the_cap() {
        let mut t = Tracker::default();
        let mut now = Instant::now();
        let mut sent = 0;
        for i in 0..10 {
            let id = format!("e{i}");
            match t.observe(7, Some(&id), now) {
                Step::Wait(due) => {
                    now = due;
                    assert_eq!(t.observe(7, Some(&id), now), Step::Send(sent + 1));
                    sent += 1;
                }
                Step::GiveUp => break,
                other => panic!("unexpected {:?}", other),
            }
        }
        assert_eq!(sent, MAX_ATTEMPTS);
        // Given up: quiet from now on, for this run.
        assert_eq!(t.observe(7, Some("later"), now), Step::Nothing);
    }

    #[test]
    fn a_turn_that_moves_on_resets_the_count() {
        let mut t = Tracker::default();
        let now = Instant::now();
        t.observe(2, Some("e1"), now);
        assert_eq!(t.observe(2, Some("e1"), now + backoff(0)), Step::Send(1));
        assert_eq!(t.observe(2, None, now + backoff(1)), Step::Nothing);
        let later = now + backoff(4);
        assert_eq!(
            t.observe(2, Some("e9"), later),
            Step::Wait(later + backoff(0))
        );
    }

    #[test]
    fn panes_are_independent_and_pruned() {
        let mut t = Tracker::default();
        let now = Instant::now();
        t.observe(1, Some("a"), now);
        t.observe(2, Some("b"), now);
        t.retain(|pane| pane == 2);
        assert_eq!(
            t.observe(1, Some("a"), now + backoff(0)),
            Step::Wait(now + backoff(0) + backoff(0))
        );
    }
}
