//! A short producer/consumer handoff may finish before a Mach registration
//! round trip. Observe shared words before falling back to a blocking wait.
//! Never speculate on APC-only sleeps or consume any object during a poll.
use arc_sync::{Attempt, Slot, Wait, attempt};

#[inline]
fn now() -> u64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    // SAFETY: CLOCK_UPTIME_RAW in the Darwin SDK, nanoseconds; no buffers.
    unsafe { clock_gettime_nsec_np(8) }
}

pub(super) fn short_wait(
    objects: &[&Slot],
    mode: Wait,
    alert: Option<&Slot>,
    tid: u32,
    pending: Attempt,
    ns: u32,
) -> Attempt {
    if objects.is_empty() || objects.len() > 8 {
        return pending;
    }
    let start = now();
    let blocked = objects[pending.park as usize];
    let single = mode == Wait::All || objects.len() == 1;
    loop {
        for _ in 0..4 {
            let ready = if single {
                blocked.ready(tid)
            } else {
                objects.iter().any(|slot| slot.ready(tid))
            };
            if ready || alert.is_some_and(|a| a.low() != 0) {
                return attempt(objects, mode, alert, tid);
            }
            core::hint::spin_loop();
        }
        if now().wrapping_sub(start) >= u64::from(ns) {
            return pending;
        }
    }
}
