//! The seam between device *protocols* (what to say to a model and how to read its replies)
//! and the device *runtime* (sessions, queue, timeouts). `deltax-protocol` implements these
//! traits; `deltax-device` drives them. Everything here is pure and synchronous.
//!
//! ```text
//! action / raw line ──encode / prepare_raw──▶ Outgoing ──(written)──▶ on_sent
//! received line ─────on_line──▶ LineClass (ack / data / error / unsolicited) + state update
//! ```

use crate::error::Result;
use crate::error::{Error, ErrorCode};
use crate::types::{
    Axis, CommandOrigin, DeviceAction, DeviceIdentity, DeviceKind, DeviceOptions, DeviceState,
    FollowSegment, FollowTarget, ProfileInfo, ReferenceItem, SafetySettings,
};
use std::sync::Arc;

/// The only Elbot operations available through a one-use engineer confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElbotOperation {
    ReleaseMotors,
    SaveHome,
    ResetDrive,
    SetOutputMode(crate::ElbotOutputMode),
}

impl ElbotOperation {
    pub const ALL: [Self; 5] = [
        Self::ReleaseMotors,
        Self::SaveHome,
        Self::ResetDrive,
        Self::SetOutputMode(crate::ElbotOutputMode::Pnp),
        Self::SetOutputMode(crate::ElbotOutputMode::Npn),
    ];

    /// The line it sends.
    pub const fn line(self) -> &'static str {
        match self {
            Self::ReleaseMotors => "M84",
            Self::SaveHome => "M209",
            Self::ResetDrive => "M208",
            Self::SetOutputMode(crate::ElbotOutputMode::Pnp) => "M11 P1",
            Self::SetOutputMode(crate::ElbotOutputMode::Npn) => "M11 P2",
        }
    }
}

/// What ends a command on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// The acknowledgement line (`Ok`, or the device's configured completion text) or an
    /// error line ends it. Data lines may come first.
    Ack,
    /// A data line answers it and no acknowledgement follows (`Position`, `M317`, …).
    Reply,
    /// The device sends nothing back: complete as soon as the line is written.
    Immediate,
    /// Like [`Completion::Reply`], but a firmware that does not know the command stays
    /// silent: when the wait runs out the command still completes, without a reply, and
    /// [`Protocol::on_unanswered`] records what that silence says about the device. Nothing
    /// is faulted. Only for lines whose silence is harmless (never a motion).
    Optional,
}

/// One line ready for the wire, with everything the broker needs to supervise it.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    /// Without terminator. Never longer than the model's line limit.
    pub line: String,
    pub completion: Completion,
    pub timeout_ms: u64,
    pub class: CommandClass,
    /// Bytes written right after the line, as they are (an arm's joint-buffer block after
    /// its `EBUF:BLOCK` line). `None` for an ordinary line. Only links that carry binary
    /// data take them ([`crate::LineSink::send_bytes`]).
    pub payload: Option<Vec<u8>>,
}

/// What a line does to the device — decides who may send it in which cell mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandClass {
    /// Only reads state (`Position`, `M317`, identity). Allowed for every origin while a
    /// program runs.
    Query,
    /// Changes device state without moving an axis (tool on/off, outputs, motion settings,
    /// modes). Refused for manual / AI / remote origins while a program runs.
    Change,
    /// Makes the machine move. Same restriction as `Change`; in addition a motion command
    /// that times out is never resent and leaves the position untrusted.
    Motion,
}

/// How a received line relates to the command in flight.
#[derive(Clone, Debug, PartialEq)]
pub enum LineClass {
    /// Completes the in-flight command successfully.
    Ack,
    /// Data for the in-flight command; `done` = it also completes it ([`Completion::Reply`]).
    Data { done: bool },
    /// Fails the in-flight command (`Unknown:…`, `Error:…`).
    Error { message: String },
    /// Not tied to a command: automatic report, boot banner, emergency state…
    Unsolicited,
}

/// One handshake to try on an unknown link.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeStep {
    /// `IsDelta`, `IsXConveyor`, …
    pub send: String,
    /// Exact expected reply, trimmed (`YesDelta`).
    pub expect: String,
    pub kind: DeviceKind,
    /// Profile to use for the identity queries after this handshake matched.
    pub profile: String,
    pub timeout_ms: u64,
}

/// Everything `encode` / `prepare_raw` may look at.
pub struct EncodeCtx<'a> {
    pub state: &'a DeviceState,
    pub safety: &'a SafetySettings,
    pub options: &'a DeviceOptions,
    pub origin: &'a CommandOrigin,
    /// The device clock: seconds since the device manager started. Only what the app plans
    /// in time (conveyor tracking) reads it.
    pub now_s: f64,
    /// Bit rate of a serial link (a line takes time to reach the device), `None` otherwise.
    pub baud: Option<u32>,
}

