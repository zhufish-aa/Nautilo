//! Isolated Git Worktree control bar & Multi-Agent Arena comparison view.

use super::*;
use crate::ui::session_timeline::preview::{
    open_file_preview_or_media, open_folder_in_explorer, open_terminal_in_dir,
};

fn session_display_agent(s: &Desktop, session: &Value) -> String {
    agent_for(s, session)
        .map(|a| str_at(a, "displayName"))
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let t = str_at(session, "title");
            if t.is_empty() {
                "Agent".into()
            } else {
                t.to_owned()
            }
        })
}

fn live_session_status<'a>(s: &'a Desktop, session: &'a Value) -> &'a str {
    let id = str_at(session, "id");
    if id == s.session {
        s.timeline
            .as_ref()
            .map(Timeline::status)
            .filter(|st| !st.is_empty())
            .unwrap_or_else(|| str_at(session, "status"))
    } else {
        str_at(session, "status")
    }
}

fn is_status_active(status: &str) -> bool {
    matches!(
        status,
        "running" | "streaming" | "waiting_approval" | "waiting_input"
    )
}

fn short_branch_name(branch: &str) -> &str {
    branch.strip_prefix("nautilo/wt/").unwrap_or(branch)
}

/// Renders either the Multi-Agent Arena Command Bar or the single-session Worktree status bar.
pub(super) fn top_strip(s: &Desktop, p: &Pal) -> Option<El> {
    if s.new_project.is_some() || (!s.panel.page.is_empty() && !dock::is_tool(&s.panel.page)) {
        return None;
    }
    let cur = s.current()?;
    let siblings = s.arena_siblings();
    if siblings.len() >= 2 {
        return Some(arena_command_bar(s, p, &siblings));
    }
    let wt_branch = str_at(cur, "worktreeBranch");
    let wt_path = str_at(cur, "nativeWorkingDirectory");
    let merged = cur["worktreeMerged"] == true;
    let base_branch = {
        let b = str_at(cur, "worktreeBaseBranch");
        if b.is_empty() || b == "HEAD" {
            "当前分支"
        } else {
            b
        }
    };
    if !wt_branch.is_empty() && !wt_path.is_empty() {
        return Some(single_worktree_bar(
            s,
            p,
            cur,
            wt_branch,
            wt_path,
            base_branch,
        ));
    }
    if merged {
        return Some(
            col()
                .key("worktree-merged-banner")
                .w_full()
                .child(
                    row()
                        .w_full()
                        .h(34.)
                        .px(16.)
                        .center_y()
                        .gap(8.)
                        .fill(p.success.alpha(if p.dark { 0.08 } else { 0.055 }))
                        .child(icon(&g::CHECK_CIRCLE2, 13.5).color(p.success))
                        .child(label(
                            &format!("此会话的独立 Worktree 已合并到 {base_branch} 并自动清理"),
                            TextStyle::new(12., 480.).lh(17.),
                            p.muted,
                        )),
                )
                .child(rune::hairline(p.border_muted).w_full()),
        );
    }
    None
}

