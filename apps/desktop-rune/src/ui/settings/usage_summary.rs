//! UsagePanel and UsageCharts. Values are aggregated on the Core request worker.
use super::*;
const FINE: TextStyle = settings_font(10.5, 450.).lh(15.);
const S: TextStyle = settings_font(11., 450.).lh(16.);
const MID: TextStyle = settings_font(11.5, 500.).lh(17.);
const H: TextStyle = settings_font(13., 600.).lh(19.);
const ACCOUNTING: &str = "用量按实际运行时间统计。缓存写入归入未缓存输入。只有完整拆分的记录才进入彩色分段，灰段表示有总量但缺少拆分。累计快照的历史基线只进全部时间的总量，不分配到某天。自定义单价优先，参考价按标准文本 API，费用不代表订阅或实际账单。";
#[derive(Default)]
pub(super) struct Usage {
    pub hover: Option<usize>,
    pub pending: Option<f64>,
    drill: Option<(String, String, String)>,
    sort: String,
    ascending: bool,
    by: String,
    cost: bool,
    expanded: String,
}
pub(super) fn schedule(s: &mut Desktop, tx: &mut Tx) {
    let m = &mut s.settings;
    let time = if m.value("search").is_empty() {
        s.clock
    } else {
        s.clock + 0.16
    };
    m.usage.pending = Some(time);
    m.usage.drill = None;
    m.limit = 50;
    m.serial += 1;
    m.busy = false;
    tx.wake_at(time)
}
pub(super) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    if let Some(t) = s.settings.usage.pending {
        if t > now {
            tx.wake_at(t)
        } else {
            s.settings.usage.pending = None;
            reload(s);
            return true;
        }
    }
    false
}
fn reload(s: &mut Desktop) {
    let m = &mut s.settings;
    m.limit = 50;
    m.busy = false;
    m.usage.pending = None;
    m.usage.hover = None;
    request(s, "list", Value::Null)
}
fn integer(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    out
}
pub(super) fn tokens(n: Option<u64>) -> String {
    match n {
        None => "—".into(),
        Some(n) if n >= 999950 => format!("{:.2}M", n as f64 / 1e6),
        Some(n) if n >= 1000 => format!("{:.1}K", n as f64 / 1e3),
        Some(n) => integer(n),
    }
}
fn usd(n: Option<f64>) -> String {
    match n {
        None => "—".into(),
        Some(n) if n > 0. && n < 0.0001 => "<$0.0001".into(),
        Some(n) if n > 0. && n < 0.01 => format!("${n:.4}").trim_end_matches('0').into(),
        Some(n) => format!("${n:.2}"),
    }
}
fn amount(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or_default()
}
fn series(v: &Value) -> [u64; 4] {
    let cached = amount(v, "cacheRead");
    let input = amount(v, "inputTokens");
    let output = amount(v, "outputTokens");
    let unknown = v["totalTokens"]
        .as_u64()
        .unwrap_or_else(|| amount(v, "total"))
        .saturating_sub(cached)
        .saturating_sub(input)
        .saturating_sub(output);
    [cached, input, output, unknown]
}
fn rate(v: &Value) -> Option<f64> {
    ratio(
        amount(v, "cacheRead") as usize,
        amount(v, "cacheBase") as usize,
    )
}
fn split_label(m: &State, v: &Value, exact: bool) -> String {
    let t = |a, b| m.title(a, b);
    if v["inputTokens"].is_null() {
        return t("这部分用量没有拆分明细", "Token breakdown unavailable").to_owned();
    }
    let [c, i, o, u] = series(v);
    let fmt = |n| if exact { integer(n) } else { tokens(Some(n)) };
    format!(
        "{} {} · {} {} · {} {}{}",
        t("缓存", "Cached"),
        fmt(c),
        t("未缓存输入", "Uncached input"),
        fmt(i),
        t("输出", "Output"),
        fmt(o),
        if u > 0 && exact {
            t(
                " · 仅统计有拆分记录的部分",
                " · Breakdown covers measured records only",
            )
        } else {
            ""
        }
    )
}
fn colors(p: &Pal) -> [Color; 4] {
    [p.info, p.warning, p.success, p.border]
}
fn split_bar(m: &State, p: &Pal, v: &Value, h: f32) -> El {
    let mut bar = row()
        .w_full()
        .h(h)
        .radius(h * 0.5)
        .clip_soft(0.)
        .fill(p.border)
        .help(split_label(m, v, true));
    for (n, c) in series(v).into_iter().zip(colors(p)) {
        if n > 0 {
            bar = bar.child(el().w(0.).min_w(0.).grow(n as f32).h(h).fill(c))
        }
    }
    bar
}
fn segments(
    p: &Pal,
    group: &str,
    choices: &[(&'static str, &str)],
    selected: &str,
    change: impl Fn(&mut Desktop, &'static str) + 'static,
) -> El {
    let mut group_el = row()
        .h(30.)
        .padding(2.)
        .center_y()
        .gap(1.)
        .radius(7.)
        .border(1., p.border_muted)
        .fill(p.layer2.alpha(0.56));
    let change = std::rc::Rc::new(change);
    for &(key, name) in choices {
        let active = key == selected;
        let handler = change.clone();
        let button = row()
            .key(format!("usage-{group}-{key}"))
            .focusable(true)
            .role("button")
            .label(name.to_owned())
            .center()
            .px(8.)
            .h(24.)
            .radius(5.)
            .motion(Spring::NONE)
            .hover(p.hover)
            .fill(p.info.alpha(if active { 0.14 } else { 0. }))
            .child(label(name, MID, if active { p.text } else { p.muted }))
            .on_press(move |s: &mut Desktop, _: &mut Tx| handler(s, key));
        group_el = group_el.child(button)
    }
    group_el
}
fn action(
    p: &Pal,
    key: &str,
    name: &str,
    ic: &'static Icon,
    link: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut a = row()
        .key(format!("usage-{key}"))
        .role(if link { "link" } else { "button" })
        .label(name.to_owned())
        .focusable(true)
        .center()
        .px(7.)
        .h(30.)
        .gap(5.)
        .radius(6.)
        .hover(p.hover);
    if !link {
        a = a.child(primitives::button_icon(ic, 14., p.muted))
    }
    if !name.is_empty() {
        a = a.child(label(name, MID, p.muted))
    }
    if link {
        a = a.child(icon(ic, 13.).color(p.muted))
    }
    a.on_press(f)
}
fn price(s: &mut Desktop, _: &mut Tx) {
    open(s, "accounts")
}
pub(super) fn actions(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let current = if m.value("period").is_empty() {
        "all"
    } else {
        m.value("period")
    };
    let seg = segments(
        p,
        "period",
        &[
            ("24h", "24h"),
            ("7d", t("7天", "7 days")),
            ("30d", t("30天", "30 days")),
            ("all", t("全部", "All")),
        ],
        current,
        |s, k| {
            s.settings.put("period", k);
            reload(s)
        },
    );
    row().gap(7.).center_y().flex_wrap().child(seg)
        .child(action(p,"accounting",if w<445.{""}else{t("统计口径","Accounting")},&g::INFO,false,|s,_|s.settings.more=!s.settings.more).help(t(ACCOUNTING,"Usage is attributed to runs. Cache writes are included in uncached input. Gray segments indicate missing splits. Estimates use custom rates or standard text API prices.").to_owned()))
        .child(action(p,"refresh",if w<445.{""}else{t("刷新","Refresh")},if m.busy{&g::LOADER_CIRCLE}else{&g::REFRESH_CW},false,|s,_|reload(s)).disabled(m.busy).opacity(if m.busy{0.45}else{1.}))
        .child(action(p,"prices",t("价格设置","Set prices"),&g::ARROW_UP_RIGHT,true,price))
}
fn empty(p: &Pal, name: &str) -> El {
    col()
        .w_full()
        .h(210.)
        .padding(14.)
        .center()
        .child(label(name, SMALL, p.muted))
}
fn kpis(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let summary = &m.data["summary"];
    let sessions = items(&m.data["rows"]).len();
    let recorded = amount(summary, "recorded");
    let priced = amount(summary, "priced");
    let counts = format!("{recorded} / {sessions} {}", t("会话", "sessions"));
    let rate = rate(summary);
    let values = [
        (
            t("已记录 Token", "Recorded tokens"),
            tokens(Some(amount(summary, "totalTokens"))),
            if summary["inputTokens"].is_number() {
                split_label(m, summary, false)
            } else {
                counts.clone()
            },
        ),
        (
            t("缓存效率", "Cache efficiency"),
            percent(rate),
            if rate.is_some() {
                format!(
                    "{} {} Token",
                    t("缓存命中", "Cached"),
                    tokens(summary["cacheRead"].as_u64())
                )
            } else {
                t("当前数据无缓存明细", "No cache breakdown").to_string()
            },
        ),
        (
            t("参考费用估算", "Reference cost estimate"),
            usd(Some(summary["cost"].as_f64().unwrap_or_default())),
            format!(
                "{} {priced} / {recorded} {}",
                t("已覆盖", "Covered"),
                t("已记录会话", "recorded sessions")
            ),
        ),
        (
            t("会话活跃度", "Session activity"),
            recorded.to_string(),
            format!("{} {}", amount(summary, "runs"), t("轮运行", "runs")),
        ),
    ];
    let cols = if w > 730. { 4 } else { 2 };
    let mut area = card(p)
        .role("group")
        .label(t("核心指标", "Usage summary"))
        .radius(12.);
    for (y, group) in values.chunks(cols).enumerate() {
        if y > 0 {
            area = area.child(rule(p))
        }
        let mut lane = row().w_full();
        for (x, (name, value, desc)) in group.iter().enumerate() {
            let i = y * cols + x;
            if x > 0 {
                lane = lane.child(el().w(1.).fill(p.border_muted))
            }
            let mut number = row().w_full().h(32.).gap(5.).center_y().child(label(
                value,
                settings_font(24., 650.).lh(32.),
                if i == 1 { p.info } else { p.text },
            ));
            if i == 3 {
                number = number.child(
                    label(
                        &format!("/ {sessions} {}", t("会话", "sessions")),
                        MID,
                        p.muted,
                    )
                    .mt(8.),
                )
            }
            let mut stats = col()
                .w_full()
                .px(17.)
                .py(14.)
                .gap(5.)
                .child(label(name, SMALL, p.muted))
                .child(number);
            if i == 0 && amount(summary, "totalTokens") > 0 {
                stats = stats.child(split_bar(m, p, summary, 4.))
            }
            stats = if i == 2 && priced == 0 {
                stats.child(
                    row()
                        .key("usage-set-price")
                        .center_y()
                        .gap(3.)
                        .focusable(true)
                        .child(label(t("配置单价", "Configure rates"), S, p.info))
                        .child(icon(&g::ARROW_UP_RIGHT, 12.).color(p.info))
                        .on_press(price),
                )
            } else {
                stats.child(
                    text(desc.clone())
                        .w_full()
                        .wrap()
                        .font(S)
                        .color(p.muted)
                        .help(if i == 0 {
                            split_label(m, summary, true)
                        } else {
                            desc.clone()
                        }),
                )
            };
            lane = lane.child(flex(stats))
        }
        area = area.child(lane)
    }
    area
}
fn chart_tooltip(m: &State, p: &Pal, v: &Value, x: f32, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let width = w.min(206.);
    let mut tip = col()
        .key("usage-tooltip")
        .absolute((x - 95.).clamp(0., (w - width).max(0.)), 1.)
        .w(width)
        .px(11.)
        .py(9.)
        .gap(2.)
        .border(1., p.border)
        .radius(8.)
        .box_shadow(shadow(p, 5., 14., 0.1, 0.32))
        .fill(p.layer1)
        .child(label(first(v, &["date", "label"]), MID, p.text).mb(2.));
    for (label_text, value) in [
        (
            t("总 Token", "Total tokens"),
            v["total"]
                .as_u64()
                .map(integer)
                .unwrap_or_else(|| "—".into()),
        ),
        (t("缓存读取", "Cached"), integer(amount(v, "cacheRead"))),
        (
            t("未缓存输入", "Uncached input"),
            integer(amount(v, "inputTokens")),
        ),
        (t("输出", "Output"), integer(amount(v, "outputTokens"))),
        (t("缓存命中率", "Cache hit rate"), percent(rate(v))),
        (t("会话", "Sessions"), integer(amount(v, "sessionsCount"))),
        (t("参考费用估算", "Cost estimate"), usd(v["cost"].as_f64())),
    ]
    .into_iter()
    .enumerate()
    .filter(|(i, _)| !(1..=3).contains(i) || v["inputTokens"].is_number())
    .map(|(_, v)| v)
    {
        tip = tip.child(
            row()
                .w_full()
                .child(label(label_text, S, p.muted))
                .child(space())
                .child(label(&value, S, p.text)),
        )
    }
    if series(v)[3] > 0 {
        tip = tip.child(label(
            t(
                "拆分只覆盖有明细的记录",
                "Breakdown covers measured records only",
            ),
            FINE,
            p.muted,
        ))
    }
    tip
}

fn trend(m: &State, p: &Pal, w: f32, px: f32) -> El {
    let t = |a, b| m.title(a, b);
    let points = items(&m.data["trend"]);
    let metric = m.usage.cost;
    let mut title = col()
        .min_w(0.)
        .grow(1.)
        .child(label(t("消耗趋势", "Usage trend"), H, p.text).py(3.));
    if !metric {
        let mut legend = row().w_full().center_y().gap(9.).flex_wrap();
        let unknown = points.iter().any(|v| series(v)[3] > 0);
        for (i, (name, c)) in [
            t("缓存", "Cached"),
            t("输入", "Input"),
            t("输出", "Output"),
            t("未拆分", "Unsplit"),
        ]
        .into_iter()
        .zip(colors(p))
        .enumerate()
        {
            if i < 3 || unknown {
                legend = legend.child(
                    row()
                        .gap(4.)
                        .center_y()
                        .child(el().size(6., 6.).radius(3.).fill(c))
                        .child(label(name, FINE, p.muted)),
                )
            }
        }
        title = title.child(legend)
    }
    let mut panel = card(p).radius(12.).px(px).py(18.).child(
        row()
            .w_full()
            .min_h(48.)
            .gap(8.)
            .child(title)
            .child(segments(
                p,
                "chart",
                &[("tokens", "Token"), ("cost", t("费用", "Cost"))],
                if metric { "cost" } else { "tokens" },
                |s, key| {
                    s.settings.usage.cost = key == "cost";
                    s.settings.usage.hover = None
                },
            )),
    );
    let field = if metric { "cost" } else { "total" };
    let max = points
        .iter()
        .filter_map(|v| v[field].as_f64())
        .reduce(f64::max);
    let Some(max) = max else {
        return panel.child(empty(
            p,
            if metric {
                t(
                    "此时间范围没有可归属日期的费用估算",
                    "No dated cost estimates in this range",
                )
            } else {
                t(
                    "此时间范围没有可归属日期的 Token 记录",
                    "No dated token records in this range",
                )
            },
        ));
    };
    let peak = max.max(1e-9);
    let exp = 10f64.powf((peak / 4.).log10().floor());
    let step = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .find(|v| *v * exp >= peak / 4.)
        .unwrap_or(10.)
        * exp;
    let scale = (step * 4.).max(if metric { 0.01 } else { 1. });
    let count = points.len();
    let band = (w - 58.).max(1.) / count as f32;
    let bar = (band * 0.68).clamp(0.6, 40.);
    let label_step = count.div_ceil((((w - 48.) / 50.) as usize).max(1)).max(1);
    let mut graph = el()
        .key("usage-trend")
        .w_full()
        .h(210.)
        .focusable(true)
        .role("img")
        .label(
            t(
                "消耗趋势，左右方向键查看时间桶",
                "Usage trend. Use arrow keys to inspect a bucket.",
            )
            .to_owned(),
        )
        .on_key(move |s: &mut Desktop, ev: &KeyEvent, _: &mut Tx| {
            let active = &mut s.settings.usage.hover;
            *active = match ev.key {
                Key::Left => Some(active.unwrap_or_default().saturating_sub(1)),
                Key::Right => Some((active.unwrap_or_default() + 1).min(count - 1)),
                Key::Escape => None,
                _ => return false,
            };
            true
        })
        .on_hover_change(|s: &mut Desktop, inside, _: &mut Tx| {
            if !inside {
                s.settings.usage.hover = None
            }
        });
    for i in 0..=4 {
        let y = 183. - 171. * i as f32 / 4.;
        let n = scale * i as f64 / 4.;
        let value = if metric {
            format!(
                "${}",
                format!("{n:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
            )
        } else {
            tokens(Some(n.round() as u64))
        };
        graph = graph.child(
            row()
                .absolute(0., y - 8.)
                .w(41.)
                .child(space())
                .child(label(&value, FINE, p.muted)),
        );
        let mut line = row().absolute(48., y).w((w - 58.).max(1.)).h(1.).gap(4.);
        for _ in 0..(((w - 58.) / 7.) as usize) {
            line = line.child(el().size(3., 1.).fill(p.border_muted))
        }
        graph = graph.child(line)
    }
    for (i, v) in points.iter().enumerate() {
        let x = 48. + band * (i as f32 + 0.5);
        let mut y = 183.;
        let values = if metric {
            [v["cost"].as_f64().unwrap_or_default(), 0., 0., 0.]
        } else {
            series(v).map(|n| n as f64)
        };
        let highest = values.iter().rposition(|n| *n > 0.);
        for (j, n) in values.into_iter().enumerate() {
            if n <= 0. {
                continue;
            }
            let height = (n / scale * 171.) as f32;
            y -= height;
            let radius = if Some(j) == highest {
                3f32.min(height * 0.5).min(bar * 0.5)
            } else {
                0.
            };
            graph = graph.child(
                el().absolute(x - bar * 0.5, y)
                    .size(bar, height)
                    .radius(radius)
                    .fill(colors(p)[j]),
            );
            if radius > 0. {
                graph = graph.child(
                    el().absolute(x - bar * 0.5, y + height - radius)
                        .size(bar, radius)
                        .fill(colors(p)[j]),
                )
            }
        }
        if i % label_step == 0 {
            graph = graph.child(row().absolute(x - 26., 190.).w(52.).center().child(label(
                str_at(v, "label"),
                FINE,
                p.muted,
            )))
        }
        graph = graph.child(
            el().key(format!("bucket-{i}"))
                .absolute(x - band * 0.5, 0.)
                .size(band, 210.)
                .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
                    if inside {
                        s.settings.usage.hover = Some(i)
                    } else if s.settings.usage.hover == Some(i) {
                        s.settings.usage.hover = None
                    }
                }),
        )
    }
    if let Some(i) = m.usage.hover
        && let Some(v) = points.get(i)
    {
        let x = 48. + band * (i as f32 + 0.5);
        graph = graph
            .child(
                el().absolute(x, 12.)
                    .size(1., 171.)
                    .fill(p.info.alpha(0.72)),
            )
            .child(chart_tooltip(m, p, v, x, w))
    }
    panel = panel.child(graph);
    panel
}
fn ranking(m: &State, p: &Pal, px: f32, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let key = if m.usage.by.is_empty() {
        "model"
    } else {
        &m.usage.by
    };
    let choices = [
        ("model", t("模型", "Model")),
        ("harness", "Harness"),
        ("projectName", t("项目", "Project")),
    ];
    let head = if w < 255. {
        col().gap(5.)
    } else {
        row().gap(8.).center_y()
    };
    let panel = card(p)
        .radius(12.)
        .grow(1.)
        .min_h(296.)
        .px(px)
        .py(18.)
        .child(
            col().w_full().min_h(48.).child(
                head.w_full()
                    .child(label(t("消耗分布", "Usage breakdown"), H, p.text))
                    .child(space())
                    .child(segments(p, "dimension", &choices, key, |s, v| {
                        s.settings.usage.by = v.into()
                    })),
            ),
        );
    let entries = items(&m.data["rank"][key]);
    let total = amount(&m.data["summary"], "totalTokens");
    if entries.is_empty() {
        return panel.child(empty(p, t("暂无用量可分组", "No usage to break down")));
    }
    let mut list = col().w_full().gap(2.);
    for (i, v) in entries.iter().take(6).enumerate() {
        let raw = str_at(v, "name");
        let name = if raw.is_empty() {
            t("未记录", "Unknown")
        } else if key == "harness" {
            provider_name(raw)
        } else {
            raw
        }
        .to_string();
        let id = v["id"].as_str().unwrap_or(raw).to_string();
        let key = key.to_string();
        let n = amount(v, "total");
        let share = if total > 0 {
            n as f64 / total as f64
        } else {
            0.
        };
        let line = row()
            .w_full()
            .gap(8.)
            .center_y()
            .child(flex(label(&name, MID, p.text)))
            .child(label(&tokens(Some(n)), MID, p.text))
            .child(
                row()
                    .w(47.)
                    .child(space())
                    .child(label(&percent(Some(share)), MID, p.muted)),
            );
        let track = row()
            .w_full()
            .h(4.)
            .radius(2.)
            .clip_soft(0.)
            .fill(p.border_muted)
            .child(
                el().w((w - 6.).max(0.) * (share.clamp(0., 1.) as f32))
                    .h(4.)
                    .radius(2.)
                    .fill(p.info.alpha(1. - i as f32 * 0.085)),
            );
        list = list.child(
            col()
                .key(format!("rank-entry-{i}"))
                .role("button")
                .label(name.clone())
                .help(name.clone())
                .focusable(true)
                .w_full()
                .px(3.)
                .py(4.)
                .gap(5.)
                .radius(4.)
                .hover(p.hover)
                .child(line)
                .child(track)
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.settings.usage.drill = Some((key.clone(), id.clone(), name.clone()));
                    s.settings.limit = 50;
                }),
        )
    }
    panel.child(list)
}
fn filtered(m: &State) -> Vec<&Value> {
    let mut list = items(&m.data["rows"])
        .iter()
        .filter(|row| {
            m.usage
                .drill
                .as_ref()
                .is_none_or(|(dimension, id, _)| match dimension.as_str() {
                    "projectName" => first(row, &["projectId", "projectName"]) == id,
                    "harness" => {
                        items(&row["harnesses"]).iter().any(|v| v == id)
                            || (items(&row["harnesses"]).is_empty() && str_at(row, "harness") == id)
                    }
                    _ => {
                        items(&row["models"]).iter().any(|v| v == id)
                            || (items(&row["models"]).is_empty() && str_at(row, "model") == id)
                    }
                })
        })
        .collect::<Vec<_>>();
    let k = sort_key(m);
    list.sort_by(|a, b| {
        let (a, b) = (sort_value(a, k), sort_value(b, k));
        if a.is_null() || b.is_null() {
            return a.is_null().cmp(&b.is_null());
        }
        let order = if k == "updatedAt" {
            a.as_str().cmp(&b.as_str())
        } else {
            a.as_f64()
                .partial_cmp(&b.as_f64())
                .unwrap_or(std::cmp::Ordering::Equal)
        };
        if m.usage.ascending {
            order
        } else {
            order.reverse()
        }
    });
    list
}
fn sort_key(m: &State) -> &str {
    if m.usage.sort.is_empty() {
        "updatedAt"
    } else {
        &m.usage.sort
    }
}
fn sort_value<'a>(v: &'a Value, k: &str) -> &'a Value {
    if k == "cost" && v["reportedCost"].is_number() {
        &v["reportedCost"]
    } else {
        &v[k]
    }
}
fn columns(w: f32) -> [f32; 6] {
    let small = w <= 445.;
    let compact = w <= 730.;
    let first = w * if small {
        0.31
    } else if compact {
        0.32
    } else {
        0.39
    };
    let end = if small {
        49.
    } else if compact {
        60.
    } else {
        86.
    };
    let col = (w - first - end) / if small { 3. } else { 4. };
    [first, col, if small { 0. } else { col }, col, col, end]
}
fn prices(m: &State, v: &Value) -> &'static str {
    match str_at(v, "costSource") {
        "reported" => m.title("CLI 报告的已知费用", "Known CLI-reported cost"),
        "configured" => m.title("按自定义单价估算", "Estimated from configured rates"),
        "reference" => m.title("按公开 API 参考价估算", "Estimated from public API rates"),
        "estimated" => m.title("运行记录中的估算费用", "Estimate recorded by runtime"),
        "mixed" => m.title(
            "合计已知的配置与参考估算",
            "Known configured and reference estimates",
        ),
        _ => "",
    }
}

