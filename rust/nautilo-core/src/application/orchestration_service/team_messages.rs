use super::*;

impl OrchestrationService {
    pub(super) fn team_message(
        &self, session_id: &str, invoking_run_id: Option<&str>, tool_name: &str, input: &Value,
    ) -> anyhow::Result<Value> {
        let run = self.runs.active_run_id(session_id)
            .filter(|id| invoking_run_id == Some(id.as_str()))
            .ok_or_else(|| anyhow::anyhow!("Team messages require the current active turn."))?;
        let (source, project, target) = {
            let db = self.db.lock().unwrap();
            let repos = Repositories::new(&db.raw);
            let source = repos.sessions().get(session_id)?.ok_or_else(|| not_found("session", session_id))?;
            let project_id = source["projectRunId"].as_str().filter(|_| source["teamId"].is_string())
                .ok_or_else(|| anyhow::anyhow!("This turn is not part of a Nautilo team."))?;
            let project = repos.project_runs().get(project_id)?.ok_or_else(|| not_found("projectRun", project_id))?;
            anyhow::ensure!(project["teamId"] == source["teamId"] && project["projectId"] == source["projectId"],
                "The active turn no longer belongs to this team run.");
            let lead = project["mainSessionId"].as_str();
            let parent = source["parentSessionId"].as_str();
            let is_main = lead == Some(session_id);
            anyhow::ensure!(is_main || (parent.is_some() && parent == lead && source["taskId"].is_string()),
                "Only the team lead and its directly delegated children can exchange messages.");
            if tool_name == RUNTIME_TOOL_READ_MESSAGES {
                let all = repos.sessions().messages(session_id)?;
                let all = all.into_iter().filter(|message| message["sender"] == "system" && message["kind"] == "chat" && message["correlationId"] == run).collect::<Vec<_>>();
                let start = match input["afterMessageId"].as_str() {
                    Some(id) => all.iter().position(|message| message["id"] == id)
                        .ok_or_else(|| anyhow::anyhow!("Unknown message cursor for this turn."))? + 1,
                    None => 0,
                };
                return Ok(json!({"messages":all[start..]}));
            }
            let recipient = input["sessionId"].as_str().or(parent)
                .ok_or_else(|| anyhow::anyhow!("Supply the child sessionId from the dispatch receipt."))?;
            let target = repos.sessions().get(recipient)?.ok_or_else(|| not_found("session", recipient))?;
            anyhow::ensure!(target["teamId"] == source["teamId"]
                && target["projectRunId"] == source["projectRunId"]
                && if is_main { target["parentSessionId"] == session_id && target["taskId"].is_string() }
                   else { parent == Some(recipient) },
                "The recipient is outside this parent–child task.");
            (source, project, target)
        };
        let text = input["message"].as_str().map(str::trim)
            .filter(|text| !text.is_empty() && text.chars().count() <= 4000)
            .ok_or_else(|| anyhow::anyhow!("Supply a message of 1–4000 characters."))?;
        let target_id = target["id"].as_str().unwrap();
        let target_run = self.runs.active_run_id(target_id)
            .ok_or_else(|| anyhow::anyhow!("The recipient does not have an active turn."))?;
        let message = self.messages().save(&target, &json!({
            "sender":"system", "kind":"chat", "projectRunId":project["id"],
            "correlationId":target_run, "fromMemberId":source["memberId"], "toMemberId":target["memberId"], "text":text
        }))?;
        if self.runs.can_steer(target_id) {
            let runs = self.runs.clone();
            let target_id = target_id.to_owned();
            let id = message["id"].clone();
            let prompt = format!("[NAUTILO_TEAM_MESSAGE]\n{}\nContinue the current task using this teammate update.\n",
                json!({"messageId":id,"fromSessionId":session_id,"fromMemberId":source["memberId"],"message":text}));
            // Do not hold this model's tool call open waiting for a peer's provider RPC.
            tokio::spawn(async move {
                if runs.steer_turn(&target_id, Some(&target_run), &prompt, |_| Ok(())).await.is_err() {
                    crate::runtime::run_log::run_event(&target_run, "team_message_native_delivery_unavailable", json!({}));
                }
            });
        }
        Ok(json!({"accepted":true,"messageId":message["id"],"sessionId":target_id}))
    }
}
