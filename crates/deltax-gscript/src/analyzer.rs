//! Static checks run before a program may start.
//!
//! `GS1xxx` are errors (the program is not run), `GS2xxx` are warnings. The codes and the
//! mistakes they stand for are the ones Delta X programs have always been checked against.

use crate::expr::is_expression_function;
use crate::program::{split_assignment, whole_call};
use crate::syntax::*;
use deltax_contract::{Diagnostic, Severity};
use std::collections::{HashMap, HashSet};

/// Result of analysing one program.
#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub diagnostics: Vec<Diagnostic>,
    /// Lines that hold a statement.
    #[cfg_attr(not(test), allow(dead_code))]
    pub executable_lines: usize,
}

impl Analysis {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BlockKind {
    If,
    For,
    While,
    Switch,
    Function,
}

impl BlockKind {
    fn name(self) -> &'static str {
        match self {
            BlockKind::If => "IF",
            BlockKind::For => "FOR",
            BlockKind::While => "WHILE",
            BlockKind::Switch => "SWITCH",
            BlockKind::Function => "FUNCTION",
        }
    }
}

struct Block {
    kind: BlockKind,
    line: u32,
    column: u32,
    else_seen: bool,
}

enum Target {
    Label(String),
    Line(i64),
    Subprogram(String),
}

struct Reference {
    line: u32,
    column: u32,
    target: Target,
}

struct Sink {
    diagnostics: Vec<Diagnostic>,
}

impl Sink {
    fn push(&mut self, code: &str, severity: Severity, line: u32, column: u32, message: String) {
        self.diagnostics.push(Diagnostic {
            code: code.to_string(),
            severity,
            line: line.max(1),
            column: column.max(1),
            end_column: None,
            message,
        });
    }

    fn error(&mut self, code: &str, line: u32, column: u32, message: impl Into<String>) {
        self.push(code, Severity::Error, line, column, message.into());
    }

    fn warning(&mut self, code: &str, line: u32, column: u32, message: impl Into<String>) {
        self.push(code, Severity::Warning, line, column, message.into());
    }
}

/// Split a program into lines the way every part of the language does.
pub fn split_lines(source: &str) -> Vec<String> {
    source
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_string)
        .collect()
}

fn has_argument(statement: &str) -> bool {
    statement.split_whitespace().nth(1).is_some()
}

fn select_is_valid(statement: &str) -> bool {
    let Some(rest) = strip_keyword(statement, "SELECT") else {
        return false;
    };
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return false;
    }
    let Some(prefix) = device_kind_prefix(trimmed) else {
        return false;
    };
    let after = &trimmed[prefix.len()..];
    let digits = after.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && !after[digits..].chars().next().is_some_and(is_word_char)
}

fn local_is_valid(statement: &str) -> bool {
    let Some(rest) = strip_keyword(statement, "LOCAL") else {
        return false;
    };
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return false;
    }
    let Some(name) = trimmed.strip_prefix('#') else {
        return false;
    };
    let mut end = 0usize;
    for (at, ch) in name.char_indices() {
        let ok = if at == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            is_word_char(ch)
        };
        if !ok {
            break;
        }
        end = at + ch.len_utf8();
    }
    if end == 0 {
        return false;
    }
    let tail = name[end..].trim_start();
    tail.is_empty() || tail.starts_with('=')
}

fn inside_loop(blocks: &[Block]) -> bool {
    for block in blocks.iter().rev() {
        match block.kind {
            BlockKind::Function => return false,
            BlockKind::For | BlockKind::While => return true,
            _ => {}
        }
    }
    false
}

