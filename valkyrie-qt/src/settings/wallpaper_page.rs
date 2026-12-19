//! The wallpaper chooser. Browsing a library does not replace a background until
//! the user picks something. Keep scans off the GUI thread and scoped to a visit.
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde_json::{json, Value};
use valkyrie_core::{
    config::{self, Settings},
    i18n::tr,
    run, thumbnails,
    wallpaper::{self, engine, Slides, Source, DESKTOPS},
};

use super::ui::{button, choice, forget, later, refresh, toggle, Ui};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Pictures,
    Day,
    Slides,
    Workshop,
    Videos,
}

impl View {
    fn of(source: &Source) -> Self {
        match source {
            Source::Picture(_) => Self::Pictures,
            Source::TimeOfDay => Self::Day,
            Source::Slideshow(_) => Self::Slides,
            Source::Engine(_) => Self::Workshop,
            Source::Video(_) => Self::Videos,
        }
    }
}

thread_local! {
    static DESKTOP: Cell<u32> = const { Cell::new(0) };
    static BROWSE: Cell<Option<View>> = const { Cell::new(None) };
    static FILTER: RefCell<Value> = const { RefCell::new(Value::Null) };
}

pub fn reset_browser() {
    BROWSE.set(None);
    FILTER.replace(Value::Null);
    forget("gallery");
}

fn apply_source(scope: Option<u32>, source: &Source) {
    config::update(|s| {
        wallpaper::set(s, scope, source);
        if source.animated() {
            s.wallpaper_options.retry = s.wallpaper_options.retry.wrapping_add(1);
        }
    });
    BROWSE.set(None);
    forget("gallery");
    refresh();
}

fn workshop(page: &mut Ui, settings: &Settings, source: &Source, scope: Option<u32>) {
    page.section("Wallpaper Engine library");
    page.note(
        "Choose a trusted project downloaded by Steam, or add a Steam library, a project folder or a folder of projects.",
    );
    let extra = settings.wallpaper_options.engine_folders.clone();
    let Some(library) = later("workshop", move || Arc::new(engine::discover(&extra))) else {
        page.note("Looking for Workshop wallpapers…");
        return;
    };
    if library.assets.is_none() && library.unified_player.is_none() {
        page.note("Scene animation needs Wallpaper Engine’s assets folder. Add that folder directly if Steam is on another drive, then select the scene again.");
    }
    match library
        .scene_player
        .as_ref()
        .or(library.unified_player.as_ref())
        .and_then(|player| player.file_name())
        .and_then(|n| n.to_str())
    {
        Some("linux-wallpaper-engine") => {
            page.note("Scene player: linux-wallpaper-engine. Scenes with sound may play audio.")
        }
        Some("linux-wallpaperengine-kde") => {
            page.note("Scene and web player: linux-wallpaperengine-kde. Scene audio is muted.")
        }
        Some(_) => page.note("Scene player: linux-wallpaperengine. Scene audio is muted."),
        None => page.note("Scenes show a still preview until a compatible Wallpaper Engine scene renderer is installed."),
    }
    page.note(if library.web_player.is_some() || library.unified_player.is_some() {
        "Web projects use the installed Wayland wallpaper renderer. Each page controls its own layout and frame rate. Only use projects you trust."
    } else {
        "Web projects show a still preview until a compatible Wallpaper Engine web renderer is installed."
    });
    let active = if let Source::Engine(p) = source {
        Some(&p.file)
    } else {
        None
    };
    if active.is_some_and(|file| !library.projects.iter().any(|p| &p.selection.file == file)) {
        page.note("The selected project is missing from this library. Reconnect the drive and rescan, or choose another project.");
    }
    if library.projects.is_empty() {
        page.note("No supported Wallpaper Engine projects found.");
    }
    let cards = library
        .projects
        .iter()
        .map(|p| {
            let selection = &p.selection;
            let ready = match selection.kind {
                engine::Kind::Scene => library.unified_player.is_some()
                    || (library.scene_player.is_some() && selection.assets.is_some()),
                engine::Kind::Web => library.web_player.is_some() || library.unified_player.is_some(),
                engine::Kind::Video => true,
            };
            json!({
                "kind": selection.kind, "id": p.id, "file": selection.file, "title": p.title,
                "preview": selection.preview.as_deref().map(thumbnails::file_uri),
                "active": active == Some(&selection.file),
                "still": !ready, "favorite": settings.wallpaper_options.favorites.contains(&selection.file),
            })
        })
        .collect();
    gallery(page, "workshop", cards, move |v| {
        if let Some(project) = index(v, "choose").and_then(|i| library.projects.get(i)) {
            apply_source(scope, &Source::Engine(project.selection.clone()));
        } else if let Some(project) = index(v, "favorite").and_then(|i| library.projects.get(i)) {
            let file = &project.selection.file;
            config::update(|s| {
                let favorites = &mut s.wallpaper_options.favorites;
                if favorites.contains(file) {
                    favorites.retain(|p| p != file);
                } else {
                    favorites.push(file.clone());
                }
            });
            refresh();
        } else if v["browse"].as_bool() == Some(true) {
            run::start("xdg-open", &["https://steamcommunity.com/app/431960/workshop/"]);
        }
    });
    folders(page, &settings.wallpaper_options.engine_folders, true);
}

