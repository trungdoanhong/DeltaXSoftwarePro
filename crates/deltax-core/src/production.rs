//! The production journal of the open project: every **Run** of the cell (who started it,
//! what it made, how many, how it ended) and every fault, kept over restarts.
//!
//! Two files in the project folder:
//! - `production.json`: the setup (what is counted, when shifts start). It travels with the
//!   project.
//! - `.production.jsonl`: the journal, one JSON entry per line, only ever appended to. It is
//!   a hidden file, so a project file (`.dxproject`) carries the setup to another cell but
//!   not this cell's history.
//!
//! The same entries build the memory picture when the project opens and while it runs, so
//! what a report shows is what the file holds. A run or fault left open by a crash is closed
//! at the last moment the journal knows of.

use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use deltax_vision::world::WorldCounts;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

const SETUP_FILE: &str = "production.json";
const JOURNAL_FILE: &str = ".production.jsonl";
const OLD_JOURNAL_FILE: &str = ".production.old.jsonl";

/// The count of a running run is written at most this often, so a crash loses little and a
/// report can split a long run between two shifts.
const CHECKPOINT_MS: u64 = 60_000;
/// A changing count tells the UI at most this often.
const PING_MS: u64 = 1_000;
const MAX_SHIFTS: usize = 6;
const MAX_VAR_BYTES: usize = 200;
/// Rows of each table in a report (an export has them all).
const REPORT_ROWS: usize = 500;
/// Parts written down kept in memory, the newest (the journal keeps them all).
const PARTS_IN_MEMORY: usize = 200_000;
/// Values of a measurement a report draws.
const RECENT_VALUES: usize = 200;
/// Parts a search for a code's text gives at most.
const FOUND_PARTS: usize = 500;

/// One line of the journal.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Entry {
    RunStarted {
        at: u64,
        run: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        product: Option<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        programs: Vec<ProgramId>,
        door: Door,
    },
    /// The count of a running run so far.
    Progress { at: u64, run: u64, count: f64 },
    RunEnded {
        at: u64,
        run: u64,
        end: RunEnd,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Door>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// What the practice world saw during the run (a run on the simulators).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        practice: Option<PracticeTally>,
    },
    Fault {
        at: u64,
        code: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<DeviceId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<ProgramId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<u64>,
    },
    /// The operator reset the fault: every fault before it is over.
    FaultReset { at: u64 },
    /// A program of a run wrote a part down (`logPart`).
    Part {
        #[serde(flatten)]
        part: ProductionPart,
    },
    /// A plugin allowed to control the cell gave a command, or its switch was turned.
    Plugin {
        #[serde(flatten)]
        command: PluginCommand,
    },
}

impl Entry {
    fn at(&self) -> u64 {
        match self {
            Entry::RunStarted { at, .. }
            | Entry::Progress { at, .. }
            | Entry::RunEnded { at, .. }
            | Entry::Fault { at, .. }
            | Entry::FaultReset { at } => *at,
            Entry::Part { part } => part.at,
            Entry::Plugin { command } => command.at,
        }
    }
}

/// What the programs of a run looked like when the last of them stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunWorst {
    /// All reached their end.
    Finished,
    /// At least one was stopped before its end.
    Stopped,
    /// At least one stopped on a script error.
    Failed,
    /// At least one stopped on a device fault.
    Fault,
}

/// What is known only while a run runs.
struct Live {
    /// The run counts parts (a count variable was set when it started).
    counting: bool,
    /// The count variable's last value.
    last_value: Option<f64>,
    count: f64,
    checkpoint_at: u64,
    /// Who asked to stop it, and whether with STOP (everything halted).
    stop: Option<(Door, bool)>,
    /// A cell fault was raised while it ran.
    faulted: Option<String>,
    /// The practice world's counts when it began (or when a simulated robot first came).
    practice_from: Option<WorldCounts>,
}

impl Live {
    /// What the practice world saw since the run began; `now`: its counts now.
    fn practice(&self, now: Option<&WorldCounts>) -> Option<PracticeTally> {
        let seen = now?.since(self.practice_from.as_ref()?);
        Some(PracticeTally {
            taken: seen.taken,
            missed: seen.missed,
            put_down: seen.put_down,
            offset_mm: seen.mean_offset_mm(),
        })
    }
}

struct Run {
    id: u64,
    product: Option<String>,
    name: String,
    programs: Vec<ProgramId>,
    door: Door,
    started_at: u64,
    ended_at: Option<u64>,
    end: Option<RunEnd>,
    ended_by: Option<Door>,
    message: Option<String>,
    /// The count so far at moments of the run, in time order (the last one is the total).
    points: Vec<(u64, f64)>,
    live: Option<Live>,
    /// Parts its programs wrote down, and of those the ones that failed.
    parts: u32,
    failed: u32,
    /// What the practice world saw, once it ended.
    practice: Option<PracticeTally>,
}

impl Run {
    fn counted(&self) -> bool {
        !self.points.is_empty() || self.live.as_ref().is_some_and(|l| l.counting)
    }

    /// Parts counted before `t`; for a run still running, `now` is its latest moment.
    fn count_before(&self, t: u64, now: u64) -> f64 {
        let mut count = 0.0;
        for (at, value) in &self.points {
            if *at >= t {
                return count;
            }
            count = *value;
        }
        match &self.live {
            Some(live) if live.counting && now < t => live.count,
            _ => count,
        }
    }

    fn count(&self, now: u64) -> Option<f64> {
        self.counted().then(|| self.count_before(u64::MAX, now))
    }
}

#[derive(Default)]
struct Inner {
    dir: Option<PathBuf>,
    setup: ProductionSetup,
    /// In the order they started (ids rise).
    runs: Vec<Run>,
    /// Indexes into `runs` of those still running.
    active: Vec<usize>,
    faults: Vec<ProductionFault>,
    next_run: u64,
    /// Faults raised before this moment belong to another project or an earlier history.
    opened_at: u64,
    file: Option<File>,
    /// Why the journal cannot be written now.
    write_failed: Option<String>,
    /// Whether the last `files` event said so.
    told_failed: bool,
    pinged_at: u64,
    /// The parts written down, oldest first (the newest [`PARTS_IN_MEMORY`]).
    parts: std::collections::VecDeque<ProductionPart>,
    /// What plugins did, oldest first (the newest [`PARTS_IN_MEMORY`]).
    plugin_commands: std::collections::VecDeque<PluginCommand>,
    /// The practice world's counts now; `None`: no simulated robot plays in it.
    practice: Option<WorldCounts>,
}

