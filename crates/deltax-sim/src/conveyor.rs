//! X Conveyor / X Encoder controller board, firmware 2.1.1.
//!
//! Source: `docs/reference/devices/conveyor-encoder-x.md` (the maker's site, "XC 2.1.1"
//! column). One board runs both products and answers both `IsXConveyor` and `IsXEncoder`; the
//! simulator's two model ids only choose what the encoder is mounted on:
//!
//! * `x-conveyor` — the encoder sits on the belt this board drives, so it follows the motor
//!   (plus any external belt speed set with `Simulator::set_input("belt", …)`).
//! * `x-encoder` — the encoder sits on a belt driven by something else, so it follows only
//!   the external belt speed.
//!
//! Everything the page leaves open is marked `ASSUMPTION` and listed in `ASSUMPTIONS.md`.

use crate::device::{secs_to_micros, Device, LinkId, Micros, Outbox, MS};
use crate::motion::Profile;
use crate::parse::fmt2;
use deltax_contract::{Error, Result};
use serde_json::json;

/// Site: a serial line longer than 128 printable characters is discarded.
const MAX_LINE: usize = 128;
/// Site: the motor driver takes at most 20000 pulses per second.
const MAX_STEP_RATE: f64 = 20_000.0;
/// Site: `Reset` restarts the controller after about 100 ms.
const RESTART_DELAY: Micros = 100 * MS;
// ASSUMPTION: the controller answers again 500 ms after it restarted; lines sent in between
// are lost.
const BOOT_TIME: Micros = 500 * MS;
/// Site: an input function fires once the input has been stable at 1 for more than 25 ms.
const DEBOUNCE: Micros = 25 * MS;

const LINE_TOO_LONG: &str = "Unknown:UART line too long!";
const UNKNOWN_GCODE: &str = "Unknown:Gcode!";
const OUTPUT_HAS_FUNCTION: &str = "Unknown:Output has function!";

/// What the encoder of the simulated board is mounted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Persona {
    Conveyor,
    Encoder,
}

#[derive(Clone, Debug, PartialEq)]
struct Net {
    port: u16,
    ip: [u8; 4],
    dns: [u8; 4],
    gateway: [u8; 4],
    subnet: [u8; 4],
    mac: [u8; 6],
}

impl Net {
    /// Site: the values `M399` restores.
    fn reset() -> Net {
        Net {
            port: 8844,
            ip: [0; 4],
            dns: [0; 4],
            gateway: [0; 4],
            subnet: [0; 4],
            mac: [222, 173, 190, 239, 254, 50],
        }
    }

    fn lines(&self) -> [String; 6] {
        let dotted = |bytes: &[u8]| {
            bytes
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(".")
        };
        [
            format!("E_port:{}", self.port),
            format!("E_ip:{}", dotted(&self.ip)),
            format!("E_dns:{}", dotted(&self.dns)),
            format!("E_gateway:{}", dotted(&self.gateway)),
            format!("E_subnet:{}", dotted(&self.subnet)),
            format!("E_mac:{}", dotted(&self.mac)),
        ]
    }
}

/// Settings the board keeps in nonvolatile memory. Each is written as soon as it changes.
#[derive(Clone, Debug, PartialEq)]
struct Config {
    mode: u8,
    pulses_per_mm: f64,
    reverse: bool,
    run_with_encoder: bool,
    accel: f64,
    position_speed: f64,
    enc_mode: u8,
    enc_scale: u8,
    enc_pulses_per_mm: f64,
    enc_reverse: bool,
    /// `M332`: function and value per input.
    input_fn: [(u8, f64); 4],
    /// `M333`: function and value per output.
    output_fn: [(u8, f64); 4],
    eth_enabled: bool,
    address: u16,
}

