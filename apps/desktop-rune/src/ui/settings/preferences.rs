use super::*;

use super::themes::Theme;

pub(super) fn general(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let t = |zh, en| m.title(zh, en);
    let language = select(
        m,
        p,
        "language",
        if m.english() { "en-US" } else { "zh-CN" },
        "",
        options(&[("zh-CN", "简体中文"), ("en-US", "English")]),
        |s, id| {
            opencode_i18n::set_locale(if id == "en-US" { "en" } else { "zh" });
            s.settings.prefs["locale"] = json!(id);
            save(s)
        },
    );
    let workspace = panel(
        p,
        t("工作台", "Workspace"),
        &g::PANEL_TOP,
        col()
            .w_full()
            .child(if w <= 480. {
                col()
                    .w_full()
                    .gap(12.)
                    .py(12.)
                    .child(label(t("语言", "Language"), NAV, p.text))
                    .child(language)
            } else {
                line(
                    p,
                    t("语言", "Language"),
                    "",
                    el().w(
                        (((if w <= 800. { w } else { (w - 16.) / 2. }) - 34.) * 0.47)
                            .clamp(122., 210.),
                    )
                    .child(language),
                )
            })
            .child(rule(p))
            .child(
                row()
                    .key("pref-projects")
                    .label(t("项目管理", "Projects").to_owned())
                    .w_full()
                    .h(55.)
                    .center_y()
                    .gap(9.)
                    .hover_group()
                    .group_motion(ui_curve(0.15), ui_curve(0.15))
                    .role("button")
                    .focusable(true)
                    .child(icon(&g::FOLDER, 15.).color(p.faint))
                    .child(label(t("项目管理", "Projects"), NAV, p.text).group_color(p.info))
                    .child(space())
                    .child(
                        icon(&g::ARROW_UP_RIGHT, 15.)
                            .color(p.faint)
                            .group_color(p.info),
                    )
                    .on_press(|s: &mut Desktop, _: &mut Tx| {
                        close(s);
                        s.navigate("projects", "")
                    }),
            ),
    );
    let application = panel(
        p,
        t("应用", "Application"),
        &g::INFO,
        col()
            .w_full()
            .child(line(
                p,
                t("应用版本", "App version"),
                "",
                label(app_version(), NAV, p.muted),
            ))
            .child(rule(p))
            .child(line(
                p,
                t("新手引导", "Onboarding"),
                "",
                btn(
                    p,
                    "tour",
                    t("重新开始", "Restart tour"),
                    Some(&g::ROTATE_CCW),
                    false,
                    |s, tx| {
                        let project = s
                            .new_project
                            .clone()
                            .or_else(|| s.current().map(|v| str_at(v, "projectId").into()))
                            .unwrap_or_else(|| str_at(&s.catalog["projects"][0], "id").to_owned());
                        close(s);
                        s.start_task(project, tx);
                        s.settings.tour = 1;
                        s.settings.prefs["onboardingCompleted"] = json!(false);
                        save(s);
                        tx.wake_at(s.clock + 0.04)
                    },
                )
                .h(32.),
            ))
            .child(rule(p))
            .child(line(
                p,
                t("导出诊断", "Diagnostics"),
                "",
                btn(
                    p,
                    "export",
                    t("导出脱敏诊断包", "Export redacted diagnostics"),
                    Some(&g::DOWNLOAD),
                    false,
                    |s, _| request(s, "export", json!({})),
                )
                .h(32.)
                .disabled(m.busy),
            )),
    );
    let entry = |id: &'static str, title: &str| {
        line(
            p,
            title,
            "",
            switch(p, id, title, m.show_nav(id), move |s, v| {
                s.settings.set_nav(id, v);
                save(s)
            }),
        )
    };
    let tasks = entry("tasks", t("任务", "Tasks"));
    let sessions = entry("sessions", t("会话", "Sessions"));
    let nav = if w <= 480. {
        col().w_full().child(tasks).child(rule(p)).child(sessions)
    } else {
        row()
            .w_full()
            .center_y()
            .gap(16.)
            .child(flex(tasks))
            .child(el().size(1., 56.).fill(p.border_muted))
            .child(flex(sessions))
    };
    col()
        .w_full()
        .gap(16.)
        .child(pair(w, workspace, application))
        .child(panel(
            p,
            t("侧栏入口", "Sidebar entries"),
            &g::PANEL_LEFT,
            nav,
        ))
}
pub(crate) fn tour(m: &State, p: &Pal, w: f32, h: f32) -> [El; 2] {
    let t = |a, b| m.title(a, b);
    let steps = [
        (
            "composer-rim",
            t("从这里开始", "Start here"),
            t(
                "描述任务，或添加文件。代码与文档都在同一个工作台完成。",
                "Describe a task or add files. Work on code and documents in the same workspace.",
            ),
        ),
        (
            "draft-project",
            t("按项目组织工作", "Keep work in projects"),
            t(
                "选择工作目录。会话会按项目保存在侧栏，方便继续之前的工作。",
                "Choose a working directory. Conversations stay grouped by project in the sidebar.",
            ),
        ),
        (
            "draft-agent",
            t("选择你的助手", "Choose your assistant"),
            t(
                "选择 Agent，按需配置模型或协作团队。之后也可以在设置中调整。",
                "Choose an agent, then a model or collaboration team when needed. You can configure them in Settings.",
            ),
        ),
    ];
    let step = m.tour.saturating_sub(1).min(steps.len() - 1);
    let (key, title, desc) = steps[step];
    let width = (w - 32.).min(352.);
    let end = step + 1 == steps.len();
    let height = rune::memo::layout("onboard-help")
        .map(|r| r[3])
        .unwrap_or(200.);
    let mut x = (w - width) / 2.;
    let mut y = (h - height) / 2.;
    let dismiss = |s: &mut Desktop, _: &mut Tx| finish_tour(s);
    let mut overlay = el()
        .key("tour-overlay")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .on_press(|_: &mut Desktop, _: &mut Tx| {});
    if let Some([left, top, ww, hh]) = rune::memo::layout(key).filter(|v| v[2] > 0. && v[3] > 0.) {
        x = left.clamp(16., (w - width - 16.).max(16.));
        y = (if top - height - 22. >= 16. {
            top - height - 22.
        } else {
            top + hh + 22.
        })
        .clamp(16., (h - height - 16.).max(16.));
        let l = (left - 8.).max(0.);
        let r = (left + ww + 8.).min(w);
        let a = (top - 8.).max(0.);
        let b = (top + hh + 8.).min(h);
        for (i, (x, y, ww, hh)) in [
            (0., 0., w, a),
            (0., b, w, h - b),
            (0., a, l, b - a),
            (r, a, w - r, b - a),
        ]
        .into_iter()
        .enumerate()
        {
            overlay = overlay.child(
                el().key(format!("tour-mask-{i}"))
                    .absolute(x, y)
                    .size(ww.max(0.), hh.max(0.))
                    .fill(Color::BLACK.alpha(0.28))
                    .frame_motion(ease(0.16)),
            )
        }
        overlay = overlay.child(
            el().key("tour-ring")
                .absolute(l, a)
                .size(r - l, b - a)
                .radius(12.)
                .border(1., p.border)
                .frame_motion(ease(0.16)),
        )
    } else {
        overlay = overlay.fill(Color::BLACK.alpha(0.30))
    }
    let mut buttons = row()
        .w_full()
        .gap(4.)
        .flex_wrap()
        .center_y()
        .child(label(
            &format!("{} / {}", step + 1, steps.len()),
            REGULAR,
            p.faint,
        ))
        .child(space())
        .child(primitives::ghost(
            p,
            "tour-skip",
            t("跳过", "Skip"),
            None,
            dismiss,
        ));
    if step > 0 {
        buttons = buttons.child(primitives::ghost(
            p,
            "tour-prev",
            t("上一步", "Back"),
            None,
            |s, _| s.settings.tour -= 1,
        ))
    }
    buttons = buttons.child(btn(
        p,
        "tour-next",
        if end {
            t("完成", "Finish")
        } else {
            t("下一步", "Next")
        },
        None,
        true,
        move |s, _| {
            if end {
                finish_tour(s)
            } else {
                s.settings.tour = step + 2
            }
        },
    ));
    [
        overlay,
        col()
            .key("onboard-help")
            .role("dialog")
            .label(title.to_owned())
            .absolute(x, y)
            .w(width)
            .max_h(h - 32.)
            .padding(17.5)
            .radius(10.5)
            .fill(p.layer1)
            .border(1., p.border)
            .box_shadow(shadow(p, 10., 35., 0.17, 0.36))
            .modal_tx(false, dismiss)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.)
                    .mb(8.)
                    .child(label(title, settings_font(15.75, 600.).lh(24.5), p.text))
                    .child(space())
                    .child(primitives::icbutton(
                        p,
                        "close-tour",
                        t("关闭", "Close"),
                        &g::X,
                        dismiss,
                    )),
            )
            .child(
                text(desc)
                    .font(settings_font(12.25, 500.).lh(19.9))
                    .color(p.faint)
                    .w_full()
                    .wrap(),
            )
            .child(rule(p).mt(17.5).mb(14.))
            .child(buttons),
    ]
}
fn preview(t: &Theme, width: f32, height: f32) -> El {
    let (line, tint) = (t.line, t.faint);
    let bar = |w: f32| el().size(w.max(1.), 4.).radius(2.).fill(tint);
    let rail = width * 0.30;
    let inner = (rail * 0.64 - 1.).max(1.);
    let main = width * 0.70 * 0.82;
    col()
        .size(width, height)
        .radius(5.)
        .clip_soft(0.)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .h(20.)
                .px(8.)
                .gap(4.)
                .center_y()
                .children((0..3).map(|_| el().size(4., 4.).radius(2.).fill(line))),
        )
        .child(el().h(1.).fill(tint).w_full())
        .child(
            row()
                .w_full()
                .h(height - 21.)
                .child(
                    col()
                        .w(rail - 1.)
                        .h_full()
                        .px(rail * 0.18)
                        .py(9.)
                        .gap(5.)
                        .fill(if t.dark {
                            Color::WHITE.alpha(0.023)
                        } else {
                            Color::BLACK.alpha(0.023)
                        })
                        .child(bar(inner).fill(line))
                        .child(bar(inner))
                        .child(bar(inner * 0.72)),
                )
                .child(el().w(1.).h_full().fill(tint))
                .child(
                    col()
                        .w(width - rail)
                        .h_full()
                        .px(width * 0.7 * 0.09)
                        .py(9.)
                        .gap(5.)
                        .child(
                            row()
                                .w_full()
                                .h(12.)
                                .child(space())
                                .child(el().size(main * 0.46, 12.).radius(6.).fill(line)),
                        )
                        .child(bar(main * 0.75))
                        .child(
                            el().pin(
                                Some(width * 0.7 * 0.09),
                                None,
                                Some(width * 0.7 * 0.09),
                                Some(9.),
                            )
                            .h(12.)
                            .radius(6.)
                            .border(1., tint),
                        ),
                ),
        )
}
fn tile(s: &Desktop, p: &Pal, theme: Option<&Theme>, w: f32, h: f32, compact: bool) -> El {
    let m = &s.settings;
    let themes = &m.themes.entries;
    let id = theme.map_or("system", |t| t.id.as_str());
    let title = theme.map_or(m.title("跟随系统", "System"), |t| m.title(&t.zh, &t.en));
    let current = match m.theme() {
        "" => match s.dark {
            Some(true) => "dark",
            Some(false) => "light",
            None => "system",
        },
        v => v,
    };
    let on = id == current;
    let hover_id = id.to_owned();
    let motion = ui_curve(0.16);
    let hot = m.theme_hot == id && !s.reduce_motion;
    let fill = if on { p.info.alpha(0.07) } else { p.layer1 };
    let border = if on {
        p.info.alpha(0.7)
    } else {
        p.border_muted
    };
    let mut b = col()
        .key(format!("pref-theme-{id}"))
        .checked(on)
        .role("button")
        .focusable(true)
        .label(title.to_string())
        .padding(if compact { 4. } else { 6. })
        .border_layout()
        .w(w)
        .radius(10.)
        .gap(8.)
        .hover(if on { fill } else { p.hover })
        .hover_border(if on { border } else { p.border })
        .hover_motion(motion, motion)
        .offset(0., if hot { -1. } else { 0. })
        .offset_motion(motion)
        .press_scale(0.985)
        .press_motion(motion, motion)
        .border(1., border)
        .fill(fill)
        .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
            let current = &mut s.settings.theme_hot;
            if inside {
                current.clone_from(&hover_id)
            } else if *current == hover_id {
                current.clear()
            }
        });
    let inner = (w - if compact { 12. } else { 16. }).max(8.);
    let mut mock = el()
        .w_full()
        .h(h)
        .radius(6.)
        .border(1., p.border_muted)
        .clip_soft(0.);
    mock = mock.child(preview(theme.unwrap_or(&themes[1]), inner, h - 2.).absolute(1., 1.));
    if theme.is_none() {
        mock = mock.child(
            el().absolute(1. + inner / 2., 1.)
                .size(inner / 2., h - 2.)
                .clip_soft(0.)
                .child(preview(&themes[0], inner, h - 2.).absolute(-inner / 2., 0.)),
        )
    }
    b = b.child(mock);
    let base = theme.map(|t| t.dark);
    let id = id.to_owned();
    b.child(
        row()
            .w_full()
            .center_y()
            .h(if compact { 21.2 } else { 22.8 })
            .pb(2.)
            .px(if compact { 1. } else { 4. })
            .child(label(title, if compact { SMALL } else { NAV }, p.text))
            .child(space())
            .child(
                row()
                    .opacity(if on { 1. } else { 0. })
                    .opacity_motion(ui_curve(0.14))
                    .scale(if on { 1. } else { 0.8 })
                    .scale_motion(motion)
                    .size(
                        if compact { 14. } else { 17. },
                        if compact { 14. } else { 17. },
                    )
                    .radius(9.)
                    .center()
                    .fill(p.info)
                    .child(icon(&g::CHECK, 12.).color(Color::WHITE)),
            ),
    )
    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
        s.settings.prefs["theme"] = json!(id);
        s.set_appearance(base, s.reduce_motion);
        save(s);
        tx.animated()
    })
}
pub(super) fn appearance(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let themes = &m.themes.entries;
    let gap = if w <= 480. { 7. } else { 12. };
    let tw = ((w - 34. - gap * 2.) / 3.).max(36.);
    let h = (w * 0.15).clamp(70., 142.);
    let choices = row()
        .w_full()
        .gap(gap)
        .py(16.)
        .child(tile(s, p, Some(&themes[1]), tw, h, w <= 480.))
        .child(tile(s, p, Some(&themes[0]), tw, h, w <= 480.))
        .child(tile(s, p, None, tw, h, w <= 480.));
    let mut toggle = row()
        .key("pref-more-themes")
        .expanded(m.more)
        .label(m.title("更多主题", "More themes"))
        .w_full()
        .h(48.)
        .gap(8.)
        .center_y()
        .role("button")
        .focusable(true)
        .hover_group()
        .group_motion(ui_curve(0.16), ui_curve(0.16))
        .child(label(m.title("更多主题", "More themes"), NAV, p.text).group_color(p.info))
        .child(space());
    if let Some(active) = themes.iter().skip(2).find(|t| t.id == m.theme()) {
        toggle = toggle.child(label(m.title(&active.zh, &active.en), SMALL, p.muted))
    }
    toggle = toggle
        .child(
            icon(&g::CHEVRON_DOWN, 15.)
                .color(p.faint)
                .rotate(if m.more { std::f32::consts::PI } else { 0. })
                .rotate_motion(ui_curve(0.16)),
        )
        .on_press(|s: &mut Desktop, tx: &mut Tx| {
            s.settings.more = !s.settings.more;
            tx.animated()
        });
    let content_width = w - 34.;
    let count = (((content_width + gap) / (148. + gap)).floor() as usize)
        .clamp(1, themes.len().saturating_sub(2).max(1));
    let tile_width = (content_width + gap) / count as f32 - gap;
    let mut grid = col().w_full().gap(gap).pt(4.).pb(16.);
    for group in themes[2..].chunks(count) {
        grid = grid.child(
            row().w_full().gap(gap).children(
                group
                    .iter()
                    .map(|t| tile(s, p, Some(t), tile_width, 81., w <= 480.)),
            ),
        )
    }
    let mut library = col()
        .key("pref-library")
        .w_full()
        .opacity(if m.more { 1. } else { 0. })
        .opacity_motion(ui_curve(0.16))
        .animated_height_auto(m.more, ui_curve(0.22))
        .child(grid);
    if !m.more {
        library = library.inert().a11y_hidden()
    }
    let themes = panel(
        p,
        m.title("主题", "Theme"),
        &g::MONITOR,
        col()
            .w_full()
            .child(choices)
            .child(rule(p))
            .child(toggle)
            .child(library),
    );

    let (sans_opts, mono_opts) = font_select_options(m);
    let field_w = (((if w <= 800. { w } else { w - 34. }) - 34.) * 0.44).clamp(160., 280.);
    let ui_font_sel = select(
        m,
        p,
        "font-family",
        m.font_family(),
        m.title("默认（Inter + 系统字体）", "Default (Inter + System)"),
        sans_opts,
        |s, id| {
            if id.is_empty() {
                if let Some(map) = s.settings.prefs.as_object_mut() {
                    map.remove("fontFamily");
                }
            } else {
                s.settings.prefs["fontFamily"] = json!(id);
            }
            apply_fonts(&s.settings);
            s.timeline_ui.bump_version();
            save(s);
        },
    );
    let mono_font_sel = select(
        m,
        p,
        "mono-font-family",
        m.mono_font_family(),
        m.title("默认（IBM Plex Mono）", "Default (IBM Plex Mono)"),
        mono_opts,
        |s, id| {
            if id.is_empty() {
                if let Some(map) = s.settings.prefs.as_object_mut() {
                    map.remove("monoFontFamily");
                }
            } else {
                s.settings.prefs["monoFontFamily"] = json!(id);
            }
            apply_fonts(&s.settings);
            s.timeline_ui.bump_version();
            save(s);
        },
    );
    let font_row = |title: &str, desc: &str, control: El| {
        if w <= 520. {
            col()
                .w_full()
                .gap(10.)
                .py(12.)
                .child(label(title, NAV, p.text))
                .child(control)
        } else {
            line(p, title, desc, el().w(field_w).child(control))
        }
    };
    let font_preview = col()
        .w_full()
        .my(12.)
        .px(14.)
        .py(12.)
        .gap(6.)
        .radius(8.)
        .border(1., p.border_muted)
        .fill(p.layer2)
        .child(
            text(m.title(
                "中英文混排效果预览：Nautilo 原生工作台让多 Agent 协作更清晰流畅 · 0123456789",
                "Live typography preview: The quick brown fox jumps over the lazy dog · 0123456789",
            ))
            .font(TextStyle::new(14.5, 400.).lh(23.))
            .color(p.text)
            .wrap(),
        )
        .child(
            text("fn main() { println!(\"Hello, Nautilo! // 代码字体预览 0O1lI\"); }")
                .font(TextStyle::new(12.5, 450.).lh(19.).mono())
                .color(p.muted)
                .wrap(),
        );
    let typography = panel(
        p,
        m.title("字体", "Typography"),
        &g::TYPE,
        col()
            .w_full()
            .child(font_row(
                m.title("界面与正文字体", "Interface & prose font"),
                m.title(
                    "应用于会话内容、侧栏与设置界面，切换后立即生效",
                    "Used for conversation text, sidebar, and settings. Takes effect immediately.",
                ),
                ui_font_sel,
            ))
            .child(rule(p))
            .child(font_row(
                m.title("代码与等宽字体", "Code & monospace font"),
                m.title(
                    "应用于代码块、命令输出、Diff 视图与行内代码",
                    "Used for code blocks, command output, diffs, and inline code.",
                ),
                mono_font_sel,
            ))
            .child(rule(p))
            .child(font_preview),
    );

    let title = m.title("减少动效", "Reduce motion");
    let motion = panel(
        p,
        m.title("动效", "Motion"),
        &g::ACTIVITY,
        line(
            p,
            title,
            m.title(
                "减少过渡与动画效果（默认跟随系统偏好）",
                "Reduce transitions and animations. Follows the system by default.",
            ),
            switch(p, "motion", title, s.reduce_motion, |s, on| {
                s.set_appearance(s.dark, on)
            }),
        ),
    );
    let active_compat = crate::render_compat_active();
    let active_label = if active_compat {
        m.title(
            "当前生效：兼容模式（CPU + HWND，已绕过 DirectComposition）· 切换后重启生效",
            "Active: Compatibility mode (CPU + HWND) · Restart to apply changes",
        )
    } else {
        m.title(
            "云桌面、远程桌面或屏幕水印环境下自动防黑屏；切换后重启应用生效",
            "Auto-prevents black screens in VDI/RDP/watermarked desktops. Restart to apply.",
        )
    };
    let render_sel = select(
        m,
        p,
        "render-mode",
        m.render_mode(),
        "",
        options(&[
            (
                "auto",
                m.title("自动检测（推荐）", "Auto (recommended)"),
            ),
            (
                "compat",
                m.title("兼容模式（云桌面 / 防黑屏）", "Compatibility (VDI / software)"),
            ),
            (
                "gpu",
                m.title("硬件 GPU 加速", "Hardware GPU"),
            ),
        ]),
        |s, id| {
            if id == "auto" {
                if let Some(map) = s.settings.prefs.as_object_mut() {
                    map.remove("renderMode");
                }
            } else {
                s.settings.prefs["renderMode"] = json!(id);
            }
            save(s);
            let msg = s
                .settings
                .title(
                    "渲染模式已保存，重启 Nautilo 后生效",
                    "Render mode saved. Restart Nautilo to apply.",
                )
                .to_owned();
            toasts::push(s, toasts::Tone::Success, msg);
        },
    );
    let rendering = panel(
        p,
        m.title("渲染与兼容", "Rendering & compatibility"),
        &g::SHIELD_CHECK,
        if w <= 520. {
            col()
                .w_full()
                .gap(10.)
                .py(12.)
                .child(label(
                    m.title("渲染模式", "Render mode"),
                    NAV,
                    p.text,
                ))
                .child(label(active_label, SMALL, p.muted))
                .child(render_sel)
        } else {
            line(
                p,
                m.title("渲染模式", "Render mode"),
                active_label,
                el().w(field_w).child(render_sel),
            )
        },
    );
    col()
        .w_full()
        .gap(16.)
        .child(themes)
        .child(typography)
        .child(motion)
        .child(rendering)
}

