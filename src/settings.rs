//! Versioned appearance preferences only. Never serialize paths, drafts or conversations.
use crate::workspace::Workspace;
use bd_editor::document::bindings::Keymap;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    pub numbers: bool,
    pub sidebar: bool,
    pub explorer: bool,
    pub preview: bool,
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub font_size: f32,
    pub keys: String,
    pub theme: String,
    pub model: String,
    pub context_scope: String,
    pub tools_mode: String,
    pub permission: String,
    pub voice_mode: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            numbers: true,
            sidebar: true,
            explorer: true,
            preview: true,
            left: 224.,
            right: 348.,
            bottom: 160.,
            font_size: 15.,
            keys: "Code".into(),
            theme: "Vesper".into(),
            model: "Local (offline)".into(),
            context_scope: "Active draft".into(),
            tools_mode: "Read · Diff · Git".into(),
            permission: "Review before apply".into(),
            voice_mode: "Push to talk (ready)".into(),
        }
    }
}
impl Settings {
    pub fn keymap(&self) -> Keymap {
        match self.keys.as_str() {
            "Vim" => Keymap::Vim,
            "Helix" => Keymap::Helix,
            _ => Keymap::Code,
        }
    }

    pub fn desktop_theme(&self) -> bd_gui::DesktopTheme {
        match self.theme.as_str() {
            "Obsidian" => bd_gui::DesktopTheme::Obsidian,
            "Dawn" => bd_gui::DesktopTheme::Dawn,
            _ => bd_gui::DesktopTheme::Vesper,
        }
    }

    fn path() -> io::Result<PathBuf> {
        dirs::config_dir()
            .map(|dir| dir.join("synweft/preferences-v1.json"))
            .ok_or(io::ErrorKind::NotFound.into())
    }
    fn read(path: &Path) -> io::Result<Self> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= 4096 => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        let mut value: Self = serde_json::from_slice(&fs::read(path)?)?;
        value.font_size = value.font_size.clamp(12., 24.);
        value.left = value.left.clamp(160., 480.);
        value.right = value.right.clamp(280., 720.);
        value.bottom = value.bottom.clamp(100., 480.);
        if !matches!(value.keys.as_str(), "Code" | "Helix" | "Vim") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !matches!(value.theme.as_str(), "Vesper" | "Obsidian" | "Dawn") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(value)
    }
    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }
    fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), self)?;
        tmp.persist(path)?;
        Ok(())
    }
}

impl Workspace {
    pub fn remember(&mut self) {
        if self.preferences == self.previous {
            return;
        }
        let result = Settings::path().and_then(|path| {
            if Settings::read(&path)? != self.previous {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            self.preferences.write(&path)
        });
        if result.is_ok() {
            self.previous = self.preferences.clone();
        } else {
            self.notice = Some("Settings changed elsewhere or unavailable · Session only");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_round_trip_and_reject_foreign_data() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("prefs");
        let s = Settings {
            keys: "Helix".into(),
            left: 242.,
            ..Settings::default()
        };
        s.write(&path).unwrap();
        assert!(Settings::read(&path).unwrap() == s);
        fs::write(&path, r#"{"draft":"private"}"#).unwrap();
        assert!(Settings::read(&path).is_err());
    }
}
