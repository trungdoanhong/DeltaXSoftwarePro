//! Reader for the legacy app's `settings.ini`, written by Qt's `QSettings` in INI format.
//!
//! This is not a generic INI parser: it follows Qt's reader rule for rule, because the file
//! is only "INI-like". What Qt does and this reader reproduces:
//!
//! - `[General]` holds keys without a group; `[%General]` is a real group named `General`;
//!   any other `[Group]` prefixes its keys with `Group/`.
//! - Keys are percent-encoded (`%20`, `%U4E2D`) and use `\` for the group separator `/`.
//! - Values may be quoted, continue on the next line after a trailing `\`, and use the
//!   escapes `\n \t \" \\ \xNNNN \NNN` (octal) …; a `;` outside quotes starts a comment.
//! - Unquoted commas make a list.
//! - A leading `@` marks a typed value: `@ByteArray(...)`, `@String(...)`, `@Variant(...)`
//!   (Qt binary data), `@DateTime(...)`, `@Rect(x y w h)`, `@Size(w h)`, `@Point(x y)`,
//!   `@Invalid()`; `@@` is a literal `@`.
//! - Qt 5 writes non-ASCII text as `\x` escapes, Qt 6 writes UTF-8; both are read. A file
//!   that is not UTF-8 (edited by hand in an old editor) is read as Latin-1, as Qt 5 does.

use super::qvariant::{self, QtValue};
use std::collections::BTreeMap;

/// The parsed file.
#[derive(Debug, Default)]
pub(crate) struct IniFile {
    /// Full key (`Group/key`; keys of `[General]` have no prefix) → value. As in Qt, keys
    /// are case-sensitive and the last of two equal keys wins.
    pub(crate) values: BTreeMap<String, QtValue>,
    /// Lines that are neither a comment, a section nor `key=value`.
    pub(crate) unreadable_lines: usize,
}

/// Text while it is being assembled: UTF-16 units, exactly like Qt's `QString`, so that a
/// character written as two `\x` escapes (a surrogate pair) comes out right.
type Units = Vec<u16>;

pub(crate) fn parse(data: &[u8]) -> IniFile {
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let latin1 = std::str::from_utf8(data).is_err();
    let mut file = IniFile::default();
    let mut section = String::new();
    let mut pos = 0;
    while let Some(line) = read_line(data, &mut pos) {
        let text = &data[line.start..line.start + line.len];
        if text[0] == b'[' {
            let end = match text.iter().position(|b| *b == b']') {
                Some(end) => end,
                None => {
                    file.unreadable_lines += 1;
                    text.len()
                }
            };
            let name = text[1..end].trim_ascii();
            section.clear();
            if name.eq_ignore_ascii_case(b"general") {
                // Keys without a group.
            } else {
                if name.eq_ignore_ascii_case(b"%general") {
                    section.push_str(&String::from_utf8_lossy(&name[1..]));
                } else {
                    let mut units = Units::new();
                    unescape_key(name, latin1, &mut units);
                    section.push_str(&String::from_utf16_lossy(&units));
                }
                section.push('/');
            }
            continue;
        }
        let Some(equals) = line.equals else {
            if text[0] != b';' {
                file.unreadable_lines += 1;
            }
            continue;
        };
        let equals = equals - line.start;
        let mut key: Units = section.encode_utf16().collect();
        unescape_key(text[..equals].trim_ascii(), latin1, &mut key);
        let value = parse_value(&text[equals + 1..], latin1);
        file.values.insert(String::from_utf16_lossy(&key), value);
    }
    file
}

struct Line {
    start: usize,
    len: usize,
    /// Position (in the file) of the first `=` outside quotes.
    equals: Option<usize>,
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | b'\r' | b' ')
}

fn is_special(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r' | b'"' | b';' | b'=' | b'\\')
}

