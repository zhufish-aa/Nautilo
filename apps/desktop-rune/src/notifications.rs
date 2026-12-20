//! Notifications are emitted on changes to the live projection only, never on opening a session.
use super::*;
#[derive(Default)]
pub(crate) struct Notifications {
    #[cfg(windows)]
    window: isize,
    expires: Option<f64>,
}
impl Notifications {
    pub(crate) fn poll(&mut self, now: f64, tx: &mut Tx, enabled: bool) {
        #[cfg(windows)]
        if self.window == 0 {
            // The active HWND belongs to the calling GUI thread. Do not use the
            // system foreground handle, which may belong to another application.
            self.window =
                unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
        }
        if let Some(end) = self.expires {
            if !enabled || now >= end {
                self.clear()
            } else {
                tx.wake_at(end)
            }
        }
    }
    pub(crate) fn clear(&mut self) {
        #[cfg(windows)]
        if self.expires.take().is_some() {
            use windows_sys::Win32::UI::Shell::*;
            let n = self.icon();
            // Delete only this process's temporary icon.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &n);
            }
        }
    }
    #[cfg(windows)]
    fn icon(&self) -> windows_sys::Win32::UI::Shell::NOTIFYICONDATAW {
        use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;
        // All members are primitive Win32 fields and zero-initializable unions.
        let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.window;
        n.uID = 0x4e54;
        n
    }
    #[cfg(windows)]
    pub(crate) fn show(&mut self, title: &str, body: &str, sound: bool, now: f64) {
        use windows_sys::Win32::UI::{
            Shell::*,
            WindowsAndMessaging::{IDI_APPLICATION, IsWindow, LoadIconW},
        };
        if self.window == 0 || unsafe { IsWindow(self.window) } == 0 {
            return;
        }
        let mut n = self.icon();
        n.uFlags = NIF_ICON | NIF_INFO;
        n.dwInfoFlags = NIIF_INFO | if sound { 0 } else { NIIF_NOSOUND };
        // LoadIconW with a predefined resource returns a shared icon.
        n.hIcon = unsafe { LoadIconW(0, IDI_APPLICATION) };
        let mut heading = [0u16; 64];
        let mut message = [0u16; 256];
        for (out, c) in heading.iter_mut().take(63).zip(title.encode_utf16()) {
            *out = c
        }
        for (out, c) in message.iter_mut().take(255).zip(body.encode_utf16()) {
            *out = c
        }
        n.szInfoTitle = heading;
        n.szInfo = message;
        let action = if self.expires.is_some() {
            NIM_MODIFY
        } else {
            NIM_ADD
        };
        // The shell copies the fixed-size structure before returning.
        if unsafe { Shell_NotifyIconW(action, &n) } != 0 {
            self.expires = Some(now + 15.)
        }
    }
}
impl Desktop {
    pub(crate) fn notify_run(&mut self, _summary: &str) {
        #[cfg(windows)]
        if !self.headless && self.settings.notifications() {
            let name = self
                .current()
                .map(|v| str_at(v, "title"))
                .unwrap_or_default()
                .to_string();
            self.notifications.show(
                &format!("Nautilo · {_summary}"),
                &name,
                self.settings.sound(),
                self.clock,
            )
        }
    }
}
