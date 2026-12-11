//! A compiled program: every line parsed once into a statement tree.
//!
//! GScript keeps the line as its unit of control flow (`GOTO`, `JUMP`, `N` numbers and `O`
//! subprograms address lines), so a program is a list of lines, each holding one parsed
//! statement. Statements that contain `[...]` outside of a call are *dynamic*: the brackets
//! are evaluated first and the resulting text is parsed when the line runs, which is how
//! `G01 X[#A + 5]` or `GOTO [#Next]` get their meaning.

use crate::expr::{self, Expr};
use crate::syntax::*;
use deltax_contract::{Point2, Point3, VarValue};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Debug)]
pub struct Program {
    pub lines: Vec<Line>,
    /// Upper-case label → line index.
    pub labels: HashMap<String, usize>,
    /// `N` number → line index.
    pub numbers: HashMap<i64, usize>,
    /// Upper-case function name → definition.
    pub functions: HashMap<String, FunctionDef>,
    /// Subprogram name (lower case, no `_`) → index of its `O` line.
    pub subprograms: HashMap<String, usize>,
    /// Names script extensions handle.
    pub extensions: Vec<String>,
}

impl Program {
    /// The program marks moves with the word `SYNC` at their end (`G01 X… Y… SYNC`), the
    /// way programs of Delta X Software 2 pick from a belt: its `SYNC` statements then only
    /// say the belt velocity.
    pub fn marks_moves(&self) -> bool {
        self.lines.iter().any(|line| {
            let mut words = line.text.split_whitespace();
            let first = words.next().unwrap_or("");
            let last = words.next_back().unwrap_or("");
            last.eq_ignore_ascii_case("SYNC") && !first.eq_ignore_ascii_case("SYNC")
        })
    }
}

#[derive(Clone, Debug)]
pub struct FunctionDef {
    pub parameters: Vec<String>,
    pub start: usize,
    pub end: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Line {
    /// The statement: no comment, no `N` prefix, trimmed.
    pub text: String,
    /// Upper-case first word.
    pub command: String,
    /// An `IF` that opens a block.
    pub block_if: bool,
    /// The value of a `CASE` line.
    pub case: Option<SwitchValue>,
    /// For an `O` line: the index of its final `M99`.
    pub subprogram_end: Option<usize>,
    pub unit: Unit,
}

// Nearly every line is `Static`: boxing the statement would cost an allocation per line to
// shrink the rare `Dynamic` one.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum Unit {
    Static(Stmt),
    Dynamic {
        parts: Vec<Part>,
        /// The line is G-code: every bracket must produce a finite number.
        device_payload: bool,
    },
}

#[derive(Clone, Debug)]
pub enum Part {
    Text(String),
    Bracket(Expr),
}

