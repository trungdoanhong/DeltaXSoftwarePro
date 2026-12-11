//! The link of a Modbus device, as lines: the app defines signals and writes them by name;
//! the link reads them all the time and says when one changed. The language is
//! `deltax_contract::signal_lines`.
//!
//! One thread per link does everything in turn: an app line, or the next round of reads.
//! Modbus is one request and one answer at a time, so nothing else is needed.

use super::codec::{Fault, Request, Response, MAX_READ_BITS, MAX_READ_WORDS};
use super::wire::{Wire, WireError};
use async_trait::async_trait;
use deltax_contract::signal_lines::{
    area_name, parse_command, value_line, SignalCommand, ACK, ERROR_PREFIX, MAX_SIGNALS,
};
use deltax_contract::{
    now_ms, Error, ErrorCode, LineSink, LinkEvent, OpenLink, Result, SignalArea, SignalData,
    SignalDef,
};
use parking_lot::Mutex;
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// Lines waiting for the owner of the link.
const EVENT_QUEUE: usize = 1024;
/// Rounds of reads in a row that may get no answer before the link is given up.
const MAX_SILENT_ROUNDS: u32 = 3;
/// Upper bound for `close()` to wait for the port or socket to be released.
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// Signals this far apart are still read with one request (bits, registers).
const BIT_GAP: u16 = 64;
const WORD_GAP: u16 = 16;

enum Job {
    Line(String),
    Close,
}

struct GatewaySink {
    jobs: Mutex<Option<std_mpsc::Sender<Job>>>,
    released: watch::Receiver<bool>,
    description: String,
}

impl GatewaySink {
    fn closed(&self) -> Error {
        Error::new(
            ErrorCode::Disconnected,
            format!("{} is closed", self.description),
        )
    }
}

#[async_trait]
impl LineSink for GatewaySink {
    async fn send_line(&self, line: &str) -> Result<()> {
        let jobs = self.jobs.lock().clone().ok_or_else(|| self.closed())?;
        jobs.send(Job::Line(line.to_string()))
            .map_err(|_| self.closed())
    }

    async fn close(&self) {
        if let Some(jobs) = self.jobs.lock().take() {
            let _ = jobs.send(Job::Close);
        }
        let mut released = self.released.clone();
        let _ = tokio::time::timeout(CLOSE_WAIT, released.wait_for(|done| *done)).await;
    }
}

impl Drop for GatewaySink {
    fn drop(&mut self) {
        if let Some(jobs) = self.jobs.lock().take() {
            let _ = jobs.send(Job::Close);
        }
    }
}

/// Start the link over `wire`. Must be called inside a tokio runtime.
pub(crate) fn open(wire: Box<dyn Wire>, description: String) -> OpenLink {
    let (events, rx) = mpsc::channel(EVENT_QUEUE);
    let (jobs, queued) = std_mpsc::channel();
    let (release, released) = watch::channel(false);
    let name = description.clone();
    std::thread::Builder::new()
        .name("modbus-link".into())
        .spawn(move || {
            let mut gateway = Gateway {
                wire,
                signals: Vec::new(),
                plan: Vec::new(),
                poll: None,
                low_word_first: false,
                silent_rounds: 0,
                events,
                name,
            };
            let reason = gateway.run(queued);
            // The port or socket is released before anybody is told.
            let events = gateway.events.clone();
            drop(gateway);
            let _ = events.blocking_send(LinkEvent::Closed { reason });
            release.send_replace(true);
        })
        .expect("a thread for the Modbus link");
    OpenLink {
        tx: Arc::new(GatewaySink {
            jobs: Mutex::new(Some(jobs)),
            released,
            description: description.clone(),
        }),
        rx,
        description,
        simulated: None,
    }
}

struct Signal {
    def: SignalDef,
    scale: f64,
    /// What the app was told last.
    last: Option<f64>,
}

/// One read request of a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    area: SignalArea,
    address: u16,
    count: u16,
}

impl Block {
    fn request(&self) -> Request {
        let (address, count) = (self.address, self.count);
        match self.area {
            SignalArea::Coil => Request::ReadCoils { address, count },
            SignalArea::DiscreteInput => Request::ReadDiscreteInputs { address, count },
            SignalArea::HoldingRegister => Request::ReadHoldingRegisters { address, count },
            SignalArea::InputRegister => Request::ReadInputRegisters { address, count },
        }
    }

