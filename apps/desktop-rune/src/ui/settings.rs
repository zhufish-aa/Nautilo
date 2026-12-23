//! Native counterpart of SettingsPage.tsx. Keep the underlying workspace mounted in state.
use super::*;
mod connections;
mod diagnostics;
mod harness;
mod plugins;
mod primitives;
use crate::settings_api::harness_profile;
pub(crate) use harness::poll as poll_harness;
pub(crate) fn read_reply(
    s: &mut Desktop,
    serial: u64,
    op: &str,
    id: &str,
    revision: u64,
    reply: Value,
) -> bool {
    match op {
        "capParse" => management::parsed(s, serial, revision, id, reply),
        "diagnose" => diagnostics::store::reply(s, serial, reply),
        "registry" => plugins::reply(s, serial, reply),
        "teamModels" => teams::models_reply(s, serial, reply),
        "remoteStatus" | "relays" => remote::reply(s, serial, op, revision, reply),
        "detect" | "toggle" => harness::reply(s, serial, op, id, reply),
        _ => connections::read_reply(s, serial, op, id, revision, reply),
    }
}
#[cfg(test)]
mod parity;
pub(crate) use connections::poll_login;
pub(crate) use management::poll as poll_library;
mod management;
mod themes;
pub(crate) use themes::{palette, tints};
mod preferences;
mod request_logs;
pub(crate) use request_logs::poll as poll_logs;
mod remote;
pub(crate) use remote::poll as poll_remote;
mod teams;
mod toasts;
pub(crate) use toasts::poll as poll_toasts;
mod usage_summary;

type Entry = (&'static str, &'static str, &'static str, &'static Icon);
const SECTIONS: &[Entry] = &[
    ("general", "通用", "General", &g::SETTINGS_2),
    ("appearance", "外观", "Appearance", &g::MONITOR),
    ("agents", "Harness 管理", "Harnesses", &g::BOX),
    ("assistant", "助手", "Assistant", &g::ORBIT),
    (
        "accounts",
        "供应商与账号",
        "Providers & accounts",
        &g::USERS,
    ),
    ("usage", "用量与费用", "Usage & costs", &g::BAR_CHART3),
    ("teams", "团队管理", "Teams", &g::USERS),
    ("skills", "Skills 技能", "Skills", &g::LAYERS),
    ("mcp", "MCP 服务", "MCP servers", &g::SERVER),
    ("plugins", "插件", "Plugins", &g::PUZZLE),
    ("remote", "远程连接", "Remote access", &g::SMARTPHONE),
    (
        "notifications",
        "通知与快捷指令",
        "Notifications & shortcuts",
        &g::BELL,
    ),
];
const ARRIVE: &[rune::Beat] = &[
    rune::Beat::new(0.)
        .opacity(0.6)
        .translate(0., 10.)
        .scale(0.995),
    // Sample the original 500 ms spring (bounce .2) rather than animating the whole layout.
    rune::Beat::new(0.05)
        .opacity(0.71)
        .translate(0., 7.25)
        .scale(0.9964)
        .easing(rune::Easing::cubic(0.36, 0., 0.75, 0.5)),
    rune::Beat::new(0.125)
        .opacity(0.899)
        .translate(0., 2.525)
        .scale(0.9987)
        .easing(rune::Easing::cubic(0.31, 0.49, 0.66, 0.8)),
    rune::Beat::new(0.240)
        .opacity(1.)
        .translate(0., 0.)
        .scale(1.)
        .easing(rune::Easing::cubic(0.26, 0.65, 0.57, 0.93)),
    rune::Beat::new(0.315)
        .translate(0., -0.152)
        .scale(1.000076)
        .easing(motion::OUT),
    rune::Beat::new(0.5).easing(motion::OUT),
];
// Follow the active UI sans font selected in Appearance (default Inter + system fallback).
const fn settings_font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}
const SMALL: TextStyle = settings_font(12., 450.).lh(18.);
const TITLE: TextStyle = settings_font(15., 600.).lh(22.);
const NAV: TextStyle = settings_font(13., 500.).lh(20.);
const META: TextStyle = settings_font(10.5, 430.).lh(16.);
const HEADING: TextStyle = settings_font(14., 600.).lh(21.);
const REGULAR: TextStyle = settings_font(14., 500.).lh(20.);
mod select_field;
use select_field::{Menu, menu, options, select, select_with};
#[derive(Default)]
pub(crate) struct State {
    pub images: Option<rune::ImageCache>,
    library: management::Library,
    market: plugins::Market,
    team: teams::Team,
    relay_cache: remote::RelayCache,
    remote: remote::Remote,
    qr: Option<rune::Image>,
    login: Option<crate::account_login::Login>,
    account_cache: connections::AccountCache,
    account: connections::Accounts,
    checks: diagnostics::store::Store,
    diag: diagnostics::Diagnostic,
    toasts: toasts::Toasts,
    usage_session: String,
    usage: usage_summary::Usage,
    logs: request_logs::Logs,
    harness: harness::Harness,
    detections: Value,
    target: String,
    pub(crate) page: &'static str,
    embedded: bool,
    serial: u64,
    data: Value,
    operation: String,
    busy: bool,
    error: String,
    info: String,
    fields: HashMap<String, TextEdit>,
    draft: Value,
    selected: String,
    tab: String,
    detail: String,
    themes: themes::Book,
    theme_hot: String,
    prefs: Value,
    pub(crate) snippet: Option<(usize, usize)>,
    more: bool,
    show_secret: bool,
    menu: Option<Menu>,
    confirm: String,
    limit: usize,
    pub(crate) tour: usize,
}
impl State {
    pub(crate) fn initial() -> Self {
        Self {
            prefs: json!({"promptSnippets": [
                {"id":"seed-test-fix","title":"跑测试并修红","text":"运行本项目的测试，定位失败的用例并修复，直到全部通过。"},
                {"id":"seed-review","title":"审查本次改动","text":"审查当前工作区的改动，指出潜在 bug、回归风险和可简化之处，按严重程度排序。"},
                {"id":"seed-commit","title":"中文 commit","text":"提交当前改动，编写简洁的中文 commit message，并说明改动摘要。"},
            ]}),
            ..Self::default()
        }
    }
    pub(crate) fn visible(&self) -> bool {
        !self.page.is_empty() && !self.embedded
    }
    pub(crate) fn is_embedded(&self) -> bool {
        !self.page.is_empty() && self.embedded
    }
    pub(crate) fn active(&self) -> bool {
        !self.page.is_empty()
    }
    pub(crate) fn english(&self) -> bool {
        self.prefs["locale"] == "en-US"
    }
    pub(crate) fn notifications(&self) -> bool {
        self.prefs["notificationsEnabled"] != false
    }
    pub(crate) fn sound(&self) -> bool {
        self.prefs["notificationSound"] != false
    }
    pub(crate) fn show_nav(&self, key: &str) -> bool {
        self.prefs[key]
            .as_bool()
            .unwrap_or_else(|| !items(&self.prefs["hiddenNav"]).iter().any(|v| v == key))
    }
    fn set_nav(&mut self, key: &str, visible: bool) {
        let mut hidden = items(&self.prefs["hiddenNav"]).to_vec();
        hidden.retain(|item| item != key);
        if !visible {
            hidden.push(json!(key))
        }
        self.prefs["hiddenNav"] = Value::Array(hidden);
        // Replace the earlier Rune boolean flag after the first edit.
        if let Some(values) = self.prefs.as_object_mut() {
            values.remove(key);
        }
    }
    pub(crate) fn theme(&self) -> &str {
        str_at(&self.prefs, "theme")
    }
    pub(crate) fn font_family(&self) -> &str {
        str_at(&self.prefs, "fontFamily")
    }
    pub(crate) fn mono_font_family(&self) -> &str {
        str_at(&self.prefs, "monoFontFamily")
    }
    pub(crate) fn render_mode(&self) -> &str {
        match str_at(&self.prefs, "renderMode") {
            "compat" => "compat",
            "gpu" => "gpu",
            _ => "auto",
        }
    }
    pub(crate) fn restore(&mut self, dir: &std::path::Path) {
        self.account_cache.restore(dir);
        if let Ok(bytes) = std::fs::read(dir.join("rune-preferences.json"))
            && let Ok(Value::Object(map)) = serde_json::from_slice(&bytes)
        {
            // Only present keys override defaults. An explicit empty snippets array stays empty.
            if let Some(prefs) = self.prefs.as_object_mut() {
                prefs.extend(map);
            } else {
                self.prefs = Value::Object(map);
            }
            self.themes.install(&self.prefs["customThemes"]);
        }
    }
    fn value(&self, k: &str) -> &str {
        self.fields.get(k).map(|e| e.text.as_str()).unwrap_or("")
    }
    fn put(&mut self, k: &str, value: &str) {
        self.fields.insert(k.into(), TextEdit::new(value));
    }
    fn title<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.english() { en } else { zh }
    }
}
pub(crate) fn route(page: &str) -> Option<&'static str> {
    match page {
        "settings" => Some("general"),
        "assistant" => None,
        _ => SECTIONS.iter().find(|x| x.0 == page).map(|x| x.0),
    }
}
fn close(s: &mut Desktop) {
    let m = &mut s.settings;
    m.login = None;
    m.qr = None;
    m.library = Default::default();
    m.market = Default::default();
    m.team = Default::default();
    m.remote = Default::default();
    m.logs = Default::default();
    m.usage = Default::default();
    m.usage_session.clear();
    m.harness.clear();
    m.target.clear();
    m.account = Default::default();
    m.diag = Default::default();
    m.page = "";
    m.embedded = false;
    m.toasts = Default::default();
    m.serial += 1;
    m.fields.clear();
    m.draft = Value::Null;
    m.data = Value::Null;
    m.menu = None;
    m.tour = 0;
    m.show_secret = false;
    m.busy = false;
    m.operation.clear();
    if s.panel.page == "assistant" {
        super::assistant::open(s)
    }
}
// Keep the original variable font in read-only, demand-paged executable data.
// Rune can use the static SFNT directly without allocating a Vec and then an Arc.
static NOTO_SC: &[u8] = include_bytes!("../../../mobile/app/src/main/res/font/noto_sans_sc.ttf");