#[derive(Clone, Debug)]
pub enum SwitchValue {
    Text(String),
    /// Starts with `#`: the variable's text.
    Variable(String),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct Argument {
    pub raw: String,
    pub expr: Expr,
}

impl Argument {
    pub fn new(raw: &str) -> Self {
        Argument {
            raw: raw.to_string(),
            expr: expr::parse(raw),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Rhs {
    /// A quoted literal.
    Literal(String),
    /// `(x,y)` or `(x,y,z)`.
    Point(VarValue),
    Expr(Expr),
    /// `#Matrix.Map(x, y)` or `#Matrix.Map(#Point)`.
    Map {
        matrix: String,
        arguments: Vec<Argument>,
    },
    /// `#GetObjectInArea(id, X_MIN=a, X_MAX=b)`.
    AreaQuery(String),
}

#[derive(Clone, Debug)]
pub enum LocalInit {
    Default,
    Literal(String),
    Copy(String),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Nop,
    /// A statement that can only fail; the message is the runtime error.
    Error(String),
    Assign {
        name: String,
        value: Rhs,
    },
    Goto(i64),
    Jump(String),
    If {
        condition: Expr,
        inline: Option<Box<Unit>>,
    },
    Elif {
        condition: Expr,
        inline: Option<Box<Unit>>,
    },
    Else {
        inline: Option<Box<Unit>>,
    },
    EndIf,
    For {
        counter: String,
        start: Expr,
        limit: Expr,
        step: Option<Expr>,
    },
    ForEach {
        counter: String,
        list: String,
    },
    EndFor,
    While {
        condition: Option<Expr>,
    },
    EndWhile,
    Break,
    Continue,
    Switch {
        value: Option<SwitchValue>,
    },
    Case,
    Default,
    EndSwitch,
    FunctionDef,
    EndFunction,
    Return {
        value: Option<Expr>,
    },
    Local {
        name: String,
        init: LocalInit,
    },
    SubprogramDef,
    CallFunction {
        name: String,
        arguments: Vec<Expr>,
        target: Option<String>,
    },
    Primitive {
        primitive: &'static Primitive,
        call: MacroCall,
        arguments: Vec<Argument>,
    },
    /// A primitive provided by a script extension.
    Plugin {
        name: String,
        arguments: Vec<Argument>,
    },
    CallSubprogram {
        target: String,
    },
    SubprogramReturn,
    /// `SYNC [robotN] (vx, vy, vz) [AT t]` / `SYNC [robotN] OFF`. An empty `device` means
    /// the robot the program's plain G-code goes to; `at` is the expression after `AT`.
    Sync {
        device: String,
        vector: String,
        at: Option<String>,
    },
    Select {
        device: String,
    },
    Move {
        point: String,
        rest: Vec<String>,
        original: String,
    },
    /// A command for a device: with an explicit device prefix or routed by its code.
    Device {
        device: Option<String>,
        payload: String,
    },
}

static NUMERIC_FOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^FOR\s+(#?[A-Za-z0-9_][A-Za-z0-9_.]*)\s*=\s*(.+?)\s+TO\s+(.+?)(?:\s+STEP\s+(.+))?$",
    )
    .expect("valid regex")
});

static POINT_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\((-?[0-9]+(?:\.[0-9]+)?),(-?[0-9]+(?:\.[0-9]+)?),?(-?[0-9]+(?:\.[0-9]+)?)?\)")
        .expect("valid regex")
});

/// Compile a program. Never fails: statements that cannot run become [`Stmt::Error`].
pub fn compile(source: &str, extensions: &[String]) -> Program {
    let raw_lines = crate::analyzer::split_lines(source);
    let mut program = Program {
        lines: Vec::with_capacity(raw_lines.len()),
        labels: HashMap::new(),
        numbers: HashMap::new(),
        functions: HashMap::new(),
        subprograms: HashMap::new(),
        extensions: extensions.to_vec(),
    };
    let statements: Vec<(Option<i64>, &str)> = raw_lines
        .iter()
        .map(|raw| split_line_number(strip_comment(raw)))
        .collect();
    let commands: Vec<String> = statements
        .iter()
        .map(|(_, text)| {
            text.split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_uppercase()
        })
        .collect();

    // Names first: a call may come before the definition.
    for (index, (number, text)) in statements.iter().enumerate() {
        if let Some(number) = number {
            program.numbers.entry(*number).or_insert(index);
        }
        let mut tokens = text.split_whitespace();
        let _ = tokens.next();
        match commands[index].as_str() {
            "FUNCTION" => {
                let Some(second) = tokens.next() else {
                    continue;
                };
                let name = second
                    .split('(')
                    .next()
                    .unwrap_or("")
                    .trim_start_matches('#')
                    .to_ascii_uppercase();
                if name.is_empty() {
                    continue;
                }
                let parameters = match (text.find('('), text.rfind(')')) {
                    (Some(open), Some(close)) if close > open => {
                        split_arguments(&text[open + 1..close])
                            .into_iter()
                            .map(|p| p.trim_start_matches('#').trim().to_string())
                            .filter(|p| !p.is_empty())
                            .collect()
                    }
                    _ => Vec::new(),
                };
                let end = commands
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .find(|(_, c)| *c == "ENDFUNCTION")
                    .map(|(at, _)| at);
                program.functions.insert(
                    name,
                    FunctionDef {
                        parameters,
                        start: index,
                        end,
                    },
                );
            }
            "LABEL" => {
                if let Some(second) = tokens.next() {
                    let name = second.trim_start_matches('#').to_ascii_uppercase();
                    if !name.is_empty() {
                        program.labels.insert(name, index);
                    }
                }
            }
            command if is_subprogram_command(command) => {
                let name: String = command[1..]
                    .chars()
                    .filter(|c| *c != '_')
                    .collect::<String>()
                    .to_ascii_lowercase();
                program.subprograms.entry(name).or_insert(index);
            }
            _ => {}
        }
    }

    for (index, (_, text)) in statements.iter().enumerate() {
        let command = commands[index].clone();
        let block_if = command == "IF" && inline_statement(text).is_empty();
        let case = if command == "CASE" {
            let value = text
                .split_once(char::is_whitespace)
                .map(|(_, rest)| rest.trim())
                .unwrap_or("");
            let value = value.strip_suffix(':').unwrap_or(value).trim();
            Some(switch_value(value))
        } else {
            None
        };
        let subprogram_end = if is_subprogram_command(&command) {
            find_subprogram_end(&raw_lines, index)
        } else {
            None
        };
        let unit = if text.is_empty() {
            Unit::Static(Stmt::Nop)
        } else {
            parse_unit(text, &program)
        };
        program.lines.push(Line {
            text: text.to_string(),
            command,
            block_if,
            case,
            subprogram_end,
            unit,
        });
    }
    program
}

