//! HarnessPanel. Resolve installations, profile state and permissions independently.
use super::*;
use crate::settings_api::{daemon, harness_default, option};
use primitives::*;
mod configuration;
mod plugins;
mod update;
const CAP: TextStyle = settings_font(11., 500.).lh(15.);
const META: TextStyle = settings_font(11.5, 500.).lh(16.);
const NAME: TextStyle = settings_font(14.5, 600.).lh(19.);
const KPI: TextStyle = settings_font(22., 650.).lh(27.5);
const PILL: TextStyle = settings_font(10.5, 500.).lh(16.8);
const ARRIVAL: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).translate(0., 8.),
    rune::Beat::new(0.2)
        .opacity(1.)
        .translate(0., 0.)
        .easing(rune::Easing::cubic(0.22, 1., 0.36, 1.)),
];
#[derive(Default)]
pub(super) struct Harness {
    pending: HashMap<String, (u64, String)>,
    toggles: HashMap<String, u64>,
    checked: HashMap<String, String>,
    filter: String,
    dirty: bool,
    copied: f64,
    update: Option<update::Update>,
    plugin_open: bool,
    available: bool,
    account: String,
    notice: String,
    refresh: bool,
}
impl Harness {
    pub fn clear(&mut self) {
        self.update = None;
        self.copied = 0.;
        self.filter.clear();
        self.dirty = false;
        self.plugin_open = false;
        self.available = false;
        self.account.clear();
        self.notice.clear()
    }
}
fn descriptor<'a>(m: &'a State, id: &str) -> &'a Value {
    items(&m.data["providers"])
        .iter()
        .find(|d| daemon(str_at(d, "providerId")) == daemon(id))
        .unwrap_or(&Value::Null)
}
fn profiles(m: &State) -> &[Value] {
    items(&m.data[if m.page == "agents" { "rows" } else { "agents" }])
}
pub(super) fn profile<'a>(m: &'a State, id: &str) -> Option<&'a Value> {
    profiles(m)
        .iter()
        .find(|v| harness_profile(v) && daemon(str_at(v, "providerId")) == daemon(id))
}
fn command<'a>(m: &'a State, id: &str) -> &'a str {
    profile(m, id)
        .or_else(|| {
            profiles(m)
                .iter()
                .find(|v| daemon(str_at(v, "providerId")) == daemon(id))
        })
        .map(|v| str_at(v, "executable"))
        .unwrap_or_default()
}
pub(super) fn detect(s: &mut Desktop, id: &str, force: bool) {
    let id = daemon(id);
    let m = &mut s.settings;
    if s.headless || id.is_empty() || m.harness.pending.contains_key(id) {
        return;
    }
    let executable = command(m, id).to_string();
    if !force
        && m.harness.checked.get(id) == Some(&executable)
        && m.detections[id].is_object()
        && (m.page == "accounts" || profile(m, id).is_some() || !installed(m, id))
    {
        return;
    }
    let serial = s.counter + 1;
    m.harness
        .pending
        .insert(id.into(), (serial, executable.clone()));
    let draft = json!({"providerId":id,"executable":executable,"ensure":m.page != "accounts" && profile(m,id).is_none()});
    s.command(
        Action::SettingsRead(serial, "detect", id.to_string(), 0),
        "settings",
        json!({"page":"agents","operation":"detect","payload":draft,"sessionId":null}),
    )
}
pub(super) fn detect_all(s: &mut Desktop, force: bool) {
    let ids = items(&s.settings.data["providers"])
        .iter()
        .map(|v| str_at(v, "providerId").to_string())
        .collect::<Vec<_>>();
    for id in ids {
        detect(s, &id, force)
    }
}
fn upsert(m: &mut State, row: Value) {
    let k = if m.page == "agents" {
        "rows"
    } else if matches!(m.page, "skills" | "mcp" | "teams" | "accounts") {
        "agents"
    } else {
        return;
    };
    if let Some(rows) = m.data[k].as_array_mut() {
        if let Some(saved) = rows.iter_mut().find(|r| r["id"] == row["id"]) {
            *saved = row
        } else {
            rows.push(row)
        }
    }
}
pub(crate) fn reply(s: &mut Desktop, serial: u64, op: &str, id: &str, mut input: Value) -> bool {
    let m = &mut s.settings;
    let tested = if op == "detect" {
        if m.harness.pending.get(id).map(|x| x.0) != Some(serial) {
            return false;
        }
        m.harness.pending.remove(id).unwrap().1
    } else {
        if m.harness.toggles.get(id) != Some(&serial) {
            return false;
        }
        m.harness.toggles.remove(id);
        String::new()
    };
    let problem = str_at(&input, "error").to_string();
    let mut value = input["data"]["value"].take();
    let mut changed = false;
    if op == "detect" {
        // While a detection is in flight a saved executable can change, or the user can
        // navigate away. Only cache the path that this request actually checked.
        if descriptor(m, id).is_object() && command(m, id) != tested {
            detect(s, id, true);
            return true;
        }
        let mut checked = tested;
        if !problem.is_empty() {
            value = json!({"installed":false,"error":problem,"executable":checked})
        }
        if value["profile"].is_object() {
            if profile(m, id).is_none() {
                if value["created"] == true {
                    checked = str_at(&value["profile"], "executable").to_string();
                }
                upsert(m, value["profile"].take())
            }
            changed = value["created"] == true;
        }
        if !value["profileError"].is_null() && m.page == "agents" {
            m.error = str_at(&value, "profileError").into()
        }
        m.detections[id] = value;
        m.harness.checked.insert(id.into(), checked);
        if m.page == "agents"
            && m.tab == "agent"
            && m.selected == id
            && !m.harness.dirty
            && !m.harness.plugin_open
            && !m.busy
        {
            edit(m, id)
        }
    } else if !problem.is_empty() {
        if m.page == "agents" {
            toasts::push(s, toasts::Tone::Error, problem)
        }
    } else if value["providerId"] == id {
        let enabled = value["enabled"] != false;
        upsert(m, value);
        changed = true;
        if m.page == "agents" && m.tab == "agent" && m.selected == id && !m.harness.dirty {
            edit(m, id)
        }
        if m.page == "agents" {
            let title = if enabled {
                m.title("已启用 Harness", "Harness enabled")
            } else {
                m.title("已停用 Harness", "Harness disabled")
            };
            toasts::push(s, toasts::Tone::Success, title)
        }
    }
    let m = &mut s.settings;
    if changed && m.harness.pending.is_empty() {
        s.refresh()
    } else if changed {
        s.settings.harness.refresh = true
    }
    if s.settings.harness.pending.is_empty()
        && std::mem::take(&mut s.settings.harness.refresh)
        && !changed
    {
        s.refresh()
    }
    true
}
pub(super) fn installed(m: &State, id: &str) -> bool {
    let result = &m.detections[daemon(id)];
    result["installed"] == true && result["compatible"] != false
}
pub(super) fn ready(m: &State, id: &str) -> bool {
    installed(m, id) && !profile(m, id).is_some_and(|a| a["enabled"] == false)
}
fn set_enabled(d: &mut Value, on: bool) {
    d["enabled"] = json!(on);
    d["updatedAt"] = json!(time_now());
    if !on {
        d["status"] = json!("disabled")
    } else if d["status"] == "disabled" {
        d["status"] = json!("available")
    }
}
fn toggle(s: &mut Desktop, id: &str, on: bool) {
    let m = &mut s.settings;
    if !installed(m, id) || !m.harness.toggles.is_empty() || m.harness.pending.contains_key(id) {
        return;
    }
    let mut d = profile(m, id).cloned().unwrap_or_else(|| {
        harness_default(descriptor(m, id), str_at(&m.detections[id], "executable"))
    });
    set_enabled(&mut d, on);
    let serial = s.counter + 1;
    m.harness.toggles.insert(id.into(), serial);
    s.command(
        Action::SettingsRead(serial, "toggle", id.into(), 0),
        "settings",
        json!({"page":"agents","operation":"toggle","payload":d,"sessionId":null}),
    )
}
fn plugin_source(d: &Value) -> bool {
    d["harnessPlugins"] == true || d["features"]["harnessPlugins"] == true
}
fn edit(m: &mut State, id: &str) {
    let d = descriptor(m, id);
    let detection = &m.detections[id];
    let path = str_at(detection, "executable");
    let mut row = profile(m, id)
        .cloned()
        .unwrap_or_else(|| harness_default(d, path));
    for key in [
        "envPolicyId",
        "permissionMode",
        "appServerPoolSize",
        "imageGenerationConnectionId",
    ] {
        if row["providerOptions"][key].is_null() && !row[key].is_null() {
            row["providerOptions"][key] = row[key].clone()
        }
    }
    let o = &mut row["providerOptions"];
    o["configurationKind"] = json!("harness");
    if o["envPolicyId"].is_null() {
        o["envPolicyId"] = json!("env-standard")
    }
    if o["permissionMode"].is_null() {
        o["permissionMode"] = d["permissionModes"][0]["value"].clone()
    }
    let pool = o["appServerPoolSize"]
        .as_u64()
        .map(|x| x.to_string())
        .unwrap_or_default();
    let accounts = login_accounts(m, id);
    m.harness.account = if accounts.len() == 1 {
        str_at(accounts[0], "id").into()
    } else {
        String::new()
    };
    m.harness.dirty = false;
    m.harness.plugin_open = false;
    m.harness.notice.clear();
    m.harness.copied = 0.;
    m.data["inventory"] = Value::Null;
    m.menu = None;
    m.fields.retain(|k, _| k == "search");
    m.put("executable", str_at(&row, "executable"));
    m.put("poolSize", &pool);
    m.error.clear();
    m.info.clear();
    m.draft = row;
    m.tab = "agent".into();
    m.selected = id.to_string();
}
fn login_accounts<'a>(m: &'a State, id: &str) -> Vec<&'a Value> {
    items(&m.data["accounts"])
        .iter()
        .filter(|r| r["kind"] == "login" && r["enabled"] == true && r["harness"] == id)
        .collect()
}
pub(super) fn loaded(s: &mut Desktop, action: &str) {
    let m = &mut s.settings;
    if m.tab == "agent" {
        let id = m.selected.clone();
        edit(m, &id);
        if action == "save" {
            detect(s, &id, true)
        }
    } else {
        m.tab = "overview".into()
    }
    detect_all(s, false)
}
pub(super) fn changed(s: &mut Desktop, _: &mut Tx) {
    s.settings.harness.dirty = true;
    s.settings.error.clear()
}
fn close_editor(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy || m.harness.update.is_some() {
        return;
    }
    m.harness.dirty = false;
    m.harness.copied = 0.;
    m.harness.plugin_open = false;
    m.tab = "overview".into();
    m.draft = Value::Null;
    m.fields.retain(|k, _| k == "search");
    m.selected.clear();
    m.error.clear();
    m.menu = None;
}
pub(super) fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    let m = &mut s.settings;
    if m.harness.update.is_some() {
        update::close(s, tx);
        return;
    }
    if m.harness.dirty {
        m.error = m
            .title(
                "更改尚未保存，请保存或点击“取消”放弃。",
                "Save your changes or choose Cancel to discard them.",
            )
            .into();
        return;
    }
    close_editor(s, tx)
}
fn navigate(s: &mut Desktop, page: &'static str) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    if m.harness.dirty {
        m.error = m
            .title(
                "更改尚未保存，请先保存或点击“取消”。",
                "Save your changes or cancel before leaving.",
            )
            .into();
        return;
    }
    let id = if m.tab == "agent" {
        m.selected.clone()
    } else {
        String::new()
    };
    open(s, page);
    if matches!(page, "skills" | "mcp") {
        s.settings.target = id
    }
}
pub(super) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    if s.settings.harness.update.is_some() {
        update::dialog_view(s, p, size)
    } else {
        configuration::view(s, p, size)
    }
}
pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    if s.settings.page != "agents" {
        return false;
    }
    let mut dirty = false;
    let h = &mut s.settings.harness;
    if h.copied > 0. {
        if now >= h.copied {
            h.copied = 0.;
            dirty = true
        } else {
            tx.wake_at(h.copied)
        }
    }
    update::poll(s, now, tx) || dirty
}
pub(super) fn plugins_loaded(m: &mut State, value: Value) {
    plugins::loaded(m, value)
}
pub(super) fn install(s: &mut Desktop, _: &mut Tx) {
    plugins::install(s)
}
fn localized<'a>(m: &State, mode: &'a Value, k: &str) -> &'a str {
    let set = &mode[k];
    first(
        set,
        if m.english() {
            &["en-US", "zh-CN"]
        } else {
            &["zh-CN", "en-US"]
        },
    )
}
fn version(v: &str) -> String {
    for s in v.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '+' | '-' | '_')) {
        let v = s.trim_start_matches(['v', 'V']).trim_end_matches('.');
        if v.split('.')
            .take_while(|word| word.starts_with(|c: char| c.is_ascii_digit()))
            .count()
            >= 2
        {
            return format!("v{v}");
        }
    }
    String::new()
}
fn dot(c: Color) -> El {
    el().size(6., 6.).radius(3.).fill(c)
}
fn link(p: &Pal, key: &'static str, name: &str) -> El {
    row()
        .key(format!("kpi-{key}"))
        .focusable(true)
        .role("button")
        .center_y()
        .gap(2.)
        .radius(4.)
        .hover(p.info.alpha(0.07))
        .child(label(name, META, p.faint))
        .child(icon(&g::ARROW_UP_RIGHT, 11.).color(p.faint))
        .on_press(move |s: &mut Desktop, _: &mut Tx| navigate(s, key))
}

