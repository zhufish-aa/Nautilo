//! 1:1 Rust port of:
//! - features/timeline/ProcessDisclosure.tsx + ProcessDisclosure.css
//! - features/timeline/ToolStepGroup.tsx
//! - features/timeline/ToolActivityIcon.tsx
//! - features/timeline/ConversationTurnView.tsx
//! - features/sessions/RunActivityIndicator.tsx

use super::tokens::*;
use crate::timeline_model::{
    ClusterKind, EventData, ProjectedEvent, ToolActivityKind, ToolClusterSummary, ToolStatus,
    TurnSummary, format_duration, format_elapsed_clock, is_browser_tool, tool_activity_kind,
};
use crate::ui::g;
use crate::Desktop;
use opencode_ui::one_line::one_line;
use rune::{Color, El, Icon, Sequence, TextStyle, Tx, col, el, icon, row, text};
use std::f32::consts::FRAC_PI_2;

static ORBIT_ARC: Icon = Icon::svg(
    "nautilo-orbit-arc",
    r#"<svg viewBox="0 0 24 24" fill="none"><path d="M12 2a10 10 0 0 1 10 10" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/></svg>"#,
);

pub fn tool_activity_icon(name: &str, input: Option<&str>) -> &'static Icon {
    if is_browser_tool(name) {
        return &g::BROWSER_ACTIVITY;
    }
    match tool_activity_kind(name, input) {
        ToolActivityKind::Command => &g::TERMINAL,
        ToolActivityKind::Read => &g::FILE_TEXT,
        ToolActivityKind::Write => &g::FILE_PLUS_2,
        ToolActivityKind::Edit => &g::FILE_PEN_LINE,
        ToolActivityKind::Delete => &g::FILE_X,
        ToolActivityKind::Search => &g::SEARCH,
        ToolActivityKind::Mcp => &g::PLUG,
        ToolActivityKind::Skill => &g::BOOK_OPEN,
        ToolActivityKind::Web => &g::GLOBE,
        ToolActivityKind::Image => &g::IMAGE_ICON,
        ToolActivityKind::Code => &g::CODE2,
        ToolActivityKind::Question => &g::MESSAGE_CIRCLE_QUESTION,
        ToolActivityKind::Tool => &g::WRENCH,
    }
}

pub fn cluster_kind_icon(kind: ClusterKind) -> &'static Icon {
    match kind {
        ClusterKind::Read => &g::FILE_TEXT,
        ClusterKind::Edit => &g::FILE_PEN_LINE,
        ClusterKind::Write => &g::FILE_PLUS_2,
        ClusterKind::Delete => &g::FILE_X,
        ClusterKind::Command => &g::TERMINAL,
        ClusterKind::Browser => &g::BROWSER_ACTIVITY,
        ClusterKind::Web => &g::GLOBE,
        ClusterKind::Search => &g::SEARCH,
        ClusterKind::Agent => &g::BOT,
        ClusterKind::Mcp => &g::PLUG,
        ClusterKind::Tool => &g::WRENCH,
    }
}

pub struct DisclosureSpec<'a> {
    pub key: String,
    pub glyph: &'static Icon,
    pub glyph_color: Option<Color>,
    pub label: String,
    pub label_color: Option<Color>,
    pub label_weight: Option<f32>,
    pub badge: Option<String>,
    pub preview: Option<El>,
    pub preview_text: Option<String>,
    pub preview_title: Option<String>,
    pub preview_mono: bool,
    pub preview_color: Option<Color>,
    pub retain_preview: bool,
    pub accessory: Option<El>,
    pub open: bool,
    pub running: bool,
    pub failed: bool,
    pub reduced: bool,
    pub expandable: bool,
    pub toggle_key: Option<String>,
    pub body_rail: bool,
    pub body: Option<El>,
    pub tokens: &'a DetailTokens,
}

