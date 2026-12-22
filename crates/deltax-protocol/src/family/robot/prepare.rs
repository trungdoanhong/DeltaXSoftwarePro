//! Robot command preparation and shared admission checks for individual,
//! buffered and tracked moves. These checks run before a line reaches the link.
use super::*;

impl Robot {
    /// While the software stop is latched the firmware queues or refuses every G and M
    /// code, so only what it still answers goes out: text queries and the `Emergency:`
    /// commands of the profile. Everything else is refused here, before it can time out or
    /// wait in the robot's queue for the next resume.
    pub(super) fn gate_stop(&self, plan: &Plan<'_, Fx>, robot: &RobotState) -> Result<()> {
        if !robot.stopped {
            return Ok(());
        }
        let listed = plan.entry;
        let asks = listed.is_some_and(|entry| entry.class == CommandClass::Query);
        let emergency = listed.is_some() && plan.parsed.key.as_deref() == Some(EMERGENCY);
        // Clearing the robot's queue is what a stopped robot is for: it runs nothing.
        let clears = listed.is_some_and(|entry| entry.effect == Some(Fx::ClearQueue));
        if !plan.parsed.is_code() && (asks || emergency || clears) {
            return Ok(());
        }
        // A code the firmware answers at once even while stopped (Elbot `M463`).
        if listed.is_some_and(|entry| entry.while_stopped) {
            return Ok(());
        }
        Err(Error::new(
            ErrorCode::Stopped,
            format!(
                "{} is stopped: press Home to continue (Home resumes the firmware first)",
                self.base.info.name
            ),
        ))
    }

    pub(super) fn gate_home(&self, robot: &RobotState, safety: &SafetySettings) -> Result<()> {
        if safety.require_home && robot.homed != HomeState::Homed {
            return Err(Error::new(
                ErrorCode::NotHomed,
                format!("{} must be homed before it moves", self.base.info.name),
            ));
        }
        Ok(())
    }

    /// Every word of a move must be a letter with its number. A word that cannot be read
    /// (`Xabc`, `X`, `F100Y5`) may hide a coordinate from the checks.
    pub(super) fn check_words(command: &Parsed) -> Result<()> {
        for word in &command.words {
            if word.letter.is_none() || word.value.is_none() {
                return Err(Error::invalid(format!(
                    "`{}` cannot be read: a move takes letters with their numbers, as in X10.5",
                    word.text
                )));
            }
        }
        Ok(())
    }

    /// The controller can silently ignore out-of-bank pins. Never accept an
    /// acknowledgement for a pin that was not addressed, or wait for an absent input.
    fn check_elbot_io(&self, command: &Parsed, fx: Fx) -> Result<()> {
        let info = &self.base.info;
        let io = self
            .def
            .io
            .as_ref()
            .ok_or_else(|| Error::unsupported("no I/O"))?;
        let tool = tool_scope(command);
        let read = fx == Fx::Inputs;
        let digital = match (tool, read) {
            (true, true) => io.flange_inputs,
            (true, false) => io.flange_outputs,
            (false, true) => info.digital_inputs,
            (false, false) => info.digital_outputs,
        };
        let mut selected = false;
        let mut scope = false;
        let mut level = false;
        for word in &command.words {
            let invalid = || Error::invalid(format!("invalid Elbot I/O word: {}", word.text));
            let n = word.value.ok_or_else(invalid)?;
            let max = match word.letter {
                Some('T') if !scope => {
                    scope = true;
                    1
                }
                Some('W') if !level && matches!(fx, Fx::IoOn | Fx::IoOn16) => {
                    level = true;
                    if tool {
                        1
                    } else if fx == Fx::IoOn16 {
                        65535
                    } else {
                        255
                    }
                }
                Some(letter) => {
                    let count = match letter {
                        'I' if read => digital,
                        'A' if read && !tool => info.analog_inputs,
                        'D' if !read && !command.has('U') => digital,
                        'P' if !read && !tool && !command.has('U') => info.pwm_outputs,
                        'U' if fx == Fx::IoOff && !selected => digital,
                        _ => return Err(invalid()),
                    };
                    selected = true;
                    u32::from(count.checked_sub(1).ok_or_else(invalid)?)
                }
                None => return Err(invalid()),
            };
            if n.fract() != 0.0 || !(0.0..=f64::from(max)).contains(&n) {
                return Err(invalid());
            }
        }
        if !selected || (fx == Fx::IoOn16 && !level) {
            return Err(Error::invalid(
                "select an Elbot I/O pin and provide W for M04",
            ));
        }
        Ok(())
    }

