//! Nautilo native provider plugin for OpenCode — port of
//! provider-plugin-opencode. Uses OpenCode's headless server API and reuses
//! one server per configured instance/workspace.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod runtime;
mod history;
mod file_changes;
mod runtime_tools;
#[cfg(test)]
mod tests;

mod native_experience;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use runtime::{Route, Runtime};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

use agenthub_plugin_sdk::process::{self, ProcessEvent, ProcessRequest};
use agenthub_plugin_sdk::ProviderPlugin;

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn descriptor() -> Value {
    json!({
        "providerId": "opencode",
        "name": "OpenCode",
        "vendor": "OpenCode",
        "capabilities": ["headless_text", "provider_server"],
        "defaultExecutable": "opencode",
        "credentialEnv": ["OPENCODE_API_KEY"],
        "envPassthrough": ["OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR", "OPENCODE_CONFIG_CONTENT", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"],
        "permissionModes": [
            { "value": "build", "name": { "zh-CN": "执行模式", "en-US": "Build mode" },
              "description": { "zh-CN": "正常执行，可修改文件", "en-US": "Normal execution with file edits" } },
            { "value": "plan", "name": { "zh-CN": "计划模式", "en-US": "Plan mode" },
              "description": { "zh-CN": "只读探索，批准计划后再执行", "en-US": "Read-only planning until the plan is approved" } }
        ]
    })
}

/// Native commands reported at the start of every run; `compact` opts into
/// the daemon's dedicated-transport flow (server summarize endpoint).
fn native_commands() -> Value {
    json!([{ "name": "compact", "description": "压缩当前会话上下文（OpenCode summarize）", "providerCommand": "compact" }])
}

fn base_args(instance: &Value) -> Vec<String> {
    instance
        .get("baseArgs")
        .and_then(Value::as_array)
        .map(|args| args.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn env_of(request: &Value) -> HashMap<String, String> {
    request
        .get("env")
        .and_then(Value::as_object)
        .map(|env| env.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// Converts one Nautilo `AdapterMcpServer` spec into an opencode `mcp` config
/// entry (`{ name: { type, command, environment, ... } }`).
fn opencode_mcp_entry(server: &Value) -> Option<(String, Value)> {
    let name = server.get("name").and_then(Value::as_str).unwrap_or("mcp").to_string();
    let transport = server.get("transport").and_then(Value::as_str).unwrap_or("");
    if transport == "http" {
        let url = server.get("url").and_then(Value::as_str)?;
        let mut entry = Map::new();
        entry.insert("type".to_string(), json!("remote"));
        entry.insert("url".to_string(), json!(url));
        if let Some(headers) = server.get("headers").and_then(Value::as_object).filter(|h| !h.is_empty()) {
            entry.insert("headers".to_string(), Value::Object(headers.clone()));
        }
        entry.insert("enabled".to_string(), json!(true));
        Some((name, Value::Object(entry)))
    } else {
        let command = server.get("command").and_then(Value::as_str)?;
        let mut cmd = vec![Value::String(command.to_string())];
        if let Some(args) = server.get("args").and_then(Value::as_array) {
            cmd.extend(args.iter().cloned());
        }
        let mut entry = Map::new();
        entry.insert("type".to_string(), json!("local"));
        entry.insert("command".to_string(), Value::Array(cmd));
        if let Some(env) = server.get("env").and_then(Value::as_object).filter(|e| !e.is_empty()) {
            entry.insert("environment".to_string(), Value::Object(env.clone()));
        }
        entry.insert("enabled".to_string(), json!(true));
        Some((name, Value::Object(entry)))
    }
}

/// Builds an opencode `mcp` config object from the request's `mcpServers`.
fn build_opencode_mcp_config(servers: Option<&Value>) -> Option<Value> {
    let servers = servers?.as_array()?;
    let mut mcp = Map::new();
    for server in servers {
        if let Some((name, entry)) = opencode_mcp_entry(server) {
            mcp.insert(name, entry);
        }
    }
    if mcp.is_empty() {
        return None;
    }
    Some(json!({ "mcp": Value::Object(mcp) }))
}

/// Add run-scoped MCP entries through OpenCode's native config overlay.
/// Native global/project files and their unknown fields remain untouched.
fn runtime_environment(request: &Value) -> anyhow::Result<HashMap<String, String>> {
    let mut env = if request.pointer("/instance/providerOptions/nativeLogin") == Some(&json!(true)) {
        env_of(request)
    } else { agenthub_plugin_sdk::connection::prepare_request(request, env_of(request))? };
    if let Some(config) = build_opencode_mcp_config(request.get("mcpServers")) {
        let mut merged: Value = env.get("OPENCODE_CONFIG_CONTENT")
            .map(|text| serde_json::from_str(text)).transpose()?.unwrap_or_else(||json!({}));
        agenthub_plugin_sdk::native_config::merge(&mut merged, config);
        env.insert("OPENCODE_CONFIG_CONTENT".into(), merged.to_string());
    }
    Ok(env)
}

fn executable_of(instance: &Value) -> String {
    instance
        .get("executable")
        .and_then(Value::as_str)
        .filter(|e| !e.is_empty())
        .unwrap_or("opencode")
        .to_string()
}

async fn capture(command: &str, args: &[&str], env: Option<HashMap<String, String>>) -> (String, Option<i32>) {
    let inherit_env = env.is_none();
    // OpenCode scans the current directory for project plugins/configuration, even for "models".
    // Only discovery gets a private, empty directory; never replace a conversation/tool cwd.
    struct ProbeDir(std::path::PathBuf);
    impl Drop for ProbeDir { fn drop(&mut self){let _=std::fs::remove_dir(&self.0);} }
    let listing = args == ["models","--verbose"];
    let probe = if listing {
        let dir=std::env::temp_dir().join(format!("nautilo-opencode-catalog-{}",uuid::Uuid::new_v4()));
        if std::fs::create_dir(&dir).is_err(){return ("无法创建独立的 OpenCode 模型目录查询工作区".into(),None);}
        Some(ProbeDir(dir))
    } else { None };
    let mut started = match process::start(&ProcessRequest {
        command: command.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
        env,
        inherit_env,
        cwd: probe.as_ref().map(|v|v.0.to_string_lossy().into_owned()),
        timeout_ms: Some(if listing{24_000}else{8_000}),
        idle_timeout_ms: Some(if listing{20_000}else{4_000}),
        max_output_bytes: Some(512 * 1024),
        ..Default::default()
    }) {
        Ok(started) => started,
        Err(error) => return (error.to_string(), None),
    };
    let mut text = String::new();
    let mut code = None;
    while let Some(event) = started.events.recv().await {
        match event {
            ProcessEvent::Stdout(chunk) | ProcessEvent::Stderr(chunk) => text.push_str(&chunk),
            ProcessEvent::Exit { exit_code, .. } => code = exit_code,
            _ => {}
        }
    }
    (text, code)
}

// ---------------------------------------------------------------- server management

struct ManagedServer {
    key: String,
    base_url: String,
    cwd: String,
    handle: agenthub_plugin_sdk::process::ProcessHandle,
    events: Arc<Runtime>,
    terminals: AtomicUsize,
    external_use: AtomicBool,
    runtime_tools: Option<runtime_tools::RuntimeTools>,
}
impl ManagedServer {
    async fn close(&self) {
        if let Some(tools) = &self.runtime_tools { tools.close(); }
        self.events.close();
        self.handle.cancel().await;
    }
}
#[derive(Default)]
struct ServerPool {
    servers: HashMap<String, Arc<ManagedServer>>,
    terminals: HashMap<String, Arc<ManagedServer>>,
    closed: bool,
}
#[derive(Default)]
struct RunControl {
    cancelled: AtomicBool,
    native: Mutex<Option<(Arc<ManagedServer>, Arc<Route>)>>,
    process: Mutex<Option<agenthub_plugin_sdk::process::ProcessHandle>>,
    local_id: String,
}
#[derive(Clone)]
struct OpenCodePlugin {
    pool: Arc<Mutex<ServerPool>>,
    opening: Arc<tokio::sync::Mutex<()>>,
    interactions: Arc<Mutex<Option<Arc<dyn agenthub_plugin_sdk::InteractionChannel>>>>,
    daemon: Arc<Mutex<Option<Arc<dyn agenthub_plugin_sdk::DaemonChannel>>>>,
    active: Arc<Mutex<HashMap<String, Arc<RunControl>>>>,
}
impl OpenCodePlugin {
    fn new() -> Self {
        Self {
            pool: Arc::new(Mutex::new(ServerPool::default())),
            opening: Arc::new(tokio::sync::Mutex::new(())),
            interactions: Arc::new(Mutex::new(None)),
            daemon: Arc::new(Mutex::new(None)),
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }
    fn server_key(request: &Value) -> String {
        let instance = request.get("instance").cloned().unwrap_or(Value::Null);
        let env = env_of(request);
        let mut pairs: Vec<(&String, &String)> = env.iter().collect();
        pairs.sort();
        let local = request["runtimeTools"].as_array().filter(|tools| !tools.is_empty()).map(|_| &request["localSessionId"]);
        let config = json!({"env":pairs,"baseArgs":instance["baseArgs"],"providerOptions":instance["providerOptions"],"toolSession":local,
            "models":instance["models"],"skills":request["skills"],"mcpServers":request["mcpServers"],"runtimeTools":request["runtimeTools"]});
        let hash = format!("{:x}", Sha256::digest(config.to_string().as_bytes()));
        [
            instance["id"].as_str().unwrap_or("").to_string(),
            std::fs::canonicalize(request["cwd"].as_str().unwrap_or(""))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| request["cwd"].as_str().unwrap_or("").into()),
            executable_of(&instance),
            hash,
        ]
        .join("\0")
    }
    // Callers hold opening through registration/release, so a last-session
    // release cannot retire a server that another turn is about to borrow.
    async fn server_for(&self, request: &Value) -> anyhow::Result<Arc<ManagedServer>> {
        self.server_for_control(request, None).await
    }
    async fn server_for_control(&self, request: &Value, control: Option<&RunControl>) -> anyhow::Result<Arc<ManagedServer>> {
        anyhow::ensure!(
            !self.pool.lock().unwrap().closed,
            "OpenCode plugin was disposed"
        );
        let key = Self::server_key(request);
        let existing = self.pool.lock().unwrap().servers.get(&key).cloned();
        if let Some(existing) = existing {
            if existing.handle.is_alive() && existing.events.alive.load(Ordering::Acquire) {
                if let Some(tools) = &existing.runtime_tools { tools.bind(request)?; }
                return Ok(existing);
            }
            anyhow::ensure!(existing.terminals.load(Ordering::Acquire) == 0 && !existing.external_use.load(Ordering::Acquire),
                "OpenCode event channel was lost while a native terminal owns the server; close it before reconnecting");
            // The failed reader first stops its owned sessions. Do not restart
            // underneath that in-flight native interruption.
            let mut stopped = existing.events.stopped.subscribe();
            let stopped = tokio::time::timeout(Duration::from_secs(5), async {
                let _ = stopped.wait_for(|done| *done).await;
            })
            .await
            .is_ok();
            if existing.handle.is_alive()
                && stopped
                && !existing
                    .events
                    .interruption_confirmed
                    .load(Ordering::Acquire)
            {
                self.retire_if_unused(&existing).await;
            }
            anyhow::ensure!(!existing.handle.is_alive() || stopped && existing.events.interruption_confirmed.load(Ordering::Acquire),
                "OpenCode disconnection left unconfirmed native work; the shared server was retained");
            existing.close().await;
        }
        let server = self.launch_server(request, key.clone(), control).await?;
        self.pool
            .lock()
            .unwrap()
            .servers
            .insert(key, server.clone());
        Ok(server)
    }
    async fn launch_server(
        &self,
        request: &Value,
        key: String,
        control: Option<&RunControl>,
    ) -> anyhow::Result<Arc<ManagedServer>> {
        let instance = &request["instance"];
        let cwd = request["cwd"].as_str().unwrap_or("").to_string();
        let daemon = self.daemon.lock().unwrap().clone();
        let runtime_tools = runtime_tools::RuntimeTools::start(request, daemon).await?;
        let configured = runtime_tools.as_ref().map(|tools| tools.inject(request));
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let started = process::start(&ProcessRequest {
            command: executable_of(instance),
            args: vec![
                "serve".into(),
                "--hostname".into(),
                "127.0.0.1".into(),
                "--port".into(),
                port.to_string(),
            ],
            cwd: Some(cwd.clone()),
            env: Some(runtime_environment(configured.as_ref().unwrap_or(request))?),
            ..Default::default()
        })?;
        let base_url = format!("http://127.0.0.1:{port}");
        let handle = started.handle.clone();
        tokio::spawn(async move {
            let mut events = started.events;
            while events.recv().await.is_some() {}
        });
        let readiness = async {
            tokio::select! {
                ready = wait_for_server(&base_url, &cwd) => ready?,
                _ = handle.wait() => anyhow::bail!("OpenCode server exited before its HTTP transport was ready"),
            }
            Runtime::open(base_url.clone(), cwd.clone()).await
        };
        let interrupted = async {
            loop {
                if self.pool.lock().unwrap().closed || control.is_some_and(|control| control.cancelled.load(Ordering::Acquire)) { break; }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        };
        let ready = tokio::select! {
            ready = readiness => ready,
            _ = interrupted => Err(anyhow::anyhow!("OpenCode server startup was cancelled")),
        };
        match ready {
            Ok(events) => {
                if let Some(tools) = &runtime_tools {
                    if let Err(error) = tools.verify(&base_url, &cwd).await {
                        events.close(); handle.cancel().await; return Err(error);
                    }
                }
                Ok(Arc::new(ManagedServer {
                key,
                base_url,
                cwd,
                handle,
                events,
                terminals: AtomicUsize::new(0),
                external_use: AtomicBool::new(false),
                runtime_tools,
            }))},
            Err(error) => {
                handle.cancel().await;
                Err(error)
            }
        }
    }
    async fn retire_if_unused(&self, server: &Arc<ManagedServer>) {
        if server.events.has_sessions()
            || server.terminals.load(Ordering::Acquire) > 0
            || server.external_use.load(Ordering::Acquire)
        {
            return;
        }
        // Unknown/failed status is not proof of safety. Native TUI servers are
        // retained until unload because they can own untracked background jobs.
        let clear = async {
            let statuses = api_json(
                &server.base_url,
                &server.cwd,
                "/session/status",
                "GET",
                None,
            )
            .await
            .ok()?;
            if !statuses
                .as_object()?
                .values()
                .all(|status| status["type"] == "idle")
            {
                return None;
            }
            for path in ["/question", "/permission", "/pty"] {
                let values = api_json(&server.base_url, &server.cwd, path, "GET", None)
                    .await
                    .ok()?;
                if !values
                    .as_array()?
                    .iter()
                    .all(|item| path == "/pty" && item["status"] == "exited")
                {
                    return None;
                }
            }
            Some(())
        };
        if !matches!(
            tokio::time::timeout(Duration::from_secs(3), clear).await,
            Ok(Some(()))
        ) {
            return;
        }
        let removed = {
            let mut pool = self.pool.lock().unwrap();
            if pool
                .servers
                .get(&server.key)
                .is_some_and(|current| Arc::ptr_eq(current, server))
            {
                pool.servers.remove(&server.key);
                true
            } else {
                false
            }
        };
        if removed {
            server.close().await;
        }
    }
    async fn release_local(
        &self,
        local: &str,
        keep: Option<&Arc<ManagedServer>>,
    ) -> anyhow::Result<()> {
        let servers: Vec<_> = self
            .pool
            .lock()
            .unwrap()
            .servers
            .values()
            .cloned()
            .collect();
        for server in servers {
            if server.events.has_local(local) {
                anyhow::ensure!(
                    server.events.release(local).await,
                    "OpenCode did not confirm session interruption; shared server was retained"
                );
            }
            if !keep.is_some_and(|keep| Arc::ptr_eq(keep, &server)) {
                self.retire_if_unused(&server).await;
            }
        }
        Ok(())
    }
}

async fn wait_for_server(base_url: &str, cwd: &str) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let client = reqwest::Client::builder().no_proxy().build()?;
    while std::time::Instant::now() < deadline {
        let url = directory_url(base_url, cwd, "/session/status");
        if let Ok(response) = client.get(&url).timeout(std::time::Duration::from_secs(5)).send().await {
            if response.status().is_success() {
                return Ok(());
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }
    anyhow::bail!("Timed out waiting for OpenCode server")
}

fn directory_url(base_url: &str, cwd: &str, path: &str) -> String {
    format!("{}{}?directory={}", base_url, path, urlencoding(cwd))
}

fn urlencoding(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

async fn api_json(base_url: &str, cwd: &str, path: &str, method: &str, body: Option<Value>) -> anyhow::Result<Value> {
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(if path.ends_with("/summarize") { 1800 } else { 30 })).build()?;
    let url = directory_url(base_url, cwd, path);
    let request = match method {
        "POST" => client.post(&url),
        _ => client.get(&url),
    };
    let request = match &body {
        Some(body) => request.header("content-type", "application/json").json(body),
        None => request,
    };
    let response = request.send().await?;
    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        anyhow::bail!(
            "OpenCode server {method} {path} failed ({}){}",
            status.as_u16(),
            if detail.is_empty() { String::new() } else { format!(": {}", detail.chars().take(500).collect::<String>()) }
        );
    }
    if status.as_u16() == 204 {
        return Ok(Value::Null);
    }
    let text = response.text().await?;
    Ok(if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) })
}

// ---------------------------------------------------------------- event parsing

fn part_message_id(part: &Value) -> Option<&str> {
    ["id", "partID", "messageID"].into_iter().find_map(|key| part.get(key).and_then(Value::as_str))
}

#[derive(Default)]
struct PartStream {
    usage: HashMap<String, agenthub_plugin_sdk::usage::TurnUsage>,
    types: HashMap<String, String>,
    pending: HashMap<String, Vec<(Value, Value)>>,
}

impl PartStream {
    fn event(&mut self, value: &Value) -> Vec<Value> {
        let mut events = parse_opencode_event(value);
        let part = &value["part"];
        if let (Some(id), Some(usage)) = (part_message_id(part), events.iter().find(|e|e["kind"] == "usage").cloned()) {
            let session = part["sessionID"].as_str().or_else(||value["sessionID"].as_str()).unwrap_or("");
            events.push(self.usage.entry(session.to_string()).or_default().update(id,&usage));
        }
        events
    }

    fn update(&mut self, part: &Value, raw: &Value, delta: Option<&str>) -> Vec<Value> {
        let mut snapshot = parse_opencode_part(part, raw, delta);
        let mut events = vec![];
        if let (Some(id), Some(kind)) = (part_message_id(part), part["type"].as_str()) {
            if kind == "tool" {
                let Some(tool) = snapshot.iter_mut().find(|event| event["kind"] == "tool") else {
                    return snapshot;
                };
                if tool["phase"] == "started" && self.types.get(id).is_some_and(|previous| previous == "tool") {
                    tool["phase"] = json!("updated");
                }
            }
            self.types.insert(id.to_string(), kind.to_string());
            for (properties, raw) in self.pending.remove(id).unwrap_or_default() {
                events.extend(self.delta(&properties, &raw));
            }
        }
        events.extend(snapshot);
        if let (Some(id), Some(usage)) = (part_message_id(part), events.iter().find(|e| e["kind"] == "usage").cloned()) {
            let session = part["sessionID"].as_str().unwrap_or("");
            events.push(self.usage.entry(session.to_string()).or_default().update(id, &usage));
        }
        events
    }

    fn delta(&mut self, properties: &Value, raw: &Value) -> Vec<Value> {
        let Some(id) = properties["partID"].as_str().filter(|id| !id.is_empty()) else { return vec![] };
        let Some(text) = properties["delta"].as_str().filter(|s| !s.is_empty()) else { return vec![] };
        if properties["field"].as_str().is_some_and(|field| field != "text") { return vec![]; }
        let Some(kind) = self.types.get(id) else {
            self.pending.entry(id.to_string()).or_default().push((properties.clone(), raw.clone()));
            return vec![];
        };
        if kind != "text" && kind != "reasoning" { return vec![]; }
        vec![json!({"kind":if kind == "reasoning" {"thinking"} else {"message"},
            "phase":"delta", "messageId":id, "text":text, "raw":raw})]
    }
}

fn parse_opencode_part(part: &Value, raw: &Value, delta: Option<&str>) -> Vec<Value> {
    let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
    if part_type == "text" || part_type == "reasoning" {
        let kind = if part_type == "text" { "message" } else { "thinking" };
        let message_id = part_message_id(part);
        if let Some(delta) = delta {
            return vec![json!({
                "kind": kind,
                "phase": "delta",
                "messageId": message_id.map(str::to_string).map(Value::String).unwrap_or(Value::Null),
                "text": delta,
                "raw": raw
            })];
        }
        if part.get("time").and_then(|t| t.get("end")).is_none() {
            return vec![];
        }
    }
    let mapped_type = if part_type == "tool" { "tool_use" } else { &part_type.replace('-', "_") };
    parse_opencode_event(&json!({
        "type": mapped_type,
        "sessionID": part.get("sessionID").cloned().unwrap_or(Value::Null),
        "part": part,
        "raw": raw
    }))
}

/// Parses one `opencode run --format json` event (verified against 1.18.7).
fn parse_opencode_event(value: &Value) -> Vec<Value> {
    let mut events = vec![];
    if let Some(session_id) = value.get("sessionID").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        events.push(json!({ "kind": "session", "providerSessionId": session_id, "raw": value }));
    }
    let part = value.get("part").cloned().unwrap_or(Value::Null);
    let message_id = part_message_id(&part);
    match value.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => {
            if let Some(text) = part.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                events.push(json!({
                    "kind": "message",
                    "phase": "completed",
                    "messageId": message_id.map(str::to_string).map(Value::String).unwrap_or(Value::Null),
                    "text": text,
                    "raw": value
                }));
            }
        }
        "reasoning" => {
            if let Some(text) = part.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                events.push(json!({
                    "kind": "thinking",
                    "phase": "completed",
                    "messageId": message_id.map(str::to_string).map(Value::String).unwrap_or(Value::Null),
                    "text": text,
                    "raw": value
                }));
            }
        }
        "tool_use" => {
            let state = part.get("state").cloned().unwrap_or(Value::Null);
            let status = state.get("status").and_then(Value::as_str).unwrap_or("");
            // Pending tool parts are argument drafts; the tool has not started.
            if status == "pending" { return events; }
            events.push(json!({
                "kind": "tool",
                "callId": part.get("callID").cloned().unwrap_or(Value::Null),
                "name": part.get("tool").and_then(Value::as_str).unwrap_or("tool"),
                "phase": if status == "completed" || status == "error" { "completed" } else { "started" },
                "input": state.get("input").cloned().unwrap_or(Value::Null),
                "output": state.get("output").cloned().or_else(|| state.get("error").cloned()).unwrap_or(Value::Null),
                "success": if status == "completed" { json!(true) } else if status == "error" { json!(false) } else { Value::Null },
                "raw": value
            }));
            events.extend(file_changes::completed(&part, value));
        }
        "step_finish" => {
            if let Some(tokens) = part.get("tokens").filter(|t| t.is_object()) {
                let input = tokens.get("input").and_then(Value::as_i64);
                let cache_read = tokens.get("cache").and_then(|c| c.get("read")).and_then(Value::as_i64);
                let cache_write = tokens.get("cache").and_then(|c| c.get("write")).and_then(Value::as_i64);
                // Prompt-side footprint of the latest request: uncached input
                // + cache reads/writes.
                let context_used = if input.is_some() || cache_read.is_some() || cache_write.is_some() {
                    Some(input.unwrap_or(0) + cache_read.unwrap_or(0) + cache_write.unwrap_or(0))
                } else {
                    None
                };
                events.push(json!({
                    "kind": "usage",
                    "usageScope": "context",
                    "inputTokensIncludesCache": false,
                    "inputTokens": input.map(Value::from).unwrap_or(Value::Null),
                    "outputTokens": tokens.get("output").and_then(Value::as_i64).map(Value::from).unwrap_or(Value::Null),
                    "reasoningOutputTokens": tokens.get("reasoning").and_then(Value::as_i64).map(Value::from).unwrap_or(Value::Null),
                    "cachedInputTokens": cache_read.map(Value::from).unwrap_or(Value::Null),
                    "cacheCreationInputTokens": cache_write.map(Value::from).unwrap_or(Value::Null),
                    "contextUsed": context_used.map(Value::from).unwrap_or(Value::Null),
                    "raw": value
                }));
            }
        }
        "error" => {
            let error = value.get("error").cloned().unwrap_or(Value::Null);
            let message = error
                .get("data")
                .and_then(|d| d.get("message"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| error.get("name").and_then(Value::as_str).unwrap_or("opencode run failed").to_string());
            events.push(json!({ "kind": "status", "phase": "turn_failed", "raw": value }));
            events.push(json!({ "kind": "error", "message": message }));
        }
        _ => {}
    }
    events
}

fn with_subagent_dispatch(events: Vec<Value>, dispatch_id: &str) -> Vec<Value> {
    events
        .into_iter()
        .filter_map(|event| {
            let kind = event.get("kind").and_then(Value::as_str).unwrap_or("");
            if ["message", "thinking", "tool", "command", "file"].contains(&kind) {
                let mut mapped = event.as_object().cloned().unwrap_or_default();
                mapped.insert("subagentDispatchId".to_string(), json!(dispatch_id));
                Some(Value::Object(mapped))
            } else {
                // Child lifecycle and usage belong to the child, not the parent run.
                // In particular, a child session id must never replace the resume id.
                None
            }
        })
        .collect()
}

// ---------------------------------------------------------------- question/permission bridges

fn classify_question(properties: &Value) -> (bool, Vec<Value>, Vec<Value>) {
    let questions: Vec<Value> = properties
        .get("questions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, question)| {
            let options: Vec<Value> = question
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .enumerate()
                        .map(|(option_index, option)| {
                            let label = option
                                .get("label")
                                .and_then(Value::as_str)
                                .or_else(|| option.get("value").and_then(Value::as_str))
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("option-{}", option_index + 1));
                            let mut mapped = Map::new();
                            mapped.insert("id".to_string(), json!(label));
                            mapped.insert("label".to_string(), json!(label));
                            if let Some(description) = option.get("description").and_then(Value::as_str) {
                                mapped.insert("description".to_string(), json!(description));
                            }
                            Value::Object(mapped)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut mapped = Map::new();
            mapped.insert(
                "id".to_string(),
                question
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|s| json!(s))
                    .unwrap_or_else(|| json!(format!("question-{}", index + 1))),
            );
            if let Some(header) = question.get("header").and_then(Value::as_str) {
                mapped.insert("header".to_string(), json!(header));
            }
            mapped.insert("question".to_string(), question.get("question").cloned().unwrap_or_else(|| json!("")));
            if question.get("multiple").and_then(Value::as_bool) == Some(true)
                || question.get("multiSelect").and_then(Value::as_bool) == Some(true)
            {
                mapped.insert("multiSelect".to_string(), json!(true));
            }
            if question.get("custom").and_then(Value::as_bool) == Some(true) {
                mapped.insert("isOther".to_string(), json!(true));
            }
            if !options.is_empty() {
                mapped.insert("options".to_string(), Value::Array(options));
            }
            Value::Object(mapped)
        })
        .collect();
    let is_plan = questions.len() == 1 && is_plan_question(&questions[0], properties);
    let options = if is_plan {
        questions[0]
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|option| {
                let text = format!(
                    "{} {} {}",
                    option.get("id").and_then(Value::as_str).unwrap_or(""),
                    option.get("label").and_then(Value::as_str).unwrap_or(""),
                    option.get("description").and_then(Value::as_str).unwrap_or("")
                );
                let intent = if regex::Regex::new(r"(?i)(^|\b)(yes|approve|implement|build|proceed)(\b|$)|批准|执行|开始实现")
                    .map(|re| re.is_match(&text))
                    .unwrap_or(false)
                {
                    Some("approve")
                } else if regex::Regex::new(r"(?i)(^|\b)(no|revise|refine|keep planning|stay)(\b|$)|修改|继续计划")
                    .map(|re| re.is_match(&text))
                    .unwrap_or(false)
                {
                    Some("revise")
                } else if regex::Regex::new(r"(?i)(reject|deny|cancel|拒绝|取消)").map(|re| re.is_match(&text)).unwrap_or(false) {
                    Some("reject")
                } else {
                    None
                };
                let mut mapped = option.as_object().cloned().unwrap_or_default();
                if let Some(intent) = intent {
                    mapped.insert("intent".to_string(), json!(intent));
                }
                Value::Object(mapped)
            })
            .collect()
    } else {
        vec![]
    };
    (is_plan, questions, options)
}

