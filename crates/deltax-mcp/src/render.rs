//! Turning core data into compact JSON an AI can read, and keeping results small.
//!
//! Conventions: camelCase keys like the app's own API; fields that are unknown or empty are
//! left out instead of being `null`; lists that would not fit the budget are cut and the
//! result says `"truncated": true`.

use deltax_core::{
    CellState, CommandOrigin, CommandRecord, DetectedDevice, DeviceInfo, DeviceKind, Diagnostic,
    HomeState, LinkConfig, LogLine, Position, ProgramMeta, VarEntry, VarValue, WorkerInfo,
    WorkerOutput, WorkerState,
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Budget for the variable part (lines, lists, program text) of one tool result.
pub(crate) const MAX_OUTPUT_BYTES: usize = 60 * 1024;
/// Hard limit for a whole result; anything bigger is replaced by a preview.
pub(crate) const HARD_LIMIT_BYTES: usize = MAX_OUTPUT_BYTES + 16 * 1024;

/// Serialize and drop every `null` (and the empty objects that leaves behind).
pub(crate) fn compact<T: Serialize>(value: &T) -> Value {
    let mut value = serde_json::to_value(value).unwrap_or(Value::Null);
    strip_nulls(&mut value);
    value
}

fn strip_nulls(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                strip_nulls(child);
            }
            map.retain(|_, child| !child.is_null());
        }
        Value::Array(items) => items.iter_mut().for_each(strip_nulls),
        _ => {}
    }
}

/// The serde name of a unit enum variant (`"autoRunning"`, `"controlDisabled"`).
pub(crate) fn tag<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => "unknown".to_string(),
    }
}

/// Cut `text` to at most `max` bytes on a character boundary; `true` when it was cut.
pub(crate) fn cut(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}…", &text[..end]), true)
}

/// At most `max` characters, for summaries and activity lines.
pub(crate) fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

/// Which end of a list survives when it does not fit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Keep {
    /// The first items (forward paging: the caller continues after the last one).
    Head,
    /// The last items (the newest lines).
    Tail,
}

/// A list cut to a byte budget.
pub(crate) struct Budgeted {
    pub items: Vec<Value>,
    /// Items left out.
    pub omitted: usize,
}

impl Budgeted {
    pub(crate) fn truncated(&self) -> bool {
        self.omitted > 0
    }
}

/// Keep as many items as fit in `budget` bytes of JSON (always at least one).
pub(crate) fn budget(items: Vec<Value>, budget: usize, keep: Keep) -> Budgeted {
    let total = items.len();
    let mut used = 0usize;
    let mut kept = 0usize;
    let sizes = items.iter().map(|item| item.to_string().len() + 1);
    let sizes: Vec<usize> = match keep {
        Keep::Head => sizes.collect(),
        Keep::Tail => {
            let mut sizes: Vec<usize> = sizes.collect();
            sizes.reverse();
            sizes
        }
    };
    for size in sizes {
        if kept > 0 && used + size > budget {
            break;
        }
        used += size;
        kept += 1;
    }
    let items = match keep {
        Keep::Head => items.into_iter().take(kept).collect(),
        Keep::Tail => items.into_iter().skip(total - kept).collect(),
    };
    Budgeted {
        items,
        omitted: total - kept,
    }
}

// ───────────────────────────── devices ─────────────────────────────

/// `serial COM5 @ 115200`, `tcp 192.168.1.100:8844`, `simulated delta-x-3`.
pub(crate) fn link_text(link: &LinkConfig) -> String {
    match link {
        LinkConfig::Serial { port, baud } => format!("serial {port} @ {baud}"),
        LinkConfig::Tcp { host, port } => format!("tcp {host}:{port}"),
        LinkConfig::Simulated { model } => format!("simulated {model}"),
        LinkConfig::ModbusTcp { host, port, unit } => {
            format!("modbus tcp {host}:{port} unit {unit}")
        }
        LinkConfig::ModbusRtu {
            port, baud, unit, ..
        } => format!("modbus rtu {port} @ {baud} unit {unit}"),
    }
}

/// `X0 Y0 Z-291.28` (+ extra axes the robot has).
pub(crate) fn position_text(p: &Position) -> String {
    let mut text = format!("X{} Y{} Z{}", num(p.x), num(p.y), num(p.z));
    for (letter, value) in [('W', p.w), ('U', p.u), ('V', p.v)] {
        if let Some(value) = value {
            text.push_str(&format!(" {letter}{}", num(value)));
        }
    }
    text
}

