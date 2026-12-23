//! Faithful Rust port of Nautilo's legacy session timeline data model:
//! - lib/orchestration-runtime.ts (`timelineBlockEvent`, `runtimePayload`)
//! - lib/session-timeline.ts (`timelineEntries`)
//! - lib/tool-display.ts (`toolActivityKind`, `toolActivityLabel`, `toolInputFileDiff`, `formatToolClusterSummary`)
//! - lib/process-display.ts (`reasoningPreview`, `toolOutput`, `codeCallDescription`, `toolCallTree`)
//! - lib/browser-display.ts (`isBrowserTool`, `browserActivity`, `browserStepLabel`)
//! - lib/line-diff.ts (`diffLines`) & lib/provider-diff.ts (`parseProviderDiff`)
//! - lib/session-error-presentation.ts (`sessionErrorPresentation`, `stripAnsi`)
//! - lib/file-references.ts (`parseFileReference`, `normalizeMarkdownLocalLinks`)

use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

pub fn str_at<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Projected Event Model (mirrors renderer/src/lib/types.ts TimelinePayload)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    User,
    Agent,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
}

impl ToolStatus {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "running" => Some(Self::Running),
            "done" | "completed" => Some(Self::Done),
            "failed" | "error" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AttachmentItem {
    pub id: String,
    pub name: String,
    pub is_image: bool,
    pub path: Option<String>,
    pub mime_type: Option<String>,
    pub unavailable: bool,
}

#[derive(Clone, Debug)]
pub struct ToolFileDiff {
    pub operation: Option<String>,
    pub path: Option<String>,
    pub before: String,
    pub after: String,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct ChangedFile {
    pub path: String,
    pub change_type: String, // "added" | "modified" | "deleted"
    pub additions: usize,
    pub deletions: usize,
    pub diff: Option<String>,
    pub comparison_unavailable: bool,
}

#[derive(Clone, Debug)]
pub struct CodeCall {
    pub call_id: String,
    pub parent_call_id: Option<String>,
    pub name: String,
    pub status: ToolStatus,
    pub input: Option<Value>,
    pub output: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CodeExecution {
    pub description: Option<String>,
    pub calls: Vec<CodeCall>,
}

#[derive(Clone, Debug)]
pub struct SubagentMeta {
    pub status: Option<ToolStatus>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub task: Option<String>,
    pub background: bool,
    pub activity_count: usize,
}

#[derive(Clone, Debug)]
pub struct ProjectedEvent {
    pub id: String,
    pub seq: u64,
    pub run_id: Option<String>,
    pub timestamp: String,
    pub background: bool,
    pub block_kind: String,
    pub data: EventData,
}

#[derive(Clone, Debug)]
pub enum EventData {
    Message {
        sender: Sender,
        follow_up: Option<String>,
        author_name: Option<String>,
        text: String,
        streaming: bool,
        message_id: Option<String>,
        edited_at: Option<String>,
        attachments: Vec<AttachmentItem>,
        references: Vec<String>,
    },
    ToolUnconfirmed {
        tool_name: String,
        state: String, // "stopped" | "unknown"
        input: Option<String>,
        output: Option<String>,
    },
    NativePlan {
        entries: Vec<(String, String)>, // (title, "done" | "in_progress" | "pending")
    },
    Reasoning {
        text: String,
        streaming: bool,
    },
    ToolActivity {
        tool_name: String,
        status: ToolStatus,
        input: Option<String>,
        output: Option<String>,
        file_diff: Option<ToolFileDiff>,
        code_execution: Option<CodeExecution>,
        subagent: Option<SubagentMeta>,
    },
    Command {
        command: String,
        cwd: Option<String>,
        status: ToolStatus,
        exit_code: Option<i64>,
        output: String,
        attempts: u32,
    },
    FileChange {
        files: Vec<ChangedFile>,
    },
    Interaction {
        request: Value,
        status: String,
    },
    Approval {
        approval_id: String,
        title: String,
        description: String,
        kind: String, // "command" | "delegate" | "merge"
        status: String,
        decision_scope: Option<String>,
        available_scopes: Vec<String>,
        run_scope: String, // "session" | "run"
    },
    WorkflowPlan {
        plan: Value,
        status: Option<String>,
    },
    TaskUpdate {
        task_id: String,
        title: String,
        objective: Option<String>,
        member_id: Option<String>,
        member_name: Option<String>,
        session_id: Option<String>,
        status: String,
        dispatch_tool: Option<String>,
        dispatch_input: Option<String>,
        dispatch_output: Option<String>,
    },
    Artifact {
        artifact_type: String,
        name: String,
        mime_type: Option<String>,
        content: Option<String>,
        path: Option<String>,
    },
    Verification {
        command: String,
        status: String, // "running" | "passed" | "failed"
        duration_ms: Option<u64>,
        log: String,
    },
    GitMerge {
        status: String, // "running" | "completed" | "conflict"
        source_branch: String,
        target_branch: String,
        commit: Option<String>,
        paths: Vec<String>,
    },
    PlannerDecision {
        mode: String,
        rationale: String,
    },
    RecoveryDecision {
        action: String,
        rationale: String,
    },
    ProviderUi {
        method: String,
        text: String,
        url: Option<String>,
    },
    Activity {
        phase: String,
        detail: Option<String>,
    },
    Error {
        code: String,
        message: String,
        retryable: bool,
        connection_id: Option<String>,
    },
    RunStatus {
        status: String,
        reason: Option<String>,
    },
    ApprovalResolved {
        decision: String,
    },
    CheckpointReverted {
        restored_count: usize,
        removed_count: usize,
        warning: bool,
    },
    Handoff {
        from_name: String,
        to_name: String,
        summary: String,
        session_id: Option<String>,
    },
}

// ---------------------------------------------------------------------------
// Block -> ProjectedEvent (exact mirror of timelineBlockEvent + runtimePayload)
// ---------------------------------------------------------------------------

fn opt_str(v: &Value, k: &str) -> Option<String> {
    v[k].as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn opt_raw_str(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().map(ToOwned::to_owned)
}

fn parse_file_diff_value(v: &Value) -> Option<ToolFileDiff> {
    if !v.is_object() {
        return None;
    }
    let before = v["before"].as_str()?.to_owned();
    let after = v["after"].as_str()?.to_owned();
    Some(ToolFileDiff {
        operation: opt_str(v, "operation"),
        path: opt_str(v, "path"),
        before,
        after,
        truncated: v["truncated"] == true,
    })
}

fn parse_code_execution(v: &Value) -> Option<CodeExecution> {
    if !v.is_object() {
        return None;
    }
    let calls = items(&v["calls"])
        .iter()
        .filter_map(|c| {
            let call_id = opt_str(c, "callId")?;
            let name = opt_str(c, "name").unwrap_or_else(|| "tool".into());
            let status = ToolStatus::from_str(str_at(c, "status")).unwrap_or(ToolStatus::Running);
            let input = c.get("input").filter(|v| !v.is_null()).cloned();
            let output = c["output"]
                .as_str()
                .map(ToOwned::to_owned)
                .or_else(|| (!c["output"].is_null()).then(|| c["output"].to_string()));
            Some(CodeCall {
                call_id,
                parent_call_id: opt_str(c, "parentCallId"),
                name,
                status,
                input,
                output,
            })
        })
        .collect();
    Some(CodeExecution {
        description: opt_str(v, "description"),
        calls,
    })
}

fn parse_subagent_meta(v: &Value) -> Option<SubagentMeta> {
    if !v.is_object() {
        return None;
    }
    Some(SubagentMeta {
        status: ToolStatus::from_str(str_at(v, "status")),
        agent_type: opt_str(v, "agentType"),
        model: opt_str(v, "model"),
        task: opt_str(v, "task"),
        background: v["background"] == true,
        activity_count: items(&v["activities"]).len(),
    })
}

fn merge_payload(orig: &Value, next: &Value) -> Value {
    let mut map = orig.as_object().cloned().unwrap_or_default();
    if let Some(next_map) = next.as_object() {
        for (k, v) in next_map {
            if !v.is_null() {
                map.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(map)
}

pub fn project_block(block: &Value) -> Option<ProjectedEvent> {
    let id = str_at(block, "blockId").to_owned();
    if id.is_empty() {
        return None;
    }
    let seq = block["seq"].as_u64().unwrap_or(0);
    let run_id = opt_str(block, "runId");
    let kind = str_at(block, "kind");
    let sealed = block["sealed"] == true;
    let status = str_at(block, "status");
    let content = &block["content"];
    let result = &block["result"];
    let timestamp = content["createdAt"]
        .as_str()
        .or_else(|| content["timestamp"].as_str())
        .or_else(|| result["timestamp"].as_str())
        .or_else(|| block["timestamp"].as_str())
        .or_else(|| block["createdAt"].as_str())
        .unwrap_or("")
        .to_owned();
    let background = kind == "late_result";

    let data = if matches!(kind, "user_prompt" | "user_append" | "legacy") {
        let sender = if kind == "legacy" {
            match str_at(content, "sender") {
                "user" | "human" => Sender::User,
                "system" => Sender::System,
                _ => Sender::Agent,
            }
        } else {
            Sender::User
        };
        let mut attachments = Vec::new();
        for att in items(&content["attachments"]) {
            let att_kind = str_at(att, "kind");
            let mime = opt_str(att, "mimeType");
            let path = opt_str(att, "path");
            let is_image = att_kind == "image"
                || mime.as_deref().is_some_and(|m| m.starts_with("image/"))
                || path.as_deref().is_some_and(is_image_path);
            attachments.push(AttachmentItem {
                id: opt_str(att, "id").unwrap_or_else(|| str_at(att, "name").to_owned()),
                name: opt_str(att, "name")
                    .or_else(|| path.as_deref().map(path_basename).map(ToOwned::to_owned))
                    .unwrap_or_else(|| "file".into()),
                is_image,
                path,
                mime_type: mime,
                unavailable: att["unavailable"] == true,
            });
        }
        for nf in items(&content["nativeFiles"]) {
            attachments.push(AttachmentItem {
                id: opt_str(nf, "id").unwrap_or_else(|| str_at(nf, "name").to_owned()),
                name: opt_str(nf, "name").unwrap_or_else(|| "file".into()),
                is_image: false,
                path: None,
                mime_type: None,
                unavailable: true,
            });
        }
        let mut references = Vec::new();
        if let Some(wf) = content["workflowRef"]["name"].as_str().filter(|s| !s.is_empty()) {
            references.push(format!("@{wf}"));
        }
        for r in items(&content["references"]) {
            if let Some(name) = r["name"].as_str().or_else(|| r["label"].as_str()) {
                if !name.trim().is_empty() {
                    references.push(format!("@{name}"));
                }
            }
        }
        let text = content["text"].as_str().unwrap_or("").to_owned();
        let delivery = result["delivery"]
            .as_str()
            .or_else(|| content["nativeSteer"].as_str());
        let follow_up = if content["nativeQueue"] == "stopped" {
            Some("queue_stopped".to_owned())
        } else if kind != "user_append" {
            None
        } else if matches!(
            delivery,
            Some("pending" | "accepted" | "unconfirmed" | "not_sent")
        ) {
            delivery.map(ToOwned::to_owned)
        } else {
            Some("historical".to_owned())
        };
        EventData::Message {
            sender,
            follow_up,
            author_name: opt_str(content, "authorName"),
            text,
            streaming: !sealed,
            message_id: opt_str(content, "id"),
            edited_at: opt_str(content, "editedAt"),
            attachments,
            references,
        }
    } else if kind == "interaction" {
        let req_src = if result["payload"]["interaction"].is_object() {
            &result["payload"]["interaction"]
        } else {
            &content["payload"]["interaction"]
        };
        if !req_src.is_object() {
            return None;
        }
        let mut req = req_src.clone();
        let effective_status = if !status.is_empty() {
            status.to_owned()
        } else {
            opt_str(&req, "status").unwrap_or_else(|| "pending".into())
        };
        if req["status"].is_null() {
            req["status"] = Value::String(effective_status.clone());
        }
        EventData::Interaction {
            request: req,
            status: effective_status,
        }
    } else if content["text"].is_string() && content["type"].is_null() {
        let text = content["text"].as_str().unwrap_or("").to_owned();
        if kind == "thinking" || content["sourceKind"] == "thinking" {
            EventData::Reasoning {
                text,
                streaming: !sealed,
            }
        } else {
            EventData::Message {
                sender: Sender::Agent,
                follow_up: None,
                author_name: None,
                text,
                streaming: !sealed,
                message_id: None,
                edited_at: None,
                attachments: vec![],
                references: vec![],
            }
        }
    } else if let Some(raw_type) = content["type"].as_str().or_else(|| {
        if matches!(kind, "tool_call" | "late_result") {
            let p = &content["payload"];
            if p["command"].is_string() {
                Some(if sealed { "command.finished" } else { "command.started" })
            } else if p["toolName"].is_string() {
                Some(if sealed { "tool.completed" } else { "tool.called" })
            } else {
                None
            }
        } else {
            None
        }
    }) {
        let ev_type = if kind == "tool_call"
            || (kind == "late_result"
                && raw_type.starts_with("tool.")
                && result["type"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("tool.")))
        {
            result["type"].as_str().unwrap_or(raw_type)
        } else {
            raw_type
        };
        let payload = match (&content["payload"], &result["payload"]) {
            (start @ Value::Object(_), end) if !end.is_object() => Cow::Borrowed(start),
            (start, end) => Cow::Owned(merge_payload(start, end)),
        };
        match ev_type {
            "agent.message"
            | "agent.message_delta"
            | "agent.thinking_delta"
            | "agent.thinking_summary"
            | "usage.updated"
            | "provider.commands_updated"
            | "provider.runtime_closed" => return None,
            "workflow.plan" => {
                let plan = if result["payload"]["plan"].is_object() {
                    result["payload"]["plan"].clone()
                } else {
                    payload["plan"].clone()
                };
                EventData::WorkflowPlan {
                    plan,
                    status: (!status.is_empty()).then(|| status.to_owned()),
                }
            }
            "run.started" => EventData::Activity {
                phase: "starting".into(),
                detail: None,
            },
            "provider.plan_updated" => {
                let entries = items(&payload["entries"])
                    .iter()
                    .filter_map(|e| {
                        let title = e["title"].as_str()?.trim();
                        if title.is_empty() {
                            return None;
                        }
                        let st = match str_at(e, "status").to_ascii_lowercase().as_str() {
                            "done" | "completed" | "complete" | "finished" => "done",
                            "in_progress" | "in-progress" | "running" | "active" => "in_progress",
                            _ => "pending",
                        };
                        Some((title.to_owned(), st.to_owned()))
                    })
                    .collect();
                EventData::NativePlan { entries }
            }
            "run.completed" => EventData::Activity {
                phase: "completed".into(),
                detail: opt_str(&payload, "summary"),
            },
            "run.cancelled" => EventData::Activity {
                phase: "stopped".into(),
                detail: None,
            },
            "agent.status" => match str_at(&payload, "phase") {
                "provider_queued" => EventData::Activity {
                    phase: "provider_queued".into(),
                    detail: None,
                },
                "provider_starting" => EventData::Activity {
                    phase: "starting".into(),
                    detail: None,
                },
                "turn_started" => EventData::Activity {
                    phase: "thinking".into(),
                    detail: None,
                },
                "turn_completed" => return None,
                _ => EventData::Activity {
                    phase: "completed".into(),
                    detail: Some("turn_failed".into()),
                },
            },
            "provider.extension_ui" => {
                let raw = &payload["raw"];
                let url = raw["url"]
                    .as_str()
                    .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                    .map(ToOwned::to_owned);
                let text = opt_str(&payload, "text")
                    .or_else(|| opt_str(raw, "instructions"))
                    .unwrap_or_default();
                EventData::ProviderUi {
                    method: str_at(&payload, "method").to_owned(),
                    text,
                    url,
                }
            }
            "provider.background_error" => EventData::Error {
                code: "BACKGROUND_RUNTIME_ERROR".into(),
                message: str_at(&payload, "message").to_owned(),
                retryable: true,
                connection_id: None,
            },
            "tool.started" | "tool.updated" | "tool.finished" => {
                let tool_name = opt_str(&payload, "toolName").unwrap_or_else(|| "tool".into());
                let derived = match ev_type {
                    "tool.finished" => {
                        if payload["success"] == false {
                            ToolStatus::Failed
                        } else {
                            ToolStatus::Done
                        }
                    }
                    _ => ToolStatus::Running,
                };
                let input = opt_raw_str(&payload, "inputSummary").or_else(|| {
                    payload.get("input").filter(|v| !v.is_null()).map(|v| {
                        v.as_str()
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    })
                });
                let output = opt_raw_str(&payload, "outputSummary").or_else(|| {
                    payload.get("output").filter(|v| !v.is_null()).map(|v| {
                        v.as_str()
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    })
                });
                if matches!(status, "stopped" | "unknown") {
                    EventData::ToolUnconfirmed {
                        tool_name,
                        state: status.to_owned(),
                        input,
                        output,
                    }
                } else {
                    let tool_status = ToolStatus::from_str(status).unwrap_or(derived);
                    EventData::ToolActivity {
                        tool_name,
                        status: tool_status,
                        input,
                        output,
                        file_diff: parse_file_diff_value(&payload["fileDiff"]),
                        code_execution: parse_code_execution(&payload["codeExecution"]),
                        subagent: parse_subagent_meta(&payload["subagent"]),
                    }
                }
            }
            "command.started" | "command.updated" | "command.finished" | "command.completed" => {
                let command = opt_str(&payload, "command").unwrap_or_else(|| "command".into());
                let exit_code = payload["exitCode"].as_i64();
                let derived = match ev_type {
                    "command.finished" | "command.completed" => {
                        if exit_code.unwrap_or(0) == 0 {
                            ToolStatus::Done
                        } else {
                            ToolStatus::Failed
                        }
                    }
                    _ => ToolStatus::Running,
                };
                let cmd_status = ToolStatus::from_str(status).unwrap_or(derived);
                EventData::Command {
                    command,
                    cwd: opt_str(&payload, "cwd"),
                    status: cmd_status,
                    exit_code,
                    output: opt_raw_str(&payload, "outputSummary")
                        .or_else(|| opt_raw_str(&payload, "output"))
                        .unwrap_or_default(),
                    attempts: payload["attempts"].as_u64().unwrap_or(1) as u32,
                }
            }
            "run.diff_updated" => {
                let files = parse_provider_diff(str_at(&payload, "diff"));
                if files.is_empty() {
                    return None;
                }
                EventData::FileChange { files }
            }
            "file.changed" => {
                let mut files = Vec::new();
                if let Some(arr) = payload["files"].as_array() {
                    for f in arr {
                        let path = str_at(f, "path").to_owned();
                        if path.is_empty() {
                            continue;
                        }
                        let ct = match str_at(f, "changeType") {
                            "added" => "added",
                            "deleted" => "deleted",
                            _ => "modified",
                        }
                        .to_owned();
                        let diff = opt_raw_str(f, "diff");
                        let (mut add, mut del) = (
                            f["additions"].as_u64().unwrap_or(0) as usize,
                            f["deletions"].as_u64().unwrap_or(0) as usize,
                        );
                        if add == 0 && del == 0 {
                            if let Some(d) = diff.as_deref() {
                                let (a, b) = diff_line_counts(d);
                                add = a;
                                del = b;
                            }
                        }
                        files.push(ChangedFile {
                            path,
                            change_type: ct,
                            additions: add,
                            deletions: del,
                            diff,
                            comparison_unavailable: f["comparisonUnavailable"] == true,
                        });
                    }
                } else {
                    let path = str_at(&payload, "path").to_owned();
                    if !path.is_empty() {
                        let ct = match str_at(&payload, "changeType") {
                            "added" => "added",
                            "deleted" => "deleted",
                            _ => "modified",
                        }
                        .to_owned();
                        let diff = opt_raw_str(&payload, "diff");
                        let (mut add, mut del) = (
                            payload["additions"].as_u64().unwrap_or(0) as usize,
                            payload["deletions"].as_u64().unwrap_or(0) as usize,
                        );
                        if add == 0 && del == 0 {
                            if let Some(d) = diff.as_deref() {
                                let (a, b) = diff_line_counts(d);
                                add = a;
                                del = b;
                            }
                        }
                        files.push(ChangedFile {
                            path,
                            change_type: ct,
                            additions: add,
                            deletions: del,
                            diff,
                            comparison_unavailable: payload["comparisonUnavailable"] == true,
                        });
                    }
                }
                if files.is_empty() {
                    return None;
                }
                EventData::FileChange { files }
            }
            "artifact.created" => {
                let art_kind = str_at(&payload, "kind");
                if art_kind == "diff" {
                    return None;
                }
                EventData::Artifact {
                    artifact_type: art_kind.to_owned(),
                    name: opt_str(&payload, "name").unwrap_or_else(|| "artifact".into()),
                    mime_type: opt_str(&payload, "mimeType"),
                    content: opt_raw_str(&payload, "content"),
                    path: opt_str(&payload, "path"),
                }
            }
            "session.checkpoint_reverted" => EventData::CheckpointReverted {
                restored_count: items(&payload["restored"]).len(),
                removed_count: items(&payload["removed"]).len(),
                warning: !payload["warning"].is_null() && payload["warning"] != false,
            },
            "planner.decision" => EventData::PlannerDecision {
                mode: opt_str(&payload, "mode").unwrap_or_else(|| "direct".into()),
                rationale: str_at(&payload, "rationale").to_owned(),
            },
            "recovery.decision" => EventData::RecoveryDecision {
                action: opt_str(&payload, "action").unwrap_or_else(|| "retry".into()),
                rationale: str_at(&payload, "rationale").to_owned(),
            },
            "task.updated" => {
                let task_id = opt_str(&payload, "taskId").unwrap_or_default();
                let dc = &payload["dispatchCall"];
                EventData::TaskUpdate {
                    title: opt_str(&payload, "title").unwrap_or_else(|| task_id.clone()),
                    task_id,
                    objective: opt_str(&payload, "objective"),
                    member_id: opt_str(&payload, "assignedMemberId")
                        .or_else(|| opt_str(&payload, "memberId")),
                    member_name: opt_str(&payload, "memberName"),
                    session_id: opt_str(&payload, "sessionId"),
                    status: opt_str(&payload, "status")
                        .or_else(|| (!status.is_empty()).then(|| status.to_owned()))
                        .unwrap_or_else(|| "queued".into()),
                    dispatch_tool: opt_str(dc, "toolName"),
                    dispatch_input: opt_raw_str(dc, "input"),
                    dispatch_output: opt_raw_str(dc, "output"),
                }
            }
            "handoff.created" => EventData::Handoff {
                from_name: opt_str(&payload, "fromMemberId").unwrap_or_default(),
                to_name: opt_str(&payload, "toMemberId").unwrap_or_default(),
                summary: str_at(&payload, "summary").to_owned(),
                session_id: opt_str(&payload, "targetSessionId"),
            },
            "approval.requested" => {
                let category = str_at(&payload, "category");
                let approval_kind = match category {
                    "delegate" => "delegate",
                    "merge" => "merge",
                    _ => "command",
                };
                let title = match approval_kind {
                    "delegate" => "主 Agent 请求委派",
                    "merge" => "请求合并到项目分支",
                    _ => "运行审批",
                };
                let effective_status = if matches!(status, "approved" | "rejected") {
                    status.to_owned()
                } else if let Some(d) = result["payload"]["decision"].as_str() {
                    d.to_owned()
                } else {
                    "pending".into()
                };
                let mut available_scopes = Vec::new();
                if approval_kind == "command" {
                    available_scopes.push("once".into());
                    available_scopes.push("run".into());
                    if !content["taskId"].is_null() {
                        available_scopes.push("task".into());
                    }
                    if !content["projectId"].is_null() {
                        available_scopes.push("project".into());
                    }
                    available_scopes.push("global".into());
                }
                EventData::Approval {
                    approval_id: opt_str(&payload, "approvalId").unwrap_or_else(|| id.clone()),
                    title: title.into(),
                    description: opt_str(&payload, "summary")
                        .or_else(|| opt_str(&payload, "operation"))
                        .unwrap_or_default(),
                    kind: approval_kind.into(),
                    status: effective_status,
                    decision_scope: opt_str(&result["payload"], "scope"),
                    available_scopes,
                    run_scope: if content["projectRunId"].is_string() {
                        "run".into()
                    } else {
                        "session".into()
                    },
                }
            }
            "approval.resolved" => EventData::ApprovalResolved {
                decision: opt_str(&payload, "decision").unwrap_or_else(|| "approved".into()),
            },
            "verification.started" => EventData::Verification {
                command: opt_str(&payload, "commandTemplateId").unwrap_or_default(),
                status: "running".into(),
                duration_ms: None,
                log: String::new(),
            },
            "verification.finished" => EventData::Verification {
                command: opt_str(&payload, "command")
                    .or_else(|| opt_str(&payload, "verificationId"))
                    .unwrap_or_default(),
                status: if payload["passed"] == true {
                    "passed".into()
                } else {
                    "failed".into()
                },
                duration_ms: payload["durationMs"].as_u64(),
                log: opt_raw_str(&payload, "output").unwrap_or_default(),
            },
            "git.merge_started" => EventData::GitMerge {
                status: "running".into(),
                source_branch: str_at(&payload, "sourceBranch").to_owned(),
                target_branch: str_at(&payload, "targetBranch").to_owned(),
                commit: None,
                paths: vec![],
            },
            "git.merge_finished" => EventData::GitMerge {
                status: "completed".into(),
                source_branch: str_at(&payload, "sourceBranch").to_owned(),
                target_branch: str_at(&payload, "targetBranch").to_owned(),
                commit: opt_str(&payload, "commit"),
                paths: vec![],
            },
            "git.conflict" => EventData::GitMerge {
                status: "conflict".into(),
                source_branch: str_at(&payload, "sourceBranch").to_owned(),
                target_branch: str_at(&payload, "targetBranch").to_owned(),
                commit: None,
                paths: items(&payload["paths"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect(),
            },
            "run.failed" => EventData::Error {
                code: opt_str(&payload, "code").unwrap_or_else(|| "RUN_FAILED".into()),
                message: str_at(&payload, "message").to_owned(),
                retryable: payload["retryable"] == true,
                connection_id: opt_str(&payload, "connectionId"),
            },
            "run.waiting" => EventData::RunStatus {
                status: if payload["reason"] == "approval" {
                    "waiting_approval".into()
                } else {
                    "running".into()
                },
                reason: opt_str(&payload, "reason"),
            },
            _ => return None,
        }
    } else {
        return None;
    };

    Some(ProjectedEvent {
        id,
        seq,
        run_id,
        timestamp,
        background,
        block_kind: kind.to_owned(),
        data,
    })
}

// ---------------------------------------------------------------------------
// Legacy timelineEntries() projection (renderer/src/lib/session-timeline.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TurnSummary {
    pub run_id: String,
    pub status: String,
    pub duration_ms: Option<u64>,
    pub final_block_id: Option<String>,
}

#[derive(Clone, Debug)]
pub enum TimelineEntry {
    Block {
        block_idx: usize,
        is_result: bool,
    },
    TaskGroup {
        block_indices: Vec<usize>,
    },
    Process {
        turn: TurnSummary,
        block_indices: Vec<usize>,
        live_tail: bool,
    },
    Summary {
        turn: TurnSummary,
        has_process: bool,
    },
}

fn turn_from_value(v: &Value) -> Option<TurnSummary> {
    let run_id = opt_str(v, "runId")?;
    Some(TurnSummary {
        run_id,
        status: opt_str(v, "status").unwrap_or_default(),
        duration_ms: v["durationMs"].as_u64(),
        final_block_id: opt_str(v, "finalBlockId"),
    })
}

/// Read-only projection for Antigravity sessions:
/// - Deduplicates `tool_call` / `late_result` tool receipts by `(runId, callId)` so late
///   updates enrich the anchor without undoing a definite `done`/`failed`/`tool.finished` receipt.
/// - Marks unfinished `running` tools on ended turns as `"stopped"` (cancelled) or `"unknown"`.
pub fn antigravity_tool_projection(
    blocks: &[Value],
    turns: &HashMap<String, Value>,
    projected: &mut Vec<Option<ProjectedEvent>>,
) {
    // Drop old output bodies and reuse the event slots across streaming updates.
    projected.clear();
    // Most blocks need no changes. Only copy an anchor when a later receipt
    // actually enriches it, or an ended turn changes its displayed status.
    let mut effective: Vec<Option<Cow<'_, Value>>> = Vec::with_capacity(blocks.len());
    let mut seen: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    let is_tool_type = |v: &Value| {
        matches!(
            v.as_str(),
            Some("tool.started" | "tool.updated" | "tool.finished")
        )
    };
    for block in blocks {
        let kind = str_at(block, "kind");
        let run_id = str_at(block, "runId");
        if run_id.is_empty()
            || !matches!(kind, "tool_call" | "late_result")
            || !is_tool_type(&block["content"]["type"])
        {
            effective.push(Some(Cow::Borrowed(block)));
            continue;
        }
        let initial = &block["content"]["payload"];
        let update = &block["result"]["payload"];
        let call_id = initial["callId"]
            .as_str()
            .or_else(|| update["callId"].as_str())
            .filter(|s| !s.is_empty());
        let Some(call_id) = call_id else {
            effective.push(Some(Cow::Borrowed(block)));
            continue;
        };
        let run_map = seen.entry(run_id).or_default();
        if let Some(&anchor_idx) = run_map.get(call_id) {
            if let Some(anchor) = effective[anchor_idx].as_mut() {
                let anchor = anchor.to_mut();
                let prev = if anchor["result"].is_object() {
                    anchor["result"].take()
                } else {
                    anchor["content"].clone()
                };
                let next = if block["result"].is_object() {
                    block["result"].clone()
                } else {
                    block["content"].clone()
                };
                let anchor_status = str_at(anchor, "status");
                let block_status = str_at(block, "status");
                let prior_end = prev["type"] == "tool.finished"
                    || matches!(anchor_status, "done" | "failed");
                let end = next["type"] == "tool.finished"
                    || matches!(block_status, "done" | "failed");
                let keep_prev = prior_end && !end;
                let old_payload = merge_payload(&anchor["content"]["payload"], &prev["payload"]);
                let new_payload = merge_payload(initial, update);
                let merged_payload = if keep_prev {
                    merge_payload(&new_payload, &old_payload)
                } else {
                    merge_payload(&old_payload, &new_payload)
                };
                if !keep_prev {
                    anchor["status"] = block["status"].clone();
                }
                let mut res = if keep_prev { prev } else { next };
                res["payload"] = merged_payload;
                anchor["result"] = res;
            }
            effective.push(None);
        } else {
            run_map.insert(call_id, effective.len());
            effective.push(Some(Cow::Borrowed(block)));
        }
    }
    for (run_id, calls) in seen {
        let Some(status) = turns
            .get(run_id)
            .and_then(|t| t["status"].as_str())
            .filter(|s| !s.is_empty() && *s != "running")
        else {
            continue;
        };
        for &idx in calls.values() {
            if let Some(block) = effective[idx].as_mut() {
                let eff_type = block["result"]["type"]
                    .as_str()
                    .or_else(|| block["content"]["type"].as_str());
                if str_at(block, "status") == "running" && eff_type != Some("tool.finished") {
                    block.to_mut()["status"] = Value::String(if status == "cancelled" {
                        "stopped".into()
                    } else {
                        "unknown".into()
                    });
                }
            }
        }
    }
    projected.extend(effective.into_iter().map(|b| b.as_deref().and_then(project_block)));
}

/// Projects Antigravity native ACP plan updates and `Run update_steps` tool calls onto the
/// floating Goals card and returns the block IDs that should be hidden from the chat stream.
pub fn antigravity_plan_projection(
    projected: &[Option<ProjectedEvent>],
) -> (HashSet<String>, Option<Vec<(String, String)>>) {
    let mut hidden: HashSet<String> = HashSet::new();
    let mut turn_native: HashMap<String, bool> = HashMap::new();
    let mut latest: Option<Vec<(String, String)>> = None;
    for ev in projected.iter().flatten() {
        let (is_native, snapshot) = match &ev.data {
            EventData::NativePlan { entries } => (true, Some(entries.clone())),
            EventData::ToolActivity {
                tool_name,
                status,
                input,
                ..
            } => {
                let lower = tool_name.trim().to_ascii_lowercase();
                let is_update_steps =
                    lower == "update_steps" || lower.strip_prefix("run ").is_some_and(|r| r.trim() == "update_steps");
                if !is_update_steps || *status == ToolStatus::Failed {
                    (false, None)
                } else {
                    let parsed = input
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<Value>(s).ok());
                    let steps = parsed
                        .as_ref()
                        .and_then(|v| v["steps"].as_array())
                        .and_then(|arr| {
                            let mut out = Vec::with_capacity(arr.len());
                            for item in arr {
                                let title = item["title"].as_str()?.trim();
                                if title.is_empty() {
                                    return None;
                                }
                                let st = match str_at(item, "status").to_ascii_lowercase().as_str() {
                                    "done" | "completed" | "complete" | "finished" => "done",
                                    "in_progress" | "in-progress" | "running" | "active" => {
                                        "in_progress"
                                    }
                                    _ => "pending",
                                };
                                out.push((title.to_owned(), st.to_owned()));
                            }
                            Some(out)
                        });
                    (false, steps)
                }
            }
            _ => (false, None),
        };
        let Some(snapshot) = snapshot else {
            continue;
        };
        let turn_key = ev.run_id.as_deref().unwrap_or("__session__").to_owned();
        hidden.insert(ev.id.clone());
        let had_native = *turn_native.get(&turn_key).unwrap_or(&false);
        if had_native && !is_native {
            continue;
        }
        if is_native {
            turn_native.insert(turn_key, true);
        }
        latest = (!snapshot.is_empty()).then_some(snapshot);
    }
    (hidden, latest)
}

pub fn build_timeline_entries(
    blocks: &[Value],
    projected: &[Option<ProjectedEvent>],
    turns: &HashMap<String, Value>,
) -> Vec<TimelineEntry> {
    build_timeline_entries_with_hidden(blocks, projected, turns, &HashSet::new())
}

pub fn build_timeline_entries_with_hidden(
    blocks: &[Value],
    projected: &[Option<ProjectedEvent>],
    turns: &HashMap<String, Value>,
    hidden_plan_ids: &HashSet<String>,
) -> Vec<TimelineEntry> {
    let parsed_turns: HashMap<&str, TurnSummary> = turns
        .iter()
        .filter_map(|(k, v)| Some((k.as_str(), turn_from_value(v)?)))
        .collect();

    // 1. Find running tail per running turn (exact match to session-timeline.ts:61-67)
    let mut running_tails: HashMap<&str, usize> = HashMap::new();
    for (idx, block) in blocks.iter().enumerate() {
        let Some(run) = block["runId"].as_str() else {
            continue;
        };
        if parsed_turns
            .get(run)
            .is_some_and(|t| t.status == "running")
            && matches!(
                str_at(block, "kind"),
                "assistant_text" | "thinking" | "tool_call" | "user_append"
            )
        {
            running_tails.insert(run, idx);
        }
    }

    // 2. Partition into raw entries & record summary insertion positions
    enum RawEntry {
        Block(usize, bool),
        Process(TurnSummary, Vec<usize>),
    }
    let mut raw: Vec<RawEntry> = Vec::new();
    let mut first_turn_row: HashMap<&str, usize> = HashMap::new();
    let mut summaries: HashMap<usize, (&TurnSummary, bool)> = HashMap::new();
    let mut has_tasks = false;

    // Deduplicate identical consecutive thinking blocks inside the same run
    let mut last_thinking: Option<(Option<&str>, &str)> = None;

    for (idx, block) in blocks.iter().enumerate() {
        let Some(ev) = projected.get(idx).and_then(Option::as_ref) else {
            continue;
        };
        if hidden_plan_ids.contains(&ev.id) || matches!(ev.data, EventData::NativePlan { .. }) {
            continue;
        }
        let ev_type = str_at(&block["content"], "type");
        if ev_type == "handoff.created" {
            continue;
        }
        if let EventData::Reasoning { text, .. } = &ev.data {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if let Some((prev_run, prev_text)) = &last_thinking {
                    if *prev_run == block["runId"].as_str() && *prev_text == trimmed {
                        continue;
                    }
                }
                last_thinking = Some((block["runId"].as_str(), trimmed));
            }
        } else {
            last_thinking = None;
        }

        let plan_id = (ev_type == "workflow.plan")
            .then(|| block["content"]["payload"]["plan"]["id"].as_str())
            .flatten();
        let turn_key = block["runId"].as_str().or(plan_id).unwrap_or("");
        let turn = parsed_turns.get(turn_key);

        let kind = str_at(block, "kind");
        let is_reply = kind == "assistant_text"
            && turn.is_some_and(|t| running_tails.get(t.run_id.as_str()) == Some(&idx));
        let is_card = ev_type == "task.updated" || ev_type == "workflow.plan";
        has_tasks |= matches!(ev.data, EventData::TaskUpdate { .. });
        let block_id = str_at(block, "blockId");
        let is_process = turn.is_some_and(|t| {
            t.final_block_id.as_deref() != Some(block_id)
                && !is_reply
                && matches!(
                    kind,
                    "thinking" | "tool_call" | "assistant_text" | "assistant_note" | "notice"
                )
                && !is_card
                && ev_type != "run.failed"
        });

        if let Some(t) = turn {
            if t.status != "running" && kind != "user_prompt" {
                // A reply-only turn still gets its existing duration row.
                let first = *first_turn_row.entry(&t.run_id).or_insert(raw.len());
                summaries.entry(first).or_insert((t, false)).1 |= is_process;
            }
        }

        if !is_process {
            let is_result =
                turn.is_some_and(|t| t.final_block_id.as_deref() == Some(block_id));
            raw.push(RawEntry::Block(idx, is_result));
        } else if let Some(t) = turn {
            // A user_append is a standalone navigation anchor and always splits process groups.
            let split = !matches!(raw.last(), Some(RawEntry::Process(prev, _)) if prev.run_id == t.run_id);
            if split {
                raw.push(RawEntry::Process(t.clone(), vec![idx]));
            } else if let Some(RawEntry::Process(_, list)) = raw.last_mut() {
                list.push(idx);
            }
        }
    }

    // 3. Splice summaries before first row of each completed turn
    let mut flat: Vec<TimelineEntry> = Vec::with_capacity(raw.len() + summaries.len());
    let raw_len = raw.len();
    for (i, item) in raw.into_iter().enumerate() {
        if let Some((summary, has_process)) = summaries.remove(&i) {
            flat.push(TimelineEntry::Summary {
                turn: summary.clone(),
                has_process,
            });
        }
        match item {
            RawEntry::Block(block_idx, is_result) => {
                flat.push(TimelineEntry::Block {
                    block_idx,
                    is_result,
                });
            }
            RawEntry::Process(turn, block_indices) => {
                let live_tail = turn.status == "running" && i + 1 == raw_len;
                flat.push(TimelineEntry::Process {
                    turn,
                    block_indices,
                    live_tail,
                });
            }
        }
    }

    if !has_tasks {
        return flat;
    }
    // 4. Group consecutive task_update blocks (bridging non-commentary interleaved tool calls,
    // exact match to SessionWorkbench.tsx:488-530)
    let mut out: Vec<TimelineEntry> = Vec::with_capacity(flat.len());
    let mut i = 0;
    while i < flat.len() {
        let is_task = match &flat[i] {
            TimelineEntry::Block { block_idx, .. } => matches!(
                projected.get(*block_idx).and_then(Option::as_ref).map(|e| &e.data),
                Some(EventData::TaskUpdate { .. })
            ),
            _ => false,
        };
        if !is_task {
            out.push(flat[i].clone());
            i += 1;
            continue;
        }
        let TimelineEntry::Block {
            block_idx: first_idx,
            ..
        } = flat[i]
        else {
            unreachable!()
        };
        let first_run = blocks[first_idx]["runId"].as_str();
        let mut group = vec![first_idx];
        let mut interleaved: Vec<(usize, TimelineEntry)> = Vec::new();
        let mut lookahead = i + 1;
        while lookahead < flat.len() {
            match &flat[lookahead] {
                TimelineEntry::Block { block_idx, .. } => {
                    let next_is_task = matches!(
                        projected.get(*block_idx).and_then(Option::as_ref).map(|e| &e.data),
                        Some(EventData::TaskUpdate { .. })
                    );
                    let next_run = blocks[*block_idx]["runId"].as_str();
                    if next_is_task
                        && (first_run.is_none() || next_run.is_none() || next_run == first_run)
                    {
                        group.push(*block_idx);
                        i = lookahead;
                        lookahead += 1;
                        continue;
                    }
                    break;
                }
                TimelineEntry::Process {
                    turn,
                    block_indices,
                    ..
                } if first_run == Some(turn.run_id.as_str()) => {
                    let has_commentary = block_indices.iter().any(|bi| {
                        matches!(
                            projected.get(*bi).and_then(Option::as_ref).map(|e| &e.data),
                            Some(EventData::Message {
                                sender: Sender::Agent,
                                ..
                            })
                        )
                    });
                    if has_commentary {
                        break;
                    }
                    interleaved.push((lookahead, flat[lookahead].clone()));
                    lookahead += 1;
                    continue;
                }
                _ => break,
            }
        }
        for (pos, proc_entry) in interleaved {
            if pos < i {
                out.push(proc_entry);
            }
        }
        out.push(TimelineEntry::TaskGroup {
            block_indices: group,
        });
        i += 1;
    }

    out
}

// ---------------------------------------------------------------------------
// Tool Classification & Cluster Summary (renderer/src/lib/tool-display.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolActivityKind {
    Command,
    Read,
    Write,
    Edit,
    Delete,
    Search,
    Mcp,
    Skill,
    Web,
    Image,
    Code,
    Question,
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClusterKind {
    Read,
    Edit,
    Write,
    Delete,
    Command,
    Browser,
    Web,
    Search,
    Agent,
    Mcp,
    Tool,
}

const PATH_KEYS: &[&str] = &[
    "path",
    "file_path",
    "filePath",
    "filepath",
    "target_path",
    "targetPath",
    "target_file",
    "targetFile",
    "filename",
    "file",
];
const QUERY_KEYS: &[&str] = &["query", "pattern", "regex", "q", "search", "needle"];
const GLOB_KEYS: &[&str] = &["glob", "pattern", "file_pattern", "filePattern", "include"];

pub fn normalized_tool_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut prev_alnum_lower = false;
    let mut prev_underscore = true;
    for ch in name.trim().chars() {
        if ch.is_ascii_uppercase() {
            if prev_alnum_lower && !prev_underscore {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_alnum_lower = false;
            prev_underscore = false;
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_alnum_lower = true;
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_alnum_lower = false;
            prev_underscore = true;
        }
    }
    out.trim_matches('_').to_owned()
}

fn has_token(normalized: &str, tokens: &[&str]) -> bool {
    for part in normalized.split('_') {
        if tokens.contains(&part) {
            return true;
        }
    }
    for tok in tokens {
        if tok.contains('_')
            && (normalized == *tok
                || normalized.starts_with(&format!("{tok}_"))
                || normalized.ends_with(&format!("_{tok}"))
                || normalized.contains(&format!("_{tok}_")))
        {
            return true;
        }
    }
    false
}

pub fn parse_input_json(input: Option<&str>, unwrap: bool) -> Option<serde_json::Map<String, Value>> {
    let raw = input?.trim();
    if raw.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let root = parsed.as_object()?;
    if unwrap {
        if let Some(nested) = root
            .get("arguments")
            .or_else(|| root.get("input"))
            .and_then(Value::as_object)
        {
            return Some(nested.clone());
        }
    }
    Some(root.clone())
}

pub fn first_text(
    map: Option<&serde_json::Map<String, Value>>,
    keys: &[&str],
) -> Option<String> {
    let map = map?;
    for k in keys {
        if let Some(s) = map.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn first_string(
    map: Option<&serde_json::Map<String, Value>>,
    keys: &[&str],
) -> Option<String> {
    let map = map?;
    for k in keys {
        if let Some(s) = map.get(*k).and_then(Value::as_str) {
            return Some(s.to_owned());
        }
    }
    None
}

pub fn mcp_tool(name: &str, input: Option<&str>) -> Option<(String, String)> {
    let stripped = name.strip_prefix("functions.").unwrap_or(name);
    if let Some(rest) = stripped
        .strip_prefix("mcp__")
        .or_else(|| stripped.strip_prefix("mcp."))
    {
        if let Some((server, tool)) = rest
            .split_once("__")
            .or_else(|| rest.split_once('.'))
            .or_else(|| rest.split_once('/'))
            .or_else(|| rest.split_once(':'))
        {
            if !server.is_empty() && !tool.is_empty() {
                return Some((server.to_owned(), tool.to_owned()));
            }
        }
    }
    if let Some((server, tool)) = stripped.split_once('/') {
        if !server.is_empty()
            && !tool.is_empty()
            && !tool.contains('/')
            && server
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        {
            return Some((server.to_owned(), tool.to_owned()));
        }
    }
    if normalized_tool_name(name).starts_with("mcp") {
        let parsed = parse_input_json(input, false);
        if let Some(server) = first_text(parsed.as_ref(), &["serverName", "server", "server_name"])
        {
            let tool = first_text(parsed.as_ref(), &["toolName", "tool", "tool_name"])
                .unwrap_or_else(|| name.to_owned());
            return Some((server, tool));
        }
    }
    None
}

fn basic_file_kind(name: &str) -> Option<&'static str> {
    let n = normalized_tool_name(name);
    if n == "read" || n.starts_with("read_") || n.starts_with("reading_") || n.ends_with("_read") || n.ends_with("_read_file") {
        return Some("read");
    }
    if n == "write" || n.starts_with("write_") || n.starts_with("writing_") || n.ends_with("_write") || n.ends_with("_write_file") {
        return Some("write");
    }
    if n == "edit" || n.starts_with("edit_") || n.starts_with("editing_") || n.ends_with("_edit") || n.ends_with("_edit_file") {
        return Some("edit");
    }
    if n == "grep" || n.starts_with("grep_") || n.starts_with("searching_") || n.ends_with("_grep") {
        return Some("grep");
    }
    if n == "glob" || n.starts_with("glob_") || n.starts_with("finding_") || n.ends_with("_glob") {
        return Some("glob");
    }
    None
}

pub fn tool_activity_kind(name: &str, input: Option<&str>) -> ToolActivityKind {
    let n = normalized_tool_name(name);
    let parsed = parse_input_json(input, true);
    let path = first_text(parsed.as_ref(), PATH_KEYS).unwrap_or_default();
    let command = first_text(
        parsed.as_ref(),
        &["command", "cmd", "command_line", "CommandLine", "commandLine"],
    )
    .unwrap_or_default();
    let fk = basic_file_kind(name);

    if has_token(&n, &["ask_user_question", "askuserquestion", "request_user_input"]) {
        return ToolActivityKind::Question;
    }
    if !command.is_empty() && fk.is_none() {
        return ToolActivityKind::Command;
    }
    if name.trim().starts_with("File ") && name.trim().len() > 6 {
        return ToolActivityKind::Read;
    }
    if has_token(&n, &["load_skill", "read_skill", "use_skill", "skill", "skills"])
        || (fk == Some("read") && path.to_ascii_lowercase().ends_with("skill.md"))
        || (command.to_ascii_lowercase().contains("skill.md")
            && ["get-content", "cat", "type", "sed", "head"]
                .iter()
                .any(|kw| command.to_ascii_lowercase().contains(kw)))
    {
        return ToolActivityKind::Skill;
    }
    if has_token(&n, &["mcp"]) || n.starts_with("codex_apps_") || mcp_tool(name, input).is_some() {
        return ToolActivityKind::Mcp;
    }
    if has_token(
        &n,
        &[
            "bash",
            "pwsh",
            "powershell",
            "cmd",
            "shell",
            "shell_command",
            "exec_command",
            "run_command",
            "execute_command",
            "terminal",
            "write_stdin",
        ],
    ) {
        return ToolActivityKind::Command;
    }
    if has_token(&n, &["read_image", "view_image", "image_gen", "imagegen"]) {
        return ToolActivityKind::Image;
    }
    if has_token(&n, &["run_code", "execute_code", "python", "node_repl"]) {
        return ToolActivityKind::Code;
    }
    if has_token(&n, &["web", "web_search", "web_fetch", "fetch_url", "browse"]) {
        return ToolActivityKind::Web;
    }
    if matches!(fk, Some("grep" | "glob")) {
        return ToolActivityKind::Search;
    }
    if let Some(k) = fk {
        return match k {
            "read" => ToolActivityKind::Read,
            "write" => ToolActivityKind::Write,
            "edit" => ToolActivityKind::Edit,
            _ => ToolActivityKind::Tool,
        };
    }
    if has_token(&n, &["str_replace", "apply_patch", "replace_in_file", "edit_file"]) {
        return ToolActivityKind::Edit;
    }
    if has_token(&n, &["view_files", "view_file", "read_file", "read_text_file", "open_file"]) {
        return ToolActivityKind::Read;
    }
    if has_token(&n, &["create_file", "write_file"]) {
        return ToolActivityKind::Write;
    }
    if has_token(&n, &["delete_file", "remove_file"]) {
        return ToolActivityKind::Delete;
    }
    if has_token(&n, &["search", "find", "list_directory", "list_dir", "ls"]) {
        return ToolActivityKind::Search;
    }
    ToolActivityKind::Tool
}

pub fn tool_file_path(input: Option<&str>) -> Option<String> {
    first_text(parse_input_json(input, true).as_ref(), PATH_KEYS)
        .map(|p| normalize_leading_drive_slash(&p))
}

pub fn normalize_leading_drive_slash(raw: &str) -> String {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        return trimmed[1..].to_owned();
    }
    trimmed.to_owned()
}

pub fn tool_file_path_from_name(tool_name: &str) -> Option<String> {
    let rest = tool_name.trim().strip_prefix("File ")?.trim();
    if rest.is_empty() {
        return None;
    }
    Some(normalize_leading_drive_slash(rest))
}

pub fn tool_command(input: Option<&str>) -> Option<String> {
    first_text(
        parse_input_json(input, true).as_ref(),
        &["command", "cmd", "command_line", "CommandLine", "commandLine"],
    )
}

pub fn tool_summary_hint(input: Option<&str>) -> Option<String> {
    let parsed = parse_input_json(input, true)?;
    first_text(Some(&parsed), &["toolSummary", "tool_summary", "description", "summary"])
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= 96)
}

pub fn unwrap_structured_output(raw: &str) -> (Option<i64>, Option<String>) {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') {
        return (None, None);
    }
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) else {
        return (None, None);
    };
    let exit_code = map
        .get("exit_code")
        .or_else(|| map.get("exitCode"))
        .and_then(Value::as_i64);
    let mut parts: Vec<String> = Vec::new();
    for key in ["output", "stdout", "text", "content"] {
        if let Some(s) = map.get(key).and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            parts.push(s.trim_end().to_owned());
        }
    }
    if let Some(err) = map.get("stderr").and_then(Value::as_str)
        && !err.trim().is_empty()
    {
        parts.push(err.trim_end().to_owned());
    }
    if parts.is_empty() {
        (exit_code, None)
    } else {
        (exit_code, Some(parts.join("\n")))
    }
}

pub fn tool_input_file_diff(tool_name: &str, input: Option<&str>) -> Option<ToolFileDiff> {
    let kind = basic_file_kind(tool_name)?;
    if kind != "edit" && kind != "write" {
        return None;
    }
    let parsed = parse_input_json(input, true)?;
    let path = first_text(Some(&parsed), PATH_KEYS);
    if kind == "write" {
        let content = first_string(Some(&parsed), &["content", "text", "data"])?;
        return Some(ToolFileDiff {
            operation: Some("write".into()),
            path,
            before: String::new(),
            after: content,
            truncated: false,
        });
    }
    let before = first_string(
        Some(&parsed),
        &["old_string", "oldString", "old_text", "oldText", "before"],
    )?;
    let after = first_string(
        Some(&parsed),
        &["new_string", "newString", "new_text", "newText", "after"],
    )?;
    Some(ToolFileDiff {
        operation: Some("edit".into()),
        path,
        before,
        after,
        truncated: false,
    })
}

pub fn tool_activity_label(
    tool_name: &str,
    status: ToolStatus,
    input: Option<&str>,
    zh: bool,
    omit_file_path: bool,
) -> String {
    let activity = tool_activity_kind(tool_name, input);
    if activity == ToolActivityKind::Question {
        return match (zh, status) {
            (true, ToolStatus::Running) => "等待你的回答",
            (true, ToolStatus::Done) => "已提问",
            (true, ToolStatus::Failed) => "提问未完成",
            (false, ToolStatus::Running) => "Waiting for your answer",
            (false, ToolStatus::Done) => "Asked a question",
            (false, ToolStatus::Failed) => "Question not completed",
        }
        .into();
    }
    let mcp = mcp_tool(tool_name, input);
    let runtime_tool = mcp
        .as_ref()
        .and_then(|(server, tool)| {
            let is_nautilo = server == "nautilo-runtime"
                || server
                    .strip_prefix("nautilo_workflow_")
                    .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
            if is_nautilo {
                let bare = tool.strip_prefix("agenthub_").unwrap_or(tool);
                matches!(bare, "send_message" | "read_messages").then_some(bare)
            } else {
                None
            }
        })
        .or_else(|| {
            let trimmed = tool_name.strip_prefix("Run ").unwrap_or(tool_name);
            if let Some(bare) = trimmed.strip_prefix("agenthub_") {
                return matches!(bare, "send_message" | "read_messages").then_some(bare);
            }
            if let Some(rest) = trimmed.strip_prefix("mcp_nautilo") {
                let after = rest
                    .strip_prefix("-runtime_")
                    .or_else(|| {
                        let wf = rest.strip_prefix("_workflow_")?;
                        let (id, tail) = wf.split_once('_')?;
                        (!id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
                            .then_some(tail)
                    })?;
                return matches!(after, "send_message" | "read_messages").then_some(after);
            }
            None
        });
    if let Some(rt) = runtime_tool {
        let send = rt == "send_message";
        return match (zh, send, status) {
            (true, true, ToolStatus::Running) => "正在发送团队消息",
            (true, true, ToolStatus::Done) => "已提交团队消息",
            (true, true, ToolStatus::Failed) => "团队消息发送失败",
            (true, false, ToolStatus::Running) => "正在查看团队消息",
            (true, false, ToolStatus::Done) => "已查看团队消息",
            (true, false, ToolStatus::Failed) => "团队消息读取失败",
            (false, true, ToolStatus::Running) => "Sending team message",
            (false, true, ToolStatus::Done) => "Team message queued",
            (false, true, ToolStatus::Failed) => "Team message failed",
            (false, false, ToolStatus::Running) => "Checking team messages",
            (false, false, ToolStatus::Done) => "Checked team messages",
            (false, false, ToolStatus::Failed) => "Could not read team messages",
        }
        .into();
    }
    if let Some((server, tool)) = mcp {
        let verb = match (zh, status) {
            (true, ToolStatus::Running) => "正在调用",
            (true, ToolStatus::Done) => "调用了",
            (true, ToolStatus::Failed) => "调用失败",
            (false, ToolStatus::Running) => "Calling",
            (false, ToolStatus::Done) => "Called",
            (false, ToolStatus::Failed) => "Call failed",
        };
        return format!("{verb} {server} · {tool}");
    }
    let parsed = parse_input_json(input, true);
    if activity == ToolActivityKind::Web {
        let verb = match (zh, status) {
            (true, ToolStatus::Running) => "正在搜索网页",
            (true, ToolStatus::Done) => "搜索网页",
            (true, ToolStatus::Failed) => "网页搜索失败",
            (false, ToolStatus::Running) => "Searching the web",
            (false, ToolStatus::Done) => "Searched the web",
            (false, ToolStatus::Failed) => "Web search failed",
        };
        let query = first_text(
            parsed.as_ref(),
            &["query", "pattern", "regex", "q", "search", "needle", "url"],
        )
        .or_else(|| {
            let raw = input?.trim();
            if !raw.is_empty() && !raw.starts_with('{') && !raw.starts_with('[') {
                Some(raw.to_owned())
            } else {
                None
            }
        });
        return match query {
            Some(q) => format!("{verb} · {q}"),
            None => verb.into(),
        };
    }

    let fk = basic_file_kind(tool_name).or(match activity {
        ToolActivityKind::Search => Some("grep"),
        ToolActivityKind::Read => Some("read"),
        ToolActivityKind::Edit => Some("edit"),
        ToolActivityKind::Write => Some("write"),
        ToolActivityKind::Delete => Some("delete"),
        _ => None,
    });
    let Some(fk) = fk else {
        if let Some(label) = humanize_special_tool(tool_name, status, parsed.as_ref(), zh) {
            return label;
        }
        let cleaned_name = clean_display_tool_name(tool_name);
        let verb = match (zh, status) {
            (true, ToolStatus::Running) => "正在使用",
            (true, ToolStatus::Done) => "已使用",
            (true, ToolStatus::Failed) => "调用失败",
            (false, ToolStatus::Running) => "Using",
            (false, ToolStatus::Done) => "Used",
            (false, ToolStatus::Failed) => "Failed",
        };
        return format!("{verb} {cleaned_name}");
    };
    let action = match (zh, fk, status) {
        (true, "read", ToolStatus::Running) => "正在读取",
        (true, "read", ToolStatus::Done) => "已读取",
        (true, "read", ToolStatus::Failed) => "读取失败",
        (true, "write", ToolStatus::Running) => "正在写入",
        (true, "write", ToolStatus::Done) => "已写入",
        (true, "write", ToolStatus::Failed) => "写入失败",
        (true, "edit", ToolStatus::Running) => "正在编辑",
        (true, "edit", ToolStatus::Done) => "已编辑",
        (true, "edit", ToolStatus::Failed) => "编辑失败",
        (true, "delete", ToolStatus::Running) => "正在删除",
        (true, "delete", ToolStatus::Done) => "已删除",
        (true, "delete", ToolStatus::Failed) => "删除失败",
        (true, "grep", ToolStatus::Running) => "正在搜索",
        (true, "grep", ToolStatus::Done) => "已搜索",
        (true, "grep", ToolStatus::Failed) => "搜索失败",
        (true, "glob", ToolStatus::Running) => "正在查找",
        (true, "glob", ToolStatus::Done) => "已查找",
        (true, "glob", ToolStatus::Failed) => "查找失败",
        (false, "read", ToolStatus::Running) => "Reading",
        (false, "read", ToolStatus::Done) => "Read",
        (false, "read", ToolStatus::Failed) => "Failed to read",
        (false, "write", ToolStatus::Running) => "Writing",
        (false, "write", ToolStatus::Done) => "Wrote",
        (false, "write", ToolStatus::Failed) => "Failed to write",
        (false, "edit", ToolStatus::Running) => "Editing",
        (false, "edit", ToolStatus::Done) => "Edited",
        (false, "edit", ToolStatus::Failed) => "Failed to edit",
        (false, "delete", ToolStatus::Running) => "Deleting",
        (false, "delete", ToolStatus::Done) => "Deleted",
        (false, "delete", ToolStatus::Failed) => "Failed to delete",
        (false, "grep", ToolStatus::Running) => "Searching",
        (false, "grep", ToolStatus::Done) => "Searched",
        (false, "grep", ToolStatus::Failed) => "Search failed",
        (false, "glob", ToolStatus::Running) => "Finding",
        (false, "glob", ToolStatus::Done) => "Found",
        (false, "glob", ToolStatus::Failed) => "Find failed",
        _ => "Tool",
    };
    if omit_file_path {
        return action.into();
    }
    let path = first_text(parsed.as_ref(), PATH_KEYS);
    let subject = match fk {
        "grep" => first_text(parsed.as_ref(), QUERY_KEYS),
        "glob" => first_text(parsed.as_ref(), GLOB_KEYS),
        _ => path.clone(),
    };
    let location = match (fk, &subject, &path) {
        ("grep" | "glob", Some(s), Some(p)) if s != p => Some(format!("{s} · {p}")),
        _ => subject,
    };
    match location {
        Some(loc) => format!("{action} {loc}"),
        None => format!("{action} {tool_name}"),
    }
}

pub fn command_presentation(command: &str, fallback_shell: Option<&str>) -> (Option<String>, String) {
    let single: String = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = if let Some(rest) = single.strip_prefix('"') {
        rest.split_once('"').map(|(a, b)| (a, b.trim()))
    } else if let Some(rest) = single.strip_prefix('\'') {
        rest.split_once('\'').map(|(a, b)| (a, b.trim()))
    } else {
        match single.split_once(' ') {
            Some((a, b)) => Some((a, b.trim())),
            None => Some((single.as_str(), "")),
        }
    };
    let (raw_first, args_text) = first.unwrap_or((single.as_str(), ""));
    let base = path_basename(raw_first);
    let first_tok = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    let is_known_shell = matches!(
        first_tok.to_ascii_lowercase().as_str(),
        "powershell" | "pwsh" | "bash" | "sh" | "zsh" | "cmd"
    );
    if let Some(shell) = fallback_shell {
        if !is_known_shell {
            return (Some(shell.to_owned()), single);
        }
    }
    let executor = (!first_tok.is_empty()).then(|| first_tok.to_owned());
    let summary = if matches!(
        first_tok.to_ascii_lowercase().as_str(),
        "powershell" | "pwsh"
    ) {
        extract_ps_command(args_text).unwrap_or_else(|| {
            if args_text.is_empty() {
                single.clone()
            } else {
                args_text.to_owned()
            }
        })
    } else if args_text.is_empty() {
        single
    } else {
        args_text.to_owned()
    };
    (executor, summary)
}

fn extract_ps_command(args: &str) -> Option<String> {
    let lower = args.to_ascii_lowercase();
    for flag in ["-command ", "-c "] {
        if let Some(pos) = lower.find(flag) {
            if pos == 0 || args.as_bytes()[pos - 1].is_ascii_whitespace() {
                let tail = args[pos + flag.len()..].trim();
                let unquoted = tail
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(tail);
                return Some(unquoted.to_owned());
            }
        }
    }
    None
}

pub fn is_tool_cluster_step(data: &EventData) -> bool {
    matches!(
        data,
        EventData::ToolActivity { .. } | EventData::Command { .. } | EventData::FileChange { .. }
    )
}

pub fn is_native_subagent(data: &EventData) -> bool {
    matches!(
        data,
        EventData::ToolActivity {
            subagent: Some(_),
            ..
        }
    )
}

#[derive(Clone, Debug)]
pub struct ToolClusterSummary {
    pub label: String,
    pub kind: ClusterKind,
    pub running: bool,
    pub failed: usize,
    pub standalone: bool,
}

const CLUSTER_ORDER: &[ClusterKind] = &[
    ClusterKind::Read,
    ClusterKind::Edit,
    ClusterKind::Write,
    ClusterKind::Delete,
    ClusterKind::Command,
    ClusterKind::Browser,
    ClusterKind::Web,
    ClusterKind::Search,
    ClusterKind::Agent,
    ClusterKind::Mcp,
    ClusterKind::Tool,
];

pub fn format_tool_cluster_summary(steps: &[&EventData], zh: bool) -> ToolClusterSummary {
    struct Cat {
        count: usize,
        paths: HashSet<String>,
        missing_paths: usize,
        running: bool,
    }
    let mut cats: HashMap<ClusterKind, Cat> = HashMap::new();
    let mut servers: Vec<(String, String, usize)> = Vec::new();
    let mut tools: HashSet<String> = HashSet::new();
    let mut running_count = 0usize;
    let mut failed_count = 0usize;
    let mut active_mcp: Option<(String, String)> = None;

    let mut add = |kind: ClusterKind, paths: Vec<String>, active: bool| {
        let entry = cats.entry(kind).or_insert_with(|| Cat {
            count: 0,
            paths: HashSet::new(),
            missing_paths: 0,
            running: false,
        });
        entry.count += paths.len().max(1);
        if paths.is_empty() {
            entry.missing_paths += 1;
        }
        entry.running |= active;
        for p in paths {
            entry.paths.insert(p);
        }
    };

    for step in steps {
        match step {
            EventData::FileChange { files } => {
                if files.is_empty() {
                    add(ClusterKind::Tool, vec![], false);
                } else {
                    for f in files {
                        let k = match f.change_type.as_str() {
                            "added" => ClusterKind::Write,
                            "deleted" => ClusterKind::Delete,
                            _ => ClusterKind::Edit,
                        };
                        add(k, vec![f.path.clone()], false);
                    }
                }
            }
            EventData::Command { status, .. } => {
                let active = *status == ToolStatus::Running;
                if active {
                    running_count += 1;
                }
                if *status == ToolStatus::Failed {
                    failed_count += 1;
                }
                add(ClusterKind::Command, vec![], active);
            }
            EventData::ToolActivity {
                tool_name,
                status,
                input,
                file_diff,
                subagent,
                ..
            } => {
                let eff = subagent.as_ref().and_then(|s| s.status).unwrap_or(*status);
                let active = eff == ToolStatus::Running;
                if active {
                    running_count += 1;
                }
                if eff == ToolStatus::Failed {
                    failed_count += 1;
                }
                let mcp = mcp_tool(tool_name, input.as_deref());
                let activity = tool_activity_kind(tool_name, input.as_deref());
                if subagent.is_some() {
                    add(ClusterKind::Agent, vec![], active);
                } else if is_browser_tool(tool_name) {
                    add(ClusterKind::Browser, vec![], active);
                } else if let Some((srv, tname)) = mcp {
                    add(ClusterKind::Mcp, vec![], active);
                    let key = srv.to_ascii_lowercase();
                    if let Some(existing) = servers.iter_mut().find(|(k, _, _)| *k == key) {
                        existing.2 += 1;
                    } else {
                        servers.push((key, srv.clone(), 1));
                    }
                    if active {
                        active_mcp = Some((srv, tname));
                    }
                } else if activity == ToolActivityKind::Command {
                    add(ClusterKind::Command, vec![], active);
                } else if activity == ToolActivityKind::Search {
                    add(ClusterKind::Search, vec![], active);
                } else if activity == ToolActivityKind::Web {
                    add(ClusterKind::Web, vec![], active);
                } else {
                    let ck = if let Some(fd) = file_diff {
                        match fd.operation.as_deref() {
                            Some("write") => ClusterKind::Write,
                            Some("delete") => ClusterKind::Delete,
                            _ => ClusterKind::Edit,
                        }
                    } else {
                        match activity {
                            ToolActivityKind::Read => ClusterKind::Read,
                            ToolActivityKind::Write => ClusterKind::Write,
                            ToolActivityKind::Edit => ClusterKind::Edit,
                            ToolActivityKind::Delete => ClusterKind::Delete,
                            _ => ClusterKind::Tool,
                        }
                    };
                    if ck == ClusterKind::Tool {
                        tools.insert(tool_name.clone());
                        add(ClusterKind::Tool, vec![], active);
                    } else {
                        let parsed = parse_input_json(input.as_deref(), true);
                        let mut paths = Vec::new();
                        if let Some(arr) = parsed.as_ref().and_then(|m| {
                            m.get("paths")
                                .or_else(|| m.get("files"))
                                .or_else(|| m.get("filePaths"))
                                .and_then(Value::as_array)
                        }) {
                            for v in arr {
                                if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty())
                                {
                                    paths.push(s.to_owned());
                                }
                            }
                        } else if let Some(p) = file_diff
                            .as_ref()
                            .and_then(|fd| fd.path.clone())
                            .or_else(|| first_text(parsed.as_ref(), PATH_KEYS))
                        {
                            paths.push(p);
                        }
                        add(ck, paths, active);
                    }
                }
            }
            _ => {}
        }
    }

    let mut sections: Vec<(ClusterKind, usize, String)> = Vec::new();
    for &kind in CLUSTER_ORDER {
        let Some(cat) = cats.get(&kind) else {
            continue;
        };
        let is_file = matches!(
            kind,
            ClusterKind::Read | ClusterKind::Edit | ClusterKind::Write | ClusterKind::Delete
        );
        let n = if is_file {
            cat.paths.len() + cat.missing_paths
        } else {
            cat.count
        };
        let r = cat.running;
        let plural = if n == 1 { "" } else { "s" };
        let label = match kind {
            ClusterKind::Mcp => {
                let verb = match (zh, r) {
                    (true, true) => "正在调用",
                    (true, false) => "调用了",
                    (false, true) => "Calling",
                    (false, false) => "Called",
                };
                if servers.len() == 1 {
                    let srv = &servers[0].1;
                    if let Some((_, ref tname)) = active_mcp {
                        if n > 1 {
                            format!("{verb} {srv} · {tname} ({n})")
                        } else {
                            format!("{verb} {srv} · {tname}")
                        }
                    } else if zh {
                        format!("{verb} {srv} · {n} 次")
                    } else {
                        format!("{verb} {srv} · {n} call{plural}")
                    }
                } else if servers.len() == 2 {
                    format!(
                        "{verb} {} ({}) · {} ({})",
                        servers[0].1, servers[0].2, servers[1].1, servers[1].2
                    )
                } else if zh {
                    format!("{verb} {} 个 MCP 服务 · {n} 次", servers.len())
                } else {
                    format!("{verb} {} MCP services · {n} calls", servers.len())
                }
            }
            ClusterKind::Tool => {
                let single = (tools.len() == 1).then(|| tools.iter().next().unwrap().as_str());
                if zh {
                    let verb = if r { "正在调用" } else { "调用了" };
                    match single {
                        Some(name) => format!("{verb} {n} 次 {name}"),
                        None => format!("{verb} {n} 次工具"),
                    }
                } else {
                    let verb = if r { "Calling" } else { "Called" };
                    match single {
                        Some(name) => format!("{verb} {name} · {n} time{plural}"),
                        None => format!("{verb} tools · {n} time{plural}"),
                    }
                }
            }
            ClusterKind::Read | ClusterKind::Edit | ClusterKind::Write | ClusterKind::Delete => {
                let (zh_v, en_past, en_pres) = match kind {
                    ClusterKind::Read => ("读取", "Read", "Reading"),
                    ClusterKind::Edit => ("编辑", "Edited", "Editing"),
                    ClusterKind::Write => ("创建", "Created", "Creating"),
                    ClusterKind::Delete => ("删除", "Deleted", "Deleting"),
                    _ => unreachable!(),
                };
                if zh {
                    format!("{}{zh_v} {n} 个文件", if r { "正在" } else { "" })
                } else {
                    format!("{} {n} file{plural}", if r { en_pres } else { en_past })
                }
            }
            _ => {
                let (zh_past, zh_pres, zh_unit, en_past, en_pres, en_unit) = match kind {
                    ClusterKind::Command => ("运行了", "正在运行命令", "条命令", "Ran", "Running", "command"),
                    ClusterKind::Browser => ("操作了", "正在操作浏览器", "次浏览器", "Performed", "Performing", "browser action"),
                    ClusterKind::Web => ("检索了", "正在检索网页", "次网页", "Ran", "Running", "web search"),
                    ClusterKind::Search => ("搜索了", "正在搜索文件", "次文件", "Ran", "Running", "file search"),
                    ClusterKind::Agent => ("调度了", "正在调度子 Agent", "个子 Agent", "Dispatched", "Dispatching", "subagent"),
                    _ => unreachable!(),
                };
                if zh {
                    if r {
                        format!("{zh_pres} · {n}")
                    } else {
                        format!("{zh_past} {n} {zh_unit}")
                    }
                } else {
                    format!(
                        "{} {n} {en_unit}{plural}",
                        if r { en_pres } else { en_past }
                    )
                }
            }
        };
        sections.push((kind, cat.count, label));
    }

    let overflow: usize = if sections.len() > 3 {
        sections[2..].iter().map(|(_, ops, _)| *ops).sum()
    } else {
        0
    };
    let take = if overflow > 0 { 2 } else { sections.len().min(3) };
    let mut parts: Vec<String> = sections[..take]
        .iter()
        .map(|(_, _, l)| l.clone())
        .collect();
    if overflow > 0 {
        parts.push(if zh {
            format!("等 {overflow} 项操作")
        } else {
            format!("+{overflow} more operations")
        });
    }
    let kind = sections.first().map(|(k, _, _)| *k).unwrap_or(ClusterKind::Tool);
    let standalone = steps.len() == 1
        && !matches!(
            kind,
            ClusterKind::Read
                | ClusterKind::Edit
                | ClusterKind::Write
                | ClusterKind::Delete
                | ClusterKind::Command
        );
    ToolClusterSummary {
        label: parts.join(" · "),
        kind,
        running: running_count > 0,
        failed: failed_count,
        standalone,
    }
}

// ---------------------------------------------------------------------------
// Reasoning preview & Workflow/Browser/PTC helpers
// ---------------------------------------------------------------------------

pub fn is_uuid_like(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() == 36 {
        let b = s.as_bytes();
        return b[8] == b'-'
            && b[13] == b'-'
            && b[18] == b'-'
            && b[23] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit());
    }
    s.len() >= 24 && s.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

fn clean_display_tool_name(tool_name: &str) -> String {
    let trimmed = tool_name.trim().strip_prefix("Run ").unwrap_or(tool_name.trim());
    if let Some(rest) = trimmed.strip_prefix("mcp_")
        && let Some((server, tool)) = rest.split_once('_')
        && !server.is_empty()
        && !tool.is_empty()
    {
        return format!("{server} · {tool}");
    }
    trimmed.to_owned()
}

fn humanize_special_tool(
    tool_name: &str,
    status: ToolStatus,
    parsed: Option<&serde_json::Map<String, Value>>,
    zh: bool,
) -> Option<String> {
    let trimmed = tool_name.trim().strip_prefix("Run ").unwrap_or(tool_name.trim());
    let lower = trimmed.to_ascii_lowercase();
    let bare = lower
        .strip_prefix("mcp_nautilo-runtime_agenthub_")
        .or_else(|| lower.strip_prefix("mcp_nautilo-runtime_"))
        .or_else(|| lower.strip_prefix("agenthub_"))
        .or_else(|| lower.strip_prefix("default_api:"))
        .unwrap_or(&lower);
    match bare {
        "update_steps" | "todo_write" | "todowrite" => Some(
            match (zh, status) {
                (true, ToolStatus::Running) => "正在更新任务步骤",
                (true, ToolStatus::Done) => "已更新任务步骤",
                (true, ToolStatus::Failed) => "任务步骤更新失败",
                (false, ToolStatus::Running) => "Updating task steps",
                (false, ToolStatus::Done) => "Updated task steps",
                (false, ToolStatus::Failed) => "Failed to update task steps",
            }
            .into(),
        ),
        "update_focus" => {
            let focus = first_text(parsed, &["focus", "status", "message"]);
            let base = match (zh, status) {
                (true, ToolStatus::Running) => "正在更新状态",
                (true, ToolStatus::Done) => "已更新状态",
                (true, ToolStatus::Failed) => "状态更新失败",
                (false, ToolStatus::Running) => "Updating status",
                (false, ToolStatus::Done) => "Updated status",
                (false, ToolStatus::Failed) => "Status update failed",
            };
            Some(match focus {
                Some(f) if !f.is_empty() => format!("{base} · {f}"),
                _ => base.into(),
            })
        }
        "delegate" | "invoke_subagent" | "spawn_agent" => {
            let target = first_text(
                parsed,
                &["memberName", "displayName", "role", "agent", "title", "memberId"],
            )
            .filter(|s| !is_uuid_like(s));
            let base = match (zh, status) {
                (true, ToolStatus::Running) => "正在委派子任务",
                (true, ToolStatus::Done) => "已委派子任务",
                (true, ToolStatus::Failed) => "委派子任务失败",
                (false, ToolStatus::Running) => "Delegating subtask",
                (false, ToolStatus::Done) => "Delegated subtask",
                (false, ToolStatus::Failed) => "Subtask delegation failed",
            };
            Some(match target {
                Some(t) => format!("{base} · {t}"),
                None => base.into(),
            })
        }
        "ask_question" | "ask_user_question" => Some(
            match (zh, status) {
                (true, ToolStatus::Running) => "等待你的回答",
                (true, ToolStatus::Done) => "已提问",
                (true, ToolStatus::Failed) => "提问未完成",
                (false, ToolStatus::Running) => "Waiting for your answer",
                (false, ToolStatus::Done) => "Asked a question",
                (false, ToolStatus::Failed) => "Question not completed",
            }
            .into(),
        ),
        _ => None,
    }
}

pub fn reasoning_preview(text: &str) -> String {
    let trimmed = text.trim_end();
    for raw_line in trimmed.rsplit('\n') {
        let s = raw_line.trim();
        if s.is_empty()
            || s.starts_with("```")
            || s.starts_with("~~~")
            || s.chars().all(|c| matches!(c, '-' | '=' | '_' | '*' | '`' | ' '))
        {
            continue;
        }
        let s = s.trim_start_matches('#').trim_start();
        let s = s
            .strip_prefix("- ")
            .or_else(|| s.strip_prefix("* "))
            .or_else(|| s.strip_prefix("> "))
            .unwrap_or(s);
        let cleaned = s.replace("**", "").replace("__", "").replace('`', "");
        let candidate = cleaned.trim();
        if candidate.is_empty() {
            continue;
        }
        let chars: Vec<char> = candidate.chars().collect();
        return if chars.len() > 500 {
            chars[chars.len() - 500..].iter().collect()
        } else {
            candidate.to_owned()
        };
    }
    String::new()
}

pub fn workflow_tool_action(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    for (suffix, action) in [
        ("workflow_submit", "submit"),
        ("workflow_propose", "propose"),
        ("workflow_plan_context", "plan_context"),
        ("workflow_run", "run"),
        ("workflow_spawn", "spawn"),
        ("workflow_status", "status"),
        ("workflow_templates", "templates"),
        ("workflow_schema", "schema"),
        ("workflow_agents", "agents"),
    ] {
        if lower.ends_with(suffix)
            && (lower.contains("agenthub_workflow_") || lower.contains("nautilo_workflow_"))
        {
            return Some(action);
        }
    }
    None
}

pub fn workflow_tool_label(action: &str, zh: bool) -> &'static str {
    match (action, zh) {
        ("submit", true) => "提交节点结果",
        ("submit", false) => "Submit node result",
        ("propose", true) => "提交流程计划",
        ("propose", false) => "Propose workflow plan",
        ("plan_context", true) => "读取流程与团队",
        ("plan_context", false) => "Read workflow and team",
        ("run", true) => "启动工作流",
        ("run", false) => "Start workflow",
        ("spawn", true) => "启动子流程",
        ("spawn", false) => "Start subworkflow",
        ("status", true) => "查看执行进度",
        ("status", false) => "Read execution progress",
        ("templates", true) => "读取流程库",
        ("templates", false) => "Read workflow library",
        ("schema", true) => "读取流程规则",
        ("schema", false) => "Read workflow rules",
        ("agents", true) => "读取可用 Harness",
        ("agents", false) => "Read available Harnesses",
        (_, true) => "工作流操作",
        (_, false) => "Workflow action",
    }
}

pub fn is_browser_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stripped = lower.strip_suffix("_for_control").unwrap_or(&lower);
    let Some(pos) = stripped.rfind("browser_") else {
        return false;
    };
    if pos > 0
        && !matches!(
            stripped.as_bytes()[pos - 1],
            b'_' | b'.' | b':' | b'/' | b'-'
        )
    {
        return false;
    }
    matches!(
        &stripped[pos + 8..],
        "run"
            | "eval"
            | "assert"
            | "wait"
            | "read"
            | "tabs"
            | "state"
            | "screenshot"
            | "scroll"
            | "session"
            | "files"
            | "dialog"
            | "cdp"
            | "fetch"
            | "paste"
            | "events"
    )
}