fn ensure_bundled_font(family: &str) {
    if !family.eq_ignore_ascii_case("Noto Sans SC") {
        return;
    }
    if !rune::text::installed_families()
        .iter()
        .any(|f| f.name().eq_ignore_ascii_case(family))
    {
        // Rune deduplicates repeated registrations by static address.
        rune::text::add_static_font(NOTO_SC);
    }
}

pub(crate) fn apply_fonts(m: &State) {
    let custom_sans = m.font_family().trim();
    ensure_bundled_font(custom_sans);
    let sans = match custom_sans {
        "" => "Inter".to_owned(),
        custom => format!("{custom}, Inter"),
    };
    let mono = match m.mono_font_family().trim() {
        "" => "OpenMono".to_owned(),
        custom => format!("{custom}, OpenMono"),
    };
    rune::text::choose_families(&sans, &mono);
}

pub(crate) fn open(s: &mut Desktop, page: &'static str) {
    open_section_with_mode(s, page, None, false)
}
pub(crate) fn open_embedded(s: &mut Desktop, page: &'static str) {
    open_section_with_mode(s, page, None, true)
}
pub(crate) fn close_embedded(s: &mut Desktop) {
    if s.settings.is_embedded() {
        close(s)
    }
}
pub(crate) fn session_usage(s: &mut Desktop, requests: bool) {
    open_section_with_mode(s, "usage", Some(requests), false)
}
fn open_section_with_mode(
    s: &mut Desktop,
    page: &'static str,
    session_requests: Option<bool>,
    embedded: bool,
) {
    if s.settings.page == page
        && s.settings.embedded == embedded
        && session_requests.is_none()
        && s.settings.usage_session.is_empty()
    {
        return;
    }
    let m = &mut s.settings;
    m.login = None;
    m.qr = None;
    m.library = Default::default();
    m.market = Default::default();
    m.team = Default::default();
    m.remote = Default::default();
    m.logs = Default::default();
    m.usage = Default::default();
    m.usage_session.clear();
    m.harness.clear();
    m.target.clear();
    m.account = Default::default();
    m.diag = Default::default();
    m.serial += 1;
    m.page = page;
    m.embedded = embedded;
    m.busy = false;
    m.operation.clear();
    m.error.clear();
    m.info.clear();
    m.data = Value::Null;
    m.fields.clear();
    m.tab.clear();
    m.selected.clear();
    m.detail.clear();
    m.menu = None;
    m.show_secret = false;
    m.draft = Value::Null;
    m.confirm.clear();
    m.limit = if page == "usage" { 50 } else { 40 };
    if let Some(requests) = session_requests {
        m.usage_session = s.session.clone();
        if requests {
            m.tab = "logs".into()
        }
    }
    m.theme_hot.clear();
    m.more = page == "appearance" && !matches!(m.theme(), "" | "system" | "light" | "dark");
    if page == "notifications" {
        preferences::init_snippets(m)
    }
    if session_requests == Some(true) {
        request(s, "logs", Value::Null)
    } else if !matches!(page, "general" | "appearance" | "notifications") {
        request(s, "list", Value::Null)
    }
}
fn request(s: &mut Desktop, action: &str, payload: Value) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    m.info.clear();
    m.error.clear();
    m.busy = true;
    m.operation = action.to_owned();
    m.serial += 1;
    toasts::prepare(m, action, &payload);
    let mut input = json!({"page":m.page,"operation":action,"sessionId":null});
    input["payload"] = if m.page == "usage" && action == "list" {
        json!({"period":m.value("period"),"query":m.value("search"),"harness":m.value("harness"),"includeChildren":m.value("children")!="hide"})
    } else {
        payload
    };
    if m.page == "usage" && !m.usage_session.is_empty() {
        input["payload"]["sessionId"] = json!(m.usage_session)
    }
    s.command(Action::Settings(s.settings.serial), "settings", input);
}
pub(crate) fn receive(s: &mut Desktop, serial: u64, mut reply: Value) -> bool {
    let m = &mut s.settings;
    if m.serial != serial || !m.active() {
        return false;
    }
    m.busy = false;
    let operation = std::mem::take(&mut m.operation);
    m.logs.silent = false;
    m.error = str_at(&reply, "error").into();
    if !m.error.is_empty() {
        if m.page == "plugins" && matches!(operation.as_str(), "toggle" | "install" | "delete") {
            m.confirm.clear();
            m.draft = Value::Null;
            let error = std::mem::take(&mut m.error);
            toasts::push(s, toasts::Tone::Error, error);
            return true;
        }
        if matches!(m.page, "skills" | "mcp") {
            management::failed(m)
        }
        if m.page == "accounts" {
            connections::failed(m)
        }
        return true;
    }
    let mut result = reply["data"].take();
    let action = str_at(&result, "operation").to_string();
    let mut data = result["value"].take();
    toasts::complete(s, &action, &data);
    let m = &mut s.settings;
    if matches!(m.page, "skills" | "mcp") && m.library.modal == "editor" && action == "capFile" {
        management::editor_file(s, &data);
        return true;
    }
    if matches!(m.page, "skills" | "mcp") && management::received(m, &action, &mut data) {
        if action == "capImport" {
            s.refresh()
        }
        return true;
    }
    if action == "logs" {
        m.data["logs"] = data["logs"].take();
        m.data["accounts"] = data["accounts"].take();
        request_logs::index(s);
        return true;
    }
    if action == "harnessPlugins" {
        harness::plugins_loaded(m, data);
        return true;
    }
    if action == "models" {
        connections::models(m, data);
        return true;
    }
    if action == "export" {
        return true;
    }
    if action == "scan" {
        connections::scan(m, data);
        return true;
    }
    if action == "import" && m.page == "accounts" {
        connections::imported(s, data);
        return true;
    }
    if m.page == "remote" {
        remote::loaded(s, &action, data);
        return true;
    }
    m.data = data;
    if action != "list" {
        m.confirm.clear();
        if action == "delete" {
            m.selected.clear()
        }
        if action == "addHarness" && s.new_project.is_some() {
            s.new_agent = format!("harness-{}", m.selected);
            s.draft.selection = Value::Null;
        }
    }
    match m.page {
        "usage" if m.data["logs"].is_array() => {
            request_logs::index(s);
            return true;
        }
        "accounts" | "assistant" => connections::loaded(m),

        "plugins" => {
            plugins::loaded(s, &action);
            if action != "list" {
                s.refresh()
            }
            return true;
        }
        "teams" => teams::loaded(m),
        "skills" | "mcp" => management::loaded(m),
        "agents" => {
            harness::loaded(s, &action);
            if action != "list" {
                s.refresh()
            }
            return true;
        }
        _ => {}
    }
    if m.page == "assistant"
        && action == "list"
        && let Some(account) = items(&m.data["rows"]).iter().find(|v| {
            v["id"] == m.draft["connectionId"]
                && v["kind"] == "login"
                && items(&v["models"]).is_empty()
                && crate::settings_api::available(v)
        })
    {
        let input = json!({"connectionId":account["id"],"revision":account["revision"]});
        request(s, "models", input);
    }
    if action != "list" {
        s.refresh()
    }
    if matches!(s.settings.page, "skills" | "mcp") {
        harness::detect_all(s, false)
    }
    if s.settings.page == "accounts" {
        connections::finish(s)
    }
    true
}
fn ratio(n: usize, d: usize) -> Option<f64> {
    (d > 0).then(|| n as f64 / d as f64)
}
fn percent(n: Option<f64>) -> String {
    n.map(|v| format!("{}%", format!("{:.1}", v * 100.).trim_end_matches(".0")))
        .unwrap_or_else(|| "—".into())
}
fn provider_name(id: &str) -> &str {
    match id {
        "codex" => "Codex",
        "claude-code" | "claude" => "Claude Code",
        "opencode" => "OpenCode",
        "kimi" | "kimi-code" => "Kimi Code",
        "custom-cli" | "custom" => "Custom CLI",
        "antigravity" => "Antigravity",
        "deepseek" | "deepseek-harness" => "DeepSeek Harness",
        "commandcode" => "CommandCode",
        v => v,
    }
}
fn time_label(v: &str, short: bool) -> String {
    v.parse::<chrono::DateTime<chrono::Utc>>()
        .map(crate::settings_api::local_time)
        .map(|t| {
            t.format(if short {
                "%m/%d %H:%M"
            } else {
                "%Y/%-m/%-d %H:%M:%S"
            })
            .to_string()
        })
        .unwrap_or_else(|_| v.to_owned())
}
fn first<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|k| str_at(v, k))
        .find(|x| !x.is_empty())
        .unwrap_or("")
}
fn save(s: &mut Desktop) {
    if let Some(dir) = &s.preferences_dir
        && let Err(e) = std::fs::write(
            dir.join("rune-preferences.json"),
            s.settings.prefs.to_string(),
        )
    {
        s.settings.error = e.to_string()
    }
}
pub(crate) fn first_run(s: &mut Desktop) {
    // Do not interrupt upgrades from clients that did not store this flag.
    let new_user = items(&s.catalog["projects"]).is_empty()
        && s.preferences_dir
            .as_ref()
            .is_none_or(|dir| !dir.join("rune-preferences.json").exists());
    if s.settings.prefs["onboardingCompleted"]
        .as_bool()
        .map_or(new_user, |done| !done)
    {
        s.settings.tour = 1;
    }
}
pub(crate) fn finish_tour(s: &mut Desktop) {
    s.settings.tour = 0;
    s.settings.prefs["onboardingCompleted"] = json!(true);
    save(s);
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.menu.is_some() {
        return Menu::key_event(s, ev, tx);
    }
    if ev.key == Key::Escape {
        if s.settings.page == "agents" && s.settings.tab == "agent" {
            harness::dismiss(s, tx)
        } else if s.settings.page == "plugins" && !s.settings.confirm.is_empty() {
            plugins::dismiss(s, tx)
        } else if !s.settings.library.modal.is_empty() {
            management::dismiss(s, tx)
        } else if !s.settings.team.modal.is_empty() {
            teams::dismiss(s, tx)
        } else if !s.settings.remote.modal.is_empty() {
            remote::dismiss(s, tx)
        } else if !s.settings.account.modal.is_empty() {
            connections::cancel_modal(s, tx)
        } else if s.settings.usage.hover.take().is_some() {
            return true;
        } else if s.settings.logs.drawer {
            request_logs::dismiss(s, tx)
        } else if s.settings.tour > 0 {
            finish_tour(s)
        } else if !s.settings.confirm.is_empty() {
            if s.settings.page == "remote" && s.settings.confirm == "relay-menu" {
                tx.focus("pref-relay-picker", false)
            }
            s.settings.confirm.clear()
        } else if !s.settings.embedded {
            close(s)
        } else {
            return false;
        }
        return true;
    }
    if matches!(s.settings.page, "agents" | "skills" | "mcp" | "plugins")
        && s.settings.tab != "agent"
        && s.settings.library.modal.is_empty()
        && s.settings.confirm.is_empty()
        && !s.settings.fields.values().any(|v| v.focused)
        && matches!(&ev.key,Key::Text(v) if v=="/")
        && !ev.mods.ctrl
        && !ev.mods.cmd
        && !ev.mods.alt
    {
        tx.focus("pref-field-search", false);
        return true;
    }
    false
}
fn field(m: &State, p: &Pal, key: &str, hint: &str) -> El {
    let empty = TextEdit::new("");
    let edit = m.fields.get(key).unwrap_or(&empty);
    let k = key.to_string();
    let snippet = key.starts_with("snippet-");
    let style = if key.starts_with("model-") || key == "new-effort" || key == "catalog-query" {
        settings_font(13., 450.).lh(19.)
    } else if matches!(m.page, "accounts" | "agents" | "skills" | "mcp") {
        settings_font(12.5, 500.).lh(18.)
    } else if snippet {
        settings_font(12.25, 500.).lh(17.5)
    } else if matches!(m.page, "usage" | "remote") {
        settings_font(12., 450.).lh(18.)
    } else {
        NAV
    };
    let accessible_name = match (m.page, key) {
        ("assistant", "steps") => m.title("每条指令的步数上限", "Step limit per request"),
        ("accounts", "import-query") => m.title("搜索导入连接", "Search connections to import"),
        ("accounts", "new-effort") => m.title("自定义推理档位", "Custom reasoning level"),
        ("accounts", k) if k.ends_with("-contextWindow") => {
            m.title("上下文窗口 token 数", "Context window in tokens")
        }
        _ => hint,
    };
    let mut input = opencode_ui::style::field(edit, style)
        .key(format!("pref-field-{key}"))
        .single_line()
        .spellcheck(false)
        .label(accessible_name.to_string())
        .color(p.text)
        .selection_style(p.field_selection)
        .min_w(0.)
        .shrink()
        .grow(1.)
        .placeholder(hint.to_string(), p.faint)
        .on_edit(move |s: &mut Desktop| {
            s.settings
                .fields
                .entry(k.clone())
                .or_insert_with(|| TextEdit::new(""))
        });
    if matches!(m.page, "skills" | "mcp") && key.starts_with("cap-") {
        input = management::bind(m, key, input)
    }
    if m.page == "teams" {
        input = teams::bind(input, key)
    }
    if key == "apiKey" && !m.show_secret {
        input = input.secure()
    }
    if key == "search" && m.page == "usage" {
        input = input.on_input_change(usage_summary::schedule)
    }
    if m.page == "remote" && key.starts_with("relay-url-") {
        input = input.on_input_change(remote::relay_edited)
    }
    if m.page == "accounts" && connections::input_key(key) {
        let field = key.to_string();
        input = input
            .on_input_change(move |s: &mut Desktop, _: &mut Tx| connections::changed(s, &field))
    }
    if m.page == "agents" && matches!(key, "executable" | "poolSize") {
        input = input.on_input_change(harness::changed)
    }
    if m.page == "assistant" && key == "steps" {
        input = input.on_key(connections::step_key);
    }
    if key == "spec" {
        input = input.on_key(|s: &mut Desktop, e: &KeyEvent, tx: &mut Tx| {
            if e.key == Key::Enter
                && !s
                    .settings
                    .fields
                    .get("spec")
                    .is_some_and(|v| v.is_composing())
            {
                harness::install(s, tx);
                true
            } else {
                false
            }
        })
    }
    if key == "new-effort" {
        input = input.on_key(|s: &mut Desktop, e: &KeyEvent, tx: &mut Tx| {
            if e.key == Key::Enter
                && !s
                    .settings
                    .fields
                    .get("new-effort")
                    .is_some_and(|v| v.is_composing())
            {
                connections::add_effort(s, tx);
                true
            } else {
                false
            }
        })
    }
    if key.starts_with("snippet-") {
        input = input.on_input_change(|s: &mut Desktop, _: &mut Tx| preferences::update_snippets(s))
    }
    let mut b = row()
        .h(if snippet { 31.5 } else { 36. })
        .w_full()
        .px(if snippet {
            11.5
        } else if key == "steps" {
            11.
        } else {
            10.
        })
        .gap(7.)
        .center_y()
        .radius(if snippet { 7. } else { 8. })
        .fill(p.layer1)
        .border(
            1.,
            if key == "steps" && !edit.focused {
                p.border_muted
            } else if snippet {
                if edit.focused {
                    p.faint
                } else {
                    p.border_muted
                }
            } else if edit.focused {
                p.info
            } else {
                p.border
            },
        );
    if matches!(
        key,
        "search" | "plugin-query" | "log-query" | "catalog-query" | "diag-query" | "import-query"
    ) {
        b = b.child(
            icon(
                &g::SEARCH,
                match key {
                    "catalog-query" => 20.,
                    "diag-query" => 12.,
                    _ => 15.,
                },
            )
            .color(p.faint),
        )
    }
    b.child(input)
}
fn btn(
    p: &Pal,
    key: &str,
    name: &str,
    glyph: Option<&'static Icon>,
    primary: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let description = if !name.is_empty() {
        name
    } else if key.contains("remove") || key.contains("delete") {
        "删除"
    } else if key.contains("edit") {
        "编辑"
    } else if key == "reveal-key" {
        "显示或隐藏密钥"
    } else if key == "install-local" {
        "从本地目录安装"
    } else {
        "关闭"
    };
    let ink = if primary { p.bg_base } else { p.muted };
    let mut b = row()
        .key(format!("pref-{key}"))
        .role("button")
        .label(description.to_owned())
        .help(description.to_owned())
        .focusable(true)
        .h(34.)
        .px(11.)
        .gap(7.)
        .center()
        .radius(8.)
        .border(1., if primary { p.text } else { p.border })
        .fill(if primary { p.text } else { p.layer1 })
        .hover(if primary { p.muted } else { p.hover })
        .press_scale(0.98);
    if let Some(ic) = glyph {
        b = b.child(primitives::button_icon(ic, 14., ink))
    }
    if !name.is_empty() {
        b = b.child(label(
            name,
            if matches!(key, "fetch-models" | "add-model") {
                SMALL
            } else {
                NAV
            },
            ink,
        ))
    }
    b.on_press(f)
}
fn switch(
    p: &Pal,
    key: &str,
    name: &str,
    on: bool,
    f: impl Fn(&mut Desktop, bool) + 'static,
) -> El {
    styled_switch(p, key, name, on, SwitchStyle::Setting, f)
}

