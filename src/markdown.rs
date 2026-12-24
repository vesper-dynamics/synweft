//! Position-linked Markdown parser, source highlighter, and GPUI preview renderer.
//!
//! Every parsed block carries its exact UTF-8 byte range in the source draft so
//! source and preview stay synchronized by document position rather than scroll
//! percentage.
use crate::workspace::Workspace;
use bd_gui::{Role, color};
use gpui::{Context, Div, FontWeight, ScrollHandle, StyledText, div, prelude::*, px};
use std::ops::Range;

/// Whether a filename should be treated as Markdown for highlighting and preview.
pub(crate) fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

/// Inline formatting span inside a Markdown block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Span {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
}

/// Semantic Markdown block kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    ListItem {
        ordered: Option<String>,
        spans: Vec<Span>,
    },
    Quote(Vec<Span>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Rule,
}

/// One Markdown block paired with its exact source byte range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub range: Range<usize>,
    pub kind: BlockKind,
}

/// Parse inline `**bold**`, `*italic*`, and `` `code` `` spans from a single line.
pub(crate) fn parse_inline(input: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut plain = String::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    let flush = |plain: &mut String, spans: &mut Vec<Span>| {
        if !plain.is_empty() {
            spans.push(Span::Text(std::mem::take(plain)));
        }
    };

    while i < bytes.len() {
        if bytes[i] == b'`'
            && let Some(end) = input[i + 1..].find('`')
        {
            flush(&mut plain, &mut spans);
            spans.push(Span::Code(input[i + 1..i + 1 + end].to_owned()));
            i += end + 2;
            continue;
        }
        if input[i..].starts_with("**")
            && let Some(end) = input[i + 2..].find("**")
            && end > 0
        {
            flush(&mut plain, &mut spans);
            spans.push(Span::Bold(input[i + 2..i + 2 + end].to_owned()));
            i += end + 4;
            continue;
        }
        if bytes[i] == b'*'
            && !input[i..].starts_with("**")
            && let Some(end) = input[i + 1..].find('*')
            && end > 0
        {
            flush(&mut plain, &mut spans);
            spans.push(Span::Italic(input[i + 1..i + 1 + end].to_owned()));
            i += end + 2;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut plain, &mut spans);
    if spans.is_empty() {
        spans.push(Span::Text(String::new()));
    }
    spans
}

/// Parse a Markdown document into ordered blocks with exact source byte ranges.
pub(crate) fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut offset = 0usize;
    let lines: Vec<(usize, usize, &str)> = source
        .split('\n')
        .map(|raw| {
            let start = offset;
            let len = raw.len();
            offset += len + 1;
            let trimmed_cr = raw.strip_suffix('\r').unwrap_or(raw);
            (start, start + trimmed_cr.len(), trimmed_cr)
        })
        .collect();

    let mut i = 0;
    while i < lines.len() {
        let (start, end, line) = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_owned();
            let mut code_lines = Vec::new();
            let mut block_end = end;
            i += 1;
            while i < lines.len() {
                let (_, lend, ltext) = lines[i];
                block_end = lend;
                if ltext.trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(ltext);
                i += 1;
            }
            blocks.push(Block {
                range: start..block_end,
                kind: BlockKind::CodeBlock {
                    lang,
                    code: code_lines.join("\n"),
                },
            });
            continue;
        }

        // Horizontal rule
        if trimmed.len() >= 3
            && (trimmed.chars().all(|c| c == '-' || c == ' ') && trimmed.contains('-')
                || trimmed.chars().all(|c| c == '*' || c == ' ') && trimmed.contains('*')
                || trimmed.chars().all(|c| c == '_' || c == ' ') && trimmed.contains('_'))
        {
            blocks.push(Block {
                range: start..end,
                kind: BlockKind::Rule,
            });
            i += 1;
            continue;
        }

        // ATX Heading
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let content = trimmed[hashes + 1..].trim();
            blocks.push(Block {
                range: start..end,
                kind: BlockKind::Heading {
                    level: hashes as u8,
                    spans: parse_inline(content),
                },
            });
            i += 1;
            continue;
        }

        // Blockquote
        if let Some(quoted) = trimmed
            .strip_prefix("> ")
            .or_else(|| trimmed.strip_prefix('>'))
        {
            blocks.push(Block {
                range: start..end,
                kind: BlockKind::Quote(parse_inline(quoted.trim())),
            });
            i += 1;
            continue;
        }

        // Unordered list item
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(Block {
                range: start..end,
                kind: BlockKind::ListItem {
                    ordered: None,
                    spans: parse_inline(rest.trim()),
                },
            });
            i += 1;
            continue;
        }

        // Ordered list item (e.g. "1. text")
        let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && digits <= 4 && trimmed[digits..].starts_with(". ") {
            let marker = trimmed[..digits + 1].to_owned();
            let rest = trimmed[digits + 2..].trim();
            blocks.push(Block {
                range: start..end,
                kind: BlockKind::ListItem {
                    ordered: Some(marker),
                    spans: parse_inline(rest),
                },
            });
            i += 1;
            continue;
        }

        // Paragraph: coalesce consecutive plain lines until blank line or structural marker.
        let mut para_lines = vec![trimmed];
        let mut block_end = end;
        i += 1;
        while i < lines.len() {
            let (_, lend, ltext) = lines[i];
            let lt = ltext.trim();
            if lt.is_empty()
                || lt.starts_with('#')
                || lt.starts_with("```")
                || lt.starts_with("> ")
                || lt.starts_with("- ")
                || lt.starts_with("* ")
                || lt.starts_with("+ ")
            {
                break;
            }
            para_lines.push(lt);
            block_end = lend;
            i += 1;
        }
        blocks.push(Block {
            range: start..block_end,
            kind: BlockKind::Paragraph(parse_inline(&para_lines.join(" "))),
        });
    }

    blocks
}

