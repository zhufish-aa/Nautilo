//! The settings UI uses the same domain operations as the desktop settings stores.
//! Read models on the request worker. Never pass credential storage to the view.
use crate::{
    core::{Core, Result},
    timeline::{items, str_at},
};
use serde_json::{Value, json};
mod usage;
pub(crate) fn harness_profile(v: &Value) -> bool {
    v["providerOptions"]["configurationKind"] == "harness" || v["configurationKind"] == "harness"
}
pub(crate) fn option<'a>(v: &'a Value, k: &str) -> &'a Value {
    v["providerOptions"].get(k).unwrap_or(&v[k])
}
pub(crate) fn daemon(id: &str) -> &str {
    if id == "custom-cli" { "custom" } else { id }
}
pub(crate) fn harness_default(d: &Value, executable: &str) -> Value {
    let key = daemon(str_at(d, "providerId"));
    let id = if key == "custom" { "custom-cli" } else { key };
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let mut options = json!({"configurationKind":"harness","envPolicyId":"env-standard"});
    if let Some(mode) = d["permissionModes"][0]["value"].as_str() {
        options["permissionMode"] = json!(mode)
    }
    json!({"id":format!("harness-{id}"),"providerOptions":options,"displayName":d["name"],"providerId":key,"capabilities":d["capabilities"].as_array().cloned().unwrap_or_default(),"executable":executable,"baseArgs":[],"enabled":true,"status":"available","createdAt":now,"updatedAt":now})
}
fn probe(c: &impl Core, payload: &Value) -> Result<Value> {
    let id = daemon(str_at(payload, "providerId"));
    let mut result = c.request(
        "provider.detect",
        json!({"providerId":id,"executable":payload["executable"]}),
    )?;
    // Match agents.hydrate: create the native profile only after a usable CLI was detected.
    if payload["ensure"] == true && result["installed"] == true && result["compatible"] != false {
        let profiles = c.request("agent.list", json!({}))?;
        if let Some(current) = items(&profiles)
            .iter()
            .find(|a| daemon(str_at(a, "providerId")) == id && harness_profile(a))
        {
            result["profile"] = current.clone();
        } else if let Some(d) = items(&c.request("provider.catalog", json!({}))?)
            .iter()
            .find(|d| d["providerId"] == id)
        {
            let exe = result["executable"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| str_at(d, "defaultExecutable"));
            let agent = harness_default(d, exe);
            if !exe.is_empty() && !items(&profiles).iter().any(|a| a["id"] == agent["id"]) {
                match c.request("agent.upsert", agent) {
                    Ok(row) => {
                        result["profile"] = row;
                        result["created"] = json!(true)
                    }
                    Err(message) => result["profileError"] = json!(message),
                }
            }
        }
    }
    Ok(result)
}
fn list(c: &impl Core, page: &str, filters: &Value) -> Result<Value> {
    let get = |method| c.request(method, json!({}));
    let mut out = json!({});
    match page {
        "accounts" => {
            out["rows"] = get("connection.list")?;
            out["agents"] = get("agent.list")?;
        }
        "assistant" => {
            out["rows"] = get("connection.list")?;
            let mut saved = c.request("assistant.records", json!({"kind":"settings","limit":1}))?;
            if saved[0]["value"].is_object() {
                out["settings"] = saved[0]["value"].take()
            }
        }
        "agents" => {
            out["providers"] = get("provider.catalog")?;
            out["rows"] = get("agent.list")?;
            out["credentials"] = json!({});
            let profiles = items(&out["rows"])
                .iter()
                .filter(|a| harness_profile(a))
                .map(|a| a["id"].clone())
                .collect::<Vec<_>>();
            for id in profiles {
                if let Ok(status) = c.request("credential.status", json!({"agentInstanceId":id})) {
                    let id = id.as_str().unwrap_or_default();
                    let stored = status["stored"].clone();
                    out["credentials"][id] = stored;
                }
            }
            out["accounts"] = get("connection.list")?;
            out["capabilities"] = get("capability.list")?;
        }
        "skills" | "mcp" => {
            out["rows"] = get("capability.list")?;
            out["providers"] = get("provider.catalog")?;
            out["agents"] = get("agent.list")?;
        }
        "teams" => {
            out["rows"] = get("team.list")?;
            out["policies"] = get("policy.list")?;
            out["accounts"] = get("connection.list")?;
            out["agents"] = get("agent.list")?;
            out["providers"] = get("provider.catalog")?;
        }
        "plugins" => out["rows"] = get("plugin.list")?,
        "permissions" => out["rows"] = get("policy.list")?,
        "usage" => {
            let mut input = json!({"view":"usage"});
            if let Some(id) = filters["sessionId"].as_str().filter(|s| !s.is_empty()) {
                input["sessionId"] = json!(id);
            }
            let usage = c.request("metrics.get", input)?;
            out = usage::overview(&usage["rows"], filters);
        }
        "remote" => out = get("remote.status")?,
        "advanced" => {
            out["metrics"] = get("metrics.get")?;
            out["audit"] = c.request("audit.list", json!({"limit":12}))?;
            out["policies"] = get("policy.list")?;
            out["pendingApprovals"] = c.request("approval.list", json!({"status":"pending"}))?;
            out["recovery"] = get("recovery.list")?;
            if !items(&out["recovery"]).is_empty() {
                out["teams"] = get("team.list")?;
            }
        }
        _ => return Err("未找到该设置页".into()),
    }
    Ok(out)
}
// Keep in sync with desktop/src/shared/usage-reference-prices.ts.
fn reference_rates(model: &str, now: i64) -> Option<Value> {
    let model = model.to_ascii_lowercase();
    let id = match model.split_once('/') {
        Some((
            "openai" | "anthropic" | "google" | "deepseek" | "models" | "moonshot" | "kimi-code",
            tail,
        )) => tail,
        _ => &model,
    };
    let id = [10, 8]
        .into_iter()
        .find_map(|n| {
            let at = id.len().checked_sub(n + 1)?;
            let suffix = id.get(at..)?.strip_prefix('-')?;
            suffix
                .bytes()
                .enumerate()
                .all(|(i, c)| {
                    if n == 10 && (i == 4 || i == 7) {
                        c == b'-'
                    } else {
                        c.is_ascii_digit()
                    }
                })
                .then_some(&id[..at])
        })
        .unwrap_or(id);
    let [input, output, read, write] = match id {
        "gpt-6.2-astra" => [8., 40., 0.4, 10.],
        "gpt-6.2-sol" => [2., 10., 0.1, 2.5],
        "gpt-6.1-sol" => [2., 10., 0.1, 2.5],
        "gpt-6-luna" => [0.1, 0.5, 0.01, 0.125],
        "gpt-5.4" => [2.5, 15., 0.25, -1.],
        "gpt-5.4-mini" => [0.75, 4.5, 0.075, -1.],
        "claude-opus-4-8" => [5., 25., 0.5, 6.25],
        "claude-opus-4-6" => [5., 25., 0.5, 6.25],
        "claude-sonnet-4-6" => [3., 15., 0.3, 3.75],
        "claude-sonnet-4-5" => [3., 15., 0.3, 3.75],
        "claude-haiku-4-5" => [1., 5., 0.1, 1.25],
        "gemini-2.5-flash" => [0.3, 2.5, 0.03, -1.],
        "deepseek-flash" => [0.3, 1.2, 0.006, 0.3],
        "deepseek-v4.1-flash" => [0.3, 1.2, 0.006, 0.3],
        "kimi-k2-turbo" => [1.15, 8., 0.15, -1.],
        "kimi-k2-thinking-turbo" => [1.15, 8., 0.15, -1.],
        "gemini-3.8-flash" if now < 1_798_761_600 => [0.75, 3.75, 0.075, -1.],
        "gemini-3.8-flash" => [1.5, 7.5, 0.15, -1.],
        _ => return None,
    };
    Some(json!({"input":input,"output":output,"cacheRead":read,"cacheWrite":write}))
}
fn estimate_snapshot(u: &Value, rates: &Value) -> Option<f64> {
    if u["usageScope"] != "turn" || !rates.is_object() {
        return None;
    }
    let inclusive = u["inputTokensIncludesCache"].as_bool()?;
    let input = u["inputTokens"].as_u64()?;
    let output = u["outputTokens"].as_u64()?;
    let read = u["cachedInputTokens"]
        .as_u64()
        .or((inclusive && input == 0).then_some(0))?;
    let written = u["cacheCreationInputTokens"]
        .as_u64()
        .or(inclusive.then_some(0))?;
    let fresh = if inclusive {
        input.checked_sub(read)?.checked_sub(written)?
    } else {
        input
    };
    let mut total = 0.;
    for (key, n) in [
        ("input", fresh),
        ("output", output),
        ("cacheRead", read),
        ("cacheWrite", written),
    ] {
        if n > 0 {
            total += n as f64 * rates[key].as_f64().filter(|r| *r >= 0.)? / 1_000_000.;
        }
    }
    total.is_finite().then_some(total)
}

