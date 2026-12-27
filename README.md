# 弧光 Arclight

在 Apple Silicon Mac 上管理和运行 Windows 游戏。支持 Windows 版 Steam、本地 EXE、独立环境和 Retina。弧光用 Rust 实现了部分 Wine 服务端、加载器、同步、DLL 选择、显示模式筛选、手柄输入和窗口控制。其余 Windows API、指令翻译和图形后端仍使用上游组件。

| 引擎 | 运行路径 | 在 macOS 27.3.1 上的验证 |
| --- | --- | --- |
| WineCX 11.19 | x86_64 宿主，需要 Rosetta。Rust 加载器、NT 运行库选定模块、显示模式筛选、服务端和 XInput | 0.2 版通过 Windows Steam 启动三款游戏，看到标题画面或菜单。0.3 版做离线验证 |
| ARM64 · FEX | 原生 ARM64 宿主与独立 Rust 服务端。FEX 执行 Windows x86/x64 指令 | 中文 Steam 登录页、Win32 窗口、定时器、同步、D3D11 读回及模拟回放。未登录账号 |

macOS 27 的双引擎包可在「运行环境」切换。每套引擎使用独立的 Windows 目录、游戏副本和登录状态。macOS 28 起默认选择 ARM64 路径，避免依赖通用 Rosetta。**尚未在 macOS 28 实机验证。** 详见 [Apple 的 Rosetta 说明](https://support.apple.com/zh-cn/102527) 和 [原生引擎说明](docs/arm64.md)。

## 直接玩

1. 打开 `~/Applications/Arclight.app`。在「运行环境」选择引擎并使用本机匹配的副本，或下载固定版本。WineCX 约 480 MB，ARM64 约 1.63 GB。已配置的 Mac 可跳过这一步。
2. 点击左侧 **Steam**。已有 Windows 客户端可选「从本机导入」。新安装可点「下载 SteamSetup.exe」，再点「运行安装程序」，选择刚下载的文件并沿用默认安装目录。[Valve 官方安装页](https://store.steampowered.com/about/)
3. 在 **Windows 版 Steam** 内登录。可以直接下载游戏，也可以退出客户端后从已有的 Windows 游戏库导入。外接盘选「添加目录」并指向包含 `steamapps` 的上级目录。完成后按 `⌘R`。
4. 在游戏库点 **开始游戏**。首次启动时 Steam 可能需要更新、同步云存档或确认启动参数。结束时优先使用游戏内的退出按钮。弧光的「运行中 → 退出游戏」会向当前游戏窗口请求正常关闭。
5. 本地游戏可以直接拖入 EXE。安装器用「添加游戏 → 运行安装程序」。安装完成后进入它的运行环境，用「添加快捷方式」选择主程序。

快捷键包括 `⌘K` 搜索、`⌘O` 添加、`⌘R` 刷新、左右键切换和回车启动。关闭弧光窗口后游戏和客户端可继续运行。

## 不登录也能测试

在「运行环境」准备好运行库后，选择「模拟回放」。弧光会调用 Windows 版 Arc Run，先更新 4,096 个角色，再用 Direct3D 11 画出离屏画面，分别报告模拟速度、离屏吞吐与慢帧。想看画面和操作手感，可以直接运行 Arc Run。测试不需要下载游戏。详见[跨引擎性能对照](docs/performance.md)。

在 M5、macOS 27.3.1 上做了六轮对照。弧光 0.3.1 的 WineCX 路径相对 Wine Devel 11.23，CPU 模拟吞吐为 3.11 倍，D3D11 离屏吞吐高 23.7%。相对原版 WineCX 11.19，CPU 吞吐高 30.1%，CPU P99 耗时长 12.1%，离屏吞吐低 0.45%。这些百分比只适用于上述模拟程序。[全部测量值](docs/perf/cx-031.json)

把每轮工作量加到十倍后，弧光在[加长对照](docs/performance.md#十倍负载的六轮对照)中的 CPU 模拟吞吐为 Wine Devel 的 3.38 倍，离屏吞吐高 25.3%。相对 WineCX，CPU 吞吐高 55.9%，离屏吞吐低 0.40%。下载源码后运行 `node --test tests/samples.test.cjs`，可在没有 Wine、游戏或 Steam 的电脑上从计时间隔复核五组结果。[数据格式和复测方法](docs/performance.md#不运行游戏也能复核)

## 画面与中文显示

- **Steam 和 Windows 文字**　默认启用 Retina 和 192 DPI（200%）。调整时先退出该环境的程序，在「Steam → 环境设置 → 画面与缩放」保存，再重新启动客户端。125% 到 200% 使用高分辨率模式，100% 使用标准模式。
- **游戏内部画面**　能识别为 Unity 的游戏，在「游戏设置 → 游戏分辨率」可选本屏全屏像素尺寸或窗口尺寸。默认跟随游戏。比如本机可以选全屏 2940 × 1912。游戏可能自行限制画幅、渲染比例或输出尺寸。其他引擎优先用游戏内的分辨率选项。
- **封面和标题**　优先读取本机 Steam 缓存的原始横图及透明标题，跳过带模糊效果的背景图。也可以选择 PNG、JPEG 或 WebP 封面。
- **检测清晰度**　在「游戏设置 → 环境设置」点「检测清晰度」。修改设置后按钮会变为「保存并检测」。同一个环境里分别启动 64 位和 32 位 Windows 程序，读取桌面像素和 DPI，并把离屏绘制的单像素图案与参考值逐点比较。若画面仍模糊，先看结果里的桌面尺寸，再看游戏内部的分辨率和渲染比例。
- **中文方框**　退出 Windows Steam 后，在弧光的 Steam 页选「修复中文方框」。它只调整弧光副本中已识别的旧窗口样式，使用本机的 Arial Unicode MS。「恢复原字体」会还原为原版字节。客户端更新可能重置样式。自定义样式、版本未知、缺少字体或仍有程序运行时不会提供修复按钮。
- **启动时出现 `0x3008`**　这个窗口的标题是「意外传输错误」。如果中文显示成方框，第三个选项是「退出 Steam」。先正常退出该环境里的程序，再从弧光启动。ARM64 引擎会重新核对 Windows 系统服务，缺失时才修复。若仍然失败，保留这次启动日志以便定位。更换字体只解决文字显示问题。[验证范围](docs/arm64.md)
- **图形后端**　WineCX 的 Steam 环境默认 DXVK，ARM64 和单独导入的 EXE 默认 DXMT。两者都用 D3D11 检测。WineD3D 留给旧游戏，使用 D3D9 检测。Steam 库共用一个环境，启动参数按游戏保存。MSync、Metal HUD 和详细日志分别可调。
- **实际窗口很小**　在「运行中 → 实时画面」查看 Windows 客户区和显示器像素。部分 Unity 游戏在开场后自行缩小。选好尺寸后用「仅本次」或「应用并记住」。后者只在弧光启动这款游戏时生效，跳过全屏、最大化和隐藏窗口。游戏内部渲染比例仍由游戏决定。
- **自检**　「运行环境 → Arc Run」内置一款独立的 D3D11 测试游戏。用 A / D 或方向键穿过光门，空格暂停、R 重来、Esc 退出。自动测试统计开启垂直同步后的 900 次画面提交，结果受显示器刷新率影响。

## 游戏、存档和日志

WineCX 的数据位于 `~/Library/Application Support/Arclight/`，ARM64 使用该目录下的 `ARM64/`。在「关于弧光」可以直接打开当前目录。应用包和数据目录分离，更新应用包会保留游戏和设置。

从 0.3.1 起，在支持目录克隆的卷上，初次创建环境会保留一份纯 Windows 系统文件。后续新建环境可从这份副本开始。新目录有独立的注册表、机器标识与可写文件。生成缓存的阶段还没有安装游戏、Steam 或用户程序。已有环境不参与这项复制。运行库或缩放设置变化时会重新核对。详见[初始化与恢复测试](docs/validation.md)。

| 位置 | 用途 |
| --- | --- |
| `Bottles/steam/drive_c` | Windows Steam 和通过它安装或导入的游戏 |
| `Bottles/<环境名>/drive_c/users/` | Windows 用户目录，部分存档在此。游戏也可能把存档放在其他位置 |
| `Runtime` | 独立运行库与弧光替换的组件。可在「关于弧光」核对运行库和应用包 |
| `Covers`、`library.json` | 自定义封面、快捷方式、收藏、最近启动、环境设置和参数 |
| `Logs` | 每个环境的本地运行日志和进程事件。进程事件只记录时间、PID、启动或退出、状态码和程序文件名 |

导入使用独立副本。在支持克隆的 APFS 卷上会尝试写时复制，跨磁盘时应留足整份文件的空间。不会覆盖已有游戏目录。导入客户端时跳过账号配置、用户数据、登录文件和原游戏库。导入游戏时保留整个安装目录（包括其中的模组及本地文件），移除清单里的 `LastOwner`。单独留在旧环境用户目录的存档需另行迁移。支持的云存档由 Steam 同步。独立运行环境仍允许 Windows 程序访问 Mac 文件。

## 构建

目标为 Apple Silicon，需要 Xcode 命令行工具、Rust stable 与 rustup、MinGW-w64（x86_64 和 i686）、Node.js 和常规 macOS 构建工具。开发中使用 Rust 1.99.0。源码构建脚本默认最多使用 3 个并发任务。双引擎包最低系统版本标为 macOS 14，构建 WineCX 需要 Rosetta。独立 ARM64 包面向 macOS 27 及更高版本。

```sh
# 有 Homebrew 时可用它安装交叉编译器和 Node.js
brew install mingw-w64 node
scripts/package.sh
# 需要更新本机安装版时先退出弧光
scripts/package.sh --install
# 只构建 ARM64 宿主，输出到 dist/arm64/
ARCLIGHT_ARM_ONLY=1 scripts/package.sh
# 检查源码、两个应用压缩包、签名、架构和命令行引擎选择
scripts/source.sh
scripts/verify-packages.sh
```

`scripts/bootstrap.sh` 会校验对应的 Wine 源码、Bison、LLVM-MinGW 和 SDL2，准备 Rust 目标和锁定依赖。生成物分别在 `.work/`、`target/`、`dist/`。应用使用本地临时签名，尚未做 Apple Developer ID 签名和公证。压缩包不含 Windows Steam、账号、用户游戏或完整 Wine 运行库。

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
"$ARC" --arm64 --engine-info
"$ARC" --arm64 --steam-font status  # cjk 启用，original 还原，无需启动 Steam
"$ARC" --arm64 --replay cpu 12000
"$ARC" --arm64 --replay offscreen 2400
"$ARC" --cx --replay offscreen 2400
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
- [游戏模拟、帧耗时与每轮测量值](docs/performance.md)
- [WineCX 的 Rust 显示模式筛选](crates/mac/src/lib.rs) 和 [Mac 驱动对照](tests/mac-modes.c)
- [ARM64 运行库、FEX、服务端 ABI 和离线测试](docs/arm64.md)
- [Windows 游戏模拟器负载](tests/replay.hpp) 与 [Rust 角色更新](crates/replay/src)
- [Rust 服务端](crates/server/src) 与 [WineCX 接口和补丁](engine)
- [Darwin 加载器](crates/loader/src)、[ntdll](crates/ntdll/src)、[MSync](crates/sync/src)、[XInput](crates/xinput/src) 和 [Win32 窗口工具](crates/window/src)
- [桌面应用与 Steam 适配](crates/arclight/src) 和 [内嵌界面](ui)
- [WineCX 固定提交](https://github.com/dappermint/winecx/tree/9f3f6447844add700bc0dde650e4f398fd5f69ab)、[运行库 4.8.6](https://github.com/frankea/Whisky/releases/tag/v4.8.6)、[SDL2 2.32.10](https://github.com/libsdl-org/SDL/releases/tag/release-2.32.10)、[Unity 桌面启动参数](https://docs.unity3d.com/2019.4/Documentation/Manual/PlayerCommandLineArguments.html)
- 项目许可为 [LGPL-2.1-or-later](LICENSE)。上游归属见 [NOTICE](engine/NOTICE)。应用包的 `Contents/Resources` 包含 Wine AUTHORS、SDL2 和 Rust 依赖许可。
