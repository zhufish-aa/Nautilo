//! Rust counterparts of SessionWorkbench's header and SessionSideDock.
use super::*;
use rune::{Beat, Easing};

const HEADER: f32 = 46.;
const TOOL_IN: &[Beat] = &[
    Beat::new(0.).translate(14., 0.).opacity(0.),
    Beat::new(0.18).easing(motion::OUT),
];
const OVERVIEW_IN: &[Beat] = &[
    Beat::new(0.).translate(0., -6.).opacity(0.).scale(0.97),
    Beat::new(0.16).easing(motion::OUT),
];
const BREATHE: &[Beat] = &[
    Beat::new(0.).opacity(0.4),
    Beat::new(0.9),
    Beat::new(1.8).opacity(0.4),
];
const WAIT: &[Beat] = &[
    Beat::new(0.).opacity(0.4),
    Beat::new(1.2),
    Beat::new(2.4).opacity(0.4),
];
const GLIDE: &[Beat] = &[
    Beat::new(0.).translate(-120., 0.).opacity(0.),
    Beat::new(0.336).translate(-103., 0.).opacity(0.95),
    Beat::new(2.464)
        .translate(318., 0.)
        .opacity(0.95)
        .easing(Easing::cubic(0.4, 0., 0.2, 1.)),
    Beat::new(2.8).translate(340., 0.).opacity(0.),
];