pub(crate) fn local_time(t: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime {
    #[cfg(windows)]
    {
        use chrono::{Datelike, NaiveDate, Timelike};
        use windows_sys::Win32::{
            Foundation::SYSTEMTIME, System::Time::SystemTimeToTzSpecificLocalTime,
        };
        let utc = SYSTEMTIME {
            wYear: t.year() as u16,
            wMonth: t.month() as u16,
            wDay: t.day() as u16,
            wDayOfWeek: 0,
            wHour: t.hour() as u16,
            wMinute: t.minute() as u16,
            wSecond: t.second() as u16,
            wMilliseconds: 0,
        };
        let mut local = utc;
        // SAFETY: The two SYSTEMTIME pointers are valid for the duration of the call.
        if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } != 0
            && let Some(value) =
                NaiveDate::from_ymd_opt(local.wYear.into(), local.wMonth.into(), local.wDay.into())
                    .and_then(|date| {
                        date.and_hms_opt(
                            local.wHour.into(),
                            local.wMinute.into(),
                            local.wSecond.into(),
                        )
                    })
        {
            return value;
        }
    }
    t.naive_utc()
}

#[cfg(test)]
fn summarize(rows: &Value, period: &str) -> Value {
    usage::overview(rows, &json!({"period":period}))
}
#[test]
fn settings_usage_counters() {
    let rows=[20,36,4,11].map(|n|json!({"sessionId":"s","usage":{"usageScope":"session","usageKey":"key","totalTokens":n}}));
    assert_eq!(
        summarize(&Value::Array(rows.to_vec()), "all")["rows"][0]["totalTokens"],
        43
    );
    let priced = json!([{"sessionId":"paid","runModel":"example","timestamp":"2025-01-01T00:00:00Z","customPricing":{"input":2,"output":10,"cacheRead":1},"usage":{"usageScope":"turn","currency":"USD","reportedCost":5,"inputTokens":1_000_000,"outputTokens":100_000,"cachedInputTokens":500_000,"inputTokensIncludesCache":true}}]);
    let all = summarize(&priced, "all");
    assert_eq!(all["rows"][0]["cost"], 2.5);
    assert_eq!(all["rows"][0]["reportedCost"], 5.);
    assert_eq!(all["trend"][0]["total"], 1_100_000);
    assert_eq!(all["rank"]["model"][0]["total"], 1_100_000);
    let mut missing = priced[0]["usage"].clone();
    missing["cachedInputTokens"] = Value::Null;
    assert_eq!(
        estimate_snapshot(&missing, &priced[0]["customPricing"]),
        None
    );
}

