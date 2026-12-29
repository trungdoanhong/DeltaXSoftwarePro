//! Delta X S V5 robots, sizes D400, D600 and D800.
//!
//! Sources: `docs/reference/devices/robot-xs-v5.md` and the V5 firmware review for
//! queue clearing and position replies. See `ASSUMPTIONS.md` (section "Delta X S V5").
//!
//! Model: text commands are answered at once; `G`/`M` lines go into a FIFO and run one at a
//! time, each answered when it completes. The arm geometry is not published, so the
//! simulator works in Cartesian coordinates only: no joint angles, no `G6`.

mod commands;

use crate::device::{secs_to_micros, Device, LinkId, Micros, Outbox, MS};
use crate::motion::{distance, Profile};
use crate::parse::{fmt2, fmt_short};
use deltax_contract::{Error, Result};
use serde_json::json;
use std::collections::VecDeque;
use std::f64::consts::TAU;

// ASSUMPTION: the queue depth is not stated; the depth of the other Delta X robots (50) is
// used, and a line that does not fit is dropped without a reply.
const QUEUE_DEPTH: usize = 50;
// ASSUMPTION: the longest line is not stated; a line longer than 80 characters is lost as a
// whole, as on the other Delta X robots.
const MAX_LINE: usize = 80;
// ASSUMPTION: `Emergency:Reset` restarts the controller 100 ms after its reply and the
// controller needs 1.5 s to boot; lines sent meanwhile are lost. No boot text is sent.
const RESET_DELAY: Micros = 100 * MS;
const BOOT_TIME: Micros = 1_500 * MS;
/// Site: maximum speed 3 m/s and acceleration 50 m/s², every size.
const MAX_SPEED: f64 = 3000.0;
const MAX_ACCEL: f64 = 50_000.0;
// ASSUMPTION: homing travels at 100 mm/s to the home pose, then takes 0.5 s to back off the
// end stops and approach them again.
const HOME_SPEED: f64 = 100.0;
const HOME_SETTLE: f64 = 0.5;
// ASSUMPTION: the robot homes 10 mm above the top of its working volume.
const HOME_ABOVE_VOLUME: f64 = 10.0;

/// The size of the robot, and its reach as drawn on the specification page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Size {
    D400,
    D600,
    D800,
}

/// The working volume: a cylinder whose bottom narrows like a cone (reach drawings).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Volume {
    /// Radius of the full-diameter part (mm).
    top_radius: f64,
    /// Radius at the very bottom (mm).
    bottom_radius: f64,
    /// Z of the top of the working volume.
    top_z: f64,
    /// Z where the cone begins.
    cone_z: f64,
    /// Z of the bottom of the working volume.
    bottom_z: f64,
    /// Z of the home pose.
    home_z: f64,
}

impl Size {
    pub fn id(self) -> &'static str {
        match self {
            Size::D400 => "delta-x-s-d400",
            Size::D600 => "delta-x-s-d600",
            Size::D800 => "delta-x-s-d800",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Size::D400 => "D400",
            Size::D600 => "D600",
            Size::D800 => "D800",
        }
    }

    fn volume(self) -> Volume {
        // Site [IMG]: top Ø / bottom Ø, height of the full-diameter part / total height, and
        // the distance from the top of the robot to the top of the working volume.
        let (top_d, bottom_d, full_h, total_h, depth) = match self {
            Size::D400 => (400.0, 320.0, 167.0, 183.0, 568.0),
            Size::D600 => (600.0, 440.0, 177.0, 211.0, 618.0),
            Size::D800 => (800.0, 640.0, 200.0, 240.0, 728.0),
        };
        // ASSUMPTION: Z = 0 is the top of the robot and Z is negative below it (the pages give
        // no G-code Z for the volume).
        let top_z = -depth;
        Volume {
            top_radius: top_d / 2.0,
            bottom_radius: bottom_d / 2.0,
            top_z,
            cone_z: top_z - full_h,
            bottom_z: top_z - total_h,
            home_z: top_z + HOME_ABOVE_VOLUME,
        }
    }
}

