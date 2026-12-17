//! The app launcher's logic: which group each app goes in, the letters of the list, the places,
//! who is signed in, and the second graphics card some laptops have.

use std::path::PathBuf;

use serde::Serialize;

use crate::{desktop, dirs, run};

/// The groups on the left of the apps menu, with their icons.
pub const CATEGORIES: [(&str, &str); 8] = [
    ("Development", "applications-engineering-symbolic"),
    ("Games", "applications-games-symbolic"),
    ("Graphics", "applications-graphics-symbolic"),
    ("Internet", "applications-internet-symbolic"),
    ("Multimedia", "applications-multimedia-symbolic"),
    ("Office", "applications-office-symbolic"),
    ("System", "applications-system-symbolic"),
    ("Utilities", "applications-utilities-symbolic"),
];

/// Which group an app belongs in, from the `Categories=` of its desktop file.
pub fn category_of(categories: &[String]) -> &'static str {
    let has = |wanted: &[&str]| categories.iter().any(|c| wanted.contains(&c.as_str()));
    if has(&["Game"]) {
        "Games"
    } else if has(&["Development"]) {
        "Development"
    } else if has(&["Graphics"]) {
        "Graphics"
    } else if has(&["AudioVideo", "Audio", "Video"]) {
        "Multimedia"
    } else if has(&["Network", "WebBrowser", "Email"]) {
        "Internet"
    } else if has(&["Office"]) {
        "Office"
    } else if has(&["System", "Settings", "PackageManager"]) {
        "System"
    } else {
        "Utilities"
    }
}

/// A name as it is put in order: small letters, accents gone ("Mímir" goes with "mi", before "mpv",
/// not after "z" as its "í" would put it), Norse letters spelled out (ð as d, þ as th, æ as ae).
pub fn sort_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => key.push('a'),
            'æ' => key.push_str("ae"),
            'ç' | 'ć' | 'č' => key.push('c'),
            'ð' | 'ď' | 'đ' => key.push('d'),
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => key.push('e'),
            'ì'..='ï' | 'ī' | 'į' | 'ı' => key.push('i'),
            'ñ' | 'ń' | 'ň' => key.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => key.push('o'),
            'œ' => key.push_str("oe"),
            'ś' | 'š' => key.push('s'),
            'ß' => key.push_str("ss"),
            'þ' => key.push_str("th"),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => key.push('u'),
            'ý' | 'ÿ' => key.push('y'),
            'ź' | 'ż' | 'ž' => key.push('z'),
            c => key.push(c),
        }
    }
    key
}

/// The letter an app is filed under in the list: the first of its sort key, so "Ægir" is under A.
pub fn letter_of(name: &str) -> char {
    sort_key(name).chars().next().filter(|c| c.is_alphabetic()).map_or('#', |c| c.to_uppercase().next().unwrap_or(c))
}

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub category: &'static str,
    pub letter: String,
    pub actions: Vec<desktop::DesktopAction>,
    /// Everything a search looks through, in small letters.
    pub words: String,
}

impl Entry {
    pub fn new(app: &desktop::App) -> Entry {
        Entry {
            id: app.id.clone(),
            name: app.name.clone(),
            comment: app.comment.clone(),
            icon: app.icon.clone(),
            category: category_of(&app.categories),
            letter: letter_of(&app.name).to_string(),
            actions: app.actions.clone(),
            words: format!("{} {} {}", app.name, app.comment, app.keywords.join(" ")).to_lowercase(),
        }
    }
}

/// Every app for the menu, by name.
pub fn entries() -> Vec<Entry> {
    let mut all: Vec<Entry> = desktop::all().iter().map(Entry::new).collect();
    all.sort_by_cached_key(|e| (sort_key(&e.name), e.name.clone()));
    all
}

/// The places tab: home and the usual folders that exist, as (name, icon, folder).
pub fn places() -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut places = vec![("Home", "user-home-symbolic", dirs::home())];
    for (name, icon, key) in [
        ("Documents", "folder-documents-symbolic", "DOCUMENTS"),
        ("Downloads", "folder-download-symbolic", "DOWNLOAD"),
        ("Pictures", "folder-pictures-symbolic", "PICTURES"),
        ("Music", "folder-music-symbolic", "MUSIC"),
        ("Videos", "folder-videos-symbolic", "VIDEOS"),
    ] {
        if let Some(path) = dirs::user_dir(key).filter(|p| p.is_dir()) {
            places.push((name, icon, path));
        }
    }
    places
}