/// Find the block index corresponding to a UTF-8 byte offset in the source draft.
pub(crate) fn active_block(blocks: &[Block], byte_offset: usize) -> Option<usize> {
    if blocks.is_empty() {
        return None;
    }
    let mut best = 0usize;
    for (idx, block) in blocks.iter().enumerate() {
        if block.range.start <= byte_offset {
            best = idx;
            if byte_offset <= block.range.end {
                return Some(idx);
            }
        } else {
            break;
        }
    }
    Some(best)
}

fn estimated_block_height(block: &Block) -> f32 {
    let gap = 12.0;
    match &block.kind {
        BlockKind::Heading { level, .. } => {
            gap + match level {
                1 => 36.0,
                2 => 34.0,
                3 => 30.0,
                _ => 26.0,
            }
        }
        BlockKind::Paragraph(spans) => {
            let chars: usize = spans
                .iter()
                .map(|s| match s {
                    Span::Text(t) | Span::Bold(t) | Span::Italic(t) | Span::Code(t) => t.len(),
                })
                .sum();
            let lines = ((chars as f32) / 56.0).ceil().max(1.0);
            gap + lines * 22.0
        }
        BlockKind::ListItem { spans, .. } | BlockKind::Quote(spans) => {
            let chars: usize = spans
                .iter()
                .map(|s| match s {
                    Span::Text(t) | Span::Bold(t) | Span::Italic(t) | Span::Code(t) => t.len(),
                })
                .sum();
            let lines = ((chars as f32) / 52.0).ceil().max(1.0);
            gap + lines * 22.0
        }
        BlockKind::CodeBlock { code, .. } => {
            let lines = code.lines().count().max(1) as f32;
            gap + 28.0 + lines * 20.0
        }
        BlockKind::Rule => gap + 17.0,
    }
}

/// Map a source UTF-8 byte offset to a `0.0..=1.0` scroll fraction in the
/// rendered preview, weighted by block heights so variable-height sections stay aligned.
pub(crate) fn source_byte_to_preview_fraction(blocks: &[Block], byte_offset: usize) -> f32 {
    if blocks.is_empty() {
        return 0.0;
    }
    let heights: Vec<f32> = blocks.iter().map(estimated_block_height).collect();
    let total: f32 = heights.iter().sum();
    if total <= 1.0 {
        return 0.0;
    }
    let mut acc = 0.0;
    for (block, h) in blocks.iter().zip(heights.iter()) {
        if byte_offset <= block.range.start {
            return (acc / total).clamp(0.0, 1.0);
        }
        if byte_offset <= block.range.end {
            let span = (block.range.end - block.range.start).max(1) as f32;
            let within = ((byte_offset - block.range.start) as f32 / span).clamp(0.0, 1.0);
            return ((acc + h * within) / total).clamp(0.0, 1.0);
        }
        acc += *h;
    }
    1.0
}

