//! Quick Settings overview, Colors & Themes, and the Plasma-style Wallpaper page.

use serde_json::{json, Value};
use std::{cell::Cell, path::PathBuf};

use valkyrie_core::{
    config::{self, Settings},
    i18n::tr,
    run,
    theme::{ACCENTS, THEMES},
    wallpaper::{self, Drawn, Source, DESKTOPS},
};

use super::ui::{button, choice, open_page, refresh, refresh_page, scale, toggle, Ui};

thread_local! {
    /// Whose wallpaper the page shows: 0 for every desktop, or a desktop's number.
    static DESKTOP: Cell<u32> = const { Cell::new(0) };
}

const POSITIONING: [(&str, &str); 5] = [
    ("Scaled and cropped", "fill"),
    ("Scaled", "fit"),
    ("Centered", "center"),
    ("Tiled", "tile"),
    ("Stretched", "stretch"),
];

/// The colours a theme's preview runs through, top left to bottom right.
fn preview(id: &str) -> Vec<&'static str> {
    match id {
        "light" => vec!["#ECEFF4", "#C3CCDA"],
        "aurora" => vec!["#0F1B22", "#2A6A6A", "#4A3A6A"],
        "contrast" => vec!["#000000", "#000000", "#FFFFFF", "#FFFFFF"],
        _ => vec!["#0D0F14", "#2E3440"],
    }
}

fn themes(page: &mut Ui, settings: &Settings) {
    page.section("Theme");
    let themes: Vec<Value> = THEMES.iter().map(|t| json!({ "id": t.id, "name": tr(t.name), "colors": preview(t.id) })).collect();
    page.special("themes", json!({ "current": settings.theme, "themes": themes }), |v| {
        if let Some(id) = v.as_str().and_then(|id| THEMES.iter().find(|t| t.id == id)) {
            config::update(|s| s.theme = id.id.into());
            refresh();
        }
    });
}

fn accents(page: &mut Ui, settings: &Settings) {
    page.section("Accent colour");
    let accents: Vec<Value> = ACCENTS.iter().map(|(name, color)| json!({ "name": name, "color": color })).collect();
    page.special("accents", json!({ "current": settings.accent, "accents": accents }), |v| {
        if let Some(name) = v.as_str().and_then(|n| ACCENTS.iter().find(|a| a.0 == n)) {
            config::update(|s| s.accent = name.0.into());
            refresh();
        }
    });
}

fn windows(page: &mut Ui, settings: &Settings) {
    page.section("Windows");
    page.row("Window opacity", scale(40.0, 100.0, f64::from(settings.window_opacity), |v| {
        config::update(|s| s.window_opacity = v.clamp(40, 100) as u32);
    }));
    page.note("Lower it to see the wallpaper through windows. High contrast always uses solid windows.");
}

/// Top-level Quick Settings landing page (Plasma 6 style).
pub fn quick_overview(page: &mut Ui) {
    let settings = Settings::load();
    themes(page, &settings);
    accents(page, &settings);
    windows(page, &settings);
    page.section("Common settings");
    page.line(vec![
        button("Wallpaper", || open_page("wallpaper")).style("primary"),
        button("Display & Monitor", || open_page("display")),
        button("Wi-Fi & Internet", || open_page("network")),
        button("Sound", || open_page("sound")),
        button("Users", || open_page("users")),
        button("Power", || open_page("power")),
        button("Updates", || open_page("updates")),
    ]);
    page.section("Quick Settings tiles");
    page.note("Choose which tiles appear and change their order. Changes apply the next time Quick Settings opens.");
    let mut names = [("wifi", "Wi-Fi"), ("bluetooth", "Bluetooth"), ("night", "Night light"), ("quiet", "Do not disturb"), ("power", "Power mode")];
    // In the order they appear, the hidden ones last, so a move shows here too.
    names.sort_by_key(|(id, _)| settings.quick_tiles.iter().position(|tile| tile == id).unwrap_or(usize::MAX));
    for (id, name) in names {
        let enabled = settings.quick_tiles.iter().any(|tile| tile == id);
        let position = settings.quick_tiles.iter().position(|tile| tile == id);
        let toggle_id = id.to_string();
        let up_id = id.to_string();
        let down_id = id.to_string();
        let up_enabled = position.is_some_and(|i| i > 0);
        let down_enabled = position.is_some_and(|i| i + 1 < settings.quick_tiles.len());
        page.row_with(name, vec![
            toggle(enabled, move |show| {
                let id = toggle_id.clone();
                config::update(move |s| {
                    s.quick_tiles.retain(|tile| tile != &id);
                    if show { s.quick_tiles.push(id); }
                });
                refresh_page("quick");
            }),
            button("Move up", move || {
                let id = up_id.clone();
                config::update(move |s| if let Some(i) = s.quick_tiles.iter().position(|tile| tile == &id) {
                    if i > 0 { s.quick_tiles.swap(i, i - 1); }
                });
                refresh_page("quick");
            }).enabled(up_enabled),
            button("Move down", move || {
                let id = down_id.clone();
                config::update(move |s| if let Some(i) = s.quick_tiles.iter().position(|tile| tile == &id) {
                    if i + 1 < s.quick_tiles.len() { s.quick_tiles.swap(i, i + 1); }
                });
                refresh_page("quick");
            }).enabled(down_enabled),
        ]);
    }
}

