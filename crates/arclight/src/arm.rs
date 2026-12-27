//! Alternate native-host engine. Run the upstream signed application as a
//! separate process, never edit or re-sign it. Its FEX ABI and prefixes are
//! independent of WineCX; no Intel Mach-O file is deployed into this engine.
use crate::{
    Result, fail,
    runtime::{Renderer, Runtime, Settings, clone_tree},
    stamp, steam,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

pub const URL: &str = "https://github.com/metalsharp/MetalSharp-Wine/releases/download/v17.0/MetalSharp-Wine-17.0-arm64.zip";
pub const SHA256: &str = "58cf423adc02731d9ab285d2b47c30d16eb6826c834c2f0e4ba512dba08fe6a9";
pub const SIZE: u64 = 1_626_604_585;
const BUNDLE: &str = "MetalSharp-Wine.app";
const FILES: &[(&str, &str)] = &[
    ("wine", "MacOS/wine"),
    ("wineserver", "MacOS/wineserver"),
    ("ntdll.so", "lib/wine/aarch64-unix/ntdll.so"),
    ("winemac.so", "lib/wine/aarch64-unix/winemac.so"),
    (
        "wine-host",
        "lib/wine/aarch64-unix/wine.app/Contents/MacOS/wine",
    ),
    (
        "libarm64ecfex.dll",
        "lib/wine/aarch64-windows/libarm64ecfex.dll",
    ),
    (
        "libwow64fex.dll",
        "lib/wine/aarch64-windows/libwow64fex.dll",
    ),
];
pub fn os_major() -> u32 {
    static MAJOR: OnceLock<u32> = OnceLock::new();
    *MAJOR.get_or_init(|| {
        Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|r| r.status.success())
            .and_then(|r| String::from_utf8(r.stdout).ok())
            .and_then(|v| v.trim().split('.').next()?.parse().ok())
            .unwrap_or(0)
    })
}
pub fn prefer_arm() -> bool {
    cfg!(feature = "arm-only") || os_major() >= 28
}

fn choose_arm(major: u32, preference: &[u8]) -> bool {
    major >= 28 || (major == 27 && preference == b"arm")
}

pub fn desktop_preference() -> Result<bool> {
    let root = Runtime::new(crate::Host::WineCx)?.root;
    let saved = fs::read(root.join("ui-engine")).unwrap_or_default();
    Ok(cfg!(feature = "arm-only") || choose_arm(os_major(), &saved))
}

