//! Versioned engine overlays. A runtime is published as one directory,
//! never by writing into the files of a running Wine process.
use crate::{
    Result, fail,
    runtime::{Activity, Runtime, atomic_file, clone_tree},
    stamp,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, TryLockError},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const VERSION: &str = concat!("WineCX 11.19 / Arclight ", env!("CARGO_PKG_VERSION"), "\n");
const PREVIOUS: &str = "WineCX 11.19 / Arclight 0.1\n";
const V02: &str = "WineCX 11.19 / Arclight 0.2.0\n";
const V03: &str = "WineCX 11.19 / Arclight 0.3.0\n";
const LOADER: &str = "Wine/lib/wine/x86_64-unix/wine";
const PARTS: &[(&str, &str)] = &[
    ("wine", LOADER),
    ("wineserver", "Wine/bin/wineserver"),
    ("ntdll.so", "Wine/lib/wine/x86_64-unix/ntdll.so"),
    ("winemac.so", "Wine/lib/wine/x86_64-unix/winemac.so"),
];

fn pe_list() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("../../../engine/pe-original.sha256")
        .lines()
        .filter_map(|line| line.split_once("  "))
}

fn parts() -> impl Iterator<Item = (&'static str, String)> {
    PARTS
        .iter()
        .map(|&(name, dest)| (name, dest.to_owned()))
        .chain(pe_list().map(|(_, name)| (name, format!("Wine/lib/wine/{name}"))))
}

fn regular_file(tree: &Path, relative: &str) -> Result<PathBuf> {
    let root = tree.canonicalize()?;
    let path = root.join(relative);
    if path.canonicalize()? != path || !path.symlink_metadata()?.is_file() {
        return fail("运行库文件包含意外的链接，未更改原有环境。");
    }
    Ok(path)
}
fn executable(tree: &Path, relative: &str) -> Result<PathBuf> {
    let file = regular_file(tree, relative)?;
    let meta = file.metadata()?;
    if meta.len() == 0 || (!relative.ends_with(".dll") && meta.permissions().mode() & 0o111 == 0) {
        return fail(&format!("组件不可执行 · {relative}"));
    }
    Ok(file)
}
fn validate_links(root: &Path) -> Result<()> {
    if root.is_symlink() {
        return fail("运行库目录指向其他位置，已保留原目录。");
    }
    let loader = regular_file(root, LOADER)?;
    for name in ["wine", "wine64", "wineloader"] {
        if root.join("Wine/bin").join(name).canonicalize()? != loader {
            return fail("Wine 加载器入口不匹配，已保留原目录。");
        }
    }
    regular_file(root, "Wine/lib/wine/x86_64-unix/ntdll.so")?;
    regular_file(root, "Wine/lib/wine/x86_64-unix/winemac.so")?;
    Ok(())
}
impl Runtime {
    pub(crate) fn known_runtime(&self) -> bool {
        fs::read_to_string(self.rt.join("arc-version"))
            .is_ok_and(|v| matches!(v.as_str(), PREVIOUS | V02 | V03 | VERSION))
    }

