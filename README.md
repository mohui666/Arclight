# 弧光 Arclight

在 Apple Silicon Mac 上管理和运行 Windows 游戏。支持 Windows 版 Steam、本地 EXE、独立环境和 Retina。弧光将 WineCX 的加载器、NT 与 USER 句柄、部分线程同步、定时器、DLL 选择和 XInput 控制器转换迁移到 Rust。其余 Windows API 和图形翻译仍使用上游组件。

本机实测 macOS 27.3.1。桌面应用是 arm64，游戏执行链依赖 x86_64 和 Rosetta。当前版本不支持 macOS 28。[Apple 对 Rosetta 适用范围的说明](https://support.apple.com/zh-cn/102527)

## 直接玩

1. 打开 `~/Applications/Arclight.app`。首次运行时，在「运行环境」使用本机匹配的运行库，或下载约 480 MB 的固定版本。已配置的 Mac 可跳过这一步。
2. 点击左侧 **Steam**。已有 Windows 客户端可选「从本机导入」。新安装可点「下载 SteamSetup.exe」，再点「运行安装程序」，选择刚下载的文件并沿用默认安装目录。[Valve 官方安装页](https://store.steampowered.com/about/)
3. 在 **Windows 版 Steam** 内登录。可以直接下载游戏，也可以退出客户端后从已有的 Windows 游戏库导入。外接盘选「添加目录」并指向包含 `steamapps` 的上级目录。完成后按 `⌘R`。
4. 在游戏库点 **开始游戏**。首次启动时 Steam 可能需要更新、同步云存档或确认启动参数。结束时优先使用游戏内的退出按钮。弧光的「运行中 → 退出游戏」会向当前游戏窗口请求正常关闭。
5. 本地游戏可以直接拖入 EXE。安装器用「添加游戏 → 运行安装程序」。安装完成后进入它的运行环境，用「添加快捷方式」选择主程序。

快捷键包括 `⌘K` 搜索、`⌘O` 添加、`⌘R` 刷新、左右键切换和回车启动。关闭弧光窗口后游戏和客户端可继续运行。

## 处理画面发糊

- **Steam 和 Windows 文字**　默认启用 Retina 和 192 DPI（200%）。调整时先退出该环境的程序，在「Steam → 环境设置 → 画面与缩放」保存，再重新启动客户端。125% 到 200% 使用高分辨率模式，100% 使用标准模式。
- **游戏内部画面**　能识别为 Unity 的游戏，在「游戏设置 → 游戏分辨率」可选本屏全屏像素尺寸或窗口尺寸。默认跟随游戏。比如本机可以选全屏 2940 × 1912。游戏可能自行限制画幅、渲染比例或输出尺寸。其他引擎优先用游戏内的分辨率选项。
- **封面和标题**　优先读取本机 Steam 缓存的原始横图及透明标题，跳过带模糊效果的背景图。也可以选择 PNG、JPEG 或 WebP 封面。
- **检测清晰度**　在「游戏设置 → 环境设置」点「检测清晰度」。修改设置后按钮会变为「保存并检测」。同一个环境里分别启动 64 位和 32 位 Windows 程序，读取桌面像素和 DPI，并把离屏绘制的单像素图案与参考值逐点比较。若画面仍模糊，先看结果里的桌面尺寸，再看游戏内部的分辨率和渲染比例。
- **图形后端**　Steam 默认 DXVK，单独导入的 EXE 默认 DXMT。两者都用 D3D11 检测。WineD3D 留给旧游戏，使用 D3D9 检测。Steam 库共用一个环境，启动参数按游戏保存。MSync、Metal HUD 和详细日志分别可调。
- **实际窗口很小**　在「运行中 → 实时画面」查看 Windows 客户区和显示器像素。部分 Unity 游戏在开场后自行缩小。选好尺寸后用「仅本次」或「应用并记住」。后者只在弧光启动这款游戏时生效，跳过全屏、最大化和隐藏窗口。游戏内部渲染比例仍由游戏决定。
- **自检**　「运行环境 → Arc Run」内置一款独立的 D3D11 测试游戏。用 A / D 或方向键穿过光门，空格暂停、R 重来、Esc 退出。自动测试统计开启垂直同步后的 900 次画面提交，结果受显示器刷新率影响。

## 游戏、存档和日志

默认数据目录为 `~/Library/Application Support/Arclight/`。在「关于弧光」可以直接打开。应用包和数据目录分离，更新应用包会保留游戏和设置。

| 位置 | 用途 |
| --- | --- |
| `Bottles/steam/drive_c` | Windows Steam 和通过它安装或导入的游戏 |
| `Bottles/<环境名>/drive_c/users/crossover` | Windows 用户目录，部分存档在此。游戏也可能把存档放在其他位置 |
| `Runtime` | 独立运行库与弧光替换的组件。可在「关于弧光」核对运行库和应用包 |
| `Covers`、`library.json` | 自定义封面、快捷方式、收藏、最近启动、环境设置和参数 |
| `Logs` | 每个环境的本地运行日志和进程事件。进程事件只记录时间、PID、启动或退出、状态码和程序文件名 |

导入使用独立副本。在支持克隆的 APFS 卷上会尝试写时复制，跨磁盘时应留足整份文件的空间。不会覆盖已有游戏目录。导入客户端时跳过账号配置、用户数据、登录文件和原游戏库。导入游戏时保留整个安装目录（包括其中的模组及本地文件），移除清单里的 `LastOwner`。单独留在旧环境用户目录的存档需另行迁移。支持的云存档由 Steam 同步。独立运行环境仍允许 Windows 程序访问 Mac 文件。

## 构建

目标为 Apple Silicon，应用包最低版本标为 macOS 14。需要可运行 x86_64 的 Rosetta、Xcode 命令行工具、Rust stable 与 rustup、MinGW-w64（x86_64 和 i686）、Node.js 和常规 macOS 构建工具。开发中使用 Rust 1.99.0。源码构建脚本默认最多使用 3 个并发任务。

```sh
# 有 Homebrew 时可用它安装交叉编译器和 Node.js
brew install mingw-w64 node
scripts/package.sh
# 需要更新本机安装版时先退出弧光
scripts/package.sh --install
```

`scripts/bootstrap.sh` 会校验固定版本的 WineCX 源码、Bison 和 SDL2，准备 x86_64 Rust 目标和锁定依赖。生成物分别在 `.work/`、`target/`、`dist/`。应用使用本地临时签名，尚未做 Apple Developer ID 签名和公证。压缩包不含 Windows Steam、账号、用户游戏或完整 Wine 运行库。

## 命令行

```sh
ARC="$HOME/Applications/Arclight.app/Contents/MacOS/Arclight"
"$ARC" --help
"$ARC" --list
"$ARC" --status
"$ARC" --engine-info
"$ARC" --controllers steam
"$ARC" --pixels steam   # 请先退出该环境内的游戏和客户端
"$ARC" --benchmark
# 示例，先从 --list 核对自己的游戏 ID
"$ARC" --play steam-4348910
# 在游戏运行时读取真实窗口。以下示例使用一款 Unity 游戏
"$ARC" --viewport steam-1859910
"$ARC" --resize steam-1859910 1920 1080
"$ARC" --window-size steam-1859910 2560 1440
"$ARC" --window-size steam-1859910 auto
```

`--steam` 和 `--play` 会等待启动进程。当 Steam 从完全退出的状态被拉起时，它可能继续运行到退出客户端为止。`--shutdown-steam` 发送正常退出请求。`--run NAME /绝对路径/Game.exe` 使用指定名称的环境。`--add-library DIR` 加入外部游戏库。自动测试可设置绝对路径 `ARCLIGHT_HOME` 隔离应用数据，`ARCLIGHT_RUNTIME_SOURCE` 指向匹配的 Libraries 目录。

## 实现与证据

- [实测范围、性能数据和复测命令](docs/validation.md)
- [Rust 服务端](crates/server/src) 与 [WineCX 接口和补丁](engine)
- [Darwin 加载器](crates/loader/src)、[ntdll](crates/ntdll/src)、[MSync](crates/sync/src)、[XInput](crates/xinput/src) 和 [Win32 窗口工具](crates/window/src)
- [桌面应用与 Steam 适配](crates/arclight/src) 和 [内嵌界面](ui)
- [WineCX 固定提交](https://github.com/dappermint/winecx/tree/9f3f6447844add700bc0dde650e4f398fd5f69ab)、[运行库 4.8.6](https://github.com/frankea/Whisky/releases/tag/v4.8.6)、[SDL2 2.32.10](https://github.com/libsdl-org/SDL/releases/tag/release-2.32.10)、[Unity 桌面启动参数](https://docs.unity3d.com/2019.4/Documentation/Manual/PlayerCommandLineArguments.html)
- 项目许可为 [LGPL-2.1-or-later](LICENSE)。上游归属见 [NOTICE](engine/NOTICE)。应用包的 `Contents/Resources` 包含 Wine AUTHORS、SDL2 和 Rust 依赖许可。
