# 独立 ARM64 运行库

## 选择引擎

双引擎应用在 macOS 27 的「运行环境」页可切换 WineCX 和 ARM64。退出 Windows 程序后再切换。弧光会记住桌面选择。命令行使用 `--cx` 或 `--arm64` 明确指定引擎，未指定时按系统版本选择。macOS 28 起默认选择 ARM64。该分支在测试里覆盖了版本选择逻辑，实机系统为 macOS 27.3.1。

| 组件 | WineCX | ARM64 |
| --- | --- | --- |
| macOS 进程 | x86_64 + Rosetta | arm64 |
| Windows x86 / x64 | WineCX 的运行路径 | FEX，分别通过 WoW64 与 ARM64EC |
| 服务端 | WineCX 11.19，协议 1814 | Wine 12.0-rc1，协议 995 |
| 多对象等待 | Mach 消息与 Rust 等待队列 | MSync v6 与 Rust 反向索引 |
| Windows 窗口助手 | x64 Rust PE | ARM64 Rust PE |
| 根目录 | `~/Library/Application Support/Arclight/` | 左侧路径下的 `ARM64/` |

运行库使用 [MetalSharp Wine 17.0](https://github.com/metalsharp/MetalSharp-Wine/releases/tag/v17.0) 的原始签名包。下载时先检查压缩包长度与 SHA-256，再验证开发者组织、包标识、签名、版本和两个 FEX 模块。应用包内不分发这个运行库，也不会改签。上游为 Chromium 提供兼容选项，包括停用 Chromium 沙箱，见[上游实现](https://github.com/metalsharp/MetalSharp-Wine/blob/dd674e68b19fa02d8c8fdc4d0da47112602b225c/dlls/kernelbase/launchers.c)。运行环境之间的数据分开存储，Windows 程序仍可访问 Mac 文件。

## 从源码构建

```sh
ARCLIGHT_ARM_ONLY=1 scripts/package.sh
ARC="$PWD/dist/arm64/Arclight.app/Contents/MacOS/Arclight"
"$ARC" --engine-info
"$ARC" --download-runtime
"$ARC" --init graphics
"$ARC" --pixels graphics
"$ARC" --replay cpu 12000
"$ARC" --replay offscreen 2400
```

独立包省略 WineCX 和 x86_64 macOS 可执行文件。模拟器负载和探针保留 Windows PE 的 x64 或 x86 版本，以便走与 Windows 游戏相同的路径。若已有匹配的原始安装包，可用 `ARCLIGHT_ARM_SOURCE` 指向 `MetalSharp-Wine.app`，执行 `--prepare`。使用其他数据目录时设置绝对路径 `ARCLIGHT_HOME`。

## 服务端边界

[服务端源码](https://github.com/metalsharp/MetalSharp-Wine/tree/dd674e68b19fa02d8c8fdc4d0da47112602b225c/server)单独编译。Rust 负责句柄表、字符串原子、区域、监视器选择、坐标换算、等待条件、超时队列、可等待定时器、进程事件和多对象等待索引。Wine 负责请求调度、剩余内核对象、Mach 交互和共享内存原子操作。FEX 仍由上游提供。

- 两版服务端使用各自的请求表、头文件和 C 对象。监视器记录分别为 44 和 48 字节。新协议使用整型 DPI，旧协议使用有理数。C 编译期断言和 Rust 测试检查布局。
- 原生加载器优先寻找同目录的服务端。弧光先创建自己的 C 盘根目录，启动该环境专属的 ARM64 服务端，再检查锁的持有进程与打包的可执行文件是否匹配。状态查询只读取进程记录，不启动 Wine。
- 第一次启动时，服务端要求 `drive_c` 已存在，才能在注册表初始化时创建 `windows/system32`。在 `wineboot` 完成且服务端退出后核对 RpcSs、SamSs 的程序文件和服务路径。后续初始化也会重新核对，包含已写入完成标记的旧环境。缺失时仅在空闲环境运行 `wineboot -u`。
- MSync v6 的共享结构由上游实现维护。Rust 用同一个等待项分别串起对象与等待槽，释放时撤销所有引用。唤醒只访问关联的等待槽，重复对象只通知一次。分配失败时撤销已登记的计数，沿用 Wine 回退路径。

## 复测

```sh
# 各测试使用临时环境，不访问 Steam 账号
scripts/multiwait.sh
ARCLIGHT_BIN="$ARC" scripts/arm-check.sh
ARCLIGHT_BIN="$ARC" scripts/arm-repair.sh
ARCLIGHT_BIN="$ARC" scripts/arm-replay.sh
ARCLIGHT_BIN="$ARC" ROUNDS=8 scripts/arm-replay.sh --paired
```

`multiwait.sh` 提取原版 C 查找函数，按唤醒顺序计算校验值。测量不含内核唤醒。`arm-check.sh` 检查真实 Windows 32 位、64 位进程和原生窗口助手。`arm-replay.sh` 让同一 Windows x64 程序依次使用签名包原版和弧光服务端，交换出场顺序并保留全部慢帧。`dispatch.c` 逐次核对事件接收者及 4、16、64 个线程的任务计数。

2026-12-28 在 Apple M5、macOS 27.3.1 上实测。ARM64 中文登录页加载成功并正常退出，没有登录账号。曾复现启动错误 `0x3008` 和错误对话框缺字。初始化顺序修正后，复测未再弹出该错误，登录表单中文可读。未单独验证再次触发同一错误时的原生对话框字体。

`arm-repair.sh` 在全新的测试副本里移除 RpcSs 的注册信息，保留初始化标记与一份普通文件。再次初始化时服务恢复，文件保留，第三次检查不会再运行 wineboot。这个测试不启动客户端，也不证明 `0x3008` 只有一个成因。

### 弹窗中文字

本机客户端简体中文资源中的 `TransportDialog` 与截图中的错误码格式、按钮布局和选项相符。标题为「意外传输错误」，下面依次是「重启 Steam」「重新启动 steamwebhelper」「退出 Steam」。提示正文没有进一步解释 `0x3008` 的成因。

GDI 按字符取轮廓时可以使用后备字体，应用直接按字形编号查找时仍有可能缺字。弧光只替换已识别版本 `resource/styles/steam.styles` 的一项字体。操作前和写入前都检查版本或内容，恢复后通过原文件摘要验证。不会修改外部 Steam 目录、游戏、系统字体或客户端程序。

0.3.1 的[离线探针](../tests/glyphs.c)检测 32 个不同汉字和 4 个全角标点。覆盖上述窗口的 7 条简体中文资源、「确定」和「取消」按钮以及原先的重试字样。程序分别按字符和字形编号读取灰度点阵，检查所选字体名称和每个点阵是否非空、互不相同。测试过程无需打开 Steam。

WineCX 与 ARM64 各自对照原版和弧光服务端，在 32 位、64 位下分别选择 14 像素和 28 像素字号，共 16 组。两种字体都命中了请求的字体名称。按字符读取时两者都有 36 个不同点阵，按字形编号读取时 Arial 为 0/36，Arial Unicode MS 为 36/36。实际客户端弹窗的字体选择和排版仍需在再次遇到该弹窗时确认。

[离线回放和性能结果](performance.md) 包含重复测量和相反的结果。
