//! The browsers paired with the remote door, and the pairing code that is waiting, kept in
//! the app's data folder (`remote.json`).
//!
//! A browser proves who it is with a long random token (in a cookie); the file holds only
//! its SHA-256. The pairing code is short, so it lives for a few minutes and dies after a
//! few wrong tries. The file is read again before every pairing try, so a code made by
//! `deltax-pro remote pair` reaches a door that is already running.

use deltax_core::{now_ms, Error, ErrorCode, PairedDevice, PairingCode, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const FILE: &str = "remote.json";
/// How long a pairing code can be used.
pub const PAIRING_TTL_MS: u64 = 5 * 60 * 1000;
/// Wrong codes before the waiting code is thrown away.
const PAIRING_TRIES: u32 = 5;
const MAX_DEVICES: usize = 20;
const MAX_NAME_CHARS: usize = 40;
/// `last_seen` is written to disk at most this often.
const SEEN_SAVE_MS: u64 = 5 * 60 * 1000;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    version: u32,
    devices: Vec<StoredDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pairing: Option<StoredPairing>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StoredDevice {
    id: String,
    name: String,
    /// SHA-256 of the token, hex.
    token: String,
    paired_at: u64,
    #[serde(default)]
    last_seen: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StoredPairing {
    /// SHA-256 of the code, hex.
    code: String,
    expires_at: u64,
    tries_left: u32,
}

#[derive(Default)]
struct Inner {
    stored: Stored,
    /// When `last_seen` last went to disk.
    seen_saved: u64,
}

pub struct Store {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl Store {
    pub fn load(data_dir: &Path) -> Self {
        let store = Self {
            path: data_dir.join(FILE),
            inner: Mutex::new(Inner::default()),
        };
        store.inner.lock().stored = store.read();
        store
    }

    /// What is on disk now. A file that cannot be read counts as empty: nobody is paired.
    fn read(&self) -> Stored {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "remote.json cannot be read; no browser is paired");
                Stored::default()
            }),
            Err(_) => Stored::default(),
        }
    }

    fn write(&self, stored: &Stored) -> Result<()> {
        let mut stored = stored.clone();
        stored.version = 1;
        let bytes = serde_json::to_vec_pretty(&stored)
            .map_err(|e| Error::internal(format!("cannot write {FILE} ({e})")))?;
        deltax_core::access::write_private(&self.path, &bytes)?;
        Ok(())
    }

    pub fn devices(&self) -> Vec<PairedDevice> {
        self.inner
            .lock()
            .stored
            .devices
            .iter()
            .map(public)
            .collect()
    }

    /// Make a new pairing code (it replaces one that is waiting).
    pub fn start_pairing(&self) -> Result<PairingCode> {
        let code = format!("{:06}", random_below(1_000_000)?);
        let expires_at = now_ms() + PAIRING_TTL_MS;
        let mut inner = self.inner.lock();
        // Keep what another process wrote (`deltax-pro remote pair` beside a running door).
        let seen: Vec<_> = inner.stored.devices.clone();
        inner.stored = self.read();
        keep_last_seen(&mut inner.stored, &seen);
        inner.stored.pairing = Some(StoredPairing {
            code: hash(&["pairing code", &code]),
            expires_at,
            tries_left: PAIRING_TRIES,
        });
        self.write(&inner.stored)?;
        Ok(PairingCode { code, expires_at })
    }

    pub fn cancel_pairing(&self) -> Result<()> {
        let mut inner = self.inner.lock();
        if inner.stored.pairing.take().is_some() {
            self.write(&inner.stored)?;
        }
        Ok(())
    }

    /// A code is waiting (and until when).
    pub fn pairing_expires(&self) -> Option<u64> {
        let inner = self.inner.lock();
        inner
            .stored
            .pairing
            .as_ref()
            .map(|p| p.expires_at)
            .filter(|at| *at > now_ms())
    }

    /// Pair a browser that typed `code`. Returns the device and the token it must keep.
    pub fn pair(&self, code: &str, name: &str) -> Result<(PairedDevice, String)> {
        let refuse = |message: &str| Err(Error::new(ErrorCode::PermissionDenied, message));
        let mut inner = self.inner.lock();
        let seen: Vec<_> = inner.stored.devices.clone();
        inner.stored = self.read();
        keep_last_seen(&mut inner.stored, &seen);
        let now = now_ms();
        let Some(pairing) = inner.stored.pairing.clone() else {
            return refuse("No pairing code is waiting. Ask for a new one at the app.");
        };
        if pairing.expires_at <= now {
            inner.stored.pairing = None;
            self.write(&inner.stored)?;
            return refuse("The pairing code is too old. Ask for a new one at the app.");
        }
        let typed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if !same(&pairing.code, &hash(&["pairing code", &typed])) {
            let left = pairing.tries_left.saturating_sub(1);
            inner.stored.pairing = (left > 0).then_some(StoredPairing {
                tries_left: left,
                ..pairing
            });
            self.write(&inner.stored)?;
            return if left > 0 {
                refuse("That is not the pairing code.")
            } else {
                refuse("That is not the pairing code. Too many wrong tries: ask for a new code at the app.")
            };
        }
        if inner.stored.devices.len() >= MAX_DEVICES {
            return Err(Error::new(
                ErrorCode::Busy,
                format!("{MAX_DEVICES} browsers are paired already. Remove one at the app first."),
            ));
        }
        let token = random_hex(32)?;
        // Two phones of the same kind: "iPhone", "iPhone 2". A name tells them apart in the
        // list, and tells a browser which entry it is.
        let wanted = clean_name(name);
        let taken = |name: &str| inner.stored.devices.iter().any(|d| d.name == name);
        let name = if taken(&wanted) {
            (2..)
                .map(|n| format!("{wanted} {n}"))
                .find(|candidate| !taken(candidate))
                .unwrap_or(wanted)
        } else {
            wanted
        };
        let device = StoredDevice {
            id: random_hex(6)?,
            name,
            token: hash(&["device token", &token]),
            paired_at: now,
            last_seen: Some(now),
        };
        inner.stored.pairing = None;
        inner.stored.devices.push(device.clone());
        self.write(&inner.stored)?;
        Ok((public(&device), token))
    }

    /// The paired browser that holds `token`, if any. Notes that it was seen now.
    pub fn device_for(&self, token: &str) -> Option<PairedDevice> {
        if token.len() != 64 {
            return None;
        }
        let wanted = hash(&["device token", token]);
        let mut inner = self.inner.lock();
        let now = now_ms();
        let found = inner
            .stored
            .devices
            .iter_mut()
            .find(|d| same(&d.token, &wanted))
            .map(|device| {
                device.last_seen = Some(now);
                public(device)
            })?;
        if now.saturating_sub(inner.seen_saved) >= SEEN_SAVE_MS {
            inner.seen_saved = now;
            if let Err(e) = self.write(&inner.stored) {
                tracing::debug!(error = %e, "remote.json: last seen not saved");
            }
        }
        Some(found)
    }

    /// Whether the device `id` is still paired.
    pub fn is_paired(&self, id: &str) -> bool {
        self.inner.lock().stored.devices.iter().any(|d| d.id == id)
    }

    pub fn remove_device(&self, id: &str) -> Result<()> {
        let mut inner = self.inner.lock();
        let before = inner.stored.devices.len();
        inner.stored.devices.retain(|d| d.id != id);
        if inner.stored.devices.len() == before {
            return Err(Error::new(
                ErrorCode::NotFound,
                "That browser is not paired any more.",
            ));
        }
        self.write(&inner.stored)
    }
}

