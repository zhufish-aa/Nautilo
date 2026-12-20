//! ComposerReferences.tsx. Rune pills track edits, undo, and the exact selection sent to Core.
use super::*;
use rune::Beat;
use std::{ops::Range, path::Path};

const TABS: [(&str, &str); 4] = [
    ("all", "全部"),
    ("skill", "Skill"),
    ("mcp", "MCP"),
    ("workflow", "工作流"),
];
const ARRIVE: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., 4.),
    Beat::new(0.18).easing(motion::OUT),
];
const PAGE: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(6., 0.),
    Beat::new(0.15).easing(motion::OUT),
];

#[derive(Clone)]
struct Choice {
    value: Value,
    name: String,
    detail: String,
    search: String,
    key: String,
}
impl Choice {
    fn new(value: Value, name: String, detail: &str, tags: &Value) -> Self {
        let key = json!([value["kind"], value["id"], value["tool"]]).to_string();
        let search = format!(
            "{} {} {}",
            name,
            detail,
            items(tags)
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        )
        .to_lowercase();
        Self {
            value,
            key,
            name,
            search,
            detail: detail.lines().next().unwrap_or("").to_string(),
        }
    }
    fn kind(&self) -> &str {
        str_at(&self.value, "kind")
    }
    fn service(&self) -> bool {
        self.kind() == "mcp" && self.value["tool"].is_null()
    }
}
#[derive(Default)]
pub(crate) struct State {
    query: Option<Query>,
    serial: u64,
    provider: String,
    workflows: bool,
    loading: bool,
    error: String,
    category: usize,
    index: usize,
    catalog: Vec<Choice>,
    recent: Vec<String>,
    drill: Option<(Choice, String)>,
    tools: Vec<Choice>,
}
struct Query {
    range: Range<usize>,
    text: String,
    trigger: char,
}
fn query(edit: &TextEdit, previous: Option<&Query>) -> Option<Query> {
    let end = edit.focus;
    let before = edit.text.get(..end)?;
    let line = before.rsplit('\n').next()?;
    let (start, trigger) = if let Some(q) = previous
        .filter(|q| q.trigger == ' ' && end >= q.range.start && q.range.start >= end - line.len())
    {
        (q.range.start, ' ')
    } else {
        let (off, ch) = line.char_indices().rev().find(|&(i, c)| {
            c == '@'
                || (c == '/'
                    && (i == 0 || line[..i].ends_with(char::is_whitespace))
                    && !line[i + 1..].starts_with('/'))
        })?;
        (end - line.len() + off, ch)
    };
    let text = before
        .get(start + usize::from(trigger != ' ')..)?
        .trim()
        .to_lowercase();
    if text.encode_utf16().count() > 80
        || (trigger == '/'
            && (text.contains('/')
                || matches!(
                    text.split_whitespace().next(),
                    Some("goal" | "compact" | "plan" | "clear" | "help" | "resume")
                )))
        || edit.pills().any(|(r, _)| r.contains(&start))
    {
        return None;
    }
    Some(Query {
        range: start..end,
        text,
        trigger,
    })
}
fn selected(d: &Draft) -> impl Iterator<Item = (Range<usize>, &Value)> {
    d.edit
        .pills()
        .filter_map(|(r, k)| d.references.get(k).map(|v| (r, v)))
}
pub(super) fn has_workflow(d: &Draft) -> bool {
    selected(d).any(|(_, v)| v["kind"] == "workflow")
}
pub(crate) fn attach(d: &Draft, input: &mut Value) {
    let mut refs = vec![];
    for (_, v) in selected(d) {
        if v["kind"] == "workflow" {
            input["workflowRef"] = json!({"id":v["id"],"revision":v["revision"]})
        } else if !refs.contains(v) {
            refs.push(v.clone())
        }
    }
    if !refs.is_empty() {
        input["references"] = json!(refs)
    }
}
fn scope(s: &Desktop) -> Value {
    if !s.session.is_empty() && !s.draft.selection.is_object() {
        return json!({"sessionId":s.session});
    }
    let (project, agent) = models::context(s);
    let mut value = json!({"projectId":project,"agentInstanceId":agent});
    for k in ["connectionId", "connectionRevision"] {
        if !s.draft.selection[k].is_null() {
            value[k] = s.draft.selection[k].clone()
        }
    }
    value
}
impl State {
    pub(crate) fn open(&self) -> bool {
        self.query.is_some()
    }
    pub(crate) fn close(&mut self) {
        self.query = None;
        self.serial += 1;
        self.drill = None;
        self.tools.clear();
        self.catalog.clear();
        self.error.clear();
    }
    pub(crate) fn restore(&mut self, data: &Path) {
        if let Ok(bytes) = std::fs::read(data.join("rune-references.json"))
            && let Ok(mut items) = serde_json::from_slice::<Vec<String>>(&bytes)
        {
            items.truncate(3);
            self.recent = items
        }
    }
    pub(crate) fn record(&mut self, d: &Draft, dir: Option<&Path>) {
        let mut changed = false;
        for (_, v) in selected(d) {
            let k = json!([v["kind"], v["id"], v["tool"]]).to_string();
            self.recent.retain(|id| id != &k);
            self.recent.insert(0, k);
            self.recent.truncate(3);
            changed = true;
        }
        if changed && let Some(dir) = dir {
            let _ = std::fs::write(
                dir.join("rune-references.json"),
                json!(self.recent).to_string(),
            );
        }
    }
    pub(crate) fn loaded(&mut self, serial: u64, data: &Value, error: &str) -> bool {
        if serial != self.serial || !self.open() {
            return false;
        }
        self.loading = false;
        self.error = error.into();
        if let Some((service, _)) = &self.drill {
            for tool in items(&data["tools"]) {
                let name = str_at(tool, "name");
                if name.is_empty() {
                    continue;
                }
                let mut value = service.value.clone();
                value["tool"] = json!(name);
                self.tools.push(Choice::new(
                    value,
                    format!("{} / {name}", service.name),
                    str_at(tool, "description"),
                    &Value::Null,
                ))
            }
            if self.tools.is_empty() {
                self.error = "当前会话的连接还没有返回工具清单。可以返回引用整个服务。".into()
            }
            return true;
        }
        if data["failed"] == true {
            self.error = "无法读取当前 Harness 的能力".into()
        }
        for v in items(&data["capabilities"]) {
            if v["enabled"] != true
                || !items(&v["providerIds"]).iter().any(|p| p == &self.provider)
                || !matches!(str_at(v, "kind"), "skill" | "mcp")
            {
                continue;
            }
            self.catalog.push(Choice::new(
                json!({"kind":v["kind"],"id":v["id"]}),
                str_at(v, "name").into(),
                str_at(v, "description"),
                &v["tags"],
            ));
        }
        if self.workflows {
            for v in items(&data["workflows"]) {
                let def = &v["definition"];
                let prompt = items(&def["nodes"])
                    .iter()
                    .find(|n| n["id"] == def["entry"])
                    .map(|n| str_at(n, "prompt"))
                    .unwrap_or("");
                self.catalog.push(Choice::new(
                    json!({"kind":"workflow","id":v["id"],"revision":v["revision"]}),
                    str_at(v, "name").into(),
                    prompt,
                    &Value::Null,
                ));
            }
        }
        true
    }
    fn matches(&self) -> Vec<&Choice> {
        let Some(q) = &self.query else { return vec![] };
        let (list, search) = if let Some((_, base)) = &self.drill {
            (
                &self.tools,
                q.text.strip_prefix(base).unwrap_or(&q.text).trim(),
            )
        } else {
            (&self.catalog, q.text.as_str())
        };
        let mut rows = list
            .iter()
            .filter(|v| v.search.contains(search))
            .collect::<Vec<_>>();
        if search.is_empty() && self.drill.is_none() {
            rows.sort_by_key(|v| {
                (
                    self.recent.iter().position(|id| id == &v.key).unwrap_or(3),
                    v.kind() != "skill",
                )
            })
        }
        rows
    }
    fn rows(&self) -> Vec<&Choice> {
        let mut rows = self.matches();
        if self.drill.is_none() && self.category != 0 {
            rows.retain(|v| v.kind() == TABS[self.category].0)
        }
        rows
    }
    fn back(&mut self) {
        self.serial += 1;
        self.drill = None;
        self.index = 0;
        self.tools.clear();
        self.error.clear();
        self.loading = false;
    }
}
fn start(s: &mut Desktop, q: Query) {
    let provider = str_at(controls::instance(s), "providerId").to_owned();
    let workflows = !s.team()
        && !s
            .current()
            .is_some_and(|v| v["parentSessionId"].is_string());
    let request = json!({"scope":scope(s),"workflows":workflows});
    let state = &mut s.references;
    state.close();
    state.provider = provider;
    state.workflows = workflows;
    state.category = if q.trigger == '/' {
        if workflows { 3 } else { 1 }
    } else {
        0
    };
    state.index = 0;
    state.query = Some(q);
    state.loading = true;
    s.command(
        Action::References(s.references.serial),
        "references",
        request,
    );
}
pub(crate) fn update(s: &mut Desktop, tx: &mut Tx) {
    if s.draft.edit.is_composing() {
        return;
    }
    if s.draft.goal || controls::instance(s).is_null() {
        s.references.close();
        return;
    }
    let prev = s.references.query.as_ref();
    let Some(q) = query(&s.draft.edit, prev) else {
        s.references.close();
        return;
    };
    if q.trigger == '/'
        && s.pending["commands"].as_array().is_some_and(|cmds| {
            cmds.iter().filter_map(Value::as_str).any(|name| {
                let name = name.trim_start_matches('/').to_lowercase();
                !q.text.is_empty()
                    && (name.starts_with(&q.text)
                        || q.text.split_whitespace().next() == Some(name.as_str()))
            })
        })
    {
        s.references.close();
        return;
    }
    if prev.is_some_and(|p| p.trigger == q.trigger && p.range.start == q.range.start) {
        s.references.query = Some(q);
        s.references.index = 0;
    } else {
        start(s, q)
    }
    tx.scroll_into_view("reference-0");
    tx.animated()
}
fn drill(s: &mut Desktop, item: Choice, tx: &mut Tx) {
    if !item.service() {
        return;
    }
    let input = json!({"scope":scope(s),"capabilityId":item.value["id"]});
    let state = &mut s.references;
    let Some(q) = &state.query else { return };
    state.drill = Some((item, q.text.clone()));
    state.serial += 1;
    state.loading = true;
    state.error.clear();
    state.tools.clear();
    state.index = 0;
    s.command(Action::References(s.references.serial), "references", input);
    tx.focus("prompt", false)
}
fn choose(s: &mut Desktop, item: Choice, tx: &mut Tx) {
    let Some(q) = &s.references.query else { return };
    let mut range = q.range.clone();
    if s.draft.edit.text.get(range.clone()).is_none() {
        s.references.close();
        return;
    }
    let workflow = item.kind() == "workflow";
    let mut existing = None;
    let mut duplicate = false;
    let mut count = 0;
    for (r, v) in selected(&s.draft) {
        if v == &item.value {
            duplicate = true
        } else if v["kind"] == "workflow" {
            existing = Some(r)
        } else {
            count += 1
        }
    }
    if !workflow && !duplicate && count >= 24 {
        s.error = "一轮最多引用 24 项能力。".into();
        return;
    }
    let id = format!(
        "{}:{}:{}",
        if item.kind() == "skill" {
            "skill"
        } else {
            "reference"
        },
        item.key,
        item.value["revision"]
    );
    s.draft.references.insert(id.clone(), item.value);
    s.draft.edit.undo_group(|edit| {
        if workflow && let Some(old) = existing {
            if old.end <= range.start {
                range = range.start - old.len()..range.end - old.len()
            }
            edit.set_selection(old.start, old.end);
            edit.insert("");
        }
        if duplicate {
            edit.set_selection(range.start, range.end);
            edit.insert("");
        } else {
            edit.replace_with_pill(range, id, &format!("@{}", item.name));
            edit.insert("  ")
        }
    });
    s.references.close();
    s.error.clear();
    tx.focus("prompt", false)
}
fn change_category(s: &mut Desktop, category: usize, tx: &mut Tx) {
    s.references.category = category;
    s.references.index = 0;
    tx.focus("prompt", false);
    tx.scroll_into_view("reference-0");
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.references.open() || s.draft.edit.is_composing() {
        return false;
    }
    let state = &s.references;
    let rows = state.rows();
    let n = rows.len();
    let index = state.index.min(n.saturating_sub(1));
    match ev.key {
        Key::Escape => s.references.close(),
        Key::Tab if state.drill.is_none() => {
            let len = if state.workflows { 4 } else { 3 };
            change_category(
                s,
                (state.category + if ev.mods.shift { len - 1 } else { 1 }) % len,
                tx,
            )
        }
        Key::Left if state.drill.is_some() => s.references.back(),
        Key::Right if rows.get(index).is_some_and(|v| v.service()) => {
            drill(s, rows[index].clone(), tx)
        }
        Key::Up | Key::Down if n > 0 => {
            s.references.index = (index + if ev.key == Key::Down { 1 } else { n - 1 }) % n;
            tx.scroll_into_view(format!("reference-{}", s.references.index));
        }
        Key::Enter if !ev.mods.shift && !ev.mods.ctrl && !ev.mods.cmd => {
            if let Some(item) = rows.get(index) {
                choose(s, (*item).clone(), tx)
            }
        }
        _ => return false,
    }
    true
}
pub(super) fn trigger(s: &Desktop, p: &Pal) -> Option<El> {
    if s.draft.goal || controls::instance(s).is_null() {
        return None;
    }
    let open = s.references.open();
    Some(
        el().key("references")
            .role("button")
            .label("引用 Skill、MCP 或工作流 (@)")
            .help("引用 Skill、MCP 或工作流 (@)")
            .expanded(open)
            .focusable(true)
            .size(26., 26.)
            .center()
            .radius(6.)
            .fill(if open { p.hover } else { Color::TRANSPARENT })
            .hover(p.hover)
            .child(icon(&g::AT_SIGN, 15.).color(if open { p.text } else { p.faint }))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                if s.references.open() {
                    s.references.close()
                } else {
                    let pos = s.draft.edit.focus;
                    start(
                        s,
                        Query {
                            range: pos..pos,
                            text: String::new(),
                            trigger: ' ',
                        },
                    );
                }
                tx.focus("prompt", false);
                tx.animated();
            }),
    )
}
pub(super) fn menu(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let [x, y, cw, _] =
        rune::memo::layout("composer-rim").unwrap_or([12., h - 146., w - 24., 138.]);
    let width = 460f32.min(cw).min(w - 16.).max(100.);
    let left = x.clamp(8., (w - width - 8.).max(8.));
    let above = y > 154. || y >= h / 2.;
    let cap = (h * 0.42)
        .min(if above { y - 84. } else { h - y - 214. })
        .max(42.);
    let state = &s.references;
    let rows = state.rows();
    let active = state.index.min(rows.len().saturating_sub(1));
    let mut tabs = row().w_full().h(36.).center_y().px(10.).gap(3.);
    if let Some((service, _)) = &state.drill {
        tabs = tabs.child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    icon(&g::CHEVRON_RIGHT, 14.)
                        .rotate(std::f32::consts::PI)
                        .color(p.muted),
                )
                .child(label(
                    &format!("返回 MCP / {} 工具 ({})", service.name, state.tools.len()),
                    SMALL,
                    p.muted,
                ))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.references.back();
                    tx.focus("prompt", false)
                }),
        )
    } else {
        let matches = state.matches();
        for (i, (kind, title)) in TABS.iter().enumerate() {
            if !state.workflows && i == 3 {
                continue;
            }
            let count = matches
                .iter()
                .filter(|v| i == 0 || v.kind() == *kind)
                .count();
            let current = state.category == i;
            let mut tab = row()
                .center_y()
                .radius(6.)
                .px(7.)
                .py(3.)
                .hover(p.hover)
                .child(label(
                    &format!("{title}  {count}"),
                    TextStyle::new(11.5, if current { 500. } else { 400. }).lh(17.),
                    if current { p.info } else { p.muted },
                ))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| change_category(s, i, tx));
            if current {
                tab = tab.fill(p.info.alpha(0.12))
            }
            tabs = tabs.child(tab);
        }
    }
    let mut list = col().w_full().padding(4.).key(if state.drill.is_some() {
        "reference-tools"
    } else {
        "reference-catalog"
    });
    if !s.reduce_motion {
        list = list.sequence(Sequence::new(PAGE).release())
    }
    if rows.is_empty() {
        let message = if state.loading {
            if state.drill.is_some() {
                "正在读取工具列表…"
            } else {
                "正在读取能力…"
            }
        } else if !state.error.is_empty() {
            &state.error
        } else {
            "没有匹配的引用"
        };
        list = list.child(
            text(message.to_owned())
                .wrap()
                .font(SMALL)
                .color(p.muted)
                .padding(12.),
        )
    }
    for (i, item) in rows.into_iter().enumerate() {
        let chosen = selected(&s.draft).any(|(_, v)| v == &item.value);
        let (glyph, color) = match item.kind() {
            "workflow" => (&g::WORKFLOW, p.warning),
            "mcp" => (&ic::MCP, p.success),
            _ => (&g::PUZZLE, p.info),
        };
        let mut option = row()
            .w_full()
            .min_h(36.)
            .radius(6.)
            .center_y()
            .key(format!("reference-{i}"))
            .role("option")
            .label(item.name.clone())
            .on_hover_change(move |s: &mut Desktop, inside, _| {
                if inside {
                    s.references.index = i
                }
            });
        if i == active {
            option = option
                .fill(p.info.alpha(0.1))
                .child(el().size(2., 26.).fill(p.info).radius(1.))
        } else {
            option = option.child(el().size(2., 26.))
        }
        let value = item.clone();
        option = option.child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .center_y()
                .gap(8.)
                .px(7.)
                .py(5.)
                .child(icon(glyph, 15.).color(color))
                .child(label(&item.name, SMALL, p.text))
                .child(label(&item.detail, META, p.faint).min_w(0.).shrink())
                .child(space())
                .children(chosen.then(|| icon(&g::CHECK, 14.).color(p.info)))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| choose(s, value.clone(), tx)),
        );
        if item.service() {
            let service = item.clone();
            option = option.child(
                row()
                    .px(7.)
                    .h(28.)
                    .radius(6.)
                    .center_y()
                    .hover(p.hover)
                    .child(label("工具", META, p.muted))
                    .child(icon(&g::CHEVRON_RIGHT, 14.).color(p.muted))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| drill(s, service.clone(), tx)),
            )
        }
        list = list.child(option);
    }
    let scroll = scroller("composer-references-list").build::<Desktop>(
        p,
        col().w_full().min_h(0.).max_h(cap).shrink(),
        list,
    );
    let mut pop = col()
        .key("composer-reference-menu")
        .w(width)
        .max_h(cap + 70.)
        .clip_soft(0.)
        .radius(12.)
        .border(1., p.border)
        .fill(p.layer1)
        .box_shadow(shadow(p, 8., 28., 0.09, 0.34))
        .child(tabs)
        .child(rune::hairline(p.border_muted).w_full())
        .child(scroll)
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            label(
                "↑↓ 选择 · Tab 切分类 · → 展开 MCP 工具 · Enter 引用 · Esc 关闭",
                META,
                p.faint,
            )
            .px(12.)
            .py(6.),
        );
    pop = if above {
        pop.pin(Some(left), None, None, Some(h - y + 8.))
    } else {
        pop.absolute(left, y + 146.)
    };
    if !s.reduce_motion {
        pop = pop.sequence(Sequence::new(ARRIVE).release())
    }
    [
        el().key("dismiss-references")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(|s: &mut Desktop| s.references.close()),
        pop,
    ]
}

