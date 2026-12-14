//! The text lines a PLC or I/O module is spoken to in.
//!
//! A Modbus device has no text of its own. Its link (`deltax-link`) turns it into a device
//! that speaks lines, so that it is a device like any other: it has a console, a log, a
//! command at a time and a place in the cell's faults. The protocol (`deltax-protocol`)
//! writes these lines and reads the answers; this module is the one place both agree on.
//!
//! ```text
//! DEF Ready discrete 0 bit        define a signal            -> Ok
//! DEF Speed holding 10 u16 0.1    … with a scale             -> Ok
//! POLL 100                        read them every 100 ms     -> Ready=0 … then Ok
//! POLL 100 low                    … 32-bit values low word first
//! Speed=12.5                      write a signal             -> Speed=12.5 then Ok
//! Speed?                          read a signal now          -> Speed=12.5 then Ok
//! Ready=1                         (from the link) a signal changed
//! Error: <text>                   the line was refused
//! ```

use crate::error::{Error, Result};
use crate::types::{SignalArea, SignalData, SignalDef, SignalTable};

/// A virtual power source, with no equivalent physical link or arc output.
pub const WELDER_SIM: &str = "welder-sim";

pub fn welder_signals() -> SignalTable {
    use SignalArea::{Coil, DiscreteInput};
    SignalTable {
        signals: [
            ("Ready", DiscreteInput, 0),
            ("Fault", DiscreteInput, 1),
            ("ArcOn", DiscreteInput, 2),
            ("TestFault", Coil, 0),
        ]
        .into_iter()
        .map(|(name, area, address)| SignalDef {
            name: name.into(),
            area,
            address,
            data: SignalData::Bit,
            scale: None,
        })
        .collect(),
        ..SignalTable::default()
    }
}

/// The line that ends a command that was done.
pub const ACK: &str = "Ok";
/// How a refused line starts.
pub const ERROR_PREFIX: &str = "Error:";

/// Shortest and longest time between two reads of the signals, ms.
pub const POLL_MS_MIN: u32 = 20;
pub const POLL_MS_MAX: u32 = 10_000;
/// Most signals one device has.
pub const MAX_SIGNALS: usize = 256;

fn area_word(area: SignalArea) -> &'static str {
    match area {
        SignalArea::Coil => "coil",
        SignalArea::DiscreteInput => "discrete",
        SignalArea::HoldingRegister => "holding",
        SignalArea::InputRegister => "input",
    }
}

fn data_word(data: SignalData) -> &'static str {
    match data {
        SignalData::Bit => "bit",
        SignalData::U16 => "u16",
        SignalData::I16 => "i16",
        SignalData::U32 => "u32",
        SignalData::I32 => "i32",
        SignalData::F32 => "f32",
    }
}

/// What the area is called in messages.
pub fn area_name(area: SignalArea) -> &'static str {
    match area {
        SignalArea::Coil => "coil",
        SignalArea::DiscreteInput => "discrete input",
        SignalArea::HoldingRegister => "holding register",
        SignalArea::InputRegister => "input register",
    }
}

/// A signal name: a letter, then letters, digits and `_`, at most 32.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 32
}

/// A signal as it is used: the kind of data a bit area holds is always a bit, a register
/// never is, a scale of 1 is no scale. Errors name what is wrong.
pub fn clean_signal(def: &SignalDef) -> Result<SignalDef> {
    let name = def.name.trim();
    if !valid_name(name) {
        return Err(Error::invalid(format!(
            "\"{name}\" is not a signal name: use a letter, then letters, digits and _ (at most 32)"
        )));
    }
    // `#io0.Connected` and `#io0.Simulated` are the device's own: a signal of that name
    // could never be read.
    if name.eq_ignore_ascii_case("connected") {
        return Err(Error::invalid(
            "a signal cannot be called Connected: that name says whether the device is connected",
        ));
    }
    if name.eq_ignore_ascii_case("simulated") {
        return Err(Error::invalid(
            "a signal cannot be called Simulated: that name says whether the device is a simulator",
        ));
    }
    let data = match (def.area.is_bit(), def.data) {
        (true, _) => SignalData::Bit,
        (false, SignalData::Bit) => SignalData::U16,
        (false, data) => data,
    };
    if def.address as u32 + data.words() as u32 > 0x1_0000 {
        return Err(Error::invalid(format!(
            "{name}: address {} is past the last address (65535)",
            def.address
        )));
    }
    let scale = match def.scale {
        Some(scale) if !scale.is_finite() || scale == 0.0 => {
            return Err(Error::invalid(format!(
                "{name}: the scale must be a number other than 0"
            )))
        }
        Some(scale) if data == SignalData::Bit || scale == 1.0 => {
            let _ = scale;
            None
        }
        other => other,
    };
    Ok(SignalDef {
        name: name.to_string(),
        area: def.area,
        address: def.address,
        data,
        scale,
    })
}

