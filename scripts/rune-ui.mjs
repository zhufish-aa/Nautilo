// Local host extensions to the pinned OpenCode sources. Keep upstream event
// handling, the text editor, folding and virtualized rows intact.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function update(path, text) {
  if (!existsSync(path) || readFileSync(path, "utf8") !== text) writeFileSync(path, text);
}

export function prepareUi(root) {
  function patch(relative, changes) {
    const file = relative.startsWith("rune/") ? join(root, relative) : join(root, "opencode/packages/desktop/crates", relative);
    const raw = readFileSync(file, "utf8");
    let data = raw.replaceAll("\r\n", "\n");
    for (const [before, after] of changes) {
      if (data.includes(after)) continue;
      const pos = data.indexOf(before);
      if (pos < 0 || pos !== data.lastIndexOf(before)) throw new Error("Check Rune adapter in " + relative + " near " + before);
      data = data.replace(before, () => after);
    }
    update(file, raw.includes("\r\n") ? data.replaceAll("\n", "\r\n") : data);
  }

  // Rune's process-local font registry always checks byte equality after this
  // lookup (including batch inserts). Use the SFNT table directory as a cheap
  // prefilter so registering a mapped CJK face doesn't fault in every glyph.
  patch("rune/crates/rune-text-fonts/src/fonts/full_faces.rs", [
    ["    hasher.write(bytes);", `    hasher.write_usize(bytes.len());
    hasher.write(&bytes[..bytes.len().min(4096)]);`],
  ]);

  patch("opencode-ui/src/style.rs", [
    ["MD: TextStyle = TextStyle::new(14.0, 440.0).lh(22.4)", "MD: TextStyle = TextStyle::new(15.0, 500.0).lh(26.25)"],
    ["BUBBLE: TextStyle = TextStyle::new(14.0, 440.0).lh(21.0)", "BUBBLE: TextStyle = TextStyle::new(14.5, 450.0).lh(23.925)"],
    ["COMPOSER_RADIUS: f32 = 10.0", "COMPOSER_RADIUS: f32 = 16.0"],
    ["BUBBLE_MAX: f32 = 570.5", "BUBBLE_MAX: f32 = 844.8"],
  ]);
  patch("session-view/src/composer/mod.rs", [
    ["pub trait ComposerHost: TimelineHost {", "pub trait ComposerHost: TimelineHost {\n    fn submit_face(&self, _p: &Pal, _stop: bool, _live: bool) -> Option<El> { None }"],
  ]);
  patch("session-view/src/composer/view.rs", [
    ["prompt_font.line_px() + 16.0 + 8.0", "(prompt_font.line_px() + 18.0).max(56.0)"],
    [".pl(16.0)\n        .pr(12.0 - SCROLLBAR)\n        .pt(16.0)\n        .pb(8.0)", ".pl(18.0)\n        .pr(18.0 - SCROLLBAR)\n        .pt(12.0)\n        .pb(6.0)"],
    ['.key("submit-slot").size(28.0, 28.0)', '.key("submit-slot").size(34.0, 34.0)'],
    ['.key("toolbar-trailing")\n            .h(28.0)', '.key("toolbar-trailing")\n            .h(34.0)'],
    ["spec.min_editor_h + 44.0", "spec.min_editor_h + 51.0"],
    [".h(44.0)\n        .px(8.0)\n        .gap(2.0)", ".h(51.0)\n        .px(12.0)\n        .pb(3.0)\n        .gap(8.0)"],
    ["let b = submit_button_face(p, stop, shell, live);", "let b = s.submit_face(p, stop, live).unwrap_or_else(|| submit_button_face(p, stop, shell, live));"],
  ]);
  patch("session-view/src/lib.rs", [
    ["pub trait TimelineHost: Sized + 'static {", "pub trait TimelineHost: Sized + 'static {\n    fn prompt_surface(&self, _p: &palette::Pal, _id: &str, bubble: El) -> El { bubble }\n    fn prompt_summary(&self, _p: &palette::Pal, _id: &str) -> Option<El> { None }"],
  ]);
  patch("session-view/src/timeline/parts.rs", [
    ["if quotes_below { 0.0 } else { 8.0 },", "if quotes_below { 0.0 } else { 12.0 },"],
    ["let face = crate::images::menu::on_message::<S>(face, session, id);", "let face = crate::images::menu::on_message::<S>(s.prompt_surface(p, id, face), session, id);"],
    ["ui::wrap_bubble_row(face, status, footer.flatten(), over, moving_fold, definite_width)", "ui::wrap_bubble_row(face, status, footer.flatten(), over, moving_fold, definite_width).children(s.prompt_summary(p, id))"],
  ]);
  // The virtual list estimates unmeasured rows separately from its view builder.
  // Use the same wrapping width as the bubbles, including the 16pt inner padding.
  patch("session-view/src/timeline/row_height.rs", [
    ["let bubble_w = (col_w * 0.82).min(crate::style::bubble_max()) - 24.0;", "let bubble_w = (col_w * 0.88).min(crate::style::bubble_max()) - 32.0;"],
    ["const USER_LINE_H: f32 = 19.0;", "const USER_LINE_H: f32 = 21.0;"],
    ["const USER_PAD_Y: f32 = 12.0;", "const USER_PAD_Y: f32 = 16.0;"],
  ]);
  patch("session-view/src/timeline/parts_ui.rs", [
    [".w_frac(0.82)", ".w_frac(0.88)"],
    [".px(12.0)\n        .pt(8.0)\n        .corners([10.0, top, end, 10.0])", ".px(16.0)\n        .pt(12.0)\n        .corners([16.0, top, end, 16.0])"],
  ]);
  // Keep OpenCode's virtual list, markdown selection, tool contents and disclosure
  // animations. Only Nautilo supplies the compact command header and process tone.
  patch("session-view/src/lib.rs", [
    ["fn timeline_detail(&self) -> detail::Detail {", `fn command_header(&self, _p: &palette::Pal, _count: usize, _open: bool, _live: bool) -> Option<El> { None }
    fn commentary(&self, _id: &str, last: bool) -> bool { !last }
    fn timeline_detail(&self) -> detail::Detail {`],
  ]);
  patch("session-view/src/turns/plan.rs", [
    ["Activity { activity: activity::Activity, script_failed: bool }", "Activity { activity: activity::Activity, script_failed: bool, commands: usize }"],
    ["return Self::Activity { activity, script_failed };", `let commands = if steps.iter().all(|st| matches!(st, Step::Tool { name: "shell" | "bash", status, .. } if **status != opencode_kit::model::ToolStatus::Error)) {
                steps.len()
            } else { 0 };
            return Self::Activity { activity, script_failed, commands };`],
    ["Self::Activity { activity, script_failed: true }", "Self::Activity { activity, script_failed: true, .. }"],
  ]);
  patch("session-view/src/turns/view.rs", [
    ["let words = match heading {\n        Heading::Activity { activity, script_failed }", `let custom = match heading {
        Heading::Activity { commands, .. } if *commands > 0 => s.command_header(p, *commands, open, live),
        _ => None,
    };
    if let Some(face) = custom {
        trigger = trigger.child(face);
    } else {
    let words = match heading {
        Heading::Activity { activity, script_failed, .. }`],
    ["trigger = chrome::finish_group_trigger(p, trigger, words, open);", "trigger = chrome::finish_group_trigger(p, trigger, words, open);\n    }"],
  ]);
  // The prompt now includes its status in the same virtual row. Account for
  // the 28pt toggle instead of leaving another 32pt before the commentary.
  patch("session-view/src/timeline/rhythm.rs", [
    ["pub(super) const PROMPT_LEAD: f32 = L - M;", "pub(super) const PROMPT_LEAD: f32 = 4.0;"],
    ["fn gap(above: Edges, below: Edges) -> f32 {", `fn gap(above: Edges, below: Edges) -> f32 {
    if above.who() == Who::User && below.who() == Who::Agent { return 14.0; }
    if above.who() == Who::Agent && below.who() == Who::Agent && !below.reports() {
        match (above.item(), below.item()) {
            (Item::Prose, Item::Line) => return 16.0,
            (Item::Line, Item::Prose) => return 22.0,
            _ => {}
        }
    }`],
  ]);
  patch("session-view/src/timeline/row_build.rs", [
    ["let keep_copy = reply.is_some() && ctx.latest_copy == reply;", "let keep_copy = s.assistive() && reply.is_some() && ctx.latest_copy == reply;"],
  ]);
  patch("opencode-ui/src/palette.rs", [
    ["pub readable: bool,", "pub readable: bool,\n    pub commentary: bool,"],
    ["dark, theme, readable, generation, on_fill: Color::WHITE,", "dark, theme, readable, commentary: false, generation, on_fill: Color::WHITE,"],
  ]);
  patch("session-view/src/timeline/row_build/turn_text.rs", [
    ["let (md_el, max_w, pl) = markdown_view_top", `let mut tone = *p;
        tone.commentary = s.commentary(message, footer);
        if tone.commentary { tone.text = p.faint; }
        let p = &tone;
        let (md_el, max_w, pl) = markdown_view_top`],
    ["[live, ui_on, claiming, footer]", "[live, ui_on, claiming, footer, s.commentary(&a.id, footer)]"],
  ]);
  patch("opencode-ui/src/style.rs", [
    [".body_font(md_font(p.dark))", ".body_font(if p.commentary { TextStyle::new(13.5, 400.0).lh(22.275) } else { TextStyle::new(15.0, 450.0).lh(26.25) })"],
    [".inline_code_font(if readable { 0.92 } else { 1.0 }, if readable { 400.0 } else { 530.0 })", ".inline_code_font(0.88, 400.0)"],
    [".inline_code_pad(if readable { 3.5 } else { 4.0 })", ".inline_code_pad(4.5)"],
  ]);
  // Use Rune's span boxes for code chips. They follow line breaks without
  // inserting spaces into the selected / copied text.
  patch("rune/crates/rune-kit-core/src/markdown/render/inline.rs", [
    ["let mut e = rich(inl.text.clone(), spans).font(style).color(color).exact_lines();", `let chips: Vec<_> = spans.iter().filter(|span| span.mono && span.bg.is_some() && span.bg_pad == 4.5)
            .map(|span| span.start as usize..span.end as usize).collect();
        let mut e = rich(inl.text.clone(), spans).font(style).color(color).exact_lines();
        for range in chips {
            e = e.span_box(range, rune::SpanBox::new().radius(4.5).pad_y(1.5, 1.5).border(color.alpha(0.09), 0.8));
        }`],
  ]);
  patch("rune/crates/rune-markdown/src/inlines/delim.rs", [
    [`    let left = !after_ws && (!after_punct || before_ws || before_punct);
    // CJK writing omits spaces after closing/separating punctuation, so allow \`*\` and \`~\`
    // runs to close directly after CJK/fullwidth punctuation (and typographic closing
    // quotes/dashes/ellipsis when followed by a CJK character) without altering ASCII rules.
    let cjk_close = before_punct
        && !before.is_ascii()
        && ch != b'_'
        && (is_cjk_close_punctuation(before)
            || (matches!(before, '\\u{2014}' | '\\u{2019}' | '\\u{201D}' | '\\u{2026}')
                && is_cjk_char(after)));
    let right = !before_ws && (!before_punct || after_ws || after_punct || cjk_close);`,
    `    let cjk_open = after_punct && ch != b'_' && is_cjk_char(before);
    let left = !after_ws && (!after_punct || before_ws || before_punct || cjk_open);
    // CJK writing omits spaces around punctuation, so allow \`*\` and \`~\` runs to open/close
    // directly adjacent to CJK characters and CJK/fullwidth punctuation without altering ASCII rules.
    let cjk_close = before_punct
        && ch != b'_'
        && ((!before.is_ascii() && is_cjk_close_punctuation(before)) || is_cjk_char(after));
    let right = !before_ws && (!before_punct || after_ws || after_punct || cjk_close);`],
  ]);
  patch("rune/crates/rune-kit-core/src/markdown/stream.rs", [
    [`fn word_start(before: Option<char>) -> bool {
    space(before) || punct(before)
}

/// Whether a run of \`ch\` between \`before\` and \`after\` can open and can close a span: the
/// CommonMark flanking rules, with openers held to a word's start.
fn flanks(ch: u8, before: Option<char>, after: char) -> (bool, bool) {
    let after = Some(after);
    let left = !space(after) && (!punct(after) || word_start(before));
    let right = !space(before) && (!punct(before) || word_start(after));
    match ch {
        b'_' => (left && (!right || punct(before)), right && (!left || punct(after))),
        _ => (left && word_start(before), right),
    }
}`,
    `fn is_cjk(c: Option<char>) -> bool {
    c.is_some_and(|c| {
        matches!(
            c,
            '\\u{3400}'..='\\u{4DBF}'
                | '\\u{4E00}'..='\\u{9FFF}'
                | '\\u{F900}'..='\\u{FAFF}'
                | '\\u{3040}'..='\\u{30FF}'
                | '\\u{AC00}'..='\\u{D7AF}'
        )
    })
}

fn word_start(before: Option<char>) -> bool {
    space(before) || punct(before) || is_cjk(before)
}

/// Whether a run of \`ch\` between \`before\` and \`after\` can open and can close a span: the
/// CommonMark flanking rules, with openers held to a word's start (including CJK boundaries).
fn flanks(ch: u8, before: Option<char>, after: char) -> (bool, bool) {
    let after = Some(after);
    let left = !space(after) && (!punct(after) || word_start(before));
    let right = !space(before) && (!punct(before) || word_start(after) || is_cjk(after));
    match ch {
        b'_' => (left && (!right || punct(before)), right && (!left || punct(after))),
        _ => (left && word_start(before), right),
    }
}`],
  ]);
}
