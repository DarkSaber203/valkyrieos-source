//! The user's choices, kept in ~/.config/valkyrie/settings.conf as `key=value` lines.

use std::{collections::BTreeMap, fs, io, path::{Path, PathBuf}};
use serde::{Deserialize, Serialize};

use crate::sound::Group;

/// Display preferences remembered for one local folder in Yggdrasil.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesFolderView {
    pub mode: String,
    pub sort: String,
    pub reverse: bool,
    pub folders_first: bool,
    pub show_hidden: bool,
    pub icon_size: u32,
    pub thumbnails: bool,
    pub show_size: bool,
    pub show_modified: bool,
    pub show_permissions: bool,
    pub date_style: String,
    pub permissions_style: String,
}

impl Default for FilesFolderView {
    fn default() -> Self {
        Self { mode: "grid".into(), sort: "name".into(), reverse: false, folders_first: true,
            show_hidden: false, icon_size: 96, thumbnails: true, show_size: true, show_modified: true,
            show_permissions: false, date_style: "long".into(), permissions_style: "symbolic".into() }
    }
}

impl FilesFolderView {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            mode: settings.files_view_mode.clone(),
            sort: settings.files_sort.clone(),
            reverse: settings.files_sort_reverse,
            folders_first: settings.files_folders_first,
            show_hidden: settings.files_show_hidden,
            icon_size: settings.files_icon_size,
            thumbnails: settings.files_thumbnails,
            show_size: settings.files_show_size,
            show_modified: settings.files_show_modified,
            show_permissions: settings.files_show_permissions,
            date_style: settings.files_date_style.clone(),
            permissions_style: settings.files_permissions_style.clone(),
        }
    }
}

/// Apps in the dock even when closed.
pub const DEFAULT_PINNED: [&str; 5] =
    ["org.valkyrieos.Files", "firefox", "org.valkyrieos.Terminal", "org.valkyrieos.Store", "org.valkyrieos.Settings"];

pub const DEFAULT_WALLPAPER: &str = "/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg";
pub const QUICK_TILES: [&str; 5] = ["wifi", "bluetooth", "night", "quiet", "power"];

fn quick_tiles(value: &str) -> Vec<String> {
    let mut tiles = Vec::new();
    for tile in value.split(',').filter(|tile| QUICK_TILES.contains(&tile)) {
        if !tiles.iter().any(|saved| saved == tile) {
            tiles.push(tile.to_string());
        }
    }
    tiles
}

fn valid_mime_filter(value: &str) -> bool {
    let Some((major, minor)) = value.split_once('/') else { return false };
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'));
    token(major) && (minor == "*" || token(minor))
}

fn clock_minute(value: &str) -> Option<u16> {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' || !bytes.iter().enumerate().all(|(index, byte)| index == 2 || byte.is_ascii_digit()) {
        return None;
    }
    let hour = u16::from(bytes[0] - b'0') * 10 + u16::from(bytes[1] - b'0');
    let minute = u16::from(bytes[3] - b'0') * 10 + u16::from(bytes[4] - b'0');
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn valid_clock(value: &str) -> bool {
    clock_minute(value).is_some()
}

fn notification_app_ids(value: &str) -> Vec<String> {
    value
        .split(',')
        .filter(|id| valid_notification_app_id(id))
        .map(String::from)
        .collect()
}

