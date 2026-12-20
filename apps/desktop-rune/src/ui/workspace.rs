//! SessionSideDock panels. Per-tab filters and disclosures survive tab switches.
use super::*;
#[derive(Default)]
pub(crate) struct Tab {
    pub folded: bool,
    pub all: bool,
    filter: usize,
    query: Option<TextEdit>,
    copied: String,
    until: f64,
    node: Option<usize>,
    events: bool,
}
pub(super) fn button(
    p: &Pal,
    name: &str,
    on: bool,
    act: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    row()
        .center()
        .h(28.)
        .px(8.)
        .radius(7.)
        .role("button")
        .focusable(true)
        .label(name.to_owned())
        .fill(if on {
            p.info.alpha(0.10)
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .hover_motion(ease(0.12), ease(0.12))
        .child(label(name, SMALL, if on { p.info } else { p.muted }))
        .on_press(act)
}
pub(super) fn bar() -> El {
    row().center_y().w_full().px(10.).gap(4.).h(40.)
}
pub(super) fn line(p: &Pal) -> El {
    el().h(1.).w_full().fill(p.border_muted)
}
pub(super) fn scroll(id: &'static str, p: &Pal, body: El) -> El {
    scroller(id).build::<Desktop>(p, col().grow(1.).w_full().min_h(0.).shrink(), body)
}
pub(super) fn empty(p: &Pal, title: &str) -> El {
    col()
        .w_full()
        .grow(1.)
        .center()
        .padding(20.)
        .child(label(title, SMALL, p.faint))
}
pub(super) fn error(p: &Pal, title: &str) -> El {
    text(title.to_owned())
        .font(SMALL)
        .color(p.danger)
        .wrap()
        .w_full()
        .px(14.)
        .py(7.)
}
pub(super) fn view(s: &Desktop, p: &Pal, width: f32) -> El {
    let data = &s.panel.data;
    let page = s.panel.page.as_str();
    let child = if data.is_null() && !matches!(page, "panel/agents" | "panel/terminal") {
        if s.panel.error.is_empty() {
            empty(
                p,
                if page == "panel/workflow" {
                    "正在读取执行记录…"
                } else {
                    "正在读取…"
                },
            )
        } else {
            col()
                .center()
                .grow(1.)
                .w_full()
                .child(button(p, "重新加载", false, |s, _| dock::reload(s)))
        }
    } else {
        match page {
            "panel/tools" => tools(s, p),
            "panel/agents" => scroll(
                "agent-lineage",
                p,
                col().w_full().children(inspector::agents(s, p, false)),
            ),
            "panel/workflow" => workflow(s, p),
            "panel/dag" => dag(p, items(data)),
            "panel/terminal" => terminal::view(s, p, width),
            "panel/source-control" | "panel/artifacts" => changes::view(s, p, width),
            _ => panel::view(s, p),
        }
    };
    col()
        .w_full()
        .min_h(0.)
        .grow(1.)
        .shrink()
        .clip_soft(0.)
        .children((!s.panel.error.is_empty()).then(|| error(p, &s.panel.error)))
        .child(child)
}
fn tools(s: &Desktop, p: &Pal) -> El {
    let d = &s.panel.data;
    let tab = &s.panel.work;
    let items_all = items(&d["tools"]);
    let header = bar()
        .children(d["requestId"].as_str().map(|id| {
            label(
                &format!("请求  {}", id.chars().take(8).collect::<String>()),
                META,
                p.muted,
            )
            .help(id.to_owned())
            .px(6.)
            .py(3.)
            .radius(5.)
            .fill(p.hover)
        }))
        .children(d["connectionRevision"].as_u64().map(|v| {
            label(&format!("版本  v{v}"), META, p.muted)
                .px(6.)
                .py(3.)
                .radius(5.)
                .fill(p.hover)
        }))
        .child(space())
        .child(dock::control(
            p,
            "tools-refresh",
            "刷新",
            &g::REFRESH_CW,
            false,
            |s, _| dock::reload(s),
        ))
        .child(button(p, "请求日志", false, |s, _| {
            s.navigate("session-requests", "")
        }));
    let mut strip = row().w_full().gap(6.);
    let codes = ["", "observed", "native", "supplied"];
    for (i, title) in ["全部", "已调用", "原生", "已传入"].into_iter().enumerate() {
        let count = items_all
            .iter()
            .filter(|t| i == 0 || t["evidence"] == codes[i])
            .count();
        let active = i == tab.filter;
        let ink = [p.text, p.success, p.info, p.muted][i];
        strip = strip.child(
            row()
                .center()
                .gap(5.)
                .grow(1.)
                .h(34.)
                .radius(8.)
                .border(
                    1.,
                    if active {
                        ink.alpha(0.3)
                    } else {
                        p.border_muted
                    },
                )
                .fill(if active {
                    ink.alpha(0.075)
                } else {
                    Color::TRANSPARENT
                })
                .hover(p.hover)
                .child(label(&count.to_string(), NAV, ink))
                .child(label(title, SMALL, p.muted))
                .on_press(move |s: &mut Desktop| s.panel.work.filter = i),
        );
    }
    let default = TextEdit::new("");
    let q = tab.query.as_ref().unwrap_or(&default);
    let needle = q.text.trim().to_lowercase();
    let search = row()
        .w_full()
        .h(32.)
        .center_y()
        .px(9.)
        .gap(7.)
        .radius(8.)
        .border(1., p.border)
        .child(icon(&g::SEARCH, 13.).color(p.faint))
        .child(
            opencode_ui::style::field(q, SMALL)
                .key("inventory-query")
                .single_line()
                .spellcheck(false)
                .placeholder("搜索工具名、命令或 MCP 服务…", p.faint)
                .selection_style(p.field_selection)
                .color(p.text)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .on_edit(|s: &mut Desktop| {
                    s.panel.work.query.get_or_insert_with(|| TextEdit::new(""))
                }),
        )
        .children((!q.text.is_empty()).then(|| {
            dock::control(p, "clear-tools", "清空", &g::X, false, |s, _| {
                s.panel.work.query = None
            })
        }));
    let mut body = col().w_full().px(14.).gap(5.).pb(12.);
    if d["nativeReported"] != true {
        body = body.child(
            text("此 Harness 未上报完整工具清单，以下基于本次会话已传入与实际调用的证据汇总。")
                .font(SMALL)
                .wrap()
                .color(p.faint)
                .w_full()
                .padding(9.)
                .fill(p.hover)
                .radius(7.),
        )
    }
    let mut found = false;
    for (i, title) in ["已实际调用", "MCP 服务", "已传入 / 声明工具"]
        .into_iter()
        .enumerate()
    {
        let group = if i == 1 {
            items(&d["servers"])
        } else {
            items_all
        };
        let rows: Vec<_> = group
            .iter()
            .filter(|t| {
                (i == 1 || (t["evidence"] == "observed") == (i == 0))
                    && (tab.filter == 0 || t["evidence"] == codes[tab.filter])
                    && format!("{} {}", str_at(t, "name"), str_at(t, "status"))
                        .to_lowercase()
                        .contains(&needle)
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        found = true;
        body = body.child(
            row()
                .w_full()
                .gap(7.)
                .pt(10.)
                .pb(4.)
                .center_y()
                .child(label(title, NAV, p.text))
                .child(label(&rows.len().to_string(), META, p.faint)),
        );
        let mut group = col()
            .w_full()
            .radius(9.)
            .clip_soft(0.)
            .border(1., p.border_muted);
        for (n, t) in rows.iter().enumerate() {
            if n > 0 {
                group = group.child(line(p))
            }
            let name = str_at(t, "name");
            let key = format!("inventory-{i}-{n}-{name}");
            let copied = tab.copied == key && tab.until > s.clock;
            let (badge, ink) = match str_at(t, "evidence") {
                "observed" => ("已调用", p.success),
                "native" => ("原生报告", p.info),
                _ => ("已传入 · 未确认加载", p.faint),
            };
            let full = name.to_owned();
            group = group.child(
                row()
                    .w_full()
                    .px(9.)
                    .py(5.)
                    .center_y()
                    .gap(7.)
                    .hover(p.hover)
                    .child(icon(if i == 1 { &g::SERVER } else { &g::WRENCH }, 13.).color(p.muted))
                    .child(
                        label(name, SMALL, p.text)
                            .help(name.to_owned())
                            .min_w(0.)
                            .grow(1.)
                            .shrink(),
                    )
                    .children(t["status"].as_str().map(|st| label(st, META, p.faint)))
                    .child(
                        label(badge, META, ink)
                            .px(5.)
                            .py(1.)
                            .fill(ink.alpha(0.08))
                            .radius(5.),
                    )
                    .child(dock::control(
                        p,
                        &key.clone(),
                        if copied { "已复制" } else { "复制名称" },
                        if copied { &g::CHECK } else { &ic::COPY },
                        copied,
                        move |s, tx| {
                            tx.copy(full.clone());
                            s.panel.work.copied = key.clone();
                            s.panel.work.until = s.clock + 1.5;
                            tx.wake_at(s.panel.work.until)
                        },
                    )),
            );
        }
        body = body.child(group)
    }
    if !found {
        body = body.child(empty(
            p,
            if !needle.is_empty() || tab.filter > 0 {
                "没有匹配的工具记录"
            } else {
                "本次会话暂无工具记录"
            },
        ))
    }
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(header)
        .child(
            col()
                .w_full()
                .px(14.)
                .pb(10.)
                .gap(9.)
                .child(strip)
                .child(search),
        )
        .child(scroll("inventory-scroll", p, body))
        .child(line(p))
        .child(
            bar()
                .child(button(p, "检查连接 ↗", false, |s, _| {
                    s.navigate("accounts", "")
                }))
                .child(space())
                .child(button(p, "请求日志 ↗", false, |s, _| {
                    s.navigate("session-requests", "")
                })),
        )
}
fn status(p: &Pal, status: &str) -> El {
    let (name, ink) = match status {
        "pending" | "queued" | "ready" => ("待执行", p.faint),
        "blocked" => ("已阻塞", p.warning),
        "paused" => ("已暂停", p.warning),
        "skipped" => ("已跳过", p.faint),
        "succeeded" | "done" => ("已完成", p.success),
        "interrupted" => ("已中断", p.warning),
        _ => state(status, p),
    };
    row()
        .gap(5.)
        .center_y()
        .child(el().size(6., 6.).radius(3.).fill(ink))
        .child(label(name, META, ink))
}
fn detail(p: &Pal, mut list: El, v: &Value) -> El {
    for (k, title) in [
        ("inputs", "输入"),
        ("incoming", "节点输入"),
        ("prompt", "提示词"),
        ("taskText", "任务"),
        ("output", "输出"),
        ("result", "执行结果"),
        ("error", "错误"),
    ] {
        if v[k].is_null() {
            continue;
        }
        let txt = v[k]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| serde_json::to_string_pretty(&v[k]).unwrap_or_default());
        list = list.child(label(title, SMALL, p.faint)).child(
            text(txt)
                .font(SMALL)
                .color(if k == "error" { p.danger } else { p.text })
                .wrap()
                .w_full()
                .padding(9.)
                .radius(7.)
                .fill(p.hover),
        )
    }
    list
}
fn workflow(s: &Desktop, p: &Pal) -> El {
    let v = &s.panel.data;
    let tab = &s.panel.work;
    let top = bar()
        .child(icon(&g::WORKFLOW, 15.).color(p.muted))
        .child(label("工作流执行", NAV, p.text))
        .child(space())
        .child(dock::control(
            p,
            "workflow-refresh",
            "刷新执行记录",
            &g::REFRESH_CW,
            false,
            |s, _| dock::reload(s),
        ))
        .child(dock::control(
            p,
            "workflow-more",
            "打开工作流页面",
            &g::ARROW_UP_RIGHT,
            false,
            |s, _| {
                let run = s.panel.data["id"]
                    .as_str()
                    .or_else(|| s.panel.data["run"]["id"].as_str())
                    .map(str::to_owned);
                s.navigate("workflows", "");
                if let Some(id) = run {
                    super::workflows::inspect(s, &id)
                }
            },
        ));
    let root = col().w_full().min_h(0.).grow(1.).child(top).child(line(p));
    if !v["id"].is_string() {
        return root.child(empty(p, "此会话暂无工作流执行记录"));
    }
    let nodes = items(&v["definition"]["nodes"]);
    let mut body = col()
        .w_full()
        .padding(14.)
        .gap(8.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    label(
                        v["definition"]["name"].as_str().unwrap_or(str_at(v, "id")),
                        NAV,
                        p.text,
                    )
                    .min_w(0.)
                    .shrink(),
                )
                .child(space())
                .child(status(p, str_at(v, "status"))),
        )
        .child(
            row()
                .w_full()
                .gap(4.)
                .child(button(p, "节点进度", !tab.events, |s, _| {
                    s.panel.work.events = false
                }))
                .child(button(p, "执行记录", tab.events, |s, _| {
                    s.panel.work.events = true
                })),
        );
    if tab.events {
        for e in items(&v["events"]).iter().rev() {
            let title = e["message"]
                .as_str()
                .or(e["type"].as_str())
                .or(e["kind"].as_str())
                .unwrap_or("");
            body = body
                .child(
                    row()
                        .w_full()
                        .gap(8.)
                        .center_y()
                        .child(label(str_at(e, "nodeId"), SMALL, p.faint))
                        .child(
                            text(title.to_owned())
                                .wrap()
                                .font(SMALL)
                                .color(p.text)
                                .grow(1.)
                                .min_w(0.)
                                .shrink(),
                        ),
                )
                .child(line(p))
        }
    } else {
        for (i, x) in items(&v["instances"]).iter().enumerate() {
            let id = str_at(x, "nodeId");
            let node = nodes.iter().find(|n| n["id"] == id).unwrap_or(&Value::Null);
            let open = tab.node == Some(i);
            body = body.child(
                row()
                    .w_full()
                    .px(10.)
                    .h(44.)
                    .center_y()
                    .gap(9.)
                    .radius(9.)
                    .border(1., if open { p.info } else { p.border_muted })
                    .hover(p.hover)
                    .child(
                        icon(
                            if open {
                                &g::CHEVRON_DOWN
                            } else {
                                &g::CHEVRON_RIGHT
                            },
                            12.,
                        )
                        .color(p.faint),
                    )
                    .child(
                        label(
                            node["label"]
                                .as_str()
                                .or(node["name"].as_str())
                                .unwrap_or(id),
                            NAV,
                            p.text,
                        )
                        .min_w(0.)
                        .shrink(),
                    )
                    .child(space())
                    .child(status(p, str_at(x, "status")))
                    .on_press(move |s: &mut Desktop| s.panel.work.node = (!open).then_some(i)),
            );
            if open {
                if let Some(id) = x["sessionId"].as_str().map(str::to_owned) {
                    body = body.child(button(p, "打开会话 ↗", true, move |s, _| {
                        s.select(id.clone())
                    }))
                }
                if let Some(id) = x["childRunId"].as_str().map(str::to_owned) {
                    body = body.child(button(p, "子工作流 ↗", true, move |s, _| {
                        s.panel.work.node = None;
                        s.panel_action(json!({"action":"workflowRun","id":id}))
                    }))
                }
                body = detail(p, body, x);
            }
        }
        body = detail(p, body, v);
    }
    root.child(scroll("workflow-execution", p, body))
}
fn dag(p: &Pal, tasks: &[Value]) -> El {
    if tasks.is_empty() {
        return empty(p, "暂无任务");
    }
    let mut lanes = vec![None; tasks.len()];
    for _ in 0..tasks.len() {
        let mut changed = false;
        for (i, v) in tasks.iter().enumerate() {
            if lanes[i].is_some() {
                continue;
            }
            let mut level = 0;
            let mut ready = true;
            for dep in items(&v["dependencies"]) {
                if let Some(idx) = tasks.iter().position(|t| t["id"] == *dep) {
                    if let Some(parent) = lanes[idx] {
                        level = level.max(parent + 1)
                    } else {
                        ready = false
                    }
                }
            }
            if ready {
                lanes[i] = Some(level);
                changed = true
            }
        }
        if !changed {
            break;
        }
    }
    let max = lanes.iter().flatten().max().copied().unwrap_or(0);
    let mut list = col().w_full().padding(14.).gap(8.);
    for level in 0..=max {
        if level > 0 {
            list = list.child(
                row()
                    .w_full()
                    .center()
                    .child(icon(&g::CHEVRON_DOWN, 15.).color(p.faint)),
            )
        }
        let mut lane = row().w_full().gap(8.);
        for (_, v) in tasks
            .iter()
            .enumerate()
            .filter(|(i, _)| lanes[*i].unwrap_or(max) == level)
        {
            let name = str_at(v, "title");
            let deps = items(&v["dependencies"])
                .iter()
                .filter_map(|id| tasks.iter().find(|t| t["id"] == *id))
                .map(|v| str_at(v, "title"))
                .collect::<Vec<_>>()
                .join("、");
            lane = lane.child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .radius(9.)
                    .border(1., p.border)
                    .gap(5.)
                    .padding(9.)
                    .fill(p.layer1)
                    .child(label(name, SMALL, p.text).help(name.to_owned()))
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(5.)
                            .child(
                                label(str_at(v, "memberName"), META, p.faint)
                                    .shrink()
                                    .min_w(0.),
                            )
                            .child(status(p, str_at(v, "status"))),
                    )
                    .children(
                        (!deps.is_empty())
                            .then(|| label(&format!("依赖 {deps}"), META, p.faint).help(deps)),
                    ),
            );
        }
        list = list.child(lane)
    }
    list = list.child(line(p));
    for t in tasks {
        list = list.child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(status(p, str_at(t, "status")))
                .child(
                    label(str_at(t, "title"), SMALL, p.text)
                        .grow(1.)
                        .min_w(0.)
                        .shrink(),
                )
                .child(label(str_at(t, "memberName"), META, p.faint)),
        )
    }
    scroll("session-dag", p, list)
}
