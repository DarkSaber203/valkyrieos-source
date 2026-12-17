//! Shared wallpaper sources, saved per desktop or as a common default. The lock screen
//! resolves only still pictures, without launching a player or opening a web page.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::{
    config::{Settings, DEFAULT_WALLPAPER},
    run, thumbnails,
};

pub mod engine;

/// Odin's virtual desktops (odin-wm/src/workspaces.rs COUNT).
pub const DESKTOPS: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    pub paused: bool,
    pub pause_fullscreen: bool,
    pub pause_battery: bool,
    pub fps: u32,
    pub engine_folders: Vec<PathBuf>,
    pub favorites: Vec<PathBuf>,
    /// An explicit request to try a previously failed renderer again.
    pub retry: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            paused: false,
            pause_fullscreen: true,
            pause_battery: false,
            fps: 30,
            engine_folders: Vec::new(),
            favorites: Vec::new(),
            retry: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slides {
    pub interval_minutes: u32,
    pub shuffle: bool,
    pub folder: Option<PathBuf>,
    offset: i64,
    paused_at: Option<i64>,
}

impl Default for Slides {
    fn default() -> Self {
        Self {
            interval_minutes: 30,
            shuffle: false,
            folder: None,
            offset: 0,
            paused_at: None,
        }
    }
}

fn interval(minutes: u32) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    (now / (u64::from(minutes.clamp(1, 1440)) * 60)) as i64
}

impl Slides {
    pub fn position(&self) -> i64 {
        self.paused_at
            .unwrap_or_else(|| interval(self.interval_minutes).saturating_add(self.offset))
    }

    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn step(&mut self, by: i64) {
        if let Some(position) = &mut self.paused_at {
            *position = position.saturating_add(by);
        } else {
            self.offset = self.offset.saturating_add(by);
        }
    }

    pub fn toggle_pause(&mut self) {
        if let Some(position) = self.paused_at.take() {
            self.offset = position.saturating_sub(interval(self.interval_minutes));
        } else {
            self.paused_at = Some(self.position());
        }
    }

    pub fn change_interval(&mut self, minutes: u32) {
        let position = self.position();
        self.interval_minutes = minutes.clamp(1, 1440);
        self.offset = position.saturating_sub(interval(self.interval_minutes));
    }

    pub fn pictures(&self, settings: &Settings) -> Vec<PathBuf> {
        self.folder.as_deref().map_or_else(|| gallery(settings), pictures_in)
    }

    /// Both processes must select the same frame. Permuting the whole cycle avoids
    /// repeats and makes Previous undo Next even in shuffled order.
    pub fn order(&self, pictures: &mut [PathBuf]) {
        if self.shuffle {
            let mut state = 0x89371a837b3e1179_u64;
            for i in (1..pictures.len()).rev() {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                pictures.swap(i, state as usize % (i + 1));
            }
        }
    }

    pub fn picture(&self, mut pictures: Vec<PathBuf>) -> PathBuf {
        if pictures.is_empty() {
            return DEFAULT_WALLPAPER.into();
        }
        self.order(&mut pictures);
        let index = self.position().rem_euclid(pictures.len() as i64) as usize;
        pictures.swap_remove(index)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Picture(PathBuf),
    TimeOfDay,
    Slideshow(Slides),
    Engine(engine::Selection),
    Video(PathBuf),
}

/// Only the dock executes a program. Animated sources also have a still fallback.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Picture(PathBuf),
    Program(Vec<String>),
    Video(PathBuf),
}

impl Source {
    pub fn encode(&self) -> String {
        match self {
            Source::Picture(path) => format!("picture:{}", path.display()),
            Source::TimeOfDay => "time-of-day".into(),
            Source::Slideshow(slides) => format!("slideshow:{}", serde_json::to_string(slides).unwrap_or_default()),
            Source::Engine(project) => format!(
                "wallpaper-engine:{}",
                serde_json::to_string(project).unwrap_or_default()
            ),
            Source::Video(path) => format!("video:{}", serde_json::to_string(path).unwrap_or_default()),
        }
    }

