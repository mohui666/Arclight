//! Discover installed Windows libraries without reading Steam credentials.
//! Import client binaries and complete manifests using independent APFS clones.
use crate::{Result, fail, runtime::clone_tree};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

pub const STEAM: &str = "drive_c/Program Files (x86)/Steam";
pub const EXE: &str = "steam.exe";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Arclight,
    External,
}

#[derive(Debug, Clone, Serialize)]
pub struct Game {
    pub id: String,
    pub title: String,
    pub size: u64,
    pub dir: PathBuf,
    pub exe: Option<PathBuf>,
    pub appid: Option<u32>,
    pub imported: bool,
    pub arch: String,
    pub unity: bool,
}
pub fn is_unity(exe: &Path) -> bool {
    exe.parent()
        .zip(exe.file_stem())
        .is_some_and(|(dir, stem)| {
            dir.join("UnityPlayer.dll").is_file()
                && dir
                    .join(format!("{}_Data", stem.to_string_lossy()))
                    .is_dir()
        })
}

/// Some clients ship SDL3 plus an older 32-bit OpenGL probe which still
/// imports SDL2. Install the fallback in this prefix's 32-bit directory.
/// Never overwrite an existing file or write into the Steam client itself.
pub fn support_gl_query(prefix: &Path, resources: &Path) -> Result<()> {
    let client = prefix.join(STEAM);
    let bin = client.join("bin");
    let query = bin.join("gldriverquery.exe");
    let sys = prefix.join("drive_c/windows/syswow64");
    let dll = "SDL2.dll";
    if [&client, &bin, &sys]
        .iter()
        .any(|dir| dir.join(dll).symlink_metadata().is_ok())
        || query.is_symlink()
        || crate::runtime::pe_arch(&query) != Some("x86")
    {
        return Ok(());
    }
    let mut bytes = Vec::new();
    fs::File::open(&query)?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    if !bytes
        .windows(9)
        .any(|s| s.eq_ignore_ascii_case(b"SDL2.dll\0"))
    {
        return Ok(());
    }
    if sys.is_symlink() || !sys.canonicalize()?.starts_with(prefix.canonicalize()?) {
        return fail("Windows 系统目录指向环境外部，已跳过图形检测依赖。");
    }
    let stage = sys.join(format!(".arc-sdl-{}", crate::stamp()));
    let data = fs::read(resources.join(dll))?;
    crate::runtime::atomic_file(&stage, &data)?;
    let install = fs::hard_link(&stage, sys.join(dll));
    fs::remove_file(&stage)?;
    match install {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e.into()),
    }
}
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| e.path())
        .collect();
    paths.sort();
    paths
}
pub fn sources(home: &Path, custom: &std::collections::BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let mut roots: Vec<_> = custom.iter().filter(|dir| dir.is_dir()).cloned().collect();
    for sub in [
        "Library/Containers/com.franke.Whisky/Bottles",
        "Library/Containers/com.isaacmarovitz.Whisky/Bottles",
        "Library/Application Support/CrossOver/Bottles",
    ] {
        for bottle in files(&home.join(sub)) {
            let s = bottle.join(STEAM);
            if s.join(EXE).is_file() && !roots.contains(&s) {
                roots.push(s)
            }
        }
    }
    roots
}

