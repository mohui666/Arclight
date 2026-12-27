use crate::{
    Result,
    runtime::{self, Runtime, Settings},
    steam,
};
use std::{fs, os::unix::fs::symlink, path::Path};
use tempfile::tempdir;

fn mock_pe(path: &Path, arch: u16, flags: u16) -> Result<()> {
    // Minimal local header fixture. Never executed.
    let mut bytes = [0u8; 160];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&80u32.to_le_bytes());
    bytes[80..84].copy_from_slice(b"PE\0\0");
    bytes[84..86].copy_from_slice(&arch.to_le_bytes());
    bytes[102..104].copy_from_slice(&flags.to_le_bytes());
    fs::write(path, bytes)?;
    Ok(())
}
fn fixture(root: &Path, id: u32, sub: &str, state: u32) -> Result<()> {
    let apps = root.join("steamapps");
    fs::create_dir_all(&apps)?;
    fs::write(
        apps.join(format!("appmanifest_{id}.acf")),
        format!(
            r#""AppState"
{{
    "appid"  "{id}"
    "name"  "测试 Demo"
    "StateFlags" "{state}"
    "installdir" "{sub}"
    "SizeOnDisk" "8000000000"
    "LastOwner" "private-identifier"
}}
"#
        ),
    )?;
    Ok(())
}
fn engine(root: &Path) -> Runtime {
    Runtime {
        host: crate::Host::WineCx,
        home: root.into(),
        root: root.into(),
        rt: root.join("Runtime"),
        resources: root.join("Resources"),
    }
}

#[test]
fn windows_executable_filter() -> Result<()> {
    let tmp = tempdir()?;
    let exe = tmp.path().join("Game.exe");
    for (arch, flags, want) in [
        (0x14c, 2, Some("x86")),
        (0x8664, 2, Some("x64")),
        (0x8664, 0x2002, None),
        (0x8664, 0, None),
        (0xaa64, 2, None),
    ] {
        mock_pe(&exe, arch, flags)?;
        assert_eq!(runtime::pe_arch(&exe), want);
    }
    fs::write(&exe, b"MZ")?;
    assert!(runtime::pe_arch(&exe).is_none());
    fs::write(&exe, b"Not a binary")?;
    assert!(runtime::pe_arch(&exe).is_none());
    Ok(())
}

#[test]
fn steam_manifest_identifies_unity_and_ignores_incomplete_installs() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let dir = root.join("steamapps/common/名称 with spaces");
    fs::create_dir_all(dir.join("Demo_Data"))?;
    fs::write(dir.join("UnityPlayer.dll"), "")?;
    mock_pe(&dir.join("UnityCrashHandler64.exe"), 0x8664, 2)?;
    mock_pe(&dir.join("Demo.exe"), 0x8664, 2)?;
    fixture(root, 123, "名称 with spaces", 4)?;
    fixture(root, 124, "名称 with spaces", 2)?;
    fixture(root, 125, "missing", 4)?;
    fixture(root, 126, "..", 4)?;
    fixture(root, 127, "../common", 4)?;
    fixture(root, 128, "redirect", 4)?;
    symlink(&dir, dir.parent().ok_or("parent")?.join("redirect"))?;
    fs::copy(
        root.join("steamapps/appmanifest_123.acf"),
        root.join("steamapps/appmanifest_900.acf"),
    )?;
    let list = steam::games(root, steam::Origin::Arclight);
    assert_eq!(list.len(), 1);
    let game = &list[0];
    assert_eq!(game.id, "steam-123");
    assert_eq!(game.size, 8_000_000_000);
    assert!(game.unity && game.imported);
    assert_eq!(game.exe, Some(dir.join("Demo.exe")));
    assert_eq!(game.arch, "x64");
    Ok(())
}

#[test]
fn client_import_does_not_transfer_accounts_or_existing_library() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("Source");
    let dest = tmp.path().join("New/Steam");
    fs::create_dir_all(root.join("bin"))?;
    mock_pe(&root.join(steam::EXE), 0x14c, 2)?;
    for ignored in [
        "config/loginusers.vdf",
        "userdata/123/save",
        "steamapps/test",
        "logs/client.log",
        "ssfn1234",
    ] {
        let p = root.join(ignored);
        fs::create_dir_all(p.parent().ok_or("parent")?)?;
        fs::write(p, b"private")?;
    }
    fs::write(root.join("bin/SteamService.exe"), "original")?;
    symlink(root.join("config"), root.join("public"))?;
    steam::import_client(&root, &dest)?;
    assert_eq!(steam::files(&dest).len(), 2);
    assert!(dest.join(steam::EXE).is_file());
    assert!(dest.join("bin/SteamService.exe").is_file());
    assert!(!dest.join("public").exists());
    fs::write(dest.join("bin/SteamService.exe"), "changed")?;
    assert_eq!(fs::read(root.join("bin/SteamService.exe"))?, b"original");
    assert!(steam::import_client(&root, &dest).is_err());
    Ok(())
}

