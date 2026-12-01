//! Command Code's documented ACP transport. A worker owns one native session.
use crate::{
    environment, executable_of, output_limit, runtime_ready, stopped, working_directory, Stop,
};
use agenthub_plugin_sdk::{
    acp_events::Events,
    jsonrpc::{JsonRpcClient, JsonRpcEvent},
    process::{self, ProcessEvent, ProcessHandle, ProcessRequest},
    runtime_tools::{bypass_loopback_proxy, RuntimeTools, ToolRoute},
    DaemonChannel,
};
use anyhow::{anyhow, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    future::Future,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
    time::{timeout, Instant},
};

#[derive(Eq, PartialEq, Hash)]
pub(super) struct Executable {
    command: String,
    cwd: Option<String>,
    path: Option<String>,
}

impl Executable {
    pub(super) fn new(command: &str, cwd: Option<&str>, env: &HashMap<String, String>) -> Self {
        let path = Path::new(command);
        Self {
            command: command.into(),
            cwd: cwd
                .filter(|_| path.is_relative() && command.contains(['/', '\\']))
                .map(str::to_owned),
            path: env
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
                .map(|(_, value)| value.clone()),
        }
    }
}

pub(super) fn has_subcommand(help: &str) -> bool {
    help.lines()
        .any(|line| line.split_whitespace().nth(1) == Some("acp") && line.contains("ACP"))
}

pub(super) fn eligible(request: &Value) -> bool {
    super::base_args(&request["instance"]).is_empty()
        && request["cwd"]
            .as_str()
            .is_some_and(|cwd| Path::new(cwd).is_absolute())
        && request["outputSchemaPath"].is_null()
        && request["mcpServers"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|server| {
                matches!(server["transport"].as_str(), Some("stdio" | "http"))
                    && (server["cwd"].is_null() || server["cwd"] == request["cwd"])
            })
}

pub(super) fn identity(request: &Value) -> Value {
    let mut identity = agenthub_plugin_sdk::session_pool::identity(request);
    // ACP reports context size after the first prompt. This display value is
    // not sent to Command Code; the model catalog still owns its real limit.
    identity.as_object_mut().unwrap().remove("contextWindow");
    identity
}

#[derive(Debug)]
pub(super) struct Limit(pub(super) &'static str);

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Command Code ACP exceeded its {} limit", self.0)
    }
}

impl std::error::Error for Limit {}

pub(super) fn turn_limits(request: &Value) -> (Duration, Duration) {
    let limit = |key| Duration::from_millis(request[key].as_u64().unwrap_or(30 * 60_000));
    (limit("timeoutMs"), limit("idleTimeoutMs"))
}

pub(super) fn authentication_required(error: &anyhow::Error) -> bool {
    error
        .to_string()
        .contains("Not authenticated. Run `cmd login`")
}

type Sender = mpsc::UnboundedSender<Value>;

struct Route {
    destination: ToolRoute,
    sender: Sender,
}

struct Prompt {
    id: i64,
    route: Route,
    reply: oneshot::Sender<Result<Value>>,
}

struct Routing {
    session_id: String,
    prompt: Option<Prompt>,
    background: Option<Route>,
    events: Events,
    tools: Option<RuntimeTools>,
    pending_commands: Option<(String, Value)>,
}

impl Routing {
    fn destination(&self) -> Option<&Route> {
        self.prompt
            .as_ref()
            .map(|prompt| &prompt.route)
            .or(self.background.as_ref())
    }

    fn send(&self, event: Value) {
        if let Some(route) = self.destination() {
            let _ = route.sender.send(event);
        }
    }

    fn finish(&mut self, failed: bool) -> Option<Prompt> {
        let prompt = self.prompt.take()?;
        for event in self.events.finish(failed) {
            let _ = prompt.route.sender.send(event);
        }
        self.events.begin_turn();
        if let Some(tools) = &self.tools {
            if let Some(route) = &self.background {
                tools.bind(route.destination.clone());
            } else {
                tools.suspend();
            }
        }
        Some(prompt)
    }
}

pub(super) struct Worker {
    rpc: Arc<JsonRpcClient>,
    process: Option<ProcessHandle>,
    pump: JoinHandle<()>,
    routing: Arc<Mutex<Routing>>,
    daemon: Option<Arc<dyn DaemonChannel>>,
    callbacks: watch::Sender<u64>,
    output: Arc<Mutex<Output>>,
    activity: watch::Receiver<()>,
    servers: Vec<Value>,
    session_id: String,
    can_close: bool,
}

