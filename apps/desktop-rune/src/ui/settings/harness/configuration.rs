//! Settings dialog and navigation tiles from HarnessPanel.
use super::*;
const ENV: [(&str, &str, &str, &str, &str); 3] = [
    (
        "env-standard",
        "标准白名单",
        "Standard whitelist",
        "仅传递 Provider 所需的最小环境变量集",
        "Only the minimal env vars a provider needs",
    ),
    (
        "env-strict",
        "严格隔离",
        "Strict isolation",
        "不继承宿主机环境，逐项显式声明",
        "Nothing inherited; every variable declared",
    ),
    (
        "env-custom",
        "自定义",
        "Custom",
        "使用用户自定义的环境变量白名单",
        "Use a user-defined environment whitelist",
    ),
];
fn save_changes(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy || !m.harness.dirty {
        return;
    }
    let path = m.value("executable").trim();
    if path.is_empty() {
        m.error = m.title("请填写可执行文件", "Enter an executable").into();
        return;
    }
    let mut d = m.draft.clone();
    d["executable"] = json!(path);
    if m.selected == "codex" {
        let v = m.value("poolSize").trim();
        if v.is_empty() {
            d["providerOptions"]
                .as_object_mut()
                .unwrap()
                .remove("appServerPoolSize");
        } else if let Ok(n) = v.parse::<u64>()
            && n > 0
            && n <= 9007199254740991
        {
            d["providerOptions"]["appServerPoolSize"] = json!(n)
        } else {
            m.error = m
                .title(
                    "并发上限需要正整数",
                    "Use a positive integer for concurrency",
                )
                .into();
            return;
        }
    }
    if let Some(map) = d["providerOptions"].as_object_mut() {
        map.retain(|_, v| !v.is_null());
    }
    for k in [
        "envPolicyId",
        "appServerPoolSize",
        "permissionMode",
        "imageGenerationConnectionId",
        "configurationKind",
    ] {
        d.as_object_mut().unwrap().remove(k);
    }
    let enabled = d["enabled"] != false;
    set_enabled(&mut d, enabled);
    request(s, "save", d)
}
fn cap<'a>(m: &State, k: &'a str) -> &'a str {
    match k {
        "headless_structured" => m.title("结构化输出", "Structured output"),
        "headless_text" => m.title("文本输出", "Text output"),
        "long_running_stdin" => m.title("长驻会话", "Persistent session"),
        "pty_interactive" => m.title("交互终端", "Interactive terminal"),
        "provider_server" => m.title("本地服务", "Local server"),
        "native_resume" => m.title("原生续聊", "Native resume"),
        "tool_streaming" => m.title("工具流式", "Tool streaming"),
        _ => k,
    }
}
fn header(s: &Desktop, p: &Pal, item: &Details, w: f32) -> El {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let mut copy = col()
        .w_full()
        .child(
            row()
                .center_y()
                .w_full()
                .flex_wrap()
                .gap(9.)
                .child(label(item.name, settings_font(18., 650.).lh(23.), p.text))
                .child(status(m, p, item, true)),
        )
        .child(meta(m, p, item, true));
    if !items(&item.record["capabilities"]).is_empty() || plugin_source(item.record) {
        let mut chips = row().mt(8.).w_full().gap(5.).flex_wrap();
        for k in items(&item.record["capabilities"])
            .iter()
            .filter_map(Value::as_str)
        {
            chips = chips.child(chip(p, None, cap(m, k), false).h(20.))
        }
        if plugin_source(item.record) {
            chips = chips.child(chip(p, None, t("原生插件", "Native plugins"), true).h(20.))
        }
        copy = copy.child(chips)
    }
    let mut actions = row().gap(8.).center_y();
    let check = &m.detections[item.id];
    let busy = m.harness.pending.contains_key(item.id);
    if (item.detected || item.outdated)
        && update::supported(item.id)
        && !str_at(check, "executable").is_empty()
    {
        actions = actions.child(
            btn(
                p,
                "update-harness",
                if w < 435. { "" } else { t("更新", "Update") },
                Some(&g::CIRCLE_ARROW_UP),
                false,
                update::start,
            )
            .h(30.),
        )
    }
    let id = item.id.to_string();
    actions = actions.child(
        icbutton(
            p,
            "detect-current",
            t("检测 CLI", "Detect CLI"),
            &g::REFRESH_CW,
            move |s, _| detect(s, &id, true),
        )
        .size(30., 30.)
        .radius(8.)
        .border(1., p.border_muted)
        .opacity(if busy { 0.45 } else { 1. }),
    );
    let mut head = row().w_full().gap(14.);
    if w >= 410. {
        head = head.child(avatar(s, p, item.id, 46., 23.))
    }
    head.child(flex(copy)).child(actions)
}
fn links(m: &State, p: &Pal, d: &Details, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let mut links = row()
        .role("group")
        .label(t("关联能力快捷入口", "Connected capabilities"))
        .gap(8.)
        .w_full()
        .items_stretch();
    for (k, ic, name, n, unit) in [
        (
            "accounts",
            &g::USERS,
            t("账号连接", "Accounts"),
            d.account_count,
            t("个已启用", "active"),
        ),
        (
            "skills",
            &g::LAYERS,
            t("Skills 技能", "Skills"),
            d.skills,
            t("项已启用", "enabled"),
        ),
        (
            "mcp",
            &g::SERVER,
            t("MCP 服务", "MCP servers"),
            d.mcps,
            t("个已启用", "enabled"),
        ),
    ] {
        let mut head = row().w_full().center_y().gap(5.);
        if w > 420. {
            head = head.child(icon(ic, 12.).color(p.faint))
        }
        head = head.child(label(name, CAP, p.faint)).child(space());
        if w > 395. {
            head = head.child(icon(&g::ARROW_UP_RIGHT, 13.).color(p.faint))
        }
        let tile = card(p)
            .key(format!("harness-link-{k}"))
            .role("button")
            .focusable(true)
            .label(name.to_owned())
            .radius(10.)
            .hover_border(p.info.alpha(0.4))
            .hover(p.info.alpha(0.05))
            .py(10.)
            .px(if w > 430. { 12. } else { 6. })
            .gap(4.)
            .child(head)
            .child(
                row()
                    .center_y()
                    .gap(5.)
                    .child(label(&n.to_string(), NAME, p.text))
                    .child(label(unit, CAP, p.faint)),
            )
            .on_press(move |s: &mut Desktop, _: &mut Tx| navigate(s, k));
        links = links.child(tile.w(0.).grow(1.))
    }
    links
}
fn section(p: &Pal, name: &str, hint: &str) -> El {
    let mut title =
        row()
            .w_full()
            .center_y()
            .child(label(name, settings_font(12.5, 600.).lh(18.), p.muted));
    if !hint.is_empty() {
        title = title.child(space()).child(label(hint, META, p.warning))
    }
    col().w_full().gap(12.).child(rule(p)).child(title)
}
fn pair(w: f32, a: El, b: El) -> El {
    if w < 470. {
        col().gap(12.).w_full().child(a).child(b)
    } else {
        row().gap(12.).w_full().child(flex(a)).child(flex(b))
    }
}
fn control(p: &Pal, name: &str, ui: El, hint: &str) -> El {
    let mut form = col()
        .w_full()
        .gap(5.)
        .child(label(name, SMALL, p.muted))
        .child(ui);
    if !hint.is_empty() {
        form = form.child(muted(hint, p).font(META))
    }
    form
}
fn runtime(m: &State, p: &Pal, item: &Details, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let mut exec = row().w_full().gap(6.).center_y().child(flex(field(
        m,
        p,
        "executable",
        t("可执行文件", "Executable"),
    )));
    let copied = m.harness.copied > 0.;
    if !m.value("executable").trim().is_empty() {
        exec = exec.child(
            icbutton(
                p,
                "exec-copy",
                if copied {
                    t("已复制", "Copied")
                } else {
                    t("复制路径", "Copy path")
                },
                if copied { &g::CHECK } else { &g::COPY },
                |s, tx| {
                    tx.copy(s.settings.value("executable").to_string());
                    s.settings.harness.copied = s.clock + 1.6;
                    tx.wake_at(s.clock + 1.6)
                },
            )
            .size(34., 36.)
            .border(1., p.border_muted),
        )
    }
    let path = str_at(&m.detections[item.id], "executable").trim();
    if !path.is_empty() && path != m.value("executable").trim() {
        let value = path.to_owned();
        exec = exec.child(
            icbutton(
                p,
                "exec-reset",
                t("恢复检测路径", "Reset to detected path"),
                &g::ROTATE_CCW,
                move |s, tx| {
                    s.settings.put("executable", &value);
                    changed(s, tx)
                },
            )
            .size(34., 36.)
            .border(1., p.border_muted),
        )
    }
    let modes = items(&item.record["permissionModes"]);
    let current = str_at(&m.draft["providerOptions"], "permissionMode");
    let desc = modes
        .iter()
        .find(|r| r["value"] == current)
        .map(|mode| localized(m, mode, "description"))
        .unwrap_or_default();
    let opts = modes
        .iter()
        .filter_map(|mode| {
            let v = mode["value"].as_str()?;
            let name = localized(m, mode, "name");
            Some((v.into(), if name.is_empty() { v } else { name }.into()))
        })
        .collect();
    let perms = select(
        m,
        p,
        "harness-permission",
        current,
        "—",
        opts,
        |s, value| {
            s.settings.harness.dirty = true;
            s.settings.draft["providerOptions"]["permissionMode"] = json!(value)
        },
    )
    .h(36.);
    let cur = str_at(&m.draft["providerOptions"], "envPolicyId");
    let hint = ENV
        .iter()
        .find(|v| v.0 == cur)
        .map(|a| t(a.3, a.4))
        .unwrap_or_default();
    let env = select(
        m,
        p,
        "harness-env",
        cur,
        "—",
        ENV.iter()
            .map(|x| (x.0.into(), t(x.1, x.2).into()))
            .collect(),
        |s, value| {
            s.settings.harness.dirty = true;
            s.settings.draft["providerOptions"]["envPolicyId"] = json!(value)
        },
    )
    .h(36.);
    section(
        p,
        t("运行配置", "Runtime settings"),
        if m.harness.dirty {
            t("有未保存的更改", "Unsaved changes")
        } else {
            ""
        },
    )
    .child(control(p, t("可执行文件", "Executable"), exec, ""))
    .child(pair(
        w,
        control(p, t("默认权限", "Default permissions"), perms, desc),
        control(p, t("环境变量策略", "Environment policy"), env, hint),
    ))
}
fn images(m: &State, p: &Pal, w: f32) -> El {
    let t = |a, b| m.title(a, b);
    let mut opts = options(&[(
        "__auto",
        t(
            "自动选择 Codex 登录账号",
            "Automatically choose a Codex account",
        ),
    )]);
    for v in login_accounts(m, "codex") {
        opts.push((str_at(v, "id").into(), str_at(v, "name").into()))
    }
    opts.push((
        "off".into(),
        t("不启用图片生成", "Disable image generation").into(),
    ));
    let current = m.draft["providerOptions"]["imageGenerationConnectionId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("__auto");
    let account = select(m, p, "image-account", current, "—", opts, |s, value| {
        s.settings.harness.dirty = true;
        s.settings.draft["providerOptions"]["imageGenerationConnectionId"] = if value == "__auto" {
            Value::Null
        } else {
            json!(value)
        }
    })
    .h(36.);
    section(p, t("并发与图片生成", "Concurrency & images"), "").child(pair(
        w,
        control(
            p,
            t("并发进程上限", "Concurrent process limit"),
            field(m, p, "poolSize", t("自动", "Automatic")),
            "",
        ),
        control(
            p,
            t("图片生成账号", "Image generation account"),
            account,
            t(
                "图片使用此官方账号，聊天使用会话模型。",
                "Images use this account; chat uses the session model.",
            ),
        ),
    ))
}
pub(super) fn view(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let w = 720f32.min(size.0 - 32.) - 46.;
    let d = details(m, descriptor(m, &m.selected));
    let on = m.draft["enabled"] != false;
    let enabled = styled_switch(
        p,
        "harness-enabled",
        t("启用 Harness", "Enable harness"),
        on,
        SwitchStyle::HarnessDialog,
        |s, value| {
            s.settings.harness.dirty = true;
            s.settings.draft["enabled"] = json!(value)
        },
    );
    let mut form = col()
        .w_full()
        .gap(14.)
        .child(header(s, p, &d, w))
        .child(links(m, p, &d, w))
        .child(
            subdued(
                p,
                "harness-on",
                t("启用此 Harness", "Enable this harness"),
                t(
                    "停用后将不再出现在新建会话与工作流执行器列表中。",
                    "Disabled harnesses stay hidden from new sessions and workflow runners.",
                ),
                enabled,
                14.,
            )
            .radius(10.)
            .border(1., p.border_muted),
        )
        .child(runtime(m, p, &d, w));
    if d.id == "codex" {
        form = form.child(images(m, p, w))
    }
    if plugin_source(d.record) {
        form = form.child(if d.profile.is_object() {
            plugins::view(m, p)
        } else {
            muted(
                t(
                    "保存可执行文件后即可管理原生插件。",
                    "Save the executable to manage native plugins.",
                ),
                p,
            )
        })
    }
    if !d.detected {
        let message = str_at(&m.detections[d.id], "error");
        let alert = if message.is_empty() {
            t(
                "安装对应 CLI 后点击右上角重新检测。",
                "Install the CLI, then click detect above.",
            )
        } else {
            message
        };
        form = form.child(
            row()
                .w_full()
                .center_y()
                .px(12.)
                .py(10.)
                .gap(8.)
                .radius(9.)
                .border(1., p.warning.alpha(0.28))
                .fill(p.warning.alpha(0.07))
                .child(icon(&g::TERMINAL, 14.).color(p.warning))
                .child(flex(muted(alert, p).color(p.warning))),
        )
    }
    let active = m.harness.dirty && !m.busy;
    let save = btn(
        p,
        "harness-save",
        t("保存配置", "Save changes"),
        None,
        active,
        save_changes,
    );
    let footer = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(space())
        .child(ghost(
            p,
            "all-harness",
            if m.harness.dirty {
                t("取消", "Cancel")
            } else {
                t("完成", "Done")
            },
            None,
            close_editor,
        ))
        .child(if active {
            save.fill(p.info)
                .border(1., p.info)
                .hover(p.info.alpha(0.92))
        } else {
            save.opacity(0.65)
        });
    dialog(
        s,
        p,
        size,
        720.,
        "harness",
        t("Harness 运行配置", "Harness runtime settings"),
        "",
        form,
        footer,
        dismiss,
    )
}
