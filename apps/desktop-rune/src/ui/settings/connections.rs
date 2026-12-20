use super::primitives::*;
use super::*;
mod catalog;
mod imports;
mod login;
const SUB: TextStyle = settings_font(11.5, 450.).lh(17.);
const COPY: TextStyle = settings_font(12.5, 500.).lh(18.);
const EMPH: TextStyle = settings_font(13.5, 550.).lh(19.);
const PROTOCOLS: [(&str, &str); 3] = [
    ("responses", "OpenAI Responses"),
    ("chat", "OpenAI Chat Completions"),
    ("anthropic", "Anthropic Messages"),
];
const DEFAULT_EFFORTS: &str = "low, medium, high, xhigh, max";
// Reuse discovery results across settings routes, always scoped to one revision.
// Only the previous quota windows survive a restart, never credentials or model drafts.
#[derive(Default)]
pub(super) struct AccountCache {
    catalogs: HashMap<String, (f64, Value)>,
    pub(super) quota: HashMap<String, (f64, &'static str)>,
    pub(super) live_quota: HashMap<String, Value>,
    pub(super) last_quota: Value,
}
impl AccountCache {
    pub(super) fn restore(&mut self, dir: &std::path::Path) {
        if let Ok(bytes) = std::fs::read(dir.join("rune-account-quota.json"))
            && let Ok(Value::Object(map)) = serde_json::from_slice(&bytes)
        {
            self.last_quota = Value::Object(map)
        }
    }
    fn invalidate(&mut self, key: &str) {
        self.catalogs.remove(key);
        self.quota.remove(key);
        self.live_quota.remove(key);
    }
    fn catalog(&self, key: &str) -> &Value {
        self.catalogs
            .get(key)
            .map(|(_, v)| v)
            .unwrap_or(&Value::Null)
    }
    fn quota_status(&self, key: &str) -> &str {
        self.quota
            .get(key)
            .map(|(_, v)| *v)
            .unwrap_or("unavailable")
    }
    fn record_quota(
        &mut self,
        key: String,
        now: f64,
        failed: bool,
        value: Value,
        unpinned: bool,
        dir: Option<&std::path::Path>,
    ) {
        let windows = items(&value["windows"]);
        let counts = items(&value["counts"]);
        let status = if failed {
            "failed"
        } else if windows.is_empty() && counts.is_empty() {
            "unavailable"
        } else {
            "ready"
        };
        self.quota.insert(
            key.clone(),
            (if failed { now + 60. } else { now + 300. }, status),
        );
        if !failed {
            self.live_quota.insert(key.clone(), value.clone());
        } else if unpinned {
            self.live_quota.remove(&key);
        }
        if unpinned {
            if let Some(map) = self.last_quota.as_object_mut() {
                map.remove(&key);
            }
            return;
        }
        if status != "ready" {
            return;
        }
        let snapshot = windows
            .iter()
            .map(|v| {
                json!({
                    "id":v["id"], "label":v["label"], "usedPercent":v["usedPercent"],
                    "windowMinutes":v["windowMinutes"], "resetsAt":v["resetsAt"]
                })
            })
            .collect::<Vec<_>>();
        let count_snapshot = counts
            .iter()
            .map(|v| {
                json!({
                    "id":v["id"], "label":v["label"], "remainingQuota":v["remainingQuota"],
                    "windowMinutes":v["windowMinutes"], "resetsAt":v["resetsAt"]
                })
            })
            .collect::<Vec<_>>();
        self.last_quota[&key] = json!({"windows":snapshot,"counts":count_snapshot});
        if let Some(dir) = dir {
            let _ = std::fs::write(
                dir.join("rune-account-quota.json"),
                self.last_quota.to_string(),
            );
        }
    }
}
#[derive(Default)]
pub(super) struct Accounts {
    dirty: bool,
    remove_key: bool,
    catalog: catalog::Editor,
    pending: Value,
    stage: String,
    sign_in: login::SignIn,
    existing: String,
    profiles: Vec<Value>,
    selection: HashSet<String>,
    expanded: HashSet<String>,
    next_tick: f64,
    copied: f64,
    draining: bool,
    latest: HashMap<String, u64>,
    pub modal: String,
}
#[cfg(test)]
#[test]
fn settings_account_reads_respect_edits_and_revision() {
    let mut s = Desktop::from_initial(json!({"catalog":{"projects":[]}}), true);
    let m = &mut s.settings;
    m.page = "accounts";
    m.tab = "login".into();
    let configured =
        json!([{"id":"original","displayName":"Custom","enabled":false,"pricing":{"input":3}}]);
    m.data = json!({"rows":[{"kind":"login","enabled":true,"id":"a","revision":2,"models":configured},{"kind":"login","enabled":true,"id":"b","revision":1}]});
    load_selection(m);
    assert!(!needs_discovery(m));
    let reply = json!({"data":{"value":{"models":[{"id":"new"}]}}});
    m.account.latest.insert("a:2:accountModels".into(), 3);
    assert!(read_reply(
        &mut s,
        3,
        "accountModels",
        "a",
        2,
        reply.clone()
    ));
    assert_eq!(s.settings.draft["models"], configured);
    s.settings
        .account
        .latest
        .insert("a:2:manualModels".into(), 4);
    go(&mut s, "b");
    assert!(needs_discovery(&s.settings));
    go(&mut s, "a");
    assert!(!read_reply(
        &mut s,
        4,
        "manualModels",
        "a",
        2,
        reply.clone()
    ));
    s.settings
        .account
        .latest
        .insert("a:2:manualModels".into(), 5);
    assert!(read_reply(&mut s, 5, "manualModels", "a", 2, reply.clone()));
    assert_eq!(s.settings.draft["models"][0], configured[0]);
    assert_eq!(s.settings.draft["models"][1]["id"], "new");
    assert!(s.settings.account.dirty);
    reload(&mut s);
    go(&mut s, "b");
    s.settings
        .account
        .latest
        .insert("b:1:accountModels".into(), 6);
    s.settings.account.dirty = true;
    assert!(read_reply(&mut s, 6, "accountModels", "b", 1, reply));
    assert!(s.settings.draft["models"].is_null());
    let cache = &mut s.settings.account_cache;
    assert!(cache.catalog("b:2").is_null());
    assert_eq!(cache.catalog("b:1")["models"][0]["id"], "new");
    cache.record_quota(
        "b:1".into(),
        0.,
        false,
        json!({"windows":[{"usedPercent":12}]}),
        false,
        None,
    );
    cache.record_quota("b:1".into(), 121., true, Value::Null, false, None);
    assert_eq!(cache.last_quota["b:1"]["windows"][0]["usedPercent"], 12);
    assert_eq!(cache.quota_status("b:1"), "failed");
}
fn saved(m: &State) -> Option<&Value> {
    items(&m.data["rows"])
        .iter()
        .find(|v| v["id"] == m.selected)
}
fn live(v: &Value) -> bool {
    v["enabled"] != false
}
fn desc(v: &Value) -> &str {
    if v["kind"] == "login" {
        provider_name(str_at(v, "harness"))
    } else {
        PROTOCOLS
            .iter()
            .find(|p| v["protocol"] == p.0)
            .map(|p| p.1)
            .unwrap_or("API")
    }
}
fn enabled_models(v: &Value) -> usize {
    items(&v["models"]).iter().filter(|v| live(v)).count()
}
fn selected_row(m: &State) -> Option<Value> {
    items(&m.data["rows"])
        .iter()
        .find(|v| v["id"] == m.selected)
        .or_else(|| items(&m.data["rows"]).iter().find(|v| v["kind"] == m.tab))
        .cloned()
}
fn edit(m: &mut State, draft: Value) {
    m.login = None;
    if m.selected != str_at(&draft, "id") || m.draft["revision"] != draft["revision"] {
        m.account.sign_in = Default::default();
    }
    m.account.dirty = false;
    m.account.remove_key = false;
    m.account.catalog = Default::default();
    m.account.existing.clear();
    m.account.modal.clear();
    m.account.expanded.clear();
    m.tab = str_at(&draft, "kind").to_owned();
    if m.detail.is_empty() {
        m.detail = "connection".into()
    }
    m.show_secret = false;
    m.confirm.clear();
    m.error.clear();
    m.fields.retain(|k, _| k == "search");
    m.selected = str_at(&draft, "id").into();
    for k in ["name", "baseUrl", "loginProfileDirectory"] {
        m.put(k, str_at(&draft, k))
    }
    m.draft = draft;
    m.put("diag-query", "");
    m.diag = Default::default();
    model_fields(m)
}
pub(super) fn changed(s: &mut Desktop, key: &str) {
    let m = &mut s.settings;
    if key == "apiKey" {
        m.account.remove_key = false
    }
    m.account.dirty = true;
}
pub(super) fn input_key(key: &str) -> bool {
    matches!(key, "apiKey" | "name" | "baseUrl") || key.starts_with("model-")
}
fn load_selection(m: &mut State) {
    m.account
        .latest
        .retain(|key, _| !key.ends_with(":manualModels"));
    if m.tab.is_empty() {
        m.tab = "api".into()
    }
    if let Some(v) = selected_row(m) {
        edit(m, v)
    } else {
        m.account.dirty = false;
        m.login = None;
        m.draft = Value::Null;
        m.selected.clear();
        m.fields.retain(|k, _| k == "search");
        m.detail = "connection".into();
        m.confirm.clear();
        m.account.modal.clear();
    }
}
fn fetching(m: &State) -> bool {
    !m.account.dirty
        && ["accountModels", "manualModels"].iter().any(|op| {
            m.account
                .latest
                .contains_key(&format!("{}:{}:{op}", m.selected, m.draft["revision"]))
        })
}
fn needs_discovery(m: &State) -> bool {
    m.tab == "login"
        && !m.account.dirty
        && live(&m.draft)
        && saved(m).is_some_and(|v| items(&v["models"]).is_empty())
}
fn apply_discovery(m: &mut State, key: &str) {
    if !needs_discovery(m) {
        return;
    }
    let catalog = m.account_cache.catalog(key);
    let rows = &catalog["models"];
    if let Some(warning) = catalog["warning"].as_str().filter(|w| !w.is_empty()) {
        m.error = warning.to_string()
    }
    if !items(rows).is_empty() {
        m.draft["models"] = discover(rows, false);
        model_fields(m);
    }
}
pub(super) fn request_read(s: &mut Desktop, op: &'static str) {
    if s.headless {
        return;
    }
    let m = &mut s.settings;
    let id = m.selected.clone();
    let rev = m.draft["revision"].as_u64().unwrap_or_default();
    let key = format!("{id}:{rev}:{op}");
    if m.account.latest.contains_key(&key) {
        return;
    }
    let serial = s.counter + 1;
    m.account.latest.insert(key, serial);
    s.command(Action::SettingsRead(serial,op,id.clone(),rev),"settings",json!({"page":"accounts","operation":op,"sessionId":null,"payload":{"connectionId":id,"revision":rev,"includeUsage":op=="accountDetail"}}))
}
pub(super) fn details(s: &mut Desktop) {
    let m = &mut s.settings;
    if s.headless || m.page != "accounts" || m.tab != "login" || saved(m).is_none() {
        return;
    }
    let provider = str_at(&m.draft, "harness").to_string();
    let supported = crate::account_login::PROVIDERS.contains(&provider.as_str());
    let check_login = supported && !str_at(&m.draft, "loginProfileDirectory").is_empty();
    let quota = live(&m.draft) && supported;
    let key = format!("{}:{}", m.selected, m.draft["revision"]);
    let mut discover = needs_discovery(m);
    if discover
        && m.account_cache
            .catalogs
            .get(&key)
            .is_some_and(|(until, _)| *until > s.clock)
    {
        apply_discovery(m, &key);
        discover = false;
    }
    let fetch = quota
        && m.account_cache
            .quota
            .get(&key)
            .is_none_or(|(until, _)| *until <= s.clock);
    request_read(s, "accountDetail");
    if discover {
        request_read(s, "accountModels")
    }
    if fetch {
        request_read(s, "accountQuota")
    }
    if check_login {
        super::harness::detect(s, &provider, false)
    }
}
pub(crate) fn read_reply(
    s: &mut Desktop,
    serial: u64,
    op: &str,
    id: &str,
    rev: u64,
    mut reply: Value,
) -> bool {
    let m = &mut s.settings;
    let request = format!("{id}:{rev}:{op}");
    if m.page != "accounts" || m.account.latest.get(&request) != Some(&serial) {
        return false;
    }
    m.account.latest.remove(&request);
    let selected = m.selected == id && m.draft["revision"] == rev;
    let failed = !str_at(&reply, "error").is_empty();
    let mut value = reply["data"]["value"].take();
    let key = format!("{id}:{rev}");
    match op {
        "accountModels" | "manualModels" => {
            if failed {
                if selected && !m.account.dirty {
                    m.error = str_at(&reply, "error").into();
                }
                return selected;
            }
            if op == "manualModels" {
                if selected && !m.account.dirty {
                    models(m, value);
                }
            } else {
                m.account_cache
                    .catalogs
                    .insert(key.clone(), (s.clock + 300., value));
                if selected {
                    apply_discovery(m, &key)
                }
            }
        }
        "accountQuota" => {
            let unpinned = items(&m.data["rows"])
                .iter()
                .find(|v| v["id"] == id)
                .is_some_and(|v| v["harness"] == "antigravity");
            m.account_cache.record_quota(
                key,
                s.clock,
                failed,
                value,
                unpinned,
                s.preferences_dir.as_deref(),
            );
        }
        "accountDetail" if !failed && value["id"] == id && value["revision"] == rev => {
            if let Some(row) = m.data["rows"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .find(|v| v["id"] == id && v["revision"] == rev)
            {
                let verified = str_at(&value["accountMeta"], "lastVerifiedAt");
                let refresh = selected
                    && !verified.is_empty()
                    && verified != str_at(&row["accountMeta"], "lastVerifiedAt")
                    && live(row)
                    && crate::account_login::PROVIDERS.contains(&str_at(row, "harness"));
                row["accountMeta"] = value["accountMeta"].take();
                if refresh {
                    m.account_cache.quota.remove(&key);
                    request_read(s, "accountQuota")
                }
            }
        }
        _ => return false,
    }
    selected
}
fn discover(rows: &Value, defaults: bool) -> Value {
    Value::Array(items(rows).iter().map(|row|{
        let mut v=json!({"id":row["id"],"displayName":first(row,&["displayName","name","id"]),"enabled":live(row)});
        for k in ["inputModalities","contextWindow","reasoningEfforts","defaultReasoningEffort","pricing"]{if !row[k].is_null(){v[k]=row[k].clone()}}
        if defaults&&!v["reasoningEfforts"].is_array(){v["reasoningEfforts"]=json!(["low","medium","high","xhigh","max"]);v["defaultReasoningEffort"]=json!("low")}
        v
    }).collect())
}
fn go(s: &mut Desktop, key: &str) {
    let m = &mut s.settings;
    if m.busy || key == m.selected || key == m.tab {
        return;
    }
    if m.account.dirty {
        m.account.modal = "discard".into();
        m.confirm = key.to_owned();
        return;
    }
    m.error.clear();
    m.info.clear();
    m.login = None;
    m.account.sign_in = Default::default();
    match key {
        "api" | "login" => {
            m.tab = key.into();
            m.put("search", "");
            m.selected.clear();
            load_selection(m)
        }
        "new" if m.tab == "login" => {
            load_selection(m);
            login::open_chooser(s);
            return;
        }
        "new" => {
            m.detail = "connection".into();
            edit(m, fresh("api"))
        }
        _ => {
            m.selected = key.into();
            load_selection(m)
        }
    }
    details(s)
}
fn reload(s: &mut Desktop) {
    let m = &mut s.settings;
    m.account.dirty = false;
    m.error.clear();
    load_selection(m);
    details(s)
}
fn browse(m: &mut State, name: &str) {
    m.detail = name.to_owned();
    m.menu = None
}
fn tabs_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.busy {
        return false;
    }
    let k = match ev.key {
        Key::Home => "connection",
        Key::End => "models",
        Key::Left | Key::Right => {
            if s.settings.detail == "models" {
                "connection"
            } else {
                "models"
            }
        }
        _ => return false,
    };
    browse(&mut s.settings, k);
    tx.focus(format!("pref-editor-{k}"), false);
    true
}
pub(super) fn cancel_modal(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.account.stage == "saving" && m.busy || m.account.draining {
        return;
    }
    if m.account.modal == "import" && m.busy {
        m.serial += 1;
        m.busy = false
    }
    if m.account.modal == "add" {
        m.login = None;
        m.account.stage.clear();
        m.account.pending = Value::Null
    }
    if m.account.modal == "import" {
        m.data["imports"] = Value::Null;
        m.account.selection.clear();
        m.account.expanded.clear()
    }
    m.account.modal.clear();
    m.confirm.clear();
    m.error.clear();
}
pub(super) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    match m.account.modal.as_str() {
        "discard" => confirm(
            s,
            p,
            size,
            "discard",
            t("放弃未保存的修改？", "Discard unsaved changes?"),
            t(
                "当前连接和模型的修改尚未保存。",
                "Connection and model changes have not been saved.",
            ),
            t("继续编辑", "Keep editing"),
            t("放弃修改", "Discard"),
            cancel_modal,
            |s, _| {
                let k = std::mem::take(&mut s.settings.confirm);
                s.settings.account.dirty = false;
                s.settings.account.modal.clear();
                go(s, &k)
            },
        ),
        "delete" => confirm(
            s,
            p,
            size,
            "delete",
            t("删除连接？", "Delete connection?"),
            t(
                "历史会话会保留。继续使用这些会话时，请重新选择账号或 API 连接。",
                "Chat history is kept. Choose another account or API connection before continuing those chats.",
            ),
            t("取消", "Cancel"),
            t("删除", "Delete"),
            cancel_modal,
            |s, _| {
                let id = s.settings.selected.clone();
                request(s, "delete", json!({"connectionId":id}))
            },
        ),
        "endpoint" => confirm(
            s,
            p,
            size,
            "endpoint",
            t("确认更改服务地址？", "Change the endpoint?"),
            t(
                "此连接已保存凭据。确认后将在新地址使用原密钥。",
                "The saved credential will be used at the new endpoint.",
            ),
            t("取消", "Cancel"),
            t("确认保存", "Save"),
            cancel_modal,
            |s, _| {
                s.settings.account.modal.clear();
                submit(s)
            },
        ),
        "import" => imports::dialog_view(s, p, size),
        "add" => login::dialog_view(s, p, size),
        _ => Vec::new(),
    }
}
pub(super) fn scan(m: &mut State, value: Value) {
    imports::scanned(m, value)
}
pub(super) fn imported(s: &mut Desktop, value: Value) {
    imports::result(s, value)
}
pub(super) fn failed(m: &mut State) {
    m.account.draining = false;
    if m.error.contains("Connection is used by an active run") {
        m.error = m
            .title(
                "这个连接正在执行任务。等任务结束或停止后再删除。",
                "This connection is in use. Finish or stop the task before deleting it.",
            )
            .into();
    }
    if m.account.modal == "import" {
        m.error = if m.error.contains("SCAN_EXPIRED") {
            m.title("预览已过期，请重新扫描。", "Preview expired. Scan again.")
        } else {
            m.title(
                "操作未完成，请重试。",
                "The operation failed. Please retry.",
            )
        }
        .into();
    }
    if m.account.stage == "saving" {
        m.account.stage = "retry".into()
    }
}
pub(super) fn finish(s: &mut Desktop) {
    let mut message = None;
    let m = &mut s.settings;
    if m.account.stage == "saving" {
        let pending = &m.account.pending;
        if let Some(base) = &s.preferences_dir
            && items(&m.data["rows"])
                .iter()
                .any(|v| v["id"] == pending["id"])
        {
            crate::account_login::acknowledge(
                base,
                str_at(pending, "harness"),
                str_at(pending, "id"),
            );
            message = Some(m.title("账号已添加", "Account added").to_owned());
        }
        m.account.stage.clear();
        m.account.pending = Value::Null;
    }
    if let Some(msg) = message {
        toasts::push(s, toasts::Tone::Success, msg)
    }
    details(s)
}
pub(crate) fn poll_login(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    if s.settings.page != "accounts" {
        return false;
    }
    let m = &mut s.settings;
    let mut dirty = false;
    if m.account.copied > 0. {
        if now >= m.account.copied {
            m.account.copied = 0.;
            dirty = true
        } else {
            tx.wake_at(m.account.copied)
        }
    }
    if m.tab == "login" && m.account.next_tick <= now {
        m.account.next_tick = now + 60.;
        dirty = true
    }
    if m.tab == "login" {
        tx.wake_at(m.account.next_tick)
    }
    login::poll(s, now, tx) || dirty
}
fn fresh(kind: &str) -> Value {
    let mut v = json!({"kind":kind,"id":format!("connection-{}",uuid::Uuid::new_v4()),"name":"","enabled":true,"models":[]});
    if kind == "api" {
        v["protocol"] = json!("responses")
    } else {
        v["harness"] = json!("codex")
    }
    v
}
const PRICES: [(&str, &str); 4] = [
    ("input", "输入价格"),
    ("output", "输出价格"),
    ("cacheRead", "缓存读取价格"),
    ("cacheWrite", "缓存写入价格"),
];
fn model_fields(m: &mut State) {
    m.fields.retain(|k, _| !k.starts_with("model-"));
    for (i, model) in items(&m.draft["models"]).iter().enumerate() {
        let mut init = |k: &str, t: &str| {
            m.fields.insert(format!("model-{i}-{k}"), TextEdit::new(t));
        };
        for k in ["id", "displayName", "defaultReasoningEffort"] {
            init(k, str_at(model, k))
        }
        init(
            "reasoningEfforts",
            &items(&model["reasoningEfforts"])
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        );
        let number = |v: &Value| {
            if v.is_number() {
                v.to_string()
            } else {
                String::new()
            }
        };
        init("contextWindow", &number(&model["contextWindow"]));
        for (k, _) in PRICES {
            init(k, &number(&model["pricing"][k]));
        }
    }
}
fn sync_models(m: &mut State) -> bool {
    let mut edited = m.draft["models"].clone();
    for (i, model) in edited.as_array_mut().into_iter().flatten().enumerate() {
        let val = |k: &str| m.value(&format!("model-{i}-{k}")).trim();
        let invalid = |msg: &str| format!("第 {} 个模型 · {msg}", i + 1);
        for k in ["id", "displayName"] {
            model[k] = json!(val(k))
        }
        let mut tiers = Vec::new();
        for tier in val("reasoningEfforts")
            .split([',', '，'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !tiers.contains(&tier) {
                tiers.push(tier)
            }
        }
        let default = val("defaultReasoningEffort");
        if !default.is_empty() && !tiers.contains(&default) {
            m.error = invalid("默认推理强度必须包含在选项中");
            return false;
        }
        model["reasoningEfforts"] = json!(tiers);
        if let Some(obj) = model.as_object_mut() {
            for k in ["contextWindow", "defaultReasoningEffort", "pricing"] {
                obj.remove(k);
            }
        }
        if !default.is_empty() {
            model["defaultReasoningEffort"] = json!(default)
        }
        if !val("contextWindow").is_empty() {
            let Some(n) = val("contextWindow")
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0 && *n <= 9_007_199_254_740_991)
            else {
                m.error = invalid("上下文窗口必须为正整数");
                return false;
            };
            model["contextWindow"] = json!(n);
        }
        for (k, _) in PRICES {
            if val(k).is_empty() {
                continue;
            }
            let Some(n) = val(k)
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.)
            else {
                m.error = invalid("价格必须是非负数字");
                return false;
            };
            model["pricing"][k] = json!(n)
        }
    }
    m.draft["models"] = edited;
    m.error.clear();
    true
}
fn account(m: &State) -> Option<&Value> {
    items(&m.data["rows"])
        .iter()
        .find(|v| v["id"] == m.draft["connectionId"] && crate::settings_api::available(v))
}
pub(super) fn loaded(m: &mut State) {
    if m.page == "assistant" {
        m.draft = if m.data["settings"].is_object() {
            m.data["settings"].clone()
        } else {
            json!({"maxSteps":0})
        };
        m.put(
            "steps",
            &m.draft["maxSteps"].as_u64().unwrap_or(0).to_string(),
        );
        return;
    }
    let revisions = items(&m.data["rows"])
        .iter()
        .map(|row| format!("{}:{}", str_at(row, "id"), row["revision"]))
        .collect::<HashSet<_>>();
    m.account_cache
        .catalogs
        .retain(|k, _| revisions.contains(k));
    m.account_cache.quota.retain(|k, _| revisions.contains(k));
    m.account_cache
        .live_quota
        .retain(|k, _| revisions.contains(k));
    if let Some(map) = m.account_cache.last_quota.as_object_mut() {
        map.retain(|k, _| revisions.contains(k))
    }
    load_selection(m)
}
pub(super) fn models(m: &mut State, result: Value) {
    if m.page == "assistant" {
        m.data["catalog"] = result;
        return;
    }
    if m.account.dirty || m.draft["id"] != m.selected {
        return;
    }
    if items(&result["models"]).is_empty() {
        m.error = result["warning"]
            .as_str()
            .unwrap_or("服务商未返回模型")
            .to_owned();
        return;
    }
    if !m.draft["models"].is_array() {
        m.draft["models"] = json!([])
    }
    let list = m.draft["models"].as_array_mut().unwrap();
    if let Value::Array(records) = discover(&result["models"], m.tab == "api") {
        for v in records {
            if !list.iter().any(|row| row["id"] == v["id"]) {
                list.push(v)
            }
        }
    }
    model_fields(m);
    m.account.dirty = true;
    m.info = m
        .title("已读取模型，保存后生效", "Models loaded. Save to apply.")
        .into();
    m.error = str_at(&result, "warning").into()
}
#[cfg(test)]
pub(super) fn preview_price(m: &mut State) {
    m.account.catalog.pricing = true
}
pub(super) fn add_effort(s: &mut Desktop, tx: &mut Tx) {
    catalog::add_effort(s, tx)
}
fn effort_name<'a>(m: &State, id: &'a str) -> &'a str {
    match id {
        "none" => m.title("关闭", "None"),
        "off" => m.title("关闭", "Off"),
        "low" => m.title("低", "Low"),
        "minimal" => m.title("最低", "minimal"),
        "medium" => m.title("中", "Medium"),
        "high" => m.title("高", "High"),
        "xhigh" => m.title("很高", "Extra high"),
        "max" => m.title("最高", "Max"),
        "ultra" => m.title("极高", "Ultra"),
        x => x,
    }
}
const MAX_STEPS: u64 = 9_007_199_254_740_991;
fn step_limit(m: &State) -> Option<u64> {
    m.value("steps")
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|&v| v <= MAX_STEPS)
}
fn chosen_model(m: &State) -> Option<&Value> {
    let c = account(m)?;
    let catalog = c["kind"] == "login" && items(&c["models"]).is_empty();
    let rows = items(if catalog {
        &m.data["catalog"]["models"]
    } else {
        &c["models"]
    });
    let current = str_at(&m.draft, "model");
    let target = if current.is_empty() && catalog {
        str_at(&m.data["catalog"], "defaultModel")
    } else {
        current
    };
    rows.iter()
        .find(|v| live(v) && v["id"] == target)
        .or_else(|| {
            if current.is_empty() {
                rows.iter().find(|v| live(v))
            } else {
                None
            }
        })
}
pub(super) fn step_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = &mut s.settings;
    if m.page != "assistant"
        || m.busy
        || m.data.is_null()
        || m.fields.get("steps").is_some_and(|e| e.is_composing())
    {
        return false;
    }
    let next = match ev.key {
        Key::Enter => {
            save_assistant(s, tx);
            return true;
        }
        Key::Up => step_limit(m).map_or_else(
            || u64::from(m.value("steps").is_empty()),
            |n| (n + 1).min(MAX_STEPS),
        ),
        Key::Down => step_limit(m).unwrap_or(0).saturating_sub(1),
        _ => return false,
    };
    if let Some(edit) = m.fields.get_mut("steps") {
        edit.set_selection(0, edit.text.len());
        edit.insert(&next.to_string());
    }
    true
}
fn save_assistant(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    let (Some(model), Some(steps)) = (chosen_model(m), step_limit(m)) else {
        return;
    };
    let mut v = m.draft.clone();
    v["maxSteps"] = json!(steps);
    v["model"] = model["id"].clone();
    if !items(&model["reasoningEfforts"]).contains(&v["reasoningEffort"]) {
        v.as_object_mut().unwrap().remove("reasoningEffort");
    }
    request(s, "save", v)
}
pub(super) fn assistant(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let stack = w <= 800.;
    let narrow = w <= 480.;
    // Keep the action row fixed. The form itself reserves a thin gutter only
    // when its measured height exceeds the viewport, like the CSS grid.
    const SCROLL: &str = "assistant-options";
    let gutter = opencode_ui::scroller::gutter(SCROLL);
    let extra_gutter = if gutter > 0. { 4. } else { 0. };
    let grid_w = w - gutter - extra_gutter;
    let controls_width = if stack {
        grid_w
    } else {
        (grid_w - 16.) * 1.15 / 2.15
    };
    let width = ((controls_width - 34.) * 0.47).clamp(122., 210.);
    let preference = |name: &str, desc: &str, widget: El| {
        if narrow {
            let mut copy = col()
                .w_full()
                .gap(4.)
                .child(label(name, NAV.lh(19.5), p.text));
            if !desc.is_empty() {
                copy = copy.child(muted(desc, p).color(p.muted))
            }
            col().w_full().gap(12.).py(12.).child(copy).child(widget)
        } else {
            line(p, name, desc, el().w(width).child(widget))
        }
    };
    let rows = items(&m.data["rows"])
        .iter()
        .filter(|v| {
            v["enabled"] == true
                && (v["kind"] == "login"
                    || (crate::settings_api::available(v) && enabled_models(v) > 0))
        })
        .collect::<Vec<_>>();
    let hint = if rows.is_empty() {
        t(
            "先在供应商与账号中添加可用连接。",
            "Add a connection in Providers & accounts first.",
        )
    } else {
        ""
    };
    let options = rows
        .iter()
        .map(|v| (str_at(v, "id").into(), str_at(v, "name").into()))
        .collect();
    let more = rows
        .iter()
        .map(|v| {
            let name = if v["kind"] == "api" {
                "API"
            } else if v["accountGateway"] == true {
                t("登录账号", "Signed-in account")
            } else {
                t(
                    "在账号设置中开启「用于其他 Harness」",
                    "Enable “Use with other harnesses” in account settings",
                )
            };
            (name.to_string(), !crate::settings_api::available(v))
        })
        .collect();
    let conn_data = account(m);
    let conn = select_with(
        m,
        p,
        "connection",
        conn_data.map(|r| str_at(r, "id")).unwrap_or_default(),
        t("选择连接", "Choose connection"),
        options,
        more,
        |s, id| {
            let m = &mut s.settings;
            if m.busy {
                return;
            }
            m.draft["connectionId"] = json!(id);
            m.draft["model"] = json!("");
            m.error.clear();
            m.draft["reasoningEffort"] = Value::Null;
            m.data["catalog"] = Value::Null;
            if let Some(c) = account(m)
                && c["kind"] == "login"
                && items(&c["models"]).is_empty()
            {
                let payload = json!({"connectionId":c["id"],"revision":c["revision"]});
                request(s, "models", payload)
            }
        },
    );
    let models = conn_data
        .map(|c| items(&c["models"]))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| items(&m.data["catalog"]["models"]));
    let model_options = models
        .iter()
        .filter(|v| live(v))
        .map(|v| {
            (
                str_at(v, "id").into(),
                first(v, &["displayName", "id"]).into(),
            )
        })
        .collect();
    let current = chosen_model(m).unwrap_or(&Value::Null);
    let model = select(
        m,
        p,
        "assistant-model",
        str_at(current, "id"),
        if m.busy && models.is_empty() {
            t("正在获取账号模型…", "Loading account models…")
        } else {
            t("选择模型", "Choose model")
        },
        model_options,
        |s, id| {
            s.settings.draft["model"] = json!(id);
            s.settings.draft["reasoningEffort"] = Value::Null
        },
    );
    let levels = items(&current["reasoningEfforts"]);
    let inherited = effort_name(m, str_at(current, "defaultReasoningEffort"));
    let default = if inherited.is_empty() {
        t("模型默认", "Model default").into()
    } else if m.english() {
        format!("Default ({inherited})")
    } else {
        format!("默认（{inherited}）")
    };
    let mut efforts = vec![("".to_string(), default.clone())];
    for id in levels.iter().filter_map(Value::as_str) {
        efforts.push((id.to_owned(), effort_name(m, id).into()))
    }
    let effort = select(
        m,
        p,
        "effort",
        if levels.contains(&m.draft["reasoningEffort"]) {
            str_at(&m.draft, "reasoningEffort")
        } else {
            ""
        },
        &default,
        if levels.is_empty() {
            Vec::new()
        } else {
            efforts
        },
        |s, id| s.settings.draft["reasoningEffort"] = json!(id),
    );
    let body=col().w_full().child(preference(t("账号或 API 连接","Account or API connection"),hint,conn)).child(rule(p))
        .child(preference(t("模型","Model"),str_at(&m.data["catalog"],"warning"),model)).child(rule(p))
        .child(preference(t("推理强度","Reasoning effort"),"",effort)).child(rule(p))
        .child(muted(t("用于理解指令、选择会话和整理记忆。任务会话继续使用各自的模型。","Interprets requests, selects sessions, and organizes memory. Task sessions keep their own models."),p)
            .font(settings_font(12.,400.).lh(19.8)).py(11.).color(p.muted));
    let left = panel(p, t("调度模型", "Routing model"), &g::ROUTE, body);
    let valid = step_limit(m).is_some();
    let mut number = field(m, p, "steps", "").h(34.);
    if !valid {
        number = number.border(1., p.danger)
    }
    let follow = t("主动跟进公开话题", "Follow public topics");
    let mut policy=col().w_full().child(line(p,t("每条指令的步数上限","Step limit per request"),t("填 0 不限步数。查会话、读消息和派发任务各算一步。","Enter 0 for no limit. Each session lookup, message read, or task assignment takes one step."),el().w(72.).child(number)));
    if !valid {
        policy = policy.child(
            muted(
                t("请输入 0 或正整数。", "Enter 0 or a positive integer."),
                p,
            )
            .color(p.danger)
            .mb(12.),
        )
    }
    let right=panel(p,t("运行策略","Run behavior"),&g::SLIDERS_HORIZONTAL,policy.child(rule(p)).child(line(p,follow,t("使用已配置的官方网页搜索跟进公开问题，有可靠进展时在对话中通知你。","Use configured official web search to follow public questions and share reliable updates in chat."),
        switch(p,"proactive",follow,m.draft["proactiveTopics"]==true,|s,on|s.settings.draft["proactiveTopics"]=json!(on)))));
    let grid = if stack {
        col().w_full().gap(16.).child(left).child(right)
    } else {
        row()
            .w_full()
            .items_stretch()
            .gap(16.)
            .child(left.w(0.).grow(1.15))
            .child(right.w(0.).grow(1.))
    };
    let link = t("管理账号和 API 连接", "Manage accounts and API connections");
    let mut footer = card(p).border_layout().px(16.).py(10.).gap(9.);
    if !m.error.is_empty() {
        footer = footer.child(
            muted(&m.error, p)
                .role("alert")
                .py(8.)
                .px(10.)
                .radius(8.)
                .fill(p.danger.alpha(0.08))
                .color(p.danger),
        )
    }
    let can_save = valid && !m.busy && current.is_object();
    let mut submit = btn(
        p,
        "save-assistant",
        if m.busy && m.operation == "save" {
            t("正在保存…", "Saving…")
        } else {
            t("保存设置", "Save settings")
        },
        (m.busy && m.operation == "save").then_some(&g::LOADER_CIRCLE),
        true,
        save_assistant,
    )
    .px(12.)
    .h(32.);
    if !can_save {
        submit = submit.opacity(0.48).inert()
    }
    let actions = row()
        .w_full()
        .center_y()
        .gap(8.)
        .flex_wrap()
        .child(
            row()
                .key("pref-account-link")
                .h(34.)
                .focusable(true)
                .role("button")
                .label(link)
                .gap(6.)
                .center_y()
                .hover_group()
                .group_motion(ui_curve(0.15), ui_curve(0.15))
                .child(label(link, NAV, p.muted).group_color(p.info))
                .child(
                    icon(&g::ARROW_UP_RIGHT, 14.)
                        .color(p.muted)
                        .group_color(p.info),
                )
                .on_press(|s: &mut Desktop, _: &mut Tx| open(s, "accounts")),
        )
        .child(space())
        .child(submit);
    col()
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(16.)
        .child(scroller(SCROLL).always_visible().build::<Desktop>(
            p,
            col().w_full().min_h(0.).shrink(),
            if m.data.is_null() || m.busy && m.operation == "save" {
                grid.pr(extra_gutter).inert().opacity(0.5)
            } else {
                grid.pr(extra_gutter)
            },
        ))
        .child(footer.child(actions))
}
#[cfg(test)]
#[test]
fn settings_assistant_steps() {
    rune::ensure_el_hooks();
    let mut s = Desktop::from_initial(json!({}), true);
    s.settings.page = "assistant";
    s.settings.data = json!({});
    let press = |s: &mut Desktop, key| {
        step_key(
            s,
            &KeyEvent {
                key,
                mods: Default::default(),
            },
            &mut Tx::default(),
        )
    };
    s.settings.put("steps", "-1");
    assert_eq!(step_limit(&s.settings), None);
    s.settings.put("steps", "0");
    assert!(press(&mut s, Key::Down));
    assert_eq!(step_limit(&s.settings), Some(0));
    assert!(press(&mut s, Key::Up));
    assert_eq!(step_limit(&s.settings), Some(1));
    s.settings.busy = true;
    assert!(!press(&mut s, Key::Up));
    assert_eq!(step_limit(&s.settings), Some(1));
}

