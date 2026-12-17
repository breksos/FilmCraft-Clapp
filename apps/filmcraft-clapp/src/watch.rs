//! Telling the human's edits from the agent's, so only the human's signal.
//!
//! The app polls the project's `revision`. A revision that moved while no agent call was in
//! flight, and has then held still for [`QUIET`], is a human edit: one `changed` signal, not
//! one per keystroke. Every agent call re-reads the revision when it finishes and takes it as
//! the new baseline, so an agent never hears about its own writes. The cost: a human edit made
//! during an agent call is folded into that call and not signalled.

use std::time::{Duration, Instant};

/// How long the revision must hold still before an edit is reported.
pub const QUIET: Duration = Duration::from_secs(3);

/// What one poll saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub revision: u64,
    pub name: String,
    pub path: Option<String>,
    pub dirty: bool,
}

#[derive(Default)]
pub struct Watch {
    baseline: Option<u64>,
    in_flight: u32,
    /// When the revision last moved away from the baseline.
    moved_at: Option<Instant>,
    last: Option<u64>,
}

impl Watch {
    /// An agent call is starting: nothing it changes may signal.
    pub fn agent_started(&mut self) {
        self.in_flight += 1;
    }

    /// An agent call ended. `revision` is the project's revision read after it, when readable.
    pub fn agent_finished(&mut self, revision: Option<u64>) {
        self.in_flight = self.in_flight.saturating_sub(1);
        if let Some(r) = revision {
            self.baseline = Some(r);
            self.moved_at = None;
            self.last = Some(r);
        }
    }

    /// One poll. Returns the edit to report, once the human has stopped editing.
    pub fn observe(&mut self, seen: &Seen, now: Instant) -> Option<Seen> {
        if self.in_flight > 0 {
            return None;
        }
        let Some(base) = self.baseline else {
            self.baseline = Some(seen.revision);
            self.last = Some(seen.revision);
            return None;
        };
        if self.last != Some(seen.revision) {
            self.last = Some(seen.revision);
            self.moved_at = (seen.revision != base).then_some(now);
            return None;
        }
        match self.moved_at {
            Some(at) if now.duration_since(at) >= QUIET => {
                self.baseline = Some(seen.revision);
                self.moved_at = None;
                Some(seen.clone())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(revision: u64) -> Seen {
        Seen { revision, name: "Untitled".into(), path: None, dirty: true }
    }

    #[test]
    fn a_human_edit_signals_once_it_settles() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        assert_eq!(w.observe(&seen(1), t0), None, "the first poll is the baseline");
        assert_eq!(w.observe(&seen(2), t0), None, "an edit in progress");
        assert_eq!(w.observe(&seen(4), t0 + QUIET), None, "still editing: the clock restarts");
        assert_eq!(w.observe(&seen(4), t0 + QUIET + Duration::from_secs(1)), None);
        assert!(w.observe(&seen(4), t0 + QUIET * 2).is_some(), "quiet: report it");
        assert_eq!(w.observe(&seen(4), t0 + QUIET * 4), None, "and only once");
    }

    #[test]
    fn an_agents_own_write_never_signals() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        w.observe(&seen(1), t0);
        w.agent_started();
        assert_eq!(w.observe(&seen(2), t0), None, "mid-call");
        w.agent_finished(Some(3));
        for s in 0..10 {
            assert_eq!(w.observe(&seen(3), t0 + Duration::from_secs(s)), None);
        }
    }

    #[test]
    fn an_edit_undone_before_it_settles_is_not_news() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        w.observe(&seen(5), t0);
        w.observe(&seen(6), t0);
        w.observe(&seen(5), t0 + Duration::from_secs(1));
        assert_eq!(w.observe(&seen(5), t0 + QUIET * 3), None);
    }
}
