//! The keyboard shortcuts Odin has in force, and changing them.
//!
//! Odin writes what it uses to `$XDG_RUNTIME_DIR/odin-keys` (see its `binds.rs`). A change is a
//! line `id=super+shift+f` in `keybinds.conf` (`id=none` turns the shortcut off), followed by a
//! `reload`. The names for keys are the ones Odin knows: letters, digits, f1 to f12, return, space,
//! escape, tab, the arrows, home, end, pageup, pagedown, backspace, delete and a few marks.

use std::{fs, path::PathBuf};

use crate::{config, odin};

#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub id: String,
    pub label: String,
    /// "super+shift+f", or "none".
    pub combo: String,
    pub default: String,
}

pub fn parse_listing(text: &str) -> Vec<Shortcut> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some(Shortcut {
                id: fields.next()?.to_string(),
                label: fields.next()?.to_string(),
                combo: fields.next()?.to_string(),
                default: fields.next()?.to_string(),
            })
        })
        .collect()
}

/// What Odin has in force. Empty when Odin is not running or is too old to say.
pub fn listing() -> Vec<Shortcut> {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else { return Vec::new() };
    fs::read_to_string(PathBuf::from(dir).join("odin-keys")).map(|t| parse_listing(&t)).unwrap_or_default()
}

/// "super+shift+f" as "Super + Shift + F".
pub fn pretty(combo: &str) -> String {
    if combo == "none" {
        return "Off".to_string();
    }
    combo
        .split('+')
        .map(|part| match part {
            "super" => "Super".to_string(),
            "ctrl" => "Ctrl".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "pageup" => "Page Up".to_string(),
            "pagedown" => "Page Down".to_string(),
            "backspace" => "Backspace".to_string(),
            other if other.len() <= 2 && other.chars().all(|c| c.is_ascii_alphanumeric()) => other.to_uppercase(),
            other => {
                let mut chars = other.chars();
                chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// A key as GTK names it ("Return", "Page_Up", "F5", "a") in the words Odin uses.
fn key_name(gtk_name: &str) -> Option<String> {
    let name = gtk_name.to_lowercase().replace('_', "");
    let known = [
        "space", "return", "escape", "tab", "backspace", "delete", "home", "left", "up", "right", "down", "pageup", "pagedown",
        "end", "minus", "equal", "comma", "period", "slash", "semicolon", "grave",
    ];
    if known.contains(&name.as_str()) {
        return Some(name);
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_lowercase() || c.is_ascii_digit() => Some(name),
        (Some('f'), Some(_)) if name[1..].parse::<u32>().is_ok_and(|n| (1..=12).contains(&n)) => Some(name),
        _ => None,
    }
}

/// Why keys cannot be a shortcut, or the shortcut they make.
pub fn combo_from(gtk_name: &str, logo: bool, ctrl: bool, alt: bool, shift: bool) -> Result<String, &'static str> {
    let key = key_name(gtk_name).ok_or("That key cannot be used.")?;
    if !(logo || ctrl || alt) {
        return Err("Hold Super, Ctrl or Alt as well.");
    }
    let digit = matches!(key.as_str(), "1" | "2" | "3" | "4");
    if (logo && digit) || (logo && ctrl && matches!(key.as_str(), "left" | "right")) || (ctrl && alt && key == "backspace") {
        return Err("Those keys are fixed.");
    }
    let mut parts = Vec::new();
    for (on, name) in [(logo, "super"), (ctrl, "ctrl"), (alt, "alt"), (shift, "shift")] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.push(key);
    Ok(parts.join("+"))
}

/// Which other shortcut already uses these keys.
pub fn used_by<'a>(list: &'a [Shortcut], id: &str, combo: &str) -> Option<&'a Shortcut> {
    list.iter().find(|s| s.id != id && s.combo == combo)
}

/// The text of keybinds.conf with `id` set to `value`, or put back to the default when None or equal to it.
pub fn with_choice(text: &str, id: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != id))
        .map(String::from)
        .collect();
    if let Some(value) = value {
        lines.push(format!("{id}={value}"));
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn file() -> PathBuf {
    config::directory().join("keybinds.conf")
}

/// Set a shortcut (a combo, or "none"), or give it back its default with None.
pub fn set(shortcut: &Shortcut, combo: Option<&str>) {
    let value = combo.filter(|c| *c != shortcut.default);
    let text = fs::read_to_string(file()).unwrap_or_default();
    let next = with_choice(&text, &shortcut.id, value);
    let _ = fs::create_dir_all(config::directory());
    let temporary = config::directory().join("keybinds.conf.tmp");
    if fs::write(&temporary, next).and_then(|()| fs::rename(&temporary, file())).is_ok() {
        odin::reload();
    }
}

/// Let shortcuts through to this program, so that pressing one can be read.
pub fn capture(on: bool) {
    odin::keys_capture(on);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_is_read() {
        let list = parse_listing("terminal\tOpen the terminal\tsuper+return\tsuper+return\nlock\tLock\tnone\tsuper+l\nbad line\n");
        assert_eq!(list.len(), 2);
        assert_eq!(list[1], Shortcut { id: "lock".into(), label: "Lock".into(), combo: "none".into(), default: "super+l".into() });
    }

    #[test]
    fn combos_are_shown_for_people() {
        assert_eq!(pretty("super+shift+f"), "Super + Shift + F");
        assert_eq!(pretty("super+return"), "Super + Return");
        assert_eq!(pretty("ctrl+alt+pagedown"), "Ctrl + Alt + Page Down");
        assert_eq!(pretty("alt+f4"), "Alt + F4");
        assert_eq!(pretty("none"), "Off");
    }

    #[test]
    fn keys_are_turned_into_combos() {
        assert_eq!(combo_from("Return", true, false, false, false), Ok("super+return".into()));
        assert_eq!(combo_from("F", true, false, false, true), Ok("super+shift+f".into()));
        assert_eq!(combo_from("f", true, false, false, true), Ok("super+shift+f".into()));
        assert_eq!(combo_from("Page_Up", false, true, true, false), Ok("ctrl+alt+pageup".into()));
        assert_eq!(combo_from("F5", false, false, true, false), Ok("alt+f5".into()));
        assert_eq!(combo_from("f", false, false, false, true), Err("Hold Super, Ctrl or Alt as well."));
        assert_eq!(combo_from("1", true, false, false, false), Err("Those keys are fixed."));
        assert_eq!(combo_from("BackSpace", false, true, true, false), Err("Those keys are fixed."));
        assert_eq!(combo_from("exclam", true, false, false, false), Err("That key cannot be used."));
        assert_eq!(combo_from("F13", true, false, false, false), Err("That key cannot be used."));
    }

    #[test]
    fn a_taken_combo_is_found() {
        let list = parse_listing("a\tA\tsuper+e\tsuper+e\nb\tB\tsuper+i\tsuper+i\n");
        assert_eq!(used_by(&list, "b", "super+e").map(|s| s.id.as_str()), Some("a"));
        assert!(used_by(&list, "a", "super+e").is_none());
    }

    #[test]
    fn the_file_is_edited_in_place() {
        let text = "terminal=ctrl+alt+t\nlock=none\n";
        assert_eq!(with_choice(text, "lock", Some("super+l")), "terminal=ctrl+alt+t\nlock=super+l\n");
        assert_eq!(with_choice(text, "terminal", None), "lock=none\n");
        assert_eq!(with_choice("", "files", Some("super+x")), "files=super+x\n");
        assert_eq!(with_choice("files=super+x\n", "files", None), "");
    }
}
