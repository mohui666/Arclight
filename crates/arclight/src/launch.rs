//! Read only Steam's launch status for a request initiated by this instance.
//! Ignore everything before the request. Never pass a raw log line to the UI.
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct Watch {
    title_id: u32,
    log: PathBuf,
    offset: u64,
    requested: Instant,
}

fn phase(text: &str, id: u32) -> Option<&'static str> {
    let label = format!("GameAction [AppID {id},");
    let tail = text.lines().rev().find_map(|line| {
        let (_, line) = line.split_once(&label)?;
        line.split_once(" : LaunchApp ").map(|p| p.1)
    });
    let Some(tail) = tail else {
        return Some("等待 Steam 响应");
    };
    if tail.starts_with("waiting for user response") {
        return Some("请查看 Steam 确认窗口");
    }
    if tail.starts_with("failed") || tail.starts_with("canceled") || tail.starts_with("cancelled") {
        return None;
    }
    Some(
        match tail
            .strip_prefix("changed task to ")
            .and_then(|s| s.split_ascii_whitespace().next())
        {
            Some("Completed" | "Failed" | "Canceled" | "Cancelled") => return None,
            Some("CheckShaderDepotManifest") => "检查着色器",
            Some("DownloadingDepots" | "UpdatingApp") => "更新游戏文件",
            Some("RunningInstallScript") => "安装运行组件",
            Some("SynchronizingCloud") => "同步云存档",
            Some("SynchronizingStats") => "同步游戏数据",
            Some("CreatingProcess" | "WaitingGameWindow") => "等待游戏窗口",
            _ => "正在启动",
        },
    )
}

impl Watch {
    pub fn new(client: &Path, title_id: u32) -> Self {
        let log = client.join("logs/console_log.txt");
        let offset = fs::metadata(&log).map_or(0, |m| m.len());
        Self {
            title_id,
            log,
            offset,
            requested: Instant::now(),
        }
    }
    pub fn state(&self) -> Option<Value> {
        if self.requested.elapsed() > Duration::from_secs(600) {
            return None;
        }
        let mut bytes = Vec::new();
        if let Ok(mut f) = File::open(&self.log) {
            let end = f.metadata().ok()?.len();
            let from = if end < self.offset { 0 } else { self.offset };
            f.seek(SeekFrom::Start(from.max(end.saturating_sub(131072))))
                .ok()?;
            f.take(131072).read_to_end(&mut bytes).ok()?;
        }
        let phase = phase(&String::from_utf8_lossy(&bytes), self.title_id)?;
        Some(json!({"id":format!("steam-{}",self.title_id),"phase":phase}))
    }
}

#[cfg(test)]
mod tests {
    use super::phase;
    #[test]
    fn only_requested_game_and_no_raw_arguments() {
        let cloud = "GameAction [AppID 72, ActionID 1] : LaunchApp changed task to SynchronizingCloud with \"\"\r\n";
        let wait = "GameAction [AppID 720, ActionID 3] : LaunchApp waiting for user response to ShowGameArgs \"private data\"\n";
        let both = format!("{cloud}{wait}");
        assert_eq!(phase(&both, 72), Some("同步云存档"));
        assert_eq!(phase(&both, 720), Some("请查看 Steam 确认窗口"));
        assert_eq!(phase(&both, 7), Some("等待 Steam 响应"));
        assert_eq!(
            phase(
                &format!(
                    "{both}GameAction [AppID 72, ActionID 1] : LaunchApp changed task to Completed with \"\""
                ),
                72
            ),
            None
        );
    }
}
