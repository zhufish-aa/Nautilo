//! Native Rust + Rune 1:1 migration of Nautilo's legacy React/CSS session timeline.
//!
//! Covers:
//! - Timeline.tsx + ConversationTurnView.tsx + ToolStepGroup.tsx + ProcessDisclosure.tsx
//! - MarkdownContent.tsx (via `rune_kit::Markdown` + `rune::memo` + CJK/streaming fixes)
//! - All 18+ structured event & card renderers (`cards.rs`, `tools.rs`, `disclosure.rs`)
//! - Virtualized row list (`El::virtual_rows_key_with`) with stable row keys, zero idle redraws,
//!   and user-respecting follow-tail scroll pinning.

pub mod cards;
pub mod disclosure;
pub mod markdown;
pub mod preview;
pub mod tokens;
pub mod tools;

use crate::Desktop;
use crate::timeline::{Timeline, items, str_at};
use crate::timeline_model::{
    EventData, ProjectedEvent, Sender, TimelineEntry, TurnSummary, format_tool_cluster_summary,
};
use cards::{NavLocation, SubagentItemView};
use rune::{El, TextEdit, TextStyle, Tx, col, el, row, text};
use serde_json::{Map, Value};
use session_view::palette::Pal;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use tokens::{
    CONVERSATION_WIDTH, DetailTokens, ROW_MAX_WIDTH, ROW_PAD_X, ROW_PAD_Y,
};

pub const SCROLL_KEY: &str = "nautilo-timeline-scroll";
const COPY_FEEDBACK_SECS: f64 = 1.6;
const MAX_LOCAL_IMAGE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct LightboxState {
    pub path: String,
    pub name: String,
    pub zoom: f32,
}

#[derive(Default)]
pub(crate) struct State {
    disclosures: HashMap<String, bool>,
    turn_expanded: HashMap<String, bool>,
    copied: Option<(String, f64)>,
    approval_scopes: HashMap<String, String>,
    question_selected: HashMap<(String, String), Vec<String>>,
    question_edits: HashMap<(String, String), TextEdit>,
    pub pinned: bool,
    pub nav_hover: Option<usize>,
    bookmarks: HashSet<String>,
    pub lightbox: Option<LightboxState>,
    pub context_menu: Option<preview::ContextMenuState>,
    pub file_preview: Option<preview::FilePreviewState>,
    pub preview_code_doc: opencode_code_view::CodeDocState,
    pub search_open: bool,
    pub search_edit: TextEdit,
    pub search_cursor: usize,
    pub search_matches: Vec<(String, Option<String>)>,
    wake: Option<rune::Waker>,
    images: RefCell<Option<rune::ImageCache>>,
    loaded_images: RefCell<HashMap<String, Option<rune::Image>>>,
    last_tick_sec: u64,
    active_run_started_ms: Option<(String, i64)>,
    pub ui_version: u64,
}

impl State {
    pub fn initial() -> Self {
        Self {
            pinned: true,
            ..Default::default()
        }
    }

    pub fn setup(&mut self, wake: rune::Waker) {
        self.wake = Some(wake);
    }

