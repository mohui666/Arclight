//! A short producer/consumer handoff may finish before a Mach registration
//! round trip. Observe shared words before falling back to a blocking wait.
//! Never speculate on APC-only sleeps or consume any object during a poll.
use arc_sync::{Attempt, Slot, Wait, attempt};
use core::sync::atomic::{AtomicU64, Ordering};

// A fixed spin window wastes cycles on frame pacing, I/O and idle threads.
// Limit it to sustained chains of short waits. No TLS lookup, allocation or
// lock: a collision can only discard a hint, never signal a Wine object.
const AUTO: u32 = u32::MAX;
const HOT_NS: u32 = 4_500;
const GAP_US: u32 = 128;
const IDLE_US: u32 = 256;
const STREAK: u32 = 6;
const MASK: u32 = 7;

#[repr(align(128))]
struct History(AtomicU64);

impl History {
    const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[inline]
    fn budget(&self, tid: u32, time_ns: u64, requested: u32) -> u32 {
        if requested != AUTO {
            return requested;
        }
        let previous = self.0.load(Ordering::Relaxed);
        // 32 bits of thread ID, 29 bits of microseconds and 3 bits of count.
        // A clock wrap or a recycled ID affects this bounded hint only.
        let stamp = ((time_ns / 1_000) as u32) << 3;
        let last = previous as u32;
        let gap = stamp.wrapping_sub(last & !MASK) >> 3;
        let streak = if previous >> 32 != u64::from(tid) || gap >= IDLE_US {
            1
        } else if gap > GAP_US {
            // Keep some history across a brief scheduling interruption.
            (last & MASK).saturating_sub(1).max(1)
        } else {
            ((last & MASK) + 1).min(MASK)
        };
        let next = (u64::from(tid) << 32) | u64::from(stamp | streak);
        self.0.store(next, Ordering::Relaxed);
        if streak >= STREAK { HOT_NS } else { 0 }
    }
}

static WAITS: [History; 128] = [const { History::new() }; 128];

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
    let slot = (tid >> 2) as usize % WAITS.len();
    let ns = WAITS[slot].budget(tid, start, ns);
    if ns == 0 {
        return pending;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_bursts_and_idle_waits_do_not_spin() {
        let state = History::new();
        for frame in 0..128_u64 {
            for i in 0..u64::from(STREAK - 1) {
                assert_eq!(state.budget(4, frame * 1_000_000 + i * 16_000, AUTO), 0);
            }
        }
    }

    #[test]
    fn sustained_handoffs_are_bounded_and_expire() {
        let state = History::new();
        for i in 1..=100 {
            let expected = if i >= STREAK { HOT_NS } else { 0 };
            assert_eq!(state.budget(8, u64::from(i) * 64_000, AUTO), expected);
        }
        assert_eq!(state.budget(8, 6_656_000, AUTO), 0);
    }

    #[test]
    fn a_brief_interruption_does_not_discard_recent_activity() {
        let state = History::new();
        for i in 0..=8 {
            state.budget(8, 10_000 * i, AUTO);
        }
        assert_eq!(state.budget(8, 240_000, AUTO), HOT_NS);
        assert_eq!(state.budget(8, 400_000, AUTO), 0);
        assert_eq!(state.budget(8, 416_000, AUTO), HOT_NS);
        assert_eq!(state.budget(8, 700_000, AUTO), 0);
    }

    #[test]
    fn collisions_and_clock_wrap_cannot_grant_unbounded_polling() {
        let state = History::new();
        let rollover = (1_u64 << 29) * 1_000;
        for i in 0..16 {
            let budget = state.budget(4, rollover - 45_000 + i * 10_000, AUTO);
            assert_eq!(
                budget,
                if i >= u64::from(STREAK - 1) {
                    HOT_NS
                } else {
                    0
                }
            );
        }
        assert_eq!(state.budget(516, rollover + 120_000, AUTO), 0);
        assert_eq!(state.budget(4, rollover + 125_000, AUTO), 0);
    }

    #[test]
    fn explicit_budgets_override_heuristics_without_training_them() {
        let state = History::new();
        for n in 0..64 {
            for requested in [0, 1, 4_500, 12_000] {
                assert_eq!(state.budget(12, n, requested), requested);
            }
        }
        assert_eq!(state.budget(12, 100, AUTO), 0);
    }
}