/// 1:1 implementation of ProcessDisclosure.tsx + ProcessDisclosure.css.
pub fn process_disclosure(spec: DisclosureSpec<'_>) -> El {
    let t = spec.tokens;
    let active = spec.running && !spec.failed;
    let row_ink = if spec.failed {
        t.removed
    } else if active {
        t.ink
    } else {
        t.ink_3
    };
    let icon_color = spec.glyph_color.unwrap_or_else(|| {
        if spec.failed {
            t.removed
        } else if active {
            t.accent_blue
        } else {
            row_ink
        }
    });

    // Leading 16x16 icon container with orbiting activity ring while running
    let mut leading = el().size(STEP_ICON_SIZE, STEP_ICON_SIZE).center();
    if active {
        leading = leading
            .child(icon(spec.glyph, 12.0).color(t.accent_blue))
            .child(
                el().size(20.0, 20.0)
                    .absolute(-2.0, -2.0)
                    .radius(10.0)
                    .border(1.25, t.accent_blue.alpha(0.22))
                    .inert(),
            );
        if !spec.reduced {
            leading = leading.child(
                icon(&ORBIT_ARC, 20.0)
                    .absolute(-2.0, -2.0)
                    .color(t.accent_blue)
                    .sequence(Sequence::new(ORBIT_1_5).repeating().fps(30.0))
                    .inert(),
            );
        }
    } else {
        leading = leading.child(icon(spec.glyph, 14.0).color(icon_color));
    }

    let show_preview = !spec.open || spec.retain_preview;
    let has_preview = show_preview
        && (spec.preview.is_some()
            || spec
                .preview_text
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()));

    let label_style = match spec.label_weight {
        Some(w) => TextStyle::new(13.0, w).lh(22.0),
        None => STEP_FONT,
    };
    let mut label_el = text(one_line(&spec.label).into_owned())
        .font(label_style)
        .color(spec.label_color.unwrap_or(row_ink));
    if !(has_preview && spec.label.chars().count() <= 16) {
        label_el = label_el
            .min_w(0.0)
            .shrink()
            .truncate()
            .help_when_truncated(spec.label.clone());
    }

    let mut header = row()
        .key(format!("pd-row-{}", spec.key))
        .w_full()
        .min_w(0.0)
        .min_h(STEP_HEIGHT)
        .px(STEP_INSET)
        .py(3.0)
        .center_y()
        .gap(STEP_GAP)
        .radius(7.0);

    if active {
        header = header.fill(t.accent_blue.alpha(0.055)).child(
            el().pin(Some(0.0), Some(6.0), None, Some(6.0))
                .w(2.0)
                .radius(1.0)
                .fill(t.accent_blue.alpha(0.78))
                .inert(),
        );
    }

    header = header.child(leading).child(label_el);

    if let Some(badge) = spec.badge {
        header = header.child(
            row()
                .px(6.0)
                .py(1.0)
                .radius(5.0)
                .border(1.0, t.border)
                .fill(t.badge)
                .child(text(badge).font(MONO_105).color(t.ink_2)),
        );
    }

    if show_preview {
        if let Some(preview_el) = spec.preview {
            header = header
                .child(text("·").font(STEP_FONT).color(t.muted))
                .child(preview_el);
        } else if let Some(preview_str) = spec.preview_text.filter(|s| !s.trim().is_empty()) {
            let p_font = if spec.preview_mono { MONO_12 } else { STEP_FONT };
            let p_color = spec.preview_color.unwrap_or(if spec.preview_mono {
                t.ink_2
            } else {
                t.ink_3
            });
            let tip = spec.preview_title.unwrap_or_else(|| preview_str.clone());
            header = header
                .child(text("·").font(STEP_FONT).color(t.muted))
                .child(
                    text(one_line(&preview_str).into_owned())
                        .font(p_font)
                        .color(p_color)
                        .min_w(0.0)
                        .shrink()
                        .truncate()
                        .help_when_truncated(tip),
                );
        }
    }

    if let Some(acc) = spec.accessory {
        header = header.child(acc);
    }

    if spec.expandable {
        let chev = icon(&g::CHEVRON_RIGHT, 13.0)
            .color(t.muted)
            .opacity(if spec.open { 1.0 } else { 0.72 })
            .icon_rotation(if spec.open { FRAC_PI_2 } else { 0.0 });
        let chev = if spec.reduced {
            chev
        } else {
            chev.motion(rune::Spring::new(0.22, 0.0))
        };
        header = header
            .child(el().grow(1.0))
            .child(chev)
            .role("button")
            .focusable(true)
            .expanded(spec.open)
            .hover(t.hover)
            .hover_motion(HOVER_EASE, HOVER_EASE);
        if let Some(tk) = spec.toggle_key {
            header = header.on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.toggle_disclosure(&tk, spec.open);
                // Manual detail inspection disengages auto-follow
                s.timeline_ui.set_pinned(false);
                tx.animated();
            });
        }
    }

    let mut wrapper = col().key(format!("pd-{}", spec.key)).w_full().min_w(0.0).child(header);

    if spec.open {
        if let Some(body) = spec.body {
            let body_wrap = if spec.body_rail {
                // ToolStepGroup rail: margin-inline-start: 14px, padding-left: 9px, border-left: 1px solid border
                row()
                    .w_full()
                    .min_w(0.0)
                    .pl(STEP_AXIS)
                    .child(el().w(1.0).h_full().fill(t.border))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .pl(9.0)
                            .child(body),
                    )
            } else {
                // Standard ProcessDisclosure body: padding: 4px 6px 10px 26px
                col()
                    .w_full()
                    .min_w(0.0)
                    .pt(4.0)
                    .pr(6.0)
                    .pb(10.0)
                    .pl(26.0)
                    .child(body)
            };
            let body_wrap = if spec.reduced {
                body_wrap
            } else {
                body_wrap.sequence(Sequence::new(CARD_ENTER).release())
            };
            wrapper = wrapper.child(body_wrap);
        }
    }

    wrapper
}

