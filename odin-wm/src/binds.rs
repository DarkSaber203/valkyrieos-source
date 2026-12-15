//! Keyboard shortcuts that can be changed.
//!
//! The defaults are in [`ACTIONS`]. Settings writes the ones the user changed to
//! `~/.config/valkyrie/keybinds.conf` as `id=super+shift+f` lines (`id=none` turns one off) and
//! sends `reload`. Odin then writes what is really in force to `$XDG_RUNTIME_DIR/odin-keys`, one
//! `id<TAB>label<TAB>combo<TAB>default` line each, which is what Settings shows.
//!
//! Some keys are not in this table and cannot be changed: Print, Super+1–4 (and with Shift),
//! Super+Ctrl+Left/Right, Ctrl+Alt+Backspace and the media keys.

use std::path::PathBuf;

/// Id, what it does, and the shortcut it starts with.
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("terminal", "Open the terminal", "super+return"),
    ("files", "Open Files", "super+e"),
    ("settings", "Open Settings", "super+i"),
    ("launcher", "Open the apps menu", "super+space"),
    ("search", "Quick Search", "super+k"),
    ("note", "Quick note", "super+n"),
    ("emoji", "Emoji and symbols", "super+period"),
    ("clipboard", "Clipboard history", "super+v"),
    ("overview", "Overview of windows", "super+w"),
    ("power", "Power menu", "super+escape"),
    ("lock", "Lock the screen", "super+l"),
    ("close", "Close the window", "super+q"),
    ("maximize", "Maximize or restore", "super+f"),
    ("fullscreen", "Fullscreen or restore", "super+shift+f"),
    ("minimize", "Minimize", "super+m"),
    ("next_window", "Next window", "super+tab"),
    ("snap_left", "Snap to the left half", "super+left"),
    ("snap_right", "Snap to the right half", "super+right"),
    ("snap_whole", "Maximize (snap up)", "super+up"),
    ("snap_third_left", "Snap to the left third", "super+alt+left"),
    ("snap_third_middle", "Snap to the middle third", "super+alt+down"),
    ("snap_third_right", "Snap to the right third", "super+alt+right"),
    ("snap_two_left", "Snap to the left two thirds", "super+alt+shift+left"),
    ("snap_two_right", "Snap to the right two thirds", "super+alt+shift+right"),
    ("lower", "Undo snap, then minimize", "super+down"),
    ("screenshot_area", "Screenshot of an area", "super+shift+s"),
    ("screenshot_edit", "Screenshot of an area, then mark it up", "super+shift+a"),
    ("colour_picker", "Pick a colour from the screen", "super+shift+c"),
    ("record_area", "Record an area of the screen (again to stop)", "super+shift+r"),
    ("record_screen", "Record the whole screen (again to stop)", "super+alt+r"),
    ("hud", "Performance overlay", "super+h"),
    ("monitor", "System Monitor", "ctrl+shift+escape"),
    ("screen_reader", "Screen reader on or off", "super+alt+s"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// A lower-case keysym.
    pub key: u32,
}

const NAMED: &[(&str, u32)] = &[
    ("space", 0x20),
    ("return", 0xff0d),
    ("escape", 0xff1b),
    ("tab", 0xff09),
    ("backspace", 0xff08),
    ("delete", 0xffff),
    ("home", 0xff50),
    ("left", 0xff51),
    ("up", 0xff52),
    ("right", 0xff53),
    ("down", 0xff54),
    ("pageup", 0xff55),
    ("pagedown", 0xff56),
    ("end", 0xff57),
    ("minus", 0x2d),
    ("equal", 0x3d),
    ("comma", 0x2c),
    ("period", 0x2e),
    ("slash", 0x2f),
    ("semicolon", 0x3b),
    ("grave", 0x60),
];

