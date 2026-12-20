//! Native port of Composer, PermissionModeSelect and HarnessModeControl.
use super::*;
use session_view::composer::ComposerHost;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Add,
    Permission,
    Mode,
    Team,
    Account,
}
use Menu::*;
#[derive(Default)]
pub(crate) struct State {
    pub open: Option<Menu>,
    pub registries: HashMap<String, Value>,
    cursor: Option<usize>,
}
pub(super) fn instance(s: &Desktop) -> &Value {
    if s.new_project.is_some() {
        starter::draft_agent(s)
    } else {
        agent(s)
    }
    .unwrap_or(&Value::Null)
}
fn mode_key(a: &Value) -> String {
    format!(
        "{}:{}:{}",
        str_at(a, "id"),
        str_at(a, "providerId"),
        str_at(a, "executable")
    )
}
fn registry(s: &Desktop) -> &Value {
    s.controls
        .registries
        .get(&mode_key(instance(s)))
        .unwrap_or(&Value::Null)
}
pub(crate) fn discover(s: &mut Desktop, refresh: bool) {
    let a = instance(s);
    if a["modeDiscovery"] != true || s.team() {
        return;
    }
    let key = mode_key(a);
    if (!refresh && s.controls.registries.contains_key(&key))
        || s.requests
            .values()
            .any(|r| r.epoch == s.epoch && matches!(&r.action, Action::Modes(k) if *k==key))
    {
        return;
    }
    let input = json!({"agentInstanceId":a["id"]});
    s.command(Action::Modes(key), "modes", input);
}
fn value<'a>(s: &'a Desktop, key: &str) -> &'a str {
    if s.new_project.is_some() {
        str_at(&s.draft.options, key)
    } else {
        s.current().map(|c| str_at(c, key)).unwrap_or_default()
    }
}
fn member_permission_mode(s: &Desktop) -> &str {
    if s.new_project.is_some() {
        return "";
    }
    let Some(cur) = s.current() else {
        return "";
    };
    let team_id = str_at(cur, "teamId");
    let member_id = str_at(cur, "memberId");
    if team_id.is_empty() || member_id.is_empty() {
        return "";
    }
    items(&s.catalog["teams"])
        .iter()
        .find(|t| t["id"] == team_id)
        .and_then(|t| items(&t["members"]).iter().find(|m| m["id"] == member_id))
        .map(|m| str_at(m, "permissionMode"))
        .unwrap_or_default()
}
fn permission(s: &Desktop) -> &str {
    let a = instance(s);
    for id in [
        value(s, "permissionMode"),
        member_permission_mode(s),
        str_at(a, "permissionMode"),
    ] {
        if !id.is_empty() {
            return id;
        }
    }
    if items(&a["permissionModes"])
        .iter()
        .any(|v| v["value"] == "inherit")
    {
        "inherit"
    } else {
        "default"
    }
}
fn mode(s: &Desktop) -> &str {
    let value = value(s, "agentMode");
    if value.is_empty() {
        str_at(registry(s), "defaultMode")
    } else {
        value
    }
}
pub(crate) fn options(s: &Desktop) -> Value {
    let mut options = s.draft.options.clone();
    if instance(s)["modeDiscovery"] == true && !mode(s).is_empty() {
        options["agentMode"] = json!(mode(s))
    }
    options
}
pub(crate) fn can_create(s: &mut Desktop) -> bool {
    let active = mode_key(instance(s));
    if s.requests
        .values()
        .any(|r| r.epoch == s.epoch && matches!(&r.action, Action::Modes(k) if k==&active))
        || s.models.loading
    {
        s.error = "正在读取任务配置，请稍后发送。".into();
        return false;
    }
    if s.models.data["connectionId"].is_string()
        && !models::same(&s.draft.selection, &s.models.data)
        && (s.models.data["error"].is_string() || items(&s.models.data["models"]).is_empty())
    {
        s.error = s.models.data["error"]
            .as_str()
            .unwrap_or("请在供应商设置中保存并启用一个模型。")
            .to_owned();
        return false;
    }
    true
}
fn started(s: &Desktop) -> bool {
    s.new_project.is_none()
        && (s.current().is_some_and(|v| v["started"] == true)
            || s.timeline.as_ref().is_none_or(|t| {
                t.talk
                    .messages
                    .iter()
                    .any(|m| matches!(m, opencode_kit::model::Message::User { .. }))
            }))
}
fn danger(v: &str) -> bool {
    matches!(
        v,
        "full-access" | "bypassPermissions" | "bypass_permissions" | "danger-full-access"
    )
}
fn zh(v: &Value) -> &str {
    v["zh-CN"]
        .as_str()
        .filter(|t| !t.is_empty())
        .or_else(|| v["en-US"].as_str().filter(|t| !t.is_empty()))
        .or_else(|| v.as_str())
        .unwrap_or("")
}
fn mode_name(m: &Value) -> &str {
    if !str_at(m, "name").is_empty() {
        return str_at(m, "name");
    }
    match str_at(m, "id") {
        "standard" => "标准模式",
        "ptc" => "PTC 模式",
        "minimal" => "极简模式",
        "cordis" => "创造模式",
        id => id,
    }
}
pub(crate) fn plan(s: &Desktop) -> bool {
    supports_plan(s) && (mode(s) == "plan" || permission(s) == "plan")
}
fn codex(s: &Desktop) -> bool {
    instance(s)["providerId"] == "codex" && instance(s)["hasBaseArgs"] != true
}
fn supports_plan(s: &Desktop) -> bool {
    codex(s)
        || items(&instance(s)["permissionModes"])
            .iter()
            .any(|v| v["value"] == "plan")
}
fn locked(s: &Desktop) -> bool {
    s.busy() || s.sending() || s.creating() || models::saving(s) || s.first_message
}
fn apply(s: &mut Desktop, patch: Value) {
    if locked(s) {
        return;
    }
    if s.new_project.is_some() {
        if let Some(values) = patch.as_object() {
            for (k, v) in values {
                s.draft.options[k] = v.clone()
            }
        }
    } else if let Some(c) = s.current() {
        let input = json!({"projectId":c["projectId"],"agentInstanceId":c["agentInstanceId"],"options":patch});
        s.command(Action::ConfigureOptions, "configureOptions", input)
    }
}
fn toggle_plan(s: &mut Desktop) {
    let mut patch = json!({"agentMode":if plan(s){"default"}else{"plan"}});
    if plan(s) && permission(s) == "plan" {
        let list = items(&instance(s)["permissionModes"]);
        if let Some(v) = list
            .iter()
            .find(|v| v["value"] == "default")
            .or_else(|| list.iter().find(|v| v["value"] != "plan"))
        {
            patch["permissionMode"] = v["value"].clone()
        }
    }
    apply(s, patch)
}
fn show(s: &mut Desktop, k: Menu, tx: &mut Tx) {
    s.references.close();
    s.controls.open = Some(k);
    s.controls.cursor = None;
    s.picker = None;
    if k == Account
        && (items(&s.models.data["accounts"]).is_empty()
            || s.models.data["agentInstanceId"] != instance(s)["id"])
        && !s.models.loading
    {
        let target = s.draft.selection.clone();
        models::load_accounts(s, Some(target));
    }
    if k == Mode {
        discover(s, false)
    }
    tx.animated()
}
fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    s.controls.open = None;
    tx.focus("prompt", false);
    tx.animated();
}
fn key(k: Menu) -> &'static str {
    match k {
        Permission => "permission",
        Mode => "mode",
        Add => "add",
        Account => "draft-account",
        Team => "draft-team",
    }
}
fn trigger(
    s: &Desktop,
    p: &Pal,
    k: Menu,
    name: &str,
    glyph: &'static Icon,
    width: i32,
    disabled: bool,
) -> El {
    let is_mode = k == Mode;
    let is_permission = k == Permission;
    let compact = s.new_project.is_none() && width <= 480;
    let ink = if is_permission && danger(permission(s)) {
        Color::srgb(0xe46527)
    } else {
        p.text
    };
    let title = if is_mode && started(s) {
        format!("{name} · 模式随原生会话保持，选择其他模式请新建会话")
    } else {
        name.to_owned()
    };
    let active = s.controls.open == Some(k);
    let mut b = row()
        .key(key(k))
        .role("button")
        .label(match k {
            Permission => "权限模式",
            Mode => "Harness 模式",
            Team => "协作团队",
            Account => "选择连接",
            _ => "添加",
        })
        .help(title)
        .expanded(active)
        .min_w(0.)
        .shrink()
        .h(28.)
        .gap(6.)
        .radius(6.)
        .center_y()
        .child(icon(glyph, if is_permission { 15. } else { 14. }).color(ink));
    if compact {
        b = b.w(28.).center()
    } else {
        let context = matches!(k, Account | Team);
        b = b
            .px(if context { 8. } else { 5. })
            .max_w(if context {
                160.
            } else if width <= 640 && s.new_project.is_none() {
                width as f32 * 0.24
            } else {
                212.
            })
            .child(label(name, if context { SMALL } else { NAV }, ink))
            .child(icon(&g::CHEVRON_DOWN, 12.).color(ink))
    }
    if disabled {
        return b.opacity(0.5);
    }
    if active {
        b = b.fill(p.hover)
    }
    b.focusable(true)
        .hover(p.hover)
        .on_press(move |s: &mut Desktop, tx: &mut Tx| show(s, k, tx))
}
fn mode_trigger(s: &Desktop, p: &Pal, width: i32) -> Option<El> {
    if instance(s)["modeDiscovery"] != true || s.team() {
        return None;
    }
    let id = mode(s);
    let name = items(&registry(s)["modes"])
        .iter()
        .find(|v| v["id"] == id)
        .map(mode_name)
        .unwrap_or(if id.is_empty() { "选择模式" } else { id });
    Some(trigger(
        s,
        p,
        Mode,
        name,
        &g::LAYERS,
        width,
        locked(s) || started(s),
    ))
}
pub(super) fn context(s: &Desktop, p: &Pal) -> Vec<El> {
    let mut controls = vec![];
    if !instance(s).is_null() {
        let selected = models::selected(s);
        let account = items(&s.models.data["accounts"])
            .iter()
            .find(|v| models::same(v, selected) && v["connectionId"].is_string())
            .map(|v| str_at(v, "name"))
            .unwrap_or("原生配置");
        controls.push(trigger(
            s,
            p,
            Account,
            account,
            &g::USER_ROUND,
            720,
            locked(s),
        ));
    }
    let team = items(&s.catalog["teams"])
        .iter()
        .find(|v| v["id"] == s.draft.team_id)
        .map(|v| str_at(v, "name"))
        .unwrap_or("独立工作");
    controls.push(trigger(s, p, Team, team, &g::USERS, 720, locked(s)));
    controls.extend(mode_trigger(s, p, 720));
    controls
}
pub(super) fn add(s: &mut Desktop, tx: &mut Tx) {
    show(s, Add, tx)
}
pub(super) fn toolbar(s: &Desktop, p: &Pal, attach: El, width: i32) -> Vec<El> {
    let mut out = vec![attach];
    out.extend(references::trigger(s, p));
    let id = permission(s);
    let permissions = items(&instance(s)["permissionModes"]);
    let name = permissions
        .iter()
        .find(|v| v["value"] == id)
        .map(|v| zh(&v["name"]))
        .filter(|v| !v.is_empty())
        .unwrap_or(if id == "default" { "默认权限" } else { id });
    if !instance(s).is_null() {
        out.push(trigger(
            s,
            p,
            Permission,
            name,
            if danger(id) {
                &g::SHIELD_ALERT
            } else {
                &g::SHIELD_CHECK
            },
            width,
            locked(s) || permissions.is_empty(),
        ));
    }
    if s.draft.goal || plan(s) {
        let goal = s.draft.goal;
        out.push(
            row()
                .key("composer-mode-label")
                .gap(5.)
                .center_y()
                .radius(6.)
                .h(28.)
                .px(5.)
                .hover(p.hover)
                .child(icon(if goal { &g::TARGET } else { &g::LIGHTBULB }, 15.).color(p.info))
                .child(label(if goal { "目标" } else { "计划" }, NAV, p.info))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    if goal {
                        s.draft.goal = false
                    } else {
                        toggle_plan(s)
                    }
                }),
        )
    }
    if s.new_project.is_none() {
        out.extend(mode_trigger(s, p, width))
    }
    out.push(space().min_w(0.).key("room"));
    out.push(models::trigger(s, p, width));
    out.extend(usage::trigger(s, p));
    out
}
struct Choice<'a> {
    id: &'a str,
    name: &'a str,
    detail: &'a str,
    glyph: Option<&'static Icon>,
    chosen: bool,
    disabled: bool,
}
fn choices(s: &Desktop, k: Menu) -> Vec<Choice<'_>> {
    let a = instance(s);
    let mut rows = Vec::new();
    match k {
        Permission => {
            for v in items(&a["permissionModes"]) {
                let id = str_at(v, "value");
                if id.is_empty() {
                    continue;
                }
                let title = zh(&v["name"]);
                rows.push(Choice {
                    id,
                    name: if title.is_empty() { id } else { title },
                    detail: zh(&v["description"]),
                    chosen: permission(s) == id,
                    glyph: Some(if danger(id) {
                        &g::SHIELD_ALERT
                    } else if id == "plan" {
                        &g::LIST_CHECKS
                    } else if matches!(id, "default" | "read-only") {
                        &g::HAND
                    } else {
                        &g::SHIELD_CHECK
                    }),
                    disabled: locked(s),
                })
            }
        }
        Mode => {
            let data = registry(s);
            for v in items(&data["modes"]) {
                let id = str_at(v, "id");
                rows.push(Choice {
                    id,
                    name: mode_name(v),
                    detail: str_at(v, "broken"),
                    chosen: mode(s) == id,
                    glyph: None,
                    disabled: started(s) || locked(s) || !str_at(v, "broken").is_empty(),
                })
            }
            let loading = s
                .requests
                .values()
                .any(|r| r.epoch == s.epoch && matches!(r.action, Action::Modes(_)));
            rows.push(Choice {
                id: "",
                name: if loading {
                    "读取中…"
                } else if data["error"].is_string() {
                    "读取失败，重试"
                } else {
                    "刷新模式"
                },
                detail: str_at(data, "error"),
                chosen: false,
                glyph: Some(&g::REFRESH_CW),
                disabled: loading,
            })
        }
        Add => {
            rows.push(Choice {
                id: "file",
                name: "添加附件",
                detail: "",
                glyph: Some(&g::PAPERCLIP),
                chosen: false,
                disabled: false,
            });
            if codex(s) {
                rows.push(Choice {
                    id: "goal",
                    name: "目标",
                    detail: "设定持续追踪的目标",
                    glyph: Some(&g::TARGET),
                    chosen: s.draft.goal,
                    disabled: plan(s) || references::has_workflow(&s.draft) || s.sending(),
                })
            }
            if supports_plan(s) {
                rows.push(Choice {
                    id: "plan",
                    name: "计划模式",
                    detail: "先调研和拟定方案",
                    glyph: Some(&g::LIGHTBULB),
                    chosen: plan(s),
                    disabled: s.draft.goal || locked(s),
                })
            }
        }
        Account => {
            for v in items(&s.models.data["accounts"]) {
                rows.push(Choice {
                    id: str_at(v, "connectionId"),
                    name: if v["connectionId"].is_string() {
                        str_at(v, "name")
                    } else {
                        "原生配置"
                    },
                    detail: str_at(v, "kind"),
                    glyph: None,
                    chosen: models::same(v, models::selected(s)),
                    disabled: s.models.loading,
                })
            }
        }
        Team => {
            rows.push(Choice {
                id: "",
                name: "独立工作",
                detail: "",
                glyph: None,
                chosen: s.draft.team_id.is_empty(),
                disabled: false,
            });
            for v in items(&s.catalog["teams"]) {
                rows.push(Choice {
                    id: str_at(v, "id"),
                    name: str_at(v, "name"),
                    detail: "",
                    glyph: None,
                    chosen: v["id"] == s.draft.team_id,
                    disabled: false,
                })
            }
        }
    }
    rows
}
fn choose(s: &mut Desktop, tx: &mut Tx, index: usize) {
    let Some(k) = s.controls.open else { return };
    let rows = choices(s, k);
    let Some(v) = rows.get(index).filter(|v| !v.disabled) else {
        return;
    };
    let id = v.id.to_owned();
    if k == Mode && id.is_empty() {
        discover(s, true);
        return;
    }
    dismiss(s, tx);
    match k {
        Permission => apply(s, json!({"permissionMode":id})),
        Mode => apply(s, json!({"agentMode":id})),
        Team => s.draft.team_id = id,
        Account => {
            let selected = s.models.data["accounts"][index].clone();
            if !models::same(&selected, models::selected(s)) {
                models::load(s, Some(selected), true);
            }
        }
        Add => match id.as_str() {
            "file" => s.composer_pick_attachment(tx),
            "goal" => s.draft.goal = !s.draft.goal,
            "plan" => toggle_plan(s),
            _ => {}
        },
    }
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(k) = s.controls.open else {
        return false;
    };
    if ev.key == Key::Escape {
        dismiss(s, tx);
        return true;
    }
    let options = choices(s, k);
    let n = options.len();
    if n == 0 {
        return false;
    }
    let i = s
        .controls
        .cursor
        .or_else(|| options.iter().position(|v| v.chosen));
    match ev.key {
        Key::Down | Key::Up => {
            let forward = ev.key == Key::Down;
            let start = i.unwrap_or(if forward { n - 1 } else { 0 });
            let next = (1..=n)
                .map(|j| {
                    if forward {
                        (start + j) % n
                    } else {
                        (start + n - j) % n
                    }
                })
                .find(|&j| !options[j].disabled);
            s.controls.cursor = next;
            if let Some(j) = next {
                tx.scroll_into_view(format!("option-{j}"))
            }
        }
        Key::Enter => choose(s, tx, i.unwrap_or(0)),
        _ => return false,
    }
    true
}
pub(super) fn menu(s: &Desktop, p: &Pal, (w, h): (f32, f32), k: Menu) -> [El; 2] {
    let [x, y, _, ah] = rune::memo::layout(key(k)).unwrap_or([22., h - 72., 30., 28.]);
    let width = (w - 24.)
        .min(match k {
            Permission | Mode => 328.,
            Add => 292.,
            _ => 258.,
        })
        .max(120.);
    let left = x.clamp(12., (w - width - 12.).max(12.));
    let gap = if k == Permission { 10. } else { 8. };
    let above = y >= h - y - ah || y > 280.;
    let cap = (if above { y } else { h - y - ah } - gap - 12.).max(48.);
    let rows = choices(s, k);
    let mut list = col().w_full().padding(if k == Add { 5. } else { 6. });
    if k == Permission {
        list = list.child(
            label("如何批准 Agent 操作？", SMALL, p.faint)
                .ml(7.)
                .mt(5.)
                .mb(8.),
        )
    }
    if rows.is_empty() {
        list = list.child(
            label(
                if s.models.loading {
                    "读取中…"
                } else {
                    str_at(&s.models.data, "error")
                },
                SMALL,
                p.faint,
            )
            .padding(8.),
        )
    }
    for (i, v) in rows.iter().enumerate() {
        let warning = k == Permission && danger(v.id);
        let ink = if warning {
            Color::srgb(0xe46527)
        } else {
            p.text
        };
        let mut line = row()
            .key(format!("option-{i}"))
            .role("menuitem")
            .label(v.name.to_owned())
            .help(v.detail.to_owned())
            .focusable(!v.disabled)
            .w_full()
            .center_y()
            .gap(if k == Add { 8. } else { 9. })
            .px(if k == Add { 9. } else { 8. })
            .py(if k == Add { 5. } else { 8. })
            .min_h(if k == Add { 34. } else { 0. })
            .radius(if k == Add { 8. } else { 10. });
        if s.controls.cursor == Some(i) || v.chosen {
            line = line.fill(p.hover)
        }
        if let Some(glyph) = v.glyph {
            line = line.child(icon(glyph, 16.).color(ink))
        }
        let mut copy = col()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .child(label(v.name, NAV, ink));
        if !v.detail.is_empty() && k == Permission {
            copy = copy.child(
                text(v.detail.to_owned())
                    .font(TextStyle::new(11., 400.).lh(16.))
                    .wrap()
                    .w_full()
                    .mt(2.)
                    .color(if warning { ink } else { p.faint }),
            )
        }
        line = line.child(copy);
        if matches!(k, Add | Account) && !v.detail.is_empty() {
            line = line.child(label(
                v.detail,
                TextStyle::new(11.5, 400.).lh(15.5),
                p.faint,
            ))
        }
        if v.chosen {
            line = line
                .child(icon(&g::CHECK, if matches!(k, Mode | Add) { 14. } else { 15. }).color(ink))
        } else if matches!(k, Permission | Mode) {
            line = line.child(el().w(11.))
        }
        if k == Mode && v.id.is_empty() {
            list = list.child(rune::hairline(p.border_muted).w_full())
        }
        list = list.child(if v.disabled {
            line.opacity(0.45)
        } else {
            line.hover(p.hover)
                .on_press(move |s: &mut Desktop, tx: &mut Tx| choose(s, tx, i))
        })
    }
    let scroll = scroller("composer-options-list").build::<Desktop>(
        p,
        col().w_full().max_h(cap).shrink().min_h(0.),
        list,
    );
    let mut menu = col()
        .key("composer-options")
        .role("menu")
        .w(width)
        .max_h(cap)
        .clip_soft(0.)
        .radius(if k == Add { 13. } else { 16. })
        .border(1., p.border)
        .fill(p.layer1)
        .box_shadow(shadow(p, 8., 28., 0.09, 0.34))
        .child(scroll)
        .modal_tx(true, dismiss);
    menu = if above {
        menu.pin(Some(left), None, None, Some(h - y + gap))
    } else {
        menu.absolute(left, y + ah + gap)
    };
    if !s.reduce_motion {
        menu = menu.sequence(Sequence::new(motion::ACTIVE).release())
    }
    [
        el().key("dismiss-options")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(dismiss),
        menu,
    ]
}

