//! A response is complete only after every preceding notification has been projected.
use agenthub_plugin_sdk::jsonrpc::JsonRpcClient;
use serde_json::Value;
use std::{
    collections::{HashMap,HashSet},
    ops::Deref,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tokio::sync::Notify;

#[derive(Default)]
struct Prompts {
    primary: Option<(i64,String)>,
    stopped_run: Option<String>,
    // Native receive order, not order in which the Tokio waiters happen to run.
    steering: HashMap<i64, (i64, Option<bool>)>,
}
type Reply = tokio::sync::oneshot::Receiver<Result<Value,String>>;
pub struct Client {
    prompts: Mutex<Prompts>,
    inner: JsonRpcClient,
    projected: Mutex<HashSet<i64>>,
    changed: Notify,
    closed: AtomicBool,
}
impl Deref for Client {
    type Target = JsonRpcClient;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
impl Client {
    pub fn new(inner: JsonRpcClient) -> Self {
        Self {
            inner,
            prompts: Default::default(),
            projected: Default::default(),
            changed: Notify::new(),
            closed: AtomicBool::new(false),
        }
    }
    pub fn projected(&self, id: &Value) {
        if let Some(id) = id.as_i64() {
            {
                let mut p = self.prompts.lock().unwrap();
                let primary = p.primary.as_ref().map(|(request,_)| *request);
                if primary == Some(id) { p.primary = None; }
                if let Some((target,ack))=p.steering.get_mut(&id) { *ack=Some(Some(*target)==primary); }
            }
            self.projected.lock().unwrap().insert(id);
            self.changed.notify_waiters();
        }
    }
    pub fn closed(&self) {
        self.closed.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    pub async fn request(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let (id, reply) = self.inner.request_with_id(method, params);
        self.wait_response(id,reply).await
    }
    pub fn end_primary(&self) { self.prompts.lock().unwrap().primary.take(); }
    pub fn stop_run(&self, run:&str) {
        let mut p=self.prompts.lock().unwrap();
        p.stopped_run=Some(run.into());
        if p.primary.as_ref().is_some_and(|(_,owner)|owner==run) {p.primary=None;}
    }
    pub async fn primary(&self, run:&str, params:Value)->anyhow::Result<Value> {
        let (id,reply) = {
            let mut p=self.prompts.lock().unwrap();
            anyhow::ensure!(p.stopped_run.as_deref()!=Some(run),"Antigravity turn cancelled before prompt");
            let wire=self.inner.request_with_id("session/prompt",params);
            p.primary=Some((wire.0,run.to_string()));
            wire
        };
        self.wait_response(id,reply).await
    }
    pub fn begin_steer(&self, run:&str, params:Value)->anyhow::Result<(i64,Reply)> {
        let (id,reply) = {
            let mut p=self.prompts.lock().unwrap();
            let target=p.primary.as_ref().filter(|(_,owner)|owner==run).map(|(n,_)|*n)
                .ok_or_else(||anyhow::anyhow!("STEER_NOT_SENT: the original prompt is no longer active"))?;
            let wire=self.inner.request_with_id("session/prompt",params);
            p.steering.insert(wire.0,(target,None));
            wire
        };
        Ok((id,reply))
    }
    pub async fn finish_steer(&self,(id,reply):(i64,Reply))->anyhow::Result<()> {
        let receipt=tokio::time::timeout(std::time::Duration::from_secs(6),self.wait_response(id,reply)).await;
        let order=self.prompts.lock().unwrap().steering.remove(&id).and_then(|(_,ack)|ack);
        // Only the native reply to this precise prompt, before the original prompt's
        // terminal reply, proves receipt in that turn. It does not prove it was answered.
        match receipt {
            Ok(Ok(ref v)) if order==Some(true) && v["stopReason"]=="end_turn" => Ok(()),
            _ => anyhow::bail!("STEER_UNCONFIRMED: the native agent did not confirm receipt within the original turn"),
        }
    }
    async fn wait_response(&self,id:i64,reply:Reply)->anyhow::Result<Value> {
        let result = reply
            .await
            .map_err(|_| anyhow::anyhow!("Antigravity ACP transport closed"))?;
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.projected.lock().unwrap().remove(&id) {
                break;
            }
            anyhow::ensure!(
                !self.closed.load(Ordering::Acquire),
                "Antigravity ACP transport closed before its events were delivered"
            );
            changed.await;
        }
        result.map_err(anyhow::Error::msg)
    }
}
