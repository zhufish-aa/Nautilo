//! The list and the import preview must never display credentials. Only mask a copy.
use super::*;
pub(super) const MASK: &str = "••••••••";
fn secret(k: &str) -> bool {
    let name = k.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "credential",
        "authorization",
        "api_key",
        "api-key",
        "apikey",
        "cookie",
    ]
    .iter()
    .any(|f| name.contains(f))
}
fn looks_secret(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    [
        "bearer ",
        "bearer\t",
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "xoxb-",
        "xoxa-",
        "xoxp-",
        "xoxr-",
        "xoxs-",
        "aiza",
        "ya29.",
        "glpat-",
        "npm_",
    ]
    .iter()
    .any(|prefix| value.starts_with(prefix))
}
pub(super) fn sensitive(k: &str, v: &str) -> bool {
    !v.is_empty() && (secret(k) || looks_secret(v))
}
pub(super) fn url(value: &str) -> String {
    let Ok(mut u) = url::Url::parse(value) else {
        return if value.contains('@') || secret(value) {
            MASK.into()
        } else {
            value.into()
        };
    };
    if !u.username().is_empty() {
        let _ = u.set_username(MASK);
    }
    if u.password().is_some() {
        let _ = u.set_password(Some(MASK));
    }
    let pairs = u
        .query_pairs()
        .map(|(k, v)| {
            let v = if secret(&k) || looks_secret(&v) {
                MASK.to_owned()
            } else {
                v.into_owned()
            };
            (k.into_owned(), v)
        })
        .collect::<Vec<_>>();
    if !pairs.is_empty() {
        u.query_pairs_mut().clear().extend_pairs(pairs);
    }
    u.to_string()
}
fn safe(value: &str) -> String {
    if looks_secret(value) {
        MASK.into()
    } else if value.to_ascii_lowercase().starts_with("http://")
        || value.to_ascii_lowercase().starts_with("https://")
    {
        url(value)
    } else {
        value.into()
    }
}
pub(super) fn args(v: &Value) -> Vec<String> {
    let mut next = false;
    items(v)
        .iter()
        .filter_map(Value::as_str)
        .map(|a| {
            if next {
                next = false;
                return MASK.into();
            }
            if let Some((key, value)) = a.split_once('=')
                && (secret(key) || looks_secret(value))
            {
                return format!("{key}={MASK}");
            }
            if a.starts_with('-') && secret(a) {
                next = true;
                return a.into();
            }
            if let Some((key, value)) = a.split_once(':')
                && secret(key)
                && !value.is_empty()
            {
                return format!("{key}: {MASK}");
            }
            safe(a)
        })
        .collect()
}
pub(super) fn masked(v: &Value, name: &str) -> Value {
    match v {
        Value::String(x) => json!(if sensitive(name, x) {
            MASK.to_owned()
        } else {
            safe(x)
        }),
        Value::Array(_) if name == "args" => json!(args(v)),
        Value::Array(a) => Value::Array(a.iter().map(|i| masked(i, "")).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, i)| {
                    (
                        k.clone(),
                        if matches!(name, "env" | "headers")
                            && i.as_str().is_some_and(|v| !v.is_empty())
                        {
                            json!(MASK)
                        } else {
                            masked(i, k)
                        },
                    )
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}
pub(super) fn summary(mcp: &Value) -> String {
    if mcp["transport"] == "http" {
        url(str_at(mcp, "url"))
    } else {
        let mut pieces = vec![str_at(mcp, "command").to_string()];
        pieces.extend(args(&mcp["args"]));
        pieces.retain(|s| !s.is_empty());
        pieces.join(" ")
    }
}
pub(super) fn snippet(v: &Value) -> String {
    let mcp = &v["mcp"];
    let mut data = json!({});
    if http(v) {
        data["url"] = json!(url(str_at(mcp, "url")))
    } else {
        data["command"] = mcp["command"].clone();
        if !items(&mcp["args"]).is_empty() {
            data["args"] = json!(args(&mcp["args"]))
        }
        if !str_at(mcp, "cwd").is_empty() {
            data["cwd"] = mcp["cwd"].clone()
        }
    }
    let k = if http(v) { "headers" } else { "env" };
    if let Some(env) = mcp[k].as_object().filter(|o| !o.is_empty()) {
        data[k] = Value::Object(
            env.keys()
                .map(|k| (k.clone(), json!("<REDACTED>")))
                .collect(),
        )
    }
    serde_json::to_string_pretty(&json!({"mcpServers":{(name(v)):data}})).unwrap_or_default()
}
#[cfg(test)]
#[test]
fn settings_mcp_masks() {
    let v = json!({"name":"demo","mcp":{"command":"npx","args":["--token","demo-secret","--password=pass123","https://local/?apiKey=secret-query"],"env":{"KEY":"private-env"}}});
    for output in [masked(&v, "").to_string(), snippet(&v), summary(&v["mcp"])] {
        for secret in ["demo-secret", "pass123", "secret-query", "private-env"] {
            assert!(!output.contains(secret))
        }
    }
    assert_eq!(v["mcp"]["args"][1], "demo-secret")
}
