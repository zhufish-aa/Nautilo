use super::*;

pub fn search(s: &mut Desktop, tx: &mut Tx) {
    s.narrow_sidebar = false;
    s.picker = None;
    s.searching = true;
    s.search_cursor = 0;
    tx.focus("session-search", false);
    tx.animated();
}
fn dismiss(s: &mut Desktop, tx: &mut Tx) {
    s.searching = false;
    s.search = TextEdit::new("");
    s.search_cursor = 0;
    tx.animated();
}

struct Hit<'a> {
    id: &'a str,
    title: &'a str,
    detail: &'a str,
    project: bool,
}
fn results(s: &Desktop) -> Vec<Hit<'_>> {
    let query = s.search.text.trim().to_lowercase();
    let mut matches = Vec::new();
    let mut projects = Vec::new();
    for p in items(&s.catalog["projects"]) {
        let name = str_at(p, "name");
        let all = query.is_empty() || name.to_lowercase().contains(&query);
        if all {
            projects.push(Hit {
                id: str_at(p, "id"),
                title: name,
                detail: str_at(p, "rootPath"),
                project: true,
            });
        }
        for entry in items(&p["sessions"]) {
            let title = str_at(entry, "title");
            if all || title.to_lowercase().contains(&query) {
                matches.push(Hit {
                    id: str_at(entry, "id"),
                    title: if title.trim().is_empty() {
                        "新会话"
                    } else {
                        title
                    },
                    detail: name,
                    project: false,
                });
            }
        }
    }
    matches.extend(projects);
    matches
}
fn open(s: &mut Desktop, id: String, project: bool, tx: &mut Tx) {
    dismiss(s, tx);
    if project {
        s.navigate("project", &id)
    } else {
        s.select(id)
    }
}
fn submit(s: &mut Desktop, tx: &mut Tx) {
    let hits = results(s);
    if let Some(hit) = hits.get(s.search_cursor).or_else(|| hits.first()) {
        open(s, hit.id.to_owned(), hit.project, tx);
    }
}
fn step(s: &mut Desktop, down: bool, tx: &mut Tx) {
    let count = results(s).len();
    if count == 0 {
        return;
    }
    s.search_cursor = if down {
        (s.search_cursor + 1) % count
    } else {
        (s.search_cursor + count - 1) % count
    };
    tx.scroll_into_view(format!("hit-{}", s.search_cursor));
}
pub(super) fn dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let hits = results(s);
    let field = panel_chrome::filter_field(
        p,
        "session-search",
        &s.search,
        "session-search-field",
        "搜索标题或项目",
        |s: &mut Desktop| {
            s.search_cursor = 0;
            &mut s.search
        },
        submit,
        |s, tx| {
            s.search = TextEdit::new("");
            s.search_cursor = 0;
            tx.focus("session-search", false)
        },
        false,
        |s, ev, tx| {
            match ev.key {
                Key::Escape => dismiss(s, tx),
                Key::Up => step(s, false, tx),
                Key::Down => step(s, true, tx),
                _ => return false,
            }
            true
        },
    );
    let mut list = col().w_full().gap(4.);
    if hits.is_empty() {
        list = list.child(section(p, "没有匹配的会话或项目"))
    }
    for (i, hit) in hits.iter().enumerate() {
        let id = hit.id.to_owned();
        let project = hit.project;
        list = list.child(
            compact_option_row(
                p,
                format!("hit-{i}"),
                hit.title.to_owned(),
                s.search_cursor == i,
                10.,
            )
            .h(56.)
            .radius(9.)
            .hover(p.hover)
            .child(
                icon(
                    if project {
                        &g::FOLDER
                    } else {
                        &g::MESSAGE_SQUARE
                    },
                    16.,
                )
                .color(p.faint),
            )
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .gap(3.)
                    .child(label(hit.title, NAV, p.text))
                    .child(label(hit.detail, SMALL, p.faint)),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| open(s, id.clone(), project, tx)),
        );
    }
    let width = (w - 40.).clamp(180., 660.);
    let height = (h * 0.45).min((hits.len().max(1) * 60) as f32).max(48.);
    let scroll = opencode_ui::dialog::compact_listbox_scroll::<Desktop>(
        "search-results",
        "项目与会话",
        p,
        height,
        list,
    );
    let sheet = col()
        .key("search-dialog")
        .role("dialog")
        .label("搜索")
        .w(width)
        .gap(12.)
        .padding(18.)
        .absolute((w - width) * 0.5, ((h - height - 152.) * 0.42).max(34.))
        .fill(p.layer1)
        .radius(16.)
        .border(1., p.border)
        .box_shadow(shadow(p, 15., 42., 0.16, 0.42))
        .child(
            row()
                .w_full()
                .center_y()
                .child(label("搜索", TITLE, p.text))
                .child(space())
                .child(button(p, "dismiss-search", "关闭", &g::X, false, dismiss)),
        )
        .child(field)
        .child(scroll)
        .child(label("↑ ↓ 选择　 Enter 打开　 Esc 关闭", SMALL, p.faint))
        .sequence(Sequence::new(motion::ACTIVE).release())
        .modal_tx(true, dismiss);
    [
        el().key("search-shade")
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .fill(p.scrim)
            .transition(opencode_ui::dialog::scrim_transition()),
        sheet,
    ]
}

#[test]
fn search_selects_the_highlighted_session_and_keeps_the_rail_collapsed() {
    let mut s = Desktop::from_initial(
        json!({"catalog":{"projects":[
        {"name":"Nautilo","id":"p","sessions":[{"id":"s","title":"A"},{"id":"two","title":"B"}]}]}}),
        true,
    );
    s.sidebar = false;
    let mut tx = Tx::default();
    search(&mut s, &mut tx);
    s.search = TextEdit::new("NAUTI");
    assert_eq!(results(&s).len(), 3);
    step(&mut s, true, &mut tx);
    submit(&mut s, &mut tx);
    assert!(!s.searching && !s.sidebar);
    assert_eq!(s.session, "two");
    assert!(s.search.text.is_empty());
}
