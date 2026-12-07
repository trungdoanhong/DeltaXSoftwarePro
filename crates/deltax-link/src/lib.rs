//! Serial and TCP line links, port listing and hot-plug watching.
//!
//! OWNER: core-link. Public signatures below are the contract with `deltax-core`; change them
//! only through the lead ("contract issue").

mod framing;
pub mod modbus;
mod ports;
mod serial;
mod tcp;
mod watcher;

use async_trait::async_trait;
use deltax_contract::{Bus, Error, LinkConfig, LinkOpener, OpenLink, PortInfo, Result};
use std::sync::Arc;

/// Opens real links: [`LinkConfig::Serial`] (8N1, no flow control, DTR/RTS left as the OS
/// opens them), [`LinkConfig::Tcp`], and the Modbus links ([`LinkConfig::ModbusTcp`],
/// [`LinkConfig::ModbusRtu`]), which speak the lines of `deltax_contract::signal_lines`.
/// [`LinkConfig::Simulated`] is refused with `unsupported` — the engine handles simulated
/// links.
///
/// Framing: outgoing lines get `\n`; incoming bytes are split on `\n`, a trailing `\r` is
/// removed, empty lines are dropped, invalid UTF-8 is replaced lossily, and a line longer than
/// 4096 bytes is cut there (the rest continues as the next line; nothing is discarded). Each
/// line is stamped with `now_ms()` when its last bytes are read. When the port disappears or
/// the socket closes, the receiver gets `LinkEvent::Closed { reason: Some(disconnected) }` as
/// its last event; bytes of an unfinished line are dropped.
///
/// The receiver holds up to 1024 lines. When its owner does not take them, the link stops
/// reading (the data waits in the OS) instead of dropping lines. `close()` returns once the
/// OS port or socket is released, so it can be reopened right away; dropping the sink closes
/// the link too.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemLinks;

impl SystemLinks {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl LinkOpener for SystemLinks {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        match config {
            LinkConfig::Serial { port, baud } => serial::open(port, *baud).await,
            LinkConfig::Tcp { host, port } => tcp::open(host, *port).await,
            LinkConfig::ModbusTcp { host, port, unit } => {
                modbus::open_tcp(host, *port, *unit).await
            }
            LinkConfig::ModbusRtu {
                port,
                baud,
                parity,
                unit,
            } => modbus::open_rtu(port, *baud, *parity, *unit).await,
            LinkConfig::Simulated { model } => Err(Error::unsupported(format!(
                "simulated device \"{model}\" is not a system link: the engine opens simulators"
            ))),
        }
    }
}

/// Serial ports present now, USB ports first, then by name. Labels are friendly
/// (USB product / manufacturer when known). On macOS only `/dev/cu.*` names are listed.
pub fn list_ports() -> Result<Vec<PortInfo>> {
    ports::list()
}

/// Emits `CoreEvent::Ports` whenever the port list changes (polling, about once a second).
/// Stops when dropped.
pub struct PortWatcher {
    stop: tokio::sync::watch::Sender<bool>,
}

impl PortWatcher {
    /// Must be called inside a tokio runtime.
    pub fn spawn(bus: Bus) -> Self {
        watcher::spawn(bus, watcher::POLL_INTERVAL, Arc::new(list_ports))
    }
}

impl Drop for PortWatcher {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}
