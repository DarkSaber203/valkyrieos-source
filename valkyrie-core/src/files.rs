//! Files' model: kinds of file, reading folders, the places in the sidebar, server addresses, and
//! which side panels fit. No toolkit in here.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{dirs, mime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Code,
    Other,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Folder,
        Category::Image,
        Category::Video,
        Category::Audio,
        Category::Document,
        Category::Code,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Folder => "Folders",
            Category::Image => "Images",
            Category::Video => "Videos",
            Category::Audio => "Audio",
            Category::Document => "Documents",
            Category::Code => "Code",
            Category::Other => "Other",
        }
    }

    /// What a single item is called under its tile.
    pub fn singular(self) -> &'static str {
        match self {
            Category::Folder => "Folder",
            Category::Image => "Image",
            Category::Video => "Video",
            Category::Audio => "Audio",
            Category::Document => "Document",
            Category::Code => "Code",
            Category::Other => "File",
        }
    }

    /// Chart colour as RGB.
    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Category::Folder => (0x88, 0xC0, 0xD0),
            Category::Image => (0x81, 0xA1, 0xC1),
            Category::Video => (0xB4, 0x8E, 0xAD),
            Category::Audio => (0xA3, 0xBE, 0x8C),
            Category::Document => (0xEB, 0xCB, 0x8B),
            Category::Code => (0xD0, 0x87, 0x70),
            Category::Other => (0x6B, 0x76, 0x8A),
        }
    }

    pub fn of(path: &Path) -> Category {
        Category::of_entry(path, path.is_dir(), true)
    }

    /// From what a folder listing already says (`dir`), with no extra trip to the disk; only
    /// with `look_inside` is a file whose name says nothing opened to see what it holds. On
    /// another computer that would be a trip over the network for each such file.
    pub fn of_entry(path: &Path, dir: bool, look_inside: bool) -> Category {
        if dir {
            return Category::Folder;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" => Category::Image,
            "mp4" | "mkv" | "webm" | "mov" | "avi" => Category::Video,
            "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => Category::Audio,
            "pdf" | "txt" | "md" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" => Category::Document,
            "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "sh" | "qml" | "html" | "css" | "json" | "toml" | "yaml" => {
                Category::Code
            }
            _ if look_inside => Category::of_type(&mime::type_of(path)),
            _ => path
                .file_name()
                .and_then(|n| mime::type_of_name(&n.to_string_lossy()))
                .map_or(Category::Other, Category::of_type),
        }
    }

    /// From a MIME type, for files whose name says nothing.
    pub fn of_type(mime: &str) -> Category {
        match mime.split('/').next().unwrap_or_default() {
            _ if mime == mime::FOLDER => Category::Folder,
            "image" => Category::Image,
            "video" => Category::Video,
            "audio" => Category::Audio,
            "text" if mime != "text/plain" => Category::Code,
            "text" => Category::Document,
            _ if mime == "application/pdf" => Category::Document,
            _ => Category::Other,
        }
    }
}

pub fn file_name(path: &Path) -> String {
    // An unlocked vault is mounted in a folder named by its number; people know it by its name.
    if let Some(name) = crate::vaults::name_of_root(path) {
        return name;
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "System".to_string())
}

/// Folder contents, folders first, then by name.
pub fn read_folder(path: &Path, show_hidden: bool, filter: &str) -> std::io::Result<Vec<PathBuf>> {
    Ok(read_entries(path, show_hidden, filter)?.into_iter().map(|e| e.path).collect())
}

/// One thing in a folder, with what the folder listing itself says about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// A folder, or a link to one.
    pub dir: bool,
    pub link: bool,
}

/// What a folder holds, folders first, then by name. Whether each is a folder comes from the
/// listing (`DirEntry::file_type`), not from asking about each file again: on another computer
/// (sshfs) every such question is a trip over the network once its cache has expired, which
/// made a folder of 3000 files take 19 s to open. Only links are followed, to see what they
/// point at.
pub fn read_entries(path: &Path, show_hidden: bool, filter: &str) -> std::io::Result<Vec<Entry>> {
    let filter = filter.to_lowercase();
    let mut entries: Vec<(bool, String, Entry)> = fs::read_dir(path)?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if (!show_hidden && name.starts_with('.')) || !name.contains(&filter) {
                return None;
            }
            let path = entry.path();
            let kind = entry.file_type().ok();
            let link = kind.is_some_and(|k| k.is_symlink());
            let dir = match kind {
                Some(k) if !k.is_symlink() => k.is_dir(),
                _ => path.is_dir(),
            };
            Some((!dir, name, Entry { path, dir, link }))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| natural_order(&a.1, &b.1)));
    Ok(entries.into_iter().map(|(_, _, entry)| entry).collect())
}

