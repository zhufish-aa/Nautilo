use super::*;
use motion::ease;
use opencode_ui::{
    dialog::compact_option_row,
    one_line::one_line,
    panel_chrome,
    scroller::scroller,
    widgets::BODY,
};
use rune::{Color, Cx, El, Icon, TextStyle, col, el, icon, row, text};
use rune::{Sequence, Shadow, Spring};
use rune_theme_opencode::icons as ic;
use session_view::palette::{Pal, pal};

pub(crate) mod add_project;
pub(crate) mod arena;
pub(crate) mod assistant;
pub(crate) mod browser;
pub(crate) mod changes;
pub(crate) mod controls;
pub(crate) mod dock;
mod find;
pub(crate) mod handoff;
mod input;
pub(crate) mod inspector;
pub(crate) mod models;
mod panel;
pub(crate) mod references;
pub(crate) mod revert;
pub(crate) mod runner;
pub(crate) mod session_timeline;
pub(crate) mod settings;
pub(crate) mod sidebar;
mod starter;
pub(crate) mod terminal;
pub(crate) mod usage;
mod work;
pub(crate) mod workflows;
pub(crate) mod workspace;
pub use find::search;
use input::composer_surface;
pub use input::{submit, toolbar};
#[cfg(test)]
pub use sidebar::relative_time;
use sidebar::{handle, sidebar};
pub use sidebar::{new_task, sidebar_size};
use starter::{project, starter, starter_controls};

