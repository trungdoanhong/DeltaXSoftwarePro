//! An explicit local grant for one existing pairing, never a name or a client claim.
use super::{arg, needs_engineer, reply, Door, PairedDevice};
use deltax_core::{
    Axis, CellMode, CommandOrigin, ConnectionState, DeviceAction, HomeState, JogHoldRequest,
    LinkConfig, Result,
};
use serde_json::{Map, Value};

impl Door {
    pub(super) fn pendant_allowed(&self, device: &PairedDevice) -> bool {
        std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant.id"))
            .is_ok_and(|id| id.trim() == device.id && self.store.is_paired(&device.id))
    }

    // The controller checks the selected arm again before sending a request. Enforce
    // the scope here as well: a paired client's HTTP request is not trusted input.
    fn pendant_ready(&self, req: &JogHoldRequest) -> bool {
        let cell = self.engine.cell_state();
        let linear = req.joint.is_none() && matches!(req.axis, Axis::X | Axis::Y | Axis::Z);
        let allowed = matches!(req.feed, Some(1.0 | 2.0 | 5.0))
            || (linear && matches!(req.feed, Some(10.0 | 20.0)));
        if !allowed
            || !matches!(req.direction, -1 | 1)
            || req.tool_frame
            || !matches!(req.joint, None | Some(1..=6))
            || cell.mode != CellMode::Ready
            || cell.fault.is_some()
            || !cell.running.is_empty()
            || !cell.quarantined.is_empty()
        {
            return false;
        }
        let mut arms = self
            .engine
            .list_devices()
            .into_iter()
            .filter(|d| d.config.profile == "elbot");
        let Some(arm) = arms.next() else { return false };
        let Some(robot) = arm.state.robot else {
            return false;
        };
        let Some(drives) = robot.drives else {
            return false;
        };
        arms.next().is_none()
            && arm.config.id == req.device
            && matches!(
                arm.config.link,
                LinkConfig::Serial { .. } | LinkConfig::Simulated { .. }
            )
            && arm.connection == ConnectionState::Connected
            && !arm.queue.quarantined
            && arm.queue.in_flight.is_none()
            && arm.queue.pending == 0
            && robot.homed == HomeState::Homed
            && robot.position_trusted
            && robot.position.is_some()
            && !robot.stopped
            && !robot.moving
            && robot.motors_enabled != Some(false)
            && drives.fault.is_none()
            && !drives.estop_pressed
            && !drives.motion_stop
            && drives
                .status_words
                .iter()
                .all(|w| w.is_some_and(|word| word & 8 == 0))
    }

    pub(super) async fn pendant_call(
        &self,
        device: &PairedDevice,
        name: &str,
        mut args: Map<String, Value>,
    ) -> Result<Value> {
        let mut current = self.pendant_hold.lock().await;
        if !self.pendant_allowed(device) {
            return Err(needs_engineer());
        }
        match name {
            "pendant_step" => {
                let req: JogHoldRequest = arg(&mut args, "request")?;
                if !args.is_empty() || !self.pendant_ready(&req) {
                    return Err(needs_engineer());
                }
                let by = f64::from(req.direction);
                let origin = CommandOrigin::Api;
                if let Some(j) = req.joint {
                    // Only an absolute, one-degree target from the host's current
                    // joint feedback. No raw line or angle comes from the client.
                    let arm = self.engine.get_device(&req.device)?;
                    let robot = arm
                        .state
                        .robot
                        .filter(|r| r.absolute && r.position_trusted)
                        .ok_or_else(needs_engineer)?;
                    let index = usize::from(j - 1);
                    let from = robot.joints.ok_or_else(needs_engineer)?[index];
                    let to = from + by;
                    // The Elbot protocol enforces the configured joint limits.
                    if !to.is_finite() {
                        return Err(needs_engineer());
                    }
                    let letter = b"XYZWUR"[index] as char;
                    let line = format!(
                        "G07 {letter}{to:.3} F{}",
                        req.feed.ok_or_else(needs_engineer)?
                    );
                    let record = self
                        .engine
                        .send_command_wait(&req.device, &line, origin, None)
                        .await?;
                    if record.state != deltax_core::CommandState::Done {
                        return Err(record.error.unwrap_or_else(needs_engineer));
                    }
                } else {
                    let action = DeviceAction::Jog {
                        axis: req.axis,
                        distance: by,
                        feed: req.feed,
                    };
                    self.engine
                        .device_action(&req.device, action, origin)
                        .await?;
                }
                Ok(Value::Bool(true))
            }
            "jog_start" => {
                let request = arg(&mut args, "request")?;
                if !self.pendant_ready(&request) {
                    return Err(needs_engineer());
                }
                let lease = self.engine.jog_start(request, CommandOrigin::Api).await?;
                *current = Some((device.id.clone(), lease.id));
                reply(Ok(lease))
            }
            "jog_pulse" | "jog_stop" => {
                let lease: u64 = arg(&mut args, "lease")?;
                if !current
                    .as_ref()
                    .is_some_and(|(owner, id)| owner == &device.id && *id == lease)
                {
                    return Err(needs_engineer());
                }
                if name == "jog_stop" {
                    *current = None;
                    reply(self.engine.jog_stop(lease).await)
                } else {
                    crate::dispatch::pulse(&self.engine, lease, &args)
                }
            }
            _ => Err(needs_engineer()),
        }
    }
}
