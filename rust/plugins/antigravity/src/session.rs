use crate::{config, events::Events, interactions, rpc::Client, runtime_tools::RuntimeTools};
use agenthub_plugin_sdk::{
    jsonrpc::{JsonRpcClient, JsonRpcEvent},
    process::{self, ProcessEvent},
    DaemonChannel,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, watch};

pub struct Session {
    pub rpc: Arc<Client>,
    // Config options can arrive as a native session/update, even after session/new.
    catalog_options: Mutex<watch::Receiver<Option<(String, Value)>>>,
    pub state: tokio::sync::Mutex<Value>,
    pub identity: Value,
    pub native_id: String,
    pub gate: tokio::sync::Mutex<()>,
    pub foreground: Arc<Mutex<Option<mpsc::UnboundedSender<Value>>>>,
    parser: Arc<Mutex<Events>>,
    pump: tokio::task::JoinHandle<()>,
    cancel_callbacks: watch::Sender<u64>,
    _tools: Option<RuntimeTools>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.pump.abort();
        let p = self.rpc.process_handle();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                p.cancel().await;
            });
        }
    }
}

impl Session {
    pub async fn open(
        request: &Value,
        resume: Option<&str>,
        channel: Option<Arc<dyn DaemonChannel>>,
    ) -> anyhow::Result<Self> {
        Self::open_with_limits(request, resume, channel, Duration::from_secs(30), Duration::from_secs(60)).await
    }

