//! `LauncherModel`: the apps menu and the power menu that open from the taskbar. Stays resident
//! in memory so opening is instant: desktop files are cached by folder mtime, and switching or
//! toggling happens over the `"launcher"` Unix socket.

use std::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{avatar, config, desktop, launcher, odin, once, run, sound, taskbar};

/// Set by the program before the window starts: start hidden in the background.
pub static DAEMON: AtomicBool = AtomicBool::new(false);
/// Set by the program before the window starts: the power menu instead of the apps.
pub static POWER: AtomicBool = AtomicBool::new(false);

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
        /// Every app, as JSON: id, name, comment, icon, category, letter, words.
        #[qproperty(QString, apps)]
        /// The pinned apps' ids, in order, as JSON.
        #[qproperty(QString, pinned)]
        /// The app menu's Favorites, as JSON ids.
        #[qproperty(QString, favorites)]
        /// The groups that have apps, as JSON [[name, icon], ...].
        #[qproperty(QString, groups)]
        /// [[name, icon, folder], ...]
        #[qproperty(QString, places)]
        #[qproperty(QString, person)]
        #[qproperty(QString, initials)]
        #[qproperty(QString, avatar)]
        /// Where the taskbar's button is, as JSON {left, right, above}; empty if unknown.
        #[qproperty(QString, spot)]
        #[qproperty(bool, power)]
        /// The second graphics card's number, or -1.
        #[qproperty(i32, gpu)]
        /// True while the panel should be shown.
        #[qproperty(bool, open)]
        type LauncherModel = super::LauncherRust;

        #[qinvokable]
        fn launch(self: &LauncherModel, id: &QString);
        #[qinvokable]
        fn launch_on_gpu(self: &LauncherModel, id: &QString);
        #[qinvokable]
        fn pin(self: Pin<&mut LauncherModel>, id: &QString, pinned: bool);
        #[qinvokable]
        fn favorite(self: Pin<&mut LauncherModel>, id: &QString, favorite: bool);
        #[qinvokable]
        fn add_to_desktop(self: &LauncherModel, id: &QString);
        #[qinvokable]
        fn open_folder(self: &LauncherModel, folder: &QString);
        #[qinvokable]
        fn close_panel(self: Pin<&mut LauncherModel>);
        /// "lock", "suspend", "restart", "shutdown", "logout" or "switch-user": the farewell sound plays
        /// first, then the action runs while the daemon stays warm.
        #[qinvokable]
        fn leave(self: Pin<&mut LauncherModel>, how: &QString);
    }

    impl cxx_qt::Threading for LauncherModel {}
    impl cxx_qt::Initialize for LauncherModel {}
}

#[derive(Default)]
pub struct LauncherRust {
    apps: QString,
    pinned: QString,
    favorites: QString,
    groups: QString,
    places: QString,
    person: QString,
    initials: QString,
    avatar: QString,
    spot: QString,
    power: bool,
    gpu: i32,
    open: bool,
    stamps: Vec<Option<SystemTime>>,
}

fn q(text: &str) -> QString {
    QString::from(text)
}

fn pinned_json() -> QString {
    q(&serde_json::to_string(&config::Settings::load().pinned).unwrap_or_default())
}

fn favorites_json() -> QString {
    q(&serde_json::to_string(&config::Settings::load().menu_favorites).unwrap_or_default())
}

fn spot_json(power: bool) -> QString {
    match taskbar::spot(if power { "power" } else { "launcher" }) {
        Some(spot) => q(&json!({ "left": spot.left, "right": spot.right, "above": spot.above }).to_string()),
        None => QString::default(),
    }
}

fn desktop_stamps() -> Vec<Option<SystemTime>> {
    desktop::folders()
        .iter()
        .map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
        .collect()
}

/// The groups that have at least one app, in the order of `launcher::CATEGORIES`.
pub fn groups(entries: &[launcher::Entry]) -> Vec<(&'static str, &'static str)> {
    launcher::CATEGORIES.iter().copied().filter(|(name, _)| entries.iter().any(|e| e.category == *name)).collect()
}

fn current_avatar_url() -> QString {
    q(&avatar::url_for(&avatar::current_user()))
}