pub fn switch_value(text: &str) -> SwitchValue {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let first = chars.next();
    let last = chars.next_back();
    if matches!(first, Some('"') | Some('\'')) && first == last {
        return SwitchValue::Text(trimmed[1..trimmed.len() - 1].to_string());
    }
    if trimmed.starts_with('#') {
        return SwitchValue::Variable(trimmed.to_string());
    }
    SwitchValue::Expr(expr::parse(trimmed))
}

/// Parse one statement as written in the program.
pub fn parse_unit(text: &str, program: &Program) -> Unit {
    let direct = parse_direct_call(text);
    if direct.valid {
        if !direct.complete {
            return Unit::Static(Stmt::Error(format!(
                "Malformed call to {}. Use name(arguments).",
                direct.name
            )));
        }
        if program
            .functions
            .contains_key(&direct.name.to_ascii_uppercase())
        {
            return Unit::Static(Stmt::CallFunction {
                name: direct.name.to_ascii_uppercase(),
                arguments: direct.arguments.iter().map(|a| expr::parse(a)).collect(),
                target: None,
            });
        }
        if let Some(primitive) = find_primitive(&direct.target) {
            let arguments = direct.arguments.iter().map(|a| Argument::new(a)).collect();
            return Unit::Static(Stmt::Primitive {
                primitive,
                call: direct,
                arguments,
            });
        }
        if program.extensions.contains(&direct.target) {
            return Unit::Static(Stmt::Plugin {
                name: direct.target.clone(),
                arguments: direct.arguments.iter().map(|a| Argument::new(a)).collect(),
            });
        }
        if !direct.arguments.is_empty() {
            return Unit::Static(Stmt::Error(format!(
                "Undefined function call: {}.",
                direct.name
            )));
        }
        return Unit::Static(Stmt::CallSubprogram {
            target: direct.target,
        });
    }
    // An inline branch evaluates its condition first; the selected statement is parsed on
    // its own, brackets included.
    if !inline_statement(text).is_empty() {
        return Unit::Static(parse_plain(text, program));
    }
    // Primitives evaluate their own arguments.
    let call = parse_macro_call(text, &program.extensions);
    if call.valid && is_primitive(&call.target, &program.extensions) {
        return Unit::Static(parse_plain(text, program));
    }
    match bracket_template(text) {
        Ok(None) => Unit::Static(parse_plain(text, program)),
        Ok(Some(parts)) => {
            let command = command(text);
            let device_payload = is_device_token(&command) || is_gcode_word(&command);
            Unit::Dynamic {
                parts,
                device_payload,
            }
        }
        Err(message) => Unit::Static(Stmt::Error(message)),
    }
}

/// `G1`, `M03`, …
pub fn is_gcode_word(command: &str) -> bool {
    let mut chars = command.chars();
    matches!(chars.next(), Some('G') | Some('M') | Some('g') | Some('m'))
        && command.len() > 1
        && chars.all(|c| c.is_ascii_digit())
}

