//! `SettingsModel`: Valkyrie Settings (`Frigg`). Pages are grouped in a Plasma 6.8.4-inspired
//! sidebar with section headers, inline Bluetooth toggle, and drill-down sub-pages (`>`).

mod about_page;
mod account_pages;
mod appearance;
mod desktop_pages;
mod display_page;
mod input_pages;
mod shortcuts_page;
mod system_pages;
mod wallpaper_page;
pub mod ui;

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::{json, Value};
use valkyrie_core::{i18n::tr, run};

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
        /// The pages for the sidebar, as JSON: [{id, name, icon, words, group, parent, hasChildren}].
        #[qproperty(QString, pages)]
        /// The page on show.
        #[qproperty(QString, page)]
        /// What the page shows, as JSON (see `ui::Item`).
        #[qproperty(QString, items)]
        /// What stays above the scrolling page, as JSON: null or {text, buttons}.
        #[qproperty(QString, pinned)]
        /// A question over the window, as JSON: null or {title, text, accept, danger, field, password, error}.
        #[qproperty(QString, dialog)]
        /// Goes up by one when a different page opens, so that it starts at its top.
        #[qproperty(i32, fresh)]
        /// Inline Bluetooth sidebar toggle state: -1 unavailable, 0 off, 1 on.
        #[qproperty(i32, bluetooth_on)]
        /// Incremented when another invocation asks this window to open a page and take focus.
        #[qproperty(i32, activation)]
        type SettingsModel = super::SettingsRust;

        #[qinvokable]
        fn open(self: Pin<&mut SettingsModel>, id: &QString);
        /// A control was used: `value` is JSON (true, 3, "text", {...}).
        #[qinvokable]
        fn act(self: Pin<&mut SettingsModel>, action: i32, value: &QString);
        /// The dialog's answer: `ok`, and what was typed into its field.
        #[qinvokable]
        fn answer(self: Pin<&mut SettingsModel>, ok: bool, text: &QString);
        /// Toggle Bluetooth directly from the sidebar switch.
        #[qinvokable]
        fn toggle_bluetooth(self: Pin<&mut SettingsModel>);
        /// Defer page delegate rebuilds while a slider is actively being dragged.
        #[qinvokable]
        fn begin_drag(self: Pin<&mut SettingsModel>);
        #[qinvokable]
        fn end_drag(self: Pin<&mut SettingsModel>);
        /// Called four times a second while the window is open.
        #[qinvokable]
        fn tick(self: Pin<&mut SettingsModel>);
    }

    impl cxx_qt::Threading for SettingsModel {}
    impl cxx_qt::Initialize for SettingsModel {}
}

#[derive(Default)]
pub struct SettingsRust {
    pages: QString,
    page: QString,
    items: QString,
    pinned: QString,
    dialog: QString,
    fresh: i32,
    bluetooth_on: i32,
    activation: i32,
    active_drags: u32,
}

/// One page in the sidebar.
#[derive(Clone, Copy)]
pub struct Page {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// Section header in the grouped sidebar (empty for top-pinned Quick Settings or sub-pages).
    pub group: &'static str,
    /// Non-empty when this page lives under a drill-down category (`>`).
    pub parent: &'static str,
    /// Other words that should find this page when searching.
    pub words: &'static str,
    pub build: fn(&mut ui::Ui),
}

