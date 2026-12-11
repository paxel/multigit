//! Decides when the periodic status refresh and background fetch are due,
//! and whether the hourly cap on fetches lets the automatic one run.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The window the fetch cap counts in.
pub const CAP_WINDOW: Duration = Duration::from_secs(3600);

/// Seconds between status refreshes of all cards.
pub const STATUS_INTERVAL: Duration = Duration::from_secs(10);

/// Timer state of the two periodic jobs. Both are due right at start.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    last_status: Option<Instant>,
    last_fetch: Option<Instant>,
}

/// What to start on this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Nothing,
    Status,
    /// Fetch (which also refreshes status).
    Fetch,
}

impl Schedule {
    /// Check the timers at `now`; a due job resets its timer. A due fetch also
    /// counts as a status refresh.
    pub fn tick(&mut self, now: Instant, fetch_interval: Duration) -> Due {
        let elapsed = |last: Option<Instant>, every: Duration| {
            last.is_none_or(|t| now.saturating_duration_since(t) >= every)
        };
        if elapsed(self.last_fetch, fetch_interval) {
            self.last_fetch = Some(now);
            self.last_status = Some(now);
            Due::Fetch
        } else if elapsed(self.last_status, STATUS_INTERVAL) {
            self.last_status = Some(now);
            Due::Status
        } else {
            Due::Nothing
        }
    }

    /// Time until the next job is due, for scheduling a repaint.
    pub fn until_next(&self, now: Instant, fetch_interval: Duration) -> Duration {
        let left = |last: Option<Instant>, every: Duration| {
            last.map_or(Duration::ZERO, |t| {
                every.saturating_sub(now.saturating_duration_since(t))
            })
        };
        left(self.last_status, STATUS_INTERVAL).min(left(self.last_fetch, fetch_interval))
    }
}

/// The fetches of the last hour, summed over all repositories, and the
/// pause of the automatic fetch when they reached the cap.
#[derive(Debug, Clone, Default)]
pub struct FetchCap {
    /// When each fetch of the last hour started, oldest first.
    fetches: VecDeque<Instant>,
    paused_until: Option<Instant>,
}

/// Whether an automatic fetch may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    Fetch,
    /// The automatic fetch pauses.
    Paused,
    /// The cap is reached: the pause starts now.
    PauseStarts,
}

impl FetchCap {
    /// Whether an automatic fetch may run at `now`, with at most `cap`
    /// fetches an hour. When the cap is reached the automatic fetch
    /// pauses for `pause`.
    pub fn admit(&mut self, now: Instant, cap: usize, pause: Duration) -> Admit {
        self.forget(now);
        if self.paused_left(now).is_some() {
            Admit::Paused
        } else if self.fetches.len() >= cap {
            self.paused_until = Some(now.checked_add(pause).unwrap_or(now));
            Admit::PauseStarts
        } else {
            Admit::Fetch
        }
    }

    /// Count `n` fetches started at `now`, the user's as well as the
    /// automatic ones. Returns whether they reach the cap and start the
    /// pause.
    pub fn count(&mut self, now: Instant, n: usize, cap: usize, pause: Duration) -> bool {
        self.forget(now);
        self.fetches.extend(std::iter::repeat_n(now, n));
        let starts = n > 0 && self.fetches.len() >= cap && self.paused_left(now).is_none();
        if starts {
            self.paused_until = Some(now.checked_add(pause).unwrap_or(now));
        }
        starts
    }

    /// How long the pause still lasts at `now`; `None` without one.
    pub fn paused_left(&self, now: Instant) -> Option<Duration> {
        self.paused_until
            .filter(|until| *until > now)
            .map(|until| until.saturating_duration_since(now))
    }

    /// Drop the fetches older than an hour.
    fn forget(&mut self, now: Instant) {
        while self
            .fetches
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= CAP_WINDOW)
        {
            self.fetches.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_first_then_status_every_ten_seconds() {
        let mut s = Schedule::default();
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        assert_eq!(s.tick(t0, minute), Due::Fetch);
        assert_eq!(s.tick(t0 + Duration::from_secs(5), minute), Due::Nothing);
        assert_eq!(s.tick(t0 + Duration::from_secs(10), minute), Due::Status);
        assert_eq!(s.tick(t0 + Duration::from_secs(15), minute), Due::Nothing);
        assert_eq!(s.tick(t0 + Duration::from_secs(20), minute), Due::Status);
        assert_eq!(s.tick(t0 + Duration::from_secs(60), minute), Due::Fetch);
        assert_eq!(s.tick(t0 + Duration::from_secs(65), minute), Due::Nothing);
        assert_eq!(s.tick(t0 + Duration::from_secs(70), minute), Due::Status);
    }

    #[test]
    fn until_next() {
        let mut s = Schedule::default();
        let t0 = Instant::now();
        let minute = Duration::from_secs(60);
        assert_eq!(s.until_next(t0, minute), Duration::ZERO);
        s.tick(t0, minute);
        assert_eq!(
            s.until_next(t0 + Duration::from_secs(3), minute),
            Duration::from_secs(7)
        );
    }

    #[test]
    fn the_cap_pauses_the_automatic_fetch_until_the_hour_has_room() {
        let mut cap = FetchCap::default();
        let t0 = Instant::now();
        let pause = Duration::from_secs(15 * 60);
        let at = |mins: u64| t0 + Duration::from_secs(mins * 60);
        assert_eq!(cap.admit(t0, 3, pause), Admit::Fetch);
        assert!(!cap.count(t0, 2, 3, pause));
        assert_eq!(cap.paused_left(t0), None);
        // The third fetch reaches the cap: the pause starts once.
        assert!(cap.count(at(1), 1, 3, pause));
        assert_eq!(cap.paused_left(at(1)), Some(pause));
        assert_eq!(cap.admit(at(2), 3, pause), Admit::Paused);
        // The user's fetches count, but start no second pause.
        assert!(!cap.count(at(2), 1, 3, pause));
        assert_eq!(cap.paused_left(at(16)), None);
        // The hour is still full when the pause ends: it pauses again.
        assert_eq!(cap.admit(at(16), 3, pause), Admit::PauseStarts);
        assert_eq!(cap.admit(at(17), 3, pause), Admit::Paused);
        // An hour after the first fetches, there is room again.
        assert_eq!(cap.admit(at(61), 3, pause), Admit::Fetch);
    }

    #[test]
    fn nothing_counted_starts_no_pause() {
        let mut cap = FetchCap::default();
        let t0 = Instant::now();
        assert!(!cap.count(t0, 0, 1, Duration::from_secs(60)));
        assert_eq!(cap.admit(t0, 1, Duration::from_secs(60)), Admit::Fetch);
    }
}
