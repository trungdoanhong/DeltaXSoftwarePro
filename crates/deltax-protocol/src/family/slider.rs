//! Slider X: a linear axis with five commands (`M320`–`M324`).
//!
//! Source: `docs/reference/devices/slider-x.md`. The maker documents no reply, no detection
//! command and no stop command; what this family assumes beyond the page is profile data
//! (acknowledgement text, travel, limits) and listed in `profiles/README.md`.

use super::{fold_identity, sequence, wrong_action, Base};
use crate::kinematics::check_range;
use crate::line::{fmt, round3};
use crate::profile::{ProfileFile, SliderDef};
use crate::table::{Effect, NoEffect};
use deltax_contract::{
    DeviceAction, DeviceIdentity, DeviceOptions, DeviceState, EncodeCtx, Error, ErrorCode,
    HomeState, LineClass, Outgoing, ProbeStep, ProfileInfo, Protocol, ReferenceItem, Result,
    SafetySettings, SliderState,
};

/// State effects a slider profile may name in its command table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sx {
    Home,
    Speed,
    Move,
    /// The motor lets go: the position reference is lost.
    Release,
    Accel,
}

impl Effect for Sx {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "home" => Sx::Home,
            "speed" => Sx::Speed,
            "move" => Sx::Move,
            "release" => Sx::Release,
            "accel" => Sx::Accel,
            _ => return None,
        })
    }
}

pub(crate) struct Slider {
    base: Base<Sx, NoEffect>,
    def: SliderDef,
}

impl Slider {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        let base = Base::new(file)?;
        let def = file
            .slider
            .clone()
            .ok_or("a slider profile needs a [slider] section")?;
        if def.position_min > def.position_max {
            return Err("slider.position_min is above position_max".into());
        }
        let slider = Self { base, def };
        let lines = [
            ("M320", Sx::Home),
            ("M321 1", Sx::Speed),
            ("M322 0", Sx::Move),
            ("M323", Sx::Release),
            ("M324 1", Sx::Accel),
        ];
        for (line, effect) in lines {
            slider.base.checked(line)?;
            let found = slider
                .base
                .in_flight(Some(line))
                .and_then(|(_, entry)| entry.and_then(|e| e.effect));
            if found != Some(effect) {
                return Err(format!(
                    "profile line `{line}` must have the effect {effect:?}"
                ));
            }
        }
        for line in &slider.def.stop {
            slider.base.checked(line)?;
        }
        Ok(slider)
    }

    fn check_rate(what: &str, unit: &str, value: f64, max: Option<f64>) -> Result<()> {
        if !value.is_finite() || round3(value) <= 0.0 {
            return Err(Error::invalid(format!("the slider {what} must be above 0")));
        }
        if let Some(max) = max {
            if value > max {
                return Err(Error::invalid(format!(
                    "the slider {what} must not exceed {} {unit}",
                    fmt(max)
                )));
            }
        }
        Ok(())
    }

    fn action_lines(&self, action: &DeviceAction) -> Result<Vec<String>> {
        match action {
            DeviceAction::SliderHome => Ok(vec!["M320".to_string()]),
            DeviceAction::SliderMoveTo {
                position,
                speed,
                accel,
            } => {
                if !position.is_finite() {
                    return Err(Error::invalid("the slider position must be a number"));
                }
                let mut lines = Vec::new();
                if let Some(speed) = speed {
                    Self::check_rate("speed", "mm/s", *speed, self.def.speed_max)?;
                    lines.push(format!("M321 {}", fmt(*speed)));
                }
                if let Some(accel) = accel {
                    Self::check_rate("acceleration", "mm/s2", *accel, self.def.accel_max)?;
                    lines.push(format!("M324 {}", fmt(*accel)));
                }
                lines.push(format!("M322 {}", fmt(*position)));
                Ok(lines)
            }
            DeviceAction::SliderRelease => Ok(vec!["M323".to_string()]),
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
            | DeviceAction::ConveyorSetMode { .. }
            | DeviceAction::ConveyorRun { .. }
            | DeviceAction::ConveyorMoveTo { .. }
            | DeviceAction::EncoderRead
            | DeviceAction::EncoderReset
            | DeviceAction::EncoderAutoReport { .. }
            | DeviceAction::WriteSignal { .. } => Err(wrong_action(&self.base.info, action)),
        }
    }
}