impl Volume {
    /// Largest distance from the Z axis at height `z`; `None` outside the height range.
    // ASSUMPTION: between the home pose and the top of the volume the full radius applies.
    fn radius_at(&self, z: f64) -> Option<f64> {
        if z > self.home_z + 1e-6 || z < self.bottom_z - 1e-6 {
            None
        } else if z >= self.cone_z {
            Some(self.top_radius)
        } else {
            let k = (self.cone_z - z) / (self.cone_z - self.bottom_z);
            Some(self.top_radius - (self.top_radius - self.bottom_radius) * k)
        }
    }

    fn contains(&self, p: [f64; 3]) -> bool {
        self.radius_at(p[2])
            .is_some_and(|r| p[0].hypot(p[1]) <= r + 1e-6)
    }
}

/// Choices the pages leave open, selectable with `?key=value` after the model id.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Firmware {
    Modern,
    Legacy,
    LegacyNoEthernet,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quirks {
    /// `Position` as `X.. Y.. Z..` (true) or `x,y,z` like `G93` (false).
    pub position_lettered: bool,
    /// Fitted axes at power-on, without issuing persistent configuration commands.
    axes: usize,
    firmware: Firmware,
}

impl Quirks {
    pub fn new() -> Quirks {
        // Firmware uses CSV. Keep the alternative from the useful-commands page.
        Quirks {
            position_lettered: false,
            axes: 3,
            firmware: Firmware::Modern,
        }
    }

    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match (key, value) {
            ("firmware", "modern") => self.firmware = Firmware::Modern,
            ("firmware", "legacy") => self.firmware = Firmware::Legacy,
            ("firmware", "legacy-no-ethernet") => self.firmware = Firmware::LegacyNoEthernet,
            ("firmware", _) => {
                return Err(Error::invalid(
                    "expected modern, legacy or legacy-no-ethernet firmware",
                ))
            }
            ("axes", "3" | "4" | "5" | "6") => self.axes = usize::from(value.as_bytes()[0] - b'0'),
            ("axes", _) => return Err(Error::invalid("simulator axes must be 3 to 6")),
            ("position", "lettered") => self.position_lettered = true,
            ("position", "comma") => self.position_lettered = false,
            ("position", _) => {
                return Err(Error::invalid(format!(
                    "simulator option position must be lettered or comma, not {value}"
                )))
            }
            _ => return Err(Error::invalid(format!("unknown simulator option {key}"))),
        }
        Ok(())
    }
}

/// `F A J S E` of one motion group.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    f: f64,
    a: f64,
    j: f64,
    s: f64,
    e: f64,
}

// ASSUMPTION: the power-on values are not stated; the G-code page's example values
// (`G01 F1500 A15000 J550000 S100 E100`) are used for the arms, and the `M210` example values
// (`F2000 A4000 J800000 S30 E30`) for the extra axes.
const ARM_DEFAULT: Motion = Motion {
    f: 1500.0,
    a: 15_000.0,
    j: 550_000.0,
    s: 100.0,
    e: 100.0,
};
const AXIS_DEFAULT: Motion = Motion {
    f: 2000.0,
    a: 4000.0,
    j: 800_000.0,
    s: 30.0,
    e: 30.0,
};

/// Configuration of axis 4, 5 or 6 (`M60`/`M61`/`M62`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct AxisCfg {
    enabled: bool,
    min: Option<f64>,
    max: Option<f64>,
    home: f64,
}

const AXIS_OFF: AxisCfg = AxisCfg {
    enabled: false,
    min: None,
    max: None,
    home: 0.0,
};

/// Everything the robot keeps in permanent memory.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    motion: Motion,
    axis_motion: [Motion; 3],
    axes: [AxisCfg; 3],
    z_limit: Option<f64>,
    estop: Option<(u8, u8)>,
    ip: [u8; 4],
    mac: [u8; 6],
    dns: [u8; 4],
    gateway: [u8; 4],
    subnet: [u8; 4],
}

