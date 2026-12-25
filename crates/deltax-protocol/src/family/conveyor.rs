//! The X Conveyor / X Encoder controller board (firmware 2.1.1) and the older Desktop
//! Conveyor (1.1.3). One board plays two roles, so one family serves profiles of kind
//! `conveyor` (belt control, `[conveyor]` section) and of kind `encoder` (position reports,
//! `[encoder]` section).
//!
//! Source: `docs/reference/devices/conveyor-encoder-x.md`.

use super::{fold_identity, sequence, wrong_action, Base};
use crate::line::{fmt, pair_number, parse_pairs, round3};
use crate::profile::{ConveyorDef, EncoderDef, ProfileFile};
use crate::table::Effect;
use deltax_contract::{
    ConveyorMode, ConveyorState, DeviceAction, DeviceIdentity, DeviceKind, DeviceOptions,
    DeviceState, EncodeCtx, EncoderState, Error, LineClass, Outgoing, ProbeStep, ProfileInfo,
    Protocol, ReferenceItem, Result, SafetySettings,
};
use regex::Regex;

/// State effects a conveyor profile may name in its command table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cx {
    /// `M310 <mode>`.
    Mode,
    /// `M311 <speed>`: velocity run.
    Run,
    /// `M312 <position>`: position move, acknowledged when it ends.
    Move,
    /// `M313 <speed>`: speed of position moves.
    MoveSpeed,
    /// `M315 P`: stop a position move.
    StopMove,
    /// `M315 A<mm/s²>`: acceleration of every speed change.
    Accel,
    /// `M315`: the answer names the motion mode.
    Config,
    EncoderRead,
    /// `M317 T<ms>`.
    EncoderPeriod,
    /// `M317 R`.
    EncoderReset,
    /// `M318`: the answer names the report period.
    EncoderConfig,
    /// A setting that clears the encoder counters.
    EncoderClear,
    /// Controller restart.
    Restart,
}

impl Effect for Cx {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "mode" => Cx::Mode,
            "run" => Cx::Run,
            "move" => Cx::Move,
            "move_speed" => Cx::MoveSpeed,
            "stop_move" => Cx::StopMove,
            "accel" => Cx::Accel,
            "config" => Cx::Config,
            "encoder_read" => Cx::EncoderRead,
            "encoder_period" => Cx::EncoderPeriod,
            "encoder_reset" => Cx::EncoderReset,
            "encoder_config" => Cx::EncoderConfig,
            "encoder_clear" => Cx::EncoderClear,
            "restart" => Cx::Restart,
            _ => return None,
        })
    }
}

/// State effects of lines the board sends on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cn {
    /// An encoder position report (`P0:5.32`).
    Encoder,
    Restarted,
}

impl Effect for Cn {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "encoder" => Cn::Encoder,
            "restarted" => Cn::Restarted,
            _ => return None,
        })
    }
}

struct EncoderPart {
    def: EncoderDef,
    report: Regex,
}

pub(crate) struct Conveyor {
    base: Base<Cx, Cn>,
    conveyor: Option<ConveyorDef>,
    encoder: Option<EncoderPart>,
    modes: Vec<(ConveyorMode, u8)>,
}