pub fn browser_step_label(step: &Value, zh: bool) -> String {
    let action = str_at(step, "action");
    let verb = match (action, zh) {
        ("open" | "goto", true) => "打开网页",
        ("open" | "goto", false) => "Open page",
        ("read", true) => "读取网页",
        ("read", false) => "Read page",
        ("click", true) => "点击元素",
        ("click", false) => "Click element",
        ("dblclick", true) => "双击元素",
        ("dblclick", false) => "Double-click",
        ("fill", true) => "填写表单",
        ("fill", false) => "Fill field",
        ("press", true) => "键盘输入",
        ("press", false) => "Press key",
        ("scroll", true) => "滚动网页",
        ("scroll", false) => "Scroll page",
        ("scroll_into_view", true) => "定位元素",
        ("scroll_into_view", false) => "Locate element",
        ("scroll_to_text", true) => "定位文本",
        ("scroll_to_text", false) => "Find text",
        ("wait", true) => "等待页面",
        ("wait", false) => "Wait for page",
        ("wait_for_control", true) => "等待交还控制",
        ("wait_for_control", false) => "Wait for control",
        ("assert", true) => "验证页面",
        ("assert", false) => "Verify page",
        ("eval", true) => "执行网页脚本",
        ("eval", false) => "Evaluate page",
        ("screenshot", true) => "网页截图",
        ("screenshot", false) => "Capture page",
        ("tabs", true) => "管理标签",
        ("tabs", false) => "Manage tabs",
        ("session", true) => "管理浏览空间",
        ("session", false) => "Manage browser space",
        ("files", true) => "传输文件",
        ("files", false) => "Transfer files",
        ("dialog", true) => "处理网页对话框",
        ("dialog", false) => "Handle dialog",
        ("cdp", true) => "浏览器协议操作",
        ("cdp", false) => "Browser protocol",
        ("fetch", true) => "请求网页数据",
        ("fetch", false) => "Fetch page data",
        ("paste", true) => "粘贴内容",
        ("paste", false) => "Paste content",
        ("events", true) => "查看网页事件",
        ("events", false) => "Inspect page events",
        ("back", true) => "返回上一页",
        ("back", false) => "Go back",
        ("forward", true) => "前进一页",
        ("forward", false) => "Go forward",
        ("reload", true) => "重新加载",
        ("reload", false) => "Reload page",
        ("hover", true) => "悬停元素",
        ("hover", false) => "Hover element",
        ("select", true) => "选择选项",
        ("select", false) => "Select option",
        ("drag", true) => "拖动元素",
        ("drag", false) => "Drag element",
        ("state", true) => "检查网页状态",
        ("state", false) => "Inspect page",
        (_, true) => "浏览器操作",
        (_, false) => "Browser action",
    };
    let mut subject = opt_str(step, "label")
        .or_else(|| opt_str(step, "description"))
        .or_else(|| opt_str(&step["target"], "name"))
        .or_else(|| opt_str(&step["target"], "text"))
        .or_else(|| (action == "press").then(|| opt_str(step, "key")).flatten())
        .unwrap_or_default();
    if let Some(u) = opt_str(step, "url") {
        subject = url::Url::parse(&u)
            .ok()
            .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
            .unwrap_or(u);
    }
    if subject.is_empty() && step["expect"]["popup"].is_truthy_or_obj() {
        subject = if zh { "新标签".into() } else { "New tab".into() };
    } else if subject.is_empty() && step["expect"]["eval"].is_truthy_or_obj() {
        subject = if zh {
            "网页内部状态".into()
        } else {
            "Page state".into()
        };
    }
    if subject.is_empty() {
        verb.to_owned()
    } else {
        let compact: String = subject
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(90)
            .collect();
        format!("{verb} · {compact}")
    }
}

