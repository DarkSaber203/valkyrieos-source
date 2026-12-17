//! `TaskbarModel`: what the taskbar shows (apps and their windows, the system icons, the
//! recording clock, unread notifications) and what its buttons do.

use std::{
    path::Path,
    pin::Pin,
    time::{Duration, Instant, SystemTime},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{
    config::{self, Settings},
    desktop::{self, App},
    dirs, odin, once, run, store, taskbar,
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// The apps on the taskbar, as JSON: id, name, icon, running window id, focused, pinned.
        #[qproperty(QString, apps)]
        /// The system icons, as JSON: volume [percent, muted], wifi, bluetooth, battery [percent, charging].
        #[qproperty(QString, status)]
        /// "● 1:15" while the screen is recorded, else empty.
        #[qproperty(QString, recording)]
        #[qproperty(i32, unread)]
        /// Waiting package updates (0 when up to date).
        #[qproperty(i32, update_count)]
        #[qproperty(bool, checking_updates)]
        type TaskbarModel = super::TaskbarRust;

        /// Look again at the windows, the pinned apps, notifications and recording.
        #[qinvokable]
        fn refresh(self: Pin<&mut TaskbarModel>);
        /// Read the system icons again soon (after a menu changed one).
        #[qinvokable]
        fn read_status(self: Pin<&mut TaskbarModel>);
        /// Bring up (or minimise) the app's windows.
        #[qinvokable]
        fn activate(self: &TaskbarModel, app_id: &QString);
        #[qinvokable]
        fn launch(self: &TaskbarModel, id: &QString);
        #[qinvokable]
        fn close(self: &TaskbarModel, app_id: &QString);
        #[qinvokable]
        fn pin(self: Pin<&mut TaskbarModel>, id: &QString, pinned: bool);
        #[qinvokable]
        fn add_to_desktop(self: &TaskbarModel, id: &QString);
        /// Where the buttons are, as JSON [[name, left, right, above], ...], for the panels
        /// that open from them.
        #[qinvokable]
        fn publish(self: Pin<&mut TaskbarModel>, spots: &QString);
        #[qinvokable]
        fn notifications(self: &TaskbarModel, method: &QString);
        /// Open or toggle a taskbar panel ("apps", "power", "quick", "notify") over its socket,
        /// starting the program only if its daemon is not running yet.
        #[qinvokable]
        fn open_panel(self: &TaskbarModel, which: &QString);
        #[qinvokable]
        fn lock(self: &TaskbarModel);
        #[qinvokable]
        fn copy(self: &TaskbarModel, text: &QString);
        #[qinvokable]
        fn stop_recording(self: &TaskbarModel);
        #[qinvokable]
        fn toggle_mute(self: Pin<&mut TaskbarModel>);
        /// Turn "wifi" or "bluetooth" on or off.
        #[qinvokable]
        fn toggle_radio(self: Pin<&mut TaskbarModel>, kind: &QString, on: bool);
        /// Check for waiting package updates in the background.
        #[qinvokable]
        fn check_updates(self: Pin<&mut TaskbarModel>);
        /// Open the Store directly on its updates page.
        #[qinvokable]
        fn open_updates(self: &TaskbarModel);
        /// The app's windows for its hover preview, as JSON [{id, title, thumb, minimized}],
        /// asking Odin for fresh pictures each time (call it again to see them change).
        #[qinvokable]
        fn previews(self: Pin<&mut TaskbarModel>, app_id: &QString) -> QString;
        /// The preview closed: its pictures go.
        #[qinvokable]
        fn clear_previews(self: Pin<&mut TaskbarModel>);
        #[qinvokable]
        fn focus_window(self: &TaskbarModel, id: i32);
        #[qinvokable]
        fn close_window(self: &TaskbarModel, id: i32);
    }

    impl cxx_qt::Threading for TaskbarModel {}
    impl cxx_qt::Initialize for TaskbarModel {}
}

/// The installed apps, read again when an applications folder changes.
#[derive(Default)]
struct Catalogue {
    apps: Vec<App>,
    stamps: Vec<Option<SystemTime>>,
    checked: Option<Instant>,
}

