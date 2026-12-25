//! Delta X 3 (firmware 1.08) and Delta X 2 robots.
//!
//! Sources, in the order `docs/reference/devices/README.md` ranks them: `robot-x3.md`,
//! `robot-x2.md`, `robot-useful-commands.md` (the maker's site), then the firmware reviews
//! kept with the legacy app, then `docs/product-brief.md` §6.1. Everything else is marked
//! `ASSUMPTION` and listed in `ASSUMPTIONS.md`.
//!
//! Shared model: text commands are answered at once; `G`/`M` lines go into a FIFO (depth 50)
//! and run one at a time, each answered when it completes.

mod commands;
mod text;

use crate::device::{secs_to_micros, Device, LinkId, Micros, Outbox, MS};
use crate::motion::{distance, Delta, Profile};
use deltax_contract::{Error, Result};
use serde_json::json;
use std::collections::VecDeque;

/// Planner queue depth (firmware review: 50 commands; a full queue drops lines silently).
const QUEUE_DEPTH: usize = 50;
/// Longest accepted line (firmware review: input longer than 80 characters is cleared).
const MAX_LINE: usize = 80;
/// Delta X 2 sends `Ok` this long before a move ends (timing review), unless `M504 E0`.
const EARLY_OK: Micros = 50 * MS;
/// `Emergency:Reset` restarts the controller 100 ms after the reply (firmware review).
const RESET_DELAY: Micros = 100 * MS;
// ASSUMPTION: the controller needs 1.5 s to boot after a reset; lines sent meanwhile are lost.
const BOOT_TIME: Micros = 1_500 * MS;
// ASSUMPTION: the Delta X 3 planner lowers a move whose peak speed would exceed 3000 mm/s
// (the real limit is the motor step rate and is not documented); such a move reports
// `Replace F… A… J… S… E…` before its `Ok`.
const X3_SPEED_LIMIT: f64 = 3000.0;
// ASSUMPTION: an un-homed robot rests with all three upper arms horizontal (joint angle 0°,
// the pose robot-x3.md gives as X0 Y0 Z-360.46).
const PARKED_ANGLES: [f64; 3] = [0.0; 3];
/// Joint angles may not exceed this (firmware review: joint upper limit 90°).
const MAX_JOINT_ANGLE: f64 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    X3,
    X2,
}

/// Choices where the sources disagree (README "Open conflicts"). Defaults follow the site;
/// each can be flipped with `?key=value` after the model id (see `lib.rs`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quirks {
    /// `Position` as `X.. Y.. Z.. W..` (true) or `x,y,z` (false).
    pub position_lettered: bool,
    /// `M501` resets to factory defaults and `M502` loads the saved settings (true), or the
    /// other way round (false).
    pub m501_factory: bool,
    /// `Ok` for a move arrives about 50 ms before the move ends.
    pub ok_early: bool,
    /// `G2` runs clockwise seen from +Z (true) or counter-clockwise (false).
    pub g2_clockwise: bool,
    /// `Infor` is answered.
    pub infor: bool,
    /// `Emergency:Stop/Pause/Resume/Reset` are understood. Delta X 2 firmware before
    /// February 2024 ignores them without a word, and so has no software stop.
    pub emergency: bool,
    /// The Z of the home pose (mm): each robot's own differs a little from the drawing's.
    pub home_z: Option<f64>,
}

impl Quirks {
    pub fn for_model(model: Model) -> Quirks {
        match model {
            Model::X3 => Quirks {
                position_lettered: false,
                m501_factory: true,
                ok_early: false,
                g2_clockwise: false,
                infor: true,
                emergency: true,
                home_z: None,
            },
            // `position` and `infor` follow a real Delta X 2 on USB (2026-12-03): `Position`
            // answered `0.00,0.00,-238.00`, `Infor` got no answer.
            Model::X2 => Quirks {
                position_lettered: false,
                m501_factory: false,
                ok_early: true,
                g2_clockwise: true,
                infor: false,
                // The current firmware; `?emergency=ignore` is the one before February 2024
                // (observed on a real robot, 2026-12-03).
                emergency: true,
                home_z: None,
            },
        }
    }

