//! User data: app settings, autosaved project folders, variables and the legacy importer.
//!
//! Nothing here needs a Save button: every change is written (debounced, atomic) to plain
//! text files, and `flush` forces pending writes before exit or relaunch.
//!
//! ```text
//! <data_dir>/settings.json            app settings
//! <data_dir>/recent.json              recent projects, last opened first
//! <project>/project.json              name, schema version, timestamps
//! <project>/devices.json              DeviceConfig[]
//! <project>/variables.json            persistent variables
//! <project>/layout.json               opaque UI layout blob
//! <project>/programs/<id>.gscript     one file per program (+ programs.json for metadata)
//! ```
//!
//! Every file is pretty-printed JSON (or plain program text) with a stable key order and one
//! trailing newline, so a project folder can be kept in git and compared line by line. A
//! file that cannot be read never blocks the app: it is kept next to the original as
//! `<name>.bad` and that part starts empty.
//!
//! OWNER: core-project. Public signatures below are the contract with `deltax-core`; change
//! them only through the lead ("contract issue").

mod bundle;
mod fsio;
pub mod legacy;
mod project;
mod recent;
mod settings;

pub use bundle::{export_project, unpack_project, PROJECT_FILE_EXTENSION};
pub use project::ProjectStore;
pub use settings::SettingsStore;
