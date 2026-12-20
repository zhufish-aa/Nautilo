//! Portable Session Export & Import Migration (.nautilo-session.json / .md).

use crate::timeline::{items, str_at};
use crate::timeline_model::{EventData, Sender};
use crate::{Action, Desktop};
use rune::{FileDialogOptions, TextEdit, Tx};
use serde_json::{Value, json};

pub fn export_session(s: &mut Desktop, tx: &mut Tx) {
    let Some(cur) = s.current().cloned() else {
        s.error = "当前没有可导出的会话。".into();
        return;
    };
    let Some(tl) = s.timeline.as_ref() else {
        s.error = "会话内容尚未加载完成。".into();
        return;
    };
    let title = str_at(&cur, "title").trim().to_owned();
    let safe_name: String = (if title.is_empty() { "nautilo-session" } else { &title })
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .take(48)
        .collect();

    let mut messages = Vec::new();
    let mut md = format!("# {}\n\n", if title.is_empty() { "Nautilo Session" } else { &title });
    md.push_str(&format!(
        "- Session ID: `{}`\n- Project ID: `{}`\n- Harness: `{}`\n- Model: `{}`\n\n---\n\n",
        s.session,
        str_at(&cur, "projectId"),
        str_at(&cur, "agentInstanceId"),
        str_at(&cur, "model"),
    ));

    for ev in tl.projected.iter().flatten() {
        match &ev.data {
            EventData::Message { sender, text, .. } => {
                if text.trim().is_empty() {
                    continue;
                }
                let role = match sender {
                    Sender::User => "user",
                    Sender::Agent => "assistant",
                    Sender::System => "system",
                };
                messages.push(json!({
                    "id": ev.id,
                    "role": role,
                    "timestamp": ev.timestamp,
                    "text": text,
                }));
                let heading = match sender {
                    Sender::User => "## User",
                    Sender::Agent => "## Assistant",
                    Sender::System => "## System",
                };
                md.push_str(&format!("{heading}\n\n{}\n\n", text.trim()));
            }
            EventData::Command {
                command,
                exit_code,
                output,
                ..
            } => {
                md.push_str(&format!(
                    "### Command: `{}` (exit {:?})\n\n",
                    command, exit_code
                ));
                if !output.trim().is_empty() {
                    let snip: String = output.chars().take(1200).collect();
                    md.push_str(&format!("```\n{}\n```\n\n", snip.trim()));
                }
            }
            EventData::FileChange { files } => {
                if !files.is_empty() {
                    md.push_str("### File Changes\n\n");
                    for f in files {
                        md.push_str(&format!(
                            "- `{}` ({}, +{} / -{})\n",
                            f.path, f.change_type, f.additions, f.deletions
                        ));
                    }
                    md.push('\n');
                }
            }
            _ => {}
        }
    }

    let exported_at = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let bundle = json!({
        "format": "nautilo.session.v1",
        "exportedAt": exported_at,
        "session": {
            "id": s.session,
            "title": title,
            "projectId": cur["projectId"],
            "agentInstanceId": cur["agentInstanceId"],
            "model": cur["model"],
        },
        "messages": messages,
        "markdown": md,
    });
    let json_text = serde_json::to_string_pretty(&bundle).unwrap_or_else(|_| bundle.to_string());
    let md_text = md;

    tx.save_file(
        FileDialogOptions {
            title: "导出可迁移会话 (.nautilo-session.json 或 .md)".into(),
            file_name: Some(format!("{safe_name}.nautilo-session.json")),
            ..Default::default()
        },
        move |s: &mut Desktop, result, _tx: &mut Tx| {
            match result {
                Ok(Some(path)) => {
                    let is_md = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
                    let content = if is_md { &md_text } else { &json_text };
                    match std::fs::write(&path, content) {
                        Ok(()) => {
                            s.status = format!("会话已导出到 {}", path.display());
                            s.error.clear();
                        }
                        Err(e) => s.error = format!("导出会话失败：{e}"),
                    }
                }
                Err(e) => s.error = format!("导出对话框失败：{e}"),
                Ok(None) => {}
            }
        },
    );
}

