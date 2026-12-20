//! AddProjectDialog. Keep the path and optional name local until submit.
use super::*;
pub(crate) struct State {
    path: TextEdit,
    name: TextEdit,
    pub error: String,
}
fn pending(s: &Desktop) -> bool {
    s.requests
        .values()
        .any(|r| matches!(r.action, Action::ProjectAdd))
}
pub(super) fn open(s: &mut Desktop, tx: &mut Tx) {
    s.add_project = Some(State {
        path: TextEdit::new(""),
        name: TextEdit::new(""),
        error: String::new(),
    });
    tx.focus_when_shown("project-path", false);
}
pub(crate) fn dismiss(s: &mut Desktop, _: &mut Tx) {
    if !pending(s) {
        s.add_project = None
    }
}
fn submit(s: &mut Desktop, _: &mut Tx) {
    if pending(s) {
        return;
    }
    let Some(form) = &mut s.add_project else {
        return;
    };
    let path = form.path.text.trim();
    if path.is_empty() {
        form.error = "请选择项目文件夹".into();
        return;
    }
    let mut input = json!({"rootPath":path});
    if !form.name.text.trim().is_empty() {
        input["name"] = json!(form.name.text.trim())
    }
    s.command(Action::ProjectAdd, "project.add", input)
}
fn browse(_: &mut Desktop, tx: &mut Tx) {
    tx.open_folder(Default::default(), |s: &mut Desktop, result, _: &mut Tx| {
        if let Some(form) = &mut s.add_project {
            match result {
                Ok(Some(path)) => {
                    form.path = TextEdit::new(path.to_string_lossy().into_owned());
                    form.error.clear()
                }
                Err(e) => form.error = e.to_string(),
                _ => {}
            }
        }
    })
}
pub(super) fn dialog(s: &Desktop, form: &State, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let width = (w - 32.).clamp(200., 512.);
    let field = |path: bool| {
        row()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .px(12.)
            .h(38.)
            .center_y()
            .border(1., p.border)
            .radius(9.)
            .child(
                opencode_ui::style::field(if path { &form.path } else { &form.name }, NAV)
                    .key(if path { "project-path" } else { "project-name" })
                    .single_line()
                    .spellcheck(false)
                    .color(p.text)
                    .selection_style(p.field_selection)
                    .min_w(0.)
                    .shrink()
                    .grow(1.)
                    .placeholder(
                        if path {
                            "项目文件夹路径"
                        } else {
                            "默认使用文件夹名称"
                        },
                        p.faint,
                    )
                    .on_edit(move |s: &mut Desktop| {
                        let form = s.add_project.as_mut().unwrap();
                        if path { &mut form.path } else { &mut form.name }
                    })
                    .on_submit(submit),
            )
    };
    let mut content = col()
        .w_full()
        .gap(8.)
        .padding(20.)
        .child(label("项目路径", NAV, p.text))
        .child(
            row().w_full().gap(8.).center_y().child(field(true)).child(
                button(p, "browse", "浏览", &g::FOLDER_SEARCH, false, browse)
                    .w(78.)
                    .h(38.)
                    .border(1., p.border)
                    .gap(6.)
                    .child(label("浏览", NAV, p.text)),
            ),
        );
    if !form.error.is_empty() {
        content = content.child(label(&form.error, SMALL, p.danger).help(form.error.clone()))
    }
    content = content
        .child(label("项目名称（可选）", NAV, p.text).mt(12.))
        .child(row().w_full().child(field(false)))
        .child(label("添加后将扫描项目中的配置和工具。", SMALL, p.faint).mt(12.));
    let mut save = row()
        .key("confirm-project")
        .role("button")
        .label("添加项目")
        .focusable(true)
        .h(34.)
        .px(16.)
        .center()
        .radius(8.)
        .fill(p.text)
        .child(label(
            if pending(s) {
                "添加中…"
            } else {
                "添加项目"
            },
            NAV,
            p.bg_base,
        ));
    if !pending(s) {
        save = save.on_press(submit)
    }
    let card = col()
        .key("add-project-dialog")
        .role("dialog")
        .label("添加项目")
        .w(width)
        .radius(16.)
        .fill(p.layer1)
        .border(1., p.border)
        .absolute((w - width) * 0.5, ((h - 352.) * 0.5).max(8.))
        .box_shadow(shadow(p, 18., 50., 0.2, 0.5))
        .child(
            row()
                .w_full()
                .px(20.)
                .center_y()
                .h(52.)
                .child(label("添加项目", TITLE, p.text))
                .child(space())
                .child(button(p, "close-add", "关闭", &g::X, false, dismiss)),
        )
        .child(rune::hairline(p.border_muted).w_full())
        .child(scroller("add-project-scroll").build::<Desktop>(
            p,
            col().w_full().max_h((h - 144.).max(60.)).shrink(),
            content,
        ))
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.)
                .h(62.)
                .px(20.)
                .child(space())
                .child(
                    row()
                        .role("button")
                        .label("取消")
                        .focusable(true)
                        .h(34.)
                        .px(14.)
                        .center()
                        .hover(p.hover)
                        .radius(8.)
                        .child(label("取消", NAV, p.muted))
                        .on_press(dismiss),
                )
                .child(save),
        )
        .modal_tx(true, dismiss)
        .transition(opencode_ui::dialog::transition());
    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(dismiss),
        card,
    ]
}
