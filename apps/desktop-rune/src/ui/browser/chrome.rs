//! BrowserTabs and the browser navigation strip.
use super::*;

const SHUTTER: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.24),
    rune::Beat::new(0.15).opacity(0.).easing(motion::OUT),
];
fn active_line(s: &Desktop, c: Colors) -> El {
    let line = el()
        .key("br-tab-indicator")
        .pin(Some(0.), None, Some(0.), Some(1.))
        .h(2.)
        .radius(2.)
        .fill(c.accent)
        .box_shadow(Shadow {
            blur: 8.,
            color: c.focus,
            ..Default::default()
        })
        .inert();
    if s.reduce_motion {
        line
    } else {
        line.matched("web-active-tab")
            .matched_in_place()
            .matched_motion(Spring::from_stiffness_damping(460., 36., 0.8))
    }
}
pub(super) fn header(
    s: &Desktop,
    c: Colors,
    sid: SpaceId,
    insets: Option<rune::ChromeInsets>,
) -> El {
    let detached = insets.is_some();
    let insets = insets.unwrap_or_default();
    let b = s.browser.get(sid);
    let current = b.current();
    let live = current.and_then(|id| s.browser.host.as_ref()?.tab(id));
    let zoom = live.map(|t| t.zoom).unwrap_or(1.);
    let mut strip = row()
        .key("browser-tabs")
        .role("tablist")
        .label("此窗口的标签页")
        .h(36.)
        .center_y()
        .shrink()
        .min_w(0.)
        .scroll_x();
    for &key in &b.strip.order {
        let title = s.browser.title(key);
        let active = key == b.strip.active;
        let hovered = b.strip.hover == Some(key);
        let ink = if active { c.text } else { c.secondary };
        let loading = matches!(key,Tab::Page(id) if s.browser.host.as_ref().and_then(|h|h.tab(id)).is_some_and(|v|v.loading));
        let mut glyph = icon(if loading { &g::REFRESH_CW } else { &g::GLOBE }, 14.).color(ink);
        if let Tab::Page(id) = key
            && !loading
            && let Some((_, image)) = s.browser.icons.get(&id)
        {
            glyph = el()
                .size(14., 14.)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fit);
        }
        if loading && !s.reduce_motion {
            glyph = glyph.sequence(Sequence::new(motion::SPIN).repeating().fps(30.))
        }
        let item = row()
            .key(key.key())
            .h(36.)
            .w(184.)
            .min_w(110.)
            .max_w(184.)
            .shrink()
            .pl(10.)
            .pr(6.)
            .gap(2.)
            .center_y()
            .fill(if active {
                c.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(c.hover)
            .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
                if inside {
                    s.browser.get_mut(sid).strip.hover = Some(key)
                } else if s.browser.get_mut(sid).strip.hover == Some(key) {
                    s.browser.get_mut(sid).strip.hover = None
                }
            })
            .on_middle_press(move |s: &mut Desktop| s.browser.close(sid, key))
            .child(
                row()
                    .h_full()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(7.)
                    .center_y()
                    .role("tab")
                    .focusable(true)
                    .label(title.clone())
                    .help(title.clone())
                    .child(glyph)
                    .child(
                        label(
                            &title,
                            if active {
                                TextStyle::new(12., 500.).lh(18.)
                            } else {
                                TEXT
                            },
                            ink,
                        )
                        .grow(1.)
                        .min_w(0.)
                        .shrink(),
                    )
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.browser.select(sid, key);
                        tx.scroll_into_view(key.key())
                    }),
            )
            .child(
                icon_button(
                    c,
                    &format!("close-{}", key.key()),
                    "关闭标签页",
                    &g::X,
                    false,
                    true,
                    move |s, _| s.browser.close(sid, key),
                )
                .size(20., 24.)
                .opacity(if active {
                    1.
                } else if hovered {
                    0.7
                } else {
                    0.
                }),
            )
            .children(active.then(|| active_line(s, c)));
        strip = strip.child(item);
    }
    let mut zoom_btn = row()
        .h(26.)
        .px(4.)
        .center()
        .radius(6.)
        .help("恢复网页缩放")
        .child(label(
            &format!("{:.0}%", zoom * 100.),
            CAPTION,
            if zoom == 1. { c.secondary } else { c.accent },
        ));
    if let Some(id) = current {
        zoom_btn = zoom_btn
            .hover(c.hover)
            .on_press(move |s: &mut Desktop| host(s).step_zoom(id, 0))
    } else {
        zoom_btn = zoom_btn.opacity(0.36)
    }
    row()
        .key("browser-header")
        .w_full()
        .h(36.)
        .pl(8. + insets.leading)
        .pr(8. + insets.trailing)
        .center_y()
        .gap(4.)
        .fill(c.chrome)
        .children((!detached).then(|| {
            row()
                .size(24., 24.)
                .center()
                .child(
                    el().pin(None, Some(0.), Some(0.), Some(0.))
                        .w(1.)
                        .fill(c.subtle)
                        .inert(),
                )
                .child(
                    el().size(6., 6.)
                        .radius(3.)
                        .fill(if live.is_some_and(|t| t.prompts.agent_driven) {
                            c.accent
                        } else {
                            c.green
                        })
                        .help("浏览器"),
                )
        }))
        .child(strip)
        .child(icon_button(
            c,
            "browser-add-tab",
            "新建标签页",
            &g::PLUS,
            false,
            true,
            move |s, tx| {
                s.browser.start_blank(sid);
                tx.scroll_into_view(s.browser.get_mut(sid).strip.active.key());
                tx.focus_when_shown("web-address", false)
            },
        ))
        .child(if detached {
            space().h_full().window_drag()
        } else {
            space()
        })
        .child(
            row()
                .key("web-overview")
                .role("button")
                .focusable(true)
                .h(26.)
                .px(6.)
                .gap(5.)
                .center_y()
                .radius(6.)
                .hover(c.hover)
                .label("浏览器窗口总览")
                .help("浏览器窗口总览")
                .child(icon(&g::LAYOUT_GRID, 14.).color(c.secondary))
                .child(label(
                    &s.browser.spaces.len().to_string(),
                    CAPTION,
                    c.secondary,
                ))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.browser.get_mut(sid).strip.menu = false;
                    spaces::open(s, tx, None);
                }),
        )
        .children(detached.then(|| spaces::pin(s, c)))
        .child(zoom_btn)
        .children((!detached).then(|| {
            icon_button(
                c,
                "web-detach",
                "移到独立窗口",
                &spaces::EXTERNAL,
                false,
                true,
                move |s, tx| spaces::open(s, tx, Some(sid)),
            )
        }))
        .child(
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(1.)
                .fill(c.subtle)
                .inert(),
        )
}
fn divider(c: Colors) -> El {
    row()
        .w(7.)
        .center()
        .child(el().size(1., 14.).fill(c.subtle))
}
pub(super) fn navigation(s: &Desktop, p: &Pal, c: Colors, width: f32, sid: SpaceId) -> El {
    let b = s.browser.get(sid);
    let compact = width <= 500.;
    let current = b.current();
    let id = current.unwrap_or_default();
    let tab = s.browser.host.as_ref().and_then(|h| h.tab(id));
    let page = tab.is_some_and(|t| !t.url.is_empty() && t.url != "about:blank");
    let loading = tab.is_some_and(|t| t.loading);
    let copied = matches!(b.feedback, Some((Feedback::Copy, _)));
    let captured = matches!(b.feedback, Some((Feedback::Capture, _)));
    let picking = tab.is_some_and(|t| t.inspecting);
    let prev = tab.is_some_and(|t| t.can_go_back);
    let next = tab.is_some_and(|t| t.can_go_forward);
    let navigators = row()
        .center_y()
        .gap(if compact { 0. } else { 2. })
        .child(icon_button(
            c,
            "web-back",
            "后退",
            &ic::ARROW_LEFT,
            false,
            prev,
            move |s, _| host(s).back(id),
        ))
        .child(icon_button(
            c,
            "web-forward",
            "前进",
            &ic::ARROW_RIGHT,
            false,
            next,
            move |s, _| host(s).forward(id),
        ))
        .child(icon_button(
            c,
            "web-refresh",
            if loading {
                "停止加载"
            } else {
                "刷新 · Shift 强刷"
            },
            if loading { &g::X } else { &g::REFRESH_CW },
            false,
            loading || page,
            move |s, tx| {
                if loading {
                    host(s).stop(id)
                } else if tx.mods().shift {
                    host(s).reload_ignore_cache(id)
                } else {
                    s.browser.reload_in(sid)
                }
            },
        ));
    let edit = opencode_ui::style::field(&b.address, TEXT)
        .key("web-address")
        .label("网址")
        .single_line()
        .spellcheck(false)
        .placeholder("搜索或输入网址", c.muted)
        .selection_style(p.field_selection)
        .color(c.text)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .on_edit(move |s: &mut Desktop| &mut s.browser.get_mut(sid).address)
        .on_focus_change(move |s: &mut Desktop, focused, _: &mut Tx| {
            let wake = s.browser.wake.clone();
            let b = s.browser.get_mut(sid);
            b.strip.expanded = focused;
            b.strip.choice = None;
            b.strip.edited = false;
            if focused {
                b.strip.menu = false;
                b.address.anchor = 0;
                b.address.focus = b.address.text.len();
                b.start.scan(wake)
            } else if b.address.text != b.last_url {
                b.address = TextEdit::new(b.last_url.clone())
            }
        })
        .on_input_change(move |s: &mut Desktop, _: &mut Tx| {
            let strip = &mut s.browser.get_mut(sid).strip;
            strip.expanded = true;
            strip.edited = true;
            strip.choice = None
        })
        .on_submit(move |s: &mut Desktop, tx: &mut Tx| go(s, sid, tx));
    let edit = if !b.address.focused
        && let Ok(url) = url::Url::parse(&b.address.text)
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
    {
        let display = url.as_str();
        let prefix = url[..url::Position::BeforeHost].len();
        let end = url[..url::Position::AfterPort].len();
        row()
            .min_w(0.)
            .shrink()
            .grow(1.)
            .h(24.)
            .center_y()
            .child(edit.opacity(0.))
            .child(
                row()
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .center_y()
                    .child(
                        label(display, TEXT, c.muted)
                            .spans(vec![rune::Span::new(prefix, end).color(c.text)]),
                    )
                    .inert(),
            )
    } else {
        row()
            .min_w(0.)
            .shrink()
            .grow(1.)
            .h(24.)
            .center_y()
            .child(edit)
    };
    let address = row()
        .key("web-url")
        .grow(1.)
        .min_w(40.)
        .shrink()
        .h(28.)
        .pl(7.)
        .pr(2.)
        .gap(5.)
        .center_y()
        .radius(8.)
        .border(
            1.,
            if b.address.focused {
                c.accent
            } else {
                c.border
            },
        )
        .fill(c.recessed)
        .box_shadow(Shadow {
            spread: 1.,
            color: if b.address.focused {
                c.soft
            } else {
                Color::TRANSPARENT
            },
            ..Default::default()
        })
        .children((!compact).then(|| {
            icon(
                if b.last_url.starts_with("https:") {
                    &g::SHIELD_CHECK
                } else {
                    &g::GLOBE
                },
                14.,
            )
            .color(c.secondary)
        }))
        .child(edit)
        .children(page.then(|| {
            icon_button(
                c,
                "web-copy",
                "复制链接",
                if copied { &g::CHECK } else { &ic::COPY },
                false,
                true,
                move |s, tx| {
                    tx.copy(s.browser.get_mut(sid).last_url.clone());
                    s.browser.get_mut(sid).feedback = Some((Feedback::Copy, tx.clock() + 1.1));
                    tx.wake_at(tx.clock() + 1.1);
                },
            )
            .size(24., 24.)
            .preserve_focus_on_press(true)
        }));
    let mut tools = row()
        .center_y()
        .gap(if compact { 0. } else { 3. })
        .child(icon_button(
            c,
            "web-pick",
            "拾取网页元素",
            &g::TARGET,
            picking,
            page,
            move |s, _| {
                let Some(target) = destination(s, sid) else {
                    return;
                };
                s.browser.get_mut(sid).pick = Some((id, target));
                s.browser.get_mut(sid).region = None;
                host(s).toggle_inspect(id)
            },
        ))
        .child(icon_button(
            c,
            "web-region",
            "框选区域截屏入聊",
            &REGION,
            b.region.is_some(),
            page,
            move |s, _| toggle_region(s, sid, id),
        ))
        .child(icon_button(
            c,
            "web-capture",
            "截屏入聊",
            if captured { &g::CHECK } else { &CAMERA },
            b.snap.is_some(),
            page && b.snap.is_none(),
            move |s, _| capture(s, sid, id, None),
        ))
        .children((!compact).then(|| divider(c)))
        .child(icon_button(
            c,
            "web-diag",
            "控制台 / 网络诊断",
            &g::CHART_COLUMN,
            b.diagnostics,
            page,
            move |s, _| s.browser.get_mut(sid).diagnostics ^= true,
        ))
        .child(icon_button(
            c,
            "web-device",
            "响应式视口",
            &ic::MONITOR,
            b.devices || tab.is_some_and(|t| t.device.is_some()),
            page,
            move |s, _| s.browser.get_mut(sid).devices ^= true,
        ))
        .child(icon_button(
            c,
            "web-devtools",
            "当前原生浏览器没有提供独立 DevTools 窗口",
            &ic::CODE,
            false,
            false,
            |_, _| {},
        ))
        .children((!compact).then(|| divider(c)));
    let agent = tab.is_some_and(|t| t.prompts.agent_driven);
    let mut take = row()
        .key("web-control")
        .role("button")
        .h(26.)
        .px(if compact { 6. } else { 9. })
        .gap(6.)
        .center_y()
        .radius(13.)
        .border(1., if agent { c.focus } else { c.border })
        .fill(if agent { c.soft } else { c.hover })
        .child(icon(&g::HAND, 14.).color(if agent { c.accent } else { c.secondary }))
        .children((!compact).then(|| {
            label(
                if agent { "AI 操控中" } else { "接管" },
                SMALL,
                if agent { c.accent } else { c.secondary },
            )
        }));
    if agent {
        take = take
            .help("点击接管")
            .on_press(move |s: &mut Desktop| host(s).set_agent_driven(id, false))
    } else {
        take = take
            .opacity(0.36)
            .help("当前由你操作，未连接 AI 自动化服务")
    }
    tools = tools.child(take).child(icon_button(
        c,
        "web-menu",
        "浏览器菜单",
        &g::ELLIPSIS,
        b.strip.menu,
        true,
        move |s, _| {
            s.browser.get_mut(sid).strip.menu ^= true;

            s.browser.get_mut(sid).strip.expanded = false
        },
    ));
    row()
        .key("web-navigation")
        .w_full()
        .h(36.)
        .center_y()
        .gap(if compact { 3. } else { 6. })
        .px(if compact { 5. } else { 8. })
        .fill(c.toolbar)
        .child(navigators)
        .child(address)
        .child(tools)
        .child(
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(1.)
                .fill(c.subtle)
                .inert(),
        )
        .children((captured && !s.reduce_motion).then(|| {
            el().key("web-shutter")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(c.accent)
                .sequence(Sequence::new(SHUTTER))
                .inert()
        }))
        .children(loading.then(|| {
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .w_frac(0.55)
                .h(1.5)
                .fill(c.accent)
                .inert()
        }))
}
fn toggle_region(s: &mut Desktop, sid: SpaceId, id: u64) {
    if s.browser
        .host
        .as_ref()
        .and_then(|h| h.tab(id))
        .is_some_and(|t| t.inspecting)
    {
        host(s).toggle_inspect(id)
    }
    s.browser.get_mut(sid).region = if s.browser.get_mut(sid).region.is_some() {
        None
    } else {
        Some([0.; 4])
    }
}
fn popup(c: Colors, width: f32) -> El {
    col()
        .w(width)
        .padding(4.)
        .fill(c.toolbar)
        .border(1., c.border)
        .radius(9.)
        .box_shadow(Shadow {
            y: 10.,
            blur: 30.,
            color: c.shadow,
            ..Default::default()
        })
}
pub(super) fn overlays(
    mut root: El,
    s: &Desktop,
    p: &Pal,
    c: Colors,
    width: f32,
    sid: SpaceId,
    detached: bool,
) -> El {
    let b = s.browser.get(sid);
    let entries = s.browser.suggestions(sid);
    if !b.strip.menu && entries.is_empty() {
        return root;
    }
    // Keep the omnibox interactive while its suggestion list is open.
    let offset = if b.strip.menu { 0. } else { 72. };
    let mut layer = el()
        .pin(Some(0.), Some(offset), Some(0.), Some(0.))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.browser.get_mut(sid).strip.expanded = false;
            s.browser.get_mut(sid).strip.menu = false;
            tx.blur()
        });
    if b.strip.menu {
        let id = b.current();
        let mut list =
            popup(c, 200.)
                .key("web-more")
                .role("menu")
                .pin(None, Some(73.), Some(8.), None);
        for (op, title, glyph) in [
            ("hard", "清缓存强刷", &g::REFRESH_CW),
            ("external", "用默认浏览器打开", &g::ARROW_UP_RIGHT),
            ("region", "区域截屏入聊", &REGION),
            ("home", "返回起始页", &g::GLOBE),
            ("find", "在网页中查找", &g::SEARCH),
            ("out", "缩小", &ic::MINUS),
            ("reset", "恢复 100%", &g::TARGET),
            ("in", "放大", &g::PLUS),
            ("dock", "放回工作台", &g::PANEL_RIGHT),
        ] {
            if op == "dock" && (!detached || b.session.as_ref().is_none_or(|v| v.is_empty())) {
                continue;
            }
            if op == "out" || op == "dock" {
                list = list.child(workspace::line(p))
            }
            let mut item = row()
                .key(format!("web-menu-{op}"))
                .role("menuitem")
                .h(30.)
                .w_full()
                .center_y()
                .gap(8.)
                .px(8.)
                .radius(5.)
                .child(icon(glyph, 14.).color(c.secondary))
                .child(label(title, TEXT, c.text));
            if op == "dock" {
                item = item
                    .hover(c.hover)
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        spaces::return_to_dock(s, tx, sid)
                    });
            } else if let Some(id) = id.filter(|_| {
                op != "find" || s.browser.host.as_ref().is_some_and(|h| h.engine_find())
            }) {
                item = item
                    .hover(c.hover)
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.browser.get_mut(sid).strip.menu = false;
                        match op {
                            "home" => s.browser.home(sid),
                            "hard" => host(s).reload_ignore_cache(id),
                            "external" => {
                                if let Ok(url) = url::Url::parse(&s.browser.get_mut(sid).last_url)
                                    && matches!(url.scheme(), "https" | "http")
                                    && let Err(e) = tx.open_url(url.as_str())
                                {
                                    s.browser.get_mut(sid).notice = e.to_string()
                                }
                            }
                            "region" => toggle_region(s, sid, id),
                            "find" => {
                                s.browser.get_mut(sid).query = Some(TextEdit::default());
                                tx.focus_when_shown("page-find", false)
                            }
                            _ => host(s).step_zoom(
                                id,
                                match op {
                                    "out" => -1,
                                    "in" => 1,
                                    _ => 0,
                                },
                            ),
                        }
                    })
            } else {
                item = item.opacity(0.36)
            }
            list = list.child(item)
        }
        layer = layer.child(list)
    } else {
        let left = if width <= 500. { 41. } else { 95. };
        let size = (width - 367.).max(260.).min((width - left - 12.).max(120.));
        let mut list = col().w_full();
        for (i, e) in entries.into_iter().enumerate() {
            let active = b.strip.choice == Some(i);
            list = list.child(
                row()
                    .key(format!("web-suggestion-{i}"))
                    .role("option")
                    .preserve_focus_on_press(true)
                    .w_full()
                    .px(8.)
                    .py(6.)
                    .gap(8.)
                    .center_y()
                    .radius(5.)
                    .fill(if active { c.soft } else { Color::TRANSPARENT })
                    .hover(c.soft)
                    .child(
                        icon(
                            if e.target.is_some() {
                                &g::PANELS_TOP_LEFT
                            } else {
                                &g::GLOBE
                            },
                            14.,
                        )
                        .color(c.secondary),
                    )
                    .child(
                        col()
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .child(label(&e.name, CAPTION, c.text))
                            .child(label(&e.url, META, c.secondary)),
                    )
                    .child(label(e.kind, META, c.secondary))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| choose(s, sid, tx, &e)),
            )
        }
        layer = layer.child(
            popup(c, size)
                .role("listbox")
                .key("web-suggestions")
                .absolute(left, 73. - offset)
                .child(scroller("web-suggestions-scroll").build::<Desktop>(
                    p,
                    col().w_full().max_h(360.).shrink().min_h(0.),
                    list,
                )),
        );
    }
    root = root.child(layer);
    root
}
pub(crate) fn handle_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panel.page != "panel/browser"
        || !s.dock.open
        || s.dock.launcher
        || s.dock.overview
        || s.searching
    {
        return false;
    }
    let Some(sid) = s.browser.dock else {
        return false;
    };
    key(s, ev, tx, sid)
}
pub(super) fn key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx, sid: SpaceId) -> bool {
    let count = if matches!(ev.key, Key::Up | Key::Down) {
        s.browser.suggestions(sid).len()
    } else {
        0
    };
    let Some(b) = s.browser.spaces.get_mut(&sid) else {
        return false;
    };
    if ev.mods.ctrl || ev.mods.cmd {
        let letter = match &ev.key {
            Key::Text(t) => t.to_lowercase(),
            Key::Command(c) => c.to_ascii_lowercase().to_string(),
            _ => String::new(),
        };
        match letter.as_str() {
            "l" => {
                tx.focus("web-address", false);
                b.address.anchor = 0;
                b.address.focus = b.address.text.len();
                b.strip.expanded = true;
                return true;
            }
            "t" => {
                b.new_tab(s.browser.host.as_deref_mut());
                tx.scroll_into_view(b.strip.active.key());
                tx.focus_when_shown("web-address", false);
                return true;
            }
            "r" if b.current().is_some() => {
                if ev.mods.shift
                    && let (Some(id), Some(h)) = (b.current(), s.browser.host.as_mut())
                {
                    h.reload_ignore_cache(id)
                } else {
                    s.browser.reload_in(sid)
                }
                return true;
            }
            _ => {}
        }
    }
    if ev.key == Key::Escape {
        if b.strip.menu {
            b.strip.menu = false;

            return true;
        }
        if b.strip.expanded || tx.focused() == Some("web-address") {
            b.strip.expanded = false;
            b.address = TextEdit::new(b.last_url.clone());
            b.strip.choice = None;
            tx.blur();
            return true;
        }
        if b.region.take().is_some() {
            return true;
        }
        if let (Some(id), Some(h)) = (b.current(), s.browser.host.as_mut()) {
            if h.tab(id).is_some_and(|tab| tab.inspecting) {
                h.toggle_inspect(id);
                b.pick = None;
                return true;
            }
            if b.query.take().is_some() {
                h.stop_find(id, true);
                return true;
            }
        }
        if b.devices || b.diagnostics {
            b.devices = false;
            b.diagnostics = false;
            return true;
        }
    }
    if tx.focused() == Some("web-address")
        && matches!(ev.key, Key::Up | Key::Down)
        && !b.address.is_composing()
    {
        if count == 0 {
            return false;
        }
        let i = if ev.key == Key::Down {
            b.strip.choice.map_or(0, |i| (i + 1) % count)
        } else {
            (b.strip.choice.unwrap_or(0) + count - 1) % count
        };
        b.strip.choice = Some(i);
        tx.scroll_into_view(format!("web-suggestion-{i}"));
        return true;
    }
    false
}
