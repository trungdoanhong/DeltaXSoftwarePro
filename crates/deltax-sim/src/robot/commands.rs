//! `G`/`M` command execution for the two robots.
//!
//! A command is run when it reaches the head of the planner queue. It either answers at once
//! or starts something that takes time (move, homing, dwell) and answers when that ends.

use super::{AnalogReport, AxisCfg, Model, Path, Queued, Robot, Settings};
use crate::device::{Micros, Outbox, MS};
use crate::parse::{fixed, fmt2, int_in, parse_gline, GLine};
use std::f64::consts::TAU;

pub(super) const UNKNOWN_GCODE: &str = "Unknown:Gcode!";
/// Site: reply of `G93`, `Position`, `PositionOffset` and `Angle` before homing (Delta X 3).
pub(super) const NOT_HOMED_QUERY: &str = "Error:XYZ position is unknown; home with G28";
// ASSUMPTION: the site does not give the remaining Delta X 3 error texts; these are the
// strings the reviewed firmware prints.
const NOT_HOMED_MOVE: &str = "Error:XYZ position is unknown; home with G28 before moving.";
const INVALID_PARAMETER: &str = "Error:Invalid G-code parameter.";
const BAD_KINEMATICS: &str = "Error:Invalid XYZ target kinematics.";
const BAD_ARC: &str = "Unknown:Incorrect move point!";
const ETHERNET_OFF: &str = "Unknown:ETHERNET not open!";
const NO_END_EFFECTOR: &str = "Unknown:There is no End_Effector!";
// ASSUMPTION: an arc end point may be up to 0.5 mm off the circle defined by its start and
// centre before the Delta X 3 rejects it.
const ARC_TOLERANCE: f64 = 0.5;
/// Delta X 2: `M204 A` is limited to this (timing review).
const X2_MAX_ACCEL: f64 = 30_000.0;
// ASSUMPTION: the simulated Delta X 2 hot end sits at 25 °C until a target is set, and then
// reaches the target at once.
const AMBIENT_TEMPERATURE: f64 = 25.0;

/// How a command ended.
enum Done {
    /// Send the completion text now.
    Ok,
    /// Nothing more to send (a data reply was sent, or the command has no reply).
    Silent,
    /// Something was started; the completion text follows when it ends.
    Started,
}

