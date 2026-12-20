//! TeamsPage.tsx and TeamEditorPage.tsx. The member editor operates on a private copy.
use super::{primitives::*, *};
pub(super) mod member;
pub(super) use member::{bind, models_reply};
#[derive(Default)]
pub(super) struct Team {
    pub(super) modal: String,
    index: Option<usize>,
    member: Value,
    role: Value,
    pub(super) tab: String,
    scores: Vec<(String, u8)>,
    models: Value,
    model_request: u64,
    model_error: String,
    errors: Value,
    new_id: String,
}
const TASKS: &[(&str, &str, &str)] = &[
    ("code", "编码", "Code"),
    ("refactor", "重构", "Refactor"),
    ("review", "审查", "Review"),
    ("test", "测试", "Test"),
    ("docs", "文档", "Docs"),
    ("debug", "调试", "Debug"),
    ("plan", "规划", "Plan"),
    ("research", "调研", "Research"),
];
fn task<'a>(m: &State, key: &'a str) -> &'a str {
    TASKS
        .iter()
        .find(|v| v.0 == key)
        .map(|v| m.title(v.1, v.2))
        .unwrap_or(key)
}
fn uuid(kind: &str) -> String {
    format!("{kind}-{}", uuid::Uuid::new_v4())
}
fn instance<'a>(m: &'a State, v: &Value) -> Option<&'a Value> {
    items(&m.data["agents"])
        .iter()
        .find(|a| a["id"] == v["agentInstanceId"])
}
fn connection<'a>(m: &'a State, v: &Value) -> Option<&'a Value> {
    items(&m.data["accounts"])
        .iter()
        .find(|a| a["id"] == v["connectionId"])
}
fn role<'a>(d: &'a Value, v: &Value) -> &'a Value {
    items(&d["roles"])
        .iter()
        .find(|r| r["id"] == v["roleId"])
        .unwrap_or(&Value::Null)
}
fn policy(m: &State, key: &str) -> (&'static str, &'static str) {
    match key {
        "ask_before_delegate" => (
            m.title("委派前询问", "Ask before delegating"),
            m.title(
                "主 Agent 提议委派后，等待你批准才执行",
                "The main agent asks for approval before delegating.",
            ),
        ),
        "direct_only" => (
            m.title("仅主 Agent", "Main agent only"),
            m.title(
                "禁止委派，所有工作由主 Agent 自己完成",
                "The main agent performs all work itself.",
            ),
        ),
        _ => (
            m.title("自主委派", "Autonomous"),
            m.title(
                "主 Agent 自行判断自己完成还是委派，无需逐次确认",
                "The main agent decides whether to delegate without asking each time.",
            ),
        ),
    }
}
fn validate(m: &State, d: &Value, p: &Pal) -> Vec<(Color, String)> {
    let members = items(&d["members"]);
    let mut issues = vec![];
    if members.is_empty() {
        issues.push((
            p.danger,
            m.title(
                "团队还没有可委派的成员",
                "This team has no members to delegate to.",
            )
            .to_owned(),
        ))
    } else if members.iter().all(|v| v["enabled"] != true) {
        issues.push((
            p.danger,
            m.title(
                "所有成员都已停用，当前没有可委派成员",
                "All team members are disabled.",
            )
            .to_owned(),
        ))
    }
    let mut seen = HashMap::new();
    let mut order = vec![];
    for v in members {
        let key = (
            str_at(v, "agentInstanceId"),
            str_at(v, "connectionId"),
            str_at(v, "model"),
        );
        if !seen.contains_key(&key) {
            order.push(key)
        }
        seen.entry(key)
            .or_insert_with(Vec::new)
            .push(str_at(v, "displayName"))
    }
    for key in order {
        let names = &seen[&key];
        if names.len() > 1 {
            let names = names.join("、");
            issues.push((
                p.warning,
                if m.english() {
                    format!("{names} use the same harness, account and model.")
                } else {
                    format!("成员 {names} 使用相同的 Harness、账号与模型")
                },
            ))
        }
    }
    let en = m.english();
    for v in members {
        let n = str_at(v, "displayName");
        let agent = instance(m, v);
        if v["enabled"] == true {
            if str_at(v, "connectionId").is_empty() || !agent.is_some_and(harness_profile) {
                issues.push((
                    p.danger,
                    if en {
                        format!("Choose a harness and provider or login account for {n}.")
                    } else {
                        format!("请为成员「{n}」选择 Harness 和供应商或登录账号")
                    },
                ))
            } else if let Some(a) = agent
                && !connection(m, v).is_some_and(|c| crate::native::compatible(a, c, false))
            {
                issues.push((
                    p.danger,
                    if en {
                        format!("The connection for {n} is disabled, removed or incompatible.")
                    } else {
                        format!("成员「{n}」绑定的连接已停用、已移除或与 Harness 不兼容")
                    },
                ))
            }
        }
        if let Some(a) = agent {
            if a["enabled"] != true && v["enabled"] == true {
                let inst = str_at(a, "displayName");
                issues.push((
                    p.warning,
                    if en {
                        format!("The harness for {n}, {inst}, is disabled.")
                    } else {
                        format!("成员「{n}」绑定的 Harness「{inst}」已禁用")
                    },
                ))
            }
        } else {
            issues.push((
                p.warning,
                if en {
                    format!("The harness for {n} has been removed.")
                } else {
                    format!("成员「{n}」绑定的 Harness 已被删除")
                },
            ))
        }
    }
    issues
}
fn reset(m: &mut State) {
    m.team = Default::default();
    m.fields
        .retain(|k, _| k == "search" || k.starts_with("expanded-"));
    m.error.clear();
    m.menu = None;
    m.confirm.clear()
}
fn select_team(m: &mut State, d: Value) {
    reset(m);
    m.selected = str_at(&d, "id").to_owned();
    m.draft = d;
    m.info.clear()
}
pub(super) fn loaded(m: &mut State) {
    let rows = items(&m.data["rows"]);
    let id = if m.team.new_id.is_empty() {
        &m.selected
    } else {
        &m.team.new_id
    };
    let d = rows
        .iter()
        .find(|r| r["id"] == *id)
        .or_else(|| rows.first())
        .cloned()
        .unwrap_or_default();
    select_team(m, d)
}
pub(crate) fn dismiss(s: &mut Desktop, _: &mut Tx) {
    if !s.settings.busy {
        reset(&mut s.settings)
    }
}
pub(super) fn member_feedback(m: &State, d: &Value) -> Option<String> {
    let members = items(&d["members"]);
    let member = if let Some(i) = m.team.index {
        members.get(i)
    } else {
        members.last()
    }?;
    let name = str_at(member, "displayName");
    Some(match (m.english(), m.team.index.is_some()) {
        (true, true) => format!("“{name}” saved"),
        (true, false) => format!("“{name}” created"),
        (false, true) => format!("「{name}」已保存"),
        (false, false) => format!("「{name}」已创建"),
    })
}
fn save_team(s: &mut Desktop, mut d: Value) {
    d["updatedAt"] = json!(time_now());
    request(s, "save", d)
}
fn open_name(s: &mut Desktop, tx: &mut Tx, create: bool) {
    let m = &mut s.settings;
    reset(m);
    m.team.modal = if create { "create" } else { "name" }.into();
    let v = if create { "" } else { str_at(&m.draft, "name") }.to_owned();
    m.put("team-name", &v);
    tx.focus("pref-field-team-name", false)
}
pub(super) fn submit_name(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    let name = m.value("team-name").trim().to_owned();
    if name.is_empty() || m.busy {
        return;
    }
    let mut d = if m.team.modal == "create" {
        let id = uuid("team");
        m.team.new_id = id.clone();
        json!({"id":id,"delegationPolicy":"autonomous","roles":[],"members":[],"createdAt":time_now()})
    } else {
        m.draft.clone()
    };
    d["name"] = json!(name);
    save_team(s, d)
}
fn remove(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    if m.team.modal == "remove" {
        let Some(i) = m.team.index else { return };
        let mut d = m.draft.clone();
        let Some(arr) = d["members"].as_array_mut() else {
            return;
        };
        if i >= arr.len() {
            return;
        }
        let old = arr.remove(i);
        if !arr.iter().any(|v| v["roleId"] == old["roleId"])
            && let Some(roles) = d["roles"].as_array_mut()
        {
            roles.retain(|r| r["id"] != old["roleId"])
        }
        save_team(s, d)
    } else {
        let id = m.selected.clone();
        request(s, "delete", json!({"teamId":id}))
    }
}
fn primary(
    p: &Pal,
    k: &str,
    n: &str,
    ic: Option<&'static Icon>,
    off: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut b = row()
        .key(format!("pref-{k}"))
        .h(32.)
        .px(11.)
        .gap(7.)
        .center()
        .radius(8.)
        .focusable(true)
        .role("button")
        .label(n.to_owned())
        .fill(Color::srgb(if p.dark { 0x2779df } else { 0x2563eb }))
        .hover(p.info);
    if let Some(g) = ic {
        b = b.child(icon(g, 15.).color(Color::WHITE))
    }
    b.child(label(n, NAV, Color::WHITE))
        .on_press(f)
        .disabled(off)
        .opacity(if off { 0.5 } else { 1. })
}
pub(super) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let modal = m.team.modal.as_str();
    if modal == "member" {
        return member::editor(s, p, size);
    }
    let new = modal == "create";
    let removing = modal == "remove";
    let name = m.title("团队名称", "Team name");
    let mut actions =
        row().w_full().gap(8.).center_y().child(space()).child(
            btn(p, "cancel", m.title("取消", "Cancel"), None, false, dismiss).disabled(m.busy),
        );
    if matches!(modal, "name" | "create") {
        let title = if new {
            m.title("新建团队", "New team")
        } else {
            m.title("编辑团队", "Edit team")
        };
        let body = labeled(
            p,
            name,
            field(
                m,
                p,
                "team-name",
                if new {
                    m.title("例如 我的攻坚队", "e.g. My team")
                } else {
                    name
                },
            ),
        );
        actions = actions.child(primary(
            p,
            "save-team",
            if new {
                m.title("创建", "Create")
            } else {
                m.title("保存", "Save")
            },
            None,
            m.busy || m.value("team-name").trim().is_empty(),
            submit_name,
        ));
        return dialog(
            s,
            p,
            size,
            448.,
            "team-name",
            title,
            "",
            body,
            actions,
            dismiss,
        );
    }
    let title = if removing {
        m.title("移除成员", "Remove member")
    } else {
        m.title("删除团队", "Delete team")
    };
    let desc = if removing {
        let n = str_at(
            &m.draft["members"][m.team.index.unwrap_or_default()],
            "displayName",
        );
        if m.english() {
            format!("Remove {n} from the team? The agent instance will be kept.")
        } else {
            format!("将「{n}」从团队中移除，不影响其 Agent 实例。")
        }
    } else {
        let n = str_at(&m.draft, "name");
        if m.english() {
            format!("Delete team {n}? Projects and agent instances will be kept.")
        } else {
            format!("仅删除团队配置「{n}」，不影响 Agent 实例与项目。")
        }
    };
    actions = actions.child(
        primary(p, "confirm", title, None, m.busy, remove)
            .fill(p.danger)
            .hover(p.danger.alpha(0.9)),
    );
    dialog(
        s,
        p,
        size,
        448.,
        "team-confirm",
        title,
        &desc,
        el(),
        actions,
        dismiss,
    )
}
fn dot(c: Color) -> El {
    el().size(6., 6.).radius(3.).fill(c)
}
fn summary(m: &State, v: &Value, p: &Pal) -> (Color, &'static str) {
    let issues = validate(m, v, p);
    issues
        .first()
        .map(|x| (x.0, m.title("配置待修正", "Needs attention")))
        .unwrap_or((p.success, m.title("就绪", "Ready")))
}
fn sidebar(s: &Desktop, p: &Pal, stack: bool) -> El {
    let m = &s.settings;
    let query = m.value("search").trim().to_lowercase();
    let mut list = col()
        .role("list")
        .label(m.title("团队列表", "Teams"))
        .w_full()
        .gap(3.);
    let mut any = false;
    for team in items(&m.data["rows"])
        .iter()
        .filter(|v| str_at(v, "name").to_lowercase().contains(&query))
    {
        any = true;
        let members = items(&team["members"]);
        let active = members.iter().filter(|v| v["enabled"] == true).count();
        let id = str_at(team, "id").to_owned();
        let name = str_at(team, "name");
        let (c, message) = summary(m, team, p);
        let mut meta = row()
            .w_full()
            .center_y()
            .gap(7.)
            .min_h(16.)
            .child(dot(c).help(message))
            .child(label(
                policy(m, str_at(team, "delegationPolicy")).0,
                CAPTION,
                p.faint,
            ))
            .child(space());
        let mut logos = row().gap(3.).center_y();
        for a in members.iter().filter_map(|v| instance(m, v)).take(3) {
            logos = logos.child(avatar(s, p, str_at(a, "providerId"), 14., 14.))
        }
        meta = meta.child(logos);
        let heading = row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(label(name, STRONG, p.text).help(name.to_owned()).grow(1.))
            .child(
                label(&format!("{active}/{}", members.len()), SMALL, p.faint)
                    .help(m.title("已启用 / 全部成员", "Enabled / total members")),
            );
        let mut b = col()
            .w_full()
            .key(format!("pref-team-{id}"))
            .focusable(true)
            .gap(4.)
            .py(11.)
            .px(12.)
            .radius(8.)
            .motion(Spring::NONE)
            .child(heading)
            .child(meta);
        if m.selected == id {
            b = b.fill(p.info.alpha(0.09)).child(
                el().pin(Some(0.), Some(0.), None, Some(0.))
                    .w(2.5)
                    .radius(1.25)
                    .fill(p.info),
            )
        } else {
            b = b.hover(p.hover)
        }
        list = list.child(
            b.disabled(m.busy)
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    let m = &mut s.settings;
                    if let Some(d) = items(&m.data["rows"])
                        .iter()
                        .find(|r| r["id"] == id)
                        .cloned()
                    {
                        select_team(m, d)
                    }
                }),
        )
    }
    if !any && !items(&m.data["rows"]).is_empty() {
        list = list.child(
            muted(m.title("未找到匹配的团队", "No matching teams"), p)
                .px(12.)
                .py(10.),
        )
    }
    if stack {
        list = scroll(p, "teams-list", 200., list)
    }
    col()
        .w_full()
        .padding(12.)
        .gap(8.)
        .child(
            field(m, p, "search", m.title("搜索团队", "Search teams"))
                .h(32.)
                .radius(7.)
                .px(9.),
        )
        .child(list)
}
const STRONG: TextStyle = settings_font(13.5, 600.).lh(20.);
const CAPTION: TextStyle = settings_font(11.5, 450.).lh(17.);