fn is_plan_question(question: &Value, properties: &Value) -> bool {
    let tool = properties.get("tool").cloned().unwrap_or(Value::Null);
    let text = [
        tool.get("name").and_then(Value::as_str).or_else(|| tool.get("tool").and_then(Value::as_str)).unwrap_or("").to_string(),
        question.get("header").and_then(Value::as_str).unwrap_or("").to_string(),
        question.get("question").and_then(Value::as_str).unwrap_or("").to_string(),
        question
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|o| {
                vec![
                    o.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                    o.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                ]
            })
            .collect::<Vec<_>>()
            .join(" "),
    ]
    .join(" ");
    let plan = regex::Regex::new(r"(?i)(plan_exit|plan exit|plan|计划)").map(|re| re.is_match(&text)).unwrap_or(false);
    let action = regex::Regex::new(r"(?i)(build agent|implement|switch|start|执行|开始实现|切换)").map(|re| re.is_match(&text)).unwrap_or(false);
    plan && action
}

async fn read_plan(cwd: &str, question: &Value) -> Value {
    let text = question.get("question").and_then(Value::as_str).unwrap_or("");
    let path = regex::Regex::new(r"(?i)Plan at (.+?) is complete")
        .ok()
        .and_then(|re| re.captures(text))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string());
    let Some(path) = path else {
        return json!({ "content": "" });
    };
    let absolute = if std::path::Path::new(&path).is_absolute() {
        std::path::PathBuf::from(&path)
    } else {
        std::path::Path::new(cwd).join(&path)
    };
    let lower = absolute.to_string_lossy().to_lowercase();
    if !(lower.ends_with(".md") || lower.ends_with(".mdown")) {
        return json!({ "content": "", "sourcePath": path });
    }
    let content = std::fs::read_to_string(&absolute).unwrap_or_default();
    json!({ "content": content, "sourcePath": path })
}

