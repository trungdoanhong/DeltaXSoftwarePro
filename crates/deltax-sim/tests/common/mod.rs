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
