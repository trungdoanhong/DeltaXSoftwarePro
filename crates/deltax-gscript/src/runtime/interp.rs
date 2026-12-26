//! The interpreter: runs one compiled program, one statement at a time.

use super::started::Started;
use super::{interrupted, Reporter, Signal};
use crate::expr::{self, cloud_text_argument, eval, Expr, Scope};
use crate::halt::Halt;
use crate::program::*;
use crate::syntax::{
    device_kind_prefix, is_device_token, primitive_suffix, strip_keyword, MacroCall, Primitive,
    PrimitiveKind,
};
use crate::value::*;
use crate::RuntimeContext;
use async_trait::async_trait;
use deltax_contract::*;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// The variable a program asks a check with.
const CHECKED: &str = "Checked";
/// Statements run back to back before the interpreter lets other tasks run.
const SLICE_STATEMENTS: u32 = 64;
const SLICE_TIME: Duration = Duration::from_millis(5);
const MAX_SUBPROGRAM_DEPTH: usize = 20;
const MAX_FUNCTION_DEPTH: usize = 200;
const MAX_DURATION_MS: i64 = 86_400_000;
/// How long a robot may take to leave the conveyor it follows.
const RELEASE_GRACE: Duration = Duration::from_millis(1000);
/// How long a stopped worker waits for the device layer to confirm its stop.
const DEVICE_SETTLE_GRACE: Duration = Duration::from_millis(300);
const FAULT_SETTLE_GRACE: Duration = Duration::from_millis(50);

type Res<T> = std::result::Result<T, Halt>;
type Step<'a> = Pin<Box<dyn Future<Output = Res<()>> + Send + 'a>>;

/// How a run ended and where.
pub(crate) struct Outcome {
    pub halt: Option<Halt>,
    /// 1-based line of the last statement that ran.
    pub line: u32,
    /// Active calls, outermost first, for error messages.
    pub trace: String,
}

enum LoopKind {
    Numeric {
        counter: String,
        current: f32,
        limit: f32,
        step: f32,
    },
    Each {
        counter: String,
        list: String,
        index: usize,
    },
}

struct ForLoop {
    kind: LoopKind,
    start: usize,
    end: usize,
    if_depth: usize,
    switch_depth: usize,
    nesting: u64,
}

struct WhileLoop {
    start: usize,
    end: usize,
    if_depth: usize,
    switch_depth: usize,
    nesting: u64,
}

struct Frame {
    target: Option<String>,
    subprogram_depth: usize,
    if_depth: usize,
    for_depth: usize,
    while_depth: usize,
    switch_depth: usize,
    trace_depth: usize,
    locals: HashMap<String, VarValue>,
}

struct SubFrame {
    return_line: usize,
    if_depth: usize,
    for_depth: usize,
    while_depth: usize,
    switch_depth: usize,
    function_depth: usize,
    trace_depth: usize,
}

struct Routing {
    robot: String,
    conveyor: String,
    encoder: String,
    slider: String,
    device: String,
    active: Option<String>,
}

impl Routing {
    fn new(default_device: Option<&str>) -> Self {
        let mut routing = Routing {
            robot: "robot0".to_string(),
            conveyor: "conveyor0".to_string(),
            encoder: "encoder0".to_string(),
            slider: "slider0".to_string(),
            device: "device0".to_string(),
            active: None,
        };
        if let Some(device) = default_device {
            let device = device.trim();
            if !device.is_empty() {
                routing.select(device);
            }
        }
        routing
    }

    /// Make `device` the default of its family and the target of plain G-code.
    fn select(&mut self, device: &str) {
        let lower = device.to_ascii_lowercase();
        // A PLC or I/O module takes signal lines only (`io0 Done=1`): writing to it never
        // makes it the target of the G-code that follows.
        if device_kind_prefix(&lower) == Some("io") {
            return;
        }
        if lower.contains("robot") {
            self.robot = lower.clone();
        } else if lower.contains("conveyor") {
            self.conveyor = lower.clone();
        } else if lower.contains("encoder") {
            self.encoder = lower.clone();
        } else if lower.contains("slider") {
            self.slider = lower.clone();
        } else if lower.contains("device") {
            self.device = lower.clone();
        }
        self.active = Some(if is_device_token(device) {
            lower
        } else {
            // An id that does not follow the family naming: keep it as written.
            device.to_string()
        });
    }

    /// The device a line without prefix goes to.
    fn route(&self, payload: &str) -> String {
        let code = payload
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        match code.as_str() {
            "M310" | "M311" | "M312" | "M313" | "M314" | "M315" => self.conveyor.clone(),
            "M320" | "M321" | "M322" | "M323" => self.slider.clone(),
            "M316" | "M317" | "M318" | "M319" | "M422" => self.encoder.clone(),
            _ => self.active.clone().unwrap_or_else(|| self.robot.clone()),
        }
    }
}

pub(crate) struct Interp {
    ctx: RuntimeContext,
    program: Arc<Program>,
    id: ProgramId,
    signal: watch::Receiver<Signal>,
    reporter: Arc<Reporter>,
    /// `#Checked` in this run ([`crate::RunRequest::checked`]).
    check: Option<bool>,
    /// Points this run has said it changed.
    told: HashSet<String>,
    pc: usize,
    /// Index of the line being executed.
    line: usize,
    if_stack: Vec<bool>,
    for_stack: Vec<ForLoop>,
    while_stack: Vec<WhileLoop>,
    switch_stack: Vec<usize>,
    call_stack: Vec<Frame>,
    return_stack: Vec<usize>,
    sub_stack: Vec<SubFrame>,
    trace: Vec<String>,
    next_nesting: u64,
    routing: Routing,
    /// What this program set in motion; the pool stops it when the program ends early.
    started: Arc<Started>,
    block_ends: HashMap<usize, Option<usize>>,
    /// The output already says that the speed limit slowed a move of this run.
    speed_noted: bool,
    /// Robots this program made follow a conveyor (`SYNC`) and has not released yet.
    following: Vec<String>,
    /// A path being written between `PATH BEGIN` and `PATH END`.
    path: Option<PathBlock>,
}

/// A path written between `PATH BEGIN` and `PATH END`, a move on each line: the moves are
/// gathered, not sent, and go to the robot as one line, `PATH … | G01 … | …`, at its end.
/// The robot plays them as one move without stopping at their points.
struct PathBlock {
    device: String,
    /// `PATH` and the words written after `PATH BEGIN` (speed, output).
    head: String,
    moves: Vec<String>,
    /// Index of the `PATH BEGIN` line.
    line: usize,
}

/// The most moves in one path (the robot's own limit).
const PATH_MOVES: usize = 5000;

/// A straight or circular move, `G01` `G02` `G03` (`G00` `G0` `G1` … too).
fn is_path_move(payload: &str) -> bool {
    let head = payload.split_whitespace().next().unwrap_or_default();
    let Some(code) = head.strip_prefix(['G', 'g']) else {
        return false;
    };
    matches!(code.trim_start_matches('0'), "" | "1" | "2" | "3") && !code.is_empty()
}

/// The call stack as text. A long one (runaway recursion) keeps its two ends.
fn trace_text(trace: &[String]) -> String {
    const HEAD: usize = 6;
    const TAIL: usize = 4;
    if trace.len() <= HEAD + TAIL + 1 {
        return trace.join(" -> ");
    }
    format!(
        "{} -> ... {} more ... -> {}",
        trace[..HEAD].join(" -> "),
        trace.len() - HEAD - TAIL,
        trace[trace.len() - TAIL..].join(" -> ")
    )
}

fn signal_halt(signal: Signal) -> Halt {
    match signal {
        Signal::CellFault => Halt::CellFaulted,
        _ => Halt::Stopped,
    }
}

fn quoted(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let first = chars.next()?;
    let last = chars.next_back()?;
    if (first == '"' || first == '\'') && first == last {
        Some(&text[1..text.len() - 1])
    } else {
        None
    }
}

/// A result or owner name given as an argument: quotes and `#` are optional.
fn identifier(raw: &str) -> String {
    let trimmed = raw.trim();
    let inner = quoted(trimmed).unwrap_or(trimmed);
    inner.trim().trim_start_matches('#').trim().to_string()
}

/// Status queries a robot answers without moving.
fn is_info_query(device: &str, command: &str) -> bool {
    let robot = strip_keyword(device, "robot")
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    robot
        && matches!(
            command.trim().to_ascii_uppercase().as_str(),
            "POSITION"
                | "POSITIONOFFSET"
                | "ANGLE"
                | "G93"
                | "M114"
                | "ISDELTA"
                | "ROBOTMODEL"
                | "FIRMWAREVERSION"
        )
}

/// A robot command with a known endpoint: its answer says the robot stands still. An arm's
/// moves by joint angles (G06, G07) end at their point too.
fn finite_robot_command(device: &str, command: &str) -> bool {
    let word = command.split_whitespace().next().unwrap_or("");
    device_kind_prefix(device) == Some("robot")
        && matches!(
            word.to_ascii_uppercase().as_str(),
            "G0" | "G00"
                | "G1"
                | "G01"
                | "G6"
                | "G06"
                | "G7"
                | "G07"
                | "G2"
                | "G02"
                | "G3"
                | "G03"
                | "G4"
                | "G04"
                | "G28"
                | "G90"
                | "G91"
                | "PATH"
        )
}

/// Whether a robot may go on moving after it answered `command` without the app knowing: a
/// jog, or a line the app does not understand. Settings and outputs (`M…`) move nothing, and
/// `SYNC` has a state of its own.
fn may_go_on(device: &str, command: &str) -> bool {
    let word = command
        .split(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let setting = word
        .strip_prefix('M')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
    device_kind_prefix(device) == Some("robot")
        && !setting
        && word != "SYNC"
        && !finite_robot_command(device, command)
}

/// A plain `G28` (home every axis), the line a program homes a robot with.
fn is_home_line(command: &str) -> bool {
    let mut words = command.split(';').next().unwrap_or("").split_whitespace();
    words.next().is_some_and(|w| w.eq_ignore_ascii_case("G28")) && words.next().is_none()
}

/// The reply a script sees: the last data line, else the acknowledgement.
fn response_text(replies: &[String]) -> String {
    replies
        .iter()
        .rev()
        .find(|line| !line.trim().eq_ignore_ascii_case("ok"))
        .or_else(|| replies.last())
        .map(|line| line.trim().to_string())
        .unwrap_or_default()
}

/// `I2` → digital input 2, `A0` → analog input 0.
fn io_point(field: &str) -> Option<(bool, u8)> {
    let analog = match field.as_bytes().first()? {
        b'I' => false,
        b'A' => true,
        _ => return None,
    };
    let digits = &field[1..];
    (!digits.is_empty() && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
        .map(|index| (analog, index))
}

/// The first number written in `line` (`"ST,GS,+  12.50 kg"` → 12.5), as a scale sends it.
fn first_number(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if !bytes[start].is_ascii_digit() {
            start += 1;
            continue;
        }
        let mut end = start;
        let mut dot = false;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || (bytes[end] == b'.' && !dot)) {
            dot |= bytes[end] == b'.';
            end += 1;
        }
        // The sign may stand apart from the digits ("+  12.50", "- 3").
        let before = line[..start].trim_end();
        let negative = before.ends_with('-');
        let value: f64 = line[start..end].trim_end_matches('.').parse().ok()?;
        return Some(if negative { -value } else { value });
    }
    None
}

