//! What kind of file something is, read from shared-mime-info (`/usr/share/mime`) the way GIO
//! and Qt read it, without either: the type from the name (`globs2`), else from the first bytes;
//! its description, the types it is a kind of, and an icon the icon theme really has.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

pub const FOLDER: &str = "inode/directory";
pub const UNKNOWN: &str = "application/octet-stream";

fn mime_folders() -> Vec<PathBuf> {
    let mut folders = vec![crate::dirs::data().join("mime")];
    folders.extend(crate::dirs::system_data().into_iter().map(|d| d.join("mime")));
    folders.retain(|f| f.is_dir());
    folders
}

// ---- Names

struct Glob {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

fn parse_globs(text: &str) -> Vec<Glob> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.splitn(4, ':');
            let weight = parts.next()?.parse().ok()?;
            let mime = parts.next()?.to_string();
            let pattern = parts.next()?.to_string();
            let case_sensitive = parts.next().is_some_and(|flags| flags.split(',').any(|f| f == "cs"));
            Some(Glob { weight, mime, pattern, case_sensitive })
        })
        .collect()
}

fn globs() -> &'static [Glob] {
    static GLOBS: OnceLock<Vec<Glob>> = OnceLock::new();
    GLOBS.get_or_init(|| {
        let mut all = Vec::new();
        for folder in mime_folders() {
            all.extend(parse_globs(&fs::read_to_string(folder.join("globs2")).unwrap_or_default()));
        }
        all
    })
}

/// Shell-style matching with `*`, `?` and `[...]`, which is all the patterns use.
fn matches(pattern: &[char], name: &[char]) -> bool {
    match pattern.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|skip| matches(&pattern[1..], &name[skip..])),
        Some('?') => !name.is_empty() && matches(&pattern[1..], &name[1..]),
        Some('[') => {
            let Some(end) = pattern.iter().position(|c| *c == ']') else {
                return name.first() == Some(&'[') && matches(&pattern[1..], &name[1..]);
            };
            let Some(c) = name.first() else { return false };
            let set = &pattern[1..end];
            let mut hit = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    hit |= (set[i]..=set[i + 2]).contains(c);
                    i += 3;
                } else {
                    hit |= set[i] == *c;
                    i += 1;
                }
            }
            hit && matches(&pattern[end + 1..], &name[1..])
        }
        Some(p) => name.first() == Some(p) && matches(&pattern[1..], &name[1..]),
    }
}

fn glob_match<'a>(globs: &'a [Glob], name: &str) -> Option<&'a str> {
    let lower: Vec<char> = name.to_lowercase().chars().collect();
    let exact: Vec<char> = name.chars().collect();
    globs
        .iter()
        .filter(|g| {
            let pattern: Vec<char> =
                if g.case_sensitive { g.pattern.chars().collect() } else { g.pattern.to_lowercase().chars().collect() };
            matches(&pattern, if g.case_sensitive { &exact } else { &lower })
        })
        // The heaviest pattern wins, then the longest (the most particular).
        .max_by_key(|g| (g.weight, g.pattern.len()))
        .map(|g| g.mime.as_str())
}

/// The type a name suggests, if any.
pub fn type_of_name(name: &str) -> Option<&'static str> {
    glob_match(globs(), name)
}

// ---- Contents, for names that say nothing

pub fn looks_like_text(bytes: &[u8]) -> bool {
    if bytes.contains(&0) {
        return false;
    }
    // A character cut off at the end of what was read is fine.
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 >= bytes.len(),
    }
}

fn sniff(head: &[u8]) -> &'static str {
    let starts = |magic: &[u8]| head.starts_with(magic);
    if starts(b"\x89PNG") {
        "image/png"
    } else if starts(b"\xFF\xD8\xFF") {
        "image/jpeg"
    } else if starts(b"GIF8") {
        "image/gif"
    } else if starts(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if starts(b"%PDF") {
        "application/pdf"
    } else if starts(b"\x7FELF") {
        // ET_DYN covers programs built as position independent too; good enough for an icon.
        if head.get(16) == Some(&2) { "application/x-executable" } else { "application/x-sharedlib" }
    } else if starts(b"PK\x03\x04") {
        "application/zip"
    } else if starts(b"\x1F\x8B") {
        "application/gzip"
    } else if starts(b"7z\xBC\xAF") {
        "application/x-7z-compressed"
    } else if starts(b"\xFD7zXZ") {
        "application/x-xz"
    } else if starts(b"\x28\xB5\x2F\xFD") {
        "application/zstd"
    } else if starts(b"#!") {
        "application/x-shellscript"
    } else if head.is_empty() {
        "application/x-zerosize"
    } else if looks_like_text(head) {
        "text/plain"
    } else {
        UNKNOWN
    }
}

