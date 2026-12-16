//! Settings > About: the logo, then what software and hardware this computer runs.

use std::{fs, path::Path, process::Command};

use serde_json::{json, Value};
use valkyrie_core::{dirs, i18n::tr};

use super::{
    system_pages::plain,
    ui::{background, notify, refresh, refresh_page, Ui},
};

unsafe extern "C" {
    /// Qt's version, as "6.10.1".
    fn qVersion() -> *const std::ffi::c_char;
}

fn qt_version() -> String {
    // SAFETY: qVersion returns a pointer to a static, NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(qVersion()) }.to_string_lossy().into_owned()
}

/// The value after `key` on the first line that starts with it, without quotes.
fn field(text: &str, key: &str, separator: char) -> Option<String> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(separator)?;
        (name.trim() == key).then(|| value.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty())
    })
}

fn read(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn valid_hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && label.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn uptime(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3_600 % 24, seconds / 60 % 60);
    if days > 0 {
        format!("{days} d {hours} h {minutes} min")
    } else if hours > 0 {
        format!("{hours} h {minutes} min")
    } else {
        format!("{minutes} min")
    }
}

/// "22 × Intel® Core™ Ultra 7 155H" from `/proc/cpuinfo`.
fn processors(cpuinfo: &str) -> Option<String> {
    let count = cpuinfo.lines().filter(|l| l.split(':').next().is_some_and(|k| k.trim() == "processor")).count();
    let model = field(cpuinfo, "model name", ':')?.replace("(R)", "®").replace("(TM)", "™").replace("(tm)", "™");
    let model = model.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!("{} × {model}", count.max(1)))
}

fn gib(bytes: u64) -> String {
    let value = bytes as f64 / 1_073_741_824.0;
    if (value - value.round()).abs() < 0.05 {
        format!("{value:.0} GiB")
    } else {
        format!("{value:.1} GiB")
    }
}

/// The memory fitted, added up from the firmware's list that udev passes on.
fn fitted(properties: &str) -> Option<u64> {
    let total: u64 = properties
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let slot = key.strip_prefix("MEMORY_DEVICE_")?.strip_suffix("_SIZE")?;
            slot.parse::<u32>().ok()?;
            value.parse::<u64>().ok()
        })
        .sum();
    (total > 0).then_some(total)
}

fn memory(meminfo: &str, hardware: &str) -> Option<String> {
    let usable = field(meminfo, "MemTotal", ':')?.split_whitespace().next()?.parse::<u64>().ok()? * 1024;
    Some(match fitted(hardware) {
        Some(all) if all >= usable => format!("{} of RAM ({} usable)", gib(all), gib(usable)),
        _ => format!("{} usable", gib(usable)),
    })
}

/// A graphics card's name from udev's hardware database.
fn card_name(properties: &str, driver: &str) -> String {
    let vendor = field(properties, "ID_VENDOR_FROM_DATABASE", '=').unwrap_or_default();
    let vendor = if vendor.contains("AMD") {
        "AMD".to_string()
    } else {
        vendor.replace(" Corporation", "").replace(", Inc.", "")
    };
    let Some(model) = field(properties, "ID_MODEL_FROM_DATABASE", '=') else {
        return format!("{vendor} graphics ({driver})").trim_start().to_string();
    };
    // Entries read "Code name [Name people know]".
    let known = model.split_once('[').and_then(|(_, rest)| rest.rsplit_once(']')).map_or(model.as_str(), |k| k.0);
    if known.to_lowercase().starts_with(&vendor.to_lowercase()) {
        known.to_string()
    } else {
        format!("{vendor} {known}")
    }
}

fn cards() -> Vec<String> {
    let mut paths: Vec<_> = fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|e| e.path().join("device"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let driver = field(&fs::read_to_string(path.join("uevent")).ok()?, "DRIVER", '=')?;
            let properties = plain("udevadm", &["info", "-q", "property", "-p", path.to_str()?]).unwrap_or_default();
            Some(card_name(&properties, &driver))
        })
        .collect()
}

/// Software and hardware as (label, value) lists.
type Facts = Vec<(String, String)>;

fn software(release: &str) -> Facts {
    let odin = fs::read_to_string(dirs::runtime().join("odin-version")).ok();
    let up = read("/proc/uptime").and_then(|v| v.split('.').next()?.parse().ok()).map(uptime);
    let platform = std::env::var("XDG_SESSION_TYPE").ok().map(|kind| {
        if kind == "wayland" { "Wayland".to_string() } else { kind }
    });
    let kernel = read("/proc/sys/kernel/osrelease").map(|k| format!("{k} ({}-bit)", usize::BITS));
    [
        ("Valkyrie Shell Version", Some(env!("CARGO_PKG_VERSION").to_string())),
        ("Odin Compositor Version", odin.map(|v| v.trim().to_string())),
        ("Qt Version", Some(qt_version())),
        ("Kernel Version", kernel),
        ("Graphics Platform", platform),
        ("Based On", field(release, "ID_LIKE", '=').map(|v| if v == "arch" { "Arch Linux".to_string() } else { v })),
        ("Computer Name", read("/proc/sys/kernel/hostname")),
        ("Running For", up),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some((label.to_string(), value?)))
    .collect()
}

