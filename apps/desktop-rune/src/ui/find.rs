//! Raycast-grade global Command Palette (`Ctrl+K`): quick commands + sessions + projects.

use super::*;
use crate::ui::session_timeline::preview::{
    detected_editors, open_folder_in_explorer, open_in_editor, open_terminal_in_dir,
};

pub fn search(s: &mut Desktop, tx: &mut Tx) {
    s.narrow_sidebar = false;
    s.picker = None;
    s.handoff.open = false;
    s.runner.open = false;
    s.attention_open = false;
    s.searching = true;
    s.search_cursor = 0;
    tx.focus("session-search", false);
    tx.animated();
}

fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    s.searching = false;
    s.search = TextEdit::new("");
    s.search_cursor = 0;
    tx.animated();
}

#[derive(Clone)]
enum HitKind {
    Session {
        id: String,
        status: String,
        worktree: bool,
        arena: bool,
        session_val: Value,
    },
    Project {
        id: String,
    },
    Command {
        id: &'static str,
        glyph: &'static Icon,
        shortcut: &'static str,
    },
}

struct Hit {
    title: String,
    detail: String,
    kind: HitKind,
}

fn active_dir(s: &Desktop) -> String {
    runner::working_dir(s)
}

fn attention_count(s: &Desktop) -> usize {
    sessions(&s.catalog)
        .filter(|v| {
            if v["id"] == s.session && s.timeline.is_some() {
                !items(&s.pending["approvals"]).is_empty()
                    || !items(&s.pending["questions"]).is_empty()
            } else {
                matches!(str_at(v, "status"), "waiting_approval" | "waiting_input")
            }
        })
        .count()
}

fn build_commands(s: &Desktop, q: &str) -> Vec<Hit> {
    let has_session = s.current().is_some();
    let dir = active_dir(s);
    let attn = attention_count(s);

    struct Spec {
        id: &'static str,
        title: String,
        detail: String,
        keywords: &'static str,
        glyph: &'static Icon,
        shortcut: &'static str,
        enabled: bool,
    }

    let mut specs: Vec<Spec> = vec![
        Spec {
            id: "cmd-new-task",
            title: "新建任务".into(),
            detail: "打开新任务界面".into(),
            keywords: "new task 新建任务 对话",
            glyph: &g::PLUS,
            shortcut: "Ctrl N",
            enabled: true,
        },
        Spec {
            id: "cmd-new-worktree",
            title: "新建独立 Git Worktree 会话".into(),
            detail: "在隔离分支中执行任务，不污染主工作区".into(),
            keywords: "worktree git branch 隔离 分支 新建",
            glyph: &g::GIT_BRANCH,
            shortcut: "",
            enabled: true,
        },
        Spec {
            id: "cmd-handoff",
            title: "换 Agent 无缝接力当前会话".into(),
            detail: "携带上下文与真实 Git 改动交接给另一个 Harness".into(),
            keywords: "handoff switch agent 接力 切换 交接",
            glyph: &g::ARROW_RIGHT_LEFT,
            shortcut: "",
            enabled: has_session && !s.team(),
        },
        Spec {
            id: "cmd-run-script",
            title: "运行项目测试 / 构建脚本".into(),
            detail: "一键执行脚本，失败后可直接把报错发给 Agent 修复".into(),
            keywords: "run test build script 运行 测试 构建 脚本 命令",
            glyph: &g::PLAY,
            shortcut: "",
            enabled: !dir.is_empty(),
        },
        Spec {
            id: "cmd-attention",
            title: format!("查看待处理会话 ({attn})"),
            detail: "直达正在等待审批或用户输入的后台会话".into(),
            keywords: "attention approval waiting 待处理 审批 等待",
            glyph: &g::BELL,
            shortcut: "",
            enabled: attn > 0,
        },
        Spec {
            id: "cmd-open-terminal",
            title: "在系统终端打开当前目录".into(),
            detail: dir.clone(),
            keywords: "terminal shell powershell wt 终端 命令行",
            glyph: &g::SQUARE_TERMINAL,
            shortcut: "",
            enabled: !dir.is_empty(),
        },
        Spec {
            id: "cmd-open-folder",
            title: "在资源管理器打开当前目录".into(),
            detail: dir.clone(),
            keywords: "folder explorer finder 文件夹 目录",
            glyph: &g::FOLDER_OPEN,
            shortcut: "",
            enabled: !dir.is_empty(),
        },
        Spec {
            id: "cmd-panel-git",
            title: "打开右侧 Git 源代码管理".into(),
            detail: "查看更改、暂存、提交、分支与 PR".into(),
            keywords: "git diff commit source control 源代码 变更",
            glyph: &g::GIT_BRANCH,
            shortcut: "G",
            enabled: has_session,
        },
        Spec {
            id: "cmd-panel-artifacts",
            title: "打开右侧文件更改审查".into(),
            detail: "逐行审阅 Agent 修改并添加批注".into(),
            keywords: "review artifacts diff 审查 更改 批注",
            glyph: &g::FILE_DIFF,
            shortcut: "D",
            enabled: has_session,
        },
        Spec {
            id: "cmd-panel-term",
            title: "打开内置终端面板".into(),
            detail: "查看实时终端与原生 CLI".into(),
            keywords: "builtin terminal 内置终端",
            glyph: &g::TERMINAL,
            shortcut: "T",
            enabled: has_session,
        },
        Spec {
            id: "cmd-toggle-theme",
            title: "切换深色 / 浅色外观".into(),
            detail: "立即切换工作台配色主题".into(),
            keywords: "theme dark light 主题 深色 浅色 外观",
            glyph: &g::SPARKLES,
            shortcut: "",
            enabled: true,
        },
        Spec {
            id: "cmd-export-session",
            title: "导出当前会话".into(),
            detail: "导出为便携 JSON 或 Markdown 文件".into(),
            keywords: "export 导出 会话 markdown json",
            glyph: &g::DOWNLOAD,
            shortcut: "",
            enabled: has_session,
        },
        Spec {
            id: "cmd-settings",
            title: "打开设置".into(),
            detail: "外观、字体、快捷键与诊断".into(),
            keywords: "settings preferences 设置 偏好",
            glyph: &g::SETTINGS,
            shortcut: "Ctrl ,",
            enabled: true,
        },
    ];

    if let Some((ed, _)) = detected_editors().first() {
        specs.insert(
            4,
            Spec {
                id: "cmd-open-ide",
                title: format!("在 {} 中打开当前项目", ed.name),
                detail: dir.clone(),
                keywords: "ide vscode cursor editor code 打开 编辑器",
                glyph: &g::CODE2,
                shortcut: "",
                enabled: !dir.is_empty(),
            },
        );
    }

    specs
        .into_iter()
        .filter(|sp| sp.enabled)
        .filter(|sp| {
            q.is_empty()
                || sp.title.to_lowercase().contains(q)
                || sp.detail.to_lowercase().contains(q)
                || sp.keywords.to_lowercase().contains(q)
        })
        .map(|sp| Hit {
            title: sp.title,
            detail: sp.detail,
            kind: HitKind::Command {
                id: sp.id,
                glyph: sp.glyph,
                shortcut: sp.shortcut,
            },
        })
        .collect()
}

