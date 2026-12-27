//! C boundary for Wine ntdll's Unix side. No allocation or TLS during a wait.
#![cfg_attr(
    all(
        target_os = "macos",
        target_arch = "x86_64",
        panic = "abort",
        not(test)
    ),
    no_std
)]
extern crate alloc;

#[cfg(all(
    target_os = "macos",
    target_arch = "x86_64",
    panic = "abort",
    not(test)
))]
mod heap;
mod loadorder;
mod poll;
mod version;
use arc_sync::{Attempt, INVALID_PARAMETER, MAX_WAIT, Slot, Wait, attempt};
use core::slice;

#[cfg(all(
    target_os = "macos",
    target_arch = "x86_64",
    panic = "abort",
    not(test)
))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    // SAFETY: never unwind across ntdll's signal frames or into Windows code.
    unsafe { _exit(127) }
}

#[repr(C)]
struct Update {
    status: u32,
    previous: u32,
    wake: u32,
}

#[repr(C)]
struct Snapshot {
    low: u32,
    high: u32,
    kind: u32,
}

#[unsafe(no_mangle)]
extern "C" fn arc_client_snapshot(slot: &Slot) -> Snapshot {
    Snapshot {
        low: slot.low(),
        high: slot.high(),
        kind: slot.kind().into(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_client_update(slot: &Slot, op: u32, value: u32) -> Update {
    let result = match op {
        1 => slot.release_semaphore(value).map(|n| (n, 1)),
        2 => {
            let n = slot.set_event();
            Ok((n, u32::from(n == 0)))
        }
        3 => Ok((slot.reset_event(), 0)),
        4 => slot.release_mutex(value).map(|n| (n, u32::from(n == 1))),
        _ => Err(INVALID_PARAMETER),
    };
    match result {
        Ok((previous, wake)) => Update {
            status: 0,
            previous,
            wake,
        },
        Err(status) => Update {
            status,
            previous: 0,
            wake: 0,
        },
    }
}

// SAFETY: ntdll holds a reference to each shared slot until the wait exits.
// A zero count is valid for a pure alertable wait. All pointers designate
// aligned Mach shared-memory objects with the asserted WineCX layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_client_wait(
    raw: *const *const Slot,
    count: u32,
    any: i32,
    alert: *const Slot,
    tid: u32,
    poll_ns: u32,
) -> Attempt {
    if count as usize > MAX_WAIT || (count != 0 && raw.is_null()) {
        return Attempt {
            status: INVALID_PARAMETER,
            park: 0,
            wake: 0,
        };
    }
    let objects = if count == 0 {
        &[][..]
    } else {
        // SAFETY: the C thread-local pointer array has count live non-null
        // entries returned by get_shm. Slot uses only atomic shared fields.
        unsafe { slice::from_raw_parts(raw.cast::<&Slot>(), count as usize) }
    };
    // SAFETY: alert is null or pinned for the duration of the same wait.
    let alert = unsafe { alert.as_ref() };
    let mode = if any != 0 { Wait::Any } else { Wait::All };
    let result = attempt(objects, mode, alert, tid);
    if result.status == arc_sync::PENDING && result.wake == 0 && poll_ns > 0 {
        return poll::short_wait(objects, mode, alert, tid, result, poll_ns);
    }
    result
}

#[unsafe(no_mangle)]
extern "C" fn arc_get_page(index: u32) -> *mut core::ffi::c_void {
    arc_sync::pages::get(index)
}

#[unsafe(no_mangle)]
extern "C" fn arc_publish_page(
    index: u32,
    candidate: *mut core::ffi::c_void,
) -> *mut core::ffi::c_void {
    arc_sync::pages::publish(index, candidate)
}
