//! PluginMarketPanel + plugin-market.css.
use super::{primitives::*, *};
const ENTER: &[rune::Beat] = &[
    rune::Beat::new(0.)
        .translate(0., 10.)
        .scale(0.985)
        .opacity(0.),
    rune::Beat::new(0.09)
        .translate(0., 3.)
        .scale(0.996)
        .opacity(0.72),
    rune::Beat::new(0.34),
];
const PULSE: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).scale(0.95),
    rune::Beat::new(0.512).opacity(0.55).scale(1.4),
    rune::Beat::new(1.76).opacity(0.).scale(2.),
    rune::Beat::new(2.08).opacity(0.).scale(0.95),
    rune::Beat::new(3.2).opacity(0.).scale(0.95),
];
const SMALLER: TextStyle = settings_font(11., 450.).lh(16.);
#[derive(Default)]
pub(super) struct Market {
    pub(super) registry: Value,
    pending: u64,
    issue: String,
    hot: String,
    spot: Option<rune::Live<[f32; 2]>>,
}
fn fetch(s: &mut Desktop) {
    if s.headless || s.settings.market.pending != 0 {
        return;
    }
    let serial = s.counter + 1;
    s.settings.market.pending = serial;
    s.settings.market.issue.clear();
    s.command(
        Action::SettingsRead(serial, "registry", String::new(), 0),
        "settings",
        json!({"page":"plugins","operation":"registry","sessionId":null,"payload":{}}),
    );
}
pub(super) fn reply(s: &mut Desktop, serial: u64, mut reply: Value) -> bool {
    let m = &mut s.settings;
    if m.page != "plugins" || m.market.pending != serial {
        return false;
    }
    m.market.pending = 0;
    m.market.issue = str_at(&reply, "error").to_string();
    if m.market.issue.is_empty() {
        m.market.registry = reply["data"]["value"].take()
    }
    true
}
pub(super) fn loaded(s: &mut Desktop, op: &str) {
    let m = &mut s.settings;
    if m.tab.is_empty() {
        m.tab = "installed".into()
    }
    if op == "install" {
        m.draft = Value::Null
    }
    if m.market.registry.is_null() && m.market.issue.is_empty() {
        fetch(s)
    }
}
fn newer(remote: &str, current: &str) -> bool {
    if current.is_empty() {
        return false;
    }
    let parts = |version: &str| {
        version
            .split('.')
            .map(|part| {
                let digits = part
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>();
                digits.parse::<u64>().unwrap_or_default()
            })
            .collect::<Vec<_>>()
    };
    let a = parts(remote);
    let b = parts(current);
    (0..a.len().max(b.len()))
        .map(|i| {
            a.get(i)
                .copied()
                .unwrap_or(0)
                .cmp(&b.get(i).copied().unwrap_or(0))
        })
        .find(|v| !v.is_eq())
        .is_some_and(|v| v.is_gt())
}
fn choose_local(s: &mut Desktop, tx: &mut Tx) {
    let serial = s.settings.serial;
    tx.open_folder(
        Default::default(),
        move |s: &mut Desktop, result, _: &mut Tx| {
            let m = &mut s.settings;
            if m.page != "plugins" || m.serial != serial {
                return;
            }
            match result {
                Ok(Some(path)) => {
                    m.error.clear();
                    m.confirm = "local".into();
                    m.draft = json!({"kind":"local","path":path.to_string_lossy()})
                }
                Err(e) => toasts::push(s, toasts::Tone::Error, e.to_string()),
                _ => {}
            }
        },
    )
}
fn refresh_view(s: &mut Desktop, _: &mut Tx) {
    if s.settings.tab == "discover" {
        fetch(s)
    } else {
        request(s, "list", json!({}))
    }
}
fn queue(m: &mut State, id: &str, update: bool) {
    m.confirm = if update { "update" } else { "install" }.to_owned();
    m.error.clear();
    m.draft = json!({"kind":"registry","pluginId":id});
}
pub(super) fn dismiss(s: &mut Desktop, _: &mut Tx) {
    if !s.settings.busy {
        s.settings.confirm.clear();
        s.settings.draft = Value::Null;
        s.settings.error.clear()
    }
}
pub(super) fn blue(
    p: &Pal,
    k: &str,
    title: &str,
    g: Option<&'static Icon>,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut v = row()
        .key(format!("pref-{k}"))
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .px(11.)
        .h(32.)
        .center()
        .gap(7.)
        .radius(8.)
        .fill(Color::srgb(if p.dark { 0x2779df } else { 0x2563eb }))
        .hover(p.info);
    if let Some(ic) = g {
        v = v.child(button_icon(ic, 15., Color::WHITE))
    }
    v.child(label(title, NAV, Color::WHITE)).on_press(f)
}
pub(super) fn overlay(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let update = m.confirm == "update";
    let name = if m.confirm == "local" {
        str_at(&m.draft, "path").to_string()
    } else {
        items(&m.market.registry)
            .iter()
            .find(|v| v["id"] == m.draft["pluginId"])
            .map(|v| format!("{} v{}", str_at(v, "name"), str_at(v, "version")))
            .unwrap_or_else(|| str_at(&m.draft, "pluginId").to_owned())
    };
    let title = if update {
        m.title("更新插件", "Update plugin")
    } else {
        m.title("安装插件", "Install plugin")
    };
    let confirm = if m.busy {
        m.title("加载中…", "Loading…")
    } else if update {
        m.title("确认更新", "Confirm update")
    } else {
        m.title("确认安装", "Confirm install")
    };
    let body=col().w_full().gap(12.).child(row().w_full().gap(9.).padding(10.).center_y().radius(8.).border(1.,p.border_muted)
        .child(icon(&g::FOLDER_OPEN,18.).color(p.muted)).child(flex(muted(&name,p).font(NAV).color(p.text))))
        .child(muted(m.title("插件是可以执行任意代码的本机程序，请只安装来自可信来源的插件。安装后新 Provider 会出现在「Provider 检测」和实例编辑器中。","Plugins are native programs that can execute arbitrary code. Only install plugins from trusted sources. New providers appear in provider detection and the instance editor."),p));
    let footer = row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(space())
        .child(ghost(p, "cancel", m.title("取消", "Cancel"), None, dismiss))
        .child(blue(p, "confirm", confirm, None, |s, _| {
            let source = s.settings.draft.clone();
            request(s, "install", json!({"source":source}))
        }))
        .disabled(m.busy);
    dialog(
        s,
        p,
        size,
        512.,
        "plugin-install",
        title,
        "",
        body,
        footer,
        dismiss,
    )
}
fn description<'a>(m: &State, d: &'a Value) -> &'a str {
    if let Some(t) = d["description"].as_str() {
        return t;
    }
    str_at(&d["description"], m.title("zh-CN", "en-US"))
}
fn find<'a>(rows: &'a Value, id: &str) -> &'a Value {
    items(rows)
        .iter()
        .find(|x| x["id"] == id)
        .unwrap_or(&Value::Null)
}
struct Entry<'a> {
    id: &'a str,
    provider: &'a str,
    name: &'a str,
    vendor: &'a str,
    version: &'a str,
    desc: &'a str,
    official: bool,
    installed: bool,
    update: bool,
    record: &'a Value,
}
fn entry<'a>(m: &'a State, item: &'a Value) -> Entry<'a> {
    let market = m.tab == "discover";
    let id = str_at(item, "id");
    let record = if market {
        find(&m.data["rows"], id)
    } else {
        item
    };
    let catalog = if market {
        item
    } else {
        find(&m.market.registry, id)
    };
    let manifest = &record["manifest"];
    let descriptor = &manifest["descriptor"];
    let meta = if market {
        catalog
    } else if descriptor.is_object() {
        descriptor
    } else {
        record
    };
    let version = manifest["version"]
        .as_str()
        .unwrap_or(str_at(record, "version"));
    Entry {
        id,
        record,
        provider: descriptor["providerId"].as_str().unwrap_or(id),
        name: meta["name"].as_str().unwrap_or(id),
        vendor: str_at(meta, "vendor"),
        version: if market {
            str_at(catalog, "version")
        } else {
            version
        },
        desc: description(m, catalog),
        official: catalog.is_object(),
        installed: record.is_object(),
        update: newer(str_at(catalog, "version"), version),
    }
}
fn status(s: &Desktop, p: &Pal, item: &Entry) -> El {
    let m = &s.settings;
    let loaded = item.record["status"] == "loaded";
    let failed = item.record["status"] == "error";
    let registry = m.tab == "discover" && !failed;
    let c = if failed {
        p.danger
    } else if loaded {
        p.success
    } else {
        p.faint
    };
    let title = if registry {
        m.title("已安装", "Installed")
    } else if failed {
        m.title("加载失败", "Load failed")
    } else if loaded {
        m.title("运行中", "Running")
    } else {
        m.title("已停用", "Disabled")
    };
    let mut dot = if registry {
        icon(&g::CHECK, 13.).color(p.success)
    } else {
        el().size(6., 6.).radius(3.).fill(c)
    };
    if !registry && loaded && !s.reduce_motion {
        dot = dot.child(
            el().key(format!("pulse-{}", item.id))
                .size(8., 8.)
                .absolute(-1., -1.)
                .radius(4.)
                .border(1., p.success)
                .sequence(Sequence::new(PULSE).repeating().fps(24.)),
        )
    }
    row().center_y().gap(6.).child(dot).child(label(
        title,
        settings_font(11.5, 450.),
        if failed { p.danger } else { p.muted },
    ))
}
fn footer(s: &Desktop, p: &Pal, it: &Entry) -> El {
    let m = &s.settings;
    let id = it.id.to_owned();
    let working = m.busy && m.operation == "install" && m.draft["pluginId"] == id;
    let mut row = row()
        .w_full()
        .min_h(37.)
        .pt(10.)
        .gap(4.)
        .center_y()
        .flex_wrap();
    if it.installed {
        row = row.child(status(s, p, it))
    }
    row = row.child(space());
    if it.update {
        let k = id.clone();
        row = row.child(
            ghost(
                p,
                &format!("update-{id}"),
                if working {
                    m.title("更新中", "Updating")
                } else {
                    m.title("更新", "Update")
                },
                Some(if working {
                    &g::LOADER_CIRCLE
                } else {
                    &g::ARROW_UP
                }),
                move |s, _| queue(&mut s.settings, &k, true),
            )
            .h(26.)
            .px(8.)
            .radius(6.)
            .border(1., p.info.alpha(0.28))
            .fill(p.info.alpha(0.12))
            .hover(p.info.alpha(0.18)),
        )
    }
    if m.tab == "installed" {
        row = row.child(
            ghost(
                p,
                &format!("remove-{id}"),
                m.title("卸载", "Uninstall"),
                Some(&g::TRASH_2),
                move |s, _| request(s, "delete", json!({"pluginId":id})),
            )
            .h(26.)
            .px(8.)
            .hover(p.danger.alpha(0.12)),
        )
    } else if !it.installed {
        row = row.child(
            blue(
                p,
                &format!("install-{id}"),
                if working {
                    m.title("安装中", "Installing")
                } else {
                    m.title("安装", "Install")
                },
                Some(if working {
                    &g::LOADER_CIRCLE
                } else {
                    &g::DOWNLOAD
                }),
                move |s, _| queue(&mut s.settings, &id, false),
            )
            .h(26.)
            .px(8.)
            .radius(6.),
        )
    } else if !it.update {
        row = row.child(
            ghost(
                p,
                &format!("manage-{id}"),
                m.title("管理", "Manage"),
                None,
                |s, _| s.settings.tab = "installed".into(),
            )
            .h(26.)
            .px(8.),
        )
    }
    row.disabled(m.busy)
}

