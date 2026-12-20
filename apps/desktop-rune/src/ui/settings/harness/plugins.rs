//! Per-CLI inventory, scoped to the user's chosen login.
use super::*;
fn run(s: &mut Desktop, operation: Value) {
    let m = &mut s.settings;
    if m.busy || m.tab != "agent" || !m.harness.plugin_open {
        return;
    }
    let Some(v) = profile(m, &m.selected) else {
        return;
    };
    let mut payload = json!({"agentInstanceId":v["id"],"operation":operation});
    if !m.harness.account.is_empty() {
        if !login_accounts(m, &m.selected)
            .iter()
            .any(|r| r["id"] == m.harness.account)
        {
            return;
        }
        payload["connectionId"] = json!(m.harness.account);
    }
    m.harness.notice.clear();
    request(s, "harnessPlugins", payload)
}
fn refresh(s: &mut Desktop) {
    run(s, json!({"action":"list"}))
}
pub(super) fn install(s: &mut Desktop) {
    let value = s.settings.value("spec").trim();
    if !value.is_empty() && s.settings.data["inventory"]["installBySpec"] == true {
        let args = json!({"action":"install","spec":value});
        run(s, args)
    }
}
fn reset(m: &mut State) {
    m.harness.available = false;
    m.data["inventory"] = Value::Null;
    m.harness.notice.clear();
    m.error.clear();
    m.put("plugin-query", "");
    m.put("spec", "")
}
pub(super) fn loaded(m: &mut State, value: Value) {
    m.harness.notice = match str_at(&value, "application") {
        "restart-required" => m.title(
            "已保存，下次启动 Harness 时生效。",
            "Saved. Restart the harness to apply.",
        ),
        "overridden" => m.title(
            "已保存，当前配置中有优先级更高的设置。",
            "Saved. A higher-priority setting overrides this change.",
        ),
        _ => "",
    }
    .to_string();
    m.put("spec", "");
    m.data["inventory"] = value
}
pub(super) fn view(m: &State, p: &Pal) -> El {
    let t = |a, b| m.title(a, b);
    let open = m.harness.plugin_open;
    let trigger = row()
        .key("pref-harness-plugins")
        .role("button")
        .focusable(true)
        .label(t("原生插件", "Native plugins"))
        .w_full()
        .gap(10.)
        .center_y()
        .px(12.)
        .py(10.)
        .radius(10.)
        .border(1., p.border_muted)
        .hover_border(p.info.alpha(0.36))
        .child(
            el().size(28., 28.)
                .radius(7.)
                .fill(p.info.alpha(0.11))
                .center()
                .child(icon(&g::PUZZLE, 14.).color(p.info)),
        )
        .child(flex(
            col()
                .w_full()
                .gap(1.)
                .child(label(
                    t("原生插件", "Native plugins"),
                    settings_font(12.5, 600.).lh(18.),
                    p.text,
                ))
                .child(label(
                    t(
                        "管理该 CLI 原生扩展与插件清单",
                        "Manage native extensions and plugins for this CLI",
                    ),
                    CAP,
                    p.faint,
                )),
        ))
        .child(
            icon(&g::CHEVRON_DOWN, 15.)
                .color(p.faint)
                .rotate(if open { std::f32::consts::PI } else { 0. })
                .rotate_motion(ease(0.2)),
        )
        .on_press(|s: &mut Desktop, _: &mut Tx| {
            let m = &mut s.settings;
            if m.busy {
                return;
            }
            m.harness.plugin_open = !m.harness.plugin_open;
            reset(m);
            if m.harness.plugin_open {
                refresh(s)
            }
        });
    if !open {
        return trigger;
    }
    let mut body = card(p)
        .radius(10.)
        .padding(12.)
        .gap(10.)
        .fill(p.layer2.alpha(0.40));
    let accounts = login_accounts(m, &m.selected);
    if !accounts.is_empty() || !m.harness.account.is_empty() {
        let mut opts = options(&[("__default", t("CLI 默认配置", "Default CLI profile"))]);
        for v in accounts {
            opts.push((str_at(v, "id").to_owned(), str_at(v, "name").to_owned()))
        }
        let id = if m.harness.account.is_empty() {
            "__default"
        } else {
            m.harness.account.as_str()
        };
        let missing = !opts.iter().any(|v| v.0 == id);
        body = body.child(
            select(
                m,
                p,
                "plugin-login",
                id,
                t("请选择配置范围", "Choose a profile"),
                opts,
                |s, value| {
                    let m = &mut s.settings;
                    if m.busy {
                        return;
                    }
                    m.harness.account = if value == "__default" {
                        String::new()
                    } else {
                        value
                    };
                    reset(m);
                    refresh(s)
                },
            )
            .label(t("插件配置范围", "Plugin configuration scope")),
        );
        if missing {
            body = body.child(muted(
                t(
                    "原账号已不可用，请重新选择配置范围。",
                    "This account is unavailable. Choose a profile to continue.",
                ),
                p,
            ))
        }
    }
    let mut tabs = row()
        .role("tablist")
        .label(t("筛选插件", "Filter plugins"))
        .w_full()
        .center_y()
        .gap(4.);
    for (k, value, title) in [
        ("installed", false, t("已安装", "Installed")),
        ("available", true, t("可安装", "Available")),
    ] {
        let b = ghost(p, &format!("harness-{k}"), title, None, move |s, _| {
            s.settings.harness.available = value
        });
        tabs = tabs.child(if value == m.harness.available {
            b.fill(p.hover)
        } else {
            b
        })
    }
    body = body.child(tabs.child(space()).child(icbutton(
        p,
        "harness-inventory-refresh",
        t("刷新原生插件", "Refresh native plugins"),
        &g::REFRESH_CW,
        |s, _| refresh(s),
    )));
    let inventory = &m.data["inventory"];
    if !m.harness.notice.is_empty() {
        body = body.child(muted(&m.harness.notice, p))
    }
    if !inventory.is_object() && m.busy {
        body = body.child(muted(t("正在读取插件…", "Loading plugins…"), p))
    }
    if inventory.is_object() {
        body = body.child(field(m, p, "plugin-query", t("搜索插件", "Search plugins")));
        let query = m.value("plugin-query").trim().to_lowercase();
        let mut list = col().w_full();
        let mut n = 0;
        for item in items(&inventory["items"]) {
            if item["installed"] == m.harness.available
                || !["name", "source", "description"]
                    .iter()
                    .any(|k| str_at(item, k).to_lowercase().contains(&query))
            {
                continue;
            }
            let mut info = vec![str_at(item, "source"), str_at(item, "version")];
            if item["installed"] == true && item["enabled"] == false {
                info.push(t("已停用", "Disabled"))
            }
            let mut r = row().w_full().gap(8.).center_y().py(8.).child(flex(
                col()
                    .w_full()
                    .child(label(str_at(item, "name"), REGULAR, p.text))
                    .child(
                        label(
                            &info
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · "),
                            SMALL,
                            p.faint,
                        )
                        .help(str_at(item, "description").to_string()),
                    ),
            ));
            for op in items(&item["actions"]).iter().filter_map(Value::as_str) {
                let title = match op {
                    "install" => t("安装", "Install"),
                    "remove" => t("卸载", "Uninstall"),
                    "enable" => t("启用", "Enable"),
                    "disable" => t("停用", "Disable"),
                    _ => continue,
                };
                let args = json!({"id":item["id"],"action":op});
                r = r.child(ghost(
                    p,
                    &format!("harness-plugin-{n}-{op}"),
                    title,
                    None,
                    move |s, _| run(s, args.clone()),
                ))
            }
            if n > 0 {
                list = list.child(rule(p))
            }
            n += 1;
            list = list.child(r)
        }
        if n == 0 {
            body = body.child(muted(
                if !query.is_empty() {
                    t("未找到匹配的插件", "No matching plugins")
                } else if m.harness.available {
                    t("暂无可安装插件", "No available plugins")
                } else {
                    t("暂无已安装插件", "No installed plugins")
                },
                p,
            ))
        } else {
            body = body.child(scroll(p, "inventory", 288., list))
        }
        if inventory["installBySpec"] == true && m.harness.available {
            body = body.child(
                row()
                    .w_full()
                    .gap(8.)
                    .center_y()
                    .child(flex(field(
                        m,
                        p,
                        "spec",
                        t("插件包名或来源", "Plugin package or source"),
                    )))
                    .child(
                        btn(
                            p,
                            "harness-package",
                            t("安装", "Install"),
                            None,
                            false,
                            |s, _| install(s),
                        )
                        .opacity(
                            if m.value("spec").trim().is_empty() || m.busy {
                                0.5
                            } else {
                                1.
                            },
                        ),
                    ),
            )
        }
    }
    col().w_full().gap(10.).child(trigger).child(body)
}
