//! Codex app-server run loop — port of adapters/codex/app-server-run.ts.
//! Speaks JSON-RPC over stdio to `codex app-server --stdio`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

use crate::adapters::codex::events::{is_current_codex_turn_diff, native_child_history, parse_codex_app_server_notification, update_native_child, with_subagent_dispatch};
use crate::adapters::codex::image_gen::{
    codex_image_generation_tool, execute_codex_image_generation, is_codex_image_generation_configured,
    CODEX_IMAGE_GENERATION_TOOL_NAME,
};
use crate::adapters::codex::{
    build_codex_mcp_config_args, build_codex_provider_config_args, codex_permission_config, resolve_codex_invocation,
};
use crate::adapters::json_rpc_process::{JsonRpcProcessClient, JsonRpcProcessEvent};
use crate::adapters::plan_interaction::{extract_interaction_plan, is_plan_exit_tool};
use crate::adapters::{AdapterEvent, AdapterRun, AdapterStartRequest, TimeoutKind};
use crate::errors::{CoreError, CoreResult, ErrorCode};
use crate::process_runtime::{ProcessEvent, ProcessRequest, ProcessRuntime, TimeoutReason};

#[path = "session_pool.rs"]
mod session_pool;
#[path = "session_events.rs"]
mod session_events;
#[path = "workflow_tools.rs"]
mod workflow_tools;

const CODEX_WEB_SEARCH_MODE: &str = "live";
const CODEX_MODEL_CATALOG_PREFIX: &str = "agenthub-codex-model-";
const CODEX_MODEL_CATALOG_CONTEXT_WINDOW: i64 = 272_000;
const CODEX_MODEL_REASONING_EFFORTS: [&str; 4] = ["low", "medium", "high", "xhigh"];
const CODEX_APPROVAL_DECISIONS: [&str; 4] = ["accept", "acceptForSession", "decline", "cancel"];

pub fn codex_app_server_initialize_params() -> Value {
    json!({
        "clientInfo": { "name": "Nautilo", "version": "0.1.0" },
        "capabilities": { "experimentalApi": true, "mcpServerOpenaiFormElicitation": true }
    })
}

fn codex_web_search_enabled(instance: &Value) -> bool {
    let options = instance.get("providerOptions");
    let mode = options.and_then(|o| o.get("webSearchMode")).and_then(Value::as_str);
    if mode == Some("off") || mode == Some("official") {
        return false;
    }
    options.and_then(|o| o.get("webSearch")).and_then(Value::as_bool) != Some(false)
}

fn thread_options(request: &AdapterStartRequest, include_dynamic_tools: bool) -> CoreResult<Map<String, Value>> {
    let (approval, sandbox) = codex_permission_config(&request.instance, Some(request)).unwrap_or(("never", "workspace-write"));
    let mut options = Map::new();
    options.insert("cwd".to_string(), json!(request.cwd));
    if let Some(model) = request.model.as_deref().filter(|m| !m.is_empty()) {
        options.insert("model".to_string(), json!(model));
    }
    if let Some(tier) = request.service_tier.as_deref().filter(|t| !t.is_empty()) {
        options.insert("serviceTier".to_string(), json!(tier));
    }
    options.insert("approvalPolicy".to_string(), json!(approval));
    options.insert("sandbox".to_string(), json!(sandbox));
    if include_dynamic_tools {
        if let Some(tools) = build_codex_dynamic_tools(request.runtime_tools.as_ref(), is_codex_image_generation_configured(request))? {
            options.insert("dynamicTools".to_string(), tools);
        }
    }
    Ok(options)
}

fn build_codex_dynamic_tools(tools: Option<&Value>, include_image_generation: bool) -> CoreResult<Option<Value>> {
    let mut source: Vec<Value> = tools.and_then(Value::as_array).cloned().unwrap_or_default();
    source.retain(|tool| !workflow_tools::uses_resident_bridge(tool));
    if include_image_generation {
        source.retain(|tool| tool.get("name").and_then(Value::as_str) != Some(CODEX_IMAGE_GENERATION_TOOL_NAME));
        source.push(codex_image_generation_tool());
    }
    if source.is_empty() {
        return Ok(None);
    }
    let mut result = vec![];
    for tool in &source {
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(CoreError::reason(ErrorCode::IpcInvalidRequest, format!("Invalid Codex dynamic tool name: {name}")));
        }
        result.push(json!({
            "type": "function",
            "name": name,
            "description": tool.get("description").cloned().unwrap_or(Value::Null),
            "inputSchema": tool.get("inputSchema").cloned().unwrap_or_else(|| json!({ "type": "object" }))
        }));
    }
    Ok(Some(Value::Array(result)))
}

pub fn build_codex_turn_input(prompt: &str, local_image_paths: &[String]) -> Value {
    let mut input = vec![json!({ "type": "text", "text": prompt })];
    for path in local_image_paths {
        input.push(json!({ "type": "localImage", "path": path, "detail": "auto" }));
    }
    Value::Array(input)
}

fn turn_start_params(request: &AdapterStartRequest, thread_id: &str) -> anyhow::Result<Value> {
    let mut params = json!({
        "threadId": thread_id,
        "input": build_codex_turn_input(&request.prompt, request.local_image_paths.as_deref().unwrap_or(&[])),
        "cwd": request.cwd,
        "model": request.model.as_deref().filter(|m| !m.is_empty()),
        "serviceTier": request.service_tier.as_deref().filter(|t| !t.is_empty()),
        "effort": request.reasoning_effort.as_deref().filter(|e| !e.is_empty()),
        "summary": "auto"
    });
    if let Some(browser) = codex_desktop_browser_context(request.mcp_servers.as_deref().unwrap_or(&[])) {
        // Application context is supplied on warm turns too. Keep the native
        // instructions and the user's message intact; this is environment
        // metadata, not a replacement system prompt or a fabricated tool.
        params["additionalContext"] = json!({ "nautilo.desktop_browser": { "kind": "application", "value": browser } });
    }
    // A resumed, already-loaded thread keeps its prior turn settings unless
    // turn/start explicitly overrides them. Match the user's current selection.
    let (approval, sandbox) = codex_permission_config(&request.instance, Some(request)).unwrap_or(("never", "workspace-write"));
    params["approvalPolicy"] = json!(approval);
    params["sandboxPolicy"] = if sandbox == "danger-full-access" {
        json!({"type":"dangerFullAccess"})
    } else if sandbox == "read-only" {
        json!({"type":"readOnly"})
    } else {
        json!({"type":"workspaceWrite"})
    };
    if let Some(path) = request.output_schema_path.as_deref().or_else(||request.instance.pointer("/providerOptions/outputSchemaPath").and_then(Value::as_str)) {
        let path = std::path::Path::new(&request.cwd).join(path);
        params["outputSchema"] = serde_json::from_slice(&std::fs::read(&path)
            .map_err(|error|anyhow::anyhow!("Unable to read output schema {}: {error}",path.display()))?)?;
    }
    Ok(params)
}

fn codex_desktop_browser_context(servers: &[Value]) -> Option<String> {
    let browser = servers.iter().find(|server| server["desktopBrowser"] == true)?;
    let name = browser["name"].as_str()?.trim();
    if name.is_empty() { return None; }
    Some(format!(
        "This session runs in Nautilo. Nautilo's built-in desktop browser is configured through MCP server {name:?}, with browser_tabs, browser_run, browser_read, browser_session and the other browser_* tools. \
         Use that MCP server for browser tasks in Nautilo unless the user explicitly requests another browser. If its tools are deferred, discover them in the current tool catalog by server name or browser_run before concluding they are unavailable. \
         Codex CUA / ChatGPT in-app browser (iab) and ego-browser are separate browser runtimes; they do not control Nautilo's built-in browser. When the user asks for Nautilo's browser, use the configured MCP tools rather than substituting one of those runtimes. \
         If the MCP connection cannot load its tools, report that connection failure accurately."
    ))
}