fn valid_notification_app_id(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    /// Size of text in percent.
    pub text_size: u32,
    /// Static picture path or an encoded slideshow, video or Workshop source.
    pub wallpaper: PathBuf,
    pub wallpaper_options: crate::wallpaper::Options,
    /// How the wallpaper fits the screen: "fill" (scaled & cropped), "fit", "center", "tile", "stretch".
    pub wallpaper_mode: String,
    pub dynamic_wallpaper: bool,
    /// System sounds: the main switch, how loud, and the groups switched off.
    pub sounds: bool,
    pub sound_volume: u32,
    pub sound_off: Vec<Group>,
    /// Allow volume sliders to boost above 100% (up to 150%).
    pub audio_overamplification: bool,
    /// Notifications: silence them, keep past ones, and where and how long pop-ups show.
    pub do_not_disturb: bool,
    /// Wall-clock deadline in Unix seconds, so a timer survives suspend and login.
    pub do_not_disturb_until: i64,
    /// Automatically silence ordinary notifications while Odin's focused window is fullscreen.
    pub do_not_disturb_fullscreen: bool,
    /// A daily local-time interval when ordinary notifications are silenced.
    pub do_not_disturb_schedule: bool,
    pub do_not_disturb_start: String,
    pub do_not_disturb_end: String,
    pub keep_notifications: bool,
    /// Zero keeps the count limit alone.
    pub notification_history_days: u32,
    pub notification_history_off_apps: Vec<String>,
    pub popup_seconds: u32,
    pub popup_corner: String,
    /// Apps whose ordinary notifications stay in history without a pop-up.
    pub notification_popup_off_apps: Vec<String>,
    /// Apps whose notifications stay in history without a sound.
    pub notification_sound_off_apps: Vec<String>,
    /// Apps blocked from producing pop-ups or sounds; their notifications remain in history.
    pub notification_blocked_apps: Vec<String>,
    /// Per-app urgency overrides: 0 low, 1 normal, 2 critical; missing means application default.
    pub notification_priority: BTreeMap<String, u8>,
    /// The dock: what is pinned, how big, and what it shows.
    pub pinned: Vec<String>,
    /// The app menu's Favorites, apart from the taskbar. Until they are first changed they are the
    /// pinned apps, which is what Favorites showed before it had its own list.
    pub menu_favorites: Vec<String>,
    pub dock_icons: u32,
    pub dock_auto_hide: bool,
    pub dock_media: bool,
    pub dock_date: bool,
    pub dock_battery_percent: bool,
    pub dock_clipboard: bool,
    /// Taskbar tray-entry visibility by stable StatusNotifierItem key or `builtin:<name>`.
    pub tray_visibility: std::collections::BTreeMap<String, String>,
    /// The order of application and built-in tray icons, by stable entry key.
    pub tray_order: Vec<String>,
    /// Enabled Quick Settings tiles, in their displayed order.
    pub quick_tiles: Vec<String>,
    pub clock_24h: bool,
    pub clock_seconds: bool,
    /// Calendar's first weekday: 0 follows the system locale, 1 Sunday, 2 Monday.
    pub calendar_week_start: u8,
    /// Optional IANA time zone displayed alongside the notification calendar.
    pub calendar_second_timezone: String,
    /// Screen recordings include what the computer is playing.
    pub record_sound: bool,
    /// Orca reads the screen aloud. Odin starts it at log-in when this is on.
    pub screen_reader: bool,
    /// How solid app windows are, in percent. 100 is opaque.
    pub window_opacity: u32,
    /// How solid the taskbar is, in percent: 0 is see-through, 100 solid.
    pub taskbar_opacity: u32,
    /// Folders pinned to the Files sidebar.
    pub favorites: Vec<PathBuf>,
    /// Each desktop's own wallpaper (see `wallpaper::Source`); empty means the one for all.
    pub desktop_wallpapers: [String; crate::wallpaper::DESKTOPS],
    /// Folders whose pictures join the wallpaper gallery.
    pub wallpaper_folders: Vec<PathBuf>,
    /// fcitx5 engines switched on in Settings ("pinyin", "mozc", "hangul").
    pub input_methods: Vec<String>,
    /// The Store also searches the AUR. Off unless the person turns it on and accepts the warning.
    pub store_aur: bool,
    /// Yggdrasil's file view preferences.
    pub files_show_hidden: bool,
    pub files_sort: String,
    pub files_sort_reverse: bool,
    pub files_folders_first: bool,
    pub files_icon_size: u32,
    pub files_thumbnails: bool,
    pub files_sidebar_visible: bool,
    pub files_sidebar_width: u32,
    pub files_details_visible: bool,
    pub files_details_width: u32,
    pub files_new_tab_home: bool,
    pub files_single_click: bool,
    pub files_view_mode: String,
    pub files_restore_tabs: bool,
    pub files_search_recursive: bool,
    pub files_search_contents: bool,
    pub files_search_case_sensitive: bool,
    pub files_show_places: bool,
    pub files_show_favorites: bool,
    pub files_show_network: bool,
    pub files_show_drives: bool,
    pub files_start_last_location: bool,
    pub files_search_kind: String,
    pub files_search_date: String,
    pub files_search_size: String,
    pub files_show_tooltips: bool,
    pub files_confirm_trash: bool,
    pub files_confirm_delete: bool,
    pub files_confirm_empty_trash: bool,
    pub files_service_terminal: bool,
    pub files_service_shortcut: bool,
    pub files_service_wallpaper: bool,
    pub files_service_archives: bool,
    pub files_remember_view: bool,
    pub files_folder_views: BTreeMap<PathBuf, FilesFolderView>,
    pub files_show_size: bool,
    pub files_show_modified: bool,
    pub files_show_permissions: bool,
    pub files_date_style: String,
    pub files_permissions_style: String,
    pub files_new_tab_position: String,
    pub files_split_close: String,
    pub files_trash_retention_days: u32,
    pub files_preview_images: bool,
    pub files_preview_videos: bool,
    pub files_preview_folders: bool,
    pub files_preview_max_local_mb: u32,
    pub files_preview_remote: bool,
    pub files_preview_max_remote_mb: u32,
    pub files_preview_vaults: bool,
    pub files_preview_max_vault_mb: u32,
    pub files_preview_mimes: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            accent: "ice".into(),
            text_size: 100,
            wallpaper: DEFAULT_WALLPAPER.into(),
            wallpaper_options: Default::default(),
            wallpaper_mode: "fill".into(),
            dynamic_wallpaper: false,
            sounds: true,
            sound_volume: 80,
            sound_off: Vec::new(),
            audio_overamplification: false,
            do_not_disturb: false,
            do_not_disturb_until: 0,
            do_not_disturb_fullscreen: false,
            do_not_disturb_schedule: false,
            do_not_disturb_start: "22:00".into(),
            do_not_disturb_end: "07:00".into(),
            keep_notifications: true,
            notification_history_days: 0,
            notification_history_off_apps: Vec::new(),
            popup_seconds: 5,
            popup_corner: "bottom-right".into(),
            notification_popup_off_apps: Vec::new(),
            notification_sound_off_apps: Vec::new(),
            notification_blocked_apps: Vec::new(),
            notification_priority: BTreeMap::new(),
            pinned: DEFAULT_PINNED.map(String::from).to_vec(),
            menu_favorites: DEFAULT_PINNED.map(String::from).to_vec(),
            dock_icons: 32,
            dock_auto_hide: false,
            dock_media: true,
            dock_date: true,
            dock_battery_percent: false,
            dock_clipboard: true,
            tray_visibility: std::collections::BTreeMap::new(),
            tray_order: Vec::new(),
            quick_tiles: QUICK_TILES.map(String::from).to_vec(),
            clock_24h: false,
            clock_seconds: false,
            calendar_week_start: 0,
            calendar_second_timezone: String::new(),
            record_sound: true,
            screen_reader: false,
            window_opacity: 88,
            taskbar_opacity: 86,
            favorites: Vec::new(),
            desktop_wallpapers: Default::default(),
            wallpaper_folders: Vec::new(),
            input_methods: Vec::new(),
            store_aur: false,
            files_show_hidden: false,
            files_sort: "name".into(),
            files_sort_reverse: false,
            files_folders_first: true,
            files_icon_size: 96,
            files_thumbnails: true,
            files_sidebar_visible: true,
            files_sidebar_width: 220,
            files_details_visible: true,
            files_details_width: 240,
            files_new_tab_home: false,
            files_single_click: false,
            files_view_mode: "grid".into(),
            files_restore_tabs: false,
            files_search_recursive: false,
            files_search_contents: false,
            files_search_case_sensitive: false,
            files_show_places: true,
            files_show_favorites: true,
            files_show_network: true,
            files_show_drives: true,
            files_start_last_location: false,
            files_search_kind: "all".into(),
            files_search_date: "any".into(),
            files_search_size: "any".into(),
            files_show_tooltips: true,
            files_confirm_trash: false,
            files_confirm_delete: true,
            files_confirm_empty_trash: true,
            files_service_terminal: true,
            files_service_shortcut: true,
            files_service_wallpaper: true,
            files_service_archives: true,
            files_remember_view: false,
            files_folder_views: BTreeMap::new(),
            files_show_size: true,
            files_show_modified: true,
            files_show_permissions: false,
            files_date_style: "long".into(),
            files_permissions_style: "symbolic".into(),
            files_new_tab_position: "end".into(),
            files_split_close: "right".into(),
            files_trash_retention_days: 0,
            files_preview_images: true,
            files_preview_videos: true,
            files_preview_folders: true,
            files_preview_max_local_mb: 12,
            files_preview_remote: false,
            files_preview_max_remote_mb: 8,
            files_preview_vaults: false,
            files_preview_max_vault_mb: 12,
            files_preview_mimes: vec!["image/*".into(), "video/*".into()],
        }
    }
}

