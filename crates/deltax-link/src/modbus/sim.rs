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
