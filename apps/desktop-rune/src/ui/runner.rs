//! Zero-config project script runner popover & one-click "Send Error to Agent" bar.

use super::*;
use opencode_ui::panel_chrome;

#[derive(Clone, Debug)]
pub(crate) struct RunResult {
    pub dir: String,
    pub command: String,
    pub ok: bool,
    pub exit_code: i64,
    pub duration_ms: u64,
    pub output: String,
    pub expanded: bool,
}

#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    pub loaded_dir: String,
    pub scripts: Vec<Value>,
    pub custom: TextEdit,
    pub running_cmd: Option<String>,
    pub result: Option<RunResult>,
}

pub(crate) fn working_dir(s: &Desktop) -> String {
    if let Some(wt) = s
        .current()
        .map(|c| str_at(c, "nativeWorkingDirectory"))
        .filter(|d| !d.is_empty())
    {
        return wt.to_owned();
    }
    project(s)
        .map(|p| str_at(p, "rootPath"))
        .unwrap_or_default()
        .to_owned()
}

pub(crate) fn toggle(s: &mut Desktop, tx: &mut Tx) {
    if s.runner.open {
        s.runner.open = false;
        tx.animated();
        return;
    }
    open(s, tx);
}

pub(crate) fn open(s: &mut Desktop, tx: &mut Tx) {
    let dir = working_dir(s);
    if dir.is_empty() {
        s.flash_toast("请先打开一个项目会话", "warn", tx);
        return;
    }
    s.runner.open = true;
    s.searching = false;
    s.handoff.open = false;
    s.controls.open = None;
    if s.runner.loaded_dir != dir || s.runner.scripts.is_empty() {
        s.runner.loaded_dir = dir.clone();
        s.command(Action::ScriptList, "project.scripts", json!({ "dir": dir }));
    }
    tx.focus_when_shown("runner-custom-cmd", false);
    tx.animated();
}

pub(crate) fn close(s: &mut Desktop, tx: &mut Tx) {
    s.runner.open = false;
    tx.animated();
}

pub(crate) fn run_command(s: &mut Desktop, command: String, tx: &mut Tx) {
    let trimmed = command.trim().to_owned();
    if trimmed.is_empty() || s.runner.running_cmd.is_some() {
        return;
    }
    let dir = working_dir(s);
    if dir.is_empty() {
        s.flash_toast("当前会话没有关联工作目录", "warn", tx);
        return;
    }
    s.runner.open = false;
    s.runner.running_cmd = Some(trimmed.clone());
    s.command(
        Action::ScriptRun,
        "project.runScript",
        json!({ "dir": dir, "command": trimmed }),
    );
    tx.animated();
}

pub(crate) fn send_failure_to_agent(s: &mut Desktop, tx: &mut Tx) {
    let Some(res) = s.runner.result.clone() else {
        return;
    };
    if s.current().is_none() || s.team() {
        s.flash_toast("请切换到具体 Agent 会话后再发送", "warn", tx);
        return;
    }
    let tail_lines: Vec<&str> = res.output.lines().collect();
    let excerpt = if tail_lines.len() > 60 {
        tail_lines[tail_lines.len() - 60..].join("\n")
    } else {
        res.output.clone()
    };
    let prompt = format!(
        "我在项目目录中执行了命令 `{}`，退出码为 `{}`，报错如下。请直接定位根因并修复问题，然后确认修复有效：\n\n```\n{}\n```",
        res.command,
        res.exit_code,
        if excerpt.trim().is_empty() {
            "(无标准输出/错误输出)"
        } else {
            excerpt.trim()
        }
    );
    s.draft.edit = TextEdit::new(&prompt);
    s.runner.result = None;
    if !s.busy() {
        s.composer_send(tx);
        s.flash_toast("已将报错直接发给当前 Agent 修复", "info", tx);
    } else {
        s.draft.edit.focused = true;
        tx.focus("prompt", false);
        s.flash_toast("当前 Agent 正在运行，报错已填入输入框", "info", tx);
    }
}