    /// Apply one `key=value` override.
    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        let flag = |on: &str, off: &str| -> Result<bool> {
            if value == on {
                Ok(true)
            } else if value == off {
                Ok(false)
            } else {
                Err(Error::invalid(format!(
                    "simulator option {key} must be {on} or {off}, not {value}"
                )))
            }
        };
        match key {
            "position" => self.position_lettered = flag("lettered", "comma")?,
            "m501" => self.m501_factory = flag("factory", "load")?,
            "ok" => self.ok_early = flag("early", "end")?,
            "g2" => self.g2_clockwise = flag("cw", "ccw")?,
            "infor" => self.infor = flag("reply", "silent")?,
            "emergency" => self.emergency = flag("reply", "ignore")?,
            "home" => {
                self.home_z = match value.parse::<f64>() {
                    Ok(z) if (-1000.0..0.0).contains(&z) => Some(z),
                    _ => {
                        return Err(Error::invalid(format!(
                            "simulator option home must be a Z below 0 (mm), not {value}"
                        )))
                    }
                }
            }
            _ => return Err(Error::invalid(format!("unknown simulator option {key}"))),
        }
        Ok(())
    }
}

/// Servo axis configuration (`M60`/`M61`/`M62`).
#[derive(Clone, Debug, PartialEq)]
struct AxisCfg {
    max: f64,
    min: f64,
    home: f64,
    min_pulse: u32,
    max_pulse: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct Ethernet {
    on: bool,
    ip: [u8; 4],
    port: u16,
    mac: [u8; 6],
    dns: [u8; 4],
    gateway: [u8; 4],
    subnet: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MotionParams {
    /// Speed, mm/s.
    f: f64,
    /// Acceleration, mm/s².
    a: f64,
    /// Jerk, mm/s³ (Delta X 3 only; kept and reported, not used for timing).
    j: f64,
    /// Start speed, mm/s.
    vs: f64,
    /// End speed, mm/s.
    ve: f64,
}

/// Everything `M500` stores.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    motion: MotionParams,
    axis_w: AxisCfg,
    axis_u: AxisCfg,
    gripper: AxisCfg,
    uart2: (bool, u32),
    uart3: (bool, u32),
    eth: Ethernet,
    feedback: String,
    address: u8,
    imei: String,
    // Delta X 2 keeps these with its "configurable settings".
    tool: u8,
    offset: Option<[f64; 3]>,
    segment_line: f64,
    segment_arc: f64,
    z_max: Option<f64>,
    linked_device: u8,
}

impl Settings {
    fn factory(model: Model) -> Settings {
        let servo = AxisCfg {
            max: 180.0,
            min: 0.0,
            home: 90.0,
            min_pulse: 500,
            max_pulse: 2500,
        };
        Settings {
            motion: match model {
                // Firmware review: compiled defaults F1000 A10000 J350000 S100 E100.
                Model::X3 => MotionParams {
                    f: 1000.0,
                    a: 10000.0,
                    j: 350_000.0,
                    vs: 100.0,
                    ve: 100.0,
                },
                // Timing review: acceleration 7000, begin/end speed 40.
                // Default speed 600 mm/s: DEFAULT_VELOCITY in the firmware's config.h.
                Model::X2 => MotionParams {
                    f: 600.0,
                    a: 7000.0,
                    j: 0.0,
                    vs: 40.0,
                    ve: 40.0,
                },
            },
            axis_w: servo.clone(),
            axis_u: servo.clone(),
            // Firmware review: gripper range 30° (open) to 125° (closed).
            gripper: AxisCfg {
                max: 125.0,
                min: 30.0,
                home: 30.0,
                ..servo
            },
            uart2: (true, 115_200),
            uart3: (true, 115_200),
            // Firmware review: Ethernet enabled, 192.168.0.100:8844.
            eth: Ethernet {
                on: true,
                ip: [192, 168, 0, 100],
                port: 8844,
                mac: [0x00, 0x1A, 0xA0, 0x12, 0x34, 0x56],
                dns: [192, 168, 0, 1],
                gateway: [192, 168, 0, 1],
                subnet: [255, 255, 0, 0],
            },
            feedback: "Ok".to_string(),
            address: 0,
            imei: match model {
                Model::X3 => "0002-0000-0001".to_string(),
                Model::X2 => "0004-0000-0000-0012".to_string(),
            },
            tool: 0,
            offset: None,
            segment_line: 20.0,
            segment_arc: 10.0,
            z_max: None,
            linked_device: 0,
        }
    }
}

/// The geometric path of a move, in user base coordinates.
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

    /// The point `d` millimetres along the path.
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
}

