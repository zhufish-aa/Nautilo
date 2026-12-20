//! RemoteNetworkSettings, RelayNodeSelect and relay-catalog.ts
use super::*;
const REVEAL: &[rune::Beat] = &[
    rune::Beat::new(0.)
        .opacity(0.1)
        .scale(0.98)
        .translate(0., -2.),
    rune::Beat::new(0.22).easing(rune::Easing::cubic(0.34, 1.56, 0.64, 1.)),
];
pub(super) fn set_urls(m: &mut State, urls: &[Value]) {
    m.remote.probe_dirty = true;
    let values = urls.iter().filter_map(Value::as_str).collect::<Vec<_>>();
    m.remote.addresses = values.len().max(1);
    m.put("relays", &values.join("\n"));
    m.fields.retain(|k, _| !k.starts_with("relay-url-"));
    for (i, v) in values.iter().enumerate() {
        m.put(&format!("relay-url-{i}"), v)
    }
}
pub(super) fn edited(m: &State) -> Value {
    let mut draft = m.draft.clone();
    if !draft.is_object() {
        return draft;
    }
    draft["deviceName"] = json!(m.value("deviceName"));
    if matches!(str_at(&draft, "relayMode"), "local" | "direct") {
        let lines = m.value("relays");
        draft["relayUrls"] = if lines.is_empty() {
            json!([])
        } else {
            json!(lines.split('\n').collect::<Vec<_>>())
        }
    } else if draft["relayMode"] == "custom"
        && (m.remote.custom || !items(&draft["relayUrls"]).is_empty())
    {
        draft["relayUrls"] = json!(
            (0..m.remote.addresses.max(1))
                .map(|i| m.value(&format!("relay-url-{i}")))
                .collect::<Vec<_>>()
        )
    }
    draft
}
fn clean(url: &str) -> Option<url::Url> {
    let mut value = url::Url::parse(url.trim()).ok()?;
    if value.scheme() != "https"
        || value.host_str().is_none()
        || !value.username().is_empty()
        || value.password().is_some()
        || value.query().is_some()
        || value.fragment().is_some()
    {
        return None;
    }
    if let Some(host) = value
        .host_str()
        .and_then(|v| v.strip_suffix('.'))
        .map(str::to_string)
    {
        value.set_host(Some(&host)).ok()?
    }
    Some(value)
}
pub(super) fn normalized(v: &Value) -> Value {
    let mut list = vec![];
    for url in items(v)
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        if !list.contains(&url) {
            list.push(url)
        }
    }
    json!(list)
}
pub(super) fn invalid(m: &State, settings: &Value) -> Option<&'static str> {
    if !matches!(str_at(settings, "relayMode"), "custom" | "direct" | "local") {
        return None;
    }
    let urls = normalized(&settings["relayUrls"]);
    if items(&urls).len() > 4 {
        return Some(m.title("最多填写 4 个中继地址。", "Enter at most 4 relay URLs."));
    }
    if items(&urls)
        .iter()
        .any(|v| v.as_str().and_then(clean).is_none())
    {
        return Some(m.title(
            "请填写有效的 HTTPS 中继地址，或留空使用公共节点。",
            "Enter a valid HTTPS relay URL, or leave blank to use public nodes.",
        ));
    }
    None
}
fn catalog_urls(m: &State) -> Option<Value> {
    let d = edited(m);
    let enabled = m.data["settings"]["enabled"] == true && m.data["settings"]["relayMode"] != "lan";
    if d["relayMode"] != "custom" && !enabled {
        return None;
    }
    Some(json!(
        items(&d["relayUrls"])
            .iter()
            .filter_map(Value::as_str)
            .filter_map(clean)
            .map(String::from)
            .take(4)
            .collect::<Vec<_>>()
    ))
}
pub(super) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    // Rebuild the URL list only after an edit or a change of network mode.
    if std::mem::take(&mut s.settings.remote.probe_dirty) {
        let urls = catalog_urls(&s.settings);
        let m = &mut s.settings;
        let r = &mut m.remote;
        if urls != r.probe_urls {
            r.probe_urls = urls;
            r.relay_request = 0;
            r.relay_at = 0.;
            r.relay_error.clear();
            r.catalog = Value::Null;
            if let Some(urls) = &r.probe_urls {
                if let Some((_, catalog)) = m.relay_cache.entries.iter().find(|(k, _)| k == urls) {
                    r.catalog = catalog.clone();
                    return true;
                }
                r.relay_at = now + 0.24;
            } else {
                return true;
            }
        }
    }
    let r = &mut s.settings.remote;
    if r.relay_at == 0. {
        return false;
    }
    if now < r.relay_at {
        tx.wake_at(r.relay_at);
        return false;
    }
    r.relay_at = 0.;
    let urls = r.probe_urls.clone();
    query(s, "relays", json!({"urls":urls,"refresh":false}));
    true
}
pub(super) fn probe(s: &mut Desktop) {
    let urls = catalog_urls(&s.settings);
    if urls.is_none() || s.settings.remote.relay_request != 0 {
        return;
    }
    s.settings.remote.probe_dirty = false;
    s.settings.remote.relay_error.clear();
    s.settings.remote.probe_urls = urls.clone();
    s.settings.remote.relay_at = 0.;
    query(s, "relays", json!({"urls":urls,"refresh":true}))
}
pub(super) fn find<'a>(m: &'a State, url: &str) -> Option<&'a Value> {
    let key = clean(url)?;
    items(&m.remote.catalog["nodes"])
        .iter()
        .find(|v| clean(str_at(v, "url")).as_ref() == Some(&key))
}
pub(super) fn signal(m: &State, p: &Pal, node: &Value) -> El {
    let (txt, ink, filled) = if let Some(n) = node["latencyMs"].as_u64() {
        let (color, n_bar) = if n < 80 {
            (p.success, 3)
        } else if n <= 200 {
            (p.warning, 2)
        } else {
            (p.danger, 1)
        };
        (format!("{n} ms"), color, n_bar)
    } else {
        (
            (if !str_at(node, "error").is_empty() {
                m.title("无法测速", "Probe failed")
            } else {
                "—"
            })
            .to_string(),
            p.faint,
            0,
        )
    };
    let mut bars = row().gap(1.);
    for (i, h) in [3., 5., 8.].into_iter().enumerate() {
        bars = bars.child(el().size(2., h).mt(8. - h).radius(1.).fill(if i < filled {
            ink
        } else {
            ink.alpha(0.35)
        }))
    }
    row()
        .center_y()
        .gap(4.)
        .px(5.)
        .py(2.)
        .radius(5.)
        .border(1., p.border_muted)
        .child(bars)
        .child(label(&txt, settings_font(10.5, 500.), ink))
        .help(
            node["error"]
                .as_str()
                .unwrap_or(m.title(
                    "电脑到节点的 HTTPS 往返时间",
                    "PC-to-node HTTPS round-trip time",
                ))
                .to_owned(),
        )
}
fn region<'a>(m: &State, v: &'a Value) -> &'a str {
    match str_at(v, "region") {
        "asia-pacific" => m.title("亚太 · 新加坡", "Asia Pacific · Singapore"),
        "europe" => m.title("欧洲", "Europe"),
        "north-america-west" => m.title("北美西部", "North America West"),
        "north-america-east" => m.title("北美东部", "North America East"),
        "custom" => m.title("自建中继", "Self-hosted relay"),
        _ => first(v, &["name", "url"]),
    }
}
fn choose_node(s: &mut Desktop, node: &str) {
    let m = &mut s.settings;
    m.confirm.clear();
    m.remote.probe_dirty = true;
    m.remote.custom = node == "custom";
    if !m.remote.custom {
        let urls = items(&m.remote.catalog["nodes"])
            .iter()
            .find(|v| v["id"] == node)
            .map(|v| vec![v["url"].clone()])
            .unwrap_or_default();
        set_urls(m, &urls);
        m.draft["relayUrls"] = Value::Array(urls);
    }
}
fn picker(m: &State, p: &Pal, urls: &[Value]) -> El {
    let auto = m.title("公共节点 · 自动选择", "Public relays · automatic");
    let custom = m.title("自建中继", "Self-hosted relay");
    let selected = if urls.len() == 1 && !m.remote.custom {
        find(m, urls[0].as_str().unwrap_or_default()).filter(|v| v["source"] == "public")
    } else {
        None
    };
    let key = selected
        .map(|n| str_at(n, "id"))
        .unwrap_or(if m.remote.custom || !urls.is_empty() {
            "custom"
        } else {
            "public-auto"
        });
    let open = m.confirm == "relay-menu";
    let ic = |custom| icon(if custom { &g::SERVER } else { &g::GLOBE2 }, 15.).color(p.muted);
    let header = row()
        .key("pref-relay-picker")
        .role("button")
        .label(m.title("中继节点", "Relay node"))
        .focusable(true)
        .w_full()
        .min_h(40.)
        .gap(7.)
        .px(9.)
        .center_y()
        .border(1., p.border)
        .fill(p.layer1)
        .radius(7.)
        .child(ic(key == "custom"))
        .child(
            label(
                selected
                    .map(|n| region(m, n))
                    .unwrap_or(if key == "custom" { custom } else { auto }),
                SMALL,
                p.text,
            )
            .grow(1.),
        )
        .children(selected.map(|v| signal(m, p, v)))
        .child(
            icon(&g::CHEVRON_DOWN, 14.)
                .color(p.muted)
                .rotate(if open { std::f32::consts::PI } else { 0. })
                .rotate_motion(ease(0.18)),
        )
        .disabled(m.busy)
        .on_press(move |s: &mut Desktop, _: &mut Tx| {
            s.settings.confirm = if open {
                String::new()
            } else {
                "relay-menu".into()
            }
        });
    let mut content = col().items_start().w_full().gap(7.).child(header);
    if open {
        let mut list = col()
            .key("relay-options")
            .role("group")
            .label(m.title("选择中继节点", "Choose relay node"))
            .sequence(Sequence::new(REVEAL).release())
            .w_full()
            .padding(4.)
            .gap(3.)
            .radius(8.)
            .border(1., p.border)
            .fill(p.layer1);
        let mut choices = vec![("public-auto", auto, None)];
        for v in items(&m.remote.catalog["nodes"])
            .iter()
            .filter(|v| v["source"] == "public")
        {
            choices.push((str_at(v, "id"), region(m, v), Some(v)))
        }
        choices.push(("custom", custom, None));
        for (id, n, node) in choices {
            let mut copy = col().w_full().child(label(n, SMALL, p.text));
            if let Some(u) = node.and_then(|v| clean(str_at(v, "url"))) {
                copy = copy.child(label(
                    u.host_str().unwrap_or_default(),
                    settings_font(10.5, 400.),
                    p.faint,
                ))
            }
            let k = id.to_string();
            let mut b = row()
                .key(format!("pref-relay-{id}"))
                .role("button")
                .label(n.to_owned())
                .disabled(m.busy)
                .focusable(true)
                .center_y()
                .w_full()
                .gap(7.)
                .radius(5.)
                .px(7.)
                .py(5.)
                .min_h(33.)
                .hover(p.info.alpha(0.05))
                .child(ic(id == "custom"))
                .child(flex(copy))
                .children(node.map(|v| signal(m, p, v)));
            if id == key {
                b = b
                    .fill(p.info.alpha(0.1))
                    .child(icon(&g::CHECK, 14.).color(p.info))
            }
            list = list.child(b.on_press(move |s: &mut Desktop, tx: &mut Tx| {
                choose_node(s, &k);
                tx.focus("pref-relay-picker", false)
            }))
        }
        content = content.child(list)
    }
    if key == "custom" {
        content = content.child(label(m.title("服务器地址", "Server URL"), SMALL, p.text));
        for i in 0..m.remote.addresses.max(1) {
            let field_name = format!("relay-url-{i}");
            let node = find(m, m.value(&field_name));
            let mut line = row()
                .center_y()
                .gap(7.)
                .w_full()
                .child(flex(field(m, p, &field_name, "https://relay.example.com")))
                .children(node.map(|v| signal(m, p, v)));
            if i > 0 {
                line = line.child(icbutton(
                    p,
                    &format!("remove-relay-{i}"),
                    m.title("移除此地址", "Remove address"),
                    &g::X,
                    move |s, _| {
                        let m = &mut s.settings;
                        let mut v = edited(m);
                        if let Some(urls) = v["relayUrls"].as_array_mut()
                            && i < urls.len()
                        {
                            urls.remove(i);
                            set_urls(m, urls);
                            m.draft = v
                        }
                    },
                ))
            }
            content = content.child(line)
        }
        if m.remote.addresses < 4 {
            content = content.child(ghost(
                p,
                "add-relay",
                m.title("添加备用地址", "Add backup URL"),
                Some(&g::PLUS),
                |s, tx| {
                    let m = &mut s.settings;
                    m.remote.custom = true;
                    m.remote.probe_dirty = true;
                    let i = m.remote.addresses;
                    m.remote.addresses += 1;
                    tx.focus(format!("pref-field-relay-url-{i}"), false)
                },
            ))
        }
    }
    if !m.remote.relay_error.is_empty() {
        content = content.child(
            muted(
                m.title("测速未完成，可以重试。", "Latency test failed. Try again."),
                p,
            )
            .help(m.remote.relay_error.clone()),
        )
    } else if m.remote.relay_request != 0 {
        content = content.child(muted(
            m.title("正在测量节点延迟…", "Measuring relay latency…"),
            p,
        ))
    }
    let show = m.value("requirements") == "open";
    content = content.child(ghost(
        p,
        "requirements",
        m.title("自部署要求", "Self-hosting requirements"),
        Some(if show {
            &g::CHEVRON_DOWN
        } else {
            &g::CHEVRON_RIGHT
        }),
        move |s, _| {
            s.settings
                .put("requirements", if show { "" } else { "open" })
        },
    ));
    if show {
        content=content.child(muted(m.title("兼容 Iroh Relay 1.4.1、可访问的公网地址、TCP 443 与受信任的 HTTPS 证书。无域名时可使用公网 IP 证书。","Iroh Relay 1.4.1, a reachable public address, TCP 443 and a trusted HTTPS certificate. A public IP certificate also works."),p))
    }
    content
}
fn change_mode(s: &mut Desktop, value: String) {
    let m = &mut s.settings;
    let mut draft = edited(m);
    draft["relayMode"] = json!(value);
    set_urls(m, items(&draft["relayUrls"]));
    m.draft = draft.clone();
    m.remote.custom = false;
    m.confirm.clear();
    save_settings(s, draft, "save")
}
fn note_text(m: &State, mode: &str) -> &'static str {
    match mode{
      "lan"=>m.title("关闭公网发现和中继，适合已知地址可互通的局域网。切换网络或重启后无法连接时，请重新扫码更新地址。","Disables public discovery and relays. Use on a reachable LAN. Scan again if addresses change."),
      "custom"=>m.title("通过所选中继传输，跳过直连尝试。设备卡片显示手机与电脑之间的实际连接延迟。","Uses the selected relay without direct attempts. Device cards show the actual phone-to-PC connection latency."),
      "direct"|"local"=>m.title("支持不同网络间尝试 NAT 打洞。辅助节点用于发现和建立连接，聊天与文件只通过 P2P 直连。打洞失败会提示，业务数据不会自动改走中继。需要新版手机端。","Attempts NAT traversal across networks. Assistance nodes establish connectivity. Chat and files use direct P2P only. Requires the updated mobile app."),
      _=>m.title("自动尝试 P2P 直连，无法直连时使用公共中继。实际路径与往返延迟显示在设备卡片中。","Attempts a direct P2P connection, with public relay fallback. Each device shows its actual data path and round-trip latency.")
    }
}
pub(super) fn view(m: &State, p: &Pal, width: f32, pad: f32, stack: bool) -> El {
    let draft = edited(m);
    let mode = str_at(&draft, "relayMode");
    let custom = mode == "custom";
    let name = m.title("电脑名称", "Computer name");
    let field_name = col()
        .w_full()
        .gap(5.)
        .child(label(name, SMALL, p.text))
        .child(field(m, p, "deviceName", name));
    let field_mode = col()
        .w_full()
        .gap(5.)
        .child(label(m.title("网络方式", "Network mode"), SMALL, p.text))
        .child(
            select(
                m,
                p,
                "relayMode",
                if mode == "local" { "direct" } else { mode },
                "—",
                options(&[
                    (
                        "automatic",
                        m.title("自动 · P2P 与公共中继", "Automatic · P2P & public relay"),
                    ),
                    (
                        "direct",
                        m.title(
                            "仅直连 · 跨网络 NAT 打洞",
                            "Direct only · cross-network NAT traversal",
                        ),
                    ),
                    (
                        "custom",
                        m.title("中继 · 公共或自定义节点", "Relay · public or custom nodes"),
                    ),
                    (
                        "lan",
                        m.title(
                            "局域网离线 · 关闭互联网辅助",
                            "Offline LAN · no Internet assistance",
                        ),
                    ),
                ]),
                change_mode,
            )
            .h(36.),
        );
    let fields = if stack {
        col().child(field_name).child(field_mode)
    } else {
        row()
            .child(field_name.w((width - pad * 2. - 12.) * 0.4))
            .child(flex(field_mode))
    };
    let mut routes = col().w_full().px(pad).py(12.).gap(7.);
    if custom || draft["enabled"] == true && mode != "lan" {
        let title = if custom {
            m.title("中继节点", "Relay node")
        } else {
            m.title("节点测速", "Relay latency")
        };
        routes = routes.child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .flex_wrap()
                .child(label(title, settings_font(12., 650.), p.text))
                .child(label(
                    m.title("电脑 → 节点 · HTTPS", "PC → relay · HTTPS"),
                    settings_font(10.5, 450.),
                    p.muted,
                ))
                .child(space())
                .child(
                    btn(
                        p,
                        "probe",
                        m.title("重新测速", "Retest latency"),
                        Some(if m.remote.relay_request != 0 {
                            &g::LOADER_CIRCLE
                        } else {
                            &g::REFRESH_CW
                        }),
                        false,
                        |s, _| probe(s),
                    )
                    .h(28.)
                    .radius(6.)
                    .disabled(m.remote.relay_request != 0),
                ),
        )
    }
    if custom {
        routes = routes.child(picker(m, p, items(&draft["relayUrls"])))
    }
    if matches!(mode, "direct" | "local") {
        routes = routes
            .child(muted(
                m.title(
                    "打洞辅助节点（可选，留空使用公共节点）",
                    "Rendezvous nodes (optional)",
                ),
                p,
            ))
            .child(multiline(m, p, "relays", "https://relay.example.com").min_h(54.))
    }
    let invalid = invalid(m, &draft);
    if let Some(e) = invalid {
        routes = routes.child(muted(e, p).color(p.danger))
    }
    routes = routes.child(muted(note_text(m, mode), p).font(settings_font(11.5, 400.).lh(17.8)));
    let mut system = col().gap(10.).w_full().px(pad).py(12.).child(
        row()
            .w_full()
            .gap(10.)
            .center_y()
            .child(flex(
                muted(
                    m.title(
                        "远程连接开启时保持电脑唤醒",
                        "Keep computer awake while remote access is on",
                    ),
                    p,
                )
                .color(p.text),
            ))
            .child(toggle(
                p,
                "awake",
                m.title("保持电脑唤醒", "Keep computer awake"),
                draft["keepAwake"] == true,
                false,
                |s, on| s.settings.draft["keepAwake"] = json!(on),
            )),
    );
    if let Some(id) = m.data["endpointId"].as_str() {
        system = system.child(
            row()
                .w_full()
                .gap(10.)
                .center_y()
                .child(label(m.title("设备 ID", "Device ID"), SMALL, p.muted))
                .child(flex(
                    label(id, settings_font(11., 400.), p.muted).help(id.to_owned()),
                ))
                .child(copy_button(
                    m,
                    p,
                    "endpoint",
                    m.title("复制设备 ID", "Copy device ID"),
                    id,
                )),
        )
    }
    let disabled = m.busy
        || draft == m.data["settings"]
        || m.value("deviceName").trim().is_empty()
        || invalid.is_some();
    panel_header(
        p,
        m.title("连接与中继设置", "Connection and relay settings"),
        None,
        pad,
    )
    .child(fields.w_full().px(pad).py(12.).gap(10.).disabled(m.busy))
    .child(rule(p))
    .child(routes.disabled(m.busy))
    .child(rule(p))
    .child(system.disabled(m.busy))
    .child(rule(p))
    .child(row().w_full().px(pad).py(12.).child(space()).child(primary(
        p,
        "save-network",
        m.title("保存设置", "Save settings"),
        None,
        disabled,
        |s, _| save_settings(s, edited(&s.settings), "save"),
    )))
}
