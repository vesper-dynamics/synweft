//! Trusted application host. The current activity outlives individual views.
use crate::{
    activity::Session,
    plugins::{View, views},
};
use crate::{chrome::Panel, settings::Settings};
use bd_editor::document::bindings::Bindings;
use bd_gui::{Role, color};
use gpui::{App, Context, FocusHandle, KeyDownEvent, ScrollHandle, Window, div, prelude::*, px};
use std::path::Path;

/// Open a temporary local sample, optionally inspecting a trusted Git root once.
pub fn run(root: Option<&Path>) -> Result<(), &'static str> {
    run_space(None, None, root)
}

/// Open a bounded UTF-8 draft from a trusted local path, with an optional Git root.
/// The original file is never a save target.
pub fn run_file(path: &Path, root: Option<&Path>) -> Result<(), &'static str> {
    run_space(None, Some(path), root)
}

/// Start a space with independently authorized project, text and Git paths.
/// Only immediate children of the project folder are listed on startup.
pub fn run_space(
    project: Option<&Path>,
    path: Option<&Path>,
    root: Option<&Path>,
) -> Result<(), &'static str> {
    let session = if let Some(path) = path {
        Session::import(path)?
    } else {
        Session::sample()?
    };
    let mut space = crate::space::Space::default();
    let show_project = project.is_some();
    if let Some(project) = project {
        let path = std::path::absolute(project).map_err(|_| "Invalid project folder")?;
        space.folder(&path, true)?;
    }
    let git_state = if let Some(root) = root {
        Some(crate::plugins::git::GitState::open(root)?)
    } else if let Some(project) = project {
        crate::plugins::git::GitState::open(project).ok()
    } else {
        None
    };
    let opened = std::rc::Rc::new(std::cell::Cell::new(false));
    let success = opened.clone();
    bd_gui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let result = cx.open_window(bd_gui::client_window(cx), move |window, cx| {
            window.set_window_title(&format!("Synweft · {}", session.name()));
            let app = Workspace::open(session, git_state, window, cx);
            app.update(cx, |host, _| {
                host.space = space;
                if show_project {
                    host.preferences.explorer = true;
                }
            });
            app
        });
        cx.spawn(async move |cx| match result.await {
            Ok(_) => {
                success.set(true);
                cx.update(|cx| cx.activate(true));
            }
            Err(error) => {
                eprintln!("Cannot open Synweft: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    opened.get().then_some(()).ok_or("Window failed to open")
}

pub(crate) struct Workspace {
    pub focus: FocusHandle,
    pub session: Session,
    pub git_state: Option<crate::plugins::git::GitState>,
    pub view: View,
    pub dock_page: View,
    pub notice: Option<&'static str>,
    pub chat_scroll: ScrollHandle,
    pub preview_scroll: ScrollHandle,
    pub last_preview_block: Option<usize>,
    pub chat_t: f32,
    transition_from: f32,
    transition_target: f32,
    transition_started: Option<std::time::Instant>,
    pub store: Option<bd_collaboration::Store>,
    pub saved_activities: Vec<bd_collaboration::ActivitySummary>,
    pub local_port: u16,
    pub local_models: Vec<String>,
    pub streaming_reply: Option<String>,
    stream_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub model_status: Option<String>,
    pub code: crate::surface::Viewport,
    pub note: crate::surface::Viewport,
    pub composition: Option<crate::input::Composition>,
    pub dragging: bool,
    pub space: crate::space::Space,
    pub preferences: Settings,
    pub previous: Settings,
    pub bindings: Bindings,
    pub register: String,
    title: String,
    pub width: f32,
    pub height: f32,
    pub quiet: bool,
    pub git_panel: bool,
    pub drag_panel: Option<Panel>,
    pub saved: u64,
    pub saving: bool,
    pub save_conflict: Option<String>,
    pub inspect_context: bool,
    pub closing: bool,
    pub menu: crate::plugins::menu::Menu,
}

impl Workspace {
    fn open(
        session: Session,
        git_state: Option<crate::plugins::git::GitState>,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Entity<Self> {
        let entity = cx.new(|cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            let local_port = crate::model::LocalEndpoint::default_port();
            let mut preferences = Settings::load().unwrap_or_default();
            bd_gui::set_theme(preferences.desktop_theme());
            if let Some(env_model) = crate::model::LocalEndpoint::env_model() {
                preferences.model = env_model;
            }
            let store = dirs::data_local_dir()
                .map(|dir| dir.join("synweft/store"))
                .and_then(|path| bd_collaboration::Store::open(path).ok());
            let saved_activities = store
                .as_ref()
                .and_then(|s| s.list().ok())
                .unwrap_or_default();
            let mut session = session;
            if let Some(src) = &session.source
                && let Some(st) = &store
            {
                let path_str = src.path.to_string_lossy();
                if let Some(matched) = saved_activities
                    .iter()
                    .find(|a| a.document_path.as_deref() == Some(path_str.as_ref()))
                    && let Ok(Some(record)) = st.load(matched.activity)
                {
                    let _ = session.restore_activity(&record);
                } else if let Ok(id) = st.allocate_activity() {
                    session.activity_id = id;
                }
            }
            let mut host = Workspace {
                focus,
                session,
                git_state,
                view: View::Editor,
                dock_page: View::Editor,
                notice: None,
                chat_scroll: ScrollHandle::new(),
                preview_scroll: ScrollHandle::new(),
                last_preview_block: None,
                chat_t: 0.0,
                transition_from: 0.0,
                transition_target: 0.0,
                transition_started: None,
                store,
                saved_activities,
                local_port,
                local_models: Vec::new(),
                streaming_reply: None,
                stream_cancel: None,
                model_status: None,
                code: Default::default(),
                note: Default::default(),
                composition: None,
                dragging: false,
                space: Default::default(),
                bindings: Bindings::new(preferences.keymap()),
                register: String::new(),
                previous: preferences.clone(),
                preferences,
                title: String::new(),
                width: 1040.,
                height: 680.,
                quiet: false,
                git_panel: false,
                drag_panel: None,
                saved: 0,
                saving: false,
                save_conflict: None,
                inspect_context: false,
                closing: false,
                menu: crate::plugins::menu::Menu::new(View::Editor),
            };
            host.refresh_local_models(cx);
            host
        });
        let handle = entity.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            handle
                .update(cx, |host, cx| host.can_close(cx))
                .unwrap_or(true)
        });
        entity
    }
    pub fn save_active(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.saving || self.closing {
            return;
        }
        if self.composition.is_some() {
            self.notice = Some("Finish composing before saving");
            cx.notify();
            return;
        }
        let Some(mut src) = self.session.source.take() else {
            self.save_copy(cx);
            return;
        };
        let snap = self.session.snapshot();
        let revision = snap.revision();
        let text = snap.read(0..snap.bytes()).unwrap_or_default();
        match crate::files::save_in_place(&mut src, &text, force) {
            Ok(crate::files::SaveOutcome::Saved) => {
                self.session.source = Some(src);
                self.saved = revision;
                self.save_conflict = None;
                self.notice = Some("Saved");
                self.persist_active();
                if let Some(g) = &mut self.git_state {
                    let _ = g.refresh();
                }
            }
            Ok(crate::files::SaveOutcome::Conflict { disk_text }) => {
                self.session.source = Some(src);
                self.save_conflict = Some(disk_text);
                self.notice = Some("File changed on disk · Review conflict");
            }
            Err(err) => {
                self.session.source = Some(src);
                self.notice = Some(err);
            }
        }
        cx.notify();
    }

    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.session.source.as_ref().map(|s| s.path.clone()) else {
            return;
        };
        match Session::import(&path) {
            Ok(mut fresh) => {
                fresh.activity_id = self.session.activity_id;
                fresh.journal = self.session.journal.clone();
                fresh.window = self.session.window.clone();
                fresh.composer = self.session.composer.clone();
                self.session = fresh;
                self.saved = self.session.snapshot().revision();
                self.save_conflict = None;
                self.notice = Some("Reloaded from disk");
            }
            Err(err) => self.notice = Some(err),
        }
        cx.notify();
    }

    pub fn open_saved_activity(
        &mut self,
        activity: bd_collaboration::Activity,
        cx: &mut Context<Self>,
    ) {
        let Some(record) = self
            .store
            .as_ref()
            .and_then(|s| s.load(activity).ok().flatten())
        else {
            self.notice = Some("Saved activity unavailable");
            cx.notify();
            return;
        };
        if let Some(path_str) = &record.document_path {
            let path = std::path::PathBuf::from(path_str);
            if path.is_file() {
                self.open_path(&path, false, cx);
            }
        }
        if let Err(err) = self.session.restore_activity(&record) {
            self.notice = Some(err);
        } else {
            self.notice = Some("Restored saved activity");
        }
        cx.notify();
    }

    pub fn merge_saved_window(
        &mut self,
        activity: bd_collaboration::Activity,
        cx: &mut Context<Self>,
    ) {
        let Some(record) = self
            .store
            .as_ref()
            .and_then(|s| s.load(activity).ok().flatten())
        else {
            self.notice = Some("Cannot load saved window");
            cx.notify();
            return;
        };
        self.session.window.merge_cross_activity(&record.window);
        self.persist_active();
        self.notice = Some("Merged findings into active context window");
        cx.notify();
    }

    /// Assemble a preview of the exact evidence packet the next local model turn receives.
    pub fn context_packet_preview(&self) -> (usize, usize, String) {
        let doc_text = self.field_text(View::Editor);
        let revolving_labels: Vec<String> = self
            .session
            .window
            .active()
            .into_iter()
            .map(|item| item.label.clone())
            .collect();
        let active_view = match self.view {
            View::Git => "Git",
            View::Dock if self.dock_page == View::Git => "Git",
            View::Chat => "Chat",
            _ => "Editor",
        };
        let selected = {
            let r = self.session.selection.range();
            if !r.is_empty() {
                self.session.snapshot().read(r)
            } else {
                None
            }
        };
        let git_context = self.git_state.as_ref().map(|g| g.context_summary());
        let prompt = crate::model::build_system_prompt(
            active_view,
            self.session.name(),
            &doc_text,
            selected.as_deref(),
            &self.preferences.context_scope,
            &revolving_labels,
            git_context.as_deref(),
        );
        let turns = self
            .session
            .journal
            .since(self.session.journal.floor())
            .map_or(0, |e| e.len().min(12));
        (prompt.len(), turns, prompt)
    }

    pub fn reset_keys(&mut self) {
        self.bindings = Bindings::new(self.preferences.keymap());
    }

    pub fn show_preview(&self) -> bool {
        self.preferences.preview && crate::markdown::is_markdown(self.session.name())
    }

    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.preferences.preview = !self.preferences.preview;
        self.last_preview_block = None;
        self.remember();
        cx.notify();
    }

    pub fn sync_preview_from_editor(&mut self) {
        if !self.show_preview() {
            return;
        }
        let max_y = f32::from(self.preview_scroll.max_offset().y);
        if max_y <= 0.0 {
            return;
        }
        let text = self.field_text(View::Editor);
        let blocks = crate::markdown::parse(&text);
        let top_byte = self.code.top_byte_offset();
        let frac = crate::markdown::source_byte_to_preview_fraction(&blocks, top_byte);
        self.preview_scroll
            .set_offset(gpui::point(px(0.), px(-(max_y * frac))));
    }

    pub fn sync_editor_from_preview(&mut self) {
        if !self.show_preview() {
            return;
        }
        let max_y = f32::from(self.preview_scroll.max_offset().y);
        if max_y <= 0.0 {
            return;
        }
        let cur_y = -f32::from(self.preview_scroll.offset().y);
        let frac = (cur_y / max_y).clamp(0.0, 1.0);
        let text = self.field_text(View::Editor);
        let blocks = crate::markdown::parse(&text);
        let byte = crate::markdown::preview_fraction_to_source_byte(&blocks, frac);
        self.code.scroll_to_byte(byte);
    }

    pub fn jump_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        let snap = self.session.snapshot();
        let at = snap.snap(offset.min(snap.bytes()), bd_editor::Bias::Left);
        self.switch(View::Editor, cx);
        self.session.selection = bd_editor::document::Selection::at(at);
        self.code.follow = true;
        cx.notify();
    }

    pub fn persist_active(&mut self) {
        if self.session.source.is_none() {
            return;
        }
        if let Some(store) = &self.store
            && self.session.persist(store).is_ok()
            && let Ok(list) = store.list()
        {
            self.saved_activities = list;
        }
    }

    pub fn refresh_local_models(&mut self, cx: &mut Context<Self>) {
        let port = self.local_port;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::model::discover_models(port));
        });
        cx.spawn(async move |this, cx| {
            loop {
                match rx.try_recv() {
                    Ok(Ok(models)) => {
                        let _ = this.update(cx, |host, cx| {
                            host.local_models = models;
                            host.model_status = None;
                            if host.preferences.model == "Local (offline)"
                                && let Some(first) = host.local_models.first()
                            {
                                host.preferences.model = first.clone();
                            }
                            cx.notify();
                        });
                        break;
                    }
                    Ok(Err(_)) => {
                        let _ = this.update(cx, |host, cx| {
                            host.local_models.clear();
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(60))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        })
        .detach();
    }

    pub fn cancel_stream(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.stream_cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(partial) = self.streaming_reply.take()
            && !partial.trim().is_empty()
        {
            let _ = self.session.append_assistant_reply(&partial);
            self.persist_active();
        }
        cx.notify();
    }

    pub fn submit_note(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let selected_text = {
            let range = self.session.selection.range();
            if !range.is_empty() {
                self.session.snapshot().read(range)
            } else {
                None
            }
        };
        self.post()?;
        if self.preferences.model != "Local (offline)" {
            self.start_local_reply(selected_text, cx);
        }
        Ok(())
    }

    fn start_local_reply(&mut self, selected_text: Option<String>, cx: &mut Context<Self>) {
        if self.streaming_reply.is_some() {
            self.cancel_stream(cx);
        }
        let doc_text = self.field_text(View::Editor);
        let revolving_labels: Vec<String> = self
            .session
            .window
            .active()
            .into_iter()
            .map(|item| item.label.clone())
            .collect();
        let active_view = match self.view {
            View::Git => "Git",
            View::Dock if self.dock_page == View::Git => "Git",
            View::Chat => "Chat",
            _ => "Editor",
        };
        let git_context = self.git_state.as_ref().map(|g| g.context_summary());
        let system = crate::model::build_system_prompt(
            active_view,
            self.session.name(),
            &doc_text,
            selected_text.as_deref(),
            &self.preferences.context_scope,
            &revolving_labels,
            git_context.as_deref(),
        );
        let mut messages = vec![crate::model::ChatMessage {
            role: "system",
            content: system,
        }];
        let events = self
            .session
            .journal
            .since(self.session.journal.floor())
            .unwrap_or_default();
        let start = events.len().saturating_sub(12);
        for event in &events[start..] {
            if let bd_collaboration::Contribution::Message { text, target } = &event.content {
                let role = match event.author {
                    bd_collaboration::Participant::Person(_) => "user",
                    bd_collaboration::Participant::Agent(_) => "assistant",
                };
                let content = if let Some(id) = target.filter(|id| *id > 1)
                    && let Some(ref_label) = self.session.reference(id)
                {
                    format!("[Passage {ref_label}]\n{text}")
                } else {
                    text.clone()
                };
                messages.push(crate::model::ChatMessage { role, content });
            }
        }

        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let endpoint = crate::model::LocalEndpoint {
            port: self.local_port,
            model: self.preferences.model.clone(),
        };
        let rx = crate::model::spawn_stream(endpoint, messages, cancel.clone());
        self.stream_cancel = Some(cancel);
        self.streaming_reply = Some(String::new());
        self.model_status = None;
        self.chat_scroll.scroll_to_bottom();
        cx.notify();

        cx.spawn(async move |this, cx| {
            loop {
                let mut finished = false;
                let mut got_any = false;
                while let Ok(ev) = rx.try_recv() {
                    got_any = true;
                    match ev {
                        crate::model::StreamEvent::Delta(chunk) => {
                            let _ = this.update(cx, |host, cx| {
                                if let Some(buf) = &mut host.streaming_reply {
                                    buf.push_str(&chunk);
                                    host.chat_scroll.scroll_to_bottom();
                                    cx.notify();
                                }
                            });
                        }
                        crate::model::StreamEvent::Done => {
                            let _ = this.update(cx, |host, cx| {
                                host.stream_cancel = None;
                                if let Some(reply) = host.streaming_reply.take() {
                                    if let Err(err) = host.session.append_assistant_reply(&reply) {
                                        host.notice = Some(err);
                                    } else {
                                        host.persist_active();
                                    }
                                }
                                host.chat_scroll.scroll_to_bottom();
                                cx.notify();
                            });
                            finished = true;
                            break;
                        }
                        crate::model::StreamEvent::Error(err) => {
                            let _ = this.update(cx, |host, cx| {
                                host.stream_cancel = None;
                                host.streaming_reply = None;
                                host.model_status = Some(err);
                                cx.notify();
                            });
                            finished = true;
                            break;
                        }
                    }
                }
                if finished {
                    break;
                }
                if !got_any {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(25))
                        .await;
                }
            }
        })
        .detach();
    }

    pub fn cycle_agent_setting(&mut self, field: &'static str, cx: &mut Context<Self>) {
        let next = |current: &str, choices: &[&str]| -> String {
            let idx = choices.iter().position(|c| *c == current).unwrap_or(0);
            choices[(idx + 1) % choices.len()].to_owned()
        };
        match field {
            "model" => {
                if self.local_models.is_empty() {
                    self.refresh_local_models(cx);
                    self.preferences.model = "Local (offline)".into();
                    self.model_status = Some(format!(
                        "Scanning 127.0.0.1:{} for local models…",
                        self.local_port
                    ));
                } else {
                    let mut choices = vec!["Local (offline)".to_owned()];
                    choices.extend(self.local_models.iter().cloned());
                    let idx = choices
                        .iter()
                        .position(|c| c == &self.preferences.model)
                        .unwrap_or(0);
                    self.preferences.model = choices[(idx + 1) % choices.len()].clone();
                    self.model_status = None;
                }
            }
            "context" => {
                self.preferences.context_scope = next(
                    &self.preferences.context_scope,
                    &["Active draft", "Workspace (synweft)", "Selection only"],
                );
            }
            "tools" => {
                self.preferences.tools_mode = next(
                    &self.preferences.tools_mode,
                    &["Read · Diff · Git", "Read only", "Disabled"],
                );
            }
            "permission" => {
                self.preferences.permission = next(
                    &self.preferences.permission,
                    &["Review before apply", "Ask every action", "Read only"],
                );
            }
            "voice" => {
                self.preferences.voice_mode = next(
                    &self.preferences.voice_mode,
                    &["Push to talk (ready)", "Muted", "Continuous (planned)"],
                );
            }
            "theme" => {
                self.preferences.theme =
                    next(&self.preferences.theme, &["Vesper", "Obsidian", "Dawn"]);
                bd_gui::set_theme(self.preferences.desktop_theme());
            }
            _ => return,
        }
        self.remember();
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.cycle_agent_setting("theme", cx);
    }

    pub fn trigger_voice(&mut self, cx: &mut Context<Self>) {
        let _ = self.session.discuss();
        self.notice = Some("Voice anchor captured · Connect a speech backend to dictate");
        cx.notify();
    }

    pub fn git_refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            self.notice = g.refresh().err();
        }
        cx.notify();
    }

    pub fn git_select_file(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            g.selected_commit = None;
            g.selected_file = idx.min(g.snapshot.files.len().saturating_sub(1));
            g.reload_diff();
            if let Some(diff) = &g.current_diff {
                let path = diff.path.clone();
                self.session.window.include(
                    format!("git:{path}"),
                    bd_collaboration::EntityRef::External(format!("git:diff:{path}")),
                    format!("Git diff · {path}"),
                    false,
                    85,
                );
            }
        }
        cx.notify();
    }

    pub fn git_select_commit(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            g.selected_commit = Some(idx.min(g.snapshot.commits.len().saturating_sub(1)));
            g.reload_diff();
            if let Some(first) = g.commit_diffs.first().cloned() {
                g.current_diff = Some(first);
            }
            if let Some(c) = g.snapshot.commits.get(idx) {
                self.session.window.include(
                    format!("commit:{}", c.short_id),
                    bd_collaboration::EntityRef::External(format!("git:commit:{}", c.id)),
                    format!("Commit {} · {}", c.short_id, c.summary),
                    false,
                    85,
                );
            }
        }
        cx.notify();
    }

    pub fn git_stage_hunk(&mut self, hunk_idx: usize, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state
            && let Some(diff) = g.current_diff.clone()
        {
            match bd_git::stage_hunk(&g.root, &diff, hunk_idx) {
                Ok(()) => {
                    self.notice = g.refresh().err().or(Some("Hunk staged"));
                }
                Err(bd_git::Error::Stale) => {
                    let _ = g.refresh();
                    self.notice = Some("File changed on disk while reviewing · Diff refreshed");
                }
                Err(_) => {
                    self.notice = Some("Could not stage hunk");
                }
            }
        }
        cx.notify();
    }

    pub fn git_toggle_stage(&mut self, path: &str, stage: bool, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            let res = if stage {
                bd_git::stage(&g.root, path)
            } else {
                bd_git::unstage(&g.root, path)
            };
            self.notice = match res {
                Ok(()) => g.refresh().err(),
                Err(_) => Some("Failed to update Git index"),
            };
        }
        cx.notify();
    }

    pub fn git_stage_all(&mut self, stage: bool, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            let res = if stage {
                bd_git::stage_all(&g.root)
            } else {
                bd_git::unstage_all(&g.root)
            };
            self.notice = match res {
                Ok(()) => g.refresh().err(),
                Err(_) => Some("Failed to update Git index"),
            };
        }
        cx.notify();
    }

    pub fn git_commit_now(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            let msg = g.commit_draft.trim().to_owned();
            if msg.is_empty() {
                g.editing_commit = true;
                self.notice = Some("Enter a commit message");
            } else {
                match bd_git::commit(&g.root, &msg) {
                    Ok(()) => {
                        g.commit_draft.clear();
                        g.editing_commit = false;
                        self.notice = g.refresh().err();
                    }
                    Err(_) => {
                        self.notice = Some("Commit failed (stage changes and check git user)");
                    }
                }
            }
        }
        cx.notify();
    }

    pub fn git_switch_branch(&mut self, branch: &str, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.git_state {
            self.notice = match bd_git::switch_branch(&g.root, branch) {
                Ok(()) => g.refresh().err(),
                Err(_) => Some("Cannot switch branch"),
            };
        }
        cx.notify();
    }

    pub fn choose_git_repo(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(selected))) = paths.await
                && let Some(path) = selected.first()
            {
                let _ = this.update(cx, |host, cx| {
                    match crate::plugins::git::GitState::open(path) {
                        Ok(state) => {
                            host.git_state = Some(state);
                            host.notice = None;
                        }
                        Err(e) => host.notice = Some(e),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn switch(&mut self, view: View, cx: &mut Context<Self>) {
        self.dragging = false;
        self.composition = None;
        if view == View::Menu {
            if self.view == View::Menu {
                self.view = self.menu.origin;
            } else {
                self.menu = crate::plugins::menu::Menu::new(self.view);
                self.view = view;
            }
        } else {
            if matches!(view, View::Editor | View::Git) {
                self.dock_page = view;
            }
            if view == View::Git
                && let Some(g) = &mut self.git_state
            {
                let _ = g.refresh();
            }
            self.view = view;
        }
        match self.view {
            View::Chat if (self.transition_target - 1.0).abs() > f32::EPSILON => {
                self.transition_from = self.chat_t;
                self.transition_target = 1.0;
                self.transition_started = Some(std::time::Instant::now());
            }
            View::Editor | View::Dock if self.transition_target.abs() > f32::EPSILON => {
                self.transition_from = self.chat_t;
                self.transition_target = 0.0;
                self.transition_started = Some(std::time::Instant::now());
            }
            _ => {}
        }
        self.notice = None;
        cx.notify();
    }

    pub fn discuss(&mut self, cx: &mut Context<Self>) {
        match self.session.discuss() {
            Ok(()) => self.switch(
                if self.widths().1 > 0. {
                    View::Dock
                } else {
                    View::Chat
                },
                cx,
            ),
            Err(error) => {
                self.notice = Some(error);
                cx.notify();
            }
        }
    }

    pub fn jump(&mut self, id: u64, cx: &mut Context<Self>) {
        if id == 1 && self.session.source.is_some() {
            self.switch(View::Editor, cx);
            return;
        }
        if let Some(range) = self.session.location(id) {
            self.switch(View::Editor, cx);
            self.session.selection = bd_editor::document::Selection {
                anchor: range.start,
                head: range.end,
            };
            self.code.follow = true;
            if id != 1 && range.is_empty() {
                self.notice = Some("Passage removed · Showing its former position");
            }
        } else {
            self.notice = Some("Location unavailable");
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        if self.closing {
            if command && key.modifiers.shift && key.key == "q" {
                self.confirm_discard(cx);
            } else if key.key == "escape" {
                self.closing = false;
                cx.notify();
            } else if command && key.key == "s" {
                self.closing = false;
                self.save_copy(cx);
            }
            cx.stop_propagation();
            return;
        }
        if key.key == "f11" {
            self.focus_mode(cx);
            return;
        }
        if command {
            match key.key.as_str() {
                "b" => {
                    self.toggle(
                        if key.modifiers.alt {
                            Panel::Right
                        } else {
                            Panel::Left
                        },
                        cx,
                    );
                    return;
                }
                "o" => {
                    self.choose_path(key.modifiers.shift, cx);
                    return;
                }
                "w" => {
                    self.close_tab(cx);
                    return;
                }
                "tab" => {
                    self.next_tab(key.modifiers.shift, cx);
                    return;
                }
                "=" | "+" | "-" | "0" => {
                    self.zoom(match key.key.as_str() {
                        "-" => -1.,
                        "0" => 0.,
                        _ => 1.,
                    });
                    self.remember();
                    cx.notify();
                    return;
                }
                "m" if key.modifiers.shift => {
                    self.toggle_preview(cx);
                    return;
                }
                "t" if !key.modifiers.shift => {
                    self.cycle_theme(cx);
                    return;
                }
                "d" if matches!(self.view, View::Chat | View::Dock) && key.modifiers.shift => {
                    self.session.detach();
                    cx.notify();
                    return;
                }
                _ => {}
            }
            if key.key == "s" {
                if key.modifiers.shift {
                    self.save_copy(cx);
                } else {
                    self.save_active(false, cx);
                }
                return;
            }
            if key.key == "q" {
                if self.can_close(cx) {
                    cx.quit();
                }
                return;
            }
            if let Some(plugin) = views().find(|plugin| key.key == plugin.shortcut) {
                self.switch(plugin.view, cx);
                return;
            }
            if self.view == View::Editor && key.key == "l" {
                self.discuss(cx);
                return;
            }
            if matches!(self.view, View::Chat | View::Dock) && key.key == "j" {
                self.jump(self.session.latest(), cx);
                return;
            }
        }
        if key.key == "escape" {
            if self.composition.take().is_some() {
                window.notify_text_input_changed(&self.focus);
                cx.notify();
            } else if self.view == View::Menu {
                self.switch(self.menu.origin, cx);
            } else if self.view == View::Editor {
                self.bindings.press(
                    "escape",
                    &self.session.snapshot(),
                    &mut self.session.selection,
                );
                self.session.selection.anchor = self.session.selection.head;
                cx.notify();
            } else {
                self.switch(View::Editor, cx);
            }
            cx.stop_propagation();
            return;
        }
        if matches!(
            self.view,
            View::Editor | View::Chat | View::Dock | View::Menu
        ) {
            if self.composition.is_some() {
                return;
            }
            match self.edit_key(key, cx) {
                Ok(false) => return,
                Ok(true) => self.notice = None,
                Err(error) => self.notice = Some(error),
            }
            cx.stop_propagation();
            window.notify_text_input_changed(&self.focus);
        } else {
            self.notice = (self.view.plugin().input)(self, key).err();
        }
        cx.notify();
    }
}

pub(crate) fn mark() -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            for (offset, role) in [(0., Role::Accent), (6., Role::Success)] {
                let mut path = gpui::PathBuilder::stroke(px(2.4));
                let at = |left, top: f32| bounds.origin + gpui::point(px(left), px(top + offset));
                path.move_to(at(1., 12.));
                path.line_to(at(8., 3.));
                path.line_to(at(16., 12.));
                path.line_to(at(23., 3.));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(role));
                }
            }
        },
    )
    .w(px(24.))
    .h(px(22.))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width.into();
        self.height = window.viewport_size().height.into();
        if self.view == View::Dock && self.widths().1 == 0. {
            self.view = View::Chat;
        }
        if let Some(started) = self.transition_started {
            let p = (started.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
            if p >= 1.0 {
                self.chat_t = self.transition_target;
                self.transition_started = None;
            } else {
                let eased = 1.0 - (1.0 - p).powi(3);
                self.chat_t =
                    self.transition_from + (self.transition_target - self.transition_from) * eased;
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
        if self.show_preview() {
            let text = self.field_text(View::Editor);
            let blocks = crate::markdown::parse(&text);
            let active_block = crate::markdown::active_block(&blocks, self.session.selection.head);
            if active_block != self.last_preview_block {
                self.last_preview_block = active_block;
                if self.code.follow {
                    let max_y = f32::from(self.preview_scroll.max_offset().y);
                    if max_y > 0.0 {
                        let frac = crate::markdown::source_byte_to_preview_fraction(
                            &blocks,
                            self.session.selection.head,
                        );
                        self.preview_scroll
                            .set_offset(gpui::point(px(0.), px(-(max_y * frac))));
                    }
                }
            }
        }
        let wide = self.width >= 840.;
        let active = self.view.plugin();
        let header = self.titlebar(window, cx);
        let footer = self.statusbar(cx);
        if self.title != self.session.name() {
            self.title = self.session.name().to_owned();
            window.set_window_title(&format!("Synweft · {}", self.title));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Noto Sans")
            .text_size(px(15.))
            .line_height(px(24.))
            .bg(color(Role::Panel))
            .text_color(color(Role::Body))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::resize_panel))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|host, _, _, cx| host.end_resize(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|host, _, _, cx| host.end_resize(cx)),
            )
            .when(self.closing, |root| root.child(self.close_view(cx)))
            .when(!self.closing, |root| {
                root.child(header)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .bg(bd_gui::canvas_bg())
                            .child(
                                if self.view == View::Git
                                    || (self.view == View::Dock && self.dock_page == View::Git)
                                {
                                    (View::Git.plugin().render)(self, wide, cx)
                                } else if matches!(
                                    self.view,
                                    View::Editor | View::Dock | View::Chat
                                ) {
                                    crate::plugins::editor::render_morph(self, wide, cx)
                                } else {
                                    (active.render)(self, wide, cx)
                                },
                            ),
                    )
                    .child(footer)
            })
            .when_some(self.save_conflict.clone(), |root, disk_text| {
                let draft_text = self.field_text(View::Editor);
                let diff = bd_git::diff_text(self.session.name(), &disk_text, &draft_text, 2);
                let mut preview = div()
                    .id("conflict-diff")
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .rounded_lg()
                    .bg(bd_gui::canvas_bg())
                    .border_1()
                    .border_color(color(Role::Border))
                    .p_3()
                    .font_family("Noto Sans Mono")
                    .text_size(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(2.));
                for hunk in diff.hunks.iter().take(4) {
                    for line in hunk.to_unified_lines().iter().take(24) {
                        let (prefix, role) = match line.kind {
                            bd_git::LineKind::Added => ("+ ", Role::Success),
                            bd_git::LineKind::Removed => ("- ", Role::Error),
                            _ => ("  ", Role::Muted),
                        };
                        let text: String = line.spans.iter().map(|s| s.text.as_str()).collect();
                        preview = preview.child(
                            div()
                                .text_color(color(role))
                                .child(format!("{prefix}{text}")),
                        );
                    }
                }
                root.child(
                    bd_gui::modal_backdrop().child(
                        bd_gui::modal_card("File changed on disk", 640.)
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(color(Role::Muted))
                                    .child("Another program modified this file while you were editing. Review disk (-) vs your draft (+):"),
                            )
                            .child(preview)
                            .child(
                                bd_gui::row()
                                    .justify_between()
                                    .child(
                                        bd_gui::button_variant(
                                            "conflict-overwrite",
                                            "Keep my draft",
                                            bd_gui::ButtonVariant::Danger,
                                        )
                                        .on_click(cx.listener(|h, _, _, cx| h.save_active(true, cx))),
                                    )
                                    .child(
                                        bd_gui::row()
                                            .child(
                                                bd_gui::button(
                                                    "conflict-reload",
                                                    "Reload disk",
                                                    false,
                                                )
                                                .on_click(cx.listener(|h, _, _, cx| {
                                                    h.reload_from_disk(cx);
                                                })),
                                            )
                                            .child(
                                                bd_gui::button(
                                                    "conflict-copy",
                                                    "Save copy",
                                                    false,
                                                )
                                                .on_click(cx.listener(|h, _, _, cx| {
                                                    h.save_conflict = None;
                                                    h.save_copy(cx);
                                                })),
                                            )
                                            .child(
                                                bd_gui::button("conflict-cancel", "Cancel", true)
                                                    .on_click(cx.listener(|h, _, _, cx| {
                                                        h.save_conflict = None;
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                    ),
                )
            })
            .children(bd_gui::resize_grips(window))
    }
}

/// Exercise a real compositor without activating a window or injecting desktop input.
#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a Wayland compositor with layer shell and no DISPLAY"]
fn wayland_background() {
    use gpui::{
        EntityInputHandler, WindowKind,
        layer_shell::{KeyboardInteractivity, Layer, LayerShellOptions},
    };
    assert!(std::env::var_os("DISPLAY").is_none());
    assert!(std::env::var_os("WAYLAND_DISPLAY").is_some());
    let passed = std::rc::Rc::new(std::cell::Cell::new(false));
    let result = passed.clone();
    bd_gui::application().run(move |cx| {
        let mut options = bd_gui::client_window(cx);
        options.focus = false;
        options.kind = WindowKind::LayerShell(LayerShellOptions {
            namespace: "synweft-test".into(),
            layer: Layer::Background,
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        });
        let opening = cx.open_window(options, |window, cx| {
            Workspace::open(Session::sample().unwrap(), None, window, cx)
        });
        cx.spawn(async move |cx| {
            let handle = opening.await.unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(450))
                .await;
            handle
                .update(cx, |host, window, cx| {
                    host.preferences = Settings::default();
                    host.reset_keys();
                    let at = host.code.bounds(3..3).expect("editor painted").origin;
                    assert_eq!(host.code.hit(at), Some(3));
                    host.replace_and_mark_text_in_range(Some(3..11), "か", None, window, cx);
                    assert!(!host.session.stale());
                    host.replace_and_mark_text_in_range(None, "かな", Some(2..2), window, cx);
                    assert!(host.text().starts_with("fn かな("));
                    host.replace_text_in_range(None, "仮名", window, cx);
                    assert!(host.session.stale());
                    assert!(host.text().starts_with("fn 仮名("));
                    host.session.undo(false).unwrap();
                    assert!(host.text().starts_with("fn greeting("));
                    host.replace_and_mark_text_in_range(Some(3..11), "🐉", None, window, cx);
                    host.replace_text_in_range(Some(3..5), "", window, cx);
                    assert!(host.text().starts_with("fn greeting("));
                    let draft = host.text();
                    host.switch(View::Dock, cx);
                    host.replace_text_in_range(None, "dhjkl", window, cx);
                    assert_eq!(host.text(), "dhjkl");
                    host.switch(View::Chat, cx);
                    assert_eq!(host.text(), "dhjkl");
                    let dir = tempfile::tempdir().unwrap();
                    let other = dir.path().join("other.txt");
                    std::fs::write(&other, "another draft").unwrap();
                    host.open_path(&other, false, cx);
                    assert_eq!(host.text(), "another draft");
                    assert!(host.parked_dirty());
                    host.next_tab(true, cx);
                    assert_eq!(host.text(), draft);
                    assert_eq!(host.session.composer, "dhjkl");
                    host.post().unwrap();
                    assert!(host.session.has_notes());
                    result.set(true);
                })
                .unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(passed.get());
}
