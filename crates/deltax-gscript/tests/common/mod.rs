//! Fakes for the runtime tests: a scripted device gateway, a cell supervisor, an in-memory
//! variable store and closure-backed script extensions. Nothing here touches hardware.

#![allow(dead_code)]

use async_trait::async_trait;
use deltax_contract::*;
use deltax_gscript::{RunRequest, RuntimeContext, WorkerPool};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

// ───────────────────────────── Device gateway ─────────────────────────────

/// How the fake gateway answers a command.
#[derive(Clone, Debug)]
pub enum Reply {
    /// Completes at once with these reply lines.
    Done(Vec<String>),
    /// Completes after a delay.
    After(Duration, Vec<String>),
    /// Fails at once.
    Fail(ErrorCode, String),
    /// Fails after a delay.
    FailAfter(Duration, ErrorCode, String),
    /// Never completes by itself: only a stop ends it, as `Cancelled`.
    Hang,
}

impl Reply {
    pub fn ok() -> Reply {
        Reply::Done(vec!["Ok".to_string()])
    }

    pub fn lines(lines: &[&str]) -> Reply {
        Reply::Done(lines.iter().map(|l| l.to_string()).collect())
    }

    pub fn after_ms(ms: u64) -> Reply {
        Reply::After(Duration::from_millis(ms), vec!["Ok".to_string()])
    }

    pub fn fail(code: ErrorCode) -> Reply {
        Reply::Fail(code, format!("fake {code:?}"))
    }
}

struct Rule {
    device: Option<String>,
    contains: String,
    reply: Reply,
    once: bool,
}

type CommandHook = Arc<dyn Fn(&CommandRequest) + Send + Sync>;
type Rewrite = Arc<dyn Fn(&str) -> String + Send + Sync>;

#[derive(Default)]
struct GatewayState {
    sent: Vec<String>,
    log: Vec<String>,
    requests: Vec<CommandRequest>,
    rules: Vec<Rule>,
    devices: HashMap<String, DeviceInfo>,
    stops: Vec<String>,
    next_id: u64,
    in_flight: HashMap<String, u32>,
    overlap: bool,
    hook: Option<CommandHook>,
    rewrite: Option<Rewrite>,
}

/// Records every command as `device:text` and answers from scripted rules (`Ok` by default).
pub struct FakeGateway {
    state: Mutex<GatewayState>,
    /// `None` cancels every pending command, `Some(device)` the ones of that device.
    cancel: broadcast::Sender<Option<String>>,
}

impl FakeGateway {
    pub fn new() -> Arc<Self> {
        let (cancel, _) = broadcast::channel(64);
        Arc::new(FakeGateway {
            state: Mutex::new(GatewayState::default()),
            cancel,
        })
    }

    /// Answer every command of `device` (any device when empty) whose text contains `contains`.
    pub fn on(&self, device: &str, contains: &str, reply: Reply) {
        self.rule(device, contains, reply, false);
    }

    /// Like [`FakeGateway::on`], for the next matching command only.
    pub fn once(&self, device: &str, contains: &str, reply: Reply) {
        self.rule(device, contains, reply, true);
    }

    fn rule(&self, device: &str, contains: &str, reply: Reply, once: bool) {
        self.state.lock().rules.push(Rule {
            device: (!device.is_empty()).then(|| device.to_string()),
            contains: contains.to_string(),
            reply,
            once,
        });
    }

    /// Called for every command, before it is answered.
    pub fn hook(&self, hook: impl Fn(&CommandRequest) + Send + Sync + 'static) {
        self.state.lock().hook = Some(Arc::new(hook));
    }

    /// The line the device layer puts on the wire instead of the one asked for (as the
    /// speed limit does). The record of the command carries it.
    pub fn rewrite(&self, rewrite: impl Fn(&str) -> String + Send + Sync + 'static) {
        self.state.lock().rewrite = Some(Arc::new(rewrite));
    }

    pub fn sent(&self) -> Vec<String> {
        self.state.lock().sent.clone()
    }

    /// `> device:text` when a command starts, `< device:text` when it ends.
    pub fn log(&self) -> Vec<String> {
        self.state.lock().log.clone()
    }

    pub fn requests(&self) -> Vec<CommandRequest> {
        self.state.lock().requests.clone()
    }

    pub fn stops(&self) -> Vec<String> {
        self.state.lock().stops.clone()
    }