/// 1:1 implementation of ToolStepGroup.tsx.
pub fn tool_step_group(
    key: &str,
    summary: &ToolClusterSummary,
    open: bool,
    reduced: bool,
    zh: bool,
    t: &DetailTokens,
    children: Vec<El>,
) -> El {
    let accessory = (summary.failed > 0).then(|| {
        let label = if zh {
            format!("· {} 项失败", summary.failed)
        } else {
            format!("· {} failed", summary.failed)
        };
        text(label).font(LABEL_11).color(t.removed)
    });

    process_disclosure(DisclosureSpec {
        key: format!("group-{key}"),
        glyph: cluster_kind_icon(summary.kind),
        glyph_color: None,
        label: summary.label.clone(),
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
        running: summary.running,
        failed: false,
        reduced,
        expandable: true,
        toggle_key: Some(format!("group:{key}")),
        body_rail: true,
        body: Some(col().w_full().min_w(0.0).children(children)),
        tokens: t,
    })
}

/// 1:1 implementation of ConversationTurnView.tsx + conversation-details.css:360-378, 468-473.
pub fn conversation_turn_summary(
    turn: &TurnSummary,
    has_process: bool,
    expanded: bool,
    reduced: bool,
    zh: bool,
    t: &DetailTokens,
) -> Option<El> {
    if turn.status == "running" {
        return None;
    }
    let tone = match turn.status.as_str() {
        "cancelled" | "stopped" => "stopped",
        "failed" => "failed",
        _ => "completed",
    };
    let status_text = match (tone, zh) {
        ("stopped", true) => "已中断",
        ("stopped", false) => "Stopped",
        ("failed", true) => "执行异常",
        ("failed", false) => "Failed",
        (_, true) => "已完成",
        (_, false) => "Completed",
    };
    let label_str = match turn.duration_ms {
        Some(ms) => {
            let dur = format_duration(ms, zh);
            if zh {
                format!("{status_text}，用时 {dur}")
            } else {
                format!("{status_text} in {dur}")
            }
        }
        None => status_text.to_owned(),
    };
    let (glyph, icon_size, icon_color, circle_bg, text_color) = match tone {
        "completed" => (&g::CHECK, 12.0, t.added, t.success_bg, t.ink_3),
        "failed" => (
            &g::CIRCLE_ALERT,
            12.0,
            t.removed,
            Color::TRANSPARENT,
            t.removed,
        ),
        _ => (&g::SQUARE, 10.0, t.muted, Color::TRANSPARENT, t.ink_3),
    };

    let indicator = el()
        .size(STEP_ICON_SIZE, STEP_ICON_SIZE)
        .radius(8.0)
        .center()
        .fill(circle_bg)
        .child(icon(glyph, icon_size).color(icon_color));

    let effective_expanded = has_process && expanded;
    let header_pill = if has_process {
        let chev = icon(&g::CHEVRON_RIGHT, 12.0)
            .color(t.muted)
            .opacity(0.76)
            .icon_rotation(if expanded { FRAC_PI_2 } else { 0.0 });
        let chev = if reduced {
            chev
        } else {
            chev.motion(rune::Spring::new(0.22, 0.0))
        };
        let run_id = turn.run_id.clone();
        row()
            .key(format!("turn-toggle-{}", turn.run_id))
            .role("button")
            .focusable(true)
            .expanded(expanded)
            .label(label_str.clone())
            .help(if expanded {
                if zh { "收起过程" } else { "Collapse activity" }
            } else if zh {
                "展开过程"
            } else {
                "Show activity"
            })
            .min_h(28.0)
            .pl(STEP_INSET)
            .pr(9.0)
            .py(3.0)
            .gap(STEP_GAP)
            .center_y()
            .radius(14.0)
            .hover(t.hover)
            .hover_motion(HOVER_EASE, HOVER_EASE)
            .child(indicator)
            .child(text(label_str).font(TURN_SUMMARY_FONT).color(text_color))
            .child(chev)
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.toggle_turn(&run_id);
                s.timeline_ui.set_pinned(false);
                tx.animated();
            })
    } else {
        row()
            .key(format!("turn-static-{}", turn.run_id))
            .min_h(28.0)
            .pl(STEP_INSET)
            .pr(9.0)
            .py(3.0)
            .gap(STEP_GAP)
            .center_y()
            .child(indicator)
            .child(text(label_str).font(TURN_SUMMARY_FONT).color(text_color))
    };

    let mut summary_box = col()
        .key(format!("turn-summary-{}", turn.run_id))
        .w_full()
        .mt(4.0)
        .pb(if effective_expanded { 4.0 } else { 9.0 })
        .child(row().w_full().child(header_pill));
    if !effective_expanded {
        summary_box = summary_box.child(el().w_full().h(1.0).mt(4.0).fill(t.border));
    }
    Some(summary_box)
}