#[allow(dead_code)]
mod g {
    include!("../assets/work-icons.rs");
    include!("../assets/icons.rs");
}
pub const COLUMN: f32 = 880.;
const SMALL: TextStyle = TextStyle::new(12., 450.).lh(18.);
const TITLE: TextStyle = TextStyle::new(15., 600.).lh(22.);
const NAV: TextStyle = TextStyle::new(13., 500.).lh(20.);
const META: TextStyle = TextStyle::new(10.5, 430.).lh(16.);
const RAIL: f32 = 56.;
const MIN_SIDEBAR: f32 = 180.;
const NARROW: f32 = 740.;
fn theme(dark: bool) -> Pal {
    let mut p = *pal(dark);
    let pair = |light, night| Color::srgb(if dark { night } else { light });
    p.bg_deep = pair(0xeaeff6, 0x08090d);
    p.bg_base = pair(0xfefeff, 0x101218);
    p.layer1 = pair(0xffffff, 0x0b0d12);
    p.layer2 = pair(0xf1f4f9, 0x141822);
    p.text = pair(0x080808, 0xf3f3f3);
    p.muted = pair(0x242426, 0xdedede);
    p.faint = pair(0x45454a, 0xbcbcbc);
    p.icon = p.muted;
    p.icon_muted = p.faint;
    p.border_muted = p.text.alpha(0.075);
    p.border = p.text.alpha(if dark { 0.14 } else { 0.10 });
    p.hover = p.text.alpha(if dark { 0.065 } else { 0.045 });
    p.pressed = p.text.alpha(0.09);
    p.info = pair(0x2563eb, 0x60a5fa);
    p.interactive = p.info;
    p.inline_code_bg = pair(0xf4f4f6, 0x22252d);
    p.success = pair(0x15805e, 0x4cc59e);
    p.warning = pair(0xb45309, 0xf59e0b);
    p.danger = pair(0xdc2626, 0xfb7185);
    p
}
fn shadow(p: &Pal, y: f32, blur: f32, light: f32, dark: f32) -> Shadow {
    Shadow {
        y,
        blur,
        color: if p.dark {
            Color::srgb(0).alpha(dark)
        } else {
            Color::srgb(0x0f172a).alpha(light)
        },
        ..Default::default()
    }
}
pub fn load_logos(s: &mut Desktop, cache: &rune::ImageCache) {
    for (id, bytes) in [
        (
            "codex",
            include_bytes!("../assets/harness/codex.png").as_slice(),
        ),
        (
            "claude-code",
            include_bytes!("../assets/harness/claude-code.png").as_slice(),
        ),
        (
            "kimi-code",
            include_bytes!("../assets/harness/kimi-code.png").as_slice(),
        ),
        (
            "opencode",
            include_bytes!("../assets/harness/opencode.png").as_slice(),
        ),
        (
            "deepseek",
            include_bytes!("../assets/harness/deepseek.png").as_slice(),
        ),
        (
            "antigravity",
            include_bytes!("../assets/harness/antigravity.png").as_slice(),
        ),
        (
            "trae",
            include_bytes!("../assets/harness/trae.png").as_slice(),
        ),
        (
            "omp",
            include_bytes!("../assets/harness/omp.svg").as_slice(),
        ),
        ("pi", include_bytes!("../assets/harness/pi.svg").as_slice()),
        (
            "commandcode",
            include_bytes!("../assets/harness/commandcode.svg").as_slice(),
        ),
    ] {
        s.logos.insert(id, cache.load_scaled(bytes, 36., 2.));
    }
}
fn agent_for<'a>(s: &'a Desktop, session: &Value) -> Option<&'a Value> {
    items(&s.catalog["agents"])
        .iter()
        .find(|a| a["id"] == session["agentInstanceId"])
}
pub fn agent(s: &Desktop) -> Option<&Value> {
    agent_for(s, s.current()?)
}
fn logo(s: &Desktop, p: &Pal, session: &Value, size: f32) -> El {
    let name = agent_for(s, session)
        .map(|a| str_at(a, "providerId"))
        .unwrap_or_default();
    let id = match name {
        "claude" => "claude-code",
        "kimi" => "kimi-code",
        "deepseek-harness" => "deepseek",
        other => other,
    };
    if let Some(image) = s.logos.get(id) {
        return el()
            .size(size, size)
            .pixels_fit(image.pixels(), rune::SurfaceFit::Fit);
    }
    icon(&g::MESSAGE_SQUARE, size).color(p.icon_muted)
}
fn mark(size: f32) -> El {
    el().size(size, size)
        .radius(if size > 34. { 13. } else { 11. })
        .center()
        .linear_gradient(
            145_f32.to_radians(),
            [(0., Color::srgb(0x363638)), (1., Color::srgb(0x151516))],
        )
        .child(icon(&g::MARK, size * 0.79).color(Color::WHITE))
}
fn tactile(b: El) -> El {
    b.hover_motion(ease(0.14), ease(0.18))
        .press_scale(0.97)
        .press_motion(ease(0.09), ease(0.2))
}
fn label(value: &str, style: TextStyle, ink: Color) -> El {
    text(one_line(value).into_owned())
        .font(style)
        .color(ink)
        .min_w(0.)
        .shrink()
        .truncate()
}
fn space() -> El {
    el().grow(1.)
}
fn button(
    p: &Pal,
    key: &str,
    title: &str,
    glyph: &'static Icon,
    full: bool,
    press: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let base = tactile(row())
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .gap(9.)
        .h(32.)
        .center_y()
        .radius(9.)
        .hover(p.hover)
        .press(p.pressed)
        .child(icon(glyph, 15.).color(p.icon).opacity(0.78))
        .on_press(press);
    if full {
        let mut line = base.w_full().px(10.).child(label(title, NAV, p.text));
        let shortcut = match key {
            "new" => "Ctrl N",
            "search" => "Ctrl K",
            _ => "",
        };
        if !shortcut.is_empty() {
            line = line.child(space()).child(
                label(shortcut, TextStyle::new(10., 500.).lh(13.5), p.faint)
                    .px(5.)
                    .py(1.)
                    .radius(4.)
                    .border(1., p.border_muted)
                    .fill(p.text.alpha(0.03))
                    .opacity(0.65),
            )
        }
        line
    } else {
        base.hover_scale(1.045)
            .w(32.)
            .center()
            .help(title.to_owned())
    }
}
fn link(p: &Pal, title: &str, glyph: &'static Icon, page: &'static str, full: bool) -> El {
    button(p, page, title, glyph, full, move |s, _| {
        s.navigate(page, "")
    })
}
fn small_link(p: &Pal, label_text: &str, page: &'static str) -> El {
    row()
        .key(page)
        .role("button")
        .focusable(true)
        .label(label_text.to_owned())
        .gap(5.)
        .px(10.)
        .h(30.)
        .center_y()
        .hover(p.hover)
        .radius(7.)
        .child(label(label_text, SMALL, p.muted))
        .child(icon(&ic::ARROW_UP_RIGHT, 13.).color(p.icon_muted))
        .on_press(move |s: &mut Desktop, _: &mut Tx| s.navigate(page, ""))
}
fn state(status: &str, p: &Pal) -> (&'static str, Color) {
    match status {
        "running" | "streaming" => ("运行中", p.info),
        "completed" => ("已完成", p.success),
        "failed" => ("失败", p.danger),
        "cancelled" | "stopped" => ("已停止", p.muted),
        "waiting" | "waiting_approval" | "waiting_input" => ("待处理", p.warning),
        _ => ("就绪", p.icon_muted),
    }
}
fn section(p: &Pal, title: &str) -> El {
    row()
        .w_full()
        .pt(12.)
        .pb(5.)
        .px(10.)
        .child(label(title, SMALL, p.faint))
}