fn font_select_options(m: &State) -> (Vec<(String, String)>, Vec<(String, String)>) {
    use std::collections::HashSet;
    use std::sync::OnceLock;

    static SYSTEM_FONTS: OnceLock<(Vec<String>, Vec<String>)> = OnceLock::new();
    let (all_sans, all_mono) = SYSTEM_FONTS.get_or_init(|| {
        let mut sans = Vec::new();
        let mut mono = Vec::new();
        let mut seen = HashSet::new();
        for fam in rune::text::installed_families() {
            let name = fam.name().trim();
            if name.is_empty() || name.starts_with('@') || !seen.insert(name.to_owned()) {
                continue;
            }
            if fam.monospace() {
                mono.push(name.to_owned());
            } else {
                sans.push(name.to_owned());
            }
        }
        sans.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        mono.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        (sans, mono)
    });

    let zh = !m.english();
    let installed_set: HashSet<&str> = all_sans
        .iter()
        .chain(all_mono.iter())
        .map(String::as_str)
        .collect();

    let curated_sans: &[(&str, &str, &str)] = &[
        ("Microsoft YaHei UI", "微软雅黑 (Microsoft YaHei UI)", "Microsoft YaHei UI"),
        ("Microsoft YaHei", "微软雅黑常规 (Microsoft YaHei)", "Microsoft YaHei"),
        ("Segoe UI", "Segoe UI", "Segoe UI"),
        ("DengXian", "等线 (DengXian)", "DengXian"),
        ("SimHei", "黑体 (SimHei)", "SimHei"),
        ("SimSun", "宋体 (SimSun)", "SimSun"),
        ("KaiTi", "楷体 (KaiTi)", "KaiTi"),
        ("FangSong", "仿宋 (FangSong)", "FangSong"),
        ("PingFang SC", "苹方 (PingFang SC)", "PingFang SC"),
        ("Noto Sans SC", "思源黑体 (Noto Sans SC)", "Noto Sans SC"),
        ("Source Han Sans SC", "思源黑体 (Source Han Sans SC)", "Source Han Sans SC"),
        ("HarmonyOS Sans SC", "鸿蒙黑体 (HarmonyOS Sans SC)", "HarmonyOS Sans SC"),
        ("MiSans", "小米兰亭 (MiSans)", "MiSans"),
        ("LXGW WenKai", "霞鹜文楷 (LXGW WenKai)", "LXGW WenKai"),
    ];

    let mut sans_opts: Vec<(String, String)> = vec![(
        String::new(),
        if zh {
            "默认（Inter + 系统字体）"
        } else {
            "Default (Inter + System)"
        }
        .to_owned(),
    )];
    let mut added_sans: HashSet<String> = HashSet::new();
    for &(id, zh_lbl, en_lbl) in curated_sans {
        let available = installed_set.contains(id) || id == "Noto Sans SC";
        if available && added_sans.insert(id.to_owned()) {
            sans_opts.push((id.to_owned(), if zh { zh_lbl } else { en_lbl }.to_owned()));
        }
    }
    for name in all_sans {
        if added_sans.insert(name.clone()) {
            sans_opts.push((name.clone(), name.clone()));
        }
    }
    let cur_sans = m.font_family().trim();
    if !cur_sans.is_empty() && !added_sans.contains(cur_sans) {
        sans_opts.insert(1, (cur_sans.to_owned(), cur_sans.to_owned()));
    }

    let curated_mono: &[&str] = &[
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Fira Code",
        "Consolas",
        "Sarasa Mono SC",
        "Maple Mono",
        "Source Code Pro",
        "IBM Plex Mono",
        "Courier New",
    ];
    let mut mono_opts: Vec<(String, String)> = vec![(
        String::new(),
        if zh {
            "默认（IBM Plex Mono）"
        } else {
            "Default (IBM Plex Mono)"
        }
        .to_owned(),
    )];
    let mut added_mono: HashSet<String> = HashSet::new();
    for &id in curated_mono {
        if installed_set.contains(id) && added_mono.insert(id.to_owned()) {
            mono_opts.push((id.to_owned(), id.to_owned()));
        }
    }
    for name in all_mono {
        if added_mono.insert(name.clone()) {
            mono_opts.push((name.clone(), name.clone()));
        }
    }
    let cur_mono = m.mono_font_family().trim();
    if !cur_mono.is_empty() && !added_mono.contains(cur_mono) {
        mono_opts.insert(1, (cur_mono.to_owned(), cur_mono.to_owned()));
    }

    (sans_opts, mono_opts)
}