pub(super) struct Turn<'a> {
    pub request: &'a Value,
    pub run: &'a str,
    pub sender: &'a Sender,
    pub stop: &'a mut watch::Receiver<Stop>,
    pub deadline: Instant,
    pub idle: Duration,
    pub reused: bool,
    pub reason: &'static str,
    pub started: Instant,
}

impl Worker {
    pub(super) async fn start(
        request: &Value,
        run: &str,
        daemon: Option<Arc<dyn DaemonChannel>>,
    ) -> Result<Self> {
        let mut servers = mcp_servers(request)?;
        let mut name = "nautilo_runtime".to_owned();
        while servers.iter().any(|server| server["name"] == name) {
            name.push('_');
        }
        let tools = RuntimeTools::start(
            request,
            daemon.clone(),
            ToolRoute::Run(run.into()),
            &name,
            |name| name,
        )
        .await?;
        let mut env =
            agenthub_plugin_sdk::connection::prepare_request(request, environment(request))?;
        if let Some(tools) = &tools {
            let server = tools.server();
            servers.push(
                json!({"type":"http","name":server["name"],"url":server["url"],"headers":[]}),
            );
            bypass_loopback_proxy(&mut env);
        }
        let process::StartedProcess { handle, events } = process::start(&ProcessRequest {
            command: executable_of(&request["instance"]),
            args: vec!["acp".into()],
            cwd: working_directory(request),
            env: Some(env),
            ..Default::default()
        })?;
        let output = Arc::new(Mutex::new(Output::new(output_limit(request))));
        let (activity, watch_activity) = watch::channel(());
        let rpc = Arc::new(JsonRpcClient::new(
            handle.clone(),
            bound_output(events, handle.clone(), output.clone(), activity),
        ));
        let routing = Arc::new(Mutex::new(Routing {
            session_id: String::new(),
            prompt: None,
            background: None,
            events: Events::new(),
            tools,
            pending_commands: None,
        }));
        let (callbacks, stop_callbacks) = watch::channel(0);
        let pump = tokio::spawn(project(
            rpc.clone(),
            routing.clone(),
            daemon.clone(),
            stop_callbacks,
            output.clone(),
        ));
        Ok(Self {
            rpc,
            process: Some(handle),
            pump,
            routing,
            daemon,
            callbacks,
            output,
            activity: watch_activity,
            servers,
            session_id: String::new(),
            can_close: false,
        })
    }

    pub(super) fn is_alive(&self) -> bool {
        !self.pump.is_finished() && self.process.as_ref().is_some_and(ProcessHandle::is_alive)
    }

    pub(super) fn can_resume(&self, resume: Option<&str>) -> bool {
        self.is_alive() && resume == Some(self.session_id.as_str())
    }

    async fn wait<T>(&self, idle: Duration, reply: impl Future<Output = Result<T>>) -> Result<T> {
        let mut activity = self.activity.clone();
        tokio::pin!(reply);
        let result = loop {
            tokio::select! {
                biased;
                result = &mut reply => break result,
                _ = tokio::time::sleep(idle) => break Err(Limit("idle").into()),
                changed = activity.changed() => if changed.is_err() {
                    // The process reader has drained. The RPC queue may still
                    // contain the terminal response or output-limit notice.
                    break reply.await;
                }
            }
        };
        result.map_err(|error| {
            if self.output.lock().unwrap().exceeded() {
                Limit("max_output").into()
            } else {
                error
            }
        })
    }

    async fn call(&self, method: &str, params: Value, idle: Duration) -> Result<Value> {
        self.wait(idle, self.rpc.request(method, params)).await
    }

