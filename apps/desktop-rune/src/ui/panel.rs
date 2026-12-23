use super::*;

fn line(p: &Pal, name: &str, detail: &str) -> El {
    row()
        .w_full()
        .gap(12.)
        .px(10.)
        .py(8.)
        .center_y()
        .radius(8.)
        .child(label(name, NAV, p.text).help(name.to_owned()).grow(1.))
        .children(
            (!detail.is_empty()).then(|| label(detail, SMALL, p.faint).help(detail.to_owned())),
        )
}
fn item(
    p: &Pal,
    key: &str,
    name: &str,
    detail: &str,
    chosen: bool,
    action: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut b = line(p, name, detail)
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .hover(p.hover)
        .press(p.pressed)
        .on_press(action);
    if chosen {
        b = b
            .fill(p.info.alpha(0.08))
            .child(icon(&g::CHECK, 14.).color(p.info))
    }
    b
}
fn first<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|k| str_at(v, k))
        .find(|x| !x.is_empty())
        .unwrap_or_default()
}
fn note(value: &str, ink: Color) -> El {
    col()
        .px(10.)
        .w_full()
        .child(text(value.to_owned()).font(SMALL).color(ink).w_full())
}
pub(super) fn requests(mut list: El, s: &Desktop, p: &Pal) -> El {
    for a in items(&s.pending["approvals"]) {
        let id = str_at(a, "id");
        list = list
            .child(section(p, "审批请求"))
            .child(note(str_at(a, "summary"), p.text))
            .child(note(str_at(a, "operation"), p.muted));
        for (title, decision) in [("允许一次", "approved"), ("拒绝", "rejected")] {
            let value = json!({"action":"approval","id":id,"decision":decision});
            list = list.child(item(
                p,
                &format!("{id}-{decision}"),
                title,
                "",
                false,
                move |s, _| s.panel_action(value.clone()),
            ));
        }
    }
    for a in items(&s.pending["questions"]) {
        let id = str_at(a, "id");
        list = list.child(section(p, str_at(a, "title")));
        for context in [str_at(a, "detail"), str_at(&a["plan"], "content")] {
            if !context.is_empty() {
                list = list.child(note(context, p.text));
            }
        }
        for opt in items(&a["options"]) {
            let oid = str_at(opt, "id");
            let value = json!({"action":"respond","id":id,"optionId":oid});
            list = list.child(item(
                p,
                &format!("{id}-{oid}"),
                str_at(opt, "label"),
                str_at(opt, "description"),
                false,
                move |s, _| s.panel_action(value.clone()),
            ));
        }
        let mut answers = json!({});
        let mut ready = true;
        for q in items(&a["questions"]) {
            let qid = str_at(q, "id");
            let key = (id.to_owned(), qid.to_owned());
            let multi = q["multiSelect"] == true;
            list = list.child(note(str_at(q, "question"), p.text));
            let mut selected = s.panel.choices.get(&key).cloned().unwrap_or_default();
            for opt in items(&q["options"]) {
                let name = str_at(opt, "label").to_owned();
                let key = key.clone();
                let check = selected.contains(&name);
                list = list.child(item(
                    p,
                    &format!("{id}-{qid}-{}", opt["id"]),
                    str_at(opt, "label"),
                    str_at(opt, "description"),
                    check,
                    move |s, _| {
                        let choices = s.panel.choices.entry(key.clone()).or_default();
                        if !multi {
                            choices.clear();
                            s.panel.edits.remove(&key);
                        }
                        if let Some(i) = choices.iter().position(|x| x == &name) {
                            choices.remove(i);
                        } else {
                            choices.push(name.clone())
                        }
                    },
                ));
            }
            if items(&q["options"]).is_empty() || q["isOther"] == true {
                let secret = q["isSecret"] == true;
                let initial = str_at(q, "initialValue").to_owned();
                let mut empty = TextEdit::new(initial.clone());
                empty.set_secure(secret);
                let edit = s.panel.edits.get(&key).unwrap_or(&empty);
                let value = if q["preserveWhitespace"] == true {
                    edit.text.as_str()
                } else {
                    edit.text.trim()
                };
                if !value.is_empty() || q["allowEmpty"] == true {
                    if !multi {
                        selected.clear();
                    }
                    selected.push(value.to_owned())
                }
                let mut field = opencode_ui::style::field(edit, NAV)
                    .key(format!("input-{id}-{qid}"))
                    .label("回答")
                    .spellcheck(false)
                    .placeholder(str_at(q, "placeholder").to_owned(), p.faint)
                    .color(p.text)
                    .w_full()
                    .on_edit(move |s: &mut Desktop| {
                        if !multi {
                            s.panel.choices.remove(&key);
                        }
                        s.panel.edits.entry(key.clone()).or_insert_with(|| {
                            let mut t = TextEdit::new(initial.clone());
                            t.set_secure(secret);
                            t
                        })
                    });
                if secret {
                    field = field.secure();
                }
                if q["inputType"] != "multiline" {
                    field = field.single_line();
                }
                list = list.child(
                    col()
                        .w_full()
                        .padding(10.)
                        .radius(8.)
                        .border(1., p.border_muted)
                        .child(field),
                );
            }
            ready &= !selected.is_empty();
            answers[qid] = json!(selected);
        }
        if !items(&a["questions"]).is_empty() {
            let id = id.to_owned();
            list = if ready {
                list.child(item(
                    p,
                    &format!("reply-{id}"),
                    "提交回答",
                    "",
                    false,
                    move |s, _| {
                        s.panel_action(json!({"action":"respond","id":id,"answers":answers}))
                    },
                ))
            } else {
                list.child(note("请完成以上问题后提交", p.faint))
            };
        }
    }
    list
}
fn models(p: &Pal) -> El {
    button(
        p,
        "session-model",
        "选择账号、模型和推理强度",
        &g::BOX,
        true,
        |s, tx| {
            s.close_panel();
            models::open(s, tx)
        },
    )
}
pub(super) fn view(s: &Desktop, p: &Pal) -> El {
    let page = s.panel.page.as_str();
    if matches!(page, "projects" | "project" | "new") {
        return projects_view(s, p);
    }
    let data = &s.panel.data;
    let mut list = col()
        .key(format!("native-{page}"))
        .w_full()
        .max_w(760.)
        .padding(20.)
        .gap(4.);
    if !s.panel.error.is_empty() {
        list = list.child(note(&s.panel.error, p.warning))
    }
    if data.is_null() && s.panel.error.is_empty() {
        list = list.child(note("正在读取…", p.faint))
    }
    match page {
        "agents" => {
            let agents = items(&s.catalog["agents"]);
            list = list.child(section(p, "已配置的 Harness"));
            for a in agents {
                let id = str_at(a, "id").to_owned();
                if a["enabled"] != true {
                    list = list.child(line(p, str_at(a, "displayName"), "已停用"));
                    continue;
                }
                list = list.child(item(
                    p,
                    &format!("select-{id}"),
                    str_at(a, "displayName"),
                    if s.new_project.is_some() {
                        "选择"
                    } else {
                        "新建任务"
                    },
                    id == s.new_agent,
                    move |s, tx| {
                        if s.new_project.is_none() {
                            new_task(s, tx)
                        }
                        s.close_panel();
                        if s.new_agent != id {
                            s.draft.selection = Value::Null;
                            s.new_agent = id.clone()
                        }
                    },
                ));
            }
            list = list.child(section(p, "添加 Harness"));
            for a in items(data) {
                let id = str_at(a, "providerId").to_owned();
                if str_at(a, "defaultExecutable").is_empty()
                    || agents.iter().any(|v| v["id"] == format!("harness-{id}"))
                {
                    continue;
                }
                list = list.child(item(
                    p,
                    &format!("enable-{id}"),
                    first(a, &["name", "providerId"]),
                    str_at(a, "defaultExecutable"),
                    false,
                    move |s, _| s.panel_action(json!({"action":"addHarness","id":id})),
                ));
            }
        }
        "session" | "panel/inspector" => {
            list = requests(list, s, p);
            if !s.team() {
                list = list.child(section(p, "模型")).child(models(p));
            }
        }
        "accounts" => {
            if s.new_project.is_some() || s.current().is_some() {
                list = list.child(models(p));
            }
            if !items(data).is_empty() {
                list = list.child(note(
                    "更改会保存为新的连接版本。已绑定的会话保留原版本，可在模型选择器切换。",
                    p.faint,
                ))
            }
            for a in items(data) {
                list = list
                    .child(section(p, first(a, &["name", "id"])))
                    .child(line(
                        p,
                        first(a, &["harness", "protocol", "kind"]),
                        if a["enabled"] == true {
                            "已启用"
                        } else {
                            "已停用"
                        },
                    ));
                for m in items(&a["models"]) {
                    let enabled = m["enabled"] == true;
                    let input = json!({"action":"modelEnabled","id":a["id"],"revision":a["revision"],"model":m["id"],"enabled":!enabled});
                    let key = format!("toggle-{}-{}", a["id"], m["id"]);
                    list = list.child(item(
                        p,
                        &key,
                        first(m, &["displayName", "id"]),
                        if enabled {
                            "已启用 · 点击停用"
                        } else {
                            "已停用 · 点击启用"
                        },
                        enabled,
                        move |s, _| s.panel_action(input.clone()),
                    ));
                }
                if a["kind"] == "api" {
                    let key = ("model".to_owned(), str_at(a, "id").to_owned());
                    let empty = TextEdit::new("");
                    let edit = s.panel.edits.get(&key).unwrap_or(&empty);
                    let input = json!({"action":"addModel","id":a["id"],"revision":a["revision"],"model":edit.text.trim()});
                    let field = opencode_ui::style::field(edit, NAV)
                        .key(format!("name-{}", a["id"]))
                        .label("模型 ID")
                        .single_line()
                        .spellcheck(false)
                        .placeholder("输入模型 ID", p.faint)
                        .color(p.text)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .on_edit(move |s: &mut Desktop| {
                            s.panel
                                .edits
                                .entry(key.clone())
                                .or_insert_with(|| TextEdit::new(""))
                        });
                    list = list.child(
                        row()
                            .w_full()
                            .center_y()
                            .px(10.)
                            .gap(6.)
                            .radius(8.)
                            .border(1., p.border_muted)
                            .child(field)
                            .child(button(
                                p,
                                &format!("add-model-{}", a["id"]),
                                "添加模型",
                                &g::PLUS,
                                false,
                                move |s, _| s.panel_action(input.clone()),
                            )),
                    );
                }
            }
            if data == &json!([]) {
                list = list.child(note(
                    "暂无单独配置的连接。可以在模型选择器使用 Harness 默认配置。",
                    p.muted,
                ))
            }
        }
        "session-usage" => {
            for (title, key) in [
                ("累计用量", "totalTokens"),
                ("输入", "inputTokens"),
                ("输出", "outputTokens"),
                ("缓存读取", "cachedInputTokens"),
                ("缓存写入", "cacheCreationInputTokens"),
            ] {
                list = list.child(line(p, title, &usage::tokens(data[key].as_u64())));
            }
        }
        "settings" => {
            list = list.child(section(p, "外观"));
            for (key, name, dark) in [
                ("system", "跟随系统", None),
                ("light", "浅色", Some(false)),
                ("dark", "深色", Some(true)),
            ] {
                list = list.child(item(p, key, name, "", s.dark == dark, move |s, _| {
                    s.set_appearance(dark, s.reduce_motion)
                }));
            }
            list = list
                .child(item(
                    p,
                    "motion",
                    "减少动态效果",
                    "",
                    s.reduce_motion,
                    |s, _| s.set_appearance(s.dark, !s.reduce_motion),
                ))
                .child(section(p, "配置"))
                .child(link(p, "供应商与账号", &ic::SERVER, "accounts", true))
                .child(link(p, "Harness 管理", &g::BOX, "agents", true))
                .child(link(p, "用量与费用", &ic::WINDOW_ANALYTICS, "usage", true))
                .child(link(p, "团队管理", &ic::WORKSPACE, "teams", true))
                .child(link(p, "任务", &ic::TASK, "tasks", true))
                .child(link(p, "项目", &ic::FOLDER, "projects", true))
                .child(link(p, "技能与连接器", &g::PUZZLE, "skills", true))
                .child(link(p, "MCP 服务", &ic::MCP, "mcp", true))
                .child(link(p, "插件", &ic::EXTENSIONS, "plugins", true))
                .child(link(p, "远程连接", &ic::GLOBE, "remote", true));
        }

        "plugins" => {
            list = list.child(button(
                p,
                "plugin-install",
                "从本地目录安装插件",
                &g::PLUS,
                true,
                |_, tx| {
                    tx.open_folder(Default::default(), |s: &mut Desktop, answer, _: &mut Tx| {
                        match answer {
                            Ok(Some(path)) => {
                                s.panel_action(json!({"action":"pluginInstall","path":path}))
                            }
                            Err(e) => s.panel.error = e.to_string(),
                            _ => {}
                        }
                    })
                },
            ));
            for v in items(data) {
                let id = str_at(v, "id").to_owned();
                let enabled = v["enabled"] == true;
                let name = first(v, &["name", "id"]);
                list = list.child(item(
                    p,
                    &format!("plugin-{id}"),
                    name,
                    if enabled { "停用" } else { "启用" },
                    false,
                    move |s, _| {
                        s.panel_action(json!({"action":"pluginEnabled","enabled":!enabled,"id":id}))
                    },
                ));
            }
        }
        _ => {
            let rows = if data.is_array() {
                items(data)
            } else {
                [
                    "items",
                    "sessions",
                    "records",
                    "tools",
                    "capabilities",
                    "policies",
                    "runs",
                    "agents",
                    "terminals",
                    "artifacts",
                ]
                .iter()
                .map(|k| items(&data[*k]))
                .find(|rows| !rows.is_empty())
                .unwrap_or_default()
            };
            if rows.is_empty() && !data.is_null() {
                list = list.child(note(
                    if page == "remote" {
                        if data["enabled"] == true {
                            "已启用远程连接"
                        } else {
                            "未启用远程连接"
                        }
                    } else {
                        "暂无记录"
                    },
                    p.faint,
                ))
            }
            for v in rows {
                let id = first(v, &["sessionId", "id"]);
                if let Some(session) = sessions(&s.catalog).find(|r| r["id"] == id) {
                    if page == "assistant" {
                        list = list.child(session_row(s, p, session));
                        continue;
                    }
                }
                let name = first(
                    v,
                    &[
                        "title",
                        "name",
                        "displayName",
                        "description",
                        "summary",
                        "fileName",
                        "model",
                        "path",
                        "command",
                        "id",
                    ],
                );
                let status = first(v, &["status", "kind", "type", "providerId", "createdAt"]);
                if let Some(session) = sessions(&s.catalog).find(|r| r["id"] == id) {
                    let sid = str_at(session, "id").to_owned();
                    list = list.child(item(
                        p,
                        &format!("go-{}", v["id"]),
                        name,
                        status,
                        false,
                        move |s, _| s.select(sid.clone()),
                    ))
                } else {
                    list = list.child(line(p, name, status));
                }
            }
        }
    }
    scroller("native-panel").build::<Desktop>(
        p,
        col().w_full().grow(1.).shrink().min_h(0.),
        row().w_full().center().child(list),
    )
}
fn session_row(s: &Desktop, p: &Pal, session: &Value) -> El {
    let id = str_at(session, "id").to_owned();
    item(
        p,
        &format!("goto-{id}"),
        str_at(session, "title"),
        state(str_at(session, "status"), p).0,
        s.session == id,
        move |s, _| s.select(id.clone()),
    )
}