fn tile(s: &Desktop, p: &Pal, it: &Entry, w: f32, i: usize) -> El {
    let m = &s.settings;
    let id = it.id.to_owned();
    let hot = !s.reduce_motion && m.market.hot == id;
    let mut mark = avatar(s, p, it.provider, 38., 20.).radius(10.);
    if hot {
        mark = mark.scale(1.06)
    }
    let mut vendor = it.vendor.to_owned();
    if !it.version.is_empty() {
        if !vendor.is_empty() {
            vendor.push_str(" · ")
        }
        vendor.push('v');
        vendor.push_str(it.version)
    }
    let mut head = row()
        .w_full()
        .items_start()
        .gap(10.)
        .child(mark)
        .child(flex(
            col()
                .w_full()
                .gap(3.)
                .child(
                    label(it.name, settings_font(14.5, 650.).lh(20.3), p.text)
                        .help(it.name.to_owned()),
                )
                .child(label(&vendor, SMALLER, p.muted).help(vendor)),
        ));
    if m.tab == "installed" {
        let key = id.clone();
        head = head.child(
            switch(
                p,
                &format!("toggle-{id}"),
                it.name,
                it.record["enabled"] == true,
                move |s, on| request(s, "toggle", json!({"pluginId":key,"enabled":on})),
            )
            .mt(2.)
            .disabled(m.busy),
        )
    }
    let summary = it.desc.trim();
    let description = if !summary.is_empty() {
        summary
    } else if it.official {
        m.title("官方扩展插件", "Official extension")
    } else {
        m.title("暂无说明", "No description")
    };
    let mut b = col()
        .key(format!("plugin-{}-{id}", m.tab))
        .w(w)
        .min_w(0.)
        .padding(15.)
        .radius(12.)
        .clip_soft(0.)
        .border(1., p.border_muted)
        .fill(if p.dark {
            Color::srgb(0x0d0f14)
        } else {
            p.layer1
        })
        .child(head)
        .child(
            muted(description, p)
                .font(settings_font(12.5, 400.).lh(19.))
                .h(38.)
                .mt(12.)
                .mb(14.)
                .clip_soft(0.)
                .help(summary.to_owned())
                .opacity(if summary.is_empty() { 0.45 } else { 1. }),
        );
    if m.tab == "installed"
        && let Some(err) = it.record["error"].as_str().filter(|v| !v.is_empty())
    {
        b = b.child(muted(err, p).color(p.danger).mb(12.))
    }
    b = b.child(space()).child(rule(p)).child(footer(s, p, it));
    if !s.reduce_motion {
        b = b
            .offset(0., if hot { -2. } else { 0. })
            .offset_motion(ease(0.22))
            .sequence(Sequence::new(ENTER).delay(i as f64 * 0.032).release())
            .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
                let m = &mut s.settings.market;
                if inside {
                    m.hot = id.clone();
                    m.spot
                        .get_or_insert_with(|| rune::Live::new([-999., -999.]));
                } else if m.hot == id {
                    m.hot.clear()
                }
            });
        if hot && let Some(spot) = &m.market.spot {
            b = b
                .child(
                    el().size(560., 560.)
                        .absolute(0., 0.)
                        .live_offset(spot)
                        .radial_gradient(
                            [0.5, 0.5],
                            [280., 280.],
                            [(0., p.info.alpha(0.09)), (0.65, p.info.alpha(0.))],
                        )
                        .inert(),
                )
                .on_pointer_move_local(|s: &mut Desktop, event, tx| {
                    if let Some(spot) = &s.settings.market.spot {
                        spot.set([event.x - 280., event.y - 280.]);
                        tx.live_only()
                    }
                })
        }
    }
    b
}
fn header(s: &Desktop, p: &Pal, w: f32, loading: bool) -> El {
    let m = &s.settings;
    let installed = items(&m.data["rows"]);
    let enabled = installed.iter().filter(|v| v["enabled"] == true).count();
    let n = installed.len();
    let count = if m.english() {
        format!("{enabled} / {n} enabled")
    } else {
        format!("已启用 {enabled} / {n}")
    };
    let top = row()
        .w_full()
        .center_y()
        .gap(10.)
        .flex_wrap()
        .child(label(
            m.title("插件", "Plugins"),
            settings_font(20., 650.).lh(28.),
            p.text,
        ))
        .child(label(&count, SMALL, p.muted))
        .child(space())
        .child(
            blue(
                p,
                "install-local",
                m.title("从本地目录安装", "Install from local folder"),
                Some(&g::FOLDER_OPEN),
                choose_local,
            )
            .disabled(m.busy),
        );
    let mut tabs = row()
        .role("tablist")
        .label(m.title("插件视图", "Plugin views"))
        .center_y()
        .gap(15.);
    for (id, name, n) in [
        ("installed", m.title("已安装", "Installed"), n),
        (
            "discover",
            m.title("发现插件", "Discover"),
            items(&m.market.registry).len(),
        ),
    ] {
        tabs = tabs.child(
            underline(
                p,
                "plugin",
                id,
                name,
                Some(n),
                m.tab == id,
                p.info,
                move |s, _| {
                    s.settings.tab = id.into();
                    s.settings.market.hot.clear()
                },
            )
            .h(35.)
            .pb(4.),
        )
    }
    let small = w <= 550.;
    let focused = m.fields.get("search").is_some_and(|v| v.focused);
    let mut search = field(m, p, "search", m.title("搜索插件", "Search plugins"))
        .h(32.)
        .ml(if small || focused { 0. } else { 24. })
        .w(if small {
            (w - 38.).max(80.)
        } else if focused {
            264.
        } else {
            240.
        });
    if !s.reduce_motion {
        search = search.frame_motion(ease(0.26))
    }
    if !m.value("search").is_empty() {
        search = search.child(
            icbutton(
                p,
                "clear-query",
                m.title("清除搜索", "Clear search"),
                &g::X,
                |s, _| s.settings.put("search", ""),
            )
            .size(22., 22.),
        )
    }
    let actions = row().gap(6.).center_y().pb(5.).child(search).child(
        icbutton(
            p,
            "refresh",
            m.title("刷新", "Refresh"),
            &g::REFRESH_CW,
            refresh_view,
        )
        .size(32., 32.)
        .disabled(loading),
    );
    let toolbar = if small {
        col().w_full().gap(10.).child(tabs).child(actions)
    } else {
        row()
            .w_full()
            .center_y()
            .child(tabs)
            .child(space())
            .child(actions)
    };
    col()
        .w_full()
        .gap(14.)
        .child(top)
        .child(col().w_full().child(toolbar).child(rule(p)))
}
pub(super) fn view(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.settings;
    let discover = m.tab == "discover";
    let loading = if discover {
        m.market.pending != 0
    } else {
        m.busy && m.confirm.is_empty()
    };
    let records = if discover {
        items(&m.market.registry)
    } else {
        items(&m.data["rows"])
    };
    let cols = if w <= 550. {
        1
    } else if w <= 890. {
        2
    } else {
        3
    };
    let width = (w - 14. * (cols - 1) as f32) / cols as f32;
    let query = m.value("search").trim().to_lowercase();
    let rows = records
        .iter()
        .map(|v| entry(m, v))
        .filter(|v| {
            query.is_empty()
                || [v.id, v.name, v.vendor, v.desc]
                    .iter()
                    .any(|k| k.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>();
    let mut content = col().w_full().gap(14.).child(header(s, p, w, loading));
    if discover && !m.market.issue.is_empty() {
        content = content.child(
            row()
                .w_full()
                .center_y()
                .gap(10.)
                .padding(12.)
                .radius(8.)
                .border(1., p.danger.alpha(0.22))
                .fill(p.danger.alpha(0.05))
                .child(flex(muted(&m.market.issue, p).color(p.danger)))
                .child(btn(
                    p,
                    "retry-registry",
                    m.title("重试", "Retry"),
                    None,
                    false,
                    refresh_view,
                )),
        )
    }
    if rows.is_empty() && loading {
        let mut placeholders = row().w_full().gap(14.);
        for _ in 0..cols {
            placeholders = placeholders.child(
                card(p)
                    .w(width)
                    .h(174.)
                    .padding(15.)
                    .gap(12.)
                    .child(
                        row()
                            .gap(10.)
                            .center_y()
                            .child(el().size(38., 38.).radius(10.).fill(p.hover))
                            .child(el().size(92., 16.).radius(5.).fill(p.hover)),
                    )
                    .child(el().w_full().h(16.).radius(5.).fill(p.hover))
                    .child(el().w(width * 0.52).h(16.).radius(5.).fill(p.hover)),
            )
        }
        return content.child(placeholders);
    }
    if rows.is_empty() && (!discover || m.market.issue.is_empty()) {
        let searching = !query.is_empty();
        let title = if searching {
            m.title("没有找到匹配的插件", "No matching plugins")
        } else if discover {
            m.title("市场暂时没有可用插件", "No plugins available yet")
        } else {
            m.title(
                "还没有安装任何 Provider 插件",
                "No provider plugins installed yet",
            )
        };
        let mut empty = col()
            .w_full()
            .center()
            .min_h(230.)
            .gap(14.)
            .child(
                icon(
                    if searching {
                        &g::SEARCH
                    } else if discover {
                        &g::STORE
                    } else {
                        &g::PACKAGE
                    },
                    24.,
                )
                .color(p.faint),
            )
            .child(label(title, HEADING, p.text));
        if searching {
            empty = empty.child(btn(
                p,
                "clear",
                m.title("清除搜索", "Clear search"),
                None,
                false,
                |s, _| s.settings.put("search", ""),
            ))
        } else if !discover {
            empty = empty.child(blue(
                p,
                "discover",
                m.title("发现插件", "Discover plugins"),
                Some(&g::STORE),
                |s, _| s.settings.tab = "discover".into(),
            ))
        }
        return content.child(empty);
    }
    let mut grid = col()
        .w_full()
        .gap(14.)
        .key(format!("plugin-grid-{}-{query}", m.tab));
    for (i, chunk) in rows.chunks(cols).enumerate() {
        let mut line = row().w_full().gap(14.).items_stretch();
        for (j, v) in chunk.iter().enumerate() {
            line = line.child(tile(s, p, v, width, i * cols + j))
        }
        grid = grid.child(line)
    }
    content.child(grid)
}
#[test]
fn settings_market_versions() {
    assert!(newer("1.10.2", "1.9.99"));
    assert!(!newer("0.3.0", "0.3"));
    assert!(!newer("1.0.0", ""));
}
