//! Native ChangeReview and SourceControlDrawer.
use super::*;
use opencode_code_view::{DiffDocState, DiffViewer, ExpandMode};
use rune_kit::diff::{DiffMode, FileDiff, parse};
use std::collections::BTreeSet;
use workspace::{bar, button, empty, line, scroll};
#[derive(Default)]
pub(crate) struct State {
    pub doc: DiffDocState,
    history: bool,
    split: bool,
    wrap: bool,
    collapsed: bool,
    hide_files: bool,
    branch: bool,
    tool_drawer: &'static str, // "" | "stash" | "rebase" | "pr"
    show_hunks: bool,
    show_review_box: bool,
    remote: usize,
    branch_name: Option<TextEdit>,
    stash_msg: Option<TextEdit>,
    rebase_target: Option<TextEdit>,
    pr_title: Option<TextEdit>,
    pr_body: Option<TextEdit>,
    pr_base: Option<TextEdit>,
    pr_draft: bool,
    review_line: Option<TextEdit>,
    review_comment: Option<TextEdit>,
    review_queue: Vec<(String, String, String)>,
    stashes: Value,
    pr_info: Value,
    query: Option<TextEdit>,
    history_query: Option<TextEdit>,
    filter: usize,
    view_mode: usize,
    path: String,
    source: String,
    armed: String,
    notice: String,
    file: Value,
    draft: Option<TextEdit>,
    reviewed: BTreeSet<String>,
    log: Value,
    root: String,
}
fn changes(s: &Desktop) -> &[Value] {
    items(&s.panel.data["changes"])
}
fn path(v: &Value) -> &str {
    str_at(v, "path")
}
fn can_check(v: &Value) -> bool {
    v["conflict"] != true && v["directory"] != true && v["submodule"] != true
}
fn staged(v: &Value) -> bool {
    !matches!(str_at(v, "indexStatus"), "" | "." | "?" | " ")
}
fn unstaged(v: &Value) -> bool {
    v["untracked"] == true || !matches!(str_at(v, "worktreeStatus"), "" | "." | " ")
}
fn source(v: &Value) -> &'static str {
    if unstaged(v) { "worktree" } else { "index" }
}
fn diff(v: &Value) -> Vec<FileDiff> {
    if v["binary"] == true {
        return vec![];
    }
    if let (Some(a), Some(b)) = (v["before"].as_str(), v["after"].as_str()) {
        return vec![FileDiff::from_texts(path(v), a, b)];
    }
    let patch = v["patch"].as_str().or(v["diff"].as_str()).unwrap_or("");
    if patch.trim_start().starts_with("@@") {
        return parse(&format!("--- a/{0}\n+++ b/{0}\n{patch}", path(v)));
    }
    parse(patch)
}
fn set_docs(s: &mut Desktop, files: Vec<FileDiff>) {
    let g = &mut s.panel.git;
    g.doc.set_files(files);
    g.doc.set_mode(if g.split {
        DiffMode::Split
    } else {
        DiffMode::Unified
    });
    g.doc.set_wrap(g.wrap);
    g.doc.set_expand_mode(if g.collapsed {
        ExpandMode::Collapse
    } else {
        ExpandMode::Expand
    });
}
fn show(s: &mut Desktop, name: &str, source: &str) {
    let review = s.panel.page == "panel/artifacts";
    let g = &mut s.panel.git;
    if g.draft.is_some() {
        s.panel.error = "请先保存或取消当前编辑".into();
        return;
    }
    g.armed.clear();
    g.path = name.into();
    g.source = source.into();
    s.panel.preview = Value::Null;
    if review {
        let data = items(&s.panel.data["files"])
            .iter()
            .find(|f| path(f) == name)
            .cloned()
            .unwrap_or_default();
        s.panel.preview = data;
        preview(s)
    } else if !name.is_empty() {
        let hash = if g.history {
            str_at(&s.panel.commit, "hash")
        } else {
            ""
        };
        s.panel_action(json!({"action":"gitPreview","id":hash,"path":name,"source":source}))
    }
}
pub(crate) fn preview(s: &mut Desktop) {
    if s.panel.git.path != path(&s.panel.preview) {
        return;
    }
    set_docs(s, diff(&s.panel.preview));
}
pub(crate) fn commit_files(s: &mut Desktop) {
    let first = items(&s.panel.commit["files"])
        .first()
        .map(|v| path(v).to_owned())
        .unwrap_or_default();
    show(s, &first, "commit")
}
pub(crate) fn loaded(s: &mut Desktop) {
    if s.panel.page == "panel/artifacts" {
        let path = s.panel.git.path.clone();
        if !path.is_empty()
            && s.panel.git.draft.is_none()
            && items(&s.panel.data["files"])
                .iter()
                .any(|f| f["path"] == path)
        {
            show(s, &path, "review")
        } else if s.panel.git.draft.is_none() {
            review_docs(s)
        }
        return;
    }
    if s.panel.page != "panel/source-control" {
        return;
    }
    let panel = &mut s.panel;
    let root = str_at(&panel.data, "rootPath");
    let g = &mut panel.git;
    if g.root != root {
        panel.selected.clear();
        panel.message = None;
        g.root = root.to_owned();
        g.path.clear();
        g.log = Value::Null;
        panel.commit = Value::Null;
    }
    let files = items(&panel.data["changes"]);
    panel
        .selected
        .retain(|path_name| files.iter().any(|v| path(v) == path_name && can_check(v)));
    if g.draft.is_some() {
        return;
    }
    if g.history {
        if panel.commit["hash"].is_string() && !g.path.is_empty() {
            show(s, &s.panel.git.path.clone(), "commit");
            return;
        }
        history(s, false);
        return;
    }
    let f = files.iter().find(|f| path(f) == g.path).or(files.first());
    if let Some(f) = f {
        let name = path(f).to_owned();
        let src = if g.source == "index" && g.path == name && staged(f) {
            "index"
        } else {
            source(f)
        };
        show(s, &name, src)
    } else {
        g.path.clear();
        panel.preview = Value::Null;
        g.doc.set_files(vec![])
    }
}
fn history(s: &mut Desktop, more: bool) {
    let g = &s.panel.git;
    let query = g
        .history_query
        .as_ref()
        .map(|q| q.text.trim())
        .unwrap_or_default();
    let cursor = if more {
        g.log["nextCursor"].clone()
    } else {
        Value::Null
    };
    s.panel_action(json!({"action":"gitHistory","query":query,"cursor":cursor}))
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panel.page != "panel/source-control" || !s.dock.open || s.dock.launcher {
        return false;
    }
    if tx.focused() == Some("git-message") && ev.key == Key::Enter && (ev.mods.ctrl || ev.mods.cmd)
    {
        commit(s);
        return true;
    }
    false
}
fn commit(s: &mut Desktop) {
    let msg = s
        .panel
        .message
        .as_ref()
        .map(|v| v.text.trim())
        .unwrap_or_default();
    if msg.is_empty() || s.panel.selected.is_empty() {
        return;
    }
    s.panel_action(json!({"action":"gitCommit","message":msg,"paths":s.panel.selected,"token":s.panel.data["token"]}))
}
pub(crate) fn action(s: &mut Desktop, data: &Value) -> bool {
    if !matches!(
        s.panel.page.as_str(),
        "panel/source-control" | "panel/artifacts"
    ) {
        return false;
    }
    let g = &mut s.panel.git;
    if data["history"].is_object() {
        let mut page = data["history"].clone();
        if data["append"] == true {
            let mut log = items(&g.log["items"]).to_vec();
            log.extend_from_slice(items(&page["items"]));
            page["items"] = Value::Array(log)
        }
        g.log = page;
        if data["append"] != true {
            let id = items(&g.log["items"]).first().map(|v| v["hash"].clone());
            s.panel.commit = Value::Null;
            s.panel.preview = Value::Null;
            if let Some(hash) = id {
                s.panel_action(json!({"action":"gitFiles","id":hash}))
            }
        }
        return true;
    }
    if data["edit"].is_object() {
        g.file = data["edit"].clone();
        g.draft = Some(TextEdit::new(str_at(&g.file["working"], "content")));
        return true;
    }
    if data["stashes"].is_array() {
        g.stashes = data["stashes"].clone();
        if data["listing"].is_null() {
            return true;
        }
    }
    if data["prInfo"].is_object() {
        g.pr_info = data["prInfo"].clone();
        if !str_at(data, "notice").is_empty() {
            g.notice = str_at(data, "notice").to_owned();
        }
        if data["prCreatedUrl"].is_string() {
            g.pr_title = None;
            g.pr_body = None;
        }
        if data["listing"].is_null() {
            return true;
        }
    }
    if data["notice"] == "已撤销此文件改动" {
        g.path.clear()
    }
    if data["saved"] == true {
        g.file = Value::Null;
        g.draft = None
    }
    if !data["listing"].is_null() {
        g.notice = if data["committed"] == true {
            "提交成功".into()
        } else {
            str_at(data, "notice").to_owned()
        }
    }
    false
}
fn field<'a>(s: &'a mut Desktop, key: &str) -> &'a mut TextEdit {
    let g = &mut s.panel.git;
    let slot = match key {
        "branch" => &mut g.branch_name,
        "stash-msg" => &mut g.stash_msg,
        "rebase-target" => &mut g.rebase_target,
        "pr-title" => &mut g.pr_title,
        "pr-body" => &mut g.pr_body,
        "pr-base" => &mut g.pr_base,
        "review-line" => &mut g.review_line,
        "review-comment" => &mut g.review_comment,
        "history" => &mut g.history_query,
        "git-message" => &mut s.panel.message,
        "file" => &mut g.draft,
        _ => &mut g.query,
    };
    slot.get_or_insert_with(|| TextEdit::new(""))
}
fn input(s: &Desktop, p: &Pal, key: &'static str, hint: &str) -> El {
    let g = &s.panel.git;
    let slot = match key {
        "branch" => &g.branch_name,
        "stash-msg" => &g.stash_msg,
        "rebase-target" => &g.rebase_target,
        "pr-title" => &g.pr_title,
        "pr-body" => &g.pr_body,
        "pr-base" => &g.pr_base,
        "review-line" => &g.review_line,
        "review-comment" => &g.review_comment,
        "history" => &g.history_query,
        "git-message" => &s.panel.message,
        "file" => &g.draft,
        _ => &g.query,
    };
    let blank = TextEdit::new("");
    let edit = slot.as_ref().unwrap_or(&blank);
    let mut v = opencode_ui::style::field(
        edit,
        if key == "file" {
            opencode_ui::style::CODE
        } else {
            SMALL
        },
    )
    .key(key)
    .label(hint.to_owned())
    .spellcheck(false)
    .placeholder(hint.to_owned(), p.faint)
    .selection_style(p.field_selection)
    .color(p.text)
    .min_w(0.)
    .grow(1.)
    .shrink()
    .on_edit(move |s: &mut Desktop| field(s, key));
    if key == "review-filter" {
        v = v.on_input_change(|s: &mut Desktop, _: &mut Tx| review_docs(s))
    }
    if !matches!(key, "file" | "git-message" | "pr-body" | "review-comment") {
        v = v
            .single_line()
            .on_submit(move |s: &mut Desktop, _: &mut Tx| match key {
                "branch" => branch(s),
                "history" => history(s, false),
                "stash-msg" => stash_push(s),
                "rebase-target" => rebase_start(s),
                _ => {}
            });
    }
    let mut box_el = row()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(6.)
        .px(9.)
        .radius(8.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.023));
    if key == "file" {
        box_el = box_el.w_full().min_h(0.).py(8.)
    } else if matches!(key, "git-message" | "pr-body") {
        box_el = box_el.w_full().h(58.).py(6.)
    } else if key == "review-comment" {
        box_el = box_el.w_full().h(46.).py(6.)
    } else if matches!(key, "stash-msg" | "rebase-target" | "pr-title" | "pr-base" | "review-line") {
        box_el = box_el.h(28.).center_y()
    } else {
        box_el = box_el.h(30.).center_y().child(
            icon(
                if key == "branch" {
                    &g::GIT_BRANCH
                } else {
                    &g::SEARCH
                },
                13.,
            )
            .color(p.faint),
        )
    }
    box_el.child(v)
}
fn stash_push(s: &mut Desktop) {
    let msg = s
        .panel
        .git
        .stash_msg
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    s.panel.git.stash_msg = None;
    s.panel_action(json!({"action": "gitStashOp", "op": "push", "message": msg}));
}
fn rebase_start(s: &mut Desktop) {
    let target = s
        .panel
        .git
        .rebase_target
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    if target.is_empty() {
        return;
    }
    s.panel_action(json!({"action": "gitRebase", "op": "start", "target": target}));
}
fn send_review_to_agent(s: &mut Desktop, tx: &mut Tx, send_now: bool) {
    let comment = s
        .panel
        .git
        .review_comment
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    if comment.is_empty() {
        s.panel.error = "请输入评审意见或修改要求。".into();
        return;
    }
    let file_path = s.panel.git.path.clone();
    let line_ref = s
        .panel
        .git
        .review_line
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    let loc = if line_ref.is_empty() {
        file_path.clone()
    } else {
        format!("{file_path}:{line_ref}")
    };
    let patch_excerpt: String = s
        .panel
        .preview["patch"]
        .as_str()
        .or_else(|| s.panel.preview["diff"].as_str())
        .unwrap_or("")
        .chars()
        .take(2200)
        .collect();
    let mut prompt = format!("请针对代码评审意见修改 `{loc}`：\n\n评审意见：\n{comment}");
    if !patch_excerpt.trim().is_empty() {
        prompt.push_str(&format!("\n\n相关 Diff 片段：\n```diff\n{}\n```", patch_excerpt.trim()));
    }
    s.panel.git.review_comment = None;
    s.panel.git.review_line = None;
    s.panel.git.show_review_box = false;
    s.draft.edit = TextEdit::new(&prompt);
    s.draft.edit.focused = true;
    s.status = format!("已将 `{loc}` 的行内评审意见填入会话输入框");
    if send_now && !s.busy() {
        s.composer_send(tx);
    } else {
        tx.focus("prompt", false);
    }
}
fn add_review_to_queue(s: &mut Desktop, tx: &mut Tx) {
    let comment = s
        .panel
        .git
        .review_comment
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    if comment.is_empty() {
        s.panel.error = "请输入评审意见。".into();
        return;
    }
    let file_path = s.panel.git.path.clone();
    let line_ref = s
        .panel
        .git
        .review_line
        .as_ref()
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
    s.panel.git.review_queue.push((file_path, line_ref, comment));
    s.panel.git.review_comment = None;
    s.panel.git.review_line = None;
    s.panel.git.show_review_box = false;
    let total = s.panel.git.review_queue.len();
    s.flash_toast(format!("已加入评审清单（共 {total} 条待发）"), "ok", tx);
}
fn flush_review_queue(s: &mut Desktop, tx: &mut Tx, send_now: bool) {
    if s.panel.git.review_queue.is_empty() {
        return;
    }
    let items_list = std::mem::take(&mut s.panel.git.review_queue);
    let count = items_list.len();
    let mut prompt = format!(
        "请按以下 {count} 条代码评审意见逐一精准修改对应文件与行号：\n\n"
    );
    for (idx, (path, line_ref, comment)) in items_list.iter().enumerate() {
        let loc = if line_ref.is_empty() {
            path.clone()
        } else {
            format!("{path}:{line_ref}")
        };
        prompt.push_str(&format!("{}. `{loc}`\n   {}\n", idx + 1, comment));
    }
    s.draft.edit = TextEdit::new(&prompt);
    s.draft.edit.focused = true;
    if send_now && !s.busy() {
        s.composer_send(tx);
        s.flash_toast(format!("已将 {count} 条代码评审意见一次性发给 Agent 修复"), "ok", tx);
    } else {
        tx.focus("prompt", false);
        s.flash_toast(format!("已将 {count} 条代码评审意见填入输入框"), "info", tx);
    }
}
fn review_queue_strip(s: &Desktop, p: &Pal) -> Option<El> {
    let queue = &s.panel.git.review_queue;
    if queue.is_empty() {
        return None;
    }
    let mut rows = col().w_full().gap(4.);
    for (idx, (path, line_ref, comment)) in queue.iter().enumerate() {
        let loc = if line_ref.is_empty() {
            path.clone()
        } else {
            format!("{path}:{line_ref}")
        };
        rows = rows.child(
            row()
                .key(format!("review-q-{idx}"))
                .w_full()
                .px(8.)
                .py(4.)
                .gap(6.)
                .radius(6.)
                .center_y()
                .fill(p.layer1)
                .border(1., p.border_muted)
                .child(label(&loc, TextStyle::new(11., 580.).lh(15.), p.info))
                .child(label(comment, SMALL, p.text).grow(1.))
                .child(
                    tactile(
                        row()
                            .role("button")
                            .focusable(true)
                            .label("移除")
                            .size(20., 20.)
                            .radius(5.)
                            .center()
                            .hover(p.hover),
                    )
                    .child(icon(&g::X, 11.).color(p.faint))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        if idx < s.panel.git.review_queue.len() {
                            s.panel.git.review_queue.remove(idx);
                            tx.animated();
                        }
                    }),
                ),
        );
    }
    Some(
        col()
            .key("review-queue-strip")
            .w_full()
            .px(10.)
            .py(8.)
            .gap(6.)
            .fill(p.info.alpha(if p.dark { 0.09 } else { 0.05 }))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(icon(&g::CLIPBOARD_LIST, 13.).color(p.info))
                    .child(label(
                        &format!("待发评审清单（{} 条）", queue.len()),
                        TextStyle::new(12., 580.).lh(16.),
                        p.text,
                    ))
                    .child(space())
                    .child(button(p, "清空", false, |s, tx| {
                        s.panel.git.review_queue.clear();
                        tx.animated();
                    }))
                    .child(button(p, "填入输入框", false, |s, tx| {
                        flush_review_queue(s, tx, false);
                    }))
                    .child(button(p, "一次性发给 Agent 修复", true, |s, tx| {
                        flush_review_queue(s, tx, true);
                    })),
            )
            .child(rows)
            .child(line(p)),
    )
}
fn mutation(s: &mut Desktop, op: &str, mut extra: Value) {
    extra["action"] = json!(op);
    extra["token"] = s.panel.data["token"].clone();
    s.panel.git.armed.clear();
    s.panel_action(json!({"action":"gitChange","mutation":extra}))
}
fn branch(s: &mut Desktop) {
    let name = field(s, "branch").text.trim().to_owned();
    if name.is_empty() {
        return;
    }
    s.panel.git.branch = false;
    mutation(s, "create-branch", json!({"branch":name}))
}
fn toolbar(s: &Desktop, p: &Pal, width: f32) -> El {
    let d = &s.panel.data;
    let g = &s.panel.git;
    let remotes = items(&d["remotes"]);
    let remote = remotes
        .get(g.remote)
        .or(remotes.first())
        .and_then(Value::as_str)
        .unwrap_or("");
    let current_branch = d["branch"].as_str().unwrap_or("分离 HEAD");
    let mut top = bar()
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(5.)
                .h(28.)
                .px(5.)
                .center_y()
                .radius(7.)
                .hover(p.hover)
                .child(icon(&g::GIT_BRANCH, 14.).color(p.muted))
                .child(
                    label(current_branch, NAV, p.text)
                        .help(current_branch.to_owned())
                        .min_w(0.)
                        .shrink(),
                )
                .child(icon(&g::CHEVRON_DOWN, 12.).color(p.faint))
                .on_press(|s: &mut Desktop| s.panel.git.branch ^= true),
        )
        .child(dock::control(
            p,
            "create-branch",
            "新建分支",
            &g::PLUS,
            false,
            |s, tx| {
                s.panel.git.branch = true;
                tx.focus_when_shown("branch", false)
            },
        ));
    if !remote.is_empty() {
        if width > 490. {
            top = top
                .child(label(
                    &format!(
                        "↑ {}  ↓ {}",
                        d["ahead"].as_u64().unwrap_or(0),
                        d["behind"].as_u64().unwrap_or(0)
                    ),
                    META,
                    p.faint,
                ))
                .child(
                    button(p, remote, false, |s, _| {
                        s.panel.git.remote =
                            (s.panel.git.remote + 1) % items(&s.panel.data["remotes"]).len().max(1)
                    })
                    .help("切换远程仓库"),
                )
        }
        for (op, name, icon_) in [
            ("fetch", "获取", &g::REFRESH_CW),
            ("pull", "拉取", &g::CHEVRON_DOWN),
            ("push", "推送", &g::ARROW_UP),
        ] {
            let target = remote.to_owned();
            top = top.child(
                row()
                    .h(28.)
                    .gap(4.)
                    .px(6.)
                    .center_y()
                    .radius(6.)
                    .hover(p.hover)
                    .help(format!("{name} · {remote}"))
                    .child(icon(icon_, 13.).color(p.muted))
                    .children((width > 455.).then(|| label(name, SMALL, p.muted)))
                    .on_press(move |s: &mut Desktop| mutation(s, op, json!({"remote":target}))),
            )
        }
    }
    let mut group = col().w_full().child(top);
    if g.branch {
        let mut list = col().w_full().gap(2.).px(12.).py(5.).child(
            row()
                .w_full()
                .gap(7.)
                .child(input(s, p, "branch", "新分支名称"))
                .child(button(p, "创建并切换", true, |s, _| branch(s))),
        );
        for v in items(&d["branches"]) {
            let name = str_at(v, "name").to_owned();
            list = list.child(button(
                p,
                &name.clone(),
                v["current"] == true,
                move |s, _| {
                    s.panel.git.branch = false;
                    mutation(s, "switch-branch", json!({"branch":name}))
                },
            ))
        }
        group = group.child(scroller("git-branches").build::<Desktop>(
            p,
            col().max_h(195.).w_full().shrink(),
            list,
        ));
    }
    group = group.child(
        bar()
            .child(button(
                p,
                &format!("更改  {}", changes(s).len()),
                !g.history,
                |s, _| switch(s, false),
            ))
            .child(button(p, "提交记录", g.history, |s, _| switch(s, true)))
            .child(button(
                p,
                "储藏",
                g.tool_drawer == "stash",
                |s, _| {
                    let next = if s.panel.git.tool_drawer == "stash" {
                        ""
                    } else {
                        "stash"
                    };
                    s.panel.git.tool_drawer = next;
                    if next == "stash" {
                        s.panel_action(json!({"action": "gitStashList"}));
                    }
                },
            ))
            .child(button(
                p,
                "变基",
                g.tool_drawer == "rebase" || d["operation"].is_string(),
                |s, _| {
                    s.panel.git.tool_drawer = if s.panel.git.tool_drawer == "rebase" {
                        ""
                    } else {
                        "rebase"
                    };
                },
            ))
            .child(button(
                p,
                "PR",
                g.tool_drawer == "pr",
                |s, _| {
                    let next = if s.panel.git.tool_drawer == "pr" {
                        ""
                    } else {
                        "pr"
                    };
                    s.panel.git.tool_drawer = next;
                    if next == "pr" {
                        s.panel_action(json!({"action": "gitPrStatus"}));
                    }
                },
            ))
            .child(dock::control(
                p,
                "git-refresh",
                "刷新 Git 状态",
                &g::REFRESH_CW,
                false,
                |s, _| dock::reload(s),
            ))
            .child(space())
            .child(
                label(str_at(d, "rootPath"), META, p.faint)
                    .shrink()
                    .min_w(0.),
            ),
    );
    if let Some(op) = d["operation"].as_str().filter(|v| !v.is_empty()) {
        let mut op_bar = row()
            .w_full()
            .px(12.)
            .py(6.)
            .gap(6.)
            .center_y()
            .fill(p.warning.alpha(if p.dark { 0.14 } else { 0.09 }))
            .child(icon(&g::ALERT_TRIANGLE, 13.).color(p.warning))
            .child(label(&format!("正在进行 Git {op} 操作"), SMALL, p.text))
            .child(space());
        match op {
            "rebase" => {
                op_bar = op_bar
                    .child(button(p, "继续变基", true, |s, _| {
                        s.panel_action(json!({"action": "gitRebase", "op": "continue"}))
                    }))
                    .child(button(p, "跳过此提交", false, |s, _| {
                        s.panel_action(json!({"action": "gitRebase", "op": "skip"}))
                    }))
                    .child(button(p, "中止变基", false, |s, _| {
                        s.panel_action(json!({"action": "gitRebase", "op": "abort"}))
                    }));
            }
            "cherry-pick" => {
                op_bar = op_bar
                    .child(button(p, "继续 Cherry-pick", true, |s, _| {
                        s.panel_action(json!({"action": "gitRebase", "op": "cherry-pick-continue"}))
                    }))
                    .child(button(p, "中止 Cherry-pick", false, |s, _| {
                        s.panel_action(json!({"action": "gitRebase", "op": "cherry-pick-abort"}))
                    }));
            }
            "merge" => {
                op_bar = op_bar.child(button(p, "中止合并", false, |s, _| {
                    s.panel_action(json!({"action": "gitRebase", "op": "merge-abort"}))
                }));
            }
            _ => {}
        }
        group = group.child(op_bar);
    }
    if g.tool_drawer == "stash" {
        group = group.child(stash_drawer(s, p));
    } else if g.tool_drawer == "rebase" {
        group = group.child(rebase_drawer(s, p));
    } else if g.tool_drawer == "pr" {
        group = group.child(pr_drawer(s, p));
    }
    if !g.notice.is_empty() {
        group = group.child(
            label(&g.notice, SMALL, p.success)
                .help(g.notice.clone())
                .px(12.)
                .pb(6.),
        )
    }
    group.child(line(p))
}
fn stash_drawer(s: &Desktop, p: &Pal) -> El {
    let stashes = items(&s.panel.git.stashes);
    let mut box_el = col()
        .w_full()
        .px(12.)
        .py(8.)
        .gap(6.)
        .fill(p.text.alpha(0.02))
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(input(s, p, "stash-msg", "储藏说明（可选）"))
                .child(button(p, "储藏更改", true, |s, _| stash_push(s)))
                .child(button(p, "刷新", false, |s, _| {
                    s.panel_action(json!({"action": "gitStashList"}))
                })),
        );
    if stashes.is_empty() {
        box_el = box_el.child(label("暂无储藏项", META, p.faint));
    } else {
        let mut list = col().w_full().gap(4.);
        for st in stashes.iter().take(12) {
            let r = str_at(st, "ref").to_owned();
            let msg = str_at(st, "message").to_owned();
            let age = str_at(st, "age").to_owned();
            let r_pop = r.clone();
            let r_apply = r.clone();
            let r_drop = r.clone();
            list = list.child(
                row()
                    .w_full()
                    .gap(6.)
                    .px(6.)
                    .py(4.)
                    .radius(6.)
                    .center_y()
                    .hover(p.hover)
                    .child(label(&r, META, p.info))
                    .child(label(&msg, SMALL, p.text).min_w(0.).shrink())
                    .child(space())
                    .child(label(&age, META, p.faint))
                    .child(button(p, "弹出", false, move |s, _| {
                        s.panel_action(json!({"action": "gitStashOp", "op": "pop", "ref": r_pop}))
                    }))
                    .child(button(p, "应用", false, move |s, _| {
                        s.panel_action(json!({"action": "gitStashOp", "op": "apply", "ref": r_apply}))
                    }))
                    .child(button(p, "删除", false, move |s, _| {
                        s.panel_action(json!({"action": "gitStashOp", "op": "drop", "ref": r_drop}))
                    })),
            );
        }
        box_el = box_el.child(scroller("git-stashes").build::<Desktop>(
            p,
            col().w_full().max_h(150.).shrink(),
            list,
        ));
    }
    box_el
}
fn rebase_drawer(s: &Desktop, p: &Pal) -> El {
    let mut quick = row().w_full().gap(5.).center_y();
    for b in items(&s.panel.data["branches"]).iter().take(6) {
        if b["current"] == true {
            continue;
        }
        let name = str_at(b, "name").to_owned();
        if name.is_empty() {
            continue;
        }
        let n_pick = name.clone();
        quick = quick.child(button(p, &name, false, move |s, _| {
            s.panel.git.rebase_target = Some(TextEdit::new(&n_pick));
        }));
    }
    col()
        .w_full()
        .px(12.)
        .py(8.)
        .gap(6.)
        .fill(p.text.alpha(0.02))
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(input(s, p, "rebase-target", "输入目标分支（例如 main / origin/main）"))
                .child(button(p, "开始变基", true, |s, _| rebase_start(s))),
        )
        .child(quick)
}
fn pr_drawer(s: &Desktop, p: &Pal) -> El {
    let info = &s.panel.git.pr_info;
    let gh_ok = info["ghAvailable"] == true;
    let compare_url = str_at(info, "compareUrl").to_owned();
    let prs = items(&info["prs"]);
    let mut box_el = col()
        .w_full()
        .px(12.)
        .py(8.)
        .gap(6.)
        .fill(p.text.alpha(0.02));
    let mut head = row()
        .w_full()
        .gap(6.)
        .center_y()
        .child(label(
            if gh_ok {
                "Pull Request 工作流 (gh CLI)"
            } else {
                "Pull Request 工作流（未检测到 gh CLI 或未登录）"
            },
            SMALL,
            p.muted,
        ))
        .child(space());
    if !compare_url.is_empty() {
        let url_open = compare_url.clone();
        head = head.child(button(p, "浏览器打开 Compare", false, move |s, _| {
            s.command(Action::Navigate, "external", json!({"url": url_open}));
        }));
    }
    head = head.child(button(p, "刷新", false, |s, _| {
        s.panel_action(json!({"action": "gitPrStatus"}))
    }));
    box_el = box_el.child(head);
    if gh_ok {
        box_el = box_el
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .child(input(s, p, "pr-title", "PR 标题"))
                    .child(row().w(120.).child(input(s, p, "pr-base", "目标分支(可选)"))),
            )
            .child(input(s, p, "pr-body", "PR 说明（支持 Markdown）"))
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .center_y()
                    .child(button(
                        p,
                        if s.panel.git.pr_draft {
                            "☑ 草稿 PR"
                        } else {
                            "☐ 草稿 PR"
                        },
                        s.panel.git.pr_draft,
                        |s, _| s.panel.git.pr_draft ^= true,
                    ))
                    .child(space())
                    .child(button(p, "创建 Pull Request", true, |s, _| {
                        let title = s
                            .panel
                            .git
                            .pr_title
                            .as_ref()
                            .map(|e| e.text.trim().to_owned())
                            .unwrap_or_default();
                        let body = s
                            .panel
                            .git
                            .pr_body
                            .as_ref()
                            .map(|e| e.text.clone())
                            .unwrap_or_default();
                        let base = s
                            .panel
                            .git
                            .pr_base
                            .as_ref()
                            .map(|e| e.text.trim().to_owned())
                            .unwrap_or_default();
                        let draft = s.panel.git.pr_draft;
                        s.panel_action(json!({
                            "action": "gitPrCreate",
                            "title": title,
                            "body": body,
                            "base": base,
                            "draft": draft,
                        }));
                    })),
            );
        if !prs.is_empty() {
            let mut list = col().w_full().gap(3.);
            for pr in prs.iter().take(10) {
                let num = pr["number"].as_u64().unwrap_or(0);
                let title = str_at(pr, "title").to_owned();
                let head_ref = str_at(pr, "headRefName").to_owned();
                let base_ref = str_at(pr, "baseRefName").to_owned();
                let url = str_at(pr, "url").to_owned();
                list = list.child(
                    row()
                        .w_full()
                        .gap(6.)
                        .px(6.)
                        .py(4.)
                        .radius(6.)
                        .center_y()
                        .hover(p.hover)
                        .child(label(&format!("#{num}"), META, p.info))
                        .child(label(&title, SMALL, p.text).min_w(0.).shrink())
                        .child(space())
                        .child(label(&format!("{head_ref} → {base_ref}"), META, p.faint))
                        .on_press(move |s: &mut Desktop| {
                            if !url.is_empty() {
                                s.command(Action::Navigate, "external", json!({"url": url}));
                            }
                        }),
                );
            }
            box_el = box_el.child(scroller("git-prs").build::<Desktop>(
                p,
                col().w_full().max_h(130.).shrink(),
                list,
            ));
        }
    } else if let Some(err) = info["error"].as_str().filter(|v| !v.is_empty()) {
        box_el = box_el.child(label(err, META, p.faint));
    }
    box_el
}
fn switch(s: &mut Desktop, log: bool) {
    if s.panel.git.draft.is_some() {
        s.panel.error = "请先保存或取消当前编辑".into();
        return;
    }
    if s.panel.git.history != log {
        s.panel.read += 1;
        s.panel.git.history = log;
        s.panel.git.path.clear();
        s.panel.commit = Value::Null;
        s.panel.preview = Value::Null;
        s.panel.git.armed.clear();
        loaded(s)
    }
}
fn counts(p: &Pal, v: &Value) -> El {
    row()
        .gap(5.)
        .center_y()
        .children(
            v["additions"]
                .as_u64()
                .map(|n| label(&format!("+{n}"), META, p.success)),
        )
        .children(
            v["deletions"]
                .as_u64()
                .map(|n| label(&format!("−{n}"), META, p.danger)),
        )
}
fn check(p: &Pal, on: bool) -> El {
    row()
        .size(14., 14.)
        .radius(3.)
        .center()
        .border(1., if on { p.info } else { p.faint })
        .fill(if on { p.info } else { Color::TRANSPARENT })
        .children(on.then(|| icon(&g::CHECK, 11.).color(Color::WHITE)))
}
fn file_row(s: &Desktop, p: &Pal, v: &Value, kind: &str) -> El {
    let name = path(v);
    let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
    let selected = name == s.panel.git.path;
    let review = kind == "review";
    let src = if kind == "history" {
        "commit"
    } else {
        source(v)
    };
    let mut item = row()
        .w_full()
        .px(8.)
        .h(if dir.is_empty() { 35. } else { 43. })
        .gap(7.)
        .radius(7.)
        .center_y()
        .fill(if selected {
            p.info.alpha(0.09)
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover);
    if kind == "changes" && can_check(v) {
        let target = name.to_owned();
        item = item.child(check(p, s.panel.selected.contains(name)).on_press(
            move |s: &mut Desktop| {
                if !s.panel.selected.remove(&target) {
                    s.panel.selected.insert(target.clone());
                }
            },
        ))
    }
    let ink = if v["conflict"] == true {
        p.danger
    } else if v["untracked"] == true {
        p.success
    } else {
        p.info
    };
    let target = name.to_owned();
    item.child(
        row()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(6.)
            .help(name.to_owned())
            .child(
                icon(
                    if review && s.panel.git.reviewed.contains(name) {
                        &g::CHECK
                    } else {
                        &g::FILE_DIFF
                    },
                    14.,
                )
                .color(ink),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .child(label(file, SMALL, p.text))
                    .children((!dir.is_empty()).then(|| label(dir, META, p.faint))),
            )
            .child(counts(p, v))
            .on_press(move |s: &mut Desktop| show(s, &target, src)),
    )
}
fn visible(s: &Desktop, v: &Value) -> bool {
    let g = &s.panel.git;
    let path = path(v);
    if g.query
        .as_ref()
        .is_some_and(|q| !path.to_lowercase().contains(&q.text.trim().to_lowercase()))
    {
        return false;
    }
    match (s.panel.page.as_str(), g.filter) {
        ("panel/artifacts", 1) => !g.reviewed.contains(path),
        ("panel/artifacts", 2) => path.contains("test") || path.contains(".spec."),
        (_, 1) => s.panel.selected.contains(path),
        (_, 2) => staged(v),
        (_, 3) => unstaged(v),
        _ => true,
    }
}
fn working(s: &Desktop, p: &Pal, width: f32) -> El {
    let g = &s.panel.git;
    let visible: Vec<_> = changes(s).iter().filter(|v| visible(s, v)).collect();
    let selectable = visible
        .iter()
        .filter(|v| can_check(v))
        .map(|v| path(v).to_owned())
        .collect::<Vec<_>>();
    let all = !selectable.is_empty() && selectable.iter().all(|n| s.panel.selected.contains(n));
    let mut head = row().w_full().center_y().gap(6.).px(9.).py(8.).child(input(
        s,
        p,
        "git-filter",
        "筛选文件…",
    ));
    let next = ["全部", "已选", "暂存", "工作区"];
    head = head.child(
        button(p, next[g.filter], g.filter != 0, |s, _| {
            s.panel.git.filter = (s.panel.git.filter + 1) % 4
        })
        .help("切换文件筛选"),
    );
    let mut files = col().w_full().px(4.).gap(1.);
    for v in visible {
        files = files.child(file_row(s, p, v, "changes"))
    }
    let count = s.panel.selected.len();
    let ready = count > 0
        && s.panel
            .message
            .as_ref()
            .is_some_and(|v| !v.text.trim().is_empty());
    let select = row()
        .h(30.)
        .w_full()
        .px(12.)
        .center_y()
        .gap(7.)
        .child(check(p, all))
        .child(label(
            &format!("已选 {count} / {}", changes(s).len()),
            SMALL,
            p.muted,
        ))
        .on_press(move |s: &mut Desktop| {
            for name in &selectable {
                if all {
                    s.panel.selected.remove(name);
                } else {
                    s.panel.selected.insert(name.clone());
                }
            }
        });
    let mut submit = row()
        .h(32.)
        .grow(1.)
        .center()
        .radius(8.)
        .gap(4.)
        .fill(if ready { p.info } else { p.hover })
        .child(icon(&g::CHECK, 13.).color(if ready { Color::WHITE } else { p.faint }))
        .child(label(
            &format!("提交所选 ({count})"),
            SMALL,
            if ready { Color::WHITE } else { p.faint },
        ))
        .help("Ctrl+Enter 提交");
    if ready {
        submit = submit.on_press(|s: &mut Desktop| commit(s))
    }
    col()
        .w(width)
        .h_full()
        .min_h(0.)
        .child(head)
        .child(select)
        .child(scroll("git-files", p, files))
        .child(line(p))
        .child(
            col()
                .w_full()
                .padding(10.)
                .gap(8.)
                .child(
                    row()
                        .w_full()
                        .h(63.)
                        .child(input(s, p, "git-message", "提交说明")),
                )
                .child(row().w_full().child(submit)),
        )
}
fn commits(s: &Desktop, p: &Pal, width: f32) -> El {
    let log = &s.panel.git.log;
    let mut list = col().w_full().px(5.).gap(2.);
    for item in items(&log["items"]) {
        let id = str_at(item, "hash").to_owned();
        let stamp = str_at(item, "committedAt")
            .chars()
            .take(10)
            .collect::<String>();
        list = list.child(
            col()
                .w_full()
                .radius(7.)
                .px(8.)
                .py(7.)
                .gap(3.)
                .hover(p.hover)
                .fill(if s.panel.commit["hash"] == id {
                    p.info.alpha(0.1)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    label(str_at(item, "subject"), SMALL, p.text)
                        .help(str_at(item, "subject").to_owned()),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.)
                        .child(label(&id.chars().take(7).collect::<String>(), META, p.info))
                        .child(
                            label(str_at(item, "author"), META, p.faint)
                                .min_w(0.)
                                .shrink(),
                        )
                        .child(space())
                        .child(label(&stamp, META, p.faint)),
                )
                .on_press(move |s: &mut Desktop| {
                    s.panel_action(json!({"action":"gitFiles","id":id}))
                }),
        );
    }
    if log["nextCursor"].is_string() {
        list = list.child(button(p, "加载更多", true, |s, _| history(s, true)))
    }
    if log.is_object() && items(&log["items"]).is_empty() {
        list = list.child(empty(p, "没有匹配的提交记录"))
    }
    col()
        .w(width)
        .h_full()
        .min_h(0.)
        .child(
            row()
                .w_full()
                .padding(9.)
                .child(input(s, p, "history", "搜索提交记录…")),
        )
        .child(scroll("git-log", p, list))
}
fn editor(s: &Desktop, p: &Pal) -> El {
    let g = &s.panel.git;
    let mut header = bar()
        .child(label(path(&g.file), SMALL, p.text).shrink().min_w(0.))
        .child(space());
    if g.file["conflict"] == true {
        for (k, title) in [("ours", "采用当前"), ("theirs", "采用传入")] {
            header = header.child(button(p, title, false, move |s, _| {
                if let Some(v) = s.panel.git.file[k]["content"].as_str() {
                    s.panel.git.draft = Some(TextEdit::new(v))
                }
            }))
        }
    }
    col().w_full().grow(1.).shrink().min_h(0.).child(header.child(button(p,"取消",false,|s,_|{
        s.panel.git.draft=None;s.panel.git.file=Value::Null;s.panel.error.clear()
    })).child(button(p,"保存",true,|s,_|{
        let g=&s.panel.git;
        if let Some(draft)=&g.draft{
            s.panel_action(json!({"action":"gitSave","path":g.file["path"],"fileVersion":g.file["token"],"content":draft.text,"review":s.panel.page=="panel/artifacts"}))
        }
    }))).child(input(s,p,"file","文件内容"))
}
fn modes(s: &Desktop, p: &Pal) -> El {
    let mut group = row().center_y().gap(2.).radius(8.).fill(p.hover);
    for (split, name) in [(false, "合并"), (true, "并排")] {
        group = group.child(button(p, name, s.panel.git.split == split, move |s, _| {
            let g = &mut s.panel.git;
            g.split = split;
            g.doc.set_mode(if split {
                DiffMode::Split
            } else {
                DiffMode::Unified
            });
        }))
    }
    group
}
fn viewer(s: &Desktop, p: &Pal) -> El {
    let d = &s.panel.preview;
    if d["binary"] == true {
        return empty(p, "二进制文件，暂不支持文本对比");
    }
    if d["comparisonUnavailable"] == true {
        return empty(p, "此文件未采集到基线，无法展示行级差异");
    }
    let mut area = col().w_full().grow(1.).shrink().min_h(0.).clip_soft(0.);
    if d["truncated"] == true {
        area = area.child(label("仅显示部分差异", META, p.warning).px(10.))
    }
    area.child(
        DiffViewer::<Desktop>::new(
            "session-diff",
            |s| &s.panel.git.doc,
            |s| &mut s.panel.git.doc,
        )
        .build(s, p),
    )
}
fn diff_pane(s: &Desktop, p: &Pal, width: f32) -> El {
    let g = &s.panel.git;
    if g.draft.is_some() {
        return editor(s, p);
    }
    let mut body = col().w_full().min_h(0.).grow(1.).shrink().clip_soft(0.);
    if g.history && s.panel.commit.is_object() {
        let c = &s.panel.commit;
        let mut list = col().w_full().px(6.);
        for v in items(&c["files"]) {
            list = list.child(file_row(s, p, v, "history"))
        }
        body = body
            .child(
                col()
                    .w_full()
                    .px(12.)
                    .py(8.)
                    .gap(4.)
                    .child(
                        label(str_at(c, "subject"), NAV, p.text).help(str_at(c, "body").to_owned()),
                    )
                    .child(label(
                        &format!(
                            "{} · {} · {} 个文件",
                            str_at(c, "author"),
                            str_at(c, "committedAt"),
                            items(&c["files"]).len()
                        ),
                        META,
                        p.faint,
                    )),
            )
            .child(scroller("commit-files").build::<Desktop>(
                p,
                col().w_full().max_h(155.).min_h(0.).shrink(),
                list,
            ))
            .child(line(p));
    }
    if g.path.is_empty() {
        return body.child(empty(
            p,
            if g.history {
                "选择一条提交记录"
            } else {
                "工作区干净"
            },
        ));
    }
    let mut top = bar().child(icon(&g::FILE_DIFF, 14.).color(p.muted)).child(
        label(g.path.rsplit('/').next().unwrap_or(""), SMALL, p.text)
            .help(g.path.clone())
            .grow(1.)
            .shrink()
            .min_w(0.),
    );
    if width > 300. {
        top = top.child(modes(s, p))
    } else {
        top = top.child(button(
            p,
            if g.split { "并排" } else { "合并" },
            false,
            |s, _| {
                let g = &mut s.panel.git;
                g.split ^= true;
                g.doc.set_mode(if g.split {
                    DiffMode::Split
                } else {
                    DiffMode::Unified
                })
            },
        ))
    }
    top = top.child(dock::control(
        p,
        "diff-wrap",
        "自动换行",
        &g::LAYERS,
        g.wrap,
        |s, _| {
            let g = &mut s.panel.git;
            g.wrap ^= true;
            g.doc.set_wrap(g.wrap)
        },
    ));
    if !g.history {
        top = top.child(dock::control(
            p,
            "diff-edit",
            "编辑文件",
            &ic::EDIT,
            false,
            |s, _| s.panel_action(json!({"action":"gitEdit","path":s.panel.git.path})),
        ))
    }
    body = body.child(top).child(line(p));
    if let Some(f) = changes(s).iter().find(|v| path(v) == g.path && !g.history) {
        let mut sub = bar();
        for (src, title, available) in [
            ("index", "暂存区", staged(f)),
            ("worktree", "工作区", unstaged(f)),
        ] {
            if available {
                sub = sub.child(button(p, title, src == g.source, move |s, _| {
                    show(s, &s.panel.git.path.clone(), src)
                }))
            }
        }
        sub = sub.child(space());
        let idx = g.source == "index";
        let hunks = items(&s.panel.preview["hunks"]);
        if !hunks.is_empty() && s.panel.preview["patchToken"].is_string() {
            sub = sub.child(button(
                p,
                &format!("按块暂存 ({})", hunks.len()),
                g.show_hunks,
                |s, _| s.panel.git.show_hunks ^= true,
            ));
        }
        sub = sub.child(button(
            p,
            "行内评审",
            g.show_review_box,
            |s, tx| {
                s.panel.git.show_review_box ^= true;
                if s.panel.git.show_review_box {
                    tx.focus_when_shown("review-comment", false);
                }
            },
        ));
        if f["conflict"] != true {
            sub = sub.child(button(
                p,
                if idx { "取消暂存" } else { "暂存" },
                false,
                move |s, _| {
                    mutation(
                        s,
                        if idx { "unstage" } else { "stage" },
                        json!({"paths":[s.panel.git.path]}),
                    )
                },
            ));
            if !idx && f["untracked"] != true && s.panel.preview["fileToken"].is_string() {
                sub=sub.child(button(p,if g.armed=="discard"{"确认放弃"}else{"放弃"},g.armed=="discard",|s,_|{
                    if s.panel.git.armed=="discard"{mutation(s,"discard",json!({"paths":[s.panel.git.path],"fileToken":s.panel.preview["fileToken"]}))}
                    else{s.panel.git.armed="discard".into()}
                }))
            }
        }
        body = body.child(sub);
        if g.show_hunks && !hunks.is_empty() && s.panel.preview["patchToken"].is_string() {
            let patch_token = s.panel.preview["patchToken"].clone();
            let mut hunk_list = col().w_full().px(10.).py(5.).gap(4.).fill(p.text.alpha(0.02));
            for (hi, h) in hunks.iter().enumerate() {
                let hid = str_at(h, "id").to_owned();
                let header = str_at(h, "header").to_owned();
                let start_line = h["startLine"].as_u64().unwrap_or(0);
                let end_line = h["endLine"].as_u64().unwrap_or(0);
                let range_str = if start_line > 0 {
                    format!("L{start_line}-L{end_line}")
                } else {
                    format!("#{}", hi + 1)
                };
                let pt = patch_token.clone();
                let hid_act = hid.clone();
                let range_for_review = range_str.clone();
                hunk_list = hunk_list.child(
                    row()
                        .w_full()
                        .gap(6.)
                        .px(6.)
                        .py(3.)
                        .radius(6.)
                        .center_y()
                        .hover(p.hover)
                        .child(label(&format!("#{}", hi + 1), META, p.info))
                        .child(label(&header, META, p.muted).min_w(0.).shrink())
                        .child(space())
                        .child(button(
                            p,
                            "评审此块",
                            false,
                            move |s, tx| {
                                s.panel.git.show_review_box = true;
                                s.panel.git.review_line = Some(TextEdit::new(&range_for_review));
                                tx.focus_when_shown("review-comment", false);
                            },
                        ))
                        .child(button(
                            p,
                            if idx { "取消暂存块" } else { "暂存此块" },
                            true,
                            move |s, _| {
                                mutation(
                                    s,
                                    if idx { "unstage-hunks" } else { "stage-hunks" },
                                    json!({
                                        "paths": [s.panel.git.path],
                                        "patchToken": pt,
                                        "hunkIds": [hid_act],
                                    }),
                                );
                            },
                        )),
                );
            }
            body = body.child(scroller("git-hunks").build::<Desktop>(
                p,
                col().w_full().max_h(135.).shrink(),
                hunk_list,
            ));
        }
    }
    if let Some(qstrip) = review_queue_strip(s, p) {
        body = body.child(qstrip);
    }
    if g.show_review_box && !g.path.is_empty() {
        body = body.child(inline_review_box(s, p));
    }
    if s.panel.preview.is_null() {
        return body.child(empty(p, "正在读取差异…"));
    }
    body.child(viewer(s, p))
}
fn inline_review_box(s: &Desktop, p: &Pal) -> El {
    col()
        .w_full()
        .px(10.)
        .py(8.)
        .gap(6.)
        .fill(p.info.alpha(if p.dark { 0.10 } else { 0.05 }))
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(icon(&g::MESSAGE_SQUARE, 13.).color(p.info))
                .child(label(&format!("针对 {} 添加行内评审意见", s.panel.git.path), SMALL, p.text).min_w(0.).shrink())
                .child(space())
                .child(row().w(108.).child(input(s, p, "review-line", "行号(可选)"))),
        )
        .child(input(s, p, "review-comment", "描述需要 Agent 修复的问题或改进建议…"))
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(space())
                .child(button(p, "取消", false, |s, _| {
                    s.panel.git.show_review_box = false;
                }))
                .child(button(p, "加入清单", false, |s, tx| {
                    add_review_to_queue(s, tx);
                }))
                .child(button(p, "填入输入框", false, |s, tx| {
                    send_review_to_agent(s, tx, false);
                }))
                .child(button(p, "发给 Agent 修复", true, |s, tx| {
                    send_review_to_agent(s, tx, true);
                })),
        )
}
fn review_docs(s: &mut Desktop) {
    let files = items(&s.panel.data["files"]);
    let g = &mut s.panel.git;
    g.path.clear();
    s.panel.preview = Value::Null;
    g.reviewed
        .retain(|name| files.iter().any(|v| path(v) == name));
    let list = files
        .iter()
        .filter(|v| visible(s, v))
        .flat_map(diff)
        .collect();
    set_docs(s, list)
}
fn review_list(s: &Desktop, p: &Pal, width: f32) -> El {
    let g = &s.panel.git;
    let files = items(&s.panel.data["files"]);
    let count = g.reviewed.len();
    let mut filters = row().w_full().gap(2.).px(7.);
    for (i, name) in ["全部", "未查看", "测试"].into_iter().enumerate() {
        filters = filters.child(button(p, name, g.filter == i, move |s, _| {
            s.panel.git.filter = i;
            review_docs(s)
        }))
    }
    let mut list = col().w_full().px(5.);
    for v in files.iter().filter(|v| visible(s, v)) {
        list = list.child(file_row(s, p, v, "review"))
    }
    col()
        .w(width)
        .h_full()
        .min_h(0.)
        .child(
            bar()
                .child(label("更改", NAV, p.text))
                .child(space())
                .child(button(p, "全部文件", false, |s, _| review_docs(s))),
        )
        .child(
            row()
                .w_full()
                .px(10.)
                .pb(7.)
                .child(input(s, p, "review-filter", "筛选文件…")),
        )
        .child(filters)
        .child(scroll("review-files", p, list))
        .child(line(p))
        .child(
            col()
                .w_full()
                .gap(6.)
                .padding(12.)
                .child(label(
                    &format!("已查看  {count} / {}", files.len()),
                    SMALL,
                    p.faint,
                ))
                .child(
                    row().h(4.).w_full().radius(3.).fill(p.hover).child(
                        el().h(4.)
                            .radius(2.)
                            .fill(p.success)
                            .w_frac(count as f32 / files.len().max(1) as f32),
                    ),
                ),
        )
}
fn review(s: &Desktop, p: &Pal, width: f32) -> El {
    let g = &s.panel.git;
    let d = &s.panel.data;
    let count = items(&d["files"]).iter().filter(|v| visible(s, v)).count();
    let views = ["文件更改流", "原始差异记录", "测试报告", "API 契约", "提交"];
    let mut root = col().w_full().grow(1.).shrink().min_h(0.).children(
        (!g.notice.is_empty()).then(|| label(&g.notice, SMALL, p.success).px(12.).py(4.)),
    );
    let head = bar()
        .child(
            label(
                &if g.view_mode == 0 {
                    format!("已更改 · {count} 个文件")
                } else {
                    views[g.view_mode].to_owned()
                },
                NAV,
                p.text,
            )
            .min_w(0.)
            .shrink(),
        )
        .child(space())
        .child(dock::control(
            p,
            "review-collapse",
            if g.collapsed {
                "展开全部文件"
            } else {
                "折叠全部文件"
            },
            &g::CHEVRON_DOWN,
            g.collapsed,
            |s, _| {
                let g = &mut s.panel.git;
                g.collapsed ^= true;
                g.doc.set_expand_mode(if g.collapsed {
                    ExpandMode::Collapse
                } else {
                    ExpandMode::Expand
                })
            },
        ))
        .child(modes(s, p))
        .child(dock::control(
            p,
            "review-mode",
            "更多视图",
            &g::ELLIPSIS,
            g.branch,
            |s, _| s.panel.git.branch ^= true,
        ))
        .child(dock::control(
            p,
            "review-sidebar",
            "切换右侧文件栏",
            &g::PANEL_RIGHT,
            !g.hide_files,
            |s, _| s.panel.git.hide_files ^= true,
        ));
    root = root.child(head).child(line(p));
    if g.branch {
        let mut picker = bar();
        for (i, name) in views.iter().enumerate() {
            picker = picker.child(button(p, name, g.view_mode == i, move |s, _| {
                let g = &mut s.panel.git;
                g.view_mode = i;
                g.branch = false;
                if i == 0 {
                    review_docs(s)
                }
            }))
        }
        root = root.child(picker)
    }
    if g.view_mode > 0 {
        let mut list = col().w_full().padding(12.).gap(10.);
        let mut found = false;
        if g.view_mode == 1 {
            for v in items(&d["records"]).iter().rev() {
                found = true;
                let patch = v["diff"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{}\n{}", str_at(v, "before"), str_at(v, "after")));
                list = list
                    .child(label(path(v), NAV, p.text))
                    .child(
                        text(patch)
                            .font(opencode_ui::style::CODE)
                            .color(p.muted)
                            .wrap()
                            .w_full(),
                    )
                    .child(line(p))
            }
        } else {
            let kind = ["test_report", "api_contract", "commit"][g.view_mode - 2];
            for v in items(&d["artifacts"])
                .iter()
                .filter(|v| v["type"] == kind || v["kind"] == kind)
            {
                found = true;
                list = list.child(label(str_at(v, "title"), NAV, p.text)).child(
                    text(
                        v["content"]
                            .as_str()
                            .unwrap_or(str_at(v, "summary"))
                            .to_owned(),
                    )
                    .wrap()
                    .font(SMALL)
                    .color(p.muted)
                    .w_full(),
                )
            }
        }
        if !found {
            return root.child(empty(p, "没有可读取的记录"));
        }
        return root.child(scroll("review-original", p, list));
    }
    let mut code = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .h_full()
        .clip_soft(0.);
    if g.draft.is_some() {
        code = code.child(editor(s, p))
    } else if count == 0 {
        code = code.child(empty(
            p,
            if items(&d["files"]).is_empty() {
                "本次会话暂无文件更改"
            } else if g.filter == 1 {
                "所有文件更改均已审阅"
            } else {
                "没有匹配的文件"
            },
        ))
    } else {
        if !g.path.is_empty() {
            let reviewed = g.reviewed.contains(&g.path);
            let mut tools = bar()
                .child(label(&g.path, SMALL, p.muted).min_w(0.).shrink())
                .child(space())
                .child(dock::control(
                    p,
                    "review-edit",
                    "编辑文件",
                    &ic::EDIT,
                    false,
                    |s, _| s.panel_action(json!({"action":"gitEdit","path":s.panel.git.path})),
                ));
            if (s.panel.preview["diff"].is_string() || s.panel.preview["after"].is_string())
                && s.panel.preview["comparisonUnavailable"] != true
                && s.panel.preview["truncated"] != true
            {
                tools=tools.child(button(p,if g.armed=="revert"{"确认撤销"}else{"撤销"},g.armed=="revert",|s,_|{
                    if s.panel.git.armed=="revert"{
                        s.panel.git.armed.clear();
                        s.panel_action(json!({"action":"gitRevert","path":s.panel.git.path,"entry":s.panel.preview}))
                    }else{s.panel.git.armed="revert".into()}
                }))
            }
            code = code.child(tools.child(button(
                p,
                "行内评审",
                g.show_review_box,
                |s, tx| {
                    s.panel.git.show_review_box ^= true;
                    if s.panel.git.show_review_box {
                        tx.focus_when_shown("review-comment", false);
                    }
                },
            )).child(dock::control(
                p,
                "review-mark",
                if reviewed {
                    "已查看"
                } else {
                    "标记为已查看"
                },
                &g::CHECK,
                reviewed,
                |s, _| {
                    let g = &mut s.panel.git;
                    if !g.reviewed.remove(&g.path) {
                        g.reviewed.insert(g.path.clone());
                    }
                    if g.filter == 1 {
                        review_docs(s)
                    }
                },
            )));
            if let Some(qstrip) = review_queue_strip(s, p) {
                code = code.child(qstrip);
            }
            if g.show_review_box {
                code = code.child(inline_review_box(s, p));
            }
        }
        code = code.child(viewer(s, p))
    }
    let mut content = row().w_full().grow(1.).min_h(0.).shrink().child(code);
    if !g.hide_files {
        content = content
            .child(el().w(1.).h_full().fill(p.border_muted))
            .child(review_list(s, p, (width * 0.31).clamp(187., 295.)))
    }
    root.child(content)
}
pub(super) fn view(s: &Desktop, p: &Pal, width: f32) -> El {
    if s.panel.page == "panel/artifacts" {
        return review(s, p, width);
    }
    if s.panel.data["available"] == false {
        return col()
            .grow(1.)
            .w_full()
            .center()
            .gap(10.)
            .child(label("当前目录不是 Git 仓库", SMALL, p.faint))
            .child(button(p, "初始化仓库", true, |s, _| {
                mutation(s, "init", json!({}))
            }));
    }
    let w = (width * 0.36).clamp(184., 315.);
    let list = if s.panel.git.history {
        commits(s, p, w)
    } else {
        working(s, p, w)
    };
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .child(toolbar(s, p, width))
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .shrink()
                .child(list)
                .child(el().w(1.).h_full().fill(p.border_muted))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .h_full()
                        .clip_soft(0.)
                        .child(diff_pane(s, p, width - w)),
                ),
        )
}
