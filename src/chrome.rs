//! Minimal window furniture. Let the compositor perform all native moves and resizes.
use crate::{plugins::View, workspace::Workspace};
use bd_gui::{Role, badge, color, pill, row, segmented_track, tool};
use gpui::{
    Context, CursorStyle, Div, MouseButton, Stateful, Window, canvas, div, point, prelude::*, px,
};

pub(crate) fn icon(id: &'static str, hint: &'static str, on: bool) -> Stateful<Div> {
    // Each stroke is a polyline in a 16 by 16 logical pixel square.
    let box_line: &[u8] = &[1, 2, 15, 2, 15, 14, 1, 14, 1, 2];
    let lines: Vec<&[u8]> = match id {
        "menu" => vec![&[2, 4, 14, 4], &[2, 8, 14, 8], &[2, 12, 14, 12]],
        "left" => vec![box_line, &[6, 2, 6, 14]],
        "right" => vec![box_line, &[10, 2, 10, 14]],
        "git" => vec![
            &[4, 3, 4, 13],
            &[4, 10, 12, 6, 12, 3],
            &[2, 1, 6, 1, 6, 4, 2, 4, 2, 1],
            &[10, 1, 14, 1, 14, 4, 10, 4, 10, 1],
            &[2, 12, 6, 12, 6, 15, 2, 15, 2, 12],
        ],
        "review" => vec![
            &[2, 2, 13, 2, 13, 6],
            &[2, 2, 2, 14, 8, 14],
            &[5, 6, 9, 6],
            &[7, 10, 10, 13, 15, 7],
        ],
        "open-folder" => vec![
            &[1, 13, 1, 3, 6, 3, 8, 5, 15, 5, 15, 13, 1, 13],
            &[8, 7, 8, 12],
            &[5, 9, 11, 9],
        ],
        "open" => vec![&[2, 8, 14, 8], &[8, 2, 8, 14]],
        "min" => vec![&[3, 9, 13, 9]],
        "max" => vec![&[3, 3, 13, 3, 13, 13, 3, 13, 3, 3]],
        "restore" => vec![
            &[2, 5, 11, 5, 11, 14, 2, 14, 2, 5],
            &[5, 5, 5, 2, 14, 2, 14, 11, 11, 11],
        ],
        "expand" => vec![
            &[2, 7, 2, 2, 7, 2],
            &[9, 2, 14, 2, 14, 7],
            &[14, 9, 14, 14, 9, 14],
            &[7, 14, 2, 14, 2, 9],
        ],
        "enlarge" => vec![
            &[2, 8, 2, 14, 8, 14],
            &[8, 2, 14, 2, 14, 8],
            &[2, 14, 14, 2],
        ],
        "discuss" => vec![
            &[2, 2, 14, 2, 14, 11, 8, 11, 4, 14, 4, 11, 2, 11, 2, 2],
            &[5, 6, 11, 6],
        ],
        "send" => vec![&[2, 8, 8, 2, 14, 8], &[8, 2, 8, 15]],
        "back" => vec![&[7, 2, 1, 8, 7, 14], &[1, 8, 15, 8]],
        "focus" => vec![
            &[1, 5, 5, 5, 5, 1],
            &[11, 1, 11, 5, 15, 5],
            &[15, 11, 11, 11, 11, 15],
            &[5, 15, 5, 11, 1, 11],
        ],
        "preview" => vec![
            &[1, 8, 5, 4, 11, 4, 15, 8, 11, 12, 5, 12, 1, 8],
            &[7, 7, 9, 7, 9, 9, 7, 9, 7, 7],
        ],
        "mic" => vec![
            &[6, 2, 10, 2, 10, 9, 6, 9, 6, 2],
            &[4, 8, 4, 10, 6, 12, 10, 12, 12, 10, 12, 8],
            &[8, 12, 8, 15],
            &[5, 15, 11, 15],
        ],
        "files" => vec![&[2, 13, 2, 3, 6, 3, 8, 5, 14, 5, 14, 13, 2, 13]],
        "settings" => vec![
            &[6, 3, 10, 3, 13, 6, 13, 10, 10, 13, 6, 13, 3, 10, 3, 6, 6, 3],
            &[7, 7, 9, 7, 9, 9, 7, 9, 7, 7],
        ],
        _ => vec![&[3, 3, 13, 13], &[13, 3, 3, 13]],
    };
    tool(
        id,
        hint,
        on,
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for line in &lines {
                    let mut path = gpui::PathBuilder::stroke(px(1.35));
                    for (i, p) in line.as_chunks::<2>().0.iter().enumerate() {
                        let at = bounds.origin + point(px(p[0] as f32), px(p[1] as f32));
                        if i == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                    if let Ok(p) = path.build() {
                        window.paint_path(p, color(if on { Role::Accent } else { Role::Muted }));
                    }
                }
            },
        )
        .size(px(16.)),
    )
}

#[derive(Clone, Copy)]
pub(crate) enum Panel {
    Left,
    Right,
    Bottom,
}

