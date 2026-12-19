//! Local Wallpaper Engine projects. Only project metadata and relative media files
//! are read here. Workshop text never becomes a program name or a command line.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

use crate::dirs;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Scene,
    Video,
    Web,
}

/// A saved selection. The first version saved just scene, assets and preview.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Selection {
    #[serde(default)]
    pub kind: Kind,
    #[serde(alias = "scene")]
    pub file: PathBuf,
    pub assets: Option<PathBuf>,
    pub preview: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub title: String,
    pub id: String,
    pub selection: Selection,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub projects: Vec<Project>,
    pub assets: Option<PathBuf>,
    pub scene_player: Option<PathBuf>,
    pub web_player: Option<PathBuf>,
    /// Optional renderer that supports both scene and web projects on Wayland.
    pub unified_player: Option<PathBuf>,
}

/// PATH lookups only use absolute directories. Never run a file from a project folder.
fn executable(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

pub fn scene_player() -> Option<PathBuf> {
    executable("linux-wallpaper-engine").or_else(|| executable("linux-wallpaperengine"))
}

pub fn web_player() -> Option<PathBuf> {
    executable("wallpaper-engine-hyprland")
}

/// A generic Wayland build of the KDE fork, distinct from older CLIs with the
/// same upstream executable name.
pub fn unified_player() -> Option<PathBuf> {
    executable("linux-wallpaperengine-kde").or_else(|| {
        let portable = PathBuf::from("/opt/linux-wallpaperengine-kde-portable-x86_64/linux-wallpaperengine");
        fs::metadata(&portable)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .then_some(portable)
    })
}

impl Selection {
    fn unified_command(&self, settings: &crate::config::Settings) -> Option<Vec<String>> {
        let player = unified_player()?;
        let folder = self.file.parent()?.to_str()?;
        let fps = settings.wallpaper_options.fps.clamp(15, 60).to_string();
        let fit = match settings.wallpaper_mode.as_str() {
            "fit" => "fit",
            "stretch" => "stretch",
            _ => "fill",
        };
        let mut argv = vec![player.to_str()?.into(), "--silent".into(), "--fps".into(), fps];
        if let Some(assets) = self.assets.as_deref().filter(|p| p.is_absolute() && p.is_dir()) {
            argv.extend(["--assets-dir".into(), assets.to_str()?.into()]);
        }
        for screen in crate::displays::read().screens.into_iter().filter(|s| s.on) {
            argv.extend(["--screen-root".into(), screen.name, "--bg".into(), folder.into(), "--scaling".into(), fit.into()]);
        }
        argv.iter().any(|arg| arg == "--screen-root").then_some(argv)
    }

    /// Use only known renderers and options. There are two independent scene
    /// players whose names differ by one dash and whose flags are incompatible.
    pub(super) fn command(&self, settings: &crate::config::Settings) -> Option<Vec<String>> {
        if !self.file.is_file() {
            return None;
        }
        let fps = settings.wallpaper_options.fps.clamp(15, 60).to_string();
        let path = self.file.to_str()?;
        match self.kind {
            Kind::Video => None, // Played by the dock's own Qt Multimedia process.
            Kind::Web if self.file.file_name()? == "project.json" => {
                // A Workshop update can change the entry point since the last scan.
                let current = read_project(self.file.parent()?, None)?.selection;
                if current.kind != Kind::Web || current.file != self.file {
                    return None;
                }
                if let Some(player) = web_player() {
                    Some(vec![
                        player.to_str()?.into(),
                        "run".into(),
                        path.into(),
                        "--all-outputs".into(),
                        "--fps".into(),
                        fps,
                        "--instance".into(),
                        format!("valkyrie-{}", std::process::id()),
                    ])
                } else {
                    self.unified_command(settings)
                }
            }
            Kind::Scene if self.file.file_name()? == "scene.pkg" => {
                if scene_player().is_none()
                    || self.assets.as_deref().is_none_or(|p| !p.is_absolute() || !p.is_dir())
                {
                    return self.unified_command(settings);
                }
                let player = scene_player()?;
                let assets = self.assets.as_deref()?.to_str()?;
                let mode = settings.wallpaper_mode.as_str();
                let mut argv = vec![player.to_str()?.into()];
                if player.file_name()? == "linux-wallpaper-engine" {
                    let fit = match mode {
                        "fit" => "contain",
                        "stretch" => "stretch",
                        _ => "cover",
                    };
                    argv.extend(
                        [
                            "-p",
                            path,
                            "--assets-path",
                            assets,
                            "--target-fps",
                            &fps,
                            "--fit-mode",
                            fit,
                        ]
                        .map(String::from),
                    );
                } else {
                    let folder = self.file.parent()?.to_str()?;
                    // Only use this host for a real scene project. In particular,
                    // never dispatch a web project to its embedded browser.
                    let metadata = read_text(&self.file.with_file_name("project.json"))?;
                    let project: serde_json::Value =
                        serde_json::from_str(metadata.trim_start_matches('\u{feff}')).ok()?;
                    if !project.get("type")?.as_str()?.eq_ignore_ascii_case("scene") {
                        return None;
                    }
                    let fit = match mode {
                        "fit" | "stretch" => mode,
                        _ => "fill",
                    };
                    argv.extend(
                        [
                            "--assets-dir",
                            assets,
                            "--fps",
                            &fps,
                            "--silent",
                            "--no-fullscreen-pause",
                        ]
                        .map(String::from),
                    );
                    for screen in crate::displays::read().screens.into_iter().filter(|s| s.on) {
                        argv.extend(
                            ["--scaling", fit, "--screen-root", &screen.name, "--bg", folder].map(String::from),
                        );
                    }
                    if !argv.iter().any(|arg| arg == "--screen-root") {
                        return None;
                    }
                }
                Some(argv)
            }
            _ => None,
        }
    }
}

pub fn is_video(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["mp4", "m4v", "webm", "mkv", "mov", "avi", "wmv", "mpg", "mpeg", "ogv"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    })
}