fn project_name(s: &Desktop) -> &str {
    project(s).map(|v| str_at(v, "name")).unwrap_or("")
}
fn header(s: &Desktop, p: &Pal, small: bool, narrow: bool) -> El {
    let mut bar = row()
        .key("top")
        .h(46.)
        .w_full()
        .center_y()
        .gap(10.)
        .px(if small { 12. } else { 16. });
    if narrow {
        bar = bar.child(button(
            p,
            "show-sidebar",
            "展开侧栏",
            &g::PANEL_LEFT_OPEN,
            false,
            |s, tx| {
                s.narrow_sidebar = true;
                tx.animated()
            },
        ))
    }
    if !s.panel.page.is_empty() && !dock::is_tool(&s.panel.page) {
        return bar
            .child(button(
                p,
                "panel-back",
                "返回会话",
                &ic::ARROW_LEFT,
                false,
                |s, _| s.close_panel(),
            ))
            .child(label(panels::title(&s.panel.page), TITLE, p.text))
            .child(space())
            .child(button(
                p,
                "panel-reload",
                "刷新",
                &g::REFRESH_CW,
                false,
                |s, _| {
                    let (page, project) = (s.panel.page.clone(), s.panel.project.clone());
                    if page == "panel/browser" {
                        s.browser.reload();
                        return;
                    }
                    s.refresh();
                    s.navigate(&page, &project)
                },
            ));
    }

    if s.new_project.is_some() {
        return bar
            .child(space())
            .child(link(p, "助理设置", &g::SETTINGS_2, "agents", false));
    }
    dock::header(s, p, small, bar)
}
pub fn summary_text(t: &Value) -> Option<String> {
    let status = match str_at(t, "status") {
        "completed" => "已完成",
        "failed" => "执行异常",
        "stopped" | "cancelled" => "已中断",
        _ => return None,
    };
    let Some(ms) = t["durationMs"].as_u64() else {
        return Some(status.into());
    };
    let sec = ms / 1000;
    let duration = if sec == 0 {
        "不到1秒".to_owned()
    } else {
        [
            (sec / 3600, "小时"),
            (sec / 60 % 60, "分"),
            (sec % 60, "秒"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect::<String>()
    };
    Some(format!("{status}，用时 {duration}"))
}
fn chevron(p: &Pal, expanded: bool) -> El {
    icon(
        if expanded {
            &g::CHEVRON_DOWN
        } else {
            &g::CHEVRON_RIGHT
        },
        12.,
    )
    .color(p.faint.alpha(0.64))
}
pub fn command_header(p: &Pal, count: usize, open: bool, live: bool) -> El {
    let action = if live { "正在运行" } else { "运行了" };
    row()
        .key("command-header")
        .w_full()
        .h(28.)
        .pl(6.)
        .pr(4.)
        .center_y()
        .gap(6.)
        .child(
            el().size(16., 16.)
                .center()
                .child(icon(&g::TERMINAL, 14.).color(p.faint)),
        )
        .child(
            label(
                &format!("{action} {count} 条命令"),
                TextStyle::new(13., 400.).lh(20.),
                p.faint,
            )
            .grow(1.),
        )
        .child(chevron(p, open))
}
pub fn summary(s: &Desktop, p: &Pal, id: &str) -> Option<El> {
    let timeline = s.timeline.as_ref()?;
    let turn = timeline.prompt_turn(id)?;
    let value = summary_text(turn)?;
    let run = str_at(turn, "runId").to_owned();
    let expanded = timeline.expanded(&run);
    let (glyph, ink, fill, size) = match str_at(turn, "status") {
        "completed" => (
            &g::CHECK,
            p.success,
            if p.dark {
                p.success.alpha(0.14)
            } else {
                Color::srgb(0xedfcf4)
            },
            12.,
        ),
        "failed" => (&g::CIRCLE_ALERT, p.danger, Color::TRANSPARENT, 12.),
        _ => (&g::SQUARE, p.faint, Color::TRANSPARENT, 10.),
    };
    let muted = if turn["status"] == "failed" {
        p.danger
    } else {
        p.faint
    };
    Some(
        row().key("run-summary").w_full().mt(4.).child(
            row()
                .role("button")
                .label(value.clone())
                .focusable(true)
                .expanded(expanded)
                .help(if expanded {
                    "收起过程"
                } else {
                    "展开过程"
                })
                .h(28.)
                .pl(6.)
                .pr(9.)
                .gap(6.)
                .radius(14.)
                .center_y()
                .hover(p.hover)
                .child(
                    el().size(16., 16.)
                        .radius(8.)
                        .center()
                        .fill(fill)
                        .child(icon(glyph, size).color(ink)),
                )
                .child(label(&value, SMALL, muted))
                .child(chevron(p, expanded))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    if let Some(t) = s.timeline.as_mut() {
                        t.toggle_process(&run)
                    }
                }),
        ),
    )
}

