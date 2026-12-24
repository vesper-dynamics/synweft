//! Full Git page for Synweft powered by `bd-git` (`gix` + in-place inline diffs)
//! with live AI assistant sidebar aware of the active branch, files, and diff.
use super::*;
use crate::chrome::Panel;
use bd_git::{DiffLine, FileDiff, LineKind, RepoSnapshot, SpanKind};
use bd_gui::{Role, badge, button, card, color, palette, pill, row, section_label, status_badge};
use gpui::{Context, Div, Keystroke, ScrollHandle, StyledText, div, prelude::*, px};
use std::path::{Path, PathBuf};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Git,
    title: "Git",
    shortcut: "4",
    hint: "Click file to diff  ·  Space stage/unstage  ·  d in-place/unified  ·  c commit  ·  r refresh",
    input,
    render,
};

/// Live Git worktree state shared between the Git page and the AI context builder.
pub(crate) struct GitState {
    pub root: PathBuf,
    pub snapshot: RepoSnapshot,
    pub selected_file: usize,
    pub selected_commit: Option<usize>,
    pub staged_diff: bool,
    pub in_place: bool,
    pub current_diff: Option<FileDiff>,
    pub commit_diffs: Vec<FileDiff>,
    pub commit_draft: String,
    pub editing_commit: bool,
    pub diff_scroll: ScrollHandle,
}

impl GitState {
    /// Open and inspect a trusted Git worktree root.
    pub fn open(root: &Path) -> Result<Self, &'static str> {
        let canonical = root
            .canonicalize()
            .map_err(|_| "Cannot open Git worktree")?;
        let snapshot = bd_git::inspect_full(&canonical, 40)
            .map_err(|_| "Cannot read Git status. Supply a trusted worktree root.")?;
        let mut state = Self {
            root: canonical,
            snapshot,
            selected_file: 0,
            selected_commit: None,
            staged_diff: false,
            in_place: true,
            current_diff: None,
            commit_diffs: Vec::new(),
            commit_draft: String::new(),
            editing_commit: false,
            diff_scroll: ScrollHandle::new(),
        };
        state.reload_diff();
        Ok(state)
    }

    /// Re-read status, files, branches, commits, and active diff from `gix`.
    pub fn refresh(&mut self) -> Result<(), &'static str> {
        let prior = self
            .snapshot
            .files
            .get(self.selected_file)
            .map(|f| f.path.clone());
        self.snapshot =
            bd_git::inspect_full(&self.root, 40).map_err(|_| "Failed to refresh Git status")?;
        if let Some(prev) = prior
            && let Some(pos) = self.snapshot.files.iter().position(|f| f.path == prev)
        {
            self.selected_file = pos;
        } else {
            self.selected_file = self
                .selected_file
                .min(self.snapshot.files.len().saturating_sub(1));
        }
        self.reload_diff();
        Ok(())
    }

    /// Recompute the in-place `FileDiff` for the currently selected file or commit.
    pub fn reload_diff(&mut self) {
        if let Some(ci) = self.selected_commit {
            self.commit_diffs = self
                .snapshot
                .commits
                .get(ci)
                .and_then(|c| bd_git::diff_commit(&self.root, &c.id, 3).ok())
                .unwrap_or_default();
            return;
        }
        let Some(entry) = self.snapshot.files.get(self.selected_file) else {
            self.current_diff = None;
            return;
        };
        let path = entry.path.clone();
        let use_staged = if self.staged_diff {
            entry.staged.is_some()
        } else {
            entry.worktree.is_none() && entry.staged.is_some()
        };
        self.staged_diff = use_staged;
        self.current_diff = bd_git::diff_file(&self.root, &path, use_staged, 3).ok();
    }

    /// Build a bounded plain-text Git summary (branch, files, commits, active diff)
    /// for the local AI collaborator.
    pub fn context_summary(&self) -> String {
        let mut out = String::new();
        let branch = self.snapshot.status.branch.as_deref().unwrap_or("detached");
        out.push_str(&format!(
            "Branch: {branch} ({} staged, {} unstaged)\n",
            self.snapshot.status.staged, self.snapshot.status.worktree
        ));
        if !self.snapshot.files.is_empty() {
            out.push_str("Changed files:\n");
            for f in self.snapshot.files.iter().take(20) {
                let s = f.staged.map_or(' ', |k| k.code());
                let w = f.worktree.map_or(' ', |k| k.code());
                out.push_str(&format!("  [{s}{w}] {}\n", f.path));
            }
        }
        if !self.snapshot.commits.is_empty() {
            out.push_str("Recent commits:\n");
            for c in self.snapshot.commits.iter().take(5) {
                out.push_str(&format!("  {} {} ({})\n", c.short_id, c.summary, c.author));
            }
        }
        if let Some(diff) = &self.current_diff {
            out.push_str(&format!(
                "\nCurrently inspected diff: {} ({}, +{} -{})\n",
                diff.path,
                if self.staged_diff {
                    "staged"
                } else {
                    "unstaged"
                },
                diff.additions,
                diff.deletions
            ));
            if diff.binary {
                out.push_str("(binary file)\n");
            } else {
                for hunk in diff.hunks.iter().take(6) {
                    out.push_str(&format!(
                        "@@ -{},{} +{},{} @@\n",
                        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
                    ));
                    for line in hunk.to_unified_lines().iter().take(40) {
                        let prefix = match line.kind {
                            LineKind::Added => '+',
                            LineKind::Removed => '-',
                            LineKind::Context | LineKind::Modified => ' ',
                        };
                        let text: String = line.spans.iter().map(|s| s.text.as_str()).collect();
                        out.push(prefix);
                        out.push_str(&text);
                        out.push('\n');
                    }
                }
            }
        }
        out
    }
}