fn details_header(s: &Desktop, p: &Pal, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let d = &m.draft;
    let title = str_at(d, "name");
    let (c, state) = summary(m, d, p);
    let mut copy = col().w_full().gap(4.).child(
        row()
            .w_full()
            .center_y()
            .gap(10.)
            .child(label(title, settings_font(18., 650.).lh(25.2), p.text).help(title.to_owned()))
            .child(
                row()
                    .gap(6.)
                    .center_y()
                    .child(dot(c))
                    .child(label(state, SMALL, c)),
            ),
    );
    let mut labels = Vec::new();
    for v in items(&d["members"]) {
        let n = first(role(d, v), &["description", "name"]).trim();
        if !n.is_empty() && !labels.contains(&n) {
            labels.push(n)
        }
        if labels.len() >= 3 {
            break;
        }
    }
    if !labels.is_empty() {
        let hint = format!(
            "{} · {}",
            m.title("成员职责", "Member roles"),
            labels.join(" · ")
        );
        copy = copy.child(
            muted(&hint, p)
                .font(settings_font(12.5, 450.).lh(18.75))
                .max_h(38.)
                .clip_soft(0.)
                .help(hint),
        )
    }
    let actions = row()
        .gap(4.)
        .center_y()
        .child(
            btn(
                p,
                "team-rename",
                m.title("编辑", "Edit"),
                Some(&g::PENCIL),
                false,
                |s, tx| open_name(s, tx, false),
            )
            .h(30.)
            .px(9.),
        )
        .child(
            ghost(
                p,
                "team-delete",
                m.title("删除团队", "Delete team"),
                Some(&g::TRASH_2),
                |s, _| {
                    reset(&mut s.settings);
                    s.settings.team.modal = "delete".into()
                },
            )
            .hover(p.danger.alpha(0.12)),
        );
    let head = if w <= 610. {
        col().gap(8.).items_start().child(copy).child(actions)
    } else {
        row()
            .gap(16.)
            .items_start()
            .child(flex(copy))
            .child(actions)
    };
    let mut out = col()
        .w_full()
        .child(head.w_full().px(pad).py(20.).disabled(m.busy));
    let issues = validate(m, d, p);
    if !issues.is_empty() {
        let mut all = col().w_full().px(pad).py(7.);
        for (i, (c, v)) in issues.into_iter().enumerate() {
            if i > 0 {
                all = all.child(rule(p))
            }
            all = all.child(
                row()
                    .w_full()
                    .gap(7.)
                    .px(8.)
                    .py(5.)
                    .items_start()
                    .fill(c.alpha(0.07))
                    .child(icon(&g::TRIANGLE_ALERT, 14.).mt(2.).color(c))
                    .child(flex(muted(&v, p).color(c))),
            )
        }
        out = out.child(rule(p)).child(all)
    }
    out
}
fn topology(s: &Desktop, p: &Pal, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let d = &m.draft;
    let members = items(&d["members"]);
    let enabled: Vec<_> = members.iter().filter(|v| v["enabled"] == true).collect();
    let mode = str_at(d, "delegationPolicy");
    let on = !enabled.is_empty() && mode != "direct_only";
    let vertical = w <= 680.;
    let style = settings_font(13., 600.).lh(19.);
    let mut target = col()
        .min_h(58.)
        .px(11.)
        .py(9.)
        .gap(5.)
        .radius(8.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.02))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(9.)
                .flex_wrap()
                .child(label(
                    m.title("子 Agent 编队", "Subagent team"),
                    style,
                    p.text,
                ))
                .child(label(
                    &format!(
                        "{}/{} {}",
                        enabled.len(),
                        members.len(),
                        m.title("启用", "enabled")
                    ),
                    CAPTION,
                    p.faint,
                )),
        );
    if !enabled.is_empty() {
        let mut preview = row().w_full().center_y().gap(8.);
        for v in enabled.iter().take(3) {
            let mut chip = row().center_y().gap(4.).min_w(0.).shrink();
            if let Some(a) = instance(m, v) {
                chip = chip.child(avatar(s, p, str_at(a, "providerId"), 14., 14.))
            }
            let n = str_at(v, "displayName");
            preview = preview.child(chip.child(label(n, CAPTION, p.muted).help(n.to_owned())))
        }
        if enabled.len() > 3 {
            preview = preview.child(label(&format!("+{}", enabled.len() - 3), CAPTION, p.muted))
        }
        target = target.child(preview)
    }
    let source = row()
        .px(11.)
        .py(9.)
        .gap(10.)
        .center_y()
        .min_h(58.)
        .radius(8.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.02))
        .child(icon(&g::ZAP, 16.).color(p.muted))
        .child(flex(
            col()
                .w_full()
                .gap(3.)
                .child(label(m.title("主 Agent", "Main agent"), style, p.text))
                .child(label(
                    m.title("统筹拆解与汇总", "Plans work and combines results"),
                    CAPTION,
                    p.faint,
                )),
        ));
    let policies = ["autonomous", "ask_before_delegate", "direct_only"]
        .into_iter()
        .map(|id| (id.to_owned(), policy(m, id).0.to_string()))
        .collect();
    let pick = select(
        m,
        p,
        "delegation",
        mode,
        m.title("委派策略", "Delegation policy"),
        policies,
        |s, value| {
            let mut d = s.settings.draft.clone();
            d["delegationPolicy"] = json!(value);
            save_team(s, d)
        },
    )
    .disabled(m.busy)
    .w(168.)
    .h(30.)
    .px(9.)
    .radius(7.)
    .border(1., p.info.alpha(0.35));
    let wire = || {
        let color = if on { p.info.alpha(0.46) } else { p.border };
        if on {
            el().size(
                if vertical { 1. } else { 18. },
                if vertical { 18. } else { 1. },
            )
            .fill(color)
        } else {
            let mut line = if vertical { col() } else { row() };
            for _ in 0..3 {
                line = line.child(
                    el().size(
                        if vertical { 1. } else { 4. },
                        if vertical { 4. } else { 1. },
                    )
                    .fill(color),
                )
            }
            line.gap(3.)
        }
    };
    let arrow = icon(
        if vertical {
            &g::CHEVRON_DOWN
        } else {
            &g::CHEVRON_RIGHT
        },
        13.,
    )
    .color(if on { p.info } else { p.muted });
    let track = if vertical {
        col()
            .w_full()
            .center()
            .child(source.w_full())
            .child(wire())
            .child(pick)
            .child(wire().child(arrow.absolute(-6., 6.)))
            .child(target.w_full())
    } else {
        let from = ((w - 2. * pad - 204.) / 2.25)
            .min(w - 2. * pad - 444.)
            .max(180.);
        row()
            .w_full()
            .center_y()
            .child(source.w(from))
            .child(wire())
            .child(pick)
            .child(wire().child(arrow.absolute(7., -6.)))
            .child(flex(target.w_full()))
    };
    col().w_full().px(pad).py(18.).gap(10.).child(track).child(
        row()
            .w_full()
            .gap(5.)
            .center_y()
            .child(muted(policy(m, mode).1, p).shrink())
            .child(icon(&g::CIRCLE_HELP, 14.).color(p.faint).help(m.title(
                "控制主 Agent 何时可以委派任务",
                "Controls when the main agent may delegate tasks.",
            ))),
    )
}
fn details(m: &State, p: &Pal, v: &Value, r: &Value, narrow: bool, pad: f32) -> El {
    let joined = |v: &Value| {
        items(v)
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let score = r["strengths"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("{k} {v}/5"))
        .collect::<Vec<_>>()
        .join(" · ");
    let tasks = items(&v["allowedTaskTypes"])
        .iter()
        .filter_map(Value::as_str)
        .map(|k| task(m, k))
        .collect::<Vec<_>>()
        .join(" · ");
    let policy = match str_at(r, "permissionPolicyId") {
        "default" => m.title("默认策略", "Default policy"),
        other => other,
    };
    let digits = |v: &Value| v.as_u64().map(|x| x.to_string()).unwrap_or_default();
    let rows = [
        (m.title("角色名称", "Role"), str_at(r, "name").to_owned()),
        (
            m.title("角色描述", "Description"),
            str_at(r, "description").to_owned(),
        ),
        (
            m.title("职责", "Responsibilities"),
            joined(&r["responsibilities"]),
        ),
        (m.title("限制", "Limitations"), joined(&r["limitations"])),
        (m.title("擅长领域", "Strengths"), score),
        (m.title("权限策略", "Permission policy"), policy.to_owned()),
        (m.title("可承接任务类型", "Task types"), tasks),
        (
            m.title("最大并发任务", "Max concurrency"),
            digits(&v["maxConcurrentTasks"]),
        ),
        (
            m.title("推理强度", "Reasoning effort"),
            str_at(v, "reasoningEffort").to_owned(),
        ),
        (
            m.title("服务档位", "Service tier"),
            str_at(v, "serviceTier").to_owned(),
        ),
        (
            m.title("连接版本", "Connection revision"),
            digits(&v["connectionRevision"]),
        ),
    ];
    let rows = rows
        .iter()
        .filter(|v| !v.1.trim().is_empty())
        .collect::<Vec<_>>();
    let mut all = col().w_full().gap(8.);
    for chunk in rows.chunks(if narrow { 1 } else { 2 }) {
        let mut line = row().w_full().gap(18.);
        for (k, t) in chunk {
            line = line.child(flex(
                row()
                    .w_full()
                    .gap(8.)
                    .items_start()
                    .child(label(k, SMALL, p.faint))
                    .child(flex(muted(t, p))),
            ))
        }
        if !narrow && chunk.len() == 1 {
            line = line.child(flex(el()))
        }
        all = all.child(line)
    }
    let prompt = str_at(r, "systemInstructions");
    if !prompt.trim().is_empty() {
        all = all.child(
            col()
                .w_full()
                .gap(4.)
                .child(label(
                    m.title("系统提示词", "System instructions"),
                    SMALL,
                    p.faint,
                ))
                .child(muted(prompt, p).font(settings_font(12., 400.).lh(19.8))),
        )
    }
    row()
        .w_full()
        .items_stretch()
        .px(pad)
        .pb(14.)
        .gap(12.)
        .child(el().w(2.).fill(p.border_muted))
        .child(flex(all))
}
fn roster_item(s: &Desktop, p: &Pal, i: usize, v: &Value, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let r = role(&m.draft, v);
    let a = instance(m, v);
    let id = a.map(|v| str_at(v, "providerId")).unwrap_or_default();
    let n = str_at(v, "displayName");
    let on = v["enabled"] == true;
    let ink = if on { 1. } else { 0.55 };
    let mut text = col()
        .gap(3.)
        .w_full()
        .opacity(ink)
        .child(label(n, settings_font(14., 600.).lh(20.), p.text).help(n.to_owned()));
    let desc = if str_at(r, "description").trim().is_empty() {
        r["responsibilities"][0]
            .as_str()
            .unwrap_or(str_at(r, "name"))
    } else {
        str_at(r, "description")
    };
    if !desc.is_empty() {
        text = text.child(
            muted(desc, p)
                .max_h(36.)
                .clip_soft(0.)
                .help(desc.to_owned()),
        )
    }
    let identity = row()
        .w_full()
        .center_y()
        .gap(14.)
        .child(
            avatar(s, p, id, 34., 18.).child(
                el().size(10., 10.)
                    .radius(5.)
                    .fill(if on { p.success } else { p.faint })
                    .border(2., p.layer1)
                    .pin(None, None, Some(-2.), Some(-2.)),
            ),
        )
        .child(flex(text));
    let instance_name = if a.is_some() {
        provider_name(id)
    } else {
        m.title("Harness 不可用", "Harness unavailable")
    };
    let account =
        connection(m, v)
            .map(|v| str_at(v, "name"))
            .unwrap_or(if v["connectionId"].is_string() {
                m.title("连接不可用", "Connection unavailable")
            } else {
                m.title("未绑定账号", "No account bound")
            });
    let model = v["model"]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or(m.title("默认模型", "Default model"));
    let route = row()
        .w_full()
        .gap(5.)
        .center_y()
        .opacity(ink)
        .help(format!("{instance_name} · {account} · {model}"))
        .child(label(instance_name, SMALL, p.faint))
        .child(label("·", SMALL, p.faint))
        .child(label(account, SMALL, p.faint))
        .child(label("·", SMALL, p.faint))
        .child(label(model, SMALL, p.text));
    let key = format!("expanded-{}-{}", m.selected, str_at(v, "id"));
    let open = m.value(&key) == "1";
    let more = row()
        .key(format!("pref-expand-member-{i}"))
        .size(28., 28.)
        .radius(6.)
        .center()
        .focusable(true)
        .hover(p.hover)
        .help(m.title("成员详情", "Member details"))
        .child(
            icon(&g::CHEVRON_DOWN, 15.)
                .color(p.muted)
                .rotate(if open { std::f32::consts::PI } else { 0. })
                .rotate_motion(ease(0.16)),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.settings.put(&key, if open { "" } else { "1" });
            tx.animated()
        });
    let actions = row()
        .center_y()
        .gap(4.)
        .child(
            switch(
                p,
                &format!("enable-member-{i}"),
                m.title("启用成员", "Enable member"),
                on,
                move |s, on| {
                    let mut d = s.settings.draft.clone();
                    d["members"][i]["enabled"] = json!(on);
                    save_team(s, d)
                },
            )
            .mr(8.)
            .disabled(m.busy),
        )
        .child(more)
        .child(
            icbutton(
                p,
                &format!("edit-member-{i}"),
                m.title("编辑此成员", "Edit this member"),
                &g::PENCIL,
                move |s, tx| member::open(s, Some(i), tx),
            )
            .disabled(m.busy),
        )
        .child(
            icbutton(
                p,
                &format!("remove-member-{i}"),
                m.title("移除成员", "Remove member"),
                &g::TRASH_2,
                move |s, _| {
                    let m = &mut s.settings;
                    reset(m);
                    m.team.index = Some(i);
                    m.team.modal = "remove".into()
                },
            )
            .disabled(m.busy)
            .hover(p.danger.alpha(0.12)),
        );
    let narrow = w <= 630.;
    let line = if narrow {
        let head = if w < 360. {
            col()
                .w_full()
                .gap(8.)
                .items_start()
                .child(identity)
                .child(actions)
        } else {
            row()
                .center_y()
                .gap(9.)
                .w_full()
                .child(flex(identity))
                .child(actions)
        };
        col().gap(6.).child(head).child(route.pl(48.))
    } else {
        row()
            .center_y()
            .gap(12.)
            .child(identity.w(((w - 2. * pad - 164.) * 1.1 / 2.3).max(168.)))
            .child(flex(route))
            .child(actions)
    };
    col()
        .w_full()
        .key(format!("team-member-{}", str_at(v, "id")))
        .child(rule(p))
        .child(line.w_full().px(pad).py(14.).hover(p.text.alpha(0.025)))
        .child(
            col()
                .key(format!("roster-detail-{i}"))
                .w_full()
                .animated_height_auto(open, ease(0.16))
                .child(details(m, p, v, r, narrow, pad)),
        )
}