fn project_status_badge(status: &str, p: &Pal) -> El {
    let (text_label, tone) = state(status, p);
    let (bg, fg, border) = match text_label {
        "运行中" => (
            p.info.alpha(if p.dark { 0.18 } else { 0.10 }),
            p.info,
            p.info.alpha(if p.dark { 0.28 } else { 0.20 }),
        ),
        "待处理" => (
            p.warning.alpha(if p.dark { 0.18 } else { 0.11 }),
            p.warning,
            p.warning.alpha(if p.dark { 0.28 } else { 0.22 }),
        ),
        "失败" => (
            p.danger.alpha(if p.dark { 0.18 } else { 0.10 }),
            p.danger,
            p.danger.alpha(if p.dark { 0.28 } else { 0.20 }),
        ),
        "已完成" => (
            p.success.alpha(if p.dark { 0.15 } else { 0.09 }),
            p.success,
            p.success.alpha(if p.dark { 0.22 } else { 0.16 }),
        ),
        _ => (
            p.text.alpha(if p.dark { 0.06 } else { 0.045 }),
            p.muted,
            p.border_muted,
        ),
    };
    row()
        .h(21.)
        .px(8.)
        .gap(5.)
        .radius(999.)
        .center_y()
        .fill(bg)
        .border(1., border)
        .child(el().size(5., 5.).radius(2.5).fill(tone))
        .child(label(text_label, TextStyle::new(11., 550.).lh(14.), fg))
}

