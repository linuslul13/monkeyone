//! MonkeyOne: gets a window going again when its surface stops taking frames.
//!
//! Upstream only asks for another redraw after a failed frame. If the driver keeps
//! calling the surface outdated (seen with NVIDIA on Wayland), the window freezes
//! while the loop keeps a processor busy and floods the log.
use std::time::{Duration, Instant};

/// Reconfiguring is enough for most drivers. After this many failures in a row,
/// the surface is created anew.
const RECREATE_AFTER: u32 = 3;
const LONGEST_PAUSE: Duration = Duration::from_secs(1);
const LOG_INTERVAL: Duration = Duration::from_secs(10);

/// What to do about a failed frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    Nothing,
    Reconfigure,
    Recreate,
}

/// The failed frames of one window.
#[derive(Debug, Default)]
pub struct Recovery {
    /// Failures since the last frame that worked.
    failures: u32,
    retry_at: Option<Instant>,
    last_log: Option<Instant>,
    /// Failures since the last line in the log.
    unlogged: u32,
}

impl Recovery {
    pub fn succeeded(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }

    /// Returns the repair and when to draw again. The first retry comes at once,
    /// the following ones after a growing pause.
    pub fn failed(
        &mut self,
        is_outdated: bool,
        is_lost: bool,
        now: Instant,
    ) -> (Repair, Option<Instant>) {
        self.failures = self.failures.saturating_add(1);
        self.unlogged = self.unlogged.saturating_add(1);

        self.retry_at = (self.failures > 1).then(|| {
            let pause = Duration::from_millis(8 << self.failures.min(8));
            now + pause.min(LONGEST_PAUSE)
        });

        let repair = if is_lost
            || (is_outdated && self.failures % RECREATE_AFTER == 0)
        {
            Repair::Recreate
        } else if is_outdated {
            Repair::Reconfigure
        } else {
            Repair::Nothing
        };

        (repair, self.retry_at)
    }

    /// The time to wait for, if the last failure was just now.
    pub fn pause(&self, now: Instant) -> Option<Instant> {
        self.retry_at.filter(|retry_at| *retry_at > now)
    }

    /// The number of failures to report, if it is time for a line in the log.
    pub fn report(&mut self, now: Instant) -> Option<u32> {
        if self
            .last_log
            .is_some_and(|last| now.duration_since(last) < LOG_INTERVAL)
        {
            return None;
        }

        self.last_log = Some(now);
        Some(std::mem::take(&mut self.unlogged))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_failure_is_repaired_at_once() {
        let (mut recovery, now) = (Recovery::default(), Instant::now());
        assert_eq!(
            recovery.failed(true, false, now),
            (Repair::Reconfigure, None)
        );
        assert_eq!(recovery.pause(now), None);
        assert_eq!(recovery.report(now), Some(1));
    }

    #[test]
    fn lost_surface_is_created_anew() {
        let mut recovery = Recovery::default();
        assert_eq!(
            recovery.failed(false, true, Instant::now()).0,
            Repair::Recreate
        );
    }

    #[test]
    fn lasting_failure_slows_down() {
        let (mut recovery, start) = (Recovery::default(), Instant::now());
        let (mut now, mut tries, mut lines) = (start, 0, 0);
        while now < start + Duration::from_secs(60) {
            let (repair, retry_at) = recovery.failed(true, false, now);
            tries += 1;
            assert_eq!(repair == Repair::Recreate, tries % 3 == 0);
            lines += recovery.report(now).map_or(0, |_| 1);
            now = retry_at.unwrap_or(now);
        }
        assert!(tries < 70, "{tries} tries in a minute");
        assert!(lines <= 6, "{lines} lines in a minute");

        recovery.succeeded();
        assert_eq!(recovery.pause(now), None);
        assert_eq!(recovery.failed(true, false, now).1, None);
    }
}