    pub fn decode(text: &str) -> Option<Source> {
        let text = text.trim();
        if text == "time-of-day" {
            return Some(Source::TimeOfDay);
        }
        let (kind, value) = text.split_once(':')?;
        match kind {
            "picture" if !value.is_empty() => Some(Source::Picture(value.into())),
            "slideshow" => {
                let mut slides = if value.starts_with('{') {
                    serde_json::from_str::<Slides>(value).ok()?
                } else {
                    // Initial releases stored slideshow:30:ordered.
                    let (minutes, order) = value.split_once(':')?;
                    let shuffle = match order {
                        "ordered" => false,
                        "shuffle" => true,
                        _ => return None,
                    };
                    Slides {
                        interval_minutes: minutes.parse().ok()?,
                        shuffle,
                        ..Slides::default()
                    }
                };
                slides.interval_minutes = slides.interval_minutes.clamp(1, 1440);
                slides.folder = slides.folder.filter(|dir| dir.is_absolute());
                Some(Source::Slideshow(slides))
            }
            "wallpaper-engine" => {
                let project: engine::Selection = serde_json::from_str(value).ok()?;
                project.file.is_absolute().then_some(Source::Engine(project))
            }
            "video" => {
                let path: PathBuf = serde_json::from_str(value).ok()?;
                (path.is_absolute() && engine::is_video(&path)).then_some(Source::Video(path))
            }
            _ => None,
        }
    }

    pub fn animated(&self) -> bool {
        matches!(self, Self::Engine(_) | Self::Video(_))
    }

    pub fn video(&self) -> Option<&Path> {
        match self {
            Self::Video(path) => Some(path),
            Self::Engine(p) if p.kind == engine::Kind::Video => Some(&p.file),
            _ => None,
        }
    }

    pub fn still(&self, settings: &Settings, hour: i32) -> PathBuf {
        let picture = match self {
            Self::Picture(path) => path.clone(),
            Self::TimeOfDay => run::wallpaper_for_hour(hour).1,
            Self::Slideshow(slides) => slides.picture(slides.pictures(settings)),
            Self::Engine(engine::Selection {
                preview: Some(path), ..
            }) if path.is_file() => path.clone(),
            Self::Engine(_) | Self::Video(_) => self
                .video()
                .and_then(|path| {
                    use std::os::unix::fs::MetadataExt;
                    thumbnails::cached(path, Some(path.metadata().ok()?.mtime()))
                })
                .unwrap_or_else(|| DEFAULT_WALLPAPER.into()),
        };
        if picture.is_file() {
            picture
        } else {
            DEFAULT_WALLPAPER.into()
        }
    }
}

pub fn resolve(settings: &Settings, source: &Source, hour: i32) -> Drawn {
    if !settings.wallpaper_options.paused {
        if let Some(path) = source.video().filter(|p| p.is_file() && engine::is_video(p)) {
            return Drawn::Video(path.to_path_buf());
        }
        if let Source::Engine(project) = source {
            if let Some(argv) = project.command(settings) {
                return Drawn::Program(argv);
            }
        }
    }
    Drawn::Picture(source.still(settings, hour))
}

/// The wallpaper of every desktop that has none of its own.
pub fn for_all(settings: &Settings) -> Source {
    if settings.dynamic_wallpaper {
        Source::TimeOfDay
    } else if let Some(source @ (Source::Slideshow(_) | Source::Engine(_) | Source::Video(_))) =
        settings.wallpaper.to_str().and_then(Source::decode)
    {
        source
    } else {
        Source::Picture(settings.wallpaper.clone())
    }
}

/// Desktop `number`'s (from 1) own wallpaper, if it has one.
pub fn own(settings: &Settings, number: u32) -> Option<Source> {
    let slot = settings.desktop_wallpapers.get((number as usize).checked_sub(1)?)?;
    Source::decode(slot)
}

/// What desktop `number` (from 1) shows.
pub fn for_desktop(settings: &Settings, number: u32) -> Source {
    own(settings, number).unwrap_or_else(|| for_all(settings))
}

/// Set the wallpaper of every desktop (`None`) or of one.
pub fn set(settings: &mut Settings, desktop: Option<u32>, source: &Source) {
    match desktop.map(|n| (n as usize).checked_sub(1).filter(|&i| i < DESKTOPS)) {
        Some(None) => {}
        Some(Some(i)) => settings.desktop_wallpapers[i] = source.encode(),
        None => match source {
            Source::Picture(path) => {
                settings.wallpaper = path.clone();
                settings.dynamic_wallpaper = false;
            }
            Source::TimeOfDay => settings.dynamic_wallpaper = true,
            Source::Slideshow(_) | Source::Engine(_) | Source::Video(_) => {
                settings.wallpaper = source.encode().into();
                settings.dynamic_wallpaper = false;
            }
        },
    }
}

/// Desktop `number` goes back to the wallpaper of every desktop.
pub fn use_all(settings: &mut Settings, number: u32) {
    if let Some(slot) = (number as usize)
        .checked_sub(1)
        .and_then(|i| settings.desktop_wallpapers.get_mut(i))
    {
        slot.clear();
    }
}

