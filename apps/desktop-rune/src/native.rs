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
            "nativeWorkingDirectory",
            "worktreeBranch",
            "worktreeBaseBranch",
            "worktreeBaseCommit",
            "worktreeMerged",
            "arenaGroupId",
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
    let mut catalog = json!({});
    catalog["projects"] = Value::Array(groups);
    catalog["agents"] = Value::Array(agents);
    catalog["teams"] = Value::Array(teams);
    Ok(catalog)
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
            let sid = required(input, "sessionId")?;
            let cleanup_info = c
                .request("session.get", json!({"sessionId": sid}))
                .ok()
                .and_then(|res| {
                    let s = &res["session"];
                    let wt_path = str_at(s, "nativeWorkingDirectory").to_owned();
                    let wt_branch = str_at(s, "worktreeBranch").to_owned();
                    let pid = str_at(s, "projectId").to_owned();
                    if wt_branch.starts_with("nautilo/wt/") && !pid.is_empty() {
                        Some((pid, wt_path, wt_branch))
                    } else {
                        None
                    }
                });
            let deleted = c.request("session.delete", json!({"sessionId": sid}))?;
            if let Some((pid, wt_path, wt_branch)) = cleanup_info
                && let Ok(projects) = c.request("project.list", json!({}))
                && let Some(proj) = items(&projects).iter().find(|v| v["id"] == pid)
                && let Some(root_path) = proj["rootPath"].as_str().filter(|s| !s.is_empty())
            {
                remove_session_worktree(Path::new(root_path), &wt_path, &wt_branch);
            }
            return Ok(deleted);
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
            let Some(proj) = items(&projects).iter().find(|v| v["id"] == p) else {
                return Err("请重新选择可用项目。".into());
            };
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
            let mut created_wt: Option<(std::path::PathBuf, String, String)> = None;
            if input["useWorktree"] == true {
                let proj_root = required(proj, "rootPath")?;
                let proj_path = Path::new(proj_root);
                let (base_branch, head_commit) = git_repo_head(proj_path)?;
                let slug = short_uid("wt");
                let (wt_path, wt_branch) =
                    create_session_worktree(root, proj_path, &head_commit, &slug)?;
                config["nativeWorkingDirectory"] = json!(wt_path);
                config["worktreeBranch"] = json!(wt_branch);
                config["worktreeBaseBranch"] = json!(base_branch);
                config["worktreeBaseCommit"] = json!(head_commit);
                created_wt = Some((proj_path.to_path_buf(), wt_path, wt_branch));
            }
            match c.request("session.create", config) {
                Ok(created) => return Ok(session_info(&created)),
                Err(err) => {
                    if let Some((proj_path, wt_path, wt_branch)) = created_wt {
                        remove_session_worktree(&proj_path, &wt_path, &wt_branch);
                    }
                    return Err(err);
                }
            }
        }
        "arena.create" => return handle_arena_create(c, root, input),
        "session.handoff" => return handle_session_handoff(c, cache, input),
        "project.scripts" => return handle_project_scripts(input),
        "project.runScript" => return handle_project_run_script(input),
        "worktree.stats" => return handle_worktree_stats(input),
        "worktree.merge" => return handle_worktree_merge(c, input),
        "worktree.discard" => return handle_worktree_discard(c, input),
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

// ---------------------------------------------------------------------------
// Isolated Git Worktree & Multi-Agent Arena Helpers
// ---------------------------------------------------------------------------

fn short_uid(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}-{:x}", ts & 0x0fff_ffff, seq)
}

fn git_cmd(cwd: &Path, args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    cmd.current_dir(cwd)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn git_run(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = git_cmd(cwd, args)
        .output()
        .map_err(|e| format!("无法执行 git 命令：{e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("git {} 执行失败", args.first().copied().unwrap_or(""))
        })
    }
}