fn key_of(name: &str) -> Option<u32> {
    if let Some((_, key)) = NAMED.iter().find(|n| n.0 == name) {
        return Some(*key);
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_lowercase() || c.is_ascii_digit() => Some(c as u32),
        (Some('f'), Some(_)) => {
            let n: u32 = name[1..].parse().ok()?;
            (1..=12).contains(&n).then(|| 0xffbe + n - 1)
        }
        _ => None,
    }
}

fn name_of(key: u32) -> Option<String> {
    if let Some((name, _)) = NAMED.iter().find(|n| n.1 == key) {
        return Some((*name).to_string());
    }
    match key {
        0x30..=0x39 | 0x61..=0x7a => char::from_u32(key).map(String::from),
        0xffbe..=0xffc9 => Some(format!("f{}", key - 0xffbe + 1)),
        _ => None,
    }
}

/// Upper-case letters count as the lower-case ones.
pub fn lower(key: u32) -> u32 {
    if (0x41..=0x5a).contains(&key) {
        key + 0x20
    } else {
        key
    }
}

impl Combo {
    /// "super+shift+f". Needs Super, Ctrl or Alt, or ordinary typing would trigger it, and may
    /// not be one of the keys that are fixed.
    pub fn parse(text: &str) -> Option<Combo> {
        let mut combo = Combo { logo: false, ctrl: false, alt: false, shift: false, key: 0 };
        let mut key = None;
        for part in text.split('+') {
            match part.trim().to_lowercase().as_str() {
                "super" => combo.logo = true,
                "ctrl" => combo.ctrl = true,
                "alt" => combo.alt = true,
                "shift" => combo.shift = true,
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(key_of(other)?);
                }
            }
        }
        combo.key = key?;
        (combo.logo || combo.ctrl || combo.alt).then_some(())?;
        (!combo.reserved()).then_some(combo)
    }

    fn reserved(&self) -> bool {
        let digit = (0x31..=0x34).contains(&self.key);
        (self.logo && digit)
            || (self.logo && self.ctrl && matches!(self.key, 0xff51 | 0xff53))
            || (self.ctrl && self.alt && self.key == 0xff08)
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        for (on, name) in [(self.logo, "super"), (self.ctrl, "ctrl"), (self.alt, "alt"), (self.shift, "shift")] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(name_of(self.key).unwrap_or_default());
        parts.join("+")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binds {
    /// In the order of [`ACTIONS`]; `None` is turned off.
    entries: Vec<(&'static str, Option<Combo>)>,
}

impl Binds {
    pub fn defaults() -> Binds {
        Binds { entries: ACTIONS.iter().map(|a| (a.0, Combo::parse(a.2))).collect() }
    }

    /// The defaults with the lines of the file on top. Lines that make no sense are left out. When
    /// two end up on the same keys the first in the table keeps them and the other is turned off.
    pub fn from_file(text: &str) -> Binds {
        let mut binds = Binds::defaults();
        for line in text.lines() {
            let Some((id, value)) = line.split_once('=') else { continue };
            let Some(entry) = binds.entries.iter_mut().find(|e| e.0 == id.trim()) else { continue };
            match value.trim() {
                "none" => entry.1 = None,
                other => {
                    if let Some(combo) = Combo::parse(other) {
                        entry.1 = Some(combo);
                    }
                }
            }
        }
        for i in 0..binds.entries.len() {
            if let Some(combo) = binds.entries[i].1 {
                if binds.entries[..i].iter().any(|e| e.1 == Some(combo)) {
                    binds.entries[i].1 = None;
                }
            }
        }
        binds
    }

    pub fn path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
        Some(base.join("valkyrie").join("keybinds.conf"))
    }

    pub fn load() -> Binds {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Binds::defaults, |t| Binds::from_file(&t))
    }

    /// Which action these keys belong to, if any.
    pub fn find(&self, logo: bool, ctrl: bool, alt: bool, shift: bool, key: u32) -> Option<&'static str> {
        let key = lower(key);
        self.entries
            .iter()
            .find(|(_, c)| *c == Some(Combo { logo, ctrl, alt, shift, key }))
            .map(|e| e.0)
    }

    /// What Settings reads.
    pub fn listing(&self) -> String {
        let mut text = String::new();
        for ((id, combo), (_, label, default)) in self.entries.iter().zip(ACTIONS) {
            let combo = combo.map_or_else(|| "none".to_string(), |c| c.text());
            text.push_str(&format!("{id}\t{label}\t{combo}\t{default}\n"));
        }
        text
    }

    pub fn publish(&self) {
        let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else { return };
        let temporary = dir.join("odin-keys.tmp");
        if let Err(e) = std::fs::write(&temporary, self.listing()).and_then(|()| std::fs::rename(temporary, dir.join("odin-keys"))) {
            tracing::warn!("could not publish the shortcuts: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_round_trip() {
        for text in ["super+return", "super+shift+f", "ctrl+alt+t", "alt+f4", "super+left", "ctrl+period", "super+0"] {
            assert_eq!(Combo::parse(text).map(|c| c.text()).as_deref(), Some(text), "{text}");
        }
        assert_eq!(Combo::parse("Super + Shift + F").map(|c| c.text()).as_deref(), Some("super+shift+f"));
    }

    #[test]
    fn bad_combos_are_refused() {
        for text in ["f", "shift+f", "super", "super+a+b", "super+nonsense", "", "super+f13", "super+1", "super+2", "super+ctrl+left", "ctrl+alt+backspace"] {
            assert_eq!(Combo::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_default_is_valid_and_different() {
        let binds = Binds::defaults();
        assert!(binds.entries.iter().all(|e| e.1.is_some()));
        let mut seen = Vec::new();
        for (id, _, default) in ACTIONS {
            assert!(!seen.contains(default), "{id} repeats {default}");
            seen.push(default);
        }
        let mut ids: Vec<_> = ACTIONS.iter().map(|a| a.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ACTIONS.len());
    }

    #[test]
    fn keys_are_found_by_their_modifiers() {
        let binds = Binds::defaults();
        assert_eq!(binds.find(true, false, false, false, 0xff0d), Some("terminal"));
        assert_eq!(binds.find(true, false, false, false, u32::from(b'F')), Some("maximize"));
        assert_eq!(binds.find(true, false, false, true, u32::from(b'f')), Some("fullscreen"));
        assert_eq!(binds.find(true, false, true, false, u32::from(b's')), Some("screen_reader"));
        assert_eq!(binds.find(true, false, false, false, u32::from(b's')), None);
        assert_eq!(binds.find(false, false, false, false, 0xff0d), None);
    }

    #[test]
    fn the_file_changes_and_turns_off() {
        let binds = Binds::from_file("terminal=ctrl+alt+t\nlock=none\nfiles=nonsense\nunknown=super+z\nbroken line\n");
        assert_eq!(binds.find(false, true, true, false, u32::from(b't')), Some("terminal"));
        assert_eq!(binds.find(true, false, false, false, 0xff0d), None);
        assert_eq!(binds.find(true, false, false, false, u32::from(b'l')), None);
        // A choice that makes no sense keeps the default.
        assert_eq!(binds.find(true, false, false, false, u32::from(b'e')), Some("files"));
    }

    #[test]
    fn the_same_keys_twice_keep_the_first() {
        let binds = Binds::from_file("settings=super+e\n");
        assert_eq!(binds.find(true, false, false, false, u32::from(b'e')), Some("files"));
        let listing = binds.listing();
        assert!(listing.contains("settings\tOpen Settings\tnone\tsuper+i"), "{listing}");
    }

    #[test]
    fn the_listing_has_a_line_for_every_action() {
        let listing = Binds::defaults().listing();
        assert_eq!(listing.lines().count(), ACTIONS.len());
        assert!(listing.contains("terminal\tOpen the terminal\tsuper+return\tsuper+return"));
    }
}