impl Inner {
    /// Put `entry` into the memory picture. Used when reading the file and when writing it.
    fn apply(&mut self, entry: &Entry) {
        match entry {
            Entry::RunStarted {
                at,
                run,
                product,
                name,
                programs,
                door,
            } => {
                self.next_run = self.next_run.max(run + 1);
                self.runs.push(Run {
                    id: *run,
                    product: product.clone(),
                    name: name.clone(),
                    programs: programs.clone(),
                    door: *door,
                    started_at: *at,
                    ended_at: None,
                    end: None,
                    ended_by: None,
                    message: None,
                    points: Vec::new(),
                    live: None,
                    parts: 0,
                    failed: 0,
                    practice: None,
                });
            }
            Entry::Progress { at, run, count } => {
                if let Some(run) = self.run_mut(*run) {
                    run.points.push((*at, *count));
                }
            }
            Entry::RunEnded {
                at,
                run,
                end,
                by,
                count,
                message,
                practice,
            } => {
                if let Some(run) = self.run_mut(*run) {
                    run.ended_at = Some(*at);
                    run.end = Some(*end);
                    run.ended_by = *by;
                    run.message = message.clone();
                    run.practice = *practice;
                    if let Some(count) = count {
                        run.points.push((*at, *count));
                    }
                }
            }
            Entry::Fault {
                at,
                code,
                message,
                device,
                program,
                run,
            } => self.faults.push(ProductionFault {
                at: *at,
                code: code.clone(),
                message: message.clone(),
                device: device.clone(),
                program: program.clone(),
                run: *run,
                reset_at: None,
            }),
            Entry::FaultReset { at } => {
                for fault in self.faults.iter_mut().rev() {
                    if fault.reset_at.is_some() {
                        break;
                    }
                    fault.reset_at = Some(*at);
                }
            }
            Entry::Part { part } => {
                if let Some(run) = self.run_mut(part.run) {
                    run.parts += 1;
                    run.failed += u32::from(part.pass == Some(false));
                }
                if self.parts.len() >= PARTS_IN_MEMORY {
                    self.parts.pop_front();
                }
                self.parts.push_back(part.clone());
            }
            Entry::Plugin { command } => {
                if self.plugin_commands.len() >= PARTS_IN_MEMORY {
                    self.plugin_commands.pop_front();
                }
                self.plugin_commands.push_back(command.clone());
            }
        }
    }

    fn run_index(&self, id: u64) -> Option<usize> {
        self.runs.binary_search_by_key(&id, |r| r.id).ok()
    }

    fn run_mut(&mut self, id: u64) -> Option<&mut Run> {
        let index = self.run_index(id)?;
        self.runs.get_mut(index)
    }

    fn fault_open(&self) -> bool {
        self.faults.last().is_some_and(|f| f.reset_at.is_none())
    }

    /// Apply `entry` and append it to the journal. `sync`: also force it to the disk (the
    /// entries that must survive a power cut). A journal that cannot be written never stops
    /// the cell: the failure is logged once and the memory picture stays right until the app
    /// closes.
    fn record(&mut self, entry: Entry, sync: bool) {
        self.apply(&entry);
        let Some(dir) = &self.dir else {
            return;
        };
        let written = (|| -> std::io::Result<()> {
            if self.file.is_none() {
                self.file = Some(
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(dir.join(JOURNAL_FILE))?,
                );
            }
            let mut line = serde_json::to_vec(&entry).map_err(std::io::Error::other)?;
            line.push(b'\n');
            let file = self.file.as_mut().expect("opened above");
            file.write_all(&line)?;
            if sync {
                file.sync_data()?;
            }
            Ok(())
        })();
        match written {
            Ok(()) => self.write_failed = None,
            Err(e) => {
                self.file = None;
                if self.write_failed.is_none() {
                    tracing::error!(error = %e, "the production journal cannot be written");
                }
                self.write_failed = Some(e.to_string());
            }
        }
    }

    /// Close what a crash or a closed app left open, at `at`.
    fn close_leftovers(&mut self, at: u64) {
        let open: Vec<u64> = self
            .runs
            .iter()
            .filter(|r| r.ended_at.is_none())
            .map(|r| r.id)
            .collect();
        for run in open {
            let world = self.practice;
            let (at, count, practice) = match self.run_mut(run) {
                Some(r) => {
                    let live = r.live.take();
                    let practice = live.as_ref().and_then(|l| l.practice(world.as_ref()));
                    let count = live.filter(|l| l.counting).map(|l| l.count);
                    (at.max(r.started_at), count, practice)
                }
                None => (at, None, None),
            };
            self.record(
                Entry::RunEnded {
                    at,
                    run,
                    end: RunEnd::Interrupted,
                    by: None,
                    count,
                    message: None,
                    practice,
                },
                true,
            );
        }
        self.active.clear();
        if self.fault_open() {
            let at = at.max(self.faults.last().map_or(0, |f| f.at));
            self.record(Entry::FaultReset { at }, true);
        }
    }
}

/// The production journal and setup of the open project.
pub struct ProductionStore {
    bus: Bus,
    inner: Mutex<Inner>,
}

impl ProductionStore {
    pub fn new(bus: Bus) -> Self {
        Self {
            bus,
            inner: Mutex::new(Inner::default()),
        }
    }

    /// Read the setup and the journal of the project in `dir`. Lines that cannot be read
    /// (the torn last line of a power cut) are skipped.
    pub fn open(&self, dir: &Path, now: u64) {
        let setup = match files::load::<ProductionSetup>(&dir.join(SETUP_FILE)) {
            JsonFile::Ok(setup) => checked(setup).unwrap_or_default(),
            JsonFile::Missing | JsonFile::Corrupt(_) => ProductionSetup::default(),
        };
        let mut inner = Inner {
            dir: Some(dir.to_path_buf()),
            setup,
            next_run: 1,
            opened_at: now,
            ..Inner::default()
        };
        let mut last_at = 0;
        let mut skipped = 0usize;
        if let Ok(file) = File::open(dir.join(JOURNAL_FILE)) {
            for line in BufReader::new(file).split(b'\n') {
                let Ok(line) = line else {
                    skipped += 1;
                    break;
                };
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                match serde_json::from_slice::<Entry>(&line) {
                    Ok(entry) => {
                        last_at = last_at.max(entry.at());
                        inner.apply(&entry);
                    }
                    Err(_) => skipped += 1,
                }
            }
        }
        if skipped > 0 {
            tracing::warn!(skipped, "lines of the production journal could not be read");
        }
        // A file that does not end in a line break (a torn write) would glue the next entry
        // to the broken one.
        if journal_needs_line_break(&dir.join(JOURNAL_FILE)) {
            if let Ok(mut file) = OpenOptions::new().append(true).open(dir.join(JOURNAL_FILE)) {
                let _ = file.write_all(b"\n");
            }
        }
        inner.close_leftovers(last_at);
        *self.inner.lock() = inner;
        self.ping();
    }

    /// The project or the app closes: what still runs is closed as interrupted, an open
    /// fault ends now. The store stays usable.
    pub fn close(&self, now: u64) {
        let mut inner = self.inner.lock();
        inner.close_leftovers(now);
        inner.file = None;
    }

    pub fn setup(&self) -> ProductionSetup {
        self.inner.lock().setup.clone()
    }

    /// The variable that counts parts, when one is set.
    pub fn count_var(&self) -> Option<String> {
        self.inner.lock().setup.count_var.clone()
    }

    pub fn set_setup(&self, setup: ProductionSetup) -> Result<ProductionSetup> {
        let setup = checked(setup)?;
        let mut inner = self.inner.lock();
        if let Some(dir) = &inner.dir {
            files::write_json(&dir.join(SETUP_FILE), &setup)?;
        }
        inner.setup = setup.clone();
        drop(inner);
        self.ping();
        Ok(setup)
    }