fn results(s: &Desktop) -> Vec<Hit> {
    let raw = s.search.text.trim();
    let commands_only = raw.starts_with('>');
    let query = raw.trim_start_matches('>').trim().to_lowercase();

    let mut out = Vec::new();
    let cmds = build_commands(s, &query);
    if commands_only {
        return cmds;
    }

    // When query is empty, show top 6 most useful commands first, then recent sessions.
    if query.is_empty() {
        out.extend(cmds.into_iter().take(6));
    } else {
        out.extend(cmds);
    }

    let mut projects = Vec::new();
    for p in items(&s.catalog["projects"]) {
        let name = str_at(p, "name");
        let all = query.is_empty() || name.to_lowercase().contains(&query);
        if all {
            projects.push(Hit {
                title: name.to_owned(),
                detail: str_at(p, "rootPath").to_owned(),
                kind: HitKind::Project {
                    id: str_at(p, "id").to_owned(),
                },
            });
        }
        for entry in items(&p["sessions"]) {
            let title = str_at(entry, "title");
            if all || title.to_lowercase().contains(&query) {
                out.push(Hit {
                    title: if title.trim().is_empty() {
                        "新会话".into()
                    } else {
                        title.to_owned()
                    },
                    detail: name.to_owned(),
                    kind: HitKind::Session {
                        id: str_at(entry, "id").to_owned(),
                        status: str_at(entry, "status").to_owned(),
                        worktree: !str_at(entry, "worktreeBranch").is_empty(),
                        arena: !str_at(entry, "arenaGroupId").is_empty(),
                        session_val: entry.clone(),
                    },
                });
            }
        }
    }
    out.extend(projects);
    out
}

