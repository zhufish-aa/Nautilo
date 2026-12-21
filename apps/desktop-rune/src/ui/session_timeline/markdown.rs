//! 1:1 Rust port of features/timeline/MarkdownContent.tsx using rune_kit::Markdown.
//! Caches settled blocks via rune::memo, applies exact Nautilo typography/spacing/colors,
//! wraps code fences with the legacy .chat-code-block header (language + Copy/Copied button),
//! and routes local file paths & inline file references to file open / image lightbox.

use super::tokens::*;
use crate::timeline_model::{
    LOCAL_LINK_SCHEME, decode_file_url, decode_local_link, parse_file_reference,
    percent_decode_once, prepare_markdown_source,
};
use crate::ui::g;
use crate::Desktop;
use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Markdown, MarkdownStyle};
use session_view::palette::Pal;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkdownVariant {
    /// Final assistant response: 15px, weight 500, lh 1.75 (26.25px), ink
    FinalProse,
    /// User bubble: 14.5px, weight 450, lh 1.65 (23.925px), ink
    UserBubble,
    /// Intermediate commentary inside process group: 13.5px, weight 400, lh 1.65 (22.275px), ink-2
    Commentary,
    /// Expanded reasoning body: 13px, weight 400, lh 22px, ink-3
    Reasoning,
}

pub fn build_markdown_style(p: &Pal, t: &DetailTokens, variant: MarkdownVariant, width: f32) -> MarkdownStyle {
    let k = opencode_ui::palette::kit(p);
    let (body_font, body_color) = match variant {
        MarkdownVariant::FinalProse => (PROSE_FONT, t.ink),
        MarkdownVariant::UserBubble => (BUBBLE_FONT, t.ink),
        MarkdownVariant::Commentary => (COMMENTARY_FONT, t.ink_2),
        MarkdownVariant::Reasoning => (REASONING_FONT, t.ink_3),
    };
    let h1 = TextStyle::new(18.0, 600.0).lh(26.0);
    let h2 = TextStyle::new(16.0, 600.0).lh(24.0);
    let h3 = TextStyle::new(body_font.size, 600.0).lh(body_font.line_px());
    let h4 = TextStyle::new(body_font.size, 600.0).lh(body_font.line_px());

    let p_margin = if variant == MarkdownVariant::Reasoning {
        (4.0, 4.0)
    } else {
        (8.0, 8.0)
    };

    let md = MarkdownStyle::from_kit(&k)
        .text(body_color)
        .muted(t.ink_3)
        .link(t.accent_blue)
        .link_underline(t.accent_blue.alpha(0.4))
        .link_hover(t.accent_blue)
        .inline_code_bg(t.inline_code_bg)
        .inline_code_text(t.ink)
        .inline_code_font(0.86, 400.0)
        .inline_code_pad(4.5)
        .code_block(t.code_bg, Color::TRANSPARENT)
        .code_block_radius(0.0)
        .code_block_padding(14.0, 12.0)
        .code_block_font(MONO_CODE)
        .code_block_text(t.ink_2)
        .plain_code_text(t.ink_2)
        .quote(t.accent_blue.alpha(0.5), 2.0, 12.0, t.ink_2)
        .rule(t.border)
        .rule_margin(16.0, 16.0)
        .body_font(body_font)
        .strong_weight(600.0)
        .heading_font(1, h1)
        .heading_font(2, h2)
        .heading_font(3, h3)
        .heading_font(4, h4)
        .paragraph_margin(p_margin.0, p_margin.1)
        .heading_margin(1, 16.0, 8.0)
        .heading_margin(2, 16.0, 8.0)
        .heading_margin(3, 12.0, 6.0)
        .heading_margin(4, 10.0, 4.0)
        .code_margin(12.0, 12.0)
        .table_margin(12.0, 12.0)
        .list(20.0, 4.0)
        .list_markers_outside(true)
        .list_nested_indent(18.0, 22.0)
        .table_font(TextStyle::new(12.0, 450.0).lh(18.0))
        .table_cell_padding(10.0, 8.0)
        .table_header_fill(t.hover)
        .table_header_text(t.ink)
        .table_header_weight(600.0)
        .table_rules(t.border)
        .table_outline(Some(t.border))
        .table_column_rules(Some(t.border))
        .table_full_width(true)
        .text_width(width.max(180.0))
        .wide_fade(0.0)
        .table_scroll_bar(t.border, t.border_strong)
        .selection(p.timeline_selection)
        .diagram_max_width(width.max(180.0))
        .syntax_theme(p.syntax.syntax(
            rune_kit::syntax::SyntaxTheme::from_kit(&k),
            t.added,
            t.removed,
        ));
    md
}

