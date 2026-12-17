//! ValkyrieOS desktop programs in Qt: Rust objects that the QML pages use. The pages are in
//! `qml/`, built into the programs as the `Valkyrie` QML module.

pub mod archive;
pub mod clipboard;
pub mod desktop;
pub mod emoji;
pub mod files;
pub mod hud;
pub mod launcher;
pub mod monitor;
pub mod mpris;
pub mod notes;
pub mod notify;
pub mod osd;
pub mod overview;
pub mod picker;
pub mod png;
pub mod portal;
pub mod quick;
pub mod quicklook;
pub mod search;
pub mod screencast_picker;
pub mod settings;
pub mod security;
pub mod shell;
pub mod snip;
pub mod store;
pub mod switcher;
pub mod taskbar;
pub mod tray;
pub mod viewer;
pub mod vaults;
pub mod wallpaper;
pub mod welcome;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

/// Start a QML program: `page` is a file of the `Valkyrie` module, such as "Taskbar.qml".
pub fn run(name: &str, page: &str) -> i32 {
    // Our own look, not the desktop's Qt style.
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        std::env::set_var("QT_QUICK_CONTROLS_STYLE", "Basic");
    }
    // The Qt and GTK theme files (qt6ct's icon theme, colours...): written before Qt reads them.
    // On a first sign-in the taskbar starts before any other program has written them.
    valkyrie_core::theme::export(&valkyrie_core::config::Settings::load());
    let mut app = QGuiApplication::new();
    if let Some(app) = app.as_mut() {
        app.set_application_name(&QString::from(name));
    }
    // The window's app id on Wayland: without it Qt reports the program's file name, which no
    // desktop file has, and the taskbar shows a generic icon.
    QGuiApplication::set_desktop_file_name(&QString::from(name));
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from(format!("qrc:/qt/qml/Valkyrie/qml/{page}").as_str()));
    }
    app.as_mut().map_or(1, |app| app.exec())
}
