//! Lexical rules shared by the analyzer and the runtime.
//!
//! GScript is line oriented: one statement per line, `;` starts a comment, `'` and `"` quote
//! text, an optional `N<number>` prefix names the line. Everything here works on one line and
//! never panics, whatever the input.

/// The line without its `;` comment. Quoted semicolons are data.
pub fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (at, ch) in line.char_indices() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                ';' => return &line[..at],
                _ => {}
            },
        }
    }
    line
}

/// Replace quoted text (quotes included) and the comment by spaces. The result has the same
/// byte length as the input, so offsets found in it are valid in the original text.
pub fn mask(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let mut comment = false;
    for ch in text.chars() {
        let hide = if comment {
            true
        } else if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            true
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            true
        } else if ch == ';' {
            comment = true;
            true
        } else {
            false
        };
        if hide {
            for _ in 0..ch.len_utf8() {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// 1-based column of a byte offset.
pub fn column(text: &str, byte: usize) -> u32 {
    let prefix = text.get(..byte.min(text.len())).unwrap_or(text);
    prefix.chars().count() as u32 + 1
}

/// Byte offset of `inner` inside `outer` when `inner` is a sub-slice of it, else 0.
pub fn offset_in(outer: &str, inner: &str) -> usize {
    let start = outer.as_ptr() as usize;
    let at = inner.as_ptr() as usize;
    if at >= start && at <= start + outer.len() {
        at - start
    } else {
        0
    }
}

/// Split an `N<number>` prefix off a statement. Returns the number (`None` without a prefix)
/// and the trimmed rest.
pub fn split_line_number(statement: &str) -> (Option<i64>, &str) {
    let rest = statement.trim_start();
    let mut chars = rest.char_indices();
    match chars.next() {
        Some((_, 'N')) | Some((_, 'n')) => {}
        _ => return (None, statement.trim()),
    }
    let digits_start = 1;
    let mut digits_end = digits_start;
    for (at, ch) in chars {
        if ch.is_ascii_digit() {
            digits_end = at + 1;
        } else {
            break;
        }
    }
    if digits_end == digits_start {
        return (None, statement.trim());
    }
    if rest[digits_end..].chars().next().is_some_and(is_word_char) {
        return (None, statement.trim());
    }
    // Numbers beyond the 32-bit range read as 0, as they always did.
    let number = rest[digits_start..digits_end].parse::<i32>().unwrap_or(0) as i64;
    (Some(number), rest[digits_end..].trim())
}

pub fn without_line_number(statement: &str) -> &str {
    split_line_number(statement).1
}

/// First word of a statement, upper-cased, ignoring an `N` prefix.
pub fn command(statement: &str) -> String {
    without_line_number(statement)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// Case-insensitive search for a whole word; returns its byte offset.
pub fn find_word(text: &str, word: &str) -> Option<usize> {
    find_word_from(text, word, 0)
}

pub fn find_word_from(text: &str, word: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return None;
    }
    let mut at = from;
    while at + needle.len() <= bytes.len() {
        if bytes[at..at + needle.len()].eq_ignore_ascii_case(needle) {
            let before = at == 0 || !is_word_char(bytes[at - 1] as char);
            let after = bytes
                .get(at + needle.len())
                .is_none_or(|b| !is_word_char(*b as char));
            if before && after {
                return Some(at);
            }
        }
        at += 1;
    }
    None
}

/// `rest` when `text` starts with `keyword` (ASCII case-insensitive).
pub fn strip_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let head = text.get(..keyword.len())?;
    if head.eq_ignore_ascii_case(keyword) {
        text.get(keyword.len()..)
    } else {
        None
    }
}

/// The statement that follows `THEN` on an `IF`/`ELIF` line, or follows `ELSE`. Empty when
/// the line opens a block instead.
pub fn inline_statement(input: &str) -> &str {
    let statement = without_line_number(strip_comment(input));
    let first = command(statement);
    if first == "ELSE" {
        return strip_keyword(statement, "ELSE").unwrap_or("").trim();
    }
    if first != "IF" && first != "ELIF" {
        return "";
    }
    let masked = mask(statement);
    match find_word(&masked, "THEN") {
        Some(at) => statement.get(at + 4..).unwrap_or("").trim(),
        None => "",
    }
}

/// How many `IF ... THEN` (or `ELSE`) may be chained in front of one statement. Real programs
/// chain two or three; the limit keeps the cost of a line bounded whatever it contains.
pub const MAX_INLINE_DEPTH: usize = 8;

/// How many inline statements are chained in `input`, counted up to `limit`.
pub fn inline_depth(input: &str, limit: usize) -> usize {
    let mut statement = input;
    let mut depth = 0;
    while depth < limit {
        let nested = inline_statement(statement);
        if nested.is_empty() {
            break;
        }
        statement = nested;
        depth += 1;
    }
    depth
}

/// The statement a line finally executes: the innermost inline statement. A chain longer
/// than [`MAX_INLINE_DEPTH`] is not followed further.
pub fn effective_statement(input: &str) -> &str {
    let mut statement = without_line_number(strip_comment(input));
    for _ in 0..=MAX_INLINE_DEPTH {
        let nested = inline_statement(statement);
        if nested.is_empty() {
            break;
        }
        statement = nested;
    }
    statement
}

/// `O<name>`: a subprogram definition line.
pub fn is_subprogram_command(command: &str) -> bool {
    let mut chars = command.chars();
    matches!(chars.next(), Some('O') | Some('o')) && command.len() > 1 && chars.all(is_word_char)
}

pub fn opens_block(command: &str, line: &str) -> bool {
    match command {
        "IF" => inline_statement(line).is_empty(),
        "FOR" | "WHILE" | "SWITCH" | "FUNCTION" => true,
        _ => false,
    }
}

pub fn closes_block(command: &str) -> bool {
    matches!(
        command,
        "ENDIF" | "ENDFOR" | "ENDWHILE" | "ENDSWITCH" | "ENDFUNCTION"
    )
}

/// Index of the `M99` that ends the subprogram defined at `definition`: the first top-level
/// `M99` after it. `None` when another definition starts first or there is none.
pub fn find_subprogram_end<S: AsRef<str>>(lines: &[S], definition: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, line) in lines.iter().enumerate().skip(definition + 1) {
        let line = line.as_ref();
        let token = command(strip_comment(line));
        if is_subprogram_command(&token) {
            return None;
        }
        if token == "M99" && depth == 0 {
            return Some(index);
        }
        if opens_block(&token, line) {
            depth += 1;
        } else if closes_block(&token) {
            depth = depth.saturating_sub(1);
        }
    }
    None
}

/// Split call arguments at top-level commas. Quotes, parentheses and brackets group.
pub fn split_arguments(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let masked = mask_quotes(text);
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (at, ch) in masked.char_indices() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(text.get(start..at).unwrap_or("").trim().to_string());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text.get(start..).unwrap_or("").trim().to_string());
    parts
}