fn hardware() -> Facts {
    let mut facts = Facts::new();
    let mut add = |label: &str, value: Option<String>| {
        if let Some(value) = value {
            facts.push((label.to_string(), value));
        }
    };
    add("Processors", read("/proc/cpuinfo").and_then(|t| processors(&t)));
    let dmi = plain("udevadm", &["info", "-q", "property", "-p", "/sys/devices/virtual/dmi/id"]).unwrap_or_default();
    add("Memory", read("/proc/meminfo").and_then(|t| memory(&t, &dmi)));
    let cards = cards();
    for (index, card) in cards.iter().enumerate() {
        let label = if cards.len() > 1 { format!("Graphics Processor {}", index + 1) } else { "Graphics Processor".into() };
        add(&label, Some(card.clone()));
    }
    add("Manufacturer", read("/sys/class/dmi/id/sys_vendor"));
    add("Product Name", read("/sys/class/dmi/id/product_name"));
    facts
}

/// The serial number is only readable with administrator rights.
fn serial() -> Option<String> {
    const FILE: &str = "/sys/class/dmi/id/product_serial";
    let run = |program: &str, args: &[&str]| {
        let result = Command::new(program).args(args).output().ok()?;
        let text = String::from_utf8_lossy(&result.stdout).trim().to_string();
        result.status.success().then_some(text)
    };
    run("sudo", &["-n", "cat", FILE]).or_else(|| run("pkexec", &["cat", FILE]))
}

#[derive(Clone, PartialEq)]
enum Serial {
    Hidden,
    Asking,
    Found(String),
}

thread_local! {
    static SERIAL: std::cell::RefCell<Serial> = const { std::cell::RefCell::new(Serial::Hidden) };
}

fn shown(facts: &Facts) -> Vec<Value> {
    facts.iter().map(|(label, value)| json!({ "label": tr(label), "value": value })).collect()
}

pub fn build(page: &mut Ui) {
    let release = read("/etc/os-release").unwrap_or_default();
    let name = field(&release, "PRETTY_NAME", '=').unwrap_or_else(|| "ValkyrieOS".to_string());
    let software = software(&release);
    let hardware = hardware();
    // The serial number stays out of what is copied, since this gets pasted into bug reports.
    let all: String = std::iter::once((String::new(), name.clone()))
        .chain(software.clone())
        .chain(hardware.clone())
        .map(|(label, value)| if label.is_empty() { format!("{value}\n") } else { format!("{label}: {value}\n") })
        .collect();
    let number = Path::new("/sys/class/dmi/id/product_serial").exists().then(|| match SERIAL.with(|s| s.borrow().clone()) {
        Serial::Hidden => json!({ "asking": false }),
        Serial::Asking => json!({ "asking": true }),
        Serial::Found(number) => json!({ "number": if number.is_empty() { tr("None recorded") } else { number } }),
    });
    let data = json!({
        "name": name,
        "hostname": read("/proc/sys/kernel/hostname").unwrap_or_default(),
        "link": field(&release, "HOME_URL", '='),
        "software": shown(&software),
        "hardware": shown(&hardware),
        "serial": number,
        "copy": all,
    });
    page.special("about", data, |v| {
        if let Some(name) = v.get("hostname").and_then(Value::as_str) {
            let name = name.trim().to_string();
            if !valid_hostname(&name) {
                return notify("Computer name", "Use letters and numbers, with internal hyphens; periods may separate name parts.");
            }
            background(
                move || {
                    Command::new("pkexec")
                        .args(["hostnamectl", "set-hostname", &name])
                        .status()
                        .is_ok_and(|status| status.success())
                },
                |worked| {
                    if worked {
                        refresh_page("about");
                    } else {
                        notify("Computer name", "The computer name was not changed.");
                    }
                },
            );
            return;
        }
        if v.as_str() != Some("serial") || SERIAL.with(|s| *s.borrow() != Serial::Hidden) {
            return;
        }
        SERIAL.with(|s| *s.borrow_mut() = Serial::Asking);
        refresh();
        background(serial, |found| {
            // Cancelled, or no way to ask: leave the button to try again.
            SERIAL.with(|s| *s.borrow_mut() = found.map_or(Serial::Hidden, Serial::Found));
            refresh();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostnames_use_valid_dns_labels() {
        for name in ["valkyrie", "laptop-1", "work.station", "a", &"a".repeat(63)] {
            assert!(valid_hostname(name), "{name}");
        }
        for name in ["", "-start", "end-", "two..dots", "bad_name", "name with space", &"a".repeat(64)] {
            assert!(!valid_hostname(name), "{name}");
        }
    }

    #[test]
    fn says_it_the_way_people_read_it() {
        let cpu = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) Ultra 7 155H\nprocessor\t: 1\n";
        assert_eq!(processors(cpu).unwrap(), "2 × Intel® Core™ Ultra 7 155H");
        let dmi = "MEMORY_DEVICE_0_SIZE=17179869184\nMEMORY_DEVICE_1_SIZE=17179869184\nMEMORY_ARRAY_NUM_DEVICES=2\n";
        let info = "MemTotal:       32296140 kB\n";
        assert_eq!(memory(info, dmi).unwrap(), "32 GiB of RAM (30.8 GiB usable)");
        assert_eq!(memory(info, "").unwrap(), "30.8 GiB usable");
        let card = "ID_VENDOR_FROM_DATABASE=NVIDIA Corporation\nID_MODEL_FROM_DATABASE=AD107M [GeForce RTX 4060 Max-Q / Mobile]\n";
        assert_eq!(card_name(card, "nvidia"), "NVIDIA GeForce RTX 4060 Max-Q / Mobile");
        let card = "ID_VENDOR_FROM_DATABASE=Intel Corporation\nID_MODEL_FROM_DATABASE=Meteor Lake-P [Intel Arc Graphics]\n";
        assert_eq!(card_name(card, "i915"), "Intel Arc Graphics");
        assert_eq!(card_name("", "virtio_gpu"), "graphics (virtio_gpu)");
        assert_eq!(uptime(90_061), "1 d 1 h 1 min");
    }
}