fn body(s: &Desktop, p: &Pal, small: bool, chat_width: f32, inspector_reserve: f32) -> El {
    if s.new_project.is_some() || s.current().is_none() {
        return starter(s, p, small);
    }
    let content_width = (chat_width - inspector_reserve).max(0.);
    let content_small = content_width <= 680.;
    if s.arena_compare_open && s.arena_siblings().len() >= 2 {
        return col()
            .key("arena-compare-body")
            .grow(1.)
            .w_full()
            .pr(inspector_reserve)
            .shrink()
            .min_h(0.)
            .child(arena::comparison_view(s, p, content_width));
    }
    if s.timeline.is_none() {
        return col()
            .grow(1.)
            .center()
            .w_full()
            .pr(inspector_reserve)
            .child(label(
                if s.error.is_empty() {
                    "正在载入会话…"
                } else {
                    "未能载入会话"
                },
                BODY,
                p.muted,
            ));
    }

    let region = col()
        .key(format!("thread-{}", s.session))
        .sequence(Sequence::new(motion::ENTER).release())
        .grow(1.)
        .w_full()
        .pr(inspector_reserve)
        .shrink()
        .min_h(0.)
        .child(session_timeline::view(s, p, content_small, content_width));
    if s.team() {
        return region.child(row().w_full().center().padding(16.).child(small_link(
            p,
            "查看团队",
            "teams",
        )));
    }

    region.child(composer_surface(s, p, false, content_small))
}

