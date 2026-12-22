//! Line-level helpers shared by every family: tokenising a command line, formatting numbers
//! for the wire and reading the reply shapes the firmwares use.

use deltax_contract::{Error, Position, Result};

/// One word after the command name: `X10.5`, `P`, `I0`, or a bare number (`200`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    /// Upper-cased leading letter; `None` for a bare number or anything else.
    pub letter: Option<char>,
    /// Finite number after the letter (or the whole token when there is no letter).
    pub value: Option<f64>,
    /// The token as written.
    pub text: String,
}

/// A command line split for interpretation; what goes on the wire is [`command_text`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Parsed {
    /// Canonical command name: `G01`/`g1` → `G1`, `M03` → `M3`; text commands unchanged.
    pub head: String,
    /// For `Key:value` text commands (`FEEDBACK:done`), the key with its colon (`FEEDBACK:`).
    pub key: Option<String>,
    /// Words after the command name joined by single spaces (comment removed).
    pub rest: String,
    pub words: Vec<Word>,
}

impl Parsed {
    /// Value of the first word with this letter that carries a number.
    pub fn value(&self, letter: char) -> Option<f64> {
        self.words
            .iter()
            .find(|w| w.letter == Some(letter) && w.value.is_some())
            .and_then(|w| w.value)
    }

    /// A word with this letter is present (with or without a number).
    pub fn has(&self, letter: char) -> bool {
        self.words.iter().any(|w| w.letter == Some(letter))
    }

    /// The number of the first word, whatever its letter (`M311 200`, `M317 T500`).
    pub fn first_number(&self) -> Option<f64> {
        self.words.first().and_then(|w| w.value)
    }

    /// The command is a G or M code (not a text command such as `Position`).
    pub fn is_code(&self) -> bool {
        let mut chars = self.head.chars();
        matches!(chars.next(), Some('G' | 'M'))
            && !chars.as_str().is_empty()
            && chars.all(|c| c.is_ascii_digit())
    }

    /// The name starts like a G or M code but is not one (`G1.0`, `G01,X5`, `M3=1`). What a
    /// firmware makes of such a name cannot be known, so it cannot be checked either.
    pub fn is_garbled_code(&self) -> bool {
        is_code(&self.head) && !self.is_code()
    }

    /// A word with this letter is present but has no usable number (`Xabc`, `X`).
    #[cfg(test)]
    pub fn malformed(&self, letter: char) -> bool {
        self.words
            .iter()
            .any(|w| w.letter == Some(letter) && w.value.is_none())
    }
}

/// Canonical form of a command name. G/M codes lose their leading zeros and are upper-cased
/// (the firmwares want upper case; classifying lower case the same way keeps the safety
/// gates on). Text commands are case-sensitive and returned unchanged.
pub(crate) fn canonical_head(token: &str) -> String {
    let mut chars = token.chars();
    if let Some(first) = chars.next() {
        let digits = chars.as_str();
        if matches!(first, 'G' | 'g' | 'M' | 'm')
            && !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            let trimmed = digits.trim_start_matches('0');
            let number = if trimmed.is_empty() { "0" } else { trimmed };
            return format!("{}{}", first.to_ascii_uppercase(), number);
        }
    }
    token.to_string()
}