impl Catalogue {
    fn current(&mut self) -> &[App] {
        if self.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.checked = Some(Instant::now());
            let stamps: Vec<_> = desktop::folders()
                .iter()
                .map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
                .collect();
            if stamps != self.stamps || self.apps.is_empty() {
                self.apps = desktop::everything();
                self.stamps = stamps;
            }
        }
        &self.apps
    }
}

#[derive(Default)]
pub struct TaskbarRust {
    apps: QString,
    status: QString,
    recording: QString,
    unread: i32,
    update_count: i32,
    checking_updates: bool,
    catalogue: Catalogue,
    published: String,
    reading: std::sync::Arc<std::sync::atomic::AtomicBool>,
    checking_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Hover previews made so far: window id -> (when Odin wrote the picture, the PNG made of it).
    previews: std::collections::HashMap<u32, (SystemTime, std::path::PathBuf)>,
    preview_serial: u64,
}

/// Where the taskbar keeps the PNGs of its hover previews.
fn previews_folder() -> std::path::PathBuf {
    dirs::runtime().join("valkyrie-previews")
}

/// A new PNG of Odin's picture of window `id`, if Odin has written one; a new name each time so
/// that QML loads it again rather than showing what it cached.
fn preview_png(id: u32, serial: u64) -> Option<(SystemTime, std::path::PathBuf)> {
    let source = dirs::runtime().join("odin-previews").join(format!("{id}.thumb"));
    let stamp = std::fs::metadata(&source).and_then(|m| m.modified()).ok()?;
    let (w, h, mut pixels) = crate::switcher::parse_thumb(&std::fs::read(&source).ok()?)?;
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let png = crate::png::encode(w as u32, h as u32, &pixels)?;
    let folder = previews_folder();
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(format!("{id}-{serial}.png"));
    std::fs::write(&path, png).ok()?;
    Some((stamp, path))
}

/// The apps on the taskbar: pinned ones, then anything else that has a window.
pub fn dock_ids(open: &[odin::OpenWindow], pinned: &[String]) -> Vec<String> {
    let mut ids = pinned.to_vec();
    for window in open {
        if !window.app_id.is_empty() && !ids.iter().any(|id| id.eq_ignore_ascii_case(&window.app_id)) {
            ids.push(window.app_id.clone());
        }
    }
    ids
}

fn apps_json(apps: &[App], open: &[odin::OpenWindow], settings: &Settings) -> String {
    let pinned: Vec<String> =
        settings.pinned.iter().filter(|id| desktop::find_in(apps, id).is_some()).cloned().collect();
    let list: Vec<_> = dock_ids(open, &pinned)
        .iter()
        .map(|id| {
            let app = desktop::find_in(apps, id);
            let windows: Vec<_> = open.iter().filter(|w| w.app_id.eq_ignore_ascii_case(id)).collect();
            // The desktop's own dialogs have no launcher to borrow a name and icon from.
            let own = id == "org.valkyrieos.Desktop";
            let (name, icon) = match app {
                Some(app) => (app.name.clone(), app.icon.clone()),
                None if own => ("Desktop".into(), "user-desktop".into()),
                None => (id.clone(), "application-x-executable".into()),
            };
            json!({
                "id": id,
                "name": name,
                "icon": icon,
                "installed": app.is_some(),
                "actions": app.map(|a| a.actions.as_slice()).unwrap_or_default(),
                // The id the window reported, which can differ in capitals from ours.
                "running": windows.first().map(|w| w.app_id.clone()).unwrap_or_default(),
                "focused": windows.iter().any(|w| w.focused),
                "pinned": settings.is_pinned(id),
            })
        })
        .collect();
    serde_json::Value::Array(list).to_string()
}

fn status_json(status: &run::Status) -> String {
    json!({
        "volume": status.volume.map(|(level, muted)| json!([level, muted])),
        "bluetooth": status.bluetooth,
        "wifi": status.wifi,
        "network": {
            "kind": status.network.kind, "name": status.network.name, "signal": status.network.signal,
            "connecting": status.network.connecting, "internet": status.network.internet,
        },
        "battery": status.battery.map(|(level, charging)| json!([level, charging, status.plugged])),
    })
    .to_string()
}