pub const PAGES: [Page; 28] = [
    // Pinned top overview
    Page { id: "quick", name: "Quick Settings", icon: "emblem-system-symbolic", group: "", parent: "", words: "quick overview home theme accent wallpaper opacity", build: appearance::quick_overview },

    // Input & Output
    Page { id: "mouse", name: "Mouse & Touchpad", icon: "input-mouse-symbolic", group: "Input & Output", parent: "", words: "pointer cursor speed scroll tap left handed", build: input_pages::mouse },
    Page { id: "keyboard", name: "Keyboard", icon: "input-keyboard-symbolic", group: "Input & Output", parent: "", words: "layout language shortcuts repeat caps lock compose accent symbols chinese japanese korean pinyin mozc hangul fcitx input method ime", build: input_pages::keyboard },
    Page { id: "shortcuts", name: "Shortcuts", icon: "preferences-desktop-keyboard-shortcuts-symbolic", group: "Input & Output", parent: "keyboard", words: "keybinds keys hotkeys super keyboard change", build: shortcuts_page::build },
    Page { id: "sound", name: "Sound", icon: "audio-volume-high-symbolic", group: "Input & Output", parent: "", words: "volume microphone speakers output input mute system sounds", build: system_pages::sound },
    Page { id: "display", name: "Display & Monitor", icon: "video-display-symbolic", group: "Input & Output", parent: "", words: "monitor screen resolution refresh scale rotate night light brightness blank mirror arrangement vrr ddc", build: display_page::build },
    Page { id: "nightlight", name: "Night Light", icon: "weather-clear-night-symbolic", group: "Input & Output", parent: "display", words: "warmth blue light schedule evening colour temperature", build: display_page::night_light_page },
    Page { id: "accessibility", name: "Accessibility", icon: "preferences-desktop-accessibility-symbolic", group: "Input & Output", parent: "", words: "text size font motion animations pointer vision high contrast screen reader orca blind speech", build: input_pages::accessibility },

    // Connected Devices
    Page { id: "bluetooth", name: "Bluetooth", icon: "bluetooth-active-symbolic", group: "Connected Devices", parent: "", words: "pair headphones speaker wireless", build: system_pages::bluetooth },
    Page { id: "printers", name: "Printers", icon: "printer-symbolic", group: "Connected Devices", parent: "", words: "print queue cups ipp usb", build: system_pages::printers },
    Page { id: "storage", name: "Disks & Storage", icon: "drive-harddisk-symbolic", group: "Connected Devices", parent: "", words: "disk space drives clean", build: system_pages::storage },

    // Networking
    Page { id: "network", name: "Wi-Fi & Internet", icon: "network-wireless-symbolic", group: "Networking", parent: "", words: "wifi wired ethernet vpn offline airplane ip dns portal", build: system_pages::network },
    Page { id: "firewall", name: "Firewall", icon: "security-high-symbolic", group: "Networking", parent: "", words: "ufw firewall ports incoming outgoing filter security deny allow rules", build: system_pages::firewall },

    // Appearance & Style
    Page { id: "wallpaper", name: "Wallpaper", icon: "preferences-desktop-wallpaper-symbolic", group: "Appearance & Style", parent: "", words: "background picture desktop dynamic positioning folder slideshow shuffle rotation pause wallpaper engine steam workshop scene video web animated live fps", build: wallpaper_page::build },
    Page { id: "appearance", name: "Colors & Themes", icon: "preferences-desktop-appearance-symbolic", group: "Appearance & Style", parent: "", words: "theme dark light aurora contrast accent colour opacity", build: appearance::build },
    Page { id: "dock", name: "Taskbar", icon: "view-app-grid-symbolic", group: "Appearance & Style", parent: "", words: "dock taskbar panel pinned clock date icons clipboard size auto hide", build: desktop_pages::dock },
    Page { id: "tray", name: "System Tray", icon: "view-more-symbolic", group: "Appearance & Style", parent: "dock", words: "notification area hidden icons overflow bluetooth battery volume network visibility", build: desktop_pages::tray },

    // Apps & Windows
    Page { id: "default-apps", name: "Default Applications", icon: "emblem-default-symbolic", group: "Apps & Windows", parent: "", words: "browser email editor open with files", build: desktop_pages::default_apps },
    Page { id: "startup", name: "Startup Apps", icon: "system-run-symbolic", group: "Apps & Windows", parent: "", words: "autostart login launch", build: desktop_pages::startup },
    Page { id: "notifications", name: "Notifications", icon: "preferences-system-notifications-symbolic", group: "Apps & Windows", parent: "", words: "do not disturb quiet timer fullscreen schedule start end time popup pop-up history retention corner app block allow priority sound critical", build: desktop_pages::notifications },

    // Security & Privacy
    Page { id: "privacy", name: "Lock & Privacy", icon: "system-lock-screen-symbolic", group: "Security & Privacy", parent: "", words: "password security idle history trash recent secure boot", build: account_pages::privacy },
    Page { id: "users", name: "Users", icon: "system-users-symbolic", group: "Security & Privacy", parent: "", words: "account password fingerprint add person avatar email", build: account_pages::users },

    // Language & Time
    Page { id: "region", name: "Language & Region", icon: "preferences-desktop-locale-symbolic", group: "Language & Time", parent: "", words: "locale formats translate", build: account_pages::region },
    Page { id: "datetime", name: "Date & Time", icon: "preferences-system-time-symbolic", group: "Language & Time", parent: "", words: "clock time zone 24 hour automatic ntp", build: account_pages::date_time },

    // System
    Page { id: "power", name: "Power", icon: "system-shutdown-symbolic", group: "System", parent: "", words: "sleep suspend lid power button performance power saver shut down restart", build: system_pages::power },
    // Left out of the list when there is no battery.
    Page { id: "battery", name: "Battery", icon: "battery-good-symbolic", group: "System", parent: "", words: "battery history charge limit health percentage apps use drain", build: system_pages::battery },
    Page { id: "updates", name: "Updates", icon: "software-update-available-symbolic", group: "System", parent: "", words: "upgrade packages pacman flatpak", build: system_pages::updates },
    Page { id: "about", name: "About", icon: "help-about-symbolic", group: "System", parent: "", words: "version kernel processor memory computer name", build: about_page::build },
];