/// Supplies a short-lived catalog for custom endpoints so the selected model
/// is described as search-capable (see the TS docstring).
pub fn build_codex_custom_model_catalog(instance: &Value, requested_model: Option<&str>) -> Option<Value> {
    let base_url = instance
        .get("providerOptions")
        .and_then(|o| o.get("baseUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let _ = base_url;
    let mut configured: Map<String, Value> = Map::new();
    for model in instance.get("models").and_then(Value::as_array).cloned().unwrap_or_default() {
        let id = model.get("id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if !id.is_empty() {
            configured.insert(id, model);
        }
    }
    if let Some(selected) = requested_model.map(str::trim).filter(|s| !s.is_empty()) {
        if !configured.contains_key(selected) {
            configured.insert(selected.to_string(), json!({}));
        }
    }
    if configured.is_empty() {
        return None;
    }
    let anthropic_compat = instance.pointer("/providerOptions/anthropicCompat").and_then(Value::as_bool) == Some(true);
    let models: Vec<Value> = configured
        .iter()
        .map(|(id, model)| {
            let efforts: Vec<String> = model
                .get("reasoningEfforts")
                .and_then(Value::as_array)
                .map(|efforts| {
                    let mut seen = std::collections::HashSet::new();
                    efforts
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|e| !e.is_empty())
                        .filter(|e| seen.insert(e.to_string()))
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .filter(|e: &Vec<String>| !e.is_empty())
                .unwrap_or_else(|| CODEX_MODEL_REASONING_EFFORTS.iter().map(|e| e.to_string()).collect());
            let context_window = model
                .get("contextWindow")
                .and_then(Value::as_i64)
                .filter(|w| *w > 0)
                .unwrap_or(CODEX_MODEL_CATALOG_CONTEXT_WINDOW);
            json!({
                "prefer_websockets": false,
                "support_verbosity": false,
                // Codex 0.146 deserializes these catalog fields as enums rather
                // than nullable values; null makes app-server exit early.
                "default_verbosity": "low",
                "apply_patch_tool_type": "freeform",
                "web_search_tool_type": "text",
                "input_modalities": if anthropic_compat { json!(["text"]) } else { json!(["text", "image"]) },
                "supports_image_detail_original": false,
                "truncation_policy": { "mode": "tokens", "limit": 10_000 },
                "supports_parallel_tool_calls": true,
                "context_window": context_window,
                "max_context_window": context_window,
                "auto_compact_token_limit": null,
                "reasoning_summary_format": "experimental",
                "default_reasoning_summary": "auto",
                "slug": id,
                "display_name": model.get("displayName").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(id),
                "description": "Nautilo custom endpoint model.",
                "default_reasoning_level": efforts.first(),
                "supported_reasoning_levels": efforts.iter().map(|effort| json!({ "effort": effort, "description": format!("Reasoning effort: {effort}") })).collect::<Vec<_>>(),
                "shell_type": "shell_command",
                "visibility": "list",
                "minimal_client_version": "0.0.1",
                "supported_in_api": true,
                "availability_nux": null,
                "upgrade": null,
                "priority": 1,
                "base_instructions": "",
                "model_messages": null,
                "include_skills_usage_instructions": false,
                "supports_reasoning_summary_parameter": !anthropic_compat,
                "supports_search_tool": codex_web_search_enabled(instance),
                "service_tiers": [],
                "additional_speed_tiers": [],
                "supports_reasoning_summaries": !anthropic_compat,
                "effective_context_window_percent": 95,
                "experimental_supported_tools": [],
                "use_responses_lite": false,
                "auto_review_model_override": null,
                "tool_mode": null,
                "multi_agent_version": null
            })
        })
        .collect();
    Some(json!({ "models": models }))
}

fn create_codex_custom_model_catalog_file(instance: &Value, requested_model: Option<&str>) -> CoreResult<Option<(String, PathBufCleanup)>> {
    let Some(catalog) = build_codex_custom_model_catalog(instance, requested_model) else {
        return Ok(None);
    };
    let directory = std::env::temp_dir().join(format!("{CODEX_MODEL_CATALOG_PREFIX}{}", Uuid::new_v4()));
    std::fs::create_dir_all(&directory).map_err(|e| CoreError::reason(ErrorCode::RunStartFailed, e.to_string()))?;
    let path = directory.join("models.json");
    if let Err(error) = std::fs::write(&path, catalog.to_string()) {
        let _ = std::fs::remove_dir_all(&directory);
        return Err(CoreError::reason(ErrorCode::RunStartFailed, format!("Failed to prepare Codex custom model catalog: {error}")));
    }
    Ok(Some((path.to_string_lossy().into_owned(), PathBufCleanup(directory))))
}

/// Removes the catalog's temp directory when dropped (process close).
pub struct PathBufCleanup(std::path::PathBuf);

impl PathBufCleanup {
    pub fn cleanup(self) {
        // Consuming this guard invokes Drop, including on early-return paths.
    }
}

impl Drop for PathBufCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn build_codex_app_server_args(
    instance: &Value,
    environment: Option<&HashMap<String, String>>,
    mcp_servers: Option<&[Value]>,
    model_catalog_path: Option<&str>,
) -> CoreResult<Vec<String>> {
    let mut args: Vec<String> = vec![];
    if let Some(profile) = instance.get("profile").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        args.push("--profile".to_string());
        args.push(profile.to_string());
    }
    args.extend([
        "app-server".to_string(),
        "--stdio".to_string(),
        if instance.pointer("/providerOptions/anthropicCompat").and_then(Value::as_bool) == Some(true) { "--disable" } else { "--enable" }.to_string(),
        "image_generation".to_string(),
    ]);
    if instance.pointer("/providerOptions/imageGenerationDelegate").and_then(Value::as_bool) == Some(true) {
        args.extend(["--disable".into(), "shell_tool".into()]);
    }
    args.push("--config".to_string());
    args.push(format!("web_search={}", json!(if codex_web_search_enabled(instance) {CODEX_WEB_SEARCH_MODE} else {"disabled"})));
    if let Some(path) = model_catalog_path {
        args.push("--config".to_string());
        args.push(format!("model_catalog_json={}", json!(path)));
    }
    // Chat mode is handled by the compat path; discovery/app-server calls
    // stay on the supported Responses wire format.
    args.extend(build_codex_provider_config_args(instance, environment, Some("responses"))?);
    args.extend(build_codex_mcp_config_args(mcp_servers.unwrap_or(&[])));
    Ok(args)
}

/// One resident `codex app-server` connection, reused across turns of an
/// agent instance. This mirrors the official Codex desktop app, which keeps a
/// single `codex.exe app-server` process alive for the app's lifetime: every
/// turn creates or resumes a thread over the same JSON-RPC connection instead
/// of cold-starting a CLI process per message.
pub struct PooledCodexAppServer {
    pub rpc: Arc<JsonRpcProcessClient>,
    /// One turn at a time per instance: Nautilo serializes per session, but
    /// sessions of the same instance can otherwise run in parallel and would
    /// collide on the same RPC stream.
    pub turn_lock: tokio::sync::Mutex<()>,
    initialized: AtomicBool,
    /// Only valid for this exact process generation. A warm turn can use the
    /// loaded thread directly instead of asking Codex to read/replay its history.
    loaded_thread_id: Mutex<Option<String>>,
    events: Arc<session_events::SessionEvents>,
    instance_key: String,
    /// Hash of the instance/credentials/executable the process was started
    /// with; a config edit evicts the stale connection so the next turn
    /// cold-starts a fresh one with the new settings.
    config_fingerprint: u64,
    generation: u64,
    spawn_reason: &'static str,
    /// Keeps the latest config tombstone alive while any old waiter can retry.
    _pool_lifetime: Arc<()>,
    /// Temp model catalog created at cold start; removed with the process.
    catalog_cleanup: Mutex<Option<PathBufCleanup>>,
    workflow_tools: Option<workflow_tools::WorkflowTools>,
}

// Retain only configuration identity after a process exits. A queued request
// must not resurrect old credentials after a newer configuration was installed.
struct CodexPoolEntry {
    config_fingerprint: u64,
    generation: u64,
    lifetime: Arc<()>,
    connection: Option<Arc<PooledCodexAppServer>>,
}

static CODEX_APP_SERVER_POOL: LazyLock<Mutex<HashMap<String, CodexPoolEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const CODEX_QUEUED_RECONNECT_LIMIT: usize = 1;

fn codex_instance_key(request: &AdapterStartRequest) -> String {
    let instance = request
        .instance
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            request
                .instance
                .get("executable")
                .and_then(Value::as_str)
                .unwrap_or("codex")
                .to_string()
        });
    match request.local_session_id.as_deref().filter(|value| !value.is_empty()) {
        Some(session) => json!([instance, session]).to_string(),
        None => instance,
    }
}
/// Returns the resident app-server connection for this agent instance,
/// starting one on first use. Dead connections are replaced transparently.
/// Process spawn is synchronous and fast (the child streams in the background),
/// so this stays a plain function callable from the sync adapter start path.
pub fn acquire_codex_app_server(request: &AdapterStartRequest) -> CoreResult<Arc<PooledCodexAppServer>> {
    acquire_codex_app_server_matching(request, None)
}

fn acquire_codex_app_server_matching(
    request: &AdapterStartRequest,
    queued_origin: Option<(u64, u64)>,
) -> CoreResult<Arc<PooledCodexAppServer>> {
    let key = codex_instance_key(request);
    let fingerprint = codex_config_fingerprint(request);
    // Hold the pool lock across the cold start: two parallel runs of the same
    // instance would otherwise each spawn a process and orphan one of them.
    let mut pool = CODEX_APP_SERVER_POOL.lock().unwrap();
    // A metadata-only entry is needed only while a running/queued generation
    // can still retry. Prune orphan tombstones on acquisition, without keeping
    // dead process handles or an unbounded history of deleted instance ids.
    pool.retain(|_, entry| entry.connection.is_some() || Arc::strong_count(&entry.lifetime) > 1);
    let spawn_reason = match pool.get(&key) {
        Some(entry) if entry.config_fingerprint != fingerprint => "configuration_changed",
        Some(_) if queued_origin.is_some() => "transport_recovery",
        Some(_) => "process_exited",
        None => "first_use",
    };
    let lifetime = pool.get(&key).map(|entry| entry.lifetime.clone()).unwrap_or_else(|| Arc::new(()));
    if let Some(dead) = pool.get(&key).and_then(|entry| entry.connection.as_ref())
        .filter(|connection| !connection.rpc.process_handle().is_alive()).cloned()
    {
        if let Some(cleanup) = dead.catalog_cleanup.lock().unwrap().take() { cleanup.cleanup(); }
        if let Some(entry) = pool.get_mut(&key) { entry.connection = None; }
    }
    if let Some(entry) = pool.get(&key) {
        if queued_origin.is_some_and(|(expected, _)| entry.config_fingerprint != expected) {
            return Err(CoreError::reason(ErrorCode::RunStartFailed,
                "Codex configuration changed while this turn was queued; retry with the current configuration"));
        }
        if let Some(existing) = &entry.connection {
            if existing.config_fingerprint == fingerprint && existing.rpc.process_handle().is_alive() {
                return Ok(existing.clone());
            }
            if queued_origin.is_some_and(|(_, generation)| entry.generation > generation) {
                return Err(CoreError::reason(ErrorCode::RunStartFailed, "Codex recovery connection also exited before this queued turn could start"));
            }
            let retired = existing.clone();
            tokio::spawn(async move {
                let _turn_guard = retired.turn_lock.lock().await;
                retired.rpc.process_handle().cancel().await;
                if let Some(cleanup) = retired.catalog_cleanup.lock().unwrap().take() {
                    cleanup.cleanup();
                }
            });
        } else if queued_origin.is_some_and(|(_, generation)| entry.generation > generation) {
            return Err(CoreError::reason(ErrorCode::RunStartFailed, "Codex recovery connection already failed; retry the turn"));
        }
    }
    let generation = pool.get(&key).map(|entry| entry.generation + 1).unwrap_or(1);
    // Record the latest requested configuration even if its cold start fails.
    // An old waiter may retry its transport, never roll back a config change.
    pool.insert(key.clone(), CodexPoolEntry { config_fingerprint: fingerprint, generation, lifetime: lifetime.clone(), connection: None });

    // Cold start: build the same `codex app-server --stdio` command line the
    // per-run path used, but without turn-scoped timeouts -- a resident
    // process must outlive one turn. Per-turn bounds are enforced by the pump.
    // Use the instance's full configured model list (not the per-run
    // model): a reused resident process serves every model switch, so
    // the catalog must not depend on the first turn's selection.
    let workflow_tools = workflow_tools::WorkflowTools::start(request)
        .map_err(|error| CoreError::reason(ErrorCode::RunStartFailed, error.to_string()))?;
    let model_catalog = create_codex_custom_model_catalog_file(&request.instance, None)?;
    let mut mcp_servers = request.mcp_servers.clone().unwrap_or_default();
    if let Some(tools) = &workflow_tools { mcp_servers.push(tools.server()); }
    let mut args = match build_codex_app_server_args(
        &request.instance,
        request.env.as_ref(),
        Some(&mcp_servers),
        model_catalog.as_ref().map(|(path, _)| path.as_str()),
    ) {
        Ok(args) => args,
        Err(error) => {
            if let Some((_, cleanup)) = model_catalog {
                cleanup.cleanup();
            }
            return Err(error);
        }
    };
    if let Some(tools) = &workflow_tools {
        args.extend(tools.approval_args(request));
    }
    let executable = request.instance.get("executable").and_then(Value::as_str).unwrap_or("codex").to_string();
    let path_env = request.env.as_ref().and_then(|env| env.get("PATH").cloned());
    let (command, args) = resolve_codex_invocation(&executable, &args, path_env.as_deref());
    let started = ProcessRuntime::start(&ProcessRequest {
        command,
        args,
        cwd: Some(request.cwd.clone()),
        env: request.env.clone(),
        timeout_ms: None,
        idle_timeout_ms: None,
        max_output_bytes: None,
    })
    .map_err(|e| CoreError::reason(ErrorCode::RunStartFailed, e.to_string()))?;
    let rpc = Arc::new(JsonRpcProcessClient::new(started.handle, started.events));
    let pooled = Arc::new(PooledCodexAppServer {
        rpc,
        turn_lock: tokio::sync::Mutex::new(()),
        initialized: AtomicBool::new(false),
        loaded_thread_id: Mutex::new(None),
        events: Arc::new(session_events::SessionEvents::default()),
        catalog_cleanup: Mutex::new(model_catalog.map(|(_, cleanup)| cleanup)),
        workflow_tools,
        config_fingerprint: fingerprint,
        generation,
        spawn_reason,
        _pool_lifetime: lifetime.clone(),
        instance_key: key.clone(),
    });
    pool.insert(key, CodexPoolEntry { config_fingerprint: fingerprint, generation, lifetime, connection: Some(pooled.clone()) });
    Ok(pooled)
}

