//! Quick Settings overview and Colors & Themes.

use serde_json::{json, Value};

use valkyrie_core::{
    config::{self, Settings},
    i18n::tr,
    theme::{ACCENTS, THEMES},
};

use super::ui::{button, open_page, refresh, refresh_page, scale, toggle, Ui};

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

/// Colors & Themes page (Theme, Accent colour, Window opacity).
pub fn build(page: &mut Ui) {
    let settings = Settings::load();
    themes(page, &settings);
    accents(page, &settings);
    windows(page, &settings);
    page.section("Wallpaper");
    page.line(vec![button("Configure Desktop and Wallpaper…", || open_page("wallpaper")).style("primary")]);
}
