//! Rune owns the tab strip. The OpenCode Chromium host is only allocated
//! on explicit navigation and shuts its engine down with the last tab.
use super::dock::control as button;
use super::*;
mod chrome;
mod spaces;
mod start;
use browser_pane::{BrowserHost, EngineStatus};
pub(crate) use chrome::handle_key;
use start::{CAPTION, Colors, TEXT};
static CAMERA: Icon = Icon {
    name: "camera",
    view: 24.,
    body: r#"<path d="M4 6h3l2-3h6l2 3h3a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2Z" stroke="currentColor" fill="none" stroke-width="1.7" stroke-linejoin="round"/><circle cx="12" cy="13" r="4" stroke-width="1.7" stroke="currentColor" fill="none"/>"#,
};
static REGION: Icon = Icon {
    name: "region",
    view: 24.,
    body: r#"<path d="M8 3H4a1 1 0 0 0-1 1v4m13-5h4a1 1 0 0 1 1 1v4M3 16v4a1 1 0 0 0 1 1h4m8 0h4a1 1 0 0 0 1-1v-4M7 12h10m-5-5v10" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" fill="none"/>"#,
};

#[derive(Clone, Copy, PartialEq)]
enum Feedback {
    Copy,
    Capture,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    Blank(u64),
    Page(u64),
}
impl Tab {
    fn key(self) -> String {
        match self {
            Self::Blank(n) => format!("web-blank-{n}"),
            Self::Page(n) => format!("web-tab-{n}"),
        }
    }
}
#[derive(Clone)]
struct Suggestion {
    name: String,
    url: String,
    kind: &'static str,
    target: Option<Tab>,
}
struct TabStrip {
    order: Vec<Tab>,
    active: Tab,
    ordinal: u64,
    shown_blank: Option<Tab>,
    drafts: std::collections::HashMap<Tab, TextEdit>,
    hover: Option<Tab>,
    menu: bool,
    expanded: bool,
    choice: Option<usize>,
    edited: bool,
    visited: std::collections::HashMap<u64, (String, String)>,
}
impl Default for TabStrip {
    fn default() -> Self {
        Self {
            order: vec![Tab::Blank(1)],
            active: Tab::Blank(1),
            ordinal: 1,
            shown_blank: None,
            drafts: Default::default(),
            hover: None,
            menu: false,
            expanded: false,
            choice: None,
            edited: false,
            visited: Default::default(),
        }
    }
}