fn codex_config_fingerprint(request: &AdapterStartRequest) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    request.cwd.hash(&mut hasher);
    let mut hash_str = |value: &str| value.hash(&mut hasher);
    hash_str(request.instance.get("executable").and_then(Value::as_str).unwrap_or(""));
    hash_str(request.instance.get("profile").and_then(Value::as_str).unwrap_or(""));
    if let Some(models) = request.instance.get("models") {
        models.to_string().hash(&mut hasher);
    }
    if let Some(opts) = request.instance.get("providerOptions") {
        opts.to_string().hash(&mut hasher);
    }
    if let Some(servers) = &request.mcp_servers {
        json!(servers).to_string().hash(&mut hasher);
    }
    json!(workflow_tools::specs(request)).to_string().hash(&mut hasher);
    if let Some(env) = &request.env {
        let mut keys: Vec<&String> = env.keys().collect();
        keys.sort();
        for key in keys {
            key.hash(&mut hasher);
            env[key].hash(&mut hasher);
        }
    }
    hasher.finish()
}


/// Releases a connection that can no longer be reused. Keep only the latest
/// configuration identity while an older waiter can still attempt recovery.
pub fn discard_codex_app_server(pooled: &Arc<PooledCodexAppServer>) {
    let key = &pooled.instance_key;
    let mut pool = CODEX_APP_SERVER_POOL.lock().unwrap();
    if let Some(entry) = pool.get_mut(key) {
        if entry.connection.as_ref().is_some_and(|existing| Arc::ptr_eq(existing, pooled)) {
            entry.connection = None;
        }
    }
    // The temp model catalog dies with the process it was started for.
    if let Some(cleanup) = pooled.catalog_cleanup.lock().unwrap().take() {
        cleanup.cleanup();
    }
}

/// Starts (or reuses) `codex app-server --stdio` and drives one thread turn
/// over JSON-RPC. On normal completion the resident process stays alive for
/// the next turn. A timed-out turn first tries native interruption; a settled
/// interrupt preserves the session and its background work. An unresponsive
/// or failed transport can cold-start one safe replacement for queued work.
pub fn start_codex_app_server(request: AdapterStartRequest, resume_session: Option<String>) -> CoreResult<AdapterRun> {
    session_pool::start(request, resume_session, false)
}

pub fn start_codex_app_server_transient(request: AdapterStartRequest, resume_session: Option<String>) -> CoreResult<AdapterRun> {
    session_pool::start(request, resume_session, true)
}

pub async fn shutdown_codex_app_server_pools() { session_pool::shutdown().await; }
pub async fn release_session(request:&AdapterStartRequest)->CoreResult<()> {session_pool::release_session(request).await}

pub(super) fn resource_client(instance: &Value, session: &Value) -> Option<Arc<JsonRpcProcessClient>> {
    let thread = session["providerSessionId"].as_str()?;
    let connection = session_pool::resident(instance, session["id"].as_str()?)?;
    if connection.loaded_thread_id.lock().unwrap().as_deref() != Some(thread) { return None; }
    Some(connection.rpc.clone())
}

fn start_single_connection(request: AdapterStartRequest, resume_session: Option<String>) -> CoreResult<AdapterRun> {
    let pooled = acquire_codex_app_server(&request)?;
    start_on_connection(request, resume_session, pooled, true)
}

fn start_on_connection(request: AdapterStartRequest, resume_session: Option<String>, pooled: Arc<PooledCodexAppServer>, allow_reconnect: bool) -> CoreResult<AdapterRun> {
    let (sender, receiver) = mpsc::unbounded_channel::<AdapterEvent>();
    let state = Arc::new(Mutex::new(AppServerState::default()));

    let (cancel_sender, mut cancel_receiver) = watch::channel(false);
    let (completed_sender, completed_receiver) = oneshot::channel();
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_millis(request.timeout_ms.unwrap_or(30 * 60_000));
    let pump = {
        let state = state.clone();
        let sender = sender.clone();
        let request = request.clone();
        let pooled = pooled.clone();
        async move {
            // Cancellation and the deadline include time spent waiting for another
            // session. A queued run never owns (and must never kill) its process.
            let queued_origin = (pooled.config_fingerprint, pooled.generation);
            let mut connection = pooled;
            let mut reconnects = 0;
            let queued_at = std::time::Instant::now();
            loop {
                let turn_guard = match wait_for_codex_turn(&connection.turn_lock, &mut cancel_receiver, deadline, &sender).await {
                    Ok(guard) => guard,
                    Err(_) => break,
                };
                if !connection.rpc.process_handle().is_alive() {
                    discard_codex_app_server(&connection);
                    drop(turn_guard);
                    if !allow_reconnect || reconnects >= CODEX_QUEUED_RECONNECT_LIMIT {
                        let _ = sender.send(AdapterEvent::Error {
                            message: "Codex app-server exited again before this queued turn could start".to_string(),
                        });
                        break;
                    }
                    // No RPC for this run has been submitted. Recover its dead
                    // transport once; never replay a started thread or turn.
                    if *cancel_receiver.borrow() { break; }
                    if tokio::time::Instant::now() >= deadline {
                        let _ = sender.send(AdapterEvent::Timeout { reason: TimeoutKind::Timeout });
                        break;
                    }
                    let replacement = acquire_codex_app_server_matching(&request, Some(queued_origin));
                    if *cancel_receiver.borrow() { break; }
                    if tokio::time::Instant::now() >= deadline {
                        let _ = sender.send(AdapterEvent::Timeout { reason: TimeoutKind::Timeout });
                        break;
                    }
                    match replacement {
                        Ok(replacement) => {
                            connection = replacement;
                            reconnects += 1;
                            continue;
                        }
                        Err(error) => {
                            let _ = sender.send(AdapterEvent::Error { message: error.to_string() });
                            break;
                        }
                    }
                }
                let rpc = connection.rpc.clone();
                if let Some(tools) = &connection.workflow_tools { tools.bind(&request); }
                if let Err(error)=connection.events.listen(&rpc).await {
                    let _=sender.send(AdapterEvent::Error{message:error.to_string()});
                    rpc.process_handle().cancel().await;discard_codex_app_server(&connection);break;
                }
                let context=connection.events.begin(request.clone(),state.clone(),sender.clone());
                let _ = sender.send(AdapterEvent::Status {
                    phase: "provider_starting".to_string(),
                    raw: Some(json!({ "queueWaitMs": queued_at.elapsed().as_millis() as u64, "connectionRestarts": reconnects })),
                });
                {
                    let mut state = state.lock().unwrap();
                    state.active = true;
                    state.active_rpc = Some(rpc.clone());
                }
                let already_initialized = connection.initialized.load(Ordering::SeqCst);
                let loaded_thread_id = connection.loaded_thread_id.lock().unwrap().clone();
                let turn = run_turn(rpc.clone(), &request, resume_session.clone(), state.clone(), sender.clone(), already_initialized, loaded_thread_id,context.clone(),connection.spawn_reason);
                tokio::pin!(turn);
                let mut timed_out = false;
                let result = tokio::select! {
                    biased;
                    _ = cancel_receiver.changed() => {
                        state.lock().unwrap().cancelled = true;
                        let (thread_id, turn_id) = {
                            let state = state.lock().unwrap();
                            (state.thread_id.clone(), state.turn_id.clone())
                        };
                        if let (Some(thread_id), Some(turn_id)) = (thread_id, turn_id) {
                            // turn/interrupt is a JSON-RPC request, not a
                            // notification. Keep draining this turn during its
                            // grace period, while still owning the turn lock.
                            let (_, interrupted) = rpc.request_with_id("turn/interrupt", json!({ "threadId": thread_id, "turnId": turn_id }));
                            // A completed turn without an interrupt response
                            // leaves a pending RPC behind. Reuse only after
                            // both settle; otherwise killing the process also
                            // clears the transport's pending-request map.
                            match tokio::time::timeout(std::time::Duration::from_millis(3_000), async {
                                let pause_goal = async {
                                    if request.prompt.starts_with("/goal ") {
                                        rpc.request("thread/goal/set", json!({"threadId":thread_id,"origin":"user","status":"paused"})).await?;
                                    }
                                    Ok::<_, anyhow::Error>(())
                                };
                                let (turn_result, interrupt_result, pause_result) = tokio::join!(&mut turn, interrupted, pause_goal);
                                turn_result?;
                                pause_result?;
                                match interrupt_result {
                                    Ok(Ok(_)) => Ok(()),
                                    Ok(Err(message)) => Err(anyhow::anyhow!(message)),
                                    Err(_) => Err(anyhow::anyhow!("Codex interrupt response channel closed")),
                                }
                            }).await {
                                Ok(result) => result,
                                Err(_) => Err(anyhow::anyhow!("Codex cancellation did not settle within its grace period")),
                            }
                        } else {
                            Err(anyhow::anyhow!("Codex turn cancelled before startup completed"))
                        }
                    }
                    _ = tokio::time::sleep_until(deadline) => {
                        timed_out = true;
                        let _ = sender.send(AdapterEvent::Timeout { reason: TimeoutKind::Timeout });
                        Err(anyhow::anyhow!("Codex turn timed out"))
                    }
                    result = &mut turn => result,
                };
                let mut limit_settled=false;
                if timed_out || context.limited() {
                    timed_out=true;
                    let (thread,turn)={let mut state=state.lock().unwrap();state.cancelled=true;(state.thread_id.clone(),state.turn_id.clone())};
                    if let (Some(thread),Some(turn))=(thread,turn) {
                        let (_,response)=rpc.request_with_id("turn/interrupt",json!({"threadId":thread,"turnId":turn}));
                        limit_settled=matches!(tokio::time::timeout(std::time::Duration::from_secs(3),async {
                            let pause_goal = async {
                                if request.prompt.starts_with("/goal ") {
                                    rpc.request("thread/goal/set", json!({"threadId":thread,"origin":"automatic","status":"paused"})).await?;
                                }
                                Ok::<_, anyhow::Error>(())
                            };
                            let (terminal,response,pause)=tokio::join!(context.terminal(),response,pause_goal);
                            terminal?;response.map_err(|_|anyhow::anyhow!("Codex interrupt channel closed"))?.map_err(anyhow::Error::msg)?;pause
                        }).await,Ok(Ok(())));
                    }
                }
                let reusable = (result.is_ok() || limit_settled) && state.lock().unwrap().finished && connection.rpc.process_handle().is_alive();
                if let Err(error) = result {
                    if !timed_out && !state.lock().unwrap().cancelled {
                        let _ = sender.send(AdapterEvent::Error { message: error.to_string() });
                    }
                }
                if reusable {
                    connection.initialized.store(true, Ordering::SeqCst);
                    *connection.loaded_thread_id.lock().unwrap() = state.lock().unwrap().thread_id.clone();
                } else {
                    // Retain the turn guard throughout cleanup. In particular,
                    // a delayed cancel must not kill the *next* session's turn.
                    connection.rpc.process_handle().cancel().await;
                    discard_codex_app_server(&connection);
                }
                {
                    context.park();
                    let mut state = state.lock().unwrap();
                    state.active = false;
                    state.active_rpc = None;
                }
                break;
            }
            state.lock().unwrap().finished = true;
            let _ = completed_sender.send(());
        }
    };
    tokio::spawn(pump);

    let steer_state = state.clone();
    let write_state = state.clone();
    let cancel_state = state.clone();
    let mut run = AdapterRun::new(
        receiver,
        move || {
            Box::pin(async move {
                cancel_state.lock().unwrap().cancelled = true;
                let _ = cancel_sender.send(true);
                let _ = completed_receiver.await;
            }) as crate::adapters::BoxFuture<()>
        },
        move |input| {
            let state = write_state.lock().unwrap();
            if state.active && !state.finished && !state.cancelled {
                if let Some(rpc) = &state.active_rpc { rpc.process_write(&input); }
            }
        },
    );
    run = run.with_steer(Arc::new(move |input: String| {
        let state = steer_state.clone();
        Box::pin(async move {
            let (thread_id, turn_id, finished, rpc) = {
                let state = state.lock().unwrap();
                (state.thread_id.clone(), state.turn_id.clone(), state.finished || state.cancelled || !state.active, state.active_rpc.clone())
            };
            let (Some(thread_id), Some(turn_id), Some(rpc)) = (thread_id, turn_id, rpc) else {
                return Err(CoreError::reason(ErrorCode::IpcInvalidRequest, "No active Codex turn is available to steer"));
            };
            if finished {
                return Err(CoreError::reason(ErrorCode::IpcInvalidRequest, "No active Codex turn is available to steer"));
            }
            let response = rpc
                .request("turn/steer", json!({
                    "threadId": thread_id,
                    "expectedTurnId": turn_id,
                    "input": build_codex_turn_input(&input, &[])
                }))
                .await
                .map_err(|e| CoreError::reason(ErrorCode::IpcInternalError, e.to_string()))?;
            if let Some(next) = response.get("turnId").and_then(Value::as_str) {
                state.lock().unwrap().turn_id = Some(next.to_string());
            }
            Ok(())
        }) as crate::adapters::BoxFuture<CoreResult<()>>
    }));
    Ok(run)
}

