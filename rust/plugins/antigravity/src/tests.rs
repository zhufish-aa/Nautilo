use super::*;
use std::time::Duration;

pub(super) fn request(prompt: &str) -> Value {
    json!({"instance":{"executable":"node","baseArgs":[format!("{}/tests/fake-agy.mjs",env!("CARGO_MANIFEST_DIR"))],"providerOptions":{"nativeLogin":true}},
        "cwd":std::env::temp_dir(),"env":std::env::vars().collect::<HashMap<_,_>>(),"localSessionId":"local","prompt":prompt,"model":"gemini-fixture","reasoningEffort":"xhigh","timeoutMs":5000})
}
#[tokio::test]
async fn discovery_uses_private_empty_directory_and_native_catalog_shapes() {
    let plugin=Plugin::default();
    for (mode,expect) in [("grouped","gemini-fixture"),("delayed","gemini-fixture"),("legacy","legacy"),("none","")] {
        let mut req=request("");
        req["env"]["FIXTURE_CATALOG"]=json!(mode);
        req["env"]["FIXTURE_EXPECT_CWD"]=json!("catalog");
        req["env"]["GEMINI_API_KEY"]=json!("unused-fixture-credential");
        let catalog=plugin.list_models(&req["instance"],&json!({"env":req["env"],"cwd":"NOT_A_PROJECT_FOR_DISCOVERY"})).await.unwrap();
        if expect.is_empty() {
            assert_eq!(catalog["source"],"unavailable");assert!(catalog["warning"].as_str().unwrap().contains("did not advertise"));
        } else {assert_eq!(catalog["models"][0]["id"],expect);assert_eq!(catalog["defaultModel"],expect);}
    }
}

#[tokio::test]
async fn legacy_models_shown_when_modern_options_are_empty_can_really_be_selected() {
    let mut req=request("");req["env"]["FIXTURE_CATALOG"]=json!("legacy");
    let session=Session::open(&req,None,None).await.unwrap();
    let mut state=session.state.lock().await.clone();
    assert!(config::catalog(&state)["models"].as_array().unwrap().iter().any(|m|m["id"]=="legacy-other"));
    config::apply(&session.rpc,&mut state,&json!({"model":"legacy-other"})).await.unwrap();
    session.close().await;
}

#[tokio::test]
async fn native_reasoning_catalog_is_family_scoped_and_applies_exact_advertised_variant() {
    let mut req=request("");req["env"]["FIXTURE_CATALOG"]=json!("effort-pairs");
    let session=Session::open(&req,None,None).await.unwrap();let mut state=session.state.lock().await.clone();
    let catalog=config::catalog(&state);let models=catalog["models"].as_array().unwrap();
    assert_eq!(models.iter().map(|m|m["reasoningEfforts"].clone()).collect::<Vec<_>>(),vec![json!(["high"]),json!(["low"]),json!([])]);
    config::apply(&session.rpc,&mut state,&json!({"model":"family-neon","reasoningEffort":"high","instance":{"providerOptions":{"nautiloEffortMode":"explicit"}}})).await.unwrap();
    for (marker,label) in [("explicit","你选的推理档位"),("","会话保存的推理档位")] {
      let err=config::apply(&session.rpc,&mut state,&json!({"model":"family-neon","reasoningEffort":"xhigh","instance":{"providerOptions":{"nautiloEffortMode":marker}}})).await.unwrap_err();
      assert!(err.to_string().contains(label) && err.to_string().contains("原生默认"));
    }
    config::apply(&session.rpc,&mut state,&json!({"model":"family-neon","reasoningEffort":""})).await.unwrap();
    session.close().await;
}
#[tokio::test]
async fn a_model_switch_honors_delayed_native_effort_config_without_fabricating_effort_ids() {
    let mut req=request("");req["env"]["FIXTURE_CATALOG"]=json!("effort-update");req["model"]=json!("family-neon");req["reasoningEffort"]=json!("high");
    let plugin=Plugin::default();let mut rx=plugin.start("m",req,None).await.unwrap();let mut completed=false;
    while let Some(e)=rx.recv().await{assert_ne!(e["kind"],"error","{e}");if e["phase"]=="turn_completed"{completed=true;}}
    assert!(completed);plugin.dispose().await;
}

