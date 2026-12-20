# Nautilo

English · [中文](README.md)

Nautilo is a local workspace for coding with multiple agents. Connect harnesses such as Codex, Claude Code, and OpenCode to the same project, start tasks in chat, review code changes, or coordinate several agents in a workflow. Pair an Android phone to work with the projects and sessions on your computer.

[Download v0.2.20](https://github.com/zhufish-aa/Nautilo/releases/tag/v0.2.20) · [All releases](https://github.com/zhufish-aa/Nautilo/releases)

## Install

Choose the package for your computer under **Assets** on the release page.

| Platform | Package |
| --- | --- |
| Windows x64 | `*-win-x64.exe` installer, or `*-win-x64-portable.exe` and `*-win-x64.zip` portable builds |
| macOS | `*-mac-arm64.dmg` for Apple Silicon or `*-mac-x64.dmg` for Intel, with ZIPs for both architectures |
| Linux x64 | `.AppImage`, `.deb`, or `.rpm` |

The release also provides native plugin archives and a `SHA256SUMS.txt` checksum list. The Android section below covers building the APK and pairing a phone.

## Start a session

1. Open **Harnesses** to detect installed CLIs. For a harness provided by a plugin, install the corresponding plugin in **Settings → Plugins** first.
2. Sign in as required by your harness, or set up a supported account or API connection in **Settings → Providers & accounts**.
3. Add a local project and start a session. Choose a harness, model, and permission mode, then send your first message.

Codex, Claude Code, Kimi Code, and Custom CLI have built-in adapters. OpenCode, DeepSeek Harness, Pi, Oh My Pi, Command Code, Trae, and Antigravity are available through native plugins. Models, reasoning effort, permissions, native resume, and history sync depend on the harness version and configuration. [Harness capabilities and plugin development](docs/provider-plugins.md)

## Session workbench

- **Chat and controls.** Follow streaming replies, reasoning, tool calls, and command output. Answer questions and approve operations in the session. Supported harnesses can continue the session in their native CLI.
- **File review and Git.** Inspect changes from a session with syntax-highlighted diffs. Select files to commit, open historical commits and their per-file diffs, and resolve conflicts in the Git panel. [Git workspace](docs/source-control-workspace.md)
- **Built-in browser.** Open multiple tabs in the workbench. The agent can read pages, interact with forms, and take screenshots. You can take control of the page when needed. Dock Git and the browser on the right or open them in separate windows. [Browser tool usage](docs/browser/usage.md)

## Agent workflows

Open **Workflows** in the sidebar to create reusable graphs. Assign team members and workspaces to nodes, and connect them with conditions, parallel branches, joins, and subworkflows. Type `@` in the composer to reference a workflow, skill, or MCP server. Preview and approve an agent's proposed plan in chat, then follow node progress, results, and run history on the Workflows page. [Workflow design and schema](docs/agent-workflows/README.md)

## Android companion

Nautilo Mobile supports Android 8.0 and later. Build and install the APK following the mobile guide. On your computer, open **Settings → Remote access**, start pairing, and scan the QR code with your phone. Confirm the matching code on the desktop. [APK build and pairing guide](apps/mobile/README.md)

Once paired, create projects and sessions, continue desktop chats, respond to questions and approvals, send attachments, and preview files and diffs. Your computer runs the tasks and needs to stay powered on, online, and running Nautilo for remote access.

Connections use Iroh's encrypted QUIC transport. Automatic mode attempts a direct P2P connection and falls back to a relay when needed. Direct-only mode can use discovery and NAT traversal assistance across networks and carries application data over a direct connection. Success depends on both networks. LAN-only mode and custom Iroh relays are also available. [Connection modes and diagnostics](docs/remote-direct-discovery.md) · [Self-host a relay](docs/remote-relay-hosting.md)

## Run from source

### Windows desktop

Install Git, Node.js **22.5 or later**, pnpm **10.12.1**, Rust stable with the `x86_64-pc-windows-gnu` target, and MinGW-w64. Add MinGW's `bin` directory to `PATH` or set `NAUTILO_MINGW_DIR` to the MinGW installation directory.

To run a published version from source, check out its Git tag. Run the commands below from the repository root. The launcher prepares the Rust dependency sources, builds the backend and native plugins, and starts the Rune desktop. See the [native client notes](apps/desktop-rune/README.md) for migration status and legacy commands.

```powershell
pnpm install --frozen-lockfile
pnpm dev:desktop
```

Use `NAUTILO_DEV_STORAGE` to choose a development cache directory and `CARGO_TARGET_DIR` for Rust build output. Set `NAUTILO_USER_DATA_DIR` to an absolute path to choose where the desktop stores sessions and settings.

### Build, test, and package

| Command | Purpose |
| --- | --- |
| `pnpm build:desktop` | Build the Rune app, Rust backend and plugins |
| `pnpm rust:build` | Compile the Rust backend and native plugins |
| `pnpm check` | Run type checks, workspace tests, protocol contract tests, and Rust source preparation tests |
| `pnpm test:workflows` | Verify the workflow engine and protocol contracts |
| `pnpm package` | Package Rune, the Rust backend and native plugins for the current platform |
| `pnpm package:win` | Build a portable Windows ZIP containing the native executable |
| `pnpm mobile:apk` | Build the Android APK with the prerequisites in the [mobile guide](apps/mobile/README.md#构建安装包) |

Desktop packages go to `release/` by default. See the [release workflow](.github/workflows/release.yml) for Rust targets and system dependencies on macOS and Linux.

## Architecture and plugins

The Rune desktop connects directly to the standalone Rust backend `nautilo-core` over authenticated local IPC. The backend handles SQLite persistence, harness processes, session events, Git, workflows, and mobile connections. Sessions and settings are stored on the computer. The selected harness accesses model services according to its configuration. A paired phone uses the desktop's connections while account credentials are stored on the computer. [Core process boundaries](docs/adr/0001-core-daemon-boundaries.md)

| Path | Contents |
| --- | --- |
| [`apps/desktop-rune`](apps/desktop-rune) | Native Rune desktop and OpenCode session components |
| [`apps/desktop`](apps/desktop) | Legacy frontend retained during migration |
| [`rust/nautilo-core`](rust/nautilo-core) | Rust backend, runtime, and built-in adapters |
| [`rust/plugin-sdk`](rust/plugin-sdk) · [`rust/plugins`](rust/plugins) | Harness plugin SDK and first-party plugins |
| [`apps/mobile`](apps/mobile) | Kotlin and Jetpack Compose Android client |
| [`packages`](packages) | Shared domain model, event protocol, and IPC schemas |
| [`docs`](docs) | Usage, architecture, and development documentation |

To add a harness, use `ProviderPlugin` and `agenthub-plugin.json` in a Rust plugin to declare capabilities and map native events. The [OpenCode plugin](rust/plugins/opencode) demonstrates sessions, SSE, and user interactions. [Native plugin contract](docs/provider-plugins.md#rust-原生插件的完整能力契约)

## License

The repository's license is currently unspecified. Bundled third-party components are covered by their respective licenses.