// A successful wineboot exit alone does not prove setupapi registered
// services. Check the persisted tree after the server has flushed it.
pub fn services_present(prefix: &Path) -> Result<bool> {
    let registry = prefix.join("system.reg");
    if registry.is_symlink() {
        return fail("ARM64 注册表指向其他位置，已保留原环境。");
    }
    if !registry.is_file() {
        return Ok(false);
    }
    let system = prefix.join("drive_c/windows/system32");
    for exe in ["rpcss.exe", "lsass.exe"] {
        if !system
            .join(exe)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            return Ok(false);
        }
    }
    let mut input = BufReader::with_capacity(64 * 1024, File::open(registry)?);
    let mut line = Vec::new();
    let (mut section, mut found) = (0u8, 0u8);
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        if line.starts_with(b"[") {
            section = match line.strip_prefix(br"[System\\ControlSet001\\Services\\") {
                Some(key) if key.starts_with(b"RpcSs]") => 1,
                Some(key) if key.starts_with(b"SamSs]") => 2,
                _ => 0,
            };
        } else if section != 0 && line.starts_with(br#""ImagePath"="#) {
            let exe = if section == 1 {
                "rpcss.exe"
            } else {
                "lsass.exe"
            };
            let Some(value) = std::str::from_utf8(&line)
                .ok()
                .and_then(|s| s.strip_prefix(r#""ImagePath"="#))
            else {
                continue;
            };
            let value = value.strip_prefix("str(2):").unwrap_or(value).trim_end();
            if value
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .and_then(|s| s.rsplit(['\\', '/']).next())
                .is_some_and(|s| s.eq_ignore_ascii_case(exe))
            {
                found |= section;
            }
            if found == 3 {
                return Ok(true);
            }
        }
    }
}
fn native_file(path: &Path) -> bool {
    let mut header = [0u8; 8];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && header == [0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1]
}
fn pe_machine(path: &Path) -> Option<u16> {
    let mut f = File::open(path).ok()?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let offset = u32::from_le_bytes(dos[60..].try_into().ok()?);
    f.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut header = [0u8; 6];
    f.read_exact(&mut header).ok()?;
    (&header[..4] == b"PE\0\0").then(|| u16::from_le_bytes([header[4], header[5]]))
}
fn valid_part(root: &Path, name: &str, relative: &str) -> bool {
    let p = root.join("Contents").join(relative);
    if !p
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return false;
    }
    match name {
        // The signed ARM64EC final image uses the AMD64 COFF machine and
        // CHPE metadata, unlike a 0xa641 object file. Pin the actual images.
        "libarm64ecfex.dll" | "libwow64fex.dll" => {
            let (machine, sha) = if name == "libarm64ecfex.dll" {
                (
                    0x8664,
                    "5725e32650ba80d9178b0988ff24ba7d6b374f652a08453e33a49dd63a1cd873",
                )
            } else {
                (
                    0xaa64,
                    "64f9f2f128df22f9bfba1194cb9db7c0849819788a485249beee27040a4be05b",
                )
            };
            pe_machine(&p) == Some(machine)
                && File::open(p).is_ok_and(|f| crate::download::verify(f, sha).unwrap_or(false))
        }
        _ => native_file(&p),
    }
}
fn signature(bundle: &Path) -> Result<()> {
    if bundle.is_symlink() || !FILES.iter().all(|(n, p)| valid_part(bundle, n, p)) {
        return fail("缺少 ARM64 加载器、显示驱动或 FEX 模块。请选择原生运行库 17.0。");
    }
    let requirement = r#"-R=anchor apple generic and identifier "com.metalsharp.wine" and certificate leaf[subject.OU] = "TQK8H7V7RP""#;
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", requirement])
        .arg(bundle)
        .output()?;
    if !verify.status.success() {
        return fail("ARM64 运行库签名或开发者身份不匹配，已保留原环境。");
    }
    let version = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .output()?;
    if !version.status.success() || String::from_utf8_lossy(&version.stdout).trim() != "17.0" {
        return fail("本机原生运行库版本不匹配，请使用 17.0。");
    }
    Ok(())
}
impl Runtime {
    pub(crate) fn base(&self) -> &Path {
        if self.is_arm() {
            self.root.parent().unwrap_or(&self.root)
        } else {
            &self.root
        }
    }
    pub fn steam_sources(&self, custom: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
        let mut roots = steam::sources(&self.home, custom);
        if self.is_arm() {
            let old = self.base().join("Bottles/steam").join(steam::STEAM);
            if old.join(steam::EXE).is_file() && !roots.contains(&old) {
                roots.insert(0, old);
            }
        }
        roots
    }
    pub fn arm_source(&self) -> PathBuf {
        if let Some(path) = std::env::var_os("ARCLIGHT_ARM_SOURCE") {
            return path.into();
        }
        let own = self.home.join("Applications").join(BUNDLE);
        if own.exists() {
            own
        } else {
            Path::new("/Applications").join(BUNDLE)
        }
    }
    fn arm_server(&self) -> PathBuf {
        self.resources.join("arm64/bin/wineserver")
    }
    fn arm_parts(&self) -> [(&'static str, bool); 3] {
        [
            ("Arclight Server · ARM64", native_file(&self.arm_server())),
            (
                "ArcWindowArm.exe",
                pe_machine(&self.resources.join("ArcWindowArm.exe")) == Some(0xaa64),
            ),
            (
                "l_intl.nls",
                self.resources
                    .join("arm64/share/wine/nls/l_intl.nls")
                    .is_file(),
            ),
        ]
    }
    pub fn arm_ready(&self) -> bool {
        let bundle = self.rt.join(BUNDLE);
        !self.rt.is_symlink()
            && !bundle.is_symlink()
            && self.arm_parts().iter().all(|(_, ok)| *ok)
            && FILES
                .iter()
                .all(|(name, path)| valid_part(&bundle, name, path))
    }
    pub fn arm_info(&self) -> Result<Value> {
        let bundle = self.rt.join(BUNDLE);
        let installed = self.arm_ready();
        let current = installed && signature(&bundle).is_ok();
        let components: Vec<_> = FILES
            .iter()
            .map(|(n, p)| json!({"name":n,"matches":valid_part(&bundle,n,p)}))
            .chain(
                self.arm_parts()
                    .map(|(n, ok)| json!({"name":n,"matches":ok})),
            )
            .collect();
        Ok(
            json!({"app":env!("CARGO_PKG_VERSION"),"wine":"12.0-rc1","engine":"MetalSharp Wine 17.0",
            "host":"arm64","server":"Arclight Rust + Wine 12.0-rc1","protocol":995,
            "translator":"FEX","installed":installed,"current":current,
            "components":components,"osMajor":os_major(),"rosettaRequired":false}),
        )
    }
    fn publish_arm(&self, stage: &Path) -> Result<()> {
        if self.rt.exists() {
            return fail("已保留现有 ARM64 运行库。");
        }
        signature(&stage.join(BUNDLE))?;
        arclight::publish_directory(stage, &self.rt)?;
        Ok(())
    }
    pub fn extract_arm(&self, archive: &Path) -> Result<()> {
        let stage = self.root.join(format!(".arm-{}", stamp()));
        fs::create_dir(&stage)?;
        let result = (|| {
            let rc = Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(archive)
                .arg(&stage)
                .status()?;
            if !rc.success() {
                return fail("解压 ARM64 运行库失败。");
            }
            self.publish_arm(&stage)
        })();
        if stage.exists() {
            fs::remove_dir_all(&stage)?;
        }
        result
    }
    pub fn provision_arm(&self, source: &Path) -> Result<()> {
        if os_major() < 27 || !cfg!(target_arch = "aarch64") {
            return fail("原生 FEX 引擎需要 Apple Silicon 和 macOS 27 或更高版本。");
        }
        if self.ready() {
            return Ok(());
        }
        if self.rt.exists() {
            return fail("原生运行库不完整，已保留原目录。");
        }
        if !source.exists() {
            return fail("请先在「运行环境」下载 ARM64 与 FEX 运行库。");
        }
        signature(source)?;
        let stage = self.root.join(format!(".arm-{}", stamp()));
        fs::create_dir(&stage)?;
        let result =
            clone_tree(source, &stage.join(BUNDLE)).and_then(|()| self.publish_arm(&stage));
        if stage.exists() {
            fs::remove_dir_all(&stage)?;
        }
        result
    }
    pub fn arm_command(&self, tool: &str) -> Result<Command> {
        let path = match tool {
            "wine64" => self.rt.join(BUNDLE).join("Contents/MacOS/wine"),
            "wineserver" => self.arm_server(),
            _ => return fail("未知 ARM64 运行组件。"),
        };
        if !native_file(&path) {
            return fail("ARM64 引擎尚未就绪。");
        }
        let mut cmd = Command::new("/usr/bin/arch");
        cmd.arg("-arm64").arg(path);
        Ok(cmd)
    }
    // The signed ntdll first searches its own bin_dir, before WINESERVER.
    // Bind our server to this prefix first and verify the lock owner. A
    // competing installation is never stopped or modified by this check.
    pub fn start_arm_server(&self, id: &str, settings: Settings) -> Result<()> {
        let prefix = self.bottle(id)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(format!("{id}.server.lock")))?;
        lock.lock()?;
        if arclight::wine_server_pid(&prefix)?.is_none() {
            // ntdll normally creates drive_c first. Because we start the
            // server ahead of ntdll, registry.c would otherwise fail to
            // create drive_c/windows/system32 on the first boot.
            let drive = prefix.join("drive_c");
            if drive.is_symlink() {
                return fail("ARM64 环境的 C 盘不能指向外部目录。");
            }
            fs::create_dir_all(drive)?;
            let mut cmd = self.command(id, settings, "wineserver")?;
            cmd.arg("-p2");
            crate::runtime::wait(cmd, 15)?;
        }
        if let Some(pid) = arclight::wine_server_pid(&prefix)?
            && arclight::server_matches(pid, &self.arm_server())?
        {
            return Ok(());
        }
        fail("该环境未连接到弧光 ARM64 服务端。请等当前 Windows 程序退出后重试。")
    }
    pub fn arm_environment(&self, cmd: &mut Command, settings: Settings) {
        for key in [
            "DYLD_FALLBACK_LIBRARY_PATH",
            "GST_PLUGIN_SYSTEM_PATH_1_0",
            "CX_ROOT",
            "WINELOADER",
        ] {
            cmd.env_remove(key);
        }
        let backend = match settings.renderer {
            Renderer::Dxmt => "dxmt",
            Renderer::Dxvk => "dxvk",
            Renderer::Wine => "wine",
        };
        cmd.env("WINESERVER", self.arm_server())
            .env("GRAPHICS_BACKEND", backend)
            .env("WINEDLLOVERRIDES", "winemenubuilder.exe=d")
            .env("DXVK_STATE_CACHE_PATH", self.root.join("Logs"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_selection_respects_host_and_does_not_require_rosetta_on_28() {
        assert!(!choose_arm(26, b"arm"));
        assert!(!choose_arm(27, b"cx"));
        assert!(!choose_arm(27, b""));
        assert!(choose_arm(27, b"arm"));
        assert!(choose_arm(28, b"cx"));
        assert!(choose_arm(29, b""));
    }
    #[test]
    fn wineboot_needs_both_registered_services() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("system.reg");
        let rpc = r"[System\\ControlSet001\\Services\\RpcSs] 1";
        let sam = r"[System\\ControlSet001\\Services\\SamSs] 1";
        let system = dir.path().join("drive_c/windows/system32");
        fs::create_dir_all(&system)?;
        fs::write(system.join("rpcss.exe"), b"MZ")?;
        fs::write(system.join("lsass.exe"), b"MZ")?;
        let rpc_path = r#""ImagePath"=str(2):"C:\\windows\\system32\\rpcss.exe""#;
        let sam_path = r#""ImagePath"="lsass.exe""#;
        fs::write(&file, rpc)?;
        assert!(!services_present(dir.path())?);
        fs::write(&file, format!("{sam}\n{rpc}\n"))?;
        assert!(!services_present(dir.path())?);
        fs::write(
            &file,
            format!("{sam}\n{sam_path}\n{rpc}\n[Other]\n{rpc_path}"),
        )?;
        assert!(!services_present(dir.path())?);
        for wrong in ["rpcss.exe.bak", "old-rpcss.exe", "rpcss.exe\\\\other.exe"] {
            let invalid = rpc_path.replace("rpcss.exe", wrong);
            fs::write(&file, format!("{sam}\n{sam_path}\n{rpc}\n{invalid}"))?;
            assert!(!services_present(dir.path())?);
        }
        fs::write(&file, format!("{sam}\n{sam_path}\n{rpc}\n{rpc_path}"))?;
        assert!(services_present(dir.path())?);
        fs::write(system.join("lsass.exe"), [])?;
        assert!(!services_present(dir.path())?);
        Ok(())
    }
    #[test]
    fn rejects_intel_mach_o_and_short_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let f = tmp.path().join("wine");
        for (bytes, native) in [
            ([0xcf, 0xfa, 0xed, 0xfe, 7, 0, 0, 1], false),
            ([0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1], true),
        ] {
            fs::write(&f, bytes)?;
            assert_eq!(native_file(&f), native);
        }
        fs::write(&f, b"MZ")?;
        assert!(!native_file(&f));
        assert!(signature(tmp.path()).is_err());
        Ok(())
    }
}