/// One device model's wire dialect. Pure and synchronous; all state lives in [`DeviceState`]
/// owned by the caller.
pub trait Protocol: Send + Sync {
    fn info(&self) -> &ProfileInfo;

    /// State of a freshly connected device (nothing known, not homed, position untrusted).
    fn initial_state(&self) -> DeviceState;

    /// The handshake for this profile (used when connecting a configured device).
    fn handshake(&self) -> ProbeStep;

    /// Identity queries to send right after the handshake (`Infor`, `FirmwareVersion`, …).
    fn identify(&self) -> Vec<Outgoing>;

    /// Fold the replies of one identity query into `identity`.
    fn on_identity(&self, identity: &mut DeviceIdentity, query: &str, replies: &[String]);

    /// Lines to send once identified, before the device is reported Connected: read the
    /// position and settings, apply cautious motion parameters when asked.
    fn on_connect(&self, safety: &SafetySettings, options: &DeviceOptions) -> Vec<Outgoing>;

    /// Turn a typed action into wire lines. Validates against the profile and the state:
    /// `unsupported`, `invalidArgument`, `notHomed`, `outOfWorkspace`.
    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>>;

    /// One alternative spelling for the first queue clear of a typed Home. The broker
    /// admits it up front and may use it only on this exact unsupported-command reply.
    fn home_queue_alternative(
        &self,
        _line: &str,
        _ctx: &EncodeCtx<'_>,
    ) -> Option<(&'static str, Outgoing)> {
        None
    }

    /// Only the dedicated, confirmed Elbot operation. Never accepts raw text.
    fn encode_confirmed_elbot(
        &self,
        _operation: ElbotOperation,
        _ctx: &EncodeCtx<'_>,
    ) -> Result<Outgoing> {
        Err(Error::unsupported(
            "This device does not support confirmed Elbot operations",
        ))
    }

    /// One segment of a hold-to-jog (`action` is a [`DeviceAction::Jog`]). Segments follow
    /// each other for as long as the button is held, so a protocol may write one as plainly
    /// as it can (one move line, its working motion values left as the segment set them)
    /// and put things back once in [`Protocol::encode_hold_end`]. The default is `encode`.
    fn encode_hold_segment(
        &self,
        action: &DeviceAction,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        self.encode(action, ctx)
    }

    /// Lines that close a hold-to-jog that started in state `start`: put back what its
    /// segments changed and left (the working speed). The default is nothing.
    fn encode_hold_end(&self, start: &DeviceState, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let _ = (start, ctx);
        Ok(Vec::new())
    }

    /// What a refusal ([`LineClass::Error`]) means, from the device's own words: a robot that
    /// answers "I cannot get there" is `outOfWorkspace`, as when the app sees it first.
    /// The default: `deviceRejected`.
    fn refusal(&self, message: &str) -> ErrorCode {
        let _ = message;
        ErrorCode::DeviceRejected
    }

    /// A line written again and again while `line` is in flight, and how often (ms): the
    /// device keeps on with that command only while the computer shows it is still there
    /// (the Elbot switches an output along a path under its own watch, and turns it off when
    /// the beat stops). The beats are not commands: nothing answers them and they are not
    /// written to the history. `None`, the default.
    fn keep_alive(&self, line: &str) -> Option<(String, u64)> {
        let _ = line;
        None
    }

    /// How often a firmware jog wants its heartbeat (ms), on a device whose firmware jogs
    /// while the computer keeps sending one (Elbot). `None`, the default: hold-to-jog moves
    /// in short segments ([`Protocol::encode_hold_segment`]).
    fn firmware_jog_heartbeat_ms(&self) -> Option<u64> {
        None
    }

    /// The lines of one step of a firmware jog ([`Protocol::firmware_jog_heartbeat_ms`]).
    fn encode_firmware_jog(
        &self,
        step: &FirmwareJog,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let _ = (step, ctx);
        Err(Error::unsupported(format!(
            "{} has no firmware jog",
            self.info().name
        )))
    }

    /// One segment of a follow (the robot after the mouse). Segments come one after the
    /// other while the target moves; the follow's end is [`Protocol::encode_hold_end`].
    /// The default: this device cannot follow.
    fn encode_follow_segment(
        &self,
        segment: &FollowSegment,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let _ = (segment, ctx);
        Err(Error::unsupported(format!(
            "{} cannot follow a target",
            self.info().name
        )))
    }

    /// The nearest point to `target` a follow may go to (inside the workspace). The
    /// default: `target`.
    fn follow_clamp(&self, target: FollowTarget, options: &DeviceOptions) -> FollowTarget {
        let _ = options;
        target
    }

