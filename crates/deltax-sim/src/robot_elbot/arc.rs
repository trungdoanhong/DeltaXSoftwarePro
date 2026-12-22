//! The Elbot's ARC controller (`ARC:`): an output that is on while a joint buffer path plays
//! (a welding arc, a spray gun, a glue valve), guarded by a heartbeat from the host and,
//! optionally, by an "ArcOK" input.
//!
//! Source: the arm's firmware (`ArcController`, `handleArcCommand`). States: OFF → ARMED
//! (`ARC:ARM`) → IGNITING (`ARC:RUN`: the output goes on) → ACTIVE (after ArcOK and the start
//! delay, the bank plays as `G120` would) → ENDING (at `EBUF:PATHDONE`) → OFF (the output goes
//! off after the end delay: `ARC:DONE`). Anything wrong latches FAULT (output off, motion
//! stopped) until `ARC:CLEAR`. Events are `ARC:<EVENT> J<job>[ R<reason>]`; no `ARC:` line is
//! ever followed by `Ok`, and `ARC:HB` is never answered.

use super::{Active, Elbot, Queued, Work};
use crate::device::{LinkId, Micros, Outbox, MS};
use crate::ebuf::{param_float, param_long, BANKS};
use serde_json::json;

const IGNITION_MIN_MS: i64 = 100;
const IGNITION_MAX_MS: i64 = 10_000;
const DEBOUNCE_MAX_MS: i64 = 1_000;
const HEARTBEAT_MIN_MS: i64 = 500;
const HEARTBEAT_MAX_MS: i64 = 3_000;
const DELAY_MAX_MS: i64 = 60_000;
/// Digital outputs and inputs of the arm, and of its tool flange.
const OUTPUTS: i64 = 8;
const TOOL_OUTPUTS: i64 = 2;
const INPUTS: i64 = 10;
const TOOL_INPUTS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Off,
    Armed,
    Igniting,
    Active,
    Ending,
    Fault,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Off => "OFF",
            State::Armed => "ARMED",
            State::Igniting => "IGNITING",
            State::Active => "ACTIVE",
            State::Ending => "ENDING",
            State::Fault => "FAULT",
        }
    }

    /// The output is (or is about to be) on and the path belongs to the controller.
    fn burning(self) -> bool {
        matches!(self, State::Igniting | State::Active | State::Ending)
    }
}

/// `ARC:ARM`'s words.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Config {
    job: u32,
    output: usize,
    output_tool: bool,
    arc_ok: bool,
    arc_ok_input: usize,
    arc_ok_tool: bool,
    arc_ok_high: bool,
    /// `R1`: the USB port's DTR must stay asserted. The simulated ports always assert it.
    require_dtr: bool,
    ignition_ms: u64,
    debounce_ms: u64,
    heartbeat_ms: u64,
    start_ms: u64,
    end_ms: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            job: 0,
            output: 0,
            output_tool: false,
            arc_ok: false,
            arc_ok_input: 0,
            arc_ok_tool: false,
            arc_ok_high: true,
            require_dtr: false,
            ignition_ms: 2000,
            debounce_ms: 30,
            heartbeat_ms: 1500,
            start_ms: 0,
            end_ms: 0,
        }
    }
}

pub(super) struct ArcController {
    config: Config,
    pub state: State,
    owner: Option<LinkId>,
    valid: bool,
    output_on: bool,
    ok_confirmed: bool,
    ok_stable: bool,
    ok_missing: bool,
    run_bank: usize,
    queued_bank: Option<usize>,
    run_hz: f32,
    /// The `ARC:RUN` line: the playback's `EBUF:` lines answer it.
    run_seq: u64,
    state_started: Micros,
    ok_stable_since: Micros,
    ok_missing_since: Micros,
    start_delay_since: Micros,
    last_heartbeat: Micros,
    last_error: String,
}

