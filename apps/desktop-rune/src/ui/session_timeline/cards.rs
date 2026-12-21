//! 1:1 Rust port of all remaining legacy session timeline cards:
//! - MessageCard, ReasoningCard, ActivityLine, ArtifactCard, VerificationCard, GitMergeCard,
//!   PlannerDecisionCard, RecoveryDecisionCard, HandoffCard, ProviderUiCard, CheckpointReverted
//! - SessionErrorCard (features/timeline/SessionErrorCard.tsx + session-error.css)
//! - ManagedApprovalCard (features/timeline/ManagedApprovalCard.tsx + ManagedApprovalCard.css)
//! - InteractionCards (QuestionCard, ApprovalCard, PlanApprovalCard, PluginApprovalCard)
//! - SubagentGroup (features/timeline/DelegationCard.tsx + DelegationCard.css)
//! - DelegatedTaskCard (features/sessions/DelegatedTaskCard.tsx + delegated-task-card.css)
//! - WorkflowPlanCard (features/sessions/WorkflowPlanCard.tsx + workflow-plan.css)
//! - TodoGoalCard, ConversationNavigator, ImageLightbox

use super::disclosure::{DisclosureSpec, process_disclosure};
use super::markdown::{MarkdownVariant, open_timeline_file, render_markdown};
use super::tokens::*;
use crate::timeline_model::{
    AttachmentItem, EventData, ProjectedEvent, Sender, SubagentMeta, ToolStatus,
    format_timestamp_short, items, reasoning_preview, session_error_presentation, str_at,
    strip_ansi,
};
use crate::ui::g;
use crate::{Action, Desktop};
use opencode_ui::scroller::scroller;
use rune::{Color, El, Icon, Sequence, TextStyle, Tx, col, el, icon, row, text};
use serde_json::{Value, json};
use session_view::palette::Pal;
use std::f32::consts::FRAC_PI_2;

// ---------------------------------------------------------------------------
// MessageCard (Timeline.tsx:501-631 + conversation-details.css:225-253)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn message_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event: &ProjectedEvent,
    sender: Sender,
    follow_up: Option<&str>,
    msg_text: &str,
    streaming: bool,
    edited_at: Option<&str>,
    attachments: &[AttachmentItem],
    references: &[String],
    commentary: bool,
    col_width: f32,
    zh: bool,
) -> El {
    if sender == Sender::System {
        let ts = format_timestamp_short(&event.timestamp);
        let line = if ts.is_empty() {
            format!("— {msg_text} —")
        } else {
            format!("— {msg_text} · {ts} —")
        };
        return row()
            .key(format!("sys-{}", event.id))
            .w_full()
            .py(4.0)
            .center()
            .child(text(line).font(LABEL_12).color(t.ink_3).wrap());
    }

    let is_user = sender == Sender::User;
    let copy_tag = format!("msg:{}", event.id);
    let is_copied = s.timeline_ui.is_copied(&copy_tag);

    let md_variant = if is_user {
        MarkdownVariant::UserBubble
    } else if commentary {
        MarkdownVariant::Commentary
    } else {
        MarkdownVariant::FinalProse
    };
    let md_width = if is_user {
        (col_width * 0.88 - 32.0).max(160.0)
    } else {
        col_width.max(180.0)
    };

    let mut content_col = col().w_full().min_w(0.0);

    // Optional @reference pills above user message text
    if is_user && !references.is_empty() {
        let mut pills = row().w_full().gap(6.0).mb(6.0);
        for r in references {
            pills = pills.child(
                row()
                    .px(7.0)
                    .h(22.0)
                    .center_y()
                    .radius(6.0)
                    .border(1.0, t.border)
                    .fill(t.accent_blue.alpha(0.08))
                    .child(text(r.clone()).font(LABEL_11).color(t.accent_blue)),
            );
        }
        content_col = content_col.child(pills);
    }

    if !msg_text.is_empty() {
        content_col = content_col.child(render_markdown(
            s,
            p,
            t,
            &event.id,
            msg_text,
            md_variant,
            streaming,
            md_width,
        ));
    }

    // Attachments grid (images + clickable file chips)
    if !attachments.is_empty() {
        let mut att_col = col().w_full().mt(10.0).gap(8.0);
        for att in attachments {
            if att.is_image {
                if let Some(path) = att.path.as_deref() {
                    let img_el = render_local_image(s, t, path, &att.name, 288.0);
                    att_col = att_col.child(
                        col()
                            .w_full()
                            .radius(12.0)
                            .clip_soft(0.0)
                            .border(1.0, t.border)
                            .fill(t.bubble_bg)
                            .child(img_el)
                            .child(
                                row().w_full().px(10.0).py(6.0).child(
                                    text(att.name.clone())
                                        .font(LABEL_11)
                                        .color(t.ink_3)
                                        .opacity(0.75)
                                        .truncate(),
                                ),
                            ),
                    );
                    continue;
                }
            }
            let fp = att.path.clone();
            let mut chip = row()
                .w_full()
                .min_w(0.0)
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .radius(12.0)
                .border(1.0, t.border)
                .fill(t.bubble_bg)
                .child(icon(&g::FILE_TEXT, 16.0).color(t.ink_2))
                .child(
                    text(att.name.clone())
                        .font(LABEL_12)
                        .color(t.ink)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                );
            if att.unavailable {
                chip = chip.child(
                    text(if zh {
                        "请在原生会话中查看"
                    } else {
                        "View in native session"
                    })
                    .font(LABEL_11)
                    .color(t.ink_3),
                );
            }
            if let Some(path) = fp {
                let p_open = path.clone();
                let p_ctx = path.clone();
                chip = chip
                    .child(el().grow(1.0))
                    .child(super::preview::file_quick_actions(
                        s,
                        t,
                        &path,
                        None,
                        &format!("att-{}-{}", event.id, att.name),
                        zh,
                    ))
                    .role("button")
                    .focusable(true)
                    .hover(t.hover)
                    .help(path)
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        open_timeline_file(s, &p_open, tx);
                    })
                    .on_secondary_press(
                        move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                            let resolved =
                                super::markdown::resolve_path_against_project(s, &p_ctx);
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
                    );
            }
            att_col = att_col.child(chip);
        }
        content_col = content_col.child(att_col);
    }

    let body_node = if is_user {
        let local_key = format!("{}:{}", s.session, event.id);
        let entering = !s.reduce_motion && s.fx.entering(&local_key);
        let bubble = col()
            .max_w((col_width * 0.88).max(180.0))
            .px(16.0)
            .py(12.0)
            .border(1.0, t.bubble_border)
            .child(content_col);
        crate::motion::prompt(p, bubble, entering)
    } else {
        content_col
    };

    // Hover-revealed action toolbar (hidden while streaming or inside commentary)
    let show_actions = !streaming && !commentary;
    let actions = show_actions.then(|| {
        let text_to_copy = msg_text.to_owned();
        let tag = copy_tag.clone();
        let copy_btn = row()
            .key(format!("copy-btn-{}", event.id))
            .role("button")
            .focusable(true)
            .label(if zh { "复制" } else { "Copy" })
            .help(if zh { "复制" } else { "Copy" })
            .size(28.0, 28.0)
            .center()
            .radius(6.0)
            .hover(t.hover)
            .hover_motion(HOVER_EASE, HOVER_EASE)
            .child(
                icon(if is_copied { &g::CHECK } else { &g::COPY }, 14.0).color(if is_copied {
                    t.added
                } else {
                    t.ink_3
                }),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                tx.copy(text_to_copy.clone());
                s.timeline_ui.mark_copied(tag.clone(), s.clock);
                tx.wake_at(s.clock + 1.45);
            });

        let mut bar = row()
            .gap(4.0)
            .mt(4.0)
            .center_y()
            .group_opacity(if is_copied { 1.0 } else { 0.0 }, 1.0);
        if edited_at.is_some() {
            bar = bar.child(
                text(if zh { "已编辑" } else { "Edited" })
                    .font(LABEL_11)
                    .color(t.ink_3),
            );
        }
        if is_user && !s.busy() && !s.team() {
            if let EventData::Message {
                message_id: Some(mid),
                ..
            } = &event.data
            {
                let mid_edit = mid.clone();
                let txt_edit = msg_text.to_owned();
                let edit_lbl = if zh {
                    "编辑并重发（回退至此轮检查点）"
                } else {
                    "Edit & resend (revert checkpoint)"
                };
                bar = bar.child(
                    row()
                        .key(format!("edit-btn-{}", event.id))
                        .role("button")
                        .focusable(true)
                        .label(edit_lbl)
                        .help(edit_lbl)
                        .size(28.0, 28.0)
                        .center()
                        .radius(6.0)
                        .hover(t.hover)
                        .hover_motion(HOVER_EASE, HOVER_EASE)
                        .child(icon(&g::PENCIL, 13.5).color(t.ink_3))
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            s.draft.editing_message = Some((mid_edit.clone(), txt_edit.clone()));
                            s.draft.edit = rune::TextEdit::new(&txt_edit);
                            s.draft.edit.focused = true;
                            tx.focus("prompt", true);
                        }),
                );
            }
            let ev_id_fork = event.id.clone();
            let fork_lbl = if zh {
                "从此轮分叉出新会话"
            } else {
                "Fork new session from here"
            };
            bar = bar.child(
                row()
                    .key(format!("fork-btn-{}", event.id))
                    .role("button")
                    .focusable(true)
                    .label(fork_lbl)
                    .help(fork_lbl)
                    .size(28.0, 28.0)
                    .center()
                    .radius(6.0)
                    .hover(t.hover)
                    .hover_motion(HOVER_EASE, HOVER_EASE)
                    .child(icon(&g::GIT_FORK, 13.5).color(t.ink_3))
                    .on_press(move |s: &mut Desktop, _tx: &mut Tx| {
                        s.fork_from_event(&ev_id_fork);
                    }),
            );
        }
        bar.child(copy_btn)
    });

    if is_user {
        let mut stack = col()
            .key(format!("msg-user-{}", event.id))
            .w_full()
            .hover_group();
        if let Some(note) = follow_up.and_then(|st| match (zh, st) {
            (true, "queue_stopped") => Some("原轮已停止，排队消息未发送"),
            (true, "unconfirmed") => Some("未能确认本轮收到，没有重发"),
            (true, "not_sent") => Some("未送达本轮，没有另开一轮"),
            (false, "queue_stopped") => Some("Previous turn stopped · queued message not sent"),
            (false, "unconfirmed") => Some("Receipt unknown · not resent"),
            (false, "not_sent") => Some("Not delivered · no new turn started"),
            _ => None,
        }) {
            stack = stack.child(
                row()
                    .w_full()
                    .mb(4.0)
                    .child(el().grow(1.0))
                    .child(text(note).font(LABEL_11).color(t.ink_3)),
            );
        }
        stack = stack.child(row().w_full().child(el().grow(1.0)).child(body_node));
        if let Some(act) = actions {
            stack = stack.child(row().w_full().child(el().grow(1.0)).child(act));
        }
        stack
    } else {
        let mut stack = col()
            .key(format!("msg-agent-{}", event.id))
            .w_full()
            .hover_group()
            .py(if commentary { 8.0 } else { 0.0 })
            .child(body_node);
        if let Some(act) = actions {
            stack = stack.child(row().w_full().child(el().grow(1.0)).child(act));
        }
        stack
    }
}

pub fn tool_unconfirmed_card(
    s: &Desktop,
    t: &DetailTokens,
    id: &str,
    tool_name: &str,
    state: &str,
    input: Option<&str>,
    output: Option<&str>,
    zh: bool,
) -> El {
    let key = format!("tool-unconfirmed:{id}");
    let open = s.timeline_ui.is_open(&key, false);
    let status_lbl = if state == "stopped" {
        if zh {
            "轮次已停止，未收到工具结果"
        } else {
            "Turn stopped; no tool result"
        }
    } else if zh {
        "轮次已结束，工具结果未知"
    } else {
        "Turn ended; tool result unknown"
    };
    let has_body = input.is_some_and(|v| !v.is_empty()) || output.is_some_and(|v| !v.is_empty());
    let body = (open && has_body).then(|| {
        let mut content = col().w_full().gap(6.0).py(4.0);
        if let Some(inp) = input.filter(|v| !v.is_empty()) {
            content = content.child(text(inp.to_owned()).font(MONO_11).color(t.ink_2).wrap());
        }
        if let Some(out) = output.filter(|v| !v.is_empty()) {
            content = content.child(text(out.to_owned()).font(MONO_11).color(t.ink_3).wrap());
        }
        content
    });
    process_disclosure(DisclosureSpec {
        key: format!("tool-unconfirmed-{id}"),
        glyph: &g::ALERT_TRIANGLE,
        glyph_color: Some(t.ink_3),
        label: format!("{tool_name} · {status_lbl}"),
        label_color: Some(t.ink_2),
        label_weight: None,
        badge: None,
        preview: None,
        preview_text: None,
        preview_title: None,
        preview_mono: false,
        preview_color: None,
        retain_preview: false,
        accessory: None,
        open,
        running: false,
        failed: false,
        reduced: s.reduce_motion,
        expandable: has_body,
        toggle_key: has_body.then_some(key),
        body_rail: true,
        body,
        tokens: t,
    })
}

// ---------------------------------------------------------------------------
// ReasoningCard (Timeline.tsx:646-658 + ProcessDisclosure.css:11-12, 49-51)
// ---------------------------------------------------------------------------

