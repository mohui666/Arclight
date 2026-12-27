use super::{
    Result, fail, fs,
    runtime::{self, Renderer, Runtime, Settings},
    stamp,
    steam::{self, EXE, Game, Origin, STEAM},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Child,
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Db {
    pub steam_roots: BTreeSet<PathBuf>,
    pub games: BTreeMap<String, Local>,
    pub favorites: BTreeSet<String>,
    pub settings: BTreeMap<String, Settings>,
    pub args: BTreeMap<String, Vec<String>>,
    pub windows: BTreeMap<String, [u32; 2]>,
    pub recent: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Local {
    pub title: String,
    pub exe: PathBuf,
    pub bottle: String,
}
pub struct Library {
    pub engine: Runtime,
    pub db: Db,
    pub sources: Vec<PathBuf>,
    pub client: PathBuf,
    pub watch: Option<crate::launch::Watch>,
    last_saved: Vec<u8>,
}
fn load_db(root: &Path) -> Result<(Db, Vec<u8>)> {
    let file = root.join("library.json");
    let data = match fs::read(&file) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Db::default(), Vec::new()));
        }
        Err(e) => return Err(e.into()),
    };
    let db = serde_json::from_slice::<Db>(&data)
        .map_err(|e| format!("游戏库文件无法读取，原文件已保留 {} · {e}", file.display()))?;
    Ok((db, data))
}
impl Library {
    pub fn open(host: runtime::Host) -> Result<Self> {
        Self::from_runtime(Runtime::new(host)?)
    }
    pub fn from_runtime(engine: Runtime) -> Result<Self> {
        let (db, last_saved) = load_db(&engine.root)?;
        let sources = engine.steam_sources(&db.steam_roots);
        let client = engine.bottle("steam")?.join(STEAM);
        Ok(Self {
            engine,
            db,
            sources,
            client,
            watch: None,
            last_saved,
        })
    }
    pub fn reload(&mut self) -> Result<()> {
        (self.db, self.last_saved) = load_db(&self.engine.root)?;
        self.sources = self.engine.steam_sources(&self.db.steam_roots);
        Ok(())
    }
    pub fn add_source(&mut self, root: &Path) -> Result<()> {
        let root = root.canonicalize()?;
        if self.client.canonicalize().is_ok_and(|own| own == root) {
            return fail("弧光的 Steam 目录已在游戏库中。");
        }
        if runtime::pe_arch(&root.join(EXE)).is_none() && !root.join("steamapps").is_dir() {
            return fail("请选择包含 Windows 版 steam.exe 或 steamapps 的目录。");
        }
        if self.sources.contains(&root) {
            return Ok(());
        }
        self.db.steam_roots.insert(root);
        self.save()?;
        self.reload()
    }
    pub fn forget_source(&mut self, root: &Path) -> Result<()> {
        if !self.db.steam_roots.remove(root) {
            return fail("找不到这个外部游戏库。");
        }
        self.save()?;
        self.reload()
    }
    pub fn client_source(&self) -> Option<&Path> {
        self.sources
            .iter()
            .find(|root| root.join(EXE).is_file())
            .map(PathBuf::as_path)
    }
    pub fn save(&mut self) -> Result<()> {
        let result = (|| -> Result<()> {
            let lock = fs::File::options()
                .create(true)
                .write(true)
                .truncate(false)
                .open(self.engine.root.join("library.lock"))?;
            lock.lock()?;
            if load_db(&self.engine.root)?.1 != self.last_saved {
                return fail("游戏库刚被其他进程修改，已重新载入，请重试。");
            }
            let data = serde_json::to_vec_pretty(&self.db)?;
            runtime::atomic_file(&self.engine.root.join("library.json"), &data)?;
            self.last_saved = data;
            Ok(())
        })();
        if result.is_err()
            && let Err(e) = self.reload()
        {
            eprintln!("游戏库重新载入失败 · {e}");
        }
        result
    }
    pub fn catalog(&self) -> Result<Vec<Game>> {
        let mut list = steam::games(&self.client, Origin::Arclight);
        let mut known: BTreeSet<_> = list.iter().filter_map(|game| game.appid).collect();
        for root in &self.sources {
            for game in steam::games(root, Origin::External) {
                if game.appid.is_some_and(|id| known.insert(id)) {
                    list.push(game)
                }
            }
        }
        for (id, local) in &self.db.games {
            let exe = &local.exe;
            list.push(Game {
                id: id.clone(),
                title: local.title.clone(),
                dir: exe.parent().ok_or("本地游戏路径无效")?.to_owned(),
                exe: Some(exe.clone()),
                size: 0,
                appid: None,
                imported: exe.is_file(),
                arch: runtime::pe_arch(exe).unwrap_or("文件缺失").to_owned(),
                unity: steam::is_unity(exe),
            });
        }
        Ok(list)
    }
    pub fn game(&self, id: &str) -> Result<Game> {
        self.catalog()?
            .into_iter()
            .find(|g| g.id == id)
            .ok_or_else(|| "游戏不在库内，请重新扫描。".into())
    }
    pub fn prefix(&self, g: &Game) -> Result<&str> {
        if g.appid.is_some() {
            return Ok("steam");
        }
        self.db
            .games
            .get(&g.id)
            .map(|v| v.bottle.as_str())
            .ok_or_else(|| "未找到游戏环境".into())
    }
    pub fn setting(&self, id: &str) -> Settings {
        self.db
            .settings
            .get(id)
            .copied()
            .unwrap_or_else(|| Settings {
                renderer: if id == "steam" && !self.engine.is_arm() {
                    Renderer::Dxvk
                } else {
                    Renderer::Dxmt
                },
                ..Settings::default()
            })
    }
    pub fn snapshot(&self) -> Result<Value> {
        let settings = ["steam", "graphics"]
            .into_iter()
            .chain(self.db.settings.keys().map(String::as_str))
            .chain(self.db.games.values().map(|g| g.bottle.as_str()))
            .map(|id| (id, self.setting(id)))
            .collect::<BTreeMap<_, _>>();
        Ok(json!({
            "games":self.catalog()?, "db":self.db, "settings":settings,
            "ready":self.engine.ready(), "root":self.engine.root,
            "arm":self.engine.is_arm(), "os":crate::arm::os_major(),
            "onlyArm":cfg!(feature="arm-only"),
            "localRuntime":if self.engine.is_arm() { self.engine.local_source().join("Contents/MacOS/wine").is_file() } else { self.engine.local_source().join("Wine/bin/wine64").is_file() },
            "client":self.client.join(EXE).is_file(), "found":self.client_source().is_some(),
            "steamFont":self.steam_font(),
            "source":self.client_source(),
            "version":env!("CARGO_PKG_VERSION"),
            "probe":self.engine.probe_result()
        }))
    }
    pub fn prepare(&self, id: &str) -> Result<()> {
        self.engine.init(id, self.setting(id))?;
        if id == "steam" && self.client.join(EXE).is_file() {
            let prefix = self.engine.bottle(id)?;
            if !self.engine.active(id)?
                && let Err(e) = steam::support_gl_query(&prefix, &self.engine.resources)
            {
                eprintln!("未能安装 Steam 的 OpenGL 检测依赖 · {e}");
            }
            let service =
                prefix.join("drive_c/Program Files (x86)/Common Files/Steam/SteamService.exe");
            if !service.is_file()
                && !self.engine.active(id)?
                && self.client.join("bin/SteamService.exe").is_file()
            {
                self.install_service()?;
            }
        }
        Ok(())
    }
    /// Use Valve's service installer inside this prefix. Do not copy system.reg
    /// or service configuration from a different Wine installation.
    pub fn install_service(&self) -> Result<()> {
        let bin = self.client.join("bin");
        let exe = bin.join("SteamService.exe");
        if runtime::pe_arch(&exe).is_none() {
            return fail("找不到 Steam 服务程序，请先更新 Windows Steam。");
        }
        let mut install = self
            .engine
            .command("steam", self.setting("steam"), "wine64")?;
        install.current_dir(&bin).arg(exe).arg("/install");
        runtime::wait(install, 90)?;
        let mut query = self
            .engine
            .command("steam", self.setting("steam"), "wine64")?;
        query.args(["sc.exe", "query", "Steam Client Service"]);
        runtime::wait(query, 30)
            .map_err(|e| format!("未能确认 Windows Steam 服务，尝试在 Steam 页面修复。{e}").into())
    }
    pub fn import_client(&self, src: &Path) -> Result<()> {
        if self.engine.active("steam")? {
            return fail("请退出 Windows Steam 后再导入。");
        }
        self.prepare("steam")?;
        steam::import_client(src, &self.client)?;
        if self.client.join("bin/SteamService.exe").is_file() {
            self.install_service()?;
        }
        Ok(())
    }
    pub fn import_game(&self, g: &Game) -> Result<()> {
        if self.engine.active("steam")? {
            return fail("请退出 Windows Steam 后再导入游戏。");
        }
        if g.imported {
            return fail("已经导入。");
        }
        if !self.client.join(EXE).exists() {
            return fail("请先安装 Windows Steam。");
        }
        steam::import_game(g, &self.client)?;
        if let Some(id) = g.appid {
            for source in &self.sources {
                let path = PathBuf::from("appcache/librarycache").join(id.to_string());
                let from = source.join(&path);
                let to = self.client.join(path);
                if from.is_dir() && !to.exists() {
                    fs::create_dir_all(self.client.join("appcache/librarycache"))?;
                    if let Err(e) = runtime::clone_tree(&from, &to) {
                        eprintln!("封面未缓存 · {e}")
                    }
                    break;
                }
            }
        }
        Ok(())
    }
    pub fn steam(&self, game: Option<&Game>) -> Result<Child> {
        let mut args = vec!["-language".to_string(), "schinese".to_string()];
        if let Some(g) = game {
            let id = g.appid.ok_or("缺少 Steam ID")?;
            args.extend(["-applaunch".to_string(), id.to_string()]);
            args.extend(self.db.args.get(&g.id).into_iter().flatten().cloned());
        }
        self.engine.launch(
            "steam",
            self.setting("steam"),
            &self.client.join(EXE),
            &args,
        )
    }
    pub fn steam_exit(&self) -> Result<Child> {
        self.engine.launch(
            "steam",
            self.setting("steam"),
            &self.client.join(EXE),
            &["-shutdown".into()],
        )
    }
    pub fn add(&mut self, exe: &Path, bottle: Option<String>) -> Result<String> {
        let exe = exe.canonicalize()?;
        if runtime::pe_arch(&exe).is_none() {
            return fail("请选择 Windows x86 或 x64 应用程序（.exe）。");
        }
        if let Some((id, _)) = self.db.games.iter().find(|(_, g)| g.exe == exe) {
            return Ok(id.clone());
        }
        let title = exe
            .file_stem()
            .ok_or("文件名无效")?
            .to_string_lossy()
            .to_string();
        let id = format!("game-{:x}", stamp());
        let bottle = bottle.unwrap_or_else(|| id.clone());
        self.engine.bottle(&bottle)?;
        self.db
            .games
            .insert(id.clone(), Local { title, exe, bottle });
        self.save()?;
        Ok(id)
    }
    pub fn play(&mut self, g: &Game) -> Result<Child> {
        if !g.imported {
            return fail("请先导入或重新定位游戏。");
        }
        let prefix = self.prefix(g)?;
        self.prepare(prefix)?;
        let child = if let Some(appid) = g.appid {
            let watch = crate::launch::Watch::new(&self.client, appid);
            let child = self.steam(Some(g))?;
            self.watch = Some(watch);
            child
        } else {
            let path = g
                .exe
                .as_deref()
                .ok_or("无法自动定位主程序，请使用 Steam 启动。")?;
            let args = self
                .db
                .args
                .get(&g.id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            self.engine
                .launch(prefix, self.setting(prefix), path, args)?
        };
        self.db.recent.retain(|i| i != &g.id);
        self.db.recent.insert(0, g.id.clone());
        self.db.recent.truncate(30);
        if let Err(e) = self.save() {
            eprintln!("无法保存最近启动 · {e}")
        }
        Ok(child)
    }
}