impl ArcController {
    pub fn new() -> ArcController {
        ArcController {
            config: Config::default(),
            state: State::Off,
            owner: None,
            valid: false,
            output_on: false,
            ok_confirmed: false,
            ok_stable: false,
            ok_missing: false,
            run_bank: 0,
            queued_bank: None,
            run_hz: 50.0,
            run_seq: 0,
            state_started: 0,
            ok_stable_since: 0,
            ok_missing_since: 0,
            start_delay_since: 0,
            last_heartbeat: 0,
            last_error: "NONE".into(),
        }
    }

    /// `G120` may start a bank of the armed job only for the controller, while it ignites.
    pub fn allows_exec_start(&self, job: u32, arc_owned: bool) -> bool {
        if !self.valid || job != self.config.job {
            return true;
        }
        arc_owned && self.state == State::Igniting
    }

    fn status(&self) -> String {
        let c = &self.config;
        format!(
            "ARC:STATE S{} J{} O{}{} ARCOK{} OUT{} R{}",
            self.state.name(),
            if self.valid { c.job } else { 0 },
            if c.output_tool { "T" } else { "C" },
            c.output,
            u8::from(c.arc_ok),
            u8::from(self.output_on),
            self.last_error,
        )
    }

    fn event(&self, event: &str, reason: Option<&str>) -> String {
        let mut text = format!("ARC:{event} J{}", self.config.job);
        if let Some(reason) = reason.filter(|r| !r.is_empty()) {
            text += " R";
            text += reason;
        }
        text
    }

    fn validate(&mut self, c: &Config) -> bool {
        let error = if c.job == 0 {
            "ARC job id must be nonzero"
        } else if c.output as i64 >= if c.output_tool { TOOL_OUTPUTS } else { OUTPUTS } {
            "Arc output is out of range"
        } else if c.arc_ok
            && c.arc_ok_input as i64 >= if c.arc_ok_tool { TOOL_INPUTS } else { INPUTS }
        {
            "ArcOK input is out of range"
        } else if !(IGNITION_MIN_MS..=IGNITION_MAX_MS).contains(&(c.ignition_ms as i64)) {
            "Arc ignition timeout must be 100..10000 ms"
        } else if c.debounce_ms as i64 > DEBOUNCE_MAX_MS {
            "ArcOK debounce must be 0..1000 ms"
        } else if !(HEARTBEAT_MIN_MS..=HEARTBEAT_MAX_MS).contains(&(c.heartbeat_ms as i64)) {
            "Arc heartbeat timeout must be 500..3000 ms"
        } else if c.start_ms as i64 > DELAY_MAX_MS || c.end_ms as i64 > DELAY_MAX_MS {
            "Arc start/end delay must be 0..60000 ms"
        } else {
            return true;
        };
        self.last_error = error.into();
        false
    }

    pub fn snapshot(&self) -> serde_json::Value {
        json!({
            "state": self.state.name(),
            "job": if self.valid { self.config.job } else { 0 },
            "output": self.config.output,
            "toolOutput": self.config.output_tool,
            "outputOn": self.output_on,
            "arcOk": self.config.arc_ok,
            "lastError": self.last_error,
        })
    }
}

impl Elbot {
    /// Where the controller's lines go: its owner, or `fallback` before anyone armed it.
    fn arc_to(&self, fallback: LinkId) -> LinkId {
        self.arc.owner.unwrap_or(fallback)
    }

    /// An event nobody asked for, to the owner.
    fn arc_report(&self, out: &mut Outbox, event: &str, reason: Option<&str>) {
        if let Some(owner) = self.arc.owner {
            out.report(owner, self.arc.event(event, reason));
        }
    }

    /// Switch the managed output (only while a configuration is valid).
    fn arc_force_output(&mut self, on: bool) {
        if !self.arc.valid {
            self.arc.output_on = false;
            return;
        }
        let c = self.arc.config;
        if c.output_tool {
            self.tool_outputs[c.output] = on;
        } else {
            self.outputs[c.output] = on;
        }
        if on {
            self.counters.outputs_switched_on += 1;
        }
        self.arc.output_on = on;
    }

