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
    remote: usize,
    branch_name: Option<TextEdit>,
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
    if key != "file" && key != "git-message" {
        v = v
            .single_line()
            .on_submit(move |s: &mut Desktop, _: &mut Tx| match key {
                "branch" => branch(s),
                "history" => history(s, false),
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
    } else if key == "git-message" {
        box_el = box_el.w_full().h(63.).py(7.)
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
        body = body.child(sub)
    }
    if s.panel.preview.is_null() {
        return body.child(empty(p, "正在读取差异…"));
    }
    body.child(viewer(s, p))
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
            code = code.child(tools.child(dock::control(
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
            )))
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