fn index(v: &Value, key: &str) -> Option<usize> {
    v[key].as_u64().and_then(|n| usize::try_from(n).ok())
}

fn gallery(page: &mut Ui, mode: &'static str, cards: Vec<Value>, choose: impl Fn(&Value) + 'static) {
    let filter = FILTER.with_borrow(Clone::clone);
    let files: Vec<PathBuf> = cards
        .iter()
        .map(|c| PathBuf::from(c["file"].as_str().unwrap_or_default()))
        .collect();
    page.special(
        "wallpapers",
        json!({ "mode": mode, "pictures": cards, "filter": filter }),
        move |v| {
            if let Some(state) = v.get("filter") {
                FILTER.replace(state.clone());
            } else if let Some(dir) = index(v, "openFolder")
                .and_then(|i| files.get(i))
                .and_then(|p| p.parent())
            {
                run::start("valkyrie-files", &[&dir.to_string_lossy()]);
            } else if let Some(folder) = v["folder"].as_str() {
                add_folder(folder, mode == "workshop");
            } else if v["rescan"].as_bool() == Some(true) {
                forget(if mode == "workshop" { "workshop" } else { "gallery" });
                refresh();
            } else {
                choose(v);
            }
        },
    );
}

fn folders(page: &mut Ui, list: &[PathBuf], workshop: bool) {
    if list.is_empty() {
        return;
    }
    page.section("Added folders");
    for folder in list {
        let gone = folder.clone();
        page.row(
            &folder.display().to_string(),
            button("Remove", move || {
                config::update(|s| {
                    if workshop {
                        s.wallpaper_options.engine_folders.retain(|folder| folder != &gone);
                    } else {
                        wallpaper::remove_folder(s, &gone);
                        // A slideshow must not keep reading a removed folder.
                        for scope in std::iter::once(None).chain((1..=DESKTOPS as u32).map(Some)) {
                            let source = match scope {
                                Some(n) => wallpaper::own(s, n),
                                None => Some(wallpaper::for_all(s)),
                            };
                            if let Some(Source::Slideshow(mut slides)) = source {
                                if slides.folder.as_ref() == Some(&gone) {
                                    slides.folder = None;
                                    wallpaper::set(s, scope, &Source::Slideshow(slides));
                                }
                            }
                        }
                    }
                });
                forget(if workshop { "workshop" } else { "gallery" });
                refresh();
            }),
        );
    }
}