    /// Whether the ArcOK input is active (always, without one: `Q0`).
    fn arc_ok_active(&self) -> bool {
        let c = &self.arc.config;
        if !c.arc_ok {
            return true;
        }
        let raw = if c.arc_ok_tool {
            self.tool_in[c.arc_ok_input]
        } else {
            self.digital_in[c.arc_ok_input]
        };
        raw == c.arc_ok_high
    }

    /// Latch a fault: the output goes off and, with `stop_motion`, the arm stops.
    fn arc_fail(&mut self, now: Micros, reason: &str, stop_motion: bool, out: &mut Outbox) {
        self.arc_force_output(false);
        if self.arc.state != State::Fault {
            self.arc.state = State::Fault;
            self.arc.last_error = reason.into();
            self.counters.errors += 1;
            self.arc_report(out, "FAULT", Some(reason));
        }
        if stop_motion {
            self.process_abort(now);
        }
    }

    /// The firmware's process abort: the arm stops where it is, both joint buffer banks are
    /// purged and it is held as after `Motion:Stop`. Lines already queued stay queued.
    fn process_abort(&mut self, now: Micros) {
        let here = self.joints_at(now);
        if matches!(
            self.active,
            Some(Active {
                work: Work::Move(_) | Work::Exec(_),
                ..
            })
        ) {
            self.q = here;
            self.active = None;
        }
        self.jog = None;
        self.ebuf.abort_all();
        self.motion_stop = true;
    }

    /// E-stop, drive fault, a stopped robot: a fault. Whether all is well.
    fn arc_common_faults(&mut self, now: Micros, out: &mut Outbox) -> bool {
        let reason = if self.estop_pressed {
            "ESTOP"
        } else if self.fault.is_some() {
            "DRIVE_FAULT"
        } else if self.robot_stop || self.motion_stop || self.latched {
            "MOTION_STOPPED"
        } else {
            return true;
        };
        self.arc_fail(now, reason, true, out);
        false
    }

    // ───────────────────────── commands ─────────────────────────

