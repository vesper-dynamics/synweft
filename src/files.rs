//! Import one explicitly trusted text file. Export only the captured revision, to a new path.
use crate::workspace::Workspace;
use bd_gui::{Role, button, color, row};
use gpui::{Context, div, prelude::*, px};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const LIMIT: usize = 64 * 1024;

pub(crate) struct Source {
    pub name: String,
    pub path: PathBuf,
    directory: PathBuf,
    pub crlf: bool,
    pub original_text: String,
}

/// Outcome of an atomic in-place save attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SaveOutcome {
    /// File was atomically updated on disk.
    Saved,
    /// Another program modified the file on disk since it was opened or last saved.
    Conflict { disk_text: String },
}

pub(crate) fn read(path: &Path) -> Result<(Source, String), &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "Cannot inspect file")?;
    if !meta.is_file() {
        return Err("Choose a regular file, not a directory or symlink");
    }
    if meta.len() > LIMIT as u64 {
        return Err("Choose a file up to 64 KiB");
    }
    let mut text = String::new();
    fs::File::open(path)
        .map_err(|_| "Cannot open file")?
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Cannot read UTF-8 text")?;
    if text.len() > LIMIT {
        return Err("File exceeds 64 KiB");
    }
    let crlf = text.contains("\r\n");
    if crlf {
        if text.replace("\r\n", "").contains('\n') {
            return Err("Mixed line endings are unsupported");
        }
        text = text.replace("\r\n", "\n");
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Expected a UTF-8 filename")?;
    if name.chars().any(char::is_control) || bd_editor::document::Document::new(name).is_err() {
        return Err("Unsupported filename");
    }
    let directory = std::path::absolute(path)
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
        .ok_or("Missing parent folder")?;
    Ok((
        Source {
            name: name.into(),
            path: directory.join(name),
            directory,
            crlf,
            original_text: text.clone(),
        },
        text,
    ))
}

/// Atomically save `text` in place to `source.path`.
///
/// Unless `force` is true, checks whether the on-disk file still matches
/// `source.original_text` and returns [`SaveOutcome::Conflict`] without
/// overwriting if another program changed the file.
pub(crate) fn save_in_place(
    source: &mut Source,
    text: &str,
    force: bool,
) -> Result<SaveOutcome, &'static str> {
    let (_, disk_text) = read(&source.path)?;
    if !force && disk_text != source.original_text {
        return Ok(SaveOutcome::Conflict { disk_text });
    }
    let directory = source.path.parent().ok_or("Missing destination folder")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "Cannot create temporary file")?;
    let encoded;
    let bytes = if source.crlf {
        encoded = text.replace('\n', "\r\n");
        encoded.as_bytes()
    } else {
        text.as_bytes()
    };
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "Cannot write file")?;
    temp.persist(&source.path)
        .map_err(|_| "Cannot replace file")?;
    source.original_text = text.to_owned();
    Ok(SaveOutcome::Saved)
}

fn write_copy(path: &Path, text: &str, crlf: bool) -> Result<(), &'static str> {
    let directory = path.parent().ok_or("Missing destination folder")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "Cannot create temporary file")?;
    let encoded;
    let bytes = if crlf {
        encoded = text.replace('\n', "\r\n");
        encoded.as_bytes()
    } else {
        text.as_bytes()
    };
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "Cannot write copy")?;
    temp.persist_noclobber(path)
        .map_err(|err| match err.error.kind() {
            std::io::ErrorKind::AlreadyExists => "File exists · Choose a new name",
            _ => "Cannot publish copy",
        })?;
    Ok(())
}

