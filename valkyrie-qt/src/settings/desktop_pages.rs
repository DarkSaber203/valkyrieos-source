//! Notifications, the taskbar, default apps and apps started at log in.

use std::{cell::RefCell, path::PathBuf};

use valkyrie_core::{
    autostart,
    config::{self, Settings},
    desktop, mime_apps,
};

use super::ui::{self, button, entry, notify, pick, refresh_page, scale, searchable, toggle, value, Ui};

const QUIET_TIMERS: [(&str, i32); 6] = [
    ("Choose a duration", 0), ("15 minutes", 15), ("30 minutes", 30),
    ("1 hour", 60), ("2 hours", 120), ("4 hours", 240),
];
const HISTORY_LIMITS: [(&str, u32); 6] = [
    ("No age limit", 0), ("1 day", 1), ("3 days", 3), ("7 days", 7), ("14 days", 14), ("30 days", 30),
];

const SECONDS: [(&str, u32); 6] =
    [("3 seconds", 3), ("5 seconds", 5), ("8 seconds", 8), ("12 seconds", 12), ("20 seconds", 20), ("30 seconds", 30)];

const CORNERS: [(&str, &str); 4] = [
    ("Bottom right", "bottom-right"),
    ("Bottom left", "bottom-left"),
    ("Top right", "top-right"),
    ("Top left", "top-left"),
];

const NOTIFICATION_PRIORITY: [(&str, i8); 4] = [
    ("Application default", -1),
    ("Low", 0),
    ("Normal", 1),
    ("Critical", 2),
];

const TRAY_VISIBILITY: [(&str, &str); 4] = [
    ("Always show", "always"),
    ("When relevant", "relevant"),
    ("Always hide", "hidden"),
    ("Disabled", "disabled"),
];

const BUILTIN_TRAY: [(&str, &str); 7] = [
    ("Quick Settings", "builtin:quick-settings"),
    ("Clipboard", "builtin:clipboard"),
    ("Volume", "builtin:volume"),
    ("Battery", "builtin:battery"),
    ("Bluetooth", "builtin:bluetooth"),
    ("Network", "builtin:network"),
    ("System updates", "builtin:updates"),
];