    /// A run starts: `product` is the id and name of what it makes (`None`: the start
    /// list), `baseline` the count variable's value before its programs started.
    pub fn begin_run(
        &self,
        now: u64,
        product: Option<(String, String)>,
        programs: Vec<ProgramId>,
        door: Door,
        baseline: Option<f64>,
    ) -> u64 {
        let mut inner = self.inner.lock();
        let run = inner.next_run.max(1);
        let (product, name) = match product {
            Some((id, name)) => (Some(id), name),
            None => (None, String::new()),
        };
        // A clock set back must not put this run before the last one.
        let at = now.max(inner.runs.last().map_or(0, |r| r.started_at));
        inner.record(
            Entry::RunStarted {
                at,
                run,
                product,
                name,
                programs,
                door,
            },
            true,
        );
        let counting = inner.setup.count_var.is_some();
        let index = inner.runs.len() - 1;
        inner.runs[index].live = Some(Live {
            counting,
            last_value: baseline.filter(|v| v.is_finite()),
            count: 0.0,
            checkpoint_at: at,
            stop: None,
            faulted: None,
            practice_from: inner.practice,
        });
        inner.active.push(index);
        drop(inner);
        self.ping();
        run
    }

    /// The product changed while run `id` ran: it ends as a changeover, and a run of
    /// `product` (id and name) goes on with the same programs, from the same door.
    /// `baseline` is the count variable's value now. The new run's id, if `id` was running.
    pub fn changeover(
        &self,
        now: u64,
        id: u64,
        product: (String, String),
        baseline: Option<f64>,
    ) -> Option<u64> {
        let (programs, door) = {
            let mut inner = self.inner.lock();
            let index = inner.run_index(id)?;
            let live = inner.runs[index].live.take()?;
            inner.active.retain(|&i| i != index);
            let at = now.max(inner.runs[index].started_at);
            let practice = live.practice(inner.practice.as_ref());
            inner.record(
                Entry::RunEnded {
                    at,
                    run: id,
                    end: RunEnd::Changeover,
                    by: None,
                    count: live.counting.then_some(live.count),
                    message: None,
                    practice,
                },
                true,
            );
            let run = &inner.runs[index];
            (run.programs.clone(), run.door)
        };
        Some(self.begin_run(now, Some(product), programs, door, baseline))
    }

    /// The runs still running, each with its programs.
    pub fn active(&self) -> Vec<(u64, Vec<ProgramId>)> {
        let inner = self.inner.lock();
        inner
            .active
            .iter()
            .map(|&i| (inner.runs[i].id, inner.runs[i].programs.clone()))
            .collect()
    }

    pub fn is_running(&self) -> bool {
        !self.inner.lock().active.is_empty()
    }

    /// Someone asks to stop: the runs with one of `programs` (`None`: every run). `halt`:
    /// with STOP, which halts every device too. The first request of a run is the one kept.
    pub fn note_stop(&self, programs: Option<&[ProgramId]>, door: Door, halt: bool) {
        let mut inner = self.inner.lock();
        let Inner { runs, active, .. } = &mut *inner;
        for &index in active.iter() {
            let run = &mut runs[index];
            if programs.is_some_and(|list| !run.programs.iter().any(|p| list.contains(p))) {
                continue;
            }
            if let Some(live) = &mut run.live {
                live.stop.get_or_insert((door, halt));
            }
        }
    }

    /// The last program of run `id` stopped.
    pub fn end_run(&self, now: u64, id: u64, worst: RunWorst, message: Option<String>) {
        let mut inner = self.inner.lock();
        let Some(index) = inner.run_index(id) else {
            return;
        };
        let Some(live) = inner.runs[index].live.take() else {
            return;
        };
        inner.active.retain(|&i| i != index);
        let practice = live.practice(inner.practice.as_ref());
        let (end, by, message) = if worst == RunWorst::Fault || live.faulted.is_some() {
            (RunEnd::Fault, None, message.or(live.faulted))
        } else if worst == RunWorst::Failed {
            (RunEnd::Failed, None, message)
        } else if worst == RunWorst::Finished {
            (RunEnd::Finished, None, None)
        } else {
            match live.stop {
                Some((Door::System, _)) => (RunEnd::Interrupted, None, None),
                Some((door, true)) => (RunEnd::Halted, Some(door), None),
                Some((door, false)) => (RunEnd::Stopped, Some(door), None),
                None => (RunEnd::Stopped, None, None),
            }
        };
        let at = now.max(inner.runs[index].started_at);
        inner.record(
            Entry::RunEnded {
                at,
                run: id,
                end,
                by,
                count: live.counting.then_some(live.count),
                message,
                practice,
            },
            true,
        );
        drop(inner);
        self.ping();
    }

    /// The cell changed: a new fault goes to the journal, a fault that is gone was reset.
    pub fn cell_changed(&self, now: u64, cell: &CellState) {
        let mut inner = self.inner.lock();
        match &cell.fault {
            Some(fault) => {
                if fault.at < inner.opened_at
                    || inner.faults.last().is_some_and(|last| last.at == fault.at)
                {
                    return;
                }
                // The run it stopped: the one with the faulted program, else the latest.
                let Inner { runs, active, .. } = &mut *inner;
                let hit = active
                    .iter()
                    .copied()
                    .find(|&i| {
                        fault
                            .program
                            .as_ref()
                            .is_some_and(|p| runs[i].programs.contains(p))
                    })
                    .or(active.last().copied());
                // A fault stops every program of the cell.
                for &index in active.iter() {
                    if let Some(live) = &mut runs[index].live {
                        live.faulted.get_or_insert_with(|| fault.message.clone());
                    }
                }
                let run = hit.map(|i| runs[i].id);
                inner.record(
                    Entry::Fault {
                        at: fault.at,
                        code: code_name(fault.code),
                        message: fault.message.clone(),
                        device: fault.device.clone(),
                        program: fault.program.clone(),
                        run,
                    },
                    true,
                );
            }
            None => {
                if !inner.fault_open() {
                    return;
                }
                let at = now.max(inner.faults.last().map_or(0, |f| f.at));
                inner.record(Entry::FaultReset { at }, true);
            }
        }
        drop(inner);
        self.ping();
    }

    /// The count variable has a new value: what it rose by goes to the latest run that
    /// counts. A value that falls (a program starting over at 0) adds nothing.
    pub fn count_changed(&self, now: u64, value: f64) {
        if !value.is_finite() {
            return;
        }
        let mut inner = self.inner.lock();
        let Some(index) = inner
            .active
            .iter()
            .rev()
            .copied()
            .find(|&i| inner.runs[i].live.as_ref().is_some_and(|l| l.counting))
        else {
            return;
        };
        let id = inner.runs[index].id;
        let live = inner.runs[index].live.as_mut().expect("found above");
        // A variable that did not exist yet starts from 0.
        let rise = value - live.last_value.unwrap_or(0.0);
        live.last_value = Some(value);
        if rise <= 0.0 {
            return;
        }
        live.count += rise;
        let count = live.count;
        if now.saturating_sub(live.checkpoint_at) >= CHECKPOINT_MS {
            live.checkpoint_at = now;
            let at = now.max(inner.runs[index].started_at);
            inner.record(Entry::Progress { at, run: id, count }, false);
        }
        let due = now.saturating_sub(inner.pinged_at) >= PING_MS;
        if due {
            inner.pinged_at = now;
        }
        drop(inner);
        if due {
            self.bus.emit(CoreEvent::Production {});
        }
    }

