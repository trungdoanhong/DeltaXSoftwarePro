//! One error type for the whole app. Serialized to the UI and to MCP clients as
//! `{ "code": "portBusy", "message": "…" }`. `message` is plain English for logs and AI;
//! the UI localizes by `code` (i18n key `error.<code>`) and shows `message` as detail.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    // -- links
    /// The serial port is open in another program.
    PortBusy,
    /// The app refuses it: this person, plugin or AI has no right to do that.
    PermissionDenied,
    /// The computer refuses it: a port, camera or file the app may not open.
    SystemDenied,
    /// Port, device, program, variable, project… does not exist.
    NotFound,
    /// No reply within the time limit. For a motion command the outcome is unknown.
    Timeout,
    /// The link dropped while in use.
    Disconnected,
    NotConnected,
    AlreadyConnected,
    /// Nothing answered the handshake, or the answer was not a known device.
    NotRecognized,
    // -- requests
    InvalidArgument,
    /// The profile/device does not have this feature.
    Unsupported,
    /// The object changed since the caller read it (stale revision / expected value).
    Conflict,
    Busy,
    Cancelled,
    // -- device & safety
    /// The firmware answered with an error line (`Unknown:…`).
    DeviceRejected,
    /// The device is isolated after a timeout/disconnect until a new connection session.
    Quarantined,
    /// The cell is Faulted: an operator must reset the fault first.
    CellFaulted,
    /// Manual / remote motion is blocked while a program runs (cell is Auto).
    CellAuto,
    /// Motion is blocked until the device is homed.
    NotHomed,
    /// The homing motion completed but the following status read failed.
    HomeReadbackFailed,
    /// The robot's software stop is latched (after Stop): it takes only queries until the
    /// operator homes it again.
    Stopped,
    /// The emergency-stop signal of the cell is pressed, or cannot be read.
    EmergencyStop,
    /// A robot's drives report a fault (Elbot): every drive stopped, and the robot takes no
    /// move until its fault is cleared.
    DriveFault,
    OutOfWorkspace,
    // -- scripts
    /// The program has blocking diagnostics (GS1xxx).
    ScriptInvalid,
    /// A runtime error stopped the program (GSR1xxx).
    ScriptFault,
    // -- AI control
    /// The MCP client is read-only: "Allow AI control" is off.
    ControlDisabled,
    /// The action needs an explicit operator confirmation that AI/remote clients cannot give.
    ConfirmRequired,
    // -- generic
    Io,
    Internal,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn not_found(what: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::NotFound, format!("{what} not found"))
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, message)
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unsupported, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Timeout, message)
    }
    /// `what` was saved by someone else since the caller read revision `sent` of it.
    pub fn stale(what: impl std::fmt::Display, is: u64, sent: u64) -> Self {
        Self::new(
            ErrorCode::Conflict,
            format!("{what} is at revision {is}, not {sent}: it was saved by someone else"),
        )
    }
    pub fn is(&self, code: ErrorCode) -> bool {
        self.code == code
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let code = match e.kind() {
            K::NotFound => ErrorCode::NotFound,
            K::PermissionDenied => ErrorCode::SystemDenied,
            K::TimedOut => ErrorCode::Timeout,
            K::BrokenPipe | K::ConnectionReset | K::ConnectionAborted | K::UnexpectedEof => {
                ErrorCode::Disconnected
            }
            K::AddrInUse => ErrorCode::Busy,
            _ => ErrorCode::Io,
        };
        Self::new(code, e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::new(ErrorCode::InvalidArgument, e.to_string())
    }
}