#[test]
fn game_import_is_an_independent_copy_and_never_overwrites() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("Source");
    let dest = tmp.path().join("Steam");
    let dir = root.join("steamapps/common/Sample");
    fs::create_dir_all(&dir)?;
    fixture(&root, 123, "Sample", 4)?;
    mock_pe(&dir.join("Sample.exe"), 0x8664, 2)?;
    let game = steam::games(&root, steam::Origin::External)
        .pop()
        .ok_or("sample")?;
    assert!(!game.imported);
    steam::import_game(&game, &dest)?;
    let manifest = fs::read_to_string(dest.join("steamapps/appmanifest_123.acf"))?;
    assert!(!manifest.contains("LastOwner") && !manifest.contains("private-identifier"));
    assert!(fs::read_to_string(root.join("steamapps/appmanifest_123.acf"))?.contains("LastOwner"));
    let copy = steam::games(&dest, steam::Origin::Arclight)
        .pop()
        .ok_or("copy")?;
    fs::write(copy.exe.ok_or("exe")?, b"independent update")?;
    assert_eq!(runtime::pe_arch(&dir.join("Sample.exe")), Some("x64"));
    assert!(steam::import_game(&game, &dest).is_err());
    Ok(())
}

#[test]
fn bottle_ids_and_retina_settings_are_validated() -> Result<()> {
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    fs::create_dir_all(tmp.path().join("Bottles"))?;
    symlink(tmp.path(), tmp.path().join("Bottles/link"))?;
    for id in ["", "..", "foo/bar", "../escape", "a:b", "\\evil", "link"] {
        assert!(rt.bottle(id).is_err());
    }
    assert!(rt.bottle("steam-123").is_ok());
    assert_eq!(Settings::default().dpi, 192);
    for dpi in [96, 120, 144, 168, 192] {
        assert!(
            Settings {
                dpi,
                ..Settings::default()
            }
            .validate()
            .is_ok()
        )
    }
    assert!(
        Settings {
            dpi: 95,
            ..Settings::default()
        }
        .validate()
        .is_err()
    );
    Ok(())
}

#[test]
fn event_trace_is_not_live_after_server_exit() -> Result<()> {
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    fs::create_dir(tmp.path().join("Logs"))?;
    let path = tmp.path().join("Logs/steam.events");
    fs::write(
        &path,
        "123\t9\t+\t0\tsteam.exe\n123\t17\t+\t0\tsteamwebhelper.exe\n",
    )?;
    assert!(!rt.active("steam")?);
    let owner = fs::File::open(path)?;
    owner.try_lock()?;
    assert!(rt.active("steam")?);
    assert!(rt.busy_for_probe("steam")?);
    assert_eq!(rt.processes("steam")?.len(), 2);
    drop(owner);
    assert!(!rt.active("steam")?);
    Ok(())
}

#[test]
fn consecutive_probes_wait_for_service_shutdown() -> Result<()> {
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    fs::create_dir(tmp.path().join("Logs"))?;
    let path = tmp.path().join("Logs/graphics.events");
    fs::write(
        &path,
        "123\t9\t+\t0\tservices.exe\n123\t17\t+\t0\tArcRun.exe\n",
    )?;
    let owner = fs::File::open(&path)?;
    owner.try_lock()?;
    assert!(rt.busy_for_probe("graphics")?);
    fs::write(&path, "123\t9\t+\t0\tservices.exe\n")?;
    assert!(rt.active("graphics")?);
    let close = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(35));
        drop(owner);
    });
    assert!(!rt.busy_for_probe("graphics")?);
    assert!(close.join().is_ok());
    Ok(())
}

#[test]
fn artwork_ignores_blurred_versions_and_symbolic_links() -> Result<()> {
    let tmp = tempdir()?;
    let dir = tmp.path().join("appcache/librarycache/123/hash");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("library_hero_blur_schinese.jpg"),
        [0xff, 0xd8, 0xff, 1],
    )?;
    let raw = dir.join("other.jpg");
    fs::write(&raw, [0xff, 0xd8, 0xff, 2])?;
    symlink(raw, dir.join("library_hero.jpg"))?;
    let roots = [tmp.path().to_path_buf()];
    assert_eq!(steam::artwork(&roots, 123, "hero"), None);
    let sharp = dir.join("library_hero_schinese.jpg");
    fs::write(&sharp, [0xff, 0xd8, 0xff, 3])?;
    assert_eq!(steam::artwork(&roots, 123, "hero"), steam::image(&sharp));
    Ok(())
}