    fn describe(&self) -> String {
        let last = self.address as u32 + self.count as u32 - 1;
        if self.count == 1 {
            format!("{} {}", area_name(self.area), self.address)
        } else {
            format!("{}s {}–{last}", area_name(self.area), self.address)
        }
    }
}

/// The fewest requests that read every signal: neighbours of one area share a request.
fn plan(signals: &[SignalDef]) -> Vec<Block> {
    let mut blocks = Vec::new();
    for area in [
        SignalArea::Coil,
        SignalArea::DiscreteInput,
        SignalArea::HoldingRegister,
        SignalArea::InputRegister,
    ] {
        let (gap, most) = if area.is_bit() {
            (BIT_GAP, MAX_READ_BITS)
        } else {
            (WORD_GAP, MAX_READ_WORDS)
        };
        let mut spans: Vec<(u32, u32)> = signals
            .iter()
            .filter(|s| s.area == area)
            .map(|s| (s.address as u32, s.address as u32 + s.data.words() as u32))
            .collect();
        spans.sort_unstable();
        let mut current: Option<(u32, u32)> = None;
        for (from, to) in spans {
            current = match current {
                Some((start, end)) if from <= end + gap as u32 && to - start <= most as u32 => {
                    Some((start, end.max(to)))
                }
                Some((start, end)) => {
                    blocks.push(Block {
                        area,
                        address: start as u16,
                        count: (end - start) as u16,
                    });
                    Some((from, to))
                }
                None => Some((from, to)),
            };
        }
        if let Some((start, end)) = current {
            blocks.push(Block {
                area,
                address: start as u16,
                count: (end - start) as u16,
            });
        }
    }
    blocks
}

/// The value of a register signal from its words, before the scale.
fn from_words(data: SignalData, words: &[u16], low_word_first: bool) -> Option<f64> {
    let double = |words: &[u16]| -> u32 {
        let (high, low) = if low_word_first {
            (words[1], words[0])
        } else {
            (words[0], words[1])
        };
        (high as u32) << 16 | low as u32
    };
    Some(match data {
        SignalData::Bit | SignalData::U16 => words[0] as f64,
        SignalData::I16 => words[0] as i16 as f64,
        SignalData::U32 => double(words) as f64,
        SignalData::I32 => double(words) as i32 as f64,
        SignalData::F32 => {
            let value = f32::from_bits(double(words));
            if !value.is_finite() {
                return None;
            }
            // The shortest decimal that is this f32, not its long f64 neighbour.
            value.to_string().parse::<f64>().ok()?
        }
    })
}

/// The words that write `raw` (the value before the scale) to a register signal.
fn to_words(
    data: SignalData,
    raw: f64,
    low_word_first: bool,
) -> std::result::Result<Vec<u16>, String> {
    let whole = |low: f64, high: f64, kind: &str| -> std::result::Result<f64, String> {
        let rounded = raw.round();
        if rounded < low || rounded > high {
            Err(format!("{raw} does not fit ({kind}: {low} to {high})"))
        } else {
            Ok(rounded)
        }
    };
    let double = |bits: u32| -> Vec<u16> {
        let (high, low) = ((bits >> 16) as u16, bits as u16);
        if low_word_first {
            vec![low, high]
        } else {
            vec![high, low]
        }
    };
    Ok(match data {
        SignalData::Bit | SignalData::U16 => vec![whole(0.0, 65535.0, "0 to 65535")? as u16],
        SignalData::I16 => vec![whole(-32768.0, 32767.0, "16 bits with a sign")? as i16 as u16],
        SignalData::U32 => double(whole(0.0, u32::MAX as f64, "32 bits")? as u32),
        SignalData::I32 => {
            double(whole(i32::MIN as f64, i32::MAX as f64, "32 bits with a sign")? as i32 as u32)
        }
        SignalData::F32 => {
            let value = raw as f32;
            if !value.is_finite() {
                return Err(format!("{raw} does not fit a 32-bit number"));
            }
            double(value.to_bits())
        }
    })
}