pub fn directory() -> PathBuf {
    crate::dirs::config().join("valkyrie")
}

impl Settings {
    pub fn files_view_for(&self, folder: &Path) -> FilesFolderView {
        self.files_folder_views.get(folder).cloned().unwrap_or_else(|| FilesFolderView::from_settings(self))
    }

    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        let mut own_favorites = false;
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "theme" => settings.theme = value.into(),
                "accent" => settings.accent = value.into(),
                "text_size" => settings.text_size = value.parse().map_or(100, |v: u32| v.clamp(80, 160)),
                "wallpaper" => settings.wallpaper = value.into(),
                "wallpaper_options" => {
                    let options = &mut settings.wallpaper_options;
                    *options = serde_json::from_str(value).unwrap_or_default();
                    options.engine_folders.retain(|p| p.is_absolute());
                    options.favorites.retain(|p| p.is_absolute());
                    if ![15, 24, 30, 60].contains(&options.fps) {
                        options.fps = 30;
                    }
                }
                "wallpaper_mode" => {
                    if matches!(value, "fill" | "fit" | "center" | "tile" | "stretch") {
                        settings.wallpaper_mode = value.into();
                    }
                }
                "dynamic_wallpaper" => settings.dynamic_wallpaper = value == "true",
                "sounds" => settings.sounds = value != "false",
                "sound_volume" => settings.sound_volume = value.parse().map_or(80, |v: u32| v.min(100)),
                "audio_overamplification" => settings.audio_overamplification = value == "true",
                "do_not_disturb" => settings.do_not_disturb = value == "true",
                "do_not_disturb_until" => settings.do_not_disturb_until = value.parse().unwrap_or_default(),
                "do_not_disturb_fullscreen" => settings.do_not_disturb_fullscreen = value == "true",
                "do_not_disturb_schedule" => settings.do_not_disturb_schedule = value == "true",
                "do_not_disturb_start" => {
                    settings.do_not_disturb_start = valid_clock(value).then(|| value.to_string()).unwrap_or_else(|| "22:00".into())
                }
                "do_not_disturb_end" => {
                    settings.do_not_disturb_end = valid_clock(value).then(|| value.to_string()).unwrap_or_else(|| "07:00".into())
                }
                "keep_notifications" => settings.keep_notifications = value != "false",
                "notification_history_days" => {
                    settings.notification_history_days = value.parse().ok()
                        .filter(|n| matches!(n, 1 | 3 | 7 | 14 | 30)).unwrap_or_default();
                }
                "notification_history_off_apps" => settings.notification_history_off_apps = notification_app_ids(value),
                "popup_seconds" => settings.popup_seconds = value.parse().map_or(5, |v: u32| v.clamp(2, 60)),
                "popup_corner" => settings.popup_corner = value.into(),
                "notification_popup_off_apps" => settings.notification_popup_off_apps = notification_app_ids(value),
                "notification_sound_off_apps" => settings.notification_sound_off_apps = notification_app_ids(value),
                "notification_blocked_apps" => settings.notification_blocked_apps = notification_app_ids(value),
                "notification_priority" => {
                    settings.notification_priority = serde_json::from_str(value).unwrap_or_default();
                    settings.notification_priority.retain(|app, urgency| valid_notification_app_id(app) && *urgency <= 2);
                }
                // Read the older all-in-one setting written by earlier releases.
                "quiet_notification_apps" => {
                    let old = notification_app_ids(value);
                    settings.notification_popup_off_apps = old.clone();
                    settings.notification_sound_off_apps = old;
                }
                "pinned" => {
                    settings.pinned = value.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
                }
                "menu_favorites" => {
                    own_favorites = true;
                    settings.menu_favorites = value.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
                }
                "dock_icons" => settings.dock_icons = value.parse().map_or(32, |v: u32| v.clamp(24, 56)),
                "dock_auto_hide" => settings.dock_auto_hide = value == "true",
                "dock_media" => settings.dock_media = value != "false",
                "dock_date" => settings.dock_date = value != "false",
                "dock_battery_percent" => settings.dock_battery_percent = value == "true",
                "dock_clipboard" => settings.dock_clipboard = value != "false",
                "tray_visibility" => {
                    settings.tray_visibility = serde_json::from_str(value).unwrap_or_default();
                    settings.tray_visibility.retain(|_, mode| matches!(mode.as_str(), "always" | "relevant" | "hidden" | "disabled"));
                }
                "tray_order" => {
                    settings.tray_order = serde_json::from_str::<Vec<String>>(value).unwrap_or_default()
                        .into_iter()
                        .filter(|key| !key.is_empty() && key.len() <= 256 && !key.chars().any(char::is_control))
                        .fold(Vec::new(), |mut order, key| {
                            if !order.contains(&key) { order.push(key); }
                            order
                        });
                }
                "quick_tiles" => settings.quick_tiles = quick_tiles(value),
                "clock_24h" => settings.clock_24h = value == "true",
                "clock_seconds" => settings.clock_seconds = value == "true",
                "calendar_week_start" => {
                    settings.calendar_week_start = value.parse::<u8>().ok().filter(|day| *day <= 2).unwrap_or(0)
                }
                "calendar_second_timezone" => settings.calendar_second_timezone = value.to_string(),
                "record_sound" => settings.record_sound = value != "false",
                "screen_reader" => settings.screen_reader = value == "true",
                "favorite" if !value.is_empty() => settings.favorites.push(value.into()),
                "wallpaper_folder" if !value.is_empty() => settings.wallpaper_folders.push(value.into()),
                key if key.starts_with("wallpaper_desktop_") => {
                    let number: usize = key["wallpaper_desktop_".len()..].parse().unwrap_or(0);
                    if let Some(slot) = number.checked_sub(1).and_then(|i| settings.desktop_wallpapers.get_mut(i)) {
                        *slot = value.into();
                    }
                }
                "window_opacity" => settings.window_opacity = value.parse().map_or(88, |v: u32| v.clamp(40, 100)),
                "taskbar_opacity" => settings.taskbar_opacity = value.parse().map_or(86, |v: u32| v.min(100)),
                "store_aur" => settings.store_aur = value == "true",
                "files_show_hidden" => settings.files_show_hidden = value == "true",
                "files_sort" if matches!(value, "name" | "type" | "size" | "modified") => settings.files_sort = value.into(),
                "files_sort_reverse" => settings.files_sort_reverse = value == "true",
                "files_folders_first" => settings.files_folders_first = value != "false",
                "files_icon_size" => settings.files_icon_size = value.parse().map_or(96, |v: u32| v.clamp(64, 160)),
                "files_thumbnails" => settings.files_thumbnails = value != "false",
                "files_sidebar_visible" => settings.files_sidebar_visible = value != "false",
                "files_sidebar_width" => settings.files_sidebar_width = value.parse().map_or(220, |v: u32| v.clamp(160, 420)),
                "files_details_visible" => settings.files_details_visible = value != "false",
                "files_details_width" => settings.files_details_width = value.parse().map_or(240, |v: u32| v.clamp(180, 480)),
                "files_new_tab_home" => settings.files_new_tab_home = value == "true",
                "files_single_click" => settings.files_single_click = value == "true",
                "files_view_mode" if matches!(value, "grid" | "list" | "compact") => settings.files_view_mode = value.into(),
                "files_restore_tabs" => settings.files_restore_tabs = value == "true",
                "files_search_recursive" => settings.files_search_recursive = value == "true",
                "files_search_contents" => settings.files_search_contents = value == "true",
                "files_search_case_sensitive" => settings.files_search_case_sensitive = value == "true",
                "files_show_places" => settings.files_show_places = value != "false",
                "files_show_favorites" => settings.files_show_favorites = value != "false",
                "files_show_network" => settings.files_show_network = value != "false",
                "files_show_drives" => settings.files_show_drives = value != "false",
                "files_start_last_location" => settings.files_start_last_location = value == "true",
                "files_search_kind" if matches!(value, "all" | "folders" | "images" | "videos" | "audio" | "documents" | "code") => settings.files_search_kind = value.into(),
                "files_search_date" if matches!(value, "any" | "day" | "week" | "month" | "year") => settings.files_search_date = value.into(),
                "files_search_size" if matches!(value, "any" | "empty" | "small" | "medium" | "large" | "huge") => settings.files_search_size = value.into(),
                "files_show_tooltips" => settings.files_show_tooltips = value != "false",
                "files_confirm_trash" => settings.files_confirm_trash = value == "true",
                "files_confirm_delete" => settings.files_confirm_delete = value != "false",
                "files_confirm_empty_trash" => settings.files_confirm_empty_trash = value != "false",
                "files_service_terminal" => settings.files_service_terminal = value != "false",
                "files_service_shortcut" => settings.files_service_shortcut = value != "false",
                "files_service_wallpaper" => settings.files_service_wallpaper = value != "false",
                "files_service_archives" => settings.files_service_archives = value != "false",
                "files_remember_view" => settings.files_remember_view = value == "true",
                "files_folder_views" => {
                    if let Ok(views) = serde_json::from_str(value) { settings.files_folder_views = views; }
                }
                "files_show_size" => settings.files_show_size = value != "false",
                "files_show_modified" => settings.files_show_modified = value != "false",
                "files_show_permissions" => settings.files_show_permissions = value == "true",
                "files_date_style" if matches!(value, "long" | "short" | "relative") => settings.files_date_style = value.into(),
                "files_permissions_style" if matches!(value, "symbolic" | "octal" | "combined") => settings.files_permissions_style = value.into(),
                "files_new_tab_position" if matches!(value, "after_current" | "end") => settings.files_new_tab_position = value.into(),
                "files_split_close" if matches!(value, "active" | "left" | "right") => settings.files_split_close = value.into(),
                "files_trash_retention_days" => settings.files_trash_retention_days = value.parse().map_or(0, |v: u32| if [0, 7, 30, 90].contains(&v) { v } else { 0 }),
                "files_preview_images" => settings.files_preview_images = value != "false",
                "files_preview_videos" => settings.files_preview_videos = value != "false",
                "files_preview_folders" => settings.files_preview_folders = value != "false",
                "files_preview_max_local_mb" => settings.files_preview_max_local_mb = value.parse().map_or(12, |v: u32| v.clamp(1, 1024)),
                "files_preview_remote" => settings.files_preview_remote = value == "true",
                "files_preview_max_remote_mb" => settings.files_preview_max_remote_mb = value.parse().map_or(8, |v: u32| v.clamp(1, 1024)),
                "files_preview_vaults" => settings.files_preview_vaults = value == "true",
                "files_preview_max_vault_mb" => settings.files_preview_max_vault_mb = value.parse().map_or(12, |v: u32| v.clamp(1, 1024)),
                "files_preview_mimes" => {
                    settings.files_preview_mimes = value.split(',').map(str::trim).filter(|s| valid_mime_filter(s))
                        .map(str::to_string).collect();
                }
                "input_methods" => {
                    settings.input_methods = value.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
                }
                key => {
                    if let Some(group) = Group::ALL.into_iter().find(|g| g.key() == key) {
                        settings.set_group(group, value != "false");
                    }
                }
            }
        }
        if !own_favorites {
            settings.menu_favorites = settings.pinned.clone();
        }
        settings
    }

    pub fn is_menu_favorite(&self, id: &str) -> bool {
        self.menu_favorites.iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    pub fn set_menu_favorite(&mut self, id: &str, favorite: bool) {
        if !favorite {
            self.menu_favorites.retain(|p| !p.eq_ignore_ascii_case(id));
        } else if !self.is_menu_favorite(id) && !id.contains([',', '\n']) {
            self.menu_favorites.push(id.to_string());
        }
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        if !pinned {
            self.pinned.retain(|p| !p.eq_ignore_ascii_case(id));
        } else if !self.is_pinned(id) && !id.contains([',', '\n']) {
            self.pinned.push(id.to_string());
        }
    }

    pub fn group_on(&self, group: Group) -> bool {
        !self.sound_off.contains(&group)
    }

    /// Effective Do Not Disturb, combining manual, fullscreen and scheduled rules.
    pub fn do_not_disturb_active(&self, fullscreen_focused: bool) -> bool {
        let local_minute = crate::run::local_time().map(|time| (time.tm_hour * 60 + time.tm_min) as u16);
        self.do_not_disturb_active_at(fullscreen_focused, local_minute)
    }

    /// Evaluate DND with a caller-supplied local minute (0 through 1439), useful for tests.
    pub fn do_not_disturb_active_at(&self, fullscreen_focused: bool, local_minute: Option<u16>) -> bool {
        self.do_not_disturb
            || self.quiet_minutes() > 0
            || (self.do_not_disturb_fullscreen && fullscreen_focused)
            || self.do_not_disturb_schedule_active_at(local_minute)
    }

    pub fn quiet_minutes(&self) -> i32 {
        let left = self.do_not_disturb_until.saturating_sub(crate::notices::now());
        ((left.clamp(0, 4 * 3600) + 59) / 60) as i32
    }

    /// A timer replaces indefinite manual quiet. Cancelling only clears the deadline.
    pub fn quiet_for(&mut self, minutes: i32) {
        match minutes {
            0 => self.do_not_disturb_until = 0,
            15 | 30 | 60 | 120 | 240 => {
                self.do_not_disturb = false;
                self.do_not_disturb_until = crate::notices::now() + i64::from(minutes) * 60;
            }
            _ => {}
        }
    }

    pub fn do_not_disturb_schedule_active_at(&self, local_minute: Option<u16>) -> bool {
        if !self.do_not_disturb_schedule {
            return false;
        }
        let Some(minute) = local_minute.filter(|minute| *minute < 24 * 60) else { return false };
        let (Some(start), Some(end)) = (clock_minute(&self.do_not_disturb_start), clock_minute(&self.do_not_disturb_end)) else {
            return false;
        };
        if start == end {
            false
        } else if start < end {
            (start..end).contains(&minute)
        } else {
            minute >= start || minute < end
        }
    }

    /// Toggle effective DND. Turning it off during an automatic DND period disables its active
    /// automatic trigger, so the switch does not immediately turn itself back on.
    pub fn toggle_do_not_disturb(&mut self, fullscreen_focused: bool) {
        let local_minute = crate::run::local_time().map(|time| (time.tm_hour * 60 + time.tm_min) as u16);
        self.toggle_do_not_disturb_at(fullscreen_focused, local_minute);
    }

    pub fn toggle_do_not_disturb_at(&mut self, fullscreen_focused: bool, local_minute: Option<u16>) {
        if self.do_not_disturb_active_at(fullscreen_focused, local_minute) {
            self.quiet_for(0);
            self.do_not_disturb = false;
            if fullscreen_focused {
                self.do_not_disturb_fullscreen = false;
            }
            if self.do_not_disturb_schedule_active_at(local_minute) {
                self.do_not_disturb_schedule = false;
            }
        } else {
            self.do_not_disturb = true;
        }
    }

    pub fn set_group(&mut self, group: Group, on: bool) {
        self.sound_off.retain(|g| *g != group);
        if !on {
            self.sound_off.push(group);
        }
    }

    pub fn serialize(&self) -> String {
        let mut text = format!(
            "theme={}\naccent={}\nwallpaper={}\nwallpaper_mode={}\ndynamic_wallpaper={}\nsounds={}\nsound_volume={}\naudio_overamplification={}\n",
            self.theme,
            self.accent,
            self.wallpaper.display(),
            self.wallpaper_mode,
            self.dynamic_wallpaper,
            self.sounds,
            self.sound_volume,
            self.audio_overamplification
        );
        text.push_str(&format!("text_size={}\n", self.text_size));
        text.push_str(&format!(
            "do_not_disturb_until={}\nnotification_history_days={}\nnotification_history_off_apps={}\n",
            self.do_not_disturb_until, self.notification_history_days, self.notification_history_off_apps.join(",")
        ));
        text.push_str(&format!(
            "do_not_disturb={}\ndo_not_disturb_fullscreen={}\ndo_not_disturb_schedule={}\ndo_not_disturb_start={}\ndo_not_disturb_end={}\nkeep_notifications={}\npopup_seconds={}\npopup_corner={}\nnotification_popup_off_apps={}\nnotification_sound_off_apps={}\nnotification_blocked_apps={}\nnotification_priority={}\n",
            self.do_not_disturb, self.do_not_disturb_fullscreen, self.do_not_disturb_schedule, self.do_not_disturb_start, self.do_not_disturb_end, self.keep_notifications, self.popup_seconds, self.popup_corner, self.notification_popup_off_apps.join(","), self.notification_sound_off_apps.join(","), self.notification_blocked_apps.join(","), serde_json::to_string(&self.notification_priority).unwrap_or_else(|_| "{}".into())
        ));
        text.push_str(&format!(
            "pinned={}\nmenu_favorites={}\ndock_icons={}\ndock_auto_hide={}\ndock_media={}\ndock_date={}\ndock_battery_percent={}\ndock_clipboard={}\nclock_24h={}\nclock_seconds={}\ncalendar_week_start={}\ncalendar_second_timezone={}\nrecord_sound={}\nscreen_reader={}\ninput_methods={}\nwindow_opacity={}\ntaskbar_opacity={}\nstore_aur={}\nfiles_show_hidden={}\nfiles_sort={}\nfiles_sort_reverse={}\nfiles_folders_first={}\nfiles_icon_size={}\nfiles_thumbnails={}\nfiles_sidebar_visible={}\nfiles_sidebar_width={}\nfiles_details_visible={}\nfiles_details_width={}\nfiles_new_tab_home={}\nfiles_single_click={}\nfiles_view_mode={}\nfiles_restore_tabs={}\nfiles_search_recursive={}\nfiles_search_contents={}\nfiles_show_places={}\nfiles_show_favorites={}\nfiles_show_network={}\nfiles_show_drives={}\nfiles_start_last_location={}\nfiles_search_kind={}\nfiles_search_date={}\nfiles_show_tooltips={}\nfiles_confirm_trash={}\nfiles_confirm_delete={}\nfiles_confirm_empty_trash={}\nfiles_service_terminal={}\nfiles_service_shortcut={}\nfiles_service_wallpaper={}\nfiles_service_archives={}\nfiles_remember_view={}\nfiles_folder_views={}\nfiles_show_size={}\nfiles_show_modified={}\nfiles_show_permissions={}\nfiles_date_style={}\nfiles_permissions_style={}\nfiles_new_tab_position={}\nfiles_split_close={}\nfiles_trash_retention_days={}\nfiles_preview_images={}\nfiles_preview_videos={}\nfiles_preview_folders={}\nfiles_preview_max_local_mb={}\nfiles_preview_remote={}\nfiles_preview_max_remote_mb={}\nfiles_preview_vaults={}\nfiles_preview_max_vault_mb={}\nfiles_preview_mimes={}\n",
            self.pinned.join(","),
            self.menu_favorites.join(","),
            self.dock_icons,
            self.dock_auto_hide,
            self.dock_media,
            self.dock_date,
            self.dock_battery_percent,
            self.dock_clipboard,
            self.clock_24h,
            self.clock_seconds,
            self.calendar_week_start,
            self.calendar_second_timezone,
            self.record_sound,
            self.screen_reader,
            self.input_methods.join(","),
            self.window_opacity,
            self.taskbar_opacity,
            self.store_aur,
            self.files_show_hidden,
            self.files_sort,
            self.files_sort_reverse,
            self.files_folders_first,
            self.files_icon_size,
            self.files_thumbnails,
            self.files_sidebar_visible,
            self.files_sidebar_width,
            self.files_details_visible,
            self.files_details_width,
            self.files_new_tab_home,
            self.files_single_click,
            self.files_view_mode,
            self.files_restore_tabs,
            self.files_search_recursive,
            self.files_search_contents,
            self.files_show_places,
            self.files_show_favorites,
            self.files_show_network,
            self.files_show_drives,
            self.files_start_last_location,
            self.files_search_kind,
            self.files_search_date,
            self.files_show_tooltips,
            self.files_confirm_trash,
            self.files_confirm_delete,
            self.files_confirm_empty_trash,
            self.files_service_terminal,
            self.files_service_shortcut,
            self.files_service_wallpaper,
            self.files_service_archives,
            self.files_remember_view,
            serde_json::to_string(&self.files_folder_views).unwrap_or_else(|_| "{}".into()),
            self.files_show_size, self.files_show_modified, self.files_show_permissions,
            self.files_date_style, self.files_permissions_style, self.files_new_tab_position,
            self.files_split_close, self.files_trash_retention_days, self.files_preview_images,
            self.files_preview_videos, self.files_preview_folders, self.files_preview_max_local_mb,
            self.files_preview_remote, self.files_preview_max_remote_mb, self.files_preview_vaults,
            self.files_preview_max_vault_mb, self.files_preview_mimes.join(",")
        ));
        text.push_str(&format!("tray_visibility={}\n", serde_json::to_string(&self.tray_visibility).unwrap_or_else(|_| "{}".into())));
        text.push_str(&format!("tray_order={}\n", serde_json::to_string(&self.tray_order).unwrap_or_else(|_| "[]".into())));
        text.push_str(&format!("quick_tiles={}\n", self.quick_tiles.join(",")));
        text.push_str(&format!(
            "files_search_case_sensitive={}\nfiles_search_size={}\n",
            self.files_search_case_sensitive, self.files_search_size
        ));
        for favorite in &self.favorites {
            text.push_str(&format!("favorite={}\n", favorite.display()));
        }
        text.push_str(&format!("wallpaper_options={}\n", serde_json::to_string(&self.wallpaper_options).unwrap_or_default()));
        for folder in &self.wallpaper_folders {
            text.push_str(&format!("wallpaper_folder={}\n", folder.display()));
        }
        for (i, source) in self.desktop_wallpapers.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
            text.push_str(&format!("wallpaper_desktop_{}={source}\n", i + 1));
        }
        for group in Group::ALL {
            text.push_str(&format!("{}={}\n", group.key(), self.group_on(group)));
        }
        text
    }

    pub fn load() -> Settings {
        Settings::parse(&fs::read_to_string(directory().join("settings.conf")).unwrap_or_default())
    }

    pub fn save(&self) -> io::Result<()> {
        let directory = directory();
        fs::create_dir_all(&directory)?;
        let temporary = directory.join("settings.conf.tmp");
        fs::write(&temporary, self.serialize())?;
        fs::rename(temporary, directory.join("settings.conf"))
    }
}

