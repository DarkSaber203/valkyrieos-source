//! The battery's last day, from UPower, which already records it: no logger of our own.

use zbus::blocking::{Connection, Proxy};

const SERVICE: &str = "org.freedesktop.UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// UPower's device kind for a battery.
const BATTERY: u32 = 2;

/// One reading: seconds since 1970, the value (percent, or watts used), and whether it was
/// charging then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub time: u64,
    pub value: f64,
    pub charging: bool,
}

/// The battery that powers the computer (not a mouse's), as a UPower object path.
fn battery_path(bus: &Connection) -> Option<zbus::zvariant::OwnedObjectPath> {
    let upower = Proxy::new(bus, SERVICE, "/org/freedesktop/UPower", SERVICE).ok()?;
    let devices: Vec<zbus::zvariant::OwnedObjectPath> = upower.call("EnumerateDevices", &()).ok()?;
    devices.into_iter().find(|path| {
        Proxy::new(bus, SERVICE, path.as_str(), DEVICE).is_ok_and(|d| {
            d.get_property::<u32>("Type").ok() == Some(BATTERY) && d.get_property::<bool>("PowerSupply").unwrap_or(false)
        })
    })
}

/// UPower's states: 1 charging, 4 full; 0 means the reading is unknown and is left out.
fn readings(raw: Vec<(u32, f64, u32)>) -> Vec<Reading> {
    let mut all: Vec<Reading> = raw
        .into_iter()
        .filter(|&(_, _, state)| state != 0)
        .map(|(time, value, state)| Reading { time: u64::from(time), value, charging: state == 1 || state == 4 })
        .collect();
    all.sort_by_key(|r| r.time);
    all
}

/// "charge" (percent) or "rate" (watts) over the last `seconds`, oldest first. Empty with no
/// battery or no UPower.
pub fn history(kind: &str, seconds: u32) -> Vec<Reading> {
    let Ok(bus) = Connection::system() else { return Vec::new() };
    let Some(path) = battery_path(&bus) else { return Vec::new() };
    let Ok(device) = Proxy::new(&bus, SERVICE, path.as_str(), DEVICE) else { return Vec::new() };
    device.call::<_, _, Vec<(u32, f64, u32)>>("GetHistory", &(kind, seconds, 200u32)).map(readings).unwrap_or_default()
}

/// Whether the computer runs on a battery (a mouse's or a phone's does not count).
pub fn present() -> bool {
    std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().any(|entry| {
        let read = |file: &str| std::fs::read_to_string(entry.path().join(file)).ok().map(|s| s.trim().to_string());
        read("type").as_deref() == Some("Battery") && read("scope").as_deref() != Some("Device")
    })
}

/// What closing the lid and pressing the power button do now, as systemd-logind says
/// ("suspend", "poweroff", "ignore", ...): (lid, power button).
pub fn button_actions() -> Option<(String, String)> {
    let bus = Connection::system().ok()?;
    let manager = Proxy::new(&bus, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").ok()?;
    let lid = manager.get_property::<String>("HandleLidSwitch").ok()?;
    let power = manager.get_property::<String>("HandlePowerKey").ok()?;
    Some((lid, power))
}

/// Whether the computer has a lid.
pub fn has_lid() -> bool {
    std::fs::read_dir("/proc/acpi/button/lid").is_ok_and(|mut d| d.next().is_some())
        || std::fs::read_dir("/sys/class/input").into_iter().flatten().flatten().any(|input| {
            std::fs::read_to_string(input.path().join("name")).is_ok_and(|n| n.trim() == "Lid Switch")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_readings_are_left_out_and_the_rest_sorted() {
        let got = readings(vec![(30, 100.0, 4), (10, 91.0, 2), (20, 0.0, 0), (15, 95.0, 1)]);
        assert_eq!(got.iter().map(|r| r.time).collect::<Vec<_>>(), [10, 15, 30]);
        assert_eq!(got.iter().map(|r| r.charging).collect::<Vec<_>>(), [false, true, true]);
    }
}
