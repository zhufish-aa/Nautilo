//! MemberEditorDialog.tsx
use super::*;
fn field_key(m: &State, field: &str) -> String {
    format!("member-{}-{field}", str_at(&m.team.member, "id"))
}
fn value<'a>(m: &'a State, field: &str) -> &'a str {
    m.value(&field_key(m, field))
}
fn put(m: &mut State, field: &str, v: &str) {
    m.put(&field_key(m, field), v)
}
fn blank_member() -> Value {
    json!({"id":uuid("member"),"enabled":true,"allowedTaskTypes":["code"],"roleId":uuid("role")})
}
pub(in crate::ui::settings) fn open(s: &mut Desktop, index: Option<usize>, tx: &mut Tx) {
    let m = &mut s.settings;
    reset(m);
    let v = index
        .map(|i| m.draft["members"][i].clone())
        .unwrap_or_else(blank_member);
    let mut r = role(&m.draft, &v).clone();
    if !r.is_object() {
        r = json!({"id":v["roleId"],"strengths":v["strengths"]})
    }
    if !r["permissionPolicyId"].is_string() {
        r["permissionPolicyId"] = json!("default")
    }
    for k in ["limitations", "responsibilities"] {
        if !r[k].is_array() {
            r[k] = json!([])
        }
    }
    m.team.modal = "member".into();
    m.team.tab = "basic".into();
    m.team.index = index;
    m.team.member = v.clone();
    m.team.role = r.clone();
    for k in ["displayName", "model", "reasoningEffort", "serviceTier"] {
        put(m, k, str_at(&v, k))
    }
    put(
        m,
        "maxConcurrentTasks",
        &v["maxConcurrentTasks"]
            .as_u64()
            .filter(|n| *n > 0)
            .map(|n| n.to_string())
            .unwrap_or_default(),
    );
    for k in ["name", "description", "systemInstructions"] {
        put(m, k, str_at(&r, k))
    }
    for (area, score) in r["strengths"].as_object().into_iter().flatten() {
        let key = uuid("strength");
        m.put(&key, area);
        m.team
            .scores
            .push((key, score.as_u64().unwrap_or(3).clamp(1, 5) as u8))
    }
    tx.focus(format!("pref-field-{}", field_key(m, "displayName")), false);
    load_models(s)
}
fn load_models(s: &mut Desktop) {
    let m = &mut s.settings;
    m.team.model_request = 0;
    m.team.model_error.clear();
    m.team.models = Value::Null;
    let Some(c) = connection(m, &m.team.member).filter(|v| v["enabled"] == true) else {
        return;
    };
    let id = str_at(c, "id").to_owned();
    let revision = m.team.member["connectionRevision"]
        .as_u64()
        .or(c["revision"].as_u64())
        .unwrap_or_default();
    if c["revision"] == revision {
        m.team.models = json!({"models":c["models"],"defaultModel":c["defaultModel"]})
    }
    if s.headless {
        return;
    }
    let n = s.counter + 1;
    m.team.model_request = n;
    s.command(Action::SettingsRead(n,"teamModels",id.clone(),revision),"settings",json!({"page":"teams","operation":"teamModels","sessionId":null,"payload":{"connectionId":id,"revision":revision}}))
}
pub(in crate::ui::settings) fn models_reply(
    s: &mut Desktop,
    serial: u64,
    mut reply: Value,
) -> bool {
    let m = &mut s.settings;
    if m.page != "teams" || m.team.modal != "member" || m.team.model_request != serial {
        return false;
    }
    m.team.model_request = 0;
    m.team.model_error = str_at(&reply, "error").to_owned();
    if m.team.model_error.is_empty() {
        m.team.models = reply["data"]["value"].take()
    }
    true
}
fn change_connection(s: &mut Desktop, id: String) {
    let m = &mut s.settings;
    m.team.member["connectionId"] = json!(id);
    m.team.member["connectionRevision"] = connection(m, &m.team.member)
        .map(|v| v["revision"].clone())
        .unwrap_or_default();
    for k in ["model", "reasoningEffort", "serviceTier"] {
        put(m, k, "")
    }
    m.team.errors = Value::Null;
    load_models(s)
}
fn models(m: &State) -> &[Value] {
    items(&m.team.models["models"])
}
fn selected(m: &State) -> Option<&Value> {
    models(m)
        .iter()
        .find(|v| v["id"] == value(m, "model").trim())
}
fn sync_model(m: &mut State) {
    let selected = selected(m).cloned().unwrap_or_default();
    put(
        m,
        "reasoningEffort",
        str_at(&selected, "defaultReasoningEffort"),
    );
    put(m, "serviceTier", str_at(&selected, "defaultServiceTier"))
}
fn toggle(m: &mut State, kind: &str, t: &str, remove: bool) {
    let target = if kind == "allowedTaskTypes" {
        &mut m.team.member
    } else {
        &mut m.team.role
    };
    let mut list = items(&target[kind]).to_vec();
    if remove {
        list.retain(|v| v != t)
    } else if !list.iter().any(|v| v == t) {
        list.push(json!(t))
    }
    target[kind] = Value::Array(list)
}
fn commit_tag(m: &mut State, k: &str) {
    if m.page != "teams" || m.team.modal != "member" {
        return;
    }
    let raw = m.value(k).trim().to_string();
    if raw.is_empty() {
        return;
    }
    for t in raw
        .split(|c| k != "allowedTaskTypes" && matches!(c, '，' | ',' | '\n'))
        .map(str::trim)
        .filter(|x| !x.is_empty())
    {
        toggle(m, k, t, false)
    }
    m.put(k, "")
}
pub(in crate::ui::settings) fn bind(mut input: El, key: &str) -> El {
    if key == "team-name" {
        return input.on_key(|s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Enter
                && !s
                    .settings
                    .fields
                    .get("team-name")
                    .is_some_and(|e| e.is_composing())
            {
                submit_name(s, tx);
                true
            } else {
                false
            }
        });
    }
    if key.ends_with("-model") {
        input = input.on_input_change(|s: &mut Desktop, _: &mut Tx| sync_model(&mut s.settings))
    }
    let Some(k) = ["allowedTaskTypes", "responsibilities", "limitations"]
        .into_iter()
        .find(|k| *k == key)
    else {
        return input;
    };
    input
        .on_focus_change(move |s: &mut Desktop, focus: bool, _: &mut Tx| {
            if !focus {
                commit_tag(&mut s.settings, k)
            }
        })
        .on_key(move |s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
            let m = &mut s.settings;
            if m.fields.get(k).is_some_and(|e| e.is_composing()) {
                return false;
            }
            if ev.key == Key::Enter
                || (k != "allowedTaskTypes" && matches!(&ev.key,Key::Text(c) if c==","||c=="，"))
            {
                commit_tag(m, k);
                tx.focus(format!("pref-field-{k}"), false);
                true
            } else if k != "allowedTaskTypes" && ev.key == Key::Backspace && m.value(k).is_empty() {
                if let Some(tags) = m.team.role[k].as_array_mut() {
                    tags.pop();
                }
                true
            } else {
                false
            }
        })
}
fn draft(m: &mut State) -> Option<Value> {
    for key in ["allowedTaskTypes", "responsibilities", "limitations"] {
        commit_tag(m, key)
    }
    let mut errors = json!({});
    let v = &m.team.member;
    let agent = instance(m, v);
    let account = connection(m, v);
    let name = value(m, "displayName").trim();
    let cap = value(m, "maxConcurrentTasks").trim();
    if name.is_empty() {
        errors["displayName"] = json!(m.title("请填写名称", "Enter a name"))
    }
    if !agent.is_some_and(harness_profile) {
        errors["agent"] = json!(m.title(
            "请选择 Harness，迁移旧 Agent 配置",
            "Select a harness to replace the legacy agent configuration"
        ))
    }
    if !agent
        .zip(account)
        .is_some_and(|(a, c)| crate::native::compatible(a, c, false))
    {
        errors["account"] = json!(m.title(
            "请选择兼容的供应商或登录账号",
            "Choose a compatible provider or login account"
        ))
    }
    let fallback = str_at(&m.team.models, "defaultModel");
    let first_model = models(m)
        .first()
        .map(|v| str_at(v, "id"))
        .unwrap_or_default();
    let model = [value(m, "model").trim(), fallback, first_model]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    if account.is_some_and(|c| c["kind"] == "api") && model.is_empty() {
        errors["model"] = json!(m.title("请选择或填写模型", "Choose or enter a model"))
    }
    if !cap.is_empty()
        && !cap
            .parse::<u64>()
            .is_ok_and(|n| (1..=9007199254740991).contains(&n))
    {
        errors["cap"] = json!(m.title(
            "请输入正整数，或留空表示不限。",
            "Enter a positive integer, or leave blank for no limit."
        ))
    }
    if errors.as_object().is_some_and(|map| !map.is_empty()) {
        m.team.errors = errors;
        m.team.tab = "basic".into();
        return None;
    }
    let mut member = v.clone();
    let mut role = m.team.role.clone();
    let role_name = value(m, "name").trim();
    role["name"] = json!(if role_name.is_empty() {
        name
    } else {
        role_name
    });
    for k in ["description", "systemInstructions"] {
        role[k] = json!(value(m, k).trim())
    }
    let mut scores = json!({});
    for (k, n) in &m.team.scores {
        let name = m.value(k).trim();
        if !name.is_empty() {
            scores[name] = json!(n)
        }
    }
    role["strengths"] = scores.clone();
    member["strengths"] = scores;
    member["displayName"] = json!(name);
    member["roleId"] = role["id"].clone();
    if !member["connectionRevision"].is_number() {
        member["connectionRevision"] = account?.get("revision")?.clone()
    }
    let default = selected(m)
        .or_else(|| models(m).iter().find(|v| v["id"] == fallback))
        .or_else(|| models(m).first());
    let effort = value(m, "reasoningEffort").trim();
    let effort = if effort.is_empty() {
        default
            .map(|v| str_at(v, "defaultReasoningEffort"))
            .unwrap_or_default()
    } else {
        effort
    };
    let fields = member.as_object_mut()?;
    for (k, t) in [
        ("model", model),
        ("reasoningEffort", effort),
        ("serviceTier", value(m, "serviceTier").trim()),
    ] {
        if t.is_empty() {
            fields.remove(k);
        } else {
            fields.insert(k.into(), json!(t));
        }
    }
    let perm = str_at(v, "permissionMode").trim();
    if perm.is_empty() {
        fields.remove("permissionMode");
    } else {
        fields.insert("permissionMode".into(), json!(perm));
    }
    if let Ok(n) = cap.parse::<u64>() {
        fields.insert("maxConcurrentTasks".into(), json!(n));
    } else {
        fields.remove("maxConcurrentTasks");
    }
    let mut d = m.draft.clone();
    let mut members = items(&d["members"]).to_vec();
    if let Some(i) = m.team.index {
        *members.get_mut(i)? = member
    } else {
        members.push(member)
    }
    let mut roles = items(&d["roles"]).to_vec();
    if let Some(r) = roles.iter_mut().find(|r| r["id"] == role["id"]) {
        *r = role
    } else {
        roles.push(role)
    }
    d["members"] = Value::Array(members);
    d["roles"] = Value::Array(roles);
    Some(d)
}
fn submit(s: &mut Desktop, tx: &mut Tx) {
    if let Some(d) = draft(&mut s.settings) {
        save_team(s, d)
    } else {
        tx.scroll_into_view("pref-member-basic")
    }
}
fn group(m: &State, p: &Pal, k: &str, title: &str, control: El, hint: &str) -> El {
    let mut v = col()
        .gap(7.)
        .w_full()
        .child(label(title, REGULAR, p.muted))
        .child(control);
    if !hint.is_empty() {
        v = v.child(muted(hint, p))
    }
    if let Some(error) = m.team.errors[k].as_str() {
        v = v.child(muted(error, p).color(p.danger))
    }
    v
}
fn columns(narrow: bool, a: El, b: El) -> El {
    if narrow {
        col().gap(20.).w_full().child(a).child(b)
    } else {
        row()
            .w_full()
            .gap(20.)
            .items_start()
            .child(flex(a))
            .child(flex(b))
    }
}

