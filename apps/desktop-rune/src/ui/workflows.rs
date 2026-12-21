//! Workflow Studio. Draft edits are local. Only a validated save publishes a new revision.
use super::{work::*, *};
use crate::{
    core::{Core, Native},
    str_at as st,
};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
};
mod canvas;
mod graph;
mod inspector;
mod library;
mod playback;
#[cfg(test)]
mod preview;
mod runs;
use graph::*;
pub struct Service {
    tx: Sender<(&'static str, u64, Value)>,
    rx: Receiver<(&'static str, u64, Value, Result<Value, String>)>,
}
impl Service {
    pub fn new(wake: Waker, core: Arc<Native>) -> Self {
        let (tx, q) = mpsc::channel::<(&'static str, u64, Value)>();
        let (out, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (op, serial, v) in q {
                let r = match op {
                    "draft" => {
                        let file = core.data.join("rune-workflows.json");
                        let tmp = core.data.join("rune-workflows.tmp");
                        std::fs::write(&tmp, v.to_string())
                            .and_then(|_| std::fs::rename(&tmp, &file))
                            .map(|_| Value::Null)
                            .map_err(|e| e.to_string())
                    }
                    "validate" | "apply" | "import" => {
                        core.request("workflow.validate", json!({"definition":v}))
                    }
                    "templates" | "list" | "save" | "archive" | "get" | "control" => {
                        core.request(&format!("workflow.{op}"), v.clone())
                    }
                    "approvals" => core.request("approval.list", json!({})),
                    "artifacts" => {
                        core.request("artifact.list", json!({"projectRunId":v["projectRunId"]}))
                    }
                    _ => Err("未知的流程操作".into()),
                };
                if out.send((op, serial, v, r)).is_err() {
                    break;
                }
                wake()
            }
        });
        Self { tx, rx }
    }
}
#[derive(Default)]
pub struct History {
    past: Vec<Value>,
    future: Vec<Value>,
    selected: String,
}
#[derive(Default)]
pub struct State {
    pub service: Option<Service>,
    pub lazy_service: Option<(Waker, Arc<Native>)>,
    pub draft: Value,
    pub templates: Vec<Value>,
    pub summaries: Vec<Value>,
    pub selected: String,
    pub run: Value,
    pub collapsed: bool,
    pub dialog: &'static str,
    pub tab: &'static str,
    id: String,
    drafts: Value,
    history: HashMap<String, History>,
    version: u64,
    ready: bool,
    dirty: bool,
    validate_at: Option<f64>,
    persist_at: Option<f64>,
    diagnostics: Vec<Value>,
    edits: HashMap<String, TextEdit>,
    invalid: HashMap<String, String>,
    last_edit: String,
    menu: String,
    expanded: HashSet<String>,
    popup: &'static str,
    error: String,
    note: String,
    note_until: f64,
    busy: bool,
    archive: Value,
    edge: Option<(usize, bool)>,
    link: Option<(String, String, bool)>,
    insert: Option<usize>,
    clipboard: Value,
    canvas: canvas::Camera,
    library_open: bool,
    width: f32,
    inspector_drawer: std::cell::Cell<bool>,
    inspector_open: bool,
    variable: usize,
    preview: bool,
    motion: playback::Playback,
    next_frame: f64,
    run_id: String,
    run_request: u64,
    run_at: f64,
    run_pending: bool,
    run_layout: Value,
    run_selection: String,
    instance: String,
    approvals: Value,
    artifact: Value,
    confirm: String,
    playback: Option<usize>,
    replaying: bool,
    projection: Vec<Value>,
}
impl State {
    pub fn ensure_service(&mut self) {
        if self.service.is_none()
            && let Some((wake, core)) = self.lazy_service.take()
        {
            self.service = Some(Service::new(wake, core));
        }
    }
    fn send(&self, op: &'static str, payload: Value) {
        if let Some(link) = &self.service {
            let _ = link.tx.send((
                op,
                if matches!(op, "get" | "control" | "artifacts" | "approvals") {
                    self.run_request
                } else {
                    self.version
                },
                payload,
            ));
        }
    }
    fn running(&self) -> bool {
        self.run.is_object()
    }
    fn def(&self) -> &Value {
        if self.running() {
            &self.run["definition"]
        } else {
            &self.draft["definition"]
        }
    }
    fn layout(&self) -> &Value {
        if self.running() {
            &self.run_layout
        } else {
            &self.draft["layout"]
        }
    }
    fn locked(&self) -> bool {
        self.running() || self.canvas.locked || self.preview
    }
    fn get(&self, k: &str) -> &str {
        self.edits
            .get(k)
            .map(|x| x.text.as_str())
            .unwrap_or_default()
    }
    fn reset_edit(&mut self) {
        self.edits.retain(|k, _| k == "library");
        self.invalid.clear();
        self.last_edit.clear();
        self.menu.clear();
    }
    fn select(&mut self, id: &str) {
        if id != self.selected || self.edge.is_some() {
            self.reset_edit();
            self.tab = "instructions";
            self.instance.clear()
        }
        self.selected = id.into();
        self.edge = None;
        self.popup = "";
        self.library_open = false;
        self.inspector_open = true;
        self.canvas.multi.clear()
    }
    fn select_edge(&mut self, i: usize, limit: bool) {
        self.select("");
        self.reset_edit();
        self.edge = Some((i, limit));
    }
    fn remember(&mut self) {
        if self.id.is_empty() || !self.draft.is_object() {
            return;
        }
        self.drafts[&self.id] = self.draft.clone();
        self.history.entry(self.id.clone()).or_default().selected = self.selected.clone();
    }
    fn persist(&mut self) {
        self.remember();
        self.persist_at = None;
        self.send("draft",json!({"drafts":self.drafts,"collapsed":self.collapsed,"width":self.width,"selected":self.id}))
    }
    fn switch(&mut self, id: &str, fresh: bool) {
        if self.busy {
            return;
        }
        self.remember();
        let saved = self.templates.iter().find(|v| v["id"] == id);
        let local = &self.drafts[id];
        let same = saved.is_none_or(|v| v["revision"] == local["revision"]);
        let next = if !fresh && same && valid(&local["definition"]) {
            local.clone()
        } else if let Some(t) = saved {
            json!({"definition":t["definition"],"revision":t["revision"],"layout":t["layout"]})
        } else {
            blank()
        };
        if fresh || !same {
            let h = self.history.entry(id.into()).or_default();
            h.future.clear();
            h.past.clear();
            if fresh && valid(&local["definition"]) {
                h.past.push(local.clone())
            }
        }
        self.id = id.into();
        self.draft = next;
        if !self.draft["layout"]["nodes"].is_object() {
            self.draft["layout"] = initial(&self.draft["definition"])
        }
        self.leave_run();
        self.reset_edit();
        self.dialog = "";
        self.error.clear();
        self.link = None;
        self.preview = false;
        self.canvas = Default::default();
        let selected = self
            .history
            .get(id)
            .map(|v| v.selected.clone())
            .filter(|s| node(self.def(), s).is_some())
            .unwrap_or_else(|| st(self.def(), "entry").into());
        self.select(&selected);
        self.inspector_open = false;
        self.tab = "instructions";
        self.changed(0.);
    }
    fn changed(&mut self, now: f64) {
        self.motion = Default::default();
        self.preview = false;
        self.version += 1;
        self.validate_at = Some(now + 0.22);
        self.persist_at = Some(now + 0.4);
        self.diagnostics = issues(self.def(), &Value::Null);
        self.dirty = self
            .templates
            .iter()
            .find(|v| v["id"] == self.id)
            .map(|v| {
                v["definition"] != self.draft["definition"] || v["layout"] != self.draft["layout"]
            })
            .unwrap_or_else(|| {
                self.history
                    .get(&self.id)
                    .is_some_and(|h| !h.past.is_empty())
                    || items(&self.def()["nodes"]).len() > 1
            })
    }
    fn checkpoint(&mut self, k: &str) {
        if k.is_empty() || self.last_edit != k {
            let hist = self.history.entry(self.id.clone()).or_default();
            if hist.past.len() >= 80 {
                hist.past.remove(0);
            }
            hist.past.push(self.draft.clone());
            hist.future.clear()
        }
        self.last_edit = k.to_owned();
    }
    fn change(&mut self, f: impl FnOnce(&mut Value)) {
        if self.locked() {
            return;
        }
        self.checkpoint("");
        f(&mut self.draft);
        self.reset_edit();
        self.changed(0.);
    }
    fn edit(&mut self, f: impl FnOnce(&mut Value)) {
        if let Some(i) = index(self.def(), &self.selected) {
            self.change(|d| f(&mut d["definition"]["nodes"][i]))
        }
    }
    fn undo(&mut self, redo: bool) {
        if self.locked() {
            return;
        }
        let h = self.history.entry(self.id.clone()).or_default();
        let (a, b) = if redo {
            (&mut h.future, &mut h.past)
        } else {
            (&mut h.past, &mut h.future)
        };
        if let Some(d) = a.pop() {
            b.push(std::mem::replace(&mut self.draft, d));
            self.reset_edit();
            self.edge = None;
            self.link = None;
            if node(self.def(), &self.selected).is_none() {
                self.selected = st(self.def(), "entry").to_owned()
            }
            self.changed(0.)
        }
    }
    fn arrange(&mut self) {
        self.change(|v| v["layout"] = initial(&v["definition"]));
        self.canvas.fit();
    }
    fn start(&mut self, i: usize) {
        let list: Value =
            serde_json::from_str(include_str!("../../assets/workflow-starters.json")).unwrap();
        self.change(|v| {
            let mut d = list[i].clone();
            d["id"] = v["definition"]["id"].clone();
            v["layout"] = initial(&d);
            v["definition"] = d
        });
        self.canvas.fit();
        self.select("main")
    }
    fn add(&mut self, k: &str, pos: (f32, f32)) {
        if self.locked() {
            return;
        }
        let source = self.link.take();
        let insert = self.insert.take();
        if k.starts_with('$') {
            if let Some((s, e, l)) = source {
                self.change(|v| {
                    connect(&mut v["definition"], &s, &e, k, l);
                });
                self.canvas.fit()
            }
            self.popup = "";
            return;
        }
        let n = if k == "paste" && self.clipboard.is_object() {
            let mut n = self.clipboard.clone();
            n["id"] = json!(new_id(st(&n, "kind")));
            n["name"] = json!(format!("{} 副本", st(&n, "name")));
            n
        } else {
            make(k, self.def())
        };
        let id = id_of(&n).to_owned();
        self.change(|v| {
            v["layout"]["nodes"][&id] = json!({"x":pos.0.round(),"y":pos.1.round()});
            let d = &mut v["definition"];
            d["nodes"].as_array_mut().unwrap().push(n);
            if let Some(i) = insert
                && d["edges"][i].is_object()
            {
                let old = st(&d["edges"][i], "to").to_string();
                d["edges"][i]["to"] = json!(id);
                connect(d, &id, "done", &old, false);
            } else if let Some((src, ex, limit)) = source {
                connect(d, &src, &ex, &id, limit);
            }
        });
        self.select(&id)
    }
    fn duplicate(&mut self) {
        if let Some(n) = node(self.def(), &self.selected).filter(|n| n["kind"] != "main") {
            self.clipboard = n.clone();
            let pt = &self.layout()["nodes"][&self.selected];
            self.add("paste", (float(pt, "x") + 28., float(pt, "y") + 94.))
        }
    }
    fn ids(&self) -> Vec<String> {
        if self.canvas.multi.is_empty() {
            vec![self.selected.clone()]
        } else {
            self.canvas.multi.clone()
        }
    }
    fn delete(&mut self) {
        if self.locked() {
            return;
        }
        if let Some((i, limit)) = self.edge {
            self.change(|v| {
                let edges = &mut v["definition"]["edges"];
                if limit {
                    remove(&mut edges[i], "maxTraversals");
                    remove(&mut edges[i], "onLimit")
                } else if i < items(edges).len() {
                    edges.as_array_mut().unwrap().remove(i);
                }
            });
        } else {
            let ids: Vec<_> = self
                .ids()
                .into_iter()
                .filter(|id| node(self.def(), id).is_some_and(|n| n["kind"] != "main"))
                .collect();
            if ids.is_empty() {
                return;
            }
            self.change(|v| {
                let d = &mut v["definition"];
                d["nodes"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|n| !ids.contains(&id_of(n).to_string()));
                d["edges"].as_array_mut().unwrap().retain(|e| {
                    !ids.iter()
                        .any(|id| e["from"][0] == *id || e["to"] == *id || e["onLimit"] == *id)
                });
                for id in &ids {
                    remove(&mut v["layout"]["nodes"], id)
                }
            });
        }
        self.select("");
        self.link = None
    }
    fn toggle_bypass(&mut self) {
        let ids = self.ids();
        self.change(|v| {
            let mut list: Vec<_> = v["definition"]["nodes"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .filter(|n| {
                    ids.iter().any(|id| n["id"] == *id)
                        && n["kind"] == "agent"
                        && items(&n["exits"]).len() == 1
                        && n["forEach"].is_null()
                })
                .collect();
            let on = list.iter().any(|n| n["bypass"] != true);
            for n in &mut list {
                if on {
                    n["bypass"] = json!(true)
                } else {
                    remove(n, "bypass")
                }
            }
        });
        self.popup = ""
    }
    fn save(&mut self) {
        if self.busy || self.locked() {
            return;
        }
        if let Some(e) = self.invalid.values().next() {
            self.error = e.clone();
            return;
        }
        let mut d = self.draft.clone();
        let name = st(&d["definition"], "name").trim();
        let title = if name.is_empty() {
            "未命名流程"
        } else {
            name
        }
        .to_string();
        d["name"] = json!(title);
        d["definition"]["name"] = json!(title);
        d["id"] = d["definition"]["id"].clone();
        self.error.clear();
        self.busy = true;
        self.send("save", d)
    }
    fn saved(&mut self, v: &Value, serial: u64) {
        let old = self.id.clone();
        let id = id_of(v).to_string();
        if serial == self.version {
            self.draft["definition"] = v["definition"].clone();
            self.reset_edit()
        }
        self.draft["revision"] = v["revision"].clone();
        self.templates.retain(|t| t["id"] != id);
        self.templates.insert(0, v.clone());
        let mut hist = self.history.remove(&old).unwrap_or_default();
        for list in [&mut hist.past, &mut hist.future] {
            list.retain(|d| d["definition"]["id"] == id);
            for d in list {
                d["revision"] = v["revision"].clone()
            }
        }
        self.history.insert(id.clone(), hist);
        remove(&mut self.drafts, &old);
        self.id = id;
        self.dirty =
            self.draft["definition"] != v["definition"] || self.draft["layout"] != v["layout"];
        self.persist();
        self.note = "流程已保存".into()
    }
    fn json_open(&mut self) {
        self.dialog = "json";
        self.error.clear();
        self.edits.insert(
            "json".into(),
            TextEdit::new(&serde_json::to_string_pretty(self.def()).unwrap_or_default()),
        );
    }
    fn apply(&mut self, op: &'static str, text: &str) {
        if self.locked() || self.busy {
            return;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(d) if valid(&d) => {
                self.busy = true;
                self.error.clear();
                self.send(op, d)
            }
            Ok(_) => self.error = "流程定义需要 schemaVersion、entry、nodes 和 edges。".into(),
            Err(e) => self.error = format!("JSON 格式错误 · {e}"),
        }
    }
    fn leave_run(&mut self) {
        if self.running() {
            // A pending control belongs to this run. Late results are discarded by run_request.
            self.busy = false;
        }
        self.run_request += 1;
        self.run_id.clear();
        self.run = Value::Null;
        self.playback = None;
        self.replaying = false;
        self.run_pending = false;
        self.projection.clear();
        if !self.run_selection.is_empty() {
            self.selected = std::mem::take(&mut self.run_selection)
        }
        self.canvas.fit();
        self.instance.clear();
        self.edge = None;
        self.tab = "instructions";
        self.reset_edit()
    }
}
fn float(v: &Value, k: &str) -> f32 {
    v[k].as_f64().unwrap_or(0.) as f32
}
pub fn open(s: &mut Desktop) {
    let m = &mut s.workflows;
    m.ensure_service();
    if m.id.is_empty() {
        let mut saved = s
            .preferences_dir
            .as_ref()
            .and_then(|p| std::fs::read(p.join("rune-workflows.json")).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or_default();
        m.drafts = saved["drafts"].take();
        m.collapsed = saved["collapsed"] == true;
        m.width = float(&saved, "width");
        if m.width < 310. {
            m.width = 352.
        }
        let id = st(&saved, "selected");
        m.switch(if id.is_empty() { "__new" } else { id }, false);
    }
    m.error.clear();
    m.send("templates", json!({}));
    m.send("list", json!({}));
}
pub fn inspect(s: &mut Desktop, id: &str) {
    let m = &mut s.workflows;
    m.ensure_service();
    if m.busy {
        return;
    }
    if m.run_id.is_empty() {
        m.run_selection = m.selected.clone()
    }
    m.run_request += 1;
    m.run_id = id.into();
    m.dialog = "";
    m.error.clear();
    m.run_pending = true;
    m.preview = false;
    m.motion = Default::default();
    m.playback = None;
    m.replaying = false;
    m.instance.clear();
    m.edge = None;
    m.menu.clear();
    m.send("get", json!({"runId":id}))
}
pub fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let visible = s.panel.page == "workflows" && !s.settings.visible();
    let m = &mut s.workflows;
    if m.id.is_empty() {
        return false;
    }
    let mut dirty = false;
    while let Some((op, serial, input, r)) = m.service.as_ref().and_then(|c| c.rx.try_recv().ok()) {
        if matches!(op, "control" | "get" | "artifacts" | "approvals") && serial != m.run_request {
            continue;
        }
        if matches!(op, "save" | "archive" | "apply" | "import" | "control") {
            m.busy = false
        }
        if matches!(op, "control" | "get") {
            m.run_pending = false;
            m.run_at = now + 2.
        }
        if op == "validate" && serial != m.version {
            continue;
        }
        dirty = true;
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                if op == "get" && m.run.is_null() {
                    m.run_id.clear()
                }
                m.error = if op == "save" && (e.contains("revision") || e.contains("changed")) {
                    "这个流程有更新的保存版本。重新打开后再保存。".into()
                } else {
                    e
                };
                continue;
            }
        };
        match op {
            "list" => m.summaries = items(&v).to_vec(),
            "templates" => {
                m.ready = true;
                m.templates = items(&v).to_vec();
                if m.id != "__new"
                    && !m.busy
                    && !m.running()
                    && let Some(t) = m.templates.iter().find(|t| t["id"] == m.id)
                {
                    if !valid(m.def())
                        || m.def()["id"] != m.id
                        || m.draft["revision"] != t["revision"] && !m.dirty
                    {
                        let id = m.id.clone();
                        m.switch(&id, false)
                    } else {
                        m.dirty = m.draft["definition"] != t["definition"]
                            || m.draft["layout"] != t["layout"]
                    }
                }
            }
            "validate" => m.diagnostics = issues(m.def(), &v),
            "apply" | "import" => {
                if serial != m.version {
                    m.error = "草稿已更改，请重新应用。".into();
                    continue;
                }
                if v["valid"] != true {
                    m.error = items(&v["issues"])
                        .iter()
                        .map(|e| st(e, "message"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    continue;
                }
                if op == "import" {
                    m.switch("__new", true)
                }
                let mut def = input;
                def["id"] = m.draft["definition"]["id"].clone();
                let entry = st(&def, "entry").to_string();
                m.change(|d| {
                    d["layout"] = initial(&def);
                    d["definition"] = def
                });
                m.diagnostics = issues(m.def(), &v);
                m.select(&entry);
                m.dialog = "";
                m.canvas.fit();
            }
            "save" => m.saved(&v, serial),
            "archive" => {
                let id = id_of(&input);
                m.templates.retain(|t| t["id"] != id);
                remove(&mut m.drafts, id);
                m.history.remove(id);
                if m.id == id {
                    m.id.clear();
                    m.switch("__new", false)
                }
                m.dialog = "";
                m.persist();
                m.note = "已从流程库移除".into()
            }
            "get" | "control" => m.observe(v, op == "control"),
            "approvals" => m.approvals = v,
            "artifacts" => {
                m.artifact = items(&v)
                    .iter()
                    .find(|x| x["id"] == input["id"])
                    .cloned()
                    .unwrap_or_default();
                if m.artifact.is_null() {
                    m.error = "未找到这份验收记录，请刷新后重试。".into()
                } else {
                    m.dialog = "artifact"
                }
            }
            _ => (),
        }
        if !m.note.is_empty() {
            m.note_until = now + 2.5
        }
    }
    if let Some(at) = m.persist_at {
        if now >= at {
            m.persist()
        } else {
            tx.wake_at(at)
        }
    }
    if !visible {
        return false;
    }
    if !m.note.is_empty() {
        if now >= m.note_until {
            m.note.clear();
            dirty = true
        } else {
            tx.wake_at(m.note_until)
        }
    }
    if !m.running()
        && let Some(at) = m.validate_at
    {
        if now >= at {
            m.validate_at = None;
            m.send("validate", m.def().clone())
        } else {
            tx.wake_at(at)
        }
    }
    if m.running() && !m.run_pending && !m.busy && !runs::terminal(st(&m.run, "status")) {
        if now >= m.run_at {
            m.run_pending = true;
            m.send("get", json!({"runId":m.run_id}))
        } else {
            tx.wake_at(m.run_at)
        }
    }
    if m.preview || m.replaying {
        if now >= m.next_frame {
            dirty = true;
            if m.preview {
                if let Some(next) = m.motion.advance(now, s.reduce_motion) {
                    m.next_frame = next;
                } else {
                    m.preview = false;
                }
            } else {
                let idx = m.playback.map_or(0, |i| i + 1);
                if idx >= items(&m.run["events"]).len() {
                    m.replaying = false
                } else {
                    m.seek(Some(idx))
                }
                m.next_frame = now + 0.72
            }
        }
        tx.wake_at(m.next_frame)
    }
    dirty
}
pub fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = &mut s.workflows;
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    let key = match &ev.key {
        Key::Text(t) => t.chars().next(),
        Key::Command(c) => Some(*c),
        _ => None,
    }
    .map(|c| c.to_ascii_lowercase());
    if ev.key == Key::Escape {
        if !m.menu.is_empty() {
            m.menu.clear()
        } else if !m.dialog.is_empty() {
            m.dialog = "";
            m.error.clear()
        } else if !m.popup.is_empty() || m.link.is_some() {
            m.popup = "";
            m.link = None;
            m.insert = None
        } else if m.library_open {
            m.library_open = false
        } else if m.inspector_open && m.inspector_drawer.get() {
            m.inspector_open = false;
        } else if m.motion.present() {
            m.motion = Default::default();
            m.preview = false
        } else if m.running() {
            m.leave_run()
        } else {
            m.select("");
            m.inspector_open = false
        }
        return true;
    }
    if !m.dialog.is_empty() {
        if ev.key == Key::Enter && m.dialog == "search" {
            library::first_match(m);
            return true;
        }
        return false;
    }
    if ctrl && key == Some('s') {
        m.save();
        return true;
    }
    if ctrl && key == Some('k') {
        m.search(tx);
        return true;
    }
    if tx.focused().is_some_and(|v| v.starts_with("wf-input-")) {
        return false;
    }
    if ctrl {
        match key {
            Some('z') => m.undo(ev.mods.shift),
            Some('y') => m.undo(true),
            Some('d') => m.duplicate(),
            Some('c') => {
                if let Some(n) = node(m.def(), &m.selected).filter(|v| v["kind"] != "main") {
                    m.clipboard = n.clone()
                }
            }
            Some('v') if m.clipboard.is_object() => m.add("paste", m.canvas.center()),
            _ => return false,
        }
        return true;
    }
    match key {
        Some('v') => m.canvas.mode = "",
        Some('h') => m.canvas.mode = "pan",
        Some('c') => m.canvas.mode = "connect",
        Some('f') => m.canvas.fit(),
        Some('0') => m.canvas.reset(),
        Some('+' | '=') => m.canvas.scale_by(1.2),
        Some('-') => m.canvas.scale_by(1. / 1.2),
        Some('m') => m.canvas.mini = !m.canvas.mini,
        Some('l') => m.canvas.locked = !m.canvas.locked,
        Some('?') => m.popup = if m.popup == "help" { "" } else { "help" },
        _ if matches!(ev.key, Key::Backspace | Key::Delete) => m.delete(),
        _ => return false,
    }
    true
}
impl State {
    fn search(&mut self, tx: &mut Tx) {
        self.dialog = "search";
        self.edits.remove("find");
        tx.focus("wf-input-find", false)
    }
}
fn standalone(m: &State, p: &Pal, k: &'static str, placeholder: &str, h: f32) -> El {
    let empty = TextEdit::new("");
    let field = opencode_ui::style::field(
        m.edits.get(k).unwrap_or(&empty),
        if k == "json" {
            font(12., 400.).lh(19.8)
        } else {
            NAV
        },
    )
    .key(format!("wf-input-{k}"))
    .label(placeholder.to_string())
    .placeholder(placeholder.to_string(), p.faint.alpha(0.7))
    .spellcheck(false)
    .selection_style(p.field_selection)
    .color(p.text)
    .on_edit(move |s: &mut Desktop| {
        s.workflows
            .edits
            .entry(k.into())
            .or_insert_with(|| TextEdit::new(""))
    });
    if k != "json" {
        field.single_line().grow(1.).min_w(0.).shrink().h(h)
    } else {
        col()
            .key("workflow-json-scroll")
            .grow(1.)
            .min_w(0.)
            .w(0.)
            .h(h)
            .scroll_xy()
            .clip_soft(0.)
            .child(
                field
                    .min_h(h)
                    .nowrap()
                    .read_only(m.locked())
                    .spans(library::json_spans(p, m.get(k))),
            )
    }
}
fn chrome(p: &Pal) -> Color {
    pair(p, 0xffffff, 0x15181e)
}
fn sub(p: &Pal) -> Color {
    pair(p, 0x667085, 0x98a2b3)
}
fn muted_label(p: &Pal, name: &str) -> El {
    label(name, SMALL, sub(p))
}
fn separator(p: &Pal) -> El {
    rune::hairline(p.border_muted).w_full()
}
fn divider(p: &Pal) -> El {
    el().size(1., 17.).fill(p.border)
}
fn strong(
    p: &Pal,
    key: &str,
    name: &str,
    glyph: &'static Icon,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let ink = pair(p, 0xffffff, 0x0a0c10);
    action(p, key, name, f)
        .fill(pair(p, 0x172033, 0xf3f6fa))
        .hover(pair(p, 0x273449, 0xe4eaf3))
        .px(12.)
        .child(icon(glyph, 14.).color(ink))
        .child(label(name, font(12., 560.), ink))
}
fn header(s: &Desktop, p: &Pal, w: f32, narrow: bool, issues: &[Value]) -> El {
    let m = &s.workflows;
    let d = m.def();
    let mut top = row()
        .w_full()
        .h(46.)
        .px(12.)
        .gap(6.)
        .center_y()
        .fill(chrome(p))
        .children(back(p, narrow));
    if w < 720. {
        top = top.child(tool(
            p,
            "toggle-inspector",
            "节点属性",
            &g::SETTINGS_2,
            |s, _| {
                let m = &mut s.workflows;
                m.library_open = false;
                m.inspector_open = !m.inspector_open;
            },
        ));
    }
    if m.running() {
        return runs::header(m, p, top, w);
    }
    top = top
        .child(tool(
            p,
            "library",
            "展开或收起流程库",
            if if w < 860. {
                !m.library_open
            } else {
                m.collapsed
            } {
                &g::PANEL_LEFT_OPEN
            } else {
                &g::PANEL_LEFT_CLOSE
            },
            move |s, _| {
                let m = &mut s.workflows;
                if w < 860. {
                    m.library_open = !m.library_open;
                    m.inspector_open = false;
                    return;
                }
                m.library_open = false;
                m.collapsed = !m.collapsed;
                m.persist();
                m.canvas.fit()
            },
        ))
        .child(divider(p));
    let input = inspector::field(m, p, "/definition/name", "流程名称", 26., false);
    top = top.child(
        row()
            .h(30.)
            .center_y()
            .min_w(58.)
            .shrink()
            .w(((st(d, "name").chars().count() + 1) as f32 * 14.)
                .clamp(106., if w > 1020. { 270. } else { 134. }))
            .child(input),
    );
    if w > 930. {
        top = top.child(muted_label(
            p,
            &format!(
                "{} 节点 · {} 连线",
                items(&d["nodes"]).len(),
                items(&d["edges"]).len()
            ),
        ))
    }
    let errors = issues.iter().filter(|i| i["warning"] != true).count();
    let (ink, title) = if errors > 0 {
        (p.danger, format!("{errors} 项错误"))
    } else if !issues.is_empty() {
        (p.warning, format!("{} 项提醒", issues.len()))
    } else {
        (p.success, "校验通过".into())
    };
    let first = issues.first().cloned();
    if w > 620. {
        top = top.child(
            action(p, "issues", &title, move |s, _| {
                s.workflows.issue(first.as_ref())
            })
            .child(el().size(6., 6.).radius(3.).fill(ink))
            .child(label(&title, SMALL, ink)),
        )
    }
    top = top.child(space());
    for (key, title, glyph) in [
        ("runs", "运行记录", &g::ACTIVITY),
        ("json", "流程定义", &g::BRACES),
        (
            "preview",
            if m.preview {
                "停止预览"
            } else {
                "预览动线"
            },
            if m.preview { &g::SQUARE } else { &g::PLAY },
        ),
    ] {
        let f = move |s: &mut Desktop, _: &mut Tx| {
            let m = &mut s.workflows;
            match key {
                "runs" => {
                    m.send("list", json!({}));
                    m.dialog = "runs"
                }
                "json" => m.json_open(),
                _ => {
                    m.preview = !m.preview;
                    m.motion = if m.preview {
                        playback::build(m.def())
                    } else {
                        Default::default()
                    };
                    m.next_frame = 0.
                }
            }
        };
        let mut b = if w < 745. {
            tool(p, key, title, glyph, f)
        } else {
            chip(p, key, title, Some(glyph), false, f)
        };
        if key == "runs" && !m.summaries.is_empty() && w > 850. {
            b = b.child(
                label(&m.summaries.len().to_string(), META, sub(p))
                    .px(4.)
                    .fill(p.hover)
                    .radius(5.),
            )
        }
        top = top.child(show(
            key != "preview" || !m.canvas.locked && !items(&d["edges"]).is_empty(),
            b,
        ))
    }
    top.child(show(
        !m.busy && !m.locked(),
        strong(p, "save", "保存", &g::SAVE, |s, _| s.workflows.save()).children(
            m.dirty
                .then(|| el().size(5., 5.).radius(3.).fill(Color::srgb(0x93c5fd))),
        ),
    ))
}
pub fn view(s: &Desktop, p: &Pal, w: f32, h: f32, narrow: bool) -> El {
    let m = &s.workflows;
    let issues = if m.running() {
        &[][..]
    } else {
        m.diagnostics.as_slice()
    };
    let lib = !m.running() && !m.collapsed && w >= 860.;
    let side = w >= 720.;
    m.inspector_drawer.set(!side);
    let panel = m
        .width
        .clamp(310., (w * 0.48).clamp(310., 620.))
        .min((w - 12.).max(100.));
    let cw = (w - if lib { 204. } else { 0. } - if side { panel } else { 0. }).max(100.);
    let mut root = col()
        .key("workflow-studio")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(chrome(p))
        .clip_soft(0.)
        .child(header(s, p, w, narrow, issues))
        .child(separator(p));
    let mut height = h - 47.;
    if !m.error.is_empty() && m.dialog.is_empty() {
        height -= 36.;
        root = root.child(
            row()
                .w_full()
                .h(36.)
                .px(12.)
                .center_y()
                .fill(p.danger.alpha(0.07))
                .child(
                    label(&m.error, SMALL, p.danger)
                        .help(m.error.clone())
                        .grow(1.),
                )
                .child(tool(p, "dismiss", "收起错误", &g::X, |s, _| {
                    s.workflows.error.clear()
                })),
        )
    }
    if m.running() {
        let (r, used) = runs::banner(m, p, root);
        root = r;
        height -= used
    }
    let mut grid = row().w_full().grow(1.).min_h(0.);
    if lib {
        grid = grid.child(library::view(s, p))
    }
    grid = grid.child(canvas::view(s, p, cw, height));
    let inspector = || {
        if m.running() {
            runs::inspector(s, p, panel)
        } else {
            inspector::view(s, p, panel, issues)
        }
    };
    if side {
        grid = grid.child(inspector())
    } else if m.inspector_open {
        grid = grid
            .child(
                scrim(|s, _| s.workflows.inspector_open = false).fill(Color::srgb(0).alpha(0.14)),
            )
            .child(inspector().pin(None, Some(0.), Some(0.), Some(0.)))
    }
    if !m.running() && w < 860. && m.library_open {
        grid = grid
            .child(scrim(|s, _| s.workflows.library_open = false))
            .child(
                library::view(s, p)
                    .absolute(0., 0.)
                    .box_shadow(shadow(p, 6., 24., 0.16, 0.4)),
            )
    }
    root = root.child(grid);
    if !m.note.is_empty() {
        root = root.child(
            row()
                .pin(Some(0.), Some(54.), Some(0.), None)
                .center()
                .inert()
                .child(
                    label(&m.note, NAV, p.success)
                        .px(14.)
                        .py(7.)
                        .fill(chrome(p))
                        .radius(9.)
                        .box_shadow(shadow(p, 4., 16., 0.11, 0.4)),
                ),
        )
    }
    if !m.dialog.is_empty() {
        root = root.child(library::dialog(s, p, w, h))
    }
    root
}