    /// One `ARC:` line; `body` is what follows `ARC:`.
    pub(super) fn arc_command(&mut self, now: Micros, cmd: &Queued, body: &str, out: &mut Outbox) {
        let reply = |out: &mut Outbox, text: String| out.reply(cmd.link, cmd.seq, text);
        let clean = body.trim();
        let word = clean.split([' ', '\t']).next().unwrap_or("");
        match word.to_ascii_uppercase().as_str() {
            "ARM" => {
                let v = |key: char| param_long(clean, key, -1);
                let flag = |n: i64| n == 0 || n == 1;
                let word16 = |n: i64| (0..=65535).contains(&n);
                let (t, u, level, q, r) = (v('T'), v('U'), v('V'), v('Q'), v('R'));
                let (d, i) = (v('D'), v('I'));
                let (a, b, l, s, e) = (v('A'), v('B'), v('L'), v('S'), v('E'));
                let job = param_long(clean, 'J', 0);
                if ![t, u, level, q, r].into_iter().all(flag)
                    || !(0..=255).contains(&d)
                    || !(0..=255).contains(&i)
                    || ![a, b, l, s, e].into_iter().all(word16)
                    || job <= 0
                {
                    self.counters.errors += 1;
                    return reply(out, "Unknown:ARC ARM parameters are invalid".into());
                }
                let next = Config {
                    job: job as u32,
                    output: d as usize,
                    output_tool: t != 0,
                    arc_ok: q != 0,
                    arc_ok_input: i as usize,
                    arc_ok_tool: u != 0,
                    arc_ok_high: level != 0,
                    require_dtr: r != 0,
                    ignition_ms: a as u64,
                    debounce_ms: b as u64,
                    heartbeat_ms: l as u64,
                    start_ms: s as u64,
                    end_ms: e as u64,
                };
                if self.arc.state != State::Off {
                    self.arc.last_error = "Arc controller is not OFF".into();
                } else if self.arc.validate(&next) {
                    let a = &mut self.arc;
                    a.config = next;
                    a.owner = Some(cmd.link);
                    a.valid = true;
                    a.output_on = false;
                    a.ok_confirmed = false;
                    a.ok_stable = false;
                    a.ok_missing = false;
                    a.queued_bank = None;
                    a.last_heartbeat = now;
                    a.last_error = "NONE".into();
                    self.arc_force_output(false);
                    self.arc.state = State::Armed;
                    return reply(out, self.arc.event("ARMED", None));
                }
                self.counters.errors += 1;
                reply(out, format!("Unknown:{}", self.arc.last_error));
            }
            "RUN" => {
                let job = param_long(clean, 'J', 0);
                let bank = param_long(clean, 'P', -1);
                let hz = param_float(clean, 'H', 0.0);
                let queued = param_long(clean, 'Q', -1);
                if job <= 0
                    || !(0..BANKS as i64).contains(&bank)
                    || !hz.is_finite()
                    || hz <= 0.0
                    || !(-1..BANKS as i64).contains(&queued)
                {
                    self.counters.errors += 1;
                    return reply(out, "Unknown:ARC RUN parameters are invalid".into());
                }
                let queued = usize::try_from(queued).ok();
                if self.arc_run(now, cmd, job as u32, bank as usize, hz, queued, out) {
                    reply(out, self.arc.event("IGNITING", None));
                } else {
                    self.counters.errors += 1;
                    reply(out, format!("Unknown:{}", self.arc.last_error));
                }
            }
            "HB" => {
                let job = param_long(clean, 'J', 0);
                let a = &mut self.arc;
                if !a.valid
                    || job != i64::from(a.config.job)
                    || a.owner != Some(cmd.link)
                    || matches!(a.state, State::Off | State::Fault)
                {
                    a.last_error = "Arc heartbeat owner or job does not match".into();
                } else {
                    a.last_heartbeat = now;
                }
            }
            "STOP" => {
                let job = param_long(clean, 'J', 0);
                let a = &self.arc;
                if a.valid
                    && ((job != 0 && job != i64::from(a.config.job)) || a.owner != Some(cmd.link))
                {
                    self.arc.last_error = "Arc stop owner or job does not match".into();
                    self.counters.errors += 1;
                    return reply(out, format!("Unknown:{}", self.arc.last_error));
                }
                let stop_motion = self.arc.state.burning();
                let latched = self.arc.state == State::Fault;
                self.arc_force_output(false);
                if !latched {
                    self.arc.last_error = "HOST_STOP".into();
                    self.arc.state = State::Off;
                }
                let text = self
                    .arc
                    .event("STOPPED", Some(&self.arc.last_error.clone()));
                out.reply(self.arc_to(cmd.link), cmd.seq, text);
                if !latched {
                    self.arc.valid = false;
                }
                if stop_motion {
                    self.process_abort(now);
                }
            }
            "STATE" | "STATUS" => reply(out, self.arc.status()),
            "CLEAR" => {
                let a = &self.arc;
                let error = if a.state != State::Fault {
                    Some("Arc controller has no latched fault")
                } else if a.valid && a.owner != Some(cmd.link) {
                    Some("Arc clear owner does not match")
                } else {
                    None
                };
                if let Some(error) = error {
                    self.arc.last_error = error.into();
                    self.counters.errors += 1;
                    return reply(out, format!("Unknown:{error}"));
                }
                self.arc_force_output(false);
                self.arc.state = State::Off;
                self.arc.last_error = "NONE".into();
                let text = self.arc.event("CLEARED", None);
                out.reply(self.arc_to(cmd.link), cmd.seq, text);
                self.arc.valid = false;
            }
            _ => {
                self.counters.errors += 1;
                reply(out, "Unknown:ARC command!".into());
            }
        }
    }