/// Compact top bar shown below the header while a script is running or after it finishes.
pub(super) fn status_strip(s: &Desktop, p: &Pal) -> Option<El> {
    if s.new_project.is_some() || (!s.panel.page.is_empty() && !dock::is_tool(&s.panel.page)) {
        return None;
    }
    if let Some(cmd) = &s.runner.running_cmd {
        return Some(
            col()
                .key("runner-live-bar")
                .w_full()
                .child(
                    row()
                        .w_full()
                        .h(36.)
                        .px(16.)
                        .center_y()
                        .gap(8.)
                        .fill(p.info.alpha(if p.dark { 0.08 } else { 0.05 }))
                        .child(
                            icon(&g::LOADER_CIRCLE, 13.5)
                                .color(p.info)
                                .sequence(Sequence::new(motion::SPIN).repeating().fps(30.)),
                        )
                        .child(label(
                            &format!("正在运行命令：{cmd}"),
                            TextStyle::new(12., 520.).lh(17.),
                            p.text,
                        ))
                        .child(space())
                        .child(label("后台执行中，可继续浏览对话", META, p.faint)),
                )
                .child(rune::hairline(p.border_muted).w_full()),
        );
    }

    let res = s.runner.result.as_ref()?;
    let accent = if res.ok { p.success } else { p.danger };
    let secs = (res.duration_ms as f64) / 1000.0;
    let summary = if res.ok {
        format!("命令通过：{}  ({secs:.1}s)", res.command)
    } else {
        format!(
            "命令失败：{}  (exit {} · {secs:.1}s)",
            res.command, res.exit_code
        )
    };
    let rerun_cmd = res.command.clone();
    let copy_out = res.output.clone();

    let mut header_row = row()
        .w_full()
        .min_h(40.)
        .pl(14.)
        .pr(14.)
        .py(6.)
        .center_y()
        .gap(9.)
        .flex_wrap()
        .fill(if p.dark {
            Color::srgb(0x11141c)
        } else {
            Color::srgb(0xfafbfd)
        })
        .child(
            el().w(3.)
                .h(18.)
                .radius(1.5)
                .fill(accent),
        )
        .child(
            el().size(20., 20.)
                .radius(6.)
                .center()
                .fill(accent.alpha(if p.dark { 0.18 } else { 0.10 }))
                .child(
                    icon(
                        if res.ok {
                            &g::CHECK
                        } else {
                            &g::CIRCLE_ALERT
                        },
                        12.,
                    )
                    .color(accent),
                ),
        )
        .child(
            label(&summary, TextStyle::new(12., 560.).lh(17.), p.text)
                .min_w(0.)
                .shrink(),
        )
        .child(space());

    if !res.output.trim().is_empty() {
        let expanded = res.expanded;
        header_row = header_row.child(
            tactile(
                row()
                    .key("runner-toggle-output")
                    .role("button")
                    .focusable(true)
                    .label("查看输出")
                    .h(25.)
                    .px(8.)
                    .gap(4.)
                    .radius(6.)
                    .center_y()
                    .border(1., p.border)
                    .hover(p.hover),
            )
            .child(icon(
                if expanded {
                    &g::CHEVRON_UP
                } else {
                    &g::CHEVRON_DOWN
                },
                12.,
            ).color(p.muted))
            .child(label(
                if expanded { "收起日志" } else { "查看日志" },
                TextStyle::new(11.5, 500.).lh(15.),
                p.muted,
            ))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                if let Some(r) = s.runner.result.as_mut() {
                    r.expanded = !r.expanded;
                    tx.animated();
                }
            }),
        );
    }

    if !res.ok {
        header_row = header_row
            .child(
                tactile(
                    row()
                        .key("runner-copy-err")
                        .role("button")
                        .focusable(true)
                        .label("复制报错")
                        .h(25.)
                        .px(8.)
                        .gap(4.)
                        .radius(6.)
                        .center_y()
                        .border(1., p.border)
                        .hover(p.hover),
                )
                .child(icon(&g::COPY, 12.).color(p.muted))
                .child(label("复制报错", TextStyle::new(11.5, 500.).lh(15.), p.muted))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    tx.copy(&copy_out);
                    s.flash_toast("已复制报错输出", "ok", tx);
                }),
            )
            .child(
                tactile(
                    row()
                        .key("runner-send-fix")
                        .role("button")
                        .focusable(true)
                        .label("把报错发给 Agent 修")
                        .h(26.)
                        .px(11.)
                        .gap(5.)
                        .radius(7.)
                        .center_y()
                        .linear_gradient(
                            135_f32.to_radians(),
                            [(0., Color::srgb(0x2563eb)), (1., Color::srgb(0x4f46e5))],
                        )
                        .box_shadow(Shadow {
                            y: 1.5,
                            blur: 8.,
                            color: p.info.alpha(0.24),
                            ..Default::default()
                        }),
                )
                .child(icon(&g::SPARKLES, 12.).color(Color::WHITE))
                .child(label(
                    "发给 Agent 修复",
                    TextStyle::new(11.5, 580.).lh(15.),
                    Color::WHITE,
                ))
                .on_press(send_failure_to_agent),
            );
    }

    header_row = header_row
        .child(
            tactile(
                row()
                    .key("runner-rerun")
                    .role("button")
                    .focusable(true)
                    .label("重新运行")
                    .help("再次执行此命令")
                    .size(25., 25.)
                    .radius(6.)
                    .center()
                    .hover(p.hover),
            )
            .child(icon(&g::REFRESH_CW, 12.5).color(p.faint))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                run_command(s, rerun_cmd.clone(), tx);
            }),
        )
        .child(
            tactile(
                row()
                    .key("runner-dismiss")
                    .role("button")
                    .focusable(true)
                    .label("关闭")
                    .size(24., 24.)
                    .radius(6.)
                    .center()
                    .hover(p.hover),
            )
            .child(icon(&g::X, 12.5).color(p.faint))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                s.runner.result = None;
                tx.animated();
            }),
        );

    let mut strip = col()
        .key("runner-result-bar")
        .w_full()
        .child(header_row);

    if res.expanded && !res.output.trim().is_empty() {
        let log_view = scroller("runner-output-scroll").build::<Desktop>(
            p,
            col().w_full().max_h(190.).shrink(),
            col().w_full().px(16.).py(10.).child(
                text(res.output.clone())
                    .font(opencode_ui::style::CODE)
                    .color(p.muted)
                    .wrap()
                    .w_full(),
            ),
        );
        strip = strip
            .child(rune::hairline(p.border_muted).w_full())
            .child(
                el().w_full()
                    .fill(if p.dark {
                        Color::srgb(0x090b10)
                    } else {
                        Color::srgb(0xf6f8fb)
                    })
                    .child(log_view),
            );
    }

    Some(strip.child(rune::hairline(p.border_muted).w_full()))
}