#[derive(Clone, Debug, PartialEq)]
enum Work {
    Move {
        path: Path,
        profile: Profile,
        /// `Replace …` line sent before the `Ok` (Delta X 3).
        notice: Option<String>,
    },
    Home,
    Dwell,
}

/// The command in flight.
#[derive(Clone, Debug, PartialEq)]
struct Active {
    seq: u64,
    link: LinkId,
    work: Work,
    start: Micros,
    end: Micros,
    /// When the completion reply is due; `None` once it has been sent.
    ok_due: Option<Micros>,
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

#[derive(Default)]
struct Counters {
    commands_executed: u64,
    moves_completed: u64,
    errors: u64,
    queue_overflows: u64,
    overlong_lines: u64,
    lines_lost_while_booting: u64,
    /// Times a command switched the end effector on (an on and off between two looks at
    /// the snapshot is counted too).
    tool_switched_on: u64,
}

pub(crate) struct Robot {
    model: Model,
    quirks: Quirks,
    geometry: Delta,
    /// User Z = kinematic Z − `z_shift` (Delta X 3: 68 mm, firmware review).
    z_shift: f64,
    home_angles: [f64; 3],
    home_pos: [f64; 3],
    xy_radius: f64,
    z_span: f64,
    home_speed: f64,
    speed_cap: f64,

    saved: Settings,
    s: Settings,

    homed: bool,
    at_home_switch: bool,
    motors_on: bool,
    absolute: bool,
    pos: [f64; 3],
    w: f64,
    u: f64,
    /// Delta X 3 working origin (`M206`), not saved.
    origin: Option<[f64; 3]>,
    z_safe: Option<f64>,
    min_move: f64,
    tool: u8,
    tool_on: bool,
    tool_value: f64,
    digital_out: [bool; 4],
    pwm: [u32; 2],
    digital_in: [bool; 4],
    analog_in: [u16; 2],
    digital_reports: [Option<LinkId>; 4],
    analog_reports: [Option<AnalogReport>; 2],
    temperature_target: Option<f64>,
    ok_at_end: bool,