    /// Estimated duration of a linear move in seconds; `None` when it cannot be known.
    fn move_seconds(
        &self,
        entry: &CommandEntry<Fx>,
        command: &Parsed,
        robot: &RobotState,
        travel: &Travel,
    ) -> Option<f64> {
        let feed = param_on_line(entry, command, MotionField::Feed)
            .or(robot.motion.feed)
            .filter(|f| *f > 0.0)?;
        let mut squared = 0.0;
        let mut extra: f64 = 0.0;
        for index in 0..6 {
            if !travel.moved[index] {
                continue;
            }
            let delta = travel.to[index]? - travel.from[index]?;
            if index < 3 {
                squared += delta * delta;
            } else {
                extra = extra.max(delta.abs());
            }
        }
        let distance = squared.sqrt().max(extra);
        let mut seconds = distance / feed;
        let accel = param_on_line(entry, command, MotionField::Accel)
            .or(robot.motion.accel)
            .filter(|a| *a > 0.0);
        if let Some(accel) = accel {
            seconds += feed / accel;
            let jerk = param_on_line(entry, command, MotionField::Jerk)
                .or(robot.motion.jerk)
                .filter(|j| *j > 0.0);
            if let Some(jerk) = jerk {
                seconds += accel / jerk;
            }
        }
        Some(seconds)
    }

    /// Validate one line against the profile and the state, and decide how it completes.
    /// With the speed cap on, a move too fast for it is rewritten first.
    pub(super) fn prepare(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        options: &DeviceOptions,
    ) -> Result<Outgoing> {
        // An arm with a tool: the line is at the tip, the robot and the checks at the flange.
        let tool = self.arm.as_ref().and_then(|_| tool::tool_of(options));
        let at_flange;
        let (line, robot) = match (robot, tool) {
            (Some(robot), _) if self.arm.is_some() && (tool.is_some() || robot.tool.is_some()) => {
                let flange_line = match tool {
                    Some(tool) => {
                        self.line_at_flange(line, &tool::rebased(robot, Some(tool)), tool)?
                    }
                    None => None,
                };
                at_flange = (
                    flange_line.unwrap_or_else(|| line.to_string()),
                    tool::rebased(robot, None),
                );
                (at_flange.0.as_str(), Some(&at_flange.1))
            }
            _ => (line, robot),
        };
        // A turning tool swings its tip faster than the flange: the cap holds at the tip.
        let scale = match (robot, self.base.plan(line)) {
            (Some(robot), Ok(plan)) if self.arm.is_some() && tool.is_some() => {
                let moves = plan.entry.is_some_and(|e| e.effect == Some(Fx::Move))
                    && has_axis_word(&plan.parsed);
                if moves {
                    let travel = self.travel(&plan.parsed, robot);
                    self.tip_speed_scale(&plan.parsed, &travel, tool, safety)
                } else {
                    1.0
                }
            }
            _ => 1.0,
        };
        let tip = if self.arm.is_some() { tool } else { None };
        match self.speed_capped(line, robot, safety, scale) {
            Some(capped) => self.prepare_line(&capped, robot, safety, options, tip),
            None => self.prepare_line(line, robot, safety, options, tip),
        }
    }

