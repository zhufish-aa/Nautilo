//! Typed boundary between the native view's commands and the existing Rust service.
use super::core::{Core, Result};
use super::timeline::{items, str_at};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("缺少参数 {k}"))
}
fn fields(value: &Value, keys: &[&str]) -> Value {
    let mut result = json!({});
    for key in keys {
        if !value[key].is_null() {
            result[key] = value[key].clone()
        }
    }
    result
}
pub fn agent_id(s: &Value) -> &str {
    s["agentInstanceId"]
        .as_str()
        .or_else(|| s["memberId"].as_str())
        .unwrap_or_default()
}
pub fn session_info(s: &Value) -> Value {
    let mut row = fields(
        s,
        &[
            "id",
            "projectId",
            "title",
            "status",
            "teamId",
            "memberId",
            "taskDescription",
            "projectRunId",
            "parentSessionId",
            "model",
            "reasoningEffort",
            "antigravityEffortMode",
            "connectionId",
            "connectionRevision",
            "permissionMode",
            "agentMode",
            "mode",
            "updatedAt",
            "lastMessageAt",
            "unreadCount",
        ],
    );
    row["agentInstanceId"] = json!(agent_id(s));
    row["directAgent"] = json!(s["agentInstanceId"].is_string());
    row["started"] = json!(!str_at(s, "providerSessionId").is_empty());
    if let Some(t) = s["lastMessageAt"]
        .as_str()
        .or_else(|| s["updatedAt"].as_str())
        .and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok())
    {
        row["lastActivityMs"] = json!(t.timestamp_millis());
    }
    row
}
pub fn catalog(core: &impl Core) -> Result<Value> {
    let projects = core.request("project.list", json!({}))?;
    let agents = core.request("agent.list", json!({}))?;
    let mut groups = vec![];
    for project in items(&projects) {
        let id = required(project, "id")?;
        let mut group = fields(project, &["id", "name", "rootPath"]);
        let sessions = core.request("session.list", json!({"projectId":id}))?;
        let mut rows: Vec<_> = items(&sessions).iter().map(session_info).collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r["lastActivityMs"].as_i64().unwrap_or_default()));
        group["sessions"] = Value::Array(rows);
        groups.push(group)
    }
    let providers = core.request("provider.catalog", json!({}))?;
    let agents: Vec<_> = items(&agents)
        .iter()
        .map(|a| {
            let mut info = fields(
                a,
                &[
                    "id",
                    "displayName",
                    "providerId",
                    "enabled",
                    "status",
                    "permissionMode",
                    "executable",
                ],
            );
            if let Some(mode)=crate::settings_api::option(a,"permissionMode").as_str(){info["permissionMode"]=json!(mode)}
            info["hasBaseArgs"] = json!(!items(&a["baseArgs"]).is_empty());
            if let Some(d) = items(&providers)
                .iter()
                .find(|v| v["providerId"] == a["providerId"])
            {
                info["permissionModes"] = d["permissionModes"].clone();
                info["modeDiscovery"] = d["modeDiscovery"].clone();
            }
            info
        })
        .collect();
    let teams = core.request("team.list", json!({})).unwrap_or_default();
    let teams: Vec<_> = items(&teams)
        .iter()
        .map(|v| {
            let mut team = fields(v, &["id", "name"]);
            let members: Vec<_> = items(&v["members"])
                .iter()
                .map(|m| fields(m, &["id", "agentInstanceId", "permissionMode"]))
                .collect();
            team["members"] = Value::Array(members);
            team
        })
        .collect();
    Ok(json!({"projects":groups,"agents":agents,"teams":teams}))
}
pub fn session(c: &impl Core, p: &str, id: &str) -> Result<Value> {
    let rows = c.request("session.list", json!({"projectId":p}))?;
    items(&rows)
        .iter()
        .find(|r| r["id"] == id && r["projectId"] == p)
        .cloned()
        .ok_or_else(|| "找不到当前项目中的会话。".to_owned())
}
fn agent(c: &impl Core, p: &str, id: &str) -> Result<Value> {
    let agents = c.request("agent.list", json!({"projectId":p}))?;
    items(&agents)
        .iter()
        .find(|a| a["id"] == id && a["enabled"] == true)
        .cloned()
        .ok_or_else(|| "请重新选择可用的 Harness。".to_owned())
}
pub(crate) fn team(s: &Value) -> bool {
    !s["agentInstanceId"].is_string() && (s["teamId"].is_string() || s["projectRunId"].is_string())
}
pub(crate) fn compatible(a: &Value, c: &Value, allow_relay: bool) -> bool {
    if c["enabled"] != true
        || !items(&a["baseArgs"]).is_empty()
        || !str_at(a, "profile").trim().is_empty()
    {
        return false;
    }
    let provider = str_at(a, "providerId");
    if provider == "antigravity" {
        return c["kind"] == "login" && c["harness"] == provider && c["nativeLogin"] == true;
    }
    if c["kind"] == "login" && c["harness"] == "antigravity" {
        return false;
    }
    if c["kind"] == "login" {
        return c["accountGateway"] == true
            || (c["harness"] == provider
                && matches!(provider, "codex" | "claude-code" | "opencode" | "kimi-code"))
            || (allow_relay
                && matches!(str_at(c, "harness"), "codex" | "claude-code" | "opencode"));
    }
    matches!(str_at(c, "protocol"), "responses" | "chat" | "anthropic")
}
fn same(c: &Value, b: &Value) -> bool {
    c["id"] == b["connectionId"] && c["revision"] == b["connectionRevision"]
}
fn accounts(core: &impl Core, a: &Value, s: &Value) -> Result<Vec<Value>> {
    let list = core.request("connection.list", json!({}))?;
    let mut rows: Vec<_> = items(&list)
        .iter()
        .filter(|c| compatible(a, c, s.is_object()))
        .cloned()
        .collect();
    if s["connectionId"].is_string()
        && s["connectionRevision"].is_number()
        && !items(&list).iter().any(|c| same(c, s))
        && let Ok(old) = core.request(
            "connection.get",
            json!({"connectionId":s["connectionId"],"revision":s["connectionRevision"]}),
        )
        && same(&old, s)
        && compatible(a, &old, false)
    {
        rows.insert(0, old)
    }
    Ok(rows)
}
fn target<'a>(all: &'a [Value], choice: &Value) -> Result<&'a Value> {
    if choice["connectionId"].is_null() {
        return Ok(&Value::Null);
    }
    all.iter()
        .find(|c| same(c, choice))
        .ok_or_else(|| "连接已更新或停用，请重新选择。".to_owned())
}
fn explain_model_warning(provider: &str, warning: &str) -> String {
    let lower = warning.to_ascii_lowercase();
    if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("deadline")
        || warning.contains("超时")
    {
        return "原生模型列表读取超时，请重试。".into();
    }
    if lower.contains("authentication")
        || lower.contains("unauthenticated")
        || lower.contains("sign in")
        || lower.contains("sign-in")
        || lower.contains("login required")
        || warning.contains("登录")
        || warning.contains("未认证")
    {
        return "原生工具需要登录。请先确认该账号的登录状态。".into();
    }
    if lower.contains("does not advertise")
        || lower.contains("did not advertise")
        || lower.contains("no models")
        || lower.contains("no selectable")
        || warning.contains("未提供")
        || warning.contains("未公布")
    {
        return "原生工具没有公布可选模型。".into();
    }
    if provider == "antigravity" {
        return "未能通过原生 ACP 读取模型列表。请检查 Antigravity 是否可用，然后重试。".into();
    }
    if warning.trim().is_empty() {
        "无法读取模型，请检查供应商设置后重试。".into()
    } else {
        warning.trim().to_owned()
    }
}
fn model_list(c: &impl Core, a: &Value, conn: &Value) -> Result<Value> {
    let configured = conn["kind"] == "api" || !items(&conn["models"]).is_empty();
    let mut catalog = if configured {
        fields(conn, &["models"])
    } else if conn.is_object() {
        let mut input = json!({"connectionId":conn["id"],"revision":conn["revision"]});
        if conn["harness"] == a["providerId"] {
            input["agentInstanceId"] = a["id"].clone()
        }
        c.request("connection.models", input)?
    } else {
        c.request(
            "provider.models",
            json!({"agentInstanceId":a["id"],"providerId":a["providerId"]}),
        )?
    };
    let source = str_at(&catalog, "source").to_owned();
    let warning = str_at(&catalog, "warning").to_owned();
    if source == "unavailable" {
        return Err(explain_model_warning(str_at(a, "providerId"), &warning));
    }
    let models: Vec<Value> = items(&catalog["models"])
        .iter()
        .filter(|m| m["enabled"] != false && m["id"].is_string())
        .map(|m| {
            let mut row = fields(
                m,
                &[
                    "id",
                    "displayName",
                    "reasoningEfforts",
                    "defaultReasoningEffort",
                    "defaultServiceTier",
                    "isDefault",
                ],
            );
            if str_at(&row, "displayName").trim().is_empty() {
                row["displayName"] = m["id"].clone()
            }
            if !items(&m["reasoningEfforts"]).contains(&m["defaultReasoningEffort"]) {
                row["defaultReasoningEffort"] = m["reasoningEfforts"][0].clone()
            }
            row
        })
        .collect();
    let default = if configured {
        models.first()
    } else {
        models
            .iter()
            .find(|m| m["id"] == catalog["defaultModel"] || m["isDefault"] == true)
            .or_else(|| models.first())
    };
    let default = default.map(|v| v["id"].clone());
    catalog = json!({"defaultModel":default,"models":models});
    if !source.is_empty() {
        catalog["source"] = json!(source);
    }
    if !warning.is_empty() {
        catalog["warning"] = json!(if source == "builtin" || conn.is_object() {
            warning
        } else {
            explain_model_warning(str_at(a, "providerId"), &warning)
        });
    }
    Ok(catalog)
}
#[derive(Default)]
pub struct ModelCache(Mutex<HashMap<String, (Instant, Value)>>);
impl ModelCache {
    fn fetch(&self, c: &impl Core, a: &Value, conn: &Value, refresh: bool) -> Result<Value> {
        let key = json!([
            a["id"],
            a["providerId"],
            a["updatedAt"],
            conn["id"],
            conn["revision"]
        ])
        .to_string();
        if !refresh
            && let Some((at, value)) = self.0.lock().unwrap().get(&key)
            && at.elapsed().as_secs() < 300
        {
            return Ok(value.clone());
        }
        let data = model_list(c, a, conn)?;
        if !items(&data["models"]).is_empty()
            && data["source"] != "unavailable"
            && str_at(&data, "warning").is_empty()
        {
            let mut entries = self.0.lock().unwrap();
            if entries.len() >= 48 {
                entries.clear()
            }
            entries.insert(key, (Instant::now(), data.clone()));
        }
        Ok(data)
    }
    fn menu(&self, c: &impl Core, input: &Value) -> Result<Value> {
        let p = required(input, "projectId")?;
        let a = agent(c, p, required(input, "agentInstanceId")?)?;
        let s = if let Some(id) = input["sessionId"].as_str().filter(|v| !v.is_empty()) {
            let s = session(c, p, id)?;
            if team(&s) || agent_id(&s) != a["id"] {
                return Err("会话配置已变更。".into());
            }
            s
        } else {
            Value::Null
        };
        let all = accounts(c, &a, &s)?;
        let mut rows = vec![json!({"name":a["displayName"],"kind":"原生默认"})];
        for conn in &all {
            let kind = if conn["kind"] == "login" {
                "账号"
            } else {
                match str_at(conn, "protocol") {
                    "chat" => "Chat",
                    "responses" => "Responses",
                    _ => "Anthropic",
                }
            };
            let mut name = str_at(conn, "name").to_owned();
            if all
                .iter()
                .any(|v| v["id"] == conn["id"] && v["revision"] != conn["revision"])
            {
                name.push_str(&format!(" · v{}", conn["revision"]))
            }
            rows.push(json!({"connectionId":conn["id"],"connectionRevision":conn["revision"],"name":name,"kind":kind,"relay":!compatible(&a,conn,false)}))
        }
        let dest = if input["target"].is_object() {
            &input["target"]
        } else {
            &s
        };
        let mut data = json!({"accounts":rows,"agentInstanceId":a["id"],"providerId":a["providerId"],
            "sourceConnectionId":s["connectionId"],"sourceConnectionRevision":s["connectionRevision"],
            "connectionId":dest["connectionId"],"connectionRevision":dest["connectionRevision"]});
        if input["accountsOnly"] == true {
            data["accountsOnly"] = json!(true);
            return Ok(data);
        }
        let force_refresh = input["refresh"] == true;
        match target(&all, dest).and_then(|v| self.fetch(c, &a, v, force_refresh)) {
            Ok(mut models) => {
                data["models"] = models["models"].take();
                data["defaultModel"] = models["defaultModel"].take();
                if !models["source"].is_null() {
                    data["source"] = models["source"].take();
                }
                if !models["warning"].is_null() {
                    data["warning"] = models["warning"].take();
                }
            }
            Err(error) => data["error"] = json!(error),
        }
        Ok(data)
    }
    fn configure(
        &self,
        c: &impl Core,
        mut s: Value,
        selection: &Value,
        new: bool,
        sending: bool,
    ) -> Result<Value> {
        let id = required(selection, "agentInstanceId")?;
        if team(&s)
            || agent_id(&s) != id
            || s["projectId"] != selection["projectId"]
            || s["connectionId"] != selection["sourceConnectionId"]
            || s["connectionRevision"] != selection["sourceConnectionRevision"]
        {
            return Err("会话或账号已变更，请重新选择模型。".into());
        }
        let p = required(&s, "projectId")?;
        let a = agent(c, p, id)?;
        let all = accounts(c, &a, if new { &Value::Null } else { &s })?;
        let dest = target(&all, selection)?;
        let catalog = self.fetch(c, &a, dest, false)?;
        let m = items(&catalog["models"])
            .iter()
            .find(|v| v["id"] == selection["model"])
            .ok_or("所选模型已不可用。")?;
        let is_antigravity = a["providerId"] == "antigravity";
        let agy_mode = selection["antigravityEffortMode"].as_str();
        let effort = if is_antigravity {
            if agy_mode == Some("native") {
                ""
            } else {
                selection["reasoningEffort"].as_str().unwrap_or_default()
            }
        } else {
            selection["reasoningEffort"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or(str_at(m, "defaultReasoningEffort"))
        };
        if !effort.is_empty() && !items(&m["reasoningEfforts"]).iter().any(|e| e == effort) {
            return Err("模型不支持所选的推理强度。".into());
        }
        let switching = !same(dest, &s);
        if !new {
            if switching && !sending {
                return Err("切换账号将在下一条消息生效。".into());
            }
            let latest = session(c, p, required(&s, "id")?)?;
            if team(&latest)
                || agent_id(&latest) != id
                || latest["connectionId"] != s["connectionId"]
                || latest["connectionRevision"] != s["connectionRevision"]
            {
                return Err("当前会话已变更，请重新选择。".into());
            }
            if matches!(
                str_at(&latest, "status"),
                "running" | "waiting_input" | "waiting_approval"
            ) {
                return Err("当前会话仍在运行，草稿已保留。".into());
            }
            s = latest;
        }
        if switching {
            if !new && dest.is_object() && !compatible(&a, dest, false) {
                if dest["harness"] == "antigravity" {
                    return Err("Antigravity 账号仅限在原生 ACP Harness 中使用。".into());
                }
                c.request(
                    "connection.gateway",
                    json!({"connectionId":dest["id"],"enabled":true}),
                )?;
            }
            s["connectionId"] = dest["id"].clone();
            s["connectionRevision"] = dest["revision"].clone();
            if !new {
                s["confirmConnectionChange"] = json!(true)
            }
        }
        if switching || s["model"] != m["id"] {
            s["serviceTier"] = json!(str_at(m, "defaultServiceTier"))
        }
        s["model"] = m["id"].clone();
        s["reasoningEffort"] = json!(effort);
        if is_antigravity {
            let mode = if effort.is_empty() {
                "native"
            } else {
                "explicit"
            };
            s["antigravityEffortMode"] = json!(mode);
        }
        if new {
            Ok(s)
        } else {
            c.request("session.upsert", s)
        }
    }
}

fn compact_command(v: &Value) -> bool {
    v["name"] == "/compact" || str_at(v, "id").to_lowercase().contains("compact")
}

// lib/session-usage.ts keeps the latest cumulative sample per connection and usage key.
pub(crate) fn usage(c: &impl Core, sid: &str) -> Result<Value> {
    if sid.is_empty() {
        return Err("请选择会话。".into());
    }
    let data = c.request("metrics.get", json!({"view":"usage","sessionId":sid}))?;
    let mut samples = HashMap::new();
    for row in items(&data["rows"]) {
        let v = &row["usage"];
        let scope = str_at(v, "usageScope");
        if !matches!(scope, "turn" | "session") {
            continue;
        }
        let Some(key) = v["usageKey"]
            .as_str()
            .or_else(|| (scope == "turn").then(|| str_at(row, "runId")))
            .filter(|k| !k.is_empty())
        else {
            continue;
        };
        samples.insert(
            json!([
                v["connectionId"],
                v["connectionRevision"],
                v["agentInstanceId"],
                scope,
                key
            ])
            .to_string(),
            v,
        );
    }
    let mut result = json!({});
    let mut rates = Vec::new();
    let (mut read, mut prompts) = (0., 0.);
    for v in samples.values() {
        if let (Some(i), Some(r), Some(includes)) = (
            v["inputTokens"].as_f64(),
            v["cachedInputTokens"].as_f64(),
            v["inputTokensIncludesCache"].as_bool(),
        ) {
            let input = if includes {
                Some(i)
            } else {
                v["cacheCreationInputTokens"].as_f64().map(|w| i + r + w)
            };
            if let Some(n) = input.filter(|n| *n > 0. && *n >= r) {
                rates.push(r / n);
                read += r;
                prompts += n;
            }
        }
        let explicit = v["totalTokens"].as_u64();
        let total = match (
            v["inputTokens"].as_u64(),
            v["outputTokens"].as_u64(),
            v["inputTokensIncludesCache"].as_bool(),
        ) {
            (Some(i), Some(o), Some(true)) => Some(i.saturating_add(o)),
            (Some(i), Some(o), Some(false)) => v["cachedInputTokens"]
                .as_u64()
                .zip(v["cacheCreationInputTokens"].as_u64())
                .map(|(r, w)| i.saturating_add(o).saturating_add(r).saturating_add(w))
                .or(explicit),
            _ => explicit,
        };
        for key in [
            "inputTokens",
            "outputTokens",
            "cachedInputTokens",
            "cacheCreationInputTokens",
            "totalTokens",
        ] {
            if let Some(count) = if key == "totalTokens" {
                total
            } else {
                v[key].as_u64()
            } {
                result[key] = json!(
                    result[key]
                        .as_u64()
                        .unwrap_or_default()
                        .saturating_add(count)
                );
            }
        }
    }
    if prompts > 0. {
        result["cacheHit"] = json!(100. * read / prompts);
        result["cacheAverage"] = json!(100. * rates.iter().sum::<f64>() / rates.len() as f64);
    }
    Ok(result)
}
fn configure_options(c: &impl Core, s: &mut Value, options: &Value, new: bool) -> Result<()> {
    if !options.is_object() {
        return Ok(());
    }
    if !new
        && matches!(
            str_at(s, "status"),
            "running" | "waiting_approval" | "waiting_input" | "streaming"
        )
    {
        return Err("请等待当前回复结束后再修改设置。".into());
    }
    let a = agent(c, required(s, "projectId")?, agent_id(s))?;
    let providers = c.request("provider.catalog", json!({}))?;
    let d = items(&providers)
        .iter()
        .find(|v| v["providerId"] == a["providerId"])
        .ok_or("Harness 不可用")?;
    let permissions = items(&d["permissionModes"]);
    if let Some(value) = options["permissionMode"].as_str() {
        if !permissions
            .iter()
            .any(|p| p["value"] == value && !value.is_empty())
        {
            return Err("该 Harness 不支持所选权限。".into());
        }
        s["permissionMode"] = json!(value);
    }
    if let Some(mode) = options["agentMode"].as_str() {
        if d["modeDiscovery"] == true {
            if !new && !str_at(s, "providerSessionId").is_empty() {
                return Err("模式随原生会话保持，选择其他模式请新建会话".into());
            }
            let registry = c.request("provider.modes", json!({"agentInstanceId":a["id"]}))?;
            if !items(&registry["modes"])
                .iter()
                .any(|m| m["id"] == mode && str_at(m, "broken").is_empty())
            {
                return Err("模式不可用。".into());
            }
        } else if !matches!(mode, "plan" | "default")
            || !(a["providerId"] == "codex" || permissions.iter().any(|v| v["value"] == "plan"))
        {
            return Err("该 Harness 不支持计划模式。".into());
        }
        s["agentMode"] = json!(mode);
    }
    Ok(())
}
pub fn handle(
    c: &impl Core,
    cache: &ModelCache,
    root: &Path,
    method: &str,
    input: &Value,
) -> Result<Value> {
    match method {
        "catalog" => return catalog(c),
        "settings" => return crate::settings_api::handle(c,input),
        "deleteSession" => {
            return c.request(
                "session.delete",
                json!({"sessionId":required(input,"sessionId")?}),
            );
        }
        "references" => {
            let scope = input["scope"].clone();
            if let Some(id) = input["capabilityId"].as_str() {
                return c.request(
                    "capability.diagnose",
                    json!({"capabilityId":id,"scope":scope}),
                );
            }
            let capabilities = c.request("capability.list", scope);
            let workflows = if input["workflows"] == true {
                c.request("workflow.templates", json!({}))
                    .unwrap_or_default()
            } else {
                Value::Null
            };
            let failed = capabilities.is_err();
            return Ok(
                json!({"capabilities":capabilities.unwrap_or_default(),"workflows":workflows,"failed":failed}),
            );
        }
        "modes" => {
            return c.request(
                "provider.modes",
                json!({"agentInstanceId":required(input,"agentInstanceId")?}),
            );
        }
        "configureOptions" => {
            let mut s = session(
                c,
                required(input, "projectId")?,
                required(input, "sessionId")?,
            )?;
            if agent_id(&s) != required(input, "agentInstanceId")? {
                return Err("会话的 Harness 已变更".into());
            }
            configure_options(c, &mut s, &input["options"], false)?;
            return Ok(session_info(&c.request("session.upsert", s)?));
        }
        "models" => return cache.menu(c, input),
        "external" => {
            let url = url::Url::parse(required(input, "url")?).map_err(|_| "链接无效")?;
            if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
                return Err("仅支持 HTTPS 链接。".into());
            }
            let mut cmd = std::process::Command::new(if cfg!(windows) {
                "explorer.exe"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            });
            cmd.arg(url.as_str()).spawn().map_err(|e| e.to_string())?;
            return Ok(json!(true));
        }
        "create" => {
            let p = required(input, "projectId")?;
            let id = required(input, "agentInstanceId")?;
            let projects = c.request("project.list", json!({}))?;
            if !items(&projects).iter().any(|v| v["id"] == p) {
                return Err("请重新选择可用项目。".into());
            }
            let title: String = str_at(input, "title").trim().chars().take(48).collect();
            let mut config = json!({"projectId":p,"agentInstanceId":id,"memberId":id,"title":if title.is_empty(){"新会话"}else{&title}});
            if input["selection"].is_object() {
                config = cache.configure(c, config, &input["selection"], true, false)?;
            } else {
                agent(c, p, id)?;
            }
            if let Some(team) = input["teamId"].as_str().filter(|v| !v.is_empty()) {
                let teams = c.request("team.list", json!({}))?;
                let selected = items(&teams)
                    .iter()
                    .find(|v| v["id"] == team)
                    .ok_or("请重新选择团队。")?;
                let members = items(&selected["members"])
                    .iter()
                    .filter(|m| m["enabled"] == true)
                    .collect::<Vec<_>>();
                let agents = c.request("agent.list", json!({"projectId":p}))?;
                let connections = c.request("connection.list", json!({}))?;
                if members.is_empty()
                    || !members.iter().all(|m| {
                        items(&agents).iter().any(|a| {
                            a["enabled"] == true
                                && a["id"] == m["agentInstanceId"]
                                && items(&connections).iter().any(|conn| {
                                    conn["id"] == m["connectionId"] && compatible(a, conn, false)
                                })
                        })
                    })
                {
                    return Err("团队成员尚未配置兼容的 Harness 与供应商。".into());
                }
                config["teamId"] = json!(team);
            }
            configure_options(c, &mut config, &input["options"], true)?;
            return Ok(session_info(&c.request("session.create", config)?));
        }
        "session.fork" => {
            let p = required(input, "projectId")?;
            let id = required(input, "agentInstanceId")?;
            let projects = c.request("project.list", json!({}))?;
            if !items(&projects).iter().any(|v| v["id"] == p) {
                return Err("请重新选择可用项目。".into());
            }
            let title: String = str_at(input, "title").trim().chars().take(48).collect();
            let mut config = json!({
                "projectId": p,
                "agentInstanceId": id,
                "memberId": id,
                "title": if title.is_empty() { "分叉会话" } else { &title }
            });
            if let Some(src_sid) = input["sourceSessionId"].as_str().filter(|v| !v.is_empty())
                && let Ok(src) = session(c, p, src_sid)
            {
                for key in [
                    "connectionId",
                    "connectionRevision",
                    "model",
                    "reasoningEffort",
                    "antigravityEffortMode",
                    "serviceTier",
                    "permissionMode",
                    "executionMode",
                    "providerMode",
                    "approvalPolicy",
                    "sandboxMode",
                ] {
                    if !src[key].is_null() {
                        config[key] = src[key].clone();
                    }
                }
            }
            agent(c, p, id)?;
            return Ok(session_info(&c.request("session.create", config)?));
        }
        "project.add" => {
            return c.request(
                "project.add",
                json!({"rootPath":required(input,"rootPath")?,"name":input["name"]}),
            );
        }
        "panel" => return crate::panels::read(c, input),
        "panel.action" => return crate::panels::apply(c, input),
        _ => {}
    }
    let sid = required(input, "sessionId")?;
    match method {
        "open" => c.request("session.timeline.open", json!({"sessionId":sid})),
        "wait" => {
            let revision = input["revision"].as_u64().ok_or("无效会话版本")?;
            c.request(
                "session.timeline.wait",
                json!({"sessionId":sid,"revision":revision,"timeoutMs":5000}),
            )
        }
        "terminal.open" | "terminal.native" | "terminal.read" | "terminal.write"
        | "terminal.resize" | "terminal.close" => c.request(method, input.clone()),
        "inspector" => crate::panels::inspector(c, input, sid),
        "quota" => c.request("connection.quota", input["lookup"].clone()),
        "usage" => usage(c, sid),
        "compact" => {
            let commands = c.request("slashCommand.list", json!({"sessionId":sid}))?;
            let id = required(input, "commandId")?;
            if !items(&commands)
                .iter()
                .any(|v| v["id"] == id && compact_command(v))
            {
                return Err("该会话不支持压缩。".into());
            }
            c.request(
                "slashCommand.execute",
                json!({"sessionId":sid,"commandId":id}),
            )
        }
        "pending" => {
            let tasks = if let Some(run) = input["projectRunId"].as_str().filter(|v| !v.is_empty())
            {
                c.request("task.list", json!({"projectRunId":run}))
                    .unwrap_or_default()
            } else {
                Value::Null
            };
            let questions = c.request(
                "interaction.list",
                json!({"sessionId":sid,"status":"pending"}),
            )?;
            let approvals = c.request("approval.list", json!({"status":"pending"}))?;
            let approvals: Vec<_> = items(&approvals)
                .iter()
                .filter(|a| a["sessionId"] == sid)
                .collect();
            let context = c
                .request("metrics.get", json!({"view":"context","sessionId":sid}))
                .unwrap_or_default();
            let commands = c
                .request("slashCommand.list", json!({"sessionId":sid}))
                .unwrap_or_default();
            let compact = items(&commands)
                .iter()
                .find(|v| compact_command(v))
                .map(|v| &v["id"]);
            let names = items(&commands)
                .iter()
                .filter_map(|c| c["name"].as_str())
                .collect::<Vec<_>>();
            let follow_ups = c
                .request("session.followUp.list", json!({"sessionId":sid}))
                .unwrap_or_else(|_| json!([]));
            Ok(
                json!({"questions":questions,"approvals":approvals,"context":context,"compact":compact,"commands":names,"tasks":tasks,"followUps":follow_ups}),
            )
        }
        "followUp.cancel" => {
            let mid = required(input, "messageId")?;
            c.request(
                "session.followUp.cancel",
                json!({"sessionId": sid, "messageId": mid}),
            )
        }
        "followUp.steer" => {
            let mid = required(input, "messageId")?;
            c.request(
                "session.followUp.steer",
                json!({"sessionId": sid, "messageId": mid}),
            )
        }
        "cancel" => {
            let arg = json!({"runId":required(input,"runId")?});
            if c.request("run.get", arg.clone())?["sessionId"] != sid {
                return Err("会话已切换。".into());
            }
            c.request("run.cancel", arg)
        }
        "configureModel" | "send" => {
            let s = session(c, required(input, "projectId")?, sid)?;
            if team(&s) {
                return Err("请在团队中选择执行成员。".into());
            }
            if method == "configureModel" {
                let saved = cache.configure(c, s, &input["selection"], false, false)?;
                return Ok(session_info(&saved));
            }
            let text = str_at(input, "text");
            let mut body =
                json!({"messageId":required(input,"messageId")?,"sessionId":sid,"text":text});
            let attached =
                !items(&input["paths"]).is_empty() || !items(&input["images"]).is_empty();
            if !attached && text.trim().is_empty() {
                return Err("请输入消息或添加附件。".into());
            }
            if !items(&input["references"]).is_empty() {
                body["references"] = input["references"].clone();
            }
            if input["workflowRef"].is_object() {
                body["workflowRef"] = input["workflowRef"].clone();
            }
            if input["queue"] == true {
                if attached || input["selection"].is_object() {
                    return Err("当前队列不支持更换模型或附件，草稿已保留。".into());
                }
                body["mode"] = json!(if input["followUpMode"] == "steer" {
                    "steer"
                } else {
                    "queue"
                });
                if let Some(after_run_id) = input["afterRunId"]
                    .as_str()
                    .filter(|v| !v.trim().is_empty())
                {
                    body["afterRunId"] = json!(after_run_id);
                }
                return c.request("session.followUp", body);
            }
            body["attachments"] = prepare_files(root, input)?;
            if let Some(edit_id) = input["editMessageId"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
            {
                body["editMessageId"] = json!(edit_id);
            }
            if input["selection"].is_object() {
                cache.configure(c, s, &input["selection"], false, true)?;
            }
            c.request("session.send", body)
        }
        _ => Err("不支持的原生窗口操作。".into()),
    }
}

fn prepare_files(root: &Path, input: &Value) -> Result<Value> {
    use crate::attachment_files::{
        import_clipboard_attachment, prepare_attachment_paths, require_absolute,
    };
    let paths = items(&input["paths"])
        .iter()
        .map(|v| {
            let path = v.as_str().ok_or("附件路径无效")?;
            require_absolute(path)?;
            Ok(path.to_owned())
        })
        .collect::<Result<Vec<_>>>()?;
    let mut files = if paths.is_empty() {
        vec![]
    } else {
        prepare_attachment_paths(root, &paths)?
    };
    for image in items(&input["images"]) {
        let mime = required(image, "mime")?;
        let ext = match mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/bmp" => "bmp",
            _ => return Err("不支持该图片类型。".into()),
        };
        let bytes = STANDARD
            .decode(required(image, "bytes")?)
            .map_err(|_| "图片数据无效。")?;
        files.push(import_clipboard_attachment(
            root,
            &format!("clipboard.{ext}"),
            Some(mime),
            &bytes,
        )?);
    }
    Ok(json!(files))
}