/// 1:1 implementation of RunActivityIndicator.tsx + conversation-details.css:379-467.
#[allow(clippy::too_many_arguments)]
pub fn run_activity_indicator(
    busy: bool,
    waiting_approval: bool,
    events: &[Option<ProjectedEvent>],
    active_run: Option<&str>,
    fallback_start_ms: Option<i64>,
    now_ms: i64,
    reduced: bool,
    zh: bool,
    t: &DetailTokens,
) -> Option<El> {
    if !busy && !waiting_approval {
        return None;
    }
    let working = busy && !waiting_approval;
    let latest = events
        .iter()
        .rev()
        .filter_map(Option::as_ref)
        .find(|ev| {
            !ev.background
                && (active_run.is_none() || ev.run_id.as_deref() == active_run)
                && matches!(
                    ev.data,
                    EventData::Message {
                        sender: crate::timeline_model::Sender::Agent,
                        ..
                    } | EventData::Activity { .. }
                        | EventData::Reasoning { .. }
                        | EventData::ToolActivity { .. }
                        | EventData::Command { .. }
                        | EventData::Verification { .. }
                        | EventData::Approval { .. }
                )
        });

    let label = if waiting_approval {
        if zh {
            "等待你的批准".to_owned()
        } else {
            "Waiting for your approval".to_owned()
        }
    } else if let Some(ev) = latest {
        progress_label(&ev.data, zh)
    } else if zh {
        "正在处理".to_owned()
    } else {
        "Working".to_owned()
    };

    let start_ms = resolve_run_start_ms(events, active_run, fallback_start_ms, now_ms);
    let elapsed_ms = (now_ms - start_ms).max(0) as u64;
    let elapsed = format_elapsed_clock(elapsed_ms, zh);

    let bg = if t.dark {
        Color::srgb(0x0e1119).alpha(0.88)
    } else {
        Color::WHITE.alpha(0.85)
    };
    let border_col = if waiting_approval {
        t.accent_amber.alpha(0.38)
    } else {
        t.border
    };
    let text_col = if waiting_approval {
        t.accent_amber
    } else {
        t.ink_2
    };

    let mut pill = row()
        .key("conversation-run-wait")
        .h(30.0)
        .pl(9.0)
        .pr(12.0)
        .center_y()
        .gap(8.0)
        .radius(15.0)
        .border(1.0, border_col)
        .fill(bg);

    if working {
        let mut core_dot = el().size(4.0, 4.0).radius(2.0).fill(t.accent_blue).opacity(0.75);
        if !reduced {
            core_dot = core_dot.sequence(Sequence::new(WAIT_CORE_BREATHE).repeating().fps(24.0));
        }
        let mut orbit = el()
            .size(15.0, 15.0)
            .radius(7.5)
            .center()
            .border(1.4, t.accent_blue.alpha(0.22))
            .child(core_dot);
        if !reduced {
            orbit = orbit.child(
                icon(&ORBIT_ARC, 15.0)
                    .absolute(0.0, 0.0)
                    .color(t.accent_blue)
                    .sequence(Sequence::new(ORBIT_1_15).repeating().fps(30.0))
                    .inert(),
            );
        }
        pill = pill.child(orbit);
    } else {
        pill = pill.child(icon(&g::ACTIVITY, 13.0).color(t.accent_amber));
    }

    pill = pill.child(
        text(label)
            .font(WAIT_FONT)
            .color(text_col)
            .min_w(0.0)
            .shrink()
            .truncate(),
    );

    if working {
        pill = pill
            .child(text("·").font(MONO_11).color(t.ink_3).opacity(0.5))
            .child(text(elapsed).font(MONO_11).color(t.ink_3));
    }

    let pill = if reduced {
        pill
    } else {
        pill.sequence(Sequence::new(WAIT_ENTER).release())
    };
    Some(row().w_full().pt(4.0).pb(2.0).child(pill))
}

