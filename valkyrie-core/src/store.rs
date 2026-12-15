//! The Store's knowledge, with no toolkit: the catalogue of applications from the Arch and
//! CachyOS repositories and Flathub (AppStream), search, the AUR, what is installed and what can
//! be updated. Installing and removing happen in the Qt program, through `valkyrie-store-helper`
//! for the repositories (it needs administrator rights) and as the person for Flathub and the AUR.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{appstream, run::output};

/// Where an application comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The Arch and CachyOS repositories, through pacman.
    Repo,
    Flathub,
    /// The Arch User Repository: packages people submit, built on this computer.
    Aur,
}

impl Source {
    pub fn word(self) -> &'static str {
        match self {
            Source::Repo => "repo",
            Source::Flathub => "flathub",
            Source::Aur => "aur",
        }
    }

    pub fn from_word(word: &str) -> Option<Source> {
        match word {
            "repo" => Some(Source::Repo),
            "flathub" => Some(Source::Flathub),
            "aur" => Some(Source::Aur),
            _ => None,
        }
    }
}

/// An application or package the Store can show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    pub source: Option<Source>,
    /// The pacman package, Flatpak id or AUR package.
    pub package: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub icon_name: String,
    pub icon_file: Option<PathBuf>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub desktop_id: String,
    pub homepage: String,
    pub license: String,
    pub developer: String,
    /// Known for search results from pacman and the AUR.
    pub version: String,
    /// AUR only: votes, and whether it is flagged out of date.
    pub votes: u32,
    pub out_of_date: bool,
    /// A program for the terminal, with no window to open.
    pub console: bool,
}

impl Listing {
    /// "repo:firefox", "flathub:com.spotify.Client", "aur:yay-bin".
    pub fn key(&self) -> String {
        format!("{}:{}", self.source.map_or("?", Source::word), self.package)
    }

    fn from_component(c: appstream::Component, source: Source) -> Listing {
        let package = if source == Source::Flathub { c.flatpak } else { c.package };
        let desktop_id = if c.desktop_id.is_empty() && source == Source::Flathub {
            c.id.trim_end_matches(".desktop").to_string()
        } else {
            c.desktop_id
        };
        Listing {
            source: Some(source),
            package,
            name: c.name,
            summary: c.summary,
            description: c.description,
            icon_name: c.icon_name,
            icon_file: c.icon_file,
            categories: c.categories,
            keywords: c.keywords,
            desktop_id,
            homepage: c.homepage,
            license: c.license,
            developer: c.developer,
            console: c.console,
            ..Listing::default()
        }
    }
}

/// Split a key into its source and package, checking the package name.
pub fn parse_key(key: &str) -> Option<(Source, String)> {
    let (word, package) = key.split_once(':')?;
    let source = Source::from_word(word)?;
    let ok = match source {
        Source::Flathub => valid_flatpak(package),
        _ => valid_package(package),
    };
    ok.then(|| (source, package.to_string()))
}

/// A pacman or AUR package name: lower case letters, digits and `@._+-`, not starting with `-`.
pub fn valid_package(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with(['-', '.'])
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "@._+-".contains(c))
}