fn read_text(path: &Path) -> Option<String> {
    // A project can contain a large properties section, but never needs the scene data here.
    const LIMIT: u64 = 4 * 1024 * 1024;
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path).ok()?.take(LIMIT).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Metadata may use Windows separators. Do not let a project name a file outside itself,
/// including through a symlink, or load a remote URL in the video player.
fn relative_file(folder: &Path, name: &str) -> Option<PathBuf> {
    let relative = PathBuf::from(name.replace('\\', "/"));
    if name.chars().any(char::is_control)
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path = fs::canonicalize(folder.join(relative)).ok()?;
    (path.starts_with(folder) && path.is_file() && path.to_str().is_some()).then_some(path)
}

fn is_preview(path: &Path) -> bool {
    super::is_picture(path) || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
}

fn read_project(folder: &Path, assets: Option<&Path>) -> Option<Project> {
    let metadata = folder.join("project.json");
    let project: serde_json::Value = read_text(&metadata)
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let field = |key: &str| project.get(key).and_then(|v| v.as_str()).unwrap_or_default().trim();
    let (kind, file) = match field("type").to_ascii_lowercase().as_str() {
        "video" => (
            Kind::Video,
            relative_file(folder, field("file")).filter(|p| is_video(p))?,
        ),
        "web" => {
            let html = relative_file(folder, field("file"))?;
            if !html
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
            {
                return None;
            }
            (Kind::Web, metadata)
        }
        "scene" | "" => (Kind::Scene, relative_file(folder, "scene.pkg")?),
        _ => return None,
    };
    let id = folder.file_name()?.to_str()?.to_string();
    let title: String = field("title").chars().filter(|c| !c.is_control()).take(200).collect();
    let preview = std::iter::once(field("preview"))
        .chain([
            "preview.jpg",
            "preview.jpeg",
            "preview.png",
            "preview.webp",
            "preview.gif",
        ])
        .filter(|name| !name.is_empty())
        .find_map(|name| relative_file(folder, name).filter(|p| is_preview(p)));
    Some(Project {
        title: if title.is_empty() { id.clone() } else { title },
        id,
        selection: Selection {
            kind,
            file,
            assets: if kind == Kind::Scene {
                assets.map(Path::to_path_buf)
            } else {
                None
            },
            preview,
        },
    })
}