/// Find the next logical line: it ends at a line break or a `;` outside quotes, and a
/// backslash keeps the character after it (including a line break) inside the line.
fn read_line(data: &[u8], pos: &mut usize) -> Option<Line> {
    let len = data.len();
    let mut in_quotes = false;
    let mut equals = None;
    let mut start = *pos;
    while start < len && is_space(data[start]) {
        start += 1;
    }
    let mut i = start;
    'line: while i < len {
        let mut byte = data[i];
        while !is_special(byte) {
            i += 1;
            if i == len {
                break 'line;
            }
            byte = data[i];
        }
        i += 1;
        match byte {
            b'=' => {
                if !in_quotes && equals.is_none() {
                    equals = Some(i - 1);
                }
            }
            b'\n' | b'\r' => {
                if i == start + 1 {
                    start += 1;
                } else if !in_quotes {
                    i -= 1;
                    break 'line;
                }
            }
            b'\\' => {
                if i < len {
                    let escaped = data[i];
                    i += 1;
                    if i < len {
                        let next = data[i];
                        // "\r\n" and "\n\r" after the backslash count as one line break.
                        if (escaped == b'\n' && next == b'\r')
                            || (escaped == b'\r' && next == b'\n')
                        {
                            i += 1;
                        }
                    }
                }
            }
            b'"' => in_quotes = !in_quotes,
            // ';'
            _ => {
                if i == start + 1 {
                    // A comment line: skip it and the blank space after it.
                    while i < len && data[i] != b'\n' && data[i] != b'\r' {
                        i += 1;
                    }
                    while i < len && is_space(data[i]) {
                        i += 1;
                    }
                    start = i;
                } else if !in_quotes {
                    i -= 1;
                    break 'line;
                }
            }
        }
    }
    *pos = i;
    let line = Line {
        start,
        len: i - start,
        equals,
    };
    (line.len > 0).then_some(line)
}

/// Bytes of the file as text: UTF-8, or Latin-1 when the file is not UTF-8.
fn decode_into(bytes: &[u8], latin1: bool, out: &mut Units) {
    if latin1 {
        out.extend(bytes.iter().map(|b| u16::from(*b)));
    } else {
        out.extend(String::from_utf8_lossy(bytes).encode_utf16());
    }
}

fn hex_value(units: &[u16]) -> Option<u16> {
    units.iter().try_fold(0u16, |acc, unit| {
        let digit = char::from_u32(u32::from(*unit))?.to_digit(16)?;
        Some((acc << 4) | digit as u16)
    })
}

/// Undo Qt's key encoding: `\` is the group separator, `%XX` and `%UXXXX` are characters.
fn unescape_key(key: &[u8], latin1: bool, out: &mut Units) {
    let mut decoded = Units::new();
    decode_into(key, latin1, &mut decoded);
    let size = decoded.len();
    let mut i = 0;
    while i < size {
        let unit = decoded[i];
        if unit == u16::from(b'\\') {
            out.push(u16::from(b'/'));
            i += 1;
            continue;
        }
        if unit != u16::from(b'%') || i == size - 1 {
            out.push(unit);
            i += 1;
            continue;
        }
        let (first_digit, digits) = if decoded[i + 1] == u16::from(b'U') {
            (i + 2, 4)
        } else {
            (i + 1, 2)
        };
        let code = decoded
            .get(first_digit..first_digit + digits)
            .and_then(hex_value);
        match code {
            Some(code) => {
                out.push(code);
                i = first_digit + digits;
            }
            None => {
                out.push(u16::from(b'%'));
                i += 1;
            }
        }
    }
}

fn chop_trailing_spaces(text: &mut Units, limit: usize) {
    while text.len() > limit && matches!(text.last(), Some(0x20 | 0x09)) {
        text.pop();
    }
}

fn escape_code(byte: u8) -> Option<u16> {
    Some(match byte {
        b'a' => 0x07,
        b'b' => 0x08,
        b'f' => 0x0C,
        b'n' => 0x0A,
        b'r' => 0x0D,
        b't' => 0x09,
        b'v' => 0x0B,
        b'"' => 0x22,
        b'?' => 0x3F,
        b'\'' => 0x27,
        b'\\' => 0x5C,
        _ => return None,
    })
}

fn hex_digit(byte: u8) -> Option<u16> {
    char::from(byte).to_digit(16).map(|d| d as u16)
}

fn oct_digit(byte: u8) -> Option<u16> {
    char::from(byte).to_digit(8).map(|d| d as u16)
}