struct Tool {
    page: &'static str,
    name: &'static str,
    description: &'static str,
    key: &'static str,
    icon: &'static Icon,
}
const TOOLS: &[Tool] = &[
    Tool {
        page: "panel/artifacts",
        name: "审查 · 文件更改",
        description: "逐行审阅会话修改、切换合并/并排对比并撤回",
        key: "D",
        icon: &g::FILE_DIFF,
    },
    Tool {
        page: "panel/source-control",
        name: "Git",
        description: "查看工作区 Git 变更、暂存、提交与分支历史",
        key: "G",
        icon: &g::GIT_BRANCH,
    },
    Tool {
        page: "panel/terminal",
        name: "终端",
        description: "交互式终端、原生 CLI 接管与实时运行日志",
        key: "T",
        icon: &g::SQUARE_TERMINAL,
    },
    Tool {
        page: "panel/tools",
        name: "本次会话工具",
        description: "查看已实际调用、原生加载及已传入的 MCP / 工具清单",
        key: "M",
        icon: &g::WRENCH,
    },
    Tool {
        page: "panel/agents",
        name: "子会话",
        description: "追踪主会话与并行派发的子 Agent 会话谱系",
        key: "A",
        icon: &g::USERS,
    },
    Tool {
        page: "panel/workflow",
        name: "工作流",
        description: "查看当前会话触发的工作流节点进度与执行记录",
        key: "W",
        icon: &g::WORKFLOW,
    },
    Tool {
        page: "panel/browser",
        name: "浏览器",
        description: "内置可视化浏览器预览、元素拾取与页面诊断",
        key: "B",
        icon: &g::GLOBE,
    },
    Tool {
        page: "panel/dag",
        name: "任务依赖",
        description: "可视化查看团队协作任务依赖拓扑与状态",
        key: "P",
        icon: &g::GIT_FORK,
    },
    Tool {
        page: "panel/preview",
        name: "文件预览",
        description: "语法高亮代码、Markdown、CSV 表格与本地文件预览",
        key: "V",
        icon: &g::FILE_CODE2,
    },
];
pub(crate) fn is_tool(page: &str) -> bool {
    TOOLS.iter().any(|v| v.page == page)
}
fn available(s: &Desktop) -> impl Iterator<Item = &'static Tool> + '_ {
    let current = s.current().unwrap_or(&Value::Null);
    TOOLS.iter().filter(move |v| match v.page {
        "panel/workflow" => {
            !current["parentSessionId"].is_string() || s.dock.tabs.contains(&v.page)
        }
        "panel/dag" => !items(&s.pending["tasks"]).is_empty() || s.dock.tabs.contains(&v.page),
        "panel/preview" => s.timeline_ui.file_preview.is_some() || s.dock.tabs.contains(&v.page),
        _ => true,
    })
}
#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    pub overview: bool,
    pub launcher: bool,
    pub inspector: bool,
    pub details: inspector::State,
    pub goals: bool,
    pub max: bool,
    pub width: Option<f32>,
    tabs: Vec<&'static str>,
    saved: HashMap<String, panels::Panel>,
    query: Option<TextEdit>,
}
impl State {
    pub fn reset(&mut self) {
        *self = Self {
            width: self.width,
            inspector: self.inspector,
            ..Default::default()
        }
    }
    pub fn size(&self, available: f32) -> f32 {
        if !self.open {
            0.
        } else if self.max {
            available
        } else {
            self.width
                .unwrap_or_else(|| (available * 0.46).clamp(380., 560.))
                .clamp(360., (available - 380.).max(400.))
                .min(available)
        }
    }
}
pub(crate) fn open(s: &mut Desktop, page: &str) {
    let Some(tool) = TOOLS.iter().find(|v| v.page == page) else {
        return;
    };
    if page == "panel/browser" {
        let id = s.browser.bind(&s.session);
        s.browser.restore_dock(id);
    }
    s.dock.open = true;
    s.dock.launcher = false;
    s.dock.overview = false;
    if !s.dock.tabs.contains(&tool.page) {
        s.dock.tabs.push(tool.page)
    }
    if s.panel.page == page {
        return;
    }
    let serial = s.panel.serial;
    if is_tool(&s.panel.page) {
        s.dock
            .saved
            .insert(s.panel.page.clone(), std::mem::take(&mut s.panel));
    }
    if page == "panel/preview" {
        s.panel.serial = serial + 1;
        s.panel.page = "panel/preview".to_owned();
        s.panel.error.clear();
        return;
    }
    if let Some(saved) = s.dock.saved.remove(page) {
        s.panel = saved;
        s.panel.serial = serial;
        reload(s);
    } else {
        s.panel.serial = serial;
        s.load_panel(page, "")
    }
}
pub(crate) fn reload(s: &mut Desktop) {
    if s.requests.values().any(|t| {
        t.epoch == s.epoch && matches!(t.action,Action::PanelAction(n) if n==s.panel.serial)
    }) {
        return;
    }
    if matches!(s.panel.page.as_str(), "panel/browser" | "panel/preview") {
        s.panel.serial += 1;
        return;
    }
    s.panel.serial += 1;
    s.panel.error.clear();
    s.command(
        Action::Panel(s.panel.serial),
        "panel",
        json!({"page":s.panel.page,"projectId":s.panel.project}),
    )
}
pub(crate) fn set_inspector(s: &mut Desktop, open: bool) {
    s.dock.inspector = open;
    if open {
        inspector::refresh(s, false)
    }
    s.save_dimensions();
}
fn toggle_inspector(s: &mut Desktop, _: &mut Tx) {
    set_inspector(s, !s.dock.inspector)
}
fn hide(s: &mut Desktop) {
    s.dock.open = false;
    s.dock.overview = false;
    s.dock.max = false
}
fn show_launcher(s: &mut Desktop, tx: &mut Tx) {
    s.dock.open = true;
    s.dock.launcher = true;
    s.dock.overview = false;
    s.dock.query = Some(TextEdit::new(""));
    tx.focus_when_shown("dock-search", false)
}
fn toggle(s: &mut Desktop, tx: &mut Tx) {
    if s.dock.open {
        hide(s)
    } else if s.dock.tabs.is_empty() {
        show_launcher(s, tx)
    } else if s.dock.launcher {
        open(s, s.dock.tabs[0])
    } else {
        s.dock.open = true
    }
}
pub(crate) fn close_tab(s: &mut Desktop, page: &str) {
    let Some(i) = s.dock.tabs.iter().position(|v| *v == page) else {
        return;
    };
    s.dock.tabs.remove(i);
    s.dock.saved.remove(page);
    if page == "panel/preview" {
        s.timeline_ui.close_file_preview();
    }
    if s.dock.tabs.is_empty() {
        hide(s);
        s.dock.launcher = true;
        s.panel.message = None;
        s.close_panel();
    } else if s.panel.page == page {
        let launcher = s.dock.launcher;
        s.close_panel();
        s.panel.message = None;
        open(s, s.dock.tabs[i.min(s.dock.tabs.len() - 1)]);
        s.dock.launcher = launcher;
    }
}
fn folder(s: &mut Desktop, tx: &mut Tx) {
    if let Some(p) = project(s) {
        let path = std::path::Path::new(str_at(p, "rootPath"));
        if !path.is_absolute() || !path.is_dir() {
            s.error = "项目文件夹不可用".into()
        } else if let Err(e) = tx.open_path(path) {
            s.error = e.to_string()
        }
    }
}
fn dismiss(s: &mut Desktop, _: &mut Tx) {
    s.dock.overview = false
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.searching
        || s.picker.is_some()
        || s.current().is_none()
        || (!s.panel.page.is_empty() && !is_tool(&s.panel.page))
    {
        return false;
    }
    if ev.key == Key::Escape {
        if s.dock.overview {
            s.dock.overview = false
        } else if s.dock.inspector {
            set_inspector(s, false)
        } else if s.dock.goals {
            s.dock.goals = false
        } else if s.dock.open {
            hide(s)
        } else {
            return false;
        }
        return true;
    }
    if s.dock.overview
        || ev.mods.ctrl
        || ev.mods.cmd
        || ev.mods.alt
        || ev.mods.shift
        || tx.text_focused()
    {
        return false;
    }
    let Key::Text(key) = &ev.key else {
        return false;
    };
    let key = key.to_ascii_uppercase();
    match key.as_str() {
        "F" => folder(s, tx),
        "C" => toggle_inspector(s, tx),
        "L" if !s.timeline.as_ref().is_none_or(|t| t.todos.is_empty()) => {
            s.dock.goals = !s.dock.goals
        }
        key => {
            let Some(page) = available(s)
                .find(|t| t.key == key || key == "I" && t.key == "M")
                .map(|t| t.page)
            else {
                return false;
            };
            if s.dock.open && !s.dock.launcher && s.panel.page == page {
                hide(s)
            } else {
                open(s, page)
            }
        }
    }
    true
}
pub(super) fn control(
    p: &Pal,
    key: &str,
    title: &str,
    glyph: &'static Icon,
    active: bool,
    act: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let b = row()
        .key(key.to_owned())
        .role("button")
        .focusable(true)
        .label(title.to_owned())
        .help(title.to_owned())
        .size(26., 26.)
        .center()
        .radius(7.)
        .border(1., Color::TRANSPARENT)
        .hover(p.text.alpha(0.05))
        .hover_border(p.border)
        .child(
            icon(glyph, if key == "inspect" { 13. } else { 14. }).color(if active {
                p.info
            } else {
                p.muted
            }),
        )
        .on_press(act);
    if active {
        b.fill(p.info.alpha(0.13)).border(1., p.info.alpha(0.42))
    } else {
        b
    }
}
fn badge(p: &Pal, n: usize) -> El {
    row()
        .pin(None, Some(-3.), Some(-3.), None)
        .h(14.)
        .min_w(14.)
        .px(3.)
        .radius(7.)
        .center()
        .fill(p.info)
        .child(label(
            &n.to_string(),
            TextStyle::new(9., 600.).lh(12.),
            Color::WHITE,
        ))
}
pub(super) fn usage(s: &Desktop) -> Option<(u64, u64, f64)> {
    let value = &s.pending["context"];
    let used = value["contextUsed"].as_u64()?;
    let limit = value["contextWindow"]
        .as_u64()
        .or_else(|| models::current_model(s)?["contextWindow"].as_u64())
        .filter(|n| *n > 0)?;
    Some((used, limit, (100. * used as f64 / limit as f64).min(100.)))
}
fn controls(s: &Desktop, p: &Pal) -> El {
    let percent = usage(s).map(|(_, _, v)| v);
    let tag = percent
        .map(|n| format!("{}%", n.round() as u32))
        .unwrap_or_else(|| "检查器".into());
    let mut inspect = control(
        p,
        "inspect",
        "会话检查器 (C)",
        &g::CHART_NO_AXES_COLUMN,
        s.dock.inspector,
        toggle_inspector,
    )
    .w(13.
        + 5.
        + 20.
        + if percent.is_some() {
            tag.len() as f32 * 7.6
        } else {
            36.
        })
    .gap(5.)
    .px(8.)
    .child(label(
        &tag,
        TextStyle::new(11.5, 500.).lh(17.),
        if percent.is_some_and(|n| n >= 75.) {
            p.warning
        } else if s.dock.inspector {
            p.info
        } else {
            p.muted
        },
    ));
    if !s.dock.inspector {
        inspect = inspect.border(1., p.border).fill(p.text.alpha(0.03))
    }
    let mut group = row()
        .key("dock-header-controls")
        .center_y()
        .gap(5.)
        .child(
            tactile(
                row()
                    .key("header-run-script")
                    .role("button")
                    .focusable(true)
                    .label("运行项目脚本")
                    .help("一键运行构建/测试脚本，报错可直接发给 Agent 修复")
                    .h(26.)
                    .px(8.)
                    .gap(4.)
                    .radius(7.)
                    .center_y()
                    .border(
                        1.,
                        if s.runner.running_cmd.is_some() {
                            p.info.alpha(0.45)
                        } else {
                            p.border
                        },
                    )
                    .fill(if s.runner.running_cmd.is_some() {
                        p.info.alpha(0.13)
                    } else {
                        p.text.alpha(0.03)
                    })
                    .hover(p.hover),
            )
            .child(
                icon(
                    if s.runner.running_cmd.is_some() {
                        &g::LOADER_CIRCLE
                    } else {
                        &g::PLAY
                    },
                    12.,
                )
                .color(if s.runner.running_cmd.is_some() {
                    p.info
                } else {
                    p.success
                }),
            )
            .child(label(
                if s.runner.running_cmd.is_some() {
                    "运行中"
                } else {
                    "运行"
                },
                TextStyle::new(11.5, 540.).lh(16.),
                if s.runner.running_cmd.is_some() {
                    p.info
                } else {
                    p.text
                },
            ))
            .on_press(runner::toggle),
        )
        .child(control(
            p,
            "session-find",
            "在当前会话中搜索 (Ctrl+F)",
            &g::SEARCH,
            s.timeline_ui.search_open,
            |s, tx| {
                if s.timeline_ui.search_open {
                    s.timeline_ui.close_search();
                } else {
                    s.timeline_ui.open_search();
                    s.timeline_ui.recompute_search(s.timeline.as_ref());
                    tx.focus("timeline-find-input", true);
                }
            },
        ))
        .child(control(
            p,
            "session-export",
            "导出会话 (.nautilo-session.json / .md)",
            &g::DOWNLOAD,
            false,
            |s, tx| crate::session_port::export_session(s, tx),
        ))
        .child(control(
            p,
            "session-import",
            "导入外部会话迁移上下文",
            &g::UPLOAD,
            false,
            |s, tx| crate::session_port::import_session(s, tx),
        ))
        .child(inspect);
    if let Some(t) = s.timeline.as_ref().filter(|t| !t.todos.is_empty()) {
        let n = t.todos.iter().filter(|(_, done)| !*done).count();
        group = group.child(
            control(
                p,
                "goals",
                "会话目标 (L)",
                &g::LIST_CHECKS,
                s.dock.goals,
                |s, _| s.dock.goals = !s.dock.goals,
            )
            .children((n > 0).then(|| badge(p, n))),
        )
    }
    let mut grid = control(
        p,
        "workspace-panels",
        "工作区面板 · 快速打开",
        &g::LAYOUT_GRID,
        s.dock.overview,
        |s, _| s.dock.overview = !s.dock.overview,
    );
    if available(s).any(|v| tone(s, p, v).is_some()) {
        grid = grid.child(el().size(6., 6.).radius(3.).fill(p.info).pin(
            None,
            Some(2.),
            Some(2.),
            None,
        ))
    }
    group.child(grid).child(
        control(
            p,
            "toggle-dock",
            if s.dock.open {
                "收起右侧工作区"
            } else {
                "展开右侧工作区"
            },
            &g::PANEL_RIGHT,
            s.dock.open,
            toggle,
        )
        .children((!s.dock.open && !s.dock.tabs.is_empty()).then(|| badge(p, s.dock.tabs.len()))),
    )
}
pub(super) fn header(s: &Desktop, p: &Pal, small: bool, bar: El) -> El {
    let Some(c) = s.current() else { return bar };
    let parent = str_at(c, "parentSessionId").to_owned();
    let mut left = row()
        .key("session-header-left")
        .min_w(0.)
        .shrink()
        .grow(1.)
        .center_y()
        .gap(8.);
    if !parent.is_empty() {
        left = left.child(
            row()
                .key("parent-session")
                .role("button")
                .focusable(true)
                .h(24.)
                .gap(4.)
                .pl(6.)
                .pr(8.)
                .center_y()
                .radius(7.)
                .border(1., p.border)
                .fill(p.text.alpha(0.03))
                .hover(p.info.alpha(0.1))
                .hover_border(p.info.alpha(0.4))
                .child(icon(&ic::ARROW_LEFT, 12.).color(p.muted))
                .child(label("主会话", SMALL, p.muted))
                .on_press(move |s: &mut Desktop, _: &mut Tx| s.select(parent.clone())),
        );
    }
    let root = project(s).map(|v| str_at(v, "rootPath")).unwrap_or("");
    let mut right = row().gap(8.).center_y();
    if let Some(project) = project(s) {
        let name = str_at(project, "name");
        if !small {
            left = left
                .child(
                    row()
                        .key("session-header-project")
                        .role("button")
                        .focusable(true)
                        .label(name.to_owned())
                        .help(root.to_owned())
                        .h(24.)
                        .gap(5.)
                        .max_w(130.)
                        .min_w(0.)
                        .shrink()
                        .px(7.)
                        .center_y()
                        .radius(6.)
                        .hover(p.hover)
                        .child(icon(&g::FOLDER, 12.).color(p.faint))
                        .child(label(name, SMALL, p.faint))
                        .on_press(folder),
                )
                .child(label("/", SMALL, p.faint.alpha(0.4)));
        }
        if !root.is_empty() {
            right = right.child(
                row()
                    .key("open-folder")
                    .role("button")
                    .focusable(true)
                    .label("打开项目文件夹")
                    .help(format!("{name} · {root}"))
                    .size(28., 28.)
                    .radius(6.)
                    .hover(p.hover)
                    .center()
                    .child(icon(&g::FOLDER_OPEN, 15.).color(p.muted))
                    .on_press(folder),
            )
        }
    }
    let name = str_at(c, "title").trim();
    let target = agent(s).map(|a| str_at(a, "displayName")).unwrap_or("");
    let repeated = !name.is_empty() && str_at(c, "taskDescription").starts_with(name);
    let title = if repeated {
        target
    } else if name.is_empty() {
        "新会话"
    } else {
        name
    };
    left = left.child(
        label(
            title,
            TextStyle::new(13.5, 600.).lh(20.).tracking(-0.135),
            p.text,
        )
        .help(format!("{} · {root} · {target}", project_name(s))),
    );
    if !repeated && !target.is_empty() {
        let mut chip = row()
            .key("session-header-harness")
            .max_w(210.)
            .min_w(0.)
            .shrink()
            .h(24.)
            .pl(6.)
            .pr(8.)
            .gap(6.)
            .center_y()
            .radius(12.)
            .border(1., p.border)
            .fill(if p.dark {
                Color::WHITE.alpha(0.035)
            } else {
                p.layer2
            })
            .help("会话 Agent 已固定；账号、供应商和模型可在下方选择，下一轮生效。")
            .child(logo(s, p, c, 14.))
            .child(label(target, TextStyle::new(11.5, 500.).lh(17.), p.muted));
        if !small && !str_at(c, "model").is_empty() {
            chip = chip.child(
                label(
                    &format!("· {}", c["model"].as_str().unwrap_or("")),
                    META,
                    p.faint,
                )
                .help(str_at(c, "model").to_owned()),
            )
        }
        if s.busy() {
            chip = chip.child(
                el().size(5.5, 5.5)
                    .radius(3.)
                    .fill(p.info)
                    .sequence(Sequence::new(BREATHE).repeating().fps(24.)),
            )
        }
        left = left.child(chip);
        if !s.team() {
            left = left.child(
                tactile(
                    row()
                        .key("header-handoff-btn")
                        .role("button")
                        .focusable(true)
                        .label("换 Agent 接力")
                        .help("携带上下文与 Git 改动，无缝接力给其他 Agent 继续干")
                        .h(24.)
                        .px(8.)
                        .gap(4.)
                        .radius(12.)
                        .center_y()
                        .border(1., p.border_muted)
                        .fill(p.text.alpha(if p.dark { 0.03 } else { 0.022 }))
                        .hover(p.hover)
                        .hover_border(p.info.alpha(0.36)),
                )
                .child(icon(&g::ARROW_RIGHT_LEFT, 11.5).color(p.muted))
                .children((!small).then(|| label("接力", TextStyle::new(11., 500.).lh(15.), p.muted)))
                .on_press(handoff::open),
            );
        }
    }
    let waiting = c["status"] == "waiting_approval" || !items(&s.pending["approvals"]).is_empty();
    if waiting || c["status"] == "failed" {
        let (title, ink) = if waiting {
            ("等待审批", p.warning)
        } else {
            ("失败", p.danger)
        };
        left = left.child(
            label(title, SMALL, ink)
                .px(6.)
                .py(2.)
                .radius(6.)
                .fill(ink.alpha(0.09)),
        )
    }
    let mut bar = bar.child(left).child(right.child(controls(s, p))).child(
        el().pin(Some(0.), None, Some(0.), Some(0.))
            .h(1.)
            .fill(p.border_muted)
            .inert(),
    );
    if waiting || s.busy() {
        let color = if waiting { p.warning } else { p.info };
        let mut light = el()
            .h(1.5)
            .w_frac(if waiting { 1. } else { 0.34 })
            .linear_gradient(
                90_f32.to_radians(),
                [
                    (0., color.alpha(0.)),
                    (0.4, color.alpha(0.72)),
                    (0.5, if waiting { color } else { Color::WHITE }),
                    (0.6, color.alpha(0.72)),
                    (1., color.alpha(0.)),
                ],
            );
        if !s.reduce_motion {
            light = light.sequence(
                Sequence::new(if waiting { WAIT } else { GLIDE })
                    .repeating()
                    .fps(30.),
            )
        }
        bar = bar.child(
            row()
                .key("session-header-runline")
                .pin(Some(0.), None, Some(0.), Some(0.))
                .clip_soft(0.)
                .h(1.5)
                .child(light)
                .inert(),
        );
    }
    bar
}
fn tone(s: &Desktop, p: &Pal, t: &Tool) -> Option<Color> {
    let panel = if s.panel.page == t.page {
        Some(&s.panel)
    } else {
        s.dock.saved.get(t.page)
    };
    let data = panel.map(|p| &p.data).unwrap_or(&Value::Null);
    match t.page {
        "panel/agents"
            if sessions(&s.catalog)
                .any(|v| v["parentSessionId"] == s.session && v["status"] == "running") =>
        {
            Some(p.info)
        }
        "panel/source-control" if !items(&data["changes"]).is_empty() => Some(p.warning),
        "panel/terminal" if items(&data["items"]).iter().any(|v| v["exited"] != true) => {
            Some(p.success)
        }
        _ => None,
    }
}
fn indicator(s: &Desktop, p: &Pal, t: &Tool) -> Option<El> {
    let count = match t.page {
        "panel/dag" => items(&s.pending["tasks"]).len(),
        "panel/artifacts" => {
            let panel = if s.panel.page == t.page {
                Some(&s.panel)
            } else {
                s.dock.saved.get(t.page)
            };
            panel.map(|v| items(&v.data["files"]).len()).unwrap_or(0)
        }
        _ => 0,
    };
    if count > 0 {
        let name = if count > 99 {
            "99+".into()
        } else {
            count.to_string()
        };
        return Some(
            label(&name, META, p.info)
                .px(5.)
                .radius(6.)
                .fill(p.info.alpha(0.1)),
        );
    }
    tone(s, p, t).map(|color| el().size(6., 6.).radius(3.).fill(color))
}
fn shortcut(p: &Pal, t: &Tool) -> El {
    row()
        .center()
        .min_w(18.)
        .h(18.)
        .px(4.)
        .radius(4.)
        .fill(p.text.alpha(0.04))
        .border(1., p.border)
        .child(label(t.key, TextStyle::new(10., 500.).lh(16.), p.faint))
}
pub(super) fn overview(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let [x, y, aw, ah] = rune::memo::layout("workspace-panels").unwrap_or([w - 84., 40., 26., 26.]);
    let width = (w - 24.).min(272.);
    let top = y + ah + 8.;
    let left = (x + aw - width).clamp(12., (w - 12. - width).max(12.));
    let mut list = col().w_full().gap(2.);
    for t in available(s) {
        list = list.child(
            row()
                .key(format!("overview-{}", t.key))
                .role("menuitem")
                .label(t.name)
                .help(t.description)
                .focusable(true)
                .w_full()
                .h(32.)
                .gap(9.)
                .px(9.)
                .radius(8.)
                .center_y()
                .hover(p.hover)
                .child(icon(t.icon, 14.).color(p.faint))
                .child(label(t.name, TextStyle::new(12.5, 500.).lh(18.), p.muted))
                .child(space())
                .children(indicator(s, p, t))
                .child(shortcut(p, t))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    open(s, t.page);
                    tx.scroll_into_view(t.page)
                }),
        );
    }
    let scroll = scroller("overview-scroll").build::<Desktop>(
        p,
        col()
            .w_full()
            .max_h((h - top - 64.).max(48.))
            .min_h(0.)
            .shrink(),
        list,
    );
    let menu = col()
        .key("dock-overview-popover")
        .role("menu")
        .label("工作区面板")
        .w(width)
        .absolute(left, top)
        .padding(6.)
        .radius(13.)
        .fill(if p.dark {
            Color::srgb(0x0e1118).alpha(0.97)
        } else {
            Color::WHITE.alpha(0.97)
        })
        .border(1., p.text.alpha(0.12))
        .box_shadow(shadow(p, 18., 48., 0.16, 0.54))
        .child(
            row()
                .w_full()
                .px(9.)
                .pt(5.)
                .pb(7.)
                .center_y()
                .child(label(
                    "工作区面板",
                    TextStyle::new(12., 600.).lh(18.),
                    p.text,
                ))
                .child(space())
                .child(label("在右侧多窗口打开", META, p.faint)),
        )
        .child(rune::hairline(p.border).w_full().mb(4.))
        .child(scroll)
        .sequence(Sequence::new(OVERVIEW_IN).release())
        .modal_tx(true, dismiss);
    [
        el().key("dismiss-overview")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(dismiss),
        menu,
    ]
}
fn hits(s: &Desktop) -> impl Iterator<Item = &'static Tool> + '_ {
    let needle = s
        .dock
        .query
        .as_ref()
        .map(|q| q.text.trim().to_lowercase())
        .unwrap_or_default();
    available(s).filter(move |t| {
        needle.is_empty()
            || format!("{} {} {}", t.name, t.description, t.page)
                .to_lowercase()
                .contains(&needle)
    })
}
fn launch(s: &mut Desktop, _: &mut Tx) {
    let first = hits(s).next().map(|t| t.page);
    if let Some(page) = first {
        open(s, page)
    }
}
fn launcher(s: &Desktop, p: &Pal) -> El {
    let empty = TextEdit::new("");
    let query = s.dock.query.as_ref().unwrap_or(&empty);
    let input = opencode_ui::style::field(query, NAV)
        .key("dock-search")
        .label("搜索面板")
        .single_line()
        .spellcheck(false)
        .placeholder("搜索面板或选择要打开的工作区工具…", p.faint)
        .selection_style(p.field_selection)
        .color(p.text)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .on_edit(|s: &mut Desktop| s.dock.query.get_or_insert_with(|| TextEdit::new("")))
        .on_submit(launch);
    let search = row()
        .w_full()
        .center_y()
        .px(14.)
        .h(40.)
        .gap(10.)
        .radius(20.)
        .border(1., p.info.alpha(0.45))
        .box_shadow(Shadow {
            spread: 3.,
            color: p.info.alpha(0.12),
            ..Default::default()
        })
        .fill(if p.dark {
            Color::srgb(0x0e1118)
        } else {
            p.layer1
        })
        .child(icon(&g::SEARCH, 14.).color(p.faint))
        .child(input)
        .children((!query.text.is_empty()).then(|| {
            control(p, "clear-dock", "清空", &g::X, false, |s, tx| {
                show_launcher(s, tx)
            })
        }));
    let mut rows = col().gap(3.).w_full();
    for t in hits(s) {
        rows = rows.child(
            row()
                .key(format!("launch-{}", t.key))
                .role("button")
                .focusable(true)
                .label(t.name)
                .w_full()
                .py(9.)
                .gap(11.)
                .px(11.)
                .border(1., Color::TRANSPARENT)
                .hover_border(p.border_muted)
                .hover_motion(ease(0.14), ease(0.14))
                .radius(10.)
                .center_y()
                .hover(p.hover)
                .child(
                    row()
                        .size(30., 30.)
                        .center()
                        .radius(8.)
                        .border(1., p.border_muted)
                        .fill(p.text.alpha(0.03))
                        .child(icon(t.icon, 15.).color(p.muted)),
                )
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .gap(1.)
                        .child(label(t.name, TextStyle::new(13., 550.).lh(20.), p.text))
                        .child(
                            label(t.description, TextStyle::new(11., 400.).lh(16.5), p.faint)
                                .help(t.description),
                        ),
                )
                .children(s.dock.tabs.contains(&t.page).then(|| {
                    label("已打开", META, p.info)
                        .px(6.)
                        .py(1.)
                        .radius(10.)
                        .fill(p.info.alpha(0.12))
                }))
                .child(shortcut(p, t))
                .on_press(move |s: &mut Desktop, _: &mut Tx| open(s, t.page)),
        )
    }
    if hits(s).next().is_none() {
        rows = rows.child(section(p, "没有匹配的面板"))
    }
    let body = row().w_full().pt(44.).px(24.).pb(32.).center().child(
        col()
            .max_w(460.)
            .w_full()
            .gap(14.)
            .child(search)
            .child(rows),
    );
    scroller("dock-launcher").build::<Desktop>(p, col().grow(1.).w_full().min_h(0.).shrink(), body)
}
pub(super) fn view(s: &Desktop, p: &Pal, width: f32, available: f32, scale: f32) -> El {
    let mut tabs = row().center_y().h(34.).gap(3.);
    for page in s.dock.tabs.iter().copied() {
        let Some(t) = TOOLS.iter().find(|t| t.page == page) else {
            continue;
        };
        let active = s.panel.page == page && !s.dock.launcher;
        let mut item = row()
            .key(page)
            .h(29.)
            .center_y()
            .radius(7.)
            .max_w(180.)
            .hover(p.hover);
        if active {
            item = item.child(
                el().key("tab-face")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(7.)
                    .fill(if p.dark {
                        Color::srgb(0x151924)
                    } else {
                        p.layer1
                    })
                    .border(1., p.border)
                    .matched("dock-tab-active")
                    .matched_in_place()
                    .matched_motion(Spring::from_stiffness_damping(460., 36., 0.8))
                    .inert(),
            )
        }
        let ink = if active { p.text } else { p.faint };
        tabs = tabs.child(
            item.child(
                row()
                    .role("tab")
                    .focusable(true)
                    .label(t.name)
                    .pl(9.)
                    .pr(6.)
                    .h(29.)
                    .center_y()
                    .gap(6.)
                    .child(icon(t.icon, 13.).color(ink))
                    .child(label(t.name, SMALL, ink))
                    .children(indicator(s, p, t))
                    .on_press(move |s: &mut Desktop, _: &mut Tx| open(s, page)),
            )
            .child(
                control(
                    p,
                    &format!("close-{page}"),
                    &format!("关闭{}", t.name),
                    &g::X,
                    false,
                    move |s, _| close_tab(s, page),
                )
                .size(18., 18.)
                .mr(4.),
            ),
        );
    }
    let tabs = row()
        .key("dock-scroll")
        .grow(1.)
        .min_w(0.)
        .shrink()
        .scroll_xy()
        .h(34.)
        .child(tabs.child(control(
            p,
            "add-tab",
            "新建标签页",
            &g::PLUS,
            s.dock.launcher,
            show_launcher,
        )));
    let tabbar = row()
        .key("dock-tabbar")
        .w_full()
        .h(HEADER)
        .center_y()
        .pl(10.)
        .pr(8.)
        .gap(8.)
        .fill(p.layer1)
        .child(tabs);

    let tabbar = tabbar
        .child(control(
            p,
            "maximize-dock",
            if s.dock.max {
                "还原分屏"
            } else {
                "最大化右侧工作区"
            },
            if s.dock.max {
                &g::MINIMIZE_2
            } else {
                &g::MAXIMIZE_2
            },
            false,
            |s, _| s.dock.max = !s.dock.max,
        ))
        .child(control(
            p,
            "close-dock",
            "收起右侧工作区",
            &g::X,
            false,
            |s, _| hide(s),
        ))
        .child(
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(1.)
                .fill(p.border_muted)
                .inert(),
        );
    let body = if s.dock.launcher {
        launcher(s, p)
    } else if s.panel.page == "panel/browser" {
        browser::view(s, p, scale, width)
    } else if s.panel.page == "panel/preview" {
        session_timeline::preview::dock_panel_view(s, p, width)
    } else {
        workspace::view(s, p, width)
    };
    let mut pane = col()
        .key("session-side-dock")
        .w(width)
        .h_full()
        .min_h(0.)
        .fill(if p.dark {
            Color::srgb(0x0b0d12)
        } else {
            p.layer1
        })
        .sequence(Sequence::new(TOOL_IN).release())
        .child(tabbar)
        .child(body)
        .child(
            el().pin(Some(0.), Some(0.), None, Some(0.))
                .w(1.)
                .fill(p.border_muted)
                .inert(),
        );
    if !s.dock.max {
        pane = pane.child(
            el().key("dock-resize")
                .pin(Some(0.), Some(0.), None, Some(0.))
                .w(6.)
                .cursor(rune::Cursor::ResizeColumn)
                .hover(p.info.alpha(0.2))
                .on_double_press(|s: &mut Desktop, _: &mut Tx| {
                    s.dock.width = None;
                    s.save_dimensions()
                })
                .on_drag(move |s: &mut Desktop, d: &mut rune::Drag, tx: &mut Tx| {
                    if d.phase == rune::Phase::Down {
                        d.data = width
                    }
                    s.dock.width = Some((d.data - d.dx).clamp(380., (available - 360.).max(420.)));
                    if d.phase == rune::Phase::Up {
                        s.save_dimensions()
                    }
                    tx.instant()
                }),
        )
    }
    pane
}

