//! Which programs used the battery over the last day: an estimate, as on phones.
//!
//! Linux keeps no such record, so `valkyrie-sounds watch` runs [`log_forever`]: while the battery
//! discharges it looks once a minute at how much CPU (and, where the graphics driver says, GPU)
//! time each program used, and how far the battery's charge fell. [`summary`] then shares each
//! fall out:
//!
//! - The battery's lowest drain of the day (a low percentile) is taken as what the screen and the
//!   idle computer use; that part is "System and screen".
//! - What was used above it goes to the programs by their share of the CPU and GPU time in that
//!   stretch. Other users' programs and the kernel's work count as "System and screen" too.
//!
//! Programs are told apart by walking up from each process to the program that started it: a
//! process group leader (what the taskbar, Files and the launcher start is one), or the last
//! process under Odin, systemd or the session. So a browser's helpers count as the browser, and
//! `cargo` started in a terminal counts as `cargo`.
//!
//! Kept in 5-minute buckets for 24 hours in `~/.local/state/valkyrie/battery-use.json` (0600).

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long a bucket is, and how long the record is kept.
pub const BUCKET: u64 = 5 * 60;
pub const DAY: u64 = 24 * 60 * 60;
/// How many buckets of use are needed before the quietest is taken as the idle drain.
pub const MIN_FOR_IDLE: usize = 6;
/// The key that collects other users' programs and the kernel's work.
pub const SYSTEM: &str = "@system";

/// One process, from `/proc/<pid>/stat`.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub ppid: u32,
    pub pgid: u32,
    /// Its own CPU time, in clock ticks.
    pub own: u64,
    /// Its finished children's CPU time, in clock ticks.
    pub children: u64,
}

/// Read a `/proc/<pid>/stat` line. The name in brackets can hold spaces and brackets itself, so
/// the fields are read after the last `)`.
pub fn parse_stat(text: &str) -> Option<Stat> {
    let rest = &text[text.rfind(')')? + 1..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    Some(Stat {
        ppid: number(1)? as u32,
        pgid: number(2)? as u32,
        own: number(11)? + number(12)?,
        children: number(13)? + number(14)?,
    })
}

/// A process as the sampler sees it.
#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub stat: Stat,
    pub mine: bool,
    /// The program's file name (`firefox`), or its short name when that cannot be read.
    pub name: String,
}

/// Where a process's walk up stops: the computer's and the session's own processes.
fn is_root(process: &Process, session_roots: &[u32]) -> bool {
    process.pid <= 1 || !process.mine || session_roots.contains(&process.pid) || process.name == "systemd"
}

/// CPU seconds per program (by name), and others' under [`SYSTEM`], from one look at the processes.
/// `session_roots` are Odin and the processes above it.
pub fn cpu_by_program(processes: &[Process], session_roots: &[u32], ticks_per_second: f64) -> HashMap<String, f64> {
    let by_pid: HashMap<u32, &Process> = processes.iter().map(|p| (p.pid, p)).collect();
    let mut totals: HashMap<String, f64> = HashMap::new();
    for process in processes {
        if is_root(process, session_roots) {
            // Only its own time: a root's children's time belongs to programs counted while they
            // ran. Odin's own (drawing the screen) shows as Odin; the rest is the system's.
            let key = if process.mine && process.pid > 1 && process.name != "systemd" { process.name.as_str() } else { SYSTEM };
            *totals.entry(key.to_string()).or_default() += process.stat.own as f64 / ticks_per_second;
            continue;
        }
        let mut head = process;
        for _ in 0..64 {
            if head.pid == head.stat.pgid {
                break;
            }
            match by_pid.get(&head.stat.ppid) {
                Some(parent) if !is_root(parent, session_roots) => head = parent,
                _ => break,
            }
        }
        let ticks = process.stat.own + process.stat.children;
        *totals.entry(head.name.clone()).or_default() += ticks as f64 / ticks_per_second;
    }
    totals
}

