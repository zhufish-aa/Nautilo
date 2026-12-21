//! 1:1 Rust port of:
//! - features/timeline/ToolCallDetails.tsx + tool-call-details.css
//! - features/timeline/ToolFileDiffView.tsx
//! - features/timeline/BrowserActivity.tsx
//! - features/timeline/CodeExecutionCard.tsx + CodeExecutionCard.css
//! - features/timeline/WorkflowToolActivity.tsx + workflow-tool-activity.css
//! - CommandCard, ToolActivityCard, FileChangeCard from Timeline.tsx

use super::disclosure::{DisclosureSpec, process_disclosure, tool_activity_icon};
use super::markdown::open_timeline_file;
use super::tokens::*;
use crate::timeline_model::{
    ChangedFile, CodeCall, CodeExecution, DiffRow, ToolActivityKind, ToolFileDiff, ToolStatus,
    browser_step_label, browser_steps, code_call_title_summary, command_presentation, compact_cwd,
    diff_lines, first_text, is_browser_tool, parse_input_json, path_basename, str_at,
    tool_activity_kind, tool_activity_label, tool_command, tool_file_path,
    tool_file_path_from_name, tool_input_file_diff, tool_summary_hint, unwrap_structured_output,
    workflow_tool_action, workflow_tool_label,
};
use crate::ui::g;
use crate::Desktop;
use opencode_ui::{one_line::one_line, scroller::scroller};
use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};
use serde_json::Value;
use session_view::palette::Pal;

// ---------------------------------------------------------------------------
// Shared obsidian card chrome (tool-call-details.css)
// ---------------------------------------------------------------------------

fn tc_card(t: &DetailTokens, failed: bool, children: Vec<El>) -> El {
    let border = if failed {
        t.removed.alpha(0.32)
    } else {
        t.tc_line
    };
    col()
        .w_full()
        .min_w(0.0)
        .mt(2.0)
        .radius(11.0)
        .clip_soft(0.0)
        .border(1.0, border)
        .fill(t.tc_surface)
        .children(children)
}

fn tc_action_btn(
    s: &Desktop,
    t: &DetailTokens,
    tag: String,
    label_idle: &str,
    label_copied: &str,
    value_to_copy: String,
) -> El {
    let copied = s.timeline_ui.is_copied(&tag);
    row()
        .key(format!("tc-act-{tag}"))
        .role("button")
        .focusable(true)
        .h(22.0)
        .px(7.0)
        .gap(4.0)
        .center_y()
        .radius(5.0)
        .hover(t.ink.alpha(0.06))
        .hover_motion(HOVER_EASE, HOVER_EASE)
        .child(
            icon(if copied { &g::CHECK } else { &g::COPY }, 11.0).color(if copied {
                t.accent_emerald
            } else {
                t.ink_3
            }),
        )
        .child(
            text(if copied { label_copied } else { label_idle })
                .font(LABEL_11)
                .color(if copied { t.accent_emerald } else { t.ink_3 }),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            tx.copy(value_to_copy.clone());
            s.timeline_ui.mark_copied(tag.clone(), s.clock);
            tx.wake_at(s.clock + 1.55);
        })
}

fn tc_expand_btn(
    t: &DetailTokens,
    key: String,
    expanded: bool,
    zh: bool,
) -> El {
    let lbl = if expanded {
        if zh { "收起" } else { "Compact" }
    } else if zh {
        "展开全部"
    } else {
        "Expand"
    };
    row()
        .key(format!("tc-exp-{key}"))
        .role("button")
        .focusable(true)
        .h(22.0)
        .px(7.0)
        .gap(4.0)
        .center_y()
        .radius(5.0)
        .hover(t.ink.alpha(0.06))
        .hover_motion(HOVER_EASE, HOVER_EASE)
        .child(icon(if expanded { &g::MINIMIZE_2 } else { &g::MAXIMIZE_2 }, 11.0).color(t.ink_3))
        .child(text(lbl).font(LABEL_11).color(t.ink_3))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.timeline_ui.toggle_disclosure(&key, expanded);
            tx.animated();
        })
}

fn tc_meta_pill(t: &DetailTokens, label: String, help: Option<String>) -> El {
    let mut pill = row()
        .h(20.0)
        .px(7.0)
        .center_y()
        .radius(5.0)
        .border(1.0, t.tc_line)
        .fill(t.ink.alpha(0.025))
        .child(
            text(one_line(&label).into_owned())
                .font(MONO_105)
                .color(t.ink_3)
                .max_w(220.0)
                .truncate(),
        );
    if let Some(h) = help {
        pill = pill.help(h);
    }
    pill
}

fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.trim_end_matches('\n').lines().count()
}

fn try_pretty_json(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
        return None;
    }
    let v: Value = serde_json::from_str(trimmed).ok()?;
    serde_json::to_string_pretty(&v).ok()
}

