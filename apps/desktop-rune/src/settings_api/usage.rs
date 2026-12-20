//! The renderer consumes the same accounting model as shared/usage-overview.ts.
//! Keep identity and sequence ordering intact when filtering cumulative snapshots.
use super::*;
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
const COUNTERS: [&str; 8] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cachedInputTokens",
    "cacheCreationInputTokens",
    "reasoningOutputTokens",
    "estimatedCost",
    "reportedCost",
];
fn delta(snapshot: &Value, previous: &Value) -> Option<Value> {
    if snapshot["inputTokensIncludesCache"] != previous["inputTokensIncludesCache"]
        || snapshot["currency"] != previous["currency"]
    {
        return None;
    }
    let mut measured = snapshot.clone();
    measured["usageScope"] = json!("turn");
    for k in COUNTERS {
        measured[k] = if matches!(k, "reportedCost" | "estimatedCost") {
            if let Some((x, y)) = snapshot[k].as_f64().zip(previous[k].as_f64()) {
                if x < y {
                    return None;
                }
                json!(x - y)
            } else {
                Value::Null
            }
        } else if let Some((x, y)) = snapshot[k].as_u64().zip(previous[k].as_u64()) {
            json!(x.checked_sub(y)?)
        } else {
            Value::Null
        }
    }
    Some(measured)
}
#[derive(Default)]
struct Bucket<'a> {
    totals: Value,
    sessions: HashSet<&'a str>,
}
fn add(dst: &mut Value, key: &str, value: u64) {
    dst[key] = json!(dst[key].as_u64().unwrap_or_default().saturating_add(value));
}
fn money(dst: &mut Value, k: &str, amount: f64) {
    dst[k] = json!(dst[k].as_f64().unwrap_or_default() + amount);
}
fn contribution(row: &mut Value, value: &Value) {
    for k in [
        "totalTokens",
        "inputTokens",
        "outputTokens",
        "cacheBase",
        "cacheRead",
        "cacheWriteTokens",
        "runs",
    ] {
        if let Some(n) = value[k].as_u64() {
            add(row, k, n)
        }
    }
    for k in ["cost", "reportedCost"] {
        if let Some(n) = value[k].as_f64() {
            money(row, k, n)
        }
    }
}
fn measure(source: &Value, u: &Value, model: &str, now: i64, baseline: bool) -> Value {
    let mut result = json!({});
    let count = |k: &str| u[k].as_u64();
    let input = count("inputTokens");
    let output = count("outputTokens");
    let cached = count("cachedInputTokens");
    let written = count("cacheCreationInputTokens");
    let prompt = match u["inputTokensIncludesCache"].as_bool() {
        Some(true) => input,
        Some(false) => input
            .zip(cached)
            .zip(written)
            .and_then(|((i, c), w)| i.checked_add(c)?.checked_add(w)),
        None => None,
    };
    let total = prompt
        .zip(output)
        .and_then(|(a, b)| a.checked_add(b))
        .or_else(|| count("totalTokens"));
    if let Some(n) = total {
        result["totalTokens"] = json!(n)
    }
    if let (Some(i), Some(o), Some(c)) = (prompt, output, cached)
        && i >= c.saturating_add(written.unwrap_or_default())
    {
        result["inputTokens"] = json!(i - c);
        result["cacheBase"] = json!(i);
        result["cacheRead"] = json!(c);
        result["outputTokens"] = json!(o);
    }
    if let Some(n) = written {
        result["cacheWriteTokens"] = json!(n)
    }
    if baseline {
        return result;
    }
    let usd = |key: &str| {
        u[key]
            .as_f64()
            .filter(|n| *n >= 0. && u["currency"] == "USD")
    };
    let manual = estimate_snapshot(u, &u["pricingSnapshot"])
        .or_else(|| estimate_snapshot(u, &source["customPricing"]));
    let price = manual
        .map(|v| (v, "configured"))
        .or_else(|| usd("estimatedCost").map(|v| (v, "estimated")))
        .or_else(|| {
            reference_rates(model, now)
                .and_then(|rates| estimate_snapshot(u, &rates))
                .map(|v| (v, "reference"))
        });
    if let Some((v, source)) = price {
        result["cost"] = json!(v);
        result["priceSource"] = json!(source)
    }
    if let Some(cost) = usd("reportedCost") {
        result["reportedCost"] = json!(cost)
    }
    result
}
pub(super) fn overview(rows: &Value, filters: &Value) -> Value {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let today = local_time(now).date();
    let period = str_at(filters, "period");
    let query = str_at(filters, "query").trim().to_lowercase();
    let include_children = filters["includeChildren"] != false;
    let harness_filter = str_at(filters, "harness");
    let hourly = period == "24h";
    let days = match period {
        "7d" => 7,
        "30d" => 30,
        _ => 0,
    };
    let all = days == 0 && !hourly;
    let inside = |stamp: Option<DateTime<Utc>>| {
        all || stamp.is_some_and(|t| {
            if hourly {
                t <= now && t >= now - TimeDelta::hours(24)
            } else {
                (0..days).contains(&(today - local_time(t).date()).num_days())
            }
        })
    };
    let floor = |t: chrono::NaiveDateTime| {
        t.date()
            .and_hms_opt(if hourly { t.hour() } else { 0 }, 0, 0)
            .unwrap()
    };
    let mut groups: BTreeMap<chrono::NaiveDateTime, Bucket<'_>> = BTreeMap::new();
    let mut ranks = HashMap::<&str, HashMap<&str, (&str, u64)>>::new();
    let mut unpriced = HashSet::new();
    let mut result = Vec::new();
    let mut sources = BTreeSet::new();
    let mut grouped = Vec::<Vec<&Value>>::new();
    let mut by_id = HashMap::new();
    let mut summary = json!({"runs":0});
    for r in items(rows) {
        let id = str_at(r, "sessionId");
        if !str_at(filters, "sessionId").is_empty() && id != str_at(filters, "sessionId") {
            continue;
        }
        for k in ["harness", "runHarness"] {
            let h = str_at(r, k);
            if !h.is_empty() {
                sources.insert(h);
            }
        }
        let i = *by_id.entry(id).or_insert_with(|| {
            grouped.push(Vec::new());
            grouped.len() - 1
        });
        grouped[i].push(r);
    }
    for mut list in grouped {
        let source = list[0];
        if !include_children && !str_at(source, "parentSessionId").is_empty() {
            continue;
        }
        let session_matches = query.is_empty()
            || [
                "title",
                "projectName",
                "instanceName",
                "harness",
                "currentModel",
            ]
            .into_iter()
            .any(|k| str_at(source, k).to_lowercase().contains(&query));
        let mut row = json!({"runs":0});
        for key in [
            "sessionId",
            "title",
            "projectId",
            "projectName",
            "harness",
            "updatedAt",
            "parentSessionId",
        ] {
            row[key] = source[key].clone();
        }
        row["model"] = source["currentModel"].clone();
        let mut prior = HashMap::new();
        let mut models = Vec::new();
        let mut harnesses = Vec::new();
        let mut price_sources = BTreeSet::new();
        list.sort_by_key(|v| v["sequence"].as_u64().unwrap_or_default());
        for r in list {
            if !r["runId"].is_string() && !r["usage"].is_object() {
                continue;
            }
            let stamp = str_at(r, "timestamp").parse::<DateTime<Utc>>().ok();
            let input = &r["usage"];
            // A changed identity starts a new series. A reset inside one series is a
            // fresh baseline but cannot contribute a second historical total.
            let mut baseline = false;
            let calculated;
            let value = match str_at(input, "usageScope") {
                "turn" => input,
                "session" if !str_at(input, "usageKey").is_empty() => {
                    let identity = (
                        str_at(input, "usageKey"),
                        str_at(input, "connectionId"),
                        input["connectionRevision"].as_u64(),
                        str_at(input, "agentInstanceId"),
                    );
                    let previous = prior.insert(identity, input);
                    calculated = previous.and_then(|prev| delta(input, prev));
                    baseline = calculated.is_none();
                    if baseline && previous.is_none() && all {
                        input
                    } else {
                        calculated.as_ref().unwrap_or(&Value::Null)
                    }
                }
                _ => &Value::Null,
            };
            let model = if baseline || input.is_null() {
                ""
            } else {
                str_at(r, "runModel")
            };
            let harness = r["runHarness"].as_str().unwrap_or(str_at(r, "harness"));
            if (!harness_filter.is_empty() && harness_filter != harness)
                || !inside(stamp)
                || (!session_matches && !model.to_lowercase().contains(&query))
            {
                continue;
            }
            if !models.contains(&model) {
                models.push(model);
            }
            if !harnesses.contains(&harness) {
                harnesses.push(harness);
            }
            let measured = measure(r, value, model, now.timestamp(), baseline);
            if let Some(src) = measured["priceSource"].as_str() {
                price_sources.insert(src.to_string());
            }
            contribution(&mut row, &measured);
            add(&mut row, "runs", 1);
            let total = measured["totalTokens"].as_u64();
            if !baseline
                && (total.is_some() || measured["cost"].is_number())
                && let Some(t) = stamp
            {
                let bucket = groups.entry(floor(local_time(t))).or_default();
                contribution(&mut bucket.totals, &measured);
                bucket.sessions.insert(str_at(source, "sessionId"));
            }
            let Some(n) = total else { continue };
            if measured["cost"].is_null() && measured["reportedCost"].is_null() && !model.is_empty()
            {
                unpriced.insert(model);
            }
            for (dim, id, name) in [
                ("model", model, model),
                ("harness", harness, harness),
                (
                    "projectName",
                    str_at(source, "projectId"),
                    str_at(source, "projectName"),
                ),
            ] {
                let entry = ranks.entry(dim).or_default().entry(id).or_insert((name, 0));
                entry.1 = entry.1.saturating_add(n);
            }
        }
        if row["runs"] == 0
            && ((source["runId"].is_string() && !all)
                || !session_matches
                || (!harness_filter.is_empty() && str_at(source, "harness") != harness_filter)
                || !inside(str_at(source, "updatedAt").parse().ok()))
        {
            continue;
        }
        if !row["model"].is_string() {
            row["model"] = json!(models.last())
        }
        row["models"] = json!(models);
        row["harnesses"] = json!(harnesses);
        row["costSource"] = if row["reportedCost"].is_number() {
            json!("reported")
        } else if price_sources.len() > 1 {
            json!("mixed")
        } else {
            json!(price_sources.first())
        };
        if row["totalTokens"].is_number() {
            add(&mut summary, "recorded", 1);
            if row["cost"].is_number() {
                add(&mut summary, "priced", 1)
            }
        }
        contribution(&mut summary, &row);
        result.push(row)
    }
    let mut overview =
        json!({"unpriced":unpriced.len(),"rows":null,"summary":summary,"harnesses":sources});
    overview["rows"] = Value::Array(result);
    if let (Some((&first, _)), Some((&last, _))) =
        (groups.first_key_value(), groups.last_key_value())
    {
        let (mut start, end) = if hourly {
            (
                floor(local_time(now - TimeDelta::hours(24))),
                floor(local_time(now)),
            )
        } else if days > 0 {
            (
                floor(local_time(now)) - TimeDelta::days(days - 1),
                floor(local_time(now)),
            )
        } else {
            (first, last)
        };
        let step = if hourly {
            TimeDelta::hours(1)
        } else {
            TimeDelta::days(1)
        };
        let mut buckets = Vec::new();
        while start <= end {
            let bucket = groups.remove(&start).unwrap_or_default();
            let mut point = bucket.totals;
            point["total"] = point["totalTokens"].clone();
            point["sessionsCount"] = json!(bucket.sessions.len());
            point["label"] = json!(
                start
                    .format(if hourly { "%H:%M" } else { "%-m/%-d" })
                    .to_string()
            );
            point["date"] = json!(
                start
                    .format(if hourly {
                        "%Y/%-m/%-d %H:%M"
                    } else {
                        "%Y/%-m/%-d"
                    })
                    .to_string()
            );
            buckets.push(point);
            let Some(next) = start.checked_add_signed(step) else {
                break;
            };
            start = next
        }
        overview["trend"] = Value::Array(buckets)
    }
    for (k, r) in ranks {
        let mut sorted = r.into_iter().collect::<Vec<_>>();
        sorted.sort_by_key(|(id, (_, n))| (std::cmp::Reverse(*n), *id));
        overview["rank"][k] = Value::Array(
            sorted
                .into_iter()
                .take(6)
                .map(|(id, (name, total))| json!({"id":id,"name":name,"total":total}))
                .collect(),
        )
    }
    overview
}