/// Take the rounding dust off a scaled value (0.1 × 123 is not 12.3 in binary).
fn tidy(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

struct Gateway {
    wire: Box<dyn Wire>,
    signals: Vec<Signal>,
    plan: Vec<Block>,
    poll: Option<Duration>,
    low_word_first: bool,
    silent_rounds: u32,
    events: mpsc::Sender<LinkEvent>,
    name: String,
}

/// Why the thread ends: the owner went away, or the device did.
enum Stop {
    Closed,
    Lost(Error),
}

impl Gateway {
    /// Runs until the link is closed (`None`) or lost (`Some`).
    fn run(&mut self, jobs: std_mpsc::Receiver<Job>) -> Option<Error> {
        let mut next_round: Option<Instant> = None;
        loop {
            let job = match next_round {
                Some(at) => match jobs.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(job) => Some(job),
                    Err(std_mpsc::RecvTimeoutError::Timeout) => None,
                    Err(std_mpsc::RecvTimeoutError::Disconnected) => return None,
                },
                None => match jobs.recv() {
                    Ok(job) => Some(job),
                    Err(_) => return None,
                },
            };
            let outcome = match job {
                Some(Job::Close) => return None,
                Some(Job::Line(line)) => self.line(&line),
                None => self.round().map(|_| ()),
            };
            match outcome {
                Ok(()) => {}
                Err(Stop::Closed) => return None,
                Err(Stop::Lost(error)) => return Some(error),
            }
            // A line may have started or changed the reading; a round sets the next one.
            next_round = match (self.poll, next_round) {
                (None, _) => None,
                (Some(period), Some(at)) if at > Instant::now() => {
                    Some(at.min(Instant::now() + period))
                }
                (Some(period), _) => Some(Instant::now() + period),
            };
        }
    }

    fn say(&self, text: String) -> std::result::Result<(), Stop> {
        self.events
            .blocking_send(LinkEvent::Line { text, at: now_ms() })
            .map_err(|_| Stop::Closed)
    }

    fn ack(&self) -> std::result::Result<(), Stop> {
        self.say(ACK.to_string())
    }

    fn refuse(&self, why: impl std::fmt::Display) -> std::result::Result<(), Stop> {
        self.say(format!("{ERROR_PREFIX} {why}"))
    }

    fn lost(&self, detail: impl std::fmt::Display) -> Stop {
        Stop::Lost(Error::new(
            ErrorCode::Disconnected,
            format!("{}: {detail}", self.name),
        ))
    }

    /// One line from the app, answered with `Ok` or `Error: …`.
    fn line(&mut self, line: &str) -> std::result::Result<(), Stop> {
        let command = match parse_command(line) {
            Ok(command) => command,
            Err(why) => return self.refuse(why),
        };
        match command {
            SignalCommand::Define(def) => {
                if self.find(&def.name).is_some() {
                    return self.refuse(format!("there is a signal {} already", def.name));
                }
                if self.signals.len() >= MAX_SIGNALS {
                    return self.refuse(format!("a device has at most {MAX_SIGNALS} signals"));
                }
                self.signals.push(Signal {
                    scale: def.scale.unwrap_or(1.0),
                    def,
                    last: None,
                });
                // Read from the next round on, when the reading runs already.
                if self.poll.is_some() {
                    self.replan();
                }
                self.ack()
            }
            SignalCommand::Poll { ms, low_word_first } => {
                self.low_word_first = low_word_first;
                self.replan();
                // The first round is part of the answer: a table the device does not have,
                // or a device that is not there, fails here and not later.
                for signal in &mut self.signals {
                    signal.last = None;
                }
                match self.read_all() {
                    Ok(()) => {
                        self.poll = Some(Duration::from_millis(ms as u64));
                        self.silent_rounds = 0;
                        self.ack()
                    }
                    Err(Problem::Told(why)) => self.refuse(why),
                    Err(Problem::Stop(stop)) => Err(stop),
                }
            }
            SignalCommand::Write { name, value } => match self.write(&name, value) {
                Ok(()) => self.ack(),
                Err(Problem::Told(why)) => self.refuse(why),
                Err(Problem::Stop(stop)) => Err(stop),
            },
            SignalCommand::Read { name } => {
                let Some(index) = self.find(&name) else {
                    return self.refuse(format!("there is no signal {name}"));
                };
                let def = self.signals[index].def.clone();
                let block = Block {
                    area: def.area,
                    address: def.address,
                    count: def.data.words(),
                };
                self.signals[index].last = None;
                match self.read_block(&block) {
                    Ok(()) => self.ack(),
                    Err(Problem::Told(why)) => self.refuse(why),
                    Err(Problem::Stop(stop)) => Err(stop),
                }
            }
        }
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.signals
            .iter()
            .position(|s| s.def.name.eq_ignore_ascii_case(name))
    }

    fn replan(&mut self) {
        let defs: Vec<SignalDef> = self.signals.iter().map(|s| s.def.clone()).collect();
        self.plan = plan(&defs);
    }

    /// One round of reads on the timer. A device that stays silent for
    /// [`MAX_SILENT_ROUNDS`] rounds, or that refuses what it answered before, is lost.
    fn round(&mut self) -> std::result::Result<(), Stop> {
        match self.read_all() {
            Ok(()) => {
                self.silent_rounds = 0;
                Ok(())
            }
            Err(Problem::Stop(stop)) => Err(stop),
            Err(Problem::Told(why)) => {
                self.silent_rounds += 1;
                if self.silent_rounds >= MAX_SILENT_ROUNDS {
                    Err(self.lost(why))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn read_all(&mut self) -> std::result::Result<(), Problem> {
        for block in self.plan.clone() {
            self.read_block(&block)?;
        }
        Ok(())
    }

    /// Read one block and tell the app every signal in it that changed.
    fn read_block(&mut self, block: &Block) -> std::result::Result<(), Problem> {
        let response = self.transact(&block.request(), &format!("reading {}", block.describe()))?;
        let low_word_first = self.low_word_first;
        let mut reports = Vec::new();
        for signal in &mut self.signals {
            let def = &signal.def;
            let words = def.data.words();
            if def.area != block.area
                || def.address < block.address
                || def.address as u32 + words as u32 > block.address as u32 + block.count as u32
            {
                continue;
            }
            let at = (def.address - block.address) as usize;
            let raw = match &response {
                Response::Bits(bits) => bits.get(at).map(|bit| if *bit { 1.0 } else { 0.0 }),
                Response::Words(all) => all
                    .get(at..at + words as usize)
                    .and_then(|part| from_words(def.data, part, low_word_first)),
                Response::Written => None,
            };
            let Some(raw) = raw else { continue };
            let value = if signal.scale == 1.0 {
                raw
            } else {
                tidy(raw * signal.scale)
            };
            if signal.last != Some(value) {
                signal.last = Some(value);
                reports.push(value_line(&def.name, value));
            }
        }
        for report in reports {
            self.say(report).map_err(Problem::Stop)?;
        }
        Ok(())
    }

    fn write(&mut self, name: &str, value: f64) -> std::result::Result<(), Problem> {
        let Some(index) = self.find(name) else {
            return Err(Problem::Told(format!("there is no signal {name}")));
        };
        let (def, scale) = (self.signals[index].def.clone(), self.signals[index].scale);
        if !def.area.writable() {
            return Err(Problem::Told(format!(
                "{} is read only (a{} {})",
                def.name,
                if def.area == SignalArea::InputRegister {
                    "n"
                } else {
                    ""
                },
                area_name(def.area)
            )));
        }
        let (request, written) = if def.area == SignalArea::Coil {
            let on = value != 0.0;
            (
                Request::WriteCoil {
                    address: def.address,
                    on,
                },
                if on { 1.0 } else { 0.0 },
            )
        } else {
            let words = to_words(def.data, value / scale, self.low_word_first)
                .map_err(|why| Problem::Told(format!("{}: {why}", def.name)))?;
            let raw = from_words(def.data, &words, self.low_word_first).unwrap_or(value);
            let written = if scale == 1.0 { raw } else { tidy(raw * scale) };
            let request = match words.as_slice() {
                [single] => Request::WriteRegister {
                    address: def.address,
                    value: *single,
                },
                _ => Request::WriteRegisters {
                    address: def.address,
                    values: words,
                },
            };
            (request, written)
        };
        self.transact(&request, &format!("writing {}", def.name))?;
        // The app hears the new value now, not at the next round.
        if self.signals[index].last != Some(written) {
            self.signals[index].last = Some(written);
            self.say(value_line(&def.name, written))
                .map_err(Problem::Stop)?;
        }
        Ok(())
    }

    fn transact(
        &mut self,
        request: &Request,
        doing: &str,
    ) -> std::result::Result<Response, Problem> {
        match self.wire.transact(request) {
            Ok(response) => Ok(response),
            Err(WireError::Fault(Fault::Exception(exception))) => {
                Err(Problem::Told(format!("{doing}: {exception}")))
            }
            Err(WireError::Fault(fault)) => Err(Problem::Told(format!("{doing}: {fault}"))),
            Err(WireError::Timeout) => Err(Problem::Told(format!(
                "{doing}: the device did not answer (check its address or unit number, the wiring and the serial settings)"
            ))),
            Err(WireError::Lost(detail)) => Err(Problem::Stop(self.lost(detail))),
        }
    }
}

/// A request that did not work: the app is told and the link goes on, or the link ends.
enum Problem {
    Told(String),
    Stop(Stop),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str, area: SignalArea, address: u16, data: SignalData) -> SignalDef {
        SignalDef {
            name: name.into(),
            area,
            address,
            data,
            scale: None,
        }
    }

    #[test]
    fn neighbours_share_a_request() {
        let blocks = plan(&[
            def("a", SignalArea::Coil, 0, SignalData::Bit),
            def("b", SignalArea::Coil, 7, SignalData::Bit),
            def("far", SignalArea::Coil, 500, SignalData::Bit),
            def("w", SignalArea::HoldingRegister, 10, SignalData::U32),
            def("x", SignalArea::HoldingRegister, 12, SignalData::U16),
            def("y", SignalArea::HoldingRegister, 300, SignalData::F32),
            def("i", SignalArea::InputRegister, 65534, SignalData::I32),
        ]);
        assert_eq!(
            blocks,
            [
                Block {
                    area: SignalArea::Coil,
                    address: 0,
                    count: 8
                },
                Block {
                    area: SignalArea::Coil,
                    address: 500,
                    count: 1
                },
                Block {
                    area: SignalArea::HoldingRegister,
                    address: 10,
                    count: 3
                },
                Block {
                    area: SignalArea::HoldingRegister,
                    address: 300,
                    count: 2
                },
                Block {
                    area: SignalArea::InputRegister,
                    address: 65534,
                    count: 2
                },
            ]
        );
        assert_eq!(blocks[0].describe(), "coils 0–7");
        assert_eq!(blocks[1].describe(), "coil 500");
    }

    #[test]
    fn a_request_never_asks_for_more_than_the_protocol_allows() {
        let many: Vec<SignalDef> = (0..200)
            .map(|i| {
                def(
                    &format!("r{i}"),
                    SignalArea::InputRegister,
                    i,
                    SignalData::U16,
                )
            })
            .collect();
        let blocks = plan(&many);
        assert!(blocks.iter().all(|b| b.count <= MAX_READ_WORDS));
        assert_eq!(blocks.iter().map(|b| b.count as u32).sum::<u32>(), 200);
    }

    #[test]
    fn values_are_read_and_written_in_the_order_of_the_device() {
        assert_eq!(from_words(SignalData::I16, &[0xFFFE], false), Some(-2.0));
        assert_eq!(
            from_words(SignalData::U32, &[0x0001, 0x0002], false),
            Some(65538.0)
        );
        assert_eq!(
            from_words(SignalData::U32, &[0x0001, 0x0002], true),
            Some(131073.0)
        );
        assert_eq!(
            from_words(SignalData::I32, &[0xFFFF, 0xFFFF], false),
            Some(-1.0)
        );
        // 12.5 as IEEE 754 is 0x41480000.
        assert_eq!(
            from_words(SignalData::F32, &[0x4148, 0x0000], false),
            Some(12.5)
        );
        assert_eq!(
            from_words(SignalData::F32, &[0x0000, 0x4148], true),
            Some(12.5)
        );
        // 0.1 as an f32 reads as 0.1, not 0.10000000149…
        assert_eq!(
            from_words(SignalData::F32, &[0x3DCC, 0xCCCD], false),
            Some(0.1)
        );
        assert_eq!(from_words(SignalData::F32, &[0x7FC0, 0x0000], false), None);

        assert_eq!(to_words(SignalData::I16, -2.0, false), Ok(vec![0xFFFE]));
        assert_eq!(to_words(SignalData::U32, 65538.0, false), Ok(vec![1, 2]));
        assert_eq!(to_words(SignalData::U32, 65538.0, true), Ok(vec![2, 1]));
        assert_eq!(to_words(SignalData::F32, 12.5, false), Ok(vec![0x4148, 0]));
        assert_eq!(to_words(SignalData::U16, 12.4, false), Ok(vec![12]));
        assert!(to_words(SignalData::U16, 65536.0, false).is_err());
        assert!(to_words(SignalData::U16, -1.0, false).is_err());
        assert!(to_words(SignalData::I16, 40000.0, false).is_err());
        assert_eq!(tidy(123.0 * 0.1), 12.3);
    }
}