/// Inverse mapping: convert a `0.0..=1.0` preview scroll fraction back to a
/// source UTF-8 byte offset.
pub(crate) fn preview_fraction_to_source_byte(blocks: &[Block], fraction: f32) -> usize {
    if blocks.is_empty() {
        return 0;
    }
    let fraction = fraction.clamp(0.0, 1.0);
    let heights: Vec<f32> = blocks.iter().map(estimated_block_height).collect();
    let total: f32 = heights.iter().sum();
    if total <= 1.0 {
        return 0;
    }
    let target = fraction * total;
    let mut acc = 0.0;
    for (block, h) in blocks.iter().zip(heights.iter()) {
        if target <= acc + *h {
            let within = ((target - acc) / h.max(1.0)).clamp(0.0, 1.0);
            let span = (block.range.end - block.range.start) as f32;
            return block.range.start + (span * within) as usize;
        }
        acc += *h;
    }
    blocks.last().map_or(0, |b| b.range.end)
}

/// Syntax highlights for Markdown source inside the code editor.
pub(crate) fn highlights(text: &str) -> Vec<(Range<usize>, Role)> {
    let mut spans = Vec::new();
    let mut offset = 0usize;
    let mut in_fence = false;
    for raw in text.split('\n') {
        let start = offset;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        offset += raw.len() + 1;
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            spans.push((start..start + line.len(), Role::Info));
            continue;
        }
        if in_fence {
            spans.push((start..start + line.len(), Role::Literal));
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            spans.push((start..start + line.len(), Role::Accent));
            continue;
        }
        if trimmed.starts_with("> ") || trimmed.starts_with('>') {
            spans.push((start..start + line.len(), Role::Muted));
            continue;
        }
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
            spans.push((start + lead..start + lead + 2, Role::Changed));
        }
        // Highlight inline code spans on this line.
        let mut cursor = 0usize;
        while let Some(open) = line[cursor..].find('`') {
            let abs_open = cursor + open;
            if let Some(close) = line[abs_open + 1..].find('`') {
                let abs_close = abs_open + 1 + close + 1;
                spans.push((start + abs_open..start + abs_close, Role::Literal));
                cursor = abs_close;
            } else {
                break;
            }
        }
    }
    spans
}

