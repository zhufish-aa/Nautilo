use super::*;
#[derive(Default)]
pub struct Dialog {
    pub visible: bool,
    pub data: Value,
    pub adding: bool,
    pub busy: bool,
    pub error: String,
    pub draft: Value,
    source: String,
    pub(in crate::ui) project: String,
    session: String,
    trigger: String,
    repeat: String,
    history: String,
    rows: Vec<Value>,
}
pub(super) fn open(s: &mut Desktop, seq: Option<u64>) {
    let a = &mut s.assistant;
    a.menu = "";
    let mut d = Dialog {
        visible: true,
        trigger: "schedule".into(),
        repeat: "once".into(),
        ..Default::default()
    };
    if let Some(v) = seq.and_then(|n| a.turns.get(&n)) {
        d.draft = v["routineDraft"].clone();
        d.source = str_at(v, "id").to_string()
    }
    a.auto = d;
    a.send("auto", json!({}));
}
pub(super) fn receive(a: &mut State, e: &Value) {
    let v = &e["value"];
    let d = &mut a.auto;
    if e["op"] == "auto" {
        d.busy = false;
        if e["type"] == "save" {
            d.draft = Value::Null;
            d.adding = false;
            d.source.clear()
        }
        if e["type"] == "history" {
            d.history = str_at(e, "id").into();
            d.rows = items(&v["history"]).to_vec()
        }
    }
    d.data = v.clone()
}
fn act(s: &mut Desktop, body: Value) {
    let a = &mut s.assistant;
    if a.auto.busy {
        return;
    }
    a.auto.busy = true;
    a.auto.error.clear();
    a.send("auto", body)
}
fn save(s: &mut Desktop) {
    let a = &mut s.assistant;
    let data = if a.auto.draft.is_object() {
        a.auto.draft.clone()
    } else {
        let trigger = if a.auto.trigger == "github" {
            json!({"type":"github","repository":a.get("repo").trim()})
        } else {
            let Some(at) = crate::assistant::automation::local_iso(a.get("at").trim()) else {
                a.auto.error = "请输入本机时间，格式为 YYYY-MM-DD HH:mm。".into();
                return;
            };
            json!({"type":"schedule","at":at,"repeat":a.auto.repeat})
        };
        json!({"trigger":trigger,"title":a.get("title").trim(),"task":a.get("task").trim(),"sessionId":a.auto.session})
    };
    let request = json!({"type":"save","sourceTurnId":a.auto.source,"data":data});
    act(s, request)
}
fn form_item(p: &Pal, name: &str, control: El) -> El {
    col()
        .grow(1.)
        .min_w(0.)
        .w(0.)
        .gap(5.)
        .child(label(name, SMALL, p.muted))
        .child(control)
}
fn field(a: &State, p: &Pal, k: &str, hint: &str) -> El {
    col()
        .w_full()
        .padding(8.)
        .radius(8.)
        .border(1., p.border)
        .child(input(a, p, k, hint, if k == "task" { 62. } else { 20. }))
}
fn select(
    s: &Desktop,
    p: &Pal,
    k: &'static str,
    placeholder: &str,
    selected: &str,
    choices: Vec<(String, String)>,
) -> El {
    let title = choices
        .iter()
        .find(|e| e.0 == selected)
        .map_or(placeholder, |v| v.1.as_str());
    let mut root = col().w_full().child(
        action(p, k, title, move |s, _| {
            s.assistant.menu = if s.assistant.menu == k { "" } else { k }
        })
        .h(36.)
        .w_full()
        .border(1., p.border)
        .child(label(title, SMALL, p.text).grow(1.))
        .child(icon(&g::CHEVRON_DOWN, 13.).color(p.faint)),
    );
    if s.assistant.menu == k && !choices.is_empty() {
        let mut list = col().w_full().padding(3.);
        let h = (choices.len() as f32 * 30. + 6.).min(156.);
        for (i, (id, title)) in choices.into_iter().enumerate() {
            list = list.child(
                chip(
                    p,
                    &i.to_string(),
                    &title,
                    None,
                    id == selected,
                    move |s, _| {
                        let a = &mut s.assistant;
                        a.menu = "";
                        match k {
                            "project" => {
                                a.auto.project = id.clone();
                                a.auto.session.clear()
                            }
                            "target" => a.auto.session = id.clone(),
                            "trigger" => a.auto.trigger = id.clone(),
                            _ => a.auto.repeat = id.clone(),
                        }
                    },
                )
                .w_full(),
            )
        }
        root = root.child(
            col()
                .w_full()
                .h(h)
                .border(1., p.border)
                .radius(9.)
                .child(scroll(p, "auto-options", list)),
        )
    }
    root
}
fn opts(data: &[(&str, &str)]) -> Vec<(String, String)> {
    data.iter()
        .map(|(i, n)| (i.to_string(), n.to_string()))
        .collect()
}
fn form(s: &Desktop, p: &Pal) -> El {
    let a = &s.assistant;
    let d = &a.auto;
    let projects = items(&s.catalog["projects"]);
    let mut root = col()
        .gap(12.)
        .w_full()
        .padding(14.)
        .radius(13.)
        .border(1., p.border);
    if d.draft.is_object() {
        let t = &d.draft["trigger"];
        let title = if t["type"] == "github" {
            format!("{} 有新 PR 时", str_at(t, "repository"))
        } else {
            format!(
                "{} · {}",
                time(str_at(t, "at"), "%Y-%m-%d %H:%M"),
                match str_at(t, "repeat") {
                    "daily" => "每天",
                    "weekly" => "每周",
                    _ => "一次",
                }
            )
        };
        let target = projects
            .iter()
            .find_map(|p| {
                items(&p["sessions"])
                    .iter()
                    .find(|v| v["id"] == d.draft["sessionId"])
                    .map(|v| format!("{} / {}", str_at(p, "name"), str_at(v, "title")))
            })
            .unwrap_or("目标会话已移除。".into());
        root = root.child(label(str_at(&d.draft, "title"), TITLE, p.text));
        for (name, value) in [
            ("触发条件", title.as_str()),
            ("目标会话", target.as_str()),
            ("任务", str_at(&d.draft, "task")),
        ] {
            root = root.child(
                row()
                    .w_full()
                    .gap(12.)
                    .child(label(name, SMALL, muted(p)).w(75.))
                    .child(
                        text(value.to_owned())
                            .wrap_anywhere()
                            .font(NAV)
                            .color(p.text)
                            .grow(1.)
                            .min_w(0.)
                            .selectable(true),
                    ),
            )
        }
    } else {
        root = root.child(
            row()
                .w_full()
                .gap(12.)
                .child(form_item(p, "名称", field(a, p, "title", "每周代码审查")))
                .child(form_item(
                    p,
                    "触发条件",
                    select(
                        s,
                        p,
                        "trigger",
                        "指定时间",
                        &d.trigger,
                        opts(&[
                            ("schedule", "指定时间"),
                            ("github", "公开 GitHub 仓库收到新 PR"),
                        ]),
                    ),
                )),
        );
        if d.trigger == "github" {
            root = root
                .child(label("GitHub 仓库", SMALL, p.muted))
                .child(field(a, p, "repo", "owner/repository"))
        } else {
            root = root.child(
                row()
                    .w_full()
                    .gap(12.)
                    .child(form_item(
                        p,
                        "首次执行（本机时间）",
                        field(a, p, "at", "YYYY-MM-DD HH:mm"),
                    ))
                    .child(form_item(
                        p,
                        "重复",
                        select(
                            s,
                            p,
                            "repeat",
                            "一次",
                            &d.repeat,
                            opts(&[("once", "一次"), ("daily", "每天"), ("weekly", "每周")]),
                        ),
                    )),
            )
        }
        let targets = projects
            .iter()
            .find(|x| x["id"] == d.project)
            .map(|x| items(&x["sessions"]))
            .unwrap_or_default();
        root = root
            .child(
                row()
                    .w_full()
                    .gap(12.)
                    .child(form_item(
                        p,
                        "项目",
                        select(
                            s,
                            p,
                            "project",
                            "请先添加项目",
                            &d.project,
                            projects
                                .iter()
                                .map(|v| (str_at(v, "id").into(), str_at(v, "name").into()))
                                .collect(),
                        ),
                    ))
                    .child(form_item(
                        p,
                        "目标会话",
                        select(
                            s,
                            p,
                            "target",
                            "选择接收任务的会话",
                            &d.session,
                            targets
                                .iter()
                                .filter(|v| {
                                    v["status"] != "archived"
                                        && str_at(v, "parentSessionId").is_empty()
                                })
                                .map(|v| (str_at(v, "id").into(), str_at(v, "title").into()))
                                .collect(),
                        ),
                    )),
            )
            .child(label("发送到会话的消息", SMALL, p.muted))
            .child(field(a, p, "task", "只审查，重点检查回归和漏测。"))
    }
    root.child(
        row()
            .w_full()
            .gap(6.)
            .child(space())
            .child(chip(p, "cancel", "取消", None, false, |s, _| {
                s.assistant.auto.draft = Value::Null;
                s.assistant.auto.adding = false;
                s.assistant.auto.source.clear();
                s.assistant.menu = ""
            }))
            .child(show(
                !d.busy,
                primary(
                    p,
                    "save",
                    if d.draft.is_object() {
                        "确认启用"
                    } else {
                        "保存"
                    },
                    None,
                    |s, _| save(s),
                ),
            )),
    )
}
fn close(s: &mut Desktop, _: &mut Tx) {
    s.assistant.auto.visible = false;
    s.assistant.menu = ""
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32, h: f32) -> El {
    let a = &s.assistant;
    let d = &a.auto;
    let mut list = col().w_full().gap(12.).px(22.).pb(24.);
    if d.draft.is_object() || d.adding {
        list = list.child(form(s, p))
    } else {
        list = list.child(
            row()
                .w_full()
                .center_y()
                .child(label("自动任务", TITLE, p.text))
                .child(space())
                .child(primary(
                    p,
                    "new",
                    "新建自动任务",
                    Some(&g::PLUS),
                    |s, _| {
                        let a = &mut s.assistant;
                        a.auto.trigger = "schedule".into();
                        a.auto.repeat = "once".into();
                        a.auto.adding = true;
                        a.auto.project = if let Some(v) = items(&s.catalog["projects"]).first() {
                            str_at(v, "id").into()
                        } else {
                            String::new()
                        };
                        a.auto.session.clear();
                        a.auto.source.clear();
                        for k in ["title", "task", "at", "repo"] {
                            a.fields.remove(k);
                        }
                    },
                )),
        );
        if items(&d.data["routines"]).is_empty() {
            list = list.child(
                label(
                    if d.data.is_null() {
                        "正在加载…"
                    } else {
                        "还没有自动任务。"
                    },
                    NAV,
                    muted(p),
                )
                .py(10.),
            )
        }
    }
    for r in items(&d.data["routines"]) {
        let id = str_at(r, "id");
        let paused = r["paused"] == true;
        let at = if paused {
            "已暂停".into()
        } else if r["trigger"]["type"] == "github" {
            str_at(&r["trigger"], "repository").to_owned()
        } else {
            r["nextAt"]
                .as_i64()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|d| {
                    crate::settings_api::local_time(d)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or("已触发".into())
        };
        let mut copy = col()
            .grow(1.)
            .min_w(0.)
            .child(label(str_at(r, "title"), NAV, p.text))
            .child(label(&at, SMALL, muted(p)));
        if let Some(n) = r["latest"]["turnSeq"].as_u64() {
            copy = copy.child(chip(
                p,
                "latest",
                &format!(
                    "上次运行 · {}",
                    time(str_at(&r["latest"], "at"), "%m-%d %H:%M")
                ),
                None,
                true,
                move |s, tx| s.assistant.jump(n, tx),
            ))
        }
        let mut actions = row().center_y();
        for (op, name) in [
            ("run", "试跑"),
            ("history", "历史"),
            if paused {
                ("resume", "恢复")
            } else {
                ("pause", "暂停")
            },
            ("remove", "移除"),
        ] {
            let key = id.to_owned();
            let enabled = !d.busy && (!matches!(op, "resume" | "pause") || !r["nextAt"].is_null());
            actions = actions.child(show(
                enabled,
                chip(
                    p,
                    op,
                    name,
                    if op == "run" { Some(&g::PLAY) } else { None },
                    op == "history" && d.history == id,
                    move |s, _| {
                        if op == "history" && s.assistant.auto.history == key {
                            s.assistant.auto.history.clear()
                        } else {
                            act(s, json!({"id":key,"type":op}))
                        }
                    },
                ),
            ))
        }
        let line = if w < 600. { col() } else { row().center_y() }
            .w_full()
            .gap(5.)
            .child(copy)
            .child(actions);
        let mut cell = col()
            .key(id.to_string())
            .w_full()
            .padding(10.)
            .radius(10.)
            .border(1., p.border_muted)
            .child(line);
        if let Some(e) = r["error"].as_str() {
            cell = cell.child(label(e, SMALL, p.danger))
        }
        if d.history == id {
            if d.rows.is_empty() {
                cell = cell.child(label("还没有运行记录。", SMALL, muted(p)))
            }
            for r in &d.rows {
                let seq = r["seq"].as_u64().unwrap_or_default();
                let v = &r["value"];
                cell = cell.child(
                    chip(
                        p,
                        &format!("history-{seq}"),
                        &format!(
                            "{}  {}",
                            time(str_at(v, "at"), "%m-%d %H:%M"),
                            str_at(v, "reply")
                        ),
                        None,
                        false,
                        move |s, tx| s.assistant.jump(seq, tx),
                    )
                    .w_full(),
                )
            }
        }
        list = list.child(cell)
    }
    list = list.child(
        row()
            .pt(10.)
            .w_full()
            .center_y()
            .child(label("主动跟进的话题", TITLE, p.text))
            .child(space())
            .child(chip(p, "follow", "跟进设置", None, true, |s, tx| {
                close(s, tx);
                settings::open(s, "assistant")
            })),
    );
    if items(&d.data["topics"]).is_empty() {
        list = list.child(label("目前没有在跟进的话题。", NAV, muted(p)))
    }
    for t in items(&d.data["topics"]) {
        let id = str_at(t, "turnId").to_owned();
        list = list.child(
            row()
                .key(id.clone())
                .w_full()
                .center_y()
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .child(label(str_at(t, "topic"), NAV, p.text))
                        .child(label(
                            &time(str_at(t, "askedAt"), "%Y-%m-%d %H:%M"),
                            SMALL,
                            muted(p),
                        ))
                        .children(t["error"].as_str().map(|e| label(e, SMALL, p.danger))),
                )
                .child(chip(p, "stop", "停止跟进", None, false, move |s, _| {
                    act(s, json!({"type":"stopTopic","id":id}))
                })),
        )
    }
    let modal = col()
        .key("automations")
        .w((w - 36.).min(672.))
        .h((h - 56.).min(if d.adding || d.draft.is_object() {
            680.
        } else {
            490.
        }))
        .radius(18.)
        .fill(p.bg_base)
        .border(1., p.border)
        .box_shadow(shadow(p, 18., 48., 0.18, 0.55))
        .child(
            row()
                .w_full()
                .px(22.)
                .h(52.)
                .center_y()
                .child(label("自动任务与跟进", font(17., 600.), p.text))
                .child(space())
                .child(tool(p, "close", "关闭", &g::X, close)),
        )
        .child(
            label(
                "按时间或 GitHub 新 PR 向指定会话发送任务，完成后助手会发消息。",
                NAV,
                muted(p),
            )
            .px(22.)
            .pb(16.),
        )
        .children((!d.error.is_empty()).then(|| label(&d.error, NAV, p.danger).px(22.).pb(10.)))
        .child(scroll(p, "auto-body", list));
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .child(scrim(close).fill(Color::srgb(0x07111d).alpha(0.32)))
        .child(appear(s, modal))
}
