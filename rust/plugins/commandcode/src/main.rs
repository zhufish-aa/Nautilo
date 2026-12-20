//! Nautilo native provider plugin for Command Code (`command-code`).
//!
//! Command Code (https://commandcode.ai, npm `command-code`) is an agentic
//! coding CLI. ACP keeps the native session alive across Nautilo turns. Older
//! CLIs and custom headless arguments use one invocation per turn:
//!
//!   command-code -p --output-format json [flags]
//!
//! with the user prompt piped to stdin (avoids Windows arg-length/quoting
//! limits). The CLI streams NDJSON on stdout:
//!
//!   {"type":"event","event":{...}}   AgentEvent passthrough (unknown types ignored)
//!   {"type":"result","subtype":"success|error|max_turns","sessionId"?,
//!    "usage":{inputTokens,outputTokens,cacheReadTokens,cacheWriteTokens},
//!    "durationMs","finalText","error"?}
//!
//! AgentEvents translate 1:1 into Nautilo AdapterEvents; the result line
//! finalizes the run (session id, fallback final message, usage totals,
//! terminal status, exit). Session resume maps to `--resume <sessionId>`.
//! Bound API connections use an isolated BYOK config and local-only mode;
//! unbound invocations use Command Code's own account login.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acp;
mod history;
mod native_experience;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::time::Instant;

use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

use agenthub_plugin_sdk::process::{self, ProcessEvent, ProcessRequest};
use agenthub_plugin_sdk::session_pool::{ResidentProcess, SessionPool};
use agenthub_plugin_sdk::{DaemonChannel, ProviderPlugin};

/// Hard cap for a single buffered NDJSON line (safety valve against runaway output).
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// trae/opencode default: 20 MiB of CLI output per run unless the host asks otherwise.
const DEFAULT_MAX_OUTPUT_BYTES: u64 = 20 * 1024 * 1024;

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn str_of(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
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

fn executable_of(instance: &Value) -> String {
    str_of(instance, "executable")
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "command-code".to_string())
}

fn descriptor() -> Value {
    json!({
        "providerId": "commandcode",
        "name": "Command Code",
        "vendor": "Command Code",
        "capabilities": ["headless_structured", "tool_streaming"],
        "defaultExecutable": "command-code",
        "credentialEnv": [],
        "envPassthrough": [],
        "permissionModes": [
            { "value": "standard", "name": { "zh-CN": "标准", "en-US": "Standard" },
              "description": { "zh-CN": "按原生权限规则审批修改和命令，无头模式下默认拒绝这些操作", "en-US": "Uses native approvals for edits and commands. Headless mode blocks them by default." } },
            { "value": "auto-accept", "name": { "zh-CN": "自动接受", "en-US": "Auto-accept" },
              "description": { "zh-CN": "自动接受文件编辑（--auto-accept）", "en-US": "Auto-accept file edits (--auto-accept)" } },
            { "value": "dont-ask", "name": { "zh-CN": "不询问", "en-US": "Don't ask" },
              "description": { "zh-CN": "fail-closed 白名单模式，适合 CI 场景（--permission-mode dont-ask）", "en-US": "Fail-closed allowlist mode for CI (--permission-mode dont-ask)" } },
            { "value": "plan", "name": { "zh-CN": "计划模式", "en-US": "Plan mode" },
              "description": { "zh-CN": "只读分析，不执行修改（--plan）", "en-US": "Read-only analysis, no modifications (--plan)" } },
            { "value": "yolo", "name": { "zh-CN": "完全放行", "en-US": "Full autonomy" },
              "description": { "zh-CN": "所有工具调用自动放行，不再请求确认（--yolo）", "en-US": "Every tool call runs without prompting (--yolo)" } }
        ],
        "contextWindowDiscovery": false
    })
}

// ---------------------------------------------------------------- capture helpers

async fn capture(command: &str, args: &[String]) -> (String, Option<i32>) {
    capture_in(command, args.to_vec(), std::env::vars().collect(), None).await
}

