//! A space groups open activities and explicitly opened project folders.
//! The active tab lives on Workspace. Its slot is empty until another tab takes focus.
use crate::{activity::Session, plugins::View, surface::Viewport, workspace::Workspace};
use bd_gui::{Role, button, color, row};
use gpui::{Context, Div, PathPromptOptions, ScrollHandle, div, prelude::*, px};
use std::{
    fs, mem,
    path::{Path, PathBuf},
};

pub(crate) struct Tab {
    session: Session,
    saved: u64,
    code: Viewport,
    note: Viewport,
    scroll: ScrollHandle,
}

pub(crate) struct Space {
    tabs: Vec<Option<Tab>>,
    active: usize,
    folders: Vec<PathBuf>,
    project: Option<usize>,
    current: PathBuf,
    entries: Vec<(PathBuf, bool)>,
    strip: ScrollHandle,
    pub closing_tab: bool,
    pub prefer_left: bool,
    truncated: bool,
}
impl Default for Space {
    fn default() -> Self {
        Self {
            tabs: vec![None],
            active: 0,
            folders: vec![],
            project: None,
            current: PathBuf::new(),
            entries: vec![],
            strip: ScrollHandle::new(),
            closing_tab: false,
            prefer_left: true,
            truncated: false,
        }
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Space {
    pub fn tab_summaries(&self, active_session: &Session) -> Vec<(usize, String, usize, bool)> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let s = slot.as_ref().map_or(active_session, |t| &t.session);
                let count = s
                    .journal
                    .since(s.journal.floor())
                    .map_or(0, |events| events.len());
                (i, s.name().to_owned(), count, i == self.active)
            })
            .collect()
    }

    pub fn title(&self) -> String {
        self.project
            .map_or_else(|| "Local space".into(), |i| name(&self.folders[i]))
    }
    pub fn folder(&mut self, path: &Path, root: bool) -> Result<(), &'static str> {
        let path = std::path::absolute(path).map_err(|_| "Cannot resolve project folder")?;
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("Select a regular project folder");
        }
        let mut entries = Vec::new();
        let mut truncated = false;
        for (i, item) in fs::read_dir(&path)
            .map_err(|_| "Cannot read project folder")?
            .enumerate()
        {
            if i == 1024 {
                truncated = true;
                break;
            }
            let Ok(entry) = item else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if (!kind.is_dir() && !kind.is_file()) || entry.file_name() == ".git" {
                continue;
            }
            entries.push((entry.path(), kind.is_dir()));
        }
        entries.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        if root {
            let i = self
                .folders
                .iter()
                .position(|p| p == &path)
                .unwrap_or_else(|| {
                    self.folders.push(path.clone());
                    self.folders.len() - 1
                });
            self.project = Some(i);
        }
        self.truncated = truncated;
        self.current = path;
        self.entries = entries;
        Ok(())
    }
}

