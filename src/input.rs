//! Route native text events to exactly one field. Preedit lives outside replica history.
use crate::{plugins::View, workspace::Workspace};
use bd_editor::{
    Bias,
    document::{Document, Selection, Snapshot},
};
use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use std::ops::Range;

pub(crate) struct Composition {
    original: Range<usize>,
    text: String,
    selected: Selection,
}

impl Composition {
    pub fn marked(&self) -> Range<usize> {
        self.original.start..self.original.start + self.text.len()
    }
}

fn units(text: &str, index: usize) -> usize {
    text[..index].encode_utf16().count()
}

fn bytes(text: &str, count: usize) -> usize {
    let mut offset = 0;
    for (index, ch) in text.char_indices() {
        if offset >= count {
            return index;
        }
        offset += ch.len_utf16();
    }
    text.len()
}

fn to_native(text: &str, range: Range<usize>) -> Range<usize> {
    units(text, range.start)..units(text, range.end)
}

fn from_native(text: &str, range: Range<usize>) -> Range<usize> {
    bytes(text, range.start)..bytes(text, range.end.max(range.start))
}

fn snapped(snapshot: &Snapshot, range: Range<usize>) -> Range<usize> {
    let right = snapshot.snap(range.end, Bias::Right);
    let left = if range.is_empty() {
        right
    } else {
        snapshot.snap(range.start, Bias::Left)
    };
    left..right
}

impl Workspace {
    pub fn text(&self) -> String {
        self.field_text(self.view)
    }

    pub fn field_text(&self, field: View) -> String {
        let mut text = match field {
            View::Editor => {
                let snapshot = self.session.snapshot();
                snapshot.read(0..snapshot.bytes()).unwrap_or_default()
            }
            View::Chat | View::Dock => self.session.composer.clone(),
            View::Menu => self.menu.query.clone(),
            _ => String::new(),
        };
        if field == self.view
            && let Some(mark) = &self.composition
        {
            text.replace_range(mark.original.clone(), &mark.text);
        }
        text
    }

    pub fn selection(&self) -> Selection {
        if let Some(mark) = &self.composition {
            return mark.selected;
        }
        match self.view {
            View::Editor => self.session.selection,
            View::Chat | View::Dock => self.session.note_selection,
            View::Menu => self.menu.selection,
            _ => Selection::default(),
        }
    }

    pub fn select(&mut self, selection: Selection) {
        if let Some(mark) = &mut self.composition {
            mark.selected = selection;
        } else {
            match self.view {
                View::Editor => self.session.selection = selection,
                View::Chat | View::Dock => self.session.note_selection = selection,
                View::Menu => self.menu.selection = selection,
                _ => return,
            }
        }
        self.viewport_mut().follow = true;
    }

    pub fn snapshot(&self) -> Snapshot {
        if self.view == View::Editor && self.composition.is_none() {
            return self.session.snapshot();
        }
        Document::new(&self.text())
            .expect("validated text")
            .snapshot()
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Result<(), &'static str> {
        let text = text.replace("\r\n", "\n");
        if range.is_empty() && text.is_empty() {
            return Ok(());
        }
        match self.view {
            View::Editor => {
                self.session.edit(range.start, range.end, &text)?;
            }
            View::Chat | View::Dock => {
                let note = &mut self.session.composer;
                if note.len() - range.len() + text.len() > 4096 {
                    return Err("Note limited to 4096 bytes");
                }
                Document::new(&text).map_err(|_| "Unsupported control character")?;
                let at = range.start + text.len();
                note.replace_range(range, &text);
                self.session.note_selection = Selection::at(self.snapshot().snap(at, Bias::Right));
            }
            View::Menu => {
                if self.menu.query.len() - range.len() + text.len() > 128
                    || text.chars().any(char::is_control)
                    || Document::new(&text).is_err()
                {
                    return Err("Search with up to 128 bytes of plain text");
                }
                let at = range.start + text.len();
                self.menu.query.replace_range(range, &text);
                self.menu.selection = Selection::at(self.snapshot().snap(at, Bias::Right));
                self.menu.index = 0;
                self.menu.scroll.scroll_to_item(0);
            }
            _ => return Err("No active text field"),
        }
        self.viewport_mut().follow = true;
        Ok(())
    }

