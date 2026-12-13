//! The Elbot's joint buffer (`EBUF:`, `G120`): two banks of joint samples the host uploads
//! as binary blocks and the arm then plays in time.
//!
//! Source: the Elbot firmware (`ExecBuffer`, the `EBUF:` receiver, `G120` and the planner's
//! playback), read as the device's truth. This module holds the banks, the upload checks, the
//! binary transfer of one block and the firmware's reconstruction between samples; the arm
//! (`robot_elbot.rs`) owns playback, because it owns the joints and the command queue.
//!
//! A sample is 32 bytes, little-endian: `joints[6]` (f32 radians, J1..J6), `speed` (f32,
//! ≥ 0), `dwell_ms` (u16, must be 0), `flags` (u8, must be 0), `reserved` (u8, must be 0).

use crate::arm;
use crate::device::{LinkId, Micros, Outbox, MS};
use serde_json::json;

pub(crate) const BANKS: usize = 2;
pub(crate) const MAX_POINTS: usize = 6000;
pub(crate) const POINT_SIZE: usize = 32;
pub(crate) const MAX_POINTS_PER_BLOCK: usize = 128;
/// A block's bytes must keep coming: more than 1 s without one aborts the transfer.
const BINARY_TIMEOUT: Micros = 1_000 * MS;
/// The drives' cycle (the firmware's default and minimum): the fastest sample rate is
/// 1000 / 2 ms = 500 Hz, and a seam between banks is one cycle long.
const CYCLE_S: f64 = 0.002;
const SAMPLE_RATE_TOLERANCE_HZ: f64 = 0.001;
const VELOCITY_TOLERANCE: f64 = 1.01;
const ACCELERATION_TOLERANCE: f64 = 1.02;
const VELOCITY_EPSILON: f64 = 0.05;
const ACCELERATION_EPSILON: f64 = 2.0;
/// `G120`: the first sample may be this far from the arm's joints.
pub(crate) const MAX_START_ERROR_DEG: f64 = 0.5;
const START_VELOCITY_TOLERANCE: f64 = 1.02;
/// `EBUF:QUEUE`: the next bank's first sample may be this far from the last one (0.5°).
const MAX_SEAM_ERROR_RAD: f64 = 0.008_726_646;
const SEAM_VELOCITY_TOLERANCE: f64 = 1.02;
const SEAM_VELOCITY_EPSILON: f64 = 0.05;

pub(crate) fn max_sample_hz() -> f64 {
    1.0 / CYCLE_S
}

/// CRC-16/CCITT-FALSE (polynomial 0x1021, initial value 0xFFFF): the block checksum.
pub(crate) fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// One joint sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Point {
    pub joints: [f32; 6],
    pub speed: f32,
    pub dwell_ms: u16,
    pub flags: u8,
    pub reserved: u8,
}

impl Point {
    /// Read one sample from 32 little-endian bytes.
    pub fn read(b: &[u8; POINT_SIZE]) -> Point {
        let f = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Point {
            joints: std::array::from_fn(|n| f(n * 4)),
            speed: f(24),
            dwell_ms: u16::from_le_bytes([b[28], b[29]]),
            flags: b[30],
            reserved: b[31],
        }
    }

    fn joint(&self, axis: usize) -> f64 {
        f64::from(self.joints[axis])
    }
}

// ───────────────────── reconstruction between samples ─────────────────────
//
// The firmware's shape-preserving C1 Hermite: harmonic tangents (no overshoot beyond the
// adjacent samples), exact samples, continuous velocity at interior samples. Units are radians
// and sample intervals.

#[derive(Clone, Copy, Debug)]
struct Segment {
    p: f64,
    m: f64,
    b: f64,
    a: f64,
}

impl Segment {
    fn position(&self, u: f64) -> f64 {
        self.p + u * (self.m + u * (self.b + u * self.a))
    }

    fn velocity(&self, u: f64) -> f64 {
        self.m + u * (2.0 * self.b + 3.0 * self.a * u)
    }

    fn acceleration(&self, u: f64) -> f64 {
        2.0 * self.b + 6.0 * self.a * u
    }

    /// The largest |velocity| and |acceleration| over the segment.
    fn bounds(&self) -> (f64, f64) {
        let mut v = self.velocity(0.0).abs().max(self.velocity(1.0).abs());
        if self.a != 0.0 {
            let u = -self.b / (3.0 * self.a);
            if u > 0.0 && u < 1.0 {
                v = v.max(self.velocity(u).abs());
            }
        }
        let acc = self
            .acceleration(0.0)
            .abs()
            .max(self.acceleration(1.0).abs());
        (v, acc)
    }
}

/// Acceleration over one drive cycle that straddles a seam between two banks.
fn join_acceleration(left: &Segment, left_hz: f64, right: &Segment, right_hz: f64, dt: f64) -> f64 {
    let (_, la) = left.bounds();
    let (_, ra) = right.bounds();
    (la * left_hz * left_hz).max(ra * right_hz * right_hz)
        + (right.velocity(0.0) * right_hz - left.velocity(1.0) * left_hz).abs() / dt
        + 2.0 * (right.position(0.0) - left.position(1.0)).abs() / (dt * dt)
}

