//! Connection and MCP diagnostics. No checks are performed until requested.
use super::primitives::*;
use super::*;
pub(super) mod store;
#[derive(Default)]
pub(super) struct Diagnostic {
    pub open: bool,
    pub copy_until: f64,
    expanded: HashSet<usize>,
    pub copied: String,
}
fn description<'a>(m: &State, k: &'a str) -> &'a str {
    match k{
        "configuration"=>m.title("配置","Configuration"),
"credential"=>m.title("凭据","Credential"),
"catalog"=>m.title("模型目录","Model catalog"),
"launch"=>m.title("启动传输","Transport"),
"initialize"=>m.title("协议握手","Handshake"),
"tools"=>m.title("工具清单","Tool inventory"),
"AUTH_REQUIRED"=>m.title("服务拒绝认证，请检查此连接的凭据。MCP 原生 OAuth 登录状态需在对应 Harness 中确认。","Authentication was rejected. Check this connection's credentials; native MCP OAuth belongs to the harness."),
"ENVIRONMENT_MISSING"=>m.title("后端缺少配置引用的环境变量。","Referenced environment variables are missing from the daemon."),
"TIMEOUT"=>m.title("服务未在限定时间内返回。","The service did not answer within its time limit."),
"SPAWN_FAILED"=>m.title("无法启动 MCP，请检查可执行文件与工作目录。","Could not start MCP. Check its executable and working directory."),
"PROCESS_EXITED"=>m.title("MCP 在返回检测结果前退出。","MCP exited before the check finished."),
"ENDPOINT_NOT_FOUND"=>m.title("未找到 MCP 端点，请核对完整服务地址。","MCP endpoint not found. Check the full service URL."),
"CATALOG_NOT_SUPPORTED"=>m.title("此地址未提供模型目录；这不代表它不能处理对话。","This endpoint does not expose a model catalog; inference may still be supported."),
"CATALOG_UNAVAILABLE"=>m.title("未能读取模型目录，请检查地址、凭据或原生登录状态。","Could not read the catalog. Check the endpoint, credentials or native login."),
"CREDENTIAL_MISSING"=>m.title("此连接没有保存 API Key，使用无认证请求检测。","No API key is stored; checking without authentication."),
"EMPTY_CATALOG"=>m.title("服务返回了空模型目录。","The service returned an empty model catalog."),
"NO_TOOLS_CAPABILITY"=>m.title("服务未声明工具能力，可能只提供资源或提示词。","This server advertises no tools; it may provide resources or prompts."),
"NETWORK_ERROR"=>m.title("无法连接到服务，请检查网络、代理和地址。","Could not reach the service. Check network, proxy and endpoint."),
"PROTOCOL_ERROR"=>m.title("服务返回的协议数据不符合预期。","The service returned an unexpected protocol response."),
"DISABLED"=>m.title("此连接已停用。","This connection is disabled."),
"TOOL_LIST_LIMIT"=>m.title("工具清单较大，已保留本次读取的结果。","The tool list reached the diagnostic limit; partial results are retained."),
        k=>k
    }
}
fn summary(m: &State, meta: &Value, v: &Value, mcp: bool, checking: bool) -> String {
    let t = |a, b| m.title(a, b);
    if checking {
        return (if mcp {
            t("正在握手检测…", "Running handshake…")
        } else {
            t("正在与服务建立连接…", "Connecting to the service…")
        })
        .to_owned();
    }
    if v.is_null() {
        if meta["lastCheckedAt"].is_string() {
            if let Some(reason) = meta["lastErrorSummary"].as_str() {
                let text = description(m, reason);
                return if text == reason {
                    t("上次检测有待确认项", "Last check needs attention").into()
                } else {
                    text.into()
                };
            }
            let ms = meta["lastLatencyMs"]
                .as_u64()
                .map(|n| format!(" · {n} ms"))
                .unwrap_or_default();
            return format!(
                "{}{ms}",
                t("上次模型目录可读", "Catalog reachable on last check")
            );
        }
        return t("尚未检测", "Not checked").into();
    }
    let ms = v["elapsedMs"].as_u64().unwrap_or_default();
    let status = match str_at(v, "state") {
        "failed" => {
            if mcp {
                t("连接失败", "Connection failed")
            } else {
                t("连接异常 · 查看原因", "Failed · view reason")
            }
        }
        "warning" => t("检测完成 · 有待确认项", "Checked · review required"),
        _ if mcp => t("连接正常", "Connection healthy"),
        _ => t("模型目录可读", "Model catalog reachable"),
    };
    if mcp {
        let mut value = format!("{status} · {ms} ms");
        if let Some(count) = v["toolCount"].as_u64() {
            value += &if m.english() {
                format!(" · {count} tools")
            } else {
                format!(" · 发现 {count} 个工具")
            }
        }
        return value;
    }
    if matches!(str_at(v, "state"), "failed" | "warning") {
        return status.to_string();
    }
    if v["scope"] == "mcp_handshake" {
        return format!(
            "{} · {} {} · {ms} ms",
            t("检测通过", "Verified"),
            v["toolCount"].as_u64().unwrap_or_default(),
            t("个工具", "tools")
        );
    }
    format!(
        "{status} · {} {} · {ms} ms",
        v["modelCount"].as_u64().unwrap_or_default(),
        t("个模型", "models")
    )
}
fn diagnostic_button(m: &State, p: &Pal, target: &Value, disabled: bool) -> El {
    let mcp = m.page == "mcp";
    let checking = m.checks.checking(target);
    let off = disabled || checking || (!mcp && m.busy);
    let name = if checking {
        m.title("检测中", "Checking")
    } else if m.checks.result(target).is_object() {
        m.title("重新检测", "Check again")
    } else {
        m.title("检测连接", "Check connection")
    };
    let key = store::Target::for_row(target);
    let mut glyph = icon(&g::REFRESH_CW, if mcp { 13. } else { 14. }).color(p.muted);
    if checking {
        glyph = glyph.looping(rune::LoopSpec::rotation(0.9))
    }
    row()
        .key("pref-diagnose")
        .focusable(!off)
        .disabled(off)
        .label(name)
        .role("button")
        .help(if disabled {
            m.title("请先保存修改", "Save changes first")
        } else {
            name
        })
        .h(30.)
        .px(if mcp { 11. } else { 10. })
        .radius(if mcp { 8. } else { 7. })
        .border(1., p.border)
        .fill(p.layer1)
        .hover(p.info.alpha(0.08))
        .gap(6.)
        .center_y()
        .opacity(if off { 0.65 } else { 1. })
        .child(glyph)
        .child(label(name, SMALL, p.muted))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if off {
                return;
            }
            s.settings.diag = Diagnostic {
                open: true,
                ..Default::default()
            };
            s.settings.put("diag-query", "");
            store::run(s, key.clone());
            tx.animated()
        })
}

