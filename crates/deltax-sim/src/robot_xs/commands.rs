//! `G`/`M` command execution for the Delta X S V5.
//!
//! A command runs when it reaches the head of the queue. It either answers at once or starts
//! something that takes time (move, homing, dwell) and answers `Ok` when that ends.

use super::{AnalogReport, Motion, Path, PositionReport, Queued, RobotXs, Settings};
use crate::device::{Micros, Outbox, MS};
use crate::parse::{fmt2, int_in, parse_gline, GLine};

/// Site: the reply to a missing required word (`M203` without J and so on).
// ASSUMPTION: every malformed or unknown G/M line gets this reply.
pub(super) const GCODE_WRONG: &str = "Unknown:Gcode wrong!";
/// Site: `M08 … P2` (half-duplex RS485) and `M100 … C2`.
const RS485: &str = "Unknown: This function cannot be used on RS485!";
// ASSUMPTION: the texts below are not stated by any page.
const NOT_HOMED: &str = "Unknown:Robot is not homed!";
const OUTSIDE: &str = "Unknown:DesiredPoint is outside the moving area!";
/// The simulator has no arm geometry for this model: joint moves and angles cannot be run.
pub(super) const NOT_SIMULATED: &str = "Unknown:Not available in the simulator (no arm geometry)";
// ASSUMPTION: an arc end point may be up to 0.5 mm off the circle given by its start and
// centre; further off, the arc is refused.
const ARC_TOLERANCE: f64 = 0.5;
// ASSUMPTION: analog reports run at most every 10 ms, and `C0` turns them off.
const MIN_ANALOG_PERIOD: Micros = 10 * MS;

enum Done {
    /// Send `Ok` now.
    Ok,
    /// Nothing more to send (a data reply was sent).
    Silent,
    /// Something was started; `Ok` follows when it ends.
    Started,
}

type Exec = Result<Done, &'static str>;

/// Only letters from `allowed`, none twice except those in `repeatable`.
fn words(g: &GLine, allowed: &str, repeatable: &str) -> Result<(), &'static str> {
    if g.only(allowed) && g.no_duplicates_except(repeatable) {
        Ok(())
    } else {
        Err(GCODE_WRONG)
    }
}

/// Every value of `letter` as an index in `0..=max`.
fn indices(g: &GLine, letter: char, max: f64) -> Result<Vec<usize>, &'static str> {
    g.all(letter)
        .into_iter()
        .map(|v| {
            if int_in(v, 0.0, max) {
                Ok(v as usize)
            } else {
                Err(GCODE_WRONG)
            }
        })
        .collect()
}

fn octets<const N: usize>(g: &GLine, letters: &str) -> Result<[u8; N], &'static str> {
    words(g, letters, "")?;
    let mut out = [0u8; N];
    for (i, letter) in letters.chars().enumerate() {
        match g.get(letter) {
            Some(v) if int_in(v, 0.0, 255.0) => out[i] = v as u8,
            _ => return Err(GCODE_WRONG),
        }
    }
    Ok(out)
}

/// Apply the motion words of a line (`letters`, from `FAJSE`) to a motion group.
// ASSUMPTION: F, A and J must be positive and S and E not negative; the pages give no ranges.
fn motion_words(g: &GLine, letters: &str, m: &mut Motion) -> Result<(), &'static str> {
    let mut next = *m;
    for (letter, slot, positive) in [
        ('F', &mut next.f, true),
        ('A', &mut next.a, true),
        ('J', &mut next.j, true),
        ('S', &mut next.s, false),
        ('E', &mut next.e, false),
    ] {
        if let Some(v) = g.get(letter).filter(|_| letters.contains(letter)) {
            if v < 0.0 || (positive && v == 0.0) {
                return Err(GCODE_WRONG);
            }
            *slot = v;
        }
    }
    *m = next;
    Ok(())
}

impl RobotXs {
    pub(super) fn execute(&mut self, t: Micros, cmd: &Queued, out: &mut Outbox) {
        let result = parse_gline(&cmd.text)
            .ok_or(GCODE_WRONG)
            .and_then(|g| self.run(t, cmd, &g, out));
        match result {
            Ok(Done::Ok) => self.ok(cmd, out),
            Ok(Done::Silent | Done::Started) => {}
            Err(text) => self.error(cmd, out, text),
        }
    }

