//! The contract of Delta X Software Pro.
//!
//! Everything that crosses a crate boundary or the Rust ⇄ UI boundary is declared here:
//! - [`types`]  — data shapes, mirrored 1:1 in `src/api/types.ts` (serde camelCase),
//! - [`error`]  — the single [`Error`] `{ code, message }` every API returns,
//! - [`events`] — [`CoreEvent`] and the broadcast [`Bus`],
//! - [`files`]  — the one place that reads and writes the files the app keeps,
//! - [`ports`]  — traits that let crates talk without depending on each other,
//! - [`protocol`] — the protocol ⇄ runtime seam ([`Protocol`], [`ProfileSource`]),
//! - [`signal_lines`] — the text lines a PLC or I/O module is spoken to in,
//! - [`plugins`] — plugin files, installed plugins and their permissions.
//!
//! OWNER: lead (contract). Do not edit from a feature crate; report a "contract issue" instead.

pub mod error;
pub mod events;
pub mod files;
pub mod phone;
pub mod plugins;
pub mod ports;
pub mod protocol;
pub mod signal_lines;
pub mod types;
pub mod vars;
pub mod vision;

pub use error::{Error, ErrorCode, Result};
pub use events::{Bus, CoreEvent};
pub use phone::*;
pub use plugins::*;
pub use ports::*;
pub use protocol::*;
pub use types::*;
pub use vision::*;