/// What `valkyrie-record` writes while it records: the recorder's process number and when it began.
pub fn parse_recording(text: &str) -> Option<(u32, i64)> {
    let mut words = text.split_whitespace();
    Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
}

/// 75 seconds as "1:15".
pub fn stopwatch(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn recording_label() -> String {
    let recording = std::fs::read_to_string(dirs::runtime().join("valkyrie-recording"))
        .ok()
        .and_then(|t| parse_recording(&t))
        .filter(|(pid, _)| Path::new(&format!("/proc/{pid}")).exists());
    match recording {
        Some((_, start)) => {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            format!("● {}", stopwatch(now - start))
        }
        None => String::new(),
    }
}

fn unread() -> i32 {
    std::fs::read_to_string(dirs::runtime().join("valkyrie-notifications"))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// Ask the notification service for something ("Toggle", "Clear", "CloseCentre").
pub fn ask_notifications(method: String) {
    std::thread::spawn(move || {
        let result = zbus::blocking::Connection::session().and_then(|bus| {
            bus.call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.valkyrieos.Notifications"),
                method.as_str(),
                &(),
            )
        });
        if let Err(e) = result {
            eprintln!("could not reach the notification service: {e}");
        }
    });
}

fn have_program(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

fn pacman_db_stamp() -> Option<SystemTime> {
    std::fs::metadata("/var/lib/pacman/local").and_then(|m| m.modified()).ok()
}

fn run_update_check(
    thread: cxx_qt::CxxQtThread<qobject::TaskbarModel>,
    busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    if busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let _ = thread.queue(|model| model.set_checking_updates(true));
    std::thread::spawn(move || {
        let aur = Settings::load().store_aur && have_program("yay");
        let count = store::pending_updates(aur).map_or(0, |list| list.len() as i32);
        let _ = thread.queue(move |mut model| {
            model.as_mut().set_update_count(count);
            model.as_mut().set_checking_updates(false);
        });
        busy.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

impl cxx_qt::Initialize for qobject::TaskbarModel {
    fn initialize(mut self: Pin<&mut Self>) {
        // The system icons: read every five seconds, off the interface thread.
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let mut last = None;
            loop {
                let status = run::status();
                if last.as_ref() != Some(&status) {
                    let text = QString::from(status_json(&status).as_str());
                    if thread.queue(move |model| model.set_status(text)).is_err() {
                        return;
                    }
                    last = Some(status);
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        // Check for waiting updates shortly after login, every 30 minutes, and after pacman runs.
        let update_thread = self.qt_thread();
        let checking_flag = self.rust().checking_flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let mut last_check: Option<Instant> = None;
            let mut last_stamp = pacman_db_stamp();
            loop {
                let stamp = pacman_db_stamp();
                let db_changed = stamp != last_stamp;
                if db_changed || last_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(1800)) {
                    last_stamp = stamp;
                    last_check = Some(Instant::now());
                    run_update_check(update_thread.clone(), checking_flag.clone());
                }
                std::thread::sleep(Duration::from_secs(10));
            }
        });
        crate::wallpaper::keep_up_to_date();
        crate::portal::keep_watching();
        self.as_mut().refresh();
    }
}

impl qobject::TaskbarModel {
    fn refresh(mut self: Pin<&mut Self>) {
        let settings = Settings::load();
        let open = odin::windows();
        let apps = {
            let this = self.as_mut().rust_mut().get_mut();
            apps_json(this.catalogue.current(), &open, &settings)
        };
        if self.apps().to_string() != apps {
            self.as_mut().set_apps(QString::from(apps.as_str()));
        }
        let recording = recording_label();
        if self.recording().to_string() != recording {
            self.as_mut().set_recording(QString::from(recording.as_str()));
        }
        let count = unread();
        if *self.unread() != count {
            self.as_mut().set_unread(count);
        }
    }

    fn read_status(self: Pin<&mut Self>) {
        let busy = self.rust().reading.clone();
        if busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            // Give the change a moment to happen.
            std::thread::sleep(Duration::from_millis(400));
            let text = QString::from(status_json(&run::status()).as_str());
            let _ = thread.queue(move |model| model.set_status(text));
            busy.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }

    fn activate(&self, app_id: &QString) {
        odin::activate(&app_id.to_string());
    }

    fn previews(mut self: Pin<&mut Self>, app_id: &QString) -> QString {
        let app_id = app_id.to_string();
        let (_, placed) = odin::workspaces();
        let windows: Vec<_> = placed.into_iter().filter(|w| w.app_id.eq_ignore_ascii_case(&app_id)).take(8).collect();
        let ids: Vec<u32> = windows.iter().map(|w| w.id).collect();
        if !ids.is_empty() {
            odin::request_previews(&ids);
        }
        let this = self.as_mut().rust_mut().get_mut();
        // Pictures of windows that are not asked about now go.
        this.previews.retain(|id, (_, path)| {
            let keep = ids.contains(id);
            if !keep {
                let _ = std::fs::remove_file(path);
            }
            keep
        });
        let mut list = Vec::new();
        for window in &windows {
            let fresh = dirs::runtime().join("odin-previews").join(format!("{}.thumb", window.id));
            let stamp = std::fs::metadata(&fresh).and_then(|m| m.modified()).ok();
            let known = this.previews.get(&window.id).map(|(s, _)| *s);
            if stamp.is_some() && stamp != known {
                this.preview_serial += 1;
                if let Some((stamp, path)) = preview_png(window.id, this.preview_serial) {
                    if let Some((_, old)) = this.previews.insert(window.id, (stamp, path)) {
                        let _ = std::fs::remove_file(old);
                    }
                }
            }
            let thumb = this.previews.get(&window.id).map(|(_, p)| valkyrie_core::fileops::file_uri(p)).unwrap_or_default();
            list.push(json!({ "id": window.id, "title": window.title, "thumb": thumb, "minimized": window.workspace == 0 }));
        }
        QString::from(serde_json::Value::Array(list).to_string().as_str())
    }

    fn clear_previews(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.previews.clear();
        let _ = std::fs::remove_dir_all(previews_folder());
    }

    fn focus_window(&self, id: i32) {
        if let Ok(id) = u32::try_from(id) {
            odin::focus_window(id);
        }
    }

    fn close_window(&self, id: i32) {
        if let Ok(id) = u32::try_from(id) {
            odin::close_window(id);
        }
    }

    fn launch(&self, id: &QString) {
        match desktop::find(&id.to_string()) {
            Some(app) => desktop::launch(&app),
            None => eprintln!("no app called {id}"),
        }
    }

    fn close(&self, app_id: &QString) {
        odin::close(&app_id.to_string());
    }

    fn pin(mut self: Pin<&mut Self>, id: &QString, pinned: bool) {
        let id = id.to_string();
        config::update(|s| s.set_pinned(&id, pinned));
        self.as_mut().refresh();
    }

    fn add_to_desktop(&self, id: &QString) {
        let Some(app) = desktop::find(&id.to_string()) else { return };
        if let Err(e) = desktop::add_to_desktop(&app) {
            run::start("notify-send", &["Could not add to the desktop", &format!("{}: {e}", app.name)]);
        }
    }

    fn publish(mut self: Pin<&mut Self>, spots: &QString) {
        let parsed: Vec<(String, i32, i32, i32)> = serde_json::from_str(&spots.to_string()).unwrap_or_default();
        let spots: Vec<(&str, taskbar::Spot)> = parsed
            .iter()
            .map(|(name, left, right, above)| (name.as_str(), taskbar::Spot { left: *left, right: *right, above: *above }))
            .collect();
        let this = self.as_mut().rust_mut().get_mut();
        taskbar::publish(&spots, &mut this.published);
    }

    fn notifications(&self, method: &QString) {
        let method = method.to_string();
        if method == "Toggle" && once::send("notify", "toggle") {
            return;
        }
        if method == "Clear" && once::send("notify", "clear") {
            return;
        }
        ask_notifications(method);
    }

    fn open_panel(&self, which: &QString) {
        match which.to_string().as_str() {
            "apps" => {
                if !once::send("launcher", "apps") {
                    run::start("valkyrie-launcher", &["--apps"]);
                }
            }
            "power" => {
                if !once::send("launcher", "power") {
                    run::start("valkyrie-launcher", &["--power"]);
                }
            }
            "quick" => {
                if !once::send("quick", "quick") {
                    run::start("valkyrie-quick", &[]);
                }
            }
            "audio" => {
                if !once::send("quick", "audio") {
                    run::start("valkyrie-quick", &["--audio"]);
                }
            }
            "networks" => {
                if !once::send("quick", "networks") {
                    run::start("valkyrie-quick", &["--networks"]);
                }
            }
            "bluetooth" => {
                if !once::send("quick", "bluetooth") {
                    run::start("valkyrie-quick", &["--bluetooth"]);
                }
            }
            "battery" => {
                if !once::send("quick", "battery") {
                    run::start("valkyrie-quick", &["--battery"]);
                }
            }
            "clipboard" => {
                if !once::send("clipboard", "toggle") {
                    run::start("valkyrie-clipboard", &[]);
                }
            }
            "notify" => {
                if !once::send("notify", "toggle") {
                    ask_notifications("Toggle".into());
                }
            }
            _ => {}
        }
    }

    fn lock(&self) {
        odin::lock();
    }

    fn copy(&self, text: &QString) {
        run::start("wl-copy", &["--", &text.to_string()]);
    }

    fn stop_recording(&self) {
        run::start("valkyrie-record", &["stop"]);
    }

    fn toggle_mute(self: Pin<&mut Self>) {
        run::start("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]);
        self.read_status();
    }

    fn toggle_radio(self: Pin<&mut Self>, kind: &QString, on: bool) {
        let state = if on { "on" } else { "off" };
        match kind.to_string().as_str() {
            "wifi" => run::start("nmcli", &["radio", "wifi", state]),
            "bluetooth" => run::start("bluetoothctl", &["power", state]),
            other => eprintln!("no such radio: {other}"),
        }
        self.read_status();
    }

    fn check_updates(self: Pin<&mut Self>) {
        run_update_check(self.qt_thread(), self.rust().checking_flag.clone());
    }

    fn open_updates(&self) {
        run::start("valkyrie-store", &["updates"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recording_file_is_read_and_timed() {
        assert_eq!(parse_recording("1234 1700000000 /home/a b/Videos/x.mp4\n"), Some((1234, 1700000000)));
        assert_eq!(parse_recording(""), None);
        assert_eq!(parse_recording("x y"), None);
        assert_eq!(stopwatch(0), "0:00");
        assert_eq!(stopwatch(75), "1:15");
        assert_eq!(stopwatch(3725), "1:02:05");
        assert_eq!(stopwatch(-4), "0:00");
    }

    #[test]
    fn pinned_first_and_no_duplicates() {
        let window = |id: &str| odin::OpenWindow { app_id: id.into(), focused: false, minimized: false, fullscreen: false };
        let open = [window("Kitty"), window("gimp"), window("gimp"), window("")];
        let pinned = vec!["firefox".to_string(), "kitty".to_string()];
        assert_eq!(dock_ids(&open, &pinned), ["firefox", "kitty", "gimp"]);
    }

    #[test]
    fn apps_carry_their_window_state() {
        let apps = vec![App { id: "org.gimp.GIMP".into(), name: "GIMP".into(), icon: "gimp".into(), ..App::default() }];
        let open = [odin::OpenWindow { app_id: "GIMP".into(), focused: true, minimized: false, fullscreen: false }];
        let settings = Settings { pinned: vec!["org.gimp.GIMP".into(), "gone".into()], ..Settings::default() };
        let list: serde_json::Value = serde_json::from_str(&apps_json(&apps, &open, &settings)).unwrap();
        assert_eq!(list[0]["name"], "GIMP");
        assert_eq!(list[0]["pinned"], true);
        // Pinned apps that are no longer installed are left out; the window shows by its own id.
        assert_eq!(list.as_array().unwrap().len(), 2);
        assert_eq!(list[1]["id"], "GIMP");
        assert_eq!(list[1]["running"], "GIMP");
        assert_eq!(list[1]["focused"], true);
    }
}