pub fn render_markdown(
    s: &Desktop,
    p: &Pal,
    t: &DetailTokens,
    key: &str,
    raw_source: &str,
    variant: MarkdownVariant,
    streaming: bool,
    width: f32,
) -> El {
    let zh = !s.settings.english();
    let reduced = s.reduce_motion;
    let width_bucket = (width.max(180.0) / 4.0).round() as i32;
    let copied_code = s.timeline_ui.copied_tag_for_prefix(key);
    let fold_prefix = format!("code-fold:{key}:");
    let fold_states = s.timeline_ui.disclosures_for_prefix(&fold_prefix);

    // Cache settled (non-streaming) blocks via rune::memo so completed messages never re-parse!
    if !streaming {
        let mut h = std::hash::DefaultHasher::new();
        raw_source.hash(&mut h);
        variant.hash(&mut h);
        p.generation.hash(&mut h);
        p.dark.hash(&mut h);
        zh.hash(&mut h);
        width_bucket.hash(&mut h);
        copied_code.hash(&mut h);
        fold_states.hash(&mut h);
        s.settings.font_family().hash(&mut h);
        s.settings.mono_font_family().hash(&mut h);
        let ver = h.finish();
        let memo_key = format!("md-{key}");
        return rune::memo(&memo_key, ver, || {
            build_markdown_el(
                p,
                t,
                key,
                raw_source,
                variant,
                false,
                reduced,
                zh,
                width,
                copied_code.as_deref(),
                &fold_states,
            )
        });
    }

    build_markdown_el(
        p,
        t,
        key,
        raw_source,
        variant,
        true,
        reduced,
        zh,
        width,
        copied_code.as_deref(),
        &fold_states,
    )
}

const CODE_FOLD_LINES: usize = 45;