/// A number without a trailing `.0` and without float noise beyond 0.001.
pub(crate) fn num(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == rounded.trunc() && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// The few facts about a device that matter at a glance (for `get_status` and summaries).
pub(crate) fn device_brief(info: &DeviceInfo) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(info.config.id));
    m.insert("name".into(), json!(info.config.name));
    m.insert("kind".into(), json!(info.config.kind));
    m.insert("profile".into(), json!(info.config.profile));
    m.insert("link".into(), json!(link_text(&info.config.link)));
    m.insert("connection".into(), json!(info.connection));
    if info.queue.quarantined {
        m.insert("quarantined".into(), json!(true));
        if let Some(reason) = &info.queue.quarantine_reason {
            m.insert("quarantineReason".into(), json!(reason));
        }
    }
    if info.queue.in_flight.is_some() || info.queue.pending > 0 {
        m.insert(
            "busy".into(),
            json!({"inFlight": info.queue.in_flight, "pending": info.queue.pending}),
        );
    }
    if let Some(error) = &info.last_error {
        m.insert("lastError".into(), json!(error));
    }
    if let Some(robot) = &info.state.robot {
        m.insert("homed".into(), json!(robot.homed == HomeState::Homed));
        if robot.homed == HomeState::Homing {
            m.insert("homing".into(), json!(true));
        }
        m.insert("stopped".into(), json!(robot.stopped));
        m.insert("moving".into(), json!(robot.moving));
        if let Some(position) = &robot.position {
            m.insert("position".into(), compact(position));
            m.insert("positionTrusted".into(), json!(robot.position_trusted));
        }
        if robot.end_effector.on {
            m.insert("endEffectorOn".into(), json!(true));
        }
    }
    if let Some(conveyor) = &info.state.conveyor {
        m.insert("conveyor".into(), compact(conveyor));
    }
    if let Some(encoder) = &info.state.encoder {
        m.insert("encoder".into(), compact(encoder));
    }
    if let Some(signals) = &info.state.signals {
        m.insert("signals".into(), compact(&signals.values));
    }
    if let Some(text) = info.state.text.as_ref().filter(|text| text.line.is_some()) {
        m.insert("text".into(), compact(text));
    }
    if let Some(slider) = &info.state.slider {
        m.insert("slider".into(), compact(slider));
    }
    Value::Object(m)
}

/// One clause for a summary line: `robot0 (Delta X 3) connected, homed, at X0 Y0 Z-291.28`.
pub(crate) fn device_line(info: &DeviceInfo) -> String {
    let mut text = format!(
        "{} ({}) {}",
        info.config.id,
        info.config.name,
        tag(&info.connection)
    );
    if info.queue.quarantined {
        text.push_str(", QUARANTINED");
    }
    if let Some(robot) = &info.state.robot {
        if robot.stopped {
            text.push_str(", STOPPED (home it to continue)");
        } else {
            text.push_str(match robot.homed {
                HomeState::Homed => ", homed",
                HomeState::Homing => ", homing",
                HomeState::Unknown => ", not homed",
            });
        }
        if let Some(position) = &robot.position {
            text.push_str(&format!(", at {}", position_text(position)));
            if !robot.position_trusted {
                text.push_str(" (not trusted)");
            }
        }
    }
    text
}

/// Everything known about a device.
pub(crate) fn device_full(info: &DeviceInfo) -> Value {
    let mut value = compact(info);
    if let Some(map) = value.as_object_mut() {
        map.insert("link".into(), json!(link_text(&info.config.link)));
    }
    value
}

pub(crate) fn detected_json(row: &DetectedDevice) -> Value {
    let mut m = Map::new();
    m.insert("port".into(), json!(row.port.name));
    m.insert("label".into(), json!(row.port.label));
    m.insert("portKind".into(), json!(row.port.kind));
    if let Some(device) = &row.device {
        m.insert("device".into(), json!(device));
    }
    if let Some(probe) = &row.probe {
        m.insert(
            "found".into(),
            compact(&json!({
                "kind": probe.kind,
                "profile": probe.profile,
                "handshake": probe.identity.handshake,
                "model": probe.identity.model,
                "firmware": probe.identity.firmware,
            })),
        );
    }
    if let Some(error) = &row.error {
        m.insert("error".into(), json!(error));
    }
    Value::Object(m)
}

