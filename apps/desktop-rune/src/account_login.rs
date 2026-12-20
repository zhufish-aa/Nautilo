//! Native counterpart of account-login.ts. OAuth credentials stay with the CLI.
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

type Outcome = Result<(), &'static str>;
pub enum Update {
    Stage(&'static str),
    Hint(String, String),
    Done(Outcome),
}
pub struct Login {
    pub updates: Receiver<Update>,
    pub hint: Option<(String, String)>,
    cancel: Sender<()>,
}
impl Drop for Login {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
    }
}

pub fn managed_dir(base: &Path, provider: &str, connection: &str) -> PathBuf {
    let name = if valid_id(connection) {
        format!("{provider}-{connection}")
    } else {
        format!("{provider}-account-{connection}")
    };
    base.join("account-profiles").join(name)
}
const PENDING: &str = ".nautilo-pending-login.json";
pub const PROVIDERS: [&str; 5] = [
    "codex",
    "claude-code",
    "antigravity",
    "opencode",
    "kimi-code",
];
fn valid_id(id: &str) -> bool {
    id.strip_prefix("account-")
        .is_some_and(|uuid| uuid.len() == 36 && uuid::Uuid::parse_str(uuid).is_ok())
}
fn plain(path: &Path, dir: bool) -> bool {
    let Ok(m) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.is_symlink()
        && if dir {
            m.is_dir()
        } else {
            m.is_file() && m.len() <= 4096
        }
}
fn pending(base: &Path, provider: &str, id: &str) -> Option<Value> {
    if !PROVIDERS.contains(&provider) || !valid_id(id) {
        return None;
    }
    let dir = managed_dir(base, provider, id);
    let path = dir.join(PENDING);
    if !plain(&base.join("account-profiles"), true) || !plain(&dir, true) || !plain(&path, false) {
        return None;
    }
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if v["profileId"] != id
        || v["providerId"] != provider
        || Path::new(v["directory"].as_str()?) != dir
        || !v["createdAt"].is_number()
    {
        return None;
    }
    Some(json!({"profileId":id,"providerId":provider,"createdAt":v["createdAt"]}))
}
pub fn resumable(base: &Path) -> Vec<Value> {
    let root = base.join("account-profiles");
    if !plain(&root, true) {
        return Vec::new();
    }
    let Ok(list) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut items = list
        .take(128)
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let (provider, suffix) = name.split_once("-account-")?;
            pending(base, provider, &format!("account-{suffix}"))
        })
        .collect::<Vec<_>>();
    items.sort_by_key(|v| std::cmp::Reverse(v["createdAt"].as_u64()));
    items
}
pub fn acknowledge(base: &Path, provider: &str, id: &str) {
    if pending(base, provider, id).is_some() {
        let _ = std::fs::remove_file(managed_dir(base, provider, id).join(PENDING));
    }
}
fn prepare(base: &Path, provider: &str, id: &str, dir: &Path) -> Outcome {
    if !PROVIDERS.contains(&provider) || !valid_id(id) || dir != managed_dir(base, provider, id) {
        return Err("无效的账号空间");
    }
    let exists = dir.try_exists().map_err(|_| "无法读取账号目录")?;
    if exists && pending(base, provider, id).is_none() {
        return Err("找不到待恢复的登录记录");
    }
    directory(base, provider, id, dir)?;
    if provider == "claude-code" {
        let home = dir.join("anthropic");
        if !home.exists() {
            private_dir(&home)?
        }
        if !plain(&home, true) {
            return Err("独立账号目录无效");
        }
    }
    if !exists {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let data = json!({"directory":dir,"providerId":provider,"profileId":id,"createdAt":now});
        let mut file =
            std::fs::File::create_new(dir.join(PENDING)).map_err(|_| "无法创建登录记录")?;
        writeln!(file, "{data}").map_err(|_| "无法保存登录记录")?;
    }
    Ok(())
}
#[cfg(windows)]
fn private_dir(path: &Path) -> Outcome {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
    };
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // Owner rights, inherited by files and subdirectories. Never change ACLs on an existing folder.
    let acl: Vec<_> = "D:P(A;OICI;FA;;;OW)".encode_utf16().chain([0]).collect();
    let mut sd = std::ptr::null_mut();
    // SAFETY: The strings are nul-terminated. The descriptor remains valid through CreateDirectoryW.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err("无法准备账号目录权限");
        }
        let attr = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let ok = CreateDirectoryW(name.as_ptr(), &attr);
        LocalFree(sd);
        if ok == 0 {
            return Err("无法创建独立账号目录");
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn private_dir(path: &Path) -> Outcome {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|_| "无法创建独立账号目录")
}
fn directory(base: &Path, provider: &str, id: &str, dir: &Path) -> Result<bool, &'static str> {
    if !dir.is_absolute() {
        return Err("请先保存独立账号目录");
    }
    let managed = dir == managed_dir(base, provider, id) && !id.contains(['/', '\\', ':']);
    if managed {
        let root = base.join("account-profiles");
        for path in [&*root, dir] {
            if !path.exists() {
                private_dir(path)?
            }
            let info = path.symlink_metadata().map_err(|_| "无法读取账号目录")?;
            if !info.is_dir() || info.is_symlink() {
                return Err("账号目录无效");
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if info.file_attributes() & 0x400 != 0 {
                    return Err("账号目录不能是重解析点");
                }
            }
        }
    }
    if !dir.is_dir() {
        return Err("指定的账号目录不存在");
    }
    Ok(managed)
}

