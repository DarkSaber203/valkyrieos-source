//! The apps menu (`valkyrie-launcher`, or `--apps`) and the power menu (`--power`).
//! With `--daemon` it starts hidden and stays resident so clicking the taskbar or pressing
//! Super+Space / Super+Escape opens the menu immediately without starting a new process.

use std::sync::atomic::Ordering;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let daemon = args.iter().any(|a| a == "--daemon");
    let power = args.iter().any(|a| a == "--power");
    if !daemon {
        let command = if power { "power" } else { "apps" };
        if valkyrie_core::once::send("launcher", command) {
            return;
        }
    }
    valkyrie_qt::launcher::DAEMON.store(daemon, Ordering::Relaxed);
    valkyrie_qt::launcher::POWER.store(power, Ordering::Relaxed);
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Launcher", "Launcher.qml"))
}