pub fn reasoning_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event: &ProjectedEvent,
    raw_text: &str,
    streaming: bool,
    col_width: f32,
    zh: bool,
) -> El {
    let key = format!("reason:{}", event.id);
    let open = s.timeline_ui.is_open(&key, false);
    let preview = reasoning_preview(raw_text);
    let body = open.then(|| {
        render_markdown(
            s,
            p,
            t,
            &format!("reason-md-{}", event.id),
            raw_text,
            MarkdownVariant::Reasoning,
            streaming,
            (col_width - 36.0).max(160.0),
        )
    });

    process_disclosure(DisclosureSpec {
        key: format!("reason-{}", event.id),
        glyph: &g::ATOM,
        glyph_color: None,
        label: if zh { "思考" } else { "Thinking" }.into(),
        label_color: Some(t.ink_2),
        label_weight: Some(500.0),
        badge: None,
        preview: None,
        preview_text: (!preview.is_empty()).then_some(preview),
        preview_title: None,
        preview_mono: false,
        preview_color: Some(t.reasoning_preview),
        retain_preview: false,
        accessory: None,
        open,
        running: streaming,
        failed: false,
        reduced: s.reduce_motion,
        expandable: true,
        toggle_key: Some(key),
        body_rail: true,
        body,
        tokens: t,
    })
}

// ---------------------------------------------------------------------------
// SessionErrorCard (features/timeline/SessionErrorCard.tsx + session-error.css)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn session_error_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event: &ProjectedEvent,
    code: &str,
    message: &str,
    retryable: bool,
    can_continue: bool,
    zh: bool,
) -> El {
    let pres = session_error_presentation(code, message, zh, None, false);
    let detail_key = format!("err-detail:{}", event.id);
    let open = s.timeline_ui.is_open(&detail_key, false);

    let icon_border = if pres.stopped {
        t.border_strong
    } else {
        t.removed.alpha(0.35)
    };
    let icon_color = if pres.stopped { t.ink_2 } else { t.removed };
    let icon_box = el()
        .size(25.0, 25.0)
        .radius(12.5)
        .center()
        .border(1.0, icon_border)
        .child(
            icon(
                if pres.stopped {
                    &g::SQUARE
                } else {
                    &g::CIRCLE_ALERT
                },
                if pres.stopped { 11.0 } else { 15.0 },
            )
            .color(icon_color),
        );

    let copy = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(pres.title.clone()).font(TITLE_15).color(t.ink).wrap())
        .child(
            text(pres.description)
                .font(TextStyle::new(14.0, 500.0).lh(23.8))
                .color(t.ink_2)
                .wrap()
                .mt(5.0),
        );

    let mut action_row = row().gap(8.).center_y().flex_wrap();
    if let Some(page) = pres.settings_page {
        let lbl = if pres.login_required {
            if zh { "重新登录" } else { "Sign in again" }
        } else if zh {
            "检查设置"
        } else {
            "Check settings"
        };
        action_row = action_row.child(
            row()
                .role("button")
                .focusable(true)
                .min_h(30.0)
                .px(11.0)
                .gap(6.0)
                .center_y()
                .radius(7.0)
                .border(1.0, t.border)
                .fill(t.card_bg)
                .hover(t.hover)
                .child(text(lbl).font(LABEL_12).color(t.ink))
                .child(icon(&g::ARROW_RIGHT, 12.5).color(t.ink))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.navigate(page, "");
                }),
        );
    } else if can_continue && !message.contains("trajectory not found:") {
        let retry_prompt = if pres.stopped {
            if zh { "继续".to_owned() } else { "Continue".to_owned() }
        } else {
            s.last_user_prompt().unwrap_or_else(|| {
                if zh { "继续".to_owned() } else { "Continue".to_owned() }
            })
        };
        let retry_lbl = if pres.stopped {
            if zh { "继续" } else { "Continue" }
        } else if zh {
            "重试上一条"
        } else {
            "Retry last"
        };
        if retryable || pres.stopped || !s.busy() {
            action_row = action_row.child(
                row()
                    .role("button")
                    .focusable(true)
                    .min_h(30.0)
                    .px(11.0)
                    .gap(6.0)
                    .center_y()
                    .radius(7.0)
                    .fill(t.accent_blue)
                    .hover(t.accent_blue.alpha(0.88))
                    .child(icon(&g::ROTATE_CCW, 12.5).color(Color::WHITE))
                    .child(text(retry_lbl).font(LABEL_12).color(Color::WHITE))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.draft.edit = rune::TextEdit::new(&retry_prompt);
                        s.send_draft(tx, false);
                    }),
            );
        }
    }
    if can_continue && !pres.stopped && !s.team() {
        let switch_lbl = if zh {
            "切账号 / 模型接力"
        } else {
            "Switch account / model"
        };
        action_row = action_row.child(
            row()
                .role("button")
                .focusable(true)
                .min_h(30.0)
                .px(11.0)
                .gap(6.0)
                .center_y()
                .radius(7.0)
                .border(1.0, t.border)
                .fill(t.card_bg)
                .hover(t.hover)
                .child(icon(&g::ARROW_LEFT_RIGHT, 12.5).color(t.ink_2))
                .child(text(switch_lbl).font(LABEL_12).color(t.ink))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    crate::ui::models::open(s, tx);
                }),
        );
    }

    let main_row = row()
        .w_full()
        .min_w(0.0)
        .pt(18.0)
        .px(20.0)
        .pb(12.0)
        .gap(12.0)
        .child(icon_box)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(10.0)
                .child(copy)
                .children((!action_row.children.is_empty()).then_some(action_row)),
        );

    let dk = detail_key.clone();
    let err_copy_text = strip_ansi(message);
    let chev = icon(&g::CHEVRON_RIGHT, 12.0)
        .color(t.ink_2)
        .icon_rotation(if open { FRAC_PI_2 } else { 0.0 });
    let mut details = col()
        .w_full()
        .pl(57.0)
        .pr(20.0)
        .pb(15.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .role("button")
                        .focusable(true)
                        .gap(6.0)
                        .center_y()
                        .child(chev)
                        .child(
                            text(if zh { "查看详情" } else { "Details" })
                                .font(LABEL_12)
                                .color(t.ink_2),
                        )
                        .child(text(code.to_owned()).font(MONO_11).color(t.ink_3).ml(6.0))
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            s.timeline_ui.toggle_disclosure(&dk, open);
                            tx.animated();
                        }),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .role("button")
                        .focusable(true)
                        .h(24.0)
                        .px(8.0)
                        .gap(5.0)
                        .center_y()
                        .radius(6.0)
                        .hover(t.hover)
                        .child(icon(&g::COPY, 11.5).color(t.ink_3))
                        .child(
                            text(if zh { "复制错误" } else { "Copy error" })
                                .font(LABEL_11)
                                .color(t.ink_3),
                        )
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            tx.copy(err_copy_text.clone());
                            s.flash_toast(
                                if !s.settings.english() {
                                    "已复制错误信息"
                                } else {
                                    "Error copied"
                                },
                                "ok",
                                tx,
                            );
                        }),
                ),
        );

    if open {
        let meta = row()
            .gap(14.0)
            .mt(10.0)
            .child(
                text(format_timestamp_short(&event.timestamp))
                    .font(LABEL_12)
                    .color(t.ink_2),
            )
            .child(
                text(if retryable {
                    if zh { "可重试" } else { "Retryable" }
                } else if zh {
                    "不支持直接重试"
                } else {
                    "Direct retry unavailable"
                })
                .font(LABEL_12)
                .color(t.ink_2),
            );
        details = details.child(meta).child(
            scroller(format!("err-pre-{}", event.id)).build::<Desktop>(
                p,
                col().w_full().max_h(260.0).mt(8.0),
                text(strip_ansi(message))
                    .font(STEP_FONT)
                    .color(t.ink_2)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            ),
        );
    }

    col()
        .key(format!("err-card-{}", event.id))
        .w_full()
        .mt(7.0)
        .mb(5.0)
        .radius(11.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .child(main_row)
        .child(details)
}

// ---------------------------------------------------------------------------
// ManagedApprovalCard (features/timeline/ManagedApprovalCard.tsx)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn managed_approval_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    approval_id: &str,
    title: &str,
    description: &str,
    kind: &str,
    status: &str,
    decision_scope: Option<&str>,
    available_scopes: &[String],
    run_scope: &str,
    zh: bool,
) -> El {
    let pending = status == "pending";
    let rejected = status == "rejected";
    let display_title = if kind == "command" && !description.is_empty() {
        if let Some(rest) = description
            .strip_prefix("Launch ")
            .or_else(|| description.strip_prefix("launch "))
        {
            if zh {
                format!("启动 {rest}")
            } else {
                format!("Launch {rest}")
            }
        } else {
            description.to_owned()
        }
    } else {
        title.to_owned()
    };

    let scope_label = |sc: &str| -> &'static str {
        match (sc, run_scope, zh) {
            ("once", _, true) => "仅本次",
            ("once", _, false) => "Once",
            ("run", "session", true) => "此会话",
            ("run", "session", false) => "This session",
            ("run", _, true) => "本次运行",
            ("run", _, false) => "This run",
            ("task", _, true) => "当前任务",
            ("task", _, false) => "This task",
            ("project", _, true) => "当前项目",
            ("project", _, false) => "This project",
            ("global", _, true) => "全局允许",
            ("global", _, false) => "Always",
            _ => "仅本次",
        }
    };

    let default_scope = decision_scope.unwrap_or(match kind {
        "merge" => "project",
        "delegate" => "run",
        _ => "once",
    });
    let chosen_scope = s
        .timeline_ui
        .approval_scope(approval_id, default_scope);

    let (icon_glyph, icon_color, icon_bg, status_color, status_text) = if pending {
        (
            &g::SHIELD_CHECK,
            t.accent_amber,
            t.accent_amber.alpha(0.09),
            t.accent_amber,
            if zh { "待批准" } else { "Needs approval" }.to_owned(),
        )
    } else if rejected {
        (
            &g::SHIELD_X,
            t.removed,
            Color::TRANSPARENT,
            t.removed,
            if zh { "已拒绝" } else { "Rejected" }.to_owned(),
        )
    } else {
        let mut lbl = if zh { "已批准" } else { "Approved" }.to_owned();
        if let Some(sc) = decision_scope {
            lbl.push_str(" · ");
            lbl.push_str(scope_label(sc));
        }
        (
            &g::SHIELD_CHECK,
            t.added,
            Color::TRANSPARENT,
            t.added,
            lbl,
        )
    };

    let icon_box = el()
        .size(if pending { 32.0 } else { 24.0 }, if pending { 32.0 } else { 24.0 })
        .radius(9.0)
        .center()
        .fill(icon_bg)
        .child(icon(icon_glyph, 18.0).color(icon_color));

    let mut status_row = row().gap(5.0).center_y();
    if pending {
        status_row = status_row.child(el().size(4.0, 4.0).radius(2.0).fill(status_color));
    }
    status_row = status_row.child(
        text(status_text)
            .font(if pending { LABEL_11 } else { LABEL_12 })
            .color(status_color),
    );

    let identity = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(display_title)
                .font(TextStyle::new(14.0, 550.0).lh(22.0))
                .color(t.ink)
                .wrap(),
        )
        .child(status_row);

    let mut main = row()
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(if pending { 12.0 } else { 9.0 })
        .px(if pending { 14.0 } else { 0.0 })
        .py(if pending { 12.0 } else { 6.0 })
        .child(icon_box)
        .child(identity);

    if pending {
        let mut actions = row().gap(6.0).center_y();
        if !available_scopes.is_empty() {
            let scopes = available_scopes.to_vec();
            let aid = approval_id.to_owned();
            let cur_lbl = scope_label(&chosen_scope);
            actions = actions.child(
                row()
                    .role("button")
                    .focusable(true)
                    .h(32.0)
                    .px(10.0)
                    .gap(6.0)
                    .center_y()
                    .radius(8.0)
                    .border(1.0, t.border)
                    .fill(t.card_bg)
                    .hover(t.hover)
                    .child(text(cur_lbl).font(STEP_FONT).color(t.ink))
                    .child(icon(&g::CHEVRON_DOWN, 13.0).color(t.ink_3))
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.timeline_ui.cycle_approval_scope(&aid, &scopes);
                    }),
            );
        }
        let aid_rej = approval_id.to_owned();
        let sc_rej = chosen_scope.clone();
        actions = actions.child(
            row()
                .role("button")
                .focusable(true)
                .h(32.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .border(1.0, t.border)
                .fill(t.card_bg)
                .hover(t.hover)
                .child(text(if zh { "拒绝" } else { "Reject" }).font(STEP_FONT).color(t.ink))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({
                        "action": "approval",
                        "id": aid_rej,
                        "decision": "rejected",
                        "scope": sc_rej,
                    }));
                }),
        );
        let aid_ok = approval_id.to_owned();
        let sc_ok = chosen_scope.clone();
        actions = actions.child(
            row()
                .role("button")
                .focusable(true)
                .h(32.0)
                .px(12.0)
                .gap(5.0)
                .center_y()
                .radius(8.0)
                .fill(t.ink)
                .hover(t.ink.alpha(0.85))
                .child(icon(&g::CHECK, 14.0).color(t.card_bg))
                .child(text(if zh { "批准" } else { "Approve" }).font(STEP_FONT).color(t.card_bg))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({
                        "action": "approval",
                        "id": aid_ok,
                        "decision": "approved",
                        "scope": sc_ok,
                    }));
                }),
        );
        main = main.child(actions);
    }

    let mut card = col()
        .key(format!("approval-{event_id}"))
        .w_full()
        .max_w(680.0)
        .my(if pending { 8.0 } else { 4.0 })
        .radius(12.0)
        .border(1.0, if pending { t.border } else { Color::TRANSPARENT })
        .fill(if pending { t.card_bg } else { Color::TRANSPARENT })
        .child(main);

    if kind != "command" && !description.is_empty() && description != title {
        card = card.child(
            row()
                .w_full()
                .pl(if pending { 58.0 } else { 33.0 })
                .pr(14.0)
                .pb(12.0)
                .child(text(description.to_owned()).font(STEP_FONT).color(t.ink).wrap()),
        );
    }
    card
}