/// Names in the order people expect: numbers by their value, so "Episode 2" comes before
/// "Episode 10", and case left out ("apple" next to "Apple"). Files lists folders this way and
/// Freyja queues a folder's videos in the same order.
pub fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m_value, n_value) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order = m_value.len().cmp(&n_value.len()).then_with(|| m_value.cmp(n_value)).then_with(|| m.len().cmp(&n.len()));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                let order = c.to_lowercase().cmp(d.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Where a tab is looking.
#[derive(Clone, Debug, PartialEq)]
pub enum Location {
    Folder(PathBuf),
    Trash,
    Network,
}

impl Location {
    /// What the command line and other programs may ask for.
    pub fn from_argument(argument: &str) -> Option<Location> {
        match argument.trim_end_matches('/') {
            "trash:" => Some(Location::Trash),
            "network:" => Some(Location::Network),
            _ => {
                let path = Path::new(argument);
                path.is_dir().then(|| path.canonicalize().ok()).flatten().map(Location::Folder)
            }
        }
    }

    pub fn name(&self) -> String {
        match self {
            Location::Folder(path) if *path == dirs::home() => "Home".into(),
            Location::Folder(path) => file_name(path),
            Location::Trash => "Trash".into(),
            Location::Network => "Network".into(),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Location::Folder(_) => "folder-symbolic",
            Location::Trash => "user-trash-symbolic",
            Location::Network => "network-workgroup-symbolic",
        }
    }
}

/// A short name for a saved server: "media on nas", or just the computer.
pub fn server_name(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    match path.trim_end_matches('/').rsplit('/').next().filter(|last| !last.is_empty()) {
        Some(last) => format!("{last} on {host}"),
        None => host.to_string(),
    }
}

/// An address someone typed for "Connect to server", made complete: "nas/media" means a
/// Windows-style share. None if it is not a kind of server that can be opened.
pub fn server_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.chars().any(char::is_whitespace) {
        return None;
    }
    let address = if let Some(share) = typed.strip_prefix("\\\\").or_else(|| typed.strip_prefix("//")) {
        format!("smb://{}", share.replace('\\', "/"))
    } else if typed.contains("://") {
        typed.to_string()
    } else {
        format!("smb://{typed}")
    };
    let (scheme, rest) = address.split_once("://")?;
    let known = ["smb", "sftp", "ftp", "ftps", "nfs", "dav", "davs"].contains(&scheme);
    if !known || rest.trim_start_matches('/').is_empty() {
        return None;
    }
    // A password in the address must never be written down with the saved servers.
    let (host, path) = rest.split_once('/').map_or((rest, None), |(h, p)| (h, Some(p)));
    let host = match host.rsplit_once('@') {
        Some((user, host)) => format!("{}@{host}", user.split(':').next().unwrap_or_default()),
        None => host.to_string(),
    };
    Some(match path {
        Some(path) => format!("{scheme}://{host}/{path}"),
        None => format!("{scheme}://{host}/"),
    })
}

/// How many items of each kind a folder holds (not recursive, capped for huge folders). On
/// another computer files are judged by their names only.
pub fn count_contents(path: &Path) -> Vec<(Category, usize)> {
    let look_inside = !crate::remote::is_remote(path);
    let entries = read_entries(path, false, "").unwrap_or_default();
    let entries: Vec<_> = entries.into_iter().take(5000).collect();
    count_entries(&entries, look_inside)
}

/// The same, for a folder already read.
pub fn count_entries(entries: &[Entry], look_inside: bool) -> Vec<(Category, usize)> {
    let mut counts = [0usize; Category::ALL.len()];
    for entry in entries.iter().take(5000) {
        counts[Category::of_entry(&entry.path, entry.dir, look_inside) as usize] += 1;
    }
    let mut result: Vec<_> = Category::ALL.into_iter().map(|c| (c, counts[c as usize])).collect();
    result.retain(|(_, n)| *n > 0);
    result.sort_by(|a, b| b.1.cmp(&a.1));
    result
}