fn execute_command(s: &mut Desktop, id: &'static str, tx: &mut Tx) {
    match id {
        "cmd-new-task" => {
            s.workspace_mode = WorkspaceMode::Direct;
            new_task(s, tx);
        }
        "cmd-new-worktree" => {
            s.workspace_mode = WorkspaceMode::Worktree;
            new_task(s, tx);
        }
        "cmd-handoff" => handoff::open(s, tx),
        "cmd-run-script" => runner::open(s, tx),
        "cmd-attention" => {
            s.attention_open = true;
            tx.animated();
        }
        "cmd-open-ide" => {
            let dir = active_dir(s);
            if let Some((ed, bin)) = detected_editors().first()
                && !dir.is_empty()
            {
                open_in_editor(bin, &dir, None);
                s.flash_toast(format!("正在用 {} 打开目录", ed.name), "info", tx);
            }
        }
        "cmd-open-terminal" => {
            let dir = active_dir(s);
            if !dir.is_empty() {
                open_terminal_in_dir(&dir);
            }
        }
        "cmd-open-folder" => {
            let dir = active_dir(s);
            if !dir.is_empty() {
                open_folder_in_explorer(&dir);
            }
        }
        "cmd-panel-git" => dock::open(s, "panel/source-control"),
        "cmd-panel-artifacts" => dock::open(s, "panel/artifacts"),
        "cmd-panel-term" => dock::open(s, "panel/terminal"),
        "cmd-toggle-theme" => {
            let next_dark = !s.dark.unwrap_or(false);
            s.set_appearance(Some(next_dark), s.reduce_motion);
            s.flash_toast(
                if next_dark {
                    "已切换到深色外观"
                } else {
                    "已切换到浅色外观"
                },
                "info",
                tx,
            );
        }
        "cmd-export-session" => crate::session_port::export_session(s, tx),
        "cmd-settings" => s.navigate("settings", ""),
        _ => {}
    }
}

fn activate(s: &mut Desktop, kind: HitKind, tx: &mut Tx) {
    dismiss(s, tx);
    match kind {
        HitKind::Session { id, .. } => s.select(id),
        HitKind::Project { id } => s.navigate("project", &id),
        HitKind::Command { id, .. } => execute_command(s, id, tx),
    }
}

fn submit(s: &mut Desktop, tx: &mut Tx) {
    let hits = results(s);
    if let Some(hit) = hits.into_iter().nth(s.search_cursor) {
        activate(s, hit.kind, tx);
    } else if let Some(first) = results(s).into_iter().next() {
        activate(s, first.kind, tx);
    }
}

fn step(s: &mut Desktop, down: bool, tx: &mut Tx) {
    let count = results(s).len();
    if count == 0 {
        return;
    }
    s.search_cursor = if down {
        (s.search_cursor + 1) % count
    } else {
        (s.search_cursor + count - 1) % count
    };
    tx.scroll_into_view(format!("hit-{}", s.search_cursor));
}