/// The lock screen always uses a still picture, including for live wallpapers.
pub fn still_picture(settings: &Settings, number: u32) -> PathBuf {
    for_desktop(settings, number).still(settings, run::current_hour())
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| ["jpg", "jpeg", "png", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn pictures_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_picture(p) && p.is_file() && p.to_str().is_some())
        .collect();
    found.sort();
    found
}

/// The gallery: the system's wallpapers, the person's own folder, the folders they added, and any
/// picture in use that is in none of them (chosen on its own), each once.
pub fn gallery(settings: &Settings) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let folders = [PathBuf::from(run::WALLPAPERS), run::own_wallpapers()]
        .into_iter()
        .chain(settings.wallpaper_folders.iter().cloned());
    for folder in folders {
        for picture in pictures_in(&folder) {
            if seen.insert(picture.clone()) {
                all.push(picture);
            }
        }
    }
    let in_use = std::iter::once(for_all(settings)).chain((1..=DESKTOPS as u32).filter_map(|n| own(settings, n)));
    for source in in_use {
        if let Source::Picture(path) = source {
            if path.is_file() && seen.insert(path.clone()) {
                all.push(path);
            }
        }
    }
    all
}

pub fn add_folder(settings: &mut Settings, folder: &Path) {
    if folder.is_dir()
        && !settings.wallpaper_folders.iter().any(|f| f == folder)
        && !folder.to_string_lossy().contains('\n')
    {
        settings.wallpaper_folders.push(folder.to_path_buf());
    }
}

pub fn remove_folder(settings: &mut Settings, folder: &Path) {
    settings.wallpaper_folders.retain(|f| f != folder);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_written_and_read_back() {
        for source in [Source::Picture("/home/a b/sea.png".into()), Source::TimeOfDay] {
            assert_eq!(Source::decode(&source.encode()), Some(source));
        }
        assert_eq!(Source::decode(""), None);
        assert_eq!(Source::decode("picture:"), None);
        assert_eq!(Source::decode("bing-daily"), None);
    }

    #[test]
    fn each_desktop_falls_back_to_the_one_for_all() {
        let mut settings = Settings::parse("wallpaper=/a.jpg\n");
        set(&mut settings, Some(2), &Source::TimeOfDay);
        set(&mut settings, Some(9), &Source::Picture("/ignored.jpg".into()));
        assert_eq!(for_desktop(&settings, 1), Source::Picture("/a.jpg".into()));
        assert_eq!(for_desktop(&settings, 2), Source::TimeOfDay);
        // Kept across saving.
        let settings_again = Settings::parse(&settings.serialize());
        assert_eq!(for_desktop(&settings_again, 2), Source::TimeOfDay);
        assert_eq!(
            settings_again
                .desktop_wallpapers
                .iter()
                .filter(|s| !s.is_empty())
                .count(),
            1
        );
        set(&mut settings, None, &Source::Picture("/b.jpg".into()));
        assert_eq!(
            (settings.wallpaper.clone(), for_desktop(&settings, 4)),
            ("/b.jpg".into(), Source::Picture("/b.jpg".into()))
        );
        use_all(&mut settings, 2);
        assert_eq!(for_desktop(&settings, 2), Source::Picture("/b.jpg".into()));
    }

    #[test]
    fn missing_pictures_show_the_default() {
        assert_eq!(
            resolve(&Settings::default(), &Source::Picture("/nowhere/x.jpg".into()), 12),
            Drawn::Picture(DEFAULT_WALLPAPER.into())
        );
    }

    #[test]
    fn added_folders_join_the_gallery_once() {
        let dir = std::env::temp_dir().join(format!("valkyrie-wallpapers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.png", "a.JPG", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let mut settings = Settings::default();
        add_folder(&mut settings, &dir);
        add_folder(&mut settings, &dir);
        assert_eq!(settings.wallpaper_folders.len(), 1);
        set(&mut settings, Some(3), &Source::Picture(dir.join("b.png")));
        let shown = gallery(&settings);
        assert_eq!(
            shown.iter().filter(|p| p.starts_with(&dir)).collect::<Vec<_>>(),
            [&dir.join("a.JPG"), &dir.join("b.png")]
        );
        remove_folder(&mut settings, &dir);
        // Still in use on desktop 3, so still shown.
        assert!(gallery(&settings).contains(&dir.join("b.png")) && !gallery(&settings).contains(&dir.join("a.JPG")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