trait TruthyExt {
    fn is_truthy_or_obj(&self) -> bool;
}
impl TruthyExt for Value {
    fn is_truthy_or_obj(&self) -> bool {
        match self {
            Value::Null | Value::Bool(false) => false,
            Value::String(s) => !s.is_empty(),
            _ => true,
        }
    }
}

fn unwrap_mcp_json(raw: Option<&str>) -> Option<Value> {
    let mut v: Value = serde_json::from_str(raw?.trim()).ok()?;
    for _ in 0..3 {
        if let Some(sc) = v.get("structuredContent").filter(|s| s.is_object()) {
            v = sc.clone();
            continue;
        }
        if let Some(text) = v["content"]
            .as_array()
            .and_then(|arr| arr.iter().find(|p| p["type"] == "text"))
            .and_then(|p| p["text"].as_str())
        {
            if let Ok(inner) = serde_json::from_str::<Value>(text) {
                v = inner;
                continue;
            }
        }
        break;
    }
    v.is_object().then_some(v)
}

pub fn browser_steps(name: &str, input: Option<&str>, output: Option<&str>) -> (Vec<Value>, Option<String>) {
    let raw_in = unwrap_mcp_json(input).unwrap_or_else(|| serde_json::json!({}));
    let args = raw_in.get("arguments").filter(|v| v.is_object()).unwrap_or(&raw_in);
    let raw_out = unwrap_mcp_json(output);
    let result = raw_out.as_ref().map(|env| {
        if env["version"] == 2 && env["data"].is_object() {
            merge_payload(&env["data"], env)
        } else {
            env.clone()
        }
    });
    let action = name
        .to_ascii_lowercase()
        .rsplit("browser_")
        .next()
        .unwrap_or("run")
        .to_owned();
    let requested: Vec<Value> = if let Some(arr) = args["steps"].as_array() {
        arr.clone()
    } else {
        let mut one = args.clone();
        if let Some(obj) = one.as_object_mut() {
            obj.entry("action").or_insert_with(|| Value::String(action));
        }
        vec![one]
    };
    let res_steps = result.as_ref().and_then(|r| r["steps"].as_array());
    let steps = requested
        .into_iter()
        .enumerate()
        .map(|(i, step)| match res_steps.and_then(|a| a.get(i)) {
            Some(rs) => merge_payload(&step, rs),
            None => step,
        })
        .collect();
    let top_error = result
        .as_ref()
        .and_then(|r| opt_str(&r["error"], "message"));
    (steps, top_error)
}

