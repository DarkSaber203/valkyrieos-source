//! The programs Odin starts: the desktop's own parts, which come back if they crash, and
//! XWayland, which lets Steam and other X11 programs run.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

use tracing::{info, warn};

/// The program that puts X11 windows on a Wayland desktop. It starts Xwayland itself.
const X11_BRIDGE: &str = "xwayland-satellite";
/// A program that lasted this long before stopping gets a clean record again.
const SETTLED: Duration = Duration::from_secs(60);
/// After this many quick failures in a row, give up.
const ATTEMPTS: u32 = 5;

/// When to start a program again.
#[derive(Clone, Copy, PartialEq)]
pub enum Restart {
    /// Only after a crash: leaving normally is its own decision.
    AfterCrash,
    /// Whenever it stops.
    Always,
}

/// Counts quick failures and says how long to wait before the next try.
#[derive(Default)]
pub struct Patience {
    failures: u32,
}

impl Patience {
    /// `None` once it is time to give up.
    pub fn after_run(&mut self, lasted: Duration) -> Option<Duration> {
        if lasted >= SETTLED {
            self.failures = 0;
        }
        self.failures += 1;
        (self.failures <= ATTEMPTS).then(|| Duration::from_secs(1 << (self.failures - 1).min(3)))
    }
}

fn wants_restart(restart: Restart, status: &std::io::Result<ExitStatus>) -> bool {
    restart == Restart::Always || !status.as_ref().is_ok_and(ExitStatus::success)
}

/// Run a program and keep it running.
pub fn supervise(program: &str, args: &[&str], restart: Restart) {
    let program = program.to_string();
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    std::thread::spawn(move || {
        let mut patience = Patience::default();
        loop {
            let started = Instant::now();
            let mut child = match Command::new(&program).args(&args).spawn() {
                Ok(child) => child,
                Err(e) => {
                    warn!("could not start {program}: {e}");
                    return;
                }
            };
            let status = child.wait();
            if !wants_restart(restart, &status) {
                return;
            }
            let Some(wait) = patience.after_run(started.elapsed()) else {
                warn!("{program} keeps stopping; not starting it again");
                return;
            };
            warn!("{program} stopped ({status:?}); starting it again in {}s", wait.as_secs());
            std::thread::sleep(wait);
        }
    });
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
}

/// The first X display number nothing else is using.
fn free_display(root: &Path) -> Option<u32> {
    (0..64).find(|n| !root.join(format!(".X{n}-lock")).exists() && !root.join(format!(".X11-unix/X{n}")).exists())
}

/// Offer X11. Must run before any other program is started, so that they all inherit
/// `DISPLAY`. Returns the socket that appears once X11 programs can connect.
pub fn start_x11() -> Option<PathBuf> {
    if !on_path(X11_BRIDGE) || !on_path("Xwayland") {
        warn!("{X11_BRIDGE} or Xwayland is not installed: X11 programs, Steam among them, will not run");
        return None;
    }
    let number = free_display(Path::new("/tmp"))?;
    let name = format!(":{number}");
    std::env::set_var("DISPLAY", &name);
    info!("X11 programs use DISPLAY={name}");
    supervise(X11_BRIDGE, &[&name], Restart::Always);
    Some(PathBuf::from(format!("/tmp/.X11-unix/X{number}")))
}

/// Tell the services that run outside Odin where this desktop is. Screen sharing and the
/// other portals are started by them, and find nothing without it.
pub fn join_session() {
    let handed_over = Command::new("dbus-update-activation-environment")
        .args([
            "--systemd",
            "WAYLAND_DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
            "QT_QPA_PLATFORM",
            "QT_QPA_PLATFORMTHEME",
            "GTK_USE_PORTAL",
        ])
        .args(std::env::var_os("DISPLAY").map(|_| "DISPLAY"))
        .status();
    match handed_over {
        Ok(status) if status.success() => {}
        other => warn!("could not share the session environment: {other:?}"),
    }
    // Portals left from an earlier session still point at it.
    crate::spawn(
        "sh",
        &["-c", "systemctl --user start valkyrie-session.target && \
                 systemctl --user try-restart plasma-xdg-desktop-portal-kde.service xdg-desktop-portal-wlr.service xdg-desktop-portal.service"],
    );
}

/// The session is ending: stop what was started with it.
pub fn leave_session() {
    let _ = Command::new("systemctl").args(["--user", "--no-block", "stop", "valkyrie-session.target"]).status();
}

/// Start something once X11 is ready, or after a while regardless.
pub fn spawn_once_ready(socket: Option<PathBuf>, program: &'static str, args: &'static [&'static str]) {
    std::thread::spawn(move || {
        if let Some(socket) = socket {
            let waiting = Instant::now();
            while !socket.exists() && waiting.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        crate::spawn(program, args);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_on_a_program_that_never_stays_up() {
        let mut patience = Patience::default();
        let waits: Vec<_> =
            std::iter::from_fn(|| patience.after_run(Duration::from_secs(1))).map(|d| d.as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 8]);
        // One good long run and it is trusted again.
        assert_eq!(patience.after_run(SETTLED), Some(Duration::from_secs(1)));
    }

    #[test]
    fn skips_display_numbers_in_use() {
        let root = std::env::temp_dir().join(format!("odin-x11-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".X11-unix")).unwrap();
        assert_eq!(free_display(&root), Some(0));
        std::fs::write(root.join(".X0-lock"), "").unwrap();
        std::fs::write(root.join(".X11-unix/X1"), "").unwrap();
        assert_eq!(free_display(&root), Some(2));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn leaving_normally_is_not_a_crash() {
        let ok = Command::new("true").status();
        let bad = Command::new("false").status();
        assert!(!wants_restart(Restart::AfterCrash, &ok));
        assert!(wants_restart(Restart::AfterCrash, &bad));
        assert!(wants_restart(Restart::Always, &ok));
    }
}