enum Reject {
    /// Unknown command.
    Unknown,
    /// Known command, bad parameters.
    Invalid,
    /// Specific error line(s).
    Lines(Vec<&'static str>),
}

type Exec = Result<Done, Reject>;

fn line(text: &'static str) -> Reject {
    Reject::Lines(vec![text])
}

/// Split "unknown command" from "bad parameters".
fn parse(text: &str) -> Result<GLine, Reject> {
    let first = text.split_whitespace().next().unwrap_or("");
    if parse_gline(first).is_none() {
        return Err(Reject::Unknown);
    }
    parse_gline(text).ok_or(Reject::Invalid)
}

/// Delta X 2: commands for the device on the external UART port (conveyor `M310`–`M313`,
/// slider `M320`–`M323`, `M330`). The robot passes the line on as it is and does not answer,
/// so the arguments are not checked (they are bare numbers such as `M310 1`).
fn forwarded_x2(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or("");
    matches!(
        parse_gline(first),
        Some(GLine {
            letter: 'M',
            code: 310..=313 | 320..=323 | 330,
            ..
        })
    )
}

/// Only letters from `allowed`, none twice except those in `repeatable`.
fn allow(g: &GLine, allowed: &str, repeatable: &str) -> Result<(), Reject> {
    if g.only(allowed) && g.no_duplicates_except(repeatable) {
        Ok(())
    } else {
        Err(Reject::Invalid)
    }
}

/// An optional whole number in `lo..=hi`.
fn opt_int(g: &GLine, letter: char, lo: f64, hi: f64) -> Result<Option<f64>, Reject> {
    match g.get(letter) {
        Some(v) if int_in(v, lo, hi) => Ok(Some(v)),
        Some(_) => Err(Reject::Invalid),
        None => Ok(None),
    }
}

/// A required whole number in `lo..=hi`.
fn need_int(g: &GLine, letter: char, lo: f64, hi: f64) -> Result<f64, Reject> {
    opt_int(g, letter, lo, hi)?.ok_or(Reject::Invalid)
}

/// Required bytes (0–255), one per letter.
fn need_bytes<const N: usize>(g: &GLine, letters: [char; N]) -> Result<[u8; N], Reject> {
    let mut bytes = [0u8; N];
    for (slot, letter) in bytes.iter_mut().zip(letters) {
        *slot = need_int(g, letter, 0.0, 255.0)? as u8;
    }
    Ok(bytes)
}

fn dotted(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

fn comma2(p: [f64; 3]) -> String {
    format!("{},{},{}", fmt2(p[0]), fmt2(p[1]), fmt2(p[2]))
}

/// The arc from `start` around `center` to `end` in the XY plane. Equal start and end give a
/// full circle.
fn arc_path(start: [f64; 3], center: [f64; 2], end: [f64; 2], counter_clockwise: bool) -> Path {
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

impl Robot {
    pub(super) fn execute_x3(&mut self, t: Micros, cmd: &Queued, out: &mut Outbox) {
        let result = parse(&cmd.text).and_then(|g| self.run_x3(t, cmd, &g, out));
        self.finish(cmd, out, result);
    }

    pub(super) fn execute_x2(&mut self, t: Micros, cmd: &Queued, out: &mut Outbox) {
        // ASSUMPTION: the Delta X 2 answers every line it cannot use with `Unknown:Gcode!`
        // (the site gives no error text for this robot).
        let result = if forwarded_x2(&cmd.text) {
            Ok(Done::Silent)
        } else {
            parse(&cmd.text).and_then(|g| self.run_x2(t, cmd, &g, out))
        };
        self.finish(cmd, out, result);
    }

    fn finish(&mut self, cmd: &Queued, out: &mut Outbox, result: Exec) {
        match result {
            Ok(Done::Ok) => self.ok(cmd, out),
            Ok(Done::Silent | Done::Started) => {}
            Err(Reject::Unknown) => self.error(cmd, out, UNKNOWN_GCODE),
            Err(Reject::Invalid) => match self.model {
                Model::X3 => self.error(cmd, out, INVALID_PARAMETER),
                Model::X2 => self.error(cmd, out, UNKNOWN_GCODE),
            },
            Err(Reject::Lines(lines)) => {
                self.counters.errors += 1;
                for text in lines {
                    out.reply(cmd.link, cmd.seq, text);
                }
            }
        }
    }

    // ───────────────────────── shared pieces ─────────────────────────

    /// The XYZ target of a move line in base coordinates: absolute words are relative to the
    /// working origin, missing axes stay where they are.
    fn cartesian_target(&self, g: &GLine, axes: &[char]) -> [f64; 3] {
        let origin = self.work_origin().unwrap_or([0.0; 3]);
        let mut p = self.pos;
        for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if !axes.contains(&letter) {
                continue;
            }
            if let Some(v) = g.get(letter) {
                p[i] = if self.absolute {
                    v + origin[i]
                } else {
                    self.pos[i] + v
                };
            }
        }
        p
    }

    /// Reach check along a whole path (arcs are sampled every few degrees).
    fn check_path(&self, path: &Path) -> Result<(), Reject> {
        let length = path.length();
        let samples = match path {
            Path::Line { .. } => 1,
            Path::Arc { sweep, .. } => (sweep.abs().to_degrees() / 5.0).ceil().max(1.0) as usize,
        };
        for i in 1..=samples {
            let p = path.at(length * i as f64 / samples as f64);
            self.check_target(p).map_err(Reject::Lines)?;
        }
        Ok(())
    }

    /// Run `path`, or answer at once when it is shorter than the minimum move.
    fn run_path(&mut self, t: Micros, cmd: &Queued, path: Path, acked: bool) -> Exec {
        // ASSUMPTION: a move shorter than the minimum distance is not executed (the position
        // does not change) and is answered at once.
        if path.length() < self.min_move - 1e-9 {
            return Ok(if acked { Done::Silent } else { Done::Ok });
        }
        self.start_move(t, cmd, path, acked);
        Ok(Done::Started)
    }

    fn line_to(&mut self, t: Micros, cmd: &Queued, to: [f64; 3], acked: bool) -> Exec {
        let from = self.pos;
        self.run_path(t, cmd, Path::Line { from, to }, acked)
    }

    /// Joint angles of a `G6` line: absolute or relative like XYZ.
    fn joint_target(&self, g: &GLine) -> Option<[f64; 3]> {
        let mut angles = self.geometry.inverse(self.to_kinematic(self.pos))?;
        for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if let Some(v) = g.get(letter) {
                angles[i] = if self.absolute { v } else { angles[i] + v };
            }
        }
        let k = self.geometry.forward(angles)?;
        Some(self.to_user(k))
    }

    fn save(&mut self) {
        self.saved = self.s.clone();
    }

    /// Back to factory settings. The identity and the completion text are kept.
    fn factory_reset(&mut self) {
        let mut fresh = Settings::factory(self.model);
        fresh.feedback = self.s.feedback.clone();
        fresh.address = self.s.address;
        fresh.imei = self.s.imei.clone();
        match self.model {
            // Site: the defaults are also written to the EEPROM.
            Model::X3 => self.saved = fresh.clone(),
            // ASSUMPTION: the Delta X 2 does not rewrite its EEPROM on a factory reset (the
            // site does not say).
            Model::X2 => {}
        }
        self.load(fresh);
    }

    fn load(&mut self, settings: Settings) {
        self.s = settings;
        match self.model {
            // Site: both `M501` and `M502` clear the working origin and the XYZ reference.
            Model::X3 => {
                self.origin = None;
                self.homed = false;
                self.at_home_switch = false;
            }
            Model::X2 => self.tool = self.s.tool,
        }
    }

    /// `M500` / `M501` / `M502`.
    fn storage_command(&mut self, code: u32) {
        let factory = match code {
            501 => self.quirks.m501_factory,
            502 => !self.quirks.m501_factory,
            _ => {
                self.save();
                return;
            }
        };
        if factory {
            self.factory_reset();
        } else {
            self.load(self.saved.clone());
        }
    }

    // ───────────────────────── Delta X 3 ─────────────────────────

    fn run_x3(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) -> Exec {
        match (g.letter, g.code) {
            ('G', 0 | 1) => self.x3_linear(t, cmd, g),
            ('G', 2 | 3) => self.x3_arc(t, cmd, g),
            ('G', 4) => {
                allow(g, "P", "")?;
                // Site: P is required, 0–4294967295 ms.
                let millis = need_int(g, 'P', 0.0, 4_294_967_295.0)?;
                self.start_dwell(t, cmd, millis);
                Ok(Done::Started)
            }
            ('G', 6) => self.x3_joint(t, cmd, g),
            ('G', 28) => {
                allow(g, "", "")?;
                self.start_home(t, cmd);
                Ok(Done::Started)
            }
            ('G', 90 | 91) => {
                allow(g, "", "")?;
                self.absolute = g.code == 90;
                Ok(Done::Ok)
            }
            ('G', 93) => {
                allow(g, "", "")?;
                if !self.homed {
                    return Err(line(NOT_HOMED_QUERY));
                }
                out.reply(cmd.link, cmd.seq, comma2(self.pos));
                Ok(Done::Silent)
            }
            ('M', 3 | 4) => self.x3_output_on(g),
            ('M', 5) => self.x3_output_off(g, true),
            // ASSUMPTION (firmware review, not on the site): `M06 D<n>` switches a digital
            // output off, like `M05 D<n>`.
            ('M', 6) => self.x3_output_off(g, false),
            ('M', 7) => self.x3_read_inputs(cmd, g, out),
            ('M', 8) => self.x3_auto_report(t, cmd, g),
            ('M', 9) => {
                allow(g, "A", "")?;
                let a = need_int(g, 'A', 0.0, 1.0)? as usize;
                self.analog_reports[a] = None;
                Ok(Done::Ok)
            }
            ('M', 43 | 44) => {
                allow(g, "AB", "")?;
                let on = need_int(g, 'A', 0.0, 1.0)? == 1.0;
                let baud = need_int(g, 'B', 1200.0, 3_000_000.0)? as u32;
                if g.code == 43 {
                    self.s.uart2 = (on, baud);
                } else {
                    self.s.uart3 = (on, baud);
                }
                self.persist_ports();
                Ok(Done::Ok)
            }
            ('M', 50) => {
                allow(g, "A", "")?;
                self.s.eth.on = need_int(g, 'A', 0.0, 1.0)? == 1.0;
                self.persist_ports();
                Ok(Done::Ok)
            }
            ('M', 51) => {
                allow(g, "B", "")?;
                self.s.eth.port = need_int(g, 'B', 1.0, 65535.0)? as u16;
                self.persist_ports();
                Ok(Done::Ok)
            }
            ('M', 52) => {
                allow(g, "ABCDEF", "")?;
                self.s.eth.mac = need_bytes(g, ['A', 'B', 'C', 'D', 'E', 'F'])?;
                self.persist_ports();
                Ok(Done::Ok)
            }
            ('M', 53..=56) => {
                allow(g, "ABCD", "")?;
                let address = need_bytes(g, ['A', 'B', 'C', 'D'])?;
                let eth = &mut self.s.eth;
                match g.code {
                    53 => eth.ip = address,
                    54 => eth.dns = address,
                    55 => eth.gateway = address,
                    _ => eth.subnet = address,
                }
                self.persist_ports();
                Ok(Done::Ok)
            }
            ('M', 57) => {
                allow(g, "", "")?;
                if !self.s.eth.on {
                    // ASSUMPTION: the site does not show the reply while Ethernet is
                    // disabled; this is the text the reviewed firmware prints.
                    return Err(line(ETHERNET_OFF));
                }
                let reply = format!("IP:{}", dotted(&self.s.eth.ip));
                out.reply(cmd.link, cmd.seq, reply);
                Ok(Done::Silent)
            }
            ('M', 58) => {
                allow(g, "", "")?;
                let e = &self.s.eth;
                let reply = if e.on {
                    let mac: Vec<String> = e.mac.iter().map(u8::to_string).collect();
                    format!(
                        "Ethernet:On;Ip:{};Port:{};Mac:{};Dns:{};Gateway:{};Subnet:{}",
                        dotted(&e.ip),
                        e.port,
                        mac.join("-"),
                        dotted(&e.dns),
                        dotted(&e.gateway),
                        dotted(&e.subnet),
                    )
                } else {
                    // ASSUMPTION: the disabled form is not on the site; the reviewed firmware
                    // prints this.
                    "Ethernet:Off".to_string()
                };
                out.reply(cmd.link, cmd.seq, reply);
                Ok(Done::Silent)
            }
            ('M', 60..=62) => {
                let pulses = g.code != 62;
                allow(g, if pulses { "PQHAB" } else { "PQH" }, "")?;
                let current = match g.code {
                    60 => &self.s.axis_w,
                    61 => &self.s.axis_u,
                    _ => &self.s.gripper,
                };
                let next = axis_config(g, current, pulses)?;
                match g.code {
                    60 => self.s.axis_w = next,
                    61 => self.s.axis_u = next,
                    _ => self.s.gripper = next,
                }
                // Site: saved to the EEPROM at once.
                self.saved.axis_w = self.s.axis_w.clone();
                self.saved.axis_u = self.s.axis_u.clone();
                self.saved.gripper = self.s.gripper.clone();
                Ok(Done::Ok)
            }
            ('M', 84) => {
                allow(g, "", "")?;
                // Site: motors off clears the XYZ reference.
                self.motors_on = false;
                self.homed = false;
                self.at_home_switch = false;
                Ok(Done::Ok)
            }
            ('M', 85) => {
                allow(g, "", "")?;
                self.motors_on = true;
                Ok(Done::Ok)
            }
            ('M', 203) => {
                allow(g, "S", "")?;
                self.s.motion.j = need_int(g, 'S', 1.0, 10_000_000.0)?;
                Ok(Done::Ok)
            }
            ('M', 204) => {
                allow(g, "A", "")?;
                self.s.motion.a = need_int(g, 'A', 1.0, 50_000.0)?;
                Ok(Done::Ok)
            }
            ('M', 205) => {
                allow(g, "S", "")?;
                let edge = need_int(g, 'S', 0.0, 20_000.0)?;
                self.s.motion.vs = edge;
                self.s.motion.ve = edge;
                Ok(Done::Ok)
            }
            ('M', 206) => {
                allow(g, "XYZ", "")?;
                let mut origin = self.origin.unwrap_or([0.0; 3]);
                for (slot, letter) in origin.iter_mut().zip(['X', 'Y', 'Z']) {
                    if let Some(v) = g.get(letter) {
                        *slot = v;
                    }
                }
                // Site: `M206 X0 Y0 Z0` returns to base coordinates.
                self.origin = (origin != [0.0; 3]).then_some(origin);
                Ok(Done::Ok)
            }
            ('M', 207) => {
                allow(g, "Z", "")?;
                // Firmware review: the value is stored but motion does not enforce it.
                self.z_safe = Some(g.get('Z').ok_or(Reject::Invalid)?);
                Ok(Done::Ok)
            }
            ('M', 210) => {
                allow(g, "FAJSE", "")?;
                self.x3_motion_words(g, true)?;
                Ok(Done::Ok)
            }
            ('M', 220) => {
                allow(g, "I", "")?;
                let section = opt_int(g, 'I', 0.0, 3.0)?.unwrap_or(0.0) as u8;
                let reply = self.x3_settings_line(section);
                out.reply(cmd.link, cmd.seq, reply);
                Ok(Done::Silent)
            }
            ('M', 360) => {
                allow(g, "E", "")?;
                self.tool = need_int(g, 'E', 0.0, 2.0)? as u8;
                Ok(Done::Ok)
            }
            ('M', 361) => {
                allow(g, "P", "")?;
                match g.get('P') {
                    Some(p) if (0.1..=1_000_000.0).contains(&p) => self.min_move = p,
                    _ => return Err(Reject::Invalid),
                }
                Ok(Done::Ok)
            }
            ('M', 500..=502) => {
                allow(g, "", "")?;
                self.storage_command(g.code);
                Ok(Done::Ok)
            }
            // Factory and calibration commands (M400…, M420/M421, M609/M610) are deliberately
            // not simulated: they answer like any unknown command.
            _ => Err(Reject::Unknown),
        }
    }

    /// Communication settings are written to the EEPROM as soon as they change (site).
    fn persist_ports(&mut self) {
        self.saved.uart2 = self.s.uart2;
        self.saved.uart3 = self.s.uart3;
        self.saved.eth = self.s.eth.clone();
    }

    /// Validate and apply the modal `F A J S E` words. Nothing changes when one is invalid.
    fn x3_motion_words(&mut self, g: &GLine, jerk: bool) -> Result<(), Reject> {
        let f = opt_int(g, 'F', 1.0, 20_000.0)?;
        let a = opt_int(g, 'A', 1.0, 50_000.0)?;
        let j = if jerk {
            opt_int(g, 'J', 1.0, 10_000_000.0)?
        } else {
            None
        };
        let s = opt_int(g, 'S', 0.0, 20_000.0)?;
        let e = opt_int(g, 'E', 0.0, 20_000.0)?;
        let m = &mut self.s.motion;
        m.f = f.unwrap_or(m.f);
        m.a = a.unwrap_or(m.a);
        m.j = j.unwrap_or(m.j);
        m.vs = s.unwrap_or(m.vs);
        m.ve = e.unwrap_or(m.ve);
        Ok(())
    }

    /// The W and U targets of a move line, checked against the `M60`/`M61` limits.
    fn x3_servo_targets(&self, g: &GLine) -> Result<(f64, f64), Reject> {
        let target =
            |letter: char, now: f64, cfg: &AxisCfg, error: &'static str| match g.get(letter) {
                None => Ok(now),
                Some(v) => {
                    let angle = if self.absolute { v } else { now + v };
                    if angle < cfg.min || angle > cfg.max {
                        Err(line(error))
                    } else {
                        Ok(angle)
                    }
                }
            };
        Ok((
            target(
                'W',
                self.w,
                &self.s.axis_w,
                "Unknown:Axis W is outside the moving area!",
            )?,
            target(
                'U',
                self.u,
                &self.s.axis_u,
                "Unknown:Axis U is outside the moving area!",
            )?,
        ))
    }