    /// True when two commands were ever in flight on one device at the same time.
    pub fn overlapped(&self) -> bool {
        self.state.lock().overlap
    }

    pub fn pending(&self) -> u32 {
        self.state.lock().in_flight.values().sum()
    }

    pub fn add_device(&self, id: &str, kind: DeviceKind) {
        let info = DeviceInfo {
            config: DeviceConfig {
                id: id.to_string(),
                name: id.to_string(),
                kind,
                profile: "fake".to_string(),
                link: LinkConfig::Simulated {
                    model: "fake".to_string(),
                },
                auto_connect: false,
                options: DeviceOptions::default(),
                usb: None,
            },
            connection: ConnectionState::Connected,
            last_error: None,
            identity: None,
            queue: QueueInfo::default(),
            state: DeviceState::default(),
        };
        self.state.lock().devices.insert(id.to_string(), info);
    }

    /// A conveyor whose state says whether it runs, as the device layer's does.
    pub fn add_belt(&self, id: &str) {
        self.add_device(id, DeviceKind::Conveyor);
        self.update_device(id, |d| d.state.conveyor = Some(ConveyorState::default()));
    }

    pub fn update_device(&self, id: &str, change: impl FnOnce(&mut DeviceInfo)) {
        let mut state = self.state.lock();
        let info = state.devices.get_mut(id).expect("device was added");
        change(info);
    }

    fn record(&self, id: u64, request: &CommandRequest, replies: Vec<String>) -> CommandRecord {
        CommandRecord {
            id,
            device: request.device.clone(),
            text: match self.state.lock().rewrite.clone() {
                Some(rewrite) => rewrite(&request.text),
                None => request.text.clone(),
            },
            origin: request.origin.clone(),
            state: CommandState::Done,
            replies,
            error: None,
            queued_at: now_ms(),
            sent_at: Some(now_ms()),
            finished_at: Some(now_ms()),
        }
    }
}

async fn cancelled(cancel: &mut broadcast::Receiver<Option<String>>, device: &str) {
    loop {
        match cancel.recv().await {
            Ok(None) => return,
            Ok(Some(target)) if target == device => return,
            Ok(Some(_)) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => return,
            Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
        }
    }
}

#[async_trait]
impl DeviceGateway for FakeGateway {
    fn devices(&self) -> Vec<DeviceInfo> {
        let mut devices: Vec<DeviceInfo> = self.state.lock().devices.values().cloned().collect();
        devices.sort_by(|a, b| a.config.id.cmp(&b.config.id));
        devices
    }

    fn device(&self, id: &str) -> Result<DeviceInfo> {
        self.state
            .lock()
            .devices
            .get(id)
            .cloned()
            .ok_or_else(|| Error::not_found(format!("device '{id}'")))
    }

    async fn execute(&self, request: CommandRequest) -> Result<CommandRecord> {
        let key = format!("{}:{}", request.device, request.text);
        let (reply, id, mut cancel, hook) = {
            let mut state = self.state.lock();
            state.next_id += 1;
            state.sent.push(key.clone());
            state.log.push(format!("> {key}"));
            state.requests.push(request.clone());
            let count = state.in_flight.entry(request.device.clone()).or_default();
            *count += 1;
            if *count > 1 {
                state.overlap = true;
            }
            let found = state.rules.iter().position(|rule| {
                rule.device.as_deref().is_none_or(|d| d == request.device)
                    && request.text.contains(&rule.contains)
            });
            let reply = match found {
                Some(index) if state.rules[index].once => state.rules.remove(index).reply,
                Some(index) => state.rules[index].reply.clone(),
                None => Reply::ok(),
            };
            (
                reply,
                state.next_id,
                self.cancel.subscribe(),
                state.hook.clone(),
            )
        };
        if let Some(hook) = hook {
            hook(&request);
        }
        let stopped = || Error::new(ErrorCode::Cancelled, "the command was cancelled by a stop");
        let outcome = match reply {
            Reply::Done(lines) => Ok(lines),
            Reply::Fail(code, message) => Err(Error::new(code, message)),
            Reply::After(delay, lines) => tokio::select! {
                _ = tokio::time::sleep(delay) => Ok(lines),
                _ = cancelled(&mut cancel, &request.device) => Err(stopped()),
            },
            Reply::FailAfter(delay, code, message) => tokio::select! {
                _ = tokio::time::sleep(delay) => Err(Error::new(code, message)),
                _ = cancelled(&mut cancel, &request.device) => Err(stopped()),
            },
            Reply::Hang => {
                cancelled(&mut cancel, &request.device).await;
                Err(stopped())
            }
        };
        {
            let mut state = self.state.lock();
            if let Some(count) = state.in_flight.get_mut(&request.device) {
                *count = count.saturating_sub(1);
            }
            state.log.push(format!("< {key}"));
        }
        if let (Ok(_), Some(speed)) = (&outcome, request.text.strip_prefix("M311 ")) {
            let mut state = self.state.lock();
            let info = state.devices.get_mut(&request.device);
            if let Some(belt) = info.and_then(|d| d.state.conveyor.as_mut()) {
                belt.running = speed.trim() != "0";
            }
        }
        outcome.map(|lines| self.record(id, &request, lines))
    }

