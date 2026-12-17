//! The dock watches the active desktop. Its children own the background surfaces.
//! A renderer that exits falls back to a still image until the user retries or
//! changes wallpaper. In particular, never spawn a broken player every 150 ms.

use std::{
    os::unix::process::CommandExt,
    process::{Child, Command},
    time::{Duration, Instant, SystemTime},
};

use valkyrie_core::{
    config::{self, Settings, DEFAULT_WALLPAPER},
    i18n::tr,
    odin, quick, run, thumbnails,
    wallpaper::{self, Drawn, Source},
};

const OVERLAP: Duration = Duration::from_millis(1500);
const LOOK: Duration = Duration::from_millis(150);

fn start(drawn: &Drawn, mode: &str) -> Option<Child> {
    let mut cmd = match drawn {
        Drawn::Picture(path) => {
            let mut cmd = Command::new("swaybg");
            cmd.arg("-i").arg(path).args(["-m", mode]);
            cmd
        }
        Drawn::Video(path) => {
            let mut cmd = Command::new(std::env::current_exe().ok()?);
            cmd.args(["--video-wallpaper", mode]).arg(thumbnails::file_uri(path));
            cmd
        }
        Drawn::Program(argv) => {
            let (program, args) = argv.split_first()?;
            let mut cmd = Command::new(program);
            cmd.args(args);
            cmd
        }
    };
    // A dock crash/restart must not leave its GPU players running under the new ones.
    let parent = std::process::id();
    // SAFETY: the child only makes these two system calls between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    cmd.spawn()
        .map_err(|e| eprintln!("could not set the wallpaper: {e}"))
        .ok()
}

fn stop(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(PartialEq)]
struct Plan {
    candidates: Vec<Drawn>,
    mode: String,
    retry: u32,
}

impl Plan {
    fn new(settings: &Settings, source: &Source, paused: bool) -> Self {
        let hour = run::current_hour();
        let first = if paused {
            Drawn::Picture(source.still(settings, hour))
        } else {
            wallpaper::resolve(settings, source, hour)
        };
        let mut candidates = vec![first];
        if !matches!(candidates[0], Drawn::Picture(_)) {
            candidates.push(Drawn::Picture(source.still(settings, hour)));
        }
        candidates.push(Drawn::Picture(DEFAULT_WALLPAPER.into()));
        candidates.dedup();
        Self {
            candidates,
            mode: settings.wallpaper_mode.clone(),
            retry: if source.animated() {
                settings.wallpaper_options.retry
            } else {
                0
            },
        }
    }
}

#[derive(Default)]
struct Player {
    plan: Option<Plan>,
    next: usize,
    running: Option<Child>,
    leaving: Option<(Child, Instant)>,
}

impl Player {
    fn select(&mut self, plan: Plan) {
        if self.plan.as_ref() == Some(&plan) {
            return;
        }
        if let Some((child, _)) = self.leaving.take() {
            stop(child);
        }
        if let Some(child) = self.running.take() {
            // Keep only a static picture during the transition. Animated wallpapers
            // should release their sound device and Wayland instance name at once.
            if matches!(
                self.plan.as_ref().and_then(|p| p.candidates.get(self.next - 1)),
                Some(Drawn::Picture(_))
            ) {
                self.leaving = Some((child, Instant::now() + OVERLAP));
            } else {
                stop(child);
            }
        }
        self.plan = Some(plan);
        self.next = 0;
    }

    fn tick(&mut self) {
        if self.leaving.as_ref().is_some_and(|(_, until)| Instant::now() >= *until) {
            if let Some((child, _)) = self.leaving.take() {
                stop(child);
            }
        }
        if let Some(child) = &mut self.running {
            match child.try_wait() {
                Ok(None) => return,
                Ok(Some(status)) => eprintln!("wallpaper process exited: {status}"),
                Err(e) => {
                    eprintln!("could not check wallpaper process: {e}");
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            self.running = None;
        }
        let Some(plan) = &self.plan else { return };
        while let Some(candidate) = plan.candidates.get(self.next) {
            if self.next == 1 && !matches!(plan.candidates[0], Drawn::Picture(_)) {
                run::notify_quietly(
                    &tr("Wallpaper"),
                    &tr("Playback stopped. Using a still picture. You can retry in Wallpaper settings."),
                );
            }
            self.next += 1;
            self.running = start(candidate, &plan.mode);
            if self.running.is_some() {
                break;
            }
        }
    }
}

fn settings_stamp() -> Option<SystemTime> {
    std::fs::metadata(config::directory().join("settings.conf"))
        .and_then(|m| m.modified())
        .ok()
}

pub fn keep_up_to_date() {
    std::thread::spawn(|| {
        let mut stamp = settings_stamp();
        let mut settings = Settings::load();
        let mut player = Player::default();
        let mut last = None;
        let mut refreshed = Instant::now();
        let mut battery_at = None;
        let mut discharging = false;
        loop {
            let now_stamp = settings_stamp();
            let changed = stamp != now_stamp;
            if changed {
                stamp = now_stamp;
                settings = Settings::load();
            }
            let source = wallpaper::for_desktop(&settings, odin::workspaces().0);
            let options = &settings.wallpaper_options;
            let paused = source.animated() && {
                if options.pause_battery && battery_at.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(5))
                {
                    discharging = quick::battery_details().is_some_and(|b| b.status == "Discharging");
                    battery_at = Some(Instant::now());
                }
                options.paused
                    || (options.pause_battery && discharging)
                    || (options.pause_fullscreen && odin::fullscreen_focused())
            };
            let position = match &source {
                Source::Slideshow(slides) => slides.position(),
                Source::TimeOfDay => i64::from(run::current_hour()),
                _ => 0,
            };
            // Only look up players and read project data on changes or a periodic
            // refresh. Never walk the full gallery on the workspace polling timer.
            let state = (source, paused, position);
            if changed || last.as_ref() != Some(&state) || refreshed.elapsed() >= Duration::from_secs(30) {
                player.select(Plan::new(&settings, &state.0, paused));
                last = Some(state);
                refreshed = Instant::now();
            }
            player.tick();
            std::thread::sleep(LOOK);
        }
    });
}
