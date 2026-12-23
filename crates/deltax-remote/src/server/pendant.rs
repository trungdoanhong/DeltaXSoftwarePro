//! An explicit local grant for one existing pairing, never a name or a client claim.
use super::{arg, needs_engineer, reply, Door, ElbotConfirmation, PairedDevice};
use deltax_core::{
    Axis, CellMode, CommandOrigin, ConnectionState, DeviceAction, DeviceInfo, DeviceKind,
    ElbotOutputMode, HomeState, JogHoldRequest, LinkConfig, Point3, Result, RobotState, RunOptions,
    VarValue,
};
use serde_json::{Map, Value};

impl Door {
    pub(super) fn pendant_allowed(&self, device: &PairedDevice) -> bool {
        std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant.id"))
            .is_ok_and(|id| id.trim() == device.id && self.store.is_paired(&device.id))
    }

    // Enabling Jog alone never authorizes opening a gripper.
    pub(super) fn pendant_io_allowed(&self, device: &PairedDevice) -> bool {
        self.pendant_allowed(device)
            && std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant-io.id"))
                .is_ok_and(|id| id.trim() == device.id)
    }

    pub(super) fn pendant_motors_allowed(&self, device: &PairedDevice) -> bool {
        self.pendant_allowed(device)
            && std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant-motors.id"))
                .is_ok_and(|id| id.trim() == device.id)
    }

    pub(super) fn pendant_programs_allowed(&self, device: &PairedDevice) -> bool {
        self.pendant_allowed(device)
            && std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant-programs.id"))
                .is_ok_and(|id| id.trim() == device.id)
    }

    // A finish request must work during motion and after edits to the saved text.
    // Never route it through the robot stop or motor controls.
    pub(super) fn pendant_finish(
        &self,
        device: &PairedDevice,
        mut args: Map<String, Value>,
    ) -> Result<Value> {
        let project: String = arg(&mut args, "project")?;
        let id: String = arg(&mut args, "program")?;
        if !args.is_empty()
            || !self.pendant_programs_allowed(device)
            || self.engine.project_info().path != project
            || !self.engine.cell_state().running.contains(&id)
        {
            return Err(needs_engineer());
        }
        reply(self.engine.finish_program(&id))
    }

    pub(super) fn pendant_teach_allowed(&self, device: &PairedDevice) -> bool {
        self.pendant_allowed(device)
            && std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant-teach.id"))
                .is_ok_and(|id| id.trim() == device.id)
    }

    pub(super) fn pendant_link_allowed(&self, device: &PairedDevice) -> bool {
        self.pendant_allowed(device)
            && std::fs::read_to_string(self.engine.data_dir().join("elbot-pendant-link.id"))
                .is_ok_and(|id| id.trim() == device.id)
    }

    // The controller checks the selected arm again before sending a request. Enforce
    // the scope here as well: a paired client's HTTP request is not trusted input.
    fn pendant_ready(&self, req: &JogHoldRequest) -> bool {
        let linear = req.joint.is_none() && matches!(req.axis, Axis::X | Axis::Y | Axis::Z);
        let allowed = matches!(req.feed, Some(1.0 | 2.0 | 5.0))
            || (linear && matches!(req.feed, Some(10.0 | 20.0)));
        if !allowed
            || !matches!(req.direction, -1 | 1)
            || req.tool_frame
            || !matches!(req.joint, None | Some(1..=6))
        {
            return false;
        }
        self.ready_elbot(&req.device).is_some()
    }

    fn selected_elbot(&self, target: &str) -> Option<DeviceInfo> {
        let cell = self.engine.cell_state();
        if cell.mode != CellMode::Ready
            || cell.fault.is_some()
            || !cell.running.is_empty()
            || !cell.quarantined.is_empty()
        {
            return None;
        }
        let mut arms = self
            .engine
            .list_devices()
            .into_iter()
            .filter(|d| d.config.profile == "elbot");
        let arm = arms.next()?;
        let ready = arms.next().is_none()
            && arm.config.id == target
            && arm.config.kind == DeviceKind::Robot
            && matches!(
                arm.config.link,
                LinkConfig::Serial { .. } | LinkConfig::Simulated { .. }
            )
            && !arm.queue.quarantined
            && arm.queue.in_flight.is_none()
            && arm.queue.pending == 0;
        ready.then_some(arm)
    }

    fn idle_elbot(&self, target: &str) -> Option<RobotState> {
        let arm = self.selected_elbot(target)?;
        let robot = arm.state.robot?;
        let drives = robot.drives.as_ref()?;
        let ready = arm.connection == ConnectionState::Connected
            && robot.homed != HomeState::Homing
            && !robot.stopped
            && !robot.moving
            && drives.fault.is_none()
            && !drives.estop_pressed
            && !drives.motion_stop
            && drives
                .status_words
                .iter()
                .flatten()
                .all(|word| word & 8 == 0);
        ready.then_some(robot)
    }