#[derive(Debug, PartialEq, Eq)]
enum CodexQueueExit {
    Cancelled,
    Timeout,
}

async fn wait_for_codex_turn<'a>(
    turn_lock: &'a tokio::sync::Mutex<()>,
    cancel: &mut watch::Receiver<bool>,
    deadline: tokio::time::Instant,
    sender: &mpsc::UnboundedSender<AdapterEvent>,
) -> Result<tokio::sync::MutexGuard<'a, ()>, CodexQueueExit> {
    if *cancel.borrow() {
        return Err(CodexQueueExit::Cancelled);
    }
    let guard = match turn_lock.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            let _ = sender.send(AdapterEvent::Status {
                phase: "provider_queued".to_string(),
                raw: Some(json!({ "reason": "shared_codex_app_server" })),
            });
            tokio::select! {
                biased;
                _ = cancel.changed() => return Err(CodexQueueExit::Cancelled),
                _ = tokio::time::sleep_until(deadline) => {
                    let _ = sender.send(AdapterEvent::Timeout { reason: TimeoutKind::Timeout });
                    return Err(CodexQueueExit::Timeout);
                }
                guard = turn_lock.lock() => guard,
            }
        }
    };
    // The lock and cancellation can become ready in the same scheduler tick.
    if *cancel.borrow() {
        return Err(CodexQueueExit::Cancelled);
    }
    if tokio::time::Instant::now() >= deadline {
        let _ = sender.send(AdapterEvent::Timeout { reason: TimeoutKind::Timeout });
        return Err(CodexQueueExit::Timeout);
    }
    Ok(guard)
}

#[derive(Default)]
struct AppServerState {
    active: bool,
    active_rpc: Option<Arc<JsonRpcProcessClient>>,
    cancelled: bool,
    thread_id: Option<String>,
    turn_id: Option<String>,
    finished: bool,
    /// Child agent thread id → the collab tool call item that spawned it.
    child_threads: HashMap<String, String>,
    native_dispatches: HashMap<String, Value>,
    active_items: std::collections::HashSet<String>,
}

async fn run_turn(
    rpc: Arc<JsonRpcProcessClient>,
    request: &AdapterStartRequest,
    resume_session: Option<String>,
    state: Arc<Mutex<AppServerState>>,
    sender: mpsc::UnboundedSender<AdapterEvent>,
    already_initialized: bool,
    loaded_thread_id: Option<String>,
    context: Arc<session_events::Context>,
    spawn_reason: &'static str,
) -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    let mode = request.agent_mode.as_deref().filter(|mode| matches!(*mode, "plan" | "default"));
    let mut mode_model = request.model.clone().filter(|model| !model.is_empty());
    // A thread start/resume response reports the effective native model when
    // the user lets Codex choose its model from configuration.
    let warm_thread = resume_session.is_some() && resume_session == loaded_thread_id
        && (mode.is_none() || mode_model.is_some());
    let timing = |phase: &str| crate::runtime::run_log::log(json!({
        "event": "codex_turn_timing", "sessionId": request.local_session_id,
        "model": request.model, "effort": request.reasoning_effort,
        "warmThread": warm_thread, "phase": phase, "elapsedMs": started.elapsed().as_millis() as u64
    }));
    if !already_initialized {
        let initialized = rpc.request("initialize", codex_app_server_initialize_params()).await?;
        let _ = sender.send(AdapterEvent::Status { phase: "runtime_capabilities".into(), raw: Some(json!({
            "providerId":"codex", "source":"native-handshake", "transport":"app-server", "reported":initialized
        })) });
        rpc.notify("initialized", json!({}));
    }
    let _ = sender.send(AdapterEvent::Status { phase: "runtime_ready".into(), raw: Some(json!({
        "providerId":"codex", "transport":"app-server", "reused":already_initialized, "pid":rpc.process_handle().pid,
        "attachMs":started.elapsed().as_millis(), "reason":if already_initialized {"resident"} else {spawn_reason}
    })) });
    timing("initialized");
    let thread_id = if warm_thread {
        resume_session.clone()
    } else {
        let mut thread_params = thread_options(request, resume_session.is_none())?;
        let method = if resume_session.is_some() { "thread/resume" } else { "thread/start" };
        if let Some(session) = &resume_session {
            thread_params.insert("threadId".to_string(), json!(session));
            // Nautilo already has the visible transcript. Codex still loads
            // its native context; excludeTurns only omits the response payload.
            thread_params.insert("excludeTurns".to_string(), json!(true));
        }
        let response = rpc.request(method, Value::Object(thread_params)).await?;
        if mode.is_some() && mode_model.is_none() {
            mode_model = response["model"].as_str().filter(|model| !model.is_empty()).map(str::to_string);
        }
        response.pointer("/thread/id").and_then(Value::as_str).map(str::to_string)
            .or_else(|| resume_session.clone()).filter(|id| !id.is_empty())
    };
    let Some(thread_id) = thread_id else {
        anyhow::bail!("Codex app-server did not return a thread id");
    };
    state.lock().unwrap().thread_id = Some(thread_id.clone());
    timing("thread_ready");
    let _ = sender.send(AdapterEvent::Session { provider_session_id: thread_id.clone(), raw: None });

    let compact = request.provider_command.as_deref() == Some("compact");
    if compact && resume_session.is_none() {
        anyhow::bail!("Codex thread compaction requires an existing provider session");
    }
    if compact {
        // Manual compaction is a dedicated RPC, not a chat turn.
        rpc.request("thread/compact/start", json!({ "threadId": thread_id })).await?;
    } else {
        let mut params = turn_start_params(request, &thread_id)?;
        if let Some(mode) = mode {
            let model = mode_model.ok_or_else(|| anyhow::anyhow!("Codex did not report its current model for the selected mode"))?;
            params["collaborationMode"] = json!({"mode":mode,"settings":{
                "model":model,"reasoning_effort":params["effort"],"developer_instructions":null
            }});
            if mode == "plan" {
                params["sandboxPolicy"] = json!({"type":"readOnly"});
                params["approvalPolicy"] = json!("never");
            }
        }
        let goal = request.prompt.strip_prefix("/goal ").map(str::trim);
        if let Some(objective) = goal {
            anyhow::ensure!(mode != Some("plan"), "Turn off Codex plan mode before starting a goal");
            anyhow::ensure!(!objective.is_empty() && objective.chars().count() <= 4000, "Codex goals require 1 to 4,000 characters");
            // Hold automatic continuation until this turn has applied the
            // user's current model, approval policy and sandbox.
            rpc.request("thread/goal/set", json!({"threadId":thread_id,"origin":"user","objective":objective,"status":"paused"})).await?;
            params["input"][0]["text"] = json!(format!("Start working toward this goal: {objective}"));
        }
        let turn_response = rpc.request("turn/start", params).await?;
        let turn_id = turn_response.get("turn").and_then(|t| t.get("id")).and_then(Value::as_str).map(str::to_string);
        if let Some(user)=turn_response["turn"]["items"].as_array().into_iter().flatten().find(|item|item["type"]=="userMessage") {
            let _=sender.send(AdapterEvent::Session{provider_session_id:thread_id.clone(),raw:Some(json!({"providerUserMessageId":user["id"],"nativeTurnId":turn_id}))});
        }
        state.lock().unwrap().turn_id = turn_id;
        if goal.is_some() && !state.lock().unwrap().cancelled {
            rpc.request("thread/goal/set", json!({"threadId":thread_id,"origin":"user","status":"active"})).await?;
        }
    }
    timing("turn_accepted");
    context.wait().await
}

