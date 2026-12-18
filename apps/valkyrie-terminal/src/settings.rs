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
    pub wheel_multiplier: u8,
    pub inherit_cwd: bool,
    pub copy_on_select: bool,
    pub primary_selection: bool,
    pub middle_paste: bool,
    pub ctrl_links: bool,
    pub scroll_on_input: bool,
    pub confirm_close: bool,
    pub search_selection: bool,
    pub tabs_next_to_active: bool,
    pub split_inherit_cwd: bool,
    pub number_tabs: bool,
    pub alternate_scroll: bool,
    pub application_clipboard: bool,

    pub system_font: bool,
    pub show_scrollbar: bool,
    pub regex_search: bool,
    pub search_case: u8,
    pub cursor_style: u8,
    pub line_spacing: u8,

}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            font_size: None,
            palette: PaletteChoice::System,
            scrollback_lines: 10_000,
            wheel_multiplier: 1,
            inherit_cwd: true,
            copy_on_select: false,
            primary_selection: true,
            middle_paste: true,
            ctrl_links: true,
            scroll_on_input: true,
            confirm_close: true,
            search_selection: true,
            tabs_next_to_active: false,
            split_inherit_cwd: true,
            number_tabs: false,
            alternate_scroll: true,
            application_clipboard: true,

            system_font: false,
            show_scrollbar: true,
            regex_search: false,
            search_case: 0,
            cursor_style: 0,
            line_spacing: 132,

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
    preferences.search_case = preferences.search_case.min(2);
    preferences.cursor_style = preferences.cursor_style.min(4);
    preferences.line_spacing = preferences.line_spacing.clamp(110, 170);
    preferences.wheel_multiplier = preferences.wheel_multiplier.clamp(1, 5);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_preferences_keep_existing_terminal_behavior() {
        let preferences: Preferences = serde_json::from_str(
            r#"{"font_size":16,"palette":"dark","scrollback_lines":5000}"#
        ).unwrap();
        assert!(preferences.inherit_cwd && preferences.primary_selection);
        assert!(preferences.middle_paste && preferences.ctrl_links && preferences.scroll_on_input);
        assert!(preferences.confirm_close && preferences.search_selection);
        assert!(!preferences.copy_on_select);
        assert!(!preferences.tabs_next_to_active && !preferences.number_tabs);
        assert!(preferences.split_inherit_cwd && preferences.alternate_scroll && preferences.application_clipboard);
        assert_eq!(preferences.wheel_multiplier, 1);
        assert!(!preferences.system_font && preferences.show_scrollbar && !preferences.regex_search);
        assert_eq!((preferences.search_case, preferences.cursor_style, preferences.line_spacing), (0, 0, 132));
    }

    #[test]
    fn behavior_choices_survive_serialization() {
        let preferences = Preferences {
            inherit_cwd: false, copy_on_select: true, primary_selection: false,
            middle_paste: false, ctrl_links: false, scroll_on_input: false,
            confirm_close: false, search_selection: false, wheel_multiplier: 4,
            system_font: true, show_scrollbar: false, regex_search: true,
            tabs_next_to_active: true, split_inherit_cwd: false, number_tabs: true,
            alternate_scroll: false, application_clipboard: false,
            search_case: 2, cursor_style: 3, line_spacing: 160,
            ..Preferences::default()
        };
        let restored: Preferences = serde_json::from_slice(&serde_json::to_vec(&preferences).unwrap()).unwrap();
        assert!(!restored.inherit_cwd && restored.copy_on_select && !restored.primary_selection);
        assert!(!restored.middle_paste && !restored.ctrl_links && !restored.scroll_on_input);
        assert!(!restored.confirm_close && !restored.search_selection);
        assert!(restored.tabs_next_to_active && restored.number_tabs && !restored.split_inherit_cwd);
        assert!(!restored.alternate_scroll && !restored.application_clipboard);
        assert_eq!(restored.wheel_multiplier, 4);
        assert!(restored.system_font && !restored.show_scrollbar && restored.regex_search);
        assert_eq!((restored.search_case, restored.cursor_style, restored.line_spacing), (2, 3, 160));
    }
}