// One engine and cookie store. Each browser window owns its own strip and editor state.
// Space ids outlive mounting and unmounting either native window.
type SpaceId = u64;
#[derive(Default)]
struct Space {
    session: Option<String>,
    name: String,
    address: TextEdit,
    last_url: String,
    start: start::Start,
    strip: TabStrip,
    feedback: Option<(Feedback, f64)>,
    diagnostics: bool,
    devices: bool,
    query: Option<TextEdit>,
    region: Option<[f32; 4]>,
    pick: Option<(u64, String)>,
    snap: Option<(u64, String)>,
    notice: String,
}
#[derive(Default)]
pub(crate) struct Browser {
    host: Option<Box<BrowserHost>>,
    icons: HashMap<u64, (String, rune::Image)>,
    images: Option<rune::ImageCache>,
    wake: Option<Waker>,
    messages: std::collections::VecDeque<(u64, String)>,
    errors: HashSet<u64>,
    spaces: std::collections::BTreeMap<SpaceId, Space>,
    serial: SpaceId,
    dock: Option<SpaceId>,
    // Late text/focus callbacks for an unmounted field cannot edit a different window.
    retired: Space,
    overview: spaces::Overview,
}
impl Space {
    fn current(&self) -> Option<u64> {
        match self.strip.active {
            Tab::Page(id) => Some(id),
            _ => None,
        }
    }
    fn has(&self, id: u64) -> bool {
        self.strip.order.contains(&Tab::Page(id))
    }
    fn reset_tools(&mut self, host: Option<&mut BrowserHost>) {
        if let Some(id) = self.current()
            && let Some(h) = host
            && h.tab(id).is_some()
        {
            if self.query.is_some() {
                h.stop_find(id, true)
            }
            if h.tab(id).is_some_and(|t| t.inspecting) {
                h.toggle_inspect(id)
            }
        }
        self.feedback = None;
        self.diagnostics = false;
        self.devices = false;
        self.query = None;
        self.region = None;
        self.pick = None;
        self.notice.clear();
        self.strip.menu = false;
        self.strip.expanded = false;
        self.strip.edited = false;
        self.strip.choice = None;
    }
    fn select(&mut self, tab: Tab, mut engine: Option<&mut BrowserHost>) {
        if !self.strip.order.contains(&tab) {
            return;
        }
        self.reset_tools(engine.as_deref_mut());
        if self.current().is_none() && self.strip.order.contains(&self.strip.active) {
            self.strip
                .drafts
                .insert(self.strip.active, std::mem::take(&mut self.start.query));
        }
        self.strip.active = tab;
        self.start.query = self.strip.drafts.remove(&tab).unwrap_or_default();
        self.last_url = match (tab, engine) {
            (Tab::Page(id), Some(h)) => {
                h.focus_tab(id);
                h.tab(id).map(|t| t.url.clone()).unwrap_or_default()
            }
            _ => String::new(),
        };
        self.address = TextEdit::new(self.last_url.clone());
    }
    fn new_tab(&mut self, host: Option<&mut BrowserHost>) {
        self.strip.ordinal += 1;
        let key = Tab::Blank(self.strip.ordinal);
        self.strip.order.push(key);
        self.select(key, host);
    }
    fn remove_tab(&mut self, tab: Tab, home: bool, mut host: Option<&mut BrowserHost>) {
        let Some(i) = self.strip.order.iter().position(|t| *t == tab) else {
            return;
        };
        let active = tab == self.strip.active;
        if active {
            self.reset_tools(host.as_deref_mut());
        }
        if let Tab::Page(id) = tab {
            if let Some(h) = host.as_deref_mut()
                && h.tab(id).is_some()
            {
                h.close_tab(id);
            }
            self.strip.visited.remove(&id);
        }
        self.strip.drafts.remove(&tab);
        self.strip.order.remove(i);
        if home || self.strip.order.is_empty() {
            self.strip.ordinal += 1;
            self.strip.order.insert(i, Tab::Blank(self.strip.ordinal));
        }
        if active {
            self.select(self.strip.order[i.min(self.strip.order.len() - 1)], host)
        }
    }
}
impl Browser {
    fn get(&self, sid: SpaceId) -> &Space {
        self.spaces.get(&sid).unwrap_or(&self.retired)
    }
    fn get_mut(&mut self, sid: SpaceId) -> &mut Space {
        self.spaces.get_mut(&sid).unwrap_or(&mut self.retired)
    }
    fn create(&mut self, session: Option<String>) -> SpaceId {
        self.serial += 1;
        self.spaces.insert(
            self.serial,
            Space {
                session,
                ..Default::default()
            },
        );
        self.serial
    }
    pub(crate) fn bind(&mut self, session: &str) -> SpaceId {
        let current = self
            .spaces
            .iter()
            .find_map(|(&id, w)| (w.session.as_deref() == Some(session)).then_some(id));
        let id = current.unwrap_or_else(|| self.create(Some(session.to_owned())));
        self.dock = Some(id);
        id
    }
    fn owner(&self, tab: Tab) -> Option<SpaceId> {
        self.spaces
            .iter()
            .find_map(|(&k, w)| w.strip.order.contains(&tab).then_some(k))
    }
    fn select(&mut self, sid: SpaceId, tab: Tab) {
        if let Some(w) = self.spaces.get_mut(&sid) {
            w.select(tab, self.host.as_deref_mut());
        }
    }
    fn start_blank(&mut self, sid: SpaceId) {
        if let Some(w) = self.spaces.get_mut(&sid) {
            w.new_tab(self.host.as_deref_mut());
        }
    }
    fn close(&mut self, sid: SpaceId, tab: Tab) {
        if let Some(w) = self.spaces.get_mut(&sid) {
            w.remove_tab(tab, false, self.host.as_deref_mut());
        }
        self.prune();
    }
    fn home(&mut self, sid: SpaceId) {
        if let Some(w) = self.spaces.get_mut(&sid)
            && w.current().is_some()
        {
            w.remove_tab(w.strip.active, true, self.host.as_deref_mut());
        }
        self.prune();
    }
    fn prune(&mut self) {
        let live = |id: &u64| self.host.as_ref().is_some_and(|h| h.tab(*id).is_some());
        self.icons.retain(|id, _| live(id));
        self.messages.retain(|(id, _)| live(id));
        self.errors.retain(live);
    }
    fn engine(&mut self) -> &mut BrowserHost {
        let wake = self.wake.clone();
        self.host.get_or_insert_with(|| {
            let mut h = Box::new(BrowserHost::new());
            h.set_keep_engine(false);
            if let Some(wake) = wake {
                h.set_waker(wake)
            }
            h
        })
    }
    fn visit(&mut self, sid: SpaceId, url: &str) {
        let Some(w) = self.spaces.get_mut(&sid) else {
            return;
        };
        w.reset_tools(self.host.as_deref_mut());
        if let Some(id) = w.current() {
            self.engine().navigate(id, url)
        } else {
            let id = self.engine().open_tab(url);
            self.engine().focus_tab(id);
            let w = self.get_mut(sid);
            let Some(index) = w.strip.order.iter().position(|key| *key == w.strip.active) else {
                return;
            };
            w.strip.active = Tab::Page(id);
            w.strip.order[index] = w.strip.active;
            w.start.query = TextEdit::default();
        }
        let w = self.get_mut(sid);
        w.address = TextEdit::new(url);
        w.last_url = url.to_owned();
    }