fn public(device: &StoredDevice) -> PairedDevice {
    PairedDevice {
        id: device.id.clone(),
        name: device.name.clone(),
        paired_at: device.paired_at,
        last_seen: device.last_seen,
    }
}

/// `last_seen` lives in memory between saves: carry it over a fresh read of the file.
fn keep_last_seen(stored: &mut Stored, seen: &[StoredDevice]) {
    for device in &mut stored.devices {
        if let Some(known) = seen.iter().find(|d| d.id == device.id) {
            device.last_seen = device.last_seen.max(known.last_seen);
        }
    }
}

fn clean_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    if clean.is_empty() {
        "Browser".to_string()
    } else {
        clean
    }
}

fn hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"deltax-pro remote door");
    for part in parts {
        hasher.update([0u8]);
        hasher.update(part.as_bytes());
    }
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compare every byte, whatever the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn random(bytes: &mut [u8]) -> Result<()> {
    getrandom::fill(bytes).map_err(|e| Error::internal(format!("no random numbers ({e})")))
}

pub(crate) fn random_hex(bytes: usize) -> Result<String> {
    let mut buffer = vec![0u8; bytes];
    random(&mut buffer)?;
    Ok(hex(&buffer))
}

/// A number from 0 to `limit - 1`, every one as likely as the others.
fn random_below(limit: u32) -> Result<u32> {
    let zone = u32::MAX - u32::MAX % limit;
    loop {
        let mut buffer = [0u8; 4];
        random(&mut buffer)?;
        let value = u32::from_le_bytes(buffer);
        if value < zone {
            return Ok(value % limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_pairs_once_with_the_code_and_is_known_by_its_token() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        assert!(store.pair("123456", "phone").is_err());

        let code = store.start_pairing().unwrap();
        assert_eq!(code.code.len(), 6);
        assert!(code.code.bytes().all(|b| b.is_ascii_digit()));
        assert!(store.pairing_expires().is_some());

        let (device, token) = store.pair(&code.code, "  Line 2\tphone \n").unwrap();
        assert_eq!(device.name, "Line 2 phone");
        assert_eq!(token.len(), 64);
        // The code is used up.
        assert!(store.pair(&code.code, "another").is_err());
        assert!(store.pairing_expires().is_none());

        assert_eq!(store.device_for(&token).unwrap().id, device.id);
        assert!(store.device_for(&"0".repeat(64)).is_none());
        assert!(store.device_for("short").is_none());

        // The file holds neither the code nor the token, and another start knows the browser.
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains(&token) && !text.contains(&code.code));
        let again = Store::load(dir.path());
        assert_eq!(again.device_for(&token).unwrap().name, "Line 2 phone");

        again.remove_device(&device.id).unwrap();
        assert!(again.device_for(&token).is_none());
        assert!(!again.is_paired(&device.id));
        assert_eq!(
            again.remove_device(&device.id).unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn wrong_codes_use_the_code_up() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        let code = store.start_pairing().unwrap();
        let wrong = if code.code == "000000" {
            "111111"
        } else {
            "000000"
        };
        for _ in 0..PAIRING_TRIES {
            assert_eq!(
                store.pair(wrong, "x").unwrap_err().code,
                ErrorCode::PermissionDenied
            );
        }
        // Even the right code is gone now.
        assert!(store.pair(&code.code, "x").is_err());
        assert!(store.devices().is_empty());
    }

    #[test]
    fn an_old_code_does_not_pair() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        let code = store.start_pairing().unwrap();
        store
            .inner
            .lock()
            .stored
            .pairing
            .as_mut()
            .unwrap()
            .expires_at = now_ms() - 1;
        store.write(&store.inner.lock().stored.clone()).unwrap();
        assert!(store.pair(&code.code, "x").is_err());
        assert!(store.pairing_expires().is_none());
    }

    #[test]
    fn a_code_made_by_another_process_reaches_a_running_door() {
        let dir = tempfile::tempdir().unwrap();
        let door = Store::load(dir.path());
        let command_line = Store::load(dir.path());
        let code = command_line.start_pairing().unwrap();
        let (_, token) = door.pair(&code.code, "phone").unwrap();
        assert!(door.device_for(&token).is_some());
    }

    #[test]
    fn a_cancelled_code_does_not_pair() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        let code = store.start_pairing().unwrap();
        store.cancel_pairing().unwrap();
        assert!(store.pair(&code.code, "x").is_err());
    }
}
