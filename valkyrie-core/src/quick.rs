//! Quick Settings' logic: reading the switches (Wi-Fi, Bluetooth, night light, power mode,
//! battery) and the levels (volume, brightness).

use crate::{displays, osd, run};

/// What the switches were last seen doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// "off", "on" or "scheduled", and whether the screen is warm right now.
    pub night: Option<(String, bool)>,
    pub profile: Option<String>,
    pub profiles: Vec<String>,
    pub battery: Option<(u32, bool)>,
}

impl Readings {
    /// The line under the night light's name.
    pub fn night_text(&self) -> &'static str {
        match &self.night {
            Some((mode, warm)) => match (mode.as_str(), warm) {
                ("scheduled", true) => "Scheduled, on now",
                ("scheduled", false) => "Scheduled",
                (_, true) => "On",
                _ => "Off",
            },
            None => "Not available",
        }
    }

    /// The power mode, when power-profiles-daemon runs.
    pub fn power(&self) -> Option<&str> {
        self.profile.as_deref().filter(|_| !self.profiles.is_empty())
    }
}

/// The names in `powerprofilesctl list`: lines such as "* balanced:" or "  performance:".
pub fn parse_profiles(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            // Settings under a profile ("CpuDriver:") start with a capital, names never do.
            let name = l.trim().trim_start_matches('*').trim().strip_suffix(':')?;
            (!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '-')).then(|| name.to_string())
        })
        .collect()
}

/// The profile after `current` in the order power saver, balanced, performance.
pub fn next_profile(current: &str, available: &[String]) -> Option<String> {
    let order = ["power-saver", "balanced", "performance"];
    let usable: Vec<&str> = order.into_iter().filter(|p| available.iter().any(|a| a == p)).collect();
    if usable.is_empty() {
        return None;
    }
    let at = usable.iter().position(|p| *p == current);
    Some(usable[at.map_or(0, |i| (i + 1) % usable.len())].to_string())
}

pub fn profile_name(profile: &str) -> &'static str {
    match profile {
        "power-saver" => "Power saver",
        "performance" => "Performance",
        _ => "Balanced",
    }
}

/// The first battery of the computer itself (not a mouse's): level and whether it is charging.
pub fn battery() -> Option<(u32, bool)> {
    std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().find_map(|entry| {
        let read = |file| std::fs::read_to_string(entry.path().join(file)).ok();
        if read("type")?.trim() != "Battery" || read("scope").is_some_and(|s| s.trim() == "Device") {
            return None;
        }
        Some((read("capacity")?.trim().parse().ok()?, read("status")?.trim() == "Charging"))
    })
}

/// More about the battery, for the battery popup.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BatteryDetails {
    pub level: u32,
    /// "Charging", "Discharging", "Full", "Not charging" (held at a limit), or "Unknown".
    pub status: String,
    /// Minutes until empty (discharging) or full (charging), when the battery says how fast.
    pub minutes: Option<u32>,
    /// How much it still holds compared with new, in percent.
    pub health: Option<u32>,
    /// Watts going in or out right now.
    pub watts: Option<f64>,
}

/// Reads a battery's `uevent` file (POWER_SUPPLY_*=value lines). Batteries report either
/// charge (µAh, with current in µA) or energy (µWh, with power in µW); both work.
pub fn parse_battery(uevent: &str) -> Option<BatteryDetails> {
    let get = |key: &str| {
        uevent.lines().find_map(|l| l.strip_prefix("POWER_SUPPLY_")?.strip_prefix(key)?.strip_prefix('=').map(str::trim))
    };
    let number = |key: &str| get(key).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0);
    if get("TYPE")? != "Battery" || get("SCOPE") == Some("Device") {
        return None;
    }
    let level: u32 = get("CAPACITY")?.parse().ok()?;
    let status = get("STATUS").unwrap_or("Unknown").to_string();
    let (now, full, design, rate) = match number("CHARGE_NOW") {
        Some(now) => (Some(now), number("CHARGE_FULL"), number("CHARGE_FULL_DESIGN"), number("CURRENT_NOW")),
        None => (number("ENERGY_NOW"), number("ENERGY_FULL"), number("ENERGY_FULL_DESIGN"), number("POWER_NOW")),
    };
    let hours = match (status.as_str(), now, full, rate) {
        ("Discharging", Some(now), _, Some(rate)) => Some(now / rate),
        ("Charging", Some(now), Some(full), Some(rate)) if full > now => Some((full - now) / rate),
        _ => None,
    };
    // Some batteries report a nonsense rate for a moment: anything past two days is not shown.
    let minutes = hours.map(|h| (h * 60.0).round()).filter(|m| *m >= 1.0 && *m <= 48.0 * 60.0).map(|m| m as u32);
    let health = full.zip(design).map(|(f, d)| ((f / d * 100.0).round() as u32).min(100));
    let watts = if number("POWER_NOW").is_some() {
        number("POWER_NOW").map(|p| p / 1e6)
    } else {
        number("CURRENT_NOW").zip(number("VOLTAGE_NOW")).map(|(i, v)| i * v / 1e12)
    };
    Some(BatteryDetails { level: level.min(100), status, minutes, health, watts: watts.map(|w| (w * 10.0).round() / 10.0) })
}

/// The computer's own battery, in detail.
pub fn battery_details() -> Option<BatteryDetails> {
    std::fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .find_map(|entry| parse_battery(&std::fs::read_to_string(entry.path().join("uevent")).ok()?))
}