    pub fn setup(&mut self, root: &std::path::Path, wake: Waker) {
        browser_pane::installer::set_home(rune::dirs::AppDirs::rooted(
            root.join("browser"),
            "nautilo",
        ));
        self.wake = Some(wake);
    }
    pub fn close_window(&mut self) {
        if let Some(h) = self.overview.handle.take() {
            h.close();
        }
    }
    pub fn reload(&mut self) {
        if let Some(id) = self.dock {
            self.reload_in(id)
        }
    }
}

pub(crate) fn open_url_in_new_tab(s: &mut Desktop, tx: &mut Tx, url: &str) {
    let sid = s.browser.bind(&s.session);
    if s.browser.get(sid).current().is_some() {
        s.browser.start_blank(sid);
    }
    s.browser.visit(sid, url);
    dock::open(s, "panel/browser");
    tx.focus_when_shown("web-page", false);
    tx.animated();
}

pub(crate) fn open_url_in_new_window(s: &mut Desktop, tx: &mut Tx, url: &str) {
    let sid = s.browser.create(None);
    s.browser.visit(sid, url);
    spaces::open(s, tx, Some(sid));
    tx.animated();
}

impl Browser {
    fn reload_in(&mut self, sid: SpaceId) {
        if let (Some(id), Some(h)) = (self.get(sid).current(), &mut self.host) {
            if matches!(
                h.status(),
                EngineStatus::Failed(_) | EngineStatus::NotInstalled
            ) {
                h.start_install()
            } else {
                h.reload(id)
            }
        }
    }
    fn title(&self, key: Tab) -> String {
        if let Tab::Page(id) = key
            && let Some(t) = self.host.as_ref().and_then(|h| h.tab(id))
        {
            if !t.title.is_empty() {
                return t.title.clone();
            }
            if !t.url.is_empty() && t.url != "about:blank" {
                return t.url.clone();
            }
        }
        "新标签页".into()
    }

    pub fn poll(&mut self, dock_visible: bool) -> bool {
        let mut changed = false;
        let mut visible = Vec::with_capacity(2);
        for (&sid, w) in &mut self.spaces {
            let showing =
                self.overview.displayed == Some(sid) || (dock_visible && self.dock == Some(sid));
            if showing && let Some(id) = w.current() {
                visible.push(id)
            }
            let blank = (showing && w.current().is_none()).then_some(w.strip.active);
            if w.strip.shown_blank != blank {
                w.strip.shown_blank = blank;
                if blank.is_some() {
                    w.start.scan(self.wake.clone());
                }
            }
            changed |= w.start.poll() && showing;
        }
        let Some(h) = &mut self.host else {
            return changed;
        };
        if h.tabs().is_empty() {
            return changed;
        }
        if h.visible_tabs() != visible {
            h.set_visible_tabs(&visible);
        }
        changed |= h.poll();
        for (id, _) in h.drain_closed_tabs() {
            for w in self.spaces.values_mut().filter(|w| w.has(id)) {
                w.remove_tab(Tab::Page(id), false, None);
            }
            changed = true;
        }
        let popups = h.drain_popup_opens().collect::<Vec<_>>();
        for popup in popups {
            let Some(w) = self
                .spaces
                .values_mut()
                .find(|w| w.has(popup.opener_tab_id))
            else {
                continue;
            };
            if !url::Url::parse(&popup.url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
                continue;
            }
            let key = Tab::Page(h.open_tab(&popup.url));
            w.strip.order.push(key);
            if popup.background {
                if let Some(id) = w.current() {
                    h.focus_tab(id);
                }
            } else {
                w.select(key, Some(h))
            }
            changed = true;
        }
        if !changed {
            return false;
        }
        for t in h.tabs() {
            let Some(w) = self.spaces.values_mut().find(|w| w.has(t.id)) else {
                continue;
            };
            if w.current() == Some(t.id) && !t.url.is_empty() && w.last_url != t.url {
                w.last_url = t.url.clone();
                if !w.address.focused {
                    w.address = TextEdit::new(w.last_url.clone());
                }
            }
            match (&self.wake, t.favicon.as_deref()) {
                (_, None) => {
                    self.icons.remove(&t.id);
                }
                (Some(wake), Some(data))
                    if self.icons.get(&t.id).is_none_or(|(src, _)| src != data) =>
                {
                    self.icons.remove(&t.id);
                    // The engine supplies a bounded PNG. Never load a site's icon URL ourselves.
                    if data.len() <= 256 * 1024
                        && let Some(encoded) = data.strip_prefix("data:image/png;base64,")
                        && let Ok(bytes) = STANDARD.decode(encoded)
                        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    {
                        let cache = self
                            .images
                            .get_or_insert_with(|| rune::ImageCache::new(wake.clone()));
                        self.icons
                            .insert(t.id, (data.to_owned(), cache.load_scaled(bytes, 14., 2.)));
                    }
                }
                _ => {}
            }
            if t.loading || t.url.is_empty() || t.url == "about:blank" {
                continue;
            }
            let old = w.strip.visited.get(&t.id);
            if old.is_none_or(|v| v.0 != t.url) {
                w.start.remember(&t.url, &t.title)
            } else if old.is_some_and(|v| v.1 != t.title)
                && !t.title.is_empty()
                && let Some(row) = w.start.history.iter_mut().find(|(url, _)| *url == t.url)
            {
                row.1 = t.title.clone()
            } else {
                continue;
            }
            w.strip
                .visited
                .insert(t.id, (t.url.clone(), t.title.clone()));
        }
        self.prune();
        true
    }