fn finite(text: &str) -> Option<f64> {
    // Only plain decimals: the firmwares do not read exponents, `inf` or `nan`.
    if text.is_empty()
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
    {
        return None;
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A G or M code: `G1`, `m03`, `G01X10` (a letter G or M followed by a digit).
fn is_code(token: &str) -> bool {
    let mut bytes = token.bytes();
    matches!(bytes.next(), Some(b'G' | b'g' | b'M' | b'm'))
        && bytes.next().is_some_and(|b| b.is_ascii_digit())
}

/// The sequence number of a program line: `N10`.
fn is_sequence_number(token: &str) -> bool {
    let mut chars = token.chars();
    matches!(chars.next(), Some('N' | 'n'))
        && !chars.as_str().is_empty()
        && chars.all(|c| c.is_ascii_digit())
}

/// The part of a typed line that is the command. A G/M-code line ends at its `;` comment, so
/// the device receives exactly the words that were checked; text commands may contain a
/// semicolon (`PSWD:a;b`) and are kept whole. A line that is only a comment holds nothing.
/// The sequence number in front of a G/M code (`N10 G01 X100`) belongs to the program, not
/// to the command, and is left out as well.
pub(crate) fn command_text(line: &str) -> &str {
    let mut text = line.trim();
    if text.starts_with(';') {
        return "";
    }
    let mut tokens = text.split_whitespace();
    let mut first = tokens.next().unwrap_or("");
    if is_sequence_number(first) {
        if let Some(second) = tokens.next().filter(|token| is_code(token)) {
            text = text[first.len()..].trim_start();
            first = second;
        }
    }
    if is_code(first) {
        text.split(';').next().unwrap_or("").trim()
    } else {
        text
    }
}

/// `G01X10` → (`G01`, `X10`): the name of a G/M code ends where its number ends, whether or
/// not a space follows. Classifying the glued form like the spaced one keeps the safety
/// gates on for firmwares that accept it.
pub(crate) fn split_code(token: &str) -> (&str, Option<&str>) {
    if !is_code(token) {
        return (token, None);
    }
    let end = token[1..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(token.len(), |at| at + 1);
    match token[end..].chars().next() {
        Some(next) if next.is_ascii_alphabetic() => (&token[..end], Some(&token[end..])),
        _ => (token, None),
    }
}

/// Split a command line. `None` when it holds no command (empty or comment only).
pub(crate) fn parse(line: &str) -> Option<Parsed> {
    let mut tokens = command_text(line).split_whitespace();
    let first = tokens.next()?;
    let (name, glued) = split_code(first);
    let head = canonical_head(name);
    let key = first
        .find(':')
        .filter(|at| *at > 0)
        .map(|at| first[..=at].to_string());
    let words: Vec<Word> = glued
        .into_iter()
        .chain(tokens)
        .map(|token| {
            let first = token.chars().next().unwrap_or(' ');
            if first.is_ascii_alphabetic() {
                Word {
                    letter: Some(first.to_ascii_uppercase()),
                    value: finite(&token[first.len_utf8()..]),
                    text: token.to_string(),
                }
            } else {
                Word {
                    letter: None,
                    value: finite(token),
                    text: token.to_string(),
                }
            }
        })
        .collect();
    let rest = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Some(Parsed {
        head,
        key,
        rest,
        words,
    })
}

/// Check a line before it may go on the wire and return the text to send: one printable
/// line within the length limit, without the comment of a G/M-code line.
pub(crate) fn check_wire_line(line: &str, max_len: usize) -> Result<&str> {
    check_text(command_text(line), max_len)
}

/// The same check for a device whose language is not known: the line goes out exactly as
/// typed, only the white space around it is removed.
pub(crate) fn check_verbatim_line(line: &str, max_len: usize) -> Result<&str> {
    check_text(line.trim(), max_len)
}

fn check_text(text: &str, max_len: usize) -> Result<&str> {
    if text.is_empty() {
        return Err(Error::invalid("empty command line"));
    }
    if text.chars().any(|c| c.is_control()) {
        return Err(Error::invalid(
            "a command must be a single line without control characters",
        ));
    }
    let len = text.chars().count();
    if len > max_len {
        return Err(Error::invalid(format!(
            "line is {len} characters long; this device accepts at most {max_len}"
        )));
    }
    Ok(text)
}

/// A coordinate for the wire: rounded to 0.001, no trailing zeros, never `-0`.
pub(crate) fn fmt(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let mut text = format!("{rounded:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// A whole number for the wire (motion words on firmwares that take integers).
pub(crate) fn fmt_int(value: f64) -> String {
    format!("{}", value.round() as i64)
}

/// Round to the wire resolution (0.001).
pub(crate) fn round3(value: f64) -> f64 {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// Read a position reply in either documented shape:
/// `x,y,z[,w[,u[,v]]]` (Delta X 3, `G93`) or `X.. Y.. Z.. [W..] [U..] [V..]` (X1/X2/XS).
pub(crate) fn parse_position(line: &str) -> Option<Position> {
    let text = line.trim();
    if text.contains(',') {
        let values: Vec<f64> = text
            .split(',')
            .map(|part| finite(part.trim()))
            .collect::<Option<_>>()?;
        if !(3..=6).contains(&values.len()) {
            return None;
        }
        return Some(Position {
            x: values[0],
            y: values[1],
            z: values[2],
            w: values.get(3).copied(),
            u: values.get(4).copied(),
            v: values.get(5).copied(),
        });
    }
    let mut slots: [Option<f64>; 6] = [None; 6];
    let mut count = 0;
    for token in text.split_whitespace() {
        let letter = token.chars().next()?.to_ascii_uppercase();
        let slot = "XYZWUV".find(letter)?;
        if slots[slot].is_some() {
            return None;
        }
        slots[slot] = Some(finite(&token[1..])?);
        count += 1;
    }
    if count < 3 {
        return None;
    }
    Some(Position {
        x: slots[0]?,
        y: slots[1]?,
        z: slots[2]?,
        w: slots[3],
        u: slots[4],
        v: slots[5],
    })
}

/// An input report from the controller (I or A) or the tool flange (TI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct IoReport {
    pub flange: bool,
    pub analog: bool,
    pub index: u8,
    pub value: f64,
}

pub(crate) fn parse_io(line: &str) -> Option<IoReport> {
    let mut tokens = line.split_whitespace();
    let pin = tokens.next()?;
    let value = tokens.next()?;
    if tokens.next().is_some() {
        return None;
    }
    let (flange, analog, digits) = if let Some(index) = pin.strip_prefix("TI") {
        (true, false, index)
    } else if let Some(index) = pin.strip_prefix('I') {
        (false, false, index)
    } else {
        (false, true, pin.strip_prefix('A')?)
    };
    let index = digits.parse::<u8>().ok()?;
    let value = finite(value.strip_prefix('V')?)?;
    Some(IoReport {
        flange,
        analog,
        index,
        value,
    })
}

/// `KEY:value` pairs separated by spaces (`M:1 S:31.83 R:0`, `F:1500 A:15000 …`).
pub(crate) fn parse_pairs(line: &str) -> Vec<(String, String)> {
    line.split_whitespace()
        .filter_map(|token| {
            let (key, value) = token.split_once(':')?;
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

/// Number stored under `key` in a `KEY:value` line.
pub(crate) fn pair_number(pairs: &[(String, String)], key: &str) -> Option<f64> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| finite(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_heads() {
        let cases = [
            ("G01", "G1"),
            ("G1", "G1"),
            ("g1", "G1"),
            ("G00", "G0"),
            ("G0", "G0"),
            ("M03", "M3"),
            ("m5", "M5"),
            ("M9", "M9"),
            ("M317", "M317"),
            ("IsDelta", "IsDelta"),
            ("Position", "Position"),
            ("Emergency:Stop", "Emergency:Stop"),
            ("Monday", "Monday"),
            ("G", "G"),
        ];
        for (input, expected) in cases {
            assert_eq!(canonical_head(input), expected, "{input}");
        }
    }

    #[test]
    fn parses_words() {
        let p = parse("  g01 X10.5 y-3 Z F200 ; comment X99").unwrap();
        assert_eq!(p.head, "G1");
        assert_eq!(p.rest, "X10.5 y-3 Z F200");
        assert_eq!(p.value('X'), Some(10.5));
        assert_eq!(p.value('Y'), Some(-3.0));
        assert!(p.has('Z') && p.malformed('Z'));
        assert_eq!(p.value('F'), Some(200.0));
        assert!(!p.has('W'));

        let p = parse("M311 -200").unwrap();
        assert_eq!(p.first_number(), Some(-200.0));
        let p = parse("M317 T500").unwrap();
        assert_eq!(p.first_number(), Some(500.0));
        let p = parse("FEEDBACK:done").unwrap();
        assert_eq!(p.key.as_deref(), Some("FEEDBACK:"));
        assert!(parse("   ").is_none());
        assert!(parse("; only a comment").is_none());
        // Exponents and non-numbers are not numbers for the firmware.
        assert!(parse("G1 X1e3").unwrap().malformed('X'));
        assert!(parse("G1 Xnan").unwrap().malformed('X'));
    }

    #[test]
    fn formats_numbers() {
        let cases = [
            (10.0, "10"),
            (-360.0, "-360"),
            (0.1, "0.1"),
            (12.3456, "12.346"),
            (-0.0001, "0"),
            (0.0005, "0.001"),
            (-291.28, "-291.28"),
            (1234.5, "1234.5"),
        ];
        for (value, expected) in cases {
            assert_eq!(fmt(value), expected, "{value}");
        }
        assert_eq!(fmt_int(99.6), "100");
        assert_eq!(round3(1.00049), 1.0);
    }

    #[test]
    fn reads_both_position_shapes() {
        // Samples from docs/reference/devices/robot-useful-commands.md and robot-x2.md.
        let p = parse_position("31.00,43.00,-291.00").unwrap();
        assert_eq!((p.x, p.y, p.z, p.w), (31.0, 43.0, -291.0, None));
        let p = parse_position("31, 43, -270").unwrap();
        assert_eq!((p.x, p.y, p.z), (31.0, 43.0, -270.0));
        let p = parse_position("X30.4 Y90 Z-800 W50 U90").unwrap();
        assert_eq!(
            (p.x, p.y, p.z, p.w, p.u, p.v),
            (30.4, 90.0, -800.0, Some(50.0), Some(90.0), None)
        );
        let p = parse_position("X0.5 Y1.2 Z-2.2").unwrap();
        assert_eq!((p.x, p.y, p.z), (0.5, 1.2, -2.2));
        let p = parse_position("1,2,3,4,5,6").unwrap();
        assert_eq!((p.w, p.u, p.v), (Some(4.0), Some(5.0), Some(6.0)));
        for bad in [
            "Ok",
            "111",
            "1,2",
            "1,2,3,4,5,6,7",
            "X1 Y2",
            "X1 X2 Z3",
            "a,b,c",
            "I0 V1",
            "",
        ] {
            assert!(parse_position(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_io_reports() {
        assert_eq!(
            parse_io("I0 V1"),
            Some(IoReport {
                flange: false,
                analog: false,
                index: 0,
                value: 1.0
            })
        );
        assert_eq!(
            parse_io("A1 V512"),
            Some(IoReport {
                flange: false,
                analog: true,
                index: 1,
                value: 512.0
            })
        );
        assert!(parse_io("TI0 V1").unwrap().flange);
        for bad in [
            "TA0 V1",
            "I0",
            "I0 F1 V50.00",
            "O1 V1",
            "Ok",
            "P0:5.32",
            "I V1",
        ] {
            assert!(parse_io(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_pairs() {
        let pairs = parse_pairs("M:1 C:2 S:10.24 R:1 T:500");
        assert_eq!(pair_number(&pairs, "M"), Some(1.0));
        assert_eq!(pair_number(&pairs, "T"), Some(500.0));
        assert_eq!(pair_number(&pairs, "S"), Some(10.24));
        assert_eq!(pair_number(&pairs, "Z"), None);
    }

    #[test]
    fn wire_line_checks() {
        assert_eq!(check_wire_line("  G28 ", 79).unwrap(), "G28");
        assert!(check_wire_line("", 79).is_err());
        assert!(check_wire_line("G28\nG1 X0", 79).is_err());
        assert!(check_wire_line(&"X".repeat(80), 79).is_err());
        assert!(check_wire_line(&"X".repeat(79), 79).is_ok());
        // The comment of a G/M-code line stays here; a text command is sent whole.
        assert_eq!(
            check_wire_line("G01 Z-350 ; then X500", 79).unwrap(),
            "G01 Z-350"
        );
        assert_eq!(check_wire_line("PSWD:a;b c", 79).unwrap(), "PSWD:a;b c");
        assert!(check_wire_line("; only a comment", 79).is_err());
        let long_comment = format!("G28 ;{}", "x".repeat(100));
        assert_eq!(check_wire_line(&long_comment, 79).unwrap(), "G28");
    }

    #[test]
    fn glued_codes_are_read_like_spaced_ones() {
        let p = parse("G01X10").unwrap();
        assert_eq!((p.head.as_str(), p.rest.as_str()), ("G1", "X10"));
        assert_eq!(p.value('X'), Some(10.0));
        assert!(p.is_code());
        let p = parse("m317T500").unwrap();
        assert_eq!((p.head.as_str(), p.first_number()), ("M317", Some(500.0)));
        let p = parse("M315P").unwrap();
        assert_eq!((p.head.as_str(), p.rest.as_str()), ("M315", "P"));
        // Glued words are not guessed at: the word is unusable and a move line is refused.
        let p = parse("G01X10Y20 Z-300").unwrap();
        assert_eq!(p.head, "G1");
        assert!(p.malformed('X') && !p.has('Y'));
        assert_eq!(p.value('Z'), Some(-300.0));
        // Not a code followed by a word.
        for line in [
            "G1.5 X1",
            "MainboardVersion",
            "Position",
            "Emergency:Stop",
            "G",
            "M",
        ] {
            let p = parse(line).unwrap();
            assert!(!p.is_code(), "{line}");
            assert_eq!(p.head, line.split(' ').next().unwrap(), "{line}");
        }
        assert!(parse("G28").unwrap().is_code());
        assert!(parse("m5").unwrap().is_code());
    }

    #[test]
    fn garbled_codes_are_told_apart() {
        for line in ["G1.5 X1", "G01,X5", "M3=1", "g1.0", "G2-"] {
            assert!(parse(line).unwrap().is_garbled_code(), "{line}");
        }
        for line in [
            "G1 X1",
            "G01X5",
            "M03",
            "Position",
            "Gcode",
            "MainboardVersion",
            "G",
            "M:1",
        ] {
            assert!(!parse(line).unwrap().is_garbled_code(), "{line}");
        }
    }

    #[test]
    fn sequence_numbers_are_not_part_of_the_command() {
        assert_eq!(
            command_text("N10 G01 X100 Y-100 Z-300"),
            "G01 X100 Y-100 Z-300"
        );
        assert_eq!(command_text("  n5   M03 ; on"), "M03");
        assert_eq!(command_text("N20 G01X5"), "G01X5");
        assert_eq!(parse("N10 G01 X100").unwrap().head, "G1");
        assert_eq!(check_wire_line("N10 G28", 79).unwrap(), "G28");
        // Only in front of a G/M code: anything else is sent as typed.
        for line in [
            "N10",
            "N10 Position",
            "N10 #100 = 0",
            "Name G1",
            "N1x G1 X5",
            "N G1 X5",
        ] {
            assert_eq!(command_text(line), line, "{line}");
        }
    }
}