// ---------------------------------------------------------------------------
// InteractionCards (QuestionCard, ApprovalCard, PlanApprovalCard, PluginApprovalCard)
// ---------------------------------------------------------------------------

pub fn interaction_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event_id: &str,
    request: &Value,
    status: &str,
    col_width: f32,
    zh: bool,
) -> Option<El> {
    let live_request = if status == "pending" {
        let req_id = str_at(request, "id");
        items(&s.pending["questions"])
            .iter()
            .find(|item| !req_id.is_empty() && item["id"] == req_id)
            .unwrap_or(request)
    } else {
        request
    };
    let effective_status = if status == "pending" {
        live_request["status"].as_str().unwrap_or(status)
    } else {
        status
    };
    let request = live_request;
    let kind = str_at(request, "kind");
    let pending = effective_status == "pending";
    if kind != "question" && !pending {
        // Resolved approvals/plan approvals collapse into a sleek bounded one-line row
        let raw_title = str_at(request, "title");
        let clean_title: String = raw_title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let selected_label = request["response"]["optionId"].as_str().and_then(|oid| {
            items(&request["options"])
                .iter()
                .find(|opt| opt["id"] == oid)
                .and_then(|opt| opt["label"].as_str())
                .filter(|lbl| !lbl.trim().is_empty())
        });
        let (st_text, st_color, st_icon) = match effective_status {
            "cancelled" | "dismissed" => (
                if zh { "已取消" } else { "Cancelled" },
                t.ink_3,
                &g::SHIELD_X,
            ),
            "rejected" | "denied" => (
                if zh { "已拒绝" } else { "Rejected" },
                t.removed,
                &g::SHIELD_X,
            ),
            _ => {
                let badge = match selected_label {
                    Some(sel) if sel.eq_ignore_ascii_case("allow") || sel == "允许" => {
                        if zh { "已允许" } else { "Allowed" }
                    }
                    Some(sel) if sel.eq_ignore_ascii_case("deny") || sel == "拒绝" => {
                        if zh { "已拒绝" } else { "Denied" }
                    }
                    _ => if zh { "已批准" } else { "Approved" },
                };
                (badge, t.added, &g::SHIELD_CHECK)
            }
        };
        let display_title = if clean_title.is_empty() {
            if zh {
                "权限审批".to_owned()
            } else {
                "Approval".to_owned()
            }
        } else {
            clean_title.clone()
        };
        let badge_label = match selected_label {
            Some(sel)
                if !sel.eq_ignore_ascii_case("allow")
                    && !sel.eq_ignore_ascii_case("deny")
                    && sel != "允许"
                    && sel != "拒绝" =>
            {
                format!("{st_text} · {sel}")
            }
            _ => st_text.to_owned(),
        };
        return Some(
            row()
                .key(format!("int-done-{event_id}"))
                .w_full()
                .min_w(0.0)
                .h(28.0)
                .px(8.0)
                .gap(7.0)
                .radius(7.0)
                .center_y()
                .clip_soft(0.0)
                .help(clean_title)
                .child(icon(st_icon, 13.0).color(st_color))
                .child(
                    text(display_title)
                        .font(LABEL_12)
                        .color(t.ink_3)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                )
                .child(
                    row()
                        .h(18.0)
                        .px(6.0)
                        .radius(5.0)
                        .center()
                        .fill(st_color.alpha(0.10))
                        .child(text(badge_label).font(LABEL_11).color(st_color)),
                ),
        );
    }

    if kind == "question" {
        return Some(question_card(s, t, event_id, request, pending, zh));
    }
    if kind == "plan_approval" {
        return Some(plan_approval_card(s, p, t, event_id, request, col_width, zh));
    }
    if request["presentation"].is_object() {
        return Some(plugin_approval_card(s, t, event_id, request, zh));
    }
    Some(generic_interaction_approval_card(s, t, event_id, request, zh))
}

fn question_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    request: &Value,
    pending: bool,
    zh: bool,
) -> El {
    let iid = str_at(request, "id").to_owned();
    let title = str_at(request, "title");
    let questions = crate::timeline::items(&request["questions"]);
    let answered_map = request["response"]["answers"].as_object();

    let heading_text = if !title.is_empty() {
        title.to_owned()
    } else if let Some(first_q) = questions.first().and_then(|q| q["question"].as_str()) {
        first_q.to_owned()
    } else if zh {
        "需要你的输入".into()
    } else {
        "Input needed".into()
    };

    let mut heading = row()
        .w_full()
        .pt(2.0)
        .px(8.0)
        .pb(16.0)
        .gap(12.0)
        .child(
            text(heading_text)
                .font(TITLE_15)
                .color(t.ink)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );

    if pending {
        let iid_cancel = iid.clone();
        heading = heading.child(
            row()
                .role("button")
                .focusable(true)
                .size(24.0, 24.0)
                .center()
                .radius(8.0)
                .hover(t.hover)
                .child(icon(&g::X, 16.0).color(t.ink_3))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({
                        "action": "respond",
                        "id": iid_cancel,
                        "outcome": "cancelled",
                        "answers": {}
                    }));
                }),
        );
    }

    let mut fields = col().w_full().gap(14.0);
    for (qi, q) in questions.iter().enumerate() {
        let qid = str_at(q, "id").to_owned();
        let q_text = str_at(q, "question");
        let q_header = str_at(q, "header");
        let multi = q["multiple"] == true;
        let opts = crate::timeline::items(&q["options"]);

        let mut field = col().w_full().gap(4.0).px(8.0);
        if questions.len() > 1 || !q_header.is_empty() {
            let mut qh = row().w_full().gap(8.0).center_y();
            if !q_header.is_empty() {
                qh = qh.child(
                    row()
                        .h(20.0)
                        .px(6.0)
                        .center_y()
                        .radius(6.0)
                        .border(1.0, t.border)
                        .fill(t.hover)
                        .child(text(q_header.to_owned()).font(LABEL_11).color(t.ink_3)),
                );
            }
            if !q_text.is_empty() {
                qh = qh.child(
                    text(q_text.to_owned())
                        .font(STEP_FONT_MED)
                        .color(t.ink)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                );
            }
            field = field.child(qh);
        }

        if !pending {
            let answer_vals = answered_map
                .and_then(|m| m.get(&qid))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let shown = if answer_vals.is_empty() {
                "—".to_owned()
            } else if q["isSecret"] == true {
                "••••••".to_owned()
            } else {
                answer_vals
            };
            let prefix = if zh { "你的回答：" } else { "Your answer: " };
            field = field.child(
                text(format!("{prefix}{shown}"))
                    .font(STEP_FONT)
                    .color(t.ink_2)
                    .wrap(),
            );
        } else {
            let selected = s.timeline_ui.question_selected(&iid, &qid);
            let mut opt_col = col().w_full().gap(3.0).mt(4.0);
            for (oi, opt) in opts.iter().enumerate() {
                let opt_label = str_at(opt, "label").to_owned();
                let opt_desc = str_at(opt, "description");
                let active = selected.contains(&opt_label);
                let first = oi == 0;
                let badge_dark = active || first;
                let num_badge = el()
                    .size(24.0, 24.0)
                    .radius(6.0)
                    .center()
                    .border(1.0, if badge_dark { Color::TRANSPARENT } else { t.border })
                    .fill(if badge_dark { t.ink } else { t.hover })
                    .child(
                        text(format!("{}", oi + 1))
                            .font(LABEL_12)
                            .color(if badge_dark { t.card_bg } else { t.ink_3 }),
                    );

                let mut copy = col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(
                        text(opt_label.clone())
                            .font(TextStyle::new(14.0, 450.0).lh(22.0))
                            .color(t.ink)
                            .wrap(),
                    );
                if !opt_desc.is_empty() {
                    copy = copy.child(
                        text(opt_desc.to_owned())
                            .font(LABEL_12)
                            .color(t.ink_3)
                            .wrap(),
                    );
                }

                let iid_c = iid.clone();
                let qid_c = qid.clone();
                let lbl_c = opt_label.clone();
                let opt_row = row()
                    .key(format!("iq-{event_id}-{qi}-{oi}"))
                    .role("button")
                    .focusable(true)
                    .w_full()
                    .min_h(40.0)
                    .padding(8.0)
                    .gap(11.0)
                    .center_y()
                    .radius(12.0)
                    .fill(if active { t.hover } else { Color::TRANSPARENT })
                    .hover(t.hover)
                    .hover_group()
                    .child(num_badge)
                    .child(copy)
                    .child(
                        icon(&g::ARROW_RIGHT, 17.0)
                            .color(t.ink_3)
                            .group_opacity(if active { 1.0 } else { 0.0 }, 1.0),
                    )
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.timeline_ui
                            .toggle_question_option(&iid_c, &qid_c, &lbl_c, multi);
                    });
                opt_col = opt_col.child(opt_row);
            }
            field = field.child(opt_col);

            if opts.is_empty() || q["isOther"] == true {
                let iid_t = iid.clone();
                let qid_t = qid.clone();
                let secret = q["secret"] == true;
                let initial = str_at(q, "initialValue").to_owned();
                let placeholder_txt = {
                    let ph = str_at(q, "placeholder");
                    if !ph.is_empty() {
                        ph.to_owned()
                    } else if zh {
                        "输入你的回答…".to_owned()
                    } else {
                        "Type your answer…".to_owned()
                    }
                };
                let mut fallback = rune::TextEdit::new(initial.clone());
                fallback.set_secure(secret);
                let edit = s.timeline_ui.question_edit(&iid, &qid).unwrap_or(&fallback);
                let mut field_el = opencode_ui::style::field(
                    edit,
                    TextStyle::new(14.0, 450.0).lh(24.0),
                )
                .key(format!("iq-input-{event_id}-{qi}"))
                .label(if zh { "回答" } else { "Answer" })
                .spellcheck(false)
                .placeholder(placeholder_txt, t.ink_3)
                .color(t.ink)
                .grow(1.0)
                .min_w(0.0)
                .on_edit(move |s: &mut Desktop| {
                    if !multi {
                        s.timeline_ui.clear_question_options(&iid_t, &qid_t);
                    }
                    s.timeline_ui
                        .question_edit_mut(&iid_t, &qid_t, &initial, secret)
                });
                if secret {
                    field_el = field_el.secure();
                }
                if q["inputType"] != "multiline" {
                    field_el = field_el.single_line();
                }
                field = field.child(
                    row()
                        .w_full()
                        .pt(10.0)
                        .px(4.0)
                        .gap(10.0)
                        .center_y()
                        .child(icon(&g::PENCIL, 15.0).color(t.ink_3))
                        .child(field_el),
                );
            }
        }
        fields = fields.child(field);
    }

    let mut card = col()
        .key(format!("iq-card-{event_id}"))
        .w_full()
        .mt(8.0)
        .mb(18.0)
        .pt(18.0)
        .px(12.0)
        .pb(12.0)
        .radius(22.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .child(heading)
        .child(fields);

    if pending {
        let iid_skip = iid.clone();
        let iid_sub = iid.clone();
        let qids: Vec<String> = questions.iter().map(|q| str_at(q, "id").to_owned()).collect();
        let can_submit = s.timeline_ui.can_submit_question(&iid, &qids);

        let skip_btn = row()
            .role("button")
            .focusable(true)
            .min_h(32.0)
            .px(13.0)
            .center_y()
            .radius(16.0)
            .border(1.0, t.border)
            .hover(t.hover)
            .child(text(if zh { "跳过" } else { "Skip" }).font(STEP_FONT).color(t.ink_2))
            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                s.panel_action(json!({
                    "action": "respond",
                    "id": iid_skip,
                    "answers": {}
                }));
            });

        let mut submit_btn = row()
            .role("button")
            .focusable(true)
            .min_w(32.0)
            .min_h(32.0)
            .px(10.0)
            .gap(7.0)
            .center()
            .radius(16.0)
            .fill(t.ink)
            .opacity(if can_submit { 1.0 } else { 0.45 })
            .child(icon(&g::SEND, 15.0).color(t.card_bg));
        if questions.len() > 1 {
            submit_btn = submit_btn.child(
                text(if zh { "提交" } else { "Submit" })
                    .font(STEP_FONT)
                    .color(t.card_bg),
            );
        }
        if can_submit {
            submit_btn = submit_btn.on_press(move |s: &mut Desktop, _: &mut Tx| {
                let answers = s.timeline_ui.collect_question_answers(&iid_sub, &qids);
                s.panel_action(json!({
                    "action": "respond",
                    "id": iid_sub,
                    "answers": answers
                }));
            });
        }

        card = card.child(
            row()
                .w_full()
                .pt(12.0)
                .px(6.0)
                .gap(8.0)
                .child(el().grow(1.0))
                .child(skip_btn)
                .child(submit_btn),
        );
    }

    card
}