    pub(super) async fn attach(
        &mut self,
        request: &Value,
        resume: Option<&str>,
        idle: Duration,
    ) -> Result<()> {
        let initialize = json!({"protocolVersion":1,"clientInfo":{"name":"nautilo","title":"Nautilo","version":env!("CARGO_PKG_VERSION")},"clientCapabilities":{}});
        let info = timeout(
            Duration::from_secs(10),
            self.call("initialize", initialize, idle),
        )
        .await
        .context("Command Code ACP initialization did not respond")??;
        ensure!(
            info["protocolVersion"] == 1,
            "Command Code returned an unsupported ACP version"
        );
        let capabilities = &info["agentCapabilities"];
        ensure!(
            request["localImagePaths"]
                .as_array()
                .is_none_or(|images| images.is_empty())
                || capabilities["promptCapabilities"]["image"] == true,
            "Command Code ACP did not advertise image input support"
        );
        ensure!(
            self.servers
                .iter()
                .all(|s| s["type"] != "http" || capabilities["mcpCapabilities"]["http"] == true),
            "Command Code ACP did not advertise HTTP MCP support"
        );
        let mut params =
            json!({"cwd":request["cwd"],"mcpServers":std::mem::take(&mut self.servers)});
        let method = if let Some(id) = resume {
            // Command Code can accept an unknown ID and open an empty native
            // session. Verify the saved ID in the selected profile and cwd
            // before letting ACP append to it.
            ensure!(
                capabilities["sessionCapabilities"].get("list").is_some(),
                "Command Code ACP cannot verify this native session"
            );
            // The project-filtered list omits older headless transcripts.
            // The account-wide list includes them, with their original cwd.
            let sessions = self.call("session/list", json!({}), idle).await?;
            ensure!(
                sessions["sessions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|session| session["sessionId"] == id
                        && same_directory(&session["cwd"], &request["cwd"])),
                "Command Code ACP could not find the saved native session"
            );
            params["sessionId"] = json!(id);
            if capabilities["sessionCapabilities"].get("resume").is_some() {
                "session/resume"
            } else if capabilities["loadSession"] == true {
                "session/load"
            } else {
                anyhow::bail!("Command Code ACP cannot restore this native session");
            }
        } else {
            "session/new"
        };
        let state = self.call(method, params, idle).await?;
        let id = state["sessionId"]
            .as_str()
            .or(resume)
            .filter(|id| !id.is_empty())
            .context("Command Code ACP returned no native session ID")?;
        ensure!(
            resume.is_none_or(|expected| expected == id),
            "Command Code ACP returned a different native session"
        );
        self.can_close = capabilities["sessionCapabilities"].get("close").is_some();
        self.session_id = id.into();
        self.routing.lock().unwrap().session_id = id.into();
        self.configure(request, state, idle).await
    }

    async fn configure(&self, request: &Value, state: Value, idle: Duration) -> Result<()> {
        let bound = request
            .pointer("/instance/providerOptions/runtimeConnectionId")
            .is_some();
        let mut options = state["configOptions"].clone();
        let model = request["model"].as_str().filter(|model| !model.is_empty());
        ensure!(
            !bound || model.is_some(),
            "Command Code ACP requires a model for the API connection"
        );
        if let Some(model) = model {
            let model = if bound {
                format!("nautilo/{model}")
            } else {
                model.to_owned()
            };
            if let Some(updated) = self.set_option(&options, "model", &model, idle).await? {
                options = updated;
            }
        }
        if let Some(effort) = request["reasoningEffort"]
            .as_str()
            .filter(|effort| matches!(*effort, "low" | "medium" | "high" | "xhigh" | "max"))
        {
            self.set_option(&options, "thought_level", effort, idle)
                .await?;
        }
        let mode = match request["permissionMode"].as_str() {
            Some("standard") => Some("default"),
            Some("yolo" | "auto") => Some("bypass"),
            Some("plan" | "read-only") => Some("plan"),
            Some(mode @ ("auto-accept" | "dont-ask")) => Some(mode),
            _ => None,
        };
        if let Some(mode) = mode.filter(|mode| state["modes"]["currentModeId"] != *mode) {
            self.call(
                "session/set_mode",
                json!({"sessionId":self.session_id,"modeId":mode}),
                idle,
            )
            .await?;
        }
        Ok(())
    }

