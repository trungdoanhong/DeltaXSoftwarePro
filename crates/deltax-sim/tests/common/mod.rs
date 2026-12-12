//! Shared helpers for the simulator tests: a tiny scripted host on top of an `OpenLink`.
#![allow(dead_code)] // every test file uses its own part of this module

use deltax_contract::{Error, LinkEvent, OpenLink};
use deltax_sim::{SimOptions, Simulator};
use std::time::Duration;
use tokio::time::Instant;

/// Longest a test waits for a line it expects (simulated time under `start_paused`).
pub const PATIENCE: Duration = Duration::from_secs(120);

/// Tolerance in seconds for timings measured under paused time: tokio timers have a
/// resolution of one millisecond and round up.
pub const TICK: f64 = 0.0011;

/// One host attached to a simulated device.
pub struct Host {
    link: OpenLink,
}

impl Host {
    pub fn new(link: OpenLink) -> Host {
        Host { link }
    }

    pub fn description(&self) -> &str {
        &self.link.description
    }

    pub async fn send(&self, line: &str) {
        self.link
            .tx
            .send_line(line)
            .await
            .unwrap_or_else(|e| panic!("cannot send {line:?}: {e}"));
    }

    /// Write binary bytes after a line (the Elbot's `EBUF:BLOCK`).
    pub async fn send_bytes(&self, bytes: &[u8]) {
        self.link
            .tx
            .send_bytes(bytes)
            .await
            .unwrap_or_else(|e| panic!("cannot send {} bytes: {e}", bytes.len()));
    }

    pub async fn try_send(&self, line: &str) -> Result<(), Error> {
        self.link.tx.send_line(line).await
    }

    /// The next line, or `None` when nothing arrives within `within`.
    pub async fn line_within(&mut self, within: Duration) -> Option<String> {
        match tokio::time::timeout(within, self.link.rx.recv()).await {
            Ok(Some(LinkEvent::Line { text, .. })) => Some(text),
            Ok(Some(LinkEvent::Closed { reason })) => panic!("link closed: {reason:?}"),
            Ok(None) => panic!("link ended without a Closed event"),
            Err(_) => None,
        }
    }

    /// The next line; panics when the device stays silent.
    pub async fn line(&mut self) -> String {
        self.line_within(PATIENCE)
            .await
            .expect("the device sent nothing")
    }

    /// The next line must be exactly `expected`.
    pub async fn expect(&mut self, expected: &str) {
        let line = self.line().await;
        assert_eq!(line, expected);
    }

    /// Send `command` and return the next line.
    pub async fn ask(&mut self, command: &str) -> String {
        self.send(command).await;
        self.line_within(PATIENCE)
            .await
            .unwrap_or_else(|| panic!("no reply to {command:?}"))
    }

    /// Send `command`; the next line must be exactly `expected`.
    pub async fn exchange(&mut self, command: &str, expected: &str) {
        let reply = self.ask(command).await;
        assert_eq!(reply, expected, "reply to {command:?}");
    }

    /// Send `command`, expect `expected` and return how long the reply took.
    pub async fn timed(&mut self, command: &str, expected: &str) -> Duration {
        let start = Instant::now();
        self.exchange(command, expected).await;
        start.elapsed()
    }

    /// Send `command` and collect the next `count` lines.
    pub async fn ask_lines(&mut self, command: &str, count: usize) -> Vec<String> {
        self.send(command).await;
        let mut lines = Vec::new();
        for _ in 0..count {
            lines.push(self.line().await);
        }
        lines
    }

    /// Nothing may arrive for `period`.
    pub async fn expect_silence(&mut self, period: Duration) {
        if let Some(line) = self.line_within(period).await {
            panic!("expected silence, got {line:?}");
        }
    }

    /// Send `command`; the device must not answer within `period`.
    pub async fn expect_no_reply(&mut self, command: &str, period: Duration) {
        self.send(command).await;
        if let Some(line) = self.line_within(period).await {
            panic!("{command:?} should not be answered, got {line:?}");
        }
    }

