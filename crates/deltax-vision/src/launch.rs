//! External detectors the app starts itself: the `detector.start` of a job (a command, its
//! arguments, folder and variables). The app starts it while the project is open, starts it
//! again when it ends on its own (at most 3 times a minute), keeps its last lines of output,
//! and stops it when the project closes, the job changes or the app quits.
//!
//! A project is a file that can come from anywhere, and a command in it is a program on this
//! computer. So a command runs only once the operator allowed it **on this computer**: the
//! approvals live in the app's data folder (project folder + the exact command), never in the
//! project. Another command, or the same project in another folder, asks again.
//!
//! The detector answers at `http://127.0.0.1:<port>`: the port of the job's address, or a
//! free one the app picks and passes as `{port}` (and `DELTAX_DETECTOR_PORT`).
//!
//! Plain threads: one supervisor per detector, two readers for its output.

use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Lines of output kept per detector.
const MAX_LINES: usize = 60;
/// Longer lines are cut.
const MAX_LINE: usize = 400;
/// Pause before a detector that ended is started again.
const RESTART_PAUSE: Duration = Duration::from_secs(1);
/// At most this many starts again within [`RESTART_WINDOW`]; one more ending gives up.
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(60);
/// How long a detector may take to end after it was asked to (Windows ends it at once).
#[cfg(unix)]
const STOP_GRACE: Duration = Duration::from_millis(1500);
const TICK: Duration = Duration::from_millis(100);
const HOST: &str = "127.0.0.1";

/// One command allowed on this computer, for one project folder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Approval {
    project: String,
    start: DetectorStart,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ApprovalFile {
    #[serde(default)]
    allowed: Vec<Approval>,
}

/// A command that waits to be allowed, as `deltax-pro remote detectors` shows it on a
/// computer that runs the app without a window.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DetectorRequest {
    pub project: String,
    pub job_name: String,
    pub start: DetectorStart,
    pub command_line: String,
    pub folder: String,
    pub env: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Default)]
struct RequestFile {
    #[serde(default)]
    waiting: Vec<DetectorRequest>,
}

/// Beside the approvals.
fn requests_file(approvals: &Path) -> PathBuf {
    approvals.with_file_name("detector-requests.json")
}

fn read_allowed(approvals: &Path) -> Vec<Approval> {
    // Approvals that cannot be read: every detector asks again.
    match files::load::<ApprovalFile>(approvals) {
        JsonFile::Ok(read) => read.allowed,
        JsonFile::Missing | JsonFile::Corrupt(_) => Vec::new(),
    }
}

/// The commands the running app waits with, for the app whose approvals are in `approvals`.
pub fn waiting(approvals: &Path) -> Vec<DetectorRequest> {
    let allowed = read_allowed(approvals);
    match files::load::<RequestFile>(&requests_file(approvals)) {
        JsonFile::Ok(read) => read
            .waiting
            .into_iter()
            .filter(|r| {
                !allowed
                    .iter()
                    .any(|a| a.project == r.project && a.start == r.start)
            })
            .collect(),
        JsonFile::Missing | JsonFile::Corrupt(_) => Vec::new(),
    }
}

/// The person at this computer allows `request`. A running app takes it within seconds.
pub fn allow_waiting(approvals: &Path, request: &DetectorRequest) -> Result<()> {
    let mut allowed = read_allowed(approvals);
    allowed.push(Approval {
        project: request.project.clone(),
        start: request.start.clone(),
    });
    files::write_json(approvals, &ApprovalFile { allowed })
}

#[derive(Default)]
struct Approvals {
    file: Option<PathBuf>,
    /// When `file` was last changed, as read here.
    modified: Option<SystemTime>,
    allowed: Vec<Approval>,
    /// What the file of waiting commands says now.
    waiting: Vec<DetectorRequest>,
}

impl Approvals {
    /// Take what `deltax-pro remote detectors` allowed since the last look.
    fn refresh(&mut self) {
        let Some(file) = &self.file else { return };
        let modified = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if modified != self.modified {
            self.allowed = read_allowed(file);
            self.modified = modified;
        }
    }