enum State {
    SkipSpaces,
    Normal,
    Hex,
    Oct,
    End,
}

/// Undo Qt's value encoding. Returns the text and, when the value has unquoted commas, the
/// list of its items.
fn unescape_value(raw: &[u8], latin1: bool) -> (Units, Option<Vec<Units>>) {
    let len = raw.len();
    let mut text = Units::new();
    let mut list: Vec<Units> = Vec::new();
    let mut is_list = false;
    let mut in_quotes = false;
    let mut item_is_quoted = false;
    let mut escape: u16 = 0;
    let mut i = 0;
    let mut state = State::SkipSpaces;
    loop {
        match state {
            State::SkipSpaces => {
                while i < len && (raw[i] == b' ' || raw[i] == b'\t') {
                    i += 1;
                }
                state = State::Normal;
            }
            State::Normal => {
                // Spaces before this point were written on purpose (quoted or escaped).
                let mut chop_limit = text.len();
                state = loop {
                    if i >= len {
                        if !item_is_quoted {
                            chop_trailing_spaces(&mut text, chop_limit);
                        }
                        break State::End;
                    }
                    match raw[i] {
                        b'\\' => {
                            i += 1;
                            if i >= len {
                                break State::End;
                            }
                            let byte = raw[i];
                            i += 1;
                            if let Some(code) = escape_code(byte) {
                                text.push(code);
                                break State::Normal;
                            }
                            if byte == b'x' {
                                escape = 0;
                                if i >= len {
                                    break State::End;
                                }
                                if raw[i].is_ascii_hexdigit() {
                                    break State::Hex;
                                }
                            } else if let Some(digit) = oct_digit(byte) {
                                escape = digit;
                                break State::Oct;
                            } else if byte == b'\n' || byte == b'\r' {
                                // A line continuation: "\r\n" and "\n\r" are one break.
                                if i < len {
                                    let next = raw[i];
                                    if (next == b'\n' || next == b'\r') && next != byte {
                                        i += 1;
                                    }
                                }
                            }
                            // Any other escaped character is dropped, as Qt does.
                            chop_limit = text.len();
                        }
                        b'"' => {
                            i += 1;
                            item_is_quoted = true;
                            in_quotes = !in_quotes;
                            if !in_quotes {
                                break State::SkipSpaces;
                            }
                        }
                        b',' if !in_quotes => {
                            if !item_is_quoted {
                                chop_trailing_spaces(&mut text, chop_limit);
                            }
                            is_list = true;
                            list.push(std::mem::take(&mut text));
                            item_is_quoted = false;
                            i += 1;
                            break State::SkipSpaces;
                        }
                        _ => {
                            let mut end = i + 1;
                            while end < len && !matches!(raw[end], b'\\' | b'"' | b',') {
                                end += 1;
                            }
                            decode_into(&raw[i..end], latin1, &mut text);
                            i = end;
                        }
                    }
                };
            }
            State::Hex | State::Oct => {
                let hex = matches!(state, State::Hex);
                let digit = raw.get(i).and_then(|byte| {
                    if hex {
                        hex_digit(*byte)
                    } else {
                        oct_digit(*byte)
                    }
                });
                match digit {
                    // As many digits as there are; the value wraps at 16 bits like Qt's.
                    Some(digit) => {
                        escape = (escape << if hex { 4 } else { 3 }).wrapping_add(digit);
                        i += 1;
                    }
                    None => {
                        text.push(escape);
                        state = if i >= len { State::End } else { State::Normal };
                    }
                }
            }
            State::End => break,
        }
    }
    if is_list {
        list.push(text.clone());
    }
    (text, is_list.then_some(list))
}

fn parse_value(raw: &[u8], latin1: bool) -> QtValue {
    let (text, list) = unescape_value(raw, latin1);
    match list {
        Some(list) => list_to_value(list),
        None => text_to_value(&text),
    }
}

const AT: u16 = b'@' as u16;

fn to_string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// What Qt's `toLatin1` gives: one byte per character, `?` for anything else.
fn to_latin1(units: &[u16]) -> Vec<u8> {
    units
        .iter()
        .map(|unit| u8::try_from(*unit).unwrap_or(b'?'))
        .collect()
}