impl Conveyor {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        let base = Base::new(file)?;
        let encoder = match &file.encoder {
            Some(def) => Some(EncoderPart {
                report: Regex::new(&def.report).map_err(|e| format!("encoder.report: {e}"))?,
                def: def.clone(),
            }),
            None => None,
        };
        let family = Self {
            modes: file.conveyor_modes()?,
            conveyor: file.conveyor.clone(),
            encoder,
            base,
        };
        match family.base.info.kind {
            DeviceKind::Conveyor if family.conveyor.is_none() => {
                return Err("a conveyor profile needs a [conveyor] section".into());
            }
            DeviceKind::Encoder if family.encoder.is_none() => {
                return Err("an encoder profile needs an [encoder] section".into());
            }
            _ => {}
        }
        family.validate()?;
        Ok(family)
    }

    /// The lines this family writes must be in the profile's table with the effects the
    /// state tracking relies on.
    fn validate(&self) -> std::result::Result<(), String> {
        let expect = |line: &str, effect: Cx| -> std::result::Result<(), String> {
            self.base.checked(line)?;
            let found = self
                .base
                .in_flight(Some(line))
                .and_then(|(_, entry)| entry.and_then(|e| e.effect));
            if found == Some(effect) {
                Ok(())
            } else {
                Err(format!(
                    "profile line `{line}` must have the effect {effect:?}"
                ))
            }
        };
        if let Some(conveyor) = &self.conveyor {
            expect("M310 0", Cx::Mode)?;
            expect("M311 0", Cx::Run)?;
            expect("M312 0", Cx::Move)?;
            expect("M313 1", Cx::MoveSpeed)?;
            expect("M315 P", Cx::StopMove)?;
            for line in conveyor.stop.iter().chain(&conveyor.connect_queries) {
                self.base.checked(line)?;
            }
            if self.modes.is_empty() {
                return Err("conveyor.modes is empty".into());
            }
        }
        if let Some(encoder) = &self.encoder {
            expect("M317", Cx::EncoderRead)?;
            expect("M317 T50", Cx::EncoderPeriod)?;
            expect("M317 R", Cx::EncoderReset)?;
            for line in &encoder.def.connect_queries {
                self.base.checked(line)?;
            }
            if encoder.def.period_min_ms > encoder.def.period_max_ms {
                return Err("encoder.period_min_ms is above period_max_ms".into());
            }
        }
        Ok(())
    }

    fn mode_number(&self, mode: ConveyorMode) -> Option<u8> {
        self.modes
            .iter()
            .find(|(known, _)| *known == mode)
            .map(|(_, number)| *number)
    }

    fn mode_of(&self, number: f64) -> ConveyorMode {
        self.modes
            .iter()
            .find(|(_, known)| f64::from(*known) == number)
            .map_or(ConveyorMode::Unknown, |(mode, _)| *mode)
    }

    fn mode_line(&self, mode: ConveyorMode) -> Result<String> {
        let number = self.mode_number(mode).ok_or_else(|| {
            Error::unsupported(format!(
                "{} has no {} mode",
                self.base.info.name,
                mode_name(mode)
            ))
        })?;
        Ok(format!("M310 {number}"))
    }

    fn check_speed(&self, conveyor: &ConveyorDef, speed: f64) -> Result<()> {
        if !speed.is_finite() {
            return Err(Error::invalid("the conveyor speed must be a number"));
        }
        if let Some(max) = conveyor.speed_max {
            if speed.abs() > max {
                return Err(Error::invalid(format!(
                    "the conveyor speed must not exceed {} mm/s",
                    fmt(max)
                )));
            }
        }
        Ok(())
    }

    fn action_lines(&self, action: &DeviceAction, state: &DeviceState) -> Result<Vec<String>> {
        let info = &self.base.info;
        let mode = state
            .conveyor
            .as_ref()
            .map_or(ConveyorMode::Unknown, |c| c.mode);
        let belt = || {
            self.conveyor
                .as_ref()
                .ok_or_else(|| wrong_action(info, action))
        };
        let counter = || {
            self.encoder
                .as_ref()
                .ok_or_else(|| wrong_action(info, action))
        };
        match action {
            DeviceAction::ConveyorSetMode { mode } => {
                belt()?;
                if *mode == ConveyorMode::Unknown {
                    return Err(Error::invalid("choose a conveyor mode"));
                }
                Ok(vec![self.mode_line(*mode)?])
            }
            DeviceAction::ConveyorRun { speed } => {
                let conveyor = belt()?;
                self.check_speed(conveyor, *speed)?;
                if round3(*speed) == 0.0 {
                    return Ok(match mode {
                        // A position move is stopped with its own command.
                        ConveyorMode::Position => vec!["M315 P".to_string()],
                        ConveyorMode::Unknown if !conveyor.stop.is_empty() => conveyor.stop.clone(),
                        _ => vec!["M311 0".to_string()],
                    });
                }
                let mut lines = Vec::new();
                if mode != ConveyorMode::Velocity {
                    lines.push(self.mode_line(ConveyorMode::Velocity)?);
                }
                lines.push(format!("M311 {}", fmt(*speed)));
                Ok(lines)
            }
            DeviceAction::ConveyorMoveTo { position, speed } => {
                let conveyor = belt()?;
                if !position.is_finite() {
                    return Err(Error::invalid("the conveyor position must be a number"));
                }
                if let Some(speed) = speed {
                    self.check_speed(conveyor, *speed)?;
                    if round3(*speed) <= 0.0 {
                        return Err(Error::invalid(
                            "the speed of a position move must be above 0",
                        ));
                    }
                }
                let mut lines = Vec::new();
                if mode != ConveyorMode::Position {
                    if mode == ConveyorMode::Unknown && conveyor.recycle_mode_after_stop {
                        // This firmware accepts a new position move after a stop only once
                        // the mode has really changed.
                        lines.push(self.mode_line(ConveyorMode::Velocity)?);
                    }
                    lines.push(self.mode_line(ConveyorMode::Position)?);
                }
                if let Some(speed) = speed {
                    lines.push(format!("M313 {}", fmt(*speed)));
                }
                lines.push(format!("M312 {}", fmt(*position)));
                Ok(lines)
            }
            DeviceAction::EncoderRead => {
                counter()?;
                Ok(vec!["M317".to_string()])
            }
            DeviceAction::EncoderReset => {
                counter()?;
                Ok(vec!["M317 R".to_string()])
            }
            DeviceAction::EncoderAutoReport { interval_ms } => {
                let encoder = counter()?;
                let (min, max) = (encoder.def.period_min_ms, encoder.def.period_max_ms);
                if *interval_ms != 0 && !(min..=max).contains(interval_ms) {
                    return Err(Error::invalid(format!(
                        "the report period must be 0 (off) or between {min} and {max} ms"
                    )));
                }
                Ok(vec![format!("M317 T{interval_ms}")])
            }
            DeviceAction::Home
            | DeviceAction::Jog { .. }
            | DeviceAction::ToolJog { .. }
            | DeviceAction::FrameJog { .. }
            | DeviceAction::MoveJoints { .. }
            | DeviceAction::MoveTo { .. }
            | DeviceAction::SetMotion { .. }
            | DeviceAction::SetEndEffector { .. }
            | DeviceAction::SelectEndEffector { .. }
            | DeviceAction::SetOutput { .. }
            | DeviceAction::SetOutput16 { .. }
            | DeviceAction::SetFlangeOutput { .. }
            | DeviceAction::ReadInputs
            | DeviceAction::SetMotors { .. }
            | DeviceAction::QueryPosition
            | DeviceAction::SliderHome
            | DeviceAction::SliderMoveTo { .. }
            | DeviceAction::SliderRelease
            | DeviceAction::WriteSignal { .. } => Err(wrong_action(info, action)),
        }
    }

    fn fresh(&self) -> DeviceState {
        match self.base.info.kind {
            DeviceKind::Encoder => DeviceState {
                encoder: Some(EncoderState::default()),
                ..DeviceState::default()
            },
            // A conveyor board with an encoder input tracks it too: vision follows the
            // belt by it.
            _ => DeviceState {
                conveyor: Some(ConveyorState::default()),
                encoder: self.encoder.as_ref().map(|_| EncoderState::default()),
                ..DeviceState::default()
            },
        }
    }

    fn recycles(&self) -> bool {
        self.conveyor
            .as_ref()
            .is_some_and(|c| c.recycle_mode_after_stop)
    }
}

