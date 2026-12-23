//! Native client for nautilo-core's authenticated JSON-lines gateway.
//! Each call gets a separate stream, so long polling never blocks a send.
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, String>;
pub trait Core {
    fn request(&self, method: &str, input: Value) -> Result<Value>;
}
pub struct Native {
    socket: String,
    token: PathBuf,
    pub data: PathBuf,
    pub stream: crate::assistant::Stream,
    _lease: File,
    owner: Option<Owner>,
}
struct Owner {
    child: Child,
    // Closing this pipe signals core to run its normal shutdown (including
    // terminal, resident agent and MCP cleanup) on its next heartbeat.
    shutdown: Sender<()>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            match self.child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(80)),
                _ => return,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub(crate) fn data_path() -> Result<PathBuf> {
    let path = std::env::var_os("NAUTILO_USER_DATA_DIR")
        .or_else(|| std::env::var_os("AGENTHUB_DATA_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let bin = std::env::current_exe().unwrap_or_default();
            if bin
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|p| p == "debug-desktop" || p == "preview-desktop")
                && bin
                    .ancestors()
                    .nth(2)
                    .and_then(|p| p.file_name())
                    .is_some_and(|p| p == "nautilo-rune")
                && let Some(root) = bin.ancestors().nth(4)
                && root.join("data").is_dir()
            {
                return root.join("data");
            }
            bin.with_file_name("data")
        });
    if !path.is_absolute() {
        return Err("数据目录必须是绝对路径。".into());
    }
    Ok(path)
}
// Older Windows clients may leave their token behind after closing.
// Never infer a live daemon from that file alone.
fn check_existing_core(data: &std::path::Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let db = data.join("agenthub.sqlite");
        if db.is_file() {
            match OpenOptions::new().read(true).share_mode(0).open(db) {
                Err(e) if e.raw_os_error() == Some(32) => {
                    return Err("数据目录仍由另一个核心占用，请先正常退出旧版。".into());
                }
                Err(e) => return Err(e.to_string()),
                _ => {}
            }
        }
    }
    #[cfg(unix)]
    if std::os::unix::net::UnixStream::connect(data.join("core.sock")).is_ok() {
        return Err("数据目录仍由另一个核心占用，请先正常退出旧版。".into());
    }
    Ok(())
}
impl Native {
    pub fn start() -> Result<Self> {
        Self::start_in(data_path()?)
    }
    fn start_in(data: PathBuf) -> Result<Self> {
        fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data.join("nautilo-rune.lock"))
            .map_err(|e| e.to_string())?;
        lease
            .try_lock()
            .map_err(|_| "该数据目录已有 Rune 实例。".to_owned())?;
        check_existing_core(&data)?;
        let bin = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = std::env::var_os("AGENTHUB_CORE_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                bin.with_file_name(format!("nautilo-core{}", std::env::consts::EXE_SUFFIX))
            });
        if !exe.is_absolute() || !exe.is_file() {
            return Err(format!("没有找到 Rust 核心 {}", exe.display()));
        }
        // Never replace another client's credentials, even with the same data root.
        let token = data.join("rune-core.token");
        #[cfg(windows)]
        let socket = format!(r"\\.\pipe\nautilo-rune-{}", uuid::Uuid::new_v4());
        #[cfg(unix)]
        let socket = data.join("rune-core.sock").to_string_lossy().into_owned();
        let mut cmd = Command::new(exe);
        cmd.arg("--serve")
            .current_dir(&data)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .env("AGENTHUB_DATA_DIR", &data)
            .env("NAUTILO_USER_DATA_DIR", &data)
            .env("AGENTHUB_SOCKET", &socket)
            .env("AGENTHUB_TOKEN_PATH", &token)
            .env_remove("NAUTILO_BROWSER_PORT")
            .env_remove("NAUTILO_BROWSER_STREAM")
            .env("NAUTILO_ASSISTANT_STREAM", "1");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("Rust 核心启动失败 {e}"))?;
        let mut output = BufReader::new(child.stdout.take().ok_or("读取核心启动信息失败")?);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let stream = crate::assistant::Stream::default();
        let deltas = stream.clone();
        let (shutdown, stop) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            let ready = output
                .read_line(&mut line)
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    serde_json::from_str::<Value>(&line)
                        .map_err(|_| "Rust 核心未就绪，请检查启动日志。".into())
                });
            if tx.send(ready).is_err() {
                return;
            }
            // Drain every heartbeat so that a long-lived window never fills the
            // pipe. Dropping the reader after the next heartbeat stops Core.
            while matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                line.clear();
                if !matches!(output.read_line(&mut line),Ok(n) if n>0) {
                    break;
                }
                if line.contains("assistant.text") {
                    deltas.append(&line);
                }
            }
        });
        let owner = Owner { child, shutdown };
        let ready = rx
            .recv_timeout(Duration::from_secs(40))
            .map_err(|_| "等待 Rust 核心启动超时")?;
        let ready = ready?;
        if ready["status"] != "ok"
            || ready["service"] != "core-daemon"
            || ready["socketPath"] != socket
        {
            return Err("核心返回的服务地址不匹配。".into());
        }
        Ok(Self {
            socket,
            token,
            data,
            stream,
            _lease: lease,
            owner: Some(owner),
        })
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        drop(self.owner.take());
        let _ = fs::remove_file(&self.token);
    }
}
fn receive<R: BufRead>(r: &mut R) -> Result<Value> {
    let mut line = String::new();
    if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Err("Rust 核心连接已关闭。".into());
    }
    serde_json::from_str(&line).map_err(|_| "核心响应格式错误。".into())
}
fn exchange(stream: impl Read + Write, token: &str, method: &str, input: Value) -> Result<Value> {
    let mut conn = BufReader::with_capacity(65536, stream);
    writeln!(conn.get_mut(), "{}", json!({"token":token.trim()})).map_err(|e| e.to_string())?;
    let auth = receive(&mut conn)?;
    if auth["ok"] != true || auth["requestId"] != "auth" {
        return Err("核心认证失败。".into());
    }
    let id = opencode_kit::client::message_id();
    writeln!(
        conn.get_mut(),
        "{}",
        json!({"request":{"method":method,"input":input,"requestId":id}})
    )
    .map_err(|e| e.to_string())?;
    let mut reply = receive(&mut conn)?;
    if reply["requestId"] != id {
        return Err("核心响应不匹配。".into());
    }
    if reply["ok"] != true {
        let err = &reply["error"];
        return Err(err["details"]["reason"]
            .as_str()
            .or_else(|| err["message"].as_str())
            .unwrap_or("请求失败")
            .to_owned());
    }
    Ok(reply["data"].take())
}
impl Core for Native {
    fn request(&self, method: &str, input: Value) -> Result<Value> {
        let token = fs::read_to_string(&self.token).map_err(|_| "无法读取本地核心凭据。")?;
        #[cfg(windows)]
        let stream = {
            use std::os::windows::fs::OpenOptionsExt;
            let until = Instant::now() + Duration::from_secs(12);
            loop {
                match OpenOptions::new()
                    .read(true)
                    .write(true)
                    .security_qos_flags(0x100000)
                    .open(&self.socket)
                {
                    Ok(pipe) => break pipe,
                    Err(e) if e.raw_os_error() == Some(231) && Instant::now() < until => {
                        thread::sleep(Duration::from_millis(30))
                    }
                    Err(e) => return Err(format!("无法连接 Rust 核心 {e}")),
                }
            }
        };
        #[cfg(unix)]
        let stream =
            std::os::unix::net::UnixStream::connect(&self.socket).map_err(|e| e.to_string())?;
        exchange(stream, &token, method, input)
    }
}
#[test]
#[ignore = "requires an explicit test root and a built core; never connects to a user's workspace"]
fn work_pages_core() -> Result<()> {
    let root =
        PathBuf::from(std::env::var_os("NAUTILO_RUNE_TEST_ROOT").ok_or("missing test root")?)
            .canonicalize()
            .map_err(|e| e.to_string())?;
    let data = root.join(format!("work-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&data).map_err(|e| e.to_string())?;
    let core = Native::start_in(data)?;
    let defs: Value =
        serde_json::from_str(include_str!("../assets/workflow-starters.json")).unwrap();
    for (i, template) in crate::items(&defs).iter().enumerate() {
        let mut d = template.clone();
        let id = format!("test-{i}");
        d["id"] = json!(id);
        let result = core.request("workflow.validate", json!({"definition":d}))?;
        assert_eq!(result["valid"], true, "{result}");
        let revision = core.request(
            "workflow.save",
            json!({"id":id,"revision":0,"name":d["name"],"layout":{"nodes":{}},"definition":d}),
        )?;
        assert_eq!(revision["revision"], 1);
        assert!(
            crate::items(&core.request("workflow.templates", json!({}))?)
                .iter()
                .any(|item| item["id"] == id)
        );
        core.request("workflow.archive", json!({"id":id,"revision":1}))?;
    }
    assert_eq!(core.request("workflow.list", json!({}))?, json!([]));
    assert_eq!(
        core.request("assistant.sessions", json!({}))?["items"],
        json!([])
    );
    assert_eq!(
        core.request("interaction.list", json!({"status":"pending"}))?,
        json!([])
    );
    let turn = json!({"id":"turn_example","text":"查看进度","reply":"暂时没有会话","status":"done","receipts":[]});
    let seq = core.request(
        "assistant.save",
        json!({"id":turn["id"],"kind":"turn","value":turn}),
    )?;
    let view = core.request("assistant.records", json!({"kind":"turn","limit":20}))?;
    assert_eq!(view[0]["seq"], seq["seq"]);
    assert_eq!(view[0]["value"], turn);
    Ok(())
}

#[test]
#[ignore = "requires a built nautilo-core and an explicit, isolated test root"]
fn real_core_round_trip() -> Result<()> {
    use crate::native::{ModelCache, handle};
    let root =
        PathBuf::from(std::env::var_os("NAUTILO_RUNE_TEST_ROOT").ok_or("missing test root")?)
            .canonicalize()
            .map_err(|e| e.to_string())?;
    let dir = root.join(format!("rune-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let data = dir.join("data");
    let project = dir.join("sample");
    fs::create_dir(&project).map_err(|e| e.to_string())?;
    let core = Native::start_in(data.clone())?;
    assert!(Native::start_in(data.clone()).is_err());
    assert_eq!(core.request("health.get", json!({}))?["status"], "ok");
    let cache = ModelCache::default();
    let call = |method, v| handle(&core, &cache, &data, method, &v);
    let empty = call("catalog", json!({}))?;
    assert_eq!(empty["projects"], json!([]));
    let p = call("project.add", json!({"rootPath":project}))?;
    let catalog = call("catalog", json!({}))?;
    assert!(p["id"].is_string());
    assert_eq!(catalog["projects"][0]["id"], p["id"]);
    call("panel.action", json!({"action":"addHarness","id":"codex"}))?;
    let catalog = call("catalog", json!({}))?;
    let a = crate::timeline::items(&catalog["agents"])
        .iter()
        .find(|a| a["enabled"] == true)
        .ok_or("no agent available in isolated database")?;
    let s = call(
        "create",
        json!({"title":"isolated","agentInstanceId":a["id"],"projectId":p["id"]}),
    )?;
    assert!(s["id"].is_string());
    let input = json!({"sessionId":s["id"],"projectId":p["id"]});
    let snapshot = call("open", input.clone())?;
    assert!(snapshot["revision"].is_number());
    assert_eq!(call("pending", input.clone())?["approvals"], json!([]));
    let mut detail = input.clone();
    detail["page"] = json!("session");
    assert_eq!(call("panel", detail)?["id"], s["id"]);
    let api = json!({"id":"test-only","name":"测试","enabled":true,"kind":"api","protocol":"responses","baseUrl":"https://example.com/v1","models":[
        {"id":"one","reasoningEfforts":["low","high"]},{"id":"two","reasoningEfforts":["high","max"]},{"id":"disabled","enabled":false}
    ]});
    core.request("connection.upsert", json!({"connection":api}))?;
    let scope = json!({"projectId":p["id"],"agentInstanceId":a["id"]});
    let mut choice = scope.clone();
    choice["model"] = json!("one");
    choice["connectionId"] = json!("test-only");
    choice["connectionRevision"] = json!(1);
    let mut config = scope.clone();
    config["selection"] = choice.clone();
    let bound = call("create", config.clone())?;
    assert_eq!(bound["connectionRevision"], 1);
    config["sessionId"] = bound["id"].clone();
    let menu = call("models", config.clone())?;
    assert_eq!(menu["models"].as_array().map(Vec::len), Some(2));
    assert_eq!(menu["models"][0]["id"], "one");
    choice["sourceConnectionId"] = json!("test-only");
    choice["sourceConnectionRevision"] = json!(1);
    choice["model"] = json!("two");
    choice["reasoningEffort"] = json!("max");
    config["selection"] = choice;
    let saved = call("configureModel", config.clone())?;
    assert_eq!(saved["model"], "two");
    assert_eq!(saved["reasoningEffort"], "max");
    assert_eq!(bound["permissionMode"], saved["permissionMode"]);
    assert_eq!(
        call("catalog", json!({}))?["projects"][0]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == bound["id"])
            .unwrap()["model"],
        "two"
    );
    config["selection"]["model"] = json!("disabled");
    assert!(call("configureModel", config).is_err());
    #[cfg(windows)]
    assert!(check_existing_core(&data).is_err());
    drop(core);
    assert!(!data.join("rune-core.token").exists());
    fs::write(data.join("core.token"), "stale").map_err(|e| e.to_string())?;
    check_existing_core(&data)?;
    assert_eq!(dir.parent(), Some(root.as_path()));
    if dir.canonicalize().ok().as_ref() == Some(&dir) {
        fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}