    /// The practice world's counts now (`None`: no simulated robot plays in it). A run going
    /// on counts from the first counts it sees; the UI hears of a change at most every
    /// [`PING_MS`].
    pub fn practice_changed(&self, now: u64, counts: Option<WorldCounts>) {
        let mut inner = self.inner.lock();
        if inner.practice == counts {
            return;
        }
        inner.practice = counts;
        let active = inner.active.clone();
        for index in active {
            if let Some(live) = inner.runs[index].live.as_mut() {
                if live.practice_from.is_none() {
                    live.practice_from = counts;
                }
            }
        }
        let due = now.saturating_sub(inner.pinged_at) >= PING_MS;
        if due {
            inner.pinged_at = now;
        }
        drop(inner);
        if due {
            self.ping();
        }
    }

    /// What the cell did between `from` (included) and `to` (excluded).
    pub fn report(&self, now: u64, from: u64, to: u64) -> ProductionReport {
        report(&self.inner.lock(), now, from, to, Some(REPORT_ROWS))
    }

    /// Write one table of the period to `dest` as CSV (UTF-8, readable by spreadsheet
    /// programs). Times are local: `utc_offset_min` is the caller's offset from UTC.
    pub fn export_csv(
        &self,
        now: u64,
        dest: &Path,
        table: ProductionTable,
        from: u64,
        to: u64,
        utc_offset_min: i32,
    ) -> Result<()> {
        let report = report(&self.inner.lock(), now, from, to, None);
        let text = match table {
            ProductionTable::Runs => runs_csv(&report, now, utc_offset_min),
            ProductionTable::Faults => faults_csv(&report, now, utc_offset_min),
            ProductionTable::Parts => parts_csv(&report, utc_offset_min),
        };
        std::fs::write(dest, text)?;
        Ok(())
    }

    /// Start the history over. The journal so far is kept beside as
    /// `.production.old.jsonl` (replacing an older one). Refused while the cell runs.
    pub fn clear(&self, now: u64) -> Result<()> {
        let mut inner = self.inner.lock();
        if !inner.active.is_empty() {
            return Err(Error::new(
                ErrorCode::Busy,
                "Stop the cell before clearing the production history.",
            ));
        }
        inner.file = None;
        if let Some(dir) = &inner.dir {
            let journal = dir.join(JOURNAL_FILE);
            if journal.exists() {
                std::fs::rename(&journal, dir.join(OLD_JOURNAL_FILE))?;
            }
        }
        inner.runs.clear();
        inner.faults.clear();
        inner.parts.clear();
        inner.plugin_commands.clear();
        inner.next_run = 1;
        // A fault still shown by the cell belongs to the history that was cleared.
        inner.opened_at = now;
        drop(inner);
        self.ping();
        Ok(())
    }

    /// The run that `program` belongs to, while it runs.
    pub fn run_of(&self, program: &str) -> Option<u64> {
        let inner = self.inner.lock();
        inner
            .active
            .iter()
            .map(|&i| &inner.runs[i])
            .find(|r| r.programs.iter().any(|p| p == program))
            .map(|r| r.id)
    }

    /// The journal, while it cannot be written, and why.
    pub fn not_saved(&self) -> Option<(PathBuf, String)> {
        let inner = self.inner.lock();
        Some((
            inner.dir.as_ref()?.join(JOURNAL_FILE),
            inner.write_failed.clone()?,
        ))
    }

    /// The project folder, where pictures of failed parts go.
    pub fn dir(&self) -> Option<PathBuf> {
        self.inner.lock().dir.clone()
    }

    /// Write down a part a program of run `part.run` is done with.
    pub fn log_part(&self, part: ProductionPart) {
        self.inner.lock().record(Entry::Part { part }, false);
        self.ping_now();
    }

    /// Write down what a plugin did to the cell (`devices.control`).
    pub fn note_plugin(&self, command: PluginCommand) {
        self.inner.lock().record(Entry::Plugin { command }, true);
        self.ping_now();
    }

    /// The parts written down whose code's text holds `text` (case ignored), newest first.
    pub fn find_parts(&self, text: &str) -> Vec<ProductionPart> {
        let wanted = text.trim().to_lowercase();
        if wanted.is_empty() {
            return Vec::new();
        }
        self.inner
            .lock()
            .parts
            .iter()
            .rev()
            .filter(|p| {
                p.text
                    .as_deref()
                    .is_some_and(|t| t.to_lowercase().contains(&wanted))
            })
            .take(FOUND_PARTS)
            .cloned()
            .collect()
    }

    /// Tell the UI, at most every [`PING_MS`].
    fn ping_now(&self) {
        let now = deltax_contract::now_ms();
        let mut inner = self.inner.lock();
        if now.saturating_sub(inner.pinged_at) < PING_MS {
            return;
        }
        inner.pinged_at = now;
        drop(inner);
        self.ping();
    }

    fn ping(&self) {
        self.bus.emit(CoreEvent::Production {});
        let mut inner = self.inner.lock();
        let failed = inner.write_failed.is_some();
        if std::mem::replace(&mut inner.told_failed, failed) != failed {
            drop(inner);
            self.bus.emit(CoreEvent::Files {});
        }
    }
}

fn journal_needs_line_break(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if file.seek(SeekFrom::End(-1)).is_err() {
        return false;
    }
    let mut last = [0u8; 1];
    file.read_exact(&mut last).is_ok() && last[0] != b'\n'
}

fn code_name(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{code:?}"))
}

fn checked(mut setup: ProductionSetup) -> Result<ProductionSetup> {
    setup.count_var = match setup.count_var {
        Some(var) => {
            let var = var.trim();
            let var = var.strip_prefix('#').unwrap_or(var).trim();
            if var.len() > MAX_VAR_BYTES {
                return Err(Error::invalid(format!(
                    "The count variable's name is longer than {MAX_VAR_BYTES} bytes."
                )));
            }
            if var.chars().any(char::is_whitespace) {
                return Err(Error::invalid(
                    "The count variable's name must not contain blanks.",
                ));
            }
            (!var.is_empty()).then(|| var.to_string())
        }
        None => None,
    };
    if setup.shifts.iter().any(|m| *m >= 24 * 60) {
        return Err(Error::invalid("A shift starts between 00:00 and 23:59."));
    }
    setup.shifts.sort_unstable();
    setup.shifts.dedup();
    if setup.shifts.len() > MAX_SHIFTS {
        return Err(Error::invalid(format!("At most {MAX_SHIFTS} shifts.")));
    }
    Ok(setup)
}