fn submit(s: &mut Desktop) {
    if s.settings.login.is_some() {
        s.settings.error = "请先完成或取消登录".into();
        return;
    }
    let m = &mut s.settings;
    if !sync_models(m) {
        return;
    }
    let mut conn = m.draft.clone();
    let api = conn["kind"] == "api";
    let mut args = json!({});
    if m.busy {
        return;
    }
    if let Some(n) = conn["revision"].as_u64() {
        args["expectedRevision"] = json!(n)
    }
    if m.value("name").trim().is_empty() {
        m.error = "请填写连接名称".into();
        return;
    }
    conn["name"] = json!(m.value("name").trim());
    if api {
        conn["baseUrl"] = json!(m.value("baseUrl").trim());
        if str_at(&conn, "baseUrl").is_empty() {
            m.error = "请填写服务商 API Base URL".into();
            return;
        }
        if m.account.remove_key {
            args["clearApiKey"] = json!(true)
        }
        if m.draft["hasCredential"] == true
            && !m.account.remove_key
            && conn["baseUrl"] != m.draft["baseUrl"]
            && m.value("apiKey").trim().is_empty()
            && m.confirm != format!("endpoint:{}", str_at(&conn, "baseUrl"))
        {
            m.confirm = format!("endpoint:{}", str_at(&conn, "baseUrl"));
            m.account.modal = "endpoint".into();
            return;
        }
        if !m.value("apiKey").trim().is_empty() {
            args["apiKey"] = json!(m.value("apiKey").trim())
        }
    } else {
        let provider = str_at(&conn, "harness").to_string();
        let shared = matches!(provider.as_str(), "opencode" | "antigravity");
        let profile = m.value("loginProfileDirectory").trim();
        if shared {
            conn["nativeLogin"] = json!(true)
        }
        if shared && profile.is_empty() {
            conn.as_object_mut()
                .unwrap()
                .remove("loginProfileDirectory");
        } else if profile.is_empty() {
            m.error = "请填写独立登录目录的绝对路径".into();
            return;
        } else {
            conn["loginProfileDirectory"] = json!(profile);
        }
    }
    if let Some(v) = conn.as_object_mut() {
        v.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "name"
                    | "enabled"
                    | "kind"
                    | "protocol"
                    | "harness"
                    | "models"
                    | "baseUrl"
                    | "nativeLogin"
                    | "loginProfileDirectory"
            )
        })
    }
    let mut ids = HashSet::new();
    for row in conn["models"].as_array_mut().into_iter().flatten() {
        let id = str_at(row, "id").to_string();
        if id.is_empty() || !ids.insert(id.clone()) {
            m.error = "模型 ID 不能为空或重复".into();
            return;
        }
        if str_at(row, "displayName").is_empty() {
            row["displayName"] = json!(id)
        }
    }
    args["connection"] = conn;
    request(s, "save", args)
}