impl Settings {
    fn factory() -> Settings {
        Settings {
            motion: ARM_DEFAULT,
            axis_motion: [AXIS_DEFAULT; 3],
            axes: [AXIS_OFF; 3],
            z_limit: None,
            estop: None,
            // Site example values.
            ip: [192, 168, 1, 98],
            mac: [2, 23, 34, 45, 56, 67],
            dns: [192, 168, 1, 1],
            gateway: [192, 168, 1, 1],
            subnet: [255, 255, 255, 0],
        }
    }
}

/// The geometric path of a move in base coordinates.
#[derive(Clone, Debug, PartialEq)]
enum Path {
    Line {
        from: [f64; 3],
        to: [f64; 3],
    },
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
        z: f64,
        to: [f64; 3],
    },
}

impl Path {
    fn length(&self) -> f64 {
        match self {
            Path::Line { from, to } => distance(*from, *to),
            Path::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }

    fn end(&self) -> [f64; 3] {
        match self {
            Path::Line { to, .. } | Path::Arc { to, .. } => *to,
        }
    }

    fn at(&self, d: f64) -> [f64; 3] {
        let len = self.length();
        if len <= 0.0 || d >= len {
            return self.end();
        }
        let k = (d / len).max(0.0);
        match self {
            Path::Line { from, to } => [
                from[0] + (to[0] - from[0]) * k,
                from[1] + (to[1] - from[1]) * k,
                from[2] + (to[2] - from[2]) * k,
            ],
            Path::Arc {
                center,
                radius,
                start,
                sweep,
                z,
                ..
            } => {
                let angle = start + sweep * k;
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                    *z,
                ]
            }
        }
    }

