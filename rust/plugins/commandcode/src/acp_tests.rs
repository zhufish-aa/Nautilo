use super::*;
use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

struct Fixture {
    directory: PathBuf,
    executable: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nautilo-commandcode-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&directory)?;
        let script = directory.join("fixture.cjs");
        // The standalone launcher lets the tests keep baseArgs reserved for
        // the user's headless options, just like an installed CLI.
        let source = include_bytes!("../tests/fixtures/fake-command-code.cjs");
        std::fs::write(&script, source)?;
        #[cfg(unix)]
        let executable = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))?;
            script
        };
        #[cfg(windows)]
        let executable = {
            let executable = directory.join("fixture.cmd");
            std::fs::write(&executable, "@node \"%~dp0fixture.cjs\" %*\r\n")?;
            executable
        };
        Ok(Self {
            directory,
            executable,
        })
    }

    fn request(&self, prompt: &str) -> Value {
        json!({
            "instance":{"id":"commandcode","providerId":"commandcode","executable":self.executable},
            "localSessionId":"local","cwd":self.directory,"prompt":prompt,
            "model":"model","reasoningEffort":"high","timeoutMs":5000,"idleTimeoutMs":3000,
        })
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.directory.join("acp.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

async fn collect(mut events: mpsc::UnboundedReceiver<Value>) -> Vec<Value> {
    tokio::time::timeout(Duration::from_secs(8), async {
        let mut output = Vec::new();
        while let Some(event) = events.recv().await {
            let exit = event["kind"] == "exit";
            output.push(event);
            if exit {
                return output;
            }
        }
        panic!("Missing exit: {output:?}");
    })
    .await
    .expect("Command Code test turn did not settle")
}

async fn run(
    plugin: &CommandCodePlugin,
    id: &str,
    request: Value,
    resume: Option<&str>,
) -> Vec<Value> {
    collect(
        plugin
            .start(id, request, resume.map(str::to_owned))
            .await
            .unwrap(),
    )
    .await
}

fn ready(events: &[Value]) -> &Value {
    &events
        .iter()
        .find(|event| event["phase"] == "runtime_ready")
        .unwrap_or_else(|| panic!("Missing runtime telemetry: {events:?}"))["raw"]
}

fn assert_reply(events: &[Value], text: &str, exit: i64) {
    assert_eq!(events.last().unwrap()["exitCode"], exit, "{events:?}");
    let finished = events
        .iter()
        .position(|e| e["phase"] == "turn_completed")
        .unwrap();
    assert!(
        events[..finished]
            .iter()
            .any(|event| event["kind"] == "message"
                && event["phase"] == "completed"
                && event["text"] == text),
        "{events:?}"
    );
}

#[tokio::test]
async fn reuses_cli_and_native_history_through_display_changes_and_reopens_after_release() {
    let fixture = Fixture::new().unwrap();
    let plugin = CommandCodePlugin::new();
    let first = run(&plugin, "first", fixture.request("one"), None).await;
    let mut next = fixture.request("two");
    next["contextWindow"] = json!(128000);
    let second = run(&plugin, "second", next.clone(), Some("fixture-session")).await;
    assert_reply(&first, "reply:one", 0);
    assert_reply(&second, "reply:two", 0);
    assert_eq!(ready(&first)["reused"], false);
    assert_eq!(ready(&second)["reused"], true);
    assert_eq!(ready(&first)["pid"], ready(&second)["pid"]);
    assert!(first
        .iter()
        .any(|event| event["commands"][0]["name"] == "compact"));
    assert!(first
        .iter()
        .any(|event| event["usageScope"] == "turn" && event["cachedInputTokens"] == 1));

    plugin.release_session(&next).await.unwrap();
    next["env"]["COMMAND_CODE_FIXTURE"] = json!("load-only");
    let third = run(&plugin, "third", next, Some("fixture-session")).await;
    assert_reply(&third, "reply:two", 0);
    assert_ne!(ready(&second)["pid"], ready(&third)["pid"]);
    assert!(third
        .iter()
        .any(|event| event["providerSessionId"] == "fixture-session"));
    assert!(!third
        .iter()
        .any(|event| event.to_string().contains("HISTORY MUST NOT REPLAY")));
    let methods: Vec<_> = fixture
        .log()
        .into_iter()
        .map(|entry| entry["method"].clone())
        .collect();
    assert_eq!(
        methods,
        [
            "help",
            "initialize",
            "session/new",
            "session/set_config_option",
            "session/set_config_option",
            "session/prompt",
            "session/prompt",
            "session/close",
            "initialize",
            "session/list",
            "session/load",
            "session/set_config_option",
            "session/set_config_option",
            "session/prompt"
        ]
    );
    plugin.dispose().await;
}

#[tokio::test]
async fn only_falls_back_before_submitting_a_prompt() {
    for config in ["legacy", "old-protocol"] {
        let fixture = Fixture::new().unwrap();
        let plugin = CommandCodePlugin::new();
        let mut request = fixture.request("old");
        request["env"]["COMMAND_CODE_FIXTURE"] = json!(config);
        let events = run(&plugin, "old", request, Some("headless-id")).await;
        assert_reply(&events, "headless:old", 0);
        assert_eq!(ready(&events)["transport"], "ndjson");
        assert!(events
            .iter()
            .any(|e| e["providerSessionId"] == "headless-id"));
        assert!(!fixture
            .log()
            .iter()
            .any(|e| e["method"] == "session/prompt"));
        plugin.dispose().await;
    }

    let fixture = Fixture::new().unwrap();
    let plugin = CommandCodePlugin::new();
    let events = run(
        &plugin,
        "lost",
        fixture.request("disconnect"),
        Some("saved"),
    )
    .await;
    assert_eq!(events.last().unwrap()["exitCode"], 1, "{events:?}");
    assert!(!fixture.log().iter().any(|e| e["method"] == "headless"));
    let next = run(&plugin, "retry", fixture.request("continue"), Some("saved")).await;
    assert_reply(&next, "reply:continue", 0);
    assert_ne!(ready(&events)["pid"], ready(&next)["pid"]);
    assert!(next.iter().any(|e| e["providerSessionId"] == "saved"));
    plugin.dispose().await;
}

#[tokio::test]
async fn cancellation_reuses_an_acknowledging_worker_and_retires_a_stalled_worker() {
    let fixture = Fixture::new().unwrap();
    let plugin = CommandCodePlugin::new();
    let mut first_pid = None;
    for (id, text) in [("cancelled", "wait"), ("unstoppable", "stall")] {
        let mut events = plugin
            .start(id, fixture.request(text), Some("saved".into()))
            .await
            .unwrap();
        let pid = tokio::time::timeout(Duration::from_secs(5), async {
            let mut pid = Value::Null;
            while let Some(event) = events.recv().await {
                if event["phase"] == "runtime_ready" {
                    pid = event["raw"]["pid"].clone();
                }
                if event["kind"] == "thinking" {
                    return pid;
                }
            }
            panic!("The cancellable turn never started");
        })
        .await
        .unwrap();
        if id == "cancelled" {
            first_pid = Some(pid);
        } else {
            assert_eq!(first_pid.as_ref(), Some(&pid));
        }
        plugin.cancel(id).await;
        assert_eq!(collect(events).await.last().unwrap()["exitCode"], 130);
    }
    let recovered = run(
        &plugin,
        "after-stop",
        fixture.request("after"),
        Some("saved"),
    )
    .await;
    assert_reply(&recovered, "reply:after", 0);
    assert_ne!(first_pid.as_ref(), Some(&ready(&recovered)["pid"]));
    plugin.dispose().await;
}

#[tokio::test]
async fn budget_and_configuration_apply_to_each_resident_turn() {
    let fixture = Fixture::new().unwrap();
    let plugin = CommandCodePlugin::new();
    let first = run(&plugin, "first", fixture.request("hello"), Some("saved")).await;
    assert_reply(&first, "reply:hello", 0);
    let mut request = fixture.request("overflow");
    request["maxOutputBytes"] = json!(4096);
    let overflowing = run(&plugin, "overflow", request, Some("saved")).await;
    assert_eq!(overflowing.last().unwrap()["exitCode"], 1);
    assert!(overflowing
        .iter()
        .any(|event| event["reason"] == "max_output"));
    assert_eq!(ready(&first)["pid"], ready(&overflowing)["pid"]);
    let recovered = run(&plugin, "fresh", fixture.request("recover"), Some("saved")).await;
    assert_reply(&recovered, "reply:recover", 0);
    assert_ne!(ready(&recovered)["pid"], ready(&first)["pid"]);

    let mut changed = fixture.request("changed");
    changed["permissionMode"] = json!("plan");
    let last = run(&plugin, "changed", changed, Some("saved")).await;
    assert_reply(&last, "reply:changed", 0);
    assert_ne!(ready(&recovered)["pid"], ready(&last)["pid"]);
    assert_eq!(ready(&last)["reason"], "configuration_changed");
    assert!(fixture
        .log()
        .iter()
        .any(|e| e["method"] == "session/set_mode" && e["params"]["modeId"] == "plan"));
    plugin.dispose().await;
}

struct Dialogs(mpsc::UnboundedSender<Value>);

impl DaemonChannel for Dialogs {
    fn ask(
        &self,
        run: &str,
        input: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        assert_eq!(run, "dialogs");
        Box::pin(async move {
            if input["kind"] == "approval" {
                assert_eq!(input["options"][1]["intent"], "reject");
                json!({"outcome":"selected","optionId":"reject_once"})
            } else {
                assert_eq!(input["questions"][0]["question"], "Which colour?");
                json!({"outcome":"selected","answers":{"choice":[input["questions"][0]["options"][1]["label"]]}})
            }
        })
    }

    fn call_tool(
        &self,
        _: &str,
        _: &str,
        _: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + Send + '_>> {
        panic!("Unexpected test runtime tool")
    }

    fn publish_session(
        &self,
        binding: &str,
        event: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        assert_eq!(binding, "background-binding");
        let _ = self.0.send(event);
        Box::pin(async {})
    }
}

#[tokio::test]
async fn routes_native_choices_and_keeps_late_updates_out_of_the_next_turn() {
    let fixture = Fixture::new().unwrap();
    let plugin = CommandCodePlugin::new();
    let (sender, mut background) = mpsc::unbounded_channel();
    plugin.set_daemon_channel(Arc::new(Dialogs(sender)));
    let dialogs = run(&plugin, "dialogs", fixture.request("interact"), None).await;
    assert_reply(&dialogs, "reply:reject_once,option_1", 0);
    let mut request = fixture.request("background");
    request["sessionBindingId"] = json!("background-binding");
    let events = run(&plugin, "background", request, Some("fixture-session")).await;
    assert_reply(&events, "reply:background", 0);
    assert!(!events.iter().any(|v| v["callId"] == "background-1"));
    let late = tokio::time::timeout(Duration::from_secs(2), background.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(late["callId"], "background-1");
    let next = run(
        &plugin,
        "next",
        fixture.request("next"),
        Some("fixture-session"),
    )
    .await;
    assert_reply(&next, "reply:next", 0);
    assert!(!next.iter().any(|v| v["callId"] == "background-1"));
    plugin.dispose().await;
}