#[tokio::test]
async fn chat_new_resume_and_load_keep_the_project_cwd() {
    let project=std::env::temp_dir().join(format!("Brotato-SummonerLab-fixture-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&project).unwrap();
    let mut req=request("");req["cwd"]=json!(project);req["env"]["FIXTURE_EXPECT_CWD"]=json!(project);
    for resume in [None,Some("known-session"),Some("requires-load")] {
        let session=Session::open(&req,resume,None).await.unwrap();
        session.close().await;
    }
    std::fs::remove_dir(project).unwrap();
}

#[tokio::test]
async fn bounded_native_init_session_exit_and_auth_failures_do_not_block_the_next_probe() {
    let mut req=request("");
    for (mode,auth,expected) in [("stall-init","","initialize timed out"),("stall-new","","session/new timed out"),("exit-new","",""),("","required","Authentication required")] {
        req["env"]["FIXTURE_CATALOG"]=json!(mode);req["env"]["FIXTURE_AUTH"]=json!(auth);
        let result=tokio::time::timeout(Duration::from_secs(3),Session::open_with_limits(&req,None,None,Duration::from_millis(850),Duration::from_millis(500))).await.unwrap();
        let err=result.err().expect("failed ACP must not be a successful empty catalog");
        assert!(err.to_string().contains(expected),"{err}");
    }
    let plugin=Plugin::default();
    req["env"]["FIXTURE_CATALOG"]=json!("grouped");req["env"]["FIXTURE_AUTH"]=Value::Null;
    assert_eq!(plugin.list_models(&req["instance"],&json!({"env":req["env"]})).await.unwrap()["models"][0]["id"],"gemini-fixture");
}

#[tokio::test]
async fn native_steering_ack_comes_from_the_original_live_prompt_not_an_early_host_write() {
    for (run,steering,outcome) in [("ok","fixture-steer-ok","ok"),("late","fixture-steer-late","unknown"),("noack","fixture-steer-no-ack","unknown"),("cancelled","fixture-steer-unknown","unknown")] {
        let plugin=Plugin::default();
        assert_eq!(plugin.capabilities()["steerAcknowledgement"],true);
        let mut req=request("wait"); req["timeoutMs"]=json!(20000);
        let mut rx=plugin.start(run,req,None).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5),async { while let Some(event)=rx.recv().await {
            if event["kind"]=="thinking" || event["kind"]=="thinking_delta" { return; }
        } panic!("prompt never opened") }).await.unwrap();
        assert!(plugin.steer("wrong-run",steering).await.unwrap_err().to_string().contains("STEER_NOT_SENT"));
        let result=plugin.steer(run,steering).await;
        if outcome=="ok" {result.unwrap()} else {assert!(result.unwrap_err().to_string().contains("STEER_UNCONFIRMED"));}
        plugin.cancel(run).await;
        assert!(plugin.steer(run,steering).await.unwrap_err().to_string().contains("STEER_NOT_SENT"));
        while rx.recv().await.is_some(){}
        plugin.dispose().await;
    }
}