    /// The arc from `start` around `center` to `end`; equal start and end give a full turn.
    fn arc(start: [f64; 3], center: [f64; 2], end: [f64; 2], counter_clockwise: bool) -> Path {
        let radius = (start[0] - center[0]).hypot(start[1] - center[1]);
        let a0 = (start[1] - center[1]).atan2(start[0] - center[0]);
        let a1 = (end[1] - center[1]).atan2(end[0] - center[0]);
        let same_point = (start[0] - end[0]).hypot(start[1] - end[1]) < 1e-6;
        let turn = if same_point {
            TAU
        } else if counter_clockwise {
            (a1 - a0).rem_euclid(TAU)
        } else {
            (a0 - a1).rem_euclid(TAU)
        };
        Path::Arc {
            center,
            radius,
            start: a0,
            sweep: if counter_clockwise { turn } else { -turn },
            z: start[2],
            to: [end[0], end[1], start[2]],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Work {
    Move {
        path: Path,
        profile: Profile,
        /// Axis 4/5/6 positions at the end of the move (they arrive with the arms).
        aux: [f64; 3],
    },
    Home,
    Dwell,
}

#[derive(Clone, Debug, PartialEq)]
struct Active {
    seq: u64,
    link: LinkId,
    work: Work,
    start: Micros,
    end: Micros,
}

#[derive(Clone, Debug, PartialEq)]
struct Queued {
    seq: u64,
    link: LinkId,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt {
    Stop,
    Pause,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AnalogReport {
    period: Micros,
    next: Micros,
    link: LinkId,
}

/// `M100`: automatic `Position:` reports.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PositionReport {
    /// 1: while moving plus the final position; 2: always.
    mode: u8,
    period: Micros,
    next: Micros,
    link: LinkId,
}

#[derive(Default)]
struct Counters {
    commands_executed: u64,
    moves_completed: u64,
    errors: u64,
    queue_overflows: u64,
    overlong_lines: u64,
    lines_lost_while_booting: u64,
    queue_cleared: u64,
    /// Times a command switched an output on (from off), counted per output.
    outputs_switched_on: u64,
}

pub(crate) struct RobotXs {
    size: Size,
    volume: Volume,
    quirks: Quirks,

    saved: Settings,
    s: Settings,

    homed: bool,
    at_home_switch: bool,
    motors_on: bool,
    absolute: bool,
    pos: [f64; 3],
    /// Axis 4, 5, 6 (W, U, V).
    aux: [f64; 3],
    /// Working origin (`M206`): X, Y, Z, W, U, V.
    origin: [f64; 6],
    /// Outputs 0–7 as a fraction of full scale: 0 or 1 when driven as digital outputs (`D`),
    /// the PWM duty when driven with `P` (8-bit `M03` or 16-bit `M04`).
    duty: [f64; 8],
    digital_in: [bool; 6],
    analog_in: [u16; 2],
    digital_reports: [Option<LinkId>; 6],
    analog_reports: [Option<AnalogReport>; 2],
    /// RS232, RS485, USB1: open, baud.
    ports: [(bool, u32); 3],
    ethernet: (bool, u16),
    position_report: Option<PositionReport>,

    queue: VecDeque<Queued>,
    active: Option<Active>,
    halted: Option<Halt>,
    rebooting_until: Option<Micros>,
    counters: Counters,
}

impl RobotXs {
    pub fn new(size: Size, quirks: Quirks, start_homed: bool) -> RobotXs {
        let volume = size.volume();
        let mut s = Settings::factory();
        for axis in s.axes.iter_mut().take(quirks.axes - 3) {
            axis.enabled = true;
        }
        let mut robot = RobotXs {
            size,
            volume,
            quirks,
            saved: s.clone(),
            s,
            homed: false,
            at_home_switch: false,
            motors_on: true,
            absolute: true,
            // ASSUMPTION: at power-on the arms rest at the home pose, but the robot does not
            // trust it until `G28` has run.
            pos: [0.0, 0.0, volume.home_z],
            aux: [0.0; 3],
            origin: [0.0; 6],
            duty: [0.0; 8],
            digital_in: [false; 6],
            analog_in: [0; 2],
            digital_reports: [None; 6],
            analog_reports: [None; 2],
            ports: [(false, 115_200), (false, 115_200), (false, 115_200)],
            ethernet: (false, 8080),
            position_report: None,
            queue: VecDeque::new(),
            active: None,
            halted: None,
            rebooting_until: None,
            counters: Counters::default(),
        };
        if start_homed {
            robot.arrive_home();
        }
        robot
    }

    fn ok(&self, cmd: &Queued, out: &mut Outbox) {
        out.reply(cmd.link, cmd.seq, "Ok");
    }

    fn error(&mut self, cmd: &Queued, out: &mut Outbox, text: &str) {
        self.counters.errors += 1;
        out.reply(cmd.link, cmd.seq, text);
    }

    fn home_pos(&self) -> [f64; 3] {
        [0.0, 0.0, self.volume.home_z]
    }

    fn position_at(&self, now: Micros) -> [f64; 3] {
        match &self.active {
            Some(Active {
                work: Work::Move { path, profile, .. },
                start,
                ..
            }) => {
                let t = now.saturating_sub(*start) as f64 / 1e6;
                path.at(profile.distance_at(t))
            }
            _ => self.pos,
        }
    }

    /// The enabled extra axes, in W, U, V order, with their positions.
    fn enabled_aux(&self) -> Vec<(char, f64)> {
        ['W', 'U', 'V']
            .into_iter()
            .zip(self.aux)
            .zip(self.s.axes)
            .filter(|(_, cfg)| cfg.enabled)
            .map(|(axis, _)| axis)
            .collect()
    }

    /// `x,y,z[,w][,u][,v]` with two decimals (site, `G93`).
    fn comma_position(&self, now: Micros) -> String {
        let p = self.position_at(now);
        let mut parts: Vec<String> = p.iter().map(|v| fmt2(*v)).collect();
        parts.extend(self.enabled_aux().into_iter().map(|(_, v)| fmt2(v)));
        parts.join(",")
    }

    /// `X30.4 Y90 Z-800 W50 U90` (site, `Position` on the useful-commands page).
    fn lettered_position(&self, now: Micros) -> String {
        let p = self.position_at(now);
        let mut parts = vec![
            format!("X{}", fmt_short(p[0])),
            format!("Y{}", fmt_short(p[1])),
            format!("Z{}", fmt_short(p[2])),
        ];
        parts.extend(
            self.enabled_aux()
                .into_iter()
                .map(|(axis, v)| format!("{axis}{}", fmt_short(v))),
        );
        parts.join(" ")
    }

    /// `Position:x,y,z[,w][,u][,v]` (site, `M100`).
    fn position_line(&self, now: Micros) -> String {
        format!("Position:{}", self.comma_position(now))
    }

    fn arrive_home(&mut self) {
        self.pos = self.home_pos();
        self.homed = true;
        self.at_home_switch = true;
        self.motors_on = true;
        for i in 0..3 {
            if self.s.axes[i].enabled {
                self.aux[i] = self.s.axes[i].home;
            }
        }
    }

    fn start_home(&mut self, t: Micros, cmd: &Queued) {
        let seconds = distance(self.pos, self.home_pos()) / HOME_SPEED + HOME_SETTLE;
        self.homed = false;
        self.motors_on = true;
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Home,
            start: t,
            end: t + secs_to_micros(seconds),
        });
    }

    fn start_dwell(&mut self, t: Micros, cmd: &Queued, millis: f64) {
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Dwell,
            start: t,
            end: t + secs_to_micros(millis / 1000.0),
        });
    }

