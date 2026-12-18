//! Running commands and reading the state of the computer: sound, Wi-Fi, Bluetooth, the
//! battery, the time of day and its wallpaper. No toolkit; some of it is slow, so callers run it
//! off their interface thread.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What a command printed, if it ran and succeeded.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    let result = Command::new(program).args(args).stderr(Stdio::null()).output().ok()?;
    result.status.success().then(|| String::from_utf8_lossy(&result.stdout).into_owned())
}

/// Formats the current date and time in an IANA zone without changing this process's time zone.
/// The caller passes a zone chosen from timedatectl's list; the checks also protect old or edited
/// settings files before the value reaches the child process environment.
pub fn time_in_zone(zone: &str, clock_24h: bool) -> Option<String> {
    if zone.is_empty()
        || zone.len() > 128
        || !zone.chars().all(|c| c.is_ascii_alphanumeric() || "_+-./".contains(c))
        || zone.split('/').any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    let root = Path::new("/usr/share/zoneinfo");
    let root = root.canonicalize().ok()?;
    let file = root.join(zone).canonicalize().ok()?;
    if !file.starts_with(root) || !file.is_file() {
        return None;
    }
    let format = if clock_24h { "+%a, %b %-d · %H:%M" } else { "+%a, %b %-d · %-I:%M %p" };
    let result = Command::new("date").env("TZ", zone).arg(format).stderr(Stdio::null()).output().ok()?;
    result.status.success().then(|| String::from_utf8_lossy(&result.stdout).trim().to_string())
}

/// Whether Wi-Fi is on, from NetworkManager. `None` when NetworkManager is not running or the
/// computer has no Wi-Fi hardware (a desktop on a cable, a virtual machine), so callers can say
/// "Not available" instead of showing a switch that does nothing.
pub fn wifi() -> Option<bool> {
    parse_wifi(&output("timeout", &["2", "nmcli", "-t", "-f", "WIFI-HW,WIFI", "radio"])?)
}

/// Reads `nmcli -t -f WIFI-HW,WIFI radio`, such as `enabled:enabled` or `missing:enabled`.
/// A hardware switch that is off (`disabled`) counts as Wi-Fi being off.
pub fn parse_wifi(text: &str) -> Option<bool> {
    let (hardware, radio) = text.trim().split_once(':')?;
    (hardware != "missing").then(|| hardware == "enabled" && radio == "enabled")
}

/// Run something and do not wait for it.
/// End the program from a thread other than the interface's. Not `exit`: that runs the
/// toolkit's clean-up on this thread, and Qt aborts.
pub fn leave(code: i32) -> ! {
    // SAFETY: _exit ends the process at once; nothing runs after it.
    unsafe { libc::_exit(code) }
}

pub fn start(program: &str, args: &[&str]) {
    match Command::new(program).args(args).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("could not start {program}: {e}"),
    }
}

/// Reads `wpctl get-volume` output such as "Volume: 0.40 [MUTED]": percent and muted.
pub fn parse_volume(text: &str) -> Option<(u32, bool)> {
    let level: f64 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(((level * 100.0).round() as u32, text.contains("[MUTED]")))
}

pub fn volume() -> Option<(u32, bool)> {
    output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).and_then(|t| parse_volume(&t))
}

/// From `pactl list sinks` (or sources): each device's name and description. Names stay the
/// same from one start to the next, unlike the numbers `wpctl status` shows.
pub fn parse_sound_devices(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut name = None;
    for line in text.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("Name: ") {
            name = Some(value.to_string());
        } else if let (Some(value), true) = (line.strip_prefix("Description: "), name.is_some()) {
            let name = name.take().unwrap_or_default();
            // A ".monitor" source only repeats what an output plays.
            if !name.ends_with(".monitor") {
                found.push((name, value.to_string()));
            }
        }
    }
    found
}