async fn capture_in(
    command: &str,
    args: Vec<String>,
    mut env: HashMap<String, String>,
    cwd: Option<String>,
) -> (String, Option<i32>) {
    if args
        .last()
        .is_some_and(|arg| matches!(arg.as_str(), "--version" | "--help"))
    {
        env.entry("DO_NOT_TRACK".into())
            .or_insert_with(|| "1".into());
    }
    let listing=args.last().is_some_and(|v|v=="--list-models");
    let started = match process::start(&ProcessRequest {
        command: command.to_string(),
        args,
        env: Some(env),
        inherit_env: !listing,
        cwd,
        timeout_ms: Some(if listing{26_000}else{8_000}),
        idle_timeout_ms: Some(if listing{24_000}else{4_000}),
        max_output_bytes: Some(512 * 1024),
        ..Default::default()
    }) {
        Ok(started) => started,
        Err(error) => return (error.to_string(), None),
    };
    let mut guard = ResidentProcess::new(started);
    let started = guard.process.as_mut().unwrap();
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

// ---------------------------------------------------------------- model discovery

/// A bare token that plausibly is a model id (defensive parse of the
/// `--list-models` text output; the exact format is not contractual).
fn is_model_id_line(line: &str) -> bool {
    if line.is_empty() || line.len() > 128 {
        return false;
    }
    if line.starts_with('#') || line.starts_with("http") {
        return false;
    }
    // Skip bare numbers (row counts etc.).
    if line.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    line.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/' | ':'))
        && line.chars().any(|c| c.is_ascii_alphabetic())
}

fn parse_commandcode_models(text: &str) -> Value {
    let mut ids: Vec<String> = Vec::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut notes:HashMap<String,String>=HashMap::new();
    let mut marked_default:Option<String>=None;
    let mut declared=None;
    if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
        let items: Vec<Value> = match &value {
            Value::Array(items) => items.clone(),
            Value::Object(_) => value.get("models").and_then(Value::as_array).cloned().unwrap_or_default(),
            _ => vec![],
        };
        for item in &items {
            let (id, name) = match item {
                Value::String(s) => (s.clone(), s.clone()),
                Value::Object(_) => (
                    str_of(item, "id").or_else(|| str_of(item, "name")).unwrap_or_default(),
                    str_of(item, "name")
                        .or_else(|| str_of(item, "displayName"))
                        .unwrap_or_default(),
                ),
                _ => continue,
            };
            if !id.is_empty() && !ids.contains(&id) {
                if !name.is_empty() {
                    names.insert(id.clone(), name);
                }
                ids.push(id);
            }
        }
    } else {
        let modern=text.lines().any(|l|l.trim_start().to_ascii_lowercase().starts_with("available models"));
        for raw in text.lines(){
            let line=raw.trim();if line.is_empty(){continue;}
            if line.to_ascii_lowercase().starts_with("available models"){
                declared=line.split_whitespace().find_map(|w|w.parse::<usize>().ok());continue;
            }
            if modern && line.to_ascii_lowercase().contains("(headless only)"){break;}
            let (id,description)=if modern{
                if let Some(idx)=line.find(char::is_whitespace){
                    let rest=&line[idx..];let desc=rest.trim_start();
                    if !rest.starts_with('\t') && rest.len()-desc.len()<2 {continue;}
                    (&line[..idx],desc)
                } else if line.contains('/') { (line,"") } else { continue }
            }else{(line,"")};
            if id.ends_with(':')||!is_model_id_line(id)||ids.iter().any(|x|x==id){continue;}
            ids.push(id.to_owned());
            if description.ends_with("(default)"){marked_default=Some(id.to_owned());}
            if !description.is_empty(){notes.insert(id.to_owned(),description.trim_end_matches("(default)").trim().into());}
        }
    }
    let default=marked_default.as_ref().or_else(||ids.first());
    let models: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "displayName": names.get(id).cloned().unwrap_or_else(|| id.clone()),
                "description": notes.get(id).map(String::as_str).unwrap_or(""),
                "isDefault": default==Some(id),
                "contextWindow": Value::Null,
                "maxTokens": Value::Null,
                "capabilities": ["tool_use"],
                "reasoningEfforts": [],
                "defaultReasoningEffort": "",
                "serviceTiers": []
            })
        })
        .collect();
    let mut catalog=json!({
        "providerId": "commandcode","models":models,"defaultModel":default,
        "source":if ids.is_empty(){"unavailable"}else{"provider_cli"},"fetchedAt":now_iso()
    });
    if ids.is_empty(){catalog["warning"]=json!("Command Code 未返回可识别的模型目录。");}
    else if let Some(n)=declared.filter(|n|*n!=ids.len()){catalog["warning"]=json!(format!("CLI 标有 {n} 个模型，成功读出了 {} 条不同的模型 ID。",ids.len()));}
    catalog
}

// ---------------------------------------------------------------- event translation

#[derive(Default)]
struct CcParseState {
    message_sequence: u32,
    current_message_id: Option<String>,
    current_thinking_id: Option<String>,
    streamed_text: bool,
    streamed_thinking: bool,
    session_emitted: bool,
    model_error: bool,
    error_reported: bool,
    settled: bool,
    tool_names: HashMap<String, String>,
}

impl CcParseState {
    fn message_id(&self) -> Value {
        self.current_message_id.clone().map(Value::String).unwrap_or(Value::Null)
    }

    fn thinking_id(&self) -> Value {
        self.current_thinking_id.clone().map(Value::String).unwrap_or(Value::Null)
    }

    fn report_error(&mut self, message: String) -> Vec<Value> {
        self.model_error = true;
        self.error_reported = true;
        vec![json!({ "kind": "error", "message": message })]
    }
}

/// Joins printable text out of a tool result: a plain string, an array of
/// content blocks (`{"type":"text","text":…}`), or anything else stringified.
fn blocks_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .map(str::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn error_text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(_) => value
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| value.to_string()),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn usage_event(usage: &Value, raw: &Value, scope: &str) -> Value {
    let input = usage.get("inputTokens").and_then(Value::as_u64);
    let cache_read = usage.get("cacheReadTokens").and_then(Value::as_u64);
    let cache_write = usage.get("cacheWriteTokens").and_then(Value::as_u64);
    let context_used = if scope == "context" {
        [input, cache_read, cache_write].into_iter().flatten().reduce(|a,b| a+b)
    } else { None };
    json!({
        "kind": "usage",
        "usageScope": scope,
        "inputTokensIncludesCache": false,
        "inputTokens": usage.get("inputTokens").cloned().unwrap_or(Value::Null),
        "cachedInputTokens": usage.get("cacheReadTokens").cloned().unwrap_or(Value::Null),
        "cacheCreationInputTokens": usage.get("cacheWriteTokens").cloned().unwrap_or(Value::Null),
        "outputTokens": usage.get("outputTokens").cloned().unwrap_or(Value::Null),
        "contextUsed": context_used,
        "raw": raw
    })
}

// A process may close stdout immediately after its final JSON object.
fn take_json_lines(buffer: &mut String, at_eof: bool) -> Vec<String> {
    let mut lines: Vec<String> = buffer.split('\n').map(str::to_string).collect();
    *buffer = lines.pop().unwrap_or_default();
    if at_eof && !buffer.trim().is_empty() {
        lines.push(std::mem::take(buffer));
    }
    lines
}

