//! Only explicit local routes and user actions can make requests to Core.
use crate::{
    core::{Core, Result},
    timeline::{items, str_at},
};
use serde_json::{Value, json};
#[derive(Default)]
pub struct Panel {
    pub work: crate::ui::workspace::Tab,
    pub git: crate::ui::changes::State,
    pub terminal: crate::ui::terminal::State,
    pub read: u64,
    pub serial: u64,
    pub page: String,
    pub project: String,
    pub data: Value,
    pub error: String,
    pub preview: Value,
    pub commit: Value,
    pub selected: std::collections::BTreeSet<String>,
    pub message: Option<rune::TextEdit>,
    pub choices: std::collections::HashMap<(String, String), Vec<String>>,
    pub edits: std::collections::HashMap<(String, String), rune::TextEdit>,
}
pub fn title(key: &str) -> &'static str {
    match key {
        "session" | "panel/inspector" => "会话详情",
        "projects" | "project" => "项目",
        "new" => "新任务设置",
        "agents" => "Harness 管理",
        "accounts" => "供应商与账号",
        "plugins" => "插件",
        "skills" => "技能与连接器",
        "mcp" => "MCP 服务",
        "settings" => "设置",
        "permissions" => "权限与安全",
        "session-usage" => "会话用量",
        "usage" => "请求记录",
        "remote" => "远程连接",
        "workflows" | "panel/workflow" => "工作流",
        "teams" => "团队",
        "runs" => "运行记录",
        "tasks" | "panel/dag" => "任务",
        "assistant" => "助手 · 会话动态",
        "panel/source-control" => "Git",
        "panel/tools" => "工具",
        "panel/agents" => "子会话",
        "panel/artifacts" => "文件与产物",
        "panel/terminal" => "终端",
        "panel/browser" => "浏览器",
        _ => "Nautilo",
    }
}
pub fn read(c: &impl Core, v: &Value) -> Result<Value> {
    let session = json!({"sessionId":v["sessionId"]});
    let pid = str_at(v, "projectId");
    let empty = json!({});
    match str_at(v, "page") {
        "project" | "projects" | "new" | "settings" | "panel/agents" | "panel/browser" => {
            Ok(json!([]))
        }
        "session" | "panel/inspector" => crate::native::session(c, pid, str_at(v, "sessionId"))
            .map(|s| crate::native::session_info(&s)),
        "agents" => c.request("provider.catalog", empty),
        "accounts" => account_rows(c),
        "panel/source-control" => c.request("scm.status", session),
        "panel/terminal" => c.request("terminal.list", session),
        "panel/tools" => c.request("session.tools", session),
        "panel/artifacts" => review(c, pid, str_at(v, "sessionId")),
        "panel/workflow" => {
            let runs = c.request("workflow.list", session)?;
            if let Some(first) = items(&runs).first() {
                c.request("workflow.get", json!({"runId":first["id"]}))
            } else {
                Ok(json!({}))
            }
        }
        "workflows" => c.request("workflow.list", empty),
        "runs" => c.request("run.list", empty),
        "session-usage" => crate::native::usage(c, str_at(v, "sessionId")),
        "usage" => c.request("requestLog.list", json!({"limit":80})),
        "plugins" => c.request("plugin.list", empty),
        "mcp" | "skills" => c.request("capability.list", empty),
        "permissions" => c.request("policy.list", empty),
        "teams" => c.request("team.list", empty),
        "remote" => c.request("remote.status", empty),
        "panel/dag" => {
            let current = crate::native::session(c, pid, str_at(v, "sessionId"))?;
            c.request("task.list", json!({"projectRunId":current["projectRunId"]}))
        }
        "tasks" => c.request("projectRun.list", json!({"projectId":pid})),
        "assistant" => c.request("assistant.sessions", empty),
        _ => Err("无法打开该页面".into()),
    }
}
pub(crate) fn inspector(c: &impl Core, v: &Value, sid: &str) -> Result<Value> {
    let current = crate::native::session(c, str_at(v, "projectId"), sid)?;
    let mut accounts = vec![];
    let agents = c.request("agent.list", json!({})).unwrap_or_default();
    let catalog = c.request("provider.catalog", json!({})).unwrap_or_default();
    let connections = c.request("connection.list", json!({})).unwrap_or_default();
    for a in items(&connections).iter().filter(|a| a["enabled"] == true) {
        let url = str_at(a, "baseUrl").trim_end_matches('/');
        let supported = match str_at(a, "kind") {
            "login" => matches!(
                str_at(a, "harness"),
                "codex" | "claude-code" | "antigravity" | "opencode" | "kimi-code"
            ),
            _ => matches!(
                url,
                "https://api.kimi.com/coding"
                    | "https://api.kimi.com/coding/v1"
                    | "https://api.kimi.ai/coding"
                    | "https://api.kimi.ai/coding/v1"
                    | "https://opencode.ai/zen/go/v1"
                    | "https://opencode.ai/inference/go/v1"
                    | "https://opencode.ai/inference/go/openai/v1"
                    | "https://opencode.ai/inference/go/anthropic/v1"
                    | "https://opencode.ai/inference/go/openai-responses/v1"
            ),
        };
        if !supported {
            continue;
        }
        let active = current["connectionId"] == a["id"];
        let revision = if active && !current["connectionRevision"].is_null() {
            &current["connectionRevision"]
        } else {
            &a["revision"]
        };
        accounts.push(json!({"key":format!("connection:{}:{}",a["id"],revision),"active":active,"name":a["name"],"harness":a["harness"],"lookup":{"connectionId":a["id"],"revision":revision}}));
    }
    for a in items(&agents) {
        let active = current["connectionId"].is_null()
            && (current["target"]["instanceId"] == a["id"] || v["agentInstanceId"] == a["id"]);
        let native = a["enabled"] == true
            && crate::settings_api::option(a, "baseUrl")
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty()
            && a["credentialStored"] != true
            && items(&catalog)
                .iter()
                .any(|d| d["providerId"] == a["providerId"] && d["nativeAccountQuota"] == true);
        if !(active && a["providerId"] == "kimi-code"
            || native && (active || crate::settings_api::harness_profile(a)))
        {
            continue;
        }
        let lookup = if active {
            json!({"sessionId":sid})
        } else {
            json!({"agentInstanceId":a["id"]})
        };
        accounts.push(json!({"key":format!("agent:{}:{}",a["id"],a["updatedAt"]),"active":active,"name":a["displayName"],"harness":a["providerId"],"lookup":lookup}));
    }
    Ok(json!({"usage":crate::native::usage(c,sid).unwrap_or_default(),"accounts":accounts}))
}
fn account_rows(c: &impl Core) -> Result<Value> {
    let rows = c.request("connection.list", json!({}))?;
    Ok(Value::Array(items(&rows).iter().map(|v|{
        let models:Vec<_>=items(&v["models"]).iter().map(|m|json!({"id":m["id"],"enabled":m["enabled"]!=false,"displayName":m["displayName"]})).collect();
        json!({"name":v["name"],"id":v["id"],"revision":v["revision"],"enabled":v["enabled"],"models":models,
            "kind":v["kind"],"harness":v["harness"],"protocol":v["protocol"]})
    }).collect()))
}
fn save_model(c: &impl Core, v: &Value) -> Result<Value> {
    let id = str_at(v, "id");
    let target = str_at(v, "model").trim();
    if target.is_empty() || target.chars().any(char::is_control) {
        return Err("请填写有效的模型 ID。".into());
    }
    let mut connection = c.request("connection.get", json!({"connectionId":id}))?;
    if connection["id"] != id || connection["revision"] != v["revision"] || !v["revision"].is_u64()
    {
        return Err("连接已经更新，请刷新再试。".into());
    }
    if connection["models"].is_null() {
        connection["models"] = json!([])
    }
    let models = connection["models"]
        .as_array_mut()
        .ok_or("模型列表不可用")?;
    let current = models.iter_mut().find(|m| m["id"] == target);
    if v["action"] == "addModel" {
        if current.is_some() {
            return Err("模型已在列表中。".into());
        }
        models.push(json!({"id":target,"displayName":target,"enabled":true,"reasoningEfforts":[]}));
    } else {
        let model = current.ok_or("未找到要更新的模型。")?;
        model["enabled"] = json!(v["enabled"].as_bool().ok_or("无效的模型状态。")?);
    }
    c.request(
        "connection.upsert",
        json!({"connection":connection,"expectedRevision":v["revision"]}),
    )?;
    Ok(json!({"listing":account_rows(c)?,"updated":id}))
}
pub fn apply(c: &impl Core, v: &Value) -> Result<Value> {
    let sid = str_at(v, "sessionId");
    let p = str_at(v, "projectId");
    let id = str_at(v, "id");
    if matches!(str_at(v, "action"), "addModel" | "modelEnabled") {
        return save_model(c, v);
    }
    if v["action"] == "pluginEnabled" {
        let enabled = v["enabled"].as_bool().ok_or("请选择插件状态")?;
        c.request(
            "plugin.setEnabled",
            json!({"pluginId":id,"enabled":enabled}),
        )?;
        return c
            .request("plugin.list", json!({}))
            .map(|rows| json!({"listing":rows}));
    }
    if v["action"] == "pluginInstall" {
        let path = str_at(v, "path");
        crate::attachment_files::require_absolute(path)?;
        c.request(
            "plugin.install",
            json!({"source":{"kind":"local","path":path}}),
        )?;
        return c
            .request("plugin.list", json!({}))
            .map(|rows| json!({"listing":rows}));
    }
    if v["action"] == "addHarness" {
        let providers = c.request("provider.catalog", json!({}))?;
        let descriptor = items(&providers)
            .iter()
            .find(|d| d["providerId"] == id)
            .ok_or("未找到对应 Harness")?;
        let executable = str_at(descriptor, "defaultExecutable");
        if executable.is_empty() {
            return Err("该 Harness 没有配置可执行文件。".into());
        }
        let draft = crate::settings_api::harness_default(descriptor, executable);
        let key = str_at(&draft, "id");
        let agents = c.request("agent.list", json!({}))?;
        if items(&agents).iter().any(|a| {
            a["id"] == key || (a["providerId"] == id && crate::settings_api::harness_profile(a))
        }) {
            return Err("该 Harness 已配置。".into());
        }
        let saved = c.request("agent.upsert", draft)?;
        return Ok(json!({"agentInstanceId":saved["id"]}));
    }
    let _session = crate::native::session(c, p, sid)?;
    match str_at(v, "action") {
        "workflowRun" => c
            .request("workflow.get", json!({"runId":id}))
            .map(|run| json!({"listing":run})),
        "gitHistory" => {
            let mut input = json!({"sessionId":sid,"query":v["query"],"limit":50});
            if v["cursor"].is_string() {
                input["cursor"] = v["cursor"].clone()
            }
            c.request("scm.history", input)
                .map(|history| json!({"history":history,"append":v["cursor"].is_string()}))
        }
        "gitChange" => {
            let mut input = v["mutation"].clone();
            input["sessionId"] = json!(sid);
            let result = c.request("scm.mutate", input)?;
            let listing = if result["status"].is_object() {
                result["status"].clone()
            } else {
                c.request("scm.status", json!({"sessionId":sid}))?
            };
            Ok(json!({"listing":listing,"notice":result["output"]}))
        }
        "gitEdit" => {
            let file = c.request("scm.file", json!({"sessionId":sid,"path":v["path"]}))?;
            if file["editable"] != true {
                return Err("无法编辑二进制文件、特殊文件或过大的文件。".into());
            }
            Ok(json!({"edit":file}))
        }
        "gitSave" => {
            let result=c.request("scm.save",json!({"sessionId":sid,"path":v["path"],"fileVersion":v["fileVersion"],"content":v["content"],"resolution":"edited"}))?;
            let listing = if v["review"] == true {
                review(c, p, sid)?
            } else {
                result["status"].clone()
            };
            Ok(json!({"listing":listing,"saved":true,"notice":result["warning"]}))
        }
        "gitRevert" => {
            let file = c.request("scm.file", json!({"sessionId":sid,"path":v["path"]}))?;
            if file["editable"] != true || file["conflict"] == true {
                return Err("此文件无法安全撤销。".into());
            }
            let content = file["working"]["content"]
                .as_str()
                .and_then(|text| crate::ui::revert::reverse(text, &v["entry"]))
                .ok_or("改动已发生变化或无法唯一定位，已保留工作区内容。")?;
            c.request("scm.save",json!({"sessionId":sid,"path":v["path"],"fileVersion":file["token"],"content":content,"resolution":"edited"}))?;
            Ok(json!({"listing":review(c,p,sid)?,"notice":"已撤销此文件改动"}))
        }
        "gitFiles" => c
            .request("scm.commit", json!({"sessionId":sid,"hash":id}))
            .map(|v| json!({"commit":v})),
        "gitPreview" => {
            let path = str_at(v, "path");
            let result = if !id.is_empty() {
                c.request(
                    "scm.commitDiff",
                    json!({"sessionId":sid,"hash":id,"path":path}),
                )?
            } else {
                c.request(
                    "scm.diff",
                    json!({"sessionId":sid,"path":path,"source":v["source"]}),
                )?
            };
            Ok(json!({"preview":result}))
        }
        "gitCommit" => {
            if items(&v["paths"]).is_empty() || str_at(v, "message").trim().is_empty() {
                return Err("请勾选文件并填写提交说明。".into());
            }
            let result=c.request("scm.mutate",json!({"sessionId":sid,"token":v["token"],"action":"commit","paths":v["paths"],"message":v["message"]}))?;
            Ok(json!({"listing":result["status"],"committed":true}))
        }
        "gitStashList" => {
            let root = repo_root(c, p, sid)?;
            Ok(json!({"stashes": list_stashes(&root)?}))
        }
        "gitStashOp" => {
            let root = repo_root(c, p, sid)?;
            let op = str_at(v, "op");
            let notice = match op {
                "push" => {
                    let msg = str_at(v, "message").trim();
                    if msg.is_empty() {
                        run_cli(&root, "git", &["stash", "push", "-u"])?;
                    } else {
                        run_cli(&root, "git", &["stash", "push", "-u", "-m", msg])?;
                    }
                    "已储藏当前工作区更改"
                }
                "pop" | "apply" | "drop" => {
                    let stash_ref = str_at(v, "ref");
                    if !stash_ref.starts_with("stash@{") || !stash_ref.ends_with('}') {
                        return Err("无效的储藏项引用。".into());
                    }
                    run_cli(&root, "git", &["stash", op, stash_ref])?;
                    match op {
                        "pop" => "已弹出储藏并应用到工作区",
                        "apply" => "已应用储藏到工作区",
                        _ => "已删除储藏项",
                    }
                }
                _ => return Err("不支持的储藏操作。".into()),
            };
            let listing = c.request("scm.status", json!({"sessionId": sid}))?;
            let stashes = list_stashes(&root).unwrap_or_else(|_| json!([]));
            Ok(json!({"listing": listing, "stashes": stashes, "notice": notice}))
        }
        "gitRebase" => {
            let root = repo_root(c, p, sid)?;
            let op = str_at(v, "op");
            let (out_res, ok_notice) = match op {
                "start" => {
                    let target = str_at(v, "target").trim();
                    if target.is_empty() || target.starts_with('-') {
                        return Err("请输入有效的目标分支或提交。".into());
                    }
                    (
                        run_cli(&root, "git", &["rebase", target]),
                        format!("已完成变基到 {target}"),
                    )
                }
                "continue" => (
                    run_cli(&root, "git", &["-c", "core.editor=true", "rebase", "--continue"]),
                    "已继续变基".into(),
                ),
                "abort" => (
                    run_cli(&root, "git", &["rebase", "--abort"]),
                    "已中止变基并恢复原状态".into(),
                ),
                "skip" => (
                    run_cli(&root, "git", &["rebase", "--skip"]),
                    "已跳过当前冲突提交".into(),
                ),
                "cherry-pick-continue" => (
                    run_cli(&root, "git", &["-c", "core.editor=true", "cherry-pick", "--continue"]),
                    "已继续 Cherry-pick".into(),
                ),
                "cherry-pick-abort" => (
                    run_cli(&root, "git", &["cherry-pick", "--abort"]),
                    "已中止 Cherry-pick".into(),
                ),
                "merge-abort" => (
                    run_cli(&root, "git", &["merge", "--abort"]),
                    "已中止合并".into(),
                ),
                _ => return Err("不支持的变基操作。".into()),
            };
            let listing = c.request("scm.status", json!({"sessionId": sid}))?;
            match out_res {
                Ok(_) => Ok(json!({"listing": listing, "notice": ok_notice})),
                Err(err) => {
                    // Refresh status even when rebase stops on conflicts so user sees conflicted files.
                    if listing["operation"].is_string() {
                        Ok(json!({"listing": listing, "notice": format!("变基暂停（存在冲突，请在下方解决后点击继续）：{err}")}))
                    } else {
                        Err(err)
                    }
                }
            }
        }
        "gitPrStatus" => {
            let root = repo_root(c, p, sid)?;
            Ok(json!({"prInfo": pr_status(&root)}))
        }
        "gitPrCreate" => {
            let root = repo_root(c, p, sid)?;
            let title = str_at(v, "title").trim();
            if title.is_empty() {
                return Err("请填写 Pull Request 标题。".into());
            }
            let body = str_at(v, "body");
            let base = str_at(v, "base").trim();
            let draft = v["draft"] == true;
            let mut args: Vec<&str> = vec!["pr", "create", "--title", title, "--body", body];
            if !base.is_empty() {
                args.push("--base");
                args.push(base);
            }
            if draft {
                args.push("--draft");
            }
            let url = run_cli(&root, "gh", &args)?;
            let url = url.trim().to_owned();
            let info = pr_status(&root);
            Ok(json!({
                "prInfo": info,
                "prCreatedUrl": url,
                "notice": if url.is_empty() { "Pull Request 已创建".into() } else { format!("PR 已创建：{url}") }
            }))
        }

        "approval" => {
            let all = c.request("approval.list", json!({"status":"pending"}))?;
            if !items(&all)
                .iter()
                .any(|r| r["sessionId"] == sid && r["id"] == id)
            {
                return Err("审批已失效。".into());
            }
            let decision = str_at(v, "decision");
            if !matches!(decision, "approved" | "rejected") {
                return Err("无效的审批选项。".into());
            }
            let scope = match str_at(v, "scope") {
                "" => "once",
                other => other,
            };
            c.request(
                "approval.resolve",
                json!({"approvalId":id,"decision":decision,"scope":scope}),
            )
        }
        "respond" => {
            let all = c.request(
                "interaction.list",
                json!({"sessionId":sid,"status":"pending"}),
            )?;
            if !items(&all)
                .iter()
                .any(|r| r["sessionId"] == sid && r["id"] == id)
            {
                return Err("请求已失效。".into());
            }
            let outcome = match str_at(v, "outcome") {
                "" => "selected",
                other => other,
            };
            let mut reply = json!({"interactionId":id,"outcome":outcome});
            if outcome != "cancelled" {
                if v["answers"].is_object() {
                    reply["answers"] = v["answers"].clone()
                } else if !v["optionId"].is_null() {
                    reply["optionId"] = v["optionId"].clone()
                }
            }
            c.request("interaction.respond", reply)
        }
        "removeProject" => {
            let pid = str_at(v, "id");
            if pid.is_empty() {
                return Err("缺少项目 ID".into());
            }
            c.request("project.remove", json!({"projectId": pid}))?;
            Ok(json!({"listing": [], "removedProject": pid}))
        }
        _ => Err("不支持该操作".into()),
    }
}
fn review(c: &impl Core, pid: &str, sid: &str) -> Result<Value> {
    let rows = c.request("session.list", json!({"projectId":pid}))?;
    if !items(&rows).iter().any(|v| v["id"] == sid) {
        return Err("未找到当前会话。".into());
    }
    let projects = c.request("project.list", json!({}))?;
    let root = items(&projects)
        .iter()
        .find(|v| v["id"] == pid)
        .map(|v| str_at(v, "rootPath"))
        .unwrap_or_default();
    let mut records = vec![];
    let mut files = std::collections::BTreeMap::<String, Value>::new();
    let mut ids = vec![sid.to_string()];
    let mut index = 0;
    while index < ids.len() {
        let id = ids[index].clone();
        index += 1;
        for row in items(&rows).iter().filter(|v| v["parentSessionId"] == id) {
            let child = str_at(row, "id").to_owned();
            if !ids.contains(&child) {
                ids.push(child)
            }
        }
        let timeline = c.request("session.timeline.open", json!({"sessionId":id}))?;
        for block in items(&timeline["blocks"]) {
            for event in [&block["content"], &block["result"]] {
                let payload = &event["payload"];
                let patches = if event["type"] == "file.changed" {
                    items(&payload["files"])
                } else {
                    &[]
                };
                for f in patches.iter().chain(payload.get("fileDiff")) {
                    let raw = str_at(f, "path");
                    if raw.is_empty() {
                        continue;
                    }
                    let path = std::path::Path::new(raw);
                    let relative = path
                        .strip_prefix(root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let mut file = f.clone();
                    file["path"] = json!(relative);
                    file["sessionId"] = json!(id);
                    records.push(file.clone());
                    if let Some(previous) = files.get(&relative) {
                        if previous["diff"].is_string() && file["after"].is_string() {
                            continue;
                        }
                        if previous["after"].is_string() && file["after"].is_string() {
                            let mut edits = previous["fragments"]
                                .as_array()
                                .cloned()
                                .unwrap_or_else(|| vec![previous.clone()]);
                            edits.push(file.clone());
                            file["fragments"] = json!(edits);
                        }
                        if previous["after"].is_string() && previous["after"] == file["before"] {
                            file["before"] = previous["before"].clone();
                        } else if !file["diff"].is_string()
                            && !file["after"].is_string()
                            && file["comparisonUnavailable"] != true
                        {
                            continue;
                        }
                    }
                    files.insert(relative, file);
                }
            }
        }
    }
    let artifacts = c
        .request("artifact.list", json!({"sessionId":sid}))
        .unwrap_or_default();
    Ok(
        json!({"files":files.into_values().collect::<Vec<_>>(),"records":records,"artifacts":artifacts}),
    )
}

fn repo_root(c: &impl Core, pid: &str, sid: &str) -> Result<String> {
    if let Ok(status) = c.request("scm.status", json!({"sessionId": sid}))
        && let Some(root) = status["rootPath"].as_str().filter(|s| !s.is_empty())
    {
        return Ok(root.to_owned());
    }
    let projects = c.request("project.list", json!({}))?;
    items(&projects)
        .iter()
        .find(|v| v["id"] == pid)
        .and_then(|v| v["rootPath"].as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "无法解析当前仓库目录。".into())
}

fn run_cli(root: &str, bin: &str, args: &[&str]) -> Result<String> {
    let mut cmd = std::process::Command::new(bin);
    cmd.current_dir(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("无法执行 {bin}：{e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let msg = stderr.trim();
        let fallback = stdout.trim();
        Err(if !msg.is_empty() {
            msg.to_owned()
        } else if !fallback.is_empty() {
            fallback.to_owned()
        } else {
            format!("{bin} 退出码 {:?}", out.status.code())
        })
    }
}

fn list_stashes(root: &str) -> Result<Value> {
    let raw = run_cli(root, "git", &["stash", "list", "--format=%gd%x1f%gs%x1f%cr"])?;
    let rows: Vec<Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut parts = l.split('\x1f');
            let r = parts.next().unwrap_or("").trim();
            let msg = parts.next().unwrap_or("").trim();
            let age = parts.next().unwrap_or("").trim();
            json!({"ref": r, "message": msg, "age": age})
        })
        .collect();
    Ok(Value::Array(rows))
}