// ---------------------------------------------------------------------------
// CommandCard & CommandDetails
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn command_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    command: &str,
    cwd: Option<&str>,
    status: ToolStatus,
    exit_code: Option<i64>,
    output: &str,
    attempts: u32,
    zh: bool,
) -> El {
    let (executor, summary) = command_presentation(command, None);
    let open = s.timeline_ui.is_open(&format!("cmd:{id}"), false);
    let label = if status == ToolStatus::Failed {
        if zh { "命令执行失败" } else { "Command failed" }
    } else if zh {
        "运行"
    } else if status == ToolStatus::Running {
        "Running"
    } else {
        "Ran"
    };
    let accessory = (attempts > 1).then(|| {
        let lbl = if zh {
            format!("{attempts} 次")
        } else {
            format!("{attempts} attempts")
        };
        text(lbl).font(LABEL_11).color(t.muted)
    });

    let body = open.then(|| {
        command_details(
            s,
            p,
            t,
            id,
            command,
            executor.as_deref(),
            cwd,
            None,
            (!output.is_empty()).then_some(output),
            exit_code,
            status == ToolStatus::Failed,
            zh,
        )
    });

    process_disclosure(DisclosureSpec {
        key: format!("cmd-{id}"),
        glyph: if status == ToolStatus::Failed {
            &g::ALERT_TRIANGLE
        } else {
            &g::TERMINAL
        },
        glyph_color: None,
        label: label.into(),
        label_color: None,
        label_weight: None,
        badge: executor,
        preview: None,
        preview_text: Some(summary),
        preview_title: Some(command.to_owned()),
        preview_mono: true,
        preview_color: None,
        retain_preview: true,
        accessory,
        open,
        running: status == ToolStatus::Running,
        failed: status == ToolStatus::Failed,
        reduced: s.reduce_motion,
        expandable: true,
        toggle_key: Some(format!("cmd:{id}")),
        body_rail: false,
        body,
        tokens: t,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn command_details(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    command: &str,
    shell: Option<&str>,
    cwd: Option<&str>,
    timeout_label: Option<&str>,
    output: Option<&str>,
    exit_code: Option<i64>,
    failed: bool,
    zh: bool,
) -> El {
    let unwrapped = output.map(unwrap_structured_output);
    let effective_exit = exit_code.or_else(|| unwrapped.as_ref().and_then(|(c, _)| *c));
    let effective_failed = failed || effective_exit.is_some_and(|c| c != 0);
    let effective_output: Option<String> = match (&unwrapped, output) {
        (Some((_, Some(clean))), _) => Some(clean.clone()),
        (_, Some(raw)) => Some(raw.to_owned()),
        _ => None,
    };

    let shell_lower = shell.unwrap_or("").to_ascii_lowercase();
    let is_ps = shell_lower.contains("pwsh")
        || shell_lower.contains("powershell")
        || command.contains("$env:")
        || command.contains("Get-ChildItem")
        || command.contains("Select-Object")
        || command.contains("Test-Path");
    let is_cmd = shell_lower == "cmd";
    let prompt_mark = if is_ps {
        "PS>"
    } else if is_cmd {
        "CMD>"
    } else {
        "$"
    };
    let shell_name = shell.unwrap_or(if is_ps { "pwsh" } else { "shell" });

    let shell_badge = row()
        .h(20.0)
        .px(7.0)
        .gap(5.0)
        .center_y()
        .radius(5.0)
        .border(1.0, if is_ps { t.accent_blue.alpha(0.32) } else { t.tc_line })
        .fill(if is_ps {
            t.accent_blue.alpha(0.09)
        } else {
            t.ink.alpha(0.04)
        })
        .child(
            icon(&g::TERMINAL, 11.0).color(if is_ps { t.accent_blue } else { t.ink_2 }),
        )
        .child(
            text(shell_name.to_owned())
                .font(MONO_11)
                .color(if is_ps { t.accent_blue } else { t.ink_2 }),
        );

    let mut header = row()
        .w_full()
        .min_h(32.0)
        .pl(11.0)
        .pr(8.0)
        .py(5.0)
        .center_y()
        .gap(6.0)
        .fill(t.tc_header)
        .child(shell_badge);

    if let Some(dir) = cwd {
        header = header.child(
            row()
                .h(20.0)
                .px(7.0)
                .gap(4.0)
                .center_y()
                .radius(5.0)
                .border(1.0, t.tc_line)
                .fill(t.ink.alpha(0.025))
                .help(dir.to_owned())
                .child(icon(&g::FOLDER, 11.0).color(t.ink_3).opacity(0.7))
                .child(
                    text(compact_cwd(dir))
                        .font(MONO_105)
                        .color(t.ink_3)
                        .max_w(200.0)
                        .truncate(),
                ),
        );
    }
    if let Some(to) = timeout_label {
        header = header.child(tc_meta_pill(t, to.to_owned(), None));
    }
    if let Some(code) = effective_exit {
        let bad = code != 0;
        let col = if bad { t.removed } else { t.accent_emerald };
        header = header.child(
            row()
                .h(20.0)
                .px(7.0)
                .center_y()
                .radius(5.0)
                .fill(col.alpha(0.11))
                .child(text(format!("exit {code}")).font(MONO_105).color(col)),
        );
    }
    header = header.child(el().grow(1.0)).child(tc_action_btn(
        s,
        t,
        format!("{id}:cmd"),
        if zh { "复制命令" } else { "Copy" },
        if zh { "已复制" } else { "Copied" },
        command.to_owned(),
    ));

    let cmd_bg = if t.dark {
        Color::BLACK.alpha(0.22)
    } else {
        Color::srgb(0x0f172a).alpha(0.015)
    };
    let cmd_line = row()
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(9.0)
        .gap(8.0)
        .fill(cmd_bg)
        .child(
            text(prompt_mark)
                .font(TextStyle::new(11.5, 600.0).mono().lh(19.2))
                .color(t.accent_blue)
                .opacity(0.85),
        )
        .child(
            text(command.to_owned())
                .font(MONO_12)
                .color(t.ink)
                .wrap()
                .selectable(true)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );

    let mut sections = vec![
        header,
        el().w_full().h(1.0).fill(t.tc_line),
        cmd_line,
    ];

    if let Some(out) = effective_output.as_deref().filter(|o| !o.is_empty()) {
        let lines = count_lines(out);
        let is_long = lines > 14;
        let exp_key = format!("cmd-out-exp:{id}");
        let expanded = s.timeline_ui.is_open(&exp_key, false);
        let tail_mode = effective_failed && !expanded && lines > 20;

        let mut subbar = row()
            .w_full()
            .min_h(28.0)
            .pl(12.0)
            .pr(8.0)
            .py(3.0)
            .center_y()
            .gap(6.0)
            .fill(t.tc_header)
            .child(
                text(if effective_failed {
                    if zh { "错误输出" } else { "Error output" }
                } else if zh {
                    "输出"
                } else {
                    "Output"
                })
                .font(LABEL_11)
                .color(if effective_failed { t.removed } else { t.ink_3 }),
            )
            .child(
                text(if tail_mode {
                    if zh {
                        format!("末尾 20 / {lines} 行")
                    } else {
                        format!("last 20 / {lines} lines")
                    }
                } else {
                    format!("{lines} {}", if zh { "行" } else { "lines" })
                })
                .font(MONO_105)
                .color(t.ink_3)
                .opacity(0.8),
            )
            .child(el().grow(1.0));
        if is_long {
            subbar = subbar.child(tc_expand_btn(t, exp_key, expanded, zh));
        }
        subbar = subbar.child(tc_action_btn(
            s,
            t,
            format!("{id}:out"),
            if effective_failed {
                if zh { "复制报错" } else { "Copy error" }
            } else if zh {
                "复制"
            } else {
                "Copy"
            },
            if zh { "已复制" } else { "Copied" },
            out.to_owned(),
        ));

        let displayed = if tail_mode {
            let all_lines: Vec<&str> = out.lines().collect();
            let keep = 20usize;
            let skipped = all_lines.len().saturating_sub(keep);
            let tail = all_lines[skipped..].join("\n");
            let notice = if zh {
                format!("… 已省略前 {skipped} 行，直接定位到末尾报错（点击右上角「展开」查看完整日志）…\n")
            } else {
                format!("… skipped first {skipped} lines; showing error tail (click Expand for full log) …\n")
            };
            format!("{notice}{tail}")
        } else if !expanded && out.len() > 24_000 {
            format!("{}…", out.chars().take(12_000).collect::<String>())
        } else {
            out.to_owned()
        };
        let pre = scroller(format!("cmd-out-{id}")).build::<Desktop>(
            p,
            col()
                .w_full()
                .max_h(if expanded { 620.0 } else { 248.0 })
                .min_h(0.0),
            col().w_full().px(12.0).py(9.0).child(
                text(displayed)
                    .font(MONO_12)
                    .color(t.ink_2)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            ),
        );
        sections.push(el().w_full().h(1.0).fill(t.tc_line));
        sections.push(subbar);
        sections.push(el().w_full().h(1.0).fill(t.tc_line.alpha(0.75)));
        sections.push(pre);
    }

    tc_card(t, effective_failed, sections)
}

// ---------------------------------------------------------------------------
// ToolActivityCard (dispatches Browser / Workflow / PTC / FileDiff / Read / Command / Generic)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn tool_activity_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    tool_name: &str,
    status: ToolStatus,
    input: Option<&str>,
    output: Option<&str>,
    file_diff: Option<&ToolFileDiff>,
    code_execution: Option<&CodeExecution>,
    zh: bool,
) -> El {
    if is_browser_tool(tool_name) {
        return browser_activity_card(s, p, t, id, tool_name, status, input, output, zh);
    }
    if let Some(action) = workflow_tool_action(tool_name) {
        return workflow_tool_card(s, p, t, id, action, tool_name, status, input, output, zh);
    }
    if tool_name == "run_code" || code_execution.is_some() {
        return code_execution_card(s, p, t, id, status, input, output, code_execution, zh);
    }

    let derived_diff = file_diff
        .cloned()
        .or_else(|| tool_input_file_diff(tool_name, input));
    let counts = derived_diff.as_ref().map(|d| {
        let rows = diff_lines(&d.before, &d.after);
        let add = rows.iter().filter(|r| matches!(r, DiffRow::Added(_))).count();
        let del = rows.iter().filter(|r| matches!(r, DiffRow::Removed(_))).count();
        (add, del)
    });

    let kind = tool_activity_kind(tool_name, input);
    let path = if matches!(
        kind,
        ToolActivityKind::Read
            | ToolActivityKind::Write
            | ToolActivityKind::Edit
            | ToolActivityKind::Skill
    ) {
        derived_diff
            .as_ref()
            .and_then(|d| d.path.clone())
            .or_else(|| tool_file_path(input))
            .or_else(|| tool_file_path_from_name(tool_name))
    } else {
        None
    };

    let command = (kind == ToolActivityKind::Command)
        .then(|| tool_command(input))
        .flatten();
    let lower_tool = tool_name.to_ascii_lowercase();
    let shell_tool = if lower_tool.contains("powershell") || lower_tool.contains("pwsh") {
        Some("pwsh")
    } else if lower_tool.contains("bash") {
        Some("bash")
    } else if lower_tool.contains("cmd") {
        Some("cmd")
    } else {
        None
    };
    let cmd_info = command
        .as_deref()
        .map(|c| command_presentation(c, shell_tool));
    let executor = cmd_info.as_ref().and_then(|(ex, _)| ex.clone());
    let summary = tool_summary_hint(input)
        .or_else(|| cmd_info.as_ref().map(|(_, sum)| sum.clone()));

    let label = if command.is_some() {
        if status == ToolStatus::Failed {
            if zh { "命令执行失败" } else { "Command failed" }.into()
        } else if zh {
            "运行".into()
        } else {
            "Run".into()
        }
    } else {
        tool_activity_label(tool_name, status, input, zh, path.is_some())
    };

    let details_available = derived_diff.is_some() || input.is_some() || output.is_some();
    let open = details_available && s.timeline_ui.is_open(&format!("tool:{id}"), false);

    let preview_el = path.as_ref().map(|fp| {
        let display = path_basename(fp).to_owned();
        let full = fp.clone();
        let full_ctx = fp.clone();
        text(display)
            .font(STEP_FONT)
            .color(t.ink_3)
            .min_w(0.0)
            .shrink()
            .truncate()
            .help(full.clone())
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                open_timeline_file(s, &full, tx);
            })
            .on_secondary_press(move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                let resolved = super::markdown::resolve_path_against_project(s, &full_ctx);
                s.timeline_ui.open_context_menu(
                    super::preview::ContextTarget::LocalFile {
                        path: resolved,
                        line: None,
                    },
                    pos.x,
                    pos.y,
                );
                tx.animated();
            })
    });

    let accessory = match (counts, path.as_deref()) {
        (Some((add, del)), Some(fp)) => Some(
            row()
                .gap(6.0)
                .center_y()
                .child(text(format!("+{add}")).font(MONO_11).color(t.added))
                .child(text(format!("−{del}")).font(MONO_11).color(t.removed))
                .child(super::preview::file_quick_actions(
                    s,
                    t,
                    fp,
                    None,
                    &format!("ta-{id}"),
                    zh,
                )),
        ),
        (Some((add, del)), None) => Some(
            row()
                .gap(6.0)
                .center_y()
                .child(text(format!("+{add}")).font(MONO_11).color(t.added))
                .child(text(format!("−{del}")).font(MONO_11).color(t.removed)),
        ),
        (None, Some(fp)) => Some(super::preview::file_quick_actions(
            s,
            t,
            fp,
            None,
            &format!("ta-{id}"),
            zh,
        )),
        (None, None) => None,
    };

    let body = open.then(|| {
        tool_call_details(
            s,
            p,
            t,
            id,
            tool_name,
            kind,
            status,
            input,
            output,
            path.as_deref(),
            command.as_deref(),
            executor.as_deref(),
            derived_diff.as_ref(),
            zh,
        )
    });

    process_disclosure(DisclosureSpec {
        key: format!("tool-{id}"),
        glyph: if status == ToolStatus::Failed {
            &g::ALERT_TRIANGLE
        } else {
            tool_activity_icon(tool_name, input)
        },
        glyph_color: None,
        label,
        label_color: None,
        label_weight: None,
        badge: executor,
        preview: preview_el,
        preview_text: if path.is_some() { None } else { summary },
        preview_title: path.or(command),
        preview_mono: kind == ToolActivityKind::Command,
        preview_color: None,
        retain_preview: true,
        accessory,
        open,
        running: status == ToolStatus::Running,
        failed: status == ToolStatus::Failed,
        reduced: s.reduce_motion,
        expandable: details_available,
        toggle_key: details_available.then(|| format!("tool:{id}")),
        body_rail: false,
        body,
        tokens: t,
    })
}