/// Every process now, from `proc` (normally `/proc`).
pub fn processes(proc: &Path) -> Vec<Process> {
    let me = unsafe { libc::getuid() };
    let mut found = Vec::new();
    for entry in fs::read_dir(proc).into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let dir = entry.path();
        let Some(stat) = fs::read_to_string(dir.join("stat")).ok().as_deref().and_then(parse_stat) else { continue };
        let mine = entry.metadata().is_ok_and(|m| m.uid() == me);
        // The program's file name; its short name when the file is named only by a version
        // ("2.1.346") or cannot be read.
        let name = fs::read_link(dir.join("exe"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().trim_end_matches(" (deleted)").to_string()))
            .filter(|n| n.chars().any(char::is_alphabetic))
            .or_else(|| fs::read_to_string(dir.join("comm")).ok().map(|c| c.trim().to_string()))
            .unwrap_or_default();
        found.push(Process { pid, stat, mine, name });
    }
    found
}

/// GPU seconds per program, where the graphics driver tells (`drm-engine-*` in fdinfo). Each
/// drawing client is counted once, however many files it has open.
pub fn gpu_by_program(proc: &Path, processes: &[Process], cpu_names: &HashMap<u32, String>) -> HashMap<String, f64> {
    let mut seen = std::collections::HashSet::new();
    let mut totals: HashMap<String, f64> = HashMap::new();
    for process in processes.iter().filter(|p| p.mine) {
        let Some(name) = cpu_names.get(&process.pid) else { continue };
        let dir = proc.join(process.pid.to_string());
        for fd in fs::read_dir(dir.join("fd")).into_iter().flatten().flatten() {
            let is_gpu = fs::read_link(fd.path()).is_ok_and(|t| t.starts_with("/dev/dri"));
            if !is_gpu {
                continue;
            }
            let Ok(info) = fs::read_to_string(dir.join("fdinfo").join(fd.file_name())) else { continue };
            let (mut client, mut busy) = (None, 0u64);
            for line in info.lines() {
                let Some((key, value)) = line.split_once(':') else { continue };
                let value = value.trim();
                if key == "drm-client-id" {
                    client = Some(value.to_string());
                } else if key.starts_with("drm-engine-") && !key.starts_with("drm-engine-capacity") {
                    busy += value.trim_end_matches(" ns").trim().parse::<u64>().unwrap_or(0);
                }
            }
            if let Some(client) = client {
                if seen.insert(client) {
                    *totals.entry(name.clone()).or_default() += busy as f64 / 1e9;
                }
            }
        }
    }
    totals
}

/// Which program each process belongs to (for [`gpu_by_program`]).
pub fn program_of_each(processes: &[Process], session_roots: &[u32]) -> HashMap<u32, String> {
    let by_pid: HashMap<u32, &Process> = processes.iter().map(|p| (p.pid, p)).collect();
    let mut out = HashMap::new();
    for process in processes {
        if is_root(process, session_roots) {
            // Odin draws the screen: its GPU time is its own.
            if process.mine && process.pid > 1 && process.name != "systemd" {
                out.insert(process.pid, process.name.clone());
            }
            continue;
        }
        let mut head = process;
        for _ in 0..64 {
            if head.pid == head.stat.pgid {
                break;
            }
            match by_pid.get(&head.stat.ppid) {
                Some(parent) if !is_root(parent, session_roots) => head = parent,
                _ => break,
            }
        }
        out.insert(process.pid, head.name.clone());
    }
    out
}

/// The battery now, from a power-supply folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Charge {
    pub discharging: bool,
    /// What is left and what it holds when full, in the same unit (µWh or µAh).
    pub now: f64,
    pub full: f64,
}

