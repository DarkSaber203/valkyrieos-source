//! Deciding which sound, if any, a change in the system calls for.

use std::{fs, path::Path};

/// A line from `udevadm monitor --udev`, such as `UDEV  [12.5] add      /devices/… (usb)`.
pub fn usb_sound(line: &str) -> Option<&'static str> {
    let mut words = line.split_whitespace();
    if words.next()? != "UDEV" {
        return None;
    }
    match words.nth(1)? {
        "add" => Some("device-added"),
        "remove" => Some("device-removed"),
        _ => None,
    }
}

fn read(directory: &Path, file: &str) -> Option<String> {
    fs::read_to_string(directory.join(file)).ok().map(|text| text.trim().to_string())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Power {
    /// Whether a charger is connected, if this computer can tell.
    pub charger: Option<bool>,
    pub percent: Option<u32>,
    pub status: String,
}

impl Power {
    pub fn read(directory: &Path) -> Power {
        let mut power = Power::default();
        for supply in fs::read_dir(directory).into_iter().flatten().flatten() {
            let supply = supply.path();
            // Mice and headsets report their own batteries; they are not the computer's.
            if read(&supply, "scope").as_deref() == Some("Device") {
                continue;
            }
            match read(&supply, "type").as_deref() {
                Some("Mains" | "USB") => {
                    let online = read(&supply, "online").is_some_and(|v| v != "0");
                    power.charger = Some(online || power.charger == Some(true));
                }
                Some("Battery") if power.percent.is_none() => {
                    power.percent = read(&supply, "capacity").and_then(|v| v.parse().ok());
                    power.status = read(&supply, "status").unwrap_or_default();
                }
                _ => {}
            }
        }
        power
    }

    pub fn sounds_for(&self, now: &Power) -> Vec<&'static str> {
        let mut sounds = Vec::new();
        match (self.charger, now.charger) {
            (Some(false), Some(true)) => sounds.push("power-plug"),
            (Some(true), Some(false)) => sounds.push("power-unplug"),
            _ => {}
        }
        if let (Some(before), Some(percent)) = (self.percent, now.percent) {
            let fell_to = |level| before > level && percent <= level;
            if now.status == "Discharging" && fell_to(8) {
                sounds.push("battery-caution");
            } else if now.status == "Discharging" && fell_to(20) {
                sounds.push("battery-low");
            }
        }
        if self.status == "Charging" && now.status == "Full" {
            sounds.push("battery-full");
        }
        sounds
    }
}

/// Whether any real network card (not a virtual one) has a link.
pub fn connected(directory: &Path) -> bool {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .any(|card| card.path().join("device").exists() && read(&card.path(), "operstate").as_deref() == Some("up"))
}

/// Reports a change only once it has been seen twice, so a brief drop stays quiet.
pub struct Network {
    settled: bool,
    last: bool,
}

impl Network {
    pub fn new(connected: bool) -> Network {
        Network { settled: connected, last: connected }
    }

    pub fn update(&mut self, connected: bool) -> Option<&'static str> {
        let steady = connected == self.last;
        self.last = connected;
        if !steady || connected == self.settled {
            return None;
        }
        self.settled = connected;
        Some(if connected { "network-connectivity-established" } else { "network-connectivity-lost" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_lines() {
        assert_eq!(usb_sound("UDEV  [12.5] add      /devices/pci/usb1/1-2 (usb)"), Some("device-added"));
        assert_eq!(usb_sound("UDEV  [13.0] remove   /devices/pci/usb1/1-2 (usb)"), Some("device-removed"));
        assert_eq!(usb_sound("UDEV  [13.0] bind     /devices/pci/usb1/1-2 (usb)"), None);
        assert_eq!(usb_sound("monitor will print the received events for:"), None);
        assert_eq!(usb_sound("UDEV - the event which udev sends out after rule processing"), None);
    }

    fn power(charger: bool, percent: u32, status: &str) -> Power {
        Power { charger: Some(charger), percent: Some(percent), status: status.into() }
    }

    #[test]
    fn charger_and_battery() {
        let full = power(true, 100, "Full");
        assert_eq!(full.sounds_for(&power(false, 100, "Discharging")), ["power-unplug"]);
        assert_eq!(power(false, 40, "Discharging").sounds_for(&power(true, 40, "Charging")), ["power-plug"]);
        assert_eq!(power(false, 21, "Discharging").sounds_for(&power(false, 20, "Discharging")), ["battery-low"]);
        assert!(power(false, 20, "Discharging").sounds_for(&power(false, 19, "Discharging")).is_empty());
        assert_eq!(power(false, 9, "Discharging").sounds_for(&power(false, 8, "Discharging")), ["battery-caution"]);
        assert_eq!(power(true, 99, "Charging").sounds_for(&full), ["battery-full"]);
        assert!(Power::default().sounds_for(&Power::default()).is_empty());
    }

    #[test]
    fn network_must_hold_still() {
        let mut network = Network::new(true);
        assert_eq!(network.update(false), None);
        assert_eq!(network.update(true), None);
        assert_eq!(network.update(false), None);
        assert_eq!(network.update(false), Some("network-connectivity-lost"));
        assert_eq!(network.update(false), None);
        assert_eq!(network.update(true), None);
        assert_eq!(network.update(true), Some("network-connectivity-established"));
    }

    #[test]
    fn reads_the_power_folder() {
        let root = std::env::temp_dir().join(format!("valkyrie-power-{}", std::process::id()));
        let write = |supply: &str, file: &str, text: &str| {
            fs::create_dir_all(root.join(supply)).unwrap();
            fs::write(root.join(supply).join(file), text).unwrap();
        };
        write("AC", "type", "Mains\n");
        write("AC", "online", "1\n");
        write("BAT0", "type", "Battery\n");
        write("BAT0", "capacity", "64\n");
        write("BAT0", "status", "Charging\n");
        write("mouse", "type", "Battery\n");
        write("mouse", "scope", "Device\n");
        write("mouse", "capacity", "3\n");
        assert_eq!(Power::read(&root), power(true, 64, "Charging"));
        fs::remove_dir_all(root).unwrap();
    }
}
