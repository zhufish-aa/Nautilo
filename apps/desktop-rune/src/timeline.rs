//! Adapter for the Nautilo append-only projection. Preserve the server order, even
//! when several events have the same timestamp or none, as in older CLI sessions.
use crate::timeline_model::{
    EventData, ProjectedEvent, TimelineEntry, TurnFileSummaryItem, antigravity_plan_projection,
    antigravity_tool_projection, build_timeline_entries_with_hidden, collect_turn_modified_files,
    project_block,
};
#[cfg(test)]
use opencode_kit::model::{Message, Transcript, parse_message};
#[cfg(not(test))]
use opencode_kit::model::Transcript;
#[cfg(test)]
use serde_json::{Value, json};
#[cfg(not(test))]
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn str_at<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub struct Timeline {
    pub talk: Transcript,
    pub provider_id: String,
    pub revision: u64,
    pub structural_version: u64,
    pub content_version: u64,
    pub todos: Vec<(String, bool)>,
    pub todo_items: Vec<(String, String)>, // (title, "done" | "in_progress" | "pending")
    pub(crate) blocks: Vec<Value>,
    pub(crate) projected: Vec<Option<ProjectedEvent>>,
    pub(crate) entries: Vec<TimelineEntry>,
    pub(crate) turn_files: HashMap<String, Vec<TurnFileSummaryItem>>,
    index: HashMap<String, usize>,
    pub(crate) turns: HashMap<String, Value>,
    active: HashSet<String>,
    folded: HashSet<String>,
    // Indices refer to the core projection. Filter only the messages shown by Rune.
    hidden: Vec<usize>,
}
fn named(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| str_at(v, k))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_owned()
}
#[cfg(test)]
fn render(session: &str, b: &Value) -> Message {
    let c = &b["content"];
    let id = format!("{session}:{}", str_at(b, "blockId"));
    let kind = str_at(b, "kind");
    let payload = &c["payload"];
    let result = &b["result"]["payload"];
    let mut body = named(c, &["text", "message", "summary"]);
    if matches!(kind, "user_prompt" | "user_append" | "legacy") {
        for file in items(&c["attachments"]) {
            body.push_str(&format!("\n📎 {}", str_at(file, "name")));
        }
        if kind != "legacy" || matches!(str_at(c, "sender"), "user" | "human") {
            return Message::User {
                id,
                text: body.into(),
            };
        }
    }
    let closed = b["sealed"] == true;
    let part = match kind {
        "thinking" => {
            json!({"type":"reasoning","text":body,"time":{"completed":closed.then_some(1)}})
        }
        "tool_call" | "late_result" => {
            let shell = payload["command"].is_string();
            let name = if shell {
                "shell"
            } else {
                payload["toolName"].as_str().unwrap_or("tool")
            };
            let output = named(result, &["outputSummary", "output", "message", "error"]);
            let status = match str_at(b, "status") {
                "failed" | "error" => "error",
                "running" => "running",
                "done" | "completed" => "completed",
                _ if closed => "completed",
                _ => "pending",
            };
            let input = if shell {
                json!({"command":payload["command"],"cwd":payload["cwd"]})
            } else {
                payload
                    .get("input")
                    .cloned()
                    .unwrap_or_else(|| json!({"description":payload["inputSummary"]}))
            };
            json!({"type":"tool","id":id,"name":name,"state":{"status":status,"input":input,
                "content":[{"type":"text","text":output}],"error":(status=="error").then_some(output)}})
        }
        _ => {
            if body.is_empty() {
                let event = str_at(c, "type");
                let label = match kind {
                    "interaction" => named(&payload["interaction"], &["title", "detail"]),
                    "approval" => named(payload, &["summary", "operation"]),
                    _ => named(
                        payload,
                        &[
                            "message", "text", "summary", "path", "title", "phase", "reason",
                        ],
                    ),
                };
                body = format!(
                    "{}  {}  {}",
                    if event.is_empty() { kind } else { event },
                    label,
                    str_at(b, "status")
                );
            }
            json!({"type":"text","text":body})
        }
    };
    // Parse one block at a time. parse_messages would sort unrelated, equal-time IDs.
    parse_message(&json!({"id":id,"type":"assistant","content":[part],
        "time":{"completed":closed.then_some(1)}}))
    .expect("known OpenCode assistant message")
}
// renderer/lib/todo-goal.ts: only recognized todo tool inputs replace the last complete list.
fn read_todos(b: &Value) -> Option<Vec<(String, String)>> {
    let p = &b["content"]["payload"];
    let name = str_at(p, "toolName")
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    if !matches!(
        name.as_str(),
        "todolist" | "todo_list" | "todowrite" | "todo_write" | "update_plan"
    ) {
        return None;
    }
    let raw = p.get("input").or_else(|| p.get("inputSummary"))?;
    let parsed: Value;
    let data = if let Some(raw) = raw.as_str() {
        parsed = serde_json::from_str(raw).ok()?;
        &parsed
    } else {
        raw
    };
    let root = data
        .get("arguments")
        .filter(|v| v.is_object())
        .unwrap_or(data);
    let values = ["todos", "plan", "tasks", "items"]
        .iter()
        .find_map(|k| root[*k].as_array())?;
    let list = values
        .iter()
        .filter_map(|v| {
            let name = named(v, &["title", "content", "step", "text", "description"]);
            if name.trim().is_empty() {
                return None;
            }
            let st = match str_at(v, "status").to_lowercase().as_str() {
                "done" | "completed" | "complete" | "finished" => "done",
                "in_progress" | "in-progress" | "running" | "active" => "in_progress",
                _ => "pending",
            };
            Some((name, st.to_owned()))
        })
        .collect::<Vec<_>>();
    (!list.is_empty()).then_some(list)
}
impl Timeline {
    #[cfg(test)]
    pub fn open(session: &str, page: Value) -> Option<Self> {
        Self::open_for(session, page, "")
    }
    pub fn open_for(session: &str, mut page: Value, provider: &str) -> Option<Self> {
        let revision = page["revision"].as_u64()?;
        let Value::Array(blocks) = page["blocks"].take() else {
            return None;
        };
        let Value::Array(turns) = page["turns"].take() else {
            return None;
        };
        let mut this = Self {
            talk: Transcript::new(session.to_owned(), vec![]),
            provider_id: provider.to_owned(),
            revision,
            structural_version: 1,
            content_version: 1,
            todos: vec![],
            todo_items: vec![],
            blocks: Vec::with_capacity(blocks.len()),
            projected: Vec::with_capacity(blocks.len()),
            entries: vec![],
            turn_files: HashMap::new(),
            index: HashMap::with_capacity(blocks.len()),
            turns: HashMap::with_capacity(turns.len()),
            active: HashSet::new(),
            folded: HashSet::new(),
            hidden: vec![],
        };
        for block in blocks {
            this.append(block)?
        }
        for turn in turns {
            this.turn(turn)?
        }
        this.rebuild_entries();
        this.talk.bump_structural_rev();
        Some(this)
    }
    pub fn set_provider(&mut self, provider: &str) {
        if self.provider_id == provider {
            return;
        }
        let was_antigravity = self.provider_id == "antigravity";
        self.provider_id = provider.to_owned();
        if was_antigravity == (provider == "antigravity") {
            return;
        }
        if self.provider_id != "antigravity" {
            self.projected = self.blocks.iter().map(project_block).collect();
        }
        self.rebuild_entries();
    }
    fn rebuild_entries(&mut self) {
        let mut hidden_plan_ids = HashSet::new();
        if self.provider_id == "antigravity" {
            antigravity_tool_projection(&self.blocks, &self.turns, &mut self.projected);
            let (hidden, latest) = antigravity_plan_projection(&self.projected);
            hidden_plan_ids = hidden;
            if let Some(items) = latest {
                self.set_todos(items);
            } else if !hidden_plan_ids.is_empty() {
                self.set_todos(vec![]);
            }
        }
        self.entries = build_timeline_entries_with_hidden(
            &self.blocks,
            &self.projected,
            &self.turns,
            &hidden_plan_ids,
        );
        self.turn_files = collect_turn_modified_files(&self.projected);
        self.structural_version = self.structural_version.wrapping_add(1);
    }
    fn set_todos(&mut self, list: Vec<(String, String)>) {
        self.todos = list
            .iter()
            .map(|(n, st)| (n.clone(), st == "done"))
            .collect();
        self.todo_items = list;
    }
    fn append(&mut self, b: Value) -> Option<()> {
        let key = b["blockId"].as_str()?;
        let seq = b["seq"].as_u64()?;
        if key.is_empty()
            || self.index.contains_key(key)
            || seq
                <= self
                    .blocks
                    .last()
                    .and_then(|v| v["seq"].as_u64())
                    .unwrap_or(0)
        {
            return None;
        }
        self.index.insert(key.to_owned(), self.blocks.len());
        #[cfg(test)]
        self.talk.messages.push(render(&self.talk.session, &b));
        if let Some(list) = read_todos(&b) {
            self.set_todos(list);
        }
        // Antigravity needs the entire turn to resolve late receipts. Its
        // projection is built once in rebuild_entries after this batch.
        if self.provider_id != "antigravity" {
            self.projected.push(project_block(&b));
        }
        self.blocks.push(b);
        Some(())
    }
    fn turn(&mut self, t: Value) -> Option<()> {
        let id = t["runId"].as_str()?;
        if t["status"] == "running" {
            self.active.insert(id.to_owned());
        } else {
            self.active.remove(id);
        }
        self.turns.insert(id.to_owned(), t);
        Some(())
    }
    pub fn prompt_turn(&self, id: &str) -> Option<&Value> {
        let key = id.strip_prefix(&self.talk.session)?.strip_prefix(':')?;
        let b = self.blocks.get(*self.index.get(key)?)?;
        if b["kind"] != "user_prompt" {
            return None;
        }
        self.turns.get(b["runId"].as_str()?)
    }
    pub fn commentary(&self, id: &str, last: bool) -> bool {
        let Some(key) = id
            .strip_prefix(&self.talk.session)
            .and_then(|x| x.strip_prefix(':'))
        else {
            return !last;
        };
        let Some(block) = self.index.get(key).and_then(|i| self.blocks.get(*i)) else {
            return !last;
        };
        if let Some(final_id) = self
            .turns
            .get(str_at(block, "runId"))
            .and_then(|t| t["finalBlockId"].as_str())
        {
            return final_id != key;
        }
        block["kind"] == "assistant_note" || !last
    }
    pub fn expanded(&self, run: &str) -> bool {
        !self.folded.contains(run)
    }
    pub fn toggle_process(&mut self, run: &str) {
        if !self.turns.contains_key(run) {
            return;
        }
        if !self.folded.remove(run) {
            self.folded.insert(run.to_owned());
        }
        self.rebuild();
    }
    fn rebuild(&mut self) {
        self.hidden.clear();
        #[cfg(test)]
        self.talk.messages.clear();
        // A missing finalBlockId in an older transcript must never hide the answer.
        let mut finals = HashMap::new();
        for b in &self.blocks {
            let run = str_at(b, "runId");
            if self.folded.contains(run) && b["kind"] == "assistant_text" {
                finals.insert(run, str_at(b, "blockId"));
            }
        }
        for (i, b) in self.blocks.iter().enumerate() {
            let run = str_at(b, "runId");
            if self.folded.contains(run)
                && matches!(
                    str_at(b, "kind"),
                    "assistant_note" | "thinking" | "assistant_text" | "tool_call" | "late_result"
                )
            {
                let final_id = self
                    .turns
                    .get(run)
                    .and_then(|turn| turn["finalBlockId"].as_str())
                    .filter(|key| self.index.contains_key(*key))
                    .or_else(|| finals.get(run).copied());
                if final_id != b["blockId"].as_str() {
                    self.hidden.push(i);
                    continue;
                }
            }
            #[cfg(test)]
            self.talk.messages.push(render(&self.talk.session, b));
        }
        self.talk.bump_structural_rev();
    }
    pub fn local_prompt(&self, message_id: &str) -> Option<String> {
        let block = self.blocks.iter().rev().find(|b| {
            matches!(str_at(b, "kind"), "user_prompt" | "user_append")
                && b["content"]["id"] == message_id
        })?;
        Some(format!(
            "{}:{}",
            self.talk.session,
            block["blockId"].as_str()?
        ))
    }
    pub fn active_run(&self) -> Option<&str> {
        self.active.iter().next().map(String::as_str)
    }
    pub fn status(&self) -> &str {
        if self.active_run().is_some() {
            return "running";
        }
        self.blocks
            .iter()
            .rev()
            .find_map(|b| self.turns.get(b["runId"].as_str()?))
            .map(|t| str_at(t, "status"))
            .unwrap_or("")
    }
    // None invalidates the entire projection. The caller drops it and requests
    // another snapshot without publishing or acknowledging a partially applied page.
    pub fn apply(&mut self, mut page: Value) -> Option<bool> {
        let rev = page["revision"].as_u64()?;
        if page["reset"] != false || rev < self.revision {
            return None;
        }
        if rev == self.revision {
            return Some(false);
        }
        let mut structural = false;
        let changes = page["changes"].as_array_mut()?;
        if changes.is_empty() {
            return None;
        }
        for change in changes {
            for op in change["operations"].as_array_mut()? {
                match str_at(op, "type") {
                    "block_created" => {
                        self.append(op["block"].take())?;
                        structural = true;
                    }
                    "block_updated" | "block_delta" => {
                        let idx = *self.index.get(op["blockId"].as_str()?)?;
                        let tail = idx + 1 == self.blocks.len();
                        let b = &mut self.blocks[idx];
                        if op["type"] == "block_delta" {
                            if !tail || b["sealed"] != false {
                                return None;
                            }
                            let delta = op["text"].as_str()?;
                            let Value::String(text) = &mut b["content"]["text"] else {
                                return None;
                            };
                            text.push_str(delta);
                            if let Some(ev) = self.projected.get_mut(idx).and_then(Option::as_mut) {
                                match &mut ev.data {
                                    EventData::Message { text, .. }
                                    | EventData::Reasoning { text, .. } => text.push_str(delta),
                                    _ => {}
                                }
                            }
                            #[cfg(test)]
                            {
                                let ty = if b["kind"] == "thinking" {
                                    "session.reasoning.delta"
                                } else {
                                    "session.text.delta"
                                };
                                let sid = &self.talk.session;
                                let data = json!({"sessionID":sid,"assistantMessageID":format!("{sid}:{}",str_at(b,"blockId")),"ordinal":0,"delta":delta});
                                if self.talk.apply(ty, &data, 0) {
                                    continue;
                                }
                            }
                            #[cfg(not(test))]
                            continue;
                        } else {
                            for k in ["sealed", "status", "result"] {
                                if !op[k].is_null() {
                                    b[k] = op[k].take();
                                }
                            }
                            if self.provider_id != "antigravity" {
                                self.projected[idx] = project_block(b);
                            }
                        }
                        let new_todos = if op["type"] == "block_updated"
                            && idx + 1 == self.index.len()
                        {
                            read_todos(b)
                        } else {
                            None
                        };
                        #[cfg(test)]
                        {
                            let before = self.hidden.partition_point(|i| *i < idx);
                            if self.hidden.get(before) != Some(&idx) {
                                self.talk.messages[idx - before] = render(&self.talk.session, b);
                            }
                        }
                        if let Some(list) = new_todos {
                            self.set_todos(list);
                        }
                        structural = true;
                    }
                    _ => return None,
                }
            }
            if !change["turn"].is_null() {
                let turn = change["turn"].take();
                structural = true;
                self.turn(turn)?
            }
        }
        self.content_version = self.content_version.wrapping_add(1);
        if structural {
            self.rebuild_entries();
        }
        if !self.folded.is_empty() && structural {
            self.rebuild()
        } else if structural {
            self.talk.bump_structural_rev()
        }
        self.revision = rev;
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline_model::ToolStatus;

    #[test]
    fn antigravity_batch_merges_late_receipts_without_changing_the_originals() {
        let page = json!({
            "revision": 1, "turns": [{"runId":"r","status":"running"}],
            "blocks": [{
                "seq":1,"blockId":"start","runId":"r","kind":"tool_call","status":"running",
                "content":{"type":"tool.started","payload":{"callId":"c","toolName":"read","inputSummary":"a.rs"}}
            }]
        });
        let mut t = Timeline::open_for("s", page, "antigravity").unwrap();
        let original = t.blocks[0].clone();
        let changes = json!({"revision":2, "reset":false, "changes":[{
            "operations":[
                {"type":"block_created","block":{"seq":2,"blockId":"late","runId":"r","kind":"late_result",
                    "status":"running","content":{"type":"tool.updated","payload":{"callId":"c"}}}},
                {"type":"block_updated","blockId":"late","sealed":true,"status":"done",
                    "result":{"type":"tool.finished","payload":{"callId":"c","outputSummary":"ok"}}},
                {"type":"block_created","block":{"seq":3,"blockId":"reply","runId":"r","kind":"assistant_text",
                    "sealed":false,"content":{"text":"内"}}},
                {"type":"block_delta","blockId":"reply","text":"存"}
            ]
        }]});
        assert_eq!(t.apply(changes), Some(true));
        assert_eq!(t.blocks[0], original);
        assert_eq!(t.projected.len(), 3);
        assert!(t.projected[1].is_none());
        assert!(matches!(&t.projected[0].as_ref().unwrap().data,
            EventData::ToolActivity { input, output, status: ToolStatus::Done, .. }
                if input.as_deref() == Some("a.rs") && output.as_deref() == Some("ok")));
        assert!(matches!(&t.projected[2].as_ref().unwrap().data,
            EventData::Message { text, .. } if text == "内存"));
        t.set_provider("codex");
        assert!(t.projected[1].is_some());
        t.set_provider("antigravity");
        assert!(t.projected[1].is_none());
    }
}