fn video(page: &mut Ui, source: &Source, scope: Option<u32>) {
    let mut cards = Vec::new();
    if let Source::Video(path) = source {
        let file = path.clone();
        let key = format!("video:{}", path.display());
        let preview = later(&key, move || thumbnails::make_video(&file, Duration::from_secs(6)).ok());
        if preview.is_none() {
            page.note("Preparing a still preview…");
        } else if matches!(preview, Some(None)) {
            page.note("No preview is available. The lock screen will use the default wallpaper.");
        }
        cards.push(card(path, preview.flatten().as_deref(), "video", true));
        page.line(vec![button("Restart playback", move || {
            config::update(|s| s.wallpaper_options.retry = s.wallpaper_options.retry.wrapping_add(1));
        })]);
    }
    gallery(page, "video", cards, move |v| {
        if let Some(path) = v["video"]
            .as_str()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_file() && engine::is_video(p))
        {
            apply_source(scope, &Source::Video(path));
        }
    });
}

fn card(path: &Path, preview: Option<&Path>, kind: &str, active: bool) -> Value {
    json!({
        "kind": kind, "active": active, "file": path, "preview": preview.map(thumbnails::file_uri),
        "title": path.file_stem().unwrap_or_default().to_string_lossy().replace(['-', '_'], " "),
    })
}

fn pictures(page: &mut Ui, settings: &Settings, source: &Source, scope: Option<u32>) {
    let slides = if BROWSE.get().is_none() {
        match source {
            Source::Slideshow(slides) => Some(slides.clone()),
            _ => None,
        }
    } else {
        None
    };
    let settings_copy = settings.clone();
    let current = slides.clone();
    let Some(paths) = later("gallery", move || {
        let mut paths = if let Some(slides) = current {
            let mut paths = slides.pictures(&settings_copy);
            slides.order(&mut paths);
            paths
        } else {
            wallpaper::gallery(&settings_copy)
        };
        paths.retain(|path| path.to_str().is_some());
        Arc::new(paths)
    }) else {
        page.note("Looking for pictures…");
        return;
    };
    let active = match source {
        Source::Picture(path) => Some(path),
        Source::Slideshow(s) if slides.is_some() && !paths.is_empty() => {
            paths.get(s.position().rem_euclid(paths.len() as i64) as usize)
        }
        _ => None,
    };
    if slides.is_some() {
        page.note(if paths.is_empty() {
            "This folder has no pictures. Choose a different folder above."
        } else {
            "Choose any picture to jump to it without stopping the slideshow."
        });
    }
    let cards = paths
        .iter()
        .map(|path| card(path, Some(path), "image", active == Some(path)))
        .collect();
    let mode = if slides.is_some() { "slides" } else { "image" };
    gallery(page, mode, cards, move |v| {
        if let Some(i) = index(v, "choose").filter(|&i| i < paths.len()) {
            if let Some(mut slides) = slides.clone() {
                slides.step(i as i64 - slides.position().rem_euclid(paths.len() as i64));
                apply_source(scope, &Source::Slideshow(slides));
            } else {
                apply_source(scope, &Source::Picture(paths[i].clone()));
            }
        } else if let Some(path) = v["picture"].as_str().map(PathBuf::from) {
            if path.is_absolute() && path.is_file() && !path.to_string_lossy().chars().any(char::is_control) {
                apply_source(scope, &Source::Picture(path));
            }
        }
    });
    folders(page, &settings.wallpaper_folders, false);
    page.note(&format!(
        "{} {}.",
        tr("Your own images appear here when you put them in"),
        run::own_wallpapers().display()
    ));
}

