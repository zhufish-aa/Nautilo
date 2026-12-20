#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod quota;
use agenthub_plugin_sdk::acp_events as events;
mod interactions;
mod rpc;
mod runtime_tools;
mod session;
#[cfg(test)]
mod tests;

use agenthub_plugin_sdk::{
    process,
    DaemonChannel, ProviderPlugin,
};
use serde_json::{json, Value};
use session::Session;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};
use tokio::sync::{mpsc, watch};

static CHANNEL: OnceLock<Arc<dyn DaemonChannel>> = OnceLock::new();
fn raw_channel() -> Option<Arc<dyn DaemonChannel>> {
    CHANNEL.get().cloned()
}

struct RunChannel {
    inner: Arc<dyn DaemonChannel>,
    run: String,
}
impl DaemonChannel for RunChannel {
    fn ask(
        &self,
        _: &str,
        input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        self.inner.ask(&self.run, input)
    }
    fn call_tool(
        &self,
        _: &str,
        name: &str,
        input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        self.inner.call_tool(&self.run, name, input)
    }
}
fn bound_channel(request: &Value, run: &str) -> Option<Arc<dyn DaemonChannel>> {
    let channel = raw_channel();
    agenthub_plugin_sdk::session_channel(&channel, request).or_else(|| {
        channel.map(|inner| {
            Arc::new(RunChannel {
                inner,
                run: run.into(),
            }) as Arc<dyn DaemonChannel>
        })
    })
}