#[derive(Clone, Copy, PartialEq)]
enum SwitchStyle {
    Setting,
    Skill,
    Mcp,
    HarnessDialog,
}

fn styled_switch(
    p: &Pal,
    key: &str,
    name: &str,
    on: bool,
    kind: SwitchStyle,
    f: impl Fn(&mut Desktop, bool) + 'static,
) -> El {
    // Thumb offsets are measured from the inside edge of a 1px track.
    let (w, h, size, travel, off) = match kind {
        SwitchStyle::Setting => (34., 20., 16., 12., 0xffffff),
        SwitchStyle::Skill => (34., 20., 14., 14., 0x71717a),
        SwitchStyle::Mcp => (34., 20., 14., 14., 0x64748b),
        SwitchStyle::HarnessDialog => (35., 19.25, 14., 18., 0xffffff),
    };
    let tool = matches!(kind, SwitchStyle::Mcp | SwitchStyle::Skill);
    let mut track = row()
        .key(format!("pref-{key}"))
        .role("switch")
        .checked(on)
        .label(name.to_owned())
        .focusable(true)
        .size(w, h)
        .px(3.)
        .radius(h / 2.)
        .center_y()
        .fill(if on {
            p.info
        } else if p.dark {
            Color::WHITE.alpha(if tool { 0.09 } else { 0.14 })
        } else {
            Color::srgb(0xcecece)
        });
    if tool && !on {
        track = track.border(1., p.text.alpha(0.12));
    }
    if kind == SwitchStyle::Skill && on {
        track = track.box_shadow(Shadow {
            color: p.info.alpha(0.6),
            blur: 12.,
            spread: -2.,
            ..Default::default()
        });
    }
    let motion = if kind == SwitchStyle::Skill {
        rune::Curve::tween(0.22, rune::Easing::cubic(0.34, 1.56, 0.64, 1.))
    } else {
        ui_curve(0.18)
    };
    track
        .child(
            el().key("thumb")
                .size(size, size)
                .ml(if on { travel } else { 0. })
                .radius(size * 0.5)
                .fill(if on || !p.dark {
                    Color::WHITE
                } else {
                    Color::srgb(off)
                })
                .frame_motion(motion),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            f(s, !on);
            tx.animated()
        })
}
fn card(p: &Pal) -> El {
    col()
        .w_full()
        .min_w(0.)
        .fill(p.layer1)
        .border(1., p.border_muted)
        .radius(12.)
}
fn panel(p: &Pal, title: &str, glyph: &'static Icon, body: El) -> El {
    card(p)
        .border_layout()
        .child(
            row()
                .w_full()
                .h(60.)
                .px(16.)
                .center_y()
                .gap(11.)
                .child(
                    row()
                        .size(30., 30.)
                        .center()
                        .radius(8.)
                        .fill(Color::srgb(if p.dark { 0x1f1f20 } else { 0xf8f8f8 }))
                        .border(1., p.border_muted)
                        .child(icon(glyph, 16.).color(p.muted)),
                )
                .child(label(title, HEADING, p.text)),
        )
        .child(rule(p))
        .child(col().w_full().px(16.).child(body))
}
fn rule(p: &Pal) -> El {
    rune::rule(1., p.border_muted).w_full()
}
fn note(p: &Pal, value: &str) -> El {
    text(value.to_owned()).font(SMALL).color(p.faint).w_full()
}
fn line(p: &Pal, title: &str, desc: &str, control: El) -> El {
    let mut copy = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(4.)
        .child(label(title, NAV, p.text).help(title.to_string()));
    if !desc.is_empty() {
        copy = copy.child(
            note(p, desc)
                .wrap()
                .font(settings_font(12., 400.).lh(19.8))
                .color(p.muted),
        )
    }
    row()
        .w_full()
        .min_h(56.)
        .py(12.)
        .gap(16.)
        .center_y()
        .child(copy)
        .child(control)
}
fn flex_vertical(child: El) -> El {
    col().w_full().child(child)
}
fn flex(child: El) -> El {
    col().w(0.).grow(1.).min_w(0.).child(child)
}
fn pair(w: f32, left: El, right: El) -> El {
    if w <= 800. {
        col()
            .w_full()
            .key("settings-single-column")
            .gap(16.)
            .child(flex_vertical(left))
            .child(flex_vertical(right))
    } else {
        row()
            .w_full()
            .key("settings-two-columns")
            .items_stretch()
            .gap(16.)
            .child(left.w(0.).grow(1.))
            .child(right.w(0.).grow(1.))
    }
}
fn rail_width(w: f32) -> f32 {
    if w <= 560. {
        60.
    } else if w <= 800. {
        180.
    } else if w <= 1100. {
        188.
    } else {
        212.
    }
}
fn ui_curve(seconds: f32) -> rune::Curve {
    rune::Curve::tween(seconds, rune::Easing::cubic(0.23, 1., 0.32, 1.))
}
fn rail(m: &State, p: &Pal, width: f32) -> El {
    let short = width == 60.;
    let extra = m.palette_override().is_some();
    let nav_tween = ui_curve(0.14);
    let mut back = row()
        .key("settings-back")
        .w_full()
        .h(34.)
        .radius(8.)
        .gap(9.)
        .role("button")
        .focusable(true)
        .label(m.title("返回工作台", "Back to chat"))
        .hover(if extra {
            p.hover
        } else {
            Color::WHITE.alpha(if p.dark { 0.045 } else { 0.48 })
        })
        .hover_motion(nav_tween, nav_tween)
        .center_y()
        .child(icon(&g::ARROW_LEFT, 15.).color(p.text));
    if short {
        back = back.center()
    } else {
        back = back.px(10.).child(label(
            m.title("返回工作台", "Back to chat"),
            REGULAR,
            p.text,
        ))
    }
    let mut list = col()
        .w_full()
        .key("settings-categories")
        .role("navigation")
        .label(m.title("设置分类", "Settings sections"));
    for &(key, zh, en, glyph) in SECTIONS {
        if !short
            && let Some(t) = match key {
                "general" => Some(m.title("设置", "Settings")),
                "agents" => Some(m.title("功能", "Features")),
                "remote" => Some(m.title("系统", "System")),
                _ => None,
            }
        {
            list = list.child(
                label(t, settings_font(12., 500.).lh(16.), p.muted)
                    .key(format!("group-{key}"))
                    .motion(Spring::NONE)
                    .ml(12.)
                    .mt(if key == "general" { 18. } else { 14.5 })
                    .mb(7.),
            )
        }
        let active = m.page == key;
        let name = m.title(zh, en);
        let mut b = row()
            .key(format!("settings-{key}"))
            .motion(Spring::NONE)
            .w_full()
            .h(34.)
            .gap(9.)
            .radius(10.)
            .role("button")
            .label(name.to_owned())
            .focusable(true)
            .help(name.to_owned())
            .hover_group()
            .hover_motion(nav_tween, nav_tween)
            .group_motion(nav_tween, nav_tween)
            .center_y();
        if active {
            b = b.current(rune::Current::Page).child(
                el().key("active-surface")
                    .inert()
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(10.)
                    .fill(if extra {
                        p.row_active
                    } else {
                        Color::WHITE.alpha(if p.dark { 0.09 } else { 0.86 })
                    })
                    .border(
                        1.,
                        if p.dark {
                            Color::WHITE.alpha(0.13)
                        } else {
                            Color::srgb(0x0f172a).alpha(0.06)
                        },
                    )
                    .box_shadow(Shadow {
                        y: 1.,
                        inset: true,
                        color: Color::WHITE.alpha(if p.dark { 0.14 } else { 0.95 }),
                        ..Default::default()
                    })
                    .box_shadow(shadow(p, 2., 10., 0.06, 0.))
                    .matched("settings-nav-active")
                    .matched_in_place()
                    .matched_motion(ui_curve(0.18)),
            )
        } else {
            b = b.hover(if extra {
                p.hover
            } else {
                Color::WHITE.alpha(if p.dark { 0.045 } else { 0.48 })
            })
        }
        let ink = if active {
            p.text
        } else {
            if extra {
                p.faint
            } else {
                Color::srgb(if p.dark { 0xa1a1aa } else { 0x52525b })
            }
        };
        b = b.child(
            icon(glyph, 15.)
                .color(ink)
                .group_color(p.text)
                .key(format!("settings-icon-{key}"))
                .motion(Spring::NONE),
        );
        if short {
            b = b.center()
        } else {
            b = b.px(12.).child(
                label(
                    name,
                    if active {
                        settings_font(14., 550.).lh(20.)
                    } else {
                        REGULAR
                    },
                    ink,
                )
                .group_color(p.text)
                .key(format!("settings-label-{key}"))
                .motion(Spring::NONE),
            )
        }
        // space-y-1 on the original 14px root. Keep the half point between rows.
        list = list.child(b.mb(3.5).on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if key != s.settings.page {
                open(s, key);
                tx.animated()
            }
        }))
    }
    col()
        .key("settings-rail")
        .w(width)
        .h_full()
        .px(12.)
        .pt(16.)
        .pb(20.)
        .child(back.mb(4.).on_press(|s: &mut Desktop, _: &mut Tx| close(s)))
        .child(scroller("settings-nav-scroll").build::<Desktop>(
            p,
            col().w_full().grow(1.).min_h(0.).shrink(),
            list,
        ))
}
fn settings_palette(m: &State, p: &Pal) -> (Pal, bool) {
    let mut ink = *p;
    let extra = m.palette_override().is_some();
    if !extra {
        ink.info = Color::srgb(if p.dark { 0x3b82f6 } else { 0x2563eb });
        ink.interactive = ink.info;
        ink.success = Color::srgb(if p.dark { 0x10b981 } else { 0x0c9d6c });
        ink.warning = Color::srgb(if p.dark { 0xf59e0b } else { 0xc77400 });
        ink.danger = Color::srgb(if p.dark { 0xfb6b8b } else { 0xdc2f55 });
        ink.border_muted = p.text.alpha(0.07);
        if p.dark && m.page == "notifications" {
            ink.layer1 = Color::srgb(0x181a21)
        }
    }
    (ink, extra)
}

