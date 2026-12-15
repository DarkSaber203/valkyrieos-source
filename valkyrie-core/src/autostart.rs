//! Apps started when you log in: the `.desktop` files in `~/.config/autostart`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{desktop, dirs, fileops, run as system};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub file: PathBuf,
    pub name: String,
    pub command: String,
    pub enabled: bool,
}

pub fn directory() -> PathBuf {
    dirs::config().join("autostart")
}

/// The lines of the `[Desktop Entry]` group as key and value.
fn main_group(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut inside = false;
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            return None;
        }
        let (key, value) = line.split_once('=').filter(|_| inside)?;
        Some((key.trim(), value.trim()))
    })
}

fn read(file: &Path) -> Option<Entry> {
    let text = fs::read_to_string(file).ok()?;
    let value = |wanted: &str| main_group(&text).find(|(key, _)| *key == wanted).map(|(_, v)| v.to_string());
    Some(Entry {
        file: file.to_path_buf(),
        name: value("Name").unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
        command: value("Exec")?,
        enabled: value("Hidden").as_deref() != Some("true"),
    })
}

fn list_in(directory: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter_map(|p| read(&p))
        .collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

pub fn list() -> Vec<Entry> {
    list_in(&directory())
}

/// Switch an entry on or off by writing `Hidden=` in its main group.
pub fn set_enabled(file: &Path, enabled: bool) -> io::Result<()> {
    let text = fs::read_to_string(file)?;
    let mut lines: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim().starts_with('[') {
            inside = line.trim() == "[Desktop Entry]";
        }
        if !(inside && line.split_once('=').is_some_and(|(key, _)| key.trim() == "Hidden")) {
            lines.push(line);
        }
    }
    if !enabled {
        let after = lines.iter().position(|l| l.trim() == "[Desktop Entry]").map_or(0, |at| at + 1);
        lines.insert(after, "Hidden=true");
    }
    fs::write(file, lines.join("\n") + "\n")
}

/// Add an installed app, given its launcher file.
pub fn add(desktop_file: &Path) -> io::Result<()> {
    let directory = directory();
    fs::create_dir_all(&directory)?;
    let name = desktop_file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let copy = directory.join(&name);
    let copy = if copy.exists() { fileops::free_name(&directory, &name) } else { copy };
    fs::write(copy, fs::read(desktop_file)?)
}

/// The words of an `Exec=` line, without the `%f`-style places for files.
pub fn arguments(command: &str) -> Vec<String> {
    desktop::exec_words(command)
        .into_iter()
        .filter(|word| !(word.len() == 2 && word.starts_with('%') && word != "%%"))
        .map(|word| word.replace("%%", "%"))
        .collect()
}

/// Start everything that is switched on. Odin asks for this once, at log in.
pub fn run() {
    for entry in list().into_iter().filter(|e| e.enabled) {
        let words = arguments(&entry.command);
        let Some((program, rest)) = words.split_first() else { continue };
        let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
        system::start(program, &rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_off_and_on() {
        let folder = std::env::temp_dir().join(format!("valkyrie-autostart-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("chat.desktop");
        fs::write(&file, "[Desktop Entry]\nName=Chat\nExec=chat --quiet %U\n[Desktop Action new]\nName=Other\nHidden=true\n")
            .unwrap();
        let entry = &list_in(&folder)[0];
        assert_eq!((entry.name.as_str(), entry.enabled), ("Chat", true));
        assert_eq!(arguments(&entry.command), ["chat", "--quiet"]);
        set_enabled(&file, false).unwrap();
        assert!(!list_in(&folder)[0].enabled);
        set_enabled(&file, true).unwrap();
        assert!(list_in(&folder)[0].enabled);
        // The other group's own line is left alone.
        assert!(fs::read_to_string(&file).unwrap().ends_with("Hidden=true\n"));
        fs::remove_dir_all(folder).unwrap();
    }
}