pub(crate) fn kind_text(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Robot => "robot",
        DeviceKind::Conveyor => "conveyor",
        DeviceKind::Encoder => "encoder",
        DeviceKind::Slider => "slider",
        DeviceKind::Generic => "generic device",
        DeviceKind::Io => "PLC or I/O module",
    }
}

// ───────────────────────────── commands & log ─────────────────────────────

/// `manual`, `script:pick-place`, `mcp`, `api`, `system`, `plugin:com.example.tool`.
pub(crate) fn origin_text(origin: &CommandOrigin) -> String {
    match origin {
        CommandOrigin::Manual => "manual".into(),
        CommandOrigin::Script { program } => format!("script:{program}"),
        CommandOrigin::Mcp => "mcp".into(),
        CommandOrigin::Api => "api".into(),
        CommandOrigin::System => "system".into(),
        CommandOrigin::Plugin { plugin } => format!("plugin:{plugin}"),
    }
}

pub(crate) fn command_json(record: &CommandRecord) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(record.id));
    m.insert("device".into(), json!(record.device));
    m.insert("text".into(), json!(record.text));
    m.insert("origin".into(), json!(origin_text(&record.origin)));
    m.insert("state".into(), json!(record.state));
    let replies: Vec<Value> = record.replies.iter().map(|r| json!(r)).collect();
    let replies = budget(replies, MAX_OUTPUT_BYTES / 4, Keep::Tail);
    if replies.truncated() {
        m.insert("repliesOmitted".into(), json!(replies.omitted));
    }
    m.insert("replies".into(), Value::Array(replies.items));
    if let Some(error) = &record.error {
        m.insert("error".into(), json!(error));
    }
    if let (Some(sent), Some(finished)) = (record.sent_at, record.finished_at) {
        m.insert("tookMs".into(), json!(finished.saturating_sub(sent)));
    }
    Value::Object(m)
}

pub(crate) fn log_line_json(line: &LogLine) -> Value {
    let mut m = Map::new();
    m.insert("seq".into(), json!(line.seq));
    m.insert("ts".into(), json!(line.ts));
    if let Some(device) = &line.device {
        m.insert("device".into(), json!(device));
    }
    m.insert("dir".into(), json!(line.dir));
    let (text, was_cut) = cut(&line.text, 4 * 1024);
    m.insert("text".into(), json!(text));
    if was_cut {
        m.insert("cut".into(), json!(true));
    }
    if let Some(origin) = &line.origin {
        m.insert("origin".into(), json!(origin_text(origin)));
    }
    if let Some(command) = line.command {
        m.insert("command".into(), json!(command));
    }
    Value::Object(m)
}

// ───────────────────────────── cell, programs, variables ─────────────────────────────

pub(crate) fn cell_json(cell: &CellState) -> Value {
    compact(cell)
}

/// `ready`, `autoRunning (pick-place)`, `FAULTED: timeout on robot0 — …`.
pub(crate) fn cell_line(cell: &CellState) -> String {
    let line = cell_mode_line(cell);
    match &cell.interlock {
        Some(lock) => format!(
            "{line}; LOCKED ({}: {}) — nothing may move, only questions and STOP work",
            tag(&lock.reason),
            short(&lock.message, 120)
        ),
        None => line,
    }
}

fn cell_mode_line(cell: &CellState) -> String {
    match (&cell.fault, cell.running.is_empty()) {
        (Some(fault), _) => format!(
            "cell FAULTED ({}: {}) — only the operator can reset it in the app",
            tag(&fault.code),
            short(&fault.message, 120)
        ),
        (None, false) => format!(
            "cell {} ({})",
            tag(&cell.mode),
            short(&cell.running.join(", "), 80)
        ),
        (None, true) => format!("cell {}", tag(&cell.mode)),
    }
}

pub(crate) fn diagnostic_text(d: &Diagnostic) -> String {
    format!("line {}: {} {}", d.line, d.code, d.message)
}