#[allow(clippy::too_many_arguments)]
fn tool_call_details(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    tool_name: &str,
    kind: ToolActivityKind,
    status: ToolStatus,
    input: Option<&str>,
    output: Option<&str>,
    path: Option<&str>,
    command: Option<&str>,
    executor: Option<&str>,
    resolved_diff: Option<&ToolFileDiff>,
    zh: bool,
) -> El {
    let failed = status == ToolStatus::Failed;
    let parsed = parse_input_json(input, true);

    if let Some(diff) = resolved_diff {
        let mut children = vec![tool_file_diff_view(p, t, id, diff, zh)];
        if let Some(raw_in) = input.filter(|v| !v.trim().is_empty()) {
            let raw_key = format!("tool-raw-in:{id}");
            let raw_open = s.timeline_ui.is_open(&raw_key, false);
            let mut raw_row = row()
                .w_full()
                .px(12.0)
                .py(6.0)
                .gap(5.0)
                .center_y()
                .role("button")
                .focusable(true)
                .hover(t.hover)
                .child(
                    icon(
                        if raw_open {
                            &g::CHEVRON_DOWN
                        } else {
                            &g::CHEVRON_RIGHT
                        },
                        12.0,
                    )
                    .color(t.ink_3),
                )
                .child(
                    text(if zh { "原始参数" } else { "Raw arguments" })
                        .font(LABEL_11)
                        .color(t.ink_3),
                );
            let rk = raw_key.clone();
            raw_row = raw_row.on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.toggle_disclosure(&rk, raw_open);
                tx.animated();
            });
            children.push(el().w_full().h(1.0).fill(t.tc_line));
            children.push(raw_row);
            if raw_open {
                let pretty = try_pretty_json(raw_in).unwrap_or_else(|| raw_in.to_owned());
                children.push(
                    col().w_full().px(12.0).pb(9.0).child(
                        text(pretty)
                            .font(MONO_12)
                            .color(t.ink_2)
                            .wrap()
                            .selectable(true)
                            .w_full(),
                    ),
                );
            }
        }
        if let Some(out) = output.filter(|v| !v.is_empty()) {
            children.push(el().w_full().h(1.0).fill(t.tc_line));
            children.push(
                row()
                    .w_full()
                    .min_h(28.0)
                    .px(12.0)
                    .center_y()
                    .fill(t.tc_header)
                    .child(text(if zh { "返回结果" } else { "Result" }).font(LABEL_11).color(t.ink_3)),
            );
            children.push(
                col().w_full().px(12.0).py(9.0).child(
                    text(out.to_owned())
                        .font(MONO_12)
                        .color(t.ink_2)
                        .wrap()
                        .selectable(true)
                        .w_full(),
                ),
            );
        }
        return tc_card(t, failed, children);
    }

    if kind == ToolActivityKind::Command {
        if let Some(cmd) = command {
            let cwd = first_text(
                parsed.as_ref(),
                &[
                    "cwd",
                    "workdir",
                    "working_directory",
                    "workingDirectory",
                    "directory",
                ],
            );
            let timeout = parsed.as_ref().and_then(|m| {
                let ms = m
                    .get("timeoutMs")
                    .or_else(|| m.get("timeout_ms"))
                    .or_else(|| m.get("timeout"))
                    .and_then(Value::as_f64)?;
                if ms <= 0.0 {
                    return None;
                }
                Some(if ms >= 1000.0 {
                    format!("{:.1}s", ms / 1000.0)
                } else {
                    format!("{}ms", ms as u64)
                })
            });
            let lower = tool_name.to_ascii_lowercase();
            let shell = if lower.contains("powershell") || lower.contains("pwsh") {
                Some("pwsh")
            } else if lower.contains("bash") {
                Some("bash")
            } else if lower.contains("cmd") {
                Some("cmd")
            } else {
                executor
            };
            return command_details(
                s,
                p,
                t,
                id,
                cmd,
                shell,
                cwd.as_deref(),
                timeout.as_deref(),
                output,
                None,
                failed,
                zh,
            );
        }
    }

    if matches!(kind, ToolActivityKind::Read | ToolActivityKind::Skill)
        && (path.is_some() || output.is_some())
    {
        return file_read_details(s, p, t, id, tool_name, parsed.as_ref(), path, output, failed, zh);
    }

    generic_tool_details(s, p, t, id, kind, parsed.as_ref(), input, output, failed, zh)
}

