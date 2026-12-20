//! TerminalWorkspace, backed by the same core PTY and history as the harness.
use super::*;
use std::collections::HashMap;
use workspace::{bar, button, empty, line, scroll};
const FONT: TextStyle = TextStyle::new(13., 400.).mono().lh(18.);
struct Screen {
    parser: vt100::Parser,
    cursor: u64,
    exit: bool,
    offset: usize,
}
impl Screen {
    fn new(rows: u16, cols: u16) -> Self {
        Self {
            parser: vt100::Parser::new(rows, cols, 8000),
            cursor: 0,
            exit: false,
            offset: 0,
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    active: String,
    renaming: Option<(String, TextEdit)>,
    names: HashMap<String, String>,
    screens: HashMap<String, Screen>,
    input: Option<TextEdit>,
    next: f64,
    size: (u16, u16),
    initialized: bool,
    logs: bool,
    confirm: bool,
    writes: HashMap<String, String>,
}
fn request(s: &mut Desktop, method: &'static str, input: Value) {
    let id = str_at(&input, "terminalId").to_owned();
    s.command(Action::Terminal(s.panel.serial, method, id), method, input)
}
fn busy(s: &Desktop, kind: &str, id: &str) -> bool {
    s.requests
        .values()
        .any(|t| matches!(&t.action,Action::Terminal(n,m,v) if (*n==s.panel.serial||kind=="terminal.write")&&*m==kind&&v==id))
}
fn open(s: &mut Desktop, native: bool, tab: &str) {
    let method = if native {
        "terminal.native"
    } else {
        "terminal.open"
    };
    if busy(s, method, "") {
        return;
    }
    s.panel.error.clear();
    let (r, c) = s.panel.terminal.size;
    request(
        s,
        method,
        json!({"tabId":tab,"cols":if c>0{c}else{80},"rows":if r>0{r}else{24}}),
    )
}
fn activate(s: &mut Desktop, id: &str, tx: &mut Tx) {
    let t = &mut s.panel.terminal;
    t.active = id.to_owned();
    t.logs = false;
    t.next = 0.;
    t.confirm = false;
    t.renaming = None;
    let (r, c) = t.size;
    t.screens
        .entry(id.to_owned())
        .or_insert_with(|| Screen::new(if r > 0 { r } else { 24 }, if c > 0 { c } else { 80 }));
    tx.focus_when_shown("pty-input", false);
}
pub(crate) fn listed(s: &mut Desktop, tx: &mut Tx) {
    if s.panel.page != "panel/terminal" {
        return;
    }
    let tabs = items(&s.panel.data["items"]);
    let t = &mut s.panel.terminal;
    let first = !t.initialized;
    t.initialized = true;
    t.screens
        .retain(|id, _| tabs.iter().any(|v| v["id"] == *id));
    if tabs.iter().any(|v| v["id"] == t.active) {
        if !t.logs && s.dock.open && !s.dock.launcher {
            tx.focus_when_shown("pty-input", false)
        }
        return;
    }
    if let Some(v) = tabs.iter().find(|v| v["kind"] == "shell").or(tabs.first()) {
        let id = str_at(v, "id").to_owned();
        activate(s, &id, tx)
    } else {
        t.active.clear();
        if first && s.dock.open && !s.dock.launcher && !s.headless {
            open(s, false, "default")
        }
    }
}
pub(crate) fn reply(
    s: &mut Desktop,
    method: &str,
    id: &str,
    data: &Value,
    err: &str,
    tx: &mut Tx,
) -> bool {
    if !err.is_empty() {
        s.panel.error = err.to_owned();
        if method == "terminal.read"
            && let Some(v) = s.panel.terminal.screens.get_mut(id)
        {
            v.exit = true
        }
        if method == "terminal.write" {
            s.panel.terminal.writes.remove(id);
        }
        return true;
    }
    match method {
        "terminal.native" | "terminal.open" => {
            if let Some(key) = data["id"].as_str() {
                let mut tabs = items(&s.panel.data["items"]).to_vec();
                tabs.retain(|v| {
                    v["id"] != key && (!data["tabId"].is_string() || v["tabId"] != data["tabId"])
                });
                tabs.push(data.clone());
                s.panel.data = json!({"items":tabs});
                s.panel.terminal.screens.remove(key);
                activate(s, key, tx)
            }
        }
        "terminal.close" => {
            s.panel.terminal.screens.remove(id);
            s.panel.terminal.names.remove(id);
            dock::reload(s);
            s.pending_requests();
            s.refresh()
        }
        "terminal.write" => {
            if let Some(buf) = s.panel.terminal.writes.remove(id) {
                write(s, id, &buf)
            }
        }
        "terminal.read" => {
            let Some(v) = s.panel.terminal.screens.get_mut(id) else {
                return false;
            };
            if data["reset"] == true {
                let (r, c) = v.parser.screen().size();
                *v = Screen::new(r, c)
            }
            v.cursor = data["cursor"].as_u64().unwrap_or(v.cursor);
            v.exit = data["exited"] == true;
            let bytes = STANDARD.decode(str_at(data, "data")).unwrap_or_default();
            if !bytes.is_empty() {
                v.parser.process(&bytes)
            }
            s.panel.terminal.next = s.clock + if bytes.is_empty() { 0.12 } else { 0.025 };
            let exited = v.exit;
            if exited {
                s.pending_requests();
                s.refresh()
            }
            return !bytes.is_empty() || exited || data["reset"] == true;
        }
        _ => {}
    }
    true
}
pub(crate) fn poll(s: &mut Desktop, now: f64, tx: &mut Tx) {
    if s.headless || !s.dock.open || s.dock.launcher || s.panel.page != "panel/terminal" {
        return;
    }
    let queued = s
        .panel
        .terminal
        .writes
        .keys()
        .find(|id| !busy(s, "terminal.write", id))
        .cloned();
    if let Some(id) = queued
        && let Some(buf) = s.panel.terminal.writes.remove(&id)
    {
        write(s, &id, &buf)
    }
    let t = &s.panel.terminal;
    let Some(screen) = t.screens.get(&t.active) else {
        return;
    };
    if t.logs || screen.exit || busy(s, "terminal.read", &t.active) {
        return;
    }
    if now < t.next {
        tx.wake_at(t.next);
        return;
    }
    request(
        s,
        "terminal.read",
        json!({"terminalId":t.active,"cursor":screen.cursor}),
    );
}
fn write(s: &mut Desktop, id: &str, data: &str) {
    if data.is_empty() || !s.panel.terminal.screens.get(id).is_some_and(|v| !v.exit) {
        return;
    }
    if busy(s, "terminal.write", id) {
        s.panel
            .terminal
            .writes
            .entry(id.to_owned())
            .or_default()
            .push_str(data);
    } else {
        request(s, "terminal.write", json!({"terminalId":id,"data":data}))
    }
    s.panel.terminal.next = 0.
}
fn input(s: &mut Desktop, data: &str) {
    let id = s.panel.terminal.active.clone();
    if let Some(v) = s.panel.terminal.screens.get_mut(&id) {
        v.offset = 0;
        v.parser.screen_mut().set_scrollback(0)
    }
    write(s, &id, data)
}
fn scrollback(s: &mut Desktop, up: bool) {
    let t = &mut s.panel.terminal;
    if let Some(v) = t.screens.get_mut(&t.active) {
        let by = v.parser.screen().size().0.saturating_sub(2) as usize;
        v.parser.screen_mut().set_scrollback(if up {
            v.offset + by
        } else {
            v.offset.saturating_sub(by)
        });
        v.offset = v.parser.screen().scrollback();
    }
}
fn add(s: &mut Desktop) {
    if items(&s.panel.data["items"])
        .iter()
        .filter(|v| v["kind"] == "shell")
        .count()
        < 32
    {
        open(
            s,
            false,
            &format!(
                "sh-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
        )
    }
}
fn rename(s: &mut Desktop, tx: &mut Tx) {
    let t = &mut s.panel.terminal;
    if let Some((id, edit)) = t.renaming.take() {
        let name = edit.text.trim().chars().take(80).collect::<String>();
        if !name.is_empty() {
            t.names.insert(id, name);
        }
    }
    tx.focus_when_shown("pty-input", false)
}
fn edit_name(s: &mut Desktop, tx: &mut Tx, id: String, title: String) {
    s.panel.terminal.renaming = Some((id, TextEdit::new(title)));
    tx.focus_when_shown("pty-rename", true)
}
pub(crate) fn on_key(s: &mut Desktop, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panel.page == "panel/terminal" && s.dock.open && !s.dock.launcher {
        if tx.focused() == Some("pty-rename") && ev.key == Key::Escape {
            s.panel.terminal.renaming = None;
            tx.focus_when_shown("pty-input", false);
            return true;
        }
        if ev.mods.shift
            && (ev.mods.ctrl || ev.mods.cmd)
            && match &ev.key {
                Key::Text(k) => k.eq_ignore_ascii_case("t"),
                Key::Command(c) => c.eq_ignore_ascii_case(&'t'),
                _ => false,
            }
        {
            add(s);
            return true;
        }
        if ev.key == Key::Function(2) && tx.focused().is_some_and(|f| f.starts_with("pty-tab-")) {
            let t = &s.panel.terminal;
            let id = t.active.clone();
            if let Some(index) = items(&s.panel.data["items"])
                .iter()
                .filter(|v| v["kind"] == "shell")
                .position(|v| v["id"] == id)
            {
                let title = t
                    .names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("终端 {}", index + 1));
                edit_name(s, tx, id, title);
                return true;
            }
        }
    }
    if tx.focused() != Some("pty-input")
        || s.panel.page != "panel/terminal"
        || s.panel.terminal.logs
        || !s.dock.open
        || s.dock.launcher
    {
        return false;
    }
    let data = match &ev.key {
        Key::PageUp | Key::PageDown if ev.mods.shift => {
            scrollback(s, ev.key == Key::PageUp);
            return true;
        }
        Key::Enter => "\r",
        Key::Tab if ev.mods.shift => "\x1b[Z",
        Key::Tab => "\t",
        Key::Escape => "\x1b",
        Key::Backspace => "\x7f",
        Key::Delete => "\x1b[3~",
        Key::Home => "\x1b[H",
        Key::End => "\x1b[F",
        Key::PageUp => "\x1b[5~",
        Key::PageDown => "\x1b[6~",
        Key::Up => "\x1b[A",
        Key::Down => "\x1b[B",
        Key::Right => "\x1b[C",
        Key::Left => "\x1b[D",
        key if ev.mods.ctrl || ev.mods.cmd => {
            let c = match key {
                Key::Command(c) => Some(*c),
                Key::Text(v) => v.chars().next(),
                _ => None,
            };
            if let Some(c) = c.filter(|c| c.is_ascii_alphabetic() && !c.eq_ignore_ascii_case(&'v'))
            {
                input(s, &((c as u8 & 31) as char).to_string());
                return true;
            }
            return false;
        }
        _ => return false,
    };
    input(s, data);
    true
}
fn size(s: &mut Desktop, [_, _, w, h]: [f32; 4]) {
    if w < 80. || h < 60. {
        return;
    }
    let t = &mut s.panel.terminal;
    let (r, c) = (
        ((h - 14.) / 18.).clamp(3., 500.) as u16,
        ((w - 20.) / 7.85).clamp(10., 1000.) as u16,
    );
    t.size = (r, c);
    if let Some(v) = t.screens.get_mut(&t.active)
        && v.parser.screen().size() != (r, c)
        && !v.exit
    {
        v.parser.screen_mut().set_size(r, c);
        let resize = json!({"terminalId":t.active,"rows":r,"cols":c});
        request(s, "terminal.resize", resize)
    }
}
fn ansi(v: vt100::Color, base: Color) -> Color {
    const PALETTE: [u32; 16] = [
        0x21242c, 0xe36a70, 0x7ec699, 0xe6bf78, 0x6eabed, 0xc797ed, 0x5bc1ce, 0xd8dde6, 0x737b93,
        0xff8798, 0xa0e7a6, 0xffda92, 0x9ac4ff, 0xe9a8fa, 0x8bdde6, 0xffffff,
    ];
    let rgb = |r: u8, g: u8, b: u8| Color::srgb((r as u32) << 16 | (g as u32) << 8 | b as u32);
    match v {
        vt100::Color::Default => base,
        vt100::Color::Rgb(r, g, b) => rgb(r, g, b),
        vt100::Color::Idx(n) if n < 16 => Color::srgb(PALETTE[n as usize]),
        vt100::Color::Idx(n) if n >= 232 => {
            let v = (n - 232) * 10 + 8;
            rgb(v, v, v)
        }
        vt100::Color::Idx(n) => {
            let k = n - 16;
            let val = |v| [0, 95, 135, 175, 215, 255][v as usize];
            rgb(val(k / 36), val(k / 6 % 6), val(k % 6))
        }
    }
}
fn canvas(screen: &Screen, p: &Pal) -> El {
    let grid = screen.parser.screen();
    let (r, c) = grid.size();
    let mut body = col()
        .w_full()
        .min_h(0.)
        .grow(1.)
        .shrink()
        .clip_soft(0.)
        .px(10.)
        .py(7.)
        .on_layout(size)
        .on_press(|_: &mut Desktop, tx: &mut Tx| tx.focus_when_shown("pty-input", false));
    for y in 0..r {
        let mut line = row().h(18.).w_full();
        let mut x = 0;
        while x < c {
            let Some(cell) = grid.cell(y, x) else { break };
            let mut fg = ansi(cell.fgcolor(), p.text);
            let mut bg = ansi(cell.bgcolor(), p.layer1);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg)
            }
            let start = x;
            let mut run = String::new();
            while x < c {
                let Some(next) = grid.cell(y, x) else { break };
                if next.fgcolor() != cell.fgcolor()
                    || next.bgcolor() != cell.bgcolor()
                    || next.inverse() != cell.inverse()
                {
                    break;
                }
                if !next.is_wide_continuation() {
                    run.push_str(if next.has_contents() {
                        next.contents()
                    } else {
                        " "
                    })
                }
                x += 1;
            }
            line = line.child(
                text(run)
                    .font(FONT)
                    .color(fg)
                    .fill(bg)
                    .w((x - start) as f32 * 7.85)
                    .h(18.),
            );
        }
        body = body.child(line)
    }
    if !screen.exit && !grid.hide_cursor() && screen.offset == 0 {
        let (y, x) = grid.cursor_position();
        body = body.child(
            el().absolute(10. + x as f32 * 7.85, 7. + y as f32 * 18.)
                .size(7.8, 18.)
                .fill(p.info.alpha(0.48))
                .inert(),
        )
    }
    body
}
fn logs(s: &Desktop, p: &Pal) -> El {
    let mut body = col().w_full().padding(12.).gap(6.);
    if let Some(t) = &s.timeline {
        for b in t.blocks.iter().rev().take(500).rev() {
            let v = &b["content"];
            let name = ["toolName", "title", "message", "summary", "text"]
                .into_iter()
                .find_map(|k| v[k].as_str())
                .unwrap_or_default();
            body = body.child(
                row()
                    .w_full()
                    .gap(8.)
                    .child(label(str_at(b, "kind"), META, p.faint))
                    .child(
                        text(name.to_owned())
                            .font(SMALL)
                            .color(p.text)
                            .wrap()
                            .min_w(0.)
                            .grow(1.)
                            .shrink(),
                    ),
            )
        }
    }
    scroll("run-logs", p, body)
}
pub(super) fn view(s: &Desktop, p: &Pal, _width: f32) -> El {
    let t = &s.panel.terminal;
    let tabs = items(&s.panel.data["items"]);
    let mut strip = row()
        .center_y()
        .gap(3.)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .scroll_xy()
        .h(36.);
    for (i, v) in tabs.iter().filter(|v| v["kind"] == "shell").enumerate() {
        let id = str_at(v, "id").to_owned();
        let name = t
            .names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("终端 {}", i + 1));
        let active = !t.logs && t.active == id;
        if let Some((_, value)) = t.renaming.as_ref().filter(|(target, _)| *target == id) {
            strip = strip.child(
                opencode_ui::style::field(value, SMALL)
                    .key("pty-rename")
                    .label("终端名称")
                    .single_line()
                    .color(p.text)
                    .w(112.)
                    .selection_style(p.field_selection)
                    .on_edit(|s: &mut Desktop| {
                        &mut s
                            .panel
                            .terminal
                            .renaming
                            .get_or_insert_with(|| (String::new(), TextEdit::new("")))
                            .1
                    })
                    .on_submit(rename),
            );
            continue;
        }
        let switch = id.clone();
        let edit = id.clone();
        let key = format!("pty-tab-{id}");
        strip = strip.child(
            row()
                .gap(3.)
                .radius(7.)
                .center_y()
                .fill(if active { p.hover } else { Color::TRANSPARENT })
                .child(
                    row()
                        .key(key)
                        .role("tab")
                        .focusable(true)
                        .center_y()
                        .gap(5.)
                        .h(28.)
                        .pl(7.)
                        .pr(4.)
                        .radius(7.)
                        .hover(p.hover)
                        .help("双击重命名")
                        .child(icon(&g::SQUARE_TERMINAL, 14.).color(p.muted))
                        .child(
                            label(&name, SMALL, if active { p.text } else { p.muted }).max_w(125.),
                        )
                        .children(
                            (v["exited"] == true || t.screens.get(&id).is_some_and(|it| it.exit))
                                .then(|| el().size(5., 5.).radius(3.).fill(p.faint)),
                        )
                        .on_press(move |s: &mut Desktop, tx: &mut Tx| activate(s, &switch, tx))
                        .on_double_press(move |s: &mut Desktop, tx: &mut Tx| {
                            edit_name(s, tx, edit.clone(), name.clone())
                        }),
                )
                .child(
                    dock::control(
                        p,
                        &format!("close-shell-{id}"),
                        "关闭此终端",
                        &g::X,
                        false,
                        move |s, _| request(s, "terminal.close", json!({"terminalId":id})),
                    )
                    .size(18., 18.),
                ),
        );
    }
    let harness = tabs
        .iter()
        .find(|v| v["kind"] == "harness")
        .map(|v| str_at(v, "id").to_owned());
    let native_active = harness.as_deref() == Some(&t.active) && !t.logs;
    let allow_native_terminal = agent(s).is_none_or(|a| a["providerId"] != "antigravity");
    if allow_native_terminal {
        strip = strip.child(button(p, "原生 CLI", native_active, move |s, tx| {
            if let Some(id) = &harness {
                activate(s, id, tx)
            } else {
                open(s, true, "native")
            }
        }));
    }
    strip = strip.child(button(p, "运行日志", t.logs, |s, _| {
        s.panel.terminal.logs = true
    }));
    let strip = bar().child(strip).child(dock::control(
        p,
        "add-terminal",
        "新建终端 (Ctrl+Shift+T)",
        &g::PLUS,
        false,
        |s, _| add(s),
    ));
    let mut body = col()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .w_full()
        .fill(p.layer1)
        .child(strip)
        .child(line(p));
    if t.logs {
        return body.child(logs(s, p));
    }
    let Some(screen) = t.screens.get(&t.active) else {
        return body.child(empty(
            p,
            if t.initialized {
                "暂无终端，点击 + 新建终端"
            } else {
                "正在连接终端…"
            },
        ));
    };
    let meta = tabs
        .iter()
        .find(|v| v["id"] == t.active)
        .unwrap_or(&Value::Null);
    let native = meta["kind"] == "harness";
    let tab = str_at(meta, "tabId").to_owned();
    let edit = TextEdit::new("");
    let input_field = opencode_ui::style::field(t.input.as_ref().unwrap_or(&edit), FONT)
        .key("pty-input")
        .label("终端输入")
        .single_line()
        .spellcheck(false)
        .selection_style(p.field_selection)
        .color(p.text)
        .w_full()
        .h(1.)
        .on_edit(|s: &mut Desktop| {
            s.panel
                .terminal
                .input
                .get_or_insert_with(|| TextEdit::new(""))
        })
        .on_input_change(|s: &mut Desktop, _: &mut Tx| {
            if let Some(v) = s.panel.terminal.input.take() {
                input(s, &v.text)
            }
        })
        .on_submit(|s: &mut Desktop, _: &mut Tx| input(s, "\r"));
    body = body
        .child(canvas(screen, p))
        .children((!screen.exit).then_some(input_field))
        .child(line(p));
    let mut bottom = bar()
        .child(label(str_at(meta, "cwd"), META, p.faint).shrink().min_w(0.))
        .child(space());
    if screen.exit {
        bottom = bottom.child(label("已退出", META, p.faint)).child(button(
            p,
            "重新连接",
            true,
            move |s, _| open(s, native, &tab),
        ));
    }
    if t.confirm {
        bottom = bottom
            .child(button(p, "取消", false, |s, _| {
                s.panel.terminal.confirm = false
            }))
            .child(button(p, "结束并关闭", true, |s, _| {
                s.panel.terminal.confirm = false;
                request(
                    s,
                    "terminal.close",
                    json!({"terminalId":s.panel.terminal.active}),
                )
            }))
    } else {
        bottom = bottom
            .child(dock::control(
                p,
                "scroll-pty-up",
                "上翻一页",
                &g::CHEVRON_UP,
                false,
                |s, _| scrollback(s, true),
            ))
            .child(dock::control(
                p,
                "scroll-pty-down",
                "下翻一页",
                &g::CHEVRON_DOWN,
                false,
                |s, _| scrollback(s, false),
            ))
            .child(dock::control(
                p,
                "copy-terminal",
                "复制终端内容",
                &ic::COPY,
                false,
                |s, tx| {
                    let t = &s.panel.terminal;
                    if let Some(v) = t.screens.get(&t.active) {
                        tx.copy(v.parser.screen().contents())
                    }
                },
            ))
            .child(dock::control(
                p,
                "close-pty",
                "关闭终端",
                &g::X,
                false,
                |s, _| s.panel.terminal.confirm = true,
            ))
    }
    body.child(bottom)
}