fn remote_compare_url(root: &str, branch: &str) -> Option<String> {
    let raw = run_cli(root, "git", &["remote", "get-url", "origin"]).ok()?;
    let url = raw.trim().trim_end_matches(".git");
    let https = if let Some(rest) = url.strip_prefix("git@github.com:") {
        format!("https://github.com/{rest}")
    } else if url.starts_with("https://github.com/") || url.starts_with("http://github.com/") {
        url.to_owned()
    } else {
        return None;
    };
    if branch.is_empty() {
        Some(format!("{https}/pulls"))
    } else {
        Some(format!("{https}/compare/{branch}?expand=1"))
    }
}

fn pr_status(root: &str) -> Value {
    let branch = run_cli(root, "git", &["rev-parse", "--abbrev-ref", "HEAD"])
        .ok()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let compare_url = remote_compare_url(root, &branch);
    let gh = run_cli(
        root,
        "gh",
        &[
            "pr",
            "list",
            "--limit",
            "15",
            "--json",
            "number,title,state,url,headRefName,baseRefName,isDraft",
        ],
    );
    match gh {
        Ok(raw) => {
            let prs = serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| json!([]));
            json!({
                "ghAvailable": true,
                "branch": branch,
                "compareUrl": compare_url,
                "prs": prs,
                "error": Value::Null,
            })
        }
        Err(err) => json!({
            "ghAvailable": false,
            "branch": branch,
            "compareUrl": compare_url,
            "prs": [],
            "error": err,
        }),
    }
}