pub(crate) fn git_repo_head(project_root: &Path) -> Result<(String, String)> {
    let inside = git_run(project_root, &["rev-parse", "--is-inside-work-tree"])
        .map_err(|_| "当前项目不是 Git 仓库，无法使用独立 Worktree 模式。".to_owned())?;
    if inside != "true" {
        return Err("当前项目不是 Git 仓库，无法使用独立 Worktree 模式。".into());
    }
    let commit = git_run(project_root, &["rev-parse", "HEAD"])
        .map_err(|_| "该 Git 仓库尚未有任何提交记录，请先提交一次后再创建 Worktree。".to_owned())?;
    let branch = git_run(project_root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|_| "HEAD".into());
    Ok((branch, commit))
}

pub(crate) fn create_session_worktree(
    data_root: &Path,
    project_root: &Path,
    base_commit: &str,
    slug: &str,
) -> Result<(String, String)> {
    let base_dir = data_root.join("worktrees").join("sessions");
    std::fs::create_dir_all(&base_dir)
        .map_err(|e| format!("创建 Worktree 目录失败：{e}"))?;
    let wt_dir = base_dir.join(slug);
    let wt_path = wt_dir.to_string_lossy().into_owned();
    let branch = format!("nautilo/wt/{slug}");
    git_run(
        project_root,
        &["worktree", "add", "-b", &branch, &wt_path, base_commit],
    )
    .map_err(|e| format!("创建 Git Worktree 失败：{e}"))?;
    Ok((wt_path, branch))
}

pub(crate) fn remove_session_worktree(project_root: &Path, wt_path: &str, branch: &str) {
    if !wt_path.is_empty() {
        let _ = git_run(project_root, &["worktree", "remove", "--force", wt_path]);
        let p = Path::new(wt_path);
        if p.exists() {
            let _ = std::fs::remove_dir_all(p);
        }
        let _ = git_run(project_root, &["worktree", "prune"]);
    }
    // Strict guard: only delete branches created by Nautilo session worktrees.
    if branch.starts_with("nautilo/wt/") {
        let _ = git_run(project_root, &["branch", "-D", branch]);
    }
}