    fn require_idle(&self) -> Result<()> {
        for entry in fs::read_dir(self.root.join("Logs"))? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "events")
                && entry.file_type()?.is_file()
            {
                let file = File::open(entry.path())?;
                match file.try_lock_shared() {
                    Err(TryLockError::WouldBlock) => {
                        return fail("有 Windows 程序仍在运行，请退出后再更新弧光引擎。");
                    }
                    Err(TryLockError::Error(e)) => return Err(e.into()),
                    Ok(()) => {}
                }
            }
        }
        Ok(())
    }

    pub(crate) fn upgrade(&self) -> Result<()> {
        validate_links(&self.rt)?;
        let mut current = fs::read_to_string(self.rt.join("arc-version"))? == VERSION;
        for (name, relative) in parts() {
            let source = executable(&self.resources, name)?;
            let installed = regular_file(&self.rt, &relative)?;
            current &= (name.ends_with(".dll")
                || installed.metadata()?.permissions().mode() & 0o111 != 0)
                && fs::read(source)? == fs::read(installed)?;
        }
        if current {
            return Ok(());
        }
        self.install(&self.rt)
    }

    pub(crate) fn install(&self, source: &Path) -> Result<()> {
        self.require_idle()?;
        validate_links(source)?;
        let stage = self.root.join(format!(".runtime-{}", stamp()));
        let publish = || -> Result<()> {
            clone_tree(source, &stage)?;
            validate_links(&stage)?;
            for (name, relative) in parts() {
                let source = executable(&self.resources, name)?;
                let dest = regular_file(&stage, &relative)?;
                fs::remove_file(&dest)?;
                fs::copy(&source, &dest)?;
                if fs::read(&source)? != fs::read(&dest)? {
                    return fail(&format!("引擎组件校验失败 · {name}"));
                }
            }
            let check = Command::new(stage.join("Wine/bin/wine64"))
                .arg("--version")
                .env("ARCLIGHT_LOADER_TRACE", "1")
                .output()?;
            if !check.status.success()
                || String::from_utf8_lossy(&check.stdout).trim() != "wine-11.19"
                || !String::from_utf8_lossy(&check.stderr)
                    .contains("Arclight Rust loader: low=0x1000..0x200000000 ntdll=ready")
            {
                return fail("Rust 加载器启动检查失败，保留现有运行库。");
            }
            atomic_file(&stage.join("arc-version"), VERSION.as_bytes())?;
            self.require_idle()?;
            arclight::publish_directory(&stage, &self.rt)?;
            Ok(())
        };
        let result = publish();
        if stage.is_dir()
            && let Err(e) = fs::remove_dir_all(stage)
        {
            eprintln!("运行库暂存目录清理失败 · {e}");
        }
        result
    }

    pub fn info(&self) -> Result<Value> {
        if self.is_arm() {
            return self.arm_info();
        }
        let mut components = Vec::new();
        let mut current = self.ready()
            && validate_links(&self.rt).is_ok()
            && fs::read_to_string(self.rt.join("arc-version")).is_ok_and(|v| v == VERSION);
        for (name, relative) in parts() {
            let expected = fs::read(executable(&self.resources, name)?)?;
            let actual = executable(&self.rt, &relative)
                .ok()
                .and_then(|p| fs::read(p).ok());
            let matches = actual.as_ref() == Some(&expected);
            current &= matches;
            components.push(json!({
                "name": name,
                "installedSha256": actual.map(|data| format!("{:x}", Sha256::digest(data))),
                "packagedSha256": format!("{:x}",Sha256::digest(expected)),
                "matches": matches
            }));
        }
        Ok(
            json!({"app":env!("CARGO_PKG_VERSION"),"protocol":1814,"wine":"11.19",
                  "installed": self.ready(), "current":current, "components":components}),
        )
    }
}

