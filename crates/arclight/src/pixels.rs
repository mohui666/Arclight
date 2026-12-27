//! Run two DPI-aware Windows clients. Each one writes exactly one report into
//! its own anonymous file. Never pick up stale output from a bottle's log.
use crate::{
    Library, Result, fail,
    runtime::{Renderer, Settings},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
struct Reading {
    arch: u32,
    api: u32,
    feature: u32,
    dpi: u32,
    width: u32,
    height: u32,
    pixels: u32,
    mismatch: u32,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub passed: bool,
    renderer: Renderer,
    requested: u16,
    readings: [Reading; 2],
}

fn parse(text: &str, arch: u32, api: u32) -> Option<Reading> {
    let mut fields = text.strip_prefix("Pixels: ")?.split_ascii_whitespace();
    let mut number =
        |prefix: &str, radix| u32::from_str_radix(fields.next()?.strip_prefix(prefix)?, radix).ok();
    let r = Reading {
        arch: number("arch=", 10)?,
        api: number("api=", 10)?,
        feature: number("feature=", 16)?,
        dpi: number("dpi=", 10)?,
        width: number("width=", 10)?,
        height: number("height=", 10)?,
        pixels: number("pixels=", 10)?,
        mismatch: number("mismatch=", 10)?,
    };
    (fields.next().is_none()
        && r.arch == arch
        && r.api == api
        && (api == 9 || r.feature >= 0xa000)
        && (1..=8192).contains(&r.width)
        && (1..=8192).contains(&r.height)
        && r.width * r.height == r.pixels
        && r.mismatch <= r.pixels
        && r.dpi > 0)
        .then_some(r)
}

impl Report {
    fn combine(settings: Settings, readings: [Reading; 2]) -> Self {
        let passed = readings.iter().all(|r| {
            r.mismatch == 0
                && r.dpi == u32::from(settings.dpi)
                && r.width == readings[0].width
                && r.height == readings[0].height
        });
        Self {
            passed,
            renderer: settings.renderer,
            requested: settings.dpi,
            readings,
        }
    }
}

impl Library {
    pub fn pixels(&self, id: &str) -> Result<Report> {
        let settings = self.setting(id);
        self.engine.bottle(id)?;
        if self.engine.busy_for_probe(id)? {
            return fail("请先退出这个环境里的客户端和游戏，再检测清晰度。");
        }
        // Do not run a Steam service installer or touch account configuration.
        self.engine.init(id, settings)?;
        let run = |arch| -> Result<Reading> {
            let exe = self.engine.resources.join(format!("ArcPixel{arch}.exe"));
            if !exe.is_file() {
                return fail("缺少清晰度检测程序，请重新构建或安装弧光。");
            }
            let mut cmd = self.engine.command(id, settings, "wine64")?;
            cmd.arg(exe);
            let api = if settings.renderer == Renderer::Wine {
                cmd.arg("--d3d9");
                9
            } else {
                11
            };

            let (status, text) = self.engine.capture(cmd)?;
            if let Some(r) = parse(&text, arch, api)
                && status.code() == Some(i32::from(r.mismatch != 0))
            {
                return Ok(r);
            }
            fail(&format!(
                "{arch} 位 D3D{api} 检测失败（{status}）。请查看运行日志或更换图形后端。"
            ))
        };
        Ok(Report::combine(settings, [run(64)?, run(32)?]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROW: &str = "Pixels: arch=64 api=11 feature=b000 dpi=192 width=2940 height=1912 pixels=5621280 mismatch=0\r\n";
    #[test]
    fn rejects_empty_truncated_unrelated_or_inconsistent_reports() {
        assert!(parse(ROW, 64, 11).is_some());
        assert!(parse(ROW, 32, 11).is_none());
        assert!(parse(ROW, 64, 9).is_none());
        for invalid in [
            "".to_owned(),
            ROW[..68].to_owned(),
            ROW.repeat(2),
            ROW.replace("b000", "9300"),
            ROW.replace("2940", "0"),
            ROW.replace("5621280", "5621279"),
            ROW.replace("mismatch=0", "mismatch=5621281"),
        ] {
            assert!(parse(&invalid, 64, 11).is_none());
        }
    }
    #[test]
    fn results_require_both_clients_to_match_requested_scale_and_each_other() -> Result<()> {
        let row32 = ROW.replace("64", "32");
        for (text, pass) in [
            (row32.clone(), true),
            (row32.replace("192", "96"), false),
            (row32.replace("mismatch=0", "mismatch=1"), false),
            (
                row32.replace("2940", "1470").replace("5621280", "2810640"),
                false,
            ),
        ] {
            let r = Report::combine(
                Settings::default(),
                [
                    parse(ROW, 64, 11).ok_or("64-bit result")?,
                    parse(&text, 32, 11).ok_or("32-bit result")?,
                ],
            );
            assert_eq!(r.passed, pass);
        }
        Ok(())
    }
}