// ---------------------------------------------------------------- the run loop

#[async_trait::async_trait]
impl ProviderPlugin for OpenCodePlugin {
    async fn native_resources(&self, instance: &Value, cwd: &str, _session: &Value) -> anyhow::Result<Vec<Value>> {
        use agenthub_plugin_sdk::native_resources::{json_file, jsonc, strings, Resources};
        let mut resources = Resources::new(instance, cwd);
        let home = resources.path("OPENCODE_CONFIG_DIR").unwrap_or_else(||resources.path("XDG_CONFIG_HOME")
            .unwrap_or_else(||resources.home.join(".config")).join("opencode"));
        let mut configs = ["opencode.jsonc", "opencode.json"].map(|name| home.join(name)).into_iter().collect::<Vec<_>>();
        if !cwd.is_empty() && resources.env_value("OPENCODE_DISABLE_PROJECT_CONFIG").as_deref() != Some("true") {
            configs.splice(0..0, ["opencode.jsonc", "opencode.json"].map(|name| resources.cwd.join(name)));
            resources.skills(&resources.cwd.join(".opencode/skills"), &[]);
            resources.skills(&resources.cwd.join(".opencode/skill"), &[]);
            resources.skills(&resources.cwd.join(".agents/skills"), &[]);
        }
        if let Some(path) = resources.path("OPENCODE_CONFIG") { configs.insert(0, path); }
        if let Some(content) = resources.env_value("OPENCODE_CONFIG_CONTENT") {
            let config = jsonc(&content);
            resources.mcp(&home.join("opencode.json"), &config["mcp"], &[]);
            for path in strings(&config["skills"]["paths"]) { resources.skills(&resources.cwd.join(path), &[]); }
        }
        for path in configs {
            let config = json_file(&path);
            resources.mcp(&path, &config["mcp"], &[]);
            for dir in strings(&config["skills"]["paths"]) { if let Some(parent) = path.parent() { resources.skills(&parent.join(dir), &[]); } }
        }
        resources.skills(&home.join("skills"), &[]);
        resources.skills(&home.join("skill"), &[]);
        Ok(resources.finish())
    }
    fn native_terminal_supported(&self) -> bool {
        true
    }
    async fn terminal_plan(
        &self,
        request: &Value,
        resume: Option<String>,
    ) -> anyhow::Result<Value> {
        let _opening = self.opening.lock().await;
        let server = self.server_for(request).await?;
        let environment=runtime_environment(request)?;
        server.external_use.store(true, Ordering::Release);
        let session=match resume {
            Some(session)=>session,
            None=>api_json(&server.base_url,&server.cwd,"/session","POST",Some(json!({"title":"Nautilo native terminal"}))).await?["id"].as_str().filter(|id|!id.is_empty()).ok_or_else(||anyhow::anyhow!("OpenCode server did not return a native session ID"))?.to_string(),
        };
        let (output,_events)=mpsc::unbounded_channel();
        let binding=request["sessionBindingId"].as_str().map(str::to_string).unwrap_or_else(||next_native_id("terminal-binding"));
        let daemon=self.daemon.lock().unwrap().clone();let legacy=self.interactions.lock().unwrap().clone();
        let route=Route::new(&binding,request,output,daemon,legacy).await;
        route.finish(0,None);
        server.events.park(&session,route.clone())?;
        server.events.pause_terminal_interactions(&route.local_id);
        let token = next_native_id("terminal");
        server.terminals.fetch_add(1, Ordering::AcqRel);
        server.external_use.store(true, Ordering::Release);
        self.pool
            .lock()
            .unwrap()
            .terminals
            .insert(token.clone(), server.clone());
        let mut args = vec!["attach".to_string(), server.base_url.clone()];
        args.extend(["--session".into(), session.clone()]);
        Ok(
            json!({"command":executable_of(&request["instance"]),"args":args,"env":environment,"token":token,"providerSessionId":session}),
        )
    }
    async fn close_terminal(&self, token: &str) {
        let _opening = self.opening.lock().await;
        let server = self.pool.lock().unwrap().terminals.remove(token);
        if let Some(server) = server {
            server.terminals.fetch_sub(1, Ordering::AcqRel);
            self.retire_if_unused(&server).await;
        }
    }