/// Maps one Command Code AgentEvent to zero or more Nautilo AdapterEvents.
/// Unknown event types are ignored (the CLI is forward-compatible).
fn translate_agent_event(event: &Value, state: &mut CcParseState) -> Vec<Value> {
    let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "run_start" => {
            let mut out = vec![];
            if !state.session_emitted {
                if let Some(session_id) = str_of(event, "sessionId").filter(|s| !s.is_empty()) {
                    state.session_emitted = true;
                    out.push(json!({ "kind": "session", "providerSessionId": session_id, "raw": event }));
                }
            }
            out
        }
        "message_start" => {
            state.message_sequence += 1;
            state.current_message_id = Some(format!("cc-message-{}", state.message_sequence));
            state.current_thinking_id = Some(format!("cc-thinking-{}", state.message_sequence));
            state.streamed_text = false;
            state.streamed_thinking = false;
            vec![]
        }
        "text_delta" => {
            state.streamed_text = true;
            vec![json!({
                "kind": "message",
                "text": event.get("delta").and_then(Value::as_str).unwrap_or(""),
                "phase": "delta",
                "messageId": state.message_id(),
                "raw": event
            })]
        }
        "thinking_start" => vec![],
        "thinking_delta" => {
            state.streamed_thinking = true;
            vec![json!({
                "kind": "thinking",
                "text": event.get("delta").and_then(Value::as_str).unwrap_or(""),
                "phase": "delta",
                "messageId": state.thinking_id(),
                "raw": event
            })]
        }
        "thinking_end" => {
            let text = str_of(event, "text").unwrap_or_default();
            let mut out = vec![];
            if !state.streamed_thinking && !text.is_empty() {
                state.streamed_thinking = true;
                out.push(json!({
                    "kind": "thinking",
                    "text": text,
                    "phase": "delta",
                    "messageId": state.thinking_id(),
                    "raw": event
                }));
            }
            if state.streamed_thinking {
                out.push(json!({
                    "kind": "thinking",
                    "text": text,
                    "phase": "completed",
                    "messageId": state.thinking_id(),
                    "raw": event
                }));
            }
            out
        }
        // message_update duplicates message_end's full content; the end frame is authoritative.
        "message_update" => vec![],
        "message_end" => {
            let content = event.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut out = vec![];
            if !state.streamed_text {
                let text: String = content
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
                    .join("");
                if !text.is_empty() {
                    state.streamed_text = true;
                    out.push(json!({
                        "kind": "message",
                        "text": text,
                        "phase": "delta",
                        "messageId": state.message_id(),
                        "raw": event
                    }));
                }
            }
            let thinking: String = content
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("thinking"))
                    .filter_map(|part| {
                        part.get("thinking")
                            .and_then(Value::as_str)
                            .or_else(|| part.get("text").and_then(Value::as_str))
                    })
                    .map(str::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
            if !state.streamed_thinking {
                if !thinking.is_empty() {
                    state.streamed_thinking = true;
                    out.push(json!({
                        "kind": "thinking",
                        "text": thinking,
                        "phase": "delta",
                        "messageId": state.thinking_id(),
                        "raw": event
                    }));
                }
            }
            if state.streamed_thinking {
                out.push(json!({
                    "kind": "thinking",
                    "text": thinking,
                    "phase": "completed",
                    "messageId": state.thinking_id(),
                    "raw": event
                }));
            }
            out.push(json!({
                "kind": "message",
                "text": "",
                "phase": "completed",
                "messageId": state.message_id(),
                "raw": event
            }));
            out
        }
        "model_request_end" => {
            let usage = event.get("usage").cloned().unwrap_or(Value::Null);
            if usage.is_object() {
                vec![usage_event(&usage, event, "context")]
            } else {
                vec![]
            }
        }
        "tool_running" => {
            let call_id = str_of(event, "toolCallId").unwrap_or_default();
            let name = str_of(event, "toolName").unwrap_or_else(|| "tool".to_string());
            state.tool_names.insert(call_id.clone(), name.clone());
            vec![json!({
                "kind": "tool",
                "callId": call_id,
                "name": name,
                "phase": "started",
                "input": { "description": event.get("description").cloned().unwrap_or(Value::Null) },
                "fileDiff": Value::Null,
                "raw": event
            })]
        }
        "tool_completed" => {
            let call_id = str_of(event, "toolCallId").unwrap_or_default();
            let name = str_of(event, "toolName")
                .or_else(|| state.tool_names.get(&call_id).cloned())
                .unwrap_or_else(|| "tool".to_string());
            vec![json!({
                "kind": "tool",
                "callId": call_id,
                "name": name,
                "phase": "completed",
                "input": Value::Null,
                "output": blocks_text(event.get("result").unwrap_or(&Value::Null)),
                "success": true,
                "fileDiff": Value::Null,
                "raw": event
            })]
        }
        "tool_errored" => {
            let call_id = str_of(event, "toolCallId").unwrap_or_default();
            let name = str_of(event, "toolName")
                .or_else(|| state.tool_names.get(&call_id).cloned())
                .unwrap_or_else(|| "tool".to_string());
            let error = error_text_of(event.get("error").unwrap_or(&Value::Null));
            vec![json!({
                "kind": "tool",
                "callId": call_id,
                "name": name,
                "phase": "completed",
                "input": Value::Null,
                "output": if error.is_empty() { "工具执行失败".to_string() } else { error },
                "success": false,
                "fileDiff": Value::Null,
                "raw": event
            })]
        }
        "tool_denied" | "tool_hook_blocked" => {
            let call_id = str_of(event, "toolCallId").unwrap_or_default();
            let name = str_of(event, "toolName")
                .or_else(|| state.tool_names.get(&call_id).cloned())
                .unwrap_or_else(|| "tool".to_string());
            let reason = if kind == "tool_denied" {
                "工具调用被权限策略拒绝"
            } else {
                "工具调用被 hook 拦截"
            };
            vec![json!({
                "kind": "tool",
                "callId": call_id,
                "name": name,
                "phase": "completed",
                "input": Value::Null,
                "output": reason,
                "success": false,
                "fileDiff": Value::Null,
                "raw": event
            })]
        }
        "run_error" => state.report_error({
            let text = error_text_of(event.get("error").unwrap_or(&Value::Null));
            if text.is_empty() { "Command Code 运行失败".to_string() } else { text }
        }),
        "auth_required" => state.report_error(
            "Command Code 需要登录：请在终端运行 `command-code login` 后重试".to_string(),
        ),
        "api_retry" => vec![json!({
            "kind": "raw",
            "stream": "stderr",
            "text": format!(
                "command-code retry #{} in {}ms: {}\n",
                event.get("attempt").and_then(Value::as_u64).map(|v| v.to_string()).unwrap_or_default(),
                event.get("delayMs").and_then(Value::as_u64).map(|v| v.to_string()).unwrap_or_default(),
                error_text_of(event.get("error").unwrap_or(&Value::Null))
            )
        })],
        "stream_restart" => vec![json!({
            "kind": "raw",
            "stream": "stderr",
            "text": format!(
                "command-code stream restarted (attempt {}/{}), discarded partial output\n",
                event.get("attempt").and_then(Value::as_u64).map(|v| v.to_string()).unwrap_or_default(),
                event.get("maxAttempts").and_then(Value::as_u64).map(|v| v.to_string()).unwrap_or_default()
            )
        })],
        _ => vec![],
    }
}

