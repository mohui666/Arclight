//! Protect the single Wine poll thread against a client repeatedly opening
//! the same unresponsive file. Never change flags, permissions or protocol.
//! Only the Mac server uses this (no concurrent ptrace watchdog).
use libc::{c_char, c_int, mode_t};
use std::cell::RefCell;
use std::ffi::CStr;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn start_watchdog();
    fn stop_watchdog();
    fn watchdog_triggered() -> c_int;
}

const RETRY_AFTER: Duration = Duration::from_secs(4);
type Directory = (libc::dev_t, libc::ino_t);

struct Timeout {
    when: Instant,
    process: u32,
    flags: c_int,
    name: Vec<u8>,
    dir: Option<Directory>,
}

thread_local! {
    // Bounded to a single entry. Wine may change cwd for relative names.
    static LAST: RefCell<Option<Timeout>> = const { RefCell::new(None) };
}

fn directory(name: &[u8]) -> Option<Option<Directory>> {
    if name.starts_with(b"/") {
        return Some(None);
    }
    let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: stat fills the output on success. The path is a C literal.
    if unsafe { libc::stat(c".".as_ptr(), st.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: stat returned success.
    let st = unsafe { st.assume_init() };
    Some(Some((st.st_dev, st.st_ino)))
}

fn remember(name: &[u8], process: u32, flags: c_int) {
    let Some(dir) = directory(name) else { return };
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(name.len()).is_err() {
        return;
    }
    bytes.extend_from_slice(name);
    LAST.set(Some(Timeout {
        when: Instant::now(),
        process,
        flags,
        name: bytes,
        dir,
    }));
}

/// The server owns a valid terminated path for the duration of this call.
/// Only called on its poll thread, with Wine's SIGALRM handler installed.
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_open(
    path: *const c_char,
    flags: c_int,
    mode: mode_t,
    process: u32,
) -> c_int {
    let name = || {
        // SAFETY: The path remains live across both watchdog operations.
        unsafe { CStr::from_ptr(path) }.to_bytes()
    };
    let recent = LAST.with_borrow_mut(|last| {
        let Some(hit) = last else { return false };
        if hit.when.elapsed() >= RETRY_AFTER {
            *last = None;
            return false;
        }
        hit.process == process
            && hit.flags == flags
            && hit.name == name()
            && directory(&hit.name) == Some(hit.dir)
    });
    // SAFETY: __error points to this thread's errno. mode_t is promoted
    // to int for open's variadic ABI. The poll loop owns the watchdog.
    unsafe {
        let error = libc::__error();
        if recent {
            *error = libc::EINTR;
            return -1;
        }
        start_watchdog();
        let (fd, saved) = loop {
            let fd = libc::open(path, flags, c_int::from(mode));
            let saved = *error;
            if fd >= 0 || saved != libc::EINTR || watchdog_triggered() != 0 {
                break (fd, saved);
            }
            // SIGCHLD and other unrelated signals do not count as a timeout.
        };
        stop_watchdog();
        if fd < 0 && saved == libc::EINTR {
            remember(name(), process, flags);
        }
        *error = saved;
        fd
    }
}
