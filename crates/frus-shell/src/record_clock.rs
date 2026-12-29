// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! How long a recording is: the sound's (milestone 903) and the camera's (milestone 1035).

// Each recorder uses its own part.
#![cfg_attr(
    any(web, not(all(feature = "audio", feature = "video-recording"))),
    allow(dead_code)
)]

use std::time::Duration;

// `std`'s clock panics in the browser; this one reads `performance.now()` there.
use web_time::Instant;

/// The time recorded, pauses left out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    /// When the running stretch began; `None` while paused.
    since: Option<Instant>,
    /// What the stretches before it added up to.
    before: Duration,
}

impl Clock {
    /// One that runs from its first [`resume`](Self::resume).
    pub(crate) fn waiting() -> Self {
        Self {
            since: None,
            before: Duration::ZERO,
        }
    }

    pub(crate) fn start(now: Instant) -> Self {
        Self {
            since: Some(now),
            before: Duration::ZERO,
        }
    }

    pub(crate) fn elapsed(&self, now: Instant) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |since| now - since)
    }

    pub(crate) fn pause(&mut self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.before += now - since;
        }
    }

    pub(crate) fn resume(&mut self, now: Instant) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.since.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_leaves_pauses_out() {
        let t0 = Instant::now();
        let mut clock = Clock::start(t0);
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(2)),
            Duration::from_secs(2)
        );
        clock.pause(t0 + Duration::from_secs(3));
        clock.pause(t0 + Duration::from_secs(4));
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(9)),
            Duration::from_secs(3)
        );
        clock.resume(t0 + Duration::from_secs(10));
        clock.resume(t0 + Duration::from_secs(11));
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(12)),
            Duration::from_secs(5)
        );
    }
}
