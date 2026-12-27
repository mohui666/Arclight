//! Waitable timers. The server poll loop owns the timer and all of its hooks.
//! APCs use UTC FILETIME. Relative waits and periodic cadence use the
//! monotonic clock, so adjustments to the system clock cannot cause bursts.

const TICKS_PER_MILLISECOND: i64 = 10_000;

fn initial(expire: i64, wall: i64, mono: i64) -> i64 {
    if expire > 0 {
        expire.max(wall)
    } else {
        // Negative deadlines encode monotonic times. Keep them negatable
        // for clients that convert a deadline back to a remaining interval.
        expire.saturating_sub(mono).max(-i64::MAX)
    }
}

fn advance(due: i64, period: u32, mono: i64) -> Option<(i64, i64)> {
    if period == 0 {
        return None;
    }
    // Keep the phase when a wake is late (including after a long sleep).
    // Consolidate missed periods without iterating all elapsed ticks.
    let step = i64::from(period) * TICKS_PER_MILLISECOND;
    let last = if due > 0 { mono } else { due.checked_neg()? };
    let elapsed = mono.saturating_sub(last).max(0);
    let delay = step - elapsed % step;
    Some((-mono.checked_add(delay)?, -delay))
}

#[cfg(not(test))]
mod abi {
    use super::{advance, initial};
    use std::ffi::c_void;
    use std::ptr;

    type Obj = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Timer {
        timeout: Obj,
        thread: Obj,
        due: i64,
        callback: u64,
        argument: u64,
        period: u32,
    }
    // Inline zero-initialized storage following Wine's object header.
    const _: () = assert!(size_of::<Timer>() == 48 && align_of::<Timer>() == 8);

    unsafe extern "C" {
        fn arc_timer_schedule(owner: Obj, delay: i64) -> Obj;
        fn remove_timeout_user(timeout: Obj);
        fn arc_timer_thread() -> Obj;
        fn arc_timer_drop(owner: Obj, thread: Obj, cancel: i32);
        fn arc_timer_queue(owner: Obj, thread: Obj, callback: u64, arg: u64, utc: i64) -> i32;
        fn arc_timer_state(owner: Obj) -> i32;
        fn arc_timer_signal(owner: Obj, set: i32);
    }

    #[unsafe(no_mangle)]
    extern "C" fn arc_timer_due(timer: &Timer) -> i64 {
        timer.due
    }

    #[unsafe(no_mangle)]
    extern "C" fn arc_timer_slot(slot: &arc_sync::Slot) -> i32 {
        i32::from(slot.low() != 0)
    }

    // Never keep a Rust borrow live across a call into Wine. Removing a
    // handle or waking a waiter may run other object callbacks immediately.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn arc_timer_stop(timer: *mut Timer, owner: Obj, destroy: i32) -> i32 {
        // SAFETY: initialized inline storage, exclusively accessed on the
        // server thread. Detach once before releasing either resource.
        unsafe {
            let previous = if destroy != 0 {
                0
            } else {
                arc_timer_state(owner)
            };
            let timeout = ptr::replace(&raw mut (*timer).timeout, ptr::null_mut());
            let thread = ptr::replace(&raw mut (*timer).thread, ptr::null_mut());
            if !timeout.is_null() {
                remove_timeout_user(timeout);
            }
            if !thread.is_null() {
                arc_timer_drop(owner, thread, i32::from(destroy == 0));
            }
            previous
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn arc_timer_set(
        timer: *mut Timer,
        owner: Obj,
        expire: i64,
        period: u32,
        callback: u64,
        argument: u64,
        wall: i64,
        mono: i64,
    ) -> i32 {
        if period > i32::MAX as u32 {
            crate::report(crate::INVALID_PARAMETER);
            return 0;
        }
        // SAFETY: the handle lookup pins the object. All operations run on
        // the poll thread. Scheduling never fires the callback inline.
        unsafe {
            let previous = arc_timer_stop(timer, owner, 0);
            arc_timer_signal(owner, 0);
            let timeout = if expire == i64::MAX {
                ptr::null_mut()
            } else {
                arc_timer_schedule(owner, expire)
            };
            let thread = if callback == 0 || timeout.is_null() {
                ptr::null_mut()
            } else {
                arc_timer_thread()
            };
            timer.write(Timer {
                timeout,
                thread,
                due: initial(expire, wall, mono),
                callback,
                argument,
                period,
            });
            previous
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn arc_timer_fire(timer: *mut Timer, owner: Obj, wall: i64, mono: i64) {
        // The timeout record is detached. Commit state before notifications.
        // SAFETY: the dispatch thread owns timer until the final signal call,
        // which may release the last reference. No dereference follows it.
        unsafe {
            let mut state = timer.read();
            state.timeout = ptr::null_mut();
            if let Some((due, delay)) = advance(state.due, state.period, mono) {
                state.due = due;
                state.timeout = arc_timer_schedule(owner, delay);
            }
            timer.write(state);
            if !state.thread.is_null()
                && arc_timer_queue(owner, state.thread, state.callback, state.argument, wall) == 0
            {
                (*timer).thread = ptr::null_mut();
                arc_timer_drop(owner, state.thread, 0);
            }
            arc_timer_signal(owner, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absolute_and_relative_dates() {
        assert_eq!(initial(-45, 230, 100), -145);
        assert_eq!(initial(0, 230, 100), -100);
        assert_eq!(initial(8, 230, 100), 230);
        assert_eq!(initial(555, 230, 100), 555);
        assert_eq!(initial(i64::MIN, 200, 100), -i64::MAX);
    }
    #[test]
    fn periodic_cadence_survives_long_pauses_and_absolute_first_fire() {
        assert_eq!(advance(-12, 0, 20), None);
        assert_eq!(advance(90000, 6, 30), Some((-60030, -60000)));
        assert_eq!(advance(-10, 2, 15), Some((-20010, -19995)));
        assert_eq!(
            advance(-10, 2, 9_000_000_015),
            Some((-9_000_020_010, -19995))
        );
        assert_eq!(advance(-5, 1, i64::MAX), None);
    }
}