#[allow(clippy::too_many_arguments)]
fn file_read_details(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    tool_name: &str,
    parsed: Option<&serde_json::Map<String, Value>>,
    path: Option<&str>,
    output: Option<&str>,
    failed: bool,
    zh: bool,
) -> El {
    let start_line = parsed
        .and_then(|m| {
            ["offset", "start_line", "startLine", "StartLine", "from"]
                .iter()
                .find_map(|k| m.get(*k)?.as_u64())
        })
        .unwrap_or(1) as usize;
    let limit = parsed.and_then(|m| {
        ["limit", "max_lines", "maxLines"]
            .iter()
            .find_map(|k| m.get(*k)?.as_u64())
    }) as Option<u64>;
    let end_line = parsed
        .and_then(|m| {
            ["end_line", "endLine", "EndLine", "to"]
                .iter()
                .find_map(|k| m.get(*k)?.as_u64())
        })
        .map(|n| n as usize)
        .or_else(|| limit.map(|l| start_line + l as usize - 1));
    let range_label = if let Some(end) = end_line {
        Some(format!("L{start_line}–{end}"))
    } else if start_line > 1 {
        Some(format!("L{start_line}+"))
    } else {
        None
    };

    let clean = output.unwrap_or("").trim_end_matches('\n');
    let lines: Vec<&str> = if clean.is_empty() {
        vec![]
    } else {
        clean.lines().collect()
    };
    let is_long = lines.len() > 16;
    let exp_key = format!("read-exp:{id}");
    let expanded = s.timeline_ui.is_open(&exp_key, false);

    let title_el = if let Some(fp) = path {
        let full = fp.to_owned();
        row()
            .gap(6.0)
            .center_y()
            .min_w(0.0)
            .grow(1.0)
            .shrink()
            .child(icon(&g::FILE_CODE2, 12.0).color(t.accent_blue).opacity(0.85))
            .child(
                text(fp.to_owned())
                    .font(TextStyle::new(11.5, 500.0).mono().lh(16.0))
                    .color(t.ink)
                    .min_w(0.0)
                    .shrink()
                    .truncate()
                    .help(full.clone())
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        open_timeline_file(s, &full, tx);
                    }),
            )
    } else {
        row()
            .gap(6.0)
            .center_y()
            .min_w(0.0)
            .grow(1.0)
            .shrink()
            .child(icon(&g::FILE_CODE2, 12.0).color(t.accent_blue).opacity(0.85))
            .child(
                text(tool_name.to_owned())
                    .font(TextStyle::new(11.5, 500.0).mono().lh(16.0))
                    .color(t.ink)
                    .truncate(),
            )
    };

    let mut header = row()
        .w_full()
        .min_h(32.0)
        .pl(11.0)
        .pr(8.0)
        .py(5.0)
        .center_y()
        .gap(6.0)
        .fill(t.tc_header)
        .child(title_el);

    if let Some(rl) = range_label {
        header = header.child(tc_meta_pill(t, rl, None));
    }
    if !lines.is_empty() {
        header = header.child(tc_meta_pill(
            t,
            format!("{} {}", lines.len(), if zh { "行" } else { "L" }),
            None,
        ));
    }
    if is_long {
        header = header.child(tc_expand_btn(t, exp_key, expanded, zh));
    }
    if let Some(out) = output.filter(|v| !v.is_empty()) {
        header = header.child(tc_action_btn(
            s,
            t,
            format!("{id}:read"),
            if zh { "复制" } else { "Copy" },
            if zh { "已复制" } else { "Copied" },
            out.to_owned(),
        ));
    }

    let mut sections = vec![header, el().w_full().h(1.0).fill(t.tc_line)];

    if !lines.is_empty() {
        let cap = if expanded { lines.len().min(600) } else { lines.len().min(80) };
        let mut table = col().w_full().py(6.0);
        for (idx, line) in lines.iter().take(cap).enumerate() {
            table = table.child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .hover(t.ink.alpha(0.03))
                    .child(
                        row()
                            .w(44.0)
                            .pr(10.0)
                            .pl(8.0)
                            .child(el().grow(1.0))
                            .child(
                                text(format!("{}", start_line + idx))
                                    .font(MONO_11)
                                    .color(t.ink_3)
                                    .opacity(0.5),
                            ),
                    )
                    .child(
                        text((*line).to_owned())
                            .font(MONO_12)
                            .color(t.ink_2)
                            .wrap()
                            .selectable(true)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .pr(12.0),
                    ),
            );
        }
        if lines.len() > cap {
            table = table.child(
                row().w_full().px(12.0).py(4.0).child(
                    text(if zh {
                        format!("… 其余 {} 行（点击上方展开或复制查看）", lines.len() - cap)
                    } else {
                        format!("… {} more lines", lines.len() - cap)
                    })
                    .font(LABEL_11)
                    .color(t.ink_3),
                ),
            );
        }
        sections.push(scroller(format!("read-scroll-{id}")).build::<Desktop>(
            p,
            col()
                .w_full()
                .max_h(if expanded { 640.0 } else { 260.0 })
                .min_h(0.0),
            table,
        ));
    } else if output.is_some() {
        sections.push(
            row().w_full().px(12.0).py(10.0).child(
                text(if zh { "（空文件）" } else { "(Empty file)" })
                    .font(LABEL_12)
                    .color(t.ink_3),
            ),
        );
    }

    tc_card(t, failed, sections)
}

