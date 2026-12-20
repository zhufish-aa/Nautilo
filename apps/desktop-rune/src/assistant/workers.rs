use super::*;
pub fn activity(s: &Value) -> &str {
    let a = st(s, "status");
    if matches!(a, "archived" | "waiting_input" | "waiting_approval") {
        return a;
    }
    match st(s, "runStatus") {
        "starting" | "created" | "running" | "cancelling" => "running",
        "failed" | "timed_out" | "crashed" => "failed",
        status @ ("waiting_input" | "waiting_approval" | "completed" | "cancelled") => status,
        _ => a,
    }
}
pub(super) fn arg<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    let s = st(v, k).trim();
    if s.is_empty() || s.chars().count() > max {
        Err(format!("无效参数 {k}"))
    } else {
        Ok(s)
    }
}
pub(super) fn identity(r: &Value) -> Value {
    pick(r, &["sessionId", "messageId", "runId", "projectRunId"])
}
fn mark_pending(list: &mut [Value], pending: &Value) {
    let by_id: std::collections::HashMap<_, _> = items(pending)
        .iter()
        .map(|r| (st(r, "sessionId"), st(r, "kind")))
        .collect();
    for s in list {
        if let Some(kind) = by_id.get(st(s, "id")) {
            s["status"] = json!(if *kind == "approval" {
                "waiting_approval"
            } else {
                "waiting_input"
            });
        }
    }
}
fn models(c: &Value) -> Vec<&str> {
    items(&c["models"])
        .iter()
        .filter(|m| m["enabled"] != false)
        .map(|m| st(m, "id"))
        .collect()
}
impl Hub {
    // The rail has page-based pagination, independent of the model's session cursor.
    // Pending approvals can be older than the loaded pages.
    pub(super) fn activity_page(&self, request: &Value) -> Result<Value> {
        let mut list = Vec::new();
        let mut skip = 0;
        let mut next = Value::Null;
        for _ in 0..num(request, "pages").max(1) {
            let page = self.call("assistant.sessions", json!({"skip":skip}))?;
            list.extend_from_slice(items(&page["items"]));
            next = page["next"].clone();
            let Some(n) = next.as_u64().filter(|n| *n > skip) else {
                break;
            };
            skip = n;
        }
        let pending = self.call("interaction.list", json!({"status":"pending"}))?;
        if request["attention"] == true {
            let mut known: std::collections::HashSet<String> =
                list.iter().map(|v| st(v, "id").to_owned()).collect();
            for id in items(&pending)
                .iter()
                .map(|v| st(v, "sessionId"))
                .filter(|id| !id.is_empty() && known.insert(id.to_string()))
                .take(24)
            {
                let page = self.call("assistant.sessions", json!({"sessionId":id}))?;
                list.extend_from_slice(items(&page["items"]));
            }
        }
        mark_pending(&mut list, &pending);
        list.sort_by(|a, b| st(b, "updatedAt").cmp(st(a, "updatedAt")));
        Ok(json!({"items":list,"next":next}))
    }
    pub(super) fn sessions(&self, v: Value) -> Result<Value> {
        let mut page = self.call(
            "assistant.sessions",
            pick(&v, &["projectId", "sessionId", "query", "skip", "previews"]),
        )?;
        let pending = self.call(
            "interaction.list",
            json!({"status":"pending","sessionId":v["sessionId"]}),
        )?;
        if let Some(list) = page["items"].as_array_mut() {
            mark_pending(list, &pending)
        }
        Ok(page)
    }
    fn workspace(&self) -> Result<Value> {
        let projects = self.call("project.list", json!({}))?;
        let agents = self.call("agent.list", json!({}))?;
        let accounts = self.call("connection.list", json!({}))?;
        let enabled: Vec<_> = items(&accounts)
            .iter()
            .filter(|c| c["enabled"] == true)
            .collect();
        let mut harnesses = Vec::new();
        for a in items(&agents).iter().filter(|a| {
            a["enabled"] == true
                && a["status"] != "disabled"
                && a["providerOptions"]["configurationKind"] == "harness"
        }) {
            let connections: Vec<_> = enabled
                .iter()
                .filter(|c| {
                    if c["kind"] == "login" {
                        c["harness"] == a["providerId"]
                    } else {
                        c["hasCredential"] != false
                            && (items(&c["models"]).is_empty() || !models(c).is_empty())
                    }
                })
                .map(|c| st(c, "id"))
                .collect();
            harnesses.push(json!({"id":a["id"],"name":a["displayName"],"models":models(a),"connections":connections}));
        }
        let connections:Vec<_>=enabled.iter().map(|c|json!({"id":c["id"],"name":c["name"],"models":models(c),"revision":c["revision"]})).collect();
        let projects: Vec<_> = items(&projects)
            .iter()
            .map(|v| pick(v, &["id", "name"]))
            .collect();
        Ok(json!({"projects":projects,"harnesses":harnesses,"connections":connections}))
    }
    fn target(&self, create: bool, v: &Value) -> Result<(Value, Value, bool)> {
        if !create {
            let id = arg(v, "sessionId", 256)?;
            let page = self.sessions(json!({"sessionId":id}))?;
            let s = &page["items"][0];
            if s["id"] != id || activity(s) == "archived" {
                return Err("目标会话不存在或已归档。".into());
            }
            let list = self.call("session.list", json!({"projectId":s["projectId"]}))?;
            let target = items(&list)
                .iter()
                .find(|e| e["id"] == id)
                .ok_or("目标会话已移除。")?;
            let busy = matches!(
                activity(s),
                "running" | "waiting_input" | "waiting_approval"
            ) && !automation::finished(st(s, "runStatus"));
            return Ok((target.clone(), s["project"].clone(), busy));
        }
        let catalog = self.workspace()?;
        let find = |kind: &str, id: &Value| {
            items(&catalog[kind])
                .iter()
                .find(|i| i["id"] == *id)
                .ok_or("项目、Harness 或兼容连接已不可用，请重新读取工作区。")
        };
        let p = find("projects", &v["projectId"])?;
        let a = find("harnesses", &v["harnessId"])?;
        let mut target = json!({"id":format!("sess_{}",uuid()),"memberId":a["id"],"agentInstanceId":a["id"],"projectId":p["id"],"title":arg(v,"title",120)?,"status":"idle","unreadCount":0,"createdAt":stamp(),"updatedAt":stamp()});
        let mut available = &a["models"];
        if !v["connectionId"].is_null() {
            let c = find("connections", &v["connectionId"])?;
            if !items(&a["connections"]).contains(&c["id"]) {
                return Err("连接与 Harness 不兼容。".into());
            }
            available = &c["models"];
            target["connectionId"] = c["id"].clone();
            target["connectionRevision"] = c["revision"].clone();
            target["model"] = available[0].clone()
        }
        if v["model"].is_string() {
            target["model"] = v["model"].clone()
        }
        if target["model"].is_string()
            && !items(available).is_empty()
            && !items(available).contains(&target["model"])
        {
            return Err("所选执行模型未启用。".into());
        }
        Ok((clean(target), p["name"].clone(), false))
    }
    pub(super) fn deliver(
        &self,
        seq: u64,
        turn: &mut Value,
        create: bool,
        v: &Value,
        message: &str,
    ) -> Result<Value> {
        let id = st(turn, "id").to_owned();
        if !turn["routineDraft"].is_null() {
            return Err("已生成待确认的自动任务草稿。".into());
        }
        let task = if create && v["task"].is_null() {
            ""
        } else {
            arg(v, "task", 16000)?
        };
        let (target, project, busy) = self.target(create, v)?;
        if let Some(r) = items(&turn["receipts"]).iter().find(|r| {
            r["task"] == task
                && (r["sessionId"] == target["id"]
                    || create
                        && r["created"] == true
                        && r["project"] == project
                        && r["title"] == target["title"])
        }) {
            return Ok(r.clone());
        }
        self.guard(&id)?;
        let mut receipt = json!({"messageId":message,"sessionId":target["id"],"title":target["title"],"project":project,"task":task,"created":create,"delivery":"pending"});
        let list = turn["receipts"].as_array_mut().ok_or("回执格式错误")?;
        let pos = list.len();
        list.push(receipt.clone());
        self.save("turn", turn)?;
        if !task.is_empty() {
            self.track(seq, &receipt)?
        }
        let result = (|| -> Result<()> {
            self.guard(&id)?;
            if create {
                self.call("session.upsert", target.clone())?;
            }
            self.guard(&id)?;
            let body = json!({"sessionId":target["id"],"messageId":message,"text":task});
            if !task.is_empty() {
                if busy {
                    let mut data = body;
                    data["mode"] = json!("queue");
                    self.call("session.followUp", data)?;
                } else {
                    let team = !st(&target, "teamId").is_empty()
                        && st(&target, "parentSessionId").is_empty();
                    let active = team
                        && !st(&target, "projectRunId").is_empty()
                        && items(
                            &self.call(
                                "projectRun.list",
                                json!({"projectId":target["projectId"]}),
                            )?,
                        )
                        .iter()
                        .find(|r| !matches!(st(r, "status"), "completed" | "failed" | "cancelled"))
                        .is_some_and(|r| r["id"] == target["projectRunId"]);
                    self.guard(&id)?;
                    if team && !active {
                        let r=self.call("orchestration.start",json!({"goal":task,"sessionId":target["id"],"messageId":message,"teamId":target["teamId"],"projectId":target["projectId"],"agentInstanceId":target["agentInstanceId"]}))?;
                        receipt["projectRunId"] = r["projectRun"]["id"].clone()
                    } else {
                        receipt["runId"] = self.call("session.send", body)?["runId"].clone()
                    }
                }
            }
            receipt["delivery"] = json!(if busy && !task.is_empty() {
                "queued"
            } else {
                "sent"
            });
            Ok(())
        })();
        if let Err(e) = result {
            receipt["delivery"] = json!("failed");
            receipt["error"] = json!(cut(&e, 900))
        }
        turn["receipts"][pos] = clean(receipt.clone());
        self.save("turn", turn)?;
        if !task.is_empty() {
            self.track(seq, &receipt)?
        }
        self.emit(json!({"op":"changed","id":target["id"]}));
        Ok(receipt)
    }
    pub(super) fn execute(
        &self,
        seq: u64,
        turn: &mut Value,
        name: &str,
        args: &Value,
    ) -> Result<Value> {
        self.guard(st(turn, "id"))?;
        match name {
            "local_clock" => {
                let t = now();
                let local = settings_api::local_time(t);
                let offset = (local - t.naive_utc()).num_seconds() as i32;
                Ok(
                    json!({"utc":stamp(),"local":t.with_timezone(&chrono::FixedOffset::east_opt(offset).unwrap()).to_rfc3339()}),
                )
            }
            "list_sessions" => self.sessions(args.clone()),
            "list_workspace" => self.workspace(),
            "read_session" => {
                arg(args, "sessionId", 256)?;
                self.call(
                    "assistant.excerpts",
                    pick(
                        args,
                        &["sessionId", "messageId", "query", "before", "offset"],
                    ),
                )
            }
            "find_history" => {
                if let Some(n) = args["seq"].as_u64() {
                    if n == 0 || n >= seq {
                        return Err("请选择更早的助手记录。".into());
                    }
                    let list =
                        self.records(json!({"kind":"turn","after":n-1,"before":n+1,"limit":1}))?;
                    if list[0].is_null() {
                        return Err("助手记录不存在。".into());
                    }
                    let mut r = context::compact(&list[0]);
                    let off = num(args, "offset") as usize;
                    for k in ["user", "answer"] {
                        let s = st(&r, k);
                        let more = s.chars().count() > off.saturating_add(1200);
                        r[k] = json!(s.chars().skip(off).take(1200).collect::<String>());
                        if more {
                            r["nextOffset"] = json!(off + 1200)
                        }
                    }
                    r["offset"] = json!(off);
                    Ok(r)
                } else {
                    let list=self.records(json!({"kind":"turn","before":args["before"].as_u64().unwrap_or(seq).min(seq),"query":args["query"],"limit":6}))?;
                    let rows: Vec<_> = items(&list)
                        .iter()
                        .map(|x| {
                            let mut r = context::compact(x);
                            r["user"] = json!(cut(st(&r, "user"), 500));
                            r["answer"] = json!(cut(st(&r, "answer"), 450));
                            r
                        })
                        .collect();
                    Ok(json!({"items":rows,"next":list[5]["seq"]}))
                }
            }
            "watch_session" => {
                let id = arg(args, "sessionId", 256)?;
                let page = self.sessions(json!({"sessionId":id}))?;
                let s = &page["items"][0];
                let runs = self.call("run.list", json!({"sessionId":id}))?;
                if s["id"] == id
                    && activity(s) != "archived"
                    && let Some(run) = items(&runs).iter().find(|r| {
                        matches!(
                            st(r, "status"),
                            "created"
                                | "starting"
                                | "running"
                                | "waiting_input"
                                | "waiting_approval"
                                | "cancelling"
                        )
                    })
                {
                    self.guard(st(turn, "id"))?;
                    self.track(seq,&json!({"sessionId":id,"messageId":format!("watch_{}",automation::hash(st(run,"id"))),"runId":run["id"],"title":s["title"],"delivery":"sent"}))?;
                    return Ok(json!({"following":true,"session":s["title"]}));
                }
                Ok(json!({"following":false,"status":activity(s)}))
            }
            "send_task" | "create_session" => Ok(pick(
                &self.deliver(
                    seq,
                    turn,
                    name == "create_session",
                    args,
                    &format!("msg_{}", uuid()),
                )?,
                &[
                    "delivery",
                    "sessionId",
                    "title",
                    "project",
                    "created",
                    "error",
                ],
            )),
            "draft_automation" | "followups" | "follow_topic" => {
                self.auto_tool(seq, turn, name, args)
            }
            _ => Err("助手工具不可用。".into()),
        }
    }
}
#[test]
fn pending_overrides_activity() {
    let mut list = vec![
        json!({"id":"unrelated","runStatus":"completed"}),
        json!({"id":"old","runStatus":"running"}),
    ];
    mark_pending(&mut list, &json!([{"sessionId":"old","kind":"approval"}]));
    assert_eq!(activity(&list[0]), "completed");
    assert_eq!(activity(&list[1]), "waiting_approval");
    assert_eq!(
        activity(&json!({"status":"waiting_approval","runStatus":"running"})),
        "waiting_approval"
    );
    assert_eq!(activity(&json!({"runStatus":"crashed"})), "failed")
}
