//! macOS publication primitive. The desktop application itself forbids unsafe code.
use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

/// Publish a complete directory at once, keeping the previous version in
/// staging for cleanup. Never silently fall back to two sequential renames.
pub fn publish_directory(stage: &Path, destination: &Path) -> io::Result<()> {
    let mode = match destination.symlink_metadata() {
        Ok(meta) if meta.is_dir() => libc::RENAME_SWAP,
        Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => libc::RENAME_EXCL,
        Err(e) => return Err(e),
    };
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