fn mark(s: &Desktop, p: &Pal, v: &Value, big: bool) -> El {
    let size = if big { 44. } else { 34. };
    if v["kind"] == "login" {
        avatar(
            s,
            p,
            str_at(v, "harness"),
            size,
            if big { 24. } else { 18. },
        )
    } else {
        let name = if big {
            s.settings.value("name")
        } else {
            str_at(v, "name")
        };
        identity(p, if name.is_empty() { "API" } else { name }, size)
    }
}
fn list_entry(s: &Desktop, p: &Pal, v: &Value, compact: bool) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let id = str_at(v, "id").to_string();
    let selected = m.selected == id;
    let meta = &v["accountMeta"];
    let cooling = login::cooling(meta);
    let c = if !live(v) {
        p.faint
    } else if cooling || matches!(str_at(meta, "authStatus"), "expired" | "error") {
        p.danger
    } else if meta["authStatus"] == "valid" {
        p.success
    } else {
        p.warning
    };
    let mut ident = first(meta, &["accountEmail", "accountLabel"]);
    if ident.is_empty() {
        ident = desc(v)
    }
    let model_count = if items(&v["models"]).is_empty() {
        items(
            &m.account_cache
                .catalog(&format!("{}:{}", id, v["revision"]))["models"],
        )
        .len()
    } else {
        enabled_models(v)
    };
    let name = str_at(v, "name");
    let first = row()
        .w_full()
        .gap(5.)
        .center_y()
        .child(flex(label(name, EMPH, p.text).help(name.to_owned())))
        .child(label(
            &format!("{model_count} {}", t("模型", "models")),
            settings_font(11., 400.).lh(16.),
            p.faint,
        ));
    let mut second = row()
        .w_full()
        .gap(5.)
        .center_y()
        .child(flex(label(ident, SUB, p.faint).help(ident.to_owned())));
    if cooling {
        second = second.child(tag(t("限流中", "Limited"), p.danger))
    } else if !live(v) {
        second = second.child(tag(t("停用", "Disabled"), p.faint))
    } else if let Some(plan) = meta["subscriptionPlan"].as_str() {
        second = second.child(tag(plan, p.info))
    }
    let badge = mark(s, p, v, false).child(
        el().pin(None, None, Some(-2.), Some(-2.))
            .size(12., 12.)
            .radius(6.)
            .border(2., p.layer1)
            .fill(c),
    );
    let mut item = row()
        .key(format!("account-{id}"))
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .motion(Spring::NONE)
        .center_y()
        .min_h(56.)
        .py(10.)
        .px(11.)
        .gap(10.)
        .radius(8.)
        .hover(p.text.alpha(0.03));
    item = if compact { item.w(215.) } else { item.w_full() };
    if selected {
        item = item
            .fill(if p.dark { p.info.alpha(0.09) } else { p.layer1 })
            .child(
                el().pin(Some(0.), Some(3.), None, Some(3.))
                    .w(2.5)
                    .radius(1.25)
                    .fill(p.info),
            )
    }
    item.child(badge)
        .child(flex(col().w_full().gap(3.).child(first).child(second)))
        .on_press(move |s: &mut Desktop, _: &mut Tx| go(s, &id))
}
fn sidebar(s: &Desktop, p: &Pal, compact: bool) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let login = m.tab == "login";
    let search = field(
        m,
        p,
        "search",
        if login {
            t("搜索账号", "Search accounts")
        } else {
            t("搜索连接", "Search connections")
        },
    )
    .h(34.);
    let new = ghost(
        p,
        "new-account",
        if login {
            t("添加账号", "Add account")
        } else {
            t("添加连接", "Add connection")
        },
        Some(&g::PLUS),
        |s, _| go(s, "new"),
    );
    let tools = if login {
        row()
            .w_full()
            .center_y()
            .gap(5.)
            .child(flex(search))
            .child(new)
    } else {
        col().w_full().gap(4.).child(search).child(
            row().gap(3.).center_y().flex_wrap().child(new).child(ghost(
                p,
                "native-import",
                t("从 Harness 导入", "Import from harness"),
                Some(&g::FOLDER_INPUT),
                |s, _| imports::begin(s),
            )),
        )
    };
    let q = m.value("search").trim().to_lowercase();
    let mut list = if compact {
        row().w_full().h(70.).key("account-strip").scroll_x()
    } else {
        col().w_full()
    };
    list = list.padding(2.).gap(3.);
    let mut count = 0;
    for v in items(&m.data["rows"]).iter().filter(|v| v["kind"] == m.tab) {
        let meta = &v["accountMeta"];
        if !q.is_empty()
            && ![
                str_at(v, "name"),
                str_at(v, "baseUrl"),
                desc(v),
                str_at(meta, "accountEmail"),
                str_at(meta, "accountLabel"),
                str_at(meta, "subscriptionPlan"),
            ]
            .join(" ")
            .to_lowercase()
            .contains(&q)
        {
            continue;
        }
        list = list.child(list_entry(s, p, v, compact));
        count += 1;
    }
    if count == 0 {
        list = list.child(
            label(
                t("暂无匹配的连接", "No matching connections"),
                SMALL,
                p.faint,
            )
            .px(8.)
            .py(16.),
        )
    }
    let mut side = card(p)
        .key("connection-sidebar")
        .border_layout()
        .max_h_full()
        .min_h(0.)
        .radius(17.)
        .box_shadow(shadow(p, 2., 10., 0.025, 0.14))
        .padding(10.)
        .gap(6.)
        .child(tools);
    if !compact {
        side = side.w(276.)
    }
    side.child(if compact {
        list
    } else {
        scroll_fit(p, "connection-list", list)
    })
}
fn header(s: &Desktop, p: &Pal, pad: f32) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let v = &m.draft;
    let meta = &v["accountMeta"];
    let name = m.value("name");
    let status = if login::cooling(meta) {
        tag(t("限流冷却中", "Rate limited"), p.danger)
    } else if live(v) {
        tag(t("已启用", "Enabled"), p.success)
    } else {
        tag(t("已停用", "Disabled"), p.faint)
    };
    let mut title = row()
        .w_full()
        .gap(8.)
        .center_y()
        .flex_wrap()
        .child(label(
            if name.is_empty() {
                t("新连接", "New connection")
            } else {
                name
            },
            settings_font(18., 600.).lh(25.),
            p.text,
        ))
        .child(status);
    if let Some(plan) = meta["subscriptionPlan"].as_str() {
        title = title.child(tag(plan, p.info))
    }
    if let Some(n) = v["revision"].as_u64() {
        title=title.child(row().px(5.).py(2.).radius(5.).border(1.,p.border_muted).child(label(&format!("v{n}"),SUB,p.faint))
            .help(t("保存会创建新版本。已有会话继续用原版本和原密钥。停用连接会阻止所有版本运行。如需撤销密钥，请前往服务商。","Saving creates a revision. Existing sessions retain the previous version and key. Disabling blocks all revisions.").to_owned()))
    }
    let endpoint = m
        .value("baseUrl")
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .and_then(|v| v.rsplit('@').next())
        .unwrap_or_default();
    let secondary = if v["kind"] == "api" {
        vec![desc(v), endpoint]
    } else {
        vec![
            desc(v),
            first(meta, &["accountEmail", "accountLabel"]),
            str_at(meta, "workspaceName"),
        ]
    }
    .into_iter()
    .filter(|v| !v.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let mut h = row()
        .w_full()
        .center_y()
        .gap(12.)
        .px(pad)
        .pt(19.)
        .pb(10.)
        .child(mark(s, p, v, true))
        .child(flex(col().w_full().gap(3.).child(title).child(
            label(&secondary, COPY, p.faint).help(secondary.clone()),
        )));
    if saved(m).is_some() {
        h = h.child(
            ghost(
                p,
                "delete-account",
                t("删除", "Delete"),
                Some(&g::TRASH_2),
                |s, _| {
                    if !s.settings.busy {
                        s.settings.account.modal = "delete".into()
                    }
                },
            )
            .hover(p.danger.alpha(0.10)),
        )
    }
    h
}
fn field_label(p: &Pal, name: &str, hint: &str, control: El) -> El {
    let mut title =
        row()
            .center_y()
            .gap(6.)
            .child(label(name, settings_font(12.5, 550.).lh(18.), p.muted));
    if !hint.is_empty() {
        title = title.child(
            icon(&g::CIRCLE_HELP, 13.)
                .color(p.faint)
                .help(hint.to_string()),
        )
    }
    col().w_full().gap(6.).child(title).child(control)
}
fn form(m: &State, p: &Pal, pad: f32, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let api = m.tab == "api";
    let mut fields = col().w_full().py(16.).px(pad).gap(14.);
    let name = field_label(
        p,
        t("连接名称", "Connection name"),
        "",
        field(m, p, "name", t("例如：工作连接", "e.g. Work connection")).h(38.),
    );
    let pair = |a, b| {
        if w > 460. {
            row().w_full().gap(18.).child(flex(a)).child(flex(b))
        } else {
            col().w_full().gap(14.).child(a).child(b)
        }
    };
    if api {
        let protocol = select(
            m,
            p,
            "protocol",
            str_at(&m.draft, "protocol"),
            "",
            options(&PROTOCOLS),
            |s, v| {
                s.settings.draft["protocol"] = json!(v);
                s.settings.account.dirty = true
            },
        )
        .h(38.);
        let url = field(m, p, "baseUrl", "https://api.example.com/v1").h(38.);
        fields=fields.child(pair(name,field_label(p,t("协议","Protocol"),t("API 连接可供各个 Harness 使用，由对应插件应用端点、密钥和模型配置。模型列表只显示这里已启用的模型。运行使用所选连接，不会借用其他账号或密钥。","Each harness plugin applies the selected endpoint, key and enabled models."),protocol)))
            .child(field_label(p,"Base URL",t("填入服务商的 API 基础地址。HTTPS 必需，127.0.0.1 或 [::1] 本机地址可用 HTTP。","Use HTTPS. HTTP is allowed for 127.0.0.1 or [::1]."),url));
        let stored = m.draft["hasCredential"] == true;
        let removing = m.account.remove_key;
        let key = field(
            m,
            p,
            "apiKey",
            if stored && !removing {
                t("已保存 · 留空保留", "Saved · leave blank to keep")
            } else {
                t("运行前需配置 API Key", "API key required before running")
            },
        )
        .h(38.)
        .pr(5.)
        .child(icbutton(
            p,
            "reveal-key",
            if m.show_secret {
                t("隐藏密钥", "Hide key")
            } else {
                t("显示密钥", "Show key")
            },
            if m.show_secret { &g::EYE_OFF } else { &g::EYE },
            |s, _| s.settings.show_secret = !s.settings.show_secret,
        ));
        let mut group = field_label(p, "API Key", "", key);
        if stored {
            let mut actions = row().w_full().flex_wrap().center_y().gap(12.);
            if !removing {
                actions = actions.child(
                    row()
                        .gap(5.)
                        .center_y()
                        .child(icon(&g::SHIELD_CHECK, 14.).color(p.success))
                        .child(label(t("当前已保存凭据", "Credential saved"), SUB, p.faint)),
                )
            }
            actions = actions.child(
                row()
                    .key("account-key-clear")
                    .role("button")
                    .focusable(true)
                    .child(label(
                        if removing {
                            t(
                                "保存时移除密钥 · 撤销",
                                "Key will be removed on save · undo",
                            )
                        } else {
                            t("移除密钥", "Remove key")
                        },
                        SUB,
                        if removing { p.info } else { p.danger },
                    ))
                    .on_press(|s: &mut Desktop, _: &mut Tx| {
                        let m = &mut s.settings;
                        m.put("apiKey", "");
                        m.account.remove_key = !m.account.remove_key;
                        m.account.dirty = true
                    }),
            );
            group = group.child(actions)
        }
        fields = fields.child(group)
    } else {
        let ids = items(&saved(m).unwrap_or(&Value::Null)["models"])
            .iter()
            .filter(|v| live(v))
            .map(|v| first(v, &["displayName", "id"]))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            fields = fields.child(name)
        } else {
            let mut summary = row()
                .w_full()
                .gap(4.)
                .center_y()
                .h(38.)
                .px(10.)
                .border(1., p.border_muted)
                .radius(8.)
                .child(flex(label(
                    &ids.iter().take(4).copied().collect::<Vec<_>>().join(" · "),
                    SUB,
                    p.muted,
                )));
            if ids.len() > 4 {
                summary = summary.child(ghost(
                    p,
                    "model-more",
                    &format!("+{} {}", ids.len() - 4, t("更多", "more")),
                    Some(&g::ARROW_RIGHT),
                    |s, _| browse(&mut s.settings, "models"),
                ))
            }
            fields = fields.child(pair(
                name,
                field_label(p, t("已配置模型", "Configured models"), "", summary),
            ))
        }
    }
    fields
}