    fn descriptor(&self) -> Value {
        descriptor()
    }

    fn capabilities(&self)->Value {
        agenthub_plugin_sdk::capabilities::with_profile(json!({
            "structuredOutput": true,
            "textOutput": true,
            "interactiveStdin": false,
            "nativeResume": true,
            "sessionBackgroundEvents": true,
            "nativeHistory": true,
            "nativeEventIdentities": true,
            "sharedTerminalServer": true,
            "nativeExperienceVersion": 1,
            "pty": false
        }),native_experience::declarations())
    }

    fn set_interaction_channel(&self, channel: Arc<dyn agenthub_plugin_sdk::InteractionChannel>) {
        *self.interactions.lock().unwrap() = Some(channel);
    }
    async fn read_session_history(&self, request: &Value, session: &str) -> anyhow::Result<Option<Value>> {
        if !base_args(&request["instance"]).is_empty() {return Ok(None);}
        history::read(self, request, session).await.map(Some)
    }
    async fn resume_terminal_events(&self,request:&Value,session:&str,snapshot:&Value)->anyhow::Result<()> {
        let _opening=self.opening.lock().await;
        let server=self.server_for(request).await?;
        let local=request["localSessionId"].as_str().ok_or_else(||anyhow::anyhow!("A local session is required"))?;
        if !server.events.has_local(local) {
            agenthub_plugin_sdk::history::validate(snapshot,session)?;
            let (output,_events)=mpsc::unbounded_channel();
            let binding=request["sessionBindingId"].as_str().ok_or_else(||anyhow::anyhow!("A session event binding is required"))?;
            let daemon=self.daemon.lock().unwrap().clone();let legacy=self.interactions.lock().unwrap().clone();
            let route=Route::new(binding,request,output,daemon,legacy).await;
            route.finish(0,None);server.events.park(session,route.clone())?;
            server.events.seed_history(session,&route,snapshot);
        }
        server.events.resume_terminal_interactions(local).await
    }

