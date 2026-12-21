//! Link & local-file context menus, quick copy actions, and native right-side file preview drawer.

use super::markdown::{MarkdownVariant, render_markdown, resolve_path_against_project};
use super::tokens::*;
use crate::timeline_model::{is_image_path, path_basename};
use crate::ui::g;
use crate::{Action, Desktop};
use opencode_ui::scroller::scroller;
use rune::{Color, El, FileDialogOptions, Icon, TextStyle, Tx, col, el, icon, row, text};
use serde_json::json;
use session_view::palette::Pal;
use std::path::Path;

const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_PREVIEW_LINES: usize = 2500;

#[derive(Clone, Debug)]
pub enum ContextTarget {
    WebUrl { url: String },
    LocalFile { path: String, line: Option<usize> },
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub target: ContextTarget,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Markdown,
    Csv { delimiter: char },
    Code { lang: String },
    Unsupported,
}

#[derive(Clone, Debug)]
pub struct FilePreviewState {
    pub path: String,
    pub name: String,
    pub line: Option<usize>,
    pub kind: PreviewKind,
    pub text: Option<String>,
    pub error: Option<String>,
    pub byte_size: u64,
    pub truncated: bool,
    pub show_source: bool,
}

// ---------------------------------------------------------------------------
// File URL & OS Helpers
// ---------------------------------------------------------------------------

pub fn path_to_file_url(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let mut encoded = String::with_capacity(norm.len() + 16);
    for ch in norm.chars() {
        match ch {
            ' ' => encoded.push_str("%20"),
            '%' => encoded.push_str("%25"),
            '#' => encoded.push_str("%23"),
            '?' => encoded.push_str("%3F"),
            _ => encoded.push(ch),
        }
    }
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

pub fn is_browser_previewable_path(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "html" | "htm" | "pdf" | "mp4" | "webm" | "mov" | "mp3" | "wav" | "ogg" | "m4a"
    )
}

pub struct DetectedEditor {
    pub name: &'static str,
    pub cmd: &'static str,
}