    fn x3_linear(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        allow(g, "XYZWUFAJSE", "")?;
        self.x3_motion_words(g, true)?;
        let (w, u) = self.x3_servo_targets(g)?;
        if !(g.has('X') || g.has('Y') || g.has('Z')) {
            // Site: lines that only set parameters or move W/U do not need homing.
            (self.w, self.u) = (w, u);
            return Ok(Done::Ok);
        }
        if !self.homed {
            return Err(line(NOT_HOMED_MOVE));
        }
        let target = self.cartesian_target(g, &['X', 'Y', 'Z']);
        self.check_target(target).map_err(Reject::Lines)?;
        // The servos are written right away; they are not synchronised with the arm.
        (self.w, self.u) = (w, u);
        self.line_to(t, cmd, target, false)
    }

    fn x3_arc(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        allow(g, "IJXYWUFASE", "")?;
        // Site: I and J are both required, also when zero.
        // ASSUMPTION: a missing I or J is answered with `Unknown:Gcode!`.
        let (Some(i), Some(j)) = (g.get('I'), g.get('J')) else {
            return Err(Reject::Unknown);
        };
        self.x3_motion_words(g, false)?;
        let (w, u) = self.x3_servo_targets(g)?;
        if !self.homed {
            return Err(line(NOT_HOMED_MOVE));
        }
        let end = self.cartesian_target(g, &['X', 'Y']);
        let center = [self.pos[0] + i, self.pos[1] + j];
        let radius = i.hypot(j);
        let end_radius = (end[0] - center[0]).hypot(end[1] - center[1]);
        if (end_radius - radius).abs() > ARC_TOLERANCE {
            return Err(line(BAD_ARC));
        }
        // Site: G2 is counter-clockwise and G3 clockwise, seen from +Z.
        let path = arc_path(self.pos, center, [end[0], end[1]], g.code == 2);
        self.check_path(&path)?;
        (self.w, self.u) = (w, u);
        self.run_path(t, cmd, path, false)
    }