fn styled_spans(spans: &[Span], base_role: Role) -> StyledText {
    let mut text = String::new();
    let mut runs = Vec::new();
    for span in spans {
        let start = text.len();
        match span {
            Span::Text(s) => {
                text.push_str(s);
                runs.push((
                    start..text.len(),
                    gpui::HighlightStyle {
                        color: Some(color(base_role)),
                        ..Default::default()
                    },
                ));
            }
            Span::Bold(s) => {
                text.push_str(s);
                runs.push((
                    start..text.len(),
                    gpui::HighlightStyle {
                        color: Some(color(Role::Body)),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                ));
            }
            Span::Italic(s) => {
                text.push_str(s);
                runs.push((
                    start..text.len(),
                    gpui::HighlightStyle {
                        color: Some(color(Role::Muted)),
                        font_style: Some(gpui::FontStyle::Italic),
                        ..Default::default()
                    },
                ));
            }
            Span::Code(s) => {
                text.push_str(s);
                runs.push((
                    start..text.len(),
                    gpui::HighlightStyle {
                        color: Some(color(Role::Literal)),
                        background_color: Some(color(Role::Raised)),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    StyledText::new(text).with_highlights(runs)
}

/// Render a position-linked Markdown preview pane. Clicking any block jumps the
/// editor caret directly to that block's source position.
pub(crate) fn render_preview(
    source: &str,
    cursor_offset: usize,
    scroll: &ScrollHandle,
    cx: &mut Context<Workspace>,
) -> Div {
    let blocks = parse(source);
    let active = active_block(&blocks, cursor_offset);
    let mut list = div()
        .id("markdown-preview")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .on_scroll(cx.listener(|host, _, _, cx| {
            host.sync_editor_from_preview();
            cx.notify();
        }))
        .px_6()
        .py_5()
        .flex()
        .flex_col()
        .gap_3();

    if blocks.is_empty() {
        list = list.child(
            div()
                .text_size(px(14.))
                .text_color(color(Role::Muted))
                .child("Markdown preview updates as you write."),
        );
    }

    for (idx, block) in blocks.into_iter().enumerate() {
        let is_active = active == Some(idx);
        let jump_to = block.range.start;
        let inner = match block.kind {
            BlockKind::Heading { level, spans } => {
                let (size, lh) = match level {
                    1 => (24., 32.),
                    2 => (18., 26.),
                    3 => (16., 23.),
                    _ => (14., 21.),
                };
                div()
                    .pt(px(if level == 1 { 2. } else { 8. }))
                    .text_size(px(size))
                    .line_height(px(lh))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(styled_spans(&spans, Role::Body))
            }
            BlockKind::Paragraph(spans) => div()
                .text_size(px(14.))
                .line_height(px(22.))
                .child(styled_spans(&spans, Role::Body)),
            BlockKind::ListItem { ordered, spans } => {
                let bullet = ordered.unwrap_or_else(|| "•".into());
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .pl_2()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(color(Role::Accent))
                            .child(bullet),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(styled_spans(&spans, Role::Body)),
                    )
            }
            BlockKind::Quote(spans) => div()
                .pl_3()
                .py_1()
                .border_l_2()
                .border_color(color(Role::Accent))
                .text_size(px(14.))
                .line_height(px(22.))
                .child(styled_spans(&spans, Role::Muted)),
            BlockKind::CodeBlock { lang, code } => div()
                .rounded_lg()
                .border_1()
                .border_color(color(Role::Border))
                .bg(color(Role::Raised))
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .when(!lang.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .text_color(color(Role::Muted))
                            .child(lang),
                    )
                })
                .child(
                    div()
                        .font_family("Noto Sans Mono")
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(color(Role::Literal))
                        .child(code),
                ),
            BlockKind::Rule => div().my_2().h(px(1.)).w_full().bg(color(Role::Border)),
        };

        let row = div()
            .id(("md-block", idx))
            .pl_2()
            .border_l_2()
            .border_color(if is_active {
                color(Role::Accent)
            } else {
                gpui::transparent_black()
            })
            .rounded_sm()
            .cursor_pointer()
            .hover(|d| d.bg(color(Role::Raised)))
            .on_click(cx.listener(move |host, _, _, cx| {
                host.jump_offset(jump_to, cx);
            }))
            .child(inner);

        list = list.child(row);
    }

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(color(Role::Panel))
        .child(
            div()
                .flex_none()
                .h(px(34.))
                .px_4()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(color(Role::Border))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(Role::Muted))
                        .child("Preview · Linked"),
                ),
        )
        .child(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blocks_with_exact_source_byte_ranges_and_active_lookup() {
        let doc = "# Synweft\n\n## Attention and collaboration\n\nA **woven** workspace with `bd-editor`.\n\n- Co-edit with AI\n- Keep context\n\n```rust\nfn main() {}\n```\n";
        let blocks = parse(doc);
        assert_eq!(blocks.len(), 6);
        assert_eq!(&doc[blocks[0].range.clone()], "# Synweft");
        assert_eq!(
            &doc[blocks[1].range.clone()],
            "## Attention and collaboration"
        );
        assert!(matches!(blocks[2].kind, BlockKind::Paragraph(_)));
        assert!(matches!(
            blocks[3].kind,
            BlockKind::ListItem { ordered: None, .. }
        ));
        assert!(matches!(blocks[5].kind, BlockKind::CodeBlock { .. }));

        let heading2_start = doc.find("## Attention").unwrap();
        assert_eq!(active_block(&blocks, heading2_start + 3), Some(1));
        let list_start = doc.find("- Keep").unwrap();
        assert_eq!(active_block(&blocks, list_start), Some(4));
    }
}