fn exit_code_hint(code: Option<i32>) -> String {
    match code {
        Some(1) => "Command Code 运行失败（exit 1）".to_string(),
        Some(3) => "Command Code 未登录（exit 3），请先在终端运行 `command-code login`".to_string(),
        Some(4) => "Command Code 权限不足（exit 4）：当前权限模式阻止了该操作".to_string(),
        Some(5) => "Command Code 触发限流（exit 5）".to_string(),
        Some(6) => "Command Code 网络错误（exit 6）".to_string(),
        Some(7) => "Command Code 服务端错误（exit 7）".to_string(),
        Some(8) => "Command Code 达到最大轮次上限（exit 8）".to_string(),
        Some(9) => "Command Code 未产生响应（exit 9）".to_string(),
        Some(10) => "Command Code 账户余额不足（exit 10）".to_string(),
        Some(130) => "Command Code 被中断（exit 130）".to_string(),
        Some(c) => format!("Command Code 异常退出（exit {c}）"),
        None => "Command Code 进程被信号终止或未能启动".to_string(),
    }
}

// ---------------------------------------------------------------- the run loop

/// Builds the CLI argument list for one headless run. The prompt itself is
/// written to stdin by the caller (never passed as an argument).
fn build_args(request: &Value, instance: &Value, resume: Option<String>) -> Vec<String> {
    let mut args = base_args(instance);
    if instance.pointer("/providerOptions/runtimeConnectionId").is_some() { args.push("--local-only".into()); }
    args.extend(["-p".to_string(), "--output-format".to_string(), "json".to_string()]);
    let permission_mode = request.get("permissionMode").and_then(Value::as_str).unwrap_or("standard");
    match permission_mode {
        "yolo" | "auto" => args.push("--yolo".to_string()),
        "auto-accept" => args.push("--auto-accept".to_string()),
        "dont-ask" => args.extend(["--permission-mode".to_string(), "dont-ask".to_string()]),
        "plan" | "read-only" => args.push("--plan".to_string()),
        // "standard": Command Code's headless default (reads allowed, writes blocked).
        _ => {}
    }
    if let Some(model) = request.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()) {
        args.extend(["--model".to_string(), if instance.pointer("/providerOptions/runtimeConnectionId").is_some() { format!("nautilo/{model}") } else { model.to_string() }]);
    }
    if let Some(effort) = request
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .filter(|e| ["low", "medium", "high", "xhigh", "max"].contains(e))
    {
        args.extend(["--effort".to_string(), effort.to_string()]);
    }
    if let Some(session_id) = resume.filter(|s| !s.is_empty()) {
        args.extend(["--resume".to_string(), session_id]);
    }
    args
}

fn environment(request: &Value) -> HashMap<String, String> {
    let mut env = env_of(request);
    if request
        .pointer("/instance/providerOptions/runtimeConnectionId")
        .is_none()
    {
        for (key, value) in std::env::vars() {
            env.entry(key).or_insert(value);
        }
    }
    env
}

fn working_directory(request: &Value) -> Option<String> {
    str_of(request, "cwd").filter(|cwd| !cwd.is_empty())
}

fn output_limit(request: &Value) -> usize {
    usize::try_from(
        request["maxOutputBytes"]
            .as_u64()
            .unwrap_or(DEFAULT_MAX_OUTPUT_BYTES),
    )
    .unwrap_or(usize::MAX)
}