/// A Flatpak application id: reverse-DNS, at least three parts, each starting with a letter or
/// `_` (so it can never be read as an option) and made of letters, digits, `_` and `-`.
pub fn valid_flatpak(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 3
        && id.len() <= 255
        && parts.iter().all(|p| {
            p.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

// ---- The catalogue

/// The Arch catalogue's files, from `archlinux-appstream-data`.
const ARCH_XML: &str = "/usr/share/swcatalog/xml";
const ARCH_ICONS: &str = "/usr/share/swcatalog/icons/{origin}";

/// The folders Flathub's catalogue is kept in: the person's own Flatpak setup first, then the
/// system's.
pub fn flathub_folders() -> Vec<PathBuf> {
    vec![
        crate::dirs::data().join("flatpak/appstream/flathub/x86_64/active"),
        PathBuf::from("/var/lib/flatpak/appstream/flathub/x86_64/active"),
    ]
}

/// The language codes to look for in catalogues: "de_DE.UTF-8" gives de_DE, de.
pub fn languages() -> Vec<String> {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("").to_string();
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        return Vec::new();
    }
    let mut out = vec![lang.clone()];
    if let Some((short, _)) = lang.split_once('_') {
        out.push(short.to_string());
    }
    out
}

/// Every application the repositories and Flathub offer. Slow (a second or two): call it off
/// the interface thread.
pub fn catalogue() -> Vec<Listing> {
    let languages = languages();
    let mut all = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(ARCH_XML).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    for file in files {
        if let Some(xml) = appstream::read_file(&file) {
            let found = appstream::parse(&xml, Path::new(ARCH_ICONS), &languages);
            all.extend(found.into_iter().map(|c| Listing::from_component(c, Source::Repo)));
        }
    }
    for folder in flathub_folders() {
        let Some(xml) = ["appstream.xml.gz", "appstream.xml"].iter().find_map(|f| appstream::read_file(&folder.join(f))) else {
            continue;
        };
        let found = appstream::parse(&xml, &folder.join("icons"), &languages);
        all.extend(found.into_iter().map(|c| Listing::from_component(c, Source::Flathub)));
        // The person's catalogue is the newer one when both exist.
        break;
    }
    one_per_package(all)
}

/// One listing per package. A package with several applications (LibreOffice has Writer,
/// Calc, …) is shown as the one with the shortest name, which is the package's own ("LibreOffice").
pub fn one_per_package(all: Vec<Listing>) -> Vec<Listing> {
    let mut out: Vec<Listing> = Vec::with_capacity(all.len());
    let mut index = std::collections::HashMap::new();
    for listing in all {
        match index.get(&listing.key()) {
            Some(&i) => {
                let kept: &mut Listing = &mut out[i];
                if listing.name.chars().count() < kept.name.chars().count() {
                    *kept = listing;
                }
            }
            None => {
                index.insert(listing.key(), out.len());
                out.push(listing);
            }
        }
    }
    out
}

/// How old the Flathub catalogue on this computer is; `None` when there is none.
pub fn flathub_catalogue_age() -> Option<std::time::Duration> {
    flathub_folders()
        .iter()
        .flat_map(|folder| ["appstream.xml.gz", "appstream.xml"].map(|f| folder.join(f)))
        .filter_map(|file| std::fs::metadata(file).and_then(|m| m.modified()).ok())
        .max()
        .map(|time| time.elapsed().unwrap_or_default())
}

/// The places in the sidebar: id, name, icon and the AppStream categories they gather.
pub const SECTIONS: [(&str, &str, &str, &[&str]); 9] = [
    ("games", "Games", "applications-games-symbolic", &["Game"]),
    ("internet", "Internet", "web-browser-symbolic", &["Network", "WebBrowser", "Email", "Chat", "InstantMessaging"]),
    ("media", "Music & Video", "applications-multimedia-symbolic", &["AudioVideo", "Audio", "Video"]),
    ("graphics", "Graphics & Photos", "applications-graphics-symbolic", &["Graphics", "Photography"]),
    ("office", "Office", "x-office-document-symbolic", &["Office", "WordProcessor", "Spreadsheet"]),
    ("development", "Development", "applications-engineering-symbolic", &["Development", "IDE"]),
    ("education", "Education & Science", "applications-science-symbolic", &["Education", "Science"]),
    ("system", "System", "applications-system-symbolic", &["System", "Settings", "Monitor", "PackageManager"]),
    ("utilities", "Utilities", "applications-utilities-symbolic", &["Utility", "Accessibility", "FileTools"]),
];

pub fn in_section(listing: &Listing, section: &str) -> bool {
    SECTIONS
        .iter()
        .find(|(id, ..)| *id == section)
        .is_some_and(|(_, _, _, wanted)| listing.categories.iter().any(|c| wanted.contains(&c.as_str())))
}

/// The front page: well-known apps, in this order, if the catalogue has them.
pub const PICKS: &[&str] = &[
    "repo:firefox",
    "repo:steam",
    "repo:obs-studio",
    "repo:gimp",
    "repo:vlc",
    "repo:libreoffice-fresh",
    "repo:thunderbird",
    "repo:kdenlive",
    "repo:krita",
    "repo:blender",
    "flathub:com.spotify.Client",
    "flathub:dev.vencord.Vesktop",
    "repo:lutris",
    "flathub:com.heroicgameslauncher.hgl",
    "repo:prismlauncher",
    "repo:obsidian",
    "repo:keepassxc",
    "repo:inkscape",
    "repo:audacity",
    "flathub:com.usebottles.bottles",
];

/// How well `listing` matches `query`: higher is better, `None` for no match.
pub fn score(listing: &Listing, query: &str) -> Option<u32> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    let name = listing.name.to_lowercase();
    let package = listing.package.to_lowercase();
    if name == query || package == query {
        return Some(100);
    }
    if name.starts_with(&query) || package.starts_with(&query) {
        return Some(80);
    }
    if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&query)) {
        return Some(60);
    }
    if name.contains(&query) || package.contains(&query) {
        return Some(50);
    }
    if listing.keywords.iter().any(|k| k.to_lowercase().starts_with(&query)) {
        return Some(30);
    }
    if listing.summary.to_lowercase().contains(&query) {
        return Some(20);
    }
    None
}

