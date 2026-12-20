//! Run pipeline — port of runtime/run-service.ts.
//! Owns provider turns: launch, event consumption, message persistence,
//! cancellation, steering, and per-session serialization.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use serde_json::{json, Map, Value};
use tokio::sync::watch;
use uuid::Uuid;

use crate::adapters::registry::AdapterRegistry;
use crate::adapters::model_config::configured_model_reasoning_effort;
use crate::adapters::{AdapterEvent, AdapterRun, AdapterStartRequest, TimeoutKind};
use crate::application::interaction_service::InteractionService;
use crate::application::session_context::{build_session_turn_context, TurnContextInput};
use crate::database::{Database, Repositories};
use crate::errors::{now_iso, CoreError, CoreResult, ErrorCode};
use crate::runtime::artifact_service::{artifact_input, ArtifactService};
use crate::runtime::event_service::EventService;
use crate::runtime::message_attachment_service::MessageAttachmentService;
use crate::runtime::orchestration::member_router::MemberRouter;
use crate::runtime::run_diff_collector as diff_collector;
use crate::runtime::run_workspace_snapshot::{capture_workspace_snapshot, WorkspaceSnapshot};
use crate::runtime::security::environment_policy::{build_environment, provider_environment_passthrough, isolate_login_profile};
use crate::runtime::security::{ApprovalService, CommandPolicyService, CredentialService, RedactionService};
use crate::runtime::session_run_queue::SessionRunQueue;
use crate::runtime::subagent_detection::subagent_meta;
use crate::runtime::run_log;
use crate::runtime::RuntimeToolProvider;
use crate::runtime::observability::AuditService;

const TERMINAL_RUN_STATUSES: [&str; 5] = ["completed", "failed", "timed_out", "crashed", "cancelled"];
#[path = "session_events.rs"]
mod session_events;
#[path = "native_history.rs"]
mod native_history;
#[path = "native_file_history.rs"]
mod native_file_history;

pub struct RunCompletion {
    pub run: Value,
    pub messages: Vec<Value>,
    pub final_message: Option<String>,
}

type CancelTurn = Box<dyn FnOnce() -> crate::adapters::BoxFuture<()> + Send>;

struct ActiveRun {
    session_id: String,
    cancel: Arc<tokio::sync::Mutex<Option<CancelTurn>>>,
    steer: Option<Arc<dyn Fn(String) -> crate::adapters::BoxFuture<CoreResult<()>> + Send + Sync>>,
    project_run_id: Option<String>,
    ingress: Arc<tokio::sync::Mutex<()>>,
}

/// Shared context for one run launch — mirrors RunContext.
#[derive(Clone, Default)]
pub struct RunContext {
    pub project_run_id: Option<String>,
    pub task_id: Option<String>,
    pub member_id: Option<String>,
    pub message_kind: Option<String>,
    pub working_directory: Option<String>,
    pub local_image_paths: Option<Vec<String>>,
    pub synchronize_provider_context: bool,
    pub presentation: Option<String>,
    pub provider_command: Option<String>,
    pub runtime_tool_version: Option<i64>,
    pub context_window_override: Option<i64>,
    pub queue_key: Option<String>,
    pub after_native_run: Option<String>,
    pub user_message_id: Option<String>,
    pub request_id: Option<String>,
    pub workflow: Option<Value>,
    pub workflow_reference: Option<Value>,
}

pub struct RunService {
    mcp_pool: std::sync::OnceLock<Arc<crate::runtime::mcp_pool::McpPool>>,
    pub request_logs: crate::runtime::request_log::RequestLogService,
    pub(crate) account_gateways: crate::runtime::account_gateway::AccountGateways,
    db: Arc<Mutex<Database>>,
    adapters: AdapterRegistry,
    events: Arc<EventService>,
    credentials: Arc<CredentialService>,
    command_policies: Arc<CommandPolicyService>,
    approvals: Arc<ApprovalService>,
    redaction: RedactionService,
    audit: Arc<AuditService>,
    artifacts: ArtifactService,
    session_queue: SessionRunQueue,
    runtime_tool_provider: RwLock<Option<Arc<dyn RuntimeToolProvider>>>,
    interactions: RwLock<Option<Arc<InteractionService>>>,
    terminals: RwLock<Option<Arc<crate::runtime::terminal_service::TerminalService>>>,
    active: Arc<Mutex<HashMap<String, ActiveRun>>>,
    output_tails: Arc<Mutex<HashMap<String, String>>>,
    message_buffers: Arc<Mutex<HashMap<String, HashMap<session_events::MessageKey, session_events::BufferedMessage>>>>,
    touched_files: Arc<Mutex<HashMap<String, HashMap<String, (String, String)>>>>,
    workspace_baselines: Arc<Mutex<HashMap<String, WorkspaceSnapshot>>>,
    completion_waiters: Arc<Mutex<HashMap<String, tokio::sync::oneshot::Receiver<RunCompletionSnapshot>>>>,
    native_origins: Mutex<HashMap<(String,String,String),session_events::NativeOrigin>>,
    session_event_gates: Mutex<HashMap<String, std::sync::Weak<session_events::SessionEventGate>>>,
    title_gates: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
}

/// Serializable view of a finished run (orchestration consumes it later).
#[derive(Clone)]
pub struct RunCompletionSnapshot {
    pub run: Value,
    pub failure_detail: Option<String>,
    pub final_message: Option<String>,
}

impl RunService {
    async fn native_composer_resources(&self, session: &Value, agent: &Value) -> CoreResult<Vec<Value>> {
        let provider = agent["providerId"].as_str().unwrap_or("");
        let (cwd, context) = {
            let db = self.db.lock().unwrap();
            let cwd = crate::application::composer_references::project_root(&db.raw, session)?.unwrap_or_default();
            let mut context = session.clone();
            if let Some(id) = session["id"].as_str().filter(|_|session["providerSessionId"].is_string()) {
                let latest = Repositories::new(&db.raw).events().latest_type(id, "provider.commands_updated")?;
                if let Some(event) = latest.filter(|event|event["payload"]["providerId"] == provider) {
                    context["commands"] = event["payload"]["commands"].clone();
                }
            }
            (cwd, context)
        };
        let mut items = self.adapters.get(provider)?.native_resources(agent, &cwd, &context).await?;
        for item in &mut items { item["providerIds"] = json!([provider]); }
        Ok(items)
    }

    pub(crate) async fn composer_catalog(&self, scope: &Value) -> CoreResult<Vec<Value>> {
        use crate::application::composer_references;
        let (session, agent) = composer_references::scope(&self.db.lock().unwrap().raw, scope)?;
        let native = self.native_composer_resources(&session, &agent).await?;
        composer_references::catalog(&self.db.lock().unwrap().raw, &agent, native)
    }

    pub(crate) async fn composer_mcp_tools(&self, scope: &Value, id: &str) -> CoreResult<Value> {
        use crate::application::composer_references;
        use crate::runtime::service_probe::{report, step, finish};
        let (session, agent) = composer_references::scope(&self.db.lock().unwrap().raw, scope)?;
        let provider = agent["providerId"].as_str().unwrap_or("");
        let native = agenthub_plugin_sdk::native_resources::is_native(id);
        let capability = if native {
            self.native_composer_resources(&session, &agent).await?.into_iter().find(|item| item["id"] == id)
        } else { Repositories::new(&self.db.lock().unwrap().raw).capabilities().get(id)? }
            .filter(|item|item["kind"] == "mcp" && composer_references::enabled_for(item, provider))
            .ok_or_else(||crate::errors::not_found("capability", id))?;
        let server = capability_to_mcp_server(&capability).ok_or_else(||invalid_field("capabilityId", "MCP server is unavailable"))?;
        let name = if native { capability["name"].as_str() } else { server["name"].as_str() }.unwrap_or_default();
        let started = std::time::Instant::now();
        let mut diagnostic = report(id, capability["updatedAt"].as_str().unwrap_or(""), "mcp_handshake");
        let tools = self.adapters.get(provider)?.resident_mcp_tools(&agent, &session, name).await;
        let tools = if tools.is_none() && !native {
            let cwd = composer_references::project_root(&self.db.lock().unwrap().raw, &session)?.unwrap_or_default();
            if let Some(pool) = self.mcp_pool.get() { pool.available_tools(&server, &cwd).await } else { None }
        } else { tools };
        if let Some(tools) = tools {
            step(&mut diagnostic, "initialize", "passed", started, None, None);
            let tools = tools.into_iter().filter_map(|tool|Some(json!({"name":tool["name"].as_str()?}))).collect::<Vec<_>>();
            diagnostic["toolCount"] = json!(tools.len());
            diagnostic["tools"] = json!(tools);
        } else {
            step(&mut diagnostic, "initialize", "failed", started, Some("MCP_NOT_RESIDENT"), None);
        }
        Ok(finish(diagnostic, started))
    }

    pub(crate) async fn validate_composer_references(&self, session: &Value, agent: &Value, input: &Value) -> CoreResult<crate::application::composer_references::ComposerReferences> {
        use crate::application::composer_references;
        let native = if composer_references::needs_native(input) {
            let agent = crate::application::connection_service::resolve_session_connection(&self.db.lock().unwrap().raw, session, agent)?.0;
            self.native_composer_resources(session, &agent).await?
        } else { Vec::new() };
        composer_references::resolve(&self.db.lock().unwrap().raw, input, agent, &native)
    }

    pub fn start_mcp_pool(&self) -> anyhow::Result<()> {
        let pool = crate::runtime::mcp_pool::McpPool::start()?;
        let (servers, cwd) = {
            let db = self.db.lock().unwrap();
            let repos = Repositories::new(&db.raw);
            let servers = repos.capabilities().list_default()?.iter()
                .filter(|capability| capability["enabled"] == true && capability["providerIds"].as_array().is_some_and(|ids| !ids.is_empty()))
                .filter_map(capability_to_mcp_server).collect::<Vec<_>>();
            let projects = repos.projects().list_default()?;
            let cwd = projects.iter().max_by_key(|project| project["updatedAt"].as_str().unwrap_or(""))
                .and_then(|project| project["rootPath"].as_str()).map(str::to_string);
            (servers, cwd)
        };
        if let Some(cwd) = cwd {
            for server in servers { pool.prewarm(&server, &cwd); }
        }
        let _ = self.mcp_pool.set(pool);
        Ok(())
    }
    pub async fn close_mcp_pool(&self) {
        if let Some(pool) = self.mcp_pool.get() { pool.close().await; }
    }
    fn pool_mcp_request(&self, request: &mut AdapterStartRequest) -> Vec<crate::runtime::mcp_pool::Binding> {
        let Some(pool) = self.mcp_pool.get() else { return Vec::new() };
        let mut bindings = Vec::new();
        request.env.get_or_insert_with(HashMap::new).extend(pool.environment());
        if let Some(servers) = &mut request.mcp_servers {
            for server in servers {
                if let Some(binding) = pool.binding(server, &request.cwd) { bindings.push(binding); }
                pool.prewarm(server, &request.cwd);
                *server = pool.bind(server, &request.cwd);
            }
        }
        bindings
    }
    pub async fn generate_session_title(&self, session_id: &str) -> CoreResult<Value> {
        let gate = {
            let mut gates = self.title_gates.lock().unwrap();
            gates.retain(|_, gate| gate.strong_count() > 0);
            let gate = gates.get(session_id).and_then(std::sync::Weak::upgrade).unwrap_or_else(|| Arc::new(tokio::sync::Mutex::new(())));
            gates.insert(session_id.into(), Arc::downgrade(&gate));
            gate
        };
        let _guard = gate.lock().await;
        let result = crate::runtime::session_title::generate(self.db.clone(),self.credentials.clone(),session_id).await?;
        if result["changed"] == true {
            let session = Repositories::new(&self.db.lock().unwrap().raw).sessions().get(session_id)?;
            if let Some(session) = session {
                self.events.append_for_session(&session, &json!({}), "session.title_changed", json!({"title":result["title"]}))?;
            }
        }
        Ok(result)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Arc<Mutex<Database>>,
        adapters: AdapterRegistry,
        events: Arc<EventService>,
        credentials: Arc<CredentialService>,
        command_policies: Arc<CommandPolicyService>,
        approvals: Arc<ApprovalService>,
        redaction: RedactionService,
        audit: Arc<AuditService>,
    ) -> Arc<Self> {
        Arc::new(Self {
            mcp_pool: std::sync::OnceLock::new(),
            request_logs: crate::runtime::request_log::RequestLogService::new(db.clone(), redaction.clone()),
            account_gateways: crate::runtime::account_gateway::AccountGateways::new(db.clone(),credentials.clone(),adapters.clone()),
            artifacts: ArtifactService::new(db.clone()),
            db,
            adapters,
            events,
            credentials,
            command_policies,
            approvals,
            redaction,
            audit,
            session_queue: SessionRunQueue::default(),
            runtime_tool_provider: RwLock::new(None),
            interactions: RwLock::new(None),
            terminals: RwLock::new(None),
            active: Arc::new(Mutex::new(HashMap::new())),
            output_tails: Arc::new(Mutex::new(HashMap::new())),
            message_buffers: Arc::new(Mutex::new(HashMap::new())),
            touched_files: Arc::new(Mutex::new(HashMap::new())),
            workspace_baselines: Arc::new(Mutex::new(HashMap::new())),
            completion_waiters: Arc::new(Mutex::new(HashMap::new())),
            native_origins: Mutex::new(HashMap::new()),
            session_event_gates: Mutex::new(HashMap::new()),
            title_gates: Mutex::new(HashMap::new()),
        })
    }

