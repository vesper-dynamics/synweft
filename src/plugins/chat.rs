//! Shared conversation view: compact right-hand assistant in Editor focus and
//! expanded 3-column Conversation focus sharing the exact same live state.
use super::*;
use bd_collaboration::{Contribution, Participant};
use bd_gui::{Role, badge, banner, button, card, color, pill, row, section_label, select_button};
use gpui::{div, prelude::*, px};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Chat,
    title: "Chat",
    shortcut: "2",
    hint: "Enter   Post      ·      Shift Enter   New line      ·      Ctrl J   Jump to passage      ·      Esc   Draft",
    input: |_, _| Ok(()),
    render,
};

fn reference(host: &Workspace, id: u64, cx: &mut Context<Workspace>) -> Div {
    let title = host.session.reference(id).unwrap_or_default();
    div().child(
        div()
            .id(("passage", id as usize))
            .role(gpui::Role::Button)
            .aria_label(format!("Return to {title}"))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(color(Role::Accent))
            .truncate()
            .hover(|s| s.underline())
            .child(title)
            .on_click(cx.listener(move |host, _, _, cx| host.jump(id, cx))),
    )
}

fn document_attachment_card(host: &Workspace, cx: &mut Context<Workspace>) -> gpui::Stateful<Div> {
    let snap = host.session.snapshot();
    let kind = if crate::markdown::is_markdown(host.session.name()) {
        "Markdown"
    } else if host.session.name().ends_with(".rs") {
        "Rust"
    } else {
        "Text"
    };
    let size_label = if snap.bytes() >= 1024 {
        format!("{:.1} KB", snap.bytes() as f64 / 1024.0)
    } else {
        format!("{} B", snap.bytes())
    };
    div()
        .id("doc-context-card")
        .role(gpui::Role::Button)
        .aria_label("Open active document in editor")
        .cursor_pointer()
        .rounded_lg()
        .border_1()
        .border_color(color(Role::Border))
        .bg(color(Role::Raised))
        .px_3()
        .py_2()
        .hover(|d| d.bg(color(Role::Hover)))
        .on_click(cx.listener(|host, _, _, cx| host.switch(View::Editor, cx)))
        .child(
            row()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(color(Role::Body))
                                .truncate()
                                .child(host.session.name().to_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(color(Role::Muted))
                                .child(format!("{kind} · {size_label} · {} lines", snap.lines())),
                        ),
                )
                .child(badge("In context", true)),
        )
}