/// A whole table as it is used: every signal cleaned, names unique (case ignored), the
/// reading period inside its limits.
pub fn clean_table(table: &SignalTable) -> Result<SignalTable> {
    if table.signals.len() > MAX_SIGNALS {
        return Err(Error::invalid(format!(
            "a device has at most {MAX_SIGNALS} signals"
        )));
    }
    let mut signals: Vec<SignalDef> = Vec::with_capacity(table.signals.len());
    for def in &table.signals {
        let def = clean_signal(def)?;
        if signals
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(&def.name))
        {
            return Err(Error::invalid(format!(
                "two signals are called {}",
                def.name
            )));
        }
        signals.push(def);
    }
    Ok(SignalTable {
        poll_ms: table.poll_ms.clamp(POLL_MS_MIN, POLL_MS_MAX),
        low_word_first: table.low_word_first,
        signals,
    })
}

/// `DEF Ready discrete 0 bit`
pub fn def_line(def: &SignalDef) -> String {
    let mut line = format!(
        "DEF {} {} {} {}",
        def.name,
        area_word(def.area),
        def.address,
        data_word(def.data)
    );
    if let Some(scale) = def.scale {
        line.push_str(&format!(" {scale}"));
    }
    line
}

/// `POLL 100` or `POLL 100 low`
pub fn poll_line(table: &SignalTable) -> String {
    if table.low_word_first {
        format!("POLL {} low", table.poll_ms)
    } else {
        format!("POLL {}", table.poll_ms)
    }
}

/// `Speed=12.5`: a write when the app sends it, a report when the link does.
pub fn value_line(name: &str, value: f64) -> String {
    format!("{name}={value}")
}

/// `Speed?`
pub fn read_line(name: &str) -> String {
    format!("{name}?")
}

/// One line of the language, as the link reads what the app sent.
#[derive(Clone, Debug, PartialEq)]
pub enum SignalCommand {
    Define(SignalDef),
    Poll { ms: u32, low_word_first: bool },
    Write { name: String, value: f64 },
    Read { name: String },
}

/// Read a line the app sent. The error is the text to answer after [`ERROR_PREFIX`].
pub fn parse_command(line: &str) -> std::result::Result<SignalCommand, String> {
    let line = line.trim();
    let mut words = line.split_whitespace();
    let first = words.next().ok_or("an empty line")?;
    if first.eq_ignore_ascii_case("DEF") {
        let usage =
            "DEF <name> <coil|discrete|holding|input> <address> <bit|u16|i16|u32|i32|f32> [scale]";
        let name = words.next().ok_or(usage)?;
        let area = match words.next().ok_or(usage)?.to_ascii_lowercase().as_str() {
            "coil" => SignalArea::Coil,
            "discrete" => SignalArea::DiscreteInput,
            "holding" => SignalArea::HoldingRegister,
            "input" => SignalArea::InputRegister,
            other => return Err(format!("\"{other}\" is not an area: {usage}")),
        };
        let address = words
            .next()
            .ok_or(usage)?
            .parse::<u16>()
            .map_err(|_| "the address must be a number from 0 to 65535".to_string())?;
        let data = match words.next().ok_or(usage)?.to_ascii_lowercase().as_str() {
            "bit" => SignalData::Bit,
            "u16" => SignalData::U16,
            "i16" => SignalData::I16,
            "u32" => SignalData::U32,
            "i32" => SignalData::I32,
            "f32" => SignalData::F32,
            other => return Err(format!("\"{other}\" is not a kind of data: {usage}")),
        };
        let scale = match words.next() {
            Some(text) => Some(
                text.parse::<f64>()
                    .map_err(|_| "the scale must be a number".to_string())?,
            ),
            None => None,
        };
        let def = SignalDef {
            name: name.to_string(),
            area,
            address,
            data,
            scale,
        };
        return clean_signal(&def)
            .map(SignalCommand::Define)
            .map_err(|e| e.message);
    }
    if first.eq_ignore_ascii_case("POLL") {
        let ms = words
            .next()
            .and_then(|text| text.parse::<u32>().ok())
            .ok_or("POLL <milliseconds> [low]")?;
        let low_word_first = match words.next() {
            None => false,
            Some(word) if word.eq_ignore_ascii_case("low") => true,
            Some(_) => return Err("POLL <milliseconds> [low]".into()),
        };
        return Ok(SignalCommand::Poll {
            ms: ms.clamp(POLL_MS_MIN, POLL_MS_MAX),
            low_word_first,
        });
    }
    if let Some((name, value)) = line.split_once('=') {
        let name = name.trim();
        let value = value.trim();
        if valid_name(name) {
            let value = match value.to_ascii_lowercase().as_str() {
                "on" | "true" => 1.0,
                "off" | "false" => 0.0,
                text => text
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("\"{value}\" is not a number"))?,
            };
            return Ok(SignalCommand::Write {
                name: name.to_string(),
                value,
            });
        }
    }
    if let Some(name) = line.strip_suffix('?') {
        let name = name.trim();
        if valid_name(name) {
            return Ok(SignalCommand::Read {
                name: name.to_string(),
            });
        }
    }
    Err(format!(
        "\"{line}\" is not understood: write <signal>=<value> to set a signal, <signal>? to read it"
    ))
}

