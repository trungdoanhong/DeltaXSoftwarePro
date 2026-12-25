//! Protocol families: one Rust implementation of [`Protocol`] per firmware dialect, each
//! parameterised by a profile file.

pub(crate) mod conveyor;
pub(crate) mod delta_x2;
pub(crate) mod delta_x3;
pub(crate) mod delta_xs;
pub(crate) mod elbot;
pub(crate) mod generic;
pub(crate) mod robot;
pub(crate) mod signals;
pub(crate) mod slider;

use crate::line::{check_wire_line, parse, Parsed};
use crate::profile::{HandshakeDef, IdentifyDef, ProfileFile, TimeoutsDef};
use crate::table::{
    classify, find_note, CommandEntry, CommandTable, Effect, InFlight, Note, ReplyMatch,
    TimeoutKind, Wire,
};
use deltax_contract::{
    CommandClass, CommandOrigin, Completion, DeviceAction, DeviceIdentity, DeviceKind, EncodeCtx,
    Error, ErrorCode, LineClass, Outgoing, ProbeStep, ProfileInfo, Protocol, ReferenceItem, Result,
    SafetySettings,
};
use std::sync::Arc;

/// Build the protocol of a profile file. Fails on anything the family cannot use, so a bad
/// profile is caught when the registry loads (and by the unit test that loads every file).
pub(crate) fn build(file: &ProfileFile) -> std::result::Result<Arc<dyn Protocol>, String> {
    let kind = file.device_kind();
    let wrong_kind = || {
        Err(format!(
            "family `{}` cannot drive a {kind:?} device",
            file.family
        ))
    };
    match file.family.as_str() {
        "delta-x3" | "delta-x2" | "delta-xs" | "elbot" => {
            if kind != DeviceKind::Robot {
                return wrong_kind();
            }
            Ok(Arc::new(robot::Robot::new(file)?))
        }
        "x-conveyor" => {
            if !matches!(kind, DeviceKind::Conveyor | DeviceKind::Encoder) {
                return wrong_kind();
            }
            Ok(Arc::new(conveyor::Conveyor::new(file)?))
        }
        "slider-x" => {
            if kind != DeviceKind::Slider {
                return wrong_kind();
            }
            Ok(Arc::new(slider::Slider::new(file)?))
        }
        "generic" => Ok(Arc::new(generic::Generic::new(file)?)),
        "signals" => {
            if kind != DeviceKind::Io {
                return wrong_kind();
            }
            Ok(Arc::new(signals::Signals::new(file)?))
        }
        other => Err(format!("unknown family `{other}`")),
    }
}

/// Prepare the lines of one typed action exactly as raw lines would be, against a copy of
/// the state that assumes every earlier line of the action succeeded. This keeps the gates
/// of `encode` and `prepare_raw` identical (homing, workspace, line length).
pub(crate) fn sequence<P: Protocol + ?Sized>(
    protocol: &P,
    lines: &[String],
    ctx: &EncodeCtx<'_>,
) -> Result<Vec<Outgoing>> {
    let mut state = ctx.state.clone();
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let step = EncodeCtx {
            state: &state,
            safety: ctx.safety,
            options: ctx.options,
            origin: ctx.origin,
            now_s: ctx.now_s,
            baud: ctx.baud,
        };
        let outgoing = protocol.prepare_raw(line, &step)?;
        protocol.on_sent(&mut state, &outgoing.line);
        protocol.on_complete(&mut state, &outgoing.line, true);
        out.push(outgoing);
    }
    Ok(out)
}

/// The error for an action that belongs to another kind of device.
pub(crate) fn wrong_action(info: &ProfileInfo, action: &DeviceAction) -> Error {
    Error::unsupported(format!(
        "{} does not support the {} action",
        info.name,
        action_name(action)
    ))
}