fn single_worktree_bar(
    s: &Desktop,
    p: &Pal,
    cur: &Value,
    wt_branch: &str,
    wt_path: &str,
    base_branch: &str,
) -> El {
    let sid = str_at(cur, "id").to_owned();
    let pid = str_at(cur, "projectId").to_owned();
    let stats = s.worktree_stats.get(&sid);
    let total_files = stats.and_then(|v| v["totalFiles"].as_u64()).unwrap_or(0);
    let additions = stats.and_then(|v| v["additions"].as_u64()).unwrap_or(0);
    let deletions = stats.and_then(|v| v["deletions"].as_u64()).unwrap_or(0);
    let busy = s.busy() || s.worktree_busy;

    let wt_open_dir = wt_path.to_owned();
    let wt_term_dir = wt_path.to_owned();
    let sid_merge = sid.clone();
    let pid_merge = pid.clone();
    let sid_discard = sid.clone();
    let pid_discard = pid.clone();

    let mut left = row()
        .center_y()
        .gap(8.)
        .min_w(0.)
        .shrink()
        .child(
            row()
                .h(22.)
                .px(8.)
                .gap(5.)
                .radius(6.)
                .center_y()
                .border(1., p.success.alpha(if p.dark { 0.36 } else { 0.28 }))
                .fill(p.success.alpha(if p.dark { 0.14 } else { 0.09 }))
                .child(icon(&g::GIT_BRANCH, 12.).color(p.success))
                .child(label(
                    short_branch_name(wt_branch),
                    TextStyle::new(11.5, 580.).lh(15.),
                    p.success,
                )),
        )
        .child(icon(&g::ARROW_RIGHT, 11.5).color(p.faint))
        .child(label(
            base_branch,
            TextStyle::new(12., 500.).lh(16.),
            p.muted,
        ));

    if total_files > 0 {
        left = left.child(
            row()
                .h(22.)
                .px(7.)
                .gap(6.)
                .radius(6.)
                .center_y()
                .fill(p.text.alpha(if p.dark { 0.06 } else { 0.045 }))
                .child(label(
                    &format!("{total_files} 文件"),
                    TextStyle::new(11., 500.).lh(14.),
                    p.muted,
                ))
                .child(label(
                    &format!("+{additions}"),
                    TextStyle::new(11., 600.).lh(14.),
                    p.success,
                ))
                .child(label(
                    &format!("-{deletions}"),
                    TextStyle::new(11., 600.).lh(14.),
                    p.danger,
                )),
        );
    }

    let icon_btn = |key: &'static str,
                    tip: &'static str,
                    glyph: &'static Icon,
                    press: Box<dyn Fn(&mut Desktop, &mut Tx)>| {
        tactile(
            row()
                .key(key)
                .role("button")
                .focusable(true)
                .label(tip)
                .help(tip)
                .size(24., 24.)
                .radius(6.)
                .center()
                .hover(p.hover),
        )
        .child(icon(glyph, 13.).color(p.faint))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| press(s, tx))
    };

    let merge_text = if s.worktree_busy {
        "处理中…".to_owned()
    } else {
        format!("合并到 {base_branch} 并清理")
    };
    let merge_btn = tactile(
        row()
            .key("wt-merge-btn")
            .role("button")
            .focusable(!busy)
            .label("合并并清理")
            .help(format!(
                "将 Worktree 改动合并回 {base_branch} 并自动清理临时分支"
            ))
            .h(26.)
            .px(11.)
            .gap(5.)
            .radius(7.)
            .center_y()
            .linear_gradient(
                135_f32.to_radians(),
                if busy {
                    [(0., p.success.alpha(0.35)), (1., p.success.alpha(0.35))]
                } else {
                    [(0., Color::srgb(0x10b981)), (1., Color::srgb(0x059669))]
                },
            )
            .box_shadow(if busy {
                Shadow::default()
            } else {
                Shadow {
                    y: 1.5,
                    blur: 8.,
                    color: p.success.alpha(0.24),
                    ..Default::default()
                }
            }),
    )
    .child(icon(&g::CHECK, 12.5).color(Color::WHITE))
    .child(label(
        &merge_text,
        TextStyle::new(11.5, 580.).lh(16.),
        Color::WHITE,
    ))
    .on_press(move |s: &mut Desktop, _: &mut Tx| {
        if s.busy() || s.worktree_busy {
            return;
        }
        s.worktree_busy = true;
        s.error.clear();
        s.command(
            Action::WorktreeMerge(false),
            "worktree.merge",
            json!({
                "projectId": pid_merge,
                "sessionId": sid_merge,
            }),
        );
    });

    let discard_btn = tactile(
        row()
            .key("wt-discard-btn")
            .role("button")
            .focusable(!busy)
            .label("丢弃 Worktree")
            .help("丢弃临时 Worktree 与分支，不合并到主工作区")
            .h(26.)
            .px(8.)
            .gap(4.)
            .radius(7.)
            .center_y()
            .border(1., p.border)
            .hover(p.danger.alpha(0.12)),
    )
    .child(icon(&g::TRASH_2, 12.).color(p.danger))
    .child(label(
        "丢弃",
        TextStyle::new(11.5, 500.).lh(16.),
        if busy { p.faint } else { p.danger },
    ))
    .on_press(move |s: &mut Desktop, _: &mut Tx| {
        if s.busy() || s.worktree_busy {
            return;
        }
        s.worktree_busy = true;
        s.error.clear();
        s.command(
            Action::WorktreeDiscard,
            "worktree.discard",
            json!({
                "projectId": pid_discard,
                "sessionId": sid_discard,
            }),
        );
    });

    col()
        .key("worktree-control-bar")
        .w_full()
        .child(
            row()
                .w_full()
                .min_h(40.)
                .pl(14.)
                .pr(16.)
                .py(5.)
                .center_y()
                .gap(8.)
                .flex_wrap()
                .fill(if p.dark {
                    Color::srgb(0x0f1419)
                } else {
                    Color::srgb(0xf7fbf9)
                })
                .child(el().w(3.).h(18.).radius(1.5).fill(p.success))
                .child(left)
                .child(space())
                .child(icon_btn(
                    "wt-open-folder",
                    "在资源管理器中打开 Worktree 目录",
                    &g::FOLDER_OPEN,
                    Box::new(move |_, _| open_folder_in_explorer(&wt_open_dir)),
                ))
                .child(icon_btn(
                    "wt-open-term",
                    "在 Worktree 目录打开系统终端",
                    &g::SQUARE_TERMINAL,
                    Box::new(move |_, _| open_terminal_in_dir(&wt_term_dir)),
                ))
                .child(icon_btn(
                    "wt-refresh-stats",
                    "刷新 Worktree 改动统计",
                    &g::REFRESH_CW,
                    Box::new(|s, _| s.request_worktree_stats()),
                ))
                .child(discard_btn)
                .child(merge_btn),
        )
        .child(rune::hairline(p.border_muted).w_full())
}

