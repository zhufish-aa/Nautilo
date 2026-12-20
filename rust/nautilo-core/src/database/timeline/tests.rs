use super::*;
use crate::database::{Database, Repositories};
use crate::runtime::{event_service::EventService, security::RedactionService};
use std::sync::{Arc, Mutex};

#[test]
fn antigravity_append_receipts_do_not_duplicate_reorder_hide_or_cross_runs() {
    let path=std::env::temp_dir().join(format!("nautilo-native-appends-{}.sqlite",Uuid::new_v4()));
    let db=Arc::new(Mutex::new(Database::open(&path).unwrap()));
    let session=json!({"id":"s"});
    {let d=db.lock().unwrap();let r=Repositories::new(&d.raw); r.sessions().save(&session).unwrap();
     for id in ["a","b","c","q"]{r.sessions().save_message(&json!({"sessionId":"s","id":id,"kind":"chat","sender":"user","text":id,"nativeSteer":"pending"})).unwrap();}}
    let events=EventService::new(db.clone(),RedactionService::new(Arc::new(Vec::new)));
    for (run,kind,payload) in [("r1","run.started",json!({})),("r1","session.follow_up_submitted",json!({"messageId":"a"})),
        ("r1","tool.started",json!({"callId":"tool","toolName":"File"})),("r1","session.follow_up_submitted",json!({"messageId":"b"})),
        ("r1","session.follow_up_delivery",json!({"messageId":"b","state":"accepted"})),("r1","session.follow_up_delivery",json!({"messageId":"a","state":"accepted"})),
        ("r1","session.follow_up_submitted",json!({"messageId":"c"})),("r1","run.cancelled",json!({})),
        ("r2","run.started",json!({})),("r2","session.follow_up_delivery",json!({"messageId":"c","state":"accepted"}))] {
        events.append(&json!({"id":run}),&session,kind,payload).unwrap();
    }
    events.append_for_session(&session,&json!({}),"session.follow_up_queue_stopped",json!({"messageId":"q"})).unwrap();
    let snap=events.timeline_open("s").unwrap();let rows=snap["blocks"].as_array().unwrap();let input:Vec<_>=rows.iter().filter(|b|b["kind"]=="user_append").collect();
    assert_eq!(input.len(),3);assert_eq!((input[0]["content"]["id"].as_str(),input[1]["content"]["id"].as_str()),(Some("a"),Some("b")));
    assert!(input[0]["seq"].as_i64()<rows.iter().find(|b|b["kind"]=="tool_call").unwrap()["seq"].as_i64());
    assert_eq!(input[0]["result"]["delivery"],"accepted");assert_eq!(input[1]["result"]["delivery"],"accepted");
    assert_eq!(input[2]["result"]["delivery"],"unconfirmed");assert_eq!(input[2]["runId"],"r1");
    assert!(rows.iter().any(|b|b["kind"]=="user_prompt" && b["content"]["id"]=="q" && b["runId"].is_null()));
    drop(events);drop(db);std::fs::remove_file(path).unwrap();
}
#[test]
fn antigravity_native_plan_rows_update_in_place_without_touching_other_turns() {
    let path = std::env::temp_dir().join(format!("nautilo-plan-{}.sqlite", Uuid::new_v4()));
    let db = Arc::new(Mutex::new(Database::open(&path).unwrap()));
    let session = json!({"id":"s"});
    Repositories::new(&db.lock().unwrap().raw).sessions().save(&session).unwrap();
    let service = EventService::new(db.clone(), RedactionService::new(Arc::new(Vec::new)));
    let snapshot=|title:&str,status:&str|json!({"providerId":"antigravity","entries":[{"title":title,"status":status}]});
    for (run,kind,payload) in [("r1","run.started",json!({})),("r1","provider.plan_updated",snapshot("one","pending")),
        ("r1","provider.plan_updated",snapshot("one","done")),("r1","run.completed",json!({})),("r2","run.started",json!({})),
        ("r2","provider.plan_updated",snapshot("two","pending"))] {
        service.append(&json!({"id":run}),&session,kind,payload).unwrap();
    }
    let page=service.timeline_open("s").unwrap();
    let plans:Vec<_>=page["blocks"].as_array().unwrap().iter().filter(|b|b.pointer("/content/type")==Some(&json!("provider.plan_updated"))).collect();
    assert_eq!(plans.len(),2);
    assert_eq!(plans[0]["runId"],"r1");
    assert_eq!(plans[0].pointer("/result/payload/entries/0/status").unwrap(),"done");
    assert_eq!(plans[1]["runId"],"r2");
    assert_eq!(plans[1].pointer("/content/payload/entries/0/title").unwrap(),"two");
    drop(service); drop(db); std::fs::remove_file(path).unwrap();
}

