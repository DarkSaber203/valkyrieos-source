//! The ValkyrieOS notification service: pop-ups in the corner, and the notification centre
//! (with the calendar) above the taskbar's clock. Odin starts it with the desktop.
//!
//! `valkyrie-notify` runs the service. `valkyrie-notify toggle` opens or closes the centre,
//! `clear` empties it and `dnd` switches Do not disturb.

fn main() {
    let method = match std::env::args().nth(1).as_deref() {
        None => std::process::exit(valkyrie_qt::run("org.valkyrieos.Notifications", "Notify.qml")),
        Some("toggle") => "Toggle",
        Some("clear") => "Clear",
        Some("dnd") => "ToggleDoNotDisturb",
        Some(_) => {
            eprintln!("usage: valkyrie-notify [toggle|clear|dnd]");
            std::process::exit(2);
        }
    };
    if let Err(e) = valkyrie_qt::notify::control(method) {
        eprintln!("could not reach the notification service: {e}");
        std::process::exit(1);
    }
}
