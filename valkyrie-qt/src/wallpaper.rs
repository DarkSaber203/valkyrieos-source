//! The taskbar owns the wallpaper, so it follows Settings, the time of day and the desktop that
//! is showing (each can have its own).

use std::{
    process::{Child, Command},
    time::{Duration, Instant, SystemTime},
};

use valkyrie_core::{
    config::{self, Settings},
    odin, run,
    wallpaper::{self, Drawn},
};

/// How long the old wallpaper stays under the new one while the new one loads its picture.
const OVERLAP: Duration = Duration::from_millis(1500);
/// How often to look at which desktop is showing: switching should change it at once.
const LOOK: Duration = Duration::from_millis(150);

fn start(drawn: &Drawn, mode: &str) -> Option<Child> {
    let mode = match mode {
        "fit" | "center" | "tile" | "stretch" => mode,
        _ => "fill",
    };
    let started = match drawn {
        Drawn::Picture(path) => Command::new("swaybg").arg("-i").arg(path).args(["-m", mode]).spawn(),
        Drawn::Program(argv) => match argv.split_first() {
            Some((program, args)) => Command::new(program).args(args).spawn(),
            None => return None,
        },
    };
    started.map_err(|e| eprintln!("could not set the wallpaper: {e}")).ok()
}

fn settings_stamp() -> Option<SystemTime> {
    std::fs::metadata(config::directory().join("settings.conf")).and_then(|m| m.modified()).ok()
}

/// Start the wallpaper, and again whenever what should be shown changes.
pub fn keep_up_to_date() {
    std::thread::spawn(|| {
        let mut settings = Settings::load();
        let mut stamp = settings_stamp();
        let mut current: Option<((Drawn, String), Option<Child>)> = None;
        // Old wallpapers kept a moment under the new one, with when to stop them.
        let mut leaving: Vec<(Child, Instant)> = Vec::new();
        loop {
            let now_stamp = settings_stamp();
            if now_stamp != stamp {
                stamp = now_stamp;
                settings = Settings::load();
            }
            let desktop = odin::workspaces().0;
            let wanted = (
                wallpaper::resolve(&wallpaper::for_desktop(&settings, desktop), run::current_hour()),
                settings.wallpaper_mode.clone(),
            );
            let crashed = match current.as_mut() {
                Some((_, Some(child))) => matches!(child.try_wait(), Ok(Some(_))),
                _ => false,
            };
            if crashed || current.as_ref().map(|(d, _)| d) != Some(&wanted) {
                // Switching fast: only the wallpaper just replaced needs to stay; older ones go now.
                for (mut child, _) in leaving.drain(..) {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                let new = start(&wanted.0, &wanted.1);
                if let Some((_, Some(old))) = current.replace((wanted, new)) {
                    leaving.push((old, Instant::now() + OVERLAP));
                }
            }
            leaving.retain_mut(|(child, until)| {
                if Instant::now() < *until {
                    return true;
                }
                let _ = child.kill();
                let _ = child.wait();
                false
            });
            std::thread::sleep(LOOK);
        }
    });
}