/// Like [`mask`] but a `;` is ordinary text (arguments never contain comments).
fn mask_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    for ch in text.chars() {
        let hide = if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            true
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            true
        } else {
            false
        };
        if hide {
            for _ in 0..ch.len_utf8() {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Where a primitive gets its work done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveKind {
    /// Implemented by the runtime itself.
    Core,
    /// Needs a feature outside the core (vision, tracking, object lists): dispatched to a
    /// script extension.
    Extension,
    /// Accepted for old programs; does nothing.
    LegacyFlag,
}

/// A built-in `M98 P<name>(...)` primitive.
#[derive(Debug)]
pub struct Primitive {
    /// Lower-case lookup name.
    pub name: &'static str,
    /// Name as written in programs.
    pub display: &'static str,
    pub signature: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
    /// Analyzer code for a wrong argument count.
    pub code: &'static str,
    pub min_args: usize,
    pub max_args: usize,
    /// The old form without parentheses (`M98 PclearObjects list`) is accepted.
    pub legacy_bare: bool,
    pub kind: PrimitiveKind,
}

macro_rules! primitive {
    ($name:literal, $display:literal, $signature:literal, $code:literal, $min:literal, $max:literal,
     $bare:literal, $kind:ident, $summary:literal, $example:literal) => {
        Primitive {
            name: $name,
            display: $display,
            signature: $signature,
            summary: $summary,
            example: $example,
            code: $code,
            min_args: $min,
            max_args: $max,
            legacy_bare: $bare,
            kind: PrimitiveKind::$kind,
        }
    };
}

pub static PRIMITIVES: [Primitive; 26] = [
    primitive!(
        "send",
        "send",
        "M98 Psend(deviceId, command[, responseVariable[, timeoutMs]])",
        "GS1913",
        2,
        4,
        false,
        Core,
        "Send one command to a device, wait for it to finish and optionally store the reply.",
        "M98 Psend(robot0, \"Position\", #Reply, 3000)"
    ),
    primitive!(
        "sendgcode",
        "sendGcode",
        "M98 PsendGcode(deviceId, command[, responseVariable[, timeoutMs]])",
        "GS1913",
        2,
        4,
        false,
        Core,
        "Same as send: send one G-code line to a device and wait for it to finish.",
        "M98 PsendGcode(device0, \"M42 P1\", #Reply, 1000)"
    ),
    primitive!(
        "assert",
        "assert",
        "M98 Passert(condition[, message])",
        "GS1914",
        1,
        2,
        false,
        Core,
        "Stop the program with the message when the condition is false. #Checked in it is this program's own check: a person ticks it next to Run.",
        "M98 Passert(#SafeZ > #PickZ, \"Unsafe Z configuration\")"
    ),
    primitive!(
        "waituntil",
        "waitUntil",
        "M98 PwaitUntil(condition, timeoutMs[, pollMs[, message]])",
        "GS1916",
        2,
        4,
        false,
        Core,
        "Wait until the condition becomes true; stop the program when the timeout passes first.",
        "M98 PwaitUntil(#Vacuum.OK == 1, 500, 10, \"Vacuum timeout\")"
    ),
    primitive!(
        "updatetracking",
        "updateTracking",
        "M98 PupdateTracking([trackingId])",
        "GS1915",
        0,
        1,
        true,
        Extension,
        "Update the tracked object positions from the conveyor encoder.",
        "M98 PupdateTracking(0)"
    ),
    primitive!(
        "captureanddetect",
        "captureAndDetect",
        "M98 PcaptureAndDetect([trackingId])",
        "GS1915",
        0,
        1,
        true,
        Extension,
        "Capture a camera frame, detect objects and add them to the tracking list.",
        "M98 PcaptureAndDetect(0)"
    ),
    primitive!(
        "claimobject",
        "claimObject",
        "M98 PclaimObject(trackingId, result, owner, minX, maxX, minY, maxY[, typeFilter[, leaseMs[, which]]])",
        "GS1910",
        7,
        10,
        false,
        Extension,
        "Reserve the next tracked object inside an area for one owner.",
        "M98 PclaimObject(0, #Target, #Owner, -180, 180, 300, 450, 0, 30000)"
    ),
    primitive!(
        "releaseobject",
        "releaseObject",
        "M98 PreleaseObject(trackingId, uid, owner)",
        "GS1911",
        3,
        3,
        false,
        Extension,
        "Give a claimed object back so another owner can take it.",
        "M98 PreleaseObject(0, #Target.UID, #Owner)"
    ),
    primitive!(
        "completeobject",
        "completeObject",
        "M98 PcompleteObject(trackingId, uid, owner)",
        "GS1911",
        3,
        3,
        false,
        Extension,
        "Mark a claimed object as picked.",
        "M98 PcompleteObject(0, #Target.UID, #Owner)"
    ),
    primitive!(
        "objectsinarea",
        "objectsInArea",
        "M98 PobjectsInArea(trackingId, result, minX, maxX, minY, maxY[, type[, which]])",
        "GS1917",
        6,
        8,
        false,
        Extension,
        "List the tracked objects inside an area.",
        "M98 PobjectsInArea(0, #InArea, -100, 100, 300, 450)"
    ),
    primitive!(
        "setobjectoffset",
        "setObjectOffset",
        "M98 PsetObjectOffset(trackingId, uid, owner, dx, dy, dz[, angle])",
        "GS1917",
        6,
        7,
        false,
        Extension,
        "Shift a claimed object's position.",
        "M98 PsetObjectOffset(0, #Target.UID, #Owner, 0, 5, 0)"
    ),
    primitive!(
        "removeobject",
        "removeObject",
        "M98 PremoveObject(trackingId, uid, owner)",
        "GS1911",
        3,
        3,
        false,
        Extension,
        "Remove a claimed object from tracking.",
        "M98 PremoveObject(0, #Target.UID, #Owner)"
    ),
    primitive!(
        "syncdelay",
        "syncDelay",
        "M98 PsyncDelay(robotId, milliseconds)",
        "GS1912",
        2,
        2,
        false,
        Core,
        "Make a robot dwell while it keeps following the conveyor.",
        "M98 PsyncDelay(robot0, 200)"
    ),
    primitive!(
        "delay",
        "delay",
        "M98 Pdelay(milliseconds)",
        "GS1912",
        1,
        1,
        false,
        Core,
        "Pause the program without sending anything to a device.",
        "M98 Pdelay(500)"
    ),
    primitive!(
        "addobject",
        "addObject",
        "M98 PaddObject(list, type, x, y, z, width, length, angle)",
        "GS1917",
        8,
        8,
        false,
        Extension,
        "Add an object to an object list.",
        "M98 PaddObject(Parts, 0, 10, 20, -300, 5, 6, 90)"
    ),
    primitive!(
        "waitsensor",
        "waitSensor",
        "M98 PwaitSensor(trackingId, result[, timeoutMs])",
        "GS1918",
        2,
        3,
        false,
        Extension,
        "Wait for the next time the sensor of a job's belt saw something, and where the belt was then.",
        "M98 PwaitSensor(\"Cartons\", #Seen, 60000)"
    ),
    primitive!(
        "addcarton",
        "addCarton",
        "M98 PaddCarton(trackingId, sensorResult, places[, type])",
        "GS1918",
        3,
        4,
        false,
        Extension,
        "Put the places of a carton the sensor saw on a job's list, as one carton.",
        "M98 PaddCarton(\"Cartons\", #Seen, #Box)"
    ),
    primitive!(
        "clearobjects",
        "clearObjects",
        "M98 PclearObjects(list)",
        "GS1917",
        1,
        1,
        true,
        Extension,
        "Empty an object list.",
        "M98 PclearObjects(Parts)"
    ),
    primitive!(
        "deletefirstobject",
        "deleteFirstObject",
        "M98 PdeleteFirstObject",
        "GS1917",
        0,
        0,
        true,
        Extension,
        "Remove the first object of the tracking list.",
        "M98 PdeleteFirstObject"
    ),
    primitive!(
        "deleteobject",
        "deleteObject",
        "M98 PdeleteObject(objectIndex)",
        "GS1917",
        1,
        1,
        false,
        Extension,
        "Remove one object of the tracking list by index.",
        "M98 PdeleteObject(3)"
    ),
    primitive!(
        "pausecamera",
        "pauseCamera",
        "M98 PpauseCamera",
        "GS1917",
        0,
        0,
        true,
        Extension,
        "Stop the automatic camera capture.",
        "M98 PpauseCamera"
    ),
    primitive!(
        "capturecamera",
        "captureCamera",
        "M98 PcaptureCamera",
        "GS1917",
        0,
        0,
        true,
        Extension,
        "Capture one camera frame.",
        "M98 PcaptureCamera"
    ),
    primitive!(
        "resumecamera",
        "resumeCamera",
        "M98 PresumeCamera",
        "GS1917",
        0,
        0,
        true,
        Extension,
        "Start the automatic camera capture again.",
        "M98 PresumeCamera"
    ),
    primitive!(
        "logmessage",
        "logMessage",
        "M98 PlogMessage(message)",
        "GS1917",
        1,
        1,
        true,
        Core,
        "Print a message or a value to the program output.",
        "M98 PlogMessage(\"Part found\")"
    ),
    primitive!(
        "syncconveyor",
        "syncConveyor",
        "M98 PsyncConveyor",
        "GS1917",
        0,
        0,
        true,
        LegacyFlag,
        "Legacy flag, accepted for old programs. It has no effect.",
        "M98 PsyncConveyor"
    ),
    primitive!(
        "stopsyncconveyor",
        "stopSyncConveyor",
        "M98 PstopSyncConveyor",
        "GS1917",
        0,
        0,
        true,
        LegacyFlag,
        "Legacy flag, accepted for old programs. It has no effect.",
        "M98 PstopSyncConveyor"
    ),
];

/// Look a primitive up by any spelling: case and `_` are ignored, `updateTracking0` style
/// numeric suffixes select the tracking id.
pub fn find_primitive(name: &str) -> Option<&'static Primitive> {
    let key = primitive_key(name);
    PRIMITIVES.iter().find(|p| p.name == key)
}

fn primitive_key(name: &str) -> String {
    let lower: String = name
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    for base in ["updatetracking", "captureanddetect"] {
        if let Some(suffix) = lower.strip_prefix(base) {
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
                return base.to_string();
            }
        }
    }
    lower
}