/// The battery that runs the computer, from `power_supply` (normally `/sys/class/power_supply`).
pub fn read_charge(power_supply: &Path) -> Option<Charge> {
    for entry in fs::read_dir(power_supply).ok()?.flatten() {
        let read = |file: &str| fs::read_to_string(entry.path().join(file)).ok().map(|s| s.trim().to_string());
        if read("type").as_deref() != Some("Battery") || read("scope").as_deref() == Some("Device") {
            continue;
        }
        let number = |file: &str| read(file).and_then(|v| v.parse::<f64>().ok());
        let (now, full) = match (number("energy_now"), number("energy_full")) {
            (Some(now), Some(full)) => (now, full),
            _ => (number("charge_now")?, number("charge_full")?),
        };
        if full <= 0.0 {
            continue;
        }
        return Some(Charge { discharging: read("status").as_deref() == Some("Discharging"), now, full });
    }
    None
}

/// One stretch on battery between two falls of the charge.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    /// When it ended, seconds since 1970.
    pub time: u64,
    pub seconds: f64,
    /// How much of a full battery it used (0.01 is 1 %).
    pub used: f64,
    /// CPU and GPU seconds per program.
    pub busy: HashMap<String, f64>,
}

/// Turns looks at the battery and the programs into [`Stretch`]es. Charge readings often move in
/// steps, so the programs' time is added up until the charge falls.
#[derive(Default)]
pub struct Logger {
    open: Option<Open>,
}

struct Open {
    started: u64,
    charge: f64,
    last: HashMap<String, f64>,
    busy: HashMap<String, f64>,
}

impl Logger {
    /// One look. `slept` says the computer was asleep since the last; `totals` are the programs'
    /// CPU and GPU seconds so far.
    pub fn look(&mut self, time: u64, slept: bool, charge: Option<Charge>, totals: HashMap<String, f64>) -> Option<Stretch> {
        let Some(charge) = charge.filter(|c| c.discharging && !slept) else {
            self.open = None;
            return None;
        };
        let Some(open) = &mut self.open else {
            // The first look on battery only sets where counting starts.
            self.open = Some(Open { started: time, charge: charge.now, last: totals, busy: HashMap::new() });
            return None;
        };
        for (name, total) in &totals {
            let before = open.last.get(name).copied().unwrap_or(*total);
            let grew = total - before;
            if grew > 0.0 {
                *open.busy.entry(name.clone()).or_default() += grew;
            }
        }
        open.last = totals;
        if charge.now > open.charge {
            // It went up: something odd (a new battery reading, a charger blip). Start again.
            open.started = time;
            open.charge = charge.now;
            open.busy.clear();
            return None;
        }
        if charge.now == open.charge {
            return None;
        }
        let stretch = Stretch {
            time,
            seconds: time.saturating_sub(open.started) as f64,
            used: (open.charge - charge.now) / charge.full,
            busy: std::mem::take(&mut open.busy),
        };
        open.started = time;
        open.charge = charge.now;
        Some(stretch)
    }
}

/// The record kept on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub buckets: Vec<Bucket>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    /// When it starts, seconds since 1970 (a multiple of [`BUCKET`]).
    pub start: u64,
    pub seconds: f64,
    pub used: f64,
    pub busy: HashMap<String, f64>,
}

impl Record {
    /// Add a stretch to its bucket, and forget what is older than a day.
    pub fn add(&mut self, stretch: &Stretch) {
        let start = stretch.time / BUCKET * BUCKET;
        let at = match self.buckets.iter().position(|b| b.start == start) {
            Some(at) => at,
            None => {
                self.buckets.push(Bucket { start, ..Default::default() });
                self.buckets.len() - 1
            }
        };
        let bucket = &mut self.buckets[at];
        bucket.seconds += stretch.seconds;
        bucket.used += stretch.used;
        for (name, seconds) in &stretch.busy {
            *bucket.busy.entry(name.clone()).or_default() += seconds;
        }
        self.forget_before(stretch.time.saturating_sub(DAY));
    }

    pub fn forget_before(&mut self, time: u64) {
        self.buckets.retain(|b| b.start + BUCKET > time);
        self.buckets.sort_by_key(|b| b.start);
    }
}