    fn x3_joint(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        allow(g, "XYZFAJSE", "")?;
        self.x3_motion_words(g, true)?;
        if !(g.has('X') || g.has('Y') || g.has('Z')) {
            return Ok(Done::Ok);
        }
        if !self.homed {
            return Err(line(NOT_HOMED_MOVE));
        }
        let target = self.joint_target(g).ok_or_else(|| line(BAD_KINEMATICS))?;
        self.check_target(target).map_err(Reject::Lines)?;
        // ASSUMPTION: a joint move is timed as a straight Cartesian move to the same pose
        // (the site only says its motion settings use Cartesian units).
        self.line_to(t, cmd, target, false)
    }

    /// `M03` / `M04`: digital output on, PWM duty, or end effector.
    fn x3_output_on(&mut self, g: &GLine) -> Exec {
        allow(g, "DPWS", "D")?;
        let digital = g.all('D');
        match (digital.is_empty(), g.get('P'), g.get('W'), g.get('S')) {
            (false, None, None, None) => {
                if !digital.iter().all(|d| int_in(*d, 0.0, 4.0)) {
                    return Err(Reject::Invalid);
                }
                for d in digital {
                    match d as usize {
                        // Site: D4 is the end effector selected with `M360`.
                        4 => (self.tool_on, self.tool_value) = (true, 100.0),
                        n => self.digital_out[n] = true,
                    }
                }
            }
            (true, Some(_), Some(_), None) => {
                let p = need_int(g, 'P', 0.0, 1.0)? as usize;
                // Site: `M03` is 8-bit, `M04` is 16-bit.
                let top = if g.code == 3 { 255.0 } else { 65_535.0 };
                self.pwm[p] = need_int(g, 'W', 0.0, top)? as u32;
            }
            (true, None, None, Some(_)) => {
                self.tool_value = need_int(g, 'S', 0.0, 100.0)?;
                self.tool_on = true;
            }
            // Site: D and P must not share a line; W belongs to P only. A bare `M03` selects
            // nothing.
            _ => return Err(Reject::Invalid),
        }
        Ok(Done::Ok)
    }

