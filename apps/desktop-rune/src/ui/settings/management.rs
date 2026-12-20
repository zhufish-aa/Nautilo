//! Shared native implementation of ProviderToolsPanel, SkillWorkbench and McpWorkbench.
use super::{primitives::*, *};
use crate::settings_api::daemon;
use std::collections::HashSet;
mod details;
mod editor;
mod imports;
mod safety;
mod sync;
mod workbench;
const SOURCES: [&str; 5] = ["builtin", "local", "plugin", "custom", "unknown"];
const HEAVY: TextStyle = settings_font(22., 650.).lh(27.5);
const SUB: TextStyle = settings_font(11.5, 500.).lh(17.);
const TINY: TextStyle = settings_font(11., 450.).lh(16.);
const DETAIL_IN: &[rune::Beat] = &[
    rune::Beat::new(0.).translate(0., 5.).opacity(0.),
    rune::Beat::new(0.06).translate(0., 1.6).opacity(0.7),
    rune::Beat::new(0.18),
];
const SWITCH_IN: &[rune::Beat] = &[
    rune::Beat::new(0.).translate(0., 6.).opacity(0.),
    rune::Beat::new(0.08).translate(0., 1.).opacity(0.82),
    rune::Beat::new(0.22),
];
const DRAWER_IN: &[rune::Beat] = &[
    rune::Beat::new(0.).translate(100., 0.).opacity(0.),
    rune::Beat::new(0.07).translate(26., 0.).opacity(0.83),
    rune::Beat::new(0.26),
];
#[derive(Default)]
pub(super) struct Library {
    rows: Vec<Entry>,
    pub(super) modal: &'static str,
    collapsed: HashSet<&'static str>,
    view: &'static str,
    source: String,
    transport: String,
    copy_from: String,
    hover: (String, String),
    hot: &'static str,
    spot: Option<rune::Live<[f32; 2]>>,
    dropping: bool,
    copied: String,
    until: f64,
    revealed: String,
    source_view: bool,
    edit: editor::Editor,
    import: imports::Import,
    sync: sync::Sync,
}
struct Entry {
    index: usize,
    kind: &'static str,
    origin: String,
    path: String,
    search: String,
    name_key: String,
}
fn skill(m: &State) -> bool {
    m.page == "skills"
}
fn kind(m: &State) -> &'static str {
    if skill(m) { "skill" } else { "mcp" }
}
fn rows(m: &State) -> &[Value] {
    items(&m.data["rows"])
}
fn providers(m: &State) -> &[Value] {
    items(&m.data["providers"])
}
fn pid(v: &Value) -> &str {
    daemon(str_at(v, "providerId"))
}
fn id(v: &Value) -> &str {
    str_at(v, "id")
}
fn name(v: &Value) -> &str {
    str_at(v, "name")
}
fn ready(m: &State) -> Vec<&Value> {
    providers(m)
        .iter()
        .filter(|v| harness::ready(m, pid(v)))
        .collect()
}
fn http(v: &Value) -> bool {
    v["mcp"]["transport"] == "http"
}
fn target(m: &State) -> &str {
    if !m.target.is_empty() {
        &m.target
    } else {
        providers(m).first().map(pid).unwrap_or_default()
    }
}
fn target_name<'a>(m: &'a State, key: &'a str) -> &'a str {
    providers(m)
        .iter()
        .find(|v| pid(v) == key)
        .map(name)
        .unwrap_or(key)
}
fn enabled(v: &Value, key: &str) -> bool {
    v["enabled"] == true && items(&v["providerIds"]).iter().any(|k| k == key)
}
fn active(v: &Value) -> Vec<&str> {
    if v["enabled"] != true {
        return vec![];
    }
    let mut seen = HashSet::new();
    items(&v["providerIds"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| seen.insert(*id))
        .collect()
}
fn desc(v: &Value) -> &str {
    clean(str_at(v, "description"))
}
fn clean(s: &str) -> &str {
    match s.trim() {
        ">" | "|" | "|-" | "|+" | ">-" | ">+" => "",
        other => other,
    }
}
fn origin_name(m: &State, k: &str) -> &'static str {
    match k {
        "builtin" => m.title("Nautilo 内置", "Built into Nautilo"),
        "local" => m.title("本机导入", "Imported locally"),
        "plugin" => m.title("来自插件", "From plugins"),
        "custom" => m.title("手动创建", "Created manually"),
        _ => m.title("来源未记录", "Source not recorded"),
    }
}
fn origin(v: &Value) -> (&'static str, String, String) {
    if v["origin"].is_object() {
        let o = &v["origin"];
        let k = str_at(o, "kind");
        let source = if k == "native" {
            "local"
        } else {
            SOURCES.into_iter().find(|x| *x == k).unwrap_or("unknown")
        };
        return (source, str_at(o, "label").into(), str_at(o, "path").into());
    }
    let from = clean(str_at(&v["skill"], "source"));
    let dir = str_at(&v["skill"], "resourceDir").trim();
    let path = if !dir.is_empty() {
        dir
    } else if std::path::Path::new(from).is_absolute()
        || from.starts_with('/')
        || from.starts_with("~/")
        || from.starts_with("~\\")
    {
        from
    } else {
        ""
    };
    let normalized = if path.is_empty() { from } else { path }.replace('\\', "/");
    let lower = normalized.to_lowercase();
    if items(&v["tags"]).iter().any(|x| x == "builtin")
        || matches!(
            from.to_ascii_lowercase().as_str(),
            "builtin" | "built in" | "built-in" | "内置"
        )
    {
        return ("builtin", "Nautilo".into(), path.into());
    }
    let parts = normalized.split('/').collect::<Vec<_>>();
    if let Some(pos) = parts.iter().position(|v| v.eq_ignore_ascii_case("plugins")) {
        let i = if parts
            .get(pos + 1)
            .is_some_and(|x| x.eq_ignore_ascii_case("cache"))
            && parts.len() > pos + 3
        {
            pos + 3
        } else {
            pos + 1
        };
        if let Some(k) = parts.get(i) {
            return ("plugin", k.to_string(), path.into());
        }
    }
    if !path.is_empty() {
        let owner = [
            ("/.codex/", "Codex"),
            ("/.claude/", "Claude Code"),
            ("/.kimi-code/", "Kimi Code"),
            ("/.omp/", "Oh My Pi"),
            ("/.pi/", "Pi"),
            ("/.config/opencode/", "OpenCode"),
        ]
        .into_iter()
        .find(|(tag, _)| lower.contains(tag))
        .map(|(_, owner)| owner)
        .unwrap_or_default();
        return ("local", owner.into(), path.into());
    }
    if matches!(
        from.to_ascii_lowercase().as_str(),
        "custom" | "手动创建" | "自定义"
    ) {
        ("custom", "".into(), "".into())
    } else if from.is_empty() {
        ("unknown", "".into(), "".into())
    } else {
        ("local", from.into(), "".into())
    }
}
fn tokens(v: &Value) -> usize {
    let mut n = 0usize;
    let mut cjk = 0;
    for c in name(v)
        .chars()
        .chain(std::iter::once(' '))
        .chain(desc(v).chars())
    {
        n += 1;
        if matches!(c as u32,0x3400..=0x9fff|0x20000..=0x323af|0xf900..=0xfaff|0x3041..=0x30ff|0x1100..=0x11ff|0x3130..=0x318f|0xac00..=0xd7af)
        {
            cjk += 1;
        }
    }
    cjk + (n - cjk).div_ceil(4)
}
pub(super) fn loaded(m: &mut State) {
    if !providers(m).iter().any(|p| pid(p) == target(m)) {
        m.target.clear()
    }
    let mut filtered = rows(m)
        .iter()
        .enumerate()
        .filter(|(_, v)| v["kind"] == kind(m))
        .map(|(index, v)| {
            let (kind, origin, path) = origin(v);
            let mut search = [
                name(v),
                str_at(v, "description"),
                origin_name(m, kind),
                &origin,
                &path,
                if http(v) { "http" } else { "stdio" },
                str_at(&v["mcp"], if http(v) { "url" } else { "command" }),
            ]
            .join(" ");
            for tag in items(&v["tags"]).iter().filter_map(Value::as_str) {
                search.push(' ');
                search.push_str(tag)
            }
            Entry {
                index,
                kind,
                origin,
                path,
                search: search.to_lowercase(),
                name_key: name(v).to_lowercase(),
            }
        })
        .collect::<Vec<_>>();
    filtered.sort_by(|a, b| a.name_key.cmp(&b.name_key));
    m.library.rows = filtered;
    let errors = items(&m.data["errors"]);
    if !errors.is_empty() {
        m.error = format!(
            "{} {} · {}",
            errors.len(),
            m.title("项启用设置保存失败", "changes failed"),
            errors[0].as_str().unwrap_or("")
        )
    }
    if matches!(m.library.modal, "editor" | "delete") {
        reset(m)
    }
}
fn inventory(m: &State) -> impl Iterator<Item = &Value> {
    m.library.rows.iter().map(|e| &rows(m)[e.index])
}
fn groups(m: &State) -> Vec<(&'static str, Vec<&Entry>)> {
    let terms = m.value("search").to_lowercase();
    let terms = terms.split_whitespace().collect::<Vec<_>>();
    let ready = ready(m);
    let lib = &m.library;
    let view = if lib.view == "missing" && !inventory(m).any(|v| desc(v).is_empty()) {
        ""
    } else {
        lib.view
    };
    let mut groups = Vec::new();
    for k in SOURCES {
        if !matches!(lib.source.as_str(), "" | "all") && lib.source != k {
            continue;
        }
        let mut entries = Vec::new();
        for entry in &lib.rows {
            if entry.kind != k {
                continue;
            }
            let v = &rows(m)[entry.index];
            let on = if m.tab == "matrix" {
                ready.iter().any(|a| enabled(v, pid(a)))
            } else {
                enabled(v, target(m))
            };
            if (view == "enabled" && !on)
                || (view == "disabled" && on)
                || (view == "missing" && !desc(v).is_empty())
                || (!skill(m)
                    && !matches!(lib.transport.as_str(), "" | "all")
                    && http(v) != (lib.transport == "http"))
                || terms.iter().any(|q| !entry.search.contains(q))
            {
                continue;
            }
            entries.push(entry)
        }
        if !entries.is_empty() {
            groups.push((k, entries))
        }
    }
    groups
}
fn selected<'a>(m: &State, g: &[(&str, Vec<&'a Entry>)]) -> Option<&'a Entry> {
    g.iter()
        .flat_map(|(_, items)| items)
        .find(|e| id(&rows(m)[e.index]) == m.selected)
        .or_else(|| g.first()?.1.first())
        .copied()
}
fn pick(s: &mut Desktop, k: &str, narrow: bool, tx: &mut Tx) {
    let m = &mut s.settings;
    if m.selected != k {
        m.library.copied.clear();
        m.library.source_view = false;
        m.library.revealed.clear();
        m.diag = Default::default();
        m.put("diag-query", "")
    }
    m.selected = k.into();
    if m.tab == "matrix" {
        if let Some(entry) = m.library.rows.iter().find(|e| id(&rows(m)[e.index]) == k) {
            m.library.collapsed.remove(entry.kind);
        }
        m.tab.clear();
        m.library.hover = Default::default();
        tx.scroll_into_view(format!("tool-{k}"))
    }
    if narrow {
        m.library.modal = "drawer"
    }
}
fn bindings(s: &mut Desktop, ids: &[String], targets: &[String], on: bool) {
    let changes = inventory(&s.settings)
        .filter(|v| ids.iter().any(|k| k == id(v)))
        .filter_map(|v| {
            let targets = targets
                .iter()
                .filter(|k| !k.is_empty() && enabled(v, k) != on)
                .collect::<Vec<_>>();
            (!targets.is_empty()).then(|| json!({"id":v["id"],"targets":targets,"enabled":on}))
        })
        .collect::<Vec<_>>();
    if !changes.is_empty() {
        request(s, "capBindings", json!({"changes":changes}))
    }
}
fn plan(s: &mut Desktop, overwrite: bool) {
    let m = &mut s.settings;
    let from = std::mem::take(&mut m.library.copy_from);
    m.library.modal = "";
    let to = target(m);
    if from.is_empty() || from == to || to.is_empty() {
        return;
    }
    let changes = inventory(m)
        .filter_map(|v| {
            let on = enabled(v, &from);
            ((on || overwrite) && enabled(v, to) != on)
                .then(|| json!({"id":v["id"],"targets":[to],"enabled":on}))
        })
        .collect::<Vec<_>>();
    if !changes.is_empty() {
        request(s, "capBindings", json!({"changes":changes}))
    }
}
fn reset(m: &mut State) {
    m.library.modal = "";
    m.library.revealed.clear();
    m.library.copy_from.clear();
    m.library.sync.clear_view();
    m.library.edit = Default::default();
    m.library.import = Default::default();
    m.draft = Value::Null;
    m.menu = None;
    m.fields
        .retain(|k, _| !k.starts_with("cap-") && k != "import-query");
}
pub(super) fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    let m = &mut s.settings;
    if m.busy && m.library.modal != "drawer" {
        return;
    }
    if m.library.modal == "drawer" {
        tx.focus(format!("tool-{}", m.selected), false)
    } else if m.library.modal == "copy" {
        tx.focus("pref-copy-plan", false)
    }
    m.error.clear();
    reset(m)
}
pub(super) fn parsed(s: &mut Desktop, serial: u64, rev: u64, key: &str, reply: Value) -> bool {
    imports::parsed(s, serial, rev, key, reply)
}
pub(super) fn editor_file(s: &mut Desktop, data: &Value) {
    editor::file(s, data)
}
pub(super) fn received(m: &mut State, op: &str, data: &mut Value) -> bool {
    if m.library.modal == "editor" && op == "capParse" {
        editor::parsed(m, data.take());
        return true;
    }
    match op {
        "capParse" | "capDiscover" | "capScan" | "capImport" | "capFile" => {
            imports::received(m, op, data.take())
        }
        "inventory" | "syncPreview" | "syncApply" | "syncUndo" => sync::received(m, data.take()),
        _ => return false,
    }
    true
}