    /// Write down which commands wait, when that changed.
    fn note_waiting(&mut self, waiting: Vec<DetectorRequest>) {
        let Some(file) = &self.file else { return };
        if waiting == self.waiting {
            return;
        }
        let path = requests_file(file);
        let written = if waiting.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            }
        } else {
            files::write_json(
                &path,
                &RequestFile {
                    waiting: waiting.clone(),
                },
            )
        };
        match written {
            Ok(()) => self.waiting = waiting,
            Err(e) => tracing::warn!(error = %e, "the waiting detector commands were not saved"),
        }
    }

    fn allows(&self, dir: &Path, start: &DetectorStart) -> bool {
        let project = dir.display().to_string();
        self.allowed
            .iter()
            .any(|a| a.project == project && &a.start == start)
    }
}

/// What a job asks for.
#[derive(Clone, Debug, PartialEq)]
struct Wish {
    dir: PathBuf,
    start: DetectorStart,
    /// The port of the job's address; `None`: any free one.
    port: Option<u16>,
}

struct Run {
    job: String,
    wish: Wish,
    /// Where it answers; kept while the run lasts, so its address does not change.
    port: u16,
    /// Stopped by the operator: it starts again only when the operator says so.
    held: bool,
    shared: Arc<Shared>,
    /// The supervisor, once started. Finished on its own: it gave up (see the state).
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    info: Mutex<DetectorRun>,
    child: Mutex<Option<Child>>,
    quit: AtomicBool,
}

/// Everything needed to start the process.
struct Plan {
    program: PathBuf,
    args: Vec<String>,
    folder: PathBuf,
    env: BTreeMap<String, String>,
    path: OsString,
    job_name: String,
    port: u16,
}

#[derive(Default)]
pub struct Launcher {
    approvals: Mutex<Approvals>,
    runs: Mutex<Vec<Run>>,
}

impl Drop for Launcher {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Launcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep the approvals in `file` (read now). Without a file they last until the app quits.
    pub fn use_approvals(&self, file: PathBuf) {
        let mut approvals = Approvals {
            // What an earlier run left waiting is written again, or removed, by `sync`.
            waiting: waiting(&file),
            file: Some(file),
            ..Approvals::default()
        };
        approvals.refresh();
        *self.approvals.lock() = approvals;
    }

    /// Whether `start` may run for the project in `dir` on this computer.
    pub fn allows(&self, dir: &Path, start: &DetectorStart) -> bool {
        self.approvals.lock().allows(dir, start)
    }

    /// The operator allows `start` for the project in `dir` on this computer.
    pub fn allow(&self, dir: &Path, start: &DetectorStart) -> Result<()> {
        let mut approvals = self.approvals.lock();
        approvals.refresh();
        if approvals.allows(dir, start) {
            return Ok(());
        }
        approvals.allowed.push(Approval {
            project: dir.display().to_string(),
            start: start.clone(),
        });
        let Some(file) = approvals.file.clone() else {
            return Ok(());
        };
        let written = ApprovalFile {
            allowed: approvals.allowed.clone(),
        };
        files::write_json(&file, &written)?;
        approvals.modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        Ok(())
    }