/// Split a statement at its top-level `[...]` groups. `None` when it has none.
fn bracket_template(text: &str) -> Result<Option<Vec<Part>>, String> {
    let mut parts: Vec<Part> = Vec::new();
    let mut quote: Option<char> = None;
    let mut literal_start = 0usize;
    let mut iter = text.char_indices();
    while let Some((at, ch)) = iter.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            continue;
        }
        if ch != '[' {
            continue;
        }
        // Find the matching bracket; quotes inside hide brackets.
        let mut depth = 1usize;
        let mut inner_quote: Option<char> = None;
        let mut close: Option<usize> = None;
        for (inner_at, inner) in iter.by_ref() {
            if let Some(q) = inner_quote {
                if inner == q {
                    inner_quote = None;
                }
                continue;
            }
            match inner {
                '\'' | '"' => inner_quote = Some(inner),
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(inner_at);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            return Err("Unclosed bracket in runtime expression.".to_string());
        };
        if at > literal_start {
            parts.push(Part::Text(text[literal_start..at].to_string()));
        }
        parts.push(Part::Bracket(expr::parse(&text[at..=close])));
        literal_start = close + 1;
    }
    if parts.is_empty() {
        return Ok(None);
    }
    if literal_start < text.len() {
        parts.push(Part::Text(text[literal_start..].to_string()));
    }
    Ok(Some(parts))
}

/// `#Name = value`: the name (without `#`) and the value text.
pub(crate) fn split_assignment(text: &str) -> Option<(&str, &str)> {
    let body = text.strip_prefix('#')?;
    let mut end = 0usize;
    for (at, ch) in body.char_indices() {
        let ok = if at == 0 {
            is_word_char(ch)
        } else {
            is_word_char(ch) || ch == '.'
        };
        if !ok {
            break;
        }
        end = at + ch.len_utf8();
    }
    if end == 0 {
        return None;
    }
    let rest = body[end..].trim_start().strip_prefix('=')?;
    if rest.starts_with('=') {
        return None;
    }
    let value = rest.trim();
    if value.is_empty() {
        return None;
    }
    Some((&body[..end], value))
}