pub fn build(page: &mut Ui) {
    let settings = Settings::load();
    let desktop = DESKTOP.get().min(DESKTOPS as u32);
    let scope = (desktop > 0).then_some(desktop);
    let source = scope.map_or_else(
        || wallpaper::for_all(&settings),
        |n| wallpaper::for_desktop(&settings, n),
    );
    let active = View::of(&source);
    let view = BROWSE.get().unwrap_or(active);

    let mut names = vec![tr("All desktops")];
    names.extend((1..=DESKTOPS).map(|n| format!("{} {n}", tr("Desktop"))));
    page.row(
        "Wallpaper for",
        choice(&names, desktop as usize, |i| {
            DESKTOP.set(i as u32);
            reset_browser();
            refresh();
        }),
    );

    if let Some(n) = scope {
        page.row(
            "Same as all desktops",
            toggle(wallpaper::own(&settings, n).is_none(), move |same| {
                config::update(|s| {
                    if same {
                        wallpaper::use_all(s, n);
                    } else {
                        let all = wallpaper::for_all(s);
                        wallpaper::set(s, Some(n), &all);
                    }
                });
                reset_browser();
                refresh();
            }),
        );
    }

    let views = [View::Pictures, View::Day, View::Slides, View::Workshop, View::Videos];
    let labels = [
        "Image",
        "Dynamic (time of day)",
        "Slideshow",
        "Wallpaper Engine",
        "Local video",
    ]
    .map(tr);
    page.row(
        "Wallpaper type",
        choice(&labels, view as usize, move |i| {
            let target = views[i];
            reset_browser();
            if target == active {
                refresh();
            } else {
                match target {
                    View::Day => apply_source(scope, &Source::TimeOfDay),
                    View::Slides => apply_source(scope, &Source::Slideshow(Slides::default())),
                    _ => {
                        BROWSE.set(Some(target));
                        refresh();
                    }
                }
            }
        }),
    );
    if view != active {
        page.note("Choose a wallpaper below to apply it. Your current wallpaper stays in place until then.");
        page.line(vec![button("Back to current wallpaper", || {
            reset_browser();
            refresh();
        })]);
    }

    if view == View::Slides {
        if let Source::Slideshow(slides) = &source {
            slideshow(page, &settings, scope, slides);
        }
    }
    if matches!(view, View::Videos | View::Workshop) {
        playback(page, &settings, view);
    }
    let mut positioning = vec![
        ("Scaled and cropped", "fill"),
        ("Scaled", "fit"),
        ("Stretched", "stretch"),
    ];
    if !matches!(view, View::Videos | View::Workshop) {
        positioning.extend([("Centered", "center"), ("Tiled", "tile")]);
    }
    let pos = positioning
        .iter()
        .position(|(_, mode)| *mode == settings.wallpaper_mode)
        .unwrap_or(0);
    let labels: Vec<_> = positioning.iter().map(|(title, _)| tr(title)).collect();
    page.row(
        "Positioning",
        choice(&labels, pos, move |i| {
            config::update(|s| s.wallpaper_mode = positioning[i].1.into());
            refresh();
        }),
    );

    match view {
        View::Workshop => workshop(page, &settings, &source, scope),
        View::Videos => video(page, &source, scope),
        View::Day => {
            let parts: Vec<Value> = run::DAY_PARTS.iter().map(|&(name, first, last, _)| {
                json!({ "name": tr(name), "first": first, "hours": format!("{first:02}:00 – {last:02}:59"), "path": run::wallpaper_for_hour(first).1 })
            }).collect();
            page.special(
                "dayparts",
                json!({ "parts": parts, "hour": run::current_hour() }),
                |_| {},
            );
        }
        View::Slides | View::Pictures => pictures(page, &settings, &source, scope),
    }
}