async fn run_commandcode(
    request: &Value,
    resume: Option<String>,
    sender: &mpsc::UnboundedSender<Value>,
    stop: &mut watch::Receiver<Stop>,
    started_at: Instant,
) -> anyhow::Result<Option<i32>> {
    if *stop.borrow() != Stop::Running || sender.is_closed() {
        return Ok(Some(130));
    }
    let instance = &request["instance"];
    let prompt = agenthub_plugin_sdk::images::prompt_with_image_files(request)?;
    if prompt.trim().is_empty() {
        anyhow::bail!("Command Code 需要非空的 prompt（无头模式通过 stdin 传入）");
    }
    let env = agenthub_plugin_sdk::connection::prepare_request(request, environment(request))?;
    let timeout_ms = request["timeoutMs"]
        .as_u64()
        .map(|total| total.saturating_sub(started_at.elapsed().as_millis() as u64));
    if timeout_ms == Some(0) {
        return Err(acp::Limit("timeout").into());
    }

    let started = process::start(&ProcessRequest {
        command: executable_of(instance),
        args: build_args(request, instance, resume),
        cwd: working_directory(request),
        env: Some(env),
        timeout_ms,
        idle_timeout_ms: request.get("idleTimeoutMs").and_then(Value::as_u64),
        max_output_bytes: Some(output_limit(request)),
        ..Default::default()
    })?;
    let handle = started.handle.clone();
    let mut process = ResidentProcess::new(started);

    // Prompt via stdin, then close it: command-code reads the piped prompt
    // until EOF and starts the run.
    handle.write(&prompt);
    handle.end_stdin();

    runtime_ready(sender, "ndjson", false, handle.pid, "headless", started_at);
    let _ = sender.send(json!({ "kind": "status", "phase": "turn_started" }));

    let mut state = CcParseState::default();
    let mut result_subtype: Option<String> = None;
    let mut result_error = String::new();
    let mut final_text = String::new();
    let mut result_usage = Value::Null;

    let events = &mut process.process.as_mut().unwrap().events;
    let mut buffer = String::new();
    loop {
        let event = tokio::select! {
            biased;
            _ = stopped(stop) => {
                handle.cancel().await;
                return Ok(Some(130));
            }
            _ = sender.closed() => return Ok(Some(130)),
            event = events.recv() => event,
        };
        let Some(event) = event else { break };
        if let ProcessEvent::Stdout(text) = &event {
            buffer.push_str(text);
            if buffer.len() > MAX_LINE_BYTES {
                anyhow::bail!("command-code JSON line exceeded {MAX_LINE_BYTES} bytes");
            }
        }
        let exiting = matches!(&event, ProcessEvent::Exit { .. });
        if matches!(&event, ProcessEvent::Stdout(_)) || exiting {
            let lines = take_json_lines(&mut buffer, exiting);
            for line in lines {
                let line = line.trim_end_matches('\r');
                if line.trim().is_empty() {
                    continue;
                }
                let value: Value = match serde_json::from_str(line) {
                    Ok(value) => value,
                    Err(_) => {
                        let _ = sender.send(
                            json!({ "kind": "raw", "stream": "stderr", "text": format!("command-code 输出无法解析: {line}\n") }),
                        );
                        continue;
                    }
                };
                match value.get("type").and_then(Value::as_str).unwrap_or("") {
                    "event" => {
                        let inner = value.get("event").cloned().unwrap_or(Value::Null);
                        for translated in translate_agent_event(&inner, &mut state) {
                            if sender.send(translated).is_err() {
                                return Ok(Some(130));
                            }
                        }
                    }
                    "result" => {
                        state.settled = true;
                        result_subtype = str_of(&value, "subtype");
                        result_error = value.get("error").map(error_text_of).unwrap_or_default();
                        final_text = str_of(&value, "finalText").unwrap_or_default();
                        result_usage = value.get("usage").cloned().unwrap_or(Value::Null);
                        if !state.session_emitted {
                            if let Some(session_id) =
                                str_of(&value, "sessionId").filter(|s| !s.is_empty())
                            {
                                state.session_emitted = true;
                                let _ = sender.send(json!({ "kind": "session", "providerSessionId": session_id, "raw": value }));
                            }
                        }
                    }
                    _ => {
                        let _ = sender.send(json!({ "kind": "raw", "stream": "stdout", "text": format!("{line}\n") }));
                    }
                }
            }
        }
        match event {
            ProcessEvent::Stdout(_) => {}
            ProcessEvent::Stderr(text) => {
                let _ = sender.send(json!({ "kind": "raw", "stream": "stderr", "text": text }));
            }
            ProcessEvent::Error(message) => {
                let _ = sender.send(json!({ "kind": "error", "message": message }));
                state.error_reported = true;
            }
            ProcessEvent::Timeout { reason } => {
                let _ = sender.send(json!({ "kind": "timeout", "reason": reason }));
            }
            ProcessEvent::Exit { exit_code, .. } => {
                let success = state.settled
                    && exit_code == Some(0)
                    && !state.model_error
                    && result_subtype.as_deref() != Some("error")
                    && result_subtype.as_deref() != Some("max_turns");
                // If nothing streamed as deltas, surface the final answer text.
                if success && !state.streamed_text && !final_text.is_empty() {
                    let _ = sender.send(json!({
                        "kind": "message",
                        "phase": "completed",
                        "messageId": state.message_id(),
                        "text": final_text
                    }));
                }
                if result_usage.is_object() {
                    let _ = sender.send(usage_event(&result_usage, &result_usage, "turn"));
                }
                if !success && !state.error_reported {
                    let message = if result_subtype.as_deref() == Some("max_turns") {
                        "Command Code 达到最大轮次上限（--max-turns）".to_string()
                    } else if !result_error.is_empty() {
                        result_error.clone()
                    } else {
                        exit_code_hint(exit_code)
                    };
                    let _ = sender.send(json!({ "kind": "error", "message": message }));
                }
                let _ = sender.send(json!({
                    "kind": "status",
                    "phase": if success { "turn_completed" } else { "turn_failed" }
                }));
                return Ok(exit_code);
            }
        }
    }
    anyhow::bail!("Command Code exited without a terminal process event")
}