    /// Start a move along `path`; the extra axes travel alongside and are timed by the
    /// longer of the two.
    // ASSUMPTION: the arms and the extra axes share one trapezoid (jerk is not modelled);
    // speed and acceleration above the specification are run at the specification.
    fn start_move(&mut self, t: Micros, cmd: &Queued, path: Path, aux: [f64; 3]) {
        let m = self.s.motion;
        let turn = self
            .aux
            .iter()
            .zip(aux)
            .map(|(from, to)| (to - from).abs())
            .fold(0.0, f64::max);
        let length = path.length().max(turn);
        let profile = Profile::plan(length, m.f.min(MAX_SPEED), m.a.min(MAX_ACCEL), m.s, m.e);
        let end = t + secs_to_micros(profile.duration());
        self.at_home_switch = false;
        self.motors_on = true;
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Move { path, profile, aux },
            start: t,
            end,
        });
    }

    fn pump(&mut self, t: Micros, out: &mut Outbox) {
        while self.active.is_none() && self.halted.is_none() && self.rebooting_until.is_none() {
            let Some(cmd) = self.queue.pop_front() else {
                break;
            };
            self.counters.commands_executed += 1;
            let before = self.duty;
            self.execute(t, &cmd, out);
            self.counters.outputs_switched_on += before
                .iter()
                .zip(self.duty.iter())
                .filter(|(was, now)| **was <= 0.0 && **now > 0.0)
                .count() as u64;
        }
    }

    /// Interrupt whatever runs (stop, pause, reset); its `Ok` is never sent.
    fn abort_active(&mut self, now: Micros) {
        let here = self.position_at(now);
        if let Some(active) = self.active.take() {
            match active.work {
                Work::Move { .. } => self.pos = here,
                Work::Home => self.homed = false,
                Work::Dwell => {}
            }
        }
    }

    fn power_on_reset(&mut self) {
        // ASSUMPTION: the saved settings are loaded at start-up; outputs are off and every
        // automatic report is off.
        self.s = self.saved.clone();
        self.homed = false;
        self.at_home_switch = false;
        self.motors_on = true;
        self.absolute = true;
        self.origin = [0.0; 6];
        self.duty = [0.0; 8];
        self.digital_reports = [None; 6];
        self.analog_reports = [None; 2];
        self.position_report = None;
        self.queue.clear();
        self.active = None;
        self.halted = None;
    }

    fn next_event(&self) -> Option<Micros> {
        let mut next: Option<Micros> = self.rebooting_until;
        let mut consider = |t: Micros| next = Some(next.map_or(t, |n: Micros| n.min(t)));
        if let Some(active) = &self.active {
            consider(active.end);
        }
        for report in self.analog_reports.iter().flatten() {
            consider(report.next);
        }
        if let Some(report) = &self.position_report {
            consider(report.next);
        }
        next
    }

    fn fire(&mut self, t: Micros, out: &mut Outbox) {
        if self.rebooting_until.is_some_and(|at| at <= t) {
            self.rebooting_until = None;
            self.power_on_reset();
            return;
        }
        if let Some(active) = self.active.clone() {
            if active.end <= t {
                self.active = None;
                match &active.work {
                    Work::Move { path, aux, .. } => {
                        self.pos = path.end();
                        self.aux = *aux;
                        self.counters.moves_completed += 1;
                        // Site: `M100 A1` adds the final position when a move completes.
                        if let Some(report) = self.position_report.filter(|r| r.mode == 1) {
                            out.report(report.link, self.position_line(active.end));
                        }
                    }
                    Work::Home => self.arrive_home(),
                    Work::Dwell => {}
                }
                // Site (Termite guide): `Ok` when the move or the homing has finished.
                out.reply(active.link, active.seq, "Ok");
                self.pump(active.end, out);
                return;
            }
        }
        if let Some(report) = self.position_report {
            if report.next <= t {
                let moving = matches!(
                    self.active,
                    Some(Active {
                        work: Work::Move { .. },
                        ..
                    })
                );
                if report.mode == 2 || moving {
                    out.report(report.link, self.position_line(t));
                }
                self.position_report = Some(PositionReport {
                    next: report.next + report.period,
                    ..report
                });
                return;
            }
        }
        for i in 0..2 {
            if let Some(report) = self.analog_reports[i] {
                if report.next <= t {
                    out.report(report.link, format!("A{i} V{}", self.analog_in[i]));
                    self.analog_reports[i] = Some(AnalogReport {
                        next: report.next + report.period,
                        ..report
                    });
                }
            }
        }
    }

    fn state_word(&self) -> &'static str {
        match (&self.halted, &self.active) {
            (Some(Halt::Stop), _) => "Stop",
            (Some(Halt::Pause), _) => "Pause",
            (None, Some(active)) if active.work == Work::Dwell => "Wait",
            (None, Some(_)) => "Running",
            (None, None) => "Free",
        }
    }

    // ───────────────────────── text commands ─────────────────────────

    fn text_command(&mut self, now: Micros, cmd: &Queued, out: &mut Outbox) {
        match cmd.text.as_str() {
            "IsDelta" => out.reply(cmd.link, cmd.seq, "YesDelta"),
            // The reply to `Disconnect` is not documented; nothing is sent.
            "Disconnect" => {}
            "Infor" => {
                // The older D800 builds used these configurable labels. A model string
                // alone cannot identify firmware behavior or authorize a profile change.
                let model = match (self.size, self.quirks.firmware) {
                    (Size::D800, Firmware::LegacyNoEthernet) => "Model: DELTA_XS_V4_D800".into(),
                    (Size::D800, Firmware::Legacy) => "Model: DELTA_XS_V6_D800".into(),
                    _ => format!("Model: DELTA_XS_V5_{}", self.size.label()),
                };
                for text in [
                    "@IMWI Technology",
                    "Main_board_version: V2.0",
                    match self.quirks.firmware {
                        Firmware::LegacyNoEthernet => "Firmware_version: V0.97",
                        // The port fix shipped without a firmware version bump.
                        Firmware::Legacy | Firmware::Modern => "Firmware_version: V0.99",
                    },
                    model.as_str(),
                ] {
                    out.reply(cmd.link, cmd.seq, text);
                }
            }
            // Site: the example identity, without a prefix.
            "IMEI" => out.reply(cmd.link, cmd.seq, "0004-0000-0000-0012"),
            "Position" => {
                let reply = if self.quirks.position_lettered {
                    self.lettered_position(now)
                } else {
                    self.comma_position(now)
                };
                out.reply(cmd.link, cmd.seq, reply);
            }
            // ASSUMPTION: the position minus the working origin, in the form of `Position`.
            "PositionOffset" => {
                let p = self.position_at(now);
                let r = [
                    p[0] - self.origin[0],
                    p[1] - self.origin[1],
                    p[2] - self.origin[2],
                ];
                let reply = if self.quirks.position_lettered {
                    format!(
                        "X{} Y{} Z{}",
                        fmt_short(r[0]),
                        fmt_short(r[1]),
                        fmt_short(r[2])
                    )
                } else {
                    format!("{},{},{}", fmt2(r[0]), fmt2(r[1]), fmt2(r[2]))
                };
                out.reply(cmd.link, cmd.seq, reply);
            }
            // The arm geometry is not published: the angles cannot be computed.
            "Angle" => {
                let text = commands::NOT_SIMULATED;
                self.error(cmd, out, text)
            }
            // ASSUMPTION: a digit is 1 while the arm rests on its home sensor (straight after
            // `G28`) and 0 otherwise.
            "HTs" => {
                let digits = if self.at_home_switch { "111" } else { "000" };
                out.reply(cmd.link, cmd.seq, digits);
            }
            "Emergency:Stop" | "Emergency:Pause" => {
                // Site: both interrupt the current move; the queue is not cleared.
                self.abort_active(now);
                let (halt, reply) = if cmd.text == "Emergency:Stop" {
                    (Halt::Stop, "Delta:Stop")
                } else {
                    (Halt::Pause, "Delta:Pause")
                };
                self.halted = Some(halt);
                out.reply(cmd.link, cmd.seq, reply);
            }
            "Emergency:Resume" => {
                // Site: `Delta:Resume`; queued commands may run, the interrupted one does not.
                self.halted = None;
                out.reply(cmd.link, cmd.seq, "Delta:Resume");
                self.pump(now, out);
            }
            "Emergency:Reset" => {
                self.abort_active(now);
                self.queue.clear();
                self.digital_reports = [None; 6];
                self.analog_reports = [None; 2];
                self.position_report = None;
                out.reply(cmd.link, cmd.seq, "Delta:Reset");
                self.rebooting_until = Some(now + RESET_DELAY + BOOT_TIME);
            }
            "Robot:QueueClear" | "Queue:Clear" => {
                let alternate = self.quirks.firmware == Firmware::LegacyNoEthernet;
                if (cmd.text == "Queue:Clear") != alternate {
                    out.reply(cmd.link, cmd.seq, "Unknown:Gcode!");
                    return;
                }
                // Only the waiting commands are discarded. A running move goes on.
                self.counters.queue_cleared += self.queue.len() as u64;
                self.queue.clear();
                self.ok(cmd, out);
            }
            // ASSUMPTION: text that is not a known command (`Feedback:` included, whose form
            // is unclear) is ignored without a reply.
            _ => {}
        }
    }
}