#[allow(clippy::too_many_arguments)]
fn generic_tool_details(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    kind: ToolActivityKind,
    parsed: Option<&serde_json::Map<String, Value>>,
    input: Option<&str>,
    output: Option<&str>,
    failed: bool,
    zh: bool,
) -> El {
    let mut sections: Vec<El> = Vec::new();
    let header_icon = if kind == ToolActivityKind::Search {
        &g::SEARCH
    } else {
        &g::WRENCH
    };

    let param_entries: Vec<(&String, &Value)> = parsed
        .map(|m| {
            m.iter()
                .filter(|(_, v)| !v.is_null() && v.as_str() != Some(""))
                .collect()
        })
        .unwrap_or_default();

    if !param_entries.is_empty() {
        let mut h = row()
            .w_full()
            .min_h(32.0)
            .pl(11.0)
            .pr(8.0)
            .py(5.0)
            .center_y()
            .gap(6.0)
            .fill(t.tc_header)
            .child(
                row()
                    .h(20.0)
                    .px(7.0)
                    .gap(5.0)
                    .center_y()
                    .radius(5.0)
                    .border(1.0, t.tc_line)
                    .fill(t.ink.alpha(0.04))
                    .child(icon(header_icon, 11.0).color(t.ink_2))
                    .child(
                        text(if zh { "调用参数" } else { "Arguments" })
                            .font(MONO_11)
                            .color(t.ink_2),
                    ),
            )
            .child(el().grow(1.0));
        if let Some(raw_in) = input {
            h = h.child(tc_action_btn(
                s,
                t,
                format!("{id}:in"),
                if zh { "复制" } else { "Copy" },
                if zh { "已复制" } else { "Copied" },
                raw_in.to_owned(),
            ));
        }
        sections.push(h);
        sections.push(el().w_full().h(1.0).fill(t.tc_line));

        let mut grid = col().w_full().px(12.0).pt(6.0).pb(9.0).gap(6.0);
        for (k, v) in param_entries {
            let formatted = match v.as_str() {
                Some(s) => s.to_owned(),
                None => serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()),
            };
            let multiline = formatted.contains('\n') || formatted.len() > 84;
            if multiline {
                let capped = if formatted.len() > 4000 {
                    format!("{}…", formatted.chars().take(4000).collect::<String>())
                } else {
                    formatted
                };
                grid = grid.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text(k.clone()).font(MONO_11).color(t.ink_3))
                        .child(
                            col()
                                .w_full()
                                .px(9.0)
                                .py(6.0)
                                .radius(7.0)
                                .border(1.0, t.tc_line)
                                .fill(t.ink.alpha(0.025))
                                .child(
                                    text(capped)
                                        .font(MONO_12)
                                        .color(t.ink_2)
                                        .wrap()
                                        .selectable(true)
                                        .w_full(),
                                ),
                        ),
                );
            } else {
                grid = grid.child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(12.0)
                        .child(text(k.clone()).font(MONO_11).color(t.ink_3).min_w(84.0))
                        .child(
                            text(formatted)
                                .font(MONO_12)
                                .color(t.ink_2)
                                .wrap()
                                .selectable(true)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        ),
                );
            }
        }
        sections.push(grid);
    } else if let Some(raw_in) = input.filter(|v| !v.is_empty()) {
        sections.push(
            row()
                .w_full()
                .min_h(28.0)
                .pl(12.0)
                .pr(8.0)
                .center_y()
                .fill(t.tc_header)
                .child(text(if zh { "输入" } else { "Input" }).font(LABEL_11).color(t.ink_3))
                .child(el().grow(1.0))
                .child(tc_action_btn(
                    s,
                    t,
                    format!("{id}:in"),
                    if zh { "复制" } else { "Copy" },
                    if zh { "已复制" } else { "Copied" },
                    raw_in.to_owned(),
                )),
        );
        sections.push(el().w_full().h(1.0).fill(t.tc_line));
        sections.push(
            col().w_full().px(12.0).py(9.0).child(
                text(raw_in.to_owned())
                    .font(MONO_12)
                    .color(t.ink_2)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            ),
        );
    }

    if let Some(raw_out) = output.filter(|v| !v.is_empty()) {
        let (unwrapped_exit, unwrapped_text) = unwrap_structured_output(raw_out);
        let pretty = if unwrapped_text.is_none() {
            try_pretty_json(raw_out)
        } else {
            None
        };
        let display = unwrapped_text
            .as_deref()
            .or(pretty.as_deref())
            .unwrap_or(raw_out);
        let lines = count_lines(display);
        let is_long = lines > 14;
        let exp_key = format!("gen-out-exp:{id}");
        let expanded = s.timeline_ui.is_open(&exp_key, false);

        if !sections.is_empty() {
            sections.push(el().w_full().h(1.0).fill(t.tc_line));
        }
        let mut subbar = row()
            .w_full()
            .min_h(28.0)
            .pl(12.0)
            .pr(8.0)
            .py(3.0)
            .center_y()
            .gap(6.0)
            .fill(t.tc_header)
            .child(
                text(if zh { "返回结果" } else { "Output" })
                    .font(LABEL_11)
                    .color(t.ink_3),
            );
        if let Some(code) = unwrapped_exit {
            let col_c = if code != 0 { t.removed } else { t.accent_emerald };
            subbar = subbar.child(
                row()
                    .h(18.0)
                    .px(6.0)
                    .center_y()
                    .radius(4.0)
                    .fill(col_c.alpha(0.11))
                    .child(text(format!("exit {code}")).font(MONO_105).color(col_c)),
            );
        }
        subbar = subbar
            .child(
                text(format!("{lines} {}", if zh { "行" } else { "lines" }))
                    .font(MONO_105)
                    .color(t.ink_3)
                    .opacity(0.8),
            )
            .child(el().grow(1.0));
        if is_long {
            subbar = subbar.child(tc_expand_btn(t, exp_key, expanded, zh));
        }
        subbar = subbar.child(tc_action_btn(
            s,
            t,
            format!("{id}:out"),
            if zh { "复制" } else { "Copy" },
            if zh { "已复制" } else { "Copied" },
            display.to_owned(),
        ));
        sections.push(subbar);
        sections.push(el().w_full().h(1.0).fill(t.tc_line.alpha(0.75)));

        let truncated = if !expanded && display.len() > 24_000 {
            format!("{}…", display.chars().take(12_000).collect::<String>())
        } else {
            display.to_owned()
        };
        sections.push(scroller(format!("gen-out-{id}")).build::<Desktop>(
            p,
            col()
                .w_full()
                .max_h(if expanded { 620.0 } else { 224.0 })
                .min_h(0.0),
            col().w_full().px(12.0).py(9.0).child(
                text(truncated)
                    .font(MONO_12)
                    .color(t.ink_2)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            ),
        ));
    }

    tc_card(t, failed, sections)
}

// ---------------------------------------------------------------------------
// ToolFileDiffView & FileChangeCard
// ---------------------------------------------------------------------------

pub fn tool_file_diff_view(
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    diff: &ToolFileDiff,
    zh: bool,
) -> El {
    let rows = diff_lines(&diff.before, &diff.after);
    let removed = rows.iter().filter(|r| matches!(r, DiffRow::Removed(_))).count();
    let added = rows.iter().filter(|r| matches!(r, DiffRow::Added(_))).count();
    let title = if diff.operation.as_deref() == Some("write") {
        if zh { "写入内容" } else { "Written content" }
    } else if zh {
        "修改内容"
    } else {
        "Changes"
    };

    let mut header = row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .fill(t.tc_header)
        .child(text(title).font(LABEL_11).color(t.ink_2));
    if removed > 0 {
        header = header.child(text(format!("-{removed}")).font(MONO_11).color(t.removed));
    }
    header = header.child(text(format!("+{added}")).font(MONO_11).color(t.added));
    if diff.truncated {
        header = header.child(el().grow(1.0)).child(
            text(if zh {
                "内容过长，已截断"
            } else {
                "Long diff truncated"
            })
            .font(LABEL_11)
            .color(t.accent_amber),
        );
    }

    let mut list = col().w_full().py(4.0);
    for row_item in rows.iter().take(240) {
        let (sign, sign_color, bg, line_color, content) = match row_item {
            DiffRow::Same(s) => (" ", t.ink_3.alpha(0.5), Color::TRANSPARENT, t.ink_2.alpha(0.8), s.as_str()),
            DiffRow::Removed(s) => ("-", t.removed, t.removed.alpha(0.10), t.ink, s.as_str()),
            DiffRow::Added(s) => ("+", t.added, t.added.alpha(0.10), t.ink, s.as_str()),
        };
        list = list.child(
            row()
                .w_full()
                .min_w(0.0)
                .fill(bg)
                .child(
                    row()
                        .w(28.0)
                        .px(8.0)
                        .child(el().grow(1.0))
                        .child(text(sign).font(MONO_11).color(sign_color)),
                )
                .child(
                    text(content.to_owned())
                        .font(MONO_11)
                        .color(line_color)
                        .wrap()
                        .selectable(true)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pr(12.0),
                ),
        );
    }
    if rows.len() > 240 {
        list = list.child(
            row().w_full().px(12.0).py(6.0).child(
                text(if zh {
                    format!("… 其余 {} 行（可在右侧「审查 · 文件更改」查看完整 Diff）", rows.len() - 240)
                } else {
                    format!("… {} more rows", rows.len() - 240)
                })
                .font(LABEL_11)
                .color(t.ink_3),
            ),
        );
    }

    col()
        .w_full()
        .child(header)
        .child(el().w_full().h(1.0).fill(t.tc_line))
        .child(scroller(format!("diff-{id}")).build::<Desktop>(
            p,
            col().w_full().max_h(288.0).min_h(0.0),
            list,
        ))
}