fn report(inner: &Inner, now: u64, from: u64, to: u64, rows: Option<usize>) -> ProductionReport {
    let mut total = ProductionTotal::default();
    let mut products: Vec<ProductionTotal> = Vec::new();
    let mut runs = Vec::new();
    let mut faults = Vec::new();

    fn line<'a>(
        products: &'a mut Vec<ProductionTotal>,
        product: &Option<String>,
        name: &str,
    ) -> &'a mut ProductionTotal {
        let found = products.iter().position(|p| p.product == *product);
        let index = found.unwrap_or_else(|| {
            products.push(ProductionTotal {
                product: product.clone(),
                ..ProductionTotal::default()
            });
            products.len() - 1
        });
        // A renamed product is shown under its latest name.
        products[index].name = name.to_string();
        &mut products[index]
    }

    for run in &inner.runs {
        let end = run.ended_at.unwrap_or(now);
        if run.started_at >= to || end < from {
            continue;
        }
        let run_ms = end.min(to).saturating_sub(run.started_at.max(from));
        let in_range = run
            .counted()
            .then(|| (run.count_before(to, now) - run.count_before(from, now)).max(0.0));
        for sum in [&mut total, line(&mut products, &run.product, &run.name)] {
            sum.runs += 1;
            sum.run_ms += run_ms;
            if let Some(count) = in_range {
                sum.count = Some(sum.count.unwrap_or(0.0) + count);
            }
        }
        runs.push(ProductionRun {
            id: run.id,
            product: run.product.clone(),
            name: run.name.clone(),
            programs: run.programs.clone(),
            door: run.door,
            started_at: run.started_at,
            ended_at: run.ended_at,
            end: run.end,
            ended_by: run.ended_by,
            count: run.count(now),
            count_in_range: in_range,
            message: run.message.clone(),
            parts: run.parts,
            failed: run.failed,
            practice: match &run.live {
                Some(live) => live.practice(inner.practice.as_ref()),
                None => run.practice,
            },
        });
    }
    for fault in &inner.faults {
        if fault.at < from || fault.at >= to {
            continue;
        }
        let down = fault.reset_at.unwrap_or(now).saturating_sub(fault.at);
        total.faults += 1;
        total.fault_ms += down;
        let run = fault
            .run
            .and_then(|id| inner.run_index(id))
            .map(|i| &inner.runs[i]);
        if let Some(sum) =
            run.and_then(|run| products.iter_mut().find(|p| p.product == run.product))
        {
            sum.faults += 1;
            sum.fault_ms += down;
        }
        faults.push(fault.clone());
    }
    runs.reverse();
    faults.reverse();
    let in_period: Vec<&ProductionPart> = inner
        .parts
        .iter()
        .filter(|p| p.at >= from && p.at < to)
        .collect();
    let quality = quality(&in_period);
    let mut parts: Vec<ProductionPart> = in_period.into_iter().rev().cloned().collect();
    let mut plugin_commands: Vec<PluginCommand> = inner
        .plugin_commands
        .iter()
        .rev()
        .filter(|c| c.at >= from && c.at < to)
        .cloned()
        .collect();
    let mut truncated = false;
    if let Some(rows) = rows {
        truncated = runs.len() > rows
            || faults.len() > rows
            || parts.len() > rows
            || plugin_commands.len() > rows;
        runs.truncate(rows);
        faults.truncate(rows);
        parts.truncate(rows);
        plugin_commands.truncate(rows);
    }
    ProductionReport {
        from,
        to,
        total,
        products,
        runs,
        faults,
        truncated,
        quality,
        parts,
        plugin_commands,
    }
}

/// The values of one measurement (job, kind, check), with the last limits written.
type Series = ((String, String, String), Vec<f64>, Option<f64>, Option<f64>);

/// Pass and fail, the reasons, and the spread of each value over `parts` (oldest first).
fn quality(parts: &[&ProductionPart]) -> ProductionQuality {
    let mut out = ProductionQuality {
        parts: parts.len() as u64,
        ..ProductionQuality::default()
    };
    let mut reasons: Vec<RejectReason> = Vec::new();
    // Values by job, kind and check, in the order first seen; the last limits written.
    let mut series: Vec<Series> = Vec::new();
    for part in parts {
        match part.pass {
            Some(true) => out.passed += 1,
            Some(false) => out.failed += 1,
            None => {}
        }
        out.codes += u64::from(part.text.is_some());
        for check in &part.failed {
            match reasons
                .iter_mut()
                .find(|r| r.job == part.job && r.label == part.label && r.check == *check)
            {
                Some(reason) => reason.count += 1,
                None => reasons.push(RejectReason {
                    job: part.job.clone(),
                    label: part.label.clone(),
                    check: check.clone(),
                    count: 1,
                }),
            }
        }
        for value in part.values.iter().filter(|v| v.value.is_finite()) {
            let key = (part.job.clone(), part.label.clone(), value.name.clone());
            match series.iter_mut().find(|s| s.0 == key) {
                Some(line) => {
                    line.1.push(value.value);
                    (line.2, line.3) = (value.min, value.max);
                }
                None => series.push((key, vec![value.value], value.min, value.max)),
            }
        }
    }
    reasons.sort_by_key(|r| std::cmp::Reverse(r.count));
    out.reasons = reasons;
    out.stats = series
        .into_iter()
        .map(|((job, label, check), values, low, high)| {
            let (mean, spread) = mean_spread(&values);
            MeasureStat {
                job,
                label,
                check,
                count: values.len() as u64,
                mean,
                spread,
                min: values.iter().copied().fold(f64::INFINITY, f64::min),
                max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                low,
                high,
                cpk: cpk(mean, spread, low, high),
                recent: values[values.len().saturating_sub(RECENT_VALUES)..].to_vec(),
            }
        })
        .collect();
    out
}

/// The mean and the sample standard deviation.
fn mean_spread(values: &[f64]) -> (f64, f64) {
    let n = values.len() as f64;
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mean = values.iter().sum::<f64>() / n;
    if values.len() < 2 {
        return (mean, 0.0);
    }
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (mean, var.sqrt())
}