impl Device for RobotXs {
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox) {
        if self.rebooting_until.is_some() {
            self.counters.lines_lost_while_booting += 1;
            return;
        }
        if line.chars().count() > MAX_LINE {
            self.counters.overlong_lines += 1;
            return;
        }
        let text = line.trim();
        let cmd = Queued {
            seq,
            link: from,
            text: text.to_string(),
        };
        if text.starts_with('G') || text.starts_with('M') {
            // ASSUMPTION: while stopped or paused, G-code waits in the queue without a reply
            // until `Emergency:Resume` (the site says queued commands may then run).
            let waiting = self.queue.len() + usize::from(self.active.is_some());
            if waiting >= QUEUE_DEPTH {
                self.counters.queue_overflows += 1;
                return;
            }
            self.queue.push_back(cmd);
            self.pump(now, out);
        } else {
            self.text_command(now, &cmd, out);
        }
    }

    fn poll(&mut self, now: Micros, out: &mut Outbox) {
        while let Some(t) = self.next_event().filter(|t| *t <= now) {
            self.fire(t, out);
        }
    }

    fn deadline(&self) -> Option<Micros> {
        self.next_event()
    }

    fn snapshot(&self, now: Micros) -> serde_json::Value {
        let p = self.position_at(now);
        let m = self.s.motion;
        let target = match &self.active {
            Some(Active {
                work: Work::Move { path, .. },
                ..
            }) => path.end(),
            _ => self.pos,
        };
        let enabled: Vec<bool> = self.s.axes.iter().map(|a| a.enabled).collect();
        json!({
            "kind": "robot",
            "profile": self.size.id(),
            "homed": self.homed,
            "homing": matches!(self.active, Some(Active { work: Work::Home, .. })),
            "moving": matches!(self.active, Some(Active { work: Work::Move { .. }, .. })),
            "state": self.state_word(),
            "position": { "x": p[0], "y": p[1], "z": p[2],
                          "w": self.aux[0], "u": self.aux[1], "v": self.aux[2] },
            "target": { "x": target[0], "y": target[1], "z": target[2] },
            "axesEnabled": { "w": enabled[0], "u": enabled[1], "v": enabled[2] },
            "absolute": self.absolute,
            "stopped": self.halted.is_some(),
            "rebooting": self.rebooting_until.is_some(),
            "motorsEnabled": self.motors_on,
            "motion": { "f": m.f, "a": m.a, "j": m.j, "s": m.s, "e": m.e },
            "origin": { "x": self.origin[0], "y": self.origin[1], "z": self.origin[2] },
            "zLimit": self.s.z_limit,
            "workspace": {
                "topRadius": self.volume.top_radius,
                "bottomRadius": self.volume.bottom_radius,
                "zTop": self.volume.top_z,
                "zBottom": self.volume.bottom_z,
                "zHome": self.volume.home_z,
            },
            "outputs": {
                "digital": self.duty.map(|d| d > 0.0),
                "duty": self.duty,
            },
            "inputs": { "digital": self.digital_in, "analog": self.analog_in },
            "queueLength": self.queue.len() + usize::from(self.active.is_some()),
            "robot": {
                "outputsSwitchedOn": self.counters.outputs_switched_on,
                "commandsExecuted": self.counters.commands_executed,
                "movesCompleted": self.counters.moves_completed,
                "errors": self.counters.errors,
                "queueOverflows": self.counters.queue_overflows,
                "overlongLines": self.counters.overlong_lines,
                "linesLostWhileBooting": self.counters.lines_lost_while_booting,
                "queueCleared": self.counters.queue_cleared,
            },
        })
    }

    fn set_input(&mut self, _now: Micros, name: &str, value: f64, out: &mut Outbox) -> Result<()> {
        let index =
            |max: usize| -> Option<usize> { name[1..].parse::<usize>().ok().filter(|i| *i < max) };
        let bad = || {
            Error::invalid(format!(
                "Delta X S inputs are I0..I5 and A0..A1, not {name}"
            ))
        };
        match name.chars().next() {
            Some('I') => {
                let i = index(6).ok_or_else(bad)?;
                let level = value != 0.0;
                if self.digital_in[i] != level {
                    self.digital_in[i] = level;
                    // Site: inputs that serve an enabled emergency stop send no reports.
                    let estop = self
                        .s
                        .estop
                        .is_some_and(|(a, b)| usize::from(a) == i || usize::from(b) == i);
                    if let (Some(link), false) = (self.digital_reports[i], estop) {
                        out.report(link, format!("I{i} V{}", u8::from(level)));
                    }
                }
                Ok(())
            }
            Some('A') => {
                let i = index(2).ok_or_else(bad)?;
                // Site: raw 12-bit value.
                self.analog_in[i] = value.clamp(0.0, 4095.0).round() as u16;
                Ok(())
            }
            _ => Err(bad()),
        }
    }
}
