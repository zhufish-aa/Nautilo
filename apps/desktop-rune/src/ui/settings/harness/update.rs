//! Local maintenance commands from provider-update-command.ts and provider-updates.ts.
use super::*;
use std::{
    io::Read,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};
const CAPACITY: usize = 256 * 1024;
enum Message {
    Bytes(Vec<u8>),
    Exit(i32),
    Failed(String),
}
pub(super) struct Update {
    cancel: mpsc::Sender<()>,
    progress: mpsc::Receiver<Message>,
    code: Option<i32>,
    label: String,
    buffer: Vec<u8>,
    output: String,
}
impl Drop for Update {
    fn drop(&mut self) {
        if self.code.is_none() {
            let _ = self.cancel.send(());
        }
    }
}
pub(super) fn supported(id: &str) -> bool {
    matches!(id, "codex" | "opencode" | "kimi-code" | "claude-code")
}
fn command_line(id: &str, path: &str) -> Option<(String, Vec<String>)> {
    if !supported(id) || path.trim().is_empty() {
        return None;
    }
    if id == "codex" {
        let normalized = path.replace('\\', "/");
        let lower = normalized.to_ascii_lowercase();
        let package = "/node_modules/@openai/codex";
        if let Some(position) = lower.rfind(package) {
            let end = position + package.len();
            let tail = &lower[end..];
            if tail.starts_with("/node_modules/") || tail.starts_with("/vendor/") {
                return Some((
                    "node".into(),
                    vec![
                        format!("{}/bin/codex.js", &normalized[..end]),
                        "update".into(),
                    ],
                ));
            }
        }
    }
    Some((
        path.into(),
        vec![
            if id == "opencode" {
                "upgrade"
            } else {
                "update"
            }
            .into(),
        ],
    ))
}
fn run(
    id: String,
    exe: String,
    args: Vec<String>,
    tx: mpsc::Sender<Message>,
    stop: mpsc::Receiver<()>,
) -> std::io::Result<i32> {
    let path = crate::account_login::executable(&exe, &id)
        .or_else(|| {
            let file = std::path::Path::new(&exe);
            if !cfg!(windows) {
                return None;
            }
            if file.is_absolute()
                && file.is_file()
                && file
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("cmd"))
            {
                return Some(file.to_owned());
            }
            if file.components().count() != 1 || file.extension().is_some() {
                return None;
            }
            std::env::split_paths(&std::env::var_os("PATH")?)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(format!("{exe}.cmd")))
                .find(|p| p.is_file())
        })
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "找不到 CLI 可执行文件")
        })?;
    let mut command = Command::new(path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn()?;
    let mut readers = Vec::new();
    for mut pipe in [
        child
            .stdout
            .take()
            .map(|v| Box::new(v) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|v| Box::new(v) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let sender = tx.clone();
        readers.push(thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut left = CAPACITY;
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if left > 0
                    && sender
                        .send(Message::Bytes(buf[..n.min(left)].to_vec()))
                        .is_err()
                {
                    break;
                }
                left = left.saturating_sub(n)
            }
        }))
    }
    let status = loop {
        if let Some(code) = child.try_wait()? {
            break code;
        }
        if !matches!(
            stop.recv_timeout(std::time::Duration::from_millis(60)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(-1);
        }
    };
    for reader in readers {
        let _ = reader.join();
    }
    Ok(status.code().unwrap_or(-1))
}
fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.into();
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MultiByteToWideChar(
                page: u32,
                flags: u32,
                input: *const u8,
                n: i32,
                out: *mut u16,
                cap: i32,
            ) -> i32;
        }
        let mut wide = vec![0u16; bytes.len()];
        // Both buffers are bounded by CAPACITY. Windows returns the number of initialized UTF-16 units.
        let n = unsafe {
            MultiByteToWideChar(
                936,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                wide.as_mut_ptr(),
                wide.len() as i32,
            )
        };
        if n > 0 {
            return String::from_utf16_lossy(&wide[..n as usize]);
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}
pub(super) fn start(s: &mut Desktop, tx: &mut Tx) {
    let m = &mut s.settings;
    if s.headless
        || m.busy
        || m.harness.update.is_some()
        || m.harness.pending.contains_key(&m.selected)
    {
        return;
    }
    let id = m.selected.clone();
    let Some((exe, args)) = command_line(&id, str_at(&m.detections[&id], "executable")) else {
        return;
    };
    let label = if exe == "node" {
        "Codex · npm / pnpm / bun".into()
    } else {
        format!("{} {}", provider_name(&id), args.join(" "))
    };
    let (send, progress) = mpsc::channel();
    let (cancel, stop) = mpsc::channel();
    m.harness.update = Some(Update {
        cancel,
        progress,
        code: None,
        label,
        buffer: vec![],
        output: String::new(),
    });
    thread::spawn(move || {
        let msg = match run(id, exe, args, send.clone(), stop) {
            Ok(exit) => Message::Exit(exit),
            Err(e) => Message::Failed(e.to_string()),
        };
        let _ = send.send(msg);
    });
    tx.wake_at(s.clock + 0.04)
}
pub(super) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    let m = &mut s.settings;
    let Some(u) = m.harness.update.as_mut() else {
        return false;
    };
    if u.code.is_some() {
        return false;
    }
    let mut redraw = false;
    while let Ok(msg) = u.progress.try_recv() {
        redraw = true;
        match msg {
            Message::Bytes(v) => u
                .buffer
                .extend_from_slice(&v[..v.len().min(CAPACITY - u.buffer.len())]),
            Message::Failed(e) => {
                u.buffer.extend_from_slice(e.as_bytes());
                u.code = Some(-1)
            }
            Message::Exit(n) => u.code = Some(n),
        }
    }
    if redraw {
        tx.scroll_to_bottom_instant("update-stream");
        u.output = decode(&u.buffer)
    }
    if u.code.is_none() {
        tx.wake_at(now + 0.08)
    } else if u.code == Some(0) {
        let id = m.selected.clone();
        detect(s, &id, true)
    }
    redraw
}
pub(super) fn close(s: &mut Desktop, _: &mut Tx) {
    let h = &mut s.settings.harness;
    if let Some(u) = h.update.as_ref()
        && u.code.is_none()
    {
        let _ = u.cancel.send(());
    } else {
        h.update = None
    }
}
pub(super) fn dialog_view(s: &Desktop, p: &Pal, size: (f32, f32)) -> Vec<El> {
    let m = &s.settings;
    let t = |a, b| m.title(a, b);
    let Some(u) = &m.harness.update else {
        return Vec::new();
    };
    let (status, color) = match u.code {
        None => (t("更新中…", "Updating…").into(), p.info),
        Some(0) => (t("更新完成", "Update complete").into(), p.success),
        Some(n) => (
            if m.english() {
                format!("Update failed (exit code {n})")
            } else {
                format!("更新失败（退出码 {n}）")
            },
            p.danger,
        ),
    };
    let title = format!("{} {}", t("更新", "Update"), provider_name(&m.selected));
    let desc = if m.english() {
        format!("Running {}. Live output below.", u.label)
    } else {
        format!("正在执行 {}，实时输出如下。", u.label)
    };
    let content = col()
        .w_full()
        .gap(12.)
        .child(label(&status, REGULAR, color))
        .child(scroll(
            p,
            "update-stream",
            280.,
            col()
                .w_full()
                .min_h(96.)
                .radius(8.)
                .fill(p.layer2)
                .padding(12.)
                .child(
                    text(u.output.clone())
                        .font(SMALL)
                        .color(p.muted)
                        .w_full()
                        .wrap(),
                ),
        ));
    let footer = row().w_full().child(space()).child(btn(
        p,
        "update-dismiss",
        if u.code.is_some() {
            t("关闭", "Close")
        } else {
            t("取消更新", "Cancel update")
        },
        None,
        u.code.is_some(),
        close,
    ));
    dialog(
        s, p, size, 560., "update", &title, &desc, content, footer, close,
    )
}
#[test]
fn settings_cli_update_uses_package_entrypoint() {
    assert_eq!(
        command_line(
            "codex",
            r"D:\tools\node_modules\@openai\codex\vendor\win32\codex.exe"
        ),
        Some((
            "node".into(),
            vec![
                "D:/tools/node_modules/@openai/codex/bin/codex.js".into(),
                "update".into()
            ]
        ))
    );
    assert_eq!(
        command_line("opencode", "opencode").unwrap().1,
        vec!["upgrade"]
    );
    assert!(command_line("custom", "test").is_none());
}