fn starts_with(units: &[u16], prefix: &str) -> bool {
    units.len() >= prefix.len()
        && units
            .iter()
            .zip(prefix.bytes())
            .all(|(unit, byte)| *unit == u16::from(byte))
}

/// A comma-separated value: a list of strings, or of typed values when an item starts
/// with a single `@`.
fn list_to_value(list: Vec<Units>) -> QtValue {
    let typed = list
        .iter()
        .any(|item| item.first() == Some(&AT) && item.get(1) != Some(&AT));
    if typed {
        return QtValue::List(list.iter().map(|item| text_to_value(item)).collect());
    }
    QtValue::StringList(
        list.iter()
            .map(|item| {
                // "@@" is an escaped "@".
                let item = if item.first() == Some(&AT) {
                    &item[1..]
                } else {
                    &item[..]
                };
                to_string(item)
            })
            .collect(),
    )
}

/// The numbers between the parentheses of `@Rect(1 2 3 4)`; what is not a number is 0.
fn split_args(units: &[u16], open: usize) -> Vec<f64> {
    to_string(&units[open + 1..units.len() - 1])
        .split(' ')
        .map(|arg| f64::from(arg.parse::<i32>().unwrap_or(0)))
        .collect()
}

fn text_to_value(units: &[u16]) -> QtValue {
    if units.first() == Some(&AT) {
        if units.last() == Some(&u16::from(b')')) {
            let body_end = units.len() - 1;
            if starts_with(units, "@ByteArray(") {
                return QtValue::Bytes(to_latin1(&units[11..body_end]));
            } else if starts_with(units, "@String(") {
                return QtValue::Text(to_string(&units[8..body_end]));
            } else if starts_with(units, "@Variant(") {
                return qvariant::decode_variant(&to_latin1(&units[9..body_end]));
            } else if starts_with(units, "@DateTime(") {
                return qvariant::decode_date_time(&to_latin1(&units[10..body_end]));
            } else if starts_with(units, "@Rect(") {
                if let [x, y, width, height] = split_args(units, 5)[..] {
                    return QtValue::Rect {
                        x,
                        y,
                        width,
                        height,
                    };
                }
            } else if starts_with(units, "@Size(") {
                if let [width, height] = split_args(units, 5)[..] {
                    return QtValue::Size { width, height };
                }
            } else if starts_with(units, "@Point(") {
                if let [x, y] = split_args(units, 6)[..] {
                    return QtValue::Point { x, y };
                }
            } else if to_string(units) == "@Invalid()" {
                return QtValue::Invalid;
            }
        }
        if units.get(1) == Some(&AT) {
            return QtValue::Text(to_string(&units[1..]));
        }
    }
    QtValue::Text(to_string(units))
}

#[cfg(test)]
pub(crate) mod testdata {
    //! Writer for synthetic `settings.ini` content, escaping the way Qt does (tests only).

    /// Escape a value like Qt's writer. `ascii_only` is what Qt 5 does (every non-ASCII
    /// character becomes a `\x` escape); otherwise text is written as UTF-8 like Qt 6.
    pub(crate) fn escape_value(text: &str, ascii_only: bool) -> String {
        let binary = text.starts_with("@ByteArray(")
            || text.starts_with("@Variant(")
            || text.starts_with("@DateTime(");
        let mut out = String::new();
        let mut needs_quotes = false;
        let mut escape_next_if_digit = false;
        for ch in text.chars() {
            let mut pair = [0u16; 2];
            let unit = match ch.encode_utf16(&mut pair) {
                [unit] => *unit,
                // Outside the BMP: two escapes in ASCII files, the character itself in UTF-8.
                units => {
                    if binary || ascii_only {
                        for unit in units.iter() {
                            out.push_str(&format!("\\x{unit:x}"));
                        }
                        escape_next_if_digit = true;
                    } else {
                        out.push(ch);
                        escape_next_if_digit = false;
                    }
                    continue;
                }
            };
            if matches!(unit, 0x3B | 0x2C | 0x3D) {
                needs_quotes = true;
            }
            let is_hex_digit = u8::try_from(unit).is_ok_and(|b| b.is_ascii_hexdigit());
            if escape_next_if_digit && is_hex_digit {
                out.push_str(&format!("\\x{unit:x}"));
                continue;
            }
            escape_next_if_digit = false;
            match unit {
                0x00 => {
                    out.push_str("\\0");
                    escape_next_if_digit = true;
                }
                0x07 => out.push_str("\\a"),
                0x08 => out.push_str("\\b"),
                0x0C => out.push_str("\\f"),
                0x0A => out.push_str("\\n"),
                0x0D => out.push_str("\\r"),
                0x09 => out.push_str("\\t"),
                0x0B => out.push_str("\\v"),
                0x22 | 0x5C => {
                    out.push('\\');
                    out.push(char::from(unit as u8));
                }
                _ if unit <= 0x1F || (unit >= 0x7F && (binary || ascii_only)) => {
                    out.push_str(&format!("\\x{unit:x}"));
                    escape_next_if_digit = true;
                }
                _ => out.push(ch),
            }
        }
        if needs_quotes || out.starts_with(' ') || out.ends_with(' ') {
            format!("\"{out}\"")
        } else {
            out
        }
    }