    /// `M05` (and `M06`): outputs off. A bare `M05` is `M05 D4`.
    fn x3_output_off(&mut self, g: &GLine, bare_allowed: bool) -> Exec {
        allow(g, if bare_allowed { "DP" } else { "D" }, "DP")?;
        let digital = g.all('D');
        let pwm = g.all('P');
        if g.words.is_empty() && !bare_allowed {
            return Err(Reject::Invalid);
        }
        if !digital.iter().all(|d| int_in(*d, 0.0, 4.0))
            || !pwm.iter().all(|p| int_in(*p, 0.0, 1.0))
            || (!digital.is_empty() && !pwm.is_empty())
        {
            return Err(Reject::Invalid);
        }
        if g.words.is_empty() {
            (self.tool_on, self.tool_value) = (false, 0.0);
        }
        for d in digital {
            match d as usize {
                4 => (self.tool_on, self.tool_value) = (false, 0.0),
                n => self.digital_out[n] = false,
            }
        }
        for p in pwm {
            self.pwm[p as usize] = 0;
        }
        Ok(Done::Ok)
    }

    /// `M07`: one data line per input, no completion text.
    fn x3_read_inputs(&mut self, cmd: &Queued, g: &GLine, out: &mut Outbox) -> Exec {
        allow(g, "IA", "IA")?;
        if g.words.is_empty() {
            return Err(Reject::Invalid);
        }
        let valid = g.words.iter().all(|w| match w.letter {
            'I' => int_in(w.value, 0.0, 3.0),
            _ => int_in(w.value, 0.0, 1.0),
        });
        if !valid {
            return Err(Reject::Invalid);
        }
        for w in &g.words {
            let i = w.value as usize;
            let reply = match w.letter {
                'I' => format!("I{i} V{}", u8::from(self.digital_in[i])),
                _ => format!("A{i} V{}", self.analog_in[i]),
            };
            out.reply(cmd.link, cmd.seq, reply);
        }
        Ok(Done::Silent)
    }