    pub async fn open_with_limits(request: &Value, resume: Option<&str>, channel: Option<Arc<dyn DaemonChannel>>,
        initialize_limit: Duration, open_limit: Duration) -> anyhow::Result<Self> {
        let mut servers = config::mcp_servers(request)?;
        let runtime_tools = request["runtimeTools"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let tools = if runtime_tools.is_empty() {
            None
        } else {
            let channel = channel
                .clone()
                .ok_or_else(|| anyhow::anyhow!("Nautilo runtime tools have no session channel"))?;
            let bridge = RuntimeTools::start(runtime_tools, channel).await?;
            let mut name = "nautilo-runtime".to_owned();
            while servers.iter().any(|server| server["name"] == name) {
                name.push('_');
            }
            servers.push(json!({"type":"http","name":name,"url":bridge.url,"headers":[]}));
            Some(bridge)
        };
        // Await host setup before spawning agy, so cancelled startup cannot leave an orphan.
        let background = if let (Some(host), Some(binding)) =
            (crate::raw_channel(), request["sessionBindingId"].as_str())
        {
            Some(agenthub_plugin_sdk::session_sink(host, binding.into()).await)
        } else {
            None
        };
        let process = process::start(&config::process_request(request)?)?;
        let rpc = Arc::new(Client::new(JsonRpcClient::new(
            process.handle,
            process.events,
        )));
        let foreground = Arc::new(Mutex::new(None::<mpsc::UnboundedSender<Value>>));
        let parser = Arc::new(Mutex::new(Events::new()));
        let replay = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (cancel_callbacks, mut callback_generation) = watch::channel(0);
        let (catalog_sender, catalog_options) = watch::channel(None);
        let pump = {
            let rpc = rpc.clone();
            let foreground = foreground.clone();
            let parser = parser.clone();
            let replay = replay.clone();
            tokio::spawn(async move {
                let mut callbacks = tokio::task::JoinSet::new();
                loop {
                    let event = tokio::select! {
                        biased;
                        _=callback_generation.changed()=>{callbacks.abort_all();continue;},
                        event=rpc.next_event()=>event,
                        _=callbacks.join_next(),if !callbacks.is_empty()=>continue,
                    };
                    let Some(event) = event else { break };
                    let deliver = |event: Value| {
                        let target = foreground
                            .lock()
                            .unwrap()
                            .clone()
                            .or_else(|| background.clone());
                        if let Some(target) = target {
                            let _ = target.send(event);
                        }
                    };
                    match event {
                        JsonRpcEvent::Notification { method, params }
                            if method == "session/update" =>
                        {
                            if params.pointer("/update/sessionUpdate").and_then(Value::as_str) == Some("config_option_update") {
                                if let (Some(id),Some(options))=(params["sessionId"].as_str(),params.pointer("/update/configOptions").filter(|v|v.is_array())) {
                                    catalog_sender.send_replace(Some((id.to_owned(), options.clone())));
                                }
                            }
                            if !replay.load(std::sync::atomic::Ordering::Acquire) {
                                for event in parser.lock().unwrap().update(&params["update"]) {
                                    if native_error_text(&event).is_none() { deliver(event); }
                                }
                            }
                        }
                        JsonRpcEvent::Request { id, method, params } => {
                            let rpc = rpc.clone();
                            let channel = channel.clone();
                            callbacks.spawn(async move {
                                interactions::respond(&rpc, &id, &method, &params, channel).await;
                            });
                        }
                        JsonRpcEvent::Transport(ProcessEvent::Stderr(text)) => {
                            deliver(json!({"kind":"raw","stream":"stderr","text":text}))
                        }
                        JsonRpcEvent::Response { id, .. } => {
                            rpc.projected(&id);
                        }
                        JsonRpcEvent::Transport(ProcessEvent::Exit { .. }) => break,
                        JsonRpcEvent::Transport(ProcessEvent::Error(message)) => {
                            deliver(json!({"kind":"error","message":message}));
                            break;
                        }
                        _ => {}
                    }
                }
                callbacks.abort_all();
                rpc.closed();
            })
        };
        let mut result = Self {
            rpc,
            state: tokio::sync::Mutex::new(Value::Null),
            catalog_options:Mutex::new(catalog_options),
            identity: config_identity(request),
            native_id: String::new(),
            gate: Default::default(),
            foreground,
            parser,
            pump,
            cancel_callbacks,
            _tools: tools,
        };
        let initialized = tokio::time::timeout(initialize_limit, result.rpc.request("initialize", config::initialize())).await
            .map_err(|_| anyhow::anyhow!("Antigravity ACP initialize timed out"))??;
        anyhow::ensure!(
            initialized["protocolVersion"] == 1,
            "Antigravity returned an unsupported ACP version"
        );
        let can_load = initialized["agentCapabilities"]["loadSession"] == true;
        let method = if resume.is_some() {
            if initialized
                .pointer("/agentCapabilities/sessionCapabilities/resume")
                .is_some()
            {
                "session/resume"
            } else {
                anyhow::ensure!(can_load, "Antigravity cannot resume this native session");
                "session/load"
            }
        } else {
            "session/new"
        };
        let mut params = json!({"cwd":request["cwd"],"mcpServers":servers});
        if let Some(id) = resume {
            params["sessionId"] = json!(id);
        }
        // session/load replays history. Already-rendered history is never a new turn.
        replay.store(resume.is_some(), std::sync::atomic::Ordering::Release);
        let opened = tokio::time::timeout(open_limit, result.rpc.request(method, params.clone())).await
            .map_err(|_| anyhow::anyhow!("Antigravity ACP {method} timed out"))?;
        let mut state = match opened {
            Err(error)
                if method == "session/resume"
                    && can_load
                    && error.to_string().contains("load it with session/load") =>
            {
                timed(result.rpc.request("session/load", params), 60).await?
            }
            response => response?,
        };
        replay.store(false, std::sync::atomic::Ordering::Release);
        if let Some(id) = resume {
            if !state["sessionId"].is_string() {
                state["sessionId"] = json!(id);
            }
        }
        anyhow::ensure!(
            state["sessionId"].as_str().is_some_and(|s| !s.is_empty()),
            "Antigravity returned no native session ID"
        );
        result.native_id = state["sessionId"].as_str().unwrap().to_owned();
        *result.state.get_mut() = state;
        Ok(result)
    }

    pub async fn model_catalog(&self, wait: Duration) -> Value {
        let mut state = self.state.lock().await.clone();
        let mut options = self.catalog_options.lock().unwrap().clone();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            if let Some((id, native_options)) = &*options.borrow_and_update() {
                if id == &self.native_id { state["configOptions"] = native_options.clone(); }
            }
            let catalog = config::catalog(&state);
            if catalog["models"].as_array().is_some_and(|v| !v.is_empty()) ||
                !matches!(tokio::time::timeout_at(deadline, options.changed()).await, Ok(Ok(()))) {
                return catalog;
            }
        }
    }

