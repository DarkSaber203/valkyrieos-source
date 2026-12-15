//! What each desktop's wallpaper is and how it is drawn.
//!
//! A wallpaper is a `Source`. Resolving one gives what to draw now: a picture (swaybg shows it) or
//! a program that draws the wallpaper itself. New kinds — a daily photo that is downloaded (a
//! picture that changes), or Wallpaper Engine (a program) — are a new `Source` variant and a line
//! in `resolve`; the drawer and Settings' gallery stay as they are.
//!
//! In settings.conf `wallpaper=` and `dynamic_wallpaper=` are the wallpaper of every desktop (the
//! lock screen and the log-in screen read them too). `wallpaper_desktop_N=` gives desktop N one of
//! its own, written as `Source::encode`.

use std::path::{Path, PathBuf};

use crate::{
    config::{Settings, DEFAULT_WALLPAPER},
    run,
};

/// Odin's virtual desktops (`odin-wm/src/workspaces.rs` `COUNT`).
pub const DESKTOPS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Picture(PathBuf),
    /// The four pictures of the day, after the clock.
    TimeOfDay,
}

/// What to put on the screen now.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Picture(PathBuf),
    /// A program that draws the wallpaper itself, with its arguments.
    Program(Vec<String>),
}

impl Source {
    pub fn encode(&self) -> String {
        match self {
            Source::Picture(path) => format!("picture:{}", path.display()),
            Source::TimeOfDay => "time-of-day".into(),
        }
    }

    pub fn decode(text: &str) -> Option<Source> {
        match text.trim() {
            "time-of-day" => Some(Source::TimeOfDay),
            other => other.strip_prefix("picture:").filter(|p| !p.is_empty()).map(|p| Source::Picture(p.into())),
        }
    }
}

/// What a source shows at this hour. A picture that is gone shows the default one.
pub fn resolve(source: &Source, hour: i32) -> Drawn {
    let picture = match source {
        Source::Picture(path) => path.clone(),
        Source::TimeOfDay => run::wallpaper_for_hour(hour).1,
    };
    Drawn::Picture(if picture.is_file() { picture } else { DEFAULT_WALLPAPER.into() })
}

/// The wallpaper of every desktop that has none of its own.
pub fn for_all(settings: &Settings) -> Source {
    if settings.dynamic_wallpaper {
        Source::TimeOfDay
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
        },
    }
}

/// Desktop `number` goes back to the wallpaper of every desktop.
pub fn use_all(settings: &mut Settings, number: u32) {
    if let Some(slot) = (number as usize).checked_sub(1).and_then(|i| settings.desktop_wallpapers.get_mut(i)) {
        slot.clear();
    }
}

/// A still picture for desktop `number`, for the lock screen: a program's wallpaper cannot be
/// drawn there, so that falls back to the one for all desktops.
pub fn still_picture(settings: &Settings, number: u32) -> PathBuf {
    let hour = run::current_hour();
    match resolve(&for_desktop(settings, number), hour) {
        Drawn::Picture(path) => path,
        Drawn::Program(_) => match resolve(&for_all(settings), hour) {
            Drawn::Picture(path) => path,
            Drawn::Program(_) => DEFAULT_WALLPAPER.into(),
        },
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["jpg", "jpeg", "png", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn pictures_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> =
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_picture(p)).collect();
    found.sort();
    found
}

/// The gallery: the system's wallpapers, the person's own folder, the folders they added, and any
/// picture in use that is in none of them (chosen on its own), each once.
pub fn gallery(settings: &Settings) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let folders = [PathBuf::from(run::WALLPAPERS), run::own_wallpapers()].into_iter().chain(settings.wallpaper_folders.iter().cloned());
    for folder in folders {
        for picture in pictures_in(&folder) {
            if !all.contains(&picture) {
                all.push(picture);
            }
        }
    }
    let in_use = std::iter::once(for_all(settings)).chain((1..=DESKTOPS as u32).filter_map(|n| own(settings, n)));
    for source in in_use {
        if let Source::Picture(path) = source {
            if path.is_file() && !all.contains(&path) {
                all.push(path);
            }
        }
    }
    all
}

pub fn add_folder(settings: &mut Settings, folder: &Path) {
    if folder.is_dir() && !settings.wallpaper_folders.iter().any(|f| f == folder) && !folder.to_string_lossy().contains('\n') {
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
        assert_eq!(settings_again.desktop_wallpapers.iter().filter(|s| !s.is_empty()).count(), 1);
        set(&mut settings, None, &Source::Picture("/b.jpg".into()));
        assert_eq!((settings.wallpaper.clone(), for_desktop(&settings, 4)), ("/b.jpg".into(), Source::Picture("/b.jpg".into())));
        use_all(&mut settings, 2);
        assert_eq!(for_desktop(&settings, 2), Source::Picture("/b.jpg".into()));
    }

    #[test]
    fn missing_pictures_show_the_default() {
        assert_eq!(resolve(&Source::Picture("/nowhere/x.jpg".into()), 12), Drawn::Picture(DEFAULT_WALLPAPER.into()));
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
        assert_eq!(shown.iter().filter(|p| p.starts_with(&dir)).collect::<Vec<_>>(), [&dir.join("a.JPG"), &dir.join("b.png")]);
        remove_folder(&mut settings, &dir);
        // Still in use on desktop 3, so still shown.
        assert!(gallery(&settings).contains(&dir.join("b.png")) && !gallery(&settings).contains(&dir.join("a.JPG")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