// ---------------------------------------------------------------- the plugin

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    Running,
    Cancel,
    Release,
}

async fn stopped(stop: &mut watch::Receiver<Stop>) -> Stop {
    stop.wait_for(|state| *state != Stop::Running)
        .await
        .map(|state| *state)
        .unwrap_or(Stop::Release)
}

struct ActiveRun {
    session: Option<String>,
    stop: watch::Sender<Stop>,
    done: watch::Receiver<()>,
}

#[derive(Default)]
struct Runs {
    closing: bool,
    active: HashMap<String, ActiveRun>,
    retiring: HashMap<String, watch::Receiver<()>>,
}

#[derive(Clone, Default)]
struct CommandCodePlugin {
    runs: Arc<Mutex<Runs>>,
    pool: SessionPool<acp::Worker>,
    daemon: Arc<OnceLock<Arc<dyn DaemonChannel>>>,
    acp_support: Arc<Mutex<HashMap<acp::Executable, bool>>>,
}

impl CommandCodePlugin {
    fn new() -> Self {
        Self::default()
    }

    async fn supports_acp(&self, request: &Value) -> bool {
        let env = environment(request);
        let cwd = working_directory(request);
        let command = executable_of(&request["instance"]);
        let key = acp::Executable::new(&command, cwd.as_deref(), &env);
        if let Some(supported) = self.acp_support.lock().unwrap().get(&key).copied() {
            return supported;
        }
        // Help is safe on older CLIs that would treat the unknown `acp`
        // subcommand as a model prompt.
        let (help, code) = capture_in(&command, vec!["--help".into()], env, cwd).await;
        let supported = code == Some(0) && acp::has_subcommand(&help);
        if code == Some(0) {
            self.acp_support.lock().unwrap().insert(key, supported);
        }
        supported
    }

    async fn run(
        &self,
        run: &str,
        request: &Value,
        resume: Option<String>,
        sender: &mpsc::UnboundedSender<Value>,
        stop: &mut watch::Receiver<Stop>,
    ) -> anyhow::Result<Option<i32>> {
        let started = Instant::now();
        let session = session_key(request);
        let previous = session.as_deref().and_then(|key| self.pool.take(key));
        let Some(session) = session.filter(|_| acp::eligible(request)) else {
            if let Some((_, native)) = previous {
                native.close().await;
            }
            return run_commandcode(request, resume, sender, stop, started).await;
        };
        let identity = acp::identity(request);
        let mut reason = if resume.is_some() {
            "native_resume"
        } else {
            "first_use"
        };
        let mut worker = match previous {
            Some((config, native))
                if config == identity && native.can_resume(resume.as_deref()) =>
            {
                reason = "resident";
                Some(native)
            }
            Some((config, native)) => {
                reason = if config == identity {
                    "native_session_changed_or_closed"
                } else {
                    "configuration_changed"
                };
                native.close().await;
                None
            }
            None => None,
        };
        let (total, idle) = acp::turn_limits(request);
        let deadline = started + total;
        let reused = worker.is_some();
        if !reused {
            let setup = async {
                if !self.supports_acp(request).await {
                    return Ok(false);
                }
                worker = Some(acp::Worker::start(request, run, self.daemon.get().cloned()).await?);
                worker
                    .as_mut()
                    .unwrap()
                    .attach(request, resume.as_deref(), idle)
                    .await?;
                Ok::<_, anyhow::Error>(true)
            };
            let ready = tokio::select! {
                biased;
                _ = stopped(stop) => None,
                _ = sender.closed() => None,
                ready = tokio::time::timeout_at(deadline, setup) => Some(ready),
            };
            let failure = match ready {
                Some(Ok(Ok(true))) => None,
                Some(Ok(Ok(false))) => Some(Ok(())),
                Some(Ok(Err(error))) => Some(Err(error)),
                Some(Err(_)) => Some(Err(acp::Limit("timeout").into())),
                None => {
                    if let Some(worker) = worker {
                        worker.close().await;
                    }
                    return Ok(Some(130));
                }
            };
            if let Some(failure) = failure {
                if let Some(worker) = worker {
                    worker.close().await;
                }
                if let Err(error) = failure {
                    if error.is::<acp::Limit>() || acp::authentication_required(&error) {
                        return Err(error);
                    }
                    // Never fall back after submitting a prompt; repeating it
                    // could repeat side effects or lose the native context.
                    let _ = sender.send(json!({"kind":"status","phase":"acp_fallback"}));
                }
                return run_commandcode(request, resume, sender, stop, started).await;
            }
        }
        let mut worker = worker.unwrap();
        let result = worker
            .turn(acp::Turn {
                request,
                run,
                sender,
                stop,
                deadline,
                idle,
                reused,
                reason,
                started,
            })
            .await;
        let mut worker = Some(worker);
        if result.is_ok() && !sender.is_closed() {
            let mut runs = self.runs.lock().unwrap();
            if !runs.closing
                && *stop.borrow() != Stop::Release
                && worker.as_ref().unwrap().is_alive()
            {
                self.pool.put(session, identity, worker.take().unwrap());
                runs.active.remove(run);
            }
        }
        if let Some(worker) = worker {
            worker.close().await;
        }
        result.map(Some)
    }
}

fn session_key(request: &Value) -> Option<String> {
    str_of(request, "localSessionId").filter(|id| !id.is_empty())
}

