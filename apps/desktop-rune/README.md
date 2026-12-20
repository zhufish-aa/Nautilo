# Nautilo 原生桌面端

默认桌面入口是 Rune。应用直接启动同一目录的 `nautilo-core`，通过带认证的本地管道读写会话。命令调度、文件附件、模型切换和审批由 Rust 实现。打开原生客户端无需启动 Electron、Vite 或本地网页服务。

## 开发和运行

| 命令 | 用途 |
| --- | --- |
| `pnpm dev:desktop` 或 `pnpm dev:rune` | 构建并启动原生客户端 |
| `pnpm build:desktop` 或 `pnpm build:rune` | 只构建原生客户端、核心与插件 |
| `pnpm package:win` | Windows 原生便携 ZIP |
| `pnpm test:rune` | 运行不打开窗口的 Rust 单元测试 |
| `pnpm dev:desktop:legacy` | 单独启动迁移期间保留的旧客户端 |

开发版本默认使用优化过的 Rune 界面和调试版核心，输出到 `CARGO_TARGET_DIR/nautilo-rune/preview-desktop`。给 `scripts/dev-rune.mjs` 传入 `--debug` 可使用 `debug-desktop` 调试界面。直接启动其中的 `nautilo.exe` 即可运行。发布包使用可执行文件旁的 `data` 目录。设置绝对路径 `NAUTILO_USER_DATA_DIR` 或 `AGENTHUB_DATA_DIR` 可以切换数据目录。共用同一份会话数据时先正常退出已打开的旧客户端，避免两个核心并发写入。

## 使用

- `Ctrl+N` 新建任务，选择项目与 Harness。空数据库可以在项目页添加文件夹，在 Harness 管理页添加已安装的 CLI。首次发送时才会创建会话。
- `Ctrl+K` 搜索项目与会话。侧栏可以拖动调宽。设置页可选跟随系统、内置主题以及减少动态效果。设置页保留工作台会话和草稿，按 `Esc` 关闭浮层或返回工作台。
- 点击输入区的模型按钮，搜索模型、切换绑定账号、选择推理强度。空闲会话的同账号模型立即保存。运行中或切换账号时保留草稿选择，下一次发送时生效。可在菜单中撤销待生效的选择。
- 会话中的状态行收起或展开执行过程，命令组默认折叠。点击命令组可以展开明细。
- 浏览器复用 OpenCode 的 `browser-pane`。首次访问网页才会按需安装 Chromium 引擎，Windows 下载量约 142 MB。收起面板保留标签页。关闭最后一个标签页会请求引擎退出。网页档案和引擎使用数据目录下的 `browser` 文件夹。
- 侧栏的「助手」打开唯一的工作区助手。在右上角的助手设置中选择模型，输入框下方可切换该模型支持的推理强度。可以引用已有会话、请求助手创建和派发任务，或从回执打开会话。自动任务草稿需确认后才会启用。
- 侧栏的「工作流」打开流程库、画布和节点属性。可从空白或示例开始，拖动出口连线，点击节点名称修改标题，按 `Ctrl+K` 查找节点，按 `Ctrl+S` 保存版本。「预览动线」在本地演示分支和汇合。运行记录可回放事件，返回实时状态后可操作当前执行。
- 当前原生版还在迁移。浏览器的 AI 控制与独立窗口、完整终端和完整 Git 操作仍在旧版保留。原生界面不会自动启动旧客户端。

## 设置

原生设置保留旧版的 14 个入口。通用、外观、Harness 管理、助手、供应商与账号、用量与费用、团队管理、Skills 技能、MCP 服务、插件、权限与安全、远程连接、通知与快捷指令、高级分别由 `src/ui/settings/` 下的模块实现。入口、快捷键、浮层和侧栏选中动画由 `src/ui/settings.rs` 管理。涉及核心的数据请求统一经过 `src/settings_api.rs`。

- 从「供应商与账号」切换 API 连接和登录账号。在 API 连接中打开「从 Harness 导入」预览候选项。添加登录账号会使用对应的官方 CLI。
- 从会话打开用量或请求日志会保留该会话的筛选。选择「查看全部会话」可清除筛选。窄窗口的请求详情和技能、MCP 详情使用抽屉。
- 跨分类切换时保留未保存的权限策略草稿。关闭设置会清除这份草稿。

### 离线布局检查

`src/ui/settings/parity.rs` 使用样例数据渲染，无需打开应用窗口、启动核心或登录账号。在准备好依赖和工具链的 `apps/desktop-rune` 目录下，运行 `cargo test --locked settings_ -- --test-threads=1` 可检查侧栏快速切换、宽窄布局和会话范围。设置 `RUST_MIN_STACK=8388608` 给测试线程留出足够空间。

生成离线预览时，指定绝对输出目录 `NAUTILO_RENDER_SETTINGS`，将 `NAUTILO_RENDER_PAGES` 设为逗号分隔的页面名（如 `general,agents,login,logs`），再运行 `cargo test --locked settings_preview -- --ignored --test-threads=1`。可选参数 `NAUTILO_RENDER_SIZE`、`NAUTILO_RENDER_SCALE`、`NAUTILO_RENDER_THEME` 分别控制逻辑尺寸、缩放倍率与主题。默认值为 `1440x824`、`1.25`、`light`。预览不代表真实账号或 CLI 的状态。

### 工作流和助手检查

沿用上述预览变量，将页面设为 `workflows,blank,picker,motion,output,environment,overview,json,run,assistant,assistant-empty,assistant-auto`，运行 `cargo test --locked work_pages_preview -- --ignored --test-threads=1` 可生成示例画面。执行 `cargo test --locked -- assistant:: workflows::` 可检查调度、流式分段、上下文限制、连线、回环、并行汇合和回放。额外的 `work_pages_core` 测试需要设置绝对路径 `AGENTHUB_CORE_PATH` 和 `NAUTILO_RUNE_TEST_ROOT`，只会在测试根目录下新建独立数据库。

## 开发说明

原生助手调度在 `src/assistant/`，与工作流共用已认证的本地核心。助手的设置、历史、压缩记忆和自动任务沿用核心的记录，流式片段按步骤 ID 归属。自动任务仅在客户端运行时检查。工作流模板和运行记录经 `workflow.*` 读取，原生画布的未保存草稿和面板宽度在数据目录的 `rune-workflows.json` 中保存。设计预览和运行回放的代码分别在 `src/ui/workflows/playback.rs` 和 `runs.rs`。

`scripts/prepare-rune.mjs` 固定 OpenCode、Rune 和 Psychoscript 提交。首次准备需要 Git 和网络，也可以用 `NAUTILO_RUNE_SOURCES` 指定已有源码缓存。依赖源码在忽略的 `upstream/` 下，由 `scripts/rune-ui.mjs` 适配上游会话组件。修改适配脚本后重新构建即可。图标与 Harness 标识随原生项目提供，来源与许可见 `assets/`。

`src/core.rs` 管理核心进程和认证连接，`src/scheduler.rs` 分开发送请求和时间线长轮询。`src/native.rs` 处理连接版本和模型校验。`src/timeline.rs` 把消息快照与增量转换成 OpenCode 的会话组件。切换会话会丢弃过期回复。