fn rank(m: &State, id: &str) -> usize {
    if ready(m, id) {
        0
    } else if installed(m, id) {
        1
    } else {
        2
    }
}
fn totals(m: &State) -> [usize; 3] {
    let mut sizes = [0; 3];
    for d in items(&m.data["providers"]) {
        sizes[rank(m, str_at(d, "providerId"))] += 1
    }
    sizes
}
pub(super) fn heading(m: &State, p: &Pal, heading: &str) -> El {
    let all = items(&m.data["providers"]).len();
    let ready = totals(m)[0];
    let count = m.harness.pending.len();
    let title = if count == 0 {
        m.title("重新检测全部", "Detect all").to_string()
    } else {
        format!("{} ({count})", m.title("检测中", "Detecting"))
    };
    let pill = row()
        .center_y()
        .gap(12.)
        .min_w(0.)
        .flex_wrap()
        .child(label(heading, settings_font(22., 650.).lh(27.5), p.text))
        .child(
            row()
                .h(24.)
                .px(10.)
                .radius(12.)
                .gap(6.)
                .center_y()
                .fill(p.layer1)
                .border(1., p.border_muted)
                .child(dot(if ready > 0 { p.success } else { p.faint }))
                .child(label(
                    &format!("{ready} / {all} {}", m.title("已就绪", "ready")),
                    settings_font(11.5, 500.).lh(17.),
                    p.muted,
                )),
        );
    row()
        .key("heading-agents")
        .w_full()
        .flex_wrap()
        .gap(10.)
        .center_y()
        .child(pill)
        .child(space())
        .child(
            btn(
                p,
                "detect-all",
                &title,
                Some(if count > 0 {
                    &g::LOADER_CIRCLE
                } else {
                    &g::REFRESH_CW
                }),
                false,
                |s, _| {
                    if s.settings.harness.pending.is_empty() {
                        detect_all(s, true)
                    }
                },
            )
            .h(32.)
            .disabled(count > 0 || all == 0)
            .opacity(if count > 0 || all == 0 { 0.6 } else { 1. }),
        )
}
fn deck(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let [a, b, c] = totals(m);
    let total = a + b + c;
    let mut summary = vec![format!("{a} {}", t("已就绪", "ready"))];
    if b > 0 {
        summary.push(format!("{b} {}", t("已停用", "disabled")))
    }
    if c > 0 {
        summary.push(format!("{c} {}", t("待检测", "not detected")))
    }
    let mut bar = row()
        .h(4.)
        .mt(7.)
        .w_full()
        .gap(1.)
        .fill(p.text.alpha(0.08))
        .radius(2.);
    for (n, color) in [
        (a, p.success),
        (b, p.faint.alpha(0.55)),
        (c, p.warning.alpha(0.78)),
    ] {
        if n != 0 {
            bar = bar.child(
                el().h(4.)
                    .w(0.)
                    .grow(n as f32)
                    .radius(2.)
                    .fill(color)
                    .frame_motion(ease(0.42)),
            )
        }
    }
    let cell = || col().min_w(0.).px(20.).py(15.);
    let head = |ic, name: &str| {
        row()
            .w_full()
            .center_y()
            .gap(6.)
            .child(ic)
            .child(label(name, META, p.faint))
            .child(space())
    };
    let large = |n: usize| label(&n.to_string(), KPI, p.text);
    let trailer = |s: &str| label(s, SMALL, p.faint).mt(5.);
    let value = || row().w_full().mt(4.).gap(4.).center_y();
    let sub = |name: &str| label(name, CAP, p.faint).w_full().mt(6.);
    let cli = cell()
        .child(head(
            dot(if a > 0 {
                p.success
            } else {
                p.faint.alpha(0.45)
            }),
            t("本地 CLI 就绪度", "Local CLI readiness"),
        ))
        .child(
            value()
                .child(large(a).color(if a > 0 { p.info } else { p.text }))
                .child(trailer(&format!("/ {total}"))),
        )
        .child(bar)
        .child(sub(&summary.join(" · ")));
    let accounts = items(&m.data["accounts"])
        .iter()
        .filter(|r| r["enabled"] == true)
        .collect::<Vec<_>>();
    let n = accounts.len();
    let logins = accounts.iter().filter(|r| r["kind"] == "login").count();
    let apis = n - logins;
    let details = if n == 0 {
        t(
            "可在“供应商与账号”中绑定官方账号或 API",
            "Connect native accounts or API keys in Providers",
        )
        .into()
    } else if m.english() {
        format!("{logins} native logins · {apis} API providers")
    } else {
        format!("原生登录 {logins} · API 供应商 {apis}")
    };
    let acc = cell()
        .child(
            head(
                icon(&g::USERS, 12.).color(p.faint),
                t("账号与连接", "Accounts & connections"),
            )
            .child(link(p, "accounts", t("管理", "Manage"))),
        )
        .child(
            value()
                .child(large(n))
                .child(trailer(t("个已启用", "active"))),
        )
        .child(sub(&details));
    let count = |k: &str| {
        let tools = items(&m.data["capabilities"])
            .iter()
            .filter(|v| v["kind"] == k);
        let active = tools
            .clone()
            .filter(|tool| {
                tool["enabled"] == true
                    && items(&tool["providerIds"])
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|id| ready(m, id) && descriptor(m, id).is_object())
            })
            .count();
        (active, tools.count())
    };
    let (skills, ns) = count("skill");
    let (mcps, nm) = count("mcp");
    let tool = cell()
        .child(
            head(
                icon(&g::LAYERS, 12.).color(p.faint),
                t("已装配能力", "Active capabilities"),
            )
            .child(link(p, "skills", "Skills"))
            .child(link(p, "mcp", "MCP").ml(4.)),
        )
        .child(
            value()
                .child(large(skills))
                .child(trailer("Skill"))
                .child(label("·", KPI, p.faint.alpha(0.45)).px(4.))
                .child(large(mcps))
                .child(trailer("MCP")),
        )
        .child(sub(&if m.english() {
            format!("{ns} skills · {nm} MCP servers in library")
        } else {
            format!("共 {ns} 项技能 · {nm} 个 MCP 服务可供分配")
        }));
    let vertical = w <= 860.;
    let mut deck = if vertical { col() } else { row().center_y() };
    for (i, piece) in [cli, acc, tool].into_iter().enumerate() {
        if i > 0 {
            deck = deck.child(if vertical {
                rule(p)
            } else {
                el().w(1.).h(110.).fill(p.border_muted)
            })
        }
        deck = deck.child(if vertical {
            piece.w_full()
        } else {
            piece.w(0.).grow(1.)
        })
    }
    deck.w_full()
        .role("group")
        .label(t("Harness 环境概览", "Harness environment overview"))
        .radius(13.)
        .border(1., p.border_muted)
        .fill(p.layer1)
}
struct Details<'a> {
    id: &'a str,
    record: &'a Value,
    profile: &'a Value,
    executable: &'a str,
    name: &'a str,
    detected: bool,
    enabled: bool,
    outdated: bool,
    account: String,
    account_count: usize,
    permission: &'a str,
    model: &'a str,
    skills: usize,
    mcps: usize,
}
fn details<'a>(m: &'a State, d: &'a Value) -> Details<'a> {
    let id = daemon(str_at(d, "providerId"));
    let check = &m.detections[id];
    let profile = profile(m, id).unwrap_or(&Value::Null);
    let path = str_at(profile, "executable").trim();
    let exec = if path.is_empty() {
        str_at(check, "executable")
    } else {
        path
    };
    let accounts = items(&m.data["accounts"])
        .iter()
        .filter(|r| r["harness"] == id && r["enabled"] == true)
        .collect::<Vec<_>>();
    let n = accounts.len();
    let t = |a, b| m.title(a, b);
    let dir = option(profile, "loginProfileDirectory")
        .as_str()
        .unwrap_or_default()
        .trim();
    let account = if n == 1 {
        str_at(accounts[0], "name").into()
    } else if n > 1 {
        format!("{n} {}", t("个账号", "accounts"))
    } else if !dir.is_empty() {
        let matching = items(&m.data["accounts"])
            .iter()
            .filter(|a| {
                a["kind"] == "login"
                    && a["harness"] == id
                    && str_at(a, "loginProfileDirectory").trim() == dir
            })
            .collect::<Vec<_>>();
        if matching.len() == 1 {
            str_at(matching[0], "name").into()
        } else {
            option(profile, "loginProfileLabel")
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(t("独立登录", "Isolated login"))
                .into()
        }
    } else if option(profile, "baseUrl")
        .as_str()
        .is_some_and(|s| !s.is_empty())
        || m.data["credentials"][str_at(profile, "id")] == true
    {
        t("本地 API", "Local API").into()
    } else {
        String::new()
    };
    let modes = items(&d["permissionModes"]);
    let mode = option(profile, "permissionMode");
    let permission = modes
        .iter()
        .find(|r| r["value"] == *mode)
        .or_else(|| modes.first())
        .map(|v| {
            let name = localized(m, v, "name");
            if name.is_empty() {
                str_at(v, "value")
            } else {
                name
            }
        })
        .unwrap_or_default();
    let model = items(&profile["models"])
        .iter()
        .find(|r| r["enabled"] != false)
        .map(|r| first(r, &["displayName", "id"]))
        .unwrap_or_default();
    let count = |k: &str| {
        items(&m.data["capabilities"])
            .iter()
            .filter(|r| {
                r["enabled"] == true
                    && r["kind"] == k
                    && items(&r["providerIds"]).iter().any(|v| *v == id)
            })
            .count()
    };
    Details {
        id,
        record: d,
        profile,
        executable: exec,
        name: str_at(d, "name"),
        detected: installed(m, id),
        enabled: profile["enabled"] != false,
        outdated: check["installed"] == true && check["compatible"] == false,
        account,
        account_count: n,
        permission,
        model,
        skills: count("skill"),
        mcps: count("mcp"),
    }
}
fn status(m: &State, p: &Pal, d: &Details, expanded: bool) -> El {
    let t = |a, b| m.title(a, b);
    let (name, color) = if d.detected && expanded {
        (t("已安装", "Installed"), p.success)
    } else if d.detected && d.enabled {
        (t("就绪", "Ready"), p.success)
    } else if d.detected {
        (t("已停用", "Disabled"), p.faint)
    } else if d.outdated && !expanded {
        (t("需更新", "Outdated"), p.warning)
    } else {
        (t("待检测", "Not detected"), p.warning)
    };
    row()
        .center_y()
        .gap(5.)
        .h(19.)
        .radius(10.)
        .px(7.)
        .fill(color.alpha(0.11))
        .child(dot(color))
        .child(label(name, PILL, color))
}
fn meta(m: &State, p: &Pal, d: &Details, expanded: bool) -> El {
    let raw = str_at(&m.detections[d.id], "version");
    let mut v = version(raw);
    if v.is_empty() && expanded {
        v = if raw.is_empty() {
            m.title("版本未知", "Version unknown")
        } else {
            raw
        }
        .into()
    }
    let mut r = row().center_y().w_full().gap(5.).mt(3.).child(label(
        str_at(d.record, "vendor"),
        META,
        p.faint,
    ));
    if !v.is_empty() {
        r = r
            .child(label("·", META, p.faint))
            .child(label(&v, CAP, p.faint).help(raw.to_owned()))
    }
    r
}
fn chip(p: &Pal, ic: Option<&'static Icon>, name: &str, on: bool) -> El {
    let mut slot = row()
        .min_w(0.)
        .center_y()
        .h(22.)
        .gap(4.)
        .px(7.)
        .radius(6.)
        .help(name.to_string())
        .border(
            1.,
            if on {
                p.info.alpha(0.26)
            } else {
                p.border_muted
            },
        )
        .fill(if on {
            p.info.alpha(0.08)
        } else {
            p.text.alpha(0.025)
        });
    if let Some(g) = ic {
        slot = slot.child(icon(g, 11.).color(if on { p.info } else { p.faint.alpha(0.72) }))
    }
    slot.child(label(name, CAP, if on { p.muted } else { p.faint }))
}
fn toolbar(m: &State, p: &Pal, w: f32, filter: &str) -> El {
    let t = |a, b| m.title(a, b);
    let [a, b, c] = totals(m);
    let mut filters = row()
        .role("tablist")
        .label(t("筛选 Harness", "Filter harnesses"))
        .min_w(0.)
        .flex_wrap()
        .gap(if w < 450. { 12. } else { 20. })
        .center_y();
    for (k, title, n) in [
        ("all", t("全部工具", "All tools"), a + b + c),
        ("ready", t("已就绪", "Ready"), a),
        ("disabled", t("已停用", "Disabled"), b),
        ("missing", t("待检测", "Not detected"), c),
    ] {
        if k == "disabled" && b == 0 {
            continue;
        }
        filters = filters.child(underline(
            p,
            "harness-filter",
            k,
            title,
            Some(n),
            filter == k,
            p.info,
            move |s, _| s.settings.harness.filter = k.into(),
        ))
    }
    let mut search = field(
        m,
        p,
        "search",
        t("搜索名称、厂商或权限...", "Search name, vendor or mode..."),
    )
    .label(t("搜索 Harness", "Search harnesses"))
    .w(if w < 710. { w } else { 260. })
    .h(32.)
    .mb(9.);
    if m.value("search").is_empty() {
        search = search.child(
            el().size(18., 18.)
                .center()
                .radius(4.)
                .border(1., p.border)
                .child(label("/", PILL, p.faint)),
        )
    } else {
        search = search.child(
            icbutton(
                p,
                "harness-clear",
                t("清除搜索", "Clear search"),
                &g::X,
                |s, tx| {
                    s.settings.put("search", "");
                    tx.focus("pref-field-search", false)
                },
            )
            .size(20., 20.),
        )
    }
    if w < 710. {
        col().w_full().gap(8.).child(filters).child(search)
    } else {
        row()
            .w_full()
            .center_y()
            .child(filters)
            .child(space())
            .child(search)
    }
}