/// "2 h 05 min", "45 min".
pub fn duration_text(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

/// Everything, from the programs that know. Probes run in parallel; still call off the interface thread.
pub fn read_all() -> Readings {
    std::thread::scope(|s| {
        let night = s.spawn(displays::read);
        let wifi = s.spawn(run::wifi);
        let bluetooth = s.spawn(|| {
            run::output("timeout", &["2", "bluetoothctl", "show"])
                .filter(|t| t.contains("Powered:"))
                .map(|t| t.contains("Powered: yes"))
        });
        let profile = s.spawn(|| run::output("powerprofilesctl", &["get"]).map(|t| t.trim().to_string()));
        let profiles =
            s.spawn(|| run::output("powerprofilesctl", &["list"]).map(|t| parse_profiles(&t)).unwrap_or_default());
        let battery = battery();
        let night = night.join().unwrap_or_default();
        Readings {
            wifi: wifi.join().ok().flatten(),
            bluetooth: bluetooth.join().ok().flatten(),
            night: (!night.night.is_empty()).then(|| (night.night, night.night_active)),
            profile: profile.join().ok().flatten(),
            profiles: profiles.join().unwrap_or_default(),
            battery,
        }
    })
}

/// The screen's brightness in percent, if it has a backlight.
pub fn brightness() -> Option<u32> {
    std::fs::read_dir("/sys/class/backlight").ok()?.next()?.ok()?;
    osd::parse_brightness(&run::output("brightnessctl", &["-m", "-c", "backlight"])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_listed_by_name() {
        let text = "  performance:\n    CpuDriver:\tintel_pstate\n\n* balanced:\n    CpuDriver:\tintel_pstate\n\n  power-saver:\n    CpuDriver:\tintel_pstate\n";
        assert_eq!(parse_profiles(text), ["performance", "balanced", "power-saver"]);
        assert!(parse_profiles("").is_empty());
    }

    #[test]
    fn the_power_mode_cycles_through_what_exists() {
        let all: Vec<String> = ["performance", "balanced", "power-saver"].map(String::from).to_vec();
        assert_eq!(next_profile("power-saver", &all).as_deref(), Some("balanced"));
        assert_eq!(next_profile("balanced", &all).as_deref(), Some("performance"));
        assert_eq!(next_profile("performance", &all).as_deref(), Some("power-saver"));
        // Without a performance mode it goes back to the start.
        let two: Vec<String> = ["balanced", "power-saver"].map(String::from).to_vec();
        assert_eq!(next_profile("balanced", &two).as_deref(), Some("power-saver"));
        assert_eq!(next_profile("power-saver", &two).as_deref(), Some("balanced"));
        assert_eq!(next_profile("balanced", &[]), None);
        // An unknown current mode starts at the first.
        assert_eq!(next_profile("mystery", &all).as_deref(), Some("power-saver"));
    }

    #[test]
    fn night_light_words() {
        let mut r = Readings::default();
        assert_eq!(r.night_text(), "Not available");
        r.night = Some(("scheduled".into(), true));
        assert_eq!(r.night_text(), "Scheduled, on now");
        r.night = Some(("off".into(), false));
        assert_eq!(r.night_text(), "Off");
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;

    const CHARGING: &str = "POWER_SUPPLY_NAME=BAT0\nPOWER_SUPPLY_TYPE=Battery\nPOWER_SUPPLY_STATUS=Charging\n\
POWER_SUPPLY_VOLTAGE_NOW=13353000\nPOWER_SUPPLY_CURRENT_NOW=1280000\nPOWER_SUPPLY_CHARGE_FULL_DESIGN=7537000\n\
POWER_SUPPLY_CHARGE_FULL=7437000\nPOWER_SUPPLY_CHARGE_NOW=7192000\nPOWER_SUPPLY_CAPACITY=97\n";

    #[test]
    fn charge_batteries_give_time_health_and_watts() {
        let b = parse_battery(CHARGING).unwrap();
        assert_eq!(b.level, 97);
        assert_eq!(b.status, "Charging");
        // (7437000 - 7192000) / 1280000 h = 11.5 min
        assert_eq!(b.minutes, Some(11));
        assert_eq!(b.health, Some(99));
        assert_eq!(b.watts, Some(17.1));
    }

    #[test]
    fn energy_batteries_too_and_mice_are_skipped() {
        let text = "POWER_SUPPLY_TYPE=Battery\nPOWER_SUPPLY_STATUS=Discharging\nPOWER_SUPPLY_ENERGY_NOW=30000000\n\
POWER_SUPPLY_ENERGY_FULL=50000000\nPOWER_SUPPLY_ENERGY_FULL_DESIGN=60000000\nPOWER_SUPPLY_POWER_NOW=10000000\nPOWER_SUPPLY_CAPACITY=60\n";
        let b = parse_battery(text).unwrap();
        assert_eq!(b.minutes, Some(180));
        assert_eq!(b.health, Some(83));
        assert_eq!(b.watts, Some(10.0));
        assert!(parse_battery(&format!("{text}POWER_SUPPLY_SCOPE=Device\n")).is_none());
        assert!(parse_battery("POWER_SUPPLY_TYPE=Mains\n").is_none());
        // No rate: no time, but the level still shows.
        let idle = parse_battery("POWER_SUPPLY_TYPE=Battery\nPOWER_SUPPLY_STATUS=Full\nPOWER_SUPPLY_CAPACITY=100\n").unwrap();
        assert_eq!((idle.level, idle.minutes), (100, None));
        assert_eq!(duration_text(125), "2 h 05 min");
        assert_eq!(duration_text(45), "45 min");
    }
}