/// The type of a file: folders, then the name, then the first bytes.
pub fn type_of(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        // A link to nothing.
        return if path.symlink_metadata().is_ok() { "inode/symlink".into() } else { UNKNOWN.into() };
    };
    if meta.is_dir() {
        return FOLDER.into();
    }
    if !meta.is_file() {
        return "inode/x-special".into();
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(mime) = type_of_name(&name) {
        return mime.into();
    }
    let mut head = [0u8; 512];
    let read = fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    sniff(&head[..read]).into()
}

// ---- What a type is a kind of, and what it is called

fn table(file: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for folder in mime_folders() {
        for line in fs::read_to_string(folder.join(file)).unwrap_or_default().lines() {
            let mut parts = line.splitn(2, [' ', ':']);
            if let (Some(a), Some(b)) = (parts.next(), parts.next()) {
                map.entry(a.to_string()).or_default().push(b.to_string());
            }
        }
    }
    map
}

fn subclasses() -> &'static HashMap<String, Vec<String>> {
    static MAP: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    MAP.get_or_init(|| table("subclasses"))
}

/// The type by every name it goes by (its usual name first), then everything it is a kind of:
/// a Rust file is also plain text, so text editors can open it.
///
/// Every name matters: shared-mime-info renamed some types (MKV is now `video/matroska`, with
/// `video/x-matroska` kept as an alias), and a default or an app may still use either name.
/// Keeping only the usual name made Files open MKV files in mpv when Freyja was the default.
pub fn family(mime: &str) -> Vec<String> {
    static ALIASES: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    static OTHER_NAMES: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    let aliases = ALIASES.get_or_init(|| table("aliases"));
    family_in(mime, aliases, OTHER_NAMES.get_or_init(|| other_names(aliases)), subclasses())
}

/// For each usual name, its other names (sorted), from the aliases table (other name → usual name).
fn other_names(aliases: &HashMap<String, Vec<String>>) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (alias, to) in aliases {
        if let Some(usual) = to.first() {
            map.entry(usual.clone()).or_default().push(alias.clone());
        }
    }
    map.values_mut().for_each(|v| v.sort());
    map
}

fn family_in(
    mime: &str,
    aliases: &HashMap<String, Vec<String>>,
    other_names: &HashMap<String, Vec<String>>,
    subclasses: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    // A type and every other name for it.
    let names = |m: &str| {
        let first = aliases.get(m).and_then(|v| v.first()).map_or(m, String::as_str).to_string();
        let mut all = vec![first.clone()];
        all.extend(other_names.get(&first).into_iter().flatten().cloned());
        all
    };
    let mut out = names(mime);
    let mut i = 0;
    while i < out.len() {
        for parent in subclasses.get(&out[i]).into_iter().flatten() {
            for name in names(parent) {
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        i += 1;
    }
    // Every text is plain text, and everything is a stream of bytes.
    if out[0].starts_with("text/") && !out.iter().any(|m| m == "text/plain") {
        out.push("text/plain".into());
    }
    out
}

fn read_comment(xml: &str, language: Option<&str>) -> Option<String> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(xml);
    let (mut english, mut own) = (None, None);
    let mut inside: Option<Option<String>> = None;
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) if tag.name().as_ref() == b"comment" => {
                let lang = tag
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"xml:lang")
                    .map(|a| String::from_utf8_lossy(&a.value).into_owned());
                inside = Some(lang);
            }
            Event::Text(text) => {
                if let Some(lang) = &inside {
                    let text = text.decode().ok()?.into_owned();
                    match (lang, language) {
                        (None, _) => english = Some(text),
                        (Some(l), Some(wanted)) if l == wanted => own = Some(text),
                        _ => {}
                    }
                }
            }
            Event::End(_) => inside = None,
            Event::Eof => break,
            _ => {}
        }
    }
    own.or(english)
}