fn handle_arena_create(c: &impl Core, root: &Path, input: &Value) -> Result<Value> {
    let p = required(input, "projectId")?;
    let projects = c.request("project.list", json!({}))?;
    let Some(proj) = items(&projects).iter().find(|v| v["id"] == p) else {
        return Err("请重新选择可用项目。".into());
    };
    let proj_root = required(proj, "rootPath")?;
    let proj_path = Path::new(proj_root);

    let agent_ids: Vec<String> = items(&input["agentIds"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if agent_ids.len() < 2 || agent_ids.len() > 4 {
        return Err("多 Agent 对比请至少选择 2 个、最多 4 个已启用的 Harness。".into());
    }

    let prompt_text = str_at(input, "text");
    let attached = !items(&input["paths"]).is_empty() || !items(&input["images"]).is_empty();
    if !attached && prompt_text.trim().is_empty() {
        return Err("请输入任务内容或添加附件。".into());
    }

    let all_agents = c.request("agent.list", json!({"projectId": p}))?;
    let mut resolved_agents: Vec<(String, String)> = Vec::with_capacity(agent_ids.len());
    for aid in &agent_ids {
        let Some(found) = items(&all_agents)
            .iter()
            .find(|a| a["id"] == aid.as_str() && a["enabled"] == true)
        else {
            return Err("所选 Harness 中包含不可用项，请重新选择。".into());
        };
        let display = str_at(found, "displayName");
        resolved_agents.push((
            aid.clone(),
            if display.is_empty() {
                aid.clone()
            } else {
                display.to_owned()
            },
        ));
    }

    let attachments = prepare_files(root, input)?;
    let (base_branch, head_commit) = git_repo_head(proj_path)?;
    let arena_id = short_uid("arena");
    let raw_title: String = str_at(input, "title").trim().chars().take(34).collect();
    let base_title = if raw_title.is_empty() {
        prompt_text.trim().chars().take(34).collect::<String>()
    } else {
        raw_title
    };
    let base_title = if base_title.is_empty() {
        "多 Agent 对比".to_owned()
    } else {
        base_title
    };

    let mut created_sessions: Vec<Value> = Vec::new();
    let mut created_wts: Vec<(String, String)> = Vec::new();

    for (idx, (aid, display)) in resolved_agents.iter().enumerate() {
        let slug = format!("{}-{}", arena_id, idx + 1);
        let (wt_path, wt_branch) =
            match create_session_worktree(root, proj_path, &head_commit, &slug) {
                Ok(pair) => pair,
                Err(err) => {
                    for (wp, wb) in &created_wts {
                        remove_session_worktree(proj_path, wp, wb);
                    }
                    return Err(err);
                }
            };
        created_wts.push((wt_path.clone(), wt_branch.clone()));

        let title = format!("[{display}] {base_title}");
        let config = json!({
            "projectId": p,
            "agentInstanceId": aid,
            "memberId": aid,
            "title": title,
            "nativeWorkingDirectory": wt_path,
            "worktreeBranch": wt_branch,
            "worktreeBaseBranch": base_branch,
            "worktreeBaseCommit": head_commit,
            "arenaGroupId": arena_id,
        });
        let created = match c.request("session.create", config) {
            Ok(s) => s,
            Err(err) => {
                for (wp, wb) in &created_wts {
                    remove_session_worktree(proj_path, wp, wb);
                }
                return Err(err);
            }
        };
        let sid = str_at(&created, "id").to_owned();
        let mut send_body = json!({
            "messageId": opencode_kit::client::message_id(),
            "sessionId": sid,
            "text": prompt_text,
            "attachments": attachments,
        });
        if !items(&input["references"]).is_empty() {
            send_body["references"] = input["references"].clone();
        }
        if input["workflowRef"].is_object() {
            send_body["workflowRef"] = input["workflowRef"].clone();
        }
        // Dispatch immediately; even if one agent errors on launch, keep the arena sessions visible.
        let _ = c.request("session.send", send_body);
        created_sessions.push(session_info(&created));
    }

    Ok(json!({
        "arenaGroupId": arena_id,
        "sessions": created_sessions,
    }))
}

pub(crate) fn worktree_diff_stats(wt_path: &Path, base_commit: &str) -> Value {
    if !wt_path.exists() {
        return json!({
            "exists": false,
            "dirty": false,
            "totalFiles": 0,
            "additions": 0,
            "deletions": 0,
            "files": [],
        });
    }

    let status_out = git_run(wt_path, &["status", "--porcelain"]).unwrap_or_default();
    let dirty = !status_out.trim().is_empty();

    let mut file_map: HashMap<String, (u64, u64, String)> = HashMap::new();
    let diff_ref = if base_commit.trim().is_empty() {
        "HEAD"
    } else {
        base_commit.trim()
    };
    if let Ok(numstat) = git_run(wt_path, &["diff", "--numstat", diff_ref]) {
        for line in numstat.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 {
                let add = parts[0].parse::<u64>().unwrap_or(0);
                let del = parts[1].parse::<u64>().unwrap_or(0);
                let path = parts[2..].join("\t");
                let st = if del == 0 && add > 0 { "A" } else { "M" };
                file_map.insert(path, (add, del, st.into()));
            }
        }
    }

    // Include untracked files reported by git status --porcelain
    for line in status_out.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = &line[..2];
        let raw_path = line[3..].trim().trim_matches('"');
        if raw_path.is_empty() {
            continue;
        }
        if code == "??" {
            let full = wt_path.join(raw_path);
            let lines = if full.is_file()
                && full.metadata().map(|m| m.len()).unwrap_or(u64::MAX) <= 512 * 1024
            {
                std::fs::read_to_string(&full)
                    .map(|s| s.lines().count() as u64)
                    .unwrap_or(0)
            } else {
                0
            };
            file_map
                .entry(raw_path.to_owned())
                .or_insert((lines, 0, "?".into()));
        } else if code.contains('D') {
            file_map
                .entry(raw_path.to_owned())
                .and_modify(|e| e.2 = "D".into())
                .or_insert((0, 0, "D".into()));
        }
    }

    let mut files: Vec<Value> = file_map
        .into_iter()
        .map(|(path, (add, del, status))| {
            json!({
                "path": path,
                "add": add,
                "del": del,
                "status": status,
            })
        })
        .collect();
    files.sort_by(|a, b| str_at(a, "path").cmp(str_at(b, "path")));

    let additions: u64 = files.iter().filter_map(|f| f["add"].as_u64()).sum();
    let deletions: u64 = files.iter().filter_map(|f| f["del"].as_u64()).sum();

    json!({
        "exists": true,
        "dirty": dirty,
        "totalFiles": files.len(),
        "additions": additions,
        "deletions": deletions,
        "files": files,
    })
}

