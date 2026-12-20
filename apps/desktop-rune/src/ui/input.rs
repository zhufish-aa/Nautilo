use super::*;

pub fn submit(s: &Desktop, p: &Pal, stop: bool, live: bool) -> El {
    static ARC: Icon = Icon::svg(
        "nautilo-stop-arc",
        r#"<svg viewBox="0 0 24 24" fill="none"><path d="M12 2a10 10 0 0 1 10 10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"#,
    );
    let title = if stop {
        "停止"
    } else if s.busy() {
        "Enter 引导 · Ctrl+Enter 排队 · Shift+Enter 换行"
    } else {
        "发送"
    };
    let mut b = el()
        .key(if stop { "stop-action" } else { "submit" })
        .role("button")
        .label(title)
        .help(title)
        .size(34., 34.)
        .radius(10.)
        .center();
    if live {
        b = tactile(b)
            .press_scale(0.91)
            .focusable(true)
            .on_hover_change(|s: &mut Desktop, hover, tx| {
                s.hover_send = hover;
                tx.animated();
            });
    }
    if stop {
        return b
            .fill(p.text.alpha(0.07))
            .child(
                el().key("stop")
                    .size(10., 10.)
                    .radius(2.5)
                    .fill(p.muted)
                    .sequence(Sequence::new(motion::STOP).release()),
            )
            .child(
                icon(&ARC, 24.)
                    .absolute(5., 5.)
                    .color(p.muted)
                    .sequence(Sequence::new(motion::SPIN).repeating().fps(30.)),
            );
    }
    let launch = s.fx.launching();
    if live || launch {
        b = b
            .linear_gradient(
                135_f32.to_radians(),
                [(0., Color::srgb(0x3b82f6)), (1., Color::srgb(0x4f46e5))],
            )
            .box_shadow(Shadow {
                y: 2.,
                blur: 8.,
                color: p.info.alpha(0.22),
                ..Default::default()
            });
    } else {
        b = b.fill(p.text.alpha(0.05));
    }
    if launch {
        b = b
            .sequence(Sequence::new(motion::SEND).release())
            .child(
                el().key("ripple")
                    .absolute(0., 0.)
                    .size(34., 34.)
                    .radius(12.)
                    .border(1., p.info.alpha(0.7))
                    .inert()
                    .sequence(Sequence::new(motion::RIPPLE)),
            )
            .child(
                el().key("trail")
                    .absolute(16., 18.)
                    .size(2., 12.)
                    .radius(1.)
                    .fill(Color::WHITE)
                    .inert()
                    .sequence(Sequence::new(motion::TRAIL)),
            )
            .child(
                icon(&g::ARROW_UP, 18.)
                    .key("launch-arrow")
                    .color(Color::WHITE)
                    .sequence(Sequence::new(motion::ARROW)),
            );
    } else if live {
        if s.hover_send && !s.reduce_motion {
            b = b.child(
                el().absolute(0., 0.)
                    .size(34., 34.)
                    .radius(10.)
                    .clip_soft(0.)
                    .inert()
                    .child(
                        el().key("sheen")
                            .size(34., 34.)
                            .linear_gradient(
                                112_f32.to_radians(),
                                [
                                    (0., Color::WHITE.alpha(0.)),
                                    (0.5, Color::WHITE.alpha(0.36)),
                                    (1., Color::WHITE.alpha(0.)),
                                ],
                            )
                            .sequence(Sequence::new(motion::SHEEN)),
                    ),
            );
        }
        b = b.child(
            icon(&g::ARROW_UP, 18.)
                .key("ready-arrow")
                .offset(0., if s.hover_send { -2. } else { 0. })
                .scale(if s.hover_send { 1.06 } else { 1. })
                .motion(Spring::new(0.2, 0.1))
                .color(Color::WHITE)
                .sequence(Sequence::new(motion::READY).release()),
        )
    } else {
        b = b.child(
            icon(&g::ARROW_UP, 18.)
                .key("idle-arrow")
                .color(p.faint.alpha(0.52)),
        )
    }
    b
}
pub fn toolbar(s: &Desktop, p: &Pal) -> Vec<El> {
    let attach = button(p, "add", "添加", &g::PLUS, false, controls::add)
        .radius(16.)
        .fill(if s.controls.open == Some(controls::Menu::Add) {
            p.hover
        } else {
            Color::TRANSPARENT
        })
        .on_hover_change(|s: &mut Desktop, hover, tx| {
            s.hover_attach = hover;
            tx.animated()
        })
        .rotate(if s.new_project.is_some() && s.hover_attach {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        })
        .rotate_motion(ease(0.2));
    let width = rune::memo::layout_with(
        if s.new_project.is_none() {
            "session-chat-column"
        } else {
            "composer"
        },
        |rect| rect[2].round() as i32,
    )
    .unwrap_or_else(|| {
        let width = rune::memo::window_width().unwrap_or(1100.);
        (width
            - if width < NARROW {
                40.
            } else if s.sidebar {
                sidebar_size(width, s.sidebar_width).0 + 72.
            } else {
                RAIL + 72.
            }) as i32
    });
    let attach = if s.busy() {
        attach.inert().opacity(0.4)
    } else {
        attach
    };
    let mut items_out = controls::toolbar(s, p, attach, width);
    let listening = s.voice.active;
    let mic_title = if listening {
        "正在语音听写（点击停止）"
    } else {
        "语音输入（Windows 本地语音识别）"
    };
    let mic = row()
        .key("composer-voice-mic")
        .role("button")
        .focusable(true)
        .label(mic_title)
        .help(mic_title)
        .size(28., 28.)
        .center()
        .radius(14.)
        .border(
            1.,
            if listening {
                p.danger.alpha(0.55)
            } else {
                Color::TRANSPARENT
            },
        )
        .fill(if listening {
            p.danger.alpha(if p.dark { 0.20 } else { 0.12 })
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .child(
            icon(if listening { &g::MIC_OFF } else { &g::MIC }, 14.5).color(if listening {
                p.danger
            } else {
                p.muted
            }),
        )
        .on_press(|s: &mut Desktop, tx: &mut Tx| {
            let zh = !s.settings.english();
            match s.voice.toggle(zh) {
                Ok(true) => {
                    s.error.clear();
                    s.status = "正在启动语音输入…".into();
                    tx.focus("prompt", false);
                }
                Ok(false) => {
                    s.status = "语音输入已停止".into();
                }
                Err(err) => {
                    s.error = err;
                }
            }
        });
    items_out.push(mic);
    items_out
}
pub(super) fn composer_surface(s: &Desktop, p: &Pal, starter: bool, small: bool) -> El {
    let mut plain = *p;
    plain.raised = [Shadow::default(); 4];
    let focused = s.draft.edit.focused;
    let mut composer = composer::composer(s, &plain)
        .max_w(if starter { 784. } else { COLUMN })
        .radius(16.)
        .fill(p.layer1)
        .box_shadow(shadow(p, 5., 22., if focused { 0.08 } else { 0.045 }, 0.20));
    if s.fx.launching() {
        composer = composer
            .sequence(Sequence::new(motion::RECOIL).release())
            .child(motion::pulse());
    }
    if s.sending() || (s.new_project.is_some() && s.creating()) || s.first_message {
        composer = composer.inert()
    }
    let alpha = match (focused, starter) {
        (true, true) => 0.44,
        (true, false) => 0.26,
        (false, true) if s.hover_composer => 0.28,
        (false, true) => 0.14,
        _ => 0.,
    };
    let max = if starter { 784. } else { COLUMN };
    let mut frame = el()
        .key("composer-rim")
        .w_full()
        .max_w(max)
        .radius(16.)
        .padding(1.)
        .fill(if focused {
            p.info.alpha(0.36)
        } else {
            p.border
        });
    if alpha > 0. {
        let clear = p.info.alpha(0.);
        let mut rim = el()
            .key("nacre")
            .radius(16.)
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .inert()
            .a11y_hidden()
            .conic_gradient(
                [0.5, 0.5],
                0.,
                [
                    (0., clear),
                    (0.10, clear),
                    (0.22, Color::srgb(0x818cf8).alpha(alpha)),
                    (0.34, Color::srgb(0x38bdf8).alpha(alpha)),
                    (0.48, clear),
                    (0.72, Color::srgb(0xc084fc).alpha(alpha)),
                    (0.88, clear),
                    (1., clear),
                ],
            );
        if !s.fx.launching() {
            rim = rim.looping(rune::LoopSpec::conic_angle(10.));
        }
        frame = frame.child(rim);
    }
    row()
        .key("composer-dock")
        .w_full()
        .center()
        .pt(8.)
        .pb(if starter { 0. } else { 14. })
        .px(if small { 14. } else { 32. })
        .child(frame.child(if starter && s.new_project.is_some() {
            col()
                .w_full()
                .clip_soft(0.)
                .radius(17.)
                .fill(p.layer1)
                .child(starter_controls(s, p))
                .child(rune::hairline(p.border_muted).w_full())
                .child(composer.corners([0., 0., 16., 16.]))
        } else {
            composer
        }))
}
