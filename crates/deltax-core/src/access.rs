//! The engineer password: what turns an operator into an engineer, at the app's window and
//! through the remote door. Kept in the app's data folder (`access.json`), not in a project:
//! it belongs to this cell, and a project file carries no password to another one.
//!
//! The password is stored as PBKDF2-HMAC-SHA256 with its own salt. Whoever can change files
//! on the computer can delete `access.json`, which removes the password: it guards the
//! interface, not the disk.

use deltax_contract::{now_ms, Error, ErrorCode, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const FILE: &str = "access.json";
const ITERATIONS: u32 = 60_000;
/// Shortest and longest password, in characters.
pub const PASSWORD_CHARS: std::ops::RangeInclusive<usize> = 6..=128;
/// Wrong passwords in a row before checks are refused for [`LOCK_MS`].
const MAX_WRONG: u32 = 5;
const LOCK_MS: u64 = 30_000;

#[derive(Serialize, Deserialize, Clone)]
struct Stored {
    version: u32,
    iterations: u32,
    /// Hex.
    salt: String,
    /// Hex.
    hash: String,
}

#[derive(Default)]
struct Inner {
    stored: Option<Stored>,
    /// When the file read into `stored` was written (none: there was no file).
    seen: Option<std::time::SystemTime>,
    wrong: u32,
    locked_until: u64,
}

/// The engineer password of this installation.
pub struct AccessStore {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl AccessStore {
    /// Read `access.json` in `data_dir`. A file that cannot be read is kept aside as
    /// `access.json.bad` and there is no password: the person at the computer sets a new one.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let stored = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Stored>(&bytes) {
                Ok(stored) => Some(stored),
                Err(e) => {
                    tracing::warn!(error = %e, "access.json cannot be read; no engineer password");
                    let _ = std::fs::rename(&path, data_dir.join(format!("{FILE}.bad")));
                    None
                }
            },
            Err(_) => None,
        };
        let seen = written_at(&path);
        Self {
            path,
            inner: Mutex::new(Inner {
                stored,
                seen,
                ..Inner::default()
            }),
        }
    }

    /// Take over a password that another process set or removed (`deltax-pro remote
    /// password` beside an app that runs without a window).
    fn refresh(&self, inner: &mut Inner) {
        let written = written_at(&self.path);
        if written == inner.seen {
            return;
        }
        inner.seen = written;
        inner.stored = std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok());
    }

    pub fn has_password(&self) -> bool {
        let mut inner = self.inner.lock();
        self.refresh(&mut inner);
        inner.stored.is_some()
    }

    /// Whether `password` is the engineer password. Without a password nothing matches.
    /// After [`MAX_WRONG`] wrong tries in a row, every try is refused (`busy`) for a while.
    pub fn check(&self, password: &str) -> Result<bool> {
        let mut inner = self.inner.lock();
        self.refresh(&mut inner);
        let now = now_ms();
        if now < inner.locked_until {
            let seconds = (inner.locked_until - now).div_ceil(1000);
            return Err(Error::new(
                ErrorCode::Busy,
                format!("Too many wrong passwords. Try again in {seconds} s."),
            ));
        }
        let Some(stored) = inner.stored.clone() else {
            return Ok(false);
        };
        let right = matches(&stored, password);
        if right {
            inner.wrong = 0;
        } else {
            inner.wrong += 1;
            if inner.wrong >= MAX_WRONG {
                inner.wrong = 0;
                inner.locked_until = now + LOCK_MS;
            }
        }
        Ok(right)
    }

    /// Set, change (`next`) or remove (`next` = `None`) the password. When one is set,
    /// `current` must be it.
    pub fn set(&self, current: Option<&str>, next: Option<&str>) -> Result<()> {
        if self.has_password() && !self.check(current.unwrap_or_default())? {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                "The current engineer password is wrong.",
            ));
        }
        let stored = match next {
            None => None,
            Some(password) => {
                let chars = password.chars().count();
                if !PASSWORD_CHARS.contains(&chars) {
                    return Err(Error::invalid(format!(
                        "The engineer password must have {} to {} characters.",
                        PASSWORD_CHARS.start(),
                        PASSWORD_CHARS.end()
                    )));
                }
                let mut salt = [0u8; 16];
                getrandom::fill(&mut salt)
                    .map_err(|e| Error::internal(format!("no random numbers ({e})")))?;
                Some(Stored {
                    version: 1,
                    iterations: ITERATIONS,
                    salt: hex(&salt),
                    hash: hex(&pbkdf2(password.as_bytes(), &salt, ITERATIONS)),
                })
            }
        };
        match &stored {
            Some(stored) => {
                let bytes = serde_json::to_vec_pretty(stored)
                    .map_err(|e| Error::internal(format!("cannot write {FILE} ({e})")))?;
                write_private(&self.path, &bytes)?;
            }
            None => match std::fs::remove_file(&self.path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            },
        }
        let mut inner = self.inner.lock();
        inner.stored = stored;
        inner.seen = written_at(&self.path);
        inner.wrong = 0;
        inner.locked_until = 0;
        Ok(())
    }
}