fn find_on_path(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for cand in candidates {
            let full = dir.join(cand);
            if full.is_file() {
                return Some(full.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub fn detected_editors() -> &'static [(DetectedEditor, String)] {
    static EDITORS: std::sync::OnceLock<Vec<(DetectedEditor, String)>> = std::sync::OnceLock::new();
    EDITORS.get_or_init(|| {
        let mut out = Vec::new();
        #[cfg(windows)]
        let specs: &[(DetectedEditor, &[&str])] = &[
            (
                DetectedEditor {
                    name: "Cursor",
                    cmd: "cursor",
                },
                &["cursor.cmd", "cursor.exe", "cursor"],
            ),
            (
                DetectedEditor {
                    name: "VS Code",
                    cmd: "code",
                },
                &["code.cmd", "code.exe", "code"],
            ),
        ];
        #[cfg(not(windows))]
        let specs: &[(DetectedEditor, &[&str])] = &[
            (
                DetectedEditor {
                    name: "Cursor",
                    cmd: "cursor",
                },
                &["cursor"],
            ),
            (
                DetectedEditor {
                    name: "VS Code",
                    cmd: "code",
                },
                &["code"],
            ),
        ];
        for (meta, names) in specs {
            if let Some(bin) = find_on_path(names) {
                out.push((
                    DetectedEditor {
                        name: meta.name,
                        cmd: meta.cmd,
                    },
                    bin,
                ));
            }
        }
        out
    })
}

pub fn open_in_editor(bin: &str, path: &str, line: Option<usize>) {
    let target = match line {
        Some(ln) => format!("{path}:{ln}"),
        None => path.to_owned(),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let is_cmd = bin.to_ascii_lowercase().ends_with(".cmd")
            || bin.to_ascii_lowercase().ends_with(".bat");
        let mut cmd = if is_cmd {
            let mut c = std::process::Command::new("cmd.exe");
            c.args(["/d", "/c", bin, "-g", &target]);
            c
        } else {
            let mut c = std::process::Command::new(bin);
            c.args(["-g", &target]);
            c
        };
        let _ = cmd.creation_flags(CREATE_NO_WINDOW).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new(bin)
            .args(["-g", &target])
            .spawn();
    }
}

pub fn open_folder_in_explorer(dir: &str) {
    #[cfg(windows)]
    {
        let win_path = dir.replace('/', "\\");
        let _ = std::process::Command::new("explorer.exe")
            .arg(win_path)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

pub fn open_terminal_in_dir(dir: &str) {
    #[cfg(windows)]
    {
        let win_path = dir.replace('/', "\\");
        if find_on_path(&["wt.exe"]).is_some() {
            if std::process::Command::new("wt.exe")
                .args(["-d", &win_path])
                .spawn()
                .is_ok()
            {
                return;
            }
        }
        let _ = std::process::Command::new("cmd.exe")
            .args([
                "/d",
                "/c",
                "start",
                "",
                "powershell.exe",
                "-NoExit",
                "-Command",
                &format!("Set-Location -LiteralPath '{}'", win_path.replace('\'', "''")),
            ])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-a", "Terminal", dir])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("x-terminal-emulator")
            .current_dir(dir)
            .spawn();
    }
}

pub fn relative_path_with_line(s: &Desktop, resolved: &str, line: Option<usize>) -> String {
    let norm = resolved.replace('\\', "/");
    let roots: [Option<&str>; 2] = [
        s.current()
            .map(|c| crate::timeline::str_at(c, "nativeWorkingDirectory"))
            .filter(|r| !r.is_empty()),
        crate::ui::starter::project(s)
            .map(|p| crate::timeline::str_at(p, "rootPath"))
            .filter(|r| !r.is_empty()),
    ];
    let rel = roots
        .into_iter()
        .flatten()
        .find_map(|root| {
            let root_norm = root.replace('\\', "/");
            let root_trim = root_norm.trim_end_matches('/');
            #[cfg(windows)]
            let matches_prefix = norm
                .get(..root_trim.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(root_trim));
            #[cfg(not(windows))]
            let matches_prefix = norm.starts_with(root_trim);
            if matches_prefix {
                let tail = &norm[root_trim.len()..];
                if let Some(stripped) = tail.strip_prefix('/') {
                    if !stripped.is_empty() {
                        return Some(stripped.to_owned());
                    }
                }
            }
            None
        })
        .unwrap_or(norm);
    match line {
        Some(ln) => format!("{rel}:{ln}"),
        None => rel,
    }
}

pub fn reveal_in_folder(path: &str) {
    #[cfg(windows)]
    {
        let win_path = path.replace('/', "\\");
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{win_path}"))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", path])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = Path::new(path).parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

fn suggest_url_filename(url: &str) -> String {
    let stripped = url
        .split('#')
        .next()
        .unwrap_or(url)
        .split('?')
        .next()
        .unwrap_or(url);
    let last = stripped
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    if !last.is_empty() && last.contains('.') && last.len() <= 96 {
        last.to_owned()
    } else {
        "download.html".to_owned()
    }
}

pub fn save_url_as(s: &mut Desktop, tx: &mut Tx, url: String) {
    let zh = !s.settings.english();
    let default_name = suggest_url_filename(&url);
    let opts = FileDialogOptions {
        title: if zh {
            "链接另存为".into()
        } else {
            "Save link as".into()
        },
        file_name: Some(default_name),
        ..Default::default()
    };
    tx.save_file(opts, move |s: &mut Desktop, result, _tx: &mut Tx| {
        if let Ok(Some(dest)) = result {
            let url_clone = url.clone();
            let dest_display = dest.display().to_string();
            s.status = if !s.settings.english() {
                format!("正在下载保存到 {dest_display}…")
            } else {
                format!("Downloading to {dest_display}…")
            };
            std::thread::spawn(move || {
                if let Ok(mut resp) = ureq::get(&url_clone).call() {
                    if let Ok(bytes) = resp.body_mut().read_to_vec() {
                        let _ = std::fs::write(&dest, bytes);
                    }
                }
            });
        }
    });
}

pub fn save_local_file_as(s: &mut Desktop, tx: &mut Tx, src_path: String) {
    let zh = !s.settings.english();
    let default_name = path_basename(&src_path).to_owned();
    let opts = FileDialogOptions {
        title: if zh { "另存为".into() } else { "Save as".into() },
        file_name: Some(default_name),
        ..Default::default()
    };
    tx.save_file(opts, move |s: &mut Desktop, result, _tx: &mut Tx| {
        if let Ok(Some(dest)) = result {
            match std::fs::copy(&src_path, &dest) {
                Ok(_) => {
                    s.status = if !s.settings.english() {
                        format!("已保存到 {}", dest.display())
                    } else {
                        format!("Saved to {}", dest.display())
                    };
                }
                Err(e) => {
                    s.status = if !s.settings.english() {
                        format!("保存失败：{e}")
                    } else {
                        format!("Save failed: {e}")
                    };
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// File Preview Loader & Routing
// ---------------------------------------------------------------------------

pub fn open_file_preview_or_media(s: &mut Desktop, raw_path: &str, line: Option<usize>, tx: &mut Tx) {
    let resolved = resolve_path_against_project(s, raw_path);
    if is_image_path(&resolved) {
        let name = path_basename(&resolved).to_owned();
        s.timeline_ui.open_lightbox(resolved, name);
        tx.animated();
        return;
    }
    if is_browser_previewable_path(&resolved) && Path::new(&resolved).is_file() {
        let url = path_to_file_url(&resolved);
        crate::ui::browser::open_url_in_new_tab(s, tx, &url);
        return;
    }
    let state = load_file_preview(&resolved, line, !s.settings.english());
    let mut doc = opencode_code_view::CodeDocState::new(
        &resolved,
        state.text.as_deref().unwrap_or(""),
    );
    doc.set_wrap(true);
    if let Some(ln) = line {
        doc.scroll_to_line("nautilo-file-preview-code-scroll", ln as u32, true, tx);
    }
    s.timeline_ui.preview_code_doc = doc;
    s.timeline_ui.open_file_preview(state);
    crate::ui::dock::open(s, "panel/preview");
    tx.animated();
}

pub fn load_file_preview(path: &str, line: Option<usize>, zh: bool) -> FilePreviewState {
    let name = path_basename(path).to_owned();
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let meta = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(_) => {
            return FilePreviewState {
                path: path.to_owned(),
                name,
                line,
                kind: PreviewKind::Unsupported,
                text: None,
                error: Some(
                    if zh {
                        "找不到该文件，可能已被移动或删除。"
                    } else {
                        "File not found. It may have been moved or deleted."
                    }
                    .into(),
                ),
                byte_size: 0,
                truncated: false,
                show_source: false,
            };
        }
    };

    if !meta.is_file() {
        return FilePreviewState {
            path: path.to_owned(),
            name,
            line,
            kind: PreviewKind::Unsupported,
            text: None,
            error: Some(
                if zh {
                    "目标是一个目录而非文件，可使用下方按钮在资源管理器中打开。"
                } else {
                    "Target is a directory. Use Reveal in Explorer below."
                }
                .into(),
            ),
            byte_size: 0,
            truncated: false,
            show_source: false,
        };
    }

    let byte_size = meta.len();
    let binary_ext = matches!(
        ext.as_str(),
        "exe"
            | "dll"
            | "so"
            | "dylib"
            | "zip"
            | "tar"
            | "gz"
            | "7z"
            | "rar"
            | "docx"
            | "doc"
            | "xlsx"
            | "xls"
            | "pptx"
            | "ppt"
            | "sqlite"
            | "db"
            | "wasm"
            | "ttf"
            | "otf"
            | "woff"
            | "woff2"
            | "pdf"
            | "mp4"
            | "mov"
            | "webm"
            | "mp3"
            | "wav"
    );
    if binary_ext {
        return FilePreviewState {
            path: path.to_owned(),
            name,
            line,
            kind: PreviewKind::Unsupported,
            text: None,
            error: None,
            byte_size,
            truncated: false,
            show_source: false,
        };
    }

    let Ok(mut file) = std::fs::File::open(p) else {
        return FilePreviewState {
            path: path.to_owned(),
            name,
            line,
            kind: PreviewKind::Unsupported,
            text: None,
            error: Some(
                if zh {
                    "无法读取该文件（权限不足或被占用）。"
                } else {
                    "Unable to read file."
                }
                .into(),
            ),
            byte_size,
            truncated: false,
            show_source: false,
        };
    };
    use std::io::Read;
    let mut buf = Vec::with_capacity((byte_size as usize).min(MAX_PREVIEW_BYTES + 1));
    let _ = file
        .by_ref()
        .take((MAX_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut buf);
    let truncated = buf.len() > MAX_PREVIEW_BYTES;
    if truncated {
        buf.truncate(MAX_PREVIEW_BYTES);
    }
    // Check for NUL bytes in first 4 KB to detect binary files
    if buf.iter().take(4096).any(|&b| b == 0) {
        return FilePreviewState {
            path: path.to_owned(),
            name,
            line,
            kind: PreviewKind::Unsupported,
            text: None,
            error: None,
            byte_size,
            truncated: false,
            show_source: false,
        };
    }

    let text = String::from_utf8_lossy(&buf).into_owned();
    let kind = match ext.as_str() {
        "md" | "markdown" | "mdx" => PreviewKind::Markdown,
        "csv" => PreviewKind::Csv { delimiter: ',' },
        "tsv" => PreviewKind::Csv { delimiter: '\t' },
        _ => PreviewKind::Code { lang: ext },
    };

    FilePreviewState {
        path: path.to_owned(),
        name,
        line,
        kind,
        text: Some(text),
        error: None,
        byte_size,
        truncated,
        show_source: false,
    }
}

fn format_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

// ---------------------------------------------------------------------------
// Compact Quick-Action Buttons for Output Files (Artifact / FileChange / Tool)
// ---------------------------------------------------------------------------

pub fn file_quick_actions(
    s: &Desktop,
    t: &DetailTokens,
    raw_path: &str,
    line: Option<usize>,
    id_prefix: &str,
    zh: bool,
) -> El {
    let resolved = resolve_path_against_project(s, raw_path);
    let tag_path = format!("fpath:{id_prefix}");
    let tag_link = format!("flink:{id_prefix}");
    let copied_path = s.timeline_ui.is_copied(&tag_path);
    let copied_link = s.timeline_ui.is_copied(&tag_link);

    let mini_btn = |key: String,
                    glyph: &'static Icon,
                    tip: &str,
                    color: Color,
                    act: Box<dyn Fn(&mut Desktop, &mut Tx)>| {
        row()
            .key(key)
            .role("button")
            .focusable(true)
            .size(22.0, 22.0)
            .center()
            .radius(5.0)
            .hover(t.hover)
            .help(tip.to_owned())
            .child(icon(glyph, 12.5).color(color))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| act(s, tx))
    };

    let p_prev = resolved.clone();
    let p_copy = resolved.clone();
    let p_link = resolved.clone();
    let p_rev = resolved;

    row()
        .gap(2.0)
        .center_y()
        .child(mini_btn(
            format!("qa-prev-{id_prefix}"),
            &g::EYE,
            if zh { "预览文件" } else { "Preview file" },
            t.ink_3,
            Box::new(move |s, tx| open_file_preview_or_media(s, &p_prev, line, tx)),
        ))
        .child(mini_btn(
            format!("qa-path-{id_prefix}"),
            if copied_path { &g::CHECK } else { &g::COPY },
            if copied_path {
                if zh { "已复制路径" } else { "Path copied" }
            } else if zh {
                "复制文件路径"
            } else {
                "Copy file path"
            },
            if copied_path { t.added } else { t.ink_3 },
            Box::new(move |s, tx| {
                tx.copy(p_copy.clone());
                s.timeline_ui.mark_copied(tag_path.clone(), s.clock);
                s.flash_toast(
                    if !s.settings.english() {
                        "已复制文件路径"
                    } else {
                        "File path copied"
                    },
                    "ok",
                    tx,
                );
                tx.wake_at(s.clock + 1.65);
            }),
        ))
        .child(mini_btn(
            format!("qa-link-{id_prefix}"),
            if copied_link { &g::CHECK } else { &g::LINK2 },
            if copied_link {
                if zh { "已复制文件链接" } else { "File link copied" }
            } else if zh {
                "复制文件链接 (file://)"
            } else {
                "Copy file link (file://)"
            },
            if copied_link { t.added } else { t.ink_3 },
            Box::new(move |s, tx| {
                tx.copy(path_to_file_url(&p_link));
                s.timeline_ui.mark_copied(tag_link.clone(), s.clock);
                s.flash_toast(
                    if !s.settings.english() {
                        "已复制文件链接"
                    } else {
                        "File link copied"
                    },
                    "ok",
                    tx,
                );
                tx.wake_at(s.clock + 1.65);
            }),
        ))
        .child(mini_btn(
            format!("qa-dir-{id_prefix}"),
            &g::FOLDER_OPEN,
            if zh {
                "在文件夹中显示"
            } else {
                "Reveal in Explorer"
            },
            t.ink_3,
            Box::new(move |_s, _tx| reveal_in_folder(&p_rev)),
        ))
}

// ---------------------------------------------------------------------------
// Context Menu Overlay (Web Links & Local Files)
// ---------------------------------------------------------------------------

pub fn context_menu_overlay(
    s: &Desktop,
    t: &DetailTokens,
    (win_w, win_h): (f32, f32),
    zh: bool,
) -> Option<El> {
    let menu = s.timeline_ui.context_menu.as_ref()?;
    let menu_w = 248.0_f32;
    let editor_count = detected_editors().len() as f32;
    let est_h = match &menu.target {
        ContextTarget::WebUrl { .. } => 232.0,
        ContextTarget::LocalFile { path, .. } => {
            let base = if is_browser_previewable_path(path) {
                368.0
            } else {
                334.0
            };
            base + editor_count * 35.0
        }
    };
    let left = menu.x.clamp(8.0, (win_w - menu_w - 8.0).max(8.0));
    let top = menu.y.clamp(8.0, (win_h - est_h - 8.0).max(8.0));

    let item_btn = |key: &str,
                    glyph: &'static Icon,
                    title: &str,
                    act: Box<dyn Fn(&mut Desktop, &mut Tx)>| {
        row()
            .key(format!("ctx-item-{key}"))
            .role("button")
            .focusable(true)
            .w_full()
            .h(34.0)
            .px(12.0)
            .gap(11.0)
            .center_y()
            .radius(8.0)
            .hover(t.hover)
            .hover_motion(HOVER_EASE, HOVER_EASE)
            .child(icon(glyph, 15.0).color(t.ink_2))
            .child(
                text(title.to_owned())
                    .font(TextStyle::new(13.0, 450.0).lh(18.0))
                    .color(t.ink)
                    .min_w(0.0)
                    .shrink()
                    .truncate(),
            )
            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.close_context_menu();
                act(s, tx);
            })
    };

    let section_hdr = match &menu.target {
        ContextTarget::WebUrl { .. } => row()
            .w_full()
            .pl(38.0)
            .pr(12.0)
            .pt(6.0)
            .pb(4.0)
            .child(
                text(if zh { "在以下位置打开" } else { "Open in" })
                    .font(LABEL_12)
                    .color(t.ink_3),
            ),
        ContextTarget::LocalFile { path, line } => {
            let resolved = resolve_path_against_project(s, path);
            let name = path_basename(&resolved).to_owned();
            let rel = relative_path_with_line(s, &resolved, *line);
            col()
                .w_full()
                .px(12.0)
                .pt(7.0)
                .pb(6.0)
                .gap(2.0)
                .child(
                    text(name)
                        .font(TextStyle::new(12.5, 600.0).lh(17.0))
                        .color(t.ink)
                        .truncate(),
                )
                .child(text(rel).font(MONO_105).color(t.ink_3).truncate())
        }
    };

    let mut card = col()
        .key("timeline-context-menu")
        .absolute(left, top)
        .w(menu_w)
        .padding(6.0)
        .gap(1.0)
        .radius(13.0)
        .border(1.0, t.border)
        .fill(t.panel_bg)
        .box_shadow(t.float_shadow())
        .on_press(|_: &mut Desktop, _: &mut Tx| {})
        .child(section_hdr);

    match &menu.target {
        ContextTarget::WebUrl { url } => {
            let u_tab = url.clone();
            let u_win = url.clone();
            let u_ext = url.clone();
            let u_copy = url.clone();
            let u_save = url.clone();

            card = card
                .child(item_btn(
                    "new-tab",
                    &g::NEW_TAB,
                    if zh { "新标签页" } else { "New tab" },
                    Box::new(move |s, tx| crate::ui::browser::open_url_in_new_tab(s, tx, &u_tab)),
                ))
                .child(item_btn(
                    "new-win",
                    &g::APP_WINDOW_PLUS,
                    if zh { "新窗口" } else { "New window" },
                    Box::new(move |s, tx| {
                        crate::ui::browser::open_url_in_new_window(s, tx, &u_win)
                    }),
                ))
                .child(item_btn(
                    "default-browser",
                    &g::EXTERNAL_LINK,
                    if zh { "默认浏览器" } else { "Default browser" },
                    Box::new(move |s, _tx| {
                        s.command(Action::Navigate, "external", json!({ "url": u_ext }));
                    }),
                ))
                .child(el().w_full().h(1.0).my(4.0).fill(t.border))
                .child(item_btn(
                    "copy-link",
                    &g::LINK2,
                    if zh { "复制链接" } else { "Copy link" },
                    Box::new(move |s, tx| {
                        tx.copy(u_copy.clone());
                        s.flash_toast(
                            if !s.settings.english() {
                                "已复制链接"
                            } else {
                                "Link copied"
                            },
                            "ok",
                            tx,
                        );
                    }),
                ))
                .child(item_btn(
                    "save-link",
                    &g::DOWNLOAD,
                    if zh { "链接另存为..." } else { "Save link as..." },
                    Box::new(move |s, tx| save_url_as(s, tx, u_save.clone())),
                ));
        }
        ContextTarget::LocalFile { path, line } => {
            let resolved = resolve_path_against_project(s, path);
            let rel_copy = relative_path_with_line(s, &resolved, *line);
            let p_prev = resolved.clone();
            let p_tab = resolved.clone();
            let p_sys = resolved.clone();
            let p_dir = resolved.clone();
            let p_copy = resolved.clone();
            let p_url = resolved.clone();
            let p_save = resolved.clone();
            let ln = *line;

            card = card
                .child(el().w_full().h(1.0).mb(4.0).fill(t.border))
                .child(item_btn(
                    "file-preview",
                    &g::EYE,
                    if is_image_path(&resolved) {
                        if zh { "灯箱预览" } else { "Preview image" }
                    } else if zh {
                        "右侧预览"
                    } else {
                        "Preview here"
                    },
                    Box::new(move |s, tx| open_file_preview_or_media(s, &p_prev, ln, tx)),
                ));
            for (ed, bin) in detected_editors() {
                let p_ed = resolved.clone();
                let bin_str = bin.clone();
                let ed_name = ed.name;
                let ed_label = if zh {
                    format!("在 {ed_name} 中打开")
                } else {
                    format!("Open in {ed_name}")
                };
                card = card.child(item_btn(
                    &format!("file-ed-{}", ed.cmd),
                    &g::CODE2,
                    &ed_label,
                    Box::new(move |s, tx| {
                        open_in_editor(&bin_str, &p_ed, ln);
                        s.flash_toast(
                            if !s.settings.english() {
                                format!("已在 {ed_name} 中打开")
                            } else {
                                format!("Opened in {ed_name}")
                            },
                            "info",
                            tx,
                        );
                    }),
                ));
            }
            if is_browser_previewable_path(&resolved) {
                card = card.child(item_btn(
                    "file-browser",
                    &g::NEW_TAB,
                    if zh {
                        "内置浏览器标签页"
                    } else {
                        "Built-in browser tab"
                    },
                    Box::new(move |s, tx| {
                        let url = path_to_file_url(&p_tab);
                        crate::ui::browser::open_url_in_new_tab(s, tx, &url);
                    }),
                ));
            }
            card = card
                .child(item_btn(
                    "file-sys",
                    &g::EXTERNAL_LINK,
                    if zh {
                        "系统默认应用"
                    } else {
                        "System default app"
                    },
                    Box::new(move |s, tx| {
                        let p = Path::new(&p_sys);
                        if p.exists() {
                            let _ = tx.open_path(p);
                        } else {
                            s.flash_toast(format!("文件不存在：{p_sys}"), "warn", tx);
                        }
                    }),
                ))
                .child(item_btn(
                    "file-reveal",
                    &g::FOLDER_OPEN,
                    if zh {
                        "在文件夹中显示"
                    } else {
                        "Reveal in Explorer"
                    },
                    Box::new(move |_s, _tx| reveal_in_folder(&p_dir)),
                ))
                .child(el().w_full().h(1.0).my(4.0).fill(t.border))
                .child(item_btn(
                    "file-copy-path",
                    &g::COPY,
                    if zh { "复制完整路径" } else { "Copy full path" },
                    Box::new(move |s, tx| {
                        tx.copy(p_copy.clone());
                        s.flash_toast(
                            if !s.settings.english() {
                                "已复制完整路径"
                            } else {
                                "Full path copied"
                            },
                            "ok",
                            tx,
                        );
                    }),
                ))
                .child(item_btn(
                    "file-copy-rel",
                    &g::FILE_CODE2,
                    if zh { "复制相对路径" } else { "Copy relative path" },
                    Box::new(move |s, tx| {
                        tx.copy(rel_copy.clone());
                        s.flash_toast(
                            if !s.settings.english() {
                                format!("已复制：{rel_copy}")
                            } else {
                                format!("Copied: {rel_copy}")
                            },
                            "ok",
                            tx,
                        );
                    }),
                ))
                .child(item_btn(
                    "file-copy-url",
                    &g::LINK2,
                    if zh {
                        "复制文件链接 (file://)"
                    } else {
                        "Copy file link (file://)"
                    },
                    Box::new(move |s, tx| {
                        tx.copy(path_to_file_url(&p_url));
                        s.flash_toast(
                            if !s.settings.english() {
                                "已复制文件链接"
                            } else {
                                "File link copied"
                            },
                            "ok",
                            tx,
                        );
                    }),
                ))
                .child(item_btn(
                    "file-save-as",
                    &g::DOWNLOAD,
                    if zh { "另存为..." } else { "Save copy as..." },
                    Box::new(move |s, tx| save_local_file_as(s, tx, p_save.clone())),
                ));
        }
    }

    Some(
        el().key("timeline-context-menu-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .on_press(|s: &mut Desktop, tx: &mut Tx| {
                s.timeline_ui.close_context_menu();
                tx.animated();
            })
            .on_secondary_press(|s: &mut Desktop, _, tx: &mut Tx| {
                s.timeline_ui.close_context_menu();
                tx.animated();
            })
            .child(card),
    )
}

// ---------------------------------------------------------------------------
// Native Right-Side File Preview Drawer (FilePreviewDrawer.tsx)
// ---------------------------------------------------------------------------

/// Unified right-dock panel view for `"panel/preview"`.
pub fn dock_panel_view(s: &Desktop, p: &Pal, width: f32) -> El {
    let zh = !s.settings.english();
    let t = DetailTokens::from_pal(p);
    let Some(fp) = s.timeline_ui.file_preview.as_ref() else {
        return col()
            .grow(1.0)
            .w_full()
            .center()
            .gap(8.0)
            .child(icon(&g::FILE_CODE2, 24.0).color(t.ink_3))
            .child(
                text(if zh {
                    "点击会话中的任意文件路径或输出链接即可在此预览"
                } else {
                    "Click any file link in the conversation to preview it here"
                })
                .font(LABEL_12)
                .color(t.ink_3),
            );
    };
    render_preview_pane(s, p, &t, fp, width, zh)
}

fn render_preview_pane(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    fp: &FilePreviewState,
    pane_w: f32,
    zh: bool,
) -> El {
    let path_copy = fp.path.clone();
    let path_link = fp.path.clone();
    let path_reveal = fp.path.clone();
    let path_open = fp.path.clone();
    let path_save = fp.path.clone();
    let text_copy = fp.text.clone();
    let is_md = fp.kind == PreviewKind::Markdown;
    let is_code_view = fp.error.is_none()
        && fp.text.is_some()
        && ((!is_md && !matches!(fp.kind, PreviewKind::Csv { .. })) || (is_md && fp.show_source));

    let copied_path = s.timeline_ui.is_copied("fp-path");
    let copied_link = s.timeline_ui.is_copied("fp-link");
    let copied_body = s.timeline_ui.is_copied("fp-body");

    let icon_btn = |key: &str,
                    glyph: &'static Icon,
                    tip: &str,
                    ink: Color,
                    act: Box<dyn Fn(&mut Desktop, &mut Tx)>| {
        row()
            .key(format!("fp-btn-{key}"))
            .role("button")
            .focusable(true)
            .size(28.0, 28.0)
            .center()
            .radius(7.0)
            .hover(t.hover)
            .help(tip.to_owned())
            .child(icon(glyph, 14.0).color(ink))
            .on_press(move |s: &mut Desktop, tx: &mut Tx| act(s, tx))
    };

    let mut title_row = row().w_full().gap(6.0).center_y().child(
        text(fp.name.clone())
            .font(TextStyle::new(13.5, 600.0).lh(19.0))
            .color(t.ink)
            .min_w(0.0)
            .shrink()
            .truncate(),
    );
    if let Some(ln) = fp.line {
        title_row = title_row.child(
            text(format!(":{ln}"))
                .font(MONO_11)
                .color(t.accent_blue),
        );
    }

    let mut actions = row().gap(2.0).center_y();
    if is_md {
        let lbl = if fp.show_source {
            if zh { "渲染" } else { "Preview" }
        } else if zh {
            "源码"
        } else {
            "Source"
        };
        actions = actions.child(
            row()
                .key("fp-md-toggle")
                .role("button")
                .focusable(true)
                .h(26.0)
                .px(8.0)
                .center()
                .radius(6.0)
                .border(1.0, t.border)
                .hover(t.hover)
                .child(text(lbl).font(LABEL_11).color(t.ink_2))
                .on_press(|s: &mut Desktop, tx: &mut Tx| {
                    s.timeline_ui.toggle_preview_source();
                    tx.animated();
                }),
        );
    }
    if is_code_view {
        let wrapped = s.timeline_ui.preview_code_doc.wrap();
        actions = actions.child(icon_btn(
            "wrap",
            &g::LAYERS,
            if zh { "切换自动换行" } else { "Toggle word wrap" },
            if wrapped { t.accent_blue } else { t.ink_2 },
            Box::new(|s, _tx| {
                let next = !s.timeline_ui.preview_code_doc.wrap();
                s.timeline_ui.preview_code_doc.set_wrap(next);
            }),
        ));
    }
    actions = actions
        .child(icon_btn(
            "copy-path",
            if copied_path { &g::CHECK } else { &g::COPY },
            if copied_path {
                if zh { "已复制路径" } else { "Path copied" }
            } else if zh {
                "复制路径"
            } else {
                "Copy path"
            },
            if copied_path { t.added } else { t.ink_2 },
            Box::new(move |s, tx| {
                tx.copy(path_copy.clone());
                s.timeline_ui.mark_copied("fp-path".into(), s.clock);
                s.flash_toast(
                    if !s.settings.english() {
                        "已复制完整路径"
                    } else {
                        "Full path copied"
                    },
                    "ok",
                    tx,
                );
                tx.wake_at(s.clock + 1.65);
            }),
        ))
        .child(icon_btn(
            "copy-link",
            if copied_link { &g::CHECK } else { &g::LINK2 },
            if copied_link {
                if zh { "已复制链接" } else { "Link copied" }
            } else if zh {
                "复制文件链接 (file://)"
            } else {
                "Copy file link (file://)"
            },
            if copied_link { t.added } else { t.ink_2 },
            Box::new(move |s, tx| {
                tx.copy(path_to_file_url(&path_link));
                s.timeline_ui.mark_copied("fp-link".into(), s.clock);
                s.flash_toast(
                    if !s.settings.english() {
                        "已复制文件链接"
                    } else {
                        "File link copied"
                    },
                    "ok",
                    tx,
                );
                tx.wake_at(s.clock + 1.65);
            }),
        ));
    if let Some((ed, bin)) = detected_editors().first() {
        let p_ed = fp.path.clone();
        let ln_ed = fp.line;
        let bin_str = bin.clone();
        let ed_name = ed.name;
        actions = actions.child(icon_btn(
            "open-ide",
            &g::CODE2,
            &if zh {
                format!("在 {ed_name} 中打开")
            } else {
                format!("Open in {ed_name}")
            },
            t.ink_2,
            Box::new(move |s, tx| {
                open_in_editor(&bin_str, &p_ed, ln_ed);
                s.flash_toast(
                    if !s.settings.english() {
                        format!("已在 {ed_name} 中打开")
                    } else {
                        format!("Opened in {ed_name}")
                    },
                    "info",
                    tx,
                );
            }),
        ));
    }
    if let Some(body_txt) = text_copy {
        actions = actions.child(icon_btn(
            "copy-body",
            if copied_body { &g::CHECK } else { &g::CODE2 },
            if copied_body {
                if zh { "已复制内容" } else { "Content copied" }
            } else if zh {
                "复制文件内容"
            } else {
                "Copy content"
            },
            if copied_body { t.added } else { t.ink_2 },
            Box::new(move |s, tx| {
                tx.copy(body_txt.clone());
                s.timeline_ui.mark_copied("fp-body".into(), s.clock);
                tx.wake_at(s.clock + 1.65);
            }),
        ));
    }
    actions = actions
        .child(icon_btn(
            "reveal",
            &g::FOLDER_OPEN,
            if zh {
                "在文件夹中显示"
            } else {
                "Reveal in Explorer"
            },
            t.ink_2,
            Box::new(move |_s, _tx| reveal_in_folder(&path_reveal)),
        ))
        .child(icon_btn(
            "open-ext",
            &g::EXTERNAL_LINK,
            if zh {
                "用系统默认应用打开"
            } else {
                "Open in default app"
            },
            t.ink_2,
            Box::new(move |_s, tx| {
                let _ = tx.open_path(Path::new(&path_open));
            }),
        ));

    let header = col()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(4.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(col().grow(1.0).shrink().min_w(0.0).child(title_row))
                .child(actions),
        )
        .child({
            let path_click = fp.path.clone();
            row()
                .key("fp-header-path")
                .role("button")
                .focusable(true)
                .w_full()
                .py(2.0)
                .px(4.0)
                .radius(5.0)
                .hover(t.hover)
                .help(if zh {
                    "点击复制完整文件路径".to_owned()
                } else {
                    "Click to copy full file path".to_owned()
                })
                .child(
                    text(if copied_path {
                        if zh {
                            format!("已复制：{}", fp.path)
                        } else {
                            format!("Copied: {}", fp.path)
                        }
                    } else {
                        fp.path.clone()
                    })
                    .font(MONO_11)
                    .color(if copied_path { t.added } else { t.ink_3 })
                    .min_w(0.0)
                    .shrink()
                    .truncate(),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    tx.copy(path_click.clone());
                    s.timeline_ui.mark_copied("fp-path".into(), s.clock);
                    s.flash_toast(
                        if !s.settings.english() {
                            "已复制完整路径"
                        } else {
                            "Full path copied"
                        },
                        "ok",
                        tx,
                    );
                    tx.wake_at(s.clock + 1.65);
                })
        });

    let body: El = if is_code_view {
        let mut area = col().w_full().grow(1.0).shrink().min_h(0.0).clip_soft(0.0);
        if fp.truncated {
            area = area.child(
                row().w_full().px(14.0).py(6.0).child(
                    text(if zh {
                        "文件较大，已仅加载前 512 KB 内容，可点击右上角用系统应用打开完整文件。"
                    } else {
                        "Large file truncated to 512 KB; open externally for full file."
                    })
                    .font(LABEL_11)
                    .color(t.accent_amber)
                    .wrap(),
                ),
            );
        }
        area.child(
            opencode_code_view::CodeViewer::<Desktop>::new(
                "nautilo-file-preview-code",
                |s| &s.timeline_ui.preview_code_doc,
                |s| &mut s.timeline_ui.preview_code_doc,
            )
            .build(s, p),
        )
    } else {
        let body_content: El = if let Some(err) = fp.error.as_deref() {
            col()
                .w_full()
                .padding(20.0)
                .gap(12.0)
                .child(text(err.to_owned()).font(STEP_FONT).color(t.ink_2).wrap())
        } else {
            match (&fp.kind, fp.text.as_deref()) {
                (PreviewKind::Markdown, Some(src)) => col()
                    .w_full()
                    .px(16.0)
                    .py(14.0)
                    .child(render_markdown(
                        s,
                        p,
                        t,
                        &format!("fp-md-{}", fp.path),
                        src,
                        MarkdownVariant::FinalProse,
                        false,
                        (pane_w - 36.0).max(220.0),
                    )),
                (PreviewKind::Csv { delimiter }, Some(src)) => {
                    render_csv_preview(t, src, *delimiter, zh)
                }
                _ => {
                    let p_open2 = fp.path.clone();
                    let p_copy2 = fp.path.clone();
                    let p_rev2 = fp.path.clone();
                    let p_save2 = path_save;
                    col()
                        .w_full()
                        .padding(24.0)
                        .gap(12.0)
                        .center()
                        .child(icon(&g::FILE_TEXT, 28.0).color(t.ink_3))
                        .child(
                            text(fp.name.clone())
                                .font(TextStyle::new(14.0, 600.0).lh(20.0))
                                .color(t.ink)
                                .wrap(),
                        )
                        .child(
                            text(if zh {
                                format!(
                                    "二进制或压缩包文件（{}），可直接复制路径、在文件夹中显示或用系统应用打开",
                                    format_bytes(fp.byte_size)
                                )
                            } else {
                                format!(
                                    "Binary or archive file ({}). Copy path, reveal in Explorer, or open externally.",
                                    format_bytes(fp.byte_size)
                                )
                            })
                            .font(LABEL_12)
                            .color(t.ink_3)
                            .wrap(),
                        )
                        .child(
                            row()
                                .gap(8.0)
                                .mt(4.0)
                                .flex_wrap()
                                .center()
                                .child(
                                    row()
                                        .role("button")
                                        .focusable(true)
                                        .h(30.0)
                                        .px(12.0)
                                        .gap(6.0)
                                        .center_y()
                                        .radius(8.0)
                                        .border(1.0, t.border)
                                        .hover(t.hover)
                                        .child(
                                            icon(
                                                if copied_path { &g::CHECK } else { &g::COPY },
                                                13.0,
                                            )
                                            .color(if copied_path { t.added } else { t.ink_2 }),
                                        )
                                        .child(
                                            text(if copied_path {
                                                if zh { "已复制路径" } else { "Copied" }
                                            } else if zh {
                                                "复制路径"
                                            } else {
                                                "Copy path"
                                            })
                                            .font(LABEL_12)
                                            .color(if copied_path { t.added } else { t.ink }),
                                        )
                                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                            tx.copy(p_copy2.clone());
                                            s.timeline_ui.mark_copied("fp-path".into(), s.clock);
                                            s.flash_toast(
                                                if !s.settings.english() {
                                                    "已复制完整路径"
                                                } else {
                                                    "Full path copied"
                                                },
                                                "ok",
                                                tx,
                                            );
                                            tx.wake_at(s.clock + 1.65);
                                        }),
                                )
                                .child(
                                    row()
                                        .role("button")
                                        .focusable(true)
                                        .h(30.0)
                                        .px(12.0)
                                        .gap(6.0)
                                        .center_y()
                                        .radius(8.0)
                                        .fill(t.accent_blue)
                                        .child(icon(&g::EXTERNAL_LINK, 13.0).color(Color::WHITE))
                                        .child(
                                            text(if zh { "系统打开" } else { "Open" })
                                                .font(LABEL_12)
                                                .color(Color::WHITE),
                                        )
                                        .on_press(move |_s: &mut Desktop, tx: &mut Tx| {
                                            let _ = tx.open_path(Path::new(&p_open2));
                                        }),
                                )
                                .child(
                                    row()
                                        .role("button")
                                        .focusable(true)
                                        .h(30.0)
                                        .px(12.0)
                                        .gap(6.0)
                                        .center_y()
                                        .radius(8.0)
                                        .border(1.0, t.border)
                                        .hover(t.hover)
                                        .child(icon(&g::FOLDER_OPEN, 13.0).color(t.ink_2))
                                        .child(
                                            text(if zh { "打开所在文件夹" } else { "Reveal" })
                                                .font(LABEL_12)
                                                .color(t.ink),
                                        )
                                        .on_press(move |_s: &mut Desktop, _tx: &mut Tx| {
                                            reveal_in_folder(&p_rev2);
                                        }),
                                )
                                .child(
                                    row()
                                        .role("button")
                                        .focusable(true)
                                        .h(30.0)
                                        .px(12.0)
                                        .gap(6.0)
                                        .center_y()
                                        .radius(8.0)
                                        .border(1.0, t.border)
                                        .hover(t.hover)
                                        .child(icon(&g::DOWNLOAD, 13.0).color(t.ink_2))
                                        .child(
                                            text(if zh { "另存为" } else { "Save as" })
                                                .font(LABEL_12)
                                                .color(t.ink),
                                        )
                                        .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                            save_local_file_as(s, tx, p_save2.clone());
                                        }),
                                ),
                        )
                }
            }
        };
        scroller("nautilo-file-preview-scroll").build::<Desktop>(
            p,
            col().grow(1.0).w_full().min_h(0.0).shrink(),
            body_content,
        )
    };

    col()
        .key("nautilo-file-preview-dock-pane")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .h_full()
        .child(header)
        .child(el().w_full().h(1.0).fill(t.border))
        .child(body)
}

#[allow(dead_code)]
fn _unused_drawer_placeholder(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    drawer_w: f32,
    zh: bool,
) -> Option<El> {
    let fp = s.timeline_ui.file_preview.as_ref()?;
    Some(render_preview_pane(s, p, t, fp, drawer_w, zh))
}

fn render_code_lines_preview(
    t: &DetailTokens,
    src: &str,
    highlight_line: Option<usize>,
    truncated: bool,
    zh: bool,
) -> El {
    let mut stack = col().w_full().py(8.0).min_w(0.0);
    let mut count = 0usize;
    for (idx, line) in src.lines().enumerate() {
        if idx >= MAX_PREVIEW_LINES {
            count = src.lines().count();
            break;
        }
        let ln = idx + 1;
        let is_hl = highlight_line == Some(ln);
        stack = stack.child(
            row()
                .key(format!("fp-line-{ln}"))
                .w_full()
                .min_w(0.0)
                .py(1.0)
                .fill(if is_hl {
                    t.accent_blue.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    row()
                        .w(48.0)
                        .pr(10.0)
                        .pl(8.0)
                        .child(el().grow(1.0))
                        .child(
                            text(format!("{ln}"))
                                .font(MONO_11)
                                .color(if is_hl { t.accent_blue } else { t.ink_3 })
                                .opacity(if is_hl { 1.0 } else { 0.55 }),
                        ),
                )
                .child(
                    text(line.to_owned())
                        .font(MONO_12)
                        .color(t.ink)
                        .wrap()
                        .selectable(true)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .pr(14.0),
                ),
        );
    }
    if truncated || count > MAX_PREVIEW_LINES {
        stack = stack.child(
            row().w_full().px(14.0).py(10.0).child(
                text(if zh {
                    "文件较大，已仅展示前部内容，可点击右上角用系统应用打开完整文件。"
                } else {
                    "File is large; showing leading section only. Open externally for full file."
                })
                .font(LABEL_12)
                .color(t.ink_3)
                .wrap(),
            ),
        );
    }
    stack
}

fn render_csv_preview(t: &DetailTokens, src: &str, delimiter: char, zh: bool) -> El {
    let max_rows = 200;
    let lines: Vec<&str> = src.lines().take(max_rows + 1).collect();
    let mut table = col().w_full().padding(12.0).gap(0.0).min_w(0.0);
    let mut card = col()
        .w_full()
        .radius(8.0)
        .clip_soft(0.0)
        .border(1.0, t.border);

    for (ri, raw) in lines.iter().take(max_rows).enumerate() {
        let cells = split_csv_row(raw, delimiter);
        let is_header = ri == 0;
        let mut r = row()
            .w_full()
            .fill(if is_header {
                t.hover
            } else if ri % 2 == 0 {
                t.card_bg
            } else {
                Color::TRANSPARENT
            });
        for cell in cells {
            r = r.child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(64.0)
                    .px(10.0)
                    .py(6.0)
                    .child(
                        text(cell)
                            .font(if is_header {
                                TextStyle::new(12.0, 600.0).lh(17.0)
                            } else {
                                LABEL_12
                            })
                            .color(if is_header { t.ink } else { t.ink_2 })
                            .wrap()
                            .selectable(true),
                    ),
            );
        }
        if ri > 0 {
            card = card.child(el().w_full().h(1.0).fill(t.border));
        }
        card = card.child(r);
    }
    table = table.child(card);
    if lines.len() > max_rows {
        table = table.child(
            text(if zh {
                format!("表格行数较多，已显示前 {max_rows} 行")
            } else {
                format!("Showing first {max_rows} rows")
            })
            .font(LABEL_11)
            .color(t.ink_3)
            .mt(8.0),
        );
    }
    table
}

fn split_csv_row(line: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == delim && !in_quotes {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}