fn render_inner(
    s: &Desktop,
    p: &Pal,
    width: f32,
    window_w: f32,
    avail_h: f32,
    top: f32,
    bottom: f32,
    narrow_toggle: bool,
) -> El {
    let m = &s.settings;
    let small_title = m.page == "notifications";
    let tools = matches!(m.page, "agents" | "skills" | "mcp");
    let show_hub_tabs = m.embedded && matches!(m.page, "skills" | "mcp" | "plugins");
    let hub_reserve = if show_hub_tabs { 46. } else { 0. }
        + if narrow_toggle && !show_hub_tabs { 38. } else { 0. };

    let mut inner = col()
        .key(format!("settings-body-{}", m.page))
        .on_layout(|s: &mut Desktop, [_, _, width, _]| {
            let m = &mut s.settings;
            if m.page == "usage" && width >= 960. {
                m.logs.drawer = false;
            }
            if matches!(m.page, "skills" | "mcp") && width >= 860. && m.library.modal == "drawer" {
                m.library.modal = "";
            }
        })
        .motion(Spring::NONE)
        .w(width)
        .min_w(0.)
        .gap(match m.page {
            "notifications" => 10.,
            "remote" => 14.,
            _ => 16.,
        });
    // Full-height settings workbenches pin the toolbar and let the panes scroll.
    // At extremely small sizes keep the outer scroll fallback so every control stays reachable.
    if tools || matches!(m.page, "accounts" | "assistant") {
        let min = match m.page {
            "accounts" if width.min(1216.) <= 720. => 568.,
            "accounts" => 410.,
            "assistant" => 300.,
            "agents" if width <= 860. => 618.,
            "skills" | "mcp" if m.tab == "matrix" => 336.,
            "skills" | "mcp" if width <= 640. => 692.,
            "skills" | "mcp" if width <= 820. => 545.,
            _ => 395.,
        };
        inner = inner.h((avail_h - top - bottom - hub_reserve).max(min));
    }
    if !s.reduce_motion {
        inner = inner.sequence(Sequence::new(ARRIVE).release())
    }
    if show_hub_tabs {
        let mut bar = row()
            .key("embedded-hub-bar")
            .w_full()
            .center_y()
            .gap(10.);
        if narrow_toggle {
            bar = bar.child(button(
                p,
                "embedded-open-sidebar",
                "展开侧栏",
                &g::PANEL_LEFT_OPEN,
                false,
                |s, tx| {
                    s.narrow_sidebar = true;
                    tx.animated();
                },
            ));
        }
        let mut seg = row()
            .key("embedded-hub-tabs")
            .role("tablist")
            .label(m.title("技能与连接器分类", "Skills & Connectors"))
            .padding(3.)
            .radius(10.)
            .gap(2.)
            .fill(if p.dark {
                Color::WHITE.alpha(0.05)
            } else {
                Color::srgb(0x0f172a).alpha(0.045)
            })
            .border(1., p.border_muted);
        for (key, zh, en, glyph) in [
            ("skills", "Skills 技能", "Skills", &g::LAYERS),
            ("mcp", "MCP 服务", "MCP", &g::SERVER),
            ("plugins", "插件", "Plugins", &g::PUZZLE),
        ] {
            let active = m.page == key;
            let text_col = if active { p.text } else { p.muted };
            let mut tab = row()
                .key(format!("embedded-tab-{key}"))
                .role("tab")
                .label(m.title(zh, en))
                .focusable(true)
                .h(28.)
                .px(12.)
                .gap(6.)
                .radius(7.)
                .center_y()
                .hover(if active { Color::TRANSPARENT } else { p.hover });
            if active {
                tab = tab
                    .fill(if p.dark {
                        Color::WHITE.alpha(0.10)
                    } else {
                        Color::WHITE
                    })
                    .border(
                        1.,
                        if p.dark {
                            Color::WHITE.alpha(0.12)
                        } else {
                            Color::srgb(0x0f172a).alpha(0.07)
                        },
                    )
                    .box_shadow(shadow(p, 1., 4., 0.06, 0.22));
            }
            tab = tab
                .child(icon(glyph, 13.).color(if active { p.info } else { p.icon_muted }))
                .child(label(
                    m.title(zh, en),
                    settings_font(12.5, if active { 600. } else { 500. }).lh(17.),
                    text_col,
                ))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    if s.settings.page != key {
                        open_embedded(s, key);
                        tx.animated();
                    }
                });
            seg = seg.child(tab);
        }
        bar = bar.child(seg).child(space());
        inner = inner.child(bar);
    } else if narrow_toggle {
        inner = inner.child(
            row().w_full().center_y().child(button(
                p,
                "embedded-open-sidebar",
                "展开侧栏",
                &g::PANEL_LEFT_OPEN,
                false,
                |s, tx| {
                    s.narrow_sidebar = true;
                    tx.animated();
                },
            )),
        );
    }
    if let Some((_, zh, en, _)) = SECTIONS.iter().find(|x| x.0 == m.page) {
        let title = m.title(zh, en).to_string();
        let font = match m.page {
            "agents" => settings_font(22., 650.).lh(27.5),
            "remote" => settings_font(20., 650.).lh(30.),
            _ if small_title => REGULAR,
            _ => settings_font(22., 600.).lh(30.8),
        };
        let flat = small_title || m.page == "remote" || tools;
        let mut heading = row()
            .key(format!("heading-{}", m.page))
            .motion(Spring::NONE)
            .w_full()
            .center_y()
            .gap(8.)
            .mt(if flat { 0. } else { 2. })
            .mb(if flat { 0. } else { 8. })
            .px(if m.page == "notifications" { 8. } else { 0. })
            .child(label(
                &title,
                font,
                if small_title { p.muted } else { p.text },
            ));
        if m.page == "agents" {
            heading = harness::heading(m, p, &title)
        }
        if !matches!(m.page, "agents" | "remote" | "accounts" | "usage")
            && m.busy
            && m.data.is_null()
        {
            heading =
                heading
                    .child(space())
                    .child(label(m.title("读取中…", "Loading…"), SMALL, p.faint))
        } else if !m.info.is_empty() && m.page != "agents" {
            heading = heading
                .child(space())
                .child(label(&m.info, SMALL, p.success))
        }
        if !matches!(m.page, "teams" | "skills" | "mcp" | "plugins") {
            inner = inner.child(heading);
        }
    }
    if !m.error.is_empty()
        && !(m.page == "usage" && m.tab != "logs")
        && !(matches!(m.page, "accounts" | "assistant" | "remote") && !m.data.is_null())
        && !(m.page == "plugins" && !m.confirm.is_empty())
        && !matches!(m.library.modal, "import" | "editor" | "delete" | "sync")
        && m.team.modal.is_empty()
        && !(m.page == "agents" && m.tab == "agent")
    {
        inner = inner.child(
            row()
                .w_full()
                .gap(12.)
                .center_y()
                .child(
                    text(m.error.clone())
                        .font(NAV)
                        .color(p.danger)
                        .shrink()
                        .grow(1.),
                )
                .child(btn(
                    p,
                    "retry",
                    "刷新",
                    Some(&g::REFRESH_CW),
                    false,
                    |s, _| {
                        request(
                            s,
                            if s.settings.page == "usage" && s.settings.tab == "logs" {
                                "logs"
                            } else {
                                "list"
                            },
                            Value::Null,
                        )
                    },
                )),
        )
    }
    if m.data.is_null() && m.busy && matches!(m.page, "remote" | "accounts") {
        let msg = if m.page == "remote" {
            m.title("正在读取连接状态", "Loading connection status")
        } else {
            m.title("读取连接…", "Loading connections…")
        };
        inner = inner.child(
            row()
                .key("settings-loading")
                .role("status")
                .gap(9.)
                .center_y()
                .py(18.)
                .child(
                    icon(&g::LOADER_CIRCLE, 20.)
                        .color(p.muted)
                        .looping(rune::LoopSpec::rotation(0.9)),
                )
                .child(label(msg, SMALL, p.muted)),
        );
    }
    if !m.data.is_null()
        || matches!(
            m.page,
            "general" | "appearance" | "notifications" | "plugins" | "skills" | "mcp" | "usage"
        )
    {
        inner = inner.child(
            match m.page {
                "general" => preferences::general(s, p, width),
                "appearance" => preferences::appearance(s, p, width),
                "notifications" => preferences::notifications(s, p, window_w),
                "agents" => harness::view(s, p, width),
                "assistant" => connections::assistant(m, p, width),
                "accounts" => connections::accounts(s, p, width),
                "usage" if m.tab == "logs" => request_logs::view(m, p, width, avail_h + 48.),
                "usage" => usage_summary::view(m, p, width),
                "plugins" => plugins::view(s, p, width),
                "teams" => teams::view(s, p, width),
                "remote" => remote::view(s, p, width),
                _ => management::view(s, p, width),
            }
            .key(format!("pref-content-{}", m.page)),
        );
    }
    inner
}

