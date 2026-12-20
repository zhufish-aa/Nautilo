use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::database::connection::db_fail;
use crate::errors::{invalid, CoreResult};

/// Same independent observations as renderer/lib/context-usage.ts. Only read
/// the active session, newest first, and never count dispatched child agents.
pub fn context(db: &Connection, input: &Value) -> CoreResult<Value> {
    let session = input["sessionId"].as_str().filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("sessionId", "A session is required"))?;
    let mut query = db.prepare(
        "SELECT json_extract(data,'$.payload') FROM runtime_events
         WHERE session_id=?1 AND json_extract(data,'$.type')='usage.updated'
           AND coalesce(json_extract(data,'$.payload.subagentDispatchId'),'')=''
         ORDER BY sequence DESC"
    ).map_err(db_fail)?;
    let mut rows = query.query([session]).map_err(db_fail)?;
    let mut result = json!({});
    while let Some(row) = rows.next().map_err(db_fail)? {
        let Ok(raw) = row.get::<_, String>(0) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
        let count = |key: &str| v[key].as_u64().filter(|n| *n <= 9_007_199_254_740_991);
        if result["contextUsed"].is_null() {
            if let Some(used) = count("contextUsed") {
                result["contextUsed"] = json!(used);
                if v["usageScope"] == "context" {
                    result["cachedInputTokens"] = json!(count("cachedInputTokens").filter(|n| *n <= used));
                }
            }
        }
        if result["contextWindow"].is_null() {
            result["contextWindow"] = json!(count("contextWindow").filter(|n| *n > 0));
        }
        if result["contextUsed"].is_number() && result["contextWindow"].is_number() { break; }
    }
    Ok(result)
}

pub fn read(db: &Connection, input: &Value) -> CoreResult<Value> {
    let mut query = db.prepare(include_str!("../../../../packages/schemas/src/usage-source.sql")).map_err(db_fail)?;
    let rows = query.query_map(params![
        input["projectId"].as_str().unwrap_or(""),
        input["sessionId"].as_str().unwrap_or("")
    ], |row| row.get::<_, String>(0)).map_err(db_fail)?;
    let rows = rows.map(|row| {
        serde_json::from_str::<Value>(&row.map_err(db_fail)?).map_err(|error| invalid("usage", &error.to_string()))
    }).collect::<CoreResult<Vec<_>>>()?;
    Ok(json!({ "rows": rows }))
}