    /// `ARC:RUN`'s checks; on success the controller ignites (the output goes on).
    #[allow(clippy::too_many_arguments)]
    fn arc_run(
        &mut self,
        now: Micros,
        cmd: &Queued,
        job: u32,
        bank: usize,
        hz: f32,
        queued: Option<usize>,
        out: &mut Outbox,
    ) -> bool {
        let a = &self.arc;
        let refused = if a.state != State::Armed || !a.valid {
            Some("Arc controller is not ARMED")
        } else if a.owner != Some(cmd.link) || job != a.config.job {
            Some("Arc owner or job does not match")
        } else if !self.ebuf.is_ready(bank)
            || self.ebuf.job(bank) != job
            || self.ebuf.chunk(bank) != 0
        {
            Some("Arc first EBUF bank is not ready")
        } else if self.jog.is_some()
            || matches!(
                self.active,
                Some(Active {
                    work: Work::Move(_) | Work::Exec(_),
                    ..
                })
            )
        {
            Some("Robot is already moving")
        } else if (0..BANKS).any(|b| self.ebuf.is_running(b)) {
            Some("Another EBUF bank is already running")
        } else if queued.is_some_and(|next| {
            next == bank
                || !self.ebuf.is_ready(next)
                || self.ebuf.job(next) != job
                || self.ebuf.chunk(next) != 1
                || !self.ebuf.expects_continuation(bank)
        }) {
            Some("Arc queued EBUF bank is not contiguous")
        } else {
            None
        };
        if let Some(error) = refused {
            self.arc.last_error = error.into();
            return false;
        }
        if !self.arc_common_faults(now, out) {
            return false;
        }
        if self.arc.config.arc_ok && self.arc_ok_active() {
            self.arc_fail(now, "ARC_OK_STUCK", false, out);
            return false;
        }
        let arc_ok = self.arc.config.arc_ok;
        let a = &mut self.arc;
        a.run_bank = bank;
        a.queued_bank = queued;
        a.run_hz = hz;
        a.run_seq = cmd.seq;
        a.state = State::Igniting;
        a.state_started = now;
        a.last_heartbeat = now;
        a.ok_confirmed = !arc_ok;
        a.ok_stable = false;
        a.ok_missing = false;
        a.start_delay_since = now;
        self.arc_force_output(true);
        true
    }

    /// After ArcOK and the start delay: play the bank as `G120` would, then queue the next.
    fn arc_start_motion(&mut self, now: Micros, out: &mut Outbox) {
        let owner = self.arc_to(LinkId {
            n: 0,
            class: crate::device::PortClass::Serial,
        });
        let cmd = Queued {
            seq: self.arc.run_seq,
            link: owner,
            text: String::new(),
        };
        let bank = self.arc.run_bank;
        // ASSUMPTION: a move or jog that began while the output ignited makes the start fail.
        let busy = self.active.is_some() || self.jog.is_some();
        let started = if busy {
            Err(None)
        } else {
            self.exec_begin(now, &cmd, bank, self.arc.run_hz, true)
                .map_err(Some)
        };
        if let Err(text) = started {
            if let Some(text) = text {
                out.report(owner, text);
            }
            return self.arc_fail(now, "EBUF_START_REJECTED", true, out);
        }
        out.reply(owner, cmd.seq, format!("EBUF:STARTED P{bank}"));
        if let Some(next) = self.arc.queued_bank {
            if !self.exec_queue(next, self.arc.run_hz) {
                return self.arc_fail(now, "EBUF_QUEUE_REJECTED", true, out);
            }
            out.reply(owner, cmd.seq, format!("EBUF:QUEUED P{next}"));
        }
        self.arc.state = State::Active;
        self.arc.state_started = now;
        self.arc.ok_missing = false;
        self.arc_report(out, "ACTIVE", None);
    }

    /// `EBUF:PATHDONE` of a bank of `job`.
    pub(super) fn arc_path_done(&mut self, now: Micros, job: u32, out: &mut Outbox) {
        let a = &mut self.arc;
        if a.state != State::Active || !a.valid || job != a.config.job {
            return;
        }
        a.state = State::Ending;
        a.state_started = now;
        self.arc_report(out, "ENDING", None);
    }

    /// `EBUF:UNDERRUN` of a bank of `job` (the arm has already stopped).
    pub(super) fn arc_underrun(&mut self, now: Micros, job: u32, out: &mut Outbox) {
        if self.arc.valid && job == self.arc.config.job {
            self.arc_fail(now, "EBUF_UNDERRUN", false, out);
        }
    }

    pub(super) fn arc_manages(&self, tool: bool, index: usize) -> bool {
        self.arc.valid && self.arc.config.output_tool == tool && self.arc.config.output == index
    }