/// The whole text is `#?NAME(arguments)`: the name and the argument text.
pub(crate) fn whole_call(text: &str) -> Option<(&str, &str)> {
    let body = text.strip_prefix('#').unwrap_or(text);
    let open = body.find('(')?;
    let name = body[..open].trim_end();
    if name.is_empty() || !name.chars().all(is_word_char) {
        return None;
    }
    let masked = mask(body);
    let mut depth = 0i32;
    for (at, ch) in masked.char_indices().skip_while(|(at, _)| *at < open) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    if at + 1 == body.len() {
                        return Some((name, &body[open + 1..at]));
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_assignment(name: &str, value: &str, program: &Program) -> Stmt {
    if let Some((function, arguments)) = whole_call(value) {
        let upper = function.to_ascii_uppercase();
        if program.functions.contains_key(&upper) {
            return Stmt::CallFunction {
                name: upper,
                arguments: split_arguments(arguments)
                    .iter()
                    .map(|a| expr::parse(a))
                    .collect(),
                target: Some(name.to_string()),
            };
        }
    }
    let first_token = value.split_whitespace().next().unwrap_or("");
    if value.starts_with('#') && first_token.contains(".Map(") {
        if let Some(map_at) = value.find(".Map(") {
            let open = map_at + 4;
            let masked = mask(value);
            let mut depth = 0i32;
            let mut close = None;
            for (at, ch) in masked.char_indices().skip_while(|(at, _)| *at < open) {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(at);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let matrix = value[..map_at].trim_start_matches('#').to_string();
            if let Some(close) = close {
                let inside = &value[open + 1..close];
                if !matrix.is_empty() && !inside.trim().is_empty() {
                    return Stmt::Assign {
                        name: name.to_string(),
                        value: Rhs::Map {
                            matrix,
                            arguments: split_arguments(inside)
                                .iter()
                                .map(|a| Argument::new(a))
                                .collect(),
                        },
                    };
                }
            }
        }
    }
    if strip_keyword(value, "#GetObjectInArea").is_some() {
        return Stmt::Assign {
            name: name.to_string(),
            value: Rhs::AreaQuery(value.to_string()),
        };
    }
    let mut chars = value.chars();
    let first = chars.next();
    let last = chars.next_back();
    if matches!(first, Some('"') | Some('\'')) && first == last {
        return Stmt::Assign {
            name: name.to_string(),
            value: Rhs::Literal(value[1..value.len() - 1].to_string()),
        };
    }
    let compact: String = value.chars().filter(|c| *c != ' ').collect();
    if compact.starts_with('(') {
        if let Some(found) = POINT_LITERAL.captures(&compact) {
            let number = |index: usize| {
                found
                    .get(index)
                    .and_then(|m| m.as_str().parse::<f64>().ok())
            };
            if let (Some(x), Some(y)) = (number(1), number(2)) {
                let point = match number(3) {
                    Some(z) => VarValue::Point3(Point3::at(x, y, z)),
                    None => VarValue::Point2(Point2 { x, y }),
                };
                return Stmt::Assign {
                    name: name.to_string(),
                    value: Rhs::Point(point),
                };
            }
        }
    }
    Stmt::Assign {
        name: name.to_string(),
        value: Rhs::Expr(expr::parse(value)),
    }
}

fn condition_text(text: &str, keyword: &str) -> String {
    let rest = strip_keyword(text, keyword).unwrap_or("");
    let masked = mask(rest);
    match find_word(&masked, "THEN") {
        Some(at) => rest[..at].trim().to_string(),
        None => rest.trim().to_string(),
    }
}

fn inline_unit(text: &str, program: &Program) -> Option<Box<Unit>> {
    let inline = inline_statement(text);
    if inline.is_empty() {
        return None;
    }
    // Each link of the chain is one level of recursion, here and when the line runs.
    if inline_depth(text, MAX_INLINE_DEPTH + 1) > MAX_INLINE_DEPTH {
        return Some(Box::new(Unit::Static(Stmt::Error(format!(
            "IF ... THEN is chained more than {MAX_INLINE_DEPTH} times on one line."
        )))));
    }
    Some(Box::new(parse_unit(without_line_number(inline), program)))
}

/// Collapse runs of spaces outside quotes into one space.
fn join_payload(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let mut pending_space = false;
    for ch in text.trim().chars() {
        if let Some(q) = quote {
            out.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
        }
        out.push(ch);
    }
    out
}

/// Parse a statement whose brackets (if any) are already evaluated.
pub fn parse_plain(text: &str, program: &Program) -> Stmt {
    let text = text.trim();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let Some(first) = tokens.first() else {
        return Stmt::Nop;
    };
    let command = first.to_ascii_uppercase();

    if (command == "MOVE" || command == "MOVETO") && tokens.len() >= 2 {
        return Stmt::Move {
            point: tokens[1].to_string(),
            rest: tokens[2..].iter().map(|t| t.to_string()).collect(),
            original: join_payload(text),
        };
    }
    if tokens.len() > 1 && is_device_token(first) {
        let payload = text[first.len()..].trim();
        return Stmt::Device {
            device: Some(first.to_ascii_lowercase()),
            payload: join_payload(payload),
        };
    }
    if let Some((name, value)) = split_assignment(text) {
        return parse_assignment(name, value, program);
    }

    match command.as_str() {
        "GOTO" => {
            let number = tokens
                .get(1)
                .and_then(|t| t.parse::<i32>().ok())
                .unwrap_or(0);
            Stmt::Goto(number as i64)
        }
        "JUMP" => match tokens.get(1) {
            Some(label) => Stmt::Jump(label.trim_start_matches('#').to_ascii_uppercase()),
            None => Stmt::Error("JUMP requires a label name.".to_string()),
        },
        "LABEL" => Stmt::Nop,
        "IF" => Stmt::If {
            condition: expr::parse(&condition_text(text, "IF")),
            inline: inline_unit(text, program),
        },
        "ELIF" => Stmt::Elif {
            condition: expr::parse(&condition_text(text, "ELIF")),
            inline: inline_unit(text, program),
        },
        "ELSE" => Stmt::Else {
            inline: inline_unit(text, program),
        },
        "ENDIF" => Stmt::EndIf,
        "FOR" => parse_for(text, &tokens),
        "ENDFOR" => Stmt::EndFor,
        "WHILE" => {
            let condition = strip_keyword(text, "WHILE").unwrap_or("").trim();
            Stmt::While {
                condition: if condition.is_empty() {
                    None
                } else {
                    Some(expr::parse(condition))
                },
            }
        }
        "ENDWHILE" => Stmt::EndWhile,
        "BREAK" => Stmt::Break,
        "CONTINUE" => Stmt::Continue,
        "SWITCH" => {
            let value = strip_keyword(text, "SWITCH").unwrap_or("").trim();
            Stmt::Switch {
                value: if value.is_empty() {
                    None
                } else {
                    Some(switch_value(value))
                },
            }
        }
        "CASE" => Stmt::Case,
        "DEFAULT" | "DEFAULT:" => Stmt::Default,
        "ENDSWITCH" => Stmt::EndSwitch,
        "FUNCTION" => Stmt::FunctionDef,
        "ENDFUNCTION" => Stmt::EndFunction,
        "RETURN" => {
            let value = strip_keyword(text, "RETURN").unwrap_or("").trim();
            Stmt::Return {
                value: if value.is_empty() {
                    None
                } else {
                    Some(expr::parse(value))
                },
            }
        }
        "LOCAL" => parse_local(text),
        "M98" => {
            let call = parse_macro_call(text, &program.extensions);
            if !call.valid {
                return Stmt::Error("M98 requires a macro or subprogram target.".to_string());
            }
            macro_statement(call, program)
        }
        "M99" => Stmt::SubprogramReturn,
        "SYNC" if tokens.len() > 2 && tokens[1].to_ascii_lowercase().contains("robot") => {
            sync_statement(tokens[1].to_ascii_lowercase(), &tokens[2..])
        }
        "SYNC"
            if tokens.len() > 1
                && (tokens[1].starts_with(['(', '#']) || tokens[1].eq_ignore_ascii_case("OFF")) =>
        {
            sync_statement(String::new(), &tokens[1..])
        }
        "SELECT" => match tokens.get(1) {
            Some(device) => Stmt::Select {
                device: device.to_ascii_lowercase(),
            },
            None => Stmt::Error("SELECT requires a concrete device such as robot0.".to_string()),
        },
        other if is_subprogram_command(other) => Stmt::SubprogramDef,
        _ => Stmt::Device {
            device: None,
            payload: join_payload(text),
        },
    }
}

fn macro_statement(call: MacroCall, program: &Program) -> Stmt {
    // Without parentheses the rest of the line is the single argument.
    let arguments: Vec<Argument> = if call.parenthesized {
        call.arguments.iter().map(|a| Argument::new(a)).collect()
    } else if call.tail.is_empty() {
        Vec::new()
    } else {
        vec![Argument::new(&call.tail)]
    };
    if let Some(primitive) = find_primitive(&call.target) {
        return Stmt::Primitive {
            primitive,
            call,
            arguments,
        };
    }
    if program.extensions.contains(&call.target) {
        return Stmt::Plugin {
            name: call.target,
            arguments,
        };
    }
    Stmt::CallSubprogram {
        target: call.target,
    }
}

fn parse_for(text: &str, tokens: &[&str]) -> Stmt {
    if tokens.len() >= 5
        && tokens[1].eq_ignore_ascii_case("EACH")
        && tokens[3].eq_ignore_ascii_case("IN")
    {
        return Stmt::ForEach {
            counter: tokens[2].trim_start_matches('#').to_string(),
            list: tokens[4].trim_start_matches('#').to_string(),
        };
    }
    match NUMERIC_FOR.captures(text) {
        Some(found) => {
            let part = |index: usize| found.get(index).map(|m| m.as_str()).unwrap_or("");
            Stmt::For {
                counter: part(1).trim_start_matches('#').to_string(),
                start: expr::parse(part(2)),
                limit: expr::parse(part(3)),
                step: if part(4).is_empty() {
                    None
                } else {
                    Some(expr::parse(part(4)))
                },
            }
        }
        None => Stmt::Error("Invalid FOR syntax.".to_string()),
    }
}

fn parse_local(text: &str) -> Stmt {
    let rest = strip_keyword(text, "LOCAL").unwrap_or("");
    let (name, init) = match rest.split_once('=') {
        Some((name, init)) => (name, Some(init.trim())),
        None => (rest, None),
    };
    let name = name.trim().trim_start_matches('#').trim().to_string();
    if name.is_empty() || name.contains('.') {
        return Stmt::Error("LOCAL requires a simple variable name.".to_string());
    }
    let init = match init {
        None => LocalInit::Default,
        Some(value) => {
            let mut chars = value.chars();
            let first = chars.next();
            let last = chars.next_back();
            if matches!(first, Some('"') | Some('\'')) && first == last {
                LocalInit::Literal(value[1..value.len() - 1].to_string())
            } else if value.starts_with('#') && !value.contains(|c| "+-*/%^<>=(".contains(c)) {
                LocalInit::Copy(value.to_string())
            } else {
                LocalInit::Expr(expr::parse(value))
            }
        }
    };
    Stmt::Local { name, init }
}

/// `SYNC` after its robot: the velocity, and the moment after `AT` when there is one.
fn sync_statement(device: String, words: &[&str]) -> Stmt {
    match words.iter().position(|w| w.eq_ignore_ascii_case("AT")) {
        Some(at) => Stmt::Sync {
            device,
            vector: words[..at].concat(),
            at: Some(words[at + 1..].join(" ")),
        },
        None => Stmt::Sync {
            device,
            vector: words.concat(),
            at: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stmt(text: &str) -> Stmt {
        let program = compile(text, &[]);
        match &program.lines[0].unit {
            Unit::Static(stmt) => stmt.clone(),
            Unit::Dynamic { .. } => panic!("dynamic"),
        }
    }

    #[test]
    fn statements_parse_to_the_right_kind() {
        assert!(matches!(
            stmt("#A = 1 + 2"),
            Stmt::Assign {
                value: Rhs::Expr(_),
                ..
            }
        ));
        assert!(
            matches!(stmt("#A=\"x\""), Stmt::Assign { value: Rhs::Literal(t), .. } if t == "x")
        );
        assert!(matches!(
            stmt("#P = (2, 3, -300)"),
            Stmt::Assign {
                value: Rhs::Point(VarValue::Point3(Point3 { .. })),
                ..
            }
        ));
        assert!(matches!(
            stmt("#M = #T.Map(2 + 1,3)"),
            Stmt::Assign {
                value: Rhs::Map { .. },
                ..
            }
        ));
        assert!(
            matches!(stmt("robot1 G01  X20"), Stmt::Device { device: Some(d), payload } if d == "robot1" && payload == "G01 X20")
        );
        assert!(matches!(stmt("G28"), Stmt::Device { device: None, .. }));
        assert!(matches!(stmt("#a == 1"), Stmt::Device { .. }));
        assert!(matches!(stmt("M98 P2000"), Stmt::CallSubprogram { target } if target == "2000"));
        assert!(
            matches!(stmt("delay(5)"), Stmt::Primitive { primitive, .. } if primitive.name == "delay")
        );
        assert!(
            matches!(stmt("M98 PlogMessage hello there"), Stmt::Primitive { arguments, .. } if arguments[0].raw == "hello there")
        );
        assert!(matches!(
            stmt("IF 1 THEN JUMP A"),
            Stmt::If {
                inline: Some(_),
                ..
            }
        ));
        assert!(
            matches!(stmt("SYNC robot0 (10, 0, 0)"), Stmt::Sync { vector, at: None, .. } if vector == "(10,0,0)")
        );
        assert!(
            matches!(stmt("SYNC (#Belt.X, 0, 0)"), Stmt::Sync { device, vector, .. } if device.is_empty() && vector == "(#Belt.X,0,0)")
        );
        assert!(
            matches!(stmt("SYNC OFF"), Stmt::Sync { device, vector, .. } if device.is_empty() && vector == "OFF")
        );
        assert!(
            matches!(stmt("SYNC #Belt at #P.Time + 1"), Stmt::Sync { vector, at: Some(at), .. } if vector == "#Belt" && at == "#P.Time + 1")
        );
        assert!(
            matches!(stmt("SYNC robot1 (0, 30, 0) AT #t"), Stmt::Sync { device, at: Some(at), .. } if device == "robot1" && at == "#t")
        );
        assert!(matches!(
            stmt("FOR #i = 1 TO 3 STEP 2"),
            Stmt::For { step: Some(_), .. }
        ));
        assert!(matches!(stmt("FOR EACH #o IN #List"), Stmt::ForEach { .. }));
        assert!(matches!(stmt("missing(1)"), Stmt::Error(_)));
        assert!(matches!(stmt("delay(1"), Stmt::Error(_)));
    }

    #[test]
    fn brackets_make_a_statement_dynamic() {
        let program = compile("G01 X[10 + 5] F200\n#A = \"[text]\"\nG01 X[1\n", &[]);
        assert!(matches!(
            &program.lines[0].unit,
            Unit::Dynamic { device_payload: true, parts } if parts.len() == 3
        ));
        assert!(matches!(
            &program.lines[1].unit,
            Unit::Static(Stmt::Assign { .. })
        ));
        assert!(matches!(
            &program.lines[2].unit,
            Unit::Static(Stmt::Error(_))
        ));
    }

    #[test]
    fn names_are_collected_before_statements() {
        let program = compile(
            "#R = #Sum(1, 2)\nSum(1, 2)\nFUNCTION Sum(a, #b)\nRETURN #a + #b\nENDFUNCTION\nN10 LABEL top\nO_my_sub\nM99\n",
            &[],
        );
        assert!(matches!(
            &program.lines[0].unit,
            Unit::Static(Stmt::CallFunction { target: Some(t), arguments, .. }) if t == "R" && arguments.len() == 2
        ));
        assert!(matches!(
            &program.lines[1].unit,
            Unit::Static(Stmt::CallFunction { target: None, .. })
        ));
        let sum = &program.functions["SUM"];
        assert_eq!(sum.parameters, vec!["a", "b"]);
        assert_eq!((sum.start, sum.end), (2, Some(4)));
        assert_eq!(program.labels["TOP"], 5);
        assert_eq!(program.numbers[&10], 5);
        assert_eq!(program.subprograms["mysub"], 6);
        assert_eq!(program.lines[6].subprogram_end, Some(7));
    }
}

#[cfg(test)]
mod robustness {
    use super::compile;

    /// Compiling is total: any text yields a program, never a panic.
    #[test]
    fn compile_never_panics_on_random_input() {
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let fragments: &[&str] = &[
            "IF ",
            "THEN ",
            "ELIF ",
            "ELSE",
            "ENDIF",
            "FOR ",
            "EACH ",
            "IN ",
            "TO ",
            "STEP ",
            "ENDFOR",
            "WHILE ",
            "ENDWHILE",
            "BREAK",
            "CONTINUE",
            "SWITCH ",
            "CASE ",
            "DEFAULT",
            "ENDSWITCH",
            "FUNCTION ",
            "ENDFUNCTION",
            "RETURN ",
            "LOCAL ",
            "LABEL ",
            "JUMP ",
            "GOTO ",
            "SELECT ",
            "SYNC ",
            "M98 ",
            "M99",
            "N10 ",
            "O2000",
            "#A",
            " = ",
            "==",
            "(",
            ")",
            "[",
            "]",
            "\"",
            ";",
            ",",
            "\n",
            "\t",
            "robot0 ",
            "G01 ",
            "X-5 ",
            "Pdelay",
            ".Map(",
            "#GetObjectInArea(",
            "#sin(",
            "1e999",
            "-",
            "+",
            ".",
            "é",
            "漢",
            "ſ",
        ];
        for round in 0..2000u32 {
            let mut bytes = Vec::new();
            let length = (next() % 160) as usize;
            if round % 2 == 0 {
                for _ in 0..length {
                    bytes.push((next() & 0xFF) as u8);
                }
            } else {
                for _ in 0..length / 3 {
                    let fragment = fragments[(next() % fragments.len() as u64) as usize];
                    bytes.extend_from_slice(fragment.as_bytes());
                }
            }
            let source = String::from_utf8_lossy(&bytes);
            let program = compile(&source, &[]);
            assert_eq!(
                program.lines.len(),
                crate::analyzer::split_lines(&source).len()
            );
        }
    }
}