fn progress_label(data: &EventData, zh: bool) -> String {
    match data {
        EventData::Reasoning { .. } => if zh { "正在思考" } else { "Thinking" }.into(),
        EventData::Command { status, .. } => {
            if *status == ToolStatus::Running {
                if zh { "正在运行命令" } else { "Running command" }.into()
            } else if zh {
                "正在处理"
            } else {
                "Working"
            }
            .into()
        }
        EventData::ToolActivity {
            tool_name,
            status,
            input,
            ..
        } => {
            if *status == ToolStatus::Running {
                crate::timeline_model::tool_activity_label(tool_name, *status, input.as_deref(), zh, false)
            } else if zh {
                "正在处理".to_owned()
            } else {
                "Working".to_owned()
            }
        }
        EventData::Message { .. } => if zh { "正在回复" } else { "Responding" }.into(),
        EventData::Approval { .. } => if zh { "等待批准" } else { "Waiting for approval" }.into(),
        EventData::Verification { .. } => if zh { "正在验收" } else { "Verifying" }.into(),
        EventData::Activity { phase, .. } => match (phase.as_str(), zh) {
            ("queued" | "provider_queued", true) => "排队中",
            ("queued" | "provider_queued", false) => "Queued",
            ("starting", true) => "正在启动",
            ("starting", false) => "Starting",
            ("thinking", true) => "正在思考",
            ("thinking", false) => "Thinking",
            ("responding", true) => "正在回复",
            ("responding", false) => "Responding",
            (_, true) => "正在处理",
            (_, false) => "Working",
        }
        .into(),
        _ => if zh { "正在处理" } else { "Working" }.into(),
    }
}

/// Resolve the start timestamp (ms) of the currently running turn:
/// 1. Earliest valid RFC3339 timestamp among all events belonging to `active_run`
///    (including `user_prompt` / `run.started` / `tool_call`, since streaming
///    `thinking` and `assistant_text` blocks carry no timestamp of their own).
/// 2. Client-side fallback recorded when `active_run` first became active.
/// 3. `now_ms` only when no earlier anchor exists.
pub(crate) fn resolve_run_start_ms(
    events: &[Option<ProjectedEvent>],
    active_run: Option<&str>,
    fallback_start_ms: Option<i64>,
    now_ms: i64,
) -> i64 {
    let run_earliest = events
        .iter()
        .filter_map(Option::as_ref)
        .filter(|ev| !ev.background && active_run.is_some_and(|r| ev.run_id.as_deref() == Some(r)))
        .filter_map(|ev| chrono::DateTime::parse_from_rfc3339(&ev.timestamp).ok())
        .map(|dt| dt.timestamp_millis())
        .min();
    run_earliest
        .or(fallback_start_ms)
        .unwrap_or(now_ms)
}