/// The numeric suffix of `updateTracking<n>` / `captureAndDetect<n>`.
pub fn primitive_suffix(name: &str) -> Option<String> {
    let lower: String = name
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    for base in ["updatetracking", "captureanddetect"] {
        if let Some(suffix) = lower.strip_prefix(base) {
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
                return Some(suffix.to_string());
            }
        }
    }
    None
}

/// True when `target` is a built-in primitive or a name an extension handles.
pub fn is_primitive(target: &str, extensions: &[String]) -> bool {
    find_primitive(target).is_some() || extensions.iter().any(|n| n == target)
}

/// The name an `M98` target refers to: `_` removed, lower case, one leading `P` dropped
/// unless the name is a primitive as written.
pub fn normalize_macro_target(name: &str, extensions: &[String]) -> String {
    let lower: String = name
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    if !is_primitive(&lower, extensions) {
        if let Some(rest) = lower.strip_prefix('p') {
            return rest.to_string();
        }
    }
    lower
}

/// A call found on a line: `M98 P<name>(...)`, `M98 P<name>` or the direct form `name(...)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MacroCall {
    pub valid: bool,
    /// Written as `name(arguments)` without `M98`.
    pub direct: bool,
    pub parenthesized: bool,
    /// A direct call whose closing parenthesis ends the statement.
    pub complete: bool,
    pub name: String,
    pub target: String,
    pub arguments: Vec<String>,
    /// Text after the name of a call without parentheses (`M98 PlogMessage text`).
    pub tail: String,
    /// Byte offset of the opening parenthesis in the statement.
    pub open: usize,
}