/// Draw the page on show again.
fn render(mut model: Pin<&mut qobject::SettingsModel>) {
    let id = ui::showing();
    let page = PAGES.iter().find(|p| p.id == id).copied().unwrap_or(PAGES[0]);
    let mut page_ui = ui::Ui::default();
    ui::start_drawing();
    (page.build)(&mut page_ui);
    let items = serde_json::to_string(&page_ui.items).unwrap_or_else(|_| "[]".into());
    model.as_mut().set_items(QString::from(items.as_str()));
    let pinned = ui::pinned_json();
    model.as_mut().set_pinned(QString::from(pinned.as_str()));
}

/// Show what `ui` has queued for the window: a page to draw again, the pinned text, a dialog.
pub fn apply(mut model: Pin<&mut qobject::SettingsModel>) {
    if let Some(id) = ui::take_new_page() {
        if id == "wallpaper" {
            wallpaper_page::reset_browser();
        }
        model.as_mut().rust_mut().get_mut().active_drags = 0;
        model.as_mut().set_page(QString::from(id.as_str()));
        let fresh = *model.fresh();
        model.as_mut().set_fresh(fresh + 1);
        render(model.as_mut());
    } else if model.as_ref().rust().active_drags == 0 && ui::take_redraw() {
        render(model.as_mut());
    }
    if let Some(pinned) = ui::take_pinned_change() {
        model.as_mut().set_pinned(QString::from(pinned.as_str()));
    }
    if let Some(dialog) = ui::take_dialog_change() {
        model.as_mut().set_dialog(QString::from(dialog.as_str()));
    }
}

fn probe_bluetooth(thread: cxx_qt::CxxQtThread<qobject::SettingsModel>) {
    std::thread::spawn(move || {
        let state = match run::bluetooth() {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        };
        let _ = thread.queue(move |model| model.set_bluetooth_on(state));
    });
}

impl qobject::SettingsModel {
    fn open(mut self: Pin<&mut Self>, id: &QString) {
        ui::open_page(&id.to_string());
        apply(self.as_mut());
    }

    fn act(mut self: Pin<&mut Self>, action: i32, value: &QString) {
        let value: Value = serde_json::from_str(&value.to_string()).unwrap_or(Value::Null);
        ui::run_action(action, &value);
        apply(self.as_mut());
    }

    fn answer(mut self: Pin<&mut Self>, ok: bool, text: &QString) {
        ui::answer(ok, &text.to_string());
        apply(self.as_mut());
    }

    fn toggle_bluetooth(mut self: Pin<&mut Self>) {
        let cur = *self.bluetooth_on();
        if cur < 0 {
            return;
        }
        let next = cur == 0;
        self.as_mut().set_bluetooth_on(if next { 1 } else { 0 });
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            run::start("bluetoothctl", &["power", if next { "on" } else { "off" }]);
            std::thread::sleep(std::time::Duration::from_millis(800));
            probe_bluetooth(thread);
        });
    }

    fn begin_drag(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.active_drags = this.active_drags.saturating_add(1);
    }

    fn end_drag(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.active_drags = this.active_drags.saturating_sub(1);
        }
        if self.as_ref().rust().active_drags == 0 {
            apply(self.as_mut());
        }
    }

    fn tick(mut self: Pin<&mut Self>) {
        ui::run_ticks();
        apply(self.as_mut());
    }
}

impl cxx_qt::Initialize for qobject::SettingsModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let battery = valkyrie_core::battery::present();
        let pages: Vec<Value> = PAGES
            .iter()
            .filter(|p| battery || p.id != "battery")
            .map(|p| {
                let has_children = PAGES.iter().any(|c| c.parent == p.id);
                json!({
                    "id": p.id,
                    "name": tr(p.name),
                    "icon": p.icon,
                    "group": tr(p.group),
                    "parent": p.parent,
                    "hasChildren": has_children,
                    "words": p.words,
                })
            })
            .collect();
        self.as_mut().set_pages(QString::from(Value::Array(pages).to_string().as_str()));
        self.as_mut().set_pinned(QString::from("null"));
        self.as_mut().set_dialog(QString::from("null"));
        self.as_mut().set_bluetooth_on(-1);
        ui::set_thread(self.qt_thread());
        probe_bluetooth(self.qt_thread());
        let thread = self.qt_thread();
        valkyrie_core::once::listen("settings", move |page| {
            let page = page.trim().to_owned();
            // As at start: no battery, so its page is Power.
            let page = if page == "battery" && !battery { "power".to_string() } else { page };
            let _ = thread.queue(move |mut model| {
                if PAGES.iter().any(|known| known.id == page) {
                    ui::open_page(&page);
                    apply(model.as_mut());
                    let activation = *model.activation();
                    model.as_mut().set_activation(activation.wrapping_add(1));
                }
            });
        });
        let start = std::env::args()
            .nth(1)
            .map(|a| if a == "battery" && !battery { "power".to_string() } else { a })
            .filter(|a| PAGES.iter().any(|p| p.id == a))
            .unwrap_or_else(|| "quick".into());
        ui::open_page(&start);
        apply(self.as_mut());
    }
}