fn titlebar(p: &Pal) -> El {
    row()
        .key("titlebar")
        .window_drag()
        .w_full()
        .h(30.)
        .pl(if cfg!(target_os = "macos") { 88. } else { 14. })
        .gap(9.)
        .center_y()
        .child(icon(&g::PANELS_TOP_LEFT, 14.).color(p.faint))
        .child(label("Nautilo", TextStyle::new(11., 400.).lh(16.), p.muted))
}
pub fn view(s: &Desktop, cx: &mut Cx<Desktop>) -> El {
    session_view::scroller::set_device_scale(cx.env().scale);
    session_view::themes::set_active("");
    opencode_ui::style::set_content_w(COLUMN);
    let reduced = s.reduce_motion || cx.system_reduced_motion();
    cx.reduced_motion(reduced);
    static THEME_OVERRIDE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    let dark = THEME_OVERRIDE
        .get_or_init(|| {
            match std::env::args()
                .skip_while(|a| a != "--theme")
                .nth(1)
                .as_deref()
            {
                Some("light") => Some(false),
                Some("dark") => Some(true),
                _ => None,
            }
        })
        .or(s.dark)
        .unwrap_or_else(|| cx.system_dark());
    let [indigo, sky] = settings::tints(s, dark);
    let p = &settings::palette(s, theme(dark));
    let width = cx.window_size().0;
    let narrow = width < NARROW;
    let full = if narrow { s.narrow_sidebar } else { s.sidebar };
    let (expanded, max) = sidebar_size(width, s.sidebar_width);
    let sidebar_w = if narrow {
        0.
    } else if full {
        expanded
    } else {
        RAIL
    };
    let available = (width - sidebar_w - if narrow { 18. } else { 10. }).max(0.);
    let dock_width = s.dock.size(available);
    let chat_width = (available - dock_width).max(0.);
    let small = chat_width <= 680.;
    let mut shell = col()
        .key("nautilo")
        .w_full()
        .h_full()
        .fill(p.bg_deep)
        .child(
            el().inert()
                .a11y_hidden()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radial_gradient(
                    [70. / width.max(1.), 0.],
                    [500., 460.],
                    [(0., indigo), (1., indigo.alpha(0.))],
                ),
        )
        .child(
            el().inert()
                .a11y_hidden()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radial_gradient([0., 1.], [520., 460.], [(0., sky), (1., sky.alpha(0.))]),
        )
        .child(titlebar(p));
    if s.settings.visible() {
        return settings::view(s, p, cx.window_size(), shell);
    }
    let mut content = row().key("workspace").w_full().grow(1.).min_h(0.).shrink();
    if narrow && full {
        return shell.child(
            content
                .child(sidebar(s, p, (width - 48.).clamp(180., 320.), true, true))
                .child(
                    el().grow(1.)
                        .h_full()
                        .on_press(|s: &mut Desktop, _: &mut Tx| s.narrow_sidebar = false),
                ),
        );
    }
    if !narrow {
        content = content.child(sidebar(s, p, sidebar_w, full, false))
    }
    let surface = if s.new_project.is_some() && dark {
        Color::srgb(0x080a0f)
    } else {
        p.bg_base
    };
    let frame = row()
        .key("main")
        .grow(1.)
        .shrink()
        .min_w(0.)
        .h_full()
        .radius(16.)
        .clip_soft(0.)
        .fill(surface)
        .border(1., Color::WHITE.alpha(if dark { 0.09 } else { 0.9 }))
        .box_shadow(shadow(p, 12., 36., 0.07, 0.48));
    let special =
        s.settings.is_embedded() || matches!(s.panel.page.as_str(), "assistant" | "workflows");
    let mut main = col()
        .key("session-chat-column")
        .grow(1.)
        .shrink()
        .min_w(0.)
        .clip_x()
        .h_full()
        .children((!special).then(|| header(s, p, small, narrow)))
        .children((!special).then(|| arena::top_strip(s, p)).flatten())
        .children((!special).then(|| runner::status_strip(s, p)).flatten());
    if !special && !s.error.is_empty() {
        main = main.child(
            row()
                .w_full()
                .px(12.)
                .h(40.)
                .gap(8.)
                .center_y()
                .child(label(&s.error, BODY, p.danger).help(s.error.clone()))
                .child(space())
                .child(button(
                    p,
                    "retry",
                    "刷新会话",
                    &ic::REFRESH,
                    false,
                    |s, _| {
                        s.refresh();
                        if !s.session.is_empty() {
                            s.select(s.session.clone());
                        } else {
                            s.error.clear();
                        }
                    },
                ))
                .child(button(p, "clear", "关闭", &ic::CLOSE, false, |s, _| {
                    s.error.clear()
                })),
        );
    } else if !special && !s.status.is_empty() {
        main = main.child(
            row()
                .w_full()
                .h(28.)
                .px(18.)
                .child(label(&s.status, SMALL, p.muted)),
        );
    }
    let inspector_open = s.dock.inspector
        && !s.settings.is_embedded()
        && s.current().is_some()
        && (s.panel.page.is_empty() || dock::is_tool(&s.panel.page));
    let inspector_reserve = if inspector_open {
        inspector::reserve_width(chat_width)
    } else {
        0.
    };
    main = main.child(if s.settings.is_embedded() {
        settings::embedded_view(s, p, chat_width, cx.window_size().1 - 46., narrow)
    } else if s.panel.page == "assistant" {
        assistant::view(s, p, chat_width, cx.window_size().1 - 38., narrow)
    } else if s.panel.page == "workflows" {
        workflows::view(s, p, chat_width, cx.window_size().1 - 38., narrow)
    } else if !s.panel.page.is_empty() && !dock::is_tool(&s.panel.page) {
        panel::view(s, p)
    } else {
        body(s, p, small, chat_width, inspector_reserve)
    });
    if inspector_open {
        main = main.child(inspector::card(s, p, chat_width, cx.window_size().1))
    }
    let mut frame = frame;
    if !s.dock.max && chat_width > 0. {
        frame = frame.child(main)
    }
    if s.dock.open {
        frame = frame.child(dock::view(s, p, dock_width, available, cx.env().scale))
    }

    content = content.child(
        col()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .h_full()
            .pr(8.)
            .pb(8.)
            .pl(if narrow { 8. } else { 0. })
            .child(frame),
    );
    if full && !narrow {
        content = content.child(handle(expanded, max, p))
    }
    shell = shell.child(content);
    if s.settings.is_embedded() {
        shell = shell.children(settings::embedded_overlays(s, p, cx.window_size()));
    }
    shell = shell.children(session_view::overlays(s, p, cx));
    shell = shell.children(session_timeline::overlays(s, p, cx.window_size()));
    if s.settings.tour > 0 {
        return shell.children(settings::tour(&s.settings, p, width, cx.window_size().1));
    }
    if let Some(id) = &s.deleting {
        shell = shell.children(sidebar::delete_dialog(s, p, id, cx.window_size()))
    } else if let Some(form) = &s.add_project {
        shell = shell.children(add_project::dialog(s, form, p, cx.window_size()))
    } else if let Some(k) = s.controls.open {
        shell = shell.children(controls::menu(s, p, cx.window_size(), k))
    } else if s.dock.overview {
        shell = shell.children(dock::overview(s, p, cx.window_size()))
    } else if s.models.open {
        shell = shell.children(models::dialog(s, p, cx.window_size()))
    } else if s.handoff.open {
        shell = shell.children(handoff::dialog(s, p, cx.window_size()))
    } else if s.runner.open {
        shell = shell.children(runner::dialog(s, p, cx.window_size()))
    } else if s.attention_open {
        shell = shell.children(sidebar::attention_dialog(s, p, cx.window_size()))
    } else if s.searching {
        shell = shell.children(find::dialog(s, p, cx.window_size()))
    } else if s.settings.snippet.is_some() {
        shell = shell.child(settings::snippet_menu(s, p, cx.window_size()));
    } else if s.references.open() && !s.dock.max && s.picker.is_none() {
        shell = shell.children(references::menu(s, p, cx.window_size()))
    } else if s.usage.open && !s.dock.max && s.current().is_some() && s.picker.is_none() {
        shell = shell.child(usage::popover(s, p, cx.window_size()))
    }
    if let Some((msg, tone, _)) = &s.toast {
        let (glyph, tint) = match *tone {
            "ok" => (&g::CHECK, p.success),
            "warn" => (&g::ALERT_TRIANGLE, p.warning),
            _ => (&g::INFO, p.info),
        };
        let pill = row()
            .key("workspace-toast")
            .inert()
            .h(34.)
            .px(14.)
            .gap(8.)
            .center_y()
            .radius(999.)
            .fill(if p.dark {
                Color::srgb(0x1b1e28).alpha(0.96)
            } else {
                Color::WHITE.alpha(0.96)
            })
            .border(1., p.border)
            .box_shadow(shadow(p, 8., 24., 0.12, 0.42))
            .child(
                el().size(18., 18.)
                    .radius(9.)
                    .center()
                    .fill(tint.alpha(0.14))
                    .child(icon(glyph, 11.).color(tint)),
            )
            .child(label(msg, TextStyle::new(12.5, 500.).lh(18.), p.text));
        shell = shell.child(
            row()
                .key("workspace-toast-host")
                .inert()
                .pin(Some(0.), Some(48.), Some(0.), None)
                .child(space())
                .child(pill)
                .child(space()),
        );
    }
    shell
}