fn state_icon(p: &Pal, step: &Value) -> (&'static Icon, Color) {
    match str_at(step, "state") {
        "passed" => (&g::CHECK, p.success),
        "failed" => (&g::X, p.danger),
        _ => (&g::CIRCLE_ALERT, p.warning),
    }
}
fn reason<'a>(m: &State, step: &'a Value) -> &'a str {
    let code = str_at(step, "code");
    let msg = str_at(step, "message");
    let reason = description(m, code);
    if reason == code && !msg.is_empty() {
        msg
    } else {
        reason
    }
}
fn technical(m: &State, p: &Pal, i: usize, step: &Value, mcp: bool) -> El {
    let on = m.diag.expanded.contains(&i);
    let name = if mcp {
        m.title("查看原始报错", "Technical details")
    } else {
        m.title("技术详情", "Technical details")
    };
    let mut body = col()
        .w_full()
        .key(format!("diagnostic-issue-{i}"))
        .mt(6.)
        .child(
            row()
                .key(format!("pref-tech-{i}"))
                .label(name)
                .focusable(true)
                .role("button")
                .center_y()
                .gap(4.)
                .child(
                    icon(&g::CHEVRON_RIGHT, 13.)
                        .rotate(if on { std::f32::consts::FRAC_PI_2 } else { 0. })
                        .rotate_motion(ease(0.18))
                        .color(p.muted),
                )
                .child(label(name, settings_font(11.5, 500.).lh(17.), p.muted))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    let expanded = &mut s.settings.diag.expanded;
                    if !expanded.remove(&i) {
                        expanded.insert(i);
                    }
                    tx.animated()
                }),
        );
    if on {
        let msg = str_at(step, "message");
        let code = str_at(step, "code");
        let raw = if mcp && !code.is_empty() {
            format!("{code}\n{msg}")
        } else {
            msg.to_string()
        };
        let text = text(raw)
            .w_full()
            .wrap()
            .font(settings_font(11.5, 400.).lh(17.8))
            .color(p.muted)
            .px(11.)
            .py(9.);
        body = body.child(
            scroll(
                p,
                &format!("diagnostic-error-{i}"),
                if mcp { 180. } else { 140. },
                text,
            )
            .mt(8.)
            .border(1., p.border_muted)
            .fill(p.hover)
            .radius(7.),
        )
    }
    body
}
fn inventory(m: &State, p: &Pal, v: &Value, mcp: bool) -> El {
    let t = |a, b| m.title(a, b);
    let tools = items(&v["tools"]);
    let cnt = v["toolCount"].as_u64().unwrap_or(tools.len() as u64);
    let count = format!("{cnt}{}", if v["truncated"] == true { "+" } else { "" });
    let mut query = field(
        m,
        p,
        "diag-query",
        if mcp {
            t("筛选工具…", "Filter tools…")
        } else {
            t("筛选工具", "Filter tools")
        },
    )
    .w(if mcp { 170. } else { 179. })
    .h(26.)
    .radius(6.)
    .px(8.)
    .gap(6.);
    let q = m.value("diag-query").trim().to_lowercase();
    if mcp && !q.is_empty() {
        query = query.child(
            icbutton(p, "diag-clear", t("清空", "Clear"), &g::X, |s, _| {
                s.settings.put("diag-query", "")
            })
            .size(16., 16.),
        )
    }
    let header = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(8.)
        .px(12.)
        .py(9.)
        .child(
            row()
                .center_y()
                .gap(5.)
                .child(label(
                    t("可用工具", "Available tools"),
                    settings_font(12., 600.).lh(18.),
                    p.text,
                ))
                .child(label(&count, SMALL, p.faint)),
        )
        .child(space())
        .child(query);
    let mut list = col().w_full().px(12.);
    let mut hits = 0;
    for (i, tool) in tools.iter().enumerate() {
        let name = str_at(tool, "name").to_string();
        let desc = str_at(tool, "description");
        if !q.is_empty() && !format!("{name} {desc}").to_lowercase().contains(&q) {
            continue;
        }
        if hits > 0 {
            list = list.child(rule(p));
        }
        hits += 1;
        let mut h = row().w_full().center_y().gap(6.).child(
            label(&name, settings_font(12., 550.).lh(18.), p.text)
                .min_w(0.)
                .shrink()
                .help(name.clone()),
        );
        if mcp {
            let copied = m.diag.copied == name;
            let title = if copied {
                t("已复制", "Copied")
            } else {
                t("复制工具名", "Copy tool name")
            };
            h = h.child(
                row()
                    .key(format!("pref-tool-copy-{i}"))
                    .role("button")
                    .label(title)
                    .help(title)
                    .focusable(true)
                    .size(18., 18.)
                    .center()
                    .radius(4.)
                    .hover(p.hover)
                    .child(
                        icon(if copied { &g::CHECK } else { &g::COPY }, 11.).color(if copied {
                            p.success
                        } else {
                            p.faint
                        }),
                    )
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        tx.copy(name.clone());
                        s.settings.diag.copied = name.clone();
                        s.settings.diag.copy_until = s.clock + 1.4;
                        tx.wake_at(s.settings.diag.copy_until)
                    }),
            )
        }
        let mut item = col().w_full().gap(3.).py(9.).child(h);
        if !desc.is_empty() {
            item = item.child(
                muted(desc, p)
                    .font(settings_font(11.5, 400.).lh(17.25))
                    .help(desc.to_owned()),
            )
        }
        list = list.child(item)
    }
    if hits == 0 {
        list = list.child(muted(t("没有匹配的工具", "No matching tools"), p).py(10.))
    }
    card(p)
        .key("diagnostic-inventory")
        .border_layout()
        .radius(10.)
        .clip_soft(0.)
        .child(header)
        .child(rule(p))
        .child(scroll(p, "diagnostic-tool-list", 300., list))
}
fn checking_note(m: &State, p: &Pal, mcp: bool) -> El {
    let description = if mcp {
        m.title(
            "正在执行独立 MCP 传输启动、协议握手与工具清单读取…",
            "Running standalone MCP transport launch, handshake, and tool discovery…",
        )
    } else {
        m.title(
            "检测完成后会保留结果，可随时重新检测。",
            "Results stay available. Run a new check whenever needed.",
        )
    };
    let mut note = row()
        .w_full()
        .center_y()
        .gap(9.)
        .child(
            el().size(8., 8.)
                .radius(4.)
                .fill(p.info)
                .looping(rune::LoopSpec::opacity(1.4, 0., 0.3, 1.)),
        )
        .child(flex(muted(description, p).color(p.muted)));
    if mcp {
        note = note
            .px(12.)
            .py(10.)
            .border(1., p.info.alpha(0.25))
            .fill(p.info.alpha(0.06))
            .radius(9.)
    }
    note
}
/// McpDiagnosticPanel is always visible below the transport configuration.
pub(super) fn mcp(m: &State, p: &Pal, target: &Value, pad: f32) -> El {
    let t = |a, b| m.title(a, b);
    let checking = m.checks.checking(target);
    let v = m.checks.result(target);
    let ink = if checking {
        p.info
    } else {
        match str_at(v, "state") {
            "passed" => p.success,
            "failed" => p.danger,
            "warning" => p.warning,
            _ => p.faint,
        }
    };
    let title = t("连接诊断", "Connection diagnostics");
    let chip = row()
        .gap(6.)
        .center_y()
        .px(8.)
        .py(2.)
        .radius(12.)
        .role("status")
        .fill(if !checking && v.is_null() {
            p.text.alpha(0.045)
        } else {
            ink.alpha(0.11)
        })
        .child(el().size(6., 6.).radius(3.).fill(ink))
        .child(
            label(
                &summary(m, &Value::Null, v, true, checking),
                settings_font(11., 500.).lh(16.5),
                ink,
            )
            .min_w(0.)
            .shrink(),
        );
    let head = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(8.)
        .child(
            row()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gap(10.)
                .child(label(title, settings_font(13., 600.).lh(19.), p.text))
                .child(chip),
        )
        .child(space())
        .child(diagnostic_button(m, p, target, false));
    let mut body = col()
        .key("mcp-diagnostics")
        .label(title)
        .w_full()
        .px(pad)
        .py(16.)
        .child(head);
    if checking {
        return body.child(checking_note(m, p, true).mt(12.));
    }
    if v.is_null() {
        return body.child(muted(t("点击「检测连接」以验证服务连通性、各阶段耗时并读取可用工具清单。","Click Check connection to verify transport, handshake latency, and discoverable tools."),p).mt(10.));
    }
    let steps = items(&v["steps"]);
    if !steps.is_empty() {
        let mut strip = row()
            .key("mcp-steps")
            .label(t("诊断阶段", "Diagnostic stages"))
            .mt(12.)
            .w_full()
            .flex_wrap()
            .gap(6.);
        for step in steps {
            let (ic, c) = state_icon(p, step);
            strip = strip.child(
                row()
                    .center_y()
                    .gap(6.)
                    .py(5.)
                    .px(9.)
                    .border(
                        1.,
                        if step["state"] == "passed" {
                            p.border_muted
                        } else {
                            c.alpha(0.30)
                        },
                    )
                    .border_layout()
                    .radius(8.)
                    .fill(p.hover)
                    .child(
                        el().size(16., 16.)
                            .radius(8.)
                            .fill(c.alpha(0.14))
                            .center()
                            .child(icon(ic, 11.).color(c)),
                    )
                    .child(label(
                        description(m, str_at(step, "id")),
                        settings_font(11.5, 500.).lh(17.),
                        p.text,
                    ))
                    .child(label(
                        &format!("{} ms", step["elapsedMs"].as_u64().unwrap_or_default()),
                        META,
                        p.faint,
                    )),
            )
        }
        body = body.child(strip)
    }
    if let Some(i) = steps
        .iter()
        .position(|s| s["state"] == "failed")
        .or_else(|| steps.iter().position(|s| s["state"] == "warning"))
    {
        let step = &steps[i];
        let (_, c) = state_icon(p, step);
        let message = reason(m, step);
        let mut issue = col()
            .w_full()
            .key("mcp-issue")
            .px(12.)
            .py(10.)
            .mt(12.)
            .radius(9.)
            .border(1., c.alpha(0.28))
            .fill(c.alpha(0.07))
            .child(
                muted(
                    if message.is_empty() {
                        t("连接异常 · 查看原因", "Failed · view reason")
                    } else {
                        message
                    },
                    p,
                )
                .color(c),
            );
        if !str_at(step, "message").is_empty() {
            issue = issue.child(technical(m, p, i, step, true))
        }
        body = body.child(issue)
    }
    let service = str_at(v, "serverName");
    let details = steps
        .iter()
        .find(|s| s["id"] == "initialize" && s["state"] == "passed")
        .map(|s| str_at(s, "message"))
        .unwrap_or_default();
    if v["state"] != "failed" && (!service.is_empty() || !details.is_empty()) {
        let mut banner = col()
            .w_full()
            .gap(3.)
            .mt(10.)
            .radius(9.)
            .px(12.)
            .py(10.)
            .fill(p.hover);
        if !service.is_empty() {
            banner = banner.child(label(service, settings_font(12.5, 600.).lh(18.), p.text))
        }
        if !details.is_empty() {
            banner = banner.child(muted(details, p).color(p.muted))
        }
        body = body.child(banner)
    }
    if !items(&v["tools"]).is_empty() {
        body = body.child(inventory(m, p, v, true).mt(14.))
    }
    body
}