    pub fn set_runtime_tool_provider(&self, provider: Arc<dyn RuntimeToolProvider>) {
        *self.runtime_tool_provider.write().unwrap() = Some(provider);
    }

    pub fn set_interaction_service(&self, interactions: Arc<InteractionService>) {
        *self.interactions.write().unwrap() = Some(interactions);
    }
    pub fn set_terminal_service(&self,terminals:Arc<crate::runtime::terminal_service::TerminalService>){*self.terminals.write().unwrap()=Some(terminals);}
    pub fn native_request(&self,session_id:&str)->CoreResult<(Value,AdapterStartRequest)> {
        let (session,agent,connection,project)={
            let db=self.db.lock().unwrap();let repos=Repositories::new(&db.raw);
            let session=repos.sessions().get(session_id)?.ok_or_else(||crate::errors::not_found("session",session_id))?;
            let id=crate::application::session_service::effective_agent_id(&db.raw,&session)?;
            let agent=repos.agents().get(&id)?.ok_or_else(||crate::errors::not_found("agent",&id))?;
            let (agent,connection)=crate::application::connection_service::resolve_session_connection(&db.raw,&session,&agent)?;
            let project=repos.projects().get(session["projectId"].as_str().unwrap_or(""))?.ok_or_else(||crate::errors::not_found("project",""))?;
            (session,agent,connection,project)
        };
        let descriptor=self.adapters.get(agent["providerId"].as_str().unwrap_or(""))?.descriptor();
        let policy=self.command_policies.get(project["policyId"].as_str().unwrap_or("default"))?;
        let evaluation=self.command_policies.evaluate(&json!({"policyId":policy["id"],"command":agent["executable"],"args":agent["baseArgs"],"source":"agent"}))?;
        if evaluation["action"]=="blocked" {
            return Err(CoreError::details(ErrorCode::CommandBlocked, Map::from_iter([
                ("command".into(), agent["executable"].clone()), ("ruleId".into(), evaluation["ruleId"].clone())
            ])));
        }
        // Opening the user's configured native CLI is a direct UI action.
        // Its own tool permissions remain in the Harness; do not add a host
        // launch approval before displaying the native terminal.
        let mut additions=provider_environment_passthrough(&agent,Some(&descriptor));
        if connection.is_none(){additions.extend(self.credentials_environment(agent["id"].as_str().unwrap_or(""),agent["providerId"].as_str().unwrap_or("")));}
        let env=build_environment(Some(&policy),additions);
        let env=match connection {Some(connection)=>crate::application::connection_service::connection_environment_with_descriptor(&agent,&connection,&self.credentials,env,Some(&descriptor))?,None=>isolate_login_profile(&agent,env)?};
        let cwd = session["nativeWorkingDirectory"].as_str().unwrap_or_else(||project["rootPath"].as_str().unwrap_or(""));
        let mut request=AdapterStartRequest{instance:agent.clone(),local_session_id:Some(session_id.into()),cwd:cwd.into(),
            model:session["model"].as_str().map(str::to_string),reasoning_effort:session["reasoningEffort"].as_str().map(str::to_string),permission_mode:session["permissionMode"].as_str().map(str::to_string),agent_mode:session["agentMode"].as_str().map(str::to_string),
            service_tier:session["serviceTier"].as_str().map(str::to_string),env:Some(env),skills:Some(self.resolve_skills(&agent)),mcp_servers:Some(self.resolve_mcp_servers(&agent, session_id)?),..Default::default()};
        request.env.get_or_insert_with(HashMap::new).insert("NAUTILO_MCP_SCOPE".into(),json!({"connectionId":session["connectionId"],"revision":session["connectionRevision"]}).to_string());
        self.pool_mcp_request(&mut request);
        Ok((session,request))
    }

    pub fn requires_provider_recovery(&self, session:&Value, agent:&Value)->bool {
        let Some(adapter)=self.adapters.find(agent["providerId"].as_str().unwrap_or("")) else {return true};
        if !adapter.capabilities().native_resume {return true}
        let descriptor=adapter.descriptor();
        descriptor["nativeContextVersion"].as_str().is_some_and(|version|session["providerContextVersion"].as_str()!=Some(version))
    }

    // The workflow service calls this after persisting a valid submission for
    // this run. Keep the turn reserved until its adapter finishes stopping.
    pub(crate) fn finish_submitted_workflow_turn(self: &Arc<Self>, run_id: &str) {
        let (turn, session_id) = {
            let active = self.active.lock().unwrap();
            let Some(run) = active.get(run_id) else { return };
            (run.cancel.clone(), run.session_id.clone())
        };
        let Ok(mut stopping) = turn.try_lock_owned() else { return };
        let Some(cancel) = stopping.take() else { return };
        let service = self.clone_handle();
        tokio::spawn(async move {
            tokio::join!(cancel(), service.account_gateways.cancel_session(&session_id));
            drop(stopping);
        });
    }

    pub async fn cancel(&self, run_id: &str) -> CoreResult<()> {
        run_log::run_event(run_id, "cancel_request", json!({}));
        let active = self.active.lock().unwrap().remove(run_id);
        let existing = Repositories::new(&self.db.lock().unwrap().raw).runs().get(run_id)?;
        if let Some(existing) = existing.as_ref().filter(|_| active.is_some()) {
            let mut updated = existing.as_object().cloned().unwrap_or_default();
            updated.insert("status".to_string(), json!("cancelling"));
            Repositories::new(&self.db.lock().unwrap().raw).runs().save(&Value::Object(updated))?;
        }
        if let Some(session_id)=existing.as_ref().and_then(|r|r["sessionId"].as_str()){self.account_gateways.cancel_session(session_id).await;}
        let Some(active) = active else {
            if let Some(existing) = existing {
                let status = existing.get("status").and_then(Value::as_str).unwrap_or("");
                if !TERMINAL_RUN_STATUSES.contains(&status) {
                    let mut updated = existing.as_object().cloned().unwrap_or_default();
                    updated.insert("status".to_string(), json!("cancelled"));
                    updated.insert("endedAt".to_string(), json!(now_iso()));
                    updated.insert("failureCode".to_string(), json!("RUN_CANCELLED"));
                    let updated = Value::Object(updated);
                    Repositories::new(&self.db.lock().unwrap().raw).runs().save(&updated)?;
                    self.record_cancelled(&updated);
                    let session_id = existing.get("sessionId").and_then(Value::as_str).unwrap_or("").to_string();
                    self.update_session_status(&session_id, "idle");
                }
            }
            return Ok(());
        };
        // Resolve any pending provider approvals for this run right away.
        // Otherwise the plugin-side interaction handler stays parked on its
        // oneshot and the run's own stream never finalizes.
        if let Some(interactions) = self.interactions.read().unwrap().clone() {
            interactions.cancel_for_run(run_id);
        }
        {
            let mut stopping = active.cancel.lock().await;
            if let Some(cancel) = stopping.take() {
                cancel().await;
            }
        }
        let latest = Repositories::new(&self.db.lock().unwrap().raw).runs().get(run_id)?.or(existing);
        if let Some(latest) = latest {
            let mut updated = latest.as_object().cloned().unwrap_or_default();
            updated.insert("status".to_string(), json!("cancelled"));
            updated.insert("endedAt".to_string(), json!(now_iso()));
            updated.insert("failureCode".to_string(), json!("RUN_CANCELLED"));
            Repositories::new(&self.db.lock().unwrap().raw).runs().save(&Value::Object(updated))?;
            let session_id = latest.get("sessionId").and_then(Value::as_str).unwrap_or("").to_string();
            self.update_session_status(&session_id, "idle");
            let mut audit_record = Map::new();
            audit_record.insert("actorType".to_string(), json!("system"));
            audit_record.insert("actorId".to_string(), json!("core-daemon"));
            audit_record.insert("action".to_string(), json!("run.cancelled"));
            audit_record.insert("resourceType".to_string(), json!("run"));
            audit_record.insert("resourceId".to_string(), json!(run_id));
            audit_record.insert("outcome".to_string(), json!("success"));
            self.audit.record(audit_record);
        }
        Ok(())
    }

