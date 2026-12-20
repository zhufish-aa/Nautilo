//! Sign-in and recovery for AccountConnectDialog and AccountLoginPanel.
use super::*;
use crate::account_login::{self, PROVIDERS, Update};
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum SignIn {
    #[default]
    Idle,
    Succeeded,
    Failed,
    Cancelled,
}

fn recover(s: &mut Desktop) {
    let m = &mut s.settings;
    m.account.profiles = s
        .preferences_dir
        .as_ref()
        .map(|base| {
            account_login::resumable(base)
                .into_iter()
                .filter(|v| {
                    !items(&m.data["rows"])
                        .iter()
                        .any(|a| a["id"] == v["profileId"])
                })
                .collect()
        })
        .unwrap_or_default();
}
pub(super) fn open_chooser(s: &mut Desktop) {
    let m = &mut s.settings;
    m.account.modal = "add".into();
    m.account.stage.clear();
    m.account.existing.clear();
    m.account.pending = Value::Null;
    m.error.clear();
    recover(s);
}
fn command(m: &State, provider: &str) -> String {
    let fallback = match provider {
        "codex" => "codex",
        "claude-code" => "claude",
        "opencode" => "opencode",
        "antigravity" => "agy",
        "kimi-code" => "kimi",
        _ => "",
    };
    let cfg = items(&m.data["agents"])
        .iter()
        .filter(|a| a["providerId"] == provider)
        .min_by_key(|a| !harness_profile(a))
        .map(|c| str_at(c, "executable"))
        .unwrap_or_default();
    let detected = first(&m.detections[provider], &["executable", "path"]);
    [detected, cfg, fallback]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}