#[cfg(test)]
mod tests {
    use super::*;
    fn has(el: &El, key: &str) -> bool {
        el.key.as_deref() == Some(key) || el.children.iter().any(|child| has(child, key))
    }
    #[test]
    fn native_components_keep_their_controls_in_both_themes() {
        // Inspect component values only. No application runtime or window is created.
        rune::ensure_el_hooks();
        opencode_i18n::set_locale("zh");
        let mut s = Desktop::from_initial(
            json!({"catalog":{
                "projects":[{"id":"p","name":"Project","sessions":[{"id":"s","title":"Title","projectId":"p","agentInstanceId":"a"}]}],
                "agents":[{"id":"a","enabled":true,"displayName":"Harness","providerId":"codex"}]
            }}),
            true,
        );
        for dark in [true, false] {
            s.select("s".into());
            let p = &theme(dark);
            assert!(has(&sidebar(&s, p, 280., true, false), "session-s"));
            let rail = sidebar(&s, p, RAIL, false, false);
            for key in ["toggle", "new", "search", "settings"] {
                assert!(has(&rail, key), "missing {key}");
            }
            let ordinary = composer_surface(&s, p, false, true);
            for key in ["add", "permission", "model", "submit", "prompt"] {
                assert!(has(&ordinary, key), "missing {key}");
            }
            assert!(has(&submit(&s, p, true, true), "stop"));
            s.fx.sent("id".into(), 1.);
            let launched = composer_surface(&s, p, false, false);
            for key in ["send-line", "launch-arrow", "ripple"] {
                assert!(has(&launched, key), "missing {key}");
            }
            new_task(&mut s, &mut Tx::default());
            let draft = starter(&s, p, true);
            for key in [
                "welcome",
                "draft-project",
                "draft-agent",
                "model",
                "prompt",
                "submit",
                "draft-team",
            ] {
                assert!(has(&draft, key), "missing {key}");
            }
            s.picker = Some(Picker::Agent);
            assert!(has(&starter(&s, p, true), "choice-a"));
        }
    }
    #[test]
    fn sidebar_children_stay_in_place_when_selection_moves() {
        rune::ensure_el_hooks();
        let mut s = Desktop::from_initial(json!({}), true);
        let item = json!({"id":"one","title":"切换会话","agentInstanceId":"a"});
        let keys = |s: &Desktop| {
            sidebar::session_line(s, &theme(false), &item, 0)
                .children
                .iter()
                .map(|v| v.key.as_deref().unwrap_or_default().to_string())
                .collect::<Vec<_>>()
        };
        let before = keys(&s);
        s.session = "one".into();
        assert_eq!(keys(&s), before);
        assert_eq!(
            before,
            ["session-surface", "identity", "title", "timestamp"]
        );
    }
    #[test]
    fn completed_turn_uses_one_folded_command_header_and_retains_the_answer() {
        use opencode_kit::model::Message;
        use session_view::turns::{Block, fold, group};
        rune::ensure_el_hooks();
        opencode_i18n::set_locale("zh");
        let mut s = Desktop::from_initial(
            json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s"}]}]},"sessionId":"s","snapshot":{"revision":1,
            "turns":[{"runId":"r","status":"completed","durationMs":16500,"finalBlockId":"done"}],
            "blocks":[
                {"seq":1,"runId":"r","blockId":"q","kind":"user_prompt","content":{"text":"推送"},"sealed":true},
                {"seq":2,"runId":"r","blockId":"a","kind":"assistant_text","content":{"text":"我把刚才的优化提交推送到当前远端分支。"},"sealed":true},
                {"seq":3,"runId":"r","blockId":"c1","kind":"tool_call","content":{"payload":{"command":"git status"}},"sealed":true},
                {"seq":4,"runId":"r","blockId":"c2","kind":"tool_call","content":{"payload":{"command":"git push"}},"sealed":true},
                {"seq":5,"runId":"r","blockId":"done","kind":"assistant_text","content":{"text":"已推送"},"sealed":true}
            ]}}),
            true,
        );
        let p = theme(false);
        let t = s.timeline.as_ref().unwrap();
        let turn = t.prompt_turn("s:q").unwrap();
        assert_eq!(summary_text(turn).as_deref(), Some("已完成，用时 16秒"));
        assert!(summary_text(&json!({"status":"running"})).is_none());
        assert!(t.commentary("s:a", true) && !t.commentary("s:done", false));
        assert!(has(&summary(&s, &p, "s:q").unwrap(), "run-summary"));
        let steps = t
            .talk
            .messages
            .iter()
            .filter_map(|m| match m {
                Message::Assistant(a) => Some(a),
                _ => None,
            })
            .collect::<Vec<_>>();
        let blocks = fold(&steps, false);
        assert_eq!(blocks.len(), 3);
        let Block::Group { key, steps, at } = &blocks[1] else {
            panic!("expected a command group")
        };
        assert_eq!(steps.len(), 2);
        assert!(!s.expanded().contains(key));
        let face = group(
            &s,
            &p,
            "s",
            key,
            steps,
            at,
            1..5,
            false,
            1.,
            &HashSet::new(),
        );
        assert!(has(&face, "command-header"));
        let t = s.timeline.as_mut().unwrap();
        t.toggle_process("r");
        assert_eq!(
            t.talk.messages.iter().map(Message::id).collect::<Vec<_>>(),
            ["s:q", "s:done"]
        );
        assert_eq!(t.apply(json!({"reset":false,"revision":2,"changes":[{"operations":[
          {"type":"block_updated","blockId":"c1","status":"completed"},
          {"type":"block_created","block":{"seq":6,"runId":"r2","blockId":"next","kind":"assistant_text","sealed":false,"content":{"text":"新"}}}
        ]}]})),Some(true));
        assert_eq!(t.apply(json!({"reset":false,"revision":3,"changes":[{"operations":[{"type":"block_delta","blockId":"next","text":"答复"}]}]})),Some(true));
        assert_eq!(t.talk.messages.len(), 3);
        t.toggle_process("r");
        assert_eq!(t.talk.messages.len(), 6);
        assert_eq!(t.talk.messages[5].id(), "s:next");
    }
}
