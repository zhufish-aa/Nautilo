//! Cross-Harness seamless session handoff dialog with account, model & reasoning effort picker.

use super::*;
use opencode_ui::panel_chrome;

#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    pub target_agent: String,
    pub connection_id: Option<String>,
    pub connection_revision: Option<Value>,
    pub model: String,
    pub effort: String,
    pub antigravity_native_effort: bool,
    pub models_data: Value,
    pub models_loading: bool,
    pub models_generation: u64,
    pub include_git: bool,
    pub keep_worktree: bool,
    pub note: TextEdit,
    pub busy: bool,
}

fn effort_label(v: &str) -> &str {
    match v {
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" | "extra_high" => "Extra High",
        "max" => "Max",
        "ultra" => "Ultra",
        "none" => "None",
        "auto" => "Auto",
        other => other,
    }
}

fn is_target_antigravity(s: &Desktop) -> bool {
    if s.handoff.models_data["providerId"] == "antigravity" {
        return true;
    }
    items(&s.catalog["agents"])
        .iter()
        .any(|a| a["id"] == s.handoff.target_agent && a["providerId"] == "antigravity")
}

fn selected_model_entry(s: &Desktop) -> Option<&Value> {
    let list = items(&s.handoff.models_data["models"]);
    if !s.handoff.model.is_empty()
        && let Some(m) = list.iter().find(|m| m["id"] == s.handoff.model)
    {
        return Some(m);
    }
    let def = str_at(&s.handoff.models_data, "defaultModel");
    list.iter()
        .find(|m| m["id"] == def)
        .or_else(|| list.first())
}

fn fetch_models(s: &mut Desktop, refresh: bool) {
    let Some(cur) = s.current() else {
        return;
    };
    let project_id = str_at(cur, "projectId").to_owned();
    let agent_id = s.handoff.target_agent.clone();
    if project_id.is_empty() || agent_id.is_empty() {
        return;
    }
    s.handoff.models_generation += 1;
    let generation = s.handoff.models_generation;
    s.handoff.models_loading = true;
    let target = if let Some(cid) = &s.handoff.connection_id {
        json!({
            "connectionId": cid,
            "connectionRevision": s.handoff.connection_revision.clone().unwrap_or(Value::Null),
        })
    } else {
        json!({ "connectionId": Value::Null, "connectionRevision": Value::Null })
    };
    let mut input = json!({
        "projectId": project_id,
        "agentInstanceId": agent_id,
        "target": target,
    });
    if refresh {
        input["refresh"] = json!(true);
    }
    s.command(Action::HandoffModels(generation), "models", input);
}