impl cxx_qt::Initialize for qobject::LauncherModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let daemon = DAEMON.load(Ordering::Relaxed);
        let power = POWER.load(Ordering::Relaxed);
        self.as_mut().set_power(power);
        self.as_mut().set_gpu(-1);
        self.as_mut().set_spot(spot_json(power));
        self.as_mut().set_pinned(pinned_json());
        self.as_mut().set_favorites(favorites_json());
        let places: Vec<_> = launcher::places().into_iter().map(|(n, i, p)| (n, i, p.to_string_lossy().into_owned())).collect();
        self.as_mut().set_places(q(&serde_json::to_string(&places).unwrap_or_default()));
        let (person, initials) = launcher::person();
        self.as_mut().set_person(q(&person));
        self.as_mut().set_initials(q(&initials));
        self.as_mut().set_avatar(current_avatar_url());
        self.as_mut().refresh_apps();

        if !daemon {
            once::send("quick", "close");
            once::send("notify", "close");
            self.as_mut().set_open(true);
        }

        // switcherooctl can take a moment: ask off the interface thread.
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            if let Some(gpu) = launcher::gpu() {
                let _ = thread.queue(move |model| model.set_gpu(gpu as i32));
            }
        });

        let thread = self.qt_thread();
        once::listen("launcher", move |cmd| {
            let _ = thread.queue(move |model| model.handle_command(cmd.trim()));
        });
    }
}

impl qobject::LauncherModel {
    fn refresh_apps(mut self: Pin<&mut Self>) {
        let stamps = desktop_stamps();
        if stamps == self.as_ref().rust().stamps && !self.apps().is_empty() {
            return;
        }
        let entries = launcher::entries();
        self.as_mut().set_groups(q(&serde_json::to_string(&groups(&entries)).unwrap_or_default()));
        self.as_mut().set_apps(q(&serde_json::to_string(&entries).unwrap_or_default()));
        self.as_mut().rust_mut().stamps = stamps;
    }

    fn handle_command(mut self: Pin<&mut Self>, cmd: &str) {
        if cmd == "close" {
            self.set_open(false);
            return;
        }
        let want_power = cmd == "power";
        if *self.open() && *self.power() == want_power {
            self.set_open(false);
            return;
        }
        once::send("quick", "close");
        once::send("notify", "close");
        self.as_mut().set_power(want_power);
        self.as_mut().set_spot(spot_json(want_power));
        if !want_power {
            self.as_mut().set_pinned(pinned_json());
            self.as_mut().set_favorites(favorites_json());
            self.as_mut().set_avatar(current_avatar_url());
            self.as_mut().refresh_apps();
        }
        self.set_open(true);
    }

    fn launch(&self, id: &QString) {
        if let Some(app) = desktop::find(&id.to_string()) {
            desktop::launch(&app);
        }
    }

    fn launch_on_gpu(&self, id: &QString) {
        if let (Some(app), Ok(gpu)) = (desktop::find(&id.to_string()), u32::try_from(*self.gpu())) {
            launcher::launch_on_gpu(&app, gpu);
        }
    }

    fn pin(mut self: Pin<&mut Self>, id: &QString, pinned: bool) {
        let id = id.to_string();
        config::update(|s| s.set_pinned(&id, pinned));
        self.as_mut().set_pinned(pinned_json());
    }

    fn favorite(mut self: Pin<&mut Self>, id: &QString, favorite: bool) {
        let id = id.to_string();
        config::update(|s| s.set_menu_favorite(&id, favorite));
        self.as_mut().set_favorites(favorites_json());
    }

    fn add_to_desktop(&self, id: &QString) {
        let Some(app) = desktop::find(&id.to_string()) else { return };
        if let Err(e) = desktop::add_to_desktop(&app) {
            run::start("notify-send", &["Could not add to the desktop", &format!("{}: {e}", app.name)]);
        }
    }

    fn open_folder(&self, folder: &QString) {
        run::start("valkyrie-files", &[&folder.to_string()]);
    }

    fn close_panel(self: Pin<&mut Self>) {
        self.set_open(false);
    }

    fn leave(self: Pin<&mut Self>, how: &QString) {
        let (farewell, action): (Option<&str>, fn()) = match how.to_string().as_str() {
            "lock" => (None, odin::lock),
            "suspend" => (Some("suspend-start"), || run::start("systemctl", &["suspend"])),
            "restart" => (Some("system-restart"), || run::start("systemctl", &["reboot"])),
            "shutdown" => (Some("system-shutdown"), || run::start("systemctl", &["poweroff"])),
            "logout" => (Some("desktop-logout"), odin::log_out),
            // SDDM returns to its greeter when Odin logs out. This lets the person select a
            // different account, though the current session is ended rather than retained.
            "switch-user" => (Some("desktop-logout"), odin::log_out),
            _ => return,
        };
        self.set_open(false);
        std::thread::spawn(move || {
            if let Some(farewell) = farewell {
                sound::play_and_wait(farewell, Duration::from_secs(4));
            }
            action();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_groups_with_apps() {
        let app = |categories: &str| {
            launcher::Entry::new(&desktop::App {
                name: "x".into(),
                categories: categories.split(';').map(String::from).collect(),
                ..desktop::App::default()
            })
        };
        let entries = [app("Game"), app("Network")];
        assert_eq!(groups(&entries).iter().map(|g| g.0).collect::<Vec<_>>(), ["Games", "Internet"]);
    }
}
