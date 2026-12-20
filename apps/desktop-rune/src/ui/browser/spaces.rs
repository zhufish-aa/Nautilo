//! BrowserHost and BrowserSpacesPage. A single secondary Rune window switches
//! between the overview and one space, reusing the original tab surfaces.
use super::*;
const WINDOW: &str = "browser-host";

const IN: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).translate(0., 5.),
    rune::Beat::new(0.20).easing(motion::OUT),
];
const OUT: &[rune::Beat] = &[
    rune::Beat::new(0.),
    rune::Beat::new(0.16)
        .scale(0.9)
        .opacity(0.)
        .easing(motion::OUT),
];
const REFRESH: &[rune::Beat] = &[
    rune::Beat::new(0.),
    rune::Beat::new(0.315)
        .rotate(std::f32::consts::TAU)
        .easing(motion::OUT),
];
macro_rules! glyph {($name:ident,$d:literal)=>{pub(super) static $name:Icon=Icon{name:stringify!($name),view:24.,body:concat!("<path stroke='currentColor' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round' fill='none' d='",$d,"'/>")};}}
glyph!(
    EXTERNAL,
    "M14 3h7v7M21 3 11 13M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"
);
glyph!(
    LOGIN,
    "M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3"
);
glyph!(PENCIL, "M3 21l4-1 14-14-3-3L4 17zM15 6l3 3");
glyph!(
    MULTI,
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M8 12l3 3 5-6"
);
glyph!(PIN, "M12 17v5M5 17h14l-3-5V4h2V2H6v2h2v8z");
const FILTERS: [&str; 5] = ["全部", "已加载网页", "AI 活跃中", "有报错", "空白窗口"];
#[derive(Default)]
pub(super) struct Overview {
    pub(super) handle: Option<rune::WindowHandle>,
    pub(super) displayed: Option<SpaceId>,
    pinned: bool,
    query: TextEdit,
    filter: usize,
    selecting: bool,
    selected: HashSet<SpaceId>,
    hovered: Option<SpaceId>,
    focused: Option<SpaceId>,
    spot: Option<rune::Live<[f32; 2]>>,
    editing: Option<SpaceId>,
    name: TextEdit,
    closing: HashSet<SpaceId>,
    blank_only: bool,
    deadline: f64,
    refreshing: f64,
    login: Option<TextEdit>,
    error: String,
    columns: usize,
}
impl Browser {
    pub(crate) fn restore_dock(&mut self, id: SpaceId) {
        if self.overview.displayed == Some(id) {
            self.overview.displayed = None;
            if let Some(h) = self.overview.handle.as_ref() {
                h.close()
            }
        }
    }
}
pub(super) fn open(s: &mut Desktop, tx: &mut Tx, target: Option<SpaceId>) {
    if let Some(id) = target {
        if !s.browser.spaces.contains_key(&id) || s.browser.overview.closing.contains(&id) {
            return;
        }
        if s.browser.dock == Some(id) {
            super::super::dock::close_tab(s, "panel/browser");
            s.browser.dock = None;
        }
        if let Some(page) = s.browser.get(id).current()
            && let Some(h) = s.browser.host.as_mut()
        {
            h.focus_tab(page);
        }
    }
    let overview = &mut s.browser.overview;
    overview.hovered = None;
    overview.focused = None;
    overview.editing = None;
    overview.login = None;
    overview.error.clear();
    overview.displayed = target;
    if let Some(handle) = &overview.handle {
        if tx.window_key() != Some(WINDOW) {
            handle.open()
        }
        return;
    }
    let size = if target.is_some() {
        (1220., 820.)
    } else {
        (1480., 920.)
    };
    let spec = rune::SharedWindowSpec::new(WINDOW, "Nautilo · 浏览器窗口总览", size, view)
        .min_size((500., 360.))
        .titlebar(rune::Titlebar::new(44.))
        .chrome(rune::Chrome {
            full_size_content: true,
            traffic_lights: Some((14., 14.)),
            drag_regions: true,
        })
        .on_key(key)
        .poll(poll)
        .on_open_failed(|s, why, _| {
            if let Some(id) = s.browser.overview.displayed.take()
                && s.browser.get(id).session.as_deref() == Some(&s.session)
            {
                super::super::dock::open(s, "panel/browser");
            }
            s.error = format!("打开浏览器窗口失败 · {why}");
        })
        .on_close(|s, _| {
            finish_close(s);
            s.browser.overview = Overview::default();
        });
    overview.handle = Some(tx.open_shared_window(spec));
}
pub(super) fn pin(s: &Desktop, c: Colors) -> El {
    icon_button(
        c,
        "web-pin",
        "窗口置顶",
        &PIN,
        s.browser.overview.pinned,
        true,
        |s, _| {
            let o = &mut s.browser.overview;
            o.pinned = !o.pinned;
            if let Some(h) = &o.handle {
                h.set_always_on_top(o.pinned);
            }
        },
    )
}
fn locate(s: &mut Desktop, tx: &mut Tx, id: SpaceId) -> bool {
    let Some(session) = s
        .browser
        .get(id)
        .session
        .clone()
        .filter(|v| !v.is_empty() && sessions(&s.catalog).any(|row| row["id"] == *v))
    else {
        s.browser.overview.error = "原会话已关闭".into();
        return false;
    };
    if s.session != session {
        s.select(session)
    }
    tx.focus_window("main");
    true
}
pub(super) fn return_to_dock(s: &mut Desktop, tx: &mut Tx, id: SpaceId) {
    if locate(s, tx, id) {
        s.browser.overview.displayed = None;
        s.browser.get_mut(id).strip.menu = false;
        super::super::dock::open(s, "panel/browser");
        tx.close_window()
    }
}
fn create(s: &mut Desktop, tx: &mut Tx) {
    let id = s.browser.create(None);
    open(s, tx, Some(id));
    tx.focus_when_shown("web-address", false);
}
struct Card {
    id: SpaceId,
    name: String,
    title: String,
    url: String,
    session: bool,
    loaded: bool,
    active: bool,
    errors: bool,
}
impl Card {
    fn matches(&self, f: usize) -> bool {
        match f {
            1 => self.loaded,
            2 => self.active,
            3 => self.errors,
            4 => !self.loaded,
            _ => true,
        }
    }
    fn blank(&self) -> bool {
        !self.loaded && !self.active
    }
    fn shown(&self, o: &Overview) -> bool {
        let q = o.query.text.trim().to_lowercase();
        self.matches(o.filter)
            && (q.is_empty()
                || [&self.name, &self.title, &self.url]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&q)))
    }
}
fn cards(s: &Desktop) -> Vec<Card> {
    let b = &s.browser;
    b.spaces
        .iter()
        .map(|(&id, w)| {
            let session = w
                .session
                .as_ref()
                .and_then(|k| sessions(&s.catalog).find(|row| row["id"] == *k));
            let title = b.title(w.strip.active);
            let mut name = w.name.clone();
            if name.is_empty() {
                name = session
                    .map(|v| str_at(v, "title").to_owned())
                    .unwrap_or_default()
            }
            if name.is_empty() {
                name = if w.current().is_some() {
                    title.clone()
                } else if w.session.is_none() {
                    "新窗口".into()
                } else {
                    "浏览窗口".into()
                }
            }
            let mut card = Card {
                id,
                name,
                title,
                url: w.last_url.clone(),
                session: session.is_some(),
                loaded: false,
                active: false,
                errors: false,
            };
            for t in &w.strip.order {
                if let Tab::Page(key) = t
                    && let Some(tab) = b.host.as_ref().and_then(|h| h.tab(*key))
                {
                    card.loaded |= tab.url != "about:blank" && !tab.url.is_empty() || tab.loading;
                    card.active |= tab.prompts.agent_driven;
                    card.errors |= b.errors.contains(key) || tab.load_error.is_some();
                }
            }
            card
        })
        .collect()
}
fn close(s: &mut Desktop, tx: &mut Tx, ids: HashSet<SpaceId>) {
    if ids.is_empty() || !s.browser.overview.closing.is_empty() {
        return;
    }
    let o = &mut s.browser.overview;
    o.closing = ids;
    o.deadline = tx.clock() + 0.16;
    if s.reduce_motion {
        finish_close(s)
    } else {
        tx.wake_at(o.deadline)
    }
}
fn finish_close(s: &mut Desktop) {
    let mut ids = std::mem::take(&mut s.browser.overview.closing);
    if std::mem::take(&mut s.browser.overview.blank_only) {
        // A docked blank can be navigated while its close animation is playing.
        let current = cards(s);
        ids.retain(|id| current.iter().any(|card| card.id == *id && card.blank()));
    }
    for id in ids {
        if s.browser.dock == Some(id) {
            s.browser.dock = None;
            super::super::dock::close_tab(s, "panel/browser")
        }
        if let Some(w) = s.browser.spaces.remove(&id)
            && let Some(h) = s.browser.host.as_mut()
        {
            for t in w.strip.order {
                if let Tab::Page(key) = t {
                    h.close_tab(key)
                }
            }
        }
        let o = &mut s.browser.overview;
        o.selected.remove(&id);
        if o.editing == Some(id) {
            o.editing = None
        }
        if o.hovered == Some(id) {
            o.hovered = None
        }
    }
    s.browser.prune();
}
fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let o = &mut s.browser.overview;
    let mut dirty = false;
    if o.refreshing > 0. {
        if now >= o.refreshing {
            o.refreshing = 0.;
            dirty = true
        } else {
            tx.wake_at(o.refreshing)
        }
    }
    if !o.closing.is_empty() {
        if now >= o.deadline {
            finish_close(s);
            dirty = true
        } else {
            tx.wake_at(o.deadline)
        }
    }
    dirty
}
fn select(s: &mut Desktop, tx: &mut Tx, id: SpaceId) {
    let o = &mut s.browser.overview;
    if o.selecting {
        if !o.selected.insert(id) {
            o.selected.remove(&id);
        }
    } else {
        open(s, tx, Some(id))
    }
}
fn rename(s: &mut Desktop) {
    let o = &mut s.browser.overview;
    if let Some(id) = o.editing.take()
        && let Some(w) = s.browser.spaces.get_mut(&id)
        && !o.name.text.trim().is_empty()
    {
        w.name = o.name.text.trim().chars().take(120).collect();
    }
}
fn key(s: &mut Desktop, e: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(id) = s.browser.overview.displayed {
        return chrome::key(s, e, tx, id);
    }
    let o = &mut s.browser.overview;
    if e.key == Key::Escape {
        if o.login.take().is_none() && o.editing.take().is_none() {
            o.selected.clear();
            o.selecting = false;
        }
        tx.blur();
        return true;
    }
    if o.login.is_some() || o.editing.is_some() || tx.focused() == Some("spaces-search") {
        return false;
    }
    if matches!(&e.key,Key::Text(v) if v=="/") && !e.mods.ctrl && !e.mods.cmd && !e.mods.alt {
        tx.focus("spaces-search", false);
        return true;
    }
    let Some(id) = tx
        .focused()
        .and_then(|v| v.strip_prefix("space-preview-"))
        .and_then(|v| v.parse::<u64>().ok())
    else {
        return false;
    };
    let cols = o.columns.max(1);
    let list: Vec<_> = cards(s)
        .into_iter()
        .filter(|v| v.shown(&s.browser.overview))
        .collect();
    let Some(i) = list.iter().position(|v| v.id == id) else {
        return false;
    };
    let next = match e.key {
        Key::Left => i.saturating_sub(1),
        Key::Right => i + 1,
        Key::Up => i.saturating_sub(cols),
        Key::Down => i + cols,
        Key::Delete => {
            close(s, tx, HashSet::from([id]));
            return true;
        }
        _ => return false,
    };
    let key = format!("space-preview-{}", list[next.min(list.len() - 1)].id);
    tx.focus(&key, false);
    tx.scroll_into_view(key);
    true
}

