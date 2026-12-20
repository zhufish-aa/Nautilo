//! ContextUsageIndicator.tsx and the inline compact suggestion in Composer.tsx.
use super::*;
use rune::Beat;
use std::sync::OnceLock;
const ENTER: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., 3.).scale(0.985),
    Beat::new(0.16).easing(motion::OUT),
];
#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    hide_at: Option<f64>,
    pub total: Option<u64>,
    pub dismissed: HashMap<String, f64>,
}
impl State {
    pub fn close(&mut self) {
        self.open = false;
        self.hide_at = None
    }
    pub fn reset(&mut self) {
        self.close();
        self.total = None
    }
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if let Some(at) = self.hide_at {
            if now >= at {
                self.close();
                return true;
            }
            tx.wake_at(at);
        }
        false
    }
}
fn loading(s: &Desktop) -> bool {
    s.requests
        .values()
        .any(|r| r.epoch == s.epoch && matches!(r.action, Action::Compact(_)))
}
pub(crate) fn compact(s: &mut Desktop, typed: bool) {
    if s.busy() || loading(s) || s.sending() {
        return;
    }
    if let Some(cmd) = s.pending["compact"].as_str() {
        let input = json!({"commandId":cmd});
        s.error.clear();
        s.status.clear();
        s.command(Action::Compact(typed), "compact", input)
    }
}
fn hover(s: &mut Desktop, inside: bool, tx: &mut Tx) {
    if inside {
        if !s.usage.open
            && !s
                .requests
                .values()
                .any(|r| r.epoch == s.epoch && matches!(r.action, Action::Usage))
        {
            s.command(Action::Usage, "usage", json!({}))
        }
        s.usage.open = true;
        s.usage.hide_at = None
    } else if s.usage.open {
        let at = tx.clock().max(s.clock) + 0.15;
        s.usage.hide_at = Some(at);
        tx.wake_at(at);
    }
}
pub(super) fn tokens(value: Option<u64>) -> String {
    let Some(n) = value else {
        return "—".to_owned();
    };
    for (unit, suffix) in [(1_000_000_000, "B"), (1_000_000, "M"), (1000, "K")] {
        if n >= unit && n >= 100_000 {
            return format!(
                "{}{suffix}",
                format!("{:.1}", n as f64 / unit as f64).trim_end_matches(".0")
            );
        }
    }
    if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
fn ring(n: Option<f64>, tone: Color) -> El {
    static ARC: [OnceLock<Option<rune::OwnedIcon>>; 101] = [const { OnceLock::new() }; 101];
    let mut circle = el()
        .size(15.5, 15.5)
        .radius(8.)
        .border(2., tone.alpha(0.18))
        .center();
    let Some(n) = n else {
        return circle.child(el().size(2.5, 2.5).radius(2.).fill(tone.alpha(0.55)));
    };
    let i = n.round().clamp(0., 100.) as usize;
    if i == 0 {
        return circle;
    }
    if i == 100 {
        return circle.border(2., tone);
    }
    let arc=ARC[i].get_or_init(||{
        let a=std::f64::consts::TAU*i as f64/100.;
        let (x,y)=(12.+8.*a.sin(),12.-8.*a.cos());
        let svg=format!(r#"<svg viewBox="0 0 24 24" fill="none"><path d="M12 4 A8 8 0 {} 1 {x:.3} {y:.3}" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"/></svg>"#,u8::from(i>50));
        Icon::from_restricted_svg(format!("usage-{i}"),&svg).ok()
    });
    if let Some(shape) = arc {
        circle = circle.child(icon(shape.clone(), 20.).color(tone).absolute(-2.25, -2.25))
    }
    circle
}
fn values(s: &Desktop) -> (Option<u64>, Option<u64>, Option<f64>) {
    let v = &s.pending["context"];
    (
        v["contextUsed"].as_u64(),
        v["contextWindow"]
            .as_u64()
            .or_else(|| models::current_model(s)?["contextWindow"].as_u64())
            .filter(|&n| n > 0),
        dock::usage(s).map(|(_, _, n)| n),
    )
}
pub(super) fn trigger(s: &Desktop, p: &Pal) -> Option<El> {
    s.current()?;
    let (used, limit, n) = values(s);
    let tone = match n {
        None => p.faint,
        Some(x) if x >= 90. => p.danger,
        Some(x) if x >= 75. => p.warning,
        _ => p.info,
    };
    let hint = match (used, limit, n) {
        (_, _, _) if loading(s) => "上下文正在压缩中…".to_owned(),
        (_, _, Some(x)) => format!(
            "上下文 {} / {} tokens ({x:.0}%)",
            tokens(used),
            tokens(limit)
        ),
        (Some(_), _, _) => format!("当前上下文 {} tokens · 上限未知", tokens(used)),
        (_, Some(_), _) => format!(
            "上下文上限 {} tokens · 等待 Provider 返回使用量",
            tokens(limit)
        ),
        _ => "上下文使用量暂不可用".into(),
    };
    Some(
        el().key("usage-trigger")
            .role("button")
            .label("上下文用量")
            .help(hint)
            .expanded(s.usage.open)
            .size(32., 32.)
            .radius(16.)
            .focusable(true)
            .center()
            .hover(p.hover)
            .child(if loading(s) {
                icon(&g::REFRESH_CW, 15.)
                    .color(tone)
                    .sequence(Sequence::new(motion::SPIN).repeating().fps(30.))
            } else {
                ring(n, tone)
            })
            .on_hover_change(hover)
            .on_press(|s: &mut Desktop, tx: &mut Tx| hover(s, true, tx)),
    )
}
pub(super) fn compact_button(s: &Desktop, p: &Pal, banner: bool) -> El {
    let active = loading(s);
    let button = row()
        .gap(5.)
        .px(10.)
        .h(if banner { 24. } else { 28. })
        .center_y()
        .radius(if banner { 12. } else { 6. })
        .border(
            1.,
            if banner {
                p.warning.alpha(0.4)
            } else {
                p.border
            },
        )
        .fill(p.layer1)
        .child(label(
            if active {
                "压缩中…"
            } else if banner {
                "立即压缩"
            } else {
                "压缩"
            },
            SMALL,
            if banner { p.warning } else { p.text },
        ));
    if active || s.busy() || s.sending() {
        button.opacity(0.45)
    } else {
        button
            .hover(p.hover)
            .on_press(|s: &mut Desktop| compact(s, false))
    }
}
pub(crate) fn banner(s: &Desktop, p: &Pal) -> Option<El> {
    let (_, _, n) = dock::usage(s)?;
    if !s.pending["compact"].is_string()
        || n < 85.
        || s.usage
            .dismissed
            .get(&s.session)
            .is_some_and(|prev| n < prev + 5.)
    {
        return None;
    }
    Some(
        row()
            .key("compact-suggestion")
            .center_y()
            .gap(8.)
            .px(12.)
            .py(8.)
            .mt(12.)
            .ml(12.)
            .mr(12.)
            .radius(12.)
            .border(1., p.warning.alpha(0.3))
            .fill(p.warning.alpha(0.1))
            .child(
                label(
                    &format!("上下文已用 {n:.0}%，压缩后可继续顺畅对话"),
                    SMALL,
                    p.muted,
                )
                .min_w(0.)
                .shrink()
                .grow(1.),
            )
            .child(compact_button(s, p, true))
            .child(
                el().size(22., 22.)
                    .center()
                    .radius(10.)
                    .hover(p.hover)
                    .child(icon(&g::X, 14.).color(p.faint))
                    .on_press(move |s: &mut Desktop| {
                        s.usage.dismissed.insert(s.session.clone(), n);
                    }),
            ),
    )
}

pub(super) fn popover(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> El {
    let [x, y, aw, ah] =
        rune::memo::layout("usage-trigger").unwrap_or([w - 110., h - 85., 32., 32.]);
    let width = 320f32.min(w - 16.).max(120.);
    let left = (x + aw - width).clamp(8., (w - width - 8.).max(8.));
    let (used, limit, n) = values(s);
    let mut view = col()
        .key("context-usage")
        .role("dialog")
        .label("上下文用量")
        .w(width)
        .clip_soft(0.)
        .radius(14.)
        .fill(p.layer1)
        .border(1., p.border)
        .box_shadow(shadow(p, 14., 40., 0.07, 0.33))
        .on_hover_change(hover)
        .child(
            row()
                .center_y()
                .gap(8.)
                .px(19.)
                .mt(17.)
                .mb(13.)
                .child(icon(&g::LAYERS, 15.).color(p.text))
                .child(label("上下文", TITLE, p.text))
                .child(space())
                .child(
                    el().size(25., 25.)
                        .center()
                        .radius(5.)
                        .hover(p.hover)
                        .child(icon(&g::X, 15.).color(p.muted))
                        .on_press(|s: &mut Desktop, tx: &mut Tx| {
                            s.usage.close();
                            tx.focus("usage-trigger", false)
                        }),
                ),
        )
        .child(
            row()
                .px(22.)
                .gap(9.)
                .center_y()
                .child(label(
                    &tokens(used),
                    TextStyle::new(34., 550.).lh(44.),
                    p.text,
                ))
                .child(label(
                    &format!(
                        "/ {}",
                        if limit.is_some() {
                            tokens(limit)
                        } else {
                            "上限未知".into()
                        }
                    ),
                    NAV,
                    p.muted,
                )),
        );
    if let Some(x) = n {
        let len = (width - 96.).max(8.);
        view = view.child(
            row()
                .px(22.)
                .gap(13.)
                .mt(17.)
                .center_y()
                .child(
                    el().size(len, 5.).radius(4.).fill(p.hover).child(
                        el().size(len * (x / 100.) as f32, 5.)
                            .radius(4.)
                            .fill(if x >= 75. { p.warning } else { p.text })
                            .key("context-usage-bar")
                            .frame_motion(ease(if s.reduce_motion { 0. } else { 0.18 })),
                    ),
                )
                .child(label(&format!("{x:.0}%"), NAV, p.muted)),
        );
    }
    let mut stats = col().px(22.).mt(18.).mb(19.).gap(11.);
    for (title, value) in [
        (
            "可用空间",
            limit.zip(used).map(|(m, u)| m.saturating_sub(u)),
        ),
        ("累计用量", s.usage.total),
    ] {
        stats = stats.child(
            row()
                .center_y()
                .child(label(title, NAV, p.muted))
                .child(space())
                .child(label(&tokens(value), NAV, p.text)),
        );
    }
    view = view
        .child(stats)
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .px(19.)
                .py(12.)
                .center_y()
                .child(
                    row()
                        .center_y()
                        .gap(4.)
                        .child(label("会话用量", NAV, p.muted))
                        .child(icon(&g::ARROW_UP_RIGHT, 13.).color(p.muted))
                        .on_press(|s: &mut Desktop| s.navigate("session-usage", "")),
                )
                .child(space())
                .children(
                    s.pending["compact"]
                        .is_string()
                        .then(|| compact_button(s, p, false)),
                ),
        );
    view = if y >= 304. {
        view.pin(Some(left), None, None, Some(h - y + 10.))
    } else {
        view.absolute(left, (y + ah + 10.).min(h - 294.).max(8.))
    };
    if !s.reduce_motion {
        view = view.sequence(Sequence::new(ENTER).release())
    }
    view
}

#[test]
fn banner_tracks_threshold_dismissal_and_native_compact_support() {
    rune::ensure_el_hooks();
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s","projectId":"p"}]}]}}),
        true,
    );
    let p = theme(false);
    s.pending = json!({"context":{"contextUsed":850,"contextWindow":1000}});
    assert!(banner(&s, &p).is_none());
    s.pending["compact"] = json!("provider.compact");
    assert!(banner(&s, &p).is_some());
    s.usage.dismissed.insert("s".into(), 85.);
    assert!(banner(&s, &p).is_none());
    s.pending["context"]["contextUsed"] = json!(900);
    assert!(banner(&s, &p).is_some());
    assert!(trigger(&s, &p).is_some());
    assert_eq!(tokens(Some(12345)), "12,345");
    assert_eq!(tokens(Some(128000)), "128K");
}