    pub fn bump_version(&mut self) {
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn reset_for_session(&mut self) {
        self.disclosures.clear();
        self.turn_expanded.clear();
        self.copied = None;
        self.approval_scopes.clear();
        self.question_selected.clear();
        self.question_edits.clear();
        self.pinned = true;
        self.nav_hover = None;
        self.lightbox = None;
        self.context_menu = None;
        self.file_preview = None;
        self.preview_code_doc = opencode_code_view::CodeDocState::default();
        self.search_open = false;
        self.search_edit = TextEdit::new("");
        self.search_cursor = 0;
        self.search_matches.clear();
        self.active_run_started_ms = None;
        self.loaded_images.borrow_mut().clear();
        *self.images.borrow_mut() = None;
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn open_search(&mut self) {
        self.search_open = true;
        self.search_edit.focused = true;
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn close_search(&mut self) {
        self.search_open = false;
        self.search_matches.clear();
        self.search_cursor = 0;
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn search_active_key(&self) -> Option<&str> {
        if !self.search_open || self.search_matches.is_empty() {
            return None;
        }
        let idx = self.search_cursor % self.search_matches.len();
        Some(self.search_matches[idx].0.as_str())
    }

    pub fn recompute_search(&mut self, timeline: Option<&Timeline>) {
        self.search_matches.clear();
        let needle = self.search_edit.text.trim().to_lowercase();
        if needle.is_empty() {
            self.search_cursor = 0;
            self.ui_version = self.ui_version.wrapping_add(1);
            return;
        }
        let Some(t) = timeline else {
            self.search_cursor = 0;
            self.ui_version = self.ui_version.wrapping_add(1);
            return;
        };
        for entry in &t.entries {
            match entry {
                TimelineEntry::Block { block_idx, .. } => {
                    if let Some(ev) = t.projected.get(*block_idx).and_then(Option::as_ref)
                        && !is_hidden_event(ev)
                        && event_matches_query(ev, &needle)
                    {
                        self.search_matches.push((format!("blk-{}", ev.id), None));
                    }
                }
                TimelineEntry::TaskGroup { block_indices } => {
                    let hit = block_indices.iter().any(|&i| {
                        t.projected
                            .get(i)
                            .and_then(Option::as_ref)
                            .is_some_and(|ev| event_matches_query(ev, &needle))
                    });
                    if hit {
                        let first_id = block_indices
                            .first()
                            .and_then(|&i| t.projected.get(i))
                            .and_then(Option::as_ref)
                            .map(|e| e.id.as_str())
                            .unwrap_or("group");
                        self.search_matches.push((format!("tg-{first_id}"), None));
                    }
                }
                TimelineEntry::Process {
                    turn,
                    block_indices,
                    ..
                } => {
                    let hit = block_indices.iter().any(|&i| {
                        t.projected
                            .get(i)
                            .and_then(Option::as_ref)
                            .is_some_and(|ev| !is_hidden_event(ev) && event_matches_query(ev, &needle))
                    });
                    if hit {
                        let first_id = block_indices
                            .first()
                            .and_then(|&i| t.projected.get(i))
                            .and_then(Option::as_ref)
                            .map(|e| e.id.as_str())
                            .unwrap_or("p");
                        self.search_matches.push((
                            format!("proc-{}-{first_id}", turn.run_id),
                            Some(turn.run_id.clone()),
                        ));
                    }
                }
                TimelineEntry::Summary { .. } => {}
            }
        }
        if self.search_matches.is_empty() {
            self.search_cursor = 0;
        } else if self.search_cursor >= self.search_matches.len() {
            self.search_cursor = 0;
        }
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn jump_search(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.search_matches.len();
        if len == 0 {
            return;
        }
        let next = ((self.search_cursor as isize + delta).rem_euclid(len as isize)) as usize;
        self.search_cursor = next;
        let (rk, turn_id) = self.search_matches[next].clone();
        if let Some(run_id) = turn_id {
            self.turn_expanded.insert(run_id, true);
        }
        self.pinned = false;
        self.ui_version = self.ui_version.wrapping_add(1);
        tx.release_stick_bottom(SCROLL_KEY);
        tx.scroll_into_view_in(SCROLL_KEY, &rk);
    }

    pub fn active_run_fallback_start_ms(&self, active_run: Option<&str>) -> Option<i64> {
        let key = active_run.unwrap_or("__busy__");
        self.active_run_started_ms
            .as_ref()
            .filter(|(id, _)| id == key)
            .map(|(_, ms)| *ms)
    }

    pub fn poll(&mut self, busy: bool, active_run: Option<&str>, now: f64, tx: &mut Tx) -> bool {
        let mut dirty = false;
        if let Some((_, exp)) = self.copied {
            if now >= exp {
                self.copied = None;
                self.ui_version = self.ui_version.wrapping_add(1);
                dirty = true;
            } else {
                tx.wake_at(exp);
            }
        }
        if busy {
            let run_key = active_run.unwrap_or("__busy__");
            if self
                .active_run_started_ms
                .as_ref()
                .is_none_or(|(id, _)| id != run_key)
            {
                let wall_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                self.active_run_started_ms = Some((run_key.to_owned(), wall_ms));
            }
            let sec = now.floor().max(0.0) as u64;
            if sec != self.last_tick_sec {
                self.last_tick_sec = sec;
                self.ui_version = self.ui_version.wrapping_add(1);
                dirty = true;
            }
            tx.wake_at(now.floor() + 1.0);
        } else {
            self.active_run_started_ms = None;
        }
        dirty
    }

    pub fn is_open(&self, key: &str, default_open: bool) -> bool {
        self.disclosures.get(key).copied().unwrap_or(default_open)
    }

    pub fn disclosures_for_prefix(&self, prefix: &str) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = self
            .disclosures
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn toggle_disclosure(&mut self, key: &str, current_open: bool) {
        self.disclosures.insert(key.to_owned(), !current_open);
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn turn_is_open(&self, run_id: &str) -> bool {
        self.turn_expanded.get(run_id).copied().unwrap_or(false)
    }

    pub fn toggle_turn(&mut self, run_id: &str) {
        let next = !self.turn_is_open(run_id);
        self.turn_expanded.insert(run_id.to_owned(), next);
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn mark_copied(&mut self, tag: String, now: f64) {
        self.copied = Some((tag, now + COPY_FEEDBACK_SECS));
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn is_copied(&self, tag: &str) -> bool {
        self.copied.as_ref().is_some_and(|(t, _)| t == tag)
    }

    pub fn copied_tag_for_prefix(&self, prefix: &str) -> Option<&str> {
        let (tag, _) = self.copied.as_ref()?;
        if tag.starts_with(prefix) {
            Some(tag.as_str())
        } else {
            None
        }
    }

    pub fn approval_scope(&self, approval_id: &str, default_scope: &str) -> String {
        self.approval_scopes
            .get(approval_id)
            .cloned()
            .unwrap_or_else(|| default_scope.to_owned())
    }

    pub fn cycle_approval_scope(&mut self, approval_id: &str, scopes: &[String]) {
        if scopes.is_empty() {
            return;
        }
        let cur = self
            .approval_scopes
            .get(approval_id)
            .map(String::as_str)
            .unwrap_or(scopes[0].as_str());
        let idx = scopes.iter().position(|s| s == cur).unwrap_or(0);
        let next = scopes[(idx + 1) % scopes.len()].clone();
        self.approval_scopes.insert(approval_id.to_owned(), next);
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn question_selected(&self, interaction_id: &str, question_id: &str) -> Vec<String> {
        self.question_selected
            .get(&(interaction_id.to_owned(), question_id.to_owned()))
            .cloned()
            .unwrap_or_default()
    }

    pub fn toggle_question_option(
        &mut self,
        interaction_id: &str,
        question_id: &str,
        label: &str,
        multi: bool,
    ) {
        let key = (interaction_id.to_owned(), question_id.to_owned());
        let list = self.question_selected.entry(key.clone()).or_default();
        if multi {
            if let Some(pos) = list.iter().position(|v| v == label) {
                list.remove(pos);
            } else {
                list.push(label.to_owned());
            }
        } else {
            if list.len() == 1 && list[0] == label {
                list.clear();
            } else {
                list.clear();
                list.push(label.to_owned());
            }
            self.question_edits.remove(&key);
        }
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn clear_question_options(&mut self, interaction_id: &str, question_id: &str) {
        let key = (interaction_id.to_owned(), question_id.to_owned());
        if self.question_selected.remove(&key).is_some() {
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn question_edit(&self, interaction_id: &str, question_id: &str) -> Option<&TextEdit> {
        self.question_edits
            .get(&(interaction_id.to_owned(), question_id.to_owned()))
    }

    pub fn question_edit_mut(
        &mut self,
        interaction_id: &str,
        question_id: &str,
        initial: &str,
        secret: bool,
    ) -> &mut TextEdit {
        self.ui_version = self.ui_version.wrapping_add(1);
        let key = (interaction_id.to_owned(), question_id.to_owned());
        self.question_edits.entry(key).or_insert_with(|| {
            let mut e = TextEdit::new(initial);
            e.set_secure(secret);
            e
        })
    }

    pub fn can_submit_question(&self, interaction_id: &str, qids: &[String]) -> bool {
        if qids.is_empty() {
            return false;
        }
        qids.iter().all(|qid| {
            let key = (interaction_id.to_owned(), qid.clone());
            let has_sel = self
                .question_selected
                .get(&key)
                .is_some_and(|v| !v.is_empty());
            let has_txt = self
                .question_edits
                .get(&key)
                .is_some_and(|e| !e.text.trim().is_empty());
            has_sel || has_txt
        })
    }

    pub fn collect_question_answers(&self, interaction_id: &str, qids: &[String]) -> Value {
        let mut map = Map::new();
        for qid in qids {
            let key = (interaction_id.to_owned(), qid.clone());
            let mut vals = self
                .question_selected
                .get(&key)
                .cloned()
                .unwrap_or_default();
            if let Some(edit) = self.question_edits.get(&key) {
                let t = edit.text.trim();
                if !t.is_empty() {
                    vals.push(t.to_owned());
                }
            }
            map.insert(
                qid.clone(),
                Value::Array(vals.into_iter().map(Value::String).collect()),
            );
        }
        Value::Object(map)
    }

    pub fn set_pinned(&mut self, pinned: bool) {
        // Do NOT bump `ui_version`: flipping `pinned` only toggles the floating
        // back-to-bottom pill and must never invalidate `virtual_rows_version`,
        // otherwise `on_at_bottom_if` during a width reflow can cause a rebuild loop.
        self.pinned = pinned;
    }

    pub fn is_bookmarked(&self, id: &str) -> bool {
        self.bookmarks.contains(id)
    }

    pub fn toggle_bookmark(&mut self, id: &str) {
        if !self.bookmarks.remove(id) {
            self.bookmarks.insert(id.to_owned());
        }
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn open_lightbox(&mut self, path: String, name: String) {
        self.lightbox = Some(LightboxState {
            path,
            name,
            zoom: 1.0,
        });
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn close_lightbox(&mut self) {
        if self.lightbox.take().is_some() {
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn lightbox_zoom(&mut self, factor: f32) {
        if let Some(lb) = self.lightbox.as_mut() {
            lb.zoom = (lb.zoom * factor).clamp(0.25, 4.0);
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn lightbox_reset(&mut self) {
        if let Some(lb) = self.lightbox.as_mut() {
            lb.zoom = 1.0;
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn open_context_menu(&mut self, target: preview::ContextTarget, x: f32, y: f32) {
        self.context_menu = Some(preview::ContextMenuState { target, x, y });
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn close_context_menu(&mut self) {
        if self.context_menu.take().is_some() {
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn open_file_preview(&mut self, state: preview::FilePreviewState) {
        self.file_preview = Some(state);
        self.ui_version = self.ui_version.wrapping_add(1);
    }

    pub fn close_file_preview(&mut self) {
        self.preview_code_doc = opencode_code_view::CodeDocState::default();
        if self.file_preview.take().is_some() {
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn toggle_preview_source(&mut self) {
        if let Some(fp) = self.file_preview.as_mut() {
            fp.show_source = !fp.show_source;
            self.ui_version = self.ui_version.wrapping_add(1);
        }
    }

    pub fn cached_image(&self, path: &str) -> Option<rune::Image> {
        self.cached_image_sized(path, 512.0)
    }

    pub fn cached_image_sized(&self, path: &str, max_dim: f32) -> Option<rune::Image> {
        let cache_key = format!("{path}@{}", max_dim as u32);
        let mut cache = self.loaded_images.borrow_mut();
        if let Some(found) = cache.get(&cache_key) {
            return found.clone();
        }
        if cache.len() >= 8 {
            cache.clear();
            *self.images.borrow_mut() = None;
        }
        let mut ic_slot = self.images.borrow_mut();
        if ic_slot.is_none() {
            if let Some(w) = self.wake.as_ref() {
                *ic_slot = Some(rune::ImageCache::new(w.clone()));
            }
        }
        let img = ic_slot.as_ref().and_then(|ic| {
            let meta = std::fs::metadata(path).ok()?;
            if meta.len() == 0 || meta.len() > MAX_LOCAL_IMAGE_BYTES {
                return None;
            }
            let bytes = std::fs::read(path).ok()?;
            Some(ic.load_scaled(bytes, max_dim, 1.0))
        });
        cache.insert(cache_key, img.clone());
        img
    }
}

// ---------------------------------------------------------------------------
// Virtualized Row Spec
// ---------------------------------------------------------------------------

enum RowKind {
    DelegatedTask {
        description: String,
        parent_session_id: Option<String>,
    },
    Entry(usize), // index into Timeline::entries
    TurnFiles {
        run_id: String,
    },
    LiveIndicator,
    BottomSpacer,
}

struct RowSpec {
    key: String,
    kind: RowKind,
    compact: bool,
    est_height: f32,
}

fn build_row_specs(s: &Desktop, t: &Timeline, waiting_approval: bool) -> (Vec<RowSpec>, Vec<NavLocation>) {
    let mut rows = Vec::with_capacity(t.entries.len() + 4);
    let mut nav = Vec::new();
    let mut emitted_turn_files: HashSet<&str> = HashSet::new();
    let active_run = t.active_run();

    if let Some(cur) = s.current() {
        let desc = str_at(cur, "taskDescription");
        if !desc.trim().is_empty() {
            let parent = cur["parentSessionId"]
                .as_str()
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned);
            rows.push(RowSpec {
                key: "delegated-task".into(),
                kind: RowKind::DelegatedTask {
                    description: desc.to_owned(),
                    parent_session_id: parent,
                },
                compact: false,
                est_height: 112.0,
            });
        }
    }

    for (entry_idx, entry) in t.entries.iter().enumerate() {
        match entry {
            TimelineEntry::Block {
                block_idx,
                is_result,
            } => {
                let Some(ev) = t.projected.get(*block_idx).and_then(Option::as_ref) else {
                    continue;
                };
                if is_hidden_event(ev) {
                    continue;
                }
                let row_key = format!("blk-{}", ev.id);
                if let EventData::Message {
                    sender: Sender::User,
                    text: msg_text,
                    ..
                } = &ev.data
                {
                    let trimmed = msg_text.trim();
                    let title = if trimmed.is_empty() {
                        "用户消息".to_owned()
                    } else {
                        let first = trimmed.lines().next().unwrap_or(trimmed);
                        let chars: String = first.chars().take(60).collect();
                        if first.len() > chars.len() {
                            format!("{chars}…")
                        } else {
                            chars
                        }
                    };
                    nav.push(NavLocation {
                        id: ev.id.clone(),
                        row_key: row_key.clone(),
                        title,
                        timestamp: ev.timestamp.clone(),
                    });
                }
                let compact = !*is_result
                    && matches!(
                        ev.data,
                        EventData::Reasoning { .. }
                            | EventData::ToolActivity { .. }
                            | EventData::ToolUnconfirmed { .. }
                            | EventData::Command { .. }
                            | EventData::FileChange { .. }
                            | EventData::Activity { .. }
                    );
                rows.push(RowSpec {
                    key: row_key,
                    kind: RowKind::Entry(entry_idx),
                    compact,
                    est_height: estimate_event_height(ev),
                });
                if *is_result
                    && let Some(run_id) = ev.run_id.as_deref()
                    && active_run != Some(run_id)
                    && emitted_turn_files.insert(run_id)
                    && let Some(files) = t.turn_files.get(run_id)
                    && !files.is_empty()
                {
                    let est = if s.timeline_ui.is_open(&format!("turn-files:{run_id}"), false) {
                        44.0 + (files.len().min(12) as f32) * 32.0
                    } else {
                        42.0
                    };
                    rows.push(RowSpec {
                        key: format!("tfs-{run_id}"),
                        kind: RowKind::TurnFiles {
                            run_id: run_id.to_owned(),
                        },
                        compact: true,
                        est_height: est,
                    });
                }
            }
            TimelineEntry::TaskGroup { block_indices } => {
                let first_id = block_indices
                    .first()
                    .and_then(|&i| t.projected.get(i))
                    .and_then(Option::as_ref)
                    .map(|e| e.id.as_str())
                    .unwrap_or("group");
                rows.push(RowSpec {
                    key: format!("tg-{first_id}"),
                    kind: RowKind::Entry(entry_idx),
                    compact: false,
                    est_height: 76.0 + (block_indices.len().min(6) as f32) * 32.0,
                });
            }
            TimelineEntry::Summary { turn, .. } => {
                if turn.status == "running" {
                    continue;
                }
                rows.push(RowSpec {
                    key: format!("sum-{}", turn.run_id),
                    kind: RowKind::Entry(entry_idx),
                    compact: true,
                    est_height: 44.0,
                });
            }
            TimelineEntry::Process {
                turn,
                block_indices,
                live_tail,
            } => {
                let visible = *live_tail || s.timeline_ui.turn_is_open(&turn.run_id);
                if !visible || block_indices.is_empty() {
                    continue;
                }
                let first_id = block_indices
                    .first()
                    .and_then(|&i| t.projected.get(i))
                    .and_then(Option::as_ref)
                    .map(|e| e.id.as_str())
                    .unwrap_or("p");
                rows.push(RowSpec {
                    key: format!("proc-{}-{first_id}", turn.run_id),
                    kind: RowKind::Entry(entry_idx),
                    compact: true,
                    est_height: (block_indices.len().min(8) as f32) * 36.0 + 16.0,
                });
            }
        }
    }

    if s.busy() || waiting_approval {
        rows.push(RowSpec {
            key: "run-activity-indicator".into(),
            kind: RowKind::LiveIndicator,
            compact: true,
            est_height: 36.0,
        });
    }

    if !rows.is_empty() {
        rows.push(RowSpec {
            key: "timeline-bottom-spacer".into(),
            kind: RowKind::BottomSpacer,
            compact: true,
            est_height: 24.0,
        });
    }

    (rows, nav)
}

fn is_hidden_event(ev: &ProjectedEvent) -> bool {
    match &ev.data {
        EventData::NativePlan { .. } => true,
        EventData::Activity { phase, .. } => phase != "starting" && phase != "stopped",
        EventData::RunStatus { status, .. } => !matches!(
            status.as_str(),
            "stopped" | "cancelled" | "failed" | "compacted" | "context_compacted"
        ),
        _ => false,
    }
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    !haystack.is_empty() && haystack.to_lowercase().contains(needle_lower)
}

fn event_matches_query(ev: &ProjectedEvent, needle_lower: &str) -> bool {
    match &ev.data {
        EventData::Message {
            text,
            attachments,
            references,
            ..
        } => {
            contains_ci(text, needle_lower)
                || attachments.iter().any(|a| {
                    contains_ci(&a.name, needle_lower)
                        || a.path
                            .as_deref()
                            .is_some_and(|p| contains_ci(p, needle_lower))
                })
                || references.iter().any(|r| contains_ci(r, needle_lower))
        }
        EventData::Reasoning { text, .. } => contains_ci(text, needle_lower),
        EventData::ToolUnconfirmed {
            tool_name,
            input,
            output,
            ..
        } => {
            contains_ci(tool_name, needle_lower)
                || input.as_deref().is_some_and(|i| contains_ci(i, needle_lower))
                || output.as_deref().is_some_and(|o| contains_ci(o, needle_lower))
        }
        EventData::NativePlan { .. } => false,
        EventData::Command {
            command,
            cwd,
            output,
            ..
        } => {
            contains_ci(command, needle_lower)
                || cwd.as_deref().is_some_and(|c| contains_ci(c, needle_lower))
                || contains_ci(output, needle_lower)
        }
        EventData::ToolActivity {
            tool_name,
            input,
            output,
            file_diff,
            subagent,
            ..
        } => {
            contains_ci(tool_name, needle_lower)
                || input.as_deref().is_some_and(|s| contains_ci(s, needle_lower))
                || output.as_deref().is_some_and(|s| contains_ci(s, needle_lower))
                || file_diff.as_ref().is_some_and(|fd| {
                    fd.path.as_deref().is_some_and(|p| contains_ci(p, needle_lower))
                        || contains_ci(&fd.before, needle_lower)
                        || contains_ci(&fd.after, needle_lower)
                })
                || subagent
                    .as_ref()
                    .and_then(|sa| sa.task.as_deref())
                    .is_some_and(|t| contains_ci(t, needle_lower))
        }
        EventData::FileChange { files } => files.iter().any(|f| {
            contains_ci(&f.path, needle_lower)
                || f.diff
                    .as_deref()
                    .is_some_and(|d| contains_ci(d, needle_lower))
        }),
        EventData::Error { code, message, .. } => {
            contains_ci(code, needle_lower) || contains_ci(message, needle_lower)
        }
        EventData::Artifact {
            name,
            content,
            path,
            ..
        } => {
            contains_ci(name, needle_lower)
                || content
                    .as_deref()
                    .is_some_and(|s| contains_ci(s, needle_lower))
                || path
                    .as_deref()
                    .is_some_and(|p| contains_ci(p, needle_lower))
        }
        EventData::Approval {
            title, description, ..
        } => contains_ci(title, needle_lower) || contains_ci(description, needle_lower),
        EventData::Interaction { request, .. } => {
            contains_ci(&request.to_string(), needle_lower)
        }
        EventData::TaskUpdate {
            title,
            objective,
            member_name,
            ..
        } => {
            contains_ci(title, needle_lower)
                || objective
                    .as_deref()
                    .is_some_and(|o| contains_ci(o, needle_lower))
                || member_name
                    .as_deref()
                    .is_some_and(|m| contains_ci(m, needle_lower))
        }
        EventData::Handoff {
            from_name,
            to_name,
            summary,
            ..
        } => {
            contains_ci(from_name, needle_lower)
                || contains_ci(to_name, needle_lower)
                || contains_ci(summary, needle_lower)
        }
        EventData::Verification { command, log, .. } => {
            contains_ci(command, needle_lower) || contains_ci(log, needle_lower)
        }
        EventData::GitMerge {
            source_branch,
            target_branch,
            paths,
            ..
        } => {
            contains_ci(source_branch, needle_lower)
                || contains_ci(target_branch, needle_lower)
                || paths.iter().any(|p| contains_ci(p, needle_lower))
        }
        EventData::PlannerDecision { rationale, .. }
        | EventData::RecoveryDecision { rationale, .. } => contains_ci(rationale, needle_lower),
        EventData::ProviderUi { text, .. } => contains_ci(text, needle_lower),
        EventData::WorkflowPlan { plan, .. } => contains_ci(&plan.to_string(), needle_lower),
        EventData::Activity { detail, .. } => detail
            .as_deref()
            .is_some_and(|d| contains_ci(d, needle_lower)),
        EventData::RunStatus { status, reason } => {
            contains_ci(status, needle_lower)
                || reason
                    .as_deref()
                    .is_some_and(|r| contains_ci(r, needle_lower))
        }
        EventData::ApprovalResolved { decision } => contains_ci(decision, needle_lower),
        EventData::CheckpointReverted { .. } => false,
    }
}

fn render_search_bar(s: &Desktop, p: &Pal, t: &DetailTokens, zh: bool) -> El {
    let total = s.timeline_ui.search_matches.len();
    let cur = if total == 0 {
        0
    } else {
        (s.timeline_ui.search_cursor % total) + 1
    };
    let count_lbl = if s.timeline_ui.search_edit.text.trim().is_empty() {
        String::new()
    } else if total == 0 {
        if zh { "无匹配".into() } else { "0 / 0".into() }
    } else {
        format!("{cur} / {total}")
    };
    let bg = if t.dark {
        rune::Color::srgb(0x131722).alpha(0.96)
    } else {
        rune::Color::WHITE.alpha(0.98)
    };
    row()
        .key("timeline-find-bar")
        .pin(None, Some(10.0), Some(18.0), None)
        .h(38.0)
        .w(340.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(12.0)
        .border(1.0, t.border_strong)
        .fill(bg)
        .box_shadow(t.float_shadow())
        .child(rune::icon(&crate::ui::g::SEARCH, 14.0).color(t.ink_3))
        .child(
            opencode_ui::style::field(
                &s.timeline_ui.search_edit,
                TextStyle::new(13.0, 420.0).lh(18.0),
            )
            .key("timeline-find-input")
            .color(t.ink)
            .single_line()
            .spellcheck(false)
            .placeholder(
                if zh {
                    "在当前会话中搜索..."
                } else {
                    "Find in session..."
                },
                t.ink_3,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut Desktop| &mut s.timeline_ui.search_edit)
            .on_input_change(|s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.recompute_search(s.timeline.as_ref());
                if !s.timeline_ui.search_matches.is_empty() {
                    s.timeline_ui.jump_search(0, tx);
                }
            })
            .on_submit(|s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.jump_search(1, tx);
            }),
        )
        .child(
            text(count_lbl)
                .font(tokens::LABEL_11)
                .color(if total == 0 && !s.timeline_ui.search_edit.text.trim().is_empty() {
                    t.removed
                } else {
                    t.ink_3
                }),
        )
        .child(
            row()
                .role("button")
                .focusable(true)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .help(if zh { "上一条 (Shift+Enter)" } else { "Previous (Shift+Enter)" })
                .child(rune::icon(&crate::ui::g::CHEVRON_UP, 14.0).color(if total > 0 { t.ink_2 } else { t.ink_3 }))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.jump_search(-1, tx);
                }),
        )
        .child(
            row()
                .role("button")
                .focusable(true)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .help(if zh { "下一条 (Enter)" } else { "Next (Enter)" })
                .child(rune::icon(&crate::ui::g::CHEVRON_DOWN, 14.0).color(if total > 0 { t.ink_2 } else { t.ink_3 }))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.jump_search(1, tx);
                }),
        )
        .child(
            row()
                .role("button")
                .focusable(true)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .hover(t.hover)
                .help(if zh { "关闭 (Esc)" } else { "Close (Esc)" })
                .child(rune::icon(&crate::ui::g::X, 14.0).color(p.muted))
                .on_press(|s: &mut Desktop, _tx: &mut Tx| {
                    s.timeline_ui.close_search();
                }),
        )
}

fn estimate_event_height(ev: &ProjectedEvent) -> f32 {
    match &ev.data {
        EventData::Message { text, .. } => {
            let lines = text.lines().count().max(1).min(40);
            (lines as f32) * 24.0 + 36.0
        }
        EventData::Reasoning { .. } => 34.0,
        EventData::ToolActivity { .. }
        | EventData::ToolUnconfirmed { .. }
        | EventData::Command { .. }
        | EventData::FileChange { .. } => 34.0,
        EventData::Interaction { .. } | EventData::Approval { .. } => 140.0,
        EventData::WorkflowPlan { .. } => 180.0,
        EventData::Error { .. } => 96.0,
        _ => 48.0,
    }
}

// ---------------------------------------------------------------------------
// Entry & Event Rendering
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn render_entry(
    s: &Desktop,
    p: &Pal,
    t_tok: &DetailTokens,
    timeline: &Timeline,
    entry: &TimelineEntry,
    col_width: f32,
    reduced: bool,
    zh: bool,
) -> El {
    match entry {
        TimelineEntry::Block {
            block_idx,
            is_result,
        } => {
            let Some(ev) = timeline.projected.get(*block_idx).and_then(Option::as_ref) else {
                return el();
            };
            let is_last_block = *block_idx + 1 == timeline.projected.len();
            render_event(
                s,
                p,
                t_tok,
                ev,
                !*is_result && !is_user_event(ev),
                is_last_block && !s.busy(),
                col_width,
                reduced,
                zh,
            )
        }
        TimelineEntry::TaskGroup { block_indices } => {
            let list: Vec<SubagentItemView> = block_indices
                .iter()
                .filter_map(|&idx| timeline.projected.get(idx).and_then(Option::as_ref))
                .filter_map(|ev| task_update_to_subagent(ev, zh))
                .collect();
            let first_id = block_indices
                .first()
                .and_then(|&i| timeline.projected.get(i))
                .and_then(Option::as_ref)
                .map(|e| e.id.as_str())
                .unwrap_or("tasks");
            cards::subagent_group_card(s, p, t_tok, first_id, &list, zh)
        }
        TimelineEntry::Summary { turn, has_process } => disclosure::conversation_turn_summary(
            turn,
            *has_process,
            s.timeline_ui.turn_is_open(&turn.run_id),
            reduced,
            zh,
            t_tok,
        )
        .unwrap_or_else(el),
        TimelineEntry::Process {
            turn,
            block_indices,
            live_tail,
        } => render_turn_process(
            s,
            p,
            t_tok,
            timeline,
            turn,
            block_indices,
            *live_tail,
            col_width,
            reduced,
            zh,
        ),
    }
}

fn is_user_event(ev: &ProjectedEvent) -> bool {
    matches!(
        ev.data,
        EventData::Message {
            sender: Sender::User,
            ..
        }
    )
}

fn task_update_to_subagent(ev: &ProjectedEvent, zh: bool) -> Option<SubagentItemView> {
    let EventData::TaskUpdate {
        task_id,
        title,
        objective,
        member_name,
        session_id,
        status,
        dispatch_tool,
        dispatch_input,
        dispatch_output,
        ..
    } = &ev.data
    else {
        return None;
    };
    let (st_label, tone, running) = match status.as_str() {
        "running" | "in_progress" | "queued" | "pending" => {
            (if zh { "运行中" } else { "Running" }, "accent", true)
        }
        "completed" | "done" => (if zh { "已完成" } else { "Completed" }, "ok", false),
        "failed" | "error" => (if zh { "失败" } else { "Failed" }, "danger", false),
        "cancelled" | "stopped" => (if zh { "已停止" } else { "Stopped" }, "muted", false),
        _ => (status.as_str(), "muted", false),
    };
    let clean_title = title.trim();
    let objective_line = objective
        .as_deref()
        .and_then(|o| o.lines().find(|l| !l.trim().is_empty()))
        .map(str::trim)
        .filter(|s| !s.is_empty() && !crate::timeline_model::is_uuid_like(s))
        .map(|s| {
            let mut out: String = s.chars().take(56).collect();
            if s.chars().count() > 56 {
                out.push('…');
            }
            out
        });
    let display_title = if !clean_title.is_empty() && !crate::timeline_model::is_uuid_like(clean_title) {
        clean_title.to_owned()
    } else if let Some(obj) = objective_line {
        obj
    } else if let Some(name) = member_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        name.to_owned()
    } else if zh {
        "子 Agent 任务".to_owned()
    } else {
        "Subagent task".to_owned()
    };
    let meta = match member_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) if name != display_title => name.to_owned(),
        _ if crate::timeline_model::is_uuid_like(task_id) => {
            format!("#{}", &task_id[..8.min(task_id.len())])
        }
        _ => String::new(),
    };
    Some(SubagentItemView {
        id: format!("{}-{}", ev.id, task_id),
        title: display_title.clone(),
        status: st_label.to_owned(),
        tone,
        running,
        meta,
        snippet: objective
            .clone()
            .filter(|o| o.trim() != display_title && !o.trim().is_empty()),
        open_session_id: session_id.clone(),
        tool_name: dispatch_tool.clone(),
        input: dispatch_input.clone(),
        output: dispatch_output.clone(),
    })
}

fn is_native_subagent_event(ev: &ProjectedEvent) -> bool {
    matches!(
        &ev.data,
        EventData::ToolActivity {
            subagent: Some(_),
            ..
        }
    )
}

fn is_clusterable_tool_event(ev: &ProjectedEvent) -> bool {
    matches!(
        &ev.data,
        EventData::ToolActivity { subagent: None, .. }
            | EventData::Command { .. }
            | EventData::FileChange { .. }
    )
}

/// 1:1 implementation of Timeline.tsx `TurnProcess` + ToolStepGroup.tsx grouping rules.
#[allow(clippy::too_many_arguments)]
fn render_turn_process(
    s: &Desktop,
    p: &Pal,
    t_tok: &DetailTokens,
    timeline: &Timeline,
    turn: &TurnSummary,
    block_indices: &[usize],
    live_tail: bool,
    col_width: f32,
    reduced: bool,
    zh: bool,
) -> El {
    let events: Vec<&ProjectedEvent> = block_indices
        .iter()
        .filter_map(|&idx| timeline.projected.get(idx).and_then(Option::as_ref))
        .filter(|ev| !is_hidden_event(ev))
        .collect();
    if events.is_empty() {
        return el();
    }

    enum Segment<'a> {
        Subagents(Vec<&'a ProjectedEvent>),
        ToolCluster(Vec<&'a ProjectedEvent>),
        Single(&'a ProjectedEvent),
    }

    let mut segments: Vec<Segment<'_>> = Vec::new();
    let mut i = 0;
    while i < events.len() {
        let ev = events[i];
        if is_native_subagent_event(ev) {
            let mut batch = vec![ev];
            i += 1;
            while i < events.len() && is_native_subagent_event(events[i]) {
                batch.push(events[i]);
                i += 1;
            }
            segments.push(Segment::Subagents(batch));
        } else if is_clusterable_tool_event(ev) {
            let mut batch = vec![ev];
            i += 1;
            while i < events.len() && is_clusterable_tool_event(events[i]) {
                batch.push(events[i]);
                i += 1;
            }
            segments.push(Segment::ToolCluster(batch));
        } else {
            segments.push(Segment::Single(ev));
            i += 1;
        }
    }

    let seg_count = segments.len();
    let mut stack = col()
        .key(format!("turn-proc-{}", turn.run_id))
        .w_full()
        .min_w(0.0)
        .gap(2.0);

    for (seg_idx, seg) in segments.into_iter().enumerate() {
        let is_last_seg = seg_idx + 1 == seg_count;
        match seg {
            Segment::Subagents(batch) => {
                let key = batch
                    .first()
                    .map(|e| e.id.as_str())
                    .unwrap_or("subagents");
                let items_list: Vec<SubagentItemView> = batch
                    .iter()
                    .filter_map(|ev| {
                        let EventData::ToolActivity {
                            tool_name,
                            status,
                            input,
                            output,
                            subagent: Some(sub),
                            ..
                        } = &ev.data
                        else {
                            return None;
                        };
                        Some(cards::native_subagent_item(
                            ev,
                            sub,
                            tool_name,
                            input.as_deref(),
                            output.as_deref(),
                            *status,
                            zh,
                        ))
                    })
                    .collect();
                stack = stack.child(cards::subagent_group_card(s, p, t_tok, key, &items_list, zh));
            }
            Segment::ToolCluster(batch) => {
                let data_refs: Vec<&EventData> = batch.iter().map(|e| &e.data).collect();
                let summary = format_tool_cluster_summary(&data_refs, zh);
                if summary.standalone {
                    for ev in batch {
                        stack = stack.child(render_event(
                            s, p, t_tok, ev, true, false, col_width, reduced, zh,
                        ));
                    }
                } else {
                    let gkey = batch
                        .first()
                        .map(|e| format!("{}-{}", turn.run_id, e.id))
                        .unwrap_or_else(|| format!("{}-{seg_idx}", turn.run_id));
                    let default_open = live_tail && is_last_seg;
                    let open = s.timeline_ui.is_open(&format!("group:{gkey}"), default_open);
                    let children = if open {
                        batch
                            .iter()
                            .map(|ev| {
                                render_event(
                                    s, p, t_tok, ev, true, false, col_width, reduced, zh,
                                )
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    stack = stack.child(disclosure::tool_step_group(
                        &gkey, &summary, open, reduced, zh, t_tok, children,
                    ));
                }
            }
            Segment::Single(ev) => {
                stack = stack.child(render_event(
                    s, p, t_tok, ev, true, false, col_width, reduced, zh,
                ));
            }
        }
    }

    stack
}

#[allow(clippy::too_many_arguments)]
fn render_event(
    s: &Desktop,
    p: &Pal,
    t_tok: &DetailTokens,
    ev: &ProjectedEvent,
    commentary: bool,
    can_continue_error: bool,
    col_width: f32,
    _reduced: bool,
    zh: bool,
) -> El {
    match &ev.data {
        EventData::Message {
            sender,
            follow_up,
            text: msg_text,
            streaming,
            edited_at,
            attachments,
            references,
            ..
        } => cards::message_card(
            s,
            p,
            t_tok,
            ev,
            *sender,
            follow_up.as_deref(),
            msg_text,
            *streaming,
            edited_at.as_deref(),
            attachments,
            references,
            commentary && *sender == Sender::Agent,
            col_width,
            zh,
        ),
        EventData::ToolUnconfirmed {
            tool_name,
            state,
            input,
            output,
        } => cards::tool_unconfirmed_card(
            s,
            t_tok,
            &ev.id,
            tool_name,
            state,
            input.as_deref(),
            output.as_deref(),
            zh,
        ),
        EventData::NativePlan { .. } => el(),
        EventData::Reasoning { text, streaming } => {
            cards::reasoning_card(s, p, t_tok, ev, text, *streaming, col_width, zh)
        }
        EventData::ToolActivity {
            tool_name,
            status,
            input,
            output,
            file_diff,
            code_execution,
            subagent,
        } => {
            if let Some(sub) = subagent {
                let item = cards::native_subagent_item(
                    ev,
                    sub,
                    tool_name,
                    input.as_deref(),
                    output.as_deref(),
                    *status,
                    zh,
                );
                return cards::subagent_group_card(s, p, t_tok, &ev.id, &[item], zh);
            }
            tools::tool_activity_card(
                s,
                p,
                t_tok,
                &ev.id,
                tool_name,
                *status,
                input.as_deref(),
                output.as_deref(),
                file_diff.as_ref(),
                code_execution.as_ref(),
                zh,
            )
        }
        EventData::Command {
            command,
            cwd,
            status,
            exit_code,
            output,
            attempts,
        } => tools::command_card(
            s,
            p,
            t_tok,
            &ev.id,
            command,
            cwd.as_deref(),
            *status,
            *exit_code,
            output,
            *attempts,
            zh,
        ),
        EventData::FileChange { files } => {
            tools::file_change_card(s, p, t_tok, &ev.id, files, zh)
        }
        EventData::Interaction { request, status } => {
            cards::interaction_card(s, p, t_tok, &ev.id, request, status, col_width, zh)
                .unwrap_or_else(el)
        }
        EventData::Approval {
            approval_id,
            title,
            description,
            kind,
            status,
            decision_scope,
            available_scopes,
            run_scope,
        } => cards::managed_approval_card(
            s,
            t_tok,
            &ev.id,
            approval_id,
            title,
            description,
            kind,
            status,
            decision_scope.as_deref(),
            available_scopes,
            run_scope,
            zh,
        ),
        EventData::WorkflowPlan { plan, status } => {
            cards::workflow_plan_card(s, t_tok, &ev.id, plan, status.as_deref(), zh)
        }
        EventData::TaskUpdate { .. } => {
            if let Some(item) = task_update_to_subagent(ev, zh) {
                cards::subagent_group_card(s, p, t_tok, &ev.id, &[item], zh)
            } else {
                el()
            }
        }
        EventData::Artifact {
            artifact_type,
            name,
            path,
            content,
            ..
        } => cards::artifact_card(
            s,
            t_tok,
            &ev.id,
            artifact_type,
            name,
            path.as_deref(),
            content.as_deref(),
            zh,
        ),
        EventData::Verification {
            command,
            status,
            duration_ms,
            log,
        } => cards::verification_card(
            s,
            p,
            t_tok,
            &ev.id,
            command,
            status,
            *duration_ms,
            log,
            zh,
        ),
        EventData::GitMerge {
            status,
            source_branch,
            target_branch,
            commit,
            paths,
        } => cards::git_merge_card(
            t_tok,
            &ev.id,
            status,
            source_branch,
            target_branch,
            commit.as_deref(),
            paths,
            zh,
        ),
        EventData::PlannerDecision { mode, rationale } => {
            let badge = if zh {
                format!("规划决策 · {mode}")
            } else {
                format!("Plan · {mode}")
            };
            cards::decision_card(t_tok, &ev.id, &badge, t_tok.accent_blue, rationale)
        }
        EventData::RecoveryDecision { action, rationale } => {
            let badge = if zh {
                format!("恢复策略 · {action}")
            } else {
                format!("Recovery · {action}")
            };
            cards::decision_card(t_tok, &ev.id, &badge, t_tok.accent_amber, rationale)
        }
        EventData::ProviderUi { method, text, url } => {
            cards::provider_ui_card(s, t_tok, &ev.id, method, text, url.as_deref(), zh)
                .unwrap_or_else(el)
        }
        EventData::Activity { phase, detail } => {
            cards::activity_line(s, t_tok, ev, phase, detail.as_deref(), zh).unwrap_or_else(el)
        }
        EventData::Error {
            code,
            message,
            retryable,
            ..
        } => cards::session_error_card(
            s,
            p,
            t_tok,
            ev,
            code,
            message,
            *retryable,
            can_continue_error,
            zh,
        ),
        EventData::RunStatus { status, reason } => {
            let label = match (status.as_str(), zh) {
                ("compacted" | "context_compacted", true) => "上下文已压缩",
                ("compacted" | "context_compacted", false) => "Context compacted",
                ("stopped" | "cancelled", true) => "运行已停止",
                ("stopped" | "cancelled", false) => "Run stopped",
                ("failed", true) => "运行失败",
                ("failed", false) => "Run failed",
                _ => return el(),
            };
            let msg = match reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                Some(r) => format!("— {label}：{r} —"),
                None => format!("— {label} —"),
            };
            cards::centered_log_line(t_tok, &format!("rs-{}", ev.id), msg)
        }
        EventData::ApprovalResolved { decision } => {
            let msg = match (decision.as_str(), zh) {
                ("approved", true) => "— 已批准操作 —",
                ("approved", false) => "— Action approved —",
                (_, true) => "— 已拒绝操作 —",
                (_, false) => "— Action rejected —",
            };
            cards::centered_log_line(t_tok, &format!("ar-{}", ev.id), msg.to_owned())
        }
        EventData::CheckpointReverted {
            restored_count,
            removed_count,
            warning,
        } => {
            let msg = if zh {
                if *warning {
                    format!(
                        "— 已回退检查点（恢复 {restored_count} 个文件，删除 {removed_count} 个文件，含警告）—"
                    )
                } else {
                    format!(
                        "— 已回退检查点（恢复 {restored_count} 个文件，删除 {removed_count} 个文件）—"
                    )
                }
            } else {
                format!(
                    "— Checkpoint reverted ({restored_count} restored, {removed_count} removed) —"
                )
            };
            cards::centered_log_line(t_tok, &format!("cr-{}", ev.id), msg)
        }
        EventData::Handoff {
            from_name,
            to_name,
            summary,
            session_id,
        } => {
            let msg = if summary.trim().is_empty() {
                if zh {
                    format!("— {from_name} → {to_name} 已移交 —")
                } else {
                    format!("— Handed off from {from_name} to {to_name} —")
                }
            } else {
                format!("— {from_name} → {to_name}：{summary} —")
            };
            let line = cards::centered_log_line(t_tok, &format!("ho-{}", ev.id), msg);
            if let Some(sid) = session_id.clone() {
                line.role("button")
                    .focusable(true)
                    .hover(t_tok.hover)
                    .radius(6.0)
                    .on_press(move |s: &mut Desktop, _: &mut Tx| s.select(sid.clone()))
            } else {
                line
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Main Viewport View & Overlays
// ---------------------------------------------------------------------------

pub fn view(s: &Desktop, p: &Pal, small: bool, chat_width: f32) -> El {
    let Some(t) = s.timeline.as_ref() else {
        return el();
    };
    let zh = !s.settings.english();
    let reduced = s.reduce_motion;
    let t_tok = DetailTokens::from_pal(p);
    let waiting_approval = !items(&s.pending["approvals"]).is_empty();
    let waiting_question = !items(&s.pending["questions"]).is_empty();

    let effective_chat_w = chat_width.max(260.0);

    let (rows, nav_locations) = build_row_specs(s, t, waiting_approval);
    let col_width = (effective_chat_w - ROW_PAD_X * 2.0).clamp(240.0, CONVERSATION_WIDTH);

    if rows.is_empty() && !waiting_approval && !waiting_question && !s.busy() {
        return row()
            .key(format!("timeline-empty-{}", s.session))
            .grow(1.0)
            .w_full()
            .pt(64.0)
            .child(el().grow(1.0))
            .child(
                text(if zh {
                    "我们要做什么？"
                } else {
                    "What are we building?"
                })
                .font(TextStyle::new(20.0, 500.0).lh(28.0))
                .color(p.text),
            )
            .child(el().grow(1.0));
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let mut ver_hasher = std::hash::DefaultHasher::new();
    s.session.hash(&mut ver_hasher);
    t.structural_version.hash(&mut ver_hasher);
    t.content_version.hash(&mut ver_hasher);
    s.timeline_ui.ui_version.hash(&mut ver_hasher);
    p.dark.hash(&mut ver_hasher);
    ((col_width / 8.0).round() as i32).hash(&mut ver_hasher);
    s.busy().hash(&mut ver_hasher);
    waiting_approval.hash(&mut ver_hasher);
    zh.hash(&mut ver_hasher);
    s.settings.font_family().hash(&mut ver_hasher);
    s.settings.mono_font_family().hash(&mut ver_hasher);
    let row_version = ver_hasher.finish();

    let rows_rc = Rc::new(rows);
    let rows_key = Rc::clone(&rows_rc);
    let rows_build = Rc::clone(&rows_rc);
    let rows_est = Rc::clone(&rows_rc);
    let pal_copy = *p;
    let tok_copy = t_tok;
    let n = rows_rc.len();

    let stack = col()
        .key(format!("nautilo-stack-{}", s.session))
        .w_full()
        .pt(12.0)
        .pb(18.0)
        .whole_rows()
        .growth(rune::GrowthSpec {
            spring: rune::Spring::NONE,
            edge: rune::edge::NO_MASK,
        })
        .instant_changes()
        .on_selection_change(|s: &mut Desktop, change: &rune::SelectionChange, tx: &mut Tx| {
            if !change.dragging()
                && change
                    .selection()
                    .is_some_and(|sel| !sel.text().is_empty())
            {
                s.timeline_ui.set_pinned(false);
                tx.release_stick_bottom(SCROLL_KEY);
            }
        })
        .virtual_rows_key_with(
            n,
            72.0,
            move |_: &Desktop, i, emit| {
                emit(rows_key.get(i).map_or("", |r| r.key.as_str()));
            },
            move |s: &Desktop, i| {
                let Some(spec) = rows_build.get(i) else {
                    return el();
                };
                let inner = match &spec.kind {
                    RowKind::DelegatedTask {
                        description,
                        parent_session_id,
                    } => cards::delegated_task_card(
                        s,
                        &tok_copy,
                        description,
                        parent_session_id.as_deref(),
                        zh,
                    ),
                    RowKind::Entry(entry_idx) => {
                        let Some(tl) = s.timeline.as_ref() else {
                            return el();
                        };
                        let Some(entry) = tl.entries.get(*entry_idx) else {
                            return el();
                        };
                        render_entry(
                            s,
                            &pal_copy,
                            &tok_copy,
                            tl,
                            entry,
                            col_width,
                            reduced,
                            zh,
                        )
                    }
                    RowKind::TurnFiles { run_id } => {
                        let Some(files) = s.timeline.as_ref().and_then(|t| t.turn_files.get(run_id))
                        else {
                            return el();
                        };
                        cards::turn_files_summary_card(s, &tok_copy, run_id, files, zh)
                    }
                    RowKind::LiveIndicator => {
                        let Some(tl) = s.timeline.as_ref() else {
                            return el();
                        };
                        disclosure::run_activity_indicator(
                            s.busy(),
                            waiting_approval,
                            &tl.projected,
                            tl.active_run(),
                            s.timeline_ui.active_run_fallback_start_ms(tl.active_run()),
                            now_ms,
                            reduced,
                            zh,
                            &tok_copy,
                        )
                        .unwrap_or_else(el)
                    }
                    RowKind::BottomSpacer => el().w_full().h(20.0),
                };

                let pad_y = if spec.compact { 2.0 } else { ROW_PAD_Y };
                let is_search_hit = s.timeline_ui.search_active_key() == Some(spec.key.as_str());
                let mut inner_col = col()
                    .w_full()
                    .max_w(ROW_MAX_WIDTH)
                    .px(ROW_PAD_X)
                    .py(pad_y)
                    .min_w(0.0);
                if is_search_hit {
                    inner_col = inner_col
                        .radius(12.0)
                        .border(1.5, tok_copy.accent_blue.alpha(0.65))
                        .fill(tok_copy.accent_blue.alpha(if tok_copy.dark { 0.12 } else { 0.07 }));
                }
                row()
                    .key(spec.key.clone())
                    .w_full()
                    .child(el().grow(1.0))
                    .child(inner_col.child(inner))
                    .child(el().grow(1.0))
            },
        )
        .virtual_rows_version(row_version)
        .virtual_overscan(0.5, 0.25)
        .virtual_row_estimates(move |_: &Desktop, i| rows_est.get(i).map(|r| r.est_height));

    let viewport = col()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .w_full()
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .on_at_bottom_if(|s: &mut Desktop, at_bottom| {
            if s.timeline_ui.pinned != at_bottom {
                s.timeline_ui.set_pinned(at_bottom);
                true
            } else {
                false
            }
        });

    let scroller = opencode_ui::scroller::scroller(SCROLL_KEY)
        .stick_bottom()
        .bar(opencode_ui::scroller::Bar::ScrollView)
        .build::<Desktop>(p, viewport, stack);

    let mut region = col()
        .key(format!("nautilo-timeline-region-{}", s.session))
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .w_full()
        .child(scroller);

    if s.timeline_ui.search_open {
        region = region.child(render_search_bar(s, p, &t_tok, zh));
    }

    if !small
        && effective_chat_w >= 760.0
        && let Some(nav_el) = cards::conversation_navigator(s, &t_tok, &nav_locations, zh)
    {
        region = region.child(nav_el);
    }

    if s.dock.goals && !t.todo_items.is_empty() {
        region = region.child(
            col()
                .key("todo-goal-anchor")
                .pin(None, Some(12.0), Some(18.0), None)
                .child(cards::todo_goal_card(s, p, &t_tok, &t.todo_items, zh)),
        );
    }

    if !s.timeline_ui.pinned && n > 0 {
        region = region.child(
            row()
                .key("back-to-bottom-anchor")
                .pin(Some(0.0), None, Some(0.0), Some(14.0))
                .center()
                .child(cards::back_to_bottom_pill(&t_tok, zh)),
        );
    }

    region
}

pub fn overlays(s: &Desktop, p: &Pal, win: (f32, f32)) -> Vec<El> {
    let t_tok = DetailTokens::from_pal(p);
    let zh = !s.settings.english();
    let mut out = Vec::new();
    if let Some(lb) = cards::image_lightbox_overlay(s, &t_tok, win, zh) {
        out.push(lb);
    }
    if let Some(ctx) = preview::context_menu_overlay(s, &t_tok, win, zh) {
        out.push(ctx);
    }
    out
}