/// The folders a home is expected to have, as (name, icon, path), those that exist.
pub fn home_places() -> Vec<(&'static str, &'static str, PathBuf)> {
    let home = dirs::home();
    let special = |kind: &str, fallback: &str| dirs::user_dir(kind).filter(|p| *p != home).unwrap_or_else(|| home.join(fallback));
    let mut places = vec![
        ("Home", "user-home-symbolic", home.clone()),
        ("Desktop", "user-desktop-symbolic", dirs::desktop()),
        ("Documents", "folder-documents-symbolic", special("DOCUMENTS", "Documents")),
        ("Downloads", "folder-download-symbolic", special("DOWNLOAD", "Downloads")),
        ("Music", "folder-music-symbolic", special("MUSIC", "Music")),
        ("Pictures", "folder-pictures-symbolic", special("PICTURES", "Pictures")),
        ("Videos", "folder-videos-symbolic", special("VIDEOS", "Videos")),
        ("Public", "folder-publicshare-symbolic", special("PUBLICSHARE", "Public")),
        ("Templates", "folder-templates-symbolic", special("TEMPLATES", "Templates")),
    ];
    places.retain(|(_, _, path)| path.is_dir());
    places
}

/// The servers saved in Files' sidebar.
fn saved_file() -> PathBuf {
    dirs::config().join("valkyrie").join("servers")
}

pub fn saved_servers() -> Vec<String> {
    fs::read_to_string(saved_file()).unwrap_or_default().lines().filter_map(server_address).collect()
}

/// Remember a server (or forget it).
pub fn save_server(address: &str, keep: bool) {
    let mut all = saved_servers();
    all.retain(|a| a != address);
    if keep {
        all.push(address.to_string());
    }
    let file = saved_file();
    let result = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&file, all.iter().map(|a| format!("{a}\n")).collect::<String>()));
    if let Err(e) = result {
        eprintln!("could not save the server list: {e}");
    }
}

/// Which side panels fit: in a narrow window (a third of the screen, say) the details panel goes
/// first, then the sidebar, so the files keep the room. The path in the status bar, Alt+Left and
/// Alt+Up still move around without the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Room {
    pub sidebar: bool,
    pub details: bool,
}

/// Widths at which the panels appear. Each is well above the width the window needs with that
/// panel shown, so showing it can never make the window too narrow for it again.
pub fn room_for(width: i32) -> Room {
    Room { sidebar: width >= 560, details: width >= 780 }
}

/// A network share mounted outside Files: from /etc/fstab (NAS shares, often automounted) or
/// mounted by hand in a terminal.
#[derive(Debug, PartialEq, Eq)]
pub struct Share {
    pub name: String,
    pub path: PathBuf,
    /// Where it comes from, such as `//nas/Movies` or `server:/export`.
    pub source: String,
}

const NETWORK_TYPES: [&str; 9] = ["cifs", "smb3", "smbfs", "nfs", "nfs4", "fuse.sshfs", "sshfs", "davfs", "fuse.rclone"];

/// Network shares, read from the mount and fstab tables only: nothing here touches the shares
/// themselves, so a NAS that is offline cannot hang Files. kio-fuse and Files' own sshfs folders
/// are left out (they are on the Network page).
pub fn network_shares() -> Vec<Share> {
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let fstab = fs::read_to_string("/etc/fstab").unwrap_or_default();
    parse_shares(&mounts, &fstab, &crate::dirs::runtime())
}

