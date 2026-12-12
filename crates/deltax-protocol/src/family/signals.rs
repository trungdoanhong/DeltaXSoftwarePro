//! A PLC or an I/O module: a table of named signals. The device itself speaks Modbus; its
//! link turns that into the lines of `deltax_contract::signal_lines`, which this family
//! writes and reads. The table is the device's own (`DeviceOptions::signals`): it is sent
//! when the device connects, and the link reports every signal that changes.

use super::{wrong_action, Base};
use crate::profile::ProfileFile;
use crate::table::NoEffect;
use deltax_contract::signal_lines::{
    self, area_name, clean_table, parse_command, parse_report, SignalCommand, ACK, ERROR_PREFIX,
};
use deltax_contract::{
    CommandClass, Completion, DeviceAction, DeviceIdentity, DeviceOptions, DeviceState, EncodeCtx,
    Error, LineClass, Outgoing, ProbeStep, ProfileInfo, Protocol, ReferenceCategory, ReferenceItem,
    Result, SafetySettings, SignalTable, SignalsState,
};

/// One request and its answer take at most a second on the wire; a write is one request.
const WRITE_TIMEOUT_MS: u64 = 3_000;
/// Starting the reading reads every block once: a table over several areas takes longer.
const POLL_TIMEOUT_MS: u64 = 15_000;

pub(crate) struct Signals {
    base: Base<NoEffect, NoEffect>,
}

impl Signals {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        Ok(Self {
            base: Base::new(file)?,
        })
    }
}

fn outgoing(line: String, class: CommandClass, timeout_ms: u64) -> Outgoing {
    Outgoing {
        line,
        completion: Completion::Ack,
        timeout_ms,
        class,
        payload: None,
    }
}

impl Protocol for Signals {
    fn info(&self) -> &ProfileInfo {
        &self.base.info
    }

    fn initial_state(&self) -> DeviceState {
        DeviceState {
            signals: Some(SignalsState::default()),
            ..DeviceState::default()
        }
    }

    fn handshake(&self) -> ProbeStep {
        self.base.handshake()
    }

    fn identify(&self) -> Vec<Outgoing> {
        Vec::new()
    }

    fn on_identity(&self, _identity: &mut DeviceIdentity, _query: &str, _replies: &[String]) {}

