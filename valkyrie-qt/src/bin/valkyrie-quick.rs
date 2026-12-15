//! Quick settings: the switches and sliders people reach for most, in a panel above the
//! taskbar's status icons. With `--daemon` it starts hidden and stays resident so clicking
//! the taskbar opens it immediately without starting a new process.

use std::sync::atomic::Ordering;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let daemon = args.iter().any(|a| a == "--daemon");
    let mode = if args.iter().any(|a| a == "--audio") {
        "audio"
    } else if args.iter().any(|a| a == "--networks") {
        "networks"
    } else if args.iter().any(|a| a == "--bluetooth") {
        "bluetooth"
    } else if args.iter().any(|a| a == "--battery") {
        "battery"
    } else {
        "quick"
    };
    if !daemon && valkyrie_core::once::send("quick", mode) {
        return;
    }
    valkyrie_qt::quick::DAEMON.store(daemon, Ordering::Relaxed);
    valkyrie_qt::quick::set_start_mode(mode);
    std::process::exit(valkyrie_qt::run("org.valkyrieos.QuickSettings", "QuickSettings.qml"))
}