pub fn file_change_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    files: &[ChangedFile],
    zh: bool,
) -> El {
    let mut stack = col().key(format!("fc-{id}")).w_full().min_w(0.0);
    for (idx, file) in files.iter().enumerate() {
        let fkey = format!("fc:{id}:{idx}");
        let open = s.timeline_ui.is_open(&fkey, false);
        let label = match (file.change_type.as_str(), zh) {
            ("added", true) => "已写入",
            ("added", false) => "Wrote",
            ("deleted", true) => "已删除",
            ("deleted", false) => "Deleted",
            (_, true) => "已编辑",
            (_, false) => "Edited",
        };
        let display = path_basename(&file.path).to_owned();
        let full_path = file.path.clone();
        let can_open = file.change_type != "deleted";
        let preview_el = if can_open {
            let fp = full_path.clone();
            let fp_ctx = full_path.clone();
            Some(
                text(display)
                    .font(STEP_FONT)
                    .color(t.ink_3)
                    .min_w(0.0)
                    .shrink()
                    .truncate()
                    .help(fp.clone())
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        open_timeline_file(s, &fp, tx);
                    })
                    .on_secondary_press(
                        move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                            let resolved =
                                super::markdown::resolve_path_against_project(s, &fp_ctx);
                            s.timeline_ui.open_context_menu(
                                super::preview::ContextTarget::LocalFile {
                                    path: resolved,
                                    line: None,
                                },
                                pos.x,
                                pos.y,
                            );
                            tx.animated();
                        },
                    ),
            )
        } else {
            None
        };
        let accessory = if !file.comparison_unavailable || can_open {
            let mut acc = row().gap(6.0).center_y();
            if !file.comparison_unavailable {
                acc = acc
                    .child(text(format!("+{}", file.additions)).font(MONO_11).color(t.added))
                    .child(text(format!("−{}", file.deletions)).font(MONO_11).color(t.removed));
            }
            if can_open {
                acc = acc.child(super::preview::file_quick_actions(
                    s,
                    t,
                    &full_path,
                    None,
                    &format!("fc-{id}-{idx}"),
                    zh,
                ));
            }
            Some(acc)
        } else {
            None
        };

        let body = open.then(|| {
            let mut box_children = Vec::new();
            if let Some(patch) = file.diff.as_deref().filter(|_| !file.comparison_unavailable) {
                box_children.push(render_unified_patch(p, t, &fkey, patch));
            } else {
                box_children.push(
                    col().w_full().padding(12.0).child(
                        text(if zh {
                            "这条记录没有可显示的差异。"
                        } else {
                            "No diff is available for this record."
                        })
                        .font(LABEL_12)
                        .color(t.ink_2),
                    ),
                );
            }
            if can_open {
                let fp = full_path.clone();
                box_children.push(
                    row()
                        .w_full()
                        .px(12.0)
                        .py(6.0)
                        .child(
                            text(if zh { "预览文件" } else { "Preview file" })
                                .font(LABEL_12)
                                .color(t.ink_3)
                                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                    open_timeline_file(s, &fp, tx);
                                }),
                        ),
                );
            }
            col()
                .w_full()
                .radius(9.0)
                .clip_soft(0.0)
                .border(1.0, t.border)
                .fill(t.surface)
                .children(box_children)
        });

        stack = stack.child(process_disclosure(DisclosureSpec {
            key: fkey.clone(),
            glyph: if file.change_type == "added" {
                &g::FILE_CODE2
            } else {
                &g::PENCIL
            },
            glyph_color: None,
            label: label.into(),
            label_color: None,
            label_weight: None,
            badge: None,
            preview: preview_el,
            preview_text: (!can_open).then(|| path_basename(&file.path).to_owned()),
            preview_title: Some(file.path.clone()),
            preview_mono: false,
            preview_color: None,
            retain_preview: true,
            accessory,
            open,
            running: false,
            failed: false,
            reduced: s.reduce_motion,
            expandable: true,
            toggle_key: Some(fkey),
            body_rail: false,
            body,
            tokens: t,
        }));
    }
    stack
}

fn render_unified_patch(p: &Pal, t: &DetailTokens, key: &str, patch: &str) -> El {
    let mut rows = col().w_full().py(4.0);
    for line in patch.lines().take(240) {
        let (bg, fg) = if line.starts_with("@@") {
            (t.header, t.accent_blue)
        } else if line.starts_with('+') && !line.starts_with("+++") {
            (t.added.alpha(0.10), t.added)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (t.removed.alpha(0.10), t.removed)
        } else {
            (Color::TRANSPARENT, t.ink_2)
        };
        rows = rows.child(
            row().w_full().px(10.0).py(1.0).fill(bg).child(
                text(line.to_owned())
                    .font(MONO_11)
                    .color(fg)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            ),
        );
    }
    scroller(format!("patch-{key}")).build::<Desktop>(
        p,
        col().w_full().max_h(320.0).min_h(0.0),
        rows,
    )
}

// ---------------------------------------------------------------------------
// BrowserActivity (features/timeline/BrowserActivity.tsx)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn browser_activity_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    tool_name: &str,
    status: ToolStatus,
    input: Option<&str>,
    output: Option<&str>,
    zh: bool,
) -> El {
    let (steps, top_err) = browser_steps(tool_name, input, output);
    let active = steps
        .iter()
        .find(|st| matches!(str_at(st, "status"), "failed" | "running"))
        .or_else(|| steps.first());
    let label = active
        .map(|st| browser_step_label(st, zh))
        .unwrap_or_else(|| if zh { "浏览网页" } else { "Browse page" }.into());
    let done = steps
        .iter()
        .filter(|st| str_at(st, "status") == "completed")
        .count();
    let accessory = (steps.len() > 1).then(|| {
        let txt = if status == ToolStatus::Running {
            format!("{done}/{}", steps.len())
        } else if zh {
            format!("{} 步", steps.len())
        } else {
            format!("{} steps", steps.len())
        };
        text(txt).font(MONO_11).color(t.muted)
    });

    let open_key = format!("browser:{id}");
    let open = s.timeline_ui.is_open(&open_key, false);
    let raw_key = format!("browser-raw:{id}");
    let show_raw = s.timeline_ui.is_open(&raw_key, false);

    let body = open.then(|| {
        let mut list = col().w_full().gap(4.0);
        for st in &steps {
            let st_status = str_at(st, "status");
            let glyph_el = match st_status {
                "completed" => icon(&g::CHECK, 13.0).color(t.added),
                "failed" => icon(&g::TRIANGLE_ALERT, 13.0).color(t.removed),
                "running" => el().size(9.0, 9.0).radius(4.5).fill(t.accent_blue),
                _ => icon(&g::CIRCLE, 11.0).color(t.ink_3),
            };
            let step_err = st["error"]["message"].as_str();
            let verified = st["verification"]["verified"] == true;
            let mut copy = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(browser_step_label(st, zh))
                        .font(STEP_FONT)
                        .color(t.ink_2)
                        .wrap(),
                );
            if let Some(err) = step_err {
                copy = copy.child(
                    text(err.to_owned())
                        .font(LABEL_12)
                        .color(t.removed)
                        .wrap()
                        .mt(2.0),
                );
            }
            let mut r = row()
                .w_full()
                .py(3.0)
                .gap(8.0)
                .child(el().pt(3.0).child(glyph_el))
                .child(copy);
            if verified {
                r = r.child(
                    text(if zh { "已验证" } else { "Verified" })
                        .font(LABEL_11)
                        .color(t.added),
                );
            }
            list = list.child(r);
        }
        if let Some(err) = top_err.filter(|_| !steps.iter().any(|st| st["error"]["message"].is_string())) {
            list = list.child(text(err).font(LABEL_12).color(t.removed).wrap().mt(4.0));
        }
        let rk = raw_key.clone();
        list = list.child(
            row().pt(4.0).child(
                text(if show_raw {
                    if zh { "收起原始数据" } else { "Hide raw data" }
                } else if zh {
                    "查看原始数据"
                } else {
                    "View raw data"
                })
                .font(LABEL_12)
                .color(t.ink_3)
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.toggle_disclosure(&rk, show_raw);
                    tx.animated();
                }),
            ),
        );
        if show_raw {
            let raw_text = output.or(input).unwrap_or("");
            list = list.child(scroller(format!("browser-raw-{id}")).build::<Desktop>(
                p,
                col()
                    .w_full()
                    .max_h(256.0)
                    .mt(4.0)
                    .radius(8.0)
                    .fill(t.panel_bg),
                col().w_full().padding(12.0).child(
                    text(raw_text.to_owned())
                        .font(MONO_12)
                        .color(t.ink_2)
                        .wrap()
                        .selectable(true)
                        .w_full(),
                ),
            ));
        }
        list
    });

    process_disclosure(DisclosureSpec {
        key: format!("browser-{id}"),
        glyph: if status == ToolStatus::Failed {
            &g::TRIANGLE_ALERT
        } else {
            &g::BROWSER_ACTIVITY
        },
        glyph_color: Some(if status == ToolStatus::Failed {
            t.removed
        } else {
            t.accent_blue
        }),
        label,
        label_color: None,
        label_weight: None,
        badge: None,
        preview: None,
        preview_text: None,
        preview_title: None,
        preview_mono: false,
        preview_color: None,
        retain_preview: false,
        accessory,
        open,
        running: status == ToolStatus::Running,
        failed: status == ToolStatus::Failed,
        reduced: s.reduce_motion,
        expandable: true,
        toggle_key: Some(open_key),
        body_rail: false,
        body,
        tokens: t,
    })
}