fn arena_command_bar(s: &Desktop, p: &Pal, siblings: &[&Value]) -> El {
    let indigo = Color::srgb(if p.dark { 0x818cf8 } else { 0x4f46e5 });
    let mut tabs = row().center_y().gap(6.).flex_wrap().min_w(0.).shrink();

    for sib in siblings {
        let id = str_at(sib, "id").to_owned();
        let active = id == s.session;
        let agent_name = session_display_agent(s, sib);
        let st = live_session_status(s, sib);
        let (st_label, st_color) = state(st, p);
        let merged = sib["worktreeMerged"] == true;
        let stats = s.worktree_stats.get(&id);
        let files_n = stats.and_then(|v| v["totalFiles"].as_u64()).unwrap_or(0);
        let add_n = stats.and_then(|v| v["additions"].as_u64()).unwrap_or(0);
        let del_n = stats.and_then(|v| v["deletions"].as_u64()).unwrap_or(0);

        let mut tab = tactile(
            row()
                .key(format!("arena-tab-{id}"))
                .role("button")
                .focusable(true)
                .label(agent_name.clone())
                .help(format!("切换到 {agent_name}（{st_label}）"))
                .h(28.)
                .px(9.)
                .gap(6.)
                .radius(8.)
                .center_y()
                .border(
                    1.,
                    if active {
                        indigo.alpha(if p.dark { 0.55 } else { 0.42 })
                    } else {
                        p.border
                    },
                )
                .fill(if active {
                    if p.dark {
                        indigo.alpha(0.18)
                    } else {
                        p.layer1
                    }
                } else {
                    p.text.alpha(if p.dark { 0.03 } else { 0.02 })
                })
                .hover(if active {
                    if p.dark {
                        indigo.alpha(0.22)
                    } else {
                        p.layer1
                    }
                } else {
                    p.hover
                })
                .box_shadow(if active && !p.dark {
                    shadow(p, 1., 4., 0.06, 0.0)
                } else {
                    Shadow::default()
                }),
        )
        .child(logo(s, p, sib, 14.))
        .child(label(
            &agent_name,
            TextStyle::new(12., if active { 600. } else { 480. }).lh(16.),
            if active { p.text } else { p.muted },
        ));

        if merged {
            tab = tab.child(
                label("已采纳", TextStyle::new(10.5, 600.).lh(14.), p.success)
                    .px(5.)
                    .py(1.)
                    .radius(4.)
                    .fill(p.success.alpha(0.14)),
            );
        } else {
            tab = tab.child(sidebar::status_dot(st_color, st_label == "运行中"));
            if files_n > 0 {
                tab = tab.child(
                    row()
                        .gap(3.)
                        .center_y()
                        .child(label(
                            &format!("{files_n}f"),
                            TextStyle::new(10.5, 500.).lh(14.),
                            p.faint,
                        ))
                        .child(label(
                            &format!("+{add_n}"),
                            TextStyle::new(10.5, 600.).lh(14.),
                            p.success,
                        ))
                        .child(label(
                            &format!("-{del_n}"),
                            TextStyle::new(10.5, 600.).lh(14.),
                            p.danger,
                        )),
                );
            }
        }

        let click_id = id.clone();
        tab = tab.on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if s.session != click_id {
                s.select(click_id.clone());
            } else if s.arena_compare_open {
                s.arena_compare_open = false;
            }
            tx.animated();
        });
        tabs = tabs.child(tab);
    }

    let compare_open = s.arena_compare_open;
    let compare_btn = tactile(
        row()
            .key("arena-compare-toggle")
            .role("button")
            .focusable(true)
            .label(if compare_open { "返回会话" } else { "并排对比" })
            .help("并排对比各 Agent 的代码修改并一键采纳合并")
            .h(28.)
            .px(10.)
            .gap(5.)
            .radius(8.)
            .center_y()
            .border(
                1.,
                if compare_open {
                    p.border
                } else {
                    indigo.alpha(0.45)
                },
            )
            .fill(if compare_open {
                p.layer1
            } else {
                indigo
            })
            .hover(if compare_open {
                p.hover
            } else {
                indigo.alpha(0.88)
            }),
    )
    .child(
        icon(
            if compare_open {
                &g::MESSAGE_SQUARE
            } else {
                &g::LAYOUT_GRID
            },
            13.,
        )
        .color(if compare_open { p.text } else { Color::WHITE }),
    )
    .child(label(
        if compare_open { "返回对话" } else { "并排对比" },
        TextStyle::new(12., 580.).lh(16.),
        if compare_open { p.text } else { Color::WHITE },
    ))
    .on_press(|s: &mut Desktop, tx: &mut Tx| {
        s.arena_compare_open = !s.arena_compare_open;
        if s.arena_compare_open {
            s.request_worktree_stats();
        }
        tx.animated();
    });

    let refresh_btn = tactile(
        row()
            .key("arena-refresh-stats")
            .role("button")
            .focusable(true)
            .label("刷新对比统计")
            .help("刷新所有 Worktree 的代码变更统计")
            .size(28., 28.)
            .radius(7.)
            .center()
            .hover(p.hover),
    )
    .child(icon(&g::REFRESH_CW, 13.).color(p.faint))
    .on_press(|s: &mut Desktop, tx: &mut Tx| {
        s.request_worktree_stats();
        s.flash_toast("正在刷新所有 Worktree 变更统计…", "info", tx);
    });

    col()
        .key("arena-command-bar")
        .w_full()
        .child(
            row()
                .w_full()
                .min_h(42.)
                .px(16.)
                .py(6.)
                .center_y()
                .gap(10.)
                .flex_wrap()
                .fill(indigo.alpha(if p.dark { 0.08 } else { 0.045 }))
                .child(
                    row()
                        .center_y()
                        .gap(5.)
                        .child(icon(&g::LAYERS, 13.5).color(indigo))
                        .child(label(
                            "多 Agent 对比",
                            TextStyle::new(12., 620.).lh(16.),
                            indigo,
                        )),
                )
                .child(tabs)
                .child(space())
                .child(refresh_btn)
                .child(compare_btn),
        )
        .child(rune::hairline(p.border_muted).w_full())
}