fn playback(page: &mut Ui, settings: &Settings, view: View) {
    let options = &settings.wallpaper_options;
    page.section("Live wallpaper playback");
    page.row(
        "Pause on all desktops",
        toggle(options.paused, |value| {
            config::update(|s| s.wallpaper_options.paused = value);
            refresh();
        }),
    );
    page.row(
        "Pause for fullscreen apps",
        toggle(options.pause_fullscreen, |value| {
            config::update(|s| s.wallpaper_options.pause_fullscreen = value);
        }),
    );
    page.row(
        "Pause on battery power",
        toggle(options.pause_battery, |value| {
            config::update(|s| s.wallpaper_options.pause_battery = value);
        }),
    );
    if view == View::Workshop {
        let rates = [15, 24, 30, 60];
        let labels = rates.map(|fps| format!("{fps} {}", tr("fps")));
        let current = rates.iter().position(|r| *r == options.fps).unwrap_or(2);
        page.row(
            "Scene and web target frame rate",
            choice(&labels, current, move |i| {
                config::update(|s| s.wallpaper_options.fps = rates[i]);
            }),
        );
    }
    page.note("Pausing shows a still picture. Playback starts over when resumed. Videos loop silently at their own frame rate.");
}

fn slideshow(page: &mut Ui, settings: &Settings, scope: Option<u32>, slides: &Slides) {
    let mut folders = vec![None, Some(PathBuf::from(run::WALLPAPERS)), Some(run::own_wallpapers())];
    for path in settings.wallpaper_folders.iter().chain(slides.folder.iter()) {
        if !folders.iter().any(|p| p.as_ref() == Some(path)) {
            folders.push(Some(path.clone()));
        }
    }
    let mut names = vec![tr("All pictures"), tr("System wallpapers"), tr("My wallpapers")];
    names.extend(folders.iter().skip(3).flatten().map(|dir| dir.display().to_string()));
    let selected = folders.iter().position(|dir| *dir == slides.folder).unwrap_or(0);
    let current = slides.clone();
    page.row(
        "Pictures from",
        choice(&names, selected, move |i| {
            let mut next = current.clone();
            next.folder = folders[i].clone();
            apply_source(scope, &Source::Slideshow(next));
        }),
    );
    let intervals = [1, 5, 10, 15, 30, 60, 120, 360, 1440];
    let names = intervals.map(|minutes| match minutes {
        1 => tr("1 minute"),
        60 => tr("1 hour"),
        120 => tr("2 hours"),
        360 => tr("6 hours"),
        1440 => tr("1 day"),
        _ => format!("{minutes} {}", tr("minutes")),
    });
    let selected = intervals
        .iter()
        .position(|n| *n == slides.interval_minutes)
        .unwrap_or(4);
    let current = slides.clone();
    page.row(
        "Change picture every",
        choice(&names, selected, move |i| {
            let mut next = current.clone();
            next.change_interval(intervals[i]);
            apply_source(scope, &Source::Slideshow(next));
        }),
    );
    let current = slides.clone();
    page.row(
        "Shuffle pictures",
        toggle(slides.shuffle, move |enabled| {
            let mut next = current.clone();
            next.shuffle = enabled;
            apply_source(scope, &Source::Slideshow(next));
        }),
    );
    let action = |label: &str, step: i64| {
        let current = slides.clone();
        button(label, move || {
            let mut next = current.clone();
            if step == 0 {
                next.toggle_pause();
            } else {
                next.step(step);
            }
            apply_source(scope, &Source::Slideshow(next));
        })
    };
    page.line(vec![
        action("Previous", -1),
        action(
            if slides.paused() {
                "Resume slideshow"
            } else {
                "Pause slideshow"
            },
            0,
        ),
        action("Next", 1),
    ]);
}

fn add_folder(folder: &str, workshop: bool) {
    let path = Path::new(folder);
    if !path.is_absolute() || !path.is_dir() || folder.chars().any(char::is_control) {
        return;
    }
    config::update(|s| {
        if workshop {
            if !s.wallpaper_options.engine_folders.iter().any(|dir| dir == path) {
                s.wallpaper_options.engine_folders.push(path.to_path_buf());
            }
        } else {
            wallpaper::add_folder(s, path);
        }
    });
    forget(if workshop { "workshop" } else { "gallery" });
    refresh();
}