impl Config {
    // ASSUMPTION: the site gives no factory values. The simulated board starts in output-pin
    // mode (0), with 31.83 motor pulses/mm and 10.24 encoder pulses/mm at scale 2 (the
    // example values on the page), acceleration 500 mm/s², Ethernet disabled and address 1.
    // `M313` falls back to 50 mm/s as the site says.
    fn factory() -> Config {
        Config {
            mode: 0,
            pulses_per_mm: 31.83,
            reverse: false,
            run_with_encoder: false,
            accel: 500.0,
            position_speed: 50.0,
            enc_mode: 0,
            enc_scale: 2,
            enc_pulses_per_mm: 10.24,
            enc_reverse: false,
            input_fn: [(0, 0.0); 4],
            output_fn: [(0, 0.0); 4],
            eth_enabled: false,
            address: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct PositionMove {
    from: f64,
    to: f64,
    profile: Profile,
    start: Micros,
    end: Micros,
    /// Who gets the `Ok` when the move finishes (`M312`); `None` for input-triggered moves.
    reply: Option<(LinkId, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Drive {
    Idle,
    /// Velocity run: ramping to, or holding, `target` mm/s.
    Speed {
        target: f64,
    },
    Position(PositionMove),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Report {
    period: Micros,
    next: Micros,
    link: LinkId,
}

#[derive(Default)]
struct Counters {
    commands: u64,
    errors: u64,
    ignored: u64,
    overlong_lines: u64,
    lines_lost_while_restarting: u64,
}

pub(crate) struct Conveyor {
    persona: Persona,
    cfg: Config,
    /// Ethernet settings in RAM (`M390`–`M395`), saved with `M396`, `M389` or `M399`.
    net: Net,
    net_saved: Net,
    /// What the network stack uses since the last initialisation.
    net_live: Net,

    /// Instant the motion state below was last brought up to date.
    t: Micros,
    /// Motor position in mm since start-up or the last real mode change.
    motor_pos: f64,
    velocity: f64,
    /// Distance the belt under the encoder has travelled, mm.
    belt: f64,
    /// Belt speed that does not come from this board's motor, mm/s.
    external_speed: f64,
    drive: Drive,
    /// Position-reached flag (`M333 F1`).
    reached: bool,
    /// PUL, DIR, EN levels in output-pin mode (`M314`).
    pins: [bool; 3],
    button_start_speed: f64,

    /// Belt distance at the last encoder reset.
    enc_zero: f64,
    /// Belt distance at the last position report (encoder mode 1).
    enc_last: f64,
    report: Option<Report>,
    /// Encoder channels A and B read as digital inputs (`M316 2`).
    enc_inputs: [bool; 2],
    enc_reports: [Option<LinkId>; 2],

    inputs: [bool; 4],
    input_reports: [Option<LinkId>; 4],
    /// When a risen input has been stable long enough to fire its function.
    input_pending: [Option<Micros>; 4],
    manual_out: [bool; 4],

    restarting_until: Option<Micros>,
    counters: Counters,
}

/// A plain decimal number (no exponent, no `inf`/`nan`).
fn number(token: Option<&&str>) -> Option<f64> {
    let token = token?;
    if token.is_empty()
        || !token
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
    {
        return None;
    }
    token.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A whole number in `lo..=hi`.
fn whole(token: Option<&&str>, lo: i64, hi: i64) -> Option<i64> {
    let v = number(token)?;
    (v.fract() == 0.0 && v >= lo as f64 && v <= hi as f64).then_some(v as i64)
}

/// `<letter><rest>`: the option letter and what follows it.
fn option<'a>(token: Option<&&'a str>) -> Option<(char, &'a str)> {
    let token: &'a str = token.copied()?;
    let letter = token.chars().next().filter(char::is_ascii_uppercase)?;
    Some((letter, &token[1..]))
}

/// `<letter><whole number>` with the given letter.
fn lettered(token: Option<&&str>, letter: char, lo: i64, hi: i64) -> Option<i64> {
    let (l, rest) = option(token)?;
    if l != letter {
        return None;
    }
    whole(Some(&rest), lo, hi)
}

/// Speed and distance after `dt` seconds of ramping from `v0` towards `target` with
/// acceleration `a` (0 = no ramp). A reversal passes through zero on the way.
fn ramp(v0: f64, target: f64, a: f64, dt: f64) -> (f64, f64) {
    if a <= 0.0 {
        return (target, target * dt);
    }
    let reach = (target - v0).abs() / a;
    if dt >= reach {
        (target, (v0 + target) / 2.0 * reach + target * (dt - reach))
    } else {
        let sign = (target - v0).signum();
        (v0 + sign * a * dt, v0 * dt + 0.5 * sign * a * dt * dt)
    }
}

impl Conveyor {
    pub fn new(persona: Persona) -> Conveyor {
        Conveyor {
            persona,
            cfg: Config::factory(),
            net: Net::reset(),
            net_saved: Net::reset(),
            net_live: Net::reset(),
            t: 0,
            motor_pos: 0.0,
            velocity: 0.0,
            belt: 0.0,
            external_speed: 0.0,
            drive: Drive::Idle,
            reached: false,
            pins: [false; 3],
            button_start_speed: 0.0,
            enc_zero: 0.0,
            enc_last: 0.0,
            report: None,
            enc_inputs: [false; 2],
            enc_reports: [None; 2],
            inputs: [false; 4],
            input_reports: [None; 4],
            input_pending: [None; 4],
            manual_out: [false; 4],
            restarting_until: None,
            counters: Counters::default(),
        }
    }

    // ───────────────────────── motion ─────────────────────────

    /// Site: speeds are limited to the maximum step rate for the configured pulses/mm.
    fn speed_limit(&self) -> f64 {
        MAX_STEP_RATE / self.cfg.pulses_per_mm
    }

    /// Motor position and signed speed at `now`.
    fn motor_at(&self, now: Micros) -> (f64, f64) {
        match &self.drive {
            Drive::Idle => (self.motor_pos, 0.0),
            Drive::Speed { target } => {
                let dt = now.saturating_sub(self.t) as f64 / 1e6;
                let (speed, travelled) = ramp(self.velocity, *target, self.cfg.accel, dt);
                (self.motor_pos + travelled, speed)
            }
            Drive::Position(m) => {
                if now >= m.end {
                    return (m.to, 0.0);
                }
                let tau = now.saturating_sub(m.start) as f64 / 1e6;
                let direction = (m.to - m.from).signum();
                (
                    m.from + direction * m.profile.distance_at(tau),
                    direction * m.profile.speed_at(tau),
                )
            }
        }
    }

    /// How the motor moves the belt under the encoder: not at all on the X Encoder persona,
    /// backwards when the motor direction is reversed.
    // ASSUMPTION: the encoder counts up when the belt moves in the motor's positive direction
    // with `M315 R0` and `M318 R0` (the site does not give the sign convention).
    fn motor_to_belt(&self) -> f64 {
        match (self.persona, self.cfg.reverse) {
            (Persona::Encoder, _) => 0.0,
            (Persona::Conveyor, false) => 1.0,
            (Persona::Conveyor, true) => -1.0,
        }
    }

    fn belt_at(&self, now: Micros) -> f64 {
        let (position, _) = self.motor_at(now);
        let dt = now.saturating_sub(self.t) as f64 / 1e6;
        self.belt + self.motor_to_belt() * (position - self.motor_pos) + self.external_speed * dt
    }

    /// Bring the stored motion state up to `now`.
    fn advance(&mut self, now: Micros) {
        if now > self.t {
            let belt = self.belt_at(now);
            let (position, speed) = self.motor_at(now);
            self.belt = belt;
            self.motor_pos = position;
            self.velocity = speed;
            self.t = now;
        }
        if self.drive == (Drive::Speed { target: 0.0 }) && self.velocity == 0.0 {
            self.drive = Drive::Idle;
        }
    }

    fn start_position_move(&mut self, now: Micros, to: f64, reply: Option<(LinkId, u64)>) {
        let speed = self.cfg.position_speed.min(self.speed_limit());
        let profile = Profile::plan((to - self.motor_pos).abs(), speed, self.cfg.accel, 0.0, 0.0);
        self.reached = false;
        self.drive = Drive::Position(PositionMove {
            from: self.motor_pos,
            to,
            end: now + secs_to_micros(profile.duration()),
            profile,
            start: now,
            reply,
        });
    }

    /// Site: a change to a different mode stops motion and resets the motor position, the
    /// input-speed target and the position-reached state.
    // ASSUMPTION: the `Ok` of an `M312` move that is cut short this way is never sent.
    fn change_mode(&mut self, mode: u8) {
        if mode != self.cfg.mode {
            self.cfg.mode = mode;
            self.drive = Drive::Idle;
            self.velocity = 0.0;
            self.motor_pos = 0.0;
            self.reached = false;
        }
    }

    // ───────────────────────── encoder ─────────────────────────

    fn encoder_sign(&self) -> f64 {
        if self.cfg.enc_reverse {
            -1.0
        } else {
            1.0
        }
    }

    /// The value a `P0:` line would carry at `now`, without consuming it.
    // ASSUMPTION: the simulated encoder is always calibrated, so the value is the belt travel
    // in mm whatever `M318 S`/`C` say; in encoder modes 2 and 3 (channels used as inputs or
    // buttons) the position reads 0.
    fn encoder_value(&self, now: Micros) -> f64 {
        let belt = self.belt_at(now);
        match self.cfg.enc_mode {
            0 => (belt - self.enc_zero) * self.encoder_sign(),
            1 => (belt - self.enc_last) * self.encoder_sign(),
            _ => 0.0,
        }
    }

    /// One `P0:` line. In encoder mode 1 it also becomes the reference for the next one.
    // ASSUMPTION: in mode 1 a one-shot `M317` counts as a report, like a periodic one.
    fn position_line(&mut self, now: Micros) -> String {
        let value = self.encoder_value(now);
        self.enc_last = self.belt_at(now);
        format!("P0:{}", fmt2(value))
    }

    fn clear_encoder(&mut self, now: Micros) {
        let belt = self.belt_at(now);
        self.enc_zero = belt;
        self.enc_last = belt;
    }

    // ───────────────────────── inputs and outputs ─────────────────────────

    /// Output states at `now`: manual (`M330`) or driven by a function (`M333`).
    fn outputs_at(&self, now: Micros) -> [bool; 4] {
        let (_, speed) = self.motor_at(now);
        std::array::from_fn(|i| {
            let (function, value) = self.cfg.output_fn[i];
            match function {
                1 => self.reached,
                2 if value == 0.0 => match self.drive {
                    Drive::Speed { target } => target != 0.0 && (speed - target).abs() < 1e-9,
                    _ => false,
                },
                2 if value > 0.0 => speed >= value,
                2 => speed <= value,
                _ => self.manual_out[i],
            }
        })
    }

    /// An `M332` input function fires (mode 3 only).
    fn fire_input(&mut self, now: Micros, input: usize) {
        if self.cfg.mode != 3 {
            return;
        }
        let (function, value) = self.cfg.input_fn[input];
        let limit = self.speed_limit();
        match (function, &self.drive) {
            // Site: F1/F2 are ignored during a position move.
            (1 | 2, Drive::Idle | Drive::Speed { .. }) => {
                let current = match self.drive {
                    Drive::Speed { target } => target,
                    _ => 0.0,
                };
                let step = if function == 1 { value } else { -value };
                self.drive = Drive::Speed {
                    target: (current + step).clamp(-limit, limit),
                };
            }
            // Site: F3 is accepted only when stopped; it uses the `M313` speed.
            (3, Drive::Idle) if value != 0.0 => {
                self.start_position_move(now, self.motor_pos + value, None);
            }
            // Site: F4 stops a position move at once, or requests zero velocity.
            (4, Drive::Position(_)) => {
                self.drive = Drive::Idle;
                self.velocity = 0.0;
            }
            (4, Drive::Speed { .. }) => self.drive = Drive::Speed { target: 0.0 },
            _ => {}
        }
    }

    // ───────────────────────── Ethernet ─────────────────────────

    /// (Re)start the network stack with the settings in RAM.
    // ASSUMPTION: no DHCP server exists on the simulated network, so with the address
    // 0.0.0.0 (DHCP) the live address stays 0.0.0.0. The status text the board prints on its
    // serial port while initialising is not documented and is not sent.
    fn init_ethernet(&mut self) {
        self.net_live = self.net.clone();
    }

    fn live_lines(&self) -> [String; 6] {
        // Site: IP, DNS, gateway and subnet come from the live stack, port and MAC from the
        // configured values.
        Net {
            port: self.net.port,
            mac: self.net.mac,
            ..self.net_live.clone()
        }
        .lines()
    }

    // ───────────────────────── restart ─────────────────────────

    /// What a restart does: everything in RAM goes back to its start-up value, the saved
    /// configuration stays.
    fn restart(&mut self, now: Micros) {
        self.drive = Drive::Idle;
        self.velocity = 0.0;
        self.motor_pos = 0.0;
        self.reached = false;
        self.pins = [false; 3];
        self.button_start_speed = 0.0;
        // ASSUMPTION: periodic position reports and change reports are off after a restart
        // (the site says so only for `M331 T`).
        self.report = None;
        self.enc_reports = [None; 2];
        self.input_reports = [None; 4];
        self.input_pending = [None; 4];
        self.manual_out = [false; 4];
        self.net = self.net_saved.clone();
        self.net_live = Net::reset();
        if self.cfg.eth_enabled {
            self.init_ethernet();
        }
        self.clear_encoder(now);
    }

    // ───────────────────────── events ─────────────────────────

    fn next_event(&self) -> Option<Micros> {
        let move_end = match &self.drive {
            Drive::Position(m) => Some(m.end),
            _ => None,
        };
        [self.restarting_until, move_end, self.report.map(|r| r.next)]
            .into_iter()
            .chain(self.input_pending)
            .flatten()
            .min()
    }

    /// Handle one event scheduled for exactly `t`.
    fn fire(&mut self, t: Micros, out: &mut Outbox) {
        self.advance(t);
        if self.restarting_until.is_some_and(|at| at <= t) {
            self.restarting_until = None;
            self.clear_encoder(t);
            return;
        }
        if let Drive::Position(m) = &self.drive {
            if m.end <= t {
                let (to, reply) = (m.to, m.reply);
                self.drive = Drive::Idle;
                self.motor_pos = to;
                self.velocity = 0.0;
                self.reached = true;
                if let Some((link, seq)) = reply {
                    // Site: `M312` answers `Ok` when the move finishes.
                    out.reply(link, seq, "Ok");
                }
                return;
            }
        }
        if let Some(report) = self.report.filter(|r| r.next <= t) {
            let line = self.position_line(t);
            out.report(report.link, line);
            self.report = Some(Report {
                next: report.next + report.period,
                ..report
            });
            return;
        }
        for input in 0..4 {
            if self.input_pending[input].is_some_and(|at| at <= t) {
                self.input_pending[input] = None;
                if self.inputs[input] {
                    self.fire_input(t, input);
                }
                return;
            }
        }
    }

    // ───────────────────────── commands ─────────────────────────

    fn text_command(&mut self, now: Micros, from: LinkId, seq: u64, text: &str, out: &mut Outbox) {
        match text {
            "IsXConveyor" => out.reply(from, seq, "YesXConveyor"),
            "IsXEncoder" => out.reply(from, seq, "YesXEncoder"),
            "FirmwareVersion" => out.reply(from, seq, "FirmwareVersion:2.1.1"),
            "Date" => out.reply(from, seq, "FirmwareDate:27/10/2026"),
            "MainboardVersion" => out.reply(from, seq, "MainboardVersion:2.1"),
            "Address" => out.reply(from, seq, format!("Address:{}", self.cfg.address)),
            "IP" => {
                for line in self.live_lines() {
                    out.reply(from, seq, line);
                }
            }
            "Reset" => {
                // Site: the text goes to the serial port even when the command came over
                // TCP; there is no `Ok`; the configuration is kept.
                out.serial("XConveyor Reset", Some(seq));
                // ASSUMPTION: the motor stops and the board stops listening as soon as the
                // reset is accepted (the site only says it restarts after about 100 ms).
                self.restart(now);
                self.restarting_until = Some(now + RESTART_DELAY + BOOT_TIME);
            }
            _ => match text.strip_prefix("Address:") {
                Some(value) => match value.parse::<u16>() {
                    Ok(address) => {
                        self.cfg.address = address;
                        out.reply(from, seq, "Ok");
                    }
                    Err(_) => self.counters.ignored += 1,
                },
                // ASSUMPTION: text that is not a known command (including G-code other
                // than M-codes) is ignored without a reply.
                None => self.counters.ignored += 1,
            },
        }
    }

    /// Run one M-code. `None` means the line was ignored and nothing is sent.
    // ASSUMPTION: a known M-code with a missing, malformed or out-of-range argument is
    // ignored without a reply (the site documents no error text for it).
    fn m_command(
        &mut self,
        now: Micros,
        from: LinkId,
        seq: u64,
        code: u32,
        args: &[&str],
        out: &mut Outbox,
    ) -> Option<()> {
        let first = args.first();
        match code {
            310 => {
                self.change_mode(whole(first, 0, 3)? as u8);
            }
            311 => {
                let speed = number(first)?;
                // Site: acts in mode 2 or 3 and never interrupts a position move; otherwise
                // it is ignored but still answered.
                if matches!(self.cfg.mode, 2 | 3) && !matches!(self.drive, Drive::Position(_)) {
                    let limit = self.speed_limit();
                    self.drive = Drive::Speed {
                        target: speed.clamp(-limit, limit),
                    };
                }
            }
            312 => {
                let target = number(first)?;
                // Site: in the wrong mode, or while a position move runs, no reply at all.
                if self.cfg.mode != 1 || matches!(self.drive, Drive::Position(_)) {
                    return None;
                }
                // Closer than half a motor pulse counts as "already there": `Ok` at once.
                if (target - self.motor_pos).abs() < 0.5 / self.cfg.pulses_per_mm {
                    self.reached = true;
                } else {
                    self.start_position_move(now, target, Some((from, seq)));
                    return Some(());
                }
            }
            313 => {
                // Site: the absolute value is used, limited to the maximum step rate.
                // ASSUMPTION: zero is not a valid speed and is ignored.
                let speed = number(first)?.abs();
                if speed == 0.0 {
                    return None;
                }
                self.cfg.position_speed = speed.min(self.speed_limit());
            }
            314 => {
                // Site: the order must be P then V.
                let pin = lettered(first, 'P', 0, 2)? as usize;
                let level = lettered(args.get(1), 'V', 0, 1)? == 1;
                if self.cfg.mode == 0 {
                    self.pins[pin] = level;
                }
            }
            315 => match first {
                None => {
                    let line = format!(
                        "M:{} S:{} R:{}",
                        self.cfg.mode,
                        fmt2(self.cfg.pulses_per_mm),
                        u8::from(self.cfg.reverse)
                    );
                    out.reply(from, seq, line);
                    return Some(());
                }
                // Site: only the first option on the line is used.
                Some(_) => match option(first)? {
                    ('S', value) => {
                        self.cfg.pulses_per_mm = number(Some(&value)).filter(|v| *v > 0.0)?;
                    }
                    ('R', value) => self.cfg.reverse = whole(Some(&value), 0, 1)? == 1,
                    ('E', value) => self.cfg.run_with_encoder = whole(Some(&value), 0, 1)? == 1,
                    ('P', "") => {
                        // Site: stops an active position move at once and keeps the position
                        // reached so far.
                        // ASSUMPTION: `M315 P` itself answers `Ok`, and the `M312` it
                        // interrupts never sends its own `Ok`.
                        if matches!(self.drive, Drive::Position(_)) {
                            self.drive = Drive::Idle;
                            self.velocity = 0.0;
                        }
                    }
                    ('A', value) => self.cfg.accel = number(Some(&value)).filter(|v| *v >= 0.0)?,
                    ('B', value) => self.button_start_speed = number(Some(&value))?,
                    _ => return None,
                },
            },
            316 => {
                self.cfg.enc_mode = whole(first, 0, 3)? as u8;
                // Site: setting a mode clears the encoder position counters.
                self.clear_encoder(now);
            }
            317 => match first {
                None => {
                    let line = self.position_line(now);
                    out.reply(from, seq, line);
                    return Some(());
                }
                Some(_) => match option(first)? {
                    ('T', value) => {
                        // Site: 50–65535 ms enables periodic reports, less than 50 stops them.
                        // ASSUMPTION: the reports go to the connection that enabled them.
                        let period = whole(Some(&value), 0, 65_535)? as Micros;
                        self.report = (period >= 50).then_some(Report {
                            period: period * MS,
                            next: now + period * MS,
                            link: from,
                        });
                    }
                    ('R', "") => self.clear_encoder(now),
                    _ => return None,
                },
            },
            318 => match first {
                None => {
                    let line = format!(
                        "M:{} C:{} S:{} R:{} T:{}",
                        self.cfg.enc_mode,
                        self.cfg.enc_scale,
                        fmt2(self.cfg.enc_pulses_per_mm),
                        u8::from(self.cfg.enc_reverse),
                        self.report.map_or(0, |r| r.period / MS)
                    );
                    out.reply(from, seq, line);
                    return Some(());
                }
                Some(_) => {
                    match option(first)? {
                        ('S', value) => {
                            self.cfg.enc_pulses_per_mm =
                                number(Some(&value)).filter(|v| *v > 0.0)?;
                        }
                        ('R', value) => self.cfg.enc_reverse = whole(Some(&value), 0, 1)? == 1,
                        ('C', value) => {
                            let scale = whole(Some(&value), 1, 4)?;
                            if scale == 3 {
                                return None;
                            }
                            self.cfg.enc_scale = scale as u8;
                        }
                        _ => return None,
                    }
                    // Site: every valid `M318` setting clears the encoder counters.
                    self.clear_encoder(now);
                }
            },
            319 => {
                let (letter, value) = option(first)?;
                let pin = whole(Some(&value), 0, 1)? as usize;
                match letter {
                    'V' => {
                        // Site: needs `M316 2`. ASSUMPTION: ignored in the other modes.
                        if self.cfg.enc_mode != 2 {
                            return None;
                        }
                        let line = format!("I{pin} V{}", u8::from(self.enc_inputs[pin]));
                        out.reply(from, seq, line);
                        return Some(());
                    }
                    'T' => self.enc_reports[pin] = Some(from),
                    'S' => self.enc_reports[pin] = None,
                    _ => return None,
                }
            }
            330 => {
                let pin = lettered(first, 'P', 0, 3)? as usize;
                let state = lettered(args.get(1), 'V', 0, 1)? == 1;
                if self.cfg.output_fn[pin].0 != 0 {
                    self.counters.errors += 1;
                    out.reply(from, seq, OUTPUT_HAS_FUNCTION);
                    return Some(());
                }
                self.manual_out[pin] = state;
            }
            331 => {
                let (letter, value) = option(first)?;
                let pin = whole(Some(&value), 0, 3)? as usize;
                match letter {
                    'V' => {
                        let line = format!("I{pin} V{}", u8::from(self.inputs[pin]));
                        out.reply(from, seq, line);
                        return Some(());
                    }
                    'T' => self.input_reports[pin] = Some(from),
                    'S' => self.input_reports[pin] = None,
                    _ => return None,
                }
            }
            332 | 333 => {
                let inputs = code == 332;
                let (pin_letter, tag) = if inputs { ('I', 'I') } else { ('P', 'O') };
                let table = if inputs {
                    self.cfg.input_fn
                } else {
                    self.cfg.output_fn
                };
                let line = |pin: usize| {
                    let (function, value) = table[pin];
                    format!("{tag}{pin} F{function} V{}", fmt2(value))
                };
                if args.is_empty() {
                    for pin in 0..4 {
                        out.reply(from, seq, line(pin));
                    }
                    return Some(());
                }
                // Site: pin, function and value may come in any order.
                let (mut pin, mut function, mut value) = (None, None, None);
                for token in args {
                    match option(Some(token))? {
                        (l, rest) if l == pin_letter => pin = Some(whole(Some(&rest), 0, 3)?),
                        ('F', rest) => {
                            function = Some(whole(Some(&rest), 0, if inputs { 4 } else { 2 })?);
                        }
                        ('V', rest) => value = Some(number(Some(&rest))?),
                        _ => return None,
                    }
                }
                let pin = pin? as usize;
                if function.is_none() && value.is_none() {
                    out.reply(from, seq, line(pin));
                    return Some(());
                }
                let slot = if inputs {
                    &mut self.cfg.input_fn[pin]
                } else {
                    &mut self.cfg.output_fn[pin]
                };
                if let Some(function) = function {
                    // ASSUMPTION: a function given without a value gets the value 0.
                    *slot = (function as u8, value.unwrap_or(0.0));
                } else if let Some(value) = value {
                    slot.1 = value;
                }
                if !inputs {
                    // Site: assigning a function first turns the output off.
                    self.manual_out[pin] = false;
                }
            }
            389 => {
                self.cfg.eth_enabled = whole(first, 0, 1)? == 1;
                // Site: the flag and the current configuration are saved at once; enabling
                // also initialises Ethernet now, disabling does not close anything.
                self.net_saved = self.net.clone();
                if self.cfg.eth_enabled {
                    self.init_ethernet();
                }
            }
            390 => self.net.port = whole(first, 1, 65_535)? as u16,
            391..=394 => {
                let address = bytes::<4>(args)?;
                match code {
                    391 => self.net.ip = address,
                    392 => self.net.dns = address,
                    393 => self.net.gateway = address,
                    _ => self.net.subnet = address,
                }
            }
            395 => self.net.mac = bytes::<6>(args)?,
            396 => {
                // Site: saves, then initialises the server whatever the enable flag says.
                self.net_saved = self.net.clone();
                self.init_ethernet();
            }
            397 => {
                for line in self.net.lines() {
                    out.reply(from, seq, line);
                }
                return Some(());
            }
            398 => {
                for line in self.live_lines() {
                    out.reply(from, seq, line);
                }
                return Some(());
            }
            399 => {
                // Site: restores and saves the reset values, re-initialises at once and
                // answers with the six lines; the enable flag is untouched.
                self.net = Net::reset();
                self.net_saved = Net::reset();
                self.init_ethernet();
                for line in self.net.lines() {
                    out.reply(from, seq, line);
                }
                return Some(());
            }
            _ => {
                self.counters.errors += 1;
                out.reply(from, seq, UNKNOWN_GCODE);
                return Some(());
            }
        }
        out.reply(from, seq, "Ok");
        Some(())
    }
}

/// `N` decimal bytes (0–255), one per argument.
fn bytes<const N: usize>(args: &[&str]) -> Option<[u8; N]> {
    let mut out = [0u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = whole(args.get(i), 0, 255)? as u8;
    }
    Some(out)
}

impl Device for Conveyor {
    fn on_line(&mut self, now: Micros, from: LinkId, seq: u64, line: &str, out: &mut Outbox) {
        if self.restarting_until.is_some() {
            self.counters.lines_lost_while_restarting += 1;
            return;
        }
        self.advance(now);
        // ASSUMPTION: the 128-character limit of the serial port also applies to TCP.
        if line.chars().filter(|c| !c.is_control()).count() > MAX_LINE {
            self.counters.overlong_lines += 1;
            out.reply(from, seq, LINE_TOO_LONG);
            return;
        }
        let text = line.trim();
        let mut tokens = text.split_whitespace();
        let Some(head) = tokens.next() else {
            return;
        };
        self.counters.commands += 1;
        // Site: names and letters are case-sensitive, so `m310` is not an M-code.
        let code = head
            .strip_prefix('M')
            .filter(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u32>().ok());
        match code {
            Some(code) => {
                let args: Vec<&str> = tokens.collect();
                if self.m_command(now, from, seq, code, &args, out).is_none() {
                    self.counters.ignored += 1;
                }
            }
            None => self.text_command(now, from, seq, text, out),
        }
        // A stop request on a belt that is already standing still is done at once.
        self.advance(now);
    }

    fn poll(&mut self, now: Micros, out: &mut Outbox) {
        while let Some(t) = self.next_event().filter(|t| *t <= now) {
            self.fire(t, out);
        }
        self.advance(now);
    }

    fn deadline(&self) -> Option<Micros> {
        self.next_event()
    }

    fn snapshot(&self, now: Micros) -> serde_json::Value {
        let (position, speed) = self.motor_at(now);
        let target_speed = match self.drive {
            Drive::Speed { target } => target,
            _ => 0.0,
        };
        let move_target = match &self.drive {
            Drive::Position(m) => Some(m.to),
            _ => None,
        };
        let functions = |table: &[(u8, f64); 4]| -> Vec<serde_json::Value> {
            table
                .iter()
                .map(|(function, value)| json!({ "function": function, "value": value }))
                .collect()
        };
        json!({
            "kind": "conveyor",
            "profile": match self.persona {
                Persona::Conveyor => "x-conveyor",
                Persona::Encoder => "x-encoder",
            },
            // Conveyors have no homing; the field is here so every model has it.
            "homed": true,
            "mode": self.cfg.mode,
            "position": position,
            "velocity": speed,
            "targetVelocity": target_speed,
            "moving": speed != 0.0 || matches!(self.drive, Drive::Position(_)),
            "moveTarget": move_target,
            "positionReached": self.reached,
            "queueLength": usize::from(matches!(self.drive, Drive::Position(_))),
            "restarting": self.restarting_until.is_some(),
            "motor": {
                "pulsesPerMm": self.cfg.pulses_per_mm,
                "reverse": self.cfg.reverse,
                "runWithEncoder": self.cfg.run_with_encoder,
                "acceleration": self.cfg.accel,
                "positionSpeed": self.cfg.position_speed,
                "buttonStartSpeed": self.button_start_speed,
                "speedLimit": self.speed_limit(),
            },
            "pins": { "pul": self.pins[0], "dir": self.pins[1], "en": self.pins[2] },
            "encoder": {
                "mode": self.cfg.enc_mode,
                "position": self.encoder_value(now),
                "scale": self.cfg.enc_scale,
                "pulsesPerMm": self.cfg.enc_pulses_per_mm,
                "reverse": self.cfg.enc_reverse,
                "reportPeriodMs": self.report.map_or(0, |r| r.period / MS),
                "channels": self.enc_inputs,
            },
            "belt": { "travel": self.belt_at(now), "externalSpeed": self.external_speed },
            "inputs": self.inputs,
            "inputFunctions": functions(&self.cfg.input_fn),
            "outputs": self.outputs_at(now),
            "outputFunctions": functions(&self.cfg.output_fn),
            "ethernet": {
                "enabled": self.cfg.eth_enabled,
                "configured": self.net.lines(),
                "saved": self.net_saved.lines(),
                "live": self.live_lines(),
            },
            "address": self.cfg.address,
            "conveyor": {
                "commands": self.counters.commands,
                "errors": self.counters.errors,
                "ignored": self.counters.ignored,
                "overlongLines": self.counters.overlong_lines,
                "linesLostWhileRestarting": self.counters.lines_lost_while_restarting,
            },
        })
    }

    fn set_input(&mut self, now: Micros, name: &str, value: f64, out: &mut Outbox) -> Result<()> {
        self.advance(now);
        let level = value != 0.0;
        match name {
            "belt" => {
                if !value.is_finite() {
                    return Err(Error::invalid("the belt speed must be a finite number"));
                }
                self.external_speed = value;
            }
            "I0" | "I1" | "I2" | "I3" => {
                let pin = usize::from(name.as_bytes()[1] - b'0');
                if self.inputs[pin] != level {
                    self.inputs[pin] = level;
                    // Site: change reports follow the raw level, functions the debounced one.
                    if let Some(link) = self.input_reports[pin] {
                        out.report(link, format!("I{pin} V{}", u8::from(level)));
                    }
                    self.input_pending[pin] = level.then_some(now + DEBOUNCE);
                }
            }
            "encoderA" | "encoderB" => {
                let pin = usize::from(name == "encoderB");
                if self.enc_inputs[pin] != level {
                    self.enc_inputs[pin] = level;
                    if let (2, Some(link)) = (self.cfg.enc_mode, self.enc_reports[pin]) {
                        out.report(link, format!("I{pin} V{}", u8::from(level)));
                    }
                }
            }
            _ => {
                return Err(Error::invalid(format!(
                    "conveyor inputs are belt, I0..I3, encoderA and encoderB, not {name}"
                )))
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_integrates_speed_changes_and_reversals() {
        let close = |got: (f64, f64), want: (f64, f64)| {
            assert!(
                (got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9,
                "{got:?} is not {want:?}"
            );
        };
        // 0 → 100 mm/s at 500 mm/s²: reached after 0.2 s, 10 mm travelled.
        close(ramp(0.0, 100.0, 500.0, 0.1), (50.0, 2.5));
        close(ramp(0.0, 100.0, 500.0, 0.2), (100.0, 10.0));
        close(ramp(0.0, 100.0, 500.0, 1.2), (100.0, 110.0));
        // A reversal passes through zero: +100 → −100 takes 0.4 s and ends where it began.
        close(ramp(100.0, -100.0, 500.0, 0.4), (-100.0, 0.0));
        // No ramp when the acceleration is zero.
        close(ramp(0.0, 80.0, 0.0, 0.5), (80.0, 40.0));
    }

    #[test]
    fn argument_helpers_are_strict() {
        assert_eq!(number(Some(&"12.5")), Some(12.5));
        assert_eq!(number(Some(&"-3")), Some(-3.0));
        assert_eq!(number(Some(&"1e3")), None);
        assert_eq!(number(None), None);
        assert_eq!(whole(Some(&"3"), 0, 3), Some(3));
        assert_eq!(whole(Some(&"4"), 0, 3), None);
        assert_eq!(whole(Some(&"1.5"), 0, 3), None);
        assert_eq!(lettered(Some(&"P2"), 'P', 0, 2), Some(2));
        assert_eq!(lettered(Some(&"V2"), 'P', 0, 2), None);
        assert_eq!(lettered(Some(&"p2"), 'P', 0, 2), None);
        assert_eq!(
            bytes::<4>(&["192", "168", "0", "2"]),
            Some([192, 168, 0, 2])
        );
        assert_eq!(bytes::<4>(&["192", "168", "0"]), None);
        assert_eq!(bytes::<4>(&["192", "168", "0", "256"]), None);
    }
}