    queue: VecDeque<Queued>,
    active: Option<Active>,
    halted: Option<Halt>,
    rebooting_until: Option<Micros>,
    counters: Counters,
}

impl Robot {
    pub fn new(model: Model, quirks: Quirks, start_homed: bool) -> Robot {
        let (geometry, z_shift, home_angles, xy_radius, z_span, home_speed, speed_cap, min_move) =
            match model {
                // Firmware review: F 290, E 105, RF 120, RE 340, Z span 450, XY radius 170,
                // home angles −34.442/−34.892/−35.092°, homing speed 16°/s. Minimum move 0.1 mm
                // (site, `M361` default).
                Model::X3 => (
                    Delta {
                        f: 290.0,
                        e: 105.0,
                        rf: 120.0,
                        re: 340.0,
                    },
                    68.0,
                    [-34.442, -34.892, -35.092],
                    170.0,
                    450.0,
                    16.0,
                    20_000.0,
                    0.1,
                ),
                // Product brief §6.3: rf 120, re 340.5, f 290, e 106.7; speed limited to
                // 900 mm/s; minimum move 0.2 mm (timing review).
                // Home angle −33.472° (firmware review; a real robot reports Z−238.00 after
                // `G28`, 2026-12-03). ASSUMPTION: Z span 402 mm, XY radius 170 mm and homing
                // speed 50°/s (not in the documents).
                Model::X2 => (
                    Delta {
                        f: 290.0,
                        e: 106.7,
                        rf: 120.0,
                        re: 340.5,
                    },
                    0.0,
                    [-33.472; 3],
                    170.0,
                    402.0,
                    50.0,
                    900.0,
                    0.2,
                ),
            };
        let to_user = |k: [f64; 3]| [k[0], k[1], k[2] - z_shift];
        let home_angles = quirks
            .home_z
            .and_then(|z| geometry.inverse([0.0, 0.0, z + z_shift]))
            .unwrap_or(home_angles);
        let home_pos = to_user(geometry.forward(home_angles).unwrap_or([0.0, 0.0, -230.0]));
        let parked = to_user(
            geometry
                .forward(PARKED_ANGLES)
                .unwrap_or([0.0, 0.0, -290.0]),
        );
        let s = Settings::factory(model);
        let mut robot = Robot {
            model,
            quirks,
            geometry,
            z_shift,
            home_angles,
            home_pos,
            xy_radius,
            z_span,
            home_speed,
            speed_cap,
            saved: s.clone(),
            s,
            homed: false,
            at_home_switch: false,
            motors_on: true,
            absolute: true,
            // Timing review: the Delta X 2 does not need homing and takes its power-on pose
            // for the home pose. The Delta X 3 does not know where it is until `G28`.
            pos: match model {
                Model::X3 => parked,
                Model::X2 => home_pos,
            },
            w: 0.0,
            u: 0.0,
            origin: None,
            z_safe: None,
            min_move,
            tool: 0,
            tool_on: false,
            tool_value: 0.0,
            digital_out: [false; 4],
            pwm: [0; 2],
            digital_in: [false; 4],
            analog_in: [0; 2],
            digital_reports: [None; 4],
            analog_reports: [None; 2],
            temperature_target: None,
            ok_at_end: false,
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

    // ───────────────────────── helpers ─────────────────────────

    fn feedback(&self) -> String {
        self.s.feedback.clone()
    }

    fn ok(&mut self, cmd: &Queued, out: &mut Outbox) {
        let text = self.feedback();
        out.reply(cmd.link, cmd.seq, text);
    }

    fn error(&mut self, cmd: &Queued, out: &mut Outbox, text: &str) {
        self.counters.errors += 1;
        out.reply(cmd.link, cmd.seq, text);
    }

    fn to_kinematic(&self, p: [f64; 3]) -> [f64; 3] {
        [p[0], p[1], p[2] + self.z_shift]
    }

    fn to_user(&self, k: [f64; 3]) -> [f64; 3] {
        [k[0], k[1], k[2] - self.z_shift]
    }

    /// Where the platform is at `now` (interpolated along a running move).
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

    fn angles_at(&self, now: Micros) -> [f64; 3] {
        self.geometry
            .inverse(self.to_kinematic(self.position_at(now)))
            .unwrap_or(PARKED_ANGLES)
    }

    /// The working origin that absolute targets are relative to.
    fn work_origin(&self) -> Option<[f64; 3]> {
        match self.model {
            Model::X3 => self.origin,
            Model::X2 => self.s.offset,
        }
    }

    /// Reach check for a target in user base coordinates. `Err` holds the error line(s) the
    /// firmware prints.
    fn check_target(&self, p: [f64; 3]) -> std::result::Result<(), Vec<&'static str>> {
        let k = self.to_kinematic(p);
        let home_k = self.to_kinematic(self.home_pos);
        let radius_ok = p[0] * p[0] + p[1] * p[1] <= self.xy_radius * self.xy_radius + 1e-9;
        let angles = self.geometry.inverse(k);
        let joints_ok = angles.is_some_and(|a| {
            a.iter()
                .zip(self.home_angles)
                .all(|(angle, home)| *angle >= home - 1e-4 && *angle <= MAX_JOINT_ANGLE)
        });
        match self.model {
            // ASSUMPTION: error texts are not on the site; they are the strings the reviewed
            // firmware prints for each rejected target.
            Model::X3 => {
                if k[2] < -self.z_span {
                    Err(vec![
                        "Unknown:DesiredPoint.Z is lower than the moving area!",
                    ])
                } else if k[2] > home_k[2] + 1e-6 {
                    Err(vec![
                        "Unknown:DesiredPoint.Z is upper than the moving area!",
                    ])
                } else if !radius_ok {
                    Err(vec!["Unknown:DesiredPoint.XY is outside the moving area!"])
                } else if angles.is_none() {
                    Err(vec!["Error:Invalid XYZ target kinematics."])
                } else if !joints_ok {
                    // The firmware prints both lines for a joint-limit rejection.
                    Err(vec![
                        "Unknown:DesiredPoint is outside the moving area!",
                        "Unknown:DesiredAngle is outside the moving area!",
                    ])
                } else {
                    Ok(())
                }
            }
            // ASSUMPTION: the site gives no error text for the Delta X 2; this is the line the
            // reviewed firmware prints for every target it refuses.
            Model::X2 => {
                let below_z_max = self.s.z_max.is_none_or(|z_max| p[2] <= z_max + 1e-9);
                if k[2] < -self.z_span || !radius_ok || !joints_ok || !below_z_max {
                    Err(vec!["Unknown:DesiredPoint is outside the moving area!"])
                } else {
                    Ok(())
                }
            }
        }
    }

    fn arrive_home(&mut self) {
        self.pos = self.home_pos;
        self.homed = true;
        self.at_home_switch = true;
        self.motors_on = true;
        if self.model == Model::X3 {
            // Site: W and U servos go to their configured home angles.
            self.w = self.s.axis_w.home;
            self.u = self.s.axis_u.home;
        }
    }

    /// Seconds a `G28` takes from the current pose: seek the switches, back off 10°, approach
    /// again at half speed (firmware review).
    fn homing_seconds(&self) -> f64 {
        let angles = self
            .geometry
            .inverse(self.to_kinematic(self.pos))
            .unwrap_or(PARKED_ANGLES);
        let seek = angles
            .iter()
            .zip(self.home_angles)
            .map(|(a, h)| (a - h).abs())
            .fold(0.0, f64::max);
        seek / self.home_speed + 10.0 / self.home_speed + 10.0 / (self.home_speed / 2.0)
    }

    fn start_home(&mut self, t: Micros, cmd: &Queued) {
        let end = t + secs_to_micros(self.homing_seconds());
        if self.model == Model::X3 {
            // The XYZ reference is unknown until homing has finished.
            self.homed = false;
        }
        self.motors_on = true;
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Home,
            start: t,
            end,
            ok_due: Some(end),
        });
    }