/// A field of a live device (`robot0.X`, `conveyor0.Speed`, a signal `io0.Start`, the last
/// line of a text device `device0.Text`), when the device knows it.
fn device_field(info: &DeviceInfo, field: &str) -> Option<VarValue> {
    let field = field.to_ascii_uppercase();
    let number = |value: Option<f64>| value.map(VarValue::Number);
    if field == "CONNECTED" {
        return Some(VarValue::Bool(
            info.connection == ConnectionState::Connected,
        ));
    }
    // A program made for a simulated cell asks this before it moves: positions that were
    // never checked on a real machine must not run on one.
    if field == "SIMULATED" {
        return Some(VarValue::Bool(matches!(
            info.config.link,
            LinkConfig::Simulated { .. }
        )));
    }
    // What a device says is trusted only while it is connected: a signal of a PLC that is
    // gone reads as nothing, and a condition on it stops the program instead of going on
    // with the last value.
    if info.connection == ConnectionState::Connected {
        if let Some(signals) = &info.state.signals {
            let found = signals
                .values
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&field));
            if let Some((_, value)) = found {
                return Some(VarValue::Number(*value));
            }
        }
        if let Some(text) = &info.state.text {
            let line = text.line.as_deref().unwrap_or("");
            match field.as_str() {
                "TEXT" => return Some(VarValue::Text(line.to_string())),
                "COUNT" => return Some(VarValue::Number(text.count as f64)),
                "VALUE" => return first_number(line).map(VarValue::Number),
                _ => {}
            }
        }
    }
    if let Some(robot) = &info.state.robot {
        let position = robot.position.as_ref();
        let found = match field.as_str() {
            "X" => number(position.map(|p| p.x)),
            "Y" => number(position.map(|p| p.y)),
            "Z" => number(position.map(|p| p.z)),
            "W" => number(position.and_then(|p| p.w)),
            "U" => number(position.and_then(|p| p.u)),
            "V" => number(position.and_then(|p| p.v)),
            "POSITION" => position.map(|p| {
                VarValue::Point3(Point3 {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    w: p.w,
                    u: p.u,
                    v: p.v,
                })
            }),
            "F" => number(robot.motion.feed),
            "A" => number(robot.motion.accel),
            "J" => number(robot.motion.jerk),
            "S" => number(robot.motion.start_speed),
            "E" => number(robot.motion.end_speed),
            "HOMED" => Some(VarValue::Bool(robot.homed == HomeState::Homed)),
            "MOVING" => Some(VarValue::Bool(robot.moving)),
            "MOTORSENABLED" => robot.motors_enabled.map(VarValue::Bool),
            "ABSOLUTE" => Some(VarValue::Bool(robot.absolute)),
            // An input as the robot last reported it (`robot0.I2`, `robot0.A0`).
            _ => io_point(&field).and_then(|(analog, index)| {
                robot
                    .inputs
                    .iter()
                    .find(|p| p.analog == analog && p.index == index)
                    .and_then(|p| p.value)
                    .map(VarValue::Number)
            }),
        };
        if found.is_some() {
            return found;
        }
    }
    if let Some(conveyor) = &info.state.conveyor {
        let found = match field.as_str() {
            "SPEED" => number(conveyor.speed),
            "POSITION" => number(conveyor.position),
            "RUNNING" => Some(VarValue::Bool(conveyor.running)),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    if let Some(encoder) = &info.state.encoder {
        if field == "POSITION" {
            return number(encoder.position);
        }
    }
    if let Some(slider) = &info.state.slider {
        let found = match field.as_str() {
            "POSITION" => number(slider.position),
            "SPEED" => number(slider.speed),
            "ACCEL" => number(slider.accel),
            "HOMED" => Some(VarValue::Bool(slider.homed == HomeState::Homed)),
            "MOVING" => Some(VarValue::Bool(slider.moving)),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// A component of a stored value. Point coordinates read in single precision.
fn component(parent: &VarValue, path: &str) -> Option<VarValue> {
    let single = |value: f64| Some(VarValue::Text(format_single(value as f32)));
    match (parent, path.to_ascii_uppercase().as_str()) {
        (VarValue::Point2(Point2 { x, .. }), "X") | (VarValue::Point3(Point3 { x, .. }), "X") => {
            single(*x)
        }
        (VarValue::Point2(Point2 { y, .. }), "Y") | (VarValue::Point3(Point3 { y, .. }), "Y") => {
            single(*y)
        }
        (VarValue::Point3(Point3 { z, .. }), "Z") => single(*z),
        // The tool's turn of a point taught on an arm.
        (VarValue::Point3(Point3 { w: Some(w), .. }), "W") => single(*w),
        (VarValue::Point3(Point3 { u: Some(u), .. }), "U") => single(*u),
        (VarValue::Point3(Point3 { v: Some(v), .. }), "V") => single(*v),
        (VarValue::Point2(Point2 { .. }), "Z") => single(0.0),
        _ => navigate(parent, path),
    }
}

fn fuzzy_equal(a: f64, b: f64) -> bool {
    let (a, b) = (1.0 + a, 1.0 + b);
    (a - b).abs() * 1_000_000_000_000.0 <= a.abs().min(b.abs())
}

fn single(text: &str) -> f64 {
    parse_number(text).unwrap_or(0.0) as f32 as f64
}

impl Interp {
    pub fn new(
        ctx: RuntimeContext,
        program: Arc<Program>,
        default_device: Option<&str>,
        start_line: usize,
        signal: watch::Receiver<Signal>,
        reporter: Arc<Reporter>,
        started: Arc<Started>,
    ) -> Self {
        Interp {
            ctx,
            check: None,
            told: HashSet::new(),
            program,
            id: started.program().clone(),
            signal,
            reporter,
            pc: start_line,
            line: start_line,
            if_stack: Vec::new(),
            for_stack: Vec::new(),
            while_stack: Vec::new(),
            switch_stack: Vec::new(),
            call_stack: Vec::new(),
            return_stack: Vec::new(),
            sub_stack: Vec::new(),
            trace: Vec::new(),
            next_nesting: 0,
            routing: Routing::new(default_device),
            started,
            block_ends: HashMap::new(),
            speed_noted: false,
            following: Vec::new(),
            path: None,
        }
    }

    pub async fn run(mut self) -> Outcome {
        let halt = self.run_loop().await.err();
        // A robot left following a conveyor would refuse the next program's moves and every
        // hand move: release it, whatever ended the program (after a stop it is released
        // already and says so, which is fine).
        if !matches!(halt, Some(Halt::CellFaulted)) {
            for device in std::mem::take(&mut self.following) {
                let request = CommandRequest {
                    device: device.clone(),
                    text: "SYNC OFF".to_string(),
                    origin: CommandOrigin::Script {
                        program: self.id.clone(),
                    },
                    timeout_ms: None,
                };
                let release = self.ctx.devices.execute(request);
                let _ = tokio::time::timeout(RELEASE_GRACE, release).await;
            }
        }
        Outcome {
            halt,
            line: self.line as u32 + 1,
            trace: trace_text(&self.trace),
        }
    }

    async fn run_loop(&mut self) -> Res<()> {
        let program = self.program.clone();
        self.check_cell()?;
        let mut statements = 0u32;
        let mut slice = std::time::Instant::now();
        loop {
            self.check_signal()?;
            let Some(line) = program.lines.get(self.pc) else {
                if let Some(block) = self.path.take() {
                    self.line = block.line;
                    return Err(Halt::Error(format!(
                        "PATH BEGIN on line {} has no PATH END: the path was not sent",
                        block.line + 1
                    )));
                }
                return Ok(());
            };
            if matches!(line.unit, Unit::Static(Stmt::Nop)) {
                self.pc += 1;
            } else {
                self.line = self.pc;
                self.reporter.set_line(self.pc as u32 + 1);
                self.exec_unit(&line.unit).await?;
            }
            statements += 1;
            if statements >= SLICE_STATEMENTS || slice.elapsed() >= SLICE_TIME {
                statements = 0;
                tokio::task::yield_now().await;
                slice = std::time::Instant::now();
                self.check_cell()?;
            }
        }
    }

    fn check_signal(&self) -> Res<()> {
        match *self.signal.borrow() {
            Signal::None => Ok(()),
            signal => Err(signal_halt(signal)),
        }
    }

    fn check_cell(&self) -> Res<()> {
        if *self.signal.borrow() == Signal::Stop {
            return Err(Halt::Stopped);
        }
        if self.ctx.cell.state().mode == CellMode::Faulted {
            return Err(Halt::CellFaulted);
        }
        Ok(())
    }

    // ───────────────────────────── Variables ─────────────────────────────

    /// The run's own answer to `#Checked`, for a program that asks for it.
    pub fn with_check(mut self, check: Option<bool>) -> Self {
        self.check = check;
        self
    }

    fn read_value(&self, full: &str) -> Option<VarValue> {
        if let (CHECKED, Some(checked)) = (full, self.check) {
            return Some(VarValue::Number(f64::from(u8::from(checked))));
        }
        if let Some((head, field)) = full.split_once('.') {
            if is_device_token(head) {
                if let Ok(info) = self.ctx.devices.device(&head.to_ascii_lowercase()) {
                    if let Some(value) = device_field(&info, field) {
                        return Some(value);
                    }
                }
            }
        }
        if let Some(value) = self.ctx.vars.get(full) {
            return Some(value);
        }
        let mut end = full.len();
        while let Some(dot) = full[..end].rfind('.') {
            if let Some(parent) = self.ctx.vars.get(&full[..dot]) {
                if let Some(value) = component(&parent, &full[dot + 1..]) {
                    return Some(value);
                }
            }
            end = dot;
        }
        None
    }

    /// The typed value behind a name: a local of the running function or a stored variable.
    fn read_variant(&self, name: &str) -> Option<VarValue> {
        let key = name.replace('#', "");
        let local = key.trim();
        if !local.contains('.') {
            if let Some(value) = self.call_stack.last().and_then(|f| f.locals.get(local)) {
                return Some(value.clone());
            }
        }
        let full: String = key.chars().filter(|c| *c != ' ').collect();
        self.read_value(&full)
    }

    /// A clearer error than "not a number" for a bracket `expr` that gave `value`, when that
    /// is a variable without a value (an unset variable reads as its own name): the bracket is
    /// that variable, or the value is a point's `Name.X`/`.Y`/`.Z` (copied through another
    /// variable). For a point it says how to teach it.
    fn unset_hint(&self, expr: &Expr, value: &str) -> Option<String> {
        let name = value.trim();
        let mut chars = name.chars();
        let starts = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if !starts || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            return None;
        }
        if self.read_variant(name).is_some() {
            return None;
        }
        // An item of a list that is not there: say how long the list is.
        let parts: Vec<&str> = name.split('.').collect();
        for at in 1..parts.len() {
            if parts[at].is_empty() || !parts[at].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let list = parts[..at].join(".");
            if let Some(VarValue::List(items)) = self.read_variant(&list) {
                return Some(if items.is_empty() {
                    format!("#{name} has no value: the list #{list} is empty.")
                } else {
                    format!(
                        "#{name} has no value: the list #{list} has {} items, numbered 0 to {}.",
                        items.len(),
                        items.len() - 1
                    )
                });
            }
        }
        // A part read from a list that had none there (`readDetection`, `waitForPart`…).
        if let Some((item, _)) = name.rsplit_once('.') {
            let found = self.read_variant(&format!("{item}.Found"));
            if found.is_some_and(|v| parse_number(&to_text(&v)) == Some(0.0)) {
                return Some(format!(
                    "#{name} has no value: no part was found for {item}. Use it only when \
                     #{item}.Found is 1: IF #{item}.Found == 1 … ENDIF."
                ));
            }
        }
        if let Some((point, axis)) = name.rsplit_once('.') {
            if !point.is_empty() && ["X", "Y", "Z"].iter().any(|a| a.eq_ignore_ascii_case(axis)) {
                return Some(format!(
                    "#{name} has no value: the point {point} is not taught. Jog the robot there \
                     and save it under Control → Taught points as \"{point}\", or set #{name} \
                     before this line."
                ));
            }
        }
        let bracket_is_it = matches!(expr, Expr::Name(n)
            if n.starts_with('#') && n.replace(['#', ' '], "") == name);
        bracket_is_it.then(|| format!("#{name} has no value. Set it before this line."))
    }

    /// `Tray.#N.X` with every `#part` replaced by the whole number that variable holds
    /// (`Tray.3.X`), so a list is read by a counter. A part whose variable is not a whole
    /// number from 0 up stays a name: the lookup then finds nothing, as for any unset name.
    fn resolve_indexes(&self, name: &str) -> String {
        let Some((head, rest)) = name.split_once(".#") else {
            return name.replace('#', "");
        };
        let mut key = head.replace('#', "");
        for part in rest.split(".#") {
            let (index, tail) = part.split_once('.').unwrap_or((part, ""));
            let found = self
                .read_variant(index)
                .and_then(|value| parse_number(&to_text(&value)))
                .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n < 1e9);
            key.push('.');
            match found {
                Some(n) => key.push_str(&format!("{}", n as u64)),
                None => key.push_str(index),
            }
            if !tail.is_empty() {
                key.push('.');
                key.push_str(tail);
            }
        }
        key
    }

    fn lookup(&self, name: &str) -> String {
        let key = self.resolve_indexes(name);
        match self.read_variant(&key) {
            Some(value) => to_text(&value),
            None => key,
        }
    }

    fn store(&self, name: &str, value: VarValue, persistent: bool) -> Res<()> {
        if self.check.is_some() && name == CHECKED {
            return Ok(());
        }
        let stored = self.ctx.vars.set_from(&self.id, name, value, persistent);
        stored.map_err(|error| {
            Halt::Error(format!(
                "Variable '{name}' could not be stored: {}",
                error.message
            ))
        })
    }

    /// Assign from the script: a local of the running function when one has that name, else
    /// a project variable.
    fn save(&mut self, name: &str, value: VarValue) -> Res<()> {
        let name = name.trim().trim_start_matches('#').trim();
        if !name.contains('.') {
            if let Some(slot) = self
                .call_stack
                .last_mut()
                .and_then(|f| f.locals.get_mut(name))
            {
                *slot = value;
                return Ok(());
            }
        }
        self.release_point(name, &value);
        self.store(name, value, true)
    }

    /// The counter of a loop: a taught point is never one.
    fn count(&mut self, name: &str, value: VarValue) -> Res<()> {
        let name = name.trim().trim_start_matches('#').trim();
        let frame = self.call_stack.last_mut();
        if let Some(slot) = frame.and_then(|f| f.locals.get_mut(name)) {
            *slot = value;
            return Ok(());
        }
        self.store(name, value, true)
    }

    /// A program may move a point, or give its name to something else, in so many words. It
    /// is said once a run: other programs go to that point.
    fn release_point(&mut self, name: &str, value: &VarValue) {
        let whole = name.rsplit_once('.').map(|(point, _)| point);
        let stored = |name: &str| {
            let value = self.ctx.vars.get(name)?;
            matches!(value, VarValue::Point3(_)).then_some(value)
        };
        let (point, before, now) = match (stored(name), whole.and_then(|p| Some((p, stored(p)?)))) {
            (Some(before), _) if !matches!(value, VarValue::Point3(_)) => {
                self.ctx.vars.remove(name);
                let now = format!("is replaced by {} here", value.describe());
                (name, before, now)
            }
            (None, Some((point, before))) => {
                let axis = &name[point.len() + 1..];
                let new = parse_number(&to_text(value));
                match (before.axis(axis), new) {
                    (Some(old), Some(new)) if (old - new).abs() > 0.0005 => {
                        let now = format!("now has {}{new}", axis.to_ascii_uppercase());
                        (point, before, now)
                    }
                    _ => return,
                }
            }
            _ => return,
        };
        if self.told.insert(point.to_string()) {
            self.reporter.output(
                OutputLevel::Warning,
                Some(self.pc as u32 + 1),
                format!("The point {point} ({}) {now}.", before.describe()),
            );
        }
    }

    /// Like [`Self::save`] but a project variable is kept only for this session.
    fn save_runtime(&mut self, name: &str, value: VarValue) -> Res<()> {
        let name = name.trim().trim_start_matches('#').trim();
        if !name.contains('.') {
            if let Some(slot) = self
                .call_stack
                .last_mut()
                .and_then(|f| f.locals.get_mut(name))
            {
                *slot = value;
                return Ok(());
            }
        }
        self.release_point(name, &value);
        self.store(name, value, false)
    }

    async fn calc(&mut self, expr: &Expr) -> Res<String> {
        eval(expr, self).await
    }

    async fn condition(&mut self, expr: &Expr, context: &str) -> Res<bool> {
        let value = self.calc(expr).await?;
        Ok(finite_number(condition_number(&value), context)? != 0.0)
    }

    // ───────────────────────────── Statements ─────────────────────────────

    fn exec_unit<'a>(&'a mut self, unit: &'a Unit) -> Step<'a> {
        Box::pin(async move {
            match unit {
                Unit::Static(stmt) => self.exec_stmt(stmt).await,
                Unit::Dynamic {
                    parts,
                    device_payload,
                } => {
                    let mut text = String::new();
                    for part in parts {
                        match part {
                            Part::Text(literal) => text.push_str(literal),
                            Part::Bracket(expr) => {
                                let value = self.calc(expr).await?;
                                if *device_payload {
                                    let number = finite_number(&value, "G-code bracket expression")
                                        .map_err(|error| {
                                            self.unset_hint(expr, &value).unwrap_or(error)
                                        })?;
                                    text.push_str(&device_number(number));
                                } else {
                                    text.push_str(&value);
                                }
                            }
                        }
                    }
                    let program = self.program.clone();
                    let stmt = parse_plain(&text, &program);
                    self.exec_stmt(&stmt).await
                }
            }
        })
    }

    async fn exec_stmt(&mut self, stmt: &Stmt) -> Res<()> {
        match stmt {
            Stmt::Nop => self.pc += 1,
            Stmt::Error(message) => return Err(Halt::Error(message.clone())),
            Stmt::Assign { name, value } => {
                let value = self.assigned_value(value).await?;
                match value {
                    (value, true) => self.save(name, value)?,
                    (value, false) => self.save_runtime(name, value)?,
                }
                self.pc += 1;
            }
            Stmt::Goto(number) => match self.program.numbers.get(number) {
                Some(line) => self.pc = *line,
                None => {
                    return Err(Halt::Error(format!(
                        "GOTO target N{number} does not exist."
                    )))
                }
            },
            Stmt::Jump(label) => match self.program.labels.get(label) {
                Some(line) => self.pc = *line + 1,
                None => return Err(Halt::Error(format!("Undefined label '{label}'."))),
            },
            Stmt::If { condition, inline } => {
                let met = self.condition(condition, "IF condition").await?;
                match inline {
                    Some(unit) => {
                        if met {
                            self.exec_unit(unit).await?;
                        } else {
                            self.pc += 1;
                        }
                    }
                    None => {
                        self.if_stack.push(met);
                        if met {
                            self.pc += 1;
                        } else {
                            self.skip_to_next_conditional();
                        }
                    }
                }
            }
            Stmt::Elif { condition, inline } => match self.if_stack.last().copied() {
                None => self.pc += 1,
                Some(true) => self.skip_to_next_conditional(),
                Some(false) => {
                    let met = self.condition(condition, "ELIF condition").await?;
                    if met {
                        if let Some(top) = self.if_stack.last_mut() {
                            *top = true;
                        }
                    }
                    match inline {
                        Some(unit) if met => self.exec_unit(unit).await?,
                        Some(_) => self.pc += 1,
                        None if met => self.pc += 1,
                        None => self.skip_to_next_conditional(),
                    }
                }
            },
            Stmt::Else { inline } => match self.if_stack.last().copied() {
                None => self.pc += 1,
                Some(met) => {
                    if !met {
                        if let Some(top) = self.if_stack.last_mut() {
                            *top = true;
                        }
                    }
                    match inline {
                        Some(unit) if !met => self.exec_unit(unit).await?,
                        Some(_) => self.pc += 1,
                        None if !met => self.pc += 1,
                        None => self.skip_to_next_conditional(),
                    }
                }
            },
            Stmt::EndIf => {
                self.if_stack.pop();
                self.pc += 1;
            }
            Stmt::For {
                counter,
                start,
                limit,
                step,
            } => self.begin_for(counter, start, limit, step.as_ref()).await?,
            Stmt::ForEach { counter, list } => {
                let Some(end) = self.block_end("FOR", "ENDFOR") else {
                    self.pc += 1;
                    return Ok(());
                };
                self.next_nesting += 1;
                self.for_stack.push(ForLoop {
                    kind: LoopKind::Each {
                        counter: counter.clone(),
                        list: list.clone(),
                        index: 0,
                    },
                    start: self.pc,
                    end,
                    if_depth: self.if_stack.len(),
                    switch_depth: self.switch_stack.len(),
                    nesting: self.next_nesting,
                });
                self.for_each_iteration()?;
            }
            Stmt::EndFor => self.end_for()?,
            Stmt::While { condition } => {
                let Some(condition) = condition else {
                    return Err("WHILE requires a condition.".into());
                };
                let Some(end) = self.block_end("WHILE", "ENDWHILE") else {
                    return Err("WHILE has no matching ENDWHILE.".into());
                };
                let met = self.condition(condition, "WHILE condition").await?;
                let same = self.while_stack.last().is_some_and(|w| w.start == self.pc);
                if met {
                    if !same {
                        self.next_nesting += 1;
                        self.while_stack.push(WhileLoop {
                            start: self.pc,
                            end,
                            if_depth: self.if_stack.len(),
                            switch_depth: self.switch_stack.len(),
                            nesting: self.next_nesting,
                        });
                    }
                    self.pc += 1;
                } else {
                    if same {
                        self.while_stack.pop();
                    }
                    self.pc = end + 1;
                }
            }
            Stmt::EndWhile => match self.while_stack.last() {
                Some(top) => self.pc = top.start,
                None => return Err("ENDWHILE has no active WHILE.".into()),
            },
            Stmt::Break => self.loop_control(false)?,
            Stmt::Continue => self.loop_control(true)?,
            Stmt::Switch { value } => {
                let Some(value) = value else {
                    return Err("SWITCH requires a value.".into());
                };
                self.begin_switch(value).await?;
            }
            Stmt::Case | Stmt::Default => match self.switch_stack.pop() {
                Some(end) => self.pc = end + 1,
                None => {
                    let word = if matches!(stmt, Stmt::Case) {
                        "CASE"
                    } else {
                        "DEFAULT"
                    };
                    return Err(Halt::Error(format!(
                        "{word} can only be used inside SWITCH."
                    )));
                }
            },
            Stmt::EndSwitch => {
                self.switch_stack.pop();
                self.pc += 1;
            }
            Stmt::FunctionDef => {
                let end = self
                    .program
                    .functions
                    .values()
                    .find(|definition| definition.start == self.pc)
                    .and_then(|definition| definition.end)
                    .or_else(|| {
                        self.program
                            .lines
                            .iter()
                            .enumerate()
                            .skip(self.pc + 1)
                            .find(|(_, line)| line.command == "ENDFUNCTION")
                            .map(|(index, _)| index)
                    });
                self.pc = end.unwrap_or(self.pc) + 1;
            }
            Stmt::EndFunction => {
                if self.return_stack.is_empty() || self.call_stack.is_empty() {
                    self.pc += 1;
                    return Ok(());
                }
                if self
                    .call_stack
                    .last()
                    .is_some_and(|f| f.subprogram_depth != self.sub_stack.len())
                {
                    return Err(
                        "ENDFUNCTION cannot return across a subprogram call boundary.".into(),
                    );
                }
                self.leave_function(None)?;
            }
            Stmt::Return { value } => {
                let value = match value {
                    Some(expr) => Some(self.calc(expr).await?),
                    None => None,
                };
                if self.return_stack.is_empty() || self.call_stack.is_empty() {
                    self.pc += 1;
                    return Ok(());
                }
                if self
                    .call_stack
                    .last()
                    .is_some_and(|f| f.subprogram_depth != self.sub_stack.len())
                {
                    return Err("RETURN cannot return across a subprogram call boundary.".into());
                }
                self.leave_function(value)?;
            }
            Stmt::Local { name, init } => {
                if self.call_stack.is_empty() {
                    return Err("LOCAL can only be used inside a FUNCTION.".into());
                }
                let value = match init {
                    LocalInit::Default => VarValue::Number(0.0),
                    LocalInit::Literal(text) => VarValue::Text(text.clone()),
                    LocalInit::Copy(source) => self.read_variant(source).unwrap_or(VarValue::Null),
                    LocalInit::Expr(expr) => from_result(&self.calc(expr).await?),
                };
                if let Some(frame) = self.call_stack.last_mut() {
                    frame.locals.insert(name.clone(), value);
                }
                self.pc += 1;
            }
            Stmt::SubprogramDef => {
                match self.program.lines.get(self.pc).map(|l| l.subprogram_end) {
                    Some(Some(end)) => self.pc = end + 1,
                    _ => {
                        return Err(
                            "Subprogram definition requires a top-level standalone M99 terminator."
                                .into(),
                        )
                    }
                }
            }
            Stmt::CallFunction {
                name,
                arguments,
                target,
            } => self.call_function(name, arguments, target.clone()).await?,
            Stmt::CallSubprogram { target } => self.call_subprogram(target)?,
            Stmt::SubprogramReturn => {
                let Some(frame) = self.sub_stack.last() else {
                    return Err("M99 has no active subprogram call.".into());
                };
                if frame.function_depth != self.call_stack.len() {
                    return Err("M99 cannot return across a function call boundary.".into());
                }
                if let Some(frame) = self.sub_stack.pop() {
                    self.if_stack.truncate(frame.if_depth);
                    self.for_stack.truncate(frame.for_depth);
                    self.while_stack.truncate(frame.while_depth);
                    self.switch_stack.truncate(frame.switch_depth);
                    self.trace.truncate(frame.trace_depth);
                    self.pc = frame.return_line + 1;
                }
            }
            Stmt::Primitive {
                primitive,
                call,
                arguments,
            } => self.run_primitive(primitive, call, arguments).await?,
            Stmt::Plugin { name, arguments } => self.run_plugin(name, arguments).await?,
            Stmt::Sync { device, vector, at } => {
                let off = vector.eq_ignore_ascii_case("OFF");
                let vector = if off {
                    "OFF".to_string()
                } else if vector.starts_with('#') {
                    match self.read_variant(vector) {
                        Some(VarValue::Point3(Point3 { x, y, z, .. })) => format!(
                            "({}, {}, {})",
                            format_single(x as f32),
                            format_single(y as f32),
                            format_single(z as f32)
                        ),
                        _ => return Err("SYNC requires a three-component velocity vector.".into()),
                    }
                } else {
                    self.sync_vector(vector).await?
                };
                // Without a robot named: the robot the program's moves go to.
                let device = if device.is_empty() {
                    self.routing.route("G01")
                } else {
                    device.clone()
                };
                let line = match at {
                    Some(_) if off => return Err("SYNC OFF takes no AT.".into()),
                    Some(at) => {
                        let at = at.trim();
                        let at = at
                            .strip_prefix('[')
                            .and_then(|a| a.strip_suffix(']'))
                            .unwrap_or(at);
                        let seconds = self.number_argument(&Argument::new(at)).await?;
                        format!("SYNC {vector} AT {seconds:.4}")
                    }
                    // A program that marks moves with SYNC at their end (the older form)
                    // only says the belt velocity here: the marked moves meet the part.
                    None if !off && self.program.marks_moves() => {
                        format!("SYNC {vector} MARKED")
                    }
                    None => format!("SYNC {vector}"),
                };
                self.send(&device, &line, None).await?;
                self.pc += 1;
            }
            Stmt::Select { device } => {
                self.routing.select(device);
                self.pc += 1;
            }
            Stmt::Move {
                point,
                rest,
                original,
            } => {
                let payload = match self.move_shortcut(point, rest).await? {
                    Some(gcode) => gcode,
                    None => original.clone(),
                };
                let device = self.routing.route(&payload);
                self.device_line(&device, &payload).await?;
                self.pc += 1;
            }
            Stmt::Device { device, payload } => {
                let device = match device {
                    Some(device) => {
                        self.routing.select(device);
                        device.clone()
                    }
                    None => self.routing.route(payload),
                };
                self.device_line(&device, payload).await?;
                self.pc += 1;
            }
        }
        Ok(())
    }

    /// The value of an assignment and whether it is saved with the project.
    async fn assigned_value(&mut self, value: &Rhs) -> Res<(VarValue, bool)> {
        Ok(match value {
            Rhs::Literal(text) => (from_literal(text), true),
            Rhs::Point(point) => (point.clone(), true),
            Rhs::Expr(expr) => (from_result(&self.calc(expr).await?), true),
            Rhs::Map { matrix, arguments } => (self.map_point(matrix, arguments).await?, true),
            Rhs::AreaQuery(text) => (self.area_query(text).await?, false),
        })
    }

    fn skip_to_next_conditional(&mut self) {
        let program = self.program.clone();
        let mut nested = 1usize;
        for (index, line) in program.lines.iter().enumerate().skip(self.pc + 1) {
            match line.command.as_str() {
                "IF" if line.block_if => nested += 1,
                "ENDIF" => {
                    nested -= 1;
                    if nested == 0 {
                        self.pc = index;
                        return;
                    }
                }
                "ELIF" | "ELSE" if nested == 1 => {
                    self.pc = index;
                    return;
                }
                _ => {}
            }
        }
        self.pc = program.lines.len();
    }

    /// The line that closes the block opened at the current line.
    fn block_end(&mut self, open: &str, close: &str) -> Option<usize> {
        if let Some(known) = self.block_ends.get(&self.pc) {
            return *known;
        }
        let mut depth = 0usize;
        let mut found = None;
        for (index, line) in self.program.lines.iter().enumerate().skip(self.pc + 1) {
            if line.command == open {
                depth += 1;
            } else if line.command == close {
                if depth == 0 {
                    found = Some(index);
                    break;
                }
                depth -= 1;
            }
        }
        self.block_ends.insert(self.pc, found);
        found
    }

    async fn begin_for(
        &mut self,
        counter: &str,
        start: &Expr,
        limit: &Expr,
        step: Option<&Expr>,
    ) -> Res<()> {
        let start = finite_number(&self.calc(start).await?, "FOR start")? as f32;
        let limit = finite_number(&self.calc(limit).await?, "FOR limit")? as f32;
        let step = match step {
            Some(step) => finite_number(&self.calc(step).await?, "FOR step")? as f32,
            None => 1.0,
        };
        if step == 0.0 || !start.is_finite() || !limit.is_finite() || !step.is_finite() {
            return Err("FOR requires finite bounds and a non-zero finite step.".into());
        }
        let Some(end) = self.block_end("FOR", "ENDFOR") else {
            self.pc += 1;
            return Ok(());
        };
        let run = if step > 0.0 {
            start <= limit
        } else {
            start >= limit
        };
        if !run {
            self.pc = end + 1;
            return Ok(());
        }
        self.next_nesting += 1;
        self.for_stack.push(ForLoop {
            kind: LoopKind::Numeric {
                counter: counter.to_string(),
                current: start,
                limit,
                step,
            },
            start: self.pc,
            end,
            if_depth: self.if_stack.len(),
            switch_depth: self.switch_stack.len(),
            nesting: self.next_nesting,
        });
        self.count(counter, from_result(&format_single(start)))?;
        self.pc += 1;
        Ok(())
    }

    fn for_each_iteration(&mut self) -> Res<()> {
        let Some(top) = self.for_stack.last() else {
            return Ok(());
        };
        let LoopKind::Each {
            counter,
            list,
            index,
        } = &top.kind
        else {
            return Ok(());
        };
        let (counter, list, index, start) = (counter.clone(), list.clone(), *index, top.start);
        self.count(&counter, VarValue::Number(index as f64))?;
        for field in ["X", "Y", "Z", "W", "L", "A"] {
            let value = self.lookup(&format!("{list}.{index}.{field}"));
            self.save(&format!("{counter}_current_{field}"), from_result(&value))?;
        }
        self.pc = start + 1;
        Ok(())
    }

    fn end_for(&mut self) -> Res<()> {
        let Some(top) = self.for_stack.last_mut() else {
            self.pc += 1;
            return Ok(());
        };
        let start = top.start;
        match &mut top.kind {
            LoopKind::Numeric {
                counter,
                current,
                limit,
                step,
            } => {
                let next = *current + *step;
                if !next.is_finite() || next == *current {
                    return Err("FOR counter cannot advance within its numeric range.".into());
                }
                *current = next;
                let again = if *step > 0.0 {
                    next <= *limit
                } else {
                    next >= *limit
                };
                if again {
                    let counter = counter.clone();
                    self.count(&counter, from_result(&format_single(next)))?;
                    self.pc = start + 1;
                } else {
                    self.for_stack.pop();
                    self.pc += 1;
                }
            }
            LoopKind::Each { list, index, .. } => {
                *index += 1;
                let name = format!("{list}.{index}.X");
                let value = self.lookup(&name);
                if value != name && value != "NULL" && !value.is_empty() {
                    self.for_each_iteration()?;
                } else {
                    self.for_stack.pop();
                    self.pc += 1;
                }
            }
        }
        Ok(())
    }

    fn loop_control(&mut self, is_continue: bool) -> Res<()> {
        let frame = self.call_stack.last();
        let sub = self.sub_stack.last();
        let for_floor = frame
            .map_or(0, |f| f.for_depth)
            .max(sub.map_or(0, |s| s.for_depth));
        let while_floor = frame
            .map_or(0, |f| f.while_depth)
            .max(sub.map_or(0, |s| s.while_depth));
        let for_top = if self.for_stack.len() > for_floor {
            self.for_stack.last().map(|l| l.nesting)
        } else {
            None
        };
        let while_top = if self.while_stack.len() > while_floor {
            self.while_stack.last().map(|l| l.nesting)
        } else {
            None
        };
        let use_while = match (for_top, while_top) {
            (None, None) => {
                let word = if is_continue { "CONTINUE" } else { "BREAK" };
                return Err(Halt::Error(format!(
                    "{word} requires a loop in the current function or subprogram invocation."
                )));
            }
            (Some(for_nesting), Some(while_nesting)) => while_nesting > for_nesting,
            (None, Some(_)) => true,
            (Some(_), None) => false,
        };
        let (end, if_depth, switch_depth) = if use_while {
            let top = self
                .while_stack
                .last()
                .map(|l| (l.end, l.if_depth, l.switch_depth));
            top.unwrap_or((self.pc, 0, 0))
        } else {
            let top = self
                .for_stack
                .last()
                .map(|l| (l.end, l.if_depth, l.switch_depth));
            top.unwrap_or((self.pc, 0, 0))
        };
        self.if_stack.truncate(if_depth);
        self.switch_stack.truncate(switch_depth);
        if is_continue {
            self.pc = end;
        } else {
            if use_while {
                self.while_stack.pop();
            } else {
                self.for_stack.pop();
            }
            self.pc = end + 1;
        }
        Ok(())
    }

    async fn switch_text(&mut self, value: &SwitchValue) -> Res<String> {
        Ok(match value {
            SwitchValue::Text(text) => text.clone(),
            SwitchValue::Variable(name) => {
                if name.contains('(') && name.contains(')') {
                    let parsed = expr::parse(name);
                    self.calc(&parsed).await?
                } else {
                    self.lookup(name)
                }
            }
            SwitchValue::Expr(expr) => self.calc(expr).await?.trim().to_string(),
        })
    }

    async fn begin_switch(&mut self, value: &SwitchValue) -> Res<()> {
        let wanted = self.switch_text(value).await?;
        let Some(end) = self.block_end("SWITCH", "ENDSWITCH") else {
            return Err("SWITCH has no matching ENDSWITCH.".into());
        };
        let program = self.program.clone();
        let mut depth = 0usize;
        let mut default = None;
        let mut branch = None;
        for (index, line) in program.lines.iter().enumerate().take(end).skip(self.pc + 1) {
            match line.command.as_str() {
                "SWITCH" => depth += 1,
                "ENDSWITCH" => depth = depth.saturating_sub(1),
                "CASE" if depth == 0 => {
                    let Some(case) = &line.case else {
                        continue;
                    };
                    let candidate = self.switch_text(case).await?;
                    let equal = match (parse_number(&wanted), parse_number(&candidate)) {
                        (Some(a), Some(b)) => fuzzy_equal(a, b),
                        _ => wanted == candidate,
                    };
                    if equal {
                        branch = Some(index);
                        break;
                    }
                }
                "DEFAULT" | "DEFAULT:" if depth == 0 && default.is_none() => default = Some(index),
                _ => {}
            }
        }
        match branch.or(default) {
            Some(index) => {
                self.switch_stack.push(end);
                self.pc = index + 1;
            }
            None => self.pc = end + 1,
        }
        Ok(())
    }

    async fn call_function(
        &mut self,
        name: &str,
        arguments: &[Expr],
        target: Option<String>,
    ) -> Res<()> {
        let program = self.program.clone();
        let Some(definition) = program.functions.get(name) else {
            return Err(Halt::Error(format!("Undefined function: {name}.")));
        };
        if arguments.len() != definition.parameters.len() {
            return Err(Halt::Error(format!(
                "Function {name} expects {} argument(s), received {}.",
                definition.parameters.len(),
                arguments.len()
            )));
        }
        if self.call_stack.len() >= MAX_FUNCTION_DEPTH {
            return Err(Halt::Error(format!(
                "Function call depth exceeds the limit of {MAX_FUNCTION_DEPTH}."
            )));
        }
        let mut locals = HashMap::new();
        for (parameter, argument) in definition.parameters.iter().zip(arguments) {
            let value = self.calc(argument).await?;
            locals.insert(parameter.clone(), from_result(&value));
        }
        self.call_stack.push(Frame {
            target,
            subprogram_depth: self.sub_stack.len(),
            if_depth: self.if_stack.len(),
            for_depth: self.for_stack.len(),
            while_depth: self.while_stack.len(),
            switch_depth: self.switch_stack.len(),
            trace_depth: self.trace.len(),
            locals,
        });
        self.trace
            .push(format!("{name} (called at line {})", self.pc + 1));
        self.return_stack.push(self.pc);
        self.pc = definition.start + 1;
        Ok(())
    }

    /// Return from the running function, restoring the caller's blocks.
    fn leave_function(&mut self, value: Option<String>) -> Res<()> {
        let (Some(frame), Some(return_line)) = (self.call_stack.pop(), self.return_stack.pop())
        else {
            return Ok(());
        };
        self.if_stack.truncate(frame.if_depth);
        self.for_stack.truncate(frame.for_depth);
        self.while_stack.truncate(frame.while_depth);
        self.switch_stack.truncate(frame.switch_depth);
        self.trace.truncate(frame.trace_depth);
        if let (Some(target), Some(value)) = (frame.target, value) {
            self.save(&target, from_result(&value))?;
        }
        self.pc = return_line + 1;
        Ok(())
    }

    fn call_subprogram(&mut self, target: &str) -> Res<()> {
        let Some(definition) = self.program.subprograms.get(target).copied() else {
            return Err(Halt::Error(format!(
                "Undefined M98 macro or subprogram: P{target}."
            )));
        };
        if self.sub_stack.len() >= MAX_SUBPROGRAM_DEPTH {
            return Err(Halt::Error(format!(
                "Subprogram call depth exceeds the limit of {MAX_SUBPROGRAM_DEPTH}."
            )));
        }
        self.sub_stack.push(SubFrame {
            return_line: self.pc,
            if_depth: self.if_stack.len(),
            for_depth: self.for_stack.len(),
            while_depth: self.while_stack.len(),
            switch_depth: self.switch_stack.len(),
            function_depth: self.call_stack.len(),
            trace_depth: self.trace.len(),
        });
        let text = self
            .program
            .lines
            .get(self.pc)
            .map(|l| l.text.clone())
            .unwrap_or_default();
        self.trace.push(format!("{text} (line {})", self.pc + 1));
        self.pc = definition + 1;
        Ok(())
    }

    // ───────────────────────────── Points ─────────────────────────────

    async fn map_point(&mut self, matrix: &str, arguments: &[Argument]) -> Res<VarValue> {
        let (x, y) = if arguments.len() >= 2 {
            let x = self.calc(&arguments[0].expr).await?;
            let y = self.calc(&arguments[1].expr).await?;
            (single(x.trim()), single(y.trim()))
        } else {
            let raw = arguments.first().map(|a| a.raw.trim()).unwrap_or("");
            if !raw.starts_with('#') {
                return Err(
                    "Map requires a point: #Matrix.Map(x, y) or #Matrix.Map(#Point).".into(),
                );
            }
            match self.read_variant(raw).as_ref().and_then(to_vector) {
                Some([x, y, _]) => (x, y),
                None => {
                    let x_name = format!("{raw}.X");
                    let y_name = format!("{raw}.Y");
                    let (x, y) = (self.lookup(&x_name), self.lookup(&y_name));
                    match (parse_number(&x), parse_number(&y)) {
                        (Some(x), Some(y)) => (x as f32 as f64, y as f32 as f64),
                        _ => (single(&self.lookup(raw)), 0.0),
                    }
                }
            }
        };
        let not_a_matrix = || Halt::Error(format!("'{matrix}' is not a transform matrix."));
        let value = self.read_variant(matrix).ok_or_else(not_a_matrix)?;
        let (numbers, rows): (Vec<f64>, bool) = match &value {
            VarValue::Text(text) => (
                text.split(',')
                    .map(|part| parse_number(part).unwrap_or(f64::NAN))
                    .collect(),
                false,
            ),
            VarValue::List(items) => (
                items
                    .iter()
                    .map(|item| match item {
                        VarValue::Number(n) => *n,
                        VarValue::Text(t) => parse_number(t).unwrap_or(f64::NAN),
                        _ => f64::NAN,
                    })
                    .collect(),
                false,
            ),
            VarValue::Matrix(matrix) => (matrix.iter().flatten().copied().collect(), true),
            _ => return Err(not_a_matrix()),
        };
        if numbers.iter().any(|n| !n.is_finite()) {
            return Err(not_a_matrix());
        }
        let (mapped_x, mapped_y) = match (numbers.as_slice(), rows) {
            // m11, m12, m21, m22, dx, dy
            ([m11, m12, m21, m22, dx, dy], false) => {
                (m11 * x + m21 * y + dx, m12 * x + m22 * y + dy)
            }
            // Two rows of an affine matrix.
            ([a, b, c, d, e, f], true) => (a * x + b * y + c, d * x + e * y + f),
            // Row-major 3x3 homography.
            ([a, b, c, d, e, f, g, h, i], _) => {
                let w = g * x + h * y + i;
                if w == 0.0 {
                    return Err("Map produced a point at infinity.".into());
                }
                ((a * x + b * y + c) / w, (d * x + e * y + f) / w)
            }
            _ => return Err(not_a_matrix()),
        };
        Ok(VarValue::Point2(Point2 {
            x: mapped_x,
            y: mapped_y,
        }))
    }

    async fn area_query(&mut self, text: &str) -> Res<VarValue> {
        let malformed = || Halt::Error("Malformed GetObjectInArea call.".to_string());
        let rest = strip_keyword(text, "#GetObjectInArea").ok_or_else(malformed)?;
        let inside = rest
            .trim_start()
            .strip_prefix('(')
            .and_then(|r| r.trim_end().strip_suffix(')'))
            .ok_or_else(malformed)?;
        let arguments = crate::syntax::split_arguments(inside);
        if arguments.len() != 3 {
            return Err(
                "GetObjectInArea requires tracking ID, axis minimum and axis maximum.".into(),
            );
        }
        let id = expr::parse(&arguments[0]);
        let id = finite_number(&self.calc(&id).await?, "Primitive argument")?;
        let id = bounded_integer(id, 0, i32::MAX as i64, "Tracking ID")?;
        let bound = |argument: &str, suffix: &str| -> Option<(char, String)> {
            let (name, value) = argument.split_once('=')?;
            let name = name.trim().to_ascii_uppercase();
            let axis = name.strip_suffix(suffix)?;
            let value = value.trim();
            match axis {
                "X" | "Y" if !value.is_empty() => {
                    Some((axis.chars().next().unwrap_or('X'), value.to_string()))
                }
                _ => None,
            }
        };
        let (Some((min_axis, min_text)), Some((max_axis, max_text))) =
            (bound(&arguments[1], "_MIN"), bound(&arguments[2], "_MAX"))
        else {
            return Err(
                "GetObjectInArea requires matching X_MIN/X_MAX or Y_MIN/Y_MAX bounds.".into(),
            );
        };
        if min_axis != max_axis {
            return Err(
                "GetObjectInArea requires matching X_MIN/X_MAX or Y_MIN/Y_MAX bounds.".into(),
            );
        }
        let minimum = expr::parse(&min_text);
        let minimum = finite_number(&self.calc(&minimum).await?, "Area minimum")?;
        let maximum = expr::parse(&max_text);
        let maximum = finite_number(&self.calc(&maximum).await?, "Area maximum")?;
        if minimum > maximum || minimum.abs() > f32::MAX as f64 || maximum.abs() > f32::MAX as f64 {
            return Err("GetObjectInArea bounds are invalid.".into());
        }
        self.call_extension(
            "getobjectinarea",
            "GetObjectInArea",
            vec![
                VarValue::Number(id as f64),
                VarValue::Text(min_axis.to_string()),
                VarValue::Number(minimum),
                VarValue::Number(maximum),
            ],
        )
        .await
    }

    /// `MOVE #Point [XYZ] [F<feed>]`: the G-code line, when the point resolves.
    async fn move_shortcut(&mut self, point: &str, rest: &[String]) -> Res<Option<String>> {
        let (target, mut turn) = if point.starts_with('#') {
            let name = point.trim_start_matches('#').trim();
            let value = self.read_value(name);
            let turn = match &value {
                Some(VarValue::Point3(Point3 {
                    w: Some(w),
                    u: Some(u),
                    v: Some(v),
                    ..
                })) => Some([*w, *u, *v]),
                _ => None,
            };
            (value.as_ref().and_then(to_vector), turn)
        } else {
            (parse_vector_text(point), None)
        };
        let Some([x, y, z]) = target else {
            return Ok(None);
        };
        let mut feed = -1.0f64;
        let mut index = 0usize;
        while index < rest.len() {
            let token = rest[index].trim();
            index += 1;
            if token.starts_with(';') {
                break;
            }
            // XYZ applies to this move only. Omit W/U/V so the controller
            // retains the current orientation without a pose readback.
            if token.eq_ignore_ascii_case("XYZ") {
                turn = None;
                continue;
            }
            let Some(mut text) = strip_keyword(token, "F").map(str::to_string) else {
                continue;
            };
            if text.trim().is_empty() && index < rest.len() {
                text = rest[index].trim().to_string();
                index += 1;
            }
            let text: String = text.chars().filter(|c| *c != '[' && *c != ']').collect();
            if !text.trim().is_empty() {
                let parsed = expr::parse(&text);
                let value = self.calc(&parsed).await?;
                if let Some(value) = parse_number(&value) {
                    if value > 0.0 {
                        feed = value;
                    }
                }
            }
        }
        let (x, y, z) = (x as f32, y as f32, z as f32);
        let mut gcode = format!("G01 X{x:.3} Y{y:.3} Z{z:.3}");
        // A taught tool orientation is absolute. Never send it as a G91 increment
        // or interpret it as extra axes on other robot families.
        if let Some([w, u, v]) = turn {
            let device = self.routing.route("G01");
            if self.ctx.devices.device(&device).is_ok_and(|info| {
                info.config.profile == "elbot" && info.state.robot.is_some_and(|r| r.absolute)
            }) {
                gcode.push_str(&format!(" W{w:.3} U{u:.3} V{v:.3}"));
            }
        }
        if feed > 0.0 {
            gcode.push_str(&format!(" F{feed:.3}"));
        }
        Ok(Some(gcode))
    }

    // ───────────────────────────── Devices and waits ─────────────────────────────

    /// A line for a device: sent, or gathered into the path being written.
    async fn device_line(&mut self, device: &str, payload: &str) -> Res<()> {
        let words: Vec<&str> = payload.split_whitespace().collect();
        let is_path = words
            .first()
            .is_some_and(|w| w.eq_ignore_ascii_case("PATH"));
        let word =
            |i: usize, what: &str| words.get(i).is_some_and(|w| w.eq_ignore_ascii_case(what));
        let (begins, ends) = (is_path && word(1, "BEGIN"), is_path && word(1, "END"));
        if let Some(block) = self.path.as_mut() {
            let open = block.line + 1;
            if ends {
                if words.len() > 2 {
                    return Err(Halt::Error(
                        "PATH END takes nothing after it: the speed and the output go on PATH BEGIN".into(),
                    ));
                }
                let block = self.path.take().expect("a path is open");
                if block.moves.is_empty() {
                    return Err(Halt::Error(format!(
                        "the path from line {open} has no moves: write them between PATH BEGIN and PATH END"
                    )));
                }
                let line = format!("{} | {}", block.head, block.moves.join(" | "));
                self.send(&block.device, &line, None).await?;
                return Ok(());
            }
            if is_path {
                return Err(Halt::Error(format!(
                    "the path from line {open} is still open: end it with PATH END first"
                )));
            }
            if device != block.device {
                return Err(Halt::Error(format!(
                    "the path from line {open} is {}'s: only its moves go before PATH END",
                    block.device
                )));
            }
            if !is_path_move(payload) || payload.contains('|') {
                return Err(Halt::Error(format!(
                    "only the path's moves (G01, G02, G03) go between PATH BEGIN on line {open} and PATH END"
                )));
            }
            if block.moves.len() >= PATH_MOVES {
                return Err(Halt::Error(format!(
                    "the path from line {open} has more than {PATH_MOVES} moves: split it"
                )));
            }
            block.moves.push(payload.trim().to_string());
            return Ok(());
        }
        if begins {
            self.path = Some(PathBlock {
                device: device.to_string(),
                head: std::iter::once("PATH")
                    .chain(words[2..].iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
                moves: Vec::new(),
                line: self.line,
            });
            return Ok(());
        }
        if ends {
            return Err(Halt::Error("PATH END without PATH BEGIN".into()));
        }
        self.send(device, payload, None).await?;
        Ok(())
    }

    /// Send one command and wait until the device layer says it is final.
    async fn send(&mut self, device: &str, command: &str, timeout_ms: Option<u64>) -> Res<String> {
        self.check_signal()?;
        let info_query = is_info_query(device, command);
        let finite = finite_robot_command(device, command);
        if !info_query {
            self.started.begin(device, may_go_on(device, command));
        }
        self.reporter.set_state(WorkerState::WaitingForDevice);
        let devices = self.ctx.devices.clone();
        let origin = CommandOrigin::Script {
            program: self.id.clone(),
        };
        let request = CommandRequest {
            device: device.to_string(),
            text: command.to_string(),
            origin: origin.clone(),
            timeout_ms,
        };
        let mut signal = self.signal.clone();
        let cell = self.ctx.cell.clone();
        let result = {
            let execute = devices.execute(request);
            tokio::pin!(execute);
            tokio::select! {
                biased;
                result = &mut execute => result,
                received = interrupted(&mut signal, &cell, finite || info_query) => {
                    // The operator stopped the program while the device was working: stop
                    // that device too, then give the pending command a moment to end.
                    if received != Signal::CellFault && !info_query {
                        self.started.stop().await;
                    }
                    // After a cell fault the supervisor stops every device itself, and this
                    // worker has to end promptly.
                    let settle = if received != Signal::CellFault {
                        DEVICE_SETTLE_GRACE
                    } else {
                        FAULT_SETTLE_GRACE
                    };
                    let _ = tokio::time::timeout(settle, &mut execute).await;
                    return Err(signal_halt(received));
                }
            }
        };
        self.reporter.set_state(WorkerState::Running);
        self.started.answered();
        match result {
            Ok(record) => {
                self.note_following(device, command);
                // A robot that follows a conveyor runs at the speed the belt needs, not the
                // F of the line (the speed along the object).
                if !self.following.iter().any(|d| d == device) {
                    self.note_speed_limit(command, &record.text);
                }
                let reply = response_text(&record.replies);
                self.note_reply(&reply)?;
                Ok(reply)
            }
            // The robot is in its software stop (a program was stopped while it moved) and
            // the program homes it: that is what the Home button is for, so do what Home
            // does. The refused line never reached the wire.
            Err(error) if error.code == ErrorCode::Stopped && is_home_line(command) => {
                self.check_signal()?;
                self.home_from_stop(device, command, origin).await
            }
            Err(error) => Err(Halt::Device {
                error,
                device: device.to_string(),
                command: command.to_string(),
            }),
        }
    }

    /// Run the device's Home (it leaves the software stop first) for a `G28` the stopped
    /// robot refused. Stopping the program stops the robot again, as for any other line.
    async fn home_from_stop(
        &mut self,
        device: &str,
        command: &str,
        origin: CommandOrigin,
    ) -> Res<String> {
        self.reporter.output(
            OutputLevel::Info,
            Some(self.line as u32 + 1),
            format!("{device} was stopped: {command} runs Home, which resumes it first."),
        );
        self.reporter.set_state(WorkerState::WaitingForDevice);
        self.started.begin(device, false);
        let devices = self.ctx.devices.clone();
        let mut signal = self.signal.clone();
        let cell = self.ctx.cell.clone();
        let result = {
            let home = devices.act(device, DeviceAction::Home, origin.clone());
            tokio::pin!(home);
            tokio::select! {
                biased;
                result = &mut home => result,
                received = interrupted(&mut signal, &cell, true) => {
                    if received == Signal::Stop {
                        self.started.stop().await;
                    }
                    let settle = if received == Signal::Stop {
                        DEVICE_SETTLE_GRACE
                    } else {
                        FAULT_SETTLE_GRACE
                    };
                    let _ = tokio::time::timeout(settle, &mut home).await;
                    return Err(signal_halt(received));
                }
            }
        };
        self.reporter.set_state(WorkerState::Running);
        self.started.answered();
        match result {
            Ok(outcome) => {
                let replies: Vec<String> = outcome
                    .commands
                    .iter()
                    .flat_map(|record| record.replies.iter().cloned())
                    .collect();
                let reply = response_text(&replies);
                self.note_reply(&reply)?;
                Ok(reply)
            }
            Err(error) => Err(Halt::Device {
                error,
                device: device.to_string(),
                command: command.to_string(),
            }),
        }
    }

    /// Keep track of the robots that follow a conveyor, whether the program said `SYNC robot0
    /// …` or sent a plain `SYNC …` line.
    fn note_following(&mut self, device: &str, command: &str) {
        let text = command.trim();
        if !text
            .get(..4)
            .is_some_and(|h| h.eq_ignore_ascii_case("SYNC"))
        {
            return;
        }
        let rest = &text[4..];
        if !rest.is_empty() && !rest.starts_with([' ', '\t', '(']) {
            return;
        }
        self.following.retain(|d| d != device);
        if !rest.trim().eq_ignore_ascii_case("OFF") {
            self.following.push(device.to_string());
        }
    }

    /// `(vx, vy, vz)` with every part worked out: `(#Belt.V, 0, 0)` → `(120, 0, 0)`. Parts
    /// that are plain numbers stay as written.
    async fn sync_vector(&mut self, vector: &str) -> Res<String> {
        let usage = || -> Halt {
            "SYNC takes the belt velocity as (vx, vy, vz), a point variable, or OFF.".into()
        };
        let inner = vector
            .trim()
            .strip_prefix('(')
            .and_then(|v| v.strip_suffix(')'))
            .ok_or_else(usage)?;
        let parts = crate::syntax::split_arguments(inner);
        if !(2..=3).contains(&parts.len()) {
            return Err(usage());
        }
        if parts.iter().all(|p| p.parse::<f64>().is_ok()) {
            return Ok(vector.to_string());
        }
        let mut values = Vec::with_capacity(parts.len());
        for part in &parts {
            let value = self.number_argument(&Argument::new(part)).await?;
            values.push(plain_number(value));
        }
        Ok(format!("({})", values.join(", ")))
    }

    /// Say once per run, in the output, that the speed limit sent a move slower than the
    /// program asked: the program itself is right, only the line on the wire changed.
    fn note_speed_limit(&mut self, asked: &str, sent: &str) {
        if self.speed_noted {
            return;
        }
        let (Some(wanted), Some(used)) = (feed_word(asked), feed_word(sent)) else {
            return;
        };
        if used >= wanted - 0.0005 {
            return;
        }
        self.speed_noted = true;
        self.reporter.output(
            OutputLevel::Warning,
            Some(self.line as u32 + 1),
            format!(
                "Speed limit: F{} was sent as F{}. Every move of this run is held to the \
                 speed limit; change it in Settings → Safety → Speed limit.",
                plain_number(wanted),
                plain_number(used)
            ),
        );
    }

    /// Input reports (`I3 V1`) become variables; other data becomes `Response`.
    fn note_reply(&mut self, reply: &str) -> Res<()> {
        if reply.is_empty() || reply.eq_ignore_ascii_case("ok") {
            return Ok(());
        }
        if let Some((input, value)) = reply.split_once(' ') {
            let input_ok = input
                .strip_prefix('I')
                .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
            let value_ok = value
                .strip_prefix('V')
                .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
            if input_ok && value_ok {
                return self.save(input, from_result(&value[1..]));
            }
        }
        self.store("Response", from_result(reply), false)
    }

    async fn pause(&mut self, duration: Duration) -> Res<()> {
        let mut signal = self.signal.clone();
        let cell = self.ctx.cell.clone();
        tokio::select! {
            biased;
            received = interrupted(&mut signal, &cell, false) => Err(signal_halt(received)),
            _ = tokio::time::sleep(duration) => Ok(()),
        }
    }

    async fn call_extension(
        &mut self,
        name: &str,
        display: &str,
        arguments: Vec<VarValue>,
    ) -> Res<VarValue> {
        let extension = self
            .ctx
            .extensions
            .iter()
            .find(|e| e.names().iter().any(|n| n.eq_ignore_ascii_case(name)))
            .cloned();
        let Some(extension) = extension else {
            return Err(Halt::Error(format!(
                "{display} is not available in this version."
            )));
        };
        self.reporter.set_state(WorkerState::WaitingForDevice);
        let mut signal = self.signal.clone();
        let cell = self.ctx.cell.clone();
        let program = self.id.clone();
        let robot = self.routing.robot.clone();
        let result = tokio::select! {
            biased;
            result = extension.call_for(&program, &robot, name, &arguments) => result,
            received = interrupted(&mut signal, &cell, false) => return Err(signal_halt(received)),
        };
        self.reporter.set_state(WorkerState::Running);
        result.map_err(|error| Halt::Extension {
            error,
            name: display.to_string(),
        })
    }

    // ───────────────────────────── Primitives ─────────────────────────────

    async fn text_argument(&mut self, argument: &Argument) -> Res<String> {
        let raw = argument.raw.trim();
        if let Some(inner) = quoted(raw) {
            return Ok(inner.to_string());
        }
        if raw.starts_with('#') {
            return Ok(self.calc(&argument.expr).await?.trim().to_string());
        }
        Ok(raw.to_string())
    }

    /// Which tracking a command means: a number (0 is the first one), or a name in quotes
    /// or in a variable.
    async fn tracking_argument(&mut self, argument: &Argument) -> Res<VarValue> {
        let raw = argument.raw.trim();
        if let Some(inner) = quoted(raw) {
            return Ok(VarValue::Text(inner.trim().to_string()));
        }
        let value = self.calc(&argument.expr).await?;
        match parse_number(&value) {
            Some(number) => {
                Ok(VarValue::Number(
                    bounded_integer(number, 0, i32::MAX as i64, "Tracking ID")? as f64,
                ))
            }
            None if raw.starts_with('#') && !value.trim().is_empty() => {
                Ok(VarValue::Text(value.trim().to_string()))
            }
            None => Err(Halt::Error(format!(
                "Tracking ID requires a number or a name in quotes; received '{}'.",
                value.trim()
            ))),
        }
    }

    async fn number_argument(&mut self, argument: &Argument) -> Res<f64> {
        let value = self.calc(&argument.expr).await?;
        Ok(finite_number(&value, "Primitive argument")?)
    }

    async fn integer_argument(
        &mut self,
        argument: &Argument,
        minimum: i64,
        maximum: i64,
        context: &str,
    ) -> Res<i64> {
        let value = self.number_argument(argument).await?;
        Ok(bounded_integer(value, minimum, maximum, context)?)
    }

    async fn coordinate_argument(&mut self, argument: &Argument, error: &str) -> Res<f64> {
        let value = self.number_argument(argument).await?;
        if value.abs() > f32::MAX as f64 {
            return Err(Halt::Error(error.to_string()));
        }
        Ok(value)
    }

    async fn run_primitive(
        &mut self,
        primitive: &'static Primitive,
        call: &MacroCall,
        arguments: &[Argument],
    ) -> Res<()> {
        let bare = !call.parenthesized && primitive.legacy_bare;
        if !bare {
            let count = call.arguments.len();
            if count < primitive.min_args || count > primitive.max_args {
                return Err(Halt::Error(format!(
                    "{} expects {} to {} arguments; received {count}.",
                    primitive.display, primitive.min_args, primitive.max_args
                )));
            }
        }
        // Arguments as the primitive sees them: none for a call without parentheses, except
        // the forms that take the rest of the line.
        let arguments: &[Argument] = if call.parenthesized || bare {
            arguments
        } else {
            &[]
        };
        match primitive.name {
            "send" | "sendgcode" => {
                let device = self.text_argument(&arguments[0]).await?;
                let device = device.trim().to_string();
                let command = self.text_argument(&arguments[1]).await?;
                let response = arguments.get(2).map(|a| identifier(&a.raw));
                let timeout = match arguments.get(3) {
                    Some(argument) => Some(
                        self.integer_argument(argument, 1, MAX_DURATION_MS, "Device timeout")
                            .await? as u64,
                    ),
                    None => None,
                };
                let known = is_device_token(&device) || self.ctx.devices.device(&device).is_ok();
                if !known || command.trim().is_empty() {
                    return Err(Halt::Error(format!(
                        "Invalid device request: device='{device}', command='{command}'."
                    )));
                }
                let device = if is_device_token(&device) {
                    device.to_ascii_lowercase()
                } else {
                    device
                };
                let reply = self.send(&device, command.trim(), timeout).await?;
                self.store("Response", from_result(&reply), false)?;
                if let Some(name) = response.filter(|n| !n.is_empty()) {
                    self.save(&name, from_result(&reply))?;
                }
            }
            "assert" => {
                let value = self.calc(&arguments[0].expr).await?;
                let number = finite_number(condition_number(&value), "assert condition")?;
                if (number as f32).abs() <= 0.00001 {
                    let message = match arguments.get(1) {
                        Some(argument) => self.text_argument(argument).await?,
                        None => String::new(),
                    };
                    return Err(Halt::Error(if message.is_empty() {
                        "G-Script assertion failed.".to_string()
                    } else {
                        message
                    }));
                }
            }
            "waituntil" => self.wait_until(arguments).await?,
            "delay" => {
                let ms = self
                    .integer_argument(&arguments[0], 0, MAX_DURATION_MS, "Delay duration")
                    .await?;
                self.reporter.set_state(WorkerState::WaitingForTimer);
                self.pause(Duration::from_millis(ms as u64)).await?;
                self.reporter.set_state(WorkerState::Running);
            }
            "syncdelay" => {
                let robot = self.text_argument(&arguments[0]).await?;
                let robot = robot.trim().to_ascii_lowercase();
                if device_kind_prefix(&robot) != Some("robot") || !is_device_token(&robot) {
                    return Err("syncDelay requires an explicit robot ID such as robot0.".into());
                }
                let ms = self
                    .integer_argument(&arguments[1], 0, MAX_DURATION_MS, "Sync delay duration")
                    .await?;
                self.send(&robot, &format!("G04 P{ms} SYNC"), Some(ms as u64 + 5000))
                    .await?;
            }
            "logmessage" => {
                let text = match arguments.first() {
                    Some(argument) => self.text_argument(argument).await?,
                    None => String::new(),
                };
                self.reporter
                    .output(OutputLevel::Print, Some(self.line as u32 + 1), text);
            }
            _ => match primitive.kind {
                PrimitiveKind::LegacyFlag => {}
                _ => {
                    self.run_extension_primitive(primitive, call, arguments)
                        .await?
                }
            },
        }
        self.pc += 1;
        Ok(())
    }

    async fn wait_until(&mut self, arguments: &[Argument]) -> Res<()> {
        let timeout = self
            .integer_argument(&arguments[1], 1, MAX_DURATION_MS, "waitUntil timeout")
            .await? as u64;
        let poll = match arguments.get(2) {
            Some(argument) => self
                .integer_argument(argument, 1, MAX_DURATION_MS, "waitUntil poll")
                .await?
                .clamp(5, 1000) as u64,
            None => 20,
        };
        let message = match arguments.get(3) {
            Some(argument) => self.text_argument(argument).await?,
            None => String::new(),
        };
        self.reporter.set_state(WorkerState::WaitingForCondition);
        let started = tokio::time::Instant::now();
        loop {
            let value = self.calc(&arguments[0].expr).await?;
            if finite_number(condition_number(&value), "waitUntil condition")? != 0.0 {
                break;
            }
            let elapsed = started.elapsed().as_millis() as u64;
            if elapsed >= timeout {
                return Err(Halt::Error(if message.is_empty() {
                    format!(
                        "Condition timed out after {timeout} ms: {}",
                        arguments[0].raw
                    )
                } else {
                    message
                }));
            }
            self.check_cell()?;
            self.pause(Duration::from_millis(poll.min(timeout - elapsed).max(1)))
                .await?;
        }
        self.reporter.set_state(WorkerState::Running);
        Ok(())
    }

    /// Vision, tracking and object primitives: arguments are checked here, the work is done
    /// by a script extension.
    async fn run_extension_primitive(
        &mut self,
        primitive: &'static Primitive,
        call: &MacroCall,
        arguments: &[Argument],
    ) -> Res<()> {
        let int_max = i32::MAX as i64;
        let number = VarValue::Number;
        let mut values: Vec<VarValue> = Vec::new();
        let mut result: Option<String> = None;
        match primitive.name {
            "updatetracking" | "captureanddetect" => {
                let id = match arguments.first() {
                    Some(argument) if call.parenthesized => {
                        self.tracking_argument(argument).await?
                    }
                    _ => number(
                        primitive_suffix(&call.target)
                            .or_else(|| primitive_suffix(&call.name))
                            .and_then(|suffix| suffix.parse::<i64>().ok())
                            .unwrap_or(0) as f64,
                    ),
                };
                if primitive.name == "captureanddetect" {
                    self.store("Camera.TrackingID", id.clone(), false)?;
                }
                values.push(id);
            }
            "claimobject" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let name = identifier(&arguments[1].raw);
                let owner = self.text_argument(&arguments[2]).await?;
                let mut bounds = [0.0f64; 4];
                for (slot, argument) in bounds.iter_mut().zip(&arguments[3..7]) {
                    *slot = self.number_argument(argument).await?;
                }
                let filter = match arguments.get(7) {
                    Some(argument) => {
                        self.integer_argument(argument, -1, int_max, "Type filter")
                            .await?
                    }
                    None => -1,
                };
                let lease = match arguments.get(8) {
                    Some(argument) => {
                        self.integer_argument(argument, 1, MAX_DURATION_MS, "Claim lease")
                            .await?
                    }
                    None => 30_000,
                };
                let invalid = name.is_empty()
                    || owner.trim().is_empty()
                    || bounds[0] > bounds[1]
                    || bounds[2] > bounds[3]
                    || bounds.iter().any(|b| b.abs() > f32::MAX as f64);
                if invalid {
                    return Err("Invalid claim bounds, result variable, or owner.".into());
                }
                values.push(id);
                values.push(VarValue::Text(name.clone()));
                values.push(VarValue::Text(owner));
                values.extend(bounds.iter().map(|b| number(*b)));
                values.push(number(filter as f64));
                values.push(number(lease as f64));
                if let Some(which) = arguments.get(9) {
                    values.push(VarValue::Text(self.text_argument(which).await?));
                }
                result = Some(name);
            }
            "releaseobject" | "completeobject" | "removeobject" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let uid = self
                    .integer_argument(&arguments[1], 0, int_max, "Object UID")
                    .await?;
                let owner = self.text_argument(&arguments[2]).await?;
                if owner.trim().is_empty() {
                    return Err("A claim owner is required.".into());
                }
                values.push(id);
                values.push(number(uid as f64));
                values.push(VarValue::Text(owner));
            }
            "objectsinarea" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let name = identifier(&arguments[1].raw);
                let mut bounds = [0.0f64; 4];
                for (slot, argument) in bounds.iter_mut().zip(&arguments[2..6]) {
                    *slot = self.number_argument(argument).await?;
                }
                let filter = match arguments.get(6) {
                    Some(argument) => {
                        self.integer_argument(argument, -1, int_max, "Type filter")
                            .await?
                    }
                    None => -1,
                };
                let invalid = name.is_empty()
                    || bounds[0] > bounds[1]
                    || bounds[2] > bounds[3]
                    || bounds.iter().any(|b| b.abs() > f32::MAX as f64);
                if invalid {
                    return Err("Invalid area bounds or result variable.".into());
                }
                values.push(id);
                values.push(VarValue::Text(name.clone()));
                values.extend(bounds.iter().map(|b| number(*b)));
                values.push(number(filter as f64));
                if let Some(which) = arguments.get(7) {
                    values.push(VarValue::Text(self.text_argument(which).await?));
                }
                result = Some(name);
            }
            "setobjectoffset" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let uid = self
                    .integer_argument(&arguments[1], 0, int_max, "Object UID")
                    .await?;
                let owner = self.text_argument(&arguments[2]).await?;
                if owner.trim().is_empty() {
                    return Err("A claim owner is required.".into());
                }
                values.push(id);
                values.push(number(uid as f64));
                values.push(VarValue::Text(owner));
                for argument in &arguments[3..] {
                    let offset = self
                        .coordinate_argument(
                            argument,
                            "Object offset exceeds the supported coordinate range.",
                        )
                        .await?;
                    values.push(number(offset));
                }
            }
            "waitsensor" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let name = identifier(&arguments[1].raw);
                if name.is_empty() {
                    return Err("waitSensor needs a variable for its result: waitSensor(\"Cartons\", #Seen).".into());
                }
                let timeout = match arguments.get(2) {
                    Some(argument) => {
                        self.integer_argument(argument, 0, MAX_DURATION_MS, "waitSensor timeout")
                            .await? as u64
                    }
                    None => 60_000,
                };
                // The app keeps every moment the sensor switched; this asks for the next one
                // until it comes, and stops with the program meanwhile.
                self.reporter.set_state(WorkerState::WaitingForCondition);
                let started = tokio::time::Instant::now();
                let value = loop {
                    let value = self
                        .call_extension(
                            primitive.name,
                            primitive.display,
                            vec![id.clone(), VarValue::Text(name.clone())],
                        )
                        .await?;
                    let found = matches!(&value, VarValue::Map(map)
                        if map.get("Found").and_then(VarValue::as_number) == Some(1.0));
                    let elapsed = started.elapsed().as_millis() as u64;
                    if found || elapsed >= timeout {
                        break value;
                    }
                    self.check_cell()?;
                    self.pause(Duration::from_millis(5.min(timeout - elapsed).max(1)))
                        .await?;
                };
                self.reporter.set_state(WorkerState::Running);
                if value != VarValue::Null {
                    self.save_runtime(&name, value)?;
                }
                return Ok(());
            }
            "addcarton" => {
                let id = self.tracking_argument(&arguments[0]).await?;
                let read = |argument: &Argument, what: &str| -> Res<VarValue> {
                    let raw = argument.raw.trim();
                    self.read_variant(raw)
                        .filter(|v| *v != VarValue::Null)
                        .ok_or_else(|| {
                            Halt::Error(format!("addCarton: {raw} has no value: {what}."))
                        })
                };
                let seen = read(&arguments[1], "give it the result of waitSensor")?;
                let places = read(
                    &arguments[2],
                    "teach the carton's places as a tray (Tray in the Program panel)",
                )?;
                let kind = match arguments.get(3) {
                    Some(argument) => self.integer_argument(argument, 0, int_max, "Type").await?,
                    None => 0,
                };
                values.push(id);
                values.push(seen);
                values.push(places);
                values.push(number(kind as f64));
            }
            "addobject" => {
                values.push(VarValue::Text(identifier(&arguments[0].raw)));
                for argument in &arguments[1..] {
                    let value = self
                        .coordinate_argument(
                            argument,
                            "Object argument exceeds the supported coordinate range.",
                        )
                        .await?;
                    values.push(number(value));
                }
            }
            "clearobjects" => {
                if call.parenthesized && arguments.len() != 1 {
                    return Err("clearObjects requires exactly one list name.".into());
                }
                let list = arguments
                    .first()
                    .map(|a| identifier(a.raw.trim_matches(|c| c == '[' || c == ']')))
                    .unwrap_or_default();
                values.push(VarValue::Text(list));
            }
            "deleteobject" => {
                if arguments.len() != 1 {
                    return Err("deleteObject requires exactly one object index.".into());
                }
                let index = self
                    .integer_argument(&arguments[0], 0, int_max, "Object index")
                    .await?;
                values.push(number(index as f64));
            }
            _ => {}
        }
        let value = self
            .call_extension(primitive.name, primitive.display, values)
            .await?;
        if let Some(name) = result {
            if value != VarValue::Null {
                self.save_runtime(&name, value)?;
            }
        }
        Ok(())
    }

    /// A primitive that only an extension knows. A returned value goes to the first argument
    /// when that is written as a variable.
    async fn run_plugin(&mut self, name: &str, arguments: &[Argument]) -> Res<()> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let raw = argument.raw.trim();
            let value = if let Some(inner) = quoted(raw) {
                VarValue::Text(inner.to_string())
            } else if is_variable_name(raw) {
                self.read_variant(raw).unwrap_or(VarValue::Null)
            } else {
                match self.calc(&argument.expr).await {
                    Ok(text) => from_result(&text),
                    Err(Halt::Error(_)) => VarValue::Text(raw.to_string()),
                    Err(other) => return Err(other),
                }
            };
            values.push(value);
        }
        let value = self.call_extension(name, name, values).await?;
        if value != VarValue::Null {
            if let Some(first) = arguments.first().map(|a| a.raw.trim()) {
                if is_variable_name(first) {
                    self.save_runtime(first, value)?;
                }
            }
        }
        self.pc += 1;
        Ok(())
    }
}