pub(crate) fn action_name(action: &DeviceAction) -> &'static str {
    match action {
        DeviceAction::Home => "home",
        DeviceAction::Jog { .. } => "jog",
        DeviceAction::FrameJog { .. } => "work frame jog",
        DeviceAction::ToolJog { .. } => "tool jog",
        DeviceAction::MoveJoints { .. } => "joint move",
        DeviceAction::MoveTo { .. } => "move",
        DeviceAction::SetMotion { .. } => "set motion",
        DeviceAction::SetEndEffector { .. } => "end effector",
        DeviceAction::SelectEndEffector { .. } => "select end effector",
        DeviceAction::SetOutput { .. }
        | DeviceAction::SetOutput16 { .. }
        | DeviceAction::SetFlangeOutput { .. } => "set output",
        DeviceAction::ReadInputs => "read inputs",
        DeviceAction::SetMotors { .. } => "motors",
        DeviceAction::QueryPosition => "query position",
        DeviceAction::ConveyorSetMode { .. } => "conveyor mode",
        DeviceAction::ConveyorRun { .. } => "conveyor run",
        DeviceAction::ConveyorMoveTo { .. } => "conveyor move",
        DeviceAction::EncoderRead => "encoder read",
        DeviceAction::EncoderReset => "encoder reset",
        DeviceAction::EncoderAutoReport { .. } => "encoder auto report",
        DeviceAction::SliderHome => "slider home",
        DeviceAction::SliderMoveTo { .. } => "slider move",
        DeviceAction::SliderRelease => "slider release",
        DeviceAction::WriteSignal { .. } => "write signal",
    }
}

/// What every family needs from a profile, plus the command table.
pub(crate) struct Base<E, N> {
    pub info: ProfileInfo,
    pub wire: Wire,
    pub handshake: Option<HandshakeDef>,
    pub identify: Vec<IdentifyDef>,
    pub timeouts: TimeoutsDef,
    pub table: CommandTable<E>,
    pub notes: Vec<Note<N>>,
}

/// Class, completion and timeout rule of one line.
pub(crate) struct Plan<'a, E> {
    pub text: &'a str,
    pub parsed: Parsed,
    pub entry: Option<&'a CommandEntry<E>>,
}

