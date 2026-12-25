//! What a running program set in motion. A program that does not reach its last line leaves
//! nothing running that it started, whatever ended it: a script error, Vision, a refused
//! command, a Stop, a crash of the interpreter. One that reaches its last line leaves its
//! belt running.
//!
//! An idle robot is left alone: a software stop would ask for a needless Home. Outputs stay
//! as they are, so a held part does not drop.

use deltax_contract::*;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// How long a stop may take before the program ends without waiting for it.
const DEVICE_STOP_GRACE: Duration = Duration::from_millis(1000);

pub(crate) struct Started {
    devices: Arc<dyn DeviceGateway>,
    program: ProgramId,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    /// The device whose command has not been answered yet.
    in_flight: Option<DeviceId>,
    /// Every device the program commanded, and whether one of the commands may go on after
    /// its answer without the app knowing (a jog, a line it does not understand).
    commanded: BTreeMap<DeviceId, bool>,
}

impl Started {
    pub fn new(devices: Arc<dyn DeviceGateway>, program: ProgramId) -> Arc<Self> {
        Arc::new(Self {
            devices,
            program,
            known: Mutex::default(),
        })
    }

    pub fn program(&self) -> &ProgramId {
        &self.program
    }

    /// A command that is not just a question is being sent. `open_ended`: it may go on after
    /// its answer; once true for a device it stays, a later move does not tell it ended.
    pub fn begin(&self, device: &str, open_ended: bool) {
        let mut known = self.known.lock();
        known.in_flight = Some(device.to_string());
        *known.commanded.entry(device.to_string()).or_default() |= open_ended;
    }

    /// The command was answered, or refused.
    pub fn answered(&self) {
        self.known.lock().in_flight = None;
    }

    /// Nothing is to be stopped any more: the program reached its last line, or the cell
    /// faulted and stops everything itself.
    pub fn clear(&self) {
        *self.known.lock() = Known::default();
    }

    /// Stop what still runs. A second call finds nothing.
    pub async fn stop(&self) {
        let known = std::mem::take(&mut *self.known.lock());
        let running = known.commanded.into_iter().filter(|(device, open_ended)| {
            *open_ended
                || known.in_flight.as_ref() == Some(device)
                || self.devices.device(device).is_ok_and(|d| d.state.moves())
        });
        let stops: Vec<_> = running
            .map(|(device, _)| {
                let devices = self.devices.clone();
                let origin = CommandOrigin::Script {
                    program: self.program.clone(),
                };
                // Side by side: a device that does not answer holds none of the others up.
                tokio::spawn(async move { devices.stop_device(&device, origin).await })
            })
            .collect();
        let _ = tokio::time::timeout(DEVICE_STOP_GRACE, async {
            for stop in stops {
                let _ = stop.await;
            }
        })
        .await;
    }
}
