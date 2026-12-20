//! Port of RequestLogsPanel, RequestLogRow, RequestTrace and request-log-display.
use super::*;
use std::collections::{BTreeSet, HashMap};

const ARRIVAL: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.),
    rune::Beat::new(0.14).easing(rune::Easing::cubic(0.2, 0.8, 0.2, 1.)),
];
const SLIDE: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).translate(16., 0.),
    rune::Beat::new(0.16).easing(rune::Easing::cubic(0.2, 0.8, 0.2, 1.)),
];
const PULSE: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.65),
    rune::Beat::new(2.3)
        .opacity(0.)
        .scale(2.6)
        .easing(rune::Easing::cubic(0., 0., 0.58, 1.)),
];
const FILL: &[rune::Beat] = &[
    rune::Beat::new(0.).scale(0.),
    rune::Beat::new(0.18).easing(rune::Easing::cubic(0., 0., 0.58, 1.)),
];
const TINY: TextStyle = settings_font(10.5, 450.).lh(15.);
const CAPTION: TextStyle = settings_font(11.5, 450.).lh(17.);
const STRONG: TextStyle = settings_font(13., 600.).lh(19.);
const STAGES: [(&str, &str, &str); 9] = [
    ("queued", "排队", "Queue"),
    ("preparing", "准备请求", "Preparation"),
    ("prepared", "配置就绪", "Configuration ready"),
    ("dispatched", "交给 Harness", "Dispatched"),
    ("runtimeReady", "原生运行就绪", "Runtime ready"),
    ("firstEvent", "首个内容事件", "First content event"),
    ("firstThinking", "首段思考", "First reasoning"),
    ("firstText", "首段正文", "First text"),
    ("ended", "结束", "Finished"),
];
const STATUS: [(&str, &str, &str); 7] = [
    ("queued", "排队中", "Queued"),
    ("preparing", "准备中", "Preparing"),
    ("running", "运行中", "Running"),
    ("completed", "已完成", "Completed"),
    ("failed", "失败", "Failed"),
    ("cancelled", "已取消", "Cancelled"),
    ("interrupted", "已中断", "Interrupted"),
];
const PHASES: [(&str, &str); 3] = [
    ("本地调度", "Local setup"),
    ("首段内容等待", "First output wait"),
    ("思考、输出与工具", "Reasoning, output & tools"),
];
const QUICK: [(&str, &str, &str); 4] = [
    ("all", "全部", "All"),
    ("slow", "慢首字", "Slow TTFT"),
    ("cold", "冷启动", "Cold start"),
    ("abnormal", "失败 / 中断", "Failed / stopped"),
];
const SORT: [(&str, &str, &str); 3] = [
    ("latest", "最新时间", "Newest first"),
    ("firstText", "首字最慢", "Slowest TTFT"),
    ("ended", "总耗时最长", "Longest total"),
];
#[derive(Default)]
pub(super) struct Logs {
    pub drawer: bool,
    pub live: bool,
    pub silent: bool,
    pub next: f64,
    pub raw: bool,
    pub logarithmic: bool,
    pub copied: String,
    pub copied_until: f64,
    pub resources: bool,
    pub startup: bool,
    pub failure: bool,
    // The immutable searchable strings are built once per reply, never per rendered frame.
    positions: HashMap<String, usize>,
    index: Vec<String>,
    titles: HashMap<String, String>,
    providers: Vec<String>,
    models: Vec<String>,
}
fn status<'a>(m: &State, row: &'a Value) -> &'a str {
    let id = str_at(row, "status");
    STATUS
        .iter()
        .find(|(k, _, _)| *k == id)
        .map(|(_, a, b)| m.title(a, b))
        .unwrap_or(id)
}
fn status_ink(p: &Pal, row: &Value) -> Color {
    match str_at(row, "status") {
        "completed" => p.success,
        "failed" | "interrupted" => p.danger,
        "cancelled" => p.warning,
        "running" | "preparing" | "queued" => p.info,
        _ => p.faint,
    }
}
fn ms(n: Option<u64>) -> String {
    match n {
        None => "—".into(),
        Some(n) if n < 1000 => format!("{n} ms"),
        Some(n) => format!("{:.2} s", n as f64 / 1000.),
    }
}
fn duration(n: Option<u64>) -> String {
    match n {
        Some(v) if v >= 60000 => format!("{}m {}s", v / 60000, v / 1000 % 60),
        Some(v) if v >= 1000 => format!("{:.1}s", v as f64 / 1000.),
        _ => ms(n),
    }
}
fn tone(p: &Pal, n: Option<u64>) -> Color {
    match n {
        None => p.text,
        Some(n) if n < 3000 => p.success,
        Some(n) if n <= 10000 => p.warning,
        _ => p.danger,
    }
}
fn abnormal(row: &Value) -> bool {
    matches!(
        str_at(row, "status"),
        "failed" | "interrupted" | "cancelled"
    )
}
fn quick(row: &Value, key: &str) -> bool {
    match key {
        "slow" => row["milestones"]["firstText"]
            .as_u64()
            .is_some_and(|n| n > 8000),
        "cold" => row["runtime"]["reused"] == false,
        "abnormal" => abnormal(row),
        _ => true,
    }
}
fn title<'a>(m: &'a State, row: &'a Value) -> &'a str {
    m.logs
        .titles
        .get(str_at(row, "sessionId"))
        .map(String::as_str)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            let id = str_at(row, "id");
            id.get(..12).unwrap_or(id)
        })
}
pub(super) fn index(s: &mut Desktop) {
    let m = &mut s.settings;
    let titles = sessions(&s.catalog)
        .map(|v| {
            (
                str_at(v, "id").to_owned(),
                str_at(v, "title").trim().to_owned(),
            )
        })
        .collect();
    m.logs.titles = titles;
    let mut providers = BTreeSet::new();
    let mut models = BTreeSet::new();
    m.logs.positions = items(&m.data["logs"])
        .iter()
        .enumerate()
        .map(|(i, r)| (str_at(r, "id").to_owned(), i))
        .collect();
    m.logs.index = items(&m.data["logs"])
        .iter()
        .map(|r| {
            let provider = str_at(r, "providerId");
            if !provider.is_empty() {
                providers.insert(provider.to_string());
            }
            let model = str_at(r, "model");
            if !model.is_empty() {
                models.insert(model.to_string());
            }
            [
                title(m, r),
                provider_name(provider),
                provider,
                model,
                &r["runtime"]["pid"].to_string(),
                str_at(r, "id"),
                str_at(r, "sessionId"),
                str_at(r, "runId"),
                str_at(&r["failure"], "code"),
            ]
            .join(" ")
            .to_lowercase()
        })
        .collect();
    m.logs.providers = providers.into_iter().collect();
    m.logs.models = models.into_iter().collect();
}
struct Filtered<'a> {
    rows: Vec<&'a Value>,
    counts: [usize; 4],
    selected: usize,
}
fn filtered(m: &State) -> Filtered<'_> {
    let text = m.value("log-query").to_lowercase();
    let terms = text.split_whitespace().collect::<Vec<_>>();
    let mut rows = Vec::new();
    let mut counts = [0; 4];
    let filters = [
        ("providerId", "log-provider"),
        ("model", "log-model"),
        ("status", "log-status"),
    ]
    .map(|(k, f)| (k, m.value(f)));
    for (i, row) in items(&m.data["logs"]).iter().enumerate() {
        if filters
            .iter()
            .any(|(k, v)| !v.is_empty() && str_at(row, k) != *v)
        {
            continue;
        }
        if !terms.is_empty()
            && !m
                .logs
                .index
                .get(i)
                .is_some_and(|text| terms.iter().all(|t| text.contains(t)))
        {
            continue;
        }
        for (n, (k, _, _)) in QUICK.iter().enumerate() {
            if quick(row, k) {
                counts[n] += 1
            }
        }
        if quick(row, m.value("log-quick")) {
            rows.push(row)
        }
    }
    let sort = m.value("log-sort");
    if matches!(sort, "firstText" | "ended") {
        rows.sort_by_key(|v| std::cmp::Reverse(v["milestones"][sort].as_u64()))
    }
    let selected = rows.iter().position(|v| v["id"] == m.selected).unwrap_or(0);
    Filtered {
        rows,
        counts,
        selected,
    }
}
fn percentile(sorted: &[u64], p: f64) -> Option<u64> {
    let rank = sorted.len().checked_sub(1)? as f64 * p;
    let low = sorted[rank.floor() as usize];
    Some(low + ((sorted[rank.ceil() as usize] - low) as f64 * rank.fract()).round() as u64)
}
struct Node {
    stage: usize,
    at: Option<u64>,
    start: u64,
    phase: usize,
}
impl Node {
    fn delta(&self) -> Option<u64> {
        self.at.map(|n| n.saturating_sub(self.start))
    }
    fn name(&self, m: &State) -> &'static str {
        let (_, zh, en) = STAGES[self.stage];
        m.title(zh, en)
    }
}
struct Trace {
    nodes: Vec<Node>,
    phase: [Option<u64>; 3],
    horizon: u64,
    longest: Option<usize>,
    bottleneck: Option<usize>,
    total: Option<u64>,
}
fn trace(r: &Value) -> Trace {
    let times = STAGES.map(|(key, _, _)| r["milestones"][key].as_u64());
    let ready = times[4];
    let first = times[6].into_iter().chain(times[7]).min();
    let total = times[8];
    let mut order = [0usize, 1, 2, 3, 4, 5, 6, 7, 8];
    order.sort_by_key(|&i| {
        (
            times[i..]
                .iter()
                .flatten()
                .next()
                .copied()
                .unwrap_or(u64::MAX),
            times[i].is_some(),
        )
    });
    let mut horizon = 0;
    let mut longest = None;
    let mut previous = 0;
    let nodes = order
        .iter()
        .enumerate()
        .map(|(idx, &stage)| {
            let at = times[stage];
            let start = horizon;
            if let Some(n) = at {
                horizon = n;
                if n.saturating_sub(start) > previous {
                    longest = Some(idx);
                    previous = n - start
                }
            }
            let phase = if at.zip(ready).is_some_and(|(n, r)| n <= r) {
                0
            } else if first.is_none() || at.zip(first).is_some_and(|(n, f)| n <= f) {
                1
            } else {
                2
            };
            Node {
                stage,
                at,
                start,
                phase,
            }
        })
        .collect();
    let phase = [
        ready,
        first.zip(ready).and_then(|(n, c)| n.checked_sub(c)),
        total.zip(first).and_then(|(n, c)| n.checked_sub(c)),
    ];
    let bottleneck =
        if total.is_some_and(|n| n > 0) && phase.iter().copied().sum::<Option<u64>>() == total {
            (0..3).rev().max_by_key(|&i| phase[i])
        } else {
            None
        };
    Trace {
        nodes,
        phase,
        horizon,
        longest,
        bottleneck,
        total,
    }
}

