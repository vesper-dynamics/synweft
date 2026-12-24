//! Compiled contributions. Each view provides a stable action, keyboard route and renderer.
pub(crate) mod chat;
pub(crate) mod editor;
pub(crate) mod git;
pub(crate) mod menu;
mod review;
use crate::workspace::Workspace;
use gpui::{Context, Div, Keystroke};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Editor,
    Chat,
    Dock,
    Review,
    Git,
    Menu,
}

pub(crate) struct Plugin {
    pub view: View,
    pub title: &'static str,
    pub shortcut: &'static str,
    pub hint: &'static str,
    pub input: fn(&mut Workspace, &Keystroke) -> Result<(), &'static str>,
    pub render: fn(&Workspace, bool, &mut Context<Workspace>) -> Div,
}

impl View {
    pub fn plugin(self) -> &'static Plugin {
        match self {
            Self::Editor | Self::Dock => &editor::PLUGIN,
            Self::Chat => &chat::PLUGIN,
            Self::Review => &review::PLUGIN,
            Self::Git => &git::PLUGIN,
            Self::Menu => &menu::PLUGIN,
        }
    }
}

pub(crate) fn views() -> impl Iterator<Item = &'static Plugin> {
    [
        View::Editor,
        View::Chat,
        View::Review,
        View::Git,
        View::Menu,
    ]
    .into_iter()
    .map(View::plugin)
}