#[test]
fn permission_and_mode_match_the_active_harness_without_leaving_chat() {
    rune::ensure_el_hooks();
    let mut s = Desktop::from_initial(
        json!({"catalog":{
            "projects":[{"id":"p","sessions":[{"id":"s","agentInstanceId":"a","projectId":"p"}]}],
            "agents":[{"id":"a","enabled":true,"providerId":"codex","permissionMode":"ask","permissionModes":[
                {"value":"ask","name":{"zh-CN":"请求批准"}},{"value":"full-access"}]}]
        }}),
        false,
    );
    let (scheduler, rx) = Scheduler::mock();
    s.link = Some(scheduler);
    let mut tx = Tx::default();
    s.draft.edit = TextEdit::new("keep");
    assert!(mode_trigger(&s, &theme(false), 700).is_none());
    show(&mut s, Permission, &mut tx);
    assert_eq!(choices(&s, Permission)[0].name, "请求批准");
    choose(&mut s, &mut tx, 1);
    let v = rx.try_recv().unwrap();
    assert_eq!(v["method"], "configureOptions");
    assert_eq!(v["input"]["options"]["permissionMode"], "full-access");
    assert!(s.panel.page.is_empty() && s.controls.open.is_none());
    assert_eq!(s.draft.edit.text, "keep");
    s.catalog["agents"][0]["modeDiscovery"] = json!(true);
    s.catalog["agents"][0]["providerId"] = json!("deepseek-harness");
    let key = mode_key(instance(&s));
    s.controls.registries.insert(
        key,
        json!({"defaultMode":"standard","modes":[{"id":"standard"},{"id":"minimal"}]}),
    );
    s.start_task("p".into(), &mut tx);
    show(&mut s, Mode, &mut tx);
    choose(&mut s, &mut tx, 1);
    assert_eq!(options(&s)["agentMode"], "minimal");
    s.select("s".into());
    s.catalog["projects"][0]["sessions"][0]["started"] = json!(true);
    assert!(choices(&s, Mode)[0].disabled);
}