/// The listings matching `query`, best first; repositories before Flathub when equal.
pub fn search<'a>(catalogue: &'a [Listing], query: &str, limit: usize) -> Vec<&'a Listing> {
    let mut found: Vec<(u32, &Listing)> = catalogue.iter().filter_map(|l| score(l, query).map(|s| (s, l))).collect();
    found.sort_by(|(a, x), (b, y)| {
        b.cmp(a)
            .then((x.source != Some(Source::Repo)).cmp(&(y.source != Some(Source::Repo))))
            .then(x.name.to_lowercase().cmp(&y.name.to_lowercase()))
    });
    found.into_iter().take(limit).map(|(_, l)| l).collect()
}

// ---- What is installed

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub packages: HashSet<String>,
    /// Packages that came from neither repository: AUR and hand-built ones.
    pub foreign: HashSet<String>,
    pub flatpaks: HashSet<String>,
}

impl Installed {
    /// Ask pacman and Flatpak. Slow: off the interface thread.
    pub fn read() -> Installed {
        let lines = |text: Option<String>| -> HashSet<String> {
            text.unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
        };
        Installed {
            packages: lines(output("pacman", &["-Qq"])),
            foreign: lines(output("pacman", &["-Qmq"])),
            flatpaks: lines(output("flatpak", &["list", "--app", "--columns=application"])),
        }
    }

    pub fn has(&self, source: Source, package: &str) -> bool {
        match source {
            Source::Repo | Source::Aur => self.packages.contains(package),
            Source::Flathub => self.flatpaks.contains(package),
        }
    }
}

/// Whether Flathub is set up for the person or the whole system.
pub fn flathub_enabled() -> bool {
    ["--user", "--system"].iter().any(|scope| {
        output("flatpak", &["remotes", scope, "--columns=name"]).is_some_and(|t| t.lines().any(|l| l.trim() == "flathub"))
    })
}

// ---- pacman's own search, for packages that are not applications

/// Read `pacman -Ss` output: "repo/name version [installed]" lines, each followed by an
/// indented description.
pub fn parse_pacman_search(text: &str) -> Vec<Listing> {
    let mut out: Vec<Listing> = Vec::new();
    for line in text.lines() {
        if let Some(description) = line.strip_prefix("    ") {
            if let Some(last) = out.last_mut() {
                last.summary = description.trim().to_string();
            }
            continue;
        }
        let mut words = line.split_whitespace();
        let (Some(full), Some(version)) = (words.next(), words.next()) else { continue };
        let Some((_, name)) = full.split_once('/') else { continue };
        if !valid_package(name) {
            continue;
        }
        out.push(Listing {
            source: Some(Source::Repo),
            package: name.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            ..Listing::default()
        });
    }
    out
}

// ---- The AUR