    fn suggestions(&self, sid: SpaceId) -> Vec<Suggestion> {
        let w = self.get(sid);
        if !w.strip.expanded {
            return vec![];
        }
        let q = if w.strip.edited {
            w.address.text.to_lowercase()
        } else {
            String::new()
        };
        let matches = |text: &str| {
            let v = text.to_lowercase();
            q.split_whitespace().all(|word| v.contains(word))
        };
        let mut rows = vec![];
        for port in &w.start.ports {
            let name = format!("localhost:{port}");
            if matches(&name) {
                rows.push(Suggestion {
                    url: format!("http://{name}"),
                    name,
                    kind: "本机",
                    target: None,
                })
            }
        }
        if let Some(h) = &self.host {
            for tab in h.tabs().iter().filter(|v| Some(v.id) != w.current()) {
                let key = Tab::Page(tab.id);
                let name = self.title(key);
                if matches(&format!("{name} {}", tab.url)) {
                    rows.push(Suggestion {
                        name,
                        url: tab.url.clone(),
                        kind: "切换标签",
                        target: Some(key),
                    })
                }
            }
        }
        for (url, title) in &w.start.history {
            if matches(&format!("{title} {url}")) {
                rows.push(Suggestion {
                    name: title.clone(),
                    url: url.clone(),
                    kind: "历史",
                    target: None,
                })
            }
            if rows.len() >= 8 {
                break;
            }
        }
        rows.truncate(8);
        rows
    }
}
fn navigate(s: &mut Desktop, sid: SpaceId, tx: &mut Tx, raw: &str) {
    if raw.trim().is_empty() {
        return;
    }
    if let Some(url) = start::address_url(raw) {
        s.browser.visit(sid, &url);
        tx.focus_when_shown("web-page", false)
    } else {
        s.browser.get_mut(sid).notice = "请输入有效的网页地址。".into()
    }
}
fn choose(s: &mut Desktop, sid: SpaceId, tx: &mut Tx, row: &Suggestion) {
    if let Some(key) = row.target {
        let Some(target) = s.browser.owner(key) else {
            return;
        };
        s.browser.select(target, key);
        if target != sid {
            spaces::open(s, tx, Some(target));
            return;
        }
        tx.scroll_into_view(key.key());
        tx.focus_when_shown("web-page", false)
    } else {
        navigate(s, sid, tx, &row.url)
    }
}
fn go(s: &mut Desktop, sid: SpaceId, tx: &mut Tx) {
    if let Some(i) = s.browser.get(sid).strip.choice
        && let Some(entry) = s.browser.suggestions(sid).get(i)
    {
        choose(s, sid, tx, entry);
        return;
    }
    let value = s.browser.get(sid).address.text.clone();
    navigate(s, sid, tx, &value)
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(host) = &mut self.host
            && !host.tabs().is_empty()
        {
            host.shutdown_sidecar();
        }
    }
}
// Rune calls the surface accessor once more on unmount. Keep the empty
// controller available for that callback, with no CEF process or page frames.
fn host(s: &mut Desktop) -> &mut BrowserHost {
    s.browser.engine()
}
fn icon_button(
    c: Colors,
    key: &str,
    title: &str,
    glyph: &'static Icon,
    active: bool,
    enabled: bool,
    act: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut btn = row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .help(title.to_owned())
        .size(26., 26.)
        .center()
        .radius(6.)
        .border(1., if active { c.focus } else { Color::TRANSPARENT })
        .fill(if active { c.soft } else { Color::TRANSPARENT })
        .child(icon(glyph, 14.).color(if active { c.accent } else { c.secondary }));
    if enabled {
        btn = btn
            .hover(c.hover)
            .hover_motion(ease(0.16), ease(0.16))
            .focusable(true)
            .on_press(act)
    } else {
        btn = btn.opacity(0.36)
    }
    btn
}
pub(super) fn view(s: &Desktop, p: &Pal, scale: f32, width: f32) -> El {
    let Some(sid) = s.browser.dock else {
        return col().grow(1.);
    };
    page(s, p, scale, width, sid, None)
}
fn page(
    s: &Desktop,
    p: &Pal,
    scale: f32,
    width: f32,
    sid: SpaceId,
    insets: Option<rune::ChromeInsets>,
) -> El {
    let detached = insets.is_some();
    let b = s.browser.get(sid);
    let c = Colors::new(p);
    let mut pane = col()
        .key("web-pane")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .clip_soft(0.)
        .fill(c.canvas)
        .child(chrome::header(s, c, sid, insets))
        .child(chrome::navigation(s, p, c, width, sid));
    let height = rune::memo::layout("web-pane")
        .map(|v| v[3] - 72.)
        .unwrap_or(600.);
    if !b.notice.is_empty() {
        pane = pane.child(
            workspace::bar()
                .child(label(&b.notice, SMALL, c.secondary).min_w(0.).shrink())
                .child(space())
                .child(icon_button(
                    c,
                    "web-hide-tip",
                    "关闭提示",
                    &g::X,
                    false,
                    true,
                    move |s, _| s.browser.get_mut(sid).notice.clear(),
                )),
        )
    }
    let (Some(h), Some(id)) = (&s.browser.host, b.current()) else {
        return chrome::overlays(
            pane.child(start::page(s, p, c, width, height, sid)),
            s,
            p,
            c,
            width,
            sid,
            detached,
        );
    };
    let tab = h.tab(id);
    let device = tab.and_then(|t| t.device.as_ref());
    let picking = tab.is_some_and(|t| t.inspecting);
    if picking || b.region.is_some() {
        pane = pane.child(
            row()
                .w_full()
                .h(32.)
                .px(10.)
                .gap(6.)
                .center_y()
                .fill(c.soft)
                .child(icon(if picking { &g::TARGET } else { &REGION }, 14.).color(c.accent))
                .child(label(
                    if picking {
                        "正在拾取网页元素"
                    } else {
                        "正在框选截屏区域"
                    },
                    SMALL,
                    c.text,
                ))
                .child(
                    label(
                        if picking {
                            "· 点击选中网页元素"
                        } else {
                            "· 在页面拖拽框选，松开即加入对话"
                        },
                        META,
                        c.secondary,
                    )
                    .min_w(0.)
                    .shrink(),
                )
                .child(space())
                .child(workspace::button(p, "取消 (Esc)", false, move |s, _| {
                    s.browser.get_mut(sid).region = None;
                    s.browser.get_mut(sid).pick = None;
                    if picking {
                        host(s).toggle_inspect(id)
                    }
                })),
        )
    }
    let notice = |title: &str, hint: &str| {
        col()
            .grow(1.)
            .w_full()
            .center()
            .gap(8.)
            .child(icon(&g::GLOBE, 22.).color(p.faint))
            .child(label(title, TITLE, p.text))
            .child(label(hint, SMALL, p.faint))
    };
    if let Some(q) = &b.query {
        pane = pane.child(
            workspace::bar()
                .child(
                    opencode_ui::style::field(q, SMALL)
                        .key("page-find")
                        .single_line()
                        .spellcheck(false)
                        .color(p.text)
                        .selection_style(p.field_selection)
                        .placeholder("在网页中查找", p.faint)
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .on_edit(move |s: &mut Desktop| {
                            s.browser
                                .get_mut(sid)
                                .query
                                .get_or_insert_with(|| TextEdit::new(""))
                        })
                        .on_input_change(move |s: &mut Desktop, _: &mut Tx| {
                            find(s, sid, id, true, false)
                        })
                        .on_submit(move |s: &mut Desktop, _: &mut Tx| find(s, sid, id, true, true)),
                )
                .child(button(
                    p,
                    "web-prev",
                    "上一个",
                    &g::CHEVRON_UP,
                    false,
                    move |s, _| find(s, sid, id, false, true),
                ))
                .child(button(
                    p,
                    "web-next",
                    "下一个",
                    &g::CHEVRON_DOWN,
                    false,
                    move |s, _| find(s, sid, id, true, true),
                ))
                .child(button(
                    p,
                    "web-end-find",
                    "关闭查找",
                    &g::X,
                    false,
                    move |s, _| {
                        host(s).stop_find(id, true);
                        s.browser.get_mut(sid).query = None
                    },
                )),
        );
    }
    if b.devices {
        use browser_pane::device::{Device, Profile};
        let mut devices = workspace::bar().child(workspace::button(
            p,
            "自适应",
            device.is_none(),
            move |s, _| host(s).set_device(id, None),
        ));
        for (w, h, title, profile) in [
            (390, 844, "手机", Profile::Phone),
            (768, 1024, "平板", Profile::Tablet),
            (1440, 900, "桌面", Profile::Desktop),
        ] {
            devices = devices.child(workspace::button(
                p,
                title,
                device.is_some_and(|v| v.profile == profile),
                move |s, _| {
                    host(s).set_device(
                        id,
                        Some(Device {
                            width: w,
                            height: h,
                            preset: None,
                            profile,
                            scale: None,
                        }),
                    )
                },
            ))
        }
        if let Some(d) = device {
            let mut flipped = d.clone();
            std::mem::swap(&mut flipped.width, &mut flipped.height);
            devices = devices.child(
                workspace::button(
                    p,
                    &format!("{} × {} ↻", d.width, d.height),
                    false,
                    move |s, _| host(s).set_device(id, Some(flipped.clone())),
                )
                .help("横竖屏翻转"),
            );
        }
        pane = pane.child(devices);
    }
    let body = match h.status() {
        EngineStatus::Ready => h.surface_el::<Desktop>(
            "web-page",
            if detached { 2 } else { 1 },
            id,
            scale,
            1.,
            host,
            |_, _| {},
        ),
        EngineStatus::Downloading {
            downloaded_bytes,
            total_bytes,
        } => notice(
            "正在下载浏览器引擎",
            &format!(
                "{} / {} MB",
                downloaded_bytes / 1_000_000,
                total_bytes.unwrap_or(browser_pane::ENGINE_DOWNLOAD_MB * 1_000_000) / 1_000_000
            ),
        ),
        EngineStatus::Verifying => notice("正在校验浏览器引擎", "校验通过后自动打开网页"),
        EngineStatus::Failed(e) => notice("浏览器引擎未能启动", &format!("{:?}", e.fault)).child(
            button(
                p,
                "retry-engine",
                "重试",
                &g::REFRESH_CW,
                true,
                move |s, _| s.browser.reload_in(sid),
            )
            .w(100.),
        ),
        EngineStatus::Unsupported => notice("当前平台暂不支持内嵌浏览器", ""),
        _ => notice("正在准备浏览器", ""),
    };
    let mut viewport = col()
        .w_full()
        .min_h(0.)
        .grow(1.)
        .shrink()
        .clip_soft(0.)
        .child(
            if detached && !s.reduce_motion && tab.is_some_and(|v| v.surface.latest().is_some()) {
                body.matched(format!("shot-{sid}"))
                    .matched_in_place()
                    .matched_motion(Spring::from_stiffness_damping(395., 36., 0.8))
            } else {
                body
            },
        );
    if let Some([x, y, w, height]) = b.region {
        viewport = viewport.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(p.text.alpha(0.08))
                .child(
                    el().absolute(x, y)
                        .w(w)
                        .h(height)
                        .border(1., p.info)
                        .fill(p.info.alpha(0.09))
                        .inert(),
                )
                .on_drag(move |s: &mut Desktop, d: &mut rune::Drag, _: &mut Tx| {
                    let region = [
                        d.start_x.min(d.x).max(0.),
                        d.start_y.min(d.y).max(0.),
                        d.dx.abs().min(d.w),
                        d.dy.abs().min(d.h),
                    ];
                    if d.phase == rune::Phase::Up {
                        s.browser.get_mut(sid).region = None;
                        capture(s, sid, id, Some(region))
                    } else {
                        s.browser.get_mut(sid).region = Some(region)
                    }
                }),
        );
    }
    pane = pane.child(viewport);
    if b.diagnostics {
        let mut list = col().w_full().px(12.).gap(4.);
        let entries: Vec<_> = s
            .browser
            .messages
            .iter()
            .filter(|(key, _)| *key == id)
            .collect();
        if entries.is_empty() {
            list = list.child(label("暂无诊断记录", SMALL, p.faint))
        }
        for (_, v) in entries.into_iter().rev() {
            list = list
                .child(text(v.clone()).font(SMALL).color(p.muted).wrap().w_full())
                .child(workspace::line(p))
        }
        pane = pane
            .child(workspace::line(p))
            .child(
                workspace::bar()
                    .child(label("控制台 / 网络诊断", NAV, p.text))
                    .child(space())
                    .child(workspace::button(
                        p,
                        "加入输入框",
                        false,
                        move |s, _| {
                            let lines = s
                                .browser
                                .messages
                                .iter()
                                .filter(|(key, _)| *key == id)
                                .rev()
                                .take(20)
                                .map(|(_, v)| v.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            if !lines.is_empty() {
                                let Some(target) = destination(s, sid) else {
                                    return;
                                };
                                append_text(s, &target, &format!("[网页诊断]\n{lines}"));
                                s.browser.get_mut(sid).notice = "诊断已加入会话输入框".into()
                            }
                        },
                    ))
                    .child(workspace::button(p, "清空", false, move |s, _| {
                        s.browser.errors.remove(&id);
                        s.browser.messages.retain(|(key, _)| *key != id)
                    }))
                    .child(button(
                        p,
                        "web-hide-log",
                        "关闭诊断",
                        &g::X,
                        false,
                        move |s, _| s.browser.get_mut(sid).diagnostics = false,
                    )),
            )
            .child(scroller("web-log").build::<Desktop>(
                p,
                col().w_full().min_h(48.).max_h(170.).shrink(),
                list,
            ));
    }
    chrome::overlays(pane, s, p, c, width, sid, detached)
}
fn capture(s: &mut Desktop, sid: SpaceId, id: u64, region: Option<[f32; 4]>) {
    let Some(target) = destination(s, sid) else {
        return;
    };
    let mut params = json!({"format":"png","captureBeyondViewport":false});
    if let Some([x, y, w, h]) = region {
        if w < 2. || h < 2. {
            return;
        }
        let zoom = s
            .browser
            .host
            .as_ref()
            .and_then(|h| h.tab(id))
            .map(|t| t.zoom as f32)
            .unwrap_or(1.);
        params["clip"] = json!({"x":x/zoom,"y":y/zoom,"width":w/zoom,"height":h/zoom,"scale":1.0});
    }
    if let Some(h) = &mut s.browser.host {
        match h.send_cdp(id, "Page.captureScreenshot", params, None) {
            Ok(req) => {
                s.browser.get_mut(sid).snap = Some((req, target));
                s.browser.get_mut(sid).notice.clear()
            }
            Err(e) => s.browser.get_mut(sid).notice = e,
        }
    }
}

