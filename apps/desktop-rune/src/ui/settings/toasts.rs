//! Native counterpart of components/ui/Toaster.tsx and stores/toast.ts.
use super::*;

#[derive(Default)]
pub(super) struct Toasts {
    serial: u64,
    visible: Vec<Notice>,
    pending: Option<(Tone, String)>,
}
struct Notice {
    id: u64,
    until: f64,
    tone: Tone,
    message: String,
}
#[derive(Clone, Copy)]
pub(super) enum Tone {
    Success,
    Error,
    Info,
}

pub(super) fn push(s: &mut Desktop, tone: Tone, message: impl Into<String>) {
    let message = message.into();
    if message.is_empty() {
        return;
    }
    let toasts = &mut s.settings.toasts;
    toasts.serial += 1;
    if toasts.visible.len() >= 4 {
        toasts.visible.remove(0);
    }
    toasts.visible.push(Notice {
        id: toasts.serial,
        until: s.clock + 3.6,
        tone,
        message,
    });
}
pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let queue = &mut s.settings.toasts.visible;
    if queue.is_empty() {
        return false;
    }
    let before = queue.len();
    queue.retain(|v| v.until > now);
    if let Some(first) = queue.first() {
        tx.wake_at(first.until)
    }
    queue.len() != before
}
// Keep just the message while saving. Never retain credentials or a submitted profile.
pub(super) fn prepare(m: &mut State, action: &str, payload: &Value) {
    let t = |a, b| m.title(a, b);
    let name = str_at(payload, "name");
    let old = str_at(&m.draft, "name");
    use Tone::*;
    m.toasts.pending = match (m.page, action) {
        ("assistant", "save") => Some((
            Success,
            t("助手设置已保存", "Assistant settings saved").into(),
        )),
        ("accounts", "save") if m.account.modal != "add" => {
            Some((Success, t("连接已保存", "Connection saved").into()))
        }
        ("agents", "save") => Some((Success, t("Harness 已保存", "Harness saved").into())),
        ("permissions", "save") => Some((
            Success,
            if m.english() {
                format!("Policy “{name}” saved")
            } else {
                format!("权限策略「{name}」已保存")
            },
        )),
        ("skills" | "mcp", "save") => Some((
            Success,
            if m.english() {
                format!("“{name}” saved")
            } else {
                format!("「{name}」已保存")
            },
        )),
        ("skills" | "mcp", "delete") => Some((
            Success,
            if m.english() {
                format!("“{old}” deleted")
            } else {
                format!("「{old}」已删除")
            },
        )),
        ("teams", "delete") => Some((
            Info,
            if m.english() {
                format!("Team “{old}” deleted")
            } else {
                format!("团队「{old}」已删除")
            },
        )),
        ("teams", "save") if m.team.modal == "member" => {
            teams::member_feedback(m, payload).map(|v| (Success, v))
        }
        ("plugins", "delete") => Some((Success, t("插件已卸载", "Plugin uninstalled").into())),
        ("advanced", "recover") => Some((
            Success,
            t("恢复任务已提交给 Core", "Recovery was submitted to Core").into(),
        )),
        _ => None,
    };
}
pub(super) fn complete(s: &mut Desktop, op: &str, data: &Value) {
    let m = &mut s.settings;
    let feedback = match op {
        "export" => {
            let path = first(data, &["path", "filePath"]);
            Some((
                Tone::Success,
                if m.english() {
                    format!("Redacted diagnostics exported to {path}")
                } else {
                    format!("脱敏诊断包已导出 {path}")
                },
            ))
        }
        "install" if m.page == "plugins" => {
            let row = &data["installed"];
            let title = str_at(&row["manifest"]["descriptor"], "name");
            let title = if title.is_empty() {
                str_at(row, "id")
            } else {
                title
            };
            if row["status"] == "error" {
                Some((
                    Tone::Error,
                    row["error"]
                        .as_str()
                        .unwrap_or(m.title("插件加载失败", "Plugin loading failed"))
                        .to_owned(),
                ))
            } else {
                Some((
                    Tone::Success,
                    if m.english() {
                        format!("Plugin “{title}” installed")
                    } else {
                        format!("插件「{title}」已安装")
                    },
                ))
            }
        }
        "capImport" => {
            let results = items(&data["report"]["results"]);
            let n = |key: &str| results.iter().filter(|r| r["status"] == key).count();
            let (a, b, c) = (n("created"), n("updated"), n("skipped"));
            Some((
                Tone::Success,
                if m.english() {
                    format!("{a} added, {b} updated, {c} skipped")
                } else {
                    format!("新增 {a} 项，更新 {b} 项，跳过 {c} 项")
                },
            ))
        }
        _ => m.toasts.pending.take(),
    };
    if let Some((kind, message)) = feedback {
        push(s, kind, message);
    }
}
pub(super) fn view(m: &State, p: &Pal, width: f32) -> Option<El> {
    let items = &m.toasts.visible;
    if items.is_empty() {
        return None;
    }
    let spring = Spring::from_stiffness_damping(420., 41., 1.);
    let effect = |dx| rune::Transition::offset(dx, 0.).combined(rune::Transition::scale(0.96));
    let transition = rune::Transition::asymmetric(effect(48.), effect(32.))
        .springs(rune::SpringPair::new(spring, spring));
    let mut stack = col()
        .key("settings-toasts")
        .pin(None, None, Some(16.), Some(16.))
        .w(320f32.min(width - 32.))
        .gap(8.);
    for v in items {
        let id = v.id;
        let (glyph, c) = match v.tone {
            Tone::Success => (&g::CHECK_CIRCLE2, p.success),
            Tone::Info => (&g::INFO, p.info),
            Tone::Error => (&g::CIRCLE_ALERT, p.danger),
        };
        let title = m.title("关闭", "Close");
        let close = row()
            .key(format!("toast-close-{id}"))
            .role("button")
            .label(title)
            .focusable(true)
            .size(22., 22.)
            .center()
            .radius(6.)
            .hover(p.hover)
            .child(icon(&g::X, 14.).color(p.faint))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.settings.toasts.visible.retain(|v| v.id != id);
                tx.animated()
            });
        stack = stack.child(
            row()
                .key(format!("toast-{id}"))
                .role("status")
                .label(v.message.clone())
                .transition(transition)
                .frame_motion(spring)
                .w_full()
                .pl(16.)
                .pr(12.)
                .py(12.)
                .gap(12.)
                .center_y()
                .radius(12.)
                .border(1., p.border)
                .fill(p.layer1)
                .box_shadow(shadow(p, 8., 24., 0.14, 0.4))
                .clip_soft(0.)
                .child(el().pin(Some(0.), Some(0.), None, Some(0.)).w(2.).fill(c))
                .child(icon(glyph, 18.).color(c))
                .child(flex(
                    text(v.message.clone())
                        .font(settings_font(13., 400.).lh(17.875))
                        .color(p.text)
                        .w_full()
                        .wrap(),
                ))
                .child(close),
        );
    }
    Some(stack)
}