fn project_metric_card(p: &Pal, title: &str, value: String, accent: Color, active_dot: bool) -> El {
    col()
        .grow(1.)
        .min_w(0.)
        .px(16.)
        .py(13.)
        .gap(5.)
        .radius(12.)
        .fill(p.layer1)
        .border(1., p.border_muted)
        .child(
            row()
                .center_y()
                .gap(6.)
                .children(active_dot.then(|| el().size(6., 6.).radius(3.).fill(accent)))
                .child(label(title, TextStyle::new(11.5, 500.).lh(16.), p.muted)),
        )
        .child(label(
            &value,
            TextStyle::new(21., 650.).lh(26.),
            if active_dot { accent } else { p.text },
        ))
}

fn project_icon_btn(
    p: &Pal,
    key: String,
    tip: &str,
    glyph: &'static Icon,
    tint: Color,
    press: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    tactile(
        el().key(key)
            .role("button")
            .label(tip.to_owned())
            .help(tip.to_owned())
            .focusable(true)
            .size(30., 30.)
            .radius(8.)
            .center()
            .border(1., p.border_muted)
            .fill(p.text.alpha(if p.dark { 0.03 } else { 0.02 }))
            .hover(p.hover)
            .press(p.pressed)
            .child(icon(glyph, 14.).color(tint)),
    )
    .on_press(press)
}