fn steps(m: &State, p: &Pal, v: &Value) -> El {
    let mut list = col().w_full().px(15.).pt(3.).pb(12.).gap(3.);
    for (i, step) in items(&v["steps"]).iter().enumerate() {
        let (ic, c) = state_icon(p, step);
        let mut copy = col().w_full().child(label(
            description(m, str_at(step, "id")),
            settings_font(13., 550.).lh(21.),
            p.text,
        ));
        if !str_at(step, "code").is_empty() {
            copy = copy.child(
                muted(reason(m, step), p)
                    .font(settings_font(13., 400.).lh(21.45))
                    .color(p.muted)
                    .mt(5.),
            );
            if !str_at(step, "message").is_empty() {
                copy = copy.child(technical(m, p, i, step, false))
            }
        }
        list = list
            .child(
                row()
                    .w_full()
                    .gap(10.)
                    .py(10.)
                    .child(
                        el().size(21., 21.)
                            .center()
                            .radius(11.)
                            .fill(c.alpha(0.1))
                            .child(icon(ic, 13.).color(c)),
                    )
                    .child(flex(copy))
                    .child(label(
                        &format!("{} ms", step["elapsedMs"].as_u64().unwrap_or_default()),
                        SMALL,
                        p.muted,
                    )),
            )
            .child(rule(p))
    }
    if !items(&v["tools"]).is_empty() {
        list = list.child(inventory(m, p, v, false))
    }
    list
}
pub(super) fn connection(
    m: &State,
    p: &Pal,
    target: &Value,
    w: f32,
    pad: f32,
    disabled: bool,
) -> El {
    let t = |a, b| m.title(a, b);
    let v = m.checks.result(target);
    let checking = m.checks.checking(target);
    let expanded = m.diag.open;
    let meta = &target["accountMeta"];
    let summary = summary(m, meta, v, false, checking);
    let checked = v["checkedAt"]
        .as_str()
        .or_else(|| meta["lastCheckedAt"].as_str());
    let ink = match str_at(v, "state") {
        "passed" => p.success,
        "warning" => p.warning,
        "failed" => p.danger,
        _ => p.muted,
    };
    let toggle = |s: &mut Desktop, tx: &mut Tx| {
        s.settings.diag.open = !s.settings.diag.open;
        tx.animated()
    };
    let name = t("连接诊断", "Connection diagnostics");
    let mut heading = row()
        .w_full()
        .px(pad)
        .py(11.)
        .min_h(64.)
        .gap(11.)
        .center_y()
        .child(
            el().size(22., 22.)
                .center()
                .child(icon(&g::PLUG, 16.).color(p.muted)),
        )
        .child(
            col()
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .key("diagnostic-heading")
                .focusable(true)
                .role("button")
                .label(name)
                .child(label(name, settings_font(13., 600.).lh(19.), p.text))
                .child(label(&summary, SMALL, ink).help(summary.clone()))
                .on_press(toggle),
        );
    if let Some(time) = checked
        && w > 460.
        && !checking
    {
        heading = heading.child(
            row()
                .center_y()
                .gap(5.)
                .child(icon(&g::CLOCK3, 12.).color(p.muted))
                .child(label(&time_label(time, true), SMALL, p.muted)),
        )
    }
    heading = heading.child(diagnostic_button(m, p, target, disabled));
    if w > 460. {
        heading = heading.child(icbutton(
            p,
            "expand-diagnostic",
            t("展开诊断", "Expand diagnostics"),
            if expanded {
                &g::CHEVRON_UP
            } else {
                &g::CHEVRON_DOWN
            },
            toggle,
        ))
    }
    let mut inner = col()
        .key("account-diagnostic-detail")
        .w_full()
        .animated_height_auto(expanded, ease(0.24));
    if checking {
        inner = inner.child(checking_note(m, p, false).px(16.).pt(8.).pb(17.))
    }
    let scope = if v.is_object() {
        inner = inner.child(steps(m, p, v));
        if v["scope"] == "mcp_handshake" {
            t(
                "独立 MCP 握手检测；原生会话的工具加载和 OAuth 状态以对应 Harness 为准。",
                "Standalone MCP handshake. Native tool loading and OAuth remain harness-specific.",
            )
        } else {
            t(
                "仅检测模型目录，不发送对话，不验证模型推理或协议转换。",
                "Catalog check only. No inference request. Protocol conversion is not tested.",
            )
        }
    } else if checking {
        ""
    } else if checked.is_some() {
        &summary
    } else {
        t(
            "点击检测连接，读取服务的真实返回。",
            "Check the connection to read the service's actual response.",
        )
    };
    if !scope.is_empty() {
        inner = inner.child(
            muted(scope, p)
                .font(settings_font(12., 400.).lh(20.4))
                .color(p.muted)
                .px(15.)
                .py(12.),
        )
    }
    col().w_full().child(heading).child(inner)
}