#[test]
fn antigravity_late_receipt_is_per_run_terminal_and_other_harness_unchanged() {
    let path=std::env::temp_dir().join(format!("nautilo-ag-tools-{}.sqlite",Uuid::new_v4()));
    let db=Arc::new(Mutex::new(Database::open(&path).unwrap()));
    let events=EventService::new(db.clone(),RedactionService::new(Arc::new(Vec::new)));
    for (s,p) in [("ag","antigravity"),("other","fixture")] {
        let session=json!({"id":s,"agentInstanceId":s});
        {let d=db.lock().unwrap();let r=Repositories::new(&d.raw);r.agents().save(&json!({"id":s,"providerId":p}), "now").unwrap();r.sessions().save(&session).unwrap();}
        for (run,kind,payload) in [("r","run.started",json!({})),("r","run.completed",json!({})),
            ("next","run.started",json!({})),("r","tool.started",json!({"callId":"same","toolName":"Run invoke_subagent"})),
            ("next","tool.started",json!({"callId":"same","toolName":"File"})),
            ("r","tool.finished",json!({"callId":"same","success":true})),
            ("r","tool.updated",json!({"callId":"same","toolName":"late"}))] {
            events.append(&json!({"id":format!("{s}-{run}")}),&session,kind,payload).unwrap();
        }
        let snap=events.timeline_open(s).unwrap(); let tools:Vec<_>=snap["blocks"].as_array().unwrap().iter()
            .filter(|b|b.pointer("/content/type").and_then(Value::as_str).is_some_and(|k|k.starts_with("tool."))).collect();
        assert_eq!(tools.len(),if s=="ag"{2}else{4});
        if s=="ag"{assert_eq!(tools[0]["status"],"done"); assert_eq!(tools[1]["status"],"running");}
    }
    drop(events);drop(db);std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn live_order_matches_reopened_database_after_steering_and_late_result() {
    let path = std::env::temp_dir().join(format!("nautilo-timeline-{}.sqlite", Uuid::new_v4()));
    let db = Arc::new(Mutex::new(Database::open(&path).unwrap()));
    let session = json!({"id":"s"});
    {
        let guard = db.lock().unwrap();
        let repos = Repositories::new(&guard.raw);
        repos.sessions().save(&session).unwrap();
        for (id, text) in [
            ("u1", "first prompt"),
            ("u2", "steering"),
            ("u3", "next prompt"),
        ] {
            repos
                .sessions()
                .save_message(&json!({
                    "id":id,"sessionId":"s","sender":"user","kind":"chat","text":text,
                    "createdAt":"2025-01-01T00:00:00Z"
                }))
                .unwrap();
        }
    }
    let redaction = RedactionService::new(Arc::new(Vec::new));
    let events = EventService::new(db.clone(), redaction.clone());
    let initial = events.timeline_open("s").unwrap();
    let mut revision = initial["revision"].as_i64().unwrap();
    let mut live: Vec<Value> = vec![];
    let mut turns = serde_json::Map::new();
    for (run, kind, payload) in [
        ("r1", "run.started", json!({"userMessageId":"u1"})),
        (
            "r1",
            "agent.thinking_delta",
            json!({"messageId":"1","text":"first"}),
        ),
        (
            "r1",
            "agent.thinking_delta",
            json!({"messageId":"1","text":" thought"}),
        ),
        (
            "r1",
            "tool.started",
            json!({"callId":"call","toolName":"edit_file","fileDiff":{"path":"src/main.rs","before":"old","after":"new"}}),
        ),
        (
            "r1",
            "agent.thinking_summary",
            json!({"messageId":"1","text":"first thought"}),
        ),
        (
            "r1",
            "tool.started",
            json!({"callId":"call","toolName":"edit_file","inputSummary":"updated arguments"}),
        ),
        (
            "r1",
            "tool.finished",
            json!({"callId":"call","success":true}),
        ),
        ("r1", "session.follow_up_steered", json!({"messageId":"u2"})),
        (
            "r1",
            "agent.thinking_delta",
            json!({"messageId":"1","text":"second thought"}),
        ),
        (
            "r1",
            "agent.thinking_summary",
            json!({"messageId":"1","text":"second thought"}),
        ),
        (
            "r1",
            "agent.message_delta",
            json!({"messageId":"1","text":"Looking at this"}),
        ),
        (
            "r1",
            "agent.message",
            json!({"text":"Looking at this","timelineHadDelta":true}),
        ),
        (
            "r1",
            "agent.message",
            json!({"text":"Snapshot-only final","timelineHadDelta":false}),
        ),
        ("r1", "run.completed", json!({})),
        ("r2", "run.started", json!({"userMessageId":"u3"})),
        (
            "r1",
            "tool.finished",
            json!({"callId":"call","success":false}),
        ),
        (
            "r2",
            "agent.thinking_delta",
            json!({"messageId":"1","text":"new turn"}),
        ),
        (
            "r2",
            "interaction.requested",
            json!({"interaction":{"id":"approve","status":"pending"}}),
        ),
        (
            "r2",
            "interaction.resolved",
            json!({"interaction":{"id":"approve","status":"answered"}}),
        ),
    ] {
        let (page, _) = tokio::join!(events.timeline_wait("s", revision, 100), async {
            tokio::task::yield_now().await;
            events
                .append(&json!({"id":run}), &session, kind, payload)
                .unwrap();
        });
        let page = page.unwrap();
        assert_eq!(page["reset"], false);
        revision = page["revision"].as_i64().unwrap();
        for batch in page["changes"].as_array().unwrap() {
            if let Some(id) = batch["turn"]["runId"].as_str() {
                turns.insert(id.into(), batch["turn"].clone());
            }
            for op in batch["operations"].as_array().unwrap() {
                if op["type"] == "block_created" {
                    assert_eq!(op["block"]["seq"].as_u64().unwrap(), live.len() as u64 + 1);
                    live.push(op["block"].clone());
                    continue;
                }
                let index = live
                    .iter()
                    .position(|block| block["blockId"] == op["blockId"])
                    .unwrap();
                let tail = index + 1 == live.len();
                let target = &mut live[index];
                if op["type"] == "block_delta" {
                    assert!(tail && target["sealed"] == false);
                    target["content"]["text"] = json!(format!(
                        "{}{}",
                        target["content"]["text"].as_str().unwrap(),
                        op["text"].as_str().unwrap()
                    ));
                } else {
                    for key in ["sealed", "result", "status"] {
                        if let Some(value) = op.get(key) {
                            target[key] = value.clone();
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        live.iter()
            .map(|block| block["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "user_prompt",
            "thinking",
            "tool_call",
            "user_append",
            "thinking",
            "assistant_text",
            "assistant_text",
            "user_prompt",
            "late_result",
            "thinking",
            "interaction"
        ]
    );
    assert_eq!(live[1]["content"]["text"], "first thought");
    assert_eq!(live[2]["status"], "done");
    assert_eq!(live[2]["result"]["payload"]["fileDiff"]["path"], "src/main.rs");
    assert_eq!(live[2]["result"]["payload"]["inputSummary"], "updated arguments");
    assert_eq!(live[3]["content"]["text"], "steering");
    assert_eq!(live[4]["content"]["text"], "second thought");
    assert_eq!(live[5]["content"]["text"], "Looking at this");
    assert_eq!(live[6]["content"]["text"], "Snapshot-only final");
    assert_eq!(live[8]["runId"], "r1");
    assert_eq!(live[10]["status"], "answered");
    assert_eq!(turns["r1"]["finalBlockId"], live[6]["blockId"]);

    {
        let guard = db.lock().unwrap();
        let id = live[1]["blockId"].as_str().unwrap();
        let mut writer = Writer {
            db: &guard.raw,
            session: "s",
            changes: vec![],
            turn: None,
        };
        assert!(writer.append_text(id, " must not appear").is_err());
        assert!(guard
            .raw
            .execute(
                "UPDATE timeline_blocks SET content='{}' WHERE block_id=?",
                [id]
            )
            .is_err());
        assert!(guard
            .raw
            .execute("UPDATE timeline_blocks SET seq=80 WHERE block_id=?", [id])
            .is_err());
    }
    drop(events);
    drop(db);
    let reopened_db = Arc::new(Mutex::new(Database::open(&path).unwrap()));
    let reopened = EventService::new(reopened_db, redaction)
        .timeline_open("s")
        .unwrap();
    assert_eq!(reopened["blocks"], json!(live));
    assert_eq!(reopened["revision"], revision);
    let reopened_turns = reopened["turns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|turn| (turn["runId"].as_str().unwrap().to_string(), turn.clone()))
        .collect::<serde_json::Map<_, _>>();
    assert_eq!(reopened_turns, turns);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn late_text_is_one_block_per_native_message_even_across_telemetry() {
    let db = Database::open(std::path::Path::new(":memory:")).unwrap();
    Repositories::new(&db.raw).sessions().save(&json!({"id":"s"})).unwrap();
    for (kind, payload) in [
        ("run.started", json!({})),
        ("agent.message_delta", json!({"text":"看","messageId":"live"})),
        ("provider.usage_updated", json!({})),
        ("agent.message_delta", json!({"text":"完了","messageId":"live"})),
        ("run.completed", json!({})),
        ("agent.message_delta", json!({"text":"聊","messageId":"late"})),
        ("provider.runtime_closed", json!({})),
        ("agent.message_delta", json!({"text":"两句","messageId":"late"})),
        ("agent.message_delta", json!({"text":"？","messageId":"late"})),
        ("agent.message_delta", json!({"text":"下一条","messageId":"second"})),
        ("agent.message", json!({"text":"下一条","timelineHadDelta":true})),
    ] {
        record_event(&db.raw, &json!({"sessionId":"s","runId":"r","type":kind,"payload":payload})).unwrap();
    }
    let snapshot = open(&db.raw, "s").unwrap();
    let blocks = snapshot["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks.iter().map(|b| &b["content"]["text"]).collect::<Vec<_>>(),
        vec![&json!("看完了"), &json!("聊两句？"), &json!("下一条")]);
    assert_eq!(blocks[1]["kind"], "late_result");
    assert!(blocks.iter().all(|row| row["sealed"] == true));
}

#[test]
fn repairs_verified_late_fragments_without_combining_unrelated_output() {
    let db = Arc::new(Mutex::new(Database::open(std::path::Path::new(":memory:")).unwrap()));
    let session = json!({"id":"s"});
    Repositories::new(&db.lock().unwrap().raw).sessions().save(&session).unwrap();
    let events = EventService::new(db.clone(), RedactionService::new(Arc::new(Vec::new)));
    for (run, kind, payload) in [
        ("finished", "agent.message", json!({"text":"聊两句？","timelineHadDelta":true})),
        ("background", "agent.message_delta", json!({"text":"报告","messageId":"one"})),
        ("background", "agent.message_delta", json!({"text":"完成","messageId":"one"})),
    ] {
        events.append(&json!({"id":run}), &session, kind, payload).unwrap();
    }
    let guard = db.lock().unwrap();
    guard.raw.execute("DELETE FROM timeline_blocks", []).unwrap();
    let mut writer = Writer { db:&guard.raw, session:"s", changes:vec![], turn:None };
    for (run, lines) in [
        ("finished", &["聊","两句","？"][..]),
        ("background", &["报告","完成"][..]),
        ("other", &["第一条","第二条"][..]),
    ] {
        for line in lines {
            writer.create("late_result", Some(run), json!({"text":line,"sourceKind":"assistant_text"}), true, None, None).unwrap();
        }
    }
    writer.record().unwrap();
    let before = open(&guard.raw, "s").unwrap()["revision"].as_i64().unwrap();
    guard.raw.execute("DELETE FROM schema_meta WHERE key='timeline_late_text_v1'", []).unwrap();
    migrate(&guard.raw).unwrap();
    let snapshot = open(&guard.raw, "s").unwrap();
    let blocks = snapshot["blocks"].as_array().unwrap();
    assert_eq!(blocks.iter().map(|b| &b["content"]["text"]).collect::<Vec<_>>(),
        vec![&json!("聊两句？"), &json!("报告完成"), &json!("第一条"), &json!("第二条")]);
    assert_eq!(changes(&guard.raw, "s", before).unwrap()["reset"], true);
}

#[test]
fn migration_repairs_old_duplicate_tool_rows_at_the_first_position() {
    let path = std::env::temp_dir().join(format!("nautilo-timeline-repair-{}.sqlite", Uuid::new_v4()));
    let db = Database::open(&path).unwrap();
    Repositories::new(&db.raw).sessions().save(&json!({"id":"s"})).unwrap();
    db.raw.execute_batch("DELETE FROM schema_meta WHERE key='timeline_tool_rows_v1'").unwrap();
    let mut writer = Writer { db: &db.raw, session: "s", changes: vec![], turn: None };
    let start = json!({"type":"tool.started","payload":{"callId":"call","toolName":"bash"}});
    writer.create("tool_call", Some("r1"), start.clone(), true, Some("call"), Some("running")).unwrap();
    writer.create("thinking", Some("r1"), json!({"text":"between updates"}), true, None, None).unwrap();
    writer.create("tool_call", Some("r1"), start.clone(), true, Some("call"), Some("running")).unwrap();
    writer.update_result(Some("r1"), "tool_call", "call", &json!({"type":"tool.finished","payload":{"outputSummary":"result"}}), "done").unwrap();
    writer.create("tool_call", Some("r2"), start, true, Some("call"), Some("running")).unwrap();
    writer.record().unwrap();
    let before = open(&db.raw, "s").unwrap();
    drop(db);

    let db = Database::open(&path).unwrap();
    let after = open(&db.raw, "s").unwrap();
    let blocks = after["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["blockId"], before["blocks"][0]["blockId"]);
    assert_eq!(blocks[0]["seq"], 1);
    assert_eq!(blocks[0]["status"], "done");
    assert_eq!(blocks[0]["result"]["payload"]["outputSummary"], "result");
    assert_eq!(blocks[1], before["blocks"][1]);
    assert_eq!(blocks[2], before["blocks"][3]);
    assert_eq!(changes(&db.raw, "s", before["revision"].as_i64().unwrap()).unwrap()["reset"], true);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn workflow_plan_migration_restores_one_card_at_the_original_position() {
    let path = std::env::temp_dir().join(format!("nautilo-timeline-plan-{}.sqlite", Uuid::new_v4()));
    let db = Database::open(&path).unwrap();
    Repositories::new(&db.raw).sessions().save(&json!({"id":"s"})).unwrap();
    db.raw.execute_batch("DELETE FROM schema_meta WHERE key='timeline_workflow_plan_rows_v1'").unwrap();
    let mut writer = Writer { db: &db.raw, session: "s", changes: vec![], turn: None };
    let snapshot = |id, status| json!({"type":"workflow.plan","payload":{"plan":{"id":id,"status":status}}});
    writer.create("notice", None, snapshot("p1", "pending"), true, None, None).unwrap();
    writer.create("assistant_text", None, json!({"text":"Plan ready"}), true, None, None).unwrap();
    writer.create("notice", None, snapshot("p1", "approved"), true, None, None).unwrap();
    writer.create("notice", None, snapshot("p2", "pending"), true, None, None).unwrap();
    writer.record().unwrap();
    let before = open(&db.raw, "s").unwrap();
    drop(db);

    let db = Database::open(&path).unwrap();
    let after = open(&db.raw, "s").unwrap();
    let blocks = after["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["blockId"], before["blocks"][0]["blockId"]);
    assert_eq!(blocks[0]["seq"], 1);
    assert_eq!(blocks[0]["result"], snapshot("p1", "approved"));
    assert_eq!(blocks[1], before["blocks"][1]);
    assert_eq!(blocks[2], before["blocks"][3]);
    assert_eq!(changes(&db.raw, "s", before["revision"].as_i64().unwrap()).unwrap()["reset"], true);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn orchestration_migration_keeps_one_task_card_and_hides_the_internal_prompt() {
    let path = std::env::temp_dir().join(format!("nautilo-timeline-task-{}.sqlite", Uuid::new_v4()));
    let db = Database::open(&path).unwrap();
    Repositories::new(&db.raw).sessions().save(&json!({"id":"s"})).unwrap();
    db.raw.execute_batch("DELETE FROM schema_meta WHERE key='timeline_orchestration_rows_v1'").unwrap();
    db.raw.execute(
        "INSERT INTO workflow_runs(id,session_id,request_id,revision,status,data,updated_at) VALUES('w','s','request',1,'completed',?,0)",
        [json!({"taskProjection":{"projectPlan":{"invokingRunId":"r1"}}}).to_string()],
    ).unwrap();
    let mut writer = Writer { db: &db.raw, session: "s", changes: vec![], turn: None };
    let task = |status| json!({"type":"task.updated","payload":{"taskId":"task","workflowRunId":"w","status":status}});
    writer.create("user_prompt", Some("r1"), json!({"sender":"user","text":"Delegate"}), true, None, None).unwrap();
    writer.create("notice", None, task("ready"), true, None, None).unwrap();
    writer.create("notice", None, task("completed"), true, None, None).unwrap();
    writer.create("user_prompt", Some("r2"), json!({"sender":"system","text":"Private instructions"}), true, None, None).unwrap();
    writer.create("assistant_text", Some("r2"), json!({"text":"Public result"}), true, None, None).unwrap();
    writer.record().unwrap();
    let before = open(&db.raw, "s").unwrap();
    drop(db);

    let db = Database::open(&path).unwrap();
    let after = open(&db.raw, "s").unwrap();
    let blocks = after["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0], before["blocks"][0]);
    assert_eq!(blocks[1]["blockId"], before["blocks"][1]["blockId"]);
    assert_eq!(blocks[1]["seq"], before["blocks"][1]["seq"]);
    assert_eq!(blocks[1]["runId"], "r1");
    assert_eq!(blocks[1]["status"], "completed");
    assert_eq!(blocks[1]["result"], task("completed"));
    assert_eq!(blocks[2], before["blocks"][4]);
    assert_eq!(changes(&db.raw, "s", before["revision"].as_i64().unwrap()).unwrap()["reset"], true);

    record_event(&db.raw, &json!({"sessionId":"s","type":"task.updated","payload":task("queued")["payload"]})).unwrap();
    let updated = open(&db.raw, "s").unwrap();
    assert_eq!(updated["blocks"].as_array().unwrap().len(), 3);
    assert_eq!(updated["blocks"][1]["blockId"], blocks[1]["blockId"]);
    assert_eq!(updated["blocks"][1]["status"], "queued");
    drop(db);
    std::fs::remove_file(path).unwrap();
}