    /// `M08`: switch automatic input reports on or off. Reports go to the link that asked.
    fn x3_auto_report(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        allow(g, "IBAC", "")?;
        match (g.get('I'), g.get('B'), g.get('A'), g.get('C')) {
            (Some(_), Some(_), None, None) => {
                let i = need_int(g, 'I', 0.0, 3.0)? as usize;
                let on = need_int(g, 'B', 0.0, 1.0)? == 1.0;
                self.digital_reports[i] = on.then_some(cmd.link);
            }
            (None, None, Some(_), Some(_)) => {
                let a = need_int(g, 'A', 0.0, 1.0)? as usize;
                let c = need_int(g, 'C', 0.0, 4_294_967_295.0)?;
                // Site: C > 50 reports every floor(C / 10) ms, C ≤ 50 switches reports off.
                self.analog_reports[a] = (c > 50.0).then(|| {
                    let period = (c / 10.0).floor() as Micros * MS;
                    AnalogReport {
                        period,
                        next: t + period,
                        link: cmd.link,
                    }
                });
            }
            _ => return Err(Reject::Invalid),
        }
        Ok(Done::Ok)
    }

    /// `M220 I<section>`.
    fn x3_settings_line(&self, section: u8) -> String {
        let axis = |tag: &str, c: &AxisCfg, pulses: bool| {
            let mut text = format!(
                "{tag}P:{} {tag}Q:{} {tag}H:{}",
                fmt2(c.max),
                fmt2(c.min),
                fmt2(c.home)
            );
            if pulses {
                text.push_str(&format!(" {tag}A:{} {tag}B:{}", c.min_pulse, c.max_pulse));
            }
            text
        };
        match section {
            1 => axis("W", &self.s.axis_w, true),
            2 => axis("U", &self.s.axis_u, true),
            3 => axis("G", &self.s.gripper, false),
            _ => {
                let m = self.s.motion;
                format!(
                    "F:{} A:{} J:{} S:{} E:{}",
                    fixed(m.f, 0),
                    fixed(m.a, 0),
                    fixed(m.j, 0),
                    fixed(m.vs, 0),
                    fixed(m.ve, 0)
                )
            }
        }
    }

