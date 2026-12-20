//! ModelConfigurationEditor. Field buffers follow their row through moves and removals.
use super::*;
#[derive(Default)]
pub(super) struct Editor {
    selected: usize,
    pub(super) pricing: bool,
    context: bool,
}
const BIG: TextStyle = settings_font(19., 600.).lh(27.);
const NAME: TextStyle = settings_font(14., 600.).lh(21.);
const VALUE: TextStyle = settings_font(12., 450.).lh(19.2);
fn key(i: usize, k: &str) -> String {
    format!("model-{i}-{k}")
}
fn value<'a>(m: &'a State, i: usize, k: &str) -> &'a str {
    m.value(&key(i, k))
}
fn choose(m: &mut State, i: usize) {
    m.account.catalog.selected = i;
    m.put("new-effort", "")
}
fn add(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    if !m.draft["models"].is_array() {
        m.draft["models"] = json!([])
    }
    let models = m.draft["models"].as_array_mut().unwrap();
    let i = models.len();
    models.push(json!({"id":"","displayName":"","enabled":true,"reasoningEfforts":["low","medium","high","xhigh","max"],"defaultReasoningEffort":"low"}));
    m.put(&key(i, "defaultReasoningEffort"), "low");
    m.put(&key(i, "reasoningEfforts"), DEFAULT_EFFORTS);
    m.put("catalog-query", "");
    choose(m, i);
    m.account.dirty = true
}
fn change_position(m: &mut State, i: usize, direction: i32) {
    let Some(models) = m.draft["models"].as_array_mut() else {
        return;
    };
    let n = models.len();
    if m.busy || i >= n {
        return;
    }
    let mut order = (0..n).collect::<Vec<_>>();
    let selected = if direction == 0 {
        models.remove(i);
        order.remove(i);
        0
    } else {
        let j = i.saturating_add_signed(direction as isize);
        if j >= n || i == j {
            return;
        }
        models.swap(i, j);
        order.swap(i, j);
        j
    };
    let mut edits = HashMap::new();
    m.fields.retain(|k, v| {
        if let Some((id, field)) = k.strip_prefix("model-").and_then(|s| s.split_once('-'))
            && let Ok(old) = id.parse::<usize>()
        {
            if let Some(new) = order.iter().position(|j| *j == old) {
                edits.insert(key(new, field), TextEdit::new(&v.text));
            }
            false
        } else {
            true
        }
    });
    m.fields.extend(edits);
    choose(m, selected);
    m.account.dirty = true;
}
fn get_models(s: &mut Desktop, _: &mut Tx) {
    let m = &s.settings;
    if m.busy || fetching(m) || m.account.dirty || saved(m).is_none() {
        return;
    }
    s.settings.error.clear();
    request_read(s, "manualModels")
}
fn name(m: &State, i: usize) -> &str {
    for k in ["displayName", "id"] {
        let v = value(m, i, k);
        if !v.is_empty() {
            return v;
        }
    }
    m.title("新模型", "New model")
}
fn list(m: &State, p: &Pal, selected: usize, compact: bool, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let rows = items(&m.draft["models"]);
    let reading = fetching(m);
    let busy = m.busy || reading || m.account.dirty || saved(m).is_none();
    let fetch = btn(
        p,
        "fetch-models",
        t("获取模型", "Fetch models"),
        Some(if reading {
            &g::LOADER_CIRCLE
        } else {
            &g::REFRESH_CW
        }),
        false,
        get_models,
    )
    .disabled(busy)
    .opacity(if busy { 0.46 } else { 1. })
    .h(34.)
    .px(8.);
    let plus = btn(
        p,
        "add-model",
        t("手动添加", "Add model"),
        Some(&g::PLUS),
        true,
        add,
    )
    .h(34.)
    .px(8.);
    let controls = if w >= 192. {
        row()
            .w_full()
            .max_w(360.)
            .gap(8.)
            .child(flex(fetch.w_full()))
            .child(flex(plus.w_full()))
    } else {
        col()
            .w_full()
            .gap(8.)
            .child(fetch.w_full())
            .child(plus.w_full())
    };
    let mut catalog = col().key("model-catalog").w_full().child(controls).child(
        field(
            m,
            p,
            "catalog-query",
            t("搜索模型名称或 ID", "Search model name or ID"),
        )
        .mt(18.)
        .h(40.),
    );
    let query = m.value("catalog-query").trim().to_lowercase();
    let mut choices = col().w_full().pt(14.);
    let mut matched = false;
    for (i, v) in rows.iter().enumerate() {
        let id = value(m, i, "id");
        let name = name(m, i);
        if !query.is_empty() && !format!("{name} {id}").to_lowercase().contains(&query) {
            continue;
        }
        matched = true;
        let select = col()
            .key(format!("pref-model-edit-{i}"))
            .min_w(0.)
            .w(0.)
            .grow(1.)
            .focusable(true)
            .role("button")
            .label(name.to_owned())
            .child(label(name, NAME, p.text).help(name.to_owned()))
            .child(
                label(
                    if id.is_empty() {
                        t("填写模型 ID", "Enter model ID")
                    } else {
                        id
                    },
                    VALUE,
                    p.muted,
                )
                .help(id.to_owned()),
            )
            .on_press(move |s: &mut Desktop, _: &mut Tx| choose(&mut s.settings, i));
        choices = choices.child(
            row()
                .key(format!("model-item-{i}"))
                .w_full()
                .center_y()
                .gap(12.)
                .padding(12.)
                .radius(if selected == i { 9. } else { 0. })
                .fill(p.text.alpha(if selected == i { 0.06 } else { 0. }))
                .hover(p.hover)
                .child(select)
                .child(switch(
                    p,
                    &format!("model-enabled-{i}"),
                    t("启用模型", "Enable model"),
                    live(v),
                    move |s, v| {
                        s.settings.draft["models"][i]["enabled"] = json!(v);
                        s.settings.account.dirty = true
                    },
                )),
        );
        choices = choices.child(
            el().key(format!("model-divider-{i}"))
                .w_full()
                .h(1.)
                .fill(p.border_muted.alpha(if selected == i { 0. } else { 1. })),
        );
    }
    if !matched {
        choices = choices.child(
            text(if rows.is_empty() {
                t(
                    "获取模型，或手动添加服务商提供的模型 ID。",
                    "Fetch models or add a model ID from your provider.",
                )
            } else {
                t("没有匹配的模型", "No matching models")
            })
            .w_full()
            .wrap()
            .font(VALUE)
            .color(p.faint)
            .px(12.)
            .py(26.),
        )
    }
    catalog = catalog.child(if compact {
        scroll(p, "models-catalog", 220., choices)
    } else {
        choices
    });
    let count = if m.english() {
        format!(
            "{} models · {} enabled",
            rows.len(),
            enabled_models(&m.draft)
        )
    } else {
        format!(
            "{} 个模型 · {} 个已启用",
            rows.len(),
            enabled_models(&m.draft)
        )
    };
    catalog
        .child(space())
        .child(label(&count, VALUE, p.muted).mt(if compact { 16. } else { 32. }))
}
fn values(m: &State, i: usize) -> Vec<String> {
    value(m, i, "reasoningEfforts")
        .split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}