pub fn import_session(s: &mut Desktop, tx: &mut Tx) {
    let project_id = s
        .current()
        .map(|c| str_at(c, "projectId").to_owned())
        .or_else(|| s.new_project.clone())
        .or_else(|| {
            items(&s.catalog["projects"])
                .first()
                .map(|p| str_at(p, "id").to_owned())
        })
        .unwrap_or_default();
    let agent_id = s
        .current()
        .map(|c| str_at(c, "agentInstanceId").to_owned())
        .filter(|id| !id.is_empty())
        .or_else(|| (!s.new_agent.is_empty()).then(|| s.new_agent.clone()))
        .or_else(|| {
            items(&s.catalog["agents"])
                .iter()
                .find(|a| a["enabled"] == true)
                .map(|a| str_at(a, "id").to_owned())
        })
        .unwrap_or_default();
    if project_id.is_empty() || agent_id.is_empty() {
        s.error = "请先选择一个项目和可用 Harness 再导入会话。".into();
        return;
    }
    let source_sid = s.session.clone();
    tx.open_file(
        FileDialogOptions {
            title: "导入会话文件 (.nautilo-session.json / .md)".into(),
            ..Default::default()
        },
        move |s: &mut Desktop, result, tx: &mut Tx| {
            let Ok(Some(path)) = result else {
                if let Err(e) = result {
                    s.error = format!("打开导入文件失败：{e}");
                }
                return;
            };
            let raw = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) => {
                    s.error = format!("读取导入文件失败：{e}");
                    return;
                }
            };
            let (title, seed) = parse_imported_session(&path, &raw);
            if seed.trim().is_empty() {
                s.error = "导入文件内容为空，无法迁移会话。".into();
                return;
            }
            if s.headless {
                s.draft.edit = TextEdit::new(&seed);
                s.status = format!("已导入会话《{title}》上下文");
                tx.focus("prompt", false);
                return;
            }
            s.error.clear();
            s.command(
                Action::Fork(
                    seed,
                    format!("已导入会话《{title}》，迁移上下文已填入输入框，可直接发送继续"),
                ),
                "session.fork",
                json!({
                    "projectId": project_id,
                    "agentInstanceId": agent_id,
                    "sourceSessionId": source_sid,
                    "title": title,
                }),
            );
        },
    );
}

pub fn parse_imported_session(path: &std::path::Path, raw: &str) -> (String, String) {
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".nautilo-session").to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "导入的会话".into());

    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if v["format"] == "nautilo.session.v1" || v["messages"].is_array() {
            let title = str_at(&v["session"], "title").trim();
            let title = if title.is_empty() {
                format!("导入 · {fallback_title}")
            } else {
                format!("导入 · {title}")
            };
            let mut body = String::new();
            for msg in items(&v["messages"]) {
                let role = str_at(msg, "role");
                let text = str_at(msg, "text").trim();
                if !text.is_empty() {
                    body.push_str(&format!("[{role}]\n{text}\n\n"));
                }
            }
            if body.trim().is_empty() {
                body = str_at(&v, "markdown").to_owned();
            }
            return (title, build_import_prompt(&body));
        }
    }

    let first_heading = raw
        .lines()
        .find_map(|l| l.trim().strip_prefix("# ").map(str::trim))
        .filter(|s| !s.is_empty())
        .map(|s| format!("导入 · {s}"))
        .unwrap_or_else(|| format!("导入 · {fallback_title}"));
    (first_heading, build_import_prompt(raw))
}

fn build_import_prompt(transcript: &str) -> String {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let excerpt = if trimmed.chars().count() > 10_000 {
        let tail: String = trimmed
            .chars()
            .rev()
            .take(10_000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("...(已截断更早历史)...\n{tail}")
    } else {
        trimmed.to_owned()
    };
    format!(
        "以下是从外部/历史导出的会话迁移上下文，请先了解背景并等待或执行后续指令：\n\n{excerpt}\n\n---\n后续指令："
    )
}
