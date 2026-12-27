use super::{Library, Result, fail, fs, runtime, stamp, steam};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::macos::WindowBuilderExtMacOS,
    window::WindowBuilder,
};
use wry::{DragDropEvent, NewWindowResponse, WebViewBuilder};

#[derive(Debug, Deserialize)]
struct Request {
    seq: u64,
    op: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    value: Value,
    #[serde(skip)]
    file: Option<PathBuf>,
}
enum Message {
    Request(Request),
    Response(String),
}
fn send(proxy: &EventLoopProxy<Message>, seq: u64, result: Result<Value>) {
    let response = match result {
        Ok(v) => json!({"seq":seq,"data":v}),
        Err(e) => json!({"seq":seq,"error":e.to_string()}),
    };
    if proxy
        .send_event(Message::Response(format!("window.reply({response})")))
        .is_err()
    {
        eprintln!("窗口已关闭")
    }
}
enum Program {
    Steam,
    Other,
}
fn watch(mut child: Child, proxy: EventLoopProxy<Message>, program: Program) {
    thread::spawn(move || {
        let error = match child.wait() {
            Ok(s) if s.success() || (matches!(program, Program::Steam) && s.code() == Some(42)) => {
                send(&proxy, 0, Ok(json!("childExit")));
                return;
            }
            Ok(s) => format!("Windows 程序已退出（{s}），可在运行环境里查看日志。"),
            Err(e) => e.to_string(),
        };
        send(&proxy, 0, Err(error.into()));
    });
}
fn open(path: &Path) -> Result<()> {
    if !path.exists() {
        return fail("路径尚未创建，请先启动一次。");
    }
    let status = Command::new("/usr/bin/open").arg(path).status()?;
    if !status.success() {
        return fail("无法打开路径。");
    }
    Ok(())
}
fn idle(app: &Library, id: &str) -> Result<()> {
    let busy = if id == "graphics" {
        app.engine.busy_for_probe(id)?
    } else {
        app.engine.active(id)?
    };
    if busy {
        return fail("请先退出这个环境里的游戏和客户端，再进行操作。");
    }
    Ok(())
}
fn apply(app: &mut Library, req: Request, proxy: EventLoopProxy<Message>) -> Result<Value> {
    let id = &req.id;
    let value = req.value.as_str().unwrap_or_default();
    let file = || req.file.as_deref().ok_or("已取消");
    match req.op.as_str() {
        "snapshot" => {
            app.reload()?;
            return app.snapshot();
        }
        "status" => return app.status(),
        "switchEngine" => {
            let host = match (id.as_str(), crate::arm::os_major()) {
                ("arm", 27..) => crate::Host::Arm64,
                ("cx", 0..=27) if !cfg!(feature = "arm-only") => crate::Host::WineCx,
                _ => return fail("所选引擎不适用于当前系统。"),
            };
            if app
                .status()?
                .as_object()
                .is_some_and(|states| !states.is_empty())
            {
                return fail("请等 Windows 程序全部退出后再切换引擎。");
            }
            let next = Library::open(host)?;
            runtime::atomic_file(&app.engine.base().join("ui-engine"), id.as_bytes())?;
            *app = next;
        }
        "prepare" => app.engine.provision()?,
        "downloadRuntime" => {
            app.engine
                .download(|stage| send(&proxy, 0, Ok(json!({"stage":stage}))))?;
        }
        "art" => {
            let custom = app.engine.root.join("Covers").join(id);
            app.engine.bottle(id)?;
            if value != "logo"
                && let Some(url) = steam::image(&custom)
            {
                return Ok(json!(url));
            }
            if let Some(num) = id.strip_prefix("steam-").and_then(|i| i.parse().ok()) {
                let roots = std::iter::once(&app.client).chain(&app.sources);
                return Ok(json!(steam::artwork(roots, num, value)));
            }
            return Ok(Value::Null);
        }
        "cover" => {
            app.game(id)?;
            let path = file()?;
            if steam::image(path).is_none() {
                return fail("请选择小于 8 MB 的 PNG、JPEG 或 WebP。");
            }
            runtime::atomic_file(&app.engine.root.join("Covers").join(id), &fs::read(path)?)?;
        }
        "resetCover" => {
            app.game(id)?;
            let p = app.engine.root.join("Covers").join(id);
            if p.is_file() {
                fs::remove_file(p)?;
            }
        }
        "add" => {
            let added = app.add(file()?, None)?;
            return Ok(json!(added));
        }
        "addSource" => app.add_source(file()?)?,
        "forgetSource" => app.forget_source(Path::new(id))?,
        "locate" => {
            app.engine.bottle(id)?;
            let added = app.add(file()?, Some(req.id))?;
            return Ok(json!(added));
        }
        "remove" => {
            if app.db.games.remove(id).is_none() {
                return fail("请在 Steam 中管理这个游戏。");
            }
            app.db.favorites.remove(id);
            app.db.recent.retain(|g| g != id);
            app.db.args.remove(id);
            app.db.windows.remove(id);
            app.save()?;
        }
        "favorite" => {
            app.game(id)?;
            if !app.db.favorites.remove(id) {
                app.db.favorites.insert(req.id);
            }
            app.save()?;
        }
        "options" => {
            app.game(id)?;
            if value.len() > 4096 || value.contains('\0') {
                return fail("启动参数无效");
            }
            app.db.args.insert(
                req.id,
                value
                    .lines()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .collect(),
            );
            app.save()?;
        }
        "settings" => {
            idle(app, id)?;
            app.engine.bottle(id)?;
            let s: runtime::Settings = serde_json::from_value(req.value)?;
            app.db.settings.insert(req.id, s.validate()?);
            app.save()?;
        }
        "client" => {
            idle(app, "steam")?;
            let source = app
                .client_source()
                .ok_or("未发现现有 Windows Steam。请使用安装程序。")?;
            app.import_client(source)?;
        }
        "import" => {
            idle(app, "steam")?;
            app.import_game(&app.game(id)?)?;
        }
        "importAll" => {
            idle(app, "steam")?;
            for g in app
                .catalog()?
                .iter()
                .filter(|g| g.appid.is_some() && !g.imported)
            {
                app.import_game(g)?;
            }
        }
        "install" | "setup" => {
            let exe = file()?;
            let key = if req.op == "install" {
                format!("install-{:x}", stamp())
            } else {
                "steam".to_string()
            };
            if key == "steam" && app.client.join(steam::EXE).exists() {
                return fail("当前环境已有 Steam。");
            }
            if runtime::pe_arch(exe).is_none() {
                return fail("请选择 Windows EXE 安装程序。");
            }
            idle(app, &key)?;
            app.db.settings.insert(key.clone(), app.setting(&key));
            app.save()?;
            app.prepare(&key)?;
            watch(
                app.engine.launch(&key, app.setting(&key), exe, &[])?,
                proxy,
                Program::Other,
            );
            return Ok(json!(key));
        }
        "steam" => {
            app.prepare("steam")?;
            watch(app.steam(None)?, proxy, Program::Steam);
        }
        "quitSteam" => {
            if !app.engine.active("steam")? {
                return fail("Steam 环境未运行。");
            }
            watch(app.steam_exit()?, proxy, Program::Steam);
        }
        "repairService" => {
            idle(app, "steam")?;
            app.install_service()?;
        }
        "pixels" => return Ok(serde_json::to_value(app.pixels(id)?)?),
        "controllers" => return Ok(serde_json::to_value(app.controllers(id)?)?),
        "viewport" => {
            let change: crate::viewport::Change = serde_json::from_value(req.value)?;
            if change.started.is_none() {
                return fail("请先刷新游戏状态。");
            }
            let game = app.game(id)?;
            return Ok(serde_json::to_value(app.viewport(&game, change)?)?);
        }
        "resetWindow" => app.save_window(&app.game(id)?, None)?,
        "engineInfo" => return app.engine.info(),
        "fontCjk" => app.set_steam_font(crate::DialogFont::Chinese)?,
        "fontRestore" => app.set_steam_font(crate::DialogFont::Original)?,
        "replay" => {
            idle(app, "graphics")?;
            let cpu = app.replay("cpu", 12_000)?;
            let gpu = app.replay("offscreen", 2400)?;
            return Ok(json!({"cpu":cpu, "gpu":gpu}));
        }
        "probe" | "benchmark" => {
            idle(app, "graphics")?;
            let mode = if req.op == "benchmark" {
                crate::probe::Mode::Benchmark
            } else {
                crate::probe::Mode::Interactive
            };
            watch(app.probe(mode)?, proxy, Program::Other);
        }
        "play" => {
            let g = app.game(id)?;
            let plan = app.window_plan(&g)?;
            let child = app.play(&g)?;
            if let Some(plan) = plan {
                let responder = proxy.clone();
                thread::spawn(move || {
                    let result = plan.apply().map(|v| json!({"windowApplied":format!("{}　{} × {}",g.title, v.width, v.height)}));
                    send(&responder, 0, result);
                });
            }
            watch(
                child,
                proxy,
                if g.appid.is_some() {
                    Program::Steam
                } else {
                    Program::Other
                },
            );
        }
        "closeGame" => {
            app.close_game(
                &app.game(id)?,
                req.value.as_u64().ok_or("请刷新游戏状态。")?,
            )?;
        }
        "run" => {
            let exe = file()?;
            app.prepare(id)?;
            watch(
                app.engine.launch(id, app.setting(id), exe, &[])?,
                proxy,
                Program::Other,
            );
        }
        "winecfg" | "regedit" | "control" => {
            app.prepare(id)?;
            let mut cmd = app.engine.command(id, app.setting(id), "wine64")?;
            cmd.arg(format!("{}.exe", req.op));
            watch(cmd.spawn()?, proxy, Program::Other);
        }
        "stop" => {
            if !app.engine.active(id)? {
                return fail("环境未运行。");
            }
            let mut cmd = app.engine.command(id, app.setting(id), "wineserver")?;
            cmd.arg("-k");
            runtime::wait(cmd, 10)?;
        }
        "official" => {
            let status = Command::new("/usr/bin/open")
                .arg("https://cdn.akamai.steamstatic.com/client/installer/SteamSetup.exe")
                .status()?;
            if !status.success() {
                return fail("无法打开 Steam 官网下载。");
            }
        }
        "reveal" => {
            let folder = app.engine.bottle(id)?;
            match value {
                "game" => open(&app.game(id)?.dir)?,
                "c" => open(&folder.join("drive_c"))?,
                "save" => {
                    let users = folder.join("drive_c/users");
                    let name = app.engine.home.file_name().unwrap_or_default();
                    let user = if app.engine.is_arm() {
                        users.join(name)
                    } else {
                        users.join("crossover")
                    };
                    open(if user.is_dir() { &user } else { &users })?;
                }
                "logs" => open(&app.engine.root.join("Logs"))?,
                "log" => open(&app.engine.log(id))?,
                "root" => open(&app.engine.root)?,
                _ => return fail("未知目录"),
            }
        }
        _ => return fail("未知操作"),
    }
    Ok(Value::Bool(true))
}
fn menu() -> Result<muda::Menu> {
    use muda::{Menu, PredefinedMenuItem as Item, Submenu};
    let app = Submenu::with_items(
        "弧光",
        true,
        &[
            &Item::hide(Some("隐藏弧光")),
            &Item::separator(),
            &Item::quit(Some("退出弧光")),
        ],
    )?;
    let edit = Submenu::with_items(
        "编辑",
        true,
        &[
            &Item::undo(None),
            &Item::redo(None),
            &Item::separator(),
            &Item::cut(None),
            &Item::copy(None),
            &Item::paste(None),
            &Item::select_all(None),
        ],
    )?;
    let win = Submenu::with_items(
        "窗口",
        true,
        &[
            &Item::minimize(None),
            &Item::zoom(None),
            &Item::close_window(None),
        ],
    )?;
    let menu = Menu::with_items(&[&app, &edit, &win])?;
    menu.init_for_nsapp();
    Ok(menu)
}
pub fn show(mut app: Library) -> Result<()> {
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(app.engine.base().join("desktop.lock"))?;
    if lock.try_lock().is_err() {
        return fail("弧光正在运行。");
    }
    let ev = EventLoopBuilder::<Message>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("弧光  ·  Arclight")
        .with_inner_size(LogicalSize::new(1180., 780.))
        .with_min_inner_size(LogicalSize::new(920., 640.))
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
        .with_background_color((15, 16, 20, 255))
        .build(&ev)?;
    let menu = menu()?;
    let proxy = ev.create_proxy();
    let ipc = proxy.clone();
    let dropper = proxy.clone();
    let worker = proxy.clone();
    let (tx, rx) = mpsc::channel::<Request>();
    thread::spawn(move || {
        // WebKit may suspend timers when a fullscreen game covers the window.
        // Observe the server lock in Rust, including the short interval after
        // the last game has exited but Wine is still releasing its services.
        let mut last = Value::Null;
        let mut tick = Instant::now() + Duration::from_secs(1);
        loop {
            match rx.recv_timeout(tick.saturating_duration_since(Instant::now())) {
                Ok(req) => {
                    let seq = req.seq;
                    let result = apply(&mut app, req, worker.clone());
                    send(&worker, seq, result);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= tick {
                if let Ok(state) = app.status()
                    && state != last
                {
                    send(&worker, 0, Ok(json!({"events":&state})));
                    last = state;
                }
                tick = Instant::now()
                    + Duration::from_millis(if last.as_object().is_some_and(|v| v.is_empty()) {
                        2600
                    } else {
                        900
                    });
            }
        }
    });
    let html = include_str!("../../../ui/index.html")
        .replace("/*CSS*/", include_str!("../../../ui/arc.css"))
        .replace(
            "/*JS*/",
            concat!(
                include_str!("../../../ui/display.js"),
                "\n",
                include_str!("../../../ui/arc.js")
            ),
        );
    let web = WebViewBuilder::new()
        .with_html(html)
        .with_background_color((15, 16, 20, 255))
        .with_navigation_handler(|url| url == "about:blank")
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |msg| {
            if msg.body().len() <= 16384
                && let Ok(req) = serde_json::from_str::<Request>(msg.body())
                && ipc.send_event(Message::Request(req)).is_err()
            {
                eprintln!("弧光窗口已关闭")
            }
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                for p in paths.into_iter().take(20) {
                    if dropper
                        .send_event(Message::Request(Request {
                            seq: 0,
                            op: "add".into(),
                            id: String::new(),
                            value: Value::Null,
                            file: Some(p),
                        }))
                        .is_err()
                    {
                        break;
                    }
                }
            }
            true
        })
        .build(&window)?;
    ev.run(move |event, _, flow| {
        let _keep = (&menu, &lock);
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            Event::UserEvent(Message::Request(mut req)) => {
                if req.op == "drag" {
                    if let Err(e) = window.drag_window() {
                        eprintln!("{e}")
                    }
                    return;
                }
                if req.op == "addSource" {
                    req.file = rfd::FileDialog::new()
                        .set_parent(&window)
                        .set_title("选择包含 steamapps 的 Windows 游戏库目录")
                        .pick_folder();
                    if req.file.is_none() {
                        send(&proxy, req.seq, Ok(Value::Null));
                        return;
                    }
                }
                if req.file.is_none()
                    && matches!(
                        req.op.as_str(),
                        "add" | "run" | "install" | "locate" | "setup" | "cover"
                    )
                {
                    let picker = rfd::FileDialog::new().set_parent(&window);
                    let picker = if req.op == "cover" {
                        picker.add_filter("游戏封面", &["png", "jpg", "jpeg", "webp"])
                    } else {
                        picker.add_filter("Windows 程序", &["exe"])
                    };
                    let picker = if req.op == "locate" {
                        picker.set_directory(PathBuf::from(req.value.as_str().unwrap_or_default()))
                    } else {
                        picker
                    };
                    req.file = picker.pick_file();
                    if req.file.is_none() {
                        send(&proxy, req.seq, Ok(Value::Null));
                        return;
                    }
                }
                let seq = req.seq;
                if tx.send(req).is_err() {
                    send(&proxy, seq, fail("后台服务已关闭。"))
                }
            }
            Event::UserEvent(Message::Response(js)) => {
                if let Err(e) = web.evaluate_script(&js) {
                    eprintln!("{e}")
                }
            }
            _ => {}
        }
    })
}