fn adjust(m: &mut State, i: usize, list: Vec<String>) {
    let default = value(m, i, "defaultReasoningEffort");
    if !list.iter().any(|s| s == default) {
        m.put(
            &key(i, "defaultReasoningEffort"),
            list.first().map(String::as_str).unwrap_or_default(),
        )
    }
    m.put(&key(i, "reasoningEfforts"), &list.join(", "));
    m.account.dirty = true;
}
pub(super) fn add_effort(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    let i = m.account.catalog.selected;
    let mut tiers = values(m, i);
    for name in m
        .value("new-effort")
        .split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !tiers.iter().any(|v| v == name) {
            tiers.push(name.to_string())
        }
    }
    adjust(m, i, tiers);
    m.put("new-effort", "")
}
fn reasoning(m: &State, p: &Pal, v: &Value, i: usize, w: f32, dense: bool) -> El {
    let t = |a, b| m.title(a, b);
    let image = items(&v["inputModalities"]).iter().any(|v| *v == "image");
    let images = row()
        .w_full()
        .py(16.)
        .center_y()
        .child(label(t("支持图片输入", "Image input"), REGULAR, p.text))
        .child(space())
        .child(switch(
            p,
            "model-images",
            t("支持图片输入", "Image input"),
            image,
            move |s, b| {
                s.settings.draft["models"][i]["inputModalities"] = if b {
                    json!(["text", "image"])
                } else {
                    json!(["text"])
                };
                s.settings.account.dirty = true
            },
        ));
    let efforts = values(m, i);
    let mut panel = card(p)
        .radius(11.)
        .border(1., p.border)
        .mt(16.)
        .padding(20.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.)
                .child(label(t("推理强度", "Reasoning effort"), BIG, p.text))
                .child(space())
                .child(switch(
                    p,
                    "efforts",
                    t("启用推理强度", "Enable reasoning effort"),
                    !efforts.is_empty(),
                    move |s, on| {
                        adjust(
                            &mut s.settings,
                            i,
                            if on {
                                DEFAULT_EFFORTS.split(", ").map(ToOwned::to_owned).collect()
                            } else {
                                Vec::new()
                            },
                        )
                    },
                ))
                .child(label(t("启用", "Enable"), REGULAR, p.muted)),
        )
        .child(
            text(t(
                "关闭后不发送推理强度参数。",
                "When disabled, reasoning effort is omitted.",
            ))
            .font(REGULAR)
            .color(p.faint)
            .mt(6.)
            .w_full()
            .wrap(),
        );
    if !efforts.is_empty() {
        let mut tags = row().w_full().gap(10.).flex_wrap();
        for (j, name) in efforts.iter().enumerate() {
            tags = tags.child(
                row()
                    .gap(10.)
                    .radius(7.)
                    .px(12.)
                    .py(5.)
                    .center_y()
                    .fill(p.layer2)
                    .child(label(name, REGULAR, p.text))
                    .child(
                        icbutton(
                            p,
                            &format!("effort-remove-{j}"),
                            &format!("{} {name}", t("移除", "Remove")),
                            &g::X,
                            move |s, _| {
                                let mut v = values(&s.settings, i);
                                if j < v.len() {
                                    v.remove(j);
                                    adjust(&mut s.settings, i, v)
                                }
                            },
                        )
                        .size(18., 18.),
                    ),
            )
        }
        let input = col()
            .w_full()
            .padding(12.)
            .radius(9.)
            .border(1., p.border_muted)
            .gap(14.)
            .child(tags)
            .child(
                row()
                    .w_full()
                    .gap(12.)
                    .child(flex(
                        field(
                            m,
                            p,
                            "new-effort",
                            t("输入自定义档位", "Custom effort level"),
                        )
                        .h(38.),
                    ))
                    .child(
                        btn(
                            p,
                            "effort-add",
                            t("添加", "Add"),
                            Some(&g::PLUS),
                            false,
                            add_effort,
                        )
                        .h(38.)
                        .opacity(
                            if m.value("new-effort").trim().is_empty() {
                                0.45
                            } else {
                                1.
                            },
                        ),
                    ),
            );
        let setting = |name: &str, child: El| {
            if !dense && w >= 364. {
                row()
                    .mt(26.)
                    .w_full()
                    .gap(14.)
                    .child(col().w(110.).pt(8.).child(label(name, NAME, p.text)))
                    .child(flex(child))
            } else {
                col()
                    .w_full()
                    .mt(18.)
                    .gap(8.)
                    .child(label(name, NAME, p.text))
                    .child(child)
            }
        };
        let select = select(
            m,
            p,
            "model-default",
            value(m, i, "defaultReasoningEffort"),
            &efforts[0],
            efforts
                .iter()
                .map(|v| (v.to_owned(), v.to_owned()))
                .collect(),
            move |s, v| {
                s.settings.put(&key(i, "defaultReasoningEffort"), &v);
                s.settings.account.dirty = true
            },
        )
        .h(38.);
        panel = panel
            .child(setting(t("可选档位", "Options"), input))
            .child(setting(t("默认强度", "Default effort"), select))
    }
    let context = m.account.catalog.context;
    let mut body = col()
        .w_full()
        .child(images)
        .child(rule(p))
        .child(panel)
        .child(
            ghost(
                p,
                "model-context",
                t("上下文窗口", "Context window"),
                Some(if context {
                    &g::CHEVRON_DOWN
                } else {
                    &g::CHEVRON_RIGHT
                }),
                |s, _| s.settings.account.catalog.context = !s.settings.account.catalog.context,
            )
            .mt(22.),
        );
    if context {
        body = body.child(
            col().w_full().max_w(340.).mt(12.).child(
                field(
                    m,
                    p,
                    &key(i, "contextWindow"),
                    t("服务商默认", "Provider default"),
                )
                .h(38.),
            ),
        )
    }
    body
}

