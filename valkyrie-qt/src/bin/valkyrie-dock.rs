//! The taskbar: a floating bar across the bottom of the screen. Launcher and apps on the left;
//! the notification area, system icons, the clock (which opens the calendar and notifications)
//! and Quick Settings on the right. The page is qml/Taskbar.qml.

fn main() {
    // Reuse this installed binary but isolate the multimedia backend from the panel.
    // The parent supplies a local file URL, already escaped by the Rust URI helper.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--video-wallpaper")) {
        if !std::env::args().nth(3).is_some_and(|uri| uri.starts_with("file:///")) {
            std::process::exit(2);
        }
        std::process::exit(valkyrie_qt::run("org.valkyrieos.Wallpaper", "VideoWallpaper.qml"));
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Dock", "Taskbar.qml"));
}