// Wineboot copies the PE files into a prefix. Refresh only known upstream
// bytes or bytes previously installed by Arclight, never a user's custom DLL.
impl Runtime {
    pub(crate) fn deploy_pe(&self, prefix: &Path, activity: Activity) -> Result<()> {
        if activity == Activity::Running {
            return Ok(());
        }
        let marker = prefix.join(".arc-components.json");
        if marker.is_symlink() {
            return fail("组件清单指向其他位置，已保留原文件。");
        }
        let before: BTreeMap<String, String> = match fs::read(&marker) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e.into()),
        };
        let base = prefix.canonicalize()?;
        let mut after = BTreeMap::new();
        let mut pending = Vec::new();
        for (original, name) in pe_list() {
            let (arch, file) = name.split_once('/').ok_or("组件清单路径无效")?;
            let dir = match arch {
                "x86_64-windows" => "system32",
                "i386-windows" => "syswow64",
                _ => return fail("组件清单架构无效"),
            };
            let system = base.join("drive_c/windows").join(dir);
            if system.canonicalize()? != system {
                return fail("Windows 系统目录为链接，已保留原文件。");
            }
            let dest = system.join(file);
            let current = match fs::symlink_metadata(&dest) {
                Ok(m) if !m.is_file() => continue,
                Ok(m) if m.len() > 32 * 1024 * 1024 => continue,
                Ok(_) => Some(format!("{:x}", Sha256::digest(fs::read(&dest)?))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            let bytes = fs::read(executable(&self.resources, name)?)?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            if current.as_ref() != Some(&digest) {
                if let Some(visible) = current
                    && visible != original
                    && before.get(name) != Some(&visible)
                {
                    continue;
                }
                pending.push((dest, bytes));
            }
            after.insert(name.to_owned(), digest);
        }
        for (dest, bytes) in pending {
            atomic_file(&dest, &bytes)?;
        }
        if before != after {
            atomic_file(&marker, &serde_json::to_vec_pretty(&after)?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    fn runtime(root: &Path) -> Result<Runtime> {
        let resources = root.join("Resources");
        fs::create_dir_all(root.join("Logs"))?;
        for (_, name) in pe_list() {
            let file = resources.join(name);
            fs::create_dir_all(file.parent().ok_or("resource")?)?;
            fs::write(file, b"v2-pe")?;
        }
        Ok(Runtime {
            host: crate::Host::WineCx,
            home: root.into(),
            root: root.into(),
            rt: root.join("Runtime"),
            resources,
        })
    }

    #[test]
    fn upgrades_replace_only_managed_modules() -> Result<()> {
        let root = tempdir()?;
        let runtime = runtime(root.path())?;
        let p = root.path().join("test");
        for folder in ["system32", "syswow64"] {
            fs::create_dir_all(p.join("drive_c/windows").join(folder))?;
        }
        let sys = p.join("drive_c/windows/system32");
        let dll = sys.join("xinput1_3.dll");
        let custom = sys.join("xinput1_4.dll");
        let target = root.path().join("kept");
        fs::write(&target, b"outside")?;
        symlink(&target, sys.join("xinputuap.dll"))?;
        fs::write(&custom, b"user-file")?;
        runtime.deploy_pe(&p, Activity::Running)?;
        assert!(!dll.exists());
        runtime.deploy_pe(&p, Activity::Idle)?;
        assert_eq!(fs::read(&dll)?, b"v2-pe");
        let resource = runtime.resources.join("x86_64-windows/xinput1_3.dll");
        fs::write(&resource, b"v3-pe")?;
        runtime.deploy_pe(&p, Activity::Idle)?;
        assert_eq!(fs::read(&dll)?, b"v3-pe");
        fs::write(&dll, b"replacement")?;
        fs::write(&resource, b"v4-pe")?;
        runtime.deploy_pe(&p, Activity::Idle)?;
        assert_eq!(fs::read(&dll)?, b"replacement");
        assert_eq!(fs::read(&custom)?, b"user-file");
        assert_eq!(fs::read(target)?, b"outside");
        assert!(sys.join("xinputuap.dll").is_symlink());
        Ok(())
    }

    #[test]
    fn direct_directory_exchange_and_server_lock() -> Result<()> {
        let tmp = tempdir()?;
        let root = tmp.path();
        let runtime = runtime(root)?;
        let server = File::create(root.join("Logs/steam.events"))?;
        server.lock()?;
        assert!(runtime.require_idle().is_err());
        drop(server);
        runtime.require_idle()?;
        let stage = root.join("incoming");
        fs::create_dir(&stage)?;
        fs::write(stage.join("version"), "one")?;
        arclight::publish_directory(&stage, &runtime.rt)?;
        assert!(!stage.exists());
        fs::create_dir(&stage)?;
        fs::write(stage.join("version"), "two")?;
        arclight::publish_directory(&stage, &runtime.rt)?;
        assert_eq!(fs::read(runtime.rt.join("version"))?, b"two");
        assert_eq!(fs::read(stage.join("version"))?, b"one");
        let link = root.join("link");
        symlink(&runtime.rt, &link)?;
        assert!(arclight::publish_directory(&stage, &link).is_err());
        assert_eq!(fs::read(runtime.rt.join("version"))?, b"two");
        Ok(())
    }

    #[test]
    fn incomplete_package_cannot_publish_even_one_new_component() -> Result<()> {
        let tmp = tempdir()?;
        let runtime = runtime(tmp.path())?;
        let tree = &runtime.rt;
        let bin = tree.join("Wine/bin");
        let unix = tree.join("Wine/lib/wine/x86_64-unix");
        fs::create_dir_all(&bin)?;
        fs::create_dir_all(&unix)?;
        for name in ["wine", "wine64", "wineloader"] {
            symlink("../lib/wine/x86_64-unix/wine", bin.join(name))?;
        }
        fs::write(unix.join("wine"), b"old")?;
        fs::write(unix.join("ntdll.so"), b"old-ntdll")?;
        fs::write(unix.join("winemac.so"), b"old-winemac")?;
        fs::write(bin.join("wineserver"), b"old-server")?;
        fs::write(tree.join("arc-version"), PREVIOUS)?;
        let loader = runtime.resources.join("wine");
        fs::write(&loader, b"new")?;
        fs::set_permissions(loader, fs::Permissions::from_mode(0o755))?;
        assert!(runtime.ready());
        assert!(runtime.install(tree).is_err());
        assert_eq!(fs::read(unix.join("wine"))?, b"old");
        assert_eq!(fs::read(bin.join("wineserver"))?, b"old-server");
        assert!(runtime.ready());
        Ok(())
    }
}