impl Workspace {
    pub fn toggle(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let (left, right) = self.widths();
        let focused = self.quiet;
        self.quiet = false;
        match panel {
            Panel::Left => {
                self.preferences.explorer = left == 0.;
                self.space.prefer_left = self.preferences.explorer;
            }
            Panel::Right if self.width < 600. => {
                self.switch(
                    if self.view == View::Chat {
                        View::Editor
                    } else {
                        View::Chat
                    },
                    cx,
                );
                return;
            }
            Panel::Right => {
                self.preferences.sidebar = right == 0.;
                self.space.prefer_left = false;
            }
            Panel::Bottom => self.git_panel = focused || !self.git_panel,
        }
        self.switch(View::Editor, cx);
        self.remember();
    }

    pub fn widths(&self) -> (f32, f32) {
        if self.quiet {
            return (0., 0.);
        }
        let p = &self.preferences;
        bd_gui::panel_widths(
            self.width,
            320.,
            p.explorer.then_some(p.left),
            (p.sidebar && !(p.explorer && self.space.prefer_left && self.width < 760.))
                .then_some(p.right),
        )
    }

    pub fn grip(&self, side: Panel, cx: &mut Context<Self>) -> Div {
        let horizontal = matches!(side, Panel::Bottom);
        div()
            .flex_none()
            .when(horizontal, |d| {
                d.h(px(5.))
                    .w_full()
                    .border_t_1()
                    .cursor(CursorStyle::ResizeUpDown)
            })
            .when(!horizontal, |d| {
                d.w(px(5.))
                    .h_full()
                    .border_l_1()
                    .cursor(CursorStyle::ResizeLeftRight)
            })
            .border_color(color(Role::Border))
            .hover(|d| d.bg(color(Role::Focus)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |host, _, _, cx| {
                    host.drag_panel = Some(side);
                    cx.stop_propagation();
                }),
            )
    }

    pub fn resize_panel(
        &mut self,
        event: &gpui::MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(side) = self.drag_panel {
            if !event.dragging() {
                self.end_resize(cx);
                return;
            }
            let p = &mut self.preferences;
            match side {
                Panel::Left => p.left = f32::from(event.position.x).clamp(160., 480.),
                Panel::Right => {
                    p.right = (self.width - f32::from(event.position.x)).clamp(280., 720.)
                }
                Panel::Bottom => {
                    p.bottom = (self.height - 30. - f32::from(event.position.y)).clamp(100., 480.)
                }
            }
            cx.notify();
        }
    }
    pub fn end_resize(&mut self, cx: &mut Context<Self>) {
        if self.drag_panel.take().is_some() {
            self.remember();
            cx.notify();
        }
    }

