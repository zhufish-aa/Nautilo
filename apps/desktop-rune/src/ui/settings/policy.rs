//! PermissionPolicyCard and permission-policy.css. A draft is evaluated without running any command.
use super::{primitives::*, *};

fn actions(m: &State) -> Vec<(String, String)> {
    options(&[
        ("safe", m.title("直接放行", "Allow")),
        ("approval", m.title("需要审批", "Require approval")),
        ("blocked", m.title("阻止", "Block")),
    ])
}
fn sources(m: &State) -> Vec<(String, String)> {
    options(&[
        ("agent", "Agent"),
        ("verification", m.title("验收", "Verification")),
        ("system", m.title("系统", "System")),
    ])
}
fn blank() -> Value {
    json!({"id":format!("policy-{}", uuid::Uuid::new_v4()), "name":"","defaultCommandAction":"approval","commandRules":[],"environmentAllowlist":[],"allowedPaths":[],"updatedAt":time_now()})
}
fn name<'a>(m: &State, v: &'a Value) -> &'a str {
    match str_at(v, "name") {
        "Default local safety policy" if v["id"] == "default" && !m.english() => "默认安全策略",
        "" => m.title("未命名策略", "Untitled policy"),
        n => n,
    }
}
fn current(m: &State) -> Option<&Value> {
    items(&m.data["rows"])
        .iter()
        .find(|v| v["id"] == m.selected)
}
fn dirty(m: &State) -> bool {
    current(m) != Some(&m.draft)
}
fn invalidate(m: &mut State) {
    m.data["decision"] = Value::Null;
    m.data["testing"] = Value::Null;
}
fn reset_fields(m: &mut State) {
    m.fields
        .retain(|key, _| !key.starts_with("rule-") && !key.starts_with("path-"));
    for (i, v) in items(&m.draft["commandRules"]).iter().enumerate() {
        for k in ["executable", "description"] {
            m.fields
                .insert(format!("rule-{i}-{k}"), TextEdit::new(str_at(v, k)));
        }
        let args = items(&v["argsPrefix"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        m.fields
            .insert(format!("rule-{i}-args"), TextEdit::new(&args));
    }
    for (i, path) in items(&m.draft["allowedPaths"]).iter().enumerate() {
        m.fields.insert(
            format!("path-{i}"),
            TextEdit::new(path.as_str().unwrap_or_default()),
        );
    }
    invalidate(m)
}
fn set(m: &mut State, v: Value) {
    m.selected = str_at(&v, "id").to_owned();
    m.put("name", str_at(&v, "name"));
    m.put("variable", "");
    m.put("new-path", "");
    m.more = false;
    m.draft = v;
    m.detail = "rules".into();
    m.confirm.clear();
    reset_fields(m)
}
pub(super) fn loaded(m: &mut State) {
    if m.value("source").is_empty() {
        m.put("source", "agent")
    }
    let rows = items(&m.data["rows"]);
    let choice = m.policy.take().or_else(|| {
        current(m)
            .or_else(|| rows.iter().find(|v| v["id"] == "default"))
            .or_else(|| rows.first())
            .cloned()
    });
    if let Some(v) = choice {
        set(m, v)
    }
}
fn patch_field(m: &mut State, key: &str) {
    if m.page != "permissions" || !m.draft.is_object() {
        return;
    }
    invalidate(m);
    let value = m.value(key).to_owned();
    if key == "name" {
        m.draft["name"] = json!(value)
    } else if let Some(i) = key
        .strip_prefix("path-")
        .and_then(|v| v.parse::<usize>().ok())
    {
        if let Some(v) = m.draft["allowedPaths"].get_mut(i) {
            *v = json!(value)
        }
    } else if let Some((n, k)) = key.strip_prefix("rule-").and_then(|x| x.split_once('-'))
        && let Ok(i) = n.parse::<usize>()
        && let Some(r) = m.draft["commandRules"]
            .get_mut(i)
            .and_then(Value::as_object_mut)
    {
        let (k, value) = match k {
            "executable" => (k, json!(value.trim())),
            "args" => (
                "argsPrefix",
                json!(
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                ),
            ),
            _ => (k, json!(value)),
        };
        if value == "" || value.as_array().is_some_and(Vec::is_empty) {
            r.remove(k);
        } else {
            r.insert(k.to_owned(), value);
        }
    }
}
fn add_token(m: &mut State, key: &str) {
    if m.page != "permissions" || !m.draft.is_object() {
        return;
    }
    let value = m.value(key).trim().to_owned();
    if value.is_empty() {
        return;
    }
    let f = if key == "variable" {
        "environmentAllowlist"
    } else {
        "allowedPaths"
    };
    let mut list = items(&m.draft[f]).to_vec();
    for x in value
        .split(|c| key == "variable" && matches!(c, ',' | '，' | '\n'))
        .map(str::trim)
        .filter(|x| !x.is_empty())
    {
        if !list.iter().any(|v| v == x) {
            if key == "new-path" {
                m.put(&format!("path-{}", list.len()), x)
            }
            list.push(json!(x))
        }
    }
    m.draft[f] = Value::Array(list);
    m.put(key, "");
    invalidate(m)
}
pub(super) fn bind(input: El, key: &str) -> El {
    let k = key.to_owned();
    let input =
        input.on_input_change(move |s: &mut Desktop, _: &mut Tx| patch_field(&mut s.settings, &k));
    let k = match key {
        "name" => "name",
        "variable" => "variable",
        "new-path" => "new-path",
        _ => return input,
    };
    input
        .on_focus_change(move |s: &mut Desktop, focused: bool, _: &mut Tx| {
            if !focused && s.settings.page == "permissions" {
                if k == "name" {
                    s.settings.more = false
                } else {
                    add_token(&mut s.settings, k)
                }
            }
        })
        .on_key(move |s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
            let m = &mut s.settings;
            if m.fields.get(k).is_some_and(|e| e.is_composing()) {
                return false;
            }
            if ev.key == Key::Enter
                || (k == "variable" && matches!(&ev.key,Key::Text(c) if c==","||c=="，"))
            {
                if k == "name" {
                    m.more = false
                } else {
                    add_token(m, k);
                    tx.focus(format!("pref-field-{k}"), false)
                }
                return true;
            }
            if k == "variable"
                && ev.key == Key::Backspace
                && m.value(k).is_empty()
                && let Some(list) = m.draft["environmentAllowlist"].as_array_mut()
            {
                list.pop();
                invalidate(m);
                return true;
            }
            false
        })
}
fn evaluate_draft(policy: &Value, query: &Value) -> Value {
    let file = str_at(query, "command")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let exe = [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .find_map(|ext| file.strip_suffix(ext))
        .unwrap_or(&file);
    let rule = items(&policy["commandRules"]).iter().find(|r| {
        let sources = items(&r["sources"]);
        let cmd = str_at(r, "executable");
        (sources.is_empty() || sources.contains(&query["source"]))
            && (cmd.is_empty() || cmd == "*" || cmd.to_lowercase() == exe)
            && items(&r["argsPrefix"])
                .iter()
                .zip(items(&query["args"]))
                .all(|(a, b)| {
                    a.as_str().unwrap_or_default().to_lowercase()
                        == b.as_str().unwrap_or_default().to_lowercase()
                })
            && items(&r["argsPrefix"]).len() <= items(&query["args"]).len()
    });
    let default = str_at(policy, "defaultCommandAction");
    json!({"action":rule.map_or(default,|v|str_at(v,"action")),"ruleId":rule.map(|v|&v["id"]),"reason":rule.and_then(|v|v["description"].as_str()).map(str::to_string).unwrap_or_else(||format!("Default {default} policy"))})
}
fn evaluate(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy || m.value("command").trim().is_empty() {
        return;
    }
    let query = json!({"policyId":m.selected,"command":m.value("command").trim(),"args":m.value("args").split_whitespace().collect::<Vec<_>>(),"source":m.value("source")});
    if dirty(m) {
        m.data["decision"] = evaluate_draft(&m.draft, &query)
    } else {
        m.data["testing"] = json!(true);
        request(s, "evaluate", query)
    }
}
pub(super) fn decision(m: &mut State, v: Value) {
    if m.data["testing"] == true {
        m.data["decision"] = v
    }
    m.data["testing"] = Value::Null;
}
fn save_policy(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    add_token(m, "variable");
    add_token(m, "new-path");
    let mut payload = m.draft.clone();
    let v = str_at(&payload, "name").trim();
    payload["name"] = json!(if v.is_empty() {
        m.title("未命名策略", "Untitled policy")
    } else {
        v
    });
    payload["updatedAt"] = json!(time_now());
    request(s, "save", payload)
}
fn badge(m: &State, p: &Pal, shield: bool) -> El {
    let mut b = row()
        .h(21.)
        .radius(5.)
        .px(7.)
        .gap(4.)
        .center_y()
        .fill(p.hover);
    if shield {
        b = b.child(icon(&g::SHIELD_CHECK, 11.).color(p.text))
    }
    b.child(label(
        m.title("内置", "Built-in"),
        settings_font(11., 450.),
        p.text,
    ))
}
fn sidebar(m: &State, p: &Pal, width: f32, stack: bool) -> El {
    let mut list = if stack {
        row().key("policies-strip").scroll_x().h(83.).w_full()
    } else {
        col().w_full()
    };
    let query = m.value("search").to_lowercase();
    for v in items(&m.data["rows"])
        .iter()
        .chain((current(m).is_none() && m.draft.is_object()).then_some(&m.draft))
    {
        let title = name(m, v);
        if !format!("{} {}", title, str_at(v, "name"))
            .to_lowercase()
            .contains(&query)
        {
            continue;
        }
        let id = str_at(v, "id").to_owned();
        let selected = m.selected == id;
        let mut heading = row().center_y().w_full().gap(6.).child(
            label(title, settings_font(14., 550.).lh(22.), p.text)
                .grow(1.)
                .help(title.to_owned()),
        );
        if id == "default" {
            heading = heading.child(badge(m, p, false))
        }
        let key = format!("pref-policy-{id}");
        let count = items(&v["commandRules"]).len();
        let mut b = col()
            .key(key)
            .w(if stack { 190. } else { width })
            .px(12.)
            .py(14.)
            .radius(9.)
            .gap(5.)
            .motion(Spring::NONE)
            .hover(p.hover)
            .child(heading)
            .child(label(
                &format!("{count} {}", m.title("条命令规则", "command rules")),
                SMALL,
                p.muted,
            ))
            .focusable(true)
            .disabled(m.busy)
            .on_press(move |s: &mut Desktop, _: &mut Tx| {
                let m = &mut s.settings;
                if let Some(v) = items(&m.data["rows"])
                    .iter()
                    .find(|v| v["id"] == id)
                    .cloned()
                {
                    set(m, v)
                }
            });
        if selected {
            b = b.border(1., p.border).fill(p.layer1)
        }
        list = list.child(b)
    }
    col()
        .w(width)
        .gap(13.)
        .child(field(m, p, "search", m.title("搜索策略", "Search policies")).px(11.))
        .child(list.gap(8.))
}
fn options_button(m: &State, p: &Pal, k: &str, desc: &str) -> El {
    let key = k.to_owned();
    let mut b = icbutton(p, k, desc, &g::ELLIPSIS, move |s, _| {
        s.settings.confirm = key.clone()
    });
    if m.confirm == k {
        b = b.fill(p.hover)
    }
    b
}
fn header(m: &State, p: &Pal, w: f32, pad: f32) -> El {
    let title = name(m, &m.draft);
    let mut heading = row().w_full().gap(9.).center_y().px(pad).pt(22.).pb(18.);
    if m.more {
        heading = heading.child(flex(
            field(m, p, "name", m.title("例如 严格审查", "e.g. Strict review"))
                .h(30.)
                .border(0., p.border)
                .px(0.),
        ))
    } else {
        heading = heading.child(
            label(title, settings_font(18., 600.).lh(25.2), p.text)
                .key("pref-rename-policy")
                .focusable(true)
                .help(m.title("编辑策略名称", "Edit policy name"))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.settings.more = true;
                    tx.focus("pref-field-name", false);
                }),
        )
    }
    if m.selected == "default" {
        heading = heading.child(badge(m, p, true))
    }
    if !m.more {
        heading = heading.child(space())
    }
    heading = heading.child(
        options_button(m, p, "policy-more", m.title("策略选项", "Policy options")).size(30., 30.),
    );
    let mut tabs = row()
        .role("navigation")
        .label(m.title("策略内容", "Policy sections"))
        .w_full()
        .px(pad)
        .gap(if w < 445. { 10. } else { 25. })
        .center_y()
        .flex_wrap();
    for (k, title) in [
        ("rules", m.title("命令规则", "Command rules")),
        ("environment", m.title("环境与路径", "Environment & paths")),
        ("test", m.title("命令测试", "Test command")),
    ] {
        let n = (k == "rules").then(|| items(&m.draft["commandRules"]).len());
        tabs = tabs.child(
            underline(
                p,
                "policy",
                k,
                title,
                n,
                m.detail == k,
                p.text,
                move |s, tx| {
                    s.settings.detail = k.into();
                    tx.scroll_into_view(format!("policy-section-{k}"));
                },
            )
            .h(42.),
        )
    }
    col().w_full().child(heading).child(tabs)
}