impl Workspace {
    pub fn choose_path(&mut self, folder: bool, cx: &mut Context<Self>) {
        if self.saving || self.closing {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let selected = paths.await;
            let _ = this.update(cx, |host, cx| {
                if host.closing || host.saving {
                    return;
                }
                match selected {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            host.open_path(path, folder, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => host.notice = Some("Open dialog unavailable"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_path(&mut self, path: &Path, folder: bool, cx: &mut Context<Self>) {
        if folder {
            self.switch(View::Editor, cx);
            self.notice = self.space.folder(path, true).err();
            if self.notice.is_none() {
                self.quiet = false;
                self.space.prefer_left = true;
                self.preferences.explorer = true;
                self.remember();
            }
        } else if !self.saving {
            let Ok(path) = std::path::absolute(path) else {
                self.notice = Some("Cannot resolve file path");
                cx.notify();
                return;
            };
            if let Some(index) = self.space.tabs.iter().position(|t| {
                let s = t.as_ref().map_or(&self.session, |t| &t.session);
                s.source.as_ref().is_some_and(|src| src.path == path)
            }) {
                self.activate_tab(index, cx);
                return;
            }
            match Session::import(&path) {
                Ok(mut session) => {
                    if let Some(st) = &self.store {
                        let path_str = path.to_string_lossy();
                        if let Some(matched) = self
                            .saved_activities
                            .iter()
                            .find(|a| a.document_path.as_deref() == Some(path_str.as_ref()))
                            && let Ok(Some(record)) = st.load(matched.activity)
                        {
                            let _ = session.restore_activity(&record);
                        } else if let Ok(id) = st.allocate_activity() {
                            session.activity_id = id;
                        }
                    }
                    let i = self.space.tabs.len();
                    self.space.tabs.push(Some(Tab {
                        session,
                        saved: 0,
                        code: Default::default(),
                        note: Default::default(),
                        scroll: ScrollHandle::new(),
                    }));
                    self.activate_tab(i, cx);
                }
                Err(e) => self.notice = Some(e),
            }
        }
        cx.notify();
    }

    pub fn switch_to_tab(&mut self, i: usize, stay_in_chat: bool, cx: &mut Context<Self>) {
        if i >= self.space.tabs.len() {
            return;
        }
        let target_view = if stay_in_chat {
            View::Chat
        } else {
            View::Editor
        };
        if i == self.space.active {
            self.switch(target_view, cx);
            return;
        }
        self.activate_tab(i, cx);
        self.switch(target_view, cx);
    }

    fn activate_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.switch(View::Editor, cx);
        let Some(mut tab) = self.space.tabs[i].take() else {
            return;
        };
        mem::swap(&mut self.session, &mut tab.session);
        mem::swap(&mut self.saved, &mut tab.saved);
        mem::swap(&mut self.code, &mut tab.code);
        mem::swap(&mut self.note, &mut tab.note);
        mem::swap(&mut self.chat_scroll, &mut tab.scroll);
        self.space.tabs[self.space.active] = Some(tab);
        self.space.active = i;
        self.space.strip.scroll_to_item(i);
        self.reset_keys();
    }

    pub fn next_tab(&mut self, back: bool, cx: &mut Context<Self>) {
        let n = self.space.tabs.len();
        self.activate_tab((self.space.active + if back { n - 1 } else { 1 }) % n, cx);
    }

    pub fn close_tab(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.space.tabs.len() == 1 {
            if self.can_close(cx) {
                cx.quit();
            }
            return;
        }
        if self.dirty() || self.session.has_notes() || self.composition.is_some() {
            self.closing = true;
            self.space.closing_tab = true;
            cx.notify();
        } else {
            self.discard_tab(cx);
        }
    }

    pub fn discard_tab(&mut self, cx: &mut Context<Self>) {
        self.closing = false;
        if !self.space.closing_tab && self.space.tabs.len() == 1 {
            cx.quit();
            return;
        }
        let i = self.space.active;
        let next = if i == 0 { 1 } else { i - 1 };
        self.activate_tab(next, cx);
        self.space.tabs.remove(i);
        if next > i {
            self.space.active -= 1;
        }
        self.space.closing_tab = false;
        self.space.strip.scroll_to_item(self.space.active);
    }

    pub fn confirm_discard(&mut self, cx: &mut Context<Self>) {
        if self.space.closing_tab {
            self.discard_tab(cx);
        } else {
            cx.quit();
        }
    }

    pub fn parked_dirty(&self) -> bool {
        self.space
            .tabs
            .iter()
            .flatten()
            .any(|t| t.saved != t.session.snapshot().revision() || t.session.has_notes())
    }

    pub fn tabs(&self, cx: &mut Context<Self>) -> Div {
        let strip = row()
            .id("tabs")
            .gap_0()
            .overflow_x_scroll()
            .track_scroll(&self.space.strip)
            .min_w_0()
            .flex_1()
            .children(self.space.tabs.iter().enumerate().map(|(i, t)| {
                let active = t.is_none();
                let session = t.as_ref().map_or(&self.session, |t| &t.session);
                let dirty = t
                    .as_ref()
                    .map_or(self.dirty(), |t| t.saved != session.snapshot().revision());
                let label = session.name().to_owned();
                row()
                    .id(("tab", i))
                    .role(gpui::Role::Tab)
                    .aria_selected(active)
                    .aria_label(label.clone())
                    .h(px(35.))
                    .flex_none()
                    .px_3()
                    .gap_2()
                    .cursor_pointer()
                    .border_b_1()
                    .border_color(color(if active { Role::Accent } else { Role::Panel }))
                    .text_color(color(if active { Role::Body } else { Role::Muted }))
                    .hover(|s| s.bg(color(Role::Raised)))
                    .child(div().max_w(px(150.)).truncate().child(label))
                    .when(dirty, |r| {
                        r.child(div().text_color(color(Role::Changed)).child("•"))
                    })
                    .on_click(cx.listener(move |host, _, _, cx| host.activate_tab(i, cx)))
            }));
        let selected = !self.session.selection.range().is_empty();
        row()
            .flex_none()
            .h(px(36.))
            .pr_2()
            .gap_1()
            .border_b_1()
            .border_color(color(Role::Border))
            .text_size(px(13.))
            .child(strip)
            .child(
                crate::chrome::icon("close-tab", "Close tab   Ctrl W", false)
                    .on_click(cx.listener(|host, _, _, cx| host.close_tab(cx))),
            )
            .child(
                crate::chrome::icon("open", "Open file   Ctrl O", false)
                    .on_click(cx.listener(|host, _, _, cx| host.choose_path(false, cx))),
            )
            .child(
                crate::chrome::icon("discuss", "Discuss selection   Ctrl L", selected)
                    .on_click(cx.listener(|host, _, _, cx| host.discuss(cx))),
            )
    }

    pub fn explorer(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("projects")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px_2()
            .text_size(px(13.));
        for (i, folder) in self.space.folders.iter().enumerate() {
            let path = folder.clone();
            list = list.child(
                div()
                    .id(("folder", i))
                    .truncate()
                    .py_1()
                    .cursor_pointer()
                    .text_color(color(Role::Accent))
                    .child(format!(
                        "{}  {}",
                        if self.space.project == Some(i) {
                            "▾"
                        } else {
                            "▸"
                        },
                        name(folder)
                    ))
                    .on_click(cx.listener(move |host, _, _, cx| host.open_path(&path, true, cx))),
            );
            if self.space.project != Some(i) {
                continue;
            }
            if self.space.current != *folder
                && let Some(parent) = self.space.current.parent()
            {
                let up = parent.to_owned();
                list = list.child(
                    div()
                        .id("up")
                        .truncate()
                        .cursor_pointer()
                        .child(format!("↑   {}", name(&self.space.current)))
                        .on_click(cx.listener(move |host, _, _, cx| {
                            host.notice = host.space.folder(&up, false).err();
                            cx.notify();
                        })),
                );
            }
            for (j, (path, dir)) in self.space.entries.iter().enumerate() {
                let path = path.clone();
                let folder = *dir;
                let active = self.session.source.as_ref().is_some_and(|s| s.path == path);
                list = list.child(
                    div()
                        .id(("file", j))
                        .pl_3()
                        .rounded_sm()
                        .cursor_pointer()
                        .truncate()
                        .when(active, |d| d.bg(color(Role::Focus)))
                        .hover(|d| d.bg(color(Role::Hover)))
                        .child(format!(
                            "{} {}",
                            if folder { "›" } else { " " },
                            name(&path)
                        ))
                        .on_click(cx.listener(move |host, _, _, cx| {
                            if folder {
                                host.notice = host.space.folder(&path, false).err();
                                cx.notify();
                            } else {
                                host.open_path(&path, false, cx);
                            }
                        })),
                );
            }
            if self.space.truncated {
                list = list.child(
                    div()
                        .text_color(color(Role::Muted))
                        .child("First 1,024 entries only"),
                );
            }
        }
        if self.space.folders.is_empty() {
            list = list.child(
                button("project", "Open folder…", false)
                    .on_click(cx.listener(|host, _, _, cx| host.choose_path(true, cx))),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(Role::Panel))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .px_3()
                    .h(px(36.))
                    .text_size(px(13.))
                    .child("Projects")
                    .child(
                        crate::chrome::icon(
                            "open-folder",
                            "Add project folder   Ctrl Shift O",
                            false,
                        )
                        .on_click(cx.listener(|host, _, _, cx| host.choose_path(true, cx))),
                    ),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_project_entries_match_open_draft_paths() {
        let folder = tempfile::tempdir_in(".").unwrap();
        let relative = Path::new(folder.path().file_name().unwrap());
        let path = relative.join("draft.txt");
        fs::write(&path, "A draft").unwrap();
        let draft = Session::import(&path).unwrap();
        let mut space = Space::default();
        space.folder(relative, true).unwrap();
        assert_eq!(space.entries, vec![(draft.source.unwrap().path, false)]);
    }

    #[test]
    fn navigation_lists_one_level_and_skips_links_and_git_metadata() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir(root.join("dir")).unwrap();
        fs::write(root.join("dir/child"), "nested").unwrap();
        fs::write(root.join("draft"), "hello").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("dir"), root.join("link")).unwrap();
        let mut space = Space::default();
        space.folder(root, true).unwrap();
        assert_eq!(
            space.entries,
            vec![(root.join("dir"), true), (root.join("draft"), false)]
        );
        space.folder(&root.join("dir"), false).unwrap();
        assert_eq!(space.entries, vec![(root.join("dir/child"), false)]);
        assert_eq!(space.folders, [root]);
    }
}
