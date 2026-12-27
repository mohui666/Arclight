//! Mach-O loader contract used by dlls/ntdll/unix/virtual.c. The linker
//! creates the low 8 GiB reservation *before* dyld can load frameworks.
//! Based on Wine loader/main.c, Copyright 2000 Alexandre Julliard, LGPL-2.1+.
use core::{
    ffi::{CStr, c_char, c_int, c_void},
    panic::PanicInfo,
    ptr,
};

const FIRST: usize = 0x1000;
const RESERVED: usize = 0x2_0000_0000 - FIRST;
const PATH_MAX: usize = 1024;
const RTLD_NOW: c_int = 2;
const PROT_NONE: c_int = 0;
const PRIVATE_FIXED_NORESERVE_ANON: c_int = 0x2 | 0x10 | 0x40 | 0x1000;

core::arch::global_asm!(
    ".zerofill WINE_RESERVE,WINE_RESERVE,_arc_low,{size},12",
    ".no_dead_strip _arc_low",
    size = const RESERVED
);

// The ABI is a pointer to an array of { void *addr, size_t size }. The
// address here is opaque integer data, never dereferenced as a Rust pointer.
#[repr(C)]
struct Area {
    base: usize,
    length: usize,
}
#[unsafe(no_mangle)]
static wine_main_preload_info: &[Area; 2] = &[
    Area {
        base: FIRST,
        length: RESERVED,
    },
    Area { base: 0, length: 0 },
];

type WineMain = unsafe extern "C" fn(c_int, *mut *mut c_char);

unsafe extern "C" {
    static _mh_execute_header: u8;
    fn getsegmentdata(header: *const u8, name: *const c_char, size: *mut usize) -> *mut u8;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn _NSGetExecutablePath(buffer: *mut c_char, size: *mut u32) -> c_int;
    #[link_name = "realpath$DARWIN_EXTSN"]
    fn realpath(name: *const c_char, resolved: *mut c_char) -> *mut c_char;
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlerror() -> *const c_char;
    // Darwin x86_64 dlsym returns a nullable pointer. This declaration is
    // specific to Wine's void __wine_main(int, char **) entry point.
    #[link_name = "dlsym"]
    fn lookup_main(handle: *mut c_void, name: *const c_char) -> Option<WineMain>;
    fn write(fd: c_int, data: *const u8, len: usize) -> isize;
    fn getenv(key: *const c_char) -> *const c_char;
    fn unsetenv(key: *const c_char) -> c_int;
    fn _exit(code: c_int) -> !;
}

fn diagnostic(bytes: &[u8]) {
    // SAFETY: stderr consumes the supplied immutable slice synchronously.
    if unsafe { write(2, bytes.as_ptr(), bytes.len()) } < 0 {
        // A closed stderr is allowed for GUI applications.
    }
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    diagnostic(b"Arclight: fatal error in the Wine loader\n");
    // SAFETY: the loader owns this process, with no unwind target in dyld.
    unsafe { _exit(1) }
}

fn prepare_address_space() -> bool {
    let mut size = 0;
    // SAFETY: dyld supplies the actual header. getsegmentdata returns the
    // loaded segment address and initializes size when the segment exists.
    let address = unsafe {
        getsegmentdata(
            &raw const _mh_execute_header,
            c"WINE_RESERVE".as_ptr(),
            &mut size,
        )
    };
    if address.addr() != FIRST || size != RESERVED {
        return false;
    }
    // SAFETY: the entire range belongs to our zero-fill Mach-O segment and
    // contains no data. Do not use MAP_FIXED on a guessed or slid address.
    let base = unsafe {
        mmap(
            address.cast(),
            size,
            PROT_NONE,
            PRIVATE_FIXED_NORESERVE_ANON,
            -1,
            0,
        )
    };
    base == address.cast()
}

fn open_ntdll(exe: &CStr) -> *mut c_void {
    let mut path = [0u8; PATH_MAX];
    // SAFETY: realpath receives a live C string and a PATH_MAX-byte buffer.
    if unsafe { realpath(exe.as_ptr(), path.as_mut_ptr().cast()) }.is_null() {
        return ptr::null_mut();
    }
    let Some(name) = super::ntdll_path(&mut path) else {
        return ptr::null_mut();
    };
    // SAFETY: this canonical absolute filename is in our pinned Wine tree.
    // The loaded module must stay resident for the full process lifetime.
    unsafe { dlopen(name.as_ptr(), RTLD_NOW) }
}

fn load_from_image() -> *mut c_void {
    let mut name = [0u8; PATH_MAX];
    let mut len = name.len() as u32;
    // SAFETY: size describes the whole output buffer, which is still live
    // for open_ntdll. An overlong path falls back to argv[0].
    if unsafe { _NSGetExecutablePath(name.as_mut_ptr().cast(), &mut len) } == 0
        && let Ok(exe) = CStr::from_bytes_until_nul(&name)
    {
        return open_ntdll(exe);
    }
    ptr::null_mut()
}

/// # Safety
/// dyld supplies argc pointers to NUL-terminated writable strings in argv
/// plus a null sentinel. The original vector is passed to ntdll unchanged.
#[unsafe(export_name = "main")]
unsafe extern "C" fn entry(argc: c_int, argv: *mut *mut c_char) -> c_int {
    if !prepare_address_space() {
        diagnostic(b"Arclight: invalid or unavailable low address reservation\n");
        return 1;
    }
    // SAFETY: the keys are constant NUL-terminated strings. No other threads
    // have been created by the loader. Do not leak the app name to children.
    if unsafe { unsetenv(c"WINEPRELOADERAPPNAME".as_ptr()) } != 0 {
        diagnostic(b"Arclight: failed to clear Wine loader state\n");
        return 1;
    }
    let mut module = load_from_image();
    if module.is_null() && argc > 0 && !argv.is_null() {
        // SAFETY: the process entry contract guarantees the first C string.
        module = open_ntdll(unsafe { CStr::from_ptr(*argv) });
    }
    if module.is_null() {
        diagnostic(b"Arclight: cannot locate ntdll.so");
        // SAFETY: dlerror returns NULL or a live C string until the next dl call.
        let error = unsafe { dlerror() };
        if !error.is_null() {
            diagnostic(b": ");
            // SAFETY: non-NULL dlerror result, without intervening dl calls.
            diagnostic(unsafe { CStr::from_ptr(error) }.to_bytes());
        }
        diagnostic(b"\n");
        return 1;
    }
    // SAFETY: the handle stays open and the name has WineMain's function ABI.
    let Some(start) = (unsafe { lookup_main(module, c"__wine_main".as_ptr()) }) else {
        diagnostic(b"Arclight: missing __wine_main in ntdll.so\n");
        return 1;
    };
    // SAFETY: getenv is only tested for presence. Never log any arguments.
    if !unsafe { getenv(c"ARCLIGHT_LOADER_TRACE".as_ptr()) }.is_null() {
        diagnostic(b"Arclight Rust loader: low=0x1000..0x200000000 ntdll=ready\n");
    }
    // SAFETY: __wine_main has this ABI in the pinned WineCX Unix library.
    // Keep argv writable because Wine uses it for process initialization.
    unsafe { start(argc, argv) };
    diagnostic(b"Arclight: unexpected return from __wine_main\n");
    1
}