pub(super) fn thread(host: &Workspace, compact: bool, cx: &mut Context<Workspace>) -> Div {
    let journal = &host.session.journal;
    let label = match host.session.decision {
        Some(true) => "Applied · View review",
        Some(false) => "Declined · View review",
        None if host.session.stale() => "Expired · View review",
        None => "Review suggestion  →",
    };
    let mut messages = div()
        .id("posts")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&host.chat_scroll);

    if !compact {
        messages = messages.child(div().mb_4().child(document_attachment_card(host, cx)));
    }

    for event in journal.since(journal.floor()).unwrap_or_default() {
        if let Contribution::Message { text, target } = &event.content {
            let human = matches!(event.author, Participant::Person(_));
            let (name, role) = if human {
                ("You", Role::Body)
            } else {
                ("✦  Assistant", Role::Accent)
            };
            let post =
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .mb_4()
                    .rounded_xl()
                    .border_1()
                    .px_4()
                    .py_3()
                    .when(human, |post| {
                        post.ml_6()
                            .bg(color(Role::Focus))
                            .border_color(color(Role::Border))
                    })
                    .when(!human, |post| {
                        post.mr_2()
                            .bg(color(Role::Raised))
                            .border_color(color(Role::Border))
                    })
                    .child(div().text_size(px(12.)).text_color(color(role)).child(name))
                    .when_some(target.filter(|id| *id > 1), |post, id| {
                        post.child(reference(host, id, cx))
                    })
                    .child(
                        div()
                            .text_size(px(host.preferences.font_size.min(15.)))
                            .line_height(px(host.preferences.font_size.min(15.) + 7.))
                            .child(text.clone()),
                    )
                    .when(!human && host.session.source.is_none(), |post| {
                        post.child(row().pt_1().child(
                            button("review-message", label, true).on_click(
                                cx.listener(|host, _, _, cx| host.switch(View::Review, cx)),
                            ),
                        ))
                    });
            messages = messages.child(post);
        }
    }
    if let Some(streaming) = &host.streaming_reply {
        let display = if streaming.is_empty() {
            "Thinking…".to_owned()
        } else {
            streaming.clone()
        };
        messages = messages.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .mb_4()
                .mr_2()
                .rounded_xl()
                .border_1()
                .border_color(color(Role::Accent))
                .bg(color(Role::Raised))
                .px_4()
                .py_3()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(Role::Accent))
                        .child(format!("✦  {} · Streaming", host.preferences.model)),
                )
                .child(
                    div()
                        .text_size(px(host.preferences.font_size.min(15.)))
                        .line_height(px(host.preferences.font_size.min(15.) + 7.))
                        .child(display),
                ),
        );
    }
    if let Some(err) = &host.model_status {
        messages = messages.child(div().mb_3().child(banner(err.clone(), Role::Alert)));
    }
    if journal.head() == journal.floor() && host.streaming_reply.is_none() {
        messages = messages.child(
            div()
                .text_size(px(13.))
                .text_color(color(Role::Muted))
                .pt_4()
                .child(
                    "Select a passage in the draft and press Ctrl L to discuss it here, or write a note below.",
                ),
        );
    }

    let field = if compact { View::Dock } else { View::Chat };
    let active = host.view == field;
    let entry = crate::surface::field(host, field, cx).h(px(if compact { 52. } else { 72. }));
    let mic = crate::chrome::icon("mic", "Voice anchor (push to talk)", false)
        .on_click(cx.listener(|host, _, _, cx| host.trigger_voice(cx)));

    let composer = div()
        .id("composer")
        .rounded_xl()
        .border_1()
        .border_color(color(if active { Role::Accent } else { Role::Border }))
        .bg(color(Role::Raised))
        .px_3()
        .py_2()
        .cursor_text()
        .flex_none()
        .when(host.session.latest() == 0, |field| {
            field.child(
                row()
                    .mb_2()
                    .child(reference(host, 0, cx).flex_1().min_w_0())
                    .child(button("detach", "Detach", false).on_click(cx.listener(
                        |host, _, _, cx| {
                            host.session.detach();
                            cx.notify();
                        },
                    ))),
            )
        })
        .child(entry)
        .child(
            row()
                .pt_1()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(color(Role::Muted))
                        .child(if host.session.source.is_some() && host.store.is_some() {
                            "Saved to local activity store"
                        } else {
                            "Local to this session"
                        }),
                )
                .child(
                    row()
                        .gap_1()
                        .child(mic)
                        .when(host.streaming_reply.is_some(), |d| {
                            d.child(
                                button("stop-stream", "Stop", false)
                                    .on_click(cx.listener(|host, _, _, cx| host.cancel_stream(cx))),
                            )
                        })
                        .when(host.streaming_reply.is_none(), |d| {
                            d.child(
                                crate::chrome::icon("send", "Post note   Enter", true).on_click(
                                    cx.listener(move |host, _, _, cx| {
                                        if host.composition.is_none() {
                                            host.switch(field, cx);
                                            host.notice = host.submit_note(cx).err();
                                            cx.notify();
                                        }
                                    }),
                                ),
                            )
                        }),
                ),
        );

    let header = if compact {
        let model_label = if host.preferences.model == "Local (offline)" {
            "Offline".to_owned()
        } else {
            host.preferences.model.clone()
        };
        row()
            .text_size(px(13.))
            .justify_between()
            .child(
                row()
                    .gap_2()
                    .min_w_0()
                    .child(div().text_color(color(Role::Accent)).child("✦"))
                    .child("AI")
                    .child(badge(
                        model_label,
                        host.preferences.model != "Local (offline)",
                    )),
            )
            .child(
                crate::chrome::icon("enlarge", "Expand conversation   Ctrl 2", false)
                    .on_click(cx.listener(|host, _, _, cx| host.switch(View::Chat, cx))),
            )
    } else {
        row()
            .text_size(px(15.))
            .justify_between()
            .pb_2()
            .border_b_1()
            .border_color(color(Role::Border))
            .child(
                row()
                    .gap_2()
                    .child(div().truncate().child(host.session.name().to_owned()))
                    .child(badge("Same activity", false)),
            )
            .child(
                pill("return-editor", "← Return to editor", false)
                    .on_click(cx.listener(|host, _, _, cx| host.switch(View::Editor, cx))),
            )
    };

    let expand_bar = compact.then(|| {
        div()
            .id("expand-conversation-btn")
            .role(gpui::Role::Button)
            .aria_label("Expand conversation")
            .flex_none()
            .w_full()
            .py(px(6.))
            .rounded_lg()
            .border_1()
            .border_color(color(Role::Border))
            .bg(color(Role::Raised))
            .cursor_pointer()
            .flex()
            .justify_center()
            .items_center()
            .text_size(px(12.))
            .text_color(color(Role::Body))
            .hover(|d| d.bg(color(Role::Hover)))
            .child("↗  Expand conversation")
            .on_click(cx.listener(|host, _, _, cx| host.switch(View::Chat, cx)))
    });

    div()
        .size_full()
        .flex()
        .flex_col()
        .p(px(if compact { 12. } else { 20. }))
        .gap_3()
        .child(header)
        .child(messages)
        .children(expand_bar)
        .child(composer)
}

