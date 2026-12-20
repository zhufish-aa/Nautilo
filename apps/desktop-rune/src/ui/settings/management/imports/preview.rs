use super::*;
fn line(p: &Pal, k: &str, child: El, w: f32) -> El {
    col().w_full().child(rule(p)).child(
        row()
            .w_full()
            .py(12.)
            .gap(20.)
            .items_start()
            .child(label(k, NAV, p.muted).w(if w < 600. { 90. } else { 140. }))
            .child(flex(child)),
    )
}
fn mcp(m: &State, p: &Pal, v: &Value, w: f32) -> El {
    let safe = safety::masked(v, "");
    let mut b = col().w_full().mt(8.);
    if safe["transport"] == "http" {
        b = b.child(line(
            p,
            "URL",
            muted(str_at(&safe, "url"), p).font(NAV).color(p.text),
            w,
        ))
    } else {
        let args = items(&safe["args"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        b = b
            .child(line(
                p,
                m.title("命令", "Command"),
                muted(str_at(&safe, "command"), p).font(NAV).color(p.text),
                w,
            ))
            .child(line(
                p,
                m.title("参数", "Arguments"),
                muted(if args.is_empty() { "—" } else { &args }, p)
                    .font(NAV)
                    .color(p.text),
                w,
            ))
    }
    for (k, title) in [
        ("env", m.title("环境变量", "Environment")),
        ("headers", m.title("请求头", "Headers")),
    ] {
        if let Some(fields) = safe[k].as_object().filter(|v| !v.is_empty()) {
            let mut list = col().w_full().gap(10.);
            for (i, (k, v)) in fields.iter().enumerate() {
                if i > 0 {
                    list = list.child(rule(p))
                }
                list = list.child(
                    row()
                        .w_full()
                        .gap(16.)
                        .center_y()
                        .child(flex(label(k, SMALL, p.text)))
                        .child(label(v.as_str().unwrap_or_default(), SMALL, p.muted)),
                )
            }
            b = b.child(line(p, title, list, w))
        }
    }
    b
}
fn destination(m: &State, p: &Pal, w: f32, items: &[Value]) -> El {
    let imp = &m.library.import;
    let mut choices = row().w_full().gap(8.).flex_wrap();
    for v in providers(m) {
        let k = pid(v).to_owned();
        let on = imp.provider_ids.contains(&k);
        let mut b = row()
            .key(format!("import-destination-{k}"))
            .role("checkbox")
            .label(name(v).to_owned())
            .focusable(true)
            .px(10.)
            .gap(6.)
            .center_y()
            .h(34.)
            .radius(8.)
            .border(1., if on { p.info.alpha(0.4) } else { p.border })
            .fill(if on { p.info.alpha(0.09) } else { p.layer1 })
            .hover(p.hover);
        if on {
            b = b.child(icon(&g::CHECK, 12.).color(p.info))
        }
        choices = choices.child(
            b.child(label(name(v), NAV, if on { p.text } else { p.faint }))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    let ids = &mut s.settings.library.import.provider_ids;
                    if on {
                        ids.retain(|id| id != &k)
                    } else {
                        ids.push(k.clone())
                    }
                }),
        )
    }
    let need = need_provider(imp, items);
    let mut lhs = col()
        .w_full()
        .gap(8.)
        .child(label(
            m.title(
                "为这批能力启用的 Providers",
                "Providers to enable for this batch",
            ),
            REGULAR,
            p.text,
        ))
        .child(choices);
    lhs = lhs.child(if need {
        muted(
            m.title("请至少勾选一个 Provider", "Select at least one provider"),
            p,
        )
        .color(p.danger)
    } else {
        muted(
            m.title(
                "文件里自带 providers 的条目会保留它自己的选择",
                "Entries with providers in the file retain their selection.",
            ),
            p,
        )
    });
    let mut options = row()
        .w_full()
        .gap(3.)
        .padding(2.)
        .radius(7.)
        .border(1., p.border_muted);
    for (k, t) in [
        ("skip", m.title("跳过", "Skip")),
        ("overwrite", m.title("覆盖", "Overwrite")),
        ("rename", m.title("重命名", "Rename")),
    ] {
        let on = imp.conflict == k;
        options = options.child(
            row()
                .w(0.)
                .grow(1.)
                .h(34.)
                .radius(5.)
                .center()
                .key(format!("conflict-{k}"))
                .role("button")
                .label(t)
                .focusable(true)
                .fill(p.info.alpha(if on { 0.09 } else { 0. }))
                .border(1., p.info.alpha(if on { 0.38 } else { 0. }))
                .hover(p.hover)
                .child(label(t, NAV, if on { p.text } else { p.muted }))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.settings.library.import.conflict = k
                }),
        )
    }
    let rhs = col()
        .w_full()
        .gap(8.)
        .child(label(
            m.title("同名冲突时", "If names conflict"),
            REGULAR,
            p.text,
        ))
        .child(options);
    if w <= 600. {
        col().w_full().gap(16.).child(lhs).child(rhs)
    } else {
        row()
            .w_full()
            .gap(16.)
            .items_start()
            .child(flex(lhs))
            .child(flex(rhs))
    }
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32, candidates: &[Value]) -> El {
    let m = &s.settings;
    let imp = &m.library.import;
    let n = candidates.len();
    let mut b = col()
        .w_full()
        .px(20.)
        .py(16.)
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(label(
                    m.title("识别结果", "Recognition results"),
                    NAV,
                    p.muted,
                ))
                .child(label(&n.to_string(), NAV, p.faint))
                .child(space())
                .child(ghost(
                    p,
                    "toggle-all",
                    m.title("全选", "Select all"),
                    None,
                    move |s, _| {
                        let skipped = &mut s.settings.library.import.skipped;
                        if skipped.is_empty() {
                            skipped.extend(0..n)
                        } else {
                            skipped.clear()
                        }
                    },
                )),
        )
        .child(rule(p));
    let kind = if imp.mcp { "mcp" } else { "skill" };
    let existing = rows(m)
        .iter()
        .filter(|v| v["kind"] == kind)
        .map(|v| name(v).trim().to_lowercase())
        .collect::<HashSet<_>>();
    for (i, v) in candidates.iter().enumerate() {
        let open = imp.expanded.contains(&i);
        let checked = !imp.skipped.contains(&i);
        let exists =
            v["existingId"].is_string() || existing.contains(&name(v).trim().to_lowercase());
        let check = checkmark(p, checked)
            .key(format!("import-check-{i}"))
            .mt(3.)
            .role("checkbox")
            .label(name(v).to_owned())
            .focusable(true)
            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                let set = &mut s.settings.library.import.skipped;
                if !set.remove(&i) {
                    set.insert(i);
                }
            });
        let mut head = row()
            .w_full()
            .center_y()
            .gap(8.)
            .h(24.)
            .role("button")
            .focusable(true)
            .label(name(v).to_owned())
            .key(format!("import-row-{i}"))
            .child(
                icon(&g::CHEVRON_DOWN, 18.)
                    .color(p.muted)
                    .rotate(if open {
                        0.
                    } else {
                        -std::f32::consts::FRAC_PI_2
                    })
                    .rotate_motion(ease(0.16)),
            )
            .child(label(name(v), NAV, p.text))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                let set = &mut s.settings.library.import.expanded;
                if !set.remove(&i) {
                    set.insert(i);
                }
                tx.animated()
            });
        if imp.mcp {
            head = head.child(pill(str_at(&v["mcp"], "transport"), p.faint))
        }
        if exists {
            head = head.child(pill(m.title("同名冲突", "Name conflict"), p.warning))
        }
        let mut row_body = col().w_full().child(head);
        if open {
            row_body = row_body.child(if imp.mcp {
                mcp(m, p, &v["mcp"], w)
            } else {
                muted(desc(v), p).mt(8.)
            });
            for warning in items(&v["warnings"]).iter().filter_map(Value::as_str) {
                let warning = warning
                    .split('"')
                    .enumerate()
                    .map(|(i, t)| if i % 2 == 0 { t } else { "••••" })
                    .collect::<String>();
                row_body = row_body.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.)
                        .py(6.)
                        .child(icon(&g::ALERT_TRIANGLE, 16.).color(p.warning))
                        .child(flex(muted(&warning, p).color(p.warning))),
                )
            }
        }
        b = b
            .child(
                row()
                    .w_full()
                    .items_start()
                    .gap(9.)
                    .py(10.)
                    .px(4.)
                    .child(check)
                    .child(flex(row_body)),
            )
            .child(rule(p))
    }
    if candidates.is_empty() {
        b = b.child(
            label(
                m.title("还没有识别到内容", "No content recognized yet"),
                SMALL,
                p.faint,
            )
            .py(24.),
        )
    }
    b = b.child(destination(m, p, w, candidates).mt(12.));
    if imp.mcp {
        b = b.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .mt(10.)
                .child(icon(&g::SHIELD_CHECK, 16.).color(p.faint))
                .child(flex(muted(
                    m.title(
                        "仅导入配置，MCP 保持停用，不会自动启动服务器。",
                        "MCP configurations import disabled. No server is started.",
                    ),
                    p,
                ))),
        )
    }
    b.disabled(m.busy)
}
pub(super) fn report(m: &State, p: &Pal) -> El {
    let mut b = col().w_full().px(20.).py(16.);
    for v in items(&m.library.import.report) {
        let title = match str_at(v, "status") {
            "created" => m.title("已导入", "Imported"),
            "updated" => m.title("已更新", "Updated"),
            "skipped" => m.title("已跳过", "Skipped"),
            _ => m.title("失败，请检查配置", "Failed, check configuration"),
        };
        b = b
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(16.)
                    .py(16.)
                    .child(label(name(v), REGULAR, p.text))
                    .child(space())
                    .child(label(
                        title,
                        REGULAR,
                        if v["status"] == "failed" {
                            p.danger
                        } else {
                            p.muted
                        },
                    )),
            )
            .child(rule(p))
    }
    b
}
