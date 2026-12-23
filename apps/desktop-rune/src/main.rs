#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod account_login;
mod assistant;
mod core;
mod native;
mod panels;
mod scheduler;
mod session_port;
mod settings_api;
mod voice;
// Shared Rust-only file staging. No shell framework or JS runtime.
#[rustfmt::skip]
#[path="../../../rust/desktop-shared/attachment_files.rs"]
mod attachment_files;
mod motion;
mod notifications;
#[cfg(test)]
mod tests;
mod timeline;
mod timeline_model;
mod ui;
use base64::{Engine, engine::general_purpose::STANDARD};
use opencode_kit::{
    client::PathAttachment,
    model::{Attachment, Transcript},
};
use rune::{App, AppSpec, Key, KeyEvent, TextEdit, Tx, Waker};
use rune_knobs::Knobs;
use scheduler::Scheduler;
use serde_json::{Value, json};
use session_view::{
    TimelineHost, ViewState,
    composer::{self, ComposerHost},
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use timeline::{Timeline, items, str_at};

struct Draft {
    references: HashMap<String, Value>,
    options: Value,
    team_id: String,
    goal: bool,
    selection: Value,
    edit: TextEdit,
    files: Vec<PathAttachment>,
    images: Vec<Attachment>,
    editing_message: Option<(String, String)>,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            references: HashMap::new(),
            options: Value::Null,
            team_id: String::new(),
            goal: false,
            selection: Value::Null,
            edit: TextEdit::new(""),
            files: vec![],
            images: vec![],
            editing_message: None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Project,
    Agent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum WorkspaceMode {
    #[default]
    Direct,
    Worktree,
    Arena,
}
enum Action {
    Models(u64, bool),
    ConfigureModel,
    ConfigureOptions,
    Modes(String),
    References(u64),
    Compact(bool),
    Usage,
    Terminal(u64, &'static str, String),
    Inspector,
    Quota(String),
    Catalog,
    Open,
    Wait,
    Pending,
    Send(String, bool),
    FollowUp(bool),
    Fork(String, String),
    Cancel,
    Navigate,
    PanelRead(u64, u64),
    SettingsRead(u64, &'static str, String, u64),
    Settings(u64),
    Panel(u64),
    PanelAction(u64),
    ProjectAdd,
    DeleteSession,
    Create,
    ArenaCreate,
    WorktreeStats,
    WorktreeMerge(bool),
    WorktreeDiscard,
    Handoff,
    HandoffModels(u64),
    ScriptList,
    ScriptRun,
}
const CATALOG_REFRESH_SECS: f64 = 30.;

struct Ticket {
    epoch: u64,
    action: Action,
}
struct Desktop {
    knobs: Knobs,
    clock: f64,
    view: ViewState,
    catalog: Value,
    catalog_revision: u64,
    session: String,
    epoch: u64,
    timeline: Option<Timeline>,
    timeline_ui: ui::session_timeline::State,
    voice: voice::Recorder,
    draft: Draft,
    drafts: HashMap<String, Draft>,
    search: TextEdit,
    collapsed: HashSet<String>,
    sidebar: bool,
    sidebar_width: Option<f32>,
    searching: bool,
    search_cursor: usize,
    dark: Option<bool>,
    preferences_dir: Option<PathBuf>,
    reduce_motion: bool,
    logos: HashMap<&'static str, rune::Image>,
    fx: motion::Effects,
    narrow_sidebar: bool,
    expanded_parents: HashSet<String>,
    active_only: bool,
    project_limits: HashMap<String, usize>,
    deleting: Option<String>,
    controls: ui::controls::State,
    references: ui::references::State,
    usage: ui::usage::State,
    dock: ui::dock::State,
    add_project: Option<ui::add_project::State>,
    notifications: notifications::Notifications,
    settings: ui::settings::State,
    panel: panels::Panel,
    browser: ui::browser::Browser,
    assistant: ui::assistant::State,
    workflows: ui::workflows::State,
    core: Option<std::sync::Arc<core::Native>>,
    new_project: Option<String>,
    new_agent: String,
    workspace_mode: WorkspaceMode,
    arena_agents: Vec<String>,
    arena_compare_open: bool,
    worktree_stats: HashMap<String, Value>,
    worktree_busy: bool,
    handoff: ui::handoff::State,
    runner: ui::runner::State,
    attention_open: bool,
    first_message: bool,
    picker: Option<Picker>,
    models: ui::models::State,
    spot: rune::Live<[f32; 2]>,
    hover_send: bool,
    hover_attach: bool,
    hover_composer: bool,
    pending: Value,
    error: String,
    status: String,
    toast: Option<(String, &'static str, f64)>,
    nav_history: Vec<String>,
    nav_index: usize,
    nav_jumping: bool,
    link: Option<Scheduler>,
    counter: u64,
    requests: HashMap<u64, Ticket>,
    refresh_at: f64,
    headless: bool,
    connected: bool,
}
impl Desktop {
    fn from_initial(mut initial: Value, headless: bool) -> Self {
        let mut catalog = initial["catalog"].take();
        let session = initial["sessionId"]
            .as_str()
            .filter(|id| sessions(&catalog).any(|s| s["id"] == *id))
            .or_else(|| sessions(&catalog).next().and_then(|s| s["id"].as_str()))
            .unwrap_or("")
            .to_owned();
        if catalog.is_null() {
            catalog = json!({"projects":[],"agents":[]})
        }
        let timeline = Timeline::open_for(
            &session,
            initial["snapshot"].take(),
            session_provider_in_catalog(&catalog, &session),
        );
        let initial_history = if session.is_empty() {
            Vec::new()
        } else {
            vec![session.clone()]
        };
        Self {
            knobs: Knobs::default(),
            view: ViewState::default(),
            clock: 0.,
            catalog,
            catalog_revision: 0,
            session,
            epoch: 0,
            timeline,
            timeline_ui: ui::session_timeline::State::initial(),
            voice: voice::Recorder::default(),
            draft: Draft::default(),
            drafts: HashMap::new(),
            search: TextEdit::new(""),
            collapsed: HashSet::new(),
            sidebar: true,
            sidebar_width: None,
            searching: false,
            search_cursor: 0,
            notifications: Default::default(),
            settings: ui::settings::State::initial(),
            preferences_dir: None,
            dark: initial["appearance"]["dark"].as_bool(),
            reduce_motion: initial["appearance"]["reduceMotion"]
                .as_bool()
                .unwrap_or(false),
            logos: HashMap::new(),
            fx: Default::default(),
            narrow_sidebar: false,
            expanded_parents: HashSet::new(),
            active_only: false,
            project_limits: HashMap::new(),
            deleting: None,
            controls: Default::default(),
            references: Default::default(),
            usage: Default::default(),
            dock: Default::default(),
            add_project: None,
            panel: Default::default(),
            browser: Default::default(),
            assistant: Default::default(),
            workflows: Default::default(),
            core: None,
            new_project: None,
            new_agent: String::new(),
            workspace_mode: WorkspaceMode::Direct,
            arena_agents: Vec::new(),
            arena_compare_open: false,
            worktree_stats: HashMap::new(),
            worktree_busy: false,
            handoff: Default::default(),
            runner: Default::default(),
            attention_open: false,
            first_message: false,
            picker: None,
            models: Default::default(),
            spot: rune::Live::new([-1000., -1000.]),
            hover_send: false,
            hover_attach: false,
            hover_composer: false,
            pending: Value::Null,
            error: str_at(&initial, "error").into(),
            status: String::new(),
            toast: None,
            nav_history: initial_history,
            nav_index: 0,
            nav_jumping: false,
            link: None,
            counter: 0,
            requests: HashMap::new(),
            refresh_at: CATALOG_REFRESH_SECS,
            headless,
            connected: false,
        }
    }
    pub(crate) fn flash_toast(
        &mut self,
        msg: impl Into<String>,
        tone: &'static str,
        tx: &mut Tx,
    ) {
        let expires = self.clock + 2.2;
        self.toast = Some((msg.into(), tone, expires));
        tx.wake_at(expires + 0.05);
    }
    pub(crate) fn ensure_arena_agents(&mut self) {
        let enabled: Vec<String> = items(&self.catalog["agents"])
            .iter()
            .filter(|a| a["enabled"] == true)
            .filter_map(|a| a["id"].as_str().map(str::to_owned))
            .collect();
        self.arena_agents.retain(|id| enabled.contains(id));
        if self.arena_agents.len() < 2 {
            if !self.new_agent.is_empty()
                && enabled.contains(&self.new_agent)
                && !self.arena_agents.contains(&self.new_agent)
            {
                self.arena_agents.insert(0, self.new_agent.clone());
            }
            for id in &enabled {
                if self.arena_agents.len() >= 2 {
                    break;
                }
                if !self.arena_agents.contains(id) {
                    self.arena_agents.push(id.clone());
                }
            }
        }
    }
    pub(crate) fn arena_siblings(&self) -> Vec<&Value> {
        let Some(cur) = self.current() else {
            return Vec::new();
        };
        let group = str_at(cur, "arenaGroupId");
        if group.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<&Value> = sessions(&self.catalog)
            .filter(|s| str_at(s, "arenaGroupId") == group)
            .collect();
        out.sort_by(|a, b| {
            str_at(a, "title")
                .cmp(str_at(b, "title"))
                .then_with(|| str_at(a, "id").cmp(str_at(b, "id")))
        });
        out
    }
    pub(crate) fn request_worktree_stats(&mut self) {
        let siblings = self.arena_siblings();
        let targets: Vec<Value> = if !siblings.is_empty() {
            siblings
                .iter()
                .filter_map(|s| {
                    let path = str_at(s, "nativeWorkingDirectory");
                    if path.is_empty() {
                        return None;
                    }
                    Some(json!({
                        "sessionId": s["id"],
                        "path": path,
                        "baseCommit": s["worktreeBaseCommit"],
                    }))
                })
                .collect()
        } else if let Some(cur) = self.current() {
            let path = str_at(cur, "nativeWorkingDirectory");
            if path.is_empty() || str_at(cur, "worktreeBranch").is_empty() {
                Vec::new()
            } else {
                vec![json!({
                    "sessionId": cur["id"],
                    "path": path,
                    "baseCommit": cur["worktreeBaseCommit"],
                })]
            }
        } else {
            Vec::new()
        };
        if targets.is_empty() {
            return;
        }
        if self
            .requests
            .values()
            .any(|t| t.epoch == self.epoch && matches!(t.action, Action::WorktreeStats))
        {
            return;
        }
        self.command(
            Action::WorktreeStats,
            "worktree.stats",
            json!({ "targets": targets }),
        );
    }
    pub(crate) fn last_user_prompt(&self) -> Option<String> {
        let tl = self.timeline.as_ref()?;
        tl.projected.iter().rev().flatten().find_map(|ev| {
            if let crate::timeline_model::EventData::Message {
                sender: crate::timeline_model::Sender::User,
                text,
                ..
            } = &ev.data
            {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
            None
        })
    }
    fn navigate_history(&mut self, delta: isize) -> bool {
        if self.nav_history.len() < 2 {
            return false;
        }
        let target = self.nav_index as isize + delta;
        if target < 0 || (target as usize) >= self.nav_history.len() {
            return false;
        }
        let target_idx = target as usize;
        let id = self.nav_history[target_idx].clone();
        if id.is_empty() || !sessions(&self.catalog).any(|s| s["id"] == id) {
            return false;
        }
        self.nav_index = target_idx;
        self.nav_jumping = true;
        self.select(id);
        self.nav_jumping = false;
        true
    }
    fn current(&self) -> Option<&Value> {
        sessions(&self.catalog).find(|s| s["id"] == self.session)
    }
    fn command(&mut self, action: Action, method: &str, mut input: Value) {
        if self.headless {
            return;
        }
        if input.get("sessionId").is_none() {
            input["sessionId"] = json!(self.session)
        }
        self.counter += 1;
        if self
            .link
            .as_ref()
            .is_some_and(|b| b.send(self.counter, method, input))
        {
            self.requests.insert(
                self.counter,
                Ticket {
                    epoch: self.epoch,
                    action,
                },
            );
        } else {
            self.error = "与 Rust 核心的连接已断开".into()
        }
    }
    fn refresh(&mut self) {
        if !self
            .requests
            .values()
            .any(|t| matches!(t.action, Action::Catalog))
        {
            self.command(Action::Catalog, "catalog", json!({}));
        }
        self.refresh_at = self.clock + CATALOG_REFRESH_SECS;
    }
    fn navigate(&mut self, page: &str, project: &str) {
        self.controls.open = None;
        self.references.close();
        self.usage.close();
        self.dock.overview = false;
        self.narrow_sidebar = false;
        if matches!(page, "session-usage" | "session-requests") {
            ui::settings::session_usage(self, page == "session-requests");
            return;
        }
        if !self.settings.visible()
            && matches!(page, "agents" | "skills" | "mcp" | "plugins")
        {
            self.dock.reset();
            self.close_panel();
            let section = match page {
                "agents" => "agents",
                "mcp" => "mcp",
                "plugins" => "plugins",
                _ => "skills",
            };
            ui::settings::open_embedded(self, section);
            return;
        }
        if let Some(section) = ui::settings::route(page) {
            ui::settings::open(self, section);
            return;
        }
        ui::settings::close_embedded(self);
        if matches!(page, "session" | "panel/inspector") && self.current().is_some() {
            ui::dock::set_inspector(self, true);
            return;
        }
        if ui::dock::is_tool(page) && self.current().is_some() {
            ui::dock::open(self, page);
            return;
        }
        self.dock.reset();
        self.load_panel(page, project);
    }
    fn load_panel(&mut self, page: &str, project: &str) {
        self.panel.serial += 1;
        if self.panel.page != page {
            self.panel.edits.clear();
            self.panel.choices.clear();
        }
        self.panel.preview = Value::Null;
        self.panel.commit = Value::Null;
        self.panel.selected.clear();
        self.panel.page = page.to_owned();
        self.panel.project = if !project.is_empty() {
            project.to_owned()
        } else {
            self.new_project.clone().unwrap_or_else(|| {
                self.current()
                    .map(|s| str_at(s, "projectId").to_owned())
                    .unwrap_or_default()
            })
        };
        self.panel.data = Value::Null;
        self.panel.error.clear();
        match page {
            "assistant" => return ui::assistant::open(self),
            "workflows" => return ui::workflows::open(self),
            _ => (),
        }
        let input =
            json!({"page":page,"projectId":self.panel.project,"agentInstanceId":self.new_agent});
        self.command(Action::Panel(self.panel.serial), "panel", input)
    }
    fn close_panel(&mut self) {
        self.panel = panels::Panel {
            serial: self.panel.serial + 1,
            ..Default::default()
        };
    }
    fn panel_action(&mut self, mut input: Value) {
        if matches!(
            str_at(&input, "action"),
            "gitHistory"
                | "gitPreview"
                | "gitFiles"
                | "gitEdit"
                | "gitStashList"
                | "gitPrStatus"
                | "workflowRun"
        ) {
            self.panel.read += 1;
            input["projectId"] = json!(self.panel.project);
            self.panel.error.clear();
            self.command(
                Action::PanelRead(self.panel.serial, self.panel.read),
                "panel.action",
                input,
            );
            return;
        }
        if self
            .requests
            .values()
            .any(|ticket| matches!(ticket.action,Action::PanelAction(n) if n==self.panel.serial))
        {
            return;
        }
        self.panel.error.clear();
        input["projectId"] = if self.panel.project.is_empty() {
            self.current()
                .map(|v| v["projectId"].clone())
                .unwrap_or_default()
        } else {
            json!(self.panel.project)
        };
        self.command(
            Action::PanelAction(self.panel.serial),
            "panel.action",
            input,
        )
    }
    fn select(&mut self, id: String) {
        ui::settings::close_embedded(self);
        self.settings.snippet = None;
        self.dock.reset();
        self.usage.reset();
        self.references.close();
        self.controls.open = None;
        self.close_panel();
        self.searching = false;
        self.search = TextEdit::new("");
        if self.session != id {
            self.panel.message = None;
            let old = std::mem::take(&mut self.draft);
            if old.options.is_object()
                || !old.team_id.is_empty()
                || old.goal
                || old.selection.is_object()
                || !old.edit.text.is_empty()
                || !old.files.is_empty()
                || !old.images.is_empty()
            {
                self.drafts.insert(self.session.clone(), old);
            }
            self.draft = self.drafts.remove(&id).unwrap_or_default();
        }
        self.first_message = false;
        self.picker = None;
        self.models = Default::default();
        self.hover_send = false;
        self.hover_attach = false;
        self.hover_composer = false;
        self.spot.set([-1000., -1000.]);
        self.fx = Default::default();
        self.epoch += 1;
        if !self.nav_jumping && !id.is_empty() && self.session != id {
            if self.nav_history.is_empty() {
                self.nav_history.push(id.clone());
                self.nav_index = 0;
            } else {
                if self.nav_index + 1 < self.nav_history.len() {
                    self.nav_history.truncate(self.nav_index + 1);
                }
                if self.nav_history.last().map(String::as_str) != Some(id.as_str()) {
                    self.nav_history.push(id.clone());
                    if self.nav_history.len() > 40 {
                        self.nav_history.remove(0);
                    }
                    self.nav_index = self.nav_history.len() - 1;
                }
            }
        }
        let prev_arena = self
            .current()
            .map(|c| str_at(c, "arenaGroupId").to_owned())
            .unwrap_or_default();
        let next_arena = sessions(&self.catalog)
            .find(|s| s["id"] == id)
            .map(|c| str_at(c, "arenaGroupId").to_owned())
            .unwrap_or_default();
        if next_arena.is_empty() || next_arena != prev_arena {
            self.arena_compare_open = false;
            self.worktree_stats.clear();
        }
        self.worktree_busy = false;
        self.handoff.open = false;
        self.runner.open = false;
        self.attention_open = false;
        self.session = id;
        self.narrow_sidebar = false;
        self.error.clear();
        self.status.clear();
        ui::sidebar::reveal(self);
        self.pending = Value::Null;
        self.new_project = None;
        self.timeline = None;
        self.timeline_ui.reset_for_session();
        if !self.session.is_empty() {
            // Local scheduler hint only. Core still receives just the session id.
            let provider = session_provider_in_catalog(&self.catalog, &self.session);
            self.command(Action::Open, "open", json!({"providerId":provider}));
            self.pending_requests();
            ui::inspector::refresh(self, false);
            ui::controls::discover(self, false);
        }
    }
    fn start_task(&mut self, project: String, tx: &mut Tx) {
        if self.creating() && self.new_project.is_some() {
            return;
        }
        let previous_agent = self.new_agent.clone();
        let preferred = self
            .current()
            .map(|s| str_at(s, "agentInstanceId"))
            .unwrap_or(&self.new_agent);
        let agents = items(&self.catalog["agents"]);
        self.new_agent = agents
            .iter()
            .find(|a| a["enabled"] == true && a["id"] == preferred)
            .or_else(|| agents.iter().find(|a| a["enabled"] == true))
            .map(|a| str_at(a, "id").to_owned())
            .unwrap_or_default();
        self.select(String::new());
        if self.new_agent != previous_agent {
            self.draft.options = Value::Null;
            self.draft.goal = false;
        }
        if self.draft.selection["projectId"] != project
            || self.draft.selection["agentInstanceId"] != self.new_agent
        {
            self.draft.selection = Value::Null;
        }
        self.new_project = Some(project);
        self.arena_compare_open = false;
        self.ensure_arena_agents();
        ui::controls::discover(self, false);
        self.refresh_at = self.clock + CATALOG_REFRESH_SECS;
        self.draft.edit.focused = true;
        tx.focus("prompt", false);
        tx.animated();
    }
    fn creating(&self) -> bool {
        self.requests
            .values()
            .any(|t| matches!(t.action, Action::Create | Action::ArenaCreate))
    }
    fn pending_requests(&mut self) {
        if !self
            .requests
            .values()
            .any(|t| t.epoch == self.epoch && matches!(t.action, Action::Pending))
        {
            let run = self.current().map(|v| v["projectRunId"].clone());
            self.command(Action::Pending, "pending", json!({"projectRunId":run}));
        }
    }
    fn wait(&mut self) {
        if let Some(t) = &self.timeline {
            self.command(Action::Wait, "wait", json!({"revision":t.revision}));
        }
    }
    fn save_dimensions(&mut self) {
        if let Some(data) = &self.preferences_dir {
            let path = data.join("rune-layout.json");
            if let Err(e) = std::fs::write(
                path,
                json!({"dockWidth":self.dock.width,"sidebarWidth":self.sidebar_width,"inspectorOpen":self.dock.inspector}).to_string(),
            ) {
                self.error = e.to_string()
            }
        }
    }
    fn set_appearance(&mut self, dark: Option<bool>, reduced: bool) {
        self.dark = dark;
        self.reduce_motion = reduced;
        if reduced {
            self.fx = Default::default()
        }
        if let Some(data) = &self.preferences_dir {
            if let Err(e) = std::fs::write(
                data.join("rune-appearance.json"),
                json!({"dark":dark,"reduceMotion":reduced}).to_string(),
            ) {
                self.error = e.to_string()
            }
        }
    }
    #[cfg(test)]
    fn reply(&mut self, reply: Value, tx: &mut Tx) -> bool {
        self.receive(
            scheduler::Reply {
                envelope: reply,
                timeline: None,
            },
            tx,
        )
    }
    fn receive(&mut self, response: scheduler::Reply, tx: &mut Tx) -> bool {
        let mut reply = response.envelope;
        let Some(ticket) = reply["id"]
            .as_u64()
            .and_then(|id| self.requests.remove(&id))
        else {
            return false;
        };
        if let Action::SettingsRead(serial, op, id, revision) = &ticket.action {
            return ui::settings::read_reply(self, *serial, op, id, *revision, reply);
        }
        if let Action::Settings(serial) = ticket.action {
            return ui::settings::receive(self, serial, reply);
        }
        let same = ticket.epoch == self.epoch;
        if !same
            && !matches!(
                ticket.action,
                Action::Send(..)
                    | Action::Catalog
                    | Action::Create
                    | Action::ArenaCreate
                    | Action::WorktreeMerge(_)
                    | Action::WorktreeDiscard
                    | Action::Handoff
                    | Action::HandoffModels(_)
                    | Action::ScriptList
                    | Action::ScriptRun
                    | Action::Fork(..)
                    | Action::DeleteSession
            )
        {
            return false;
        }
        let error = str_at(&reply, "error");
        if matches!(ticket.action, Action::DeleteSession) {
            self.deleting = None;
            if !error.is_empty() {
                self.error = error.to_owned();
                return true;
            }
            let ids = items(&reply["data"]["sessionIds"]);
            for id in ids.iter().filter_map(Value::as_str) {
                self.drafts.remove(id);
                self.expanded_parents.remove(id);
            }
            if ids.iter().any(|v| v == &self.session) {
                self.draft = Draft::default();
                ui::new_task(self, tx)
            }
            self.refresh();
            return true;
        }
        if let Action::Terminal(serial, method, ref id) = ticket.action {
            if serial != self.panel.serial || self.panel.page != "panel/terminal" {
                return false;
            }
            return ui::terminal::reply(self, method, id, &reply["data"], error, tx);
        }
        if let Action::Quota(id) = &ticket.action {
            self.dock.details.quota(id, &reply["data"], error);
            return true;
        }
        if matches!(ticket.action, Action::Inspector) {
            ui::inspector::loaded(self, reply["data"].take());
            return true;
        }
        if matches!(ticket.action, Action::Usage) {
            if error.is_empty() {
                self.usage.total = reply["data"]["totalTokens"].as_u64();
            }
            return true;
        }
        if let Action::Compact(typed) = ticket.action {
            if error.is_empty() {
                self.status = "上下文已压缩".into();
                self.usage.dismissed.insert(self.session.clone(), 100.);
                if typed && self.draft.edit.text.trim() == "/compact" {
                    self.draft.edit = TextEdit::new("");
                }
                self.pending_requests();
            } else {
                self.error = error.to_owned()
            }
            return true;
        }
        if let Action::References(serial) = ticket.action {
            return self.references.loaded(serial, &reply["data"], error);
        }
        if let Action::Modes(key) = &ticket.action {
            self.controls.registries.insert(
                key.clone(),
                if error.is_empty() {
                    reply["data"].clone()
                } else {
                    json!({"error":error})
                },
            );
            return true;
        }
        if matches!(ticket.action, Action::ProjectAdd)
            && !error.is_empty()
            && let Some(form) = &mut self.add_project
        {
            form.error = error.to_owned();
            return true;
        }
        if let Action::PanelRead(_, read) = ticket.action
            && read != self.panel.read
        {
            return false;
        }
        if let Action::Panel(n) | Action::PanelAction(n) | Action::PanelRead(n, _) = ticket.action {
            if n != self.panel.serial {
                return false;
            }
            self.panel.error = error.to_owned();
            if !error.is_empty() {
                return true;
            }
            if ui::changes::action(self, &reply["data"]) {
                return true;
            }
            if matches!(ticket.action, Action::Panel(_)) {
                self.panel.data = reply["data"].take();
                ui::terminal::listed(self, tx);
                ui::changes::loaded(self);
            } else if !reply["data"]["preview"].is_null() {
                self.panel.preview = reply["data"]["preview"].take();
                ui::changes::preview(self);
            } else if !reply["data"]["commit"].is_null() {
                self.panel.commit = reply["data"]["commit"].take();
                ui::changes::commit_files(self);
            } else if !reply["data"]["listing"].is_null() {
                self.panel.data = reply["data"]["listing"].take();
                if let Some(id) = reply["data"]["updated"].as_str() {
                    self.panel.edits.remove(&("model".into(), id.to_owned()));
                }
                if reply["data"]["committed"] == true {
                    self.panel.message = None;
                    self.panel.selected.clear();
                    self.panel.preview = Value::Null;
                    self.panel.commit = Value::Null;
                }
                if let Some(pid) = reply["data"]["removedProject"].as_str() {
                    self.panel.selected.remove(&format!("rm:{pid}"));
                    self.panel.selected.remove(&format!("exp:{pid}"));
                    self.flash_toast("已从工作台移除项目", "ok", tx);
                }
                ui::changes::loaded(self);
                self.refresh();
            } else {
                if self.panel.page == "agents"
                    && self.new_project.is_some()
                    && let Some(id) = reply["data"]["agentInstanceId"].as_str()
                {
                    self.new_agent = id.to_owned();
                    self.draft.selection = Value::Null;
                }
                self.refresh();
                if !self.session.is_empty() {
                    self.pending_requests()
                }
                if !ui::dock::is_tool(&self.panel.page) {
                    self.close_panel()
                }
            }
            return true;
        }
        if let Action::Models(generation, switching) = ticket.action {
            if generation != self.models.generation {
                return false;
            }
            self.models.loading = false;
            if !error.is_empty() {
                if switching {
                    self.error = error.to_owned();
                }
                self.models.data = json!({"error":error});
            } else {
                ui::models::loaded(self, reply["data"].take(), switching);
            }
            return true;
        }
        if matches!(ticket.action, Action::ConfigureModel) && !error.is_empty() {
            self.models.data["error"] = json!(error);
        }
        if matches!(
            ticket.action,
            Action::WorktreeMerge(_) | Action::WorktreeDiscard
        ) {
            self.worktree_busy = false;
        }
        if let Action::HandoffModels(generation) = ticket.action {
            let err_msg = error.to_owned();
            ui::handoff::models_loaded(self, generation, reply["data"].take(), &err_msg);
            return true;
        }
        if matches!(ticket.action, Action::Handoff) {
            self.handoff.busy = false;
        }
        if matches!(ticket.action, Action::ScriptRun) {
            self.runner.running_cmd = None;
        }
        if !error.is_empty() {
            if matches!(ticket.action, Action::Open) {
                self.first_message = false;
            }
            if !same {
                self.refresh();
                return true;
            }
            if matches!(ticket.action, Action::Send(..)) {
                self.fx.clear_send();
            }
            self.error = error.to_owned();
            self.status.clear();
            if matches!(ticket.action, Action::Wait | Action::Open) {
                self.timeline = None
            }
            return true;
        }
        let data = reply["data"].take();
        match ticket.action {
            Action::Models(..)
            | Action::Modes(_)
            | Action::Terminal(..)
            | Action::Inspector
            | Action::Quota(_)
            | Action::Usage
            | Action::Compact(_)
            | Action::References(_)
            | Action::DeleteSession => unreachable!(),
            Action::ConfigureModel | Action::ConfigureOptions => {
                if data["id"] == self.session {
                    for group in self.catalog["projects"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                    {
                        if let Some(session) = group["sessions"]
                            .as_array_mut()
                            .and_then(|rows| rows.iter_mut().find(|v| v["id"] == self.session))
                        {
                            *session = data;
                            self.catalog_revision += 1;
                            break;
                        }
                    }
                    self.error.clear();
                    self.models.data["error"] = Value::Null;
                    self.refresh();
                }
            }
            Action::Catalog => {
                // A catalog requested before a create or tab switch may omit the
                // new selection. Fetch a fresh one instead of clearing that session.
                if !same {
                    self.refresh();
                    return false;
                }
                let changed = data != self.catalog;
                if changed {
                    self.catalog = data;
                    self.catalog_revision += 1;
                }
                ui::controls::discover(self, false);
                if !self.session.is_empty() && self.current().is_none() {
                    ui::new_task(self, tx)
                }
                return changed;
            }
            Action::Open => {
                let provider = session_provider_in_catalog(&self.catalog, &self.session);
                self.timeline = match response.timeline {
                    Some(mut loaded) => {
                        // The catalog can change while the worker is loading history.
                        loaded.set_provider(provider);
                        Some(*loaded)
                    }
                    None => Timeline::open_for(&self.session, data, provider),
                };
                if self.timeline.is_none() {
                    self.first_message = false;
                    self.error = "读取会话失败，请重新载入".into()
                } else {
                    if !self.connected && !self.headless {
                        eprintln!("Session timeline connected");
                        self.connected = true;
                    }
                    self.wait();
                    self.request_worktree_stats();
                    if std::mem::take(&mut self.first_message) {
                        if self.busy()
                            || self.team()
                            || self
                                .timeline
                                .as_ref()
                                .is_none_or(|t| !t.blocks.is_empty())
                        {
                            self.error = "新会话的状态已改变，草稿已保留。".into();
                        } else {
                            self.composer_send(tx);
                        }
                    }
                }
            }
            Action::Wait => {
                let before = self
                    .timeline
                    .as_ref()
                    .and_then(Timeline::active_run)
                    .is_some();
                let needs_attention = items(&data["changes"]).iter().any(|c| {
                    items(&c["operations"]).iter().any(|op| {
                        matches!(
                            str_at(&op["block"], "kind"),
                            "interaction" | "approval" | "user_append"
                        ) || op["type"] == "block_updated"
                    })
                });
                let changed = self.timeline.as_mut().and_then(|t| t.apply(data));
                if changed.is_none() {
                    self.select(self.session.clone());
                    return true;
                }
                let busy = self.busy();
                if let Some(t) = self.timeline.as_ref() {
                    if !self.reduce_motion && self.fx.observe(t, before, busy, self.clock) {
                        tx.animated();
                    }
                }
                if self.timeline_ui.search_open && changed == Some(true) {
                    self.timeline_ui.recompute_search(self.timeline.as_ref());
                }
                if before && !busy {
                    match self.timeline.as_ref().map(Timeline::status) {
                        Some("completed") => self.notify_run("运行完成"),
                        Some("failed") => self.notify_run("运行失败"),
                        _ => {}
                    }
                    if self.dock.open
                        && !self.dock.launcher
                        && matches!(
                            self.panel.page.as_str(),
                            "panel/source-control"
                                | "panel/artifacts"
                                | "panel/tools"
                                | "panel/workflow"
                        )
                    {
                        ui::dock::reload(self)
                    }
                    ui::inspector::refresh(self, true);
                    self.request_worktree_stats();
                }
                if before != busy || needs_attention {
                    self.pending_requests();
                }
                if self.clock >= self.refresh_at {
                    self.refresh();
                    self.pending_requests()
                }
                self.wait();
                return changed == Some(true);
            }
            Action::Pending => {
                if self.dock.open
                    && !self.dock.launcher
                    && self.panel.page == "panel/workflow"
                    && self.panel.data["id"].is_string()
                    && matches!(
                        str_at(&self.panel.data, "status"),
                        "running" | "waiting" | "paused" | "pending"
                    )
                {
                    self.panel_action(json!({"action":"workflowRun","id":self.panel.data["id"]}))
                }
                ui::inspector::refresh(self, false);
                if self.panel.page == "panel/dag" && data["tasks"].is_array() {
                    self.panel.data = data["tasks"].clone()
                }
                let changed = self.pending != data;
                if changed
                    && self.pending.is_object()
                    && items(&data["approvals"]).iter().any(|a| {
                        !items(&self.pending["approvals"])
                            .iter()
                            .any(|b| b["id"] == a["id"])
                    })
                {
                    self.notify_run("待审批")
                }
                self.pending = data;
                return changed;
            }
            Action::Send(id, steer) => {
                if self.session == id {
                    self.references
                        .record(&self.draft, self.preferences_dir.as_deref());
                    let was_edit = self.draft.editing_message.is_some();
                    self.draft = Draft::default();
                    self.draft.edit.focused = true;
                    let delivery = str_at(&data, "delivery");
                    self.status = if data["mode"] == "queue" {
                        if steer {
                            "当前 Provider 不支持即时引导，已转为排队".into()
                        } else {
                            "消息已加入队列".into()
                        }
                    } else if delivery == "unconfirmed" {
                        "未能确认本轮收到，没有重发".into()
                    } else if delivery == "not_sent" {
                        "未送达本轮，没有另开一轮".into()
                    } else if was_edit {
                        "已回退并重新发送修改后的消息".into()
                    } else {
                        String::new()
                    };
                    if data["mode"] == "queue" || data["recorded"] == true || !delivery.is_empty() {
                        self.pending_requests();
                    }
                    tx.follow_edge();
                } else {
                    self.drafts.remove(&id);
                }
                self.refresh();
            }
            Action::FollowUp(steer) => {
                let delivery = str_at(&data, "delivery");
                if steer && data["mode"] == "queue" {
                    self.status = "当前 Provider 不支持即时引导，仍保留在队列中".into();
                } else if steer && delivery == "unconfirmed" {
                    self.status = "未能确认本轮收到，没有重发".into();
                } else if steer && delivery == "not_sent" {
                    self.status = "未送达本轮，没有另开一轮".into();
                } else if steer {
                    self.status = "已提升为即时引导".into();
                } else {
                    self.status = "已移除排队消息".into();
                }
                self.pending_requests();
            }
            Action::Fork(seed_draft, status_msg) => {
                let id = str_at(&data, "id").to_owned();
                if id.is_empty() {
                    self.error = "创建新会话失败".into();
                    return true;
                }
                if let Some(group) = self.catalog["projects"]
                    .as_array_mut()
                    .and_then(|ps| ps.iter_mut().find(|p| p["id"] == data["projectId"]))
                    && let Some(rows) = group["sessions"].as_array_mut()
                {
                    rows.retain(|s| s["id"] != id);
                    self.catalog_revision += 1;
                    rows.insert(0, data);
                }
                self.select(id);
                if !seed_draft.is_empty() {
                    self.draft.edit = TextEdit::new(&seed_draft);
                    self.draft.edit.focused = true;
                    tx.focus("prompt", false);
                }
                self.status = status_msg;
                self.refresh();
            }
            Action::Cancel => {
                self.status = "已请求停止".into();
                self.refresh()
            }
            Action::Create => {
                let id = str_at(&data, "id").to_owned();
                if !same {
                    // The user left the draft while creation was in flight. Never
                    // select a different session or forward its draft on late replies.
                    self.refresh();
                    return true;
                }
                let transfer = self.new_project.is_some();
                if id.is_empty()
                    || (transfer
                        && (self.new_project.as_deref() != data["projectId"].as_str()
                            || data["agentInstanceId"] != self.new_agent
                            || str_at(&data, "teamId") != self.draft.team_id
                            || data["projectRunId"].is_string()
                            || self.drafts.contains_key(&id)
                            || sessions(&self.catalog).any(|s| s["id"] == id)))
                {
                    self.error = "新会话与所选配置不一致，草稿已保留。".into();
                    self.refresh();
                    return true;
                }
                if let Some(group) = self.catalog["projects"]
                    .as_array_mut()
                    .and_then(|ps| ps.iter_mut().find(|p| p["id"] == data["projectId"]))
                    && let Some(rows) = group["sessions"].as_array_mut()
                {
                    rows.retain(|s| s["id"] != id);
                    self.catalog_revision += 1;
                    rows.insert(0, data)
                }
                if !sessions(&self.catalog).any(|s| s["id"] == id) {
                    self.error = "项目列表已变化，草稿已保留。".into();
                    self.refresh();
                    return true;
                }
                if transfer {
                    self.draft.selection = Value::Null;
                    self.draft.options = Value::Null;
                    self.draft.team_id.clear();
                }
                let draft = transfer.then(|| std::mem::take(&mut self.draft));
                self.select(id);
                if let Some(draft) = draft {
                    self.draft = draft;
                    self.first_message = true;
                }
                self.refresh();
            }
            Action::ArenaCreate => {
                if !same {
                    self.refresh();
                    return true;
                }
                let created = items(&data["sessions"]);
                if created.is_empty() {
                    self.error = "创建多 Agent 对比会话失败。".into();
                    self.refresh();
                    return true;
                }
                let first_id = str_at(&created[0], "id").to_owned();
                let pid = str_at(&created[0], "projectId").to_owned();
                if let Some(group) = self.catalog["projects"]
                    .as_array_mut()
                    .and_then(|ps| ps.iter_mut().find(|p| p["id"] == pid))
                    && let Some(rows) = group["sessions"].as_array_mut()
                {
                    for s_item in created.iter().rev() {
                        let sid = str_at(s_item, "id");
                        rows.retain(|s| s["id"] != sid);
                        rows.insert(0, s_item.clone());
                    }
                    self.catalog_revision += 1;
                }
                let count = created.len();
                self.draft = Draft::default();
                self.select(first_id);
                self.request_worktree_stats();
                self.flash_toast(
                    format!("已并行启动 {count} 个隔离 Worktree 对比会话"),
                    "info",
                    tx,
                );
                self.refresh();
            }
            Action::WorktreeStats => {
                if let Some(map) = data["stats"].as_object() {
                    for (sid, val) in map {
                        self.worktree_stats.insert(sid.clone(), val.clone());
                    }
                }
            }
            Action::WorktreeMerge(is_arena) => {
                let merged_sid = str_at(&data["session"], "id").to_owned();
                if !merged_sid.is_empty() {
                    for group in self.catalog["projects"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                    {
                        if let Some(row) = group["sessions"]
                            .as_array_mut()
                            .and_then(|rows| rows.iter_mut().find(|v| v["id"] == merged_sid))
                        {
                            *row = data["session"].clone();
                            self.catalog_revision += 1;
                            break;
                        }
                    }
                }
                self.arena_compare_open = false;
                self.worktree_stats.clear();
                let branch = str_at(&data, "branch");
                let cleaned = data["cleanedCount"].as_u64().unwrap_or(0);
                let msg = if is_arena && cleaned > 0 {
                    format!("已采纳并合并到 {branch}，清理 {cleaned} 个对比 Worktree")
                } else {
                    format!("已合并到 {branch} 并清理 Worktree")
                };
                self.flash_toast(msg, "success", tx);
                self.refresh();
            }
            Action::WorktreeDiscard => {
                let sid = str_at(&data["session"], "id").to_owned();
                if !sid.is_empty() {
                    for group in self.catalog["projects"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                    {
                        if let Some(row) = group["sessions"]
                            .as_array_mut()
                            .and_then(|rows| rows.iter_mut().find(|v| v["id"] == sid))
                        {
                            *row = data["session"].clone();
                            self.catalog_revision += 1;
                            break;
                        }
                    }
                    self.worktree_stats.remove(&sid);
                }
                self.flash_toast("已丢弃并清理独立 Worktree", "info", tx);
                self.refresh();
            }
            Action::Handoff => {
                self.handoff.open = false;
                self.handoff.busy = false;
                let session_val = data["session"].clone();
                let new_id = str_at(&session_val, "id").to_owned();
                if new_id.is_empty() {
                    self.error = "创建接力会话失败。".into();
                    return true;
                }
                if let Some(group) = self.catalog["projects"]
                    .as_array_mut()
                    .and_then(|ps| ps.iter_mut().find(|p| p["id"] == session_val["projectId"]))
                    && let Some(rows) = group["sessions"].as_array_mut()
                {
                    rows.retain(|s| s["id"] != new_id);
                    rows.insert(0, session_val);
                    self.catalog_revision += 1;
                }
                let prompt = str_at(&data, "prompt").to_owned();
                let auto_sent = data["autoSent"] == true;
                let target_name = str_at(&data, "targetName").to_owned();
                self.select(new_id);
                if !auto_sent && !prompt.is_empty() {
                    self.draft.edit = TextEdit::new(&prompt);
                    self.draft.edit.focused = true;
                    tx.focus("prompt", false);
                }
                let msg = if auto_sent {
                    format!("已无缝接力给 {target_name} 并开始执行")
                } else {
                    format!("已创建 {target_name} 接力会话，上下文已填入输入框")
                };
                self.flash_toast(msg, "ok", tx);
                self.refresh();
            }
            Action::HandoffModels(_) => unreachable!(),
            Action::ScriptList => {
                self.runner.loaded_dir = str_at(&data, "dir").to_owned();
                self.runner.scripts = items(&data["scripts"]).to_vec();
            }
            Action::ScriptRun => {
                let ok = data["ok"] == true;
                let command = str_at(&data, "command").to_owned();
                let exit_code = data["exitCode"].as_i64().unwrap_or(-1);
                let duration_ms = data["durationMs"].as_u64().unwrap_or(0);
                let output = str_at(&data, "output").to_owned();
                let dir = str_at(&data, "dir").to_owned();
                self.runner.running_cmd = None;
                self.runner.result = Some(ui::runner::RunResult {
                    dir,
                    command: command.clone(),
                    ok,
                    exit_code,
                    duration_ms,
                    output,
                    expanded: !ok,
                });
                if ok {
                    self.flash_toast(format!("命令通过：{command}"), "ok", tx);
                } else {
                    self.flash_toast(
                        format!("命令失败（exit {exit_code}），可一键发给 Agent 修复"),
                        "warn",
                        tx,
                    );
                }
            }
            Action::Settings(_)
            | Action::SettingsRead(..)
            | Action::Panel(_)
            | Action::PanelAction(_)
            | Action::PanelRead(..) => unreachable!(),
            Action::ProjectAdd => {
                self.add_project = None;
                self.close_panel();
                self.refresh();
                self.start_task(str_at(&data, "id").into(), tx);
            }
            Action::Navigate => {}
        }
        true
    }
    fn attachments(&mut self, paths: &[PathBuf]) {
        for path in paths {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(path) = path.to_str() else { continue };
            if self.draft.files.iter().any(|f| f.path == path) {
                continue;
            }
            self.draft.files.push(PathAttachment {
                name: name.into(),
                path: path.into(),
                mime: "application/octet-stream".into(),
                mentions: vec![],
            });
        }
    }
    fn sending(&self) -> bool {
        self.requests
            .values()
            .any(|t| matches!(&t.action,Action::Send(id,_) if id==&self.session))
    }
    fn busy(&self) -> bool {
        self.timeline
            .as_ref()
            .and_then(Timeline::active_run)
            .is_some()
    }
    fn team(&self) -> bool {
        self.current().is_some_and(|s| {
            s["directAgent"] != true && (s["teamId"].is_string() || s["projectRunId"].is_string())
        })
    }
}
fn sessions(c: &Value) -> impl Iterator<Item = &Value> {
    items(&c["projects"])
        .iter()
        .flat_map(|p| items(&p["sessions"]))
}
fn session_provider_in_catalog<'a>(catalog: &'a Value, session_id: &str) -> &'a str {
    let Some(cur) = sessions(catalog).find(|s| s["id"] == session_id) else {
        return "";
    };
    let aid = str_at(cur, "agentInstanceId");
    if !aid.is_empty()
        && let Some(a) = items(&catalog["agents"]).iter().find(|a| a["id"] == aid)
    {
        let p = str_at(a, "providerId");
        if !p.is_empty() {
            return p;
        }
    }
    let tid = str_at(cur, "teamId");
    let mid = str_at(cur, "memberId");
    if !tid.is_empty()
        && !mid.is_empty()
        && let Some(member) = items(&catalog["teams"])
            .iter()
            .find(|t| t["id"] == tid)
            .and_then(|t| items(&t["members"]).iter().find(|m| m["id"] == mid))
    {
        let maid = str_at(member, "agentInstanceId");
        if let Some(a) = items(&catalog["agents"]).iter().find(|a| a["id"] == maid) {
            return str_at(a, "providerId");
        }
    }
    ""
}
impl TimelineHost for Desktop {
    fn knobs(&self) -> &Knobs {
        &self.knobs
    }
    fn clock(&self) -> f64 {
        self.clock
    }
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    }
    fn active_session_id(&self) -> Option<&str> {
        (!self.session.is_empty()).then_some(&self.session)
    }
    fn with_transcript<R>(&self, id: &str, f: impl FnOnce(&Transcript) -> R) -> Option<R> {
        self.timeline
            .as_ref()
            .filter(|t| t.talk.session == id)
            .map(|t| f(&t.talk))
    }
    fn is_session_live(&self, id: &str) -> bool {
        id == self.session && self.busy()
    }
    fn can_open_session(&self) -> bool {
        true
    }
    fn can_open_subagent(&self) -> bool {
        true
    }
    fn open_session(&mut self, id: &str, _: &mut Tx) {
        if sessions(&self.catalog).any(|s| s["id"] == id) {
            self.select(id.into())
        } else {
            self.navigate("session", "")
        }
    }
    fn open_subagent(&mut self, _: &str, id: &str, _: &str, _: &str, tx: &mut Tx) {
        self.open_session(id, tx)
    }
    fn open_link(&mut self, url: &str, _: &mut Tx) {
        self.command(Action::Navigate, "external", json!({"url":url}))
    }
    fn content_width(&self) -> f32 {
        ui::COLUMN
    }
    fn reduced_motion(&self) -> bool {
        self.reduce_motion
    }
    fn smooth_timeline(&self) -> bool {
        !self.reduce_motion
    }
    fn prompt_surface(
        &self,
        p: &session_view::palette::Pal,
        id: &str,
        bubble: rune::El,
    ) -> rune::El {
        motion::prompt(p, bubble, self.fx.entering(id))
    }
    fn commentary(&self, id: &str, last: bool) -> bool {
        self.timeline
            .as_ref()
            .map_or(!last, |t| t.commentary(id, last))
    }
    fn command_header(
        &self,
        p: &session_view::palette::Pal,
        count: usize,
        open: bool,
        live: bool,
    ) -> Option<rune::El> {
        Some(ui::command_header(p, count, open, live))
    }
    fn prompt_summary(&self, p: &session_view::palette::Pal, id: &str) -> Option<rune::El> {
        ui::summary(self, p, id)
    }
    fn user_status_version(&self, id: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::hash::DefaultHasher::new();
        self.fx.entering(id).hash(&mut hash);
        if let Some(turn) = self.timeline.as_ref().and_then(|t| t.prompt_turn(id)) {
            str_at(turn, "status").hash(&mut hash);
            turn["durationMs"].as_u64().hash(&mut hash);
            self.timeline
                .as_ref()
                .unwrap()
                .expanded(str_at(turn, "runId"))
                .hash(&mut hash);
        }
        hash.finish()
    }
    fn fold_user_messages(&self) -> bool {
        true
    }
    session_view::delegate_view_state!(view);
}
impl Desktop {
    fn send_draft(&mut self, tx: &mut Tx, queue: bool) {
        if !composer::ready(self)
            || self.sending()
            || self.team()
            || self.picker.is_some()
            || self.controls.open.is_some()
            || self.deleting.is_some()
            || self.add_project.is_some()
            || self.models.open
            || ui::models::saving(self)
            || self.first_message
        {
            return;
        }
        if self.draft.goal
            && (self.busy() || self.draft.edit.text.trim().is_empty() || ui::controls::plan(self))
        {
            return;
        }
        if let Some(project) = &self.new_project {
            if self.creating() {
                return;
            }
            if !items(&self.catalog["projects"])
                .iter()
                .any(|p| p["id"] == *project)
            {
                self.error = "请选择项目。".into();
                return;
            }
            if !items(&self.catalog["agents"])
                .iter()
                .any(|a| a["id"] == self.new_agent && a["enabled"] == true)
            {
                self.error = "请选择可用的 Harness。".into();
                return;
            }
            let title = self
                .draft
                .edit
                .text
                .trim()
                .chars()
                .take(48)
                .collect::<String>();
            let project = project.clone();
            if self.workspace_mode == WorkspaceMode::Arena {
                self.ensure_arena_agents();
                if self.arena_agents.len() < 2 {
                    self.error = "多 Agent 对比需要至少 2 个已启用的 Harness。".into();
                    return;
                }
                let images: Vec<_> = self
                    .draft
                    .images
                    .iter()
                    .map(|a| json!({"mime":a.mime,"bytes":STANDARD.encode(&a.bytes)}))
                    .collect();
                let paths: Vec<_> = self.draft.files.iter().map(|a| &a.path).collect();
                let mut input = json!({
                    "projectId": project,
                    "agentIds": self.arena_agents,
                    "text": self.draft.edit.text,
                    "title": title,
                    "paths": paths,
                    "images": images,
                });
                ui::references::attach(&self.draft, &mut input);
                self.references.close();
                self.error.clear();
                self.picker = None;
                self.status = format!(
                    "正在为 {} 个 Agent 创建独立 Worktree 并并行启动…",
                    self.arena_agents.len()
                );
                self.command(Action::ArenaCreate, "arena.create", input);
                return;
            }
            if !ui::controls::can_create(self) {
                return;
            }
            let use_worktree = self.workspace_mode == WorkspaceMode::Worktree;
            let input = json!({
                "projectId": project,
                "agentInstanceId": self.new_agent,
                "title": title,
                "selection": self.draft.selection,
                "teamId": self.draft.team_id,
                "options": ui::controls::options(self),
                "useWorktree": use_worktree,
            });
            self.error.clear();
            self.picker = None;
            if use_worktree {
                self.status = "正在创建独立 Git Worktree…".into();
            }
            self.command(Action::Create, "create", input);
            return;
        }
        if self.timeline.is_none() {
            return;
        }
        if self.draft.edit.text.trim() == "/compact"
            && !self.draft.goal
            && self.draft.images.is_empty()
            && self.draft.files.is_empty()
            && self.pending["compact"].is_string()
        {
            ui::usage::compact(self, true);
            return;
        }
        let Some(s) = self.current() else { return };
        if self.busy() && self.draft.selection.is_object() {
            self.error = "所选模型将在本轮结束后生效，消息已保留在草稿中。".into();
            return;
        }
        let images: Vec<_> = self
            .draft
            .images
            .iter()
            .map(|a| json!({"mime":a.mime,"bytes":STANDARD.encode(&a.bytes)}))
            .collect();
        let paths: Vec<_> = self.draft.files.iter().map(|a| &a.path).collect();
        let id = opencode_kit::client::message_id();
        let body = if self.draft.goal {
            format!("/goal {}", self.draft.edit.text)
        } else {
            self.draft.edit.text.clone()
        };
        let mut input = json!({"text":body,"messageId":id,
            "queue":self.busy(),"followUpMode":if queue{"queue"}else{"steer"},"selection":self.draft.selection,"paths":paths,"images":images,"projectId":s["projectId"]});
        if self.busy()
            && let Some(active_run) = self.timeline.as_ref().and_then(Timeline::active_run)
        {
            input["afterRunId"] = json!(active_run);
        }
        if !self.busy()
            && let Some((edit_id, _)) = &self.draft.editing_message
            && !edit_id.is_empty()
        {
            input["editMessageId"] = json!(edit_id);
        }
        ui::references::attach(&self.draft, &mut input);
        self.references.close();
        self.error.clear();
        self.command(
            Action::Send(
                self.session.clone(),
                self.busy()
                    && !queue
                    && input["workflowRef"].is_null()
                    && input["references"].is_null(),
            ),
            "send",
            input,
        );
        if !self.reduce_motion && self.sending() {
            self.fx.sent(id, self.clock.max(tx.clock()));
            tx.animated();
        }
        self.timeline_ui.set_pinned(true);
        tx.scroll_to_bottom(ui::session_timeline::SCROLL_KEY);
    }
    fn fork_from_event(&mut self, up_to_event_id: &str) {
        let Some(cur) = self.current().cloned() else {
            return;
        };
        let project_id = str_at(&cur, "projectId").to_owned();
        let agent_id = str_at(&cur, "agentInstanceId").to_owned();
        if project_id.is_empty() || agent_id.is_empty() {
            self.error = "当前会话缺少项目或 Harness 配置，无法分叉。".into();
            return;
        }
        let base_title = str_at(&cur, "title");
        let title = if base_title.is_empty() {
            "分叉会话".to_owned()
        } else {
            format!("分叉 · {base_title}")
        };
        let mut excerpt = String::new();
        if let Some(tl) = &self.timeline {
            for ev in tl.projected.iter().flatten() {
                if let timeline_model::EventData::Message { sender, text, .. } = &ev.data {
                    if !text.trim().is_empty() {
                        let role = match sender {
                            timeline_model::Sender::User => "User",
                            timeline_model::Sender::Agent => "Assistant",
                            timeline_model::Sender::System => "System",
                        };
                        excerpt.push_str(&format!("[{role}]\n{}\n\n", text.trim()));
                    }
                }
                if ev.id == up_to_event_id {
                    break;
                }
            }
        }
        let mut truncated = excerpt;
        if truncated.chars().count() > 10_000 {
            let tail: String = truncated
                .chars()
                .rev()
                .take(10_000)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            truncated = format!("...(已截断更早历史)...\n{tail}");
        }
        let seed = if truncated.trim().is_empty() {
            String::new()
        } else {
            format!(
                "请基于以下从原会话分叉出来的上下文继续工作：\n\n{}\n---\n新的指令：",
                truncated.trim()
            )
        };
        self.error.clear();
        self.command(
            Action::Fork(seed, "已从该轮分叉出新会话，上下文已填入输入框".into()),
            "session.fork",
            json!({
                "projectId": project_id,
                "agentInstanceId": agent_id,
                "sourceSessionId": self.session,
                "title": title,
            }),
        );
    }
}
impl ComposerHost for Desktop {
    fn composer_edit(&self) -> &TextEdit {
        &self.draft.edit
    }
    fn composer_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.draft.edit
    }
    fn composer_busy(&self) -> bool {
        self.busy()
    }
    fn composer_docked_actions(&self) -> bool {
        self.busy()
    }
    fn composer_toolbar_trailing(&self, p: &session_view::palette::Pal, _: &str) -> Vec<rune::El> {
        if !self.busy() {
            return vec![];
        }
        let mut out = vec![];
        if composer::ready(self) {
            let enabled = !self.draft.goal
                && self.draft.images.is_empty()
                && self.draft.files.is_empty()
                && !self.draft.selection.is_object();
            let button = ui::submit(self, p, false, enabled).mr(6.);
            out.push(if enabled {
                button.on_press(|s: &mut Desktop, tx: &mut Tx| s.composer_send(tx))
            } else {
                button
            });
        }
        out.push(
            ui::submit(self, p, true, true)
                .on_press(|s: &mut Desktop, tx: &mut Tx| s.composer_stop(tx)),
        );
        out
    }
    fn submit_face(
        &self,
        p: &session_view::palette::Pal,
        stop: bool,
        live: bool,
    ) -> Option<rune::El> {
        Some(ui::submit(self, p, stop, live))
    }
    fn composer_before_editor(&self, p: &session_view::palette::Pal) -> Option<rune::El> {
        let mut items_el = Vec::new();
        if let Some(b) = ui::usage::banner(self, p) {
            items_el.push(b);
        }
        if let Some(b) = ui::session_timeline::cards::editing_message_banner(self, p) {
            items_el.push(b);
        }
        if let Some(b) = ui::session_timeline::cards::queued_follow_up_bar(self, p) {
            items_el.push(b);
        }
        if items_el.is_empty() {
            None
        } else if items_el.len() == 1 {
            items_el.pop()
        } else {
            let mut stack = rune::col().w_full().gap(6.0);
            for child in items_el {
                stack = stack.child(child);
            }
            Some(stack)
        }
    }
    fn composer_toolbar_items(
        &self,
        p: &session_view::palette::Pal,
        _: &str,
        _: bool,
    ) -> Vec<rune::El> {
        ui::toolbar(self, p)
    }
    fn composer_set_hovered(&mut self, hovering: bool) {
        self.hover_composer = hovering;
    }
    fn composer_placeholder(&self) -> String {
        if self.draft.goal {
            "写下要达成的目标和验收条件".into()
        } else {
            "输入任务，或用 @ 引用 Skill、MCP 或工作流".into()
        }
    }
    fn composer_send(&mut self, tx: &mut Tx) {
        self.send_draft(tx, false)
    }
    fn composer_stop(&mut self, _: &mut Tx) {
        if let Some(run) = self.timeline.as_ref().and_then(Timeline::active_run) {
            self.command(Action::Cancel, "cancel", json!({"runId":run}))
        }
    }
    fn composer_attachments(&self) -> &[Attachment] {
        &self.draft.images
    }
    fn composer_remove_attachment(&mut self, id: &str) {
        self.draft
            .images
            .retain(|a| session_view::images::identity(a) != id)
    }
    fn composer_paste_attachment(&mut self, a: Attachment) -> bool {
        if a.bytes.len() > 32 * 1024 * 1024 {
            self.error = "粘贴的图片不能超过 32 MB".into();
            return false;
        }
        composer::attachments::push_unique(&mut self.draft.images, a);
        true
    }
    fn composer_paste_files(&mut self, paths: &[PathBuf]) -> bool {
        self.attachments(paths);
        true
    }
    fn composer_pick_attachment(&mut self, tx: &mut Tx) {
        let epoch = self.epoch;
        tx.open_files(
            Default::default(),
            move |s: &mut Desktop, result, tx: &mut Tx| {
                if s.epoch != epoch {
                    return;
                }
                match result {
                    Ok(Some(paths)) => s.attachments(&paths),
                    Err(e) => s.error = e.to_string(),
                    _ => {}
                }
                tx.instant()
            },
        )
    }
    fn composer_path_attachments(&self) -> &[PathAttachment] {
        &self.draft.files
    }
    fn composer_remove_path_attachment(&mut self, path: &str) {
        self.draft.files.retain(|a| a.path != path)
    }
    fn composer_on_change(&mut self, tx: &mut Tx) {
        if !ui::settings::snippets(self) {
            ui::references::update(self, tx);
        }
        tx.follow_edge();
    }
    fn composer_on_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ui::settings::snippet_key(self, ev) || ui::references::on_key(self, ev, tx) {
            return true;
        }
        if ev.key == Key::Escape && self.draft.editing_message.take().is_some() {
            self.draft.edit = TextEdit::new("");
            return true;
        }
        if ev.key == Key::Escape && self.picker.take().is_some() {
            return true;
        }
        if ev.key == Key::Enter
            && !ev.mods.shift
            && (ev.mods.ctrl || ev.mods.cmd)
            && !self.draft.edit.is_composing()
        {
            if !tx.key_repeat() {
                self.send_draft(tx, true);
            }
            return true;
        }
        if ev.key == Key::Up
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.alt
            && !ev.mods.shift
            && self.draft.edit.text.trim().is_empty()
            && !self.draft.edit.is_composing()
            && let Some(prev) = self.last_user_prompt()
        {
            self.draft.edit = TextEdit::new(&prev);
            self.draft.edit.focused = true;
            return true;
        }
        if self.busy() && composer::is_stop_shortcut_tx(ev, tx) {
            self.composer_stop(tx);
            return true;
        }
        false
    }
}
fn setup(s: &mut Desktop, wake: Waker) {
    opencode_i18n::set_locale(if s.settings.english() { "en" } else { "zh" });
    ui::settings::apply_fonts(&s.settings);
    opencode_code_view::register_syntax_waker(wake.clone());
    let cache = rune::ImageCache::new(wake.clone());
    ui::load_logos(s, &cache);
    s.settings.images = Some(cache);
    s.timeline_ui.setup(wake.clone());
    s.voice.setup(wake.clone());
    s.view.setup(wake.clone(), s.headless);
    if !s.headless {
        let Some(core) = s.core.take() else { return };
        s.browser.setup(&core.data, wake.clone());
        s.assistant.service = Some(assistant::Service::new(wake.clone(), core.clone()));
        s.workflows.lazy_service = Some((wake.clone(), core.clone()));
        s.link = Some(Scheduler::start(wake, core));
        if s.session.is_empty() && s.error.is_empty() {
            ui::new_task(s, &mut Tx::default());
            ui::settings::first_run(s);
        } else {
            s.select(s.session.clone());
        }
    }
}
fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    s.clock = now;
    let mut dirty = false;
    if let Some((_, _, expires)) = &s.toast {
        if now >= *expires {
            s.toast = None;
            dirty = true;
        } else {
            tx.wake_at(*expires + 0.05);
        }
    }
    for _ in 0..64 {
        let Some(value) = s.link.as_ref().and_then(|b| b.replies.try_recv().ok()) else {
            break;
        };
        dirty |= s.receive(value, tx);
    }
    if !s.headless && s.link.is_some() && s.session.is_empty() && !s.settings.visible() {
        if now >= s.refresh_at {
            s.refresh()
        }
        tx.wake_at(s.refresh_at);
    }
    if !s.headless {
        s.notifications.poll(now, tx, s.settings.notifications())
    }
    dirty |= ui::assistant::poll(s, now, tx);
    dirty |= ui::workflows::poll(s, now, tx);
    dirty |= ui::settings::poll_toasts(s, now, tx);
    dirty |= ui::settings::poll_harness(s, now, tx);
    dirty |= ui::settings::poll_login(s, now, tx);
    dirty |= ui::settings::poll_remote(s, now, tx);
    dirty |= ui::settings::poll_library(s, now, tx);
    dirty |= ui::settings::poll_logs(s, now, tx);
    ui::terminal::poll(s, now, tx);
    dirty |= s.panel.git.doc.poll_highlights();
    dirty |= s.timeline_ui.preview_code_doc.poll_highlights();
    dirty |= s.browser.poll(
        !s.settings.visible() && s.panel.page == "panel/browser" && s.dock.open && !s.dock.launcher,
    );
    dirty |= ui::browser::receive(s, tx);
    let active_run = s
        .timeline
        .as_ref()
        .and_then(Timeline::active_run)
        .map(str::to_owned);
    dirty |= s
        .timeline_ui
        .poll(s.busy(), active_run.as_deref(), now, tx);
    for ev in s.voice.drain() {
        dirty = true;
        match ev {
            voice::VoiceEvent::Ready(loc) => {
                s.status = format!("语音输入已就绪（{loc}），请直接说话…");
            }
            voice::VoiceEvent::Text(chunk) => {
                let cur = s.draft.edit.text.clone();
                let next = if cur.is_empty() || cur.ends_with([' ', '\n', '，', '。']) {
                    format!("{cur}{chunk}")
                } else {
                    format!("{cur} {chunk}")
                };
                s.draft.edit = TextEdit::new(&next);
                s.draft.edit.focused = true;
                s.status = format!("已识别语音：{chunk}");
            }
            voice::VoiceEvent::Error(err) => {
                s.error = err;
            }
            voice::VoiceEvent::Stopped => {
                if s.status.starts_with("语音输入") {
                    s.status.clear();
                }
            }
        }
    }
    dirty | s.usage.poll(now, tx) | s.fx.poll(now, tx) | session_view::poll(s, now, tx)
}
fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.tour > 0 {
        if ev.key == Key::Escape {
            ui::settings::finish_tour(s);
            return true;
        }
        return false;
    }
    if s.settings.visible() {
        return ui::settings::on_key(s, ev, tx);
    }
    if !s.searching && s.settings.is_embedded() && ui::settings::on_key(s, ev, tx) {
        return true;
    }
    if !s.searching && s.panel.page == "workflows" {
        return ui::workflows::on_key(s, ev, tx);
    }
    if !s.searching && s.panel.page == "assistant" {
        return ui::assistant::on_key(s, ev, tx);
    }
    if s.models.open {
        if ev.key == Key::Escape {
            ui::models::dismiss(s, tx);
            return true;
        }
        return false;
    }
    if s.deleting.is_some() {
        if ev.key == Key::Escape {
            ui::sidebar::cancel_delete(s, tx);
            return true;
        }
        return false;
    }
    if s.add_project.is_some() {
        if ev.key == Key::Escape {
            ui::add_project::dismiss(s, tx);
            return true;
        }
        return false;
    }
    if s.controls.open.is_some() {
        return ui::controls::on_key(s, ev, tx);
    }
    if ui::references::on_key(s, ev, tx) {
        return true;
    }
    if ev.key == Key::Escape && s.usage.open {
        s.usage.close();
        return true;
    }
    if ui::terminal::on_key(s, ev, tx) || ui::changes::on_key(s, ev, tx) {
        return true;
    }
    if ui::browser::handle_key(s, ev, tx) {
        return true;
    }
    if ui::dock::on_key(s, ev, tx) {
        return true;
    }
    if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd {
        match ev.key {
            Key::Left => {
                if s.navigate_history(-1) {
                    return true;
                }
            }
            Key::Right => {
                if s.navigate_history(1) {
                    return true;
                }
            }
            _ => {}
        }
    }
    if ev.mods.ctrl || ev.mods.cmd {
        match &ev.key {
            Key::Command('k') => {
                ui::search(s, tx);
                return true;
            }
            Key::Command('n') => {
                ui::new_task(s, tx);
                return true;
            }
            Key::Command('b') => {
                s.sidebar = !s.sidebar;
                s.narrow_sidebar = false;
                tx.animated();
                return true;
            }
            Key::Command('j') => {
                if s.current().is_some() {
                    if s.dock.open {
                        s.dock.open = false;
                        s.dock.max = false;
                    } else {
                        let tab = if ui::dock::is_tool(&s.panel.page) {
                            s.panel.page.clone()
                        } else {
                            "panel/source-control".into()
                        };
                        ui::dock::open(s, &tab);
                    }
                    tx.animated();
                    return true;
                }
            }
            Key::Command(',') => {
                ui::settings::open(s, "general");
                return true;
            }
            Key::Text(t) if t == "," => {
                ui::settings::open(s, "general");
                return true;
            }
            Key::Command('f') => {
                if !s.session.is_empty() && s.timeline.is_some() && !s.searching {
                    s.timeline_ui.open_search();
                    s.timeline_ui.recompute_search(s.timeline.as_ref());
                    tx.focus("timeline-find-input", true);
                    return true;
                }
            }
            _ => {}
        }
    }
    if s.timeline_ui.search_open && tx.focused() == Some("timeline-find-input") {
        if ev.key == Key::Enter {
            let delta = if ev.mods.shift { -1 } else { 1 };
            s.timeline_ui.jump_search(delta, tx);
            return true;
        }
    }
    if s.timeline_ui.lightbox.is_some() {
        match &ev.key {
            Key::Text(t) if t == "+" || t == "=" => {
                s.timeline_ui.lightbox_zoom(1.25);
                return true;
            }
            Key::Text(t) if t == "-" => {
                s.timeline_ui.lightbox_zoom(1.0 / 1.25);
                return true;
            }
            Key::Text(t) if t == "0" => {
                s.timeline_ui.lightbox_reset();
                return true;
            }
            _ => {}
        }
    }
    if ev.key == Key::Escape {
        if s.timeline_ui.search_open {
            s.timeline_ui.close_search();
            return true;
        }
        if s.timeline_ui.context_menu.is_some() {
            s.timeline_ui.close_context_menu();
            tx.animated();
            return true;
        }
        if s.timeline_ui.lightbox.is_some() {
            s.timeline_ui.close_lightbox();
            tx.animated();
            return true;
        }
        if s.dock.open && !s.dock.launcher && s.panel.page == "panel/preview" {
            ui::dock::close_tab(s, "panel/preview");
            tx.animated();
            return true;
        }
        if !s.panel.page.is_empty() && !s.searching && !ui::dock::is_tool(&s.panel.page) {
            s.close_panel();
            return true;
        }
        if s.searching {
            s.searching = false;
            s.search = TextEdit::new("");
            return true;
        }
        if s.view.diagram.is_open() {
            session_view::diagram::close(s, tx);
            return true;
        }
        if s.picker.take().is_some() {
            return true;
        }
    }
    false
}
fn init() -> Desktop {
    let headless =
        std::env::args().any(|arg| matches!(arg.as_str(), "--snap" | "--tree" | "--frames"));
    if headless {
        use std::io::BufRead;
        let initial = std::io::stdin()
            .lock()
            .lines()
            .next()
            .and_then(|line| serde_json::from_str(&line.ok()?).ok())
            .unwrap_or_default();
        return Desktop::from_initial(initial, true);
    }
    match core::Native::start().and_then(|core| Ok((native::catalog(&core)?, core))) {
        Ok((catalog, core)) => {
            let id = std::env::args().skip_while(|a| a != "--session").nth(1);
            let appearance = std::fs::read(core.data.join("rune-appearance.json"))
                .ok()
                .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
                .unwrap_or_default();
            let mut initial = json!({"sessionId":id,"appearance":appearance});
            initial["catalog"] = catalog;
            let mut s = Desktop::from_initial(initial, false);
            s.dock.inspector = true;
            if let Ok(bytes) = std::fs::read(core.data.join("rune-layout.json"))
                && let Ok(layout) = serde_json::from_slice::<Value>(&bytes)
            {
                s.dock.inspector = layout["inspectorOpen"].as_bool().unwrap_or(true);
                s.dock.width = layout["dockWidth"].as_f64().map(|v| v as f32);
                s.sidebar_width = layout["sidebarWidth"].as_f64().map(|v| v as f32);
            }
            s.settings.restore(&core.data);
            s.references.restore(&core.data);
            s.preferences_dir = Some(core.data.clone());
            s.core = Some(std::sync::Arc::new(core));
            s
        }
        Err(error) => Desktop::from_initial(json!({"error":error}), false),
    }
}
// Register the optional bundled CJK font only when selected in Appearance.
fn desktop_fonts() -> &'static [&'static [u8]] {
    rune_theme_opencode::FONTS
}
fn install_panic_log_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = std::env::var_os("NAUTILO_USER_DATA_DIR")
            .or_else(|| std::env::var_os("AGENTHUB_DATA_DIR"))
            .map(PathBuf::from)
        {
            let log_dir = dir.join("logs");
            let _ = std::fs::create_dir_all(&log_dir);
            let bt = std::backtrace::Backtrace::force_capture();
            let entry = format!(
                "=== UI PANIC ===\n{info}\n{bt}\n\n"
            );
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_dir.join("ui-panic.log"))
                .and_then(|mut f| std::io::Write::write_all(&mut f, entry.as_bytes()));
        }
        prev(info);
    }));
}