fn begin(s: &mut Desktop, tx: &mut Tx, provider: &str, recovered: Option<&str>, adding: bool) {
    let m = &mut s.settings;
    if m.busy || m.login.is_some() || !PROVIDERS.contains(&provider) || m.account.dirty {
        return;
    }
    let Some(base) = s.preferences_dir.clone() else {
        m.error = "无法确定账号数据目录".into();
        return;
    };
    m.error.clear();
    m.info.clear();
    m.account.existing.clear();
    if !adding {
        m.account.sign_in = SignIn::Idle;
    }
    let (id, dir) = if adding {
        let rows = items(&m.data["rows"]);
        let accounts = rows
            .iter()
            .filter(|v| v["kind"] == "login" && v["harness"] == provider);
        if provider == "antigravity"
            && let Some(v) = accounts.clone().next()
        {
            m.account.existing = str_at(v, "id").into();
            return;
        }
        let number = accounts.count() + 1;
        let id = recovered
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("account-{}", uuid::Uuid::new_v4()));
        let dir = account_login::managed_dir(&base, provider, &id);
        let name = format!(
            "{} {} {number}",
            provider_name(provider),
            m.title("账号", "account")
        );
        let mut pending = json!({"id":id,"kind":"login","name":name,"harness":provider,"enabled":true,"loginProfileDirectory":dir,"models":[]});
        if matches!(provider, "antigravity" | "opencode") {
            pending["nativeLogin"] = json!(true)
        }
        m.account.pending = pending;
        m.account.stage = "detecting".into();
        (id, dir)
    } else {
        let Some(saved) = saved(m) else { return };
        let dir = str_at(saved, "loginProfileDirectory");
        if saved["harness"] != provider || dir.is_empty() {
            return;
        }
        (m.selected.clone(), dir.into())
    };
    let cmd = command(m, provider);
    m.login = Some(account_login::start(
        base,
        provider.into(),
        cmd,
        id,
        dir,
        adding,
    ));
    tx.wake_at(s.clock + 0.15)
}
fn save(s: &mut Desktop) {
    let m = &mut s.settings;
    if m.busy || m.account.pending.is_null() {
        return;
    }
    let input = json!({"connection":m.account.pending});
    m.selected = str_at(&m.account.pending, "id").into();
    m.put("search", "");
    m.account.stage = "saving".into();
    request(s, "save", input)
}
pub(super) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let m = &mut s.settings;
    let Some(login) = m.login.as_mut() else {
        return false;
    };
    let adding = m.account.modal == "add";
    match login.updates.try_recv() {
        Ok(Update::Stage(step)) => {
            if adding {
                m.account.stage = step.into()
            }
            tx.wake_at(now + 0.1);
            true
        }
        Ok(Update::Hint(url, code)) => {
            login.hint = Some((url, code));
            tx.wake_at(now + 0.15);
            true
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            tx.wake_at(now + 0.15);
            false
        }
        Ok(Update::Done(Ok(()))) => {
            m.login = None;
            if adding {
                save(s)
            } else {
                m.account_cache
                    .invalidate(&format!("{}:{}", m.selected, m.draft["revision"]));
                m.account.latest.clear();
                request(s, "list", Value::Null);
                s.settings.account.sign_in = SignIn::Succeeded;
                s.refresh()
            }
            true
        }
        event => {
            m.login = None;
            m.account.stage.clear();
            if !adding {
                m.account.sign_in = SignIn::Failed;
            }
            m.error = match event {
                Ok(Update::Done(Err(reason))) => reason,
                _ => m.title("无法读取登录进度", "Unable to read login progress"),
            }
            .into();
            if adding {
                m.error.push_str(m.title(
                    " 已生成的账号空间会保留，可从未完成登录记录恢复。",
                    " The account profile is kept and can be resumed from unfinished sign-ins.",
                ));
                recover(s)
            }
            true
        }
    }
}
fn hint(m: &State, p: &Pal) -> Option<El> {
    let (url, code) = m.login.as_ref()?.hint.as_ref()?;
    let target = url.clone();
    Some(line(
        p,
        if code.is_empty() {
            m.title("验证链接", "Verification link")
        } else {
            code
        },
        url,
        btn(
            p,
            "verify-login",
            m.title("打开验证页", "Open link"),
            None,
            false,
            move |s, _| s.command(Action::Navigate, "external", json!({"url":target})),
        ),
    ))
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let a = &m.account;
    let mut body = col().w_full().gap(20.);
    let working = !a.stage.is_empty();
    if !working {
        let mut options = col().w_full().gap(8.);
        for provider in PROVIDERS {
            let name = provider_name(provider);
            let mut b = row()
                .key(format!("connect-{provider}"))
                .role("button")
                .label(name.to_owned())
                .focusable(true)
                .w_full()
                .radius(12.)
                .border(1., p.border)
                .padding(16.)
                .gap(12.)
                .center_y()
                .hover(p.hover)
                .child(avatar(s, p, provider, 32., 19.))
                .child(label(name, REGULAR, p.text));
            if provider == "antigravity" {
                b = b.child(label("Google", REGULAR, p.muted))
            }
            options = options.child(
                b.child(space())
                    .child(icon(&g::EXTERNAL_LINK, 16.).color(p.muted))
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        begin(s, tx, provider, None, true)
                    }),
            );
        }
        body = body.child(options);
        if let Some(account) = items(&m.data["rows"])
            .iter()
            .find(|v| v["id"] == a.existing)
        {
            let id = a.existing.clone();
            let msg = if m.english() {
                format!(
                    "The Antigravity connection “{}” shares Google sign-in with local agy and supports one account.",
                    str_at(account, "name")
                )
            } else {
                format!(
                    "已有 Antigravity 账号连接「{}」。当前接入与本机 agy 共用 Google 登录，仅支持一个账号连接。可查看已有连接，并通过官方 CLI 登录。",
                    str_at(account, "name")
                )
            };
            body = body.child(
                card(p)
                    .padding(16.)
                    .gap(12.)
                    .child(muted(&msg, p))
                    .child(btn(
                        p,
                        "account-existing",
                        t("查看已有账号", "View existing account"),
                        None,
                        false,
                        move |s, tx| {
                            cancel_modal(s, tx);
                            go(s, &id)
                        },
                    )),
            )
        }
        if !a.profiles.is_empty() {
            let mut panel = card(p).padding(12.).gap(8.).child(label(
                t("未完成的登录", "Unfinished sign-ins"),
                REGULAR,
                p.text,
            ));
            for profile in &a.profiles {
                let id = str_at(profile, "profileId").to_string();
                let provider = str_at(profile, "providerId").to_string();
                let stamp = profile["createdAt"]
                    .as_i64()
                    .and_then(chrono::DateTime::from_timestamp_millis)
                    .map(crate::settings_api::local_time)
                    .map(|d| d.format("%Y/%m/%d %H:%M").to_string())
                    .unwrap_or_default();
                panel = panel.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.)
                        .child(label(
                            &format!("{} · {stamp}", provider_name(&provider)),
                            SMALL,
                            p.muted,
                        ))
                        .child(space())
                        .child(btn(
                            p,
                            &format!("account-resume-{id}"),
                            t("继续", "Continue"),
                            None,
                            false,
                            move |s, tx| begin(s, tx, &provider, Some(&id), true),
                        )),
                )
            }
            body = body.child(panel)
        }
    } else {
        let stage = match a.stage.as_str() {
            "detecting" => t("检查官方 CLI…", "Checking the official CLI…"),
            "preparing" => {
                if a.pending["harness"] == "antigravity" {
                    t("准备 Google 官方登录…", "Preparing Google sign-in…")
                } else {
                    t(
                        "准备独立账号空间…",
                        "Preparing an isolated account profile…",
                    )
                }
            }
            "saving" => t("添加账号连接…", "Adding the account connection…"),
            "retry" => t("已完成登录，请重试保存", "Sign-in complete. Retry saving."),
            _ => t(
                "等待官方浏览器登录完成…",
                "Waiting for official browser sign-in…",
            ),
        };
        let mut status = row()
            .w_full()
            .gap(12.)
            .center_y()
            .radius(12.)
            .padding(20.)
            .border(1., p.border)
            .child(icon(&g::LOADER_CIRCLE, 20.).color(p.info))
            .child(label(stage, REGULAR, p.text));
        if a.stage == "retry" {
            status = status.child(space()).child(btn(
                p,
                "account-retry",
                t("重试", "Retry"),
                None,
                true,
                |s, _| save(s),
            ))
        }
        body = body.child(status);
        if let Some(v) = hint(m, p) {
            body = body.child(v)
        }
    }
    body=body.child(muted(t("账号登录由官方 CLI 完成。OpenCode 使用 Console 浏览器授权，不需要填写 API Key。授权成功后才添加账号。","Official CLIs handle sign-in. OpenCode uses Console browser authorization. Accounts are added after authorization succeeds."),p));
    if a.stage == "login" {
        body=body.child(muted(t("若浏览器没有打开，或 CLI 要求终端输入，请取消后检查官方 CLI 安装。Windows 需要原生可执行文件，当前不执行 .cmd/.bat 登录脚本。","If the browser did not open or terminal input is required, check the CLI installation. Windows requires a native executable."),p))
    }
    body=body.child(muted(t("取消只停止本地等待，不会撤销已完成的服务端授权。未完成账号空间会保留，稍后可在此恢复。列表仅扫描前 128 个账号目录，较多目录时可能不完整。","Cancel stops the local wait. Unfinished profiles can be recovered here. Recovery scans up to 128 account folders."),p))
        .child(muted(t("Codex、Claude Code、OpenCode 和 Kimi Code 可以添加多个独立账号。Antigravity 与本机 agy 共享系统凭据库中的 Google 登录，当前仅支持一个连接。","Codex, Claude Code, OpenCode and Kimi Code support multiple profiles. Antigravity shares Google sign-in with local agy and supports one connection."),p));
    let footer = row().w_full().child(space()).child(
        btn(
            p,
            "login-dismiss",
            if working {
                t("取消登录", "Cancel sign-in")
            } else {
                t("关闭", "Close")
            },
            None,
            false,
            cancel_modal,
        )
        .opacity(if a.stage == "saving" { 0.45 } else { 1. }),
    );
    dialog(
        s,
        p,
        size,
        512.,
        "add-account",
        t("添加账号", "Add account"),
        t("选择账号连接方式", "Choose how to connect an account"),
        body,
        footer,
        cancel_modal,
    )
}
fn now() -> chrono::DateTime<chrono::Utc> {
    std::time::SystemTime::now().into()
}
pub(super) fn cooling(meta: &Value) -> bool {
    str_at(meta, "rateLimitedUntil")
        .parse::<chrono::DateTime<chrono::Utc>>()
        .is_ok_and(|v| v > now())
}
fn relative(m: &State, text: &str) -> String {
    let Ok(t) = text.parse::<chrono::DateTime<chrono::Utc>>() else {
        return String::new();
    };
    let mins = (t - now()).num_seconds() as f64 / 60.;
    if mins < 0. {
        return String::new();
    }
    let (n, unit) = if mins >= 1440. {
        (mins / 1440., m.title("天", "d"))
    } else if mins >= 60. {
        (mins / 60., m.title("小时", "h"))
    } else {
        (mins, m.title("分钟", "min"))
    };
    if m.english() {
        format!("in {n:.0} {unit}")
    } else {
        format!("{n:.0} {unit}后")
    }
}

