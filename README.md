# Nautilo

中文 · [English](README.en.md)

Nautilo 是一个在电脑上运行的多 Agent 编程工作台。把 Codex、Claude Code、OpenCode 等 Harness 接到同一个项目，在会话里发起任务、审查代码改动，或编排多个 Agent 协作。配对 Android 手机后，可以继续操作电脑上的项目和会话。

[下载 v0.2.20](https://github.com/zhufish-aa/Nautilo/releases/tag/v0.2.20) · [全部版本](https://github.com/zhufish-aa/Nautilo/releases)

## 下载安装

在发布页的 **Assets** 中选择适合你电脑的安装包。

| 平台 | 安装包 |
| --- | --- |
| Windows x64 | `*-win-x64.exe` 安装程序，或 `*-win-x64-portable.exe`、`*-win-x64.zip` 免安装版 |
| macOS | Apple Silicon 选 `*-mac-arm64.dmg`，Intel 选 `*-mac-x64.dmg`，两种架构也提供 ZIP |
| Linux x64 | `.AppImage`、`.deb` 或 `.rpm` |

发布页同时提供原生插件包和 `SHA256SUMS.txt` 校验清单。Android APK 的构建与配对步骤见下文。

## 开始第一个会话

1. 在 **Harness 管理** 中检测已安装的 CLI。需要插件的 Harness 可先在 **设置 → 插件** 安装对应插件。
2. 按 Harness 的要求登录，或在 **设置 → 供应商与账号** 配置它支持的登录账号或 API 连接。
3. 添加一个本地项目并新建会话。选好 Harness、模型和权限模式后，发送第一条消息。

内置适配器包括 Codex、Claude Code、Kimi Code 和 Custom CLI。OpenCode、DeepSeek Harness、Pi、Oh My Pi、Command Code、Trae 和 Antigravity 通过原生插件接入。模型、推理强度、权限、原生续聊和历史同步的可用性取决于 Harness 版本与配置。 [Harness 能力与插件开发](docs/provider-plugins.md)

## 会话工作台

- **对话与控制**。查看流式回复、思考、工具调用和命令输出，在会话内回答提问或审批操作。支持的 Harness 可在原生 CLI 中继续会话。
- **文件审查与 Git**。打开会话产生的文件变更，查看高亮 diff。Git 面板支持勾选文件提交、查看历史提交及其逐文件差异、处理冲突。 [Git 工作区](docs/source-control-workspace.md)
- **内嵌浏览器**。在工作台打开多个标签页，让 Agent 读取页面、操作表单和查看截图，也可随时接管页面。Git 和浏览器支持右侧停靠和独立窗口。 [浏览器工具用法](docs/browser/usage.md)

## Agent 工作流

在侧栏打开 **工作流**，用画布创建可复用的流程。节点可绑定团队成员和工作区，支持条件、并行分派、汇合和子流程。在会话输入框键入 `@` 可引用工作流、Skill 和 MCP。在会话内预览并确认 Agent 的执行计划，在工作流页面查看各节点的进度、输出和运行记录。 [工作流定义与设计](docs/agent-workflows/README.md)

## Android 伴侣应用

Android 8.0 及以上版本可使用 Nautilo Mobile。按移动端指南构建并安装 APK，在电脑打开 **设置 → 远程连接 → 配对新设备**，用手机扫码并在电脑确认两端显示的验证码。 [APK 构建与配对指南](apps/mobile/README.md)

配对后可在手机新建项目和会话，接续电脑上的对话，回应提问和审批，发送附件、预览文件与代码差异。任务由电脑端运行，远程使用时需保持电脑开机、联网并运行 Nautilo。

连接采用 Iroh 的加密 QUIC。自动模式尝试 P2P 直连，必要时回退到中继。仅直连模式允许借助辅助服务尝试跨网打洞，业务数据只走直连，是否能打通取决于两端网络。也可选择仅局域网或指定兼容的 Iroh 中继。 [网络模式与诊断](docs/remote-direct-discovery.md) · [自建中继](docs/remote-relay-hosting.md)

## 从源码运行

### Windows 桌面端

准备 Git、Node.js **22.5 或更新版本**、pnpm **10.12.1**、Rust stable（`x86_64-pc-windows-gnu` 目标）和 MinGW-w64。将 MinGW 的 `bin` 目录加入 `PATH`，或使用 `NAUTILO_MINGW_DIR` 指向 MinGW 安装目录。

如需运行某个已发布版本，可检出对应的 Git 标签。在仓库根目录运行以下命令，脚本会准备 Rust 依赖源码、编译后端和原生插件，再启动 Rune 原生窗口。迁移进度和旧版入口见 [原生桌面说明](apps/desktop-rune/README.md)。

```powershell
pnpm install --frozen-lockfile
pnpm dev:desktop
```

可以用 `NAUTILO_DEV_STORAGE` 指定开发缓存目录，用 `CARGO_TARGET_DIR` 指定 Rust 编译输出目录。桌面会话和设置的数据位置可通过 `NAUTILO_USER_DATA_DIR` 指定，须使用绝对路径。

### 构建、测试与打包

| 命令 | 用途 |
| --- | --- |
| `pnpm build:desktop` | 编译 Rune 桌面端、Rust 核心和插件 |
| `pnpm rust:build` | 编译 Rust 后端和原生插件 |
| `pnpm check` | 运行类型检查、workspace 测试、协议契约和 Rust 依赖准备测试 |
| `pnpm test:workflows` | 验证工作流引擎和协议契约 |
| `pnpm package` | 打包当前平台的 Rune 桌面端、Rust 后端和原生插件 |
| `pnpm package:win` | 生成包含原生 EXE 的 Windows 便携 ZIP |
| `pnpm mobile:apk` | 构建 Android APK，环境要求见[移动端指南](apps/mobile/README.md#构建安装包) |

桌面包默认输出到 `release/`。macOS 和 Linux 的 Rust 目标与系统依赖可参考[发布工作流](.github/workflows/release.yml)。

## 架构与插件

默认桌面端使用 Rune，通过本地认证 IPC 直连独立的 Rust 后端 `nautilo-core`。后端负责 SQLite 存储、Harness 进程、会话事件、Git、工作流和移动端连接。会话与设置存储在电脑上，所选 Harness 按自身配置访问模型服务。配对手机通过电脑使用连接配置，账号凭据由电脑保存。 [核心进程边界](docs/adr/0001-core-daemon-boundaries.md)

| 路径 | 内容 |
| --- | --- |
| [`apps/desktop-rune`](apps/desktop-rune) | Rune 原生桌面端和 OpenCode 会话组件 |
| [`apps/desktop`](apps/desktop) | 迁移期间保留的旧版前端 |
| [`rust/nautilo-core`](rust/nautilo-core) | Rust 后端、运行时和内置适配器 |
| [`rust/plugin-sdk`](rust/plugin-sdk) · [`rust/plugins`](rust/plugins) | Harness 插件 SDK 与第一方实现 |
| [`apps/mobile`](apps/mobile) | Kotlin 与 Jetpack Compose Android 客户端 |
| [`packages`](packages) | 共享领域模型、事件协议和 IPC schema |
| [`docs`](docs) | 使用、架构与开发文档 |

接入新的 Harness 时，在 Rust 插件里通过 `ProviderPlugin` 和 `agenthub-plugin.json` 声明能力并映射原生事件。会话、SSE 和交互实现可参考 [OpenCode 插件](rust/plugins/opencode)。 [原生插件契约](docs/provider-plugins.md#rust-原生插件的完整能力契约)

## 许可证

仓库当前的许可证状态为未指定。随项目分发的第三方组件适用各自的许可证。