pub(super) fn embedded_view(s: &Desktop, p: &Pal, pane_w: f32, pane_h: f32, narrow: bool) -> El {
    let m = &s.settings;
    let (ink, extra) = settings_palette(m, p);
    let p = &ink;
    let tools = matches!(m.page, "agents" | "skills" | "mcp");
    let (mut pad, mut right, top, bottom) = if tools {
        (24., 26., 20., 20.)
    } else {
        (22., 24., 20., 28.)
    };
    if pane_w <= 560. {
        pad = 12.;
        right = 12.;
    }
    let max = match m.page {
        "agents" | "skills" | "mcp" => 1480.,
        "plugins" => 1160.,
        _ => 1280.,
    };
    let width = (pane_w - pad - right - 6.).max(100.).min(max);
    let inner = render_inner(s, p, width, pane_w, pane_h, top, bottom, narrow);
    let content = row()
        .w_full()
        .pt(top)
        .pb(bottom)
        .pl(pad)
        .pr(right)
        .child(space())
        .child(inner)
        .child(space());
    col()
        .key(format!("embedded-stage-{}", m.page))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .fill(if tools && p.dark && !extra {
            Color::srgb(0x0e1016)
        } else {
            Color::TRANSPARENT
        })
        .child(
            scroller(format!("embedded-scroll-{}", m.page))
                .bar(opencode_ui::scroller::Bar::MenuScroll)
                .build::<Desktop>(p, col().w_full().grow(1.).min_h(0.).shrink(), content),
        )
}

