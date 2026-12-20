//! SkillDetails and McpServerDetail share the same scoped provider chips.
use super::*;
const STRONG: TextStyle = settings_font(13., 600.).lh(19.);
const MONO: TextStyle = settings_font(12., 410.).lh(19.);

fn copy(m: &State, p: &Pal, k: &str, title: &str, value: String) -> El {
    let key = k.to_owned();
    let on = m.library.copied == k;
    let icon = if on {
        &g::CHECK
    } else if k == "json" {
        &g::BRACES
    } else {
        &g::COPY
    };
    icbutton(
        p,
        &format!("copy-{k}"),
        if on && k == "json" {
            m.title("已复制 JSON", "Copied JSON")
        } else if on {
            m.title("已复制", "Copied")
        } else {
            title
        },
        icon,
        move |s, tx| {
            tx.copy(value.clone());
            s.settings.library.copied = key.clone();
            s.settings.library.until = s.clock + 1.6;
            tx.wake_at(s.clock + 1.6)
        },
    )
    .size(27., 27.)
}
fn open_editor(s: &mut Desktop, k: &str, focus: bool, tx: &mut Tx) {
    let v = inventory(&s.settings).find(|v| id(v) == k).cloned();
    if let Some(v) = v {
        editor::open(s, Some(v), focus, tx)
    }
}
fn identity(s: &Desktop, p: &Pal, e: &Entry, v: &Value, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let is_skill = skill(m);
    let key = id(v).to_string();
    let add = key.clone();
    let edit = key.clone();
    let remove = key.clone();
    let t = name(v);
    let mut actions = row().center_y().gap(if is_skill { 4. } else { 7. });
    if !is_skill {
        let to = target(m).to_owned();
        actions = actions.child(
            styled_switch(
                p,
                "detail-toggle",
                &format!("{} · {t}", target_name(m, &to)),
                enabled(v, &to),
                SwitchStyle::Mcp,
                move |s, on| bindings(s, std::slice::from_ref(&key), std::slice::from_ref(&to), on),
            )
            .disabled(m.busy || target(m).is_empty()),
        )
    }
    actions = actions
        .child(
            btn(
                p,
                "tool-edit",
                m.title("编辑", "Edit"),
                Some(&g::PENCIL),
                false,
                move |s, tx| open_editor(s, &edit, false, tx),
            )
            .h(29.)
            .px(9.)
            .disabled(m.busy),
        )
        .child(if is_skill {
            copy(m, p, "name", m.title("复制名称", "Copy name"), t.into())
        } else {
            copy(
                m,
                p,
                "json",
                m.title("复制 JSON", "Copy JSON"),
                safety::snippet(v),
            )
        })
        .child(
            icbutton(
                p,
                "tool-delete",
                m.title("删除", "Delete"),
                &g::TRASH2,
                move |s, _| {
                    let v = inventory(&s.settings).find(|v| id(v) == remove).cloned();
                    if let Some(v) = v {
                        s.settings.draft = v;
                        s.settings.library.modal = "delete"
                    }
                },
            )
            .disabled(m.busy),
        );
    let source = origin_name(m, e.kind);
    let hint = if !e.origin.is_empty()
        && e.kind != "builtin"
        && e.origin.to_lowercase() != t.trim().to_lowercase()
    {
        format!("{source} · {}", e.origin)
    } else {
        source.into()
    };
    let title = label(
        t,
        settings_font(if is_skill { 18. } else { 17.5 }, 650.).lh(23.4),
        p.text,
    )
    .help(t.to_owned());
    let mut what = col().w_full().gap(5.);
    if is_skill {
        what = what.child(title).child(
            row()
                .w_full()
                .child(pill(&hint, p.faint).max_w((w - 256.).max(118.)).help(hint)),
        )
    } else {
        let origin = if e.origin.is_empty() {
            source
        } else {
            &e.origin
        };
        what = what.child(
            row()
                .gap(7.)
                .w_full()
                .center_y()
                .flex_wrap()
                .child(title)
                .child(workbench::transport(p, v))
                .child(label(origin, TINY, p.faint).help(origin.to_string())),
        )
    }
    let description = if desc(v).is_empty() {
        let hint = if is_skill {
            m.title(
                "缺少触发说明，Agent 更难自动发现此技能",
                "A missing description makes this skill harder for agents to discover.",
            )
        } else {
            m.title("暂未填写服务描述", "No description yet")
        };
        let mut missing = row().w_full().center_y().gap(6.);
        if is_skill {
            missing = missing
                .px(10.)
                .py(7.)
                .radius(7.)
                .fill(p.warning.alpha(0.075))
                .child(icon(&g::ALERT_TRIANGLE, 13.).color(p.warning))
        }
        missing
            .child(flex(muted(hint, p).color(if is_skill {
                p.warning
            } else {
                p.faint
            })))
            .child(
                ghost(
                    p,
                    "fill-description",
                    m.title("去补充", "Add"),
                    None,
                    move |s, tx| open_editor(s, &add, true, tx),
                )
                .h(22.)
                .px(3.)
                .disabled(m.busy),
            )
    } else if is_skill {
        muted(desc(v), p).font(settings_font(13., 400.).lh(22.1))
    } else {
        muted(desc(v), p).font(SMALL)
    };
    let mut bottom = col().w_full();
    if is_skill {
        bottom = bottom.child(description.mt(14.));
        let dir = str_at(&v["skill"], "resourceDir").to_owned();
        let path = if !e.path.is_empty() {
            e.path.clone()
        } else {
            dir.clone()
        };
        if !path.is_empty() {
            let mut line = row()
                .w_full()
                .mt(14.)
                .center_y()
                .pl(11.)
                .pr(6.)
                .py(5.)
                .gap(7.)
                .radius(8.)
                .fill(p.hover)
                .child(icon(&g::FOLDER, 13.).color(p.faint))
                .child(flex(label(&path, MONO, p.faint).help(path.clone())))
                .child(copy(
                    m,
                    p,
                    "path",
                    m.title("复制路径", "Copy path"),
                    path.clone(),
                ));
            if std::path::Path::new(&path).is_absolute() {
                line = line.child(icbutton(
                    p,
                    "folder",
                    m.title("打开目录", "Open folder"),
                    &g::FOLDER_OPEN,
                    move |s, tx| {
                        let dir = std::path::Path::new(&dir);
                        let res = if dir.is_absolute() && dir.is_dir() {
                            tx.open_path(dir)
                        } else {
                            tx.reveal_path(&path)
                        };
                        if let Err(err) = res {
                            s.settings.error = err.to_string()
                        }
                    },
                ))
            }
            bottom = bottom.child(line)
        }
        let mut seen = HashSet::new();
        let mut tags = row().w_full().gap(6.).flex_wrap().mt(12.);
        for tag in items(&v["tags"])
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if seen.insert(tag.to_lowercase()) {
                tags = tags.child(pill(tag, p.faint).h(20.).px(9.))
            }
        }
        if !seen.is_empty() {
            bottom = bottom.child(tags)
        }
    } else {
        what = what.child(description)
    }
    let identity = row()
        .w_full()
        .center_y()
        .gap(if is_skill { 14. } else { 11. })
        .child(workbench::mark(m, p, e, v, true))
        .child(flex(what));
    let title_row = if w < if is_skill { 374. } else { 431. } {
        col()
            .gap(9.)
            .items_start()
            .w_full()
            .child(identity)
            .child(actions)
    } else {
        row()
            .w_full()
            .gap(12.)
            .items_start()
            .child(flex(identity))
            .child(actions)
    };
    col()
        .w_full()
        .px(pad)
        .pt(if is_skill { 22. } else { 18. })
        .pb(if is_skill { 20. } else { 18. })
        .child(title_row)
        .child(bottom)
}
fn scope(s: &Desktop, p: &Pal, v: &Value, pad: f32) -> El {
    let m = &s.settings;
    let active = active(v);
    let ready = ready(m);
    let ids = ready.iter().map(|v| pid(v)).collect::<Vec<_>>();
    let known = providers(m)
        .iter()
        .map(pid)
        .chain(active.iter().copied())
        .collect::<HashSet<_>>();
    let mut head = row()
        .w_full()
        .center_y()
        .gap(8.)
        .min_h(26.)
        .flex_wrap()
        .child(label(m.title("启用范围", "Enabled for"), STRONG, p.text))
        .child(pill(
            &format!("{} / {}", active.len(), known.len()),
            if active.is_empty() { p.faint } else { p.info },
        ))
        .child(space());
    for on in [true, false] {
        let off = if on {
            !ids.iter().any(|v| !active.contains(v))
        } else {
            active.is_empty()
        };
        let targets = if on { &ids } else { &active }
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>();
        let k = id(v).to_owned();
        let txt = if on {
            m.title("全选就绪", "Enable all ready")
        } else {
            m.title("全关", "Disable all")
        };
        head = head.child(disabled(
            ghost(p, &format!("scope-{on}"), txt, None, move |s, _| {
                bindings(s, std::slice::from_ref(&k), &targets, on)
            })
            .h(26.)
            .px(6.),
            off || m.busy,
        ))
    }
    let mut body = col()
        .w_full()
        .px(pad)
        .py(if skill(m) { 20. } else { 16. })
        .gap(if skill(m) { 12. } else { 10. })
        .child(head);
    if ready.is_empty() {
        body = body.child(label(
            m.title("暂无已就绪的 Harness", "No ready Harnesses"),
            SUB,
            p.faint,
        ))
    } else {
        let mut chips = row().w_full().flex_wrap().gap(8.);
        for a in ready {
            let to = pid(a).to_owned();
            let key = id(v).to_owned();
            let enabled = enabled(v, &to);
            let id = to.clone();
            chips = chips.child(
                chip(s, p, a, &to, enabled, move |s, _| {
                    bindings(
                        s,
                        std::slice::from_ref(&key),
                        std::slice::from_ref(&id),
                        !enabled,
                    )
                })
                .disabled(m.busy),
            )
        }
        body = body.child(chips);
    }
    let hidden = active
        .iter()
        .filter(|k| !ids.contains(k))
        .map(|k| target_name(m, k))
        .collect::<Vec<_>>();
    if !hidden.is_empty() {
        body = body.child(
            muted(
                &format!(
                    "{} · {}",
                    m.title("已启用但未就绪", "Enabled but unavailable"),
                    hidden.join(", ")
                ),
                p,
            )
            .font(SUB),
        )
    }
    body
}
pub(super) fn chip(
    s: &Desktop,
    p: &Pal,
    a: &Value,
    to: &str,
    on: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let check = el()
        .size(14., 14.)
        .radius(5.)
        .border(1., if on { p.info } else { p.border })
        .fill(if on { p.info } else { p.layer1 })
        .center();
    let check = if on {
        check.child(icon(&g::CHECK, 10.).color(Color::WHITE))
    } else {
        check
    };
    row()
        .key(format!("pref-scope-chip-{to}"))
        .role("button")
        .label(name(a).to_string())
        .focusable(true)
        .center_y()
        .h(31.)
        .pl(8.)
        .pr(10.)
        .gap(7.)
        .radius(8.)
        .border(1., if on { p.info.alpha(0.35) } else { p.border })
        .fill(if on { p.info.alpha(0.08) } else { p.layer1 })
        .hover(p.hover)
        .child(avatar(s, p, to, 18., 14.))
        .child(label(name(a), SMALL, if on { p.text } else { p.muted }))
        .child(check)
        .on_press(f)
}
fn reader(s: &Desktop, p: &Pal, v: &Value, w: f32, pad: f32, height: f32) -> El {
    let m = &s.settings;
    let instructions = str_at(&v["skill"], "instructions");
    let source = m.library.source_view;
    let lines = if instructions.is_empty() {
        0
    } else {
        instructions.split('\n').count()
    };
    let length = instructions.encode_utf16().count();
    let mut tabs = row()
        .role("group")
        .label(m.title("正文视图", "Content view"))
        .padding(2.)
        .radius(7.)
        .fill(p.hover);
    for (mode, title) in [
        (false, m.title("预览", "Preview")),
        (true, m.title("源码", "Source")),
    ] {
        let selected = source == mode;
        let mut b = row()
            .key(format!("reader-{mode}"))
            .role("tab")
            .label(title)
            .focusable(true)
            .center()
            .w(if m.english() { 62. } else { 43. })
            .h(23.)
            .motion(Spring::NONE);
        if selected {
            b = b.child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(5.)
                    .fill(p.layer1)
                    .matched("skill-mode")
                    .matched_in_place()
                    .matched_motion(ease(0.16))
                    .inert(),
            )
        }
        tabs = tabs.child(
            b.child(label(title, SUB, if selected { p.text } else { p.faint }))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.settings.library.source_view = mode;
                    tx.animated()
                }),
        )
    }
    let stat = if m.english() {
        format!("{lines} lines · {length} chars")
    } else {
        format!("{lines} 行 · {length} 字符")
    };
    let header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .pl(14.)
        .pr(11.)
        .py(7.)
        .fill(p.hover)
        .child(icon(&g::FILE_TEXT, 13.).color(p.faint))
        .child(label("SKILL.md", settings_font(12., 600.).lh(17.), p.text))
        .child(pill(&stat, p.faint).shrink().min_w(0.))
        .child(space())
        .child(tabs)
        .child(
            copy(
                m,
                p,
                "content",
                m.title("复制全文", "Copy content"),
                instructions.into(),
            )
            .disabled(instructions.is_empty()),
        );
    let mut content = if instructions.is_empty() {
        label(m.title("暂无正文", "No instructions"), SUB, p.faint)
    } else if source {
        text(instructions.to_owned())
            .font(settings_font(12., 400.).lh(21.))
            .w_full()
            .wrap()
            .color(p.muted)
    } else {
        let style = opencode_ui::style::markdown_style(p, p.text, (w - 2. * pad - 44.).max(80.));
        rune_kit::Markdown::new(instructions.to_owned())
            .key(format!("read-{}", id(v)))
            .render(&style)
    };
    content = content.key(if source {
        "skill-source"
    } else {
        "skill-preview"
    });
    if !s.reduce_motion {
        content = content.sequence(Sequence::new(DETAIL_IN).release())
    }
    let scrollable = col().w_full().min_h(160.).px(20.).py(16.).child(content);
    let view = scroll(
        p,
        if source {
            "source-scroll"
        } else {
            "preview-scroll"
        },
        (height - 370.).max(180.),
        scrollable,
    );
    col().w_full().px(pad).pt(20.).pb(22.).child(
        card(p)
            .radius(11.)
            .grow(1.)
            .clip_soft(0.)
            .child(header)
            .child(rule(p))
            .child(view),
    )
}

