use super::*;
const DIRS: &[(&str, &str)] = &[
    ("~/.claude/skills", "claude skills"),
    ("~/.kimi-code/skills", "kimi skills"),
    ("~/.codex/prompts", "codex prompts"),
    ("~/.codex/plugins/cache/openai-curated", "codex curated"),
    (
        "~/.codex/plugins/cache/openai-curated-remote",
        "codex remote",
    ),
    ("~/.codex/plugins/cache/openai-bundled", "codex bundled"),
    (
        "~/.codex/plugins/cache/openai-primary-runtime",
        "codex runtime",
    ),
];
#[derive(Default)]
pub(super) struct Structure {
    name: String,
    description: String,
    tags: String,
    invalid: bool,
    lines: usize,
    chars: usize,
}
pub(super) fn structure(input: &str) -> Structure {
    let input = input.trim_start_matches('\u{feff}');
    let mut result = Structure::default();
    let mut body = input;
    if let Some((first, rest)) = input.split_once('\n')
        && first.trim_end() == "---"
    {
        let mut bytes = 0;
        body = "";
        result.invalid = true;
        for line in rest.split_inclusive('\n') {
            if matches!(line.trim_end(), "---" | "...") {
                body = &rest[(bytes + line.len())..];
                if bytes <= 65536 {
                    let raw = &rest[..bytes];
                    // Do not resolve aliases in the display-only YAML preview.
                    let alias = raw
                        .split_whitespace()
                        .any(|t| t.starts_with('*') || t.starts_with('&'));
                    if !alias && let Ok(data) = serde_yaml::from_str::<Value>(raw) {
                        result.invalid = false;
                        result.name = first_field(&data, "name", "title");
                        result.description = first_field(&data, "description", "summary");
                        let tags = data.get("tags").unwrap_or(&data["keywords"]);
                        let parts = if let Some(t) = tags.as_str() {
                            t.split(',').collect::<Vec<_>>()
                        } else {
                            items(tags)
                                .iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                        };
                        result.tags = parts
                            .into_iter()
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    }
                }
                break;
            }
            bytes += line.len()
        }
    }
    let body = body.trim();
    result.chars = body.encode_utf16().count();
    result.lines = if body.is_empty() {
        0
    } else {
        body.replace("\r\n", "\n").split(['\r', '\n']).count()
    };
    result
}
fn first_field(data: &Value, k: &str, alt: &str) -> String {
    data.get(k)
        .or_else(|| data.get(alt))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .into()
}
fn metadata(m: &State, p: &Pal) -> El {
    let v = &m.library.import.structure;
    let mut b = card(p)
        .padding(15.)
        .gap(11.)
        .radius(10.)
        .fill(p.faint.alpha(0.035))
        .child(label(
            m.title("实时结构检测", "Live structure check"),
            settings_font(13., 600.).lh(19.),
            p.text,
        ));
    for (k, tag, value) in [
        ("name", m.title("技能名", "Skill name"), &v.name),
        (
            "description",
            m.title("触发说明", "Description"),
            &v.description,
        ),
        ("tags", m.title("标签", "Tags"), &v.tags),
    ] {
        let mut line = col().w_full().gap(4.).child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(el().size(6., 6.).radius(3.).fill(if value.is_empty() {
                    p.faint.alpha(0.4)
                } else {
                    p.success
                }))
                .child(label(k, SUB, p.muted))
                .child(space())
                .child(label(tag, TINY, p.faint)),
        );
        if !value.is_empty() {
            line = line.child(label(value, SMALL, p.text).help(value.clone()))
        }
        b = b.child(line)
    }
    if v.invalid {
        b = b.child(
            muted(
                m.title(
                    "请检查 Frontmatter 格式或结束分隔线。",
                    "Check the frontmatter and its closing delimiter.",
                ),
                p,
            )
            .font(SUB)
            .color(p.warning),
        )
    }
    b = b.child(rule(p));
    for (tag, n) in [
        (m.title("正文行数", "Body lines"), v.lines),
        (m.title("字符数", "Characters"), v.chars),
    ] {
        b = b.child(
            row()
                .w_full()
                .center_y()
                .child(label(tag, SMALL, p.faint))
                .child(space())
                .child(label(&n.to_string(), SMALL, p.text)),
        )
    }
    b
}
fn markdown(m: &State, p: &Pal, w: f32) -> El {
    let imp = &m.library.import;
    let drop = row()
        .key("skill-drop")
        .w_full()
        .min_h(68.)
        .px(12.)
        .py(10.)
        .gap(7.)
        .center()
        .flex_wrap()
        .radius(10.)
        .border(1., if imp.drag { p.info } else { p.border })
        .border_dash(5., 4.)
        .fill(if imp.drag {
            p.info.alpha(0.06)
        } else {
            p.faint.alpha(0.025)
        })
        .child(icon(&g::FILE_UP, 17.).color(p.faint))
        .child(label(
            m.title("拖拽 .md 文件到此处，或", "Drop a .md file here, or"),
            SMALL,
            p.muted,
        ))
        .child(
            label(
                m.title("浏览本地文件", "Browse local files"),
                settings_font(12., 550.).lh(20.),
                p.info,
            )
            .key("pref-md-file")
            .focusable(true)
            .role("button")
            .on_press(|s: &mut Desktop, tx: &mut Tx| file_picker(s, tx, false)),
        )
        .child(label(
            m.title("支持标准 YAML Frontmatter", "Supports YAML frontmatter"),
            SUB,
            p.faint,
        ))
        .on_drop_hover(|s: &mut Desktop, active, _: &mut Tx| {
            s.settings.library.import.drag = active
        })
        .on_drop_files(
            |s: &mut Desktop, files: &[std::path::PathBuf], _: &mut Tx| {
                s.settings.library.import.drag = false;
                if let Some(file) = files.first() {
                    if matches!(
                        file.extension()
                            .and_then(|x| x.to_str())
                            .unwrap_or_default()
                            .to_ascii_lowercase()
                            .as_str(),
                        "md" | "markdown"
                    ) {
                        request(s, "capFile", json!({"path":file}))
                    } else {
                        s.settings.error = s
                            .settings
                            .title(
                                "请选择 .md 或 .markdown 文件。",
                                "Choose a .md or .markdown file.",
                            )
                            .into()
                    }
                }
            },
        );
    let file = if imp.skill_file.is_empty() {
        "SKILL.md"
    } else {
        &imp.skill_file
    };
    let hint = m.title(
        "一个文件里可以放多个 skill：每段 frontmatter 或每个一级标题各算一条",
        "Each frontmatter block or top-level heading can start another skill.",
    );
    let mut heading=row().w_full().px(12.).h(39.).center_y().gap(6.).fill(p.hover).child(label(file,SUB,p.muted).help(file.to_string()))
      .child(icon(&g::CIRCLE_HELP,14.).color(p.faint).help(hint)).child(space())
      .child(ghost(p,"example",m.title("填入示例","Fill example"),None,|s,tx|{
          let v=s.settings.title("---\nname: project-notes\ndescription: 汇总项目结构和运行入口\ntags: [project, notes]\n---\n\n阅读项目文档，列出主要入口和各模块的职责。","---\nname: project-notes\ndescription: Summarize project structure and entry points\ntags: [project, notes]\n---\n\nRead project documentation and list the entry points and module responsibilities.");
          set_text(&mut s.settings,"cap-markdown",v);s.settings.library.import.skill_file.clear();source_changed(s,tx)
      }));
    if !m.value("cap-markdown").is_empty() {
        heading = heading.child(ghost(
            p,
            "clear-skill",
            m.title("清空", "Clear"),
            None,
            |s, tx| {
                set_text(&mut s.settings, "cap-markdown", "");
                s.settings.library.import.skill_file.clear();
                source_changed(s, tx)
            },
        ))
    }
    let edit=card(p).radius(10.).clip_soft(0.).child(heading).child(rule(p)).child(area(m,p,"cap-markdown",m.title("---\nname: 代码审查\ndescription: 审查改动并给出结论\ntags: [review]\n---\n\n审查步骤…","---\nname: code-review\ndescription: Inspect proposed changes\ntags: [review]\n---\n\nReview steps…"),290.,true).radius(0.).border(0.,p.border));
    let layout = if w <= 600. {
        col().w_full().gap(12.).child(edit).child(metadata(m, p))
    } else {
        row()
            .w_full()
            .gap(12.)
            .items_stretch()
            .child(flex(edit))
            .child(metadata(m, p).w(240.))
    };
    col().gap(14.).w_full().child(drop).child(layout)
}
fn scan(s: &mut Desktop, v: &str) {
    if v.trim().is_empty() {
        return;
    }
    let m = &mut s.settings;
    invalidate(m, 0.);
    m.library.import.scan = Value::Null;
    m.put("cap-dir", v);
    request(s, "capScan", json!({"dir":v.trim()}))
}
fn directory(m: &State, p: &Pal, w: f32) -> El {
    let input = field(m, p, "cap-dir", DIRS[0].0);
    let browse = btn(
        p,
        "choose-dir",
        m.title("浏览目录", "Browse folders"),
        Some(&g::FOLDER_OPEN),
        false,
        |s, tx| {
            let serial = s.settings.serial;
            let opts = rune::FileDialogOptions {
                directory: s.preferences_dir.clone(),
                ..Default::default()
            }
            .add_to_recent(false);
            tx.open_folder(opts, move |s: &mut Desktop, result, _: &mut Tx| {
                if s.settings.serial != serial || s.settings.library.modal != "import" {
                    return;
                }
                match result {
                    Ok(Some(path)) => scan(s, &path.to_string_lossy()),
                    Err(e) => s.settings.error = e.to_string(),
                    _ => {}
                }
            })
        },
    )
    .h(32.);
    let action = disabled(
        plugins::blue(
            p,
            "scan-dir",
            if m.busy {
                m.title("扫描中…", "Scanning…")
            } else {
                m.title("重新扫描", "Rescan")
            },
            None,
            |s, _| {
                let v = s.settings.value("cap-dir").to_owned();
                scan(s, &v)
            },
        ),
        m.busy || m.value("cap-dir").trim().is_empty(),
    );
    let actions = row().center_y().gap(6.).child(browse).child(action);
    let top = if w < 420. {
        col().gap(8.).w_full().child(input).child(actions)
    } else {
        row()
            .gap(6.)
            .center_y()
            .w_full()
            .child(flex(input))
            .child(actions)
    };
    let mut tags = row().w_full().gap(8.).flex_wrap().center_y().child(label(
        m.title("常用目录", "Common folders"),
        SMALL,
        p.faint,
    ));
    for &(dir, t) in DIRS {
        tags = tags.child(
            row()
                .px(6.)
                .py(3.)
                .key(format!("cap-folder-{t}"))
                .border(1., p.border_muted)
                .radius(5.)
                .hover(p.hover)
                .help(dir)
                .child(label(t, TINY, p.faint))
                .on_press(move |s: &mut Desktop, _: &mut Tx| scan(s, dir)),
        )
    }
    let scan = &m.library.import.scan;
    let mut summary = if scan.is_object() {
        let n = scan["scannedFiles"].as_u64().unwrap_or(0);
        if m.english() {
            format!("Scanned {n} files")
        } else {
            format!("已扫描 {n} 个文件")
        }
    } else if m.busy {
        m.title("扫描中…", "Scanning…").into()
    } else {
        m.title(
            "扫描该目录及其子目录中的 Markdown 技能。",
            "Scan this folder and its subfolders for Markdown skills.",
        )
        .into()
    };
    if scan["truncated"] == true {
        summary += m.title(
            " · 文件过多或层级过深，结果已截断",
            " · More files or levels than supported. Results truncated.",
        )
    }
    col()
        .w_full()
        .gap(10.)
        .child(top)
        .child(tags)
        .child(muted(&summary, p))
}
fn templates(m: &State, p: &Pal) -> El {
    let mut b = col().w_full();
    for t in TEMPLATES {
        let k = t.id;
        let on = m.library.import.picked.contains(k);
        let mut item = col()
            .w_full()
            .gap(10.)
            .px(4.)
            .py(16.)
            .fill(p.hover.alpha(if on { 0.25 } else { 0. }))
            .child(
                row()
                    .w_full()
                    .gap(10.)
                    .items_start()
                    .key(format!("template-{k}"))
                    .role("checkbox")
                    .label(t.name)
                    .focusable(true)
                    .child(checkmark(p, on).mt(2.))
                    .child(flex(
                        col()
                            .w_full()
                            .gap(2.)
                            .child(label(t.name, NAV, p.text))
                            .child(muted(m.title(t.desc.0, t.desc.1), p)),
                    ))
                    .on_press(move |s: &mut Desktop, _: &mut Tx| {
                        let imp = &mut s.settings.library.import;
                        imp.skipped.clear();
                        if !imp.picked.remove(k) {
                            imp.picked.insert(k);
                        }
                    }),
            );
        if on && !t.hint.is_empty() {
            let key = format!("cap-template-{k}");
            item = item.child(group(
                p,
                m.title(t.field.0, t.field.1),
                field(m, p, &key, t.hint),
            ));
            if m.value(&key).trim().is_empty() {
                item = item.child(label(
                    m.title("填写后即可导入", "Fill this in to import"),
                    SMALL,
                    p.warning,
                ))
            }
        }
        b = b.child(item).child(rule(p))
    }
    b
}