    async fn set_option(
        &self,
        options: &Value,
        category: &str,
        value: &str,
        idle: Duration,
    ) -> Result<Option<Value>> {
        let option = options
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["category"] == category)
            .ok_or_else(|| anyhow!("Command Code ACP has no {category} setting"))?;
        if option["currentValue"] == value {
            return Ok(None);
        }
        let response = self
            .call(
                "session/set_config_option",
                json!({"sessionId":self.session_id,"configId":option["id"],"value":value}),
                idle,
            )
            .await?;
        let updated = &response["configOptions"];
        ensure!(
            updated
                .as_array()
                .into_iter()
                .flatten()
                .any(|option| option["category"] == category && option["currentValue"] == value),
            "Command Code ACP did not select the requested {category}"
        );
        Ok(Some(updated.clone()))
    }

    pub(super) async fn turn(&mut self, turn: Turn<'_>) -> Result<i32> {
        let Turn {
            request,
            run,
            sender,
            stop,
            deadline,
            idle,
            reused,
            reason,
            started,
        } = turn;
        let content = agenthub_plugin_sdk::images::acp_prompt(request)?;
        ensure!(
            request["prompt"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
                || content.len() > 1,
            "Command Code requires a non-empty prompt or image"
        );
        let binding = async {
            if let (Some(daemon), Some(binding)) =
                (&self.daemon, request["sessionBindingId"].as_str())
            {
                let sender =
                    agenthub_plugin_sdk::session_sink(daemon.clone(), binding.into()).await;
                Some(Route {
                    destination: ToolRoute::Session(binding.into()),
                    sender,
                })
            } else {
                None
            }
        };
        let background = tokio::select! {
            biased;
            _ = stopped(stop) => return Ok(130),
            _ = sender.closed() => return Ok(130),
            _ = tokio::time::sleep_until(deadline) => return Err(Limit("timeout").into()),
            background = binding => background,
        };
        runtime_ready(
            sender,
            "acp",
            reused,
            self.rpc.process_handle().pid,
            reason,
            started,
        );
        sender.send(json!({"kind":"session","providerSessionId":self.session_id}))?;
        sender.send(json!({"kind":"status","phase":"turn_started"}))?;

        let response = self.submit(run, sender, background, content, output_limit(request));
        let reply = self.wait(idle, async {
            response
                .await
                .context("Command Code ACP disconnected mid-turn")?
        });
        tokio::pin!(reply);
        let result = tokio::select! {
            biased;
            _ = stopped(stop) => {
                self.cancel_prompt();
                match timeout(Duration::from_millis(700), &mut reply).await {
                    Ok(Ok(_)) => return Ok(130),
                    _ => {
                        self.routing.lock().unwrap().finish(true);
                        // An unacknowledged cancellation must never be reused.
                        self.rpc.process_handle().cancel().await;
                        return Ok(130);
                    }
                }
            }
            _ = sender.closed() => Err(anyhow!("Command Code event stream closed")),
            _ = tokio::time::sleep_until(deadline) => Err(Limit("timeout").into()),
            result = &mut reply => result,
        };
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                self.cancel_prompt();
                self.routing.lock().unwrap().finish(true);
                return Err(error);
            }
        };
        if response["_meta"]["usage"].is_object() {
            sender.send(super::usage_event(
                &response["_meta"]["usage"],
                &response["usage"],
                "turn",
            ))?;
        } else if let Some(usage) = agenthub_plugin_sdk::usage::acp_prompt_usage(&response["usage"])
        {
            sender.send(usage)?;
        }
        match response["stopReason"].as_str() {
            Some("end_turn" | "stop_sequence") => {
                sender.send(json!({"kind":"status","phase":"turn_completed","raw":response}))?;
                Ok(0)
            }
            Some("cancelled") => Ok(130),
            reason => {
                sender.send(json!({"kind":"error","message":format!("Command Code ACP stopped: {}", reason.unwrap_or("unknown"))}))?;
                sender.send(json!({"kind":"status","phase":"turn_failed","raw":response}))?;
                Ok(1)
            }
        }
    }

    fn submit(
        &self,
        run: &str,
        sender: &Sender,
        background: Option<Route>,
        content: Vec<Value>,
        limit: usize,
    ) -> oneshot::Receiver<Result<Value>> {
        let (reply, response) = oneshot::channel();
        let mut routing = self.routing.lock().unwrap();
        routing.background = background;
        routing.events.begin_turn();
        let destination = ToolRoute::Run(run.into());
        if let Some(tools) = &routing.tools {
            tools.bind(destination.clone());
        }
        *self.output.lock().unwrap() = Output::new(limit);
        if let Some((session, commands)) = routing.pending_commands.take() {
            if session == self.session_id {
                for event in routing.events.update(&commands) {
                    let _ = sender.send(event);
                }
            }
        }
        let (id, _) = self.rpc.request_with_id(
            "session/prompt",
            json!({"sessionId":self.session_id,"prompt":content}),
        );
        routing.prompt = Some(Prompt {
            id,
            route: Route {
                destination,
                sender: sender.clone(),
            },
            reply,
        });
        response
    }

    fn cancel_prompt(&self) {
        self.callbacks.send_modify(|generation| *generation += 1);
        self.rpc
            .notify("session/cancel", json!({"sessionId":self.session_id}));
    }

    pub(super) async fn close(mut self) {
        if let Some(process) = &self.process {
            if self.can_close && process.is_alive() {
                let _ = timeout(
                    Duration::from_millis(400),
                    self.rpc
                        .request("session/close", json!({"sessionId":self.session_id})),
                )
                .await;
            }
            process.end_stdin();
            if timeout(Duration::from_millis(250), process.wait())
                .await
                .is_err()
            {
                process.cancel().await;
            }
        }
        self.process.take();
    }
}