    /// `@Variant(...)` / `@ByteArray(...)` text for binary data: one character per byte.
    pub(crate) fn wrap_bytes(prefix: &str, bytes: &[u8]) -> String {
        let body: String = bytes.iter().map(|b| char::from(*b)).collect();
        format!("{prefix}({body})")
    }

    /// Escape a key like Qt's writer.
    pub(crate) fn escape_key(key: &str) -> String {
        let mut out = String::new();
        for unit in key.encode_utf16() {
            match unit {
                0x2F => out.push('\\'),
                _ if u8::try_from(unit).is_ok_and(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
                }) =>
                {
                    out.push(char::from(unit as u8));
                }
                _ if unit <= 0xFF => out.push_str(&format!("%{unit:02X}")),
                _ => out.push_str(&format!("%U{unit:04X}")),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testdata::{escape_key, escape_value, wrap_bytes};
    use super::*;
    use crate::legacy::qvariant::testdata::stream;

    fn text(s: &str) -> QtValue {
        QtValue::Text(s.to_string())
    }

    fn strings(items: &[&str]) -> QtValue {
        QtValue::StringList(items.iter().map(|s| s.to_string()).collect())
    }

    /// Value of `key` in a one-line file `key=<raw>`.
    fn value_of(raw: &str) -> QtValue {
        let file = parse(format!("key={raw}\n").as_bytes());
        assert_eq!(file.unreadable_lines, 0, "{raw}");
        file.values
            .get("key")
            .cloned()
            .unwrap_or_else(|| panic!("no value for {raw}"))
    }

    #[test]
    fn plain_and_quoted_values() {
        let cases: Vec<(&str, QtValue)> = vec![
            ("hello", text("hello")),
            ("", text("")),
            ("  padded  ", text("padded")),
            ("\"  kept  \"", text("  kept  ")),
            ("\"a, b; c = d\"", text("a, b; c = d")),
            ("12.5", text("12.5")),
            ("true", text("true")),
            ("a=b", text("a=b")),
            ("C:\\\\Users\\\\me", text("C:\\Users\\me")),
            ("\"quote \\\" inside\"", text("quote \" inside")),
            ("tab\\there", text("tab\there")),
            ("line1\\nline2\\r\\n", text("line1\nline2\r\n")),
            ("\\a\\b\\f\\v\\?\\'", text("\u{7}\u{8}\u{c}\u{b}?'")),
            // An unknown escape drops the character.
            ("a\\qb", text("ab")),
            // Qt 5 writes non-ASCII as hex escapes; a following hex digit is escaped too.
            ("caf\\xe9", text("café")),
            ("\\x4e2d\\x6587", text("中文")),
            ("\\x1\\x32", text("\u{1}2")),
            // A character outside the BMP is two escapes (a surrogate pair).
            ("\\xd83d\\xde00", text("😀")),
            // Octal.
            ("\\101\\0", text("A\0")),
            // Qt 6 writes UTF-8.
            ("Băng tải số 1", text("Băng tải số 1")),
            // Trailing spaces are data when they were escaped or quoted.
            ("end\\x20", text("end ")),
            ("value ; comment", text("value")),
            ("\"value ; kept\"", text("value ; kept")),
        ];
        for (raw, expected) in cases {
            assert_eq!(value_of(raw), expected, "{raw}");
        }
    }

    #[test]
    fn lists() {
        let cases: Vec<(&str, QtValue)> = vec![
            ("a, b, c", strings(&["a", "b", "c"])),
            ("robot0, conveyor0", strings(&["robot0", "conveyor0"])),
            ("\"a, b\", c", strings(&["a, b", "c"])),
            ("a,,b", strings(&["a", "", "b"])),
            ("a,", strings(&["a", ""])),
            ("1, 2.5", strings(&["1", "2.5"])),
            ("\" x \" , y ", strings(&[" x ", "y"])),
            // "@@" is an escaped "@" and keeps the list a string list.
            ("@@home, b", strings(&["@home", "b"])),
            // A single "@" item makes it a list of typed values.
            (
                "@Point(1 2), plain, @Invalid()",
                QtValue::List(vec![
                    QtValue::Point { x: 1.0, y: 2.0 },
                    text("plain"),
                    QtValue::Invalid,
                ]),
            ),
        ];
        for (raw, expected) in cases {
            assert_eq!(value_of(raw), expected, "{raw}");
        }
    }

    #[test]
    fn typed_values() {
        let point = wrap_bytes("@Variant", &stream().u32(26).f64(12.5).f64(-3.0).0);
        let vector = wrap_bytes("@Variant", &stream().u32(84).f32(1.0).f32(2.0).f32(3.0).0);
        let font = wrap_bytes("@Variant", &stream().u32(64).string("Menlo").0);
        let date_time = wrap_bytes(
            "@DateTime",
            &stream().u32(16).u8(0).i64(2_461_377).u32(3_600_000).u8(1).0,
        );
        let cases: Vec<(String, QtValue)> = vec![
            ("@Invalid()".into(), QtValue::Invalid),
            ("@ByteArray(abc)".into(), QtValue::Bytes(b"abc".to_vec())),
            (
                "@ByteArray(\\0\\x1\\xff)".into(),
                QtValue::Bytes(vec![0, 1, 255]),
            ),
            ("@String(a\\0b)".into(), text("a\0b")),
            (
                "@Rect(10 20 300 400)".into(),
                QtValue::Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 300.0,
                    height: 400.0,
                },
            ),
            (
                "@Size(640 480)".into(),
                QtValue::Size {
                    width: 640.0,
                    height: 480.0,
                },
            ),
            ("@Point(-5 7)".into(), QtValue::Point { x: -5.0, y: 7.0 }),
            ("@@literal".into(), text("@literal")),
            // Not one of Qt's markers: plain text.
            ("@home".into(), text("@home")),
            ("@Rect(1 2 3)".into(), text("@Rect(1 2 3)")),
            ("@Point(1 2".into(), text("@Point(1 2")),
            (
                escape_value(&point, false),
                QtValue::Point { x: 12.5, y: -3.0 },
            ),
            (
                escape_value(&vector, true),
                QtValue::Vector(vec![1.0, 2.0, 3.0]),
            ),
            (
                escape_value(&font, false),
                QtValue::Unsupported("QFont".into()),
            ),
            (
                escape_value(&date_time, false),
                text("2026-12-02T01:00:00Z"),
            ),
            (
                "@Variant(\\0\\0)".into(),
                QtValue::Unsupported("damaged Qt data".into()),
            ),
        ];
        for (raw, expected) in cases {
            assert_eq!(value_of(&raw), expected, "{raw}");
        }
    }

    #[test]
    fn test_writer_round_trips_like_qt() {
        // The fixture writer follows Qt's rules, so what it writes must read back.
        let texts = [
            "plain",
            " leading and trailing ",
            "a, b; c = d",
            "tab\tnewline\n\"quoted\" back\\slash",
            "Băng tải số 1 — 中文 😀",
            "\u{1}1 control then digit",
            "@starts with at",
            "",
        ];
        for original in texts {
            for ascii_only in [false, true] {
                // Qt doubles a leading "@" of a plain string.
                let stored = if original.starts_with('@') {
                    format!("@{original}")
                } else {
                    original.to_string()
                };
                let raw = escape_value(&stored, ascii_only);
                assert!(!ascii_only || raw.is_ascii(), "{raw}");
                assert_eq!(value_of(&raw), text(original), "{raw}");
            }
        }
        let binary: Vec<u8> = (0..=255).collect();
        let raw = escape_value(&wrap_bytes("@ByteArray", &binary), false);
        assert!(raw.is_ascii());
        assert_eq!(value_of(&raw), QtValue::Bytes(binary));
    }

    #[test]
    fn sections_and_keys() {
        let ini = "\
; a comment line
top=1
[General]
project0.count=5
group\\nested=2
[%General]
language=vi
[Editor]
fontSize=11
key%20with%20space=3
%U4E2D=4
100%=5
[__variable_types]
project0.count=int
[Group%20One]
k=v
[General]
again=6
";
        let file = parse(ini.as_bytes());
        assert_eq!(file.unreadable_lines, 0);
        let expected = [
            ("top", "1"),
            ("project0.count", "5"),
            ("group/nested", "2"),
            ("General/language", "vi"),
            ("Editor/fontSize", "11"),
            ("Editor/key with space", "3"),
            ("Editor/中", "4"),
            ("Editor/100%", "5"),
            ("__variable_types/project0.count", "int"),
            ("Group One/k", "v"),
            ("again", "6"),
        ];
        assert_eq!(file.values.len(), expected.len(), "{:?}", file.values);
        for (key, value) in expected {
            assert_eq!(file.values.get(key), Some(&text(value)), "{key}");
        }
        // The fixture writer's keys read back too.
        for key in ["a b", "group/key", "中文.name", "100%", "plain.Key-1_x"] {
            let file = parse(format!("{}=v\n", escape_key(key)).as_bytes());
            assert_eq!(file.values.get(key), Some(&text("v")), "{key}");
        }
    }

    #[test]
    fn line_structure() {
        // Windows line ends, a byte order mark, blank lines, comments, a continuation.
        let ini = b"\xEF\xBB\xBF\r\n; comment\r\n\r\n[S]\r\na=1\r\n\r\nb=two \\\r\n   lines\r\nc=\"multi\nline\"\r\nd=4 ; trailing comment\r\n";
        let file = parse(ini);
        assert_eq!(file.unreadable_lines, 0);
        assert_eq!(file.values.get("S/a"), Some(&text("1")));
        assert_eq!(file.values.get("S/b"), Some(&text("two    lines")));
        assert_eq!(file.values.get("S/c"), Some(&text("multi\nline")));
        assert_eq!(file.values.get("S/d"), Some(&text("4")));
        assert_eq!(file.values.len(), 4);

        // The last of two equal keys wins; keys are case-sensitive.
        let file = parse(b"k=1\nK=2\nk=3\n");
        assert_eq!(file.values.get("k"), Some(&text("3")));
        assert_eq!(file.values.get("K"), Some(&text("2")));

        // No final line break.
        assert_eq!(parse(b"k=v").values.get("k"), Some(&text("v")));
        assert!(parse(b"").values.is_empty());
        assert!(parse(b"\n\n; only a comment").values.is_empty());
    }

    #[test]
    fn unreadable_lines_are_counted_not_fatal() {
        let file = parse(b"good=1\nthis line has no equals sign\n[Broken\nalso=2\n");
        assert_eq!(file.unreadable_lines, 2);
        assert_eq!(file.values.get("good"), Some(&text("1")));
        assert_eq!(file.values.get("Broken/also"), Some(&text("2")));
    }

    #[test]
    fn a_file_that_is_not_utf8_is_read_as_latin1() {
        let file = parse(b"name=caf\xE9\n");
        assert_eq!(file.values.get("name"), Some(&text("café")));
        // Arbitrary bytes never panic.
        let mut noise = Vec::new();
        for n in 0..4000u32 {
            noise.push((n.wrapping_mul(2_654_435_761) >> 13) as u8);
        }
        let _ = parse(&noise);
    }
}