// AccountSummary uses compact Intl notation with up to two fraction digits.
fn compact_count(n: u64, english: bool) -> String {
    let scales = if english {
        [
            (1_000_000_000_000u64, "T"),
            (1_000_000_000, "B"),
            (1_000_000, "M"),
            (1_000, "K"),
        ]
    } else {
        [
            (1_000_000_000_000u64, "万亿"),
            (100_000_000, "亿"),
            (10_000, "万"),
            (1, ""),
        ]
    };
    for (factor, unit) in scales {
        if n >= factor {
            let scaled = (n as u128 * 100 + (factor / 2) as u128) / factor as u128;
            let value = format!("{}.{:02}", scaled / 100, scaled % 100);
            return format!(
                "{}{unit}",
                value.trim_end_matches('0').trim_end_matches('.')
            );
        }
    }
    n.to_string()
}

pub(super) fn overview(m: &State, p: &Pal, v: &Value, w: f32, pad: f32) -> El {
    let t = |a, b| m.title(a, b);
    let meta = &v["accountMeta"];
    let mut panel = col()
        .role("region")
        .label(t("额度与运行概览", "Quota and activity"))
        .w_full()
        .gap(9.)
        .px(pad)
        .py(14.);
    let key = format!("{}:{}", m.selected, v["revision"]);
    let reading = m
        .account
        .latest
        .contains_key(&format!("{key}:accountQuota"));
    let status = m.account_cache.quota_status(&key);
    let unpinned = v["harness"] == "antigravity";
    let quota_data = m
        .account_cache
        .live_quota
        .get(&key)
        .unwrap_or(if unpinned {
            &Value::Null
        } else {
            &m.account_cache.last_quota[&key]
        });
    let window = items(&quota_data["windows"])
        .iter()
        .max_by_key(|v| (v["usedPercent"].as_f64().unwrap_or_default() * 1000.) as i64);
    let counts = items(&quota_data["counts"]);
    let unavailable_reason = str_at(quota_data, "unavailableReason");
    if cooling(meta) {
        panel = panel.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(label(t("限流冷却中", "Rate limited"), TITLE, p.warning))
                .child(space())
                .child(label(
                    &format!(
                        "{} {}",
                        t("预计恢复", "Resumes"),
                        relative(m, str_at(meta, "rateLimitedUntil"))
                    ),
                    SMALL,
                    p.faint,
                )),
        )
    }
    if let Some(window) = window {
        let percent = window["usedPercent"]
            .as_f64()
            .unwrap_or_default()
            .clamp(0., 100.);
        let mins = window["windowMinutes"].as_u64().unwrap_or_default();
        let period = match mins {
            0 => String::new(),
            10080 => t("周额度", "Weekly").into(),
            n if n % 1440 == 0 => format!("{} {}", n / 1440, t("天", "d")),
            n if n % 60 == 0 => format!("{} {}", n / 60, t("小时", "h")),
            n => format!("{n} {}", t("分钟", "min")),
        };
        let title = [str_at(window, "label"), &period]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let reset = relative(m, str_at(window, "resetsAt"));
        let title = format!(
            "{} {percent:.0}% {}",
            if title.is_empty() {
                t("额度", "Quota")
            } else {
                &title
            },
            t("已用", "used")
        );
        let reset_note = if !reset.is_empty() {
            format!("{} {reset}", t("重置", "Resets"))
        } else {
            String::new()
        };
        let note = if reading {
            t("上次额度 · 正在刷新", "Last reading · refreshing")
        } else {
            match status {
                "ready" => reset_note.as_str(),
                "failed" => t("上次额度 · 刷新失败", "Last reading · refresh failed"),
                _ => t("上次额度", "Last reading"),
            }
        };
        panel = panel.child(
            col()
                .w_full()
                .gap(7.)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            label(&title, TITLE, p.text)
                                .help(title.clone())
                                .min_w(0.)
                                .shrink(),
                        )
                        .child(space())
                        .child(label(note, SMALL, p.faint).help(reset_note.clone())),
                )
                .child(
                    row().w_full().h(4.).radius(2.).fill(p.border).child(
                        el().size((w - 2. * pad) * percent as f32 / 100., 4.)
                            .radius(2.)
                            .fill(if percent > 85. { p.warning } else { p.info }),
                    ),
                ),
        )
    } else if live(v)
        && PROVIDERS.contains(&str_at(v, "harness"))
        && !cooling(meta)
        && counts.is_empty()
    {
        let status = if reading {
            t("正在读取额度…", "Reading limits…")
        } else if status == "failed" {
            t("额度读取失败", "Could not read limits")
        } else if unavailable_reason == "unsupported_cli" {
            t(
                "请将 Antigravity CLI 更新到 1.5.22 或以上版本。",
                "Update Antigravity CLI to v1.5.22 or later.",
            )
        } else if unavailable_reason == "sign_in" {
            t(
                "请先登录当前 Antigravity CLI。",
                "Sign in to the selected Antigravity CLI.",
            )
        } else {
            t("服务商未返回额度", "Provider returned no limits")
        };
        panel = panel.child(label(status, SMALL, p.faint))
    }
    for c in counts {
        let cname = c["label"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| t("额度", "Quota"));
        let remaining = str_at(c, "remainingQuota");
        panel = panel.child(
            row()
                .w_full()
                .center_y()
                .child(label(cname, TITLE, p.text).min_w(0.).shrink())
                .child(space())
                .child(label(
                    &format!("{}{remaining}", t("剩余 ", "Remaining: ")),
                    SMALL,
                    p.faint,
                )),
        );
    }
    let (auth, color) = match str_at(meta, "authStatus") {
        "valid" => (t("有效", "Valid"), p.success),
        "expiring" => (t("即将过期", "Expiring"), p.warning),
        "expired" => (t("已失效", "Expired"), p.danger),
        "error" => (t("异常", "Error"), p.danger),
        _ => (t("待确认", "Unconfirmed"), p.warning),
    };
    let stat = |title: &str| {
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(label(title, SMALL, p.faint).shrink_by(0.))
            .child(space())
    };
    let mut creds = stat(t("CLI 凭证", "CLI credentials"))
        .child(el().size(6., 6.).radius(3.).fill(color))
        .child(
            label(auth, EMPH, p.text)
                .shrink_by(0.)
                .help(time_label(str_at(meta, "tokenExpiresAt"), false)),
        );
    if meta["lastCheckedAt"].is_string()
        && meta["lastErrorSummary"].is_null()
        && let Some(ms) = meta["lastLatencyMs"].as_u64()
    {
        creds = creds.child(label(
            &format!("{} · {ms} ms", t("目录可读", "Catalog reachable")),
            SMALL,
            p.faint,
        ))
    }
    let mut models = stat(t("已配模型", "Configured models")).child(
        row()
            .key("account-models")
            .gap(5.)
            .center_y()
            .focusable(true)
            .child(label(
                &format!("{} {}", enabled_models(&m.draft), t("个模型", "models")),
                EMPH,
                p.text,
            ))
            .child(icon(&g::CHEVRON_RIGHT, 13.).color(p.muted))
            .on_press(|s: &mut Desktop, _: &mut Tx| browse(&mut s.settings, "models")),
    );
    let default = items(&v["models"])
        .iter()
        .find(|v| live(v))
        .map(|v| first(v, &["displayName", "id"]))
        .unwrap_or_else(|| {
            let catalog = m.account_cache.catalog(&key);
            let id = str_at(catalog, "defaultModel");
            items(&catalog["models"])
                .iter()
                .find(|model| model["id"] == id)
                .map(|v| first(v, &["displayName", "name", "id"]))
                .unwrap_or(id)
        });
    if !default.is_empty() {
        models = models.child(label(default, SMALL, p.faint).help(default.to_owned()))
    }
    let cols = |a, b| {
        row()
            .w_full()
            .gap(12.)
            .child(flex(a))
            .child(el().w(1.).h(18.).fill(p.border_muted))
            .child(flex(b))
    };
    if w > 660. {
        panel = panel.child(cols(creds, models))
    } else {
        panel = panel.child(creds).child(models)
    }
    let usage = &meta["localUsage"];
    let requests = usage["requestsToday"].as_u64().unwrap_or_default();
    let tokens = usage["tokens7d"].as_u64().unwrap_or_default();
    if requests > 0 || tokens > 0 {
        let today = if m.english() {
            format!("{requests} today")
        } else {
            format!("今日 {requests} 次")
        };
        let mut usage_row = stat(t("本地用量（7日）", "Local usage (7d)"));
        let value = if tokens > 0 {
            format!("{} tokens", compact_count(tokens, m.english()))
        } else {
            today.clone()
        };
        usage_row =
            usage_row.child(label(&value, settings_font(13., 550.).lh(19.), p.text).shrink_by(0.));
        if tokens > 0 {
            let mut detail = today;
            if let Some(rate) = usage["cacheHitRate7d"].as_f64() {
                detail.push_str(&format!(
                    " · {} {:.0}%",
                    t("缓存命中", "Cache hit"),
                    rate.round()
                ))
            }
            usage_row = usage_row.child(label(&detail, SMALL, p.faint).help(detail.clone()));
        }
        panel = panel.child(if w > 660. {
            row().w_full().child(
                col()
                    .w(((w - 2. * pad - 24.) / 2.).max(0.))
                    .child(usage_row),
            )
        } else {
            usage_row
        })
    }
    panel
}
pub(super) fn auth(m: &State, p: &Pal, v: &Value, w: f32, pad: f32) -> El {
    let t = |a, b| m.title(a, b);
    let meta = &v["accountMeta"];
    if str_at(v, "loginProfileDirectory").is_empty() {
        return row().w_full().px(pad).py(11.).center_y().gap(8.).child(icon(&g::LOG_IN,17.).color(p.faint))
            .child(flex(muted(t("此账号共享本机的官方登录。可在官方 CLI 管理，或用「添加账号」建立独立连接。","This account shares the device's official login. Manage it in the official CLI or add an isolated account."),p)));
    }
    let google = v["harness"] == "antigravity";
    let running = m.login.is_some() && m.account.modal != "add";
    let provider_id = str_at(v, "harness");
    let detection = &m.detections[provider_id];
    let missing = !PROVIDERS.contains(&provider_id)
        || detection["installed"] == false
        || (!detection["executable"].is_string()
            && !items(&m.data["agents"]).iter().any(|a| {
                a["providerId"] == provider_id && !str_at(a, "executable").trim().is_empty()
            }));
    let disabled = !running && (missing || m.account.dirty || m.busy);
    let valid = meta["authStatus"] == "valid";
    let status = if running {
        t(
            "等待官方浏览器登录完成…",
            "Waiting for official browser login…",
        )
    } else if m.account.sign_in == SignIn::Failed {
        t("登录未完成", "Login did not complete")
    } else if m.account.sign_in == SignIn::Cancelled {
        t("已取消登录", "Login cancelled")
    } else {
        match str_at(meta, "authStatus") {
            "valid" => t("本机 CLI 凭证可用", "Local CLI credentials available"),
            "expiring" => t("登录凭证即将过期", "Login credentials are expiring"),
            "expired" => t("登录凭证已失效，需重新验证", "Login credentials expired"),
            "error" => t("认证异常，需重新验证", "Authentication failed"),
            _ if m.account.sign_in == SignIn::Succeeded => {
                t("官方登录流程已完成", "Official login completed")
            }
            _ => t("本机 CLI 登录待确认", "Local CLI sign-in unconfirmed"),
        }
    };
    let subtitle = if missing {
        t(
            "安装对应官方 CLI 后可重新登录",
            "Install the official CLI to sign in",
        )
        .to_string()
    } else if meta["authStatus"] == "error"
        && !running
        && matches!(m.account.sign_in, SignIn::Idle | SignIn::Succeeded)
    {
        t(
            "服务拒绝了当前凭证",
            "The service rejected these credentials",
        )
        .to_owned()
    } else if let Some(date) = meta["lastVerifiedAt"].as_str() {
        format!(
            "{} {}",
            t("上次验证", "Last verified"),
            time_label(date, true)
        )
    } else if google {
        t("Google 登录 · 系统凭据库", "Google sign-in · OS keyring").into()
    } else {
        t(
            "官方 CLI OAuth · 独立账号目录",
            "Official CLI OAuth · isolated profile",
        )
        .into()
    };
    let help = if google {
        t(
            "由官方 agy 打开 Google 授权页面，凭据保存在系统凭据库。与 Antigravity 官方应用共享当前账号，切换账号会影响它们的登录。",
            "Official agy opens Google OAuth and stores credentials in the OS keyring. The current account is shared with Antigravity. Switching accounts affects those apps too.",
        )
    } else {
        t(
            "使用独立目录登录一个账号。点击后由官方 CLI 打开浏览器。关闭此页面会取消等待。已有会话使用的目录不能改登其他账号。若 CLI 需要终端输入，请在终端设置 CODEX_HOME / CLAUDE_CONFIG_DIR 后登录。",
            "The official CLI opens your browser. Leaving this page cancels the wait. Keep one account per directory. For terminal sign-in, set CODEX_HOME / CLAUDE_CONFIG_DIR to this directory.",
        )
    };
    let h = row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(
            row()
                .size(22., 22.)
                .center()
                .child(icon(&g::LOG_IN, 17.).color(p.faint)),
        )
        .child(
            col()
                .min_w(0.)
                .shrink()
                .gap(2.)
                .child(label(status, EMPH, p.text).role("status"))
                .child(label(&subtitle, SUB, p.faint).help(subtitle.clone())),
        )
        .child(
            icon(&g::INFO, 15.)
                .color(p.faint)
                .label(t("登录说明", "Login details"))
                .focusable(true)
                .help(help),
        );
    let provider = str_at(v, "harness").to_owned();
    let b = btn(
        p,
        "login",
        if running {
            t("取消登录", "Cancel login")
        } else if valid {
            t("重新验证", "Verify again")
        } else {
            t("通过官方 CLI 登录", "Sign in with official CLI")
        },
        Some(&g::LOG_IN),
        false,
        move |s, tx| {
            if s.settings.login.is_some() {
                s.settings.login = None;
                s.settings.account.sign_in = SignIn::Cancelled;
                s.settings.error.clear()
            } else {
                begin(s, tx, &provider, None, false)
            }
        },
    )
    .h(30.)
    .disabled(disabled)
    .opacity(if disabled { 0.45 } else { 1. });
    let mut panel = col().w_full().px(pad).py(11.).gap(6.);
    if w > 460. {
        panel = panel.child(row().w_full().gap(10.).center_y().child(flex(h)).child(b))
    } else {
        panel = panel.child(h).child(row().child(b))
    }
    if v["harness"] == "claude-code" {
        panel = panel.child(muted(
            t(
                "支持 claude.ai 账号。不支持用目录隔离不带 API Key 的 Claude Console 登录。",
                "Supports claude.ai accounts. Directory isolation does not separate Claude Console sign-ins without API keys.",
            ),
            p,
        ))
    }
    if let Some(h) = hint(m, p) {
        panel = panel.child(h)
    }
    panel
}
pub(super) fn storage(m: &State, p: &Pal, v: &Value, pad: f32) -> Option<El> {
    let t = |a, b| m.title(a, b);
    let storage = &v["accountMeta"]["storageMeta"];
    let path = storage["configDir"]
        .as_str()
        .or_else(|| {
            v["loginProfileDirectory"]
                .as_str()
                .filter(|_| v["harness"] != "antigravity")
        })
        .unwrap_or_default();
    if !storage.is_object() && path.is_empty() {
        return None;
    }
    let mut body = col().w_full().gap(8.).px(pad).py(13.).child(label(
        t("隔离存储与凭证详情", "Account storage and credentials"),
        COPY,
        p.text,
    ));
    let entry = |k: &str, value: &str| {
        col()
            .w_full()
            .gap(2.)
            .child(label(k, SUB, p.faint))
            .child(label(value, SMALL, p.muted).help(value.to_owned()))
    };
    if !path.is_empty() {
        let copy = path.to_string();
        let open = path.to_string();
        let copied = m.account.copied > 0.;
        body = body.child(
            row()
                .w_full()
                .gap(4.)
                .center_y()
                .child(flex(entry(t("隔离目录", "Profile directory"), path)))
                .child(icbutton(
                    p,
                    "profile-copy",
                    if copied {
                        t("已复制", "Copied")
                    } else {
                        t("复制路径", "Copy path")
                    },
                    if copied { &g::CHECK } else { &g::COPY },
                    move |s, tx| {
                        tx.copy(copy.clone());
                        s.settings.account.copied = s.clock + 1.6;
                        tx.wake_at(s.settings.account.copied)
                    },
                ))
                .child(icbutton(
                    p,
                    "profile-open",
                    t("打开目录", "Open directory"),
                    &g::FOLDER_OPEN,
                    move |s, tx| {
                        let path = std::path::Path::new(&open);
                        if !path.is_absolute() || !path.is_dir() {
                            s.settings.error = "账号目录不可用".into()
                        } else if let Err(e) = tx.open_path(path) {
                            s.settings.error = e.to_string()
                        }
                    },
                )),
        )
    }
    if storage["authMethod"].is_string() || storage["credentialUpdatedAt"].is_string() {
        let mut details = row().w_full().gap(10.);
        if let Some(method) = storage["authMethod"].as_str() {
            let text = match method {
                "system_keyring" => t("系统凭据库 · Google 登录", "OS keyring · Google sign-in"),
                "cli_oauth" => t("官方 CLI OAuth", "Official CLI OAuth"),
                "console_oauth" => t("OpenCode Console 浏览器授权", "OpenCode Console OAuth"),
                k => k,
            };
            details = details.child(flex(entry(t("认证方式", "Authentication"), text)))
        }
        if let Some(d) = storage["credentialUpdatedAt"].as_str() {
            details = details.child(flex(entry(
                t("凭证更新时间", "Credential updated"),
                &time_label(d, false),
            )))
        }
        body = body.child(details)
    }
    Some(body)
}