fn input(host: &mut Workspace, key: &Keystroke) -> Result<(), &'static str> {
    let Some(git) = &mut host.git_state else {
        return Ok(());
    };
    let name = key.key.as_str();
    if git.editing_commit {
        match name {
            "escape" => {
                git.editing_commit = false;
            }
            "enter" => {
                let msg = git.commit_draft.trim().to_owned();
                if msg.is_empty() {
                    return Err("Enter a commit message");
                }
                bd_git::commit(&git.root, &msg)
                    .map_err(|_| "Commit failed (stage changes and check git user)")?;
                git.commit_draft.clear();
                git.editing_commit = false;
                git.refresh()?;
            }
            "backspace" => {
                git.commit_draft.pop();
            }
            _ => {
                if let Some(ch) = &key.key_char
                    && !ch.chars().any(char::is_control)
                    && git.commit_draft.len() < 240
                {
                    git.commit_draft.push_str(ch);
                }
            }
        }
        return Ok(());
    }

    match name {
        "j" | "down" => {
            if !git.snapshot.files.is_empty() {
                git.selected_file = (git.selected_file + 1).min(git.snapshot.files.len() - 1);
                git.reload_diff();
            }
        }
        "k" | "up" => {
            if git.selected_file > 0 {
                git.selected_file -= 1;
                git.reload_diff();
            }
        }
        "d" => {
            git.in_place = !git.in_place;
        }
        "s" => {
            git.staged_diff = !git.staged_diff;
            git.reload_diff();
        }
        "r" => {
            git.refresh()?;
        }
        "c" => {
            if git.snapshot.status.staged == 0 {
                return Err("Stage at least one file before committing");
            }
            git.editing_commit = true;
        }
        "space" => {
            if let Some(entry) = git.snapshot.files.get(git.selected_file) {
                let path = entry.path.clone();
                if entry.worktree.is_some() {
                    bd_git::stage(&git.root, &path).map_err(|_| "Failed to stage file")?;
                } else {
                    bd_git::unstage(&git.root, &path).map_err(|_| "Failed to unstage file")?;
                }
                git.refresh()?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn styled_diff_line(line: &DiffLine) -> StyledText {
    let pal = palette();
    let mut text = String::new();
    let mut runs = Vec::new();
    for span in &line.spans {
        let start = text.len();
        text.push_str(&span.text);
        let style = match (line.kind, span.kind) {
            (LineKind::Added, _) => gpui::HighlightStyle {
                color: Some(pal.success),
                ..Default::default()
            },
            (LineKind::Removed, _) => gpui::HighlightStyle {
                color: Some(pal.error),
                ..Default::default()
            },
            (LineKind::Modified, SpanKind::Removed) => gpui::HighlightStyle {
                color: Some(pal.error),
                background_color: Some(pal.diff_removed_inline),
                strikethrough: Some(gpui::StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(pal.error),
                }),
                ..Default::default()
            },
            (LineKind::Modified, SpanKind::Inserted) => gpui::HighlightStyle {
                color: Some(pal.success),
                background_color: Some(pal.diff_added_inline),
                ..Default::default()
            },
            (_, SpanKind::Unchanged) => gpui::HighlightStyle {
                color: Some(pal.body),
                ..Default::default()
            },
            (_, SpanKind::Removed) => gpui::HighlightStyle {
                color: Some(pal.error),
                ..Default::default()
            },
            (_, SpanKind::Inserted) => gpui::HighlightStyle {
                color: Some(pal.success),
                ..Default::default()
            },
        };
        runs.push((start..text.len(), style));
    }
    if text.is_empty() {
        text.push(' ');
    }
    StyledText::new(text).with_highlights(runs)
}

fn render_git_sidebar(_host: &Workspace, git: &GitState, cx: &mut Context<Workspace>) -> Div {
    let branch_name = git
        .snapshot
        .status
        .branch
        .as_deref()
        .unwrap_or("detached")
        .to_owned();

    let mut files_list = div().flex().flex_col().gap_1();
    if git.snapshot.files.is_empty() {
        files_list = files_list.child(
            div()
                .text_size(px(12.))
                .text_color(color(Role::Muted))
                .py_2()
                .child("Working tree clean"),
        );
    } else {
        for (idx, entry) in git.snapshot.files.iter().enumerate() {
            let selected = idx == git.selected_file;
            let s_ch = entry.staged.map_or(' ', |k| k.code());
            let w_ch = entry.worktree.map_or(' ', |k| k.code());
            let status_code = format!("{s_ch}{w_ch}");
            let path_for_stage = entry.path.clone();
            let will_stage = entry.worktree.is_some();
            let badge_role = if entry.staged.is_some() {
                Role::Success
            } else if entry.worktree == Some(bd_git::ChangeKind::Untracked) {
                Role::Alert
            } else {
                Role::Changed
            };
            files_list = files_list.child(
                row()
                    .gap_1()
                    .rounded_md()
                    .px_2()
                    .py(px(4.))
                    .when(selected, |d| d.bg(color(Role::Focus)))
                    .when(!selected, |d| d.hover(|h| h.bg(color(Role::Hover))))
                    .child(
                        div()
                            .id(("git-file", idx))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_2()
                            .on_click(cx.listener(move |host, _, _, cx| {
                                host.git_select_file(idx, cx);
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .font_family("Noto Sans Mono")
                                    .text_size(px(11.))
                                    .text_color(color(badge_role))
                                    .child(status_code),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .text_color(color(Role::Body))
                                    .child(entry.path.clone()),
                            ),
                    )
                    .child(
                        div()
                            .id(("git-stage-btn", idx))
                            .role(gpui::Role::Button)
                            .cursor_pointer()
                            .flex_none()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded_sm()
                            .bg(color(Role::Raised))
                            .text_size(px(11.))
                            .text_color(color(if will_stage {
                                Role::Success
                            } else {
                                Role::Muted
                            }))
                            .hover(|d| d.bg(color(Role::Hover)))
                            .child(if will_stage { "+" } else { "−" })
                            .on_click(cx.listener(move |host, _, _, cx| {
                                host.git_toggle_stage(&path_for_stage, will_stage, cx);
                            })),
                    ),
            );
        }
    }

    let commit_card = card()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            row()
                .justify_between()
                .child(section_label("Commit"))
                .child(badge(
                    format!("{} staged", git.snapshot.status.staged),
                    git.snapshot.status.staged > 0,
                )),
        )
        .child(
            div()
                .id("git-commit-input")
                .cursor_text()
                .rounded_md()
                .border_1()
                .border_color(color(if git.editing_commit {
                    Role::Accent
                } else {
                    Role::Border
                }))
                .bg(color(Role::Raised))
                .px_2()
                .py(px(6.))
                .text_size(px(12.5))
                .text_color(color(if git.commit_draft.is_empty() {
                    Role::Muted
                } else {
                    Role::Body
                }))
                .on_click(cx.listener(|host, _, _, cx| {
                    if let Some(g) = &mut host.git_state {
                        g.editing_commit = true;
                        host.switch(View::Git, cx);
                    }
                }))
                .child(if git.commit_draft.is_empty() {
                    if git.editing_commit {
                        "Type commit message…".to_owned()
                    } else {
                        "Click or press c for message…".to_owned()
                    }
                } else if git.editing_commit {
                    format!("{}|", git.commit_draft)
                } else {
                    git.commit_draft.clone()
                }),
        )
        .child(
            row()
                .justify_between()
                .child(
                    button("git-stage-all", "Stage all", false)
                        .on_click(cx.listener(|host, _, _, cx| host.git_stage_all(true, cx))),
                )
                .child(
                    button("git-commit-btn", "Commit", git.snapshot.status.staged > 0)
                        .on_click(cx.listener(|host, _, _, cx| host.git_commit_now(cx))),
                ),
        );

    let mut branches = div().flex().flex_col().gap_1();
    for (idx, branch) in git.snapshot.branches.iter().take(12).enumerate() {
        let name = branch.name.clone();
        let current = branch.current;
        branches = branches.child(
            div()
                .id(("git-branch", idx))
                .cursor_pointer()
                .rounded_md()
                .px_2()
                .py(px(3.))
                .when(current, |d| d.bg(color(Role::Focus)))
                .when(!current, |d| d.hover(|h| h.bg(color(Role::Hover))))
                .text_size(px(12.5))
                .text_color(color(if current { Role::Accent } else { Role::Body }))
                .child(if current {
                    format!("* {}", branch.name)
                } else {
                    format!("  {}", branch.name)
                })
                .on_click(cx.listener(move |host, _, _, cx| {
                    if !current {
                        host.git_switch_branch(&name, cx);
                    }
                })),
        );
    }

    let mut commits = div().flex().flex_col().gap_1();
    for (ci, commit) in git.snapshot.commits.iter().take(12).enumerate() {
        let selected = git.selected_commit == Some(ci);
        commits = commits.child(
            div()
                .id(("git-commit-row", ci))
                .cursor_pointer()
                .rounded_md()
                .px_2()
                .py(px(3.))
                .when(selected, |d| d.bg(color(Role::Focus)))
                .when(!selected, |d| d.hover(|h| h.bg(color(Role::Hover))))
                .on_click(cx.listener(move |host, _, _, cx| {
                    host.git_select_commit(ci, cx);
                }))
                .child(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .flex_none()
                                .font_family("Noto Sans Mono")
                                .text_size(px(11.))
                                .text_color(color(Role::Accent))
                                .child(commit.short_id.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(color(Role::Body))
                                .child(commit.summary.clone()),
                        ),
                ),
        );
    }

    div()
        .w(px(286.))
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
                .child(
                    row()
                        .gap_2()
                        .child(div().text_size(px(14.)).child("Git"))
                        .child(badge(branch_name, true)),
                )
                .child(
                    button("git-refresh", "↻", false)
                        .on_click(cx.listener(|host, _, _, cx| host.git_refresh(cx))),
                ),
        )
        .child(
            div()
                .id("git-sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(section_label(format!(
                            "Changes ({})",
                            git.snapshot.files.len()
                        )))
                        .child(files_list),
                )
                .child(commit_card)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(section_label(format!(
                            "Branches ({})",
                            git.snapshot.branches.len()
                        )))
                        .child(branches),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(section_label(format!(
                            "Commits ({})",
                            git.snapshot.commits.len()
                        )))
                        .child(commits),
                ),
        )
}