/// The sound outputs (name, description) and the name of the one in use.
pub fn sound_outputs() -> (Vec<(String, String)>, String) {
    let all = output("env", &["LC_ALL=C", "timeout", "5", "pactl", "list", "sinks"])
        .map(|t| parse_sound_devices(&t))
        .unwrap_or_default();
    let current = output("timeout", &["5", "pactl", "get-default-sink"]).unwrap_or_default().trim().to_string();
    (all, current)
}

/// Sends sound to another output from now on. Programs that are playing follow it.
pub fn set_sound_output(name: &str) -> bool {
    if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
        return false;
    }
    output("pactl", &["set-default-sink", "--", name]).is_some()
}

pub const WALLPAPERS: &str = "/usr/share/backgrounds/valkyrieos";

/// The parts of the day the "dynamic" wallpaper changes at: name, first hour, last hour, picture.
/// The night wraps round midnight, so it is listed from 21 and also covers 0 to 4.
pub const DAY_PARTS: [(&str, i32, i32, &str); 4] = [
    ("Morning", 5, 8, "midnight-pine.jpg"),
    ("Day", 9, 16, "glacier-peaks.jpg"),
    ("Evening", 17, 20, "obsidian-waves.jpg"),
    ("Night", 21, 4, "fjord-aurora.jpg"),
];

/// The part of the day an hour (0 to 23) falls in.
pub fn day_part(hour: i32) -> usize {
    DAY_PARTS
        .iter()
        .position(|&(_, first, last, _)| if first <= last { (first..=last).contains(&hour) } else { hour >= first || hour <= last })
        .unwrap_or(1)
}

/// The time-of-day wallpaper for the "dynamic" setting.
pub fn wallpaper_for_hour(hour: i32) -> (&'static str, PathBuf) {
    let (part, _, _, file) = DAY_PARTS[day_part(hour)];
    (part, Path::new(WALLPAPERS).join(file))
}

/// The hour of the local time, 0 to 23.
pub fn current_hour() -> i32 {
    local_time().map(|t| t.tm_hour).unwrap_or(12)
}

/// The local time from the C library, which reads the time zone the same way GLib does.
pub fn local_time() -> Option<libc::tm> {
    // SAFETY: time() with a null pointer only returns the time; localtime_r writes only into
    // the tm it is given, and the tm is plain data for which all zeroes is a valid value.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&now, &mut tm).is_null()).then_some(tm)
    }
}

/// The first battery that powers the computer (not a mouse's): percent and whether it charges.
pub fn battery() -> Option<(u32, bool)> {
    fs::read_dir("/sys/class/power_supply").ok()?.flatten().find_map(|entry| {
        let read = |file| fs::read_to_string(entry.path().join(file)).ok();
        if read("type")?.trim() != "Battery" || read("scope").is_some_and(|s| s.trim() == "Device") {
            return None;
        }
        let percent = read("capacity")?.trim().parse().ok()?;
        Some((percent, read("status")?.trim() == "Charging"))
    })
}

/// The connection in use, as the taskbar shows it.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Link {
    /// "wired", "wifi", or "" with none.
    pub kind: &'static str,
    /// The network's (or cable connection's) name.
    pub name: String,
    /// Wi-Fi signal, 0 to 100.
    pub signal: u32,
    /// Still connecting (getting an address, asking for a password...).
    pub connecting: bool,
    /// "online", "portal" (a sign-in page first), "limited"/"offline" (no internet), or "" when
    /// NetworkManager does not know.
    pub internet: &'static str,
}

/// Splits one line of `nmcli -t` output, where a `:` inside a value is written `\:`.
fn nmcli_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => fields.last_mut().unwrap().extend(chars.next()),
            ':' => fields.push(String::new()),
            c => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