fn pricing(m: &State, p: &Pal, i: usize, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let on = match value(m, i, "priced") {
        "yes" => true,
        "no" => false,
        _ => PRICES.iter().any(|(k, _)| !value(m, i, k).is_empty()),
    };
    let mut area = col()
        .w_full()
        .child(
            row()
                .w_full()
                .center_y()
                .flex_wrap()
                .gap(12.)
                .child(label(t("模型价格", "Model pricing"), BIG, p.text))
                .child(tag(t("可选", "Optional"), p.muted))
                .child(switch(
                    p,
                    "pricing-enabled",
                    t("启用价格配置", "Enable pricing"),
                    on,
                    move |s, b| {
                        let m = &mut s.settings;
                        m.put(&key(i, "priced"), if b { "yes" } else { "no" });
                        if !b {
                            for (k, _) in PRICES {
                                m.put(&key(i, k), "")
                            }
                            m.account.dirty = true
                        }
                    },
                ))
                .child(space())
                .child(ghost(
                    p,
                    "pricing-usage",
                    t("用量与费用 ↗", "Usage & costs ↗"),
                    None,
                    |s, _| open(s, "usage"),
                )),
        )
        .child(
            row()
                .mt(14.)
                .child(tag(t("手动配置", "Manual rates"), p.muted)),
        );
    let grid = |a, b| {
        if w > 360. {
            row().w_full().gap(34.).child(flex(a)).child(flex(b))
        } else {
            col().w_full().gap(12.).child(a).child(b)
        }
    };
    let static_control = |title: &str, s: &str| {
        labeled(
            p,
            title,
            row()
                .w_full()
                .center_y()
                .px(14.)
                .h(38.)
                .radius(8.)
                .border(1., p.border)
                .child(label(s, VALUE, p.text)),
        )
    };
    area = area.child(
        grid(
            static_control(t("币种", "Currency"), "USD"),
            static_control(t("计价单位", "Unit"), t("每 1M tokens", "Per 1M tokens")),
        )
        .mt(18.),
    );
    let price = |idx: usize| {
        let (k, zh) = PRICES[idx];
        let input = field(m, p, &key(i, k), t("未设置", "Not set"))
            .h(38.)
            .child(label("USD", REGULAR, p.faint))
            .disabled(!on)
            .opacity(if on { 1. } else { 0.54 });
        labeled(
            p,
            t(
                zh,
                [
                    "Input price",
                    "Output price",
                    "Cache read price",
                    "Cache write price",
                ][idx],
            ),
            input,
        )
    };
    for idx in [0usize, 2] {
        area = area.child(grid(price(idx), price(idx + 1)).mt(24.))
    }
    area.child(
        row()
            .mt(26.)
            .w_full()
            .gap(12.)
            .center_y()
            .child(icon(&g::INFO, 18.).color(p.faint))
            .child(flex(
                text(t(
                    "未设置不代表免费，缺少价格时仅显示已知费用。",
                    "Unset prices are unknown. Only known costs are included.",
                ))
                .w_full()
                .wrap()
                .font(VALUE)
                .color(p.muted),
            )),
    )
    .child(
        text(t(
            "费用为本地估算，以供应商账单为准。",
            "Costs are local estimates. Refer to your provider’s bill.",
        ))
        .w_full()
        .wrap()
        .font(REGULAR)
        .color(p.faint)
        .mt(6.),
    )
}
fn detail(m: &State, p: &Pal, i: usize, w: f32, dense: bool) -> El {
    let t = |a, b| m.title(a, b);
    let records = items(&m.draft["models"]);
    let Some(v) = records.get(i) else {
        return col().w_full().px(12.).py(26.).child(
            text(t(
                "选择或添加一个模型，开始配置。",
                "Select or add a model to configure it.",
            ))
            .w_full()
            .wrap()
            .font(VALUE)
            .color(p.faint),
        );
    };
    let mut actions = row().center_y();
    let action_size = if dense { 26. } else { 30. };
    for (key, title, symbol, d, off) in [
        (
            "up",
            t("上移模型", "Move model up"),
            &g::ARROW_UP,
            -1,
            i == 0,
        ),
        (
            "down",
            t("下移模型", "Move model down"),
            &g::ARROW_DOWN,
            1,
            i + 1 >= records.len(),
        ),
        (
            "remove",
            t("移除模型", "Remove model"),
            &g::TRASH_2,
            0,
            false,
        ),
    ] {
        actions = actions.child(
            icbutton(
                p,
                &format!("model-{key}-{i}"),
                title,
                symbol,
                move |s, _| change_position(&mut s.settings, i, d),
            )
            .size(action_size, action_size)
            .opacity(if off { 0.35 } else { 1. })
            .disabled(off),
        )
    }
    let heading = row()
        .w_full()
        .center_y()
        .gap(14.)
        .flex_wrap()
        .mb(22.)
        .child(flex(
            text(name(m, i).to_owned())
                .w_full()
                .wrap()
                .font(BIG)
                .color(p.text),
        ))
        .child(tag(
            if live(v) {
                t("已启用", "Enabled")
            } else {
                t("已停用", "Disabled")
            },
            p.muted,
        ))
        .child(actions);
    let display = labeled(
        p,
        t("显示名称", "Display name"),
        field(m, p, &key(i, "displayName"), "").h(38.),
    );
    let id = labeled(
        p,
        t("上游模型 ID", "Upstream model ID"),
        field(m, p, &key(i, "id"), "").h(38.),
    );
    let (gap, arrow, ratio) = if dense {
        (10., 20., 2.)
    } else {
        (18., 30., 2.2)
    };
    let identity = if w >= 280. {
        row()
            .w_full()
            .gap(gap)
            .child(col().w((w - arrow - gap * 2.) / ratio).child(display))
            .child(
                row()
                    .w(arrow)
                    .pt(30.)
                    .center()
                    .child(icon(&g::ARROW_RIGHT, 22.).color(p.faint)),
            )
            .child(flex(id))
    } else {
        col().w_full().gap(10.).child(display).child(id)
    };
    let mut tabs = row()
        .w_full()
        .mt(22.)
        .role("tablist")
        .label(t("模型设置", "Model settings"));
    let priced = m.account.catalog.pricing;
    for (k, name, on) in [
        (
            "reasoning",
            t("能力与推理", "Capabilities & reasoning"),
            false,
        ),
        ("pricing", t("价格与缓存", "Pricing & cache"), true),
    ] {
        let active = priced == on;
        let mut tab = row()
            .key(format!("model-tab-{k}"))
            .h(35.)
            .focusable(true)
            .role("tab")
            .label(name.to_owned())
            .px(if w > 260. { 12. } else { 8. })
            .pb(12.)
            .child(label(
                name,
                settings_font(14., if active { 600. } else { 450. }).lh(21.),
                p.text,
            ));
        if active {
            tab = tab.child(
                el().pin(Some(0.), None, Some(0.), Some(0.))
                    .h(2.)
                    .fill(p.text),
            )
        }
        tabs = tabs.child(
            tab.on_press(move |s: &mut Desktop, _: &mut Tx| {
                s.settings.account.catalog.pricing = on
            })
            .on_key(|s: &mut Desktop, e: &KeyEvent, tx: &mut Tx| {
                if !matches!(e.key, Key::Right | Key::Left) {
                    return false;
                }
                let select = e.key == Key::Right;
                s.settings.account.catalog.pricing = select;
                tx.focus(
                    if select {
                        "model-tab-pricing"
                    } else {
                        "model-tab-reasoning"
                    },
                    false,
                );
                true
            }),
        )
    }
    col()
        .w_full()
        .key(format!("model-editor-{i}"))
        .role("region")
        .label(t("编辑模型", "Edit model"))
        .child(heading)
        .child(identity)
        .child(tabs)
        .child(rule(p))
        .child(
            if priced {
                pricing(m, p, i, w)
            } else {
                reasoning(m, p, v, i, w, dense)
            }
            .key(if priced {
                "model-pricing-content"
            } else {
                "model-reasoning-content"
            })
            .mt(22.),
        )
}
pub(super) fn editor(m: &State, p: &Pal, w: f32, pad: f32) -> El {
    let t = |a, b| m.title(a, b);
    let state = &m.account.catalog;
    let selected = state
        .selected
        .min(items(&m.draft["models"]).len().saturating_sub(1));
    let w = w - 2. * pad;
    let mut body = col().key("models-editor").w_full().px(pad).py(16.).gap(16.);
    if m.tab == "login" && fetching(m) {
        body = body.child(muted(
            t("正在自动获取账号模型…", "Discovering account models…"),
            p,
        ))
    } else if m.tab == "login" {
        body=body.child(muted(t("模型由登录账号自动获取。可刷新列表，或按需调整显示名称和价格。","Models are discovered from this account. Refresh or customize labels and pricing as needed."),p))
    } else if saved(m).is_none() || m.account.dirty {
        body = body.child(muted(
            t(
                "先保存连接，再获取模型；手动编辑随连接一起保存。",
                "Save the connection before fetching models. Manual edits are saved with it.",
            ),
            p,
        ))
    }
    // management.css overrides the outer grid using the connection-models
    // content box. The nested effort and identity fields follow global.css.
    let dense = rune::memo::window_size().map_or(w, |(width, _)| width) <= 1200.;
    let (left, inset, gap) = ((w * 0.28).max(190.), 18., 22.);
    let controls = if w > 820. {
        row()
            .w_full()
            .min_h(460.)
            .child(
                col()
                    .w(left - inset - 1.)
                    .child(list(m, p, selected, false, left - inset - 1.)),
            )
            .child(el().ml(inset).mr(gap).w(1.).fill(p.border))
            .child(flex(detail(
                m,
                p,
                selected,
                (w - left - gap).max(0.),
                dense,
            )))
    } else {
        col()
            .w_full()
            .child(list(m, p, selected, true, w))
            .child(rule(p).mt(18.).mb(22.))
            .child(detail(m, p, selected, w, dense))
    };
    body.child(controls.key("model-configuration"))
}