fn tangent(points: &[Point], i: usize, axis: usize, rest_start: bool, rest_stop: bool) -> f64 {
    let count = points.len();
    if i == 0 {
        return if rest_start {
            0.0
        } else {
            points[1].joint(axis) - points[0].joint(axis)
        };
    }
    if i == count - 1 {
        return if rest_stop {
            0.0
        } else {
            points[i].joint(axis) - points[i - 1].joint(axis)
        };
    }
    let left = points[i].joint(axis) - points[i - 1].joint(axis);
    let right = points[i + 1].joint(axis) - points[i].joint(axis);
    if left * right <= 0.0 {
        0.0
    } else {
        2.0 * left * right / (left + right)
    }
}

fn segment(points: &[Point], i: usize, axis: usize, rest_start: bool, rest_stop: bool) -> Segment {
    let p = points[i].joint(axis);
    let d = points[i + 1].joint(axis) - p;
    let m = tangent(points, i, axis, rest_start, rest_stop);
    let n = tangent(points, i + 1, axis, rest_start, rest_stop);
    Segment {
        p,
        m,
        b: 3.0 * d - 2.0 * m - n,
        a: m + n - 2.0 * d,
    }
}

/// The joint at fractional sample `index`, radians.
fn sample(points: &[Point], index: f64, axis: usize, rest_start: bool, rest_stop: bool) -> f64 {
    let last = points.len() - 1;
    if index <= 0.0 {
        return points[0].joint(axis);
    }
    if index >= last as f64 {
        return points[last].joint(axis);
    }
    let i = index as usize;
    segment(points, i, axis, rest_start, rest_stop).position(index - i as f64)
}

// ───────────────────────────── banks ─────────────────────────────

#[derive(Clone, Debug)]
struct Bank {
    uploading: bool,
    ready: bool,
    running: bool,
    /// `S1`: the path starts from rest (zero tangent at the first sample).
    rest_start: bool,
    /// `T1`: the path ends at rest.
    rest_stop: bool,
    /// `C1`: another bank of the same job is expected to follow.
    continuation: bool,
    metrics_valid: bool,
    /// Extremes of the reconstructed curve, °/s and °/s².
    curve_velocity: [f64; 6],
    curve_acceleration: [f64; 6],
    expected: u16,
    received: u16,
    chunk: u16,
    job: u32,
    hz: f32,
    /// Finite differences of the samples, °/s and °/s².
    max_velocity: [f64; 6],
    max_acceleration: [f64; 6],
    first_velocity: [f64; 6],
    last_velocity: [f64; 6],
    points: Vec<Point>,
}

impl Default for Bank {
    fn default() -> Bank {
        Bank {
            uploading: false,
            ready: false,
            running: false,
            rest_start: true,
            rest_stop: true,
            continuation: false,
            metrics_valid: false,
            curve_velocity: [0.0; 6],
            curve_acceleration: [0.0; 6],
            expected: 0,
            received: 0,
            chunk: 0,
            job: 0,
            hz: 50.0,
            max_velocity: [0.0; 6],
            max_acceleration: [0.0; 6],
            first_velocity: [0.0; 6],
            last_velocity: [0.0; 6],
            points: Vec::new(),
        }
    }
}

/// The joint dynamics limits. Full checking is off at power-on, as on the arm; joints 4 and
/// 6 are always checked when a bank is finished, started or queued (no wrist jumps).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Dynamics {
    pub enabled: bool,
    /// °/s.
    pub max_velocity: [f64; 6],
    /// °/s².
    pub max_acceleration: [f64; 6],
}

impl Default for Dynamics {
    fn default() -> Dynamics {
        Dynamics {
            enabled: false,
            max_velocity: [180.0, 180.0, 180.0, 250.0, 250.0, 360.0],
            max_acceleration: [800.0; 6],
        }
    }
}

impl Dynamics {
    /// Whether `axis` is checked against the limits.
    fn checks(&self, axis: usize) -> bool {
        self.enabled || axis == 3 || axis == 5
    }
}

/// A block whose bytes are on their way.
#[derive(Clone, Debug)]
struct Binary {
    link: LinkId,
    /// The `EBUF:BLOCK` line: the block's answer is its reply.
    seq: u64,
    bank: usize,
    start: u16,
    points: u16,
    expected: usize,
    buf: Vec<u8>,
    crc: u16,
    last: Micros,
}

/// What an `EBUF:` line needs from the arm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Handled {
    /// Answered.
    Done,
    /// `EBUF:QUEUE` with a valid bank: the arm decides (`H` is 0 when not given).
    Queue { bank: usize, hz: f32 },
}

pub(crate) struct ExecBuffer {
    banks: [Bank; BANKS],
    pub dynamics: Dynamics,
    binary: Option<Binary>,
    bytes_ignored: u64,
}

fn degrees(rad: f64) -> f64 {
    rad.to_degrees()
}