/// Reads `nmcli -t -f TYPE,STATE,CONNECTION device`: a cable first, then Wi-Fi; connected before
/// connecting.
pub fn parse_link(devices: &str) -> Link {
    let mut best: Option<(u8, Link)> = None;
    for line in devices.lines() {
        let fields = nmcli_fields(line);
        let [kind, state, name] = [0, 1, 2].map(|i| fields.get(i).cloned().unwrap_or_default());
        let kind = match kind.as_str() {
            "ethernet" => "wired",
            "wifi" => "wifi",
            _ => continue,
        };
        let connecting = state.starts_with("connecting");
        if !(state == "connected" || connecting) {
            continue;
        }
        let rank = u8::from(!connecting) * 2 + u8::from(kind == "wired");
        if best.as_ref().is_none_or(|(r, _)| rank > *r) {
            best = Some((rank, Link { kind, name, connecting, ..Link::default() }));
        }
    }
    best.map(|(_, link)| link).unwrap_or_default()
}

/// The connection in use, its Wi-Fi signal and whether it reaches the internet.
pub fn network() -> Link {
    let mut link = output("timeout", &["2", "nmcli", "-t", "-f", "TYPE,STATE,CONNECTION", "device"]).map(|t| parse_link(&t)).unwrap_or_default();
    if link.kind == "wifi" {
        // The network in use is marked "*"; --rescan no keeps this from starting a scan.
        link.signal = output("timeout", &["2", "nmcli", "-t", "-f", "IN-USE,SIGNAL", "device", "wifi", "list", "--rescan", "no"])
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("*:").and_then(|s| s.trim().parse().ok())))
            .unwrap_or(0);
    }
    if !link.kind.is_empty() {
        use crate::connectivity::State;
        link.internet = match crate::connectivity::now().map(|(state, ..)| state) {
            Some(State::Online) => "online",
            Some(State::Portal) => "portal",
            Some(State::Limited) => "limited",
            Some(State::Offline) => "offline",
            _ => "",
        };
    }
    link
}

/// Whether the computer runs from the mains (a charger is plugged in and working).
pub fn plugged_in() -> bool {
    fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().any(|entry| {
        let read = |file| fs::read_to_string(entry.path().join(file)).unwrap_or_default();
        read("type").trim() == "Mains" && read("online").trim() == "1"
    })
}

/// Whether Bluetooth is on; `None` with no Bluetooth hardware or service.
pub fn bluetooth() -> Option<bool> {
    output("timeout", &["2", "bluetoothctl", "show"])
        .filter(|t| t.contains("Powered:"))
        .map(|t| t.contains("Powered: yes"))
}

/// What the taskbar's system icons show.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Status {
    /// Percent and muted.
    pub volume: Option<(u32, bool)>,
    pub bluetooth: Option<bool>,
    pub wifi: Option<bool>,
    /// Percent and charging.
    pub battery: Option<(u32, bool)>,
    /// On the mains: with a battery that is full the taskbar shows it in green.
    pub plugged: bool,
    pub network: Link,
}

/// Read all of `Status`. Slow (it runs commands): call it off the interface thread.
pub fn status() -> Status {
    Status { volume: volume(), bluetooth: bluetooth(), wifi: wifi(), battery: battery(), plugged: plugged_in(), network: network() }
}

/// A notification, through `notify-send`.
pub fn notify(title: &str, text: &str) {
    start("notify-send", &[title, text]);
}

/// A notification for something that has already made its own sound.
pub fn notify_quietly(title: &str, text: &str) {
    start("notify-send", &["--category=valkyrie.quiet", title, text]);
}

/// Run a shell script in a terminal so the person can read it and answer prompts, and wait for
/// it: call this off the interface thread. Values go in `args` (read them as "$1", "$2"), never
/// into the script text. Whether the script succeeded.
pub fn in_terminal(title: &str, script: &str, args: &[&str]) -> bool {
    static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // The terminal does not pass on how the script ended, so the script writes it down.
    let result = crate::dirs::runtime().join(format!("valkyrie-terminal-{}-{number}", std::process::id()));
    let _ = fs::remove_file(&result);
    let started = Command::new("valkyrie-terminal")
        .args(["--", "bash", "-c", &terminal_script(script), "valkyrie"])
        .arg(&result)
        .arg(title)
        .args(args)
        .spawn();
    match started {
        Ok(mut child) => {
            let _ = child.wait();
            let succeeded = fs::read_to_string(&result).is_ok_and(|status| status.trim() == "0");
            let _ = fs::remove_file(&result);
            succeeded
        }
        Err(e) => {
            eprintln!("could not open a terminal: {e}");
            false
        }
    }
}