async fn handle_dynamic_tool_call(
    rpc: &Arc<JsonRpcProcessClient>,
    request: &AdapterStartRequest,
    id: &Value,
    params: &Value,
) -> Vec<AdapterEvent> {
    let tool = params.get("tool").and_then(Value::as_str).unwrap_or("").to_string();
    if is_plan_exit_tool(&tool) && request.request_interaction.is_some() {
        let handler = request.request_interaction.clone().unwrap();
        let response = handler(json!({
            "kind": "plan_approval",
            "title": "计划已就绪",
            "plan": extract_interaction_plan(params.get("arguments").unwrap_or(params)),
            "options": [
                { "id": "approve", "label": "Approve", "intent": "approve" },
                { "id": "revise", "label": "Revise", "intent": "revise" }
            ]
        }))
        .await;
        match response {
            Ok(response) => {
                let approved = response.get("outcome").and_then(Value::as_str) == Some("selected")
                    && response.get("optionId").and_then(Value::as_str) == Some("approve");
                rpc.respond(id, json!({
                    "success": approved,
                    "contentItems": [{ "type": "inputText", "text": if approved {
                        "The user approved the plan. Exit plan mode and begin implementation."
                    } else {
                        "The user wants to continue refining the plan."
                    } }]
                }));
            }
            Err(error) => {
                rpc.respond(id, json!({
                    "success": false,
                    "contentItems": [{ "type": "inputText", "text": error.to_string() }]
                }));
            }
        }
        return vec![];
    }
    if tool == CODEX_IMAGE_GENERATION_TOOL_NAME {
        match execute_codex_image_generation(request, params.get("arguments").unwrap_or(&Value::Null)).await {
            Ok(result) => {
                rpc.respond(id, json!({
                    "success": true,
                    "contentItems": [{ "type": "inputText", "text": result.get("content").cloned().unwrap_or(Value::Null) }]
                }));
                return vec![AdapterEvent::Artifact {
                    artifact_type: "image".to_string(),
                    name: result.get("name").and_then(Value::as_str).unwrap_or("image.png").to_string(),
                    mime_type: result.get("mimeType").and_then(Value::as_str).map(str::to_string),
                    data: None,
                    path: result.get("path").and_then(Value::as_str).map(str::to_string),
                    raw: Some(params.clone()),
                }];
            }
            Err(error) => {
                rpc.respond(id, json!({
                    "success": false,
                    "contentItems": [{ "type": "inputText", "text": error.to_string() }]
                }));
                return vec![];
            }
        }
    }
    if tool.is_empty() || request.execute_runtime_tool.is_none() {
        rpc.respond(id, json!({
            "success": false,
            "contentItems": [{ "type": "inputText", "text": format!("Nautilo runtime tool is unavailable: {}", if tool.is_empty() { "unknown" } else { tool.as_str() }) }]
        }));
        return vec![];
    }
    let execute = request.execute_runtime_tool.clone().unwrap();
    let call = json!({
        "providerId": request.instance.get("providerId").cloned().unwrap_or(Value::Null),
        "callId": params.get("callId").and_then(Value::as_str).filter(|s| !s.is_empty()),
        "name": tool,
        "arguments": params.get("arguments").cloned().unwrap_or(Value::Null)
    });
    match execute(call).await {
        Ok(result) => {
            rpc.respond(id, json!({
                "success": result.get("success").and_then(Value::as_bool).unwrap_or(false),
                "contentItems": [{ "type": "inputText", "text": result.get("content").cloned().unwrap_or(Value::Null) }]
            }));
        }
        Err(error) => {
            rpc.respond(id, json!({
                "success": false,
                "contentItems": [{ "type": "inputText", "text": error.to_string() }]
            }));
        }
    }
    vec![]
}

/// item/tool/requestUserInput — Codex's structured question tool.
async fn handle_request_user_input(rpc: &Arc<JsonRpcProcessClient>, request: &AdapterStartRequest, id: &Value, params: &Value) {
    let Some(handler) = request.request_interaction.clone() else {
        rpc.respond_error(id, -32601, "Nautilo does not support app-server request item/tool/requestUserInput");
        return;
    };
    let questions: Vec<Value> = params
        .get("questions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|question| {
            let mut mapped = Map::new();
            mapped.insert(
                "id".to_string(),
                question.get("id").cloned().filter(|v| v.is_string()).unwrap_or_else(|| json!(Uuid::new_v4().to_string())),
            );
            if let Some(header) = question.get("header").and_then(Value::as_str) {
                mapped.insert("header".to_string(), json!(header));
            }
            mapped.insert("question".to_string(), question.get("question").cloned().unwrap_or_else(|| json!("")));
            for flag in ["isOther", "isSecret"] {
                if question.get(flag).and_then(Value::as_bool) == Some(true) {
                    mapped.insert(flag.to_string(), json!(true));
                }
            }
            let options: Vec<Value> = question
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|option| {
                            let label = option.get("label").and_then(Value::as_str)?;
                            let mut mapped = Map::new();
                            mapped.insert("id".to_string(), json!(label));
                            mapped.insert("label".to_string(), json!(label));
                            if let Some(description) = option.get("description").and_then(Value::as_str) {
                                mapped.insert("description".to_string(), json!(description));
                            }
                            Some(Value::Object(mapped))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !options.is_empty() {
                mapped.insert("options".to_string(), Value::Array(options));
            }
            Value::Object(mapped)
        })
        .collect();
    let outcome: anyhow::Result<Value> = async {
        if looks_like_plan_approval_question(params.get("title"), &questions) {
            let question = questions.first().cloned().unwrap_or(Value::Null);
            let options = with_plan_option_intents(question.get("options").and_then(Value::as_array).cloned().unwrap_or_default());
            let response = handler(json!({
                "kind": "plan_approval",
                "title": "计划已就绪",
                "plan": extract_interaction_plan(params),
                "options": options
            }))
            .await?;
            if response.get("outcome").and_then(Value::as_str) == Some("cancelled") || response.get("optionId").is_none() {
                return Ok(json!({ "answers": {} }));
            }
            let option_id = response.get("optionId").and_then(Value::as_str).unwrap_or("");
            let selected = options
                .iter()
                .find(|option| option.get("id").and_then(Value::as_str) == Some(option_id));
            let label = selected.and_then(|o| o.get("label")).and_then(Value::as_str).map(str::to_string);
            let question_id = question.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            return Ok(json!({ "answers": { question_id: { "answers": label.map(|l| vec![l]).unwrap_or_default() } } }));
        }
        let response = handler(json!({ "kind": "question", "title": "请求用户输入", "questions": questions })).await?;
        if response.get("outcome").and_then(Value::as_str) == Some("cancelled") {
            return Ok(json!({ "answers": {} }));
        }
        let mut answers = Map::new();
        for question in &questions {
            let id = question.get("id").and_then(Value::as_str).unwrap_or("");
            let values = response
                .get("answers")
                .and_then(|a| a.get(id))
                .cloned()
                .unwrap_or_else(|| json!([]));
            answers.insert(id.to_string(), json!({ "answers": values }));
        }
        Ok(json!({ "answers": Value::Object(answers) }))
    }
    .await;
    match outcome {
        Ok(payload) => rpc.respond(id, payload),
        Err(error) => rpc.respond_error(id, -32000, &error.to_string()),
    }
}

fn looks_like_plan_approval_question(title: Option<&Value>, questions: &[Value]) -> bool {
    if questions.len() != 1 {
        return false;
    }
    let options = questions[0].get("options").and_then(Value::as_array).cloned().unwrap_or_default();
    if options.len() < 2 {
        return false;
    }
    let text = [
        title.and_then(Value::as_str).unwrap_or("").to_string(),
        questions[0].get("header").and_then(Value::as_str).unwrap_or("").to_string(),
        questions[0].get("question").and_then(Value::as_str).unwrap_or("").to_string(),
        options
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
    let has_plan = regex::Regex::new(r"(?i)(plan|计划)").map(|re| re.is_match(&text)).unwrap_or(false);
    let has_action = regex::Regex::new(r"(?i)(approve|implement|build agent|start implementing|switch|批准|执行|开始实现|切换)")
        .map(|re| re.is_match(&text))
        .unwrap_or(false);
    has_plan && has_action
}

fn with_plan_option_intents(options: Vec<Value>) -> Vec<Value> {
    let infer = |option: &Value| -> Option<&'static str> {
        let text = format!(
            "{} {} {}",
            option.get("id").and_then(Value::as_str).unwrap_or(""),
            option.get("label").and_then(Value::as_str).unwrap_or(""),
            option.get("description").and_then(Value::as_str).unwrap_or("")
        )
        .to_lowercase();
        if regex::Regex::new(r"(?i)(reject|deny|decline|cancel|abort|拒绝|取消)").map(|re| re.is_match(&text)).unwrap_or(false) {
            return Some("reject");
        }
        if regex::Regex::new(r"(?i)(revise|refine|keep planning|continue planning|stay.+plan|修改|完善|继续计划)")
            .map(|re| re.is_match(&text))
            .unwrap_or(false)
        {
            return Some("revise");
        }
        if regex::Regex::new(r"(?i)(allow|accept|approve|proceed|implement|build|yes|批准|执行|开始实现|同意)")
            .map(|re| re.is_match(&text))
            .unwrap_or(false)
        {
            return Some("approve");
        }
        None
    };
    let mut inferred: Vec<Value> = options
        .iter()
        .map(|option| {
            let mut mapped = option.as_object().cloned().unwrap_or_default();
            if mapped.get("intent").is_none() {
                if let Some(intent) = infer(option) {
                    mapped.insert("intent".to_string(), json!(intent));
                }
            }
            Value::Object(mapped)
        })
        .collect();
    let has = |intent: &str, options: &[Value]| options.iter().any(|o| o.get("intent").and_then(Value::as_str) == Some(intent));
    if inferred.len() == 2 && !has("approve", &inferred) {
        inferred[0].as_object_mut().unwrap().insert("intent".to_string(), json!("approve"));
    }
    if inferred.len() == 2 && !has("revise", &inferred) && !has("reject", &inferred) {
        inferred[1].as_object_mut().unwrap().insert("intent".to_string(), json!("revise"));
    }
    inferred
}

