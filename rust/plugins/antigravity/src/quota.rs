//! Subscription entitlements are not inference. Ask the installed native CLI for its
//! structured status report; never read its credentials or create a model session.
use crate::config;
use agenthub_plugin_sdk::process::{self, ProcessEvent, ProcessRequest};
use serde_json::{json, Value};

fn field<'a>(v: &'a Value, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|k| v.get(*k).filter(|v| !v.is_null()))
}
fn string<'a>(v: &'a Value, names: &[&str]) -> Option<&'a str> {
    field(v, names)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn remaining<'a>(bucket: &'a Value, camel: &str, snake: &str) -> Option<&'a Value> {
    let inner = &bucket["remaining"];
    field(bucket, &[camel, snake]).or_else(|| field(inner, &[camel,snake]))
        .or_else(|| (inner["case"] == camel).then(|| inner.get("value")).flatten())
}
fn reset_time(value: &Value) -> Option<String> {
    if let Some(time) = value.as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()) {
        return Some(time.to_utc().to_rfc3339());
    }
    let n = value.as_i64().or_else(|| value.as_str()?.parse().ok())?;
    if n <= 0 { return None; }
    let t = if n < 100_000_000_000 { chrono::DateTime::from_timestamp(n, 0)? }
        else { chrono::DateTime::from_timestamp_millis(n)? };
    Some(t.to_rfc3339())
}
fn count(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => n.as_u64().map(|n| n.to_string()),
        Value::String(s) if !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_digit()) => Some(s.clone()),
        _ => None,
    }
}
fn parse(report: &Value) -> anyhow::Result<Value> {
    anyhow::ensure!(report["status"] == "SUCCESS" && report["command"]["name"] == "usage", "Antigravity did not return a successful quota report");
    let groups = report.pointer("/command/data/groups").and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Antigravity returned an unrecognized quota report"))?;
    let mut windows = vec![];
    let mut counts = vec![];
    for (index, group) in groups.iter().enumerate() {
        let group_name = string(group, &["displayName","display_name","name"]);
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            if bucket["disabled"] == true { continue; }
            let Some(id) = string(bucket, &["bucketId","bucket_id","id"]) else { continue };
            let title = string(bucket, &["displayName","display_name","name"]);
            let span = string(bucket, &["window"]).unwrap_or(id).to_ascii_lowercase().replace(['-', ' '], "_");
            let mins = match span.as_str() {
                "5h"|"five_hour"|"five_hours"|"session" => Some(300),
                "7d"|"seven_days"|"seven_day"|"week"|"weekly" => Some(10080),
                _ => None,
            };
            let mut row = json!({"id":format!("agy:{index}:{id}")});
            let labels = [group_name, if mins.is_none() { title.or(Some(id)) } else { None }].into_iter().flatten().collect::<Vec<_>>();
            if !labels.is_empty() { row["label"] = json!(labels.join(" · ")); }
            if let Some(m) = mins { row["windowMinutes"] = json!(m); }
            if let Some(t) = field(bucket, &["resetTime","reset_time"]).and_then(reset_time) { row["resetsAt"] = json!(t); }
            if let Some(f) = remaining(bucket,"remainingFraction","remaining_fraction").and_then(Value::as_f64).filter(|n| (0.0..=1.0).contains(n)) {
                row["usedPercent"] = json!(((1.0 - f) * 1e8).round() / 1e6);
                windows.push(row);
            } else if let Some(n) = remaining(bucket,"remainingCount","remaining_count").and_then(count) {
                row["remainingQuota"] = json!(n);
                counts.push(row);
            }
        }
    }
    let mut result = json!({"windows":windows});
    if !counts.is_empty() { result["counts"] = json!(counts); }
    if windows.is_empty() && counts.is_empty() { result["unavailableReason"] = json!("no_data"); }
    Ok(result)
}

