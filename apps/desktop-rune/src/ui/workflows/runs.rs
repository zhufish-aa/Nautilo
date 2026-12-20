use super::inspector::{heading, help, segments, select};
use super::*;
pub(super) fn terminal(k: &str) -> bool {
    matches!(k, "completed" | "cancelled" | "failed" | "needs_decision")
}
pub(super) fn status(k: &str) -> &str {
    match k {
        "ready" => "等待派发",
        "starting" => "派发中",
        "running" => "执行中",
        "waiting_submission" => "待补交",
        "completed" => "已完成",
        "failed" => "执行失败",
        "cancelled" => "已停止",
        "paused" => "调度已暂停",
        "needs_decision" => "需要判断",
        "waiting_join" => "等待汇合",
        "waiting_approval" => "等待批准",
        "waiting_retry" => "等待重试",
        "verifying" => "验收中",
        "finalizing" => "最终验收中",
        _ => k,
    }
}
fn event_text(e: &Value, d: &Value) -> String {
    let k = st(e, "type");
    let id = st(e, "nodeId");
    let data = &e["data"];
    if k == "edge.traversed" {
        return format!("{} → {}", name(d, id), name(d, st(data, "target")));
    }
    if k == "join.progress" {
        return format!(
            "{} · 已收到 {}/{} 路结果",
            name(d, st(data, "nodeId")),
            data["received"],
            data["required"]
        );
    }
    let t = match k {
        "workflow.started" => "流程已启动",
        "workflow.completed" => "流程已完成",
        "workflow.returned" => "结果已交回主会话",
        "workflow.paused" => "新任务的派发已暂停",
        "workflow.resumed" => "已恢复派发",
        "workflow.cancelled" => "流程已停止",
        "workflow.child_started" => "子流程已启动",
        "workflow.needs_decision" => "流程需要主 Agent 接手判断",
        "node.activated" => "已就绪",
        "node.dispatched" => "开始执行",
        "node.submitted" => "已提交命名出口与结果",
        "node.distributed" => "已将结果分发到各出口",
        "node.completed" => "已完成",
        "node.failed" => "执行失败",
        "node.approved" => "已批准",
        "node.skipped" => "已跳过",
        "node.retrying" => "开始重试",
        "node.retry_available" => "等待重试",
        "node.waiting_approval" => "等待批准",
        "join.completed" => "已汇合",
        _ => e["message"].as_str().unwrap_or(k),
    };
    if id.is_empty() {
        t.into()
    } else {
        format!("{} · {t}", name(d, id))
    }
}
fn project(run: &Value, index: Option<usize>) -> Vec<Value> {
    let mut instances = if index.is_none() {
        items(&run["instances"]).to_vec()
    } else {
        vec![]
    };
    let events = items(&run["events"]);
    for event in events.iter().take(index.map_or(events.len(), |i| i + 1)) {
        let k = st(event, "type");
        let data = &event["data"];
        if matches!(k, "join.progress" | "join.completed") {
            let nid = if k == "join.progress" {
                st(data, "nodeId")
            } else {
                st(event, "nodeId")
            };
            let key = format!("join:{}:{nid}", st(data, "batchId"));
            instances.retain(|x| x["id"] != key);
            if k == "join.progress"
                && (index.is_some() || matches!(st(run, "status"), "running" | "paused"))
            {
                instances.push(json!({"id":key,"nodeId":nid,"status":"waiting_join","attempt":1,"iteration":1,"incoming":data,"createdAt":event["timestamp"]}))
            }
        }
        if index.is_none() {
            continue;
        }
        if matches!(k, "workflow.cancelled" | "workflow.needs_decision") {
            for inst in &mut instances {
                if !terminal(st(inst, "status")) {
                    inst["status"] = json!("cancelled")
                }
            }
        }
        let Some(source) = items(&run["instances"])
            .iter()
            .find(|x| x["id"] == event["instanceId"])
        else {
            continue;
        };
        if k == "node.activated" {
            instances.push(json!({"id":source["id"],"nodeId":source["nodeId"],"attempt":1,"iteration":source["iteration"],"incoming":source["incoming"],"prompt":source["prompt"],"status":"ready","createdAt":event["timestamp"]}))
        }
        let Some(v) = instances.iter_mut().find(|x| x["id"] == source["id"]) else {
            continue;
        };
        let state = match k {
            "node.dispatched" => Some("running"),
            "node.waiting_subworkflow" | "node.waiting_submission" => Some("waiting_submission"),
            "node.waiting_approval" => Some("waiting_approval"),
            "node.retry_available" => Some("waiting_retry"),
            "node.approved" => Some("ready"),
            "node.completed" | "node.skipped" => Some("completed"),
            "node.failed" => Some("failed"),
            "node.cancelled" => Some("cancelled"),
            "node.waiting_verification" | "node.verification_started" => Some("verifying"),
            "node.retrying" => {
                for key in [
                    "error",
                    "runId",
                    "nativeWork",
                    "completedAt",
                    "branches",
                    "result",
                    "childRunId",
                ] {
                    remove(v, key)
                }
                v["attempt"] = json!(v["attempt"].as_u64().unwrap_or(1) + 1);
                Some("ready")
            }
            _ => None,
        };
        if let Some(k) = state {
            v["status"] = json!(k)
        }
        for key in [
            "acceptance",
            "workspace",
            "prompt",
            "sessionId",
            "runId",
            "nativeWork",
            "taskText",
            "iteration",
            "attempt",
            "incoming",
            "childRunId",
        ] {
            if !data[key].is_null() {
                v[key] = data[key].clone()
            }
        }
        if matches!(k, "node.submitted" | "node.distributed") {
            for key in ["branches", "result"] {
                v[key] = if data[key].is_null() {
                    source[key].clone()
                } else {
                    data[key].clone()
                }
            }
        }
        if matches!(k, "node.failed" | "node.retry_available") {
            v["error"] = event["message"].clone()
        }
        if k == "node.native_children_stopped" {
            v["nativeWork"]["released"] = json!(true)
        }
        if k == "node.native_children_detached" {
            v["nativeWork"]["detached"] = json!(true)
        }
        if terminal(st(v, "status")) {
            v["completedAt"] = event["timestamp"].clone()
        }
        v["updatedAt"] = event["timestamp"].clone()
    }
    instances
}
impl State {
    pub(super) fn observe(&mut self, v: Value, control: bool) {
        if !valid(&v["definition"]) || v["id"] != self.run_id {
            self.error = "暂时无法打开执行记录".into();
            return;
        }
        let first = self.run["id"] != v["id"];
        if first {
            self.run_layout = if v["layout"]["nodes"].is_object() {
                v["layout"].clone()
            } else {
                initial(&v["definition"])
            };
            self.canvas.fit();
            self.tab = "output";
            self.selected.clear();
            self.instance.clear();
            self.approvals = Value::Null;
        }
        if v["workspace"]["stage"] == "waiting_approval"
            || items(&v["instances"])
                .iter()
                .any(|i| i["workspace"]["stage"] == "waiting_approval")
        {
            self.send("approvals", json!({}))
        }
        self.run = v;
        self.projection = project(&self.run, self.playback);
        if first {
            self.selected = self
                .projection
                .last()
                .map(|v| st(v, "nodeId"))
                .unwrap_or_default()
                .to_string()
        }
        if control {
            self.send("list", json!({}))
        }
    }
    pub(super) fn seek(&mut self, idx: Option<usize>) {
        self.playback = idx;
        self.projection = project(&self.run, idx);
        self.instance.clear();
        if let Some(i) = idx
            && let Some(node) = self.run["events"][i]["nodeId"].as_str()
        {
            self.selected = node.to_owned()
        }
    }
    pub(super) fn control(&mut self, k: &str, instance: &str) {
        if !self.running() || self.busy || self.playback.is_some() || self.run["id"] != self.run_id
        {
            return;
        }
        let mut data = json!({"runId":self.run_id,"action":k});
        if !instance.is_empty() {
            data["instanceId"] = json!(instance)
        }
        if matches!(k, "retry_node" | "recheck_workspace") {
            data["confirmed"] = json!(true)
        }
        self.error.clear();
        self.busy = true;
        self.run_request += 1;
        self.send("control", data)
    }
}
fn control(m: &State, p: &Pal, key: &'static str, title: &str, inst: &str, highlight: bool) -> El {
    let id = inst.to_owned();
    let press = move |s: &mut Desktop, _: &mut Tx| {
        let m = &mut s.workflows;
        if matches!(key, "retry_node" | "recheck_workspace") {
            m.dialog = if key == "retry_node" {
                "retry"
            } else {
                "recheck"
            };
            m.confirm = id.clone()
        } else {
            m.control(key, &id)
        }
    };
    show(
        !m.busy && m.playback.is_none(),
        if highlight {
            primary(p, key, title, None, press)
        } else {
            chip(p, key, title, None, false, press)
        },
    )
}
pub(super) fn header(m: &State, p: &Pal, mut root: El, w: f32) -> El {
    let k = st(&m.run, "status");
    let live = m.playback.is_none();
    root = root.child(label(st(m.def(), "name"), TITLE, p.text).grow(1.).min_w(0.));
    if !live {
        root = root.child(chip(
            p,
            "live",
            "回到实时",
            Some(&g::ACTIVITY),
            true,
            |s, _| {
                s.workflows.replaying = false;
                s.workflows.seek(None)
            },
        ))
    }
    if let Some(parent) = m.run["parentRunId"].as_str() {
        let id = parent.to_owned();
        root = root.child(chip(
            p,
            "parent",
            "父流程",
            Some(&g::ARROW_LEFT),
            false,
            move |s, _| inspect(s, &id),
        ))
    }
    root = root.child(chip(
        p,
        "design",
        "返回设计",
        Some(&g::WORKFLOW),
        false,
        |s, _| s.workflows.leave_run(),
    ));
    if w > 640. {
        root = root.child(chip(
            p,
            "definition",
            "流程定义",
            Some(&g::BRACES),
            false,
            |s, _| s.workflows.json_open(),
        ))
    }
    if live && !terminal(k) {
        if k == "paused" {
            root = root.child(control(m, p, "resume", "恢复调度", "", false))
        } else if k == "running" {
            root = root.child(control(m, p, "pause", "暂停调度", "", false))
        }
        root = root.child(show(
            !m.busy,
            tool(p, "stop", "停止流程", &g::SQUARE, |s, _| {
                s.workflows.control("cancel", "")
            }),
        ))
    } else {
        root = root.child(muted_label(p, status(k)))
    }
    root
}
fn stage(v: &str) -> &str {
    match v {
        "preparing" | "unplanned" | "planned" => "正在准备工作区",
        "planning" => "正在固定执行起点",
        "ready" => "工作区已就绪",
        "verifying" => "正在验收变更",
        "waiting_approval" => "验收命令需要批准",
        "waiting_merge" => "变更已验收，等待合并",
        "merging" => "正在合入原项目",
        "passed" => "节点验收通过",
        "complete" => "验收已完成",
        "retained" => "已保留独立成果",
        "failed" => "验收未通过",
        "uncertain" => "执行结果需要核对",
        "cancelled" => "已停止验收",
        _ => v,
    }
}
pub(super) fn banner(m: &State, p: &Pal, mut root: El) -> (El, f32) {
    if m.playback.is_some() {
        return (root, 0.);
    }
    let mut used = 0.;
    let bar = || {
        row()
            .w_full()
            .h(40.)
            .gap(8.)
            .px(14.)
            .center_y()
            .fill(p.info.alpha(0.05))
    };
    if m.run["approvalId"].is_string() {
        root = root.child(
            bar()
                .child(label(
                    "团队配置要求在派发前由你确认这次流程。",
                    SMALL,
                    p.text,
                ))
                .child(space())
                .child(control(m, p, "approve", "批准执行", "", true))
                .child(control(m, p, "reject", "拒绝", "", false)),
        );
        used += 40.
    }
    if let Some(k) = m.run["workspace"]["stage"].as_str() {
        let mut line = bar()
            .child(icon(&g::GIT_BRANCH, 15.).color(p.info))
            .child(label(stage(k), NAV, p.text))
            .child(space());
        line = line.child(chip(
            p,
            "workspace",
            "工作区与验收",
            Some(&g::CHEVRON_RIGHT),
            matches!(k, "waiting_approval" | "waiting_merge"),
            |s, _| s.workflows.dialog = "workspace",
        ));
        root = root.child(line);
        used += 40.
    }
    let pending: Vec<_> = m
        .projection
        .iter()
        .filter(|x| x["workspace"]["stage"] == "waiting_approval")
        .collect();
    if !pending.is_empty() {
        let mut line = bar().child(label(
            &format!("{} 个节点等待验收命令批准", pending.len()),
            NAV,
            p.warning,
        ));
        for v in pending {
            let id = st(v, "nodeId").to_owned();
            let inst = id_of(v).to_owned();
            line = line.child(chip(
                p,
                &inst.clone(),
                name(m.def(), &id.clone()),
                Some(&g::ARROW_RIGHT),
                false,
                move |s, _| {
                    let m = &mut s.workflows;
                    m.select(&id);
                    m.instance = inst.clone();
                    m.tab = "routing"
                },
            ))
        }
        root = root.child(line);
        used += 40.
    }
    (root, used)
}
pub(super) fn bar(m: &State, p: &Pal) -> El {
    let mut top = row()
        .w_full()
        .h(42.)
        .px(12.)
        .gap(6.)
        .center_y()
        .child(icon(&g::WORKFLOW, 14.).color(sub(p)))
        .child(label("执行现场", NAV, p.text))
        .child(muted_label(
            p,
            if m.playback.is_none() {
                "实时"
            } else {
                "回放"
            },
        ))
        .child(space());
    if !items(&m.run["messages"]).is_empty() {
        top = top.child(chip(
            p,
            "messages",
            &format!("会话消息 {}", items(&m.run["messages"]).len()),
            Some(&g::BELL),
            false,
            |s, _| s.workflows.dialog = "messages",
        ))
    }
    top.child(chip(
        p,
        "records",
        &format!(
            "{} · {}",
            time(st(&m.run, "createdAt"), "%m-%d %H:%M"),
            status(st(&m.run, "status"))
        ),
        Some(&g::CHEVRON_DOWN),
        false,
        |s, _| s.workflows.dialog = "runs",
    ))
}
pub(super) fn timeline(m: &State, p: &Pal) -> El {
    let events = items(&m.run["events"]);
    let count = events.len();
    let last = count.saturating_sub(1);
    let i = m.playback.unwrap_or(last);
    let event = events.get(i);
    let title = event
        .map(|v| event_text(v, m.def()))
        .unwrap_or("等待执行事件".into());
    let mut line = row().w_full().gap(3.).center_y();
    for (key, name, g) in [
        ("start", "起始事件", &g::ROTATE_CCW),
        ("prev", "上一步", &g::CHEVRON_LEFT),
        (
            "play",
            if m.replaying {
                "暂停回放"
            } else {
                "播放执行记录"
            },
            if m.replaying { &g::PAUSE } else { &g::PLAY },
        ),
        ("next", "下一步", &g::CHEVRON_RIGHT),
    ] {
        let enabled = count > 0 && !(key == "prev" && i == 0 || key == "next" && i >= last);
        line = line.child(show(
            enabled,
            tool(p, key, name, g, move |s, _| {
                let m = &mut s.workflows;
                if key == "play" {
                    m.replaying = !m.replaying;
                    if m.replaying && i >= last {
                        m.seek(Some(0))
                    }
                    m.next_frame = s.clock + 0.7
                } else {
                    m.replaying = false;
                    m.seek(Some(match key {
                        "prev" => i.saturating_sub(1),
                        "next" => (i + 1).min(last),
                        _ => 0,
                    }))
                }
            }),
        ))
    }
    line = line
        .child(label(
            if m.playback.is_none() {
                "实时"
            } else if m.replaying {
                "回放中"
            } else {
                "已暂停"
            },
            SMALL,
            p.info,
        ))
        .child(space())
        .child(muted_label(p, &format!("{} / {count}", (i + 1).min(count))));
    let track = el()
        .key("playback")
        .h(18.)
        .w_full()
        .center()
        .child(
            row()
                .w_full()
                .h(4.)
                .radius(2.)
                .fill(p.border)
                .child(el().w(0.).grow(i as f32).h(4.).radius(2.).fill(p.info))
                .child(el().w(0.).grow(last.max(1).saturating_sub(i) as f32))
                .inert(),
        )
        .on_drag(move |s: &mut Desktop, d: &mut rune::Drag, tx: &mut Tx| {
            if count > 0 {
                s.workflows.replaying = false;
                s.workflows.seek(Some(
                    ((d.x / d.w).clamp(0., 1.) * last as f32).round() as usize
                ));
                tx.instant()
            }
        });
    col()
        .w_full()
        .h(96.)
        .gap(3.)
        .px(14.)
        .py(6.)
        .child(line)
        .child(label(&title, SMALL, p.muted).help(title.clone()))
        .child(track)
}
fn inspect_artifact(p: &Pal, key: &str, title: &str) -> El {
    let id = key.to_owned();
    chip(
        p,
        &format!("artifact-{key}"),
        title,
        Some(&g::FILE_DIFF),
        false,
        move |s, _| {
            let m = &mut s.workflows;
            let pid = m.run["workspace"]["context"]["artifactProjectRunId"]
                .as_str()
                .or_else(|| m.run["workspace"]["ownerRunId"].as_str())
                .unwrap_or(&m.run_id);
            m.send("artifacts", json!({"projectRunId":pid,"id":id}))
        },
    )
}
fn info(p: &Pal, title: &str, v: &str) -> El {
    col().gap(4.).w_full().child(heading(p, title)).child(
        text(v.to_string())
            .wrap_anywhere()
            .font(NAV)
            .color(p.muted)
            .selectable(true)
            .w_full(),
    )
}
fn pretty(v: &Value) -> String {
    if let Some(t) = v.as_str() {
        t.to_owned()
    } else {
        serde_json::to_string_pretty(v).unwrap_or_default()
    }
}
pub(super) fn artifact(m: &State, p: &Pal) -> El {
    let content = st(&m.artifact, "content");
    let value = serde_json::from_str::<Value>(content).unwrap_or_default();
    let files = items(&value["files"]);
    if files.is_empty() {
        return info(
            p,
            st(&m.artifact, "title"),
            if content.is_empty() {
                "这份记录没有内嵌文本。"
            } else {
                content
            },
        );
    }
    let mut body = col().gap(10.).w_full();
    for (i, f) in files.iter().enumerate() {
        let k = format!("diff-{}-{i}", id_of(&m.artifact));
        let visible = m.expanded.contains(&k) ^ (files.len() <= 3);
        let t = format!(
            "{}    +{}  /  −{}",
            st(f, "path"),
            f["additions"].as_u64().unwrap_or(0),
            f["deletions"].as_u64().unwrap_or(0)
        );
        body = body.child(
            chip(
                p,
                &k.clone(),
                &t,
                Some(&g::FILE_DIFF),
                false,
                move |s, _| {
                    let set = &mut s.workflows.expanded;
                    if !set.remove(&k) {
                        set.insert(k.clone());
                    }
                },
            )
            .w_full()
            .border(1., p.border),
        );
        if visible {
            let diff = st(f, "diff");
            let key = format!("full-{}-{i}", id_of(&m.artifact));
            let partial = diff.len() > 120000 && !m.expanded.contains(&key);
            let text = if diff.is_empty() {
                "二进制文件或无文本差异。"
            } else if partial {
                &diff[..diff.floor_char_boundary(120000)]
            } else {
                diff
            };
            body = body.child(
                rune::text(text.to_owned())
                    .wrap_anywhere()
                    .font(SMALL)
                    .w_full()
                    .color(p.text)
                    .selectable(true)
                    .padding(8.)
                    .fill(p.hover)
                    .radius(8.),
            );
            if partial {
                body = body.child(chip(
                    p,
                    "full",
                    "显示完整差异",
                    None,
                    true,
                    move |s, _| {
                        s.workflows.expanded.insert(key.clone());
                    },
                ))
            }
        }
    }
    body
}
pub(super) fn workspace(m: &State, p: &Pal, w: &Value, id: &str) -> El {
    let k = st(w, "stage");
    let ctx = &w["context"];
    let out = &w["outcome"];
    let mut block = col()
        .w_full()
        .gap(10.)
        .padding(12.)
        .border(1., p.border_muted)
        .radius(11.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(icon(&g::SHIELD_CHECK, 17.).color(p.info))
                .child(label(stage(k), NAV, p.text)),
        )
        .child(help(
            p,
            if ctx["workspaceMode"] == "git_isolated" {
                "独立工作区 · 验收后交给下游"
            } else {
                "沿用项目工作区与验收规则"
            },
        ));
    for (name, key) in [
        ("目录", "workspacePath"),
        ("分支", "branchName"),
        ("合入", "baseBranch"),
        ("提交", "baseCommit"),
    ] {
        if let Some(t) = ctx[key].as_str() {
            block = block.child(info(p, name, t))
        }
    }
    if let Some(key) = out["diffArtifactId"].as_str() {
        block = block.child(inspect_artifact(p, key, "查看变更"))
    }
    for v in items(&out["verificationResults"])
        .iter()
        .chain(items(&out["taskCheckpoint"]["verificationResults"]))
        .chain(items(&out["mergeVerificationResults"]))
    {
        let passed = v["passed"] == true;
        let mut row = row()
            .w_full()
            .center_y()
            .gap(6.)
            .child(
                icon(if passed { &g::CHECK } else { &g::X }, 13.).color(if passed {
                    p.success
                } else {
                    p.danger
                }),
            )
            .child(label(st(v, "commandTemplateId"), SMALL, p.text))
            .child(space());
        if let Some(key) = v["outputArtifactId"].as_str() {
            row = row.child(inspect_artifact(p, key, "查看输出"))
        }
        block = block.child(row)
    }
    if m.playback.is_some() {
        return block;
    }
    if k == "waiting_approval" {
        let ids = items(&ctx["approvalIds"]);
        let list: Vec<_> = items(&m.approvals)
            .iter()
            .filter(|v| ids.contains(&v["id"]))
            .collect();
        let ready = !ids.is_empty()
            && list.len() == ids.len()
            && list.iter().all(|v| v["status"] == "pending");
        for v in list {
            let cmd = if v["command"].is_string() {
                format!(
                    "{} {}",
                    st(v, "command"),
                    items(&v["args"])
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            } else {
                st(v, "summary").to_string()
            };
            block = block.child(info(p, st(v, "cwd"), &cmd))
        }
        if !ready {
            block = block.child(help(p, "正在读取待批准的命令…"))
        }
        block = block.child(
            row()
                .w_full()
                .gap(5.)
                .child(control(m, p, "reject_verification", "拒绝验收", id, false))
                .child(show(
                    ready,
                    control(m, p, "approve_verification", "批准这些命令", id, true),
                )),
        )
    }
    if k == "waiting_merge" && id.is_empty() {
        block = block
            .child(help(p, "也可以保留独立成果，稍后处理。"))
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .child(control(m, p, "reject_merge", "保留成果", id, false))
                    .child(control(m, p, "approve_merge", "合入原项目", id, true)),
            )
    }
    if k == "uncertain" || k == "failed" && id.is_empty() {
        block = block
            .child(control(m, p, "retain_workspace", "保留成果", id, false))
            .child(control(m, p, "recheck_workspace", "重新核对", id, true))
    }
    block
}
pub(super) fn inspector(s: &Desktop, p: &Pal, w: f32) -> El {
    let m = &s.workflows;
    let d = m.def();
    let n = node(d, &m.selected);
    let instances: Vec<_> = m
        .projection
        .iter()
        .filter(|v| v["nodeId"] == m.selected)
        .collect();
    let current = instances
        .iter()
        .find(|v| v["id"] == m.instance)
        .or_else(|| instances.last())
        .copied()
        .unwrap_or(&Value::Null);
    let id = id_of(current);
    let title = n.map(|n| st(n, "name")).unwrap_or("流程执行");
    let mut head = col().w_full().gap(8.).padding(14.).child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(icon(&g::WORKFLOW, 16.).color(p.info))
            .child(label(title, TITLE, p.text))
            .child(space())
            .child(muted_label(p, status(st(current, "status")))),
    );
    let mut actions = row().w_full().gap(5.);
    if let Some(sid) = if n.is_none() {
        m.run["sessionId"].as_str()
    } else {
        current["sessionId"].as_str()
    } {
        let sid = sid.to_owned();
        actions = actions.child(chip(
            p,
            "session",
            if n.is_some() {
                "打开子会话"
            } else {
                "打开主会话"
            },
            Some(&g::ARROW_UP_RIGHT),
            true,
            move |s, _| s.select(sid.clone()),
        ))
    }
    if let Some(child) = current["childRunId"].as_str() {
        let id = child.to_owned();
        actions = actions.child(chip(
            p,
            "child",
            "展开子流程",
            Some(&g::EXTERNAL_LINK),
            true,
            move |s, _| inspect(s, &id),
        ))
    }
    head = head.child(actions).child(select(
        m,
        p,
        "run-node",
        "切换节点",
        &m.selected,
        items(&d["nodes"])
            .iter()
            .map(|n| (id_of(n).to_string(), st(n, "name").into()))
            .collect(),
        |m, k| {
            m.select(k);
            m.tab = "output";
            m.canvas.locate(k)
        },
    ));
    if instances.len() > 1 {
        head = head.child(select(
            m,
            p,
            "run-instance",
            "选择节点执行实例",
            id,
            instances
                .iter()
                .map(|v| {
                    (
                        id_of(v).to_string(),
                        format!("第 {} 次 · {}", v["iteration"], status(st(v, "status"))),
                    )
                })
                .collect(),
            |m, k| m.instance = k.into(),
        ))
    }
    let tab = if matches!(m.tab, "prompt" | "routing") {
        m.tab
    } else {
        "output"
    };
    head = head.child(segments(
        m,
        p,
        "run-tabs",
        tab,
        &[
            ("output", "结果产出"),
            ("prompt", "任务与传入"),
            ("routing", "路由与验收"),
        ],
        |m, k| {
            m.tab = match k {
                "prompt" => "prompt",
                "routing" => "routing",
                _ => "output",
            }
        },
    ));
    let mut body = col().w_full().padding(15.).gap(12.);
    if let Some(e) = current["error"].as_str() {
        body = body.child(
            text(e.to_string())
                .wrap_anywhere()
                .font(NAV)
                .color(p.danger)
                .w_full()
                .selectable(true),
        )
    }
    if current["status"] == "waiting_retry" && m.playback.is_none() {
        body = body
            .child(help(p, "此节点执行中断，等待决定是否重试。"))
            .child(
                row()
                    .gap(6.)
                    .child(control(m, p, "decline_retry", "按失败处理", id, false))
                    .child(control(m, p, "retry_node", "重试节点", id, true)),
            )
    }
    match tab {
        "prompt" => {
            let task = current["taskText"]
                .as_str()
                .or_else(|| current["prompt"].as_str())
                .or_else(|| n.and_then(|v| v["prompt"].as_str()))
                .unwrap_or_default();
            body = body.child(info(p, "任务正文", task));
            if current["prompt"].is_string() && current["prompt"] != task {
                body = body.child(info(p, "完整派发内容", st(current, "prompt")))
            }
            if !current["incoming"].is_null() {
                body = body.child(info(p, "传入内容", &pretty(&current["incoming"])))
            }
        }
        "routing" => {
            if current["workspace"].is_object() {
                body = body.child(workspace(m, p, &current["workspace"], id))
            }
            for (k, t) in [
                ("branches", "命名出口"),
                ("acceptance", "验收结果"),
                ("item", "列表项"),
            ] {
                if !current[k].is_null() {
                    body = body.child(info(p, t, &pretty(&current[k])))
                }
            }
            body = body.child(heading(p, "执行事件"));
            for (idx, e) in items(&m.run["events"]).iter().enumerate().filter(|(i, e)| {
                m.playback.is_none_or(|x| *i <= x)
                    && (e["nodeId"] == m.selected || m.selected.is_empty())
            }) {
                body = body.child(
                    chip(
                        p,
                        &format!("evt-{idx}"),
                        &event_text(e, d),
                        Some(&g::CLOCK),
                        false,
                        move |s, _| {
                            s.workflows.replaying = false;
                            s.workflows.seek(Some(idx))
                        },
                    )
                    .w_full(),
                )
            }
        }
        _ => {
            let result = &current["result"];
            if result.is_null() {
                body = body.child(help(
                    p,
                    if current.is_null() {
                        "流程尚未推进到此节点"
                    } else if current["status"] == "running" {
                        "节点正在执行中，产出提交后将实时展示在这里"
                    } else {
                        "该节点暂未提交结构化结果"
                    },
                ))
            } else {
                let raw = pretty(result);
                body = body.child(
                    row()
                        .w_full()
                        .center_y()
                        .child(heading(p, "产出结果"))
                        .child(space())
                        .child(chip(
                            p,
                            "copy",
                            "复制",
                            Some(&g::COPY),
                            false,
                            move |_, tx| tx.copy(raw.clone()),
                        )),
                );
                if let Some(fields) = result.as_object() {
                    for (k, v) in fields {
                        body = body.child(info(
                            p,
                            match k.as_str() {
                                "summary" => "核心结论",
                                "evidence" => "核对依据",
                                "conclusion" => "结论",
                                "files" => "涉及文件",
                                "risks" => "风险",
                                "recommendations" => "建议",
                                "next_steps" => "后续步骤",
                                x => x,
                            },
                            &pretty(v),
                        ))
                    }
                    body = body.child(chip(
                        p,
                        "raw",
                        "查看原始 JSON",
                        Some(&g::BRACES),
                        false,
                        |s, _| {
                            let set = &mut s.workflows.expanded;
                            if !set.remove("raw") {
                                set.insert("raw".into());
                            }
                        },
                    ));
                    if m.expanded.contains("raw") {
                        body = body.child(info(p, "JSON", &pretty(result)))
                    }
                } else {
                    body = body.child(info(p, "提交结果", &pretty(result)))
                }
            }
            if !current["nativeWork"].is_null() {
                body = body.child(info(p, "原生子 Agent", &pretty(&current["nativeWork"])))
            }
        }
    }
    col()
        .key("run-inspector")
        .w(w)
        .h_full()
        .fill(chrome(p))
        .border(1., p.border_muted)
        .child(head)
        .child(separator(p))
        .child(scroll(p, &format!("run-{}-{id}-{tab}", m.selected), body))
        .child(inspector::resize(p, w))
}
#[test]
fn replay_hides_future_result() {
    let run = json!({"instances":[{"id":"i","nodeId":"a","result":{"summary":"后来"}}],"events":[{"type":"node.activated","instanceId":"i"},{"type":"node.submitted","instanceId":"i"},{"type":"node.completed","instanceId":"i"}]});
    assert!(project(&run, Some(0))[0]["result"].is_null());
    assert_eq!(project(&run, Some(2))[0]["result"]["summary"], "后来")
}