/// Cpk: how many three-spreads there are from the mean to the nearer limit.
fn cpk(mean: f64, spread: f64, low: Option<f64>, high: Option<f64>) -> Option<f64> {
    if spread.is_nan() || spread <= 0.0 {
        return None;
    }
    let up = high.map(|h| (h - mean) / (3.0 * spread));
    let down = low.map(|l| (mean - l) / (3.0 * spread));
    match (up, down) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

// ───────────────────────────── CSV ─────────────────────────────

/// Spreadsheet programs read UTF-8 only when the file says so.
const BOM: &str = "\u{feff}";

fn runs_csv(report: &ProductionReport, now: u64, offset: i32) -> String {
    let mut out = String::from(BOM);
    out.push_str(
        "Run,Product,Started,Ended,Run time (s),Count in period,Count,Ended how,Started from,Stopped from,Programs,Message,Practice taken,Practice missed,Practice put down,Practice offset (mm)\r\n",
    );
    // Oldest first, as a log reads.
    for run in report.runs.iter().rev() {
        let end = run.ended_at.unwrap_or(now);
        let practice = run.practice;
        let cells = [
            run.id.to_string(),
            text_cell(&run.name),
            local_time(run.started_at, offset),
            run.ended_at
                .map(|t| local_time(t, offset))
                .unwrap_or_default(),
            seconds(end.saturating_sub(run.started_at)),
            run.count_in_range.map(number).unwrap_or_default(),
            run.count.map(number).unwrap_or_default(),
            match run.end {
                None => "running",
                Some(RunEnd::Finished) => "finished",
                Some(RunEnd::Stopped) => "stopped",
                Some(RunEnd::Halted) => "STOP",
                Some(RunEnd::Failed) => "script error",
                Some(RunEnd::Fault) => "fault",
                Some(RunEnd::Interrupted) => "interrupted",
                Some(RunEnd::Changeover) => "changeover",
            }
            .to_string(),
            door_name(run.door).to_string(),
            run.ended_by.map(door_name).unwrap_or_default().to_string(),
            text_cell(&run.programs.join(" + ")),
            text_cell(run.message.as_deref().unwrap_or_default()),
            practice.map(|p| p.taken.to_string()).unwrap_or_default(),
            practice.map(|p| p.missed.to_string()).unwrap_or_default(),
            practice.map(|p| p.put_down.to_string()).unwrap_or_default(),
            practice
                .and_then(|p| p.offset_mm)
                .map(|mm| format!("{mm:.2}"))
                .unwrap_or_default(),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn faults_csv(report: &ProductionReport, now: u64, offset: i32) -> String {
    let mut out = String::from(BOM);
    out.push_str("Time,Code,Message,Device,Program,Run,Product,Reset,Down time (s)\r\n");
    for fault in report.faults.iter().rev() {
        let product = fault
            .run
            .and_then(|id| report.runs.iter().find(|r| r.id == id))
            .map(|r| r.name.as_str())
            .unwrap_or_default();
        let cells = [
            local_time(fault.at, offset),
            text_cell(&fault.code),
            text_cell(&fault.message),
            text_cell(fault.device.as_deref().unwrap_or_default()),
            text_cell(fault.program.as_deref().unwrap_or_default()),
            fault.run.map(|r| r.to_string()).unwrap_or_default(),
            text_cell(product),
            fault
                .reset_at
                .map(|t| local_time(t, offset))
                .unwrap_or_default(),
            seconds(fault.reset_at.unwrap_or(now).saturating_sub(fault.at)),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn parts_csv(report: &ProductionReport, offset: i32) -> String {
    let mut out = String::from(BOM);
    out.push_str("Time,Run,Job,Kind,Result,Failed checks,Code,Text,X,Y,Values,Picture\r\n");
    for part in report.parts.iter().rev() {
        let values: Vec<String> = part
            .values
            .iter()
            .map(|v| format!("{}={}", v.name, number(v.value)))
            .collect();
        let cells = [
            local_time(part.at, offset),
            part.run.to_string(),
            text_cell(&part.job),
            text_cell(&part.label),
            match part.pass {
                Some(true) => "pass",
                Some(false) => "fail",
                None => "",
            }
            .to_string(),
            text_cell(&part.failed.join("; ")),
            text_cell(part.code.as_deref().unwrap_or_default()),
            text_cell(part.text.as_deref().unwrap_or_default()),
            part.x.map(number).unwrap_or_default(),
            part.y.map(number).unwrap_or_default(),
            text_cell(&values.join("; ")),
            text_cell(part.picture.as_deref().unwrap_or_default()),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn door_name(door: Door) -> &'static str {
    match door {
        Door::Operator => "operator screen",
        Door::App => "workbench",
        Door::Ai => "AI",
        Door::Remote => "remote",
        Door::System => "app",
        Door::Plc => "PLC",
        Door::Button => "button",
        Door::Plugin => "plugin",
    }
}

fn seconds(ms: u64) -> String {
    format!("{}", (ms + 500) / 1000)
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// A text cell: quoted when it must be, and never read as a formula by a spreadsheet.
fn text_cell(text: &str) -> String {
    let guarded = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// `YYYY-MM-DD HH:MM:SS` at `offset` minutes from UTC.
fn local_time(ms: u64, offset: i32) -> String {
    let secs = (ms / 1000) as i64 + i64::from(offset) * 60;
    let days = secs.div_euclid(86_400);
    let of_day = secs.rem_euclid(86_400);
    // Days since 1970-01-01 to a calendar date (Gregorian, proleptic).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;
    const HOUR: u64 = 60 * MIN;
    /// 2026-12-07 00:00:00 UTC.
    const DAY: u64 = 1_796_601_600_000;

    fn store(dir: &Path) -> ProductionStore {
        let store = ProductionStore::new(Bus::new());
        store.open(dir, DAY);
        store
    }

    fn counting(dir: &Path) -> ProductionStore {
        let store = store(dir);
        store
            .set_setup(ProductionSetup {
                count_var: Some("#made".into()),
                shifts: vec![14 * 60, 6 * 60, 22 * 60, 6 * 60],
            })
            .unwrap();
        store
    }

    fn fault(at: u64, program: Option<&str>) -> CellState {
        CellState {
            mode: CellMode::Faulted,
            fault: Some(CellFault {
                code: ErrorCode::Timeout,
                message: "robot0 did not answer".into(),
                device: Some("robot0".into()),
                program: program.map(str::to_string),
                at,
            }),
            ..CellState::default()
        }
    }

    #[test]
    fn the_setup_is_cleaned_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = counting(dir.path());
        let setup = store.setup();
        assert_eq!(setup.count_var.as_deref(), Some("made"));
        assert_eq!(setup.shifts, vec![6 * 60, 14 * 60, 22 * 60]);
        assert!(store
            .set_setup(ProductionSetup {
                count_var: None,
                shifts: vec![24 * 60],
            })
            .is_err());
        assert!(store
            .set_setup(ProductionSetup {
                count_var: Some("two words".into()),
                shifts: vec![],
            })
            .is_err());
        drop(store);
        assert_eq!(self::store(dir.path()).setup(), setup);
    }

    #[test]
    fn a_run_counts_what_the_variable_rises_by() {
        let dir = tempfile::tempdir().unwrap();
        let store = counting(dir.path());
        let run = store.begin_run(
            DAY + HOUR,
            Some(("product-1".into(), "Red caps".into())),
            vec!["pick".into()],
            Door::Operator,
            Some(40.0),
        );
        store.count_changed(DAY + HOUR + 1_000, 41.0);
        store.count_changed(DAY + HOUR + 2_000, 43.0);
        // The program starts over at 0: nothing is added, counting goes on from there.
        store.count_changed(DAY + HOUR + 3_000, 0.0);
        store.count_changed(DAY + HOUR + 4_000, 2.0);
        assert!(store.is_running());
        let live = store.report(DAY + HOUR + 5_000, DAY, DAY + 24 * HOUR);
        assert_eq!(live.total.count, Some(5.0));
        assert_eq!(live.runs[0].end, None);
        assert_eq!(live.total.run_ms, 5_000);

        store.end_run(DAY + HOUR + 10 * MIN, run, RunWorst::Finished, None);
        assert!(!store.is_running());
        let report = store.report(DAY + 2 * HOUR, DAY, DAY + 24 * HOUR);
        assert_eq!(report.total.runs, 1);
        assert_eq!(report.total.count, Some(5.0));
        assert_eq!(report.total.run_ms, 10 * MIN);
        assert_eq!(report.products.len(), 1);
        assert_eq!(report.products[0].name, "Red caps");
        let row = &report.runs[0];
        assert_eq!(row.end, Some(RunEnd::Finished));
        assert_eq!(row.door, Door::Operator);
        assert_eq!(row.count, Some(5.0));
        assert_eq!(row.count_in_range, Some(5.0));
    }

    #[test]
    fn a_run_without_a_count_variable_is_timed_only() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let run = store.begin_run(DAY, None, vec!["main".into()], Door::App, None);
        store.count_changed(DAY + 1_000, 9.0);
        store.end_run(DAY + MIN, run, RunWorst::Finished, None);
        let report = store.report(DAY + HOUR, DAY, DAY + HOUR);
        assert_eq!(report.total.count, None);
        assert_eq!(report.runs[0].count, None);
        assert_eq!(report.total.run_ms, MIN);
        assert_eq!(report.products[0].product, None);
    }

    #[test]
    fn a_run_on_the_simulators_keeps_what_the_practice_world_saw_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let world = |taken, missed, offset_um| WorldCounts {
            taken,
            missed,
            put_down: taken,
            offset_um,
        };
        // A run on a real robot: no practice report.
        let real = store.begin_run(DAY, None, vec!["main".into()], Door::App, None);
        store.end_run(DAY + MIN, real, RunWorst::Finished, None);
        // The world had counted before this run began: only what came after is its own.
        store.practice_changed(DAY + 2 * MIN, Some(world(4, 1, 2_000)));
        let run = store.begin_run(DAY + 3 * MIN, None, vec!["main".into()], Door::App, None);
        store.practice_changed(DAY + 4 * MIN, Some(world(6, 2, 12_000)));
        let live = store.report(DAY + 5 * MIN, DAY, DAY + HOUR).runs[0].practice;
        let tally = PracticeTally {
            taken: 2,
            missed: 1,
            put_down: 2,
            offset_mm: Some(5.0),
        };
        assert_eq!(live, Some(tally));
        store.end_run(DAY + 6 * MIN, run, RunWorst::Stopped, None);
        // The robot goes: what was counted stays with the run.
        store.practice_changed(DAY + 7 * MIN, None);
        let report = store.report(DAY + HOUR, DAY, DAY + HOUR);
        assert_eq!(report.runs[0].practice, Some(tally));
        assert_eq!(report.runs[1].practice, None);
        // Read back from the journal.
        store.close(DAY + HOUR);
        let again = ProductionStore::new(Bus::new());
        again.open(dir.path(), DAY + HOUR);
        let report = again.report(DAY + HOUR, DAY, DAY + HOUR);
        assert_eq!(report.runs[0].practice, Some(tally));
    }

    #[test]
    fn how_a_run_ended_says_who_stopped_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let mut at = DAY;
        let mut run = |stop: Option<(Door, bool)>, worst: RunWorst| {
            at += MIN;
            let id = store.begin_run(at, None, vec!["main".into()], Door::App, None);
            if let Some((door, halt)) = stop {
                store.note_stop(None, door, halt);
            }
            store.end_run(at + 1_000, id, worst, Some("line 3".into()));
        };
        run(None, RunWorst::Finished);
        run(Some((Door::Operator, false)), RunWorst::Stopped);
        run(Some((Door::Ai, true)), RunWorst::Stopped);
        run(None, RunWorst::Stopped);
        run(Some((Door::System, false)), RunWorst::Stopped);
        run(Some((Door::App, true)), RunWorst::Failed);
        // Stop was pressed as the programs reached their end: it finished.
        run(Some((Door::Operator, false)), RunWorst::Finished);
        let report = store.report(DAY + HOUR, DAY, DAY + HOUR);
        let ends: Vec<_> = report
            .runs
            .iter()
            .rev()
            .map(|r| (r.end.unwrap(), r.ended_by))
            .collect();
        assert_eq!(
            ends,
            vec![
                (RunEnd::Finished, None),
                (RunEnd::Stopped, Some(Door::Operator)),
                (RunEnd::Halted, Some(Door::Ai)),
                (RunEnd::Stopped, None),
                (RunEnd::Interrupted, None),
                (RunEnd::Failed, None),
                (RunEnd::Finished, None),
            ]
        );
        assert_eq!(report.runs[1].message.as_deref(), Some("line 3"));
        assert_eq!(report.runs[0].message, None);
    }

    #[test]
    fn note_stop_marks_only_the_runs_with_those_programs() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let a = store.begin_run(DAY, None, vec!["a".into()], Door::App, None);
        let b = store.begin_run(DAY + 1, None, vec!["b".into()], Door::App, None);
        store.note_stop(Some(&["b".to_string()]), Door::Operator, false);
        store.end_run(DAY + 10, a, RunWorst::Stopped, None);
        store.end_run(DAY + 10, b, RunWorst::Stopped, None);
        let report = store.report(DAY + 20, DAY, DAY + HOUR);
        assert_eq!(report.runs[1].ended_by, None);
        assert_eq!(report.runs[0].ended_by, Some(Door::Operator));
    }

    #[test]
    fn a_fault_is_kept_once_and_ends_the_run_as_a_fault() {
        let dir = tempfile::tempdir().unwrap();
        let store = counting(dir.path());
        let run = store.begin_run(
            DAY + MIN,
            Some(("product-1".into(), "Red caps".into())),
            vec!["pick".into()],
            Door::Operator,
            None,
        );
        // A fault of the project that was open before is not this project's.
        store.cell_changed(DAY, &fault(DAY - 5, None));
        store.cell_changed(DAY + 2 * MIN, &fault(DAY + 2 * MIN, Some("pick")));
        // The cell tells its state again (mode, running list): the same fault.
        store.cell_changed(DAY + 2 * MIN + 5, &fault(DAY + 2 * MIN, Some("pick")));
        store.end_run(DAY + 2 * MIN + 10, run, RunWorst::Stopped, None);
        let open = store.report(DAY + 3 * MIN, DAY, DAY + HOUR);
        assert_eq!(open.faults.len(), 1);
        assert_eq!(open.faults[0].reset_at, None);
        assert_eq!(open.faults[0].run, Some(run));
        assert_eq!(open.faults[0].code, "timeout");
        assert_eq!(open.total.fault_ms, MIN);
        assert_eq!(open.runs[0].end, Some(RunEnd::Fault));
        assert_eq!(
            open.runs[0].message.as_deref(),
            Some("robot0 did not answer")
        );

        store.cell_changed(DAY + 5 * MIN, &CellState::default());
        store.cell_changed(DAY + 6 * MIN, &CellState::default());
        let report = store.report(DAY + 30 * MIN, DAY, DAY + HOUR);
        assert_eq!(report.faults[0].reset_at, Some(DAY + 5 * MIN));
        assert_eq!(report.total.faults, 1);
        assert_eq!(report.total.fault_ms, 3 * MIN);
        assert_eq!(report.products[0].faults, 1);
    }

    #[test]
    fn everything_is_still_there_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let before = {
            let store = counting(dir.path());
            for (n, name) in ["Red caps", "Blue caps"].into_iter().enumerate() {
                let start = DAY + n as u64 * HOUR;
                let run = store.begin_run(
                    start,
                    Some((format!("product-{}", n + 1), name.into())),
                    vec!["pick".into()],
                    Door::Operator,
                    Some(0.0),
                );
                store.count_changed(start + MIN, 10.0 * (n + 1) as f64);
                if n == 1 {
                    store.cell_changed(start + 2 * MIN, &fault(start + 2 * MIN, Some("pick")));
                }
                store.end_run(start + 3 * MIN, run, RunWorst::Stopped, None);
            }
            store.cell_changed(DAY + 2 * HOUR, &CellState::default());
            store.close(DAY + 3 * HOUR);
            store.report(DAY + 4 * HOUR, DAY, DAY + 24 * HOUR)
        };
        assert_eq!(before.total.runs, 2);
        assert_eq!(before.total.count, Some(30.0));
        assert_eq!(before.total.faults, 1);
        let after = store(dir.path()).report(DAY + 4 * HOUR, DAY, DAY + 24 * HOUR);
        assert_eq!(after, before);
        // Ids go on after a restart.
        let again = store(dir.path());
        assert_eq!(
            again.begin_run(DAY + 5 * HOUR, None, vec!["pick".into()], Door::App, None),
            3
        );
    }

    #[test]
    fn a_crash_closes_the_run_and_the_fault_at_the_last_moment_known() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = counting(dir.path());
            store.begin_run(DAY, None, vec!["pick".into()], Door::App, Some(0.0));
            store.count_changed(DAY + 30_000, 4.0);
            // Past the checkpoint time: the count reaches the file.
            store.count_changed(DAY + 2 * MIN, 9.0);
            store.count_changed(DAY + 2 * MIN + 1_000, 11.0);
            store.cell_changed(DAY + 3 * MIN, &fault(DAY + 3 * MIN, None));
            // No close: the app died here. A torn line is what a power cut leaves.
            let mut file = OpenOptions::new()
                .append(true)
                .open(dir.path().join(JOURNAL_FILE))
                .unwrap();
            file.write_all(b"{\"kind\":\"runEnded\",\"at\":17").unwrap();
        }
        let store = store(dir.path());
        assert!(!store.is_running());
        let report = store.report(DAY + HOUR, DAY, DAY + 24 * HOUR);
        let run = &report.runs[0];
        assert_eq!(run.end, Some(RunEnd::Interrupted));
        assert_eq!(run.ended_at, Some(DAY + 3 * MIN));
        // What was counted after the last checkpoint is lost, the rest is not.
        assert_eq!(run.count, Some(9.0));
        assert_eq!(report.faults[0].reset_at, Some(DAY + 3 * MIN));
        // The next entry starts on its own line.
        let next = store.begin_run(DAY + 2 * HOUR, None, vec!["pick".into()], Door::App, None);
        store.end_run(DAY + 2 * HOUR + MIN, next, RunWorst::Finished, None);
        drop(store);
        let reopened = self::store(dir.path()).report(DAY + 3 * HOUR, DAY, DAY + 24 * HOUR);
        assert_eq!(reopened.total.runs, 2);
        assert_eq!(reopened.runs[0].end, Some(RunEnd::Finished));
    }

    #[test]
    fn a_long_run_is_split_between_two_periods() {
        let dir = tempfile::tempdir().unwrap();
        let store = counting(dir.path());
        let run = store.begin_run(DAY, None, vec!["pick".into()], Door::App, Some(0.0));
        // One part a minute for three hours.
        for minute in 1..=180u64 {
            store.count_changed(DAY + minute * MIN, minute as f64);
        }
        store.end_run(DAY + 3 * HOUR, run, RunWorst::Stopped, None);
        let first = store.report(DAY + 4 * HOUR, DAY, DAY + 2 * HOUR);
        let second = store.report(DAY + 4 * HOUR, DAY + 2 * HOUR, DAY + 4 * HOUR);
        assert_eq!(first.total.run_ms, 2 * HOUR);
        assert_eq!(second.total.run_ms, HOUR);
        assert_eq!(first.total.count, Some(119.0));
        assert_eq!(second.total.count, Some(61.0));
        assert_eq!(first.runs[0].count, Some(180.0));
        assert_eq!(second.runs[0].count_in_range, Some(61.0));
        // A period before or after it does not see it.
        assert_eq!(store.report(DAY + 4 * HOUR, DAY - HOUR, DAY).total.runs, 0);
        assert_eq!(
            store
                .report(DAY + 5 * HOUR, DAY + 3 * HOUR + 1, DAY + 5 * HOUR)
                .total
                .runs,
            0
        );
    }

    #[test]
    fn the_export_has_the_numbers_of_the_report() {
        let dir = tempfile::tempdir().unwrap();
        let store = counting(dir.path());
        let first = store.begin_run(
            DAY + 8 * HOUR,
            Some(("product-1".into(), "Caps, red".into())),
            vec!["pick".into(), "belt".into()],
            Door::Operator,
            Some(0.0),
        );
        store.count_changed(DAY + 8 * HOUR + MIN, 120.0);
        store.note_stop(None, Door::Operator, false);
        store.end_run(DAY + 9 * HOUR, first, RunWorst::Stopped, None);
        let second = store.begin_run(
            DAY + 10 * HOUR,
            Some(("product-2".into(), "=Blue".into())),
            vec!["pick".into()],
            Door::App,
            Some(120.0),
        );
        store.count_changed(DAY + 10 * HOUR + MIN, 150.5);
        store.cell_changed(
            DAY + 10 * HOUR + 2 * MIN,
            &fault(DAY + 10 * HOUR + 2 * MIN, Some("pick")),
        );
        store.end_run(DAY + 10 * HOUR + 2 * MIN, second, RunWorst::Fault, None);
        store.cell_changed(DAY + 10 * HOUR + 12 * MIN, &CellState::default());

        let now = DAY + 12 * HOUR;
        let runs = dir.path().join("runs.csv");
        store
            .export_csv(
                now,
                &runs,
                ProductionTable::Runs,
                DAY,
                DAY + 24 * HOUR,
                7 * 60,
            )
            .unwrap();
        let text = std::fs::read_to_string(&runs).unwrap();
        let lines: Vec<&str> = text.trim_start_matches(BOM).lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[1],
            "1,\"Caps, red\",2026-12-07 15:00:00,2026-12-07 16:00:00,3600,120,120,stopped,operator screen,operator screen,pick + belt,,,,,"
        );
        assert_eq!(
            lines[2],
            "2,'=Blue,2026-12-07 17:00:00,2026-12-07 17:02:00,120,30.5,30.5,fault,workbench,,pick,robot0 did not answer,,,,"
        );

        let faults = dir.path().join("faults.csv");
        store
            .export_csv(
                now,
                &faults,
                ProductionTable::Faults,
                DAY,
                DAY + 24 * HOUR,
                0,
            )
            .unwrap();
        let text = std::fs::read_to_string(&faults).unwrap();
        let lines: Vec<&str> = text.trim_start_matches(BOM).lines().collect();
        assert_eq!(
            lines[1],
            "2026-12-07 10:02:00,timeout,robot0 did not answer,robot0,pick,2,'=Blue,2026-12-07 10:12:00,600"
        );
    }

    #[test]
    fn clearing_starts_over_and_keeps_the_old_journal() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let run = store.begin_run(DAY, None, vec!["main".into()], Door::App, None);
        assert_eq!(store.clear(DAY + 1).unwrap_err().code, ErrorCode::Busy);
        store.end_run(DAY + MIN, run, RunWorst::Finished, None);
        store.cell_changed(DAY + 2 * MIN, &fault(DAY + 2 * MIN, None));
        store.clear(DAY + 3 * MIN).unwrap();
        // The cell still shows the old fault: it is not written again.
        store.cell_changed(DAY + 4 * MIN, &fault(DAY + 2 * MIN, None));
        let report = store.report(DAY + HOUR, 0, u64::MAX);
        assert_eq!((report.total.runs, report.total.faults), (0, 0));
        assert!(dir.path().join(OLD_JOURNAL_FILE).exists());
        assert!(!dir.path().join(JOURNAL_FILE).exists());
    }

    #[test]
    fn dates_are_right_across_years_and_offsets() {
        assert_eq!(local_time(0, 0), "1970-01-01 00:00:00");
        assert_eq!(local_time(DAY, 0), "2026-12-07 00:00:00");
        assert_eq!(local_time(DAY, -8 * 60), "2026-12-06 16:00:00");
        // 2024-02-29 23:59:59 UTC, then one second later in UTC+7.
        assert_eq!(local_time(1_709_251_199_000, 0), "2024-02-29 23:59:59");
        assert_eq!(local_time(1_709_251_200_000, 7 * 60), "2024-03-01 07:00:00");
        assert_eq!(local_time(1_767_225_599_000, 0), "2025-12-31 23:59:59");
    }
}
