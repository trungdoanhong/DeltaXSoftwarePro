//! Pseudo-terminal transport (unix): the simulated device appears as a serial port that any
//! program can open by path.
//!
//! The simulator keeps both ends open. Holding the slave end means the port survives hosts
//! opening and closing it, exactly like a USB serial adapter that stays plugged in.

use crate::device::LinkId;
use crate::engine::{LineSplitter, LinkCmd, Shared, REPLY_TERMINATOR};
use deltax_contract::{Error, Result};
use std::ffi::CStr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

pub(crate) struct Pty {
    master: OwnedFd,
    /// Kept open so the master never sees a hang-up when a host closes the port.
    _slave: OwnedFd,
    pub path: PathBuf,
}

impl Pty {
    pub fn open() -> Result<Pty> {
        let (master, slave, path) = open_pair()?;

        // Raw mode: no echo, no line editing, no CR/LF translation; bytes pass unchanged.
        // SAFETY: `termios` is plain data; the calls only read/write that struct for a
        // descriptor we own.
        unsafe {
            let mut tio: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(slave.as_raw_fd(), &mut tio) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            libc::cfmakeraw(&mut tio);
            libc::cfsetspeed(&mut tio, libc::B115200);
            if libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &tio) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }

        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            // SAFETY: plain flag manipulation on descriptors we own.
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
        // Non-blocking master: a host that never reads must not stall the device.
        // SAFETY: plain flag manipulation on a descriptor we own.
        unsafe {
            let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
            if libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(Pty {
            master,
            _slave: slave,
            path: PathBuf::from(path),
        })
    }
}

/// Open a master/slave pair and name the slave's device path.
///
/// macOS: `openpty` there names the slave with `ptsname`, whose buffer is shared by every
/// thread, and `ttyname_r` failed on CI under load. The pair is opened with kernel calls
/// only: `posix_openpt`, then the `TIOCPTYGRANT`, `TIOCPTYUNLK` and `TIOCPTYGNAME` ioctls
/// (what Apple's own `grantpt`, `unlockpt` and `ptsname_r` do), all thread-safe.
#[cfg(target_os = "macos")]
fn open_pair() -> Result<(OwnedFd, OwnedFd, String)> {
    let os_error = || -> Error { std::io::Error::last_os_error().into() };
    // `posix_openpt` sometimes fails with errno -6 when several threads ask for a terminal at
    // the same moment (seen 5 times in 100 runs of the concurrency test). Opening them one
    // at a time within the process, and retrying a few times for other processes, avoids it.
    static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    let mut attempt = 0;
    let fd = loop {
        // SAFETY: `posix_openpt` returns a new descriptor or -1.
        let fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
        if fd >= 0 {
            break fd;
        }
        attempt += 1;
        if attempt == 5 {
            return Err(os_error());
        }
        std::thread::sleep(std::time::Duration::from_millis(10 * attempt));
    };
    // SAFETY: the descriptor was just returned and is owned by nobody else.
    let master = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut name: [libc::c_char; 128] = [0; 128];
    // SAFETY: plain ioctls on a descriptor we own; `TIOCPTYGNAME` writes a NUL-terminated name
    // of at most 128 bytes into the buffer.
    let failed = unsafe {
        libc::ioctl(fd, libc::TIOCPTYGRANT as libc::c_ulong) != 0
            || libc::ioctl(fd, libc::TIOCPTYUNLK as libc::c_ulong) != 0
            || libc::ioctl(fd, libc::TIOCPTYGNAME as libc::c_ulong, name.as_mut_ptr()) != 0
    };
    if failed {
        return Err(os_error());
    }
    // SAFETY: the ioctl succeeded, so the buffer holds a NUL-terminated string.
    let path = unsafe { CStr::from_ptr(name.as_ptr()) };
    // SAFETY: `open` with a NUL-terminated path returns a new descriptor or -1.
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if fd < 0 {
        return Err(os_error());
    }
    // SAFETY: the descriptor was just returned and is owned by nobody else.
    let slave = unsafe { OwnedFd::from_raw_fd(fd) };
    Ok((master, slave, path.to_string_lossy().into_owned()))
}

/// Open a master/slave pair and name the slave's device path. glibc's `openpty` and
/// `ptsname_r` are thread-safe (`ttyname` is not, and is never used).
#[cfg(not(target_os = "macos"))]
fn open_pair() -> Result<(OwnedFd, OwnedFd, String)> {
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    // SAFETY: `openpty` writes two descriptors into the provided integers; the optional
    // name/termios/winsize pointers may be null.
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: both descriptors were just returned by `openpty` and are owned by nobody else.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    let mut name: [libc::c_char; 1024] = [0; 1024];
    // SAFETY: the buffer is valid for `name.len()` bytes and is NUL-terminated on success.
    let rc = unsafe { libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) };
    if rc != 0 {
        return Err(std::io::Error::from_raw_os_error(rc).into());
    }
    // SAFETY: `ptsname_r` succeeded, so the buffer holds a NUL-terminated string.
    let path = unsafe { CStr::from_ptr(name.as_ptr()) };
    Ok((master, slave, path.to_string_lossy().into_owned()))
}