fn handle_worktree_stats(input: &Value) -> Result<Value> {
    let mut stats = serde_json::Map::new();
    for item in items(&input["targets"]) {
        let sid = str_at(item, "sessionId");
        let path = str_at(item, "path");
        let base_commit = str_at(item, "baseCommit");
        if sid.is_empty() || path.is_empty() {
            continue;
        }
        stats.insert(
            sid.to_owned(),
            worktree_diff_stats(Path::new(path), base_commit),
        );
    }
    Ok(json!({ "stats": Value::Object(stats) }))
}

fn handle_worktree_merge(c: &impl Core, input: &Value) -> Result<Value> {
    let p = required(input, "projectId")?;
    let sid = required(input, "sessionId")?;
    let projects = c.request("project.list", json!({}))?;
    let Some(proj) = items(&projects).iter().find(|v| v["id"] == p) else {
        return Err("找不到项目配置。".into());
    };
    let proj_root = required(proj, "rootPath")?;
    let proj_path = Path::new(proj_root);

    let s = session(c, p, sid)?;
    let wt_path = str_at(&s, "nativeWorkingDirectory").to_owned();
    let wt_branch = str_at(&s, "worktreeBranch").to_owned();
    let base_branch = str_at(&s, "worktreeBaseBranch").to_owned();
    if wt_path.is_empty() || wt_branch.is_empty() {
        return Err("该会话当前没有活跃的独立 Worktree。".into());
    }
    if !wt_branch.starts_with("nautilo/wt/") {
        return Err("安全保护：仅允许合并 Nautilo 自动创建的 Worktree 分支。".into());
    }

    // Ensure main working tree is clean before merging.
    let main_status = git_run(proj_path, &["status", "--porcelain"])?;
    if !main_status.trim().is_empty() {
        return Err("主工作区存在未提交改动，请先提交或暂存后再合并 Worktree。".into());
    }
    let current_branch = git_run(proj_path, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if !base_branch.is_empty() && base_branch != "HEAD" && current_branch != base_branch {
        return Err(format!(
            "主工作区当前分支为 {current_branch}，与创建时的源分支 {base_branch} 不一致，请先切回 {base_branch} 再合并。"
        ));
    }

    // Auto-commit any dirty changes inside the worktree onto its temporary branch.
    let wt_dir = Path::new(&wt_path);
    if wt_dir.exists() {
        let wt_status = git_run(wt_dir, &["status", "--porcelain"])?;
        if !wt_status.trim().is_empty() {
            git_run(wt_dir, &["add", "-A"])?;
            let title = str_at(&s, "title");
            let msg = if title.trim().is_empty() {
                "nautilo: worktree changes".to_owned()
            } else {
                format!("nautilo: {}", title.trim())
            };
            if git_run(wt_dir, &["commit", "-m", &msg]).is_err() {
                git_run(
                    wt_dir,
                    &[
                        "-c",
                        "user.name=Nautilo",
                        "-c",
                        "user.email=nautilo@local",
                        "commit",
                        "-m",
                        &msg,
                    ],
                )
                .map_err(|e| format!("提交 Worktree 改动失败：{e}"))?;
            }
        }
    }

    let ahead: u64 = git_run(
        proj_path,
        &["rev-list", "--count", &format!("HEAD..{wt_branch}")],
    )
    .ok()
    .and_then(|v| v.parse().ok())
    .unwrap_or(0);

    if ahead > 0 {
        if let Err(err) = git_run(proj_path, &["merge", "--no-edit", &wt_branch]) {
            let _ = git_run(proj_path, &["merge", "--abort"]);
            return Err(format!(
                "合并发生冲突，已自动中止合并并保留 Worktree（{err}）。"
            ));
        }
    }

    // Remove winner worktree & temporary branch
    remove_session_worktree(proj_path, &wt_path, &wt_branch);
    let mut s_upd = s.clone();
    s_upd["worktreeMerged"] = json!(true);
    s_upd["worktreeBranch"] = Value::Null;
    s_upd["nativeWorkingDirectory"] = Value::Null;
    let updated = c.request("session.upsert", s_upd)?;

    // Clean up any sibling arena worktrees if requested
    let mut cleaned = 0usize;
    for cid in items(&input["cleanupSessionIds"])
        .iter()
        .filter_map(Value::as_str)
    {
        if cid.is_empty() || cid == sid {
            continue;
        }
        if let Ok(mut other) = session(c, p, cid) {
            let owp = str_at(&other, "nativeWorkingDirectory").to_owned();
            let owb = str_at(&other, "worktreeBranch").to_owned();
            if !owp.is_empty() || !owb.is_empty() {
                remove_session_worktree(proj_path, &owp, &owb);
                other["worktreeMerged"] = json!(false);
                other["worktreeBranch"] = Value::Null;
                other["nativeWorkingDirectory"] = Value::Null;
                let _ = c.request("session.upsert", other);
                cleaned += 1;
            }
        }
    }

    Ok(json!({
        "merged": true,
        "commits": ahead,
        "branch": current_branch,
        "cleanedCount": cleaned,
        "session": session_info(&updated),
    }))
}

fn handle_worktree_discard(c: &impl Core, input: &Value) -> Result<Value> {
    let p = required(input, "projectId")?;
    let sid = required(input, "sessionId")?;
    let projects = c.request("project.list", json!({}))?;
    let Some(proj) = items(&projects).iter().find(|v| v["id"] == p) else {
        return Err("找不到项目配置。".into());
    };
    let proj_root = required(proj, "rootPath")?;
    let proj_path = Path::new(proj_root);

    let mut s = session(c, p, sid)?;
    let wt_path = str_at(&s, "nativeWorkingDirectory").to_owned();
    let wt_branch = str_at(&s, "worktreeBranch").to_owned();
    remove_session_worktree(proj_path, &wt_path, &wt_branch);

    s["worktreeMerged"] = json!(false);
    s["worktreeBranch"] = Value::Null;
    s["nativeWorkingDirectory"] = Value::Null;
    let updated = c.request("session.upsert", s)?;

    Ok(json!({
        "discarded": true,
        "session": session_info(&updated),
    }))
}

// ---------------------------------------------------------------------------
// Cross-Harness Session Handoff & Project Script Runner
// ---------------------------------------------------------------------------

fn handle_session_handoff(c: &impl Core, cache: &ModelCache, input: &Value) -> Result<Value> {
    let p = required(input, "projectId")?;
    let target_agent_id = required(input, "targetAgentId")?;
    let source_sid = required(input, "sourceSessionId")?;
    let projects = c.request("project.list", json!({}))?;
    let Some(proj) = items(&projects).iter().find(|v| v["id"] == p) else {
        return Err("找不到项目配置。".into());
    };
    let proj_root = str_at(proj, "rootPath");
    let src = session(c, p, source_sid)?;
    let target_agent = agent(c, p, target_agent_id)?;
    let target_name = str_at(&target_agent, "displayName");

    let keep_worktree = input["keepWorktree"] == true;
    let include_git = input["includeGit"] != false;
    let auto_send = input["autoSend"] == true;
    let extra_note = str_at(input, "note").trim();
    let conversation_excerpt = str_at(input, "excerpt").trim();

    let src_wt_path = str_at(&src, "nativeWorkingDirectory");
    let src_wt_branch = str_at(&src, "worktreeBranch");
    let effective_dir = if !src_wt_path.is_empty() && Path::new(src_wt_path).exists() {
        src_wt_path
    } else {
        proj_root
    };

    let mut git_section = String::new();
    if include_git && !effective_dir.is_empty() && Path::new(effective_dir).exists() {
        let dir = Path::new(effective_dir);
        let branch = git_run(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
        let status = git_run(dir, &["status", "--short"]).unwrap_or_default();
        let diff_stat = git_run(dir, &["diff", "--stat"]).unwrap_or_default();
        if !status.is_empty() || !diff_stat.is_empty() {
            git_section.push_str("## 当前工作区 Git 改动状态\n");
            if !branch.is_empty() {
                git_section.push_str(&format!("- 分支：`{branch}`\n"));
            }
            if !status.is_empty() {
                let capped: Vec<&str> = status.lines().take(30).collect();
                git_section.push_str("- 变更文件：\n```\n");
                git_section.push_str(&capped.join("\n"));
                git_section.push_str("\n```\n");
            }
            if !diff_stat.is_empty() {
                let capped: Vec<&str> = diff_stat.lines().take(25).collect();
                git_section.push_str("- Diff 统计：\n```\n");
                git_section.push_str(&capped.join("\n"));
                git_section.push_str("\n```\n");
            }
        }
    }

    let src_title = str_at(&src, "title").trim();
    let new_title = if src_title.is_empty() {
        format!("接力 · {target_name}")
    } else {
        let base: String = src_title.chars().take(36).collect();
        format!("接力 · {base}")
    };

    let mut config = json!({
        "projectId": p,
        "agentInstanceId": target_agent_id,
        "memberId": target_agent_id,
        "title": new_title,
    });
    if input["selection"].is_object() {
        config = cache.configure(c, config, &input["selection"], true, false)?;
    }
    if keep_worktree && !src_wt_path.is_empty() && !src_wt_branch.is_empty() {
        config["nativeWorkingDirectory"] = json!(src_wt_path);
        config["worktreeBranch"] = json!(src_wt_branch);
        if !src["worktreeBaseBranch"].is_null() {
            config["worktreeBaseBranch"] = src["worktreeBaseBranch"].clone();
        }
        if !src["worktreeBaseCommit"].is_null() {
            config["worktreeBaseCommit"] = src["worktreeBaseCommit"].clone();
        }
    }

    let created = c.request("session.create", config)?;
    let new_sid = str_at(&created, "id").to_owned();

    let mut prompt = String::from("你正在从另一个 Agent 会话无缝接力当前工程任务，请直接基于现有代码与上下文继续推进，无需重复已完成的工作。\n\n");
    if !conversation_excerpt.is_empty() {
        prompt.push_str("## 原会话关键上下文\n");
        prompt.push_str(conversation_excerpt);
        prompt.push_str("\n\n");
    }
    if !git_section.is_empty() {
        prompt.push_str(&git_section);
        prompt.push('\n');
    }
    if !extra_note.is_empty() {
        prompt.push_str("## 接下来需要你完成\n");
        prompt.push_str(extra_note);
        prompt.push('\n');
    } else {
        prompt.push_str("## 接下来需要你完成\n请先检查当前工作区改动与未完成事项，然后接着完成剩余开发与验证。\n");
    }

    if auto_send {
        let _ = c.request(
            "session.send",
            json!({
                "messageId": opencode_kit::client::message_id(),
                "sessionId": new_sid,
                "text": prompt,
                "attachments": [],
            }),
        );
    }

    Ok(json!({
        "session": session_info(&created),
        "prompt": if auto_send { "" } else { prompt.as_str() },
        "autoSent": auto_send,
        "targetName": target_name,
    }))
}

fn discover_project_scripts(dir: &Path) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut push_script = |label: String, cmd: String, kind: &str| {
        if seen.insert(cmd.clone()) {
            out.push(json!({
                "label": label,
                "command": cmd,
                "kind": kind,
            }));
        }
    };

    // 1. package.json scripts
    let pkg_path = dir.join("package.json");
    if pkg_path.is_file()
        && let Ok(raw) = std::fs::read_to_string(&pkg_path)
        && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
        && let Some(scripts) = parsed["scripts"].as_object()
    {
        let runner = if dir.join("pnpm-lock.yaml").exists() {
            "pnpm"
        } else if dir.join("yarn.lock").exists() {
            "yarn"
        } else if dir.join("bun.lockb").exists() || dir.join("bun.lock").exists() {
            "bun"
        } else {
            "npm"
        };
        let priority = [
            "test",
            "build",
            "typecheck",
            "check",
            "lint",
            "dev",
            "start",
            "format",
        ];
        let mut keys: Vec<&String> = scripts.keys().collect();
        keys.sort_by_key(|k| {
            let idx = priority
                .iter()
                .position(|p| *p == k.as_str())
                .unwrap_or(priority.len());
            (idx, k.as_str())
        });
        for k in keys.into_iter().take(12) {
            let cmd = if runner == "npm" {
                format!("npm run {k}")
            } else {
                format!("{runner} {k}")
            };
            push_script(k.clone(), cmd, "node");
        }
    }

    // 2. Cargo.toml (root or rust/ subdir)
    let cargo_root = dir.join("Cargo.toml").is_file();
    let cargo_sub = !cargo_root && dir.join("rust").join("Cargo.toml").is_file();
    if cargo_root {
        push_script("cargo test".into(), "cargo test".into(), "rust");
        push_script("cargo check".into(), "cargo check".into(), "rust");
        push_script("cargo build".into(), "cargo build".into(), "rust");
    } else if cargo_sub {
        push_script(
            "rust: cargo test".into(),
            "cargo test --manifest-path rust/Cargo.toml".into(),
            "rust",
        );
        push_script(
            "rust: cargo check".into(),
            "cargo check --manifest-path rust/Cargo.toml".into(),
            "rust",
        );
    }

    // 3. Python (pyproject.toml / pytest.ini)
    if dir.join("pyproject.toml").is_file() || dir.join("pytest.ini").is_file() {
        push_script("pytest".into(), "pytest".into(), "python");
        push_script("ruff check".into(), "ruff check .".into(), "python");
    }

    // 4. Go (go.mod)
    if dir.join("go.mod").is_file() {
        push_script("go test".into(), "go test ./...".into(), "go");
        push_script("go build".into(), "go build ./...".into(), "go");
    }

    // 5. Makefile
    let makefile = dir.join("Makefile");
    if makefile.is_file()
        && let Ok(raw) = std::fs::read_to_string(&makefile)
    {
        for line in raw.lines() {
            if let Some(target) = line.strip_suffix(':')
                && !target.is_empty()
                && !target.starts_with('.')
                && !target.starts_with('#')
                && !target.contains(' ')
                && !target.contains('\t')
                && !target.contains('$')
            {
                if matches!(target, "test" | "build" | "check" | "lint" | "dev" | "run") {
                    push_script(format!("make {target}"), format!("make {target}"), "make");
                }
            }
        }
    }

    out
}

fn handle_project_scripts(input: &Value) -> Result<Value> {
    let dir = required(input, "dir")?;
    let path = Path::new(dir);
    if !path.exists() {
        return Ok(json!({ "dir": dir, "scripts": [] }));
    }
    let scripts = discover_project_scripts(path);
    Ok(json!({
        "dir": dir,
        "scripts": scripts,
    }))
}

fn handle_project_run_script(input: &Value) -> Result<Value> {
    let dir = required(input, "dir")?;
    let command = required(input, "command")?.trim();
    let path = Path::new(dir);
    if !path.exists() {
        return Err("项目工作目录不存在。".into());
    }
    let started = Instant::now();

    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-lc", command]);
        c
    };
    cmd.current_dir(path);

    let output = cmd
        .output()
        .map_err(|e| format!("无法启动命令 `{command}`：{e}"))?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let code = output.status.code().unwrap_or(-1);
    let ok = output.status.success();

    let mut combined = String::new();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim_end());
    }

    // Keep trailing 120 lines / 16KB so UI stays snappy even for huge test runs
    let lines: Vec<&str> = combined.lines().collect();
    let tail = if lines.len() > 120 {
        format!(
            "...(已省略前 {} 行输出)...\n{}",
            lines.len() - 120,
            lines[lines.len() - 120..].join("\n")
        )
    } else {
        combined
    };

    Ok(json!({
        "dir": dir,
        "command": command,
        "ok": ok,
        "exitCode": code,
        "durationMs": elapsed_ms,
        "output": tail,
    }))
}
