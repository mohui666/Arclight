use crate::{Result, fail, stamp, steam};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Dxmt,
    Dxvk,
    Wine,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Activity {
    Running,
    Idle,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub renderer: Renderer,
    pub msync: bool,
    pub dpi: u16,
    pub hud: bool,
    pub diagnostics: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            renderer: Renderer::Dxmt,
            msync: true,
            dpi: 192,
            hud: false,
            diagnostics: false,
        }
    }
}
impl Settings {
    pub fn validate(self) -> Result<Self> {
        if ![96, 120, 144, 168, 192].contains(&self.dpi) {
            return fail("请选择 100% 到 200% 的有效缩放比例。");
        }
        Ok(self)
    }
}

pub fn pe_arch(path: &Path) -> Option<&'static str> {
    let mut f = File::open(path).ok()?;
    let mut h = [0; 64];
    f.read_exact(&mut h).ok()?;
    if &h[..2] != b"MZ" {
        return None;
    }
    let pos = u32::from_le_bytes(h[60..].try_into().ok()?);
    if pos < 64 {
        return None;
    }
    f.seek(SeekFrom::Start(pos.into())).ok()?;
    let mut p = [0; 24];
    f.read_exact(&mut p).ok()?;
    if &p[..4] != b"PE\0\0" || p[23] & 0x20 != 0 || p[22] & 2 == 0 {
        return None;
    }
    match u16::from_le_bytes([p[4], p[5]]) {
        0x8664 => Some("x64"),
        0x14c => Some("x86"),
        _ => None,
    }
}
pub fn clone_tree(from: &Path, to: &Path) -> Result<()> {
    if to.symlink_metadata().is_ok() || from.is_symlink() {
        return fail("未复制链接或覆盖已有目标");
    }
    let ok = Command::new("/bin/cp")
        .arg("-cR")
        .arg(from)
        .arg(to)
        .status()?;
    if !ok.success() {
        return fail(&format!(
            "复制失败，请检查空间与目录权限 {}",
            from.display()
        ));
    }
    Ok(())
}
pub fn atomic_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("tmp-{}", stamp()));
    let mut f = File::create_new(&tmp)?;
    let outcome = (|| -> Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if outcome.is_err()
        && let Err(e) = fs::remove_file(tmp)
    {
        eprintln!("临时文件清理失败 · {e}");
    }
    outcome
}
pub fn wait_status(mut cmd: Command, limit: u64) -> Result<ExitStatus> {
    let mut child = cmd.spawn()?;
    let now = Instant::now();
    loop {
        if let Some(done) = child.try_wait()? {
            return Ok(done);
        }
        if now.elapsed() > Duration::from_secs(limit) {
            child.kill()?;
            child.wait()?;
            return fail("Windows 命令超时，请检查运行日志。");
        }
        thread::sleep(Duration::from_millis(120));
    }
}
pub fn wait(cmd: Command, limit: u64) -> Result<()> {
    let done = wait_status(cmd, limit)?;
    if !done.success() {
        return fail(&format!("Windows 命令异常退出（{done}），请查看运行日志。"));
    }
    Ok(())
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Host {
    WineCx,
    Arm64,
}

#[derive(Clone)]
pub struct Runtime {
    pub host: Host,
    pub home: PathBuf,
    pub root: PathBuf,
    pub resources: PathBuf,
    pub rt: PathBuf,
}
impl Runtime {
    /// A pipe can remain open in inherited Wine processes. Use one anonymous
    /// output file per probe and an independent read offset after PE exit.
    pub(crate) fn capture(&self, cmd: Command) -> Result<(ExitStatus, String)> {
        self.capture_for(cmd, 60)
    }
    pub(crate) fn capture_for(
        &self,
        mut cmd: Command,
        timeout: u64,
    ) -> Result<(ExitStatus, String)> {
        use std::os::unix::fs::FileExt;
        let path = self.root.join("Logs").join(format!(".report-{}", stamp()));
        let output = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        fs::remove_file(path)?;
        cmd.stdout(output.try_clone()?);
        let done = wait_status(cmd, timeout)?;
        let mut buffer = [0; 1024];
        let size = output.read_at(&mut buffer, 0)?;
        if size == buffer.len() {
            return fail("检测输出过长，已忽略不完整的结果。");
        }
        Ok((done, std::str::from_utf8(&buffer[..size])?.to_owned()))
    }
    pub fn is_arm(&self) -> bool {
        self.host == Host::Arm64
    }
    pub fn new(host: Host) -> Result<Self> {
        let home = PathBuf::from(env::var_os("HOME").ok_or("缺少用户目录")?);
        let root = env::var_os("ARCLIGHT_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Application Support/Arclight"));
        if !root.is_absolute() {
            return fail("ARCLIGHT_HOME 必须是绝对路径");
        }
        let exe = env::current_exe()?;
        let mut resources = exe
            .parent()
            .and_then(Path::parent)
            .ok_or("无法定位应用资源")?
            .join("Resources");
        if let Some(target) = exe.parent().and_then(Path::parent)
            && target.file_name().is_some_and(|name| name == "target")
            && let Some(source) = target.parent()
        {
            resources = source.join(".work/cxbuild/arc");
        }
        let root = if host == Host::Arm64 {
            root.join("ARM64")
        } else {
            root
        };
        if root.is_symlink() {
            return fail("应用数据目录为符号链接。");
        }
        let rt = root.join("Runtime");
        for sub in ["Logs", "Bottles", "Covers"] {
            fs::create_dir_all(root.join(sub))?
        }
        Ok(Self {
            host,
            home,
            root,
            rt,
            resources,
        })
    }
    pub fn bottle(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty()
            || id.len() > 80
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return fail("环境编号无效");
        }
        let path = self.root.join("Bottles").join(id);
        if path.is_symlink() {
            return fail("环境目录为符号链接");
        }
        Ok(path)
    }
    pub fn ready(&self) -> bool {
        if self.is_arm() {
            return self.arm_ready();
        }
        self.rt.join("Wine/bin/wine64").is_file()
            && self.rt.join("Wine/bin/wineserver").is_file()
            && self.known_runtime()
    }
    pub fn local_source(&self) -> PathBuf {
        if self.is_arm() {
            return self.arm_source();
        }
        env::var_os("ARCLIGHT_RUNTIME_SOURCE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                self.home
                    .join("Library/Application Support/com.franke.Whisky/Libraries")
            })
    }
    pub fn provision(&self) -> Result<()> {
        self.provision_from(&self.local_source())
    }
    pub fn provision_from(&self, source: &Path) -> Result<()> {
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("runtime.lock"))?;
        lock.try_lock()
            .map_err(|_| "另一个进程正在配置运行库，请稍后再试。")?;
        if self.is_arm() {
            return self.provision_arm(source);
        }
        if self.ready() {
            return self.upgrade();
        }
        if self.rt.exists() {
            return fail("运行库不完整或版本不匹配，已保留原目录。请检查运行库路径。");
        }
        if !source.join("Wine/bin/wine64").is_file() {
            return fail("请先在「运行环境」下载 WineCX 11.19 运行库。");
        }
        let version = Command::new("/usr/bin/plutil")
            .args(["-extract", "version", "json", "-o", "-"])
            .arg(source.join("WhiskyWineVersion.plist"))
            .output()?;
        if !version.status.success()
            || serde_json::from_slice::<Value>(&version.stdout)?
                != json!({"major":4,"minor":8,"patch":6})
        {
            return fail("本机运行库版本不匹配，请在「运行环境」下载 4.8.6。");
        }
        let wine = Command::new(source.join("Wine/bin/wine64"))
            .arg("--version")
            .output()?;
        if !wine.status.success() || String::from_utf8_lossy(&wine.stdout).trim() != "wine-11.19" {
            return fail("未匹配本机 WineCX 构建版本，请核对 WhiskyWine 4.8.6 和 Rosetta。");
        }
        self.install(source)
    }
    pub fn log(&self, id: &str) -> PathBuf {
        self.root.join("Logs").join(format!("{id}.log"))
    }
    pub fn command(&self, id: &str, settings: Settings, tool: &str) -> Result<Command> {
        let prefix = self.bottle(id)?;
        let wine = self.rt.join("Wine");
        let mut cmd = if self.is_arm() {
            self.arm_command(tool)?
        } else {
            Command::new(wine.join("bin").join(tool))
        };
        for (key, _) in env::vars_os() {
            if key.to_string_lossy().starts_with("WINE") {
                cmd.env_remove(key);
            }
        }
        let drivers = match settings.renderer {
            Renderer::Dxmt => "d3d11,dxgi,d3d10core=n,b",
            Renderer::Dxvk => "d3d11,d3d10core=n,b;dxgi=b",
            Renderer::Wine => "d3d11,d3d10core,dxgi=b",
        };
        cmd.env("WINEPREFIX", &prefix)
            .env(
                "ARCLIGHT_EVENTS",
                self.root.join("Logs").join(format!("{id}.events")),
            )
            .env("WINESERVER", wine.join("bin/wineserver"))
            .env("DYLD_FALLBACK_LIBRARY_PATH", wine.join("lib"))
            .env(
                "WINEDLLOVERRIDES",
                format!("{drivers};winemenubuilder.exe=d"),
            )
            .env("WINEMSYNC", if settings.msync { "1" } else { "0" })
            .env(
                "WINEDEBUG",
                if settings.diagnostics {
                    "-all,err+all,+loaddll"
                } else {
                    "-all,err+all"
                },
            )
            .env("MVK_CONFIG_LOG_LEVEL", "0")
            .env("DXVK_LOG_LEVEL", "warn")
            .env("DXVK_LOG_PATH", self.root.join("Logs"))
            .env("GST_REGISTRY", prefix.join("gst-cache.bin"))
            .env("GST_PLUGIN_SYSTEM_PATH_1_0", wine.join("lib/gstreamer-1.0"))
            .env("MTL_HUD_ENABLED", if settings.hud { "1" } else { "0" })
            .env("LC_ALL", "zh_CN.UTF-8")
            .env("LANG", "zh_CN.UTF-8")
            .stdin(Stdio::null())
            .current_dir(&prefix);
        if self.is_arm() {
            self.arm_environment(&mut cmd, settings);
            if tool == "wine64" {
                self.start_arm_server(id, settings)?;
            }
        }
        if id == "steam" {
            cmd.env("STEAM_RUNTIME", "0");
        }
        let log = self.log(id);
        if fs::metadata(&log).is_ok_and(|m| m.len() > 8_388_608) {
            fs::rename(&log, log.with_extension("previous.log"))?;
        }
        let output = OpenOptions::new().create(true).append(true).open(log)?;
        cmd.stdout(output.try_clone()?).stderr(output);
        Ok(cmd)
    }
    pub(crate) fn bootstrap(
        &self,
        id: &str,
        prefix: &Path,
        settings: Settings,
        repair: bool,
    ) -> Result<()> {
        let mut boot = self.command(
            id,
            Settings {
                renderer: if self.is_arm() {
                    settings.renderer
                } else {
                    Renderer::Wine
                },
                ..settings
            },
            "wine64",
        )?;
        boot.env(
            "WINEDLLOVERRIDES",
            "mscoree=d;mshtml=d;winemenubuilder.exe=d",
        )
        .args(["wineboot", if repair { "-u" } else { "-i" }]);
        wait(boot, 150)?;
        wait(self.command(id, settings, "wineserver")?.tap_arg("-w"), 90)?;
        if !prefix.join("system.reg").is_file() {
            return fail("环境初始化失败，未找到 system.reg");
        }
        if self.is_arm() && !crate::arm::services_present(prefix)? {
            return fail("ARM64 环境中的 RPC 或身份验证服务没有安装完整，请检查启动日志。");
        }
        // WineCX links these directories to the host by default. Keep game data
        // inside the new prefix. Never unlink ordinary files or directories.
        for user in steam::files(&prefix.join("drive_c/users")) {
            for sub in [
                "Documents",
                "Desktop",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
            ] {
                let p = user.join(sub);
                if p.is_symlink() {
                    fs::remove_file(&p)?;
                    fs::create_dir(&p)?;
                }
            }
        }
        Ok(())
    }
    pub fn init(&self, id: &str, settings: Settings) -> Result<()> {
        settings.validate()?;
        self.provision()?;
        let prefix = self.bottle(id)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(format!("{id}.init.lock")))?;
        lock.try_lock()
            .map_err(|_| "这个环境正在初始化，请稍后再试。")?;
        if !prefix.try_exists()? && env::var_os("ARCLIGHT_NO_PREFIX_CACHE").is_none() {
            self.fresh_prefix(id, &prefix, settings)?;
        } else {
            fs::create_dir_all(&prefix)?;
        }
        let marker = prefix.join(".arc-ready");
        let first = !marker.is_file();
        let check_services = self.is_arm() && !first;
        let repair = check_services && !crate::arm::services_present(&prefix)?;
        if repair && self.active(id)? {
            return fail("请先退出这个环境中的 Windows 程序，再修复 ARM64 系统服务。");
        }
        if first || repair {
            self.bootstrap(id, &prefix, settings, repair)?;
        }
        if first || repair || (check_services && fs::read(&marker)? != b"arm-995-1") {
            atomic_file(&marker, if self.is_arm() { b"arm-995-1" } else { b"1" })?;
        }
        let activity = if self.active(id)? {
            Activity::Running
        } else {
            Activity::Idle
        };
        if activity == Activity::Running
            && (!fs::read_to_string(prefix.join(".arc-display"))
                .is_ok_and(|dpi| dpi == settings.dpi.to_string())
                || !fs::read_to_string(prefix.join(".arc-graphics"))
                    .is_ok_and(|backend| backend == format!("{:?}", settings.renderer)))
        {
            return fail("画面设置已改变，请先退出环境中的程序再启动。");
        }
        self.display(id, &prefix, settings)?;
        if self.is_arm() {
            let backend = format!("{:?}", settings.renderer);
            if activity == Activity::Idle
                && !fs::read_to_string(prefix.join(".arc-graphics")).is_ok_and(|s| s == backend)
            {
                atomic_file(&prefix.join(".arc-graphics"), backend.as_bytes())?;
            }
            return Ok(());
        }
        self.deploy_pe(&prefix, activity)?;
        self.deploy(&prefix, settings.renderer, activity)
    }
    pub(crate) fn display(&self, id: &str, prefix: &Path, settings: Settings) -> Result<()> {
        let dpi = settings.dpi;
        let marker = prefix.join(".arc-display");
        let key = dpi.to_string();
        if fs::read_to_string(&marker).is_ok_and(|v| v == key) {
            return Ok(());
        }
        let retina = if dpi == 96 { "N" } else { "Y" };
        // If either registry write or the server restart fails, the previous
        // scale is no longer trustworthy even if the user switches back.
        atomic_file(&marker, b"pending")?;
        for (path, name, ty, value) in [
            (
                r"HKCU\Software\Wine\Mac Driver",
                "RetinaMode",
                "REG_SZ",
                retina,
            ),
            (
                r"HKCU\Control Panel\Desktop",
                "LogPixels",
                "REG_DWORD",
                key.as_str(),
            ),
        ] {
            let mut cmd = self.command(id, settings, "wine64")?;
            cmd.args([
                "reg.exe", "add", path, "/v", name, "/t", ty, "/d", value, "/f",
            ]);
            wait(cmd, 40)?;
        }
        // Wine reads RetinaMode at driver initialization. Let this server exit
        // before any game starts, otherwise the old scale survives the write.
        wait(self.command(id, settings, "wineserver")?.tap_arg("-w"), 40)?;
        atomic_file(&marker, key.as_bytes())
    }
    pub(crate) fn deploy(
        &self,
        prefix: &Path,
        renderer: Renderer,
        activity: Activity,
    ) -> Result<()> {
        let marker = prefix.join(".arc-graphics");
        let key = format!("{renderer:?}");
        let mut files = Vec::with_capacity(6);
        let base = prefix.canonicalize()?;
        for (bits, folder, arch) in [
            ("x64", "system32", "x86_64-windows"),
            ("x32", "syswow64", "i386-windows"),
        ] {
            let system = prefix.join("drive_c/windows").join(folder);
            if system.is_symlink() || !system.canonicalize()?.starts_with(&base) {
                return fail("Windows 系统目录指向环境外部，未写入图形组件。");
            }
            for name in ["d3d11.dll", "d3d10core.dll", "dxgi.dll"] {
                let origin = match renderer {
                    Renderer::Dxmt => self.rt.join("DXMT").join(bits),
                    Renderer::Dxvk if name != "dxgi.dll" => self.rt.join("DXVK").join(bits),
                    _ => self.rt.join("Wine/lib/wine").join(arch),
                }
                .join(name);
                files.push((origin, system.join(name)));
            }
        }
        if fs::read_to_string(&marker).is_ok_and(|s| s == key)
            && files.iter().all(|(_, dst)| {
                dst.symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0)
            })
        {
            return Ok(());
        }
        if activity == Activity::Running {
            return fail("请退出环境中的程序，弧光会在下次启动时修复图形组件。");
        }
        // Stage both architectures before changing either one. Interrupted
        // publishes never leave a marker advertising a complete installation.
        let stage = prefix.join(format!(".graphics-{}", stamp()));
        fs::create_dir(&stage)?;
        let result = (|| -> Result<()> {
            for (i, (src, _)) in files.iter().enumerate() {
                if fs::copy(src, stage.join(i.to_string()))
                    .map_err(|e| format!("图形组件复制失败 · {} · {e}", src.display()))?
                    == 0
                {
                    return fail("图形组件为空，请检查运行库。");
                }
            }
            atomic_file(&marker, b"pending")?;
            for (i, (_, dst)) in files.iter().enumerate() {
                fs::rename(stage.join(i.to_string()), dst)?;
            }
            atomic_file(&marker, key.as_bytes())
        })();
        if let Err(e) = fs::remove_dir_all(stage) {
            eprintln!("图形组件暂存目录清理失败 · {e}");
        }
        result
    }
    pub fn launch(
        &self,
        id: &str,
        settings: Settings,
        exe: &Path,
        args: &[String],
    ) -> Result<Child> {
        if pe_arch(exe).is_none() {
            return fail("找不到可运行的 x86 / x64 Windows EXE");
        }
        let mut cmd = self.command(id, settings, "wine64")?;
        cmd.current_dir(exe.parent().ok_or("程序目录无效")?)
            .arg(exe)
            .args(args);
        Ok(cmd.spawn()?)
    }
}
trait Argument {
    fn tap_arg(self, arg: &str) -> Self;
}
impl Argument for Command {
    fn tap_arg(mut self, arg: &str) -> Self {
        self.arg(arg);
        self
    }
}