fn generic_interaction_approval_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    request: &Value,
    zh: bool,
) -> El {
    let iid = str_at(request, "id").to_owned();
    let title = str_at(request, "title");
    let detail = str_at(request, "detail");
    let options = crate::timeline::items(&request["options"]);
    let exp_key = format!("int-det:{event_id}");
    let expanded = s.timeline_ui.is_open(&exp_key, false);

    let mut body = col()
        .w_full()
        .px(20.0)
        .py(16.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.panel_bg)
        .child(
            text(title.to_owned())
                .font(TextStyle::new(14.0, 550.0).lh(20.0))
                .color(t.ink)
                .wrap(),
        );

    if !detail.is_empty() {
        let shown = if !expanded && detail.len() > 240 {
            format!("{}…", detail.chars().take(240).collect::<String>())
        } else {
            detail.to_owned()
        };
        body = body.child(
            col()
                .w_full()
                .mt(8.0)
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .border(1.0, t.border)
                .fill(t.card_bg)
                .child(text(shown).font(MONO_12).color(t.ink_2).wrap().selectable(true)),
        );
        if detail.len() > 240 {
            let ek = exp_key.clone();
            body = body.child(
                row().mt(4.0).child(
                    text(if expanded {
                        if zh { "收起详情" } else { "Hide details" }
                    } else if zh {
                        "展开详情"
                    } else {
                        "Show details"
                    })
                    .font(LABEL_11)
                    .color(t.accent_blue)
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.timeline_ui.toggle_disclosure(&ek, expanded);
                        tx.animated();
                    }),
                ),
            );
        }
    }

    let mut btn_row = row().w_full().mt(12.0).gap(8.0).center_y();
    let mut first_allow_used = false;
    for opt in options {
        let oid = str_at(opt, "id").to_owned();
        let olabel = str_at(opt, "label").to_owned();
        let lower_id = oid.to_ascii_lowercase();
        let is_danger = matches!(lower_id.as_str(), "decline" | "deny" | "cancel" | "reject");
        let is_primary = !is_danger && !first_allow_used;
        if is_primary {
            first_allow_used = true;
        }
        let (bg, fg, border_c) = if is_danger {
            (t.removed.alpha(0.10), t.removed, t.removed.alpha(0.30))
        } else if is_primary {
            (t.ink, t.card_bg, Color::TRANSPARENT)
        } else {
            (t.card_bg, t.ink, t.border_strong)
        };
        let iid_c = iid.clone();
        btn_row = btn_row.child(
            row()
                .role("button")
                .focusable(true)
                .h(32.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .border(1.0, border_c)
                .fill(bg)
                .hover(if is_primary { t.ink.alpha(0.85) } else { t.hover })
                .child(text(olabel).font(STEP_FONT).color(fg))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({
                        "action": "respond",
                        "id": iid_c,
                        "optionId": oid,
                    }));
                }),
        );
    }
    body = body.child(btn_row);

    col()
        .key(format!("int-appr-{event_id}"))
        .w_full()
        .py(8.0)
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(icon(&g::SHIELD_ALERT, 16.0).color(t.accent_amber))
                .child(
                    row()
                        .h(24.0)
                        .px(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(12.0)
                        .border(1.0, t.accent_amber.alpha(0.30))
                        .fill(t.accent_amber.alpha(0.10))
                        .child(el().size(6.0, 6.0).radius(3.0).fill(t.accent_amber))
                        .child(
                            text(if zh { "等待批准" } else { "Approval needed" })
                                .font(LABEL_12)
                                .color(t.accent_amber),
                        ),
                ),
        )
        .child(body)
}

fn plan_approval_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event_id: &str,
    request: &Value,
    col_width: f32,
    zh: bool,
) -> El {
    let iid = str_at(request, "id").to_owned();
    let title = str_at(request, "title");
    let plan_md = request["plan"]
        .as_str()
        .or_else(|| request["detail"].as_str())
        .unwrap_or("");
    let options = crate::timeline::items(&request["options"]);

    let mut card = col()
        .w_full()
        .radius(12.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.panel_bg)
        .child(
            row()
                .w_full()
                .px(20.0)
                .py(14.0)
                .center_y()
                .child(text(title.to_owned()).font(TITLE_15).color(t.ink).wrap()),
        )
        .child(el().w_full().h(1.0).fill(t.border));

    if !plan_md.is_empty() {
        card = card.child(
            col().w_full().px(20.0).py(16.0).child(render_markdown(
                s,
                p,
                t,
                &format!("plan-md-{event_id}"),
                plan_md,
                MarkdownVariant::FinalProse,
                false,
                (col_width - 48.0).max(180.0),
            )),
        );
    }

    let mut bar = row().w_full().px(20.0).py(12.0).gap(8.0).center_y();
    for (idx, opt) in options.iter().enumerate() {
        let oid = str_at(opt, "id").to_owned();
        let olabel = str_at(opt, "label").to_owned();
        let is_primary = idx == 0;
        let iid_c = iid.clone();
        bar = bar.child(
            row()
                .role("button")
                .focusable(true)
                .h(32.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .border(1.0, if is_primary { Color::TRANSPARENT } else { t.border_strong })
                .fill(if is_primary { t.ink } else { t.card_bg })
                .child(
                    text(olabel)
                        .font(STEP_FONT)
                        .color(if is_primary { t.card_bg } else { t.ink }),
                )
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({
                        "action": "respond",
                        "id": iid_c,
                        "optionId": oid,
                    }));
                }),
        );
    }
    card = card
        .child(el().w_full().h(1.0).fill(t.border))
        .child(bar);

    col()
        .key(format!("plan-appr-{event_id}"))
        .w_full()
        .py(8.0)
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(icon(&g::CLIPBOARD_CHECK, 16.0).color(t.accent_blue))
                .child(
                    text(if zh { "计划审批" } else { "Plan approval" })
                        .font(LABEL_12)
                        .color(t.ink_2),
                ),
        )
        .child(card)
}

fn plugin_approval_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    request: &Value,
    zh: bool,
) -> El {
    let iid = str_at(request, "id").to_owned();
    let title = str_at(request, "title");
    let detail = str_at(request, "detail");
    let det_key = format!("plug-det:{event_id}");
    let open = s.timeline_ui.is_open(&det_key, false);

    let mark = el()
        .size(40.0, 40.0)
        .radius(12.0)
        .center()
        .fill(t.accent_blue.alpha(0.12))
        .child(icon(&g::PUZZLE, 22.0).color(t.accent_blue));

    let mut top = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(mark)
        .child(
            text(title.to_owned())
                .font(TITLE_15)
                .color(t.ink)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if !detail.is_empty() {
        let dk = det_key.clone();
        top = top.child(
            row()
                .role("button")
                .focusable(true)
                .size(26.0, 26.0)
                .center()
                .radius(7.0)
                .hover(t.hover)
                .child(icon(&g::INFO, 15.0).color(t.ink_2))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.toggle_disclosure(&dk, open);
                    tx.animated();
                }),
        );
    }

    let iid_no = iid.clone();
    let iid_yes = iid.clone();
    let actions = row()
        .w_full()
        .gap(8.0)
        .child(el().grow(1.0))
        .child(
            row()
                .role("button")
                .focusable(true)
                .h(34.0)
                .px(13.0)
                .center_y()
                .radius(9.0)
                .hover(t.hover)
                .child(text(if zh { "暂不" } else { "Not now" }).font(STEP_FONT).color(t.ink_2))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({"action": "respond", "id": iid_no, "optionId": "decline"}));
                }),
        )
        .child(
            row()
                .role("button")
                .focusable(true)
                .h(34.0)
                .px(13.0)
                .gap(6.0)
                .center_y()
                .radius(9.0)
                .fill(t.ink)
                .child(icon(&g::CHECK, 14.0).color(t.card_bg))
                .child(text(if zh { "允许" } else { "Allow" }).font(STEP_FONT).color(t.card_bg))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel_action(json!({"action": "respond", "id": iid_yes, "optionId": "confirm"}));
                }),
        );

    let mut card = col()
        .key(format!("plug-appr-{event_id}"))
        .w_full()
        .max_w(600.0)
        .my(12.0)
        .padding(18.0)
        .gap(14.0)
        .radius(16.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .box_shadow(t.card_shadow())
        .child(top)
        .child(actions);

    if open && !detail.is_empty() {
        card = card
            .child(el().w_full().h(1.0).fill(t.border))
            .child(text(detail.to_owned()).font(STEP_FONT).color(t.ink_2).wrap());
    }
    card
}

// ---------------------------------------------------------------------------
// SubagentGroup (DelegationCard.tsx + DelegationCard.css)
// ---------------------------------------------------------------------------

pub struct SubagentItemView {
    pub id: String,
    pub title: String,
    pub status: String,
    pub tone: &'static str, // "ok" | "accent" | "danger" | "warn" | "muted"
    pub running: bool,
    pub meta: String,
    pub snippet: Option<String>,
    pub open_session_id: Option<String>,
    pub tool_name: Option<String>,
    pub input: Option<String>,
    pub output: Option<String>,
}

pub fn subagent_group_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    key: &str,
    items_list: &[SubagentItemView],
    zh: bool,
) -> El {
    if items_list.is_empty() {
        return el();
    }
    let open_key = format!("sg:{key}");
    let open = s.timeline_ui.is_open(&open_key, true);
    let running_cnt = items_list.iter().filter(|i| i.running).count();
    let done_cnt = items_list.iter().filter(|i| i.tone == "ok").count();
    let failed_cnt = items_list.iter().filter(|i| i.tone == "danger").count();
    let count = items_list.len();

    let title = if zh {
        format!("{count} 个子 Agent")
    } else if count == 1 {
        "1 subagent".into()
    } else {
        format!("{count} subagents")
    };

    let mut tally = Vec::new();
    if running_cnt > 0 {
        tally.push(if zh {
            format!("{running_cnt} 运行中")
        } else {
            format!("{running_cnt} running")
        });
    }
    if done_cnt > 0 {
        tally.push(if zh {
            format!("{done_cnt} 已完成")
        } else {
            format!("{done_cnt} done")
        });
    }
    if failed_cnt > 0 {
        tally.push(if zh {
            format!("{failed_cnt} 失败")
        } else {
            format!("{failed_cnt} failed")
        });
    }
    let subtitle = if tally.is_empty() {
        items_list[0].status.clone()
    } else {
        tally.join(" · ")
    };

    let badge = el()
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .fill(t.badge)
        .border(1.0, t.border)
        .child(icon(&g::BOT, 17.0).color(t.ink_2));

    let chev = icon(&g::CHEVRON_DOWN, 16.0)
        .color(t.muted)
        .icon_rotation(if open { 0.0 } else { -FRAC_PI_2 });
    let ok_toggle = open_key.clone();
    let header = row()
        .role("button")
        .focusable(true)
        .expanded(open)
        .w_full()
        .pt(4.0)
        .pb(12.0)
        .px(2.0)
        .gap(12.0)
        .center_y()
        .radius(10.0)
        .hover(t.hover)
        .child(badge)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(title).font(TITLE_14).color(t.ink).truncate())
                .child(text(subtitle).font(LABEL_12).color(t.muted).truncate()),
        )
        .child(chev)
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.timeline_ui.toggle_disclosure(&ok_toggle, open);
            tx.animated();
        });

    let mut group_el = col()
        .key(format!("sg-{key}"))
        .w_full()
        .mt(16.0)
        .mb(18.0)
        .child(header);

    if open {
        let mut panel = col()
            .w_full()
            .padding(10.0)
            .gap(6.0)
            .radius(18.0)
            .clip_soft(0.0)
            .border(1.0, t.border)
            .fill(t.sg_surface);

        for item in items_list {
            let dot_color = match item.tone {
                "ok" => t.added,
                "accent" => t.accent_blue,
                "danger" => t.removed,
                "warn" => t.accent_amber,
                _ => t.muted,
            };
            let mut dot = el().size(9.0, 9.0).radius(4.5).fill(dot_color);
            if item.running && !s.reduce_motion {
                dot = dot.child(
                    el().size(15.0, 15.0)
                        .absolute(-3.0, -3.0)
                        .radius(7.5)
                        .border(1.5, t.accent_blue)
                        .sequence(Sequence::new(DOT_PULSE).repeating().fps(24.0))
                        .inert(),
                );
            }

            let mut main = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(7.0)
                        .child(
                            text(item.title.clone())
                                .font(TITLE_14)
                                .color(t.ink)
                                .min_w(0.0)
                                .shrink()
                                .truncate(),
                        )
                        .child(text("·").font(STEP_FONT).color(t.muted).opacity(0.65))
                        .child(text(item.status.clone()).font(STEP_FONT_MED).color(dot_color))
                        .child(el().grow(1.0))
                        .children(
                            item.open_session_id
                                .is_some()
                                .then(|| icon(&g::CHEVRON_RIGHT, 16.0).color(t.muted)),
                        ),
                )
                .child(
                    row().mt(5.0).gap(7.0).center_y().child(
                        text(item.meta.clone())
                            .font(STEP_FONT)
                            .color(t.muted)
                            .truncate(),
                    ),
                );

            if let Some(snip) = item.snippet.as_deref() {
                main = main.child(
                    text(snip.to_owned())
                        .font(COMMENTARY_FONT)
                        .color(t.ink_2)
                        .wrap()
                        .mt(7.0),
                );
            }

            // Raw call details when not directly opening a child session
            let has_details =
                item.open_session_id.is_none() && (item.input.is_some() || item.output.is_some());
            if has_details {
                let dkey = format!("sg-det:{}", item.id);
                let dopen = s.timeline_ui.is_open(&dkey, false);
                let dkc = dkey.clone();
                main = main.child(
                    row().mt(10.0).child(
                        row()
                            .role("button")
                            .focusable(true)
                            .px(9.0)
                            .py(4.0)
                            .gap(5.0)
                            .center_y()
                            .radius(7.0)
                            .border(1.0, t.border)
                            .fill(t.ink.alpha(0.03))
                            .hover(t.hover)
                            .child(icon(&g::SQUARE_TERMINAL, 12.0).color(t.muted))
                            .child(
                                text(if zh { "调用详情" } else { "Call details" })
                                    .font(LABEL_12)
                                    .color(t.muted),
                            )
                            .child(
                                icon(
                                    if dopen {
                                        &g::CHEVRON_DOWN
                                    } else {
                                        &g::CHEVRON_RIGHT
                                    },
                                    12.0,
                                )
                                .color(t.muted),
                            )
                            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                s.timeline_ui.toggle_disclosure(&dkc, dopen);
                                tx.animated();
                            }),
                    ),
                );
                if dopen {
                    let mut det_box = col().w_full().mt(10.0).pt(10.0).gap(7.0);
                    if let Some(tn) = item.tool_name.as_deref() {
                        det_box = det_box.child(text(tn.to_owned()).font(MONO_11).color(t.muted));
                    }
                    for raw in [item.input.as_deref(), item.output.as_deref()]
                        .into_iter()
                        .flatten()
                    {
                        det_box = det_box.child(scroller(format!("sgd-{}-{}", item.id, raw.len())).build::<Desktop>(
                            p,
                            col()
                                .w_full()
                                .max_h(220.0)
                                .radius(9.0)
                                .border(1.0, t.border)
                                .fill(t.tc_surface),
                            col().w_full().px(12.0).py(10.0).child(
                                text(raw.to_owned())
                                    .font(MONO_11)
                                    .color(t.ink_2)
                                    .wrap()
                                    .selectable(true)
                                    .w_full(),
                            ),
                        ));
                    }
                    main = main.child(det_box);
                }
            }

            let mut row_el = row()
                .key(format!("sg-row-{}", item.id))
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(12.0)
                .radius(12.0)
                .child(el().pt(6.0).child(dot))
                .child(main);

            if let Some(sid) = item.open_session_id.clone() {
                row_el = row_el
                    .role("button")
                    .focusable(true)
                    .hover(t.hover)
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.select(sid.clone());
                    });
            }
            panel = panel.child(row_el);
        }
        group_el = group_el.child(panel);
    }

    if s.reduce_motion {
        group_el
    } else {
        group_el.sequence(Sequence::new(SUBAGENT_ENTER).release())
    }
}

