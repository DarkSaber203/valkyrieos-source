//! User profile photos: bundled stock avatars, lookup for SDDM / AccountsService / ~/.face,
//! and URL helpers with cache-busting timestamps so Qt Image items reload after changes.

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub const ACCOUNTS_ICONS_DIR: &str = "/var/lib/AccountsService/icons";
pub const STOCK_AVATARS_DIR: &str = "/usr/share/valkyrieos/avatars";

/// Login name for the current UID, reading passwd directly with `$USER` fallback.
pub fn current_user() -> String {
    // SAFETY: getuid() is always safe; getpwuid() returns either null or a valid passwd pointer.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if !entry.is_null() && !(*entry).pw_name.is_null() {
            return std::ffi::CStr::from_ptr((*entry).pw_name).to_string_lossy().into_owned();
        }
    }
    std::env::var("USER").unwrap_or_default()
}

/// The system-wide icon path that SDDM and AccountsService read for `user`.
pub fn system_path(user: &str) -> PathBuf {
    Path::new(ACCOUNTS_ICONS_DIR).join(user)
}

/// Home directory for `user` from `/etc/passwd`, or `$HOME` when `user` matches `$USER`.
fn home_for(user: &str) -> Option<PathBuf> {
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let mut fields = line.split(':');
            if fields.next() == Some(user) {
                if let Some(home) = fields.nth(4).filter(|h| !h.is_empty()) {
                    return Some(PathBuf::from(home));
                }
            }
        }
    }
    if std::env::var("USER").ok().as_deref() == Some(user) {
        return std::env::var_os("HOME").map(PathBuf::from);
    }
    None
}

fn non_empty_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Locate the profile photo for `user`: `/var/lib/AccountsService/icons/USER` first (SDDM's path),
/// then `~/.face` and `~/.face.icon`.
pub fn path_for(user: &str) -> Option<PathBuf> {
    if user.is_empty() || user.contains(['/', '\0']) {
        return None;
    }
    let sys = system_path(user);
    if non_empty_file(&sys) {
        return Some(sys);
    }
    if let Some(home) = home_for(user) {
        for name in [".face", ".face.icon"] {
            let candidate = home.join(name);
            if non_empty_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Convert a local file path to a `file://` URL with a `?t=<mtime>` query so QML Image caches
/// refresh immediately when the file is replaced in place.
pub fn file_url_with_stamp(path: &Path) -> String {
    let mut out = String::from("file://");
    for byte in path.to_string_lossy().as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(*byte as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    if let Ok(stamp) = fs::metadata(path)
        .and_then(|m| m.modified())
        .and_then(|t| t.duration_since(UNIX_EPOCH).map_err(|e| std::io::Error::other(e.to_string())))
    {
        out.push_str(&format!("?t={}.{}", stamp.as_secs(), stamp.subsec_millis()));
    }
    out
}

/// URL for `user`'s current profile picture, or an empty string if none is set.
pub fn url_for(user: &str) -> String {
    path_for(user).map(|p| file_url_with_stamp(&p)).unwrap_or_default()
}

/// A ready-made profile picture shipped in `/usr/share/valkyrieos/avatars`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockAvatar {
    pub name: String,
    pub path: PathBuf,
}

fn display_name(stem: &str) -> String {
    let clean = stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '_');
    let mut chars = clean.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => stem.to_string(),
    }
}

/// Bundled ready-made pictures from `dir` (default `/usr/share/valkyrieos/avatars`), sorted by file name.
pub fn stock_in(dir: &Path) -> Vec<StockAvatar> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("avatar");
            StockAvatar { name: display_name(stem), path }
        })
        .collect()
}

pub fn stock() -> Vec<StockAvatar> {
    stock_in(Path::new(STOCK_AVATARS_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_strip_order_prefixes() {
        assert_eq!(display_name("01-valkyrie"), "Valkyrie");
        assert_eq!(display_name("08-nebula"), "Nebula");
        assert_eq!(display_name("aurora"), "Aurora");
    }

    #[test]
    fn rejects_unsafe_user_names() {
        assert!(path_for("").is_none());
        assert!(path_for("../etc/passwd").is_none());
    }

    #[test]
    fn lists_stock_avatars_sorted_and_filters_non_images() {
        let dir = std::env::temp_dir().join(format!("valkyrie-avatars-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("02-aurora.png"), b"png").unwrap();
        fs::write(dir.join("01-valkyrie.png"), b"png").unwrap();
        fs::write(dir.join("notes.txt"), b"ignore").unwrap();

        let list = stock_in(&dir);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Valkyrie");
        assert_eq!(list[1].name, "Aurora");
        let _ = fs::remove_dir_all(&dir);
    }
}