#[allow(clippy::too_many_arguments)]
fn build_markdown_el(
    p: &Pal,
    t: &DetailTokens,
    key: &str,
    raw_source: &str,
    variant: MarkdownVariant,
    streaming: bool,
    reduced: bool,
    zh: bool,
    width: f32,
    copied_code: Option<&str>,
    fold_states: &[(String, bool)],
) -> El {
    let normalized = prepare_markdown_source(raw_source);
    let style = build_markdown_style(p, t, variant, width);
    let k = opencode_ui::palette::kit(p);

    let key_owned = key.to_owned();
    let t_copy = *t;
    let copied_owned = copied_code.map(ToOwned::to_owned);
    let folds_owned: Vec<(String, bool)> = fold_states.to_vec();
    let accent = t.accent_blue;

    let frame_key = (
        p.generation,
        p.dark,
        zh,
        copied_code.map(str::to_owned),
        fold_states.to_vec(),
    );

    Markdown::new(normalized)
        .key(format!("md-{key}"))
        .style(style)
        .streaming(streaming)
        .streaming_motion(streaming && !reduced)
        .windowed(false)
        .selectable(true)
        .copy_source(true)
        .scroll_wide(true)
        .wrap_anywhere(true)
        .code_link(accent, |code_text| {
            let (path, line) = parse_file_reference(code_text)?;
            let target = match line {
                Some(ln) => format!("{path}:{ln}"),
                None => path,
            };
            let mut href = String::from(LOCAL_LINK_SCHEME);
            for b in target.bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'~') {
                    href.push(b as char);
                } else {
                    href.push_str(&format!("%{b:02X}"));
                }
            }
            Some(href)
        })
        .on_link_tx::<Desktop>(|s, href, tx| {
            handle_markdown_link(s, href, tx);
        })
        .on_link_secondary::<Desktop>(|s, href, pos, tx| {
            handle_markdown_link_secondary(s, href, pos, tx);
        })
        .code_frame_key(frame_key)
        .code_frame(move |card, frame| {
            let lang = frame
                .language
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.to_ascii_lowercase())
                .unwrap_or_else(|| if zh { "代码".into() } else { "code".into() });
            let line_count = frame.source.lines().count();
            let lang_label = if line_count >= 10 {
                if zh {
                    format!("{lang} · {line_count} 行")
                } else {
                    format!("{lang} · {line_count} lines")
                }
            } else {
                lang
            };
            let code_tag = format!("{key_owned}:code:{}", frame.index);
            let fold_key = format!("code-fold:{code_tag}");
            let is_long = !streaming && line_count > CODE_FOLD_LINES;
            let is_open = folds_owned
                .iter()
                .find(|(k, _)| k == &fold_key)
                .map(|(_, v)| *v)
                .unwrap_or(!is_long);
            let is_copied = copied_owned.as_deref() == Some(code_tag.as_str());
            let source_to_copy = frame.source.trim_end_matches('\n').to_owned();
            let tag_for_click = code_tag.clone();

            let copy_btn = row()
                .key(format!("copy-{code_tag}"))
                .role("button")
                .focusable(true)
                .h(22.0)
                .px(7.0)
                .gap(5.0)
                .center_y()
                .radius(5.0)
                .hover(t_copy.hover)
                .hover_motion(HOVER_EASE, HOVER_EASE)
                .child(
                    icon(if is_copied { &g::CHECK } else { &g::COPY }, 12.0).color(if is_copied {
                        t_copy.added
                    } else {
                        t_copy.ink_3
                    }),
                )
                .child(
                    text(if is_copied {
                        if zh { "已复制" } else { "Copied" }
                    } else if zh {
                        "复制"
                    } else {
                        "Copy"
                    })
                    .font(LABEL_11)
                    .color(if is_copied {
                        t_copy.added
                    } else {
                        t_copy.ink_3
                    }),
                )
                .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                    tx.copy(source_to_copy.clone());
                    s.timeline_ui.mark_copied(tag_for_click.clone(), s.clock);
                    tx.wake_at(s.clock + 1.65);
                });

            let mut header = row()
                .w_full()
                .h(32.0)
                .pl(13.0)
                .pr(8.0)
                .center_y()
                .gap(6.0)
                .fill(t_copy.code_header)
                .child(
                    text(lang_label)
                        .font(MONO_11)
                        .color(t_copy.ink_3)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                )
                .child(el().grow(1.0));

            if is_long || (!streaming && line_count >= 20) {
                let fk_hdr = fold_key.clone();
                let fold_btn = row()
                    .key(format!("fold-{code_tag}"))
                    .role("button")
                    .focusable(true)
                    .h(22.0)
                    .px(7.0)
                    .gap(4.0)
                    .center_y()
                    .radius(5.0)
                    .hover(t_copy.hover)
                    .hover_motion(HOVER_EASE, HOVER_EASE)
                    .child(
                        icon(
                            if is_open {
                                &g::CHEVRON_UP
                            } else {
                                &g::CHEVRON_DOWN
                            },
                            12.0,
                        )
                        .color(t_copy.ink_3),
                    )
                    .child(
                        text(if is_open {
                            if zh { "收起" } else { "Collapse" }
                        } else if zh {
                            "展开"
                        } else {
                            "Expand"
                        })
                        .font(LABEL_11)
                        .color(t_copy.ink_3),
                    )
                    .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                        s.timeline_ui.toggle_disclosure(&fk_hdr, is_open);
                        tx.animated();
                    });
                header = header.child(fold_btn);
            }

            header = header.child(copy_btn);

            let mut block = col()
                .key(format!("chat-code-{key_owned}-{}", frame.index))
                .w_full()
                .radius(11.0)
                .clip_soft(0.0)
                .border(1.0, t_copy.border)
                .fill(t_copy.code_bg)
                .child(header)
                .child(el().w_full().h(1.0).fill(t_copy.border));

            if is_open {
                block = block.child(card);
            } else {
                let fk_foot = fold_key;
                block = block
                    .child(el().w_full().max_h(210.0).clip_soft(0.0).child(card))
                    .child(el().w_full().h(1.0).fill(t_copy.border))
                    .child(
                        row()
                            .key(format!("fold-more-{code_tag}"))
                            .role("button")
                            .focusable(true)
                            .w_full()
                            .h(28.0)
                            .center()
                            .gap(5.0)
                            .fill(t_copy.code_header)
                            .hover(t_copy.hover)
                            .child(icon(&g::CHEVRON_DOWN, 12.0).color(t_copy.accent_blue))
                            .child(
                                text(if zh {
                                    format!("展开全部 {line_count} 行")
                                } else {
                                    format!("Show all {line_count} lines")
                                })
                                .font(LABEL_11)
                                .color(t_copy.accent_blue),
                            )
                            .on_press(move |s: &mut Desktop, tx: &mut Tx| {
                                s.timeline_ui.toggle_disclosure(&fk_foot, false);
                                tx.animated();
                            }),
                    );
            }
            block
        })
        .build(&k)
}