pub fn record_file() -> PathBuf {
    crate::dirs::state().join("valkyrie/battery-use.json")
}

pub fn load(file: &Path) -> Record {
    fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Write the record: only its owner can read it, and it is never half written.
pub fn save(file: &Path, record: &Record) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let part = file.with_extension(format!("part{}", std::process::id()));
    {
        let mut out = fs::File::create(&part)?;
        out.set_permissions(fs::Permissions::from_mode(0o600))?;
        out.write_all(serde_json::to_string(record).unwrap_or_default().as_bytes())?;
    }
    fs::rename(part, file)
}

/// The last day on battery, shared out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Seconds on battery, and how much of a full battery was used.
    pub seconds: f64,
    pub used: f64,
    /// Programs by name, most used first, with how much of a full battery each used.
    pub programs: Vec<(String, f64)>,
    /// The screen, the idle computer and everything that is not a program of yours.
    pub system: f64,
}

/// Share the record's use out between the programs (see the module's text).
pub fn summary(record: &Record, now: u64) -> Summary {
    let buckets: Vec<&Bucket> = record.buckets.iter().filter(|b| b.start + BUCKET > now.saturating_sub(DAY) && b.seconds > 0.0).collect();
    let mut rates: Vec<f64> = buckets.iter().filter(|b| b.seconds >= 60.0).map(|b| b.used / b.seconds).collect();
    rates.sort_by(|a, b| a.total_cmp(b));
    // The idle drain: a low percentile, so one odd reading does not set it. Until there is half
    // an hour to compare, there is no telling what idle is, and everything goes by busy time.
    let idle = if rates.len() >= MIN_FOR_IDLE { rates[rates.len() / 10] } else { 0.0 };
    let mut out = Summary::default();
    let mut programs: HashMap<String, f64> = HashMap::new();
    for bucket in buckets {
        out.seconds += bucket.seconds;
        out.used += bucket.used;
        let base = bucket.used.min(idle * bucket.seconds);
        let active = bucket.used - base;
        out.system += base;
        let busy: f64 = bucket.busy.values().sum();
        if busy <= 0.0 {
            out.system += active;
            continue;
        }
        for (name, seconds) in &bucket.busy {
            let share = active * seconds / busy;
            if name == SYSTEM {
                out.system += share;
            } else {
                *programs.entry(name.clone()).or_default() += share;
            }
        }
    }
    out.programs = programs.into_iter().collect();
    out.programs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Odin and the processes above it, whose own time is the desktop's and whose walk up stops there.
fn session_roots(proc: &Path) -> Vec<u32> {
    let mut roots = Vec::new();
    let mut pid = std::os::unix::process::parent_id();
    for _ in 0..32 {
        if pid <= 1 || roots.contains(&pid) {
            break;
        }
        roots.push(pid);
        match fs::read_to_string(proc.join(pid.to_string()).join("stat")).ok().as_deref().and_then(parse_stat) {
            Some(stat) => pid = stat.ppid,
            None => break,
        }
    }
    roots
}

/// Log battery use until `keep_going` says stop. `VALKYRIE_POWER_SUPPLY` and
/// `VALKYRIE_BATTERY_EVERY` (seconds) are for testing with a pretend battery.
pub fn log_forever(keep_going: impl Fn() -> bool) {
    let power_supply = std::env::var_os("VALKYRIE_POWER_SUPPLY").map_or_else(|| PathBuf::from("/sys/class/power_supply"), PathBuf::from);
    let every = std::env::var("VALKYRIE_BATTERY_EVERY")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&s| s >= 1)
        .map_or(Duration::from_secs(60), Duration::from_secs);
    let proc = Path::new("/proc");
    let ticks = match unsafe { libc::sysconf(libc::_SC_CLK_TCK) } {
        t if t > 0 => t as f64,
        _ => 100.0,
    };
    let file = record_file();
    let mut record = load(&file);
    let mut logger = Logger::default();
    let mut last_saved = Instant::now();
    let mut unsaved = false;
    let mut clock = (Instant::now(), up_time());
    while keep_going() {
        std::thread::sleep(every);
        // /proc/uptime goes on while asleep and Instant does not: a gap means it slept.
        let (then, then_up) = clock;
        clock = (Instant::now(), up_time());
        let slept = match (then_up, clock.1) {
            (Some(a), Some(b)) => (b - a) - then.elapsed().as_secs_f64() > 5.0,
            _ => false,
        };
        let charge = read_charge(&power_supply);
        let totals = if charge.is_some_and(|c| c.discharging) {
            let roots = session_roots(proc);
            let all = processes(proc);
            let mut totals = cpu_by_program(&all, &roots, ticks);
            for (name, seconds) in gpu_by_program(proc, &all, &program_of_each(&all, &roots)) {
                *totals.entry(name).or_default() += seconds;
            }
            totals
        } else {
            HashMap::new()
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if let Some(stretch) = logger.look(now, slept, charge, totals) {
            record.add(&stretch);
            unsaved = true;
        }
        if unsaved && (last_saved.elapsed() >= Duration::from_secs(300) || every < Duration::from_secs(60)) {
            if let Err(e) = save(&file, &record) {
                eprintln!("valkyrie-sounds: could not keep the battery record: {e}");
            }
            last_saved = Instant::now();
            unsaved = false;
        }
    }
    if unsaved {
        let _ = save(&file, &record);
    }
}

fn up_time() -> Option<f64> {
    fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(ppid: u32, pgid: u32, own: u64, children: u64) -> Stat {
        Stat { ppid, pgid, own, children }
    }

    #[test]
    fn stat_lines_with_odd_names_are_read() {
        let line = "1234 (Web (Content) x) S 1200 1200 1200 0 -1 4194560 100 0 0 0 250 50 7 3 20 0 30 0 5000 0 0";
        assert_eq!(parse_stat(line), Some(stat(1200, 1200, 300, 10)));
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn processes_count_with_the_program_that_started_them() {
        let p = |pid, ppid, pgid, own, mine, name: &str| Process { pid, stat: stat(ppid, pgid, own, 0), mine, name: name.into() };
        let all = vec![
            p(1, 0, 1, 500, false, "systemd"),
            p(900, 1, 900, 100, true, "bash"),       // the session
            p(1000, 900, 900, 400, true, "odin-wm"), // Odin
            p(1001, 1000, 900, 100, true, "valkyrie-dock"),
            p(2000, 1001, 2000, 300, true, "firefox"), // started from the taskbar: its own group
            p(2001, 2000, 2000, 200, true, "firefox-bin-helper"),
            p(3000, 1, 2900, 50, true, "konsole"),
            p(3001, 3000, 3001, 10, true, "zsh"),
            p(3002, 3001, 3001, 1000, true, "cargo"),
            p(3003, 3000, 2900, 5, true, "konsole-helper"),
            p(4000, 2, 0, 70, false, "kworker"),
        ];
        let totals = cpu_by_program(&all, &[900, 1000], 100.0);
        assert_eq!(totals["firefox"], 5.0);
        assert_eq!(totals["zsh"], 10.1);
        assert_eq!(totals["konsole"], 0.55);
        assert_eq!(totals["valkyrie-dock"], 1.0);
        assert_eq!(totals[SYSTEM], 5.7);
        assert_eq!(totals["odin-wm"], 4.0);
        assert!(!totals.contains_key("cargo"));
    }

    fn charge(now: f64, discharging: bool) -> Option<Charge> {
        Some(Charge { discharging, now, full: 1000.0 })
    }

    fn busy(pairs: &[(&str, f64)]) -> HashMap<String, f64> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn stretches_wait_for_the_charge_to_fall_and_skip_charging_and_sleep() {
        let mut logger = Logger::default();
        assert_eq!(logger.look(0, false, charge(900.0, true), busy(&[("a", 10.0)])), None);
        // The charge has not moved yet: the time is kept.
        assert_eq!(logger.look(60, false, charge(900.0, true), busy(&[("a", 40.0)])), None);
        let s = logger.look(120, false, charge(890.0, true), busy(&[("a", 70.0), ("b", 5.0)])).unwrap();
        assert_eq!((s.time, s.seconds, s.used), (120, 120.0, 0.01));
        assert_eq!(s.busy, busy(&[("a", 60.0)])); // b is new: counted from its next look
        // A program that ended (its total went down) adds nothing.
        let s = logger.look(180, false, charge(880.0, true), busy(&[("a", 20.0), ("b", 6.0)])).unwrap();
        assert_eq!(s.busy, busy(&[("b", 1.0)]));
        // Asleep, or plugged in: nothing, and counting starts again after.
        assert_eq!(logger.look(240, true, charge(870.0, true), busy(&[])), None);
        assert_eq!(logger.look(300, false, charge(860.0, true), busy(&[])), None);
        assert_eq!(logger.look(360, false, charge(861.0, false), busy(&[])), None);
        assert_eq!(logger.look(420, false, charge(861.0, true), busy(&[])), None);
        assert!(logger.look(480, false, charge(851.0, true), busy(&[])).is_some());
    }

    #[test]
    fn idle_drain_goes_to_the_system_and_the_rest_by_busy_time() {
        let bucket = |start, used, pairs: &[(&str, f64)]| Bucket { start, seconds: 300.0, used, busy: busy(pairs) };
        let mut record = Record::default();
        // Ten quiet stretches using 1 % each, then one busy one using 4 %.
        for i in 0..10 {
            record.buckets.push(bucket(i * BUCKET, 0.01, &[("editor", 1.0), (SYSTEM, 1.0)]));
        }
        record.buckets.push(bucket(10 * BUCKET, 0.04, &[("game", 240.0), ("editor", 0.0), (SYSTEM, 60.0)]));
        let s = summary(&record, 11 * BUCKET);
        assert!((s.used - 0.14).abs() < 1e-9);
        assert_eq!(s.seconds, 3300.0);
        // Idle is 1 % per bucket: the quiet ones are all idle; of the busy one's 3 % above idle,
        // the game had 240 of 300 busy seconds.
        let game = s.programs.iter().find(|p| p.0 == "game").unwrap().1;
        assert!((game - 0.024).abs() < 1e-9);
        assert_eq!(s.programs[0].0, "game");
        assert!((s.system - (0.11 + 0.006)).abs() < 1e-9);
        let total: f64 = s.programs.iter().map(|p| p.1).sum::<f64>() + s.system;
        assert!((total - s.used).abs() < 1e-9);
        // With only a few minutes known, all of it goes by busy time.
        let short = Record { buckets: record.buckets[10..].to_vec() };
        let s = summary(&short, 11 * BUCKET);
        assert!((s.programs[0].1 - 0.032).abs() < 1e-9 && (s.system - 0.008).abs() < 1e-9);
    }

    #[test]
    fn the_record_keeps_a_day_in_buckets() {
        let mut record = Record::default();
        let stretch = |time, used| Stretch { time, seconds: 60.0, used, busy: busy(&[("a", 1.0)]) };
        record.add(&stretch(1000, 0.01));
        record.add(&stretch(1100, 0.01));
        assert_eq!(record.buckets.len(), 1);
        assert_eq!(record.buckets[0].busy["a"], 2.0);
        record.add(&stretch(1000 + DAY + BUCKET, 0.01));
        assert_eq!(record.buckets.len(), 1);
        let dir = std::env::temp_dir().join(format!("valkyrie-battery-use-{}", std::process::id()));
        let file = dir.join("battery-use.json");
        save(&file, &record).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(load(&file), record);
        let _ = fs::remove_dir_all(dir);
    }
}