    /// The table, then the start of the reading. Both only tell the link what to read:
    /// nothing is written to the device, so they are questions, like every line a
    /// connection sends. A table that cannot be used is sent as it is: the link refuses the
    /// wrong line with the reason, which fails the connection.
    fn on_connect(&self, _safety: &SafetySettings, options: &DeviceOptions) -> Vec<Outgoing> {
        let table = options.signals.clone().unwrap_or_default();
        let table: SignalTable = clean_table(&table).unwrap_or(table);
        let mut lines: Vec<Outgoing> = table
            .signals
            .iter()
            .map(|def| {
                outgoing(
                    signal_lines::def_line(def),
                    CommandClass::Query,
                    WRITE_TIMEOUT_MS,
                )
            })
            .collect();
        lines.push(outgoing(
            signal_lines::poll_line(&table),
            CommandClass::Query,
            POLL_TIMEOUT_MS,
        ));
        lines
    }

    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let DeviceAction::WriteSignal { name, value } = action else {
            return Err(wrong_action(&self.base.info, action));
        };
        let signals = ctx
            .options
            .signals
            .as_ref()
            .map(|table| table.signals.as_slice())
            .unwrap_or_default();
        let Some(def) = signals
            .iter()
            .find(|def| def.name.trim().eq_ignore_ascii_case(name.trim()))
        else {
            return Err(Error::not_found(format!(
                "signal {name} of {}",
                self.base.info.name
            )));
        };
        if !def.area.writable() {
            return Err(Error::unsupported(format!(
                "{} is read only: it is a{} {}",
                def.name.trim(),
                if area_name(def.area).starts_with('i') {
                    "n"
                } else {
                    ""
                },
                area_name(def.area)
            )));
        }
        if !value.is_finite() {
            return Err(Error::invalid(format!(
                "the value for {} is not a number",
                def.name.trim()
            )));
        }
        Ok(vec![outgoing(
            signal_lines::value_line(def.name.trim(), *value),
            CommandClass::Change,
            WRITE_TIMEOUT_MS,
        )])
    }

    fn prepare_raw(&self, line: &str, _ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        let text = line.trim();
        match parse_command(text).map_err(Error::invalid)? {
            SignalCommand::Read { .. } => Ok(outgoing(
                text.to_string(),
                CommandClass::Query,
                WRITE_TIMEOUT_MS,
            )),
            SignalCommand::Define(_) => Ok(outgoing(
                text.to_string(),
                CommandClass::Query,
                WRITE_TIMEOUT_MS,
            )),
            SignalCommand::Write { .. } => Ok(outgoing(
                text.to_string(),
                CommandClass::Change,
                WRITE_TIMEOUT_MS,
            )),
            SignalCommand::Poll { .. } => Ok(outgoing(
                text.to_string(),
                CommandClass::Query,
                POLL_TIMEOUT_MS,
            )),
        }
    }

    fn on_sent(&self, _state: &mut DeviceState, _line: &str) {}

    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let text = line.trim();
        if let Some((name, value)) = parse_report(text) {
            state
                .signals
                .get_or_insert_with(SignalsState::default)
                .values
                .insert(name.to_string(), value);
            // During a command the report is part of its answer; the `Ok` still follows.
            return match in_flight {
                Some(_) => LineClass::Data { done: false },
                None => LineClass::Unsolicited,
            };
        }
        if in_flight.is_none() {
            return LineClass::Unsolicited;
        }
        if text == ACK {
            return LineClass::Ack;
        }
        if let Some(message) = text.strip_prefix(ERROR_PREFIX) {
            return LineClass::Error {
                message: message.trim().to_string(),
            };
        }
        LineClass::Unsolicited
    }

    fn on_complete(&self, _state: &mut DeviceState, _line: &str, _ok: bool) {}

    fn on_uncertain(&self, _state: &mut DeviceState) {}

    /// STOP leaves the outputs as they are: the app cannot know which of them is safe to
    /// drop (a vacuum that holds a part must stay on).
    fn stop_lines(&self) -> Vec<Outgoing> {
        Vec::new()
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        let item = |name: &str, signature: &str, summary: &str, example: &str| ReferenceItem {
            summary_vi: None,
            name: name.to_string(),
            category: ReferenceCategory::DeviceCommand,
            signature: signature.to_string(),
            summary: summary.to_string(),
            example: Some(example.to_string()),
            profile: Some(self.base.info.id.clone()),
        };
        vec![
            item(
                "<signal>=<value>",
                "<signal>=<value>",
                "Write a signal of the device's table (a coil or a holding register). In a program the line <device> <signal>=<value> does the same, and the value is read as #<device>.<signal>.",
                "Lamp=1",
            ),
            item(
                "<signal>?",
                "<signal>?",
                "Read a signal now instead of waiting for the next round of reading.",
                "Weight?",
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileRegistry;
    use deltax_contract::{CommandOrigin, ProfileSource, SignalArea, SignalData, SignalDef};
    use std::sync::Arc;

    fn protocol() -> Arc<dyn Protocol> {
        ProfileRegistry::builtin().get("modbus-io").unwrap()
    }

    fn options() -> DeviceOptions {
        let def = |name: &str, area, address, data| SignalDef {
            name: name.into(),
            area,
            address,
            data,
            scale: None,
        };
        DeviceOptions {
            signals: Some(SignalTable {
                poll_ms: 50,
                low_word_first: true,
                signals: vec![
                    def("Ready", SignalArea::DiscreteInput, 0, SignalData::Bit),
                    def("Lamp", SignalArea::Coil, 4, SignalData::U16),
                    def("Speed", SignalArea::HoldingRegister, 10, SignalData::I16),
                ],
            }),
            ..DeviceOptions::default()
        }
    }

    fn encode(action: DeviceAction) -> Result<Vec<Outgoing>> {
        let protocol = protocol();
        let (state, safety, options) = (
            protocol.initial_state(),
            SafetySettings::default(),
            options(),
        );
        protocol.encode(
            &action,
            &EncodeCtx {
                state: &state,
                safety: &safety,
                options: &options,
                origin: &CommandOrigin::Manual,
                now_s: 0.0,
                baud: None,
            },
        )
    }

    #[test]
    fn connecting_sends_the_table_then_starts_the_reading() {
        let lines: Vec<String> = protocol()
            .on_connect(&SafetySettings::default(), &options())
            .into_iter()
            .map(|out| out.line)
            .collect();
        assert_eq!(
            lines,
            [
                "DEF Ready discrete 0 bit",
                // A coil is a bit, whatever the table says.
                "DEF Lamp coil 4 bit",
                "DEF Speed holding 10 i16",
                "POLL 50 low",
            ]
        );
        // No table yet: the device still connects.
        let lines = protocol().on_connect(&SafetySettings::default(), &DeviceOptions::default());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].line, "POLL 100");
        assert!(protocol().handshake().send.is_empty());
    }

    #[test]
    fn reports_become_the_state_and_answers_end_commands() {
        let protocol = protocol();
        let mut state = protocol.initial_state();
        assert_eq!(
            protocol.on_line(&mut state, None, "Ready=1"),
            LineClass::Unsolicited
        );
        assert_eq!(
            protocol.on_line(&mut state, Some("Speed=12"), "Speed=12"),
            LineClass::Data { done: false }
        );
        assert_eq!(
            protocol.on_line(&mut state, Some("Speed=12"), "Ok"),
            LineClass::Ack
        );
        assert_eq!(
            protocol.on_line(
                &mut state,
                Some("Lamp=1"),
                "Error: writing Lamp: exception 2"
            ),
            LineClass::Error {
                message: "writing Lamp: exception 2".into()
            }
        );
        let values = &state.signals.as_ref().unwrap().values;
        assert_eq!(values.get("Ready"), Some(&1.0));
        assert_eq!(values.get("Speed"), Some(&12.0));
        // An acknowledgement nobody waits for changes nothing.
        assert_eq!(
            protocol.on_line(&mut state, None, "Ok"),
            LineClass::Unsolicited
        );
    }

    #[test]
    fn a_signal_is_written_by_its_name() {
        let lines = encode(DeviceAction::WriteSignal {
            name: "lamp".into(),
            value: 1.0,
        })
        .unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].line, "Lamp=1");
        assert_eq!(lines[0].completion, Completion::Ack);
        assert_eq!(lines[0].class, CommandClass::Change);

        let read_only = encode(DeviceAction::WriteSignal {
            name: "Ready".into(),
            value: 1.0,
        })
        .unwrap_err();
        assert!(
            read_only.message.contains("read only"),
            "{}",
            read_only.message
        );
        let unknown = encode(DeviceAction::WriteSignal {
            name: "Pump".into(),
            value: 1.0,
        })
        .unwrap_err();
        assert_eq!(unknown.code, deltax_contract::ErrorCode::NotFound);
        assert!(encode(DeviceAction::Home).is_err());
    }

    #[test]
    fn raw_lines_are_checked_before_they_are_sent() {
        let protocol = protocol();
        let (state, safety, options) = (
            protocol.initial_state(),
            SafetySettings::default(),
            options(),
        );
        let ctx = EncodeCtx {
            state: &state,
            safety: &safety,
            options: &options,
            origin: &CommandOrigin::Manual,
            now_s: 0.0,
            baud: None,
        };
        assert_eq!(
            protocol.prepare_raw(" Speed? ", &ctx).unwrap().class,
            CommandClass::Query
        );
        assert_eq!(
            protocol.prepare_raw("Lamp=1", &ctx).unwrap().class,
            CommandClass::Change
        );
        assert!(protocol.prepare_raw("G28", &ctx).is_err());
        assert!(protocol.stop_lines().is_empty());
        assert_eq!(protocol.reference().len(), 2);
    }
}
