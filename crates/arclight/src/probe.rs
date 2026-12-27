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

fn measured(text: &str, mode: &str, frames: u32) -> Option<Value> {
    let record = text
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("ArcReplay: "))?;
    let data: Value = serde_json::from_str(record).ok()?;
    if data["mode"] != mode
        || data["arch"] != 64
        || data["frames"] != frames
        || data["actors"] != 4096
        || data["jobs"] != 12
    {
        return None;
    }
    let pixels = mode != "cpu";
    if (data["width"].as_u64()?, data["height"].as_u64()?)
        != (if pixels { (1792, 1008) } else { (0, 0) })
    {
        return None;
    }
    for name in ["state", "geometry", "pixels"] {
        let hash = data[name].as_str()?;
        if hash.len() != 8
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || (name == "state" || pixels) && hash == "00000000"
        {
            return None;
        }
    }
    let elapsed = data["seconds"].as_f64()?;
    let fps = data["fps"].as_f64()?;
    if elapsed <= 0.0 || fps <= 0.0 || (elapsed * fps - f64::from(frames)).abs() > 0.1 {
        return None;
    }
    let mut previous = 0.;
    for q in ["p50", "p95", "p99", "p999"] {
        let ms = data[q].as_f64()?;
        if ms < previous {
            return None;
        }
        previous = ms;
    }
    if data["low1"].as_f64()? <= 0.0
        || data["over16"].as_u64()? > data["over8"].as_u64()?
        || data["over8"].as_u64()? > u64::from(frames)
    {
        return None;
    }
    Some(data)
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
    pub fn replay(&self, mode: &str, frames: u32) -> Result<Value> {
        if !matches!(mode, "cpu" | "offscreen" | "present") || !(60..=120_000).contains(&frames) {
            return fail("请指定 cpu、offscreen 或 present，帧数为 60 至 120000。");
        }
        let settings = self.setting("graphics");
        if mode != "cpu" && settings.renderer == crate::runtime::Renderer::Wine {
            return fail("D3D11 模拟需要选择 DXMT 或 DXVK。");
        }
        self.prepare("graphics")?;
        let mut cmd = self.engine.command("graphics", settings, "wine64")?;
        cmd.arg(self.engine.resources.join("ArcRun.exe"))
            .arg(frames.to_string())
            .arg(format!("--{mode}"));
        let (status, output) = self.engine.capture_for(
            cmd,
            if mode == "present" {
                u64::from(frames) / 20 + 60
            } else {
                240
            },
        )?;
        if !status.success() {
            return fail("模拟提前结束，未记录不完整的结果。");
        }
        let mut report =
            measured(&output, mode, frames).ok_or("模拟数据未通过校验，请查看图形测试日志。")?;
        report["host"] = json!(if self.engine.is_arm() {
            "arm64"
        } else {
            "x86_64"
        });
        report["renderer"] = serde_json::to_value(settings.renderer)?;
        Ok(report)
    }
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
    fn reject_partial_or_inconsistent_simulations() {
        let report = r#"ArcReplay: {"mode":"offscreen","arch":64,"actors":4096,"jobs":12,"frames":2400,"width":1792,"height":1008,"seconds":2.0,"fps":1200,"p50":0.8,"p95":1.2,"p99":1.6,"p999":1.9,"low1":500,"over8":1,"over16":0,"state":"1234abcd","geometry":"271afca0","pixels":"fcbad129"}"#;
        assert!(measured(report, "offscreen", 2400).is_some());
        assert!(measured(report, "cpu", 2400).is_none());
        assert!(measured(report, "offscreen", 2401).is_none());
        for invalid in [
            report.replace("1200", "1500"),
            report.replace("1.6", "0.4"),
            report.replace("fcbad129", "00000000"),
        ] {
            assert!(measured(&invalid, "offscreen", 2400).is_none());
        }
    }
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