pub fn code_call_title_summary(call: &CodeCall, zh: bool) -> (String, String) {
    let short = call
        .name
        .strip_prefix("tools.")
        .or_else(|| call.name.strip_prefix("tools:"))
        .or_else(|| call.name.strip_prefix("tools/"))
        .unwrap_or(&call.name);
    let title = match (short, zh) {
        ("pwsh" | "bash" | "exec_command", true) => "运行命令",
        ("pwsh" | "bash" | "exec_command", false) => "Run command",
        ("write_stdin", true) => "终端输入",
        ("write_stdin", false) => "Terminal input",
        ("read" | "read_file", true) => "读取文件",
        ("read" | "read_file", false) => "Read file",
        ("read_image", true) => "查看图片",
        ("read_image", false) => "View image",
        ("write" | "write_file", true) => "写入文件",
        ("write" | "write_file", false) => "Write file",
        ("edit", true) => "编辑文件",
        ("edit", false) => "Edit file",
        ("apply_patch", true) => "修改文件",
        ("apply_patch", false) => "Patch file",
        ("glob", true) => "查找文件",
        ("glob", false) => "Find files",
        ("grep", true) => "搜索内容",
        ("grep", false) => "Search",
        ("run_code", true) => "执行代码",
        ("run_code", false) => "Run code",
        ("job_output", true) => "查看任务输出",
        ("job_output", false) => "Job output",
        ("job_poll", true) => "查看任务状态",
        ("job_poll", false) => "Job status",
        ("job_list", true) => "后台任务",
        ("job_list", false) => "Background jobs",
        ("job_cancel" | "job_kill", true) => "取消后台任务",
        ("job_cancel" | "job_kill", false) => "Cancel background job",
        _ => call.name.as_str(),
    };
    let map = call.input.as_ref().and_then(|v| {
        if let Some(s) = v.as_str() {
            serde_json::from_str::<Value>(s).ok()?.as_object().cloned()
        } else {
            v.as_object().cloned()
        }
    });
    let detail = first_text(
        map.as_ref(),
        &[
            "description",
            "file_path",
            "path",
            "filePath",
            "command",
            "cmd",
            "query",
            "pattern",
            "jobId",
            "job_id",
        ],
    )
    .map(|s| s.lines().next().unwrap_or("").to_owned())
    .unwrap_or_default();
    (title.to_owned(), detail)
}

