//! Searchable settings and commands. Return to the calling view after a preference changes.
use super::*;
use bd_editor::document::Selection;
use bd_gui::{Role, color, row};
use gpui::{ScrollHandle, div, prelude::*, px};

pub(super) const PLUGIN: Plugin = Plugin {
    view: View::Menu,
    title: "Menu",
    shortcut: ",",
    hint: "↑ ↓   Choose      ·      Enter   Run      ·      Esc   Return      ·      Preferences saved locally",
    input: |_, _| Ok(()),
    render,
};

pub(crate) struct Menu {
    pub origin: View,
    pub query: String,
    pub selection: Selection,
    pub scroll: ScrollHandle,
    pub index: usize,
    pub viewport: crate::surface::Viewport,
}

impl Menu {
    pub fn new(origin: View) -> Self {
        Self {
            origin,
            query: String::new(),
            selection: Selection::default(),
            index: 0,
            scroll: ScrollHandle::new(),
            viewport: Default::default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open(View),
    Save,
    Edit(&'static str),
    CloseTab,
    NextTab,
    Map(&'static str),
    File(bool),
    Projects,
    Focus,
    Discuss,
    Jump,
    Passage(u64),
    Detach,
    Numbers,
    Sidebar,
    Grow,
    Shrink,
    Reset,
}

impl Workspace {
    fn choices(&self) -> Vec<(Action, &'static str, String)> {
        use Action::*;
        let mut items = vec![
            (Discuss, "Discuss selection", "Ctrl L".into()),
            (File(false), "Open file", "Ctrl O".into()),
            (File(true), "Add project folder", "Ctrl Shift O".into()),
            (Projects, "Toggle projects", "Ctrl B".into()),
            (Focus, "Focus editor", "F11".into()),
            (Save, "Save a new copy", "Ctrl S".into()),
            (Jump, "Return to latest passage", "Ctrl J".into()),
            (
                Numbers,
                "Line numbers",
                if self.preferences.numbers {
                    "On"
                } else {
                    "Off"
                }
                .into(),
            ),
            (
                Sidebar,
                "Conversation beside editor   Ctrl Alt B",
                if self.preferences.sidebar {
                    "On"
                } else {
                    "Off"
                }
                .into(),
            ),
            (
                Grow,
                "Increase text size",
                format!("{} px   Ctrl +", self.preferences.font_size),
            ),
            (Shrink, "Decrease text size", "Ctrl −".into()),
            (Reset, "Reset text size", "Ctrl 0".into()),
        ];
        items.push((CloseTab, "Close active tab", "Ctrl W".into()));
        items.push((NextTab, "Next tab", "Ctrl Tab".into()));
        if matches!(self.menu.origin, View::Editor | View::Chat | View::Dock) {
            for (key, name) in [
                ("a", "Select all"),
                ("c", "Copy"),
                ("x", "Cut"),
                ("v", "Paste"),
            ] {
                items.push((Edit(key), name, format!("Ctrl {}", key.to_uppercase())));
            }
            if self.menu.origin == View::Editor {
                items.push((Edit("z"), "Undo draft edit", "Ctrl Z".into()));
                items.push((Edit("Z"), "Redo draft edit", "Ctrl Shift Z".into()));
            }
        }
        for (key, title) in [
            ("Code", "Keymap · Code"),
            ("Vim", "Keymap · Vim"),
            ("Helix", "Keymap · Helix"),
        ] {
            items.push((
                Map(key),
                title,
                if self.preferences.keys == key {
                    "Active"
                } else {
                    ""
                }
                .into(),
            ));
        }
        if self.session.latest() == 0 {
            items.insert(
                2,
                (Detach, "Detach passage from note", "Ctrl Shift D".into()),
            );
        }
        for plugin in views().filter(|p| p.view != View::Menu) {
            items.push((
                Open(plugin.view),
                plugin.title,
                format!("Ctrl {}", plugin.shortcut),
            ));
        }
        if self.session.source.is_some() && self.session.latest() == 1 {
            items.retain(|(action, _, _)| !matches!(action, Jump));
        }
        for id in self.session.posted_passages().rev() {
            if let Some(label) = self.session.reference(id) {
                items.push((Passage(id), "Go to passage", label));
            }
        }
        let query = self.menu.query.to_lowercase();
        items.retain(|(_, name, shortcut)| {
            let label = format!("{name} {shortcut}").to_lowercase();
            query.split_whitespace().all(|word| label.contains(word))
        });
        items
    }

    fn choose(&mut self, action: Action, cx: &mut Context<Self>) {
        use Action::*;
        match action {
            Open(view) => return self.switch(view, cx),
            CloseTab => {
                self.switch(self.menu.origin, cx);
                return self.close_tab(cx);
            }
            NextTab => return self.next_tab(false, cx),
            Edit(key) => {
                self.switch(self.menu.origin, cx);
                let mut stroke = gpui::Keystroke::default();
                stroke.modifiers.control = true;
                stroke.modifiers.shift = key == "Z";
                stroke.key = key.to_lowercase();
                self.notice = self.edit_key(&stroke, cx).err();
                return;
            }
            Map(key) => {
                self.preferences.keys = key.into();
                self.reset_keys();
            }
            File(folder) => {
                self.switch(self.menu.origin, cx);
                return self.choose_path(folder, cx);
            }
            Projects => return self.toggle(crate::chrome::Panel::Left, cx),
            Focus => return self.focus_mode(cx),
            Save => {
                self.switch(self.menu.origin, cx);
                return self.save_copy(cx);
            }
            Discuss => return self.discuss(cx),
            Passage(id) => return self.jump(id, cx),
            Jump => return self.jump(self.session.latest(), cx),
            Detach => self.session.detach(),
            Sidebar => return self.toggle(crate::chrome::Panel::Right, cx),
            Numbers => self.preferences.numbers = !self.preferences.numbers,
            Grow => self.zoom(1.),
            Shrink => self.zoom(-1.),
            Reset => self.zoom(0.),
        }
        self.switch(self.menu.origin, cx);
        self.remember();
    }

    pub fn key_menu(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Menu {
            self.switch(View::Menu, cx);
        }
        self.composition = None;
        self.menu.query = "Keymap".into();
        self.menu.selection = Selection { anchor: 0, head: 6 };
        self.menu.index = 0;
        self.menu.scroll.scroll_to_item(0);
        cx.notify();
    }

    pub fn zoom(&mut self, delta: f32) {
        self.preferences.font_size = if delta == 0. {
            16.
        } else {
            (self.preferences.font_size + delta).clamp(12., 24.)
        };
        self.note.follow = true;
        self.code.follow = true;
    }

    pub fn menu_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let choices = self.choices();
        if choices.is_empty() {
            return;
        }
        match key {
            "enter" => {
                if let Some(choice) = choices.get(self.menu.index) {
                    self.choose(choice.0, cx);
                }
            }
            "up" => self.menu.index = self.menu.index.saturating_sub(1),
            "down" => self.menu.index = (self.menu.index + 1).min(choices.len() - 1),
            _ => return,
        }
        self.menu.scroll.scroll_to_item(self.menu.index);
    }
}

fn render(host: &Workspace, wide: bool, cx: &mut Context<Workspace>) -> Div {
    let options = host.choices();
    let list = div()
        .id("choices")
        .overflow_y_scroll()
        .min_h_0()
        .flex_1()
        .track_scroll(&host.menu.scroll)
        .when(options.is_empty(), |list| list.child("No matches"))
        .children(
            options
                .into_iter()
                .enumerate()
                .map(|(i, (action, title, detail))| {
                    let selected = i == host.menu.index;
                    row()
                        .id(("choice", i))
                        .role(gpui::Role::Button)
                        .aria_label(format!("{title}  {detail}"))
                        .aria_selected(selected)
                        .justify_between()
                        .cursor_pointer()
                        .rounded_md()
                        .px_3()
                        .py_2()
                        .when(selected, |r| r.bg(color(Role::Focus)))
                        .hover(|r| r.bg(color(Role::Hover)))
                        .child(div().flex_none().child(title))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(color(if selected {
                                    Role::Accent
                                } else {
                                    Role::Muted
                                }))
                                .child(detail),
                        )
                        .on_click(cx.listener(move |host, _, _, cx| host.choose(action, cx)))
                }),
        );
    let backdrop = div()
        .absolute()
        .size_full()
        .occlude()
        .bg(gpui::rgba(0x09091080))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|host, _, _, cx| host.switch(host.menu.origin, cx)),
        );
    let palette = div()
        .id("palette")
        .occlude()
        .size_full()
        .max_w(px(554.))
        .max_h(px(458.))
        .bg(color(Role::Panel))
        .rounded_xl()
        .border_1()
        .border_color(color(Role::Border))
        .shadow_lg()
        .flex()
        .flex_col()
        .p_3()
        .gap_3()
        .child(
            row().justify_between().child("Commands & settings").child(
                bd_gui::button("palette-back", "Back   Esc", false)
                    .on_click(cx.listener(|host, _, _, cx| host.switch(host.menu.origin, cx))),
            ),
        )
        .child(
            div()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(color(Role::Accent))
                .bg(color(Role::Raised))
                .child(crate::surface::field(host, View::Menu, cx).h(px(34.))),
        )
        .child(list);
    div()
        .size_full()
        .relative()
        .child((host.menu.origin.plugin().render)(host, wide, cx))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .child(backdrop)
                .child(
                    div()
                        .p_3()
                        .flex()
                        .justify_center()
                        .size_full()
                        .child(palette),
                ),
        )
}
