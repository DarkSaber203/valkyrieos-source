//! Process and system numbers read from /proc, for the system monitor.
//!
//! The parsing is kept apart from the reading so it can be tested with text.

use std::{collections::HashMap, fs, sync::OnceLock};

/// Memory pages are 4 KiB on the machines this runs on.
const PAGE_KIB: u64 = 4;

pub struct Stat {
    pub name: String,
    pub state: String,
    pub ppid: u32,
    /// Processor time used so far, in clock ticks (user plus system).
    pub ticks: u64,
    pub priority: i64,
    pub nice: i64,
    pub threads: u32,
    pub start_ticks: u64,
}

/// The name and processor time from /proc/PID/stat. The name is in brackets and may hold
/// spaces and brackets of its own, so the last bracket is the end of it.
pub fn parse_stat(text: &str) -> Option<Stat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if close < open {
        return None;
    }
    let name = text[open + 1..close].to_string();
    // Fields begin at field 3 (state) after the command name. Linux procfs field numbers
    // are stable; use named positions here so process details stay consistent.
    let fields: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    Some(Stat {
        name,
        state: fields.first()?.to_string(),
        ppid: fields.get(1)?.parse().ok()?,
        ticks,
        priority: fields.get(15)?.parse().ok()?,
        nice: fields.get(16)?.parse().ok()?,
        threads: fields.get(17)?.parse().ok()?,
        start_ticks: fields.get(19)?.parse().ok()?,
    })
}

/// Resident memory in KiB from /proc/PID/statm.
pub fn parse_rss_kib(text: &str) -> Option<u64> {
    Some(text.split_whitespace().nth(1)?.parse::<u64>().ok()? * PAGE_KIB)
}

/// The owner from /proc/PID/status.
pub fn parse_uid(text: &str) -> Option<u32> {
    text.lines().find_map(|l| l.strip_prefix("Uid:"))?.split_whitespace().next()?.parse().ok()
}

/// Busy-or-not time for the whole machine (first) and then each core, as (total, idle).
pub fn parse_cpus(stat: &str) -> Vec<(u64, u64)> {
    stat.lines()
        .take_while(|l| l.starts_with("cpu"))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            fields.next()?;
            let values: Vec<u64> = fields.take(8).filter_map(|v| v.parse().ok()).collect();
            let idle = values.get(3)? + values.get(4).copied().unwrap_or(0);
            Some((values.iter().sum(), idle))
        })
        .collect()
}

/// How busy, from 0 to 1, between two readings.
pub fn busy(before: (u64, u64), after: (u64, u64)) -> f64 {
    let total = after.0.saturating_sub(before.0);
    if total == 0 {
        return 0.0;
    }
    let idle = after.1.saturating_sub(before.1).min(total);
    (total - idle) as f64 / total as f64
}

#[derive(Debug, Default, PartialEq)]
pub struct Memory {
    pub total_kib: u64,
    pub available_kib: u64,
    pub swap_total_kib: u64,
    pub swap_free_kib: u64,
}

pub fn parse_meminfo(text: &str) -> Option<Memory> {
    let kib = |name: &str| -> u64 {
        text.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let memory = Memory {
        total_kib: kib("MemTotal:"),
        available_kib: kib("MemAvailable:"),
        swap_total_kib: kib("SwapTotal:"),
        swap_free_kib: kib("SwapFree:"),
    };
    (memory.total_kib > 0).then_some(memory)
}

/// Bytes received and sent so far, all interfaces except the loopback one.
pub fn parse_net(text: &str) -> (u64, u64) {
    let mut totals = (0, 0);
    for line in text.lines() {
        let Some((name, numbers)) = line.split_once(':') else { continue };
        if name.trim() == "lo" {
            continue;
        }
        let fields: Vec<u64> = numbers.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if let (Some(rx), Some(tx)) = (fields.first(), fields.get(8)) {
            totals = (totals.0 + rx, totals.1 + tx);
        }
    }
    totals
}

pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub command: String,
    pub ticks: u64,
    pub rss_kib: u64,
    pub uid: u32,
    pub user: String,
    pub state: String,
    pub ppid: u32,
    pub priority: i64,
    pub nice: i64,
    pub threads: u32,
    pub start_ticks: u64,
}

