//! RemoteDeviceDialog, pending requests and expiring invitations.
use super::*;
const ENTER: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).translate(0., 5.),
    rune::Beat::new(0.24).easing(rune::Easing::cubic(0.22, 1., 0.36, 1.)),
];
fn phone(p: &Pal, c: Option<Color>) -> El {
    let mut avatar = row()
        .size(36., 36.)
        .center()
        .radius(9.)
        .border(1., p.border_muted)
        .fill(p.text.alpha(0.03))
        .child(icon(&g::SMARTPHONE, if c.is_some() { 18. } else { 20. }).color(p.muted));
    if let Some(c) = c {
        avatar = avatar.child(
            el().size(10., 10.)
                .radius(5.)
                .border(2., surface(p))
                .fill(c)
                .pin(None, None, Some(-1.), Some(-1.)),
        )
    }
    avatar
}
fn select_device(m: &mut State, v: &Value, action: &str) {
    m.remote.selected = v.clone();
    m.remote.modal = action.into();
    m.remote.invite = Value::Null;
    m.qr = None;
    m.error.clear()
}
fn card_device(s: &Desktop, p: &Pal, v: &Value, pending: bool, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let punching = v["connectionState"] == "punching";
    let connected = v["connected"] == true;
    let color = if punching || pending {
        p.warning
    } else if connected {
        p.success
    } else {
        p.muted
    };
    let sub = settings_font(11., 450.).lh(16.);
    let id = str_at(v, "id").to_string();
    let name = str_at(v, "name");
    let mut heading = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(label(name, settings_font(13., 600.), p.text).help(name.to_owned()));
    if !pending {
        heading = heading.child(label(
            if punching {
                m.title("打洞中", "Connecting")
            } else if connected {
                m.title("在线", "Online")
            } else {
                m.title("离线", "Offline")
            },
            sub,
            color,
        ))
    }
    let mut copy = col().gap(4.).w_full().child(heading);
    if pending {
        copy = copy.child(label(
            &format!(
                "{} · {}",
                m.title("请求配对", "Pairing request"),
                str_at(v, "code")
            ),
            sub,
            p.muted,
        ))
    } else {
        let chip = |s: &str| {
            row()
                .px(5.)
                .py(1.)
                .border(1., p.border_muted)
                .radius(4.)
                .child(label(s, sub, p.muted))
        };
        let mut meta = row()
            .w_full()
            .center_y()
            .gap(4.)
            .flex_wrap()
            .child(chip(m.title("完整控制", "Full control")))
            .child(chip(m.title("全部项目", "All projects")));
        if !connected {
            let seen = time_label(str_at(v, "lastSeenAt"), true);
            meta = meta.child(space()).child(label(
                &format!("{} {seen}", m.title("上次连接", "Last seen")),
                settings_font(10.5, 450.),
                p.muted,
            ))
        }
        copy = copy.child(meta);
        if connected {
            let (kind, latency) = topology::path(v);
            let path = if punching {
                m.title(
                    "信令已连接，等待 P2P 直连",
                    "Signalling connected, waiting for P2P",
                )
            } else {
                match kind {
                    "direct" => m.title("P2P 直连", "Direct P2P"),
                    "relay" => m.title("加密中继", "Encrypted relay"),
                    "mixed" => m.title("P2P 与中继", "P2P & relay"),
                    _ => m.title("正在优化连接", "Optimizing connection"),
                }
            };
            let detail = latency.map_or_else(|| path.to_string(), |ms| format!("{path} · {ms} ms"));
            copy = copy.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(5.)
                    .child(icon(&g::WIFI, 12.).color(p.muted))
                    .child(label(&detail, sub, p.muted)),
            )
        }
    }
    let review = v.clone();
    let remove = v.clone();
    let key = format!("device-{id}");
    let title = if pending {
        m.title("核对并连接", "Review & connect")
    } else {
        m.title("管理", "Manage")
    };
    let actions = row()
        .center_y()
        .gap(6.)
        .disabled(m.busy)
        .child(
            btn(
                p,
                &format!("device-review-{id}"),
                title,
                None,
                false,
                move |s, _| select_device(&mut s.settings, &review, "review"),
            )
            .h(28.)
            .radius(6.),
        )
        .child(
            icbutton(
                p,
                &format!("device-remove-{id}"),
                if pending {
                    m.title("拒绝配对", "Reject")
                } else {
                    m.title("解除配对", "Unpair")
                },
                if pending { &g::X } else { &g::UNPLUG },
                move |s, _| {
                    if pending {
                        request(s, "reject", json!({"deviceId":id}))
                    } else {
                        select_device(&mut s.settings, &remove, "revoke")
                    }
                },
            )
            .hover(p.danger.alpha(0.12)),
        );
    let mut b = if w <= 340. {
        col()
            .child(
                row()
                    .w_full()
                    .gap(10.)
                    .center_y()
                    .child(phone(p, Some(color)))
                    .child(flex(copy)),
            )
            .child(row().w_full().child(space()).child(actions))
    } else {
        row()
            .center_y()
            .child(phone(p, Some(color)))
            .child(flex(copy))
            .child(actions)
    };
    if !s.reduce_motion {
        b = b.sequence(Sequence::new(ENTER).release())
    }
    b.key(key)
        .w_full()
        .gap(10.)
        .px(pad)
        .py(14.)
        .hover(p.text.alpha(0.025))
}
pub(super) fn paired(s: &Desktop, p: &Pal, w: f32, pad: f32) -> El {
    let m = &s.settings;
    let devices = items(&m.data["devices"]);
    let pending = items(&m.data["pending"]);
    let mut panel = panel_header(
        p,
        m.title("已配对设备", "Paired devices"),
        Some(devices.len()),
        pad,
    );
    if !pending.is_empty() {
        let mut group = col()
            .key("pending-devices")
            .w_full()
            .role("group")
            .label(m.title("待确认设备", "Pending devices"));
        for (i, v) in pending.iter().enumerate() {
            if i > 0 {
                group = group.child(rule(p))
            }
            group = group.child(card_device(s, p, v, true, w, pad));
        }
        panel = panel.child(group).child(rule(p));
    }
    for (i, v) in devices.iter().enumerate() {
        if i > 0 {
            panel = panel.child(rule(p))
        }
        panel = panel.child(card_device(s, p, v, false, w, pad))
    }
    if devices.is_empty() {
        panel = panel.child(
            col()
                .w_full()
                .min_h(143.)
                .padding(17.)
                .gap(7.)
                .center()
                .child(phone(p, None))
                .child(label(
                    m.title("连接你的第一台设备", "Connect your first device"),
                    settings_font(13., 600.),
                    p.text,
                ))
                .child(label(
                    m.title(
                        "开启连接后，扫码并在本机确认配对",
                        "Enable access, scan the code and approve on this computer",
                    ),
                    CAPTION,
                    p.muted,
                )),
        )
    }
    panel
}
pub(crate) fn dismiss(s: &mut Desktop, _: &mut Tx) {
    let m = &mut s.settings;
    if m.busy {
        return;
    }
    let cancel = m.remote.modal == "pair";
    m.remote.modal.clear();
    m.remote.selected = Value::Null;
    m.remote.invite = Value::Null;
    m.error.clear();
    m.qr = None;
    if cancel {
        request(s, "cancelInvite", json!({}))
    }
}
fn pairing(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let r = &m.remote;
    let secs = elapsed(&r.invite["expiresAt"]);
    let mut code = col()
        .size(220., 220.)
        .padding(10.)
        .center()
        .fill(Color::WHITE)
        .radius(10.);
    if let Some(qr) = &m.qr {
        code = code.child(
            el().size(200., 200.)
                .role("img")
                .label(m.title("设备配对二维码", "Device pairing QR code"))
                .pixels_fit(qr.pixels(), rune::SurfaceFit::Fit)
                .opacity(if secs > 0 { 1. } else { 0.12 }),
        )
    }
    if secs == 0 {
        code = code.child(
            col()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .center()
                .gap(9.)
                .child(label(
                    m.title("二维码已过期", "Code expired"),
                    NAV,
                    Color::srgb(0x171717),
                ))
                .child(primary(
                    p,
                    "refresh-pair",
                    m.title("重新生成", "Generate again"),
                    Some(&g::REFRESH_CW),
                    m.busy,
                    |s, _| request(s, "invite", json!({})),
                )),
        )
    }
    let copied = r.copied == "invitation";
    let mut body = col().w_full().center().gap(9.).padding(4.).child(code);
    if !m.error.is_empty() {
        body = body.child(
            muted(&m.error, p)
                .color(p.danger)
                .role("alert")
                .px(12.)
                .py(9.)
                .radius(8.)
                .border(1., p.border_muted),
        )
    }
    body = body
        .child(label(
            str_at(&m.data["settings"], "deviceName"),
            HEADING,
            p.text,
        ))
        .child(label(
            &if secs > 0 {
                format!(
                    "{} {}:{:02}",
                    m.title("有效期", "Expires in"),
                    secs / 60,
                    secs % 60
                )
            } else {
                m.title("请刷新配对码", "Refresh to pair").to_owned()
            },
            SMALL,
            p.muted,
        ))
        .child(
            btn(
                p,
                "copy-invite",
                if copied {
                    m.title("已复制", "Copied")
                } else {
                    m.title("复制配对链接", "Copy pairing link")
                },
                Some(if copied { &g::CHECK } else { &g::COPY }),
                false,
                |s, tx| {
                    let r = &mut s.settings.remote;
                    if elapsed(&r.invite["expiresAt"]) > 0 {
                        tx.copy(str_at(&r.invite, "uri").to_string());
                        r.copied = "invitation".into();
                        r.copy_until = 0.;
                    }
                },
            )
            .disabled(secs == 0),
        );
    if let Some(v) = items(&m.data["pending"]).first().cloned() {
        body = body.child(primary(
            p,
            "pending",
            m.title("查看配对请求", "Review pairing request"),
            Some(&g::ARROW_RIGHT),
            m.busy,
            move |s, _| select_device(&mut s.settings, &v, "review"),
        ))
    }
    dialog(
        s,
        p,
        size,
        512.,
        "remote-pair",
        m.title("配对新设备", "Pair a new device"),
        "",
        body,
        el(),
        dismiss,
    )
}
pub(crate) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    if m.remote.modal == "pair" {
        return pairing(s, p, size);
    }
    let d = &m.remote.selected;
    let name = str_at(d, "name");
    let revoke = m.remote.modal == "revoke";
    let mut body = col().w_full().gap(12.);
    if revoke {
        let hint = if m.english() {
            format!("{name} will disconnect immediately and require pairing again.")
        } else {
            format!("{name} 的连接将立即断开，再次访问需要重新配对。")
        };
        body = body.child(muted(&hint, p).color(p.text).font(REGULAR))
    } else {
        body = body.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(icon(&g::SHIELD_CHECK, 22.).color(p.text))
                .child(label(name, HEADING, p.text)),
        );
        if let Some(code) = d["code"].as_str() {
            let digits = format!(
                "{} {}",
                code.chars().take(3).collect::<String>(),
                code.chars().skip(3).collect::<String>()
            );
            body = body.child(
                col()
                    .w_full()
                    .padding(12.)
                    .center()
                    .gap(6.)
                    .radius(8.)
                    .border(1., p.border_muted)
                    .fill(p.hover)
                    .child(label(
                        m.title("核对手机上的配对码", "Match the code on your phone"),
                        NAV,
                        p.text,
                    ))
                    .child(label(&digits, settings_font(25., 650.), p.text)),
            )
        }
        body = body.child(muted(
            m.title(
                "配对后可在手机上操作全部项目和会话。",
                "Your phone can control all projects and conversations after pairing.",
            ),
            p,
        ))
    }
    let mut yes = primary(
        p,
        "confirm",
        if revoke {
            m.title("解除配对", "Unpair")
        } else {
            m.title("确认连接", "Connect")
        },
        if revoke { None } else { Some(&g::CHECK) },
        m.busy,
        move |s, _| {
            let d = &s.settings.remote.selected;
            let mut payload = json!({"deviceId":d["id"]});
            let op = if revoke {
                "revoke"
            } else if d["code"].is_string() {
                "approve"
            } else {
                payload["name"] = d["name"].clone();
                "updateDevice"
            };
            request(s, op, payload)
        },
    );
    if revoke {
        yes = yes.fill(p.danger)
    }
    let footer = row()
        .w_full()
        .gap(10.)
        .center_y()
        .child(space())
        .child(ghost(p, "cancel", m.title("取消", "Cancel"), None, dismiss).disabled(m.busy))
        .child(yes);
    dialog(
        s,
        p,
        size,
        512.,
        "remote-confirm",
        if revoke {
            m.title("解除设备配对", "Unpair device")
        } else {
            m.title("确认设备连接", "Confirm device")
        },
        "",
        body,
        footer,
        dismiss,
    )
}