pub(super) fn embedded_overlays(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let (ink, _) = settings_palette(m, p);
    let p = &ink;
    let mut out = Vec::new();
    if m.page == "agents" && m.tab == "agent" {
        out.extend(harness::overlay(s, p, (w, h)));
    }
    if m.page == "plugins" && !m.confirm.is_empty() {
        out.extend(plugins::overlay(s, p, (w, h)));
    }
    if matches!(m.page, "skills" | "mcp") {
        out.extend(management::overlay(s, p, (w, h)));
    }
    if let Some(menu_state) = &m.menu {
        out.extend(menu(s, p, (w, h), menu_state));
    }
    out.extend(toasts::view(m, p, w));
    out
}

pub(super) fn view(s: &Desktop, p: &Pal, (w, h): (f32, f32), shell: El) -> El {
    let m = &s.settings;
    let (ink, extra) = settings_palette(m, p);
    let p = &ink;
    let rail_w = rail_width(w);
    let stable = matches!(m.page, "general" | "appearance" | "assistant" | "usage");
    let tools = matches!(m.page, "agents" | "skills" | "mcp");
    let (mut pad, mut right, top, bottom) = if tools {
        (28., 32., 24., 24.)
    } else {
        (
            if w <= 1100. { 24. } else { 20. },
            24.,
            22.,
            match m.page {
                "accounts" => 24.,
                "assistant" => 16.,
                _ => 40.,
            },
        )
    };
    if w <= 560. {
        pad = 12.;
        right = 12.
    }
    if stable {
        right += 10.
    }
    let max = match m.page {
        "accounts" => 1380.,
        "general" | "appearance" | "assistant" | "usage" => 1280.,
        "teams" | "plugins" => 1160.,
        "agents" | "skills" | "mcp" => 1480.,
        "remote" => 1120.,
        _ => 960.,
    };
    let width = (w - rail_w - pad - right - 10.).max(100.).min(max);
    let inner = render_inner(s, p, width, w, h - 48., top, bottom, false);
    let content = row()
        .w_full()
        .pt(top)
        .pb(bottom)
        .pl(pad)
        .pr(right)
        .child(space())
        .child(inner)
        .child(space());
    let stage = col()
        .key("settings-stage")
        .motion(Spring::NONE)
        .box_shadow(if p.dark {
            Shadow {
                y: 1.,
                inset: true,
                color: Color::WHITE.alpha(0.10),
                ..Default::default()
            }
        } else {
            Shadow {
                spread: 1.,
                color: Color::srgb(0x0f172a).alpha(0.06),
                ..Default::default()
            }
        })
        .box_shadow(if p.dark {
            shadow(p, 16., 48., 0., 0.48)
        } else {
            shadow(p, 12., 36., 0.07, 0.)
        })
        .mt(8.)
        .h((h - 46.).max(100.))
        .min_w(0.)
        .grow(1.)
        .shrink()
        .radius(16.)
        .clip_soft(0.)
        .fill(if tools && p.dark && !extra {
            Color::srgb(0x0e1016)
        } else {
            p.bg_base
        })
        .border(
            1.,
            if extra {
                p.border_muted
            } else if p.dark {
                Color::WHITE.alpha(0.09)
            } else {
                Color::WHITE.alpha(0.9)
            },
        )
        .border_layout()
        .child(
            scroller(format!("settings-scroll-{}", m.page))
                .bar(opencode_ui::scroller::Bar::MenuScroll)
                .build::<Desktop>(p, col().w_full().grow(1.).min_h(0.).shrink(), content),
        );
    let mut page = shell.child(
        row()
            .key("settings-layout")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .pb(8.)
            .pr(8.)
            .child(rail(m, p, rail_w))
            .child(stage),
    );
    if m.logs.drawer && width < 960. && m.tab == "logs" {
        page = page.children(request_logs::drawer(m, p, w, h, s.reduce_motion))
    }
    if m.page == "agents" && m.tab == "agent" {
        page = page.children(harness::overlay(s, p, (w, h)))
    }
    if !m.account.modal.is_empty() {
        page = page.children(connections::overlay(s, p, (w, h)))
    }
    if m.page == "plugins" && !m.confirm.is_empty() {
        page = page.children(plugins::overlay(s, p, (w, h)))
    }
    if matches!(m.page, "skills" | "mcp") {
        page = page.children(management::overlay(s, p, (w, h)))
    }
    if !m.team.modal.is_empty() {
        page = page.children(teams::overlay(s, p, (w, h)))
    }
    if !m.remote.modal.is_empty() {
        page = page.children(remote::overlay(s, p, (w, h)))
    }
    if let Some(menu_state) = &m.menu {
        page = page.children(menu(s, p, (w, h), menu_state))
    }
    page.children(toasts::view(m, p, w))
}