fn validate_delimiters(statement: &str, line: u32, base: u32, sink: &mut Sink) {
    let mut stack: Vec<(char, u32)> = Vec::new();
    let mut quote: Option<char> = None;
    let mut count = 0u32;
    for (index, ch) in statement.chars().enumerate() {
        count = index as u32 + 1;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' | '[' => stack.push((ch, count)),
            ')' | ']' => {
                let expected = if ch == ')' { '(' } else { '[' };
                match stack.pop() {
                    Some((open, _)) if open == expected => {}
                    _ => {
                        sink.error("GS1002", line, base + count, "Unmatched closing delimiter.");
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    if quote.is_some() {
        sink.error("GS1003", line, base + count, "Unterminated string literal.");
    }
    if let Some((_, column)) = stack.last() {
        sink.error("GS1001", line, base + column, "Unclosed delimiter.");
    }
}

/// Analyse a program. `extensions` are the lower-case names script extensions handle.
pub fn analyze_with(source: &str, extensions: &[String]) -> Analysis {
    let lines = split_lines(source);
    let mut sink = Sink {
        diagnostics: Vec::new(),
    };
    let mut executable_lines = 0usize;
    let mut blocks: Vec<Block> = Vec::new();
    let mut line_numbers: HashSet<i64> = HashSet::new();
    let mut previous_number: i64 = -1;
    let mut labels: HashSet<String> = HashSet::new();
    let mut functions: HashSet<String> = HashSet::new();
    // Parameter count of each FUNCTION, and the statements that may call one.
    let mut arities: HashMap<String, usize> = HashMap::new();
    let mut callers: Vec<(u32, u32, &str)> = Vec::new();
    let mut subprograms: HashSet<String> = HashSet::new();
    let mut references: Vec<Reference> = Vec::new();
    let mut calls: Vec<(u32, u32, MacroCall)> = Vec::new();
    let mut cloud_warned = false;

    for (index, raw) in lines.iter().enumerate() {
        let line = index as u32 + 1;
        let uncommented = strip_comment(raw);
        let (number, statement) = split_line_number(uncommented);
        if statement.is_empty() {
            continue;
        }
        executable_lines += 1;
        // Columns point into the line as written.
        let base = column(uncommented, offset_in(uncommented, statement)) - 1;
        let start = base + 1;

        if let Some(number) = number {
            if !line_numbers.insert(number) {
                sink.error(
                    "GS1101",
                    line,
                    1,
                    format!("Duplicate program line N{number}."),
                );
            }
            if number <= previous_number {
                sink.warning(
                    "GS2101",
                    line,
                    1,
                    "Program line numbers are not increasing.",
                );
            }
            previous_number = number;
        }

        validate_delimiters(statement, line, base, &mut sink);

        let cmd = command(statement);
        let masked = mask(statement);
        if cmd != "FUNCTION" {
            callers.push((line, base, statement));
        }
        match cmd.as_str() {
            "IF" => {
                if !has_argument(statement) {
                    sink.error("GS1201", line, start, "IF has no condition.");
                }
                if inline_statement(statement).is_empty() {
                    blocks.push(Block {
                        kind: BlockKind::If,
                        line,
                        column: start,
                        else_seen: false,
                    });
                }
            }
            "ELIF" | "ELSE" => match blocks.last_mut() {
                Some(block) if block.kind == BlockKind::If => {
                    if cmd == "ELIF" {
                        if !has_argument(statement) {
                            sink.error("GS1206", line, start, "ELIF has no condition.");
                        }
                        if block.else_seen {
                            sink.error("GS1204", line, start, "ELIF cannot appear after ELSE.");
                        }
                    } else {
                        if block.else_seen {
                            sink.error(
                                "GS1203",
                                line,
                                start,
                                "An IF block can contain only one ELSE.",
                            );
                        }
                        block.else_seen = true;
                    }
                }
                _ => sink.error(
                    "GS1202",
                    line,
                    start,
                    format!("{cmd} is not inside an IF block."),
                ),
            },
            "ENDIF" => close_block(
                &mut blocks,
                BlockKind::If,
                "GS1205",
                "ENDIF has no matching IF.",
                line,
                start,
                &mut sink,
            ),
            "FOR" => {
                let has_to = find_word(&masked, "TO").is_some();
                let has_each = find_word(&masked, "EACH")
                    .is_some_and(|at| find_word_from(&masked, "IN", at + 4).is_some());
                if !has_to && !has_each {
                    sink.error("GS1301", line, start, "FOR syntax is incomplete.");
                }
                blocks.push(Block {
                    kind: BlockKind::For,
                    line,
                    column: start,
                    else_seen: false,
                });
            }
            "ENDFOR" => close_block(
                &mut blocks,
                BlockKind::For,
                "GS1302",
                "ENDFOR has no matching FOR.",
                line,
                start,
                &mut sink,
            ),
            "WHILE" => {
                if !has_argument(statement) {
                    sink.error("GS1310", line, start, "WHILE has no condition.");
                }
                blocks.push(Block {
                    kind: BlockKind::While,
                    line,
                    column: start,
                    else_seen: false,
                });
            }
            "ENDWHILE" => close_block(
                &mut blocks,
                BlockKind::While,
                "GS1311",
                "ENDWHILE has no matching WHILE.",
                line,
                start,
                &mut sink,
            ),
            "BREAK" | "CONTINUE" => {
                if !inside_loop(&blocks) {
                    sink.error(
                        "GS1312",
                        line,
                        start,
                        format!("{cmd} can only be used inside FOR or WHILE."),
                    );
                }
            }
            "SWITCH" => {
                if !has_argument(statement) {
                    sink.error("GS1320", line, start, "SWITCH requires a value.");
                }
                blocks.push(Block {
                    kind: BlockKind::Switch,
                    line,
                    column: start,
                    else_seen: false,
                });
            }
            "CASE" => match blocks.last() {
                Some(block) if block.kind == BlockKind::Switch => {
                    if !has_argument(statement) {
                        sink.error("GS1322", line, start, "CASE requires a value.");
                    } else if block.else_seen {
                        sink.error("GS1323", line, start, "CASE cannot appear after DEFAULT.");
                    }
                }
                _ => sink.error("GS1321", line, start, "CASE is not inside a SWITCH block."),
            },
            "DEFAULT" | "DEFAULT:" => match blocks.last_mut() {
                Some(block) if block.kind == BlockKind::Switch => {
                    if block.else_seen {
                        sink.error(
                            "GS1325",
                            line,
                            start,
                            "A SWITCH block can contain only one DEFAULT.",
                        );
                    }
                    block.else_seen = true;
                }
                _ => sink.error(
                    "GS1324",
                    line,
                    start,
                    "DEFAULT is not inside a SWITCH block.",
                ),
            },
            "ENDSWITCH" => close_block(
                &mut blocks,
                BlockKind::Switch,
                "GS1326",
                "ENDSWITCH has no matching SWITCH.",
                line,
                start,
                &mut sink,
            ),
            "FUNCTION" => {
                match named_target(statement, "FUNCTION") {
                    None => sink.error("GS1401", line, start, "FUNCTION requires a valid name."),
                    Some((name, _)) => {
                        arities
                            .entry(name.clone())
                            .or_insert(parameter_count(statement));
                        if !functions.insert(name.clone()) {
                            sink.error(
                                "GS1402",
                                line,
                                start,
                                format!("Duplicate function '{name}'."),
                            );
                        }
                    }
                }
                if blocks.iter().any(|b| b.kind == BlockKind::Function) {
                    sink.error(
                        "GS1403",
                        line,
                        start,
                        "Nested FUNCTION definitions are not supported.",
                    );
                }
                blocks.push(Block {
                    kind: BlockKind::Function,
                    line,
                    column: start,
                    else_seen: false,
                });
            }
            "ENDFUNCTION" => close_block(
                &mut blocks,
                BlockKind::Function,
                "GS1404",
                "ENDFUNCTION has no matching FUNCTION.",
                line,
                start,
                &mut sink,
            ),
            "LABEL" => match named_target(statement, "LABEL") {
                None => sink.error("GS1501", line, start, "LABEL requires a valid name."),
                Some((name, _)) => {
                    if !labels.insert(name.clone()) {
                        sink.error("GS1502", line, start, format!("Duplicate label '{name}'."));
                    }
                }
            },
            "JUMP" => match named_target(statement, "JUMP") {
                None => sink.error("GS1503", line, start, "JUMP requires a label name."),
                Some((name, at)) => references.push(Reference {
                    line,
                    column: base + column(statement, at),
                    target: Target::Label(name),
                }),
            },
            "GOTO" => match goto_target(statement) {
                None => sink.error("GS1601", line, start, "GOTO requires a numeric N target."),
                Some((number, at)) => references.push(Reference {
                    line,
                    column: base + column(statement, at),
                    target: Target::Line(number),
                }),
            },
            "SELECT" => {
                if !select_is_valid(statement) {
                    sink.error(
                        "GS1801",
                        line,
                        start,
                        "SELECT requires a concrete device such as robot0.",
                    );
                }
            }
            "LOCAL" => {
                if !blocks.iter().any(|b| b.kind == BlockKind::Function) {
                    sink.error(
                        "GS1410",
                        line,
                        start,
                        "LOCAL can only be declared inside FUNCTION.",
                    );
                }
                if !local_is_valid(statement) {
                    sink.error(
                        "GS1411",
                        line,
                        start,
                        "LOCAL requires a simple variable name.",
                    );
                }
            }
            other if is_subprogram_command(other) => {
                let name: String = other[1..].chars().filter(|c| *c != '_').collect();
                if !subprograms.insert(name.clone()) {
                    sink.error(
                        "GS1701",
                        line,
                        start,
                        format!("Duplicate subprogram O{name}."),
                    );
                }
                if find_subprogram_end(&lines, index).is_none() {
                    sink.error(
                        "GS1704",
                        line,
                        start,
                        "Subprogram definition has no final top-level M99.",
                    );
                }
            }
            _ => {}
        }

        if inline_depth(statement, MAX_INLINE_DEPTH + 1) > MAX_INLINE_DEPTH {
            sink.error(
                "GS1207",
                line,
                start,
                format!("IF ... THEN is chained more than {MAX_INLINE_DEPTH} times on one line."),
            );
        }

        let executable = effective_statement(statement);
        let executable_command = command(executable);
        let is_inline = executable.len() != statement.len();
        let inline_start = base + column(statement, offset_in(statement, executable));
        let call = parse_macro_call(statement, extensions);

        if is_inline && executable_command == "SELECT" && !select_is_valid(executable) {
            sink.error(
                "GS1801",
                line,
                inline_start,
                "SELECT requires a concrete device such as robot0.",
            );
        }
        if !call.direct
            && device_kind_prefix(&executable_command).is_some()
            && !is_device_token(&executable_command)
        {
            let token = executable.split_whitespace().next().unwrap_or("");
            sink.error(
                "GS1802",
                line,
                inline_start,
                format!("Invalid device target '{token}'."),
            );
        }
        if is_inline {
            match executable_command.as_str() {
                "JUMP" => match named_target(executable, "JUMP") {
                    None => sink.error("GS1503", line, inline_start, "JUMP requires a label name."),
                    Some((name, _)) => references.push(Reference {
                        line,
                        column: inline_start,
                        target: Target::Label(name),
                    }),
                },
                "GOTO" => match goto_target(executable) {
                    None => sink.error(
                        "GS1601",
                        line,
                        inline_start,
                        "GOTO requires a numeric N target.",
                    ),
                    Some((number, _)) => references.push(Reference {
                        line,
                        column: inline_start,
                        target: Target::Line(number),
                    }),
                },
                "BREAK" | "CONTINUE" if !inside_loop(&blocks) => {
                    sink.error(
                        "GS1312",
                        line,
                        inline_start,
                        format!("{executable_command} can only be used inside FOR or WHILE."),
                    );
                }
                _ => {}
            }
        }

        if call.valid {
            if !call.direct && !is_primitive(&call.target, extensions) {
                references.push(Reference {
                    line,
                    column: inline_start,
                    target: Target::Subprogram(call.target.to_ascii_uppercase()),
                });
            }
            calls.push((line, inline_start, call));
        } else if executable_command == "M98" {
            sink.error(
                "GS1703",
                line,
                inline_start,
                "M98 requires a macro or subprogram target.",
            );
        }

        if statement.starts_with('#') {
            if let Some(equals) = statement.find('=') {
                if statement[equals + 1..].trim().is_empty() {
                    sink.error(
                        "GS1901",
                        line,
                        base + column(statement, equals),
                        "Variable assignment has no value.",
                    );
                }
                if masked.to_ascii_lowercase().contains(".ispicked") {
                    sink.warning(
                        "GS2901",
                        line,
                        start,
                        "Directly changing IsPicked bypasses ownership semantics.",
                    );
                }
            }
        }

        if !cloud_warned && uses_unavailable_function(&masked, extensions) {
            cloud_warned = true;
            sink.warning(
                "GS2903",
                line,
                start,
                "This program uses cloud mapping or tracking functions that are not available \
                 in this version. It will stop with an error when it reaches them.",
            );
        }
    }

    for (line, base, statement) in callers {
        check_function_calls(statement, line, base, &arities, &mut sink);
    }

    let mut unavailable: HashSet<&'static str> = HashSet::new();
    for (line, column, call) in &calls {
        let (line, column) = (*line, *column);
        if call.direct && !call.complete {
            sink.error(
                "GS1921",
                line,
                column,
                format!("Malformed call to {}. Use name(arguments).", call.name),
            );
            continue;
        }
        if call.direct && functions.contains(&call.name.to_ascii_uppercase()) {
            continue;
        }
        let primitive = find_primitive(&call.target);
        let handled = extensions.contains(&call.target);
        if call.direct && primitive.is_none() && !handled {
            if !subprograms.contains(&call.target.to_ascii_uppercase()) {
                sink.error(
                    "GS1922",
                    line,
                    column,
                    format!("Unknown function or subprogram '{}'.", call.name),
                );
            } else if !call.arguments.is_empty() {
                sink.error(
                    "GS1923",
                    line,
                    column,
                    format!(
                        "Subprogram '{}' does not accept arguments. Use FUNCTION for parameters.",
                        call.name
                    ),
                );
            }
            continue;
        }
        let Some(primitive) = primitive else {
            continue;
        };
        let legacy = !call.parenthesized && primitive.legacy_bare;
        let count = call.arguments.len();
        if !legacy
            && (count < primitive.min_args
                || count > primitive.max_args
                || call.arguments.iter().any(|a| a.is_empty()))
        {
            sink.error(
                primitive.code,
                line,
                column,
                format!(
                    "{} expects {} to {} non-empty arguments; found {}.",
                    primitive.display, primitive.min_args, primitive.max_args, count
                ),
            );
        }
        match primitive.kind {
            PrimitiveKind::Core => {}
            PrimitiveKind::LegacyFlag => sink.warning(
                "GS2902",
                line,
                column,
                format!("{} is a legacy flag and has no effect.", primitive.display),
            ),
            PrimitiveKind::Extension => {
                if !handled && unavailable.insert(primitive.name) {
                    sink.warning(
                        "GS2903",
                        line,
                        column,
                        format!(
                            "{} is not available in this version. The program will stop with \
                             an error when it reaches this line.",
                            primitive.display
                        ),
                    );
                }
            }
        }
    }

    while let Some(block) = blocks.pop() {
        sink.error(
            "GS1004",
            block.line,
            block.column,
            format!("{} block is not closed.", block.kind.name()),
        );
    }

    for reference in &references {
        match &reference.target {
            Target::Label(name) => {
                if !labels.contains(name) {
                    sink.error(
                        "GS1504",
                        reference.line,
                        reference.column,
                        format!("Undefined label '{name}'."),
                    );
                }
            }
            Target::Line(number) => {
                if !line_numbers.contains(number) {
                    sink.error(
                        "GS1602",
                        reference.line,
                        reference.column,
                        format!("GOTO target N{number} does not exist."),
                    );
                }
            }
            Target::Subprogram(name) => {
                if !subprograms.contains(name) {
                    sink.error(
                        "GS1702",
                        reference.line,
                        reference.column,
                        format!("Undefined M98 macro or subprogram '{name}'."),
                    );
                }
            }
        }
    }

    validate_transfer_scopes(&lines, &mut sink);

    if executable_lines == 0 {
        sink.warning("GS2001", 1, 1, "The program contains no executable lines.");
    }

    let mut diagnostics = sink.diagnostics;
    diagnostics.sort_by(|a, b| {
        (a.line, a.column, severity_rank(a.severity)).cmp(&(
            b.line,
            b.column,
            severity_rank(b.severity),
        ))
    });
    Analysis {
        diagnostics,
        executable_lines,
    }
}

/// Parameters of a `FUNCTION Name(a, b)` line, counted as the runtime counts them.
fn parameter_count(statement: &str) -> usize {
    match (statement.find('('), statement.rfind(')')) {
        (Some(open), Some(close)) if close > open => split_arguments(&statement[open + 1..close])
            .iter()
            .filter(|p| !p.trim_start_matches('#').trim().is_empty())
            .count(),
        _ => 0,
    }
}

/// `#?name(` in masked text: where the call starts (its `#` included), the name, and the
/// offset of the opening parenthesis.
fn call_sites(masked: &str) -> Vec<(usize, &str, usize)> {
    let bytes = masked.as_bytes();
    let word = |at: usize| is_word_char(bytes[at] as char);
    let mut sites = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        if !(bytes[at].is_ascii_alphabetic() || bytes[at] == b'_') {
            at += 1;
            continue;
        }
        let start = at;
        while at < bytes.len() && word(at) {
            at += 1;
        }
        let begin = if start > 0 && bytes[start - 1] == b'#' {
            start - 1
        } else {
            start
        };
        // `#a.Map(`, `X10F(` and the like are not calls of a name.
        let attached = begin > 0 && (word(begin - 1) || matches!(bytes[begin - 1], b'.' | b'#'));
        let mut open = at;
        while open < bytes.len() && bytes[open].is_ascii_whitespace() {
            open += 1;
        }
        if !attached && bytes.get(open) == Some(&b'(') {
            sites.push((begin, &masked[start..at], open));
        }
    }
    sites
}

/// A device line or plain G-code sends its text as written: only `[...]` is evaluated.
fn sends_payload(command: &str) -> bool {
    let code = command.strip_prefix(['G', 'M']).is_some_and(|number| {
        !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || c == '.')
    });
    is_device_token(command) || (code && command != "M98")
}

/// A `FUNCTION` runs only as a statement of its own: `Name(arguments)` alone on its line or
/// after `THEN`, or `#Result = #Name(arguments)`. Anywhere else (a condition, an argument,
/// part of a sum) the runtime cannot call it, so the checker reports it where it is written.
fn check_function_calls(
    statement: &str,
    line: u32,
    base: u32,
    arities: &HashMap<String, usize>,
    sink: &mut Sink,
) {
    if arities.is_empty() {
        return;
    }
    let masked = mask(statement);
    let executable = effective_statement(statement);
    let executable_at = offset_in(statement, executable);
    // The call the line is made of, and how many arguments it passes.
    let direct = parse_direct_call(executable);
    let whole = if direct.valid && direct.complete {
        Some((executable_at, direct.arguments.len()))
    } else {
        split_assignment(executable).and_then(|(_, value)| {
            whole_call(value).map(|(_, arguments)| {
                (
                    offset_in(statement, value),
                    split_arguments(arguments).len(),
                )
            })
        })
    };
    let payload = sends_payload(&command(executable));
    for (at, name, open) in call_sites(&masked) {
        let upper = name.to_ascii_uppercase();
        let Some(&expected) = arities.get(&upper) else {
            continue;
        };
        let column = base + column(statement, at);
        match whole {
            Some((start, received)) if start == at => {
                if received != expected {
                    sink.error(
                        "GS1413",
                        line,
                        column,
                        format!(
                            "Function {name} expects {expected} argument(s), received {received}."
                        ),
                    );
                }
                continue;
            }
            _ => {}
        }
        // Math and cloud functions keep their meaning inside expressions.
        if is_expression_function(name) {
            continue;
        }
        if payload && at >= executable_at {
            let inside = &masked[executable_at..open];
            if inside.matches('[').count() <= inside.matches(']').count() {
                continue;
            }
        }
        sink.error(
            "GS1412",
            line,
            column,
            format!(
                "Function {name} cannot be called inside an expression. Call it on a line of \
                 its own, as #Result = #{name}(...), then use #Result."
            ),
        );
    }
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

fn close_block(
    blocks: &mut Vec<Block>,
    kind: BlockKind,
    code: &str,
    message: &str,
    line: u32,
    column: u32,
    sink: &mut Sink,
) {
    match blocks.last() {
        Some(block) if block.kind == kind => {
            blocks.pop();
        }
        _ => sink.error(code, line, column, message),
    }
}

/// Cloud-mapping functions and the legacy area query need an extension.
fn uses_unavailable_function(masked: &str, extensions: &[String]) -> bool {
    let lower = masked.to_ascii_lowercase();
    for marker in ["cloudpoint", "getobjectinarea"] {
        let mut from = 0usize;
        while let Some(found) = lower[from..].find(marker) {
            let start = from + found;
            let name_end = lower[start..]
                .char_indices()
                .find(|(_, ch)| !is_word_char(*ch))
                .map(|(at, _)| start + at)
                .unwrap_or(lower.len());
            let name = &lower[start..name_end];
            let is_call = lower[name_end..].trim_start().starts_with('(');
            let whole = start == 0
                || !lower[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| is_word_char(c) || c == '.');
            if is_call && whole && !extensions.iter().any(|n| n == name) {
                return true;
            }
            from = name_end.max(start + marker.len());
        }
    }
    false
}

/// A `JUMP`/`GOTO` may not enter or leave a conditional, loop, function or subprogram.
fn validate_transfer_scopes(lines: &[String], sink: &mut Sink) {
    #[derive(Clone, PartialEq)]
    enum Scope {
        Subprogram(usize),
        Block(BlockKind, usize, u32),
    }
    let mut scopes: Vec<Scope> = Vec::new();
    let mut region: Option<(usize, usize)> = None;
    let mut ancestry: Vec<Vec<Scope>> = Vec::with_capacity(lines.len());
    let mut labels: HashMap<String, usize> = HashMap::new();
    let mut numbered: HashMap<i64, usize> = HashMap::new();
    let mut transfers: Vec<(usize, Target)> = Vec::new();

    for (index, raw) in lines.iter().enumerate() {
        let uncommented = strip_comment(raw);
        let (number, statement) = split_line_number(uncommented);
        let cmd = command(statement);
        if is_subprogram_command(&cmd) {
            if let Some(end) = find_subprogram_end(lines, index) {
                region = Some((index, end));
            }
        }
        match (scopes.last_mut(), cmd.as_str()) {
            (Some(Scope::Block(BlockKind::If, _, branch)), "ELIF" | "ELSE") => *branch += 1,
            (Some(Scope::Block(BlockKind::Switch, _, branch)), "CASE" | "DEFAULT" | "DEFAULT:") => {
                *branch += 1
            }
            _ => {}
        }
        if closes_block(&cmd) {
            scopes.pop();
        }
        let mut current: Vec<Scope> = Vec::with_capacity(scopes.len() + 1);
        if let Some((start, end)) = region {
            if index <= end {
                current.push(Scope::Subprogram(start));
            } else {
                region = None;
            }
        }
        current.extend(scopes.iter().cloned());
        ancestry.push(current);

        if statement.is_empty() {
            continue;
        }
        if let Some(number) = number {
            numbered.insert(number, index);
        }
        if cmd == "LABEL" {
            if let Some((name, _)) = named_target(statement, "LABEL") {
                labels.insert(name, index);
            }
        }
        let executable = effective_statement(statement);
        match command(executable).as_str() {
            "JUMP" => {
                if let Some((name, _)) = named_target(executable, "JUMP") {
                    transfers.push((index, Target::Label(name)));
                }
            }
            "GOTO" => {
                if let Some((number, _)) = goto_target(executable) {
                    transfers.push((index, Target::Line(number)));
                }
            }
            _ => {}
        }
        let kind = match cmd.as_str() {
            "IF" if inline_statement(statement).is_empty() => Some(BlockKind::If),
            "FOR" => Some(BlockKind::For),
            "WHILE" => Some(BlockKind::While),
            "SWITCH" => Some(BlockKind::Switch),
            "FUNCTION" => Some(BlockKind::Function),
            _ => None,
        };
        if let Some(kind) = kind {
            scopes.push(Scope::Block(kind, index, 0));
        }
    }

    for (index, target) in transfers {
        let destination = match &target {
            Target::Label(name) => labels.get(name),
            Target::Line(number) => numbered.get(number),
            Target::Subprogram(_) => None,
        };
        let Some(destination) = destination else {
            continue;
        };
        if ancestry[index] != ancestry[*destination] {
            let raw = &lines[index];
            let uncommented = strip_comment(raw);
            let statement = without_line_number(uncommented);
            sink.error(
                "GS1603",
                index as u32 + 1,
                column(uncommented, offset_in(uncommented, statement)),
                "Jump crosses a conditional, loop, function, or subprogram scope.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_count(analysis: &Analysis) -> usize {
        analysis
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// The checker accepts a FUNCTION call exactly where the compiled program runs it as a
    /// call. Anywhere else the runtime evaluates it as an expression, and expressions know
    /// only math and cloud functions (`GSR1002 Unknown expression function`).
    #[test]
    fn function_calls_are_accepted_exactly_where_they_run() {
        use crate::program::{compile, Stmt, Unit};
        fn runs_as_call(unit: &Unit) -> bool {
            match unit {
                Unit::Static(Stmt::CallFunction { .. }) => true,
                Unit::Static(
                    Stmt::If {
                        inline: Some(unit), ..
                    }
                    | Stmt::Elif {
                        inline: Some(unit), ..
                    }
                    | Stmt::Else { inline: Some(unit) },
                ) => runs_as_call(unit),
                _ => false,
            }
        }
        #[derive(Debug, PartialEq)]
        enum Runs {
            /// Accepted, and run as a call.
            Call,
            /// Accepted: device text that is sent as written, never evaluated.
            Text,
            /// Refused with this code at this column. The flag: the line itself runs as a
            /// call (whose argument count or arguments are wrong).
            Refused(&'static str, u32, bool),
        }
        let header = "FUNCTION Reachable(x, y)\nRETURN 1\nENDFUNCTION\n#X = 1\n#Y = 2\n";
        let rows = [
            ("Reachable(1, 2)", Runs::Call),
            ("#Ok = #Reachable(#X, #Y)", Runs::Call),
            ("#Ok = reachable(1, 2)", Runs::Call),
            ("IF 1 THEN #Ok = #Reachable(1, 2)", Runs::Call),
            ("IF #X > 0 THEN Reachable(1, 2)", Runs::Call),
            ("robot0 Reachable(1, 2)", Runs::Text),
            ("logMessage(\"Reachable(1, 2)\")", Runs::Text),
            (
                "assert(Reachable(#X, #Y), \"out of reach\")",
                Runs::Refused("GS1412", 8, false),
            ),
            (
                "assert(#Reachable(#X, #Y), \"out of reach\")",
                Runs::Refused("GS1412", 8, false),
            ),
            (
                "#Ok = #Reachable(1, 2) + 0",
                Runs::Refused("GS1412", 7, false),
            ),
            (
                "IF Reachable(1, 2) THEN #Ok = 1",
                Runs::Refused("GS1412", 4, false),
            ),
            (
                "robot0 G01 X[Reachable(1, 2)]",
                Runs::Refused("GS1412", 14, false),
            ),
            (
                "#Ok = #Reachable(Reachable(1, 2), 2)",
                Runs::Refused("GS1412", 18, true),
            ),
            ("Reachable(1)", Runs::Refused("GS1413", 1, true)),
            (
                "#Ok = #Reachable(1, 2, 3)",
                Runs::Refused("GS1413", 7, true),
            ),
        ];
        for (line, expected) in rows {
            let source = format!("{header}{line}\n");
            let errors: Vec<(String, u32, u32)> = analyze_with(&source, &[])
                .diagnostics
                .into_iter()
                .filter(|d| d.severity == Severity::Error)
                .map(|d| (d.code, d.line, d.column))
                .collect();
            let program = compile(&source, &[]);
            let as_call = runs_as_call(&program.lines[5].unit);
            match expected {
                Runs::Call => {
                    assert!(errors.is_empty(), "{line}: {errors:?}");
                    assert!(as_call, "{line}");
                }
                Runs::Text => {
                    assert!(errors.is_empty(), "{line}: {errors:?}");
                    assert!(!as_call, "{line}");
                }
                Runs::Refused(code, column, call) => {
                    assert_eq!(errors, vec![(code.to_string(), 6, column)], "{line}");
                    assert_eq!(as_call, call, "{line}");
                }
            }
        }
        // A FUNCTION named like a math function: the expression keeps the math meaning.
        let shadow = "FUNCTION abs(x)\nRETURN 7\nENDFUNCTION\n#A = abs(-1) + 1\n";
        assert_eq!(error_count(&analyze_with(shadow, &[])), 0);
    }

    /// Legacy case `acceptsStructuredTrackingProgram`: eleven executable lines.
    #[test]
    fn counts_executable_lines() {
        let source = "\nN10 SELECT robot0\nN20 #Owner = \"robot0\"\nN30 M98 PcaptureAndDetect(0)\nN40 M98 PclaimObject(0, #Target, #Owner, 0, 300, -100, 100, -1, 5000)\nN50 IF [#Target.Found == 1] THEN\nN60   G01 X[#Target.X] Y[#Target.Y] Z-120 F500\nN70   M98 PcompleteObject(0, #Target.UID, #Owner)\nN80 ELSE\nN90   M98 Pdelay(20)\nN100 ENDIF\nN110 GOTO 30\n";
        let analysis = analyze_with(source, &[]);
        assert!(!analysis.has_errors(), "{:?}", analysis.diagnostics);
        assert_eq!(analysis.executable_lines, 11);
        assert_eq!(analyze_with("; nothing\n\n", &[]).executable_lines, 0);
    }

    /// Legacy case `pluginNameStartingWithPIsNormalizedOnce`: a plugin called
    /// `probe` is reachable as `M98 Pprobe(..)` and as `probe(..)`.
    #[test]
    fn extension_names_are_known_calls() {
        let extensions = vec!["probe".to_string()];
        for source in [
            "IF 1 THEN M98 Pprobe(1)",
            "IF 1 THEN probe(1)",
            "probe(1)\n",
        ] {
            let analysis = analyze_with(source, &extensions);
            assert_eq!(
                error_count(&analysis),
                0,
                "{source}: {:?}",
                analysis.diagnostics
            );
        }
        // Without the extension the same calls are unknown, as in the legacy analyzer.
        let analysis = analyze_with("IF 1 THEN M98 Pprobe(1)", &[]);
        assert!(analysis.diagnostics.iter().any(|d| d.code == "GS1702"));
        let analysis = analyze_with("IF 1 THEN probe(1)", &[]);
        assert!(analysis.diagnostics.iter().any(|d| d.code == "GS1922"));
    }

    /// An extension that handles a built-in feature primitive silences the
    /// "not available in this version" warning.
    #[test]
    fn handled_feature_primitives_do_not_warn() {
        let source = "M98 PcaptureAndDetect(0)\n#N = #cloudPointGetCount()\n";
        let plain = analyze_with(source, &[]);
        assert_eq!(
            plain
                .diagnostics
                .iter()
                .filter(|d| d.code == "GS2903")
                .count(),
            2,
            "{:?}",
            plain.diagnostics
        );
        let extensions = vec![
            "captureanddetect".to_string(),
            "cloudpointgetcount".to_string(),
        ];
        let handled = analyze_with(source, &extensions);
        assert!(handled.diagnostics.is_empty(), "{:?}", handled.diagnostics);
    }
}
