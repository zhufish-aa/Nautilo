//! RemoteTopology.tsx positions and remote-access.css keyframes.
use super::*;
use rune::Beat;
const SONAR: &[Beat] = &[
    Beat::new(0.).opacity(0.52).scale(0.88),
    Beat::new(2.17).opacity(0.).scale(1.48),
    Beat::new(3.5).opacity(0.).scale(1.48),
];
const SCAN: &[Beat] = &[
    Beat::new(0.).opacity(0.),
    Beat::new(0.462).opacity(0.9).translate(31., 0.),
    Beat::new(1.386).opacity(0.9).translate(94., 0.),
    Beat::new(1.98).opacity(0.).translate(134., 0.),
    Beat::new(3.3).opacity(0.).translate(134., 0.),
];
const PACKET: &[Beat] = &[
    Beat::new(0.).opacity(0.),
    Beat::new(0.392).opacity(0.9).translate(23., 0.),
    Beat::new(2.408).opacity(0.9).translate(143., 0.),
    Beat::new(2.8).opacity(0.).translate(166., 0.),
];
const BACK: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(166., 0.),
    Beat::new(0.392).opacity(0.9).translate(143., 0.),
    Beat::new(2.408).opacity(0.9).translate(23., 0.),
    Beat::new(2.8).opacity(0.),
];
fn dot(c: Color, on: bool) -> El {
    let mut dot = el().size(6., 6.).radius(3.).fill(c);
    if on {
        for i in 0..2 {
            dot = dot.child(
                el().key(format!("ping-{i}"))
                    .size(9., 9.)
                    .radius(5.)
                    .absolute(-1.5, -1.5)
                    .border(1., c)
                    .sequence(Sequence::new(SONAR).delay(i as f64).repeating().fps(24.)),
            )
        }
    }
    dot
}
fn drawing(s: &Desktop, p: &Pal, width: f32, state: &str, title: &str) -> El {
    let m = &s.settings;
    let scale = (width / 320.).min(1.);
    let w = 320. * scale;
    let moving = state != "off" && !s.reduce_motion;
    let signal = match state {
        "off" => p.muted,
        "direct" => p.success,
        _ => p.info,
    };
    let mut graph = el().key(format!("topology-{state}")).w(w).h(110. * scale);
    if state == "off" {
        for i in 0..22 {
            graph = graph.child(
                el().absolute((73. + i as f32 * 8.) * scale, 49. * scale)
                    .size(3. * scale, 1.)
                    .fill(signal.alpha(0.34)),
            )
        }
    } else {
        graph = graph.child(
            el().absolute(73. * scale, 49. * scale)
                .size(174. * scale, 1.)
                .fill(signal.alpha(0.34)),
        )
    }
    if moving && state == "waiting" {
        for i in 0..2 {
            graph = graph.child(
                el().key(format!("ring-{i}"))
                    .absolute(21. * scale, 21. * scale)
                    .size(56. * scale, 56. * scale)
                    .radius(28. * scale)
                    .border(1., p.info)
                    .sequence(
                        Sequence::new(SONAR)
                            .delay(i as f64 * 1.2)
                            .repeating()
                            .fps(24.),
                    ),
            )
        }
        graph = graph.child(
            el().key("remote-scan")
                .absolute(76. * scale, 48. * scale)
                .size(34. * scale, 1.5)
                .fill(signal)
                .sequence(Sequence::new(SCAN).repeating().fps(30.)),
        )
    } else if moving {
        for (i, beats) in [PACKET, BACK].into_iter().enumerate() {
            graph = graph.child(
                el().key(format!("packet-{i}"))
                    .size(5., 5.)
                    .radius(3.)
                    .absolute(77. * scale, 49. * scale - 2.5)
                    .fill(signal)
                    .sequence(
                        Sequence::new(beats)
                            .delay(i as f64 * 0.75)
                            .repeating()
                            .fps(30.),
                    ),
            )
        }
    }
    for (x, g, title) in [
        (49., &g::MONITOR, m.title("本机", "Computer")),
        (271., &g::SMARTPHONE, m.title("移动设备", "Mobile device")),
    ] {
        graph = graph
            .child(
                row()
                    .absolute((x - 24.) * scale, 25. * scale)
                    .size(48. * scale, 48. * scale)
                    .radius(12. * scale)
                    .center()
                    .fill(p.layer1)
                    .border(
                        1.,
                        if x > 100. && matches!(state, "relay" | "direct") {
                            p.success
                        } else {
                            signal.alpha(0.37)
                        },
                    )
                    .child(icon(g, 24. * scale).color(signal)),
            )
            .child(
                row()
                    .absolute((x - 48.) * scale, 82. * scale)
                    .size(96. * scale, 16.)
                    .center()
                    .child(label(title, settings_font(10.5, 400.), p.muted)),
            )
    }
    graph.child(
        row()
            .absolute(w * 0.27, 49. * scale - 10.)
            .size(w * 0.46, 20.)
            .center()
            .child(
                row()
                    .px(7.)
                    .h(20.)
                    .center()
                    .radius(5.)
                    .border(1., signal.alpha(0.27))
                    .fill(surface(p))
                    .child(label(title, settings_font(10.5, 450.), signal)),
            ),
    )
}
pub(super) fn path(d: &Value) -> (&str, Option<u64>) {
    let path = items(&d["paths"]).iter().find(|v| v["selected"] == true);
    (
        path.and_then(|v| v["type"].as_str())
            .unwrap_or_else(|| str_at(d, "connectionType")),
        path.and_then(|v| v["latencyMs"].as_u64())
            .or_else(|| d["latencyMs"].as_u64()),
    )
}
pub(super) fn hero(s: &Desktop, p: &Pal, width: f32) -> (El, String) {
    let m = &s.settings;
    let status = &m.data;
    let r = &m.remote;
    let settings = &status["settings"];
    let mode = str_at(settings, "relayMode");
    let only = matches!(mode, "direct" | "local");
    let lan = mode == "lan";
    let error = status["state"] == "error";
    let enabled = settings["enabled"] == true;
    let internet = status["internetReady"] == true;
    let devices = items(&status["devices"])
        .iter()
        .filter(|d| d["connected"] == true && d["connectionState"] != "punching");
    let (mut n, mut direct, mut relay) = (0, false, false);
    for device in devices {
        n += 1;
        let route = path(device).0;
        direct |= matches!(route, "direct" | "mixed");
        relay |= matches!(route, "relay" | "mixed");
    }
    let topology = if !enabled || error {
        "off"
    } else if relay {
        "relay"
    } else if direct || (lan && n > 0) {
        "direct"
    } else if internet && !only {
        "ready"
    } else {
        "waiting"
    };
    let relays = items(&status["relays"]);
    let node = relays
        .iter()
        .find(|v| v["connected"] == true)
        .or_else(|| relays.first());
    let issue = relays
        .iter()
        .map(|v| str_at(v, "error"))
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let feedback = if enabled && !lan && !internet && n == 0 {
        if !issue.is_empty() {
            issue
        } else if r.failed {
            m.title(
                "尚未建立可用的中继连接，可重试或检查节点与当前网络。",
                "No relay connection is available. Retry or check the relay and current network.",
            )
        } else {
            ""
        }
    } else {
        ""
    };
    let connected = format!("{n} {}", m.title("台设备已连接", "devices connected"));
    let title = if !enabled {
        m.title("未开启", "Off")
    } else if error {
        m.title("连接异常", "Connection error")
    } else if n > 0 {
        &connected
    } else if status["state"] == "starting" {
        m.title("正在启动", "Starting")
    } else if only && internet {
        m.title("等待设备直连", "Waiting for direct connection")
    } else if lan {
        m.title("局域网就绪", "LAN ready")
    } else if internet {
        m.title("可远程连接", "Ready for remote connections")
    } else if !issue.is_empty() {
        m.title("中继连接失败", "Relay connection failed")
    } else if r.failed {
        m.title("中继暂未连通", "Relay unavailable")
    } else if r.seen {
        m.title("正在恢复中继连接", "Reconnecting to relay")
    } else {
        m.title("正在连接中继", "Connecting to relay")
    };
    let channel = if direct && relay {
        m.title("P2P 与中继", "P2P & relay")
    } else if direct {
        m.title("P2P 直连", "Direct P2P")
    } else if relay {
        m.title("中继转发", "Relay transport")
    } else if lan {
        m.title("仅局域网", "LAN only")
    } else if only {
        m.title("仅直连 · 辅助打洞", "Direct only · NAT traversal")
    } else if mode == "custom" {
        m.title("中继传输", "Relay transport")
    } else {
        m.title("P2P + 中继回退", "P2P + relay fallback")
    };
    let mut link = match topology {
        "off" => title,
        "direct" if lan => "LAN",
        "direct" => "P2P",
        "relay" if direct => "P2P / Relay",
        "relay" => "Relay",
        "ready" => m.title("中继就绪", "Relay ready"),
        _ => m.title("等待设备", "Waiting for device"),
    }
    .to_owned();
    let measurement = node.and_then(|v| network::find(m, str_at(v, "url")));
    let latency = measurement.and_then(|v| v["latencyMs"].as_u64());
    if topology == "relay"
        && let Some(ms) = latency
    {
        link.push_str(&format!(" · {ms} ms"))
    }
    let state_color = if error {
        p.warning
    } else if n > 0 {
        p.success
    } else if !enabled {
        p.muted
    } else {
        p.info
    };
    let stack = width <= 565.;
    let pad = if stack { 15. } else { 28. };
    let right = if stack {
        width - pad * 2. - 2.
    } else {
        (width - pad * 2. - 20.) * 0.92 / 1.92
    };
    let host = str_at(settings, "deviceName");
    let copy = col()
        .items_start()
        .w_full()
        .gap(4.)
        .child(
            row()
                .center_y()
                .gap(7.)
                .px(8.)
                .py(3.)
                .mb(6.)
                .radius(6.)
                .border(1., p.border_muted)
                .child(dot(state_color, !s.reduce_motion && enabled && !error))
                .child(label(title, CAPTION, p.muted)),
        )
        .child(label(
            m.title("本机电脑", "This computer"),
            settings_font(11., 450.),
            p.muted,
        ))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(5.)
                .child(label(host, settings_font(24., 650.).lh(30.), p.text).help(host.to_owned()))
                .child(copy_button(
                    m,
                    p,
                    "host",
                    m.title("复制电脑名称", "Copy computer name"),
                    host,
                )),
        )
        .child(label(
            m.title("从手机继续你的工作", "Continue your work from your phone"),
            settings_font(13., 400.).lh(20.),
            p.muted,
        ))
        .child(
            primary(
                p,
                "invite",
                m.title("配对新设备", "Pair a device"),
                Some(&g::QR_CODE),
                m.busy || status["state"] != "listening",
                |s, _| request(s, "invite", json!({})),
            )
            .mt(9.),
        );
    let mut figure = row()
        .w_full()
        .child(space())
        .child(drawing(s, p, right, topology, &link));
    if stack {
        figure = figure.child(space())
    }
    let visual = col()
        .w(right)
        .gap(3.)
        .child(
            row()
                .w_full()
                .gap(9.)
                .center_y()
                .child(space())
                .child(label(
                    m.title("远程连接", "Remote access"),
                    CAPTION,
                    p.muted,
                ))
                .child(
                    toggle(
                        p,
                        "remote",
                        m.title("开启远程连接", "Enable remote access"),
                        enabled,
                        true,
                        |s, on| {
                            let mut d = s.settings.data["settings"].clone();
                            d["enabled"] = json!(on);
                            save_settings(s, d, "toggleRemote")
                        },
                    )
                    .disabled(m.busy || status["supported"] != true),
                ),
        )
        .child(figure);
    let mut top = if stack {
        col().child(visual).child(copy)
    } else {
        row().center_y().child(flex(copy)).child(visual)
    };
    if topology != "off" {
        let c = if topology == "direct" {
            p.success
        } else {
            p.info
        };
        top = top.radial_gradient(
            [0.77, 0.31],
            [width * 0.56, 196.],
            [(0., c.alpha(0.105)), (1., c.alpha(0.))],
        )
    }
    let cell = |g: El, txt: &str| {
        row()
            .center_y()
            .gap(6.)
            .child(g)
            .child(label(txt, CAPTION, p.muted))
    };
    let divider = || el().w(1.).h(14.).fill(p.border_muted);
    let mut footer = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .px(pad)
        .py(12.)
        .gap(11.)
        .fill(p.text.alpha(0.015))
        .child(cell(
            icon(&g::SHIELD_CHECK, 14.).color(p.muted),
            m.title("端到端加密", "End-to-end encrypted"),
        ))
        .child(row().center_y().gap(11.).child(divider()).child(cell(
            dot(if n > 0 { p.success } else { p.muted }, false),
            &format!("{n} {}", m.title("台设备在线", "devices online")),
        )))
        .child(
            row()
                .center_y()
                .gap(11.)
                .child(divider())
                .child(cell(icon(&g::ZAP, 13.).color(p.muted), channel)),
        );
    if let Some(v) = node {
        let domain_name = |v: &Value| {
            let uri = str_at(v, "url");
            url::Url::parse(uri)
                .ok()
                .map(|u| u[url::Position::BeforeHost..url::Position::AfterPort].to_owned())
                .unwrap_or_else(|| uri.to_owned())
        };
        let domain = domain_name(v);
        let hosts = relays
            .iter()
            .map(|v| {
                format!(
                    "{} · {}",
                    domain_name(v),
                    if v["connected"] == true {
                        m.title("就绪", "Ready")
                    } else {
                        m.title("重连中", "Reconnecting")
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let label = if only {
            m.title("辅助节点", "Rendezvous")
        } else {
            m.title("当前节点", "Relay node")
        };
        footer = footer.child(space()).child(
            cell(
                icon(&g::GLOBE2, 14.).color(p.muted),
                &format!("{label} {domain}"),
            )
            .children(measurement.map(|v| network::signal(m, p, v)))
            .help(hosts),
        )
    }
    (
        col()
            .w_full()
            .fill(surface(p))
            .radius(14.)
            .clip_soft(0.)
            .border(1., p.border_muted)
            .child(
                top.w_full()
                    .gap(18.)
                    .px(pad)
                    .py(if stack { 15. } else { 24. }),
            )
            .child(rule(p))
            .child(footer),
        feedback.to_owned(),
    )
}
