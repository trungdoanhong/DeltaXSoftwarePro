//! A register bank in memory: the PLC of the tests, and the simulated I/O module of the
//! app (`LinkConfig::Simulated { model: "modbus-io" }`).

use super::codec::Exception;
use super::server::{Bank, BankResult};
use parking_lot::Mutex;
use std::time::Instant;

/// The input register of the simulated module that counts seconds since it was made.
pub const SECONDS_REGISTER: u16 = 100;

struct Tables {
    coils: Vec<bool>,
    discrete: Vec<bool>,
    holding: Vec<u16>,
    input: Vec<u16>,
}

/// `size` coils, discrete inputs, holding registers and input registers, from address 0.
/// Anything outside is refused with exception 2, as a real device does.
pub struct MemoryBank {
    tables: Mutex<Tables>,
    /// Outputs are wired back to the inputs: coil n sets discrete input n, holding register
    /// n sets input register n, and input register [`SECONDS_REGISTER`] counts seconds.
    loopback: bool,
    born: Instant,
}

impl MemoryBank {
    pub fn new(size: usize) -> Self {
        Self::make(size, false)
    }

    /// The simulated I/O module: what is written to an output is read back on the input of
    /// the same number.
    pub fn loopback(size: usize) -> Self {
        Self::make(size, true)
    }

    fn make(size: usize, loopback: bool) -> Self {
        Self {
            tables: Mutex::new(Tables {
                coils: vec![false; size],
                discrete: vec![false; size],
                holding: vec![0; size],
                input: vec![0; size],
            }),
            loopback,
            born: Instant::now(),
        }
    }

    pub fn coil(&self, address: u16) -> bool {
        self.tables.lock().coils[address as usize]
    }

    pub fn set_coil(&self, address: u16, on: bool) {
        self.tables.lock().coils[address as usize] = on;
    }

    pub fn set_discrete(&self, address: u16, on: bool) {
        self.tables.lock().discrete[address as usize] = on;
    }

    pub fn holding(&self, address: u16) -> u16 {
        self.tables.lock().holding[address as usize]
    }

    pub fn set_holding(&self, address: u16, value: u16) {
        self.tables.lock().holding[address as usize] = value;
    }

    pub fn set_input(&self, address: u16, value: u16) {
        self.tables.lock().input[address as usize] = value;
    }
}

fn span<T: Clone>(table: &[T], address: u16, count: usize) -> BankResult<Vec<T>> {
    table
        .get(address as usize..address as usize + count)
        .map(<[T]>::to_vec)
        .ok_or(Exception::IllegalDataAddress)
}

fn put<T: Clone>(table: &mut [T], address: u16, values: &[T]) -> BankResult<()> {
    table
        .get_mut(address as usize..address as usize + values.len())
        .ok_or(Exception::IllegalDataAddress)?
        .clone_from_slice(values);
    Ok(())
}

/// The simulated I/O module as the practice world sees it: its inputs can be set from
/// outside (a light barrier wired to discrete input `DI<n>`, a value on input register
/// `IR<n>`), and its outputs read.
pub struct BankProbe(pub std::sync::Arc<MemoryBank>);

impl deltax_contract::SimulatedDevice for BankProbe {
    fn snapshot(&self) -> serde_json::Value {
        let tables = self.0.tables.lock();
        let on = |bits: &[bool]| -> Vec<usize> {
            bits.iter()
                .enumerate()
                .filter_map(|(i, b)| b.then_some(i))
                .collect()
        };
        serde_json::json!({
            "kind": "io",
            "coilsOn": on(&tables.coils),
            "discreteOn": on(&tables.discrete),
        })
    }

    fn set_input(&self, name: &str, value: f64) -> deltax_contract::Result<()> {
        let upper = name.trim().to_ascii_uppercase();
        let (discrete, number) = if let Some(n) = upper.strip_prefix("DI") {
            (true, n)
        } else if let Some(n) = upper.strip_prefix("IR") {
            (false, n)
        } else {
            return Err(deltax_contract::Error::invalid(format!(
                "the simulated I/O module has no input {name}: DI<n> or IR<n>"
            )));
        };
        let address: usize = number
            .parse()
            .map_err(|_| deltax_contract::Error::invalid(format!("no input number in {name}")))?;
        let mut tables = self.0.tables.lock();
        let table_len = if discrete {
            tables.discrete.len()
        } else {
            tables.input.len()
        };
        if address >= table_len {
            return Err(deltax_contract::Error::invalid(format!(
                "the simulated I/O module has inputs 0 to {}",
                table_len - 1
            )));
        }
        if discrete {
            tables.discrete[address] = value != 0.0;
        } else {
            tables.input[address] = value.clamp(0.0, u16::MAX as f64) as u16;
        }
        Ok(())
    }
}

impl Bank for MemoryBank {
    fn read_bits(&self, coils: bool, address: u16, count: u16) -> BankResult<Vec<bool>> {
        let tables = self.tables.lock();
        let table = if coils {
            &tables.coils
        } else {
            &tables.discrete
        };
        span(table, address, count as usize)
    }

    fn read_words(&self, holding: bool, address: u16, count: u16) -> BankResult<Vec<u16>> {
        let mut tables = self.tables.lock();
        if self.loopback && !holding {
            if let Some(seconds) = tables.input.get_mut(SECONDS_REGISTER as usize) {
                *seconds = self.born.elapsed().as_secs() as u16;
            }
        }
        let table = if holding {
            &tables.holding
        } else {
            &tables.input
        };
        span(table, address, count as usize)
    }

    fn write_bits(&self, address: u16, values: &[bool]) -> BankResult<()> {
        let mut tables = self.tables.lock();
        put(&mut tables.coils, address, values)?;
        if self.loopback {
            put(&mut tables.discrete, address, values)?;
        }
        Ok(())
    }

    fn write_words(&self, address: u16, values: &[u16]) -> BankResult<()> {
        let mut tables = self.tables.lock();
        put(&mut tables.holding, address, values)?;
        if self.loopback {
            put(&mut tables.input, address, values)?;
        }
        Ok(())
    }
}

/// Fixed signal map from signal_lines::welder_signals. Only fault injection
/// is writable, even if a client attempts to address the bank directly.
#[derive(Default)]
struct Welder {
    fault: Mutex<bool>,
}

pub fn open_welder() -> deltax_contract::OpenLink {
    super::open_bank(std::sync::Arc::new(Welder::default()), "Weld Simulator")
}

impl Bank for Welder {
    fn read_bits(&self, coils: bool, address: u16, count: u16) -> BankResult<Vec<bool>> {
        let fault = *self.fault.lock();
        if coils {
            span(&[fault], address, count.into())
        } else {
            span(&[!fault, fault, false], address, count.into())
        }
    }

    fn write_bits(&self, address: u16, values: &[bool]) -> BankResult<()> {
        match (address, values) {
            (0, [fault]) => {
                *self.fault.lock() = *fault;
                Ok(())
            }
            _ => Err(Exception::IllegalDataAddress),
        }
    }

    fn read_words(&self, _: bool, _: u16, _: u16) -> BankResult<Vec<u16>> {
        Err(Exception::IllegalDataAddress)
    }

    fn write_words(&self, _: u16, _: &[u16]) -> BankResult<()> {
        Err(Exception::IllegalDataAddress)
    }
}