// ---------------------------------------------------------------------------
// CodeExecutionCard (features/timeline/CodeExecutionCard.tsx)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn code_execution_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    status: ToolStatus,
    input: Option<&str>,
    output: Option<&str>,
    code_exec: Option<&CodeExecution>,
    zh: bool,
) -> El {
    let parsed = parse_input_json(input, true);
    let code = parsed
        .as_ref()
        .and_then(|m| m.get("code")?.as_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| input.unwrap_or("").to_owned());
    let desc = first_text(parsed.as_ref(), &["description"])
        .or_else(|| code_exec.and_then(|ce| ce.description.clone()));
    let calls = code_exec.map(|ce| ce.calls.as_slice()).unwrap_or(&[]);

    let mut preview_parts = Vec::new();
    if let Some(d) = desc.as_deref().and_then(|s| s.lines().next()) {
        if !d.trim().is_empty() {
            preview_parts.push(d.trim().to_owned());
        }
    }
    if !calls.is_empty() {
        preview_parts.push(if zh {
            format!("{} 个工具", calls.len())
        } else {
            format!("{} tools", calls.len())
        });
    }
    if let Some(active) = calls
        .iter()
        .find(|c| c.status == ToolStatus::Running)
        .or_else(|| calls.last())
    {
        let (title, sum) = code_call_title_summary(active, zh);
        preview_parts.push(if sum.is_empty() { title } else { sum });
    }

    let open_key = format!("ptc:{id}");
    let open = s.timeline_ui.is_open(&open_key, false);

    let body = open.then(|| {
        let mut inner = Vec::new();
        if !calls.is_empty() {
            let mut call_list = col().w_full().px(10.0).py(8.0).gap(2.0);
            for (idx, call) in calls.iter().enumerate() {
                call_list = call_list.child(render_ptc_call(s, p, t, id, idx, call, zh));
            }
            inner.push(scroller(format!("ptc-calls-{id}")).build::<Desktop>(
                p,
                col().w_full().max_h(360.0).min_h(0.0),
                call_list,
            ));
        }
        if !code.trim().is_empty() {
            let src_key = format!("ptc-src:{id}");
            let src_open = s.timeline_ui.is_open(&src_key, false);
            if !inner.is_empty() {
                inner.push(el().w_full().h(1.0).fill(t.border));
            }
            let sk = src_key.clone();
            inner.push(
                row()
                    .w_full()
                    .px(12.0)
                    .py(7.0)
                    .gap(6.0)
                    .center_y()
                    .role("button")
                    .focusable(true)
                    .hover(t.hover)
                    .child(
                        icon(
                            if src_open {
                                &g::CHEVRON_DOWN
                            } else {
                                &g::CHEVRON_RIGHT
                            },
                            12.0,
                        )
                        .color(t.ink_3),
                    )
                    .child(
                        text(if zh { "源代码" } else { "Source code" })
                            .font(STEP_FONT_MED)
                            .color(t.ink_2),
                    )
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.timeline_ui.toggle_disclosure(&sk, src_open);
                        tx.animated();
                    }),
            );
            if src_open {
                let code_box = col()
                    .w_full()
                    .fill(t.ink.alpha(0.02))
                    .child(
                        row()
                            .w_full()
                            .px(12.0)
                            .py(5.0)
                            .center_y()
                            .child(text("JavaScript").font(LABEL_12).color(t.ink_3))
                            .child(el().grow(1.0))
                            .child(tc_action_btn(
                                s,
                                t,
                                format!("{id}:ptc-code"),
                                if zh { "复制代码" } else { "Copy code" },
                                if zh { "已复制" } else { "Copied" },
                                code.trim().to_owned(),
                            )),
                    )
                    .child(scroller(format!("ptc-code-{id}")).build::<Desktop>(
                        p,
                        col().w_full().max_h(240.0).min_h(0.0),
                        col().w_full().px(12.0).pb(12.0).child(
                            text(code.trim().to_owned())
                                .font(MONO_CODE)
                                .color(t.ink_2)
                                .wrap()
                                .selectable(true)
                                .w_full(),
                        ),
                    ));
                inner.push(code_box);
            }
        }
        if let Some(out) = output.filter(|v| !v.is_empty()) {
            if !inner.is_empty() {
                inner.push(el().w_full().h(1.0).fill(t.border));
            }
            inner.push(
                row()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(12.0)
                    .child(text(if zh { "输出" } else { "Output" }).font(STEP_FONT).color(t.ink_3))
                    .child(scroller(format!("ptc-out-{id}")).build::<Desktop>(
                        p,
                        col().grow(1.0).shrink().min_w(0.0).max_h(180.0),
                        text(out.to_owned())
                            .font(MONO_12)
                            .color(if status == ToolStatus::Failed {
                                t.removed
                            } else {
                                t.ink_2
                            })
                            .wrap()
                            .selectable(true)
                            .w_full(),
                    )),
            );
        }
        col()
            .w_full()
            .radius(8.0)
            .clip_soft(0.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .children(inner)
    });

    process_disclosure(DisclosureSpec {
        key: format!("ptc-{id}"),
        glyph: if status == ToolStatus::Failed {
            &g::ALERT_TRIANGLE
        } else {
            &g::CODE2
        },
        glyph_color: None,
        label: if zh { "执行代码" } else { "Run code" }.into(),
        label_color: None,
        label_weight: None,
        badge: None,
        preview: None,
        preview_text: (!preview_parts.is_empty()).then(|| preview_parts.join(" · ")),
        preview_title: None,
        preview_mono: false,
        preview_color: None,
        retain_preview: true,
        accessory: None,
        open,
        running: status == ToolStatus::Running,
        failed: status == ToolStatus::Failed,
        reduced: s.reduce_motion,
        expandable: true,
        toggle_key: Some(open_key),
        body_rail: false,
        body,
        tokens: t,
    })
}

