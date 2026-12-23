use super::*;

pub fn relative_time(now: i64, time: Option<i64>) -> String {
    let Some(ms) = time else { return String::new() };
    match now.saturating_sub(ms).max(0) / 60_000 {
        0 => "刚刚".into(),
        m @ 1..60 => format!("{m}m"),
        m @ 60..1440 => format!("{}h", m / 60),
        m @ 1440..43200 => format!("{}d", m / 1440),
        m => format!("{}mo", m / 43200),
    }
}
pub(super) fn status_dot(color: Color, busy: bool) -> El {
    let dot = el().size(6., 6.).radius(3.).fill(color);
    el().size(14., 14.).center().child(if busy {
        dot.sequence(Sequence::new(motion::BREATHE).repeating().fps(24.))
    } else {
        dot
    })
}
pub(super) fn session_line(s: &Desktop, p: &Pal, session: &Value, now: i64) -> El {
    let id = str_at(session, "id").to_owned();
    let selected = id == s.session
        && !s.settings.is_embedded()
        && (s.panel.page.is_empty() || dock::is_tool(&s.panel.page))
        && s.new_project.is_none();
    let name = str_at(session, "title");
    let title = if name.trim().is_empty() {
        "新会话"
    } else {
        name
    };
    let status = if id == s.session {
        s.timeline
            .as_ref()
            .map(Timeline::status)
            .filter(|s| !s.is_empty())
            .unwrap_or(str_at(session, "status"))
    } else {
        str_at(session, "status")
    };
    let (summary, dot) = state(status, p);
    let unread = session["unreadCount"].as_u64().unwrap_or(0) > 0;
    let stamp = relative_time(now, session["lastActivityMs"].as_i64());
    let mut b = tactile(
        row()
            .key(format!("session-{id}"))
            .motion(Spring::NONE)
            .role("button")
            .label(title.to_owned())
            .w_full()
            .h(32.)
            .pl(9.)
            .pr(8.)
            .gap(8.)
            .radius(8.)
            .center_y()
            .focusable(true)
            .hover(p.hover)
            .help(format!("{title} · {summary}")),
    );
    // Keep the layout slots identical while the matched highlight moves between rows.
    let surface = el()
        .key("session-surface")
        .inert()
        .a11y_hidden()
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(8.);
    b = b.child(if selected {
        let accent = if p.dark {
            Color::srgb(0x3b82f6)
        } else {
            p.info
        };
        surface.child(
            el().key("active-indicator")
                .inert()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .fill(accent.alpha(if p.dark { 0.12 } else { 0.08 }))
                .border(1., accent.alpha(if p.dark { 0.24 } else { 0.2 }))
                .matched("active-session")
                .matched_in_place()
                .matched_motion(Spring::from_stiffness_damping(460., 36., 0.8))
                .child(
                    el().size(2.5, 20.)
                        .absolute(0., 6.)
                        .fill(accent)
                        .radius(1.25),
                ),
        )
    } else {
        surface
    });
    let child = session["parentSessionId"].is_string();
    b = b.press_scale(0.988);
    b.child(
        if matches!(summary, "运行中" | "待处理" | "失败") {
            status_dot(dot, summary == "运行中")
        } else if child {
            icon(&g::CORNER_DOWN_RIGHT, 11.).color(p.faint)
        } else if session["teamId"].is_string() && session["directAgent"] != true {
            icon(&g::USERS, 13.).color(p.faint)
        } else {
            logo(s, p, session, 14.)
        }
        .key("identity")
        .motion(Spring::NONE),
    )
    .child(
        label(
            title,
            TextStyle::new(
                if child { 12. } else { 13. },
                if selected || unread { 550. } else { 450. },
            )
            .lh(18.),
            if selected || unread {
                p.text
            } else if child {
                p.faint
            } else {
                p.muted
            },
        )
        .key("title")
        .motion(Spring::NONE)
        .grow(1.),
    )
    .children((!str_at(session, "arenaGroupId").is_empty()).then(|| {
        el().size(15., 15.)
            .radius(4.)
            .center()
            .fill(Color::srgb(0x6366f1).alpha(if p.dark { 0.22 } else { 0.12 }))
            .help("多 Agent 对比会话")
            .child(icon(&g::LAYERS, 10.).color(Color::srgb(if p.dark { 0x818cf8 } else { 0x4f46e5 })))
    }))
    .children(
        (str_at(session, "arenaGroupId").is_empty()
            && !str_at(session, "worktreeBranch").is_empty())
        .then(|| {
            el().size(15., 15.)
                .radius(4.)
                .center()
                .fill(p.success.alpha(if p.dark { 0.20 } else { 0.11 }))
                .help("独立 Git Worktree 会话")
                .child(icon(&g::GIT_BRANCH, 10.).color(p.success))
        }),
    )
    .children(unread.then(|| {
        label(&session["unreadCount"].to_string(), META, p.info)
            .px(4.)
            .radius(6.)
            .fill(p.info.alpha(0.09))
    }))
    .child(
        label(&stamp, META, p.faint.alpha(0.76))
            .key("timestamp")
            .motion(Spring::NONE),
    )
    .on_press(move |s: &mut Desktop, _: &mut Tx| {
        if s.session == id
            && s.error.is_empty()
            && (s.timeline.is_some()
                || s.requests
                    .values()
                    .any(|t| t.epoch == s.epoch && matches!(t.action, Action::Open)))
        {
            s.narrow_sidebar = false;
            s.searching = false;
            if !s.panel.page.is_empty() && !dock::is_tool(&s.panel.page) {
                s.close_panel();
            }
            return;
        }
        s.select(id.clone());
    })
}
// SessionListPanel: group descendants under their top-level conversation.
// Walk iteratively so malformed imports (cycles, missing parents) remain visible.
fn threads(rows: &[Value]) -> Vec<Vec<(&Value, usize)>> {
    let ids: HashSet<&str> = rows.iter().map(|v| str_at(v, "id")).collect();
    let mut children: HashMap<&str, Vec<&Value>> = HashMap::new();
    let mut roots = Vec::new();
    for v in rows {
        let parent = str_at(v, "parentSessionId");
        if !parent.is_empty() && ids.contains(parent) && parent != str_at(v, "id") {
            children.entry(parent).or_default().push(v)
        } else {
            roots.push(v)
        }
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for root in roots.into_iter().chain(rows.iter()) {
        let mut stack = vec![(root, 0)];
        let mut thread = Vec::new();
        while let Some((v, d)) = stack.pop() {
            let id = str_at(v, "id");
            if !seen.insert(id) {
                continue;
            }
            thread.push((v, d));
            if let Some(list) = children.get(id) {
                stack.extend(list.iter().rev().map(|v| (*v, d + 1)))
            }
        }
        if !thread.is_empty() {
            result.push(thread)
        }
    }
    result
}
pub(crate) fn reveal(s: &mut Desktop) {
    if s.session.is_empty() {
        return;
    }
    for project in items(&s.catalog["projects"]) {
        let pid = str_at(project, "id");
        for (i, thread) in threads(items(&project["sessions"])).iter().enumerate() {
            if let Some((_, depth)) = thread.iter().find(|(v, _)| v["id"] == s.session) {
                s.collapsed.remove(pid);
                if *depth > 0 {
                    s.expanded_parents
                        .insert(str_at(thread[0].0, "id").to_owned());
                }
                if i >= 40 {
                    let limit = s.project_limits.entry(pid.to_owned()).or_insert(40);
                    *limit = (*limit).max(i + 1)
                }
                return;
            }
        }
    }
}
fn live(s: &Desktop, v: &Value) -> bool {
    if v["id"] == s.session && s.timeline.is_some() {
        return s.busy()
            || !items(&s.pending["approvals"]).is_empty()
            || !items(&s.pending["questions"]).is_empty();
    }
    matches!(
        str_at(v, "status"),
        "running" | "streaming" | "waiting_approval" | "waiting_input"
    )
}
fn session_item(
    s: &Desktop,
    p: &Pal,
    v: &Value,
    depth: usize,
    now: i64,
    n: usize,
    attention: bool,
) -> El {
    let sid = str_at(v, "id");
    let selected = sid == s.session;
    let version = (
        s.catalog_revision,
        s.settings.theme(),
        p.dark,
        depth,
        n,
        attention,
        s.expanded_parents.contains(sid),
        now / 60000,
        selected,
        selected && (s.panel.page.is_empty() || dock::is_tool(&s.panel.page)),
        selected.then(|| s.timeline.as_ref().map(Timeline::status)),
    );
    rune::memo(format!("session-item-{sid}"), version, || {
        let id = sid.to_owned();
        let mut base = session_line(s, p, v, now);
        let expanded = s.expanded_parents.contains(&id);
        let mut wrap = row()
            .key(format!("session-item-{id}"))
            .w_full()
            .center_y()
            .hover_group();
        if depth > 0 {
            wrap = wrap.pl((depth.min(4) * 14) as f32).child(
                el().pin(
                    Some((depth.min(4) * 14 - 5) as f32),
                    Some(0.),
                    None,
                    Some(0.),
                )
                .w(1.)
                .fill(p.border_muted)
                .inert(),
            );
            base = base.h(28.).gap(6.).pl(7.);
        }
        if n > 0 {
            let thread = id.clone();
            let pill = row()
                .key(format!("children-{thread}"))
                .role("button")
                .label(if expanded {
                    "收起子会话"
                } else {
                    "展开子会话"
                })
                .expanded(expanded)
                .focusable(true)
                .h(18.)
                .px(4.)
                .gap(2.)
                .center_y()
                .radius(5.)
                .fill(p.hover)
                .hover(p.pressed)
                .child(label(
                    &n.to_string(),
                    META,
                    if attention { p.info } else { p.faint },
                ))
                .child(chevron(p, expanded))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    if !s.expanded_parents.remove(&thread) {
                        s.expanded_parents.insert(thread.clone());
                    }
                    tx.animated()
                });
            let index = base.children.len().saturating_sub(1);
            base.children.insert(index, pill);
        }
        let delete = row()
            .key(format!("delete-{id}"))
            .role("button")
            .label("删除会话")
            .help("删除会话")
            .focusable(true)
            .pin(None, Some(if depth > 0 { 3. } else { 5. }), Some(4.), None)
            .size(24., 22.)
            .center()
            .radius(6.)
            .fill(p.bg_deep)
            .hover(p.danger.alpha(0.15))
            .child(icon(&g::TRASH_2, 13.).color(p.faint))
            .on_press(move |s: &mut Desktop, _: &mut Tx| s.deleting = Some(id.clone()));
        wrap.child(base)
            .child(opencode_ui::style::hover_reveal(delete))
    })
}
fn entries(
    s: &Desktop,
    p: &Pal,
    project: &str,
    tree: &[Vec<(&Value, usize)>],
    now: i64,
    closed: bool,
) -> El {
    let mut list = col()
        .key(format!("sessions-{project}"))
        .w_full()
        .gap(2.)
        .animated_height_auto(!closed, ease(0.24));
    let limit = s.project_limits.get(project).copied().unwrap_or(40);
    for thread in tree.iter().take(limit) {
        let root = thread[0].0;
        let id = str_at(root, "id");
        let attention = thread.iter().skip(1).any(|(v, _)| live(s, v));
        list = list.child(session_item(
            s,
            p,
            root,
            0,
            now,
            thread.len() - 1,
            attention,
        ));
        if thread.len() > 1 {
            let open = s.expanded_parents.contains(id);
            let children = col()
                .key(format!("children-body-{id}"))
                .w_full()
                .gap(2.)
                .animated_height_auto(open, ease(0.20))
                .children(
                    thread
                        .iter()
                        .skip(1)
                        .map(|(v, d)| session_item(s, p, v, *d, now, 0, false)),
                );
            list = list.child(children)
        }
    }
    if tree.len() > limit {
        let pid = project.to_owned();
        list = list.child(
            row()
                .key(format!("more-{pid}"))
                .w_full()
                .h(28.)
                .center()
                .radius(6.)
                .hover(p.hover)
                .child(label(
                    &format!("显示更多会话（还有 {} 条）", tree.len() - limit),
                    SMALL,
                    p.faint,
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.project_limits.insert(pid.clone(), limit + 60);
                }),
        );
    }
    list
}
fn deleting(s: &Desktop) -> bool {
    s.requests
        .values()
        .any(|v| matches!(v.action, Action::DeleteSession))
}
pub(crate) fn cancel_delete(s: &mut Desktop, _: &mut Tx) {
    if !deleting(s) {
        s.deleting = None
    }
}
pub(super) fn delete_dialog(s: &Desktop, p: &Pal, id: &str, (w, h): (f32, f32)) -> [El; 2] {
    let width = (w - 32.).clamp(180., 460.);
    let name = sessions(&s.catalog)
        .find(|v| v["id"] == id)
        .map(|v| str_at(v, "title"))
        .unwrap_or("");
    let card = col()
        .key("confirm-delete")
        .role("dialog")
        .label("删除会话")
        .absolute((w - width) * 0.5, ((h - 180.) * 0.5).max(4.))
        .w(width)
        .padding(20.)
        .gap(12.)
        .fill(p.layer1)
        .radius(16.)
        .border(1., p.border)
        .box_shadow(shadow(p, 18., 48., 0.2, 0.5))
        .child(label("删除会话", TITLE, p.text))
        .child(label(&format!("确定删除「{name}」吗？"), NAV, p.text))
        .child(label(
            "会话及其子会话将被删除，此操作无法撤销。",
            SMALL,
            p.faint,
        ))
        .child(
            row()
                .w_full()
                .gap(10.)
                .child(space())
                .child(
                    row()
                        .role("button")
                        .label("取消")
                        .focusable(true)
                        .radius(8.)
                        .h(32.)
                        .px(14.)
                        .center()
                        .hover(p.hover)
                        .child(label("取消", NAV, p.muted))
                        .on_press(cancel_delete),
                )
                .child(
                    row()
                        .role("button")
                        .label("删除会话")
                        .focusable(true)
                        .radius(8.)
                        .h(32.)
                        .px(14.)
                        .center()
                        .fill(p.danger)
                        .child(label(
                            if deleting(s) {
                                "删除中…"
                            } else {
                                "删除会话"
                            },
                            NAV,
                            Color::WHITE,
                        ))
                        .on_press(|s: &mut Desktop, _: &mut Tx| {
                            if !deleting(s)
                                && let Some(id) = &s.deleting
                            {
                                s.command(
                                    Action::DeleteSession,
                                    "deleteSession",
                                    json!({"sessionId":id}),
                                )
                            }
                        }),
                ),
        )
        .modal_tx(true, cancel_delete)
        .transition(opencode_ui::dialog::transition());
    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(cancel_delete),
        card,
    ]
}