fn edit_row(m: &State, p: &Pal, k: &str, hint: &str) -> El {
    let focus = m.fields.get(k).is_some_and(|e| e.focused);
    field(m, p, k, hint)
        .h(34.)
        .px(8.)
        .radius(5.)
        .fill(if focus { p.hover } else { p.layer1 })
        .border(1., if focus { p.border } else { p.border.alpha(0.) })
        .hover_border(p.border)
}
fn rules(m: &State, p: &Pal, w: f32, screen: f32) -> El {
    let title = m.title("命令规则", "Command rules");
    let mut section=col().w_full().key("policy-section-rules")
        .child(row().w_full().center_y().gap(8.).mb(15.).child(label(title,settings_font(14.,550.),p.text))
               .child(icon(&g::HELP_CIRCLE,14.).color(p.muted).help(m.title("从上到下匹配，命中第一条规则即生效","The first matching rule wins.")))
               .child(space()).child(btn(p,"rule-add",m.title("添加规则","Add rule"),Some(&g::PLUS),false,|s,_|{
                  let m=&mut s.settings;
                  let mut rules=items(&m.draft["commandRules"]).to_vec();
                  rules.push(json!({"id":format!("rule-{}",uuid::Uuid::new_v4()),"action":"approval"}));
                  m.draft["commandRules"]=Value::Array(rules);
                  invalidate(m)
               }).h(32.)));
    let narrow = screen <= 1250. || w < 570.;
    let (num, action, exe, buttons, gap) = if !narrow {
        (28., 145., ((w - 277.) * 0.375).max(140.), 64., 10.)
    } else if screen <= 850. {
        (24., 105., 105., 80., 7.)
    } else {
        (24., 112., 110., 64., 7.)
    };
    let stack = w < num + action + exe + buttons + 4. * gap + 70.;
    let grid = || row().center_y().gap(gap).w_full();
    if !stack {
        let heading = |s: &str, n| row().w(n).child(label(s, SMALL, p.muted));
        section = section.child(
            grid()
                .pt(7.)
                .pb(13.)
                .child(el().w(num))
                .child(heading(m.title("动作", "Action"), action))
                .child(heading(m.title("命令", "Command"), exe))
                .child(label(m.title("参数", "Arguments"), SMALL, p.muted)),
        )
    }
    for (i, r) in items(&m.draft["commandRules"]).iter().enumerate() {
        let key = format!("rule-{i}");
        let file = edit_row(m, p, &format!("{key}-executable"), "*")
            .help(m.title("可执行文件，* 表示全部", "Executable, * matches all"));
        let args = edit_row(m, p, &format!("{key}-args"), "—")
            .help(m.title("参数前缀，逗号分隔", "Argument prefix, comma separated"));
        let actions = row().w(action).child(
            select(
                m,
                p,
                &format!("action-{i}"),
                str_at(r, "action"),
                "—",
                actions(m),
                move |s, v| {
                    let m = &mut s.settings;
                    m.draft["commandRules"][i]["action"] = json!(v);
                    invalidate(m)
                },
            )
            .w(100.)
            .h(29.)
            .radius(6.)
            .px(8.),
        );
        let controls = row()
            .w(buttons)
            .center_y()
            .gap(3.)
            .child(space())
            .child(
                icbutton(
                    p,
                    &format!("{key}-edit"),
                    m.title("编辑规则", "Edit rule"),
                    &g::PENCIL,
                    move |_, tx| tx.focus(format!("pref-field-rule-{i}-executable"), false),
                )
                .size(24., 27.),
            )
            .child(
                options_button(
                    m,
                    p,
                    &format!("options-{i}"),
                    m.title("规则选项", "Rule options"),
                )
                .size(24., 27.),
            );
        let head = grid()
            .child(
                row()
                    .w(num)
                    .child(label(&format!("{:02}", i + 1), SMALL, p.muted)),
            )
            .child(actions);
        let item = if stack {
            col()
                .w_full()
                .py(7.)
                .child(head.child(space()).child(controls))
                .child(grid().child(flex(file)).child(flex(args)))
        } else {
            head.min_h(55.)
                .child(row().w(exe).child(file))
                .child(flex(args))
                .child(controls)
        };
        section = section.child(item.key(format!("policy-row-{i}")).motion(Spring::NONE))
    }
    section
}
fn environment(m: &State, p: &Pal, w: f32, screen: f32) -> El {
    let stack = screen <= 850. || w < 475.;
    let mut tags = row()
        .w_full()
        .flex_wrap()
        .min_h(88.)
        .padding(11.)
        .radius(8.)
        .border(1., p.border)
        .fill(p.layer1)
        .gap(6.);
    for (i, v) in items(&m.draft["environmentAllowlist"]).iter().enumerate() {
        tags = tags.child(
            row()
                .key(format!("env-{i}"))
                .h(25.)
                .pl(7.)
                .pr(2.)
                .radius(5.)
                .gap(4.)
                .center_y()
                .fill(p.hover)
                .child(label(v.as_str().unwrap_or_default(), SMALL, p.text))
                .child(
                    icbutton(
                        p,
                        &format!("env-remove-{i}"),
                        m.title("移除", "Remove"),
                        &g::X,
                        move |s, _| {
                            let m = &mut s.settings;
                            if let Some(arr) = m.draft["environmentAllowlist"].as_array_mut()
                                && i < arr.len()
                            {
                                arr.remove(i);
                                invalidate(m)
                            }
                        },
                    )
                    .size(19., 20.),
                ),
        )
    }
    tags = tags.child(
        field(
            m,
            p,
            "variable",
            m.title("变量名，回车添加", "Variable, press Enter"),
        )
        .h(25.)
        .px(0.)
        .border(0., p.border)
        .min_w(122.)
        .grow(1.),
    );
    let vars = col()
        .w(if stack { w } else { (w - 25.) * 1.1 / 2.1 })
        .gap(8.)
        .child(row().h(22.).center_y().child(label(
            m.title("环境变量白名单", "Environment allowlist"),
            NAV,
            p.text,
        )))
        .child(tags);
    let mut paths = col().gap(8.).w_full().child(
        row()
            .w_full()
            .center_y()
            .gap(4.)
            .child(label(
                m.title("允许访问路径", "Allowed paths"),
                settings_font(14., 550.),
                p.text,
            ))
            .child(space())
            .child(
                ghost(
                    p,
                    "path-add",
                    m.title("添加路径", "Add path"),
                    Some(&g::PLUS),
                    |_, tx| tx.focus("pref-field-new-path", false),
                )
                .px(0.)
                .h(22.),
            ),
    );
    for (i, path) in items(&m.draft["allowedPaths"]).iter().enumerate() {
        paths = paths.child(
            row()
                .w_full()
                .h(36.)
                .key(format!("path-{i}"))
                .gap(8.)
                .center_y()
                .border(1., p.border)
                .radius(7.)
                .px(10.)
                .child(icon(&g::FOLDER, 14.).color(p.muted))
                .child(flex(
                    field(m, p, &format!("path-{i}"), m.title("路径", "Path"))
                        .h(33.)
                        .px(0.)
                        .border(0., p.border),
                ))
                .child(
                    icbutton(
                        p,
                        &format!("remove-path-{i}"),
                        &format!(
                            "{} {}",
                            m.title("移除", "Remove"),
                            path.as_str().unwrap_or_default()
                        ),
                        &g::X,
                        move |s, _| {
                            let m = &mut s.settings;
                            if let Some(arr) = m.draft["allowedPaths"].as_array_mut()
                                && i < arr.len()
                            {
                                arr.remove(i);
                                reset_fields(m)
                            }
                        },
                    )
                    .size(18., 18.),
                ),
        )
    }
    paths = paths.child(
        field(
            m,
            p,
            "new-path",
            m.title("路径，回车添加", "Path, press Enter"),
        )
        .label(m.title("添加允许访问路径", "Add allowed path"))
        .radius(7.),
    );
    let block = if stack {
        col().child(vars).child(paths)
    } else {
        row().child(vars).child(flex(paths))
    };
    block
        .key("policy-section-environment")
        .gap(25.)
        .w_full()
        .mt(25.)
}
fn test_command(m: &State, p: &Pal, w: f32) -> El {
    let cmd = field(
        m,
        p,
        "command",
        m.title("命令，例如 git", "Command, e.g. git"),
    );
    let args = field(
        m,
        p,
        "args",
        m.title(
            "参数，空格分隔，例如 push --force",
            "Arguments, e.g. push --force",
        ),
    );
    let source = select(
        m,
        p,
        "test-source",
        m.value("source"),
        "Agent",
        sources(m),
        |s, v| {
            let m = &mut s.settings;
            m.put("source", &v);
            invalidate(m)
        },
    )
    .h(36.);
    let run = btn(
        p,
        "test",
        m.title("测试", "Test"),
        Some(&g::PLAY),
        true,
        evaluate,
    )
    .disabled(m.busy || m.value("command").trim().is_empty())
    .w(76.)
    .h(36.);
    let fields = if w >= 460. {
        row()
            .w_full()
            .gap(8.)
            .child(cmd.w(145.))
            .child(flex(args))
            .child(source.w(116.))
            .child(run)
    } else {
        col()
            .w_full()
            .gap(8.)
            .child(row().w_full().gap(8.).child(flex(cmd)).child(flex(args)))
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .child(flex(source))
                    .child(flex(run.w_full())),
            )
    };
    let mut block = col()
        .w_full()
        .key("policy-section-test")
        .mt(6.)
        .pt(25.)
        .gap(12.)
        .child(label(
            m.title("命令测试", "Test command"),
            settings_font(13., 550.),
            p.text,
        ))
        .child(fields);
    let decision = &m.data["decision"];
    if let Some(action) = decision["action"].as_str() {
        let c = match action {
            "safe" => p.success,
            "approval" => p.warning,
            _ => p.danger,
        };
        let label = actions(m)
            .into_iter()
            .find(|x| x.0 == action)
            .map_or_else(|| action.to_owned(), |x| x.1);
        block = block.child(
            row()
                .w_full()
                .gap(9.)
                .center_y()
                .child(tag(&label, c))
                .child(flex(muted(str_at(decision, "reason"), p))),
        )
    }
    block
}
fn footer(m: &State, p: &Pal, pad: f32) -> El {
    let changed = dirty(m);
    let mut state = row().center_y().gap(7.);
    if !changed {
        state = state.child(icon(&g::CHECK, 13.).color(p.muted))
    }
    state = state.child(label(
        if changed {
            m.title("未保存更改", "Unsaved changes")
        } else {
            m.title("已保存", "Saved")
        },
        SMALL,
        p.muted,
    ));
    row()
        .w_full()
        .px(pad)
        .pt(23.)
        .pb(21.)
        .gap(8.)
        .center_y()
        .flex_wrap()
        .child(state)
        .child(space())
        .child(
            row()
                .gap(7.)
                .center_y()
                .child(
                    ghost(
                        p,
                        "policy-reset",
                        m.title("还原更改", "Reset changes"),
                        None,
                        |s, _| {
                            let m = &mut s.settings;
                            set(m, current(m).cloned().unwrap_or_else(blank))
                        },
                    )
                    .disabled(!changed || m.busy),
                )
                .child(
                    btn(
                        p,
                        "save-policy",
                        m.title("保存策略", "Save policy"),
                        Some(&g::SAVE),
                        true,
                        save_policy,
                    )
                    .disabled(m.busy),
                ),
        )
}
pub(super) fn view(m: &State, p: &Pal, w: f32, (screen, h): (f32, f32)) -> El {
    let stack = screen <= 850. || w < 620.;
    let side = if stack {
        w
    } else if screen <= 1250. {
        180.
    } else {
        215.
    };
    let gap = if screen <= 1250. { 20. } else { 30. };
    let size = if stack { w } else { w - side - gap };
    let pad = if size < 480. { 12. } else { 24. };
    let inner = size - 2. * pad - 2.;
    let heading = row()
        .w_full()
        .gap(12.)
        .center_y()
        .flex_wrap()
        .child(label(
            m.title("权限与安全", "Permissions & safety"),
            settings_font(27., 600.).lh(35.1),
            p.text,
        ))
        .child(space())
        .child(
            btn(
                p,
                "policy-new",
                m.title("新建策略", "New policy"),
                Some(&g::PLUS),
                true,
                |s, _| set(&mut s.settings, blank()),
            )
            .disabled(m.busy),
        );
    let list = sidebar(m, p, side, stack);
    let mut editor = col()
        .key(format!("policy-editor-{}", m.selected))
        .w(size)
        .min_h(h - 200.)
        .radius(14.)
        .border(1., p.border)
        .fill(p.layer1);
    if m.draft.is_object() {
        editor = editor
            .child(header(m, p, inner, pad))
            .child(
                col()
                    .grow(1.)
                    .w_full()
                    .px(pad)
                    .pt(22.)
                    .child(rules(m, p, inner, screen))
                    .child(environment(m, p, inner, screen))
                    .child(test_command(m, p, inner)),
            )
            .child(footer(m, p, pad))
    } else {
        editor = editor.center().child(label(
            m.title("暂无权限策略", "No policies"),
            REGULAR,
            p.muted,
        ))
    }
    let body = if stack { col() } else { row() };
    col()
        .w_full()
        .gap(28.)
        .child(heading)
        .child(body.w_full().gap(gap).child(list).child(editor))
}