fn same_directory(stored: &Value, requested: &Value) -> bool {
    let (Some(stored), Some(requested)) = (stored.as_str(), requested.as_str()) else {
        return false;
    };
    stored == requested
        || std::fs::canonicalize(stored).ok().is_some_and(|stored| {
            std::fs::canonicalize(requested).is_ok_and(|requested| stored == requested)
        })
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.pump.abort();
        if let Some(process) = self.process.take() {
            tokio::spawn(async move {
                process.cancel().await;
            });
        }
    }
}

struct Output {
    bytes: usize,
    limit: usize,
}

impl Output {
    fn new(limit: usize) -> Self {
        Self { bytes: 0, limit }
    }
    fn exceeded(&self) -> bool {
        self.bytes > self.limit
    }
}

fn bound_output(
    mut events: agenthub_plugin_sdk::event_stream::ProcessEvents,
    process: ProcessHandle,
    output: Arc<Mutex<Output>>,
    activity: watch::Sender<()>,
) -> mpsc::UnboundedReceiver<ProcessEvent> {
    let (sender, receiver) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            if let ProcessEvent::Stdout(text) | ProcessEvent::Stderr(text) = &event {
                let exceeded = {
                    let mut output = output.lock().unwrap();
                    output.bytes = output.bytes.saturating_add(text.len());
                    output.exceeded()
                };
                if exceeded {
                    let _ = sender.send(ProcessEvent::Timeout {
                        reason: "max_output".into(),
                    });
                    drop(sender);
                    process.cancel().await;
                    break;
                }
                activity.send_replace(());
            }
            let exiting = matches!(&event, ProcessEvent::Exit { .. });
            if sender.send(event).is_err() || exiting {
                break;
            }
        }
    });
    receiver
}

async fn project(
    rpc: Arc<JsonRpcClient>,
    routing: Arc<Mutex<Routing>>,
    daemon: Option<Arc<dyn DaemonChannel>>,
    cancellation: watch::Receiver<u64>,
    output: Arc<Mutex<Output>>,
) {
    let mut callbacks = JoinSet::new();
    loop {
        let event = tokio::select! {
            event = rpc.next_event() => event,
            _ = callbacks.join_next(), if !callbacks.is_empty() => continue,
        };
        let Some(event) = event else { break };
        let mut route = routing.lock().unwrap();
        match event {
            JsonRpcEvent::Response { id, result, error } => {
                if route
                    .prompt
                    .as_ref()
                    .is_some_and(|prompt| id.as_i64() == Some(prompt.id))
                {
                    let failed = error.is_some()
                        || result
                            .as_ref()
                            .is_some_and(|result| result["stopReason"] == "cancelled");
                    let prompt = route.finish(failed).unwrap();
                    let mut output = output.lock().unwrap();
                    if !output.exceeded() {
                        *output = Output::new(super::DEFAULT_MAX_OUTPUT_BYTES as usize);
                    }
                    let result = match error {
                        Some(error) => Err(anyhow!(super::error_text_of(&error))),
                        None => result.context("Command Code ACP returned an empty result"),
                    };
                    let _ = prompt.reply.send(result);
                }
            }
            JsonRpcEvent::Notification { method, params } if method == "session/update" => {
                let update = &params["update"];
                // With no route attached, session/load may be replaying old
                // messages. Nautilo already has those in its native history.
                if params["sessionId"] == route.session_id && route.destination().is_some() {
                    for event in route.events.update(update) {
                        route.send(event);
                    }
                } else if route.destination().is_none()
                    && update["sessionUpdate"] == "available_commands_update"
                {
                    if let Some(session) = params["sessionId"].as_str() {
                        route.pending_commands = Some((session.into(), update.clone()));
                    }
                }
            }
            JsonRpcEvent::Request { id, method, params } => {
                if method != "session/request_permission" {
                    rpc.respond_error(
                        &id,
                        -32601,
                        &format!("Unsupported Command Code ACP request: {method}"),
                    );
                    route.send(json!({"kind":"raw","stream":"stderr","text":format!("Unsupported Command Code ACP request: {method}\n")}));
                    continue;
                }
                let destination = route.destination().map(|route| route.destination.clone());
                let rpc = rpc.clone();
                let daemon = daemon.clone();
                let mut cancellation = cancellation.clone();
                cancellation.borrow_and_update();
                if params["sessionId"] != route.session_id || destination.is_none() {
                    rpc.respond(&id, cancelled_permission());
                } else {
                    callbacks.spawn(async move {
                        let reply = tokio::select! {
                            biased;
                            _ = cancellation.changed() => cancelled_permission(),
                            reply = permission(daemon, destination.unwrap(), params) => reply,
                        };
                        rpc.respond(&id, reply);
                    });
                }
            }
            JsonRpcEvent::Transport(ProcessEvent::Stderr(text) | ProcessEvent::Stdout(text)) => {
                route.send(json!({"kind":"raw","stream":"stderr","text":text}));
            }
            JsonRpcEvent::Transport(
                ProcessEvent::Exit { .. } | ProcessEvent::Error(_) | ProcessEvent::Timeout { .. },
            ) => break,
            _ => {}
        }
    }
    let mut route = routing.lock().unwrap();
    route.finish(true);
    route.background = None;
    if let Some(tools) = &route.tools {
        tools.suspend();
    }
}

