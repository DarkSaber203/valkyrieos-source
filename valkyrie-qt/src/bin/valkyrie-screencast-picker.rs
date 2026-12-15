//! Visible native picker used as xdg-desktop-portal-wlr's dmenu chooser.

use std::io::Read;

fn main() {
    let mut sources = String::new();
    if std::io::stdin()
        .take(64 * 1024 + 1)
        .read_to_string(&mut sources)
        .is_err()
        || sources.len() > 64 * 1024
    {
        std::process::exit(1);
    }
    if sources.lines().all(|line| line.trim().is_empty()) {
        std::process::exit(1);
    }
    std::env::set_var("VALKYRIE_SCREENCAST_SOURCES", sources);
    std::process::exit(valkyrie_qt::run(
        "org.valkyrieos.ScreenCastPicker",
        "ScreencastPicker.qml",
    ));
}
