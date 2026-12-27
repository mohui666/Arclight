//! Darwin ntdll executes before the Windows heap or Rust std can initialize.
use core::{
    alloc::{GlobalAlloc, Layout},
    ffi::c_void,
    ptr,
};
struct Darwin;
#[global_allocator]
static HEAP: Darwin = Darwin;
unsafe extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn posix_memalign(dest: *mut *mut u8, align: usize, size: usize) -> i32;
    fn free(ptr: *mut c_void);
}
// SAFETY: Darwin's allocator is thread safe. POSIX allocations with a higher
// alignment can also be passed directly to free. Neither path uses Wine TLS.
unsafe impl GlobalAlloc for Darwin {
    // SAFETY: GlobalAlloc callers provide a nonzero size and valid alignment.
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= 16 {
            // SAFETY: Darwin malloc returns at least 16-byte aligned storage.
            return unsafe { malloc(layout.size()) };
        }
        let mut result = ptr::null_mut();
        // SAFETY: valid Layout alignment is a power of 2. Above 16 it is
        // also a multiple of sizeof(void*) on the sole supported ABI.
        if unsafe { posix_memalign(&mut result, layout.align(), layout.size()) } == 0 {
            result
        } else {
            ptr::null_mut()
        }
    }
    // SAFETY: p must be live storage allocated with the matching Layout above.
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        // SAFETY: the caller returns storage from this allocator exactly once.
        unsafe { free(p.cast()) };
    }
}

// liballoc in rustup's prebuilt sysroot carries DWARF cleanup records even
// in aborting binaries. Use Darwin's own cleanup personality for those
// frames. This library has no Rust catch sites; its panic handler calls _exit.
#[unsafe(no_mangle)]
unsafe extern "C" fn rust_eh_personality(
    version: i32,
    actions: i32,
    class: u64,
    exception: *mut c_void,
    context: *mut c_void,
) -> i32 {
    unsafe extern "C" {
        fn __gcc_personality_v0(
            version: i32,
            actions: i32,
            class: u64,
            exception: *mut c_void,
            context: *mut c_void,
        ) -> i32;
    }
    // SAFETY: pass through all five x86_64 DWARF unwind ABI arguments.
    unsafe { __gcc_personality_v0(version, actions, class, exception, context) }
}
