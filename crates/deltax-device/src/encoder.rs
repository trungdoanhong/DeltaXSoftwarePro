//! The recent position reports of an encoder, each stamped with the device clock when it
//! arrived, so that vision can ask "where was the belt when the picture was taken" and
//! "where is it now" — by interpolating between reports and carrying the last one forward
//! with the measured speed.
//!
//! Reports arrive every 50 ms or so (`M317 T50`). The stamp is the moment the line was read,
//! so it includes the link's delay; that shifts every position by delay × speed, the same for
//! the picture and the pick.

use std::collections::VecDeque;

/// Reports older than this are dropped, s.
const KEEP_S: f64 = 3.0;
/// At most this many reports are kept.
const KEEP_AT_MOST: usize = 400;
/// A gap longer than this between two reports starts the history again, s: nothing can be
/// said about the belt in between.
const GAP_S: f64 = 1.0;
/// The speed is the slope over the reports of this last stretch of time, s.
const SPEED_OVER_S: f64 = 0.5;
/// Positions are carried forward (or back) at most this far from the reports, s.
const REACH_S: f64 = 1.0;

#[derive(Default, Debug, Clone)]
pub(crate) struct EncoderTrack {
    /// (device clock s, position), oldest first.
    samples: VecDeque<(f64, f64)>,
}

impl EncoderTrack {
    pub(crate) fn push(&mut self, at: f64, value: f64) {
        if !(at.is_finite() && value.is_finite()) {
            return;
        }
        if let Some(&(last, _)) = self.samples.back() {
            if at < last || at - last > GAP_S {
                self.samples.clear();
            }
        }
        self.samples.push_back((at, value));
        while self.samples.len() > KEEP_AT_MOST
            || self
                .samples
                .front()
                .is_some_and(|&(t, _)| at - t > KEEP_S && self.samples.len() > 2)
        {
            self.samples.pop_front();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.samples.clear();
    }

    /// Position per second around `at` (the last reports up to `at`); `None` with fewer than
    /// two reports or when they are too old.
    pub(crate) fn speed(&self, at: f64) -> Option<f64> {
        let &(newest, _) = self.samples.back()?;
        if at - newest > REACH_S {
            return None;
        }
        let end = at.min(newest);
        let window: Vec<(f64, f64)> = self
            .samples
            .iter()
            .copied()
            .filter(|&(t, _)| t <= end + 1e-9 && end - t <= SPEED_OVER_S)
            .collect();
        let window = if window.len() >= 2 {
            window
        } else {
            // Fewer reports in the window: the last two.
            let n = self.samples.len();
            if n < 2 {
                return None;
            }
            self.samples.range(n - 2..).copied().collect()
        };
        let n = window.len() as f64;
        let mt = window.iter().map(|s| s.0).sum::<f64>() / n;
        let mv = window.iter().map(|s| s.1).sum::<f64>() / n;
        let (mut num, mut den) = (0.0, 0.0);
        for &(t, v) in &window {
            num += (t - mt) * (v - mv);
            den += (t - mt) * (t - mt);
        }
        (den > 1e-12).then(|| num / den)
    }

    /// Position at `at`: between two reports, on the line through them; outside, carried
    /// from the nearest report with the speed. `None` without reports near `at`.
    pub(crate) fn at(&self, at: f64) -> Option<f64> {
        let &(first, first_value) = self.samples.front()?;
        let &(last, last_value) = self.samples.back()?;
        if at >= last {
            if at - last > REACH_S {
                return None;
            }
            return Some(last_value + self.speed(last).unwrap_or(0.0) * (at - last));
        }
        if at <= first {
            if first - at > REACH_S {
                return None;
            }
            let speed = self.speed(first + SPEED_OVER_S).unwrap_or(0.0);
            return Some(first_value + speed * (at - first));
        }
        let after = self.samples.partition_point(|&(t, _)| t < at);
        let (t1, v1) = self.samples[after];
        let (t0, v0) = self.samples[after - 1];
        if t1 - t0 < 1e-9 {
            return Some(v1);
        }
        Some(v0 + (v1 - v0) * (at - t0) / (t1 - t0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_between_and_after_reports_follow_the_belt() {
        let mut track = EncoderTrack::default();
        assert!(track.at(0.0).is_none() && track.speed(0.0).is_none());
        // 25 mm/s, a report every 50 ms, a little jitter on the stamps.
        for i in 0..40 {
            let t = i as f64 * 0.05 + if i % 3 == 0 { 0.002 } else { 0.0 };
            track.push(t, 25.0 * i as f64 * 0.05 + 100.0);
        }
        let speed = track.speed(1.95).unwrap();
        assert!((speed - 25.0).abs() < 0.3, "{speed}");
        // Between reports.
        assert!((track.at(1.025).unwrap() - 125.6).abs() < 0.1);
        // Carried forward 0.3 s after the last report.
        assert!((track.at(1.95 + 0.3).unwrap() - (100.0 + 25.0 * 2.25)).abs() < 0.2);
        // Too far from any report.
        assert!(track.at(5.0).is_none());
        assert!(track.at(-2.0).is_none());
    }

    #[test]
    fn a_belt_that_changes_speed_is_followed_and_a_gap_starts_again() {
        let mut track = EncoderTrack::default();
        let mut value = 0.0;
        for i in 0..60 {
            let t = i as f64 * 0.05;
            value += if t < 1.5 { 20.0 } else { 40.0 } * 0.05;
            track.push(t, value);
        }
        assert!((track.speed(2.95).unwrap() - 40.0).abs() < 0.5);
        assert!((track.speed(1.2).unwrap() - 20.0).abs() < 0.5);
        // Two seconds without a report: the old ones say nothing about now.
        track.push(5.0, 500.0);
        assert!(track.speed(5.0).is_none());
        assert_eq!(track.at(5.0), Some(500.0));
        track.clear();
        assert!(track.at(5.0).is_none());
    }
}