pub(crate) fn executable(command: &str, provider: &str) -> Option<PathBuf> {
    if command.trim().is_empty() || command.contains(['\r', '\n', '\0']) {
        return None;
    }
    let user = Path::new(command);
    // As in main/opencode-login.ts, resolve native binaries beside the npm
    // launcher without running a shell or relying on the current directory.
    if cfg!(windows)
        && provider == "opencode"
        && user.is_absolute()
        && user.extension().is_some_and(|ext| {
            ["cmd", "bat", "ps1"]
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
    {
        let folder = user.parent()?;
        return [
            folder.join("opencode.exe"),
            folder.join("node_modules/opencode-ai/bin/opencode.exe"),
        ]
        .into_iter()
        .find(|p| p.is_file());
    }
    if user.is_absolute()
        && user.is_file()
        && (!cfg!(windows)
            || user
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")))
    {
        return Some(user.into());
    }
    if user.components().count() != 1 || command.contains(['/', '\\', ':']) {
        return None;
    }
    let file = if cfg!(windows) && user.extension().is_none() {
        format!("{command}.exe")
    } else {
        command.to_string()
    };
    if cfg!(windows) && !file.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    for folder in env::split_paths(&env::var_os("PATH")?).filter(|p| p.is_absolute()) {
        let p = folder.join(&file);
        if p.is_file() {
            return Some(p);
        }
        if provider == "opencode" && cfg!(windows) && file.eq_ignore_ascii_case("opencode.exe") {
            let p = folder.join("node_modules/opencode-ai/bin/opencode.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn start(
    base: PathBuf,
    provider: String,
    command: String,
    id: String,
    dir: PathBuf,
    creating: bool,
) -> Login {
    let (tx, updates) = mpsc::channel();
    let (cancel, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = (|| {
            if creating {
                if executable(&command, &provider).is_none() {
                    return Err("未找到可用的官方 CLI，请先在 Harness 管理中检查安装路径");
                }
                tx.send(Update::Stage("preparing"))
                    .map_err(|_| "已取消登录")?;
                prepare(&base, &provider, &id, &dir)?;
            }
            tx.send(Update::Stage("login")).map_err(|_| "已取消登录")?;
            run(&base, &provider, &command, &id, &dir, &tx, rx)
        })();
        let _ = tx.send(Update::Done(result));
    });
    Login {
        updates,
        hint: None,
        cancel,
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn run(
    base: &Path,
    provider: &str,
    command: &str,
    id: &str,
    dir: &Path,
    tx: &Sender<Update>,
    cancel: Receiver<()>,
) -> Outcome {
    let mut cmd = Command::new(
        executable(command, provider)
            .ok_or("请在 Harness 管理中选择已安装的原生 CLI 可执行文件")?,
    );
    cmd.env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for k in [
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "WINDIR",
        "ComSpec",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "HOME",
        "TMPDIR",
        "SHELL",
        "LANG",
        "LC_ALL",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        if let Some(v) = env::var_os(k) {
            cmd.env(k, v);
        }
    }
    let acp = provider == "antigravity";
    let managed = if acp {
        cmd.current_dir(base);
        false
    } else {
        let managed = directory(base, provider, id, dir)?;
        cmd.current_dir(dir);
        managed
    };
    match provider {
        "codex" => {
            cmd.arg("login").env("CODEX_HOME", dir);
        }
        "claude-code" => {
            cmd.args(["auth", "login"])
                .env("CLAUDE_CONFIG_DIR", dir)
                .env("ANTHROPIC_CONFIG_DIR", dir.join("anthropic"));
        }
        "kimi-code" => {
            cmd.arg("login")
                .env("KIMI_CODE_HOME", dir)
                .stderr(Stdio::piped());
        }
        "opencode" => {
            cmd.args(["console", "login"])
                .env("XDG_DATA_HOME", dir.join("data"))
                .env("XDG_STATE_HOME", dir.join("state"))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        }
        "antigravity" => {
            cmd.arg("acp").stdin(Stdio::piped()).stdout(Stdio::piped());
        }
        _ => return Err("此 Harness 不支持账号登录"),
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if cancel.try_recv().is_ok() {
        return Err("已取消登录");
    }
    let mut process = Process(
        cmd.spawn()
            .map_err(|_| "无法启动官方 CLI，请检查可执行文件路径")?,
    );
    let child = &mut process.0;
    let (out, rx) = mpsc::sync_channel::<String>(16);
    for pipe in [
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let out = out.clone();
        thread::spawn(move || {
            let mut buf = BufReader::new(pipe);
            loop {
                let mut bytes = Vec::new();
                let Ok(n) = buf.by_ref().take(65536).read_until(b'\n', &mut bytes) else {
                    break;
                };
                if n == 0
                    || out
                        .send(String::from_utf8_lossy(&bytes).into_owned())
                        .is_err()
                {
                    break;
                }
            }
        });
    }
    drop(out);
    let send = |p: &mut Child, msg: Value| -> Outcome {
        let stdin = p.stdin.as_mut().ok_or("登录通信已断开")?;
        writeln!(stdin, "{msg}").map_err(|_| "登录通信已断开")
    };
    if acp {
        send(
            child,
            json!({"id":1,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":1,"clientInfo":{"name":"nautilo","version":env!("CARGO_PKG_VERSION")},"clientCapabilities":{}}}),
        )?
    }
    let mut url = String::new();
    let mut code = String::new();
    let mut authenticated = false;
    let mut requested = false;
    let start = Instant::now();
    let mut exited = None;
    loop {
        if start.elapsed() > Duration::from_secs(300) {
            return Err("登录超时，请重新登录");
        }
        if !matches!(
            cancel.recv_timeout(Duration::from_millis(80)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            return Err("已取消登录");
        }
        let mut drained = false;
        for _ in 0..64 {
            let line = match rx.try_recv() {
                Ok(t) => t,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    drained = true;
                    break;
                }
            };
            if acp {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if msg["method"].is_string() {
                    if !msg["id"].is_null() {
                        send(
                            child,
                            json!({"jsonrpc":"2.0","id":msg["id"],"error":{"code":-32601,"message":"Sign-in only"}}),
                        )?
                    }
                } else if msg["id"] == 1 && !requested {
                    if msg["result"]["protocolVersion"] != 1
                        || !msg["result"]["authMethods"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|v| v["id"] == "oauth-personal"))
                    {
                        return Err("未检测到 Google 登录方式，请更新 Antigravity");
                    }
                    send(
                        child,
                        json!({"id":2,"jsonrpc":"2.0","method":"authenticate","params":{"methodId":"oauth-personal"}}),
                    )?;
                    requested = true;
                } else if msg["id"] == 2 && requested {
                    if !msg["error"].is_null() || !msg["result"].is_object() {
                        return Err("Google 登录未完成");
                    }
                    return Ok(());
                }
                continue;
            }
            let line = clean(&line);
            if provider == "opencode" && line.contains("Logged in as ") {
                authenticated = true
            }
            if hint(provider, &line, &mut url, &mut code) && !url.is_empty() {
                let _ = tx.send(Update::Hint(url.clone(), code.clone()));
            }
        }
        if exited.is_none() {
            exited = child
                .try_wait()
                .map_err(|_| "无法读取登录状态")?
                .map(|status| (status, Instant::now()));
        }
        if let Some((status, at)) = exited
            && (drained || at.elapsed() > Duration::from_secs(2))
        {
            if acp || !status.success() || (provider == "opencode" && !authenticated) {
                return Err("登录未完成，请重试或在官方 CLI 中登录");
            }
            break;
        }
    }
    if managed {
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
        let path = dir.join(".nautilo-verified-login.json");
        let tmp = dir.join(format!(".verified-{}", uuid::Uuid::new_v4()));
        let record = json!({"providerId":provider,"lastVerifiedAt":now});
        if let Ok(mut f) = std::fs::File::create_new(&tmp) {
            if writeln!(f, "{record}").is_ok() {
                drop(f);
                let _ = std::fs::rename(&tmp, &path);
            }
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Ok(())
}
fn clean(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for t in chars.by_ref() {
                if ('@'..='~').contains(&t) {
                    break;
                }
            }
        } else if !c.is_control() {
            out.push(c)
        }
    }
    out
}
fn hint(provider: &str, line: &str, url: &mut String, code: &mut String) -> bool {
    let oc = provider == "opencode";
    for prefix in if oc {
        &["Go to:"][..]
    } else {
        &[
            "Verification URL:",
            "Opening browser for Kimi device login:",
        ][..]
    } {
        if let Some((_, v)) = line.split_once(prefix)
            && let Some(candidate) = v.split_whitespace().next()
            && let Ok(u) = url::Url::parse(candidate)
            && u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.host_str().is_some_and(|h| {
                if oc {
                    h == "opencode.ai"
                } else {
                    matches!(
                        h,
                        "auth.kimi.com"
                            | "auth.kimi.ai"
                            | "kimi.com"
                            | "kimi.ai"
                            | "code.kimi.com"
                            | "www.kimi.com"
                            | "www.kimi.ai"
                            | "code.kimi.ai"
                    )
                }
            })
        {
            *url = u.into();
            return true;
        }
    }
    if let Some((label, v)) = line.rsplit_once(':')
        && ["enter code", "user code"]
            .iter()
            .any(|p| label.to_lowercase().ends_with(p))
    {
        let v = v.trim();
        if (4..=24).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            *code = v.to_string();
            return true;
        }
    }
    false
}

#[test]
fn settings_login_hints() {
    let (mut url, mut code) = (String::new(), String::new());
    assert!(!hint(
        "opencode",
        "Go to: https://opencode.ai.evil.example/",
        &mut url,
        &mut code
    ));
    assert!(hint(
        "opencode",
        &clean("Go to: \x1b[91mhttps://opencode.ai/login\x1b[0m"),
        &mut url,
        &mut code
    ));
    assert_eq!(url, "https://opencode.ai/login");
    assert!(hint(
        "kimi-code",
        "User code: TEST-123",
        &mut url,
        &mut code
    ));
    assert_eq!(code, "TEST-123");
}