/// `script` with the window named and the outcome reported. Its first two arguments are
/// where to write the outcome and the name; `script` sees the ones after them.
pub fn terminal_script(script: &str) -> String {
    // In a subshell, so a script that calls `exit` still gets reported. The sound says how
    // it went as soon as it is over, in case the person has looked away.
    format!(
        "result=$1\nprintf '\\033]0;%s\\007' \"$2\"\nshift 2\n(\n{script}\n)\nstatus=$?\n\
         echo $status > \"$result\"\n\
         if [ $status -eq 0 ]; then done=complete; else done=dialog-error; fi\n\
         valkyrie-sounds play $done >/dev/null 2>&1 &\n\
         echo\nread -rp 'Press Enter to close this window. ' _\nexit $status"
    )
}

/// Run something that needs administrator rights, and wait: call this off the interface thread.
/// Where `sudo` asks no password it just happens; otherwise a terminal opens to ask for it.
pub fn as_admin(title: &str, program: &str, args: &[&str]) -> bool {
    let silent = Command::new("sudo")
        .args(["-n", "--", program])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if silent {
        return true;
    }
    let words: Vec<&str> = std::iter::once(program).chain(args.iter().copied()).collect();
    in_terminal(title, "sudo -- \"$@\"", &words)
}

/// A disk the person would recognise.
pub struct Drive {
    pub name: String,
    pub mount: PathBuf,
    pub size: u64,
    pub used: f64,
}

/// Size and free space of the filesystem at `path`.
fn space(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs is plain old data; a zeroed one is valid.
    let mut info: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid C string and a buffer of the right type.
    if unsafe { libc::statvfs(name.as_ptr(), &mut info) } != 0 {
        return None;
    }
    let block = info.f_frsize as u64;
    Some((info.f_blocks as u64 * block, info.f_bavail as u64 * block))
}

/// Real disks only: the root filesystem plus anything mounted from a block device.
pub fn drives() -> Vec<Drive> {
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut found = Vec::new();
    for mount in unique_mounts(&mounts) {
        let Some((size, free)) = space(&mount).filter(|(size, _)| *size > 0) else { continue };
        let used = 1.0 - free as f64 / size as f64;
        let name = if mount == Path::new("/") {
            "ValkyrieOS".to_string()
        } else {
            mount.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        };
        found.push(Drive { name, mount, size, used: used.clamp(0.0, 1.0) });
    }
    found
}

/// The places to list from /proc/mounts: "/" first, then one per device. A device mounted in
/// several places (btrfs puts /home, /var/log, /.snapshots... on the root partition) counts once,
/// at the first place: the root device is noted from its "/" line, so its other mounts are skipped.
fn unique_mounts(mounts: &str) -> Vec<PathBuf> {
    let mut seen_mounts = std::collections::HashSet::new();
    let mut seen_devices = std::collections::HashSet::new();
    let mut out = vec![PathBuf::from("/")];
    seen_mounts.insert(PathBuf::from("/"));
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        let (Some(device), Some(mount)) = (fields.next(), fields.next()) else { continue };
        if !device.starts_with("/dev/") || device.starts_with("/dev/loop") || mount.starts_with("/boot") {
            continue;
        }
        let mount = PathBuf::from(mount.replace("\\040", " "));
        let new_device = seen_devices.insert(device.to_string());
        if seen_mounts.insert(mount.clone()) && new_device {
            out.push(mount);
        }
    }
    out
}

/// Whether a program is installed, looking in $PATH.
pub fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