// Windows Steam libraries sometimes spell these directories with capitals.
fn subdir(parent: &Path, name: &str) -> Option<PathBuf> {
    let path = parent.join(name);
    if path.is_dir() {
        return Some(path);
    }
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .find(|e| e.file_name().eq_ignore_ascii_case(name) && e.path().is_dir())
        .map(|e| e.path())
}

fn steamapps(root: &Path) -> Option<PathBuf> {
    let path = if root.file_name().is_some_and(|n| n.eq_ignore_ascii_case("steamapps")) {
        root.to_owned()
    } else {
        subdir(root, "steamapps")?
    };
    fs::canonicalize(path).ok()
}

fn libraries(extra: &[PathBuf]) -> BTreeSet<PathBuf> {
    let home = dirs::home();
    let roots = [
        dirs::data().join("Steam"),
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join("snap/steam/common/.local/share/Steam"),
    ];
    let mut found = BTreeSet::new();
    for root in roots.iter().chain(extra) {
        let Some(apps) = steamapps(root) else { continue };
        if !found.insert(apps.clone()) {
            continue;
        }
        let Some(text) = read_text(&apps.join("libraryfolders.vdf")) else {
            continue;
        };
        for line in text.lines() {
            let mut columns = line.split('"').skip(1).step_by(2);
            let (Some(key), Some(value)) = (columns.next(), columns.next()) else {
                continue;
            };
            if key != "path" && !key.bytes().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let path = PathBuf::from(value.replace("\\\\", "\\"));
            if path.is_absolute() {
                found.extend(steamapps(&path));
            }
        }
    }
    found
}

pub fn discover(extra: &[PathBuf]) -> Library {
    let mut folders = BTreeSet::new();
    let mut assets = None;
    for apps in libraries(extra) {
        if let Some(common) = subdir(&apps, "common") {
            if let Some(install) = subdir(&common, "wallpaper_engine").or_else(|| subdir(&common, "Wallpaper Engine")) {
                assets = assets.or_else(|| subdir(&install, "assets"));
                if let Some(projects) = subdir(&install, "projects") {
                    folders.extend(subdir(&projects, "myprojects"));
                    folders.extend(subdir(&projects, "defaultprojects"));
                }
            }
        }
        if let Some(workshop) = subdir(&apps, "workshop").and_then(|dir| subdir(&dir, "content")) {
            folders.insert(workshop.join("431960"));
        }
    }
    let mut candidates = BTreeSet::new();
    for folder in extra {
        if !folder.is_absolute() {
            continue;
        }
        if folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case("assets")) && folder.is_dir() {
            assets = Some(folder.clone());
            continue;
        }
        if folder.join("project.json").is_file() || folder.join("scene.pkg").is_file() {
            candidates.extend(fs::canonicalize(folder));
        } else if steamapps(folder).is_none() {
            folders.insert(folder.clone());
        }
    }
    for folder in folders {
        let Ok(entries) = fs::read_dir(folder) else { continue };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ty| ty.is_dir()) {
                candidates.extend(fs::canonicalize(entry.path()));
            }
        }
    }
    let mut projects: Vec<_> = candidates
        .into_iter()
        .filter(|folder| folder.to_str().is_some())
        .filter_map(|folder| read_project(&folder, assets.as_deref()))
        .collect();
    projects.sort_by_cached_key(|project| (project.title.to_lowercase(), project.id.clone()));
    Library {
        projects,
        assets,
        scene_player: scene_player(),
        web_player: web_player(),
        unified_player: unified_player(),
    }
}