    #[cfg(test)]
    pub async fn turn(&self, request:&Value, sender:mpsc::UnboundedSender<Value>, reused:bool)->anyhow::Result<()> {
        self.turn_for("fixture-native-turn",request,sender,reused).await
    }
    pub async fn turn_for(
        &self,
        run: &str,
        request: &Value,
        sender: mpsc::UnboundedSender<Value>,
        reused: bool,
    ) -> anyhow::Result<()> {
        let _gate = self.gate.lock().await;
        anyhow::ensure!(
            self.rpc.process_handle().is_alive(),
            "Antigravity native process is no longer running"
        );
        self.parser.lock().unwrap().begin_turn();
        *self.foreground.lock().unwrap() = Some(sender.clone());
        let result=async{
            let mut state=self.state.lock().await;
            let id=state["sessionId"].as_str().unwrap_or("").to_owned();
            sender.send(json!({"kind":"session","providerSessionId":id}))?;
            sender.send(json!({"kind":"status","phase":"runtime_ready","raw":{"providerId":"antigravity","transport":"acp","reused":reused,"pid":self.rpc.process_handle().pid}}))?;
            let mut changes={
                let mut source=self.catalog_options.lock().unwrap();
                if source.has_changed().unwrap_or(false) {
                    if let Some((owner,latest))=source.borrow_and_update().as_ref(){if owner==&id{state["configOptions"]=latest.clone();}}
                }
                source.clone()
            };
            timed(config::apply_live(&self.rpc,&mut state,request,Some(&mut changes)),30).await?;
            *self.catalog_options.lock().unwrap()=changes;
            drop(state);
            let prompt=agenthub_plugin_sdk::images::acp_prompt(request)?;
            let future=self.rpc.primary(run,json!({"sessionId":id,"prompt":prompt}));
            let response=if let Some(ms)=request["timeoutMs"].as_u64().filter(|n|*n>0) {
                match tokio::time::timeout(Duration::from_millis(ms),future).await {
                    Ok(response)=>response?,
                    Err(_)=>{self.rpc.notify("session/cancel",json!({"sessionId":id}));anyhow::bail!("Antigravity turn exceeded its configured time limit");}
                }
            }else{future.await?};
            let cancelled=response["stopReason"]=="cancelled";
            for event in self.parser.lock().unwrap().finish(cancelled) {
                if let Some(message) = native_error_text(&event) {
                    if !cancelled { anyhow::bail!("Antigravity: {message}"); }
                } else { sender.send(event)?; }
            }
            if let Some(usage) = agenthub_plugin_sdk::usage::acp_prompt_usage(&response["usage"]) {
                sender.send(usage)?;
            }
            sender.send(json!({"kind":"status","phase":if cancelled{"cancelled"}else{"turn_completed"},"raw":response}))?;
            Ok(())
        }.await;
        self.rpc.end_primary();
        self.foreground.lock().unwrap().take();
        result
    }
    pub async fn cancel(&self) {
        self.rpc.end_primary();
        self.cancel_callbacks.send_modify(|value| *value += 1);
        self.rpc
            .notify("session/cancel", json!({"sessionId":self.native_id}));
    }
    pub async fn close(&self) {
        self.cancel_callbacks.send_modify(|value| *value += 1);
        let _ = timed(
            self.rpc
                .request("session/close", json!({"sessionId":self.native_id})),
            3,
        )
        .await;
        let child = self.rpc.process_handle();
        child.end_stdin();
        // An orderly EOF is both cheaper and safer for a native ACP sidecar than
        // first shelling out to kill its whole process tree on every catalog read.
        if tokio::time::timeout(Duration::from_millis(500),child.wait()).await.is_err() {
            child.cancel().await;
        }
    }
}

fn native_error_text(event: &Value) -> Option<&str> {
    if event["kind"] != "message" { return None; }
    // agy can emit an upstream RPC failure as a warning message and still return end_turn.
    let line = event["text"].as_str()?.trim_end().lines().next_back()?.trim_start();
    let warning = line.strip_prefix('⚠')?.trim_start_matches('\u{fe0f}').trim_start();
    let (name, status) = warning.split_once(" (code ")?;
    let (code, _) = status.split_once("): ")?;
    (!name.is_empty() && name.bytes().all(|byte| byte.is_ascii_uppercase() || byte == b'_')
        && code.parse::<u16>().is_ok_and(|value| (400..600).contains(&value)))
        .then_some(warning)
}

pub fn config_identity(request: &Value) -> Value {
    let mut identity = agenthub_plugin_sdk::session_pool::identity(request);
    // ACP applies these without re-launching the process.
    if let Some(map) = identity.as_object_mut() {
        for k in ["model", "reasoningEffort"] {
            map.remove(k);
        }
    }
    identity
}
pub async fn timed<T>(
    f: impl std::future::Future<Output = anyhow::Result<T>>,
    seconds: u64,
) -> anyhow::Result<T> {
    tokio::time::timeout(Duration::from_secs(seconds), f)
        .await
        .map_err(|_| anyhow::anyhow!("Antigravity ACP request timed out after {seconds}s"))?
}