fn labeled(p: &Pal, title: &str, control: El) -> El {
    col()
        .w_full()
        .gap(7.)
        .child(label(title, NAV, p.text))
        .child(control)
}
fn app_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        serde_json::from_str::<Value>(include_str!("../../../desktop/package.json"))
            .ok()
            .and_then(|v| v["version"].as_str().map(str::to_owned))
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
    })
}
fn time_now() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339()
}
fn multiline(m: &State, p: &Pal, key: &str, hint: &str) -> El {
    let empty = TextEdit::new("");
    let edit = m.fields.get(key).unwrap_or(&empty);
    let k = key.to_string();
    let input = opencode_ui::style::field(edit, NAV);
    let input = if m.page == "remote" && key == "relays" {
        input.on_input_change(remote::relay_edited)
    } else {
        input
    };
    col()
        .w_full()
        .min_h(92.)
        .padding(10.)
        .radius(8.)
        .fill(p.layer1)
        .border(1., if edit.focused { p.info } else { p.border })
        .child(
            input
                .key(format!("pref-field-{key}"))
                .spellcheck(false)
                .label(hint.to_owned())
                .color(p.text)
                .selection_style(p.field_selection)
                .w_full()
                .placeholder(hint.to_owned(), p.faint)
                .on_edit(move |s: &mut Desktop| {
                    s.settings
                        .fields
                        .entry(k.clone())
                        .or_insert_with(|| TextEdit::new(""))
                }),
        )
}