// ---------------------------------------------------------------------------
// Unified Diff & LCS Line Diff (lib/line-diff.ts + lib/provider-diff.ts)
// ---------------------------------------------------------------------------

pub fn diff_line_counts(diff: &str) -> (usize, usize) {
    let (mut add, mut del) = (0, 0);
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            add += 1;
        } else if line.starts_with('-') {
            del += 1;
        }
    }
    (add, del)
}

pub fn parse_provider_diff(diff: &str) -> Vec<ChangedFile> {
    if diff.trim().is_empty() {
        return vec![];
    }
    let mut sections: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in diff.lines() {
        if line.starts_with("diff --git ") && !current.trim().is_empty() {
            sections.push(std::mem::take(&mut current));
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        sections.push(current);
    }

    let mut files = Vec::new();
    for section in sections {
        let mut old_path: Option<String> = None;
        let mut new_path: Option<String> = None;
        let mut additions = 0usize;
        let mut deletions = 0usize;
        let mut in_hunk = false;
        let mut change_type = "modified".to_owned();
        for line in section.lines() {
            if line.starts_with("@@") {
                in_hunk = true;
                continue;
            }
            if in_hunk {
                if line.starts_with('+') {
                    additions += 1;
                } else if line.starts_with('-') {
                    deletions += 1;
                }
                continue;
            }
            if line.starts_with("new file mode ") {
                change_type = "added".into();
            } else if line.starts_with("deleted file mode ") {
                change_type = "deleted".into();
            } else if let Some(rest) = line.strip_prefix("--- ") {
                old_path = Some(rest.split('\t').next().unwrap_or(rest).trim_matches('"').to_owned());
            } else if let Some(rest) = line.strip_prefix("+++ ") {
                new_path = Some(rest.split('\t').next().unwrap_or(rest).trim_matches('"').to_owned());
            } else if let Some(rest) = line.strip_prefix("rename to ") {
                new_path = Some(rest.trim_matches('"').to_owned());
            }
        }
        if old_path.as_deref() == Some("/dev/null") {
            change_type = "added".into();
        }
        if new_path.as_deref() == Some("/dev/null") {
            change_type = "deleted".into();
        }
        let path = new_path
            .filter(|p| p != "/dev/null")
            .or_else(|| old_path.filter(|p| p != "/dev/null"));
        let Some(mut path) = path else {
            continue;
        };
        if let Some(stripped) = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")) {
            path = stripped.to_owned();
        }
        files.push(ChangedFile {
            path,
            change_type,
            additions,
            deletions,
            diff: Some(section),
            comparison_unavailable: false,
        });
    }
    files
}