/// Every process that can be read. Ones that end while being read are left out.
pub fn read_processes() -> Vec<Proc> {
    let Ok(dir) = fs::read_dir("/proc") else { return Vec::new() };
    static USERS: OnceLock<HashMap<u32, String>> = OnceLock::new();
    let users = USERS.get_or_init(|| {
        fs::read_to_string("/etc/passwd")
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split(':');
                let name = fields.next()?;
                fields.next()?;
                Some((fields.next()?.parse().ok()?, name.to_string()))
            })
            .collect()
    });
    dir.flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let base = entry.path();
            let stat = parse_stat(&fs::read_to_string(base.join("stat")).ok()?)?;
            let rss_kib = fs::read_to_string(base.join("statm")).ok().and_then(|t| parse_rss_kib(&t)).unwrap_or(0);
            let uid = fs::read_to_string(base.join("status")).ok().and_then(|t| parse_uid(&t)).unwrap_or(0);
            let user = users.get(&uid).cloned().unwrap_or_else(|| uid.to_string());
            let command = fs::read_to_string(base.join("cmdline")).unwrap_or_default().replace('\0', " ").trim().to_string();
            let name = full_name(&stat.name, &command);
            Some(Proc {
                pid,
                name,
                command,
                ticks: stat.ticks,
                rss_kib,
                uid,
                user,
                state: stat.state,
                ppid: stat.ppid,
                priority: stat.priority,
                nice: stat.nice,
                threads: stat.threads,
                start_ticks: stat.start_ticks,
            })
        })
        .collect()
}

/// The kernel keeps only the first 15 letters of a name. When the command line has the whole
/// thing, use that: "valkyrie-monito" becomes "valkyrie-monitor".
pub fn full_name(short: &str, command: &str) -> String {
    if short.len() >= 15 {
        let program = command.split_whitespace().next().unwrap_or("");
        let base = program.rsplit('/').next().unwrap_or("");
        if base.len() > short.len() && base.starts_with(short) {
            return base.to_string();
        }
    }
    short.to_string()
}

pub fn my_uid() -> u32 {
    fs::read_to_string("/proc/self/status").ok().and_then(|t| parse_uid(&t)).unwrap_or(u32::MAX)
}

pub struct Row {
    pub pid: u32,
    pub name: String,
    pub command: String,
    /// Percent of one core, so a busy program on a four-core machine can show up to 400.
    pub cpu: f64,
    pub rss_kib: u64,
    pub mine: bool,
    pub user: String,
    pub state: String,
    pub ppid: u32,
    pub priority: i64,
    pub nice: i64,
    pub threads: u32,
    pub start_ticks: u64,
}