    pub fn rail(&self, cx: &mut Context<Self>) -> Div {
        let (left, _) = self.widths();
        div()
            .flex_none()
            .w(px(44.))
            .h_full()
            .py_2()
            .bg(color(Role::Panel))
            .border_r_1()
            .border_color(color(Role::Border))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        icon("files", "Workspace files   Ctrl B", left > 0.)
                            .on_click(cx.listener(|h, _, _, cx| h.toggle(Panel::Left, cx))),
                    )
                    .child(
                        icon(
                            "git",
                            "Git workspace   Ctrl 4",
                            self.view == View::Git
                                || (self.view == View::Dock && self.dock_page == View::Git),
                        )
                        .on_click(cx.listener(|h, _, _, cx| h.switch(View::Git, cx))),
                    )
                    .child(
                        icon(
                            "review",
                            "Review suggestions   Ctrl 3",
                            self.view == View::Review,
                        )
                        .on_click(cx.listener(|h, _, _, cx| h.switch(View::Review, cx))),
                    ),
            )
            .child(
                div().flex().flex_col().items_center().gap_2().child(
                    icon(
                        "settings",
                        "Commands and settings   Ctrl ,",
                        self.view == View::Menu,
                    )
                    .on_click(cx.listener(|h, _, _, cx| h.switch(View::Menu, cx))),
                ),
            )
    }

    pub fn titlebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let client = cfg!(target_os = "linux")
            && matches!(
                window.window_decorations(),
                gpui::Decorations::Client { .. }
            )
            && !window.is_fullscreen();
        let controls = window.window_controls();
        let maximized = window.is_maximized();
        let in_git =
            self.view == View::Git || (self.view == View::Dock && self.dock_page == View::Git);
        let in_editor =
            self.view == View::Editor || (self.view == View::Dock && self.dock_page != View::Git);
        let in_chat = self.view == View::Chat;
        let is_md = crate::markdown::is_markdown(self.session.name());
        let brand = row()
            .flex_none()
            .h_full()
            .gap_2()
            .pl_1()
            .child(super::workspace::mark())
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(color(Role::Body))
                    .child("Synweft"),
            )
            .child(badge(self.space.title(), false))
            .when(client, |d| {
                d.on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .on_mouse_down(MouseButton::Right, |e, w, _| w.show_window_menu(e.position))
            });

        let drag_spacer = || {
            div().flex_1().min_w(px(12.)).h_full().when(client, |d| {
                d.on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .on_mouse_down(MouseButton::Right, |e, w, _| w.show_window_menu(e.position))
            })
        };

        let focus_switcher = segmented_track()
            .child(
                pill("focus-editor", "Editor", in_editor)
                    .on_click(cx.listener(|h, _, _, cx| h.switch(View::Editor, cx))),
            )
            .child(
                pill("focus-chat", "Chat", in_chat)
                    .on_click(cx.listener(|h, _, _, cx| h.switch(View::Chat, cx))),
            )
            .child(
                pill("focus-git", "Git", in_git)
                    .on_click(cx.listener(|h, _, _, cx| h.switch(View::Git, cx))),
            );

        let (_, right) = self.widths();
        row()
            .flex_none()
            .w_full()
            .h(px(42.))
            .px_2()
            .gap_1()
            .bg(color(Role::Panel))
            .text_size(px(13.))
            .text_color(color(Role::Muted))
            .border_b_1()
            .border_color(color(Role::Border))
            .child(brand)
            .child(drag_spacer())
            .child(focus_switcher)
            .child(drag_spacer())
            .when(is_md && in_editor, |d| {
                d.child(
                    icon(
                        "preview",
                        "Toggle Markdown preview   Ctrl Shift M",
                        self.preferences.preview,
                    )
                    .on_click(cx.listener(|h, _, _, cx| h.toggle_preview(cx))),
                )
            })
            .child(
                icon(
                    if self.quiet { "focus" } else { "expand" },
                    "Toggle focus   F11",
                    self.quiet,
                )
                .on_click(cx.listener(|h, _, _, cx| h.focus_mode(cx))),
            )
            .when(in_editor || in_git, |d| {
                d.child(
                    icon("right", "Assistant panel   Ctrl Alt B", right > 0.)
                        .on_click(cx.listener(|h, _, _, cx| h.toggle(Panel::Right, cx))),
                )
            })
            .when(client, |d| {
                d.child(div().mx_1().h(px(14.)).w(px(1.)).bg(color(Role::Border)))
                    .when(controls.minimize, |d| {
                        d.child(
                            icon("min", "Minimize", false).on_click(|_, w, _| w.minimize_window()),
                        )
                    })
                    .when(controls.maximize, |d| {
                        d.child(
                            icon(
                                if maximized { "restore" } else { "max" },
                                if maximized { "Restore" } else { "Maximize" },
                                false,
                            )
                            .on_click(|_, w, _| w.zoom_window()),
                        )
                    })
                    .child(
                        icon("close", "Close window   Ctrl Q", false).on_click(cx.listener(
                            |h, _, _, cx| {
                                if h.can_close(cx) {
                                    cx.quit();
                                }
                            },
                        )),
                    )
            })
    }

    pub fn focus_mode(&mut self, cx: &mut Context<Self>) {
        self.quiet = !self.quiet;
        self.switch(View::Editor, cx);
    }

    pub fn statusbar(&self, cx: &mut Context<Self>) -> Div {
        let s = self.session.snapshot();
        let at = self.session.selection.head;
        let line = s.position(at).unwrap_or_default().0 + 1;
        let col = s.column(at, 4).unwrap_or_default() + 1;
        let mode = if matches!(self.view, View::Dock | View::Chat) {
            "Conversation".into()
        } else if self.preferences.keys == "Code" {
            "Code".into()
        } else {
            format!("{} · {}", self.preferences.keys, self.bindings.label())
        };
        let fallback = if self.saving {
            "Saving…"
        } else if self.view == View::Menu || self.view == View::Review {
            self.view.plugin().hint
        } else if self.session.source.is_none() {
            "Temporary sample"
        } else if self.dirty() {
            "Unsaved · Ctrl S   Save copy"
        } else {
            "Local draft"
        };
        row()
            .flex_none()
            .h(px(30.))
            .gap_1()
            .px_2()
            .border_t_1()
            .border_color(color(Role::Border))
            .text_size(px(12.))
            .text_color(color(Role::Muted))
            .child(
                icon(
                    "git",
                    "Git workspace   Ctrl 4",
                    self.view == View::Git
                        || (self.view == View::Dock && self.dock_page == View::Git),
                )
                .on_click(cx.listener(|h, _, _, cx| h.switch(View::Git, cx))),
            )
            .child(
                icon("review", "Review   Ctrl 3", self.view == View::Review)
                    .on_click(cx.listener(|h, _, _, cx| h.switch(View::Review, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .when(self.notice.is_some(), |d| d.text_color(color(Role::Alert)))
                    .child(self.notice.unwrap_or(fallback)),
            )
            .child(
                div()
                    .id("keys")
                    .role(gpui::Role::Button)
                    .aria_label("Change editor keymap")
                    .cursor_pointer()
                    .px_2()
                    .hover(|d| d.text_color(color(Role::Accent)))
                    .child(mode)
                    .on_click(cx.listener(|host, _, _, cx| host.key_menu(cx))),
            )
            .child(div().pr_2().child(format!("{line}:{col}")))
    }
}