#[tokio::test]
async fn simultaneous_steers_preserve_input_order_even_if_native_receipts_arrive_reversed() {
    let plugin=Plugin::default(); let mut req=request("wait");req["timeoutMs"]=json!(20000);
    let mut rx=plugin.start("r",req,None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3),async{while let Some(e)=rx.recv().await{if e["kind"]=="thinking"{return}} panic!("primary missing")}).await.unwrap();
    let first=plugin.begin_ordered_steer("r","fixture-steer-1").unwrap();
    let second=plugin.begin_ordered_steer("r","fixture-steer-2").unwrap();
    let (a,b)=tokio::join!(first,second);a.unwrap();b.unwrap();
    plugin.cancel("r").await;while rx.recv().await.is_some(){}
    plugin.dispose().await;
}
fn drain(rx: &mut mpsc::UnboundedReceiver<Value>) -> Vec<Value> {
    let mut events = vec![];
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }
    events
}

#[tokio::test]
async fn resident_turns_deliver_final_chunks_before_completion_and_resume_native_id() {
    let req = request("hello");
    let native = Session::open(&req, None, None).await.unwrap();
    let pid = native.rpc.process_handle().pid;
    for turn in 1..=2 {
        let (tx, mut rx) = mpsc::unbounded_channel();
        native.turn(&req, tx, turn > 1).await.unwrap();
        let events = drain(&mut rx);
        assert_eq!(native.rpc.process_handle().pid, pid);
        let body = events
            .iter()
            .position(|e| e["kind"] == "message" && e["phase"] == "completed")
            .unwrap();
        let end = events
            .iter()
            .position(|e| e["phase"] == "turn_completed")
            .unwrap();
        assert!(body < end);
        assert_eq!(events[body]["text"], format!("Turn {turn}; effort=extra"));
        assert!(events
            .iter()
            .any(|e| e["contextUsed"] == 127 && e["contextWindow"] == 200000));
    }
    native.close().await;
    let resumed = Session::open(&req, Some("saved-native-id"), None)
        .await
        .unwrap();
    assert_eq!(resumed.native_id, "saved-native-id");
    resumed.close().await;
}

#[tokio::test]
async fn resume_can_load_the_original_session_without_replaying_history() {
    let mut events = Plugin::default()
        .start("run", request("continue"), Some("requires-load".into()))
        .await
        .unwrap();
    let mut received = Vec::new();
    while let Some(event) = events.recv().await {
        received.push(event);
    }
    assert!(received.iter().any(|event| event["providerSessionId"] == "requires-load"));
    assert!(received.iter().any(|event| event["phase"] == "turn_completed"));
    assert!(!received.iter().any(|event| event.to_string().contains("HISTORY MUST NOT REPLAY")));
}

struct Replies;
impl DaemonChannel for Replies {
    fn ask(
        &self,
        _: &str,
        input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        Box::pin(async move {
            if input["kind"] == "approval" {
                json!({"outcome":"selected","optionId":"once"})
            } else {
                json!({"outcome":"selected","answers":{"choice":["Beta"]}})
            }
        })
    }
    fn call_tool(
        &self,
        _: &str,
        _: &str,
        _: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        Box::pin(async { json!({"success":true,"content":"fixture"}) })
    }
}
#[tokio::test]
async fn permissions_and_questions_round_trip_to_native_values() {
    let req = request("interact");
    let native = Session::open(&req, None, Some(Arc::new(Replies)))
        .await
        .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    native.turn(&req, tx, false).await.unwrap();
    let events = drain(&mut rx);
    let tool = events
        .iter()
        .find(|e| e["kind"] == "tool" && e["phase"] == "completed")
        .unwrap();
    assert_eq!(tool["input"]["permit"], "once");
    assert_eq!(tool["output"]["choice"], "b");
    native.close().await;
}
#[tokio::test]
async fn team_tools_are_loaded_eagerly_and_can_dispatch_through_mcp() {
    let mut req = request("delegate");
    req["runtimeTools"] = json!([
        {"name":"agenthub_delegate","inputSchema":{"type":"object","properties":{"memberId":{"type":"string","enum":["worker"]}}}},
        {"name":"agenthub_plan","inputSchema":{"type":"object"}},
        {"name":"agenthub_workflow_status","inputSchema":{"type":"object"}}
    ]);
    let native = Session::open(&req, None, Some(Arc::new(Replies))).await.unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    native.turn(&req, tx, false).await.unwrap();
    assert!(drain(&mut rx).iter().any(|event| event["phase"] == "turn_completed"));
    native.close().await;
}