fn close_attention(s: &mut Desktop, tx: &mut Tx) {
    s.attention_open = false;
    tx.animated();
}

pub(super) fn attention_dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let width = (w - 40.).clamp(300., 520.);
    let mut rows: Vec<(&Value, &str)> = Vec::new();
    for proj in items(&s.catalog["projects"]) {
        let pname = str_at(proj, "name");
        for sess in items(&proj["sessions"]) {
            let waiting = if sess["id"] == s.session && s.timeline.is_some() {
                !items(&s.pending["approvals"]).is_empty()
                    || !items(&s.pending["questions"]).is_empty()
            } else {
                matches!(str_at(sess, "status"), "waiting_approval" | "waiting_input")
            };
            if waiting {
                rows.push((sess, pname));
            }
        }
    }

    let mut list = col().w_full().gap(6.);
    if rows.is_empty() {
        list = list.child(
            label("当前所有后台会话均已顺畅运行，暂无待审批项", SMALL, p.faint)
                .px(8.)
                .py(18.),
        );
    } else {
        for (sess, pname) in &rows {
            let sid = str_at(sess, "id").to_owned();
            let title = {
                let t = str_at(sess, "title").trim();
                if t.is_empty() { "新会话" } else { t }
            };
            let reason = if str_at(sess, "status") == "waiting_approval" {
                "等待权限审批"
            } else {
                "等待用户输入"
            };
            list = list.child(
                tactile(
                    row()
                        .key(format!("attn-row-{sid}"))
                        .role("button")
                        .focusable(true)
                        .label(title.to_owned())
                        .w_full()
                        .px(10.)
                        .py(9.)
                        .gap(10.)
                        .radius(10.)
                        .center_y()
                        .border(1., p.border_muted)
                        .fill(p.text.alpha(if p.dark { 0.025 } else { 0.015 }))
                        .hover(p.hover),
                )
                .child(logo(s, p, sess, 16.))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(label(title, NAV, p.text))
                        .child(label(pname, META, p.faint)),
                )
                .child(
                    label(reason, TextStyle::new(11., 580.).lh(14.), p.warning)
                        .px(7.)
                        .py(3.)
                        .radius(6.)
                        .fill(p.warning.alpha(if p.dark { 0.18 } else { 0.11 })),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.attention_open = false;
                    s.select(sid.clone());
                    tx.animated();
                }),
            );
        }
    }

    let scroll = scroller("attention-list-scroll").build::<Desktop>(
        p,
        col().w_full().max_h((h * 0.45).clamp(140., 320.)).shrink(),
        list,
    );

    let header_bg = if p.dark {
        Color::WHITE.alpha(0.02)
    } else {
        Color::srgb(0xf8fafc)
    };
    let card = col()
        .key("attention-dialog")
        .role("dialog")
        .label("待处理会话清单")
        .absolute((w - width) * 0.5, ((h - 360.) * 0.34).max(24.))
        .w(width)
        .clip_soft(0.)
        .fill(p.layer1)
        .radius(16.)
        .border(1., if p.dark { Color::WHITE.alpha(0.11) } else { p.border })
        .box_shadow(shadow(p, 22., 64., 0.16, 0.58))
        .child(
            row()
                .w_full()
                .px(20.)
                .py(15.)
                .center_y()
                .gap(11.)
                .fill(header_bg)
                .child(
                    el().size(32., 32.)
                        .radius(9.)
                        .center()
                        .border(1., p.warning.alpha(if p.dark { 0.30 } else { 0.22 }))
                        .fill(p.warning.alpha(if p.dark { 0.16 } else { 0.10 }))
                        .child(icon(&g::BELL, 15.).color(p.warning)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(label(&format!("待处理会话（{}）", rows.len()), TITLE, p.text))
                        .child(label("以下后台会话正在等待你批准操作或回答问题", SMALL, p.faint)),
                )
                .child(button(p, "attention-close", "关闭", &g::X, false, close_attention)),
        )
        .child(rune::hairline(p.border_muted).w_full())
        .child(el().w_full().px(16.).py(14.).child(scroll))
        .modal_tx(true, close_attention)
        .transition(opencode_ui::dialog::transition());

    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(close_attention),
        card,
    ]
}
fn index(s: &Desktop, p: &Pal) -> El {
    let mut list = col().w_full().gap(2.).px(12.).pb(16.);
    let now = s.now_ms();
    let mut hits = 0;
    let live_count = sessions(&s.catalog).filter(|v| live(s, v)).count();
    let attention_ids: Vec<String> = sessions(&s.catalog)
        .filter(|v| {
            if v["id"] == s.session && s.timeline.is_some() {
                !items(&s.pending["approvals"]).is_empty()
                    || !items(&s.pending["questions"]).is_empty()
            } else {
                matches!(str_at(v, "status"), "waiting_approval" | "waiting_input")
            }
        })
        .map(|v| str_at(v, "id").to_owned())
        .collect();
    let filter = s.active_only && live_count > 0;
    if live_count > 0 || !attention_ids.is_empty() || !s.expanded_parents.is_empty() {
        let mut strip = row().w_full().center_y().gap(4.).pb(4.).flex_wrap();
        if !attention_ids.is_empty() {
            let count = attention_ids.len();
            let next_target = attention_ids
                .iter()
                .position(|id| id == &s.session)
                .map(|i| attention_ids[(i + 1) % count].clone())
                .unwrap_or_else(|| attention_ids[0].clone());
            strip = strip.child(
                row()
                    .key("attention-jump")
                    .role("button")
                    .focusable(true)
                    .h(24.)
                    .px(8.)
                    .gap(5.)
                    .center_y()
                    .radius(12.)
                    .fill(p.warning.alpha(if p.dark { 0.18 } else { 0.12 }))
                    .border(1., p.warning.alpha(0.32))
                    .help(if count > 1 {
                        "点击展开所有待处理审批/输入会话清单".to_owned()
                    } else {
                        "点击直达待审批/待回答会话".to_owned()
                    })
                    .child(status_dot(p.warning, true))
                    .child(label(&format!("待处理 {count}"), SMALL, p.warning))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        if count > 1 {
                            s.attention_open = true;
                            tx.animated();
                        } else {
                            s.select(next_target.clone());
                            s.flash_toast("已跳转到待处理会话", "info", tx);
                        }
                    }),
            );
        }
        if live_count > 0 {
            strip = strip.child(
                row()
                    .key("active-only")
                    .role("button")
                    .focusable(true)
                    .h(24.)
                    .px(8.)
                    .gap(5.)
                    .center_y()
                    .radius(12.)
                    .fill(if filter { p.info.alpha(0.12) } else { p.hover })
                    .child(status_dot(p.info, false))
                    .child(label(&format!("进行中 {live_count}"), SMALL, p.muted))
                    .on_press(|s: &mut Desktop, _: &mut Tx| s.active_only = !s.active_only),
            )
        }
        if !s.expanded_parents.is_empty() {
            strip = strip.child(space()).child(
                row()
                    .h(24.)
                    .gap(4.)
                    .center_y()
                    .hover(p.hover)
                    .child(icon(&g::SQUARE_MINUS, 11.).color(p.faint))
                    .child(label("收起子项", META, p.faint))
                    .on_press(|s: &mut Desktop, tx: &mut Tx| {
                        s.expanded_parents.clear();
                        tx.animated()
                    }),
            )
        }
        list = list.child(strip);
    }
    for project in items(&s.catalog["projects"]) {
        let pid = str_at(project, "id").to_owned();
        let name = str_at(project, "name");
        let rows = items(&project["sessions"]);
        let mut tree = threads(rows);
        if filter {
            tree.retain(|thread| thread.iter().any(|(v, _)| live(s, v)));
            if tree.is_empty() {
                continue;
            }
        }
        hits += rows.len();
        let closed = s.collapsed.contains(&pid);
        let group = pid.clone();
        let add = pid.clone();
        let toggle = tactile(
            row()
                .key(format!("project-{pid}"))
                .role("button")
                .label(name.to_owned())
                .focusable(true)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .h(29.)
                .gap(6.)
                .px(6.)
                .center_y()
                .radius(7.)
                .hover(p.hover),
        )
        .child(
            icon(&g::CHEVRON_DOWN, 12.)
                .color(p.icon_muted)
                .rotate(if closed {
                    -std::f32::consts::FRAC_PI_2
                } else {
                    0.
                })
                .rotate_motion(ease(0.22)),
        )
        .child(icon(if closed { &g::FOLDER } else { &g::FOLDER_OPEN }, 15.).color(p.icon))
        .child(label(name, TextStyle::new(12., 600.).lh(18.), p.muted))
        .child(label(&tree.len().to_string(), META, p.faint.alpha(0.72)))
        .help(str_at(project, "rootPath").to_owned())
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if !s.collapsed.remove(&group) {
                s.collapsed.insert(group.clone());
            }
            tx.animated();
        });
        let root_path = str_at(project, "rootPath").to_owned();
        let root_open = root_path.clone();
        let root_term = root_path.clone();
        let root_copy = root_path.clone();
        let quick_actions = row()
            .center_y()
            .gap(1.)
            .child(
                button(
                    p,
                    &format!("open-dir-{pid}"),
                    "打开项目文件夹",
                    &g::FOLDER_OPEN,
                    false,
                    move |s, tx| {
                        if !root_open.is_empty() {
                            session_timeline::preview::open_folder_in_explorer(&root_open);
                            s.flash_toast("已在文件夹中打开项目", "info", tx);
                        }
                    },
                )
                .size(22., 22.),
            )
            .child(
                button(
                    p,
                    &format!("open-term-{pid}"),
                    "在项目目录打开终端",
                    &g::TERMINAL,
                    false,
                    move |s, tx| {
                        if !root_term.is_empty() {
                            session_timeline::preview::open_terminal_in_dir(&root_term);
                            s.flash_toast("已在项目目录打开终端", "info", tx);
                        }
                    },
                )
                .size(22., 22.),
            )
            .child(
                button(
                    p,
                    &format!("copy-dir-{pid}"),
                    "复制项目路径",
                    &g::COPY,
                    false,
                    move |s, tx| {
                        if !root_copy.is_empty() {
                            tx.copy(root_copy.clone());
                            s.flash_toast("已复制项目路径", "ok", tx);
                        }
                    },
                )
                .size(22., 22.),
            );
        let contents = entries(s, p, &pid, &tree, now, closed);
        list = list
            .child(
                row()
                    .key(format!("group-{pid}"))
                    .hover_group()
                    .w_full()
                    .mt(4.)
                    .center_y()
                    .child(toggle)
                    .children((!root_path.is_empty()).then(|| opencode_ui::style::hover_reveal(quick_actions)))
                    .child(
                        button(
                            p,
                            &format!("add-{pid}"),
                            "在项目中新建会话",
                            &g::PLUS,
                            false,
                            move |s, tx| s.start_task(add.clone(), tx),
                        )
                        .size(26., 26.),
                    ),
            )
            .child(contents);
    }
    if hits == 0 {
        list = list.child(section(p, "添加项目或新建会话"))
    }
    scroller("project-scroll").build::<Desktop>(p, col().w_full().grow(1.).shrink().min_h(0.), list)
}