pub fn native_subagent_item(ev: &ProjectedEvent, sub: &SubagentMeta, tool_name: &str, input: Option<&str>, output: Option<&str>, status: ToolStatus, zh: bool) -> SubagentItemView {
    let eff = if status == ToolStatus::Failed {
        ToolStatus::Failed
    } else {
        sub.status.unwrap_or(status)
    };
    let (tone, status_str) = match (eff, zh) {
        (ToolStatus::Running, true) => ("accent", if sub.background { "后台运行中" } else { "运行中" }),
        (ToolStatus::Running, false) => ("accent", if sub.background { "Running in background" } else { "Running" }),
        (ToolStatus::Done, true) => ("ok", "已完成"),
        (ToolStatus::Done, false) => ("ok", "Completed"),
        (ToolStatus::Failed, true) => ("danger", "失败"),
        (ToolStatus::Failed, false) => ("danger", "Failed"),
    };
    let agent_label = sub
        .agent_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !crate::timeline_model::is_uuid_like(s))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| if zh { "子 Agent" } else { "Subagent" }.into());
    let title = sub
        .task
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !crate::timeline_model::is_uuid_like(s) && s.chars().count() <= 56)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| agent_label.clone());
    let base_meta = sub
        .model
        .clone()
        .unwrap_or_else(|| if zh { "原生子 Agent" } else { "Native subagent" }.into());
    let meta = if sub.activity_count > 0 {
        if zh {
            format!("{base_meta} · {} 步", sub.activity_count)
        } else {
            format!("{base_meta} · {} steps", sub.activity_count)
        }
    } else {
        base_meta
    };
    let snippet = output
        .filter(|_| eff == ToolStatus::Done)
        .or(sub.task.as_deref())
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .map(|s| s.chars().take(280).collect());

    SubagentItemView {
        id: ev.id.clone(),
        title,
        status: status_str.into(),
        tone,
        running: eff == ToolStatus::Running,
        meta,
        snippet,
        open_session_id: None,
        tool_name: Some(tool_name.to_owned()),
        input: input.map(ToOwned::to_owned),
        output: output.map(ToOwned::to_owned),
    }
}

// ---------------------------------------------------------------------------
// DelegatedTaskCard (features/sessions/DelegatedTaskCard.tsx)
// ---------------------------------------------------------------------------

pub fn delegated_task_card(
    s: &Desktop,
    t: &DetailTokens,
    description: &str,
    parent_session_id: Option<&str>,
    zh: bool,
) -> El {
    let is_long = description.len() > 340 || description.lines().count() > 6;
    let exp_key = "delegated-task-brief".to_owned();
    let expanded = s.timeline_ui.is_open(&exp_key, !is_long);
    let copy_tag = "delegated-brief".to_owned();
    let copied = s.timeline_ui.is_copied(&copy_tag);

    let mut actions = row().gap(6.0).center_y();
    if let Some(pid) = parent_session_id.filter(|v| !v.is_empty()) {
        let pid_owned = pid.to_owned();
        actions = actions.child(
            row()
                .role("button")
                .focusable(true)
                .size(26.0, 26.0)
                .center()
                .radius(7.0)
                .hover(t.hover)
                .help(if zh { "返回主会话" } else { "Back to parent session" })
                .child(icon(&g::CORNER_UP_LEFT, 13.0).color(t.ink_3))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.select(pid_owned.clone());
                }),
        );
    }
    let desc_copy = description.to_owned();
    actions = actions.child(
        row()
            .role("button")
            .focusable(true)
            .size(26.0, 26.0)
            .center()
            .radius(7.0)
            .hover(t.hover)
            .child(
                icon(if copied { &g::CHECK } else { &g::COPY }, 13.0).color(if copied {
                    t.added
                } else {
                    t.ink_3
                }),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                tx.copy(desc_copy.clone());
                s.timeline_ui.mark_copied(copy_tag.clone(), s.clock);
                tx.wake_at(s.clock + 1.65);
            }),
    );
    if is_long {
        let ek = exp_key.clone();
        actions = actions.child(
            row()
                .role("button")
                .focusable(true)
                .h(26.0)
                .px(8.0)
                .gap(4.0)
                .center_y()
                .radius(7.0)
                .border(1.0, t.border)
                .hover(t.hover)
                .child(
                    text(if expanded {
                        if zh { "收起" } else { "Collapse" }
                    } else if zh {
                        "展开"
                    } else {
                        "Expand"
                    })
                    .font(LABEL_11)
                    .color(t.ink_2),
                )
                .child(
                    icon(
                        if expanded {
                            &g::CHEVRON_UP
                        } else {
                            &g::CHEVRON_DOWN
                        },
                        13.0,
                    )
                    .color(t.ink_3),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.toggle_disclosure(&ek, expanded);
                    tx.animated();
                }),
        );
    }

    let header = row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .center_y()
        .gap(8.0)
        .child(
            el().size(22.0, 22.0)
                .radius(7.0)
                .center()
                .fill(t.accent_blue.alpha(0.10))
                .child(icon(&g::CLIPBOARD_LIST, 13.0).color(t.accent_blue)),
        )
        .child(
            text(if zh { "任务上下文" } else { "Task details" })
                .font(TextStyle::new(12.5, 580.0).lh(18.0))
                .color(t.ink),
        )
        .child(el().grow(1.0))
        .child(actions);

    let shown = if expanded || !is_long {
        description.to_owned()
    } else {
        format!("{}…", description.chars().take(300).collect::<String>())
    };

    col()
        .key("delegated-task-card")
        .w_full()
        .mt(4.0)
        .mb(14.0)
        .radius(16.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .box_shadow(t.card_shadow())
        .child(header)
        .child(el().w_full().h(1.0).fill(t.border))
        .child(
            col().w_full().px(18.0).py(15.0).child(
                text(shown)
                    .font(TextStyle::new(13.5, 420.0).lh(23.2))
                    .color(t.ink)
                    .wrap()
                    .selectable(true),
            ),
        )
}

// ---------------------------------------------------------------------------
// WorkflowPlanCard (features/sessions/WorkflowPlanCard.tsx)
// ---------------------------------------------------------------------------

pub fn workflow_plan_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    plan: &Value,
    status_override: Option<&str>,
    zh: bool,
) -> El {
    let status = status_override
        .or_else(|| plan["status"].as_str())
        .unwrap_or("pending");
    let pending = status == "pending";
    let name = plan["template"]["name"]
        .as_str()
        .or_else(|| plan["name"].as_str())
        .unwrap_or(if zh { "工作流执行计划" } else { "Workflow execution plan" });
    let summary = str_at(plan, "summary");
    let nodes = crate::timeline::items(&plan["template"]["nodes"]);
    let (status_label, tone_color) = match (status, zh) {
        ("pending", true) => ("待确认", t.accent_amber),
        ("pending", false) => ("Awaiting approval", t.accent_amber),
        ("approved" | "running", true) => ("已确认", t.accent_blue),
        ("approved" | "running", false) => ("Approved", t.accent_blue),
        ("completed", true) => ("已完成", t.added),
        ("completed", false) => ("Completed", t.added),
        ("rejected" | "failed", true) => ("已拒绝", t.removed),
        ("rejected" | "failed", false) => ("Rejected", t.removed),
        _ => (status, t.muted),
    };

    let header = col()
        .w_full()
        .pt(20.0)
        .px(22.0)
        .pb(16.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(icon(&g::WORKFLOW, 13.0).color(t.ink_3))
                .child(
                    text(if zh { "执行计划" } else { "Execution plan" })
                        .font(LABEL_12)
                        .color(t.ink_3),
                )
                .child(text("·").font(LABEL_12).color(t.ink_3))
                .child(
                    text(if zh {
                        format!("{} 个节点", nodes.len())
                    } else {
                        format!("{} nodes", nodes.len())
                    })
                    .font(LABEL_12)
                    .color(t.ink_3),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(el().size(7.0, 7.0).radius(3.5).fill(tone_color))
                        .child(text(status_label).font(LABEL_12).color(tone_color)),
                ),
        )
        .child(text(name.to_owned()).font(TITLE_17).color(t.ink).mt(8.0).wrap())
        .children((!summary.is_empty()).then(|| {
            text(summary.to_owned())
                .font(COMMENTARY_FONT)
                .color(t.ink_2)
                .wrap()
                .mt(7.0)
        }));

    let mut list = col().w_full().px(18.0).pb(18.0).gap(8.0);
    for (idx, node) in nodes.iter().enumerate() {
        let nname = str_at(node, "name");
        let role = str_at(node, "role");
        let task = str_at(node, "task");
        let nkey = format!("wfp:{event_id}:{idx}");
        let nopen = s.timeline_ui.is_open(&nkey, false);

        let num = el()
            .size(24.0, 24.0)
            .radius(8.0)
            .center()
            .border(1.0, t.border)
            .fill(t.ink.alpha(0.02))
            .child(text(format!("{:02}", idx + 1)).font(MONO_11).color(t.ink_3));

        let nkc = nkey.clone();
        let mut nhead = row()
            .role("button")
            .focusable(true)
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .hover(t.hover)
            .child(el().size(7.0, 7.0).radius(3.5).fill(t.accent_blue))
            .child(
                text(nname.to_owned())
                    .font(TextStyle::new(14.0, 600.0).lh(19.0))
                    .color(t.ink)
                    .min_w(0.0)
                    .shrink()
                    .truncate(),
            );
        if !role.is_empty() {
            nhead = nhead.child(
                row()
                    .px(7.0)
                    .py(1.5)
                    .radius(10.0)
                    .fill(t.badge)
                    .child(text(role.to_owned()).font(LABEL_11).color(t.ink_2)),
            );
        }
        nhead = nhead
            .child(el().grow(1.0))
            .child(
                icon(
                    if nopen {
                        &g::CHEVRON_UP
                    } else {
                        &g::CHEVRON_DOWN
                    },
                    15.0,
                )
                .color(t.muted),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.toggle_disclosure(&nkc, nopen);
                tx.animated();
            });

        let mut ncard = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .radius(13.0)
            .clip_soft(0.0)
            .border(1.0, t.border)
            .fill(t.ink.alpha(0.02))
            .child(nhead);

        if nopen && !task.is_empty() {
            ncard = ncard.child(
                col().w_full().pl(29.0).pr(14.0).pb(14.0).child(
                    text(task.to_owned())
                        .font(STEP_FONT)
                        .color(t.ink_2)
                        .wrap(),
                ),
            );
        }

        list = list.child(
            row()
                .w_full()
                .gap(10.0)
                .child(el().pt(12.0).child(num))
                .child(ncard),
        );
    }

    let mut card = col()
        .key(format!("wfp-{event_id}"))
        .w_full()
        .mt(16.0)
        .mb(18.0)
        .radius(20.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .box_shadow(t.card_shadow())
        .child(header)
        .child(list);

    let run_id = str_at(plan, "runId");
    if !run_id.is_empty() || !pending {
        let footer = row()
            .w_full()
            .px(20.0)
            .py(14.0)
            .center_y()
            .child(el().grow(1.0))
            .child(
                row()
                    .role("button")
                    .focusable(true)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .center_y()
                    .radius(10.0)
                    .border(1.0, t.border)
                    .fill(t.card_bg)
                    .hover(t.hover)
                    .child(icon(&g::PANEL_RIGHT_OPEN, 14.0).color(t.ink))
                    .child(
                        text(if zh { "查看执行" } else { "View execution" })
                            .font(STEP_FONT_MED)
                            .color(t.ink),
                    )
                    .on_press(|s: &mut Desktop, _: &mut Tx| {
                        s.navigate("panel/workflow", "");
                    }),
            );
        card = card
            .child(el().w_full().h(1.0).fill(t.border))
            .child(footer);
    }

    card
}

