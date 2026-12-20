//! NativeConnectionImportDialog, including partial success and retry.
use super::*;
pub(super) fn begin(s: &mut Desktop) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    m.account.modal = "import".into();
    m.account.expanded.clear();
    m.account.selection.clear();
    m.put("import-query", "");
    m.data["imports"] = Value::Null;
    request(s, "scan", json!({}))
}
pub(super) fn scanned(m: &mut State, value: Value) {
    m.account.selection = items(&value["candidates"])
        .iter()
        .filter(|v| v["hasCredential"] == true && !v["existingConnectionId"].is_string())
        .map(|v| str_at(v, "id").to_string())
        .collect();
    m.data["imports"] = value
}
fn submit(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy || m.account.selection.is_empty() {
        return;
    }
    let ids = items(&m.data["imports"]["candidates"])
        .iter()
        .filter(|v| {
            m.account.selection.contains(str_at(v, "id")) && !v["existingConnectionId"].is_string()
        })
        .map(|v| &v["id"])
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return;
    }
    let payload = json!({"scanId":m.data["imports"]["scanId"],"candidateIds":ids});
    m.account.draining = true;
    request(s, "import", payload)
}
pub(super) fn result(s: &mut Desktop, mut value: Value) {
    let m = &mut s.settings;
    m.account.draining = false;
    let mut saved = Vec::new();
    let mut failed = HashSet::new();
    for item in items(&value["result"]["items"]) {
        let key = str_at(item, "candidateId");
        if item["status"] == "failed" {
            failed.insert(key.to_string());
        } else if let Some(id) = item["connection"]["id"].as_str() {
            saved.push(id.to_string());
            if let Some(v) = m.data["imports"]["candidates"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .find(|v| v["id"] == key)
            {
                v["existingConnectionId"] = json!(id);
            }
        }
    }
    if value["rows"].is_array() {
        m.data["rows"] = value["rows"].take()
    }
    if let Some(id) = saved.first() {
        if !m.account.dirty {
            m.selected = id.clone();
            m.put("search", "");
            load_selection(m)
        }
        m.info = if m.english() {
            format!("{} connections imported", saved.len())
        } else {
            format!("已导入 {} 个连接", saved.len())
        };
    }
    if failed.is_empty() {
        m.account.modal.clear();
        m.data["imports"] = Value::Null;
        m.account.selection.clear()
    } else {
        m.account.modal = "import".into();
        m.error = if m.english() {
            format!("{} imports failed. You can retry.", failed.len())
        } else {
            format!("{} 个连接导入失败，可重试。", failed.len())
        };
        m.account.selection = failed
    }
    if !saved.is_empty() {
        let text = std::mem::take(&mut m.info);
        toasts::push(s, toasts::Tone::Success, text);
        details(s);
        s.refresh()
    }
}
fn expand(m: &mut State, id: &str) {
    if !m.account.expanded.remove(id) {
        m.account.expanded.insert(id.to_owned());
    }
}
fn entry(s: &Desktop, p: &Pal, v: &Value) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let id = str_at(v, "id").to_string();
    let sources = items(&v["sources"]);
    let provider = first(&v["sources"][0], &["harness", "providerId"]);
    let name = if sources.len() > 1 {
        format!("{} +{}", provider_name(provider), sources.len() - 1)
    } else {
        provider_name(provider).to_string()
    };
    let protocol = match str_at(v, "protocol") {
        "responses" => "Responses",
        "chat" => "Chat Completions",
        "anthropic" => "Anthropic",
        a => a,
    };
    let existing = v["existingConnectionId"].is_string();
    let checked = m.account.selection.contains(&id) && !existing;
    let ready = v["hasCredential"] == true;
    let (ic, color, note) = if existing {
        (&g::CHECK, p.faint, t("已存在", "Already added"))
    } else if ready {
        (&g::KEY_ROUND, p.success, t("密钥就绪", "Key found"))
    } else {
        (&g::KEY_ROUND, p.warning, t("缺少密钥", "Key missing"))
    };
    let picked = id.clone();
    let choice = row()
        .key(format!("import-choice-{id}"))
        .role("checkbox")
        .focusable(!existing && !m.busy)
        .disabled(existing || m.busy)
        .label(str_at(v, "name").to_owned())
        .w_full()
        .center_y()
        .gap(10.)
        .child(checkmark(p, checked))
        .child(avatar(s, p, provider, 32., 18.))
        .child(flex(
            col()
                .w_full()
                .gap(2.)
                .child(label(str_at(v, "name"), HEADING, p.text))
                .child(label(&format!("{name} · {protocol}"), SMALL, p.faint)),
        ))
        .child(
            row()
                .gap(5.)
                .center_y()
                .child(icon(ic, 13.).color(color))
                .child(label(note, SMALL, color)),
        )
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            if !s.settings.busy && !existing && !s.settings.account.selection.remove(&picked) {
                s.settings.account.selection.insert(picked.clone());
            }
        });
    let models = items(&v["models"]);
    let mut tags = row().w_full().flex_wrap().gap(5.);
    for model in models.iter().take(3) {
        tags = tags.child(tag(first(model, &["displayName", "id"]), p.muted))
    }
    if models.len() > 3 {
        tags = tags.child(tag(&format!("+{}", models.len() - 3), p.muted))
    }
    if models.is_empty() {
        tags = tags.child(tag(t("导入后添加模型", "Add models after import"), p.faint))
    }
    let expanded = m.account.expanded.contains(&id);
    let mut info = col()
        .w_full()
        .pl(24.)
        .gap(7.)
        .child(label(str_at(v, "baseUrl"), SMALL, p.muted).help(str_at(v, "baseUrl").to_owned()))
        .child(tags)
        .child(
            row()
                .key(format!("sources-{id}"))
                .center_y()
                .gap(5.)
                .child(label(t("配置来源", "Configuration source"), SUB, p.faint))
                .child(
                    icon(
                        if expanded {
                            &g::CHEVRON_UP
                        } else {
                            &g::CHEVRON_DOWN
                        },
                        12.,
                    )
                    .color(p.faint),
                )
                .on_press(move |s: &mut Desktop, _: &mut Tx| expand(&mut s.settings, &id)),
        );
    if expanded {
        for src in sources {
            info = info.child(muted(
                &format!(
                    "{} · {}",
                    provider_name(str_at(src, "harness")),
                    str_at(src, "path")
                ),
                p,
            ))
        }
    }
    col()
        .w_full()
        .px(14.)
        .pt(13.)
        .pb(11.)
        .gap(9.)
        .radius(12.)
        .border(
            1.,
            if checked {
                p.text.alpha(0.35)
            } else {
                p.border
            },
        )
        .fill(p.text.alpha(if checked { 0.025 } else { 0. }))
        .opacity(if existing { 0.72 } else { 1. })
        .child(choice)
        .child(info)
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let scan = &m.data["imports"];
    let query = m.value("import-query").to_lowercase();
    let all = items(&scan["candidates"]);
    let visible = all
        .iter()
        .filter(|v| {
            query.is_empty()
                || [str_at(v, "name"), str_at(v, "baseUrl")]
                    .into_iter()
                    .chain(items(&v["models"]).iter().map(|v| str_at(v, "id")))
                    .chain(
                        items(&v["sources"])
                            .iter()
                            .map(|v| provider_name(str_at(v, "harness"))),
                    )
                    .any(|v| v.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>();
    let selectable = visible
        .iter()
        .filter(|v| !v["existingConnectionId"].is_string())
        .map(|v| str_at(v, "id").to_string())
        .collect::<Vec<_>>();
    let all_on =
        !selectable.is_empty() && selectable.iter().all(|id| m.account.selection.contains(id));
    let toolbar = row()
        .w_full()
        .center_y()
        .gap(12.)
        .child(flex(field(
            m,
            p,
            "import-query",
            t("搜索名称、Harness 或模型", "Search name, harness or model"),
        )))
        .child(
            btn(
                p,
                "scan-again",
                t("重新扫描", "Scan again"),
                Some(if m.busy && !m.account.draining {
                    &g::LOADER_CIRCLE
                } else {
                    &g::REFRESH_CW
                }),
                false,
                |s, _| request(s, "scan", json!({})),
            )
            .disabled(m.busy),
        );
    let mut body = col().w_full().gap(12.).child(toolbar);
    if !m.error.is_empty() {
        body = body.child(
            row()
                .key("import-error")
                .role("alert")
                .w_full()
                .center_y()
                .gap(8.)
                .child(icon(&g::CIRCLE_ALERT, 16.).color(p.danger))
                .child(flex(
                    text(m.error.clone())
                        .font(NAV)
                        .w_full()
                        .wrap()
                        .color(p.danger),
                )),
        );
    }
    if m.busy && !m.account.draining {
        body = body.child(
            col()
                .key("import-loading")
                .role("status")
                .gap(9.)
                .h(148.)
                .w_full()
                .center()
                .child(button_icon(&g::LOADER_CIRCLE, 24., p.faint))
                .child(label(
                    t("正在读取本机配置…", "Reading native configurations…"),
                    NAV,
                    p.faint,
                )),
        );
    } else if !scan.is_null() {
        let all_button = row()
            .key("import-all")
            .focusable(true)
            .role("checkbox")
            .label(t("选择全部", "Select all"))
            .disabled(m.busy || selectable.is_empty())
            .center_y()
            .gap(9.)
            .child(checkmark(p, all_on))
            .child(label(t("选择全部", "Select all"), SMALL, p.text))
            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                if !s.settings.busy {
                    for id in &selectable {
                        if all_on {
                            s.settings.account.selection.remove(id);
                        } else {
                            s.settings.account.selection.insert(id.clone());
                        }
                    }
                }
            });
        body = body.child(
            row()
                .w_full()
                .px(3.)
                .center_y()
                .child(all_button)
                .child(space())
                .child(label(
                    &format!("{} {}", all.len(), t("个连接", "connections")),
                    SMALL,
                    p.muted,
                )),
        );
        if visible.is_empty() {
            let mut placeholder = col()
                .w_full()
                .h(154.)
                .center()
                .gap(9.)
                .child(icon(&g::FOLDER_INPUT, 25.).color(p.faint))
                .child(label(
                    if query.is_empty() {
                        t(
                            "未找到可导入的 API 配置",
                            "No native API configurations found",
                        )
                    } else {
                        t("没有匹配的连接", "No matching connections")
                    },
                    HEADING,
                    p.text,
                ));
            if query.is_empty() {
                placeholder = placeholder.child(label(
                    t(
                        "OAuth 账号请在「登录账号」中添加。",
                        "Add OAuth accounts in Login accounts.",
                    ),
                    SMALL,
                    p.faint,
                ))
            }
            body = body.child(placeholder)
        }
        for v in visible {
            body = body.child(entry(s, p, v))
        }
        let errors = items(&scan["sources"])
            .iter()
            .filter(|v| v["status"] == "error")
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            body = body.child(ghost(
                p,
                "error-paths",
                &format!(
                    "{} {}",
                    errors.len(),
                    t("个配置未能读取", "unreadable configurations")
                ),
                Some(&g::CIRCLE_ALERT),
                |s, _| expand(&mut s.settings, "errors"),
            ));
            if m.account.expanded.contains("errors") {
                for v in errors {
                    body = body.child(muted(
                        &format!(
                            "{} · {}",
                            provider_name(str_at(v, "harness")),
                            str_at(v, "path")
                        ),
                        p,
                    ))
                }
            }
        }
    }
    let n = m.account.selection.len();
    let title = if n == 0 {
        t("导入", "Import").to_owned()
    } else if m.english() {
        format!("Import {n}")
    } else {
        format!("导入 {n} 个连接")
    };
    let footer = row()
        .w_full()
        .gap(10.)
        .center_y()
        .child(label(
            &if m.english() {
                format!("{n} selected")
            } else {
                format!("已选择 {n} 个连接")
            },
            SMALL,
            p.faint,
        ))
        .child(space())
        .child(
            btn(
                p,
                "import-cancel",
                t("取消", "Cancel"),
                None,
                false,
                cancel_modal,
            )
            .disabled(m.account.draining),
        )
        .child(
            btn(
                p,
                "import-submit",
                &title,
                Some(if m.account.draining {
                    &g::LOADER_CIRCLE
                } else {
                    &g::FOLDER_INPUT
                }),
                true,
                submit,
            )
            .disabled(n == 0 || m.busy)
            .opacity(if n == 0 || m.busy { 0.45 } else { 1. }),
        );
    dialog(
        s,
        p,
        size,
        768.,
        "import",
        t("从 Harness 导入", "Import from a harness"),
        "",
        body,
        footer,
        cancel_modal,
    )
}