pub(super) fn dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let hits = results(s);
    let field = panel_chrome::filter_field(
        p,
        "session-search",
        &s.search,
        "session-search-field",
        "搜索会话、项目，或输入 > 执行快捷命令…",
        |s: &mut Desktop| {
            s.search_cursor = 0;
            &mut s.search
        },
        submit,
        |s, tx| {
            s.search = TextEdit::new("");
            s.search_cursor = 0;
            tx.focus("session-search", false)
        },
        false,
        |s, ev, tx| {
            match ev.key {
                Key::Escape => dismiss(s, tx),
                Key::Up => step(s, false, tx),
                Key::Down => step(s, true, tx),
                _ => return false,
            }
            true
        },
    );

    let mut list = col().w_full().gap(3.);
    if hits.is_empty() {
        list = list.child(section(p, "没有匹配的命令、会话或项目"));
    }

    let mut last_group: Option<&'static str> = None;
    for (i, hit) in hits.into_iter().enumerate() {
        let group = match &hit.kind {
            HitKind::Command { .. } => "快捷命令",
            HitKind::Session { .. } => "会话",
            HitKind::Project { .. } => "项目",
        };
        if last_group != Some(group) {
            list = list.child(
                label(group, TextStyle::new(11., 580.).lh(16.), p.faint)
                    .px(10.)
                    .pt(if last_group.is_some() { 8. } else { 2. })
                    .pb(2.),
            );
            last_group = Some(group);
        }

        let selected = s.search_cursor == i;
        let lead = match &hit.kind {
            HitKind::Command { glyph, .. } => el()
                .size(26., 26.)
                .radius(7.)
                .center()
                .fill(p.info.alpha(if p.dark { 0.14 } else { 0.08 }))
                .child(icon(glyph, 13.5).color(p.info)),
            HitKind::Project { .. } => el()
                .size(26., 26.)
                .radius(7.)
                .center()
                .fill(p.text.alpha(0.05))
                .child(icon(&g::FOLDER, 14.).color(p.muted)),
            HitKind::Session { session_val, .. } => el()
                .size(26., 26.)
                .radius(7.)
                .center()
                .fill(p.text.alpha(0.04))
                .child(logo(s, p, session_val, 15.)),
        };

        let mut row_el = compact_option_row(
            p,
            format!("hit-{i}"),
            hit.title.clone(),
            selected,
            10.,
        )
        .h(48.)
        .radius(9.)
        .hover(p.hover)
        .child(lead)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(1.)
                .child(label(&hit.title, NAV, p.text))
                .child(label(&hit.detail, META, p.faint)),
        );

        match &hit.kind {
            HitKind::Command { shortcut, .. } if !shortcut.is_empty() => {
                row_el = row_el.child(
                    label(shortcut, TextStyle::new(10.5, 520.).lh(14.), p.faint)
                        .px(6.)
                        .py(2.)
                        .radius(5.)
                        .border(1., p.border_muted)
                        .fill(p.text.alpha(0.03)),
                );
            }
            HitKind::Session {
                status,
                worktree,
                arena,
                ..
            } => {
                if *arena {
                    row_el = row_el.child(
                        icon(&g::LAYERS, 12.)
                            .color(Color::srgb(if p.dark { 0x818cf8 } else { 0x4f46e5 })),
                    );
                } else if *worktree {
                    row_el = row_el.child(icon(&g::GIT_BRANCH, 12.).color(p.success));
                }
                let (st_text, st_color) = state(status, p);
                if matches!(st_text, "运行中" | "待处理" | "失败") {
                    row_el = row_el.child(
                        label(st_text, META, st_color)
                            .px(6.)
                            .py(2.)
                            .radius(5.)
                            .fill(st_color.alpha(if p.dark { 0.16 } else { 0.10 })),
                    );
                }
            }
            _ => {}
        }

        let kind_click = hit.kind;
        list = list.child(row_el.on_press(move |s: &mut Desktop, tx: &mut Tx| {
            activate(s, kind_click.clone(), tx);
        }));
    }

    let width = (w - 40.).clamp(220., 660.);
    let height = (h * 0.52).clamp(160., 440.);
    let scroll = opencode_ui::dialog::compact_listbox_scroll::<Desktop>(
        "search-results",
        "命令面板",
        p,
        height,
        list,
    );
    let footer_bg = if p.dark {
        Color::WHITE.alpha(0.02)
    } else {
        Color::srgb(0xf8fafc)
    };
    let card = col()
        .key("search-dialog")
        .role("dialog")
        .label("万能命令面板")
        .absolute((w - width) * 0.5, (h * 0.11).max(20.))
        .w(width)
        .clip_soft(0.)
        .fill(p.layer1)
        .radius(16.)
        .border(1., if p.dark { Color::WHITE.alpha(0.11) } else { p.border })
        .box_shadow(shadow(p, 24., 68., 0.18, 0.60))
        .child(el().w_full().px(14.).pt(14.).pb(10.).child(field))
        .child(rune::hairline(p.border_muted).w_full())
        .child(el().w_full().px(10.).py(8.).child(scroll))
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .w_full()
                .px(16.)
                .py(9.)
                .center_y()
                .gap(14.)
                .fill(footer_bg)
                .child(label("↑↓ 选择", META, p.faint))
                .child(label("Enter 执行", META, p.faint))
                .child(label("> 仅搜命令", META, p.faint))
                .child(space())
                .child(label("Esc 关闭", META, p.faint)),
        )
        .modal_tx(true, dismiss)
        .transition(opencode_ui::dialog::transition());

    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(dismiss),
        card,
    ]
}

#[test]
fn search_selects_the_highlighted_session_and_keeps_the_rail_collapsed() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[
        {"name":"Nautilo","id":"p","sessions":[{"id":"s","title":"A"},{"id":"two","title":"B"}]}]}}),
        true,
    );
    s.sidebar = false;
    let mut tx = Tx::default();
    search(&mut s, &mut tx);
    s.search = TextEdit::new("NAUTI");
    assert_eq!(results(&s).len(), 3);
    step(&mut s, true, &mut tx);
    submit(&mut s, &mut tx);
    assert!(!s.searching && !s.sidebar);
    assert_eq!(s.session, "two");
    assert!(s.search.text.is_empty());
}

#[test]
fn command_palette_supports_prefix_and_worktree_action() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{
            "projects":[{"name":"Nautilo","id":"p","rootPath":"C:/demo","sessions":[{"id":"s","projectId":"p","title":"A","agentInstanceId":"a1","directAgent":true}]}],
            "agents":[{"id":"a1","displayName":"Codex","providerId":"codex","enabled":true}]
        }}),
        true,
    );
    let mut tx = Tx::default();
    search(&mut s, &mut tx);
    s.search = TextEdit::new("> worktree");
    let hits = results(&s);
    assert_eq!(hits.len(), 1);
    submit(&mut s, &mut tx);
    assert_eq!(s.workspace_mode, WorkspaceMode::Worktree);
    assert!(s.new_project.is_some());
}
