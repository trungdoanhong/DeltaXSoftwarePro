//! Modbus: the links of PLCs and I/O modules ([`open_tcp`], [`open_rtu`],
//! [`open_simulated`]), a server ([`server::ModbusServer`]) and the frames themselves
//! ([`codec`]).
//!
//! A Modbus device is opened as a line link like every other device: see
//! `deltax_contract::signal_lines` for the lines it speaks.

pub mod codec;
mod gateway;
pub mod server;
pub mod sim;
mod wire;

use deltax_contract::{Error, OpenLink, Parity, Result};
use std::sync::Arc;
use std::time::Duration;

/// The profile id and simulator model of the simulated I/O module.
pub const SIMULATED_MODEL: &str = "modbus-io";

/// Upper bound for the OS to open a serial port or resolve and reach an address.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

async fn off_the_runtime<T: Send + 'static>(
    what: String,
    open: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    match tokio::time::timeout(OPEN_TIMEOUT, tokio::task::spawn_blocking(open)).await {
        Ok(Ok(result)) => result,
        Ok(Err(e)) => Err(Error::internal(format!(
            "opening {what} failed unexpectedly: {e}"
        ))),
        Err(_) => Err(Error::timeout(format!(
            "{what} did not open within {} s",
            OPEN_TIMEOUT.as_secs()
        ))),
    }
}

/// Connect to a Modbus TCP server (a PLC, an I/O module).
pub(crate) async fn open_tcp(host: &str, port: u16, unit: u8) -> Result<OpenLink> {
    let description = format!("Modbus TCP {}:{port} unit {unit}", host.trim());
    let host = host.to_string();
    let wire = off_the_runtime(description.clone(), move || {
        wire::TcpWire::connect(&host, port, unit)
    })
    .await?;
    Ok(gateway::open(Box::new(wire), description))
}

/// Open a Modbus RTU device on a serial port.
pub(crate) async fn open_rtu(port: &str, baud: u32, parity: Parity, unit: u8) -> Result<OpenLink> {
    let letter = match parity {
        Parity::None => 'N',
        Parity::Even => 'E',
        Parity::Odd => 'O',
    };
    let description = format!("Modbus RTU {port} @{baud} 8{letter}1 unit {unit}");
    let name = port.to_string();
    let wire = off_the_runtime(description.clone(), move || {
        wire::RtuWire::open(&name, baud, parity, unit)
    })
    .await?;
    Ok(gateway::open(Box::new(wire), description))
}

/// A link to registers in this process: the device answers from `bank`.
pub fn open_bank(bank: Arc<dyn server::Bank>, description: impl Into<String>) -> OpenLink {
    gateway::open(Box::new(wire::BankWire { bank }), description.into())
}

/// The simulated I/O module: 256 of everything, each output wired back to the input of the
/// same number (coil n → discrete input n, holding register n → input register n), and
/// input register 100 counting seconds. Every link gets a fresh one.
pub fn open_simulated() -> OpenLink {
    let bank = Arc::new(sim::MemoryBank::loopback(256));
    let mut link = open_bank(bank.clone(), "simulated I/O module");
    link.simulated = Some(Arc::new(sim::BankProbe(bank)));
    link
}

/// A plain Modbus TCP client: one request, one answer. Blocking (call it from a thread or
/// `spawn_blocking`). The PLC of the tests is one of these; the app's own devices go
/// through [`open_tcp`].
pub struct TcpClient {
    wire: wire::TcpWire,
}

impl TcpClient {
    pub fn connect(host: &str, port: u16, unit: u8) -> Result<Self> {
        Ok(Self {
            wire: wire::TcpWire::connect(host, port, unit)?,
        })
    }

    pub fn request(&mut self, request: &codec::Request) -> Result<codec::Response> {
        use wire::Wire;
        self.wire.transact(request).map_err(|e| match e {
            wire::WireError::Fault(fault) => Error::new(
                deltax_contract::ErrorCode::DeviceRejected,
                format!("{fault:?}"),
            ),
            wire::WireError::Timeout => Error::timeout("the Modbus server did not answer"),
            wire::WireError::Lost(reason) => {
                Error::new(deltax_contract::ErrorCode::Disconnected, reason)
            }
        })
    }
}