/// Dedicated Plasma-style Wallpaper configuration page.
pub fn wallpaper_page(page: &mut Ui) {
    let settings = Settings::load();
    let desktop = DESKTOP.with(Cell::get).min(DESKTOPS as u32);
    let scope = (desktop > 0).then_some(desktop);

    page.section("Wallpaper");
    let mut names = vec![tr("All desktops")];
    names.extend((1..=DESKTOPS).map(|n| format!("{} {n}", tr("Desktop"))));
    page.row("Wallpaper for", choice(&names, desktop as usize, |i| {
        DESKTOP.with(|d| d.set(i as u32));
        refresh();
    }));

    let own = scope.and_then(|n| wallpaper::own(&settings, n));
    if let Some(n) = scope {
        page.row("Same as all desktops", toggle(own.is_none(), move |same| {
            config::update(|s| {
                if same {
                    wallpaper::use_all(s, n);
                } else {
                    let all = wallpaper::for_all(s);
                    wallpaper::set(s, Some(n), &all);
                }
            });
            refresh();
        }));
    }

    let source = scope.map_or_else(|| wallpaper::for_all(&settings), |n| wallpaper::for_desktop(&settings, n));
    let wp_types = vec![tr("Image"), tr("Dynamic (time of day)")];
    let cur_type = usize::from(source == Source::TimeOfDay);
    page.row("Wallpaper type", choice(&wp_types, cur_type, move |i| {
        config::update(|s| {
            let now = if i == 1 {
                Source::TimeOfDay
            } else {
                match wallpaper::resolve(&Source::TimeOfDay, run::current_hour()) {
                    Drawn::Picture(path) => Source::Picture(path),
                    Drawn::Program(_) => wallpaper::for_all(s),
                }
            };
            wallpaper::set(s, scope, &now);
        });
        refresh();
    }));

    let pos_names: Vec<String> = POSITIONING.iter().map(|(label, _)| tr(label)).collect();
    let cur_pos = POSITIONING.iter().position(|(_, code)| *code == settings.wallpaper_mode).unwrap_or(0);
    page.row("Positioning", choice(&pos_names, cur_pos, |i| {
        let mode = POSITIONING[i].1.to_string();
        config::update(move |s| s.wallpaper_mode = mode);
        refresh();
    }));

    let pictures: Vec<Value> = wallpaper::gallery(&settings)
        .iter()
        .map(|path| {
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Wallpaper")
                .replace(['-', '_'], " ");
            json!({
                "path": path,
                "title": title,
                "active": source == Source::Picture(path.clone()),
            })
        })
        .collect();
    page.special("wallpapers", json!({ "pictures": pictures }), move |v| {
        if let Some(open_path) = v.get("openFolder").and_then(Value::as_str) {
            if let Some(dir) = std::path::Path::new(open_path).parent() {
                run::start("valkyrie-files", &[&dir.to_string_lossy()]);
            }
            return;
        }
        let picture = v.as_str().or_else(|| v.get("picture").and_then(Value::as_str));
        if let Some(path) = picture.map(PathBuf::from).filter(|p| p.is_file()) {
            config::update(|s| wallpaper::set(s, scope, &Source::Picture(path)));
            refresh();
        } else if let Some(folder) = v.get("folder").and_then(Value::as_str) {
            config::update(|s| wallpaper::add_folder(s, std::path::Path::new(folder)));
            refresh();
        }
    });

    if source == Source::TimeOfDay {
        let parts: Vec<Value> = run::DAY_PARTS
            .iter()
            .map(|&(name, first, last, _)| {
                json!({ "name": tr(name), "first": first, "hours": format!("{first:02}:00 – {last:02}:59"), "path": run::wallpaper_for_hour(first).1 })
            })
            .collect();
        page.special("dayparts", json!({ "parts": parts, "hour": run::current_hour() }), |_| {});
    }

    if !settings.wallpaper_folders.is_empty() {
        page.section("Added folders");
        for folder in &settings.wallpaper_folders {
            let gone = folder.clone();
            page.row(&folder.display().to_string(), button("Remove", move || {
                config::update(|s| wallpaper::remove_folder(s, &gone));
                refresh();
            }));
        }
    }
    page.note(&format!("{} {}.", tr("Your own images appear here when you put them in"), run::own_wallpapers().display()));
}

/// Colors & Themes page (Theme, Accent colour, Window opacity).
pub fn build(page: &mut Ui) {
    let settings = Settings::load();
    themes(page, &settings);
    accents(page, &settings);
    windows(page, &settings);
    page.section("Wallpaper");
    page.line(vec![button("Configure Desktop and Wallpaper…", || open_page("wallpaper")).style("primary")]);
}
