//! Only a successful master-password check starts a session. No key is persisted.
use std::time::{Duration, Instant};

pub(super) struct Session {
    since: u64,
    high: u64,
    timer: Instant,
    pub hours: u64,
}

impl Session {
    pub fn new(now: u64) -> Self {
        Self { since: now, high: now, timer: Instant::now(), hours: 0 }
    }

    pub fn end(&self) -> u64 {
        self.since.saturating_add(self.hours * 3600)
    }

    pub fn remaining(&mut self, now: u64) -> Duration {
        self.check(now, self.timer.elapsed())
    }

    fn check(&mut self, now: u64, elapsed: Duration) -> Duration {
        if now < self.high || !matches!(self.hours, 4 | 12 | 24 | 168) {
            return Duration::ZERO;
        }
        self.high = now;
        Duration::from_secs(self.hours * 3600).saturating_sub(elapsed.max(Duration::from_secs(now - self.since)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_deadlines() {
        for hours in [4, 12, 24, 168] {
            let mut session = Session::new(700);
            session.hours = hours;
            let end = 700 + hours * 3600;
            assert_eq!(session.check(end - 1, Duration::ZERO), Duration::from_secs(1));
            assert!(session.check(end, Duration::ZERO).is_zero());
            assert!(session.check(end + 1, Duration::ZERO).is_zero());
        }
    }

    #[test]
    fn clock_changes_and_invalid_choices() {
        let mut session = Session::new(700);
        session.hours = 168;
        assert!(session.check(900, Duration::from_secs(604800)).is_zero());
        assert!(session.check(899, Duration::ZERO).is_zero());
        session.hours = 169;
        assert!(session.check(950, Duration::ZERO).is_zero());
    }
}