impl<E: Effect, N: Effect> Base<E, N> {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        let base = Self {
            info: file.info()?,
            wire: Wire::new(&file.wire),
            handshake: file.handshake.clone(),
            identify: file.identify.clone(),
            timeouts: file.timeouts.clone(),
            table: CommandTable::build(&file.id, &file.commands)?,
            notes: crate::table::build_notes(&file.unsolicited)?,
        };
        if base.wire.max_line_len == 0 {
            return Err("wire.max_line_len must be positive".into());
        }
        if let Some(handshake) = &base.handshake {
            if handshake.send.trim().is_empty() || handshake.expect.trim().is_empty() {
                return Err("handshake needs `send` and `expect`".into());
            }
        }
        for query in &base.identify {
            base.checked(&query.send)?;
        }
        Ok(base)
    }

    /// A line named in the profile must be sendable and listed in the command table, so its
    /// completion rule is known.
    pub fn checked(&self, line: &str) -> std::result::Result<(), String> {
        let text = check_wire_line(line, self.wire.max_line_len)
            .map_err(|e| format!("profile line `{line}`: {}", e.message))?;
        let parsed = parse(text).ok_or_else(|| format!("profile line `{line}` is empty"))?;
        if self.table.lookup(&parsed).is_none() {
            return Err(format!("profile line `{line}` is not in the command table"));
        }
        Ok(())
    }

    /// Validate a line for the wire and find its table entry.
    pub fn plan<'a>(&'a self, line: &'a str) -> Result<Plan<'a, E>> {
        let text = check_wire_line(line, self.wire.max_line_len)?;
        let parsed = parse(text)
            .ok_or_else(|| deltax_contract::Error::invalid("the line holds no command"))?;
        if parsed.is_garbled_code() {
            return Err(deltax_contract::Error::invalid(format!(
                "`{}` is not a command name: write the code, a space, then its words",
                parsed.head
            )));
        }
        // The checks look at the command the line starts with; a second G or M code behind
        // it would go out unchecked.
        let second = parsed
            .words
            .iter()
            .any(|word| matches!(word.letter, Some('G' | 'M')) && word.value.is_some());
        if parsed.is_code() && second {
            return Err(deltax_contract::Error::invalid("send one command per line"));
        }
        let entry = self.table.lookup(&parsed);
        Ok(Plan {
            text,
            parsed,
            entry,
        })
    }

    /// Refuse a line the profile marks `operator_only` unless the operator (or the app
    /// itself) sends it. Such lines rewrite what the device stores or how it is reached;
    /// AI clients and programs never send them. A line that does not plan is left to the
    /// caller, which reports why.
    pub fn gate_operator_only(&self, line: &str, origin: &CommandOrigin) -> Result<()> {
        if matches!(origin, CommandOrigin::Manual | CommandOrigin::System) {
            return Ok(());
        }
        let Ok(plan) = self.plan(line) else {
            return Ok(());
        };
        match plan.entry {
            Some(entry) if entry.operator_only => Err(Error::new(
                ErrorCode::ConfirmRequired,
                format!(
                    "`{}` changes the settings stored in the device or how it is reached. Only the operator sends it, from the console in the app.",
                    plan.parsed.head
                ),
            )),
            _ => Ok(()),
        }
    }

    /// The outgoing line with the table's rules; unlisted commands are a state change that
    /// completes on the acknowledgement within the command timeout.
    pub fn outgoing(
        &self,
        plan: &Plan<'_, E>,
        safety: &SafetySettings,
        class: Option<CommandClass>,
        timeout_ms: Option<u64>,
    ) -> Outgoing {
        let (table_class, completion, kind) = match plan.entry {
            Some(entry) => (entry.class, entry.completion, entry.timeout),
            None => (CommandClass::Change, Completion::Ack, TimeoutKind::Command),
        };
        let timeout_ms = timeout_ms.unwrap_or_else(|| match kind {
            TimeoutKind::Command | TimeoutKind::Motion => safety.command_timeout_ms,
            TimeoutKind::Long => safety.motion_timeout_ms,
            TimeoutKind::Dwell => {
                let dwell = plan.parsed.value('P').filter(|p| *p > 0.0).unwrap_or(0.0);
                safety
                    .command_timeout_ms
                    .saturating_add(dwell.ceil() as u64)
            }
            TimeoutKind::Fixed(ms) => ms,
        });
        Outgoing {
            line: plan.text.to_string(),
            completion,
            timeout_ms,
            class: class.unwrap_or(table_class),
            payload: None,
        }
    }

    /// Time limit of a motion: `seconds` is the estimated duration, `None` when it cannot be
    /// estimated (unknown position or speed) and the cap applies.
    pub fn motion_timeout(&self, safety: &SafetySettings, seconds: Option<f64>) -> u64 {
        let cap = safety.motion_timeout_ms;
        match seconds {
            Some(s) if s.is_finite() && s >= 0.0 => {
                let estimate = (s * 1000.0 * self.timeouts.motion_margin_factor).ceil();
                let ms = (estimate as u64).saturating_add(self.timeouts.motion_margin_ms);
                ms.max(self.timeouts.motion_min_ms).min(cap)
            }
            _ => cap,
        }
    }

    pub fn handshake(&self) -> ProbeStep {
        match &self.handshake {
            Some(handshake) => ProbeStep {
                send: handshake.send.clone(),
                expect: handshake.expect.trim().to_string(),
                kind: self.info.kind,
                profile: self.info.id.clone(),
                timeout_ms: handshake.timeout_ms,
            },
            // No documented handshake: an empty `send` tells the runtime to skip the step.
            None => ProbeStep {
                send: String::new(),
                expect: String::new(),
                kind: self.info.kind,
                profile: self.info.id.clone(),
                timeout_ms: 0,
            },
        }
    }

    pub fn identify(&self) -> Vec<Outgoing> {
        self.identify
            .iter()
            .filter_map(|query| {
                let plan = self.plan(&query.send).ok()?;
                let entry = plan.entry?;
                Some(Outgoing {
                    line: plan.text.to_string(),
                    completion: entry.completion,
                    timeout_ms: query.timeout_ms,
                    class: CommandClass::Query,
                    payload: None,
                })
            })
            .collect()
    }

    /// Stop lines keep the table's completion rule; their time limit is profile data because
    /// the trait gives `stop_lines` no settings.
    pub fn stop_lines(&self, lines: &[String]) -> Vec<Outgoing> {
        lines
            .iter()
            .filter_map(|line| {
                let plan = self.plan(line).ok()?;
                let (completion, class) = match plan.entry {
                    Some(entry) => (entry.completion, entry.class),
                    None => (Completion::Ack, CommandClass::Change),
                };
                Some(Outgoing {
                    line: plan.text.to_string(),
                    completion,
                    timeout_ms: self.timeouts.stop_ms,
                    class,
                    payload: None,
                })
            })
            .collect()
    }

    /// Profile lines that need no state check (connect queries, settings), with the
    /// table's rules and the given time limits.
    pub fn plain_lines(&self, lines: &[String], safety: &SafetySettings) -> Vec<Outgoing> {
        lines
            .iter()
            .filter_map(|line| {
                let plan = self.plan(line).ok()?;
                Some(self.outgoing(&plan, safety, None, None))
            })
            .collect()
    }

    pub fn reference(&self) -> Vec<ReferenceItem> {
        self.table.reference().to_vec()
    }

    /// The command in flight, parsed, with its table entry.
    pub fn in_flight<'a>(
        &'a self,
        in_flight: Option<&str>,
    ) -> Option<(Parsed, Option<&'a CommandEntry<E>>)> {
        let parsed = parse(in_flight?)?;
        let entry = self.table.lookup(&parsed);
        Some((parsed, entry))
    }

    pub fn note(&self, line: &str) -> Option<&Note<N>> {
        find_note(&self.notes, line.trim())
    }

    /// Classify a received line. `reply` overrides the table's reply patterns for commands
    /// whose answer the family recognises itself (positions, requested inputs).
    pub fn classify(
        &self,
        flight: &Option<(Parsed, Option<&CommandEntry<E>>)>,
        reply: Option<ReplyMatch>,
        note: Option<&Note<N>>,
        line: &str,
    ) -> LineClass {
        let text = line.trim();
        let state = match flight {
            None => InFlight::None,
            Some((_, None)) => InFlight::Unlisted,
            Some((parsed, Some(entry))) => {
                let reply = reply.unwrap_or_else(|| {
                    if entry.any_reply() {
                        // No pattern: the first line that is not a known report, an error or
                        // the acknowledgement is the answer.
                        if matches!(entry.completion, Completion::Reply | Completion::Optional)
                            && note.is_none()
                            && !self.wire.is_ack(text)
                        {
                            ReplyMatch::Last
                        } else {
                            ReplyMatch::No
                        }
                    } else {
                        entry.match_reply(parsed, text)
                    }
                });
                InFlight::Listed {
                    completion: entry.completion,
                    reply,
                }
            }
        };
        classify(&self.wire, state, note.map(|n| n.role), text)
    }
}