    fn start_dwell(&mut self, t: Micros, cmd: &Queued, millis: f64) {
        let end = t + secs_to_micros(millis / 1000.0);
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Dwell,
            start: t,
            end,
            ok_due: Some(end),
        });
    }

    /// Start a move along `path`. `ack_now` (Delta X 2 `S` word) means the completion reply
    /// has already been sent.
    fn start_move(&mut self, t: Micros, cmd: &Queued, path: Path, ack_now: bool) {
        let m = self.s.motion;
        let (vs, ve) = match self.model {
            // Site: S and E are limited to max(F − 2, 0).
            Model::X3 => {
                let edge = (m.f - 2.0).max(0.0);
                (m.vs.min(edge), m.ve.min(edge))
            }
            Model::X2 => (m.vs, m.vs),
        };
        // Jerk is not modelled: a trapezoid is used for both robots.
        let mut profile = Profile::plan(path.length(), m.f, m.a, vs, ve);
        let mut notice = None;
        if self.model == Model::X3 && profile.vp > X3_SPEED_LIMIT {
            let factor = profile.vp / X3_SPEED_LIMIT;
            profile = profile.slowed(factor);
            notice = Some(format!(
                "Replace F{} A{} J{} S{} E{}",
                crate::parse::fixed(profile.vp, 3),
                crate::parse::fixed(profile.a, 3),
                crate::parse::fixed(m.j / factor.powi(3), 3),
                crate::parse::fixed(profile.vs, 3),
                crate::parse::fixed(profile.ve, 3),
            ));
        }
        let end = t + secs_to_micros(profile.duration());
        let early = self.model == Model::X2 && self.quirks.ok_early && !self.ok_at_end;
        let ok_due = if ack_now {
            None
        } else if early {
            Some(end.saturating_sub(EARLY_OK).max(t))
        } else {
            Some(end)
        };
        self.at_home_switch = false;
        self.motors_on = true;
        self.active = Some(Active {
            seq: cmd.seq,
            link: cmd.link,
            work: Work::Move {
                path,
                profile,
                notice,
            },
            start: t,
            end,
            ok_due,
        });
    }

    /// Run queued commands until one takes time (or the queue is empty).
    fn pump(&mut self, t: Micros, out: &mut Outbox) {
        while self.active.is_none() && self.halted.is_none() && self.rebooting_until.is_none() {
            let Some(cmd) = self.queue.pop_front() else {
                break;
            };
            self.counters.commands_executed += 1;
            let was_on = self.tool_on;
            match self.model {
                Model::X3 => self.execute_x3(t, &cmd, out),
                Model::X2 => self.execute_x2(t, &cmd, out),
            }
            if self.tool_on && !was_on {
                self.counters.tool_switched_on += 1;
            }
        }
    }

    /// Interrupt whatever is in flight (stop, pause, reset). Its completion reply is not sent.
    fn abort_active(&mut self, now: Micros) {
        let here = self.position_at(now);
        if let Some(active) = self.active.take() {
            match active.work {
                Work::Move { .. } => self.pos = here,
                // An interrupted homing leaves the reference unknown.
                Work::Home => self.homed = false,
                Work::Dwell => {}
            }
        }
    }

    fn power_on_reset(&mut self) {
        // Site (X3): saved settings are loaded at start-up. Product brief (X2): the EEPROM is
        // not loaded automatically at boot.
        let mut settings = match self.model {
            Model::X3 => self.saved.clone(),
            Model::X2 => Settings::factory(Model::X2),
        };
        // The completion text and the identity are stored apart from the settings block.
        settings.feedback = self.saved.feedback.clone();
        settings.imei = self.saved.imei.clone();
        settings.address = self.saved.address;
        self.s = settings;
        self.homed = false;
        self.at_home_switch = false;
        self.motors_on = true;
        self.absolute = true;
        self.origin = None;
        self.z_safe = None;
        self.min_move = if self.model == Model::X3 { 0.1 } else { 0.2 };
        self.tool = 0;
        self.tool_on = false;
        self.tool_value = 0.0;
        self.digital_out = [false; 4];
        self.pwm = [0; 2];
        self.digital_reports = [None; 4];
        self.analog_reports = [None; 2];
        self.temperature_target = None;
        self.ok_at_end = false;
        self.queue.clear();
        self.active = None;
        self.halted = None;
    }

    /// The earliest pending event.
    fn next_event(&self) -> Option<Micros> {
        let mut next: Option<Micros> = self.rebooting_until;
        let mut consider = |t: Micros| next = Some(next.map_or(t, |n: Micros| n.min(t)));
        if let Some(active) = &self.active {
            consider(active.ok_due.map_or(active.end, |ok| ok.min(active.end)));
        }
        for report in self.analog_reports.iter().flatten() {
            consider(report.next);
        }
        next
    }

    /// Handle everything scheduled for exactly `t`.
    fn fire(&mut self, t: Micros, out: &mut Outbox) {
        if self.rebooting_until.is_some_and(|at| at <= t) {
            self.rebooting_until = None;
            self.power_on_reset();
            if self.model == Model::X3 {
                // Firmware review: the controller prints this on its USB port after start-up.
                out.serial("Init Success!", None);
            }
            return;
        }
        if let Some(active) = self.active.clone() {
            let early_ok = active.ok_due.is_some_and(|ok| ok <= t && ok < active.end);
            if early_ok {
                let text = self.feedback();
                out.reply(active.link, active.seq, text);
                if let Some(a) = self.active.as_mut() {
                    a.ok_due = None;
                }
                return;
            }
            if active.end <= t {
                self.active = None;
                match &active.work {
                    Work::Move { path, notice, .. } => {
                        self.pos = path.end();
                        self.counters.moves_completed += 1;
                        if let (Some(notice), Some(_)) = (notice, active.ok_due) {
                            out.reply(active.link, active.seq, notice.clone());
                        }
                    }
                    Work::Home => self.arrive_home(),
                    Work::Dwell => {}
                }
                if active.ok_due.is_some() {
                    let text = self.feedback();
                    out.reply(active.link, active.seq, text);
                }
                self.pump(active.end, out);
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
            (Some(Halt::Pause), _) if self.model == Model::X2 => "Pause",
            (Some(_), _) => "Stop",
            (None, Some(active)) => match active.work {
                Work::Dwell => "Wait",
                // Site spelling for Delta X 2: `Almostdone`.
                _ if self.model == Model::X2 && active.ok_due.is_none() => "Almostdone",
                _ => "Running",
            },
            (None, None) => "Free",
        }
    }

    fn model_id(&self) -> &'static str {
        match self.model {
            Model::X3 => "delta-x-3",
            Model::X2 => "delta-x-2",
        }
    }
}