/// "Rust source code": what the type is called, in the desktop's language when it has one.
pub fn describe(mime: &str) -> String {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(mime).cloned()) {
        return found;
    }
    let language = crate::i18n::current().map(|c| crate::i18n::LANGUAGES[c]);
    let found = mime_folders()
        .iter()
        .find_map(|folder| fs::read_to_string(folder.join(format!("{mime}.xml"))).ok())
        .and_then(|xml| read_comment(&xml, language))
        .unwrap_or_else(|| if mime == FOLDER { "Folder".into() } else { mime.to_string() });
    if let Ok(mut c) = cache.lock() {
        c.insert(mime.to_string(), found.clone());
    }
    found
}

// ---- Icons

/// The folders of an icon theme and the themes it falls back on, ending with hicolor.
fn theme_folders(theme: &str) -> Vec<PathBuf> {
    let bases: Vec<PathBuf> = std::iter::once(crate::dirs::home().join(".local/share/icons"))
        .chain(crate::dirs::system_data().into_iter().map(|d| d.join("icons")))
        .collect();
    let mut themes = vec![theme.to_string()];
    let mut folders = Vec::new();
    let mut i = 0;
    while i < themes.len() {
        let name = themes[i].clone();
        i += 1;
        // A theme's folder list comes from its index.theme, but its pictures may be in every base:
        // Steam and other programs put theirs in ~/.local/share/icons/hicolor, which has no
        // index.theme of its own.
        let Some(index) = bases.iter().find_map(|b| fs::read_to_string(b.join(&name).join("index.theme")).ok()) else {
            continue;
        };
        let roots: Vec<PathBuf> = bases.iter().map(|b| b.join(&name)).filter(|r| r.is_dir()).collect();
        {
            for line in index.lines() {
                if let Some(list) = line.strip_prefix("Directories=").or_else(|| line.strip_prefix("ScaledDirectories=")) {
                    for d in list.split(',').map(str::trim).filter(|d| !d.is_empty()) {
                        folders.extend(roots.iter().map(|root| root.join(d)));
                    }
                } else if let Some(list) = line.strip_prefix("Inherits=") {
                    for parent in list.split(',').map(str::trim) {
                        if !parent.is_empty() && !themes.iter().any(|t| t == parent) {
                            themes.push(parent.to_string());
                        }
                    }
                }
            }
        }
        if i == themes.len() && !themes.iter().any(|t| t == "hicolor") {
            themes.push("hicolor".into());
        }
    }
    folders.push(PathBuf::from("/usr/share/pixmaps"));
    folders
}