#[test]
fn nested_redirects_in_steam_imports_never_escape_the_copy() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("Source");
    let client = tmp.path().join("New/Steam");
    let game = root.join("steamapps/common/Sample");
    fs::create_dir_all(root.join("bin/deeper"))?;
    fs::create_dir_all(game.join("data"))?;
    mock_pe(&root.join(steam::EXE), 0x14c, 2)?;
    mock_pe(&game.join("game.exe"), 0x8664, 2)?;
    fixture(&root, 42, "Sample", 4)?;
    let private = tmp.path().join("private");
    fs::create_dir(&private)?;
    fs::write(private.join("original"), "preserved")?;
    symlink(&private, root.join("bin/deeper/external"))?;
    symlink(&private, game.join("data/alias"))?;
    assert!(steam::import_client(&root, &client).is_err());
    assert!(!client.exists());
    let game = steam::games(&root, steam::Origin::External)
        .pop()
        .ok_or("fixture")?;
    assert!(steam::import_game(&game, &client).is_err());
    assert!(!client.join("steamapps/common/Sample").exists());
    assert!(!client.join("steamapps/appmanifest_42.acf").exists());
    fs::remove_dir(client.join("steamapps/common"))?;
    symlink(&private, client.join("steamapps/common"))?;
    assert!(steam::import_game(&game, &client).is_err());
    assert_eq!(fs::read_to_string(private.join("original"))?, "preserved");
    assert_eq!(fs::read_dir(private)?.count(), 1);
    Ok(())
}

#[test]
fn external_libraries_are_remembered_reconnected_deduplicated_and_forgotten() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let mut app = crate::Library::from_runtime(engine(root))?;
    for d in ["Disk A", "Disk B"] {
        let dir = root.join(d);
        fixture(&dir, 42, "Demo", 4)?;
        fs::create_dir_all(dir.join("steamapps/common/Demo"))?;
        app.add_source(&dir)?;
    }
    assert!(app.add_source(root).is_err());
    let mut app = crate::Library::from_runtime(engine(root))?;
    assert_eq!(app.catalog()?.len(), 1);
    assert_eq!(app.db.steam_roots.len(), 2);
    assert!(app.client_source().is_none());
    let disk = root.join("Disk A");
    let moved = root.join("unmounted");
    fs::rename(&disk, &moved)?;
    app.reload()?;
    assert_eq!(app.sources.len(), 1);
    assert_eq!(app.db.steam_roots.len(), 2);
    fs::rename(moved, &disk)?;
    app.reload()?;
    assert_eq!(app.sources.len(), 2);
    for entry in app.db.steam_roots.iter().cloned().collect::<Vec<_>>() {
        app.forget_source(&entry)?;
        assert!(entry.join("steamapps/appmanifest_42.acf").is_file());
    }
    assert!(app.catalog()?.is_empty());
    Ok(())
}

#[test]
fn stale_writers_cannot_overwrite_library_or_corrupt_json() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let mut app = crate::Library::from_runtime(engine(root))?;
    let mut other = crate::Library::from_runtime(engine(root))?;
    app.db.favorites.insert("steam-1".into());
    app.save()?;
    other.db.favorites.insert("steam-2".into());
    assert!(other.save().is_err());
    assert_eq!(app.db.favorites, other.db.favorites);
    let file = root.join("library.json");
    fs::write(&file, "{broken")?;
    assert!(app.save().is_err());
    assert_eq!(fs::read_to_string(file)?, "{broken");
    Ok(())
}

#[test]
fn sdl_fallback_only_for_a_missing_x86_gl_probe_dependency() -> Result<()> {
    use std::io::Write;
    let tmp = tempdir()?;
    let root = tmp.path();
    let sys = root.join("drive_c/windows/syswow64");
    let bin = root.join(steam::STEAM).join("bin");
    let resources = root.join("Resources");
    let query = bin.join("gldriverquery.exe");
    for dir in [&sys, &bin, &resources] {
        fs::create_dir_all(dir)?;
    }
    fs::write(resources.join("SDL2.dll"), b"fallback")?;
    for arch in [0x8664, 0x14c] {
        mock_pe(&query, arch, 2)?;
        steam::support_gl_query(root, &resources)?;
        assert!(!sys.join("SDL2.dll").exists());
        fs::OpenOptions::new()
            .append(true)
            .open(&query)?
            .write_all(b"sDl2.DLL\0")?;
        steam::support_gl_query(root, &resources)?;
        assert_eq!(sys.join("SDL2.dll").exists(), arch == 0x14c);
    }
    assert_eq!(fs::read(sys.join("SDL2.dll"))?, b"fallback");
    fs::write(sys.join("SDL2.dll"), b"existing")?;
    steam::support_gl_query(root, &resources)?;
    assert_eq!(fs::read(sys.join("SDL2.dll"))?, b"existing");
    fs::remove_file(sys.join("SDL2.dll"))?;
    fs::write(bin.join("SDL2.dll"), b"client")?;
    steam::support_gl_query(root, &resources)?;
    assert!(!sys.join("SDL2.dll").exists());
    Ok(())
}

