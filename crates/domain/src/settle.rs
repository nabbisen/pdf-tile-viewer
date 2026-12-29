//! "Has it stopped changing?" as a pure state machine, with the time passed in (RFC 041 § 5.3, § 5.7).
//!
//! The viewer reports a value every time it may have changed (the window's size, later the grid's
//! width). A report that equals the last one is not a change. The value becomes **settled** once
//! the reports have not changed for the quiet time; it is handed out once, and not again until it
//! changes again. Nothing is handed out before the first report.
//!
//! No clock and no timer here: the caller passes `now_ms` (any monotonic millisecond count) and
//! asks [`Settle::wait_ms`] how long to sleep.

/// One value that is waited on until it has stopped changing.
#[derive(Clone, Debug, PartialEq)]
pub struct Settle<T> {
    quiet_ms: u64,
    latest: Option<T>,
    changed_at_ms: u64,
    pending: bool,
}

impl<T: Clone + PartialEq> Settle<T> {
    /// A machine that waits `quiet_ms` of unchanged reports.
    pub fn new(quiet_ms: u64) -> Self {
        Self {
            quiet_ms,
            latest: None,
            changed_at_ms: 0,
            pending: false,
        }
    }

    /// A report of the current value at `now_ms`. A different value restarts the wait; the same
    /// value as the last report changes nothing (a burst of equal reports is not a change).
    pub fn report(&mut self, now_ms: u64, value: T) {
        if self.latest.as_ref() != Some(&value) {
            self.latest = Some(value);
            self.changed_at_ms = now_ms;
            self.pending = true;
        }
    }

    /// Takes `value` as settled at once, without a wait: for the first reading, which has nothing to
    /// settle against. Nothing is pending afterwards; a later report of a different value waits as usual.
    pub fn adopt(&mut self, now_ms: u64, value: T) {
        self.latest = Some(value);
        self.changed_at_ms = now_ms;
        self.pending = false;
    }

    /// The settled value, once: `Some` when a change is pending and the reports have not changed
    /// for the quiet time at `now_ms`; `None` otherwise (also before the first report).
    pub fn due(&mut self, now_ms: u64) -> Option<T> {
        if self.pending && now_ms >= self.changed_at_ms.saturating_add(self.quiet_ms) {
            self.pending = false;
            return self.latest.clone();
        }
        None
    }

    /// How long until [`Settle::due`] can answer, in milliseconds; `None` when no change is pending
    /// (there is nothing to wait for).
    pub fn wait_ms(&self, now_ms: u64) -> Option<u64> {
        self.pending.then(|| {
            self.changed_at_ms
                .saturating_add(self.quiet_ms)
                .saturating_sub(now_ms)
        })
    }

    /// The latest reported value, settled or not.
    pub fn latest(&self) -> Option<&T> {
        self.latest.as_ref()
    }
}

#[cfg(test)]
mod tests;