fn view(s: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let dark = std::env::args()
        .skip_while(|v| v != "--theme")
        .nth(1)
        .and_then(|v| match v.as_str() {
            "dark" => Some(true),
            "light" => Some(false),
            _ => None,
        })
        .or(s.dark)
        .unwrap_or_else(|| cx.system_dark());
    let p = theme(dark);
    cx.reduced_motion(s.reduce_motion || cx.system_reduced_motion());
    let width = cx.window_size().0;
    let scale = cx.env().scale;
    cx.titlebar_height(if s.browser.overview.displayed.is_some() {
        36.
    } else {
        44.
    });
    let insets = cx.chrome_insets();
    if let Some(id) = s.browser.overview.displayed
        && s.browser.spaces.contains_key(&id)
    {
        return col()
            .key(format!("browser-window-{id}"))
            .w_full()
            .h_full()
            .fill(Colors::new(&p).canvas)
            .child(page(s, &p, scale, width, id, Some(insets)));
    }
    overview(s, &p, width, insets)
}

fn action(
    c: Colors,
    k: &str,
    title: &str,
    glyph: &'static Icon,
    compact: bool,
    checked: bool,
    warn: bool,
    act: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let ink = if warn {
        c.amber
    } else if checked {
        c.accent
    } else {
        c.secondary
    };
    row()
        .key(k.to_owned())
        .role("button")
        .focusable(true)
        .label(title.to_owned())
        .help(title.to_owned())
        .h(26.)
        .px(if compact { 5. } else { 7. })
        .gap(4.)
        .center_y()
        .radius(6.)
        .fill(if warn {
            Color::srgb(0xf59e0b).alpha(0.13)
        } else if checked {
            c.soft
        } else {
            Color::TRANSPARENT
        })
        .border(1., if checked { c.focus } else { c.subtle })
        .hover(c.hover)
        .child(icon(glyph, 14.).color(ink))
        .children((!compact).then(|| label(title, CAPTION, ink)))
        .on_press(act)
}
fn caption(s: &Desktop, c: Colors, width: f32, all: &[Card], insets: rune::ChromeInsets) -> El {
    let o = &s.browser.overview;
    let narrow = width <= 720.;
    let compact = width <= 560.;
    let blank = all.iter().filter(|v| v.blank()).count();
    let active = all.iter().filter(|v| v.active).count();
    let title = row()
        .gap(7.)
        .center_y()
        .min_w(0.)
        .shrink()
        .child(mark(22.).radius(6.))
        .child(label(
            "浏览器窗口总览",
            TextStyle::new(14., 600.).lh(20.),
            c.text,
        ))
        .child(
            row()
                .min_w(22.)
                .px(4.)
                .py(1.)
                .border(1., c.subtle)
                .radius(5.)
                .center()
                .child(label(&all.len().to_string(), CAPTION, c.secondary)),
        );
    let mut actions = row().center_y().gap(if narrow { 2. } else { 4. });
    if blank > 0 {
        actions = actions.child(action(
            c,
            "spaces-clean",
            &format!("清理空白 {blank}"),
            &g::TRASH_2,
            compact,
            false,
            true,
            |s, tx| {
                let ids: HashSet<SpaceId> = cards(s)
                    .into_iter()
                    .filter(|v| v.blank())
                    .map(|v| v.id)
                    .collect();
                if s.browser.overview.closing.is_empty() && !ids.is_empty() {
                    s.browser.overview.blank_only = true;
                    close(s, tx, ids);
                }
            },
        ))
    }
    actions = actions.child(action(
        c,
        "spaces-select",
        "多选",
        &MULTI,
        compact,
        o.selecting,
        false,
        |s, _| {
            let o = &mut s.browser.overview;
            o.selecting ^= true;
            o.selected.clear();
        },
    ));
    if o.selecting && !o.selected.is_empty() {
        actions = actions.child(action(
            c,
            "spaces-close-many",
            &format!("关闭 {}", o.selected.len()),
            &g::X,
            compact,
            false,
            true,
            |s, tx| close(s, tx, s.browser.overview.selected.clone()),
        ))
    }
    actions = actions
        .child(action(
            c,
            "spaces-new",
            "新建",
            &g::PLUS,
            compact,
            false,
            false,
            create,
        ))
        .child(icon_button(
            c,
            "spaces-login",
            "浏览器登录态",
            &LOGIN,
            false,
            true,
            |s, tx| {
                s.browser.overview.login = Some(TextEdit::default());
                s.browser.overview.error.clear();
                tx.focus_when_shown("spaces-site", false);
            },
        ));
    let mut refresh = icon_button(
        c,
        "spaces-refresh",
        "刷新缩略图",
        &g::REFRESH_CW,
        false,
        o.refreshing == 0.,
        |s, tx| {
            // Rebuild the previews from the latest available frames. Never reload the pages.
            s.browser.overview.refreshing = tx.clock() + 0.32;
            tx.wake_at(tx.clock() + 0.32);
        },
    );
    if o.refreshing > 0. && !s.reduce_motion {
        refresh = refresh.sequence(Sequence::new(REFRESH).release())
    }
    row()
        .key("spaces-caption")
        .h(44.)
        .w_full()
        .pl(insets.leading + if narrow { 6. } else { 14. })
        .pr(insets.trailing + if narrow { 6. } else { 8. })
        .gap(if narrow { 5. } else { 12. })
        .center_y()
        .fill(c.chrome)
        .child(title.window_drag())
        .children((!narrow).then(|| {
            row()
                .center_y()
                .gap(5.)
                .child(
                    dot(c.accent, active > 0 && !s.reduce_motion).opacity(if active > 0 {
                        1.
                    } else {
                        0.45
                    }),
                )
                .child(label(&format!("{active} 活跃"), CAPTION, c.secondary))
        }))
        .child(space().h_full().window_drag())
        .child(actions.child(refresh))
        .child(line(c))
}
fn line(c: Colors) -> El {
    el().pin(Some(0.), None, Some(0.), Some(0.))
        .h(1.)
        .fill(c.subtle)
        .inert()
}
fn dot(color: Color, pulse: bool) -> El {
    let e = el().size(6., 6.).radius(3.).fill(color);
    if pulse {
        e.sequence(Sequence::new(start::PULSE).repeating().fps(24.))
    } else {
        e
    }
}
fn filters(s: &Desktop, p: &Pal, c: Colors, width: f32, all: &[Card]) -> El {
    let o = &s.browser.overview;
    let mut choices = row()
        .key("spaces-filters")
        .role("group")
        .label("筛选窗口")
        .gap(4.)
        .center_y()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .scroll_x();
    for (i, title) in FILTERS.iter().enumerate() {
        let count = all.iter().filter(|v| v.matches(i)).count();
        let selected = i == o.filter;
        let ink = if selected { c.accent } else { c.secondary };
        choices = choices.child(
            row()
                .key(format!("spaces-filter-{i}"))
                .role("button")
                .focusable(true)
                .h(25.)
                .px(7.)
                .gap(4.)
                .center_y()
                .radius(6.)
                .border(
                    1.,
                    if selected {
                        c.focus
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .fill(if selected { c.soft } else { Color::TRANSPARENT })
                .hover(c.hover)
                .child(label(title, CAPTION, ink))
                .child(label(&count.to_string(), CAPTION, ink).opacity(0.78))
                .on_press(move |s: &mut Desktop, _: &mut Tx| s.browser.overview.filter = i),
        )
    }
    let search = row()
        .w((width - 478.).clamp(100., 240.))
        .h(27.)
        .gap(5.)
        .center_y()
        .px(6.)
        .radius(7.)
        .border(1., if o.query.focused { c.accent } else { c.border })
        .fill(c.recessed)
        .child(icon(&g::SEARCH, 14.).color(c.secondary))
        .child(
            opencode_ui::style::field(&o.query, CAPTION)
                .key("spaces-search")
                .label("搜索窗口")
                .placeholder("搜索窗口、网址…", c.muted)
                .single_line()
                .spellcheck(false)
                .color(c.text)
                .selection_style(p.field_selection)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .on_edit(|s: &mut Desktop| &mut s.browser.overview.query),
        )
        .child(row().px(4.).radius(4.).border(1., c.border).child(label(
            "/",
            TextStyle::new(10., 400.).lh(14.),
            c.muted,
        )));
    row()
        .key("spaces-filterbar")
        .h(38.)
        .w_full()
        .center_y()
        .gap(8.)
        .px(14.)
        .fill(c.toolbar)
        .child(choices)
        .child(search)
        .child(line(c))
}
fn grid_columns(w: f32) -> usize {
    if w <= 560. {
        return 1;
    }
    (((w - if w <= 720. { 28. } else { 48. }) + 16.) / 296.)
        .floor()
        .clamp(1., 4.) as usize
}
fn overview(s: &Desktop, p: &Pal, width: f32, insets: rune::ChromeInsets) -> El {
    let c = Colors::new(p);
    let o = &s.browser.overview;
    let all = cards(s);
    let shown: Vec<_> = all.iter().filter(|v| v.shown(o)).collect();
    let columns = grid_columns(width);
    let (x, y) = if width <= 720. {
        (14., 14.)
    } else {
        (24., 20.)
    };
    let w = ((width - 2. * x - 16. * (columns - 1) as f32) / columns as f32).max(1.);
    let mut list = col().w_full().gap(16.).px(x).py(y);
    if shown.is_empty() {
        list = list.child(row().w_full().center().py(26.).child(label(
            if all.is_empty() {
                "还没有浏览窗口"
            } else {
                "没有符合条件的窗口"
            },
            TEXT,
            c.secondary,
        )))
    }
    for (i, group) in shown.chunks(columns).enumerate() {
        let mut cards = row().w_full().gap(16.);
        for (j, entry) in group.iter().enumerate() {
            cards = cards.child(card(s, p, c, entry, w, i * columns + j))
        }
        list = list.child(cards)
    }
    let scroll = scroller("spaces-scroll").build::<Desktop>(
        p,
        col().w_full().min_h(0.).shrink().grow(1.),
        list,
    );
    let mut root = col()
        .key("browser-spaces-surface")
        .on_layout(|s: &mut Desktop, [_, _, w, _]| s.browser.overview.columns = grid_columns(w))
        .label("浏览器窗口总览")
        .w_full()
        .h_full()
        .fill(c.canvas)
        .child(caption(s, c, width, &all, insets))
        .child(filters(s, p, c, width, &all));
    if !o.error.is_empty() && o.login.is_none() {
        root = root.child(
            row()
                .w_full()
                .px(14.)
                .center_y()
                .child(label(&o.error, TEXT, c.danger))
                .child(space())
                .child(icon_button(
                    c,
                    "spaces-alert-close",
                    "关闭提示",
                    &g::X,
                    false,
                    true,
                    |s, _| s.browser.overview.error.clear(),
                )),
        )
    }
    root.child(scroll)
        .children(o.login.as_ref().map(|edit| login(s, p, c, edit, width)))
}
fn card(s: &Desktop, p: &Pal, c: Colors, entry: &Card, width: f32, index: usize) -> El {
    let id = entry.id;
    let o = &s.browser.overview;
    let w = s.browser.get(id);
    let hot = o.hovered == Some(id) || o.focused == Some(id) || o.editing == Some(id);
    let selected = o.selected.contains(&id);
    let closing = o.closing.contains(&id);
    let preview_h = (width - 2.) * 0.625;
    let count = w.strip.order.len();
    let domain = url::Url::parse(&entry.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let loaded = !entry.url.is_empty() && entry.url != "about:blank";
    let tab = w
        .current()
        .and_then(|key| s.browser.host.as_ref()?.tab(key));
    let mut preview = col()
        .key(format!("space-preview-{id}"))
        .w_full()
        .h(preview_h)
        .clip_soft(0.)
        .fill(c.recessed)
        .role("button")
        .label(format!("打开窗口 {}", entry.name))
        .focusable(true)
        .on_focus_change(move |s: &mut Desktop, active, _: &mut Tx| {
            let focus = &mut s.browser.overview.focused;
            if active {
                *focus = Some(id)
            } else if *focus == Some(id) {
                *focus = None;
            }
        })
        .on_press(move |s: &mut Desktop, tx: &mut Tx| select(s, tx, id));
    if loaded
        && let Some(tab) = tab
        && tab.surface.latest().is_some()
    {
        // Paint only the last retained frame. The preview has no input or resize handlers.
        let image = tab.surface.draw(el().w_full().h_full()).inert();
        preview = preview.child(if s.reduce_motion {
            image
        } else {
            image
                .matched(format!("shot-{id}"))
                .matched_in_place()
                .matched_motion(Spring::from_stiffness_damping(395., 36., 0.8))
        });
    } else {
        let dots = rune::canvas_with(move |[w, h], _| {
            let mut shape = rune::Shape::new();
            for x in (8..w as usize).step_by(16) {
                for y in (8..h as usize).step_by(16) {
                    shape = shape.rounded_rect([x as f32 - 1., y as f32 - 1., 2., 2.], 1., c.grid);
                }
            }
            shape
        })
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert();
        preview = preview.child(dots).child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(6.)
                .inert()
                .child(icon(&g::GLOBE, 24.).color(c.secondary).opacity(0.7))
                .child(
                    row()
                        .px(8.)
                        .py(3.)
                        .radius(14.)
                        .border(1., c.subtle)
                        .fill(c.toolbar)
                        .child(label(
                            if loaded {
                                "预览暂不可用"
                            } else {
                                "待命 · 空白页"
                            },
                            CAPTION,
                            c.secondary,
                        )),
                ),
        );
    }
    if loaded {
        let glyph = w
            .current()
            .and_then(|k| s.browser.icons.get(&k))
            .map(|(_, img)| {
                el().size(12., 12.)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
            })
            .unwrap_or_else(|| icon(&g::GLOBE, 12.).color(c.secondary));
        preview = preview.child(
            row()
                .pin(Some(0.), Some(0.), Some(0.), None)
                .h(24.)
                .pl(9.)
                .pr(36.)
                .gap(6.)
                .center_y()
                .fill(c.overlay)
                .inert()
                .child(glyph)
                .child(label(
                    if domain.is_empty() {
                        &entry.title
                    } else {
                        &domain
                    },
                    CAPTION,
                    c.secondary,
                )),
        )
    }
    if o.selecting {
        preview = preview.child(
            row()
                .pin(None, Some(8.), Some(8.), None)
                .size(20., 20.)
                .center()
                .radius(5.)
                .fill(if selected {
                    Color::srgb(0x2563eb)
                } else {
                    c.toolbar
                })
                .border(1., if selected { c.accent } else { c.border })
                .children(selected.then(|| icon(&g::CHECK, 14.).color(Color::WHITE)))
                .inert(),
        );
    }
    let color = if entry.errors {
        c.danger
    } else if entry.active {
        c.accent
    } else if entry.loaded {
        c.green
    } else {
        c.muted
    };
    let mut caption = row()
        .w_full()
        .h(40.)
        .px(12.)
        .gap(6.)
        .center_y()
        .child(dot(color, entry.active && !s.reduce_motion));
    if o.editing == Some(id) {
        caption = caption.child(
            opencode_ui::style::field(&o.name, TEXT)
                .key(format!("space-name-{id}"))
                .label("窗口名称")
                .single_line()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .h(25.)
                .px(5.)
                .radius(5.)
                .border(1., c.focus)
                .fill(c.recessed)
                .color(c.text)
                .selection_style(p.field_selection)
                .on_edit(|s: &mut Desktop| &mut s.browser.overview.name)
                .on_submit(|s: &mut Desktop, tx: &mut Tx| {
                    rename(s);
                    tx.blur()
                })
                .on_focus_change(move |s: &mut Desktop, on, _: &mut Tx| {
                    if !on && s.browser.overview.editing == Some(id) {
                        rename(s)
                    }
                }),
        )
    } else {
        caption = caption.child(
            label(&entry.name, TextStyle::new(12.5, 500.).lh(18.), c.text)
                .help(entry.name.clone())
                .on_press(move |s: &mut Desktop, tx: &mut Tx| select(s, tx, id)),
        )
    }
    if !o.selecting && hot && o.editing.is_none() {
        let name = entry.name.clone();
        caption = caption.child(
            icon_button(
                c,
                &format!("rename-{id}"),
                "重命名",
                &PENCIL,
                false,
                true,
                move |s, tx| {
                    let o = &mut s.browser.overview;
                    o.name = TextEdit::new(name.clone());
                    o.name.anchor = 0;
                    o.name.focus = name.len();
                    o.editing = Some(id);
                    tx.focus_when_shown(format!("space-name-{id}"), false)
                },
            )
            .size(20., 22.),
        )
    }
    let detail = if count > 1 {
        format!("{count} 标签")
    } else if domain.is_empty() {
        "空白".into()
    } else {
        domain
    };
    caption = caption
        .child(space())
        .child(label(&detail, CAPTION, c.secondary).max_w_frac(0.4));
    let mut card = col()
        .key(format!("space-card-{id}"))
        .w(width)
        .min_w(0.)
        .shrink()
        .clip_soft(12.)
        .radius(12.)
        .fill(c.toolbar)
        .border(1., if selected || hot { c.focus } else { c.border })
        .child(preview.child(line(c)))
        .child(caption)
        .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
            let o = &mut s.browser.overview;
            if inside {
                o.hovered = Some(id);
                o.spot
                    .get_or_insert_with(|| rune::Live::new([-999., -999.]));
            } else if o.hovered == Some(id) {
                o.hovered = None;
            }
        });
    if hot {
        card = card.box_shadow(Shadow {
            y: 12.,
            blur: 32.,
            color: c.shadow,
            ..Default::default()
        });
        if !s.reduce_motion
            && let Some(spot) = &o.spot
        {
            card = card
                .child(
                    el().size(560., 560.)
                        .absolute(0., 0.)
                        .live_offset(spot)
                        .radial_gradient(
                            [0.5, 0.5],
                            [280., 280.],
                            [(0., c.accent.alpha(0.1)), (0.65, c.accent.alpha(0.))],
                        )
                        .inert(),
                )
                .on_pointer_move_local(|s: &mut Desktop, event, tx| {
                    if let Some(spot) = &s.browser.overview.spot {
                        spot.set([event.x - 280., event.y - 280.]);
                        tx.live_only()
                    }
                });
        }
        if !o.selecting {
            let mut actions = row()
                .padding(3.)
                .gap(3.)
                .radius(9.)
                .fill(c.overlay)
                .border(1., c.border)
                .child(
                    row()
                        .h(24.)
                        .px(6.)
                        .center()
                        .radius(5.)
                        .hover(c.hover)
                        .child(label("进入窗口", CAPTION, c.text))
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| open(s, tx, Some(id))),
                );
            if entry.session {
                actions = actions.child(
                    row()
                        .h(24.)
                        .px(6.)
                        .gap(4.)
                        .center_y()
                        .radius(5.)
                        .hover(c.hover)
                        .child(label("定位原会话", CAPTION, c.text))
                        .child(icon(&g::ARROW_UP_RIGHT, 13.).color(c.secondary))
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                            locate(s, tx, id);
                        }),
                )
            }
            if !s.reduce_motion {
                actions = actions.sequence(Sequence::new(IN).release())
            }
            card = card
                .child(
                    row()
                        .pin(Some(0.), None, Some(0.), Some(50.))
                        .center()
                        .child(actions),
                )
                .child(
                    icon_button(
                        c,
                        &format!("close-window-{id}"),
                        "关闭窗口",
                        &g::X,
                        false,
                        true,
                        move |s, tx| close(s, tx, HashSet::from([id])),
                    )
                    .pin(None, Some(8.), Some(8.), None)
                    .size(24., 24.)
                    .radius(12.)
                    .border(1., c.border)
                    .fill(c.overlay)
                    .hover(c.danger.alpha(0.13)),
                );
        }
    }
    if !s.reduce_motion {
        if closing {
            return card
                .key(format!("leaving-{id}"))
                .sequence(Sequence::new(OUT))
                .inert();
        }
        card = card
            .offset(0., if hot { -2. } else { 0. })
            .offset_motion(ease(0.2))
            .matched(format!("space-pos-{id}"))
            .matched_in_place()
            .matched_motion(Spring::from_stiffness_damping(460., 36., 0.8));
        if index < 12 {
            card = card.sequence(Sequence::new(IN).delay(index as f64 * 0.024).release())
        }
    }
    card
}