#[derive(Clone, Debug)]
pub enum DiffRow {
    Same(String),
    Removed(String),
    Added(String),
}

#[derive(Clone, Debug)]
pub struct TurnFileSummaryItem {
    pub path: String,
    pub additions: usize,
    pub deletions: usize,
    pub change_type: String,
}

/// Linear-time line delta estimator with zero O(m*n) DP matrix allocation.
pub fn fast_diff_counts(before: &str, after: &str) -> (usize, usize) {
    if before.is_empty() {
        return (after.lines().count(), 0);
    }
    if after.is_empty() {
        return (0, before.lines().count());
    }
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut prefix = 0;
    let min_len = old.len().min(new.len());
    while prefix < min_len && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < (min_len - prefix)
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];
    let mut freq: HashMap<&str, isize> = HashMap::with_capacity(old_mid.len());
    for &line in old_mid {
        *freq.entry(line).or_insert(0) += 1;
    }
    let mut additions = 0usize;
    for &line in new_mid {
        if let Some(c) = freq.get_mut(line)
            && *c > 0
        {
            *c -= 1;
        } else {
            additions += 1;
        }
    }
    let deletions: usize = freq.values().filter(|&&v| v > 0).map(|&v| v as usize).sum();
    (additions, deletions)
}

pub fn collect_turn_modified_files(
    projected: &[Option<ProjectedEvent>],
) -> HashMap<String, Vec<TurnFileSummaryItem>> {
    let mut by_run: HashMap<String, Vec<TurnFileSummaryItem>> = HashMap::new();
    let mut index_map: HashMap<(String, String), usize> = HashMap::new();

    let mut push_file = |run_id: &str, path: &str, add: usize, del: usize, change_type: &str| {
        let p = path.trim();
        if run_id.is_empty() || p.is_empty() {
            return;
        }
        let norm = p.replace('\\', "/");
        let key = (run_id.to_owned(), norm);
        let list = by_run.entry(run_id.to_owned()).or_default();
        if let Some(&idx) = index_map.get(&key) {
            list[idx].additions = list[idx].additions.saturating_add(add);
            list[idx].deletions = list[idx].deletions.saturating_add(del);
            if change_type == "deleted" {
                list[idx].change_type = "deleted".into();
            }
        } else {
            let idx = list.len();
            index_map.insert(key, idx);
            list.push(TurnFileSummaryItem {
                path: p.to_owned(),
                additions: add,
                deletions: del,
                change_type: change_type.to_owned(),
            });
        }
    };

    for ev in projected.iter().flatten() {
        let Some(run_id) = ev.run_id.as_deref().filter(|r| !r.is_empty()) else {
            continue;
        };
        match &ev.data {
            EventData::FileChange { files } => {
                for f in files {
                    push_file(run_id, &f.path, f.additions, f.deletions, &f.change_type);
                }
            }
            EventData::ToolActivity {
                tool_name,
                status,
                input,
                file_diff,
                ..
            } if *status != ToolStatus::Failed => {
                if let Some(diff) = file_diff {
                    let effective_path = diff
                        .path
                        .as_deref()
                        .filter(|p| !p.trim().is_empty())
                        .map(ToOwned::to_owned)
                        .or_else(|| tool_file_path(input.as_deref()));
                    if let Some(fp) = effective_path {
                        let (add, del) = fast_diff_counts(&diff.before, &diff.after);
                        let ct = match diff.operation.as_deref() {
                            Some("write" | "create" | "add") if diff.before.is_empty() => "added",
                            Some("delete" | "remove") => "deleted",
                            _ => "modified",
                        };
                        push_file(run_id, &fp, add, del, ct);
                    }
                } else {
                    let kind = tool_activity_kind(tool_name, input.as_deref());
                    if matches!(
                        kind,
                        ToolActivityKind::Edit | ToolActivityKind::Write | ToolActivityKind::Delete
                    ) && let Some(fp) = tool_file_path(input.as_deref())
                    {
                        let ct = match kind {
                            ToolActivityKind::Write => "added",
                            ToolActivityKind::Delete => "deleted",
                            _ => "modified",
                        };
                        push_file(run_id, &fp, 0, 0, ct);
                    }
                }
            }
            _ => {}
        }
    }
    by_run
}

pub fn diff_lines(before: &str, after: &str) -> Vec<DiffRow> {
    let old_lines: Vec<&str> = if before.is_empty() {
        vec![]
    } else {
        before.lines().collect()
    };
    let new_lines: Vec<&str> = if after.is_empty() {
        vec![]
    } else {
        after.lines().collect()
    };
    if old_lines.is_empty() {
        return new_lines
            .into_iter()
            .map(|l| DiffRow::Added(l.to_owned()))
            .collect();
    }
    if new_lines.is_empty() {
        return old_lines
            .into_iter()
            .map(|l| DiffRow::Removed(l.to_owned()))
            .collect();
    }
    let m = old_lines.len();
    let n = new_lines.len();
    if m.saturating_mul(n) > 200_000 {
        let mut out = Vec::with_capacity(m + n);
        out.extend(old_lines.into_iter().map(|l| DiffRow::Removed(l.to_owned())));
        out.extend(new_lines.into_iter().map(|l| DiffRow::Added(l.to_owned())));
        return out;
    }
    let w = n + 1;
    let mut dp = vec![0u32; (m + 1) * w];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * w + j] = if old_lines[i] == new_lines[j] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let mut rows = Vec::with_capacity(m + n);
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old_lines[i] == new_lines[j] {
            rows.push(DiffRow::Same(old_lines[i].to_owned()));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            rows.push(DiffRow::Removed(old_lines[i].to_owned()));
            i += 1;
        } else {
            rows.push(DiffRow::Added(new_lines[j].to_owned()));
            j += 1;
        }
    }
    while i < m {
        rows.push(DiffRow::Removed(old_lines[i].to_owned()));
        i += 1;
    }
    while j < n {
        rows.push(DiffRow::Added(new_lines[j].to_owned()));
        j += 1;
    }
    rows
}

// ---------------------------------------------------------------------------
// Session Error Presentation (renderer/src/lib/session-error-presentation.ts)
// ---------------------------------------------------------------------------

pub struct ErrorPresentation {
    pub title: String,
    pub description: String,
    pub stopped: bool,
    pub settings_page: Option<&'static str>,
    pub login_required: bool,
}

pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{001b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn session_error_presentation(
    code: &str,
    raw_message: &str,
    zh: bool,
    conn_name: Option<&str>,
    is_login_conn: bool,
) -> ErrorPresentation {
    let message = strip_ansi(raw_message);
    let lower = format!("{code} {message}").to_ascii_lowercase();
    let msg_lower = message.to_ascii_lowercase();

    if code == "PROVIDER_SESSION_LOST" || message.contains("trajectory not found:") {
        return ErrorPresentation {
            title: if zh { "无法继续此原生会话" } else { "Conversation unavailable" }.into(),
            description: if zh {
                "原生会话历史已失效或不存在，请新建一个会话继续。"
            } else {
                "The native conversation history is no longer available. Start a new conversation to continue."
            }
            .into(),
            stopped: false,
            settings_page: None,
            login_required: false,
        };
    }
    if code == "PROVIDER_FREE_QUOTA_EXHAUSTED" {
        return ErrorPresentation {
            title: if zh { "免费额度已用完" } else { "Free usage limit reached" }.into(),
            description: if zh {
                "当前 OpenCode 免费额度已耗尽，请切换账号或模型后重试。"
            } else {
                "The free quota is exhausted. Switch account or model and try again."
            }
            .into(),
            stopped: false,
            settings_page: Some("accounts"),
            login_required: false,
        };
    }
    let unauthorized = msg_lower.contains("401")
        || msg_lower.contains("unauthorized")
        || msg_lower.contains("unauthorised")
        || msg_lower.contains("invalid api key")
        || msg_lower.contains("invalid_api_key");
    let auth_required = lower.contains("agent_not_authenticated")
        || lower.contains("authentication required")
        || lower.contains("not logged in")
        || lower.contains("signed out")
        || lower.contains("token_expired")
        || lower.contains("token expired")
        || lower.contains("token has expired")
        || lower.contains("refresh_token_reused")
        || lower.contains("refresh_token_expired")
        || lower.contains("refresh_token_revoked")
        || lower.contains("invalid_grant")
        || (is_login_conn && unauthorized);
    if auth_required {
        let name = conn_name.unwrap_or(if zh { "当前账号" } else { "This account" });
        return ErrorPresentation {
            title: if zh { "账号登录已过期" } else { "Account signed out" }.into(),
            description: if zh {
                format!("{name} 的登录状态已失效，请前往供应商与账号重新登录。")
            } else {
                format!("{name} needs to sign in again in Providers & Accounts.")
            },
            stopped: false,
            settings_page: Some("accounts"),
            login_required: true,
        };
    }
    if code == "RUN_CANCELLED"
        || msg_lower.contains("cli process cancel")
        || msg_lower.contains("run was cancel")
    {
        return ErrorPresentation {
            title: if zh { "运行已停止" } else { "Run stopped" }.into(),
            description: if zh {
                "这次运行已被中止，可以继续执行或发送新消息。"
            } else {
                "This run was stopped. You can continue or send a new message."
            }
            .into(),
            stopped: true,
            settings_page: None,
            login_required: false,
        };
    }
    if unauthorized {
        return ErrorPresentation {
            title: if zh { "连接认证失败" } else { "Connection authentication failed" }.into(),
            description: if zh {
                "当前 API Key 或凭据无效，请前往供应商与账号检查配置。"
            } else {
                "The API key or credentials are invalid. Check Providers & Accounts."
            }
            .into(),
            stopped: false,
            settings_page: Some("accounts"),
            login_required: false,
        };
    }
    if code == "RUN_TIMEOUT" {
        return ErrorPresentation {
            title: if zh { "运行超时" } else { "Run timed out" }.into(),
            description: if zh {
                "本轮执行超过时限已自动中止，可以点击继续重试。"
            } else {
                "This run exceeded its time limit. Click Continue to retry."
            }
            .into(),
            stopped: false,
            settings_page: None,
            login_required: false,
        };
    }
    if msg_lower.contains("enoent")
        || msg_lower.contains("os error 2")
        || msg_lower.contains("os error 3")
        || message.contains("系统找不到指定的路径")
        || (msg_lower.contains("executable") && msg_lower.contains("not found"))
    {
        return ErrorPresentation {
            title: if zh { "运行环境不可用" } else { "Runtime unavailable" }.into(),
            description: if zh {
                "未找到对应的 CLI 可执行文件，请在 Harness 管理中检查路径配置。"
            } else {
                "The CLI executable could not be found. Check its path in Harness settings."
            }
            .into(),
            stopped: false,
            settings_page: Some("agents"),
            login_required: false,
        };
    }

    ErrorPresentation {
        title: if zh { "执行遇到问题" } else { "Something went wrong" }.into(),
        description: message.trim().to_owned(),
        stopped: false,
        settings_page: None,
        login_required: false,
    }
}

// ---------------------------------------------------------------------------
// Path / File Reference & Markdown Helpers
// ---------------------------------------------------------------------------

pub fn path_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn is_image_path(path: &str) -> bool {
    let ext = path_basename(path)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "svg" | "ico"
    )
}