    fn set_daemon_channel(&self, channel: Arc<dyn agenthub_plugin_sdk::DaemonChannel>) {
        *self.daemon.lock().unwrap() = Some(channel);
    }

    async fn detect(&self, instance: &Value) -> Value {
        let executable = executable_of(instance);
        let (version, version_code) = capture(&executable, &["--version"], None).await;
        if version_code != Some(0) {
            return json!({
                "installed": false,
                "executable": executable,
                "error": if version.is_empty() { format!("exit {}", version_code.map(|c| c.to_string()).unwrap_or_else(|| "unknown".to_string())) } else { version }
            });
        }
        let (help, help_code) = capture(&executable, &["--help"], None).await;
        json!({
            "installed": true,
            "compatible": help_code == Some(0),
            "executable": executable,
            "version": version.trim(),
            "help": help.chars().take(16_384).collect::<String>(),
            "error": if help_code == Some(0) { Value::Null } else { Value::String(if help.is_empty() { format!("help exited with {}", help_code.map(|c| c.to_string()).unwrap_or_else(|| "unknown".to_string())) } else { help }) }
        })
    }

    async fn list_models(&self, instance: &Value, context: &Value) -> anyhow::Result<Value> {
        let executable = executable_of(instance);
        let env = context["env"].as_object().map(|_| env_of(context));
        let (text, code) = capture(&executable, &["models", "--verbose"], env).await;
        if code != Some(0) {
            anyhow::bail!(if text.trim().is_empty() {
                format!("opencode models --verbose exited with {}", code.map(|c| c.to_string()).unwrap_or_else(|| "unknown".to_string()))
            } else {
                text.trim().to_string()
            });
        }
        let mut catalog = parse_opencode_models(&text);
        if instance.pointer("/providerOptions/nativeLogin") == Some(&json!(true)) {
            if let Some(models) = catalog["models"].as_array_mut() { models.retain(|model| model["id"].as_str().is_some_and(|id| id.starts_with("opencode/") || id.starts_with("opencode-go/"))); }
        }
        Ok(catalog)
    }

