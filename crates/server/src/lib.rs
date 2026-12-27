//! Shared replacements for WineCX 11.19 and native Wine 12 server modules.
mod atom;
mod display;
#[cfg(all(target_os = "macos", not(test)))]
mod guard;
mod handles;
mod kernel;
mod msync;
#[cfg(feature = "wine12")]
mod multiwait;
mod region;
mod timeouts;
mod timer;
mod wait;

const NO_MEMORY: u32 = 0xc0000017;
const INVALID_PARAMETER: u32 = 0xc000000d;
const INVALID_HANDLE: u32 = 0xc0000008;

fn report(status: u32) {
    #[cfg(not(test))]
    // SAFETY: the bridge only records an NTSTATUS on the server thread.
    unsafe {
        arc_set_error(status)
    }
    #[cfg(test)]
    TEST_ERROR.set(status);
}
#[cfg(test)]
thread_local! { static TEST_ERROR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
#[cfg(not(test))]
unsafe extern "C" {
    fn arc_set_error(status: u32);
}

// Use the global allocator's fallible interface: Wine expects STATUS_NO_MEMORY.
fn owned<T>(value: T) -> *mut T {
    // SAFETY: T is a nonzero-sized server object. Initialize once before publishing;
    // the paired destructor uses Box with the identical layout and allocator.
    unsafe {
        let p = std::alloc::alloc(std::alloc::Layout::new::<T>()).cast::<T>();
        if p.is_null() {
            report(NO_MEMORY);
        } else {
            p.write(value);
        }
        p
    }
}
mod events;