thread_local! {
    /// The MIME type being edited in the custom Default Apps section, kept while that page redraws.
    static CUSTOM_MIME: RefCell<String> = const { RefCell::new(String::new()) };
    static NOTIFICATION_APP: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Ask the notification service something, away from the interface thread.
fn ask_notifications(method: &'static str) {
    std::thread::spawn(move || {
        if let Err(e) = crate::notify::control(method) {
            eprintln!("the notification service did not answer: {e}");
        }
    });
}

pub fn notifications(page: &mut Ui) {
    let settings = Settings::load();
    page.section("Pop-ups");
    page.row("Do not disturb until turned off", toggle(settings.do_not_disturb, |on| {
        config::update(|s| {
            s.do_not_disturb = on;
            if on { s.quiet_for(0); }
        });
        refresh_page("notifications");
    }));
    let mut timer = vec![pick(&QUIET_TIMERS, 0, |minutes| {
        config::update(|s| s.quiet_for(minutes));
        refresh_page("notifications");
    })];
    if settings.quiet_minutes() > 0 {
        timer.push(button("Cancel timer", || {
            config::update(|s| s.quiet_for(0));
            refresh_page("notifications");
        }));
    }
    page.row_with("Do not disturb timer", timer);
    page.note("A timer replaces manual Do not disturb. Scheduled quiet hours and fullscreen rules still apply when it ends.");
    page.row("Turn on automatically for fullscreen apps", toggle(settings.do_not_disturb_fullscreen, |on| {
        config::update(|s| s.do_not_disturb_fullscreen = on)
    }));
    page.row("Schedule Do not disturb daily", toggle(settings.do_not_disturb_schedule, |on| {
        config::update(|s| s.do_not_disturb_schedule = on)
    }));
    const TIME_PATTERN: &str = "^(?:[01][0-9]|2[0-3]):[0-5][0-9]$";
    page.row("Schedule starts", entry(&format!("Current time: {}", settings.do_not_disturb_start), "Save", TIME_PATTERN, |time| {
        config::update(|s| s.do_not_disturb_start = time);
        refresh_page("notifications");
    }));
    page.row("Schedule ends", entry(&format!("Current time: {}", settings.do_not_disturb_end), "Save", TIME_PATTERN, |time| {
        config::update(|s| s.do_not_disturb_end = time);
        refresh_page("notifications");
    }));
    page.note("Times use your local 24-hour clock. Overnight schedules are supported.");
    page.row("Show each one for", pick(&SECONDS, settings.popup_seconds, |v| config::update(|s| s.popup_seconds = v)));
    let corner = CORNERS.iter().map(|c| c.1).find(|c| *c == settings.popup_corner).unwrap_or("bottom-right");
    page.row("Where they appear", pick(&CORNERS, corner, |v| config::update(|s| s.popup_corner = v.into())));

    page.section("History");
    page.row("Keep past notifications", toggle(settings.keep_notifications, |on| {
        config::update(|s| s.keep_notifications = on);
        refresh_page("notifications");
    }));
    let current_days = settings.notification_history_days;
    page.row("Remove history older than", pick(&HISTORY_LIMITS, current_days, move |days| {
        if days > 0 && (current_days == 0 || days < current_days) {
            ui::ask(ui::Question {
                title: "Shorten notification history?".into(),
                text: "The notification service will permanently remove older messages, including ones already saved.".into(),
                accept: "Shorten history".into(),
                danger: true,
                ..ui::Question::default()
            }, move |ok, _| {
                if ok { config::update(|s| s.notification_history_days = days); }
                refresh_page("notifications");
            });
        } else {
            config::update(|s| s.notification_history_days = days);
            refresh_page("notifications");
        }
    }));
    page.note("History keeps up to 100 notifications. Turning off history stops new messages from being saved.");
    page.line(vec![
        button("Open notification centre", || ask_notifications("Toggle")),
        button("Clear all", || ui::confirm("Clear all notifications?", "This removes all saved messages.", "Clear all", || ask_notifications("Clear"))),
        button("Send a test notification", || notify("Test notification", "This is how they look.")),
    ]);
    page.note("Urgent notifications still appear while Do not disturb is on.");

    let mut apps = std::collections::BTreeMap::<String, String>::new();
    for notice in valkyrie_core::notices::History::load().notices {
        let key = crate::notify::notification_app_key(&notice.app_id, &notice.app);
        apps.entry(key).or_insert_with(|| notice.sender().to_string());
    }
    // A rule must remain reversible even after its app's last message expires or is cleared.
    for id in settings.notification_blocked_apps.iter()
        .chain(&settings.notification_popup_off_apps)
        .chain(&settings.notification_sound_off_apps)
        .chain(&settings.notification_history_off_apps)
        .chain(settings.notification_priority.keys())
    {
        apps.entry(id.clone()).or_insert_with(|| id.clone());
    }
    page.section("Apps");
    if apps.is_empty() {
        page.note("Apps appear here after their first saved notification.");
        return;
    }

    let mut entries: Vec<_> = apps.into_iter().collect();
    entries.sort_by_cached_key(|(_, name)| name.to_lowercase());
    let selected = NOTIFICATION_APP.with(|id| entries.iter().position(|(key, _)| key == &*id.borrow())).unwrap_or(0);
    let key = entries[selected].0.clone();
    let labels: Vec<_> = entries.iter().map(|(id, name)| {
        if id == name { name.clone() } else { format!("{name} · {id}") }
    }).collect();
    page.row("Application", searchable(&labels, selected, move |index| {
        NOTIFICATION_APP.with(|id| *id.borrow_mut() = entries[index].0.clone());
        refresh_page("notifications");
    }));
    page.note("Blocking stops pop-ups and sounds, including critical alerts. The history switch controls new saved messages separately.");
    let allowed = !settings.notification_blocked_apps.contains(&key);
    let rule = |excluded: &[String], list: fn(&mut Settings) -> &mut Vec<String>| {
        let enabled = !excluded.contains(&key);
        let app = key.clone();
        toggle(enabled, move |on| {
            config::update(|s| {
                let ids = list(s);
                ids.retain(|id| id != &app);
                if !on { ids.push(app.clone()); }
            });
            refresh_page("notifications");
        })
    };
    page.row("Allow alerts", rule(&settings.notification_blocked_apps, |s| &mut s.notification_blocked_apps));
    page.row("Pop-ups", rule(&settings.notification_popup_off_apps, |s| &mut s.notification_popup_off_apps).enabled(allowed));
    page.row("Sounds", rule(&settings.notification_sound_off_apps, |s| &mut s.notification_sound_off_apps).enabled(allowed));
    page.row("Save in history", rule(&settings.notification_history_off_apps, |s| &mut s.notification_history_off_apps)
        .enabled(settings.keep_notifications));
    let priority = settings.notification_priority.get(&key).map_or(-1, |v| (*v).min(2) as i8);
    let priority_key = key.clone();
    page.row("Priority", pick(&NOTIFICATION_PRIORITY, priority, move |value| {
        config::update(|s| {
            if value < 0 {
                s.notification_priority.remove(&priority_key);
            } else {
                s.notification_priority.insert(priority_key.clone(), value as u8);
            }
        });
        refresh_page("notifications");
    }).enabled(allowed));
    page.line(vec![button("Reset this app", move || {
        config::update(|s| {
            s.notification_blocked_apps.retain(|id| id != &key);
            s.notification_popup_off_apps.retain(|id| id != &key);
            s.notification_sound_off_apps.retain(|id| id != &key);
            s.notification_history_off_apps.retain(|id| id != &key);
            s.notification_priority.remove(&key);
        });
        refresh_page("notifications");
    })]);
}

pub fn dock(page: &mut Ui) {
    let settings = Settings::load();
    page.section("Look");
    page.row("Icon size", scale(24.0, 56.0, settings.dock_icons.into(), |v| config::update(|s| s.dock_icons = v as u32)));
    page.row("Automatically hide the taskbar", toggle(settings.dock_auto_hide, |on| {
        config::update(|s| s.dock_auto_hide = on)
    }));
    page.note("Move the pointer to the bottom edge to show it. The taskbar stays open while you point at it.");
    page.row("Opacity", scale(0.0, 100.0, settings.taskbar_opacity.into(), |v| {
        config::update(|s| s.taskbar_opacity = v.clamp(0, 100) as u32);
    }));
    page.note("Lower it to see the wallpaper through the taskbar. High contrast always uses a solid taskbar.");
    page.row("Show the date", toggle(settings.dock_date, |on| config::update(|s| s.dock_date = on)));
    page.row("Show clipboard icon", toggle(settings.dock_clipboard, |on| config::update(|s| s.dock_clipboard = on)));
    page.row("24-hour clock", toggle(settings.clock_24h, |on| config::update(|s| s.clock_24h = on)));
    page.row("Show seconds in the taskbar clock", toggle(settings.clock_seconds, |on| {
        config::update(|s| s.clock_seconds = on)
    }));

    page.section("Pinned apps");
    let installed = desktop::everything();
    let count = settings.pinned.len();
    for (at, id) in settings.pinned.iter().enumerate() {
        let name = desktop::find_in(&installed, id)
            .map_or_else(|| format!("{id} ({})", valkyrie_core::i18n::tr("not installed")), |a| a.name.clone());
        let move_to = move |to: usize| {
            config::update(|s| {
                if at < s.pinned.len() && to < s.pinned.len() {
                    s.pinned.swap(at, to);
                }
            });
            refresh_page("dock");
        };
        let up = button("Up", move || move_to(at.saturating_sub(1))).enabled(at > 0);
        let down = button("Down", move || move_to(at + 1)).enabled(at + 1 < count);
        let id = id.clone();
        let unpin = button("Unpin", move || {
            config::update(|s| s.set_pinned(&id, false));
            refresh_page("dock");
        });
        page.row_with(&name, vec![up, down, unpin]);
    }
    let others: Vec<(String, String)> = desktop::all()
        .into_iter()
        .filter(|a| !settings.is_pinned(&a.id))
        .map(|a| (a.id, a.name))
        .collect();
    let mut names = vec![valkyrie_core::i18n::tr("Choose an app…")];
    names.extend(others.iter().map(|o| o.1.clone()));
    page.row("Pin another", searchable(&names, 0, move |i| {
        if let Some((id, _)) = i.checked_sub(1).and_then(|at| others.get(at)) {
            config::update(|s| s.set_pinned(id, true));
            refresh_page("dock");
        }
    }));
}

fn reordered_tray_order(current: &[String], visible: &[String], key: &str, offset: isize) -> Vec<String> {
    let mut visible = visible.to_vec();
    let Some(index) = visible.iter().position(|item| item == key) else { return current.to_vec() };
    let Some(target) = index.checked_add_signed(offset).filter(|target| *target < visible.len()) else { return current.to_vec() };
    visible.swap(index, target);
    let known: std::collections::HashSet<String> = visible.iter().cloned().collect();
    let mut next = visible.into_iter();
    let mut order = Vec::with_capacity(current.len().max(next.len()));
    for saved in current {
        if known.contains(saved) { order.push(next.next().unwrap()); }
        else { order.push(saved.clone()); }
    }
    order.extend(next);
    order
}

pub fn tray(page: &mut Ui) {
    let settings = Settings::load();
    page.section("System icons");
    page.note("Always hidden icons stay in the arrow menu. Disabled icons are removed from the bar and menu; this does not turn off their device or service.");
    page.note("Quick Settings stays after the clock. The other tray icons can be reordered below.");
    tray_visibility_row(page, &settings, "Quick Settings", "builtin:quick-settings");

    #[derive(serde::Deserialize)]
    struct Entry { key: String, title: String }
    let snapshot = valkyrie_core::dirs::runtime().join("valkyrie-tray-items");
    let entries: Vec<Entry> = std::fs::read_to_string(snapshot)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut rows: Vec<(String, String)> = entries.into_iter()
        .filter(|entry| !entry.key.is_empty() && !entry.title.is_empty() && seen.insert(entry.key.clone()))
        .map(|entry| (entry.title, entry.key))
        .collect();
    for (name, key) in BUILTIN_TRAY.into_iter().filter(|(_, key)| *key != "builtin:quick-settings") {
        if seen.insert(key.into()) { rows.push((name.into(), key.into())); }
    }
    if rows.iter().all(|(_, key)| !key.starts_with("builtin:")) {
        page.note("Application tray icons will appear here when apps add them.");
    }

    let mut order: Vec<String> = settings.tray_order.iter()
        .filter(|key| rows.iter().any(|(_, known)| known == *key))
        .cloned()
        .collect();
    for (_, key) in &rows {
        if !order.contains(key) { order.push(key.clone()); }
    }
    rows.sort_by_key(|(_, key)| order.iter().position(|saved| saved == key).unwrap_or(usize::MAX));
    let known_order: Vec<String> = rows.iter().map(|(_, key)| key.clone()).collect();

    page.section("Tray icon order and visibility");
    page.note("Use Move up and Move down to arrange application and system icons together. Inactive or hidden icons stay in the arrow menu.");
    for (index, (name, key)) in rows.into_iter().enumerate() {
        let current = match settings.tray_visibility.get(&key).map(String::as_str) {
            Some("always") => "always",
            Some("hidden") => "hidden",
            Some("disabled") => "disabled",
            _ => "relevant",
        };
        let visibility_key = key.clone();
        let visibility = pick(&TRAY_VISIBILITY, current, move |mode| {
            config::update(|s| {
                if mode == "relevant" { s.tray_visibility.remove(&visibility_key); }
                else { s.tray_visibility.insert(visibility_key.clone(), mode.into()); }
            });
            refresh_page("tray");
        });
        let up_key = key.clone();
        let up_order = known_order.clone();
        let down_key = key;
        let down_order = known_order.clone();
        page.row_with(&name, vec![
            button("Move up", move || {
                config::update(|s| s.tray_order = reordered_tray_order(&s.tray_order, &up_order, &up_key, -1));
                refresh_page("tray");
            }).enabled(index > 0),
            button("Move down", move || {
                config::update(|s| s.tray_order = reordered_tray_order(&s.tray_order, &down_order, &down_key, 1));
                refresh_page("tray");
            }).enabled(index + 1 < known_order.len()),
            visibility,
        ]);
    }
}

fn tray_visibility_row(page: &mut Ui, settings: &Settings, name: &str, key: &str) {
    let current = match settings.tray_visibility.get(key).map(String::as_str) {
        Some("always") => "always",
        Some("hidden") => "hidden",
        Some("disabled") => "disabled",
        _ => "relevant",
    };
    let key = key.to_string();
    page.row(name, pick(&TRAY_VISIBILITY, current, move |mode| {
        config::update(|s| {
            if mode == "relevant" {
                s.tray_visibility.remove(&key);
            } else {
                s.tray_visibility.insert(key.clone(), mode.into());
            }
        });
        refresh_page("tray");
    }));
}

/// What to choose, and the kinds of file or link it should then open.
const KINDS: [(&str, &[&str]); 8] = [
    ("Web browser", &["x-scheme-handler/https", "x-scheme-handler/http", "text/html"]),
    ("Email", &["x-scheme-handler/mailto"]),
    ("File manager", &["inode/directory"]),
    ("Text editor", &["text/plain", "text/markdown"]),
    ("Pictures", &["image/png", "image/jpeg", "image/gif", "image/webp"]),
    ("Videos", &["video/mp4", "video/x-matroska", "video/webm"]),
    ("Music", &["audio/mpeg", "audio/flac", "audio/ogg"]),
    ("PDF documents", &["application/pdf"]),
];

pub fn default_apps(page: &mut Ui) {
    page.section("Open these with");
    for (title, types) in KINDS {
        let found = mime_apps::apps_for(types[0]);
        if found.is_empty() {
            page.row(title, value(&valkyrie_core::i18n::tr("No installed app can")));
            continue;
        }
        let current = mime_apps::default_for(types[0]);
        let mut names = vec![valkyrie_core::i18n::tr("Use system default")];
        names.extend(found.iter().map(|a| a.name.clone()));
        let selected = current.and_then(|c| found.iter().position(|a| a.id == c)).map_or(0, |at| at + 1);
        page.row(title, searchable(&names, selected, move |i| {
            if i == 0 {
                if let Err(e) = mime_apps::unset_defaults(types) {
                    notify("Could not change the default", &e.to_string());
                }
                refresh_page("default-apps");
                return;
            }
            let Some(app) = i.checked_sub(1).and_then(|at| found.get(at)) else { return };
            if let Err(e) = mime_apps::set_default(types, &app.id) {
                notify("Could not change the default", &e.to_string());
            }
            refresh_page("default-apps");
        }));
    }
    page.note("Choose Use system default to remove your override.");
    page.note("Install more apps from the Store to have more to choose from.");

    page.section("Other file types");
    let mut mime_types: Vec<String> = desktop::all().into_iter().flat_map(|app| app.mime).collect();
    mime_types.sort();
    mime_types.dedup();
    let selected_mime = CUSTOM_MIME.with(|mime| mime.borrow().clone());
    if !selected_mime.is_empty() && !mime_types.contains(&selected_mime) {
        mime_types.push(selected_mime.clone());
        mime_types.sort();
    }
    if !mime_types.is_empty() {
        // Until one is chosen the list starts with a prompt, so the first real type can be picked
        // (choosing the item already shown does not count as a change).
        let chosen = mime_types.iter().position(|mime| mime == &selected_mime);
        let offset = usize::from(chosen.is_none());
        let mut shown = Vec::with_capacity(mime_types.len() + offset);
        if chosen.is_none() {
            shown.push(valkyrie_core::i18n::tr("Choose a type…"));
        }
        shown.extend(mime_types.iter().cloned());
        let choices = mime_types.clone();
        page.row("Choose a file type", searchable(&shown, chosen.unwrap_or(0), move |index| {
            if let Some(mime) = index.checked_sub(offset).and_then(|index| choices.get(index)) {
                CUSTOM_MIME.with(|selected| *selected.borrow_mut() = mime.clone());
                refresh_page("default-apps");
            }
        }));
    }
    page.row(
        "Enter a MIME type",
        entry(
            "application/json",
            "Use",
            "^[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*/[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*$",
            |typed| {
                let mime = typed.trim().to_ascii_lowercase();
                if !mime_apps::valid_mime(&mime) {
                    notify("Invalid MIME type", "Enter a type such as application/json or image/svg+xml.");
                    return;
                }
                CUSTOM_MIME.with(|selected| *selected.borrow_mut() = mime);
                refresh_page("default-apps");
            },
        ),
    );

    if !selected_mime.is_empty() {
        let apps = desktop::all();
        let mut names = vec![valkyrie_core::i18n::tr("Use system default")];
        names.extend(apps.iter().map(|app| app.name.clone()));
        let current = mime_apps::default_for(&selected_mime);
        let selected = current.and_then(|id| apps.iter().position(|app| app.id == id)).map_or(0, |index| index + 1);
        let mime = selected_mime.clone();
        page.row("Selected MIME type", value(&selected_mime));
        page.row("Open this file type with", searchable(&names, selected, move |index| {
            if index == 0 {
                if let Err(error) = mime_apps::unset_defaults(&[&mime]) {
                    notify("Could not change the default", &error.to_string());
                }
                refresh_page("default-apps");
                return;
            }
            let Some(app) = index.checked_sub(1).and_then(|at| apps.get(at)) else { return };
            if let Err(error) = mime_apps::set_default(&[&mime], &app.id) {
                notify("Could not change the default", &error.to_string());
            }
            refresh_page("default-apps");
        }));
        page.note("This sets the file type's default app. The app may not support every file type.");
    } else {
        page.note("Choose a file type above to set its default app.");
    }
}

pub fn startup(page: &mut Ui) {
    page.section("Started when you log in");
    let entries = autostart::list();
    if entries.is_empty() {
        page.note("Nothing yet. Add an app below.");
    }
    for entry in entries {
        let file = entry.file.clone();
        let switch = toggle(entry.enabled, move |on| {
            if let Err(e) = autostart::set_enabled(&file, on) {
                notify("Could not change it", &e.to_string());
            }
        });
        let file: PathBuf = entry.file.clone();
        let remove = button("Remove", move || {
            if let Err(e) = std::fs::remove_file(&file) {
                notify("Could not remove it", &e.to_string());
            }
            refresh_page("startup");
        });
        page.row_with(&entry.name, vec![switch, remove]);
    }

    page.section("Add");
    let installed = desktop::all();
    let mut names = vec![valkyrie_core::i18n::tr("Choose an app…")];
    names.extend(installed.iter().map(|a| a.name.clone()));
    page.row("Start another app", searchable(&names, 0, move |i| {
        let Some(app) = i.checked_sub(1).and_then(|at| installed.get(at)) else { return };
        if let Err(e) = autostart::add(&app.file) {
            notify("Could not add it", &e.to_string());
        }
        refresh_page("startup");
    }));
}