pub fn new_task(s: &mut Desktop, tx: &mut Tx) {
    let pid = s
        .new_project
        .as_deref()
        .or_else(|| s.current().map(|c| str_at(c, "projectId")))
        .unwrap_or(str_at(&s.catalog["projects"][0], "id"))
        .to_owned();
    s.start_task(pid, tx);
}
pub fn sidebar_size(width: f32, custom: Option<f32>) -> (f32, f32) {
    let max = (width - 460.).clamp(MIN_SIDEBAR, 480.);
    let default = if width <= 780. {
        180.
    } else if width <= 1100. {
        240.
    } else {
        280.
    };
    (custom.unwrap_or(default).clamp(MIN_SIDEBAR, max), max)
}
pub(super) fn sidebar(s: &Desktop, p: &Pal, width: f32, full: bool, narrow: bool) -> El {
    let toggle = button(
        p,
        "toggle",
        if full { "收起侧栏" } else { "展开侧栏" },
        if full {
            &g::PANEL_LEFT_CLOSE
        } else {
            &g::PANEL_LEFT_OPEN
        },
        false,
        move |s, tx| {
            if narrow {
                s.narrow_sidebar = false
            } else {
                s.sidebar = !s.sidebar;
                s.narrow_sidebar = false
            }
            tx.animated();
        },
    );
    let brand = if full {
        row()
            .w_full()
            .h(68.)
            .pl(20.)
            .pr(12.)
            .gap(10.)
            .center_y()
            .child(mark(33.))
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .gap(3.)
                    .child(label("Nautilo", TITLE, p.text))
                    .child(label("本地 Agent 工作台", META, p.faint)),
            )
            .child(space())
            .child(toggle)
    } else {
        row().w_full().h(50.).center().child(toggle)
    };
    let mut new = button(p, "new", "新建任务", &g::PLUS, full, new_task);
    if s.new_project.is_some() && s.panel.page.is_empty() && !s.settings.is_embedded() {
        new = new
            .fill(Color::WHITE.alpha(if p.dark { 0.09 } else { 0.68 }))
            .border(1., p.border_muted)
            .box_shadow(shadow(p, 2., 5., 0.05, 0.14));
    }
    let mut top = col()
        .w_full()
        .px(12.)
        .gap(2.)
        .child({
            let b = link(p, "助手", &g::ORBIT, "assistant", full);
            if s.panel.page == "assistant" {
                b.fill(p.info.alpha(0.09)).border(1., p.info.alpha(0.12))
            } else {
                b
            }
        })
        .children(s.settings.show_nav("tasks").then_some(new))
        .child(button(p, "search", "搜索", &g::SEARCH, full, search));
    top = top
        .child(rune::hairline(p.border_muted).w_full().mt(6.).mb(6.))
        .child({
            let b = link(p, "工作流", &g::WORKFLOW, "workflows", full);
            if s.panel.page == "workflows" {
                b.fill(p.info.alpha(0.09)).border(1., p.info.alpha(0.12))
            } else {
                b
            }
        })
        .child({
            let b = link(p, "Harness 管理", &g::BOXES, "agents", full);
            if s.settings.is_embedded() && s.settings.page == "agents" {
                b.fill(p.info.alpha(0.09)).border(1., p.info.alpha(0.12))
            } else {
                b
            }
        })
        .child({
            let b = link(p, "技能与连接器", &g::PUZZLE, "skills", full);
            if s.settings.is_embedded() && matches!(s.settings.page, "skills" | "mcp" | "plugins") {
                b.fill(p.info.alpha(0.09)).border(1., p.info.alpha(0.12))
            } else {
                b
            }
        });
    if full && s.settings.show_nav("sessions") {
        top = top
            .child(rune::hairline(p.border_muted).w_full().mt(8.))
            .child(
                row()
                    .w_full()
                    .pt(10.)
                    .pb(6.)
                    .center_y()
                    .pl(4.)
                    .pr(4.)
                    .child(label(
                        "项目与任务",
                        TextStyle::new(11., 600.).lh(16.).tracking(0.22),
                        p.faint,
                    ))
                    .child(space())
                    .child(
                        button(
                            p,
                            "add-project",
                            "添加项目",
                            &g::PLUS,
                            false,
                            add_project::open,
                        )
                        .size(22., 22.),
                    ),
            );
    }
    let bottom = col()
        .w_full()
        .padding(12.)
        .child(link(p, "设置", &g::SETTINGS, "settings", full));
    col()
        .key("sidebar")
        .animated_width(width, ease(0.22))
        .clip_x()
        .h_full()
        .child(brand)
        .child(top)
        .child(if full && s.settings.show_nav("sessions") {
            index(s, p)
        } else {
            space()
        })
        .child(rune::hairline(p.border_muted).w_full())
        .child(bottom)
}
pub(super) fn handle(width: f32, max: f32, p: &Pal) -> El {
    el().key("resize-sidebar")
        .pin(Some(width - 4.), Some(0.), None, Some(8.))
        .w(7.)
        .cursor(rune::Cursor::ResizeColumn)
        .hover(p.info.alpha(0.16))
        .radius(3.)
        .on_drag(move |s: &mut Desktop, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                d.data = width
            }
            s.sidebar_width = Some((d.data + d.dx).clamp(MIN_SIDEBAR, max));
            if d.phase == rune::Phase::Up {
                s.save_dimensions()
            }
            tx.instant();
        })
}
