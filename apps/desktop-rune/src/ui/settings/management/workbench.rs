use super::*;
type Groups<'a> = [(&'static str, Vec<&'a Entry>)];

fn empty(s: &Desktop, p: &Pal) -> El {
    let m = &s.settings;
    let any = !m.library.rows.is_empty();
    let t = if any {
        m.title(
            "没有匹配的能力，试试调整筛选条件或添加一个新的能力。",
            "No capabilities match. Adjust the filters or add a new one.",
        )
    } else if skill(m) {
        m.title("暂无技能", "No skills yet")
    } else {
        m.title("还没有 MCP 服务", "No MCP servers yet")
    };
    let mut body = card(p)
        .min_h(260.)
        .padding(28.)
        .gap(14.)
        .center()
        .border_dash(5., 4.)
        .child(
            el().size(48., 48.)
                .center()
                .radius(14.)
                .fill(p.hover)
                .child(icon(if skill(m) { &g::LAYERS3 } else { &g::SERVER }, 22.).color(p.faint)),
        )
        .child(label(t, NAV, p.faint));
    if !any {
        body = body.child(plugins::blue(
            p,
            "empty-create",
            if skill(m) {
                m.title("添加 Skill", "Add Skill")
            } else {
                m.title("添加 MCP", "Add MCP")
            },
            Some(&g::PLUS),
            editor::create,
        ))
    }
    body
}
fn move_focus(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx, key: &str) -> bool {
    if !matches!(ev.key, Key::Up | Key::Down) {
        return false;
    }
    let m = &s.settings;
    let g = groups(m);
    let visible = g
        .iter()
        .filter(|(k, _)| !m.library.collapsed.contains(k))
        .flat_map(|(_, v)| v.iter().map(|e| id(&rows(m)[e.index])))
        .collect::<Vec<_>>();
    let Some(i) = visible.iter().position(|&k| k == key) else {
        return false;
    };
    if let Some(next) = visible.get(if ev.key == Key::Up {
        i.wrapping_sub(1)
    } else {
        i + 1
    }) {
        let k = next.to_string();
        pick(s, &k, false, tx);
        tx.focus(format!("tool-{k}"), false);
        tx.scroll_into_view(format!("tool-{k}"))
    }
    true
}
pub(super) fn transport(p: &Pal, v: &Value) -> El {
    let c = if http(v) { p.success } else { p.info };
    row()
        .px(5.)
        .h(16.)
        .radius(4.)
        .fill(c.alpha(0.09))
        .center()
        .child(label(
            if http(v) { "HTTP" } else { "STDIO" },
            settings_font(10., 600.).lh(15.),
            c,
        ))
}
pub(super) fn mark(m: &State, p: &Pal, e: &Entry, v: &Value, detail: bool) -> El {
    let ic = if skill(m) {
        glyph(e.kind)
    } else if http(v) {
        &g::GLOBE
    } else {
        &g::TERMINAL
    };
    let c = if skill(m) {
        tint(p, e.kind)
    } else if http(v) {
        p.success
    } else {
        p.info
    };
    let size = if detail {
        40.
    } else if skill(m) {
        34.
    } else {
        32.
    };
    let mut mark = el()
        .size(size, size)
        .center()
        .radius(size * 0.255)
        .fill(c.alpha(0.09))
        .child(
            icon(
                ic,
                if detail {
                    18.
                } else if skill(m) {
                    15.
                } else {
                    14.
                },
            )
            .color(c),
        );
    let dot = if skill(m) {
        (!detail && enabled(v, target(m))).then_some(p.success)
    } else {
        health(m, p, v)
    };
    if let Some(c) = dot {
        mark = mark.child(
            el().size(9., 9.)
                .radius(5.)
                .fill(c)
                .border(1.5, p.layer1)
                .absolute(size - 7., size - 7.),
        )
    }
    mark
}
fn tag_small(t: &str, c: Color) -> El {
    row()
        .px(6.)
        .h(17.)
        .radius(6.)
        .center()
        .min_w(0.)
        .shrink()
        .fill(c.alpha(0.08))
        .child(label(t, META, c))
        .help(t.to_owned())
}
fn list_row(s: &Desktop, p: &Pal, e: &Entry, current: bool, narrow: bool, width: f32) -> El {
    let m = &s.settings;
    let v = &rows(m)[e.index];
    let t = name(v);
    let k = id(v).to_owned();
    let key = k.clone();
    let on = enabled(v, target(m));
    let n = active(v).len();
    let compact = !skill(m) || width < 390.;
    let mut line = row()
        .key(format!("tool-row-{k}"))
        .w_full()
        .center_y()
        .gap(if compact { 8. } else { 12. })
        .motion(Spring::NONE)
        .radius(10.)
        .pr(if compact { 9. } else { 14. });
    if current {
        line = line.child(
            el().key(format!("cap-bg-{k}"))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(10.)
                .fill(p.info.alpha(if p.dark { 0.14 } else { 0.075 }))
                .border(1., p.info.alpha(0.15))
                .child(
                    el().pin(Some(3.), Some(0.), None, Some(0.))
                        .justify_center()
                        .child(el().size(3., 24.).radius(3.).fill(p.info)),
                )
                .matched("cap-active-row")
                .matched_in_place()
                .matched_motion(ease(0.19))
                .inert(),
        )
    } else {
        line = line.hover(p.hover)
    }
    let mut copy = col().w_full().gap(3.);
    if skill(m) {
        let mut title = row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(label(t, settings_font(13.5, 560.).lh(18.2), p.text).help(t.to_owned()));
        if e.kind != "builtin"
            && !e.origin.is_empty()
            && e.origin.trim().to_lowercase() != t.trim().to_lowercase()
        {
            title = title.child(tag_small(&e.origin, p.faint).max_w((width * 0.22).max(52.)))
        }
        if desc(v).is_empty() {
            title = title.child(
                row()
                    .gap(3.)
                    .px(6.)
                    .h(17.)
                    .radius(6.)
                    .center()
                    .fill(p.warning.alpha(0.1))
                    .child(icon(&g::ALERT_TRIANGLE, 10.).color(p.warning))
                    .child(label(m.title("缺说明", "No description"), META, p.warning)),
            )
        }
        copy = copy.child(title);
        if !desc(v).is_empty() {
            copy = copy.child(
                label(desc(v), settings_font(12., 400.).lh(17.4), p.faint).help(desc(v).to_owned()),
            )
        }
    } else {
        let mut sub = row().center_y().gap(6.).child(transport(p, v));
        let d = result(m, v);
        if let Some(n) = d["toolCount"]
            .as_u64()
            .or_else(|| d["tools"].as_array().map(|v| v.len() as u64))
        {
            sub = sub.child(tag_small(
                &format!("{n} {}", m.title("工具", "tools")),
                p.faint,
            ))
        }
        copy = copy
            .child(label(t, settings_font(13., 600.).lh(17.), p.text).help(t.to_owned()))
            .child(sub)
    }
    let identity = row()
        .key(format!("tool-{k}"))
        .role("button")
        .focusable(true)
        .label(t.to_owned())
        .w(0.)
        .min_w(0.)
        .grow(1.)
        .center_y()
        .pl(if compact { 10. } else { 14. })
        .pr(4.)
        .py(if skill(m) { 11. } else { 9. })
        .gap(if compact { 9. } else { 12. })
        .child(mark(m, p, e, v, false))
        .child(flex(copy))
        .on_key(move |s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| move_focus(s, ev, tx, &key))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| pick(s, &k, narrow, tx));
    line = line.child(identity);
    if n > 0 {
        let ink = if skill(m) { p.success } else { p.faint };
        line = line.child(
            row()
                .gap(5.)
                .px(if compact { 6. } else { 8. })
                .h(19.)
                .radius(10.)
                .fill(ink.alpha(0.08))
                .center()
                .child(el().size(5., 5.).radius(3.).fill(p.success))
                .child(label(
                    &if m.english() {
                        n.to_string()
                    } else {
                        format!("{n} 个")
                    },
                    META,
                    ink,
                ))
                .help(m.title("已启用的 Harness 数", "Number of enabled Harnesses")),
        )
    }
    let key = id(v).to_string();
    let to = target(m).to_owned();
    line.child(
        styled_switch(
            p,
            &format!("binding-{key}"),
            &format!("{} · {t}", target_name(m, &to)),
            on,
            if skill(m) {
                SwitchStyle::Skill
            } else {
                SwitchStyle::Mcp
            },
            move |s, on| bindings(s, std::slice::from_ref(&key), std::slice::from_ref(&to), on),
        )
        .disabled(m.busy || target(m).is_empty()),
    )
}
fn group(
    s: &Desktop,
    p: &Pal,
    k: &'static str,
    entries: &[&Entry],
    current: &str,
    narrow: bool,
    width: f32,
) -> El {
    let m = &s.settings;
    let is_skill = skill(m);
    let open = !m.library.collapsed.contains(k);
    let all = m
        .library
        .rows
        .iter()
        .filter(|e| e.kind == k)
        .map(|e| &rows(m)[e.index])
        .collect::<Vec<_>>();
    let active = all.iter().filter(|v| enabled(v, target(m))).count();
    let ids = all.iter().map(|v| id(v).into()).collect::<Vec<_>>();
    let mut title = row()
        .key(format!("tool-group-{k}"))
        .role("button")
        .label(origin_name(m, k))
        .focusable(true)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(7.)
        .h(25.)
        .child(
            icon(&g::CHEVRON_RIGHT, 13.)
                .color(p.faint)
                .rotate(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.
                })
                .rotate_motion(ease(0.18)),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            let set = &mut s.settings.library.collapsed;
            if !set.remove(k) {
                set.insert(k);
            }
            tx.animated()
        });
    if is_skill {
        let c = tint(p, k);
        title = title.child(
            el().size(19., 19.)
                .radius(5.)
                .center()
                .fill(c.alpha(0.09))
                .child(icon(glyph(k), 12.).color(c)),
        )
    }
    let count = format!("{active} / {}", ids.len());
    title = title
        .child(label(
            origin_name(m, k),
            settings_font(12., 600.).lh(17.),
            p.muted,
        ))
        .child(if is_skill {
            pill(&count, p.faint)
        } else {
            label(&count, TINY, p.faint)
        });
    let mut top = row()
        .w_full()
        .gap(4.)
        .center_y()
        .h(41.)
        .pl(if is_skill { 14. } else { 10. })
        .pr(if is_skill { 16. } else { 12. })
        .fill(p.layer1)
        .sticky_top(0.)
        .child(title);
    for on in [true, false] {
        let ids = ids.clone();
        let off =
            m.busy || target(m).is_empty() || if on { ids.len() == active } else { active == 0 };
        let title = if on {
            m.title("全启", "Enable all")
        } else {
            m.title("全停", "Disable all")
        };
        let tip = match (is_skill, on) {
            (true, true) => m.title("启用该分组全部技能", "Enable the entire group"),
            (true, false) => m.title("停用该分组全部技能", "Disable the entire group"),
            (false, true) => m.title("启用该分组全部服务", "Enable the entire group"),
            (false, false) => m.title("停用该分组全部服务", "Disable the entire group"),
        };
        let to = target(m).to_owned();
        top = top.child(disabled(
            ghost(p, &format!("group-{k}-{on}"), title, None, move |s, _| {
                bindings(s, &ids, std::slice::from_ref(&to), on)
            })
            .h(22.)
            .help(tip)
            .px(7.),
            off,
        ))
    }
    let mut section = col()
        .w_full()
        .key(format!("group-{k}"))
        .child(top)
        .child(rule(p));
    if open {
        let mut items = col()
            .w_full()
            .key(format!("tools-{k}"))
            .px(if is_skill { 10. } else { 6. })
            .py(if is_skill { 10. } else { 5. })
            .gap(if is_skill { 4. } else { 0. });
        for e in entries {
            items = items.child(list_row(
                s,
                p,
                e,
                id(&rows(m)[e.index]) == current,
                narrow,
                width,
            ))
        }
        if !s.reduce_motion {
            items = items.sequence(Sequence::new(DETAIL_IN).release())
        }
        section = section.child(items)
    }
    section
}
pub(super) fn bench(s: &Desktop, p: &Pal, w: f32, g: &Groups) -> El {
    let m = &s.settings;
    let Some(e) = selected(m, g) else {
        return empty(s, p);
    };
    let narrow = w < 860.;
    let width = if narrow {
        w
    } else {
        (w - 16.) * if skill(m) { 0.51 } else { 0.46 }
    };
    let mut list = col().w_full().pb(14.);
    for (k, entries) in g {
        list = list.child(group(
            s,
            p,
            k,
            entries,
            id(&rows(m)[e.index]),
            narrow,
            width,
        ))
    }
    let box_left = card(p)
        .key("cap-list")
        .role("region")
        .label(if skill(m) {
            m.title("技能库", "Skill library")
        } else {
            m.title("MCP 服务列表", "MCP server list")
        })
        .w(width)
        .min_h(0.)
        .radius(14.)
        .border_layout()
        .clip_soft(0.)
        .child(scroll_remaining(p, "cap-list-scroll", list));
    let mut bench = row()
        .w_full()
        .gap(16.)
        .items_stretch()
        .child(spot(s, p, box_left, "list"));
    if !narrow {
        let pane_w = w - width - 16.;
        let pane = card(p)
            .key("cap-detail")
            .w(pane_w)
            .min_h(0.)
            .radius(14.)
            .border_layout()
            .clip_soft(0.)
            .child(details::inspector(s, p, e, pane_w - 2.));
        bench = bench.child(spot(s, p, pane, "detail"))
    }
    bench
}

