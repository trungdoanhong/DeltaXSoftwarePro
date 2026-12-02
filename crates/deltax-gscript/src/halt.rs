//! Why a running program stops before its last line.

use deltax_contract::Error;

#[derive(Clone, Debug)]
pub enum Halt {
    /// A runtime error in the script: bad expression, wrong argument, unknown target, a
    /// failed `assert`, a `waitUntil` that timed out…
    Error(String),
    /// The operator stopped the program (or its device command was cancelled).
    Stopped,
    /// The cell faulted for a reason outside this program.
    CellFaulted,
    /// A device command did not complete.
    Device {
        error: Error,
        device: String,
        command: String,
    },
    /// A script extension reported an error.
    Extension { error: Error, name: String },
}

impl From<String> for Halt {
    fn from(message: String) -> Self {
        Halt::Error(message)
    }
}

impl From<&str> for Halt {
    fn from(message: &str) -> Self {
        Halt::Error(message.to_string())
    }
}