fn runtime_ready(
    sender: &mpsc::UnboundedSender<Value>,
    transport: &str,
    reused: bool,
    pid: Option<u32>,
    reason: &str,
    started: Instant,
) {
    let _ = sender.send(json!({"kind":"status","phase":"runtime_ready","raw":{
        "providerId":"commandcode","transport":transport,"reused":reused,
        "pid":pid,"reason":reason,"attachMs":started.elapsed().as_millis(),
    }}));
}

#[async_trait::async_trait]
impl ProviderPlugin for CommandCodePlugin {
    async fn native_resources(
        &self,
        instance: &Value,
        cwd: &str,
        _session: &Value,
    ) -> anyhow::Result<Vec<Value>> {
        use agenthub_plugin_sdk::native_resources::{json_file, Resources};
        let mut resources = Resources::new(instance, cwd);
        let home = resources.home.join(".commandcode");
        if !cwd.is_empty() {
            resources.skills(&resources.cwd.join(".commandcode/skills"), &[]);
            resources.skills(&resources.cwd.join(".agents/skills"), &[]);
            let path = resources.cwd.join(".mcp.json");
            resources.mcp(&path, &json_file(&path)["mcpServers"], &[]);
        }
        resources.skills(&home.join("skills"), &[]);
        let path = home.join("mcp.json");
        resources.mcp(&path, &json_file(&path)["mcpServers"], &[]);
        Ok(resources.finish())
    }
    async fn read_session_history(
        &self,
        request: &Value,
        session: &str,
    ) -> anyhow::Result<Option<Value>> {
        history::read(request, session).await.map(Some)
    }
    fn native_terminal_supported(&self) -> bool {
        true
    }
    async fn terminal_plan(
        &self,
        request: &Value,
        resume: Option<String>,
    ) -> anyhow::Result<Value> {
        let mut args = build_args(request, &request["instance"], resume);
        if let Some(index) = args.iter().position(|arg| arg == "-p") {
            args.remove(index);
        }
        if let Some(index) = args.iter().position(|arg| arg == "--output-format") {
            args.drain(index..index + 2);
        }
        let env = agenthub_plugin_sdk::connection::prepare_request(request, env_of(request))?;
        Ok(json!({"command":executable_of(&request["instance"]),"args":args,"env":env}))
    }
    fn descriptor(&self) -> Value {
        descriptor()
    }

    fn capabilities(&self) -> Value {
        agenthub_plugin_sdk::capabilities::with_profile(
            json!({
                "structuredOutput": false,
                "textOutput": true,
                "interactiveStdin": false,
                "nativeHistory": true,
                "nativeResume": true,
                "pty": false
            }),
            native_experience::declarations(),
        )
    }

    fn set_daemon_channel(&self, channel: Arc<dyn DaemonChannel>) {
        let _ = self.daemon.set(channel);
    }

    async fn detect(&self, instance: &Value) -> Value {
        let executable = executable_of(instance);
        let base = base_args(instance);
        let mut version_args = base.clone();
        version_args.push("--version".to_string());
        let mut help_args = base.clone();
        help_args.push("--help".to_string());
        let ((version, version_code), (help, help_code)) = tokio::join!(
            capture(&executable, &version_args),
            capture(&executable, &help_args),
        );
        if version_code != Some(0) {
            return json!({
                "installed": false,
                "executable": executable,
                "error": if version.trim().is_empty() {
                    "未找到 command-code 可执行文件，请先安装：npm install -g command-code（命令名为 command-code / cmdc / cmd）".to_string()
                } else {
                    version.trim().to_string()
                }
            });
        }
        if base.is_empty() && help_code == Some(0) {
            let key = acp::Executable::new(&executable, None, &std::env::vars().collect());
            self.acp_support
                .lock()
                .unwrap()
                .insert(key, acp::has_subcommand(&help));
        }
        let compatible =
            help_code == Some(0) && help.contains("--print") && help.contains("--output-format");
        json!({
            "installed": true,
            "compatible": compatible,
            "executable": executable,
            "version": version.trim(),
            "help": help.chars().take(16_384).collect::<String>(),
            "error": if compatible {
                Value::Null
            } else {
                Value::String("检测到的 Command Code CLI 不支持无头 JSON 输出（缺少 --print 或 --output-format），请升级：npm update -g command-code".to_string())
            }
        })
    }

    async fn list_models(&self, instance: &Value, context: &Value) -> anyhow::Result<Value> {
        let executable = executable_of(instance);
        let mut args = base_args(instance);
        args.push("--list-models".to_string());
        let (text,code) = if context["env"].is_object(){capture_in(&executable,args,env_of(context),None).await}else{capture(&executable,&args).await};
        if code != Some(0) {
            anyhow::bail!(if text.trim().is_empty() {
                format!(
                    "command-code --list-models exited with {}",
                    code.map(|c| c.to_string())
                        .unwrap_or_else(|| "unknown".to_string())
                )
            } else {
                text.trim().to_string()
            });
        }
        Ok(parse_commandcode_models(&text))
    }