    // ───────────────────────── Delta X 2 ─────────────────────────

    fn run_x2(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) -> Exec {
        match (g.letter, g.code) {
            ('G', 0 | 1) => {
                self.x2_feed(g);
                let acked = self.x2_tool_word(cmd, g, out);
                if let Some(w) = g.get('W') {
                    self.w = if self.absolute { w } else { self.w + w };
                }
                if !(g.has('X') || g.has('Y') || g.has('Z')) {
                    return Ok(if acked { Done::Silent } else { Done::Ok });
                }
                let target = self.cartesian_target(g, &['X', 'Y', 'Z']);
                self.check_target(target).map_err(Reject::Lines)?;
                self.line_to(t, cmd, target, acked)
            }
            ('G', 2 | 3) => {
                self.x2_feed(g);
                let acked = self.x2_tool_word(cmd, g, out);
                if let Some(w) = g.get('W') {
                    self.w = if self.absolute { w } else { self.w + w };
                }
                let end = self.cartesian_target(g, &['X', 'Y']);
                let center = [
                    self.pos[0] + g.get('I').unwrap_or(0.0),
                    self.pos[1] + g.get('J').unwrap_or(0.0),
                ];
                // Site: G2 is clockwise on this robot (the legacy notes say the opposite).
                // ASSUMPTION: the end point is not checked against the circle; the arc keeps
                // the start radius and the robot ends on the requested point.
                let counter_clockwise = (g.code == 2) != self.quirks.g2_clockwise;
                let path = arc_path(self.pos, center, [end[0], end[1]], counter_clockwise);
                self.check_path(&path)?;
                self.run_path(t, cmd, path, acked)
            }
            ('G', 4) => match g.get('P') {
                Some(millis) if millis >= 0.0 => {
                    self.start_dwell(t, cmd, millis);
                    Ok(Done::Started)
                }
                // ASSUMPTION: a dwell without a time does nothing and is not answered.
                _ => Ok(Done::Silent),
            },
            ('G', 5) => {
                self.x2_feed(g);
                // Site: P and Q are required.
                if !(g.has('P') && g.has('Q')) {
                    return Err(Reject::Unknown);
                }
                // ASSUMPTION: the spline is run as a straight line to its end point (its
                // exact shape and timing are not documented).
                let target = self.cartesian_target(g, &['X', 'Y']);
                self.check_target(target).map_err(Reject::Lines)?;
                self.line_to(t, cmd, target, false)
            }
            ('G', 6) => {
                self.x2_feed(g);
                if !(g.has('X') || g.has('Y') || g.has('Z')) {
                    return Ok(Done::Ok);
                }
                let outside = || line("Unknown:DesiredPoint is outside the moving area!");
                let target = self.joint_target(g).ok_or_else(outside)?;
                self.check_target(target).map_err(Reject::Lines)?;
                // ASSUMPTION: timed as a straight move to the same pose; the P word is ignored.
                self.line_to(t, cmd, target, false)
            }
            ('G', 28) => {
                self.start_home(t, cmd);
                Ok(Done::Started)
            }
            ('G', 90 | 91) => {
                self.absolute = g.code == 90;
                Ok(Done::Ok)
            }
            ('G', 93) => {
                // Site: `<xpos>,<ypos>,<zpos>`. ASSUMPTION: two decimals, no completion text.
                out.reply(cmd.link, cmd.seq, comma2(self.pos));
                Ok(Done::Silent)
            }
            ('M', 3 | 4) => {
                // Site: a bare `M03` equals `M03 S255`.
                self.tool_value = g.get('S').unwrap_or(255.0);
                self.tool_on = true;
                Ok(Done::Ok)
            }
            ('M', 5) => {
                (self.tool_on, self.tool_value) = (false, 0.0);
                Ok(Done::Ok)
            }
            // ASSUMPTION (legacy app, not on the site): `M7 I<n>` reads a digital input and
            // answers `I<n> V<0|1>` without completion text.
            ('M', 7) => {
                for i in g.all('I') {
                    if int_in(i, 0.0, 3.0) {
                        let reply = format!("I{i} V{}", u8::from(self.digital_in[i as usize]));
                        out.reply(cmd.link, cmd.seq, reply);
                    }
                }
                Ok(Done::Silent)
            }
            ('M', 84) => {
                self.motors_on = false;
                self.homed = false;
                self.at_home_switch = false;
                Ok(Done::Ok)
            }
            ('M', 104 | 109) => {
                // ASSUMPTION: `M109` does not wait, because the simulated hot end reaches its
                // target at once.
                if let Some(target) = g.get('S') {
                    self.temperature_target = Some(target);
                }
                Ok(Done::Ok)
            }
            ('M', 105) => {
                let reply = self.temperature_line();
                out.reply(cmd.link, cmd.seq, reply);
                Ok(Done::Silent)
            }
            ('M', 203) => {
                // Answered and ignored: the firmware's handler (`SetMaxVelocity`) is empty.
                // Only F on a move line sets the speed.
                Ok(Done::Ok)
            }
            ('M', 204) => {
                if let Some(accel) = g.get('A') {
                    self.s.motion.a = accel.clamp(1.0, X2_MAX_ACCEL);
                }
                Ok(Done::Ok)
            }
            ('M', 205) => {
                if let Some(edge) = g.get('S') {
                    self.s.motion.vs = edge.max(0.0);
                    self.s.motion.ve = edge.max(0.0);
                }
                Ok(Done::Ok)
            }
            ('M', 206) => {
                let mut offset = self.s.offset.unwrap_or([0.0; 3]);
                for (slot, letter) in offset.iter_mut().zip(['X', 'Y', 'Z']) {
                    if let Some(v) = g.get(letter) {
                        *slot = v;
                    }
                }
                self.s.offset = (offset != [0.0; 3]).then_some(offset);
                Ok(Done::Ok)
            }
            // `M310`–`M313`, `M320`–`M323` and `M330` never get here: see `forwarded_x2`. No
            // device is attached to the external port in the simulator.
            ('M', 331) => {
                if let Some(device) = g.get('R').filter(|r| int_in(*r, 0.0, 2.0)) {
                    self.s.linked_device = device as u8;
                }
                Ok(Done::Ok)
            }
            ('M', 360) => match g.get('E') {
                Some(e) if int_in(e, 0.0, 5.0) => {
                    self.tool = e as u8;
                    self.s.tool = self.tool;
                    Ok(Done::Ok)
                }
                // ASSUMPTION: text printed by the firmware for an unknown tool number.
                _ => Err(line(NO_END_EFFECTOR)),
            },
            ('M', 361 | 362) => {
                if let Some(length) = g.get('P').filter(|p| *p > 0.0) {
                    if g.code == 361 {
                        self.s.segment_line = length;
                    } else {
                        self.s.segment_arc = length;
                    }
                }
                Ok(Done::Ok)
            }
            ('M', 402) => {
                if let Some(z) = g.get('Z') {
                    self.s.z_max = Some(z);
                }
                Ok(Done::Ok)
            }
            ('M', 500..=502) => {
                self.storage_command(g.code);
                Ok(Done::Ok)
            }
            // Timing review: `M504 E0` moves the `Ok` of a move to the end of the move.
            ('M', 504) => {
                if let Some(e) = g.get('E') {
                    self.ok_at_end = e == 0.0;
                }
                Ok(Done::Ok)
            }
            _ => Err(Reject::Unknown),
        }
    }