fn small_button(
    p: &Pal,
    key: &str,
    name: &str,
    ic: Option<&'static Icon>,
    active: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let c = if active { p.info } else { p.muted };
    let mut b = row()
        .key(format!("log-{key}"))
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .center()
        .h(30.)
        .px(9.)
        .gap(6.)
        .radius(6.)
        .border(
            1.,
            if active {
                p.info.alpha(0.28)
            } else {
                p.border_muted
            },
        )
        .fill(if active { p.info.alpha(0.09) } else { p.layer1 })
        .hover(p.hover);
    if let Some(ic) = ic {
        let size = if matches!(key, "report" | "raw" | "copy-json") {
            15.
        } else {
            14.
        };
        b = b.child(primitives::button_icon(ic, size, c))
    }
    b.child(label(name, SMALL, c)).on_press(f)
}
fn chip(
    p: &Pal,
    k: &str,
    name: &str,
    on: bool,
    compact: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    row()
        .key(format!("log-{k}"))
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .center()
        .gap(5.)
        .h(if compact { 23. } else { 28. })
        .px(if compact { 5. } else { 7. })
        .radius(5.)
        .hover(p.hover)
        .border(
            1.,
            if on {
                p.info.alpha(0.26)
            } else {
                p.layer1.alpha(0.)
            },
        )
        .fill(if on {
            p.info.alpha(0.09)
        } else {
            p.layer1.alpha(0.)
        })
        .child(label(name, CAPTION, if on { p.info } else { p.muted }))
        .on_press(f)
}
fn badge(text: &str, c: Color) -> El {
    row()
        .radius(4.)
        .px(5.)
        .py(1.)
        .border(1., c.alpha(0.19))
        .fill(c.alpha(0.08))
        .child(label(text, TINY, c))
}
fn dot(c: Color, live: bool) -> El {
    let mut dot = el().size(6., 6.).radius(3.).fill(c);
    if live {
        dot = dot.child(
            el().size(6., 6.)
                .absolute(0., 0.)
                .radius(3.)
                .fill(c)
                .sequence(Sequence::new(PULSE).repeating().fps(24.)),
        )
    }
    dot
}
fn state_dot(m: &State, p: &Pal, r: &Value) -> El {
    dot(
        status_ink(p, r),
        matches!(str_at(r, "status"), "queued" | "running" | "preparing"),
    )
    .role("img")
    .label(status(m, r).to_owned())
    .help(status(m, r).to_owned())
}
fn bar(p: &Pal, c: Color, width: f32, percent: f32) -> El {
    row().w(width).h(4.).radius(2.).fill(p.layer2).child(
        el().w(width * percent.clamp(0., 1.))
            .h(4.)
            .radius(2.)
            .fill(c),
    )
}
fn metrics(m: &State, p: &Pal, w: f32, rows: &[&Value]) -> (El, u64) {
    let t = |a, b| m.title(a, b);
    let mut first = rows
        .iter()
        .filter_map(|v| v["milestones"]["firstText"].as_u64())
        .collect::<Vec<_>>();
    first.sort_unstable();
    let mut sum = 0f64;
    let mut count = 0;
    let mut longest = None;
    let (mut completed, mut failed, mut reused, mut cold) = (0, 0, 0, 0);
    for row in rows {
        if let Some(ms) = row["milestones"]["ended"].as_u64() {
            sum += ms as f64;
            count += 1;
            longest = longest.max(Some(ms))
        }
        if row["status"] == "completed" {
            completed += 1
        }
        if abnormal(row) {
            failed += 1
        }
        if let Some(b) = row["runtime"]["reused"].as_bool() {
            if b { reused += 1 } else { cold += 1 }
        }
    }
    let p50 = percentile(&first, 0.5);
    let rate = ratio(reused, reused + cold);
    let success = ratio(completed, completed + failed);
    let cols = if w > 730. {
        4
    } else if w >= 340. {
        2
    } else {
        1
    };
    let values = [
        (
            t("请求数", "Requests"),
            rows.len().to_string(),
            format!("{} {failed}", t("失败 / 中断", "Failed / stopped")),
            p.text,
        ),
        (
            t("首字延迟   P50", "Time to first text   P50"),
            ms(p50),
            format!("P95  {}", ms(percentile(&first, 0.95))),
            tone(p, p50),
        ),
        (
            t("原生进程复用率", "Native process reuse"),
            percent(rate),
            format!(
                "{} {reused} · {} {cold}",
                t("复用", "Reused"),
                t("冷启动", "Cold")
            ),
            p.text,
        ),
        (
            t("平均总耗时", "Mean total"),
            duration((count > 0).then(|| (sum / count as f64).round() as u64)),
            format!("{}  {}", t("最长", "Longest"), duration(longest)),
            p.text,
        ),
    ];
    let mut area = card(p)
        .role("group")
        .label(t("请求统计", "Request telemetry"))
        .radius(10.);
    for (y, group) in values.chunks(cols).enumerate() {
        if y != 0 {
            area = area.child(rule(p))
        }
        let mut lane = row().w_full();
        for (x, (name, v, note, ink)) in group.iter().enumerate() {
            if x > 0 {
                lane = lane.child(el().size(1., 95.).fill(p.border_muted))
            }
            let mut number = row().w_full().h(30.).center_y().gap(8.).child(label(
                v,
                settings_font(22., 600.).lh(30.),
                *ink,
            ));
            if x == 0 && y == 0 {
                let r = success
                    .map(|_| format!("{} {}", percent(success), t("成功", "success")))
                    .unwrap_or_else(|| "—".into());
                number = number.child(
                    label(&r, TINY, if failed > 0 { p.danger } else { p.success }).help(t(
                        "成功率基于已结束的请求",
                        "Success rate among finished requests",
                    )),
                )
            }
            if x + y * cols == 2
                && let Some(rate) = rate
            {
                number = number.child(bar(p, p.success, 65., rate as f32))
            }
            let mut tip = label(note, CAPTION, p.faint);
            if x + y * cols == 1 {
                tip = tip.help(if m.english() {
                    format!("{} requests with first text recorded", first.len())
                } else {
                    format!("已记录首段正文的请求 {} 条", first.len())
                })
            } else if x + y * cols == 3 {
                tip = tip.help(ms(longest))
            }
            lane = lane.child(flex(
                col()
                    .w_full()
                    .px(17.)
                    .pt(12.)
                    .pb(13.)
                    .gap(3.)
                    .child(label(name, CAPTION, p.faint))
                    .child(number)
                    .child(tip),
            ))
        }
        area = area.child(lane)
    }
    (area, first.last().copied().unwrap_or(0))
}

pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    if s.settings.page == "usage" && s.settings.tab != "logs" {
        return usage_summary::poll(s, now, tx);
    }
    if s.settings.page != "usage" || s.settings.tab != "logs" {
        return false;
    }
    let logs = &mut s.settings.logs;
    let mut changed = false;
    if !logs.copied.is_empty() {
        if now >= logs.copied_until {
            logs.copied.clear();
            changed = true
        } else {
            tx.wake_at(logs.copied_until)
        }
    }
    if logs.live {
        let due = now >= logs.next;
        if due {
            logs.next = now + 4.
        }
        tx.wake_at(logs.next);
        if due && !s.settings.busy {
            s.settings.logs.silent = true;
            request(s, "logs", Value::Null);
            changed = true
        }
    }
    changed
}
fn export(s: &mut Desktop, tx: &mut Tx) {
    let rows = filtered(&s.settings).rows;
    if rows.is_empty() {
        return;
    }
    let opts = rune::FileDialogOptions {
        title: s.settings.title("导出 JSON", "Export JSON").into(),
        file_name: Some(format!(
            "nautilo-requests-{}.json",
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).format("%Y-%m-%d")
        )),
        directory: s.preferences_dir.clone(),
        ..Default::default()
    }
    .filter("JSON", &["json"])
    .add_to_recent(false);
    let data = serde_json::to_vec_pretty(&rows).unwrap_or_default();
    tx.save_file(opts, move |s: &mut Desktop, path, _| match path {
        Ok(Some(path)) => {
            if let Err(err) = std::fs::write(&path, &data) {
                s.settings.error = err.to_string()
            } else {
                s.settings.info = path.display().to_string()
            }
        }
        Err(err) => s.settings.error = err.to_string(),
        _ => (),
    })
}
pub(super) fn toolbar(m: &State, p: &Pal, w: f32, has_rows: bool) -> El {
    let logs = m.tab == "logs";
    let mut links = row().h(40.).center_y().gap(14.);
    for (key, name) in [
        ("sessions", m.title("会话汇总", "Session summary")),
        ("logs", m.title("请求日志", "Request logs")),
    ] {
        let on = logs == (key == "logs");
        let mut b = col()
            .key(format!("pref-usage-{key}"))
            .role("tab")
            .label(name.to_owned())
            .focusable(true)
            .center()
            .h(40.)
            .px(6.)
            .motion(Spring::NONE)
            .child(label(
                name,
                if on { STRONG } else { NAV },
                if on { p.text } else { p.muted },
            ));
        if on {
            b = b.child(
                el().key(format!("usage-line-{key}"))
                    .pin(Some(6.), None, Some(6.), Some(0.))
                    .h(2.)
                    .fill(p.text)
                    .matched("pref-usage-tab")
                    .matched_in_place()
                    .matched_motion(ease(0.18)),
            )
        }
        links = links.child(b.on_press(move |s: &mut Desktop, _: &mut Tx| {
            let m = &mut s.settings;
            if (m.tab == "logs") == (key == "logs") {
                return;
            }
            m.tab = key.into();
            m.selected.clear();
            m.limit = 50;
            m.logs = Default::default();
            m.menu = None;
            m.error.clear();
            m.info.clear();
            m.fields.clear();
            m.usage = Default::default();
            m.more = false;
            m.serial += 1;
            m.busy = false;
            if key == "logs" {
                request(s, "logs", Value::Null)
            } else {
                request(s, "list", Value::Null)
            }
        }));
    }
    let mut actions = row().flex_wrap().gap(6.).center_y();
    if logs {
        let c = if m.logs.live { p.success } else { p.faint };
        let live = row()
            .key("log-live")
            .focusable(true)
            .role("button")
            .label(m.title("实时追踪", "Live"))
            .h(30.)
            .px(9.)
            .gap(6.)
            .center()
            .radius(6.)
            .border(
                1.,
                if m.logs.live {
                    c.alpha(0.35)
                } else {
                    p.border_muted
                },
            )
            .fill(if m.logs.live { c.alpha(0.09) } else { p.layer1 })
            .hover(p.hover)
            .child(dot(c, m.logs.live))
            .child(label(
                m.title("实时追踪", "Live"),
                SMALL,
                if m.logs.live { c } else { p.muted },
            ))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                s.settings.logs.live = !s.settings.logs.live;
                s.settings.logs.next = s.clock + 4.;
                if s.settings.logs.live {
                    tx.wake_at(s.settings.logs.next);
                    if !s.settings.busy {
                        s.settings.logs.silent = true;
                        request(s, "logs", Value::Null)
                    }
                }
            });
        actions = actions.child(live).child(
            small_button(
                p,
                "export",
                m.title("导出 JSON", "Export JSON"),
                Some(&g::DOWNLOAD),
                false,
                export,
            )
            .disabled(!has_rows)
            .opacity(if has_rows { 1. } else { 0.45 }),
        )
    }
    let refreshing = m.busy && !m.logs.silent;
    actions = actions.child(
        small_button(
            p,
            "refresh",
            m.title("刷新", "Refresh"),
            Some(if refreshing {
                &g::LOADER_CIRCLE
            } else {
                &g::REFRESH_CW
            }),
            false,
            move |s, _| {
                s.settings.logs.silent = false;
                request(s, if logs { "logs" } else { "list" }, Value::Null)
            },
        )
        .disabled(refreshing)
        .opacity(if refreshing { 0.5 } else { 1. }),
    );
    if !logs {
        actions = usage_summary::actions(m, p, w)
    }
    let header = if w < (if logs { 545. } else { 715. }) {
        col().w_full().gap(6.).child(links).child(actions)
    } else {
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(links)
            .child(space())
            .child(actions)
    };
    col().w_full().child(header).child(rule(p))
}
fn filters(m: &State, p: &Pal, w: f32, counts: [usize; 4]) -> El {
    let t = |a, b| m.title(a, b);
    let mut search = field(
        m,
        p,
        "log-query",
        t(
            "搜索会话、模型、Harness、PID 或 ID",
            "Search title, model, Harness, PID or ID",
        ),
    )
    .label(t("搜索请求", "Search requests"))
    .h(34.);
    if !m.value("log-query").is_empty() {
        search = search.child(
            row()
                .key("log-clear")
                .role("button")
                .label(t("清除搜索", "Clear search"))
                .focusable(true)
                .size(18., 18.)
                .center()
                .child(icon(&g::X, 13.).color(p.faint))
                .on_press(|s: &mut Desktop, _: &mut Tx| s.settings.put("log-query", "")),
        )
    }
    let mut quick = row()
        .role("group")
        .label(t("快速筛选", "Quick filters"))
        .gap(4.)
        .center_y()
        .flex_wrap();
    for (i, (key, zh, en)) in QUICK.into_iter().enumerate() {
        let on = m.value("log-quick") == key || i == 0 && m.value("log-quick").is_empty();
        let mut button = chip(
            p,
            key,
            &format!("{}  {}", t(zh, en), counts[i]),
            on,
            false,
            move |s, _| s.settings.put("log-quick", key),
        );
        if key == "slow" {
            button = button.help(t("首段正文耗时超过 8 秒", "First text above 8 seconds"))
        }
        quick = quick.child(button);
    }
    let mut controls = row().gap(7.).center_y().flex_wrap();
    if w < 640. {
        controls = controls.w_full();
    }
    let mut providers = vec![(
        String::new(),
        t("全部 Harness", "All Harnesses").to_string(),
    )];
    providers.extend(
        m.logs
            .providers
            .iter()
            .map(|v| (v.clone(), provider_name(v).to_owned())),
    );
    let mut models = vec![(String::new(), t("全部模型", "All models").to_string())];
    models.extend(m.logs.models.iter().map(|v| (v.clone(), v.clone())));
    let names = |(k, a, b): (&str, &str, &str)| (k.to_string(), m.title(a, b).to_string());
    let mut statuses = vec![(String::new(), t("全部状态", "All statuses").to_string())];
    statuses.extend(STATUS.into_iter().map(names));
    for (key, opts, base) in [
        ("log-provider", providers, 132.),
        ("log-model", models, 107.),
        ("log-status", statuses, 107.),
        ("log-sort", SORT.into_iter().map(names).collect(), 116.),
    ] {
        let k = m.value(key);
        let sel = if k.is_empty() && key == "log-sort" {
            "latest"
        } else {
            k
        };
        let width = if w < 640. {
            ((w - 8.) * 0.5).floor()
        } else if !k.is_empty() && matches!(key, "log-provider" | "log-model") {
            180.
        } else {
            base
        };
        let name = match key {
            "log-provider" => "Harness",
            "log-model" => t("模型", "Model"),
            "log-status" => t("请求状态", "Request status"),
            _ => t("排序", "Sort"),
        };
        controls = controls.child(
            row().w(width).child(
                select(m, p, key, sel, "", opts, move |s, v| {
                    s.settings.put(key, &v)
                })
                .label(name)
                .h(34.),
            ),
        )
    }
    let mut main = row().w_full().center_y().gap(7.).flex_wrap().child(
        row()
            .min_w(if w <= 730. { w } else { 228. })
            .grow(1.)
            .child(search),
    );
    if w < 590. {
        main = main.child(col().w_full().child(quick))
    } else {
        main = main.child(quick)
    }
    main.child(controls)
}
fn choose_row(s: &mut Desktop, id: &str, narrow: bool) {
    let m = &mut s.settings;
    if m.selected != id {
        m.logs.failure = false;
        m.logs.copied.clear();
        m.logs.startup = false;
        m.logs.resources = false
    }
    m.selected = id.into();
    m.logs.drawer = narrow;
}
fn move_row(s: &mut Desktop, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(e.key, Key::Up | Key::Down) {
        return false;
    }
    let filtered = filtered(&s.settings);
    let i = if e.key == Key::Up {
        filtered.selected.saturating_sub(1)
    } else {
        filtered.selected + 1
    };
    if let Some(row) = filtered.rows.get(i) {
        let id = str_at(row, "id").to_string();
        choose_row(s, &id, false);
        let key = format!("trace-row-{id}");
        tx.focus(&key, false);
        tx.scroll_into_view_in("log-list", key)
    }
    true
}
fn runtime_badge(m: &State, p: &Pal, reused: bool) -> El {
    let (ic, c, s) = if reused {
        (&g::ZAP, p.success, m.title("复用", "Reused"))
    } else {
        (&g::SNOWFLAKE, p.warning, m.title("冷启动", "Cold start"))
    };
    row()
        .center_y()
        .gap(4.)
        .px(5.)
        .py(1.)
        .radius(4.)
        .border(1., c.alpha(0.19))
        .fill(c.alpha(0.08))
        .child(icon(ic, 10.).color(c))
        .child(label(s, TINY, c))
}
fn log_row(m: &State, p: &Pal, r: &Value, selected: bool, narrow: bool, max: u64) -> El {
    let id = str_at(r, "id").to_string();
    let name = title(m, r);
    let first = r["milestones"]["firstText"].as_u64();
    let total = r["milestones"]["ended"].as_u64();
    let context = [provider_name(str_at(r, "providerId")), str_at(r, "model")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let head = row()
        .w_full()
        .gap(7.)
        .center_y()
        .child(state_dot(m, p, r))
        .child(flex(label(name, STRONG, p.text).help(name.to_owned())))
        .child(label(&duration(total), CAPTION, p.muted).help(ms(total)));
    let mut tags = row().w_full().pl(13.).gap(7.).center_y().child(
        label(&context, TINY, p.faint)
            .help(context.clone())
            .min_w(0.)
            .shrink(),
    );
    if let Some(b) = r["runtime"]["reused"].as_bool() {
        tags = tags.child(runtime_badge(m, p, b))
    }
    let c = tone(p, first);
    let mut line = row()
        .w_full()
        .pl(13.)
        .gap(5.)
        .center_y()
        .child(label(m.title("首字", "TTFT"), TINY, p.faint))
        .child(label(&ms(first), TINY, c));
    if let Some(n) = first {
        line = line.child(bar(p, c, 56., n as f32 / max.max(1) as f32).help(m.title(
            "相对于筛选结果中的最长首字延迟",
            "Relative to the slowest matching first text",
        )))
    }
    let date = str_at(r, "createdAt");
    line = line
        .child(space())
        .child(label(&time_label(date, true), TINY, p.faint).help(time_label(date, false)));
    let mut b = col()
        .key(format!("trace-row-{id}"))
        .role("button")
        .label(name.to_owned())
        .focusable(selected)
        .motion(Spring::NONE)
        .w_full()
        .h(81.)
        .hover(p.hover);
    if selected {
        b = b.fill(p.info.alpha(0.09)).child(
            el().pin(Some(0.), Some(0.), None, Some(0.))
                .w(2.5)
                .fill(p.info),
        )
    }
    b.child(
        col()
            .w_full()
            .pt(9.)
            .pl(15.)
            .pr(14.)
            .gap(4.)
            .child(head)
            .child(tags)
            .child(line),
    )
    .child(space())
    .child(rule(p))
    .on_key(move_row)
    .on_press(move |s: &mut Desktop, _: &mut Tx| choose_row(s, &id, narrow))
}
fn sorted_list(m: &State, p: &Pal, data: &Filtered, max: u64, narrow: bool, width: f32) -> El {
    let mut header = row()
        .role("group")
        .label(m.title("按列排序", "Column sorting"))
        .w_full()
        .h(45.)
        .px(13.)
        .center_y()
        .gap(4.)
        .fill(p.layer2.alpha(0.46))
        .child(label(m.title("请求流", "Requests"), STRONG, p.text))
        .child(space());
    for (i, (id, zh, en)) in SORT.into_iter().enumerate() {
        let on = id == m.value("log-sort") || i == 0 && m.value("log-sort").is_empty();
        let name = m.title(["时间", "首字", "总耗时"][i], ["Time", "TTFT", "Total"][i]);
        let mut btn = chip(p, &format!("sort-{id}"), name, on, true, move |s, _| {
            s.settings.put("log-sort", id)
        })
        .help(m.title(zh, en).to_owned());
        if on {
            btn = btn.child(icon(&g::ARROW_DOWN, 11.).color(p.info))
        }
        header = header.child(btn)
    }
    let mut list = col()
        .role("region")
        .label(m.title("请求流", "Requests"))
        .w(width)
        .min_h(0.)
        .child(header)
        .child(rule(p));
    if data.rows.is_empty() {
        return list.child(col().w_full().h(165.).center().child(label(
            if m.busy {
                m.title("正在读取请求日志", "Loading request logs")
            } else {
                m.title("暂无匹配的请求记录", "No matching requests")
            },
            SMALL,
            p.faint,
        )));
    }
    let indices = std::rc::Rc::new(
        data.rows
            .iter()
            .filter_map(|row| m.logs.positions.get(str_at(row, "id")).copied())
            .collect::<Vec<_>>(),
    );
    let keys = indices.clone();
    let selected = data.selected;
    let palette = *p;
    let entries = col()
        .w_full()
        .key("request-log-rows")
        .growth(rune::GrowthSpec {
            spring: Spring::NONE,
            ..Default::default()
        })
        .virtual_rows::<Desktop>(
            indices.len(),
            81.,
            move |s, i| {
                format!(
                    "trace-row-{}",
                    str_at(&s.settings.data["logs"][keys[i]], "id")
                )
                .into()
            },
            move |s, i| {
                log_row(
                    &s.settings,
                    &palette,
                    &s.settings.data["logs"][indices[i]],
                    selected == i,
                    narrow,
                    max,
                )
            },
        );
    list = list.child(
        scroller("log-list")
            .bar(opencode_ui::scroller::Bar::MenuScroll)
            .build::<Desktop>(p, col().w_full().grow(1.).shrink().min_h(0.), entries),
    );
    list
}

fn set_copy(s: &mut Desktop, tx: &mut Tx, key: &str, value: String) {
    tx.copy(value);
    s.settings.logs.copied = key.into();
    s.settings.logs.copied_until = s.clock + 1.6;
    tx.wake_at(s.clock + 1.6);
}
fn resource_sections(m: &State, r: &Value, exporting: bool) -> Vec<(&'static str, Vec<String>)> {
    let t = |a, b| m.title(a, b);
    [
        (
            "observedTools",
            t(
                if exporting {
                    "实际观察的工具"
                } else {
                    "观察到的工具"
                },
                "Observed tools",
            ),
        ),
        ("nativeTools", t("原生报告的工具", "Native-reported tools")),
        ("suppliedTools", t("传入工具", "Supplied tools")),
        (
            "suppliedServers",
            t(
                if exporting {
                    "传入 MCP"
                } else {
                    "传入 MCP 服务"
                },
                "Supplied MCP servers",
            ),
        ),
        (
            "nativeServers",
            if exporting {
                t("原生 MCP", "Native MCP servers")
            } else {
                t("原生报告的 MCP 服务", "Native-reported MCP servers")
            },
        ),
    ]
    .into_iter()
    .filter_map(|(field, name)| {
        let entries = items(&r[field])
            .iter()
            .map(|v| {
                v.as_str().map(ToOwned::to_owned).unwrap_or_else(|| {
                    [str_at(v, "name"), str_at(v, "status")]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                })
            })
            .collect::<Vec<_>>();
        (!entries.is_empty()).then_some((name, entries))
    })
    .collect()
}
fn connection_label(r: &Value) -> String {
    let id = str_at(r, "connectionId");
    r["connectionRevision"]
        .as_u64()
        .map_or_else(|| id.to_owned(), |n| format!("{id} / {n}"))
}
fn report(m: &State, r: &Value) -> String {
    let t = |a, b| m.title(a, b);
    let trace = trace(r);
    let runtime = &r["runtime"];
    let mut lines = vec![format!("# {}\n", title(m, r))];
    for (k, v) in [
        ("Request ID", str_at(r, "id").to_owned()),
        ("Session ID", str_at(r, "sessionId").into()),
        ("Run ID", str_at(r, "runId").into()),
        (t("连接", "Connection"), connection_label(r)),
        ("Harness", str_at(r, "providerId").into()),
        (
            t("模型", "Model"),
            r["model"].as_str().unwrap_or("—").into(),
        ),
        (t("状态", "Status"), status(m, r).into()),
        (t("请求时间", "Started"), str_at(r, "createdAt").into()),
        (t("总耗时", "Total"), ms(trace.total)),
        (
            "PID",
            runtime["pid"]
                .as_u64()
                .map_or_else(String::new, |v| v.to_string()),
        ),
        (
            t("进程", "Process"),
            runtime["reused"]
                .as_bool()
                .map(|v| {
                    if v {
                        t("复用", "Reused")
                    } else {
                        t("冷启动", "Cold start")
                    }
                    .to_owned()
                })
                .unwrap_or_default(),
        ),
        ("Transport", str_at(runtime, "transport").into()),
        (
            t("进程附接", "Process attach"),
            runtime["attachMs"]
                .as_u64()
                .map(|v| ms(Some(v)))
                .unwrap_or_default(),
        ),
    ] {
        if !v.is_empty() {
            lines.push(format!("- {k}: {v}"))
        }
    }
    if let Some(i) = trace.bottleneck {
        lines.push(format!(
            "- {}: {} · {} ({:.0}%)",
            t("主要耗时", "Bottleneck"),
            t(PHASES[i].0, PHASES[i].1),
            ms(trace.phase[i]),
            trace.phase[i].unwrap_or(0) as f64 / trace.total.unwrap_or(1) as f64 * 100.
        ))
    } else if let Some(i) = trace.longest {
        let n = &trace.nodes[i];
        lines.push(format!(
            "- {}: {} · {}",
            t("已观测最长节点间隔", "Longest observed interval"),
            n.name(m),
            ms(n.delta())
        ))
    }
    for (i, (zh, en)) in PHASES.into_iter().enumerate() {
        if trace.phase[i].is_some() {
            lines.push(format!("- {}: {}", t(zh, en), ms(trace.phase[i])))
        }
    }
    lines.push(format!(
        "\n| {} | +Δ | @t |\n| --- | ---: | ---: |",
        t("节点", "Milestone")
    ));
    for n in trace.nodes {
        lines.push(format!(
            "| {} | {} | {} |",
            n.name(m),
            ms(n.delta()),
            ms(n.at)
        ))
    }
    lines.push(String::new());
    for (k, v) in resource_sections(m, r, true) {
        lines.push(format!("- {k}: {}", v.join(", ")))
    }
    let bindings = items(&r["mcp"]["servers"])
        .iter()
        .filter_map(|server| server["name"].as_str())
        .collect::<Vec<_>>();
    if !bindings.is_empty() {
        lines.push(format!(
            "- {}: {}",
            t("已绑定 MCP", "Bound MCP servers"),
            bindings.join(", ")
        ))
    }
    let f = &r["failure"];
    if !f.is_null() {
        lines.push(format!(
            "\n## {}\n\n{}",
            [str_at(f, "stage"), str_at(f, "code")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            str_at(f, "message")
        ))
    }
    lines.join("\n")
}
fn link(p: &Pal, key: &str, name: &str, f: impl Fn(&mut Desktop, &mut Tx) + 'static) -> El {
    row()
        .key(format!("trace-link-{key}"))
        .role("link")
        .label(name.to_owned())
        .focusable(true)
        .center_y()
        .gap(3.)
        .child(label(name, CAPTION, p.info))
        .child(icon(&g::ARROW_UP_RIGHT, 13.).color(p.info))
        .on_press(f)
}
fn goto_account(s: &mut Desktop, id: &str) {
    open(s, "accounts");
    s.settings.selected = id.into();
}
fn runtime_line(m: &State, p: &Pal, r: &Value) -> El {
    let t = |a, b| m.title(a, b);
    let v = &r["runtime"];
    let mut line = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(11.)
        .px(9.)
        .py(7.)
        .radius(7.)
        .border(1., p.border_muted)
        .fill(p.layer2.alpha(0.46));
    if let Some(reused) = v["reused"].as_bool() {
        let (glyph, ink, title) = if reused {
            (
                &g::ZAP,
                p.success,
                t("复用原生进程", "Native process reused"),
            )
        } else {
            (&g::SNOWFLAKE, p.warning, t("冷启动进程", "Cold start"))
        };
        line = line.child(
            row()
                .center_y()
                .gap(4.)
                .child(icon(glyph, 13.).color(ink))
                .child(label(title, settings_font(11., 600.).lh(16.), ink)),
        )
    }
    if let Some(n) = v["attachMs"].as_u64() {
        line = line.child(
            label(&ms(Some(n)), CAPTION, p.faint)
                .help(t("进程附接耗时", "Process attachment time").to_owned()),
        )
    }
    if let Some(n) = v["pid"].as_u64() {
        line = line.child(label(&format!("PID {n}"), CAPTION, p.faint))
    }
    let reason = match str_at(v, "reason") {
        "resident" => t("同身份常驻连接", "Same resident identity"),
        "first_use" => t("首次使用", "First use"),
        "configuration_changed" => t("配置身份已变化", "Configuration identity changed"),
        "session_changed" => t("原生会话已变化", "Native session changed"),
        "process_exited" => t("原生进程已退出", "Native process exited"),
        "transport_recovery" => t("恢复原生传输", "Native transport recovery"),
        "protocol_single_use" => t(
            "原生协议要求单次进程",
            "Protocol requires a single-use process",
        ),
        k => k,
    };
    for item in [str_at(v, "transport"), reason] {
        if !item.is_empty() {
            line = line.child(label(item, CAPTION, p.faint))
        }
    }
    if r["mcp"].is_object() && !m.logs.raw {
        line = line.child(space()).child(link(
            p,
            "handshake",
            t("MCP · 绑定进程与握手", "MCP · Processes & handshakes"),
            |s, tx| {
                s.settings.logs.resources = true;
                tx.scroll_into_view("trace-resources")
            },
        ))
    }
    line
}
fn disclosure(
    p: &Pal,
    key: &str,
    name: &str,
    expanded: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    row()
        .w_full()
        .key(format!("disclosure-{key}"))
        .focusable(true)
        .role("button")
        .label(name.to_owned())
        .h(24.)
        .center_y()
        .gap(7.)
        .child(
            icon(
                if expanded {
                    &g::CHEVRON_DOWN
                } else {
                    &g::CHEVRON_RIGHT
                },
                14.,
            )
            .color(p.faint),
        )
        .child(label(name, settings_font(12., 550.).lh(18.), p.text))
        .on_press(f)
}
fn trace_head(m: &State, p: &Pal, r: &Value, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let sid = str_at(r, "sessionId").to_string();
    let top = col()
        .gap(4.)
        .w_full()
        .child(
            text(title(m, r).to_owned())
                .w_full()
                .wrap()
                .font(settings_font(16., 600.).lh(22.4))
                .color(p.text),
        )
        .child(link(
            p,
            "session",
            t("打开会话", "Open conversation"),
            move |s, _| {
                if !sid.is_empty() {
                    close(s);
                    s.select(sid.clone())
                }
            },
        ));
    let copied = m.logs.copied == "report";
    let buttons = row()
        .gap(6.)
        .flex_wrap()
        .child(small_button(
            p,
            "report",
            if copied {
                t("已复制", "Copied")
            } else {
                t("复制诊断报告", "Copy report")
            },
            Some(if copied { &g::CHECK } else { &g::CLIPBOARD }),
            false,
            |s, tx| {
                let data = filtered(&s.settings);
                if let Some(row) = data.rows.get(data.selected) {
                    set_copy(s, tx, "report", report(&s.settings, row))
                }
            },
        ))
        .child(small_button(
            p,
            "raw",
            t("原始 JSON", "Raw JSON"),
            Some(&g::CODE2),
            m.logs.raw,
            |s, _| s.settings.logs.raw = !s.settings.logs.raw,
        ));
    let first = if w < 490. {
        col().w_full().gap(9.).child(top).child(buttons)
    } else {
        row().w_full().gap(9.).child(flex(top)).child(buttons)
    };
    let id = str_at(r, "id").to_string();
    let mut meta = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(10.)
        .child({
            let c = status_ink(p, r);
            row()
                .center_y()
                .gap(4.)
                .radius(4.)
                .px(5.)
                .py(1.)
                .border(1., c.alpha(0.19))
                .fill(c.alpha(0.08))
                .child(state_dot(m, p, r))
                .child(label(status(m, r), TINY, c))
        })
        .child(label(
            provider_name(str_at(r, "providerId")),
            CAPTION,
            p.faint,
        ));
    if let Some(model) = r["model"].as_str() {
        meta = meta.child(label(model, CAPTION, p.muted))
    }
    let short = format!(
        "ID {}{}",
        id.chars().take(8).collect::<String>(),
        if id.len() > 8 { "…" } else { "" }
    );
    meta = meta
        .child(
            row()
                .key("log-copy-id")
                .role("button")
                .label(if m.logs.copied == "id" {
                    t("已复制请求 ID", "Request ID copied")
                } else {
                    t("复制请求 ID", "Copy request ID")
                })
                .gap(4.)
                .center_y()
                .focusable(true)
                .help(id.clone())
                .child(label(&short, CAPTION, p.muted))
                .child(
                    icon(
                        if m.logs.copied == "id" {
                            &g::CHECK
                        } else {
                            &g::COPY
                        },
                        12.,
                    )
                    .color(p.faint),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| set_copy(s, tx, "id", id.clone())),
        )
        .child(
            label(&time_label(str_at(r, "createdAt"), false), CAPTION, p.faint)
                .help(str_at(r, "createdAt").to_owned()),
        );
    if let Some(account) = items(&m.data["accounts"])
        .iter()
        .find(|v| v["id"] == r["connectionId"])
    {
        let id = str_at(account, "id").to_string();
        let name = str_at(account, "name");
        meta = meta.child(
            row()
                .key("trace-link-account")
                .role("link")
                .label(name.to_string())
                .focusable(true)
                .help(t("当前连接名称", "Current connection name"))
                .child(label(name, CAPTION, p.muted))
                .on_press(move |s: &mut Desktop, _: &mut Tx| goto_account(s, &id)),
        )
    }
    let mut head = col()
        .w_full()
        .px(20.)
        .py(16.)
        .gap(11.)
        .child(first)
        .child(meta);
    let runtime = &r["runtime"];
    if runtime.is_object()
        && (runtime["reused"].is_boolean()
            || runtime["pid"].is_number()
            || runtime["attachMs"].is_number()
            || !str_at(runtime, "transport").is_empty()
            || !str_at(runtime, "reason").is_empty()
            || r["mcp"].is_object())
    {
        head = head.child(runtime_line(m, p, r))
    }
    let err = &r["failure"];
    if err.is_object() {
        let message = str_at(err, "message");
        let desc = [str_at(err, "stage"), str_at(err, "code")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let login = [
            "login_required",
            "unauthorized",
            "authentication_required",
            "not_logged_in",
            "auth_required",
            "login required",
            "401 unauthorized",
            "需要登录",
        ]
        .iter()
        .any(|s| format!("{desc} {message}").to_lowercase().contains(s));
        let mut failure = col()
            .w_full()
            .radius(7.)
            .padding(10.)
            .gap(6.)
            .fill(p.danger.alpha(0.07))
            .border(1., p.danger.alpha(0.22))
            .child(label(&desc, STRONG, p.danger))
            .child(
                text(message.lines().next().unwrap_or_default().to_owned())
                    .font(SMALL)
                    .w_full()
                    .wrap()
                    .color(p.danger),
            );
        if login {
            let cid = str_at(r, "connectionId").to_string();
            failure = failure.child(link(
                p,
                "reauth",
                t("重新登录", "Sign in again"),
                move |s, _| goto_account(s, &cid),
            ))
        }
        if login || message.lines().count() > 1 {
            failure = failure.child(disclosure(
                p,
                "failure",
                t("完整错误", "Full error"),
                m.logs.failure,
                |s, _| s.settings.logs.failure = !s.settings.logs.failure,
            ));
            if m.logs.failure {
                failure = failure.child(
                    text(message.to_owned())
                        .font(CAPTION)
                        .w_full()
                        .wrap()
                        .color(p.muted),
                )
            }
        }
        head = head.child(failure)
    }
    head
}

fn waterfall(m: &State, p: &Pal, r: &Value, width: f32) -> El {
    let t = |a, b| m.title(a, b);
    let data = trace(r);
    let compact = width < 445.;
    let mut heading = row().w_full().flex_wrap().gap(8.).center_y().child(label(
        t("执行链路瀑布流", "Request waterfall"),
        STRONG,
        p.text,
    ));
    let colors = [
        Color::srgb(if p.dark { 0x4cc3ff } else { 0x0476c9 }),
        p.info,
        p.success,
    ];
    let mut legend_colors = colors;
    if data.phase[1].is_some_and(|v| v > 10000) {
        legend_colors[1] = p.warning
    }
    let mut area = col()
        .role("region")
        .label(t("执行链路瀑布流", "Request waterfall"))
        .w_full()
        .px(20.)
        .py(16.);
    let total = data.total.unwrap_or_default().max(1) as f64;
    let share = |n: u64| {
        let ratio = n as f64 / total;
        if n > 0 && ratio < 0.001 {
            "<0.1%".to_string()
        } else {
            percent(Some(ratio))
        }
    };
    if let Some(n) = data.bottleneck {
        let (a, b) = PHASES[n];
        heading = heading.child(space()).child(badge(
            &format!(
                "{} · {} · {} · {}",
                t("主要耗时", "Bottleneck"),
                t(a, b),
                ms(data.phase[n]),
                share(data.phase[n].unwrap_or(0))
            ),
            p.warning,
        ));
    }
    area = area.child(heading);
    if data.bottleneck.is_some() {
        // Scale the colour bands from the left inside a constant-height track.
        let mut bar = row()
            .pin(Some(0.), Some(-45.), Some(0.), Some(-45.))
            .origin(0., 0.5)
            .sequence(Sequence::new(FILL).release())
            .gap(1.);
        for (i, d) in data.phase.iter().enumerate() {
            if let Some(n) = d.filter(|v| *v > 0) {
                bar = bar.child(
                    el().w(0.)
                        .h_full()
                        .grow((n as f64 / total * 1000.) as f32)
                        .help(format!(
                            "{} · {} · {}",
                            t(PHASES[i].0, PHASES[i].1),
                            ms(Some(n)),
                            share(n)
                        ))
                        .fill(legend_colors[i]),
                )
            }
        }
        area = area.child(
            el().mt(12.)
                .w_full()
                .h(10.)
                .radius(5.)
                .clip_soft(0.)
                .role("group")
                .label(t("各阶段耗时占比", "Phase duration shares"))
                .fill(p.layer2)
                .child(bar),
        )
    }
    let mut legend = if compact {
        col().w_full().gap(6.)
    } else {
        row().w_full().gap(8.)
    };
    for (i, (zh, en)) in PHASES.into_iter().enumerate() {
        let hint = if let (Some(v), Some(_)) = (data.phase[i], data.bottleneck) {
            format!(" · {}", share(v))
        } else {
            String::new()
        };
        let name = row()
            .gap(5.)
            .center_y()
            .child(el().size(6., 6.).radius(2.).fill(legend_colors[i]))
            .child(label(t(zh, en), TINY, p.muted));
        let dur = row()
            .gap(4.)
            .pl(11.)
            .child(label(&ms(data.phase[i]), TINY, p.text))
            .child(label(&hint, TINY, p.faint));
        legend = legend.child(if compact {
            row().w_full().child(name).child(space()).child(dur)
        } else {
            flex(col().w_full().gap(4.).child(name).child(dur))
        })
    }
    let log = m.logs.logarithmic;
    let controls = row()
        .w_full()
        .mt(15.)
        .mb(4.)
        .gap(5.)
        .center_y()
        .child(label(
            &format!(
                "{} · {}",
                t("累计时间", "Elapsed time"),
                ms(Some(data.horizon))
            ),
            TINY,
            p.faint,
        ))
        .child(space())
        .child(
            row()
                .role("group")
                .label(t("时间刻度", "Time scale"))
                .gap(2.)
                .padding(2.)
                .fill(p.layer2.alpha(0.44))
                .border(1., p.border_muted)
                .radius(6.)
                .child(chip(
                    p,
                    "linear",
                    t("线性", "Linear"),
                    !log,
                    true,
                    |s, _| s.settings.logs.logarithmic = false,
                ))
                .child(chip(
                    p,
                    "logarithmic",
                    t("对数", "Log"),
                    log,
                    true,
                    |s, _| s.settings.logs.logarithmic = true,
                )),
        );
    area = area.child(legend.mt(11.)).child(controls);
    let node_w = if compact { 91. } else { 112. };
    let time_w = if compact { 67. } else { 76. };
    let track_w = (width - 40. - node_w - 2. * time_w - 7.).max(1.);
    let align = |s: &str, c: Color| {
        row()
            .w(time_w)
            .pr(7.)
            .child(space())
            .child(label(s, TINY, c))
    };
    let hdr = row()
        .w_full()
        .h(26.)
        .center_y()
        .child(
            row()
                .w(node_w)
                .child(label(t("节点", "Milestone"), TINY, p.faint)),
        )
        .child(align("+Δ", p.faint).help(t(
            "与上一已记录节点的间隔",
            "Interval from previous recorded milestone",
        )))
        .child(align("@t", p.faint).help(t("从排队开始的累计耗时", "Elapsed from admission")))
        .child(label(t("时间分布", "Timeline"), TINY, p.faint).ml(7.));
    area = area.child(rule(p)).child(hdr);
    let at = |n: u64| {
        if data.horizon == 0 {
            0.
        } else if log {
            (n as f64).ln_1p() as f32 / (data.horizon as f64).ln_1p() as f32 * track_w
        } else {
            n as f32 / data.horizon as f32 * track_w
        }
    };
    for (i, n) in data.nodes.iter().enumerate() {
        let mut track = el().w(track_w).h(13.).ml(7.);
        for j in 0..=4 {
            track = track.child(
                el().absolute((track_w - 1.) * j as f32 / 4., 0.)
                    .size(1., 13.)
                    .fill(p.border_muted),
            )
        }
        if let Some(end) = n.at {
            let x = at(n.start);
            let point = end == n.start;
            let len = if point { 2. } else { (at(end) - x).max(0.5) };
            track = track.child(
                el().absolute(x.min((track_w - len).max(0.)), 4.)
                    .size(len, 6.)
                    .fill(colors[n.phase])
                    .opacity(if point { 0.7 } else { 1. })
                    .help(format!("{} → {}", ms(Some(n.start)), ms(n.at)))
                    .radius(3.),
            )
        }
        let line = row()
            .key(format!("log-node-{}", n.stage))
            .w_full()
            .center_y()
            .h(26.)
            .opacity(if n.at.is_some() { 1. } else { 0.53 })
            .child(row().w(node_w).child(label(n.name(m), TINY, p.muted)))
            .child(align(
                &format!(
                    "{}{}",
                    if n.delta().is_some_and(|d| d > 0) {
                        "+"
                    } else {
                        ""
                    },
                    ms(n.delta())
                ),
                if data.longest == Some(i) {
                    p.warning
                } else {
                    p.muted
                },
            ))
            .child(align(
                &format!("{}{}", if n.at.is_some() { "@" } else { "" }, ms(n.at)),
                p.faint,
            ))
            .child(track);
        area = area.child(rule(p)).child(line)
    }
    area
}
fn kv(p: &Pal, k: &str, v: &str) -> El {
    row()
        .w_full()
        .gap(10.)
        .child(
            col().w(143.).child(
                text(k.to_owned())
                    .w_full()
                    .wrap()
                    .font(CAPTION)
                    .color(p.faint),
            ),
        )
        .child(flex(
            text(v.to_owned())
                .w_full()
                .wrap()
                .font(CAPTION)
                .color(p.muted),
        ))
}
fn resources(m: &State, p: &Pal, r: &Value) -> El {
    let t = |a, b| m.title(a, b);
    let mut body = col().w_full();
    let timings = &r["runtime"]["startupTimings"];
    if timings.is_object() {
        let mut panel = col().w_full().px(20.).py(11.).gap(7.).child(disclosure(
            p,
            "timings",
            t("原生启动明细", "Native startup timings"),
            m.logs.startup,
            |s, _| s.settings.logs.startup = !s.settings.logs.startup,
        ));
        if m.logs.startup {
            let opening = &timings["openDetails"];
            for (name, k) in [
                (t("运行配置准备", "Runtime preparation"), "prepareMs"),
                (
                    t("加载原生运行环境", "Native runtime loading"),
                    "bootstrapMs",
                ),
                (t("打开原生会话", "Native session opening"), "sessionOpenMs"),
                (t("绑定提供方", "Provider binding"), "providerBindMs"),
                (t("等待原生插件", "Native plugin wait"), "loaderWaitMs"),
                (t("更新连接配置", "Provider update"), "providerUpdateMs"),
                (t("创建会话", "Session creation"), "sessionCreateMs"),
                (t("恢复 Agent", "Agent attachment"), "agentResolveMs"),
                (t("应用会话选项", "Session options"), "preferencesMs"),
            ] {
                if let Some(n) = timings[k].as_u64().or_else(|| opening[k].as_u64()) {
                    panel = panel.child(kv(p, name, &ms(Some(n))))
                }
            }
            let list = items(&opening["pendingPlugins"])
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            if !list.is_empty() {
                panel = panel.child(kv(p, t("等待插件", "Pending plugins"), &list))
            }
        }
        body = body.child(panel).child(rule(p))
    }
    let servers = items(&r["suppliedServers"])
        .iter()
        .filter_map(Value::as_str)
        .chain(
            items(&r["nativeServers"])
                .iter()
                .chain(items(&r["mcp"]["servers"]))
                .filter_map(|v| v["name"].as_str()),
        )
        .collect::<BTreeSet<_>>();
    let summary = disclosure(
        p,
        "resources",
        t("工具与连接", "Tools and connections"),
        m.logs.resources,
        |s, _| s.settings.logs.resources = !s.settings.logs.resources,
    )
    .child(label(
        &format!(
            "{} {} · MCP {}",
            t("观察到的工具", "Observed tools"),
            items(&r["observedTools"]).len(),
            servers.len()
        ),
        TINY,
        p.faint,
    ));
    let mut panel = col()
        .key("trace-resources")
        .w_full()
        .px(20.)
        .py(11.)
        .gap(9.)
        .child(summary);
    if m.logs.resources {
        if r["connectionId"].is_string() {
            panel = panel.child(kv(
                p,
                t("连接 ID / 版本", "Connection ID / revision"),
                &connection_label(r),
            ))
        }
        let sections = resource_sections(m, r, false);
        if sections.is_empty() && servers.is_empty() {
            panel = panel.child(note(
                p,
                t(
                    "本次请求未记录工具或 MCP 连接。",
                    "This request recorded no tools or MCP connections.",
                ),
            ))
        }
        for (name, v) in sections {
            panel = panel.child(kv(p, name, &v.join(" · ")))
        }
        let list = items(&r["mcp"]["servers"]);
        if !list.is_empty() {
            panel = panel
                .child(label(
                    t("绑定进程与握手", "Bound processes and handshakes"),
                    STRONG,
                    p.text,
                ))
                .child(note(
                    p,
                    t(
                        "计数为绑定进程的累计观测。",
                        "Counters are lifetime observations of bound processes.",
                    ),
                ))
        }
        for server in list {
            let mut b =
                card(p)
                    .padding(12.)
                    .gap(6.)
                    .child(label(str_at(server, "name"), STRONG, p.text));
            if items(&server["processes"]).is_empty() {
                b = b.child(note(p, t("尚未观测到进程", "No process observed")))
            }
            for process in items(&server["processes"]) {
                let value = |k: &str| {
                    if process[k].is_null() {
                        "—".into()
                    } else {
                        process[k].to_string()
                    }
                };
                b = b
                    .child(kv(
                        p,
                        "PID",
                        &format!(
                            "{} · {}{}",
                            value("pid"),
                            if process["reused"] == true {
                                t("复用", "Reused")
                            } else {
                                t("新建", "Created")
                            },
                            if process["shared"] == true {
                                t(" · 共享", " · Shared")
                            } else {
                                ""
                            }
                        ),
                    ))
                    .child(kv(
                        p,
                        t("客户端连接", "Client connections"),
                        &value("connections"),
                    ))
                    .child(kv(
                        p,
                        t(
                            "初始化 / 握手缓存命中",
                            "Initializations / handshake cache hits",
                        ),
                        &format!("{} / {}", value("initializations"), value("handshakeHits")),
                    ));
                if let Some(n) = process["initializeMs"].as_u64() {
                    b = b.child(kv(
                        p,
                        t("最近成功握手", "Last successful handshake"),
                        &ms(Some(n)),
                    ))
                }
            }
            panel = panel.child(b)
        }
        let mut links = row().w_full().gap(14.).flex_wrap();
        if let Some(id) = r["connectionId"].as_str() {
            let cid = id.to_string();
            links = links.child(link(
                p,
                "connection",
                t("连接配置", "Connection settings"),
                move |s, _| goto_account(s, &cid),
            ))
        }
        panel = panel.child(
            links
                .child(link(p, "mcp", "MCP", |s, _| open(s, "mcp")))
                .child(link(p, "skills", "Skills", |s, _| open(s, "skills"))),
        )
    }
    body.child(panel).child(rule(p))
}
fn trace_view(m: &State, p: &Pal, r: &Value, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let id = str_at(r, "id");
    let mut body = col()
        .w_full()
        .child(
            trace_head(m, p, r, w)
                .key(format!("trace-head-{id}"))
                .sequence(Sequence::new(ARRIVAL).release()),
        )
        .child(rule(p));
    if m.logs.raw {
        let json = serde_json::to_string_pretty(r).unwrap_or_default();
        let copied = m.logs.copied == "json";
        let h = row()
            .w_full()
            .center_y()
            .child(label(t("原始日志", "Raw log"), STRONG, p.text))
            .child(space())
            .child(small_button(
                p,
                "copy-json",
                if copied {
                    t("已复制", "Copied")
                } else {
                    t("复制 JSON", "Copy JSON")
                },
                Some(if copied { &g::CHECK } else { &g::COPY }),
                false,
                |s, tx| {
                    let data = filtered(&s.settings);
                    if let Some(row) = data.rows.get(data.selected) {
                        set_copy(
                            s,
                            tx,
                            "json",
                            serde_json::to_string_pretty(row).unwrap_or_default(),
                        )
                    }
                },
            ));
        body = body.child(
            col()
                .key(format!("trace-raw-{id}"))
                .sequence(Sequence::new(ARRIVAL).release())
                .w_full()
                .px(20.)
                .py(16.)
                .gap(9.)
                .child(h)
                .child(
                    col()
                        .w_full()
                        .padding(11.)
                        .radius(6.)
                        .fill(p.layer2.alpha(0.6))
                        .child(text(json).font(CAPTION).w_full().wrap().color(p.muted)),
                ),
        )
    } else {
        body = body
            .child(
                waterfall(m, p, r, w)
                    .key(format!("waterfall-{id}"))
                    .sequence(Sequence::new(ARRIVAL).release()),
            )
            .child(rule(p))
            .child(resources(m, p, r))
    }
    scroller(format!("trace-scroll-{}-{}", str_at(r, "id"), m.logs.raw))
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(p, col().w_full().grow(1.).min_h(0.).shrink(), body)
}
pub(super) fn view(m: &State, p: &Pal, w: f32, h: f32) -> El {
    let data = filtered(m);
    let narrow = w < 960.;
    let (telemetry, max) = metrics(m, p, w, &data.rows);
    let mut frame = row()
        .w_full()
        .h((h - 315.).clamp(430., 860.))
        .radius(11.)
        .clip_soft(0.)
        .border(1., p.border_muted)
        .fill(p.layer1)
        .child(sorted_list(
            m,
            p,
            &data,
            max,
            narrow,
            if narrow { w - 2. } else { 380. },
        ));
    if !narrow {
        let mut pane = col().w(0.).min_w(0.).min_h(0.).grow(1.);
        if let Some(row) = data.rows.get(data.selected) {
            pane = pane.child(trace_view(m, p, row, w - 383.))
        } else {
            pane = pane.child(col().w_full().grow(1.).center().child(label(
                m.title(
                    "选择请求查看执行链路",
                    "Select a request to inspect its trace",
                ),
                SMALL,
                p.faint,
            )))
        }
        frame = frame.child(el().w(1.).fill(p.border_muted)).child(pane)
    }
    col()
        .w_full()
        .gap(14.)
        .child(toolbar(m, p, w, !data.rows.is_empty()))
        .child(telemetry)
        .child(filters(m, p, w, data.counts))
        .child(frame)
}
pub(super) fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    s.settings.logs.drawer = false;
    tx.focus(format!("trace-row-{}", s.settings.selected), false)
}
pub(super) fn drawer(m: &State, p: &Pal, w: f32, h: f32, reduce: bool) -> Vec<El> {
    let data = filtered(m);
    let Some(r) = data.rows.get(data.selected) else {
        return Vec::new();
    };
    let width = w.min(620.);
    let fog = el()
        .sequence(Sequence::new(ARRIVAL).release())
        .key("log-overlay")
        .pin(Some(0.), Some(30.), Some(0.), Some(0.))
        .fill(p.bg_base.alpha(0.65))
        .on_press(dismiss);
    let title = row()
        .w_full()
        .px(16.)
        .py(10.)
        .center_y()
        .child(label(m.title("请求诊断", "Request trace"), STRONG, p.text))
        .child(space())
        .child(
            btn(p, "log-close", "", Some(&g::X), false, dismiss)
                .size(30., 30.)
                .px(0.),
        );
    let mut panel = col()
        .key("log-drawer")
        .absolute(w - width, 30.)
        .w(width)
        .h(h - 30.)
        .fill(p.layer1)
        .border(1., p.border_muted)
        .modal_tx(true, dismiss)
        .child(title)
        .child(rule(p))
        .child(trace_view(m, p, r, width - 2.));
    if !reduce {
        panel = panel.sequence(Sequence::new(SLIDE).release())
    }
    vec![fog, panel]
}
#[cfg(test)]
#[test]
fn settings_trace() {
    let sample = json!({"milestones":{"queued":0,"runtimeReady":400,"firstThinking":2500,"firstText":1000,"ended":3000}});
    let exported = report(
        &State::default(),
        &json!({"id":"sample","mcp":{"servers":[{"name":"tools"}]},"observedTools":["Read"]}),
    );
    assert!(exported.contains("已绑定 MCP: tools") && exported.contains("实际观察的工具: Read"));
    let t = trace(&sample);
    assert_eq!(t.phase, [Some(400), Some(600), Some(2000)]);
    assert_eq!(t.bottleneck, Some(2));
    assert!(t.nodes.iter().filter_map(|n| n.at).is_sorted());
    assert_eq!(percentile(&[10, 100, 130, 150], 0.5), Some(115));
    assert_eq!(percentile(&[10, 100, 130, 150], 0.95), Some(147));
    assert_eq!(
        trace(&json!({"milestones":{"runtimeReady":100,"ended":102}})).bottleneck,
        None
    )
}