impl Workspace {
    pub fn save_copy(&mut self, cx: &mut Context<Self>) {
        if self.saving || self.closing {
            return;
        }
        if self.composition.is_some() {
            self.notice = Some("Finish composing before saving");
            cx.notify();
            return;
        }
        let (directory, crlf) = self.session.source.as_ref().map_or_else(
            || (std::env::current_dir().unwrap_or_default(), false),
            |source| (source.directory.clone(), source.crlf),
        );
        let snapshot = self.session.snapshot();
        let revision = snapshot.revision();
        let chooser =
            cx.prompt_for_new_path(&directory, Some(&format!("copy-{}", self.session.name())));
        self.saving = true;
        self.notice = Some("Choose a new filename");
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match chooser.await {
                Ok(Ok(None)) => Ok(false),
                Ok(Ok(Some(path))) => {
                    cx.background_executor()
                        .spawn(async move {
                            let text = snapshot
                                .read(0..snapshot.bytes())
                                .ok_or("Cannot read draft")?;
                            write_copy(&path, &text, crlf).map(|()| true)
                        })
                        .await
                }
                _ => Err("Save dialog unavailable"),
            };
            let _ = this.update(cx, |host, cx| {
                host.saving = false;
                host.notice = match result {
                    Ok(true) => {
                        host.saved = revision;
                        if host.dirty() {
                            Some("Copy saved · More recent edits remain")
                        } else {
                            Some("Copy saved · Original unchanged")
                        }
                    }
                    Ok(false) => None,
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dirty(&self) -> bool {
        self.saved != self.session.snapshot().revision()
    }

    pub fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.saving || self.closing {
            return false;
        }
        self.space.closing_tab = false;
        if !self.parked_dirty()
            && !self.dirty()
            && !self.session.has_notes()
            && self.composition.is_none()
        {
            return true;
        }
        self.closing = true;
        cx.notify();
        false
    }

    pub fn close_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let keep =
            button("cancel", "Keep editing   Esc", true).on_click(cx.listener(|host, _, _, cx| {
                host.closing = false;
                cx.notify();
            }));
        let save = button("save-close", "Save copy   Ctrl S", false).on_click(cx.listener(
            |host, _, _, cx| {
                host.closing = false;
                host.save_copy(cx);
            },
        ));
        let discard = button(
            "discard",
            if self.space.closing_tab {
                "Discard tab   Ctrl Shift Q"
            } else {
                "Discard all and quit   Ctrl Shift Q"
            },
            false,
        )
        .text_color(color(Role::Error))
        .on_click(cx.listener(|host, _, _, cx| host.confirm_discard(cx)));
        let dialog = div()
            .w_full()
            .max_w(px(470.))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_size(px(21.)).child("Discard unsaved work?"))
            .child("Ctrl S saves the active draft. Check other tabs before quitting.")
            .child(
                div()
                    .text_color(color(Role::Muted))
                    .child("Local notes end with this session."),
            )
            .child(row().child(keep).child(save))
            .child(row().child(discard));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(dialog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Session;

    #[test]
    fn import_has_no_sample_or_proposal_and_export_never_replaces() {
        let folder = tempfile::tempdir().unwrap();
        let original = folder.path().join("notes.txt");
        let copy = folder.path().join("copy");
        fs::write(&original, "🐉\r\ntext\r\n").unwrap();
        let mut session = Session::import(&original).unwrap();
        assert_eq!(session.snapshot().line(1), Some("text"));
        assert!(session.decide(true).is_err());
        session.edit(0, 0, "New ").unwrap();
        let snapshot = session.snapshot();
        let text = snapshot.read(0..snapshot.bytes()).unwrap();
        fs::write(&original, "External").unwrap();
        assert!(write_copy(&original, &text, false).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"External");
        write_copy(&copy, &text, session.source.unwrap().crlf).unwrap();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "New 🐉\r\ntext\r\n");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn import_and_edits_respect_export_limits() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("draft");
        fs::write(&path, format!("{}\r\n", "a".repeat(LIMIT - 2))).unwrap();
        let mut draft = Session::import(&path).unwrap();
        assert!(draft.edit(0, 0, "x").is_err());
        assert_eq!(draft.snapshot().revision(), 0);
        fs::write(&path, "\n".repeat(2047)).unwrap();
        let mut draft = Session::import(&path).unwrap();
        assert!(draft.edit(0, 0, "\n").is_err());
        draft.edit(0, 1, "text\n").unwrap();
        fs::write(&path, "\n".repeat(2048)).unwrap();
        assert!(Session::import(&path).is_err());
    }

    #[test]
    fn refuse_invalid_inputs_and_existing_links() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("source");
        for bytes in [
            vec![0xff],
            vec![0],
            vec![b'x'; LIMIT + 1],
            b"a\r\nb\n".to_vec(),
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(Session::import(&path).is_err());
        }
        assert!(Session::import(folder.path()).is_err());
        #[cfg(unix)]
        {
            let link = folder.path().join("link");
            fs::write(&path, "source").unwrap();
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(Session::import(&link).is_err());
            assert!(write_copy(&link, "no", false).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"source");
        }
    }

    #[test]
    fn in_place_save_detects_external_edits_and_allows_explicit_overwrite() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("doc.md");
        fs::write(&file, "line 1\nline 2\n").unwrap();
        let (mut src, _) = read(&file).unwrap();

        // Clean in-place save succeeds.
        assert_eq!(
            save_in_place(&mut src, "line 1\nline 2 edited\n", false).unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "line 1\nline 2 edited\n"
        );

        // External program modifies file on disk -> conflict returned, disk untouched.
        fs::write(&file, "external change\n").unwrap();
        assert_eq!(
            save_in_place(&mut src, "my newer draft\n", false).unwrap(),
            SaveOutcome::Conflict {
                disk_text: "external change\n".into()
            }
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "external change\n");

        // Explicit overwrite after user review succeeds.
        assert_eq!(
            save_in_place(&mut src, "my newer draft\n", true).unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "my newer draft\n");
    }
}