fn render_diff_pane(git: &GitState, cx: &mut Context<Workspace>) -> Div {
    let header = match &git.current_diff {
        Some(diff) => {
            let open_path = git.root.join(&diff.path);
            row()
                .flex_none()
                .h(px(40.))
                .px_4()
                .justify_between()
                .bg(color(Role::Panel))
                .border_b_1()
                .border_color(color(Role::Border))
                .child(
                    row()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(color(Role::Body))
                                .truncate()
                                .child(diff.path.clone()),
                        )
                        .child(status_badge(format!("+{}", diff.additions), Role::Success))
                        .child(status_badge(format!("-{}", diff.deletions), Role::Error)),
                )
                .child(
                    row()
                        .gap_1()
                        .child(
                            pill(
                                "git-diff-mode",
                                if git.in_place { "In-Place" } else { "Unified" },
                                true,
                            )
                            .on_click(cx.listener(|host, _, _, cx| {
                                if let Some(g) = &mut host.git_state {
                                    g.in_place = !g.in_place;
                                }
                                cx.notify();
                            })),
                        )
                        .child(
                            pill(
                                "git-diff-stage",
                                if git.staged_diff {
                                    "Staged"
                                } else {
                                    "Unstaged"
                                },
                                git.staged_diff,
                            )
                            .on_click(cx.listener(|host, _, _, cx| {
                                if let Some(g) = &mut host.git_state {
                                    g.staged_diff = !g.staged_diff;
                                    g.reload_diff();
                                }
                                cx.notify();
                            })),
                        )
                        .child(button("git-open-editor", "Open in Editor", false).on_click(
                            cx.listener(move |host, _, _, cx| {
                                host.open_path(&open_path, false, cx);
                            }),
                        )),
                )
        }
        None => row()
            .flex_none()
            .h(px(40.))
            .px_4()
            .bg(color(Role::Panel))
            .border_b_1()
            .border_color(color(Role::Border))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(color(Role::Muted))
                    .child("Diff"),
            ),
    };

    let mut body = div()
        .id("git-diff-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&git.diff_scroll)
        .p_4()
        .flex()
        .flex_col()
        .gap(px(2.))
        .font_family("Noto Sans Mono")
        .text_size(px(13.))
        .line_height(px(21.));

    match &git.current_diff {
        None => {
            body = body.child(
                div()
                    .font_family("Noto Sans")
                    .text_color(color(Role::Muted))
                    .child("Select a changed file on the left to inspect its in-place diff."),
            );
        }
        Some(diff) if diff.binary => {
            body = body.child(
                div()
                    .font_family("Noto Sans")
                    .text_color(color(Role::Muted))
                    .child("Binary or oversized file (diff omitted)."),
            );
        }
        Some(diff) if diff.hunks.is_empty() => {
            body = body.child(
                div()
                    .font_family("Noto Sans")
                    .text_color(color(Role::Muted))
                    .child("No textual changes in this view."),
            );
        }
        Some(diff) => {
            let can_stage_hunk = !git.staged_diff && git.selected_commit.is_none();
            for (hunk_idx, hunk) in diff.hunks.iter().enumerate() {
                body = body.child(
                    row()
                        .mt_2()
                        .mb_1()
                        .px_2()
                        .py(px(2.))
                        .justify_between()
                        .rounded_sm()
                        .bg(color(Role::Raised))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(color(Role::Accent))
                                .child(format!(
                                    "@@ -{},{} +{},{} @@",
                                    hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
                                )),
                        )
                        .when(can_stage_hunk, |d| {
                            d.child(button("stage-hunk", "Stage hunk", false).on_click(
                                cx.listener(move |host, _, _, cx| {
                                    host.git_stage_hunk(hunk_idx, cx)
                                }),
                            ))
                        }),
                );
                let lines = if git.in_place {
                    hunk.lines.clone()
                } else {
                    hunk.to_unified_lines()
                };
                let pal = palette();
                for line in &lines {
                    let lineno = line
                        .new_line
                        .or(line.old_line)
                        .map_or_else(|| "    ".into(), |n| format!("{n:>4}"));
                    let (marker, marker_role, row_bg) = match line.kind {
                        LineKind::Context => (" ", Role::Gutter, None),
                        LineKind::Added => ("+", Role::Success, Some(pal.diff_added_bg)),
                        LineKind::Removed => ("-", Role::Error, Some(pal.diff_removed_bg)),
                        LineKind::Modified => ("~", Role::Changed, Some(pal.diff_modified_bg)),
                    };
                    body = body.child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .px_2()
                            .rounded_sm()
                            .when_some(row_bg, |d, bg| d.bg(bg))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(36.))
                                    .text_color(color(Role::Gutter))
                                    .child(lineno),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(12.))
                                    .text_color(color(marker_role))
                                    .child(marker),
                            )
                            .child(div().flex_1().min_w_0().child(styled_diff_line(line))),
                    );
                }
            }
        }
    }

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
}

fn render(host: &Workspace, _wide: bool, cx: &mut Context<Workspace>) -> Div {
    let (_, right) = host.widths();
    let main_area = if let Some(git) = &host.git_state {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(render_git_sidebar(host, git, cx))
            .child(render_diff_pane(git, cx))
    } else {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                card()
                    .p_6()
                    .max_w(px(460.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_size(px(18.)).child("No Git repository open"))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(color(Role::Muted))
                            .child("Open a trusted local Git worktree to inspect files, branches, commits, and in-place diffs."),
                    )
                    .child(
                        row().child(
                            button("open-git-repo", "Open Git worktree", true).on_click(
                                cx.listener(|host, _, _, cx| host.choose_git_repo(cx)),
                            ),
                        ),
                    ),
            )
    };

    div()
        .size_full()
        .flex()
        .when(!host.quiet, |d| d.child(host.rail(cx)))
        .child(main_area)
        .when(right > 0., |d| {
            d.child(host.grip(Panel::Right, cx)).child(
                div()
                    .w(px(right - 5.))
                    .flex_none()
                    .bg(color(Role::Panel))
                    .child(chat::thread(host, true, cx)),
            )
        })
}