pub(crate) use preferences::{snippet_key, snippet_menu, snippets, tour};

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Desktop {
        let mut s = Desktop::from_initial(
            json!({"catalog":{"projects":[{"id":"p","name":"demo","sessions":[{"id":"one","title":"demo","projectId":"p"}]}]}}),
            true,
        );
        s.reduce_motion = true;
        s.draft.edit = TextEdit::new("保留这条草稿");
        s
    }
    #[test]
    fn settings_transitions_and_data() {
        rune::ensure_el_hooks();
        let size = (1250., 810.);
        let mut rt = App::new(AppSpec::new("test", size, fixture, ui::view))
            .headless_runtime(size, rune::Env::new(false, 1.));
        rt.frame(0.);
        rt.click("settings");
        assert!(rt.find("pref-language").is_some());
        assert!(rt.find("project-scroll").is_none());
        for w in [520., 760., 980., 1250.] {
            rt.set_viewport((w, 810.), 1.);
            rt.frame(1. / 60.);
            let elements = rt.elements();
            let rect = |key: &str| {
                elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap()
                    .rect
            };
            let [x, y, width, height] = rect("settings-stage");
            assert!(
                (x - rail_width(w)).abs() < 1.1
                    && (y - 38.).abs() < 1.1
                    && (x + width - w + 8.).abs() < 1.1
                    && height > 700.,
                "stage {w} {x} {y} {width} {height}"
            );
            for k in ["pref-language", "pref-tour", "pref-tasks", "pref-sessions"] {
                let [left, _, size, _] = rect(k);
                assert!(
                    left >= x && left + size <= w,
                    "{k} outside {w}: {left} {size}"
                );
            }
        }
        rt.click("pref-language");
        assert!(rt.find("pref-choice-1").is_some());
        rt.click("pref-choice-0");
        rt.click("settings-appearance");
        rt.click("pref-theme-dark");
        assert_eq!(rt.state.dark, Some(true));
        rt.click("pref-more-themes");
        assert!(rt.state.settings.more);
        rt.click("settings-notifications");
        assert!(rt.find("pref-field-snippet-2-title").is_some());
        rt.click("pref-add-snippet");
        assert_eq!(items(&rt.state.settings.prefs["promptSnippets"]).len(), 4);
        for &(page, _, _, _) in SECTIONS {
            if matches!(page, "general" | "appearance" | "notifications") {
                continue;
            }
            rt.click(&format!("settings-{page}"));
            assert_eq!(rt.state.settings.page, page);
            rt.update(move |s:&mut Desktop,_:&mut Tx|{
        s.settings.detections["cli"]=json!({"installed":true,"compatible":true});
        let n=s.settings.serial;
        let row=match page{
          "agents"=>json!({"id":"agent","providerId":"cli","displayName":"test"}),
          "accounts"|"assistant"=>json!({"id":"c","name":"API","kind":"api","enabled":true,"revision":2,"models":[{"id":"x","enabled":true}]}),
          "teams"=>json!({"id":"team","name":"team","members":[{"id":"mem","agentInstanceId":"a","roleId":"r","displayName":"agent","enabled":true}],"roles":[{"id":"r","name":"Reviewer","permissionPolicyId":"default"}]}),
          "skills"=>json!({"id":"skill","name":"skill","kind":"skill"}),
          "mcp"=>json!({"id":"mcp","name":"mcp","kind":"mcp","mcp":{"transport":"stdio"}}),
          _=>json!({"id":"one","name":"test","title":"test"})
        };
        assert!(!receive(s,n-1,json!({"error":"stale"})));
        assert!(receive(s,n,json!({"data":{"operation":"list","value":{"rows":[row],"agents":[{"id":"a","displayName":"agent"}],"providers":[{"providerId":"cli","name":"test"}],"settings":{"enabled":false,"relayMode":"lan"},"recovery":[{"projectRun":{"goal":"recover","id":"r"},"currentMainMemberId":"mem","enabledMemberIds":["mem","other"]}],"trend":[{"label":"13:00","total":10}],"rank":{"model":[{"name":"example","total":10}]}}}})));
    });
            rt.frame(1. / 60.);
            assert!(rt.find(&format!("settings-body-{page}")).is_some());
            if page == "agents" {
                rt.click("harness-cli");
                assert_eq!(rt.state.settings.tab, "agent");
                rt.click("pref-all-harness");
            }
            if matches!(page, "skills" | "mcp") {
                rt.click("pref-mode-matrix");
                assert_eq!(rt.state.settings.tab, "matrix");
                assert!(
                    rt.find(&format!(
                        "matrix-{}",
                        if page == "skills" { "skill" } else { "mcp" }
                    ))
                    .is_some()
                );
            }
            if page == "accounts" {
                rt.click("pref-editor-models");
                rt.click("pref-add-model");
                assert_eq!(items(&rt.state.settings.draft["models"]).len(), 2);
                rt.click("pref-model-edit-0");
                // In the original <=820 px connection-models container the form follows the list.
                rt.update(|_: &mut Desktop, tx: &mut Tx| tx.scroll_into_view("model-tab-pricing"));
                rt.frame(1. / 60.);
                rt.click("model-tab-pricing");
                assert!(rt.find("pref-field-model-0-cacheRead").is_some());
            }
            if page == "usage" {
                assert!(rt.find("bucket-0").is_some());
                assert!(rt.find("rank-entry-0").is_some());
            }
            if page == "teams" {
                rt.click("pref-edit-member-0");
                rt.click("pref-member-role");
                assert!(
                    rt.find("pref-field-member-mem-systemInstructions")
                        .is_some()
                );
                rt.click("pref-close-dialog");
                assert!(rt.state.settings.team.modal.is_empty());
            }
        }
        rt.click("settings-back");
        assert!(!rt.state.settings.visible());
        assert_eq!(rt.state.draft.edit.text, "保留这条草稿");
        assert_eq!(rt.state.session, "one");
        assert_eq!(
            [520., 760., 980., 1300.].map(rail_width),
            [60., 180., 188., 212.]
        );
    }

    #[test]
    fn bundled_noto_sans_sc_loads_and_registers_family() {
        let families = rune::text::add_static_font(NOTO_SC);
        assert!(
            families.iter().any(|f| f == "Noto Sans SC"),
            "expected Noto Sans SC in registered families, got {families:?}"
        );
    }
}
