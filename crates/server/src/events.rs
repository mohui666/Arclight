//! One local event stream per wineserver. No tasklist polling, arguments,
//! usernames, full paths or login state. The descriptor lock dies with Wine.
use std::{
    env,
    fs::{File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
struct Stream {
    file: File,
    last: u64,
}
static OUT: OnceLock<Mutex<Option<Stream>>> = OnceLock::new();

fn open() -> std::io::Result<Option<Stream>> {
    let Some(path) = env::var_os("ARCLIGHT_EVENTS") else {
        return Ok(None);
    };
    let mut options = OpenOptions::new();
    options.write(true).create(true).mode(0o600);
    #[cfg(target_os = "macos")]
    options.custom_flags(0x100); // O_NOFOLLOW, Darwin
    let f = options.open(path)?;
    f.try_lock()?;
    f.set_len(0)?;
    Ok(Some(Stream { file: f, last: 0 }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_process_event(
    pid: u32,
    start: i32,
    name: *const u16,
    bytes: u32,
    status: i32,
) {
    let out = OUT.get_or_init(|| {
        Mutex::new(open().unwrap_or_else(|err| {
            eprintln!("Arclight events unavailable: {err}");
            None
        }))
    });
    let Ok(mut guard) = out.lock() else { return };
    let Some(stream) = guard.as_mut() else { return };
    if name.is_null() || bytes > 131072 || !name.is_aligned() {
        return;
    }
    // SAFETY: Wine owns an initialized UTF-16 image path until process destruction.
    let path = unsafe { std::slice::from_raw_parts(name, bytes as usize / 2) };
    let base = path
        .rsplit(|&ch| ch == 92 || ch == 47)
        .next()
        .unwrap_or_default();
    let image = String::from_utf16_lossy(base).replace(['\t', '\n', '\r', '\0'], " ");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64;
    // A launcher can exit and re-create the same executable within one
    // second. These session keys are also passed through JS as exact integers.
    let now = now.max(stream.last.saturating_add(1));
    stream.last = now;
    let kind = if start != 0 { "+" } else { "-" };
    let file = &mut stream.file;
    if let Err(err) = writeln!(file, "{now}\t{pid}\t{kind}\t{status}\t{image}") {
        *guard = None;
        eprintln!("Arclight events stopped: {err}");
    }
}
