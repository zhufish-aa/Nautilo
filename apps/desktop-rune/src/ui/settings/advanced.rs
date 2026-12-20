//! Port of RuntimeOperationsCard and the Advanced links / About disclosure.
use super::{primitives::*, *};
fn array(v: &Value) -> &[Value] {
    if v.is_array() {
        items(v)
    } else {
        items(&v["items"])
    }
}

fn recover_btn(p: &Pal, run: &str, member: &str, mode: &str, title: &str) -> El {
    let args = json!({"projectRunId":run,"memberId":member,"mode":mode});
    btn(
        p,
        &format!("recovery-{run}-{mode}"),
        title,
        None,
        mode == "resume",
        move |s, _| request(s, "recover", args.clone()),
    )
}

fn links(m: &State, p: &Pal) -> El {
    let mut list = card(p).px(16.).py(4.).radius(14.);
    for (i, (id, title)) in [
        ("tasks", m.title("任务", "Tasks")),
        ("runs", m.title("运行记录", "Run history")),
        ("teams", m.title("团队管理", "Teams")),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            list = list.child(rule(p))
        }
        list = list.child(
            row()
                .key(format!("pref-link-{id}"))
                .w_full()
                .min_h(60.)
                .center_y()
                .gap(12.)
                .hover(p.hover)
                .focusable(true)
                .child(label(title, REGULAR, p.text))
                .child(space())
                .child(icon(&g::CHEVRON_RIGHT, 14.).color(p.faint))
                .on_press(move |s: &mut Desktop, _: &mut Tx| {
                    if id == "teams" {
                        open(s, id)
                    } else {
                        close(s);
                        s.navigate(id, "")
                    }
                }),
        )
    }
    list
}
fn empty(p: &Pal, hint: &str) -> El {
    row()
        .w_full()
        .px(12.)
        .py(20.)
        .center()
        .radius(8.)
        .border(1., p.border)
        .border_dash(4., 3.)
        .child(label(hint, SMALL, p.faint))
}
fn recovery(m: &State, p: &Pal, w: f32) -> El {
    let recovery = array(&m.data["recovery"]);
    let mut operations = col().w_full().child(
        row()
            .w_full()
            .mb(12.)
            .gap(8.)
            .center_y()
            .child(icon(&g::ROTATE_CCW, 16.).color(p.faint))
            .child(label(
                m.title("待恢复运行", "Recoverable runs"),
                settings_font(13., 600.),
                p.text,
            ))
            .child(
                row()
                    .px(6.)
                    .h(18.)
                    .center()
                    .radius(9.)
                    .border(1., p.border)
                    .child(label(
                        &recovery.len().to_string(),
                        settings_font(10., 500.),
                        p.faint,
                    )),
            ),
    );
    if recovery.is_empty() {
        return operations.child(empty(
            p,
            m.title(
                "当前没有因重启或故障暂停的运行。",
                "No interrupted runs need recovery.",
            ),
        ));
    }
    for v in recovery {
        let run = &v["projectRun"];
        let id = str_at(run, "id");
        let current = str_at(v, "currentMainMemberId");
        let team = items(&m.data["teams"])
            .iter()
            .find(|t| t["id"] == run["teamId"]);
        let mut controls = row().center_y().flex_wrap().gap(8.);
        if !current.is_empty() {
            let resume = if v["canResumeProviderSession"] == true {
                m.title("恢复原会话", "Resume session")
            } else {
                m.title("原成员重新规划", "Replan with current")
            };
            controls = controls.child(recover_btn(p, id, current, "resume", resume))
        }
        let opts: Vec<(String, String)> = items(&v["enabledMemberIds"])
            .iter()
            .filter_map(Value::as_str)
            .map(|key| {
                let title = team
                    .and_then(|t| items(&t["members"]).iter().find(|mem| mem["id"] == key))
                    .and_then(|mem| mem["displayName"].as_str())
                    .unwrap_or(key);
                (key.into(), title.into())
            })
            .collect();
        let field_key = format!("replace-{id}");
        if let Some((candidate, _)) = opts
            .iter()
            .find(|o| o.0 == m.value(&field_key))
            .or_else(|| opts.iter().find(|o| o.0 != current))
            .or_else(|| opts.first())
        {
            let choice = candidate.clone();
            let key = field_key.clone();
            let menu = select(
                m,
                p,
                &field_key,
                &choice,
                "替换主 Agent",
                opts,
                move |s, k| s.settings.put(&key, &k),
            );
            controls = controls.child(menu.w(160.)).child(recover_btn(
                p,
                id,
                &choice,
                "replace",
                m.title("更换主 Agent", "Replace main"),
            ));
        }

        let name = first(run, &["goal", "id"]);
        let copy = col()
            .gap(4.)
            .w_full()
            .child(label(name, NAV, p.text).help(name.to_owned()))
            .child(note(p, first(run, &["recoveryReason", "status"])));
        let section = if w < 670. {
            col().child(copy).child(controls.w_full())
        } else {
            row().center_y().child(flex(copy)).child(controls)
        };
        operations = operations.child(
            section
                .w_full()
                .key(format!("recover-{id}"))
                .disabled(m.busy)
                .py(16.)
                .gap(12.),
        )
    }
    operations
}
fn disclosure(
    m: &State,
    p: &Pal,
    key: &'static str,
    title: &str,
    glyph: Option<&'static Icon>,
    body: El,
) -> El {
    let on = m.value(key) == "open";
    let mut head = row()
        .key(format!("pref-{key}"))
        .w_full()
        .gap(8.)
        .center_y()
        .py(4.)
        .focusable(true)
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            s.settings.put(key, if on { "" } else { "open" });
            tx.animated()
        });
    let arrow = icon(&g::CHEVRON_DOWN, 16.)
        .key(format!("advanced-arrow-{key}"))
        .color(p.faint)
        .rotate(if on { std::f32::consts::PI } else { 0. })
        .rotate_motion(ease(0.18));
    if let Some(g) = glyph {
        head = head
            .child(icon(g, 16.).color(p.faint))
            .child(label(title, REGULAR, p.text))
            .child(space())
            .child(arrow)
    } else {
        head = head
            .child(
                icon(&g::CHEVRON_RIGHT, 14.)
                    .rotate(if on { std::f32::consts::FRAC_PI_2 } else { 0. })
                    .rotate_motion(ease(0.18))
                    .color(p.muted),
            )
            .child(label(title, REGULAR, p.text))
    }
    let mut group = col().w_full().key(format!("advanced-{key}"));
    if glyph.is_some() {
        group = group.child(rule(p)).child(head.mt(16.))
    } else {
        group = group.child(head)
    }
    group.child(
        col()
            .key(format!("advanced-details-{key}"))
            .w_full()
            .animated_height_auto(on, ease(0.18))
            .child(body),
    )
}
fn audit(m: &State, p: &Pal) -> El {
    let mut chips = row().w_full().gap(6.).flex_wrap();
    for (action, title, c) in [
        ("safe", m.title("安全", "Safe"), p.success),
        ("approval", m.title("需审批", "Approval"), p.warning),
        ("blocked", m.title("阻止", "Blocked"), p.danger),
        ("pending", m.title("待审批", "Pending"), p.info),
    ] {
        let count = if action == "pending" {
            array(&m.data["pendingApprovals"]).len()
        } else {
            array(&m.data["policies"])
                .iter()
                .flat_map(|v| items(&v["commandRules"]))
                .filter(|r| r["action"] == action)
                .count()
        };
        chips = chips.child(tag(&format!("{title} {count}"), c))
    }
    let mut rows = col().w_full();
    let audit = array(&m.data["audit"]);
    if audit.is_empty() {
        rows = rows.child(empty(p, m.title("暂无审计记录。", "No audit records yet.")))
    }
    for (i, r) in audit.iter().enumerate() {
        if i > 0 {
            rows = rows.child(rule(p))
        }
        let outcome = str_at(r, "outcome");
        let color = match outcome {
            "success" => p.success,
            "denied" => p.warning,
            _ => p.danger,
        };
        let sub = format!(
            "{} · {}",
            str_at(r, "actorId"),
            first(r, &["resourceId", "resourceType"])
        );
        rows = rows.child(
            row()
                .w_full()
                .py(12.)
                .center_y()
                .gap(12.)
                .child(flex(
                    col()
                        .w_full()
                        .child(label(str_at(r, "action"), SMALL, p.muted))
                        .child(label(&sub, settings_font(11., 400.).lh(16.), p.faint).help(sub)),
                ))
                .child(tag(outcome, color)),
        )
    }
    disclosure(
        m,
        p,
        "audit",
        m.title("权限与审计", "Policy & audit"),
        Some(&g::SHIELD_CHECK),
        col()
            .w_full()
            .pt(16.)
            .gap(12.)
            .child(chips)
            .child(scroll(p, "settings-audit", 256., rows)),
    )
}
fn metrics(m: &State, p: &Pal) -> El {
    let metrics = &m.data["metrics"];
    let count = |k: &str| metrics[k].as_u64().unwrap_or(0);
    let total = count("verificationTotal");
    let rate = if total == 0 {
        "—".to_string()
    } else {
        format!(
            "{}%",
            (count("verificationPassed") as f64 / total as f64 * 100.).round()
        )
    };
    let mut rows = col().pt(16.).w_full();
    for (i, (k, v)) in [
        (m.title("运行", "Runs"), count("totalRuns").to_string()),
        (
            m.title("已完成", "Completed"),
            count("completedRuns").to_string(),
        ),
        (m.title("失败", "Failures"), count("failedRuns").to_string()),
        (m.title("冲突", "Conflicts"), count("conflicts").to_string()),
        (
            m.title("重试任务", "Retried tasks"),
            count("retriedTasks").to_string(),
        ),
        (m.title("验收通过率", "Verification"), rate),
        (
            m.title("平均耗时", "Average duration"),
            format!(
                "{} s",
                (metrics["averageRunDurationMs"].as_f64().unwrap_or_default() / 1000.).round()
            ),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            rows = rows.child(rule(p))
        }
        rows = rows.child(
            row()
                .py(12.)
                .w_full()
                .center_y()
                .child(label(k, REGULAR, p.muted))
                .child(space())
                .child(label(&v, REGULAR, p.text)),
        )
    }
    disclosure(
        m,
        p,
        "metrics",
        m.title("运行指标", "Runtime metrics"),
        Some(&g::GAUGE),
        rows,
    )
}
fn about(m: &State, p: &Pal) -> El {
    let platform = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let details=col().w_full()
        .child(line(p,m.title("运行环境","Runtime"),"",label("Rune · Rust",REGULAR,p.muted)).min_h(64.))
        .child(rule(p))
        .child(line(p,m.title("平台","Platform"),"",label(&platform,REGULAR,p.muted)).min_h(64.))
        .child(muted(m.title("桌面端的项目、Agent、团队、会话和运行数据均来自 Core Daemon 与本地 SQLite。","Projects, agents, teams, sessions, and runs come from Core Daemon and local SQLite."),p).font(settings_font(14.,400.).lh(22.75)).mt(16.));
    card(p).px(16.).py(14.).radius(14.).child(disclosure(
        m,
        p,
        "about",
        m.title("关于", "About"),
        None,
        details,
    ))
}
pub(super) fn view(m: &State, p: &Pal, w: f32) -> El {
    let pad = if w < 650. { 14. } else { 20. };
    let header = row()
        .w_full()
        .center_y()
        .gap(10.)
        .flex_wrap()
        .child(icon(&g::ACTIVITY, 18.).color(p.faint))
        .child(label(
            m.title("运行安全与恢复", "Runtime safety & recovery"),
            HEADING,
            p.text,
        ))
        .child(icon(&g::CIRCLE_HELP, 14.).color(p.faint).help(m.title(
            "数据来自 Core Daemon、SQLite 审计日志和运行状态，不使用模拟数据。",
            "Backed by Core Daemon state, SQLite audit records and real runs.",
        )))
        .child(space())
        .child(
            btn(
                p,
                "refresh",
                m.title("刷新", "Refresh"),
                Some(&g::REFRESH_CW),
                false,
                |s, _| request(s, "list", json!({})),
            )
            .disabled(m.busy),
        );
    let export = col().w_full().child(rule(p)).child(
        row()
            .w_full()
            .center_y()
            .gap(12.)
            .pt(20.)
            .flex_wrap()
            .child(label(m.title("导出诊断", "Diagnostics"), REGULAR, p.text))
            .child(space())
            .child(
                btn(
                    p,
                    "export",
                    m.title("导出脱敏诊断包", "Export redacted diagnostics"),
                    Some(&g::DOWNLOAD),
                    false,
                    |s, _| request(s, "export", json!({})),
                )
                .disabled(m.busy),
            ),
    );
    let runtime = card(p)
        .radius(14.)
        .px(pad)
        .py(pad + 4.)
        .gap(20.)
        .child(header.mb(4.))
        .child(recovery(m, p, w - pad * 2.))
        .child(audit(m, p))
        .child(metrics(m, p))
        .child(export);
    col()
        .w_full()
        .gap(20.)
        .child(links(m, p))
        .child(runtime)
        .child(about(m, p))
}