/// Up to two capitals from the name, or the first of the user name.
pub fn initials(full: &str, user: &str) -> String {
    let from_name: String = full.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
    let chosen = if from_name.is_empty() { user.chars().take(1).collect() } else { from_name };
    chosen.to_uppercase()
}

/// The signed-in person's name (from the password file, else the user name) and initials.
pub fn person() -> (String, String) {
    let user = std::env::var("USER").unwrap_or_default();
    // SAFETY: getpwuid's answer is read at once, before any other call could change it.
    let full = unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if entry.is_null() || (*entry).pw_gecos.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr((*entry).pw_gecos).to_string_lossy().split(',').next().unwrap_or("").trim().to_string()
        }
    };
    let shown = if full.is_empty() || full == "Unknown" { user.clone() } else { full.clone() };
    (shown, initials(&full, &user))
}

/// The number of the graphics card that is not the default one but can run programs, from
/// the output of `switcherooctl list` (the switcheroo-control service). `None` on computers
/// with a single card.
pub fn other_gpu(listing: &str) -> Option<u32> {
    let (mut number, mut default, mut discrete) = (None, true, false);
    let mut found = None;
    let close = |number: Option<u32>, default: bool, discrete: bool, found: &mut Option<u32>| {
        if found.is_none() && !default && discrete {
            *found = number;
        }
    };
    for line in listing.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix("Device:") {
            close(number, default, discrete, &mut found);
            number = n.trim().parse().ok();
            (default, discrete) = (true, false);
        } else if let Some(v) = line.strip_prefix("Default:") {
            default = v.trim() == "yes";
        } else if let Some(v) = line.strip_prefix("Discrete:") {
            discrete = v.trim() == "yes";
        }
    }
    close(number, default, discrete, &mut found);
    found
}

/// This computer's second graphics card, if it has one. Takes up to two seconds.
pub fn gpu() -> Option<u32> {
    run::output("timeout", &["2", "switcherooctl", "list"]).and_then(|t| other_gpu(&t))
}

/// Start an app on the second graphics card.
pub fn launch_on_gpu(app: &desktop::App, gpu: u32) {
    run::start("switcherooctl", &["launch", "-g", &gpu.to_string(), "gio", "launch", &app.file.to_string_lossy()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(';').filter(|w| !w.is_empty()).map(String::from).collect()
    }

    #[test]
    fn apps_go_in_the_right_group() {
        assert_eq!(category_of(&words("Game;ArcadeGame;")), "Games");
        assert_eq!(category_of(&words("Development;IDE;Utility;")), "Development");
        assert_eq!(category_of(&words("Network;WebBrowser;")), "Internet");
        assert_eq!(category_of(&words("AudioVideo;Player;")), "Multimedia");
        assert_eq!(category_of(&words("System;Monitor;")), "System");
        assert_eq!(category_of(&[]), "Utilities");
    }

    #[test]
    fn accents_do_not_move_apps_to_the_end() {
        let mut names = vec!["mpv Media Player", "Skaði — Weather", "Mímir — Notes", "Steam", "Ægir", "btop++", "Zed"];
        names.sort_by_key(|n| sort_key(n));
        assert_eq!(names, ["Ægir", "btop++", "Mímir — Notes", "mpv Media Player", "Skaði — Weather", "Steam", "Zed"]);
        assert_eq!(letter_of("Ægir"), 'A');
        assert_eq!(letter_of("Élan"), 'E');
    }

    #[test]
    fn letters_and_initials() {
        assert_eq!(letter_of("alacritty"), 'A');
        assert_eq!(letter_of("7-Zip"), '#');
        assert_eq!(letter_of(""), '#');
        assert_eq!(initials("Ada Lovelace", "ada"), "AL");
        assert_eq!(initials("", "tester"), "T");
    }

    #[test]
    fn finds_the_second_graphics_card() {
        let two = "Device: 0\n  Name: Intel UHD\n  Default: yes\n  Discrete: no\nDevice: 1\n  Name: NVIDIA\n  Default: no\n  Discrete: yes\n";
        assert_eq!(other_gpu(two), Some(1));
        assert_eq!(other_gpu("Device: 0\n  Default: yes\n  Discrete: no\n"), None);
        assert_eq!(other_gpu(""), None);
    }
}