#[tokio::test]
async fn native_http_failure_is_not_a_completed_answer() {
    let plugin = Plugin::default();
    let mut rx = plugin.start("run", request("upstream-error"), None).await.unwrap();
    let mut events = Vec::new();
    while let Some(event) = rx.recv().await { events.push(event); }
    assert!(events.iter().any(|event| event["kind"] == "error" && event["message"].as_str().unwrap().contains("NOT_FOUND (code 404)")));
    assert!(events.iter().any(|event| event["kind"] == "exit" && event["exitCode"] == 1));
    assert!(!events.iter().any(|event| event["kind"] == "message" || event["phase"] == "turn_completed"));
}
#[tokio::test]
async fn native_cancellation_settles_and_the_same_process_can_run_again() {
    let req = request("wait");
    let native = Arc::new(Session::open(&req, None, None).await.unwrap());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let run = native.clone();
    let turn = tokio::spawn(async move { run.turn(&req, tx, false).await });
    while rx.recv().await.unwrap()["kind"] != "thinking" {}
    native.cancel().await;
    tokio::time::timeout(Duration::from_secs(3), turn)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(drain(&mut rx).iter().any(|e| e["phase"] == "cancelled"));
    let (tx2, mut rx2) = mpsc::unbounded_channel();
    native.turn(&request("again"), tx2, true).await.unwrap();
    assert!(drain(&mut rx2)
        .iter()
        .any(|e| e["phase"] == "turn_completed"));
    native.close().await;
}
#[tokio::test]
async fn unsigned_account_fails_explicitly_instead_of_creating_fake_session() {
    let mut req = request("hello");
    req["env"]["FIXTURE_AUTH"] = json!("required");
    match Session::open(&req, None, None).await {
        Ok(_) => panic!("auth error was ignored"),
        Err(error) => assert!(error.to_string().contains("Authentication required")),
    }
}
#[tokio::test]
async fn detection_initializes_acp_without_starting_a_turn_or_opening_a_terminal() {
    let p = Plugin::default();
    let req = request("");
    let detected = p.detect(&req["instance"]).await;
    assert_eq!(detected["compatible"], true);
    assert!(!p.native_terminal_supported());
    assert!(p.terminal_plan(&req, None).await.is_err());
    assert!(config::process_request(&json!({"instance":{"executable":"agy","baseArgs":["usage"]}})).is_err());
    assert!(config::process_request(&json!({"instance":{"executable":"agy","providerOptions":{"accountGateway":true}}})).is_err());
}

#[test]
fn multi_select_answers_preserve_values_and_required_fields() {
    let form = json!({"requestedSchema":{"type":"object","required":["selected"],"properties":{"selected":{"type":"array","items":{"anyOf":[{"const":"one","title":"第一项"},{"const":"two","title":"第二项"}]},"minItems":1}}}});
    assert_eq!(
        interactions::form(&form).unwrap()["questions"][0]["multiSelect"],
        true
    );
    let answer = interactions::form_answer(
        &form,
        &json!({"outcome":"selected","answers":{"selected":["第二项","第一项"]}}),
    )
    .unwrap();
    assert_eq!(answer["content"]["selected"], json!(["two", "one"]));
    assert!(interactions::form_answer(&form, &json!({"outcome":"selected","answers":{}})).is_err());
    let mut optional_selection = form;
    optional_selection["requestedSchema"]["properties"]["selected"]["minItems"] = json!(0);
    assert_eq!(
        interactions::form_answer(
            &optional_selection,
            &json!({"outcome":"selected","answers":{"selected":[]}})
        )
        .unwrap()["content"]["selected"],
        json!([])
    );
}