// ---------------------------------------------------------------------------
// Secondary Cards: Artifact, Verification, GitMerge, Planner/Recovery, Handoff,
// Activity, ProviderUi, CheckpointReverted, RunStatus, ApprovalResolved
// ---------------------------------------------------------------------------

fn card_shell(t: &DetailTokens, glyph: &'static Icon, title: El, body: Option<El>) -> El {
    let mut c = col().w_full().py(4.0).gap(8.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(icon(glyph, 16.0).color(t.ink_3))
            .child(title),
    );
    if let Some(b) = body {
        c = c.child(b);
    }
    c
}

pub fn artifact_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    artifact_type: &str,
    name: &str,
    path: Option<&str>,
    content: Option<&str>,
    zh: bool,
) -> El {
    let heading = if artifact_type == "image" {
        if zh { "生成的图片" } else { "Generated image" }.to_owned()
    } else {
        name.to_owned()
    };
    let body = if artifact_type == "image" && path.is_some() {
        let p_str = path.unwrap();
        let p_ctx = p_str.to_owned();
        col()
            .w_full()
            .radius(12.0)
            .clip_soft(0.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .child(render_local_image(s, t, p_str, name, 480.0))
            .child(el().w_full().h(1.0).fill(t.border))
            .child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        text(name.to_owned())
                            .font(LABEL_12)
                            .color(t.ink_3)
                            .min_w(0.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(el().grow(1.0))
                    .child(super::preview::file_quick_actions(
                        s,
                        t,
                        p_str,
                        None,
                        &format!("art-{event_id}"),
                        zh,
                    )),
            )
            .on_secondary_press(move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                let resolved = super::markdown::resolve_path_against_project(s, &p_ctx);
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
    } else {
        let display = path
            .or_else(|| content.filter(|c| !c.trim().is_empty()))
            .unwrap_or(name)
            .to_owned();
        let mut r = row()
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .radius(12.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .child(
                text(display)
                    .font(MONO_12)
                    .color(t.ink_2)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        if let Some(fp) = path {
            let owned = fp.to_owned();
            let owned_ctx = fp.to_owned();
            r = r
                .child(super::preview::file_quick_actions(
                    s,
                    t,
                    fp,
                    None,
                    &format!("art-{event_id}"),
                    zh,
                ))
                .role("button")
                .focusable(true)
                .hover(t.hover)
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    open_timeline_file(s, &owned, tx);
                })
                .on_secondary_press(
                    move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                        let resolved =
                            super::markdown::resolve_path_against_project(s, &owned_ctx);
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
                );
        }
        r
    };
    col().key(format!("art-{event_id}")).w_full().child(card_shell(
        t,
        &g::IMAGE_ICON,
        text(heading).font(STEP_FONT).color(t.ink_3),
        Some(body),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn verification_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    event_id: &str,
    command: &str,
    status: &str,
    duration_ms: Option<u64>,
    log: &str,
    zh: bool,
) -> El {
    let (st_label, st_col) = match (status, zh) {
        ("passed", true) => ("通过", t.added),
        ("passed", false) => ("Passed", t.added),
        ("failed", true) => ("失败", t.removed),
        ("failed", false) => ("Failed", t.removed),
        (_, true) => ("运行中", t.accent_blue),
        (_, false) => ("Running", t.accent_blue),
    };
    let mut title = row()
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .grow(1.0)
        .shrink()
        .child(text(if zh { "验收" } else { "Verification" }).font(STEP_FONT).color(t.ink_3))
        .child(
            text(command.to_owned())
                .font(MONO_12)
                .color(t.ink_3)
                .min_w(0.0)
                .shrink()
                .truncate(),
        )
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .center_y()
                .radius(11.0)
                .border(1.0, st_col.alpha(0.3))
                .fill(st_col.alpha(0.1))
                .child(text(st_label).font(LABEL_11).color(st_col)),
        );
    if let Some(ms) = duration_ms.filter(|_| status != "running") {
        title = title.child(
            text(format!("{:.1}s", ms as f64 / 1000.0))
                .font(MONO_11)
                .color(t.ink_3),
        );
    }

    let body = (!log.is_empty()).then(|| {
        let lkey = format!("ver-log:{event_id}");
        let open = s.timeline_ui.is_open(&lkey, false);
        let lkc = lkey.clone();
        let mut box_el = col()
            .w_full()
            .radius(12.0)
            .clip_soft(0.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .child(
                row()
                    .role("button")
                    .focusable(true)
                    .w_full()
                    .px(14.0)
                    .py(8.0)
                    .center_y()
                    .hover(t.hover)
                    .child(text(if zh { "日志" } else { "Log" }).font(LABEL_12).color(t.ink_3))
                    .child(el().grow(1.0))
                    .child(
                        icon(
                            if open {
                                &g::CHEVRON_UP
                            } else {
                                &g::CHEVRON_DOWN
                            },
                            14.0,
                        )
                        .color(t.ink_3),
                    )
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.timeline_ui.toggle_disclosure(&lkc, open);
                        tx.animated();
                    }),
            );
        if open {
            box_el = box_el
                .child(el().w_full().h(1.0).fill(t.border))
                .child(scroller(format!("vlog-{event_id}")).build::<Desktop>(
                    p,
                    col().w_full().max_h(224.0),
                    col().w_full().px(14.0).py(10.0).child(
                        text(log.to_owned())
                            .font(MONO_12)
                            .color(t.ink_2)
                            .wrap()
                            .selectable(true)
                            .w_full(),
                    ),
                ));
        }
        box_el
    });

    col().key(format!("ver-{event_id}")).w_full().child(card_shell(
        t,
        &g::FLASK_CONICAL,
        title,
        body,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn git_merge_card(
    t: &DetailTokens,
    event_id: &str,
    status: &str,
    source_branch: &str,
    target_branch: &str,
    commit: Option<&str>,
    paths: &[String],
    zh: bool,
) -> El {
    let (lbl, col_tone) = match (status, zh) {
        ("completed", true) => ("已合并", t.added),
        ("completed", false) => ("Merged", t.added),
        ("conflict", true) => ("存在冲突", t.removed),
        ("conflict", false) => ("Conflict", t.removed),
        (_, true) => ("合并中", t.accent_blue),
        (_, false) => ("Merging", t.accent_blue),
    };
    let title = row()
        .gap(8.0)
        .center_y()
        .child(text(if zh { "Git 合并" } else { "Git merge" }).font(STEP_FONT).color(t.ink_3))
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .center_y()
                .radius(11.0)
                .border(1.0, col_tone.alpha(0.3))
                .fill(col_tone.alpha(0.1))
                .child(text(lbl).font(LABEL_11).color(col_tone)),
        );
    let mut body = col()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(6.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .child(
            text(format!("{source_branch} → {target_branch}"))
                .font(MONO_12)
                .color(t.ink_2)
                .wrap(),
        );
    if let Some(c) = commit {
        body = body.child(text(format!("commit {c}")).font(MONO_11).color(t.ink_3));
    }
    if !paths.is_empty() {
        body = body.child(
            text(if zh { "冲突文件" } else { "Conflicted files" })
                .font(LABEL_12)
                .color(t.removed),
        );
        for p in paths {
            body = body.child(text(p.clone()).font(MONO_11).color(t.removed).wrap());
        }
    }
    col()
        .key(format!("gm-{event_id}"))
        .w_full()
        .child(card_shell(t, &g::GIT_BRANCH, title, Some(body)))
}

pub fn decision_card(
    t: &DetailTokens,
    event_id: &str,
    badge: &str,
    badge_color: Color,
    rationale: &str,
) -> El {
    let title = row()
        .h(22.0)
        .px(9.0)
        .center_y()
        .radius(11.0)
        .border(1.0, badge_color.alpha(0.3))
        .fill(badge_color.alpha(0.1))
        .child(text(badge.to_owned()).font(LABEL_11).color(badge_color));
    let body = col()
        .w_full()
        .px(14.0)
        .py(10.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .child(text(rationale.to_owned()).font(STEP_FONT).color(t.ink_2).wrap());
    col()
        .key(format!("dec-{event_id}"))
        .w_full()
        .child(card_shell(t, &g::GIT_BRANCH, title, Some(body)))
}

pub fn activity_line(
    s: &Desktop,
    t: &DetailTokens,
    event: &ProjectedEvent,
    phase: &str,
    detail: Option<&str>,
    zh: bool,
) -> Option<El> {
    if phase == "stopped" {
        return Some(
            row()
                .key(format!("act-{}", event.id))
                .w_full()
                .py(4.0)
                .child(text(if zh { "已停止" } else { "Stopped" }).font(STEP_FONT).color(t.ink_3)),
        );
    }
    if phase != "starting" {
        return None;
    }
    let key = format!("act-init:{}", event.id);
    let open = s.timeline_ui.is_open(&key, false);
    let kc = key.clone();
    let mut box_el = col().key(format!("act-{}", event.id)).w_full().py(4.0).child(
        row()
            .role("button")
            .focusable(true)
            .gap(4.0)
            .center_y()
            .child(
                icon(
                    if open {
                        &g::CHEVRON_DOWN
                    } else {
                        &g::CHEVRON_RIGHT
                    },
                    12.0,
                )
                .color(t.ink_3),
            )
            .child(
                text(if zh {
                    "会话已初始化"
                } else {
                    "Initialized session"
                })
                .font(STEP_FONT)
                .color(t.ink_3),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.toggle_disclosure(&kc, open);
                tx.animated();
            }),
    );
    if open {
        let info = match detail.map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => format!("{} · {d}", format_timestamp_short(&event.timestamp)),
            None => format_timestamp_short(&event.timestamp),
        };
        box_el = box_el.child(
            text(info)
                .font(LABEL_12)
                .color(t.ink_3)
                .pl(16.0)
                .mt(2.0)
                .wrap(),
        );
    }
    Some(box_el)
}

pub fn provider_ui_card(
    s: &Desktop,
    t: &DetailTokens,
    event_id: &str,
    method: &str,
    msg: &str,
    url: Option<&str>,
    zh: bool,
) -> Option<El> {
    if method == "open_url" {
        let link = url?.to_owned();
        let link_ctx = link.clone();
        let label = if msg.trim().is_empty() {
            if zh { "打开授权链接 ↗" } else { "Open authorization link ↗" }.to_owned()
        } else {
            format!("{msg} ↗")
        };
        return Some(
            row().key(format!("pui-{event_id}")).w_full().py(4.0).child(
                text(label)
                    .font(STEP_FONT)
                    .color(t.accent_blue)
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.command(Action::Navigate, "external", json!({ "url": link }));
                    })
                    .on_secondary_press(
                        move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                            s.timeline_ui.open_context_menu(
                                super::preview::ContextTarget::WebUrl {
                                    url: link_ctx.clone(),
                                },
                                pos.x,
                                pos.y,
                            );
                            tx.animated();
                        },
                    ),
            ),
        );
    }
    if method != "notify" || msg.trim().is_empty() {
        return None;
    }
    if msg.starts_with("[billion-context-pi] Unsupported host:") {
        let key = format!("pui-compat:{event_id}");
        let open = s.timeline_ui.is_open(&key, false);
        let body = open.then(|| {
            col()
                .w_full()
                .px(12.0)
                .py(9.0)
                .radius(8.0)
                .border(1.0, t.border)
                .fill(t.surface)
                .child(text(msg.to_owned()).font(MONO_12).color(t.ink_2).wrap().selectable(true))
        });
        return Some(process_disclosure(DisclosureSpec {
            key: format!("pui-c-{event_id}"),
            glyph: &g::INFO,
            glyph_color: None,
            label: if zh {
                "扩展兼容性提示 · billion-context-pi"
            } else {
                "Extension compatibility · billion-context-pi"
            }
            .into(),
            label_color: None,
            label_weight: None,
            badge: None,
            preview: None,
            preview_text: None,
            preview_title: None,
            preview_mono: false,
            preview_color: None,
            retain_preview: false,
            accessory: None,
            open,
            running: false,
            failed: false,
            reduced: s.reduce_motion,
            expandable: true,
            toggle_key: Some(key),
            body_rail: false,
            body,
            tokens: t,
        }));
    }
    Some(
        row()
            .key(format!("pui-{event_id}"))
            .w_full()
            .py(4.0)
            .child(text(msg.to_owned()).font(STEP_FONT).color(t.ink_2).wrap()),
    )
}

pub fn centered_log_line(t: &DetailTokens, key: &str, content: String) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .py(3.0)
        .center()
        .child(text(content).font(LABEL_12).color(t.ink_3).wrap())
}