    fn submit(&self, _request: CommandRequest) -> Result<CommandId> {
        Err(Error::unsupported(
            "submit is not used by the script runtime",
        ))
    }

    fn command(&self, _id: CommandId) -> Option<CommandRecord> {
        None
    }

    async fn act(
        &self,
        _device: &str,
        _action: DeviceAction,
        _origin: CommandOrigin,
    ) -> Result<ActionOutcome> {
        Err(Error::unsupported("act is not used by the script runtime"))
    }

    async fn stop_device(&self, device: &str, _origin: CommandOrigin) -> Result<()> {
        {
            let mut state = self.state.lock();
            state.stops.push(device.to_string());
            let info = state.devices.get_mut(device);
            if let Some(belt) = info.and_then(|d| d.state.conveyor.as_mut()) {
                belt.running = false;
            }
        }
        let _ = self.cancel.send(Some(device.to_string()));
        Ok(())
    }

    async fn stop_all(&self, _origin: CommandOrigin) {
        self.state.lock().stops.push("*".to_string());
        let _ = self.cancel.send(None);
    }
}

// ───────────────────────────── Cell ─────────────────────────────

#[derive(Default)]
struct CellInner {
    state: CellState,
    begins: Vec<String>,
    ends: Vec<String>,
    raised: Vec<CellFault>,
    refuse: Option<Error>,
}

/// Counts `begin_auto` / `end_auto`, records raised faults and publishes `cell` events.
pub struct FakeCell {
    bus: Bus,
    inner: Mutex<CellInner>,
}

impl FakeCell {
    pub fn new(bus: Bus) -> Arc<Self> {
        Arc::new(FakeCell {
            bus,
            inner: Mutex::new(CellInner::default()),
        })
    }

    pub fn begins(&self) -> Vec<String> {
        self.inner.lock().begins.clone()
    }

    pub fn ends(&self) -> Vec<String> {
        self.inner.lock().ends.clone()
    }

    /// Faults raised through `CellGate::raise_fault` (that is: by the script runtime).
    pub fn raised(&self) -> Vec<CellFault> {
        self.inner.lock().raised.clone()
    }

    /// Every `begin_auto` has had its `end_auto`.
    pub fn balanced(&self) -> bool {
        let inner = self.inner.lock();
        let mut begins = inner.begins.clone();
        let mut ends = inner.ends.clone();
        begins.sort();
        ends.sort();
        begins == ends && inner.state.running.is_empty()
    }

    /// Make the next `begin_auto` calls fail.
    pub fn refuse_begin(&self, error: Option<Error>) {
        self.inner.lock().refuse = error;
    }

    /// The cell faults for a reason outside any script (a device timed out, …).
    pub fn fault_from_outside(&self, message: &str) {
        let snapshot = {
            let mut inner = self.inner.lock();
            inner.state.mode = CellMode::Faulted;
            inner.state.fault = Some(CellFault {
                code: ErrorCode::Timeout,
                message: message.to_string(),
                device: Some("robot9".to_string()),
                program: None,
                at: now_ms(),
            });
            inner.state.clone()
        };
        self.bus.emit(CoreEvent::Cell { cell: snapshot });
    }

    /// Faulted without any event: the runtime has to notice by asking.
    pub fn fault_silently(&self, message: &str) {
        let mut inner = self.inner.lock();
        inner.state.mode = CellMode::Faulted;
        inner.state.fault = Some(CellFault {
            code: ErrorCode::Timeout,
            message: message.to_string(),
            device: None,
            program: None,
            at: now_ms(),
        });
    }