fn table(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let list = filtered(m);
    let mut options = vec![(
        String::new(),
        t("全部 Agent 类型", "All agent harnesses").to_string(),
    )];
    options.extend(
        items(&m.data["harnesses"])
            .iter()
            .filter_map(Value::as_str)
            .map(|k| (k.to_string(), provider_name(k).to_owned())),
    );
    let mut head = row()
        .w_full()
        .px(15.)
        .py(12.)
        .gap(9.)
        .flex_wrap()
        .center_y()
        .child(
            row()
                .gap(6.)
                .center_y()
                .child(label(t("会话明细", "Session details"), H, p.text))
                .child(label(&list.len().to_string(), S, p.muted)),
        )
        .child(space());
    let children = m.value("children") != "hide";
    let mut mark = el()
        .size(13., 13.)
        .radius(3.)
        .center()
        .border(1., if children { p.info } else { p.border });
    if children {
        mark = mark
            .fill(p.info)
            .child(icon(&g::CHECK, 11.).color(Color::WHITE))
    }
    let filters = row()
        .flex_wrap()
        .gap(7.)
        .center_y()
        .child(
            row().w(220f32.min(w - 32.)).child(
                field(
                    m,
                    p,
                    "search",
                    t(
                        "搜索会话、模型、项目…",
                        "Search sessions, models, projects…",
                    ),
                )
                .h(30.)
                .label(t("搜索会话或模型", "Search sessions or models"))
                .px(8.)
                .radius(6.),
            ),
        )
        .child(
            row().w(152.).child(
                select(
                    m,
                    p,
                    "usage-provider",
                    m.value("harness"),
                    "",
                    options,
                    |s, v| {
                        s.settings.put("harness", &v);
                        s.settings.usage.drill = None;
                        reload(s)
                    },
                )
                .label(t("Agent 类型筛选", "Agent harness filter"))
                .h(30.)
                .radius(6.),
            ),
        )
        .child(
            row()
                .key("usage-include-children")
                .gap(6.)
                .center_y()
                .focusable(true)
                .role("checkbox")
                .label(t("含子 Agent 会话", "Include child sessions").to_owned())
                .child(mark)
                .child(label(
                    t("含子 Agent 会话", "Include child sessions"),
                    MID,
                    p.muted,
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.settings
                        .put("children", if children { "hide" } else { "" });
                    reload(s)
                }),
        );
    head = head.child(if w < 685. {
        col().w_full().child(filters)
    } else {
        filters
    });
    let mut body = card(p)
        .key("usage-table")
        .radius(12.)
        .child(head.key("usage-table-toolbar"))
        .child(rule(p).key("usage-filter-divider"));
    if let Some((_, _, name)) = &m.usage.drill {
        body = body.child(
            row().key("usage-drill").w_full().px(15.).pt(9.).child(
                row()
                    .key("usage-drill-clear")
                    .role("button")
                    .focusable(true)
                    .label(t("清除排行筛选", "Clear breakdown filter"))
                    .help(t("清除排行筛选", "Clear breakdown filter"))
                    .px(7.)
                    .h(24.)
                    .gap(5.)
                    .radius(5.)
                    .fill(p.info.alpha(0.09))
                    .center_y()
                    .child(label(name, S, p.info))
                    .child(icon(&g::X, 12.).color(p.info))
                    .on_press(|s: &mut Desktop, _: &mut Tx| s.settings.usage.drill = None),
            ),
        )
    }
    let widths = columns(w - 2.);
    let pad = if w <= 730. { 5. } else { 10. };
    let first_pad = if w <= 730. { 8. } else { 15. };
    let mut titles = row().w_full().h(34.).center_y();
    for (i, (name, key)) in [
        (t("会话 / 模型", "Session / model"), ""),
        (t("Token 用量", "Tokens"), "totalTokens"),
        (t("缓存率", "Cache hit"), ""),
        (t("费用 (USD)", "Cost (USD)"), "cost"),
        (t("最近活跃", "Last active"), "updatedAt"),
        (t("状态", "Status"), ""),
    ]
    .into_iter()
    .enumerate()
    {
        if widths[i] <= 0. {
            continue;
        }
        let mut cell = row()
            .w(widths[i])
            .pl(if i == 0 { first_pad } else { pad })
            .pr(if i == 5 { first_pad } else { pad })
            .gap(3.)
            .center_y();
        if i > 0 {
            cell = cell.child(space())
        }
        let active = sort_key(m) == key;
        cell = cell.child(label(name, S, if active { p.text } else { p.muted }));
        if active {
            cell = cell.child(
                icon(
                    if m.usage.ascending {
                        &g::ARROW_UP
                    } else {
                        &g::ARROW_DOWN
                    },
                    12.,
                )
                .color(p.text),
            )
        }
        if !key.is_empty() {
            cell = cell
                .key(format!("usage-sort-{key}"))
                .focusable(true)
                .role("button")
                .label(name.to_owned())
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    let m = &mut s.settings;
                    m.usage.ascending = sort_key(m) == key && !m.usage.ascending;
                    m.usage.sort = key.into();
                    m.limit = 50
                })
        }
        titles = titles.child(cell)
    }
    body = body.child(titles.key("usage-table-columns"));
    let limit = m.limit.max(50);
    let style = if w <= 445. { FINE } else { SMALL };
    for v in list.iter().take(limit) {
        let sid = str_at(v, "sessionId").to_string();
        let expanded = m.usage.expanded == sid;
        let row_key = format!("usage-row-{sid}");
        let title = if str_at(v, "title").is_empty() {
            t("未命名会话", "Untitled session")
        } else {
            str_at(v, "title")
        };
        let context = [
            str_at(v, "projectName"),
            provider_name(str_at(v, "harness")),
            str_at(v, "model"),
        ]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let title_button = row()
            .key(format!("usage-session-{sid}"))
            .w_full()
            .center_y()
            .gap(4.)
            .help(title.to_owned())
            .focusable(true)
            .expanded(expanded)
            .role("button")
            .label(title.to_owned())
            .child(
                icon(
                    if expanded {
                        &g::CHEVRON_DOWN
                    } else {
                        &g::CHEVRON_RIGHT
                    },
                    13.,
                )
                .color(p.muted),
            )
            .child(label(
                title,
                settings_font(if w < 445. { 10. } else { 12. }, 600.).lh(18.),
                p.text,
            ))
            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                s.settings.usage.expanded = if expanded { String::new() } else { sid.clone() }
            });
        let mut line = row()
            .w_full()
            .center_y()
            .py(8.)
            .hover(p.text.alpha(0.03))
            .child(
                col()
                    .w(widths[0])
                    .pl(first_pad)
                    .pr(pad)
                    .gap(2.)
                    .child(title_button)
                    .child(label(&context, FINE, p.muted).help(context.clone()).ml(17.)),
            );
        let n = v["totalTokens"].as_u64();
        let mut value = col().gap(3.).child(label(&tokens(n), style, p.text));
        if n.is_some_and(|n| n > 0) {
            value = value.child(
                row()
                    .w(64f32.min(widths[1] - pad * 2.))
                    .child(split_bar(m, p, v, 3.)),
            )
        }
        let end = |i: usize, child: El| {
            row()
                .w(widths[i])
                .pr(if i == 5 { first_pad } else { pad })
                .center_y()
                .child(space())
                .child(child)
        };
        line = line.child(end(1, value));
        let hit = rate(v);
        if widths[2] > 0. {
            line = line.child(end(
                2,
                label(
                    &percent(hit),
                    style,
                    if hit.is_some_and(|v| v >= 0.7) {
                        p.info
                    } else {
                        p.text
                    },
                ),
            ))
        }
        let date = str_at(v, "updatedAt");
        let date_label = date
            .parse::<chrono::DateTime<chrono::Utc>>()
            .map(crate::settings_api::local_time)
            .map(|d| d.format("%-m/%-d %H:%M").to_string())
            .unwrap_or_else(|_| "—".into());
        line = line
            .child(end(
                3,
                label(&usd(sort_value(v, "cost").as_f64()), style, p.text)
                    .help(prices(m, v).to_owned()),
            ))
            .child(end(4, label(&date_label, S, p.muted).help(date.to_owned())))
            .child(end(
                5,
                row()
                    .gap(if w < 445. { 3. } else { 5. })
                    .center_y()
                    .child(el().size(5., 5.).radius(2.5).fill(if n.is_some() {
                        p.success
                    } else {
                        p.faint
                    }))
                    .child(label(
                        if n.is_some() {
                            t("已记录", "Recorded")
                        } else {
                            t("未记录", "Unrecorded")
                        },
                        if w < 445. {
                            settings_font(9., 450.).lh(14.)
                        } else {
                            S
                        },
                        p.muted,
                    )),
            ));
        body = body
            .child(rule(p).key(format!("{row_key}-divider")))
            .child(line.key(row_key.clone()));
        if expanded {
            let mut details = col()
                .w_full()
                .px(first_pad)
                .py(10.)
                .gap(6.)
                .fill(p.layer2.alpha(0.36));
            for (k, value) in [
                (
                    t("用量构成", "Token breakdown"),
                    Some(split_label(m, v, true)),
                ),
                (t("缓存率", "Cache hit"), hit.map(|_| percent(hit))),
                (
                    t("其中缓存写入", "Cache writes within input"),
                    v["cacheWriteTokens"].as_u64().map(integer),
                ),
                (
                    t("费用来源", "Cost source"),
                    (!prices(m, v).is_empty()).then(|| prices(m, v).to_string()),
                ),
            ] {
                if let Some(value) = value {
                    details = details.child(
                        row()
                            .w_full()
                            .gap(12.)
                            .child(col().w(90.).child(label(k, SMALL, p.muted)))
                            .child(flex(text(value).font(SMALL).w_full().wrap().color(p.text))),
                    )
                }
            }
            body = body
                .child(rule(p).key(format!("{row_key}-details-divider")))
                .child(details.key(format!("{row_key}-details")))
        }
    }
    if list.is_empty() {
        body = body.child(rule(p).key("usage-empty-divider")).child(
            row()
                .key("usage-empty")
                .w_full()
                .py(11.)
                .center()
                .child(label(
                    if m.busy {
                        t("正在读取用量…", "Loading usage…")
                    } else {
                        t("没有匹配的会话", "No matching sessions")
                    },
                    SMALL,
                    p.muted,
                )),
        )
    }
    if list.len() > limit {
        body = body.child(rule(p).key("usage-more-divider")).child(
            row()
                .key("usage-more")
                .w_full()
                .py(11.)
                .center()
                .hover(p.hover)
                .child(label(
                    t("加载更多会话", "Show more sessions"),
                    SMALL,
                    p.muted,
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| s.settings.limit = limit + 50),
        )
    }
    body
}
pub(super) fn view(m: &State, p: &Pal, w: f32) -> El {
    let mut body = col()
        .w_full()
        .gap(16.)
        .child(request_logs::toolbar(m, p, w, false).key("usage-toolbar"));
    let count = amount(&m.data, "unpriced");
    if m.more {
        body=body.child(text(m.title(ACCOUNTING,"Colors indicate measured breakdowns. Cost estimates are based on configured rates and public API rates.").to_string()).key("usage-accounting").font(SMALL).color(p.muted).w_full().wrap())
    }
    let mut notes = row().w_full().gap(12.).center_y().flex_wrap();
    if !m.usage_session.is_empty() {
        let title = m.title("← 查看全部会话", "← View all sessions");
        notes = notes.child(
            row()
                .key("usage-all-sessions")
                .role("button")
                .focusable(true)
                .label(title)
                .child(label(title, MID, p.info))
                .on_press(|s: &mut Desktop, _: &mut Tx| {
                    s.settings.usage_session.clear();
                    s.settings.usage.drill = None;
                    reload(s)
                }),
        );
    }
    if count > 0 {
        notes = notes.child(
            row()
                .key("usage-unpriced")
                .center_y()
                .gap(4.)
                .child(label(
                    &format!(
                        "{count} {}",
                        m.title(
                            "个模型的用量未匹配单价",
                            "models have usage without matching prices"
                        )
                    ),
                    MID,
                    p.info,
                ))
                .child(icon(&g::ARROW_UP_RIGHT, 12.).color(p.info))
                .on_press(price),
        )
    }
    if !m.error.is_empty() {
        notes = notes.child(
            label(
                m.title(
                    "用量读取失败，请刷新或检查后端版本",
                    "Could not read usage. Refresh or check the backend version.",
                ),
                MID,
                p.danger,
            )
            .role("status")
            .help(m.error.clone()),
        );
    }
    if count > 0 || !m.usage_session.is_empty() || !m.error.is_empty() {
        body = body.child(notes.key("usage-notes"))
    }
    let charts = if w <= 730. {
        col()
            .w_full()
            .gap(16.)
            .child(trend(m, p, w - 28., 13.))
            .child(ranking(m, p, 13., w - 28.))
    } else {
        let a = (w - 16.) * 1.6 / 2.6;
        let b = w - 16. - a;
        row()
            .w_full()
            .gap(16.)
            .child(col().w(a).child(trend(m, p, a - 42., 20.)))
            .child(col().w(b).child(ranking(m, p, 20., b - 42.)))
    };
    body.child(kpis(m, p, w).key("usage-kpis"))
        .child(charts.key("usage-charts"))
        .child(table(m, p, w))
}