fn render_ptc_call(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    parent_id: &str,
    idx: usize,
    call: &CodeCall,
    zh: bool,
) -> El {
    let (title, summary) = code_call_title_summary(call, zh);
    let key = format!("ptc-call:{parent_id}:{idx}:{}", call.call_id);
    let open = s.timeline_ui.is_open(&key, false);
    let input_str = call.input.as_ref().map(|v| {
        v.as_str()
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()))
    });
    let has_details = input_str.is_some() || call.output.is_some();
    let body = open.then(|| {
        let mut parts = Vec::new();
        if let Some(inp) = input_str.as_deref() {
            parts.push(
                col().w_full().px(10.0).py(8.0).child(
                    text(inp.to_owned())
                        .font(MONO_12)
                        .color(t.ink_2)
                        .wrap()
                        .selectable(true)
                        .w_full(),
                ),
            );
        }
        if let Some(out) = call.output.as_deref() {
            if !parts.is_empty() {
                parts.push(el().w_full().h(1.0).fill(t.border));
            }
            parts.push(scroller(format!("ptc-co-{key}")).build::<Desktop>(
                p,
                col().w_full().max_h(160.0),
                col().w_full().px(10.0).py(8.0).child(
                    text(out.to_owned())
                        .font(MONO_12)
                        .color(if call.status == ToolStatus::Failed {
                            t.removed
                        } else {
                            t.ink_2
                        })
                        .wrap()
                        .selectable(true)
                        .w_full(),
                ),
            ));
        }
        col()
            .w_full()
            .radius(8.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .children(parts)
    });

    process_disclosure(DisclosureSpec {
        key: key.clone(),
        glyph: if call.status == ToolStatus::Failed {
            &g::ALERT_TRIANGLE
        } else {
            tool_activity_icon(&call.name, input_str.as_deref())
        },
        glyph_color: None,
        label: title,
        label_color: None,
        label_weight: None,
        badge: None,
        preview: None,
        preview_text: (!summary.is_empty()).then_some(summary),
        preview_title: None,
        preview_mono: false,
        preview_color: None,
        retain_preview: true,
        accessory: None,
        open,
        running: call.status == ToolStatus::Running,
        failed: call.status == ToolStatus::Failed,
        reduced: s.reduce_motion,
        expandable: has_details,
        toggle_key: has_details.then_some(key),
        body_rail: false,
        body,
        tokens: t,
    })
}

// ---------------------------------------------------------------------------
// WorkflowToolActivity (features/timeline/WorkflowToolActivity.tsx)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn workflow_tool_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    id: &str,
    action: &str,
    tool_name: &str,
    status: ToolStatus,
    input: Option<&str>,
    output: Option<&str>,
    zh: bool,
) -> El {
    let args = parse_input_json(input, true);
    let resp = parse_input_json(output, false);
    let pending = resp.as_ref().is_some_and(|r| {
        r.get("status").and_then(Value::as_str) == Some("pending")
            || r.get("approvalRequired") == Some(&Value::Bool(true))
    });
    let accepted = resp
        .as_ref()
        .is_some_and(|r| r.get("accepted") == Some(&Value::Bool(true)));
    let failed = status == ToolStatus::Failed
        || resp.as_ref().is_some_and(|r| {
            (r.get("accepted") == Some(&Value::Bool(false)) && !pending)
                || r.get("isError") == Some(&Value::Bool(true))
                || r.get("success") == Some(&Value::Bool(false))
        });

    let (state_text, receipt_fg, receipt_bg) = if failed {
        (
            if zh { "未通过" } else { "Failed" },
            t.removed,
            t.removed.alpha(0.08),
        )
    } else if status == ToolStatus::Running {
        (
            if zh { "进行中" } else { "In progress" },
            t.accent_blue,
            t.accent_blue.alpha(0.08),
        )
    } else if pending {
        (
            if zh { "待审核" } else { "Awaiting review" },
            t.accent_blue,
            t.accent_blue.alpha(0.08),
        )
    } else if accepted {
        (
            if zh { "已接收" } else { "Accepted" },
            t.added,
            t.success_bg,
        )
    } else {
        (
            if zh { "已完成" } else { "Completed" },
            t.added,
            t.success_bg,
        )
    };

    let branch = first_text(args.as_ref(), &["branch", "outlet"]);
    let summary = first_text(args.as_ref(), &["summary", "note", "message"]);
    let preview_el = branch.map(|b| {
        row()
            .gap(7.0)
            .center_y()
            .child(icon(&g::ARROW_RIGHT, 13.0).color(t.muted))
            .child(
                row()
                    .px(6.0)
                    .h(20.0)
                    .gap(5.0)
                    .center_y()
                    .radius(5.0)
                    .border(1.0, t.border)
                    .fill(t.header)
                    .child(
                        text(if zh { "出口" } else { "Outlet" })
                            .font(TextStyle::new(10.0, 500.0).lh(14.0))
                            .color(t.muted),
                    )
                    .child(text(b).font(LABEL_12).color(t.ink)),
            )
    });

    let receipt = row()
        .px(6.0)
        .h(19.0)
        .center_y()
        .radius(5.0)
        .border(1.0, receipt_fg.alpha(0.22))
        .fill(receipt_bg)
        .child(text(state_text).font(LABEL_11).color(receipt_fg));

    let open_key = format!("wf-tool:{id}");
    let open = s.timeline_ui.is_open(&open_key, false);
    let raw_key = format!("wf-tool-raw:{id}");
    let raw_open = s.timeline_ui.is_open(&raw_key, false);

    let body = open.then(|| {
        let mut inner = col()
            .w_full()
            .px(12.0)
            .py(9.0)
            .gap(8.0)
            .radius(8.0)
            .border(1.0, t.border)
            .fill(t.surface);
        if let Some(sum) = summary {
            inner = inner.child(text(sum).font(STEP_FONT).color(t.ink_2).wrap());
        }
        let rk = raw_key.clone();
        inner = inner.child(
            row()
                .gap(5.0)
                .center_y()
                .role("button")
                .focusable(true)
                .child(
                    icon(
                        if raw_open {
                            &g::CHEVRON_DOWN
                        } else {
                            &g::CHEVRON_RIGHT
                        },
                        12.0,
                    )
                    .color(t.muted),
                )
                .child(
                    text(if zh { "技术详情" } else { "Technical details" })
                        .font(LABEL_12)
                        .color(t.muted),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.toggle_disclosure(&rk, raw_open);
                    tx.animated();
                }),
        );
        if raw_open {
            inner = inner.child(text(tool_name.to_owned()).font(MONO_11).color(t.ink_3));
            if let Some(inp) = input {
                inner = inner.child(scroller(format!("wfi-{id}")).build::<Desktop>(
                    p,
                    col().w_full().max_h(200.0).radius(5.0).fill(t.header),
                    col().w_full().px(9.0).py(7.0).child(
                        text(try_pretty_json(inp).unwrap_or_else(|| inp.to_owned()))
                            .font(MONO_11)
                            .color(t.ink_2)
                            .wrap()
                            .selectable(true)
                            .w_full(),
                    ),
                ));
            }
            if let Some(out) = output {
                inner = inner.child(scroller(format!("wfo-{id}")).build::<Desktop>(
                    p,
                    col().w_full().max_h(200.0).radius(5.0).fill(t.header),
                    col().w_full().px(9.0).py(7.0).child(
                        text(try_pretty_json(out).unwrap_or_else(|| out.to_owned()))
                            .font(MONO_11)
                            .color(t.ink_2)
                            .wrap()
                            .selectable(true)
                            .w_full(),
                    ),
                ));
            }
        }
        inner
    });

    process_disclosure(DisclosureSpec {
        key: format!("wft-{id}"),
        glyph: &g::WORKFLOW,
        glyph_color: Some(t.accent_blue),
        label: workflow_tool_label(action, zh).into(),
        label_color: Some(t.ink_2),
        label_weight: Some(550.0),
        badge: None,
        preview: preview_el,
        preview_text: None,
        preview_title: None,
        preview_mono: false,
        preview_color: None,
        retain_preview: true,
        accessory: Some(receipt),
        open,
        running: status == ToolStatus::Running,
        failed,
        reduced: s.reduce_motion,
        expandable: true,
        toggle_key: Some(open_key),
        body_rail: false,
        body,
        tokens: t,
    })
}
