//! Freestanding entry point for a WineCX x86_64 macOS process. No Rust
//! runtime, allocation, signal handlers or UTF-8 conversion before ntdll.
#![cfg_attr(
    all(
        target_arch = "x86_64",
        target_os = "macos",
        panic = "abort",
        not(test)
    ),
    no_std
)]

#[cfg(all(
    target_arch = "x86_64",
    target_os = "macos",
    panic = "abort",
    not(test)
))]
mod mac;

#[cfg(any(
    test,
    all(target_arch = "x86_64", target_os = "macos", panic = "abort")
))]
fn ntdll_path(path: &mut [u8]) -> Option<&core::ffi::CStr> {
    let len = path.iter().position(|b| *b == 0)?;
    if path.first() != Some(&b'/') || path[..len].ends_with(b"/") {
        return None;
    }
    let parent = path[..len].iter().rposition(|b| *b == b'/')?;
    let (start, suffix) = match path[..parent].strip_suffix(b"/loader") {
        Some(root) => (root.len(), c"/dlls/ntdll/ntdll.so"),
        None => (parent, c"/ntdll.so"),
    };
    let bytes = suffix.to_bytes_with_nul();
    let end = start.checked_add(bytes.len())?;
    path.get_mut(start..end)?.copy_from_slice(bytes);
    core::ffi::CStr::from_bytes_with_nul(&path[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::ntdll_path;
    fn resolve(input: &[u8]) -> Option<Vec<u8>> {
        let mut bytes = [0; 128];
        bytes[..input.len()].copy_from_slice(input);
        ntdll_path(&mut bytes).map(|p| p.to_bytes().to_vec())
    }
    #[test]
    fn installed_and_tree() {
        for (exe, expected) in [
            ("/wine", "/ntdll.so"),
            ("/路径/Steam Library/wine64", "/路径/Steam Library/ntdll.so"),
            ("/src/loader/wine", "/src/dlls/ntdll/ntdll.so"),
            ("/myloader/wine", "/myloader/ntdll.so"),
        ] {
            assert_eq!(
                resolve(exe.as_bytes()).as_deref(),
                Some(expected.as_bytes())
            );
        }
        assert_eq!(resolve(b"/a\xff/wine"), Some(b"/a\xff/ntdll.so".to_vec()));
    }
    #[test]
    fn refuses_ambiguous_or_truncated_names() {
        for invalid in [b"wine".as_slice(), b"missing/root", b"/", b"/foo/", b""] {
            assert!(resolve(invalid).is_none());
        }
        let mut short = *b"/wine\0";
        assert!(ntdll_path(&mut short).is_none());
        assert!(ntdll_path(&mut short[..5]).is_none());
        let mut exact = *b"/wine\0....";
        assert_eq!(ntdll_path(&mut exact), Some(c"/ntdll.so"));
    }
}
