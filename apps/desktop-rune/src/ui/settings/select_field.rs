//! Native SelectField, matching the shared component and Select.css.
use super::*;
use std::rc::Rc;

type Choice = (String, String);
type Hint = (String, bool);
pub(super) struct Menu {
    key: String,
    choices: Vec<Choice>,
    details: Vec<Hint>,
    selected: Option<usize>,
    cursor: usize,
    natural_width: f32,
    search: String,
    search_at: f64,
    change: Rc<dyn Fn(&mut Desktop, String)>,
}

impl Menu {
    pub(super) fn open(&self, key: &str) -> bool {
        self.key == key
    }
    fn enabled(&self, i: usize) -> bool {
        self.choices.get(i).is_some() && !self.details.get(i).is_some_and(|v| v.1)
    }
    pub(super) fn show(
        s: &mut Desktop,
        tx: &mut Tx,
        key: &str,
        choices: &[Choice],
        details: &[Hint],
        selected: Option<usize>,
        change: Rc<dyn Fn(&mut Desktop, String)>,
    ) {
        if choices.is_empty() {
            return;
        }
        // Measure once while opening. Long provider names never widen the parent field.
        let natural_width = choices
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let title = rune::text::measure(name, &[], NAV, None).0;
                let hint = details
                    .get(i)
                    .filter(|d| !d.0.is_empty())
                    .map_or(0., |d| rune::text::measure(&d.0, &[], META, None).0);
                title.max(hint) + 49.
            })
            .fold(0., f32::max)
            .ceil()
            .min(360.);
        let mut menu = Self {
            key: key.into(),
            choices: choices.to_vec(),
            details: details.to_vec(),
            selected,
            cursor: 0,
            natural_width,
            search: String::new(),
            search_at: 0.,
            change,
        };
        menu.cursor = selected
            .filter(|i| menu.enabled(*i))
            .or_else(|| (0..choices.len()).find(|&i| menu.enabled(i)))
            .unwrap_or_default();
        tx.scroll_into_view(format!("pref-choice-{}", menu.cursor));
        s.settings.menu = Some(menu);
        tx.animated()
    }
    fn target(&self) -> String {
        self.key
            .strip_prefix("pref-combo-")
            .map(|k| format!("pref-expand-{k}"))
            .unwrap_or_else(|| self.key.clone())
    }
    pub(super) fn dismiss(s: &mut Desktop, tx: &mut Tx) {
        if let Some(menu) = s.settings.menu.take() {
            tx.focus(menu.target(), false);
            tx.animated()
        }
    }
    fn choose(s: &mut Desktop, tx: &mut Tx, i: usize) {
        if !s.settings.menu.as_ref().is_some_and(|m| m.enabled(i)) {
            return;
        }
        if let Some(menu) = s.settings.menu.take() {
            tx.focus(menu.target(), false);
            tx.animated();
            if menu.selected != Some(i) {
                (menu.change)(s, menu.choices[i].0.clone())
            }
        }
    }
    pub(super) fn key_event(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(m) = s.settings.menu.as_mut() else {
            return false;
        };
        let n = m.choices.len();
        let here = m.cursor;
        let next = match &ev.key {
            Key::Escape => {
                Self::dismiss(s, tx);
                return true;
            }
            Key::Tab => return true,
            Key::Up => (0..here).rev().find(|&i| m.enabled(i)),
            Key::Down => (here + 1..n).find(|&i| m.enabled(i)),
            Key::Home => (0..n).find(|&i| m.enabled(i)),
            Key::End => (0..n).rev().find(|&i| m.enabled(i)),
            Key::Enter => {
                Self::choose(s, tx, here);
                return true;
            }
            Key::Text(t) if !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !t.is_empty() => {
                if s.clock - m.search_at > 1. {
                    m.search.clear()
                }
                if t == " " && m.search.is_empty() {
                    Self::choose(s, tx, here);
                    return true;
                }
                let prefix = t.to_lowercase();
                if m.search != prefix {
                    m.search.push_str(&prefix)
                }
                m.search_at = s.clock;
                let skip = usize::from(m.search == prefix);
                (0..n)
                    .map(|d| (here + skip + d) % n)
                    .find(|&i| m.enabled(i) && m.choices[i].1.to_lowercase().starts_with(&m.search))
            }
            _ => return false,
        };
        if let Some(i) = next {
            m.cursor = i;
            tx.scroll_into_view(format!("pref-choice-{i}"));
        }
        true
    }
}