fn combo(
    m: &State,
    p: &Pal,
    k: &str,
    hint: &str,
    options: Vec<(String, String)>,
    details: Vec<(String, bool)>,
) -> El {
    let field_name = k.to_owned();
    let button = format!("pref-combo-{k}");
    let current = options.iter().position(|x| x.0 == m.value(k));
    let focused = m.fields.get(k).is_some_and(|v| v.focused);
    let mut b = row()
        .key(button.clone())
        .w_full()
        .h(36.)
        .center_y()
        .gap(3.)
        .border(1., if focused { p.info } else { p.border })
        .radius(7.)
        .fill(p.layer1)
        .pr(4.)
        .child(flex(field(m, p, k, hint).border(0., p.border).h(33.)));
    if !options.is_empty() {
        b = b.child(icbutton(
            p,
            &format!("expand-{k}"),
            hint,
            &g::CHEVRON_DOWN,
            move |s, tx| {
                let name = field_name.clone();
                Menu::show(
                    s,
                    tx,
                    &button,
                    &options,
                    &details,
                    current,
                    std::rc::Rc::new(move |s, v| {
                        let m = &mut s.settings;
                        m.put(&name, &v);
                        if name.ends_with("-model") {
                            sync_model(m)
                        }
                    }),
                )
            },
        ))
    }
    b
}
fn choose_agent(m: &State, p: &Pal) -> El {
    let current = str_at(&m.team.member, "agentInstanceId");
    let mut opts = vec![];
    let mut hints = vec![];
    for a in items(&m.data["agents"])
        .iter()
        .filter(|a| harness_profile(a) || a["id"] == current)
    {
        let id = str_at(a, "id");
        let mut n = first(a, &["displayName", "name", "providerId"]).to_owned();
        if !harness_profile(a) {
            n.push_str(m.title(" · 旧配置，待迁移", " · Legacy configuration"))
        }
        opts.push((id.to_owned(), n));
        hints.push((
            str_at(a, "providerId").to_owned(),
            a["enabled"] != true || !harness_profile(a),
        ))
    }
    select_with(
        m,
        p,
        "member-agent",
        current,
        m.title("选择 Harness", "Choose a harness"),
        opts,
        hints,
        |s, k| {
            s.settings.team.member["agentInstanceId"] = json!(k);
            s.settings.team.member["permissionMode"] = Value::Null;
            change_connection(s, String::new())
        },
    )
    .h(36.)
}
fn choose_permission(m: &State, p: &Pal) -> Option<El> {
    let agent = instance(m, &m.team.member)?;
    let provider_id = str_at(agent, "providerId");
    let modes = items(&m.data["providers"])
        .iter()
        .find(|d| d["providerId"] == provider_id)
        .map(|d| items(&d["permissionModes"]))
        .unwrap_or_default();
    if modes.is_empty() {
        return None;
    }
    let current = str_at(&m.team.member, "permissionMode");
    let selected_val = if current.is_empty() {
        "__inherit_harness"
    } else {
        current
    };
    let locale = if m.english() { "en-US" } else { "zh-CN" };
    let mut opts = vec![(
        "__inherit_harness".to_owned(),
        m.title("沿用 Harness 默认权限", "Use harness defaults")
            .to_owned(),
    )];
    let mut hints = vec![(String::new(), false)];
    for mode in modes {
        let val = str_at(mode, "value");
        if val.is_empty() {
            continue;
        }
        let name = mode["name"][locale]
            .as_str()
            .or_else(|| mode["label"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(val);
        let desc = mode["description"][locale]
            .as_str()
            .or_else(|| mode["description"].as_str())
            .unwrap_or_default();
        opts.push((val.to_owned(), name.to_owned()));
        hints.push((desc.to_owned(), false));
    }
    Some(group(
        m,
        p,
        "permissionMode",
        m.title("Harness 权限", "Harness permissions"),
        select_with(
            m,
            p,
            "member-permission-mode",
            selected_val,
            m.title("沿用 Harness 默认权限", "Use harness defaults"),
            opts,
            hints,
            |s, val| {
                s.settings.team.member["permissionMode"] = if val == "__inherit_harness" {
                    Value::Null
                } else {
                    json!(val)
                };
            },
        )
        .h(36.),
        "",
    ))
}
fn choose_account(m: &State, p: &Pal) -> El {
    let v = &m.team.member;
    let mut opts = vec![];
    let mut hints = vec![];
    if let Some(a) = instance(m, v) {
        for c in items(&m.data["accounts"])
            .iter()
            .filter(|c| crate::native::compatible(a, c, false))
        {
            opts.push((str_at(c, "id").to_string(), str_at(c, "name").to_string()));
            hints.push((
                (if c["kind"] == "login" {
                    m.title(
                        "登录账号 · 自动获取模型",
                        "Login account · automatic models",
                    )
                } else {
                    str_at(c, "protocol")
                })
                .to_string(),
                false,
            ))
        }
    }
    let pick = select_with(
        m,
        p,
        "member-account",
        str_at(v, "connectionId"),
        m.title("选择供应商或账号", "Choose a provider or account"),
        opts,
        hints,
        change_connection,
    )
    .h(36.);
    let mut column = col().w_full().items_start().gap(8.).child(pick);
    if let Some(c) = connection(m, v) {
        let current = c["revision"].as_u64().unwrap_or_default();
        let pinned = v["connectionRevision"].as_u64().unwrap_or(current);
        column = column.child(muted(
            &format!(
                "{} v{pinned}",
                m.title("固定使用连接版本", "Pinned connection revision")
            ),
            p,
        ));
        if current != pinned {
            let id = str_at(c, "id").to_owned();
            column = column.child(btn(
                p,
                "latest-revision",
                &format!(
                    "{} v{current}",
                    m.title("改用最新版本", "Use latest revision")
                ),
                None,
                false,
                move |s, _| change_connection(s, id.clone()),
            ))
        }
    }
    column
}
fn choose_model(m: &State, p: &Pal) -> El {
    let opts = models(m)
        .iter()
        .map(|v| {
            (
                str_at(v, "id").to_owned(),
                first(v, &["displayName", "id"]).to_owned(),
            )
        })
        .collect();
    let hints = models(m)
        .iter()
        .map(|v| {
            let mut hint = str_at(v, "description").to_owned();
            if v["isDefault"] == true {
                hint = format!("{}  {hint}", m.title("默认", "Default"))
            }
            (hint, false)
        })
        .collect();
    let default = str_at(&m.team.models, "defaultModel");
    let hint = if default.is_empty() {
        m.title("例如 gpt-5-codex", "e.g. gpt-5-codex").to_owned()
    } else {
        format!(
            "{} {default}",
            m.title("留空使用默认模型", "Leave blank to use")
        )
    };
    let mut info = m
        .title(
            "留空则使用 Provider 默认模型",
            "Leave empty to use the provider default",
        )
        .to_string();
    let n = models(m).len();
    if m.team.model_request != 0 {
        info = m
            .title("正在获取可用模型…", "Loading available models…")
            .into()
    } else if !m.team.model_error.is_empty() {
        info = m.team.model_error.clone()
    } else if !value(m, "model").is_empty() && selected(m).is_none() {
        info = m
            .title(
                "当前为自定义模型标识，将按原值传给 CLI。",
                "This custom model ID will be passed to the CLI unchanged.",
            )
            .into()
    } else if let Some(w) = m.team.models["warning"].as_str() {
        info = w.to_owned()
    } else if m.team.models["source"] == "provider_api" {
        info = if m.english() {
            format!("{n} models from the API")
        } else {
            format!("已通过 API 获取 {n} 个模型")
        }
    } else if m.team.models["source"] == "provider_cli" {
        info = if m.english() {
            format!("{n} models from local CLI · {default}")
        } else {
            format!("已从本机 CLI 获取 {n} 个模型，默认模型为 {default}")
        }
    }
    let control = row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(flex(combo(
            m,
            p,
            &field_key(m, "model"),
            &hint,
            opts,
            hints,
        )))
        .child(
            btn(
                p,
                "refresh-model",
                "",
                Some(&g::REFRESH_CW),
                false,
                |s, _| load_models(s),
            )
            .size(36., 36.)
            .px(0.)
            .label(m.title("重新获取模型", "Refresh models"))
            .help(m.title("重新获取模型", "Refresh models"))
            .disabled(m.team.model_request != 0 || connection(m, &m.team.member).is_none()),
        );
    group(m, p, "model", m.title("模型", "Model"), control, &info)
}
fn choose_effort(m: &State, p: &Pal) -> El {
    let current = selected(m);
    let opts = current
        .map(|v| items(&v["reasoningEfforts"]))
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .map(|v| (v.to_string(), v.to_string()))
        .collect();
    let hint = if let Some(v) = current {
        format!(
            "{} {}",
            first(v, &["displayName", "id"]),
            m.title(
                "建议的推理深度，可输入自定义值",
                "suggested reasoning effort, or enter a custom value"
            )
        )
    } else {
        m.title(
            "选择模型后显示建议值，也可直接输入自定义值",
            "Select a model for suggestions, or enter a custom value.",
        )
        .to_owned()
    };
    group(
        m,
        p,
        "reasoning",
        m.title("推理深度", "Reasoning effort"),
        combo(
            m,
            p,
            &field_key(m, "reasoningEffort"),
            m.title("使用模型默认值", "Use model default"),
            opts,
            vec![],
        ),
        &hint,
    )
}
fn task_types(m: &State, p: &Pal) -> El {
    let types = items(&m.team.member["allowedTaskTypes"]);
    let mut buttons = row().w_full().gap(8.).flex_wrap().center_y();
    for &(k, zh, en) in TASKS {
        let active = types.iter().any(|v| v == k);
        buttons = buttons.child(
            row()
                .key(format!("pref-task-type-{k}"))
                .h(32.)
                .px(12.)
                .center()
                .radius(8.)
                .focusable(true)
                .fill(if active { p.hover } else { p.layer1 })
                .border(1., if active { p.border } else { p.border_muted })
                .hover_border(p.border)
                .child(label(
                    m.title(zh, en),
                    REGULAR,
                    if active { p.text } else { p.faint },
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    toggle(&mut s.settings, "allowedTaskTypes", k, active)
                }),
        )
    }
    for (i, t) in types
        .iter()
        .filter_map(Value::as_str)
        .filter(|v| !TASKS.iter().any(|x| x.0 == *v))
        .enumerate()
    {
        buttons = buttons.child(token(m, p, "allowedTaskTypes", i, t))
    }
    let new = field(
        m,
        p,
        "allowedTaskTypes",
        m.title("自定义任务类型，回车添加", "Custom task type, press Enter"),
    )
    .h(32.)
    .w(195.);
    group(
        m,
        p,
        "tasks",
        m.title("可承接任务类型", "Task types"),
        buttons.child(new),
        "",
    )
}
fn basic(m: &State, p: &Pal, narrow: bool) -> El {
    let name = group(
        m,
        p,
        "displayName",
        m.title("成员名称", "Member name"),
        field(
            m,
            p,
            &field_key(m, "displayName"),
            m.title("例如 阿柯", "e.g. Alex"),
        ),
        "",
    );
    let agent = group(m, p, "agent", "Harness", choose_agent(m, p), "");
    let account = group(
        m,
        p,
        "account",
        m.title("供应商 / 登录账号", "Provider / login account"),
        choose_account(m, p),
        "",
    );
    let limit = group(
        m,
        p,
        "cap",
        m.title("最大并发任务", "Max concurrent tasks"),
        field(
            m,
            p,
            &field_key(m, "maxConcurrentTasks"),
            m.title("不限", "Unlimited"),
        ),
        "",
    );
    let enabled = row()
        .w_full()
        .gap(12.)
        .center_y()
        .border(1., p.border_muted)
        .px(14.)
        .py(12.)
        .radius(8.)
        .child(flex(
            col()
                .w_full()
                .gap(3.)
                .child(label(
                    m.title("启用成员", "Enable member"),
                    REGULAR,
                    p.muted,
                ))
                .child(
                    muted(
                        m.title(
                            "禁用成员不会被主 Agent 委派",
                            "Disabled members will not receive delegated tasks.",
                        ),
                        p,
                    )
                    .font(REGULAR),
                ),
        ))
        .child(switch(
            p,
            "member-enabled",
            m.title("启用成员", "Enable member"),
            m.team.member["enabled"] == true,
            |s, on| s.settings.team.member["enabled"] = json!(on),
        ));
    let description = group(
        m,
        p,
        "desc",
        m.title("角色描述", "Role description"),
        multiline(
            m,
            p,
            &field_key(m, "description"),
            m.title(
                "这个角色负责什么、不负责什么",
                "What is in and out of scope for this role?",
            ),
        ),
        "",
    );
    let id = str_at(&m.team.role, "permissionPolicyId");
    let mut opts = vec![];
    let mut hints = vec![];
    if !items(&m.data["policies"]).iter().any(|v| v["id"] == id) {
        opts.push((id.to_owned(), id.to_owned()));
        hints.push((id.to_owned(), false))
    }
    for v in items(&m.data["policies"]) {
        opts.push((
            str_at(v, "id").to_owned(),
            first(v, &["name", "id"]).to_owned(),
        ));
        hints.push((str_at(v, "id").to_owned(), false))
    }
    let policy = group(
        m,
        p,
        "policy",
        m.title("权限策略", "Permission policy"),
        select_with(m, p, "member-policy", id, "—", opts, hints, |s, v| {
            s.settings.team.role["permissionPolicyId"] = json!(v)
        }),
        m.title(
            "该角色执行命令时使用的权限策略，可在设置页管理",
            "The permission policy used by this role for commands.",
        ),
    );
    let mut form = col()
        .w_full()
        .gap(20.)
        .child(columns(narrow, name, agent));
    if let Some(perm) = choose_permission(m, p) {
        form = form.child(if narrow {
            perm
        } else {
            columns(false, perm, el())
        });
    }
    form.child(columns(narrow, account, choose_model(m, p)))
        .child(columns(narrow, choose_effort(m, p), limit))
        .child(if narrow {
            enabled
        } else {
            columns(false, enabled, el())
        })
        .child(task_types(m, p))
        .child(description)
        .child(policy)
}

fn token(m: &State, p: &Pal, key: &'static str, i: usize, t: &str) -> El {
    let txt = t.to_string();
    row()
        .h(29.)
        .gap(4.)
        .pl(8.)
        .pr(3.)
        .center_y()
        .radius(6.)
        .fill(p.hover)
        .child(label(t, SMALL, p.text))
        .child(
            icbutton(
                p,
                &format!("delete-{key}-{i}"),
                m.title("移除", "Remove"),
                &g::X,
                move |s, _| toggle(&mut s.settings, key, &txt, true),
            )
            .size(19., 19.),
        )
}
fn tags(m: &State, p: &Pal, k: &'static str, name: &str, hint: &str) -> El {
    let mut list = row()
        .w_full()
        .padding(6.)
        .gap(6.)
        .flex_wrap()
        .center_y()
        .min_h(38.)
        .border(1., p.border)
        .radius(7.)
        .fill(p.layer1);
    for (i, t) in items(&m.team.role[k])
        .iter()
        .filter_map(Value::as_str)
        .enumerate()
    {
        list = list.child(token(m, p, k, i, t))
    }
    list = list.child(
        field(m, p, k, hint)
            .min_w(180.)
            .h(28.)
            .px(3.)
            .grow(1.)
            .border(0., p.border),
    );
    group(m, p, k, name, list, "")
}
fn strengths(m: &State, p: &Pal, narrow: bool) -> El {
    let mut out = col().w_full().gap(12.).child(
        row()
            .w_full()
            .center_y()
            .gap(10.)
            .child(flex(
                col()
                    .w_full()
                    .gap(3.)
                    .child(label(m.title("擅长领域", "Strengths"), REGULAR, p.muted))
                    .child(muted(
                        m.title(
                            "自由输入领域并用 1–5 分标注",
                            "Enter an area and rate it from 1 to 5",
                        ),
                        p,
                    )),
            ))
            .child(btn(
                p,
                "add-area",
                m.title("添加领域", "Add area"),
                Some(&g::PLUS),
                false,
                |s, tx| {
                    let key = uuid("strength");
                    tx.focus(format!("pref-field-{key}"), false);
                    s.settings.team.scores.push((key, 3))
                },
            )),
    );
    for (i, (key, score)) in m.team.scores.iter().enumerate() {
        let mut dots = row().gap(4.).center_y();
        for n in 1..=5 {
            let c = if n <= *score {
                p.info
            } else {
                p.text.alpha(0.14)
            };
            dots = dots.child(
                row()
                    .key(format!("pref-strength-{i}-{n}"))
                    .size(17., 24.)
                    .center()
                    .focusable(true)
                    .label(format!("{n}/5"))
                    .help(format!("{n}/5"))
                    .child(
                        el().size(12., 12.)
                            .radius(6.)
                            .fill(c)
                            .hover(p.info.alpha(0.65)),
                    )
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        if let Some(v) = s.settings.team.scores.get_mut(i) {
                            v.1 = n
                        }
                    }),
            )
        }
        let options = [
            ("代码生成", "Coding"),
            ("重构", "Refactor"),
            ("代码审查", "Review"),
            ("测试", "Testing"),
            ("文档", "Docs"),
            ("调试", "Debug"),
            ("任务规划", "Planning"),
            ("调研", "Research"),
        ]
        .into_iter()
        .map(|(zh, en)| {
            let v = m.title(zh, en).to_owned();
            (v.clone(), v)
        })
        .collect();
        let area = combo(
            m,
            p,
            key,
            m.title("输入或选择领域", "Enter or select area"),
            options,
            vec![],
        );
        let controls = row().gap(10.).center_y().child(dots).child(icbutton(
            p,
            &format!("remove-strength-{i}"),
            m.title("移除", "Remove"),
            &g::TRASH_2,
            move |s, _| {
                let m = &mut s.settings;
                if i < m.team.scores.len() {
                    let (k, _) = m.team.scores.remove(i);
                    m.fields.remove(&k);
                }
            },
        ));
        let line = if narrow {
            col().w_full().gap(4.).child(area)
        } else {
            row().center_y().w_full().gap(10.).child(flex(area))
        };
        out = out.child(line.key(format!("strength-row-{key}")).child(controls))
    }
    if m.team.scores.is_empty() {
        out = out.child(
            row()
                .w_full()
                .py(16.)
                .center()
                .radius(12.)
                .border(1., p.border)
                .border_dash(4., 3.)
                .child(label(m.title("无", "None"), REGULAR, p.faint)),
        )
    }
    out
}
fn role_tab(m: &State, p: &Pal, narrow: bool) -> El {
    let name = group(
        m,
        p,
        "role-name",
        m.title("角色名称", "Role name"),
        field(
            m,
            p,
            &field_key(m, "name"),
            m.title("例如 队长", "e.g. Team lead"),
        ),
        "",
    );
    col()
        .w_full()
        .gap(20.)
        .child(if narrow {
            name
        } else {
            columns(false, name, el())
        })
        .child(tags(
            m,
            p,
            "responsibilities",
            m.title("职责", "Responsibilities"),
            m.title("例如 拆解目标，回车添加", "e.g. Plan goals, press Enter"),
        ))
        .child(strengths(m, p, narrow))
        .child(tags(
            m,
            p,
            "limitations",
            m.title("限制", "Limitations"),
            m.title(
                "例如 不执行数据库迁移，回车添加",
                "e.g. No migrations, press Enter",
            ),
        ))
        .child(group(
            m,
            p,
            "instructions",
            m.title("系统提示词", "System instructions"),
            multiline(
                m,
                p,
                &field_key(m, "systemInstructions"),
                m.title(
                    "注入到该成员会话的额外指令，可选",
                    "Optional instructions for this member's conversations",
                ),
            )
            .min_h(124.),
            "",
        ))
}
pub(super) fn editor(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let mut tabs = row().w_full().gap(24.).center_y();
    for (key, title) in [
        ("basic", m.title("基本", "Basic")),
        ("role", m.title("角色", "Role")),
    ] {
        let selected = m.team.tab == key;
        let tab = underline(
            p,
            "member",
            key,
            title,
            None,
            selected,
            p.info,
            move |s, tx| {
                s.settings.team.tab = key.into();
                tx.scroll_into_view(format!("pref-member-{key}"))
            },
        )
        .px(4.)
        .pb(12.)
        .on_key(move |s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
            let next = match ev.key {
                Key::Home => "basic",
                Key::End => "role",
                Key::Left | Key::Right => {
                    if key == "role" {
                        "basic"
                    } else {
                        "role"
                    }
                }
                _ => return false,
            };
            s.settings.team.tab = next.into();
            tx.focus(format!("pref-member-{next}"), false);
            true
        });
        tabs = tabs.child(tab)
    }
    let narrow = size.0 < 640.;
    let content = if m.team.tab == "role" {
        role_tab(m, p, narrow)
    } else {
        basic(m, p, narrow)
    };
    let body = col()
        .w_full()
        .disabled(m.busy)
        .child(tabs)
        .child(rule(p))
        .child(content.key(format!("member-view-{}", m.team.tab)).mt(24.));
    let footer = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(space())
        .child(btn(p, "cancel", m.title("取消", "Cancel"), None, false, dismiss).disabled(m.busy))
        .child(primary(
            p,
            "save-member",
            m.title("保存", "Save"),
            None,
            m.busy,
            submit,
        ));
    dialog(
        s,
        p,
        size,
        672.,
        "team-member",
        if m.team.index.is_some() {
            m.title("编辑成员", "Edit member")
        } else {
            m.title("添加成员", "Add member")
        },
        "",
        body,
        footer,
        dismiss,
    )
}