fn is_reserved_call_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let mut chars = upper.chars();
    if matches!(chars.next(), Some('G') | Some('M') | Some('O')) {
        let digits = &upper[1..];
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    matches!(
        upper.as_str(),
        "IF" | "ELIF"
            | "ELSE"
            | "ENDIF"
            | "WHILE"
            | "ENDWHILE"
            | "FOR"
            | "ENDFOR"
            | "SWITCH"
            | "CASE"
            | "DEFAULT"
            | "ENDSWITCH"
            | "FUNCTION"
            | "ENDFUNCTION"
            | "RETURN"
            | "LOCAL"
            | "LABEL"
            | "JUMP"
            | "GOTO"
            | "SELECT"
            | "SYNC"
            | "BREAK"
            | "CONTINUE"
    )
}

/// Parse `name(arguments)` at the start of a statement.
pub fn parse_direct_call(statement: &str) -> MacroCall {
    let mut call = MacroCall::default();
    let mut name_end = 0usize;
    for (at, ch) in statement.char_indices() {
        let ok = if at == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            is_word_char(ch)
        };
        if !ok {
            break;
        }
        name_end = at + ch.len_utf8();
    }
    if name_end == 0 {
        return call;
    }
    let after = &statement[name_end..];
    let open = name_end + (after.len() - after.trim_start().len());
    if !statement[open..].starts_with('(') {
        return call;
    }
    let name = &statement[..name_end];
    if is_reserved_call_name(name) {
        return call;
    }
    call.valid = true;
    call.direct = true;
    call.parenthesized = true;
    call.name = name.to_string();
    call.target = name
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    call.open = open;
    let masked = mask(statement);
    let mut depth = 1i32;
    for (at, ch) in masked.char_indices().skip_while(|(at, _)| *at <= open) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    call.complete = statement.get(at + 1..).unwrap_or("").trim().is_empty();
                    call.arguments = split_arguments(statement.get(open + 1..at).unwrap_or(""));
                    break;
                }
            }
            _ => {}
        }
    }
    call
}

