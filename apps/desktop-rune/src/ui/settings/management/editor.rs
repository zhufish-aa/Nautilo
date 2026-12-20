//! CapabilityEditorDialog. Keep the untouched capability separate until Save.
use super::*;
#[derive(Default)]
pub(super) struct Editor {
    transport: &'static str,
    tab: &'static str,
    quick: bool,
    file: String,
    note: String,
    rows: HashMap<&'static str, Vec<usize>>,
    next: usize,
    reveal: HashSet<usize>,
}
fn val<'a>(m: &'a State, k: &str) -> &'a str {
    m.value(&format!("cap-{k}"))
}
fn assign(m: &mut State, k: &str, v: &str) {
    m.put(&format!("cap-{k}"), v)
}
fn add_row(m: &mut State, k: &'static str, key: &str, value: &str) -> usize {
    let e = &mut m.library.edit;
    let i = e.next;
    e.next += 1;
    e.rows.entry(k).or_default().push(i);
    m.put(&format!("cap-key-{i}"), key);
    m.put(&format!("cap-value-{i}"), value);
    i
}
fn fill(m: &mut State, v: &Value) {
    m.library.edit.rows.clear();
    m.library.edit.reveal.clear();
    m.library.edit.tab = "";
    m.library.edit.transport = if v["transport"] == "http" {
        "http"
    } else {
        "stdio"
    };
    m.fields
        .retain(|k, _| !k.starts_with("cap-key-") && !k.starts_with("cap-value-"));
    for k in ["command", "url", "cwd", "bearerTokenEnvVar"] {
        assign(m, k, str_at(v, k))
    }
    for k in ["args", "envPassthrough"] {
        for value in items(&v[k]).iter().filter_map(Value::as_str) {
            add_row(m, k, "", value);
        }
    }
    for k in ["env", "headers", "envHeaders"] {
        if let Some(map) = v[k].as_object() {
            for (key, value) in map {
                add_row(m, k, key, value.as_str().unwrap_or_default());
            }
        }
    }
}
pub(super) fn create(s: &mut Desktop, tx: &mut Tx) {
    open(s, None, false, tx)
}
pub(super) fn open(s: &mut Desktop, existing: Option<Value>, description: bool, tx: &mut Tx) {
    let m = &mut s.settings;
    reset(m);
    m.library.modal = "editor";
    m.error.clear();
    let mut v=existing.unwrap_or_else(||{
        let to=target(m);
        json!({"kind":kind(m),"enabled":true,"providerIds":if to.is_empty(){vec![]}else{vec![to]},"tags":[]})
    });
    if !v["tags"].is_array() {
        v["tags"] = json!([])
    }
    for k in ["name", "description"] {
        assign(m, k, str_at(&v, k))
    }
    for k in ["source", "instructions"] {
        assign(m, k, str_at(&v["skill"], k))
    }
    fill(m, &v["mcp"]);
    if description {
        tx.focus("pref-field-cap-description", false)
    } else if skill(m) || v["id"].is_string() {
        tx.focus("pref-field-cap-name", false)
    }
    m.draft = v
}
pub(super) fn parsed(m: &mut State, mut data: Value) {
    let skills = skill(m);
    let candidates = items(&data[if skills { "skills" } else { "mcpServers" }]);
    if candidates.len() != 1 {
        m.error = if candidates.len() > 1 {
            if m.english() {
                format!(
                    "Found {} servers. Use the bulk import wizard.",
                    candidates.len()
                )
            } else {
                format!("识别到 {} 个 Server，请改用批量导入向导", candidates.len())
            }
        } else {
            items(&data["errors"])
                .first()
                .and_then(Value::as_str)
                .unwrap_or(m.title("没有识别到可用的配置", "No usable configuration found"))
                .to_owned()
        };
        return;
    }
    let v = &mut data[if skills { "skills" } else { "mcpServers" }][0];
    for k in ["name", "description"] {
        if val(m, k).trim().is_empty() {
            assign(m, k, str_at(v, k))
        }
    }
    if items(&m.draft["tags"]).is_empty() && v["tags"].is_array() {
        m.draft["tags"] = v["tags"].take()
    }
    m.draft["enabled"] = json!(v["enabled"] != false);
    if skills {
        assign(m, "instructions", str_at(v, "instructions"));
        if val(m, "source").trim().is_empty() {
            assign(m, "source", str_at(v, "source"))
        }
        if items(&m.draft["providerIds"]).is_empty() && v["providerIds"].is_array() {
            m.draft["providerIds"] = v["providerIds"].take()
        }
    } else {
        fill(m, &v["mcp"]);
        m.library.edit.quick = false;
        assign(m, "quick", "")
    }
    m.library.edit.note = items(&v["warnings"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" · ");
}
pub(super) fn failed(m: &mut State) {
    if skill(m) {
        m.library.edit.file.clear()
    }
}
pub(super) fn file(s: &mut Desktop, data: &Value) {
    let file = str_at(data, "fileName");
    s.settings.library.edit.file = file.into();
    request(
        s,
        "capParse",
        json!({"source":"skillMarkdown","fileName":file,"text":data["text"]}),
    )
}
fn quick(s: &mut Desktop, _: &mut Tx) {
    let text = val(&s.settings, "quick").trim();
    if text.is_empty() {
        return;
    }
    let input = json!({"source":if text.starts_with('{'){"mcpJson"}else{"mcpCommand"},"text":text});
    request(s, "capParse", input)
}
fn commit_tag(m: &mut State) {
    if m.library.modal != "editor" {
        return;
    }
    let raw = val(m, "tag").trim().to_string();
    if raw.is_empty() {
        return;
    }
    if let Some(tags) = m.draft["tags"].as_array_mut() {
        for v in raw
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if !tags.iter().any(|k| k == v) {
                tags.push(json!(v))
            }
        }
    }
    assign(m, "tag", "")
}
pub(super) fn bind(m: &State, k: &str, mut field: El) -> El {
    if k == "cap-tag" {
        field = field
            .on_focus_change(|s: &mut Desktop, on, _: &mut Tx| {
                if !on {
                    commit_tag(&mut s.settings)
                }
            })
            .on_key(|s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
                let m = &mut s.settings;
                if m.fields.get("cap-tag").is_some_and(|e| e.is_composing()) {
                    return false;
                }
                if ev.key == Key::Enter || matches!(&ev.key,Key::Text(t)if t==","||t=="，") {
                    commit_tag(m);
                    tx.focus("pref-field-cap-tag", false);
                    true
                } else if ev.key == Key::Backspace && val(m, "tag").is_empty() {
                    if let Some(tags) = m.draft["tags"].as_array_mut() {
                        tags.pop();
                    }
                    true
                } else {
                    false
                }
            })
    }
    if let Some(i) = k
        .strip_prefix("cap-value-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        let ed = &m.library.edit;
        if !ed.reveal.contains(&i)
            && ["env", "headers", "envHeaders"]
                .iter()
                .any(|k| ed.rows.get(k).is_some_and(|v| v.contains(&i)))
        {
            field = field.secure()
        }
    }
    field
}
fn collected(m: &State, k: &str) -> Value {
    let rows = m.library.edit.rows.get(k).into_iter().flatten();
    let mut map = serde_json::Map::new();
    let mut list = Vec::new();
    let pair = !matches!(k, "args" | "envPassthrough");
    for i in rows {
        let name = m.value(&format!("cap-key-{i}")).trim();
        let value = m.value(&format!("cap-value-{i}"));
        if pair {
            if !name.is_empty() {
                map.insert(name.into(), json!(value));
            }
        } else if !value.trim().is_empty() {
            list.push(json!(value.trim()))
        }
    }
    if pair {
        Value::Object(map)
    } else {
        Value::Array(list)
    }
}
fn count(v: &Value) -> usize {
    v.as_object()
        .map(|o| o.len())
        .unwrap_or_else(|| items(v).len())
}
fn valid(m: &State) -> bool {
    let k = if skill(m) {
        "instructions"
    } else if m.library.edit.transport == "http" {
        "url"
    } else {
        "command"
    };
    !val(m, "name").trim().is_empty() && !val(m, k).trim().is_empty() && !m.library.edit.quick
}
fn draft(m: &State) -> Value {
    let mut v = m.draft.clone();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    if !v["id"].is_string() {
        v["id"] = json!(uuid::Uuid::new_v4().to_string());
        v["createdAt"] = json!(now)
    }
    v["updatedAt"] = json!(now);
    for k in ["name", "description"] {
        v[k] = json!(val(m, k).trim())
    }
    if skill(m) {
        let mut data = json!({"instructions":val(m,"instructions").trim()});
        if !val(m, "source").trim().is_empty() {
            data["source"] = json!(val(m, "source").trim())
        }
        if v["skill"]["resourceDir"].is_string() {
            data["resourceDir"] = v["skill"]["resourceDir"].take()
        }
        v["skill"] = data
    } else {
        let transport = m.library.edit.transport;
        let mut data = json!({"transport":transport});
        for k in if transport == "http" {
            ["url", "bearerTokenEnvVar"]
        } else {
            ["command", "cwd"]
        } {
            if !val(m, k).trim().is_empty() {
                data[k] = json!(val(m, k).trim())
            }
        }
        let keys: &[&str] = if transport == "http" {
            &["headers", "envHeaders"]
        } else {
            &["args", "envPassthrough", "env"]
        };
        for k in keys {
            let value = collected(m, k);
            if count(&value) > 0 {
                data[*k] = value
            }
        }
        v["mcp"] = data
    }
    v
}
fn save(s: &mut Desktop, _: &mut Tx) {
    if !valid(&s.settings) || s.settings.busy {
        return;
    }
    commit_tag(&mut s.settings);
    let v = draft(&s.settings);
    request(s, "save", v)
}
fn tags(m: &State, p: &Pal) -> El {
    let mut list = row()
        .w_full()
        .padding(5.)
        .min_h(36.)
        .gap(5.)
        .center_y()
        .flex_wrap()
        .border(1., p.border)
        .radius(8.)
        .fill(p.layer1);
    for (i, tag) in items(&m.draft["tags"]).iter().enumerate() {
        let t = tag.as_str().unwrap_or("");
        list = list.child(
            row()
                .px(5.)
                .gap(4.)
                .center_y()
                .h(22.)
                .radius(5.)
                .fill(p.hover)
                .child(label(t, SUB, p.text))
                .child(
                    icbutton(
                        p,
                        &format!("remove-tag-{i}"),
                        m.title("移除标签", "Remove tag"),
                        &g::X,
                        move |s, _| {
                            if let Some(tags) = s.settings.draft["tags"].as_array_mut()
                                && i < tags.len()
                            {
                                tags.remove(i);
                            }
                        },
                    )
                    .size(15., 15.),
                ),
        )
    }
    let input = field(
        m,
        p,
        "cap-tag",
        m.title(
            "输入标签后回车，例如 frontend",
            "Enter a tag and press Enter, e.g. frontend",
        ),
    )
    .h(24.)
    .w(76.)
    .min_w(76.)
    .grow(1.)
    .px(4.)
    .border(0., p.border);
    group(p, m.title("标签", "Tags"), list.child(input))
}
fn pair(a: El, b: El, ratio: f32, w: f32) -> El {
    if w < 456. {
        col().w_full().gap(12.).child(a).child(b)
    } else {
        row()
            .w_full()
            .gap(12.)
            .items_start()
            .child(col().w((w - 12.) * ratio / (ratio + 1.)).child(a))
            .child(flex(b))
    }
}
fn name_box(m: &State, p: &Pal) -> El {
    let hint = if skill(m) {
        m.title("例如：数据库助手", "e.g. Database assistant")
    } else {
        m.title("例如：filesystem", "e.g. filesystem")
    };
    col()
        .w_full()
        .gap(6.)
        .child(
            row()
                .center_y()
                .gap(4.)
                .child(label(m.title("名称", "Name"), SMALL, p.muted))
                .child(label("*", SMALL, p.info)),
        )
        .child(field(m, p, "cap-name", hint))
}
fn skill_form(m: &State, p: &Pal, w: f32) -> El {
    let instructions = val(m, "instructions");
    let lines = if instructions.is_empty() {
        0
    } else {
        instructions.split('\n').count()
    };
    let toolbar = row()
        .w_full()
        .min_h(36.)
        .px(12.)
        .gap(8.)
        .center_y()
        .fill(p.hover)
        .child(label(
            "Instructions",
            settings_font(12., 600.).lh(18.),
            p.text,
        ))
        .child(label("Markdown", SUB, p.faint))
        .child(space())
        .child(label(
            &format!("{lines} {}", m.title("行", "lines")),
            SUB,
            p.faint,
        ))
        .child(
            ghost(
                p,
                "skill-file",
                m.title("导入 .md 文件", "Import .md file"),
                Some(&g::FILE_UP),
                |s, tx| file_picker(s, tx, false),
            )
            .h(26.),
        );
    let editor = area(
        m,
        p,
        "cap-instructions",
        m.title(
            "# 角色\n\n用 Markdown 描述这个 Skill 的行为指令…",
            "# Role\n\nDescribe what this Skill should do in Markdown…",
        ),
        220.,
        true,
    )
    .border(0., p.border)
    .radius(0.);
    let mut form = col()
        .w_full()
        .gap(14.)
        .child(pair(
            name_box(m, p),
            group(
                p,
                m.title("来源", "Source"),
                field(
                    m,
                    p,
                    "cap-source",
                    m.title(
                        "例如 Built-in / Workspace / Custom",
                        "e.g. Built-in / Workspace / Custom",
                    ),
                ),
            ),
            1.3,
            w,
        ))
        .child(group(
            p,
            m.title("描述", "Description"),
            area(
                m,
                p,
                "cap-description",
                m.title(
                    "简述该 Skill 的用途与触发场景（显示在技能列表）",
                    "Describe what this skill does and when to use it. Shown in the skill list.",
                ),
                60.,
                false,
            ),
        ))
        .child(tags(m, p))
        .child(
            card(p)
                .radius(10.)
                .clip_soft(0.)
                .child(toolbar)
                .child(rule(p))
                .child(editor),
        );
    if !m.library.edit.file.is_empty() && !m.busy && m.error.is_empty() {
        form = form.child(muted(
            &format!("{} {}", m.title("已导入", "Imported"), m.library.edit.file),
            p,
        ))
    }
    form
}

