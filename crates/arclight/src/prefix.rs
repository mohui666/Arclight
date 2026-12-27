//! Reuse only a private, freshly booted Windows tree. Configured prefixes,
//! games and account data are never sources. A cache miss is a full boot.
use crate::{
    Result, fail,
    runtime::{Runtime, Settings, atomic_file},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::Command,
};

fn directory(parent: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new()
        .prefix(".blank-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?)
}

fn append_setup(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !log.metadata()?.is_file() {
        return Err(io::Error::other("初始化日志路径不是普通文件"));
    }
    log.write_all(bytes)
}

fn feed(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

// Hash the clone, not a path which might change between checking and copying.
// Include file boundaries, links and modes. Never dereference a directory link.
fn fingerprint(root: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let mut block = vec![0u8; 128 * 1024];
    let mut pending = vec![PathBuf::new()];
    while let Some(name) = pending.pop() {
        let path = root.join(&name);
        let meta = path.symlink_metadata()?;
        feed(&mut hash, name.as_os_str().as_bytes());
        hash.update(meta.permissions().mode().to_le_bytes());
        if meta.is_dir() {
            let mut children = fs::read_dir(&path)?
                .map(|entry| entry.map(|e| name.join(e.file_name())))
                .collect::<std::io::Result<Vec<_>>>()?;
            children.sort_unstable();
            pending.extend(children);
        } else if meta.is_symlink() {
            feed(&mut hash, fs::read_link(&path)?.as_os_str().as_bytes());
        } else if meta.is_file() {
            hash.update(meta.len().to_le_bytes());
            let mut file = File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            loop {
                let n = file.read(&mut block)?;
                if n == 0 {
                    break;
                }
                hash.update(&block[..n]);
            }
        } else {
            return fail("基础环境含特殊文件");
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn uuid() -> Result<String> {
    let output = Command::new("/usr/bin/uuidgen").output()?;
    let value = std::str::from_utf8(&output.stdout)?.trim();
    if !output.status.success()
        || value.len() != 36
        || !value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return fail("无法创建新环境的独立标识");
    }
    Ok(value.to_ascii_lowercase())
}

// Only ever run on an unpublished copy of the factory image. Avoid sharing
// either of Wine's generated UUIDs. Keep every other line byte-for-byte.
fn personalize(prefix: &Path) -> Result<()> {
    let path = prefix.join("system.reg");
    let input = fs::read_to_string(&path)?;
    let mut result = String::with_capacity(input.len());
    let fields = [
        (r"[Software\\Microsoft\\Cryptography]", r#""MachineGuid"="#),
        (r"[Software\\Microsoft\\SQMClient]", r#""MachineId"="#),
    ];
    let mut seen = [false; 2];
    let mut section = None;
    for line in input.split_inclusive('\n') {
        if line.starts_with('[') {
            section = fields.iter().position(|(name, _)| line.starts_with(name));
        }
        if let Some(i) = section
            && line.starts_with(fields[i].1)
        {
            let key = fields[i].1;
            let value = line.trim_end();
            if seen[i]
                || value.len() != key.len() + 38
                || !value[key.len()..].starts_with('"')
                || !value.ends_with('"')
            {
                return fail("基础环境的注册表格式有变");
            }
            seen[i] = true;
            result.push_str(key);
            result.push('"');
            result.push_str(&uuid()?);
            result.push('"');
            result.push_str(&line[value.len()..]);
        } else {
            result.push_str(line);
        }
    }
    if seen != [true, true] {
        return fail("基础环境缺少注册表标识");
    }
    atomic_file(&path, result.as_bytes())
}

fn validate_tree(tree: &Path) -> Result<()> {
    for relative in [
        "drive_c",
        "drive_c/windows",
        "drive_c/windows/system32",
        "dosdevices",
    ] {
        if !tree.join(relative).symlink_metadata()?.is_dir() {
            return fail("基础环境目录无效");
        }
    }
    for relative in [
        "system.reg",
        "user.reg",
        "userdef.reg",
        ".arc-ready",
        ".update-timestamp",
    ] {
        let meta = tree.join(relative).symlink_metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return fail("基础环境文件缺失");
        }
    }
    if fs::read_link(tree.join("dosdevices/c:"))? != Path::new("../drive_c")
        || tree
            .join("drive_c/Program Files (x86)/Steam")
            .try_exists()?
        || tree.join(".arc-graphics").try_exists()?
    {
        return fail("基础环境已经被使用");
    }
    Ok(())
}

fn restore(cache: &Path, output: &Path) -> Result<bool> {
    if !cache.symlink_metadata()?.is_dir() {
        return fail("基础环境目录不匹配");
    }
    let manifest = cache.join("sha256");
    let meta = manifest.symlink_metadata()?;
    if !meta.is_file() || meta.len() != 64 {
        return fail("基础环境校验信息异常");
    }
    let expected = fs::read_to_string(manifest)?;
    if !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return fail("基础环境校验标记无效");
    }
    arclight::clone_directory(&cache.join("image"), output)?;
    if fingerprint(output)? != expected {
        return Ok(false);
    }
    validate_tree(output)?;
    personalize(output)?;
    Ok(true)
}

impl Runtime {
    fn cache_path(&self, settings: Settings) -> Result<PathBuf> {
        let inf = if self.is_arm() {
            self.rt
                .join("MetalSharp-Wine.app/Contents/share/wine/wine.inf")
        } else {
            self.rt.join("Wine/share/wine/wine.inf")
        };
        let mut hash = Sha256::new();
        feed(&mut hash, env!("CARGO_PKG_VERSION").as_bytes());
        feed(&mut hash, inf.as_os_str().as_bytes());
        feed(&mut hash, self.home.as_os_str().as_bytes());
        feed(&mut hash, &fs::read(inf)?);
        if self.is_arm() {
            feed(&mut hash, format!("{:?}", settings.renderer).as_bytes());
        }
        let key = format!("{:x}", hash.finalize());
        Ok(self.root.join(format!("Base-{}", &key[..24])))
    }

    fn cache_blank(&self, blank: &Path, cache: &Path) -> Result<()> {
        let stage = directory(&self.root)?;
        let image = stage.path().join("image");
        arclight::clone_directory(blank, &image)?;
        validate_tree(&image)?;
        fs::write(stage.path().join("sha256"), fingerprint(&image)?)?;
        arclight::publish_new(stage.path(), cache)?;
        Ok(())
    }

    pub(crate) fn fresh_prefix(&self, id: &str, prefix: &Path, settings: Settings) -> Result<()> {
        let stage = directory(&self.root)?;
        let cache = self.cache_path(settings).ok();
        if let Some(path) = &cache
            && path.try_exists().unwrap_or(false)
        {
            let copy = stage.path().join("copy");
            match restore(path, &copy) {
                Ok(true) => {
                    arclight::publish_new(&copy, prefix)?;
                    self.record_setup(id, b"Arclight: verified clean system image\n");
                    return Ok(());
                }
                Ok(false) => {
                    // Preserve a corrupt snapshot for inspection. Never
                    // replace a user's prefix or an unrecognized directory.
                    let bad = self.root.join(format!("InvalidBase-{}", crate::stamp()));
                    if arclight::publish_new(path, &bad).is_ok() {
                        eprintln!("已保留损坏的基础环境，将重新创建缓存。");
                    } else {
                        eprintln!("基础环境校验失败，直接初始化。");
                    }
                }
                Err(error) => eprintln!("未复用基础环境，重新初始化 · {error}"),
            }
        }
        let mut factory = self.clone();
        factory.root = stage.path().to_owned();
        fs::create_dir(factory.root.join("Logs"))?;
        let blank = factory.bottle("blank")?;
        fs::create_dir_all(&blank)?;
        // Configure DPI while the tree still contains only the Wine system.
        // Later callers with different DPI go through the normal display()
        // check, which will invalidate and reapply both registry entries.
        let boot = factory
            .bootstrap("blank", &blank, settings, false)
            .and_then(|()| factory.display("blank", &blank, settings));
        match fs::read(factory.log("blank")) {
            Ok(log) => self.record_setup(id, &log),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => eprintln!("未能读取初始化日志 · {e}"),
        }
        if let Err(error) = boot {
            // Leave a failed boot alone until its own server has stopped.
            if !matches!(arclight::wine_server_pid(&blank), Ok(None)) {
                let _ = stage.keep();
            }
            return Err(error);
        }
        // This server has exited. Retain its diagnostic history without
        // changing a pre-existing event stream.
        if let Err(e) = fs::hard_link(
            factory.root.join("Logs/blank.events"),
            self.root.join("Logs").join(format!("{id}.events")),
        ) && e.kind() != io::ErrorKind::AlreadyExists
        {
            eprintln!("未能保留初始化事件 · {e}");
        }
        atomic_file(
            &blank.join(".arc-ready"),
            if self.is_arm() { b"arm-995-1" } else { b"1" },
        )?;
        if let Some(path) = cache
            && !path.try_exists().unwrap_or(true)
            && let Err(error) = self.cache_blank(&blank, &path)
        {
            eprintln!("未缓存基础环境 · {error}");
        }
        arclight::publish_new(&blank, prefix)?;
        Ok(())
    }

    fn record_setup(&self, id: &str, bytes: &[u8]) {
        // A diagnostic failure must not turn an already published tree into
        // an apparent initialization failure.
        if let Err(e) = append_setup(&self.log(id), bytes) {
            eprintln!("未能写入初始化日志 · {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn setup_logs_append_privately_and_reject_links() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("setup.log");
        append_setup(&log, b"one\n")?;
        append_setup(&log, b"two\n")?;
        assert_eq!(log.metadata()?.permissions().mode() & 0o077, 0);
        let alias = dir.path().join("alias");
        symlink(&log, &alias)?;
        assert!(append_setup(&alias, b"wrong\n").is_err());
        assert!(append_setup(dir.path(), b"wrong\n").is_err());
        assert_eq!(fs::read(log)?, b"one\ntwo\n");
        Ok(())
    }

    fn fixture(cache: &Path) -> Result<PathBuf> {
        let image = cache.join("image");
        fs::create_dir_all(image.join("drive_c/windows/system32"))?;
        fs::create_dir_all(image.join("dosdevices"))?;
        symlink("../drive_c", image.join("dosdevices/c:"))?;
        symlink("/", image.join("dosdevices/z:"))?;
        let reg = concat!(
            "WINE REGISTRY Version 2\n",
            "[Software\\\\Microsoft\\\\Cryptography] 1\r\n",
            "\"MachineGuid\"=\"00000000-1111-2222-3333-444444444444\"\r\n",
            "[Software\\\\Microsoft\\\\SQMClient]\n",
            "\"MachineId\"=\"11111111-2222-3333-4444-555555555555\"\n",
            "[Different]\n\"MachineId\"=\"untouched\"\n"
        );
        fs::write(image.join("system.reg"), reg)?;
        for f in [
            "user.reg",
            "userdef.reg",
            ".update-timestamp",
            ".arc-ready",
            ".arc-display",
        ] {
            fs::write(image.join(f), b"192")?;
        }
        fs::write(cache.join("sha256"), fingerprint(&image)?)?;
        Ok(image)
    }

    #[test]
    fn clones_receive_private_registry_values_and_remain_independent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = dir.path().join("seed");
        let image = fixture(&cache)?;
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        assert!(restore(&cache, &first)?);
        assert!(restore(&cache, &second)?);
        let original = fs::read_to_string(image.join("system.reg"))?;
        let a = fs::read_to_string(first.join("system.reg"))?;
        let b = fs::read_to_string(second.join("system.reg"))?;
        assert_eq!(original.len(), a.len());
        assert_eq!(original.len(), b.len());
        for (i, ((before, left), right)) in original
            .split_inclusive('\n')
            .zip(a.split_inclusive('\n'))
            .zip(b.split_inclusive('\n'))
            .enumerate()
        {
            if matches!(i, 2 | 4) {
                assert_ne!(left, right);
                assert_ne!(left, before);
                assert_ne!(right, before);
                assert_eq!(left.ends_with("\r\n"), i == 2);
            } else {
                assert_eq!(left, before);
                assert_eq!(right, before);
            }
        }
        fs::write(first.join("user.reg"), b"changed")?;
        assert_eq!(fs::read(second.join("user.reg"))?, b"192");
        assert_eq!(fs::read(image.join("user.reg"))?, b"192");
        assert_eq!(
            fs::read_link(first.join("dosdevices/c:"))?,
            Path::new("../drive_c")
        );
        Ok(())
    }

    #[test]
    fn a_damaged_image_and_rewritten_links_are_never_used() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = dir.path().join("cache");
        let image = fixture(&cache)?;
        fs::write(image.join("user.reg"), b"193")?;
        assert!(!restore(&cache, &dir.path().join("bad"))?);
        fs::write(image.join("user.reg"), b"192")?;
        fs::remove_file(image.join("dosdevices/c:"))?;
        symlink(dir.path(), image.join("dosdevices/c:"))?;
        assert!(!restore(&cache, &dir.path().join("link"))?);
        assert!(validate_tree(&image).is_err());
        Ok(())
    }

    #[test]
    fn unexpected_or_duplicate_registry_fields_leave_the_file_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = fixture(dir.path())?;
        let file = image.join("system.reg");
        let good = fs::read_to_string(&file)?;
        for bad in [
            good.replace("MachineGuid", "Other"),
            good.repeat(2),
            good.replace("00000000-", "invalid"),
        ] {
            fs::write(&file, &bad)?;
            assert!(personalize(&image).is_err());
            assert_eq!(fs::read_to_string(&file)?, bad);
        }
        Ok(())
    }

    #[test]
    fn prepared_images_cannot_displace_an_existing_directory_or_link() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = fixture(dir.path())?;
        let dst = dir.path().join("existing");
        fs::create_dir(&dst)?;
        fs::write(dst.join("keep"), b"keep")?;
        assert!(arclight::publish_new(&image, &dst).is_err());
        assert!(arclight::clone_directory(&image, &dst).is_err());
        assert_eq!(fs::read(dst.join("keep"))?, b"keep");
        let link = dir.path().join("alias");
        symlink(&dst, &link)?;
        assert!(arclight::publish_new(&image, &link).is_err());
        assert!(arclight::clone_directory(&link, &dir.path().join("copy")).is_err());
        assert!(link.is_symlink());
        Ok(())
    }

    #[test]
    fn configured_bottles_are_not_accepted_as_base_images() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = fixture(dir.path())?;
        fs::create_dir_all(image.join("drive_c/Program Files (x86)/Steam"))?;
        assert!(validate_tree(&image).is_err());
        fs::remove_dir(image.join("drive_c/Program Files (x86)/Steam"))?;
        fs::write(image.join(".arc-graphics"), b"Dxmt")?;
        assert!(validate_tree(&image).is_err());
        Ok(())
    }
}
