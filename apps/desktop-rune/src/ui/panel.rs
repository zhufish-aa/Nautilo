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
        "projects" | "project" | "new" => {
            list = list.child(button(
                p,
                "add-folder",
                "添加项目",
                &g::PLUS,
                true,
                add_project::open,
            ));
            for group in items(&s.catalog["projects"]) {
                let id = str_at(group, "id").to_owned();
                list = list
                    .child(section(p, str_at(group, "name")))
                    .child(note(str_at(group, "rootPath"), p.muted))
                    .child(button(
                        p,
                        &format!("new-{id}"),
                        "在此项目新建任务",
                        &g::PLUS,
                        true,
                        move |s, tx| s.start_task(id.clone(), tx),
                    ));
                for session in items(&group["sessions"]) {
                    list = list.child(session_row(s, p, session))
                }
            }
        }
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
                .child(link(p, "权限与安全", &ic::SHIELD, "permissions", true))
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
