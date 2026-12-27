//! macOS file and process primitives. The desktop application forbids unsafe code.
use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

/// Wine's own F_GETLK test for a running prefix. A stale directory or a
/// record for another prefix must never cause a launch during status polling.
pub fn wine_server_pid(prefix: &Path) -> io::Result<Option<u32>> {
    use std::os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    };
    let stat = match prefix.symlink_metadata() {
        Ok(m) if m.is_dir() => m,
        Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // SAFETY: getuid has no arguments or memory preconditions.
    let uid = unsafe { libc::getuid() };
    if stat.uid() != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let path = format!(
        "/tmp/.wine-{uid}/server-{:x}-{:x}/lock",
        stat.dev(),
        stat.ino()
    );
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut lock = libc::flock {
        l_type: libc::F_WRLCK,
        l_whence: libc::SEEK_SET as i16,
        l_start: 0,
        l_len: 1,
        l_pid: 0,
    };
    // SAFETY: this read-only query writes to an initialized flock. No lock
    // is taken or released and no signal is sent to the reported PID.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((lock.l_type == libc::F_WRLCK && lock.l_pid > 0).then_some(lock.l_pid as u32))
}

/// Match the executable holding the prefix lock, without reading argv or
/// inspecting any other program on the machine.
pub fn server_matches(pid: u32, expected: &Path) -> io::Result<bool> {
    use std::{ffi::OsStr, os::unix::fs::MetadataExt};
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the output buffer is writable for exactly the advertised length.
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return Err(io::Error::last_os_error());
    }
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    let exe = std::fs::metadata(OsStr::from_bytes(&buf[..len]))?;
    let target = expected.metadata()?;
    Ok((exe.dev(), exe.ino()) == (target.dev(), target.ino()))
}

/// Publish a complete directory at once, keeping the previous version in
/// staging for cleanup. Never silently fall back to two sequential renames.
pub fn publish_directory(stage: &Path, destination: &Path) -> io::Result<()> {
    let mode = match destination.symlink_metadata() {
        Ok(meta) if meta.is_dir() => libc::RENAME_SWAP,
        Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => libc::RENAME_EXCL,
        Err(e) => return Err(e),
    };
    rename_directory(stage, destination, mode)
}

/// Never exchange an existing environment, including one that appeared
/// while another process was preparing a new directory.
pub fn publish_new(stage: &Path, destination: &Path) -> io::Result<()> {
    rename_directory(stage, destination, libc::RENAME_EXCL)
}

fn rename_directory(stage: &Path, destination: &Path, mode: libc::c_uint) -> io::Result<()> {
    if !stage.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let from = CString::new(stage.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: both pointers are NUL-terminated pathnames valid through the
    // synchronous call. No buffers are written through the supplied pointers.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), mode) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// This optimization requires clone support. A plain recursive copy could
/// consume gigabytes per prefix, so report failure instead of falling back.
pub fn clone_directory(source: &Path, destination: &Path) -> io::Result<()> {
    const CLONE_NOFOLLOW: u32 = 0x0001;
    if !source.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let from = CString::new(source.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: both pointers refer to live NUL-terminated paths throughout
    // the call. The Darwin clonefile API requires a new destination.
    if unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), CLONE_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