/// A line the link sent that says what a signal is: `Ready=1`.
pub fn parse_report(line: &str) -> Option<(&str, f64)> {
    let (name, value) = line.trim().split_once('=')?;
    if !valid_name(name) {
        return None;
    }
    let value = value.parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some((name, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str, area: SignalArea, address: u16, data: SignalData) -> SignalDef {
        SignalDef {
            name: name.into(),
            area,
            address,
            data,
            scale: None,
        }
    }

    #[test]
    fn what_the_protocol_writes_the_link_reads() {
        let mut speed = def("Speed", SignalArea::HoldingRegister, 10, SignalData::I32);
        speed.scale = Some(0.1);
        for signal in [
            def("Ready", SignalArea::DiscreteInput, 0, SignalData::Bit),
            def("Valve_2", SignalArea::Coil, 65535, SignalData::Bit),
            def("Weight", SignalArea::InputRegister, 3, SignalData::F32),
            speed,
        ] {
            assert_eq!(
                parse_command(&def_line(&signal)),
                Ok(SignalCommand::Define(signal))
            );
        }
        let table = SignalTable {
            poll_ms: 50,
            low_word_first: true,
            signals: vec![],
        };
        assert_eq!(poll_line(&table), "POLL 50 low");
        assert_eq!(
            parse_command("POLL 50 low"),
            Ok(SignalCommand::Poll {
                ms: 50,
                low_word_first: true
            })
        );
        assert_eq!(
            parse_command("poll 1"),
            Ok(SignalCommand::Poll {
                ms: POLL_MS_MIN,
                low_word_first: false
            })
        );
        assert_eq!(value_line("Speed", 12.5), "Speed=12.5");
        assert_eq!(value_line("Ready", 1.0), "Ready=1");
        assert_eq!(
            parse_command("Speed = 12.5"),
            Ok(SignalCommand::Write {
                name: "Speed".into(),
                value: 12.5
            })
        );
        assert_eq!(
            parse_command("Valve=on"),
            Ok(SignalCommand::Write {
                name: "Valve".into(),
                value: 1.0
            })
        );
        assert_eq!(
            parse_command(&read_line("Speed")),
            Ok(SignalCommand::Read {
                name: "Speed".into()
            })
        );
        assert_eq!(parse_report("Speed=-12.5"), Some(("Speed", -12.5)));
        assert_eq!(parse_report("Ok"), None);
        assert_eq!(parse_report("Speed=fast"), None);
        assert_eq!(parse_report("1x=2"), None);
    }

    #[test]
    fn wrong_lines_say_what_is_wrong() {
        for line in [
            "",
            "G28",
            "Speed=fast",
            "DEF",
            "DEF X coil",
            "DEF X tank 0 bit",
            "DEF 9 coil 0 bit",
            "POLL",
            "POLL 5 high",
        ] {
            assert!(parse_command(line).is_err(), "{line}");
        }
        assert!(parse_command("DEF Big holding 65535 u32")
            .unwrap_err()
            .contains("past the last address"));
    }

    #[test]
    fn a_table_is_cleaned_before_it_is_used() {
        let mut scaled = def("Level", SignalArea::InputRegister, 0, SignalData::Bit);
        scaled.scale = Some(1.0);
        let table = SignalTable {
            poll_ms: 1,
            low_word_first: false,
            signals: vec![def(" Start ", SignalArea::Coil, 0, SignalData::U32), scaled],
        };
        let clean = clean_table(&table).unwrap();
        assert_eq!(clean.poll_ms, POLL_MS_MIN);
        assert_eq!(clean.signals[0].name, "Start");
        assert_eq!(clean.signals[0].data, SignalData::Bit);
        assert_eq!(clean.signals[1].data, SignalData::U16);
        assert_eq!(clean.signals[1].scale, None);

        let twice = SignalTable {
            signals: vec![
                def("Start", SignalArea::Coil, 0, SignalData::Bit),
                def("start", SignalArea::Coil, 1, SignalData::Bit),
            ],
            ..SignalTable::default()
        };
        assert!(clean_table(&twice)
            .unwrap_err()
            .message
            .contains("two signals"));
        let bad = SignalTable {
            signals: vec![def("my signal", SignalArea::Coil, 0, SignalData::Bit)],
            ..SignalTable::default()
        };
        assert!(clean_table(&bad).is_err());
    }
}