pub(crate) fn worker_json(worker: &WorkerInfo) -> Value {
    let mut value = compact(worker);
    if let (Some(map), Some(started), Some(finished)) =
        (value.as_object_mut(), worker.started_at, worker.finished_at)
    {
        map.insert("durationMs".into(), json!(finished.saturating_sub(started)));
    }
    value
}

/// `running at line 12`, `completed`, `failed at line 7: GSR1002 …`, `stopped at line 3`.
pub(crate) fn worker_line(worker: &WorkerInfo) -> String {
    let at = worker
        .line
        .map(|line| format!(" at line {line}"))
        .unwrap_or_default();
    match worker.state {
        WorkerState::Completed => "completed".to_string(),
        WorkerState::Failed | WorkerState::Faulted => match &worker.error {
            Some(error) => format!(
                "{}{at}: {} {}",
                tag(&worker.state),
                error.code,
                short(&error.message, 200)
            ),
            None => format!("{}{at}", tag(&worker.state)),
        },
        // A worker that ran and is idle again was stopped.
        WorkerState::Idle if worker.finished_at.is_some() => format!("stopped{at}"),
        WorkerState::Idle => "idle".to_string(),
        other => format!("{}{at}", tag(&other)),
    }
}

pub(crate) fn program_json(meta: &ProgramMeta, worker: Option<&WorkerInfo>) -> Value {
    let mut value = compact(meta);
    if let (Some(map), Some(worker)) = (value.as_object_mut(), worker) {
        map.insert("run".into(), worker_json(worker));
    }
    value
}

pub(crate) fn output_json(output: &WorkerOutput) -> Value {
    let mut m = Map::new();
    m.insert("ts".into(), json!(output.ts));
    m.insert("level".into(), json!(output.level));
    if let Some(line) = output.line {
        m.insert("line".into(), json!(line));
    }
    m.insert("text".into(), json!(cut(&output.text, 4 * 1024).0));
    Value::Object(m)
}

/// `{name, type, value, persistent, updatedAt}`.
pub(crate) fn var_json(entry: &VarEntry) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), json!(entry.name));
    if let Ok(Value::Object(tagged)) = serde_json::to_value(&entry.value) {
        for (key, value) in tagged {
            m.insert(key, value);
        }
    }
    m.insert("persistent".into(), json!(entry.persistent));
    m.insert("updatedAt".into(), json!(entry.updated_at));
    Value::Object(m)
}

/// Short text of a value for summaries: `12.5`, `"abc"`, `point3`, `list of 4`.
pub(crate) fn var_text(value: &VarValue) -> String {
    match value {
        VarValue::Null => "null".into(),
        VarValue::Number(n) => num(*n),
        VarValue::Text(text) => format!("{:?}", short(text, 60)),
        VarValue::Bool(b) => b.to_string(),
        VarValue::Point2(p) => format!("({}, {})", num(p.x), num(p.y)),
        VarValue::Point3(p) => format!("({}, {}, {})", num(p.x), num(p.y), num(p.z)),
        VarValue::Matrix(rows) => format!("matrix with {} row(s)", rows.len()),
        VarValue::List(items) => format!("list of {}", items.len()),
        VarValue::Map(map) => format!("map with {} key(s)", map.len()),
    }
}

/// A tool argument as a variable value.
///
/// An object of the shape `{"type": …, "value": …}` that is a valid typed value (the form
/// the app itself uses) is taken as such; anything else maps naturally: number, string,
/// boolean, null, array → list, object → map.
pub(crate) fn var_from_json(value: Value) -> Result<VarValue, String> {
    const TYPES: [&str; 9] = [
        "null", "number", "text", "bool", "point2", "point3", "matrix", "list", "map",
    ];
    if let Value::Object(map) = &value {
        let typed = map.keys().all(|k| k == "type" || k == "value")
            && map
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|name| TYPES.contains(&name));
        if typed {
            return serde_json::from_value::<VarValue>(value.clone())
                .map_err(|e| format!("not a valid typed value: {e}"));
        }
    }
    plain_var(value)
}