pub async fn read(instance: &Value, context: &Value) -> anyhow::Result<Value> {
    anyhow::ensure!(instance.pointer("/providerOptions/accountGateway") != Some(&Value::Bool(true))
        && instance.pointer("/providerOptions/loginProfileDirectory").and_then(Value::as_str).is_none_or(str::is_empty),
        "Antigravity quota requires the native Google login");
    // 'usage' does not support Gemini API keys. Never silently show another identity's limits.
    let bound = instance.pointer("/providerOptions/nativeLogin") == Some(&Value::Bool(true));
    let env = &context["env"];
    let explicit_auth = ["GEMINI_API_KEY","GOOGLE_API_KEY","AGY_ADC_AUTH","GOOGLE_APPLICATION_CREDENTIALS","GOOGLE_GEMINI_BASE_URL"];
    if !bound && env.as_object().into_iter().flatten().any(|(key,v)| v.as_str().is_some_and(|s| !s.is_empty())
        && explicit_auth.iter().any(|k| key.eq_ignore_ascii_case(k))) {
        anyhow::bail!("Antigravity subscription quota is unavailable with this authentication method");
    }
    let mut plan = config::process_request(&json!({"instance":instance,"env":env,"cwd":context["cwd"]}))?;
    // Production process_request rejects all custom base arguments, so no prompt/extra flags can be inserted.
    let index = plan.args.iter().position(|a| a == "acp").ok_or_else(|| anyhow::anyhow!("Invalid native executable plan"))?;
    plan.args.truncate(index);
    plan.args.extend(["usage".into(),"--json".into()]);
    plan.timeout_ms = Some(12_000);
    plan.max_output_bytes = Some(512 * 1024);
    collect(plan).await
}

async fn collect(plan: ProcessRequest) -> anyhow::Result<Value> {
    let mut proc = process::start(&plan).map_err(|_| anyhow::anyhow!("Could not start Antigravity CLI"))?;
    proc.handle.end_stdin();
    let (mut stdout, mut stderr, mut code) = (String::new(), String::new(), None);
    while let Some(event) = proc.events.recv().await {
        match event {
            ProcessEvent::Stdout(s) => stdout.push_str(&s),
            ProcessEvent::Stderr(s) => stderr.push_str(&s),
            ProcessEvent::Exit { exit_code, .. } => code = exit_code,
            ProcessEvent::Timeout { .. } | ProcessEvent::Error(_) => anyhow::bail!("Antigravity quota command did not complete"),
        }
    }
    if code != Some(0) {
        let diagnostic = stderr.to_ascii_lowercase();
        if diagnostic.contains("unknown command") || diagnostic.contains("unknown flag") || diagnostic.contains("unrecognized command") {
            return Ok(json!({"windows":[],"unavailableReason":"unsupported_cli"}));
        }
        if diagnostic.contains("not logged in") || diagnostic.contains("not signed in") || diagnostic.contains("authentication required") {
            return Ok(json!({"windows":[],"unavailableReason":"sign_in"}));
        }
        anyhow::bail!("Antigravity quota command failed");
    }
    let report: Value = serde_json::from_str(&stdout).map_err(|_| anyhow::anyhow!("Antigravity returned invalid quota JSON"))?;
    parse(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn reads_official_usage_argv_with_native_environment_without_a_session() {
        let req = crate::tests::request("");
        let actual = read(&req["instance"], &json!({"env":req["env"]})).await.unwrap();
        assert_eq!(actual["windows"].as_array().unwrap().len(), 3);
        assert_eq!(actual["windows"][0]["usedPercent"], 35.0);
        assert_eq!(actual["windows"][0]["windowMinutes"], 300);
        assert_eq!(actual["windows"][1]["usedPercent"], 100.0);
        assert_eq!(actual["windows"][2]["usedPercent"], 0.0);
        assert_eq!(actual["counts"][0]["remainingQuota"], "28");
    }
    #[test]
    fn invalid_absent_or_disabled_metrics_are_never_a_balance() {
        assert!(parse(&json!({"usage":{"tokens":10}})).is_err());
        let report = json!({"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"buckets":[
            {"id":"x","remainingFraction":2},{"id":"y","disabled":true,"remainingFraction":0},{"id":"z"}
        ]}]}}});
        assert_eq!(parse(&report).unwrap(), json!({"windows":[],"unavailableReason":"no_data"}));
    }
}