fn is_variable_name(raw: &str) -> bool {
    raw.strip_prefix('#').is_some_and(|name| {
        let mut chars = name.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    })
}

#[async_trait]
impl Scope for Interp {
    fn value_of(&mut self, name: &str) -> String {
        self.lookup(name)
    }

    async fn call_cloud(
        &mut self,
        name: &str,
        display: &str,
        arguments: Vec<String>,
    ) -> Res<String> {
        let values = arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                if cloud_text_argument(name, index) {
                    VarValue::Text(argument.clone())
                } else {
                    VarValue::Number(parse_number(argument).unwrap_or(0.0))
                }
            })
            .collect();
        let value = self.call_extension(name, display, values).await?;
        Ok(match value {
            VarValue::Number(number) => format_single(number as f32),
            VarValue::Bool(flag) => if flag { "1" } else { "0" }.to_string(),
            VarValue::Null => "0".to_string(),
            other => to_text(&other),
        })
    }
}

/// The value of the `F` word of a G-code line, comments left out.
fn feed_word(line: &str) -> Option<f64> {
    let code = line.split(';').next().unwrap_or("");
    let mut words = code.split_whitespace();
    let head = words.next()?;
    if !matches!(head.chars().next(), Some('G' | 'g')) {
        return None;
    }
    words.find_map(|word| {
        let rest = word.strip_prefix(['F', 'f'])?;
        rest.parse::<f64>().ok().filter(|value| value.is_finite())
    })
}

/// A number as a person would write it: no trailing zeros.
fn plain_number(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}