    async fn start(
        &self,
        run_id: &str,
        request: Value,
        resume: Option<String>,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<Value>> {
        if request.pointer("/instance/providerOptions/nativeLogin") == Some(&json!(true)) {
            anyhow::ensure!(request["model"].as_str().is_some_and(|model| model.starts_with("opencode/") || model.starts_with("opencode-go/")), "Select an OpenCode free, Zen or Go model");
        }
        if request["providerCommand"] == "compact" && resume.is_none() {
            anyhow::bail!("OpenCode context compaction requires an existing provider session");
        }
        agenthub_plugin_sdk::images::read_request_images(&request)?;
        anyhow::ensure!(
            !self.pool.lock().unwrap().closed,
            "OpenCode plugin was disposed"
        );
        let control = Arc::new(RunControl {
            local_id: request["localSessionId"].as_str().unwrap_or(run_id).into(),
            ..Default::default()
        });
        self.active
            .lock()
            .unwrap()
            .insert(run_id.into(), control.clone());
        let (sender, receiver) = mpsc::unbounded_channel();
        let plugin = self.clone();
        let run_id = run_id.to_string();
        tokio::spawn(async move {
            let result = if !base_args(&request["instance"]).is_empty()
                && request["providerCommand"].is_null()
            {
                let mut args = start_args(&request["instance"], &request);
                if let Some(resume) = resume {
                    args.extend(["--session".into(), resume]);
                }
                match plugin.spawn_run(&control, request, args).await {
                    Ok(mut events) => {
                        while let Some(mut event) = events.recv().await {
                            let exit = event["kind"] == "exit";
                            if exit && control.cancelled.load(Ordering::Acquire) {
                                event["exitCode"] = json!(130);
                            }
                            let _ = sender.send(event);
                            if exit {
                                break;
                            }
                        }
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            } else {
                plugin
                    .server_run(&run_id, &control, request, resume, sender.clone())
                    .await
            };
            if let Err(error) = result {
                if !control.cancelled.load(Ordering::Acquire) {
                    let _ = sender.send(json!({"kind":"error","message":error.to_string()}));
                }
                let _ = sender.send(json!({"kind":"exit","exitCode":if control.cancelled.load(Ordering::Acquire) {130} else {1}}));
            }
            plugin.active.lock().unwrap().remove(&run_id);
        });
        Ok(receiver)
    }
    async fn cancel(&self, run_id: &str) {
        let control = self.active.lock().unwrap().get(run_id).cloned();
        let Some(control) = control else { return };
        control.cancelled.store(true, Ordering::Release);
        let native = control.native.lock().unwrap().clone();
        if let Some((server, route)) = native {
            if route.foreground() {
                route.cancelled.store(true, Ordering::Release);
                let confirmed = server.events.interrupt(&route, 130, None).await;
                if !confirmed {
                    route.emit(json!({"kind":"raw","stream":"stderr","text":"OpenCode interruption was not confirmed; the shared server is retained"}));
                }
            }
        }
        let process = control.process.lock().unwrap().clone();
        if let Some(process) = process {
            process.cancel().await;
        }
    }
    async fn release_session(&self, request: &Value) -> anyhow::Result<()> {
        let Some(local) = request["localSessionId"].as_str() else {
            return Ok(());
        };
        let controls: Vec<_> = self
            .active
            .lock()
            .unwrap()
            .values()
            .filter(|c| c.local_id == local)
            .cloned()
            .collect();
        for control in controls {
            control.cancelled.store(true, Ordering::Release);
            let process = control.process.lock().unwrap().clone();
            if let Some(process) = process {
                process.cancel().await;
            }
        }
        let _opening = self.opening.lock().await;
        self.release_local(local, None).await
    }
    async fn dispose(&self) {
        self.pool.lock().unwrap().closed = true;
        let controls: Vec<_> = self.active.lock().unwrap().values().cloned().collect();
        for control in &controls {
            control.cancelled.store(true, Ordering::Release);
        }
        let _opening = self.opening.lock().await;
        let servers: Vec<_> = {
            let mut pool = self.pool.lock().unwrap();
            pool.closed = true;
            pool.terminals.clear();
            pool.servers.drain().map(|(_, server)| server).collect()
        };
        for server in servers {
            server.close().await;
        }
        for control in controls {
            let process = control.process.lock().unwrap().clone();
            if let Some(process) = process {
                process.cancel().await;
            }
        }
    }


}

impl OpenCodePlugin {
    async fn spawn_run(&self, control: &Arc<RunControl>, request: Value, args: Vec<String>) -> anyhow::Result<mpsc::UnboundedReceiver<Value>> {
        agenthub_plugin_sdk::images::read_request_images(&request)?;
        let instance = request.get("instance").cloned().unwrap_or(Value::Null);
        let daemon = self.daemon.lock().unwrap().clone();
        let tools = runtime_tools::RuntimeTools::start(&request, daemon).await?;
        let configured = tools.as_ref().map(|tools| tools.inject(&request));
        let started = process::start(&ProcessRequest {
            command: executable_of(&instance),
            args,
            cwd: request.get("cwd").and_then(Value::as_str).map(str::to_string),
            env: Some(runtime_environment(configured.as_ref().unwrap_or(&request))?),
            timeout_ms: request.get("timeoutMs").and_then(Value::as_u64),
            idle_timeout_ms: request.get("idleTimeoutMs").and_then(Value::as_u64),
            max_output_bytes: Some(request.get("maxOutputBytes").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(20 * 1024 * 1024)),
            ..Default::default()
        })?;
        *control.process.lock().unwrap() = Some(started.handle.clone());
        if control.cancelled.load(Ordering::Acquire) { started.handle.cancel().await; }
        started.handle.end_stdin();
        let (sender, receiver) = mpsc::unbounded_channel::<Value>();
        tokio::spawn(async move {
            let _tools = tools;
            let _ = sender.send(json!({ "kind": "commands", "commands": native_commands() }));
            let mut pending_stdout = String::new();
            let mut pending_stderr = String::new();
            let mut events = started.events;
            let mut parts = PartStream::default();
            while let Some(event) = events.recv().await {
                let is_stdout = matches!(&event, ProcessEvent::Stdout(_));
                match event {
                    ProcessEvent::Stdout(text) | ProcessEvent::Stderr(text) => {
                        let buffer = if is_stdout { &mut pending_stdout } else { &mut pending_stderr };
                        buffer.push_str(&text);
                        let mut lines: Vec<String> = buffer.split('\n').map(str::to_string).collect();
                        *buffer = lines.pop().unwrap_or_default();
                        for line in lines {
                            let line = line.trim_end_matches('\r');
                            if line.trim().is_empty() {
                                continue;
                            }
                            let parsed = serde_json::from_str::<Value>(line).ok().map(|v| parts.event(&v)).unwrap_or_default();
                            if parsed.is_empty() {
                                let _ = sender.send(json!({ "kind": "raw", "stream": if is_stdout { "stdout" } else { "stderr" }, "text": line }));
                            } else {
                                for event in parsed {
                                    if sender.send(event).is_err() {
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    ProcessEvent::Exit { exit_code, .. } => {
                        for (stream,buffer) in [("stdout",&mut pending_stdout),("stderr",&mut pending_stderr)] {
                            let text = std::mem::take(buffer);
                            if text.trim().is_empty() {continue;}
                            let parsed=serde_json::from_str::<Value>(&text).ok().map(|value|parts.event(&value)).unwrap_or_default();
                            if parsed.is_empty() { let _=sender.send(json!({"kind":"raw","stream":stream,"text":text})); }
                            else {for event in parsed {let _=sender.send(event);}}
                        }
                        let _ = sender.send(json!({ "kind": "exit", "exitCode": exit_code }));
                        return;
                    }
                    ProcessEvent::Error(message) => {
                        let _ = sender.send(json!({ "kind": "error", "message": message }));
                    }
                    ProcessEvent::Timeout { reason } => {
                        let _ = sender.send(json!({ "kind": "timeout", "reason": reason }));
                    }
                }
            }
        });
        Ok(receiver)
    }

    async fn server_run(
        &self,
        run_id: &str,
        control: &Arc<RunControl>,
        request: Value,
        resume: Option<String>,
        sender: mpsc::UnboundedSender<Value>,
    ) -> anyhow::Result<()> {
        let attached = Instant::now();
        let daemon = self.daemon.lock().unwrap().clone();
        let interactions = self.interactions.lock().unwrap().clone();
        let route = Route::new(run_id, &request, sender.clone(), daemon, interactions).await;
        let server;
        let session_id;
        let user_message = next_native_id("msg");
        {
            let _opening = self.opening.lock().await;
            if control.cancelled.load(Ordering::Acquire) {
                route.cancelled.store(true, Ordering::Release);
                route.finish(130, None);
                return Ok(());
            }
            let (reused, reason) = {
                let pool = self.pool.lock().unwrap();
                match pool.servers.get(&Self::server_key(&request)) {
                    Some(s) if s.handle.is_alive() && s.events.alive.load(Ordering::Acquire) => (true, "resident"),
                    Some(_) => (false, "process_exited"),
                    None if pool.servers.values().any(|s| s.events.has_local(&route.local_id)) => (false, "configuration_changed"),
                    None => (false, "first_use"),
                }
            };
            server = self.server_for_control(&request, Some(control)).await?;
            if control.cancelled.load(Ordering::Acquire) {
                self.retire_if_unused(&server).await;
                route.cancelled.store(true, Ordering::Release);
                route.finish(130, None);
                return Ok(());
            }
            // Changed account/config identity must detach the old local binding.
            let previous: Vec<_> = self
                .pool
                .lock()
                .unwrap()
                .servers
                .values()
                .filter(|s| !Arc::ptr_eq(s, &server) && s.events.has_local(&route.local_id))
                .cloned()
                .collect();
            for old in previous {
                anyhow::ensure!(
                    old.events.release(&route.local_id).await,
                    "Previous OpenCode session could not be interrupted"
                );
                self.retire_if_unused(&old).await;
            }
            session_id = match resume {
                Some(id) => id,
                None => api_json(&server.base_url, &server.cwd, "/session", "POST", Some(json!({"title":request["prompt"].as_str().unwrap_or("").chars().take(80).collect::<String>()}))).await?["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(||anyhow::anyhow!("OpenCode server did not return a session id"))?.to_string(),
            };
            server
                .events
                .begin(&session_id, &user_message, route.clone())?;
            *control.native.lock().unwrap() = Some((server.clone(), route.clone()));
            let _ = sender.send(json!({"kind":"status","phase":"runtime_ready","raw":{"providerId":"opencode","transport":"http-sse","reused":reused,"reason":reason,"pid":server.handle.pid,"attachMs":attached.elapsed().as_millis()}}));
            let _ = sender.send(json!({"kind":"status","phase":"runtime_capabilities","raw":{"providerId":"opencode","source":"native-handshake","transport":"http-sse","reported":{"sessionStatusReady":true,"sessionBackgroundEvents":true}}}));
            let _ = sender.send(json!({"kind":"commands","commands":native_commands()}));
            let _ = sender.send(json!({"kind":"session","providerSessionId":session_id,"raw":{"providerUserMessageId":user_message}}));
            let _ = sender.send(json!({"kind":"status","phase":"turn_started"}));
        }
        if control.cancelled.load(Ordering::Acquire) {
            self.cancel(run_id).await;
            return Ok(());
        }
        let began = Instant::now();
        let mut done = route.done.subscribe();
        let mut submission = Box::pin(submit_prompt(
            &request,
            &server.base_url,
            &server.cwd,
            &session_id,
            &user_message,
        ));
        let mut submitted = false;
        let mut interval = tokio::time::interval(Duration::from_millis(25));
        loop {
            tokio::select! {
                _ = async { let _ = done.wait_for(|finished| *finished).await; } => break,
                result = &mut submission, if !submitted => {
                    submitted = true;
                    match result {
                        Ok(()) if request["providerCommand"] == "compact" => route.finish(0, None),
                        Err(error) => { server.events.interrupt(&route, 1, Some(&error.to_string())).await; },
                        _ => {}
                    }
                },
                _ = interval.tick() => {
                    if control.cancelled.load(Ordering::Acquire) { self.cancel(run_id).await; break; }
                    if let Some(reason) = route.limit(&request, began) {
                        if reason != "receiver_closed" { route.emit(json!({"kind":"timeout","reason":reason})); }
                        server.events.interrupt(&route, 1, Some(reason)).await;
                        break;
                    }
                }
            }
        }
        Ok(())
    }


}

fn next_native_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let count = NEXT.fetch_add(1, Ordering::Relaxed);
    // OpenCode accepts caller-supplied IDs with the native prefix. Retain its
    // sortable 48-bit time encoding; the suffix separates processes and calls.
    let time = ((chrono::Utc::now().timestamp_millis() as u64) << 12) | (count & 0xfff);
    format!(
        "{prefix}_{:012x}{:08x}{:06x}",
        time & 0xffffffffffff,
        std::process::id(),
        count & 0xffffff
    )
}

async fn submit_prompt(
    request: &Value,
    base_url: &str,
    cwd: &str,
    session_id: &str,
    user_message: &str,
) -> anyhow::Result<()> {
    if request.get("providerCommand").and_then(Value::as_str) == Some("compact") {
        let model = resolve_summarize_model(
            &base_url,
            &cwd,
            &session_id,
            request.get("model").and_then(Value::as_str),
        )
        .await?;
        api_json(
            &base_url,
            &cwd,
            &format!("/session/{}/summarize", urlencoding(&session_id)),
            "POST",
            Some(model),
        )
        .await?;
    } else {
        let instance = request.get("instance").cloned().unwrap_or(Value::Null);
        let mode = request
            .get("permissionMode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string)
            .or_else(|| {
                instance
                    .get("providerOptions")
                    .and_then(|o| o.get("permissionMode"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_string)
            });
        let mut parts = vec![
            json!({ "type": "text", "text": request.get("prompt").and_then(Value::as_str).unwrap_or("") }),
        ];
        for image in agenthub_plugin_sdk::images::read_request_images(&request)? {
            let url = reqwest::Url::from_file_path(&image.path).map_err(|_| {
                anyhow::anyhow!("Invalid absolute image path: {}", image.path.display())
            })?;
            parts.push(json!({
                "type": "file", "url": url.as_str(),
                "filename": image.path.file_name().map(|s|s.to_string_lossy()),
                "mime": image.mime_type
            }));
        }
        let mut body = Map::new();
        let selected = request.get("model").and_then(Value::as_str).map(|model| {
            if instance.pointer("/providerOptions/runtimeConnectionId").is_some()
                && instance.pointer("/providerOptions/nativeLogin") != Some(&json!(true))
            {
                format!("nautilo/{model}")
            } else {
                model.to_string()
            }
        });
        if let Some(model) = opencode_model(selected.as_deref()) {
            body.insert("model".to_string(), model);
        }
        if let Some(effort) = request
            .get("reasoningEffort")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            body.insert("variant".to_string(), json!(effort));
        }
        if let Some(mode) = mode.as_deref() {
            if mode == "plan" || mode == "build" {
                body.insert("agent".to_string(), json!(mode));
            }
        }
        body.insert("parts".to_string(), Value::Array(parts));
        body.insert("messageID".to_string(), json!(user_message));
        api_json(
            &base_url,
            &cwd,
            &format!("/session/{}/prompt_async", urlencoding(&session_id)),
            "POST",
            Some(Value::Object(body)),
        )
        .await?;
    }
    Ok(())
}

fn opencode_model(model: Option<&str>) -> Option<Value> {
    let model = model?;
    let slash = model.find('/')?;
    if slash == 0 {
        return None;
    }
    Some(json!({ "providerID": &model[..slash], "modelID": &model[slash + 1..] }))
}

async fn resolve_summarize_model(base_url: &str, cwd: &str, session_id: &str, model: Option<&str>) -> anyhow::Result<Value> {
    if let Some(model) = opencode_model(model) {
        return Ok(model);
    }
    let messages = api_json(base_url, cwd, &format!("/session/{}/message", urlencoding(session_id)), "GET", None).await?;
    let list = messages.as_array().cloned().unwrap_or_default();
    for entry in list.iter().rev() {
        let info = entry.get("info").cloned().unwrap_or(Value::Null);
        if info.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let provider = info.get("providerID").and_then(Value::as_str);
        let model = info.get("modelID").and_then(Value::as_str);
        if let (Some(provider), Some(model)) = (provider, model) {
            return Ok(json!({ "providerID": provider, "modelID": model }));
        }
    }
    anyhow::bail!("OpenCode summarize needs a model; pick a session model first")
}

async fn handle_question(
    base_url: &str,
    cwd: &str,
    properties: &Value,
    interactions: Option<Arc<dyn agenthub_plugin_sdk::InteractionChannel>>,
    run_id: &str,
) -> anyhow::Result<()> {
    let request_id = properties
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| properties.get("requestID").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    if request_id.is_empty() {
        return Ok(());
    }
    let reject_path = format!("/question/{}/reject", urlencoding(&request_id));
    let reject = || api_json(base_url, cwd, &reject_path, "POST", None);
    let Some(channel) = interactions else {
        reject().await?;
        return Ok(());
    };
    let channel = channel.clone();
    let (is_plan, questions, options) = classify_question(properties);
    if is_plan {
        let question = questions.first().cloned().unwrap_or(Value::Null);
        let plan = read_plan(cwd, &question).await;
        let response = channel
            .ask(run_id, json!({ "kind": "plan_approval", "nativeRequestId":request_id, "providerSessionId":properties["sessionID"], "title": "计划已就绪", "plan": plan, "options": options }))
            .await;
        let option_id = response.get("optionId").and_then(Value::as_str);
        let selected = options.iter().find(|option| option.get("id").and_then(Value::as_str) == option_id);
        if response.get("outcome").and_then(Value::as_str) == Some("selected") {
            if let Some(selected) = selected {
                let label = selected.get("label").cloned().unwrap_or(Value::Null);
                api_json(
                    base_url,
                    cwd,
                    &format!("/question/{}/reply", urlencoding(&request_id)),
                    "POST",
                    Some(json!({ "answers": [[label]] })),
                )
                .await?;
                return Ok(());
            }
        }
        reject().await?;
        return Ok(());
    }
    let response = channel
        .ask(run_id, json!({ "kind": "question", "nativeRequestId":request_id, "providerSessionId":properties["sessionID"], "title": "OpenCode question", "questions": questions }))
        .await;
    if response.get("outcome").and_then(Value::as_str) != Some("selected") {
        reject().await?;
        return Ok(());
    }
    let answers: Vec<Value> = questions
        .iter()
        .map(|question| {
            let id = question.get("id").and_then(Value::as_str).unwrap_or("");
            response.get("answers").and_then(|a| a.get(id)).cloned().unwrap_or_else(|| json!([]))
        })
        .collect();
    api_json(
        base_url,
        cwd,
        &format!("/question/{}/reply", urlencoding(&request_id)),
        "POST",
        Some(json!({ "answers": answers })),
    )
    .await?;
    Ok(())
}

async fn handle_permission(
    base_url: &str,
    cwd: &str,
    properties: &Value,
    interactions: Option<Arc<dyn agenthub_plugin_sdk::InteractionChannel>>,
    run_id: &str,
) -> anyhow::Result<()> {
    let request_id = properties
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| properties.get("requestID").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    if request_id.is_empty() {
        return Ok(());
    }
    let mut reply = "reject".to_string();
    if let Some(channel) = interactions.clone() {
        let patterns: Vec<String> = properties
            .get("patterns")
            .and_then(Value::as_array)
            .map(|p| p.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let mut detail_parts = patterns;
        if let Some(metadata) = properties.get("metadata") {
            detail_parts.push(serde_json::to_string_pretty(metadata).unwrap_or_default());
        }
        let response = channel
            .ask(
                run_id,
                json!({
                    "kind": "approval", "nativeRequestId":request_id, "providerSessionId":properties["sessionID"],
                    "title": properties.get("permission").and_then(Value::as_str).unwrap_or("OpenCode permission"),
                    "detail": detail_parts.join("\n"),
                    "options": [
                        { "id": "once", "label": "Allow once" },
                        { "id": "always", "label": "Always allow" },
                        { "id": "reject", "label": "Reject" }
                    ]
                }),
            )
            .await;
        if response.get("outcome").and_then(Value::as_str) == Some("selected") {
            if let Some(option_id) = response.get("optionId").and_then(Value::as_str) {
                reply = match option_id {
                    "once" | "always" => option_id.to_string(),
                    _ => "reject".to_string(),
                };
            }
        }
    }
    api_json(
        base_url,
        cwd,
        &format!("/permission/{}/reply", urlencoding(&request_id)),
        "POST",
        Some(json!({ "reply": reply })),
    )
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- models

/// Parses `opencode models --verbose`: one provider/model id line per model,
/// each followed by a pretty-printed JSON block.
fn parse_opencode_models(text: &str) -> Value {
    let mut models: Vec<Value> = vec![];
    let mut json_lines: Option<Vec<String>> = None;
    let id_line = regex::Regex::new(r"^[\w.-]+/[\w.:-]+$").unwrap();
    for line in text.lines() {
        if let Some(buffer) = &mut json_lines {
            buffer.push(line.to_string());
            // Only a brace at column 0 closes the model's block.
            if line == "}" {
                let block = buffer.join("\n");
                json_lines = None;
                if let Some(last) = models.last_mut() {
                    enrich_model(last, &block);
                }
            }
            continue;
        }
        let trimmed = line.trim();
        if line == "{" {
            json_lines = Some(vec![line.to_string()]);
        } else if id_line.is_match(trimmed) {
            models.push(json!({
                "id": trimmed,
                "displayName": trimmed,
                "isDefault": false,
                "capabilities": [],
                "reasoningEfforts": [],
                "serviceTiers": []
            }));
        }
    }
    json!({
        "providerId": "opencode",
        "models": models,
        "source": "provider_cli",
        "fetchedAt": now_iso()
    })
}

fn enrich_model(model: &mut Value, json_text: &str) {
    let Ok(meta) = serde_json::from_str::<Value>(json_text) else {
        return;
    };
    let Some(object) = model.as_object_mut() else { return };
    let mut pricing = Map::new();
    for (source, target) in [("input", "input"), ("output", "output"), ("cache_read", "cacheRead"), ("cache_write", "cacheWrite")] {
        if let Some(value) = meta["cost"][source].as_f64().filter(|value| value.is_finite() && *value >= 0.0) { pricing.insert(target.into(), json!(value)); }
    }
    if !pricing.is_empty() { object.insert("pricing".into(), Value::Object(pricing)); }
    if let Some(name) = meta.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        object.insert("displayName".to_string(), json!(name));
    }
    if let Some(context) = meta.get("limit").and_then(|l| l.get("context")).and_then(Value::as_i64) {
        object.insert("contextWindow".to_string(), json!(context));
    }
    if let Some(status) = meta.get("status").and_then(Value::as_str) {
        if status != "active" {
            object.insert("description".to_string(), json!(format!("status: {status}")));
        }
    }
    // Reasoning efforts are the model's variant keys (run --variant <key>).
    if let Some(variants) = meta.get("variants").and_then(Value::as_object) {
        object.insert("reasoningEfforts".to_string(), json!(variants.keys().collect::<Vec<_>>()));
    }
}

fn start_args(instance: &Value, request: &Value) -> Vec<String> {
    let mut args = base_args(instance);
    if !args.iter().any(|arg|arg=="run") { args.push("run".into()); }
    set_cli_flag(&mut args, "--format", "json", None);
    if let Some(model) = request["model"].as_str().filter(|m|!m.is_empty()) { set_cli_flag(&mut args,"--model",model,Some("-m")); }
    if let Some(effort) = request["reasoningEffort"].as_str().filter(|e|!e.is_empty()) { set_cli_flag(&mut args,"--variant",effort,None); }
    if let Some(mode) = request["permissionMode"].as_str().filter(|mode|["build","plan"].contains(mode)) { set_cli_flag(&mut args,"--agent",mode,None); }
    args.push(request["prompt"].as_str().unwrap_or("").to_string());
    if let Some(paths) = request["localImagePaths"].as_array().filter(|paths|!paths.is_empty()) {
        args.push("--file".into());
        for path in paths.iter().filter_map(Value::as_str) {
            args.push(std::path::Path::new(request["cwd"].as_str().unwrap_or(".")).join(path).to_string_lossy().into_owned());
        }
    }
    args
}

fn set_cli_flag(args: &mut Vec<String>, flag: &str, value: &str, alias: Option<&str>) {
    let mut index=0;
    while index < args.len() {
        if args[index] == flag || alias == Some(args[index].as_str()) {
            args.remove(index); if index < args.len() { args.remove(index); }
        } else if args[index].starts_with(&format!("{flag}=")) { args.remove(index); }
        else {index+=1;}
    }
    args.extend([flag.into(),value.into()]);
}

#[tokio::main]
async fn main() {
    agenthub_plugin_sdk::serve(OpenCodePlugin::new()).await;
}
#[cfg(test)]
mod audit_tests {
    use super::*;
    #[test]
    fn tool_pending_is_not_a_start_and_progress_keeps_the_same_call() {
        let mut stream = PartStream::default();
        let mut part = json!({"id":"part-read","type":"tool","tool":"read","callID":"call-read",
            "state":{"status":"pending","input":{}}});
        let snapshot = stream.update(&part, &Value::Null, None);
        assert!(snapshot.iter().all(|event| event["kind"] != "tool"));

        part["state"] = json!({"status":"running","input":{"filePath":"src/main.rs"}});
        for phase in ["started", "updated"] {
            let snapshot = stream.update(&part, &Value::Null, None);
            let tool = snapshot.iter().find(|event| event["kind"] == "tool").unwrap();
            assert_eq!(tool["callId"], "call-read");
            assert_eq!(tool["phase"], phase);
            assert_eq!(tool["input"]["filePath"], "src/main.rs");
        }

        part["state"]["status"] = json!("completed");
        part["state"]["output"] = json!("file contents");
        let snapshot = stream.update(&part, &Value::Null, None);
        let tool = snapshot.iter().find(|event| event["kind"] == "tool").unwrap();
        assert_eq!(tool["callId"], "call-read");
        assert_eq!(tool["phase"], "completed");
        assert_eq!(tool["output"], "file contents");
    }
    #[test]
    fn usage_is_cumulative_deduplicated_and_separate_for_child_sessions() {
        let mut stream = PartStream::default();
        for (session,id,input,total) in [("main","one",10,10),("child","child-one",99,99),("main","two",20,30),("main","two",20,30)] {
            let events=stream.update(&json!({"id":id,"sessionID":session,"type":"step-finish","tokens":{"input":input,"output":1,"cache":{"read":0,"write":0}}}),&Value::Null,None);
            assert_eq!(events.last().unwrap()["usageScope"],"turn");
            assert_eq!(events.last().unwrap()["inputTokens"],total);
        }
    }
    #[test]
    fn stream_parts_remain_distinct_and_early_reasoning_is_preserved() {
        let mut stream = PartStream::default();
        assert!(stream.delta(&json!({"partID":"r","field":"text","delta":"thinking"}), &Value::Null).is_empty());
        let events = stream.update(&json!({"id":"r","messageID":"m","type":"reasoning"}), &Value::Null, None);
        assert_eq!(events[0]["kind"], "thinking");
        assert_eq!(events[0]["messageId"], "r");
        assert_eq!(events[0]["text"], "thinking");
        for id in ["first", "second"] {
            stream.update(&json!({"id":id,"messageID":"m","type":"text"}), &Value::Null, None);
            let delta = stream.delta(&json!({"partID":id,"field":"text","delta":id}), &Value::Null);
            let completed = stream.update(&json!({"id":id,"messageID":"m","type":"text","text":id,"time":{"end":1}}), &Value::Null, None);
            assert_eq!(delta[0]["messageId"], id);
            assert_eq!(completed.iter().find(|e| e["kind"] == "message").unwrap()["messageId"], id);
        }
        assert!(stream.delta(&json!({"partID":"first","field":"metadata","delta":"no"}), &Value::Null).is_empty());
    }
    #[test]
    fn child_lifecycle_does_not_replace_parent_resume_or_usage() {
        let mut events = parse_opencode_event(&json!({"type":"text","sessionID":"child","part":{"id":"p","text":"reply"}}));
        events.extend([json!({"kind":"usage","inputTokens":99}), json!({"kind":"status","phase":"turn_completed"}),
            json!({"kind":"error","message":"child failed"}), json!({"kind":"exit","exitCode":0})]);
        let mapped = with_subagent_dispatch(events, "task-call");
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0]["subagentDispatchId"], "task-call");
        assert_eq!(mapped[0]["kind"], "message");
    }
    #[test]
    fn cache_creation_is_preserved_without_counting_output_in_context() {
        let events = parse_opencode_event(&json!({"type":"step_finish","part":{"tokens":{"input":10,"output":7,"cache":{"read":20,"write":5}}}}));
        let usage = events.iter().find(|e| e["kind"] == "usage").unwrap();
        assert_eq!(usage["cacheCreationInputTokens"], 5);
        assert_eq!(usage["contextUsed"], 35);
        assert_eq!(usage["usageScope"], "context");
        assert_eq!(usage["inputTokensIncludesCache"], false);
    }
}