#[derive(Default, Clone)]
struct Plugin {
    probe_workspace: Arc<Mutex<Option<ProbeWorkspace>>>,
    sessions: Arc<tokio::sync::Mutex<HashMap<String, Arc<Session>>>>,
    runs: Arc<Mutex<HashMap<String, (watch::Sender<bool>, Option<Arc<Session>>)>>>,
    opening: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

// Asking for the account model list must not turn the plugin's current directory (often
// the entire git checkout or installed app) into a workspace to crawl. No model prompt is sent.
struct ProbeWorkspace(std::path::PathBuf);
impl Drop for ProbeWorkspace {
    fn drop(&mut self) { let _ = std::fs::remove_dir(&self.0); } // never traverse native/user files
}
fn native_probe_environment() -> HashMap<String,String> {
    std::env::vars().filter(|(key, _)| ["PATH","PATHEXT","SYSTEMROOT","WINDIR","HOME","USERPROFILE","APPDATA","LOCALAPPDATA","TEMP","TMP","LANG","LC_ALL","HTTP_PROXY","HTTPS_PROXY","ALL_PROXY","NO_PROXY"].iter().any(|name| key.eq_ignore_ascii_case(name))).collect()
}

impl Plugin {
    async fn get_session(
        &self,
        request: &Value,
        resume: Option<&str>,
        run: &str,
    ) -> anyhow::Result<(Arc<Session>, bool)> {
        let key = request["localSessionId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Antigravity requires a local session identity"))?;
        // Serialize only this conversation; independent sessions can start concurrently.
        let opening = self
            .opening
            .lock()
            .unwrap()
            .entry(key.into())
            .or_default()
            .clone();
        let _opening = opening.lock().await;
        let old = self.sessions.lock().await.get(key).cloned();
        if let Some(old) = old {
            let same = old.identity == session::config_identity(request)
                && old.rpc.process_handle().is_alive()
                && resume.is_none_or(|id| old.native_id == id);
            if same {
                return Ok((old, true));
            }
            self.sessions.lock().await.remove(key);
            old.close().await;
        }
        let native = Arc::new(Session::open(request, resume, bound_channel(request, run)).await?);
        self.sessions
            .lock()
            .await
            .insert(key.into(), native.clone());
        Ok((native, false))
    }
    async fn probe_session(&self, instance: &Value, context: &Value) -> anyhow::Result<Session> {
        let cwd = {
            let mut workspace = self.probe_workspace.lock().unwrap();
            if workspace.is_none() {
                let dir = std::env::temp_dir().join(format!("nautilo-acp-catalog-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir(&dir).map_err(|_| anyhow::anyhow!("Cannot create an empty workspace for Antigravity model discovery"))?;
                *workspace = Some(ProbeWorkspace(dir));
            }
            workspace.as_ref().unwrap().0.clone()
        };
        let mut env = context.get("env").cloned().unwrap_or_else(||json!(native_probe_environment()));
        // Catalog belongs to the native account; never inject API credentials or a custom endpoint.
        if let Some(map) = env.as_object_mut() {
            map.retain(|k,_| !["GEMINI_API_KEY","GOOGLE_API_KEY","AGY_ADC_AUTH","GOOGLE_APPLICATION_CREDENTIALS","GOOGLE_GEMINI_BASE_URL"].iter().any(|x| k.eq_ignore_ascii_case(x)));
        }
        let request = json!({"instance":instance,"cwd":cwd,"env":env});
        Session::open_with_limits(&request, None, None, std::time::Duration::from_secs(10), std::time::Duration::from_secs(48)).await
    }
}

#[async_trait::async_trait]
impl ProviderPlugin for Plugin {
    // Native skills and MCP configuration belong to agy, not a filesystem scraper.
    fn descriptor(&self) -> Value {
        config::descriptor()
    }
    fn capabilities(&self) -> Value {
        let mut profile = agenthub_plugin_sdk::capabilities::profile(
            "acp",
            true,
            &["approval", "question"],
            true,
            false,
            true,
            false,
        );
        profile["resources"]["managedSkills"] = json!("unknown");
        agenthub_plugin_sdk::capabilities::with_profile(
            json!({"structuredOutput":true,"textOutput":true,"interactiveStdin":true,"nativeResume":true,"steerAcknowledgement":true,"pty":false}),
            json!({"default":profile,"evidenceSource":"official-agy-acp"}),
        )
    }
    fn set_daemon_channel(&self, channel: Arc<dyn DaemonChannel>) {
        let _ = CHANNEL.set(channel);
    }
    async fn detect(&self, instance: &Value) -> Value {
        let env = native_probe_environment();
        let mut plan = match config::process_request(&json!({"instance":instance,"env":env})) {
            Ok(p) => p, Err(_) => return json!({"installed":false,"compatible":false,"error":"Invalid Antigravity ACP configuration"}),
        };
        plan.timeout_ms = Some(8000);
        plan.max_output_bytes = Some(128 * 1024);
        let started = match process::start(&plan) {
            Ok(p) => p, Err(_) => return json!({"installed":false,"compatible":false,"executable":plan.command,"error":"Could not start Antigravity ACP"}),
        };
        let handle = started.handle.clone();
        let rpc = agenthub_plugin_sdk::jsonrpc::JsonRpcClient::new(started.handle, started.events);
        let result = tokio::time::timeout(std::time::Duration::from_secs(8), rpc.request("initialize", config::initialize())).await;
        handle.end_stdin();
        handle.cancel().await;
        match result {
            Ok(Ok(info)) if info["protocolVersion"] == 1 => json!({"installed":true,"compatible":true,"executable":plan.command,"version":info["agentInfo"]["version"]}),
            _ => json!({"installed":true,"compatible":false,"executable":plan.command,"error":"Antigravity did not complete the ACP handshake"}),
        }
    }
    async fn account_quota(&self, instance: &Value, context: &Value) -> anyhow::Result<Value> {
        quota::read(instance, context).await
    }
    async fn list_models(&self, instance: &Value, context: &Value) -> anyhow::Result<Value> {
        let started = Instant::now();
        let native = self.probe_session(instance, context).await?;
        let catalog = native.model_catalog(std::time::Duration::from_millis(900)).await;
        if cfg!(debug_assertions) {
            eprintln!("[acp/catalog] ready={} elapsed_ms={}", catalog["models"].as_array().map_or(0,Vec::len), started.elapsed().as_millis());
        }
        // A slow native goodbye / Windows process-tree cleanup cannot turn already-received
        // models into a client timeout. The owned session still closes even if the UI leaves.
        tokio::spawn(async move {
            let _=tokio::time::timeout(std::time::Duration::from_secs(6),native.close()).await;
        });
        Ok(catalog)
    }
    async fn list_modes(&self, instance: &Value, context: &Value) -> anyhow::Result<Value> {
        let native = self.probe_session(instance, context).await?;
        let modes = native.state.lock().await["modes"].clone();
        native.close().await;
        Ok(json!({"modes":modes["availableModes"],"currentModeId":modes["currentModeId"]}))
    }
    async fn start(
        &self,
        run: &str,
        request: Value,
        resume: Option<String>,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<Value>> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let (cancel, mut cancelled) = watch::channel(false);
        self.runs.lock().unwrap().insert(run.into(), (cancel, None));
        let plugin = self.clone();
        let run = run.to_owned();
        tokio::spawn(async move {
            let started = Instant::now();
            let result=async{
                let (native,reused)=tokio::select!{
                    result=plugin.get_session(&request,resume.as_deref(),&run)=>result?,
                    _=cancelled.changed()=>anyhow::bail!("Antigravity startup cancelled"),
                };
                if let Some(slot)=plugin.runs.lock().unwrap().get_mut(&run){slot.1=Some(native.clone());}
                sender.send(json!({"kind":"status","phase":"configuration_ready","raw":{"elapsedMs":started.elapsed().as_millis()}}))?;
                let result=native.turn_for(&run,&request,sender.clone(),reused).await;
                if result.is_err(){plugin.sessions.lock().await.remove(request["localSessionId"].as_str().unwrap_or(""));native.close().await;}
                result
            }.await;
            plugin.runs.lock().unwrap().remove(&run);
            let code = if let Err(e) = result {
                let _ = sender.send(json!({"kind":"error","message":e.to_string()}));
                1
            } else {
                0
            };
            let _ = sender.send(json!({"kind":"exit","exitCode":code}));
        });
        Ok(receiver)
    }
    async fn cancel(&self, run: &str) {
        let native = {
            let mut runs = self.runs.lock().unwrap();
            runs.get_mut(run)
                .map(|(cancel, native)| {
                    let _ = cancel.send(true);
                    native.clone()
                })
                .flatten()
        };
        if let Some(native) = native {
            native.rpc.stop_run(run);
            native.cancel().await;
            // A non-responsive agent must not retain a blocked turn forever.
            let p = native.rpc.process_handle();
            let runs = self.runs.clone();
            let run = run.to_owned();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                if runs.lock().unwrap().contains_key(&run) {
                    p.cancel().await;
                }
            });
        }
    }
    fn begin_ordered_steer(&self,run:&str,input:&str)->Option<std::pin::Pin<Box<dyn std::future::Future<Output=anyhow::Result<()>>+Send>>> {
        let native = self.runs.lock().unwrap().get(run).and_then(|(cancel,s)| {
            if *cancel.borrow() { None } else { s.clone() }
        });
        let native=match native {Some(v)=>v,None=>return Some(Box::pin(async{anyhow::bail!("STEER_NOT_SENT: no active Antigravity turn")}))};
        let pending=native.rpc.begin_steer(run,json!({"sessionId":native.native_id,"prompt":[{"type":"text","text":input}]}));
        Some(Box::pin(async move{native.rpc.finish_steer(pending?).await}))
    }
    async fn steer(&self,run:&str,input:&str)->anyhow::Result<()> {
        self.begin_ordered_steer(run,input).unwrap().await
    }
    async fn release_session(&self, request: &Value) -> anyhow::Result<()> {
        let native = self
            .sessions
            .lock()
            .await
            .remove(request["localSessionId"].as_str().unwrap_or(""));
        if let Some(native) = native {
            native.close().await;
        }
        Ok(())
    }
    async fn dispose(&self) {
        let natives: Vec<_> = self.sessions.lock().await.drain().map(|(_, s)| s).collect();
        for s in natives {
            s.close().await;
        }
    }
    // No interactive CLI/PTY fallback: all turns and controls must traverse ACP.
}
#[tokio::main]
async fn main() {
    agenthub_plugin_sdk::serve(Plugin::default()).await;
}