fn details_view(m: &State, p: &Pal, w: f32, pad: f32) -> El {
    let t = |a, b| m.title(a, b);
    let mut body = col().w_full();
    if let Some(v) = saved(m) {
        if v["kind"] == "login" {
            body = body
                .child(login::overview(m, p, v, w, pad))
                .child(rule(p))
                .child(login::auth(m, p, v, w, pad))
                .child(rule(p));
        }
        body = body
            .child(super::diagnostics::connection(
                m,
                p,
                v,
                w,
                pad,
                m.account.dirty,
            ))
            .child(rule(p))
    }
    body = body.child(form(m, p, pad, w));
    if let Some(v) = saved(m)
        && v["kind"] == "login"
        && v["harness"] != "antigravity"
    {
        let route = v["accountGateway"] == true;
        let disabled = m.busy || m.account.dirty || !live(v);
        let refs = items(&v["accountMeta"]["referencedByHarnesses"])
            .iter()
            .filter_map(Value::as_str)
            .map(provider_name)
            .collect::<Vec<_>>()
            .join(if m.english() { ", " } else { "、" });
        let desc = if route && !refs.is_empty() {
            if m.english() {
                format!("Used by {refs}")
            } else {
                format!("正被 {refs} 引用")
            }
        } else {
            t(
                "允许其他兼容 Harness 共享此账号",
                "Share this account with compatible harnesses",
            )
            .to_string()
        };
        let name = t("用于其他 Harness", "Use with other harnesses");
        let ctl = switch(p, "account-gateway", name, route, move |s, on| {
            if !disabled {
                let payload = json!({"connectionId":s.settings.selected,"enabled":on});
                request(s, "gateway", payload)
            }
        })
        .disabled(disabled)
        .opacity(if disabled { 0.5 } else { 1. });
        body = body
            .child(rule(p))
            .child(subdued(p, "gateway", name, &desc, ctl, pad))
    }
    let name = t("启用连接", "Enable connection");
    let ctl = switch(p, "account-enabled", name, live(&m.draft), |s, on| {
        s.settings.draft["enabled"] = json!(on);
        s.settings.account.dirty = true
    });
    body = body.child(rule(p)).child(subdued(
        p,
        "enabled",
        name,
        t(
            "关闭后在新建任务和模型选择器中隐藏",
            "Hide in new tasks and model pickers when disabled",
        ),
        ctl,
        pad,
    ));
    if let Some(v) = saved(m)
        && v["kind"] == "login"
        && let Some(storage) = login::storage(m, p, v, pad)
    {
        body = body.child(rule(p)).child(storage)
    }
    body
}
fn editor(s: &Desktop, p: &Pal, w: f32, compact: bool) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    if !m.draft.is_object() {
        return col()
            .w_full()
            .min_h(256.)
            .center()
            .gap(16.)
            .child(icon(&g::SERVER, 28.).color(p.faint))
            .child(label(
                t(
                    "添加独立供应商连接，再在新会话中选择。",
                    "Add an independent provider connection, then select it in a new conversation.",
                ),
                REGULAR,
                p.faint,
            ))
            .child(btn(
                p,
                "empty-add-account",
                if m.tab == "login" {
                    t("添加账号", "Add account")
                } else {
                    t("添加连接", "Add connection")
                },
                None,
                false,
                |s, _| go(s, "new"),
            ));
    }
    let models = m.detail == "models";
    let pad = if compact { 15. } else { 22. };
    let mut tabs = row()
        .role("tablist")
        .label(m.title("连接配置", "Connection configuration"))
        .w_full()
        .px(pad)
        .gap(18.);
    for (k, name, count) in [
        ("connection", t("连接设置", "Connection"), None),
        (
            "models",
            t("模型配置", "Models"),
            Some(enabled_models(&m.draft)),
        ),
    ] {
        tabs = tabs.child(
            underline(
                p,
                "editor",
                k,
                name,
                count,
                m.detail == k,
                p.info,
                move |s, _| browse(&mut s.settings, k),
            )
            .disabled(m.busy)
            .on_key(tabs_key),
        )
    }
    let mut body = if models {
        catalog::editor(m, p, w - 2., pad)
    } else {
        details_view(m, p, w - 2., pad)
    };
    if !m.error.is_empty() && m.account.modal.is_empty() {
        body = body.child(
            col()
                .px(pad)
                .py(16.)
                .w_full()
                .gap(8.)
                .child(
                    text(m.error.clone())
                        .font(NAV)
                        .color(p.danger)
                        .w_full()
                        .wrap(),
                )
                .child(ghost(
                    p,
                    "reload-current",
                    t(
                        "放弃修改并重载已保存版本",
                        "Discard edits and reload saved version",
                    ),
                    None,
                    |s, _| request(s, "list", Value::Null),
                )),
        )
    }
    let disabled = m.busy || m.login.is_some() || saved(m).is_some() && !m.account.dirty;
    let name = if models {
        t("保存模型", "Save models")
    } else {
        t("保存连接", "Save connection")
    };
    let save_bg = if p.dark { p.text } else { p.info };
    let mut save = row()
        .key("pref-save-account")
        .focusable(!disabled)
        .role("button")
        .label(name.to_owned())
        .disabled(disabled)
        .min_w(80.)
        .h(34.)
        .center()
        .px(12.)
        .radius(9.)
        .border(1., if disabled { p.border_muted } else { save_bg })
        .fill(if disabled {
            Color::TRANSPARENT
        } else {
            save_bg
        })
        .gap(7.);
    if m.busy {
        save = save.child(
            icon(&g::LOADER_CIRCLE, 16.)
                .color(p.faint)
                .looping(rune::LoopSpec::rotation(0.9)),
        )
    }
    let save = save
        .child(label(
            name,
            COPY,
            if disabled {
                p.faint
            } else if p.dark {
                Color::srgb(0x171717)
            } else {
                Color::WHITE
            },
        ))
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            if !disabled {
                submit(s)
            }
        });
    let footer = row()
        .key("connection-save-bar")
        .w_full()
        .py(9.)
        .px(pad)
        .gap(12.)
        .center_y()
        .child(space())
        .child(
            ghost(p, "cancel-account", t("取消", "Cancel"), None, |s, _| {
                if !s.settings.busy {
                    if saved(&s.settings).is_some() {
                        reload(s)
                    } else {
                        let m = &mut s.settings;
                        m.selected.clear();
                        m.draft = Value::Null;
                        m.fields.retain(|k, _| k == "search");
                        m.account.dirty = false;
                        m.error.clear()
                    }
                }
            })
            .h(34.)
            .min_w(80.),
        )
        .child(save);
    let mut card = card(p)
        .key(format!("connection-detail-{}", m.selected))
        .border_layout()
        .max_h_full()
        .min_h(0.)
        .shrink()
        .radius(17.)
        .clip_soft(0.)
        .box_shadow(shadow(p, 2., 12., 0.035, 0.14))
        .motion(Spring::NONE)
        .child(header(s, p, pad))
        .child(tabs)
        .child(rule(p))
        .child(scroll_fit(
            p,
            &format!("connection-editor-{}-{}", m.selected, m.detail),
            body,
        ))
        .child(rule(p))
        .child(footer);
    if !s.reduce_motion {
        card = card.sequence(Sequence::new(ARRIVE).release())
    }
    card
}
pub(super) fn accounts(s: &Desktop, p: &Pal, width: f32) -> El {
    let m = &s.settings;
    let w = width.min(1216.);
    let compact = w <= 720.;
    let mut tabs = row()
        .role("tablist")
        .label(m.title("连接类型", "Connection type"))
        .w_full()
        .px(11.)
        .gap(18.);
    for (key, name) in [
        ("api", m.title("API 连接", "API connections")),
        ("login", m.title("登录账号", "Login accounts")),
    ] {
        let count = items(&m.data["rows"])
            .iter()
            .filter(|v| v["kind"] == key)
            .count();
        tabs = tabs.child(underline(
            p,
            "kind",
            key,
            name,
            Some(count),
            m.tab == key,
            p.info,
            move |s, _| go(s, key),
        ))
    }
    let side = sidebar(s, p, compact);
    let layout = if compact {
        col().gap(12.).child(side).child(editor(s, p, w - 2., true))
    } else {
        row()
            .items_start()
            .gap(20.)
            .child(side)
            .child(editor(s, p, w - 298., false).w(0.).grow(1.))
    };
    col()
        .w(w)
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .child(tabs)
        .child(rule(p))
        .child(
            layout
                .key("connection-layout")
                .w_full()
                .h(0.)
                .min_h(0.)
                .grow(1.)
                .mt(12.)
                .px(1.)
                .pt(1.)
                .pb(16.),
        )
}