#[derive(Deserialize)]
struct AurReply {
    #[serde(default)]
    results: Vec<AurPackage>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AurPackage {
    name: String,
    version: String,
    description: Option<String>,
    #[serde(rename = "URL")]
    url: Option<String>,
    num_votes: Option<u32>,
    out_of_date: Option<i64>,
    maintainer: Option<String>,
}

/// The AUR's search address for a query (the RPC interface, version 5).
pub fn aur_search_url(query: &str) -> String {
    let encoded: String = query
        .trim()
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://aur.archlinux.org/rpc/v5/search/{encoded}?by=name-desc")
}

/// Read the AUR's reply, most voted first.
pub fn parse_aur(json: &str) -> Result<Vec<Listing>, String> {
    let reply: AurReply = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if let Some(error) = reply.error {
        return Err(error);
    }
    let mut out: Vec<Listing> = reply
        .results
        .into_iter()
        .filter(|p| valid_package(&p.name))
        .map(|p| Listing {
            source: Some(Source::Aur),
            name: p.name.clone(),
            package: p.name,
            summary: p.description.unwrap_or_default(),
            homepage: p.url.unwrap_or_default(),
            version: p.version,
            votes: p.num_votes.unwrap_or(0),
            out_of_date: p.out_of_date.is_some(),
            developer: p.maintainer.unwrap_or_else(|| "nobody (orphaned)".into()),
            ..Listing::default()
        })
        .collect();
    out.sort_by(|a, b| b.votes.cmp(&a.votes));
    Ok(out)
}

/// Search the AUR. Needs the network: off the interface thread.
pub fn search_aur(query: &str) -> Result<Vec<Listing>, String> {
    if query.trim().chars().count() < 2 {
        return Ok(Vec::new());
    }
    let json = output("curl", &["-sSfL", "--max-time", "10", &aur_search_url(query)])
        .ok_or_else(|| "The AUR could not be reached.".to_string())?;
    parse_aur(&json)
}

// ---- Updates

/// One pending update: package, current version, new version.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub source: Source,
    pub package: String,
    pub old: String,
    pub new: String,
}

/// Read `checkupdates` or `yay -Qua`: "name old -> new" lines.
pub fn parse_updates(text: &str, source: Source) -> Vec<Update> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [name, old, "->", new, ..] if valid_package(name) => {
                    Some(Update { source, package: name.to_string(), old: old.to_string(), new: new.to_string() })
                }
                _ => None,
            }
        })
        .collect()
}

/// Read `flatpak remote-ls --updates --columns=application,version`.
pub fn parse_flatpak_updates(text: &str) -> Vec<Update> {
    text.lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let id = columns.next()?.trim();
            valid_flatpak(id).then(|| Update {
                source: Source::Flathub,
                package: id.to_string(),
                old: String::new(),
                new: columns.next().unwrap_or("").trim().to_string(),
            })
        })
        .collect()
}

/// Everything that can be updated. Slow and needs the network.
pub fn pending_updates(aur: bool) -> Result<Vec<Update>, String> {
    // `checkupdates` exits with 2 when there is nothing to update, and 1 on errors.
    let result = std::process::Command::new("checkupdates")
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("checkupdates could not run: {e}"))?;
    let mut updates = match result.status.code() {
        Some(0) => parse_updates(&String::from_utf8_lossy(&result.stdout), Source::Repo),
        Some(2) => Vec::new(),
        _ => return Err(String::from_utf8_lossy(&result.stderr).trim().to_string()),
    };
    for scope in ["--user", "--system"] {
        if let Some(text) = output("flatpak", &["remote-ls", scope, "--updates", "--app", "--columns=application,version"]) {
            updates.extend(parse_flatpak_updates(&text));
        }
    }
    if aur {
        if let Some(text) = output("yay", &["-Qua"]) {
            updates.extend(parse_updates(&text, Source::Aur));
        }
    }
    Ok(updates)
}