pub(super) fn conversations_sidebar(host: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let tabs = host.space.tab_summaries(&host.session);
    let mut list = div()
        .id("conversation-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();

    for (index, title, count, active) in tabs {
        list = list.child(
            div()
                .id(("conv-tab", index))
                .role(gpui::Role::Button)
                .aria_selected(active)
                .cursor_pointer()
                .rounded_lg()
                .px_3()
                .py_2()
                .when(active, |d| {
                    d.bg(color(Role::Focus))
                        .border_1()
                        .border_color(color(Role::Border))
                })
                .when(!active, |d| d.hover(|h| h.bg(color(Role::Hover))))
                .on_click(cx.listener(move |host, _, _, cx| {
                    host.switch_to_tab(index, true, cx);
                }))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(color(Role::Body))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(color(Role::Muted))
                        .child(if count == 1 {
                            "1 message · Open".into()
                        } else {
                            format!("{count} messages · Open")
                        }),
                ),
        );
    }

    if !host.saved_activities.is_empty() {
        list = list.child(div().pt_3().pb_1().child(section_label("Saved activities")));
        for (si, summary) in host.saved_activities.iter().take(12).enumerate() {
            let act_id = summary.activity;
            list = list.child(
                row()
                    .gap_1()
                    .rounded_lg()
                    .px_2()
                    .py(px(5.))
                    .bg(color(Role::Raised))
                    .hover(|d| d.bg(color(Role::Hover)))
                    .child(
                        div()
                            .id(("saved-act", si))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |host, _, _, cx| {
                                host.open_saved_activity(act_id, cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(color(Role::Body))
                                    .truncate()
                                    .child(summary.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(color(Role::Muted))
                                    .child(format!(
                                        "{} notes · Click to reopen",
                                        summary.message_count
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id(("merge-act", si))
                            .role(gpui::Role::Button)
                            .cursor_pointer()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded_sm()
                            .bg(color(Role::Focus))
                            .text_size(px(10.5))
                            .text_color(color(Role::Accent))
                            .hover(|d| d.bg(color(Role::Hover)))
                            .child("+ Merge")
                            .on_click(cx.listener(move |host, _, _, cx| {
                                host.merge_saved_window(act_id, cx);
                            })),
                    ),
            );
        }
    }

    div()
        .w(px(236.))
        .flex_none()
        .h_full()
        .bg(color(Role::Panel))
        .border_r_1()
        .border_color(color(Role::Border))
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            row()
                .justify_between()
                .child(div().text_size(px(14.)).child("Conversations"))
                .child(
                    crate::chrome::icon("open", "Open file into new activity   Ctrl O", false)
                        .on_click(cx.listener(|h, _, _, cx| h.choose_path(false, cx))),
                ),
        )
        .child(list)
}

fn agent_setting_row(
    id: &'static str,
    label: &'static str,
    value: &str,
    field: &'static str,
    cx: &mut Context<Workspace>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(section_label(label))
        .child(
            select_button(id, label, value.to_owned()).on_click(cx.listener(
                move |host, _, _, cx| {
                    host.cycle_agent_setting(field, cx);
                },
            )),
        )
}

pub(super) fn agent_sidebar(host: &Workspace, cx: &mut Context<Workspace>) -> gpui::Stateful<Div> {
    let active_context = host.session.window.active();
    let mut context_card = card().p_3().flex().flex_col().gap_2().child(
        row()
            .justify_between()
            .child(section_label("Revolving context"))
            .child(badge(format!("{} items", active_context.len()), false)),
    );
    for item in active_context.into_iter().take(5) {
        context_card = context_card.child(
            row()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(Role::Body))
                        .truncate()
                        .child(item.label.clone()),
                )
                .when(item.pinned, |d| d.child(badge("Pinned", true))),
        );
    }

    let (packet_bytes, packet_turns, packet_text) = host.context_packet_preview();
    let budget_ratio = (packet_bytes as f32 / 16_384.0).clamp(0.0, 1.0);
    let packet_card = card()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            row()
                .justify_between()
                .child(section_label("Next turn packet"))
                .child(badge(
                    format!(
                        "{:.1} KiB · {} turns",
                        packet_bytes as f32 / 1024.0,
                        packet_turns
                    ),
                    false,
                )),
        )
        .child(bd_gui::progress_bar(budget_ratio, Role::Accent))
        .child(
            div()
                .id("toggle-inspect-packet")
                .role(gpui::Role::Button)
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(color(Role::Accent))
                .hover(|d| d.underline())
                .child(if host.inspect_context {
                    "Hide exact evidence packet"
                } else {
                    "Inspect exact evidence packet"
                })
                .on_click(cx.listener(|host, _, _, cx| {
                    host.inspect_context = !host.inspect_context;
                    cx.notify();
                })),
        )
        .when(host.inspect_context, |d| {
            let preview: String = packet_text.chars().take(600).collect();
            d.child(
                div()
                    .rounded_md()
                    .bg(bd_gui::canvas_bg())
                    .border_1()
                    .border_color(color(Role::Border))
                    .p_2()
                    .font_family("Noto Sans Mono")
                    .text_size(px(10.5))
                    .line_height(px(15.))
                    .text_color(color(Role::Muted))
                    .child(preview),
            )
        });

    div()
        .w(px(276.))
        .flex_none()
        .h_full()
        .bg(color(Role::Panel))
        .border_l_1()
        .border_color(color(Role::Border))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .id("agent-sidebar-scroll")
        .overflow_y_scroll()
        .child(
            row()
                .gap_2()
                .child(div().text_color(color(Role::Accent)).child("✦"))
                .child(div().text_size(px(14.)).child("Agent")),
        )
        .child(agent_setting_row(
            "agent-model",
            "Model",
            &host.preferences.model,
            "model",
            cx,
        ))
        .child(
            div()
                .id("refresh-models")
                .role(gpui::Role::Button)
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(color(Role::Accent))
                .hover(|d| d.underline())
                .child(if host.local_models.is_empty() {
                    format!("↻ Scan 127.0.0.1:{} for local models", host.local_port)
                } else {
                    format!(
                        "↻ {} local models on :{}",
                        host.local_models.len(),
                        host.local_port
                    )
                })
                .on_click(cx.listener(|host, _, _, cx| host.refresh_local_models(cx))),
        )
        .child(agent_setting_row(
            "agent-context",
            "Context",
            &host.preferences.context_scope,
            "context",
            cx,
        ))
        .child(agent_setting_row(
            "agent-tools",
            "Tools",
            &host.preferences.tools_mode,
            "tools",
            cx,
        ))
        .child(agent_setting_row(
            "agent-permission",
            "Permission",
            &host.preferences.permission,
            "permission",
            cx,
        ))
        .child(agent_setting_row(
            "agent-voice",
            "Voice",
            &host.preferences.voice_mode,
            "voice",
            cx,
        ))
        .child(agent_setting_row(
            "agent-theme",
            "Theme",
            &host.preferences.theme,
            "theme",
            cx,
        ))
        .child(context_card)
        .child(packet_card)
}

fn render(host: &Workspace, wide: bool, cx: &mut Context<Workspace>) -> Div {
    div()
        .size_full()
        .flex()
        .when(!host.quiet, |d| d.child(host.rail(cx)))
        .when(wide && !host.quiet, |d| {
            d.child(conversations_sidebar(host, cx))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .size_full()
                        .max_w(px(760.))
                        .child(thread(host, false, cx)),
                ),
        )
        .when(host.width >= 1040. && !host.quiet, |d| {
            d.child(agent_sidebar(host, cx))
        })
}