static RENDER_COMPAT_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn render_compat_active() -> bool {
    RENDER_COMPAT_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

fn is_vdi_env_vars(session_name: Option<&str>, client_name: Option<&str>) -> bool {
    if let Some(name) = session_name {
        let up = name.trim().to_ascii_uppercase();
        if !up.is_empty()
            && up != "CONSOLE"
            && (up.starts_with("RDP-")
                || up.starts_with("ICA-")
                || up.starts_with("PCOIP-")
                || up.starts_with("HDP-")
                || up.starts_with("VDESK-")
                || up.starts_with("VMW-")
                || up.starts_with("CITRIX"))
        {
            return true;
        }
    }
    if let Some(client) = client_name {
        let trimmed = client.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("Console") {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn detect_windows_remote_or_vdi() -> bool {
    const SM_REMOTESESSION: i32 = 0x1000;
    let remote_metric =
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(SM_REMOTESESSION) };
    if remote_metric != 0 {
        return true;
    }
    let session_name = std::env::var("SESSIONNAME").ok();
    let client_name = std::env::var("CLIENTNAME").ok();
    if is_vdi_env_vars(session_name.as_deref(), client_name.as_deref()) {
        return true;
    }
    for key in [
        "CITRIX_SESSION_ID",
        "VIEWCLIENT_MAC_ADDRESS",
        "VIEWCLIENT_IPADDR",
        "SANGFOR_VDI_CLIENT_IP",
        "WUYING_SESSION_ID",
    ] {
        if std::env::var_os(key).is_some_and(|v| !v.is_empty()) {
            return true;
        }
    }
    false
}

#[cfg(not(windows))]
fn detect_windows_remote_or_vdi() -> bool {
    false
}

fn resolve_render_compat(
    args: &[String],
    pref_mode: Option<&str>,
    has_explicit_env: bool,
    is_remote_or_vdi: bool,
) -> bool {
    if has_explicit_env {
        return false;
    }
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "--compat" | "--software" | "--cpu"))
    {
        return true;
    }
    if args.iter().any(|a| a == "--gpu") {
        return false;
    }
    match pref_mode.unwrap_or("auto") {
        "compat" => true,
        "gpu" => false,
        _ => is_remote_or_vdi,
    }
}

fn read_saved_render_mode() -> Option<String> {
    let dir = core::data_path().ok()?;
    let bytes = std::fs::read(dir.join("rune-preferences.json")).ok()?;
    let prefs = serde_json::from_slice::<Value>(&bytes).ok()?;
    prefs["renderMode"].as_str().map(str::to_owned)
}

fn main() {
    install_panic_log_hook();
    // Configure VDI / cloud-desktop / watermark-hook safe rendering before Rune initializes GPU.
    let cli_args: Vec<String> = std::env::args().collect();
    let explicit_env = std::env::var_os("RUNE_CPU_FIRST").is_some()
        || std::env::var_os("WGPU_DX12_PRESENTATION_SYSTEM").is_some();
    let saved_mode = read_saved_render_mode();
    let use_compat = resolve_render_compat(
        &cli_args,
        saved_mode.as_deref(),
        explicit_env,
        detect_windows_remote_or_vdi(),
    );
    let env_forces_cpu = std::env::var("RUNE_CPU_FIRST")
        .ok()
        .is_some_and(|v| v.eq_ignore_ascii_case("only"));
    RENDER_COMPAT_ACTIVE.store(
        use_compat || env_forces_cpu,
        std::sync::atomic::Ordering::Relaxed,
    );
    if use_compat {
        // SAFETY: Called once on the main thread at process startup before spawning any worker threads.
        unsafe {
            std::env::set_var("WGPU_DX12_PRESENTATION_SYSTEM", "hwnd");
        }
    }
    // On MinGW the linker can discard the pre-main registration constructor.
    rune::ensure_el_hooks();
    let spec = AppSpec {
        fonts: desktop_fonts(),
        families: ("Inter", "OpenMono"),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Nautilo · Rune", (1280., 820.), init, ui::view)
    };
    let mut app = App::new(spec)
        .on_close(|s, _| {
            s.notifications.clear();
            s.browser.close_window()
        })
        .titlebar(rune::Titlebar::new(30.))
        .chrome(rune::Chrome {
            full_size_content: true,
            traffic_lights: Some((14., 8.)),
            drag_regions: true,
        });
    if use_compat {
        app = app.cpu_first(rune::CpuFirst::Only);
    }
    app.run();
}