    pub(super) async fn pendant_robot(
        &self,
        device: &PairedDevice,
        name: &str,
        mut args: Map<String, Value>,
    ) -> Result<Value> {
        let allowed = match name {
            "pendant_run" | "pendant_dry_run" => self.pendant_programs_allowed(device),
            "pendant_teach" => self.pendant_teach_allowed(device),
            "pendant_connect" | "pendant_disconnect" => self.pendant_link_allowed(device),
            _ => false,
        };
        if !allowed {
            return Err(needs_engineer());
        }
        let target: String = arg(&mut args, "device")?;
        let project: String = arg(&mut args, "project")?;
        let link: LinkConfig = arg(&mut args, "link")?;
        // Reject a stale screen after a project, adapter or simulator change.
        // Only the stored configuration is ever opened, never a client-supplied link.
        let _guard = self.pendant_hold.try_lock().map_err(|_| needs_engineer())?;
        let arm = self.selected_elbot(&target).ok_or_else(needs_engineer)?;
        if project != self.engine.project_info().path
            || arm.config.link != link
            || self.engine.has_motion_lease(&target)
        {
            return Err(needs_engineer());
        }
        let origin = CommandOrigin::Api;
        match name {
            "pendant_run" | "pendant_dry_run" => {
                use deltax_core::dry_run::{DryRunRequest, DryRunVerdict};
                let id: String = arg(&mut args, "program")?;
                let revision: u64 = arg(&mut args, "revision")?;
                let title: String = arg(&mut args, "title")?;
                let robot = self.ready_elbot(&target).ok_or_else(needs_engineer)?;
                if !args.is_empty()
                    || robot.tracking.is_some()
                    || !self.engine.list_programs().iter().any(|p| {
                        p.id == id
                            && p.name == title
                            && p.revision == revision
                            && p.default_device.as_ref().is_none_or(|d| d == &target)
                    })
                {
                    return Err(needs_engineer());
                }
                if name == "pendant_dry_run" {
                    drop(_guard);
                    let report = self
                        .engine
                        .dry_run(DryRunRequest {
                            program: Some(id.clone()),
                            device: Some(target),
                            ..Default::default()
                        })
                        .await?;
                    return Ok(Value::Bool(
                        report.verdict == DryRunVerdict::Completed
                            && report.collisions.is_empty()
                            && report.problems.is_empty()
                            && self.engine.project_info().path == project
                            && self
                                .engine
                                .list_programs()
                                .iter()
                                .any(|p| p.id == id && p.revision == revision),
                    ));
                }
                // Saved programs only, always from the beginning on the selected Elbot.
                reply(
                    crate::dispatch::blocking(&self.engine, move |engine| {
                        if engine.project_info().path != project || engine.has_motion_lease(&target)
                        {
                            return Err(needs_engineer());
                        }
                        engine.run_program_revision(
                            &id,
                            RunOptions {
                                default_device: Some(target),
                                from_line: None,
                            },
                            Some(revision),
                            origin,
                        )
                    })
                    .await,
                )
            }
            "pendant_connect"
                if args.is_empty() && arm.connection == ConnectionState::Disconnected =>
            {
                let info = self.engine.connect_device(&target, origin).await?;
                Ok(Value::Bool(info.connection == ConnectionState::Connected))
            }
            "pendant_disconnect" if args.is_empty() => {
                let robot = self.idle_elbot(&target).ok_or_else(needs_engineer)?;
                if robot.tracking.is_some() {
                    return Err(needs_engineer());
                }
                self.forget_motor_review(&device.id);
                let info = self.engine.disconnect_device(&target, origin).await?;
                Ok(Value::Bool(
                    info.connection == ConnectionState::Disconnected,
                ))
            }
            "pendant_teach" => {
                let index: u8 = arg(&mut args, "point")?;
                let shown: [f64; 6] = arg(&mut args, "shown")?;
                if !(1..=16).contains(&index) || !args.is_empty() {
                    return Err(needs_engineer());
                }
                let robot = self.ready_elbot(&target).ok_or_else(needs_engineer)?;
                let p = robot.position.ok_or_else(needs_engineer)?;
                let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) else {
                    return Err(needs_engineer());
                };
                let actual = [p.x, p.y, p.z, w, u, v];
                if robot.tracking.is_some()
                    || actual
                        .into_iter()
                        .zip(shown)
                        .any(|(a, b)| !a.is_finite() || (a - b).abs() > 0.05)
                {
                    return Err(needs_engineer());
                }
                // Save all six measured axes, never the values supplied for comparison.
                let point = VarValue::Point3(Point3 {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    w: p.w,
                    u: p.u,
                    v: p.v,
                });
                let key = format!("P{index}");
                reply(
                    crate::dispatch::blocking(&self.engine, move |engine| {
                        let previous = engine.get_var(&key).ok().map(|v| v.value);
                        if !matches!(previous, None | Some(VarValue::Point3(_)))
                            || engine.project_info().path != project
                        {
                            return Err(needs_engineer());
                        }
                        engine.compare_and_set_var(&key, previous, point, true, origin)
                    })
                    .await,
                )
            }
            _ => Err(needs_engineer()),
        }
    }

    fn ready_elbot(&self, target: &str) -> Option<RobotState> {
        self.idle_elbot(target).filter(|robot| {
            robot.homed == HomeState::Homed
                && robot.position_trusted
                && robot.position.is_some()
                && robot.motors_enabled != Some(false)
                && robot
                    .drives
                    .as_ref()
                    .is_some_and(|d| d.status_words.iter().all(Option::is_some))
        })
    }

    pub(super) fn forget_motor_review(&self, id: &str) -> Option<ElbotConfirmation> {
        let mut slot = self.motor_review.lock();
        if slot.as_ref().is_some_and(|(owner, _)| owner == id) {
            return slot.take().map(|(_, pending)| pending);
        }
        None
    }

    pub(super) async fn pendant_motors(
        &self,
        device: &PairedDevice,
        name: &str,
        mut args: Map<String, Value>,
    ) -> Result<Value> {
        // Consume even malformed or denied attempts, only for this pairing.
        let pending = self.forget_motor_review(&device.id);
        if !self.pendant_motors_allowed(device) {
            return Err(needs_engineer());
        }
        let target: String = arg(&mut args, "device")?;
        if name == "pendant_hold_motors" {
            // Release clears the pose and drive samples. Only a known released,
            // idle arm may be powered here. Home and Jog keep their own checks.
            let arm = self.idle_elbot(&target).ok_or_else(needs_engineer)?;
            if !args.is_empty() || arm.motors_enabled != Some(false) || arm.tracking.is_some() {
                return Err(needs_engineer());
            }
            return reply(
                self.engine
                    .device_action(
                        &target,
                        DeviceAction::SetMotors { enabled: true },
                        CommandOrigin::Api,
                    )
                    .await,
            );
        }
        let arm = self.ready_elbot(&target).ok_or_else(needs_engineer)?;
        if arm.motors_enabled != Some(true) || arm.tracking.is_some() {
            return Err(needs_engineer());
        }
        match name {
            "pendant_review_release" if args.is_empty() => {
                let nonce = crate::store::random_hex(24)?;
                let review = self.engine.review_elbot_release(&target)?;
                *self.motor_review.lock() = Some((
                    device.id.clone(),
                    ElbotConfirmation {
                        nonce: nonce.clone(),
                        device: target,
                        review,
                    },
                ));
                Ok(Value::String(nonce))
            }
            "pendant_release" => {
                let pending = pending.ok_or_else(needs_engineer)?;
                if pending.device != target
                    || pending.nonce != arg::<String>(&mut args, "nonce")?
                    || !arg::<bool>(&mut args, "supported")?
                    || !arg::<bool>(&mut args, "confirmed")?
                    || !args.is_empty()
                    || !self.pendant_motors_allowed(device)
                {
                    return Err(needs_engineer());
                }
                reply(self.engine.release_elbot(pending.review).await)
            }
            _ => Err(needs_engineer()),
        }
    }

    pub(super) async fn pendant_io(
        &self,
        device: &PairedDevice,
        name: &str,
        mut args: Map<String, Value>,
    ) -> Result<Value> {
        if !self.pendant_io_allowed(device) {
            return Err(needs_engineer());
        }
        let target: String = arg(&mut args, "device")?;
        let robot = self.ready_elbot(&target).ok_or_else(needs_engineer)?;
        let origin = CommandOrigin::Api;
        if name == "pendant_read_mode" && args.is_empty() {
            return reply(
                self.engine
                    .send_command_wait(&target, "M12", origin, None)
                    .await,
            );
        }
        if name != "pendant_output" {
            return Err(needs_engineer());
        }

        // Construct a single digital action from bounded fields. No command text,
        // analog values, alternate devices or mode changes enter this API.
        let bank: u8 = arg(&mut args, "bank")?;
        let index: u8 = arg(&mut args, "index")?;
        let on: bool = arg(&mut args, "on")?;
        let previous: i8 = arg(&mut args, "previous")?;
        let (pins, action) = match (bank, index) {
            (0, 0..=7) => {
                let mode: ElbotOutputMode = arg(&mut args, "mode")?;
                if robot.output_mode != Some(mode) {
                    return Err(needs_engineer());
                }
                (
                    &robot.outputs,
                    DeviceAction::SetOutput {
                        index,
                        analog: false,
                        value: if on { 1.0 } else { 0.0 },
                    },
                )
            }
            (1, 0..=1) => (
                &robot.flange_outputs,
                DeviceAction::SetFlangeOutput { index, on },
            ),
            _ => return Err(needs_engineer()),
        };
        let pin = pins
            .iter()
            .find(|p| !p.analog && p.index == index)
            .ok_or_else(needs_engineer)?;
        let actual = match pin.value {
            None => -1,
            Some(0.0) => 0,
            Some(1.0) => 1,
            _ => return Err(needs_engineer()),
        };
        if !args.is_empty()
            || actual != previous
            || actual == i8::from(on)
            || !self.pendant_io_allowed(device)
        {
            return Err(needs_engineer());
        }
        reply(self.engine.device_action(&target, action, origin).await)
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