pub fn is_known_file_extension(path: &str) -> bool {
    let ext = path_basename(path)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "mts"
            | "cts"
            | "css"
            | "scss"
            | "less"
            | "json"
            | "md"
            | "mdx"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "kt"
            | "kts"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "swift"
            | "vue"
            | "svelte"
            | "html"
            | "htm"
            | "xml"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "sql"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "bat"
            | "cmd"
            | "prisma"
            | "graphql"
            | "gql"
            | "proto"
            | "txt"
            | "log"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "avif"
            | "svg"
            | "ico"
            | "pptx"
            | "ppt"
            | "docx"
            | "doc"
            | "xlsx"
            | "xls"
            | "csv"
            | "tsv"
            | "pdf"
            | "zip"
            | "tar"
            | "gz"
            | "tgz"
            | "bz2"
            | "xz"
            | "7z"
            | "rar"
            | "exe"
            | "msi"
            | "dll"
            | "so"
            | "dylib"
            | "dmg"
            | "pkg"
            | "deb"
            | "rpm"
            | "apk"
            | "ipa"
            | "jar"
            | "war"
            | "whl"
            | "wasm"
            | "sqlite"
            | "sqlite3"
            | "db"
            | "mp4"
            | "mov"
            | "webm"
            | "mkv"
            | "avi"
            | "mp3"
            | "wav"
            | "ogg"
            | "m4a"
            | "flac"
            | "ttf"
            | "otf"
            | "woff"
            | "woff2"
            | "rtf"
            | "epub"
            | "patch"
            | "diff"
            | "env"
            | "lock"
            | "cfg"
            | "conf"
            | "properties"
    )
}

pub fn parse_file_reference(text: &str) -> Option<(String, Option<u32>)> {
    let mut val = text.trim();
    if val.is_empty() || val.contains("://") || val.chars().any(|c| matches!(c, '*' | '?' | '"' | '<' | '>' | '|') || c.is_whitespace()) {
        return None;
    }
    let mut line = None;
    if let Some((head, tail)) = val.rsplit_once(':') {
        if head.len() > 1 {
            let num_part = tail.split('-').next().unwrap_or(tail);
            if !num_part.is_empty() && num_part.chars().all(|c| c.is_ascii_digit()) {
                line = num_part.parse().ok();
                val = head;
            }
        }
    }
    let cleaned = val.trim_end_matches(['.', ',', ';']);
    let cleaned = cleaned
        .strip_prefix("./")
        .or_else(|| cleaned.strip_prefix(".\\"))
        .unwrap_or(cleaned);
    let has_sep = cleaned.contains('/') || cleaned.contains('\\');
    let has_any_ext = has_sep && {
        let base = cleaned.rsplit(['/', '\\']).next().unwrap_or("");
        base.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 16
                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
                && ext.bytes().any(|b| b.is_ascii_alphabetic())
        })
    };
    if !is_known_file_extension(cleaned) && !has_any_ext {
        return None;
    }
    Some((cleaned.to_owned(), line))
}

pub const LOCAL_LINK_SCHEME: &str = "nautilo-local://";

/// Non-destructive Markdown normalization before passing to `rune_kit::Markdown`:
/// 1. Outside fenced code blocks and inline code spans:
///    - Separates immediately adjacent bold spans `**A****B**` by inserting a zero-width
///      space between the closing `**` and opening `**` (`**\u{200B}**`) so CommonMark
///      Rule 9/10 never renders the middle `****` as literal asterisks.
///    - Wraps Windows drive/UNC paths in `[label](D:\foo\bar.rs)` with `nautilo-local://`
///      so the Markdown parser does not discard `D:` as an unknown URL scheme.
pub fn prepare_markdown_source(source: &str) -> String {
    if !source.contains("****") && !source.contains("](") {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len() + 16);
    let mut in_fence: Option<(char, usize)> = None;
    for (idx, line) in source.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if let Some((fch, flen)) = in_fence {
            out.push_str(line);
            let run = trimmed.chars().take_while(|&c| c == fch).count();
            if run >= flen && trimmed[run * fch.len_utf8()..].trim().is_empty() {
                in_fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fch = trimmed.chars().next().unwrap();
            let flen = trimmed.chars().take_while(|&c| c == fch).count();
            in_fence = Some((fch, flen));
            out.push_str(line);
            continue;
        }
        out.push_str(&normalize_inline_line(line));
    }
    out
}

