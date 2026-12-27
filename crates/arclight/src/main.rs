#![forbid(unsafe_code)]
mod arm;
mod controllers;
mod desktop;
mod download;
mod engine;
mod launch;
mod library;
mod pixels;
mod prefix;
mod probe;
mod runtime;
mod session;
mod steam;
mod steam_font;
mod viewport;
use library::Library;
use runtime::Host;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};
use steam_font::DialogFont;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn fail<T>(msg: &str) -> Result<T> {
    Err(msg.into())
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
fn start() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut mode = args.next().unwrap_or_default();
    let arm = match mode.to_str() {
        Some("--arm64" | "--cx") => {
            let arm = mode == "--arm64";
            mode = args.next().unwrap_or_default();
            arm
        }
        _ if mode.is_empty()
            || mode.to_string_lossy().starts_with("-psn_")
            || Path::new(&mode).is_file() =>
        {
            arm::desktop_preference()?
        }
        _ => arm::prefer_arm(),
    };
    if cfg!(feature = "arm-only") && !arm {
        return fail("此安装包仅包含独立 ARM64 引擎。");
    }
    let mut app = Library::open(if arm { Host::Arm64 } else { Host::WineCx })?;
    match mode.to_str().unwrap_or_default() {
        "--replay" => {
            let kind = args.next().unwrap_or_else(|| "offscreen".into());
            let kind = kind.to_str().ok_or("模拟类型无效")?;
            let count = match args.next() {
                Some(n) => n.to_str().ok_or("帧数无效")?.parse()?,
                None if kind == "cpu" => 12_000,
                None => 2400,
            };
            if args.next().is_some() {
                return fail("用法为 --replay [cpu|offscreen|present] [帧数]");
            }
            if app.engine.busy_for_probe("graphics")? {
                return fail("图形环境正在运行。");
            }
            println!("{}", serde_json::to_string(&app.replay(kind, count)?)?);
        }
        "--list" => println!("{}", serde_json::to_string_pretty(&app.snapshot()?)?),
        "--status" => println!("{}", serde_json::to_string_pretty(&app.status()?)?),
        "--steam-font" => {
            let action = args.next();
            if args.next().is_some() {
                return fail("用法为 --steam-font [status|cjk|original]");
            }
            match action.as_deref().and_then(|v| v.to_str()) {
                Some("cjk") => app.set_steam_font(DialogFont::Chinese)?,
                Some("original") => app.set_steam_font(DialogFont::Original)?,
                Some("status") | None => {}
                _ => return fail("用法为 --steam-font [status|cjk|original]"),
            }
            println!(
                "{}",
                match app.steam_font() {
                    None => "unavailable",
                    Some(true) => "cjk",
                    Some(false) => "original",
                }
            );
        }
        "--engine-info" => println!("{}", serde_json::to_string_pretty(&app.engine.info()?)?),
        "--prepare" => {
            app.engine.provision()?;
            println!("Runtime ready")
        }
        "--download-runtime" => {
            app.engine.download(|stage| eprintln!("{stage}"))?;
            println!("Runtime ready");
        }
        "--init" => {
            let id = args.next().ok_or("需要环境名称")?;
            let id = id.to_str().ok_or("无效名称")?;
            app.prepare(id)?;
        }
        "--import-steam" => {
            let source = args.next().map(PathBuf::from);
            let root = source
                .as_deref()
                .or_else(|| app.client_source())
                .ok_or("没有发现 Steam")?;
            app.import_client(root)?;
            if let Some(source) = source {
                app.add_source(&source)?;
            }
        }
        "--add-library" => {
            let source = PathBuf::from(args.next().ok_or("需要 Windows Steam 游戏库目录")?);
            app.add_source(&source)?;
        }
        "--import-games" => {
            for g in app
                .catalog()?
                .iter()
                .filter(|g| g.appid.is_some() && !g.imported)
            {
                app.import_game(g)?;
                println!("已导入 {}", g.title)
            }
        }
        "--steam" => {
            app.prepare("steam")?;
            let mut child = app.steam(None)?;
            println!("Steam PID {}", child.id());
            let code = child.wait()?;
            if !code.success() && code.code() != Some(42) {
                return fail(&format!("Steam 启动失败 {code}"));
            }
            println!("{code}");
        }
        "--controllers" => {
            let id = args.next().ok_or("需要环境名称")?;
            println!(
                "{}",
                serde_json::to_string_pretty(&app.controllers(id.to_str().ok_or("无效名称")?)?)?
            );
        }
        "--pixels" => {
            let id = args.next().ok_or("需要环境名称")?;
            let result = app.pixels(id.to_str().ok_or("无效名称")?)?;
            println!("{}", serde_json::to_string(&result)?);
            if !result.passed {
                return fail("检测到像素或缩放差异，请检查环境设置。");
            }
        }
        "--benchmark" | "--probe" => {
            if app.engine.busy_for_probe("graphics")? {
                return fail("图形环境正在运行。");
            }
            let mut child = app.probe(if mode == "--benchmark" {
                probe::Mode::Benchmark
            } else {
                probe::Mode::Interactive
            })?;
            let status = child.wait()?;
            if !status.success() {
                return fail(&format!("图形测试异常退出 {status}"));
            }
            if mode == "--benchmark" {
                println!(
                    "{}",
                    app.engine.probe_result().ok_or("没有完整的测试结果。")?
                );
            }
        }
        "--viewport" | "--resize" | "--window-size" => {
            let id = args.next().ok_or("需要游戏 ID")?;
            let g = app.game(&id.to_string_lossy())?;
            let params: Vec<_> = args.map(|p| p.to_string_lossy().into_owned()).collect();
            let size = match params.as_slice() {
                [] if mode == "--viewport" => None,
                [v] if mode == "--window-size" && v == "auto" => None,
                [w, h] if mode != "--viewport" => Some([w.parse()?, h.parse()?]),
                _ => return fail("请指定宽度和高度，或用 --window-size ID auto 清除设置。"),
            };
            if mode == "--window-size" {
                app.save_window(&g, size)?;
                println!("已保存窗口偏好");
            } else {
                let change = viewport::Change {
                    started: None,
                    size,
                    remember: false,
                };
                println!("{}", serde_json::to_string(&app.viewport(&g, change)?)?);
            }
        }
        "--play" => {
            let arg = args.next().ok_or("需要游戏 ID")?;
            let g = app.game(&arg.to_string_lossy())?;
            let plan = app.window_plan(&g)?;
            let mut child = app.play(&g)?;
            println!("{} PID {}", g.id, child.id());
            if let Some(plan) = plan {
                match plan.apply() {
                    Ok(view) => println!("{} × {}", view.width, view.height),
                    Err(e) => eprintln!("窗口调整未生效 · {e}"),
                }
            }
            let status = child.wait()?;
            if !(status.success() || (g.appid.is_some() && status.code() == Some(42))) {
                return fail(&format!("启动程序异常退出 {status}"));
            }
            println!("{status}");
        }
        "--add" => {
            let exe = PathBuf::from(args.next().ok_or("需要 EXE 路径")?);
            println!("{}", app.add(&exe, None)?)
        }
        "--run" => {
            let id = args.next().ok_or("需要环境名称")?;
            let id = id.to_str().ok_or("无效名称")?;
            let exe = PathBuf::from(args.next().ok_or("需要 EXE 路径")?).canonicalize()?;
            let params: Vec<_> = args.map(|a| a.to_string_lossy().into_owned()).collect();
            app.prepare(id)?;
            let mut child = app.engine.launch(id, app.setting(id), &exe, &params)?;
            let status = child.wait()?;
            if !status.success() {
                return fail(&format!("{status}"));
            }
        }
        "--shutdown-steam" => {
            let mut child = app.steam_exit()?;
            let status = child.wait()?;
            if !status.success() {
                return fail(&format!("Steam 退出请求失败 {status}"));
            }
        }
        "--help" => println!(
            "Arclight [--arm64 | --cx] · --prepare | --engine-info | --download-runtime | --init NAME | --list | --status | --steam-font [status|cjk|original] | --import-steam [DIR] | --add-library DIR | --import-games | --steam | --shutdown-steam | --add FILE.exe | --play ID | --run NAME FILE.exe [ARGS] | --benchmark | --replay [cpu|offscreen|present] [FRAMES] | --probe | --pixels NAME | --controllers NAME | --viewport ID | --resize ID WIDTH HEIGHT | --window-size ID (auto | WIDTH HEIGHT)"
        ),
        "" => desktop::show(app)?,
        other if other.starts_with("-psn_") => desktop::show(app)?,
        _ if Path::new(&mode).is_file() => {
            app.add(Path::new(&mode), None)?;
            desktop::show(app)?;
        }
        _ => return fail("未知命令，使用 --help 查看用法"),
    }
    Ok(())
}
fn main() -> ExitCode {
    if let Err(e) = start() {
        eprintln!("Arclight · {e}");
        if env::args_os().len() == 1 {
            rfd::MessageDialog::new()
                .set_title("弧光")
                .set_description(e.to_string())
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests;