impl Device for Robot {
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox) {
        if self.rebooting_until.is_some() {
            self.counters.lines_lost_while_booting += 1;
            return;
        }
        // ASSUMPTION: a line longer than 80 characters is lost as a whole, without a reply
        // (the firmware clears its buffer when it grows beyond 80 characters; what the tail
        // of such a line does depends on timing).
        if line.chars().count() > MAX_LINE {
            self.counters.overlong_lines += 1;
            return;
        }
        let mut text = line.trim();
        if self.model == Model::X3 {
            // Firmware review: optional legacy length check `G93 &3`.
            if let Some(index) = text.rfind('&').filter(|i| *i > 0) {
                let claimed: usize = text[index + 1..].trim().parse().unwrap_or(0);
                let body = text[..index].trim_end();
                if claimed != body.chars().count() {
                    self.counters.errors += 1;
                    out.reply(from, seq, "Unknown:LostGcode!");
                    return;
                }
                text = body;
            }
        }
        if text.starts_with('G') || text.starts_with('M') {
            // Delta X 2 answers G-code with the halt state instead of queueing it.
            // ASSUMPTION (not on the site): taken from the firmware's behaviour.
            if self.model == Model::X2 {
                if let Some(halt) = self.halted {
                    out.reply(
                        from,
                        seq,
                        match halt {
                            Halt::Stop => "Delta:Stop",
                            Halt::Pause => "Delta:Pause",
                        },
                    );
                    return;
                }
            }
            let in_flight = self.queue.len() + usize::from(self.active.is_some());
            if in_flight >= QUEUE_DEPTH {
                // Firmware review: a queue insertion failure is not reported.
                self.counters.queue_overflows += 1;
                return;
            }
            self.queue.push_back(Queued {
                seq,
                link: from,
                text: text.to_string(),
            });
            self.pump(now, out);
        } else {
            let cmd = Queued {
                seq,
                link: from,
                text: text.to_string(),
            };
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
        let origin = self.work_origin().unwrap_or([0.0; 3]);
        let target = match &self.active {
            Some(Active {
                work: Work::Move { path, .. },
                ..
            }) => path.end(),
            _ => self.pos,
        };
        json!({
            "kind": "robot",
            "profile": self.model_id(),
            "homed": self.homed,
            "homing": matches!(self.active, Some(Active { work: Work::Home, .. })),
            "moving": matches!(self.active, Some(Active { work: Work::Move { .. }, .. })),
            "state": self.state_word(),
            "position": { "x": p[0], "y": p[1], "z": p[2], "w": self.w, "u": self.u },
            "target": { "x": target[0], "y": target[1], "z": target[2] },
            "angles": self.angles_at(now),
            "absolute": self.absolute,
            "stopped": self.halted.is_some(),
            "rebooting": self.rebooting_until.is_some(),
            "motorsEnabled": self.motors_on,
            "motion": { "f": m.f, "a": m.a, "j": m.j, "s": m.vs, "e": m.ve },
            "origin": { "enabled": self.work_origin().is_some(),
                        "x": origin[0], "y": origin[1], "z": origin[2] },
            "zSafe": self.z_safe,
            "minMove": self.min_move,
            "endEffector": self.tool,
            "outputs": {
                "digital": self.digital_out,
                "pwm": self.pwm,
                "tool": self.tool_on,
                "toolValue": self.tool_value,
            },
            "inputs": { "digital": self.digital_in, "analog": self.analog_in },
            "queueLength": self.queue.len() + usize::from(self.active.is_some()),
            "feedback": self.s.feedback,
            "robot": {
                "commandsExecuted": self.counters.commands_executed,
                "movesCompleted": self.counters.moves_completed,
                "errors": self.counters.errors,
                "queueOverflows": self.counters.queue_overflows,
                "overlongLines": self.counters.overlong_lines,
                "linesLostWhileBooting": self.counters.lines_lost_while_booting,
                "toolSwitchedOn": self.counters.tool_switched_on,
            },
        })
    }

    fn set_input(&mut self, _now: Micros, name: &str, value: f64, out: &mut Outbox) -> Result<()> {
        let index =
            |max: usize| -> Option<usize> { name[1..].parse::<usize>().ok().filter(|i| *i < max) };
        match name.chars().next() {
            Some('I') => {
                let i = index(4).ok_or_else(|| Error::invalid(format!("no input {name}")))?;
                let level = value != 0.0;
                if self.digital_in[i] != level {
                    self.digital_in[i] = level;
                    if let Some(link) = self.digital_reports[i] {
                        out.report(link, format!("I{i} V{}", u8::from(level)));
                    }
                }
                Ok(())
            }
            Some('A') => {
                let i = index(2).ok_or_else(|| Error::invalid(format!("no input {name}")))?;
                self.analog_in[i] = value.clamp(0.0, 1023.0).round() as u16;
                Ok(())
            }
            _ => Err(Error::invalid(format!(
                "robot inputs are I0..I3 and A0..A1, not {name}"
            ))),
        }
    }
}