fn destination(s: &mut Desktop, sid: SpaceId) -> Option<String> {
    let target = s
        .browser
        .get(sid)
        .session
        .clone()
        .unwrap_or_else(|| s.session.clone());
    if target.is_empty() || !sessions(&s.catalog).any(|row| row["id"] == target) {
        s.browser.get_mut(sid).notice = "请先选择接收内容的会话".into();
        None
    } else {
        Some(target)
    }
}
fn draft_for<'a>(s: &'a mut Desktop, target: &str) -> Option<&'a mut Draft> {
    if s.session == target {
        return Some(&mut s.draft);
    }
    if sessions(&s.catalog).any(|row| row["id"] == target) {
        Some(s.drafts.entry(target.to_owned()).or_default())
    } else {
        None
    }
}
fn append_text(s: &mut Desktop, target: &str, message: &str) {
    if let Some(draft) = draft_for(s, target) {
        let separator = if draft.edit.text.is_empty() { "" } else { "\n" };
        draft.edit = TextEdit::new(format!("{}{separator}{message}\n", draft.edit.text));
    }
}
pub(crate) fn receive(s: &mut Desktop, tx: &mut Tx) -> bool {
    let b = &mut s.browser;
    let mut dirty = false;
    for w in b.spaces.values_mut() {
        if let Some((_, deadline)) = w.feedback {
            if s.clock >= deadline {
                w.feedback = None;
                dirty = true;
            } else {
                tx.wake_at(deadline)
            }
        }
    }
    let Some(h) = &mut b.host else { return dirty };
    for event in h.drain_diagnostics() {
        if event.level.eq_ignore_ascii_case("error") {
            b.errors.insert(event.tab_id);
        }
        let note = format!("{} · {}  {}", event.level, event.event, event.fields);
        b.messages
            .push_back((event.tab_id, note.chars().take(1024).collect()));
        if b.messages.len() > 120 {
            b.messages.pop_front();
        }
        dirty |= b.overview.handle.is_some() || b.spaces.values().any(|w| w.diagnostics);
    }
    let picks = h.drain_picked_elements().collect::<Vec<_>>();
    let mut captures = vec![];
    for (&sid, w) in &mut b.spaces {
        if let Some((req, _)) = &w.snap
            && let Some(result) = h.take_cdp_response(*req)
            && let Some((_, target)) = w.snap.take()
        {
            captures.push((sid, target, result));
        }
    }
    for pick in picks {
        let Some(w) = s.browser.spaces.values_mut().find(|w| w.has(pick.tab_id)) else {
            continue;
        };
        let Some((id, target)) = &w.pick else {
            continue;
        };
        if *id != pick.tab_id {
            continue;
        }
        let target = target.clone();
        let text = pick
            .text
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take(1200)
            .collect::<String>();
        let message = format!(
            "[网页元素] {} · {}\n{}\n{}",
            pick.label, pick.selector, pick.eref, text
        );
        w.notice = "已将网页元素添加至输入框".into();
        append_text(s, &target, &message);
        dirty = true;
    }
    for (sid, target, result) in captures {
        dirty = true;
        let bytes = result
            .ok()
            .and_then(|r| STANDARD.decode(r["data"].as_str()?).ok())
            .filter(|v| v.starts_with(b"\x89PNG") && v.len() <= 32 * 1024 * 1024);
        if let Some(bytes) = bytes
            && let Some(draft) = draft_for(s, &target)
        {
            composer::attachments::push_unique(
                &mut draft.images,
                Attachment {
                    mime: "image/png".into(),
                    name: "网页截图.png".into(),
                    bytes: bytes.into(),
                    media: None,
                },
            );
            s.browser.get_mut(sid).feedback = Some((Feedback::Capture, s.clock + 1.1));
            tx.wake_at(s.clock + 1.1);
        } else {
            s.browser.get_mut(sid).notice = "截屏失败、图片过大或原会话已关闭".into();
        }
    }
    dirty
}
fn find(s: &mut Desktop, sid: SpaceId, id: u64, forward: bool, next: bool) {
    let b = &mut s.browser;
    if let Some(h) = &mut b.host {
        let q = b
            .spaces
            .get(&sid)
            .and_then(|w| w.query.as_ref())
            .map(|v| v.text.as_str())
            .unwrap_or_default();
        if q.is_empty() {
            h.stop_find(id, true)
        } else {
            h.find(id, q, forward, false, next, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_browser_keeps_toolbar_and_start_without_an_engine() {
        fn has(el: &El, key: &str) -> bool {
            el.key.as_deref() == Some(key) || el.children.iter().any(|e| has(e, key))
        }
        rune::ensure_el_hooks();
        let mut s = Desktop::from_initial(
            json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"s","projectId":"p"}]}]}}),
            true,
        );
        s.select("s".into());
        let sid = s.browser.bind("s");
        for (dark, w) in [(false, 460.), (true, 910.)] {
            let pane = view(&s, &theme(dark), 1., w);
            for key in [
                "web-blank-1",
                "browser-add-tab",
                "web-navigation",
                "web-address",
                "web-refresh",
                "web-pick",
                "web-capture",
                "web-diag",
                "web-device",
                "web-control",
                "web-menu",
                "web-start",
                "web-start-address",
                "web-start-open",
                "web-probe",
            ] {
                assert!(has(&pane, key), "missing {key} at width {w}");
            }
        }
        let b = &mut s.browser;
        let first = b.get_mut(sid).strip.active;
        b.get_mut(sid).start.query = TextEdit::new("5173");
        b.start_blank(sid);
        let second = b.get_mut(sid).strip.active;
        assert_ne!(first, second);
        assert!(b.get_mut(sid).start.query.text.is_empty());
        b.get_mut(sid).start.query = TextEdit::new("example.com");
        b.select(sid, first);
        assert_eq!(b.get_mut(sid).start.query.text, "5173");
        b.close(sid, first);
        assert_eq!(b.get_mut(sid).strip.active, second);
        assert_eq!(b.get_mut(sid).start.query.text, "example.com");
        b.close(sid, second);
        assert_eq!(b.get_mut(sid).strip.order.len(), 1);
        assert!(b.get_mut(sid).start.query.text.is_empty());
        assert!(b.get_mut(sid).strip.drafts.is_empty());
        assert!(b.host.is_none());
    }
    #[test]
    fn local_addresses_search_and_recent_suggestions() {
        for (input, want) in [
            (" 5173 ", "http://localhost:5173"),
            ("localhost:3000/a", "http://localhost:3000/a"),
            ("example.org/doc", "https://example.org/doc"),
            ("rust ui", "https://www.baidu.com/s?wd=rust%20ui"),
        ] {
            assert_eq!(start::address_url(input).as_deref(), Some(want));
        }
        for bad in [" ", "file:///D:/a", "https://user:secret@example.com"] {
            assert!(start::address_url(bad).is_none());
        }
        let mut b = Browser::default();
        let sid = b.bind("s");
        b.get_mut(sid).start.ports = vec![5173];
        b.get_mut(sid).start.remember("https://example.org", "A");
        b.get_mut(sid).start.remember("https://example.org", "B");
        b.get_mut(sid).start.remember("about:blank", "blank");
        assert!(b.suggestions(sid).is_empty());
        b.get_mut(sid).strip.expanded = true;
        assert_eq!(b.suggestions(sid).len(), 2);
        b.get_mut(sid).strip.edited = true;
        b.get_mut(sid).address = TextEdit::new("example");
        assert_eq!(b.suggestions(sid).len(), 1);
        assert_eq!(b.suggestions(sid)[0].name, "B");
    }
}