fn hover(m: &mut State, k: &str, to: &str, inside: bool) {
    let point = &mut m.library.hover;
    if inside {
        *point = (k.into(), to.into())
    } else if point.0 == k && point.1 == to {
        *point = Default::default()
    }
}
fn cell(s: &Desktop, p: &Pal, v: &Value, a: &Value, w: f32) -> El {
    let m = &s.settings;
    let k = id(v).to_owned();
    let to = pid(a).to_owned();
    let on = enabled(v, &to);
    let hot = m.library.hover.1 == to;
    let mut check = el()
        .size(22., 22.)
        .radius(6.)
        .center()
        .fill(if on { p.info } else { p.layer1 })
        .border(1., if on { p.info } else { p.border });
    if on {
        check = check.child(icon(&g::CHECK, 13.).color(Color::WHITE))
    }
    let h = k.clone();
    let t = to.clone();
    let x = h.clone();
    let y = t.clone();
    row()
        .w(w)
        .h(42.)
        .key(format!("matrix-{k}-{to}"))
        .role("button")
        .label(format!("{} · {}", name(v), name(a)))
        .focusable(true)
        .center()
        .fill(p.info.alpha(if hot { 0.045 } else { 0. }))
        .hover(p.info.alpha(0.10))
        .motion(Spring::NONE)
        .child(check)
        .on_hover_change(move |s: &mut Desktop, on, _: &mut Tx| hover(&mut s.settings, &h, &t, on))
        .on_focus_change(move |s: &mut Desktop, on, _: &mut Tx| hover(&mut s.settings, &x, &y, on))
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            bindings(s, std::slice::from_ref(&k), std::slice::from_ref(&to), !on)
        })
        .disabled(m.busy)
}
pub(super) fn matrix(s: &Desktop, p: &Pal, w: f32, g: &Groups) -> El {
    let m = &s.settings;
    let ready = ready(m);
    if ready.is_empty() {
        return card(p).center().min_h(260.).child(label(
            m.title("暂无已就绪的 Harness", "No ready Harnesses"),
            NAV,
            p.faint,
        ));
    }
    let count = g.iter().map(|(_, entries)| entries.len()).sum::<usize>();
    let unit = if skill(m) {
        m.title("项技能", "skills")
    } else {
        m.title("个服务", "servers")
    };
    let fixed = if w <= 640. { 174. } else { 264. };
    let min_width = if skill(m) { 240. } else { 260. };
    let width = (w - 2.).max(min_width + 82. * ready.len() as f32);
    let col_w = (width - fixed) / ready.len() as f32;
    let narrow = w < 860.;
    let mut total = 0;
    let mut head = row()
        .w(width)
        .h(66.)
        .sticky_top(0.)
        .fill(p.layer1)
        .center_y()
        .child(
            row()
                .w(fixed)
                .h(66.)
                .px(16.)
                .center_y()
                .sticky_left(0.)
                .fill(p.layer1)
                .child(label(
                    &format!("{count} {unit}"),
                    settings_font(12.5, 600.).lh(18.),
                    p.muted,
                )),
        );
    for a in &ready {
        let k = pid(a);
        let n = inventory(m).filter(|v| enabled(v, k)).count();
        total += n;
        let mut buttons = row().gap(4.).center();
        for on in [true, false] {
            let key = k.to_owned();
            let title = if on {
                m.title("全开", "Enable all")
            } else {
                m.title("清空", "Clear")
            };
            let off = m.busy
                || if on {
                    n == m.library.rows.len()
                } else {
                    n == 0
                };
            buttons = buttons.child(disabled(
                icbutton(
                    p,
                    &format!("all-{k}-{on}"),
                    &format!("{title} · {}", name(a)),
                    if on { &g::PLUS } else { &g::MINUS },
                    move |s, _| {
                        let ids = inventory(&s.settings)
                            .map(|v| id(v).into())
                            .collect::<Vec<_>>();
                        bindings(s, &ids, std::slice::from_ref(&key), on)
                    },
                )
                .size(22., 20.),
                off,
            ))
        }
        head = head.child(
            col()
                .w(col_w)
                .h(66.)
                .center()
                .gap(2.)
                .fill(p.info.alpha(if m.library.hover.1 == k { 0.07 } else { 0. }))
                .help(name(a).to_owned())
                .child(
                    row()
                        .w_full()
                        .px(6.)
                        .center()
                        .gap(4.)
                        .child(avatar(s, p, k, 20., 16.))
                        .child(
                            label(name(a).trim_end_matches(" Harness"), TINY, p.muted).max_w(86.),
                        )
                        .child(pill(&n.to_string(), p.faint)),
                )
                .child(buttons),
        )
    }
    let mut table = col().w(width).child(head).child(rule(p));
    for (k, entries) in g {
        table = table.child(
            row().w(width).h(32.).center_y().fill(p.hover).child(
                row()
                    .w(fixed)
                    .h(32.)
                    .px(16.)
                    .gap(7.)
                    .center_y()
                    .sticky_left(0.)
                    .child(label(origin_name(m, k), SUB, p.muted))
                    .child(label(&entries.len().to_string(), TINY, p.faint)),
            ),
        );
        for e in entries {
            let v = &rows(m)[e.index];
            let key = id(v).to_owned();
            let lit = m.library.hover.0 == key;
            let mut line = row()
                .key(format!("matrix-{key}"))
                .w(width)
                .center_y()
                .h(42.)
                .fill(p.info.alpha(if lit { 0.045 } else { 0. }));
            let mut title = row()
                .key(format!("matrix-open-{key}"))
                .role("button")
                .focusable(true)
                .label(name(v).to_owned())
                .help(name(v).to_owned())
                .w(fixed)
                .h(42.)
                .px(if w <= 640. { 10. } else { 16. })
                .gap(7.)
                .center_y()
                .sticky_left(0.)
                .fill(p.layer1)
                .hover(p.hover)
                .on_press(move |s: &mut Desktop, tx: &mut Tx| pick(s, &key, narrow, tx));
            if !skill(m) {
                title = title.child(
                    el().size(6., 6.)
                        .radius(3.)
                        .fill(health(m, p, v).unwrap_or(p.faint.alpha(0.4))),
                )
            }
            title = title.child(label(
                name(v),
                settings_font(12.5, 500.).lh(18.),
                if lit { p.info } else { p.text },
            ));
            if !skill(m) {
                title = title.child(transport(p, v))
            }
            line = line.child(title);
            for a in &ready {
                line = line.child(cell(s, p, v, a, col_w))
            }
            table = table.child(line).child(rule(p))
        }
    }
    if count == 0 {
        let msg = if skill(m) {
            m.title("没有符合筛选条件的技能", "No matching skills")
        } else {
            m.title("没有符合筛选条件的 MCP 服务", "No matching MCP servers")
        };
        table = table.child(label(msg, NAV, p.faint).padding(28.))
    }
    let hint = if skill(m) {
        m.title(
            "点单元格切换 · 列头可批量管理",
            "Toggle in a cell · Manage a Harness from its column header",
        )
    } else {
        m.title(
            "点单元格切换 · 点服务名查看详情与诊断",
            "Toggle in a cell · Click a server to inspect & diagnose",
        )
    };
    let footer = row()
        .w_full()
        .center_y()
        .px(18.)
        .py(10.)
        .gap(12.)
        .flex_wrap()
        .child(label(
            &format!("{total} {}", m.title("处启用", "enabled connections")),
            SUB,
            p.text,
        ))
        .child(space())
        .child(label(hint, SUB, p.faint));
    card(p)
        .role("table")
        .label(if skill(m) {
            m.title("多 Harness 启用矩阵", "Harness enablement matrix")
        } else {
            m.title("MCP 多 Harness 启用矩阵", "MCP harness enablement matrix")
        })
        .radius(14.)
        .border_layout()
        .clip_soft(0.)
        .child(
            scroller("cap-matrix-scroll")
                .bar(opencode_ui::scroller::Bar::MenuScroll)
                .scroll_xy()
                .horizontal_track_offset(fixed)
                .build::<Desktop>(p, col().w_full().h(0.).min_h(0.).grow(1.), table),
        )
        .child(rule(p))
        .child(footer)
}
