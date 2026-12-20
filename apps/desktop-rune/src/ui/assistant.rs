use super::{work::*, *};
use crate::assistant::{Service, activity, now};
use std::collections::{BTreeMap, HashSet};
mod automation;

#[derive(Default)]
pub struct State {
    pub service: Option<Service>,
    pub config: Value,
    pub model: Value,
    pub turns: BTreeMap<u64, Value>,
    pub sessions: Vec<Value>,
    dispatch: HashMap<String, Value>,
    pub fields: HashMap<String, TextEdit>,
    pub hidden: bool,
    pub drawer: bool,
    pub pending: bool,
    menu: &'static str,
    expanded: HashSet<String>,
    next: Option<u64>,
    pages: u64,
    more: bool,
    jump: u64,
    stage: String,
    running: String,
    stream: String,
    memory: String,
    error: String,
    activity_error: String,
    next_check: f64,
    next_stream: f64,
    serial: u64,
    loading: bool,
    sending: bool,
    pub auto: automation::Dialog,
}
impl State {
    fn get(&self, k: &str) -> &str {
        self.fields.get(k).map(|e| e.text.as_str()).unwrap_or("")
    }
    fn send(&self, op: &'static str, data: Value) {
        if let Some(service) = &self.service {
            service.send(op, data)
        }
    }
    fn ready(&self) -> bool {
        !str_at(&self.config, "model").is_empty()
    }
    fn activity(&mut self, skip: u64) {
        self.pages = self.pages.max(1).max(skip / 12 + 1);
        self.serial += 1;
        self.loading = true;
        self.send(
            "sessions",
            json!({"serial":self.serial,"pages":self.pages,"attention":self.pending}),
        )
    }
    fn earlier(&self) {
        if let Some((n, _)) = self.turns.first_key_value() {
            self.send("view", json!({"before":n}))
        }
    }
    fn jump(&mut self, seq: u64, tx: &mut Tx) {
        self.auto.visible = false;
        if self.turns.contains_key(&seq) {
            self.jump = 0;
            tx.scroll_into_view(format!("assistant-turn-{seq}"))
        } else if self.more {
            self.jump = seq;
            self.earlier()
        } else {
            self.jump = 0;
            self.error = "没有找到对应的消息。".into()
        }
    }
}
pub fn open(s: &mut Desktop) {
    let a = &mut s.assistant;
    a.menu = "";
    a.error.clear();
    a.drawer = false;
    a.send("view", json!({}));
    a.send("config", json!({}));
    a.activity(0);
    a.next_check = s.clock + 3.5;
}
pub fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let visible = s.panel.page == "assistant" && !s.settings.visible();
    let a = &mut s.assistant;
    let mut changed = false;
    let mut refresh = false;
    while let Some(e) = a.service.as_ref().and_then(|c| c.events.try_recv().ok()) {
        changed = true;
        let op = str_at(&e, "op");
        let v = &e["value"];
        let req = &e["request"];
        let error = str_at(&e, "error");
        if op == "sessions" && req["serial"] != a.serial {
            continue;
        }
        if op == "sessions" {
            a.loading = false;
            a.activity_error = error.into()
        }
        if op == "submit" {
            a.sending = false
        }
        if !error.is_empty() {
            if op == "config" && req["effort"].is_null() {
                a.config = Value::Null;
                a.model = Value::Null;
            }
            if op == "autoError" {
                a.auto.busy = false;
                a.auto.error = error.into()
            } else if op != "sessions" {
                a.error = error.into()
            }
            if op == "submit" && a.get("draft").is_empty() {
                a.fields
                    .insert("draft".into(), TextEdit::new(str_at(req, "text")));
            }
            continue;
        }
        match op {
            "view" => {
                if req["before"].is_number() || a.turns.len() <= 20 {
                    a.more = items(&v["turns"]).len() == 20
                }
                for r in items(&v["turns"]) {
                    a.turns
                        .insert(r["seq"].as_u64().unwrap_or_default(), r["value"].clone());
                }
                for r in items(&v["dispatches"]) {
                    a.dispatch
                        .insert(str_at(r, "messageId").to_owned(), r.clone());
                }
                a.memory = str_at(v, "memoryAt").into();
                if a.jump > 0 {
                    a.jump(a.jump, tx)
                }
            }
            "turn" => {
                let r = &e["row"];
                a.turns
                    .insert(r["seq"].as_u64().unwrap_or_default(), r["value"].clone());
            }
            "dispatch" => {
                a.dispatch.insert(str_at(v, "messageId").into(), v.clone());
            }
            "config" => {
                a.config = v["settings"].clone();
                a.model = v["model"].clone()
            }
            "stage" => {
                a.running = str_at(&e, "id").into();
                a.stage = str_at(&e, "stage").into();
                a.stream.clear();
                a.next_stream = 0.
            }
            "sessions" => {
                a.sessions = items(&v["items"]).to_vec();
                a.next = v["next"].as_u64();
            }
            "auto" | "automations" => automation::receive(a, &e),
            "notify" =>
            {
                #[cfg(windows)]
                if !s.headless && s.settings.notifications() {
                    s.notifications.show(
                        "Nautilo · 工作区助手",
                        "收到新的跟进消息",
                        s.settings.sound(),
                        s.clock,
                    )
                }
            }
            "changed" => {
                refresh = true;
                a.next_check = 0.
            }
            _ => (),
        }
    }
    if visible && a.service.is_some() {
        let rail = !a.hidden || a.drawer;
        if rail && now >= a.next_check && !a.loading {
            a.activity(0);
            a.next_check = now + 3.5
        }
        if rail && !a.loading {
            tx.wake_at(a.next_check)
        }
        if !a.running.is_empty() {
            if now >= a.next_stream {
                a.next_stream = now + 0.045;
                changed |= a.service.as_ref().unwrap().stream.read(&mut a.stream)
            }
            tx.wake_at(a.next_stream)
        }
    }
    if refresh {
        s.refresh()
    }
    changed && visible
}
pub fn on_key(s: &mut Desktop, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    let a = &mut s.assistant;
    if !a.menu.is_empty() {
        a.menu = ""
    } else if a.auto.visible {
        a.auto.visible = false
    } else if a.drawer {
        a.drawer = false
    } else {
        s.close_panel()
    }
    true
}
fn input_key(s: &mut Desktop, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key == Key::Enter
        && !e.mods.shift
        && !s
            .assistant
            .fields
            .get("draft")
            .is_some_and(|d| d.is_composing())
    {
        if !tx.key_repeat() {
            submit(s, tx)
        }
        return true;
    }
    false
}
fn submit(s: &mut Desktop, tx: &mut Tx) {
    let a = &mut s.assistant;
    if a.sending || !a.ready() || a.get("draft").trim().is_empty() {
        return;
    }
    a.error.clear();
    a.sending = true;
    a.send(
        "submit",
        json!({"id":format!("turn_{}",uuid::Uuid::new_v4()),"text":a.get("draft").trim()}),
    );
    a.fields.remove("draft");
    tx.focus("assistant-draft", false);
    tx.scroll_into_view("assistant-end")
}
fn suggest(s: &mut Desktop, tx: &mut Tx, value: &str) {
    s.assistant
        .fields
        .insert("draft".into(), TextEdit::new(value));
    s.assistant.drawer = false;
    tx.focus("assistant-draft", false)
}
fn input(a: &State, p: &Pal, k: &str, hint: &str, h: f32) -> El {
    let blank = TextEdit::new("");
    let key = k.to_owned();
    let field = opencode_ui::style::field(
        a.fields.get(k).unwrap_or(&blank),
        if k == "draft" { font(14., 430.) } else { NAV },
    )
    .key(format!("assistant-{k}"))
    .label(hint.to_string())
    .placeholder(hint.to_string(), p.faint.alpha(0.72))
    .spellcheck(false)
    .selection_style(p.field_selection)
    .color(p.text)
    .min_w(0.)
    .w_full()
    .on_edit(move |s: &mut Desktop| {
        s.assistant
            .fields
            .entry(key.clone())
            .or_insert_with(|| TextEdit::new(""))
    });
    if matches!(k, "draft" | "task") {
        let field = if k == "draft" {
            field.max_len(16000).on_key(input_key)
        } else {
            field.max_len(12000)
        };
        col()
            .key(format!("assistant-{k}-scroll"))
            .w_full()
            .h(h)
            .scroll(rune::ScrollSpec::default())
            .clip_soft(0.)
            .child(field.wrap_anywhere().min_h(h))
    } else {
        field.h(h).single_line()
    }
}
fn muted(p: &Pal) -> Color {
    pair(p, 0x64748b, 0x989fb0)
}
fn tint(p: &Pal, status: &str) -> Color {
    match status {
        "running" | "queued" => p.info,
        "waiting_approval" | "waiting_input" => p.warning,
        "failed" | "error" => p.danger,
        "completed" | "done" => p.success,
        _ => muted(p),
    }
}
fn state_name(status: &str) -> &'static str {
    match status {
        "running" => "运行中",
        "completed" => "已完成",
        "cancelled" => "已停止",
        "waiting_input" => "待回复",
        "waiting_approval" => "待审批",
        "failed" => "失败",
        "archived" => "已归档",
        _ => "空闲",
    }
}
fn stage(k: &str) -> &'static str {
    match k {
        "list_workspace" => "正在查项目",
        "list_sessions" => "正在查会话",
        "read_session" => "正在查看相关消息",
        "find_history" => "正在查派发记录",
        "watch_session" => "正在关注会话",
        "follow_topic" => "正在记录待跟进事项",
        "send_task" => "正在派发任务",
        "create_session" => "正在创建会话",
        "compacting" => "正在整理助手记忆",
        "stopping" => "正在停止",
        "queued" => "已排队",
        _ => "正在思考",
    }
}
fn presence(size: f32, ink: Color, p: &Pal) -> El {
    el().size(size, size)
        .pin(None, None, Some(-1.), Some(-1.))
        .radius(size)
        .border(1.5, p.bg_base)
        .fill(ink)
}
fn avatar(p: &Pal, n: f32, online: bool) -> El {
    el().size(n, n)
        .center()
        .radius(n * 0.32)
        .border(1., p.border_muted)
        .fill(pair(p, 0xeef2fd, 0x242938))
        .child(icon(&g::MARK, n * 0.62).color(p.text))
        .children(online.then(|| presence(n * 0.23, Color::srgb(0x16b982), p)))
}
fn rail(s: &Desktop, p: &Pal, w: f32) -> El {
    let a = &s.assistant;
    let pending =
        |v: &&Value| matches!(activity(v), "waiting_approval" | "waiting_input" | "failed");
    let count = a.sessions.iter().filter(pending).count();
    let ink = muted(p);
    let mut root = col()
        .key("assistant-rail")
        .w(w)
        .h_full()
        .fill(pair(p, 0xf5f8fc, 0x11141c))
        .px(10.)
        .child(
            row()
                .w_full()
                .h(56.)
                .center_y()
                .pl(6.)
                .child(label("消息", font(16., 650.), p.text))
                .child(space())
                .child(tool(
                    p,
                    "hide",
                    "收起会话列表",
                    &g::PANEL_LEFT_CLOSE,
                    |s, _| {
                        s.assistant.hidden = true;
                        s.assistant.drawer = false
                    },
                )),
        );
    let mut tabs = row()
        .w_full()
        .padding(3.)
        .radius(10.)
        .fill(p.text.alpha(0.045));
    for (id, title, on) in [("all", "全部", false), ("todo", "待处理", true)] {
        let mut tab = action(p, id, title, move |s, _| {
            let a = &mut s.assistant;
            if a.pending != on {
                a.pending = on;
                a.activity(0)
            }
        })
        .grow(1.)
        .w(0.)
        .h(28.)
        .center()
        .child(label(
            title,
            font(12., 550.),
            if a.pending == on { p.text } else { ink },
        ));
        if on && count > 0 {
            tab = tab.child(
                label(&count.to_string(), META, p.warning)
                    .px(5.)
                    .radius(6.)
                    .fill(p.warning.alpha(0.12)),
            )
        }
        if a.pending == on {
            tab = tab
                .fill(pair(p, 0xffffff, 0x292d39))
                .box_shadow(shadow(p, 1., 3., 0.07, 0.3))
        }
        tabs = tabs.child(tab)
    }
    root = root.child(tabs);
    let preview = a
        .turns
        .last_key_value()
        .map(|(_, v)| {
            if !str_at(v, "reply").is_empty() {
                str_at(v, "reply")
            } else {
                str_at(v, "text")
            }
        })
        .unwrap_or(if a.ready() {
            "暂无消息"
        } else {
            "等待配置"
        });
    let mut list = col().w_full().pt(12.).pb(10.).child(
        action(p, "pinned", "工作区助手", |s, tx| {
            s.assistant.drawer = false;
            tx.focus("assistant-draft", false)
        })
        .w_full()
        .h(66.)
        .gap(10.)
        .px(10.)
        .radius(13.)
        .fill(pair(p, 0xffffff, 0x202738))
        .border(1., p.info.alpha(0.22))
        .box_shadow(shadow(p, 3., 12., 0.04, 0.16))
        .child(avatar(p, 38., a.ready()))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(3.)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(label("工作区助手", font(13.5, 600.), p.text))
                        .child(space())
                        .child(label("置顶", META, ink)),
                )
                .child(label(preview, font(11.5, 420.), ink).w_full()),
        ),
    );
    if !a.activity_error.is_empty() {
        list = list.child(label(&a.activity_error, SMALL, p.danger))
    }
    let visible: Vec<_> = a
        .sessions
        .iter()
        .filter(|v| !a.pending || pending(v))
        .collect();
    if visible.is_empty() {
        list = list.child(
            label(
                if a.pending {
                    "当前没有待处理的会话"
                } else {
                    "暂无会话"
                },
                SMALL,
                ink,
            )
            .padding(12.),
        )
    } else {
        list = list.child(
            label(
                if a.pending {
                    "需要你处理"
                } else {
                    "最近会话"
                },
                font(11., 520.),
                ink,
            )
            .pt(18.)
            .pb(5.)
            .pl(8.),
        )
    }
    let today = crate::settings_api::local_time(now())
        .format("%Y-%m-%d")
        .to_string();
    for v in visible {
        let sid = str_at(v, "id").to_owned();
        let title = str_at(v, "title");
        let quote = format!("帮我看看「{title}」目前的进展：");
        let at = str_at(v, "updatedAt");
        let short = time(
            at,
            if time(at, "%Y-%m-%d") == today {
                "%H:%M"
            } else {
                "%-m月%-d日"
            },
        );
        let status = activity(v);
        let color = tint(p, status);
        let session = sessions(&s.catalog).find(|x| x["id"] == sid).unwrap_or(v);
        let image = el()
            .size(34., 34.)
            .center()
            .radius(11.)
            .border(1., p.border_muted)
            .fill(p.layer1)
            .child(logo(s, p, session, 18.))
            .child(presence(8., color, p));
        let meta = format!("{} · {}", str_at(v, "project"), str_at(v, "harness"));
        list = list.child(
            row()
                .key(format!("activity-{sid}"))
                .w_full()
                .h(60.)
                .center_y()
                .radius(11.)
                .hover(p.hover)
                .hover_group()
                .child(
                    action(p, "open", title, move |s, _| s.select(sid.clone()))
                        .h_full()
                        .grow(1.)
                        .min_w(0.)
                        .gap(10.)
                        .hover(p.hover.alpha(0.))
                        .child(image)
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(3.)
                                .child(
                                    row()
                                        .w_full()
                                        .gap(5.)
                                        .center_y()
                                        .child(label(title, font(13., 530.), p.text).grow(1.).w(0.))
                                        .child(label(&short, META, ink).group_opacity(1., 0.)),
                                )
                                .child(
                                    row()
                                        .w_full()
                                        .gap(6.)
                                        .center_y()
                                        .child(label(&meta, font(11.5, 420.), ink).grow(1.).w(0.))
                                        .child(label(state_name(status), META, color)),
                                ),
                        ),
                )
                .child(
                    tool(p, "quote", "引用给助手", &g::QUOTE, move |s, tx| {
                        suggest(s, tx, &quote)
                    })
                    .size(24., 24.)
                    .pin(None, Some(3.), Some(4.), None)
                    .group_opacity(0., 1.),
                ),
        )
    }
    root = root.child(scroll(p, "assistant-activity", list));
    if let Some(skip) = a.next {
        root = root.child(
            chip(
                p,
                "more",
                "加载更多会话",
                Some(&g::ARROW_DOWN),
                false,
                move |s, _| s.assistant.activity(skip),
            )
            .w_full()
            .center()
            .mb(8.)
            .border(1., p.border_muted),
        )
    }
    root
}
fn receipt(s: &Desktop, p: &Pal, r: &Value, w: f32) -> El {
    let id = str_at(r, "messageId").to_string();
    let sid = str_at(r, "sessionId").to_string();
    let open = sid.clone();
    let a = &s.assistant;
    let expanded = a.expanded.contains(&id);
    let task = str_at(r, "task");
    let delivery = str_at(r, "delivery");
    let status = a
        .dispatch
        .get(&id)
        .map(|v| str_at(v, "status"))
        .unwrap_or("");
    let (title, ink) = if !status.is_empty() {
        (state_name(status), tint(p, status))
    } else {
        match delivery {
            "failed" => ("派发失败", p.danger),
            "sent" if task.is_empty() => ("已创建", p.info),
            "sent" => ("已派发", p.info),
            "queued" => ("已加入会话队列", p.info),
            _ => ("送达待确认", p.warning),
        }
    };
    let mut card = col()
        .key(format!("receipt-{id}"))
        .w(w.min(460.))
        .radius(15.)
        .fill(pair(p, 0xffffff, 0x1b212e))
        .border(1., p.info.alpha(0.19))
        .child(
            action(p, "open-task", "打开会话", move |s, _| {
                s.select(open.clone())
            })
            .w_full()
            .h(65.)
            .px(13.)
            .gap(10.)
            .child(
                el().size(34., 34.)
                    .radius(10.)
                    .center()
                    .fill(p.info.alpha(0.09))
                    .child(icon(&g::GIT_BRANCH, 19.).color(p.info)),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .child(label(str_at(r, "title"), font(13.5, 600.), p.text))
                    .child(
                        row()
                            .gap(5.)
                            .center_y()
                            .child(icon(&g::FOLDER, 13.).color(muted(p)))
                            .child(label(str_at(r, "project"), SMALL, muted(p)))
                            .children(a.sessions.iter().find(|v| v["id"] == sid).map(|v| {
                                label(&format!(" · {}", str_at(v, "harness")), SMALL, muted(p))
                            })),
                    ),
            )
            .child(
                label(title, SMALL, ink)
                    .px(6.)
                    .py(3.)
                    .radius(7.)
                    .fill(ink.alpha(0.08)),
            ),
        );
    if let Some(e) = r["error"].as_str() {
        card = card.child(
            text(e.to_owned())
                .wrap_anywhere()
                .font(SMALL)
                .color(p.danger)
                .w_full()
                .px(12.)
                .selectable(true),
        )
    }
    let mut foot = row().w_full().center_y().px(5.).h(38.);
    if !task.is_empty() {
        foot = foot.child(
            chip(
                p,
                "receipt-text",
                "派发内容",
                Some(&g::FILE_TEXT),
                false,
                move |s, _| {
                    let list = &mut s.assistant.expanded;
                    if !list.remove(&id) {
                        list.insert(id.clone());
                    }
                },
            )
            .child(
                icon(
                    if expanded {
                        &g::CHEVRON_UP
                    } else {
                        &g::CHEVRON_DOWN
                    },
                    12.,
                )
                .color(muted(p)),
            ),
        )
    }
    card = card.child(rune::hairline(p.border_muted).w_full()).child(
        foot.child(space()).child(
            chip(p, "jump", "打开会话", None, false, move |s, _| {
                s.select(sid.clone())
            })
            .child(icon(&g::ARROW_UP_RIGHT, 14.).color(p.info)),
        ),
    );
    if expanded {
        card = card.child(
            text(task.to_string())
                .wrap_anywhere()
                .font(NAV)
                .color(p.text)
                .w_full()
                .px(14.)
                .pb(12.)
                .selectable(true),
        )
    }
    card
}
fn number(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    out
}
fn turn(s: &Desktop, p: &Pal, seq: u64, v: &Value, w: f32) -> El {
    let a = &s.assistant;
    let id = str_at(v, "id").to_string();
    let at = time(str_at(v, "at"), "%H:%M");
    let mut body = col().key(format!("assistant-turn-{seq}")).w_full().gap(15.);
    if let Some(q) = v["text"].as_str().filter(|v| !v.is_empty()) {
        let b = text(q.to_string())
            .wrap_anywhere()
            .font(font(14.5, 440.).lh(22.5))
            .selectable(true)
            .color(Color::WHITE)
            .px(16.)
            .py(11.)
            .max_w(w * 0.72)
            .corners([20., 20., 6., 20.])
            .linear_gradient(
                135_f32.to_radians(),
                [
                    (0., Color::srgb(0x2563eb)),
                    (1., pair(p, 0x4f46e5, 0x5754d9)),
                ],
            )
            .box_shadow(Shadow {
                y: 6.,
                blur: 18.,
                color: p.info.alpha(0.19),
                ..Default::default()
            });
        body = body.child(
            col()
                .gap(4.)
                .w_full()
                .child(row().w_full().child(space()).child(b))
                .child(
                    row()
                        .w_full()
                        .child(space())
                        .child(label(&at, META, muted(p)).pr(3.)),
                ),
        )
    }
    let status = str_at(v, "status");
    let active = matches!(status, "running" | "queued");
    let reply = if status == "running" && a.running == id {
        &a.stream
    } else {
        str_at(v, "reply")
    };
    let bw = (w * 0.84 - 37.).max(144.);
    let mut bubble = col()
        .max_w(bw)
        .min_w(0.)
        .gap(5.)
        .px(18.)
        .py(14.)
        .corners([20., 20., 20., 6.])
        .fill(Color::WHITE.alpha(if p.dark { 0.065 } else { 0.92 }))
        .border(1., p.border_muted)
        .box_shadow(shadow(p, 4., 18., 0.06, 0.22));
    if active {
        let stage = stage(if status == "queued" {
            "queued"
        } else {
            &a.stage
        });
        let mut spin = icon(&g::LOADER_CIRCLE, 13.).color(p.info);
        if !s.reduce_motion {
            spin = spin.sequence(Sequence::new(motion::SPIN).repeating().fps(24.))
        }
        bubble = bubble.child(
            row()
                .gap(6.)
                .center_y()
                .child(spin)
                .child(label(stage, SMALL, muted(p)))
                .child(
                    tool(p, "stop", "停止这条指令", &g::SQUARE, move |s, _| {
                        s.assistant.send("stop", json!({"id":id}))
                    })
                    .size(21., 21.),
                ),
        )
    }
    if !reply.is_empty() {
        let simple =
            !reply.contains(['*', '\x60', '[', '\n', '#', '|', '>']) && reply.chars().count() < 44;
        bubble = bubble.child(if simple || status == "error" {
            text(reply.to_string())
                .wrap_anywhere()
                .font(font(14., 430.).lh(22.))
                .max_w(bw - 36.)
                .color(if status == "error" { p.danger } else { p.text })
                .selectable(true)
        } else {
            rune_kit::Markdown::new(reply.to_string())
                .key(format!("assistant-md-{seq}"))
                .render(&opencode_ui::style::markdown_style(p, p.text, bw - 38.))
                .w(bw - 38.)
        })
    }
    if let Some(src) = v["source"].as_object() {
        let mut links = row().gap(4.).center_y();
        if let Some(n) = src.get("turnSeq").and_then(Value::as_u64) {
            links = links.child(chip(
                p,
                "original",
                "查看原消息",
                None,
                true,
                move |s, tx| s.assistant.jump(n, tx),
            ))
        }
        if let Some(sid) = src.get("sessionId").and_then(Value::as_str) {
            let sid = sid.to_owned();
            links = links.child(chip(
                p,
                "open",
                "打开会话",
                Some(&g::ARROW_UP_RIGHT),
                false,
                move |s, _| s.select(sid.clone()),
            ))
        }
        if src.contains_key("sessionId") || src.contains_key("turnSeq") {
            bubble = bubble.child(links)
        }
    }
    if v["routineDraft"].is_object() {
        bubble = bubble.child(chip(
            p,
            "check",
            "查看并确认自动任务",
            Some(&g::CALENDAR_CLOCK),
            true,
            move |s, _| automation::open(s, Some(seq)),
        ))
    }
    let mut meta = row()
        .w_full()
        .gap(8.)
        .pl(40.)
        .center_y()
        .child(label(&at, META, muted(p)));
    if status == "stopped" {
        meta = meta.child(label("已停止", META, p.warning))
    }
    if let Some(n) = v["usage"]["input"].as_u64() {
        let mut hint = format!("输入 {} tokens", number(n));
        if let Some(n) = v["usage"]["cached"].as_u64() {
            hint.push_str(&format!(" · 缓存命中 {} tokens", number(n)))
        }
        meta = meta.child(
            label(&hint, META, muted(p))
                .help("本轮各次调度请求的输入合计，包含已报告的缓存命中，不含回复输出。")
                .group_opacity(0.55, 1.),
        )
    }
    let mut answer = col().w_full().gap(4.).hover_group();
    if !reply.is_empty() || active || v["routineDraft"].is_object() {
        answer = answer.child(
            row()
                .w_full()
                .gap(9.)
                .child(col().w(28.).child(space()).child(avatar(p, 28., false)))
                .child(bubble),
        )
    }
    answer = answer.child(meta);
    for r in items(&v["receipts"]) {
        answer = answer.child(row().w_full().pt(5.).pl(37.).child(receipt(s, p, r, bw)))
    }
    appear(s, body.child(answer))
}
fn chat(s: &Desktop, p: &Pal, w: f32) -> El {
    let a = &s.assistant;
    if a.turns.is_empty() {
        let mut buttons = if w < 345. { col() } else { row() }
            .gap(8.)
            .center()
            .pt(12.);
        for (name, glyph, sample) in [
            ("分派任务", &g::WORKFLOW, "帮我把这个任务分派到合适的会话："),
            ("查看进展", &g::ACTIVITY, "我的会话最近都在做什么？"),
            ("待我处理", &g::QUOTE, "哪些会话正在等我回复或审批？"),
        ] {
            buttons = buttons.child(
                chip(p, name, name, Some(glyph), false, move |s, tx| {
                    suggest(s, tx, sample)
                })
                .border(1., p.border_muted)
                .fill(p.layer1.alpha(0.68))
                .radius(16.)
                .px(12.)
                .h(34.),
            )
        }
        return appear(
            s,
            col()
                .grow(1.)
                .min_h(0.)
                .w_full()
                .center()
                .gap(8.)
                .child(avatar(p, 44., false))
                .child(label("工作区助手", font(18., 620.), p.text).pt(4.))
                .child(label(
                    "像跟同事发消息一样，随时问我任何会话的进展。",
                    NAV,
                    muted(p),
                ))
                .child(buttons),
        );
    }
    let mut list = col().w(w).py(20.).gap(18.);
    if a.more {
        list = list.child(row().w_full().center().child(chip(
            p,
            "older",
            "查看更早的对话",
            Some(&g::CLOCK),
            false,
            |s, _| s.assistant.earlier(),
        )))
    }
    let mut prev = String::new();
    let year = crate::settings_api::local_time(now())
        .format("%Y")
        .to_string();
    for (&seq, v) in &a.turns {
        let at = str_at(v, "at");
        let day = time(
            at,
            if time(at, "%Y") == year {
                "%-m月%-d日"
            } else {
                "%Y年%-m月%-d日"
            },
        );
        if day != prev {
            list = list.child(
                row().w_full().center().child(
                    label(&day, font(11., 460.), muted(p))
                        .px(10.)
                        .py(3.)
                        .fill(p.text.alpha(0.05))
                        .radius(12.),
                ),
            );
            prev = day
        }
        list = list.child(turn(s, p, seq, v, w))
    }
    list = list.child(el().key("assistant-end").h(1.));
    scroller("assistant-history")
        .stick_bottom()
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(
            p,
            col().w_full().h(0.).min_h(0.).grow(1.),
            row().center().w_full().child(list),
        )
}
fn effort(k: &str) -> &str {
    match k {
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "xhigh" => "超高",
        "max" => "最高",
        "minimal" => "最低",
        "none" => "关闭",
        _ => k,
    }
}
fn composer_view(s: &Desktop, p: &Pal, w: f32) -> (El, f32) {
    let a = &s.assistant;
    let k = if str_at(&a.model, "displayName").is_empty() {
        str_at(&a.config, "model")
    } else {
        str_at(&a.model, "displayName")
    };
    let title = if k.is_empty() {
        "选择助手模型"
    } else {
        k
    };
    let draft = a.get("draft");
    let lines = draft
        .split('\n')
        .map(|line| {
            (line
                .chars()
                .map(|c| if c.is_ascii() { 7.6 } else { 14. })
                .sum::<f32>()
                / (w - 40.).max(80.))
            .ceil()
            .max(1.)
        })
        .sum::<f32>();
    let h = (lines * 21. + 4.).clamp(25., 161.);
    let mut footer = row()
        .w_full()
        .center_y()
        .gap(4.)
        .pl(12.)
        .pr(10.)
        .pt(6.)
        .pb(10.)
        .child(
            chip(p, "model", title, Some(&g::LAYERS3), false, |s, _| {
                settings::open(s, "assistant")
            })
            .help(str_at(&a.config, "model").to_string())
            .min_w(0.)
            .shrink()
            .max_w((w - 190.).max(80.)),
        );
    if !items(&a.model["reasoningEfforts"]).is_empty() {
        let e = a.config["reasoningEffort"]
            .as_str()
            .or_else(|| a.model["defaultReasoningEffort"].as_str())
            .unwrap_or("默认");
        footer = footer.child(
            chip(
                p,
                "effort",
                &format!("推理 · {}", effort(e)),
                None,
                a.menu == "effort",
                |s, _| s.assistant.menu = "effort",
            )
            .child(icon(&g::CHEVRON_DOWN, 12.).color(muted(p))),
        )
    }
    let running = !a.running.is_empty();
    let send = if running {
        tool(p, "stop", "停止生成", &g::SQUARE, |s, _| {
            s.assistant.send("stop", json!({"id":s.assistant.running}))
        })
        .fill(p.hover)
        .border(1., p.border)
    } else {
        let enabled = a.ready() && !draft.trim().is_empty() && !a.sending;
        let b = action(p, "send", "发送指令", submit)
            .center()
            .px(0.)
            .help("Enter 发送，Shift + Enter 换行")
            .child(icon(&g::ARROW_UP, 20.).color(if enabled { Color::WHITE } else { muted(p) }));
        if enabled {
            b.fill(p.info).hover(p.info.alpha(0.9))
        } else {
            b.fill(p.hover).inert()
        }
    };
    let body = col()
        .key("assistant-composer")
        .w(w)
        .radius(22.)
        .border(1., p.border)
        .fill(pair(p, 0xffffff, 0x181c27).alpha(0.94))
        .box_shadow(shadow(p, 12., 32., 0.09, 0.3))
        .child(col().w_full().pt(13.).px(16.).pb(6.).child(input(
            a,
            p,
            "draft",
            "给工作区助手发消息…",
            h,
        )))
        .child(footer.child(space()).child(send.size(34., 34.).radius(17.)));
    (row().w_full().center().pb(18.).child(body), h + 87.)
}
pub fn view(s: &Desktop, p: &Pal, width: f32, height: f32, narrow: bool) -> El {
    let a = &s.assistant;
    let compact = width < 870.;
    let rail_w = 292_f32.min(width - 44.).max(180.);
    let expanded = !compact && !a.hidden;
    let cw = (width - if expanded { rail_w } else { 0. }).max(220.);
    let w = cw.min(820.) - if cw < 600. { 28. } else { 56. };
    let mut top = row()
        .w_full()
        .h(60.)
        .center_y()
        .gap(10.)
        .px(18.)
        .children(back(p, narrow));
    if !expanded {
        top = top.child(tool(
            p,
            "rail",
            "展开会话列表",
            &g::PANEL_LEFT_OPEN,
            move |s, _| {
                s.assistant.hidden = false;
                s.assistant.next_check = 0.;
                s.assistant.drawer = compact
            },
        ))
    }
    top = top
        .child(avatar(p, 34., a.ready()))
        .child(
            col()
                .gap(1.)
                .child(label("工作区助手", font(14., 600.), p.text).help(format!(
                    "记忆上次整理 {}",
                    time(&a.memory, "%Y-%m-%d %H:%M")
                )))
                .child(label(
                    if !a.running.is_empty() {
                        "正在思考…"
                    } else if a.ready() {
                        "在线"
                    } else {
                        "等待配置"
                    },
                    font(11., 450.),
                    if a.ready() { p.success } else { muted(p) },
                )),
        )
        .child(space())
        .child(
            tool(p, "settings", "助手设置", &g::SETTINGS_2, |s, _| {
                s.assistant.menu = "settings"
            })
            .border(1., p.border_muted)
            .fill(p.hover),
        );
    let (composer, foot) = composer_view(s, p, w);
    let mut pane = col()
        .key("assistant-main")
        .h_full()
        .min_w(0.)
        .grow(1.)
        .fill(pair(p, 0xf9fbfd, 0x0d1017))
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .inert()
                .radial_gradient(
                    [0., 0.],
                    [600., 500.],
                    [
                        (0., Color::srgb(0x38bdf8).alpha(0.055)),
                        (1., p.text.alpha(0.)),
                    ],
                ),
        )
        .child(top)
        .child(rune::hairline(p.border_muted).w_full())
        .child(chat(s, p, w));
    if !a.error.is_empty() {
        pane = pane.child(
            row()
                .w_full()
                .px(24.)
                .center_y()
                .child(
                    label(&a.error, SMALL, p.danger)
                        .grow(1.)
                        .help(a.error.clone()),
                )
                .child(tool(p, "dismiss", "关闭", &g::X, |s, _| {
                    s.assistant.error.clear()
                })),
        )
    }
    pane = pane.child(composer);
    if !a.menu.is_empty() && !a.auto.visible {
        pane = pane.child(scrim(|s, _| s.assistant.menu = ""));
        let menu = if a.menu == "settings" {
            pop(p, "menu", 190.)
                .pin(None, Some(51.), Some(18.), None)
                .child(button(
                    p,
                    "settings-link",
                    "助手设置",
                    &g::SETTINGS_2,
                    true,
                    |s, _| {
                        s.assistant.menu = "";
                        settings::open(s, "assistant")
                    },
                ))
                .child(button(
                    p,
                    "automation",
                    "自动任务与跟进",
                    &g::CALENDAR_CLOCK,
                    true,
                    |s, _| automation::open(s, None),
                ))
        } else {
            let mut menu = pop(p, "effort-list", 152.).pin(
                Some(((cw - w) / 2. + 176.).min(cw - 165.)),
                None,
                None,
                Some(foot - 48.),
            );
            for item in items(&a.model["reasoningEfforts"]) {
                let value = item.as_str().unwrap_or("").to_string();
                let name = effort(&value).to_string();
                let on = a.config["reasoningEffort"] == value
                    || a.config["reasoningEffort"].is_null()
                        && a.model["defaultReasoningEffort"] == value;
                menu = menu.child(
                    chip(
                        p,
                        &name,
                        &name,
                        if on { Some(&g::CHECK) } else { None },
                        on,
                        move |s, _| {
                            s.assistant.menu = "";
                            s.assistant.send("config", json!({"effort":value}))
                        },
                    )
                    .w_full(),
                )
            }
            menu
        };
        pane = pane.child(appear(s, menu))
    }
    let mut root = row()
        .key("assistant-page")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_soft(0.)
        .children(expanded.then(|| rail(s, p, rail_w)))
        .child(pane);
    if compact && a.drawer {
        root = root
            .child(scrim(|s, _| s.assistant.drawer = false).fill(Color::srgb(0).alpha(0.25)))
            .child(appear(s, rail(s, p, rail_w).absolute(0., 0.)))
    }
    if a.auto.visible {
        root = root.child(automation::view(s, p, width, height))
    }
    root
}