/// Load, change and save in one step.
pub fn update(change: impl FnOnce(&mut Settings)) {
    let mut settings = Settings::load();
    change(&mut settings);
    if let Err(e) = settings.save() {
        eprintln!("could not save settings: {e}");
    }
    // Programs that are not ours get the same colours.
    crate::theme::export(&settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let settings = Settings {
            theme: "light".into(),
            accent: "amber".into(),
            text_size: 130,
            wallpaper: "/tmp/a b=c.jpg".into(),
            wallpaper_options: Default::default(),
            wallpaper_mode: "fit".into(),
            dynamic_wallpaper: true,
            sounds: false,
            sound_volume: 35,
            sound_off: vec![Group::Volume, Group::Devices],
            audio_overamplification: true,
            do_not_disturb: true,
            do_not_disturb_until: 0,
            do_not_disturb_fullscreen: true,
            do_not_disturb_schedule: true,
            do_not_disturb_start: "21:45".into(),
            do_not_disturb_end: "06:30".into(),
            keep_notifications: false,
            notification_history_days: 7,
            notification_history_off_apps: vec!["org.example.Private".into()],
            popup_seconds: 12,
            popup_corner: "bottom-left".into(),
            notification_popup_off_apps: vec!["org.example.Mail".into()],
            notification_sound_off_apps: vec!["org.example.Calendar".into()],
            notification_blocked_apps: vec!["org.example.Chat".into()],
            notification_priority: BTreeMap::from([("org.example.Mail".into(), 2)]),
            pinned: vec!["gimp".into()],
            menu_favorites: vec!["firefox".into(), "gimp".into()],
            dock_icons: 48,
            dock_auto_hide: true,
            dock_media: false,
            dock_date: false,
            dock_battery_percent: true,
            dock_clipboard: false,
            tray_visibility: std::collections::BTreeMap::from([
                ("builtin:network".into(), "hidden".into()),
                ("org.example.Tray/StatusNotifierItem".into(), "disabled".into()),
            ]),
            tray_order: vec!["org.example.Tray/StatusNotifierItem".into(), "builtin:network".into()],
            quick_tiles: vec!["power".into(), "wifi".into()],
            clock_24h: true,
            clock_seconds: true,
            calendar_week_start: 2,
            calendar_second_timezone: "America/New_York".into(),
            record_sound: false,
            screen_reader: true,
            input_methods: vec!["pinyin".into(), "hangul".into()],
            window_opacity: 63,
            taskbar_opacity: 40,
            store_aur: true,
            files_show_hidden: true,
            files_sort: "modified".into(),
            files_sort_reverse: true,
            files_folders_first: false,
            files_icon_size: 128,
            files_thumbnails: false,
            files_sidebar_visible: false,
            files_sidebar_width: 280,
            files_details_visible: true,
            files_details_width: 320,
            files_new_tab_home: true,
            files_single_click: true,
            files_view_mode: "list".into(),
            files_restore_tabs: true,
            files_search_recursive: true,
            files_search_contents: true,
            files_search_case_sensitive: true,
            files_show_places: false,
            files_show_favorites: true,
            files_show_network: false,
            files_show_drives: true,
            files_start_last_location: true,
            files_search_kind: "videos".into(),
            files_search_date: "week".into(),
            files_search_size: "medium".into(),
            files_show_tooltips: false,
            files_confirm_trash: true,
            files_confirm_delete: false,
            files_confirm_empty_trash: false,
            files_service_terminal: false,
            files_service_shortcut: false,
            files_service_wallpaper: false,
            files_service_archives: false,
            files_remember_view: true,
            files_folder_views: BTreeMap::from([("/home/a b".into(), FilesFolderView {
                mode: "list".into(), sort: "modified".into(), reverse: true, folders_first: false,
                show_hidden: true, icon_size: 128, thumbnails: false,
                ..FilesFolderView::default()
            })]),
            files_show_size: false,
            files_show_modified: false,
            files_show_permissions: true,
            files_date_style: "relative".into(),
            files_permissions_style: "combined".into(),
            files_new_tab_position: "after_current".into(),
            files_split_close: "active".into(),
            files_trash_retention_days: 30,
            files_preview_images: false,
            files_preview_videos: false,
            files_preview_folders: false,
            files_preview_max_local_mb: 1024,
            files_preview_remote: true,
            files_preview_max_remote_mb: 512,
            files_preview_vaults: true,
            files_preview_max_vault_mb: 1024,
            files_preview_mimes: vec!["image/jpeg".into()],
            favorites: vec!["/home/a b/Projects".into(), "/srv/data".into()],
            desktop_wallpapers: ["".into(), "picture:/home/a b/sea.png".into(), "".into(), "time-of-day".into()],
            wallpaper_folders: vec!["/home/a b/Pictures/Trips".into()],
        };
        assert_eq!(Settings::parse(&settings.serialize()), settings);
        assert!(settings.do_not_disturb_active(false));
        let mut automatic = Settings::default();
        automatic.do_not_disturb_fullscreen = true;
        assert!(!automatic.do_not_disturb_active(false));
        assert!(automatic.do_not_disturb_active(true));
        automatic.toggle_do_not_disturb(true);
        assert!(!automatic.do_not_disturb_active(true));
        assert!(!automatic.do_not_disturb_fullscreen);
        let mut schedule = Settings::default();
        schedule.do_not_disturb_schedule = true;
        assert!(schedule.do_not_disturb_active_at(false, Some(22 * 60)));
        assert!(schedule.do_not_disturb_active_at(false, Some(6 * 60 + 59)));
        assert!(!schedule.do_not_disturb_active_at(false, Some(7 * 60)));
        assert!(!schedule.do_not_disturb_active_at(false, Some(12 * 60)));
        assert!(!schedule.do_not_disturb_active_at(false, None));
        schedule.do_not_disturb_start = "22:00x".into();
        assert!(!schedule.do_not_disturb_schedule_active_at(Some(23 * 60)));
        schedule.do_not_disturb_start = "22:00".into();
        schedule.toggle_do_not_disturb_at(false, Some(22 * 60));
        assert!(!schedule.do_not_disturb_schedule);
        assert_eq!(Settings::parse("junk\ntheme = aurora").theme, "aurora");
        assert_eq!(Settings::parse(""), Settings::default());
        let invalid_times = Settings::parse("do_not_disturb_start=25:00\ndo_not_disturb_end=07:60\n");
        assert_eq!(invalid_times.do_not_disturb_start, "22:00");
        assert_eq!(invalid_times.do_not_disturb_end, "07:00");
        assert_eq!(Settings::parse("calendar_week_start=9\n").calendar_week_start, 0);
        // Unknown and repeated tiles are dropped; hiding every tile is allowed.
        assert_eq!(Settings::parse("quick_tiles=power,junk,wifi,power\n").quick_tiles, ["power", "wifi"]);
        assert!(Settings::parse("quick_tiles=\n").quick_tiles.is_empty());
        assert_eq!(Settings::parse("tray_visibility={\"builtin:network\":\"hidden\",\"org.example.Tray/StatusNotifierItem\":\"disabled\"}\n").tray_visibility,
            std::collections::BTreeMap::from([
                ("builtin:network".into(), "hidden".into()),
                ("org.example.Tray/StatusNotifierItem".into(), "disabled".into()),
            ]));
        assert_eq!(Settings::parse("tray_order=[\"builtin:network\",\"org.example.Tray/StatusNotifierItem\",\"builtin:network\",\"bad\\nkey\"]\n").tray_order,
            ["builtin:network", "org.example.Tray/StatusNotifierItem"]);
        assert_eq!(Settings::parse("quiet_notification_apps=org.example.Mail,bad/id,org.example.Calendar\n").notification_popup_off_apps,
            vec!["org.example.Mail", "org.example.Calendar"]);
        assert_eq!(Settings::parse("quiet_notification_apps=org.example.Mail\n").notification_sound_off_apps,
            vec!["org.example.Mail"]);
        assert_eq!(Settings::parse("notification_priority={\"org.example.Mail\":2,\"bad/id\":1,\"org.example.Calendar\":9}\n").notification_priority,
            BTreeMap::from([("org.example.Mail".into(), 2)]));
        assert_eq!(Settings::parse("notification_blocked_apps=org.example.Chat,bad/id\n").notification_blocked_apps,
            vec!["org.example.Chat"]);
        assert!(Settings::parse("pinned=").pinned.is_empty());
        let mut settings = Settings::default();
        // Favorites start as the pinned apps, then go their own way.
        let old = Settings::parse("pinned=kitty,gimp\n");
        assert_eq!(old.menu_favorites, ["kitty", "gimp"]);
        let mut own = Settings::parse(&old.serialize());
        own.set_menu_favorite("gimp", false);
        own.set_menu_favorite("Krita", true);
        let own = Settings::parse(&own.serialize());
        assert_eq!((own.pinned.len(), own.menu_favorites.clone()), (2, vec!["kitty".to_string(), "Krita".to_string()]));
        assert!(Settings::parse("pinned=a\nmenu_favorites=\n").menu_favorites.is_empty());
        settings.set_pinned("Kitty", false);
        settings.set_pinned("gimp", true);
        settings.set_pinned("GIMP", true);
        assert!(!settings.is_pinned("kitty") && settings.pinned.iter().filter(|p| *p == "gimp").count() == 1);
    }
}