pub(super) fn select(
    m: &State,
    p: &Pal,
    key: &str,
    value: &str,
    placeholder: &str,
    opts: Vec<Choice>,
    change: impl Fn(&mut Desktop, String) + 'static,
) -> El {
    select_with(m, p, key, value, placeholder, opts, vec![], change)
}
pub(super) fn select_with(
    m: &State,
    p: &Pal,
    key: &str,
    value: &str,
    placeholder: &str,
    opts: Vec<Choice>,
    details: Vec<Hint>,
    change: impl Fn(&mut Desktop, String) + 'static,
) -> El {
    let key = format!("pref-{key}");
    let open = m.menu.as_ref().is_some_and(|menu| menu.open(&key));
    let current = opts.iter().position(|x| x.0 == value);
    let title = current.map(|i| opts[i].1.as_str()).unwrap_or(placeholder);
    let pref = matches!(m.page, "general" | "assistant");
    let field_label = match key.as_str() {
        "pref-connection" if m.page == "assistant" => {
            m.title("账号或 API 连接", "Account or API connection")
        }
        "pref-assistant-model" => m.title("模型", "Model"),
        "pref-effort" if m.page == "assistant" => m.title("推理强度", "Reasoning effort"),
        "pref-language" => m.title("语言", "Language"),
        "pref-copy-from" => m.title("从 Harness 复制", "Copy from Harness"),
        _ => title,
    };
    let b = row()
        .key(key.clone())
        .role("combobox")
        .label(field_label.to_string())
        .expanded(open)
        .focusable(!opts.is_empty())
        .w_full()
        .h(34.)
        .px(if pref { 11. } else { 10. })
        .radius(8.)
        .center_y()
        .gap(7.)
        .border(
            1.,
            if pref {
                p.border_muted
            } else if open {
                p.info.alpha(0.48)
            } else {
                p.border
            },
        )
        .fill(p.layer1)
        .child(flex(
            label(title, NAV, if current.is_some() { p.text } else { p.faint })
                .help(title.to_string()),
        ))
        .child(
            icon(&g::CHEVRON_DOWN, 14.)
                .color(if open { p.text } else { p.faint })
                .rotate(if open { std::f32::consts::PI } else { 0. })
                .rotate_motion(ui_curve(0.17)),
        );
    if opts.is_empty() {
        return b.disabled(true).opacity(0.45);
    }
    let change: Rc<dyn Fn(&mut Desktop, String)> = Rc::new(change);
    let show = Rc::new(move |s: &mut Desktop, tx: &mut Tx| {
        Menu::show(s, tx, &key, &opts, &details, current, change.clone())
    });
    let press = show.clone();
    b.hover_border(if pref {
        p.border_muted
    } else {
        p.info.alpha(0.5)
    })
    .on_press(move |s: &mut Desktop, tx: &mut Tx| press(s, tx))
    .on_key(move |s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx| {
        if s.settings.menu.is_some() {
            return Menu::key_event(s, ev, tx);
        }
        if matches!(ev.key, Key::Up | Key::Down | Key::Enter)
            || matches!(&ev.key,Key::Text(t) if t==" ")
        {
            show(s, tx);
            return true;
        }
        false
    })
}
pub(super) fn options(rows: &[(&str, &str)]) -> Vec<Choice> {
    rows.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

pub(super) fn menu(s: &Desktop, p: &Pal, (w, h): (f32, f32), m: &Menu) -> [El; 2] {
    let [x, y, width, height] = rune::memo::layout(&m.key).unwrap_or([w / 2., h / 2., 160., 34.]);
    let ww = width.max(m.natural_width).min((w - 20.).max(1.));
    let left = x.clamp(10., (w - ww - 10.).max(10.));
    let below = h - y - height - 16.;
    let top = y - 16.;
    let desired = (10.
        + 32. * m.choices.len() as f32
        + 13.6 * m.details.iter().filter(|v| !v.0.is_empty()).count() as f32)
        .min(288.);
    let above = below < desired && top > below;
    let cap = (if above { top } else { below }).clamp(32., 288.);
    let mut list = col().padding(4.).w_full();
    for (i, (_, name)) in m.choices.iter().enumerate() {
        let hint = m.details.get(i).map(|d| d.0.as_str()).unwrap_or_default();
        let selected = m.selected == Some(i);
        let disabled = !m.enabled(i);
        let highlighted = m.cursor == i && !disabled;
        let mut copy = col().w_full().child(
            label(
                name,
                settings_font(13., if selected { 550. } else { 500. }).lh(18.2),
                p.text,
            )
            .help(name.to_string()),
        );
        if !hint.is_empty() {
            copy = copy.child(
                label(hint, settings_font(11., 500.).lh(15.4), p.faint).help(hint.to_owned()),
            )
        }
        let mut b = row()
            .key(format!("pref-choice-{i}"))
            .role("option")
            .checked(selected)
            .label(name.to_string())
            .disabled(disabled)
            .w_full()
            .min_h(32.)
            .py(6.)
            .radius(6.)
            .pl(9.)
            .pr(9.)
            .gap(7.)
            .center_y()
            .child(flex(copy))
            .child(if selected {
                icon(&g::CHECK, 14.).color(p.info)
            } else {
                el().w(14.)
            });
        if selected {
            b = b.fill(p.info.alpha(if highlighted { 0.15 } else { 0.09 }))
        } else if highlighted {
            b = b.fill(if p.dark {
                Color::srgb(0x1d1d1d)
            } else {
                Color::srgb(0xf7f7f7)
            })
        }
        if disabled {
            b = b.opacity(0.45)
        } else {
            b = b
                .on_hover_change(move |s: &mut Desktop, inside, _: &mut Tx| {
                    if inside
                        && let Some(open) = s.settings.menu.as_mut()
                        && open.enabled(i)
                    {
                        open.cursor = i;
                        open.search.clear()
                    }
                })
                .on_press(move |s: &mut Desktop, tx: &mut Tx| Menu::choose(s, tx, i))
        }
        list = list.child(b)
    }
    let mut popup = col()
        .key("pref-popup")
        .role("listbox")
        .w(ww)
        .max_h(cap)
        .clip_soft(0.)
        .radius(10.)
        .fill(p.layer1)
        .border(1., p.border)
        .border_layout()
        .box_shadow(Shadow {
            y: 10.,
            blur: 30.,
            color: Color::BLACK.alpha(0.15),
            ..Default::default()
        })
        .box_shadow(Shadow {
            y: 2.,
            blur: 6.,
            color: Color::BLACK.alpha(0.06),
            ..Default::default()
        })
        .modal_tx(true, Menu::dismiss)
        .child(scroller("pref-choice-scroll").build::<Desktop>(
            p,
            col().w_full().max_h(cap - 2.).shrink().min_h(0.),
            list,
        ));
    popup = if above {
        popup.pin(Some(left), None, None, Some(h - y + 6.))
    } else {
        popup.absolute(left, y + height + 6.)
    };
    if !s.reduce_motion {
        let anchor = rune::Vec2::new(0.5, if above { 1. } else { 0. });
        let transition = rune::Transition::scale_anchor(0.98, anchor)
            .combined(rune::Transition::offset(0., if above { 5. } else { -5. }));
        popup = popup.transition(transition).transition_motion(
            ui_curve(0.18),
            rune::Curve::tween(0.14, rune::Easing::EASE_IN),
        );
    }
    [
        el().key("pref-dismiss")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .on_press(Menu::dismiss),
        popup,
    ]
}

#[cfg(test)]
#[test]
fn settings_dropdown_keyboard() {
    rune::ensure_el_hooks();
    let mut s = Desktop::from_initial(json!({}), true);
    let show = |s: &mut Desktop| {
        Menu::show(
            s,
            &mut Tx::default(),
            "pref-dropdown-test",
            &options(&[("a", "Alpha"), ("b", "Beta"), ("c", "Gamma")]),
            &[(String::new(), false), (String::new(), true)],
            Some(0),
            Rc::new(|s, id| s.settings.selected = id),
        )
    };
    let press = |s: &mut Desktop, key| {
        assert!(super::on_key(
            s,
            &KeyEvent {
                key,
                mods: Default::default()
            },
            &mut Tx::default()
        ));
    };
    show(&mut s);
    press(&mut s, Key::Down);
    assert_eq!(s.settings.menu.as_ref().unwrap().cursor, 2);
    press(&mut s, Key::Home);
    assert_eq!(s.settings.menu.as_ref().unwrap().cursor, 0);
    press(&mut s, Key::Text("g".into()));
    press(&mut s, Key::Enter);
    assert_eq!(s.settings.selected, "c");
    assert!(s.settings.menu.is_none());
    show(&mut s);
    press(&mut s, Key::Escape);
    assert!(s.settings.menu.is_none());
    assert_eq!(s.settings.selected, "c");
}