/// Full-canvas side-by-side comparison grid for Multi-Agent Worktree Arena.
pub(super) fn comparison_view(s: &Desktop, p: &Pal, content_width: f32) -> El {
    let siblings = s.arena_siblings();
    let indigo = Color::srgb(if p.dark { 0x818cf8 } else { 0x4f46e5 });
    let base_branch = siblings
        .first()
        .map(|v| str_at(v, "worktreeBaseBranch"))
        .filter(|b| !b.is_empty() && *b != "HEAD")
        .unwrap_or("当前分支");
    let base_commit_short: String = siblings
        .first()
        .map(|v| str_at(v, "worktreeBaseCommit"))
        .unwrap_or_default()
        .chars()
        .take(7)
        .collect();
    let all_ids: Vec<String> = siblings
        .iter()
        .map(|v| str_at(v, "id").to_owned())
        .collect();
    let any_merged = siblings.iter().any(|v| v["worktreeMerged"] == true);

    let subtitle = if base_commit_short.is_empty() {
        format!("基准分支：{base_branch} · 共 {} 个隔离 Worktree 并行方案", siblings.len())
    } else {
        format!(
            "基准分支：{base_branch} · 初始提交 {base_commit_short} · 共 {} 个隔离 Worktree 并行方案",
            siblings.len()
        )
    };

    let hero = row()
        .w_full()
        .center_y()
        .gap(12.)
        .pb(4.)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(
                    row()
                        .center_y()
                        .gap(8.)
                        .child(
                            el().size(28., 28.)
                                .radius(8.)
                                .center()
                                .fill(indigo.alpha(if p.dark { 0.18 } else { 0.10 }))
                                .child(icon(&g::SPARKLES, 15.).color(indigo)),
                        )
                        .child(label(
                            "多 Agent 方案并排对比",
                            TextStyle::new(18., 640.).lh(24.),
                            p.text,
                        )),
                )
                .child(label(
                    &subtitle,
                    TextStyle::new(12.5, 440.).lh(18.),
                    p.faint,
                )),
        )
        .child(
            tactile(
                row()
                    .key("arena-hero-refresh")
                    .role("button")
                    .focusable(true)
                    .label("刷新对比")
                    .h(30.)
                    .px(10.)
                    .gap(5.)
                    .radius(8.)
                    .center_y()
                    .border(1., p.border)
                    .fill(p.layer1)
                    .hover(p.hover),
            )
            .child(icon(&g::REFRESH_CW, 13.).color(p.muted))
            .child(label("刷新 diff 统计", SMALL, p.muted))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                s.request_worktree_stats();
                s.flash_toast("正在刷新变更统计…", "info", tx);
            }),
        );

    let cols = if content_width < 760. {
        1
    } else if siblings.len() == 3 && content_width >= 1040. {
        3
    } else {
        2
    };

    let mut rows_col = col().w_full().gap(16.);
    for chunk in siblings.chunks(cols) {
        let mut r = row().w_full().gap(16.);
        for sib in chunk {
            r = r.child(contender_card(
                s,
                p,
                sib,
                base_branch,
                &all_ids,
                any_merged,
                indigo,
            ));
        }
        // Keep column proportions balanced on incomplete last row
        for _ in chunk.len()..cols {
            r = r.child(el().grow(1.).min_w(0.));
        }
        rows_col = rows_col.child(r);
    }

    let inner = col()
        .w_full()
        .max_w(1260.)
        .px(if content_width < 700. { 14. } else { 24. })
        .py(20.)
        .gap(16.)
        .child(hero)
        .child(rows_col);

    scroller("arena-compare-scroll").build::<Desktop>(
        p,
        col().w_full().grow(1.).min_h(0.).shrink(),
        row()
            .w_full()
            .child(space())
            .child(inner)
            .child(space()),
    )
}