    async fn start(
        &self,
        run_id: &str,
        request: Value,
        resume: Option<String>,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<Value>> {
        let (sender, receiver) = mpsc::unbounded_channel::<Value>();
        let (control, mut stop) = watch::channel(Stop::Running);
        let (completion, done) = watch::channel(());
        let session = session_key(&request);
        {
            let mut runs = self.runs.lock().unwrap();
            anyhow::ensure!(!runs.closing, "Command Code plugin is closing");
            anyhow::ensure!(
                session
                    .as_ref()
                    .is_none_or(|id| !runs.retiring.contains_key(id)),
                "Command Code session is closing"
            );
            anyhow::ensure!(
                !runs.active.contains_key(run_id)
                    && !runs
                        .active
                        .values()
                        .any(|active| session.is_some() && active.session == session),
                "Command Code session already has an active turn"
            );
            runs.active.insert(
                run_id.into(),
                ActiveRun {
                    session,
                    stop: control,
                    done,
                },
            );
        }
        let plugin = self.clone();
        let run_id = run_id.to_string();
        tokio::spawn(async move {
            let result = plugin
                .run(&run_id, &request, resume, &sender, &mut stop)
                .await;
            plugin.runs.lock().unwrap().active.remove(&run_id);
            let exit = match result {
                Ok(code) => code,
                Err(error) => {
                    if let Some(limit) = error.downcast_ref::<acp::Limit>() {
                        let _ = sender.send(json!({"kind":"timeout","reason":limit.0}));
                    }
                    let _ = sender.send(json!({"kind":"error","message":error.to_string()}));
                    let _ = sender.send(json!({"kind":"status","phase":"turn_failed"}));
                    Some(1)
                }
            };
            let _ = sender.send(json!({"kind":"exit","exitCode":exit}));
            drop(completion);
        });
        Ok(receiver)
    }

    async fn cancel(&self, run_id: &str) {
        if let Some(active) = self.runs.lock().unwrap().active.get(run_id) {
            active.stop.send_if_modified(|state| {
                if *state != Stop::Running {
                    return false;
                }
                *state = Stop::Cancel;
                true
            });
        }
    }

    async fn release_session(&self, request: &Value) -> anyhow::Result<()> {
        let Some(key) = session_key(request) else {
            return Ok(());
        };
        let mut released = {
            let mut runs = self.runs.lock().unwrap();
            if let Some(released) = runs.retiring.get(&key) {
                released.clone()
            } else {
                let worker = self.pool.retire(&key);
                let active = runs
                    .active
                    .values()
                    .find(|active| active.session.as_deref() == Some(&key))
                    .map(|active| {
                        active.stop.send_replace(Stop::Release);
                        active.done.clone()
                    });
                let (done, released) = watch::channel(());
                runs.retiring.insert(key.clone(), released.clone());
                let runs = self.runs.clone();
                tokio::spawn(async move {
                    if let Some(worker) = worker {
                        worker.close().await;
                    }
                    if let Some(mut active) = active {
                        let _ = active.changed().await;
                    }
                    runs.lock().unwrap().retiring.remove(&key);
                    drop(done);
                });
                released
            }
        };
        let _ = released.changed().await;
        Ok(())
    }

    async fn dispose(&self) {
        let (workers, active) = {
            let mut runs = self.runs.lock().unwrap();
            runs.closing = true;
            let active = runs
                .active
                .values()
                .map(|active| {
                    active.stop.send_replace(Stop::Release);
                    active.done.clone()
                })
                .chain(runs.retiring.values().cloned())
                .collect::<Vec<_>>();
            (self.pool.drain(), active)
        };
        let mut closing = tokio::task::JoinSet::new();
        for worker in workers {
            closing.spawn(worker.close());
        }
        for mut active in active {
            let _ = active.changed().await;
        }
        while closing.join_next().await.is_some() {}
    }
}

#[tokio::main]
async fn main() {
    agenthub_plugin_sdk::serve(CommandCodePlugin::new()).await;
}
#[cfg(test)]
mod acp_tests;

#[cfg(test)]
mod audit_tests {
    use super::*;
    #[test]
    fn final_result_without_a_newline_is_not_lost() {
        let mut buffer = "{\"type\":\"event\"}\n{\"type\":\"res".to_string();
        assert_eq!(take_json_lines(&mut buffer, false), vec!["{\"type\":\"event\"}"]);
        buffer.push_str("ult\",\"subtype\":\"success\",\"finalText\":\"done\"}");
        assert!(take_json_lines(&mut buffer, false).is_empty());
        let frames = take_json_lines(&mut buffer, true);
        let result: Value = serde_json::from_str(&frames[0]).unwrap();
        assert_eq!(result["finalText"], "done");
        assert!(take_json_lines(&mut buffer, true).is_empty());
    }
    #[test]
    fn native_catalog_v189_uses_columns_and_not_headings_or_descriptions_as_ids() {
        let c=parse_commandcode_models("Available models  ·  3 models\n\nOpen Source\nOneWordGroup\ndemo/deep-1     long context with two words\ndemo/deep-2     with vision (default)\nalt/fast  fast\nalt/fast  duplicate\nDocs:  https://example.invalid/\nDecision models (headless only)\nfixture/decision  headless only\n");
        assert_eq!(c["source"],"provider_cli");assert_eq!(c["defaultModel"],"demo/deep-2");assert_eq!(c["models"].as_array().unwrap().len(),3);assert!(c["warning"].is_null());
        assert_eq!(c["models"][0]["description"],"long context with two words");
        assert_eq!(parse_commandcode_models("Available models · 12 models\nOpen Source")["source"],"unavailable");
        assert_eq!(parse_commandcode_models("old-one\nold-two")["models"].as_array().unwrap().len(),2);
    }
    #[test]
    fn request_usage_and_turn_usage_do_not_overwrite_each_other() {
        let native = json!({"inputTokens":10,"outputTokens":7,"cacheReadTokens":20,"cacheWriteTokens":5});
        let request = usage_event(&native, &Value::Null, "context");
        let turn = usage_event(&native, &Value::Null, "turn");
        assert_eq!(request["cacheCreationInputTokens"], 5);
        assert_eq!(request["contextUsed"], 35);
        assert_eq!(request["usageScope"], "context");
        assert_eq!(turn["usageScope"], "turn");
        assert!(turn["contextUsed"].is_null());
        assert_eq!(turn["inputTokensIncludesCache"], false);
    }
}
