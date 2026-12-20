//! BrowserStart, browser-tokens.css and the address matching rules from BrowserDrawer.
use super::*;
use std::sync::mpsc;
const PORTS: [u16; 10] = [3000, 3001, 4173, 5173, 5174, 8000, 8080, 8081, 8888, 9000];
const APPEAR: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(0.).translate(0., 5.),
    rune::Beat::new(0.165).easing(motion::OUT),
];
pub(super) const PULSE: &[rune::Beat] = &[
    rune::Beat::new(0.).opacity(1.),
    rune::Beat::new(1.2).opacity(0.57).scale(0.85),
    rune::Beat::new(2.4).opacity(1.),
];
pub(super) const TEXT: TextStyle = TextStyle::new(12., 400.).lh(18.);
pub(super) const CAPTION: TextStyle = TextStyle::new(11.5, 500.).lh(17.);
#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub canvas: Color,
    pub chrome: Color,
    pub toolbar: Color,
    pub recessed: Color,
    pub text: Color,
    pub secondary: Color,
    pub muted: Color,
    pub subtle: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub soft: Color,
    pub focus: Color,
    pub green: Color,
    pub danger: Color,
    pub amber: Color,
    pub overlay: Color,
    pub shadow: Color,
    pub grid: Color,
    pub highlight: Color,
}
impl Colors {
    pub fn new(p: &Pal) -> Self {
        let pair = |a, b| Color::srgb(if p.dark { b } else { a });
        let ink = pair(0x0f172a, 0xffffff);
        let accent = pair(0x2563eb, 0x3b82f6);
        Self {
            canvas: pair(0xf3f5f8, 0x090b0e),
            chrome: pair(0xeceff4, 0x0a0c10),
            toolbar: pair(0xffffff, 0x0d0f14),
            recessed: pair(0xf4f6fa, 0x080a0e),
            text: pair(0x0f172a, 0xf1f5f9),
            secondary: pair(0x475569, 0x94a3b8),
            muted: pair(0x94a3b8, 0x525b6b),
            subtle: ink.alpha(0.06),
            border: ink.alpha(if p.dark { 0.09 } else { 0.1 }),
            hover: ink.alpha(0.05),
            selected: ink.alpha(0.025),
            accent,
            soft: accent.alpha(if p.dark { 0.12 } else { 0.09 }),
            focus: accent.alpha(if p.dark { 0.36 } else { 0.32 }),
            green: pair(0x047857, 0x10b981),
            danger: pair(0xb91c1c, 0xf87171),
            amber: pair(0x92400e, 0xf59e0b),
            overlay: pair(0xffffff, 0x0a0c10).alpha(if p.dark { 0.88 } else { 0.91 }),
            shadow: pair(0x0f172a, 0).alpha(if p.dark { 0.32 } else { 0.12 }),
            grid: ink.alpha(if p.dark { 0.07 } else { 0.09 }),
            highlight: Color::WHITE.alpha(if p.dark { 0.06 } else { 0.8 }),
        }
    }
}
pub(super) fn address_url(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    let local = ["localhost", "127.0.0.1", "[::1]"].iter().any(|name| {
        lower
            .strip_prefix(name)
            .is_some_and(|s| s.is_empty() || s.starts_with([':', '/']))
    });
    let url = if value.len() <= 5
        && value.bytes().all(|c| c.is_ascii_digit())
        && value.parse::<u16>().is_ok_and(|v| v != 0)
    {
        format!("http://localhost:{value}")
    } else if value.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-_".contains(c))
    }) {
        value.to_owned()
    } else if local {
        format!("http://{value}")
    } else if !value.chars().any(char::is_whitespace)
        && value
            .split('/')
            .next()?
            .split_once('.')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
    {
        format!("https://{value}")
    } else {
        let query = url::form_urlencoded::byte_serialize(value.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        format!("https://www.baidu.com/s?wd={query}")
    };
    let parsed = url::Url::parse(&url).ok()?;
    (matches!(parsed.scheme(), "http" | "https")
        && parsed.host().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then_some(url)
}
#[derive(Default)]
pub(super) struct Start {
    pub ports: Vec<u16>,
    pub history: Vec<(String, String)>,
    pub query: TextEdit,
    probe: Option<mpsc::Receiver<Vec<u16>>>,
}
impl Start {
    // Check only the same fixed loopback development ports as browser-shell.ts.
    pub fn scan(&mut self, wake: Option<Waker>) {
        let Some(wake) = wake else { return };
        if self.probe.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.probe = Some(rx);
        std::thread::spawn(move || {
            let open = std::thread::scope(|scope| {
                let workers = PORTS.map(|p| {
                    scope.spawn(move || {
                        let address = std::net::SocketAddr::from(([127, 0, 0, 1], p));
                        std::net::TcpStream::connect_timeout(
                            &address,
                            std::time::Duration::from_millis(150),
                        )
                        .is_ok()
                        .then_some(p)
                    })
                });
                workers
                    .into_iter()
                    .filter_map(|job| job.join().ok().flatten())
                    .collect::<Vec<_>>()
            });
            if tx.send(open).is_ok() {
                wake()
            }
        });
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.probe else { return false };
        match rx.try_recv() {
            Ok(open) => self.ports = open,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => {}
        }
        self.probe = None;
        true
    }
    pub fn remember(&mut self, url: &str, title: &str) {
        if !matches!(url::Url::parse(url),Ok(v) if matches!(v.scheme(),"http"|"https")&&v.username().is_empty()&&v.password().is_none())
        {
            return;
        }
        let name = if title.trim().is_empty() { url } else { title };
        self.history.retain(|(u, _)| u != url);
        self.history.insert(0, (url.to_owned(), name.to_owned()));
        self.history.truncate(100);
    }
}
fn background(c: Colors, width: f32, height: f32) -> El {
    let glow = el()
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(c.canvas)
        .radial_gradient(
            [0.5, 0.2],
            [(width * 0.56).max(1.), (height * 0.4).max(1.)],
            [
                (0., c.soft),
                (0.75, c.soft.alpha(0.)),
                (1., c.soft.alpha(0.)),
            ],
        );
    let dots = rune::canvas_with(move |[w, h], _| {
        let mut shape = rune::Shape::new();
        if w < 1. || h < 1. {
            return shape;
        }
        for i in 0..(w / 22.).ceil() as usize {
            for j in 0..(h / 22.).ceil() as usize {
                let (x, y) = (i as f32 * 22. + 11., j as f32 * 22. + 11.);
                let dist = ((x / w - 0.5) / 0.68).hypot((y / h - 0.42) / 0.60);
                let alpha = if dist < 0.65 {
                    1. - (1. - c.grid.a) * dist / 0.65
                } else {
                    c.grid.a * (1. - dist) / 0.35
                };
                if alpha > 0. {
                    shape = shape.rounded_rect(
                        [x - 1., y - 1., 2., 2.],
                        1.,
                        c.grid.alpha(c.grid.a * alpha),
                    )
                }
            }
        }
        shape
    })
    .pin(Some(0.), Some(0.), Some(0.), Some(0.));
    glow.child(dots).inert()
}
fn chip(
    sid: SpaceId,
    c: Colors,
    title: &str,
    url: String,
    live: bool,
    reduced: bool,
    group: &str,
) -> El {
    let mut symbol = if live {
        el().size(6., 6.).radius(3.).fill(c.green)
    } else {
        icon(&g::GLOBE, 14.).color(c.secondary)
    };
    if live && !reduced {
        symbol = symbol.sequence(Sequence::new(PULSE).repeating().fps(24.))
    }
    row()
        .key(format!("web-start-{group}-{url}"))
        .role("button")
        .focusable(true)
        .label(title.to_owned())
        .help(url.clone())
        .min_w(0.)
        .shrink()
        .max_w_frac(1.)
        .h(30.)
        .px(11.)
        .gap(6.)
        .center_y()
        .radius(8.)
        .border(1., c.subtle)
        .hover_border(c.focus)
        .fill(c.selected)
        .child(symbol)
        .child(label(title, TEXT, c.text).min_w(0.).shrink())
        .on_press(move |s: &mut Desktop, tx: &mut Tx| navigate(s, sid, tx, &url))
}
fn heading(c: Colors, title: &str) -> El {
    row()
        .w_full()
        .center_y()
        .gap(5.)
        .h(27.)
        .child(label(title, CAPTION, c.secondary))
}
pub(super) fn page(s: &Desktop, p: &Pal, c: Colors, width: f32, height: f32, sid: SpaceId) -> El {
    let data = &s.browser.get(sid).start;
    let address = row()
        .w_full()
        .h(44.)
        .pl(14.)
        .pr(8.)
        .gap(8.)
        .center_y()
        .fill(c.toolbar)
        .radius(12.)
        .border(
            1.,
            if data.query.focused {
                c.accent
            } else {
                c.border
            },
        )
        .box_shadow(Shadow {
            y: 10.,
            blur: 30.,
            color: c.shadow,
            ..Default::default()
        })
        .child(
            opencode_ui::style::field(&data.query, TextStyle::new(13., 400.).lh(20.))
                .key("web-start-address")
                .label("起始页网址")
                .single_line()
                .spellcheck(false)
                .placeholder("例如 localhost:5173", c.muted)
                .selection_style(p.field_selection)
                .color(c.text)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .on_edit(move |s: &mut Desktop| &mut s.browser.get_mut(sid).start.query)
                .on_submit(move |s: &mut Desktop, tx: &mut Tx| {
                    let raw = s.browser.get_mut(sid).start.query.text.clone();
                    navigate(s, sid, tx, &raw)
                }),
        )
        .child(
            row()
                .key("web-start-open")
                .role("button")
                .focusable(true)
                .label("打开网址")
                .help("打开网址")
                .size(28., 28.)
                .center()
                .radius(6.)
                .fill(Color::srgb(0x2563eb))
                .child(icon(&ic::ARROW_RIGHT, 15.).color(Color::WHITE))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    let raw = s.browser.get_mut(sid).start.query.text.clone();
                    navigate(s, sid, tx, &raw)
                }),
        );
    let live = !data.ports.is_empty();
    let mut ports = row().w_full().flex_wrap().gap(6.);
    for port in if live {
        data.ports.as_slice()
    } else {
        &[3000, 5173, 8080]
    } {
        let local = format!("localhost:{port}");
        ports = ports.child(chip(
            sid,
            c,
            &local,
            format!("http://{local}"),
            live,
            s.reduce_motion,
            "local",
        ));
    }
    let mut probe = icon_button(
        c,
        "web-probe",
        "重新探测端口",
        &g::REFRESH_CW,
        false,
        data.probe.is_none(),
        move |s, _| {
            let wake = s.browser.wake.clone();
            s.browser.get_mut(sid).start.scan(wake)
        },
    );
    if data.probe.is_some() && !s.reduce_motion {
        probe = probe.sequence(Sequence::new(motion::SPIN).repeating().fps(30.));
    }
    let mut inner = col()
        .key("web-start")
        .w_full()
        .max_w(540.)
        .padding(24.)
        .min_w(0.)
        .shrink()
        .child(
            row().w_full().center().pb(11.).child(
                row()
                    .size(40., 40.)
                    .center()
                    .fill(c.toolbar)
                    .radius(11.)
                    .border(1., c.border)
                    .box_shadow(Shadow {
                        inset: true,
                        y: 1.,
                        color: c.highlight,
                        ..Default::default()
                    })
                    .child(icon(&g::MARK, 30.).color(c.text)),
            ),
        )
        .child(row().w_full().center().child(label(
            "新标签页",
            TextStyle::new(20., 600.).lh(28.),
            c.text,
        )))
        .child(row().w_full().center().pt(4.).pb(18.).child(label(
            "打开网址，或直接输入本机端口。",
            TEXT,
            c.secondary,
        )))
        .child(address)
        .child(
            col()
                .w_full()
                .pt(12.)
                .child(heading(c, "本机开发服务").child(probe))
                .child(ports),
        );
    if !data.history.is_empty() {
        let mut list = row().w_full().flex_wrap().gap(6.);
        for (index, (url, title)) in data.history.iter().take(6).enumerate() {
            let mut link = chip(sid, c, title, url.clone(), false, s.reduce_motion, "recent");
            if !s.reduce_motion {
                link = link.sequence(Sequence::new(APPEAR).delay(index as f64 * 0.03).release())
            }
            list = list.child(link)
        }
        inner = inner.child(
            col()
                .w_full()
                .pt(12.)
                .child(heading(c, "最近访问"))
                .child(list),
        );
    }
    col()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .w_full()
        .clip_soft(0.)
        .child(background(c, width, height))
        .child(
            col()
                .grow(1.)
                .w_full()
                .min_h(0.)
                .shrink()
                .scroll(Default::default())
                .child(space())
                .child(row().w_full().center().child(inner))
                .child(space()),
        )
}