/// Run the two I/O threads of one pseudo-terminal link. They end when the engine drops the
/// link (shutdown, `Fault::Disconnect`); the descriptors close with the last thread.
pub(crate) fn serve(
    shared: Arc<Shared>,
    id: LinkId,
    pty: Pty,
    mut rx: mpsc::UnboundedReceiver<LinkCmd>,
) -> Result<()> {
    let pty = Arc::new(pty);
    let stop = Arc::new(AtomicBool::new(false));

    let reader = {
        let (shared, pty, stop) = (shared.clone(), pty.clone(), stop.clone());
        std::thread::Builder::new()
            .name("dxsim-pty-rx".into())
            .spawn(move || read_loop(&shared, id, &pty, &stop))
    };
    let writer = {
        let (pty, stop, shared) = (pty.clone(), stop.clone(), shared.clone());
        std::thread::Builder::new()
            .name("dxsim-pty-tx".into())
            .spawn(move || {
                while let Some(LinkCmd::Line(text)) = rx.blocking_recv() {
                    write_line(&pty, &text);
                }
                stop.store(true, Ordering::SeqCst);
                shared.remove_link(id);
            })
    };
    if reader.is_err() || writer.is_err() {
        stop.store(true, Ordering::SeqCst);
        shared.remove_link(id);
        return Err(Error::internal("cannot start pseudo-terminal threads"));
    }
    Ok(())
}

fn read_loop(shared: &Shared, id: LinkId, pty: &Pty, stop: &AtomicBool) {
    let fd = pty.master.as_raw_fd();
    let mut splitter = LineSplitter::default();
    let mut buf = [0u8; 1024];
    while !stop.load(Ordering::SeqCst) {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pfd` is a valid array of one element for the duration of the call.
        let ready = unsafe { libc::poll(&mut pfd, 1, 100) };
        if ready <= 0 {
            continue;
        }
        // SAFETY: `buf` is valid for `buf.len()` bytes.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n > 0 {
            splitter.feed(&buf[..n as usize], |line| shared.push_line(id, line));
        } else if n == 0 {
            break;
        } else {
            let err = std::io::Error::last_os_error();
            match err.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => {}
                _ => break,
            }
        }
    }
}

/// Write one line. When the port's buffer is full (nobody is reading) the rest of the line is
/// lost, as it would be on a UART without flow control.
fn write_line(pty: &Pty, text: &str) {
    let framed = format!("{text}{REPLY_TERMINATOR}");
    let mut bytes = framed.as_bytes();
    while !bytes.is_empty() {
        // SAFETY: `bytes` is valid for `bytes.len()` bytes.
        let n = unsafe { libc::write(pty.master.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[n as usize..];
        } else if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt;

    /// Many threads creating pseudo-terminals at once must each get the right, distinct
    /// path (macOS `openpty`/`ttyname_r` failed under exactly this load on CI).
    #[test]
    fn concurrent_ptys_get_correct_unique_paths() {
        const THREADS: usize = 16;
        const ROUNDS: usize = 4;
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut open = Vec::new();
                    for _ in 0..ROUNDS {
                        let pty = Pty::open().expect("open a pseudo-terminal");
                        // The path must name this very slave device.
                        let by_path = std::fs::metadata(&pty.path)
                            .expect("the path exists")
                            .rdev();
                        // SAFETY: `stat` is plain data filled in by `fstat` for our descriptor.
                        // `st_rdev` is 32 bits wide on macOS and 64 bits on Linux.
                        #[allow(clippy::unnecessary_cast)]
                        let by_fd = unsafe {
                            let mut st: libc::stat = std::mem::zeroed();
                            assert_eq!(libc::fstat(pty._slave.as_raw_fd(), &mut st), 0);
                            st.st_rdev as u64
                        };
                        assert_eq!(by_path, by_fd, "{:?} is another device", pty.path);
                        open.push(pty);
                    }
                    open
                })
            })
            .collect();
        let all: Vec<Pty> = workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("worker thread"))
            .collect();
        let unique: HashSet<_> = all.iter().map(|pty| pty.path.clone()).collect();
        assert_eq!(unique.len(), THREADS * ROUNDS);
    }
}