fn mode_name(mode: ConveyorMode) -> &'static str {
    match mode {
        ConveyorMode::Unknown => "unknown",
        ConveyorMode::Output => "output",
        ConveyorMode::Position => "position",
        ConveyorMode::Velocity => "velocity",
        ConveyorMode::Input => "input",
        ConveyorMode::Manual => "manual",
    }
}

impl Protocol for Conveyor {
    fn info(&self) -> &ProfileInfo {
        &self.base.info
    }

    fn initial_state(&self) -> DeviceState {
        self.fresh()
    }

    fn handshake(&self) -> ProbeStep {
        self.base.handshake()
    }

    fn identify(&self) -> Vec<Outgoing> {
        self.base.identify()
    }

    fn on_identity(&self, identity: &mut DeviceIdentity, query: &str, replies: &[String]) {
        fold_identity(identity, query, replies);
    }

    fn on_connect(&self, safety: &SafetySettings, _options: &DeviceOptions) -> Vec<Outgoing> {
        let mut lines = Vec::new();
        if let Some(conveyor) = &self.conveyor {
            lines.extend(conveyor.connect_queries.iter().cloned());
        }
        if let Some(encoder) = &self.encoder {
            lines.extend(encoder.def.connect_queries.iter().cloned());
        }
        self.base.plain_lines(&lines, safety)
    }

    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let lines = self.action_lines(action, ctx.state)?;
        sequence(self, &lines, ctx)
    }

    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        self.base.gate_operator_only(line, ctx.origin)?;
        let plan = self.base.plan(line)?;
        let effect = plan.entry.and_then(|e| e.effect);
        if effect != Some(Cx::Move) {
            return Ok(self.base.outgoing(&plan, ctx.safety, None, None));
        }
        let Some(target) = plan.parsed.first_number() else {
            return Err(Error::invalid(
                "a position move needs a position in mm, as in M312 120",
            ));
        };
        let mut seconds = None;
        if let Some(conveyor) = &ctx.state.conveyor {
            if !matches!(
                conveyor.mode,
                ConveyorMode::Unknown | ConveyorMode::Position
            ) {
                // The board ignores the command without any reply: sending it would only
                // end in a timeout.
                return Err(Error::invalid(format!(
                    "the conveyor is in {} mode; a position move needs position mode (M310 {})",
                    mode_name(conveyor.mode),
                    self.mode_number(ConveyorMode::Position).unwrap_or(1)
                )));
            }
            if let (ConveyorMode::Position, Some(from), Some(speed)) =
                (conveyor.mode, conveyor.position, conveyor.speed)
            {
                if speed.abs() > 0.0 {
                    seconds = Some((target - from).abs() / speed.abs());
                }
            }
        }
        let timeout = self.base.motion_timeout(ctx.safety, seconds);
        Ok(self.base.outgoing(&plan, ctx.safety, None, Some(timeout)))
    }

    fn on_sent(&self, state: &mut DeviceState, line: &str) {
        let Some((_, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        match entry.effect {
            Some(Cx::Move) => {
                if let Some(conveyor) = state.conveyor.as_mut() {
                    conveyor.running = true;
                }
            }
            Some(Cx::StopMove) => {
                if let Some(conveyor) = state.conveyor.as_mut() {
                    conveyor.running = false;
                }
            }
            Some(Cx::Restart) => *state = self.fresh(),
            _ => {}
        }
    }

    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let text = line.trim();
        let flight = self.base.in_flight(in_flight);
        let note = self.base.note(text);
        let class = self.base.classify(&flight, None, note, text);
        let effect = flight
            .as_ref()
            .and_then(|(_, entry)| entry.and_then(|e| e.effect));

        if matches!(class, LineClass::Data { .. }) {
            let pairs = parse_pairs(text);
            match effect {
                Some(Cx::Config) => {
                    if let (Some(conveyor), Some(number)) =
                        (state.conveyor.as_mut(), pair_number(&pairs, "M"))
                    {
                        let mode = self.mode_of(number);
                        if mode != conveyor.mode {
                            conveyor.mode = mode;
                            conveyor.speed = None;
                            conveyor.position = None;
                        }
                    }
                }
                Some(Cx::EncoderConfig) => {
                    if let (Some(encoder), Some(period)) =
                        (state.encoder.as_mut(), pair_number(&pairs, "T"))
                    {
                        if (0.0..=f64::from(u32::MAX)).contains(&period) {
                            encoder.auto_report_ms = Some(period as u32);
                        }
                    }
                }
                _ => {}
            }
        }
        match note.and_then(|n| n.effect) {
            Some(Cn::Encoder) => {
                let value = self
                    .encoder
                    .as_ref()
                    .and_then(|part| part.report.captures(text))
                    .and_then(|found| found.get(1))
                    .and_then(|group| group.as_str().parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                if let (Some(encoder), Some(value)) = (state.encoder.as_mut(), value) {
                    // The time of the report is stamped by the runtime (this layer has no
                    // clock): an empty `updated_at` tells it this is a fresh report.
                    encoder.position = Some(value);
                    encoder.updated_at = None;
                }
            }
            Some(Cn::Restarted) => *state = self.fresh(),
            None => {}
        }
        class
    }

    fn on_complete(&self, state: &mut DeviceState, line: &str, ok: bool) {
        let Some((command, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        let number = command.first_number();
        if let Some(conveyor) = state.conveyor.as_mut() {
            match entry.effect {
                Some(Cx::Mode) if ok => {
                    let mode = number.map_or(ConveyorMode::Unknown, |n| self.mode_of(n));
                    if mode != conveyor.mode {
                        // A real mode change stops the belt and zeroes the motor position.
                        // Coming from an unknown mode it may not have been a change at all.
                        let changed = conveyor.mode != ConveyorMode::Unknown;
                        conveyor.mode = mode;
                        conveyor.running = false;
                        conveyor.speed = None;
                        conveyor.position =
                            (changed && mode == ConveyorMode::Position).then_some(0.0);
                    }
                }
                Some(Cx::Run) if ok => {
                    // Position and output-pin modes ignore the command (and still say Ok).
                    if let (
                        Some(speed),
                        ConveyorMode::Velocity | ConveyorMode::Input | ConveyorMode::Unknown,
                    ) = (number, conveyor.mode)
                    {
                        conveyor.speed = Some(speed);
                        conveyor.running = speed != 0.0;
                    }
                }
                Some(Cx::Move) => {
                    conveyor.running = false;
                    if ok {
                        conveyor.position = number;
                    }
                }
                Some(Cx::MoveSpeed) if ok => {
                    if let (Some(speed), ConveyorMode::Position) = (number, conveyor.mode) {
                        conveyor.speed = Some(speed.abs());
                    }
                }
                Some(Cx::Accel) if ok => {
                    conveyor.accel = number.filter(|a| a.is_finite() && *a >= 0.0);
                }
                Some(Cx::StopMove) if ok => {
                    conveyor.running = false;
                    // Where the belt stopped is only known to the board.
                    conveyor.position = None;
                    if self.recycles() {
                        conveyor.mode = ConveyorMode::Unknown;
                        conveyor.speed = None;
                    }
                }
                _ => {}
            }
        }
        if let (Some(encoder), Some(part), true) =
            (state.encoder.as_mut(), self.encoder.as_ref(), ok)
        {
            match entry.effect {
                Some(Cx::EncoderPeriod) => {
                    if let Some(period) = number.filter(|p| *p >= 0.0) {
                        let on = period >= f64::from(part.def.period_min_ms);
                        encoder.auto_report_ms = Some(if on { period as u32 } else { 0 });
                    }
                }
                Some(Cx::EncoderReset | Cx::EncoderClear) => encoder.position = Some(0.0),
                _ => {}
            }
        }
    }

    fn on_uncertain(&self, state: &mut DeviceState) {
        if let Some(conveyor) = state.conveyor.as_mut() {
            conveyor.running = false;
            conveyor.speed = None;
            conveyor.position = None;
        }
    }

    fn stop_lines(&self) -> Vec<Outgoing> {
        match (&self.conveyor, self.base.info.kind) {
            (Some(conveyor), DeviceKind::Conveyor) => self.base.stop_lines(&conveyor.stop),
            _ => Vec::new(),
        }
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        self.base.reference()
    }
}
