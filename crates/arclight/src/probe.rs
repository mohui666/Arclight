//! A packaged Windows executable exercises the actual graphics path.
//! The timer reports presented frames (VSync on), not an uncapped GPU score.
use crate::{Library, Result, fail, runtime::Runtime};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    process::Child,
};

const FRAMES: u32 = 900;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Interactive,
    Benchmark,
}

fn result(text: &str) -> Option<Value> {
    for line in text.lines().rev() {
        let Some(line) = line.strip_prefix("ArcRun: ") else {
            continue;
        };
        let field = |key: &str| {
            line.split_ascii_whitespace()
                .find_map(|pair| pair.strip_prefix(key))
        };
        let Some(frames) = field("presented=").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if field("limit=").and_then(|v| v.parse().ok()) != Some(FRAMES) {
            continue;
        }
        if frames != FRAMES {
            return None;
        }
        let seconds: f64 = field("seconds=")?.parse().ok()?;
        if seconds.is_finite() && seconds > 0.0 {
            let backend = match field("backend=")? {
                "dxmt" => "DXMT",
                "dxvk" => "DXVK",
                "wine" => "WineD3D",
                _ => continue,
            };
            return Some(
                json!({"frames":frames,"seconds":seconds,"fps":f64::from(frames)/seconds,"backend":backend}),
            );
        }
    }
    None
}

impl Runtime {
    pub fn probe_result(&self) -> Option<Value> {
        let mut log = File::open(self.log("graphics")).ok()?;
        log.seek(SeekFrom::Start(
            log.metadata().ok()?.len().saturating_sub(131072),
        ))
        .ok()?;
        let mut text = vec![];
        log.take(131072).read_to_end(&mut text).ok()?;
        result(&String::from_utf8_lossy(&text))
    }
}

impl Library {
    pub fn probe(&self, mode: Mode) -> Result<Child> {
        if self.setting("graphics").renderer == crate::runtime::Renderer::Wine {
            return fail("Arc Run 需要 D3D11，请在图形测试设置里选择 DXMT 或 DXVK。");
        }
        let path = self.engine.resources.join("ArcRun.exe");
        if !path.is_file() {
            return fail("缺少 ArcRun.exe，请重新构建或安装弧光。");
        }
        self.prepare("graphics")?;
        let settings = self.setting("graphics");
        let backend = serde_json::to_value(settings.renderer)?;
        let args = [
            if mode == Mode::Benchmark { FRAMES } else { 0 }.to_string(),
            backend.as_str().ok_or("未知图形后端")?.to_owned(),
        ];
        self.engine.launch("graphics", settings, &path, &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn benchmark_requires_complete_run() {
        assert!(result("ArcRun: limit=900 presented=900 seconds=15 backend=dxmt\nArcRun: limit=900 presented=100 seconds=2 backend=dxmt").is_none());
        assert!(result("ArcRun: limit=900 presented=234 seconds=4.0 backend=dxmt").is_none());
        assert!(result("ArcRun: limit=900 presented=900 seconds=0 backend=dxmt").is_none());
        let r = result(
            "ArcRun: limit=900 presented=900 seconds=15 backend=dxvk\r\nArcRun: limit=0 presented=55 seconds=1 backend=wine\n",
        );
        assert_eq!(
            r,
            Some(json!({"frames":900,"seconds":15.0,"fps":60.0,"backend":"DXVK"}))
        );
    }
}
