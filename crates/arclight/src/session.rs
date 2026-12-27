//! Wine process lifetime, including Steam updater handoffs and detached games.
//! A locked events file means the owning server is alive. An old trace alone
//! is never a running session.
use crate::{
    Library, Result, fail,
    runtime::{self, Runtime},
    steam::Game,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{File, TryLockError},
    io::{BufRead, BufReader, Read},
    os::unix::fs::OpenOptionsExt,
};

type Live = BTreeMap<u32, (String, u64)>;

// Read a stable snapshot, including starts at the beginning of a very
// long session. Cap each record at the maximum encoded Wine image size.
fn read_events(mut log: impl BufRead) -> Result<Live> {
    let mut live = BTreeMap::new();
    let mut bytes = Vec::new();
    const LIMIT: u64 = 256 * 1024;
    loop {
        bytes.clear();
        let len = log.by_ref().take(LIMIT).read_until(b'\n', &mut bytes)?;
        if len as u64 == LIMIT {
            return fail("进程记录过长，请检查当前环境。");
        }
        let Some(complete) = bytes.strip_suffix(b"\n") else {
            break;
        };
        let Ok(line) = std::str::from_utf8(complete) else {
            continue;
        };
        let mut p = line.splitn(5, '\t');
        let (Some(t), Some(pid), Some(op), Some(_), Some(name)) =
            (p.next(), p.next(), p.next(), p.next(), p.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(time)) = (pid.parse::<u32>(), t.parse::<u64>()) else {
            continue;
        };
        match op {
            "+" => {
                live.insert(pid, (name.to_lowercase(), time));
            }
            "-" => {
                live.remove(&pid);
            }
            _ => {}
        }
    }
    Ok(live)
}
impl Runtime {
    pub fn processes(&self, id: &str) -> Result<BTreeMap<u32, (String, u64)>> {
        self.bottle(id)?;
        let path = self.root.join("Logs").join(format!("{id}.events"));
        if !path.exists() {
            return Ok(BTreeMap::new());
        }
        let file = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        if !file.metadata()?.is_file() {
            return fail("进程记录路径无效。");
        }
        match file.try_lock_shared() {
            Ok(()) => return Ok(BTreeMap::new()),
            Err(TryLockError::Error(e)) => return Err(e.into()),
            Err(TryLockError::WouldBlock) => {}
        }
        let limit = file.metadata()?.len();
        read_events(BufReader::new(file.take(limit)))
    }
    pub fn active(&self, id: &str) -> Result<bool> {
        Ok(!self.processes(id)?.is_empty())
    }

