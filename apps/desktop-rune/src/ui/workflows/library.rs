use super::inspector::heading;
use super::*;
// Paint the same key/string/literal ranges as the legacy definition editor. Use
// input-relative byte offsets so IME edits and selections remain in the same buffer.
pub(super) fn json_spans(p: &Pal, source: &str) -> Vec<rune::Span> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let start = i;
        let color = match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    let ch = bytes[i];
                    i += 1;
                    if ch == b'\\' {
                        i = (i + 1).min(bytes.len())
                    } else if ch == b'"' {
                        break;
                    }
                }
                let mut after = i;
                while bytes.get(after).is_some_and(u8::is_ascii_whitespace) {
                    after += 1;
                }
                if bytes.get(after) == Some(&b':') {
                    i = after + 1;
                    pair(p, 0x1d4ed8, 0x93c5fd)
                } else {
                    pair(p, 0x087a5c, 0x34d399)
                }
            }
            b'-' | b'0'..=b'9' => {
                i += 1;
                while matches!(
                    bytes.get(i),
                    Some(b'0'..=b'9' | b'.' | b'-' | b'+' | b'e' | b'E')
                ) {
                    i += 1
                }
                pair(p, 0xa65905, 0xfbbf24)
            }
            b'n' | b'f' | b't' => {
                let Some(token) = ["true", "false", "null"]
                    .into_iter()
                    .find(|v| bytes[i..].starts_with(v.as_bytes()))
                else {
                    i += 1;
                    continue;
                };
                i += token.len();
                pair(p, 0xa65905, 0xfbbf24)
            }
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(rune::Span::new(start, i).color(color));
    }
    out
}
fn export(s: &mut Desktop, tx: &mut Tx, name: &str, source: &str) {
    let title = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
    let text = source.to_owned();
    let opts = rune::FileDialogOptions {
        title: "导出 JSON".into(),
        directory: s.preferences_dir.clone(),
        file_name: Some(format!("{title}.json")),
        ..Default::default()
    }
    .filter("JSON", &["json"])
    .add_to_recent(false);
    tx.save_file(opts, move |s: &mut Desktop, path, _| match path {
        Ok(Some(path)) => {
            if let Err(e) = std::fs::write(path, &text) {
                s.workflows.error = e.to_string()
            } else {
                s.workflows.note = "已导出".into();
                s.workflows.note_until = s.clock + 2.
            }
        }
        Err(e) => s.workflows.error = e.to_string(),
        _ => (),
    })
}
fn import(s: &mut Desktop, tx: &mut Tx) {
    if s.workflows.locked() || s.workflows.busy {
        return;
    }
    let opts = rune::FileDialogOptions {
        title: "导入 JSON".into(),
        directory: s.preferences_dir.clone(),
        ..Default::default()
    }
    .filter("JSON", &["json"])
    .add_to_recent(false);
    tx.open_files(opts, |s: &mut Desktop, choice, _| match choice {
        Ok(Some(paths)) if !paths.is_empty() => match std::fs::read_to_string(&paths[0]) {
            Ok(source) => s.workflows.apply("import", &source),
            Err(e) => s.workflows.error = format!("导入失败 · {e}"),
        },
        Err(e) => s.workflows.error = e.to_string(),
        _ => (),
    })
}
fn template_action(s: &mut Desktop, tx: &mut Tx, id: &str, op: &str) {
    let m = &mut s.workflows;
    if m.busy {
        return;
    }
    let Some(t) = m.templates.iter().find(|t| t["id"] == id).cloned() else {
        return;
    };
    match op {
        "clone" => {
            m.switch("__new", true);
            m.change(|v| {
                let id = v["definition"]["id"].clone();
                v["definition"] = t["definition"].clone();
                v["definition"]["id"] = id;
                v["definition"]["name"] = json!(format!("{} 副本", st(&t, "name")));
                v["layout"] = t["layout"].clone()
            });
            let id = st(m.def(), "entry").to_owned();
            m.select(&id);
            m.canvas.fit()
        }
        "export" => export(
            s,
            tx,
            st(&t, "name"),
            &serde_json::to_string_pretty(&t["definition"]).unwrap_or_default(),
        ),
        "archive" => {
            m.archive = t;
            m.dialog = "archive"
        }
        _ => (),
    }
}
pub(super) fn view(s: &Desktop, p: &Pal) -> El {
    let m = &s.workflows;
    let query = m.get("library").trim().to_lowercase();
    let mut list = col().w_full().gap(3.).pb(10.);
    if (m.id == "__new" || m.drafts["__new"].is_object()) && query.is_empty() {
        list = list.child(
            chip(
                p,
                "draft",
                "未保存的草稿",
                Some(&g::FILE_TEXT),
                m.id == "__new",
                |s, _| s.workflows.switch("__new", false),
            )
            .w_full()
            .h(36.)
            .px(14.)
            .child(space())
            .children((m.id == "__new").then(|| icon(&g::CHECK, 13.).color(p.info))),
        )
    }
    let mut count = 0;
    for t in m
        .templates
        .iter()
        .filter(|v| st(v, "name").to_lowercase().contains(&query))
    {
        let id = id_of(t).to_owned();
        let on = m.id == id;
        let d = &t["definition"];
        count += 1;
        let mut actions = row()
            .pin(None, Some(7.), Some(12.), None)
            .padding(2.)
            .border(1., p.border_muted)
            .radius(7.)
            .fill(chrome(p))
            .group_opacity(0., 1.);
        for (op, title, g) in [
            ("clone", "复制副本", &g::COPY),
            ("export", "导出 JSON", &g::DOWNLOAD),
            ("archive", "从流程库移除", &g::TRASH_2),
        ] {
            let id = id.clone();
            actions = actions.child(
                tool(p, op, title, g, move |s, tx| {
                    template_action(s, tx, &id, op)
                })
                .size(24., 24.),
            )
        }
        let mut card = col()
            .key(format!("wf-template-{id}"))
            .w_full()
            .px(10.)
            .py(6.)
            .gap(4.)
            .role("button")
            .label(st(t, "name").to_owned())
            .focusable(true)
            .hover_group()
            .hover(p.hover)
            .child(canvas::thumbnail(t, p))
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .center_y()
                    .child(label(st(t, "name"), font(12.5, 550.), p.text).grow(1.))
                    .children(on.then(|| icon(&g::CHECK, 13.).color(p.info))),
            )
            .child(label(
                &format!(
                    "{} 节点 · {} 连线",
                    items(&d["nodes"]).len(),
                    items(&d["edges"]).len()
                ),
                font(11., 430.),
                sub(p),
            ))
            .on_press(move |s: &mut Desktop, _: &mut Tx| s.workflows.switch(&id, false))
            .child(actions);
        if on {
            card = card
                .fill(p.hover)
                .child(el().absolute(0., 0.).w(2.).h_full().fill(p.info))
        }
        list = list.child(card)
    }
    if count == 0 {
        list = list.child(
            muted_label(
                p,
                if !m.ready {
                    "正在加载流程…"
                } else if query.is_empty() {
                    "暂无已保存的流程"
                } else {
                    "没有匹配的流程"
                },
            )
            .padding(12.),
        )
    }
    let mut head = row()
        .w_full()
        .center_y()
        .gap(7.)
        .px(14.)
        .h(42.)
        .child(label("流程库", font(13., 580.), p.text));
    if !m.templates.is_empty() {
        head = head.child(
            label(&m.templates.len().to_string(), META, sub(p))
                .px(5.)
                .radius(5.)
                .fill(p.hover),
        )
    }
    col()
        .key("wf-library")
        .w(204.)
        .h_full()
        .fill(chrome(p))
        .border(1., p.border_muted)
        .child(head)
        .child(separator(p))
        .child(
            row()
                .mx(10.)
                .mt(10.)
                .mb(7.)
                .px(7.)
                .gap(6.)
                .h(31.)
                .radius(7.)
                .border(1., p.border_muted)
                .fill(p.hover)
                .center_y()
                .child(icon(&g::SEARCH, 13.).color(sub(p)))
                .child(standalone(m, p, "library", "搜索流程…", 22.))
                .children((!query.is_empty()).then(|| {
                    tool(p, "clear", "清空搜索", &g::X, |s, _| {
                        s.workflows.edits.remove("library");
                    })
                    .size(19., 19.)
                })),
        )
        .child(scroll(p, "workflow-library", list))
        .child(separator(p))
        .child(
            row()
                .w_full()
                .center_y()
                .h(48.)
                .px(8.)
                .gap(4.)
                .child(chip(
                    p,
                    "new",
                    "新建流程",
                    Some(&g::PLUS),
                    false,
                    |s, _| s.workflows.switch("__new", true),
                ))
                .child(space())
                .child(chip(p, "import", "导入", Some(&g::FILE_UP), false, import)),
        )
}
fn matches(m: &State) -> Vec<(String, String, Option<usize>)> {
    let query = m.get("find").to_lowercase();
    let d = m.def();
    let mut out = vec![];
    for v in items(&d["nodes"]) {
        let label = format!(
            "{}  ·  {}",
            st(v, "name"),
            v["role"].as_str().unwrap_or(kind_label(st(v, "kind")))
        );
        if query.is_empty() || v.to_string().to_lowercase().contains(&query) {
            out.push((id_of(v).into(), label, None))
        }
    }
    for (i, e) in items(&d["edges"]).iter().enumerate() {
        let src = e["from"][0].as_str().unwrap_or("");
        let dest = st(e, "to");
        let k = node(d, src)
            .and_then(|n| items(&n["exits"]).iter().find(|v| e["from"][1] == v["id"]))
            .map(|v| st(v, "name"))
            .unwrap_or("");
        let label = format!("{} · {} → {}", name(d, src), k, name(d, dest));
        if label.to_lowercase().contains(&query) {
            out.push((src.into(), label, Some(i)))
        }
    }
    out
}
fn locate(m: &mut State, id: &str, edge: Option<usize>) {
    m.dialog = "";
    m.select(id);
    if let Some(i) = edge {
        m.select_edge(i, false)
    }
    m.canvas.locate(id)
}
pub(super) fn first_match(m: &mut State) {
    if let Some((id, _, edge)) = matches(m).first() {
        locate(m, id, *edge)
    }
}
fn close(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.workflows;
    m.dialog = "";
    m.error.clear();
    m.menu.clear()
}
pub(super) fn dialog(s: &Desktop, p: &Pal, w: f32, h: f32) -> El {
    let m = &s.workflows;
    let k = m.dialog;
    let mut actions = row().w_full().gap(6.).center_y().child(space());
    let mut list = col().w_full().gap(8.).px(22.).pb(18.);
    let mut tall: f32 = 0.;
    let title = match k {
        "runs" => {
            for r in &m.summaries {
                let id = id_of(r).to_owned();
                let name = r["name"].as_str().unwrap_or("未命名流程");
                list = list.child(
                    action(p, &id.clone(), name, move |s, _| inspect(s, &id))
                        .h(44.)
                        .w_full()
                        .child(label(name, NAV, p.text))
                        .child(space())
                        .child(muted_label(
                            p,
                            &format!(
                                "{} · {}",
                                runs::status(st(r, "status")),
                                time(st(r, "createdAt"), "%Y-%m-%d %H:%M")
                            ),
                        ))
                        .child(icon(&g::CHEVRON_RIGHT, 13.).color(sub(p))),
                )
            }
            if m.summaries.is_empty() {
                list = list.child(muted_label(p, "暂无运行记录"))
            }
            tall = (180. + m.summaries.len() as f32 * 50.).min(550.);
            "运行记录"
        }
        "search" => {
            list = list.child(
                row()
                    .w_full()
                    .border(1., p.info)
                    .radius(10.)
                    .px(12.)
                    .gap(8.)
                    .center_y()
                    .h(40.)
                    .child(icon(&g::SEARCH, 15.).color(p.info))
                    .child(standalone(m, p, "find", "搜节点、角色或结果字段", 30.)),
            );
            let pairs = matches(m);
            if pairs.is_empty() {
                list = list.child(muted_label(p, "没有匹配项"))
            }
            for (idx, (id, title, edge)) in pairs.into_iter().enumerate() {
                list = list.child(
                    chip(
                        p,
                        &idx.to_string(),
                        &title,
                        Some(if edge.is_some() {
                            &g::LINK2
                        } else {
                            &g::WORKFLOW
                        }),
                        idx == 0,
                        move |s, _| locate(&mut s.workflows, &id, edge),
                    )
                    .h(36.)
                    .w_full(),
                )
            }
            tall = 445.;
            "查找画布节点"
        }
        "archive" => {
            list = list.child(inspector::help(
                p,
                &format!(
                    "「{}」会从列表中移除。历史运行和已引用的版本仍可打开。",
                    st(&m.archive, "name")
                ),
            ));
            actions = actions
                .child(chip(p, "cancel", "取消", None, false, close))
                .child(show(
                    !m.busy,
                    primary(p, "archive", "确认移除", None, |s, _| {
                        let m = &mut s.workflows;
                        m.busy = true;
                        m.send(
                            "archive",
                            json!({"id":m.archive["id"],"revision":m.archive["revision"]}),
                        )
                    })
                    .fill(p.danger),
                ));
            "从流程库移除"
        }
        "json" => {
            tall = h;
            list = list
                .child(inspector::help(
                    p,
                    "画布和 Agent 使用同一份结构。导入后先验证，再应用到草稿。",
                ))
                .child(
                    row()
                        .w_full()
                        .px(10.)
                        .py(8.)
                        .radius(7.)
                        .fill(p.text.alpha(0.035))
                        .border(1., p.border)
                        .child(standalone(
                            m,
                            p,
                            "json",
                            "工作流 JSON",
                            (h - 225.).max(110.),
                        )),
                );
            actions = actions
                .child(chip(p, "copy", "复制", Some(&g::COPY), false, |s, tx| {
                    tx.copy(s.workflows.get("json").to_string())
                }))
                .child(chip(
                    p,
                    "export",
                    "导出",
                    Some(&g::DOWNLOAD),
                    false,
                    |s, tx| {
                        let name = st(s.workflows.def(), "name").to_owned();
                        let body = s.workflows.get("json").to_owned();
                        export(s, tx, &name, &body)
                    },
                ));
            if !m.running() {
                actions = actions.child(show(
                    !m.busy && !m.locked(),
                    primary(p, "apply", "应用到画布", None, |s, _| {
                        let m = &mut s.workflows;
                        let text = m.get("json").to_owned();
                        m.apply("apply", &text)
                    }),
                ))
            }
            "流程定义"
        }
        "prompt" => {
            if let Some(i) = index(m.def(), &m.selected) {
                list = list.child(inspector::prompt(m, p, &m.def()["nodes"][i], i, true))
            }
            tall = 610.;
            "任务提示词"
        }
        "retry" | "recheck" => {
            let retry = k == "retry";
            list=list.child(inspector::help(p,if retry{"引擎会复用此节点的会话和工作区。确认上次执行的改动可以安全保留，再开始新一次尝试。"}else{"请确认实际工作区状态无误，再重新核对验收结果。"}));
            actions = actions
                .child(chip(p, "cancel", "取消", None, false, close))
                .child(primary(
                    p,
                    "confirm",
                    if retry {
                        "确认重试"
                    } else {
                        "重新核对"
                    },
                    None,
                    move |s, _| {
                        let m = &mut s.workflows;
                        m.dialog = "";
                        let id = m.confirm.clone();
                        m.control(
                            if retry {
                                "retry_node"
                            } else {
                                "recheck_workspace"
                            },
                            &id,
                        )
                    },
                ));
            if retry {
                "重试节点"
            } else {
                "重新核对工作区"
            }
        }
        "messages" => {
            for v in items(&m.run["messages"]) {
                let who = if v["recipient"] == "main" {
                    "主 Agent"
                } else {
                    "原子 Agent"
                };
                list = list.child(
                    col()
                        .w_full()
                        .padding(12.)
                        .gap(5.)
                        .radius(10.)
                        .border(1., p.border_muted)
                        .child(heading(
                            p,
                            &format!("引擎 → {who} · {}", time(st(v, "createdAt"), "%H:%M:%S")),
                        ))
                        .child(
                            text(st(v, "text").to_string())
                                .wrap_anywhere()
                                .font(NAV)
                                .w_full()
                                .color(p.text)
                                .selectable(true),
                        )
                        .child(muted_label(
                            p,
                            match st(v, "status") {
                                "delivered" => "已送达",
                                "queued" => "等待送达",
                                "delivering" => "发送中",
                                "resolved" => "已补交",
                                _ => "需要核对",
                            },
                        )),
                )
            }
            tall = 530.;
            "引擎推送的会话消息"
        }
        "workspace" => {
            list = list.child(runs::workspace(m, p, &m.run["workspace"], ""));
            tall = 535.;
            "工作区与验收"
        }
        _ => {
            list = list.child(runs::artifact(m, p));
            tall = 650.;
            "验收记录"
        }
    };
    let wide = matches!(k, "json" | "prompt" | "artifact");
    let width = (w - 40.).min(if wide { 860. } else { 552. });
    let height = tall.max(196_f32).min(h - 32.);
    let mut body = col()
        .key(k)
        .size(width, height)
        .radius(18.)
        .border(1., p.border)
        .fill(chrome(p))
        .box_shadow(shadow(p, 18., 46., 0.18, 0.47))
        .child(
            row()
                .px(22.)
                .w_full()
                .center_y()
                .h(56.)
                .child(label(title, font(16., 610.), p.text))
                .child(space())
                .child(tool(p, "close", "关闭", &g::X, close)),
        )
        .child(scroll(p, &format!("workflow-dialog-{k}"), list));
    if !m.error.is_empty() {
        body = body.child(
            text(m.error.clone())
                .wrap_anywhere()
                .font(SMALL)
                .w_full()
                .px(22.)
                .color(p.danger)
                .max_h(62.),
        )
    }
    if matches!(k, "archive" | "json" | "retry" | "recheck") {
        body = body.child(actions.px(22.).h(55.))
    }
    if k == "json" {
        body = body.pin(None, Some(12.), Some(12.), Some(12.)).h(height)
    }
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .child(scrim(close).fill(Color::srgb(0x0b1020).alpha(0.30)))
        .child(appear(s, body))
}