fn paste(m: &State, p: &Pal) -> El {
    let imp = &m.library.import;
    let toolbar = row()
        .w_full()
        .gap(12.)
        .center_y()
        .flex_wrap()
        .child(
            btn(
                p,
                "json-file",
                m.title("选择 JSON 文件", "Choose JSON file"),
                Some(&g::FILE_UP),
                false,
                |s, tx| file_picker(s, tx, true),
            )
            .h(32.),
        )
        .child(ghost(
            p,
            "reveal-json",
            if imp.reveal {
                m.title("隐藏敏感值", "Hide secrets")
            } else {
                m.title("编辑 JSON 原文", "Edit source JSON")
            },
            None,
            |s, tx| {
                let m = &mut s.settings;
                let reveal = !m.library.import.reveal;
                if !reveal {
                    m.library.import.masked = mask_json(m.value("cap-json"))
                } else {
                    tx.focus("pref-field-cap-json", false)
                }
                m.library.import.reveal = reveal
            },
        ))
        .child(label(&imp.json_file, NAV, p.faint));
    let hint = "{\n  \"mcpServers\": {\n    \"filesystem\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \"D:\\\\work\"]\n    }\n  }\n}";
    let input = if imp.reveal {
        area(m, p, "cap-json", hint, 230., true)
    } else {
        let blank = imp.masked.is_empty();
        let raw = if blank { hint } else { &imp.masked };
        col()
            .w_full()
            .h(230.)
            .padding(11.)
            .border(1., p.border)
            .radius(7.)
            .fill(p.layer1)
            .child(scroll(
                p,
                "masked-json",
                208.,
                muted(raw, p)
                    .font(settings_font(13., 400.).lh(20.))
                    .color(if blank { p.faint } else { p.text }),
            ))
    };
    col().w_full().gap(12.).child(toolbar).child(group(
        p,
        m.title("mcpServers 配置", "mcpServers configuration"),
        input,
    ))
}
fn discover(m: &State, p: &Pal) -> El {
    let mut b = col().w_full().gap(8.).child(
        row()
            .w_full()
            .center_y()
            .child(label(
                if m.busy {
                    m.title("读取本机配置…", "Reading local configs…")
                } else {
                    m.title("扫描本机", "Scan local configs")
                },
                SMALL,
                p.faint,
            ))
            .child(space())
            .child(
                btn(
                    p,
                    "discover",
                    m.title("重新扫描", "Rescan"),
                    Some(&g::REFRESH_CW),
                    false,
                    |s, _| {
                        invalidate(&mut s.settings, 0.);
                        request(s, "capDiscover", json!({}))
                    },
                )
                .h(32.),
            ),
    );
    for src in items(&m.library.import.sources) {
        let count = items(&src["servers"]).len();
        let txt = if src["available"] == false {
            m.title("未找到该配置文件", "Configuration file not found")
                .into()
        } else if let Some(err) = src["error"].as_str() {
            err.to_string()
        } else if count == 0 {
            m.title("该配置里没有 MCP Server", "No MCP servers in this file")
                .into()
        } else {
            count.to_string()
        };
        let path = str_at(src, "path");
        b = b.child(
            row()
                .w_full()
                .px(12.)
                .py(8.)
                .gap(12.)
                .center_y()
                .radius(12.)
                .border(1., p.border_muted)
                .child(flex(
                    col()
                        .w_full()
                        .gap(3.)
                        .child(label(str_at(src, "label"), NAV, p.text))
                        .child(label(path, TINY, p.faint).help(path.to_string())),
                ))
                .child(label(&txt, SMALL, p.faint)),
        )
    }
    b
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let imp = &m.library.import;
    let mut tabs = row().gap(16.).center_y();
    for (k, t, on) in [
        ("skills", "Skills", !imp.mcp),
        ("mcp", "MCP Server", imp.mcp),
    ] {
        tabs = tabs.child(
            underline(p, "import-kind", k, t, None, on, p.info, move |s, tx| {
                change(s, k);
                tx.animated()
            })
            .h(30.)
            .pb(3.),
        )
    }
    let opts: &[(&'static str, &str)] = if imp.mcp {
        &[
            ("template", m.title("常用模板", "Templates")),
            ("paste", m.title("粘贴 JSON", "Paste JSON")),
            ("command", m.title("命令行", "Command")),
            ("scan", m.title("扫描本机", "Scan local")),
        ]
    } else {
        &[
            ("file", m.title("文件 / 粘贴", "File / Paste")),
            ("dir", m.title("扫描目录", "Scan directory")),
        ]
    };
    let need: f32 = if imp.mcp {
        if m.english() { 366. } else { 312. }
    } else {
        if m.english() { 235. } else { 202. }
    };
    let source = segment(p, "import-source", imp.source(), opts, change)
        .padding(2.)
        .w(need.min(w))
        .h(32.);
    let toolbar = if w < need + 204. {
        col()
            .w_full()
            .items_start()
            .gap(10.)
            .child(tabs)
            .child(source)
    } else {
        row()
            .w_full()
            .center_y()
            .child(tabs)
            .child(space())
            .child(source)
    };
    let body = match imp.source() {
        "file" => markdown(m, p, w),
        "dir" => directory(m, p, w),
        "paste" => paste(m, p),
        "template" => templates(m, p),
        "scan" => discover(m, p),
        _ => col()
            .w_full()
            .gap(6.)
            .child(group(
                p,
                m.title("启动命令", "Launch command"),
                area(
                    m,
                    p,
                    "cap-command",
                    "npx -y @modelcontextprotocol/server-filesystem D:\\work",
                    86.,
                    true,
                ),
            ))
            .child(muted(
                m.title(
                    "支持命令前的 KEY=value 环境变量与带引号的路径",
                    "A command may include KEY=value variables and quoted paths.",
                ),
                p,
            )),
    };
    col()
        .w_full()
        .child(toolbar.px(20.).py(10.))
        .child(rule(p))
        .child(col().w_full().px(20.).py(16.).child(body))
        .disabled(m.busy)
}