    fn run(&mut self, t: Micros, cmd: &Queued, g: &GLine, out: &mut Outbox) -> Exec {
        match (g.letter, g.code) {
            ('G', 0 | 1) => self.linear(t, cmd, g),
            ('G', 2 | 3) => self.arc(t, cmd, g),
            ('G', 4) => {
                words(g, "P", "")?;
                match g.get('P') {
                    Some(ms) if ms >= 0.0 => {
                        self.start_dwell(t, cmd, ms);
                        Ok(Done::Started)
                    }
                    _ => Err(GCODE_WRONG),
                }
            }
            ('G', 6) => Err(NOT_SIMULATED),
            ('G', 28) => {
                words(g, "", "")?;
                self.start_home(t, cmd);
                Ok(Done::Started)
            }
            ('G', 90 | 91) => {
                words(g, "", "")?;
                self.absolute = g.code == 90;
                Ok(Done::Ok)
            }
            ('G', 93) => {
                words(g, "", "")?;
                // Model a secondary link. Older builds write G93 only to the primary port.
                if self.quirks.firmware != super::Firmware::Modern {
                    return Ok(Done::Silent);
                }
                // ASSUMPTION: answered before homing too (the arms rest at the home pose).
                out.reply(cmd.link, cmd.seq, self.comma_position(t));
                Ok(Done::Silent)
            }
            ('M', 3 | 4) => self.output_on(g),
            ('M', 5) => {
                words(g, "DP", "DP")?;
                let pins = [indices(g, 'D', 7.0)?, indices(g, 'P', 7.0)?].concat();
                // Site: at least one D or P; a bare M05 does not switch everything off.
                // ASSUMPTION: a bare M05 is refused as a malformed line.
                if pins.is_empty() {
                    return Err(GCODE_WRONG);
                }
                for pin in pins {
                    self.duty[pin] = 0.0;
                }
                Ok(Done::Ok)
            }
            ('M', 7) => {
                words(g, "IA", "IA")?;
                if g.words.is_empty() {
                    return Err(GCODE_WRONG);
                }
                // Check every word before answering any.
                for w in &g.words {
                    let max = if w.letter == 'I' { 5.0 } else { 1.0 };
                    if !int_in(w.value, 0.0, max) {
                        return Err(GCODE_WRONG);
                    }
                }
                // ASSUMPTION: the I/O board answers at once and no `Ok` follows the values.
                for w in &g.words {
                    let i = w.value as usize;
                    let text = if w.letter == 'I' {
                        format!("I{i} V{}", u8::from(self.digital_in[i]))
                    } else {
                        format!("A{i} V{}", self.analog_in[i])
                    };
                    out.reply(cmd.link, cmd.seq, text);
                }
                Ok(Done::Silent)
            }
            ('M', 8) => self.input_reports(t, cmd, g),
            ('M', 40..=42) => {
                words(g, "AB", "")?;
                let open = match g.get('A') {
                    Some(v) if int_in(v, 0.0, 1.0) => v == 1.0,
                    _ => return Err(GCODE_WRONG),
                };
                let port = &mut self.ports[(g.code - 40) as usize];
                port.0 = open;
                if let Some(baud) = g.get('B') {
                    if !int_in(baud, 1.0, 10_000_000.0) {
                        return Err(GCODE_WRONG);
                    }
                    port.1 = baud as u32;
                }
                Ok(Done::Ok)
            }
            ('M', 49) => {
                words(g, "", "")?;
                // Site: four lines and no `Ok`. USB0 is always open.
                let [rs232, rs485, usb1] = self.ports;
                for text in [
                    "USB:1 BAUD:115200".to_string(),
                    format!("RS232:{} BAUD:{}", u8::from(rs232.0), rs232.1),
                    format!("RS485:{} BAUD:{}", u8::from(rs485.0), rs485.1),
                    format!("USB1:{} BAUD:{}", u8::from(usb1.0), usb1.1),
                ] {
                    out.reply(cmd.link, cmd.seq, text);
                }
                Ok(Done::Silent)
            }
            ('M', 50) => {
                words(g, "A", "")?;
                match g.get('A') {
                    Some(v) if int_in(v, 0.0, 1.0) => self.ethernet.0 = v == 1.0,
                    _ => return Err(GCODE_WRONG),
                }
                Ok(Done::Ok)
            }
            ('M', 51) => {
                words(g, "B", "")?;
                match g.get('B') {
                    Some(v) if int_in(v, 1.0, 65535.0) => self.ethernet.1 = v as u16,
                    _ => return Err(GCODE_WRONG),
                }
                Ok(Done::Ok)
            }
            // Site: saved to permanent memory at once.
            ('M', 52) => {
                let mac = octets::<6>(g, "ABCDEF")?;
                self.save_now(|s| s.mac = mac);
                Ok(Done::Ok)
            }
            ('M', 53..=56) => {
                let address = octets::<4>(g, "ABCD")?;
                let code = g.code;
                self.save_now(|s| match code {
                    53 => s.ip = address,
                    54 => s.dns = address,
                    55 => s.gateway = address,
                    _ => s.subnet = address,
                });
                Ok(Done::Ok)
            }
            ('M', 57) => {
                words(g, "", "")?;
                let [a, b, c, d] = self.s.ip;
                out.reply(cmd.link, cmd.seq, format!("IP:{a}.{b}.{c}.{d}"));
                Ok(Done::Silent)
            }
            ('M', 60..=62) => self.configure_axis(g),
            ('M', 84) => {
                words(g, "", "")?;
                // ASSUMPTION: with the motors off the position is no longer trusted.
                self.motors_on = false;
                self.homed = false;
                self.at_home_switch = false;
                Ok(Done::Ok)
            }
            ('M', 100) => {
                words(g, "ABC", "")?;
                let port = g.get('C').unwrap_or(0.0);
                if port == 2.0 {
                    return Err(RS485);
                }
                if ![0.0, 1.0, 3.0, 4.0].contains(&port) {
                    return Err(GCODE_WRONG);
                }
                let mode = match g.get('A') {
                    Some(v) if int_in(v, 0.0, 2.0) => v as u8,
                    Some(_) => return Err(GCODE_WRONG),
                    // ASSUMPTION: without A the mode stays as it was (off at power-on).
                    None => self.position_report.map_or(0, |r| r.mode),
                };
                // ASSUMPTION: the interval defaults to 100 ms.
                let ms = g.get('B').unwrap_or(100.0);
                // Site: below 10 ms the reports are off.
                self.position_report = (mode != 0 && ms >= 10.0).then(|| PositionReport {
                    mode,
                    period: (ms * MS as f64).round() as Micros,
                    next: t + (ms * MS as f64).round() as Micros,
                    // ASSUMPTION: every port is the link that asked (see M08).
                    link: cmd.link,
                });
                Ok(Done::Ok)
            }
            ('M', 203) => self.one_word(g, 'J', true, |s, v| s.motion.j = v),
            ('M', 204) => self.one_word(g, 'A', true, |s, v| s.motion.a = v),
            ('M', 205) => self.one_word(g, 'S', false, |s, v| {
                s.motion.s = v;
                s.motion.e = v;
            }),
            ('M', 206) => {
                words(g, "XYZWUV", "")?;
                let mut origin = self.origin;
                for (i, letter) in "XYZWUV".chars().enumerate() {
                    if let Some(v) = g.get(letter) {
                        origin[i] = v;
                    }
                }
                // Site: the origin must lie inside the workspace and the axis limits.
                if !self.volume.contains([origin[0], origin[1], origin[2]]) {
                    return Err(OUTSIDE);
                }
                for i in 0..3 {
                    if !self.aux_within(i, origin[3 + i]) {
                        return Err(OUTSIDE);
                    }
                }
                self.origin = origin;
                Ok(Done::Ok)
            }
            ('M', 207) => {
                words(g, "Z", "")?;
                let limit = match g.get('Z') {
                    // Site: below the workspace limit → rejected (text not stated).
                    Some(z) if z < self.volume.bottom_z => return Err(GCODE_WRONG),
                    // Site: above the home Z the extra limit is off; without Z too.
                    Some(z) if z >= self.volume.home_z => None,
                    Some(z) => Some(z),
                    None => None,
                };
                self.save_now(|s| s.z_limit = limit);
                Ok(Done::Ok)
            }
            ('M', 210) => {
                words(g, "FAJSE", "")?;
                motion_words(g, "FAJSE", &mut self.s.motion)?;
                Ok(Done::Ok)
            }
            ('M', 211..=213) => {
                words(g, "FAJSE", "")?;
                motion_words(g, "FAJSE", &mut self.s.axis_motion[(g.code - 211) as usize])?;
                Ok(Done::Ok)
            }
            ('M', 220) => {
                words(g, "I", "")?;
                let group = match g.get('I') {
                    None => 0,
                    Some(v) if int_in(v, 0.0, 3.0) => v as usize,
                    Some(_) => return Err(GCODE_WRONG),
                };
                let (prefix, m) = if group == 0 {
                    ("", self.s.motion)
                } else {
                    // ASSUMPTION: a disabled axis is refused.
                    if !self.s.axes[group - 1].enabled {
                        return Err(GCODE_WRONG);
                    }
                    (["W", "U", "V"][group - 1], self.s.axis_motion[group - 1])
                };
                // Site: `WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00`.
                // ASSUMPTION: I0 has no prefix (`F:… A:… J:… S:… E:…`).
                let text = format!(
                    "{prefix}F:{} {prefix}A:{} {prefix}J:{} {prefix}S:{} {prefix}E:{}",
                    fmt2(m.f),
                    fmt2(m.a),
                    fmt2(m.j),
                    fmt2(m.s),
                    fmt2(m.e)
                );
                out.reply(cmd.link, cmd.seq, text);
                Ok(Done::Silent)
            }
            ('M', 500) => {
                words(g, "", "")?;
                self.saved = self.s.clone();
                Ok(Done::Ok)
            }
            // Site: on this robot M501 restores the factory values and saves them; M502
            // reloads what was saved.
            ('M', 501) => {
                words(g, "", "")?;
                self.s = Settings::factory();
                self.saved = self.s.clone();
                Ok(Done::Ok)
            }
            ('M', 502) => {
                words(g, "", "")?;
                self.s = self.saved.clone();
                Ok(Done::Ok)
            }
            ('M', 600) => {
                words(g, "AB", "")?;
                // ASSUMPTION: both inputs are required.
                match (g.get('A'), g.get('B')) {
                    (Some(a), Some(b)) if int_in(a, 0.0, 5.0) && int_in(b, 0.0, 5.0) => {
                        self.save_now(|s| s.estop = Some((a as u8, b as u8)));
                        Ok(Done::Ok)
                    }
                    _ => Err(GCODE_WRONG),
                }
            }
            ('M', 601) => {
                words(g, "", "")?;
                self.save_now(|s| s.estop = None);
                Ok(Done::Ok)
            }
            _ => Err(GCODE_WRONG),
        }
    }