#[test]
fn references_follow_the_caret_and_send_only_active_pills() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s","agentInstanceId":"a","projectId":"p"}]}],"agents":[{"id":"a","providerId":"codex"}]}}),
        true,
    );
    let mut tx = Tx::default();
    let data = json!({"capabilities":[{"kind":"skill","name":"测试","id":"sk","enabled":true,"providerIds":["codex"]},{"kind":"skill","name":"错误范围","id":"bad","enabled":true,"providerIds":["other"]}],"workflows":[{"id":"flow","name":"发布","revision":3}]});
    s.draft.edit.insert("请用 @测");
    update(&mut s, &mut tx);
    assert!(s.references.loaded(s.references.serial, &data, ""));
    assert_eq!(s.references.catalog.len(), 2);
    let skill = s.references.rows()[0].clone();
    choose(&mut s, skill, &mut tx);
    assert_eq!(s.draft.edit.text, "请用 @测试  ");
    s.draft.edit.insert("@发布");
    update(&mut s, &mut tx);
    s.references.loaded(s.references.serial, &data, "");
    let flow = s.references.rows()[0].clone();
    choose(&mut s, flow, &mut tx);
    let mut input = json!({});
    attach(&s.draft, &mut input);
    assert_eq!(
        input,
        json!({"references":[{"kind":"skill","id":"sk"}],"workflowRef":{"id":"flow","revision":3}})
    );
    let r = selected(&s.draft).next().unwrap().0;
    s.draft.edit.set_selection(r.start, r.end);
    s.draft.edit.insert("");
    let mut after = json!({});
    attach(&s.draft, &mut after);
    assert!(after["references"].is_null());
    assert_eq!(after["workflowRef"]["id"], "flow");
}
