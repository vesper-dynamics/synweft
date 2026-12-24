//! Shared text painting and hit testing. Stops map shaped glyphs to UTF-8 grapheme boundaries.
use crate::{
    plugins::{View, editor},
    workspace::Workspace,
};
use bd_editor::{Bias, document::Selection};
use bd_gui::{Role, color};
use gpui::{
    App, Bounds, Context, Div, ElementInputHandler, MouseButton, Pixels, Point, ShapedLine,
    TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Row {
    start: usize,
    end: usize,
    stops: Vec<(usize, Pixels)>,
    shaped: ShapedLine,
}

impl Row {
    fn x(&self, index: usize) -> Pixels {
        let i = self.stops.partition_point(|(at, _)| *at < index);
        self.stops.get(i).map_or(self.shaped.width, |stop| stop.1)
    }

    fn nearest(&self, x: Pixels) -> usize {
        let i = self.stops.partition_point(|(_, pos)| *pos < x);
        match (i.checked_sub(1).map(|j| self.stops[j]), self.stops.get(i)) {
            (Some((at, left)), Some((_, right))) if x - left <= *right - x => at,
            (_, Some((at, _))) => *at,
            _ => self.end,
        }
    }
}

#[derive(Default)]
pub(crate) struct Viewport {
    rows: Vec<Row>,
    origin: Point<Pixels>,
    offset: Point<Pixels>,
    height: Pixels,
    pub follow: bool,
}

impl Viewport {
    fn row(&self, at: usize) -> usize {
        self.rows
            .partition_point(|row| row.start <= at)
            .saturating_sub(1)
    }

    pub fn hit(&self, p: Point<Pixels>) -> Option<usize> {
        let index = ((p.y - self.origin.y) / self.height) as usize;
        self.rows
            .get(index.min(self.rows.len().saturating_sub(1)))
            .map(|r| r.nearest(p.x - self.origin.x))
    }

    pub fn bounds(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let i = self.row(range.start);
        let row = self.rows.get(i)?;
        let x = row.x(range.start);
        Some(Bounds::new(
            self.origin + point(x, self.height * i as f32),
            size((row.x(range.end) - x).max(px(2.)), self.height),
        ))
    }

    pub fn vertical(&self, at: usize, up: bool) -> Option<usize> {
        let i = self.row(at);
        let x = self.rows.get(i)?.x(at);
        let next = if up { i.saturating_sub(1) } else { i + 1 };
        self.rows.get(next).map(|r| r.nearest(x))
    }

    /// UTF-8 byte offset at the top visible row of this viewport.
    pub fn top_byte_offset(&self) -> usize {
        if self.rows.is_empty() || f32::from(self.height) <= 0.0 {
            return 0;
        }
        let top_row = (f32::from(self.offset.y) / f32::from(self.height))
            .max(0.0)
            .floor() as usize;
        self.rows
            .get(top_row.min(self.rows.len() - 1))
            .map_or(0, |r| r.start)
    }

    /// Scroll vertically so that `byte` sits near the top of the viewport.
    pub fn scroll_to_byte(&mut self, byte: usize) {
        if self.rows.is_empty() || f32::from(self.height) <= 0.0 {
            return;
        }
        let row = self.row(byte);
        self.offset.y = self.height * row as f32;
        self.follow = false;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Syntax {
    None,
    Rust,
    Markdown,
}

fn shape(text: &str, syntax: Syntax, font: Pixels, role: Role, window: &Window) -> ShapedLine {
    let run = |len, role| TextRun {
        len,
        font: window.text_style().font(),
        color: color(role),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = Vec::new();
    let mut pos = 0;
    let spans = match syntax {
        Syntax::None => Vec::new(),
        Syntax::Rust => editor::highlights(text),
        Syntax::Markdown => crate::markdown::highlights(text),
    };
    for (range, tone) in spans {
        if range.start > pos {
            runs.push(run(range.start - pos, role));
        }
        if range.end > pos {
            let start = range.start.max(pos);
            runs.push(run(range.end - start, tone));
            pos = range.end;
        }
    }
    if pos < text.len() || runs.is_empty() {
        runs.push(run(text.len() - pos, role));
    }
    window
        .text_system()
        .shape_line(text.to_owned().into(), font, &runs, None)
}

fn layout(text: &str, start: usize, syntax: Syntax, font: Pixels, window: &Window) -> Row {
    let mut display = String::new();
    let mut map = Vec::new();
    let mut column = 0;
    for (i, g) in text.grapheme_indices(true) {
        map.push((start + i, display.len()));
        if g == "\t" {
            let spaces = 4 - column % 4;
            display.push_str(&"    "[..spaces]);
            column += spaces;
        } else {
            display.push_str(g);
            column += unicode_width::UnicodeWidthStr::width(g).max(1);
        }
    }
    let shaped = shape(&display, syntax, font, Role::Body, window);
    let mut glyphs = shaped.runs.iter().flat_map(|run| &run.glyphs).peekable();
    let mut stops = Vec::new();
    for (at, index) in map {
        while glyphs.next_if(|g| g.index < index).is_some() {}
        stops.push((at, glyphs.peek().map_or(shaped.width, |g| g.position.x)));
    }
    let end = start + text.len();
    stops.push((end, shaped.width));
    Row {
        start,
        end,
        stops,
        shaped,
    }
}

fn paint(
    host: &mut Workspace,
    field: View,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let focused = host.view == field;
    let text = host.field_text(field);
    let code = field == View::Editor;
    let modal = code && !host.bindings.typing();
    let selection = if focused {
        host.selection()
    } else if code {
        host.session.selection
    } else {
        host.session.note_selection
    };
    let marked = host
        .composition
        .as_ref()
        .filter(|_| focused)
        .map(|m| m.marked());
    let syntax = if !code {
        Syntax::None
    } else if host.session.name().ends_with(".rs") {
        Syntax::Rust
    } else if crate::markdown::is_markdown(host.session.name()) {
        Syntax::Markdown
    } else {
        Syntax::None
    };
    let search = field == View::Menu;
    let font = px(host.preferences.font_size);
    let gutter = if code && host.preferences.numbers {
        px(58.)
    } else if code {
        px(20.)
    } else {
        px(2.)
    };
    let width = (bounds.size.width - gutter - px(10.)).max(px(10.));
    let view = host.field_viewport(field);
    view.height = font + if code { px(13.) } else { px(9.) };
    let h = view.height;
    view.rows.clear();
    let mut start = 0;
    let mut longest = px(0.);
    for line in text.split('\n') {
        let mut rest = line;
        loop {
            let mut row = layout(rest, start, syntax, font, window);
            if !code && !search && row.shaped.width > width {
                let count = row.stops.partition_point(|(_, x)| *x <= width);
                let cut = row.stops[count.saturating_sub(1).max(1)].0 - start;
                let split = rest[..cut]
                    .grapheme_indices(true)
                    .rev()
                    .find(|(_, g)| *g == " ")
                    .map_or(cut, |(i, _)| i + 1);
                row = layout(&rest[..split], start, Syntax::None, font, window);
            }
            rest = &rest[row.end - start..];
            start = row.end;
            longest = longest.max(row.shaped.width);
            view.rows.push(row);
            if rest.is_empty() {
                break;
            }
        }
        start += 1;
    }
    let active = view.row(selection.head);
    let x = view.rows[active].x(selection.head);
    let y = h * active as f32;
    let height = bounds.size.height.max(h);
    if view.follow {
        view.offset.x = view.offset.x.clamp(x - width, x);
        view.offset.y = view.offset.y.clamp(y + h - height, y);
        view.follow = false;
    }
    view.offset.x = view.offset.x.clamp(px(0.), (longest - width).max(px(0.)));
    view.offset.y = view
        .offset
        .y
        .clamp(px(0.), (h * view.rows.len() as f32 - height).max(px(0.)));
    view.origin = bounds.origin + point(gutter, px(0.)) - view.offset;
    let at = selection.range();
    for (i, row) in view.rows.iter().enumerate() {
        let top = view.origin.y + h * i as f32;
        if top + h < bounds.top() || top > bounds.bottom() {
            continue;
        }
        if code && i == active {
            window.paint_quad(fill(
                Bounds::new(point(bounds.left(), top), size(bounds.size.width, h)),
                color(Role::Raised),
            ));
        }
        if gutter > px(20.) {
            let number = shape(
                &(i + 1).to_string(),
                Syntax::None,
                font - px(2.),
                if i == active {
                    Role::Accent
                } else {
                    Role::Gutter
                },
                window,
            );
            let _ = number.paint(
                point(bounds.left() + gutter - number.width - px(16.), top),
                h,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let origin = point(view.origin.x, top);
        let clip = Bounds::new(
            point(bounds.left() + gutter - px(1.), bounds.top()),
            size(bounds.size.width - gutter, bounds.size.height),
        );
        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
            for (span, underline) in [(Some(&at), false), (marked.as_ref(), true)] {
                let Some(span) = span else {
                    continue;
                };
                if span.is_empty() || span.start > row.end || span.end <= row.start {
                    continue;
                }
                let a = row.x(span.start);
                let b = row.x(span.end) + if span.end > row.end { px(6.) } else { px(0.) };
                let (dy, ht, role) = if underline {
                    (h - px(2.), px(1.), Role::Accent)
                } else {
                    (px(0.), h, Role::Focus)
                };
                window.paint_quad(fill(
                    Bounds::new(origin + point(a, dy), size((b - a).max(px(1.)), ht)),
                    if underline {
                        color(role)
                    } else {
                        color(Role::Focus)
                    },
                ));
            }
            if !code && text.is_empty() {
                let _ = shape(
                    if search {
                        "Search commands and settings…"
                    } else {
                        "Ask or tell me…"
                    },
                    Syntax::None,
                    font,
                    Role::Muted,
                    window,
                )
                .paint(origin, h, TextAlign::Left, None, window, cx);
            }
            let _ = row
                .shaped
                .paint(origin, h, TextAlign::Left, None, window, cx);
            if focused && i == active {
                window.paint_quad(fill(
                    Bounds::new(
                        origin + point(x, px(3.)),
                        size(if modal { font * 0.6 } else { px(2.) }, h - px(6.)),
                    ),
                    if modal {
                        color(Role::Caret).opacity(0.55)
                    } else {
                        color(Role::Caret)
                    },
                ));
            }
        });
    }
    let content = h * view.rows.len() as f32;
    if content > height {
        let thumb = (height * (height / content)).max(px(12.)).min(height);
        let y = (height - thumb) * (view.offset.y / (content - height));
        window.paint_quad(fill(
            Bounds::new(
                point(bounds.right() - px(5.), bounds.top() + y),
                size(px(3.), thumb),
            ),
            color(Role::Muted),
        ));
    }
}

impl Workspace {
    pub fn viewport(&self) -> &Viewport {
        if self.view == View::Editor {
            &self.code
        } else if self.view == View::Menu {
            &self.menu.viewport
        } else {
            &self.note
        }
    }
    pub fn viewport_mut(&mut self) -> &mut Viewport {
        self.field_viewport(self.view)
    }
    fn field_viewport(&mut self, field: View) -> &mut Viewport {
        if field == View::Editor {
            &mut self.code
        } else if field == View::Menu {
            &mut self.menu.viewport
        } else {
            &mut self.note
        }
    }

    fn pointer(
        &mut self,
        point: Point<Pixels>,
        extend: bool,
        count: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.composition = None;
        let Some(raw) = self.viewport().hit(point) else {
            return;
        };
        let snapshot = self.snapshot();
        let at = snapshot.snap(raw, Bias::Left);
        let mut selection = self.selection();
        selection.move_to(at, extend);
        if count >= 3 {
            if let Some((line, _)) = snapshot.position(at) {
                selection.anchor = snapshot.offset(line).unwrap_or(at);
                selection.head = snapshot.offset(line + 1).unwrap_or(snapshot.bytes());
            }
        } else if count == 2 {
            for (start, word) in self.text().split_word_bound_indices() {
                if (start..start + word.len()).contains(&at) {
                    selection = Selection {
                        anchor: snapshot.snap(start, Bias::Left),
                        head: snapshot.snap(start + word.len(), Bias::Right),
                    };
                    break;
                }
            }
        }
        self.select(selection);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
}

pub(crate) fn field(
    host: &Workspace,
    field: View,
    cx: &mut Context<Workspace>,
) -> gpui::Stateful<Div> {
    let entity = cx.entity();
    div()
        .id(match field {
            View::Editor => "draft-field",
            View::Menu => "query-field",
            _ => "note-field",
        })
        .role(if field == View::Menu {
            gpui::Role::TextInput
        } else {
            gpui::Role::MultilineTextInput
        })
        .aria_label(if field == View::Editor {
            "Draft"
        } else if field == View::Menu {
            "Search commands and settings"
        } else {
            "Local note"
        })
        .aria_value(host.field_text(field))
        .cursor_text()
        .overflow_hidden()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |host, event: &gpui::MouseDownEvent, window, cx| {
                if host.view != field {
                    host.switch(field, cx);
                }
                if field != View::Editor || host.bindings.typing() {
                    window.request_virtual_keyboard();
                }
                host.dragging = true;
                host.pointer(
                    event.position,
                    event.modifiers.shift,
                    event.click_count,
                    window,
                    cx,
                );
            }),
        )
        .on_mouse_move(
            cx.listener(move |host, event: &gpui::MouseMoveEvent, window, cx| {
                if host.view == field && host.dragging && event.dragging() {
                    host.pointer(event.position, true, 1, window, cx);
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|host, _, _, _| host.dragging = false),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|host, _, _, _| host.dragging = false),
        )
        .on_scroll(cx.listener(move |host, event: &gpui::ScrollEvent, _, cx| {
            let view = host.field_viewport(field);
            let mut delta = event.delta.pixel_delta(view.height);
            if event.modifiers.shift {
                std::mem::swap(&mut delta.x, &mut delta.y);
            }
            view.offset -= delta;
            if view.offset.y < px(0.) {
                view.offset.y = px(0.);
            }
            view.follow = false;
            if field == View::Editor {
                host.sync_preview_from_editor();
            }
            cx.notify();
        }))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let host = entity.read(cx);
                    if host.view == field && (field != View::Editor || host.bindings.typing()) {
                        window.handle_input(
                            &entity.read(cx).focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                    }
                    entity.update(cx, |host, cx| paint(host, field, bounds, window, cx));
                },
            )
            .size_full(),
        )
}