    fn native_edit(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        preedit: bool,
        selected: Option<Range<usize>>,
    ) -> Result<(), &'static str> {
        if self.closing
            || (self.view == View::Editor && !self.bindings.typing())
            || !matches!(
                self.view,
                View::Editor | View::Chat | View::Dock | View::Menu
            )
        {
            return Ok(());
        }
        let current = self.text();
        let requested = range.map(|r| from_native(&current, r));
        let mut original = requested
            .clone()
            .unwrap_or_else(|| self.selection().range());
        if let Some(old) = self.composition.take() {
            // GPUI may explicitly clear the marked range to cancel composition.
            if text.is_empty() && (preedit || requested.as_ref() == Some(&old.marked())) {
                return Ok(());
            }
            if requested.is_none() || original == old.marked() {
                original = old.original;
            } else {
                // A platform replacement may include surrounding committed text.
                let mut edited = current;
                edited.replace_range(original.clone(), text);
                let base = self.text();
                let a = self
                    .snapshot()
                    .snap(original.start.min(old.original.start), Bias::Left);
                let tail = current_tail(&base, &old, original.end);
                let b = self.snapshot().snap(base.len() - tail, Bias::Right);
                return self.native_edit(
                    Some(to_native(&base, a..b)),
                    &edited[a..edited.len() - (base.len() - b)],
                    preedit,
                    selected,
                );
            }
        }
        let original = snapped(&self.snapshot(), original);
        if !preedit {
            return self.replace(original, text);
        }
        if text.is_empty() {
            return Ok(());
        }
        if text.len() > 4096 || Document::new(text).is_err() {
            return Err("Unsupported composition");
        }
        let range = selected
            .map(|r| from_native(text, r))
            .unwrap_or(text.len()..text.len());
        let start = original.start;
        self.composition = Some(Composition {
            original,
            text: text.into(),
            selected: Selection {
                anchor: start + range.start,
                head: start + range.end,
            },
        });
        Ok(())
    }

    fn changed(
        &mut self,
        result: Result<(), &'static str>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.notice = result.err();
        self.viewport_mut().follow = true;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
}

fn current_tail(base: &str, old: &Composition, end: usize) -> usize {
    base.len() - old.original.end - end.saturating_sub(old.marked().end)
}

impl EntityInputHandler for Workspace {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.text();
        let span = from_native(&text, range);
        *actual = Some(to_native(&text, span.clone()));
        Some(text[span].into())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.selection();
        Some(UTF16Selection {
            range: to_native(&self.text(), selection.range()),
            reversed: selection.head < selection.anchor,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = snapped(&self.snapshot(), from_native(&self.text(), range));
        self.select(Selection {
            anchor: span.start,
            head: span.end,
        });
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text().encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composition
            .as_ref()
            .map(|mark| to_native(&self.text(), mark.marked()))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mark) = self.composition.take() {
            let result = self.replace(mark.original, &mark.text);
            self.changed(result, window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self.native_edit(range, text, false, None);
        self.changed(result, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self.native_edit(range, text, true, selected);
        self.changed(result, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.viewport().bounds(from_native(&self.text(), range))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.viewport().hit(point)?;
        let text = self.text();
        text.get(..at).map(|prefix| prefix.encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_offsets_clip_surrogate_pairs_and_extend_combining_sequences() {
        let text = "a🐉e\u{301}z";
        assert_eq!(from_native(text, 1..2), 1..5);
        assert_eq!(to_native(text, 1..5), 1..3);
        assert_eq!(from_native(text, 4..usize::MAX), 6..9);
        let snapshot = Document::new(text).unwrap().snapshot();
        assert_eq!(snapped(&snapshot, 5..6), 5..8);
    }
}