// ---------------------------------------------------------------------------
// Local Image Helper & ImageLightbox (TimelineImage.tsx + ImageLightbox.tsx)
// ---------------------------------------------------------------------------

pub fn render_local_image(
    s: &Desktop,
    t: &DetailTokens,
    path: &str,
    name: &str,
    max_h: f32,
) -> El {
    let p_owned = path.to_owned();
    let p_ctx = path.to_owned();
    let n_owned = name.to_owned();
    if let Some(img) = s.timeline_ui.cached_image(path) {
        return el()
            .w_full()
            .h(max_h.min(260.0))
            .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
            .role("button")
            .focusable(true)
            .help("点击查看大图")
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.open_lightbox(p_owned.clone(), n_owned.clone());
                tx.animated();
            })
            .on_secondary_press(
                move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                    let resolved = super::markdown::resolve_path_against_project(s, &p_ctx);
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
            );
    }
    row()
        .w_full()
        .h(96.0)
        .center()
        .gap(8.0)
        .role("button")
        .focusable(true)
        .hover(t.hover)
        .child(icon(&g::IMAGE_ICON, 18.0).color(t.ink_3))
        .child(text(name.to_owned()).font(LABEL_12).color(t.ink_3))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.timeline_ui.open_lightbox(p_owned.clone(), n_owned.clone());
            tx.animated();
        })
        .on_secondary_press(
            move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                let resolved = super::markdown::resolve_path_against_project(s, &p_ctx);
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
        )
}

pub fn image_lightbox_overlay(
    s: &Desktop,
    t: &DetailTokens,
    (win_w, win_h): (f32, f32),
    zh: bool,
) -> Option<El> {
    let lb = s.timeline_ui.lightbox.as_ref()?;
    let zoom_pct = (lb.zoom * 100.0).round() as i32;
    let modal_w = (win_w * 0.88).min(1152.0).max(320.0);
    let modal_h = (win_h * 0.80).max(280.0);
    let path_for_open = lb.path.clone();
    let path_for_copy = lb.path.clone();
    let path_for_link = lb.path.clone();
    let path_for_reveal = lb.path.clone();
    let path_for_save = lb.path.clone();
    let lb_copied_path = s.timeline_ui.is_copied("lb-path");
    let lb_copied_link = s.timeline_ui.is_copied("lb-link");

    let tool_btn = |glyph: &'static Icon, tip: &str, act: Box<dyn Fn(&mut Desktop, &mut Tx)>| {
        row()
            .role("button")
            .focusable(true)
            .size(32.0, 32.0)
            .center()
            .radius(8.0)
            .hover(t.hover)
            .help(tip.to_owned())
            .child(icon(glyph, 16.0).color(t.ink_2))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| act(s, tx))
    };

    let toolbar = row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(4.0)
        .center_y()
        .child(
            text(lb.name.clone())
                .font(TextStyle::new(14.0, 550.0).lh(20.0))
                .color(t.ink)
                .min_w(0.0)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(tool_btn(
            &g::ZOOM_OUT,
            if zh { "缩小" } else { "Zoom out" },
            Box::new(|s, _| s.timeline_ui.lightbox_zoom(1.0 / 1.25)),
        ))
        .child(
            row()
                .w(48.0)
                .center()
                .child(text(format!("{zoom_pct}%")).font(MONO_12).color(t.ink_3)),
        )
        .child(tool_btn(
            &g::ZOOM_IN,
            if zh { "放大" } else { "Zoom in" },
            Box::new(|s, _| s.timeline_ui.lightbox_zoom(1.25)),
        ))
        .child(tool_btn(
            &g::ROTATE_CCW,
            if zh { "重置" } else { "Reset" },
            Box::new(|s, _| s.timeline_ui.lightbox_reset()),
        ))
        .child(el().w(1.0).h(20.0).mx(4.0).fill(t.border))
        .child(tool_btn(
            if lb_copied_path { &g::CHECK } else { &g::COPY },
            if lb_copied_path {
                if zh { "已复制路径" } else { "Path copied" }
            } else if zh {
                "复制路径"
            } else {
                "Copy path"
            },
            Box::new(move |s, tx| {
                tx.copy(path_for_copy.clone());
                s.timeline_ui.mark_copied("lb-path".into(), s.clock);
                tx.wake_at(s.clock + 1.65);
            }),
        ))
        .child(tool_btn(
            if lb_copied_link { &g::CHECK } else { &g::LINK2 },
            if lb_copied_link {
                if zh { "已复制链接" } else { "Link copied" }
            } else if zh {
                "复制文件链接 (file://)"
            } else {
                "Copy file link (file://)"
            },
            Box::new(move |s, tx| {
                tx.copy(super::preview::path_to_file_url(&path_for_link));
                s.timeline_ui.mark_copied("lb-link".into(), s.clock);
                tx.wake_at(s.clock + 1.65);
            }),
        ))
        .child(tool_btn(
            &g::FOLDER_OPEN,
            if zh { "在文件夹中显示" } else { "Reveal in Explorer" },
            Box::new(move |_s, _tx| {
                super::preview::reveal_in_folder(&path_for_reveal);
            }),
        ))
        .child(tool_btn(
            &g::EXTERNAL_LINK,
            if zh { "用系统应用打开" } else { "Open in default app" },
            Box::new(move |_s, tx| {
                let _ = tx.open_path(std::path::Path::new(&path_for_open));
            }),
        ))
        .child(tool_btn(
            &g::DOWNLOAD,
            if zh { "另存为..." } else { "Save as..." },
            Box::new(move |s, tx| {
                super::preview::save_local_file_as(s, tx, path_for_save.clone());
            }),
        ))
        .child(el().w(1.0).h(20.0).mx(4.0).fill(t.border))
        .child(tool_btn(
            &g::X,
            if zh { "关闭" } else { "Close" },
            Box::new(|s, tx| {
                s.timeline_ui.close_lightbox();
                tx.animated();
            }),
        ));

    let stage_child = if let Some(img) = s.timeline_ui.cached_image_sized(&lb.path, 1280.0) {
        el().w(((modal_w - 48.0) * lb.zoom).min(modal_w * 4.0))
            .h(((modal_h - 96.0) * lb.zoom).min(modal_h * 4.0))
            .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
    } else {
        col()
            .center()
            .gap(8.0)
            .child(icon(&g::IMAGE_OFF, 24.0).color(t.ink_3))
            .child(
                text(if zh { "无法加载图片" } else { "Failed to load image" })
                    .font(LABEL_12)
                    .color(t.ink_3),
            )
    };

    let dialog = col()
        .key("image-lightbox-dialog")
        .w(modal_w)
        .h(modal_h)
        .radius(16.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.panel_bg)
        .box_shadow(t.float_shadow())
        .on_press(|_: &mut Desktop, _: &mut Tx| {})
        .child(toolbar)
        .child(el().w_full().h(1.0).fill(t.border))
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .center()
                .padding(24.0)
                .clip_soft(0.0)
                .child(stage_child),
        );

    Some(
        col()
            .key("image-lightbox-backdrop")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(Color::BLACK.alpha(0.32))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.close_lightbox();
                tx.animated();
            })
            .child(dialog),
    )
}

// ---------------------------------------------------------------------------
// TodoGoalCard (features/sessions/TodoGoalCard.tsx)
// ---------------------------------------------------------------------------

pub fn todo_goal_card(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    todos: &[(String, String)],
    zh: bool,
) -> El {
    let expanded = s.timeline_ui.is_open("todo-goal-expanded", true);
    let done = todos.iter().filter(|(_, st)| st == "done").count();
    let current = todos
        .iter()
        .find(|(_, st)| st == "in_progress")
        .or_else(|| todos.iter().find(|(_, st)| st != "done"))
        .map(|(title, _)| title.as_str());

    let header = row()
        .w_full()
        .padding(4.0)
        .gap(4.0)
        .center_y()
        .child(
            row()
                .role("button")
                .focusable(true)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .hover(t.hover)
                .child(icon(&g::LIST_CHECKS, 16.0).color(t.ink_2))
                .child(
                    text(if zh { "目标" } else { "Goal" })
                        .font(TextStyle::new(14.0, 550.0).lh(20.0))
                        .color(t.ink),
                )
                .child(
                    text(format!("{done}/{}", todos.len()))
                        .font(MONO_12)
                        .color(t.ink_3),
                )
                .children((!expanded).then(|| {
                    text(current.unwrap_or("").to_owned())
                        .font(LABEL_12)
                        .color(t.ink_3)
                        .min_w(0.0)
                        .shrink()
                        .truncate()
                }))
                .child(el().grow(1.0))
                .child(
                    icon(
                        if expanded {
                            &g::CHEVRON_UP
                        } else {
                            &g::CHEVRON_DOWN
                        },
                        14.0,
                    )
                    .color(t.ink_3),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui
                        .toggle_disclosure("todo-goal-expanded", expanded);
                    tx.animated();
                }),
        )
        .child(
            row()
                .role("button")
                .focusable(true)
                .size(28.0, 28.0)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .child(icon(&g::X, 14.0).color(t.ink_2))
                .on_press(|s: &mut Desktop, _: &mut Tx| {
                    s.dock.goals = false;
                }),
        );

    let mut card = col()
        .key("todo-goal-card")
        .pin(None, Some(8.0), Some(16.0), None)
        .w(288.0)
        .radius(12.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.card_bg)
        .box_shadow(t.card_shadow())
        .child(header);

    if expanded {
        let mut list = col().w_full().px(12.0).py(8.0).gap(6.0);
        for (title, st) in todos {
            let (glyph, gcol, tcol) = match st.as_str() {
                "done" => (&g::CIRCLE_CHECK, t.added, t.ink_3),
                "in_progress" => (&g::LOADER_CIRCLE, t.ink_2, t.ink_2),
                _ => (&g::CIRCLE, t.ink_3, t.ink_2),
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(el().pt(3.0).child(icon(glyph, 14.0).color(gcol)))
                    .child(
                        text(title.clone())
                            .font(TextStyle::new(13.5, 450.0).lh(20.0))
                            .color(tcol)
                            .wrap()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            );
        }
        card = card
            .child(el().w_full().h(1.0).fill(t.border))
            .child(scroller("todo-goal-list").build::<Desktop>(
                p,
                col().w_full().max_h(240.0),
                list,
            ));
    }

    card
}

// ---------------------------------------------------------------------------
// ConversationNavigator (features/timeline/ConversationNavigator.tsx)
// ---------------------------------------------------------------------------

pub struct NavLocation {
    pub id: String,
    pub row_key: String,
    pub title: String,
    pub timestamp: String,
}

pub fn conversation_navigator(
    s: &Desktop,
    t: &DetailTokens,
    locations: &[NavLocation],
    zh: bool,
) -> Option<El> {
    if locations.len() < 2 {
        return None;
    }
    let hovered = s.timeline_ui.nav_hover;
    let mut track = col().w(24.0).py(8.0).gap(2.0);
    for (idx, loc) in locations.iter().enumerate() {
        let is_last = idx + 1 == locations.len();
        let is_cur = hovered.map_or(is_last, |h| h == idx);
        let bookmarked = s.timeline_ui.is_bookmarked(&loc.id);
        let bar_w = if is_cur {
            18.0
        } else if bookmarked {
            11.0
        } else {
            7.0
        };
        let bar_h = if bookmarked && !is_cur { 3.0 } else { 2.0 };
        let bar_op = if is_cur {
            1.0
        } else if bookmarked {
            0.7
        } else {
            0.28
        };
        let row_key = loc.row_key.clone();
        track = track.child(
            row()
                .key(format!("nav-tick-{idx}"))
                .role("button")
                .focusable(true)
                .w(24.0)
                .h(10.0)
                .px(6.0)
                .center_y()
                .help(loc.title.clone())
                .child(
                    el().w(bar_w)
                        .h(bar_h)
                        .radius(2.0)
                        .fill(t.ink)
                        .opacity(bar_op),
                )
                .on_hover_change(move |s: &mut Desktop, inside, _| {
                    if inside {
                        s.timeline_ui.nav_hover = Some(idx);
                    } else if s.timeline_ui.nav_hover == Some(idx) {
                        s.timeline_ui.nav_hover = None;
                    }
                })
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.set_pinned(false);
                    tx.scroll_into_view_in("nautilo-timeline-scroll", &row_key);
                }),
        );
    }

    let mut rail = row()
        .key("conversation-navigator")
        .pin(Some(4.0), Some(64.0), None, Some(64.0))
        .center_y()
        .child(track);

    if let Some(h_idx) = hovered.filter(|&i| i < locations.len()) {
        let loc = &locations[h_idx];
        let bm = s.timeline_ui.is_bookmarked(&loc.id);
        let id_bm = loc.id.clone();
        let rk_jump = loc.row_key.clone();
        let preview = col()
            .w(280.0)
            .ml(6.0)
            .pt(12.0)
            .px(14.0)
            .pb(10.0)
            .radius(14.0)
            .border(1.0, t.border)
            .fill(t.card_bg)
            .box_shadow(t.float_shadow())
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        text(loc.title.clone())
                            .font(TextStyle::new(13.0, 600.0).lh(20.0))
                            .color(t.ink)
                            .wrap()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(
                        row()
                            .role("button")
                            .focusable(true)
                            .padding(3.0)
                            .radius(4.0)
                            .hover(t.hover)
                            .child(
                                icon(
                                    if bm {
                                        &g::BOOKMARK_FILLED
                                    } else {
                                        &g::BOOKMARK
                                    },
                                    14.0,
                                )
                                .color(t.ink),
                            )
                            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                                s.timeline_ui.toggle_bookmark(&id_bm);
                            }),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .mt(8.0)
                    .center_y()
                    .child(
                        text(format_timestamp_short(&loc.timestamp))
                            .font(LABEL_11)
                            .color(t.ink_2),
                    )
                    .child(el().grow(1.0))
                    .child(
                        row()
                            .role("button")
                            .focusable(true)
                            .gap(3.0)
                            .center_y()
                            .child(text(if zh { "跳转" } else { "Jump" }).font(LABEL_11).color(t.ink))
                            .child(icon(&g::ARROW_UP_RIGHT, 12.0).color(t.ink))
                            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                s.timeline_ui.set_pinned(false);
                                tx.scroll_into_view_in("nautilo-timeline-scroll", &rk_jump);
                            }),
                    ),
            );
        rail = rail.child(preview);
    }

    Some(rail)
}