    /// Wait for the link to close and return the reason (`None` after a requested close).
    pub async fn closed(&mut self) -> Option<Error> {
        loop {
            match tokio::time::timeout(PATIENCE, self.link.rx.recv()).await {
                Ok(Some(LinkEvent::Closed { reason })) => return reason,
                Ok(Some(LinkEvent::Line { .. })) => {}
                Ok(None) => panic!("link ended without a Closed event"),
                Err(_) => panic!("the link did not close"),
            }
        }
    }

    pub async fn close(&self) {
        self.link.tx.close().await;
    }
}

pub fn options(time_scale: f64, start_homed: bool) -> SimOptions {
    SimOptions {
        time_scale,
        start_homed,
    }
}

/// A simulator in real-time scale plus one attached host.
pub fn start(model: &str, start_homed: bool) -> (Simulator, Host) {
    let simulator = Simulator::spawn(model, options(1.0, start_homed)).expect("spawn");
    let host = Host::new(simulator.connect());
    (simulator, host)
}

/// `actual` is within `tolerance` of `expected` seconds.
#[track_caller]
pub fn assert_secs(actual: Duration, expected: f64, tolerance: f64) {
    let actual = actual.as_secs_f64();
    assert!(
        (actual - expected).abs() <= tolerance,
        "took {actual:.4} s, expected {expected:.4} s ± {tolerance}"
    );
}

/// A number field of a snapshot, addressed with a JSON pointer such as `/position/x`.
#[track_caller]
pub fn number(snapshot: &serde_json::Value, pointer: &str) -> f64 {
    snapshot
        .pointer(pointer)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_else(|| panic!("no number at {pointer} in {snapshot}"))
}

#[track_caller]
pub fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected} ± {tolerance}"
    );
}

// ───────────────────── Elbot joint buffer (EBUF) ─────────────────────

/// CRC-16/CCITT-FALSE, written again here so the test does not trust the simulator's.
pub fn crc(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for b in bytes {
        crc ^= (*b as u16) << 8;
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

/// Joint samples in degrees, packed as the arm's Python client packs them (`<7fHBB`).
pub fn encode(samples: &[[f64; 6]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for s in samples {
        for j in s {
            bytes.extend_from_slice(&(j.to_radians() as f32).to_le_bytes());
        }
        bytes.extend_from_slice(&0f32.to_le_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 0]);
    }
    bytes
}

/// What a degree value becomes after the trip through f32 radians.
pub fn f32_deg(deg: f64) -> f64 {
    f64::from(deg.to_radians() as f32).to_degrees()
}

/// `n` samples of J1 going from `from` to `to` degrees, smooth at both ends; J2 follows at a
/// third of J1.
pub fn smooth(n: usize, from: f64, to: f64) -> Vec<[f64; 6]> {
    (0..n)
        .map(|k| {
            let s = k as f64 / (n - 1) as f64;
            let s = s * s * (3.0 - 2.0 * s);
            let j1 = from + (to - from) * s;
            [j1, j1 / 3.0, 0.0, 0.0, 0.0, 0.0]
        })
        .collect()
}

pub fn angles(text: &str) -> Vec<f64> {
    text.split(',').map(|v| v.parse().unwrap()).collect()
}

/// `BEGIN` … `BLOCK` × n … `END`, every reply checked.
pub async fn upload(host: &mut Host, bank: usize, hz: f64, extra: &str, samples: &[[f64; 6]]) {
    let n = samples.len();
    let begin = format!("EBUF:BEGIN P{bank} N{n} H{hz:.3} {extra}");
    let ready = host.ask(begin.trim_end()).await;
    assert!(
        ready.starts_with(&format!("EBUF:READY P{bank} N{n} H{hz:.3} MAX6000 ")),
        "{ready}"
    );
    for start in (0..n).step_by(128) {
        let block = &samples[start..(start + 128).min(n)];
        let bytes = encode(block);
        host.send(&format!(
            "EBUF:BLOCK P{bank} I{start} N{} C{:04X}",
            block.len(),
            crc(&bytes)
        ))
        .await;
        host.send_bytes(&bytes).await;
        host.expect(&format!(
            "EBUF:BLOCKOK P{bank} I{start} N{} REC{}",
            block.len(),
            start + block.len()
        ))
        .await;
    }
    host.exchange(
        &format!("EBUF:END P{bank}"),
        &format!("EBUF:DONE P{bank} N{n}"),
    )
    .await;
}