fn normalize_inline_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 8);
    let mut i = 0;
    let mut in_code: Option<usize> = None;

    while i < len {
        // Inline code spans stay verbatim
        if bytes[i] == b'`' {
            let start = i;
            while i < len && bytes[i] == b'`' {
                i += 1;
            }
            let count = i - start;
            out.push_str(&line[start..i]);
            match in_code {
                Some(n) if n == count => in_code = None,
                None => in_code = Some(count),
                _ => {}
            }
            continue;
        }
        if in_code.is_some() {
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        // Adjacent bold boundary `****` directly between two non-whitespace characters
        if i + 4 <= len && &bytes[i..i + 4] == b"****" {
            let prev_ok = i > 0
                && !line[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| c.is_whitespace() || c == '*');
            let next_ok = i + 4 < len
                && !line[i + 4..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || c == '*');
            if prev_ok && next_ok {
                out.push_str("**\u{200B}**");
                i += 4;
                continue;
            }
        }
        // Markdown links `[label](D:\path...)`, `[label](file:///...)`, and local image paths
        if bytes[i] == b']' && i + 1 < len && bytes[i + 1] == b'(' {
            if let Some(rel_end) = line[i + 2..].find(')') {
                let dest = line[i + 2..i + 2 + rel_end].trim();
                let raw = dest.trim_start_matches('<').trim_end_matches('>');
                let is_win = (raw.len() >= 3
                    && raw.as_bytes()[0].is_ascii_alphabetic()
                    && raw.as_bytes()[1] == b':'
                    && matches!(raw.as_bytes()[2], b'\\' | b'/'))
                    || raw.starts_with("\\\\");
                let mut local: Option<String> = None;
                if let Some((path, line)) = decode_file_url(raw) {
                    let target = match line {
                        Some(ln) => format!("{path}:{ln}"),
                        None => path,
                    };
                    local = Some(target);
                } else if is_win {
                    local = Some(raw.to_owned());
                } else {
                    let has_scheme = raw.split_once(':').is_some_and(|(s, _)| {
                        !s.is_empty()
                            && s.as_bytes()[0].is_ascii_alphabetic()
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
                    });
                    let is_net_path = raw.starts_with("//") || raw.starts_with("\\\\");
                    if !raw.is_empty() && !raw.starts_with('#') && !has_scheme && !is_net_path {
                        local = Some(percent_decode_once(raw));
                    }
                }
                if let Some(resolved) = local {
                    out.push_str("](");
                    out.push_str(LOCAL_LINK_SCHEME);
                    for b in resolved.bytes() {
                        if b.is_ascii_alphanumeric()
                            || matches!(b, b'-' | b'_' | b'.' | b'/' | b'~')
                        {
                            out.push(b as char);
                        } else {
                            out.push_str(&format!("%{b:02X}"));
                        }
                    }
                    out.push(')');
                    i = i + 2 + rel_end + 1;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn decode_file_url(raw: &str) -> Option<(String, Option<usize>)> {
    if !raw
        .as_bytes()
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file:"))
    {
        return None;
    }
    let uri = url::Url::parse(raw).ok()?;
    let host_ok = uri
        .host_str()
        .is_none_or(|h| h.eq_ignore_ascii_case("localhost"));
    if !host_ok {
        return None;
    }
    let p = uri.path();
    let stripped = if p.len() >= 4
        && p.as_bytes()[0] == b'/'
        && p.as_bytes()[1].is_ascii_alphabetic()
        && p.as_bytes()[2] == b':'
        && matches!(p.as_bytes()[3], b'/' | b'\\')
    {
        &p[1..]
    } else {
        p
    };
    let decoded = percent_decode_once(stripped);
    if decoded.is_empty() {
        return None;
    }
    let line = uri.fragment().and_then(|frag| {
        let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
        let digits = rest.split(['-', ':', ',']).next().unwrap_or(rest);
        digits.parse::<usize>().ok().filter(|&n| n > 0)
    });
    Some((decoded, line))
}

pub fn percent_decode_once(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

pub fn decode_local_link(href: &str) -> Option<String> {
    let encoded = href.strip_prefix(LOCAL_LINK_SCHEME)?;
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

pub fn format_duration(ms: u64, zh: bool) -> String {
    let sec = ms / 1000;
    if sec == 0 {
        return if zh { "不到1秒" } else { "less than 1s" }.into();
    }
    let h = sec / 3600;
    let m = (sec / 60) % 60;
    let s = sec % 60;
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(if zh { format!("{h}小时") } else { format!("{h}h") });
    }
    if m > 0 {
        parts.push(if zh { format!("{m}分") } else { format!("{m}m") });
    }
    if s > 0 || parts.is_empty() {
        parts.push(if zh { format!("{s}秒") } else { format!("{s}s") });
    }
    if zh { parts.join("") } else { parts.join(" ") }
}

pub fn format_elapsed_clock(ms: u64, zh: bool) -> String {
    let sec = ms / 1000;
    if zh {
        if sec == 0 {
            "0秒".into()
        } else {
            format_duration(ms, true)
        }
    } else if sec < 60 {
        format!("{sec}s")
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}

pub fn format_timestamp_short(ts: &str) -> String {
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(ts) else {
        return ts.to_owned();
    };
    let local = crate::settings_api::local_time(dt.with_timezone(&chrono::Utc));
    local.format("%m-%d %H:%M").to_string()
}

pub fn compact_cwd(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let parts: Vec<&str> = norm.trim_end_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 2 {
        norm
    } else {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn file_changed_and_interaction_project_to_structured_events_without_raw_protocol_strings() {
        let fc_block = json!({
            "seq": 1,
            "runId": "r1",
            "blockId": "b-fc",
            "kind": "notice",
            "status": "completed",
            "sealed": true,
            "content": {
                "type": "file.changed",
                "payload": {
                    "files": [
                        {"path": "D:\\Nautilo\\src\\main.rs", "changeType": "modified", "additions": 12, "deletions": 3}
                    ]
                }
            }
        });
        let fc = project_block(&fc_block).expect("file.changed should project");
        match fc.data {
            EventData::FileChange { files } => {
                assert_eq!(files.len(), 1);
                assert_eq!(files[0].path, "D:\\Nautilo\\src\\main.rs");
                assert_eq!(files[0].change_type, "modified");
                assert_eq!(files[0].additions, 12);
                assert_eq!(files[0].deletions, 3);
            }
            other => panic!("expected EventData::FileChange, got {other:?}"),
        }

        let inter_block = json!({
            "seq": 2,
            "runId": "r1",
            "blockId": "b-int",
            "kind": "interaction",
            "status": "resolved",
            "sealed": true,
            "content": {
                "type": "interaction.requested",
                "payload": {
                    "interaction": {
                        "id": "i1",
                        "kind": "approval",
                        "title": "运行命令",
                        "detail": "git status"
                    }
                }
            }
        });
        let inter = project_block(&inter_block).expect("interaction should project");
        match inter.data {
            EventData::Interaction { request, status } => {
                assert_eq!(status, "resolved");
                assert_eq!(str_at(&request, "title"), "运行命令");
                assert_eq!(str_at(&request, "kind"), "approval");
            }
            other => panic!("expected EventData::Interaction, got {other:?}"),
        }
    }

    #[test]
    fn tool_cluster_summary_matches_legacy_grouping_labels() {
        let cmd1 = EventData::Command {
            command: "git status".into(),
            cwd: None,
            status: ToolStatus::Done,
            exit_code: Some(0),
            output: String::new(),
            attempts: 1,
        };
        let cmd2 = EventData::Command {
            command: "git diff".into(),
            cwd: None,
            status: ToolStatus::Done,
            exit_code: Some(0),
            output: String::new(),
            attempts: 1,
        };
        let s = format_tool_cluster_summary(&[&cmd1, &cmd2], true);
        assert!(!s.standalone);
        assert_eq!(s.label, "运行了 2 条命令");
        assert_eq!(s.kind, ClusterKind::Command);

        let read1 = EventData::ToolActivity {
            tool_name: "read_file".into(),
            status: ToolStatus::Done,
            input: Some(r#"{"path":"a.rs"}"#.into()),
            output: None,
            file_diff: None,
            code_execution: None,
            subagent: None,
        };
        let edit1 = EventData::ToolActivity {
            tool_name: "edit_file".into(),
            status: ToolStatus::Done,
            input: Some(r#"{"path":"a.rs"}"#.into()),
            output: None,
            file_diff: None,
            code_execution: None,
            subagent: None,
        };
        let mixed = format_tool_cluster_summary(&[&read1, &edit1], true);
        assert!(!mixed.standalone);
        assert_eq!(mixed.label, "读取 1 个文件 · 编辑 1 个文件");
    }

    #[test]
    fn deduplicates_identical_consecutive_thinking_and_separates_process_from_final_answer() {
        let blocks = vec![
            json!({"seq":1,"runId":"r1","blockId":"u1","kind":"user_prompt","sealed":true,"content":{"text":"检查一下"}}),
            json!({"seq":2,"runId":"r1","blockId":"t1","kind":"thinking","sealed":true,"content":{"text":"先看代码"}}),
            json!({"seq":3,"runId":"r1","blockId":"t2","kind":"thinking","sealed":true,"content":{"text":"先看代码"}}),
            json!({"seq":4,"runId":"r1","blockId":"c1","kind":"tool_call","sealed":true,"status":"completed","content":{"payload":{"command":"ls"}}}),
            json!({"seq":5,"runId":"r1","blockId":"a1","kind":"assistant_text","sealed":true,"content":{"text":"最终回答"}}),
        ];
        let projected: Vec<Option<ProjectedEvent>> = blocks.iter().map(project_block).collect();
        let mut turns = HashMap::new();
        turns.insert(
            "r1".to_owned(),
            json!({"runId":"r1","status":"completed","durationMs":3200,"finalBlockId":"a1"}),
        );
        let entries = build_timeline_entries(&blocks, &projected, &turns);
        // Expected order: User Block, Summary, Process (with deduplicated thinking + cmd), Final Block
        assert_eq!(entries.len(), 4);
        assert!(matches!(entries[0], TimelineEntry::Block { block_idx: 0, .. }));
        assert!(matches!(
            entries[1],
            TimelineEntry::Summary {
                has_process: true,
                ..
            }
        ));
        match &entries[2] {
            TimelineEntry::Process {
                block_indices,
                live_tail,
                ..
            } => {
                assert!(!live_tail);
                // t2 duplicate must be deduplicated, leaving only [t1(1), c1(3)]
                assert_eq!(block_indices, &vec![1, 3]);
            }
            other => panic!("expected Process entry, got {other:?}"),
        }
        assert!(matches!(
            entries[3],
            TimelineEntry::Block {
                block_idx: 4,
                is_result: true
            }
        ));

        // Single-reply turn (no thinking/tool process) still gets a non-collapsible Summary
        let single_blocks = vec![
            json!({"seq":1,"runId":"rs","blockId":"us","kind":"user_prompt","sealed":true,"content":{"text":"你好"}}),
            json!({"seq":2,"runId":"rs","blockId":"as","kind":"assistant_text","sealed":true,"content":{"text":"你好！"}}),
        ];
        let single_proj: Vec<Option<ProjectedEvent>> = single_blocks.iter().map(project_block).collect();
        let mut single_turns = HashMap::new();
        single_turns.insert(
            "rs".to_owned(),
            json!({"runId":"rs","status":"completed","durationMs":1800,"finalBlockId":"as"}),
        );
        let single_entries = build_timeline_entries(&single_blocks, &single_proj, &single_turns);
        assert_eq!(single_entries.len(), 3);
        assert!(matches!(single_entries[0], TimelineEntry::Block { block_idx: 0, .. }));
        assert!(matches!(
            single_entries[1],
            TimelineEntry::Summary {
                has_process: false,
                ..
            }
        ));
        assert!(matches!(
            single_entries[2],
            TimelineEntry::Block {
                block_idx: 1,
                is_result: true
            }
        ));
    }

    #[test]
    fn markdown_cjk_and_adjacent_bold_never_leave_literal_asterisks() {
        let raw = "中文**（说明）**和**foo (bar)**中文以及**第一段****第二段**和`保留****代码`";
        let prepared = prepare_markdown_source(raw);
        assert!(prepared.contains("`保留****代码`"), "code span must stay untouched");
        assert!(!prepared.contains("第一段****第二段"), "adjacent bold markers should be separated");

        let pal = session_view::palette::pal(false);
        let kit = opencode_ui::palette::kit(&pal);
        let rendered = rune_kit::Markdown::new(&prepared)
            .style(rune_kit::MarkdownStyle::neutral(false))
            .build(&kit);
        fn collect_text(el: &rune::El, out: &mut String) {
            if let Some(t) = el.text.as_deref() {
                out.push_str(t.content.as_str());
            }
            for child in &el.children {
                collect_text(child, out);
            }
        }
        let mut plain = String::new();
        collect_text(&rendered, &mut plain);
        assert!(
            !plain.contains("（说明）**") && !plain.contains("**（说明）"),
            "CJK bold delimiters must be parsed, not shown literally: {plain:?}"
        );
        assert!(
            !plain.contains("第一段****第二段"),
            "adjacent bold markers must not leak as ****: {plain:?}"
        );
        assert!(plain.contains("（说明）"), "CJK bold text preserved: {plain:?}");
        assert!(plain.contains("foo (bar)"), "mixed bold text preserved: {plain:?}");
    }

    #[test]
    fn headless_session_timeline_renders_without_panic() {
        rune::ensure_el_hooks();
        let initial = json!({
            "catalog": {
                "projects": [{"id": "p1", "name": "Nautilo", "rootPath": "D:\\Nautilo", "sessions": [{"id": "s1", "title": "测试会话", "projectId": "p1", "agentInstanceId": "a1"}]}],
                "agents": [{"id": "a1", "enabled": true, "displayName": "Codex", "providerId": "codex"}]
            },
            "sessionId": "s1",
            "snapshot": {
                "revision": 1,
                "turns": [
                    {"runId": "r1", "status": "completed", "durationMs": 4200, "finalBlockId": "a1"},
                    {"runId": "r2", "status": "running"}
                ],
                "blocks": [
                    {"seq": 1, "runId": "r1", "blockId": "u1", "kind": "user_prompt", "sealed": true, "timestamp": "2026-12-20T01:00:00Z", "content": {"text": "检查时间线渲染"}},
                    {"seq": 2, "runId": "r1", "blockId": "t1", "kind": "thinking", "sealed": true, "timestamp": "2026-12-20T01:00:01Z", "content": {"text": "先看源码"}},
                    {"seq": 3, "runId": "r1", "blockId": "c1", "kind": "tool_call", "sealed": true, "status": "completed", "timestamp": "2026-12-20T01:00:02Z", "content": {"type": "command.finished", "payload": {"command": "git status", "exitCode": 0, "output": "On branch main"}}},
                    {"seq": 4, "runId": "r1", "blockId": "c2", "kind": "tool_call", "sealed": true, "status": "completed", "timestamp": "2026-12-20T01:00:03Z", "content": {"type": "command.finished", "payload": {"command": "git diff", "exitCode": 0}}},
                    {"seq": 5, "runId": "r1", "blockId": "fc1", "kind": "notice", "sealed": true, "status": "completed", "timestamp": "2026-12-20T01:00:04Z", "content": {"type": "file.changed", "payload": {"files": [{"path": "D:\\Nautilo\\src\\main.rs", "changeType": "modified", "additions": 3, "deletions": 1}]}}},
                    {"seq": 6, "runId": "r1", "blockId": "a1", "kind": "assistant_text", "sealed": true, "timestamp": "2026-12-20T01:00:05Z", "content": {"text": "中文**（说明）**和**第一段****第二段**\n\n```rust\nfn main() {}\n```"}},
                    {"seq": 7, "runId": "r2", "blockId": "u2", "kind": "user_prompt", "sealed": true, "timestamp": "2026-12-20T01:01:00Z", "content": {"text": "继续检查交互卡片"}},
                    {"seq": 8, "runId": "r2", "blockId": "int1", "kind": "interaction", "sealed": false, "status": "pending", "timestamp": "2026-12-20T01:01:01Z", "content": {"type": "interaction.requested", "payload": {"interaction": {"id": "iq1", "kind": "question", "title": "选择方案", "questions": [{"id": "q1", "question": "要继续吗？", "options": [{"label": "继续"}, {"label": "取消"}]}]}}}},
                    {"seq": 9, "runId": "r2", "blockId": "app1", "kind": "approval", "sealed": false, "status": "pending", "timestamp": "2026-12-20T01:01:02Z", "content": {"type": "approval.requested", "payload": {"approvalId": "ap1", "operation": "执行命令", "summary": "cargo test", "kind": "command"}}},
                    {"seq": 10, "runId": "r2", "blockId": "err1", "kind": "notice", "sealed": true, "timestamp": "2026-12-20T01:01:03Z", "content": {"type": "run.failed", "payload": {"code": "rate_limit", "message": "429 too many requests", "retryable": true}}}
                ]
            }
        });
        for dark in [false, true] {
            let mut state = crate::Desktop::from_initial(initial.clone(), true);
            state.dark = Some(dark);
            state.timeline_ui.toggle_turn("r1"); // exercise expanded TurnProcess + grouped commands!
            state.timeline_ui.open_search();
            state.timeline_ui.search_edit = rune::TextEdit::new("git status");
            state.timeline_ui.recompute_search(state.timeline.as_ref());
            assert!(
                !state.timeline_ui.search_matches.is_empty(),
                "Ctrl+F search must match command inside process turn"
            );
            state.pending = json!({
                "followUps": [
                    {"messageId": "fu-1", "text": "顺便跑一下单元测试"}
                ]
            });
            state.draft.editing_message = Some(("msg-u1".into(), "检查时间线渲染".into()));
            state.timeline_ui.open_context_menu(
                crate::ui::session_timeline::preview::ContextTarget::WebUrl {
                    url: "https://github.com/example/repo".into(),
                },
                320.0,
                220.0,
            );
            state.timeline_ui.set_pinned(false); // exercise back-to-bottom pill
            state.timeline_ui.preview_code_doc = opencode_code_view::CodeDocState::new(
                "D:\\Nautilo\\apps\\desktop\\src\\preload\\index.ts",
                "import { contextBridge } from \"electron\";\nexport interface AppInfo { name: string; }\n",
            );
            state.timeline_ui.open_file_preview(
                crate::ui::session_timeline::preview::FilePreviewState {
                    path: "D:\\Nautilo\\apps\\desktop\\src\\preload\\index.ts".into(),
                    name: "index.ts".into(),
                    line: Some(2),
                    kind: crate::ui::session_timeline::preview::PreviewKind::Code {
                        lang: "ts".into(),
                    },
                    text: Some("import { contextBridge } from \"electron\";\nexport interface AppInfo { name: string; }\n".into()),
                    error: None,
                    byte_size: 86,
                    truncated: false,
                    show_source: false,
                },
            );
            crate::ui::dock::open(&mut state, "panel/preview");
            let spec = rune::AppSpec {
                fonts: crate::desktop_fonts(),
                families: ("Inter", "OpenMono"),
                setup: Some(crate::setup),
                poll: Some(crate::poll),
                on_key: Some(crate::on_key),
                ..rune::AppSpec::new("test-timeline", (1280., 820.), || crate::Desktop::from_initial(json!({}), true), crate::ui::view)
            };
            let argv = vec![
                "--tree".to_string(),
                "--size".to_string(),
                "1280x820".to_string(),
                "--theme".to_string(),
                if dark { "dark" } else { "light" }.to_string(),
            ];
            if let Err(e) = rune::tooling::try_headless(
                rune::App::new(spec).with_state(state),
                rune::tooling::Args::parse_from(argv),
            ) {
                panic!("headless session timeline (dark={dark}) failed: {}", e.message());
            }
        }
    }

    #[test]
    fn portable_session_import_parses_json_and_markdown() {
        let json_raw = json!({
            "format": "nautilo.session.v1",
            "session": {"title": "架构重构"},
            "messages": [
                {"role": "user", "text": "先梳理模块边界"},
                {"role": "assistant", "text": "已完成边界梳理"}
            ]
        })
        .to_string();
        let (title, seed) = crate::session_port::parse_imported_session(
            std::path::Path::new("demo.nautilo-session.json"),
            &json_raw,
        );
        assert!(title.contains("架构重构"));
        assert!(seed.contains("[user]\n先梳理模块边界"));
        assert!(seed.contains("[assistant]\n已完成边界梳理"));

        let md_raw = "# 导出笔记\n\n## User\n你好\n";
        let (md_title, md_seed) = crate::session_port::parse_imported_session(
            std::path::Path::new("notes.md"),
            md_raw,
        );
        assert!(md_title.contains("导出笔记"));
        assert!(md_seed.contains("你好"));
    }

    #[test]
    fn active_run_elapsed_timer_uses_run_start_not_empty_assistant_timestamp() {
        let u = project_block(&json!({
            "seq": 1,
            "runId": "r-live",
            "blockId": "u1",
            "kind": "user_prompt",
            "sealed": true,
            "content": {"text": "hello", "createdAt": "2026-12-20T09:00:00Z"}
        }));
        // Streaming assistant_text blocks from nautilo-core carry no timestamp in content.
        let a = project_block(&json!({
            "seq": 2,
            "runId": "r-live",
            "blockId": "a1",
            "kind": "assistant_text",
            "sealed": false,
            "content": {"text": "正在输出..."}
        }));
        let events = vec![u, a];
        let start = chrono::DateTime::parse_from_rfc3339("2026-12-20T09:00:00Z")
            .unwrap()
            .timestamp_millis();
        let now = start + 14_000;
        let resolved = crate::ui::session_timeline::disclosure::resolve_run_start_ms(
            &events,
            Some("r-live"),
            Some(start + 13_000),
            now,
        );
        assert_eq!(resolved, start);
        assert_eq!((now - resolved) / 1000, 14);

        // When no block in active_run has a timestamp at all, fall back to client-recorded start.
        let no_ts = vec![project_block(&json!({
            "seq": 1,
            "runId": "r-native",
            "blockId": "t1",
            "kind": "thinking",
            "sealed": false,
            "content": {"text": "思考中"}
        }))];
        let fallback_start = now - 7_000;
        let resolved_fb = crate::ui::session_timeline::disclosure::resolve_run_start_ms(
            &no_ts,
            Some("r-native"),
            Some(fallback_start),
            now,
        );
        assert_eq!(resolved_fb, fallback_start);
    }

    #[test]
    fn antigravity_policy_and_quota_sync_work_in_rune() {
        let agy_agent = json!({"id":"a-agy","providerId":"antigravity","enabled":true,"baseArgs":[]});
        let codex_agent = json!({"id":"a-codex","providerId":"codex","enabled":true,"baseArgs":[]});
        let agy_conn = json!({"id":"c-agy","kind":"login","harness":"antigravity","enabled":true,"nativeLogin":true,"accountGateway":true});
        assert!(crate::native::compatible(&agy_agent, &agy_conn, false));
        assert!(!crate::native::compatible(&codex_agent, &agy_conn, true));
        assert!(!crate::native::compatible(&codex_agent, &agy_conn, false));
        assert!(!crate::settings_api::available(&agy_conn));

        // Direct-agent sessions that delegated a task to a team receive projectRunId,
        // but must NOT be misclassified as team-only sessions (composer must remain usable).
        let delegated_direct = json!({
            "id": "s1",
            "agentInstanceId": "a-agy",
            "teamId": "team-1",
            "projectRunId": "pr-1"
        });
        assert!(!crate::native::team(&delegated_direct));
        let pure_team = json!({
            "id": "s2",
            "teamId": "team-1",
            "projectRunId": "pr-1"
        });
        assert!(crate::native::team(&pure_team));
    }

    #[test]
    fn antigravity_tool_dedup_unconfirmed_and_native_plan_projection() {
        let mut tl = crate::timeline::Timeline::open(
            "s-agy",
            json!({
                "revision": 1,
                "turns": [
                    {"runId": "r1", "status": "cancelled", "finalBlockId": "f1"}
                ],
                "blocks": [
                    {"seq": 1, "runId": "r1", "blockId": "tc1", "kind": "tool_call", "status": "done", "sealed": true,
                     "content": {"type": "tool.finished", "payload": {"callId": "c1", "toolName": "read_file", "outputSummary": "ok"}}},
                    {"seq": 2, "runId": "r1", "blockId": "tc1_late", "kind": "late_result", "status": "running", "sealed": false,
                     "content": {"type": "tool.started", "payload": {"callId": "c1", "toolName": "read_file", "inputSummary": "{\"path\":\"a.rs\"}"}}},
                    {"seq": 3, "runId": "r1", "blockId": "tc2", "kind": "tool_call", "status": "running", "sealed": false,
                     "content": {"type": "tool.started", "payload": {"callId": "c2", "toolName": "run_cmd"}}},
                    {"seq": 4, "runId": "r1", "blockId": "p_native", "kind": "notice", "status": "done", "sealed": true,
                     "content": {"type": "provider.plan_updated", "payload": {"entries": [{"title": "Step A", "status": "done"}, {"title": "Step B", "status": "in_progress"}]}}},
                    {"seq": 5, "runId": "r1", "blockId": "p_tool", "kind": "tool_call", "status": "done", "sealed": true,
                     "content": {"type": "tool.finished", "payload": {"callId": "c3", "toolName": "Run update_steps", "inputSummary": "{\"steps\":[{\"title\":\"Stale\",\"status\":\"pending\"}]}"}}},
                    {"seq": 6, "runId": "r1", "blockId": "ua1", "kind": "user_append", "sealed": true,
                     "content": {"text": "follow up", "nativeSteer": "unconfirmed"}},
                    {"seq": 7, "runId": "r1", "blockId": "f1", "kind": "assistant_text", "sealed": true,
                     "content": {"text": "done"}}
                ]
            }),
        )
        .unwrap();
        tl.set_provider("antigravity");

        // tc1 absorbs tc1_late without losing done status; tc1_late becomes None
        assert!(tl.projected[1].is_none());
        match &tl.projected[0].as_ref().unwrap().data {
            EventData::ToolActivity { status, input, output, .. } => {
                assert_eq!(*status, ToolStatus::Done);
                assert_eq!(input.as_deref(), Some("{\"path\":\"a.rs\"}"));
                assert_eq!(output.as_deref(), Some("ok"));
            }
            other => panic!("expected ToolActivity, got {other:?}"),
        }
        // tc2 on cancelled turn becomes ToolUnconfirmed(stopped)
        match &tl.projected[2].as_ref().unwrap().data {
            EventData::ToolUnconfirmed { tool_name, state, .. } => {
                assert_eq!(tool_name, "run_cmd");
                assert_eq!(state, "stopped");
            }
            other => panic!("expected ToolUnconfirmed, got {other:?}"),
        }
        // Native plan wins over later Run update_steps and populates todo_items
        assert_eq!(
            tl.todo_items,
            vec![
                ("Step A".to_owned(), "done".to_owned()),
                ("Step B".to_owned(), "in_progress".to_owned()),
            ]
        );
        // user_append carries follow_up delivery state and is standalone (not folded into Process)
        match &tl.projected[5].as_ref().unwrap().data {
            EventData::Message { follow_up, .. } => {
                assert_eq!(follow_up.as_deref(), Some("unconfirmed"));
            }
            other => panic!("expected Message, got {other:?}"),
        }
        assert!(tl.entries.iter().any(|e| matches!(e, TimelineEntry::Block { block_idx: 5, .. })));
        // Neither plan block appears in visible entries
        assert!(!tl.entries.iter().any(|e| match e {
            TimelineEntry::Block { block_idx, .. } => *block_idx == 3 || *block_idx == 4,
            TimelineEntry::Process { block_indices, .. } => block_indices.contains(&3) || block_indices.contains(&4),
            _ => false,
        }));
    }

    #[test]
    fn team_runtime_tool_labels_and_markdown_local_image_links() {
        assert_eq!(
            tool_activity_label("mcp__nautilo-runtime__send_message", ToolStatus::Done, None, true, false),
            "已提交团队消息"
        );
        assert_eq!(
            tool_activity_label("Run mcp_nautilo_workflow_abc123_read_messages", ToolStatus::Running, None, false, false),
            "Checking team messages"
        );
        let prepared = prepare_markdown_source("![shot](file:///C:/Users/a/my%20pic.png) and [web](https://example.com/a.png)");
        assert!(prepared.contains("nautilo-local://C%3A/Users/a/my%20pic.png"));
        assert!(prepared.contains("https://example.com/a.png"));

        let zip_cmd = prepare_markdown_source(
            "更新 [deliver/Orbit-Summoner.zip](file:///D:/proj/deliver/Orbit-Summoner.zip) 与 [启动召唤师.cmd](启动召唤师.cmd) 和 [a.rs](file:///D:/proj/src/a.rs#L42-L50)",
        );
        assert!(zip_cmd.contains("nautilo-local://D%3A/proj/deliver/Orbit-Summoner.zip"));
        assert!(zip_cmd.contains("nautilo-local://D%3A/proj/src/a.rs%3A42"));
        assert!(zip_cmd.contains("nautilo-local://%E5%90%AF%E5%8A%A8%E5%8F%AC%E5%94%A4%E5%B8%88.cmd"));
        assert_eq!(
            parse_file_reference("deliver/Orbit-Summoner.zip"),
            Some(("deliver/Orbit-Summoner.zip".into(), None))
        );
        assert_eq!(
            parse_file_reference("启动召唤师.cmd"),
            Some(("启动召唤师.cmd".into(), None))
        );
        assert_eq!(
            parse_file_reference("deliver/assets/game.pak"),
            Some(("deliver/assets/game.pak".into(), None))
        );
        assert_eq!(
            parse_file_reference("models/weights.safetensors"),
            Some(("models/weights.safetensors".into(), None))
        );
        assert_eq!(parse_file_reference("self.state"), None);

        assert_eq!(
            tool_activity_label("Run update_steps", ToolStatus::Done, None, true, false),
            "已更新任务步骤"
        );
        assert_eq!(
            tool_activity_label(
                "Run mcp_nautilo-runtime_agenthub_delegate",
                ToolStatus::Running,
                Some(r#"{"memberName":"力工小G"}"#),
                true,
                false
            ),
            "正在委派子任务 · 力工小G"
        );
        assert!(is_uuid_like("74891879-87ab-4f41-9079-cf820814c73c"));
        assert!(!is_uuid_like("力工小G"));
        assert_eq!(
            reasoning_preview("第一句\n\n### 正在检查打包脚本\n---\n```"),
            "正在检查打包脚本"
        );
    }
}
