//! Inspect a running Windows window, independent of desktop DPI. A saved
//! size is applied once to a freshly launched Unity game after its splash.
use crate::{
    Library, Result, fail,
    runtime::{Runtime, Settings},
    session::target_pid,
    steam::Game,
};
use serde::{Deserialize, Serialize};
use std::{
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Debug, PartialEq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub screen: [u32; 2],
    pub work: [u32; 2],
    pub resize: bool,
}

fn parse(raw: &str) -> Option<Viewport> {
    let mut values = raw.strip_prefix("Viewport: ")?.split_ascii_whitespace();
    let mut next = || values.next()?.parse::<u32>().ok();
    let (width, height, dpi) = (next()?, next()?, next()?);
    let screen = [next()?, next()?];
    let work = [next()?, next()?];
    let resize = match next()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    (values.next().is_none()
        && (48..=1536).contains(&dpi)
        && [width, height, screen[0], screen[1], work[0], work[1]]
            .into_iter()
            .all(|n| (1..=65535).contains(&n))
        && work[0] <= screen[0]
        && work[1] <= screen[1])
        .then_some(Viewport {
            width,
            height,
            dpi,
            screen,
            work,
            resize,
        })
}

#[derive(Deserialize, Debug)]
pub struct Change {
    pub started: Option<u64>,
    pub size: Option<[u32; 2]>,
    #[serde(default)]
    pub remember: bool,
}
fn validate([w, h]: [u32; 2]) -> Result<()> {
    if !(640..=16384).contains(&w) || !(360..=16384).contains(&h) {
        return fail("窗口大小无效，请选择可用尺寸。");
    }
    Ok(())
}

impl Runtime {
    fn viewport(
        &self,
        id: &str,
        settings: Settings,
        pid: u32,
        size: Option<[u32; 2]>,
        wait: bool,
    ) -> Result<Viewport> {
        let mut cmd = self.command(id, settings, "wine64")?;
        cmd.arg(self.resources.join(if self.is_arm() {
            "ArcWindowArm.exe"
        } else {
            "ArcWindow.exe"
        }))
        .arg(pid.to_string());
        if let Some([w, h]) = size {
            validate([w, h])?;
            cmd.arg(w.to_string()).arg(h.to_string());
            if wait {
                cmd.arg("1");
            }
        }
        let (status, raw) = self.capture(cmd)?;
        match status.code() {
            Some(0) => {
                let view = parse(&raw).ok_or("无法读取窗口尺寸。")?;
                if size.is_some_and(|s| s != [view.width, view.height] || !view.resize) {
                    return fail("游戏未接受这个尺寸。请使用游戏内的画面设置。");
                }
                Ok(view)
            }
            Some(3) => fail("没有可见的游戏窗口。请等到菜单出现，或先还原最小化的窗口。"),
            Some(4) => fail("只支持普通 Unity 窗口。全屏或最大化时请在游戏内调整。"),
            Some(6) => fail("窗口超出当前屏幕的可用范围，请选择更小的尺寸。"),
            Some(9) => fail("游戏还原了窗口大小。请在游戏内调整。"),
            _ => fail("暂时无法访问游戏窗口，请稍后重试。"),
        }
    }
}

impl Library {
    pub fn viewport(&mut self, game: &Game, change: Change) -> Result<Viewport> {
        if change.size.is_some() && !game.unity {
            return fail("请在游戏内调整画面设置。");
        }
        let pid = self.game_pid(game, change.started)?;
        let prefix = self.prefix(game)?;
        let mut view =
            self.engine
                .viewport(prefix, self.setting(prefix), pid, change.size, false)?;
        view.resize &= game.unity;
        if change.remember
            && let Some(size) = change.size
        {
            self.save_window(game, Some(size))?;
        }
        Ok(view)
    }
    pub fn save_window(&mut self, game: &Game, size: Option<[u32; 2]>) -> Result<()> {
        if let Some(size) = size {
            validate(size)?;
            if !game.imported || !game.unity {
                return fail("仅支持已安装的 Unity 游戏。");
            }
            self.unique_exe(game)?;
            self.db.windows.insert(game.id.clone(), size);
        } else {
            self.db.windows.remove(&game.id);
        }
        self.save()
    }
    pub fn window_plan(&self, game: &Game) -> Result<Option<Plan>> {
        let Some(&size) = self.db.windows.get(&game.id).filter(|_| game.unity) else {
            return Ok(None);
        };
        validate(size)?;
        let id = self.prefix(game)?;
        let name = self.unique_exe(game)?;
        if self.engine.processes(id)?.values().any(|(n, _)| n == &name) {
            return fail("游戏已经在运行。");
        }
        Ok(Some(Plan {
            engine: self.engine.clone(),
            id: id.to_owned(),
            name,
            size,
            settings: self.setting(id),
        }))
    }
}

pub struct Plan {
    engine: Runtime,
    id: String,
    settings: Settings,
    name: String,
    size: [u32; 2],
}
impl Plan {
    pub fn apply(self) -> Result<Viewport> {
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(120) {
            let list = self.engine.processes(&self.id)?;
            if list.values().any(|(n, _)| n == &self.name) {
                let pid = target_pid(&list, &self.name, None)?;
                return self
                    .engine
                    .viewport(&self.id, self.settings, pid, Some(self.size), true);
            }
            if list.is_empty() && begin.elapsed() > Duration::from_secs(15) {
                break;
            }
            thread::sleep(Duration::from_millis(450));
        }
        fail("本次未等到游戏窗口。进入游戏后可手动调整。")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_client_and_desktop() {
        let text = "Viewport: 960 540 192 2940 1912 2940 1716 1\r\n";
        assert_eq!(
            parse(text),
            Some(Viewport {
                width: 960,
                height: 540,
                dpi: 192,
                screen: [2940, 1912],
                work: [2940, 1716],
                resize: true
            })
        );
        for malformed in [
            text.replace("960", "-500"),
            text.replace("192 ", "0 "),
            text.replace("1716", "2000"),
            text.replace(" 1\r", " 2\r"),
            format!("{text}0"),
        ] {
            assert!(parse(&malformed).is_none());
        }
    }
    #[test]
    fn only_bounded_dimensions() {
        assert!(validate([640, 360]).is_ok());
        assert!(validate([2560, 1440]).is_ok());
        assert!(validate([0, 1080]).is_err());
        assert!(validate([1920, 65535]).is_err());
    }
}