fn plain_var(value: Value) -> Result<VarValue, String> {
    Ok(match value {
        Value::Null => VarValue::Null,
        Value::Bool(b) => VarValue::Bool(b),
        Value::Number(n) => VarValue::Number(
            n.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{n} is not a usable number"))?,
        ),
        Value::String(text) => VarValue::Text(text),
        Value::Array(items) => VarValue::List(
            items
                .into_iter()
                .map(plain_var)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Value::Object(map) => VarValue::Map(
            map.into_iter()
                .map(|(key, value)| plain_var(value).map(|value| (key, value)))
                .collect::<Result<BTreeMap<_, _>, _>>()?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_core::{Point3, RobotState};

    #[test]
    fn nulls_are_left_out() {
        let robot = RobotState::default();
        let value = compact(&robot);
        assert!(value.get("position").is_none());
        assert_eq!(value["homed"], "unknown");
        assert_eq!(value["stopped"], false);
    }

    #[test]
    fn numbers_read_naturally() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(-291.28), "-291.28");
        assert_eq!(num(15.000_000_1), "15");
        assert_eq!(num(0.123_456), "0.123");
        let p = Position {
            x: 0.0,
            y: -10.5,
            z: -300.0,
            w: Some(90.0),
            u: None,
            v: None,
        };
        assert_eq!(position_text(&p), "X0 Y-10.5 Z-300 W90");
    }

    #[test]
    fn text_is_cut_on_character_boundaries() {
        assert_eq!(cut("abc", 10), ("abc".to_string(), false));
        let (text, was_cut) = cut("Gắp thả", 3);
        assert!(was_cut);
        assert_eq!(text, "G…");
        assert_eq!(short("abcdef", 3), "abc…");
        assert_eq!(short("Gắp", 3), "Gắp");
    }

    #[test]
    fn lists_are_cut_to_the_budget_from_the_right_end() {
        let items: Vec<Value> = (0..100)
            .map(|i| json!({"seq": i, "text": "x".repeat(90)}))
            .collect();
        let all = budget(items.clone(), 1_000_000, Keep::Head);
        assert_eq!(all.items.len(), 100);
        assert!(!all.truncated());

        let head = budget(items.clone(), 1_000, Keep::Head);
        assert!(head.truncated());
        assert_eq!(head.items[0]["seq"], 0);
        assert_eq!(head.items.len() + head.omitted, 100);
        assert!(head.items.len() < 12);

        let tail = budget(items.clone(), 1_000, Keep::Tail);
        assert_eq!(tail.items.last().unwrap()["seq"], 99);
        assert_eq!(tail.items.len(), head.items.len());

        // Even an item bigger than the budget is returned rather than nothing.
        let one = budget(items, 10, Keep::Tail);
        assert_eq!(one.items.len(), 1);
        assert_eq!(one.items[0]["seq"], 99);
    }

    #[test]
    fn variable_values_from_plain_and_typed_json() {
        assert_eq!(var_from_json(json!(12.5)).unwrap(), VarValue::Number(12.5));
        assert_eq!(
            var_from_json(json!("a")).unwrap(),
            VarValue::Text("a".into())
        );
        assert_eq!(var_from_json(json!(true)).unwrap(), VarValue::Bool(true));
        assert_eq!(var_from_json(json!(null)).unwrap(), VarValue::Null);
        assert_eq!(
            var_from_json(json!([1, "b"])).unwrap(),
            VarValue::List(vec![VarValue::Number(1.0), VarValue::Text("b".into())])
        );
        assert_eq!(
            var_from_json(json!({"type": "point3", "value": {"x": 1, "y": 2, "z": 3}})).unwrap(),
            VarValue::Point3(Point3::at(1.0, 2.0, 3.0))
        );
        assert_eq!(
            var_from_json(json!({"type": "number", "value": 4})).unwrap(),
            VarValue::Number(4.0)
        );
        // An object that merely has a "type" key among others is a plain map.
        let map = var_from_json(json!({"type": "box", "width": 3})).unwrap();
        assert!(matches!(map, VarValue::Map(m) if m.len() == 2));
        assert!(var_from_json(json!({"type": "point3", "value": "nope"})).is_err());
    }

    #[test]
    fn variables_render_flat() {
        let entry = VarEntry {
            name: "Count".into(),
            value: VarValue::Number(3.0),
            persistent: true,
            updated_at: 5,
            taught_by: None,
        };
        assert_eq!(
            var_json(&entry),
            json!({"name": "Count", "type": "number", "value": 3.0, "persistent": true, "updatedAt": 5})
        );
        assert_eq!(var_text(&entry.value), "3");
    }
}