fn sign_in(s: &mut Desktop, tx: &mut Tx) {
    let Some(input) = s.browser.overview.login.as_ref() else {
        return;
    };
    let Some(url) = start::address_url(input.text.trim())
        .filter(|u| !u.starts_with("https://www.baidu.com/s?wd="))
    else {
        s.browser.overview.error = "请输入有效的网站地址".into();
        return;
    };
    s.browser.overview.login = None;
    s.browser.overview.error.clear();
    let id = s.browser.create(None);
    open(s, tx, Some(id));
    navigate(s, id, tx, &url)
}
fn login(s: &Desktop, p: &Pal, c: Colors, edit: &TextEdit, width: f32) -> El {
    let dismiss = |s: &mut Desktop| {
        s.browser.overview.login = None;
        s.browser.overview.error.clear()
    };
    let mut dialog = col()
        .key("spaces-login-form")
        .w((width - 48.).min(440.))
        .padding(20.)
        .gap(14.)
        .radius(15.)
        .fill(c.toolbar)
        .border(1., c.border)
        .child(
            row()
                .center_y()
                .w_full()
                .child(label("浏览器登录态", TITLE, c.text))
                .child(space())
                .child(icon_button(
                    c,
                    "dismiss-login",
                    "关闭",
                    &g::X,
                    false,
                    true,
                    move |s, _| dismiss(s),
                )),
        )
        .child(
            row()
                .w_full()
                .padding(4.)
                .radius(10.)
                .fill(c.recessed)
                .child(
                    row()
                        .grow(1.)
                        .h(32.)
                        .center()
                        .radius(8.)
                        .fill(c.toolbar)
                        .child(label("在 Nautilo 登录", SMALL, c.text)),
                )
                .child(
                    row()
                        .grow(1.)
                        .h(32.)
                        .center()
                        .opacity(0.45)
                        .help("原生版暂不支持导入外部浏览器的登录态")
                        .child(label("从浏览器导入", SMALL, c.secondary)),
                ),
        )
        .child(label("网站地址", SMALL, c.text))
        .child(
            opencode_ui::style::field(edit, SMALL)
                .key("spaces-site")
                .label("网站地址")
                .w_full()
                .h(40.)
                .px(12.)
                .radius(8.)
                .border(1., if edit.focused { c.accent } else { c.border })
                .placeholder("https://…", c.muted)
                .color(c.text)
                .selection_style(p.field_selection)
                .single_line()
                .spellcheck(false)
                .on_edit(|s: &mut Desktop| {
                    s.browser
                        .overview
                        .login
                        .get_or_insert_with(TextEdit::default)
                })
                .on_submit(sign_in),
        );
    let mut submit = row()
        .h(40.)
        .w_full()
        .center()
        .gap(8.)
        .radius(8.)
        .fill(c.text)
        .child(icon(&LOGIN, 15.).color(c.toolbar))
        .child(label("打开登录窗口", SMALL, c.toolbar));
    if edit.text.trim().is_empty() {
        submit = submit.opacity(0.4)
    } else {
        submit = submit.on_press(sign_in)
    }
    if !s.browser.overview.error.is_empty() {
        dialog = dialog.child(label(&s.browser.overview.error, SMALL, c.danger))
    }
    col()
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .fill(Color::srgb(0).alpha(0.28))
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .on_press(dismiss),
        )
        .child(dialog.child(submit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Desktop {
        let mut s = Desktop::from_initial(
            json!({"catalog":{"projects":[{"id":"p","sessions":[{"id":"one","projectId":"p","title":"会话一"},{"id":"two","projectId":"p","title":"会话二"}]}]}}),
            true,
        );
        s.select("one".to_owned());
        s.reduce_motion = true;
        super::super::super::dock::open(&mut s, "panel/browser");
        s
    }

    #[test]
    fn overview_opens_in_a_separate_rune_tree_and_counts_windows() {
        rune::ensure_el_hooks();
        let size = (660., 640.);
        let mut rt = App::new(AppSpec::new("test", size, fixture, |s, cx| {
            col().w_full().h_full().child(super::super::view(
                s,
                &theme(false),
                1.,
                cx.window_size().0,
            ))
        }))
        .headless_runtime(size, rune::Env::new(false, 1.));
        rt.frame(0.);
        rt.click("browser-add-tab");
        assert_eq!(rt.state.browser.get(1).strip.order.len(), 2);
        rt.click("web-overview");
        assert_eq!(rt.shared_window_keys(), [WINDOW]);
        assert!(rt.find("web-overview-tabs").is_none());
        rt.with_window(WINDOW, |w| {
            w.frame(0.);
            assert_eq!(cards(&w.state).len(), 1);
            assert!(w.find("spaces-filterbar").is_some());
            assert!(w.find("spaces-search").is_some());
            assert!(w.find("space-preview-1").is_some());
            assert!(w.find("space-preview-2").is_none());
            for width in [500., 660., 1024., 1480.] {
                w.set_viewport((width, 720.), 1.);
                w.frame(1. / 60.);
                w.settle_all();
                w.frame(1. / 60.);
                let nodes = w.elements();
                let rect = |key: &str| {
                    nodes
                        .iter()
                        .find(|n| n.key.as_deref() == Some(key))
                        .unwrap()
                        .rect
                };
                let preview = rect("space-preview-1");
                let filter = rect("spaces-filterbar");
                let search = rect("spaces-search");
                let refresh = rect("spaces-refresh");
                assert!(
                    preview[0] >= 12.
                        && preview[1] >= 94.
                        && preview[2] >= 270.
                        && preview[0] + preview[2] <= width,
                    "{width} preview {preview:?}"
                );
                assert!(
                    (preview[3] / preview[2] - 0.625).abs() < 0.01,
                    "{preview:?}"
                );
                assert!(
                    (filter[1] - 44.).abs() < 1. && (filter[3] - 38.).abs() < 1.,
                    "{filter:?}"
                );
                assert!(
                    search[0] + search[2] <= width && refresh[0] + refresh[2] <= width,
                    "{width} search {search:?}, refresh {refresh:?}"
                );
            }
            w.click("spaces-new");
            assert!(w.find("web-start-address").is_some());
            assert_eq!(w.state.browser.overview.displayed, Some(2));
            w.click("web-overview");
            assert!(w.find("space-preview-2").is_some());
            w.click("spaces-select");
            w.click("space-preview-2");
            w.click("spaces-close-many");
            assert_eq!(w.state.browser.spaces.len(), 1);
            assert_eq!(w.state.browser.get(1).strip.order.len(), 2);
            // As in BrowserSpacesPage, closing the selection keeps multi-select active.
            assert!(w.state.browser.overview.selecting);
            w.click("spaces-select");
            w.click("space-preview-1");
            assert_eq!(w.state.browser.overview.displayed, Some(1));
            assert!(w.find("web-blank-2").is_some());
            w.click("web-menu");
            w.click("web-menu-dock");
        })
        .expect("overview window");
        assert_eq!(rt.state.browser.dock, Some(1));
        assert_eq!(rt.state.browser.get(1).strip.order.len(), 2);
        assert!(rt.state.browser.host.is_none());
    }

    #[test]
    fn group_identity_filters_and_drafts() {
        let mut s = fixture();
        let a = s.browser.bind("one");
        s.browser.start_blank(a);
        let b = s.browser.bind("two");
        assert_ne!(a, b);
        assert_eq!(s.browser.bind("one"), a);
        assert_eq!(s.browser.get(a).strip.order.len(), 2);
        let o = &mut s.browser.overview;
        o.editing = Some(a);
        o.name = TextEdit::new("工作区 A");
        rename(&mut s);
        let mut list = cards(&s);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "工作区 A");
        list[1].loaded = true;
        assert_eq!(
            list.iter()
                .filter(|v| v.blank())
                .map(|v| v.id)
                .collect::<Vec<_>>(),
            [a]
        );
        list[0].active = true;
        assert!(!list[0].blank());
        list[0].active = false;
        s.browser.overview.query = TextEdit::new("工作区");
        assert!(list[0].shown(&s.browser.overview));
        assert!(!list[1].shown(&s.browser.overview));
        assert_eq!([500., 660., 1024., 1480.].map(grid_columns), [1, 2, 3, 4]);
        s.select("two".into());
        let target = destination(&mut s, a).unwrap();
        append_text(&mut s, &target, "page");
        assert!(s.draft.edit.text.is_empty());
        assert_eq!(s.drafts["one"].edit.text, "page\n");
    }
}