pub(super) fn dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let width = (w - 40.).clamp(320., 520.);
    let dir = working_dir(s);
    let custom_field = panel_chrome::filter_field(
        p,
        "runner-custom-cmd",
        &s.runner.custom,
        "runner-custom-field",
        "输入任意命令并按 Enter 执行，如 pnpm test / cargo check…",
        |s: &mut Desktop| &mut s.runner.custom,
        |s, tx| {
            let cmd = s.runner.custom.text.clone();
            run_command(s, cmd, tx);
        },
        |s, tx| {
            s.runner.custom = TextEdit::new("");
            tx.focus("runner-custom-cmd", false);
        },
        false,
        |s, ev, tx| {
            if ev.key == Key::Escape {
                close(s, tx);
                return true;
            }
            false
        },
    );

    let mut scripts_list = col().w_full().gap(4.);
    if s.runner.scripts.is_empty() {
        scripts_list = scripts_list.child(
            label(
                "未自动探测到 package.json / Cargo.toml / Makefile 脚本，可在上方直接输入命令执行",
                SMALL,
                p.faint,
            )
            .px(6.)
            .py(10.),
        );
    } else {
        for (idx, item) in s.runner.scripts.iter().enumerate() {
            let lbl = str_at(item, "label").to_owned();
            let cmd = str_at(item, "command").to_owned();
            let kind = str_at(item, "kind");
            let badge_color = match kind {
                "rust" => p.warning,
                "node" => p.success,
                "python" => p.info,
                _ => p.muted,
            };
            let run_cmd = cmd.clone();
            scripts_list = scripts_list.child(
                tactile(
                    row()
                        .key(format!("runner-script-{idx}"))
                        .role("button")
                        .focusable(true)
                        .label(lbl.clone())
                        .w_full()
                        .h(38.)
                        .px(10.)
                        .gap(9.)
                        .radius(9.)
                        .center_y()
                        .hover(p.hover),
                )
                .child(
                    el().size(24., 24.)
                        .radius(6.)
                        .center()
                        .fill(badge_color.alpha(if p.dark { 0.16 } else { 0.10 }))
                        .child(icon(&g::PLAY, 11.5).color(badge_color)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(1.)
                        .child(label(&lbl, TextStyle::new(12.5, 560.).lh(17.), p.text))
                        .child(label(&cmd, TextStyle::new(11., 420.).lh(14.), p.faint)),
                )
                .child(
                    label("运行", TextStyle::new(11., 520.).lh(15.), p.info)
                        .px(7.)
                        .py(2.)
                        .radius(5.)
                        .fill(p.info.alpha(if p.dark { 0.15 } else { 0.08 })),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    run_command(s, run_cmd.clone(), tx);
                }),
            );
        }
    }

    let scroll_list = scroller("runner-scripts-scroll").build::<Desktop>(
        p,
        col().w_full().max_h((h * 0.42).clamp(140., 300.)).shrink(),
        scripts_list,
    );

    let header_bg = if p.dark {
        Color::WHITE.alpha(0.02)
    } else {
        Color::srgb(0xf8fafc)
    };
    let card = col()
        .key("runner-dialog")
        .role("dialog")
        .label("运行项目命令")
        .absolute((w - width) * 0.5, ((h - 440.) * 0.34).max(24.))
        .w(width)
        .clip_soft(0.)
        .fill(p.layer1)
        .radius(16.)
        .border(1., if p.dark { Color::WHITE.alpha(0.11) } else { p.border })
        .box_shadow(shadow(p, 22., 64., 0.16, 0.58))
        .child(
            row()
                .w_full()
                .px(20.)
                .py(15.)
                .center_y()
                .gap(11.)
                .fill(header_bg)
                .child(
                    el().size(32., 32.)
                        .radius(9.)
                        .center()
                        .border(1., p.success.alpha(if p.dark { 0.30 } else { 0.20 }))
                        .fill(p.success.alpha(if p.dark { 0.15 } else { 0.08 }))
                        .child(icon(&g::PLAY, 14.).color(p.success)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(label("运行项目脚本 / 验证命令", TITLE, p.text))
                        .child(label(&dir, META, p.faint)),
                )
                .child(button(p, "runner-close", "关闭", &g::X, false, close)),
        )
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            col()
                .w_full()
                .px(18.)
                .py(14.)
                .gap(12.)
                .child(
                    row()
                        .w_full()
                        .gap(8.)
                        .center_y()
                        .child(el().grow(1.).min_w(0.).child(custom_field))
                        .child(
                            tactile(
                                row()
                                    .key("runner-custom-go")
                                    .role("button")
                                    .focusable(true)
                                    .label("执行")
                                    .h(34.)
                                    .px(14.)
                                    .gap(5.)
                                    .radius(8.)
                                    .center()
                                    .linear_gradient(
                                        135_f32.to_radians(),
                                        [(0., Color::srgb(0x2563eb)), (1., Color::srgb(0x4f46e5))],
                                    )
                                    .box_shadow(Shadow {
                                        y: 2.,
                                        blur: 8.,
                                        color: p.info.alpha(0.22),
                                        ..Default::default()
                                    }),
                            )
                            .child(icon(&g::PLAY, 12.).color(Color::WHITE))
                            .child(label("执行", TextStyle::new(12.5, 580.).lh(17.), Color::WHITE))
                            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                                let cmd = s.runner.custom.text.clone();
                                run_command(s, cmd, tx);
                            }),
                        ),
                )
                .child(label(
                    "已自动探测的常用脚本 · 报错后可一键发给 Agent 修复",
                    TextStyle::new(11.5, 500.).lh(16.),
                    p.faint,
                ))
                .child(scroll_list),
        )
        .modal_tx(true, close)
        .transition(opencode_ui::dialog::transition());

    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(close),
        card,
    ]
}
