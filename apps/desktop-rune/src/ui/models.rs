use super::*;

pub(crate) struct State {
    pub open: bool,
    pub loading: bool,
    pub generation: u64,
    pub data: Value,
    accounts: bool,
    search: TextEdit,
    cursor: Option<usize>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            loading: false,
            generation: 0,
            data: Value::Null,
            accounts: false,
            search: TextEdit::new(""),
            cursor: None,
        }
    }
}
const ENTER: &[rune::Beat] = &[
    rune::Beat::new(0.)
        .opacity(0.)
        .translate(0., 8.)
        .scale(0.955),
    rune::Beat::new(0.22).easing(motion::OUT),
];
pub(super) fn context(s: &Desktop) -> (&str, &str) {
    if let Some(project) = s.new_project.as_deref() {
        return (project, &s.new_agent);
    }
    s.current()
        .map(|c| (str_at(c, "projectId"), str_at(c, "agentInstanceId")))
        .unwrap_or_default()
}
pub(crate) fn saving(s: &Desktop) -> bool {
    s.requests.values().any(|r| {
        r.epoch == s.epoch && matches!(r.action, Action::ConfigureModel | Action::ConfigureOptions)
    })
}
fn pending(s: &Desktop) -> bool {
    let v = &s.draft.selection;
    let (project, agent) = context(s);
    v.is_object() && v["projectId"] == project && v["agentInstanceId"] == agent
}
pub(super) fn selected(s: &Desktop) -> &Value {
    if pending(s) {
        &s.draft.selection
    } else {
        s.current().unwrap_or(&Value::Null)
    }
}
pub(super) fn same(a: &Value, b: &Value) -> bool {
    str_at(a, "connectionId") == str_at(b, "connectionId")
        && (str_at(a, "connectionId").is_empty()
            || a["connectionRevision"] == b["connectionRevision"]
            || a["connectionRevision"].is_null()
            || b["connectionRevision"].is_null())
}
fn effort_label(v: &str) -> &str {
    match v {
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" | "extra_high" => "Extra High",
        "max" => "Max",
        "ultra" => "Ultra",
        "none" => "None",
        "auto" => "Auto",
        other => other,
    }
}
fn default_effort(m: &Value) -> &str {
    m["defaultReasoningEffort"]
        .as_str()
        .or_else(|| m["reasoningEfforts"][0].as_str())
        .unwrap_or_default()
}
pub(super) fn current_model(s: &Desktop) -> Option<&Value> {
    let data = &s.models.data;
    let choice = selected(s);
    if !same(choice, data) {
        return None;
    }
    let id = str_at(choice, "model");
    items(&data["models"]).iter().find(|m| {
        if id.is_empty() {
            m["id"] == data["defaultModel"]
        } else {
            m["id"] == id
        }
    })
}
fn is_antigravity(s: &Desktop) -> bool {
    if s.models.data["providerId"] == "antigravity" {
        return true;
    }
    let (_, agent_id) = context(s);
    items(&s.catalog["agents"])
        .iter()
        .any(|a| a["id"] == agent_id && a["providerId"] == "antigravity")
}
fn effort<'a>(s: &'a Desktop, m: &'a Value) -> &'a str {
    let choice = selected(s);
    if is_antigravity(s) {
        if choice["antigravityEffortMode"] == "native" {
            return "";
        }
        return str_at(choice, "reasoningEffort");
    }
    let value = str_at(choice, "reasoningEffort");
    if value.is_empty() {
        default_effort(m)
    } else {
        value
    }
}
pub(super) fn load(s: &mut Desktop, target: Option<Value>, switching: bool) {
    load_with(s, target, switching, false, false);
}
pub(super) fn load_accounts(s: &mut Desktop, target: Option<Value>) {
    load_with(s, target, false, false, true);
}
fn load_with(
    s: &mut Desktop,
    target: Option<Value>,
    switching: bool,
    refresh: bool,
    accounts_only: bool,
) {
    let (project, agent) = context(s);
    let mut input = json!({"projectId":project,"agentInstanceId":agent,"target":target});
    if refresh {
        input["refresh"] = json!(true);
    }
    if accounts_only {
        input["accountsOnly"] = json!(true);
    }
    s.models.generation += 1;
    s.models.loading = true;
    s.models.accounts = false;
    s.models.search = TextEdit::new("");
    s.models.cursor = None;
    s.command(
        Action::Models(s.models.generation, switching),
        "models",
        input,
    );
}
pub(super) fn open(s: &mut Desktop, tx: &mut Tx) {
    if s.models.open {
        return dismiss(s, tx);
    }
    if s.team() {
        s.navigate("session", "");
        return;
    }
    if s.sending() || s.creating() {
        return;
    }
    let (project, agent) = context(s);
    if project.is_empty() || agent.is_empty() {
        s.error = "请先选择项目和 Harness。".into();
        return;
    }
    let agent = agent.to_owned();
    s.picker = None;
    s.references.close();
    s.models.open = true;
    let target = pending(s).then(|| s.draft.selection.clone());
    let expected = target
        .as_ref()
        .unwrap_or_else(|| s.current().unwrap_or(&Value::Null));
    let cached_ready = s.models.data["agentInstanceId"] == agent
        && s.models.data["accountsOnly"] != true
        && same(expected, &s.models.data)
        && s.models.data["error"].is_null()
        && !items(&s.models.data["models"]).is_empty();
    if !cached_ready {
        load(s, target, false);
    } else {
        s.models.accounts = false;
        s.models.search = TextEdit::new("");
        s.models.cursor = None;
    }
    tx.focus("model-search", false);
    if !s.reduce_motion {
        tx.animated()
    }
}
pub(crate) fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    s.models.open = false;
    s.models.accounts = false;
    s.models.loading = false;
    s.models.generation += 1;
    s.models.search = TextEdit::new("");
    tx.focus("prompt", false);
}
pub(crate) fn loaded(s: &mut Desktop, data: Value, switching: bool) {
    s.models.data = data;
    if switching {
        if s.models.data["error"].is_string() || items(&s.models.data["models"]).is_empty() {
            s.error = s.models.data["error"]
                .as_str()
                .unwrap_or("请在供应商设置中保存并启用一个模型。")
                .to_owned();
            return;
        }
        s.error.clear();
        if s.current().is_some_and(|c| same(c, &s.models.data)) {
            s.draft.selection = Value::Null;
        } else if let Some(m) = items(&s.models.data["models"])
            .iter()
            .find(|m| m["id"] == s.models.data["defaultModel"])
            .or_else(|| items(&s.models.data["models"]).first())
            .cloned()
        {
            let initial_effort = if is_antigravity(s) {
                ""
            } else {
                default_effort(&m)
            };
            choose(s, &m, initial_effort)
        }
    }
}
fn choose(s: &mut Desktop, model: &Value, effort: &str) {
    if saving(s) || s.models.loading {
        return;
    }
    let data = &s.models.data;
    let (project, agent) = context(s);
    let mut choice = json!({"agentInstanceId":agent,"projectId":project,"model":model["id"],
        "displayName":model["displayName"],"reasoningEffort":effort,
        "connectionId":data["connectionId"],"connectionRevision":data["connectionRevision"],
        "sourceConnectionId":data["sourceConnectionId"],"sourceConnectionRevision":data["sourceConnectionRevision"]});
    if is_antigravity(s) {
        choice["antigravityEffortMode"] = json!(if effort.is_empty() {
            "native"
        } else {
            "explicit"
        });
    }
    let defer = s.new_project.is_some()
        || s.busy()
        || pending(s)
        || s.current().is_some_and(|c| {
            !same(c, data)
                || matches!(
                    str_at(c, "status"),
                    "running" | "waiting_input" | "waiting_approval"
                )
        });
    if defer {
        s.draft.selection = choice;
    } else {
        let input = json!({"projectId":project,"selection":choice});
        s.command(Action::ConfigureModel, "configureModel", input);
    }
}
pub(super) fn trigger(s: &Desktop, p: &Pal, width: i32) -> El {
    let choice = selected(s);
    let m = current_model(s);
    let name = m
        .map(|v| str_at(v, "displayName"))
        .or_else(|| choice["displayName"].as_str())
        .or_else(|| choice["model"].as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("选择模型");
    let level = effort_label(
        m.map(|v| effort(s, v))
            .unwrap_or_else(|| str_at(choice, "reasoningEffort")),
    );
    let active = s.models.open;
    let title = name.to_owned();
    let tip = if level.is_empty() {
        title.clone()
    } else {
        format!("{title} · {level}")
    };
    let mut b = tactile(
        row()
            .key("model")
            .role("button")
            .focusable(true)
            .expanded(active)
            .label(format!("选择模型 · {tip}"))
            .help(tip)
            .h(28.)
            .center_y()
            .gap(5.)
            .px(6.)
            .radius(8.)
            .min_w(if width <= 380 { 64. } else { 30. })
            .max_w(if width <= 640 {
                (width as f32 * 0.42).max(32.)
            } else {
                270.
            })
            .shrink()
            .hover(p.hover)
            .border(
                1.,
                if active {
                    p.info.alpha(0.5)
                } else {
                    Color::TRANSPARENT
                },
            )
            .fill(if active {
                p.info.alpha(0.07)
            } else {
                Color::TRANSPARENT
            }),
    )
    .child(icon(&g::BOX, 15.).color(p.muted));
    if width >= 330 {
        b = b.child(label(&title, NAV, p.text));
        if !level.is_empty() && (s.new_project.is_some() || width > 380) {
            b = b
                .child(el().size(3., 3.).radius(1.5).fill(p.faint.alpha(0.58)))
                .child(label(
                    level,
                    SMALL,
                    if active { p.info } else { p.muted },
                ));
        }
        b = b.child(
            icon(
                if active {
                    &g::CHEVRON_UP
                } else {
                    &g::CHEVRON_DOWN
                },
                12.,
            )
            .color(if active { p.info } else { p.faint }),
        );
    }
    b.on_press(open)
}
fn results(s: &Desktop) -> Vec<&Value> {
    let query = s.models.search.text.trim().to_lowercase();
    let key = if s.models.accounts {
        "accounts"
    } else {
        "models"
    };
    items(&s.models.data[key])
        .iter()
        .filter(|m| {
            query.is_empty()
                || ["id", "displayName", "name"]
                    .iter()
                    .any(|k| str_at(m, k).to_lowercase().contains(&query))
        })
        .collect()
}
fn pick(s: &mut Desktop, v: &Value, tx: &mut Tx) {
    if saving(s) || s.models.loading {
        return;
    }
    if s.models.accounts {
        s.models.accounts = false;
        s.models.cursor = None;
        s.models.search = TextEdit::new("");
        if !same(v, &s.models.data) {
            load(s, Some(v.clone()), true)
        }
        tx.focus("model-search", false);
    } else {
        if is_antigravity(s) {
            if current_model(s).is_none_or(|m| m["id"] != v["id"]) {
                choose(s, v, "");
            }
        } else {
            choose(s, v, default_effort(v));
        }
        tx.focus("model-search", false);
    }
}
fn submit(s: &mut Desktop, tx: &mut Tx) {
    if let Some(v) = results(s)
        .get(s.models.cursor.unwrap_or(0))
        .copied()
        .cloned()
    {
        pick(s, &v, tx)
    }
}
fn step(s: &mut Desktop, down: bool, tx: &mut Tx) {
    let n = results(s).len();
    if n == 0 {
        return;
    }
    let i = match (s.models.cursor, down) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    s.models.cursor = Some(i);
    tx.scroll_into_view(format!("model-row-{i}"))
}
fn search_field(s: &Desktop, p: &Pal, bg: Color) -> El {
    let input = opencode_ui::style::field(&s.models.search, NAV)
        .key("model-search")
        .label("搜索模型或账号")
        .single_line()
        .spellcheck(false)
        .placeholder(
            if s.models.accounts {
                "搜索账号"
            } else {
                "搜索模型"
            },
            p.faint.alpha(0.78),
        )
        .selection_style(p.field_selection)
        .color(p.text)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .on_edit(|s: &mut Desktop| {
            s.models.cursor = None;
            &mut s.models.search
        })
        .on_submit(submit)
        .on_input_key(|s: &mut Desktop, ev, tx| {
            match ev.key {
                Key::Escape => dismiss(s, tx),
                Key::Up => step(s, false, tx),
                Key::Down => step(s, true, tx),
                _ => return false,
            }
            true
        });
    row()
        .w_full()
        .h(40.)
        .fill(bg)
        .center_y()
        .px(14.)
        .gap(9.)
        .child(icon(&g::SEARCH, 14.).color(p.info))
        .child(input)
        .child(
            row()
                .h(18.)
                .px(4.)
                .center_y()
                .radius(4.)
                .border(1., p.border)
                .child(label("ESC", META, p.faint.alpha(0.8)))
                .role("button")
                .label("关闭模型选择")
                .on_press(dismiss),
        )
}
fn connection(s: &Desktop, p: &Pal) -> El {
    let data = &s.models.data;
    let item = items(&data["accounts"])
        .iter()
        .find(|c| same(c, data))
        .unwrap_or(&Value::Null);
    let name = if item["name"].is_string() {
        str_at(item, "name")
    } else {
        "选择账号或连接"
    };
    let toggle = tactile(
        row()
            .key("model-connection")
            .w_full()
            .role("button")
            .focusable(true)
            .label(name.to_owned())
            .h(34.)
            .center_y()
            .gap(8.)
            .px(9.)
            .radius(8.)
            .fill(p.text.alpha(0.035))
            .hover(p.hover),
    )
    .child(icon(&g::SERVER, 14.).color(p.faint))
    .child(label(name, NAV, p.muted).grow(1.))
    .child(chevron(p, s.models.accounts))
    .child(label(str_at(item, "kind"), SMALL, p.faint.alpha(0.8)))
    .on_press(|s: &mut Desktop, tx: &mut Tx| {
        if saving(s) || s.models.loading {
            return;
        }
        s.models.accounts = !s.models.accounts;
        s.models.cursor = None;
        s.models.search = TextEdit::new("");
        tx.focus("model-search", false);
        if !s.reduce_motion {
            tx.animated()
        }
    });
    col().w_full().h(50.).px(10.).pt(8.).child(toggle)
}
fn list(s: &Desktop, p: &Pal, hits: &[&Value], height: f32) -> El {
    let accounts = s.models.accounts;
    let err = str_at(&s.models.data, "error");
    let warning = str_at(&s.models.data, "warning");
    let native_default = str_at(&s.models.data, "connectionId").is_empty();
    let active = current_model(s);
    let mut list = col().w_full().px(6.).pt(5.).pb(5.);
    if hits.is_empty() || s.models.loading {
        let msg = if s.models.loading {
            "正在读取原生工具返回的模型列表…"
        } else if !err.is_empty() && !accounts {
            err
        } else if !warning.is_empty() && !accounts {
            warning
        } else if accounts || !s.models.search.text.is_empty() {
            "没有匹配的结果"
        } else {
            "暂无可用模型，请在供应商设置中启用"
        };
        list = list.child(
            row()
                .w_full()
                .h(38.)
                .px(8.)
                .center_y()
                .child(label(msg, SMALL, p.faint).help(msg.to_owned())),
        );
        if !s.models.loading
            && !accounts
            && (!err.is_empty() || (native_default && s.models.search.text.is_empty()))
        {
            list = list.child(
                row()
                    .h(30.)
                    .px(9.)
                    .role("button")
                    .label("重新读取模型")
                    .center_y()
                    .child(label("重新读取", SMALL, p.info))
                    .on_press(|s: &mut Desktop, _: &mut Tx| {
                        load_with(
                            s,
                            Some(s.models.data.clone()),
                            !same(selected(s), &s.models.data),
                            true,
                            false,
                        )
                    }),
            )
        }
    } else {
        for (i, &v) in hits.iter().enumerate() {
            let selected = if accounts {
                same(v, &s.models.data)
            } else {
                active.is_some_and(|m| m["id"] == v["id"])
            };
            let name = str_at(v, if accounts { "name" } else { "displayName" });
            let lead = if accounts {
                icon(&g::SERVER, 14.).color(p.faint)
            } else {
                logo(s, p, &s.models.data, 13.)
            };
            let mut b = row()
                .key(format!("model-row-{i}"))
                .role("option")
                .focusable(true)
                .label(name.to_owned())
                .w_full()
                .h(38.)
                .gap(8.)
                .px(10.)
                .center_y()
                .radius(8.)
                .fill(if selected {
                    p.info.alpha(if p.dark { 0.16 } else { 0.09 })
                } else if s.models.cursor == Some(i) {
                    p.hover
                } else {
                    Color::TRANSPARENT
                })
                .hover(if selected {
                    p.info.alpha(0.12)
                } else {
                    p.hover
                })
                .hover_motion(ease(0.12), ease(0.15));
            if selected {
                b = b.child(
                    el().key("active")
                        .absolute(0., 11.)
                        .size(2.5, 16.)
                        .radius(1.25)
                        .fill(p.info)
                        .inert(),
                )
            }
            b = b
                .child(
                    el().key("icon")
                        .size(24., 24.)
                        .center()
                        .fill(p.text.alpha(0.035))
                        .border(1., p.border_muted)
                        .radius(6.)
                        .child(lead),
                )
                .child(
                    label(
                        name,
                        TextStyle::new(13., if selected { 550. } else { 430. }).lh(20.),
                        if selected { p.text } else { p.muted },
                    )
                    .key("name")
                    .grow(1.),
                );
            if accounts {
                let kind = if v["relay"] == true {
                    "账号中转"
                } else {
                    str_at(v, "kind")
                };
                b = b.child(label(kind, SMALL, p.faint))
            } else {
                b = b.help(str_at(v, "id").to_owned())
            }
            if selected {
                b = b.child(icon(&g::CHECK, 14.).key("check").color(p.info))
            }
            let option = v.clone();
            list = list.child(b.on_press(move |s: &mut Desktop, tx: &mut Tx| pick(s, &option, tx)));
        }
    }
    opencode_ui::dialog::compact_listbox_scroll::<Desktop>(
        if accounts {
            "connection-options"
        } else {
            "model-options"
        },
        if accounts {
            "可用连接"
        } else {
            "可用模型"
        },
        p,
        height,
        list,
    )
}
fn strengths(s: &Desktop, p: &Pal, m: &Value, width: f32) -> El {
    let agy = is_antigravity(s);
    let mut levels: Vec<String> = Vec::new();
    if agy {
        levels.push(String::new());
    }
    for value in items(&m["reasoningEfforts"]) {
        if let Some(id) = value.as_str() {
            levels.push(id.to_owned());
        }
    }
    let active = effort(s, m);
    let mut track = row()
        .w_full()
        .h(32.)
        .padding(3.)
        .gap(1.)
        .radius(9.)
        .border(1., p.border)
        .center_y();
    for id in &levels {
        let label_text = if id.is_empty() {
            "原生默认"
        } else {
            effort_label(id)
        };
        let selected = id.as_str() == active;
        let item = m.clone();
        let id_owned = id.clone();
        let weight = if label_text.len() >= 9 { 1.45 } else { 1. };
        let size = if levels.len() >= 6 || width < 310. {
            10.
        } else {
            11.5
        };
        let control = row()
            .key(format!("effort-{id}"))
            .role("button")
            .label(label_text.to_owned())
            .focusable(true)
            .w(0.)
            .grow(weight)
            .min_w(0.)
            .h(24.)
            .center()
            .radius(6.)
            .fill(if selected {
                p.info.alpha(0.13)
            } else {
                Color::TRANSPARENT
            })
            .border(
                1.,
                if selected {
                    p.info.alpha(0.4)
                } else {
                    Color::TRANSPARENT
                },
            )
            .hover(p.hover)
            .help(label_text.to_owned())
            .child(label(
                label_text,
                TextStyle::new(size, 450.).lh(17.),
                if selected { p.text } else { p.faint.alpha(0.8) },
            ))
            .on_press(move |s: &mut Desktop, _: &mut Tx| choose(s, &item, &id_owned));
        track = track.child(tactile(control))
    }
    col()
        .key("efforts")
        .w_full()
        .h(72.)
        .px(12.)
        .pt(9.)
        .gap(5.)
        .child(label("推理强度", SMALL, p.faint.alpha(0.8)))
        .child(track)
}
pub(super) fn dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let bg = if p.dark {
        p.layer2
    } else {
        Color::srgb(0xf5f6f8)
    };
    let hits = results(s);
    let width = (w - 24.).clamp(140., 332.);
    let [x, y, aw, ah] =
        rune::memo::layout("model").unwrap_or([w * 0.5, h - 48., width * 0.5, 28.]);
    let left = (x + aw - width).clamp(12., (w - width - 12.).max(12.));
    let below = h - y - ah;
    let above = y >= 200. || y >= below;
    let available = (if above { y } else { below }) - 24.;
    let model = current_model(s)
        .filter(|m| !s.models.accounts && !items(&m["reasoningEfforts"]).is_empty());
    let overhead = if model.is_some() { 203. } else { 130. };
    let height = (hits.len().max(2) as f32 * 38. + 10.)
        .min(252.)
        .min(available - overhead)
        .max(40.);
    let total = overhead + height;
    let top = if above { y - total - 12. } else { y + ah + 12. };
    let top = top.clamp(8., (h - total - 8.).max(8.));
    let divider = || rune::hairline(p.border_muted).w_full();
    let count = if s.models.loading {
        "读取中…".to_owned()
    } else if saving(s) {
        "正在保存…".to_owned()
    } else if s.models.accounts {
        format!("{} 个可用连接", hits.len())
    } else if !str_at(&s.models.data, "error").is_empty()
        && items(&s.models.data["models"]).is_empty()
    {
        "模型列表未读到".to_owned()
    } else if s.models.data["source"] == "builtin" {
        format!(
            "{} 个内置别名（未验证可用性）",
            items(&s.models.data["models"]).len()
        )
    } else {
        format!("{} 个可用模型", items(&s.models.data["models"]).len())
    };
    let footer = row()
        .w_full()
        .h(36.)
        .px(14.)
        .center_y()
        .fill(bg)
        .child(label(&count, SMALL, p.faint.alpha(0.86)).grow(1.))
        .children(
            (!s.models.accounts && !s.models.loading && !saving(s)).then(|| {
                row()
                    .key("refresh-models")
                    .role("button")
                    .label("刷新模型列表")
                    .help("刷新模型列表")
                    .focusable(true)
                    .size(26., 26.)
                    .center()
                    .radius(6.)
                    .hover(p.hover)
                    .child(icon(&g::REFRESH_CW, 12.).color(p.muted))
                    .on_press(|s: &mut Desktop, _: &mut Tx| {
                        load_with(
                            s,
                            Some(s.models.data.clone()),
                            !same(selected(s), &s.models.data),
                            true,
                            false,
                        )
                    })
            }),
        )
        .child(
            tactile(
                row()
                    .key("manage-models")
                    .role("button")
                    .focusable(true)
                    .label("管理模型")
                    .center_y()
                    .h(28.)
                    .gap(4.)
                    .child(label("管理模型", SMALL, p.muted))
                    .child(icon(&g::ARROW_UP_RIGHT, 12.).color(p.muted)),
            )
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                dismiss(s, tx);
                s.navigate("accounts", "")
            }),
        );
    let mut sheet = col()
        .key("model-dialog")
        .role("dialog")
        .label("模型设置")
        .w(width)
        .absolute(left, top)
        .radius(14.)
        .fill(p.layer1)
        .border(1., p.border)
        .box_shadow(shadow(p, 15., 42., 0.16, 0.46))
        .clip_soft(0.)
        .child(search_field(s, p, bg))
        .child(divider())
        .child(connection(s, p))
        .child(divider())
        .child(list(s, p, &hits, height))
        .child(divider());
    if let Some(m) = model {
        sheet = sheet.child(strengths(s, p, m, width)).child(divider())
    }
    sheet = sheet.child(footer).modal_tx(true, dismiss);
    if !s.reduce_motion {
        sheet = sheet.sequence(Sequence::new(ENTER).release())
    }
    [
        el().key("close-models")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(dismiss),
        sheet,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> Value {
        json!({"agentInstanceId":"a","providerId":"codex","defaultModel":"one","accounts":[{"name":"Codex","kind":"原生默认"}],
        "models":[{"id":"one","displayName":"First","reasoningEfforts":["low"]},
        {"id":"two","displayName":"Second","reasoningEfforts":["low","xhigh","max"],"defaultReasoningEffort":"xhigh"}]})
    }
    fn app() -> (Desktop, std::sync::mpsc::Receiver<Value>) {
        let mut s = Desktop::from_initial(
            json!({"sessionId":"s","catalog":{"projects":[{"id":"p","name":"P",
            "sessions":[{"id":"s","projectId":"p","agentInstanceId":"a","model":"one","reasoningEffort":"low","status":"idle"}]}],
            "agents":[{"id":"a","enabled":true,"providerId":"codex","displayName":"Codex"}]}}),
            false,
        );
        let (scheduler, rx) = Scheduler::mock();
        s.link = Some(scheduler);
        (s, rx)
    }
    #[test]
    fn search_and_effort_reach_the_same_session_without_opening_the_workbench() {
        rune::ensure_el_hooks();
        let (mut s, rx) = app();
        let mut tx = Tx::default();
        open(&mut s, &mut tx);
        let request = rx.try_recv().unwrap();
        assert_eq!(request["method"], "models");
        assert_eq!(request["input"]["sessionId"], "s");
        assert!(s.reply(json!({"id":request["id"],"data":menu()}), &mut tx));
        for dark in [false, true] {
            let panel = dialog(&s, &theme(dark), (880., 610.));
            assert_eq!(panel[1].key.as_deref(), Some("model-dialog"));
            assert!(
                panel[1]
                    .children
                    .iter()
                    .any(|e| e.key.as_deref() == Some("efforts"))
            );
        }
        s.models.search = TextEdit::new("SeCON");
        assert_eq!(results(&s).len(), 1);
        step(&mut s, true, &mut tx);
        submit(&mut s, &mut tx);
        let save = rx.try_recv().unwrap();
        assert_eq!(save["method"], "configureModel");
        assert_eq!(save["input"]["selection"]["model"], "two");
        assert_eq!(save["input"]["selection"]["reasoningEffort"], "xhigh");
        assert!(saving(&s));
        let mut updated = s.current().unwrap().clone();
        updated["model"] = json!("two");
        updated["reasoningEffort"] = json!("xhigh");
        s.reply(json!({"id":save["id"],"data":updated}), &mut tx);
        assert_eq!(current_model(&s).unwrap()["displayName"], "Second");
        assert_eq!(
            effort_label(effort(&s, current_model(&s).unwrap())),
            "Extra High"
        );
        choose(&mut s, &menu()["models"][1], "max");
        let max = rx
            .try_iter()
            .find(|v| v["method"] == "configureModel")
            .unwrap();
        assert_eq!(max["input"]["selection"]["reasoningEffort"], "max");
    }
    #[test]
    fn draft_selection_goes_to_create_and_late_results_do_not_leak() {
        let (mut s, rx) = app();
        let mut tx = Tx::default();
        open(&mut s, &mut tx);
        let old = rx.try_recv().unwrap();
        dismiss(&mut s, &mut tx);
        open(&mut s, &mut tx);
        let new = rx.try_recv().unwrap();
        assert!(!s.reply(json!({"id":old["id"],"data":menu()}), &mut tx));
        s.start_task("p".into(), &mut tx);
        assert!(!s.reply(json!({"id":new["id"],"data":menu()}), &mut tx));
        assert!(!s.models.open && s.models.data.is_null());
        loaded(&mut s, menu(), false);
        choose(&mut s, &menu()["models"][1], "max");
        s.draft.edit = TextEdit::new("开工");
        s.composer_send(&mut tx);
        let create = rx.try_iter().find(|v| v["method"] == "create").unwrap();
        assert_eq!(create["input"]["selection"]["model"], "two");
        assert_eq!(create["input"]["selection"]["reasoningEffort"], "max");
    }
    #[test]
    fn running_turn_and_connection_change_stay_pending_until_send() {
        let (mut s, rx) = app();
        let mut tx = Tx::default();
        s.timeline = Timeline::open(
            "s",
            json!({"revision":1,"blocks":[],"turns":[{"runId":"r","status":"running"}]}),
        );
        loaded(&mut s, menu(), false);
        choose(&mut s, &menu()["models"][1], "max");
        assert!(pending(&s));
        s.draft.edit = TextEdit::new("下一条");
        s.composer_send(&mut tx);
        assert!(rx.try_recv().is_err());
        assert_eq!(s.draft.edit.text, "下一条");
        s.timeline = Timeline::open("s", json!({"revision":2,"blocks":[],"turns":[]}));
        let mut data = menu();
        data["connectionId"] = json!("api");
        data["connectionRevision"] = json!(5);
        loaded(&mut s, data, true);
        s.composer_send(&mut tx);
        let send = rx.try_recv().unwrap();
        assert_eq!(send["method"], "send");
        assert_eq!(send["input"]["selection"]["connectionId"], "api");
        assert_eq!(send["input"]["selection"]["connectionRevision"], 5);
        assert_eq!(send["input"]["selection"]["model"], "one");
    }
}
