//! Display the explicitly opened worktree independently of the disposable sample.
use super::*;
use bd_gui::{Role, color, row};
use gpui::{div, prelude::*, px};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Git,
    title: "Git",
    shortcut: "4",
    hint: "Status at launch      ·      Esc   Back to draft",
    input: |_, _| Ok(()),
    render,
};

fn render(host: &Workspace, _wide: bool, _cx: &mut Context<Workspace>) -> Div {
    let mut content = div()
        .w_full()
        .max_w(px(690.))
        .px_5()
        .py_2()
        .text_size(px(13.))
        .line_height(px(21.))
        .flex()
        .flex_col()
        .gap_0()
        .child(
            div()
                .text_color(color(Role::Accent))
                .child("Git   /   Status at launch"),
        );
    if let Some(status) = &host.git {
        for (name, value) in [
            (
                "Branch",
                status.branch.clone().unwrap_or_else(|| "Detached".into()),
            ),
            (
                "HEAD",
                status
                    .head
                    .clone()
                    .unwrap_or_else(|| "No commits yet".into()),
            ),
            ("Staged", status.staged.to_string()),
            ("On disk, including untracked", status.worktree.to_string()),
        ] {
            content = content.child(
                row()
                    .justify_between()
                    .child(div().text_color(color(Role::Muted)).child(name))
                    .child(value),
            );
        }
    } else {
        content = content
            .child("Open a trusted worktree to see its branch and changes here.")
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .font_family("Noto Sans Mono")
                    .bg(color(Role::Raised))
                    .child("synweft --repo /path/to/project"),
            );
    }
    div().w_full().flex().justify_center().child(content)
}