fn ini_value(text: &str, wanted_section: &str, wanted_key: &str) -> Option<String> {
    let mut section = "";
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = rest.trim();
            continue;
        }
        if section.eq_ignore_ascii_case(wanted_section) {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case(wanted_key) {
                    let val = value.trim();
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Detect the host desktop's configured icon theme when running outside ValkyrieOS.
fn host_icon_theme(config_dir: &std::path::Path) -> Option<String> {
    if let Ok(text) = fs::read_to_string(config_dir.join("kdeglobals")) {
        if let Some(theme) = ini_value(&text, "Icons", "Theme") {
            return Some(theme);
        }
    }
    for rel in ["gtk-3.0/settings.ini", "gtk-4.0/settings.ini"] {
        if let Ok(text) = fs::read_to_string(config_dir.join(rel)) {
            if let Some(theme) = ini_value(&text, "Settings", "gtk-icon-theme-name") {
                return Some(theme);
            }
        }
    }
    if let Ok(text) = fs::read_to_string(config_dir.join("qt6ct/qt6ct.conf")) {
        if let Some(theme) = ini_value(&text, "Appearance", "icon_theme") {
            return Some(theme);
        }
    }
    None
}

/// The icon theme Qt programs use: Papirus inside ValkyrieOS, or the host desktop's own icon
/// theme when running standalone (e.g. Yggdrasil on KDE Plasma / CachyOS / GNOME).
pub fn icon_theme() -> String {
    if crate::theme::in_valkyrie_session() {
        let settings = crate::config::Settings::load();
        return if settings.theme == "light" { "Papirus-Light" } else { "Papirus-Dark" }.to_string();
    }
    if let Some(theme) = host_icon_theme(&crate::dirs::config()) {
        return theme;
    }
    for fallback in ["breeze-dark", "breeze", "Adwaita", "Papirus-Dark", "hicolor"] {
        if Path::new("/usr/share/icons").join(fallback).is_dir() {
            return fallback.to_string();
        }
    }
    "hicolor".to_string()
}

/// Whether the icon theme has an icon by this name.
pub fn has_icon(name: &str) -> bool {
    static FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    static KNOWN: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(answer) = known.lock().ok().and_then(|k| k.get(name).copied()) {
        return answer;
    }
    let folders = FOLDERS.get_or_init(|| theme_folders(&icon_theme()));
    let answer = folders
        .iter()
        .any(|f| ["svg", "png", "xpm"].iter().any(|ext| f.join(format!("{name}.{ext}")).exists()));
    if let Ok(mut k) = known.lock() {
        k.insert(name.to_string(), answer);
    }
    answer
}

/// Resolve an icon name to a real file in the active icon theme (including its inherited themes).
/// This is useful to clients which cannot rely on Qt's theme lookup for an arbitrary data tile.
pub fn theme_icon_file(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let direct = Path::new(name);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    if name.contains('/') {
        return None;
    }
    static FILES: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    let cache = FILES.get_or_init(Mutex::default);
    let theme = icon_theme();
    let key = format!("{theme}\0{name}");
    if let Some(result) = cache.lock().ok().and_then(|files| files.get(&key).cloned()) {
        return result;
    }
    let folders = theme_folders(&theme);
    let extensions = if Path::new(name).extension().is_some() { vec![""] } else { vec![".svg", ".png", ".xpm"] };
    let result = folders.iter().find_map(|folder| {
        extensions.iter().find_map(|extension| {
            let candidate = folder.join(format!("{name}{extension}"));
            candidate.is_file().then_some(candidate)
        })
    });
    if let Ok(mut files) = cache.lock() {
        files.insert(key, result.clone());
    }
    result
}

/// An app's icon as something every desktop program can show: a name stays a name, except
/// when the picture is only in the user's own icon folder (Steam's `steam_icon_<id>` games,
/// for instance), which then becomes the picture's path.
pub fn app_icon(name: &str) -> String {
    static FOUND: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    if name.is_empty() || name.contains('/') {
        return name.to_string();
    }
    let found = FOUND.get_or_init(Mutex::default);
    if let Some(answer) = found.lock().ok().and_then(|f| f.get(name).cloned()) {
        return answer;
    }
    let own = crate::dirs::home().join(".local/share/icons/hicolor");
    let answer = user_icon_file(&own, name).map_or_else(|| name.to_string(), |p| p.to_string_lossy().into_owned());
    if let Ok(mut f) = found.lock() {
        f.insert(name.to_string(), answer.clone());
    }
    answer
}

/// The largest picture of an icon in one hicolor-style folder (`<size>/apps/<name>.png`).
fn user_icon_file(hicolor: &std::path::Path, name: &str) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    for entry in fs::read_dir(hicolor).ok()?.flatten() {
        let folder = entry.file_name().to_string_lossy().into_owned();
        let size = if folder == "scalable" { 4096 } else { folder.split('x').next()?.parse().unwrap_or(0) };
        for ext in ["svg", "png"] {
            let file = entry.path().join("apps").join(format!("{name}.{ext}"));
            if file.is_file() && best.as_ref().is_none_or(|(s, _)| size > *s) {
                best = Some((size, file));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The name of an icon for the type that the icon theme really has.
pub fn icon(mime: &str) -> String {
    static GENERIC: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    static OWN: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    let generic = GENERIC.get_or_init(|| table("generic-icons"));
    let own = OWN.get_or_init(|| table("icons"));
    let mut wanted: Vec<String> = Vec::new();
    for kind in family(mime) {
        wanted.extend(own.get(&kind).into_iter().flatten().cloned());
        wanted.push(kind.replace('/', "-"));
        wanted.extend(generic.get(&kind).into_iter().flatten().cloned());
    }
    let media = mime.split('/').next().unwrap_or_default();
    wanted.push(format!("{media}-x-generic"));
    wanted.push(if media == "text" { "text-x-generic" } else { "application-x-generic" }.into());
    wanted.push("unknown".into());
    wanted.into_iter().find(|name| has_icon(name)).unwrap_or_else(|| "text-x-generic".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_keeps_every_name() {
        let map = |pairs: &[(&str, &str)]| {
            let mut m: HashMap<String, Vec<String>> = HashMap::new();
            for (a, b) in pairs {
                m.entry(a.to_string()).or_default().push(b.to_string());
            }
            m
        };
        let aliases = map(&[("video/x-matroska", "video/matroska"), ("application/x-rust", "text/rust")]);
        let subclasses = map(&[("text/rust", "text/plain")]);
        let others = other_names(&aliases);
        let family = |m| family_in(m, &aliases, &others, &subclasses);
        assert_eq!(family("video/x-matroska"), ["video/matroska", "video/x-matroska"]);
        assert_eq!(family("video/matroska"), ["video/matroska", "video/x-matroska"]);
        assert_eq!(family("text/rust"), ["text/rust", "application/x-rust", "text/plain"]);
    }

    #[test]
    fn user_icons_pick_the_largest_picture() {
        let dir = std::env::temp_dir().join(format!("valkyrie-icons-{}", std::process::id()));
        for size in ["32x32", "256x256", "48x48"] {
            fs::create_dir_all(dir.join(size).join("apps")).unwrap();
            fs::write(dir.join(size).join("apps/steam_icon_1.png"), b"png").unwrap();
        }
        assert_eq!(user_icon_file(&dir, "steam_icon_1"), Some(dir.join("256x256/apps/steam_icon_1.png")));
        assert_eq!(user_icon_file(&dir, "missing"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patterns() {
        let m = |p: &str, n: &str| matches(&p.chars().collect::<Vec<_>>(), &n.chars().collect::<Vec<_>>());
        assert!(m("*.rs", "main.rs"));
        assert!(!m("*.rs", "main.rsx"));
        assert!(m("*.[1-9]", "ls.1"));
        assert!(!m("*.[1-9]", "ls.x"));
        assert!(m("Makefile", "Makefile"));
        assert!(m("README*", "README.md"));
        assert!(m("?.c", "a.c"));
    }

    #[test]
    fn heaviest_then_longest_pattern_wins() {
        let globs = parse_globs("50:text/plain:*.txt\n50:application/x-compressed-tar:*.tar.gz\n50:application/gzip:*.gz\n40:text/x-readme:README*\n50:text/x-makefile:Makefile:cs\n");
        assert_eq!(glob_match(&globs, "notes.TXT"), Some("text/plain"));
        assert_eq!(glob_match(&globs, "a.tar.gz"), Some("application/x-compressed-tar"));
        assert_eq!(glob_match(&globs, "a.gz"), Some("application/gzip"));
        assert_eq!(glob_match(&globs, "makefile"), None);
        assert_eq!(glob_match(&globs, "Makefile"), Some("text/x-makefile"));
        assert_eq!(glob_match(&globs, "README.md"), Some("text/x-readme"));
    }

    #[test]
    fn contents_when_the_name_says_nothing() {
        assert_eq!(sniff(b"\x89PNG\r\n"), "image/png");
        assert_eq!(sniff(b"#!/bin/sh\necho"), "application/x-shellscript");
        assert_eq!(sniff("plain words, ünïcode".as_bytes()), "text/plain");
        assert_eq!(sniff(b"\x00\x01\x02"), UNKNOWN);
        assert_eq!(sniff(b""), "application/x-zerosize");
        // A character cut in two at the end of what was read.
        assert!(looks_like_text(&"aé".as_bytes()[..2]));
    }

    #[test]
    fn host_icon_theme_reads_kdeglobals_and_gtk() {
        let dir = std::env::temp_dir().join(format!("valkyrie-host-theme-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("gtk-3.0")).unwrap();
        fs::write(dir.join("gtk-3.0/settings.ini"), "[Settings]\ngtk-icon-theme-name=Adwaita\n").unwrap();
        assert_eq!(host_icon_theme(&dir).as_deref(), Some("Adwaita"));

        fs::write(dir.join("kdeglobals"), "[General]\nName=Breeze\n\n[Icons]\nTheme=breeze-dark\n").unwrap();
        assert_eq!(host_icon_theme(&dir).as_deref(), Some("breeze-dark"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn descriptions_prefer_the_language() {
        let xml = r#"<mime-type type="text/x"><comment>Rust source code</comment><comment xml:lang="de">Rust-Quelltext</comment></mime-type>"#;
        assert_eq!(read_comment(xml, None).as_deref(), Some("Rust source code"));
        assert_eq!(read_comment(xml, Some("de")).as_deref(), Some("Rust-Quelltext"));
        assert_eq!(read_comment(xml, Some("fr")).as_deref(), Some("Rust source code"));
    }
}