fn runtime(m: &State, p: &Pal, v: &Value, w: f32, pad: f32) -> El {
    let conf = &v["mcp"];
    let is_http = http(v);
    let title = if is_http {
        m.title("服务地址", "Server address")
    } else {
        m.title("启动命令", "Launch command")
    };
    let command = safety::summary(conf);
    let mut body = col()
        .w_full()
        .px(pad)
        .py(16.)
        .gap(10.)
        .child(label(title, STRONG, p.text));
    if !command.is_empty() {
        body = body.child(
            row()
                .w_full()
                .pl(12.)
                .pr(8.)
                .py(8.)
                .gap(8.)
                .center_y()
                .radius(9.)
                .fill(p.hover)
                .border(1., p.border_muted)
                .child(flex(
                    muted(&command, p)
                        .font(MONO)
                        .color(p.text)
                        .help(command.clone()),
                ))
                .child(copy(
                    m,
                    p,
                    "command",
                    m.title("复制命令", "Copy command"),
                    command,
                )),
        )
    }
    let mut properties = Vec::new();
    if is_http {
        properties.push((
            m.title("Bearer 令牌环境变量", "Bearer token variable"),
            str_at(conf, "bearerTokenEnvVar").to_owned(),
        ));
        let fields = conf["envHeaders"]
            .as_object()
            .into_iter()
            .flat_map(|v| v.iter())
            .map(|(k, v)| format!("{k} = {}", v.as_str().unwrap_or_default()))
            .collect::<Vec<_>>();
        properties.push((
            m.title("来自环境变量的标头", "Headers from environment"),
            fields.join("\n"),
        ))
    } else {
        properties.push((
            m.title("参数", "Arguments"),
            safety::args(&conf["args"]).join("\n"),
        ));
        properties.push((
            m.title("工作目录", "Working directory"),
            str_at(conf, "cwd").to_owned(),
        ));
        properties.push((
            m.title("环境变量传递", "Environment passthrough"),
            items(&conf["envPassthrough"])
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ))
    }
    let mut grid = row().w_full().gap(8.).flex_wrap().items_stretch();
    let mut count = 0;
    for (title, value) in properties {
        if value.is_empty() {
            continue;
        }
        let width = if w < 375. {
            w - pad * 2.
        } else {
            (w - pad * 2. - 8.) * 0.5
        };
        grid = grid.child(
            col()
                .w(width)
                .gap(6.)
                .padding(11.)
                .radius(8.)
                .border(1., p.border_muted)
                .child(label(title, TINY, p.faint))
                .child(muted(&value, p).font(MONO).color(p.text)),
        );
        count += 1
    }
    if count > 0 {
        body = body.child(grid)
    }
    if let Some(env) = conf[if is_http { "headers" } else { "env" }]
        .as_object()
        .filter(|o| !o.is_empty())
    {
        let server = id(v).to_string();
        let shown = !server.is_empty() && m.library.revealed == server;
        let title = if is_http {
            m.title("请求头", "Headers")
        } else {
            m.title("环境变量", "Environment")
        };
        let toggle = if shown {
            m.title("隐藏值", "Hide values")
        } else {
            m.title("显示值", "Reveal values")
        };
        let mut group = col()
            .w_full()
            .padding(10.)
            .gap(4.)
            .radius(8.)
            .border(1., p.border_muted)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(label(title, TINY, p.faint))
                    .child(space())
                    .child(
                        icbutton(
                            p,
                            "reveal",
                            toggle,
                            if shown { &g::EYE_OFF } else { &g::EYE },
                            move |s, _| {
                                s.settings.library.revealed =
                                    if shown { String::new() } else { server.clone() }
                            },
                        )
                        .size(22., 22.),
                    ),
            );
        for (k, v) in env {
            let value = v.as_str().unwrap_or("");
            let display = if shown || value.is_empty() {
                value
            } else {
                safety::MASK
            };
            let mut b = row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(flex(muted(&format!("{k} = {display}"), p).font(MONO)));
            if !value.is_empty() {
                b = b.child(
                    copy(
                        m,
                        p,
                        &format!("secret-{k}"),
                        &format!("{} {k}", m.title("复制", "Copy")),
                        value.into(),
                    )
                    .size(22., 22.),
                )
            }
            group = group.child(b)
        }
        body = body.child(group)
    }
    body
}
pub(super) fn inspector(s: &Desktop, p: &Pal, e: &Entry, w: f32) -> El {
    let m = &s.settings;
    let v = &rows(m)[e.index];
    let key = id(v);
    let pad = if w < 385. {
        14.
    } else if skill(m) {
        26.
    } else {
        22.
    };
    let pane_key = format!("tool-inspect-scroll-{key}");
    let height = rune::memo::layout_with(&pane_key, |[_, _, _, h]| h).unwrap_or(500.);
    let mut content = col()
        .w_full()
        .min_w(0.)
        .min_h(height)
        .key(format!("tool-detail-{key}"))
        .child(identity(s, p, e, v, w, pad))
        .child(rule(p))
        .child(scope(s, p, v, pad))
        .child(rule(p));
    content = if skill(m) {
        content.child(reader(s, p, v, w, pad, height).grow(1.).min_h(260.))
    } else {
        content
            .child(runtime(m, p, v, w, pad))
            .child(rule(p))
            .child(diagnostics::mcp(m, p, v, pad))
    };
    if !s.reduce_motion {
        content = content.sequence(Sequence::new(DETAIL_IN).release())
    }
    scroll_remaining(p, &pane_key, content)
}
pub(super) fn drawer(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let g = groups(m);
    let Some(e) = selected(m, &g) else {
        return vec![];
    };
    let width = w.min(500.);
    let title = if skill(m) {
        m.title("技能详情", "Skill details")
    } else {
        m.title("MCP 服务详情", "MCP server details")
    };
    let mut pane = col()
        .key("tool-drawer")
        .w(width)
        .h(h - 30.)
        .absolute(w - width, 30.)
        .modal_tx(true, dismiss)
        .fill(p.layer1)
        .box_shadow(shadow(p, 0., 24., 0.15, 0.4))
        .child(
            row()
                .w_full()
                .center_y()
                .px(18.)
                .py(12.)
                .child(label(title, STRONG, p.text))
                .child(space())
                .child(icbutton(
                    p,
                    "drawer-close",
                    m.title("关闭", "Close"),
                    &g::X,
                    dismiss,
                )),
        )
        .child(rule(p))
        .child(inspector(s, p, e, width));
    if !s.reduce_motion {
        pane = pane.sequence(Sequence::new(DRAWER_IN).release())
    }
    vec![
        el().key("tool-fog")
            .pin(Some(0.), Some(30.), Some(0.), Some(0.))
            .fill(Color::BLACK.alpha(0.19))
            .on_press(dismiss),
        pane,
    ]
}