/// Rows for the list. `before` is each process's ticks at the last reading, `total_ticks` how
/// many ticks all cores had between then and now.
pub fn rows(before: &HashMap<u32, u64>, now: &[Proc], total_ticks: u64, cores: usize, uid: u32) -> Vec<Row> {
    now.iter()
        .map(|p| {
            let used = before.get(&p.pid).map_or(0, |b| p.ticks.saturating_sub(*b));
            let cpu = if total_ticks == 0 { 0.0 } else { used as f64 * cores.max(1) as f64 * 100.0 / total_ticks as f64 };
            Row {
                pid: p.pid,
                name: p.name.clone(),
                command: p.command.clone(),
                cpu,
                rss_kib: p.rss_kib,
                mine: p.uid == uid,
                user: p.user.clone(),
                state: p.state.clone(),
                ppid: p.ppid,
                priority: p.priority,
                nice: p.nice,
                threads: p.threads,
                start_ticks: p.start_ticks,
            }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SortBy {
    Name,
    Pid,
    Cpu,
    Memory,
}

pub fn sort_rows(rows: &mut [Row], by: SortBy) {
    match by {
        SortBy::Name => rows.sort_by_key(|r| (r.name.to_lowercase(), r.pid)),
        SortBy::Pid => rows.sort_by_key(|r| r.pid),
        SortBy::Cpu => rows.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss_kib.cmp(&a.rss_kib)).then(a.pid.cmp(&b.pid))),
        SortBy::Memory => rows.sort_by(|a, b| b.rss_kib.cmp(&a.rss_kib).then(a.pid.cmp(&b.pid))),
    }
}

/// "340 KiB", "1.4 MiB", "12 GiB".
pub fn format_kib(kib: u64) -> String {
    let value = kib as f64;
    if value < 1024.0 {
        format!("{kib} KiB")
    } else if value < 1024.0 * 1024.0 {
        format!("{:.1} MiB", value / 1024.0).replace(".0 ", " ")
    } else {
        format!("{:.1} GiB", value / 1_048_576.0)
    }
}

/// A speed such as "12.3 MB/s": network speeds are counted in thousands.
pub fn format_rate(bytes_per_second: f64) -> String {
    if bytes_per_second < 1000.0 {
        format!("{bytes_per_second:.0} B/s")
    } else if bytes_per_second < 1e6 {
        format!("{:.0} kB/s", bytes_per_second / 1e3)
    } else {
        format!("{:.1} MB/s", bytes_per_second / 1e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_an_awkward_name() {
        let line = "4242 (my (odd) app) S 1 4242 4242 0 -1 4194560 100 0 0 0 150 50 0 0 20 0 1 0 12345 1000 200 18446744073709551615";
        let stat = parse_stat(line).unwrap();
        assert_eq!(stat.name, "my (odd) app");
        assert_eq!(stat.ticks, 200);
        assert!(parse_stat("").is_none());
        assert!(parse_stat("1 (short) S 1").is_none());
        assert!(parse_stat("1 )backwards(").is_none());
    }

    #[test]
    fn memory_owner_and_cores() {
        assert_eq!(parse_rss_kib("5000 250 100 1 0 4000 0"), Some(1000));
        assert_eq!(parse_rss_kib("5000"), None);
        assert_eq!(parse_uid("Name:\tfoo\nUid:\t1000\t1000\t1000\t1000\n"), Some(1000));
        assert_eq!(parse_uid("Name:\tfoo\n"), None);
        let stat = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 1 2 3";
        let cpus = parse_cpus(stat);
        assert_eq!(cpus, vec![(1000, 800), (500, 400), (500, 400)]);
        assert_eq!(busy((1000, 800), (2000, 1300)), 0.5);
        assert_eq!(busy((1000, 800), (1000, 800)), 0.0);
        // A counter that went backwards must not panic or exceed 1.
        assert!(busy((2000, 1000), (1000, 900)) <= 1.0);
    }

    #[test]
    fn meminfo_and_network() {
        let text = "MemTotal: 8000000 kB\nMemFree: 1 kB\nMemAvailable: 6000000 kB\nSwapTotal: 2000000 kB\nSwapFree: 1500000 kB\n";
        assert_eq!(
            parse_meminfo(text),
            Some(Memory { total_kib: 8_000_000, available_kib: 6_000_000, swap_total_kib: 2_000_000, swap_free_kib: 1_500_000 })
        );
        assert_eq!(parse_meminfo("nothing"), None);
        let net = "Inter-|   Receive |  Transmit\n face |bytes packets errs drop fifo frame compressed multicast|bytes packets\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: 1000 5 0 0 0 0 0 0 400 3 0 0 0 0 0 0\n wlan0: 200 2 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n";
        assert_eq!(parse_net(net), (1200, 500));
    }

    fn proc(pid: u32, name: &str, ticks: u64, rss: u64, uid: u32) -> Proc {
        Proc {
            pid,
            name: name.into(),
            command: String::new(),
            ticks,
            rss_kib: rss,
            uid,
            user: uid.to_string(),
            state: "S".into(),
            ppid: 1,
            priority: 20,
            nice: 0,
            threads: 1,
            start_ticks: 0,
        }
    }

    #[test]
    fn rows_and_sorting() {
        let before: HashMap<u32, u64> = [(1, 100), (2, 100)].into();
        // Four cores, 400 ticks passed in all. Process 1 used 100 ticks: a whole core, 100%.
        let now = [proc(1, "busy", 200, 10, 1000), proc(2, "Quiet", 100, 5000, 0), proc(3, "new", 50, 1, 1000)];
        let mut found = rows(&before, &now, 400, 4, 1000);
        assert_eq!(found[0].cpu, 100.0);
        assert_eq!(found[1].cpu, 0.0);
        // A process with no earlier reading has no measured use yet.
        assert_eq!(found[2].cpu, 0.0);
        assert!(found[0].mine && !found[1].mine);
        sort_rows(&mut found, SortBy::Cpu);
        assert_eq!(found[0].name, "busy");
        sort_rows(&mut found, SortBy::Memory);
        assert_eq!(found[0].name, "Quiet");
        sort_rows(&mut found, SortBy::Name);
        assert_eq!(found.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["busy", "new", "Quiet"]);
        assert_eq!(rows(&before, &now, 0, 4, 1000)[0].cpu, 0.0);
    }

    #[test]
    fn cut_off_names_are_completed() {
        assert_eq!(full_name("valkyrie-monito", "/usr/bin/valkyrie-monitor --page disks"), "valkyrie-monitor");
        assert_eq!(full_name("bash", "/usr/bin/bash -l"), "bash");
        assert_eq!(full_name("kworker/R-rcu_gp", ""), "kworker/R-rcu_gp");
        // A command line that merely starts alike is not the same program.
        assert_eq!(full_name("valkyrie-monito", "other"), "valkyrie-monito");
    }

    #[test]
    fn sizes_and_speeds_read_well() {
        assert_eq!(format_kib(340), "340 KiB");
        assert_eq!(format_kib(1024), "1 MiB");
        assert_eq!(format_kib(1536), "1.5 MiB");
        assert_eq!(format_kib(12 * 1_048_576), "12.0 GiB");
        assert_eq!(format_rate(12.0), "12 B/s");
        assert_eq!(format_rate(45_000.0), "45 kB/s");
        assert_eq!(format_rate(12_300_000.0), "12.3 MB/s");
    }

    #[test]
    fn this_machine_can_be_read() {
        let found = read_processes();
        assert!(found.iter().any(|p| p.pid == std::process::id()));
        assert!(!parse_cpus(&fs::read_to_string("/proc/stat").unwrap()).is_empty());
        assert!(parse_meminfo(&fs::read_to_string("/proc/meminfo").unwrap()).is_some());
    }
}
