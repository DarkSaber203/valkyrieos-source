//! Typing Chinese, Japanese and Korean. fcitx5 does the converting; Odin lets it put its
//! candidate list beside the text cursor. This writes fcitx5's list of inputs from what was chosen
//! in Settings.

use std::{fs, path::PathBuf, process::Command};

/// An input method fcitx5 can offer: its id in fcitx5, and the name shown in Settings.
pub const ENGINES: [(&str, &str); 3] =
    [("pinyin", "Chinese (Pinyin)"), ("mozc", "Japanese (Mozc)"), ("hangul", "Korean (Hangul)")];

/// Whether the package that provides an engine is installed.
pub fn installed(id: &str) -> bool {
    std::path::Path::new("/usr/share/fcitx5/inputmethod").join(format!("{id}.conf")).exists()
}

/// fcitx5's name for a plain keyboard layout.
fn keyboard(layout: &str, variant: &str) -> String {
    let layout = if layout.is_empty() { "us" } else { layout };
    if variant.is_empty() { format!("keyboard-{layout}") } else { format!("keyboard-{layout}-{variant}") }
}

/// The contents of ~/.config/fcitx5/profile: the keyboard first, so typing starts out as usual,
/// then each chosen engine, which Ctrl + Space moves between.
pub fn profile(layout: &str, variant: &str, engines: &[String]) -> String {
    let first = keyboard(layout.split(',').next().unwrap_or_default(), variant.split(',').next().unwrap_or_default());
    let mut text = format!("[Groups/0]\nName=Default\nDefault Layout={}\nDefaultIM={first}\n", layout.split(',').next().filter(|l| !l.is_empty()).unwrap_or("us"));
    let items = std::iter::once(first.as_str()).chain(engines.iter().map(String::as_str));
    for (number, name) in items.enumerate() {
        text.push_str(&format!("\n[Groups/0/Items/{number}]\nName={name}\nLayout=\n"));
    }
    text.push_str("\n[GroupOrder]\n0=Default\n");
    text
}

fn profile_path() -> PathBuf {
    crate::dirs::config().join("fcitx5").join("profile")
}

/// Write the profile and start, reload or stop fcitx5 to match.
pub fn apply(layout: &str, variant: &str, engines: &[String]) {
    let path = profile_path();
    if !engines.is_empty() {
        if let Some(directory) = path.parent() {
            let _ = fs::create_dir_all(directory);
        }
        if let Err(e) = fs::write(&path, profile(layout, variant, engines)) {
            eprintln!("could not write the input method list: {e}");
        }
    }
    let _ = Command::new("valkyrie-input-methods").arg("apply").spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_comes_first_and_each_engine_follows() {
        let text = profile("us,de", ",neo", &["pinyin".into(), "mozc".into()]);
        assert!(text.contains("DefaultIM=keyboard-us\n"));
        assert!(text.contains("[Groups/0/Items/0]\nName=keyboard-us\n"));
        assert!(text.contains("[Groups/0/Items/1]\nName=pinyin\n"));
        assert!(text.contains("[Groups/0/Items/2]\nName=mozc\n"));
        assert!(text.ends_with("[GroupOrder]\n0=Default\n"));
        // A variant belongs to its layout.
        assert!(profile("de", "neo", &[]).contains("Name=keyboard-de-neo\n"));
        // The system default layout means US.
        assert!(profile("", "", &["hangul".into()]).contains("Default Layout=us\n"));
    }
}