fn split_path_and_line(raw: &str) -> (String, Option<usize>) {
    if let Some((path, line)) = parse_file_reference(raw) {
        return (path, line.map(|n| n as usize));
    }
    if let Some((prefix, suffix)) = raw.rsplit_once(':')
        && !prefix.is_empty()
        && let Ok(ln) = suffix.parse::<usize>()
        && ln > 0
        && prefix.len() > 2
    {
        return (prefix.to_owned(), Some(ln));
    }
    (raw.to_owned(), None)
}

fn parse_local_href(href: &str) -> Option<(String, Option<usize>)> {
    if let Some(local_raw) = decode_local_link(href) {
        return Some(split_path_and_line(&local_raw));
    }
    if let Some((path, line)) = decode_file_url(href) {
        return Some((path, line));
    }
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if let Some((path, line)) = parse_file_reference(trimmed) {
        return Some((path, line.map(|n| n as usize)));
    }
    let has_scheme = trimmed.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.as_bytes()[0].is_ascii_alphabetic()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
    });
    if has_scheme || trimmed.starts_with("//") {
        return None;
    }
    Some(split_path_and_line(&percent_decode_once(trimmed)))
}

pub fn handle_markdown_link(s: &mut Desktop, href: &str, tx: &mut Tx) {
    if href.starts_with("http://") || href.starts_with("https://") {
        s.command(
            crate::Action::Navigate,
            "external",
            serde_json::json!({ "url": href }),
        );
        return;
    }
    if let Some((path, line)) = parse_local_href(href) {
        super::preview::open_file_preview_or_media(s, &path, line, tx);
    }
}

pub fn handle_markdown_link_secondary(
    s: &mut Desktop,
    href: &str,
    pos: rune::PointerPress,
    tx: &mut Tx,
) {
    if href.starts_with("http://") || href.starts_with("https://") {
        s.timeline_ui.open_context_menu(
            super::preview::ContextTarget::WebUrl {
                url: href.to_owned(),
            },
            pos.x,
            pos.y,
        );
        tx.animated();
        return;
    }
    if let Some((path, line)) = parse_local_href(href) {
        let resolved = resolve_path_against_project(s, &path);
        s.timeline_ui.open_context_menu(
            super::preview::ContextTarget::LocalFile {
                path: resolved,
                line,
            },
            pos.x,
            pos.y,
        );
        tx.animated();
    }
}

pub fn open_timeline_file(s: &mut Desktop, raw_path: &str, tx: &mut Tx) {
    let (path, line) = split_path_and_line(raw_path);
    super::preview::open_file_preview_or_media(s, &path, line, tx);
}

pub fn resolve_path_against_project(s: &Desktop, raw: &str) -> String {
    let p = std::path::Path::new(raw);
    if p.is_absolute() {
        return raw.to_owned();
    }
    if let Some(wt) = s
        .current()
        .map(|c| crate::timeline::str_at(c, "nativeWorkingDirectory"))
        .filter(|d| !d.is_empty())
    {
        let joined = std::path::Path::new(wt).join(raw);
        if joined.exists() {
            return joined.to_string_lossy().into_owned();
        }
        return joined.to_string_lossy().into_owned();
    }
    if let Some(proj) = crate::ui::starter::project(s) {
        let root = crate::timeline::str_at(proj, "rootPath");
        if !root.is_empty() {
            return std::path::Path::new(root)
                .join(raw)
                .to_string_lossy()
                .into_owned();
        }
    }
    raw.to_owned()
}