impl Protocol for Slider {
    fn info(&self) -> &ProfileInfo {
        &self.base.info
    }

    fn initial_state(&self) -> DeviceState {
        DeviceState {
            slider: Some(SliderState::default()),
            ..DeviceState::default()
        }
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

    fn on_connect(&self, _safety: &SafetySettings, _options: &DeviceOptions) -> Vec<Outgoing> {
        // The slider has no query at all: nothing can be read after connecting.
        Vec::new()
    }

    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let lines = self.action_lines(action)?;
        sequence(self, &lines, ctx)
    }

    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        self.base.gate_operator_only(line, ctx.origin)?;
        let plan = self.base.plan(line)?;
        if plan.entry.and_then(|e| e.effect) != Some(Sx::Move) {
            return Ok(self.base.outgoing(&plan, ctx.safety, None, None));
        }
        let Some(target) = plan.parsed.first_number() else {
            return Err(Error::invalid(
                "a slider move needs a position in mm, as in M322 150",
            ));
        };
        let fresh = SliderState::default();
        let slider = ctx.state.slider.as_ref().unwrap_or(&fresh);
        if ctx.safety.require_home && slider.homed != HomeState::Homed {
            return Err(Error::new(
                ErrorCode::NotHomed,
                format!("{} must be homed before it moves", self.base.info.name),
            ));
        }
        check_range(
            "Slider position",
            target,
            self.def.position_min,
            self.def.position_max,
        )?;
        let seconds = match (slider.position, slider.speed) {
            (Some(from), Some(speed)) if speed > 0.0 => {
                let ramp = slider.accel.filter(|a| *a > 0.0).map_or(0.0, |a| speed / a);
                Some((target - from).abs() / speed + ramp)
            }
            _ => None,
        };
        let timeout = self.base.motion_timeout(ctx.safety, seconds);
        Ok(self.base.outgoing(&plan, ctx.safety, None, Some(timeout)))
    }

    fn on_sent(&self, state: &mut DeviceState, line: &str) {
        let Some(slider) = state.slider.as_mut() else {
            return;
        };
        let Some((_, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        match entry.effect {
            Some(Sx::Home) => {
                slider.homed = HomeState::Homing;
                slider.moving = true;
            }
            Some(Sx::Move) => slider.moving = true,
            _ => {}
        }
    }

    fn on_line(&self, _state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let text = line.trim();
        let flight = self.base.in_flight(in_flight);
        self.base
            .classify(&flight, None, self.base.note(text), text)
    }

    fn on_complete(&self, state: &mut DeviceState, line: &str, ok: bool) {
        let Some(slider) = state.slider.as_mut() else {
            return;
        };
        let Some((command, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        let number = command.first_number();
        match entry.effect {
            Some(Sx::Home) => {
                slider.moving = false;
                if ok {
                    slider.homed = HomeState::Homed;
                    // Positions are measured from the home point.
                    slider.position = Some(0.0);
                } else {
                    slider.homed = HomeState::Unknown;
                    slider.position = None;
                }
            }
            Some(Sx::Move) => {
                slider.moving = false;
                if ok {
                    slider.position = number;
                }
            }
            Some(Sx::Speed) if ok => slider.speed = number.or(slider.speed),
            Some(Sx::Accel) if ok => slider.accel = number.or(slider.accel),
            Some(Sx::Release) if ok => {
                slider.moving = false;
                slider.homed = HomeState::Unknown;
                slider.position = None;
            }
            _ => {}
        }
    }

    fn on_uncertain(&self, state: &mut DeviceState) {
        if let Some(slider) = state.slider.as_mut() {
            slider.moving = false;
            slider.homed = HomeState::Unknown;
            slider.position = None;
        }
    }

    fn stop_lines(&self) -> Vec<Outgoing> {
        self.base.stop_lines(&self.def.stop)
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        self.base.reference()
    }
}