    /// A probe's PE can exit before Wine tears down its service processes.
    /// Give that teardown a bounded grace period. No service name ever
    /// grants permission to enter a busy prefix or terminate a process.
    pub(crate) fn busy_for_probe(&self, id: &str) -> Result<bool> {
        use std::time::{Duration, Instant};
        let until = Instant::now() + Duration::from_secs(6);
        loop {
            let live = self.processes(id)?;
            if live.is_empty() {
                return Ok(false);
            }
            if Instant::now() >= until
                || live.values().any(|(name, _)| {
                    !matches!(
                        name.as_str(),
                        "services.exe"
                            | "winedevice.exe"
                            | "plugplay.exe"
                            | "svchost.exe"
                            | "rpcss.exe"
                            | "explorer.exe"
                            | "conhost.exe"
                            | "tabtip.exe"
                    )
                })
            {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
impl Library {
    /// Both viewport changes and WM_CLOSE require an unambiguous process.
    pub(crate) fn unique_exe(&self, game: &Game) -> Result<String> {
        let bottle = self.prefix(game)?;
        let name = game
            .exe
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .ok_or("无法识别游戏主程序。")?
            .to_lowercase();
        if bottle == "steam"
            && self.catalog()?.iter().any(|other| {
                other.id != game.id
                    && other.imported
                    && self.prefix(other).is_ok_and(|s| s == bottle)
                    && other
                        .exe
                        .as_deref()
                        .and_then(|p| p.file_name())
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.to_lowercase() == name)
            })
        {
            return fail("多款游戏的主程序同名，请在游戏内操作。");
        }
        Ok(name)
    }
    pub(crate) fn game_pid(&self, game: &Game, started: Option<u64>) -> Result<u32> {
        let name = self.unique_exe(game)?;
        let live = self.engine.processes(self.prefix(game)?)?;
        target_pid(&live, &name, started)
    }
    /// Wine's taskkill without /F posts WM_CLOSE to this PID's top-level windows.
    pub fn close_game(&self, game: &Game, started: u64) -> Result<()> {
        let bottle = self.prefix(game)?;
        let pid = self.game_pid(game, Some(started))?;
        let exe = self
            .engine
            .bottle(bottle)?
            .join("drive_c/windows/system32/taskkill.exe");
        let mut cmd = self
            .engine
            .command(bottle, self.setting(bottle), "wine64")?;
        cmd.arg(exe).arg("/pid").arg(pid.to_string());
        runtime::wait(cmd, 15).map_err(|_| "未能向游戏发送正常退出请求，请在游戏内退出。".into())
    }
    pub fn status(&mut self) -> Result<Value> {
        let mut bottles = BTreeMap::new();
        bottles.insert("steam".to_string(), self.engine.processes("steam")?);
        bottles.insert("graphics".to_string(), self.engine.processes("graphics")?);
        for id in self
            .db
            .games
            .values()
            .map(|v| &v.bottle)
            .chain(self.db.settings.keys())
        {
            if !bottles.contains_key(id) {
                bottles.insert(id.clone(), self.engine.processes(id)?);
            }
        }
        let mut out = BTreeMap::new();
        for (id, list) in bottles {
            if list.is_empty() {
                continue;
            }
            let exe = |n: &str| list.values().any(|(s, _)| s == n);
            out.insert(id,json!({"steam":exe("steam.exe"),"helper":exe("steamwebhelper.exe"),"processes":list.values().collect::<Vec<_>>()}));
        }
        if let Some(watch) = &self.watch {
            if let Some(state) = watch.state() {
                if let Some(steam) = out.get_mut("steam") {
                    steam["launch"] = state;
                }
            } else {
                self.watch = None;
            }
        }
        Ok(json!(out))
    }
}
pub(crate) fn target_pid(
    live: &BTreeMap<u32, (String, u64)>,
    name: &str,
    started: Option<u64>,
) -> Result<u32> {
    if !name.ends_with(".exe")
        || matches!(
            name,
            "steam.exe"
                | "steamwebhelper.exe"
                | "steamservice.exe"
                | "explorer.exe"
                | "services.exe"
                | "winedevice.exe"
                | "rpcss.exe"
                | "svchost.exe"
                | "lsass.exe"
                | "plugplay.exe"
        )
    {
        return fail("请通过客户端或环境面板退出。");
    }
    let mut candidates = live.iter().filter(|(_, (exe, _))| exe == name);
    match (candidates.next(), candidates.next()) {
        (Some((&pid, (_, time))), None) if started.is_none_or(|s| s == *time) && pid > 0 => Ok(pid),
        _ => fail("游戏未运行或进程有变化，请刷新后重试。"),
    }
}
#[cfg(test)]
mod tests {
    fn processes(log: &str) -> super::Live {
        super::read_events(log.as_bytes()).unwrap_or_default()
    }
    #[test]
    fn normal_close_only_targets_a_unique_matching_session() {
        let log = "1\t32\t+\t0\tSteam.exe\n2\t41\t+\t0\tDemo.exe\n3\t42\t+\t0\tOther.exe\n3\t43\t+\t0\tOther.exe\n";
        let live = processes(log);
        assert_eq!(super::target_pid(&live, "demo.exe", Some(2)).ok(), Some(41));
        assert_eq!(super::target_pid(&live, "demo.exe", None).ok(), Some(41));
        assert!(super::target_pid(&live, "other.exe", None).is_err());
        for (name, t) in [
            ("steam.exe", 1),
            ("demo.exe", 1),
            ("other.exe", 3),
            ("missing.exe", 3),
        ] {
            assert!(super::target_pid(&live, name, Some(t)).is_err());
        }
    }
    #[test]
    fn updater_relaunch_and_pid_reuse() {
        let live = processes(
            "5\t32\t+\t0\tsteam.exe\n6\t32\t-\t42\tsteam.exe\n8\t44\t+\t0\tSTEAM.EXE\n9\t32\t+\t0\tGame Name.exe\npartial",
        );
        assert_eq!(live.len(), 2);
        assert_eq!(live[&44], ("steam.exe".into(), 8));
        assert_eq!(live[&32], ("game name.exe".into(), 9));
    }
    #[test]
    fn keeps_long_running_clients_and_ignores_partial_exits() {
        let mut log = String::from("2\t1\t+\t0\tSteam.EXE\n");
        let padding = format!("0\t5\t-\t0\t{}\n", "z".repeat(16384));
        for _ in 0..520 {
            log.push_str(&padding);
        }
        log.push_str("3\t1\t-\t0\tsteam.exe");
        assert_eq!(processes(&log).get(&1), Some(&("steam.exe".into(), 2)));
        log.push('\n');
        assert!(processes(&log).is_empty());
        assert!(super::read_events(vec![b'a'; 256 * 1024].as_slice()).is_err());
    }
}
