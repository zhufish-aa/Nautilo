//! ResourceSyncDialog. A plan is valid only for its exact target, choices and resolution.
use super::*;
#[derive(Default)]
pub(super) struct Sync {
    inventory: Value,
    target: String,
    resolution: String,
    chosen: Vec<String>,
    plan: Value,
    history: Value,
    past: bool,
    expanded: HashSet<usize>,
    pub(super) jump: bool,
}
impl Sync {
    fn invalidate(&mut self) {
        self.plan = Value::Null;
        self.expanded.clear();
        self.jump = false;
    }
    pub(super) fn clear_view(&mut self) {
        self.invalidate();
        self.chosen.clear()
    }
    fn action(&self) -> &str {
        if self.resolution.is_empty() {
            "keep"
        } else {
            &self.resolution
        }
    }
}
pub(super) fn open(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    m.library.sync.clear_view();
    m.library.modal = "sync";
    request(s, "inventory", json!({}))
}
fn ok(t: &Value, mcp: bool) -> bool {
    mcp || !str_at(t, "skillDirectory").is_empty()
}
fn target_path(v: &Value, mcp: bool) -> &str {
    str_at(v, if mcp { "mcpPath" } else { "skillDirectory" })
}
pub(super) fn received(m: &mut State, mut data: Value) {
    let kind = kind(m);
    let mcp = kind == "mcp";
    let sync = &mut m.library.sync;
    sync.history = data["history"].take();
    if data["inventory"].is_object() {
        sync.inventory = data["inventory"].take();
        sync.invalidate();
        let targets = items(&sync.inventory["targets"]);
        if !targets.iter().any(|v| id(v) == sync.target && ok(v, mcp)) {
            sync.target = targets
                .iter()
                .find(|v| !target_path(v, mcp).is_empty())
                .map(id)
                .unwrap_or_default()
                .to_string();
        }
        sync.chosen.retain(|k| {
            items(&sync.inventory["resources"])
                .iter()
                .any(|v| id(v) == k && v["kind"] == kind)
        });
    } else {
        sync.plan = data["plan"].take();
        sync.expanded.clear();
        sync.jump = !sync.past;
    }
}
pub(super) fn failed(m: &mut State) {
    let e = m.error.to_lowercase();
    if (e.contains("conflict")
        || e.contains("changed after preview")
        || e.contains("冲突")
        || e.contains("已变化"))
        && m.library.sync.plan.is_object()
    {
        m.library.sync.plan["state"] = json!("conflict")
    }
}
fn state(m: &State, p: &Pal, v: &Value, past: bool) -> El {
    let (t, c) = match str_at(v, "state") {
        "conflict" => (
            m.title(
                "原生配置已变化 · 请重新预览",
                "Native files changed · Preview again",
            ),
            p.warning,
        ),
        "applied" => (m.title("已应用", "Applied"), p.success),
        "undone" => (m.title("已撤销", "Undone"), p.faint),
        _ if past => (m.title("预览", "Preview"), p.faint),
        _ => (m.title("尚未写入", "Not yet applied"), p.info),
    };
    label(t, SUB, c)
}
fn op(m: &State, v: &Value) -> &'static str {
    match str_at(v, "operation") {
        "create" => m.title("新增", "Create"),
        "update" => m.title("更新", "Update"),
        "unchanged" => m.title("一致", "Identical"),
        "keep" => m.title("保留原配置", "Keep native"),
        _ => m.title("另存名称", "Rename"),
    }
}
fn changes(v: &Value) -> bool {
    !matches!(str_at(v, "operation"), "keep" | "unchanged")
}
fn toolbar(m: &State, p: &Pal) -> El {
    let mut b = row().px(20.).center_y().w_full().gap(20.);
    for (past, title, g) in [
        (false, m.title("同步资源", "Sync"), &g::FOLDER_SYNC),
        (true, m.title("同步记录", "History"), &g::HISTORY),
    ] {
        let on = m.library.sync.past == past;
        let ink = if on { p.text } else { p.faint };
        let mut tab = row()
            .key(format!("sync-tab-{past}"))
            .role("tab")
            .label(title)
            .focusable(true)
            .gap(7.)
            .h(38.)
            .px(2.)
            .center_y()
            .motion(Spring::NONE)
            .child(icon(g, 14.).color(ink))
            .child(label(title, NAV, ink))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.settings.library.sync.past = past;
                tx.animated()
            });
        if on {
            tab = tab.child(
                el().pin(Some(0.), None, Some(0.), Some(0.))
                    .h(2.)
                    .fill(p.info)
                    .matched("sync-tabs")
                    .matched_in_place()
                    .matched_motion(ease(0.18))
                    .inert(),
            )
        }
        b = b.child(tab)
    }
    b.child(space()).child(
        icbutton(
            p,
            "refresh-sync",
            if m.busy {
                m.title("处理中", "Working")
            } else {
                m.title("刷新", "Refresh")
            },
            if m.busy {
                &g::LOADER_CIRCLE
            } else {
                &g::REFRESH_CW
            },
            |s, _| request(s, "inventory", json!({})),
        )
        .disabled(m.busy),
    )
}
fn history(m: &State, p: &Pal) -> El {
    let sync = &m.library.sync;
    let mut b = col().w_full();
    let history = items(&sync.history);
    if history.is_empty() && !m.busy {
        return b.center().min_h(120.).child(label(
            m.title("还没有同步记录", "No sync history"),
            NAV,
            p.faint,
        ));
    }
    for plan in history {
        let k = id(plan).to_owned();
        let target = str_at(plan, "targetId");
        let t = items(&sync.inventory["targets"])
            .iter()
            .find(|v| id(v) == target)
            .map(|v| str_at(v, "label"))
            .unwrap_or(target);
        let n = items(&plan["changes"])
            .iter()
            .filter(|v| changes(v))
            .count();
        let detail = format!(
            "{} · {n} {}",
            time_label(str_at(plan, "createdAt"), false),
            m.title("项更改", "changes")
        );
        let mut line = row()
            .w_full()
            .center_y()
            .px(20.)
            .py(12.)
            .gap(12.)
            .child(icon(&g::HISTORY, 15.).color(p.faint))
            .child(flex(
                col()
                    .w_full()
                    .gap(3.)
                    .child(label(t, NAV, p.text))
                    .child(label(&detail, SUB, p.faint)),
            ))
            .child(state(m, p, plan, true));
        if plan["state"] == "applied" {
            line = line.child(
                btn(
                    p,
                    &format!("undo-{k}"),
                    m.title("撤销", "Undo"),
                    Some(&g::ROTATE_CCW),
                    false,
                    move |s, _| request(s, "syncUndo", json!({"planId":k})),
                )
                .h(30.)
                .disabled(m.busy),
            )
        }
        b = b.child(line).child(rule(p))
    }
    b
}
fn resources(m: &State, p: &Pal) -> El {
    let sync = &m.library.sync;
    let mut list: Vec<(&str, Vec<&Value>)> = Vec::new();
    for v in items(&sync.inventory["resources"])
        .iter()
        .filter(|v| v["kind"] == kind(m))
    {
        let key = str_at(v, "source").trim();
        let key = if key.chars().all(|c| matches!(c, '-' | '–' | '—')) {
            "unknown"
        } else {
            key
        };
        if let Some(entry) = list.iter_mut().find(|(k, _)| *k == key) {
            entry.1.push(v)
        } else {
            list.push((key, vec![v]))
        }
    }
    let mut b = col().w_full();
    if list.is_empty() && !m.busy {
        return b.center().min_h(120.).child(label(
            m.title("没有可同步的资源", "No resources to sync"),
            NAV,
            p.faint,
        ));
    }
    for (k, group) in list {
        let title = match k {
            "native" => origin_name(m, "local"),
            "builtin" => m.title("Nautilo 内置", "Built-in"),
            k if SOURCES.contains(&k) => origin_name(m, k),
            _ => k,
        };
        let keys = group.iter().map(|v| id(v).to_owned()).collect::<Vec<_>>();
        let all = keys.iter().all(|k| sync.chosen.contains(k));
        let mut section = col().key(format!("sync-group-{k}")).w_full().child(
            row()
                .sticky_top(0.)
                .w_full()
                .center_y()
                .gap(7.)
                .fill(p.layer2)
                .px(20.)
                .py(7.)
                .child(label(title, settings_font(12., 550.).lh(18.), p.text))
                .child(label(&keys.len().to_string(), TINY, p.faint))
                .child(space())
                .child(
                    ghost(
                        p,
                        &format!("resource-{k}"),
                        if all {
                            m.title("取消本组", "Clear group")
                        } else {
                            m.title("全选本组", "Select group")
                        },
                        None,
                        move |s, _| {
                            let sync = &mut s.settings.library.sync;
                            sync.invalidate();
                            sync.chosen.retain(|k| !keys.contains(k));
                            if !all {
                                sync.chosen.extend_from_slice(&keys)
                            }
                        },
                    )
                    .h(20.)
                    .disabled(m.busy),
                ),
        );
        for v in group {
            let key = id(v).to_string();
            let selected = sync.chosen.contains(&key);
            let path = str_at(v, "sourcePath");
            let mut detail = col()
                .w_full()
                .gap(3.)
                .child(label(name(v), NAV, p.text).help(name(v).to_string()));
            if !path.is_empty() {
                detail = detail.child(label(path, META, p.faint).help(path.to_owned()))
            }
            let ids = items(&v["providerIds"])
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            let mut tags = row().gap(5.).max_w(204.).flex_wrap().items_end();
            if ids.is_empty() {
                tags = tags.child(label(
                    m.title("全部 Harness", "All harnesses"),
                    SUB,
                    p.faint,
                ))
            } else {
                for id in ids {
                    tags = tags.child(pill(id, p.faint))
                }
            }
            section = section
                .child(
                    row()
                        .w_full()
                        .key(format!("sync-resource-{key}"))
                        .role("checkbox")
                        .focusable(true)
                        .label(name(v).to_owned())
                        .center_y()
                        .px(20.)
                        .py(11.)
                        .gap(10.)
                        .hover(p.hover)
                        .child(checkmark(p, selected))
                        .child(flex(detail))
                        .child(tags)
                        .on_press(move |s: &mut Desktop, _: &mut Tx| {
                            let sync = &mut s.settings.library.sync;
                            sync.invalidate();
                            if selected {
                                sync.chosen.retain(|k| k != &key)
                            } else {
                                sync.chosen.push(key.clone())
                            }
                        })
                        .disabled(m.busy),
                )
                .child(rule(p))
        }
        b = b.child(section)
    }
    b
}
fn plan(m: &State, p: &Pal) -> El {
    let sync = &m.library.sync;
    let plan = &sync.plan;
    let mut b = col().w_full().key("sync-plan").child(
        row()
            .px(20.)
            .py(10.)
            .center_y()
            .w_full()
            .fill(p.layer2)
            .child(label(m.title("同步计划", "Sync plan"), NAV, p.text))
            .child(space())
            .child(state(m, p, plan, false)),
    );
    let mut same = Vec::new();
    for (i, item) in items(&plan["changes"]).iter().enumerate() {
        if !changes(item) && item["conflict"] != true {
            same.push(item);
            continue;
        }
        let path = str_at(item, "path");
        let mut detail = col()
            .w_full()
            .gap(4.)
            .child(label(name(item), NAV, p.text))
            .child(label(path, SUB, p.faint).help(path.to_owned()));
        if item.get("before").is_some()
            && item.get("after").is_some()
            && item["operation"] != "unchanged"
        {
            let on = sync.expanded.contains(&i);
            detail = detail.child(expand(
                p,
                i,
                m.title("查看条目差异", "View entry changes"),
                on,
            ));
            if on {
                let before = str_at(item, "before");
                detail = detail.child(
                    col()
                        .w_full()
                        .radius(6.)
                        .padding(8.)
                        .gap(6.)
                        .fill(p.hover)
                        .child(
                            muted(
                                &format!("− {}", if before.is_empty() { "—" } else { before }),
                                p,
                            )
                            .font(SUB)
                            .color(p.danger),
                        )
                        .child(
                            muted(&format!("+ {}", str_at(item, "after")), p)
                                .font(SUB)
                                .color(p.success),
                        ),
                )
            }
        }
        b = b
            .child(
                row()
                    .w_full()
                    .items_start()
                    .gap(12.)
                    .px(20.)
                    .py(10.)
                    .child(icon(&g::FILE_CODE2, 15.).color(p.faint))
                    .child(flex(detail))
                    .child(label(
                        op(m, item),
                        SUB,
                        if item["conflict"] == true {
                            p.warning
                        } else {
                            p.info
                        },
                    )),
            )
            .child(rule(p))
    }
    if !same.is_empty() {
        let key = usize::MAX;
        let open = sync.expanded.contains(&key);
        let mut block = col().w_full().px(20.).py(7.).gap(5.).child(expand(
            p,
            key,
            &format!("{} · {}", m.title("未更改", "Unchanged"), same.len()),
            open,
        ));
        if open {
            for v in same {
                block = block.child(
                    label(&format!("{} · {}", name(v), op(m, v)), SMALL, p.faint)
                        .help(str_at(v, "path").to_string()),
                )
            }
        }
        b = b.child(block)
    }
    b
}
fn expand(p: &Pal, k: usize, title: &str, on: bool) -> El {
    row()
        .gap(4.)
        .center_y()
        .h(24.)
        .key(format!("change-{k}"))
        .child(
            icon(
                if on {
                    &g::CHEVRON_DOWN
                } else {
                    &g::CHEVRON_RIGHT
                },
                12.,
            )
            .color(p.faint),
        )
        .child(label(title, SUB, p.muted))
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            let set = &mut s.settings.library.sync.expanded;
            if !set.remove(&k) {
                set.insert(k);
            }
        })
}