pub(crate) fn available(v: &Value) -> bool {
    v["enabled"] == true
        && if v["kind"] == "api" {
            v["hasCredential"] != false
        } else {
            v["harness"] != "antigravity" && v["accountGateway"] == true
        }
}
pub(crate) fn save_assistant(c: &(impl Core + ?Sized), v: &Value) -> Result<()> {
    if v["maxSteps"].as_u64().is_none_or(|v| v > 9007199254740991) {
        return Err("请输入 0 或正整数。".into());
    }
    let accounts = c.request("connection.list", json!({}))?;
    let account = items(&accounts)
        .iter()
        .find(|a| available(a) && a["id"] == v["connectionId"])
        .ok_or("请选择已启用的 API 连接或已开放模型调用的账号。")?;
    let catalog;
    let models = if account["kind"] == "login" && items(&account["models"]).is_empty() {
        catalog = c.request(
            "connection.models",
            json!({"connectionId":account["id"],"revision":account["revision"]}),
        )?;
        &catalog["models"]
    } else {
        &account["models"]
    };
    let model = items(models)
        .iter()
        .find(|m| m["enabled"] != false && m["id"] == v["model"])
        .ok_or("请选择这个连接下已启用的助手模型。")?;
    if v["reasoningEffort"].is_string()
        && v["reasoningEffort"] != model["defaultReasoningEffort"]
        && !items(&model["reasoningEfforts"]).contains(&v["reasoningEffort"])
    {
        return Err("所选推理强度不适用于这个模型。".into());
    }
    c.request(
        "assistant.save",
        json!({"kind":"settings","id":"settings","value":v}),
    )?;
    Ok(())
}
pub fn handle(c: &impl Core, v: &Value) -> Result<Value> {
    let page = str_at(v, "page");
    let op = str_at(v, "operation");
    let payload = &v["payload"];
    let call = |method| c.request(method, payload.clone());
    let result = match (page, op) {
        (_, "list") => None,
        ("usage", "logs") => {
            let mut cursor = String::new();
            let mut rows = Vec::new();
            loop {
                let mut input = json!({"limit":200});
                if let Some(id) = payload["sessionId"].as_str().filter(|s| !s.is_empty()) {
                    input["sessionId"] = json!(id)
                }
                if !cursor.is_empty() {
                    input["before"] = json!(cursor);
                }
                let mut page = c.request("requestLog.list", input)?;
                if let Value::Array(mut entries) = page["items"].take() {
                    rows.append(&mut entries)
                }
                let next = str_at(&page, "nextCursor");
                if next.is_empty() || next == cursor {
                    break;
                }
                cursor = next.to_owned();
            }
            let mut data =
                json!({"accounts":c.request("connection.list",json!({})).unwrap_or_default()});
            data["logs"] = Value::Array(rows);
            Some(data)
        }
        ("assistant", "save") => {
            save_assistant(c, payload)?;
            None
        }
        ("accounts" | "assistant", "models") => Some(call("connection.models")?),
        ("accounts", "scan") => Some(call("connection.scanNative")?),
        ("accounts", "accountDetail") => Some(call("connection.get")?),
        ("accounts", "accountQuota") => Some(call("connection.quota")?),
        ("accounts", "accountModels" | "manualModels") => Some(call("connection.models")?),
        ("accounts", "diagnose") => Some(call("connection.diagnose")?),
        ("accounts", "gateway") => {
            call("connection.gateway")?;
            None
        }
        ("accounts", "import") => Some(
            json!({"result":call("connection.importNative")?,"rows":c.request("connection.list",json!({}))?}),
        ),
        ("accounts", "save") => {
            call("connection.upsert")?;
            None
        }
        ("accounts", "delete") => {
            call("connection.remove")?;
            None
        }
        ("agents", "addHarness") => {
            crate::panels::apply(
                c,
                &json!({"action":"addHarness","id":payload["providerId"]}),
            )?;
            None
        }
        ("agents", "save") => {
            call("agent.upsert")?;
            None
        }
        ("agents", "detect") => Some(probe(c, payload)?),
        ("agents", "toggle") => Some(call("agent.upsert")?),
        ("agents", "harnessPlugins") => {
            let mut result = call("provider.harnessPlugins")?;
            if payload["operation"]["action"] != "list" {
                let mut input = payload.clone();
                input["operation"] = json!({"action":"list"});
                let mut inventory = c.request("provider.harnessPlugins", input)?;
                inventory["application"] = result["application"].take();
                result = inventory;
            }
            Some(result)
        }
        ("permissions", "evaluate") => Some(call("policy.evaluate")?),
        ("permissions", "save") => {
            call("policy.upsert")?;
            None
        }
        ("plugins", "toggle") => {
            call("plugin.setEnabled")?;
            None
        }
        ("plugins", "install") => {
            let installed = call("plugin.install")?;
            let mut data = list(c, page, payload)?;
            data["installed"] = installed;
            Some(data)
        }
        ("plugins", "delete") => {
            call("plugin.uninstall")?;
            None
        }
        ("plugins", "registry") => Some(call("plugin.registry")?),
        ("teams", "teamModels") => Some(call("connection.models")?),
        ("teams", "save") => {
            call("team.upsert")?;
            None
        }
        ("teams", "delete") => {
            call("team.remove")?;
            None
        }
        ("skills" | "mcp", "capBindings") => {
            let rows = c.request("capability.list", json!({}))?;
            let mut errors = Vec::new();
            let kind = if page == "mcp" { "mcp" } else { "skill" };
            // Read the newest copy before updating bindings. Do not bring back
            // dormant targets of a globally disabled legacy entry.
            for change in items(&payload["changes"]) {
                let Some(current) = items(&rows)
                    .iter()
                    .find(|v| v["id"] == change["id"] && v["kind"] == kind)
                else {
                    errors.push("条目已不存在".to_owned());
                    continue;
                };
                let mut item = current.clone();
                let mut active = if current["enabled"] == true {
                    items(&current["providerIds"]).to_vec()
                } else {
                    Vec::new()
                };
                for target in items(&change["targets"])
                    .iter()
                    .filter(|k| k.as_str().is_some_and(|v| !v.is_empty()))
                {
                    active.retain(|id| id != target);
                    if change["enabled"] == true {
                        active.push(target.clone())
                    }
                }
                item["enabled"] = json!(!active.is_empty());
                item["providerIds"] = Value::Array(active);
                if let Err(e) = c.request("capability.upsert", item) {
                    errors.push(e.to_string())
                }
            }
            let mut data = list(c, page, payload)?;
            data["errors"] = json!(errors);
            Some(data)
        }
        ("skills" | "mcp", "capParse") => Some(call("capability.parseImport")?),
        ("skills" | "mcp", "capScan") => Some(call("capability.scanSkills")?),
        ("skills" | "mcp", "capDiscover") => Some(call("capability.discoverMcp")?),
        ("skills" | "mcp", "capImport") => {
            let report = call("capability.importMany")?;
            Some(json!({"report":report,"rows":c.request("capability.list",json!({}))?}))
        }
        ("skills" | "mcp", "inventory") => Some(
            json!({"inventory":c.request("resource.inventory",json!({}))?,"history":c.request("resource.history",json!({}))?}),
        ),
        ("skills" | "mcp", "syncPreview" | "syncApply" | "syncUndo") => {
            let plan = call(match op {
                "syncPreview" => "resource.preview",
                "syncApply" => "resource.apply",
                _ => "resource.undo",
            })?;
            Some(json!({"plan":plan,"history":c.request("resource.history",json!({}))?}))
        }
        ("skills" | "mcp", "capFile") => {
            let path = std::path::Path::new(str_at(payload, "path"));
            if !matches!(
                path.extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_lowercase()
                    .as_str(),
                "json" | "md" | "markdown"
            ) {
                return Err("仅支持 Markdown 和 JSON 文件".into());
            }
            if path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("json"))
                && std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 2 * 1024 * 1024
            {
                return Err("JSON 文件不能超过 2 MB。".into());
            }
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            Some(
                json!({"text":String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}'),"fileName":path.file_name().unwrap_or_default().to_string_lossy()}),
            )
        }
        ("skills" | "mcp", "save") => {
            call("capability.upsert")?;
            None
        }
        ("skills" | "mcp", "delete") => {
            call("capability.remove")?;
            None
        }
        ("skills" | "mcp", "diagnose") => Some(call("capability.diagnose")?),
        ("remote", "remoteStatus") => Some(call("remote.status")?),
        ("remote", "relays") => Some(call("remote.relays")?),
        ("remote", "updateDevice") => {
            call("remote.updateDevice")?;
            None
        }
        ("remote", "toggleRemote") => Some(call("remote.configure")?),
        ("remote", "save") => {
            call("remote.configure")?;
            None
        }
        ("remote", "invite") => Some(call("remote.invite")?),
        ("remote", "revoke") => {
            call("remote.revoke")?;
            None
        }
        ("remote", "approve") => {
            call("remote.approve")?;
            None
        }
        ("remote", "reject") => {
            call("remote.reject")?;
            None
        }
        ("remote", "cancelInvite") => {
            call("remote.cancelInvite")?;
            None
        }
        ("remote", "diagnose") => Some(call("remote.diagnostics")?),
        ("advanced", "recover") => {
            call("orchestration.recover")?;
            None
        }
        ("advanced", "export") => Some(call("diagnostics.export")?),
        _ => return Err("不支持该设置操作".into()),
    };
    let mut out = json!({"operation":op});
    out["value"] = if let Some(result) = result {
        result
    } else {
        list(c, page, payload)?
    };
    Ok(out)
}
