//! The workspace assistant has a single journal and queue, independent of the selected chat.
//! Never hold a queue or automation lock during a model request.
pub(crate) mod automation;
mod context;
mod workers;
use crate::{
    core::{Core, Native, Result},
    items, settings_api, str_at as st,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};
pub use workers::activity;
pub fn now() -> chrono::DateTime<chrono::Utc> {
    std::time::SystemTime::now().into()
}
fn stamp() -> String {
    now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn clean(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null())
    }
    v
}
fn num(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or_default()
}
fn pick(v: &Value, keys: &[&str]) -> Value {
    let mut o = json!({});
    for k in keys {
        if !v[k].is_null() {
            o[k] = v[k].clone()
        }
    }
    o
}

#[derive(Default, Clone)]
pub struct Stream(Arc<Mutex<(String, String)>>);
impl Stream {
    pub fn append(&self, line: &str) {
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && v["event"] == "assistant.text"
        {
            let mut slot = self.0.lock().unwrap();
            if !slot.0.is_empty() && v["stepId"] == slot.0 {
                slot.1.push_str(st(&v, "text"))
            }
        }
    }
    fn start(&self, id: &str) {
        *self.0.lock().unwrap() = (id.into(), String::new())
    }
    pub fn read(&self, current: &mut String) -> bool {
        let slot = self.0.lock().unwrap();
        if *current == slot.1 {
            return false;
        }
        current.clone_from(&slot.1);
        true
    }
}