    /// Make the running detectors match the jobs of the project in `dir` (`None`: no project):
    /// start the allowed ones that do not run, stop those whose job is gone or changed. Cheap
    /// when nothing changed.
    pub fn sync(&self, dir: Option<&Path>, jobs: &[VisionJob]) {
        let wishes: Vec<(&VisionJob, Wish)> = match dir {
            Some(dir) => jobs
                .iter()
                .filter_map(|job| {
                    let Some(Detector::External(detector)) = &job.detector else {
                        return None;
                    };
                    // A plugin's finder is run by the engine with the plugin.
                    if detector.plugin.is_some() {
                        return None;
                    }
                    let start = detector.start.as_ref()?;
                    if start.command.trim().is_empty() {
                        return None;
                    }
                    let port = detector
                        .url
                        .as_deref()
                        .and_then(|url| crate::http::Url::parse(url).ok())
                        .map(|url| url.port);
                    Some((
                        job,
                        Wish {
                            dir: dir.to_path_buf(),
                            start: start.clone(),
                            port,
                        },
                    ))
                })
                .collect(),
            None => Vec::new(),
        };
        let mut approvals = self.approvals.lock();
        approvals.refresh();
        let mut waiting = Vec::new();
        let mut runs = self.runs.lock();
        runs.retain_mut(|run| {
            let same = wishes
                .iter()
                .any(|(job, wish)| job.id == run.job && *wish == run.wish);
            if !same {
                stop(run);
            }
            same
        });
        for (job, wish) in wishes {
            let index = match runs.iter().position(|r| r.job == job.id) {
                Some(index) => index,
                None => {
                    runs.push(Run::new(job, wish.clone()));
                    runs.len() - 1
                }
            };
            let run = &mut runs[index];
            run.shared.info.lock().job_name = job.name.clone();
            if !approvals.allows(&wish.dir, &wish.start) {
                stop(run);
                let mut info = run.shared.info.lock();
                info.state = DetectorRunState::NeedsApproval;
                info.problem = None;
                waiting.push(DetectorRequest {
                    project: wish.dir.display().to_string(),
                    job_name: job.name.clone(),
                    start: wish.start.clone(),
                    command_line: info.command_line.clone(),
                    folder: info.folder.clone(),
                    env: info.env.clone(),
                });
                continue;
            }
            if run.held || run.worker.is_some() {
                continue;
            }
            launch(run, &job.name);
        }
        approvals.note_waiting(waiting);
    }

    /// The port the detector of `job` answers at, when the app starts it.
    pub fn port_of(&self, job: &str) -> Option<u16> {
        self.runs
            .lock()
            .iter()
            .find(|r| r.job == job)
            .map(|r| r.port)
    }

    /// The operator starts (`on`) or stops the detector of `job`. Starting also starts again
    /// one that gave up.
    pub fn set_running(&self, job: &str, on: bool) -> Result<()> {
        let mut approvals = self.approvals.lock();
        approvals.refresh();
        let mut runs = self.runs.lock();
        let run = runs
            .iter_mut()
            .find(|r| r.job == job)
            .ok_or_else(|| Error::not_found(format!("a detector the app starts for job {job}")))?;
        stop(run);
        if !on {
            run.held = true;
            let mut info = run.shared.info.lock();
            info.state = DetectorRunState::Stopped;
            info.problem = None;
            return Ok(());
        }
        if !approvals.allows(&run.wish.dir, &run.wish.start) {
            return Err(Error::invalid(
                "This command is not allowed on this computer yet.",
            ));
        }
        run.held = false;
        run.shared.info.lock().restarts = 0;
        let name = run.shared.info.lock().job_name.clone();
        launch(run, &name);
        Ok(())
    }

    /// The detectors the app starts, one per job, in the order of the jobs.
    pub fn runs(&self) -> Vec<DetectorRun> {
        self.runs
            .lock()
            .iter()
            .map(|r| r.shared.info.lock().clone())
            .collect()
    }

    /// Stop every detector (the app quits).
    pub fn stop_all(&self) {
        let mut runs = self.runs.lock();
        for run in runs.iter_mut() {
            stop(run);
        }
        runs.clear();
    }
}

impl Run {
    fn new(job: &VisionJob, wish: Wish) -> Self {
        let port = wish.port.unwrap_or_else(free_port);
        let folder = folder_of(&wish.dir, &wish.start);
        let args = fill_all(&wish.start.args, port);
        let info = DetectorRun {
            job: job.id.clone(),
            job_name: job.name.clone(),
            state: DetectorRunState::NeedsApproval,
            command_line: command_line(&wish.start.command, &args),
            folder: folder.display().to_string(),
            env: wish
                .start
                .env
                .iter()
                .map(|(k, v)| (k.clone(), fill(v, port)))
                .collect(),
            ..DetectorRun::default()
        };
        Self {
            job: job.id.clone(),
            wish,
            port,
            held: false,
            shared: Arc::new(Shared {
                info: Mutex::new(info),
                child: Mutex::new(None),
                quit: AtomicBool::new(false),
            }),
            worker: None,
        }
    }
}