#[test]
fn graphics_switch_stages_both_architectures_and_repairs_a_missing_dll() -> Result<()> {
    use runtime::Renderer;
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    let prefix = rt.bottle("steam")?;
    let windows = prefix.join("drive_c/windows");
    for folder in ["system32", "syswow64"] {
        fs::create_dir_all(windows.join(folder))?;
    }
    for bits in ["x64", "x32"] {
        let src = rt.rt.join("DXMT").join(bits);
        fs::create_dir_all(&src)?;
        for dll in ["d3d10core.dll", "d3d11.dll", "dxgi.dll"] {
            fs::write(src.join(dll), bits)?;
        }
    }
    rt.deploy(&prefix, Renderer::Dxmt, runtime::Activity::Idle)?;
    let dx11 = windows.join("system32/d3d11.dll");
    let dxgi = windows.join("syswow64/dxgi.dll");
    assert_eq!(fs::read(&dx11)?, b"x64");
    assert_eq!(fs::read(&dxgi)?, b"x32");
    let dxvk = rt.rt.join("DXVK/x64");
    fs::create_dir_all(&dxvk)?;
    fs::write(dxvk.join("d3d11.dll"), b"partial")?;
    assert!(
        rt.deploy(&prefix, Renderer::Dxvk, runtime::Activity::Idle)
            .is_err()
    );
    assert_eq!(fs::read(&dx11)?, b"x64");
    assert_eq!(fs::read(prefix.join(".arc-graphics"))?, b"Dxmt");
    fs::remove_file(&dxgi)?;
    assert!(
        rt.deploy(&prefix, Renderer::Dxmt, runtime::Activity::Running)
            .is_err()
    );
    assert!(!dxgi.exists());
    rt.deploy(&prefix, Renderer::Dxmt, runtime::Activity::Idle)?;
    assert_eq!(fs::read(&dxgi)?, b"x32");
    fs::rename(windows.join("system32"), tmp.path().join("external"))?;
    symlink(tmp.path().join("external"), windows.join("system32"))?;
    assert!(
        rt.deploy(&prefix, Renderer::Dxmt, runtime::Activity::Idle)
            .is_err()
    );
    Ok(())
}

#[test]
fn partially_published_backend_is_redeployed_after_failure() -> Result<()> {
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    let prefix = rt.bottle("test")?;
    let windows = prefix.join("drive_c/windows");
    fs::create_dir_all(windows.join("system32"))?;
    let blocked = windows.join("syswow64/dxgi.dll");
    fs::create_dir_all(&blocked)?;
    for bits in ["x64", "x32"] {
        let src = rt.rt.join("DXMT").join(bits);
        fs::create_dir_all(&src)?;
        for dll in ["d3d10core.dll", "d3d11.dll", "dxgi.dll"] {
            fs::write(src.join(dll), bits)?;
        }
    }
    let marker = prefix.join(".arc-graphics");
    fs::write(&marker, "Dxvk")?;
    assert!(
        rt.deploy(&prefix, runtime::Renderer::Dxmt, runtime::Activity::Idle)
            .is_err()
    );
    assert_eq!(fs::read(&marker)?, b"pending");
    fs::remove_dir(&blocked)?;
    rt.deploy(&prefix, runtime::Renderer::Dxmt, runtime::Activity::Idle)?;
    assert_eq!(fs::read(&blocked)?, b"x32");
    assert_eq!(fs::read(&marker)?, b"Dxmt");
    Ok(())
}

#[test]
fn client_style_preserves_unknown_files_and_rejects_symlinks() -> Result<()> {
    let tmp = tempdir()?;
    let rt = engine(tmp.path());
    fs::create_dir(tmp.path().join("Logs"))?;
    let app = crate::Library::from_runtime(rt)?;
    let styles = app.client.join("resource/styles");
    fs::create_dir_all(&styles)?;
    let path = styles.join("steam.styles");
    let outside = tmp.path().join("external.styles");
    let contents = b"basefont=\"Arial\"\r\ncustom=true";
    fs::write(&outside, contents)?;
    symlink(&outside, &path)?;
    assert!(app.steam_font().is_none());
    assert!(app.set_steam_font(crate::DialogFont::Original).is_err());
    assert_eq!(fs::read(&outside)?, contents);
    fs::remove_file(&path)?;
    fs::write(&path, contents)?;
    assert!(app.steam_font().is_none());
    assert!(app.set_steam_font(crate::DialogFont::Chinese).is_err());
    assert_eq!(fs::read(path)?, contents);
    Ok(())
}