pub(super) fn init_snippets(m: &mut State) {
    m.fields.retain(|k, _| !k.starts_with("snippet-"));
    for (i, v) in items(&m.prefs["promptSnippets"]).iter().enumerate() {
        for key in ["title", "text"] {
            m.fields
                .insert(format!("snippet-{i}-{key}"), TextEdit::new(str_at(v, key)));
        }
    }
}
pub(super) fn update_snippets(s: &mut Desktop) {
    let m = &mut s.settings;
    if let Some(list) = m.prefs["promptSnippets"].as_array_mut() {
        for (i, v) in list.iter_mut().enumerate() {
            for key in ["title", "text"] {
                if let Some(f) = m.fields.get(&format!("snippet-{i}-{key}")) {
                    v[key] = json!(f.text)
                }
            }
        }
    }
    save(s)
}
pub(super) fn notifications(s: &Desktop, p: &Pal, viewport: f32) -> El {
    let m = &s.settings;
    let mut palette = *p;
    if m.palette_override().is_none() {
        palette.info = Color::srgb(if p.dark { 0xf3f3f3 } else { 0x141416 });
        palette.border_muted = if p.dark {
            Color::WHITE.alpha(0.08)
        } else {
            Color::srgb(0xe5e5e5)
        };
    }
    let p = &palette;
    let t = |a, b| m.title(a, b);
    let on = m.notifications();
    let toggle = |id: &'static str, name: &str| {
        let control = switch(p, id, name, m.prefs[id] != false, move |s, value| {
            if id == "notificationSound" && !s.settings.notifications() {
                return;
            }
            s.settings.prefs[id] = json!(value);
            save(s)
        });
        if id == "notificationSound" && !on {
            control.opacity(0.5).disabled(true).inert()
        } else {
            control
        }
    };
    let notify = t("启用系统通知", "Enable system notifications");
    let sound = t("提示音", "Chime");
    let item = |title: &str, desc: &str, control: El| {
        let mut copy = col()
            .min_w(0.)
            .shrink()
            .grow(1.)
            .gap(4.)
            .child(label(title, REGULAR, p.text));
        if !desc.is_empty() {
            copy = copy.child(
                primitives::muted(desc, p)
                    .max_w(570.)
                    .font(settings_font(12., 400.).lh(19.8)),
            )
        }
        row()
            .w_full()
            .min_h(64.)
            .py(14.)
            .center_y()
            .gap(if viewport <= 560. { 10. } else { 28. })
            .child(copy)
            .child(control)
    };
    let notifications = col()
        .w_full()
        .radius(14.)
        .fill(p.layer1)
        .px(16.)
        .py(4.)
        .child(item(
            notify,
            t(
                "运行完成、失败或需要你审批时发送系统通知",
                "System notifications when a run finishes, fails, or needs your approval",
            ),
            toggle("notificationsEnabled", notify),
        ))
        .child(rule(p))
        .child(item(sound, "", toggle("notificationSound", sound)));
    let mut list = col()
        .w_full()
        .radius(14.)
        .fill(p.layer1)
        .px(16.)
        .py(18.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .mb(16.)
                .child(label(t("提示词片段", "Prompt snippets"), REGULAR, p.text))
                .child(icon(&g::CIRCLE_HELP, 14.).color(p.faint).help(t(
                    "在输入框键入 // 即可唤起并插入常用提示词",
                    "Type // in the composer to pick and insert a saved prompt",
                )))
                .child(space())
                .child(
                    btn(
                        p,
                        "add-snippet",
                        t("添加片段", "Add snippet"),
                        Some(&g::PLUS),
                        false,
                        |s, tx| {
                            let m = &mut s.settings;
                            if !m.prefs["promptSnippets"].is_array() {
                                m.prefs["promptSnippets"] = json!([])
                            }
                            let a = m.prefs["promptSnippets"].as_array_mut().unwrap();
                            let i = a.len();
                            a.push(
                                json!({"id":uuid::Uuid::new_v4().to_string(),"title":"","text":""}),
                            );
                            init_snippets(m);
                            save(s);
                            tx.focus(format!("pref-field-snippet-{i}-title"), false)
                        },
                    )
                    .h(32.),
                ),
        );
    let snippets = items(&m.prefs["promptSnippets"]);
    if snippets.is_empty() {
        list = list.child(
            primitives::muted(
                t(
                    "还没有片段，点击「添加片段」创建第一条。",
                    "No snippets yet — click \"Add snippet\" to create one.",
                ),
                p,
            )
            .font(settings_font(14., 400.).lh(20.))
            .py(16.),
        )
    }
    for (i, v) in snippets.iter().enumerate() {
        let title = field(
            m,
            p,
            &format!("snippet-{i}-title"),
            t(
                "标题，例如 跑测试并修红",
                "Title, e.g. Run tests and fix failures",
            ),
        );
        let value = field(
            m,
            p,
            &format!("snippet-{i}-text"),
            t("提示词正文…", "Prompt text…"),
        );
        let remove = primitives::icbutton(
            p,
            &format!("remove-snippet-{i}"),
            t("删除", "Remove"),
            &g::TRASH_2,
            move |s, _| {
                if let Some(rows) = s.settings.prefs["promptSnippets"].as_array_mut()
                    && i < rows.len()
                {
                    rows.remove(i);
                    init_snippets(&mut s.settings);
                    save(s)
                }
            },
        )
        .size(28., 31.5)
        .hover(p.danger.alpha(0.1));
        let both = row()
            .w_full()
            .gap(7.)
            .center_y()
            .child(flex(value))
            .child(remove);
        // The original utility classes use a 14px root and the 40rem viewport breakpoint.
        let body = if viewport < 640. {
            col().w_full().gap(7.).child(title).child(both)
        } else {
            row()
                .w_full()
                .gap(7.)
                .center_y()
                .child(el().w(150.).child(title))
                .child(flex(both))
        };
        list = list
            .child(body.py(14.).key(format!("snippet-{}", str_at(v, "id"))))
            .child(rule(p))
    }
    col().w_full().gap(20.).child(notifications).child(list)
}
fn matches(s: &Desktop, start: usize) -> Vec<&Value> {
    let edit = &s.draft.edit;
    let Some(q) = edit.text.get(start + 2..edit.focus) else {
        return vec![];
    };
    let q = q.to_lowercase();
    items(&s.settings.prefs["promptSnippets"])
        .iter()
        .filter(|v| {
            !str_at(v, "text").is_empty()
                && ["title", "text"]
                    .iter()
                    .any(|k| str_at(v, k).to_lowercase().contains(&q))
        })
        .take(6)
        .collect()
}
pub(crate) fn snippets(s: &mut Desktop) -> bool {
    let edit = &s.draft.edit;
    s.settings.snippet = None;
    if edit.is_composing() {
        return false;
    }
    if let Some(before) = edit.text.get(..edit.focus)
        && let Some(i) = before.rfind("//")
        && (i == 0 || before[..i].ends_with(char::is_whitespace))
        && !matches(s, i).is_empty()
    {
        s.references.close();
        s.settings.snippet = Some((i, 0));
        return true;
    }
    false
}
fn insert(s: &mut Desktop, i: usize) {
    if let Some((start, _)) = s.settings.snippet.take()
        && let Some(v) = matches(s, start).get(i)
    {
        let body = str_at(v, "text").to_owned();
        s.draft.edit.undo_group(|e| {
            e.set_selection(start, e.focus);
            e.insert(&body);
        });
        s.draft.edit.focused = true;
    }
}
pub(crate) fn snippet_key(s: &mut Desktop, ev: &KeyEvent) -> bool {
    let Some((start, i)) = s.settings.snippet else {
        return false;
    };
    let n = matches(s, start).len();
    if n == 0 || s.draft.edit.is_composing() {
        return false;
    }
    match ev.key {
        Key::Enter | Key::Tab => insert(s, i),
        Key::Escape => s.settings.snippet = None,
        Key::Up | Key::Down => {
            s.settings.snippet = Some((start, (i + if ev.key == Key::Up { n - 1 } else { 1 }) % n))
        }
        _ => return false,
    }
    true
}
pub(crate) fn snippet_menu(s: &Desktop, p: &Pal, (w, _): (f32, f32)) -> El {
    let (start, active) = s.settings.snippet.unwrap();
    let mut list = col()
        .w((w - 36.).min(390.))
        .padding(6.)
        .radius(12.)
        .fill(p.layer1)
        .border(1., p.border)
        .box_shadow(shadow(p, 8., 26., 0.1, 0.26))
        .pin(Some(((w - 390.) / 2.).max(12.)), None, None, Some(145.));
    for (i, v) in matches(s, start).iter().enumerate() {
        let mut b = row()
            .w_full()
            .center_y()
            .h(38.)
            .gap(12.)
            .px(9.)
            .radius(7.)
            .hover(p.hover)
            .child(label(str_at(v, "title"), NAV, p.text))
            .child(label(str_at(v, "text"), SMALL, p.faint));
        if i == active {
            b = b.fill(p.info.alpha(0.09))
        }
        list = list.child(b.on_press(move |s: &mut Desktop, _: &mut Tx| insert(s, i)))
    }
    list
}
