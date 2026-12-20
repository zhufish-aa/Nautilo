//! RemoteAccessPanel. Status polling and relay measurements never replace the user's edits.
use super::{primitives::*, *};
mod devices;
mod network;
mod topology;
pub(super) use devices::{dismiss, overlay};

// Same lifetime as the workbench. The original RelayNodeSelect keeps eight
// recent catalogs and performs only one automatic round of latency probes.
#[derive(Default)]
pub(super) struct RelayCache {
    entries: std::collections::VecDeque<(Value, Value)>,
    measured: bool,
}
pub(super) fn relay_edited(s: &mut Desktop, _: &mut Tx) {
    s.settings.remote.probe_dirty = true;
}
#[derive(Default)]
pub(super) struct Remote {
    status_request: u64,
    relay_request: u64,
    refresh_at: f64,
    relay_at: f64,
    next_tick: f64,
    since: Option<f64>,
    seen: bool,
    failed: bool,
    status_error: String,
    relay_error: String,
    pub(super) catalog: Value,
    probe_dirty: bool,
    custom: bool,
    addresses: usize,
    probe_urls: Option<Value>,
    pub(super) modal: String,
    pub(super) selected: Value,
    invite: Value,
    copied: String,
    copy_until: f64,
}
const CAPTION: TextStyle = settings_font(11.5, 450.).lh(17.);
fn elapsed(deadline: &Value) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    deadline
        .as_u64()
        .unwrap_or_default()
        .saturating_sub(now)
        .div_ceil(1000)
}
fn restore(m: &mut State) {
    let settings = m.data["settings"].clone();
    m.put("deviceName", str_at(&settings, "deviceName"));
    network::set_urls(m, items(&settings["relayUrls"]));
    m.draft = settings;
    m.remote.custom = false;
}
fn snapshot(m: &mut State, v: Value, now: f64, reset: bool) {
    let changed = m.draft.is_object() && network::edited(m) != m.data["settings"];
    m.remote.probe_dirty |= m.data["settings"]["enabled"] != v["settings"]["enabled"]
        || m.data["settings"]["relayMode"] != v["settings"]["relayMode"];
    m.data = v;
    if reset || !changed {
        if reset || m.draft != m.data["settings"] {
            restore(m)
        }
    } else {
        m.draft["enabled"] = m.data["settings"]["enabled"].clone()
    }
    let r = &mut m.remote;
    r.refresh_at = now + 2.;
    r.status_error.clear();
    let needs = m.data["settings"]["enabled"] == true && m.data["settings"]["relayMode"] != "lan";
    if !needs {
        r.since = None;
        r.seen = false;
        r.failed = false
    } else if m.data["internetReady"] == true {
        r.seen = true;
        r.since = None;
        r.failed = false
    } else {
        r.since.get_or_insert(now);
    }
}
pub(super) fn loaded(s: &mut Desktop, op: &str, v: Value) {
    let m = &mut s.settings;
    let r = &mut m.remote;
    r.status_request = 0;
    r.refresh_at = s.clock;
    if op == "invite" {
        if let Some(cache) = &m.images
            && let Some(svg) = v["qrSvg"].as_str()
        {
            m.qr = Some(cache.load_scaled(svg.as_bytes().to_vec(), 200., 2.))
        }
        r.invite = v;
        r.modal = "pair".into();
        r.copied.clear();
        r.next_tick = s.clock;
        return;
    }
    if matches!(op, "approve" | "updateDevice" | "revoke" | "cancelInvite") {
        r.modal.clear();
        r.selected = Value::Null;
        r.invite = Value::Null;
        m.qr = None
    }
    if matches!(op, "toggleRemote" | "save") {
        r.since = None;
        r.failed = false
    }
    snapshot(m, v, s.clock, op == "save" || !m.draft.is_object());
}
fn query(s: &mut Desktop, op: &'static str, payload: Value) {
    if s.headless {
        return;
    }
    let serial = s.counter + 1;
    let m = &mut s.settings;
    if op == "remoteStatus" {
        m.remote.status_request = serial
    } else {
        m.remote.relay_request = serial
    }
    let revision = m.serial;
    s.command(
        Action::SettingsRead(serial, op, String::new(), revision),
        "settings",
        json!({"page":"remote","operation":op,"payload":payload,"sessionId":null}),
    )
}
pub(super) fn reply(s: &mut Desktop, serial: u64, op: &str, revision: u64, mut v: Value) -> bool {
    let m = &mut s.settings;
    if m.page != "remote" {
        return false;
    }
    let error = str_at(&v, "error").to_string();
    let data = v["data"]["value"].take();
    if op == "remoteStatus" {
        if m.remote.status_request != serial {
            return false;
        }
        m.remote.status_request = 0;
        if m.busy || m.serial != revision {
            return false;
        }
        if !error.is_empty() {
            m.remote.status_error = error;
            return true;
        }
        let dirty = m.data != data || !m.remote.status_error.is_empty();
        snapshot(m, data, s.clock, false);
        return dirty;
    }
    if m.remote.relay_request != serial {
        return false;
    }
    let r = &mut m.remote;
    r.relay_request = 0;
    r.relay_error = error;
    if data.is_object() {
        let cache = &mut m.relay_cache;
        let measure = !cache.measured
            && items(&data["nodes"])
                .iter()
                .any(|n| n["measuredAt"].is_null());
        cache.measured = true;
        if let Some(urls) = &r.probe_urls {
            cache.entries.retain(|(k, _)| k != urls);
            if cache.entries.len() >= 8 {
                cache.entries.pop_front();
            }
            cache.entries.push_back((urls.clone(), data.clone()))
        }
        r.catalog = data;
        if measure {
            network::probe(s)
        }
    }
    true
}
pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    if s.settings.page != "remote" || s.headless || s.settings.data.is_null() {
        return false;
    }
    let m = &mut s.settings;
    let r = &mut m.remote;
    let mut dirty = false;
    if r.copy_until > 0. {
        if r.copy_until <= now {
            r.copied.clear();
            r.copy_until = 0.;
            dirty = true
        } else {
            tx.wake_at(r.copy_until)
        }
    }
    if r.modal == "pair" {
        if now >= r.next_tick {
            r.next_tick = now + 1.;
            dirty = true
        }
        if elapsed(&r.invite["expiresAt"]) > 0 {
            tx.wake_at(r.next_tick)
        }
    }
    if let Some(since) = r.since
        && !r.failed
    {
        if now - since >= 15. {
            r.failed = true;
            dirty = true
        } else {
            tx.wake_at(since + 15.)
        }
    }
    if now >= r.refresh_at && !m.busy && r.status_request == 0 {
        r.refresh_at = now + 2.;
        query(s, "remoteStatus", json!({}));
    }
    if s.settings.remote.refresh_at > now {
        tx.wake_at(s.settings.remote.refresh_at)
    }
    dirty | network::poll(s, now, tx)
}
fn save_settings(s: &mut Desktop, mut d: Value, op: &str) {
    if s.settings.busy {
        return;
    }
    if let Some(err) = network::invalid(&s.settings, &d) {
        s.settings.error = err.to_string();
        return;
    }
    d["relayUrls"] = network::normalized(&d["relayUrls"]);
    request(s, op, d)
}
fn surface(p: &Pal) -> Color {
    if p.dark {
        Color::srgb(0x0d0f14)
    } else {
        p.layer1
    }
}
fn panel_header(p: &Pal, title: &str, count: Option<usize>, pad: f32) -> El {
    let mut header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .px(pad)
        .py(15.)
        .child(label(title, settings_font(14., 650.).lh(20.), p.text));
    if let Some(n) = count {
        header = header.child(label(&n.to_string(), CAPTION, p.muted))
    }
    col()
        .w_full()
        .radius(12.)
        .fill(surface(p))
        .border(1., p.border_muted)
        .child(header)
        .child(rule(p))
}
fn copy_button(m: &State, p: &Pal, k: &'static str, title: &str, v: &str) -> El {
    let value = v.to_owned();
    let copied = m.remote.copied == k;
    icbutton(
        p,
        k,
        if copied {
            m.title("已复制", "Copied")
        } else {
            title
        },
        if copied { &g::CHECK } else { &g::COPY },
        move |s, tx| {
            tx.copy(value.clone());
            s.settings.remote.copied = k.into();
            s.settings.remote.copy_until = s.clock + 1.6;
            tx.wake_at(s.settings.remote.copy_until)
        },
    )
    .size(24., 24.)
}
fn primary(
    p: &Pal,
    key: &str,
    title: &str,
    ic: Option<&'static Icon>,
    off: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let inactive = off && key == "save-network";
    let ink = if inactive { p.muted } else { Color::WHITE };
    let mut b = row()
        .key(format!("pref-{key}"))
        .h(32.)
        .gap(7.)
        .px(12.)
        .center()
        .radius(7.)
        .focusable(true)
        .label(title.to_owned())
        .role("button")
        .fill(if inactive {
            p.hover
        } else {
            Color::srgb(if p.dark { 0x2779df } else { 0x2563eb })
        })
        .hover(p.info);
    if inactive {
        b = b.border(1., p.border_muted)
    }
    if let Some(g) = ic {
        b = b.child(icon(g, 15.).color(ink))
    }
    b = b.child(label(title, NAV, ink));
    if key == "invite" {
        b = b.child(icon(&g::ARROW_RIGHT, 14.).color(ink))
    }
    b.on_press(f)
        .disabled(off)
        .opacity(if off && !inactive { 0.5 } else { 1. })
}
fn toggle(
    p: &Pal,
    k: &str,
    title: &str,
    on: bool,
    big: bool,
    f: impl Fn(&mut Desktop, bool) + 'static,
) -> El {
    let (w, h, d, delta) = if big {
        (42., 24., 16., 21.)
    } else {
        (34., 20., 14., 16.)
    };
    row()
        .key(format!("pref-{k}"))
        .size(w, h)
        .radius(h / 2.)
        .focusable(true)
        .role("switch")
        .label(title.to_owned())
        .center_y()
        .motion(Spring::NONE)
        .border(1., p.border_muted)
        .fill(if on { p.info } else { p.text.alpha(0.1) })
        .child(
            el().key(format!("remote-thumb-{k}"))
                .ml(if on { delta } else { 2. })
                .size(d, d)
                .radius(d / 2.)
                .fill(if p.dark && !on {
                    Color::srgb(0x64748b)
                } else {
                    Color::WHITE
                })
                .motion(Spring::from_stiffness_damping(510., 33., 0.8)),
        )
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            f(s, !on);
            tx.animated()
        })
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let mut page = col().w_full().gap(16.);
    let (hero, feedback) = topology::hero(s, p, w);
    let error = [
        m.error.as_str(),
        m.remote.status_error.as_str(),
        str_at(&m.data, "error"),
        feedback.as_str(),
    ]
    .into_iter()
    .find(|v| !v.is_empty());
    if let Some(err) = error {
        let mut alert = row()
            .role("alert")
            .px(12.)
            .py(9.)
            .radius(8.)
            .border(1., p.border_muted)
            .gap(8.)
            .w_full()
            .center_y()
            .child(flex(muted(err, p).color(p.danger)));
        if m.data["settings"]["enabled"] == true && m.data["settings"]["relayMode"] != "lan" {
            alert = alert.child(
                ghost(
                    p,
                    "retry",
                    m.title("重试连接", "Retry connection"),
                    Some(&g::REFRESH_CW),
                    |s, _| save_settings(s, s.settings.data["settings"].clone(), "toggleRemote"),
                )
                .disabled(m.busy),
            )
        }
        page = page.child(alert)
    }
    page = page.child(hero);
    let stack = w <= 920.;
    let pad = if w <= 565. { 13. } else { 20. };
    let left = if stack { w } else { (w - 16.) / 2.15 };
    let right = if stack { w } else { w - left - 16. };
    let body = if stack { col() } else { row().items_start() };
    page.child(
        body.w_full()
            .gap(16.)
            .child(devices::paired(s, p, left, pad).w(left))
            .child(network::view(m, p, right, pad, w <= 565.).w(right)),
    )
}
