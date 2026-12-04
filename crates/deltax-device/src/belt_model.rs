//! How far a conveyor's belt has run, worked out from the speeds the app gave it.
//!
//! A belt with no encoder can still be followed when the app is the one that runs it: every
//! `M311` the conveyor acknowledged says from when on it heads for which speed, and `M315 A`
//! how fast it gets there. The belt's run is the integral of that, ramps included. It is
//! as good as the conveyor keeps to its speed: a belt that slips or is held back is not seen.
//!
//! Known only once the app has given a speed: before that, or after anything that leaves the
//! speed unknown (a position move, a lost reply, a reconnect), the model says nothing. The
//! last few minutes are kept, so a picture taken a moment before a speed change is still
//! placed right.

/// One stretch of constant acceleration towards a target speed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    /// Device clock, s.
    from: f64,
    /// Belt run at `from`, mm.
    run: f64,
    /// Speed at `from`, mm/s.
    speed: f64,
    /// Speed it heads for, mm/s.
    target: f64,
    /// mm/s²; 0 = the speed changes at once.
    accel: f64,
}

impl Leg {
    /// Seconds until the target speed is reached.
    fn ramp(&self) -> f64 {
        if self.accel > 0.0 {
            (self.target - self.speed).abs() / self.accel
        } else {
            0.0
        }
    }

    fn at(&self, t: f64) -> (f64, f64) {
        let dt = (t - self.from).max(0.0);
        let ramp = self.ramp();
        if dt < ramp {
            let a = self.accel * (self.target - self.speed).signum();
            (
                self.run + self.speed * dt + 0.5 * a * dt * dt,
                self.speed + a * dt,
            )
        } else {
            let ramped = self.run + 0.5 * (self.speed + self.target) * ramp;
            (ramped + self.target * (dt - ramp), self.target)
        }
    }
}

/// From `from` on, the belt followed `leg`; `None`: the app did not know its speed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stretch {
    from: f64,
    leg: Option<Leg>,
}

/// Stretches kept, so that pictures taken a while ago can still be placed on the belt.
const KEPT_STRETCHES: usize = 256;
/// Stretches that ended longer ago than this are forgotten, s.
const KEPT_FOR_S: f64 = 300.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BeltModel {
    /// Oldest first.
    stretches: std::collections::VecDeque<Stretch>,
    /// The run where the last stretch began, kept across unknown stretches and reconnects
    /// so it never jumps back: mm.
    run: f64,
}

impl BeltModel {
    fn last_leg(&self) -> Option<Leg> {
        self.stretches.back().and_then(|s| s.leg)
    }

    /// The conveyor now heads for `target` mm/s (`None`: the app no longer knows its
    /// speed), speeding up or slowing down at `accel` mm/s² (`None` or 0: at once).
    pub(crate) fn heads_for(&mut self, at: f64, target: Option<f64>, accel: Option<f64>) {
        let (run, speed) = match self.last_leg() {
            Some(leg) => leg.at(at),
            None => (self.run, 0.0),
        };
        let target = target.filter(|t| t.is_finite());
        let accel = accel.filter(|a| a.is_finite() && *a > 0.0).unwrap_or(0.0);
        let leg = target.map(|target| Leg {
            from: at,
            run,
            speed,
            target,
            accel,
        });
        match (self.last_leg(), leg) {
            (None, None) if !self.stretches.is_empty() => return,
            (Some(last), Some(next)) if last.target == next.target && last.accel == next.accel => {
                return
            }
            _ => {}
        }
        self.run = run;
        self.stretches.push_back(Stretch { from: at, leg });
        while self.stretches.len() > KEPT_STRETCHES
            || self
                .stretches
                .get(1)
                .is_some_and(|next| next.from < at - KEPT_FOR_S)
        {
            self.stretches.pop_front();
        }
    }

    fn leg_at(&self, at: f64) -> Option<Leg> {
        self.stretches
            .iter()
            .rev()
            .find(|s| s.from <= at + 1e-9)
            .and_then(|s| s.leg)
    }

    /// Belt run (mm) at device-clock moment `at`; `None` when the app did not know the
    /// speed then.
    pub(crate) fn run_at(&self, at: f64) -> Option<f64> {
        self.leg_at(at).map(|leg| leg.at(at).0)
    }

    /// Belt speed (mm/s) at `at`, as [`Self::run_at`].
    pub(crate) fn speed_at(&self, at: f64) -> Option<f64> {
        self.leg_at(at).map(|leg| leg.at(at).1)
    }

    /// Forget the speed (a reconnect): nothing is known until a speed is given again. The
    /// run is kept so it never jumps back.
    pub(crate) fn clear(&mut self) {
        if let Some(leg) = self.last_leg() {
            // Without a clock here, the run is kept as it was when the last leg began;
            // nothing before the reconnect is answered for any more.
            self.run = leg.run;
        }
        self.stretches.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_known_before_a_speed_is_given() {
        let model = BeltModel::default();
        assert_eq!(model.run_at(1.0), None);
    }

    #[test]
    fn the_run_follows_the_ramps() {
        let mut model = BeltModel::default();
        model.heads_for(10.0, Some(0.0), Some(500.0));
        assert_eq!(model.run_at(11.0), Some(0.0));
        // 0 → 50 mm/s at 500 mm/s²: 0.1 s, 2.5 mm, then 50 mm/s.
        model.heads_for(12.0, Some(50.0), Some(500.0));
        assert!((model.run_at(12.1).unwrap() - 2.5).abs() < 1e-9);
        assert!((model.run_at(13.1).unwrap() - 52.5).abs() < 1e-9);
        assert!((model.speed_at(12.05).unwrap() - 25.0).abs() < 1e-9);
        // Stop: 50 → 0 in 0.1 s, 2.5 mm more.
        model.heads_for(14.0, Some(0.0), Some(500.0));
        assert!((model.run_at(20.0).unwrap() - (2.5 + 95.0 + 2.5)).abs() < 1e-9);
        // Earlier moments are still answered.
        assert!((model.run_at(13.0).unwrap() - 47.5).abs() < 1e-9);
        assert_eq!(model.run_at(9.0), None);
    }

    #[test]
    fn an_unknown_speed_keeps_the_run_but_says_nothing() {
        let mut model = BeltModel::default();
        model.heads_for(0.0, Some(10.0), None);
        model.heads_for(2.0, None, None);
        assert_eq!(model.run_at(3.0), None);
        model.heads_for(5.0, Some(0.0), None);
        assert_eq!(model.run_at(6.0), Some(20.0));
        assert_eq!(model.run_at(1.0), Some(10.0));
        assert_eq!(model.run_at(4.0), None);
    }

    #[test]
    fn the_same_speed_again_changes_nothing() {
        let mut model = BeltModel::default();
        model.heads_for(0.0, Some(10.0), Some(100.0));
        model.heads_for(1.0, Some(10.0), Some(100.0));
        assert!((model.run_at(2.0).unwrap() - (0.5 + 19.0)).abs() < 1e-9);
    }
}