/// Parse the call a line finally executes (after inline `IF ... THEN`).
pub fn parse_macro_call(input: &str, extensions: &[String]) -> MacroCall {
    let statement = effective_statement(input);
    let masked = mask(statement);
    let Some((name_start, name_end)) = match_m98(&masked) else {
        return parse_direct_call(statement);
    };
    let name = statement.get(name_start..name_end).unwrap_or("");
    let rest = statement.get(name_end..).unwrap_or("");
    let tail = rest.trim();
    let mut call = MacroCall {
        valid: true,
        direct: false,
        parenthesized: tail.starts_with('('),
        complete: true,
        name: name.to_string(),
        target: normalize_macro_target(name, extensions),
        arguments: Vec::new(),
        tail: tail.to_string(),
        open: 0,
    };
    if call.parenthesized {
        let open = name_end + (rest.len() - rest.trim_start().len());
        call.open = open;
        let inside = match statement.rfind(')') {
            Some(close) if close > open => statement.get(open + 1..close).unwrap_or(""),
            _ => statement.get(open + 1..).unwrap_or(""),
        };
        call.arguments = split_arguments(inside);
    }
    call
}

/// `^M98\s+([A-Za-z0-9_]+)` on masked text: the byte range of the name.
fn match_m98(masked: &str) -> Option<(usize, usize)> {
    let rest = strip_keyword(masked, "M98")?;
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return None;
    }
    let start = masked.len() - trimmed.len();
    let length = trimmed
        .char_indices()
        .find(|(_, ch)| !is_word_char(*ch))
        .map(|(at, _)| at)
        .unwrap_or(trimmed.len());
    if length == 0 {
        return None;
    }
    Some((start, start + length))
}