pub(super) fn goals(t: &Timeline, p: &Pal) -> El {
    let mut tasks = col().w_full().gap(5.);
    for (title, done) in &t.todos {
        tasks = tasks.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(
                    icon(if *done { &g::CHECK } else { &g::SQUARE }, 13.).color(if *done {
                        p.success
                    } else {
                        p.faint
                    }),
                )
                .child(label(title, SMALL, if *done { p.faint } else { p.text })),
        )
    }
    let face = col()
        .w_full()
        .max_w(COLUMN)
        .padding(12.)
        .radius(12.)
        .fill(p.layer1)
        .border(1., p.border)
        .child(
            row()
                .w_full()
                .center_y()
                .child(label("会话目标", NAV, p.text))
                .child(space())
                .child(control(p, "close-goals", "关闭", &g::X, false, |s, _| {
                    s.dock.goals = false
                })),
        )
        .child(scroller("goal-list").build::<Desktop>(
            p,
            col().w_full().max_h(138.).shrink().min_h(0.),
            tasks,
        ));
    row().w_full().center().px(16.).child(face)
}

#[test]
fn workspace_panels_build_without_a_window_or_a_live_core() {
    rune::ensure_el_hooks();
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s","projectId":"p","title":"会话"},{"id":"sub","parentSessionId":"s","status":"running","title":"子会话"}]}]}}),
        true,
    );
    s.select("s".into());
    s.pending = json!({"context":{"contextUsed":18871,"contextWindow":258400,"cachedInputTokens":12032},"tasks":[{"title":"测试"}]});
    s.dock.inspector = true;
    inspector::loaded(
        &mut s,
        json!({"accounts":[{"name":"账号","active":true,"key":"a"}]}),
    );
    s.dock.details.quota(
        "a",
        &json!({"windows":[{"usedPercent":23,"windowMinutes":300}]}),
        "",
    );
    let p = &theme(false);
    let _ = inspector::card(&s, p, 460., 760.);
    show_launcher(&mut s, &mut Tx::default());
    assert_eq!(hits(&s).count(), 8);
    let _ = view(&s, p, 580., 1140., 1.);
    for t in TOOLS {
        open(&mut s, t.page);
        s.panel.data = match t.page {
            "panel/source-control" => {
                json!({"available":true,"changes":[{"path":"a.rs","worktreeStatus":"M"}],"branch":"main"})
            }
            "panel/artifacts" => {
                json!({"files":[{"path":"a.rs","before":"fn a() {}","after":"fn b() {}"}]})
            }
            "panel/tools" => {
                json!({"tools":[{"name":"read","evidence":"observed"}],"servers":[{"name":"abc","evidence":"native"}]})
            }
            "panel/terminal" => json!({"items":[{"id":"x","kind":"shell","tabId":"a"}]}),
            "panel/workflow" => {
                json!({"id":"r","definition":{"name":"任务"},"instances":[{"nodeId":"b","status":"running"}]})
            }
            "panel/dag" => {
                json!([{"id":"a","title":"第一步"},{"id":"b","title":"第二步","dependencies":["a"]}])
            }
            _ => json!([]),
        };
        terminal::listed(&mut s, &mut Tx::default());
        changes::loaded(&mut s);
        if t.page == "panel/source-control" {
            s.panel.preview = json!({"path":"a.rs","before":"a","after":"b"});
            changes::preview(&mut s);
        }
        let _ = view(&s, p, 540., 1200., 1.);
        let _ = view(&s, &theme(true), 810., 1200., 1.);
    }
}
#[test]
fn switching_and_hiding_tabs_keeps_chat_and_commit_drafts() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s","projectId":"p"}]}]}}),
        true,
    );
    s.draft.edit = TextEdit::new("chat");
    open(&mut s, "panel/source-control");
    s.panel.message = Some(TextEdit::new("commit"));
    open(&mut s, "panel/browser");
    open(&mut s, "panel/source-control");
    assert_eq!(s.dock.tabs.len(), 2);
    hide(&mut s);
    toggle(&mut s, &mut Tx::default());
    assert!(s.dock.open);
    assert_eq!(s.panel.message.as_ref().unwrap().text, "commit");
    close_tab(&mut s, "panel/source-control");
    assert_eq!(s.panel.page, "panel/browser");
    close_tab(&mut s, "panel/browser");
    assert!(!s.dock.open && s.panel.page.is_empty());
    assert_eq!(s.draft.edit.text, "chat");
}