    /// Check a raw line typed by the operator or sent by a script, and decide how it
    /// completes. Same safety checks as `encode` where the line can be understood
    /// (motion before homing, target outside the workspace, line too long).
    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing>;

    /// Admit one raw line: what [`Protocol::prepare_raw`] does, for a protocol that may turn
    /// one line into several or keeps state of its own between lines (a robot following a
    /// conveyor). `state` is a copy of the device state that becomes the device's state
    /// only when every line is queued; `ctx.state` is the state before. The default is
    /// `prepare_raw`.
    fn admit_raw(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
        _state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        self.prepare_raw(line, ctx).map(|out| vec![out])
    }

    /// `out` goes on the wire now (`ctx.now_s`), after it was admitted and queued. A
    /// protocol that plans in time (a robot following a conveyor) may rewrite the line for
    /// the moment it really starts; it never makes a line that its own checks would refuse.
    /// `ctx.state` is a copy of `state` from just before. The default leaves it as it is.
    fn on_write(&self, _state: &mut DeviceState, _out: &mut Outgoing, _ctx: &EncodeCtx<'_>) {}

    /// The line was written: track modal state (absolute/relative, feed, motion target,
    /// `moving`, homing in progress…).
    fn on_sent(&self, state: &mut DeviceState, line: &str);

    /// A line arrived. `in_flight` is the text of the command awaiting completion, if any.
    /// Updates `state` from data and unsolicited reports.
    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass;

    /// The in-flight command finished (`ok` = acknowledged, not rejected): commit what it
    /// implied (position reached, homed, tool state).
    fn on_complete(&self, state: &mut DeviceState, line: &str, ok: bool);

    /// Lines worth sending right after the **raw** line `line` completed, to bring the app
    /// and the device to the same known state: what the line implied but its reply did not
    /// say (the position after a `G28` sent by a script or typed in the console), and the
    /// mode a homed robot is expected to be in (`G90`). `state` is the state after
    /// [`Protocol::on_complete`]. The broker sends them next, ahead of anything already
    /// queued, as the app's own commands (`CommandOrigin::System`). Typed actions carry
    /// their own lines and are not followed up. Only [`CommandClass::Query`] and
    /// [`CommandClass::Change`] lines are sent, never a motion; return nothing when
    /// nothing is missing.
    fn follow_up(
        &self,
        _state: &DeviceState,
        _line: &str,
        _safety: &SafetySettings,
    ) -> Vec<Outgoing> {
        Vec::new()
    }

    /// A timeout, a stop or a dropped link: nothing about the motion state can be trusted.
    fn on_uncertain(&self, state: &mut DeviceState);

    /// A [`Completion::Optional`] line got no answer in time: the device does not know the
    /// command. It counts as done; record what that says about the device.
    fn on_unanswered(&self, _state: &mut DeviceState, _line: &str) {}

    /// Lines for an immediate stop, sent out of band by the broker (may be empty when the
    /// firmware has no stop command).
    fn stop_lines(&self) -> Vec<Outgoing>;

    /// The profile's firmware commands for the in-app reference and autocomplete.
    fn reference(&self) -> Vec<ReferenceItem>;
}

/// The set of device profiles a build knows. Implemented by `deltax-protocol`
/// (`ProfileRegistry`); tests may provide their own.
pub trait ProfileSource: Send + Sync {
    fn list(&self) -> Vec<ProfileInfo>;

    fn get(&self, profile_id: &str) -> Option<Arc<dyn Protocol>>;

    /// Distinct handshakes to try on an unknown link, most common device first.
    fn probe_steps(&self) -> Vec<ProbeStep>;

    /// Pick the profile for a device that answered the handshake of `kind` with `identity`
    /// (e.g. Delta X 2 vs Delta X 3 by model string, conveyor variants by firmware version).
    /// `None` when the identity is not enough to tell.
    fn match_profile(&self, kind: DeviceKind, identity: &DeviceIdentity) -> Option<String>;
}

/// One step of a firmware jog: the machine moves from `Start` for as long as `Beat`s keep
/// coming, and `End` stops it and reads where it stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FirmwareJog {
    /// Move along (X, Y, Z, in mm/s) or about (W, U, V, in degrees/s) one axis; the sign is
    /// the direction.
    Start {
        axis: Axis,
        speed: f64,
    },
    /// An arm: move along or about one of its tool's own axes, from the tool's tip.
    Tool {
        axis: Axis,
        speed: f64,
    },
    /// Turn one joint of an arm (1 to 6) at `speed` degrees/s; the sign is the direction.
    Joint {
        joint: u8,
        speed: f64,
    },
    Beat,
    /// Ask where the machine is while it jogs, so the readout and the 3D view follow it.
    Look,
    End,
}
