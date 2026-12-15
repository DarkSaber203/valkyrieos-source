//! The volume, brightness and workspace pop-up. `valkyrie-osd volume up|down|mute`,
//! `valkyrie-osd brightness up|down` or `valkyrie-osd workspace N`: makes the change, then shows
//! it, or tells the pop-up already open.

use std::{io::Write, os::unix::net::{UnixListener, UnixStream}};

use valkyrie_core::{osd, sound};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [what, how] = arguments.as_slice() else {
        eprintln!("usage: valkyrie-osd volume up|down|mute, brightness up|down, or workspace N");
        std::process::exit(2);
    };
    let Some(level) = osd::change(what, how) else { std::process::exit(1) };
    if !level.brightness && !level.muted && level.workspace == 0 {
        sound::play("audio-volume-change");
    }
    if let Ok(mut stream) = UnixStream::connect(osd::socket()) {
        if stream.write_all(level.encode().as_bytes()).is_ok() {
            return;
        }
    }
    // Later key presses send their result here instead of opening another pop-up. Claim the
    // socket before the window is built, so that presses made meanwhile wait in line.
    let _ = std::fs::remove_file(osd::socket());
    *valkyrie_qt::osd::LISTENER.lock().unwrap() = UnixListener::bind(osd::socket()).ok();
    *valkyrie_qt::osd::FIRST.lock().unwrap() = Some(level);
    let code = valkyrie_qt::run("org.valkyrieos.Osd", "Osd.qml");
    let _ = std::fs::remove_file(osd::socket());
    std::process::exit(code)
}
