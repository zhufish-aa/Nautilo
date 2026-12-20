//! SessionInspector + AgentPanel. The inspector and the agent tab share the same lineage.
use super::*;
use std::collections::{HashMap, HashSet};
const ARRIVE: &[rune::Beat] = &[
    rune::Beat::new(0.)
        .opacity(0.)
        .scale(0.97)
        .translate(0., -8.),
    rune::Beat::new(0.18).easing(motion::OUT),
];
const HEAD: TextStyle = TextStyle::new(12., 600.).lh(18.);
#[derive(Default)]
pub(crate) struct State {
    data: Value,
    quotas: HashMap<String, Value>,
    fetched_at: HashMap<String, f64>,
    waiting: HashSet<String>,
    folded: [bool; 3],
    others: bool,
    all: bool,
    next: f64,
}
const QUOTA_TTL_SECS: f64 = 300.;
impl State {
    pub fn quota(&mut self, id: &str, data: &Value, error: &str) {
        self.waiting.remove(id);
        self.quotas.insert(
            id.to_owned(),
            if error.is_empty() {
                data.clone()
            } else {
                json!({"error":error})
            },
        );
    }
}
pub(crate) fn refresh(s: &mut Desktop, force: bool) {
    if !s.dock.inspector
        || s.session.is_empty()
        || !force && s.clock < s.dock.details.next
        || s.requests
            .values()
            .any(|t| t.epoch == s.epoch && matches!(t.action, Action::Inspector))
    {
        return;
    }
    if let Some(v) = s.current() {
        let input = json!({"projectId":v["projectId"],"agentInstanceId":v["agentInstanceId"]});
        s.dock.details.next = s.clock + QUOTA_TTL_SECS;
        s.command(Action::Inspector, "inspector", input)
    }
}
fn request(s: &mut Desktop, account: &Value, force: bool) {
    let id = str_at(account, "key").to_owned();
    if !force
        && s.dock
            .details
            .fetched_at
            .get(&id)
            .is_some_and(|at| s.clock - *at < QUOTA_TTL_SECS)
    {
        return;
    }
    if force && account["harness"] == "antigravity" {
        s.dock.details.quotas.remove(&id);
    }
    if s.dock.details.waiting.insert(id.clone()) {
        s.dock.details.fetched_at.insert(id.clone(), s.clock);
        s.command(
            Action::Quota(id),
            "quota",
            json!({"lookup":account["lookup"]}),
        )
    }
}
pub(crate) fn loaded(s: &mut Desktop, data: Value) {
    for a in items(&data["accounts"]) {
        if s.dock.inspector && (a["active"] == true || s.dock.details.others) {
            request(s, a, false)
        }
    }
    s.dock.details.data = data;
}
fn disclosure(
    p: &Pal,
    name: &'static str,
    meta: El,
    folded: bool,
    body: El,
    f: impl Fn(&mut Desktop) + 'static,
) -> El {
    col()
        .w_full()
        .child(el().w_full().h(1.).fill(p.border_muted))
        .child(
            row()
                .key(format!("disclosure-{name}"))
                .w_full()
                .center_y()
                .px(14.)
                .gap(6.)
                .h(38.)
                .hover(p.hover)
                .role("button")
                .focusable(true)
                .label(name)
                .child(
                    icon(&g::CHEVRON_RIGHT, 12.)
                        .color(p.faint)
                        .rotate(if folded {
                            0.
                        } else {
                            std::f32::consts::FRAC_PI_2
                        })
                        .rotate_motion(ease(0.18)),
                )
                .child(label(name, HEAD, p.text))
                .child(space())
                .child(meta)
                .on_press(f),
        )
        .children((!folded).then_some(body))
}
fn amount(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let (div, suffix) = if n < 1_000_000 {
        (1000., "K")
    } else {
        (1e6, "M")
    };
    format!(
        "{}{suffix}",
        format!("{:.1}", n as f64 / div).trim_end_matches(".0")
    )
}
fn context(s: &Desktop, p: &Pal) -> El {
    let d = &s.dock.details;
    let usage = dock::usage(s);
    let mut meta = row().center_y().gap(7.);
    let mut body = col().w_full().px(14.).pb(12.).gap(10.);
    let mut stats = col()
        .w_full()
        .radius(10.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.018))
        .px(10.)
        .py(6.);
    let used = s.pending["context"]["contextUsed"].as_u64();
    let cached = s.pending["context"]["cachedInputTokens"]
        .as_u64()
        .zip(used)
        .map(|(r, n)| r.min(n));
    if let Some((_, limit, percent)) = usage {
        meta = meta.child(label(&format!("{percent:.0}%"), HEAD, p.text));
        let bar = row()
            .w_full()
            .h(6.)
            .radius(3.)
            .clip_soft(0.)
            .fill(p.text.alpha(0.08))
            .child(
                el().h(6.)
                    .w_frac(percent as f32 / 100.)
                    .radius(3.)
                    .fill(if cached.is_some() { p.warning } else { p.info }),
            );
        body = body.child(bar.children(cached.map(|n| {
            el().absolute(0., 0.)
                .h(6.)
                .w_frac((n as f32 / limit as f32).min(1.))
                .radius(3.)
                .fill(p.info)
        })));
    }
    let fmt = |n: Option<u64>| n.map(amount).unwrap_or_else(|| "—".into());
    let limit = usage
        .map(|v| v.1)
        .or_else(|| s.pending["context"]["contextWindow"].as_u64());
    meta = meta.child(label(
        &format!("{} / {}", fmt(used), fmt(limit)),
        META,
        p.faint,
    ));
    let stat = |name: &str, n: Option<u64>, ink: Color| {
        let percent = n
            .zip(limit)
            .filter(|(_, l)| *l > 0)
            .map(|(v, l)| {
                let t = 100. * v as f64 / l as f64;
                if name == "剩余空间" {
                    format!("{}%", 100 - usage.map_or(0, |v| v.2.round() as i32))
                } else if t > 0. && t < 1. {
                    format!("{t:.1}%")
                } else {
                    format!("{t:.0}%")
                }
            })
            .unwrap_or_else(|| "—".into());
        row()
            .w_full()
            .center_y()
            .gap(7.)
            .h(24.)
            .child(el().size(7., 7.).radius(2.).fill(ink))
            .child(label(name, SMALL, p.muted))
            .child(space())
            .child(label(&fmt(n), SMALL, p.text))
            .child(
                row()
                    .w(42.)
                    .child(space())
                    .child(label(&percent, SMALL, p.faint)),
            )
    };
    if let Some(c) = cached {
        stats = stats
            .child(stat("已缓存上下文", cached, p.info))
            .child(stat("未缓存上下文", used.map(|u| u - c), p.warning))
    }
    stats = stats.child(stat(
        "剩余空间",
        limit.zip(used).map(|(l, u)| l.saturating_sub(u)),
        p.text.alpha(0.16),
    ));
    let (mut turns, mut calls) = (0, 0);
    if let Some(t) = &s.timeline {
        for b in &t.blocks {
            match str_at(b, "kind") {
                "user_prompt" | "user_append" => turns += 1,
                "tool_call" | "late_result" => calls += 1,
                "legacy" if b["content"]["sender"] == "user" => turns += 1,
                _ => {}
            }
        }
    }
    let mut footer = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(label(
            &format!("{turns} 轮 · {calls} 次工具调用"),
            META,
            p.faint,
        ))
        .child(space());
    if let Some(hit) = d.data["usage"]["cacheHit"].as_f64() {
        let avg = d.data["usage"]["cacheAverage"].as_f64().unwrap_or(hit);
        let name = if hit >= 80. {
            "高命中".to_string()
        } else {
            format!("缓存 {hit:.0}%")
        };
        footer = footer.child(
            label(&name, META, if hit >= 80. { p.success } else { p.muted })
                .help(format!("提示词缓存 {hit:.0}% · 均值 {avg:.0}%")),
        );
    }
    if s.pending["compact"].is_string() {
        footer = footer.child(usage::compact_button(s, p, false))
    }
    body = body.child(stats).child(footer);
    disclosure(p, "上下文", meta, d.folded[0], body, |s| {
        s.dock.details.folded[0] ^= true
    })
}
fn account(p: &Pal, d: &State, a: &Value) -> El {
    let id = str_at(a, "key");
    let empty = Value::Null;
    let q = d.quotas.get(id).unwrap_or(&empty);
    let busy = d.waiting.contains(id);
    let target = a.clone();
    let mut body = col().w_full().gap(5.).child(
        row()
            .w_full()
            .center_y()
            .child(label(str_at(a, "name"), HEAD, p.text).min_w(0.).shrink())
            .child(space())
            .child(dock::control(
                p,
                &format!("refresh-{id}"),
                "刷新额度",
                &g::REFRESH_CW,
                busy,
                move |s, _| request(s, &target, true),
            )),
    );
    let windows = items(&q["windows"]);
    let counts = items(&q["counts"]);
    let information = match str_at(q, "unavailableReason") {
        "sign_in" => Some("请先登录当前 CLI，再刷新额度。"),
        "unsupported_cli" => Some("请更新 Antigravity CLI 至 1.5.22 或更高版本。"),
        "no_data" => Some("CLI 未返回可用额度。"),
        _ => None,
    };
    if windows.is_empty() && counts.is_empty() {
        let reason = if busy {
            "正在查询…"
        } else if let Some(info) = information {
            info
        } else {
            q["error"].as_str().unwrap_or("暂无可用额度信息")
        };
        return body.child(label(reason, SMALL, p.faint).help(reason.to_owned()));
    }
    for c in counts {
        let cname = c["label"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| str_at(a, "name"));
        let remaining = str_at(c, "remainingQuota");
        let mut r = row()
            .w_full()
            .center_y()
            .child(label(cname, SMALL, p.muted))
            .child(space())
            .child(label(&format!("剩余 {remaining}"), SMALL, p.faint));
        let reset = str_at(c, "resetsAt");
        if !reset.is_empty() {
            r = r.help(reset.to_owned());
        }
        body = body.child(r);
    }
    for w in windows {
        let left = (100. - w["usedPercent"].as_f64().unwrap_or(0.)).clamp(0., 100.);
        let ink = if left <= 15. {
            p.danger
        } else if left <= 40. {
            p.warning
        } else {
            p.success
        };
        let period = match w["windowMinutes"].as_i64() {
            Some(300) => "5 小时".into(),
            Some(1440) => "每日".into(),
            Some(10080) => "每周".into(),
            Some(n) => format!("{n} 分钟"),
            None => String::new(),
        };
        let mut name = [str_at(w, "label"), &period]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if name.is_empty() {
            name = "订阅额度".to_string()
        }
        let mut bar = row().w_full().gap(2.).h(6.);
        for i in 0..20 {
            let ratio = (left as f32 / 5. - i as f32).clamp(0., 1.);
            bar = bar.child(
                row()
                    .grow(1.)
                    .h(6.)
                    .radius(1.5)
                    .fill(p.text.alpha(0.09))
                    .child(el().h(6.).w_frac(ratio).radius(1.5).fill(ink)),
            )
        }
        let mut details = vec![];
        if !w["remainingQuota"].is_null() && !w["totalQuota"].is_null() {
            details.push(format!(
                "剩余 {} / {}",
                w["remainingQuota"], w["totalQuota"]
            ))
        }
        if let Ok(time) = chrono::DateTime::parse_from_rfc3339(str_at(w, "resetsAt")) {
            let minutes = (time
                .signed_duration_since(chrono::DateTime::<chrono::Utc>::from(
                    std::time::SystemTime::now(),
                ))
                .num_minutes())
            .max(0);
            if let Some(n) = w["windowMinutes"].as_i64().filter(|n| *n > 0) {
                bar = bar.child(
                    row()
                        .absolute(0., -2.)
                        .w_frac((minutes as f32 / n as f32).min(1.))
                        .child(space())
                        .child(el().w(2.).h(10.).fill(p.muted)),
                );
            }
            details.push(if minutes > 1440 {
                format!("{} 天 {} 小时后重置", minutes / 1440, minutes % 1440 / 60)
            } else {
                format!("{} 小时 {} 分钟后重置", minutes / 60, minutes % 60)
            })
        }
        body = body
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(label(&name, SMALL, p.muted))
                    .child(space())
                    .child(label(&format!("{left:.0}%"), HEAD, ink)),
            )
            .child(bar)
            .children((!details.is_empty()).then(|| label(&details.join(" · "), META, p.faint)));
    }
    body
}
fn accounts(s: &Desktop, p: &Pal) -> Option<El> {
    let d = &s.dock.details;
    let accounts = items(&d.data["accounts"]);
    if accounts.is_empty() {
        return None;
    }
    let mut list = col().w_full().px(14.).pb(12.).gap(8.);
    for a in accounts.iter().filter(|a| a["active"] == true) {
        list = list.child(account(p, d, a))
    }
    let others: Vec<_> = accounts.iter().filter(|a| a["active"] != true).collect();
    if !others.is_empty() {
        let mut toggle = row()
            .w_full()
            .center_y()
            .gap(5.)
            .h(28.)
            .radius(6.)
            .hover(p.hover)
            .child(
                icon(
                    if d.others {
                        &g::CHEVRON_DOWN
                    } else {
                        &g::CHEVRON_RIGHT
                    },
                    12.,
                )
                .color(p.muted),
            )
            .child(label(
                &format!("其他 {} 个可用账号", others.len()),
                SMALL,
                p.muted,
            ))
            .child(space());
        for a in others.iter().take(8) {
            toggle = toggle.child(
                el().size(6., 6.)
                    .radius(3.)
                    .fill(p.faint)
                    .help(str_at(a, "name").to_owned()),
            )
        }
        list = list.child(toggle.on_press(|s: &mut Desktop| {
            let d = &mut s.dock.details;
            d.others ^= true;
            if d.others {
                let other = items(&d.data["accounts"])
                    .iter()
                    .filter(|a| a["active"] != true)
                    .cloned()
                    .collect::<Vec<_>>();
                for a in other {
                    request(s, &a, false)
                }
            }
        }));
        if d.others {
            for a in others {
                list = list.child(account(p, d, a))
            }
        }
    }
    Some(disclosure(
        p,
        "账号额度",
        el(),
        d.folded[1],
        list,
        |s| s.dock.details.folded[1] ^= true,
    ))
}
pub(super) fn agents(s: &Desktop, p: &Pal, inline: bool) -> Option<El> {
    let root = s
        .current()
        .and_then(|v| v["parentSessionId"].as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or(&s.session);
    let mut children: Vec<_> = sessions(&s.catalog)
        .filter(|v| v["parentSessionId"] == root)
        .collect();
    if inline && children.is_empty() && root == s.session {
        return None;
    }
    children.sort_by_key(|v| {
        (
            v["status"] != "running",
            std::cmp::Reverse(v["lastActivityMs"].as_i64().unwrap_or_default()),
        )
    });
    let active = children.iter().filter(|v| v["status"] == "running").count();
    let (folded, all) = if inline {
        (s.dock.details.folded[2], s.dock.details.all)
    } else {
        (s.panel.work.folded, s.panel.work.all)
    };
    let mut list = col().w_full().px(8.).pb(8.).gap(2.);
    let parent = sessions(&s.catalog).find(|v| v["id"] == root && root != s.session);
    for item in parent
        .into_iter()
        .chain(
            children
                .iter()
                .copied()
                .take(if all { children.len() } else { 4 }),
        )
    {
        let id = str_at(item, "id").to_owned();
        let title = str_at(item, "title");
        let (mut name, ink) = state(str_at(item, "status"), p);
        if item["status"] == "cancelled" {
            name = "已中断"
        }
        list = list.child(
            row()
                .key(format!("agent-{inline}-{id}"))
                .w_full()
                .h(34.)
                .center_y()
                .px(7.)
                .gap(9.)
                .radius(7.)
                .hover(p.hover)
                .fill(if id == s.session {
                    p.info.alpha(0.08)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .size(16., 16.)
                        .center()
                        .child(logo(s, p, item, 15.))
                        .help(str_at(item, "model").to_string())
                        .child(
                            el().size(7., 7.)
                                .radius(4.)
                                .fill(ink)
                                .border(1., p.layer1)
                                .pin(None, None, Some(-2.), Some(-2.)),
                        ),
                )
                .child(
                    label(
                        if title.is_empty() { "主会话" } else { title },
                        SMALL,
                        p.text,
                    )
                    .help(title.to_owned())
                    .min_w(0.)
                    .grow(1.)
                    .shrink(),
                )
                .children(item["unreadCount"].as_u64().filter(|n| *n > 0).map(|n| {
                    label(&n.to_string(), META, p.info)
                        .px(5.)
                        .radius(7.)
                        .fill(p.info.alpha(0.1))
                }))
                .child(label(name, META, ink))
                .on_press(move |s: &mut Desktop| {
                    if s.session != id {
                        s.select(id.clone())
                    }
                }),
        )
    }
    if children.is_empty() {
        list = list.child(label("暂无子 Agent 会话", SMALL, p.faint).padding(10.))
    }
    if children.len() > 4 {
        let title = if all {
            "收起".into()
        } else {
            format!("展开全部 ({})", children.len())
        };
        list = list.child(
            row()
                .w_full()
                .h(30.)
                .center()
                .gap(4.)
                .hover(p.hover)
                .radius(6.)
                .child(label(&title, SMALL, p.muted))
                .child(
                    icon(
                        if all {
                            &g::CHEVRON_UP
                        } else {
                            &g::CHEVRON_DOWN
                        },
                        12.,
                    )
                    .color(p.faint),
                )
                .on_press(move |s: &mut Desktop| {
                    if inline {
                        s.dock.details.all ^= true
                    } else {
                        s.panel.work.all ^= true
                    }
                }),
        )
    }
    let meta = row()
        .center_y()
        .children((active > 0).then(|| label(&format!("{active} 运行中 · "), META, p.info)))
        .child(label(&children.len().to_string(), META, p.faint));
    Some(disclosure(p, "子会话", meta, folded, list, move |s| {
        if inline {
            s.dock.details.folded[2] ^= true
        } else {
            s.panel.work.folded ^= true
        }
    }))
}
pub(super) const CARD_MAX_WIDTH: f32 = 296.;
pub(super) const CARD_RIGHT_INSET: f32 = 4.;
const MIN_SHIFT_CHAT_WIDTH: f32 = 660.;

pub(super) fn reserve_width(chat_width: f32) -> f32 {
    if chat_width < MIN_SHIFT_CHAT_WIDTH {
        return 0.;
    }
    (chat_width - 12.).clamp(1., CARD_MAX_WIDTH) + CARD_RIGHT_INSET
}

pub(super) fn card(s: &Desktop, p: &Pal, width: f32, h: f32) -> El {
    let body = panel::requests(
        col()
            .w_full()
            .child(context(s, p))
            .children(accounts(s, p))
            .children(agents(s, p, true)),
        s,
        p,
    );
    col()
        .key("session-inspector")
        .role("dialog")
        .label("会话检查器")
        .pin(None, Some(54.), Some(CARD_RIGHT_INSET), None)
        .w((width - 12.).clamp(1., CARD_MAX_WIDTH))
        .radius(14.)
        .clip_soft(0.)
        .fill(
            if p.dark {
                Color::srgb(0x0b0d12)
            } else {
                Color::WHITE
            }
            .alpha(0.96),
        )
        .border(1., p.text.alpha(0.12))
        .backdrop_blur(20.)
        .box_shadow(Shadow {
            y: 22.,
            blur: 54.,
            spread: -12.,
            color: Color::srgb(0).alpha(0.65),
            ..Default::default()
        })
        .box_shadow(Shadow {
            y: 1.,
            inset: true,
            color: Color::WHITE.alpha(0.06),
            ..Default::default()
        })
        .sequence(Sequence::new(ARRIVE).release())
        .child(
            row()
                .w_full()
                .h(40.)
                .pl(16.)
                .pr(10.)
                .center_y()
                .child(label(
                    "会话检查器",
                    TextStyle::new(12.5, 600.).lh(19.),
                    p.text,
                ))
                .child(space())
                .child(dock::control(
                    p,
                    "close-inspector",
                    "关闭会话检查器",
                    &g::X,
                    false,
                    |s, _| dock::set_inspector(s, false),
                )),
        )
        .child(scroller("inspector-scroll").build::<Desktop>(
            p,
            col().w_full().max_h((h - 160.).max(48.)).min_h(0.).shrink(),
            body,
        ))
}