fn parse_shares(mounts: &str, fstab: &str, runtime: &Path) -> Vec<Share> {
    let unescape = |s: &str| s.replace("\\040", " ").replace("\\011", "\t");
    let mut found: Vec<Share> = Vec::new();
    let tables = mounts.lines().chain(fstab.lines().filter(|l| !l.trim_start().starts_with('#')));
    for line in tables {
        let mut fields = line.split_whitespace();
        let (Some(source), Some(path), Some(kind)) = (fields.next(), fields.next(), fields.next()) else { continue };
        if !NETWORK_TYPES.contains(&kind) {
            continue;
        }
        let path = PathBuf::from(unescape(path));
        if path.starts_with(runtime) || found.iter().any(|s| s.path == path) {
            continue;
        }
        let name = path.file_name().map_or_else(|| source.to_string(), |n| n.to_string_lossy().into_owned());
        found.push(Share { name, path, source: unescape(source) });
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_shares_come_from_fstab_and_mounts_once_each() {
        let mounts = "systemd-1 /mnt/Nas/Movies autofs rw 0 0\n\
                      //nas/Movies /mnt/Nas/Movies cifs rw 0 0\n\
                      server:/export /mnt/my\\040files nfs4 rw 0 0\n\
                      host:/ /run/user/1000/valkyrie-sftp/host fuse.sshfs rw 0 0\n\
                      /dev/sda1 / btrfs rw 0 0\n";
        let fstab = "# //nas/Old /mnt/Old cifs\n\
                     //nas/Movies /mnt/Nas/Movies cifs credentials=x 0 0\n\
                     //nas/Backup /mnt/Nas/Backup cifs x-systemd.automount 0 0\n\
                     UUID=1 /home btrfs defaults 0 0\n";
        let shares = parse_shares(mounts, fstab, Path::new("/run/user/1000"));
        let names: Vec<&str> = shares.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Backup", "Movies", "my files"]);
        assert_eq!(shares[1].source, "//nas/Movies");
        assert_eq!(shares[2].path, PathBuf::from("/mnt/my files"));
    }

    #[test]
    fn narrow_windows_drop_the_details_first_then_the_sidebar() {
        assert_eq!(room_for(1040), Room { sidebar: true, details: true });
        // Half of a 1280 px screen: no details panel.
        assert_eq!(room_for(640), Room { sidebar: true, details: false });
        // A third: the files alone.
        assert_eq!(room_for(426), Room { sidebar: false, details: false });
    }

    #[test]
    fn folders_first_hidden_skipped_and_filtered() {
        let root = std::env::temp_dir().join(format!("vk-files-test-{}", std::process::id()));
        fs::create_dir_all(root.join("zeta")).unwrap();
        for name in ["Alpha.txt", ".secret", "beta.png"] {
            fs::write(root.join(name), "x").unwrap();
        }
        let names = |v: Vec<PathBuf>| v.iter().map(|p| file_name(p)).collect::<Vec<_>>();
        assert_eq!(names(read_folder(&root, false, "").unwrap()), ["zeta", "Alpha.txt", "beta.png"]);
        assert_eq!(names(read_folder(&root, false, "ALP").unwrap()), ["Alpha.txt"]);
        assert_eq!(read_folder(&root, true, "").unwrap().len(), 4);
        let counts = count_contents(&root);
        assert_eq!(counts.iter().map(|c| c.1).sum::<usize>(), 3);
        // The listing says what is a folder and what is a link, without asking again.
        std::os::unix::fs::symlink(root.join("zeta"), root.join("to-zeta")).unwrap();
        std::os::unix::fs::symlink(root.join("beta.png"), root.join("to-beta")).unwrap();
        let entries = read_entries(&root, false, "").unwrap();
        let shown: Vec<_> = entries.iter().map(|e| (file_name(&e.path), e.dir, e.link)).collect();
        assert_eq!(
            shown,
            [
                ("to-zeta".to_string(), true, true),
                ("zeta".to_string(), true, false),
                ("Alpha.txt".to_string(), false, false),
                ("beta.png".to_string(), false, false),
                ("to-beta".to_string(), false, true),
            ]
        );
        // A name that says nothing: opened locally, judged by name only elsewhere.
        fs::write(root.join("jotting"), "plain words").unwrap();
        assert_eq!(Category::of_entry(&root.join("jotting"), false, true), Category::Document);
        assert_eq!(Category::of_entry(&root.join("jotting"), false, false), Category::Other);
        assert_eq!(Category::of_entry(&root.join("x.mkv"), false, false), Category::Video);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn server_addresses() {
        let full = |t: &str| server_address(t);
        assert_eq!(full("nas/media").as_deref(), Some("smb://nas/media"));
        assert_eq!(full("//nas/media").as_deref(), Some("smb://nas/media"));
        assert_eq!(full("\\\\nas\\media").as_deref(), Some("smb://nas/media"));
        assert_eq!(full("sftp://me@host").as_deref(), Some("sftp://me@host/"));
        assert_eq!(full("ftp://me:secret@host/a").as_deref(), Some("ftp://me@host/a"));
        assert_eq!(full("http://example.com"), None);
        assert_eq!(full("smb://"), None);
        assert_eq!(full("two words"), None);
        assert_eq!(server_name("smb://nas/media"), "media on nas");
        assert_eq!(server_name("sftp://me@host:22/"), "host:22");
        assert_eq!(Location::from_argument("trash:///"), Some(Location::Trash));
        assert_eq!(Location::from_argument("network:"), Some(Location::Network));
        assert_eq!(Location::from_argument("/no/such/folder"), None);
    }

    #[test]
    fn names_sort_by_number_value() {
        let mut names = vec!["Episode 10.mkv", "episode 2.mkv", "Episode 1.mkv", "Episode 02b.mkv", "Extras", "ep.mkv"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["ep.mkv", "Episode 1.mkv", "episode 2.mkv", "Episode 02b.mkv", "Episode 10.mkv", "Extras"]);
        assert_eq!(natural_order("a99999999999999999999999", "a100000000000000000000000"), std::cmp::Ordering::Less);
    }
}
