//! CapabilityImportDialog. Preview and confirm the exact input the Core parsed.
use super::*;
mod preview;
mod source;

#[derive(Default)]
pub(in crate::ui::settings) struct Import {
    mcp: bool,
    mcp_source: &'static str,
    skill_source: &'static str,
    stage: u8,
    conflict: &'static str,
    provider_ids: Vec<String>,
    skipped: HashSet<usize>,
    expanded: HashSet<usize>,
    picked: HashSet<&'static str>,
    skill_file: String,
    json_file: String,
    reveal: bool,
    drag: bool,
    due: Option<f64>,
    pending: u64,
    revision: u64,
    accepted: Option<(u64, &'static str, String)>,
    preview: Value,
    sources: Value,
    scan: Value,
    report: Value,
    structure: source::Structure,
    masked: String,
}
impl Import {
    fn source(&self) -> &'static str {
        if self.mcp {
            self.mcp_source
        } else {
            self.skill_source
        }
    }
    fn parse_key(&self) -> Option<(&'static str, &'static str)> {
        match self.source() {
            "paste" => Some(("mcpJson", "cap-json")),
            "command" => Some(("mcpCommand", "cap-command")),
            "file" => Some(("skillMarkdown", "cap-markdown")),
            _ => None,
        }
    }
    fn accepted(&self, m: &State) -> bool {
        let Some((method, k)) = self.parse_key() else {
            return true;
        };
        self.accepted.as_ref().is_some_and(|(rev, source, data)| {
            self.revision == *rev && *source == method && data == m.value(k)
        })
    }
    fn invalidate(&mut self) {
        self.revision += 1;
        self.pending = 0;
        self.due = None;
        self.accepted = None;
        self.preview = Value::Null;
        self.skipped.clear();
        self.expanded.clear()
    }
}
struct Template {
    id: &'static str,
    name: &'static str,
    tag: &'static str,
    desc: (&'static str, &'static str),
    cmd: &'static str,
    args: &'static [&'static str],
    field: (&'static str, &'static str),
    hint: &'static str,
}
// Keep the commands and required argument slots aligned with lib/mcp-templates.ts.
const TEMPLATES: &[Template] = &[
    Template {
        id: "filesystem",
        name: "Filesystem",
        desc: (
            "读写指定目录下的文件",
            "Read and write files under a chosen directory",
        ),
        tag: "files",
        cmd: "npx",
        args: &["-y", "@modelcontextprotocol/server-filesystem", ""],
        field: ("允许访问的目录", "Directory to expose"),
        hint: "D:\\work\\project",
    },
    Template {
        id: "git",
        name: "Git",
        desc: (
            "读取提交历史、diff 与分支信息",
            "Read commit history, diffs and branches",
        ),
        tag: "git",
        cmd: "uvx",
        args: &["mcp-server-git", "--repository", ""],
        field: ("Git 仓库路径", "Git repository path"),
        hint: "D:\\work\\project",
    },
    Template {
        id: "fetch",
        name: "Fetch",
        desc: (
            "抓取网页并转成 Markdown",
            "Fetch a web page and convert it to Markdown",
        ),
        tag: "web",
        cmd: "uvx",
        args: &["mcp-server-fetch"],
        field: ("", ""),
        hint: "",
    },
    Template {
        id: "memory",
        name: "Memory",
        desc: (
            "基于知识图谱的长期记忆",
            "Long-term memory backed by a knowledge graph",
        ),
        tag: "memory",
        cmd: "npx",
        args: &["-y", "@modelcontextprotocol/server-memory"],
        field: ("", ""),
        hint: "",
    },
    Template {
        id: "sequential-thinking",
        name: "Sequential Thinking",
        desc: (
            "把复杂问题拆成可回溯的思考步骤",
            "Break a hard problem into revisable thinking steps",
        ),
        tag: "reasoning",
        cmd: "npx",
        args: &["-y", "@modelcontextprotocol/server-sequential-thinking"],
        field: ("", ""),
        hint: "",
    },
    Template {
        id: "time",
        name: "Time",
        desc: (
            "当前时间查询与时区换算",
            "Current time and timezone conversion",
        ),
        tag: "time",
        cmd: "uvx",
        args: &["mcp-server-time", "--local-timezone", "Asia/Shanghai"],
        field: ("本地时区", "Local timezone"),
        hint: "Asia/Shanghai",
    },
    Template {
        id: "sqlite",
        name: "SQLite",
        desc: ("查询本地 SQLite 数据库", "Query a local SQLite database"),
        tag: "database",
        cmd: "uvx",
        args: &["mcp-server-sqlite", "--db-path", ""],
        field: ("数据库文件", "Database file"),
        hint: "D:\\work\\app.db",
    },
    Template {
        id: "playwright",
        name: "Playwright",
        desc: (
            "用真实浏览器访问和操作页面",
            "Drive a real browser to visit and operate pages",
        ),
        tag: "browser",
        cmd: "npx",
        args: &["-y", "@playwright/mcp"],
        field: ("", ""),
        hint: "",
    },
    Template {
        id: "everything",
        name: "Everything",
        desc: (
            "官方示例服务，用来验证 MCP 是否连通",
            "The official demo server, for checking MCP connectivity",
        ),
        tag: "demo",
        cmd: "npx",
        args: &["-y", "@modelcontextprotocol/server-everything"],
        field: ("", ""),
        hint: "",
    },
];
fn from_template(m: &State, t: &Template) -> Option<Value> {
    let mut args = t.args.to_vec();
    if !t.hint.is_empty() {
        let value = m.value(&format!("cap-template-{}", t.id)).trim();
        if value.is_empty() {
            return None;
        }
        args[2] = value
    }
    Some(
        json!({"name":t.name,"description":m.title(t.desc.0,t.desc.1),"tags":[t.tag],"mcp":{"transport":"stdio","command":t.cmd,"args":args},"enabled":true,"warnings":[]}),
    )
}
fn set_text(m: &mut State, k: &str, v: &str) {
    m.put(k, v);
    if k == "cap-markdown" {
        m.library.import.structure = source::structure(v)
    }
    if k == "cap-json" {
        m.library.import.masked = mask_json(v)
    }
}
fn mask_json(v: &str) -> String {
    if v.trim().is_empty() {
        return String::new();
    }
    serde_json::from_str(v)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&safety::masked(&v, "")).ok())
        .unwrap_or_else(|| safety::MASK.into())
}
fn invalidate(m: &mut State, when: f64) {
    let imp = &mut m.library.import;
    imp.invalidate();
    m.error.clear();
    if let Some((_, k)) = imp.parse_key()
        && m.fields.get(k).is_some_and(|v| !v.text.trim().is_empty())
    {
        imp.due = Some(when)
    }
}
fn source_changed(s: &mut Desktop, tx: &mut Tx) {
    let clock = s.clock;
    invalidate(&mut s.settings, clock + 0.25);
    if let Some(due) = s.settings.library.import.due {
        tx.wake_at(due)
    }
}
pub(super) fn bind(_m: &State, k: &str, input: El) -> El {
    if !matches!(k, "cap-markdown" | "cap-json" | "cap-command" | "cap-dir") {
        return input;
    }
    let key = k.to_string();
    input.on_input_change(move |s: &mut Desktop, tx: &mut Tx| {
        let m = &mut s.settings;
        match key.as_str() {
            "cap-markdown" => {
                m.library.import.structure = source::structure(m.value(&key));
                m.library.import.skill_file.clear()
            }
            "cap-dir" => m.library.import.scan = Value::Null,
            "cap-json" => m.library.import.json_file.clear(),
            _ => {}
        }
        source_changed(s, tx)
    })
}
pub(super) fn open(s: &mut Desktop, path: Option<&std::path::PathBuf>) {
    let m = &mut s.settings;
    reset(m);
    m.library.modal = "import";
    m.error.clear();
    let to = target(m);
    m.library.import = Import {
        mcp: !skill(m),
        mcp_source: "paste",
        skill_source: "file",
        conflict: "skip",
        provider_ids: if to.is_empty() {
            vec![]
        } else {
            vec![to.to_string()]
        },
        ..Default::default()
    };
    if let Some(path) = path {
        request(s, "capFile", json!({"path":path}))
    }
}
pub(super) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let m = &mut s.settings;
    let imp = &mut m.library.import;
    let Some(due) = imp.due else { return false };
    if now < due {
        tx.wake_at(due);
        return false;
    }
    imp.due = None;
    let Some((source, k)) = imp.parse_key() else {
        return false;
    };
    let file = if k == "cap-markdown" {
        Some(&imp.skill_file)
    } else {
        None
    };
    let serial = s.counter + 1;
    imp.pending = serial;
    let rev = imp.revision;
    let payload = json!({"source":source,"fileName":file,"text":m.value(k)});
    let page = m.page;
    s.command(
        Action::SettingsRead(serial, "capParse", k.to_string(), rev),
        "settings",
        json!({"page":page,"operation":"capParse","sessionId":null,"payload":payload}),
    );
    true
}
pub(super) fn parsed(s: &mut Desktop, serial: u64, rev: u64, key: &str, mut reply: Value) -> bool {
    let m = &mut s.settings;
    if m.library.modal != "import"
        || m.library.import.pending != serial
        || m.library.import.revision != rev
    {
        return false;
    }
    let Some((source, k)) = m.library.import.parse_key() else {
        return false;
    };
    if k != key {
        return false;
    }
    m.library.import.pending = 0;
    if !str_at(&reply, "error").is_empty() {
        m.error = m
            .title(
                "配置解析失败，请检查格式后重试。",
                "Could not parse this configuration. Check its format and retry.",
            )
            .into();
        return true;
    }
    m.error.clear();
    m.library.import.accepted = Some((rev, source, m.value(k).to_owned()));
    m.library.import.preview = reply["data"]["value"].take();
    true
}
pub(super) fn received(m: &mut State, op: &str, mut data: Value) {
    match op {
        "capFile" => {
            let name = str_at(&data, "fileName").to_string();
            let json = name.to_lowercase().ends_with(".json");
            let imp = &mut m.library.import;
            imp.mcp = json;
            if json {
                imp.json_file = name;
                imp.reveal = false;
                imp.mcp_source = "paste"
            } else {
                imp.skill_file = name;
                imp.skill_source = "file"
            }
            set_text(
                m,
                if json { "cap-json" } else { "cap-markdown" },
                str_at(&data, "text"),
            );
            invalidate(m, 0.);
        }
        "capDiscover" => m.library.import.sources = data["sources"].take(),
        "capScan" => m.library.import.scan = data,
        "capImport" => {
            m.library.import.stage = 2;
            m.library.import.report = data["report"]["results"].take();
            if data["rows"].is_array() {
                m.data["rows"] = data["rows"].take();
                loaded(m)
            }
        }
        _ => {}
    }
}
fn change(s: &mut Desktop, k: &'static str) {
    let m = &mut s.settings;
    let imp = &mut m.library.import;
    match k {
        "skills" | "mcp" => imp.mcp = k == "mcp",
        "file" | "dir" => imp.skill_source = k,
        _ => imp.mcp_source = k,
    }
    let discover = imp.source() == "scan" && items(&imp.sources).is_empty();
    invalidate(m, 0.);
    if discover {
        request(s, "capDiscover", json!({}))
    }
}
fn candidates(m: &State) -> std::borrow::Cow<'_, [Value]> {
    use std::borrow::Cow::{Borrowed, Owned};
    let imp = &m.library.import;
    if !imp.accepted(m) {
        return Borrowed(&[]);
    }
    match imp.source() {
        "template" => Owned(
            TEMPLATES
                .iter()
                .filter(|t| imp.picked.contains(t.id))
                .filter_map(|t| from_template(m, t))
                .collect(),
        ),
        "scan" => Owned(
            items(&imp.sources)
                .iter()
                .flat_map(|src| {
                    items(&src["servers"]).iter().map(move |v| {
                        let mut v = v.clone();
                        v["origin"] = src["label"].clone();
                        v
                    })
                })
                .collect(),
        ),
        "dir" => Borrowed(items(&imp.scan["skills"])),
        _ => Borrowed(items(
            &imp.preview[if imp.mcp { "mcpServers" } else { "skills" }],
        )),
    }
}
fn build(m: &State, v: &Value) -> Value {
    let imp = &m.library.import;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let mut row = json!({"kind":if imp.mcp{"mcp"}else{"skill"},"id":v["existingId"].as_str().map(str::to_owned).unwrap_or_else(||uuid::Uuid::new_v4().to_string()),
        "name":name(v),"description":str_at(v,"description"),"createdAt":now,"updatedAt":now,"tags":items(&v["tags"]),"enabled":!imp.mcp&&v["enabled"]!=false,
        "providerIds":imp.provider_ids});
    row["origin"] = if str_at(v, "origin").is_empty() {
        json!({"kind":"custom"})
    } else {
        json!({"kind":"local","path":v["origin"]})
    };
    if imp.mcp {
        row["mcp"] = v["mcp"].clone()
    } else {
        if target(m).is_empty() && !items(&v["providerIds"]).is_empty() {
            row["providerIds"] = v["providerIds"].clone()
        }
        row["skill"] = json!({"instructions":v["instructions"]});
        for k in ["source", "resourceDir"] {
            if !str_at(v, k).is_empty() {
                row["skill"][k] = v[k].clone()
            }
        }
    }
    row
}
fn need_provider(imp: &Import, rows: &[Value]) -> bool {
    imp.provider_ids.is_empty()
        && rows.iter().enumerate().any(|(i, v)| {
            !imp.skipped.contains(&i) && (imp.mcp || items(&v["providerIds"]).is_empty())
        })
}
fn next(s: &mut Desktop, tx: &mut Tx) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    let rows = candidates(m);
    let imp = &m.library.import;
    if rows.is_empty() || !imp.accepted(m) {
        return;
    }
    if imp.stage == 0 {
        let imp = &mut m.library.import;
        imp.stage = 1;
        imp.expanded.clear();
        imp.expanded.insert(0);
        tx.scroll_into_view("import-heading");
        return;
    }
    if imp.stage != 1 || need_provider(imp, &rows) {
        return;
    }
    let items = rows
        .iter()
        .enumerate()
        .filter(|(i, _)| !imp.skipped.contains(i))
        .map(|(_, v)| build(m, v))
        .collect::<Vec<_>>();
    if items.is_empty() {
        return;
    }
    let input = json!({"items":items,"onConflict":imp.conflict});
    request(s, "capImport", input)
}
fn back(s: &mut Desktop, tx: &mut Tx) {
    if s.settings.busy {
        return;
    }
    if s.settings.library.import.stage == 1 {
        s.settings.library.import.stage = 0;
        tx.scroll_into_view("import-heading")
    } else {
        dismiss(s, tx)
    }
}
fn header(m: &State, p: &Pal, w: f32) -> El {
    let imp = &m.library.import;
    let mut step = row().center_y().gap(7.);
    for (i, title) in [
        m.title("来源", "Source"),
        m.title("预览", "Preview"),
        m.title("完成", "Done"),
    ]
    .into_iter()
    .enumerate()
    {
        let done = imp.stage > i as u8;
        let active = imp.stage == i as u8;
        if i > 0 {
            step = step.child(
                el().w(if w > 530. { 36. } else { 12. })
                    .h(1.)
                    .fill(p.border),
            )
        }
        let num = el().size(20., 20.).radius(10.).center().fill(if done {
            p.success.alpha(0.1)
        } else if active {
            p.info
        } else {
            p.hover
        });
        step = step
            .child(if done {
                num.child(icon(&g::CHECK, 13.).color(p.success))
            } else {
                num.child(label(
                    &(i + 1).to_string(),
                    TINY,
                    if active { Color::WHITE } else { p.faint },
                ))
            })
            .child(label(title, SMALL, if active { p.text } else { p.faint }))
    }
    let title = if imp.mcp {
        m.title("导入 MCP", "Import MCP")
    } else {
        m.title("导入技能", "Import skills")
    };
    let start = row()
        .gap(8.)
        .center_y()
        .child(
            icbutton(
                p,
                "back-import",
                m.title("返回", "Back"),
                &g::ARROW_LEFT,
                back,
            )
            .disabled(m.busy),
        )
        .child(label(title, settings_font(19., 650.).lh(27.), p.text));
    if w < if m.english() { 530. } else { 420. } {
        col()
            .w_full()
            .gap(12.)
            .items_start()
            .child(start)
            .child(step)
    } else {
        row()
            .w_full()
            .center_y()
            .child(start)
            .child(space())
            .child(step)
    }
}
fn footer(m: &State, p: &Pal, items: &[Value]) -> El {
    let imp = &m.library.import;
    let n = items
        .iter()
        .enumerate()
        .filter(|(i, _)| !imp.skipped.contains(i))
        .count();
    let summary = if imp.stage == 2 {
        let count = super::items(&imp.report).len();
        if m.english() {
            format!("{count} processed")
        } else {
            format!("已处理 {count} 项")
        }
    } else if n > 0 {
        match (imp.stage, m.english()) {
            (0, true) => format!("{n} ready"),
            (0, false) => format!("已就绪 {n} 项"),
            (_, true) => format!("{n} selected"),
            _ => format!("已选择 {n} 项"),
        }
    } else if imp.source() == "dir" {
        m.title("待扫描目录", "Waiting for directory scan").into()
    } else {
        m.title("待输入内容", "Waiting for input").into()
    };
    let cancel = match imp.stage {
        0 => m.title("取消", "Cancel"),
        1 => m.title("上一步", "Back"),
        _ => m.title("关闭", "Close"),
    };
    let mut body = row()
        .w_full()
        .px(20.)
        .py(14.)
        .gap(8.)
        .center_y()
        .flex_wrap()
        .child(label(&summary, SMALL, p.faint))
        .child(space())
        .child(ghost(p, "back-step", cancel, None, back).disabled(m.busy));
    if imp.stage != 2 {
        let title = if m.busy {
            m.title("导入中…", "Importing…").to_owned()
        } else if imp.stage == 0 {
            m.title("解析并预览", "Preview").into()
        } else if m.english() {
            format!("Import {n}")
        } else {
            format!("导入 {n} 项")
        };
        body = body.child(disabled(
            plugins::blue(p, "next-step", &title, None, next),
            m.busy || n == 0 || !imp.accepted(m) || imp.stage == 1 && need_provider(imp, items),
        ))
    }
    body
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let imp = &m.library.import;
    let x = rail_width(w);
    let width = w - x;
    let full = width.min(960.);
    let pad = if full < 608. { 14. } else { 28. };
    let area = full - pad * 2. - 42.;
    let candidates = if imp.stage == 2 {
        std::borrow::Cow::Borrowed(&[][..])
    } else {
        candidates(m)
    };
    let mut panel = card(p).clip_soft(0.).child(match imp.stage {
        0 => source::view(s, p, area),
        1 => preview::view(s, p, area, &candidates),
        _ => preview::report(m, p),
    });
    if imp.stage != 2 {
        let output = if imp.source() == "dir" {
            &imp.scan
        } else {
            &imp.preview
        };
        for note in std::iter::once(m.error.as_str())
            .chain(items(&output["errors"]).iter().filter_map(Value::as_str))
            .filter(|t| !t.is_empty())
        {
            panel = panel.child(
                muted(note, p)
                    .font(SMALL)
                    .color(p.danger)
                    .padding(9.)
                    .fill(p.danger.alpha(0.06))
                    .mx(20.)
                    .mb(12.),
            )
        }
    }
    panel = panel.child(rule(p)).child(footer(m, p, &candidates));
    let mut work = col()
        .w(full)
        .px(pad)
        .py(24.)
        .gap(16.)
        .child(
            header(m, p, full - 2. * pad)
                .key("import-heading")
                .role("group")
                .label(m.title("导入步骤", "Import steps")),
        )
        .child(panel);
    if !s.reduce_motion {
        work = work.sequence(Sequence::new(DETAIL_IN).release())
    }
    let stage = col()
        .w(width)
        .h(h - 30.)
        .key("import-workspace")
        .fill(p.bg_base)
        .absolute(x, 30.)
        .modal_tx(true, dismiss)
        .child(
            scroller(format!("import-step-{}", imp.stage)).build::<Desktop>(
                p,
                col().w_full().grow(1.).min_h(0.).shrink(),
                col().w_full().center_y().child(work),
            ),
        );
    vec![
        el().key("import-close-overlay")
            .pin(Some(0.), Some(30.), Some(0.), Some(0.))
            .on_press(dismiss),
        stage,
    ]
}
#[cfg(test)]
pub(super) fn fixture(s: &mut Desktop, page: &str) {
    open(s, None);
    let m = &mut s.settings;
    if page == "skill-dir" {
        m.library.import.skill_source = "dir"
    }
    if page == "mcp-preview" {
        let imp = &mut m.library.import;
        imp.stage = 1;
        imp.mcp_source = "template";
        imp.picked.extend(["fetch", "memory"]);
        imp.expanded.insert(0);
    }
    if page == "skill-import" {
        set_text(
            m,
            "cap-markdown",
            "---\nname: project-notes\ndescription: 汇总项目结构和运行入口\ntags: [project, notes]\n---\n\n阅读项目文档，列出主要入口和各模块的职责。",
        );
        let markdown = m.value("cap-markdown").to_owned();
        let imp = &mut m.library.import;
        imp.accepted = Some((imp.revision, "skillMarkdown", markdown.clone()));
        imp.preview = json!({"skills":[{"name":"project-notes","description":"汇总项目结构和运行入口","tags":["project","notes"],"skill":{"instructions":markdown},"warnings":[]}],"errors":[]});
    }
}