/// `robot0`, `conveyor1`, `encoder0`, `slider0`, `device2`: a concrete device id.
pub fn is_device_token(token: &str) -> bool {
    device_kind_prefix(token).is_some_and(|prefix| {
        let digits = &token[prefix.len()..];
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    })
}

/// The device family a token starts with, when it does.
pub fn device_kind_prefix(token: &str) -> Option<&'static str> {
    ["robot", "conveyor", "encoder", "slider", "device"]
        .into_iter()
        .find(|prefix| strip_keyword(token, prefix).is_some())
        // `io` is short enough to start other words: it is a device only before its number.
        .or_else(|| {
            strip_keyword(token, "io")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                .then_some("io")
        })
}

/// `KEYWORD <name>`: the name (without `#`, upper case) and its byte offset.
pub fn named_target(statement: &str, keyword: &str) -> Option<(String, usize)> {
    let rest = strip_keyword(statement, keyword)?;
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return None;
    }
    let offset = statement.len() - trimmed.len();
    let mut end = 0usize;
    for (at, ch) in trimmed.char_indices() {
        let ok = if at == 0 {
            ch == '#' || ch.is_ascii_alphabetic() || ch == '_'
        } else {
            is_word_char(ch)
        };
        if !ok {
            break;
        }
        end = at + ch.len_utf8();
    }
    if end == 0 {
        return None;
    }
    let name: String = trimmed[..end]
        .chars()
        .filter(|c| *c != '#')
        .collect::<String>()
        .to_ascii_uppercase();
    Some((name, offset))
}

