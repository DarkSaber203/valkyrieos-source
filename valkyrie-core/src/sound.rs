//! The ValkyrieOS system sounds: what there is, what the user has switched off, and playing one.
//!
//! The files are made by `tools/make-sounds.py` and use the freedesktop sound theme names.
//! Only the system makes a noise: opening, closing and using programs is silent.

use std::{
    cell::Cell,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use crate::config::Settings;

const DIRECTORY: &str = "/usr/share/sounds/valkyrieos/stereo";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Session,
    Volume,
    Alerts,
    Devices,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Session, Group::Volume, Group::Alerts, Group::Devices];

    /// Its line in settings.conf.
    pub fn key(self) -> &'static str {
        match self {
            Group::Session => "sound_session",
            Group::Volume => "sound_volume_steps",
            Group::Alerts => "sound_alerts",
            Group::Devices => "sound_devices",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Group::Session => "Log in, log out, lock and sleep",
            Group::Volume => "Volume changes",
            Group::Alerts => "Notifications and alerts",
            Group::Devices => "Devices, power and network",
        }
    }
}

/// Every sound in the theme: file name, what to call it, and the switch it obeys.
pub const SOUNDS: [(&str, &str, Group); 32] = {
    use Group::{Alerts, Devices, Session, Volume};
    [
        ("desktop-login", "Log in", Session),
        ("desktop-logout", "Log out", Session),
        ("system-shutdown", "Shut down", Session),
        ("system-restart", "Restart", Session),
        ("suspend-start", "Sleep", Session),
        ("suspend-resume", "Wake", Session),
        ("screen-lock", "Lock", Session),
        ("screen-unlock", "Unlock", Session),
        ("audio-volume-change", "Volume step", Volume),
        ("message-new-instant", "Notification", Alerts),
        ("message-new-email", "New mail", Alerts),
        ("message", "Quiet notification", Alerts),
        ("bell", "Bell", Alerts),
        ("dialog-information", "Information", Alerts),
        ("dialog-question", "Question", Alerts),
        ("dialog-warning", "Warning", Alerts),
        ("dialog-error", "Error", Alerts),
        ("complete", "Task finished", Alerts),
        ("alarm-clock-elapsed", "Alarm", Alerts),
        ("screen-capture", "Screenshot", Alerts),
        ("trash-empty", "Empty trash", Alerts),
        ("gamemode-on", "Game Mode on", Alerts),
        ("gamemode-off", "Game Mode off", Alerts),
        ("device-added", "Device plugged in", Devices),
        ("device-removed", "Device removed", Devices),
        ("power-plug", "Charger connected", Devices),
        ("power-unplug", "Charger removed", Devices),
        ("battery-low", "Battery low", Devices),
        ("battery-caution", "Battery very low", Devices),
        ("battery-full", "Battery full", Devices),
        ("network-connectivity-established", "Network connected", Devices),
        ("network-connectivity-lost", "Network lost", Devices),
    ]
};

fn group_of(name: &str) -> Option<Group> {
    SOUNDS.iter().find(|sound| sound.0 == name).map(|sound| sound.2)
}

fn path(name: &str) -> PathBuf {
    PathBuf::from(DIRECTORY).join(format!("{name}.wav"))
}

/// Whether the user wants to hear this one.
fn wanted(name: &str, settings: &Settings) -> bool {
    settings.sounds && group_of(name).is_some_and(|group| settings.group_on(group))
}

fn player(name: &str, settings: &Settings) -> Option<Child> {
    // Only names from the list, so a name can never point outside the theme.
    group_of(name)?;
    let file = path(name);
    if settings.sound_volume == 0 || !file.exists() {
        return None;
    }
    // Squared, so that the slider feels even to the ear.
    let volume = (f64::from(settings.sound_volume.min(100)) / 100.0).powi(2);
    Command::new("pw-play")
        .arg("--media-role=Notification")
        .arg(format!("--volume={volume:.3}"))
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn collect(child: Option<Child>) {
    if let Some(mut child) = child {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Play a sound without waiting for it, if the user has it switched on.
pub fn play(name: &str) {
    let settings = Settings::load();
    if wanted(name, &settings) {
        collect(player(name, &settings));
    }
}

/// Let someone hear a sound from Settings, even one whose group is off.
pub fn preview(name: &str) {
    collect(player(name, &Settings::load()));
}

/// Play and wait until it has finished, but never longer than `limit`.
/// For the moment before the computer goes off.
pub fn play_and_wait(name: &str, limit: Duration) {
    let settings = Settings::load();
    if !wanted(name, &settings) {
        return;
    }
    let Some(mut child) = player(name, &settings) else { return };
    let started = Instant::now();
    while started.elapsed() < limit {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    collect(Some(child));
}

/// For sliders, which report many changes a second.
pub fn play_spaced(name: &str) {
    thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
    LAST.with(|last| {
        if last.get().is_none_or(|at| at.elapsed() > Duration::from_millis(140)) {
            last.set(Some(Instant::now()));
            play(name);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_are_obeyed() {
        let mut settings = Settings::default();
        assert!(wanted("device-added", &settings));
        settings.sound_off.push(Group::Devices);
        assert!(!wanted("device-added", &settings));
        assert!(wanted("dialog-error", &settings));
        settings.sounds = false;
        assert!(!wanted("dialog-error", &settings));
        assert!(!wanted("../../etc/passwd", &Settings::default()));
    }

    #[test]
    fn every_sound_has_its_file_and_every_file_a_name() {
        let theme = concat!(env!("CARGO_MANIFEST_DIR"), "/../iso/airootfs/usr/share/sounds/valkyrieos/stereo");
        // The theme sits next to this crate in the project; skip if the crate was copied out alone.
        let Ok(files) = std::fs::read_dir(theme) else { return };
        let mut found: Vec<String> = files
            .filter_map(|f| f.ok()?.path().file_stem().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        found.sort();
        let mut listed: Vec<String> = SOUNDS.iter().map(|s| s.0.to_string()).collect();
        listed.sort();
        assert_eq!(found, listed);
    }
}
