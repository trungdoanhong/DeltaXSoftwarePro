//! Any line-based device without a command table: raw console and scripts only. Nothing is
//! known about its commands, so every line completes the same way (profile data) and no
//! state is tracked.

use super::{fold_identity, wrong_action, Base, Plan};
use crate::line::{check_verbatim_line, parse};
use crate::profile::{CompletionDef, ProfileFile};
use crate::table::{classify, InFlight, NoEffect, ReplyMatch};
use deltax_contract::{
    now_ms, CommandClass, Completion, DeviceAction, DeviceIdentity, DeviceOptions, DeviceState,
    EncodeCtx, LineClass, Outgoing, ProbeStep, ProfileInfo, Protocol, ReferenceItem, Result,
    SafetySettings, TextState,
};

pub(crate) struct Generic {
    base: Base<NoEffect, NoEffect>,
    completion: Completion,
}

impl Generic {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        let completion = match file.generic.as_ref().map(|g| g.completion) {
            Some(CompletionDef::Ack) => Completion::Ack,
            Some(CompletionDef::Immediate) => Completion::Immediate,
            Some(CompletionDef::Optional) => Completion::Optional,
            Some(CompletionDef::Reply) | None => Completion::Reply,
        };
        Ok(Self {
            base: Base::new(file)?,
            completion,
        })
    }
}

impl Protocol for Generic {
    fn info(&self) -> &ProfileInfo {
        &self.base.info
    }

    fn initial_state(&self) -> DeviceState {
        DeviceState {
            text: Some(TextState::default()),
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
        Vec::new()
    }

    fn encode(&self, action: &DeviceAction, _ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        Err(wrong_action(&self.base.info, action))
    }

    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        // Nothing is known about this device's language, so the line goes out exactly as
        // typed: nothing is removed from it and nothing in it is second-guessed.
        let text = check_verbatim_line(line, self.base.wire.max_line_len)?;
        if let Some(parsed) = parse(text) {
            if let Some(entry) = self.base.table.lookup(&parsed) {
                if entry.operator_only {
                    self.base.gate_operator_only(text, ctx.origin)?;
                }
                let plan = Plan {
                    text,
                    parsed,
                    entry: Some(entry),
                };
                return Ok(self.base.outgoing(&plan, ctx.safety, None, None));
            }
        }
        Ok(Outgoing {
            line: text.to_string(),
            completion: self.completion,
            timeout_ms: ctx.safety.command_timeout_ms,
            // Nothing is known about the line, so it is treated as one that changes state.
            class: CommandClass::Change,
            payload: None,
        })
    }

    fn on_sent(&self, _state: &mut DeviceState, _line: &str) {}

    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let text = line.trim();
        if in_flight.is_none() {
            // What the device says by itself is what it is there for: a barcode that was
            // read, a weight. Programs see the last line and how many came.
            let said = state.text.get_or_insert_with(TextState::default);
            said.line = Some(text.to_string());
            said.count += 1;
            said.at = Some(now_ms());
            return LineClass::Unsolicited;
        }
        let flight = self.base.in_flight(in_flight);
        match &flight {
            Some((_, Some(_))) => self
                .base
                .classify(&flight, None, self.base.note(text), text),
            // Not in the table, or not even readable as a command: the profile's one rule.
            _ => classify(
                &self.base.wire,
                InFlight::Listed {
                    completion: self.completion,
                    reply: ReplyMatch::Last,
                },
                None,
                text,
            ),
        }
    }

    fn on_complete(&self, _state: &mut DeviceState, _line: &str, _ok: bool) {}

    fn on_uncertain(&self, _state: &mut DeviceState) {}

    fn stop_lines(&self) -> Vec<Outgoing> {
        Vec::new()
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        self.base.reference()
    }
}