/// `GOTO <digits>`: the target line number and the byte offset of the digits.
pub fn goto_target(statement: &str) -> Option<(i64, usize)> {
    let rest = strip_keyword(statement, "GOTO")?;
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return None;
    }
    let offset = statement.len() - trimmed.len();
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    if trimmed[digits.len()..]
        .chars()
        .next()
        .is_some_and(is_word_char)
    {
        return None;
    }
    Some((digits.parse::<i32>().unwrap_or(0) as i64, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_masks_respect_quotes() {
        assert_eq!(strip_comment("G01 X1 ; move"), "G01 X1 ");
        assert_eq!(strip_comment("#A = \"a;b\" ; c"), "#A = \"a;b\" ");
        let masked = mask("#A = \"é;\" ; c");
        assert_eq!(masked.len(), "#A = \"é;\" ; c".len());
        assert_eq!(masked.trim(), "#A =");
    }

    #[test]
    fn line_numbers() {
        assert_eq!(split_line_number("N10 G01"), (Some(10), "G01"));
        assert_eq!(split_line_number("  n5"), (Some(5), ""));
        assert_eq!(split_line_number("N10X"), (None, "N10X"));
        assert_eq!(split_line_number("NEXT"), (None, "NEXT"));
        assert_eq!(command("N10 if 1"), "IF");
    }

    #[test]
    fn inline_statements() {
        assert_eq!(inline_statement("IF 1 THEN JUMP A"), "JUMP A");
        assert_eq!(inline_statement("IF #Tag == \"THEN quoted\""), "");
        assert_eq!(inline_statement("ELSE G01 X1"), "G01 X1");
        assert_eq!(effective_statement("N1 IF 1 THEN IF 2 THEN M99 ; c"), "M99");
    }

    #[test]
    fn arguments_split_at_top_level_commas() {
        assert_eq!(
            split_arguments("\"a,b\", [1 + 2], max(3, 4)"),
            vec!["\"a,b\"", "[1 + 2]", "max(3, 4)"]
        );
        assert!(split_arguments("  ").is_empty());
        assert_eq!(split_arguments("robot0,,"), vec!["robot0", "", ""]);
    }

    #[test]
    fn macro_calls() {
        let call = parse_macro_call("M98 Pdelay(100)", &[]);
        assert!(call.valid && !call.direct && call.parenthesized);
        assert_eq!(call.target, "delay");
        assert_eq!(call.arguments, vec!["100"]);

        let call = parse_macro_call("m98 p_wait_until(1)", &[]);
        assert_eq!(call.target, "waituntil");

        let call = parse_macro_call("M98 P2000", &[]);
        assert_eq!(call.target, "2000");
        assert!(!call.parenthesized);

        let call = parse_macro_call("IF [1] THEN logMessage(\"A; B, C) (D\")", &[]);
        assert!(call.valid && call.direct && call.complete);
        assert_eq!(call.arguments, vec!["\"A; B, C) (D\""]);

        let call = parse_macro_call("delay(1) \"unexpected\"", &[]);
        assert!(call.direct && !call.complete);
        assert!(!parse_macro_call("G01(1)", &[]).valid);
        assert!(!parse_macro_call("IF(1)", &[]).valid);

        let plugins = vec!["probe".to_string()];
        assert_eq!(parse_macro_call("M98 Pprobe(1)", &plugins).target, "probe");
        assert_eq!(parse_macro_call("M98 probe(1)", &plugins).target, "probe");
    }

    #[test]
    fn subprogram_end_is_the_first_top_level_m99() {
        let lines: Vec<&str> = "M98 P2000\nO2000\nIF 1 THEN M99\nFOR #i = 1 TO 2\nWHILE 1\nIF 1\nSWITCH #i\nCASE 1\nM99\nENDSWITCH\nENDIF\nENDWHILE\nENDFOR\nN100 M99 ; definition boundary\n#Done = 1\n"
            .split('\n')
            .collect();
        assert_eq!(find_subprogram_end(&lines, 1), Some(13));
        let lines: Vec<&str> = "Omissing\n#X = 1\nOother\nM99\n".split('\n').collect();
        assert_eq!(find_subprogram_end(&lines, 0), None);
    }
}
