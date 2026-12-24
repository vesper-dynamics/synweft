//! Keyboard commands for the two text surfaces. Printable input belongs to GPUI.
use crate::{plugins::View, workspace::Workspace};
use bd_editor::document::{Selection, bindings::Command};
use gpui::{ClipboardItem, Context, Keystroke};
use unicode_segmentation::UnicodeSegmentation;

impl Workspace {
    pub fn post(&mut self) -> Result<(), &'static str> {
        self.session.post()?;
        self.persist_active();
        self.chat_scroll.scroll_to_bottom();
        self.note.follow = true;
        Ok(())
    }

    pub fn edit_key(
        &mut self,
        key: &Keystroke,
        cx: &mut Context<Self>,
    ) -> Result<bool, &'static str> {
        let mut selection = self.selection();
        let mut range = selection.range();
        let command = key.modifiers.control || key.modifiers.platform;
        let shift = key.modifiers.shift;
        let name = key.key.as_str();
        let pos = selection.head;
        let code = self.view == View::Editor;
        if code && !self.bindings.typing() && (!command || name == "r") {
            let logical = if command {
                "ctrl-r"
            } else {
                key.key_char.as_deref().unwrap_or(name)
            };
            let action = self
                .bindings
                .press(logical, &self.session.snapshot(), &mut selection);
            self.select(selection);
            let range = selection.range();
            match action {
                Command::Cut | Command::Copy if !range.is_empty() => {
                    self.register = self.text()[range.clone()].to_owned();
                    if action == Command::Cut {
                        self.replace(range, "")?;
                    } else if self.preferences.keys == "Vim" {
                        self.select(Selection::at(range.start));
                    }
                }
                Command::Paste => self.replace(range, &self.register.clone())?,
                Command::Undo | Command::Redo => self.session.undo(action == Command::Redo)?,
                _ => {}
            }
            return Ok(true);
        }
        match name {
            "enter" | "up" | "down" if self.view == View::Menu => self.menu_key(name, cx),
            "z" if code && command => {
                self.session.undo(shift)?;
                self.code.follow = true;
            }
            "a" if command => self.select(Selection {
                anchor: 0,
                head: self.snapshot().bytes(),
            }),
            "c" | "x" if command => {
                if !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.text()[range.clone()].into(),
                    ));
                    if name == "x" {
                        self.replace(range, "")?;
                    }
                }
            }
            "v" if command => {
                let text = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .ok_or("No text on clipboard")?;
                self.replace(range, &text)?;
            }
            "enter" if !code && !shift => self.submit_note(cx)?,
            "enter" if !command => self.replace(range, "\n")?,
            "tab" if code && !command => self.replace(range, "    ")?,
            "backspace" | "delete" => {
                if range.is_empty() {
                    if name == "backspace" {
                        range.start = self.snapshot().step(pos, true);
                    } else {
                        range.end = self.snapshot().step(pos, false);
                    }
                }
                self.replace(range, "")?;
            }
            "left" | "right" | "home" | "end" | "up" | "down" => {
                let snapshot = self.snapshot();
                let (line, col) = snapshot.position(pos).ok_or("Invalid position")?;
                let target = match name {
                    "home" if command => 0,
                    "end" if command => snapshot.bytes(),
                    "home" => pos - col,
                    "end" => pos - col + snapshot.line(line).unwrap_or_default().len(),
                    "left" if command => self.text()[..pos]
                        .unicode_word_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i),
                    "right" if command => self.text()[pos..]
                        .unicode_word_indices()
                        .next()
                        .map_or(snapshot.bytes(), |(i, w)| pos + i + w.len()),
                    "left" if !shift && !range.is_empty() => range.start,
                    "right" if !shift && !range.is_empty() => range.end,
                    "left" | "right" => snapshot.step(pos, name == "left"),
                    _ => self.viewport().vertical(pos, name == "up").unwrap_or(pos),
                };
                selection.move_to(snapshot.snap(target, bd_editor::Bias::Left), shift);
                self.select(selection);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