    pub async fn cancel_project_run(&self, project_run_id: &str) -> CoreResult<()> {
        let run_ids: Vec<String> = self
            .active
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, active)| active.project_run_id.as_deref() == Some(project_run_id))
            .map(|(run_id, _)| run_id.clone())
            .collect();
        for run_id in run_ids {
            self.cancel(&run_id).await?;
        }
        Ok(())
    }

    /// True when the session's in-flight turn can accept immediate guidance.
    pub fn can_steer(&self, session_id: &str) -> bool {
        self.active
            .lock()
            .unwrap()
            .values()
            .any(|run| run.session_id == session_id && run.steer.is_some())
    }

    pub(crate) fn active_run_id(&self, session_id: &str) -> Option<String> {
        self.active.lock().unwrap().iter()
            .find(|(_, run)| run.session_id == session_id)
            .map(|(id, _)| id.clone())
    }

    /// Sends new user guidance into an in-flight provider turn.
    pub async fn steer_session(&self, session_id: &str, input: &str, record: impl FnOnce(&str) -> CoreResult<()> + Send) -> CoreResult<()> {
        self.steer_turn(session_id, None, input, record).await
    }

    pub(crate) async fn steer_turn(&self, session_id: &str, expected_run: Option<&str>, input: &str, record: impl FnOnce(&str) -> CoreResult<()> + Send) -> CoreResult<()> {
        let (run_id, steer, ingress) = {
            let active = self.active.lock().unwrap();
            let (id, run) = active.iter().find(|(id, run)| run.session_id == session_id && expected_run.is_none_or(|expected| expected == id.as_str()))
                .ok_or_else(|| invalid_field("sessionId", "There is no active run to guide."))?;
            (id.clone(), run.steer.clone(), run.ingress.clone())
        };
        let Some(steer) = steer else {
            return Err(invalid_field("sessionId", "The active provider does not support immediate guidance. Use Queue instead."));
        };
        let _ingress = ingress.lock().await;
        if expected_run.is_some() && !self.active.lock().unwrap().contains_key(&run_id) {
            return Err(invalid_field("sessionId", "The recipient turn has ended."));
        }
        steer(input.to_string()).await?;
        record(&run_id)
    }

    // Antigravity acknowledges a SECOND native prompt. Do not hold the event-ingress
    // gate while awaiting it: the original turn's completion must remain observable.
    pub(crate) fn steer_antigravity_exact(&self, session_id:&str, run_id:&str, text:&str)->crate::adapters::BoxFuture<&'static str> {
        let steer = {
            let active=self.active.lock().unwrap();
            active.get(run_id).filter(|r|r.session_id==session_id).and_then(|r|r.steer.clone())
        };
        let Some(steer)=steer else{return Box::pin(async{"not_sent"})};
        let live=Repositories::new(&self.db.lock().unwrap().raw).runs().get(run_id).ok().flatten();
        if live.is_none_or(|r|r["sessionId"]!=session_id || matches!(r["status"].as_str(),Some("cancelling"|"cancelled"|"completed"|"failed"|"timed_out"|"crashed"))) {
            return Box::pin(async{"not_sent"});
        }
        let ticket=steer(text.into());
        Box::pin(async move {match ticket.await {
            Ok(())=>"accepted",
            Err(error) if error.to_string().contains("STEER_NOT_SENT:")=>"not_sent",
            Err(_)=>"unconfirmed",
        }})
    }
    pub(crate) async fn promote_antigravity<F,Fut>(&self,session:&str,key:&str,send:F)->CoreResult<bool>
    where F:FnOnce()->Fut, Fut:std::future::Future<Output=CoreResult<()>> {
        self.session_queue.promote_pending(session,key,send).await
    }

    /// Awaits the terminal snapshot of a run launched via start().
    pub async fn wait_completion(&self, run_id: &str) -> Option<RunCompletionSnapshot> {
        let receiver = self.completion_waiters.lock().unwrap().remove(run_id);
        let receiver = receiver?;
        receiver.await.ok()
    }

    /// Serializes the turn per session and returns the run id once launched.
    pub async fn start(self: &Arc<Self>, session: &Value, agent: &Value, prompt: &str, mut context: RunContext) -> CoreResult<String> {
        let request_id = self.request_logs.begin(session, agent, context.provider_command.as_deref().unwrap_or("message"), context.user_message_id.as_deref().or(context.queue_key.as_deref()));
        context.request_id = Some(request_id.clone());
        let service = self.clone_handle();
        let session = session.clone();
        let agent = agent.clone();
        let prompt = prompt.to_string();
        let queue_key = context.queue_key.clone();
        let session_id = session.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        // Heal orphaned interaction requests before the run's events make the
        // renderer re-read the journal — a replayed request would otherwise
        // resurrect a card whose pending entry died with an older daemon.
        if let Some(interactions) = self.interactions.read().unwrap().clone() {
            interactions.heal_orphaned(&session_id);
        }
        let (result_sender, result_receiver) = tokio::sync::oneshot::channel();
        self.session_queue
            .enqueue_launch(&session_id, queue_key.as_deref(), move || async move {
                service.request_logs.mark(&request_id,"preparing");
                let parent_closed=context.after_native_run.as_deref().is_some_and(|id| {
                    !Repositories::new(&service.db.lock().unwrap().raw).runs().get(id).ok().flatten().is_some_and(|r|
                        r["sessionId"]==session["id"] && r["status"]=="completed")
                });
                let launched = if parent_closed{Err(invalid_field("sessionId","Queued message not started: previous turn was stopped or did not complete."))}
                    else{service.launch_now(&session, &agent, &prompt, context).await};
                match launched {
                    Ok((run_id, completion)) => {
                        let _ = result_sender.send(Ok(run_id.clone()));
                        Ok((run_id, completion))
                    }
                    Err(error) => {
                        service.request_logs.finish(&request_id,"failed",Some(&error.0.code),Some(&error.to_string()));
                        let message = error.to_string();
                        let _ = result_sender.send(Err(error));
                        Err(message)
                    }
                }
            })
            .await;
        match result_receiver.await {
            Ok(Ok(run_id)) => Ok(run_id),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(CoreError::reason(ErrorCode::RunStartFailed, "run launch channel closed")),
        }
    }

    fn clone_handle(self: &Arc<Self>) -> Arc<Self> {
        Arc::clone(self)
    }

    /// Withdraws a queued (not yet started) turn by its queue key.
    pub fn session_busy(&self, session_id: &str) -> bool { self.session_queue.busy(session_id) }
    pub fn run_active(&self, run_id: &str) -> bool { self.active.lock().unwrap().contains_key(run_id) }
    pub fn workflow_capabilities(&self, agent:&Value)->CoreResult<Value> {
        let adapter=self.adapters.get(agent["providerId"].as_str().unwrap_or(""))?;
        let capabilities=adapter.capabilities();
        Ok(json!({"nativeResume":capabilities.native_resume,"structuredOutput":capabilities.structured_output,"textOutput":capabilities.text_output,"nativeExperience":adapter.native_capabilities(agent)}))
    }

    pub fn cancel_queued(&self, session_id: &str, key: &str) -> bool {
        let cancelled=self.session_queue.cancel_pending(session_id, key);
        if cancelled{self.request_logs.cancel_queued(session_id,key);}cancelled
    }

    pub async fn steer_queued(&self, session_id: &str, key: &str, text: &str, record: impl FnOnce(&str) -> CoreResult<()> + Send) -> CoreResult<bool> {
        self.session_queue.promote_pending(session_id, key, || self.steer_session(session_id, text, record)).await
    }

    async fn launch_now(
        self: &Arc<Self>,
        session: &Value,
        agent: &Value,
        prompt: &str,
        mut context: RunContext,
    ) -> CoreResult<(String, watch::Receiver<bool>)> {
        let terminals=self.terminals.read().unwrap().clone();
        let _ownership=if let Some(terminals)=terminals.as_ref(){Some(terminals.lock_session(session["id"].as_str().unwrap_or("")).await)}else{None};
        if terminals.as_ref().is_some_and(|terminals|terminals.owns(session["id"].as_str().unwrap_or(""))){return Err(invalid_field("sessionId","会话正在原生终端中运行，请先结束终端，再继续聊天。"));}
        let sync=self.reconcile_native_history_locked(session["id"].as_str().unwrap_or(""),true).await?;
        if !matches!(sync["status"].as_str(),Some("none"|"synced"|"unsupported")) {return Err(invalid_field("nativeHistory",sync["error"].as_str().unwrap_or("正在同步原生会话，请稍后继续聊天。")));}
        // Re-read after reaching the head of the queue. Its predecessor may
        // have learned a native thread id or saved newer settings meanwhile.
        let mut latest_session = Repositories::new(&self.db.lock().unwrap().raw)
            .sessions()
            .get(session.get("id").and_then(Value::as_str).unwrap_or(""))?
            .unwrap_or_else(|| session.clone());
        if latest_session.get("projectId") != session.get("projectId")
            || latest_session.get("agentInstanceId") != session.get("agentInstanceId")

        {
            return Err(invalid_field("sessionId", "The session target changed while this turn was queued. Send the message again."));
        }
        let binding_changed = latest_session.get("connectionId") != session.get("connectionId") || latest_session.get("connectionRevision") != session.get("connectionRevision");
        // A queued request owns the connection selection captured when it was submitted.
        for field in ["connectionId","connectionRevision","model","reasoningEffort","antigravityEffortMode","serviceTier"] {
            if let Some(value) = session.get(field) { latest_session[field] = value.clone(); }
            else { latest_session.as_object_mut().unwrap().remove(field); }
        }
        if binding_changed {
            for field in ["providerSessionId","providerContextSyncedAt","providerContextWindow","runtimeToolVersion"] {
                if let Some(value) = session.get(field) { latest_session[field] = value.clone(); }
                else { latest_session.as_object_mut().unwrap().remove(field); }
            }
        }
        let session = &latest_session;
        let (mut resolved_agent, bound_connection) = {
            let db = self.db.lock().unwrap();
            crate::application::connection_service::resolve_session_connection(&db.raw, session, agent)?
        };
        if resolved_agent["providerId"]=="antigravity" {
            resolved_agent["providerOptions"]["nautiloEffortMode"]=session["antigravityEffortMode"].clone();
        }
        let agent = &resolved_agent;
        let session_id = session["id"].as_str().unwrap_or("");
        let attached = {
            let db = self.db.lock().unwrap();
            let message = match context.user_message_id.as_deref().or(context.queue_key.as_deref()) {
                Some(id) => Repositories::new(&db.raw).sessions().message(session_id, id)?,
                None => None,
            };
            message.map(|mut value| value["references"].take()).unwrap_or(Value::Null)
        };
        let native = if crate::application::composer_references::needs_native(&attached) {
            self.native_composer_resources(session, agent).await?
        } else { Vec::new() };
        let references = crate::application::composer_references::resolve(&self.db.lock().unwrap().raw, &attached, agent, &native)?;
        let mcp_servers = self.resolve_mcp_servers(agent, session_id)?;
        let mut prompt = prompt.to_string();
        references.append_to_prompt(&mut prompt);
        // An explicit per-model context window from the instance editor wins;
        // live discovery only runs when nothing is configured.
        let session_model = session.get("model").and_then(Value::as_str).unwrap_or("");
        let models = agent.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
        let configured_model = models.iter().find(|entry| entry.get("id").and_then(Value::as_str).map(str::trim) == Some(session_model));
        if configured_model.and_then(|entry| entry.get("enabled")).and_then(Value::as_bool) == Some(false) {
            return Err(invalid_field("model", "This model is disabled. Choose an enabled model."));
        }
        let reasoning_effort = session.get("reasoningEffort").filter(|_| !(agent["providerId"]=="antigravity" && session["antigravityEffortMode"]=="native")).and_then(Value::as_str)
            .map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
            .or_else(|| {
                if agent["providerId"]=="antigravity" {return None;} // No override: agy owns the default.
                let anthropic_bridge = agent.get("providerId").and_then(Value::as_str) == Some("codex")
                    && agent.pointer("/providerOptions/wireApi").and_then(Value::as_str) == Some("anthropic");
                if anthropic_bridge {
                    // Preserve an explicit default, but do not interpret a legacy list of
                    // advertised efforts as a user choice for an unsupported conversion.
                    configured_model.and_then(|model| model.get("defaultReasoningEffort"))
                        .and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
                } else {
                    configured_model.and_then(configured_model_reasoning_effort)
                }
            });
        let configured_context_window = models
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(session_model))
            .and_then(|entry| entry.get("contextWindow"))
            .and_then(Value::as_i64)
            .or_else(|| {
                if session_model.is_empty() && models.len() == 1 {
                    models[0].get("contextWindow").and_then(Value::as_i64)
                } else {
                    None
                }
            });
        // A window previously reported by the provider itself wins over the
        // configured catalog entry — catalogs go stale (K3-256k catalogs
        // 256k while the provider actually runs 1M), and the kimi usage
        // fallback divides by this value.
        let mut context_window = session
            .get("providerContextWindow")
            .and_then(Value::as_i64)
            .filter(|window| *window > 0)
            .or(configured_context_window);
        let provider_id = agent.get("providerId").and_then(Value::as_str).unwrap_or("");
        if context_window.is_none() && bound_connection.is_none() {
            let discovery = self.adapters
                .find(provider_id)
                .map(|adapter| adapter.descriptor().get("contextWindowDiscovery").and_then(Value::as_bool) == Some(true))
                .unwrap_or(false);
            if discovery {
                let catalog = self.adapters.list_models_for_run(agent).await;
                let model_id = if session_model.is_empty() {
                    catalog.as_ref().and_then(|c| c.get("defaultModel")).and_then(Value::as_str).map(str::to_string)
                } else {
                    Some(session_model.to_string())
                };
                context_window = catalog
                    .as_ref()
                    .and_then(|c| c.get("models"))
                    .and_then(Value::as_array)
                    .and_then(|models| {
                        models
                            .iter()
                            .find(|model| Some(model.get("id").and_then(Value::as_str).unwrap_or("")) == model_id.as_deref())
                            .and_then(|model| model.get("contextWindow"))
                            .and_then(Value::as_i64)
                    });
            }
        }

        let project = Repositories::new(&self.db.lock().unwrap().raw)
            .projects()
            .get(session.get("projectId").and_then(Value::as_str).unwrap_or(""))?;
        let policy_id = project.as_ref().and_then(|p| p.get("policyId")).and_then(Value::as_str).unwrap_or("default");
        let policy = self.command_policies.get(policy_id)?;
        let command_evaluation = self.command_policies.evaluate(&json!({
            "policyId": policy.get("id").cloned().unwrap_or_else(|| json!("default")),
            "command": agent.get("executable").cloned().unwrap_or(Value::Null),
            "args": agent.get("baseArgs").cloned().unwrap_or_else(|| json!([])),
            "source": "agent"
        }))?;
        let member_id = context.member_id.clone().or_else(|| session.get("memberId").and_then(Value::as_str).map(str::to_string));
        if command_evaluation.get("action").and_then(Value::as_str) == Some("blocked") {
            let mut details = Map::new();
            details.insert("actorType".to_string(), json!("agent"));
            details.insert("actorId".to_string(), member_id.clone().map(Value::String).unwrap_or(Value::Null));
            details.insert("action".to_string(), json!("command.blocked"));
            details.insert("resourceType".to_string(), json!("agentInstance"));
            details.insert("resourceId".to_string(), agent.get("id").cloned().unwrap_or(Value::Null));
            details.insert("outcome".to_string(), json!("denied"));
            details.insert("details".to_string(), json!({
                "command": agent.get("executable").cloned().unwrap_or(Value::Null),
                "ruleId": command_evaluation.get("ruleId").cloned().unwrap_or(Value::Null)
            }));
            self.audit.record(details);
            let mut error_details = Map::new();
            error_details.insert("command".to_string(), agent.get("executable").cloned().unwrap_or(Value::Null));
            error_details.insert("ruleId".to_string(), command_evaluation.get("ruleId").cloned().unwrap_or(Value::Null));
            return Err(CoreError::details(ErrorCode::CommandBlocked, error_details));
        }
        if command_evaluation.get("action").and_then(Value::as_str) == Some("approval") {
            let operation = format!("agent.launch:{}", agent.get("id").and_then(Value::as_str).unwrap_or(""));
            if !self.approvals.authorize(
                &operation,
                project.as_ref().and_then(|p| p.get("id")).and_then(Value::as_str),
                context.project_run_id.as_deref(),
                context.task_id.as_deref(),
                session.get("id").and_then(Value::as_str),
            )? {
                let approval = self.approvals.request(&json!({
                    "category": "command",
                    "operation": operation,
                    "summary": format!("Launch {}", agent.get("displayName").and_then(Value::as_str).unwrap_or("")),
                    "projectId": project.as_ref().and_then(|p| p.get("id")).cloned().unwrap_or(Value::Null),
                    "projectRunId": context.project_run_id.clone(),
                    "taskId": context.task_id.clone(),
                    "sessionId": session.get("id").cloned().unwrap_or(Value::Null),
                    "requestedBy": member_id.clone()
                }))?;
                {
                    let db = self.db.lock().unwrap();
                    let sessions = Repositories::new(&db.raw).sessions();
                    let current = sessions.get(session.get("id").and_then(Value::as_str).unwrap_or(""))?
                        .unwrap_or_else(|| session.clone());
                    let mut waiting = current.as_object().cloned().unwrap_or_default();
                    waiting.insert("status".to_string(), json!("waiting_approval"));
                    waiting.insert("updatedAt".to_string(), json!(now_iso()));
                    sessions.save(&Value::Object(waiting))?;
                }
                let _ = self.events.append_for_session(
                    session,
                    &json!({ "projectRunId": context.project_run_id, "taskId": context.task_id }),
                    "approval.requested",
                    json!({
                        "approvalId": approval.get("id").cloned().unwrap_or(Value::Null),
                        "category": "command",
                        "summary": approval.get("summary").cloned().unwrap_or(Value::Null),
                        "operation": operation
                    }),
                );
                let mut audit_record = Map::new();
                audit_record.insert("actorType".to_string(), json!("agent"));
                audit_record.insert("actorId".to_string(), member_id.clone().map(Value::String).unwrap_or(Value::Null));
                audit_record.insert("action".to_string(), json!("command.approval_requested"));
                audit_record.insert("resourceType".to_string(), json!("approval"));
                audit_record.insert("resourceId".to_string(), approval.get("id").cloned().unwrap_or(Value::Null));
                audit_record.insert("outcome".to_string(), json!("success"));
                self.audit.record(audit_record);
                let mut error_details = Map::new();
                error_details.insert("approvalId".to_string(), approval.get("id").cloned().unwrap_or(Value::Null));
                return Err(CoreError::details(ErrorCode::CommandApprovalRequired, error_details));
            }
        }

        let descriptor = self.adapters.find(provider_id).map(|a| a.descriptor());
        let mut additions = provider_environment_passthrough(agent, descriptor.as_ref());
        if bound_connection.is_none() {
            additions.extend(self.credentials_environment(agent.get("id").and_then(Value::as_str).unwrap_or(""), provider_id));
        }
        let environment = build_environment(Some(&policy), additions);
        let environment = match bound_connection.as_ref() {
            Some(connection) => crate::application::connection_service::connection_environment_with_descriptor(agent, connection, &self.credentials, environment, descriptor.as_ref())?,
            None => isolate_login_profile(agent, environment)?,
        };

        let run_id = Uuid::new_v4().to_string();
        let started_at = now_iso();
        let mut run = Map::new();
        run.insert("id".to_string(), json!(run_id));
        if let Some(id) = &context.project_run_id {
            run.insert("projectRunId".to_string(), json!(id));
        }
        if let Some(id) = &context.task_id {
            run.insert("taskId".to_string(), json!(id));
        }
        run.insert("sessionId".to_string(), session.get("id").cloned().unwrap_or(Value::Null));
        run.insert("agentInstanceId".to_string(), agent.get("id").cloned().unwrap_or(Value::Null));
        for field in ["connectionId","connectionRevision","model"] { if let Some(value) = session.get(field) { run.insert(field.into(),value.clone()); } }
        if let Some(pricing) = configured_model.and_then(|model| model.get("pricing")) { run.insert("pricingSnapshot".into(),pricing.clone()); }
        run.insert("memberId".to_string(), member_id.clone().map(Value::String).unwrap_or(Value::Null));
        run.insert("mode".to_string(), json!("headless_structured"));
        run.insert("status".to_string(), json!("starting"));
        run.insert("startedAt".to_string(), json!(started_at));
        let mut run = Value::Object(run);
        if let Some(workflow)=&context.workflow { run["workflow"]=workflow.clone(); }
        if let Some(key)=&context.queue_key { run["queueKey"]=json!(key); }
        Repositories::new(&self.db.lock().unwrap().raw).runs().save(&run)?;
        if let Some(id)=&context.request_id{self.request_logs.attach(id,&run);}
        let mut audit_record = Map::new();
        audit_record.insert("actorType".to_string(), json!("agent"));
        audit_record.insert("actorId".to_string(), member_id.clone().map(Value::String).unwrap_or(Value::Null));
        audit_record.insert("action".to_string(), json!("run.started"));
        audit_record.insert("resourceType".to_string(), json!("run"));
        audit_record.insert("resourceId".to_string(), json!(run_id));
        audit_record.insert("outcome".to_string(), json!("success"));
        self.audit.record(audit_record);
        {
            let db = self.db.lock().unwrap();
            let sessions = Repositories::new(&db.raw).sessions();
            let current = sessions.get(session.get("id").and_then(Value::as_str).unwrap_or(""))?
                .unwrap_or_else(|| session.clone());
            let mut running = current.as_object().cloned().unwrap_or_default();
            running.insert("status".to_string(), json!("running"));
            running.insert("updatedAt".to_string(), json!(started_at));
            sessions.save(&Value::Object(running))?;
        }
        if context.presentation.as_deref() != Some("provider_command") {
            let mut started = json!({ "runId": run_id });
            if let Some(message_id) = context.user_message_id.as_deref().or(context.queue_key.as_deref()) {
                started["userMessageId"] = json!(message_id);
            }
            self.events.append(&run, session, "run.started", started)?;
        }

        let provider_command = context.presentation.as_deref() == Some("provider_command");
        let runtime_tool_binding = if provider_command {
            None
        } else {
            self.runtime_tool_provider.read().unwrap().as_ref().and_then(|provider| {
                provider.for_run(session, &json!({ "projectRunId": context.project_run_id, "taskId": context.task_id, "workflow":context.workflow,"workflowReference":context.workflow_reference,"runId":run_id,"messageKind":context.message_kind }), agent)
            })
        };
        let image_generation = if provider_command { None } else {
            crate::runtime::image_generation::image_generation_executor(self.db.clone(), self.credentials.clone(), agent.clone(), session.clone(),
                context.working_directory.clone().or_else(|| project.as_ref().and_then(|p| p["rootPath"].as_str()).map(str::to_string))
                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned()))
        };
        let background = self.session_callbacks(session, agent, &run, &context);
        let background_handoff = background.handoff;
        let plan_permission = session["agentMode"] == "plan" && descriptor.as_ref()
            .and_then(|descriptor| descriptor["permissionModes"].as_array())
            .is_some_and(|modes| modes.iter().any(|mode| mode["value"] == "plan"));
        let mut request = AdapterStartRequest {
            native_terminal_live: None,
            instance: agent.clone(),
            local_session_id: session.get("id").and_then(Value::as_str).map(str::to_string),
            prompt,
            cwd: context
                .working_directory
                .clone()
                .or_else(|| project.as_ref().and_then(|p| p.get("rootPath")).and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()),
            model: session.get("model").and_then(Value::as_str).map(str::to_string),
            agent_mode: session.get("agentMode").and_then(Value::as_str).map(str::to_string),
            reasoning_effort,
            service_tier: session.get("serviceTier").and_then(Value::as_str).map(str::to_string),
            permission_mode: if plan_permission { Some("plan".into()) } else { session.get("permissionMode").and_then(Value::as_str).map(str::trim).filter(|mode| !mode.is_empty())
                .or_else(|| agent.pointer("/providerOptions/permissionMode").and_then(Value::as_str).map(str::trim).filter(|mode| !mode.is_empty()))
                .map(str::to_string) },
            context_window,
            env: Some(environment),
            timeout_ms: Some(if context.provider_command.as_deref()==Some("compact") {5 * 60_000} else {30 * 60_000}),
            idle_timeout_ms: Some(30 * 60_000),
            max_output_bytes: None,
            output_schema_path: None,
            local_image_paths: context.local_image_paths.clone(),
            runtime_tools: runtime_tool_binding.as_ref().map(|binding| Value::Array(binding.tools.clone())),
            execute_runtime_tool: runtime_tool_binding.map(|binding| binding.execute),
            image_generation: image_generation.clone(),
            request_interaction: if provider_command {
                None
            } else {
                self.interactions.read().unwrap().clone().map(|interactions| {
                    let session = session.clone();
                    let run_id = run_id.clone();
                    let provider_id = provider_id.to_string();
                    std::sync::Arc::new(move |input: Value| {
                        let interactions = interactions.clone();
                        let session = session.clone();
                        let run_id = run_id.clone();
                        let provider_id = provider_id.clone();
                        Box::pin(async move {
                            Ok(interactions.request(&session, Some(&run_id), &provider_id, input).await)
                        }) as crate::adapters::BoxFuture<anyhow::Result<Value>>
                    }) as Arc<dyn Fn(Value) -> crate::adapters::BoxFuture<anyhow::Result<Value>> + Send + Sync>
                })
            },
            skills: Some(self.resolve_skills(agent)),
            mcp_servers: Some(mcp_servers),
            provider_command: context.provider_command.clone(),
            session_events: Some(background.events),
            session_interaction: Some(background.interaction),
            session_tool: Some(background.tool),
        };
        if bound_connection.as_ref().is_some_and(|c|c["viaAccountGateway"]==true) {
            // The model relay's per-conversation URL is not an MCP credential.
            // Native MCP subprocesses retain the environment from before that overlay.
            let original = request.env.as_ref();
            let mcp_environment = json!({
                "OPENAI_BASE_URL":original.and_then(|env| env.get("OPENAI_BASE_URL")),
                "ANTHROPIC_BASE_URL":original.and_then(|env| env.get("ANTHROPIC_BASE_URL")),
                "NAUTILO_CONNECTION_DIRECTORY":original.and_then(|env| env.get("NAUTILO_CONNECTION_DIRECTORY"))
            });
            if let Err(error) = self.account_gateways.bind(session["id"].as_str().unwrap_or(""),bound_connection.as_ref().unwrap(),&mut request).await {
                self.fail_run(&run, session, &error, provider_command)?;
                return Err(error);
            }
            if let Some(model) = request.model.as_deref().filter(|model| run["model"].as_str() != Some(*model)) {
                run["model"] = json!(model);
                let db = self.db.lock().unwrap();
                let records = Repositories::new(&db.raw).runs();
                if let Some(mut saved) = records.get(&run_id)? {
                    saved["model"] = run["model"].clone();
                    records.save(&saved)?;
                }
                drop(db);
                if let Some(id) = &context.request_id { self.request_logs.attach(id, &run); }
            }
            request.env.get_or_insert_with(HashMap::new).insert("NAUTILO_MCP_PARENT_OVERRIDES".into(),mcp_environment.to_string());
        } else if let Some(connection) = bound_connection.as_ref().filter(|c| c["kind"] == "login") {
            if let Err(error) = crate::runtime::account_auth::check_native_login(connection, &request).await {
                self.fail_run(&run, session, &error, provider_command)?;
                return Err(error);
            }
        }
        request.env.get_or_insert_with(HashMap::new).insert("NAUTILO_MCP_SCOPE".into(),json!({"connectionId":session["connectionId"],"revision":session["connectionRevision"]}).to_string());
        let mcp_bindings = self.pool_mcp_request(&mut request);
        if let Some(id)=&context.request_id {
            if let Some(pool) = self.mcp_pool.get() { self.request_logs.mcp(id, pool, mcp_bindings); }
            self.request_logs.supplied(id,request.runtime_tools.as_ref(),request.mcp_servers.as_ref());
        }

        if !provider_command {
            let is_git = diff_collector::is_git_workspace(&request.cwd).await;
            if !is_git && project.as_ref().and_then(|p| p.get("nonGitDiffMode")).and_then(Value::as_str) != Some("off") {
                // A baseline must precede the CLI launch, but scanning a non-Git
                // workspace must not occupy a Tokio worker handling IPC/streams.
                let snapshot_cwd = request.cwd.clone();
                if let Ok(Ok(snapshot)) = tokio::task::spawn_blocking(move || capture_workspace_snapshot(&snapshot_cwd)).await {
                    self.workspace_baselines.lock().unwrap().insert(run_id.clone(), snapshot);
                }
            }
        }
        let current_session = Repositories::new(&self.db.lock().unwrap().raw)
            .sessions()
            .get(session.get("id").and_then(Value::as_str).unwrap_or(""))?
            .unwrap_or_else(|| session.clone());
        let must_recreate_codex_thread = provider_id == "codex"
            && (current_session["runtimeToolVersion"] == 0 || (request.runtime_tools.is_some()
                && current_session.get("runtimeToolVersion").and_then(Value::as_i64)
                    != Some(crate::runtime::RUNTIME_TOOL_SCHEMA_VERSION)));
        let same_connection = current_session.get("connectionId") == session.get("connectionId") && current_session.get("connectionRevision") == session.get("connectionRevision");
        let resume_session = if same_connection { &current_session } else { session };
        let provider_session_id = resume_session.get("providerSessionId").and_then(Value::as_str).map(str::to_string);
        let native_resume = session["connectionContextRebuildRequired"] != true && provider_session_id.is_some()
            && !self.requires_provider_recovery(resume_session,agent)
            && self.adapters
                .capabilities(agent)
                .map(|capabilities| capabilities.native_resume)
                .unwrap_or(false)
            && !must_recreate_codex_thread;
        if let Some(id)=&context.request_id{self.request_logs.mark(id,"dispatched");}
        let adapter_run = match (native_resume, provider_session_id) {
            (true, Some(provider_session_id)) => self.adapters.resume(crate::adapters::AdapterResumeRequest {
                start: request,
                provider_session_id,
            }),
            _ => self.adapters.start(request),
        };
        let adapter_run = match adapter_run {
            Ok(run) => run,
            Err(error) => {
                self.workspace_baselines.lock().unwrap().remove(&run_id);
                let failed = self.fail_run(&run, session, &error, provider_command)?;
                let _ = failed;
                return Err(error);
            }
        };
        let (events, cancel, steer, _write) = adapter_run.into_parts();
        let image_generation_cleanup = image_generation.clone();
        let cancel: CancelTurn = Box::new(move || {
            if let Some(executor) = image_generation { (executor.cancel)(); }
            cancel()
        });
        let cancel = Arc::new(tokio::sync::Mutex::new(Some(cancel)));
        context.runtime_tool_version = if context.runtime_tool_version.is_some() {
            context.runtime_tool_version
        } else if !provider_command {
            Some(crate::runtime::RUNTIME_TOOL_SCHEMA_VERSION)
        } else {
            None
        };
        let (completion_sender, completion_receiver) = watch::channel(false);
        let (snapshot_sender, snapshot_receiver) = tokio::sync::oneshot::channel::<RunCompletionSnapshot>();
        self.completion_waiters.lock().unwrap().insert(run_id.clone(), snapshot_receiver);
        let consume_service = self.clone_handle();
        let consume_run = run.clone();
        let consume_session = current_session.clone();
        let consume_context = context.clone();
        let consume_run_id = run_id.clone();
        let consume_request_id = context.request_id.clone();
        let ingress = Arc::new(tokio::sync::Mutex::new(()));
        self.active.lock().unwrap().insert(
            run_id.clone(),
            ActiveRun {
                session_id: session.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                cancel: cancel.clone(),
                steer,
                project_run_id: context.project_run_id.clone(),
                ingress: ingress.clone(),
            },
        );
        tokio::spawn(async move {
            let completion = consume_service
                .consume(&consume_run, &consume_session, events, consume_context, background_handoff, cancel, ingress)
                .await;
            if let Some(id)=&consume_request_id {
                consume_service.request_logs.finish(id,completion.run["status"].as_str().unwrap_or("failed"),completion.run["failureCode"].as_str(),completion.failure_detail.as_deref());
            }
            if let Some(executor) = image_generation_cleanup { (executor.cancel)(); }
            let _ = snapshot_sender.send(completion);
            let _ = completion_sender.send(true);
            let service = consume_service;
            service.active.lock().unwrap().remove(&consume_run_id);
            let interactions = service.interactions.read().unwrap().clone();
            if let Some(interactions) = interactions {
                interactions.cancel_for_run(&consume_run_id);
            }
            // Title generation belongs to the backend lifecycle, including
            // turns started on a phone while the PC conversation is closed.
            let title_session = consume_session["id"].as_str().unwrap_or("").to_string();
            tokio::spawn(async move { let _ = service.generate_session_title(&title_session).await; });
        });
        Ok((run_id, completion_receiver))
    }

    fn is_antigravity_plan_run(&self, run: &Value, session: &Value) -> bool {
        let db = self.db.lock().unwrap();
        let id = run["agentInstanceId"].as_str().or_else(|| session["agentInstanceId"].as_str()).unwrap_or("");
        Repositories::new(&db.raw).agents().get(id).ok().flatten().is_some_and(|agent| agent["providerId"] == "antigravity")
    }

    fn credentials_environment(&self, agent_instance_id: &str, provider_id: &str) -> HashMap<String, String> {
        let credential = match self.credentials.read(agent_instance_id) {
            Ok(Some(credential)) => credential,
            _ => return HashMap::new(),
        };
        let api_key = credential.get("apiKey").and_then(Value::as_str).unwrap_or("");
        if api_key.is_empty() {
            return HashMap::new();
        }
        let mut environment = HashMap::new();
        if let Some(env_name) = credential.get("envName").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            environment.insert(env_name.to_string(), api_key.to_string());
            return environment;
        }
        let env_names: Vec<String> = self.adapters
            .find(provider_id)
            .and_then(|adapter| adapter.descriptor().get("credentialEnv").and_then(Value::as_array).cloned())
            .map(|names| names.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_else(|| match provider_id {
                "kimi" => vec!["KIMI_API_KEY".to_string()],
                "claude" => vec!["ANTHROPIC_API_KEY".to_string()],
                _ => vec![],
            });
        if env_names.is_empty() {
            environment.insert("AGENTHUB_API_KEY".to_string(), api_key.to_string());
        } else {
            for name in env_names {
                environment.insert(name, api_key.to_string());
            }
        }
        environment
    }

    /// User-managed MCP servers enabled for this run's provider.
    fn resolve_mcp_servers(&self, agent: &Value, session_id: &str) -> CoreResult<Vec<Value>> {
        let provider_id = agent.get("providerId").and_then(Value::as_str).unwrap_or("");
        let capabilities = Repositories::new(&self.db.lock().unwrap().raw).capabilities().list_default()?;
        let mut servers: Vec<Value> = capabilities
            .iter()
            .filter(|capability| {
                capability.get("enabled").and_then(Value::as_bool) == Some(true)
                    && capability
                        .get("providerIds")
                        .and_then(Value::as_array)
                        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(provider_id)))
            })
            .filter_map(|capability| capability_to_mcp_server(capability))
            .collect();
        if let Some(mut browser) = super::desktop_browser::server(session_id) {
            let mut name = "nautilo_browser".to_owned();
            while servers.iter().any(|s| s["name"].as_str() == Some(&name)) {
                name.push('_');
            }
            browser["name"] = json!(name);
            servers.push(browser);
        }
        Ok(servers)
    }

    /// Provider-neutral skill bundles; each adapter decides how its CLI loads them.
    fn resolve_skills(&self, agent: &Value) -> Vec<Value> {
        let provider_id = agent.get("providerId").and_then(Value::as_str).unwrap_or("");
        let capabilities = Repositories::new(&self.db.lock().unwrap().raw)
            .capabilities()
            .list_default()
            .unwrap_or_default();
        capabilities
            .iter()
            .filter(|capability| {
                capability.get("kind").and_then(Value::as_str) == Some("skill")
                    && capability.get("enabled").and_then(Value::as_bool) == Some(true)
                    && capability
                        .get("providerIds")
                        .and_then(Value::as_array)
                        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(provider_id)))
                    && capability
                        .get("skill")
                        .and_then(|s| s.get("instructions"))
                        .and_then(Value::as_str)
                        .is_some_and(|i| !i.trim().is_empty())
            })
            .map(|capability| {
                let skill = capability.get("skill").cloned().unwrap_or(Value::Null);
                json!({
                    "id": capability.get("id").cloned().unwrap_or(Value::Null),
                    "name": capability.get("name").cloned().unwrap_or(Value::Null),
                    "description": capability.get("description").cloned().unwrap_or(Value::Null),
                    "instructions": skill.get("instructions").cloned().unwrap_or(Value::Null),
                    "resourceDir": skill.get("resourceDir").cloned().unwrap_or(Value::Null)
                })
            })
            .collect()
    }

    async fn consume(
        self: &Arc<Self>,
        run: &Value,
        session: &Value,
        mut adapter_events: tokio::sync::mpsc::UnboundedReceiver<AdapterEvent>,
        context: RunContext,
        background_handoff: session_events::ForegroundHandoff,
        turn: Arc<tokio::sync::Mutex<Option<CancelTurn>>>,
        ingress: Arc<tokio::sync::Mutex<()>>,
    ) -> RunCompletionSnapshot {
        let mut messages: Vec<Value> = vec![];
        let mut provider_error: Option<String> = None;
        let provider_command = context.presentation.as_deref() == Some("provider_command");
        let mut exit = None;
        let consume_run_id = run.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        run_log::run_event(&consume_run_id, "consume_enter", json!({}));
        while let Some(event) = adapter_events.recv().await {
            let _ingress = ingress.lock().await;
            // Workflow shutdown takes the cancel handle before stopping its
            // transports. Drain the stream without treating those errors as failures.
            let _failure_guard = if matches!(&event, AdapterEvent::Error { .. } | AdapterEvent::Timeout { .. }) {
                match turn.try_lock() {
                    Ok(guard) if guard.is_some() => Some(guard),
                    _ => continue,
                }
            } else {
                None
            };
            if let AdapterEvent::Error { message } = &event {
                provider_error = Some(self.redaction.text(message));
            }
            if matches!(event, AdapterEvent::Exit { .. }) {
                exit = Some(event);
                continue;
            }
            if let Some(message) = self.persist(run, session, &event, &context) {
                messages.push(message);
            }
        }
        let _ingress = ingress.lock().await;
        // A taken cancel handle marks an intentional stop. The lock also
        // waits for native and account transports before the session is reused.
        let interrupted = turn.lock().await.is_none();
        let saw_exit = exit.is_some();
        if let Some(mut event) = exit {
            if interrupted {
                if let AdapterEvent::Exit { exit_code, .. } = &mut event { *exit_code = Some(0); }
            }
            self.persist(run, session, &event, &context);
        }
        // An interrupt or transport failure may close a stream before its
        // final message frame. Commit already-visible main-agent text first.
        messages.extend(self.handoff_message_buffers(run, session, &context));
        drop(background_handoff);
        if !provider_command {
            self.collect_run_diff(run, session, &context).await;
        }
        let latest = Repositories::new(&self.db.lock().unwrap().raw).runs().get(run.get("id").and_then(Value::as_str).unwrap_or("")).ok().flatten().unwrap_or_else(|| run.clone());
        let status = latest.get("status").and_then(Value::as_str).unwrap_or("");
        let run_id = run.get("id").and_then(Value::as_str).unwrap_or("");
        if ["failed", "timed_out", "cancelled", "cancelling", "crashed"].contains(&status) {
            let cancelled = status == "cancelled" || status == "cancelling";
            let detail = if cancelled {
                "CLI process cancelled".to_string()
            } else {
                provider_error.filter(|message| !message.trim().is_empty()).or_else(|| self.output_tails
                    .lock()
                    .unwrap()
                    .get(run_id)
                    .map(|tail| tail.trim().to_string())
                    .filter(|tail| !tail.is_empty()))
                    .unwrap_or_else(|| run_failure_detail(&latest))
            };
            let detail = self.redaction.text(&detail);
            let detail = detail.chars().skip(detail.chars().count().saturating_sub(4_000)).collect::<String>();
            if cancelled {
                self.record_cancelled(&latest);
            } else if !provider_command {
                let _ = self.events.append(&latest, session, "run.failed", json!({
                    "code": latest.get("failureCode").and_then(Value::as_str).unwrap_or("RUN_START_FAILED"),
                    "message": detail,
                    "connectionId": session["connectionId"],
                    "retryable": !matches!(latest["failureCode"].as_str(), Some(
                        "AGENT_NOT_AUTHENTICATED" | "PROVIDER_SESSION_LOST" | "PROVIDER_FREE_QUOTA_EXHAUSTED"
                    ))
                }));
            }
            self.update_session_status(
                session.get("id").and_then(Value::as_str).unwrap_or(""),
                if provider_command || cancelled { "idle" } else { "failed" },
            );
            self.output_tails.lock().unwrap().remove(run_id);
            self.touched_files.lock().unwrap().remove(run_id);
            self.workspace_baselines.lock().unwrap().remove(run_id);
            run_log::run_event(run_id, "consume_exit", json!({ "status": status, "sawExit": saw_exit, "messages": messages.len() }));
            return RunCompletionSnapshot { run: latest, failure_detail: Some(detail), final_message: last_message_text(&messages) };
        }
        if !saw_exit {
            // The stream closed without a real exit event: the provider
            // process died mid-run (killed, crashed, orphaned). Never report
            // this as a successful completion — mark it crashed so the UI
            // does not claim the turn finished while the child is still
            // running somewhere.
            let mut crashed = latest.as_object().cloned().unwrap_or_default();
            crashed.insert("status".to_string(), json!("crashed"));
            crashed.insert("endedAt".to_string(), json!(now_iso()));
            crashed.insert("failureCode".to_string(), json!("PLUGIN_PROCESS_LOST"));
            let crashed = Value::Object(crashed);
            let _ = Repositories::new(&self.db.lock().unwrap().raw).runs().save(&crashed);
            if !provider_command {
                let _ = self.events.append(&crashed, session, "run.failed", json!({
                    "code": "PLUGIN_PROCESS_LOST",
                    "message": "Provider process exited mid-run; the turn was interrupted.",
                    "retryable": true
                }));
            }
            self.update_session_status(
                session.get("id").and_then(Value::as_str).unwrap_or(""),
                if provider_command { "idle" } else { "failed" },
            );
            self.output_tails.lock().unwrap().remove(run_id);
            self.touched_files.lock().unwrap().remove(run_id);
            self.workspace_baselines.lock().unwrap().remove(run_id);
            run_log::run_event(run_id, "consume_exit", json!({ "status": "crashed", "sawExit": saw_exit, "messages": messages.len() }));
            return RunCompletionSnapshot { run: crashed, failure_detail: Some("Provider process exited mid-run; the turn was interrupted.".into()), final_message: last_message_text(&messages) };
        }
        if session["connectionContextRebuildRequired"] == true && !provider_command {
            let db = self.db.lock().unwrap(); let sessions = Repositories::new(&db.raw).sessions();
            if let Ok(Some(mut current)) = sessions.get(session["id"].as_str().unwrap_or("")) {
                if current.get("connectionId") == session.get("connectionId") && current.get("connectionRevision") == session.get("connectionRevision") {
                    current.as_object_mut().unwrap().remove("connectionContextRebuildRequired");
                    let _ = sessions.save(&current);
                }
            }
        }
        let mut completed = latest.as_object().cloned().unwrap_or_default();
        completed.insert("status".to_string(), json!("completed"));
        if completed.get("endedAt").is_none() {
            completed.insert("endedAt".to_string(), json!(now_iso()));
        }
        let completed = Value::Object(completed);
        let _ = Repositories::new(&self.db.lock().unwrap().raw).runs().save(&completed);
        let mut audit_record = Map::new();
        audit_record.insert("actorType".to_string(), json!("agent"));
        audit_record.insert("actorId".to_string(), run.get("memberId").cloned().or_else(|| session.get("memberId").cloned()).unwrap_or(Value::Null));
        audit_record.insert("action".to_string(), json!("run.completed"));
        audit_record.insert("resourceType".to_string(), json!("run"));
        audit_record.insert("resourceId".to_string(), json!(run_id));
        audit_record.insert("outcome".to_string(), json!("success"));
        self.audit.record(audit_record);
        if !provider_command {
            let _ = self.events.append(&completed, session, "run.completed", json!({
                "summary": last_message_text(&messages).unwrap_or_else(|| "CLI process completed".to_string())
            }));
        }
        self.update_session_status(
            session.get("id").and_then(Value::as_str).unwrap_or(""),
            if provider_command { "idle" } else { "completed" },
        );
        self.output_tails.lock().unwrap().remove(run_id);
        self.touched_files.lock().unwrap().remove(run_id);
        self.workspace_baselines.lock().unwrap().remove(run_id);
        run_log::run_event(run_id, "consume_exit", json!({ "status": "completed", "sawExit": saw_exit, "messages": messages.len() }));
        RunCompletionSnapshot { run: completed, failure_detail: None, final_message: last_message_text(&messages) }
    }

    fn fail_run(&self, run: &Value, session: &Value, error: &CoreError, provider_command: bool) -> CoreResult<Value> {
        let current = Repositories::new(&self.db.lock().unwrap().raw)
            .runs()
            .get(run.get("id").and_then(Value::as_str).unwrap_or(""))?
            .unwrap_or_else(|| run.clone());
        if matches!(current["status"].as_str(), Some("cancelled" | "cancelling")) {
            self.record_cancelled(&current);
            self.update_session_status(session["id"].as_str().unwrap_or(""), "idle");
            return Ok(current);
        }
        let mut failed = current.as_object().cloned().unwrap_or_default();
        failed.insert("status".to_string(), json!("failed"));
        failed.insert("endedAt".to_string(), json!(now_iso()));
        failed.insert("failureCode".to_string(), json!(error.0.code));
        let failed = Value::Object(failed);
        Repositories::new(&self.db.lock().unwrap().raw).runs().save(&failed)?;
        let mut audit_record = Map::new();
        audit_record.insert("actorType".to_string(), json!("agent"));
        audit_record.insert("actorId".to_string(), run.get("memberId").cloned().or_else(|| session.get("memberId").cloned()).unwrap_or(Value::Null));
        audit_record.insert("action".to_string(), json!("run.failed"));
        audit_record.insert("resourceType".to_string(), json!("run"));
        audit_record.insert("resourceId".to_string(), run.get("id").cloned().unwrap_or(Value::Null));
        audit_record.insert("outcome".to_string(), json!("failure"));
        self.audit.record(audit_record);
        if !provider_command {
            let _ = self.events.append(&failed, session, "run.failed", json!({
                "code": error.0.code,
                "message": error.to_string(),
                "connectionId": session["connectionId"],
                "retryable": error.0.retryable
            }));
        }
        self.update_session_status(
            session.get("id").and_then(Value::as_str).unwrap_or(""),
            if provider_command { "idle" } else { "failed" },
        );
        Ok(failed)
    }

    fn record_cancelled(&self, run: &Value) {
        let session_id = run["sessionId"].as_str().unwrap_or("");
        let session = Repositories::new(&self.db.lock().unwrap().raw).sessions().get(session_id).ok().flatten();
        if let Some(session) = session {
            let _ = self.events.append(run, &session, "run.cancelled", json!({"reason":"user"}));
        }
    }

    fn update_session_status(&self, session_id: &str, status: &str) {
        let guard = self.db.lock().unwrap();
        let repos = Repositories::new(&guard.raw);
        if let Ok(Some(current)) = repos.sessions().get(session_id) {
            let mut updated = current.as_object().cloned().unwrap_or_default();
            updated.insert("status".to_string(), json!(status));
            updated.insert("updatedAt".to_string(), json!(now_iso()));
            let _ = repos.sessions().save(&Value::Object(updated));
        }
    }

    fn persist(&self, run: &Value, session: &Value, event: &AdapterEvent, context: &RunContext) -> Option<Value> {
        if let Some(mut origin)=self.native_origin(run,session,event,context) {
            if self.queue_native_origin(origin.run["id"].as_str().unwrap_or(""), event.clone()) { return None; }
            origin.run["backgroundEvent"]=json!(true);
            self.persist(&origin.run,session,event,&origin.context);
            return None;
        }
        let background = run["backgroundEvent"] == true;
        if !background {if let Some(id)=&context.request_id{self.request_logs.observe(id,event);}}
        let provider_command = !background && context.presentation.as_deref() == Some("provider_command");
        let run_id = run.get("id").and_then(Value::as_str).unwrap_or("");
        let buffer_run_id = if background {format!("{run_id}:background")} else {run_id.to_string()};
        match event {
            AdapterEvent::Message { text, phase, message_id, subagent_dispatch_id, .. } => {
                let native_message_id = message_id.clone();
                let message_id = message_id.clone().unwrap_or_else(|| if background { "background:default".into() } else { "default".into() });
                let key = session_events::MessageKey { message_id: message_id.clone(), subagent_dispatch_id: subagent_dispatch_id.clone() };
                // Sub-agent messages share the run; keep their delta buffers
                // separate and never persist them as chat history.
                let buffer_key = subagent_dispatch_id
                    .as_ref()
                    .map(|id| format!("sub:{id}:{message_id}"))
                    .unwrap_or_else(|| message_id.clone());
                if phase.as_deref() == Some("delta") {
                    let mut buffers = self.message_buffers.lock().unwrap();
                    let run_buffers = buffers.entry(buffer_run_id.clone()).or_default();
                    run_buffers.entry(key.clone()).or_insert_with(|| session_events::BufferedMessage {
                        text: String::new(), message_id: native_message_id, subagent_dispatch_id: subagent_dispatch_id.clone(),
                    }).text.push_str(text);
                    drop(buffers);
                    if !provider_command {
                        let _ = self.events.append(run, session, "agent.message_delta", json!({
                            "messageId": buffer_key,
                            "text": self.redaction.text(text),
                            "kind": context.message_kind.as_deref(),
                            "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                        }));
                    }
                    return None;
                }
                let buffered = self
                    .message_buffers
                    .lock()
                    .unwrap()
                    .get_mut(&buffer_run_id)
                    .and_then(|buffers| buffers.remove(&key));
                let timeline_had_delta = phase.as_deref() == Some("buffered_complete") || buffered.as_ref().is_some_and(|buffered| {
                    !buffered.text.is_empty() && (text.is_empty() || text.starts_with(&buffered.text) || buffered.text.ends_with(text))
                });
                let final_text = if !text.is_empty() { text.clone() } else { buffered.map(|message| message.text).unwrap_or_default() };
                if final_text.is_empty() {
                    return None;
                }
                let sid=session["id"].as_str().unwrap_or("");
                let native_identity_supported={let db=self.db.lock().unwrap();Repositories::new(&db.raw).agents().get(run["agentInstanceId"].as_str().unwrap_or("")).ok().flatten().is_some_and(|agent|self.adapters.find(agent["providerId"].as_str().unwrap_or("")).is_some_and(|adapter|adapter.native_message_ids_supported(&agent)))};
                let (native_session,previous) = if native_identity_supported && !provider_command && subagent_dispatch_id.is_none() && native_message_id.is_some() {
                    let db=self.db.lock().unwrap();let repos=Repositories::new(&db.raw);
                    let native=repos.sessions().get(sid).ok().flatten().and_then(|session|session["providerSessionId"].as_str().map(str::to_string));
                    let previous=native.as_deref().and_then(|native|crate::database::native_history::NativeHistoryRepository::new(&db.raw).binding(sid,native,"messages",native_message_id.as_deref().unwrap_or("")).ok().flatten()).and_then(|binding|binding["localId"].as_str().and_then(|id|repos.sessions().message(sid,id).ok().flatten()));
                    (native,previous)
                }else{(None,None)};
                let local_id=native_session.as_deref().zip(native_message_id.as_deref()).map(|(native,id)|native_history::native_message_id(sid,native,id)).unwrap_or_else(||Uuid::new_v4().to_string());
                let mut message = previous.as_ref().and_then(Value::as_object).cloned().unwrap_or_default();
                message.entry("id".to_string()).or_insert_with(||json!(local_id));
                message.insert("sessionId".to_string(), session.get("id").cloned().unwrap_or(Value::Null));
                message.insert("sender".to_string(), json!("agent"));
                message.insert("kind".to_string(), context.message_kind.clone().map(Value::String).unwrap_or_else(|| json!("chat")));
                if let Some(id) = &context.project_run_id {
                    message.insert("projectRunId".to_string(), json!(id));
                }
                if let Some(id) = &context.task_id {
                    message.insert("taskId".to_string(), json!(id));
                }
                message.entry("runId".to_string()).or_insert_with(||json!(run_id));
                if background {message.insert("background".into(),json!(true));}
                message.insert(
                    "fromMemberId".to_string(),
                    context.member_id.clone().or_else(|| session.get("memberId").and_then(Value::as_str).map(str::to_string)).map(Value::String).unwrap_or(Value::Null),
                );
                message.insert("text".to_string(), json!(self.redaction.text(&final_text)));
                message.entry("createdAt".to_string()).or_insert_with(||json!(now_iso()));
                if let Some(native)=native_session.as_deref() {
                    message.insert("nativeIdentity".into(),json!({"providerSessionId":native,"id":native_message_id,"source":"native-stream","completed":true}));
                }
                let message = Value::Object(message);
                if !provider_command {
                    if subagent_dispatch_id.is_none() {
                        let db=self.db.lock().unwrap();
                        let _ = Repositories::new(&db.raw).sessions().save_message(&message);
                        if let (Some(native),Some(id))=(native_session.as_deref(),native_message_id.as_deref()) {
                            let _=crate::database::native_history::NativeHistoryRepository::new(&db.raw).bind(sid,native,"messages",id,message["id"].as_str(),"");
                        }
                    }
                    let _ = self.events.append(run, session, "agent.message", json!({
                        "providerMessageId": buffer_key,
                        "messageId": if subagent_dispatch_id.is_some() { json!(buffer_key) } else { message.get("id").cloned().unwrap_or(Value::Null) },
                        "text": message.get("text").cloned().unwrap_or(Value::Null),
                        "kind": context.message_kind.as_deref(),
                        "timelineHadDelta": timeline_had_delta,
                        "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                }
                Some(message)
            }
            AdapterEvent::Thinking { text, phase, message_id, subagent_dispatch_id, .. } => {
                if provider_command {
                    return None;
                }
                if phase.as_deref() == Some("delta") {
                    let _ = self.events.append(run, session, "agent.thinking_delta", json!({
                        "messageId": message_id.clone().unwrap_or_else(|| "default".to_string()),
                        "text": self.redaction.text(&cap_tail(text, THINKING_TEXT_LIMIT)),
                        "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                } else {
                    let _ = self.events.append(run, session, "agent.thinking_summary", json!({
                        "messageId": message_id.clone().map(Value::String).unwrap_or(Value::Null),
                        "text": self.redaction.text(&cap_tail(text, THINKING_TEXT_LIMIT)),
                        "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                }
                None
            }
            AdapterEvent::Status { phase, raw } => {
                if ["runtime_ready","runtime_capabilities"].contains(&phase.as_str()) {
                    let _=self.events.append(run,session,&format!("provider.{phase}"),raw.clone().unwrap_or(Value::Null));return None;
                }
                if phase == "plan_updated" && !provider_command {
                    // ACP plan notifications are snapshots, not a workflow proposal and not executable tools.
                    // Restrict this new public event to this harness; other adapters retain their own semantics.
                    if let Some(entries) = raw.as_ref().and_then(antigravity_acp_plan_entries) {
                        if self.is_antigravity_plan_run(run, session) {
                            let _ = self.events.append(run,session,"provider.plan_updated",
                                json!({"providerId":"antigravity","entries":self.redaction.value(&entries)}));
                            return None;
                        }
                    }
                }
                if phase == "extension_ui" {
                    if let Some(native_id) = raw.as_ref().filter(|raw|raw["method"] == "cancel").and_then(|raw|raw.pointer("/raw/targetId")).and_then(Value::as_str) {
                        if let Some(interactions) = self.interactions.read().unwrap().as_ref() { interactions.cancel_native(run["id"].as_str().unwrap_or(""), native_id); }
                    }
                    let _ = self.events.append(run, session, "provider.extension_ui", raw.clone().unwrap_or(Value::Null));
                    return None;
                }
                if !provider_command {
                    let _ = self.events.append(run, session, "agent.status", json!({ "phase": phase }));
                }
                None
            }
            AdapterEvent::Session { provider_session_id, raw } => {
                let guard = self.db.lock().unwrap();
                let repos = Repositories::new(&guard.raw);
                if let Ok(Some(current)) = repos.sessions().get(session.get("id").and_then(Value::as_str).unwrap_or("")) {
                    if current.get("connectionId") != session.get("connectionId") || current.get("connectionRevision") != session.get("connectionRevision") { return None; }
                    let mut updated = current.as_object().cloned().unwrap_or_default();
                    updated.insert("providerSessionId".to_string(), json!(provider_session_id));
                    if let Some(cwd) = &context.working_directory {
                        updated.insert("nativeWorkingDirectory".into(), json!(cwd));
                    }
                    updated.insert("providerContextSyncedAt".to_string(), json!(now_iso()));
                    if let Ok(Some(agent))=repos.agents().get(run["agentInstanceId"].as_str().unwrap_or("")) {
                        if let Some(version)=self.adapters.find(agent["providerId"].as_str().unwrap_or("")).and_then(|adapter|adapter.descriptor()["nativeContextVersion"].as_str().map(str::to_string)) {
                            updated.insert("providerContextVersion".into(),json!(version));
                        }
                    }
                    if let Some(version) = context.runtime_tool_version {
                        updated.insert("runtimeToolVersion".to_string(), json!(version));
                    }
                    updated.insert("updatedAt".to_string(), json!(now_iso()));
                    let _ = repos.sessions().save(&Value::Object(updated));
                    if let (Some(native),Some(local))=(raw.as_ref().and_then(|raw|raw["providerUserMessageId"].as_str()),context.user_message_id.as_deref().or(context.queue_key.as_deref())) {
                        let _=crate::database::native_history::NativeHistoryRepository::new(&guard.raw).bind(session["id"].as_str().unwrap_or(""),provider_session_id,"messages",native,Some(local),"");
                    }
                }
                drop(guard);
                if let Some(native)=raw.as_ref().and_then(|raw|raw["providerUserMessageId"].as_str()) {
                    let scope=json!([run["agentInstanceId"],run["connectionId"],run["connectionRevision"]]).to_string();
                    self.native_origins.lock().unwrap().entry((session["id"].as_str().unwrap_or("").into(),scope,format!("native-turn:{native}"))).or_insert_with(||session_events::NativeOrigin{run:run.clone(),context:context.clone()});
                }
                None
            }
            AdapterEvent::Usage { input_tokens, output_tokens, cached_input_tokens, reasoning_output_tokens, usage_scope, usage_key, input_tokens_includes_cache, cache_creation_input_tokens, reported_cost, estimated_cost, currency, context_used, context_window, raw } => {
                let _ = self.events.append(run, session, "usage.updated", json!({
                    "usageScope": usage_scope,
                    "usageKey": usage_key.clone().or_else(|| match usage_scope.as_deref() {
                        Some("turn") => run.get("id").and_then(Value::as_str).map(str::to_string),
                        Some("session") => session.get("providerSessionId").or_else(|| session.get("id")).and_then(Value::as_str).map(str::to_string),
                        _ => None,
                    }),
                    "model": run.get("model").or_else(|| session.get("model")),
                    "connectionId": run.get("connectionId"),
                    "connectionRevision": run.get("connectionRevision"),
                    "pricingSnapshot": run.get("pricingSnapshot"),
                    "agentInstanceId": run.get("agentInstanceId"),
                    "inputTokensIncludesCache": input_tokens_includes_cache,
                    "cachedInputTokens": cached_input_tokens,
                    "cacheCreationInputTokens": cache_creation_input_tokens,
                    "reasoningOutputTokens": reasoning_output_tokens,
                    "reportedCost": reported_cost,
                    "estimatedCost": estimated_cost,
                    "currency": currency,
                    "inputTokens": input_tokens.map(Value::from).unwrap_or(Value::Null),
                    "outputTokens": output_tokens.map(Value::from).unwrap_or(Value::Null),
                    "contextUsed": context_used.map(Value::from).unwrap_or(Value::Null),
                    "contextWindow": context.context_window_override.or(*context_window).map(Value::from).unwrap_or(Value::Null)
                }));
                // Provider-reported windows are ground truth (raw is set only
                // on live provider usage, not on computed fallbacks): persist
                // the window so future runs can prefer it over a stale model
                // catalog entry (e.g. K3-256k catalogs 256k, provider is 1M).
                if raw.is_some() {
                    if let Some(window) = context_window.filter(|w| *w > 0) {
                        let guard = self.db.lock().unwrap();
                        let repos = Repositories::new(&guard.raw);
                        if let Ok(Some(current)) = repos.sessions().get(session.get("id").and_then(Value::as_str).unwrap_or("")) {
                            if current.get("providerContextWindow").and_then(Value::as_i64) != Some(window) {
                                let mut updated = current.as_object().cloned().unwrap_or_default();
                                updated.insert("providerContextWindow".to_string(), json!(window));
                                updated.insert("updatedAt".to_string(), json!(now_iso()));
                                let _ = repos.sessions().save(&Value::Object(updated));
                            }
                        }
                    }
                }
                None
            }
            AdapterEvent::Commands { commands, .. } => {
                let agent_provider = Repositories::new(&self.db.lock().unwrap().raw)
                    .agents()
                    .get(session.get("agentInstanceId").and_then(Value::as_str).unwrap_or(""))
                    .ok()
                    .flatten()
                    .and_then(|agent| agent.get("providerId").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| "unknown".to_string());
                let _ = self.events.append(run, session, "provider.commands_updated", json!({
                    "providerId": agent_provider,
                    "commands": commands
                }));
                None
            }
            AdapterEvent::Artifact { artifact_type, name, mime_type, data, path, .. } => {
                let metadata = mime_type.as_ref().map(|mime| json!({ "mimeType": mime }));
                let input = artifact_input(
                    artifact_type,
                    name,
                    context.project_run_id.as_deref(),
                    context.task_id.as_deref(),
                    session.get("id").and_then(Value::as_str),
                    metadata,
                );
                let artifact = match path {
                    Some(path) => self.artifacts.save_file_reference(&input, path),
                    None => self.artifacts.save(&input, data.as_deref().unwrap_or("")),
                };
                if let Ok(artifact) = artifact {
                    let _ = self.events.append(run, session, "artifact.created", json!({
                        "artifactId": artifact.get("id").cloned().unwrap_or(Value::Null),
                        "kind": artifact_type,
                        "name": name,
                        "mimeType": mime_type.clone().map(Value::String).unwrap_or(Value::Null),
                        "path": path.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                }
                None
            }
            AdapterEvent::Tool { call_id, name, phase, input, output, success, file_diff, subagent_dispatch_id, raw } => {
                let completed = phase.as_deref() == Some("completed");
                let updated = phase.as_deref() == Some("updated");
                let event_type = if completed { "tool.finished" } else if updated { "tool.updated" } else { "tool.started" };
                let mut payload = Map::new();
                payload.insert("callId".to_string(), call_id.clone().map(Value::String).unwrap_or(Value::Null));
                payload.insert("toolName".to_string(), json!(name));
                if let Some(execution) = raw.as_ref().and_then(|v| v.get("codeExecution")).filter(|v| v.is_object()) {
                    // PTC emits an incremental dispatch patch. Preserve its
                    // JSON structure: truncating serialized JSON could erase
                    // the entire tool tree, including small sibling calls.
                    payload.insert("codeExecution".to_string(), self.redaction.value(execution));
                }
                if completed {
                    payload.insert("success".to_string(), json!(success.unwrap_or(true)));
                }
                if completed || updated {
                    payload.insert(
                        "outputSummary".to_string(),
                        self.event_detail(output.as_ref(), 2_000).map(Value::String).unwrap_or(Value::Null),
                    );
                }
                let limit = if (name.trim().eq_ignore_ascii_case("Run update_steps") || name.trim().eq_ignore_ascii_case("update_steps"))
                    && self.is_antigravity_plan_run(run,session) { 16_000 } else { tool_input_limit(name) };
                payload.insert(
                    "inputSummary".to_string(),
                    self.event_detail(input.as_ref(), limit).map(Value::String).unwrap_or(Value::Null),
                );
                if let Some(diff) = event_file_diff(file_diff.as_ref()) {
                    payload.insert("fileDiff".to_string(), diff);
                }
                if let Some(meta) = subagent_meta(name, input.as_ref()) {
                    payload.insert("subagent".to_string(), meta);
                }
                if let Some(id) = subagent_dispatch_id {
                    payload.insert("subagentDispatchId".to_string(), json!(id));
                }
                let _ = self.events.append(run, session, event_type, Value::Object(payload));
                None
            }
            AdapterEvent::Command { call_id, command, phase, exit_code, output, subagent_dispatch_id, .. } => {
                if phase.as_deref() == Some("updated") {
                    let _ = self.events.append(run, session, "command.updated", json!({
                        "callId": call_id, "command":command,
                        "outputSummary":output.as_ref().map(|o| self.redaction.text(&o.chars().take(2_000).collect::<String>())),
                        "subagentDispatchId":subagent_dispatch_id
                    }));
                } else if phase.as_deref() == Some("completed") {
                    let _ = self.events.append(run, session, "command.finished", json!({
                        "callId": call_id.clone().map(Value::String).unwrap_or(Value::Null),
                        "command": command,
                        "exitCode": exit_code.unwrap_or(0),
                        "durationMs": 0,
                        "outputSummary": output.as_ref().map(|o| self.redaction.text(&o.chars().take(2_000).collect::<String>())).map(Value::String).unwrap_or(Value::Null),
                        "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                } else {
                    let cwd = context.working_directory.clone().or_else(|| {
                        Repositories::new(&self.db.lock().unwrap().raw)
                            .projects()
                            .get(session.get("projectId").and_then(Value::as_str).unwrap_or(""))
                            .ok()
                            .flatten()
                            .and_then(|project| project.get("rootPath").and_then(Value::as_str).map(str::to_string))
                    });
                    let _ = self.events.append(run, session, "command.started", json!({
                        "callId": call_id.clone().map(Value::String).unwrap_or(Value::Null),
                        "command": command,
                        "cwd": cwd.map(Value::String).unwrap_or(Value::Null),
                        "subagentDispatchId": subagent_dispatch_id.clone().map(Value::String).unwrap_or(Value::Null)
                    }));
                }
                None
            }
            AdapterEvent::TurnDiff { diff, thread_id, turn_id, .. } => {
                let diff = self.redaction.text(diff);
                let metadata = json!({ "runId": run_id, "source": "provider", "threadId": thread_id, "turnId": turn_id });
                let name = "run.native.diff.json";
                let input = artifact_input("diff", name, context.project_run_id.as_deref(), context.task_id.as_deref(),
                    session.get("id").and_then(Value::as_str), Some(metadata.clone()));
                let content = json!({ "files": [], "diff": diff, "source": "provider", "runId": run_id, "threadId": thread_id, "turnId": turn_id });
                let content = content.to_string();
                let artifact_id = format!("native-diff:{run_id}");
                let unchanged = Repositories::new(&self.db.lock().unwrap().raw).artifacts().get(&artifact_id).ok().flatten()
                    .and_then(|artifact| artifact.get("content").and_then(Value::as_str).map(|old| old == content)).unwrap_or(false);
                if unchanged { return None; }
                if let Ok(artifact) = self.artifacts.save_with_id(&input, &content, &artifact_id) {
                    let _ = self.events.append(run, session, "run.diff_updated", json!({
                        "diff": diff, "providerThreadId": thread_id, "providerTurnId": turn_id, "source": "provider"
                    }));
                    let _ = self.events.append(run, session, "artifact.created", json!({
                        "artifactId": artifact.get("id"), "kind": "diff", "name": name
                    }));
                }
                None
            }
            AdapterEvent::File { path, change_type, additions, deletions, diff, snapshot, raw } => {
                let change_type = normalize_change_type(change_type.as_deref());
                self.touched_files
                    .lock()
                    .unwrap()
                    .entry(run_id.to_string())
                    .or_default()
                    .insert(path.clone(), (path.clone(), change_type.clone()));
                // Providers often ship only the unified patch; derive the +/-
                // counts from it when explicit numbers are missing.
                let derived = diff_line_counts(diff.as_deref());
                let _ = self.events.append(run, session, "file.changed", json!({
                    "path": path,
                    "changeType": change_type,
                    "additions": additions.map(Value::from).or(derived.0.map(Value::from)).unwrap_or(Value::Null),
                    "deletions": deletions.map(Value::from).or(derived.1.map(Value::from)).unwrap_or(Value::Null),
                    "diff": diff.as_ref().map(|d| self.redaction.text(d)).map(Value::String).unwrap_or(Value::Null),
                    "fileSnapshot":snapshot.as_ref().map(|snapshot|self.redaction.value(snapshot)),
                    "callId":raw.as_ref().and_then(|raw|raw.pointer("/part/callID")).and_then(Value::as_str)
                }));
                None
            }
            AdapterEvent::Exit { exit_code, .. } => {
                let guard = self.db.lock().unwrap();
                let repos = Repositories::new(&guard.raw);
                if let Ok(Some(current)) = repos.runs().get(run_id) {
                    let status = current.get("status").and_then(Value::as_str).unwrap_or("");
                    // A provider process can exit cleanly after reporting a
                    // model/transport failure; do not let exit 0 erase that.
                    if !["failed", "timed_out", "cancelled", "cancelling", "crashed"].contains(&status) {
                        let mut updated = current.as_object().cloned().unwrap_or_default();
                        updated.insert("status".to_string(), json!(if *exit_code == Some(0) { "completed" } else { "failed" }));
                        updated.insert("endedAt".to_string(), json!(now_iso()));
                        if let Some(code) = exit_code {
                            updated.insert("exitCode".to_string(), json!(code));
                        }
                        let _ = repos.runs().save(&Value::Object(updated));
                    }
                }
                None
            }
            AdapterEvent::Timeout { reason } => {
                let guard = self.db.lock().unwrap();
                let repos = Repositories::new(&guard.raw);
                if let Ok(Some(current)) = repos.runs().get(run_id) {
                    if matches!(current["status"].as_str(), Some("cancelling" | "cancelled")) { return None; }
                    let mut updated = current.as_object().cloned().unwrap_or_default();
                    updated.insert("status".to_string(), json!(if *reason == TimeoutKind::MaxOutput { "failed" } else { "timed_out" }));
                    updated.insert("endedAt".to_string(), json!(now_iso()));
                    updated.insert("failureCode".to_string(), json!(format!("RUN_{}", reason.as_str().to_uppercase())));
                    let _ = repos.runs().save(&Value::Object(updated));
                }
                None
            }
            AdapterEvent::Error { message } => {
                self.remember_output(run_id, message);
                let guard = self.db.lock().unwrap();
                let repos = Repositories::new(&guard.raw);
                if let Ok(Some(current)) = repos.runs().get(run_id) {
                    if matches!(current["status"].as_str(), Some("cancelling" | "cancelled")) { return None; }
                    let _ = crate::application::connection_service::record_run_rate_limit(&guard.raw, &current, message);
                    let mut updated = current.as_object().cloned().unwrap_or_default();
                    updated.insert("status".to_string(), json!("failed"));
                    updated.insert("endedAt".to_string(), json!(now_iso()));
                    let authentication = session.get("connectionId").and_then(Value::as_str)
                        .and_then(|id| repos.runtime_connections().get(id).ok().flatten())
                        .is_some_and(|connection| connection["kind"] == "login")
                        && crate::runtime::account_auth::is_authentication_error(message);
                    let code = if authentication {
                        "AGENT_NOT_AUTHENTICATED"
                    } else if message.starts_with("Failed to send user message: not_found: trajectory not found:") {
                        "PROVIDER_SESSION_LOST"
                    } else if message.starts_with("OpenCode free usage limit reached.") {
                        "PROVIDER_FREE_QUOTA_EXHAUSTED"
                    } else {
                        "PROVIDER_ERROR"
                    };
                    updated.insert("failureCode".to_string(), json!(code));
                    let _ = repos.runs().save(&Value::Object(updated));
                }
                None
            }
            AdapterEvent::Raw { text, .. } => {
                self.remember_output(run_id, text);
                None
            }
        }
    }

    fn remember_output(&self, run_id: &str, text: &str) {
        let redacted = self.redaction.text(text);
        let mut tails = self.output_tails.lock().unwrap();
        let tail = format!("{}{redacted}", tails.get(run_id).cloned().unwrap_or_default());
        tails.insert(run_id.to_string(), tail.chars().skip(tail.chars().count().saturating_sub(8_192)).collect());
    }

    fn event_detail(&self, value: Option<&Value>, limit: usize) -> Option<String> {
        let value = value?;
        if value.is_null() {
            return None;
        }
        let detail = match value {
            Value::String(text) => text.trim().to_string(),
            other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        };
        if detail.is_empty() || detail == "\"\"" {
            return None;
        }
        Some(self.redaction.text(&detail.chars().take(limit).collect::<String>()))
    }

    async fn collect_run_diff(&self, run: &Value, session: &Value, context: &RunContext) {
        let run_id = run.get("id").and_then(Value::as_str).unwrap_or("");
        let touched: Vec<diff_collector::TouchedFile> = self
            .touched_files
            .lock()
            .unwrap()
            .get(run_id)
            .map(|files| {
                files
                    .values()
                    .map(|(path, change_type)| diff_collector::TouchedFile { path: path.clone(), change_type: change_type.clone() })
                    .collect()
            })
            .unwrap_or_default();
        if touched.is_empty() {
            return;
        }
        let project = Repositories::new(&self.db.lock().unwrap().raw)
            .projects()
            .get(session.get("projectId").and_then(Value::as_str).unwrap_or(""))
            .ok()
            .flatten();
        let cwd = context
            .working_directory
            .clone()
            .or_else(|| project.as_ref().and_then(|p| p.get("rootPath")).and_then(Value::as_str).map(str::to_string));
        let Some(cwd) = cwd else { return };
        let baseline = self.workspace_baselines.lock().unwrap().remove(run_id);
        let native_diff = Repositories::new(&self.db.lock().unwrap().raw).artifacts()
            .get(&format!("native-diff:{run_id}")).ok().flatten();
        if native_diff.is_some() && project.as_ref().and_then(|p| p.get("nonGitDiffMode")).and_then(Value::as_str) == Some("off")
            && diff_collector::is_non_git_workspace(&cwd).await {
            return;
        }
        let comparison_unavailable = baseline.is_none() && diff_collector::is_non_git_workspace(&cwd).await;
        let files = if comparison_unavailable { vec![] } else { diff_collector::collect(&cwd, &touched, baseline.as_ref()).await };
        if files.is_empty() && !comparison_unavailable {
            return;
        }
        let title = session.get("title").and_then(Value::as_str).unwrap_or("");
        let title = if title.is_empty() { "run".to_string() } else { title.chars().take(80).collect::<String>() };
        let name = format!("{title}.diff.json");
        let paths: Vec<Value> = if comparison_unavailable {
            touched.iter().map(|file| json!(file.path)).collect()
        } else {
            files.iter().filter_map(|file| file.get("path").cloned()).collect()
        };
        let mut content = json!({ "files": files, "source": "filesystem" });
        let mut metadata = json!({ "runId": run_id, "source": "filesystem", "paths": paths, "fileCount": files.len() });
        if comparison_unavailable {
            for target in [&mut content, &mut metadata] {
                target["comparisonUnavailable"] = json!(true);
                target["reason"] = json!("non_git_baseline_unavailable");
                target["paths"] = json!(paths);
            }
        }
        let unavailable_paths: Vec<Value> = files.iter().filter(|file| file.get("comparisonUnavailable").and_then(Value::as_bool) == Some(true))
            .filter_map(|file| file.get("path").cloned()).collect();
        if !unavailable_paths.is_empty() {
            for target in [&mut content, &mut metadata] {
                target["comparisonUnavailable"] = json!(true);
                target["reason"] = json!("file_versions_unavailable");
                target["unavailablePaths"] = json!(unavailable_paths);
            }
        }
        let input = artifact_input(
            "diff",
            &name,
            context.project_run_id.as_deref(),
            context.task_id.as_deref(),
            session.get("id").and_then(Value::as_str),
            Some(metadata),
        );
        if let Ok(artifact) = self.artifacts.save(&input, &content.to_string()) {
            let _ = self.events.append(run, session, "git.diff_collected", json!({
                "artifactId": artifact.get("id").cloned().unwrap_or(Value::Null),
                "taskId": context.task_id.clone().map(Value::String).unwrap_or(Value::Null),
                "fileCount": files.len()
            }));
        }
    }
}

fn invalid_field(field: &str, reason: &str) -> CoreError {
    let mut details = Map::new();
    details.insert("field".to_string(), json!(field));
    details.insert("reason".to_string(), json!(reason));
    CoreError::details(ErrorCode::IpcInvalidRequest, details)
}

fn last_message_text(messages: &[Value]) -> Option<String> {
    messages.last().and_then(|message| message.get("text")).and_then(Value::as_str).map(str::to_string)
}

/// Todo-tracking tools carry the whole task list in their input; the desktop
/// goal card needs the full JSON, so those inputs get a larger budget.
fn antigravity_acp_plan_entries(raw: &Value) -> Option<Value> {
    if raw["sessionUpdate"] != "plan" { return None; }
    let source = raw["entries"].as_array()?;
    if source.len() > 256 {return None;}
    let entries: Option<Vec<_>> = source.iter().map(|entry| {
        let title = entry["content"].as_str()?.trim();
        if title.is_empty() { return None; }
        let status = match entry["status"].as_str()? {
            "pending" => "pending", "in_progress" => "in_progress", "completed" => "done", _ => return None,
        };
        Some(json!({"title":title.chars().take(2048).collect::<String>(),"status":status}))
    }).collect();
    entries.map(Value::Array)
}

#[cfg(test)]
#[test]
fn antigravity_acp_plan_shape_is_narrow_ordered_and_can_clear() {
    let raw=json!({"sessionUpdate":"plan","entries":[{"content":"Prepare","status":"completed","priority":"medium","unrelated":"discard"},
        {"content":"Verify","status":"in_progress"},{"content":"Ship","status":"pending"}]});
    assert_eq!(antigravity_acp_plan_entries(&raw).unwrap(),json!([{"title":"Prepare","status":"done"},{"title":"Verify","status":"in_progress"},{"title":"Ship","status":"pending"}]));
    assert_eq!(antigravity_acp_plan_entries(&json!({"sessionUpdate":"plan","entries":[]})),Some(json!([])));
    assert_eq!(antigravity_acp_plan_entries(&json!({"sessionUpdate":"tool_call","entries":[]})),None);
    assert_eq!(antigravity_acp_plan_entries(&json!({"sessionUpdate":"plan","entries":[{"status":"bogus","content":"bad"}]})),None);
}

fn tool_input_limit(tool_name: &str) -> usize {
    let normalized: String = tool_name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if normalized == "run_code" {
        256_000
    } else if ["todolist", "todo_list", "todowrite", "todo_write", "update_plan"].contains(&normalized.as_str()) {
        16_000
    } else {
        2_000
    }
}

/// Reasoning streams are display-only; the collapsed preview reads the latest
/// lines, so oversized streams are capped at the TAIL (keeping the newest
/// content) instead of the head. 20k chars is far beyond what the 384px
/// reasoning card renders usefully, and it bounds both the DB row and every
/// replay copy shipped to the renderer.
const THINKING_TEXT_LIMIT: usize = 20_000;

fn cap_tail(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    text.chars().skip(count - limit).collect()
}

fn event_file_diff(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    let limit = 20_000;
    let before = value.get("before").and_then(Value::as_str).unwrap_or("");
    let after = value.get("after").and_then(Value::as_str).unwrap_or("");
    let truncated = before.len() > limit || after.len() > limit;
    let mut diff = Map::new();
    if let Some(operation) = value.get("operation").cloned() {
        diff.insert("operation".to_string(), operation);
    }
    if let Some(path) = value.get("path").cloned() {
        diff.insert("path".to_string(), path);
    }
    diff.insert("before".to_string(), json!(before.chars().take(limit).collect::<String>()));
    diff.insert("after".to_string(), json!(after.chars().take(limit).collect::<String>()));
    if truncated {
        diff.insert("truncated".to_string(), json!(true));
    }
    Some(Value::Object(diff))
}

fn diff_line_counts(diff: Option<&str>) -> (Option<i64>, Option<i64>) {
    let Some(diff) = diff else {
        return (None, None);
    };
    let mut additions = 0i64;
    let mut deletions = 0i64;
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            additions += 1;
        } else if line.starts_with('-') {
            deletions += 1;
        }
    }
    (Some(additions), Some(deletions))
}

fn normalize_change_type(value: Option<&str>) -> String {
    match value {
        Some("added") | Some("add") | Some("create") => "added",
        Some("deleted") | Some("delete") | Some("remove") => "deleted",
        Some("renamed") | Some("rename") => "renamed",
        Some("modified") => "modified",
        _ => "modified",
    }
    .to_string()
}

fn run_failure_detail(run: &Value) -> String {
    match run.get("failureCode").and_then(Value::as_str) {
        Some("RUN_MAX_OUTPUT") => "CLI output exceeded the configured safety limit".to_string(),
        Some("RUN_IDLE") => "CLI process was idle for too long".to_string(),
        Some("RUN_TIMEOUT") => "CLI process exceeded the configured time limit".to_string(),
        _ => {
            if run.get("status").and_then(Value::as_str) == Some("timed_out") {
                "CLI process timed out".to_string()
            } else {
                "CLI process failed".to_string()
            }
        }
    }
}

/// Resolves a stored MCP capability into an adapter server spec, expanding
/// environment references from the daemon process environment.
pub(crate) fn capability_to_mcp_server(capability: &Value) -> Option<Value> {
    if capability.get("kind").and_then(Value::as_str) != Some("mcp") {
        return None;
    }
    let mcp = capability.get("mcp")?.as_object()?;
    let mut env = Map::new();
    if let Some(base) = mcp.get("env").and_then(Value::as_object) {
        for (key, value) in base {
            env.insert(key.clone(), value.clone());
        }
    }
    for name in mcp.get("envPassthrough").and_then(Value::as_array).cloned().unwrap_or_default() {
        if let Some(name) = name.as_str() {
            if !env.contains_key(name) {
                if let Ok(value) = std::env::var(name) {
                    env.insert(name.to_string(), json!(value));
                }
            }
        }
    }
    let mut headers = Map::new();
    if let Some(base) = mcp.get("headers").and_then(Value::as_object) {
        for (key, value) in base {
            headers.insert(key.clone(), value.clone());
        }
    }
    if let Some(env_var) = mcp.get("bearerTokenEnvVar").and_then(Value::as_str) {
        if let Ok(token) = std::env::var(env_var) {
            headers.entry("Authorization".to_string()).or_insert_with(|| json!(format!("Bearer {token}")));
        }
    }
    if let Some(env_headers) = mcp.get("envHeaders").and_then(Value::as_object) {
        for (header, env_name) in env_headers {
            if let Some(env_name) = env_name.as_str() {
                if let Ok(value) = std::env::var(env_name) {
                    headers.insert(header.clone(), json!(value));
                }
            }
        }
    }
    // Provider tool names derive from the server name; keep it CLI-safe.
    let name = capability.get("name").and_then(Value::as_str).unwrap_or("");
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let name = slug.trim_matches('-').to_string();
    let name = if name.is_empty() { "mcp".to_string() } else { name };

    let mut server = Map::new();
    server.insert("name".to_string(), json!(name));
    server.insert("transport".to_string(), mcp.get("transport").cloned().unwrap_or(Value::Null));
    if let Some(command) = mcp.get("command").cloned() {
        server.insert("command".to_string(), command);
    }
    if let Some(args) = mcp.get("args").cloned() {
        server.insert("args".to_string(), args);
    }
    if !env.is_empty() {
        server.insert("env".to_string(), Value::Object(env));
    }
    if let Some(cwd) = mcp.get("cwd").cloned() {
        server.insert("cwd".to_string(), cwd);
    }
    if let Some(url) = mcp.get("url").cloned() {
        server.insert("url".to_string(), url);
    }
    if !headers.is_empty() {
        server.insert("headers".to_string(), Value::Object(headers));
    }
    Some(Value::Object(server))
}
