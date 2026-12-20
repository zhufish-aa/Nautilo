//! Native Windows speech-to-text dictation helper (no synthetic OS keystrokes).
//! Spawns a hidden PowerShell worker using .NET System.Speech.Recognition and
//! streams recognized text back over stdout pipes.

use rune::Waker;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver},
};

pub enum VoiceEvent {
    Ready(String),
    Text(String),
    Error(String),
    Stopped,
}

#[derive(Default)]
pub struct Recorder {
    pub active: bool,
    pub locale: String,
    wake: Option<Waker>,
    rx: Option<Receiver<VoiceEvent>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Recorder {
    pub fn setup(&mut self, wake: Waker) {
        self.wake = Some(wake);
    }

    pub fn toggle(&mut self, zh: bool) -> Result<bool, String> {
        if self.active {
            self.stop();
            Ok(false)
        } else {
            self.start(zh)?;
            Ok(true)
        }
    }

    pub fn start(&mut self, zh: bool) -> Result<(), String> {
        self.stop();
        #[cfg(not(windows))]
        {
            let _ = zh;
            return Err("当前平台暂未内置本地语音识别引擎。".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let preferred = if zh { "zh-CN" } else { "en-US" };
            let script = format!(
                r#"$OutputEncoding = [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {{
  Add-Type -AssemblyName System.Speech
  $infos = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
  if (-not $infos -or $infos.Count -eq 0) {{
    Write-Output "ERR:未检测到已安装的 Windows 语音识别语言包（请在 Windows 设置 → 时间和语言 → 语音中安装）"
    exit 1
  }}
  $chosen = $infos | Where-Object {{ $_.Culture.Name -ieq "{preferred}" }} | Select-Object -First 1
  if (-not $chosen) {{ $chosen = $infos | Select-Object -First 1 }}
  $rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine($chosen)
  $rec.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
  $rec.SetInputToDefaultAudioDevice()
  Write-Output ("READY:" + $chosen.Culture.Name)
  [Console]::Out.Flush()
  while ($true) {{
    $res = $rec.Recognize((New-Object TimeSpan(0, 0, 15)))
    if ($res -and $res.Text) {{
      Write-Output ("TEXT:" + $res.Text)
      [Console]::Out.Flush()
    }}
  }}
}} catch {{
  Write-Output ("ERR:" + $_.Exception.Message)
  exit 1
}}"#
            );
            let mut cmd = Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(0x0800_0000);
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("无法启动语音识别进程：{e}"))?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| "无法读取语音识别输出流。".to_owned())?;
            *self.child.lock().unwrap() = Some(child);
            let (tx, rx) = mpsc::channel();
            let wake = self.wake.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    let ev = if let Some(loc) = trimmed.strip_prefix("READY:") {
                        Some(VoiceEvent::Ready(loc.trim().to_owned()))
                    } else if let Some(txt) = trimmed.strip_prefix("TEXT:") {
                        let t = txt.trim();
                        if !t.is_empty() {
                            Some(VoiceEvent::Text(t.to_owned()))
                        } else {
                            None
                        }
                    } else if let Some(err) = trimmed.strip_prefix("ERR:") {
                        Some(VoiceEvent::Error(err.trim().to_owned()))
                    } else {
                        None
                    };
                    if let Some(ev) = ev {
                        let _ = tx.send(ev);
                        if let Some(w) = &wake {
                            w();
                        }
                    }
                }
                let _ = tx.send(VoiceEvent::Stopped);
                if let Some(w) = &wake {
                    w();
                }
            });
            self.rx = Some(rx);
            self.active = true;
            self.locale = preferred.to_owned();
            Ok(())
        }
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.rx = None;
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn drain(&mut self) -> Vec<VoiceEvent> {
        let mut out = Vec::new();
        let mut stopped = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                if matches!(ev, VoiceEvent::Stopped | VoiceEvent::Error(_)) {
                    stopped = true;
                }
                out.push(ev);
            }
        }
        if stopped {
            self.stop();
        }
        out
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}