fn cancelled_permission() -> Value {
    json!({"outcome":{"outcome":"cancelled"}})
}

async fn permission(
    daemon: Option<Arc<dyn DaemonChannel>>,
    destination: ToolRoute,
    params: Value,
) -> Value {
    let Some(daemon) = daemon else {
        return cancelled_permission();
    };
    let tool = &params["toolCall"];
    let options = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["optionId"].is_string())
        .collect::<Vec<_>>();
    let question = tool["rawInput"]["question"].as_str().filter(|_| {
        tool["kind"] == "other"
            && tool["rawInput"]["options"]
                .as_array()
                .is_some_and(|answers| !answers.is_empty() && answers.len() == options.len())
            && options.iter().enumerate().all(|(index, option)| {
                option["kind"] == "allow_once" && option["optionId"] == format!("option_{index}")
            })
    });
    let choices = options.iter().map(|option| json!({
        "id":option["optionId"],"label":option["name"],"intent":if option["kind"].as_str().unwrap_or("").starts_with("reject") {"reject"} else {"approve"},
    })).collect::<Vec<_>>();
    let title = tool["title"].as_str().unwrap_or("Command Code");
    let input = if let Some(question) = question {
        json!({"kind":"question","title":title,"questions":[{"id":"choice","question":question,"options":choices}]})
    } else {
        let details = json!({"input":tool["rawInput"],"locations":tool["locations"],"risk":params["_meta"]["risk"]});
        let detail: String = serde_json::to_string_pretty(&details)
            .unwrap_or_default()
            .chars()
            .take(4_000)
            .collect();
        json!({"kind":"approval","title":title,"detail":detail,"options":choices})
    };
    let reply = match destination {
        ToolRoute::Run(run) => daemon.ask(&run, input).await,
        ToolRoute::Session(binding) => daemon.ask_session(&binding, input).await,
    };
    let selection = if question.is_some() {
        reply.pointer("/answers/choice/0").and_then(Value::as_str)
    } else {
        reply["optionId"].as_str()
    };
    let selected = selection
        .filter(|_| reply["outcome"] == "selected")
        .and_then(|selection| {
            options.into_iter().find(|option| {
                option["optionId"] == selection
                    || (question.is_some() && option["name"] == selection)
            })
        });
    match selected {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option["optionId"]}}),
        None => cancelled_permission(),
    }
}

fn mcp_servers(request: &Value) -> Result<Vec<Value>> {
    let pairs = |value: &Value| {
        value
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| json!({"name":name,"value":value}))
            .collect::<Vec<_>>()
    };
    request["mcpServers"].as_array().into_iter().flatten().map(|server| {
        let name = server["name"].as_str().context("MCP server name is missing")?;
        Ok(match server["transport"].as_str() {
            Some("stdio") => json!({"name":name,"command":server["command"].as_str().context("MCP command is missing")?,
                "args":server["args"].as_array().cloned().unwrap_or_default(),"env":pairs(&server["env"])}),
            Some("http") => json!({"type":"http","name":name,"url":server["url"].as_str().context("MCP URL is missing")?,"headers":pairs(&server["headers"])}),
            _ => anyhow::bail!("Unsupported Command Code ACP MCP transport"),
        })
    }).collect()
}