    /// Switching the managed output off while burning is a fault.
    pub(super) fn arc_output_off(
        &mut self,
        now: Micros,
        tool: bool,
        index: usize,
        out: &mut Outbox,
    ) {
        if !self.arc_manages(tool, index) {
            return;
        }
        if self.arc.state.burning() {
            self.arc_fail(now, "ARC_OUTPUT_FORCED_OFF", true, out);
        } else {
            self.arc_force_output(false);
        }
    }

    // ───────────────────────── time ─────────────────────────

    /// The next instant the controller acts on its own.
    pub(super) fn arc_deadline(&self) -> Option<Micros> {
        let a = &self.arc;
        let c = &a.config;
        if !matches!(a.state, State::Armed) && !a.state.burning() {
            return None;
        }
        // The heartbeat is late once more than L ms have passed (millisecond clock).
        let mut at = vec![a.last_heartbeat + c.heartbeat_ms * MS + MS];
        match a.state {
            State::Igniting if !a.ok_confirmed => {
                if a.ok_stable {
                    at.push(a.ok_stable_since + c.debounce_ms * MS);
                }
                at.push(a.state_started + c.ignition_ms * MS);
            }
            State::Igniting => at.push(a.start_delay_since + c.start_ms * MS),
            State::Active | State::Ending if c.arc_ok && a.ok_missing => {
                at.push(a.ok_missing_since + c.debounce_ms * MS);
            }
            _ => {}
        }
        if a.state == State::Ending {
            at.push(a.state_started + c.end_ms * MS);
        }
        at.into_iter().min()
    }

    /// The controller's service, run after every event and at its deadlines.
    pub(super) fn arc_service(&mut self, now: Micros, out: &mut Outbox) {
        let state = self.arc.state;
        if state != State::Armed && !state.burning() {
            return;
        }
        let c = self.arc.config;
        if now >= self.arc.last_heartbeat + c.heartbeat_ms * MS + MS {
            return self.arc_fail(now, "HEARTBEAT_TIMEOUT", state != State::Armed, out);
        }
        if state == State::Armed {
            return;
        }
        if !self.arc_common_faults(now, out) {
            return;
        }
        let ok = self.arc_ok_active();
        if state == State::Igniting {
            if !self.arc.ok_confirmed {
                let a = &mut self.arc;
                if ok {
                    if !a.ok_stable {
                        a.ok_stable = true;
                        a.ok_stable_since = now;
                    }
                    if now >= a.ok_stable_since + c.debounce_ms * MS {
                        a.ok_confirmed = true;
                        a.start_delay_since = now;
                        self.arc_report(out, "ARCOK", None);
                    }
                } else {
                    a.ok_stable = false;
                }
                if !self.arc.ok_confirmed && now >= self.arc.state_started + c.ignition_ms * MS {
                    return self.arc_fail(now, "ARC_OK_TIMEOUT", true, out);
                }
            }
            if self.arc.ok_confirmed && now >= self.arc.start_delay_since + c.start_ms * MS {
                self.arc_start_motion(now, out);
            }
            return;
        }
        if c.arc_ok {
            let a = &mut self.arc;
            if !ok {
                if !a.ok_missing {
                    a.ok_missing = true;
                    a.ok_missing_since = now;
                } else if now >= a.ok_missing_since + c.debounce_ms * MS {
                    return self.arc_fail(now, "ARC_OK_LOST", true, out);
                }
            } else {
                a.ok_missing = false;
            }
        }
        let playing = matches!(
            self.active,
            Some(Active {
                work: Work::Exec(_),
                ..
            })
        );
        if state == State::Active && !playing {
            return self.arc_fail(now, "MOTION_ENDED_WITHOUT_PATHDONE", true, out);
        }
        if state == State::Ending && now >= self.arc.state_started + c.end_ms * MS {
            self.arc_force_output(false);
            self.arc.state = State::Off;
            self.arc.last_error = "NONE".into();
            self.arc_report(out, "DONE", None);
            self.arc.valid = false;
        }
    }
}