fn workbench(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    if !m.draft.is_object() {
        return col()
            .w_full()
            .min_h(358.)
            .center()
            .gap(12.)
            .padding(20.)
            .child(icon(&g::USERS, 24.).color(p.faint))
            .child(label(
                m.title("还没有团队", "No teams yet"),
                HEADING,
                p.text,
            ))
            .child(muted(
                m.title(
                    "创建一支团队，把 Agent 实例编成一支可委派的队伍。",
                    "Create a team of agents that can receive delegated work.",
                ),
                p,
            ))
            .child(btn(
                p,
                "team-empty",
                m.title("创建第一支团队", "Create your first team"),
                Some(&g::PLUS),
                false,
                |s, tx| open_name(s, tx, true),
            ));
    }
    let pad = if w <= 630. { 16. } else { 24. };
    let roster = items(&m.draft["members"]);
    let add = btn(
        p,
        "add-member",
        if roster.is_empty() {
            m.title("添加首位成员", "Add the first member")
        } else {
            m.title("添加成员", "Add member")
        },
        Some(&g::PLUS),
        false,
        |s, tx| member::open(s, None, tx),
    )
    .disabled(m.busy)
    .px(9.)
    .h(30.)
    .hover(p.info.alpha(0.07))
    .hover_border(p.info);
    let head = row()
        .w_full()
        .gap(8.)
        .center_y()
        .pt(16.)
        .pb(12.)
        .px(pad)
        .child(label(m.title("成员编排", "Team members"), STRONG, p.text))
        .child(label(&roster.len().to_string(), SMALL, p.faint));
    let mut detail = col()
        .w_full()
        .key(format!("team-workbench-{}", m.selected))
        .motion(Spring::NONE)
        .child(details_header(s, p, w, pad))
        .child(rule(p))
        .child(
            topology(s, p, w, pad)
                .role("group")
                .label(m.title("调度拓扑", "Delegation topology")),
        )
        .child(rule(p));
    if roster.is_empty() {
        detail = detail.child(head).child(
            col()
                .w_full()
                .center()
                .gap(12.)
                .pt(25.)
                .pb(42.)
                .px(pad)
                .child(label(
                    m.title(
                        "为主 Agent 添加可委派的成员。",
                        "Add a member the main agent can delegate to.",
                    ),
                    NAV,
                    p.faint,
                ))
                .child(add),
        )
    } else {
        detail = detail.child(head.child(space()).child(add));
        for (i, v) in roster.iter().enumerate() {
            detail = detail.child(roster_item(s, p, i, v, w, pad))
        }
    }
    detail
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let total = items(&m.data["rows"]).len();
    let top = row()
        .w_full()
        .gap(12.)
        .center_y()
        .mt(2.)
        .flex_wrap()
        .child(label(
            m.title("团队管理", "Team management"),
            settings_font(20., 650.).lh(28.),
            p.text,
        ))
        .child(label(
            &format!("{total} {}", m.title("个团队", "teams")),
            SMALL,
            p.faint,
        ))
        .child(space())
        .child(primary(
            p,
            "new-team",
            m.title("新建团队", "New team"),
            Some(&g::PLUS),
            m.busy,
            |s, tx| open_name(s, tx, true),
        ));
    let body = if w <= 660. {
        col()
            .child(sidebar(s, p, true))
            .child(rule(p))
            .child(workbench(s, p, w - 2.))
    } else {
        row()
            .items_stretch()
            .child(sidebar(s, p, false).w(263.))
            .child(el().w(1.).fill(p.border_muted))
            .child(flex(workbench(s, p, w - 266.)))
    };
    col().w_full().gap(20.).child(top).child(
        body.w_full()
            .min_h(360.)
            .radius(12.)
            .border(1., p.border_muted)
            .fill(p.layer1),
    )
}