fn written_at(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

fn matches(stored: &Stored, password: &str) -> bool {
    let (Some(salt), Some(hash)) = (unhex(&stored.salt), unhex(&stored.hash)) else {
        return false;
    };
    let got = pbkdf2(password.as_bytes(), &salt, stored.iterations.max(1));
    // Every byte is compared, whatever the first difference.
    hash.len() == got.len() && hash.iter().zip(got).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

const BLOCK: usize = 64;

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// HMAC-SHA256 (RFC 2104).
fn hmac(key: &[u8], message: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&sha256(&[key]));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner_pad: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    let outer_pad: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    let mut inner: Vec<&[u8]> = vec![&inner_pad];
    inner.extend_from_slice(message);
    let inner = sha256(&inner);
    sha256(&[&outer_pad, &inner])
}

/// PBKDF2-HMAC-SHA256 (RFC 8018), one block of output.
fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut u = hmac(password, &[salt, &1u32.to_be_bytes()]);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac(password, &[&u]);
        for (o, x) in out.iter_mut().zip(u) {
            *o ^= x;
        }
    }
    out
}

/// Write a file that only this user may read (it holds password or token hashes).
/// Written beside and then swapped in: a crash never leaves half a file.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_and_pbkdf2_match_the_published_vectors() {
        // RFC 4231, test case 2.
        assert_eq!(
            hex(&hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"])),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 7914 §11 (PBKDF2-HMAC-SHA-256, c = 1 and c = 2 use 64 bytes there; the first
        // 32 are one block).
        assert_eq!(
            hex(&pbkdf2(b"passwd", b"salt", 1)),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"
        );
        // A well known vector: "password" / "salt" / 4096 iterations.
        assert_eq!(
            hex(&pbkdf2(b"password", b"salt", 4096)),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );
    }

    #[test]
    fn a_password_is_set_checked_changed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccessStore::load(dir.path());
        assert!(!store.has_password());
        assert!(!store.check("anything").unwrap());
        assert_eq!(
            store.set(None, Some("short")).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        store.set(None, Some("open sesame")).unwrap();
        assert!(store.has_password());
        assert!(store.check("open sesame").unwrap());
        assert!(!store.check("open sesam").unwrap());

        // The file holds no password, and another start reads it.
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("sesame"));
        let again = AccessStore::load(dir.path());
        assert!(again.check("open sesame").unwrap());

        // Changing and removing need the current one.
        assert_eq!(
            again
                .set(Some("wrong"), Some("another one"))
                .unwrap_err()
                .code,
            ErrorCode::PermissionDenied
        );
        again.set(Some("open sesame"), Some("another one")).unwrap();
        assert!(again.check("another one").unwrap());
        assert_eq!(
            again.set(None, None).unwrap_err().code,
            ErrorCode::PermissionDenied
        );
        again.set(Some("another one"), None).unwrap();
        assert!(!again.has_password());
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn many_wrong_passwords_lock_the_check_for_a_while() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccessStore::load(dir.path());
        store.set(None, Some("open sesame")).unwrap();
        for _ in 0..MAX_WRONG {
            assert!(!store.check("nope").unwrap());
        }
        // Even the right one waits now.
        assert_eq!(
            store.check("open sesame").unwrap_err().code,
            ErrorCode::Busy
        );
        store.inner.lock().locked_until = 0;
        assert!(store.check("open sesame").unwrap());
    }

    #[test]
    fn a_password_set_by_another_process_is_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let running = AccessStore::load(dir.path());
        assert!(!running.has_password());
        // `deltax-pro remote password`, beside the app that runs.
        AccessStore::load(dir.path())
            .set(None, Some("open sesame"))
            .unwrap();
        assert!(running.has_password());
        assert!(running.check("open sesame").unwrap());
        AccessStore::load(dir.path())
            .set(Some("open sesame"), None)
            .unwrap();
        assert!(!running.has_password());
    }

    #[cfg(unix)]
    #[test]
    fn the_password_file_is_readable_by_this_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        AccessStore::load(dir.path())
            .set(None, Some("open sesame"))
            .unwrap();
        let mode = std::fs::metadata(dir.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();
        let store = AccessStore::load(dir.path());
        assert!(!store.has_password());
        assert!(dir.path().join(format!("{FILE}.bad")).exists());
    }
}
