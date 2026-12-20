//! Small native primitives shared by the two full-page workspaces.
use super::*;
pub(super) fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh((size * 1.5).round())
}
pub(super) fn pair(p: &Pal, light: u32, dark: u32) -> Color {
    Color::srgb(if p.dark { dark } else { light })
}
pub(super) fn action(
    p: &Pal,
    key: &str,
    title: &str,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    tactile(row())
        .key(key.to_string())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .center_y()
        .gap(6.)
        .h(30.)
        .px(8.)
        .radius(8.)
        .hover(p.hover)
        .press(p.pressed)
        .on_press(f)
}
pub(super) fn tool(
    p: &Pal,
    key: &str,
    name: &str,
    glyph: &'static Icon,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    action(p, key, name, f)
        .px(0.)
        .size(30., 30.)
        .center()
        .help(name.to_string())
        .child(icon(glyph, 15.).color(p.muted))
}
pub(super) fn chip(
    p: &Pal,
    key: &str,
    title: &str,
    glyph: Option<&'static Icon>,
    on: bool,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let ink = if on { p.info } else { p.muted };
    action(p, key, title, f)
        .fill(if on {
            p.info.alpha(0.09)
        } else {
            p.hover.alpha(0.)
        })
        .children(glyph.map(|i| icon(i, 14.).color(ink)))
        .child(label(title, SMALL, ink))
}
pub(super) fn primary(
    p: &Pal,
    key: &str,
    title: &str,
    glyph: Option<&'static Icon>,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    action(p, key, title, f)
        .px(12.)
        .fill(p.info)
        .hover(p.info.alpha(0.86))
        .children(glyph.map(|i| icon(i, 14.).color(Color::WHITE)))
        .child(label(title, font(12., 550.), Color::WHITE))
}
pub(super) fn scrim(f: impl Fn(&mut Desktop, &mut Tx) + 'static) -> El {
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.)).on_press(f)
}
pub(super) fn pop(p: &Pal, key: &str, w: f32) -> El {
    col()
        .key(key.to_string())
        .w(w)
        .padding(5.)
        .radius(12.)
        .border(1., p.border)
        .fill(pair(p, 0xffffff, 0x1e212b))
        .box_shadow(shadow(p, 10., 30., 0.14, 0.45))
}
pub(super) fn scroll(p: &Pal, key: &str, content: El) -> El {
    scroller(key.to_owned())
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(p, col().grow(1.).min_h(0.).h(0.).w_full(), content)
}
pub(super) fn show(active: bool, el: El) -> El {
    if active { el } else { el.opacity(0.43).inert() }
}
pub(super) fn time(at: &str, fmt: &str) -> String {
    at.parse()
        .ok()
        .map(|t| crate::settings_api::local_time(t).format(fmt).to_string())
        .unwrap_or_default()
}
pub(super) fn back(p: &Pal, narrow: bool) -> Option<El> {
    narrow.then(|| {
        tool(
            p,
            "show-sidebar",
            "展开侧栏",
            &g::PANEL_LEFT_OPEN,
            |s, _| s.narrow_sidebar = true,
        )
    })
}
pub(super) fn appear(s: &Desktop, node: El) -> El {
    if s.reduce_motion {
        node
    } else {
        node.sequence(Sequence::new(motion::ENTER).release())
    }
}