impl ExecBuffer {
    pub fn new() -> ExecBuffer {
        ExecBuffer {
            banks: [Bank::default(), Bank::default()],
            dynamics: Dynamics::default(),
            binary: None,
            bytes_ignored: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn begin(
        &mut self,
        bank: usize,
        count: usize,
        hz: f32,
        rest_start: bool,
        rest_stop: bool,
        job: u32,
        chunk: u16,
        continuation: bool,
    ) -> bool {
        if bank >= BANKS || !(2..=MAX_POINTS).contains(&count) || self.banks[bank].running {
            return false;
        }
        let rate = f64::from(hz);
        if !rate.is_finite() || rate <= 0.0 || rate > max_sample_hz() + SAMPLE_RATE_TOLERANCE_HZ {
            return false;
        }
        self.banks[bank] = Bank {
            uploading: true,
            expected: count as u16,
            hz,
            rest_start,
            rest_stop,
            job,
            chunk,
            continuation,
            ..Bank::default()
        };
        true
    }

    fn upload_block(&mut self, bank: usize, start: u16, payload: &[u8], count: u16) -> bool {
        let (samples, _) = payload.as_chunks::<POINT_SIZE>();
        if bank >= BANKS || count == 0 || samples.len() < usize::from(count) {
            return false;
        }
        let dynamics = self.dynamics.clone();
        let m = &mut self.banks[bank];
        if !m.uploading || m.ready || start != m.received {
            return false;
        }
        if u32::from(start) + u32::from(count) > u32::from(m.expected) {
            return false;
        }
        let incoming: Vec<Point> = samples[..usize::from(count)]
            .iter()
            .map(Point::read)
            .collect();
        let mut max_velocity = m.max_velocity;
        let mut max_acceleration = m.max_acceleration;
        let mut first_velocity = m.first_velocity;
        let mut last_velocity = m.last_velocity;
        let hz = f64::from(m.hz);
        for (index, point) in incoming.iter().enumerate() {
            if !point.speed.is_finite()
                || point.speed < 0.0
                || point.dwell_ms != 0
                || point.flags != 0
                || point.reserved != 0
            {
                return false;
            }
            for (axis, (min, max)) in arm::LIMITS.iter().enumerate() {
                let deg = degrees(point.joint(axis));
                if !point.joints[axis].is_finite() || deg < min - 0.001 || deg > max + 0.001 {
                    return false;
                }
            }
            let absolute = usize::from(start) + index;
            let before = |back: usize| -> Point {
                if index >= back {
                    incoming[index - back]
                } else {
                    m.points[absolute - back]
                }
            };
            for axis in 0..6 {
                if absolute > 0 {
                    let previous = before(1);
                    let velocity = degrees(point.joint(axis) - previous.joint(axis)) * hz;
                    if !velocity.is_finite() {
                        return false;
                    }
                    if absolute == 1 {
                        first_velocity[axis] = velocity;
                    }
                    last_velocity[axis] = velocity;
                    max_velocity[axis] = max_velocity[axis].max(velocity.abs());
                    if dynamics.enabled
                        && velocity.abs()
                            > dynamics.max_velocity[axis] * VELOCITY_TOLERANCE + VELOCITY_EPSILON
                    {
                        return false;
                    }
                }
                if absolute > 1 {
                    let (p1, p2) = (before(1), before(2));
                    let acceleration =
                        degrees((point.joint(axis) - 2.0 * p1.joint(axis) + p2.joint(axis)).abs())
                            * hz
                            * hz;
                    if !acceleration.is_finite() {
                        return false;
                    }
                    max_acceleration[axis] = max_acceleration[axis].max(acceleration);
                    if dynamics.enabled
                        && acceleration
                            > dynamics.max_acceleration[axis] * ACCELERATION_TOLERANCE
                                + ACCELERATION_EPSILON
                    {
                        return false;
                    }
                }
            }
        }
        m.points.extend_from_slice(&incoming);
        m.max_velocity = max_velocity;
        m.max_acceleration = max_acceleration;
        m.first_velocity = first_velocity;
        m.last_velocity = last_velocity;
        m.received += count;
        true
    }

    fn finish(&mut self, bank: usize) -> bool {
        if bank >= BANKS {
            return false;
        }
        let m = &mut self.banks[bank];
        if !m.uploading || m.received != m.expected {
            return false;
        }
        m.uploading = false;
        m.ready = true;
        let valid = self.update_curve_metrics(bank);
        let m = &mut self.banks[bank];
        m.metrics_valid = valid;
        if !m.metrics_valid {
            m.ready = false;
            return false;
        }
        let (hz, rest_start, rest_stop) = (m.hz, m.rest_start, m.rest_stop);
        if !self.validate_dynamics(bank, hz, rest_start, rest_stop) {
            let m = &mut self.banks[bank];
            m.ready = false;
            m.metrics_valid = false;
            return false;
        }
        true
    }

    fn update_curve_metrics(&mut self, bank: usize) -> bool {
        let m = &mut self.banks[bank];
        if m.points.len() < 2 {
            return false;
        }
        let hz = f64::from(m.hz);
        for axis in 0..6 {
            let (mut max_v, mut max_a) = (0.0_f64, 0.0_f64);
            for i in 0..m.points.len() - 1 {
                let (v, a) = segment(&m.points, i, axis, m.rest_start, m.rest_stop).bounds();
                if !v.is_finite() || !a.is_finite() {
                    return false;
                }
                max_v = max_v.max(v);
                max_a = max_a.max(a);
            }
            m.curve_velocity[axis] = degrees(max_v) * hz;
            m.curve_acceleration[axis] = degrees(max_a) * hz * hz;
        }
        true
    }

    /// The firmware's admission of a finished bank (at `END`, `G120` and `QUEUE`).
    pub fn validate_dynamics(
        &self,
        bank: usize,
        hz: f32,
        check_start: bool,
        check_stop: bool,
    ) -> bool {
        let Some(m) = self.banks.get(bank) else {
            return false;
        };
        if !m.ready || !m.metrics_valid || m.expected < 2 {
            return false;
        }
        let rate = if hz > 0.0 && hz.is_finite() { hz } else { m.hz };
        let rate = f64::from(rate);
        if rate <= 0.0
            || rate > max_sample_hz() + SAMPLE_RATE_TOLERANCE_HZ
            || !rate.is_finite()
            || (rate - f64::from(m.hz)).abs() > SAMPLE_RATE_TOLERANCE_HZ
        {
            return false;
        }
        let d = &self.dynamics;
        for axis in (0..6).filter(|a| d.checks(*a)) {
            let (vmax, amax) = (d.max_velocity[axis], d.max_acceleration[axis]);
            if m.curve_velocity[axis] > vmax || m.curve_acceleration[axis] > amax {
                return false;
            }
            if m.max_velocity[axis] > vmax * VELOCITY_TOLERANCE + VELOCITY_EPSILON {
                return false;
            }
            let acceleration_limit = amax * ACCELERATION_TOLERANCE + ACCELERATION_EPSILON;
            if m.max_acceleration[axis] > acceleration_limit {
                return false;
            }
            let tick_hz = 1.0 / CYCLE_S;
            if check_start
                && !m.rest_start
                && m.first_velocity[axis].abs() * tick_hz > acceleration_limit
            {
                return false;
            }
            if check_stop
                && !m.rest_stop
                && m.last_velocity[axis].abs() * tick_hz > acceleration_limit
            {
                return false;
            }
        }
        true
    }

    fn clear(&mut self, bank: usize) {
        if bank < BANKS && !self.banks[bank].running {
            self.banks[bank] = Bank::default();
        }
    }

    /// The safety purge: every bank, running or not.
    pub fn abort_all(&mut self) {
        self.banks = [Bank::default(), Bank::default()];
    }

    pub fn is_ready(&self, bank: usize) -> bool {
        self.banks.get(bank).is_some_and(|b| b.ready)
    }

    pub fn is_running(&self, bank: usize) -> bool {
        self.banks.get(bank).is_some_and(|b| b.running)
    }

    pub fn set_running(&mut self, bank: usize, running: bool) -> bool {
        match self.banks.get_mut(bank) {
            Some(b) if b.ready || !running => {
                b.running = running;
                true
            }
            _ => false,
        }
    }

    /// Samples of a ready bank (0 otherwise).
    pub fn count(&self, bank: usize) -> usize {
        if self.is_ready(bank) {
            usize::from(self.banks[bank].expected)
        } else {
            0
        }
    }

    pub fn hz(&self, bank: usize) -> f32 {
        self.banks.get(bank).map_or(50.0, |b| b.hz)
    }

    pub fn job(&self, bank: usize) -> u32 {
        self.banks.get(bank).map_or(0, |b| b.job)
    }

    pub fn chunk(&self, bank: usize) -> u16 {
        self.banks.get(bank).map_or(0, |b| b.chunk)
    }

    pub fn expects_continuation(&self, bank: usize) -> bool {
        self.banks.get(bank).is_some_and(|b| b.continuation)
    }

    pub fn rest_start(&self, bank: usize) -> bool {
        self.banks.get(bank).is_some_and(|b| b.rest_start)
    }

    pub fn rest_stop(&self, bank: usize) -> bool {
        self.banks.get(bank).is_some_and(|b| b.rest_stop)
    }

    /// Anything uploading, ready or running.
    pub fn has_prepared_data(&self) -> bool {
        self.banks
            .iter()
            .any(|b| b.uploading || b.ready || b.running)
    }

    /// Playing time of a ready bank at `hz`, seconds.
    pub fn duration(&self, bank: usize, hz: f64) -> f64 {
        (self.count(bank).saturating_sub(1)) as f64 / hz
    }

    pub fn first_deg(&self, bank: usize) -> [f64; 6] {
        let p = self.banks[bank].points[0];
        std::array::from_fn(|a| degrees(p.joint(a)))
    }

    pub fn last_deg(&self, bank: usize) -> [f64; 6] {
        let p = self.banks[bank].points[self.banks[bank].points.len() - 1];
        std::array::from_fn(|a| degrees(p.joint(a)))
    }

    /// The joints at fractional sample `index` of a bank, degrees.
    pub fn sample_deg(&self, bank: usize, index: f64) -> [f64; 6] {
        let m = &self.banks[bank];
        std::array::from_fn(|a| degrees(sample(&m.points, index, a, m.rest_start, m.rest_stop)))
    }

    /// `G120`'s check of the first sample against the arm's joints. `Err` with the reply.
    pub fn start_check(&self, bank: usize, q: &[f64; 6]) -> std::result::Result<(), &'static str> {
        let first = self.first_deg(bank);
        for axis in 0..6 {
            let error = (first[axis] - q[axis]).abs();
            if !first[axis].is_finite() || error > MAX_START_ERROR_DEG {
                return Err("Unknown:Exec buffer start does not match robot state!");
            }
            if self.dynamics.enabled
                && error / CYCLE_S > self.dynamics.max_velocity[axis] * START_VELOCITY_TOLERANCE
            {
                return Err("Unknown:Exec buffer start exceeds joint velocity limit!");
            }
        }
        Ok(())
    }

    /// `EBUF:QUEUE`'s checks of `bank` following `active` (played at `active_hz`), apart from
    /// the playback state the arm checks. The rate it will play at, or `None`.
    pub fn queue_check(&self, active: usize, active_hz: f64, bank: usize, hz: f32) -> Option<f32> {
        if bank >= BANKS
            || bank == active
            || !self.is_ready(bank)
            || self.is_running(bank)
            || self.count(bank) < 2
        {
            return None;
        }
        let (a, b) = (&self.banks[active], &self.banks[bank]);
        if a.job != 0 && (!a.continuation || b.job != a.job || b.chunk != a.chunk.wrapping_add(1)) {
            return None;
        }
        let hz = if hz > 0.0 && hz.is_finite() { hz } else { b.hz };
        if !self.validate_dynamics(bank, hz, false, b.rest_stop) {
            return None;
        }
        let last = a.points[a.points.len() - 1];
        let first = b.points[0];
        for axis in 0..6 {
            let gap = (last.joint(axis) - first.joint(axis)).abs();
            if !gap.is_finite() || gap > MAX_SEAM_ERROR_RAD {
                return None;
            }
            if self.dynamics.checks(axis) {
                let velocity = degrees(gap) / CYCLE_S;
                if velocity
                    > self.dynamics.max_velocity[axis] * SEAM_VELOCITY_TOLERANCE
                        + SEAM_VELOCITY_EPSILON
                {
                    return None;
                }
            }
        }
        for axis in (0..6).filter(|a| self.dynamics.checks(*a)) {
            let n = a.points.len();
            let left = segment(&a.points, n - 2, axis, a.rest_start, a.rest_stop);
            let right = segment(&b.points, 0, axis, b.rest_start, b.rest_stop);
            let acceleration = degrees(join_acceleration(
                &left,
                active_hz,
                &right,
                f64::from(hz),
                CYCLE_S,
            ));
            if !acceleration.is_finite() || acceleration > self.dynamics.max_acceleration[axis] {
                return None;
            }
        }
        Some(hz)
    }

    // ───────────────────────── commands ─────────────────────────

    /// One `EBUF:` line; `body` is what follows `EBUF:`.
    pub fn command(
        &mut self,
        now: Micros,
        link: LinkId,
        seq: u64,
        body: &str,
        out: &mut Outbox,
    ) -> Handled {
        let mut reply = |text: String| out.reply(link, seq, text);
        let clean = body.trim();
        let word = clean.split([' ', '\t']).next().unwrap_or("");
        match word.to_ascii_uppercase().as_str() {
            "BEGIN" => {
                let bank = param_long(clean, 'P', -1);
                let count = param_long(clean, 'N', -1);
                let hz = param_float(clean, 'H', 50.0);
                let start = param_long(clean, 'S', 1);
                let stop = param_long(clean, 'T', 1);
                let job = param_long(clean, 'J', 0);
                let chunk = param_long(clean, 'K', 0);
                let cont = param_long(clean, 'C', 0);
                if !(0..BANKS as i64).contains(&bank) || !(2..=MAX_POINTS as i64).contains(&count) {
                    reply("Unknown:EBUF BEGIN expects P0/1 and valid N".into());
                } else if !(0..=1).contains(&start) || !(0..=1).contains(&stop) {
                    reply("Unknown:EBUF BEGIN S/T must be 0 or 1".into());
                } else if job < 0 || !(0..=65535).contains(&chunk) || !(0..=1).contains(&cont) {
                    reply("Unknown:EBUF BEGIN J/K/C values are invalid".into());
                } else if !self.begin(
                    bank as usize,
                    count as usize,
                    hz,
                    start != 0,
                    stop != 0,
                    job as u32,
                    chunk as u16,
                    cont != 0,
                ) {
                    reply("Unknown:Exec buffer begin failed!".into());
                } else {
                    let b = &self.banks[bank as usize];
                    reply(format!(
                        "EBUF:READY P{bank} N{count} H{:.3} MAX{MAX_POINTS} J{} K{} C{}",
                        b.hz,
                        b.job,
                        b.chunk,
                        u8::from(b.continuation)
                    ));
                }
            }
            "BLOCK" => {
                if self.binary.is_some() {
                    reply("Unknown:Exec binary already active!".into());
                    return Handled::Done;
                }
                let bank = param_long(clean, 'P', -1);
                let start = param_long(clean, 'I', -1);
                let count = param_long(clean, 'N', -1);
                let has_crc = hex_param_start(clean, 'C').is_some();
                if !(0..BANKS as i64).contains(&bank)
                    || !(0..=MAX_POINTS as i64).contains(&start)
                    || !(1..=MAX_POINTS_PER_BLOCK as i64).contains(&count)
                    || !has_crc
                {
                    reply("Unknown:EBUF BLOCK expects P/I/N/C".into());
                    return Handled::Done;
                }
                let m = &self.banks[bank as usize];
                if !m.uploading || start + count > i64::from(m.expected) {
                    reply("Unknown:Exec upload state invalid!".into());
                    return Handled::Done;
                }
                self.binary = Some(Binary {
                    link,
                    seq,
                    bank: bank as usize,
                    start: start as u16,
                    points: count as u16,
                    expected: count as usize * POINT_SIZE,
                    buf: Vec::with_capacity(count as usize * POINT_SIZE),
                    crc: param_hex16(clean, 'C', 0),
                    last: now,
                });
            }
            "END" => {
                let bank = param_long(clean, 'P', -1);
                if !(0..BANKS as i64).contains(&bank) {
                    reply("Unknown:EBUF END expects P0/1".into());
                } else if !self.finish(bank as usize) {
                    reply("Unknown:Exec buffer incomplete!".into());
                } else {
                    reply(format!("EBUF:DONE P{bank} N{}", self.count(bank as usize)));
                }
            }
            "QUEUE" => {
                let bank = param_long(clean, 'P', -1);
                if !(0..BANKS as i64).contains(&bank) {
                    reply("Unknown:EBUF QUEUE expects P0/1".into());
                } else {
                    return Handled::Queue {
                        bank: bank as usize,
                        hz: param_float(clean, 'H', 0.0),
                    };
                }
            }
            "CLEAR" => {
                let bank = param_long(clean, 'P', -1);
                if bank < 0 {
                    if self.banks.iter().any(|b| b.running) {
                        reply("Unknown:Exec buffer is running!".into());
                    } else {
                        self.abort_all();
                        reply("EBUF:CLEARED ALL".into());
                    }
                } else if bank >= BANKS as i64 {
                    reply("Unknown:EBUF CLEAR expects P0/1".into());
                } else if self.is_running(bank as usize) {
                    reply("Unknown:Exec buffer is running!".into());
                } else {
                    self.clear(bank as usize);
                    reply(format!("EBUF:CLEARED P{bank}"));
                }
            }
            "STATUS" => reply(self.status()),
            _ => reply("Unknown:EBUF command!".into()),
        }
        Handled::Done
    }

    fn status(&self) -> String {
        let mut text = String::from("EBUF:STATUS");
        for (i, b) in self.banks.iter().enumerate() {
            text += &format!(
                " P{i} READY={} UPLOAD={} RUN={} REC={}/{} H={:.3} J={} K={} CONT={}",
                u8::from(b.ready),
                u8::from(b.uploading),
                u8::from(b.running),
                b.received,
                b.expected,
                b.hz,
                b.job,
                b.chunk,
                u8::from(b.continuation),
            );
        }
        text
    }

    // ───────────────────────── binary transfer ─────────────────────────

    /// Bytes `link` still owes the block it announced (0: its bytes are text).
    pub fn expects(&self, link: LinkId) -> usize {
        match &self.binary {
            Some(b) if b.link == link => b.expected - b.buf.len(),
            _ => 0,
        }
    }

    /// Bytes from a link. Those of the announced block are kept; when it is complete it is
    /// checked and stored. Bytes nobody announced are ignored.
    pub fn on_bytes(&mut self, now: Micros, link: LinkId, bytes: &[u8], out: &mut Outbox) {
        let want = self.expects(link);
        if want == 0 {
            self.bytes_ignored += bytes.len() as u64;
            return;
        }
        let take = want.min(bytes.len());
        self.bytes_ignored += (bytes.len() - take) as u64;
        let Some(b) = self.binary.as_mut() else {
            return;
        };
        b.buf.extend_from_slice(&bytes[..take]);
        b.last = now;
        if b.buf.len() < b.expected {
            return;
        }
        let Some(b) = self.binary.take() else {
            return;
        };
        let text = if crc16(&b.buf) != b.crc {
            "Unknown:Exec binary CRC!".to_string()
        } else if !self.upload_block(b.bank, b.start, &b.buf, b.points) {
            "Unknown:Exec block rejected!".to_string()
        } else {
            format!(
                "EBUF:BLOCKOK P{} I{} N{} REC{}",
                b.bank, b.start, b.points, self.banks[b.bank].received
            )
        };
        out.reply(b.link, b.seq, text);
    }

    /// Drop the block in transfer with `text` on its link.
    pub fn abort_binary(&mut self, text: &str, out: &mut Outbox) {
        if let Some(b) = self.binary.take() {
            out.reply(b.link, b.seq, text);
        }
    }

    /// Drop the block in transfer without a word (a restart).
    pub fn forget_binary(&mut self) {
        self.binary = None;
    }

    /// A block whose bank was purged (cleared, a stop) is dropped.
    pub fn purge_stale_binary(&mut self, out: &mut Outbox) {
        if self
            .binary
            .as_ref()
            .is_some_and(|b| !self.banks[b.bank].uploading)
        {
            self.abort_binary("Unknown:Exec binary aborted by safety purge!", out);
        }
    }

    /// When the block in transfer times out.
    pub fn deadline(&self) -> Option<Micros> {
        self.binary.as_ref().map(|b| b.last + BINARY_TIMEOUT + MS)
    }

    pub fn poll(&mut self, now: Micros, out: &mut Outbox) {
        if self.deadline().is_some_and(|at| at <= now) {
            self.abort_binary("Unknown:Exec binary timeout!", out);
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let banks: Vec<_> = self
            .banks
            .iter()
            .map(|b| {
                json!({
                    "ready": b.ready,
                    "uploading": b.uploading,
                    "running": b.running,
                    "received": b.received,
                    "expected": b.expected,
                    "hz": b.hz,
                    "job": b.job,
                    "chunk": b.chunk,
                    "continuation": b.continuation,
                })
            })
            .collect();
        json!({
            "banks": banks,
            "blockInTransfer": self.binary.is_some(),
            "bytesIgnored": self.bytes_ignored,
        })
    }
}

// ───────────────────── parameters, read as the firmware reads them ─────────────────────

/// Where the value of `key` starts: the key opens a word (case ignored) and is followed by
/// a digit, a sign or a point.
fn param_start(body: &str, key: char) -> Option<usize> {
    let b = body.as_bytes();
    let key = key.to_ascii_uppercase() as u8;
    (0..b.len().saturating_sub(1)).find_map(|i| {
        let start = i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t';
        let next = b[i + 1];
        (b[i].to_ascii_uppercase() == key
            && start
            && (next.is_ascii_digit() || matches!(next, b'-' | b'+' | b'.')))
        .then_some(i + 1)
    })
}

/// Like `param_start`, for a hexadecimal value.
fn hex_param_start(body: &str, key: char) -> Option<usize> {
    let b = body.as_bytes();
    let key = key.to_ascii_uppercase() as u8;
    (0..b.len().saturating_sub(1)).find_map(|i| {
        let start = i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t';
        (b[i].to_ascii_uppercase() == key && start && b[i + 1].is_ascii_hexdigit()).then_some(i + 1)
    })
}

fn token(body: &str, start: usize) -> &str {
    let rest = &body[start..];
    rest.split([' ', '\t']).next().unwrap_or("")
}

/// A whole number (`strtol`: the leading digits count, a 32-bit value saturates).
pub(crate) fn param_long(body: &str, key: char, fallback: i64) -> i64 {
    let Some(start) = param_start(body, key) else {
        return fallback;
    };
    let t = token(body, start);
    let (sign, digits) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let digits: String = digits.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return fallback;
    }
    let value = digits
        .parse::<i64>()
        .unwrap_or(i64::MAX)
        .min(i64::from(i32::MAX) + 1);
    (sign * value).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
}

/// A number (`strtof`: the longest leading part that reads as one).
pub(crate) fn param_float(body: &str, key: char, fallback: f32) -> f32 {
    let Some(start) = param_start(body, key) else {
        return fallback;
    };
    let t = token(body, start);
    (1..=t.len())
        .rev()
        .filter(|n| t.is_char_boundary(*n))
        .find_map(|n| t[..n].parse::<f32>().ok())
        .unwrap_or(fallback)
}

/// A hexadecimal checksum (`strtoul` base 16, kept to 16 bits).
fn param_hex16(body: &str, key: char, fallback: u16) -> u16 {
    let Some(start) = hex_param_start(body, key) else {
        return fallback;
    };
    let t = token(body, start);
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_hexdigit()))
        .unwrap_or(t);
    let mut value: u32 = 0;
    let mut any = false;
    for c in t.chars() {
        let Some(d) = c.to_digit(16) else {
            break;
        };
        any = true;
        value = value.saturating_mul(16).saturating_add(d);
    }
    if any {
        (value & 0xFFFF) as u16
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(j: [f32; 6]) -> Point {
        Point {
            joints: j,
            ..Point::default()
        }
    }

    #[test]
    fn crc_is_ccitt_false() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
        assert_eq!(crc16(&[]), 0xFFFF);
    }

    #[test]
    fn a_sample_reads_little_endian() {
        let mut bytes = Vec::new();
        for v in [0.5_f32, -1.0, 0.0, 0.25, 2.0, -3.0, 7.0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(&[0x34, 0x12, 5, 6]);
        let p = Point::read(bytes.as_slice().try_into().unwrap());
        assert_eq!(p.joints, [0.5, -1.0, 0.0, 0.25, 2.0, -3.0]);
        assert_eq!(
            (p.speed, p.dwell_ms, p.flags, p.reserved),
            (7.0, 0x1234, 5, 6)
        );
    }

    #[test]
    fn a_block_needs_complete_samples_and_reads_only_the_declared_count() {
        let mut ebuf = ExecBuffer::new();
        assert!(ebuf.begin(0, 2, 50.0, true, true, 0, 0, false));
        let bytes = [0; 2 * POINT_SIZE];
        assert!(!ebuf.upload_block(0, 0, &bytes[..bytes.len() - 1], 2));
        assert!(ebuf.upload_block(0, 0, &bytes, 1));
        assert_eq!(ebuf.banks[0].points.len(), 1);
        assert!(ebuf.upload_block(0, 1, &bytes[..POINT_SIZE], 1));
        assert!(ebuf.finish(0));
    }

    #[test]
    fn parameters_read_as_the_firmware_reads_them() {
        let body = "BEGIN P1 N300 H62.5 S0 T1 J7 K2 C1";
        assert_eq!(param_long(body, 'P', -1), 1);
        assert_eq!(param_long(body, 'N', -1), 300);
        assert_eq!(param_float(body, 'H', 50.0), 62.5);
        assert_eq!(param_long(body, 'S', 1), 0);
        assert_eq!(param_long(body, 'C', 0), 1);
        // The N of BEGIN is not a parameter; a missing one falls back.
        assert_eq!(param_long("BEGIN P0", 'N', -1), -1);
        assert_eq!(param_float("BEGIN p0 h100", 'H', 50.0), 100.0);
        assert_eq!(param_long("X P1.7", 'P', -1), 1);
        assert_eq!(param_long("X P-3", 'P', -1), -3);
        assert_eq!(param_long("X P+", 'P', -1), -1);
        let block = "BLOCK P0 I128 N2 C1aF3";
        assert_eq!(param_long(block, 'I', -1), 128);
        assert_eq!(param_hex16(block, 'C', 0), 0x1AF3);
        assert_eq!(param_hex16("BLOCK C0x00FF", 'C', 0), 0x00FF);
        assert_eq!(hex_param_start("BLOCK P0 I0 N2", 'C'), None);
    }

    #[test]
    fn the_curve_passes_through_the_samples_without_overshoot() {
        let points: Vec<Point> = [0.0, 0.1, 0.3, 0.3, 0.2]
            .iter()
            .map(|v| point([*v, 0.0, 0.0, 0.0, 0.0, 0.0]))
            .collect();
        for (k, p) in points.iter().enumerate() {
            assert_eq!(
                sample(&points, k as f64, 0, true, true),
                f64::from(p.joints[0])
            );
        }
        for n in 0..=400 {
            let index = n as f64 / 100.0;
            let i = (index as usize).min(3);
            let (a, b) = (points[i].joint(0), points[i + 1].joint(0));
            let v = sample(&points, index, 0, true, true);
            assert!(
                v >= a.min(b) - 1e-12 && v <= a.max(b) + 1e-12,
                "{index}: {v}"
            );
        }
        // Equal steps away from the ends are straight lines.
        let ramp: Vec<Point> = (0..6)
            .map(|k| point([k as f32 * 0.01, 0.0, 0.0, 0.0, 0.0, 0.0]))
            .collect();
        let v = sample(&ramp, 2.5, 0, true, true);
        assert!((v - 0.025).abs() < 1e-9, "{v}");
    }

    /// Upload and finish a bank whose J1 goes through `values` (radians).
    fn load(ebuf: &mut ExecBuffer, bank: usize, values: &[f32]) {
        ebuf.clear(bank);
        assert!(ebuf.begin(bank, values.len(), 50.0, true, true, 0, 0, false));
        let mut bytes = Vec::new();
        for v in values {
            for x in [*v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
            bytes.extend_from_slice(&[0; 4]);
        }
        assert!(ebuf.upload_block(bank, 0, &bytes, values.len() as u16));
        assert!(ebuf.finish(bank));
    }

    #[test]
    fn a_seam_must_meet_the_last_sample() {
        let mut ebuf = ExecBuffer::new();
        load(&mut ebuf, 0, &[0.0, 0.05, 0.1]);
        load(&mut ebuf, 1, &[0.1, 0.15, 0.2]);
        assert_eq!(ebuf.queue_check(0, 50.0, 1, 0.0), Some(50.0));
        // Not behind itself, and not at another rate.
        assert_eq!(ebuf.queue_check(0, 50.0, 0, 0.0), None);
        assert_eq!(ebuf.queue_check(0, 50.0, 1, 60.0), None);
        // 0.02 rad (1.1°) away from the end of bank 0.
        load(&mut ebuf, 1, &[0.12, 0.2]);
        assert_eq!(ebuf.queue_check(0, 50.0, 1, 0.0), None);
    }
}