fn result<'a>(m: &'a State, v: &Value) -> &'a Value {
    m.checks.result(v)
}
fn health(m: &State, p: &Pal, v: &Value) -> Option<Color> {
    if m.checks.checking(v) {
        return Some(p.info);
    }
    match str_at(result(m, v), "state") {
        "passed" => Some(p.success),
        "warning" => Some(p.warning),
        "failed" => Some(p.danger),
        _ => None,
    }
}
fn batch(s: &mut Desktop, _: &mut Tx) {
    let m = &s.settings;
    let enabled_only = inventory(m).any(|v| enabled(v, target(m)));
    let targets = inventory(m)
        .filter(|v| !enabled_only || enabled(v, target(m)))
        .map(diagnostics::store::Target::for_row)
        .collect();
    diagnostics::store::batch(s, targets)
}
pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let m = &mut s.settings;
    if !matches!(m.page, "skills" | "mcp") {
        return false;
    }
    let mut dirty = false;
    if m.library.modal == "sync" && m.library.sync.jump {
        tx.scroll_into_view("sync-plan");
        m.library.sync.jump = false;
        dirty = true
    }
    if m.library.modal == "import" {
        dirty |= imports::poll(s, now, tx);
        return dirty;
    }
    if !m.diag.copied.is_empty() {
        if now >= m.diag.copy_until {
            m.diag.copied.clear();
            dirty = true
        } else {
            tx.wake_at(m.diag.copy_until)
        }
    }
    if !m.library.copied.is_empty() {
        if now >= m.library.until {
            m.library.copied.clear();
            dirty = true
        } else {
            tx.wake_at(m.library.until)
        }
    }
    dirty
}
pub(super) fn spot(s: &Desktop, p: &Pal, b: El, k: &'static str) -> El {
    if s.reduce_motion {
        return b;
    }
    let mut b = b
        .clip_soft(0.)
        .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
            let m = &mut s.settings.library;
            if inside {
                m.hot = k;
                m.spot
                    .get_or_insert_with(|| rune::Live::new([-999., -999.]));
            } else if m.hot == k {
                m.hot = ""
            }
        });
    if s.settings.library.hot == k
        && let Some(spot) = &s.settings.library.spot
    {
        b = b
            .child(
                el().size(640., 640.)
                    .absolute(0., 0.)
                    .live_offset(spot)
                    .radial_gradient(
                        [0.5, 0.5],
                        [320., 320.],
                        [(0., p.info.alpha(0.068)), (1., p.info.alpha(0.))],
                    )
                    .inert(),
            )
            .on_pointer_move_local(|s: &mut Desktop, e, tx| {
                if let Some(spot) = &s.settings.library.spot {
                    spot.set([e.x - 320., e.y - 320.]);
                    tx.live_only()
                }
            })
    }
    b
}
fn tint(p: &Pal, k: &str) -> Color {
    match k {
        "builtin" => p.info,
        "local" => Color::srgb(if p.dark { 0x67c8ff } else { 0x127fae }),
        "plugin" => Color::srgb(if p.dark { 0xb39af6 } else { 0x7956cb }),
        "custom" => p.success,
        _ => p.faint,
    }
}
fn glyph(k: &str) -> &'static Icon {
    match k {
        "builtin" => &g::SPARKLES,
        "local" => &g::FOLDER_CODE,
        "plugin" => &g::PUZZLE,
        "custom" => &g::WAND2,
        _ => &g::LAYERS3,
    }
}
fn pill(t: &str, c: Color) -> El {
    row()
        .h(18.)
        .px(6.)
        .min_w(18.)
        .center()
        .fill(c.alpha(0.1))
        .radius(9.)
        .child(label(t, TINY, c))
}
fn disabled(b: El, off: bool) -> El {
    b.disabled(off).opacity(if off { 0.42 } else { 1. })
}
fn provider_options(m: &State, skip: &str) -> Vec<(String, String)> {
    providers(m)
        .iter()
        .filter(|v| pid(v) != skip)
        .map(|v| (pid(v).into(), name(v).into()))
        .collect()
}
fn mode(m: &State, p: &Pal, w: f32) -> El {
    let matrix = m.tab == "matrix";
    let mut strip = row()
        .key("cap-mode")
        .role("group")
        .label(if skill(m) {
            m.title("技能视图", "Skill views")
        } else {
            m.title("MCP 视图", "MCP views")
        })
        .padding(3.)
        .radius(9.)
        .fill(p.hover);
    for (k, ic, title, on) in [
        (
            "bench",
            &g::LAYOUT_PANEL_LEFT,
            m.title("工作台", "Workbench"),
            !matrix,
        ),
        (
            "matrix",
            &g::GRID3X3,
            m.title("多 Harness 矩阵", "Harness matrix"),
            matrix,
        ),
    ] {
        let ink = if on { p.text } else { p.faint };
        let mut b = row()
            .key(format!("pref-mode-{k}"))
            .motion(Spring::NONE)
            .label(title)
            .role("tab")
            .focusable(true)
            .center()
            .gap(6.)
            .w(((w - 8.) * 0.5).clamp(80., if m.english() { 142. } else { 131. }))
            .h(26.);
        if on {
            b = b.child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(6.)
                    .fill(p.layer1)
                    .box_shadow(shadow(p, 1., 4., 0.10, 0.2))
                    .matched("cap-mode-active")
                    .matched_in_place()
                    .matched_motion(ease(0.2))
                    .inert(),
            )
        }
        strip = strip.child(
            b.child(icon(ic, 13.).color(ink))
                .child(label(title, SMALL, ink))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    let m = &mut s.settings;
                    m.tab = if k == "matrix" { "matrix" } else { "" }.into();
                    m.library.hover = Default::default();
                    m.library.copy_from.clear();
                    tx.animated()
                }),
        )
    }
    strip
}
fn header(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let title = if skill(m) {
        m.title("Skills 技能", "Skills")
    } else {
        m.title("MCP 服务", "MCP servers")
    };
    let actions = row()
        .center_y()
        .gap(8.)
        .flex_wrap()
        .disabled(m.busy)
        .child(
            btn(
                p,
                "native-sync",
                m.title("原生同步", "Native sync"),
                Some(&g::REFRESH_CW),
                false,
                sync::open,
            )
            .h(32.),
        )
        .child(
            btn(
                p,
                "import",
                m.title("导入", "Import"),
                Some(&g::IMPORT),
                false,
                |s, _| imports::open(s, None),
            )
            .h(32.),
        )
        .child(plugins::blue(
            p,
            "create-tool",
            if skill(m) {
                m.title("添加 Skill", "Add Skill")
            } else {
                m.title("添加 MCP", "Add MCP")
            },
            Some(&g::PLUS),
            editor::create,
        ));
    let heading = row()
        .gap(16.)
        .center_y()
        .flex_wrap()
        .child(label(title, HEAVY, p.text))
        .child(mode(m, p, w));
    if w < if m.english() { 780. } else { 680. } {
        col()
            .w_full()
            .gap(10.)
            .items_start()
            .child(heading)
            .child(actions)
    } else {
        row()
            .w_full()
            .center_y()
            .gap(10.)
            .child(heading)
            .child(space())
            .child(actions)
    }
}
fn copy_popover(m: &State, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let from = &m.library.copy_from;
    let mut actions = row().w_full().gap(6.);
    for (replace, txt) in [
        (false, m.title("合并启用项", "Merge enabled")),
        (true, m.title("覆盖方案", "Replace plan")),
    ] {
        actions = actions.child(disabled(
            btn(
                p,
                if replace { "replace" } else { "merge" },
                txt,
                None,
                false,
                move |s, _| plan(s, replace),
            )
            .h(32.)
            .px(6.)
            .grow(1.),
            m.busy || from.is_empty(),
        ))
    }
    let panel = col()
        .w_full()
        .gap(8.)
        .child(select(
            m,
            p,
            "copy-from",
            from,
            m.title("选择来源 Harness", "Choose source Harness"),
            provider_options(m, target(m)),
            |s, v| s.settings.library.copy_from = v,
        ))
        .child(actions);
    popover(
        p,
        size,
        "pref-copy-plan",
        if m.english() { 294. } else { 260. },
        102.,
        panel,
        dismiss,
    )
}
fn deck(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let lib = &m.library;
    let all = lib.rows.len();
    let key = target(m);
    let compact = w <= 820.;
    let stack = w <= 640.;
    let first = if compact {
        w - 2.
    } else {
        (w - 4.) * 1.25 / 3.15
    };
    let second = if stack {
        w - 2.
    } else if compact {
        (w - 3.) * 0.5
    } else {
        (w - 4.) / 3.15
    };
    let third = if compact {
        second
    } else {
        (w - 4.) - first - second
    };
    let cell = |width: f32| col().w(width).min_w(0.).px(20.).py(15.).justify_center();
    let current = select(
        m,
        p,
        "target",
        key,
        "Harness",
        provider_options(m, ""),
        |s, k| {
            s.settings.target = k;
            s.settings.library.copy_from.clear()
        },
    )
    .h(32.)
    .pl(34.);
    let harness = col()
        .w((first - 40. - if m.english() { 118. } else { 98. }).clamp(72., 188.))
        .min_w(0.)
        .shrink()
        .child(current)
        .child(avatar(s, p, key, 18., 16.).absolute(9., 7.).inert());
    let controls = cell(first)
        .gap(9.)
        .child(label(
            m.title("目标 Harness", "Target Harness"),
            SUB,
            p.faint,
        ))
        .child(
            row().w_full().gap(8.).center_y().child(harness).child(
                btn(
                    p,
                    "copy-plan",
                    m.title("复制方案", "Copy plan"),
                    Some(&g::COPY),
                    false,
                    |s, _| s.settings.library.modal = "copy",
                )
                .h(32.)
                .px(8.),
            ),
        );
    let enabled_count = inventory(m).filter(|v| enabled(v, key)).count();
    let missing = inventory(m).filter(|v| desc(v).is_empty()).count();
    let http_count = inventory(m).filter(|v| http(v)).count();
    let other = if skill(m) {
        inventory(m)
            .filter(|v| !enabled(v, key) && desc(v).is_empty())
            .count()
    } else {
        inventory(m).filter(|v| enabled(v, key) && http(v)).count()
    };
    let primary = if skill(m) {
        enabled_count
    } else {
        enabled_count - other
    };
    let summary = SOURCES[..4]
        .iter()
        .zip([
            m.title("内置", "Built-in"),
            m.title("本机", "Local"),
            m.title("插件", "Plugins"),
            m.title("自定义", "Custom"),
        ])
        .filter_map(|(k, t)| {
            let count = lib.rows.iter().filter(|e| e.kind == *k).count();
            (count > 0).then(|| format!("{t} {count}"))
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let summary = if !skill(m) && all > 0 {
        format!(
            "STDIO {} · HTTP {http_count}{}{}",
            all - http_count,
            if summary.is_empty() { "" } else { " · " },
            summary
        )
    } else if summary.is_empty() {
        if skill(m) {
            m.title("暂无技能记录", "No skills yet")
        } else {
            m.title("暂无 MCP 服务配置", "No MCP servers configured")
        }
        .into()
    } else {
        summary
    };
    let ink = if enabled_count > 0 { p.info } else { p.faint };
    let mut bar = row().h(4.).w_full().radius(2.).gap(1.).fill(p.hover);
    for (n, c) in [
        (primary, p.info),
        (
            other,
            if skill(m) {
                p.warning.alpha(0.74)
            } else {
                p.success
            },
        ),
    ] {
        if n > 0 {
            bar = bar.child(
                el().w(((second - 41.) * n as f32 / all.max(1) as f32).max(0.))
                    .h(4.)
                    .radius(2.)
                    .fill(c),
            )
        }
    }
    let enabled_cell = cell(second)
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(el().size(6., 6.).radius(3.).fill(ink))
                .child(label(
                    if skill(m) {
                        m.title("已启用技能", "Enabled skills")
                    } else {
                        m.title("已启用 MCP 服务", "Enabled MCP servers")
                    },
                    SUB,
                    p.faint,
                )),
        )
        .child(
            row()
                .items_end()
                .mt(4.)
                .gap(4.)
                .child(label(
                    &enabled_count.to_string(),
                    HEAVY,
                    if enabled_count > 0 { p.info } else { p.text },
                ))
                .child(label(&format!("/ {all}"), SMALL, p.faint).mb(2.)),
        )
        .child(bar.mt(7.))
        .child(label(&summary, TINY, p.faint).mt(6.).help(summary));
    let mut last = cell(third);
    if skill(m) {
        let n: usize = inventory(m).filter(|v| enabled(v, key)).map(tokens).sum();
        let hint = if missing > 0 {
            format!(
                "{missing} {}",
                m.title("项缺少触发说明", "missing description")
            )
        } else {
            m.title("所有技能触发说明完整", "All skill descriptions complete")
                .into()
        };
        last=last.child(row().center_y().gap(6.).child(icon(&g::SPARKLES,11.).color(p.info)).child(label(m.title("索引开销估算","Estimated index"),SUB,p.faint)))
         .child(row().mt(4.).gap(5.).items_end().child(label(&format!("~{n}"),HEAVY,if n>=1000{p.warning}else{p.text})).child(label("tok",SMALL,p.faint).mb(2.))
           .help(m.title("按已启用技能的名称和描述估算。中日韩字符约 1 Token，其他字符约 4 个计 1 Token。实际用量取决于模型。","Estimated from enabled names and descriptions. About one token per CJK character or four other characters. Actual counts depend on the model.")))
         .child(label(&hint,TINY,p.faint).mt(6.))
    } else {
        let mut passed = 0;
        let mut failed = 0;
        let mut checked = 0;
        let mut tools = 0;
        for v in inventory(m) {
            let r = result(m, v);
            match str_at(r, "state") {
                "passed" => passed += 1,
                "failed" => failed += 1,
                "warning" => {}
                _ => continue,
            }
            checked += 1;
            tools += r["toolCount"]
                .as_u64()
                .unwrap_or_else(|| items(&r["tools"]).len() as u64)
        }
        let running = m.checks.progress().is_some();
        let action = if let Some((done, total)) = m.checks.progress() {
            format!("{} {done}/{total}", m.title("检测中", "Checking"))
        } else if enabled_count > 0 {
            m.title("检测已启用", "Check enabled").into()
        } else {
            m.title("全部检测", "Check all").into()
        };
        let mut stat = row().gap(5.).items_end().mt(4.);
        if checked == 0 {
            stat = stat.child(label(m.title("未检测", "Idle"), HEAVY, p.text))
        } else {
            stat = stat
                .child(label(
                    &passed.to_string(),
                    HEAVY,
                    if failed > 0 {
                        p.warning
                    } else if passed > 0 {
                        p.info
                    } else {
                        p.text
                    },
                ))
                .child(label(m.title("正常", "ok"), SMALL, p.faint).mb(2.));
            if failed > 0 {
                stat = stat
                    .child(label("·", SMALL, p.faint).mb(2.))
                    .child(label(&failed.to_string(), HEAVY, p.danger))
                    .child(label(m.title("异常", "err"), SMALL, p.faint).mb(2.))
            }
        }
        let mut sub = if checked == 0 {
            m.title(
                "点击右侧一键验证服务握手与可用工具",
                "Verify server handshakes and discover tools",
            )
            .to_owned()
        } else {
            format!("{} {checked} / {all}", m.title("已检", "Checked"))
        };
        if tools > 0 {
            sub += &if m.english() {
                format!(" · {tools} tools")
            } else {
                format!(" · 发现 {tools} 个工具")
            }
        }
        last = last
            .child(
                row()
                    .w_full()
                    .gap(5.)
                    .center_y()
                    .child(icon(&g::ACTIVITY, 11.).color(p.info))
                    .child(label(m.title("连通性诊断", "Connectivity"), SUB, p.faint))
                    .child(space())
                    .child(disabled(
                        ghost(p, "batch", &action, Some(&g::REFRESH_CW), batch)
                            .px(3.)
                            .h(22.),
                        running || all == 0,
                    )),
            )
            .child(stat)
            .child(label(&sub, TINY, p.faint).help(sub).mt(6.))
    }
    let line = || el().w(1.).fill(p.border_muted);
    let mut body = card(p)
        .key("tool-kpi")
        .role("group")
        .label(if skill(m) {
            m.title("当前技能配置概览", "Skill configuration overview")
        } else {
            m.title("当前 MCP 配置概览", "MCP configuration overview")
        })
        .radius(13.);
    if compact {
        body = body.child(controls).child(rule(p));
        body = if stack {
            body.child(enabled_cell).child(rule(p)).child(last)
        } else {
            body.child(
                row()
                    .w_full()
                    .items_stretch()
                    .child(enabled_cell)
                    .child(line())
                    .child(last),
            )
        }
    } else {
        body = body.child(
            row()
                .w_full()
                .items_stretch()
                .child(controls)
                .child(line())
                .child(enabled_cell)
                .child(line())
                .child(last),
        )
    }
    if !s.reduce_motion {
        body = body.sequence(Sequence::new(SWITCH_IN).release())
    }
    spot(s, p, body, "kpi")
}

fn toolbar(m: &State, p: &Pal, w: f32) -> El {
    let lib = &m.library;
    let ready = ready(m);
    let n = lib.rows.len();
    let count = inventory(m)
        .filter(|v| {
            if m.tab == "matrix" {
                ready.iter().any(|a| enabled(v, pid(a)))
            } else {
                enabled(v, target(m))
            }
        })
        .count();
    let missing = if skill(m) {
        inventory(m).filter(|v| desc(v).is_empty()).count()
    } else {
        0
    };
    let view = if lib.view == "missing" && missing == 0 {
        ""
    } else {
        lib.view
    };
    let mut tabs = row()
        .role("tablist")
        .label(m.title("启用状态", "Enabled status"))
        .gap(if w < 650. { 10. } else { 20. })
        .flex_wrap()
        .center_y();
    for (k, title, n) in [
        ("", m.title("全部", "All"), n),
        ("enabled", m.title("已启用", "Enabled"), count),
        ("disabled", m.title("未启用", "Disabled"), n - count),
        (
            "missing",
            m.title("缺触发说明", "Missing description"),
            missing,
        ),
    ] {
        if k == "missing" && missing == 0 {
            continue;
        }
        let active = view == k;
        let warn = k == "missing";
        let mut b = row()
            .key(format!("cap-view-{k}"))
            .role("tab")
            .checked(active)
            .label(title)
            .focusable(true)
            .center_y()
            .h(38.)
            .pt(4.)
            .pb(9.)
            .px(2.)
            .gap(7.)
            .motion(Spring::NONE);
        if warn {
            b = b.child(el().size(5., 5.).radius(3.).fill(p.warning))
        }
        if active {
            b = b.child(
                el().pin(Some(0.), None, Some(0.), Some(0.))
                    .h(2.)
                    .fill(p.info)
                    .matched("cap-view")
                    .matched_in_place()
                    .matched_motion(ease(0.18))
                    .inert(),
            )
        }
        tabs = tabs.child(
            b.child(label(title, NAV, if active { p.text } else { p.faint }))
                .child(pill(
                    &n.to_string(),
                    if warn {
                        p.warning
                    } else if active {
                        p.info
                    } else {
                        p.faint
                    },
                ))
                .on_press(move |s: &mut Desktop, _: &mut Tx| s.settings.library.view = k),
        )
    }
    let need = if skill(m) { 446. } else { 566. };
    let oneline =
        w > need + if missing > 0 { 365. } else { 245. } + if m.english() { 100. } else { 0. };
    let mut filters = row()
        .w(if oneline { need } else { w })
        .gap(8.)
        .center_y()
        .pb(9.);
    let mut search = field(
        m,
        p,
        "search",
        if skill(m) {
            m.title(
                "搜索名称、描述、标签或来源...",
                "Search names, descriptions, tags or sources...",
            )
        } else {
            m.title(
                "搜索服务名、命令、地址或来源...",
                "Search server name, command, URL or source...",
            )
        },
    )
    .h(32.)
    .pr(8.);
    if m.value("search").is_empty() {
        search = search.child(
            el().size(18., 18.)
                .radius(4.)
                .border(1., p.border_muted)
                .center()
                .child(label("/", META, p.faint)),
        )
    } else {
        search = search.child(
            icbutton(
                p,
                "clear-query",
                m.title("清空搜索", "Clear search"),
                &g::X,
                |s, tx| {
                    s.settings.put("search", "");
                    tx.focus("pref-field-search", false)
                },
            )
            .size(20., 20.),
        )
    }
    if w < if skill(m) { 340. } else { 445. } {
        filters = col().w_full().gap(8.).pb(9.).child(search)
    } else {
        filters = filters.child(flex(search))
    }
    if !skill(m) {
        let title = m.title("全部协议", "All transports");
        filters = filters.child(
            col().w(112.).child(
                select(
                    m,
                    p,
                    "transport",
                    &lib.transport,
                    title,
                    options(&[("all", title), ("stdio", "STDIO"), ("http", "HTTP")]),
                    |s, k| s.settings.library.transport = k,
                )
                .label(m.title("筛选协议", "Filter transport"))
                .h(32.),
            ),
        )
    }
    let all = m.title("所有来源", "All sources");
    let mut opts = options(&[("all", all)]);
    opts.extend(
        ["builtin", "plugin", "local", "custom", "unknown"]
            .map(|k| (k.to_string(), origin_name(m, k).to_string())),
    );
    filters = filters.child(
        col().w(148.).child(
            select(m, p, "source", &lib.source, all, opts, |s, k| {
                s.settings.library.source = k
            })
            .label(m.title("筛选来源", "Filter source"))
            .h(32.),
        ),
    );
    let line = if oneline {
        row()
            .w_full()
            .items_end()
            .child(tabs)
            .child(space())
            .child(filters)
    } else {
        col().w_full().gap(10.).child(tabs).child(filters)
    };
    col().w_full().child(line).child(rule(p))
}
fn group(p: &Pal, title: &str, content: El) -> El {
    col()
        .w_full()
        .gap(6.)
        .child(label(title, settings_font(12., 500.).lh(18.), p.muted))
        .child(content)
}
fn segment(
    p: &Pal,
    key: &str,
    value: &str,
    choices: &[(&'static str, &str)],
    f: fn(&mut Desktop, &'static str),
) -> El {
    let mut b = row()
        .min_w(0.)
        .gap(2.)
        .padding(3.)
        .center_y()
        .radius(8.)
        .fill(p.hover);
    for &(k, title) in choices {
        let on = k == value;
        let mut t = row()
            .w(0.)
            .min_w(0.)
            .grow(1.)
            .px(5.)
            .h(28.)
            .center()
            .role("tab")
            .label(title.to_string())
            .key(format!("pref-{key}-{k}"))
            .focusable(true)
            .motion(Spring::NONE);
        if on {
            t = t.child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(5.)
                    .fill(p.layer1)
                    .box_shadow(shadow(p, 1., 3., 0.08, 0.2))
                    .inert()
                    .matched(format!("cap-slide-{key}"))
                    .matched_in_place()
                    .matched_motion(ease(0.17)),
            )
        }
        b = b.child(
            t.child(label(title, SUB, if on { p.text } else { p.faint }))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    f(s, k);
                    tx.animated()
                }),
        )
    }
    b
}
fn area(m: &State, p: &Pal, k: &'static str, hint: &str, h: f32, mono: bool) -> El {
    let empty = TextEdit::new("");
    let edit = m.fields.get(k).unwrap_or(&empty);
    let font = if mono {
        settings_font(12.5, 410.).lh(20.)
    } else {
        settings_font(13., 410.).lh(20.)
    };
    let input = opencode_ui::style::field(edit, font)
        .key(format!("pref-field-{k}"))
        .spellcheck(false)
        .label(hint.to_owned())
        .color(p.text)
        .selection_style(p.field_selection)
        .w_full()
        .h((h - 20.).max(24.))
        .placeholder(hint.to_owned(), p.faint)
        .on_edit(move |s: &mut Desktop| {
            s.settings
                .fields
                .entry(k.into())
                .or_insert_with(|| TextEdit::new(""))
        });
    col()
        .w_full()
        .h(h)
        .px(12.)
        .py(9.)
        .radius(8.)
        .fill(p.layer1)
        .border(1., if edit.focused { p.info } else { p.border })
        .clip_soft(0.)
        .child(bind(m, k, input))
}
pub(super) fn bind(m: &State, k: &str, input: El) -> El {
    match m.library.modal {
        "import" => imports::bind(m, k, input),
        "editor" => editor::bind(m, k, input),
        _ => input,
    }
}
fn file_picker(s: &mut Desktop, tx: &mut Tx, json: bool) {
    let serial = s.settings.serial;
    let modal = s.settings.library.modal;
    let opts = rune::FileDialogOptions {
        title: if json {
            s.settings.title("选择 JSON 文件", "Choose JSON file")
        } else {
            s.settings.title("导入 .md 文件", "Import .md file")
        }
        .into(),
        directory: s.preferences_dir.clone(),
        ..Default::default()
    }
    .add_to_recent(false);
    let opts = if json {
        opts.filter("JSON", &["json"])
    } else {
        opts.filter("Markdown", &["md", "markdown"])
    };
    tx.open_file(opts, move |s: &mut Desktop, result, _: &mut Tx| {
        if serial != s.settings.serial || s.settings.library.modal != modal {
            return;
        }
        match result {
            Ok(Some(path)) => request(s, "capFile", json!({"path":path})),
            Err(e) => s.settings.error = e.to_string(),
            _ => {}
        }
    })
}
fn modal(s: &Desktop, p: &Pal, key: &str, mut panel: El) -> Vec<El> {
    panel = panel
        .key(format!("pref-dialog-{key}"))
        .motion(Spring::NONE)
        .modal_tx(true, dismiss)
        .clip_soft(0.)
        .radius(14.)
        .border(1., p.border_muted)
        .fill(p.layer1)
        .box_shadow(shadow(p, 16., 55., 0.23, 0.50));
    if !s.reduce_motion {
        panel = panel.sequence(Sequence::new(motion::ACTIVE).release())
    }
    vec![
        el().key(format!("pref-overlay-{key}"))
            .pin(Some(0.), Some(30.), Some(0.), Some(0.))
            .fill(Color::BLACK.alpha(if p.dark { 0.48 } else { 0.22 }))
            .center()
            .on_press(dismiss)
            .child(panel),
    ]
}
fn close_button(m: &State, p: &Pal) -> El {
    icbutton(p, "close-dialog", m.title("关闭", "Close"), &g::X, dismiss).disabled(m.busy)
}
pub(super) fn failed(m: &mut State) {
    if m.library.modal == "sync" {
        sync::failed(m)
    }
    if m.library.modal == "editor" {
        editor::failed(m)
    }
}
pub(super) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    if m.library.dropping {
        return vec![
            col()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .inert()
                .center()
                .fill(p.layer1.alpha(0.7))
                .child(
                    col()
                        .center()
                        .gap(4.)
                        .px(32.)
                        .py(24.)
                        .border(2., p.info.alpha(0.5))
                        .border_dash(4., 4.)
                        .radius(16.)
                        .fill(p.layer1)
                        .child(label(
                            m.title("松开即可导入", "Drop to import"),
                            HEADING,
                            p.text,
                        ))
                        .child(label(
                            m.title(
                                "支持 .md（Skills）与 .json（MCP 配置）",
                                "Supports .md (Skills) and .json (MCP configs)",
                            ),
                            SMALL,
                            p.faint,
                        )),
                ),
        ];
    }
    match m.library.modal {
        "copy" => copy_popover(m, p, size),
        "editor" => editor::dialog_view(s, p, size),
        "import" => imports::dialog_view(s, p, size),
        "sync" => sync::dialog_view(s, p, size),
        "drawer" => details::drawer(s, p, size),
        "delete" => {
            let k = name(&m.draft);
            let message = if m.english() {
                format!(
                    "Permanently delete “{k}”? Provider sessions will no longer be able to use this capability."
                )
            } else {
                format!("将永久删除「{k}」，相关 Provider 的会话将无法再使用该能力。")
            };
            let actions = row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(space())
                .child(ghost(
                    p,
                    "decline",
                    m.title("取消", "Cancel"),
                    None,
                    dismiss,
                ))
                .child(
                    row()
                        .key("pref-confirm")
                        .h(34.)
                        .px(13.)
                        .center()
                        .radius(8.)
                        .fill(p.danger)
                        .child(label(m.title("删除", "Remove"), NAV, Color::WHITE))
                        .on_press(|s: &mut Desktop, _: &mut Tx| {
                            let id = s.settings.draft["id"].clone();
                            request(s, "delete", json!({"capabilityId":id}))
                        }),
                )
                .disabled(m.busy);
            dialog(
                s,
                p,
                size,
                480.,
                "cap-delete",
                m.title("删除能力", "Delete capability"),
                "",
                muted(&message, p).font(REGULAR),
                actions,
                dismiss,
            )
        }
        _ => Vec::new(),
    }
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let mut root = col()
        .w_full()
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .gap(16.)
        .child(header(s, p, w));
    if m.tab != "matrix" {
        root = root.child(deck(s, p, w))
    }
    root = root.child(toolbar(m, p, w).key("tool-toolbar"));
    let groups = groups(m);
    let loading = m.busy && m.data.is_null();
    let mut surface = if loading {
        let mut list = card(p).w_full().padding(16.).gap(10.);
        for _ in 0..5 {
            list = list.child(el().h(52.).w_full().radius(9.).fill(p.hover))
        }
        list
    } else if m.tab == "matrix" {
        workbench::matrix(s, p, w, &groups)
    } else {
        workbench::bench(s, p, w, &groups)
    };
    if !s.reduce_motion {
        surface = surface.sequence(Sequence::new(SWITCH_IN).release())
    }
    root.child(
        surface
            .key(if loading {
                "tool-loading"
            } else if m.tab == "matrix" {
                "tool-matrix"
            } else if groups.is_empty() {
                "tool-empty"
            } else {
                "tool-bench"
            })
            .h(0.)
            .min_h(0.)
            .grow(1.),
    )
    .on_drop_hover_within(|s: &mut Desktop, over, _: &mut Tx| {
        s.settings.library.dropping = over && s.settings.library.modal.is_empty()
    })
    .on_drop_files(
        |s: &mut Desktop, files: &[std::path::PathBuf], _: &mut Tx| {
            s.settings.library.dropping = false;
            if let Some(path) = files.first()
                && s.settings.library.modal.is_empty()
                && !s.settings.busy
                && matches!(
                    path.extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase()
                        .as_str(),
                    "json" | "md" | "markdown"
                )
            {
                imports::open(s, Some(path))
            }
        },
    )
}
#[cfg(test)]
pub(super) fn fixture(s: &mut Desktop, page: &str) {
    let m = &mut s.settings;
    if let Some(v) = items(&m.data["rows"]).iter().find(|v| v["id"] == "local") {
        m.checks.record(diagnostics::store::Target::for_row(v),json!({"state":"passed","toolCount":8,"elapsedMs":218,"tools":[{"name":"read_file","description":"读取文件内容"}]}));
    }
    match page {
        "skill-matrix" | "mcp-matrix" => m.tab = "matrix".into(),
        "skill-copy" => m.library.modal = "copy",
        "skill-drawer" | "mcp-drawer" => m.library.modal = "drawer",
        "skill-edit" | "mcp-edit" => {
            let v = inventory(m).next().cloned();
            editor::open(s, v, false, &mut Tx::default())
        }
        "mcp-add" => editor::create(s, &mut Tx::default()),
        "skill-sync" => {
            m.library.modal = "sync";
            sync::received(
                m,
                json!({"inventory":{"resources":[{"source":"builtin","name":"code-review","kind":"skill","id":"review","providerIds":["codex"]},{"source":"local","name":"project-notes","kind":"skill","sourcePath":"D:/Example/skills/project-notes/SKILL.md","id":"notes","providerIds":["codex","deepseek"]}],"targets":[{"label":"Codex","id":"codex","providerId":"codex","skillDirectory":"D:/Example/skills"}]}}),
            )
        }
        "skill-import" | "mcp-import" | "skill-dir" | "mcp-preview" => imports::fixture(s, page),
        _ => {}
    }
}
