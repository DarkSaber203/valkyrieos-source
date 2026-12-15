//! The system's sound keeper.
//!
//! `valkyrie-sounds watch` is started by Odin with the desktop. It plays the log-in sound, then
//! listens for devices, power, network and waking from sleep. It also keeps the record of which
//! programs used the battery (`valkyrie_core::battery_use`), on a thread of its own: a fault
//! there ends only that thread, never the sounds.
//! `valkyrie-sounds play NAME` plays one sound; Odin and the notification service use it.
//! Both obey the switches in Settings.

mod events;

use std::{
    io::{BufRead, BufReader},
    os::unix::process::parent_id,
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use events::{Network, Power};
use valkyrie_core::{run as system, sound};

const TICK: Duration = Duration::from_millis(250);
const SLOW: Duration = Duration::from_secs(2);

/// Reports each USB device that is plugged in or pulled out.
fn usb_events() -> Option<(Child, Receiver<&'static str>)> {
    let mut child = Command::new("udevadm")
        .args(["monitor", "--udev", "--subsystem-match=usb/usb_device"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let output = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(name) = events::usb_sound(&line) {
                if sender.send(name).is_err() {
                    break;
                }
            }
        }
    });
    Some((child, receiver))
}

/// Play the log-in sound once the sound system has somewhere to play it.
fn log_in() {
    std::thread::spawn(|| {
        for _ in 0..60 {
            if system::volume().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        sound::play("desktop-login");
    });
}

/// Seconds since the computer started, time asleep included.
fn up_time() -> Option<f64> {
    std::fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()
}

fn watch() {
    let started_by = parent_id();
    log_in();
    std::thread::spawn(move || valkyrie_core::battery_use::log_forever(move || parent_id() == started_by));
    let mut usb = usb_events();
    let power_directory = Path::new("/sys/class/power_supply");
    let network_directory = Path::new("/sys/class/net");

    let mut power = Power::read(power_directory);
    let mut network = Network::new(events::connected(network_directory));
    let mut clock = (Instant::now(), up_time());
    let mut last_usb: Option<(&str, Instant)> = None;

    // Our parent changes when Odin has gone: the session is over.
    while parent_id() == started_by {
        std::thread::sleep(TICK);

        for name in usb.iter().flat_map(|(_, events)| events.try_iter()) {
            // A dock or hub brings several devices at once; one sound is enough.
            if last_usb.is_none_or(|(before, at)| before != name || at.elapsed() > Duration::from_secs(1)) {
                sound::play(name);
                last_usb = Some((name, Instant::now()));
            }
        }

        if clock.0.elapsed() < SLOW {
            continue;
        }
        // The two clocks drift apart only while the computer sleeps.
        let (awake, up) = (clock.0.elapsed().as_secs_f64(), up_time());
        if let (Some(before), Some(up)) = (clock.1, up) {
            if up - before - awake > 3.0 {
                sound::play("suspend-resume");
            }
        }
        clock = (Instant::now(), up);

        let now = Power::read(power_directory);
        for name in power.sounds_for(&now) {
            sound::play(name);
            if let (true, Some(percent)) = (name.starts_with("battery-") && name != "battery-full", now.percent) {
                system::notify_quietly("Battery low", &format!("{percent}% left. Plug in the charger."));
            }
        }
        power = now;

        if let Some(name) = network.update(events::connected(network_directory)) {
            sound::play(name);
        }
    }

    if let Some((child, _)) = usb.as_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["watch"] => watch(),
        ["play", name] if sound::SOUNDS.iter().any(|s| s.0 == *name) => {
            sound::play_and_wait(name, Duration::from_secs(8));
        }
        ["list"] => {
            for (name, title, _) in sound::SOUNDS {
                println!("{name:34} {title}");
            }
        }
        _ => {
            eprintln!("usage: valkyrie-sounds watch | play NAME | list");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
