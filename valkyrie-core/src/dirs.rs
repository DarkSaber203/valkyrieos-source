//! The standard folders, by the XDG rules GLib uses, without GLib.

use std::path::PathBuf;

fn from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn home() -> PathBuf {
    from_env("HOME").unwrap_or_else(|| PathBuf::from("/"))
}

/// `$XDG_CONFIG_HOME`, or `~/.config`.
pub fn config() -> PathBuf {
    from_env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

/// `$XDG_DATA_HOME`, or `~/.local/share`.
pub fn data() -> PathBuf {
    from_env("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
}

/// `$XDG_STATE_HOME`, or `~/.local/state`.
pub fn state() -> PathBuf {
    from_env("XDG_STATE_HOME").unwrap_or_else(|| home().join(".local/state"))
}

/// `$XDG_CACHE_HOME`, or `~/.cache`.
pub fn cache() -> PathBuf {
    from_env("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache"))
}

/// `$XDG_RUNTIME_DIR`, or the cache folder as GLib does when it is missing.
pub fn runtime() -> PathBuf {
    from_env("XDG_RUNTIME_DIR").unwrap_or_else(cache)
}

/// The folders in `$XDG_DATA_DIRS`, or the usual two.
pub fn system_data() -> Vec<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::var("XDG_DATA_DIRS")
        .unwrap_or_default()
        .split(':')
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .collect();
    if dirs.is_empty() {
        vec!["/usr/local/share".into(), "/usr/share".into()]
    } else {
        dirs
    }
}

/// One of the folders in `~/.config/user-dirs.dirs` ("DESKTOP", "PICTURES"...), if set there.
pub fn user_dir(name: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config().join("user-dirs.dirs")).ok()?;
    parse_user_dir(&text, name, &home())
}

/// Reads a line such as `XDG_DESKTOP_DIR="$HOME/Desktop"`.
pub fn parse_user_dir(text: &str, name: &str, home: &std::path::Path) -> Option<PathBuf> {
    let key = format!("XDG_{name}_DIR=");
    let value = text.lines().find_map(|l| l.trim().strip_prefix(&key))?.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    // A folder set to the home folder itself means "not set".
    (path.is_absolute() && path != home).then_some(path)
}

/// The desktop folder: what user-dirs.dirs says, or ~/Desktop.
pub fn desktop() -> PathBuf {
    user_dir("DESKTOP").unwrap_or_else(|| home().join("Desktop"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_dirs_are_read() {
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\nXDG_MUSIC_DIR=\"$HOME/\"\nXDG_PICTURES_DIR=\"/data/pics\"\n";
        let home = std::path::Path::new("/home/a");
        assert_eq!(parse_user_dir(text, "DESKTOP", home), Some("/home/a/Schreibtisch".into()));
        assert_eq!(parse_user_dir(text, "MUSIC", home), None);
        assert_eq!(parse_user_dir(text, "PICTURES", home), Some("/data/pics".into()));
        assert_eq!(parse_user_dir(text, "VIDEOS", home), None);
    }
}