/// Fold the replies of one identity query into `identity`. Shared by every family: the
/// robots answer `Infor` with labelled lines, the conveyor board with `Key:value` lines.
pub(crate) fn fold_identity(identity: &mut DeviceIdentity, query: &str, replies: &[String]) {
    let query = query.trim();
    let mut unlabelled = Vec::new();
    for reply in replies {
        let line = reply.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(vendor) = line.strip_prefix('@') {
            identity
                .extra
                .insert("Vendor".into(), vendor.trim().to_string());
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            unlabelled.push(line);
            continue;
        };
        let value = value.trim().to_string();
        match key.trim().to_ascii_lowercase().as_str() {
            "model" => identity.model = Some(value),
            "firmware_version" | "firmwareversion" => identity.firmware = Some(value),
            "main_board_version" | "mainboardversion" => {
                identity.extra.insert("MainboardVersion".into(), value);
            }
            "firmwaredate" | "date" => {
                identity.extra.insert("FirmwareDate".into(), value);
            }
            "imei" => {
                identity.extra.insert("IMEI".into(), value);
            }
            "address" => {
                identity.extra.insert("Address".into(), value);
            }
            _ => unlabelled.push(line),
        }
    }
    if !unlabelled.is_empty() && !query.is_empty() {
        identity
            .extra
            .insert(query.to_string(), unlabelled.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    #[test]
    fn identity_from_documented_replies() {
        // docs/reference/devices/robot-useful-commands.md §3.1.
        let mut identity = DeviceIdentity {
            handshake: "YesDelta".into(),
            ..Default::default()
        };
        fold_identity(
            &mut identity,
            "Infor",
            &strings(&[
                "@Delta X Robotics",
                "Main_board_version: V1.02",
                "Firmware_version: 1.08",
                "Model: DELTA_X_3",
            ]),
        );
        assert_eq!(identity.handshake, "YesDelta");
        assert_eq!(identity.model.as_deref(), Some("DELTA_X_3"));
        assert_eq!(identity.firmware.as_deref(), Some("1.08"));
        assert_eq!(identity.extra["Vendor"], "Delta X Robotics");
        assert_eq!(identity.extra["MainboardVersion"], "V1.02");

        let mut identity = DeviceIdentity::default();
        fold_identity(
            &mut identity,
            "Infor",
            &strings(&[
                "@IMWI Technology",
                "Main_board_version: V1.0",
                "Firmware_version: V1.0",
                "Model: DELTA_XS_V4_D800",
            ]),
        );
        assert_eq!(identity.model.as_deref(), Some("DELTA_XS_V4_D800"));
        assert_eq!(identity.firmware.as_deref(), Some("V1.0"));

        // docs/reference/devices/conveyor-encoder-x.md §4.
        let mut identity = DeviceIdentity::default();
        fold_identity(
            &mut identity,
            "FirmwareVersion",
            &strings(&["FirmwareVersion:2.1.1"]),
        );
        fold_identity(
            &mut identity,
            "MainboardVersion",
            &strings(&["MainboardVersion:2.1"]),
        );
        fold_identity(
            &mut identity,
            "Date",
            &strings(&["FirmwareDate:27/10/2026"]),
        );
        assert_eq!(identity.firmware.as_deref(), Some("2.1.1"));
        assert_eq!(identity.extra["MainboardVersion"], "2.1");
        assert_eq!(identity.extra["FirmwareDate"], "27/10/2026");

        // Legacy robot queries and bare values.
        let mut identity = DeviceIdentity::default();
        fold_identity(&mut identity, "ROBOTMODEL", &strings(&["MODEL:DELTA_X_3"]));
        fold_identity(&mut identity, "IMEI", &strings(&["IMEI:0002-0000-0001"]));
        assert_eq!(identity.model.as_deref(), Some("DELTA_X_3"));
        assert_eq!(identity.extra["IMEI"], "0002-0000-0001");
        let mut identity = DeviceIdentity::default();
        fold_identity(&mut identity, "IMEI", &strings(&["0004-0000-0000-0012"]));
        assert_eq!(identity.extra["IMEI"], "0004-0000-0000-0012");

        // Nothing answered: nothing changes.
        let mut identity = DeviceIdentity::default();
        fold_identity(&mut identity, "Infor", &[]);
        assert_eq!(identity, DeviceIdentity::default());
    }
}
