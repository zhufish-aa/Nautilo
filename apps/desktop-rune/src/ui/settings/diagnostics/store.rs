//! In-memory equivalent of stores/service-diagnostics. Keep work and results
//! separate from the short-lived settings routes. Never run a probe on render.
use super::*;
use std::collections::VecDeque;

#[derive(Debug, PartialEq, Eq, Clone, Hash)]
pub(in crate::ui::settings) struct Target {
    mcp: bool,
    id: String,
    version: String,
}
impl Target {
    pub(in crate::ui::settings) fn for_row(row: &Value) -> Self {
        let mcp = row["kind"] == "mcp";
        Self {
            mcp,
            id: str_at(row, "id").into(),
            version: if mcp {
                str_at(row, "updatedAt").into()
            } else {
                row["revision"].as_u64().unwrap_or_default().to_string()
            },
        }
    }
    fn same(&self, row: &Value) -> bool {
        self.mcp == (row["kind"] == "mcp")
            && row["id"] == self.id
            && if self.mcp {
                self.version == str_at(row, "updatedAt")
            } else {
                self.version.parse::<u64>().ok() == row["revision"].as_u64()
            }
    }
}
#[derive(Default)]
pub(in crate::ui::settings) struct Store {
    recent: VecDeque<(Target, Value)>,
    active: HashMap<u64, (Target, f64)>,
    queue: VecDeque<Target>,
    batch: HashSet<Target>,
    total: usize,
}
impl Store {
    pub(in crate::ui::settings) fn result(&self, row: &Value) -> &Value {
        self.recent
            .iter()
            .rev()
            .find(|(key, _)| key.same(row))
            .map(|(_, v)| v)
            .unwrap_or(&Value::Null)
    }
    pub(in crate::ui::settings) fn checking(&self, row: &Value) -> bool {
        self.active.values().any(|(key, _)| key.same(row))
    }
    pub(in crate::ui::settings) fn progress(&self) -> Option<(usize, usize)> {
        (!self.batch.is_empty()).then(|| (self.total - self.batch.len(), self.total))
    }
    pub(in crate::ui::settings) fn record(&mut self, key: Target, report: Value) {
        self.recent.retain(|(existing, _)| *existing != key);
        self.recent.push_back((key, report));
        if self.recent.len() > 60 {
            self.recent.pop_front();
        }
    }
    fn enqueue(&mut self, key: Target, priority: bool) {
        if self.active.values().any(|(v, _)| v == &key) || self.queue.contains(&key) {
            return;
        }
        if priority {
            self.queue.push_front(key)
        } else {
            self.queue.push_back(key)
        }
    }
}
pub(in crate::ui::settings) fn batch(s: &mut Desktop, targets: Vec<Target>) {
    let checks = &mut s.settings.checks;
    if !checks.batch.is_empty() {
        return;
    }
    checks.total = targets.len();
    for key in targets {
        checks.batch.insert(key.clone());
        checks.enqueue(key, false)
    }
    pump(s)
}
pub(super) fn run(s: &mut Desktop, key: Target) {
    if key.mcp {
        s.settings.checks.enqueue(key, true);
        pump(s)
    } else if !s.settings.checks.active.values().any(|(k, _)| k == &key) {
        start(s, key)
    }
}
fn start(s: &mut Desktop, key: Target) {
    if s.headless || key.id.is_empty() {
        s.settings.checks.batch.remove(&key);
        return;
    }
    let (page, payload) = if key.mcp {
        ("mcp", json!({"capabilityId":key.id}))
    } else {
        (
            "accounts",
            json!({"connectionId":key.id,"revision":key.version.parse::<u64>().unwrap_or_default()}),
        )
    };
    let serial = s.counter + 1;
    s.settings.checks.active.insert(serial, (key, s.clock));
    s.command(
        Action::SettingsRead(serial, "diagnose", String::new(), 0),
        "settings",
        json!({"operation":"diagnose","page":page,"payload":payload,"sessionId":null}),
    );
}
fn pump(s: &mut Desktop) {
    while s
        .settings
        .checks
        .active
        .values()
        .filter(|(key, _)| key.mcp)
        .count()
        < 3
    {
        let Some(next) = s.settings.checks.queue.pop_front() else {
            break;
        };
        start(s, next)
    }
}
pub(in crate::ui::settings) fn reply(s: &mut Desktop, serial: u64, mut input: Value) -> bool {
    let m = &mut s.settings;
    let Some((key, started)) = m.checks.active.remove(&serial) else {
        return false;
    };
    m.checks.batch.remove(&key);
    let result = if let Some(error) = input["error"].as_str().filter(|s| !s.is_empty()) {
        json!({"subjectId":key.id,"configurationVersion":key.version,"scope":if key.mcp{"mcp_handshake"}else{"api_catalog"},"state":"failed","checkedAt":time_now(),"elapsedMs":((s.clock-started).max(0.)*1000.).round() as u64,
        "steps":[{"id":"configuration","state":"failed","code":"IPC_ERROR","message":error,"elapsedMs":0}]})
    } else {
        input["data"]["value"].take()
    };
    let visible = if key.mcp {
        m.page == "mcp"
    } else {
        m.page == "accounts" && key.same(&m.draft)
    };
    let update = visible && !key.mcp;
    if result.is_object()
        && result["subjectId"].as_str().is_none_or(|id| id == key.id)
        && result["configurationVersion"]
            .as_str()
            .is_none_or(|v| v == key.version)
    {
        m.checks.record(key, result);
    }
    pump(s);
    if update {
        connections::request_read(s, "accountDetail")
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_cache_is_versioned_and_bounded() {
        let mut checks = Store::default();
        let old = json!({"kind":"mcp","id":"shared","updatedAt":"1"});
        let new = json!({"kind":"mcp","id":"shared","updatedAt":"2"});
        let account = json!({"kind":"login","id":"shared","revision":1});
        let key = Target::for_row(&old);
        checks.enqueue(key.clone(), false);
        checks.enqueue(key.clone(), true);
        assert_eq!(checks.queue.len(), 1);
        checks.record(key.clone(), json!({"state":"passed"}));
        assert_eq!(checks.result(&old)["state"], "passed");
        assert!(checks.result(&new).is_null());
        assert!(checks.result(&account).is_null());
        checks.record(key, json!({"state":"failed"}));
        assert_eq!(checks.recent.len(), 1);
        for n in 2..62 {
            checks.record(
                Target::for_row(&json!({"id":"shared","kind":"login","revision":n})),
                json!({"state":"passed"}),
            );
        }
        assert_eq!(checks.recent.len(), 60);
        assert!(checks.result(&old).is_null());
    }
}
