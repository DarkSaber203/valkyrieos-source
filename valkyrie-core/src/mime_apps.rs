//! Which app opens which kind of file: `mimeapps.list`, as the freedesktop.org standard has it
//! (what GIO's default apps read and write).

use std::{fs, path::PathBuf};

use crate::{desktop, dirs};

const GROUP: &str = "[Default Applications]";

/// A single freedesktop MIME type suitable for a default association.
pub fn valid_mime(mime: &str) -> bool {
    let Some((major, minor)) = mime.split_once('/') else { return false };
    let token = |part: &str| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&c))
    };
    !minor.contains('/') && token(major) && token(minor)
}

/// The lists that are read, most important first. Ours is the first one, and the only one written.
fn lists() -> Vec<PathBuf> {
    let mut all = vec![dirs::config().join("mimeapps.list")];
    all.push(PathBuf::from("/etc/xdg/mimeapps.list"));
    all.push(dirs::data().join("applications/mimeapps.list"));
    all.extend(dirs::system_data().into_iter().map(|d| d.join("applications/mimeapps.list")));
    all
}

/// The desktop file ids (with `.desktop`) listed for `mime` in one file's default group.
pub fn defaults_in(text: &str, mime: &str) -> Vec<String> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == GROUP;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == mime {
                return value.split(';').map(str::trim).filter(|v| !v.is_empty()).map(String::from).collect();
            }
        }
    }
    Vec::new()
}

/// `text` with `mime` set to `app` in the default group, which is added when missing.
pub fn with_default(text: &str, mime: &str, app: &str) -> String {
    let line = format!("{mime}={app};");
    let mut out: Vec<String> = Vec::new();
    let (mut inside, mut done, mut seen_group) = (false, false, false);
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            if inside && !done {
                out.push(line.clone());
                done = true;
            }
            inside = trimmed == GROUP;
            seen_group |= inside;
        } else if inside && trimmed.split_once('=').is_some_and(|(k, _)| k.trim() == mime) {
            if !done {
                out.push(line.clone());
                done = true;
            }
            continue;
        }
        out.push(raw.to_string());
    }
    if !done {
        if !seen_group {
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(GROUP.to_string());
        }
        out.push(line);
    }
    out.join("\n") + "\n"
}

/// The installed apps that say they open `mime`, by name.
pub fn apps_for(mime: &str) -> Vec<desktop::App> {
    desktop::everything().into_iter().filter(|a| a.mime.iter().any(|m| m == mime)).collect()
}

/// The id (without `.desktop`) of the app that opens `mime` now, if one is chosen and installed.
pub fn default_for(mime: &str) -> Option<String> {
    let installed = desktop::everything();
    lists().iter().find_map(|file| {
        let text = fs::read_to_string(file).ok()?;
        defaults_in(&text, mime).into_iter().find_map(|id| {
            let id = id.strip_suffix(".desktop").unwrap_or(&id).to_string();
            installed.iter().any(|a| a.id == id).then_some(id)
        })
    })
}

/// Make `app_id` (without `.desktop`) open each of `mimes`.
pub fn set_default(mimes: &[&str], app_id: &str) -> std::io::Result<()> {
    if mimes.iter().any(|mime| !valid_mime(mime)) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid MIME type"));
    }
    if app_id.is_empty() || app_id.chars().any(|c| matches!(c, ';' | '=' | '\n' | '\r')) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid desktop application id"));
    }
    let file = dirs::config().join("mimeapps.list");
    let mut text = fs::read_to_string(&file).unwrap_or_default();
    for mime in mimes {
        text = with_default(&text, mime, &format!("{app_id}.desktop"));
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, text)
}

/// Remove this user's defaults for these MIME types, allowing lower-priority system defaults to apply.
pub fn unset_defaults(mimes: &[&str]) -> std::io::Result<()> {
    if mimes.iter().any(|mime| !valid_mime(mime)) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid MIME type"));
    }
    let file = dirs::config().join("mimeapps.list");
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut inside = false;
    let mut changed = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == GROUP;
            lines.push(line.to_string());
            continue;
        }
        if inside && trimmed.split_once('=').is_some_and(|(key, _)| mimes.contains(&key.trim())) {
            changed = true;
            continue;
        }
        lines.push(line.to_string());
    }
    if changed {
        let mut output = lines.join("\n");
        if text.ends_with('\n') {
            output.push('\n');
        }
        fs::write(file, output)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_and_writing_the_list() {
        let text = "[Added Associations]\ntext/plain=a.desktop;\n[Default Applications]\ntext/html=firefox.desktop;chromium.desktop;\n";
        assert_eq!(defaults_in(text, "text/html"), ["firefox.desktop", "chromium.desktop"]);
        assert!(defaults_in(text, "text/plain").is_empty());
        let changed = with_default(text, "text/html", "vivaldi.desktop");
        assert_eq!(defaults_in(&changed, "text/html"), ["vivaldi.desktop"]);
        assert!(changed.contains("[Added Associations]\ntext/plain=a.desktop;"));
        let added = with_default(&changed, "image/png", "viewer.desktop");
        assert_eq!(defaults_in(&added, "image/png"), ["viewer.desktop"]);
        assert_eq!(defaults_in(&added, "text/html"), ["vivaldi.desktop"]);
        let fresh = with_default("", "inode/directory", "files.desktop");
        assert_eq!(fresh, "[Default Applications]\ninode/directory=files.desktop;\n");
        // A group that is not the last one gets the line before the next group starts.
        let middle = with_default("[Default Applications]\na/b=x.desktop;\n[Other]\nk=v\n", "c/d", "y.desktop");
        assert_eq!(middle, "[Default Applications]\na/b=x.desktop;\nc/d=y.desktop;\n[Other]\nk=v\n");
    }
}
