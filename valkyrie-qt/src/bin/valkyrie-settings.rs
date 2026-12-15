//! Settings. `--startup-apps` starts the apps chosen to run at log in, with no window.

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--startup-apps") {
        valkyrie_core::autostart::run();
        return;
    }
    let page = std::env::args().nth(1).unwrap_or_else(|| "quick".into());
    let page = if valkyrie_qt::settings::PAGES.iter().any(|known| known.id == page) {
        page
    } else {
        "quick".into()
    };
    if valkyrie_core::once::send("settings", &page) {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Settings", "Settings.qml"))
}