fn component(name: &str) -> bool {
    !name.contains(['/', '\\', ':', '\0'])
        && matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
}
fn field<'a>(acf: &'a str, k: &str) -> Option<&'a str> {
    acf.lines().find_map(|line| {
        let mut parts = line.trim().split('"');
        if !parts.next()?.is_empty()
            || !parts.next()?.eq_ignore_ascii_case(k)
            || !parts.next()?.trim().is_empty()
        {
            return None;
        }
        let value = parts.next()?;
        parts.next()?;
        Some(value)
    })
}
fn manifest(path: &Path, origin: Origin) -> Option<Game> {
    let stem = path.file_stem()?.to_str()?.strip_prefix("appmanifest_")?;
    if path.extension()? != "acf" || path.metadata().ok()?.len() > 4 * 1024 * 1024 {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let id = field(&text, "appid")?.parse::<u32>().ok()?;
    if id == 0
        || id.to_string() != stem
        || field(&text, "StateFlags")?.parse::<u32>().ok()? & 4 == 0
    {
        return None;
    }
    let title = field(&text, "name")?.to_owned();
    let sub = field(&text, "installdir")?;
    if !component(sub) || title.is_empty() {
        return None;
    }
    let dir = path.parent()?.join("common").join(sub);
    if !dir.is_dir() || dir.is_symlink() {
        return None;
    }
    let exe = find_exe(&dir);
    let unity = exe.as_deref().is_some_and(is_unity);
    let arch = exe
        .as_deref()
        .and_then(crate::runtime::pe_arch)
        .unwrap_or("Windows")
        .to_owned();
    Some(Game {
        id: format!("steam-{id}"),
        title,
        size: field(&text, "SizeOnDisk")
            .and_then(|v| v.parse().ok())
            .unwrap_or_default(),
        dir,
        exe,
        appid: Some(id),
        imported: origin == Origin::Arclight,
        arch,
        unity,
    })
}
pub fn games(steam: &Path, origin: Origin) -> Vec<Game> {
    let apps = steam.join("steamapps");
    if apps.is_symlink() || apps.join("common").is_symlink() {
        return Vec::new();
    }
    files(&apps)
        .iter()
        .filter_map(|p| manifest(p, origin))
        .collect()
}
pub fn find_exe(dir: &Path) -> Option<PathBuf> {
    let mut best = None;
    let mut score = 0;
    for path in files(dir) {
        let name = path
            .file_name()?
            .to_str()
            .unwrap_or_default()
            .to_lowercase();
        if !name.ends_with(".exe")
            || ["crash", "unins", "setup", "install", "redist", "reporter"]
                .iter()
                .any(|n| name.contains(n))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|p| p.to_str()) else {
            continue;
        };
        let weight = if dir.join(format!("{stem}_Data")).is_dir() {
            u64::MAX
        } else {
            path.metadata().map(|m| m.len()).unwrap_or(0)
        };
        if weight > score && crate::runtime::pe_arch(&path).is_some() {
            score = weight;
            best = Some(path);
        }
    }
    best
}
/// Reject a symlink at any depth before publishing a clone. In particular the
/// original game or Steam user directory must never become a writable target.
/// Wine's own libraries have a different layout and don't use this check.
fn check_copy(root: &Path) -> Result<()> {
    let mut queue = vec![root.to_owned()];
    while let Some(path) = queue.pop() {
        for item in fs::read_dir(path)? {
            let item = item?;
            let kind = item.file_type()?;
            if kind.is_dir() {
                queue.push(item.path());
            } else if !kind.is_file() {
                return fail(&format!(
                    "独立副本不能包含链接或特殊文件 · {}",
                    item.path().strip_prefix(root)?.display()
                ));
            }
        }
    }
    Ok(())
}
fn import_lock(parent: &Path) -> Result<fs::File> {
    let lock = fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(parent.join(".arclight-import.lock"))?;
    lock.try_lock()
        .map_err(|_| "另一个进程正在导入，请稍后再试。")?;
    Ok(lock)
}
pub fn import_client(source: &Path, dest: &Path) -> Result<()> {
    let parent = dest.parent().ok_or("Steam 路径错误")?;
    fs::create_dir_all(parent)?;
    let _lock = import_lock(parent)?;
    if dest.symlink_metadata().is_ok() {
        return fail("Steam 目录已存在，已保留原文件。");
    }
    if source.is_symlink()
        || source.join(EXE).is_symlink()
        || crate::runtime::pe_arch(&source.join(EXE)).is_none()
    {
        return fail("没有找到 Windows 版 steam.exe");
    }
    let partial = parent.join(format!(".arc-client-{}", crate::stamp()));
    fs::create_dir(&partial)?;
    let copy = || -> Result<()> {
        for path in files(source) {
            let Some(name) = path.file_name() else {
                continue;
            };
            let lower = name.to_string_lossy().to_ascii_lowercase();
            let folder = matches!(
                lower.as_str(),
                "bin"
                    | "clientui"
                    | "controller_base"
                    | "friends"
                    | "graphics"
                    | "package"
                    | "public"
                    | "resource"
                    | "steam"
                    | "steamui"
                    | "tenfoot"
                    | "win64"
            );
            let binary = [
                ".exe",
                ".dll",
                ".json",
                ".signatures",
                ".dll.crypt",
                ".dll.md5",
                ".css",
                ".html",
                ".doc",
            ]
            .iter()
            .any(|ext| lower.ends_with(ext));
            if (folder && path.is_dir()) || (binary && path.is_file()) {
                clone_tree(&path, &partial.join(name))?;
            }
        }
        if !partial.join(EXE).is_file() {
            return fail("Steam 程序复制失败");
        }
        check_copy(&partial)?;
        fs::rename(&partial, dest)?;
        Ok(())
    };
    let outcome = copy();
    if outcome.is_err() {
        fs::remove_dir_all(partial)?
    }
    outcome
}
pub fn import_game(source: &Game, dest: &Path) -> Result<()> {
    let id = source.appid.ok_or("缺少 AppID")?;
    let apps = dest.join("steamapps");
    let common = apps.join("common");
    if dest.is_symlink() || apps.is_symlink() || common.is_symlink() {
        return fail("Steam 目标目录是链接，已取消导入。");
    }
    fs::create_dir_all(&common)?;
    let _lock = import_lock(&apps)?;
    let name = source.dir.file_name().ok_or("找不到游戏目录")?;
    let target = common.join(name);
    let acf = format!("appmanifest_{id}.acf");
    let original = source
        .dir
        .parent()
        .and_then(Path::parent)
        .ok_or("游戏路径无效")?
        .join(&acf);
    if target.symlink_metadata().is_ok() || apps.join(&acf).symlink_metadata().is_ok() {
        return fail("目标已有游戏文件，未覆盖。请在 Steam 中验证完整性。");
    }
    let stage = apps.join(format!(".import-{id}-{}", crate::stamp()));
    fs::create_dir(&stage)?;
    let copy = || -> Result<()> {
        clone_tree(&source.dir, &stage.join("game"))?;
        check_copy(&stage.join("game"))?;
        // Keep depot and build metadata, discard the previous user's Steam ID.
        if !original.symlink_metadata()?.is_file() || original.metadata()?.len() > 4 * 1024 * 1024 {
            return fail("游戏清单已发生变化，请刷新后重试。");
        }
        let text = fs::read_to_string(&original)?;
        let stripped = text
            .lines()
            .filter(|l| field(l, "LastOwner").is_none())
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(stage.join(&acf), stripped)?;
        fs::rename(stage.join("game"), &target)?;
        // hard_link fails if Steam created the manifest during the copy.
        // The staging link is removed by the final cleanup below.
        if let Err(err) = fs::hard_link(stage.join(&acf), apps.join(&acf)) {
            fs::rename(&target, stage.join("game"))?;
            return Err(err.into());
        }
        Ok(())
    };
    let outcome = copy();
    fs::remove_dir_all(stage)?;
    outcome
}
pub fn image(path: &Path) -> Option<String> {
    if path.is_symlink() {
        return None;
    }
    let mut raw = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(8_388_609)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > 8_388_608 {
        return None;
    }
    let kind = if raw.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpeg"
    } else if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if raw.starts_with(b"RIFF") && raw.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        return None;
    };
    Some(format!("data:image/{kind};base64,{}", STANDARD.encode(raw)))
}
pub fn artwork<'a>(
    roots: impl IntoIterator<Item = &'a PathBuf>,
    id: u32,
    kind: &str,
) -> Option<String> {
    let names: &[&str] = match kind {
        "hero" => &["library_hero", "library_header", "header"],
        "cover" => &[
            "library_header",
            "header",
            "library_hero",
            "library_capsule",
            "library_600x900",
        ],
        "logo" => &["logo"],
        _ => return None,
    };
    for root in roots {
        let base = root.join("appcache/librarycache");
        let dir = base.join(id.to_string());
        let mut all = files(&dir);
        for sub in files(&dir).iter().filter(|p| p.is_dir()).take(64) {
            all.extend(files(sub))
        }
        for stem in names {
            for lang in ["_schinese", "", "_tchinese", "_english"] {
                let pattern = format!("{stem}{lang}");
                for p in &all {
                    if p.file_stem().and_then(|s| s.to_str()) == Some(&pattern)
                        && let Some(url) = image(p)
                    {
                        return Some(url);
                    }
                }
                if let Some(url) = image(&base.join(format!("{id}_{pattern}.jpg"))) {
                    return Some(url);
                }
            }
        }
    }
    None
}