pub(crate) fn models_loaded(s: &mut Desktop, generation: u64, data: Value, error: &str) {
    if generation != s.handoff.models_generation {
        return;
    }
    s.handoff.models_loading = false;
    if !error.is_empty() {
        s.handoff.models_data = json!({ "error": error });
        s.handoff.model.clear();
        s.handoff.effort.clear();
        return;
    }
    s.handoff.models_data = data;
    let list = items(&s.handoff.models_data["models"]);
    let chosen = list
        .iter()
        .find(|m| m["id"] == s.handoff.model && !s.handoff.model.is_empty())
        .or_else(|| {
            let def = str_at(&s.handoff.models_data, "defaultModel");
            list.iter().find(|m| m["id"] == def)
        })
        .or_else(|| list.first());
    if let Some(m) = chosen {
        let model_id = str_at(m, "id").to_owned();
        let efforts = items(&m["reasoningEfforts"]);
        let def_effort = m["defaultReasoningEffort"]
            .as_str()
            .or_else(|| efforts.first().and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        let is_agy = is_target_antigravity(s);
        s.handoff.model = model_id;
        if is_agy {
            if s.handoff.antigravity_native_effort
                || (!s.handoff.effort.is_empty()
                    && !efforts.iter().any(|e| e == s.handoff.effort.as_str()))
            {
                s.handoff.effort.clear();
                s.handoff.antigravity_native_effort = true;
            }
        } else if s.handoff.effort.is_empty()
            || !efforts.iter().any(|e| e == s.handoff.effort.as_str())
        {
            s.handoff.effort = def_effort;
        }
    } else {
        s.handoff.model.clear();
        s.handoff.effort.clear();
    }
}

pub(crate) fn open(s: &mut Desktop, tx: &mut Tx) {
    let Some(cur) = s.current() else {
        return;
    };
    let current_agent = str_at(cur, "agentInstanceId").to_owned();
    let other = items(&s.catalog["agents"])
        .iter()
        .find(|a| a["enabled"] == true && a["id"] != current_agent)
        .or_else(|| {
            items(&s.catalog["agents"])
                .iter()
                .find(|a| a["enabled"] == true)
        })
        .map(|a| str_at(a, "id").to_owned())
        .unwrap_or_default();
    if other.is_empty() {
        s.flash_toast("请先在「Harness 管理」中启用可用的 Agent CLI", "warn", tx);
        return;
    }
    let has_wt = !str_at(cur, "worktreeBranch").is_empty();
    let generation = s.handoff.models_generation + 1;
    s.handoff = State {
        open: true,
        target_agent: other,
        connection_id: None,
        connection_revision: None,
        model: String::new(),
        effort: String::new(),
        antigravity_native_effort: true,
        models_data: Value::Null,
        models_loading: false,
        models_generation: generation,
        include_git: true,
        keep_worktree: has_wt,
        note: TextEdit::new(""),
        busy: false,
    };
    s.searching = false;
    s.runner.open = false;
    s.attention_open = false;
    s.controls.open = None;
    fetch_models(s, false);
    tx.focus_when_shown("handoff-note", false);
    tx.animated();
}

pub(crate) fn close(s: &mut Desktop, tx: &mut Tx) {
    s.handoff.open = false;
    s.handoff.busy = false;
    tx.animated();
}

fn build_excerpt(s: &Desktop) -> String {
    let Some(tl) = &s.timeline else {
        return String::new();
    };
    let mut turns: Vec<(&'static str, String)> = Vec::new();
    for ev in tl.projected.iter().flatten() {
        if let crate::timeline_model::EventData::Message { sender, text, .. } = &ev.data {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let role = match sender {
                crate::timeline_model::Sender::User => "用户",
                crate::timeline_model::Sender::Agent => "原 Agent",
                crate::timeline_model::Sender::System => continue,
            };
            turns.push((role, trimmed.to_owned()));
        }
    }
    let mut selected: Vec<(&'static str, &str)> = Vec::new();
    if turns.len() > 7 {
        selected.push((turns[0].0, turns[0].1.as_str()));
        for (r, t) in &turns[turns.len() - 6..] {
            selected.push((*r, t.as_str()));
        }
    } else {
        for (r, t) in &turns {
            selected.push((*r, t.as_str()));
        }
    }
    let mut out = String::new();
    for (role, text) in selected {
        let piece: String = text.chars().take(1200).collect();
        out.push_str(&format!("**[{role}]**\n{piece}\n\n"));
    }
    if out.chars().count() > 6000 {
        out = out.chars().take(6000).collect();
        out.push_str("\n...(已自动精简较长输出)...");
    }
    out
}

fn build_selection_payload(s: &Desktop, project_id: &str) -> Value {
    if s.handoff.model.is_empty() {
        return Value::Null;
    }
    let is_agy = is_target_antigravity(s);
    let mut sel = json!({
        "projectId": project_id,
        "agentInstanceId": s.handoff.target_agent,
        "sourceConnectionId": Value::Null,
        "sourceConnectionRevision": Value::Null,
        "connectionId": s.handoff.connection_id.as_deref().map(|v| json!(v)).unwrap_or(Value::Null),
        "connectionRevision": s.handoff.connection_revision.clone().unwrap_or(Value::Null),
        "model": s.handoff.model,
        "reasoningEffort": if is_agy && s.handoff.antigravity_native_effort {
            ""
        } else {
            s.handoff.effort.as_str()
        },
    });
    if is_agy {
        sel["antigravityEffortMode"] = json!(if s.handoff.antigravity_native_effort {
            "native"
        } else {
            "explicit"
        });
    }
    sel
}

fn trigger(s: &mut Desktop, auto_send: bool, tx: &mut Tx) {
    if s.handoff.busy {
        return;
    }
    let Some(cur) = s.current().cloned() else {
        return;
    };
    let project_id = str_at(&cur, "projectId").to_owned();
    let target_agent = s.handoff.target_agent.clone();
    if project_id.is_empty() || target_agent.is_empty() {
        s.flash_toast("请选择目标 Agent", "warn", tx);
        return;
    }
    let excerpt = build_excerpt(s);
    let selection = build_selection_payload(s, &project_id);
    s.handoff.busy = true;
    s.error.clear();
    s.command(
        Action::Handoff,
        "session.handoff",
        json!({
            "projectId": project_id,
            "sourceSessionId": s.session,
            "targetAgentId": target_agent,
            "selection": selection,
            "includeGit": s.handoff.include_git,
            "keepWorktree": s.handoff.keep_worktree,
            "note": s.handoff.note.text,
            "excerpt": excerpt,
            "autoSend": auto_send,
        }),
    );
    tx.animated();
}

pub(super) fn dialog(s: &Desktop, p: &Pal, (w, h): (f32, f32)) -> [El; 2] {
    let width = (w - 40.).clamp(340., 590.);
    let cur = s.current();
    let cur_agent_id = cur.map(|c| str_at(c, "agentInstanceId")).unwrap_or("");
    let cur_agent_name = agent(s).map(|a| str_at(a, "displayName")).unwrap_or("当前 Agent");
    let has_wt = cur.is_some_and(|c| !str_at(c, "worktreeBranch").is_empty());

    let enabled: Vec<&Value> = items(&s.catalog["agents"])
        .iter()
        .filter(|a| a["enabled"] == true)
        .collect();

    // 1. Target Agent Chips
    let mut agent_chips = row().w_full().gap(7.).flex_wrap().center_y();
    for a in &enabled {
        let id = str_at(a, "id").to_owned();
        let display = str_at(a, "displayName");
        let is_same = id == cur_agent_id;
        let selected = s.handoff.target_agent == id;
        let chip_label = if is_same {
            format!("{display}（当前）")
        } else {
            display.to_owned()
        };
        let chip = tactile(
            row()
                .key(format!("handoff-agent-{id}"))
                .role("button")
                .focusable(true)
                .label(display.to_owned())
                .h(30.)
                .pl(8.)
                .pr(10.)
                .gap(6.)
                .radius(8.5)
                .center_y()
                .border(
                    1.,
                    if selected {
                        p.info.alpha(if p.dark { 0.65 } else { 0.48 })
                    } else {
                        p.border
                    },
                )
                .fill(if selected {
                    p.info.alpha(if p.dark { 0.16 } else { 0.08 })
                } else {
                    p.text.alpha(if p.dark { 0.03 } else { 0.018 })
                })
                .hover(p.hover),
        )
        .child(logo(s, p, &json!({"agentInstanceId": id}), 14.5))
        .child(label(
            &chip_label,
            TextStyle::new(12., if selected { 600. } else { 460. }).lh(16.),
            if selected { p.text } else { p.muted },
        ))
        .children(selected.then(|| icon(&g::CHECK, 12.).color(p.info)))
        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
            if s.handoff.target_agent != id {
                s.handoff.target_agent = id.clone();
                s.handoff.connection_id = None;
                s.handoff.connection_revision = None;
                s.handoff.model.clear();
                s.handoff.effort.clear();
                s.handoff.antigravity_native_effort = true;
                s.handoff.models_data = Value::Null;
                fetch_models(s, false);
                tx.animated();
            }
        });
        agent_chips = agent_chips.child(chip);
    }

    // 2. Account / Connection selector (shown when target Agent has multiple accounts)
    let accounts_list = items(&s.handoff.models_data["accounts"]);
    let account_section = (accounts_list.len() > 1).then(|| {
        let mut row_el = row().w_full().gap(6.).flex_wrap().center_y();
        for (idx, acc) in accounts_list.iter().enumerate() {
            let cid = acc["connectionId"].as_str().map(str::to_owned);
            let crev = if acc["connectionRevision"].is_null() {
                None
            } else {
                Some(acc["connectionRevision"].clone())
            };
            let acc_name = str_at(acc, "name");
            let kind = str_at(acc, "kind");
            let selected = s.handoff.connection_id == cid && s.handoff.connection_revision == crev;
            let pill_text = if cid.is_none() {
                "原生默认".to_owned()
            } else {
                acc_name.to_owned()
            };
            row_el = row_el.child(
                tactile(
                    row()
                        .key(format!("handoff-account-{idx}"))
                        .role("button")
                        .focusable(true)
                        .label(pill_text.clone())
                        .h(26.)
                        .px(9.)
                        .gap(5.)
                        .radius(7.)
                        .center_y()
                        .border(
                            1.,
                            if selected {
                                p.info.alpha(if p.dark { 0.58 } else { 0.44 })
                            } else {
                                p.border_muted
                            },
                        )
                        .fill(if selected {
                            p.info.alpha(if p.dark { 0.15 } else { 0.08 })
                        } else {
                            p.text.alpha(if p.dark { 0.025 } else { 0.015 })
                        })
                        .hover(p.hover),
                )
                .child(icon(&g::USER_ROUND, 11.5).color(if selected { p.info } else { p.faint }))
                .child(label(
                    &pill_text,
                    TextStyle::new(11.5, if selected { 580. } else { 450. }).lh(15.),
                    if selected { p.text } else { p.muted },
                ))
                .children((cid.is_some() && !kind.is_empty()).then(|| {
                    label(kind, TextStyle::new(10., 450.).lh(13.), p.faint)
                }))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    if s.handoff.connection_id != cid || s.handoff.connection_revision != crev {
                        s.handoff.connection_id = cid.clone();
                        s.handoff.connection_revision = crev.clone();
                        s.handoff.model.clear();
                        s.handoff.effort.clear();
                        s.handoff.antigravity_native_effort = true;
                        fetch_models(s, false);
                        tx.animated();
                    }
                }),
            );
        }
        col()
            .key("handoff-account-section")
            .w_full()
            .gap(6.)
            .child(label("账号 / 供应商", TextStyle::new(11.5, 580.).lh(16.), p.muted))
            .child(row_el)
    });

    // 3. Model & Reasoning Effort section
    let models_list = items(&s.handoff.models_data["models"]);
    let model_err = str_at(&s.handoff.models_data, "error");
    let model_body = if s.handoff.models_loading {
        row()
            .w_full()
            .h(38.)
            .px(10.)
            .gap(8.)
            .center_y()
            .radius(9.)
            .border(1., p.border_muted)
            .fill(p.text.alpha(if p.dark { 0.025 } else { 0.015 }))
            .child(
                icon(&g::LOADER_CIRCLE, 13.)
                    .color(p.info)
                    .sequence(Sequence::new(motion::SPIN).repeating().fps(30.)),
            )
            .child(label("正在读取该 Agent 的可用模型与推理档位…", SMALL, p.faint))
    } else if !models_list.is_empty() {
        let mut grid = row().w_full().gap(6.).flex_wrap().center_y();
        for (idx, m) in models_list.iter().enumerate() {
            let mid = str_at(m, "id").to_owned();
            let display = {
                let d = str_at(m, "displayName");
                if d.is_empty() { mid.as_str() } else { d }
            };
            let selected = s.handoff.model == mid;
            let efforts_vec: Vec<String> = items(&m["reasoningEfforts"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let def_eff = m["defaultReasoningEffort"]
                .as_str()
                .or_else(|| efforts_vec.first().map(String::as_str))
                .unwrap_or_default()
                .to_owned();
            grid = grid.child(
                tactile(
                    row()
                        .key(format!("handoff-model-{idx}"))
                        .role("button")
                        .focusable(true)
                        .label(display.to_owned())
                        .help(mid.clone())
                        .h(28.)
                        .px(9.)
                        .gap(5.)
                        .radius(7.5)
                        .center_y()
                        .border(
                            1.,
                            if selected {
                                p.info.alpha(if p.dark { 0.62 } else { 0.48 })
                            } else {
                                p.border_muted
                            },
                        )
                        .fill(if selected {
                            p.info.alpha(if p.dark { 0.16 } else { 0.08 })
                        } else {
                            p.text.alpha(if p.dark { 0.025 } else { 0.015 })
                        })
                        .hover(p.hover),
                )
                .child(label(
                    display,
                    TextStyle::new(11.5, if selected { 600. } else { 460. }).lh(15.),
                    if selected { p.text } else { p.muted },
                ))
                .children(selected.then(|| icon(&g::CHECK, 11.5).color(p.info)))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.handoff.model = mid.clone();
                    if is_target_antigravity(s) {
                        if !s.handoff.antigravity_native_effort
                            && !efforts_vec.iter().any(|e| e == &s.handoff.effort)
                        {
                            s.handoff.effort.clear();
                            s.handoff.antigravity_native_effort = true;
                        }
                    } else if !efforts_vec.iter().any(|e| e == &s.handoff.effort) {
                        s.handoff.effort = def_eff.clone();
                    }
                    tx.animated();
                }),
            );
        }
        scroller("handoff-models-scroll").build::<Desktop>(
            p,
            col().w_full().max_h(112.).shrink(),
            grid,
        )
    } else {
        row()
            .w_full()
            .px(10.)
            .py(8.)
            .gap(7.)
            .center_y()
            .radius(8.)
            .border(1., p.border_muted)
            .fill(p.text.alpha(if p.dark { 0.025 } else { 0.015 }))
            .child(icon(&g::INFO, 13.).color(p.faint))
            .child(label(
                if !model_err.is_empty() {
                    model_err
                } else {
                    "将使用该 Agent 的原生默认模型"
                },
                SMALL,
                p.faint,
            ))
    };

    let model_section = col()
        .key("handoff-model-section")
        .w_full()
        .gap(7.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(label("模型", TextStyle::new(11.5, 580.).lh(16.), p.muted))
                .child(space())
                .child(
                    tactile(
                        row()
                            .key("handoff-refresh-models")
                            .role("button")
                            .focusable(true)
                            .label("刷新模型")
                            .help("重新探测该 Agent 可用模型")
                            .h(22.)
                            .px(6.)
                            .gap(4.)
                            .radius(6.)
                            .center_y()
                            .hover(p.hover),
                    )
                    .child(icon(&g::REFRESH_CW, 11.).color(p.faint))
                    .child(label("刷新", META, p.faint))
                    .on_press(|s: &mut Desktop, tx: &mut Tx| {
                        fetch_models(s, true);
                        tx.animated();
                    }),
                ),
        )
        .child(model_body);

    // 4. Reasoning Effort segmented selector (when selected model supports efforts)
    let effort_section = selected_model_entry(s).and_then(|m| {
        let efforts: Vec<String> = items(&m["reasoningEfforts"])
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if efforts.is_empty() {
            return None;
        }
        let is_agy = is_target_antigravity(s);
        let mut seg = row()
            .key("handoff-effort-segment")
            .center_y()
            .gap(3.)
            .padding(3.)
            .radius(9.)
            .border(1., p.border_muted)
            .fill(p.text.alpha(if p.dark { 0.035 } else { 0.025 }))
            .flex_wrap();

        if is_agy {
            let active = s.handoff.antigravity_native_effort;
            seg = seg.child(
                tactile(
                    row()
                        .key("handoff-effort-native")
                        .role("button")
                        .focusable(true)
                        .label("原生默认")
                        .h(24.)
                        .px(9.)
                        .radius(6.5)
                        .center()
                        .border(
                            1.,
                            if active {
                                p.info.alpha(if p.dark { 0.50 } else { 0.36 })
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                        .fill(if active {
                            if p.dark { p.info.alpha(0.16) } else { p.layer1 }
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(p.hover),
                )
                .child(label(
                    "原生默认",
                    TextStyle::new(11.5, if active { 600. } else { 460. }).lh(15.),
                    if active { p.info } else { p.muted },
                ))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.handoff.antigravity_native_effort = true;
                    s.handoff.effort.clear();
                    tx.animated();
                }),
            );
        }

        for eff in efforts {
            let active = (!is_agy || !s.handoff.antigravity_native_effort)
                && s.handoff.effort == eff;
            let lbl = effort_label(&eff).to_owned();
            let eff_val = eff.clone();
            seg = seg.child(
                tactile(
                    row()
                        .key(format!("handoff-effort-{eff}"))
                        .role("button")
                        .focusable(true)
                        .label(lbl.clone())
                        .h(24.)
                        .px(10.)
                        .radius(6.5)
                        .center()
                        .border(
                            1.,
                            if active {
                                p.info.alpha(if p.dark { 0.50 } else { 0.36 })
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                        .fill(if active {
                            if p.dark { p.info.alpha(0.16) } else { p.layer1 }
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(p.hover),
                )
                .child(label(
                    &lbl,
                    TextStyle::new(11.5, if active { 600. } else { 460. }).lh(15.),
                    if active { p.info } else { p.muted },
                ))
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    s.handoff.antigravity_native_effort = false;
                    s.handoff.effort = eff_val.clone();
                    tx.animated();
                }),
            );
        }

        Some(
            col()
                .key("handoff-effort-section")
                .w_full()
                .gap(6.)
                .child(label("推理强度", TextStyle::new(11.5, 580.).lh(16.), p.muted))
                .child(row().w_full().child(seg)),
        )
    });

    let toggle_row = |key: &'static str,
                      checked: bool,
                      title: &'static str,
                      sub: &'static str,
                      act: fn(&mut Desktop, &mut Tx)| {
        tactile(
            row()
                .key(key)
                .role("button")
                .focusable(true)
                .label(title)
                .w_full()
                .px(10.)
                .py(7.5)
                .gap(9.)
                .radius(9.)
                .center_y()
                .border(1., p.border_muted)
                .fill(p.text.alpha(if p.dark { 0.025 } else { 0.015 }))
                .hover(p.hover),
        )
        .child(
            el().size(15.5, 15.5)
                .radius(4.5)
                .center()
                .border(1., if checked { p.info } else { p.border })
                .fill(if checked { p.info } else { Color::TRANSPARENT })
                .children(checked.then(|| icon(&g::CHECK, 10.5).color(Color::WHITE))),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(1.)
                .child(label(title, TextStyle::new(12., 520.).lh(16.), p.text))
                .child(label(sub, TextStyle::new(11., 430.).lh(14.5), p.faint)),
        )
        .on_press(act)
    };

    let note_field = panel_chrome::filter_field(
        p,
        "handoff-note",
        &s.handoff.note,
        "handoff-note-field",
        "补充交接要求（可选），例如：重点修复编译报错并补齐单测…",
        |s: &mut Desktop| &mut s.handoff.note,
        |s, tx| trigger(s, true, tx),
        |s, tx| {
            s.handoff.note = TextEdit::new("");
            tx.focus("handoff-note", false);
        },
        false,
        |s, ev, tx| {
            if ev.key == Key::Escape {
                close(s, tx);
                return true;
            }
            false
        },
    );

    let busy = s.handoff.busy;
    let footer_bg = if p.dark {
        Color::WHITE.alpha(0.02)
    } else {
        Color::srgb(0xf8fafc)
    };
    let body_content = col()
        .w_full()
        .px(20.)
        .py(15.)
        .gap(13.)
        .child(
            col()
                .w_full()
                .gap(7.)
                .child(label("目标 Agent", TextStyle::new(11.5, 580.).lh(16.), p.muted))
                .child(agent_chips),
        )
        .children(account_section)
        .child(model_section)
        .children(effort_section)
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(label("交接选项", TextStyle::new(11.5, 580.).lh(16.), p.muted))
                .child(toggle_row(
                    "handoff-opt-git",
                    s.handoff.include_git,
                    "附带当前工作区真实 Git 变更摘要",
                    "自动汇总变更文件与 diff 统计，新 Agent 直接掌握最新代码状态",
                    |s, tx| {
                        s.handoff.include_git ^= true;
                        tx.animated();
                    },
                ))
                .children(has_wt.then(|| {
                    toggle_row(
                        "handoff-opt-wt",
                        s.handoff.keep_worktree,
                        "留在当前独立 Worktree 目录继续工作",
                        "无缝继承当前 Worktree 分支与未提交改动，不重新切目录",
                        |s, tx| {
                            s.handoff.keep_worktree ^= true;
                            tx.animated();
                        },
                    )
                })),
        )
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(label("补充交接指令（可选）", TextStyle::new(11.5, 580.).lh(16.), p.muted))
                .child(note_field),
        );

    let max_body_h = (h - 190.).clamp(240., 540.);
    let body_scroll = scroller("handoff-body-scroll").build::<Desktop>(
        p,
        col().w_full().max_h(max_body_h).shrink(),
        body_content,
    );

    let card = col()
        .key("handoff-dialog")
        .role("dialog")
        .label("换 Agent 无缝接力")
        .absolute((w - width) * 0.5, ((h - (max_body_h + 135.)) * 0.4).max(20.))
        .w(width)
        .clip_soft(0.)
        .fill(p.layer1)
        .radius(16.)
        .border(1., if p.dark { Color::WHITE.alpha(0.11) } else { p.border })
        .box_shadow(shadow(p, 22., 64., 0.16, 0.58))
        .child(
            row()
                .w_full()
                .px(20.)
                .py(15.)
                .center_y()
                .gap(11.)
                .fill(footer_bg)
                .child(
                    el().size(32., 32.)
                        .radius(9.)
                        .center()
                        .border(1., p.info.alpha(if p.dark { 0.30 } else { 0.20 }))
                        .fill(p.info.alpha(if p.dark { 0.15 } else { 0.08 }))
                        .child(icon(&g::ARROW_RIGHT_LEFT, 15.).color(p.info)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(label("换 Agent 无缝接力", TITLE, p.text))
                        .child(label(
                            &format!("从 {cur_agent_name} 交接上下文与代码改动，自选目标模型与推理强度"),
                            SMALL,
                            p.faint,
                        )),
                )
                .child(button(p, "handoff-close", "关闭", &g::X, false, close)),
        )
        .child(rune::hairline(p.border_muted).w_full())
        .child(body_scroll)
        .child(rune::hairline(p.border_muted).w_full())
        .child(
            row()
                .w_full()
                .px(20.)
                .py(13.)
                .gap(8.)
                .center_y()
                .fill(footer_bg)
                .child(label("原会话完整保留", META, p.faint))
                .child(space())
                .child(
                    tactile(
                        row()
                            .key("handoff-draft-btn")
                            .role("button")
                            .focusable(!busy)
                            .label("仅填入草稿")
                            .h(32.)
                            .px(13.)
                            .radius(8.)
                            .center()
                            .border(1., p.border)
                            .fill(p.layer1)
                            .hover(p.hover),
                    )
                    .child(label("仅填入草稿", TextStyle::new(12.5, 500.).lh(17.), p.muted))
                    .on_press(|s: &mut Desktop, tx: &mut Tx| trigger(s, false, tx)),
                )
                .child(
                    tactile(
                        row()
                            .key("handoff-send-btn")
                            .role("button")
                            .focusable(!busy)
                            .label("立即接力并开始")
                            .h(32.)
                            .px(15.)
                            .gap(6.)
                            .radius(8.)
                            .center()
                            .linear_gradient(
                                135_f32.to_radians(),
                                if busy {
                                    [(0., p.info.alpha(0.45)), (1., p.info.alpha(0.45))]
                                } else {
                                    [(0., Color::srgb(0x2563eb)), (1., Color::srgb(0x4f46e5))]
                                },
                            )
                            .box_shadow(Shadow {
                                y: 2.,
                                blur: 10.,
                                color: p.info.alpha(0.24),
                                ..Default::default()
                            }),
                    )
                    .child(icon(&g::ARROW_RIGHT, 13.5).color(Color::WHITE))
                    .child(label(
                        if busy {
                            "正在交接…"
                        } else {
                            "立即接力并开始"
                        },
                        TextStyle::new(12.5, 600.).lh(17.),
                        Color::WHITE,
                    ))
                    .on_press(|s: &mut Desktop, tx: &mut Tx| trigger(s, true, tx)),
                ),
        )
        .modal_tx(true, close)
        .transition(opencode_ui::dialog::transition());

    [
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(p.scrim)
            .on_press(close),
        card,
    ]
}