    /// `F` on a move line is the only motion word of the Delta X 2; it is sticky and limited
    /// to 900 mm/s (timing review).
    fn x2_feed(&mut self, g: &GLine) {
        if let Some(speed) = g.get('F') {
            self.s.motion.f = speed.clamp(1.0, self.speed_cap);
        }
    }

    /// Timing review: `S` on a move line switches the tool on (like `M03 S`) and makes the
    /// robot answer `Ok` at once. Returns whether that happened.
    fn x2_tool_word(&mut self, cmd: &Queued, g: &GLine, out: &mut Outbox) -> bool {
        let Some(value) = g.get('S') else {
            return false;
        };
        self.tool_value = value;
        self.tool_on = true;
        self.ok(cmd, out);
        true
    }

    pub(super) fn temperature_line(&self) -> String {
        let temperature = self.temperature_target.unwrap_or(AMBIENT_TEMPERATURE);
        format!("T:{}", crate::parse::fmt_short(temperature))
    }
}

/// `M60` / `M61` / `M62`: merge the given words into the axis configuration and check it.
fn axis_config(g: &GLine, current: &AxisCfg, pulses: bool) -> Result<AxisCfg, Reject> {
    let mut next = current.clone();
    next.max = g.get('P').unwrap_or(next.max);
    next.min = g.get('Q').unwrap_or(next.min);
    next.home = g.get('H').unwrap_or(next.home);
    if pulses {
        // Site: minimum pulse 36–1056 µs, maximum pulse 1892–2912 µs.
        if let Some(a) = opt_int(g, 'A', 36.0, 1056.0)? {
            next.min_pulse = a as u32;
        }
        if let Some(b) = opt_int(g, 'B', 1892.0, 2912.0)? {
            next.max_pulse = b as u32;
        }
    }
    // Site: 0 ≤ Q < P ≤ 360 and Q ≤ H ≤ P.
    let valid =
        0.0 <= next.min && next.min < next.max && next.max <= 360.0 && next.min <= next.home;
    if valid && next.home <= next.max {
        Ok(next)
    } else {
        Err(Reject::Invalid)
    }
}
