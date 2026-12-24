//! Draft header, sample syntax colors and optional conversation pane.

pub(crate) fn highlights(text: &str) -> Vec<(std::ops::Range<usize>, Role)> {
    let mut spans = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        let role = if ch == '"' {
            for (_, next) in chars.by_ref() {
                if next == '"' {
                    break;
                }
            }
            Role::Literal
        } else if ch == '/' && text[start..].starts_with("//") {
            spans.push((start..text.len(), Role::Comment));
            break;
        } else if ch.is_alphabetic() || ch == '_' {
            while chars
                .next_if(|(_, next)| next.is_alphanumeric() || *next == '_')
                .is_some()
            {}
            let end = chars.peek().map_or(text.len(), |pair| pair.0);
            match &text[start..end] {
                "fn" | "match" | "let" | "if" | "else" | "pub" | "mut" => Role::Keyword,
                "str" | "String" => Role::Changed,
                _ if text[end..].starts_with(['(', '!']) => Role::Info,
                _ => continue,
            }
        } else {
            continue;
        };
        spans.push((start..chars.peek().map_or(text.len(), |pair| pair.0), role));
    }
    spans
}
use super::*;
use crate::chrome::Panel;
use bd_gui::{Role, color};
use gpui::{div, prelude::*, px};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Editor,
    title: "Edit",
    shortcut: "1",
    hint: "Ctrl L   Discuss selection      ·      Ctrl 1–4   Views      ·      Ctrl Z   Undo",
    input: |_, _| Ok(()),
    render,
};

/// Unified morphing layout between Editor focus (`chat_t = 0.0`) and
/// Conversation focus (`chat_t = 1.0`), keeping the live chat thread continuous.
pub(crate) fn render_morph(host: &Workspace, wide: bool, cx: &mut Context<Workspace>) -> Div {
    let t = host.chat_t.clamp(0.0, 1.0);
    let (left, right) = host.widths();
    let rail_w = if host.quiet { 0.0 } else { 44.0 };
    let show_agent = host.width >= 1040.0 && !host.quiet;
    let agent_w = if show_agent { 276.0 * t } else { 0.0 };
    let conv_w = if wide && !host.quiet { 236.0 } else { 0.0 };
    let left_base = if left > 0.0 { left - 5.0 } else { 0.0 };
    let current_left_w = left_base + (conv_w - left_base) * t;
    let editor_full_w = (host.width - rail_w - left - right).max(240.0);

    let code = crate::surface::field(host, View::Editor, cx)
        .min_h_0()
        .flex_1()
        .font_family("Noto Sans Mono");
    let split_preview = host.show_preview() && editor_full_w >= 520.0;
    let work_surface = if split_preview {
        let source_text = host.field_text(View::Editor);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().h(px(10.)).flex_none())
                    .child(code),
            )
            .child(div().w(px(1.)).h_full().flex_none().bg(color(Role::Border)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(crate::markdown::render_preview(
                        &source_text,
                        host.session.selection.head,
                        &host.preview_scroll,
                        cx,
                    )),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(div().h(px(10.)).flex_none())
            .child(code)
    };

    let editor_pane = div()
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .when(t <= 0.001, |d| d.flex_1())
        .when(t > 0.001, |d| {
            d.flex_none()
                .w(px((editor_full_w * (1.0 - t)).max(0.0)))
                .opacity((1.0 - t).clamp(0.0, 1.0))
        })
        .when(!host.quiet, |d| d.child(host.tabs(cx)))
        .child(work_surface);

    let mut body = div()
        .flex()
        .flex_1()
        .min_h_0()
        .when(!host.quiet, |d| d.child(host.rail(cx)));

    // Left drawer: smoothly morphs between Workspace Explorer and Conversations list.
    if current_left_w > 1.0 {
        if t < 0.5 {
            if left > 0.0 {
                let fade = (1.0 - t * 2.0).clamp(0.0, 1.0);
                body = body
                    .child(
                        div()
                            .w(px(current_left_w))
                            .flex_none()
                            .overflow_hidden()
                            .bg(color(Role::Panel))
                            .opacity(fade)
                            .child(host.explorer(cx)),
                    )
                    .when(t <= 0.001, |d| d.child(host.grip(Panel::Left, cx)));
            }
        } else if wide && !host.quiet {
            let fade = ((t - 0.5) * 2.0).clamp(0.0, 1.0);
            body = body.child(
                div()
                    .w(px(current_left_w))
                    .flex_none()
                    .overflow_hidden()
                    .opacity(fade)
                    .child(chat::conversations_sidebar(host, cx)),
            );
        }
    }

    // Center editor (slides/shrinks out smoothly as chat expands).
    if t < 0.999 {
        body = body.child(editor_pane);
    }

    // Live Chat panel: right sidebar at t=0, smoothly expanding to center at t=1.
    if t <= 0.001 {
        if right > 0.0 {
            body = body.child(host.grip(Panel::Right, cx)).child(
                div()
                    .w(px(right - 5.0))
                    .flex_none()
                    .bg(color(Role::Panel))
                    .child(chat::thread(host, true, cx)),
            );
        }
    } else {
        body = body.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .justify_center()
                .when(t < 0.5, |d| d.bg(color(Role::Panel)))
                .child(
                    div()
                        .size_full()
                        .when(t >= 0.5, |d| d.max_w(px(760.0)))
                        .child(chat::thread(host, t < 0.5, cx)),
                ),
        );
    }

    // Right Agent settings sidebar slides in smoothly during Chat focus.
    if agent_w > 1.0 {
        body = body.child(
            div()
                .w(px(agent_w))
                .flex_none()
                .overflow_hidden()
                .opacity(t)
                .child(chat::agent_sidebar(host, cx)),
        );
    }

    div().size_full().flex().flex_col().child(body).when(
        host.git_panel && !host.quiet && t <= 0.001,
        |d| {
            d.child(host.grip(Panel::Bottom, cx)).child(
                div()
                    .flex_none()
                    .id("git-status")
                    .overflow_y_scroll()
                    .bg(color(Role::Panel))
                    .h(px(host
                        .preferences
                        .bottom
                        .min((host.height - 395.).max(90.))))
                    .child((View::Git.plugin().render)(host, wide, cx)),
            )
        },
    )
}

pub(super) fn render(host: &Workspace, wide: bool, cx: &mut Context<Workspace>) -> Div {
    render_morph(host, wide, cx)
}