fn fields(m: &State, p: &Pal, k: &'static str) -> El {
    if k == "cwd" {
        return field(
            m,
            p,
            "cap-cwd",
            m.title(
                "可选，MCP Server 进程的工作目录",
                "Optional working directory for the MCP server",
            ),
        )
        .h(32.);
    }
    if k == "bearer" {
        return col().w_full().gap(5.).child(group(p,m.title("Bearer 令牌环境变量","Bearer token environment variable"),field(m,p,"cap-bearerTokenEnvVar","MCP_BEARER_TOKEN").h(32.)))
        .child(muted(m.title("会话启动时读取该环境变量，发送 Authorization: Bearer <值>","At session start, read this variable and send Authorization: Bearer <value>."),p).font(SUB));
    }
    let pair = matches!(k, "env" | "headers" | "envHeaders");
    let title = match k {
        "envPassthrough" => m.title("环境变量传递", "Environment passthrough"),
        "envHeaders" => m.title("来自环境变量的标头", "Headers from environment"),
        _ => "",
    };
    let mut body = col().w_full().gap(8.).items_start();
    if !title.is_empty() {
        body = body.child(label(title, SMALL, p.muted))
    }
    let placeholder = match k {
        "args" => m.title("参数值", "Argument value"),
        "env" => m.title("变量值", "Variable value"),
        "headers" => m.title("Header 值", "Header value"),
        "envHeaders" => m.title("环境变量名", "Environment variable name"),
        _ => m.title(
            "变量名，例如 GITHUB_TOKEN",
            "Variable name, e.g. GITHUB_TOKEN",
        ),
    };
    for &i in m.library.edit.rows.get(k).into_iter().flatten() {
        let mut line = row()
            .key(format!("cap-runtime-{i}"))
            .w_full()
            .center_y()
            .gap(8.);
        if pair {
            let key = if k == "env" {
                m.title("变量名", "Variable name")
            } else {
                m.title("Header 名", "Header name")
            };
            line = line.child(flex(field(m, p, &format!("cap-key-{i}"), key).h(32.)))
        }
        line = line.child(flex(
            field(m, p, &format!("cap-value-{i}"), placeholder).h(32.),
        ));
        if pair {
            let show = m.library.edit.reveal.contains(&i);
            line = line.child(icbutton(
                p,
                &format!("show-{i}"),
                if show {
                    m.title("隐藏值", "Hide value")
                } else {
                    m.title("显示值", "Show value")
                },
                if show { &g::EYE_OFF } else { &g::EYE },
                move |s, _| {
                    let set = &mut s.settings.library.edit.reveal;
                    if !set.remove(&i) {
                        set.insert(i);
                    }
                },
            ))
        }
        body = body.child(line.child(icbutton(
            p,
            &format!("remove-{i}"),
            m.title("删除该行", "Remove row"),
            &g::TRASH2,
            move |s, _| {
                let m = &mut s.settings;
                if let Some(list) = m.library.edit.rows.get_mut(k) {
                    list.retain(|v| *v != i)
                }
                m.fields.remove(&format!("cap-value-{i}"));
                m.fields.remove(&format!("cap-key-{i}"));
                m.library.edit.reveal.remove(&i);
            },
        )))
    }
    body = body.child(
        btn(
            p,
            &format!("add-{k}"),
            m.title("添加一行", "Add a row"),
            Some(&g::PLUS),
            false,
            move |s, tx| {
                let i = add_row(&mut s.settings, k, "", "");
                let field = format!("pref-field-cap-{}-{i}", if pair { "key" } else { "value" });
                tx.focus(field.clone(), false);
                tx.scroll_into_view(field)
            },
        )
        .h(28.),
    );
    if !title.is_empty() {
        body = body.child(
            muted(
                if k == "envHeaders" {
                    m.title(
                        "键为标头名，值为环境变量名",
                        "Use the header name as key and an environment variable name as value.",
                    )
                } else {
                    m.title(
                        "把这些宿主机环境变量的值传给 MCP Server",
                        "Pass these host environment variables to the MCP server.",
                    )
                },
                p,
            )
            .font(SUB),
        )
    }
    body
}
fn runtime(m: &State, p: &Pal, w: f32) -> El {
    let e = &m.library.edit;
    let opts: &[(&'static str, &str)] = if e.transport == "http" {
        &[
            ("headers", m.title("请求头", "Headers")),
            (
                "envHeaders",
                m.title("环境请求头", "Headers from environment"),
            ),
            ("bearer", m.title("Bearer 凭证", "Bearer token")),
        ]
    } else {
        &[
            ("args", m.title("启动参数", "Arguments")),
            ("env", m.title("环境变量", "Environment")),
            ("envPassthrough", m.title("环境传递", "Pass-through")),
            ("cwd", m.title("工作目录", "Working directory")),
        ]
    };
    let active = if e.tab.is_empty() { opts[0].0 } else { e.tab };
    let mut header = row()
        .role("group")
        .label(m.title("运行时参数", "Runtime options"))
        .w_full()
        .px(11.)
        .gap(if w < 500. { 8. } else { 13. })
        .center_y()
        .flex_wrap();
    for &(k, title) in opts {
        let n = if matches!(k, "cwd" | "bearer") {
            None
        } else {
            Some(count(&collected(m, k)))
        };
        header = header.child(underline(
            p,
            "runtime",
            k,
            title,
            n,
            k == active,
            p.info,
            move |s, tx| {
                s.settings.library.edit.tab = k;
                tx.animated()
            },
        ))
    }
    if m.draft["id"].is_string() {
        header = header.child(space()).child(ghost(
            p,
            "fill",
            m.title("快速填充", "Quick fill"),
            Some(&g::WAND2),
            |s, tx| {
                s.settings.library.edit.quick = true;
                tx.focus("pref-field-cap-quick", false)
            },
        ))
    }
    card(p).radius(9.).child(header).child(rule(p)).child(
        col()
            .w_full()
            .key(format!("runtime-{active}"))
            .min_h(84.)
            .px(11.)
            .py(10.)
            .child(fields(m, p, active)),
    )
}
fn mcp_form(m: &State, p: &Pal, w: f32) -> El {
    let e = &m.library.edit;
    let new = !m.draft["id"].is_string();
    let mut form = col().w_full().gap(14.);
    if new {
        let mut mode = row()
            .role("group")
            .label(m.title("添加方式", "Add method"))
            .w_full()
            .center_y()
            .gap(14.)
            .flex_wrap();
        for (k, t) in [
            (false, m.title("表单配置", "Configure manually")),
            (
                true,
                m.title("从 JSON / 命令行快速填充", "Fill from JSON / command"),
            ),
        ] {
            mode = mode.child(underline(
                p,
                "mcp-mode",
                if k { "paste" } else { "form" },
                t,
                None,
                k == e.quick,
                p.info,
                move |s, tx| {
                    s.settings.library.edit.quick = k;
                    s.settings.error.clear();
                    tx.animated();
                    if k {
                        tx.focus("pref-field-cap-quick", false)
                    }
                },
            ))
        }
        form = form.child(col().w_full().child(mode).child(rule(p)))
    }
    if e.quick {
        let hint=m.title("{\n  \"mcpServers\": { … }\n}\n或 npx -y @modelcontextprotocol/server-filesystem D:\\work","{\n  \"mcpServers\": { … }\n}\nor npx -y @modelcontextprotocol/server-filesystem D:\\work");
        let mut actions = row().w_full().gap(8.).center_y().child(space());
        if !new {
            actions = actions.child(ghost(
                p,
                "back-form",
                m.title("返回表单", "Back to form"),
                None,
                |s, _| {
                    s.settings.library.edit.quick = false;
                    s.settings.error.clear()
                },
            ))
        }
        let label = if m.busy {
            m.title("正在解析…", "Parsing…")
        } else {
            m.title("解析并填入表单", "Parse and fill form")
        };
        return form
            .child(group(
                p,
                m.title("JSON 或启动命令", "JSON or launch command"),
                area(m, p, "cap-quick", hint, 168., true),
            ))
            .child(actions.child(disabled(
                btn(p, "parse", label, Some(&g::WAND2), false, quick).h(32.),
                m.busy || val(m, "quick").trim().is_empty(),
            )));
    }
    let transport = segment(
        p,
        "protocol",
        e.transport,
        &[
            ("stdio", "STDIO"),
            ("http", m.title("流式 HTTP", "Streamable HTTP")),
        ],
        |s, k| {
            let ed = &mut s.settings.library.edit;
            ed.transport = k;
            ed.tab = "";
        },
    )
    .h(36.);
    let endpoint = if e.transport == "http" {
        group(
            p,
            m.title("服务 URL", "Server URL"),
            field(m, p, "cap-url", "https://mcp.example.com/mcp"),
        )
    } else {
        group(
            p,
            m.title("启动命令", "Launch command"),
            field(m, p, "cap-command", "npx"),
        )
    };
    let description = group(
        p,
        m.title("描述", "Description"),
        field(
            m,
            p,
            "cap-description",
            m.title(
                "简述该 MCP 提供的工具能力",
                "Describe what this server provides",
            ),
        ),
    );
    form.child(pair(
        name_box(m, p),
        group(p, m.title("连接方式", "Transport"), transport),
        1.4,
        w,
    ))
    .child(endpoint)
    .child(pair(description, tags(m, p), 1.3, w))
    .child(runtime(m, p, w))
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let width = (w * 0.92).min(640.);
    let cap = h * if skill(m) { 0.84 } else { 0.85 };
    let pad = if width < 500. { 15. } else { 22. };
    let area_width = width - 2. * pad - 2.;
    let title = match (skill(m), m.draft["id"].is_string()) {
        (true, true) => m.title("编辑 Skill", "Edit Skill"),
        (true, false) => m.title("添加 Skill", "Add Skill"),
        (false, true) => m.title("编辑 MCP 服务", "Edit MCP server"),
        _ => m.title("添加 MCP 服务", "Add MCP server"),
    };
    let mut panel = col()
        .w(width)
        .max_h(cap)
        .child(
            row()
                .w_full()
                .px(pad)
                .py(16.)
                .center_y()
                .child(label(title, settings_font(16., 600.).lh(22.), p.text))
                .child(space())
                .child(close_button(m, p)),
        )
        .child(rule(p));
    let mut body = col().w_full().gap(14.).px(pad).py(18.).child(if skill(m) {
        skill_form(m, p, area_width)
    } else {
        mcp_form(m, p, area_width)
    });
    if !m.library.edit.note.is_empty() {
        body = body.child(muted(&m.library.edit.note, p).color(p.warning))
    }
    if !m.error.is_empty() {
        body = body.child(muted(&m.error, p).color(p.danger))
    }
    let body = body.disabled(m.busy);
    if skill(m) {
        panel = panel
            .h(cap.min(640.))
            .child(scroller("skill-editor-scroll").build::<Desktop>(
                p,
                col().w_full().min_h(0.).grow(1.).shrink(),
                body,
            ))
    } else {
        panel = panel.child(scroll(p, "mcp-editor-scroll", cap - 124., body))
    }
    panel = panel.child(rule(p)).child(
        row()
            .w_full()
            .center_y()
            .px(pad)
            .py(13.)
            .gap(8.)
            .child(space())
            .child(ghost(p, "cancel", m.title("取消", "Cancel"), None, dismiss).disabled(m.busy))
            .child(disabled(
                plugins::blue(p, "save-tool", m.title("保存", "Save"), None, save),
                m.busy || !valid(m),
            )),
    );
    modal(s, p, "capability-editor", panel)
}