    pub fn reset(&self) {
        let snapshot = {
            let mut inner = self.inner.lock();
            inner.state.fault = None;
            inner.state.mode = if inner.state.running.is_empty() {
                CellMode::Ready
            } else {
                CellMode::AutoRunning
            };
            inner.state.clone()
        };
        self.bus.emit(CoreEvent::Cell { cell: snapshot });
    }
}

impl CellGate for FakeCell {
    fn state(&self) -> CellState {
        self.inner.lock().state.clone()
    }

    fn begin_auto(&self, program: &str) -> Result<()> {
        let snapshot = {
            let mut inner = self.inner.lock();
            if let Some(error) = &inner.refuse {
                return Err(error.clone());
            }
            if inner.state.mode == CellMode::Faulted {
                return Err(Error::new(ErrorCode::CellFaulted, "the cell is faulted"));
            }
            inner.begins.push(program.to_string());
            inner.state.running.push(program.to_string());
            inner.state.mode = CellMode::AutoRunning;
            inner.state.clone()
        };
        self.bus.emit(CoreEvent::Cell { cell: snapshot });
        Ok(())
    }

    fn end_auto(&self, program: &str) {
        let snapshot = {
            let mut inner = self.inner.lock();
            inner.ends.push(program.to_string());
            if let Some(index) = inner.state.running.iter().position(|p| p == program) {
                inner.state.running.remove(index);
            }
            if inner.state.running.is_empty() && inner.state.mode != CellMode::Faulted {
                inner.state.mode = CellMode::Ready;
            }
            inner.state.clone()
        };
        self.bus.emit(CoreEvent::Cell { cell: snapshot });
    }

    fn raise_fault(&self, fault: CellFault) {
        let snapshot = {
            let mut inner = self.inner.lock();
            inner.raised.push(fault.clone());
            inner.state.mode = CellMode::Faulted;
            inner.state.fault = Some(fault);
            inner.state.clone()
        };
        self.bus.emit(CoreEvent::Cell { cell: snapshot });
    }
}

// ───────────────────────────── Variables ─────────────────────────────

#[derive(Default)]
pub struct MemoryVars {
    entries: Mutex<BTreeMap<String, VarEntry>>,
}

impl MemoryVars {
    pub fn new() -> Arc<Self> {
        Arc::new(MemoryVars::default())
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.lock().contains_key(name)
    }

    pub fn entry(&self, name: &str) -> Option<VarEntry> {
        self.entries.lock().get(name).cloned()
    }

    /// The value as a number; panics when it is missing or not numeric.
    pub fn num(&self, name: &str) -> f64 {
        match self.get(name) {
            Some(VarValue::Number(value)) => value,
            Some(VarValue::Bool(value)) => f64::from(u8::from(value)),
            Some(VarValue::Text(text)) => text
                .parse()
                .unwrap_or_else(|_| panic!("variable {name} is the text {text:?}")),
            other => panic!("variable {name} is {other:?}"),
        }
    }

    /// The value as the text a script would see.
    pub fn text(&self, name: &str) -> String {
        match self.get(name) {
            Some(VarValue::Text(text)) => text,
            Some(VarValue::Number(value)) => {
                if value.fract() == 0.0 && value.abs() < 1e15 {
                    format!("{}", value as i64)
                } else {
                    format!("{value}")
                }
            }
            Some(VarValue::Bool(value)) => value.to_string(),
            Some(VarValue::Point2(p)) => format!("{},{}", p.x, p.y),
            Some(VarValue::Point3(p)) => format!("{},{},{}", p.x, p.y, p.z),
            other => panic!("variable {name} is {other:?}"),
        }
    }
}

impl VarStore for MemoryVars {
    fn get(&self, name: &str) -> Option<VarValue> {
        self.entries.lock().get(name).map(|e| e.value.clone())
    }

    fn set(&self, name: &str, value: VarValue, persistent: bool) -> Result<()> {
        let mut entries = self.entries.lock();
        let write = vars::plan_write(&entries, name, value, persistent)?;
        for name in &write.removed {
            entries.remove(name);
        }
        entries.insert(
            write.name.clone(),
            VarEntry {
                name: write.name,
                value: write.value,
                persistent: write.persistent,
                updated_at: now_ms(),
                taught_by: None,
            },
        );
        Ok(())
    }

