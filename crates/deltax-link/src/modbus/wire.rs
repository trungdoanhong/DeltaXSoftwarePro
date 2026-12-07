//! How a request reaches a Modbus device and its answer comes back: over TCP, over a serial
//! line (RTU), or straight into a register bank in memory (the simulated I/O module).
//! Blocking: every Modbus link has a thread of its own.

use super::codec::{
    response_pdu_len, rtu_frame, rtu_unframe, tcp_frame, tcp_header, Fault, Request, Response,
    MBAP_LEN,
};
use super::server::{answer, Bank};
use deltax_contract::{Error, ErrorCode, Parity, Result};
use serialport::SerialPort;
use std::io::{ErrorKind as IoKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a device may take to answer one request.
pub(crate) const RESPONSE_TIMEOUT: Duration = Duration::from_millis(1000);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// Why a request got no usable answer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WireError {
    /// The device refused, or answered something else: the line itself works.
    Fault(Fault),
    /// No answer in time.
    Timeout,
    /// The connection is gone.
    Lost(String),
}

pub(crate) trait Wire: Send {
    fn transact(&mut self, request: &Request) -> std::result::Result<Response, WireError>;
}

// ───────────────────────────── TCP ─────────────────────────────

pub(crate) struct TcpWire {
    stream: TcpStream,
    unit: u8,
    transaction: u16,
    target: String,
}

impl TcpWire {
    /// Blocks for up to [`CONNECT_TIMEOUT`] per address.
    pub(crate) fn connect(host: &str, port: u16, unit: u8) -> Result<Self> {
        let host = host.trim();
        if host.is_empty() {
            return Err(Error::invalid("the address of the Modbus device is empty"));
        }
        let target = format!("{host}:{port}");
        let name = host.trim_start_matches('[').trim_end_matches(']');
        let addresses = (name, port).to_socket_addrs().map_err(|e| {
            Error::new(
                ErrorCode::NotFound,
                format!("the address {target} cannot be found ({e})"),
            )
        })?;
        let mut last = None;
        for address in addresses {
            match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
                Ok(stream) => {
                    let _ = stream.set_nodelay(true);
                    return Ok(Self {
                        stream,
                        unit,
                        transaction: 0,
                        target,
                    });
                }
                Err(e) => last = Some(e),
            }
        }
        Err(match last {
            Some(e) if e.kind() == IoKind::TimedOut => Error::timeout(format!(
                "no answer from {target} within {} s",
                CONNECT_TIMEOUT.as_secs()
            )),
            Some(e) if e.kind() == IoKind::ConnectionRefused => Error::new(
                ErrorCode::Io,
                format!("{target} refused the connection: no Modbus TCP server answers there"),
            ),
            Some(e) => Error::new(ErrorCode::Io, format!("cannot connect to {target}: {e}")),
            None => Error::new(
                ErrorCode::NotFound,
                format!("the address {target} cannot be found"),
            ),
        })
    }

    /// Fill `buf`, giving up at `deadline`. `Timeout` only when nothing of it came: a frame
    /// that stops half way leaves the stream out of step, which ends the connection.
    fn read_full(&mut self, buf: &mut [u8], deadline: Instant, fresh: bool) -> WireResult<()> {
        let mut got = 0;
        while got < buf.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(if got == 0 && fresh {
                    WireError::Timeout
                } else {
                    WireError::Lost(format!(
                        "{} stopped in the middle of an answer",
                        self.target
                    ))
                });
            }
            let _ = self.stream.set_read_timeout(Some(left));
            match self.stream.read(&mut buf[got..]) {
                Ok(0) => {
                    return Err(WireError::Lost(format!(
                        "{} closed the connection",
                        self.target
                    )))
                }
                Ok(n) => got += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        IoKind::WouldBlock | IoKind::TimedOut | IoKind::Interrupted
                    ) => {}
                Err(e) => {
                    return Err(WireError::Lost(format!(
                        "the connection to {} was lost: {e}",
                        self.target
                    )))
                }
            }
        }
        Ok(())
    }
}

type WireResult<T> = std::result::Result<T, WireError>;