/// A port nobody listens on now, for a detector to answer at.
fn free_port() -> u16 {
    std::net::TcpListener::bind((HOST, 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(8765)
}

/// Start the supervisor of `run` (it starts the process).
fn launch(run: &mut Run, job_name: &str) {
    let port = run.port;
    let start = &run.wish.start;
    let folder = folder_of(&run.wish.dir, start);
    let env: BTreeMap<String, String> = start
        .env
        .iter()
        .map(|(k, v)| (k.clone(), fill(v, port)))
        .collect();
    let path = search_path(&env);
    let args = fill_all(&start.args, port);
    {
        let mut info = run.shared.info.lock();
        info.command_line = command_line(&start.command, &args);
        info.folder = folder.display().to_string();
        info.env = env.clone();
    }
    if !folder.is_dir() {
        let mut info = run.shared.info.lock();
        info.state = DetectorRunState::Failed;
        info.problem = Some(format!("The folder {} does not exist.", folder.display()));
        run.worker = None;
        return;
    }
    let Some(program) = find_program(&start.command, &folder, &path) else {
        let mut info = run.shared.info.lock();
        info.state = DetectorRunState::Failed;
        info.problem = Some(format!(
            "The command `{}` was not found. Write its full path (for example the python of your environment).",
            start.command
        ));
        return;
    };
    let plan = Plan {
        program,
        args,
        folder,
        env,
        path,
        job_name: job_name.to_string(),
        port,
    };
    let shared = run.shared.clone();
    shared.quit.store(false, Ordering::Relaxed);
    {
        let mut info = shared.info.lock();
        info.state = DetectorRunState::Running;
        info.problem = None;
    }
    match std::thread::Builder::new()
        .name("detector".into())
        .spawn(move || supervise(shared, &plan))
    {
        Ok(handle) => run.worker = Some(handle),
        Err(e) => {
            let mut info = run.shared.info.lock();
            info.state = DetectorRunState::Failed;
            info.problem = Some(format!("cannot start the detector ({e})"));
        }
    }
}

/// Stop the process of `run` and its supervisor; the run stays (state `Stopped`).
fn stop(run: &mut Run) {
    run.shared.quit.store(true, Ordering::Relaxed);
    let child = run.shared.child.lock().take();
    if let Some(child) = child {
        end(child);
    }
    if let Some(worker) = run.worker.take() {
        let _ = worker.join();
    }
    let mut info = run.shared.info.lock();
    if matches!(
        info.state,
        DetectorRunState::Running | DetectorRunState::Restarting
    ) {
        info.state = DetectorRunState::Stopped;
    }
    info.pid = None;
}

/// Start the process, and again when it ends on its own, until told to quit or it ended too
/// often.
fn supervise(shared: Arc<Shared>, plan: &Plan) {
    let mut starts: VecDeque<Instant> = VecDeque::new();
    loop {
        if shared.quit.load(Ordering::Relaxed) {
            return;
        }
        starts.push_back(Instant::now());
        let mut child = match spawn(plan) {
            Ok(child) => child,
            Err(e) => {
                let mut info = shared.info.lock();
                info.state = DetectorRunState::Failed;
                info.pid = None;
                info.problem = Some(format!("It cannot start: {e}."));
                return;
            }
        };
        if let Some(out) = child.stdout.take() {
            read_lines(shared.clone(), out);
        }
        if let Some(err) = child.stderr.take() {
            read_lines(shared.clone(), err);
        }
        {
            let mut info = shared.info.lock();
            info.state = DetectorRunState::Running;
            info.pid = Some(child.id());
            info.started_ms = Some(now_ms());
        }
        tracing::info!(job = %plan.job_name, pid = child.id(), program = %plan.program.display(), "external detector started");
        *shared.child.lock() = Some(child);
        let status = loop {
            let mut slot = shared.child.lock();
            if shared.quit.load(Ordering::Relaxed) {
                if let Some(child) = slot.take() {
                    end(child);
                }
                return;
            }
            let Some(child) = slot.as_mut() else {
                return;
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    slot.take();
                    break Some(status);
                }
                Ok(None) => {}
                Err(_) => {
                    slot.take();
                    break None;
                }
            }
            drop(slot);
            std::thread::sleep(TICK);
        };
        let mut ended = match status.and_then(|s| s.code()) {
            Some(code) => format!("It ended with exit code {code}"),
            None => "It ended".to_string(),
        };
        // Its output readers may still be busy with the last lines.
        std::thread::sleep(TICK);
        if let Some(hint) = missing_module(&shared.info.lock().output, &plan.program) {
            ended = format!("{ended}. {hint}");
        }
        tracing::warn!(job = %plan.job_name, "{ended}");
        while starts.front().is_some_and(|t| t.elapsed() > RESTART_WINDOW) {
            starts.pop_front();
        }
        if starts.len() > MAX_RESTARTS {
            let mut info = shared.info.lock();
            info.state = DetectorRunState::Failed;
            info.pid = None;
            info.problem = Some(format!(
                "{ended}, {} times within a minute: it is not started again until you start it. Its output below may say why.",
                starts.len()
            ));
            return;
        }
        {
            let mut info = shared.info.lock();
            info.state = DetectorRunState::Restarting;
            info.pid = None;
            info.restarts += 1;
            info.problem = Some(format!("{ended}; it starts again."));
        }
        let pause = Instant::now();
        while pause.elapsed() < RESTART_PAUSE {
            if shared.quit.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(TICK);
        }
    }
}

fn spawn(plan: &Plan) -> std::io::Result<Child> {
    let mut command = Command::new(&plan.program);
    command
        .args(&plan.args)
        .current_dir(&plan.folder)
        .env("PATH", &plan.path)
        .env("DELTAX_DETECTOR_HOST", HOST)
        .env("DELTAX_DETECTOR_PORT", plan.port.to_string())
        .env("DELTAX_JOB", &plan.job_name)
        .envs(&plan.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !plan.env.contains_key("PYTHONUNBUFFERED") {
        // Python buffers what it prints into a pipe: the output would come late, or never.
        command.env("PYTHONUNBUFFERED", "1");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: stopping it also stops what it started (a shell script's python).
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn()
}

/// Ask the process (and what it started) to end; end it hard if it does not.
fn end(mut child: Child) {
    #[cfg(unix)]
    {
        let group = child.id() as i32;
        // SAFETY: plain signals to the process group the detector leads.
        unsafe {
            libc::kill(-group, libc::SIGTERM);
        }
        let asked = Instant::now();
        while asked.elapsed() < STOP_GRACE {
            if matches!(child.try_wait(), Ok(Some(_))) {
                // The group may outlive its leader for a moment.
                unsafe {
                    libc::kill(-group, libc::SIGKILL);
                }
                return;
            }
            std::thread::sleep(TICK / 2);
        }
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // The whole tree: a .bat or a launcher may have started the real detector.
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Keep the last lines `from` writes in the run's output (until it closes).
fn read_lines(shared: Arc<Shared>, from: impl Read + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("detector-output".into())
        .spawn(move || {
            let mut reader = BufReader::new(from);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let text = String::from_utf8_lossy(&bytes);
                let mut line = text.trim_end_matches(['\r', '\n']).to_string();
                if line.chars().count() > MAX_LINE {
                    line = line.chars().take(MAX_LINE).collect::<String>() + "…";
                }
                let mut info = shared.info.lock();
                info.output.push(line);
                let extra = info.output.len().saturating_sub(MAX_LINES);
                info.output.drain(..extra);
            }
        });
}

/// What to install when Python said a module is missing (the last time it said so).
fn missing_module(output: &[String], program: &Path) -> Option<String> {
    let line = output
        .iter()
        .rev()
        .find(|l| l.contains("No module named"))?;
    let name = line
        .split("No module named")
        .nth(1)?
        .trim()
        .trim_matches(|c| c == '\'' || c == '"')
        .split('.')
        .next()?
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let package = match name.as_str() {
        "cv2" => "opencv-python",
        "PIL" => "pillow",
        "yaml" => "pyyaml",
        "sklearn" => "scikit-learn",
        "skimage" => "scikit-image",
        other => other,
    };
    let named = program
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains("python"));
    let python = if named {
        program.display().to_string()
    } else {
        "python".to_string()
    };
    let python = if python.contains(char::is_whitespace) {
        format!("\"{python}\"")
    } else {
        python
    };
    Some(format!(
        "Python cannot find the module `{name}`: install it with `{python} -m pip install {package}`"
    ))
}

/// The working folder: the project folder, or `folder` in it (or anywhere, when absolute).
fn folder_of(dir: &Path, start: &DetectorStart) -> PathBuf {
    match start.folder.as_deref().map(str::trim) {
        Some(folder) if !folder.is_empty() => dir.join(folder),
        _ => dir.to_path_buf(),
    }
}

fn fill(text: &str, port: u16) -> String {
    text.replace("{host}", HOST)
        .replace("{port}", &port.to_string())
}

fn fill_all(args: &[String], port: u16) -> Vec<String> {
    args.iter().map(|a| fill(a, port)).collect()
}

/// The command as a person would type it.
fn command_line(command: &str, args: &[String]) -> String {
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(|part| {
            if part.is_empty() || part.contains(char::is_whitespace) {
                format!("\"{part}\"")
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The PATH the detector gets and its command is looked up in: the app's own (or the one the
/// job sets), plus the usual places of Python and its environments, which an app started from
/// the desktop does not see on macOS and Linux.
fn search_path(env: &BTreeMap<String, String>) -> OsString {
    let base = match env.get("PATH") {
        Some(path) => OsString::from(path),
        None => std::env::var_os("PATH").unwrap_or_default(),
    };
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&base).collect();
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut extra = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ];
        if let Some(home) = home {
            for dir in [
                ".local/bin",
                "miniconda3/bin",
                "anaconda3/bin",
                "miniforge3/bin",
                ".pyenv/shims",
            ] {
                extra.push(home.join(dir));
            }
        }
        for dir in extra {
            if dir.is_dir() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    std::env::join_paths(dirs).unwrap_or(base)
}

/// Where `command` is: a path (relative to the working folder), or a name looked up in
/// `path`.
fn find_program(command: &str, folder: &Path, path: &OsString) -> Option<PathBuf> {
    let command = command.trim();
    let given = Path::new(command);
    if given.is_absolute() {
        return given.is_file().then(|| given.to_path_buf());
    }
    if command.contains('/') || command.contains('\\') {
        let full = folder.join(given);
        return full.is_file().then_some(full);
    }
    let names: Vec<String> = if cfg!(windows) && given.extension().is_none() {
        ["exe", "cmd", "bat", "com"]
            .iter()
            .map(|ext| format!("{command}.{ext}"))
            .collect()
    } else {
        vec![command.to_string()]
    };
    std::env::split_paths(path).find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_python_module_says_what_to_install_with_which_python() {
        let output = [
            "Traceback (most recent call last):".to_string(),
            "ModuleNotFoundError: No module named 'cv2'".to_string(),
        ];
        let venv = Path::new("/home/me/yolo/.venv/bin/python3");
        assert_eq!(
            missing_module(&output, venv).unwrap(),
            "Python cannot find the module `cv2`: install it with `/home/me/yolo/.venv/bin/python3 -m pip install opencv-python`"
        );
        let deep = ["ModuleNotFoundError: No module named 'ultralytics.nn'".to_string()];
        assert!(missing_module(&deep, Path::new("/bin/sh"))
            .unwrap()
            .ends_with("`python -m pip install ultralytics`"));
        assert!(missing_module(&["all good".to_string()], venv).is_none());
    }

    #[test]
    fn host_and_port_are_filled_in() {
        assert_eq!(
            fill_all(
                &["--host".into(), "{host}".into(), "--port={port}".into()],
                52011
            ),
            ["--host", "127.0.0.1", "--port=52011"]
        );
    }
}
