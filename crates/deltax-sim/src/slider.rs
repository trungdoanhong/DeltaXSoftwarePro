//! Slider X: a linear axis driven with five commands (`M320`–`M324`).
//!
//! Source: `docs/reference/devices/slider-x.md`. The maker's page gives the syntax of the five
//! commands and the mechanical limits, and nothing else: no reply, no timing, no start-up
//! state. `docs/reference/devices/README.md` decides that the simulator answers `Ok`;
//! everything else here is an `ASSUMPTION` listed in `ASSUMPTIONS.md`.

use crate::device::{secs_to_micros, Device, LinkId, Micros, Outbox};
use crate::motion::Profile;
use deltax_contract::{Error, Result};
use serde_json::json;
use std::collections::VecDeque;

/// Site (specification): 300 mm of travel, at most 80 mm/s and 900 mm/s².
const TRAVEL: f64 = 300.0;
const MAX_SPEED: f64 = 80.0;
const MAX_ACCEL: f64 = 900.0;
// ASSUMPTION: speed 50 mm/s and acceleration 500 mm/s² at power-up; `M320` always homes at
// that default speed ("returns to its home position at the default speed").
const DEFAULT_SPEED: f64 = 50.0;
const DEFAULT_ACCEL: f64 = 500.0;
// ASSUMPTION: at most 50 commands wait behind the one in progress; more are dropped silently
// (the same limits as the robots this axis is sold for).
const QUEUE_DEPTH: usize = 50;

#[derive(Clone, Debug, PartialEq)]
struct Queued {
    seq: u64,
    link: LinkId,
    code: u32,
    value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
struct Move {
    seq: u64,
    link: LinkId,
    from: f64,
    to: f64,
    profile: Profile,
    start: Micros,
    end: Micros,
    homing: bool,
}

pub(crate) struct Slider {
    // ASSUMPTION: the slider takes its power-up position for 0 and accepts `M322` without
    // homing first.
    position: f64,
    speed: f64,
    accel: f64,
    homed: bool,
    motor_on: bool,
    queue: VecDeque<Queued>,
    active: Option<Move>,
    commands: u64,
    ignored: u64,
}

impl Slider {
    pub fn new(start_homed: bool) -> Slider {
        Slider {
            position: 0.0,
            speed: DEFAULT_SPEED,
            accel: DEFAULT_ACCEL,
            homed: start_homed,
            motor_on: true,
            queue: VecDeque::new(),
            active: None,
            commands: 0,
            ignored: 0,
        }
    }

    fn position_at(&self, now: Micros) -> f64 {
        match &self.active {
            Some(m) if now < m.end => {
                let tau = now.saturating_sub(m.start) as f64 / 1e6;
                m.from + (m.to - m.from).signum() * m.profile.distance_at(tau)
            }
            Some(m) => m.to,
            None => self.position,
        }
    }

    fn start_move(&mut self, t: Micros, cmd: &Queued, to: f64, speed: f64, homing: bool) {
        let profile = Profile::plan((to - self.position).abs(), speed, self.accel, 0.0, 0.0);
        // ASSUMPTION: a move switches the motor back on after `M323`.
        self.motor_on = true;
        self.active = Some(Move {
            seq: cmd.seq,
            link: cmd.link,
            from: self.position,
            to,
            end: t + secs_to_micros(profile.duration()),
            profile,
            start: t,
            homing,
        });
    }

    /// Run queued commands until one takes time.
    // ASSUMPTION: commands are run in the order received; a move is answered `Ok` when the
    // slider arrives, everything else at once (README decision 7: the simulator answers `Ok`).
    fn pump(&mut self, t: Micros, out: &mut Outbox) {
        while self.active.is_none() {
            let Some(cmd) = self.queue.pop_front() else {
                break;
            };
            self.commands += 1;
            match (cmd.code, cmd.value) {
                (320, _) => {
                    self.start_move(t, &cmd, 0.0, DEFAULT_SPEED, true);
                    continue;
                }
                (322, Some(target)) => {
                    // ASSUMPTION: a target outside the 0–300 mm travel is limited to it.
                    self.start_move(t, &cmd, target.clamp(0.0, TRAVEL), self.speed, false);
                    continue;
                }
                // ASSUMPTION: values above the specification are limited to it; a missing or
                // non-positive value changes nothing. The command is answered either way.
                (321, Some(speed)) if speed > 0.0 => self.speed = speed.min(MAX_SPEED),
                (324, Some(accel)) if accel > 0.0 => self.accel = accel.min(MAX_ACCEL),
                // Site: the motor releases; the slider can be moved by hand.
                // ASSUMPTION: the position is kept.
                (323, _) => self.motor_on = false,
                _ => {}
            }
            out.reply(cmd.link, cmd.seq, "Ok");
        }
    }
}

impl Device for Slider {
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox) {
        let mut tokens = line.split_whitespace();
        let code = tokens
            .next()
            .and_then(|head| head.strip_prefix('M'))
            .and_then(|digits| digits.parse::<u32>().ok())
            .filter(|code| (320..=324).contains(code));
        // ASSUMPTION: anything but the five documented commands is ignored without a reply
        // (the slider has no documented handshake, error text or other command).
        let Some(code) = code else {
            self.ignored += 1;
            return;
        };
        let value = tokens
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        if self.queue.len() >= QUEUE_DEPTH {
            self.ignored += 1;
            return;
        }
        self.queue.push_back(Queued {
            seq,
            link: from,
            code,
            value,
        });
        self.pump(now, out);
    }

    fn poll(&mut self, now: Micros, out: &mut Outbox) {
        while let Some(m) = self.active.clone().filter(|m| m.end <= now) {
            self.active = None;
            self.position = m.to;
            self.homed |= m.homing;
            out.reply(m.link, m.seq, "Ok");
            self.pump(m.end, out);
        }
    }

    fn deadline(&self) -> Option<Micros> {
        self.active.as_ref().map(|m| m.end)
    }

    fn snapshot(&self, now: Micros) -> serde_json::Value {
        json!({
            "kind": "slider",
            "profile": "slider-x",
            "homed": self.homed,
            "position": self.position_at(now),
            "target": self.active.as_ref().map_or(self.position, |m| m.to),
            "moving": self.active.is_some(),
            "homing": self.active.as_ref().is_some_and(|m| m.homing),
            "speed": self.speed,
            "acceleration": self.accel,
            "motorEnabled": self.motor_on,
            "queueLength": self.queue.len() + usize::from(self.active.is_some()),
            "slider": { "commands": self.commands, "ignored": self.ignored },
        })
    }

    fn set_input(
        &mut self,
        _now: Micros,
        name: &str,
        _value: f64,
        _out: &mut Outbox,
    ) -> Result<()> {
        Err(Error::invalid(format!("the slider has no input {name}")))
    }
}
