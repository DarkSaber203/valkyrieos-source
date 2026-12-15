//! Per-user preferences for Týr. A missing font or scheme follows the desktop preference.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteChoice {
    System,
    Dark,
    Light,
    HighContrast,
}

impl Default for PaletteChoice {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// `None` means inherit the system text scale, starting at 14 px.
    pub font_size: Option<f32>,
    pub palette: PaletteChoice,
    pub scrollback_lines: usize,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            font_size: None,
            palette: PaletteChoice::System,
            scrollback_lines: 10_000,
        }
    }
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("valkyrie").join("terminal.json")
}

pub fn load() -> Preferences {
    let Ok(contents) = fs::read_to_string(path()) else {
        return Preferences::default();
    };
    let Ok(mut preferences) = serde_json::from_str::<Preferences>(&contents) else {
        return Preferences::default();
    };
    if preferences
        .font_size
        .is_some_and(|size| !size.is_finite() || !(8.0..=40.0).contains(&size))
    {
        preferences.font_size = None;
    }
    if ![1_000, 5_000, 10_000, 25_000, 50_000].contains(&preferences.scrollback_lines) {
        preferences.scrollback_lines = Preferences::default().scrollback_lines;
    }
    preferences
}

pub fn save(preferences: &Preferences) -> std::io::Result<()> {
    let path = path();
    let parent = path
        .parent()
        .expect("terminal preferences have a parent directory");
    fs::create_dir_all(parent)?;
    let contents = serde_json::to_vec_pretty(preferences).map_err(std::io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, contents)?;
    fs::rename(temporary, path)
}