/// item/commandExecution/requestApproval and item/fileChange/requestApproval.
async fn handle_codex_approval(
    rpc: &Arc<JsonRpcProcessClient>,
    request: &AdapterStartRequest,
    id: &Value,
    params: &Value,
    method: &str,
) {
    let is_command = method == "item/commandExecution/requestApproval";
    let Some(handler) = request.request_interaction.clone() else {
        // Fail closed: without a user bridge, deny rather than silently approve.
        rpc.respond(id, json!({ "decision": "decline" }));
        return;
    };
    let available: Vec<&str> = params
        .get("availableDecisions")
        .and_then(Value::as_array)
        .map(|d| d.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let decisions: Vec<&str> = CODEX_APPROVAL_DECISIONS
        .iter()
        .copied()
        .filter(|decision| available.is_empty() || available.contains(decision))
        .collect();
    let title = if is_command { "运行命令" } else { "修改文件" };
    let mut detail_parts: Vec<String> = vec![];
    if is_command {
        if let Some(command) = params.get("command").and_then(Value::as_str) {
            detail_parts.push(command.to_string());
        }
    }
    if let Some(reason) = params.get("reason").and_then(Value::as_str) {
        detail_parts.push(reason.to_string());
    }
    if !is_command {
        if let Some(root) = params.get("grantRoot").and_then(Value::as_str) {
            detail_parts.push(format!("grantRoot: {root}"));
        }
    }

    let detail = if detail_parts.is_empty() { Value::Null } else { json!(detail_parts.join("\n")) };
    let outcome = handler(json!({
        "kind": "approval",
        "title": title,
        "detail": detail,
        "options": decisions.iter().map(|decision| json!({ "id": decision, "label": decision })).collect::<Vec<_>>()
    }))
    .await;
    match outcome {
        Ok(response) => {
            let decision = if response.get("outcome").and_then(Value::as_str) == Some("selected") {
                response.get("optionId").and_then(Value::as_str).unwrap_or("cancel")
            } else {
                "cancel"
            };
            rpc.respond(id, json!({ "decision": decision }));
        }
        Err(error) => rpc.respond_error(id, -32000, &error.to_string()),
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use std::time::Duration;
    include!("session_events_tests.rs");

    #[test]
    fn codex_desktop_browser_context_identifies_the_actual_server_without_replacing_native_instructions() {
        let mut request = AdapterStartRequest {
            prompt: "使用 Nautilo 浏览器打开网页".into(),
            mcp_servers: Some(vec![json!({
                "name": "nautilo_browser_", "transport": "http", "desktopBrowser": true,
                "url": "http://127.0.0.1:12345/mcp/private-session", "headers": { "Authorization": "Bearer private-key" }
            })]),
            ..Default::default()
        };
        let params = turn_start_params(&request, "existing-thread").unwrap();
        assert_eq!(params["threadId"], "existing-thread");
        assert_eq!(params["input"][0]["text"], request.prompt);
        assert!(params.get("baseInstructions").is_none());
        assert!(params.get("developerInstructions").is_none());
        assert_eq!(params["additionalContext"]["nautilo.desktop_browser"]["kind"], "application");
        let context = params["additionalContext"]["nautilo.desktop_browser"]["value"].as_str().unwrap();
        assert!(context.contains("nautilo_browser_"));
        assert!(context.contains("browser_run"));
        assert!(!context.contains("12345"));
        assert!(!context.contains("private-session"));
        assert!(!context.contains("private-key"));
        request.mcp_servers = Some(vec![json!({ "name": "unrelated", "transport": "http" })]);
        assert!(turn_start_params(&request, "existing-thread").unwrap().get("additionalContext").is_none());
    }

    #[test]
    fn resumed_turn_overrides_approval_and_sandbox_for_each_selection() {
        let mut request = AdapterStartRequest { instance: json!({"providerOptions":{"permissionMode":"ask"}}), cwd: "C:/project".into(), ..Default::default() };
        for (mode, approval, sandbox) in [("ask", "on-request", "workspaceWrite"), ("full-access", "never", "dangerFullAccess"), ("auto", "on-failure", "workspaceWrite")] {
            request.permission_mode = Some(mode.into());
            let params = turn_start_params(&request, "same-thread").unwrap();
            assert_eq!(params["threadId"], "same-thread");
            assert_eq!(params["approvalPolicy"], approval);
            assert_eq!(params["sandboxPolicy"]["type"], sandbox);
        }
        request.permission_mode = None;
        assert_eq!(turn_start_params(&request, "same-thread").unwrap()["approvalPolicy"], "on-request");
        request.instance = json!({});
        assert_eq!(turn_start_params(&request, "same-thread").unwrap()["sandboxPolicy"]["type"], "workspaceWrite");
    }

    fn deadline() -> tokio::time::Instant {
        tokio::time::Instant::now() + Duration::from_secs(5)
    }

    #[tokio::test]
    async fn queued_cancel_does_not_acquire_or_release_another_turn() {
        let lock = tokio::sync::Mutex::new(());
        let active = lock.lock().await;
        let (cancel, mut cancelled) = watch::channel(false);
        let (sender, mut events) = mpsc::unbounded_channel();
        let waiting = wait_for_codex_turn(&lock, &mut cancelled, deadline(), &sender);
        tokio::pin!(waiting);
        tokio::select! {
            result = &mut waiting => panic!("unexpected admission: {:?}", result),
            _ = async { assert!(matches!(events.recv().await, Some(AdapterEvent::Status { phase, .. }) if phase == "provider_queued")); } => {}
        }
        cancel.send(true).unwrap();
        assert!(matches!(waiting.await, Err(CodexQueueExit::Cancelled)));
        assert!(lock.try_lock().is_err());
        drop(active);
        assert!(lock.try_lock().is_ok());
    }

    #[tokio::test]
    async fn cancellation_wins_when_lock_and_cancel_are_ready_together() {
        let lock = tokio::sync::Mutex::new(());
        let active = lock.lock().await;
        let (cancel, mut cancelled) = watch::channel(false);
        let (sender, mut events) = mpsc::unbounded_channel();
        let waiting = wait_for_codex_turn(&lock, &mut cancelled, deadline(), &sender);
        tokio::pin!(waiting);
        tokio::select! {
            _ = &mut waiting => panic!("unexpected admission"),
            _ = events.recv() => {}
        }
        drop(active);
        cancel.send(true).unwrap();
        assert!(matches!(waiting.await, Err(CodexQueueExit::Cancelled)));
        assert!(lock.try_lock().is_ok());
        assert!(events.try_recv().is_err()); // no provider_starting
    }

    #[tokio::test]
    async fn queued_timeout_leaves_active_turn_untouched() {
        let lock = tokio::sync::Mutex::new(());
        let _active = lock.lock().await;
        let (_cancel, mut cancelled) = watch::channel(false);
        let (sender, mut events) = mpsc::unbounded_channel();
        let result = wait_for_codex_turn(&lock, &mut cancelled, tokio::time::Instant::now() + Duration::from_millis(10), &sender).await;
        assert!(matches!(result, Err(CodexQueueExit::Timeout)));
        assert!(lock.try_lock().is_err());
        assert!(matches!(events.recv().await, Some(AdapterEvent::Status { phase, .. }) if phase == "provider_queued"));
        assert!(matches!(events.recv().await, Some(AdapterEvent::Timeout { .. })));
    }

    #[tokio::test]
    async fn cancelled_before_start_never_acquires_available_lock() {
        let lock = tokio::sync::Mutex::new(());
        let (_cancel, mut cancelled) = watch::channel(true);
        let (sender, mut events) = mpsc::unbounded_channel();
        assert!(matches!(wait_for_codex_turn(&lock, &mut cancelled, deadline(), &sender).await, Err(CodexQueueExit::Cancelled)));
        assert!(lock.try_lock().is_ok());
        assert!(events.try_recv().is_err());
    }

    fn fake_request(prompt: &str) -> (AdapterStartRequest, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("nautilo-codex-queue-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app-server"), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/core-daemon/test/fixtures/fake-codex-queue.cjs"))).unwrap();
        let mut env: HashMap<String, String> = std::env::vars().filter(|(key, _)| ["PATH", "SystemRoot", "PATHEXT"].contains(&key.as_str())).collect();
        env.insert("CODEX_FAKE_LOG".to_string(), root.join("rpc.ndjson").to_string_lossy().into_owned());
        (AdapterStartRequest {
            instance: json!({ "id": Uuid::new_v4().to_string(), "executable": std::env::var("NAUTILO_TEST_NODE").unwrap_or_else(|_| "node".to_string()) }),
            prompt: prompt.to_string(), cwd: root.to_string_lossy().into_owned(), env: Some(env), timeout_ms: Some(5_000),
            ..Default::default()
        }, root)
    }

    async fn until_phase(run: &mut AdapterRun, expected: &str) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(event) = run.events.recv().await {
                if matches!(event, AdapterEvent::Status { ref phase, .. } if phase == expected) { return; }
            }
            panic!("missing phase {expected}");
        }).await.unwrap();
    }

    async fn collect(run: &mut AdapterRun) -> Vec<AdapterEvent> {
        tokio::time::timeout(Duration::from_secs(5), async {
            let mut events = vec![];
            while let Some(event) = run.events.recv().await { events.push(event); }
            events
        }).await.unwrap()
    }

    async fn cleanup(request: &AdapterStartRequest, root: std::path::PathBuf) {
        let pooled = acquire_codex_app_server(request).unwrap();
        pooled.rpc.process_handle().cancel().await;
        discard_codex_app_server(&pooled);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn workflow_codex_adds_tools_to_an_existing_native_thread_without_recreating_it() {
        let (request, root) = fake_request("before-workflow-tools");
        let native = "native-thread-created-before-workflows";
        let mut first = start_single_connection(request.clone(), Some(native.into())).unwrap();
        collect(&mut first).await;
        let mut with_tools = request.clone();
        with_tools.prompt = "workflow-tools-attached".into();
        with_tools.runtime_tools = Some(json!([
            {"name":"agenthub_delegate","inputSchema":{"type":"object"}},
            {"name":"agenthub_workflow_schema","inputSchema":{"type":"object"}}
        ]));
        with_tools.execute_runtime_tool = Some(Arc::new(|_|Box::pin(async {
            Ok(json!({"success":true,"content":"workflow schema"}))
        })));
        assert_ne!(codex_config_fingerprint(&request), codex_config_fingerprint(&with_tools));
        let dynamic = build_codex_dynamic_tools(with_tools.runtime_tools.as_ref(), false).unwrap().unwrap();
        assert_eq!(dynamic.as_array().unwrap().len(), 1);
        assert_eq!(dynamic[0]["name"], "agenthub_delegate");
        let mut second = start_single_connection(with_tools.clone(), Some(native.into())).unwrap();
        let events = collect(&mut second).await;
        assert!(events.iter().any(|e|matches!(e,AdapterEvent::Session{provider_session_id,..} if provider_session_id == native)));
        let pooled = acquire_codex_app_server(&with_tools).unwrap();
        let server = pooled.workflow_tools.as_ref().unwrap().server();
        let args = build_codex_mcp_config_args(&[server.clone(), json!({"name":"user_mcp","transport":"http","url":"http://127.0.0.1:12345/mcp"})]);
        assert!(args.iter().any(|a|a.contains(server["name"].as_str().unwrap())));
        assert!(args.iter().any(|a|a.contains("user_mcp")));
        let mut third = start_single_connection(with_tools.clone(), Some(native.into())).unwrap();
        collect(&mut third).await;
        assert!(Arc::ptr_eq(&pooled, &acquire_codex_app_server(&with_tools).unwrap()));
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line|serde_json::from_str(line).unwrap()).collect();
        assert_eq!(messages.iter().filter(|m|m["event"] == "spawn").count(), 2);
        assert!(!messages.iter().any(|m|m["method"] == "thread/start"));
        let resumes:Vec<_> = messages.iter().filter(|m|m["method"] == "thread/resume").collect();
        assert_eq!(resumes.len(), 2);
        assert!(resumes.iter().all(|m|m["params"]["threadId"] == native && m["params"].get("dynamicTools").is_none()));
        cleanup(&with_tools, root).await;
    }

    /// This opt-in test uses the installed CLI's real handshake, MCP discovery
    /// and native thread persistence. It sends no turn/start or model request.
    #[tokio::test]
    #[ignore = "Set NAUTILO_WORKFLOW_CODEX_CLI to an installed Codex executable"]
    async fn workflow_codex_native_cli_discovers_tools_on_the_original_persisted_thread() -> anyhow::Result<()> {
        let executable = std::env::var("NAUTILO_WORKFLOW_CODEX_CLI")?;
        let root = std::env::temp_dir().join(format!("nautilo-workflow-native-{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("home"))?;
        let mut environment = crate::runtime::security::environment_policy::build_environment(None, Default::default());
        environment.insert("CODEX_HOME".into(), root.join("home").to_string_lossy().into_owned());
        let mut request = AdapterStartRequest {
            instance: json!({"id":Uuid::new_v4().to_string(),"executable":executable}),
            local_session_id: Some(Uuid::new_v4().to_string()),
            cwd: root.to_string_lossy().into_owned(),
            env: Some(environment),
            ..Default::default()
        };
        let mut processes = vec![];
        let outcome = tokio::time::timeout(Duration::from_secs(45), async {
            let original = acquire_codex_app_server(&request)?;
            processes.push(original.clone());
            original.rpc.request("initialize", codex_app_server_initialize_params()).await?;
            original.rpc.notify("initialized", json!({}));
            let started = original.rpc.request("thread/start", json!(thread_options(&request, true)?)).await?;
            let native_id = started["thread"]["id"].as_str().ok_or_else(||anyhow::anyhow!("Native thread id missing"))?.to_string();
            // An empty native thread is lazy-persisted. Append fixture history
            // through the native API, without starting a model turn, then unload
            // it so the CLI flushes its own rollout before transport replacement.
            original.rpc.request("thread/inject_items", json!({"threadId":native_id,"items":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Local workflow protocol fixture. No model turn is requested."}]}]})).await?;
            original.rpc.request("thread/unsubscribe", json!({"threadId":native_id})).await?;
            original.rpc.process_handle().cancel().await;
            discard_codex_app_server(&original);
            request.runtime_tools = Some(json!([{"name":"agenthub_workflow_schema","description":"Inspect the workflow definition language.","inputSchema":{"type":"object","properties":{},"required":[]}}]));
            request.execute_runtime_tool = Some(Arc::new(|_|Box::pin(async {Ok(json!({"success":true,"content":"workflow v1"}))})));
            let upgraded = acquire_codex_app_server(&request)?;
            processes.push(upgraded.clone());
            let server = upgraded.workflow_tools.as_ref().unwrap().server();
            upgraded.rpc.request("initialize", codex_app_server_initialize_params()).await?;
            upgraded.rpc.notify("initialized", json!({}));
            let mut params = thread_options(&request, false)?;
            params.insert("threadId".into(), json!(native_id));
            let resumed = upgraded.rpc.request("thread/resume", json!(params)).await?;
            anyhow::ensure!(resumed["thread"]["id"] == native_id, "Codex changed the native thread identity");
            let mut discovered = false;
            for _ in 0..30 {
                let status = upgraded.rpc.request("mcpServerStatus/list", json!({"limit":100})).await?;
                if status["data"].as_array().into_iter().flatten().any(|s|s["name"] == server["name"] && s["tools"].as_object().is_some_and(|tools|tools.contains_key("workflow_schema"))) {
                    discovered = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            anyhow::ensure!(discovered, "The real native CLI did not discover workflow_schema on its resumed thread");
            let receipt = upgraded.rpc.request("mcpServer/tool/call",json!({"threadId":native_id,"server":server["name"],"tool":"workflow_schema","arguments":{}})).await?;
            anyhow::ensure!(receipt.to_string().contains("workflow v1"), "Native MCP tool receipt was not returned: {receipt}");
            Ok::<_, anyhow::Error>(())
        }).await;
        for process in &processes {
            process.rpc.process_handle().cancel().await;
            discard_codex_app_server(process);
        }
        drop(processes);
        let _ = std::fs::remove_dir_all(&root);
        outcome??;
        Ok(())
    }

    #[tokio::test]
    async fn native_plugin_elicitation_survives_the_real_rpc_dispatch_and_waits_for_auth() {
        for (accept, missing_id) in [(true, false), (true, true), (false, false)] {
            let (mut request, root) = fake_request("plugin approval");
            if missing_id { request.env.as_mut().unwrap().insert("CODEX_FAKE_MISSING_PLUGIN_ID".into(), "1".into()); }
            std::fs::write(root.join("app-server"), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/core-daemon/test/fixtures/fake-codex-elicitation.cjs"))).unwrap();
            let prompts = Arc::new(Mutex::new(Vec::new()));
            let seen = prompts.clone();
            request.request_interaction = Some(Arc::new(move |input| {
                seen.lock().unwrap().push(input);
                Box::pin(async move { Ok(if accept { json!({"outcome":"selected","optionId":"confirm"}) } else { json!({"outcome":"cancelled"}) }) })
            }));
            let mut run = start_codex_app_server(request.clone(), None).unwrap();
            let events = collect(&mut run).await;
            assert!(events.iter().any(|event| matches!(event, AdapterEvent::Message{text,..} if text == if accept {"Connected"} else {"Cancelled"})));
            let prompts = prompts.lock().unwrap();
            assert_eq!(prompts.len(), if accept {2} else {1});
            if accept {
                assert_eq!(prompts[0]["presentation"]["type"], "plugin_install");
                assert_eq!(prompts[1]["presentation"]["type"], "plugin_authorization");
                assert_eq!(prompts[1]["links"][0]["url"], "https://chatgpt.com/apps/github");
            }
            let rpc_log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
            assert_eq!(rpc_log.contains("\"method\":\"plugin/install\""), accept);
            if accept { assert!(rpc_log.contains("\"pluginName\":\"plugin_fixture_github\"")); }
            assert!(rpc_log.contains("\"mcpServerOpenaiFormElicitation\":true"));
            drop(prompts);
            cleanup(&request, root).await;
        }
    }

    #[tokio::test]
    async fn native_child_join_keeps_dispatch_identity_and_parent_lifecycle_isolated() {
        let (request, root) = fake_request("native-child");
        let mut run = start_single_connection(request.clone(), None).unwrap();
        let events = collect(&mut run).await;
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Message { text, subagent_dispatch_id: Some(id), .. } if id == "spawn-native" && text == "Child snapshot before join")));
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Message { text, subagent_dispatch_id: Some(id), .. } if id == "spawn-native" && text == "Real native child result")));
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Tool { call_id: Some(id), input: Some(input), .. } if id == "spawn-native" && input["agentsStates"]["native-child-thread"]["status"] == "completed")));
        assert!(!events.iter().any(|event| matches!(event, AdapterEvent::Usage { input_tokens: Some(999999), .. })));
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Message { text, subagent_dispatch_id: None, .. } if text == "done:native-child")));
        assert!(matches!(events.last(), Some(AdapterEvent::Exit { exit_code: Some(0), .. })));
        let calls = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        assert!(!calls.contains("thread/subscribe"));
        assert!(calls.contains("native-child-thread"));
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn composer_plan_and_goal_use_native_codex_protocol() {
        let (mut request, root) = fake_request("prepare a plan");
        request.model = Some("test-model".into());
        request.agent_mode = Some("plan".into());
        let mut plan = start_single_connection(request.clone(), None).unwrap();
        assert!(matches!(collect(&mut plan).await.last(), Some(AdapterEvent::Exit { exit_code: Some(0), .. })));

        request.agent_mode = Some("default".into());
        request.prompt = "/goal Verify the build".into();
        let mut goal = start_single_connection(request.clone(), Some("existing-thread".into())).unwrap();
        assert!(matches!(collect(&mut goal).await.last(), Some(AdapterEvent::Exit { exit_code: Some(0), .. })));
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let frames: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let plan = frames.iter().find(|frame| frame["method"] == "turn/start").unwrap();
        assert_eq!(plan["params"]["collaborationMode"]["mode"], "plan");
        assert_eq!(plan["params"]["sandboxPolicy"]["type"], "readOnly");
        let goal: Vec<_> = frames.iter().filter(|frame| frame["params"]["threadId"] == "existing-thread").collect();
        assert!(goal.windows(3).any(|calls| calls[0]["method"] == "thread/goal/set"
            && calls[0]["params"]["status"] == "paused" && calls[0]["params"]["objective"] == "Verify the build"
            && calls[1]["method"] == "turn/start" && calls[1]["params"]["collaborationMode"]["mode"] == "default"
            && calls[2]["method"] == "thread/goal/set" && calls[2]["params"]["status"] == "active"));
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn modern_compaction_item_completes_and_errors_terminate_without_an_old_notification() {
        let (mut request, root)=fake_request("compact");request.provider_command=Some("compact".into());
        let mut run=start_single_connection(request.clone(),Some("thread-for-compaction".into())).unwrap();
        let events=collect(&mut run).await;
        assert!(events.iter().any(|event|matches!(event,AdapterEvent::Message{text,..} if text.contains("已压缩"))));
        assert!(matches!(events.last(),Some(AdapterEvent::Exit{exit_code:Some(0),..})));
        request.env.as_mut().unwrap().insert("CODEX_FAKE_COMPACT_ERROR".into(),"1".into());
        let mut failed=start_single_connection(request.clone(),Some("thread-for-compaction".into())).unwrap();
        let events=collect(&mut failed).await;
        assert!(events.iter().any(|event|matches!(event,AdapterEvent::Error{message} if message.contains("Compaction API rejected"))));
        assert!(matches!(events.last(),Some(AdapterEvent::Exit{exit_code:Some(1),..})));
        cleanup(&request,root).await;
    }

    #[tokio::test]
    async fn failed_terminal_turn_stays_failed_and_retry_notice_can_recover() {
        let (request, root) = fake_request("failed-turn");
        let mut failed = start_single_connection(request.clone(), None).unwrap();
        let events = collect(&mut failed).await;
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Error { message } if message.contains("rejected the credential"))));
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Status { phase, .. } if phase == "turn_failed")));
        assert!(!events.iter().any(|event| matches!(event, AdapterEvent::Status { phase, .. } if phase == "turn_completed")));
        assert!(matches!(events.last(), Some(AdapterEvent::Exit { exit_code: Some(1), .. })));
        let mut retry_request = request.clone();
        retry_request.prompt = "retry-turn".into();
        let mut retry = start_single_connection(retry_request, None).unwrap();
        let events = collect(&mut retry).await;
        assert!(!events.iter().any(|event| matches!(event, AdapterEvent::Error { .. })));
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Message { text, .. } if text == "done:retry-turn")));
        assert!(matches!(events.last(), Some(AdapterEvent::Exit { exit_code: Some(0), .. })));
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn fake_rpc_queued_cancel_preserves_active_session_and_fifo() {
        let (request, root) = fake_request("slow");
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut second = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut second, "provider_queued").await;
        tokio::time::timeout(Duration::from_millis(100), second.cancel()).await.unwrap();
        let mut third_request = request.clone(); third_request.prompt = "foreign".to_string();
        let mut third = start_single_connection(third_request, None).unwrap();
        let first_events = collect(&mut first).await;
        let third_events = collect(&mut third).await;
        assert!(first_events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:slow")));
        assert!(third_events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:foreign")));
        assert!(!third_events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text.contains("MUST NOT LEAK"))));
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(messages.iter().filter(|v| v["method"] == "initialize").count(), 1);
        assert_eq!(messages.iter().filter(|v| v["method"] == "turn/start").count(), 2);
        assert!(messages.iter().any(|v| v["id"] == "foreign-tool" && v["error"]["code"] == -32600));
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn fake_rpc_active_cancel_keeps_process_for_next_session() {
        let (mut request, root) = fake_request("tool-after-interrupt");
        let tool_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = tool_calls.clone();
        request.execute_runtime_tool = Some(Arc::new(move |_| {
            observed.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(json!({ "success": true, "content": "must not execute" })) })
        }));
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut next = request.clone(); next.prompt = "fast".to_string();
        let mut second = start_single_connection(next, None).unwrap();
        until_phase(&mut second, "provider_queued").await;
        tokio::time::timeout(Duration::from_secs(1), first.cancel()).await.unwrap();
        let events = collect(&mut second).await;
        assert!(events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:fast")));
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(messages.iter().filter(|v| v["method"] == "initialize").count(), 1);
        assert!(messages.iter().any(|v| v["method"] == "turn/interrupt" && v.get("id").is_some()));
        assert_eq!(tool_calls.load(Ordering::SeqCst), 0);
        assert!(messages.iter().any(|v| v["id"] == "after-cancel-tool" && v["error"]["code"] == -32600));
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn fake_rpc_queue_timeout_does_not_kill_active_process() {
        let (request, root) = fake_request("slow");
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut queued_request = request.clone(); queued_request.timeout_ms = Some(15);
        let mut queued = start_single_connection(queued_request, None).unwrap();
        let queued_events = collect(&mut queued).await;
        assert!(queued_events.iter().any(|e| matches!(e, AdapterEvent::Timeout { .. })));
        let first_events = collect(&mut first).await;
        assert!(first_events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:slow")));
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        assert_eq!(log.lines().filter(|line| serde_json::from_str::<Value>(line).unwrap()["method"] == "turn/start").count(), 1);
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn fake_rpc_config_retirement_waits_for_the_active_turn() {
        let (request, root) = fake_request("slow");
        let original = acquire_codex_app_server(&request).unwrap();
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut next = request.clone();
        next.prompt = "fast".to_string();
        next.instance["models"] = json!([{ "id": "different-catalog" }]);
        assert_ne!(codex_config_fingerprint(&request), codex_config_fingerprint(&next));
        let mut second = start_single_connection(next.clone(), None).unwrap();
        assert!(original.rpc.process_handle().is_alive());
        let events = collect(&mut first).await;
        assert!(events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:slow")));
        let second_events = collect(&mut second).await;
        assert!(second_events.iter().any(|e| matches!(e, AdapterEvent::Message { text, .. } if text == "done:fast")));
        tokio::time::timeout(Duration::from_secs(1), original.rpc.process_handle().wait()).await.unwrap();
        cleanup(&next, root).await;
    }


    #[tokio::test]
    async fn fake_rpc_missing_interrupt_response_retires_connection() {
        let (request, root) = fake_request("no-interrupt-response");
        let original = acquire_codex_app_server(&request).unwrap();
        let mut run = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut run, "turn_started").await;
        tokio::time::timeout(Duration::from_secs(5), run.cancel()).await.unwrap();
        assert!(!original.rpc.process_handle().is_alive());
        let _ = std::fs::remove_dir_all(root);
    }


    #[tokio::test]
    async fn fake_rpc_active_timeout_does_not_overwrite_timeout_with_error() {
        let (mut request, root) = fake_request("hang");
        request.timeout_ms = Some(250);
        let mut run = start_single_connection(request.clone(), None).unwrap();
        let events = collect(&mut run).await;
        assert!(events.iter().any(|e| matches!(e, AdapterEvent::Timeout { .. })));
        assert!(!events.iter().any(|e| matches!(e, AdapterEvent::Error { .. })));
        let resident = acquire_codex_app_server(&request).unwrap();
        assert!(resident.rpc.process_handle().is_alive());
        cleanup(&request, root).await;
    }


    #[tokio::test]
    async fn queued_sessions_share_one_replacement_without_replaying_a_started_turn() {
        let (request, root) = fake_request("crash-controlled");
        let original = acquire_codex_app_server(&request).unwrap();
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut waiting = vec![];
        for _ in 0..3 {
            let mut next = request.clone(); next.prompt = "fast".to_string();
            let mut run = start_single_connection(next, None).unwrap();
            until_phase(&mut run, "provider_queued").await;
            waiting.push(run);
        }
        original.rpc.request("test/crash", json!({})).await.unwrap();
        let first_events = collect(&mut first).await;
        assert!(first_events.iter().any(|event| matches!(event, AdapterEvent::Exit { exit_code: Some(17), .. })));
        for run in &mut waiting {
            let events = collect(run).await;
            assert_eq!(events.iter().filter(|event| matches!(event, AdapterEvent::Message { text, .. } if text == "done:fast")).count(), 1);
            assert!(!events.iter().any(|event| matches!(event, AdapterEvent::Error { .. })));
        }
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(messages.iter().filter(|value| value["event"] == "spawn").count(), 2);
        assert_eq!(messages.iter().filter(|value| value["method"] == "initialize").count(), 2);
        assert_eq!(messages.iter().filter(|value| value["method"] == "turn/start" && value["params"]["input"][0]["text"] == "crash-controlled").count(), 1);
        assert_eq!(messages.iter().filter(|value| value["method"] == "turn/start" && value["params"]["input"][0]["text"] == "fast").count(), 3);
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn queued_recovery_preserves_resume_identity_and_permissions() {
        let (request, root) = fake_request("crash-controlled");
        let original = acquire_codex_app_server(&request).unwrap();
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut next = request.clone(); next.prompt = "fast".to_string();
        next.permission_mode = Some("ask".to_string());
        let expected_options = thread_options(&next, true).unwrap();
        let mut resumed = start_single_connection(next, Some("existing-provider-thread".to_string())).unwrap();
        until_phase(&mut resumed, "provider_queued").await;
        original.rpc.request("test/crash", json!({})).await.unwrap();
        collect(&mut first).await;
        let events = collect(&mut resumed).await;
        assert_eq!(events.iter().filter(|event| matches!(event, AdapterEvent::Session { provider_session_id, .. } if provider_session_id == "existing-provider-thread")).count(), 1);
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let resumes: Vec<_> = messages.iter().filter(|value| value["method"] == "thread/resume").collect();
        assert_eq!(resumes.len(), 1);
        assert_eq!(resumes[0]["params"]["threadId"], "existing-provider-thread");
        assert_eq!(resumes[0]["params"]["approvalPolicy"], expected_options["approvalPolicy"]);
        assert_eq!(resumes[0]["params"]["sandbox"], expected_options["sandbox"]);
        cleanup(&request, root).await;
    }

    #[tokio::test]
    async fn queued_recovery_never_rolls_back_changed_configuration() {
        let (request, root) = fake_request("fast");
        let old = acquire_codex_app_server(&request).unwrap();
        old.rpc.process_handle().cancel().await;
        discard_codex_app_server(&old);
        let mut current = request.clone();
        current.env.as_mut().unwrap().insert("CODEX_FAKE_ACCOUNT".to_string(), "new-config-marker".to_string());
        let newer = acquire_codex_app_server(&current).unwrap();
        newer.rpc.process_handle().cancel().await;
        discard_codex_app_server(&newer);
        let recovery = acquire_codex_app_server_matching(&request, Some((old.config_fingerprint, old.generation)));
        assert!(recovery.is_err());
        assert_eq!(CODEX_APP_SERVER_POOL.lock().unwrap().get(&codex_instance_key(&request)).unwrap().config_fingerprint, newer.config_fingerprint);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn failed_replacement_is_not_restarted_by_every_old_waiter() {
        let (request, root) = fake_request("fast");
        let old = acquire_codex_app_server(&request).unwrap();
        old.rpc.process_handle().cancel().await;
        discard_codex_app_server(&old);
        let origin = Some((old.config_fingerprint, old.generation));
        let replacement = acquire_codex_app_server_matching(&request, origin).unwrap();
        let reused = acquire_codex_app_server_matching(&request, origin).unwrap();
        assert!(Arc::ptr_eq(&replacement, &reused));
        let catalog_directory = root.join("retired-catalog");
        std::fs::create_dir_all(&catalog_directory).unwrap();
        *replacement.catalog_cleanup.lock().unwrap() = Some(PathBufCleanup(catalog_directory.clone()));
        replacement.rpc.process_handle().cancel().await;
        for _ in 0..8 { assert!(acquire_codex_app_server_matching(&request, origin).is_err()); }
        assert!(!catalog_directory.exists());
        assert!(CODEX_APP_SERVER_POOL.lock().unwrap().get(&codex_instance_key(&request)).unwrap().connection.is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn cancelled_or_expired_waiter_does_not_recover_dead_connection() {
        let (request, root) = fake_request("crash-controlled");
        let original = acquire_codex_app_server(&request).unwrap();
        let mut first = start_single_connection(request.clone(), None).unwrap();
        until_phase(&mut first, "turn_started").await;
        let mut next = request.clone(); next.prompt = "fast".to_string();
        let mut cancelled = start_single_connection(next.clone(), None).unwrap();
        until_phase(&mut cancelled, "provider_queued").await;
        cancelled.cancel().await;
        next.timeout_ms = Some(20);
        let mut expired = start_single_connection(next, None).unwrap();
        let events = collect(&mut expired).await;
        assert!(events.iter().any(|event| matches!(event, AdapterEvent::Timeout { .. })));
        original.rpc.request("test/crash", json!({})).await.unwrap();
        collect(&mut first).await;
        let log = std::fs::read_to_string(root.join("rpc.ndjson")).unwrap();
        let messages: Vec<Value> = log.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(messages.iter().filter(|value| value["event"] == "spawn").count(), 1);
        assert_eq!(messages.iter().filter(|value| value["method"] == "turn/start").count(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn config_tombstone_is_pruned_after_its_last_waiter_drops() {
        let (request, root) = fake_request("fast");
        let old = acquire_codex_app_server(&request).unwrap();
        old.rpc.process_handle().cancel().await;
        discard_codex_app_server(&old);
        let key = codex_instance_key(&request);
        assert!(CODEX_APP_SERVER_POOL.lock().unwrap().contains_key(&key));
        drop(old);
        let (other, other_root) = fake_request("fast");
        let fresh = acquire_codex_app_server(&other).unwrap();
        assert!(!CODEX_APP_SERVER_POOL.lock().unwrap().contains_key(&key));
        fresh.rpc.process_handle().cancel().await;
        discard_codex_app_server(&fresh);
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(other_root);
    }

}