pub struct Service {
    sender: Sender<(&'static str, Value)>,
    pub events: Receiver<Value>,
    pub stream: Stream,
    closing: Arc<AtomicBool>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release)
    }
}
#[derive(Default)]
struct Queue {
    pending: VecDeque<Value>,
    running: String,
    stop: bool,
}
struct Hub {
    core: Arc<Native>,
    tx: Sender<Value>,
    wake: rune::Waker,
    closing: Arc<AtomicBool>,
    queue: Mutex<Queue>,
    automation: Mutex<()>,
}
impl Service {
    pub fn send(&self, op: &'static str, data: Value) {
        let _ = self.sender.send((op, data));
    }
    pub fn new(wake: rune::Waker, core: Arc<Native>) -> Self {
        let (tx, events) = mpsc::channel();
        let (sender, requests) = mpsc::channel::<(&'static str, Value)>();
        let closing = Arc::new(AtomicBool::new(false));
        let stream = core.stream.clone();
        let hub = Arc::new(Hub {
            core,
            tx,
            wake,
            closing: closing.clone(),
            queue: Default::default(),
            automation: Mutex::new(()),
        });
        thread::spawn(move || {
            if let Err(e) = hub.restore() {
                hub.error(e)
            }
            hub.pump();
            automation::start(&hub);
            for (op, v) in requests {
                if hub.closed() {
                    break;
                }
                if op == "auto" {
                    let h = hub.clone();
                    thread::spawn(move || match h.automate(&v) {
                        Ok(value) => {
                            h.emit(json!({"op":"auto","value":value,"type":v["type"],"id":v["id"]}))
                        }
                        Err(e) => h.emit(json!({"op":"autoError","error":e})),
                    });
                    continue;
                }
                let result = match op {
                    "submit" => hub.admit(&v).map(|_| {
                        hub.pump();
                        json!(true)
                    }),
                    "stop" => hub.stop(st(&v, "id")).map(|_| json!(true)),
                    "sessions" => hub.activity_page(&v),
                    "view" => hub.view(&v),
                    "config" => hub.config(&v),
                    _ => Err("未知操作".into()),
                };
                match result {
                    Ok(value) => hub.emit(json!({"op":op,"value":value,"request":v})),
                    Err(e) => hub.emit(json!({"op":op,"error":e,"request":v})),
                }
            }
        });
        Self {
            sender,
            events,
            stream,
            closing,
        }
    }
}
impl Hub {
    fn closed(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }
    fn emit(&self, v: Value) {
        if !self.closed() && self.tx.send(v).is_ok() {
            (self.wake)()
        }
    }
    fn error(&self, e: String) {
        self.emit(json!({"op":"error","error":e}))
    }
    fn stage(&self, id: &str, stage: &str) {
        self.emit(json!({"op":"stage","id":id,"stage":stage}))
    }
    fn call(&self, method: &str, v: Value) -> Result<Value> {
        self.core.request(method, clean(v))
    }
    fn records(&self, v: Value) -> Result<Value> {
        self.call("assistant.records", v)
    }
    fn one(&self, kind: &str) -> Result<Value> {
        Ok(self.records(json!({"kind":kind,"limit":1}))?[0]["value"].clone())
    }
    fn save(&self, kind: &str, v: &Value) -> Result<Value> {
        let id = if kind == "turn" { st(v, "id") } else { kind };
        let r = self.call("assistant.save", json!({"kind":kind,"id":id,"value":v}))?;
        if kind == "turn" {
            self.emit(json!({"op":"turn","row":{"value":v,"seq":r["seq"]}}))
        }
        Ok(r["seq"].clone())
    }
    fn guard(&self, id: &str) -> Result<()> {
        let q = self.queue.lock().unwrap();
        if self.closed() || q.running == id && q.stop {
            Err("已停止".into())
        } else {
            Ok(())
        }
    }
    fn restore(&self) -> Result<()> {
        let recent = self.records(json!({"kind":"turn","limit":40}))?;
        for mut row in items(&recent).iter().rev().cloned() {
            let turn = &mut row["value"];
            match st(turn, "status") {
                "running" => {
                    turn["status"] = json!("stopped");
                    turn["reply"] =
                        json!("助手运行已中断。可从派发记录打开会话，查看任务是否已送达。");
                    self.save("turn", turn)?;
                }
                "queued" => self.queue.lock().unwrap().pending.push_back(row),
                _ => (),
            }
        }
        Ok(())
    }
    fn view(&self, v: &Value) -> Result<Value> {
        let turns = self.records(json!({"kind":"turn","limit":20,"before":v["before"]}))?;
        let memory = self.one("memory")?;
        let receipts: Vec<_> = items(&turns)
            .iter()
            .flat_map(|r| items(&r["value"]["receipts"]))
            .filter(|r| !st(r, "task").is_empty() && r["delivery"] != "failed")
            .take(100)
            .map(workers::identity)
            .collect();
        let dispatches = if receipts.is_empty() {
            json!([])
        } else {
            self.call("assistant.dispatches", json!({"items":receipts}))?
        };
        Ok(json!({"turns":turns,"memoryAt":memory["at"],"dispatches":dispatches}))
    }
    fn config(&self, v: &Value) -> Result<Value> {
        let mut cfg = self.one("settings")?;
        if cfg.is_null() {
            cfg = json!({"connectionId":"","model":"","maxSteps":0})
        }
        if v["effort"].is_string() {
            cfg["reasoningEffort"] = v["effort"].clone();
            settings_api::save_assistant(self.core.as_ref(), &cfg)?;
        }
        let model = if st(&cfg, "model").is_empty() {
            Value::Null
        } else {
            self.model(&cfg)?
        };
        Ok(json!({"settings":cfg,"model":model}))
    }
    fn model(&self, cfg: &Value) -> Result<Value> {
        let accounts = self.call("connection.list", json!({}))?;
        let c = items(&accounts)
            .iter()
            .find(|c| c["id"] == cfg["connectionId"] && settings_api::available(c))
            .ok_or("请先在设置中配置助手模型。")?;
        let catalog;
        let models = if c["kind"] == "login" && items(&c["models"]).is_empty() {
            catalog = self.call(
                "connection.models",
                json!({"connectionId":c["id"],"revision":c["revision"]}),
            )?;
            &catalog["models"]
        } else {
            &c["models"]
        };
        items(models)
            .iter()
            .find(|m| m["id"] == cfg["model"] && m["enabled"] != false)
            .cloned()
            .ok_or("所选助手模型已不可用，请重新选择。".into())
    }
    fn admit(&self, v: &Value) -> Result<()> {
        let (text, id) = (st(v, "text").trim(), st(v, "id"));
        if text.is_empty() || text.chars().count() > 16000 || !id.starts_with("turn_") {
            return Err("请输入 1 至 16000 字的指令。".into());
        }
        if self.records(json!({"kind":"turn","id":id,"limit":1}))?[0]["value"]["id"] == id {
            return Ok(());
        }
        if st(&self.one("settings")?, "model").is_empty() {
            return Err("请先在设置中配置助手模型。".into());
        }
        if self.queue.lock().unwrap().pending.len() >= 12 {
            return Err("待处理的指令已满。".into());
        }
        let turn = json!({"id":id,"at":stamp(),"text":text,"status":"queued","receipts":[]});
        let seq = self.save("turn", &turn)?;
        self.queue
            .lock()
            .unwrap()
            .pending
            .push_back(json!({"seq":seq,"value":turn}));
        Ok(())
    }
    fn stop(&self, id: &str) -> Result<()> {
        let mut q = self.queue.lock().unwrap();
        if q.running == id {
            q.stop = true;
            self.stage(id, "stopping")
        } else if let Some(i) = q.pending.iter().position(|r| r["value"]["id"] == id) {
            let mut turn = q.pending[i]["value"].clone();
            turn["status"] = json!("stopped");
            self.save("turn", &turn)?;
            q.pending.remove(i);
        }
        Ok(())
    }
    fn pump(self: &Arc<Self>) {
        let mut q = self.queue.lock().unwrap();
        if self.closed() || !q.running.is_empty() || q.pending.is_empty() {
            return;
        }
        let mut row = q.pending.pop_front().unwrap();
        let id = st(&row["value"], "id").to_owned();
        q.running = id.clone();
        q.stop = false;
        let h = self.clone();
        thread::spawn(move || {
            let seq = num(&row, "seq");
            let turn = &mut row["value"];
            turn["status"] = json!("running");
            h.stage(&id, "thinking");
            if let Err(e) = h.save("turn", turn).and_then(|_| h.route(seq, turn)) {
                turn["status"] = json!(if h.guard(&id).is_err() {
                    "stopped"
                } else {
                    "error"
                });
                turn["reply"] = json!(e);
            }
            h.core.stream.start("");
            if let Err(e) = h.save("turn", turn) {
                h.error(e)
            }
            h.stage("", "");
            h.queue.lock().unwrap().running.clear();
            h.pump();
        });
    }
}

#[test]
fn streaming_is_scoped_to_active_step() {
    let stream = Stream::default();
    stream.start("active");
    stream.append(r#"{"event":"assistant.text","stepId":"old","text":"stale"}"#);
    stream.append(r#"{"event":"assistant.text","stepId":"active","text":"工作"}"#);
    stream.append(r#"{"event":"assistant.text","stepId":"active","text":"区"}"#);
    let mut answer = String::new();
    assert!(stream.read(&mut answer));
    assert_eq!(answer, "工作区");
    stream.start("");
    stream.append(r#"{"event":"assistant.text","stepId":"active","text":"late"}"#);
    assert!(stream.read(&mut answer));
    assert!(answer.is_empty());
}