fn projects_view(s: &Desktop, p: &Pal) -> El {
    let projects = items(&s.catalog["projects"]);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default();
    let query_key = ("projects".to_owned(), "query".to_owned());
    let empty_edit = TextEdit::new("");
    let edit = s.panel.edits.get(&query_key).unwrap_or(&empty_edit);
    let q = edit.text.trim().to_ascii_lowercase();

    let total_projects = projects.len();
    let mut total_sessions = 0usize;
    let mut active_sessions = 0usize;
    for proj in projects {
        for sess in items(&proj["sessions"]) {
            total_sessions += 1;
            if matches!(
                str_at(sess, "status"),
                "running" | "waiting_approval" | "waiting_input"
            ) {
                active_sessions += 1;
            }
        }
    }

    let primary_bg = if p.dark {
        Color::srgb(0xf4f4f5)
    } else {
        Color::srgb(0x18181b)
    };
    let primary_fg = if p.dark {
        Color::srgb(0x09090b)
    } else {
        Color::WHITE
    };

    let add_btn = tactile(
        row()
            .key("add-folder")
            .role("button")
            .label("添加项目")
            .focusable(true)
            .h(36.)
            .px(15.)
            .gap(7.)
            .radius(10.)
            .center_y()
            .fill(primary_bg)
            .hover(primary_bg.alpha(0.88))
            .box_shadow(shadow(p, 4., 12., 0.10, 0.28))
            .child(icon(&g::PLUS, 15.).color(primary_fg))
            .child(label("添加项目", TextStyle::new(13., 600.).lh(18.), primary_fg)),
    )
    .on_press(add_project::open);

    let header = row()
        .w_full()
        .center_y()
        .gap(16.)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(label("项目工作区", TextStyle::new(22., 650.).lh(28.), p.text))
                .child(label(
                    "集中管理本地代码仓库，快速打开目录、终端或按项目发起新任务",
                    TextStyle::new(12.5, 450.).lh(18.),
                    p.muted,
                )),
        )
        .child(add_btn);

    let metrics = row()
        .w_full()
        .gap(12.)
        .child(project_metric_card(
            p,
            "已接入项目",
            total_projects.to_string(),
            p.info,
            false,
        ))
        .child(project_metric_card(
            p,
            "累计会话",
            total_sessions.to_string(),
            p.text,
            false,
        ))
        .child(project_metric_card(
            p,
            "活跃 / 待处理",
            active_sessions.to_string(),
            if active_sessions > 0 { p.info } else { p.muted },
            active_sessions > 0,
        ));

    let qk = query_key.clone();
    let search_bar = row()
        .w_full()
        .h(38.)
        .px(12.)
        .gap(9.)
        .center_y()
        .radius(11.)
        .fill(p.layer1)
        .border(1., if edit.focused { p.info } else { p.border_muted })
        .child(icon(&g::SEARCH, 14.).color(p.faint))
        .child(
            opencode_ui::style::field(edit, TextStyle::new(13., 450.).lh(18.))
                .key("projects-search")
                .label("搜索项目或会话")
                .single_line()
                .spellcheck(false)
                .placeholder("搜索项目名称、本地路径或会话标题…", p.faint)
                .color(p.text)
                .selection_style(p.field_selection)
                .grow(1.)
                .min_w(0.)
                .on_edit(move |s: &mut Desktop| {
                    s.panel
                        .edits
                        .entry(qk.clone())
                        .or_insert_with(|| TextEdit::new(""))
                }),
        )
        .children((!edit.text.is_empty()).then(|| {
            let clear_k = query_key.clone();
            el().key("projects-search-clear")
                .role("button")
                .label("清空搜索")
                .focusable(true)
                .size(22., 22.)
                .radius(6.)
                .center()
                .hover(p.hover)
                .child(icon(&g::X, 12.).color(p.faint))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    s.panel.edits.remove(&clear_k);
                })
        }));

    let mut content = col()
        .key("native-projects")
        .w_full()
        .max_w(1000.)
        .px(28.)
        .py(24.)
        .gap(18.)
        .child(header)
        .child(metrics)
        .child(search_bar);

    if !s.panel.error.is_empty() {
        content = content.child(
            row()
                .w_full()
                .px(14.)
                .py(10.)
                .gap(8.)
                .radius(10.)
                .fill(p.danger.alpha(if p.dark { 0.14 } else { 0.08 }))
                .border(1., p.danger.alpha(0.24))
                .child(label(&s.panel.error, SMALL, p.danger)),
        );
    }

    let first_editor = session_timeline::preview::detected_editors().first();
    let mut shown_cards = 0usize;

    for group in projects {
        let id = str_at(group, "id").to_owned();
        let name = str_at(group, "name");
        let root_path = str_at(group, "rootPath");
        let all_sessions = items(&group["sessions"]);

        let proj_matches = q.is_empty()
            || name.to_ascii_lowercase().contains(&q)
            || root_path.to_ascii_lowercase().contains(&q);
        let filtered_sessions: Vec<&Value> = if q.is_empty() || proj_matches {
            all_sessions.iter().collect()
        } else {
            all_sessions
                .iter()
                .filter(|sess| str_at(sess, "title").to_ascii_lowercase().contains(&q))
                .collect()
        };
        if !q.is_empty() && !proj_matches && filtered_sessions.is_empty() {
            continue;
        }
        shown_cards += 1;

        let live_count = all_sessions
            .iter()
            .filter(|sess| {
                matches!(
                    str_at(sess, "status"),
                    "running" | "waiting_approval" | "waiting_input"
                )
            })
            .count();

        let exp_key = format!("exp:{id}");
        let rm_key = format!("rm:{id}");
        let expanded = !q.is_empty() || s.panel.selected.contains(&exp_key);
        let confirming_rm = s.panel.selected.contains(&rm_key);

        let id_new = id.clone();
        let path_open = root_path.to_owned();
        let path_term = root_path.to_owned();
        let path_copy = root_path.to_owned();
        let path_copy2 = root_path.to_owned();

        let mut actions = row().center_y().gap(6.);
        if confirming_rm {
            let rm_confirm_id = id.clone();
            let rm_cancel_key = rm_key.clone();
            actions = actions
                .child(
                    tactile(
                        row()
                            .key(format!("confirm-rm-{id}"))
                            .role("button")
                            .label("确认移除项目")
                            .focusable(true)
                            .h(30.)
                            .px(11.)
                            .radius(8.)
                            .center_y()
                            .fill(p.danger)
                            .hover(p.danger.alpha(0.88))
                            .child(label(
                                "确认移除",
                                TextStyle::new(12., 600.).lh(16.),
                                Color::WHITE,
                            )),
                    )
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.panel_action(json!({"action": "removeProject", "id": rm_confirm_id}));
                    }),
                )
                .child(
                    tactile(
                        row()
                            .key(format!("cancel-rm-{id}"))
                            .role("button")
                            .label("取消")
                            .focusable(true)
                            .h(30.)
                            .px(10.)
                            .radius(8.)
                            .center_y()
                            .border(1., p.border_muted)
                            .hover(p.hover)
                            .child(label("取消", SMALL, p.muted)),
                    )
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        s.panel.selected.remove(&rm_cancel_key);
                    }),
                );
        } else {
            actions = actions.child(
                tactile(
                    row()
                        .key(format!("new-{id}"))
                        .role("button")
                        .label("在此项目新建任务")
                        .focusable(true)
                        .h(30.)
                        .px(11.)
                        .gap(5.)
                        .radius(8.)
                        .center_y()
                        .fill(p.info.alpha(if p.dark { 0.16 } else { 0.09 }))
                        .border(1., p.info.alpha(if p.dark { 0.30 } else { 0.20 }))
                        .hover(p.info.alpha(if p.dark { 0.24 } else { 0.15 }))
                        .child(icon(&g::PLUS, 13.).color(p.info))
                        .child(label("新建任务", TextStyle::new(12., 600.).lh(16.), p.info)),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| s.start_task(id_new.clone(), tx)),
            );
            if !root_path.is_empty() {
                actions = actions
                    .child(project_icon_btn(
                        p,
                        format!("proj-open-dir-{id}"),
                        "打开文件夹",
                        &g::FOLDER_OPEN,
                        p.icon,
                        move |s, tx| {
                            session_timeline::preview::open_folder_in_explorer(&path_open);
                            s.flash_toast("已在文件管理器中打开项目", "info", tx);
                        },
                    ))
                    .child(project_icon_btn(
                        p,
                        format!("proj-open-term-{id}"),
                        "在此目录打开终端",
                        &g::TERMINAL,
                        p.icon,
                        move |s, tx| {
                            session_timeline::preview::open_terminal_in_dir(&path_term);
                            s.flash_toast("已在项目目录打开终端", "info", tx);
                        },
                    ));
                if let Some((ed, bin)) = first_editor {
                    let bin = bin.clone();
                    let ed_name = ed.name;
                    let target_dir = root_path.to_owned();
                    actions = actions.child(project_icon_btn(
                        p,
                        format!("proj-open-editor-{id}"),
                        &format!("在 {ed_name} 中打开"),
                        &ic::ARROW_UP_RIGHT,
                        p.icon,
                        move |s, tx| {
                            session_timeline::preview::open_in_editor(&bin, &target_dir, None);
                            s.flash_toast(&format!("正在用 {ed_name} 打开项目"), "info", tx);
                        },
                    ));
                }
                actions = actions.child(project_icon_btn(
                    p,
                    format!("proj-copy-path-{id}"),
                    "复制项目路径",
                    &g::COPY,
                    p.icon,
                    move |s, tx| {
                        tx.copy(path_copy.clone());
                        s.flash_toast("已复制项目路径", "ok", tx);
                    },
                ));
            }
            let rm_toggle_key = rm_key.clone();
            actions = actions.child(project_icon_btn(
                p,
                format!("proj-rm-{id}"),
                "从工作台移除项目（不会删除本地文件）",
                &g::TRASH_2,
                p.faint,
                move |s, _| {
                    s.panel.selected.insert(rm_toggle_key.clone());
                },
            ));
        }

        let card_header = row()
            .w_full()
            .px(18.)
            .py(15.)
            .gap(13.)
            .center_y()
            .fill(if p.dark {
                Color::WHITE.alpha(0.02)
            } else {
                Color::srgb(0xf8fafc)
            })
            .child(
                el().size(38., 38.)
                    .radius(10.)
                    .center()
                    .fill(p.info.alpha(if p.dark { 0.16 } else { 0.09 }))
                    .border(1., p.info.alpha(if p.dark { 0.25 } else { 0.15 }))
                    .child(icon(&g::FOLDER_OPEN, 17.).color(p.info)),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(8.)
                            .child(label(name, TextStyle::new(15., 620.).lh(20.), p.text))
                            .child(
                                label(
                                    &format!("{} 个会话", all_sessions.len()),
                                    TextStyle::new(11., 550.).lh(14.),
                                    p.muted,
                                )
                                .px(7.)
                                .py(2.)
                                .radius(999.)
                                .fill(p.text.alpha(if p.dark { 0.07 } else { 0.05 })),
                            )
                            .children((live_count > 0).then(|| {
                                row()
                                    .h(20.)
                                    .px(7.)
                                    .gap(4.)
                                    .radius(999.)
                                    .center_y()
                                    .fill(p.info.alpha(if p.dark { 0.18 } else { 0.10 }))
                                    .child(el().size(5., 5.).radius(2.5).fill(p.info))
                                    .child(label(
                                        &format!("{live_count} 进行中"),
                                        TextStyle::new(11., 580.).lh(14.),
                                        p.info,
                                    ))
                            })),
                    )
                    .child(
                        row()
                            .role("button")
                            .label("点击复制项目路径")
                            .help("点击复制项目路径")
                            .max_w(520.)
                            .px(4.)
                            .py(1.)
                            .ml(-4.)
                            .radius(5.)
                            .hover(p.hover)
                            .child(label(
                                root_path,
                                TextStyle::new(11.5, 450.).lh(16.).mono(),
                                p.faint,
                            ))
                            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                if !path_copy2.is_empty() {
                                    tx.copy(path_copy2.clone());
                                    s.flash_toast("已复制项目路径", "ok", tx);
                                }
                            }),
                    ),
            )
            .child(actions);

        const PREVIEW_LIMIT: usize = 5;
        let visible_count = if expanded {
            filtered_sessions.len()
        } else {
            filtered_sessions.len().min(PREVIEW_LIMIT)
        };

        let mut rows_col = col().w_full().py(4.);
        if filtered_sessions.is_empty() {
            rows_col = rows_col.child(
                row()
                    .w_full()
                    .px(18.)
                    .py(16.)
                    .center_y()
                    .gap(8.)
                    .child(icon(&g::MESSAGE_SQUARE, 14.).color(p.faint))
                    .child(label(
                        "暂无会话 · 点击右上角「新建任务」开始",
                        SMALL,
                        p.faint,
                    )),
            );
        } else {
            for (idx, sess) in filtered_sessions.iter().take(visible_count).enumerate() {
                let sid = str_at(sess, "id").to_owned();
                let raw_title = str_at(sess, "title").trim();
                let title = if raw_title.is_empty() {
                    "新会话"
                } else {
                    raw_title
                };
                let st = str_at(sess, "status");
                let (st_label, st_dot) = state(st, p);
                let is_current = s.session == sid;
                let stamp = sidebar::relative_time(now_ms, sess["lastActivityMs"].as_i64());
                let wt_branch = str_at(sess, "worktreeBranch");
                let is_arena = !str_at(sess, "arenaGroupId").is_empty();

                if idx > 0 {
                    rows_col = rows_col.child(
                        rune::hairline(p.border_muted)
                            .w_full()
                            .pl(46.)
                            .pr(18.),
                    );
                }

                let mut row_el = row()
                    .key(format!("goto-{sid}"))
                    .role("button")
                    .label(title.to_owned())
                    .focusable(true)
                    .w_full()
                    .h(42.)
                    .px(18.)
                    .gap(10.)
                    .center_y()
                    .hover(p.hover)
                    .press(p.pressed);
                if is_current {
                    row_el = row_el.fill(p.info.alpha(if p.dark { 0.11 } else { 0.06 }));
                }
                row_el = row_el
                    .child(if matches!(st_label, "运行中" | "待处理" | "失败") {
                        sidebar::status_dot(st_dot, st_label == "运行中")
                    } else {
                        logo(s, p, sess, 16.)
                    })
                    .child(
                        label(
                            title,
                            TextStyle::new(13., if is_current { 600. } else { 480. }).lh(18.),
                            if is_current { p.text } else { p.text.alpha(0.92) },
                        )
                        .grow(1.),
                    )
                    .children(is_arena.then(|| {
                        row()
                            .h(20.)
                            .px(6.)
                            .gap(4.)
                            .radius(6.)
                            .center_y()
                            .fill(Color::srgb(0x6366f1).alpha(if p.dark { 0.20 } else { 0.10 }))
                            .child(icon(&g::LAYERS, 10.).color(Color::srgb(if p.dark {
                                0x818cf8
                            } else {
                                0x4f46e5
                            })))
                            .child(label(
                                "多 Agent",
                                TextStyle::new(10.5, 550.).lh(13.),
                                Color::srgb(if p.dark { 0xa5b4fc } else { 0x4338ca }),
                            ))
                    }))
                    .children((!is_arena && !wt_branch.is_empty()).then(|| {
                        row()
                            .h(20.)
                            .px(6.)
                            .gap(4.)
                            .radius(6.)
                            .center_y()
                            .max_w(160.)
                            .fill(p.success.alpha(if p.dark { 0.16 } else { 0.09 }))
                            .child(icon(&g::GIT_BRANCH, 10.).color(p.success))
                            .child(label(
                                wt_branch,
                                TextStyle::new(10.5, 520.).lh(13.).mono(),
                                p.success,
                            ))
                    }))
                    .child(project_status_badge(st, p))
                    .children((!stamp.is_empty()).then(|| {
                        label(&stamp, TextStyle::new(11.5, 450.).lh(16.), p.faint)
                            .w(36.)
                    }))
                    .on_press(move |s: &mut Desktop, _: &mut Tx| s.select(sid.clone()));

                rows_col = rows_col.child(row_el);
            }
        }

        let mut card = col()
            .key(format!("project-card-{id}"))
            .w_full()
            .radius(14.)
            .clip_soft(0.)
            .fill(p.layer1)
            .border(1., if p.dark { Color::WHITE.alpha(0.08) } else { p.border })
            .box_shadow(shadow(p, 4., 16., 0.04, 0.20))
            .child(card_header)
            .child(rune::hairline(p.border_muted).w_full())
            .child(rows_col);

        if q.is_empty() && filtered_sessions.len() > PREVIEW_LIMIT {
            let toggle_key = exp_key.clone();
            let more_count = filtered_sessions.len() - PREVIEW_LIMIT;
            let footer_label = if expanded {
                "收起为最近 5 条".to_owned()
            } else {
                format!("展开全部 {} 条会话（还有 {} 条）", filtered_sessions.len(), more_count)
            };
            card = card
                .child(rune::hairline(p.border_muted).w_full())
                .child(
                    row()
                        .key(format!("proj-expand-{id}"))
                        .role("button")
                        .label(footer_label.clone())
                        .focusable(true)
                        .w_full()
                        .h(34.)
                        .center()
                        .gap(6.)
                        .fill(p.text.alpha(if p.dark { 0.02 } else { 0.015 }))
                        .hover(p.hover)
                        .child(label(&footer_label, TextStyle::new(12., 520.).lh(16.), p.muted))
                        .child(
                            icon(&g::CHEVRON_DOWN, 12.)
                                .color(p.faint)
                                .rotate(if expanded { std::f32::consts::PI } else { 0. }),
                        )
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            if !s.panel.selected.remove(&toggle_key) {
                                s.panel.selected.insert(toggle_key.clone());
                            }
                            tx.animated();
                        }),
                );
        }

        content = content.child(card);
    }

    if total_projects == 0 {
        content = content.child(
            col()
                .w_full()
                .py(56.)
                .px(24.)
                .center()
                .gap(12.)
                .radius(14.)
                .fill(p.layer1)
                .border(1., p.border_muted)
                .child(
                    el().size(48., 48.)
                        .radius(13.)
                        .center()
                        .fill(p.info.alpha(0.10))
                        .child(icon(&g::FOLDER_OPEN, 22.).color(p.info)),
                )
                .child(label("还没有添加任何本地项目", TextStyle::new(15., 600.).lh(20.), p.text))
                .child(label(
                    "选择一个本地代码目录后，即可为该项目创建会话、独立 Worktree 或运行脚本",
                    SMALL,
                    p.muted,
                )),
        );
    } else if shown_cards == 0 {
        content = content.child(
            col()
                .w_full()
                .py(40.)
                .center()
                .gap(8.)
                .radius(14.)
                .fill(p.layer1)
                .border(1., p.border_muted)
                .child(label("没有匹配的项目或会话", NAV, p.muted))
                .child(label("试试换个关键词或清空搜索框", SMALL, p.faint)),
        );
    }

    scroller("native-panel").build::<Desktop>(
        p,
        col().w_full().grow(1.).shrink().min_h(0.),
        row().w_full().center().child(content),
    )
}
