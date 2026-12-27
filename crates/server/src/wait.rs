//! Server-side selection for Wine's non-MSync path, keyed objects and APCs.
//! The C caller owns queue entries, references, and object callbacks.
use std::ffi::c_void;
const SYSTEM: u32 = 1;
const USER: u32 = 2;
const SUSPENDED: u32 = 4;
const CONTEXT: u32 = 8;
const ALL: u32 = 16;
const ALERTABLE: u32 = 1;
const INTERRUPTIBLE: u32 = 2;
const COOPERATIVE: u32 = 4;
const KERNEL_APC: i32 = 0x100;
const USER_APC: i32 = 0xc0;
const COOPERATIVE_SUSPEND: i32 = 0x4000_0001;
const TIMEOUT: i32 = 0x102;
const NOT_READY: i32 = -1;

#[repr(C)]
struct Request {
    state: u32,
    flags: u32,
    count: u32,
    deadline: i64,
    wall: u64,
    monotonic: u64,
}
impl Request {
    fn select(&self, mut ready: impl FnMut(u32) -> bool) -> i32 {
        if self.flags & INTERRUPTIBLE != 0 && self.state & SYSTEM != 0 {
            return KERNEL_APC;
        }
        if self.flags & COOPERATIVE != 0 && self.state & CONTEXT != 0 {
            return COOPERATIVE_SUSPEND;
        }
        if self.state & SUSPENDED != 0 {
            return NOT_READY;
        }
        // A queued user APC must complete before a signaled auto event is
        // consumed. This agrees with the MSync path and Wine's file.c tests.
        if self.flags & ALERTABLE != 0 && self.state & USER != 0 {
            return USER_APC;
        }
        if self.state & ALL != 0 {
            let mut complete = true;
            for i in 0..self.count {
                // Some Wine object checks do bookkeeping even if another slot
                // is unready, so WaitAll cannot short-circuit observation.
                complete &= ready(i);
            }
            if complete {
                return 0;
            }
        } else if let Some(i) = (0..self.count).find(|&i| ready(i)) {
            return i as i32;
        }
        let clock = if self.deadline < 0 {
            self.monotonic
        } else {
            self.wall
        };
        if self.deadline.unsigned_abs() <= clock {
            TIMEOUT
        } else {
            NOT_READY
        }
    }
}

type Signaled = unsafe extern "C" fn(*mut c_void, u32) -> i32;
// SAFETY: the server owns one wait with request.count initialized queue
// entries. The callback uses it synchronously, on the server's main thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_wait_check(
    request: &Request,
    context: *mut c_void,
    ready: Signaled,
) -> i32 {
    request.select(|i| {
        // SAFETY: select emits indices in 0..request.count only. The queue
        // remains linked through the final call. No Rust reference aliases it.
        unsafe { ready(context, i) != 0 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn waiting() -> Request {
        Request {
            state: 0,
            flags: 0,
            count: 4,
            deadline: -10,
            monotonic: 9,
            wall: 500,
        }
    }
    #[test]
    fn interrupts_never_consume_a_ready_signal() {
        let mut q = waiting();
        q.flags = ALERTABLE | INTERRUPTIBLE | COOPERATIVE;
        q.state = SYSTEM | USER | SUSPENDED | CONTEXT;
        let mut calls = 0;
        let mut ready = |_| {
            calls += 1;
            true
        };
        assert_eq!(q.select(&mut ready), KERNEL_APC);
        q.state &= !SYSTEM;
        assert_eq!(q.select(&mut ready), COOPERATIVE_SUSPEND);
        q.state &= !CONTEXT;
        assert_eq!(q.select(&mut ready), NOT_READY);
        q.state &= !SUSPENDED;
        assert_eq!(q.select(&mut ready), USER_APC);
        q.flags = 0;
        assert_eq!(q.select(&mut ready), 0);
        assert_eq!(calls, 1);
    }
    #[test]
    fn all_observes_every_entry_and_any_stops_at_first() {
        let mut q = waiting();
        let mut calls = 0;
        q.state = ALL;
        assert_eq!(
            q.select(|i| {
                calls += 1;
                i > 0
            }),
            NOT_READY
        );
        assert_eq!(calls, 4);
        q.state = 0;
        assert_eq!(
            q.select(|i| {
                calls += 1;
                i > 0
            }),
            1
        );
        assert_eq!(calls, 6);
    }
    #[test]
    fn absolute_and_relative_expiry() {
        let mut q = waiting();
        q.count = 0;
        for (deadline, want) in [
            (0, TIMEOUT),
            (500, TIMEOUT),
            (501, NOT_READY),
            (-9, TIMEOUT),
            (-10, NOT_READY),
            (i64::MIN, NOT_READY),
        ] {
            q.deadline = deadline;
            assert_eq!(q.select(|_| false), want);
        }
    }
}