    fn compare_and_set(
        &self,
        name: &str,
        expected: Option<&VarValue>,
        value: VarValue,
        persistent: bool,
    ) -> Result<()> {
        let mut entries = self.entries.lock();
        if entries.get(name).map(|e| &e.value) != expected {
            return Err(Error::new(ErrorCode::Conflict, "the variable changed"));
        }
        entries.insert(
            name.to_string(),
            VarEntry {
                name: name.to_string(),
                value,
                persistent,
                updated_at: now_ms(),
                taught_by: None,
            },
        );
        Ok(())
    }

    fn remove(&self, name: &str) -> bool {
        self.entries.lock().remove(name).is_some()
    }

    fn list(&self, prefix: Option<&str>) -> Vec<VarEntry> {
        self.entries
            .lock()
            .values()
            .filter(|e| prefix.is_none_or(|p| e.name.starts_with(p)))
            .cloned()
            .collect()
    }
}

// ───────────────────────────── Extensions ─────────────────────────────

type Handler = dyn Fn(&str, &[VarValue]) -> Result<VarValue> + Send + Sync;

/// A script extension backed by a closure `(name, args) -> value`.
pub struct FakeExtension {
    names: Vec<String>,
    handler: Box<Handler>,
    delay: Option<Duration>,
    calls: Mutex<Vec<(String, String, Vec<VarValue>)>>,
}

impl FakeExtension {
    pub fn new(
        names: &[&str],
        handler: impl Fn(&str, &[VarValue]) -> Result<VarValue> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(FakeExtension {
            names: names.iter().map(|n| n.to_string()).collect(),
            handler: Box::new(handler),
            delay: None,
            calls: Mutex::new(Vec::new()),
        })
    }

    /// Every call takes this long before it answers.
    pub fn slow(
        names: &[&str],
        delay: Duration,
        handler: impl Fn(&str, &[VarValue]) -> Result<VarValue> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(FakeExtension {
            names: names.iter().map(|n| n.to_string()).collect(),
            handler: Box::new(handler),
            delay: Some(delay),
            calls: Mutex::new(Vec::new()),
        })
    }

    /// `(program, name, args)` of every call so far.
    pub fn calls(&self) -> Vec<(String, String, Vec<VarValue>)> {
        self.calls.lock().clone()
    }

    pub fn call_names(&self) -> Vec<String> {
        self.calls.lock().iter().map(|c| c.1.clone()).collect()
    }
}

#[async_trait]
impl ScriptExtension for FakeExtension {
    fn names(&self) -> Vec<String> {
        self.names.clone()
    }

    async fn call(&self, program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        self.calls
            .lock()
            .push((program.to_string(), name.to_string(), args.to_vec()));
        if let Some(delay) = self.delay {
            tokio::time::sleep(delay).await;
        }
        (self.handler)(name, args)
    }
}

// ───────────────────────────── Test rig ─────────────────────────────

/// A worker pool wired to the fakes.
pub struct Rig {
    pub bus: Bus,
    pub gateway: Arc<FakeGateway>,
    pub cell: Arc<FakeCell>,
    pub vars: Arc<MemoryVars>,
    pub pool: Arc<WorkerPool>,
    receiver: Mutex<broadcast::Receiver<CoreEvent>>,
    events: Mutex<Vec<CoreEvent>>,
}

impl Rig {
    pub fn new() -> Rig {
        Rig::with(Vec::new())
    }

    pub fn with(extensions: Vec<Arc<dyn ScriptExtension>>) -> Rig {
        Rig::with_vars(MemoryVars::new(), extensions)
    }

    /// For extensions that publish variables themselves: they share `vars` with the rig.
    pub fn with_vars(vars: Arc<MemoryVars>, extensions: Vec<Arc<dyn ScriptExtension>>) -> Rig {
        let bus = Bus::new();
        let receiver = Mutex::new(bus.subscribe());
        let gateway = FakeGateway::new();
        let cell = FakeCell::new(bus.clone());
        let pool = WorkerPool::new(RuntimeContext {
            bus: bus.clone(),
            devices: gateway.clone(),
            cell: cell.clone(),
            vars: vars.clone(),
            extensions,
        });
        Rig {
            bus,
            gateway,
            cell,
            vars,
            pool,
            receiver,
            events: Mutex::new(Vec::new()),
        }
    }

    pub fn request(program: &str, source: &str) -> RunRequest {
        RunRequest {
            program: program.to_string(),
            source: source.to_string(),
            revision: 1,
            default_device: None,
            from_line: None,
            checked: None,
        }
    }

    pub fn start(&self, program: &str, source: &str) -> Result<WorkerInfo> {
        self.pool.start(Rig::request(program, source))
    }