// ---------------------------------------------------------------------------
// Back-to-bottom floating capsule (conversation-details.css:549-578)
// ---------------------------------------------------------------------------

pub fn back_to_bottom_pill(t: &DetailTokens, zh: bool) -> El {
    let bg = if t.dark {
        Color::srgb(0x10131b).alpha(0.90)
    } else {
        Color::WHITE.alpha(0.94)
    };
    let border = if t.dark {
        Color::WHITE.alpha(0.12)
    } else {
        Color::srgb(0x0f172a).alpha(0.12)
    };
    row()
        .key("timeline-return-to-bottom")
        .role("button")
        .focusable(true)
        .h(30.0)
        .pl(11.0)
        .pr(13.0)
        .gap(6.0)
        .center_y()
        .radius(15.0)
        .border(1.0, border)
        .fill(bg)
        .hover_border(t.accent_blue.alpha(0.45))
        .press_scale(0.97)
        .hover_motion(HOVER_EASE, HOVER_EASE)
        .box_shadow(t.float_shadow())
        .child(icon(&g::ARROW_DOWN, 14.0).color(t.ink))
        .child(
            text(if zh { "回到底部" } else { "Back to bottom" })
                .font(LABEL_12)
                .color(t.ink),
        )
        .on_press(|s: &mut Desktop, tx: &mut Tx| {
            s.timeline_ui.set_pinned(true);
            if s.reduce_motion {
                tx.instant();
                tx.scroll_to_y(super::SCROLL_KEY, f32::MAX);
            } else {
                tx.scroll_to_bottom(super::SCROLL_KEY);
            }
        })
}

// ---------------------------------------------------------------------------
// Editing message checkpoint-revert banner (above composer)
// ---------------------------------------------------------------------------

pub fn editing_message_banner(s: &Desktop, p: &Pal) -> Option<El> {
    let (_, orig) = s.draft.editing_message.as_ref()?;
    let zh = !s.settings.english();
    let preview: String = orig
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(56)
        .collect();
    let title = if zh {
        format!("正在编辑历史消息（发送后将回退该轮并重新执行）：{preview}")
    } else {
        format!("Editing message (reverts checkpoint on send): {preview}")
    };
    Some(
        row()
            .key("composer-editing-banner")
            .w_full()
            .min_h(34.0)
            .px(12.0)
            .py(6.0)
            .gap(8.0)
            .center_y()
            .radius(12.0)
            .border(1.0, p.info.alpha(0.35))
            .fill(p.info.alpha(if p.dark { 0.14 } else { 0.08 }))
            .child(icon(&g::ROTATE_CCW, 14.0).color(p.info))
            .child(
                text(title)
                    .font(LABEL_12)
                    .color(p.text)
                    .min_w(0.0)
                    .shrink()
                    .truncate(),
            )
            .child(el().grow(1.0))
            .child(
                row()
                    .role("button")
                    .focusable(true)
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .hover(p.hover)
                    .child(
                        text(if zh { "取消" } else { "Cancel" })
                            .font(LABEL_12)
                            .color(p.muted),
                    )
                    .on_press(|s: &mut Desktop, tx: &mut Tx| {
                        s.draft.editing_message = None;
                        s.draft.edit = rune::TextEdit::new("");
                        tx.focus("prompt", false);
                    }),
            ),
    )
}

// ---------------------------------------------------------------------------
// QueuedFollowUpBar (1:1 port of features/sessions/QueuedFollowUpBar.tsx)
// ---------------------------------------------------------------------------

pub fn queued_follow_up_bar(s: &Desktop, p: &Pal) -> Option<El> {
    let queued = items(&s.pending["followUps"]);
    if queued.is_empty() {
        return None;
    }
    let zh = !s.settings.english();
    let t = DetailTokens::from_pal(p);
    let mut list = col()
        .key("composer-queued-followups")
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(2.0)
        .radius(14.0)
        .border(1.0, t.border)
        .fill(if p.dark {
            p.layer2.alpha(0.72)
        } else {
            p.layer2.alpha(0.85)
        });

    list = list.child(
        row()
            .w_full()
            .px(6.0)
            .py(3.0)
            .gap(6.0)
            .center_y()
            .child(icon(&g::CLOCK, 12.0).color(t.ink_3))
            .child(
                text(if zh {
                    format!("待发送队列（{} 条）", queued.len())
                } else {
                    format!("Queued follow-ups ({})", queued.len())
                })
                .font(LABEL_11)
                .color(t.ink_3),
            ),
    );

    for item in queued {
        let mid = str_at(item, "messageId").to_owned();
        if mid.is_empty() {
            continue;
        }
        let body = str_at(item, "text").to_owned();
        let one_line: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
        let mid_steer = mid.clone();
        let mid_edit = mid.clone();
        let body_edit = body.clone();
        let mid_del = mid.clone();

        list = list.child(
            row()
                .key(format!("queued-fu-{mid}"))
                .w_full()
                .min_h(30.0)
                .px(6.0)
                .py(3.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .hover(t.hover)
                .child(icon(&g::CORNER_DOWN_RIGHT, 13.0).color(t.ink_3))
                .child(
                    text(one_line)
                        .font(TextStyle::new(13.0, 420.0).lh(18.0))
                        .color(t.ink)
                        .min_w(0.0)
                        .shrink()
                        .truncate()
                        .help(body.clone()),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .role("button")
                        .focusable(true)
                        .h(24.0)
                        .px(7.0)
                        .gap(4.0)
                        .center_y()
                        .radius(6.0)
                        .hover(t.hover)
                        .help(if zh {
                            "立即插入当前运行作为实时引导"
                        } else {
                            "Steer active run immediately"
                        })
                        .child(icon(&g::ZAP, 12.0).color(t.accent_blue))
                        .child(
                            text(if zh { "立即引导" } else { "Steer" })
                                .font(LABEL_12)
                                .color(t.ink_2),
                        )
                        .on_press(move |s: &mut Desktop, _tx: &mut Tx| {
                            s.command(
                                Action::FollowUp(true),
                                "followUp.steer",
                                json!({"messageId": mid_steer}),
                            );
                        }),
                )
                .child(
                    row()
                        .role("button")
                        .focusable(true)
                        .size(24.0, 24.0)
                        .center()
                        .radius(6.0)
                        .hover(t.hover)
                        .help(if zh {
                            "放回输入框编辑"
                        } else {
                            "Move back to editor"
                        })
                        .child(icon(&g::PENCIL, 12.5).color(t.ink_3))
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            s.command(
                                Action::FollowUp(false),
                                "followUp.cancel",
                                json!({"messageId": mid_edit}),
                            );
                            s.draft.edit = rune::TextEdit::new(&body_edit);
                            s.draft.edit.focused = true;
                            tx.focus("prompt", true);
                        }),
                )
                .child(
                    row()
                        .role("button")
                        .focusable(true)
                        .size(24.0, 24.0)
                        .center()
                        .radius(6.0)
                        .hover(t.hover)
                        .help(if zh { "移除" } else { "Remove" })
                        .child(icon(&g::TRASH_2, 12.5).color(t.ink_3))
                        .on_press(move |s: &mut Desktop, _tx: &mut Tx| {
                            s.command(
                                Action::FollowUp(false),
                                "followUp.cancel",
                                json!({"messageId": mid_del}),
                            );
                        }),
                ),
        );
    }

    Some(list)
}

// ---------------------------------------------------------------------------
// Per-turn Modified Files Summary Strip
// ---------------------------------------------------------------------------

pub use crate::timeline_model::TurnFileSummaryItem;

pub fn turn_files_summary_card(
    s: &Desktop,
    t: &DetailTokens,
    run_id: &str,
    files: &[TurnFileSummaryItem],
    zh: bool,
) -> El {
    if files.is_empty() {
        return el();
    }
    let open_key = format!("turn-files:{run_id}");
    let open = s.timeline_ui.is_open(&open_key, false);
    let total_add: usize = files.iter().map(|f| f.additions).sum();
    let total_del: usize = files.iter().map(|f| f.deletions).sum();
    let count = files.len();

    let title = if zh {
        format!("本轮修改了 {count} 个文件")
    } else if count == 1 {
        "Modified 1 file".to_owned()
    } else {
        format!("Modified {count} files")
    };

    let ok_toggle = open_key.clone();
    let mut header = row()
        .key(format!("tfs-hdr-{run_id}"))
        .role("button")
        .focusable(true)
        .expanded(open)
        .w_full()
        .min_h(32.0)
        .px(11.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .hover(t.hover)
        .child(icon(&g::FILE_PEN_LINE, 13.5).color(t.ink_3))
        .child(text(title).font(LABEL_12).color(t.ink_2));

    if total_add > 0 {
        header = header.child(text(format!("+{total_add}")).font(MONO_11).color(t.added));
    }
    if total_del > 0 {
        header = header.child(text(format!("-{total_del}")).font(MONO_11).color(t.removed));
    }
    header = header
        .child(el().grow(1.0))
        .child(
            icon(&g::CHEVRON_DOWN, 14.0)
                .color(t.ink_3)
                .icon_rotation(if open { 0.0 } else { -FRAC_PI_2 }),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.timeline_ui.toggle_disclosure(&ok_toggle, open);
            tx.animated();
        });

    let mut card = col()
        .key(format!("tfs-card-{run_id}"))
        .w_full()
        .mt(4.0)
        .mb(2.0)
        .radius(10.0)
        .clip_soft(0.0)
        .border(1.0, t.border)
        .fill(t.surface)
        .child(header);

    if open {
        card = card.child(el().w_full().h(1.0).fill(t.border));
        let mut rows = col().w_full().py(4.0).gap(1.0);
        for (idx, f) in files.iter().enumerate() {
            let basename = crate::timeline_model::path_basename(&f.path).to_owned();
            let dir_hint = std::path::Path::new(&f.path)
                .parent()
                .and_then(|p| p.to_str())
                .filter(|d| !d.is_empty() && *d != ".")
                .map(ToOwned::to_owned);
            let p_open = f.path.clone();
            let p_ctx = f.path.clone();
            let glyph = match f.change_type.as_str() {
                "added" => &g::FILE_PLUS_2,
                "deleted" => &g::FILE_X,
                _ => &g::FILE_CODE2,
            };
            let glyph_col = match f.change_type.as_str() {
                "added" => t.added,
                "deleted" => t.removed,
                _ => t.ink_3,
            };

            let mut item = row()
                .key(format!("tfs-row-{run_id}-{idx}"))
                .role("button")
                .focusable(true)
                .w_full()
                .min_h(30.0)
                .px(11.0)
                .py(4.0)
                .gap(7.0)
                .center_y()
                .hover(t.hover)
                .child(icon(glyph, 13.0).color(glyph_col))
                .child(
                    text(basename)
                        .font(TextStyle::new(12.5, 500.0).lh(18.0))
                        .color(t.ink)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(dir) = dir_hint {
                item = item.child(
                    text(dir)
                        .font(MONO_105)
                        .color(t.ink_3)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                );
            } else {
                item = item.child(el().grow(1.0));
            }
            if f.additions > 0 {
                item = item.child(text(format!("+{}", f.additions)).font(MONO_105).color(t.added));
            }
            if f.deletions > 0 {
                item = item.child(text(format!("-{}", f.deletions)).font(MONO_105).color(t.removed));
            }
            item = item
                .child(super::preview::file_quick_actions(
                    s,
                    t,
                    &f.path,
                    None,
                    &format!("tfs-{run_id}-{idx}"),
                    zh,
                ))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    super::preview::open_file_preview_or_media(s, &p_open, None, tx);
                })
                .on_secondary_press(move |s: &mut Desktop, pos: rune::PointerPress, tx: &mut Tx| {
                    let resolved = super::markdown::resolve_path_against_project(s, &p_ctx);
                    s.timeline_ui.open_context_menu(
                        super::preview::ContextTarget::LocalFile {
                            path: resolved,
                            line: None,
                        },
                        pos.x,
                        pos.y,
                    );
                    tx.animated();
                });
            rows = rows.child(item);
        }
        card = card.child(rows);
    }

    card
}
