//! Show the exact reviewed edit independently of the current draft.
use super::*;
use crate::activity::{AFTER, BEFORE};
use bd_gui::{Role, button, color, row};
use gpui::{div, prelude::*, px, rgb};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Review,
    title: "Review",
    shortcut: "3",
    hint: "Ctrl Enter   Apply      ·      Ctrl D   Decline      ·      Esc   Back to draft",
    input,
    render,
};

fn input(host: &mut Workspace, key: &Keystroke) -> Result<(), &'static str> {
    if host.session.source.is_none() && (key.modifiers.control || key.modifiers.platform) {
        match key.key.as_str() {
            "enter" if host.session.decision.is_none() => host.session.decide(true)?,
            "d" if host.session.decision.is_none() => host.session.decide(false)?,
            _ => {}
        }
    }
    Ok(())
}

fn render(host: &Workspace, _wide: bool, cx: &mut Context<Workspace>) -> Div {
    if host.session.source.is_some() {
        return div()
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .child("No suggestions for this draft")
            .child(
                div()
                    .text_color(color(Role::Muted))
                    .child("Local notes stay in the conversation."),
            )
            .child(
                row().child(
                    button("back", "Back to draft", true)
                        .on_click(cx.listener(|host, _, _, cx| host.switch(View::Editor, cx))),
                ),
            );
    }
    let mut content = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(760.))
        .p_6()
        .gap_4()
        .child(div().text_size(px(22.)).child("Welcome guests by name"))
        .child(
            div()
                .text_color(color(Role::Muted))
                .child("greeting.rs   /   Assistant suggestion   ·   Original draft"),
        );
    let mut diff = div()
        .rounded_lg()
        .overflow_hidden()
        .font_family("Noto Sans Mono")
        .text_size(px(14.));
    for (sign, body, role, bg) in [
        ("−", BEFORE, Role::Error, 0x35252f),
        ("+", AFTER, Role::Success, 0x1a322f),
    ] {
        for line in body.lines() {
            diff = diff.child(
                row()
                    .bg(rgb(bg))
                    .px_3()
                    .py_1()
                    .child(div().text_color(color(role)).child(sign))
                    .child(line.to_owned()),
            );
        }
    }
    content = content.child(diff);
    let mut actions = row();
    if let Some(accepted) = host.session.decision {
        actions = actions.child(if accepted {
            "Applied to the sample"
        } else {
            "Suggestion declined"
        });
    } else {
        if host.session.stale() {
            actions = actions.child("Draft changed · Suggestion expired");
        } else {
            actions = actions.child(
                button("apply", "Apply to draft", true).on_click(cx.listener(|host, _, _, cx| {
                    host.notice = host.session.decide(true).err();
                    cx.notify();
                })),
            );
        }
        actions = actions.child(button("decline", "Decline", false).on_click(cx.listener(
            |host, _, _, cx| {
                host.notice = host.session.decide(false).err();
                cx.notify();
            },
        )));
    }
    div().size_full().child(
        div()
            .id("review-body")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .child(
                content.child(actions).child(
                    row().child(
                        button("back", "Back to draft  →", false)
                            .on_click(cx.listener(|host, _, _, cx| host.switch(View::Editor, cx))),
                    ),
                ),
            ),
    )
}