    /// Start a program and wait until its worker ended, whatever the outcome.
    pub async fn run(&self, program: &str, source: &str) -> WorkerInfo {
        match self.start(program, source) {
            Ok(_) => self.wait_done(program).await,
            Err(_) => self.pool.get(program).expect("a refused start is recorded"),
        }
    }

    /// Run a program that must complete; panics with its error otherwise.
    pub async fn run_ok(&self, program: &str, source: &str) -> WorkerInfo {
        let info = self.run(program, source).await;
        assert_eq!(
            info.state,
            WorkerState::Completed,
            "{program} ended {:?}: {:?}\n{source}",
            info.state,
            info.error
        );
        assert_eq!(info.error, None);
        info
    }

    /// Run a program that must end `failed`; returns the error message.
    pub async fn run_failed(&self, program: &str, source: &str) -> String {
        let info = self.run(program, source).await;
        assert_eq!(
            info.state,
            WorkerState::Failed,
            "{program} ended {:?}: {:?}\n{source}",
            info.state,
            info.error
        );
        let error = info.error.expect("a failed worker carries an error");
        // The text itself does not name the line (the diagnostic carries it); put it in
        // front, as the app shows it.
        assert!(!error.message.starts_with("Line "), "{}", error.message);
        format!("Line {}: {}", error.line, error.message)
    }

    /// Wait (in test time) until the worker is no longer active.
    pub async fn wait_done(&self, program: &str) -> WorkerInfo {
        for _ in 0..600_000 {
            if let Some(info) = self.pool.get(program) {
                if !info.state.is_active() {
                    // Let the supervisor finish its bookkeeping.
                    settle().await;
                    return self.pool.get(program).expect("worker");
                }
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("{program} did not end: {:?}", self.pool.get(program));
    }

    /// Wait (in test time) until the worker reports `state`.
    pub async fn wait_state(&self, program: &str, state: WorkerState) -> WorkerInfo {
        for _ in 0..60_000 {
            if let Some(info) = self.pool.get(program) {
                if info.state == state {
                    return info;
                }
                assert!(
                    info.state.is_active(),
                    "{program} ended {:?} ({:?}) while waiting for {state:?}",
                    info.state,
                    info.error
                );
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!(
            "{program} never reached {state:?}: {:?}",
            self.pool.get(program)
        );
    }

    /// Wait (in test time) until the gateway has seen `count` commands.
    pub async fn wait_sent(&self, count: usize) {
        for _ in 0..60_000 {
            if self.gateway.sent().len() >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("only {:?} were sent", self.gateway.sent());
    }

    pub fn sent(&self) -> Vec<String> {
        self.gateway.sent()
    }

    pub fn num(&self, name: &str) -> f64 {
        self.vars.num(name)
    }

    pub fn text(&self, name: &str) -> String {
        self.vars.text(name)
    }

    pub fn has(&self, name: &str) -> bool {
        self.vars.has(name)
    }

    pub fn set_num(&self, name: &str, value: f64) {
        self.vars
            .set(name, VarValue::Number(value), false)
            .expect("set");
    }

    /// Every event published so far, in order.
    pub fn events(&self) -> Vec<CoreEvent> {
        let mut receiver = self.receiver.lock();
        let mut events = self.events.lock();
        loop {
            match receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        events.clone()
    }

    pub fn worker_events(&self, program: &str) -> Vec<WorkerInfo> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::Worker { worker } if worker.program == program => Some(worker),
                _ => None,
            })
            .collect()
    }

    pub fn states(&self, program: &str) -> Vec<WorkerState> {
        let mut states: Vec<WorkerState> = Vec::new();
        for worker in self.worker_events(program) {
            if states.last() != Some(&worker.state) {
                states.push(worker.state);
            }
        }
        states
    }

    pub fn outputs(&self, program: &str) -> Vec<WorkerOutput> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::WorkerOutput { output } if output.program == program => Some(output),
                _ => None,
            })
            .collect()
    }

    /// Text of everything the program printed with `logMessage`.
    pub fn prints(&self, program: &str) -> Vec<String> {
        self.outputs(program)
            .into_iter()
            .filter(|output| output.level == OutputLevel::Print)
            .map(|output| output.text)
            .collect()
    }
}

/// Let every ready task run, without advancing the clock.
pub async fn settle() {
    for _ in 0..64 {
        tokio::task::yield_now().await;
    }
}