fn footer(m: &State, p: &Pal, has_path: bool, w: f32) -> El {
    let sync = &m.library.sync;
    let choices = options(&[
        ("keep", m.title("保留原配置", "Keep native")),
        (
            "replace",
            m.title("替换所选条目", "Replace selected entries"),
        ),
        ("rename", m.title("另存名称", "Use another name")),
    ]);
    let modes = row()
        .center_y()
        .gap(8.)
        .child(label(m.title("同名冲突", "Name conflicts"), SMALL, p.faint))
        .child(
            col().w(if m.english() { 195. } else { 148. }).child(
                select(
                    m,
                    p,
                    "sync-resolution",
                    sync.action(),
                    "",
                    choices,
                    |s, k| {
                        let v = &mut s.settings.library.sync;
                        v.resolution = k;
                        v.invalidate()
                    },
                )
                .h(32.),
            ),
        );
    let mut ids = sync.chosen.clone();
    let plan = &sync.plan;
    let conflict = plan["state"] == "conflict";
    if conflict && ids.is_empty() {
        for v in items(&plan["changes"]) {
            let id = str_at(v, "resourceId").to_string();
            if !ids.contains(&id) {
                ids.push(id)
            }
        }
    }
    let preview = if conflict {
        m.title("重新预览", "Preview again")
    } else {
        m.title("预览差异", "Preview changes")
    };
    let off = !has_path || ids.is_empty();
    let mut actions = row().gap(8.).center_y().child(disabled(
        btn(p, "sync-preview", preview, None, false, move |s, _| {
            let v = &s.settings.library.sync;
            let input = json!({"targetId":v.target,"capabilityIds":ids,"resolution":v.action()});
            request(s, "syncPreview", input)
        })
        .h(32.),
        off,
    ));
    let key = id(plan).to_owned();
    if plan["state"] == "preview" {
        actions = actions.child(disabled(
            plugins::blue(
                p,
                "sync-apply",
                m.title("应用同步", "Apply sync"),
                Some(&g::CHECK),
                move |s, _| request(s, "syncApply", json!({"planId":key})),
            ),
            !items(&plan["changes"]).iter().any(changes),
        ))
    } else if plan["state"] == "applied" {
        actions = actions.child(
            btn(
                p,
                "sync-undo",
                m.title("撤销这次同步", "Undo this sync"),
                Some(&g::ROTATE_CCW),
                false,
                move |s, _| request(s, "syncUndo", json!({"planId":key})),
            )
            .h(32.),
        )
    }
    let mut b = if w < if m.english() { 635. } else { 502. } {
        col().items_start()
    } else {
        row().center_y().flex_wrap()
    };
    b = b
        .w_full()
        .gap(8.)
        .px(20.)
        .py(13.)
        .child(modes)
        .child(space())
        .child(actions)
        .disabled(m.busy);
    b
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let sync = &m.library.sync;
    let width = (w * 0.92).min(680.);
    let height = (h * 0.82).min(580.);
    let mut panel = col()
        .w(width)
        .h(height)
        .child(
            row()
                .w_full()
                .px(20.)
                .py(16.)
                .center_y()
                .child(label(
                    m.title("原生资源同步", "Native resource sync"),
                    settings_font(16., 650.).lh(22.),
                    p.text,
                ))
                .child(space())
                .child(close_button(m, p)),
        )
        .child(toolbar(m, p))
        .child(rule(p));
    let mcp = !skill(m);
    let targets = items(&sync.inventory["targets"]);
    let v = targets
        .iter()
        .find(|v| id(v) == sync.target)
        .unwrap_or(&Value::Null);
    let path = target_path(v, mcp);
    let invocation = mcp && v.is_object() && path.is_empty();
    if !sync.past {
        let opts = targets
            .iter()
            .filter(|v| ok(v, mcp))
            .map(|v| (id(v).into(), str_at(v, "label").into()))
            .collect();
        let mut choose = col().w(176.).child(
            select(
                m,
                p,
                "sync-target",
                &sync.target,
                m.title("选择目标", "Choose a target"),
                opts,
                |s, k| {
                    let v = &mut s.settings.library.sync;
                    v.target = k;
                    v.invalidate()
                },
            )
            .label(m.title("目标 Harness 或账号", "Target harness or account"))
            .pl(if v.is_object() { 31. } else { 9. })
            .h(32.)
            .disabled(m.busy),
        );
        if v.is_object() {
            choose = choose.child(avatar(s, p, pid(v), 18., 16.).absolute(9., 7.).inert())
        }
        let mut target = row()
            .w_full()
            .px(20.)
            .py(12.)
            .center_y()
            .gap(10.)
            .child(label(m.title("同步至", "Sync to"), SMALL, p.faint))
            .child(choose);
        if !path.is_empty() {
            target = target
                .child(icon(&g::ARROW_RIGHT, 15.).color(p.faint))
                .child(flex(label(path, SUB, p.faint).help(path.to_owned())))
        }
        if invocation {
            target = target.child(label(
                m.title("随原生会话传入", "Merged at invocation"),
                SMALL,
                p.faint,
            ))
        }
        panel = panel.child(target).child(rule(p))
    }
    let mut body = col().w_full();
    if !m.error.is_empty() {
        body = body.child(muted(&m.error, p).px(20.).py(10.).color(p.danger))
    }
    body = if sync.past {
        body.child(history(m, p))
    } else if invocation {
        body.child(
            col()
                .w_full()
                .center()
                .gap(10.)
                .min_h(240.)
                .child(icon(&g::SERVER, 20.).color(p.faint))
                .child(label(str_at(v, "label"), HEADING, p.text))
                .child(label(
                    m.title(
                        "此 Harness 会在原生会话中接收已启用的 MCP 服务。",
                        "This harness receives enabled MCP services in its native session.",
                    ),
                    SMALL,
                    p.faint,
                )),
        )
    } else {
        body = body.child(resources(m, p));
        if sync.plan.is_object() {
            let mut details = plan(m, p);
            if !s.reduce_motion {
                details = details.sequence(Sequence::new(DETAIL_IN).release())
            }
            body = body.child(details)
        }
        body
    };
    panel = panel.child(
        scroller(if sync.past {
            "history-sync"
        } else {
            "inventory-sync"
        })
        .build::<Desktop>(p, col().w_full().min_h(0.).shrink().grow(1.), body),
    );
    if !sync.past && !invocation {
        panel = panel
            .child(rule(p))
            .child(footer(m, p, !path.is_empty(), width))
    }
    modal(s, p, "resource-sync", panel)
}