fn rule_options(m: &State, p: &Pal, i: usize) -> El {
    let rules = items(&m.draft["commandRules"]);
    let mut buttons = row().gap(12.);
    for (k, title, glyph, idx) in [
        (
            "up",
            m.title("上移", "Move up"),
            &g::ARROW_UP,
            i.checked_sub(1),
        ),
        (
            "down",
            m.title("下移", "Move down"),
            &g::ARROW_DOWN,
            (i + 1 < rules.len()).then_some(i + 1),
        ),
    ] {
        buttons = buttons.child(
            ghost(p, k, title, Some(glyph), move |s, _| {
                let m = &mut s.settings;
                if let Some(to) = idx
                    && let Some(arr) = m.draft["commandRules"].as_array_mut()
                    && i < arr.len()
                    && to < arr.len()
                {
                    arr.swap(i, to);
                    reset_fields(m);
                    m.confirm = format!("options-{to}")
                }
            })
            .disabled(idx.is_none()),
        )
    }
    let mut buttons2 = row().gap(5.).center_y();
    for (k, title) in sources(m) {
        let active = items(&m.draft["commandRules"][i]["sources"])
            .iter()
            .any(|v| v == &k);
        buttons2 = buttons2.child(
            row()
                .key(format!("pref-source-{k}"))
                .px(7.)
                .py(5.)
                .radius(5.)
                .focusable(true)
                .fill(if active { p.text } else { p.hover })
                .child(label(
                    &title,
                    SMALL,
                    if active { p.layer1 } else { p.muted },
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    let m = &mut s.settings;
                    let rule = &mut m.draft["commandRules"][i];
                    let mut src = items(&rule["sources"]).to_vec();
                    if active {
                        src.retain(|v| v != &k)
                    } else {
                        src.push(json!(k))
                    }
                    if src.is_empty() {
                        if let Some(obj) = rule.as_object_mut() {
                            obj.remove("sources");
                        }
                    } else {
                        rule["sources"] = Value::Array(src)
                    }
                    invalidate(m)
                }),
        )
    }
    col()
        .w_full()
        .gap(11.)
        .child(buttons)
        .child(buttons2)
        .child(field(
            m,
            p,
            &format!("rule-{i}-description"),
            m.title("规则说明", "Description"),
        ))
        .child(
            row()
                .key("pref-delete-rule")
                .focusable(true)
                .center_y()
                .gap(6.)
                .child(icon(&g::TRASH_2, 13.).color(p.danger))
                .child(label(m.title("移除", "Remove"), SMALL, p.danger))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    let m = &mut s.settings;
                    if let Some(list) = m.draft["commandRules"].as_array_mut()
                        && i < list.len()
                    {
                        list.remove(i);
                        reset_fields(m)
                    }
                    m.confirm.clear()
                }),
        )
}
pub(super) fn overlay(m: &State, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let (width, cap, body) = if m.confirm == "policy-more" {
        (
            225.,
            99.,
            col()
                .gap(9.)
                .w_full()
                .child(label(m.title("默认动作", "Default action"), NAV, p.text))
                .child(select(
                    m,
                    p,
                    "default-action",
                    str_at(&m.draft, "defaultCommandAction"),
                    "—",
                    actions(m),
                    |s, v| {
                        let m = &mut s.settings;
                        m.draft["defaultCommandAction"] = json!(v);
                        invalidate(m)
                    },
                )),
        )
    } else if let Some(i) = m
        .confirm
        .strip_prefix("options-")
        .and_then(|n| n.parse::<usize>().ok())
        && i < items(&m.draft["commandRules"]).len()
    {
        (300., 185., rule_options(m, p, i))
    } else {
        return vec![];
    };
    popover(
        p,
        size,
        &format!("pref-{}", m.confirm),
        width,
        cap,
        body,
        |s, _| s.settings.confirm.clear(),
    )
}

#[cfg(test)]
#[test]
fn draft_evaluation_matches_first_rule_by_source_and_prefix() {
    let policy = json!({"defaultCommandAction":"approval","commandRules":[{"id":"no","action":"blocked","executable":"git","argsPrefix":["push","--force"],"sources":["agent"]},{"id":"yes","action":"safe","executable":"*","argsPrefix":["push"]}]});
    let mut q = json!({"command":"D:\\tools\\Git.CMD","source":"agent","args":["PUSH","--force"]});
    assert_eq!(evaluate_draft(&policy, &q)["ruleId"], "no");
    q["source"] = json!("verification");
    assert_eq!(evaluate_draft(&policy, &q)["ruleId"], "yes");
    q["args"] = json!([]);
    assert_eq!(evaluate_draft(&policy, &q)["action"], "approval");
}