impl Wire for TcpWire {
    fn transact(&mut self, request: &Request) -> WireResult<Response> {
        self.transaction = self.transaction.wrapping_add(1);
        let frame = tcp_frame(self.transaction, self.unit, &request.encode());
        self.stream.write_all(&frame).map_err(|e| {
            WireError::Lost(format!("the connection to {} was lost: {e}", self.target))
        })?;
        let deadline = Instant::now() + RESPONSE_TIMEOUT;
        loop {
            let mut header = [0u8; MBAP_LEN];
            self.read_full(&mut header, deadline, true)?;
            let Some((transaction, _unit, len)) = tcp_header(&header) else {
                return Err(WireError::Lost(format!(
                    "{} sent something that is not Modbus TCP",
                    self.target
                )));
            };
            let mut pdu = vec![0u8; len];
            self.read_full(&mut pdu, deadline, false)?;
            // A late answer to a request that was given up.
            if transaction != self.transaction {
                continue;
            }
            return Response::decode(request, &pdu).map_err(WireError::Fault);
        }
    }
}

// ───────────────────────────── RTU ─────────────────────────────

pub(crate) struct RtuWire {
    port: Box<dyn SerialPort>,
    unit: u8,
    name: String,
    /// Silence between two frames: 3.5 characters, and never under 2 ms.
    gap: Duration,
    quiet_since: Instant,
}

/// Poll timeout of the serial port: how fine the answer time limit is.
const RTU_READ_SLICE: Duration = Duration::from_millis(10);

impl RtuWire {
    pub(crate) fn open(name: &str, baud: u32, parity: Parity, unit: u8) -> Result<Self> {
        if name.trim().is_empty() {
            return Err(Error::invalid("the serial port name is empty"));
        }
        if baud == 0 {
            return Err(Error::invalid(format!(
                "the baud rate of {name} must be greater than 0"
            )));
        }
        let parity = match parity {
            Parity::None => serialport::Parity::None,
            Parity::Even => serialport::Parity::Even,
            Parity::Odd => serialport::Parity::Odd,
        };
        let port = crate::serial::open_raw(name, baud, parity, RTU_READ_SLICE)?;
        // 11 bits a character.
        let gap = Duration::from_micros((3.5 * 11.0 * 1e6 / baud as f64) as u64)
            .max(Duration::from_millis(2));
        Ok(Self {
            port,
            unit,
            name: name.to_string(),
            gap,
            quiet_since: Instant::now(),
        })
    }

    fn lost(&self, detail: impl std::fmt::Display) -> WireError {
        WireError::Lost(format!("{} was disconnected ({detail})", self.name))
    }
}

impl Wire for RtuWire {
    fn transact(&mut self, request: &Request) -> WireResult<Response> {
        let since = self.quiet_since.elapsed();
        if since < self.gap {
            std::thread::sleep(self.gap - since);
        }
        // Whatever is left of an earlier, late answer.
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        let frame = rtu_frame(self.unit, &request.encode());
        self.port
            .write_all(&frame)
            .and_then(|_| self.port.flush())
            .map_err(|e| self.lost(e))?;

        let deadline = Instant::now() + RESPONSE_TIMEOUT;
        let mut answer: Vec<u8> = Vec::with_capacity(64);
        let mut buf = [0u8; 256];
        let result = loop {
            // unit + PDU + two CRC bytes, once the head says how long the PDU is.
            let whole = answer
                .get(1..)
                .and_then(response_pdu_len)
                .map(|pdu| 1 + pdu + 2);
            if let Some(whole) = whole {
                if answer.len() >= whole {
                    break match rtu_unframe(&answer[..whole]) {
                        Some((unit, pdu)) if unit == self.unit => {
                            Response::decode(request, pdu).map_err(WireError::Fault)
                        }
                        Some(_) => Err(WireError::Fault(Fault::Malformed(
                            "an answer from another unit",
                        ))),
                        None => Err(WireError::Fault(Fault::Malformed(
                            "an answer with a wrong checksum",
                        ))),
                    };
                }
            }
            if Instant::now() >= deadline {
                break Err(if answer.is_empty() {
                    WireError::Timeout
                } else {
                    WireError::Fault(Fault::Malformed("an answer that stops half way"))
                });
            }
            match self.port.read(&mut buf) {
                Ok(0) if cfg!(unix) => break Err(self.lost("the device hung up")),
                Ok(n) => answer.extend_from_slice(&buf[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        IoKind::TimedOut | IoKind::WouldBlock | IoKind::Interrupted
                    ) => {}
                Err(e) => break Err(self.lost(e)),
            }
        };
        self.quiet_since = Instant::now();
        result
    }
}

// ───────────────────────────── memory ─────────────────────────────

/// Talks to a register bank in this process: the simulated I/O module.
pub(crate) struct BankWire {
    pub(crate) bank: Arc<dyn Bank>,
}

impl Wire for BankWire {
    fn transact(&mut self, request: &Request) -> WireResult<Response> {
        answer(self.bank.as_ref(), request).map_err(|e| WireError::Fault(Fault::Exception(e)))
    }
}