fn contender_card(
    s: &Desktop,
    p: &Pal,
    sib: &Value,
    base_branch: &str,
    all_ids: &[String],
    any_merged: bool,
    indigo: Color,
) -> El {
    let sid = str_at(sib, "id").to_owned();
    let pid = str_at(sib, "projectId").to_owned();
    let wt_path = str_at(sib, "nativeWorkingDirectory").to_owned();
    let wt_branch = str_at(sib, "worktreeBranch").to_owned();
    let active = sid == s.session;
    let merged = sib["worktreeMerged"] == true;
    let agent_name = session_display_agent(s, sib);
    let model = str_at(sib, "model");
    let st = live_session_status(s, sib);
    let (st_label, st_color) = state(st, p);
    let running = is_status_active(st);

    let stats = s.worktree_stats.get(&sid);
    let total_files = stats.and_then(|v| v["totalFiles"].as_u64()).unwrap_or(0);
    let additions = stats.and_then(|v| v["additions"].as_u64()).unwrap_or(0);
    let deletions = stats.and_then(|v| v["deletions"].as_u64()).unwrap_or(0);
    let file_rows = stats
        .map(|v| items(&v["files"]).to_vec())
        .unwrap_or_default();

    let header_bar = row()
        .w_full()
        .px(16.)
        .py(13.)
        .center_y()
        .gap(10.)
        .fill(if active {
            indigo.alpha(if p.dark { 0.12 } else { 0.055 })
        } else {
            p.text.alpha(if p.dark { 0.025 } else { 0.018 })
        })
        .child(
            el().size(32., 32.)
                .radius(9.)
                .center()
                .border(1., p.border)
                .fill(p.layer1)
                .child(logo(s, p, sib, 18.)),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(1.)
                .child(label(
                    &agent_name,
                    TextStyle::new(14., 620.).lh(19.),
                    p.text,
                ))
                .child(label(
                    if !model.is_empty() {
                        model
                    } else if !wt_branch.is_empty() {
                        short_branch_name(&wt_branch)
                    } else {
                        "原生默认模型"
                    },
                    TextStyle::new(11., 440.).lh(15.),
                    p.faint,
                )),
        )
        .child(if merged {
            row()
                .h(22.)
                .px(8.)
                .gap(4.)
                .radius(11.)
                .center_y()
                .fill(p.success.alpha(if p.dark { 0.22 } else { 0.13 }))
                .child(icon(&g::CHECK_CIRCLE2, 12.).color(p.success))
                .child(label(
                    "已采纳合并",
                    TextStyle::new(11., 600.).lh(14.),
                    p.success,
                ))
        } else {
            row()
                .h(22.)
                .px(8.)
                .gap(4.)
                .radius(11.)
                .center_y()
                .fill(st_color.alpha(if p.dark { 0.18 } else { 0.11 }))
                .child(sidebar::status_dot(st_color, st_label == "运行中"))
                .child(label(
                    st_label,
                    TextStyle::new(11., 580.).lh(14.),
                    st_color,
                ))
        });

    let wt_open_dir = wt_path.clone();
    let wt_term_dir = wt_path.clone();
    let mut metrics = row()
        .w_full()
        .px(16.)
        .py(10.)
        .center_y()
        .gap(8.)
        .child(
            row()
                .h(24.)
                .px(8.)
                .gap(5.)
                .radius(6.)
                .center_y()
                .fill(p.text.alpha(if p.dark { 0.06 } else { 0.04 }))
                .child(icon(&g::FILE_DIFF, 12.5).color(p.muted))
                .child(label(
                    &format!("{total_files} 个文件"),
                    TextStyle::new(11.5, 550.).lh(15.),
                    p.text,
                )),
        )
        .child(
            label(
                &format!("+{additions}"),
                TextStyle::new(11.5, 620.).lh(15.),
                p.success,
            )
            .px(6.)
            .py(3.)
            .radius(5.)
            .fill(p.success.alpha(if p.dark { 0.16 } else { 0.10 })),
        )
        .child(
            label(
                &format!("-{deletions}"),
                TextStyle::new(11.5, 620.).lh(15.),
                p.danger,
            )
            .px(6.)
            .py(3.)
            .radius(5.)
            .fill(p.danger.alpha(if p.dark { 0.16 } else { 0.10 })),
        )
        .child(space());

    if !wt_path.is_empty() {
        metrics = metrics
            .child(
                tactile(
                    row()
                        .key(format!("arena-dir-{sid}"))
                        .role("button")
                        .focusable(true)
                        .label("打开目录")
                        .help("在资源管理器中打开该方案的 Worktree 目录")
                        .size(24., 24.)
                        .radius(6.)
                        .center()
                        .hover(p.hover),
                )
                .child(icon(&g::FOLDER_OPEN, 13.).color(p.faint))
                .on_press(move |_: &mut Desktop, _: &mut Tx| {
                    open_folder_in_explorer(&wt_open_dir)
                }),
            )
            .child(
                tactile(
                    row()
                        .key(format!("arena-term-{sid}"))
                        .role("button")
                        .focusable(true)
                        .label("打开终端")
                        .help("在该方案的 Worktree 目录打开系统终端")
                        .size(24., 24.)
                        .radius(6.)
                        .center()
                        .hover(p.hover),
                )
                .child(icon(&g::SQUARE_TERMINAL, 13.).color(p.faint))
                .on_press(move |_: &mut Desktop, _: &mut Tx| {
                    open_terminal_in_dir(&wt_term_dir)
                }),
            );
    }

    let mut files_list = col().w_full().grow(1.).px(12.).py(8.).gap(3.).min_h(120.);
    if file_rows.is_empty() {
        files_list = files_list.center().child(
            col()
                .center()
                .gap(5.)
                .py(24.)
                .child(icon(&g::FILE_DIFF, 18.).color(p.faint.alpha(0.5)))
                .child(label(
                    if merged {
                        "改动已合并至主分支"
                    } else if running {
                        "Agent 正在执行，暂未产生文件改动…"
                    } else if wt_path.is_empty() {
                        "该 Worktree 已清理"
                    } else {
                        "暂未检测到文件改动"
                    },
                    SMALL,
                    p.faint,
                )),
        );
    } else {
        for (idx, f) in file_rows.iter().take(14).enumerate() {
            let rel = str_at(f, "path").to_owned();
            let add = f["add"].as_u64().unwrap_or(0);
            let del = f["del"].as_u64().unwrap_or(0);
            let code = str_at(f, "status");
            let (badge_txt, badge_color) = match code {
                "A" | "?" => ("A", p.success),
                "D" => ("D", p.danger),
                _ => ("M", p.info),
            };
            let full_path = if !wt_path.is_empty() {
                std::path::Path::new(&wt_path)
                    .join(&rel)
                    .to_string_lossy()
                    .into_owned()
            } else {
                rel.clone()
            };
            files_list = files_list.child(
                tactile(
                    row()
                        .key(format!("arena-file-{sid}-{idx}"))
                        .role("button")
                        .focusable(true)
                        .label(rel.clone())
                        .help(format!("点击预览 {rel}"))
                        .w_full()
                        .h(27.)
                        .px(8.)
                        .gap(7.)
                        .radius(6.)
                        .center_y()
                        .hover(p.hover),
                )
                .child(
                    label(badge_txt, TextStyle::new(10., 700.).lh(13.), badge_color)
                        .w(15.)
                        .h(15.)
                        .radius(4.)
                        .center()
                        .fill(badge_color.alpha(if p.dark { 0.18 } else { 0.11 })),
                )
                .child(
                    label(&rel, TextStyle::new(12., 450.).lh(16.), p.text).grow(1.),
                )
                .children((add > 0).then(|| {
                    label(&format!("+{add}"), TextStyle::new(11., 580.).lh(14.), p.success)
                }))
                .children((del > 0).then(|| {
                    label(&format!("-{del}"), TextStyle::new(11., 580.).lh(14.), p.danger)
                }))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    open_file_preview_or_media(s, &full_path, None, tx);
                }),
            );
        }
        if file_rows.len() > 14 {
            files_list = files_list.child(
                label(
                    &format!("+ 还有 {} 个修改文件…", file_rows.len() - 14),
                    TextStyle::new(11., 450.).lh(16.),
                    p.faint,
                )
                .px(8.)
                .pt(4.),
            );
        }
    }

    let open_sid = sid.clone();
    let enter_btn = tactile(
        row()
            .key(format!("arena-enter-{sid}"))
            .role("button")
            .focusable(true)
            .label("进入会话")
            .h(32.)
            .px(12.)
            .gap(6.)
            .radius(8.)
            .center_y()
            .border(1., p.border)
            .fill(p.layer1)
            .hover(p.hover),
    )
    .child(icon(&g::MESSAGE_SQUARE, 13.).color(p.muted))
    .child(label(
        "查看会话",
        TextStyle::new(12., 520.).lh(16.),
        p.text,
    ))
    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
        s.arena_compare_open = false;
        if s.session != open_sid {
            s.select(open_sid.clone());
        }
        tx.animated();
    });

    let can_adopt = !running && !s.worktree_busy && !wt_branch.is_empty() && !any_merged;
    let adopt_sid = sid.clone();
    let adopt_pid = pid.clone();
    let cleanup_ids = all_ids.to_vec();
    let adopt_label = if merged {
        "已采纳合并".to_owned()
    } else if s.worktree_busy {
        "合并中…".to_owned()
    } else if running {
        "等待完成…".to_owned()
    } else if any_merged {
        "已结束".to_owned()
    } else {
        format!("采纳并合并到 {base_branch}")
    };
    let adopt_btn = tactile(
        row()
            .key(format!("arena-adopt-{sid}"))
            .role("button")
            .focusable(can_adopt)
            .label("采纳并合并")
            .help(format!(
                "采纳 {agent_name} 的方案，合并回 {base_branch} 并自动清理所有对比 Worktree"
            ))
            .grow(1.)
            .h(32.)
            .px(12.)
            .gap(6.)
            .radius(8.)
            .center()
            .fill(if can_adopt {
                p.success
            } else {
                p.text.alpha(if p.dark { 0.08 } else { 0.06 })
            })
            .hover(if can_adopt {
                p.success.alpha(0.88)
            } else {
                p.text.alpha(if p.dark { 0.08 } else { 0.06 })
            }),
    )
    .child(
        icon(&g::CHECK_CIRCLE2, 13.5).color(if can_adopt { Color::WHITE } else { p.faint }),
    )
    .child(label(
        &adopt_label,
        TextStyle::new(12., 600.).lh(16.),
        if can_adopt { Color::WHITE } else { p.faint },
    ))
    .on_press(move |s: &mut Desktop, _: &mut Tx| {
        if !can_adopt || s.worktree_busy {
            return;
        }
        s.worktree_busy = true;
        s.error.clear();
        s.command(
            Action::WorktreeMerge(true),
            "worktree.merge",
            json!({
                "projectId": adopt_pid,
                "sessionId": adopt_sid,
                "cleanupSessionIds": cleanup_ids,
            }),
        );
    });

    col()
        .key(format!("arena-card-{sid}"))
        .grow(1.)
        .min_w(0.)
        .radius(14.)
        .clip_soft(0.)
        .fill(p.layer1)
        .border(
            1.,
            if active {
                indigo.alpha(if p.dark { 0.55 } else { 0.42 })
            } else {
                p.border
            },
        )
        .box_shadow(shadow(p, 4., 18., 0.06, 0.28))
        .child(header_bar)
        .child(rune::hairline(p.border_muted).w_full())
        .child(metrics)
        .child(rune::hairline(p.border_muted).w_full())
        .child(files_list)
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .w_full()
                .px(14.)
                .py(11.)
                .gap(8.)
                .center_y()
                .child(enter_btn)
                .child(adopt_btn),
        )
}
