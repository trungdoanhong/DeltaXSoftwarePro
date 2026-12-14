//! Link opener used by the engine: real links from `deltax-link`, simulated ones from
//! `deltax-sim`.
//!
//! OWNER: lead (contract).

use async_trait::async_trait;
use deltax_contract::{LinkConfig, LinkOpener, OpenLink, Result};
use deltax_link::SystemLinks;
use deltax_sim::SimOptions;
use std::path::PathBuf;

pub(crate) struct EngineLinks {
    system: SystemLinks,
}

impl EngineLinks {
    pub(crate) fn new() -> Self {
        Self {
            system: SystemLinks::new(),
        }
    }
}

#[async_trait]
impl LinkOpener for EngineLinks {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        match config {
            // The simulated I/O module is a register bank, not a firmware simulator.
            LinkConfig::Simulated { model }
                if model == deltax_contract::signal_lines::WELDER_SIM =>
            {
                Ok(deltax_link::modbus::sim::open_welder())
            }
            LinkConfig::Simulated { model } if model == deltax_link::modbus::SIMULATED_MODEL => {
                Ok(deltax_link::modbus::open_simulated())
            }
            // Every connect gets a fresh simulated device, as if it had just been powered on.
            LinkConfig::Simulated { model } => deltax_sim::open_link(model, SimOptions::default()),
            real => self.system.open(real).await,
        }
    }

    fn list_ports(&self) -> deltax_contract::Result<Vec<deltax_contract::PortInfo>> {
        deltax_link::list_ports()
    }
}

/// The user's Documents folder, when the OS has one.
pub(crate) fn documents_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    let documents = PathBuf::from(home?).join("Documents");
    documents.is_dir().then_some(documents)
}