    /// Change a setting in the running settings and in permanent memory.
    fn save_now(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.s);
        change(&mut self.saved);
    }

    /// `M203 J`, `M204 A`, `M205 S`: the word is required (site: `Unknown:Gcode wrong!`).
    fn one_word(
        &mut self,
        g: &GLine,
        letter: char,
        positive: bool,
        set: impl Fn(&mut Settings, f64),
    ) -> Exec {
        if !g.only(&letter.to_string()) || !g.no_duplicates_except("") {
            return Err(GCODE_WRONG);
        }
        match g.get(letter) {
            Some(v) if v > 0.0 || (!positive && v == 0.0) => {
                set(&mut self.s, v);
                Ok(Done::Ok)
            }
            _ => Err(GCODE_WRONG),
        }
    }

    fn aux_within(&self, i: usize, v: f64) -> bool {
        let cfg = self.s.axes[i];
        cfg.min.is_none_or(|min| v >= min - 1e-6) && cfg.max.is_none_or(|max| v <= max + 1e-6)
    }

    /// Where W, U and V go: absolute words are relative to the working origin. A word for a
    /// disabled axis is refused.
    // ASSUMPTION: a W/U/V word for an axis that is not enabled makes the line malformed.
    fn aux_target(&self, g: &GLine) -> Result<[f64; 3], &'static str> {
        let mut aux = self.aux;
        for (i, letter) in ['W', 'U', 'V'].into_iter().enumerate() {
            let Some(v) = g.get(letter) else { continue };
            if !self.s.axes[i].enabled {
                return Err(GCODE_WRONG);
            }
            aux[i] = if self.absolute {
                v + self.origin[3 + i]
            } else {
                self.aux[i] + v
            };
            if !self.aux_within(i, aux[i]) {
                return Err(OUTSIDE);
            }
        }
        Ok(aux)
    }

    /// The point is inside the working volume and above the `M207` limit.
    fn reachable(&self, p: [f64; 3]) -> bool {
        self.volume.contains(p) && self.s.z_limit.is_none_or(|z| p[2] >= z - 1e-6)
    }

    fn require_homed(&self, g: &GLine) -> Result<(), &'static str> {
        // ASSUMPTION: a move with a position word is refused until `G28` has run (the pages do
        // not say; the Delta X 3 does the same).
        let moves = "XYZWUVIJ".chars().any(|l| g.has(l));
        if moves && !self.homed {
            Err(NOT_HOMED)
        } else {
            Ok(())
        }
    }

    fn linear(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        words(g, "XYZWUVFAJSE", "")?;
        let mut motion = self.s.motion;
        motion_words(g, "FAJSE", &mut motion)?;
        self.require_homed(g)?;
        let mut to = self.pos;
        for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if let Some(v) = g.get(letter) {
                to[i] = if self.absolute {
                    v + self.origin[i]
                } else {
                    self.pos[i] + v
                };
            }
        }
        let aux = self.aux_target(g)?;
        // The volume is convex, so a straight line inside it only needs its end checked.
        let moving = "XYZWUV".chars().any(|l| g.has(l));
        if moving && !self.reachable(to) {
            return Err(OUTSIDE);
        }
        // Site: the motion words are kept for later moves.
        self.s.motion = motion;
        let path = Path::Line { from: self.pos, to };
        if path.length() < 1e-9 && aux == self.aux {
            return Ok(Done::Ok);
        }
        self.start_move(t, cmd, path, aux);
        Ok(Done::Started)
    }

    fn arc(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        // Site: I and J are both required; J is the centre offset here, never jerk.
        words(g, "IJXYWUVFASE", "")?;
        let (Some(i), Some(j)) = (g.get('I'), g.get('J')) else {
            return Err(GCODE_WRONG);
        };
        let mut motion = self.s.motion;
        motion_words(g, "FASE", &mut motion)?;
        self.require_homed(g)?;
        let start = self.pos;
        let center = [start[0] + i, start[1] + j];
        let mut end = [start[0], start[1]];
        for (k, letter) in ['X', 'Y'].into_iter().enumerate() {
            if let Some(v) = g.get(letter) {
                end[k] = if self.absolute {
                    v + self.origin[k]
                } else {
                    start[k] + v
                };
            }
        }
        let radius = i.hypot(j);
        let end_radius = (end[0] - center[0]).hypot(end[1] - center[1]);
        if radius < 1e-6 || (radius - end_radius).abs() > ARC_TOLERANCE {
            return Err(GCODE_WRONG);
        }
        let aux = self.aux_target(g)?;
        // Site, V5: G2 turns clockwise and G3 counter-clockwise.
        let path = Path::arc(start, center, end, g.code == 3);
        let samples = (path_sweep_degrees(&path) / 5.0).ceil().max(1.0) as usize;
        let length = path.length();
        for k in 1..=samples {
            if !self.reachable(path.at(length * k as f64 / samples as f64)) {
                return Err(OUTSIDE);
            }
        }
        self.s.motion = motion;
        self.start_move(t, cmd, path, aux);
        Ok(Done::Started)
    }

    fn output_on(&mut self, g: &GLine) -> Exec {
        words(g, "DPW", "DP")?;
        let digital = indices(g, 'D', 7.0)?;
        let pwm = indices(g, 'P', 7.0)?;
        // Site: W is always required.
        let Some(w) = g.get('W') else {
            return Err(GCODE_WRONG);
        };
        // ASSUMPTION: one line drives either digital outputs or PWM outputs, not both.
        match (digital.is_empty(), pwm.is_empty()) {
            (false, true) => {
                if !int_in(w, 0.0, 1.0) {
                    return Err(GCODE_WRONG);
                }
                for pin in digital {
                    self.duty[pin] = w;
                }
            }
            (true, false) => {
                let full = if g.code == 3 { 255.0 } else { 65535.0 };
                if !int_in(w, 0.0, full) {
                    return Err(GCODE_WRONG);
                }
                for pin in pwm {
                    self.duty[pin] = w / full;
                }
            }
            _ => return Err(GCODE_WRONG),
        }
        Ok(Done::Ok)
    }

    fn input_reports(&mut self, t: Micros, cmd: &Queued, g: &GLine) -> Exec {
        // Site: P0 USB0, P1 RS232, P2 RS485 (full duplex only), P3 USB1; Ethernet (P4) is not
        // accepted.
        let port = g.get('P').unwrap_or(0.0);
        // ASSUMPTION: the RS485 port is in half-duplex mode (how to choose is not stated).
        if port == 2.0 {
            return Err(RS485);
        }
        // ASSUMPTION: P4 and unknown ports get the malformed-line reply.
        if ![0.0, 1.0, 3.0].contains(&port) {
            return Err(GCODE_WRONG);
        }
        // ASSUMPTION: the simulator has one serial link per host, so reports go to the link
        // that asked, whatever port is named, and the port need not be opened first.
        if g.has('I') {
            words(g, "IBP", "")?;
            let i = indices(g, 'I', 5.0)?[0];
            let enable = match g.get('B') {
                None => true,
                Some(v) if int_in(v, 0.0, 1.0) => v == 1.0,
                Some(_) => return Err(GCODE_WRONG),
            };
            self.digital_reports[i] = enable.then_some(cmd.link);
            Ok(Done::Ok)
        } else if g.has('A') {
            words(g, "ACP", "")?;
            let i = indices(g, 'A', 1.0)?[0];
            // Site: C is in microseconds, default 500 000.
            let period = match g.get('C') {
                None => Some(500 * MS),
                Some(0.0) => None,
                Some(c) if int_in(c, 1.0, 1e9) => Some((c as Micros).max(MIN_ANALOG_PERIOD)),
                Some(_) => return Err(GCODE_WRONG),
            };
            self.analog_reports[i] = period.map(|period| AnalogReport {
                period,
                next: t + period,
                link: cmd.link,
            });
            Ok(Done::Ok)
        } else {
            Err(GCODE_WRONG)
        }
    }

    fn configure_axis(&mut self, g: &GLine) -> Exec {
        words(g, "DEISRUPQHAJF", "")?;
        let i = (g.code - 60) as usize;
        let mut cfg = self.s.axes[i];
        if let Some(d) = g.get('D') {
            if !int_in(d, 0.0, 1.0) {
                return Err(GCODE_WRONG);
            }
            cfg.enabled = d == 1.0;
        }
        for (letter, slot) in [('P', &mut cfg.max), ('Q', &mut cfg.min)] {
            if let Some(v) = g.get(letter) {
                *slot = Some(v);
            }
        }
        if let Some(h) = g.get('H') {
            cfg.home = h;
        }
        if let (Some(min), Some(max)) = (cfg.min, cfg.max) {
            if min > max {
                return Err(GCODE_WRONG);
            }
        }
        // ASSUMPTION: a newly enabled axis starts at its home position.
        if cfg.enabled && !self.s.axes[i].enabled {
            self.aux[i] = cfg.home;
        }
        // Site: saved to permanent memory at once. End stops, steps per unit and the axis's
        // speed limits are accepted but not simulated.
        self.save_now(|s| s.axes[i] = cfg);
        Ok(Done::Ok)
    }
}

fn path_sweep_degrees(path: &Path) -> f64 {
    match path {
        Path::Arc { sweep, .. } => sweep.abs().to_degrees(),
        Path::Line { .. } => 0.0,
    }
}