/// "1.5 GB", the way people read disk sizes (powers of 1000, as GLib and Files show them).
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// The person's own wallpapers go here.
pub fn own_wallpapers() -> PathBuf {
    crate::dirs::user_dir("PICTURES").unwrap_or_else(|| crate::dirs::home().join("Pictures")).join("Wallpapers")
}

/// The wallpapers that ship with the system, then the person's own from ~/Pictures/Wallpapers.
pub fn wallpapers() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for directory in [PathBuf::from(WALLPAPERS), own_wallpapers()] {
        let mut found: Vec<PathBuf> = fs::read_dir(directory)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|x| e.eq_ignore_ascii_case(x)))
            })
            .collect();
        found.sort();
        all.extend(found);
    }
    all
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_connection_in_use() {
        let wifi = parse_link("wifi:connected:Example’s phone\ntun:connected (externally):tailscale0\nloopback:connected (externally):lo\n");
        assert_eq!((wifi.kind, wifi.name.as_str(), wifi.connecting), ("wifi", "Example’s phone", false));
        let both = parse_link("wifi:connected:Home\nethernet:connected:Wired connection 1\n");
        assert_eq!((both.kind, both.name.as_str()), ("wired", "Wired connection 1"));
        let joining = parse_link("ethernet:unavailable:\nwifi:connecting (getting IP configuration):Caf\\:e\n");
        assert_eq!((joining.kind, joining.name.as_str(), joining.connecting), ("wifi", "Caf:e", true));
        assert_eq!(parse_link("wifi:disconnected:\nethernet:unavailable:\n").kind, "");
    }

    use super::*;

    #[test]
    fn a_terminal_script_reports_how_it_ended() {
        let file = std::env::temp_dir().join(format!("valkyrie-terminal-test-{}", std::process::id()));
        for (script, expected) in [("test \"$1\" = yay", "0"), ("exit 7", "7")] {
            let _ = Command::new("bash")
                .args(["-c", &terminal_script(script), "valkyrie"])
                .arg(&file)
                .args(["A title", "yay"])
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap().trim(), expected);
        }
        let _ = fs::remove_file(file);
    }

    #[test]
    fn sizes_and_the_root_disk() {
        assert_eq!(size_text(999), "999 bytes");
        assert_eq!(size_text(1_500_000_000), "1.5 GB");
        assert!(drives().iter().any(|d| d.mount == Path::new("/") && d.size > 0));
    }

    #[test]
    fn other_time_zones_are_formatted_without_accepting_paths() {
        assert!(time_in_zone("UTC", true).is_some_and(|text| text.contains(" · ")));
        assert!(time_in_zone("UTC", false).is_some_and(|text| text.contains(" · ")));
        for invalid in ["", "../etc/passwd", "/etc/localtime", "America/../../etc", "UTC\nTZ=bad"] {
            assert!(time_in_zone(invalid, true).is_none(), "accepted {invalid:?}");
        }
    }
}

#[cfg(test)]
mod drive_list_tests {
    use super::unique_mounts;
    use std::path::PathBuf;

    #[test]
    fn btrfs_subvolumes_of_the_root_disk_are_not_listed_again() {
        let mounts = "/dev/nvme1n1p2 / btrfs rw 0 0\n/dev/nvme0n1p1 /mnt/Storage ext4 rw 0 0\n\
                      /dev/nvme1n1p2 /var/cache btrfs rw 0 0\n/dev/nvme1n1p2 /.snapshots btrfs rw 0 0\n\
                      /dev/nvme1n1p2 /home btrfs rw 0 0\n/dev/nvme1n1p1 /boot vfat rw 0 0\n\
                      /dev/sdb1 /run/media/u/My\\040Stick vfat rw 0 0\n";
        let want: Vec<PathBuf> = ["/", "/mnt/Storage", "/run/media/u/My Stick"].iter().map(PathBuf::from).collect();
        assert_eq!(unique_mounts(mounts), want);
    }
}