/// Whether this is the live system (the ISO), where installing must not upgrade everything:
/// the live system lives in memory.
pub fn live_system() -> bool {
    Path::new("/run/archiso").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(name: &str, package: &str, summary: &str) -> Listing {
        Listing { source: Some(Source::Repo), name: name.into(), package: package.into(), summary: summary.into(), ..Listing::default() }
    }

    #[test]
    fn package_names_are_checked() {
        for good in ["firefox", "lib32-mesa", "layer-shell-qt", "python-pyqt6", "c++utilities", "wine-cachyos", "zstd"] {
            assert!(valid_package(good), "{good}");
        }
        for bad in ["", "-Syu", "--overwrite", "Firefox", "a b", "x;rm", "a/b", ".hidden", "$(x)"] {
            assert!(!valid_package(bad), "{bad}");
        }
        assert!(valid_flatpak("com.spotify.Client"));
        assert!(valid_flatpak("org.gnome.Platform-x"));
        assert!(!valid_flatpak("spotify"));
        assert!(!valid_flatpak("com..x"));
        assert!(!valid_flatpak("com.spotify.Client;rm"));
        assert!(!valid_flatpak("--system.a.b"));
        assert_eq!(parse_key("repo:firefox"), Some((Source::Repo, "firefox".into())));
        assert_eq!(parse_key("flathub:com.spotify.Client"), Some((Source::Flathub, "com.spotify.Client".into())));
        assert_eq!(parse_key("aur:-Syu"), None);
        assert_eq!(parse_key("nope:firefox"), None);
    }

    #[test]
    fn search_puts_the_best_match_first() {
        let all = vec![
            listing("Firefox", "firefox", "Web browser"),
            listing("Firefox Developer Edition", "firefox-developer-edition", "Web browser for developers"),
            listing("Falkon", "falkon", "A lightweight web browser"),
            Listing { source: Some(Source::Flathub), ..listing("Firefox", "org.mozilla.firefox", "Web browser") },
        ];
        let names: Vec<_> = search(&all, "firefox", 10).iter().map(|l| l.key()).collect();
        assert_eq!(names, ["repo:firefox", "flathub:org.mozilla.firefox", "repo:firefox-developer-edition"]);
        let names: Vec<_> = search(&all, "browser", 10).iter().map(|l| l.package.as_str()).collect();
        assert_eq!(names.len(), 4);
        assert!(search(&all, "  ", 10).is_empty());
    }

    #[test]
    fn a_package_is_shown_as_its_main_app() {
        let all = vec![
            listing("LibreOffice Base", "libreoffice-fresh", ""),
            listing("GIMP", "gimp", ""),
            listing("LibreOffice", "libreoffice-fresh", ""),
            listing("LibreOffice Calc", "libreoffice-fresh", ""),
        ];
        let names: Vec<_> = one_per_package(all).into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["LibreOffice", "GIMP"]);
    }

    #[test]
    fn sections_gather_categories() {
        let mut game = listing("SuperTuxKart", "supertuxkart", "");
        game.categories = vec!["Game".into(), "ArcadeGame".into()];
        assert!(in_section(&game, "games"));
        assert!(!in_section(&game, "office"));
        assert!(!in_section(&game, "nonsense"));
    }

    #[test]
    fn pacman_search_output_is_read() {
        let text = "valkyrieos/valkyrie-music 0.1.0-1 [installed]\n    ValkyrieOS pure-local music player\nextra/btop 1.4.8-1.1 [installed]\n    A monitor of resources\ncachyos/yay 13.1.0-2\n    Yet another yogurt\n";
        let found = parse_pacman_search(text);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].package, "valkyrie-music");
        assert_eq!(found[0].summary, "ValkyrieOS pure-local music player");
        assert_eq!(found[1].package, "btop");
        assert_eq!(found[2].version, "13.1.0-2");
    }

    #[test]
    fn aur_replies_are_read() {
        let json = r#"{"resultcount":2,"results":[
            {"Name":"yay","Version":"12.5-1","Description":"Yet another yogurt","NumVotes":2500,"OutOfDate":null,"Maintainer":"jguer","URL":"https://github.com/Jguer/yay"},
            {"Name":"yay","Version":"13.1.0-2","Description":"Yet another yogurt","NumVotes":3000,"OutOfDate":1700000000,"Maintainer":null,"URL":null},
            {"Name":"Bad Name","Version":"1","NumVotes":1}],"type":"search","version":5}"#;
        let found = parse_aur(json).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].package, "yay");
        assert!(found[0].out_of_date);
        assert_eq!(found[0].developer, "nobody (orphaned)");
        assert_eq!(found[1].key(), "aur:yay");
        assert_eq!(parse_aur(r#"{"error":"Too many package results.","results":[]}"#), Err("Too many package results.".into()));
        assert_eq!(aur_search_url("visual studio&x"), "https://aur.archlinux.org/rpc/v5/search/visual%20studio%26x?by=name-desc");
    }

    #[test]
    fn updates_are_read() {
        let found = parse_updates(
            "valkyrie-shell 0.7.0-1 -> 0.7.1-1\nfirefox 160.0-1 -> 161.0.1-1\nbroken line\nmesa 1:26.3.0-1 -> 1:26.3.1-5\n",
            Source::Repo,
        );
        assert_eq!(found.len(), 3);
        assert_eq!(found[0], Update { source: Source::Repo, package: "valkyrie-shell".into(), old: "0.7.0-1".into(), new: "0.7.1-1".into() });
        assert_eq!(found[2], Update { source: Source::Repo, package: "mesa".into(), old: "1:26.3.0-1".into(), new: "1:26.3.1-5".into() });
        let found = parse_flatpak_updates("com.spotify.Client\t1.2.50\nnot-an-id\t1\n");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].new, "1.2.50");
    }
}