fn tool_card(s: &Desktop, p: &Pal, d: &Details, index: usize, width: f32) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let key = d.id.to_owned();
    let title = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(label(d.name, NAME, p.text).help(d.name.to_owned()))
        .child(status(m, p, d, false));
    let mut head = row()
        .w_full()
        .gap(11.)
        .mb(12.)
        .center_y()
        .child(avatar(s, p, d.id, 38., 20.))
        .child(flex(
            col().w_full().child(title).child(meta(m, p, d, false)),
        ));
    if d.detected {
        let id = key.clone();
        let on = d.enabled;
        head = head.child(
            row()
                .key(format!("harness-enable-{}", d.id))
                .size(32., 18.)
                .radius(9.)
                .center_y()
                .px(3.)
                .focusable(true)
                .role("switch")
                .label(format!("{} {}", t("启用", "Enable"), d.name))
                .fill(if on {
                    p.info
                } else if p.dark {
                    Color::WHITE.alpha(0.08)
                } else {
                    Color::srgb(0xcecece)
                })
                .border(1., if on { p.info } else { p.text.alpha(0.12) })
                .child(
                    el().key("thumb")
                        .size(12., 12.)
                        .radius(6.)
                        .ml(if on { 14. } else { 0. })
                        .fill(if !on && p.dark {
                            Color::srgb(0x64748b)
                        } else {
                            Color::WHITE
                        })
                        .frame_motion(ease(0.18)),
                )
                .disabled(!m.harness.toggles.is_empty() || m.harness.pending.contains_key(d.id))
                .opacity(if m.harness.toggles.contains_key(d.id) {
                    0.55
                } else {
                    1.
                })
                .on_press(move |s: &mut Desktop, _: &mut Tx| toggle(s, &id, !on)),
        )
    }
    let mut telemetry = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(6.)
        .min_h(50.)
        .pb(12.);
    if d.detected {
        let account = if d.account.is_empty() {
            t("原生默认登录", "CLI default")
        } else {
            d.account.as_str()
        };
        telemetry = telemetry.child(
            chip(p, Some(&g::USERS), account, !d.account.is_empty())
                .help(if d.account.is_empty() {
                    t("使用 CLI 原生默认登录", "Using CLI default login").to_string()
                } else {
                    d.account.clone()
                })
                .max_w(width - 36.),
        );
        if !d.permission.is_empty() {
            telemetry = telemetry.child(chip(p, Some(&g::SHIELD_CHECK), d.permission, false))
        }
        if !d.model.is_empty() {
            telemetry = telemetry.child(chip(p, None, d.model, true).max_w(width - 36.))
        }
        telemetry = telemetry
            .child(chip(
                p,
                Some(&g::LAYERS),
                &format!("{} Skill", d.skills),
                d.skills > 0,
            ))
            .child(chip(
                p,
                Some(&g::SERVER),
                &format!("{} MCP", d.mcps),
                d.mcps > 0,
            ));
        if plugin_source(d.record) {
            telemetry = telemetry.child(
                chip(p, Some(&g::PUZZLE), t("插件", "Plugins"), false)
                    .help(t("支持原生插件管理", "Supports native plugins")),
            )
        }
    } else {
        let hint = if d.id == "custom" && str_at(d.profile, "executable").is_empty() {
            t("需先配置本地 CLI 映射", "Set up the local CLI mapping")
        } else if d.outdated {
            t("本地 CLI 版本过低，请更新", "Update the local CLI version")
        } else {
            t(
                "未检测到本地命令，点击配置路径或重新检测",
                "CLI not detected — configure path or detect again",
            )
        };
        telemetry = telemetry.child(muted(hint, p).help(hint.to_owned()).color(p.warning))
    }
    let filename = d
        .executable
        .rsplit(['\\', '/'])
        .find(|s| !s.is_empty())
        .unwrap_or(t("未配置命令", "No executable"));
    let id = key.clone();
    let detecting = m.harness.pending.contains_key(d.id);
    let footer = row()
        .w_full()
        .h(38.)
        .center_y()
        .gap(5.)
        .child(icon(&g::TERMINAL, 11.).color(p.faint))
        .child(label(filename, CAP, p.faint).help(d.executable.to_owned()))
        .child(space())
        .child(
            icbutton(
                p,
                &format!("detect-{}", d.id),
                &format!("{} {}", t("重新检测", "Detect"), d.name),
                &g::REFRESH_CW,
                move |s, _| detect(s, &id, true),
            )
            .size(24., 24.)
            .opacity(if detecting { 0.32 } else { 0.66 }),
        )
        .child(label(
            if d.detected {
                t("配置", "Configure")
            } else {
                t("去配置", "Set up")
            },
            SMALL,
            p.muted,
        ))
        .child(icon(&g::CHEVRON_RIGHT, 13.).color(p.muted));
    let mut tile = card(p)
        .key(format!("harness-{key}"))
        .w(width)
        .radius(13.)
        .px(16.)
        .pt(14.)
        .focusable(true)
        .role("button")
        .label(d.name.to_string())
        .hover_border(p.info.alpha(0.40))
        .hover(p.info.alpha(0.05))
        .child(head)
        .child(telemetry)
        .child(space())
        .child(rule(p))
        .child(footer)
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            if !s.settings.harness.toggles.contains_key(&key) {
                edit(&mut s.settings, &key)
            }
        });
    if !d.detected {
        tile = tile.border(1., p.warning.alpha(0.30)).border_dash(4., 3.)
    } else if !d.enabled {
        tile = tile.opacity(0.78)
    }
    if !s.reduce_motion {
        tile = tile.sequence(
            Sequence::new(ARRIVAL)
                .delay(index.min(9) as f64 * 0.025)
                .release(),
        )
    }
    tile
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let filters = ["ready", "disabled", "missing"];
    let counts = totals(m);
    let selected = match m.harness.filter.as_str() {
        "disabled" if counts[1] == 0 => "all",
        "" => "all",
        other => other,
    };
    let query = m.value("search").trim().to_lowercase();
    let mut all = items(&m.data["providers"])
        .iter()
        .map(|v| details(m, v))
        .filter(|d| {
            (selected == "all" || filters[rank(m, d.id)] == selected)
                && (query.is_empty()
                    || [
                        d.name,
                        d.id,
                        str_at(d.record, "vendor"),
                        &d.account,
                        d.permission,
                    ]
                    .join(" ")
                    .to_lowercase()
                    .contains(&query))
        })
        .collect::<Vec<_>>();
    all.sort_by_key(|d| rank(m, d.id));
    let columns = if w <= 600. {
        1
    } else if w <= 860. {
        2
    } else {
        3
    };
    let tile = (w + 14.) / (columns as f32) - 14.;
    let mut grid = col().gap(14.).w_full().pb(16.);
    for (j, group) in all.chunks(columns).enumerate() {
        let mut line = row().w_full().gap(14.).items_stretch().motion(Spring::NONE);
        for (i, item) in group.iter().enumerate() {
            line = line.child(tool_card(s, p, item, j * columns + i, tile))
        }
        grid = grid.child(line)
    }
    if all.is_empty() {
        grid = grid.child(
            col()
                .w_full()
                .py(56.)
                .gap(8.)
                .center()
                .child(icon(&g::SEARCH, 22.).color(p.faint))
                .child(label(
                    m.title("没有找到匹配的 Harness", "No matching harnesses"),
                    NAME,
                    p.text,
                ))
                .child(label(
                    m.title(
                        "试试其他关键词，或切换上方的状态筛选。",
                        "Try another keyword or switch the status filter above.",
                    ),
                    SMALL,
                    p.faint,
                )),
        )
    }
    let page = col()
        .w_full()
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .gap(16.)
        .child(management::spot(s, p, deck(m, p, w), "harness-kpi"))
        .child(
            col()
                .w_full()
                .child(toolbar(m, p, w, selected))
                .child(rule(p)),
        );
    page.child(scroll_remaining(p, "harness-grid", grid))
}
#[cfg(test)]
pub(super) fn fixture(m: &mut State) {
    edit(m, "codex")
}