    /// The move line rewritten to respect the speed cap (times `scale`, which keeps a turning
    /// tool's tip to it), or `None` when it already does (or is no move). A faster `F` word is lowered to the cap. A move without one always gets
    /// an explicit `F`: the speed the app knows when it is within the cap, else the cap, so
    /// the limit never rests on the app's idea of the robot's speed. The comment of the line
    /// is dropped.
    fn speed_capped(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        scale: f64,
    ) -> Option<String> {
        let cap = safety.speed_cap()? * scale;
        let plan = self.base.plan(line).ok()?;
        let entry = plan.entry?;
        if !matches!(entry.effect, Some(Fx::Move | Fx::Arc)) || !has_axis_word(&plan.parsed) {
            return None;
        }
        let parsed = &plan.parsed;
        if parsed.has('F') && parsed.value('F').is_none() {
            // A bare or broken F word: leave it for the word check to refuse.
            return None;
        }
        // Round down so the number on the wire never exceeds the cap.
        let capped = if self.def.integer_motion {
            cap.floor().max(1.0)
        } else {
            (cap * 1000.0).floor() / 1000.0
        };
        let value = match parsed.value('F') {
            Some(feed) if feed > cap => capped,
            Some(_) => return None,
            // No F: the robot would reuse its own speed, which the app may not know (a
            // command it ignores, a reset, another program). Write one the cap allows.
            None => match robot.and_then(|r| r.motion.feed) {
                Some(known) if known <= capped => known,
                _ => capped,
            },
        };
        let feed = format!("F{}", self.number(value));
        let first = command_text(line).split_whitespace().next()?;
        let (name, _) = split_code(first);
        let mut out = vec![name.to_string()];
        let mut replaced = false;
        for word in &parsed.words {
            if word.letter == Some('F') && !replaced {
                out.push(feed.clone());
                replaced = true;
            } else if word.letter != Some('F') {
                out.push(word.text.clone());
            }
        }
        if !replaced {
            out.push(feed);
        }
        Some(out.join(" "))
    }

    fn prepare_line(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        options: &DeviceOptions,
        tool: Option<[f64; 3]>,
    ) -> Result<Outgoing> {
        let plan = self.base.plan(line)?;
        let fresh;
        let robot = match robot {
            Some(robot) => robot,
            None => {
                fresh = self.fresh();
                &fresh
            }
        };
        self.gate_stop(&plan, robot)?;
        let Some(entry) = plan.entry else {
            // Not in this model's table. A G code that names an axis (anywhere in a word,
            // so `I10Y5` counts) may still be a move on some firmware; where it would go
            // cannot be checked, so like every move it waits until the robot is homed.
            let names_axis = plan.parsed.words.iter().any(|word| {
                word.text
                    .chars()
                    .any(|c| AXES.contains(&c.to_ascii_uppercase()))
            });
            if plan.parsed.is_code() && plan.parsed.head.starts_with('G') && names_axis {
                self.gate_home(robot, safety)?;
            }
            return Ok(self.base.outgoing(&plan, safety, None, None));
        };
        match entry.effect {
            Some(fx @ (Fx::IoOn | Fx::IoOn16 | Fx::IoOff | Fx::Inputs)) if self.arm.is_some() => {
                self.check_elbot_io(&plan.parsed, fx)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Move) => {
                Self::check_words(&plan.parsed)?;
                if !has_axis_word(&plan.parsed) {
                    // Motion words only: the line sets parameters and nothing moves.
                    return Ok(self.base.outgoing(
                        &plan,
                        safety,
                        Some(CommandClass::Change),
                        Some(safety.command_timeout_ms),
                    ));
                }
                self.gate_home(robot, safety)?;
                let travel = self.travel(&plan.parsed, robot);
                self.check_travel(&travel, options)?;
                self.check_arm(&travel, robot, true)?;
                self.check_keep_out(&plan.parsed, &travel, tool, false, options)?;
                let seconds = self.move_seconds(entry, &plan.parsed, robot, &travel);
                let timeout = self.base.motion_timeout(safety, seconds);
                Ok(self.base.outgoing(&plan, safety, None, Some(timeout)))
            }
            Some(Fx::Arc) => {
                Self::check_words(&plan.parsed)?;
                self.gate_home(robot, safety)?;
                let travel = self.travel(&plan.parsed, robot);
                self.check_travel(&travel, options)?;
                self.check_arm(&travel, robot, false)?;
                self.check_keep_out(&plan.parsed, &travel, tool, true, options)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Joint) => {
                Self::check_words(&plan.parsed)?;
                self.gate_home(robot, safety)?;
                self.check_joint_angles(&plan.parsed, robot)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Jog) => {
                self.gate_home(robot, safety)?;
                self.check_jog_speed(&plan.parsed, safety)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Buffer | Fx::BufferUpload) => Err(Error::invalid(format!(
                "`{}` is written by the app itself, for a move that turns the tool or has an output on its path (OUT): write the move instead",
                plan.parsed.head
            ))),
            _ => Ok(self.base.outgoing(&plan, safety, None, None)),
        }
    }
}
