use super::*;
type Options = Vec<(String, String)>;
fn options(rows: &[(&str, &str)]) -> Options {
    rows.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}
fn nodes(d: &Value) -> Options {
    items(&d["nodes"])
        .iter()
        .map(|n| (id_of(n).to_owned(), name(d, id_of(n)).to_string()))
        .collect()
}
fn targets(d: &Value) -> Options {
    let mut v = options(&[("", "未连接")]);
    v.extend(nodes(d).into_iter().filter(|x| x.0 != st(d, "entry")));
    v.extend(options(&RETURNS));
    v
}
fn exits(n: &Value) -> Options {
    items(&n["exits"])
        .iter()
        .map(|x| (id_of(x).into(), st(x, "name").into()))
        .collect()
}
fn escaped(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
fn raw(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        s.to_owned()
    } else if v.is_null() {
        String::new()
    } else {
        v.to_string()
    }
}
fn get<'a>(v: &'a Value, path: &str) -> &'a Value {
    v.pointer(path).unwrap_or(&Value::Null)
}
fn put(d: &mut Value, path: &str, value: Value) {
    let mut obj = d;
    for field in path.trim_start_matches('/').split('/') {
        if obj.is_array() {
            let Ok(i) = field.parse::<usize>() else {
                return;
            };
            if i >= items(obj).len() {
                return;
            }
            obj = &mut obj[i]
        } else if obj.is_object() || obj.is_null() {
            obj = &mut obj[field.replace("~1", "/").replace("~0", "~")]
        } else {
            return;
        }
    }
    *obj = value
}
fn parse_field(k: &str, t: &str) -> Result<Value, String> {
    if k.ends_with("/allowedPaths") {
        return Ok(json!(
            t.lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        ));
    }
    if ["/equals", "/fallbacks", "/roles", "/input", "/exitMap"]
        .iter()
        .any(|suffix| k.ends_with(suffix))
        || k.contains("/outputs/")
    {
        let v: Value =
            serde_json::from_str(t).map_err(|_| "格式还不完整，请检查引号、逗号和括号。")?;
        if k.ends_with("/roles") && !v.is_array() {
            return Err("请填写角色列表。".into());
        }
        if ["/fallbacks", "/input", "/exitMap"]
            .iter()
            .any(|suffix| k.ends_with(suffix))
            && !v.is_object()
        {
            return Err("请填写 JSON 对象。".into());
        }
        return Ok(v);
    }
    Ok(json!(t))
}
impl State {
    pub(super) fn issue(&mut self, v: Option<&Value>) {
        let Some(e) = v else {
            self.select("");
            return;
        };
        let id = st(e, "nodeId");
        self.select(id);
        if !id.is_empty() {
            self.canvas.locate(id)
        }
        if e["exitId"].is_string() || st(e, "path").contains("output") {
            self.tab = "output";
            self.expanded.insert(st(e, "exitId").to_owned());
        }
        if st(e, "path").contains("workspace") {
            self.tab = "environment"
        }
    }
    fn update_text(&mut self, path: &str, now: f64) {
        if self.locked() {
            return;
        }
        let value = self.get(path).to_owned();
        let new = match parse_field(path, &value) {
            Ok(v) => {
                self.invalid.remove(path);
                v
            }
            Err(e) => {
                self.invalid.insert(path.into(), e);
                return;
            }
        };
        self.checkpoint(path);
        put(&mut self.draft, path, new);
        if path.ends_with("/prompt") {
            if self.prefix(path).is_some() {
                self.menu = "variables".into();
                self.variable = 0
            } else if self.menu == "variables" {
                self.menu.clear()
            }
        }
        self.changed(now)
    }
    fn prefix(&self, key: &str) -> Option<(usize, String)> {
        let edit = self.edits.get(key)?;
        let head = edit.text.get(..edit.focus)?;
        let start = head.rfind("{{")?;
        let key = &head[start + 2..];
        if key.contains(['}', '{', '\n']) {
            None
        } else {
            Some((start, key.trim().to_lowercase()))
        }
    }
    fn insert_var(&mut self, path: &str, value: &str, now: f64) {
        let old = raw(get(&self.draft, path));
        let prefix = self.prefix(path);
        let edit = self
            .edits
            .entry(path.into())
            .or_insert_with(|| TextEdit::new(&old));
        if let Some((start, _)) = prefix {
            let end = edit.focus
                + if edit
                    .text
                    .get(edit.focus..)
                    .is_some_and(|v| v.starts_with("}}"))
                {
                    2
                } else {
                    0
                };
            edit.set_selection(start, end)
        }
        edit.insert(value);
        self.update_text(path, now);
        self.menu.clear()
    }
}
fn bind(m: &State, p: &Pal, path: &str, hint: &str, h: f32, multi: bool, inline: bool) -> El {
    let value = get(&m.draft, path);
    let initial = if path.ends_with("/allowedPaths") {
        items(value)
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    } else if path.ends_with("/equals") || path.contains("/outputs/") {
        value.to_string()
    } else if matches!(
        path.rsplit('/').next(),
        Some("fallbacks" | "exitMap" | "input")
    ) && value.is_null()
    {
        "{}".into()
    } else {
        raw(value)
    };
    let temp = TextEdit::new(&initial);
    let k = path.to_string();
    let update = k.clone();
    let title = k == "/definition/name";
    let mut b = opencode_ui::style::field(
        m.edits.get(&k).unwrap_or(&temp),
        if title {
            font(14., 590.)
        } else if multi {
            font(12.5, 430.).lh(19.)
        } else {
            SMALL
        },
    )
    .key(if inline {
        "wf-input-inline".into()
    } else {
        format!("wf-input-{k}")
    })
    .label(hint.to_string())
    .placeholder(hint.to_string(), sub(p).alpha(0.7))
    .spellcheck(false)
    .selection_style(p.field_selection)
    .min_w(0.)
    .color(p.text)
    .on_edit(move |s: &mut Desktop| {
        s.workflows
            .edits
            .entry(k.clone())
            .or_insert_with(|| TextEdit::new(&initial))
    })
    .on_input_change(move |s: &mut Desktop, _: &mut Tx| s.workflows.update_text(&update, s.clock))
    .on_focus_change(move |s: &mut Desktop, focused: bool, _: &mut Tx| {
        if !focused {
            s.workflows.last_edit.clear();
            if inline {
                s.workflows.canvas.rename.clear()
            }
        }
    });
    if !multi {
        b = b.h(h).grow(1.).shrink().single_line()
    } else {
        b = b.min_h(h).w_full().wrap_anywhere()
    }
    if inline {
        b = b.on_key(|s: &mut Desktop, e: &KeyEvent, tx: &mut Tx| {
            if matches!(e.key, Key::Enter | Key::Escape) {
                s.workflows.canvas.rename.clear();
                tx.blur();
                true
            } else {
                false
            }
        })
    }
    if path.ends_with("/prompt") {
        b = b.on_key(prompt_key)
    }
    if m.locked() {
        b = b.read_only(true)
    }
    if multi {
        col()
            .key(format!("wf-field-scroll-{path}"))
            .h(h)
            .min_w(0.)
            .w(0.)
            .grow(1.)
            .scroll(rune::ScrollSpec::default())
            .clip_soft(0.)
            .child(b)
    } else {
        b
    }
}
pub(super) fn field(m: &State, p: &Pal, path: &str, hint: &str, h: f32, multi: bool) -> El {
    bind(m, p, path, hint, h, multi, false)
}
pub(super) fn inline(m: &State, p: &Pal, path: &str, hint: &str) -> El {
    bind(m, p, path, hint, 22., false, true)
}
fn input(m: &State, p: &Pal, path: &str, hint: &str, h: f32) -> El {
    let b = row()
        .w_full()
        .px(9.)
        .py(6.)
        .radius(8.)
        .border(
            1.,
            if m.invalid.contains_key(path) {
                p.danger
            } else {
                p.border
            },
        )
        .fill(p.text.alpha(0.018))
        .child(field(m, p, path, hint, h, h > 25.));
    if let Some(e) = m.invalid.get(path) {
        col()
            .w_full()
            .gap(4.)
            .child(b)
            .child(text(e.clone()).wrap_anywhere().font(SMALL).color(p.danger))
    } else {
        b
    }
}
pub(super) fn heading(p: &Pal, name: &str) -> El {
    label(name, font(12.5, 600.), p.text).pt(3.)
}
pub(super) fn help(p: &Pal, t: &str) -> El {
    text(t.to_string())
        .wrap_anywhere()
        .font(font(11.75, 420.).lh(18.))
        .color(sub(p))
        .w_full()
}
fn item(p: &Pal, t: &str, b: El) -> El {
    row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(label(t, SMALL, p.muted).w(86.))
        .child(col().min_w(0.).grow(1.).child(b))
}
fn section() -> El {
    col().w_full().gap(10.)
}
fn box_row(p: &Pal) -> El {
    section()
        .padding(9.)
        .radius(10.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.012))
}
pub(super) fn select(
    m: &State,
    p: &Pal,
    key: &str,
    title: &str,
    value: &str,
    options: Options,
    f: impl Fn(&mut State, &str) + 'static,
) -> El {
    let current = options
        .iter()
        .find(|v| v.0 == value)
        .map(|v| v.1.as_str())
        .unwrap_or(if value.is_empty() { title } else { value });
    let k = key.to_owned();
    let expanded = m.menu == key;
    let mut body = col()
        .key(format!("choice-{k}"))
        .w_full()
        .min_w(0.)
        .gap(3.)
        .child(
            action(p, "trigger", title, move |s, _| {
                s.workflows.menu = if expanded { String::new() } else { k.clone() }
            })
            .w_full()
            .px(9.)
            .h(32.)
            .border(1., if expanded { p.info } else { p.border })
            .child(label(current, SMALL, p.text).grow(1.).w(0.))
            .child(icon(&g::CHEVRON_DOWN, 13.).color(sub(p))),
        );
    if expanded {
        let f = std::rc::Rc::new(f);
        let mut list = col().w_full().padding(3.);
        let h = (options.len() as f32 * 30. + 6.).clamp(38., 198.);
        for (id, name) in options {
            let on = id == value;
            let f = f.clone();
            list = list.child(
                chip(p, &name, &name, None, on, move |s, _| {
                    s.workflows.menu.clear();
                    f(&mut s.workflows, &id)
                })
                .w_full()
                .children(on.then(|| icon(&g::CHECK, 13.).color(p.info))),
            )
        }
        body = body.child(
            col()
                .h(h)
                .w_full()
                .fill(chrome(p))
                .radius(9.)
                .border(1., p.border)
                .box_shadow(shadow(p, 4., 14., 0.06, 0.35))
                .child(scroll(p, &format!("wf-choose-{key}"), list)),
        )
    }
    body
}
fn assign(m: &State, p: &Pal, path: &str, title: &str, default: &str, opts: Options) -> El {
    let key = path.to_owned();
    let body = select(
        m,
        p,
        path,
        title,
        get(&m.draft, path).as_str().unwrap_or(default),
        opts,
        move |m, value| m.change(|d| put(d, &key, json!(value))),
    );
    item(p, title, body)
}
pub(super) fn segments(
    m: &State,
    p: &Pal,
    k: &str,
    current: &str,
    opts: &[(&'static str, &str)],
    f: impl Fn(&mut State, &str) + 'static,
) -> El {
    let mut root = row()
        .key(k.to_string())
        .w_full()
        .gap(2.)
        .padding(3.)
        .radius(9.)
        .fill(p.text.alpha(0.05));
    let f = std::rc::Rc::new(f);
    for &(id, t) in opts {
        let f = f.clone();
        let mut b = action(p, id, t, move |s, _| f(&mut s.workflows, id))
            .grow(1.)
            .w(0.)
            .px(2.)
            .h(26.)
            .center()
            .child(label(
                t,
                font(11.5, 530.),
                if id == current { p.text } else { sub(p) },
            ));
        if current == id {
            b = b
                .fill(pair(p, 0xffffff, 0x303543))
                .box_shadow(shadow(p, 1., 4., 0.08, 0.25))
        }
        root = root.child(b)
    }
    let _ = m;
    root
}
fn stepper(
    p: &Pal,
    label_text: &str,
    current: u64,
    min: u64,
    max: u64,
    f: impl Fn(&mut State, u64) + 'static,
) -> El {
    let f = std::rc::Rc::new(f);
    let sub = f.clone();
    row()
        .key(label_text.to_owned())
        .w_full()
        .center_y()
        .gap(4.)
        .child(label(label_text, SMALL, p.muted))
        .child(space())
        .child(show(
            current > min,
            tool(p, "dec", "减少", &g::MINUS, move |s, _| {
                sub(&mut s.workflows, current.saturating_sub(1))
            })
            .size(24., 24.)
            .border(1., p.border),
        ))
        .child(label(&current.to_string(), SMALL, p.text).px(6.))
        .child(show(
            current < max,
            tool(p, "inc", "增加", &g::PLUS, move |s, _| {
                f(&mut s.workflows, current + 1)
            })
            .size(24., 24.)
            .border(1., p.border),
        ))
}
fn step(m: &State, p: &Pal, path: &str, t: &str, min: u64, max: u64) -> El {
    let k = path.to_owned();
    stepper(
        p,
        t,
        get(&m.draft, path).as_u64().unwrap_or(min),
        min,
        max,
        move |m, n| m.change(|v| put(v, &k, json!(n))),
    )
}
fn toggle(p: &Pal, t: &str, on: bool, f: impl Fn(&mut State, bool) + 'static) -> El {
    action(p, t, t, move |s, _| f(&mut s.workflows, !on))
        .px(0.)
        .w_full()
        .child(label(t, SMALL, p.muted))
        .child(space())
        .child(
            el().size(31., 18.)
                .radius(10.)
                .fill(if on { p.info } else { p.text.alpha(0.20) })
                .child(
                    el().key("thumb")
                        .absolute(if on { 15. } else { 2. }, 2.)
                        .size(14., 14.)
                        .radius(8.)
                        .fill(Color::WHITE)
                        .frame_motion(ease(0.16)),
                ),
        )
}
fn variables(m: &State, n: &Value, path: &str) -> Options {
    let mut out = vec![];
    let upstream = reachable(m.def(), id_of(n), true);
    let mut push =
        |title: &str, key: String| out.push((title.to_string(), format!("{{{{{key}}}}}")));
    if let Some(keys) = m.def()["inputs"].as_object() {
        for key in keys.keys() {
            push(&format!("全局输入 · {key}"), format!("input.{key}"))
        }
    }
    for source in items(&m.def()["nodes"])
        .iter()
        .filter(|v| upstream.contains(id_of(v)) && v["bypass"] != true && v["id"] != n["id"])
    {
        if let Some(fields) = source["outputs"].as_object() {
            for key in fields.keys() {
                push(
                    &format!("{} · {key}", st(source, "name")),
                    format!("steps.{}.latest.result.{key}", id_of(source)),
                )
            }
        }
    }
    for e in items(&n["exits"]) {
        push(
            &format!("出口 · {}", st(e, "name")),
            format!("exit.{}", id_of(e)),
        )
    }
    if let Some(fields) = n["outputs"].as_object() {
        for key in fields.keys() {
            out.push((format!("本节点待提交字段 · {key}"), key.clone()))
        }
    }
    if let Some((_, q)) = m.prefix(path) {
        out.retain(|(a, b)| a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q))
    }
    out
}
fn prompt_key(s: &mut Desktop, e: &KeyEvent, tx: &mut Tx) -> bool {
    let m = &mut s.workflows;
    if m.menu != "variables" {
        return false;
    }
    let Some(i) = index(m.def(), &m.selected) else {
        return false;
    };
    let key = format!("/definition/nodes/{i}/prompt");
    let opts = variables(m, &m.def()["nodes"][i], &key);
    let n = opts.len();
    if e.key == Key::Escape {
        m.menu.clear();
        return true;
    }
    if n == 0 {
        return false;
    }
    match e.key {
        Key::Up => m.variable = (m.variable + n - 1) % n,
        Key::Down => m.variable = (m.variable + 1) % n,
        Key::Enter => m.insert_var(&key, &opts[m.variable % n].1, s.clock),
        _ => return false,
    }
    tx.scroll_into_view(format!("var-{}", m.variable));
    true
}
pub(super) fn prompt(m: &State, p: &Pal, n: &Value, i: usize, big: bool) -> El {
    let path = format!("/definition/nodes/{i}/prompt");
    let mut root = section();
    if !big {
        root = root.child(
            row()
                .w_full()
                .center_y()
                .child(heading(p, "任务提示词"))
                .child(space())
                .child(chip(
                    p,
                    "variable",
                    "插入变量",
                    Some(&g::BRACES),
                    false,
                    |s, _| {
                        let m = &mut s.workflows;
                        m.menu = if m.menu == "variables" {
                            String::new()
                        } else {
                            "variables".into()
                        };
                        m.variable = 0
                    },
                ))
                .child(tool(
                    p,
                    "expand",
                    "展开提示词",
                    &g::MAXIMIZE_2,
                    |s, _| s.workflows.dialog = "prompt",
                )),
        )
    }
    root = root.child(input(
        m,
        p,
        &path,
        "填写任务提示词，输入 {{ 插入变量",
        if big { 256. } else { 146. },
    ));
    if big || m.menu == "variables" {
        let mut list = col().w_full().padding(4.);
        let opts = variables(m, n, &path);
        for (idx, (title, value)) in opts.iter().enumerate() {
            let v = value.clone();
            let k = path.clone();
            list = list.child(
                chip(
                    p,
                    &format!("var-{idx}"),
                    title,
                    None,
                    idx == m.variable,
                    move |s, tx| {
                        s.workflows.insert_var(&k, &v, s.clock);
                        tx.focus(format!("wf-input-{k}"), false)
                    },
                )
                .w_full()
                .help(value.clone()),
            )
        }
        if opts.is_empty() {
            list = list.child(muted_label(p, "没有匹配的字段"))
        }
        root = root.child(
            col()
                .h((opts.len() as f32 * 30. + 8.).clamp(40., 166.))
                .w_full()
                .border(1., p.border)
                .radius(9.)
                .child(scroll(p, "variables", list)),
        )
    }
    root
}
fn instructions(m: &State, p: &Pal, n: &Value, i: usize) -> El {
    let role = st(n, "role");
    let custom = !matches!(role, "Explorer" | "Analyst" | "Verifier");
    let mut root = section().child(heading(p, "基础配置")).child(item(
        p,
        "角色",
        select(
            m,
            p,
            "role",
            "角色",
            if custom { "custom" } else { role },
            options(&[
                ("Explorer", "Explorer · 探索取证"),
                ("Analyst", "Analyst · 汇总判断"),
                ("Verifier", "Verifier · 独立复核"),
                ("custom", "自定义"),
            ]),
            |m, v| m.edit(|n| n["role"] = json!(if v == "custom" { "" } else { v })),
        ),
    ));
    if custom {
        root = root.child(item(
            p,
            "自定义角色",
            input(
                m,
                p,
                &format!("/definition/nodes/{i}/role"),
                "自定义角色",
                20.,
            ),
        ))
    }
    root.child(item(
        p,
        "会话复用",
        segments(
            m,
            p,
            "session",
            n["session"].as_str().unwrap_or("fresh"),
            &[("fresh", "每次新建"), ("reuse", "复用会话")],
            |m, k| m.edit(|n| n["session"] = json!(k)),
        ),
    ))
    .child(help(
        p,
        if n["session"] == "reuse" {
            "回环回到这个节点时继续原子会话。"
        } else {
            "每次运行此节点时使用独立子会话。"
        },
    ))
    .child(separator(p))
    .child(prompt(m, p, n, i, false))
}
fn output(m: &State, p: &Pal, n: &Value, i: usize) -> El {
    let base = format!("/definition/nodes/{i}");
    let mut body = section()
        .child(assign(
            m,
            p,
            &format!("{base}/completion"),
            "结果交付",
            "tool",
            options(&[
                ("tool", "调用提交工具"),
                ("structured_final", "最终回复提交 JSON"),
            ]),
        ))
        .child(
            row()
                .w_full()
                .center_y()
                .child(heading(p, "结果字段"))
                .child(space())
                .child(tool(
                    p,
                    "add-field",
                    "添加结果字段",
                    &g::PLUS,
                    |s, _| {
                        s.workflows.edit(|n| {
                            let mut k = "field".to_string();
                            let mut i = 1;
                            while !n["outputs"][&k].is_null() {
                                i += 1;
                                k = format!("field{i}")
                            }
                            n["outputs"][k] = json!("text")
                        })
                    },
                )),
        );
    if let Some(fields) = n["outputs"].as_object() {
        for (key, v) in fields {
            let kind = v.as_str().unwrap_or("custom");
            let field_name = key.to_string();
            let prop = escaped(key);
            let edit_key = format!("output-name-{i}-{key}");
            let empty = TextEdit::new(key);
            let edit = m.edits.get(&edit_key).unwrap_or(&empty);
            let k = edit_key.clone();
            let src = field_name.clone();
            let input_name = opencode_ui::style::field(edit, SMALL)
                .single_line()
                .key(format!("wf-input-{k}"))
                .label("字段名称")
                .color(p.text)
                .selection_style(p.field_selection)
                .min_w(0.)
                .grow(1.)
                .h(27.)
                .on_edit(move |s: &mut Desktop| {
                    s.workflows
                        .edits
                        .entry(k.clone())
                        .or_insert_with(|| TextEdit::new(&src))
                })
                .on_key(|_: &mut Desktop, e: &KeyEvent, tx: &mut Tx| {
                    if e.key == Key::Enter {
                        tx.blur();
                        true
                    } else {
                        false
                    }
                })
                .on_focus_change(move |s: &mut Desktop, focus, _| {
                    if focus {
                        return;
                    }
                    let m = &mut s.workflows;
                    let Some(t) = m.edits.get(&edit_key) else {
                        return;
                    };
                    let name = t.text.trim().to_owned();
                    if name == field_name {
                        return;
                    }
                    if name.is_empty() || !m.def()["nodes"][i]["outputs"][&name].is_null() {
                        m.error = "字段名不能为空或重复。".into();
                        m.edits.remove(&edit_key);
                        return;
                    }
                    m.edit(|n| {
                        for k in ["outputs", "outputDescriptions"] {
                            if let Some(o) = n[k].as_object_mut()
                                && let Some(x) = o.remove(&field_name)
                            {
                                o.insert(name.clone(), x);
                            }
                        }
                    })
                });
            let k = key.clone();
            let del = key.clone();
            let insert = key.clone();
            let prompt = format!("{base}/prompt");
            let mut block = box_row(p)
                .key(format!("output-{key}"))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(4.)
                        .child(input_name)
                        .child(tool(
                            p,
                            "insert",
                            "插入到提示词",
                            &g::BRACES,
                            move |s, _| {
                                let m = &mut s.workflows;
                                m.insert_var(&prompt, &insert, s.clock);
                                m.tab = "instructions"
                            },
                        ))
                        .child(tool(
                            p,
                            "remove",
                            "移除字段",
                            &g::TRASH_2,
                            move |s, _| {
                                s.workflows.edit(|n| {
                                    remove(&mut n["outputs"], &del);
                                    remove(&mut n["outputDescriptions"], &del)
                                })
                            },
                        )),
                )
                .child(select(
                    m,
                    p,
                    &format!("kind-{key}"),
                    "字段类型",
                    kind,
                    options(&[
                        ("text", "文本"),
                        ("number", "数值"),
                        ("boolean", "是 / 否"),
                        ("json", "任意结果"),
                        ("list<text>", "文本列表"),
                        ("list<json>", "结果列表"),
                        ("custom", "结构化类型"),
                    ]),
                    move |m, value| {
                        m.edit(|n| {
                            n["outputs"][&k] = if value == "custom" {
                                json!({"properties":{"value":"text"},"required":["value"]})
                            } else {
                                json!(value)
                            }
                        })
                    },
                ))
                .child(input(
                    m,
                    p,
                    &format!("{base}/outputDescriptions/{prop}"),
                    "添加字段描述…",
                    36.,
                ));
            if kind == "custom" {
                block = block.child(input(
                    m,
                    p,
                    &format!("{base}/outputs/{prop}"),
                    "结构化类型",
                    70.,
                ))
            }
            body = body.child(block)
        }
    }
    body=body.child(separator(p)).child(heading(p,"派发与变量")).child(toggle(p,"按列表逐项派发",n["forEach"].is_object(),|m,on|m.edit(|n|{
        if on{n["forEach"]=json!({"source":"incoming.result.items","key":"id","maxItems":20,"maxParallel":3,"emptyExit":n["exits"][0]["id"]})}else{remove(n,"forEach")}
    })));
    if n["forEach"].is_object() {
        let mut opts = options(&[("", "选择出口")]);
        opts.extend(exits(n));
        body = body.child(
            box_row(p)
                .child(item(
                    p,
                    "列表来源",
                    input(
                        m,
                        p,
                        &format!("{base}/forEach/source"),
                        "incoming.result.items",
                        20.,
                    ),
                ))
                .child(item(
                    p,
                    "每项标识",
                    input(m, p, &format!("{base}/forEach/key"), "id", 20.),
                ))
                .child(step(
                    m,
                    p,
                    &format!("{base}/forEach/maxItems"),
                    "最多项数",
                    1,
                    100000,
                ))
                .child(step(
                    m,
                    p,
                    &format!("{base}/forEach/maxParallel"),
                    "同时执行",
                    1,
                    n["forEach"]["maxItems"].as_u64().unwrap_or(20),
                ))
                .child(assign(
                    m,
                    p,
                    &format!("{base}/forEach/emptyExit"),
                    "列表为空",
                    "",
                    opts,
                )),
        )
    }
    body.child(heading(p, "缺失默认值"))
        .child(input(m, p, &format!("{base}/fallbacks"), "{}", 52.))
}
fn environment(s: &Desktop, p: &Pal, n: &Value, i: usize) -> El {
    let m = &s.workflows;
    let base = format!("/definition/nodes/{i}");
    let mut opts = options(&[("", "交由引擎判断与升级")]);
    opts.extend(exits(n));
    let mut body = section()
        .child(heading(p, "环境与容错"))
        .child(item(
            p,
            "执行失败",
            select(
                m,
                p,
                "on-error",
                "执行失败",
                st(n, "onError"),
                opts,
                |m, k| {
                    m.edit(|n| {
                        if k.is_empty() {
                            remove(n, "onError")
                        } else {
                            n["onError"] = json!(k)
                        }
                    })
                },
            ),
        ))
        .child(stepper(
            p,
            "最多重试",
            n["maxAttempts"].as_u64().unwrap_or(1).saturating_sub(1),
            0,
            4,
            |m, v| m.edit(|n| n["maxAttempts"] = json!(v + 1)),
        ))
        .child(toggle(
            p,
            "允许按需加派子任务",
            n["dynamicSubflow"].is_object(),
            |m, on| {
                m.edit(|n| {
                    if on {
                        n["dynamicSubflow"] =
                            json!({"roles":[n["role"]],"maxInstances":12,"maxDepth":0})
                    } else {
                        remove(n, "dynamicSubflow")
                    }
                })
            },
        ));
    if n["dynamicSubflow"].is_object() {
        body = body.child(
            box_row(p)
                .child(heading(p, "子流程可以使用的角色"))
                .child(input(
                    m,
                    p,
                    &format!("{base}/dynamicSubflow/roles"),
                    "[]",
                    42.,
                ))
                .child(step(
                    m,
                    p,
                    &format!("{base}/dynamicSubflow/maxInstances"),
                    "子图实例上限",
                    1,
                    100000,
                ))
                .child(step(
                    m,
                    p,
                    &format!("{base}/dynamicSubflow/maxDepth"),
                    "允许再嵌套的层数",
                    0,
                    31,
                )),
        )
    }
    body = body
        .child(separator(p))
        .child(assign(
            m,
            p,
            &format!("{base}/workspace/mode"),
            "工作区",
            "inherit",
            options(&[("inherit", "沿用项目设置"), ("isolated", "独立 Git 工作区")]),
        ))
        .child(heading(p, "允许修改的路径"))
        .child(input(
            m,
            p,
            &format!("{base}/workspace/allowedPaths"),
            "留空表示项目目录内均可修改\n例如 src/**",
            60.,
        ));
    let mut presets = row().gap(4.).w_full();
    for (name, path) in [
        ("只读", "."),
        ("仅 src/**", "src/**"),
        ("仅测试", "tests/**"),
    ] {
        presets = presets.child(
            chip(p, name, name, None, false, move |s, _| {
                s.workflows
                    .edit(|n| n["workspace"]["allowedPaths"] = json!([path]))
            })
            .border(1., p.border_muted),
        )
    }
    let verify = &n["workspace"]["verificationTemplates"];
    let custom = verify.is_array();
    body=body.child(presets).child(help(p,"每行一个相对路径，可用 * 与 **。配置路径范围后使用独立工作区，在交给下游前检查全部修改。")).child(heading(p,"项目验收项"))
        .child(item(p,"验收规则",select(m,p,"verify","验收规则",if custom{"custom"}else{"inherit"},options(&[("inherit","沿用项目的全部检查"),("custom","选择可选检查")]),|m,k|m.edit(|n|if k=="custom"{n["workspace"]["verificationTemplates"]=json!([])}else{remove(&mut n["workspace"],"verificationTemplates")}))));
    let templates = items(&s.catalog["projects"])
        .iter()
        .find(|v| v["id"] == s.panel.project)
        .map(|v| items(&v["verificationTemplates"]))
        .unwrap_or_default();
    if templates.is_empty() {
        body = body.child(help(
            p,
            "选择运行会话后，显示该项目登记的验收项。项目要求的检查始终执行。",
        ))
    }
    for v in templates
        .iter()
        .filter(|v| items(&v["scopes"]).iter().any(|x| x == "task"))
    {
        let k = v["id"].clone();
        let optional = custom && v["required"] != true;
        body = body.child(show(
            optional,
            toggle(
                p,
                st(v, "name"),
                !optional || items(verify).contains(&k),
                move |m, on| {
                    m.edit(|n| {
                        if let Some(a) = n["workspace"]["verificationTemplates"].as_array_mut() {
                            if on {
                                a.push(k.clone())
                            } else {
                                a.retain(|v| *v != k)
                            }
                        }
                    })
                },
            ),
        ))
    }
    for v in items(verify)
        .iter()
        .filter(|x| !templates.iter().any(|t| t["id"] == **x))
    {
        let key = v.clone();
        body = body.child(chip(
            p,
            "unavailable",
            &format!("移除失效检查 · {}", raw(v)),
            Some(&g::X),
            false,
            move |s, _| {
                s.workflows.edit(|n| {
                    if let Some(a) = n["workspace"]["verificationTemplates"].as_array_mut() {
                        a.retain(|k| *k != key)
                    }
                })
            },
        ))
    }
    body
}
fn condition(m: &State, p: &Pal, n: &Value, i: usize, only: Option<&str>) -> El {
    let base = format!("/definition/nodes/{i}");
    let mut root = section().child(help(p, "按顺序检查结果字段，匹配后沿对应出口前进。"));
    for (j, rule) in items(&n["cases"]).iter().enumerate() {
        if only.is_some_and(|k| rule["exit"] != k) {
            continue;
        }
        let path = format!("{base}/cases/{j}");
        let mut block = box_row(p)
            .key(format!("case-{j}"))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(heading(p, &format!("条件 {}", j + 1)))
                    .child(space())
                    .child(tool(p, "del", "移除条件", &g::TRASH_2, move |s, _| {
                        s.workflows.change(|v| {
                            v["definition"]["nodes"][i]["cases"]
                                .as_array_mut()
                                .unwrap()
                                .remove(j);
                        })
                    })),
            )
            .child(item(
                p,
                "字段",
                input(
                    m,
                    p,
                    &format!("{path}/path"),
                    "incoming.result.approved",
                    20.,
                ),
            ))
            .child(assign(
                m,
                p,
                &format!("{path}/operator"),
                "判断方式",
                "eq",
                options(&[
                    ("eq", "等于"),
                    ("ne", "不等于"),
                    ("gt", "大于"),
                    ("ge", "大于等于"),
                    ("lt", "小于"),
                    ("le", "小于等于"),
                    ("exists", "有值"),
                    ("missing", "缺少字段"),
                ]),
            ));
        if !matches!(st(rule, "operator"), "exists" | "missing") {
            block = block.child(item(
                p,
                "比较值",
                input(m, p, &format!("{path}/equals"), "JSON", 20.),
            ))
        }
        root = root.child(block.child(assign(
            m,
            p,
            &format!("{path}/exit"),
            "匹配出口",
            "",
            exits(n),
        )))
    }
    let exit = only.unwrap_or_else(|| id_of(&n["exits"][0])).to_string();
    root = root.child(chip(
        p,
        "new-rule",
        "添加判断条件",
        Some(&g::PLUS),
        true,
        move |s, _| {
            s.workflows.change(|v| {
                let n = &mut v["definition"]["nodes"][i];
                if !n["cases"].is_array() {
                    n["cases"] = json!([])
                }
                n["cases"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"path":"incoming.result.approved","equals":true,"exit":exit}))
            })
        },
    ));
    root.child(assign(
        m,
        p,
        &format!("{base}/otherwise"),
        "都不匹配",
        "",
        exits(n),
    ))
}
fn special(m: &State, p: &Pal, n: &Value, i: usize) -> El {
    let base = format!("/definition/nodes/{i}");
    let mut root = section();
    match st(n, "kind") {
        "main" => root = root.child(help(
            p,
            "从当前会话发起流程，同时派发已连接的出口。所有 Agent 节点的任务提示词将在启动前验证。",
        )),
        "dispatch" => {
            root = root.child(help(
                p,
                "将输入同时发送给所有已连接的出口，由引擎自动推进。",
            ))
        }
        "condition" => root = root.child(condition(m, p, n, i, None)),
        "join" => {
            let opts = nodes(m.def())
                .into_iter()
                .filter(|(id, _)| *id != m.selected)
                .collect();
            let sources: HashSet<_> = items(&m.def()["edges"])
                .iter()
                .filter(|e| e["to"] == n["id"] || e["onLimit"] == n["id"])
                .filter_map(|e| e["from"][0].as_str().map(str::to_string))
                .collect();
            let mut scope = options(&[("branches", "本批分支 / 列表项")]);
            if !sources.is_empty()
                && node(m.def(), st(n, "scope")).is_none_or(|n| n["forEach"].is_null())
            {
                scope.push(("nodes".into(), "已连接的来源节点".into()))
            }
            root = root
                .child(item(
                    p,
                    "等待方式",
                    select(
                        m,
                        p,
                        "wait",
                        "等待方式",
                        n["wait"].as_str().unwrap_or("all"),
                        options(&[
                            ("all", "全部来源"),
                            ("firstValid", "首个合格结果"),
                            ("quorum", "达到指定份数"),
                        ]),
                        |m, v| {
                            m.edit(|n| {
                                n["wait"] = json!(v);
                                if v == "quorum" && n["quorum"].is_null() {
                                    n["quorum"] = json!(1)
                                }
                            })
                        },
                    ),
                ))
                .child(assign(m, p, &format!("{base}/scope"), "所属分派", "", opts))
                .child(item(
                    p,
                    "汇合范围",
                    select(
                        m,
                        p,
                        "scope",
                        "汇合范围",
                        if items(&n["sources"]).is_empty() {
                            "branches"
                        } else {
                            "nodes"
                        },
                        scope,
                        move |m, v| {
                            m.edit(|n| {
                                if v == "nodes" {
                                    n["sources"] = json!(sources)
                                } else {
                                    remove(n, "sources")
                                }
                            })
                        },
                    ),
                ));
            for id in items(&n["sources"]).iter().filter_map(Value::as_str) {
                root = root.child(muted_label(p, name(m.def(), id)))
            }
            if n["wait"] == "quorum" {
                root = root.child(step(m, p, &format!("{base}/quorum"), "所需份数", 1, 10000))
            }
            root = root
                .child(assign(
                    m,
                    p,
                    &format!("{base}/remaining"),
                    "其余来源",
                    "continue",
                    options(&[("continue", "继续执行"), ("cancel", "结果足够后取消")]),
                ))
                .child(help(p, "等待本次实际分派的分支，或列表中的各项。"))
        }
        "call" => {
            let mut choices = options(&[("", "选择已保存的流程")]);
            let current = if n["ref"]["id"].is_string() {
                format!("{}@{}", id_of(&n["ref"]), n["ref"]["revision"])
            } else {
                String::new()
            };
            choices.extend(
                m.templates
                    .iter()
                    .filter(|v| v["id"] != m.def()["id"])
                    .map(|v| {
                        (
                            format!("{}@{}", id_of(v), v["revision"]),
                            format!("{} · v{}", st(v, "name"), v["revision"]),
                        )
                    }),
            );
            root = root
                .child(item(
                    p,
                    "引用流程",
                    select(
                        m,
                        p,
                        "template",
                        "选择已保存的流程",
                        &current,
                        choices,
                        |m, k| {
                            let template = m
                                .templates
                                .iter()
                                .find(|t| format!("{}@{}", id_of(t), t["revision"]) == k)
                                .cloned();
                            m.edit(|n| {
                                let Some(t) = template else {
                                    remove(n, "ref");
                                    n["input"] = json!({});
                                    n["exitMap"] = json!({});
                                    return;
                                };
                                n["ref"] = json!({"id":t["id"],"revision":t["revision"]});
                                let d = &t["definition"];
                                let mut map = json!({});
                                let mut input = json!({});
                                if let Some(o) = d["inputs"].as_object() {
                                    for key in o.keys() {
                                        input[key] = if n["input"][key].is_null() {
                                            json!("")
                                        } else {
                                            n["input"][key].clone()
                                        }
                                    }
                                }
                                for e in items(&d["edges"]).iter().filter(|e| e["to"] == "$return")
                                {
                                    if let Some(src) = node(d, e["from"][0].as_str().unwrap_or(""))
                                        && let Some(port) = items(&src["exits"])
                                            .iter()
                                            .find(|v| v["id"] == e["from"][1])
                                    {
                                        let key = st(port, "name");
                                        map[key] = json!(
                                            n["exitMap"][key]
                                                .as_str()
                                                .unwrap_or(id_of(&n["exits"][0]))
                                        )
                                    }
                                }
                                n["input"] = input;
                                n["exitMap"] = map
                            })
                        },
                    ),
                ))
                .child(help(
                    p,
                    "本次引用固定到所选修订。模板以后更新，不会改动这次流程。",
                ))
                .child(heading(p, "子流程输入映射"))
                .child(input(m, p, &format!("{base}/input"), "{}", 62.));
            if let Some(o) = n["exitMap"].as_object().filter(|o| !o.is_empty()) {
                for k in o.keys() {
                    root = root.child(assign(
                        m,
                        p,
                        &format!("{base}/exitMap/{}", escaped(k)),
                        k,
                        "",
                        exits(n),
                    ))
                }
            } else {
                root = root.child(heading(p, "子流程出口映射")).child(input(
                    m,
                    p,
                    &format!("{base}/exitMap"),
                    "{}",
                    58.,
                ))
            }
        }
        _ => (),
    }
    root
}
fn routes(m: &State, p: &Pal, n: &Value, i: usize) -> El {
    let agent = n["kind"] == "agent";
    let mut root = section()
        .child(separator(p))
        .child(heading(p, "出口与路由"));
    if agent {
        root = root.child(item(
            p,
            "出口选择",
            segments(
                m,
                p,
                "exit-mode",
                n["exitMode"].as_str().unwrap_or("one"),
                &[("one", "单选"), ("some", "多选")],
                |m, v| m.edit(|n| n["exitMode"] = json!(v)),
            ),
        ))
    }
    for (j, e) in items(&n["exits"]).iter().enumerate() {
        let id = id_of(e).to_string();
        let source = id_of(n).to_string();
        let mut block = box_row(p).key(format!("port-{id}"));
        let edge = items(&m.def()["edges"])
            .iter()
            .position(|x| x["from"][0] == source && x["from"][1] == id);
        let dest = edge.map(|k| st(&m.def()["edges"][k], "to")).unwrap_or("");
        if agent {
            let selected = m.expanded.contains(&id);
            let k = id.clone();
            block = block.child(
                action(p, "expand", "编辑出口", move |s, _| {
                    if !s.workflows.expanded.remove(&k) {
                        s.workflows.expanded.insert(k.clone());
                    }
                })
                .w_full()
                .px(0.)
                .child(label(st(e, "name"), NAV, p.text))
                .child(space())
                .child(muted_label(p, name(m.def(), dest)))
                .child(
                    icon(
                        if selected {
                            &g::CHEVRON_UP
                        } else {
                            &g::CHEVRON_DOWN
                        },
                        12.,
                    )
                    .color(sub(p)),
                ),
            );
            if !selected {
                root = root.child(block);
                continue;
            }
        }
        let mut head = row()
            .w_full()
            .gap(6.)
            .center_y()
            .child(el().size(7., 7.).radius(4.).fill(p.info))
            .child(field(
                m,
                p,
                &format!("/definition/nodes/{i}/exits/{j}/name"),
                "出口名称",
                22.,
                false,
            ));
        if can_remove(n, &id) {
            let k = id.clone();
            let src = source.clone();
            head = head.child(
                tool(p, "remove", "删除出口", &g::TRASH_2, move |s, _| {
                    s.workflows.change(|v| {
                        let d = &mut v["definition"];
                        connect(d, &src, &k, "", false);
                        d["nodes"][i]["exits"]
                            .as_array_mut()
                            .unwrap()
                            .retain(|e| e["id"] != k);
                    })
                })
                .size(24., 24.),
            )
        }
        block = block.child(head).child(
            row()
                .w_full()
                .gap(4.)
                .child(icon(&g::CHEVRON_RIGHT, 13.).color(sub(p)).mt(9.))
                .child(col().grow(1.).min_w(0.).child(select(
                    m,
                    p,
                    &id,
                    "连接到",
                    dest,
                    targets(m.def()),
                    {
                        let id = id.clone();
                        move |m, v| {
                            m.change(|d| {
                                connect(&mut d["definition"], &source, &id, v, false);
                            })
                        }
                    },
                ))),
        );
        if let Some(k) = edge {
            block = block.child(chip(
                p,
                "edge",
                "查看连线",
                Some(&g::ARROW_UP_RIGHT),
                false,
                move |s, _| s.workflows.select_edge(k, false),
            ))
        } else {
            block = block.child(label("此出口还没连线。", SMALL, p.danger))
        }
        root = root.child(block)
    }
    if agent
        && !items(&m.def()["edges"])
            .iter()
            .any(|e| e["from"][0] == n["id"])
    {
        let id = id_of(n).to_owned();
        let exit = id_of(&n["exits"][0]).to_owned();
        root = root.child(
            chip(
                p,
                "downstream",
                "添加下游节点",
                Some(&g::PLUS),
                false,
                move |s, _| {
                    let m = &mut s.workflows;
                    let loc = &m.layout()["nodes"][&id];
                    let point = (float(loc, "x") + 362., float(loc, "y"));
                    m.link = Some((id.clone(), exit.clone(), false));
                    m.add("agent", point);
                    m.canvas.fit()
                },
            )
            .w_full()
            .center()
            .border(1., p.border_muted),
        )
    }
    if n["kind"] != "join" || items(&n["exits"]).is_empty() {
        root = root.child(
            chip(
                p,
                "outlet",
                "添加出口",
                Some(&g::PLUS),
                false,
                |s, _| {
                    s.workflows.edit(|n| {
                        outlet(n);
                    })
                },
            )
            .w_full()
            .center()
            .border(1., p.border_muted),
        )
    }
    root
}
fn edge_detail(m: &State, p: &Pal, i: usize, limit: bool) -> El {
    let d = m.def();
    let e = &d["edges"][i];
    let src = e["from"][0].as_str().unwrap_or("");
    let ex = e["from"][1].as_str().unwrap_or("");
    let mut root = section().child(heading(
        p,
        &format!(
            "{}  →  {}",
            name(d, src),
            name(d, st(e, if limit { "onLimit" } else { "to" }))
        ),
    ));
    if let Some(idx) = index(d, src) {
        let n = &d["nodes"][idx];
        if let Some(j) = items(&n["exits"]).iter().position(|v| v["id"] == ex) {
            root = root.child(heading(p, "出口名称")).child(input(
                m,
                p,
                &format!("/definition/nodes/{idx}/exits/{j}/name"),
                "出口名称",
                20.,
            ))
        }
        if n["kind"] == "condition" {
            root = root.child(condition(m, p, n, idx, Some(ex)))
        }
    }
    let mut opts = targets(d);
    opts.remove(0);
    root = root.child(assign(
        m,
        p,
        &format!("/definition/edges/{i}/to"),
        "连接到",
        "",
        opts.clone(),
    ));
    if !limit && !st(e, "to").starts_with('$') {
        root = root.child(chip(
            p,
            "insert",
            "在线上插入节点",
            Some(&g::PLUS),
            false,
            move |s, _| {
                let m = &mut s.workflows;
                m.insert = Some(i);
                m.add("agent", m.canvas.center());
                m.arrange()
            },
        ))
    }
    if e["maxTraversals"].is_number()
        || reachable(d, st(e, "to"), false).contains(src)
        || src == st(e, "to")
    {
        root = root.child(heading(p, "回环熔断"));
        if e["maxTraversals"].is_number() {
            root = root
                .child(step(
                    m,
                    p,
                    &format!("/definition/edges/{i}/maxTraversals"),
                    "最大回环轮次",
                    1,
                    1000,
                ))
                .child(assign(
                    m,
                    p,
                    &format!("/definition/edges/{i}/onLimit"),
                    "超限后去向",
                    "",
                    opts,
                ))
                .child(chip(
                    p,
                    "unset",
                    "移除回环上限",
                    None,
                    false,
                    move |s, _| {
                        s.workflows.change(|v| {
                            let e = &mut v["definition"]["edges"][i];
                            remove(e, "onLimit");
                            remove(e, "maxTraversals")
                        })
                    },
                ))
        } else {
            root = root.child(chip(
                p,
                "limit",
                "启用默认 2 轮上限",
                None,
                true,
                move |s, _| {
                    s.workflows.change(|v| {
                        let e = &mut v["definition"]["edges"][i];
                        e["maxTraversals"] = json!(2);
                        e["onLimit"] = json!("$return_needs_decision")
                    })
                },
            ))
        }
    }
    let key = edge_key(e, limit);
    if m.layout()["edgeRoutes"][&key].is_object() {
        root = root.child(chip(
            p,
            "reset",
            "重置走向",
            Some(&g::ROTATE_CCW),
            false,
            move |s, _| {
                s.workflows
                    .change(|v| remove(&mut v["layout"]["edgeRoutes"], &key))
            },
        ))
    }
    root.child(chip(
        p,
        "unlink",
        "删除连线",
        Some(&g::TRASH_2),
        false,
        |s, _| s.workflows.delete(),
    ))
}
fn overview(m: &State, p: &Pal, issues: &[Value]) -> El {
    let d = m.def();
    let title = st(d, "name");
    let copy = format!("@{title}");
    let mut root = section()
        .child(label(title, TITLE, p.text))
        .child(heading(p, "流程描述"))
        .child(input(m, p, "/definition/description", "流程描述", 63.))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(icon(&g::WORKFLOW, 13.).color(p.info))
                .child(label(&copy, SMALL, p.info))
                .child(space())
                .child(tool(
                    p,
                    "ref",
                    "复制流程引用",
                    &g::COPY,
                    move |_, tx| tx.copy(copy.clone()),
                )),
        )
        .child(separator(p))
        .child(heading(p, "拓扑概览"));
    let mut stats = row().w_full().gap(6.);
    for (k, n) in [
        ("节点", items(&d["nodes"]).len()),
        ("连线", items(&d["edges"]).len()),
        (
            "产出字段",
            items(&d["nodes"])
                .iter()
                .map(|n| n["outputs"].as_object().map_or(0, |o| o.len()))
                .sum(),
        ),
    ] {
        stats = stats.child(
            col()
                .grow(1.)
                .w(0.)
                .padding(10.)
                .gap(2.)
                .fill(p.hover)
                .radius(10.)
                .child(label(&n.to_string(), font(18., 620.), p.text))
                .child(muted_label(p, k)),
        )
    }
    root = root.child(stats).child(heading(p, "节点健康度"));
    for n in items(&d["nodes"]) {
        let id = id_of(n).to_owned();
        let problem = issues.iter().any(|x| x["nodeId"] == id);
        root = root.child(
            action(p, &id.clone(), st(n, "name"), move |s, _| {
                s.workflows.select(&id);
                s.workflows.canvas.locate(&id)
            })
            .w_full()
            .child(
                el().size(7., 7.)
                    .radius(5.)
                    .fill(if problem { p.warning } else { p.success }),
            )
            .child(label(st(n, "name"), SMALL, p.text))
            .child(space())
            .child(icon(&g::CHEVRON_RIGHT, 12.).color(sub(p))),
        )
    }
    root = root
        .child(help(
            p,
            &format!(
                "最多并行 {} 个任务 · 超时 {} 分钟",
                d["limits"]["maxParallel"].as_u64().unwrap_or(8),
                d["limits"]["timeoutMs"].as_u64().unwrap_or(3600000) / 60000
            ),
        ))
        .child(separator(p))
        .child(heading(p, "图谱与变量体检"));
    for (i, issue) in issues.iter().enumerate() {
        let v = issue.clone();
        root = root.child(
            action(p, &i.to_string(), "定位", move |s, _| {
                s.workflows.issue(Some(&v))
            })
            .w_full()
            .child(
                label(
                    st(issue, "message"),
                    SMALL,
                    if issue["warning"] == true {
                        p.warning
                    } else {
                        p.danger
                    },
                )
                .help(st(issue, "message").to_owned()),
            ),
        )
    }
    if issues.is_empty() {
        root = root.child(label("拓扑就绪", SMALL, p.success))
    }
    root
}
pub(super) fn resize(p: &Pal, width: f32) -> El {
    el().key("wf-resize")
        .pin(Some(-3.), Some(0.), None, Some(0.))
        .w(7.)
        .cursor(rune::Cursor::ResizeColumn)
        .hover(p.info.alpha(0.16))
        .on_drag(move |s: &mut Desktop, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                d.data = width
            }
            s.workflows.width = (d.data - d.dx).clamp(310., 620.);
            if d.phase == rune::Phase::Up {
                s.workflows.persist()
            }
            tx.instant()
        })
}
fn node_menu(m: &State, p: &Pal, w: f32, i: usize) -> El {
    let options = nodes(m.def());
    let height = (30. * options.len() as f32).clamp(32., 210.);
    let mut entries = col().w_full();
    for (id, title) in options {
        let current = id == m.selected;
        entries = entries.child(
            action(p, &format!("target-{id}"), &title, move |s, _| {
                let m = &mut s.workflows;
                m.menu.clear();
                m.select(&id);
            })
            .w_full()
            .fill(if current {
                p.info.alpha(0.09)
            } else {
                p.hover.alpha(0.)
            })
            .child(
                label(&title, SMALL, if current { p.info } else { p.text })
                    .grow(1.)
                    .w(0.),
            )
            .children(current.then(|| icon(&g::CHECK, 13.).color(p.info))),
        );
    }
    pop(p, "wf-node-picker", (w - 28.).min(310.))
        .absolute(12., 42.)
        .child(
            col()
                .w_full()
                .padding(6.)
                .gap(5.)
                .child(muted_label(p, "节点名称"))
                .child(input(
                    m,
                    p,
                    &format!("/definition/nodes/{i}/name"),
                    "节点名称",
                    21.,
                )),
        )
        .child(separator(p))
        .child(
            col()
                .w_full()
                .h(height)
                .child(scroll(p, "wf-choose-node", entries)),
        )
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32, issues: &[Value]) -> El {
    let m = &s.workflows;
    let d = m.def();
    let mut heading_area = col().px(16.).py(12.).w_full().gap(10.);
    let chooser = || {
        select(
            m,
            p,
            "node-list",
            "选择节点",
            &m.selected,
            nodes(d),
            |m, id| {
                m.select(id);
                m.canvas.locate(id)
            },
        )
    };
    let body = if let Some((i, limit)) = m.edge.filter(|(i, _)| *i < items(&d["edges"]).len()) {
        heading_area = heading_area.child(label("连线属性", TITLE, p.text));
        edge_detail(m, p, i, limit)
    } else if let Some(i) = index(d, &m.selected) {
        let n = &d["nodes"][i];
        let k = st(n, "kind");
        let id = id_of(n).to_string();
        let role = n["role"].as_str().unwrap_or("控制节点");
        let mut head = row()
            .gap(4.)
            .w_full()
            .center_y()
            .h(28.)
            .child(
                action(p, "current-node", "选择节点", |s, _| {
                    let m = &mut s.workflows;
                    m.menu = if m.menu == "node-picker" {
                        String::new()
                    } else {
                        "node-picker".into()
                    };
                })
                .h(28.)
                .px(0.)
                .gap(6.)
                .min_w(0.)
                .shrink()
                .child(el().size(6., 6.).radius(3.).fill(canvas::tone(p, n)))
                .child(
                    label(name(d, &id), font(14., 500.), p.text)
                        .shrink()
                        .min_w(0.),
                )
                .child(icon(&g::CHEVRON_DOWN, 13.).color(sub(p))),
            )
            .child(
                label(&role.to_uppercase(), font(10., 400.), sub(p))
                    .help(role.to_owned())
                    .shrink()
                    .min_w(0.),
            )
            .child(space())
            .child(
                row()
                    .center_y()
                    .child(
                        tool(p, "locate", "定位居中", &g::SCAN, move |s, _| {
                            s.workflows.canvas.locate(&id)
                        })
                        .size(26., 26.),
                    )
                    .children((k != "main").then(|| {
                        tool(p, "duplicate", "克隆节点", &g::COPY, |s, _| {
                            s.workflows.duplicate()
                        })
                        .size(26., 26.)
                    }))
                    .children((k != "main").then(|| {
                        tool(p, "delete", "删除节点", &g::TRASH_2, |s, _| {
                            s.workflows.delete()
                        })
                        .size(26., 26.)
                    })),
            );
        if m.locked() {
            head = head.inert()
        }
        heading_area = heading_area.child(head);
        let mut body = section();
        if k == "agent" {
            heading_area = heading_area.child(segments(
                m,
                p,
                "inspector",
                m.tab,
                &[
                    ("instructions", "指令与角色"),
                    (
                        "output",
                        &match n["outputs"].as_object().map(|v| v.len()).unwrap_or(0) {
                            0 => "输出与流转".to_owned(),
                            n => format!("输出与流转  {n}"),
                        },
                    ),
                    ("environment", "环境与容错"),
                ],
                |m, key| {
                    m.menu.clear();
                    m.tab = match key {
                        "output" => "output",
                        "environment" => "environment",
                        _ => "instructions",
                    }
                },
            ));
            body = body.child(match m.tab {
                "output" => output(m, p, n, i),
                "environment" => environment(s, p, n, i),
                _ => instructions(m, p, n, i),
            })
        } else {
            body = body.child(special(m, p, n, i))
        }
        for issue in issues
            .iter()
            .filter(|v| v["nodeId"] == n["id"] && v["exitId"].is_null())
        {
            body = body.child(
                text(st(issue, "message").to_string())
                    .wrap_anywhere()
                    .w_full()
                    .font(SMALL)
                    .color(if issue["warning"] == true {
                        p.warning
                    } else {
                        p.danger
                    }),
            )
        }
        if k != "agent" || m.tab == "output" {
            body = body.child(routes(m, p, n, i))
        }
        body
    } else {
        heading_area = heading_area.child(
            row()
                .w_full()
                .gap(9.)
                .child(label("流程概览", TITLE, p.text).pt(4.))
                .child(col().min_w(0.).grow(1.).child(chooser())),
        );
        overview(m, p, issues)
    };
    let key = format!("wf-inspect-{}-{}-{:?}", m.selected, m.tab, m.edge);
    let mut panel = col()
        .key("wf-inspector")
        .w(w)
        .h_full()
        .fill(chrome(p))
        .border(1., p.border_muted)
        .child(heading_area)
        .child(separator(p))
        .child(scroll(
            p,
            &key,
            appear(s, body.key(key.clone()).px(16.).pt(14.).pb(20.)),
        ))
        .child(resize(p, w));
    if m.locked() {
        panel = panel.inert()
    } else if m.menu == "node-picker"
        && let Some(i) = index(d, &m.selected)
    {
        panel = panel
            .child(scrim(|s, _| s.workflows.menu.clear()))
            .child(node_menu(m, p, w, i))
    }
    panel
}
