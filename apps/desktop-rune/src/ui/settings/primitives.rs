//! Reusable controls matching the original settings primitives.
use super::*;

pub(super) fn popover(
    p: &Pal,
    (w, h): (f32, f32),
    anchor: &str,
    width: f32,
    estimate: f32,
    body: El,
    dismiss: fn(&mut Desktop, &mut Tx),
) -> Vec<El> {
    let [x, y, r, b] = rune::memo::layout(anchor).unwrap_or([w * 0.5, h * 0.5, 20., 20.]);
    let width = width.min(w - 16.);
    let left = (x + r - width).clamp(8., (w - width - 8.).max(8.));
    let below = h - y - b - 12.;
    let up = below < estimate && y > below;
    let panel = col()
        .key(format!("pref-popover-{anchor}"))
        .motion(Spring::NONE)
        .w(width)
        .padding(13.)
        .radius(9.)
        .fill(p.layer1)
        .border(1., p.border)
        .box_shadow(shadow(p, 8., 24., 0.13, 0.38))
        .modal_tx(true, dismiss)
        .child(body);
    vec![
        el().key(format!("pref-dismiss-{anchor}"))
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(dismiss),
        if up {
            panel.pin(Some(left), None, None, Some((h - y + 5.).max(8.)))
        } else {
            panel.absolute(left, (y + b + 5.).max(8.))
        },
    ]
}
pub(super) fn ghost(
    p: &Pal,
    k: &str,
    title: &str,
    ic: Option<&'static Icon>,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut b = row()
        .key(format!("pref-{k}"))
        .focusable(true)
        .role("button")
        .label(title.to_owned())
        .h(30.)
        .px(7.)
        .gap(4.)
        .radius(7.)
        .center()
        .hover(p.hover)
        .motion(Spring::NONE)
        .press_scale(0.98);
    if let Some(glyph) = ic {
        b = b.child(button_icon(glyph, 14., p.muted))
    }
    if !title.is_empty() {
        b = b.child(label(title, SMALL, p.muted))
    }
    b.on_press(f)
}
pub(super) fn button_icon(glyph: &'static Icon, size: f32, ink: Color) -> El {
    let node = icon(glyph, size).color(ink);
    if std::ptr::eq(glyph, &g::LOADER_CIRCLE) {
        node.looping(rune::LoopSpec::rotation(0.9))
    } else {
        node
    }
}
pub(super) fn icbutton(
    p: &Pal,
    k: &str,
    title: &str,
    ic: &'static Icon,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    row()
        .key(format!("pref-{k}"))
        .role("button")
        .label(title.to_owned())
        .help(title.to_owned())
        .focusable(true)
        .size(28., 28.)
        .radius(6.)
        .center()
        .motion(Spring::NONE)
        .hover(p.hover)
        .press_scale(0.96)
        .child(button_icon(ic, 15., p.muted))
        .on_press(f)
}
pub(super) fn checkmark(p: &Pal, on: bool) -> El {
    let mut box_el = el()
        .size(14., 14.)
        .radius(3.)
        .border(1., if on { p.info } else { p.border })
        .center();
    if on {
        box_el = box_el
            .fill(p.info)
            .child(icon(&g::CHECK, 12.).color(Color::WHITE))
    }
    box_el
}
pub(super) fn muted(text_value: &str, p: &Pal) -> El {
    text(text_value.to_string())
        .w_full()
        .font(SMALL)
        .color(p.faint)
        .wrap()
}
pub(super) fn tag(name: &str, c: Color) -> El {
    row()
        .center_y()
        .px(6.)
        .py(2.)
        .radius(5.)
        .fill(c.alpha(0.10))
        .child(label(name, settings_font(11., 450.).lh(15.), c))
}
pub(super) fn subdued(p: &Pal, k: &str, title: &str, desc: &str, control: El, px: f32) -> El {
    let mut copy =
        col()
            .w_full()
            .gap(2.)
            .child(label(title, settings_font(13., 550.).lh(19.), p.text));
    if !desc.is_empty() {
        copy = copy.child(
            text(desc.to_owned())
                .w_full()
                .wrap()
                .font(settings_font(11.5, 450.).lh(17.))
                .color(p.faint),
        )
    }
    row()
        .key(format!("line-{k}"))
        .w_full()
        .center_y()
        .gap(12.)
        .px(px)
        .py(10.)
        .child(flex(copy))
        .child(control)
}
pub(super) fn avatar(s: &Desktop, p: &Pal, id: &str, size: f32, inner: f32) -> El {
    let id = match id {
        "custom" => "custom-cli",
        "claude" => "claude-code",
        "kimi" => "kimi-code",
        "deepseek-harness" => "deepseek",
        "command" | "command-code" => "commandcode",
        x => x,
    };
    let surface = if p.dark && id == "codex" {
        Color::WHITE
    } else {
        p.layer1
    };
    let mark = if let Some(image) = s.logos.get(id) {
        el().size(inner, inner)
            .pixels_fit(image.pixels(), rune::SurfaceFit::Fit)
    } else {
        icon(
            if id == "custom-cli" {
                &g::SQUARE_TERMINAL
            } else {
                &g::BOX
            },
            inner,
        )
        .color(p.muted)
    };
    row()
        .size(size, size)
        .radius((size * 0.27).round())
        .center()
        .border(1., p.border_muted)
        .fill(surface)
        .child(mark)
}
pub(super) fn identity(p: &Pal, name: &str, size: f32) -> El {
    let parts = name
        .trim()
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let letters = if parts.len() > 1 {
        parts
            .iter()
            .filter_map(|s| s.chars().next())
            .take(2)
            .collect::<String>()
    } else {
        name.chars().take(2).collect::<String>()
    };
    let color = p.info;
    row()
        .size(size, size)
        .center()
        .radius((size * 0.27).round())
        .fill(color.alpha(0.09))
        .child(label(
            &letters.to_uppercase(),
            settings_font(size * 0.37, 600.),
            color,
        ))
}
pub(super) fn underline(
    p: &Pal,
    group: &str,
    k: &str,
    name: &str,
    count: Option<usize>,
    active: bool,
    c: Color,
    f: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    let mut tab = row()
        .key(format!("pref-{group}-{k}"))
        .focusable(true)
        .role("tab")
        .checked(active)
        .tab_index(if group == "editor" && !active { -1 } else { 0 })
        .label(name.to_owned())
        .motion(Spring::NONE)
        .px(1.)
        .pt(4.)
        .pb(7.)
        .h(36.)
        .gap(7.)
        .center_y()
        .child(label(name, REGULAR, if active { p.text } else { p.faint }));
    if let Some(n) = count {
        tab = tab.child(label(
            &n.to_string(),
            settings_font(11.5, 450.).lh(17.),
            if active { p.text } else { p.faint },
        ))
    }
    if active {
        tab = tab.child(
            el().key(format!("underline-{group}-{k}"))
                .pin(Some(0.), None, Some(0.), Some(0.))
                .h(2.)
                .fill(c)
                .matched(format!("settings-tab-{group}"))
                .matched_in_place()
                .matched_motion(ease(0.18)),
        )
    }
    tab.on_press(f)
}
pub(super) fn scroll(p: &Pal, key: &str, cap: f32, content: El) -> El {
    scroller(key)
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(
            p,
            col().w_full().max_h(cap.max(64.)).min_h(0.).shrink(),
            content,
        )
}
/// Shrink with the available height, but let short forms keep their natural size.
pub(super) fn scroll_fit(p: &Pal, key: &str, content: El) -> El {
    scroller(key)
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(p, col().w_full().min_h(0.).shrink(), content)
}
pub(super) fn scroll_remaining(p: &Pal, key: &str, content: El) -> El {
    scroller(key)
        .bar(opencode_ui::scroller::Bar::MenuScroll)
        .build::<Desktop>(p, col().w_full().h(0.).min_h(0.).grow(1.), content)
}
pub(super) fn dialog(
    s: &Desktop,
    p: &Pal,
    size: (f32, f32),
    width: f32,
    key: &str,
    title: &str,
    desc: &str,
    body: El,
    footer: El,
    dismiss: fn(&mut Desktop, &mut Tx),
) -> Vec<El> {
    let (w, h) = size;
    let full = width.min(w - 32.);
    let cap = (h - 86.).max(245.);
    let inset = if key == "harness" { 22. } else { 20. };
    let mut titles =
        col()
            .w_full()
            .gap(4.)
            .child(label(title, settings_font(15., 600.).lh(22.), p.text));
    if !desc.is_empty() {
        titles = titles.child(muted(desc, p))
    }
    let header = row()
        .w_full()
        .px(inset)
        .py(14.)
        .center_y()
        .gap(10.)
        .child(flex(titles))
        .child(icbutton(
            p,
            "close-dialog",
            s.settings.title("关闭", "Close"),
            &g::X,
            dismiss,
        ));
    let mut section = col()
        .w_full()
        .px(inset)
        .py(if key == "harness" { 18. } else { 20. })
        .gap(10.)
        .child(body);
    if !s.settings.error.is_empty() && !(key == "import" && s.settings.page == "accounts") {
        section = section.child(
            text(s.settings.error.clone())
                .w_full()
                .wrap()
                .font(NAV)
                .color(p.danger),
        )
    }
    let mut modal = col()
        .key(format!("pref-dialog-{key}"))
        .w(full)
        .max_h(cap)
        .min_h(0.)
        .radius(if key == "harness" { 17. } else { 14. })
        .clip_soft(0.)
        .border(1., p.border_muted)
        .fill(p.layer1)
        .box_shadow(shadow(p, 16., 55., 0.23, 0.50))
        .motion(Spring::NONE)
        .modal_tx(true, dismiss)
        .child(header)
        .child(rule(p))
        .child(scroll(
            p,
            &format!("dialog-scroll-{key}"),
            cap - if desc.is_empty() { 120. } else { 142. },
            section,
        ))
        .child(rule(p))
        .child(
            row()
                .w_full()
                .px(inset)
                .py(if key == "harness" { 12. } else { 14. })
                .center_y()
                .gap(10.)
                .child(footer),
        );
    if !s.reduce_motion {
        modal = modal.sequence(Sequence::new(motion::ACTIVE).release())
    }
    vec![
        el().key(format!("pref-overlay-{key}"))
            .pin(Some(0.), Some(30.), Some(0.), Some(0.))
            .fill(Color::BLACK.alpha(if p.dark { 0.48 } else { 0.22 }))
            .center()
            .on_press(dismiss)
            .child(modal),
    ]
}
pub(super) fn confirm(
    s: &Desktop,
    p: &Pal,
    size: (f32, f32),
    k: &str,
    title: &str,
    desc: &str,
    no: &str,
    yes: &str,
    dismiss: fn(&mut Desktop, &mut Tx),
    submit: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> Vec<El> {
    let actions = row()
        .w_full()
        .gap(10.)
        .center_y()
        .child(space())
        .child(btn(p, "decline", no, None, false, dismiss))
        .child(btn(p, "confirm", yes, None, true, submit));
    dialog(
        s,
        p,
        size,
        460.,
        k,
        title,
        "",
        text(desc.to_owned())
            .font(REGULAR)
            .w_full()
            .wrap()
            .color(p.muted),
        actions,
        dismiss,
    )
}
