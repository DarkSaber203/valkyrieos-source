//! System monitor: what the processor, memory, network and disks are doing, and which programs
//! are using them. Select a program and press Delete (or End task) to ask it to stop.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    pin::Pin,
    time::Instant,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Serialize;
use valkyrie_core::{
    i18n::tr,
    procfs::{self, SortBy},
    run,
};

/// Readings kept for each graph: a minute at one a second.
const HISTORY: usize = 60;
/// Maximum number of rows included in each user/system group.
const MOST_ROWS: usize = 120;
/// Programs that must not be ended from here: the session goes with them.
const PROTECTED: [&str; 2] = ["odin-wm", "valkyrie-dock"];

#[derive(Clone, Copy)]
struct ProcessIoSample {
    start_ticks: u64,
    read_bytes: u64,
    write_bytes: u64,
    at: Instant,
}

#[derive(Clone, Copy)]
struct ProcessIoRate {
    start_ticks: u64,
    read_bytes_per_second: f64,
    write_bytes_per_second: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum ProcessSort {
    Name,
    Pid,
    Cpu,
    Memory,
    Read,
    Write,
}

fn sort_process_rows(
    rows: &mut [procfs::Row],
    sort: ProcessSort,
    io_rates: &HashMap<u32, ProcessIoRate>,
) {
    let rate = |row: &procfs::Row| {
        io_rates
            .get(&row.pid)
            .filter(|value| value.start_ticks == row.start_ticks)
            .map(|value| match sort {
                ProcessSort::Read => value.read_bytes_per_second,
                ProcessSort::Write => value.write_bytes_per_second,
                _ => 0.0,
            })
    };
    match sort {
        ProcessSort::Read | ProcessSort::Write => rows.sort_by(|a, b| {
            match (rate(a), rate(b)) {
                (Some(a_rate), Some(b_rate)) => b_rate.total_cmp(&a_rate),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then(b.cpu.total_cmp(&a.cpu))
            .then(a.pid.cmp(&b.pid))
        }),
        ProcessSort::Name => procfs::sort_rows(rows, SortBy::Name),
        ProcessSort::Pid => procfs::sort_rows(rows, SortBy::Pid),
        ProcessSort::Cpu => procfs::sort_rows(rows, SortBy::Cpu),
        ProcessSort::Memory => procfs::sort_rows(rows, SortBy::Memory),
    }
}

fn process_io(pid: u32) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
    let mut read = None;
    let mut written = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key {
            "read_bytes" => read = value.trim().parse().ok(),
            "write_bytes" => written = value.trim().parse().ok(),
            _ => {}
        }
    }
    Some((read?, written?))
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, page)]
        #[qproperty(QString, sort_by)]
        #[qproperty(i32, refresh_interval_ms)]
        #[qproperty(i32, selected_pid)]
        #[qproperty(bool, can_stop)]
        #[qproperty(bool, can_pause)]
        #[qproperty(QString, selected_json)]
        #[qproperty(QString, summary_text)]
        #[qproperty(QString, status_text)]
        #[qproperty(QString, processes_json)]
        #[qproperty(QString, perf_json)]
        #[qproperty(QString, disks_json)]
        type MonitorModel = super::MonitorRust;

        #[qinvokable]
        fn tick(self: Pin<&mut MonitorModel>);

        #[qinvokable]
        fn choose_page(self: Pin<&mut MonitorModel>, name: &QString);

        #[qinvokable]
        fn choose_sort(self: Pin<&mut MonitorModel>, by: &QString);

        #[qinvokable]
        fn update_filter(self: Pin<&mut MonitorModel>, query: &QString, everyone: bool);

        #[qinvokable]
        fn select_pid(self: Pin<&mut MonitorModel>, pid: i32);

        #[qinvokable]
        fn toggle_task(self: Pin<&mut MonitorModel>);

        #[qinvokable]
        fn check_end_process_tree(self: Pin<&mut MonitorModel>) -> QString;

        #[qinvokable]
        fn confirm_end_process_tree(self: Pin<&mut MonitorModel>);

        #[qinvokable]
        fn cycle_update_speed(self: Pin<&mut MonitorModel>);

        #[qinvokable]
        fn end_task(self: Pin<&mut MonitorModel>);

        /// Returns the selected program's name if it may be force-quit, else sets `status_text` and returns "".
        #[qinvokable]
        fn check_force_quit(self: Pin<&mut MonitorModel>) -> QString;

        #[qinvokable]
        fn confirm_force_quit(self: Pin<&mut MonitorModel>);
    }

    impl cxx_qt::Initialize for MonitorModel {}
    impl cxx_qt::Threading for MonitorModel {}
}

#[derive(Serialize)]
struct ProcessRow {
    pid: u32,
    ppid: u32,
    name: String,
    command: String,
    user: String,
    state: String,
    threads: u32,
    priority: i64,
    nice: i64,
    cpu_text: String,
    mem_text: String,
    mem_percent: String,
    io_read_text: String,
    io_write_text: String,
    mine: bool,
}

#[derive(Serialize)]
struct PerfSnapshot {
    cpu_value: String,
    cpu_points: Vec<f64>,
    cores: Vec<f64>,
    cpu_detail: String,
    mem_value: String,
    mem_points: Vec<f64>,
    mem_detail: String,
    mem_available: String,
    swap_detail: String,
    down_value: String,
    down_points: Vec<f64>,
    up_value: String,
    up_points: Vec<f64>,
    disk_read_value: String,
    disk_read_points: Vec<f64>,
    disk_write_value: String,
    disk_write_points: Vec<f64>,
    load_detail: String,
    uptime_text: String,
    gpu_name: String,
    gpu_value: String,
    gpu_points: Vec<f64>,
    gpu_memory: String,
}

#[derive(Serialize)]
struct DiskRow {
    name: String,
    mount: String,
    used: f64,
    full: bool,
    detail: String,
}

pub struct MonitorRust {
    page: QString,
    sort_by: QString,
    refresh_interval_ms: i32,
    selected_pid: i32,
    can_stop: bool,
    can_pause: bool,
    selected_json: QString,
    summary_text: QString,
    status_text: QString,
    processes_json: QString,
    perf_json: QString,
    disks_json: QString,

    query: String,
    everyone: bool,
    sort: ProcessSort,
    rows: Vec<procfs::Row>,
    before: HashMap<u32, u64>,
    before_total: u64,
    io_samples: HashMap<u32, ProcessIoSample>,
    io_rates: HashMap<u32, ProcessIoRate>,
    uid: u32,
    ticks: u32,

    cpu_hist: VecDeque<f64>,
    mem_hist: VecDeque<f64>,
    down_hist: VecDeque<f64>,
    up_hist: VecDeque<f64>,
    disk_read_hist: VecDeque<f64>,
    disk_write_hist: VecDeque<f64>,
    gpu_hist: VecDeque<f64>,
    cpu_value: String,
    cores: Vec<f64>,
    mem_value: String,
    mem_detail: String,
    mem_available: String,
    swap_detail: String,
    down_value: String,
    up_value: String,
    disk_read_value: String,
    disk_write_value: String,
    gpu_name: String,
    gpu_value: String,
    gpu_memory: String,
    gpu_key: String,
    nvidia_gpu: Option<GpuReading>,
    nvidia_pending: bool,
    nvidia_last_probe: Option<Instant>,
    prev_cpus: Vec<(u64, u64)>,
    prev_net: Option<((u64, u64), Instant)>,
    prev_disk: Option<((u64, u64), Instant)>,
    prev_gpu: HashMap<String, (u64, Instant)>,
}

impl Default for MonitorRust {
    fn default() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let initial_page = args
            .iter()
            .position(|a| a == "--page")
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
            .filter(|p| ["performance", "disks"].contains(p))
            .unwrap_or("processes");
        let core_count =
            procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default()).len().saturating_sub(1);
        Self {
            page: QString::from(initial_page),
            sort_by: QString::from("cpu"),
            refresh_interval_ms: 1000,
            selected_pid: -1,
            can_stop: false,
            can_pause: false,
            selected_json: QString::from("{}"),
            summary_text: QString::default(),
            status_text: QString::default(),
            processes_json: QString::from("[]"),
            perf_json: QString::from("{}"),
            disks_json: QString::from("[]"),

            query: String::new(),
            everyone: true,
            sort: ProcessSort::Cpu,
            rows: Vec::new(),
            before: HashMap::new(),
            before_total: 0,
            io_samples: HashMap::new(),
            io_rates: HashMap::new(),
            uid: procfs::my_uid(),
            ticks: 0,

            cpu_hist: VecDeque::with_capacity(HISTORY),
            mem_hist: VecDeque::with_capacity(HISTORY),
            down_hist: VecDeque::with_capacity(HISTORY),
            up_hist: VecDeque::with_capacity(HISTORY),
            disk_read_hist: VecDeque::with_capacity(HISTORY),
            disk_write_hist: VecDeque::with_capacity(HISTORY),
            gpu_hist: VecDeque::with_capacity(HISTORY),
            cpu_value: "—".into(),
            cores: vec![0.0; core_count],
            mem_value: "—".into(),
            mem_detail: String::new(),
            mem_available: String::new(),
            swap_detail: String::new(),
            down_value: "—".into(),
            up_value: "—".into(),
            disk_read_value: "—".into(),
            disk_write_value: "—".into(),
            gpu_name: tr("GPU metrics unavailable"),
            gpu_value: "—".into(),
            gpu_memory: String::new(),
            gpu_key: String::new(),
            nvidia_gpu: None,
            nvidia_pending: false,
            nvidia_last_probe: None,
            prev_cpus: Vec::new(),
            prev_net: None,
            prev_disk: None,
            prev_gpu: HashMap::new(),
        }
    }
}

fn push_point(hist: &mut VecDeque<f64>, value: f64) {
    if hist.len() == HISTORY {
        hist.pop_front();
    }
    hist.push_back(value);
}

fn percent(fraction: f64) -> String {
    format!("{:.0}%", fraction * 100.0)
}

fn disk_counters() -> (u64, u64) {
    let Ok(text) = std::fs::read_to_string("/proc/diskstats") else { return (0, 0) };
    text.lines().fold((0u64, 0u64), |mut total, line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(name) = fields.get(2).copied() else { return total };
        if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("zram")
            || name.starts_with("md") || name.starts_with("dm-")
            || std::path::Path::new("/sys/class/block").join(name).join("partition").exists()
        {
            return total;
        }
        if let (Some(read), Some(written)) = (fields.get(5).and_then(|n| n.parse::<u64>().ok()), fields.get(9).and_then(|n| n.parse::<u64>().ok())) {
            // /proc/diskstats counts sectors in 512-byte units. Store bytes for the rate graph.
            total.0 = total.0.saturating_add(read.saturating_mul(512));
            total.1 = total.1.saturating_add(written.saturating_mul(512));
        }
        total
    })
}

#[derive(Clone)]
struct GpuReading {
    key: String,
    name: String,
    percent: Option<f64>,
    busy_us: Option<u64>,
    memory: String,
}

fn nvidia_reading() -> Option<GpuReading> {
    let text = run::output(
        "timeout",
        &["2", "nvidia-smi", "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.current.graphics,clocks.current.memory", "--format=csv,noheader,nounits"],
    )?;
    let mut names = Vec::new();
    let mut utilization = 0.0;
    let mut usable_utilization = 0usize;
    let mut used_mib = 0u64;
    let mut total_mib = 0u64;
    let mut usable_memory = false;
    let mut temperature = 0.0;
    let mut temperatures = 0usize;
    let mut power_w = 0.0;
    let mut power_limits_w = 0.0;
    let mut power_samples = 0usize;
    let mut graphics_clock = 0.0;
    let mut graphics_clocks = 0usize;
    let mut memory_clock = 0.0;
    let mut memory_clocks = 0usize;
    for line in text.lines() {
        let mut columns = line.split(',').map(str::trim);
        let Some(name) = columns.next().filter(|name| !name.is_empty()) else { continue };
        let Some(usage) = columns.next() else { continue };
        let Some(used) = columns.next() else { continue };
        let Some(total) = columns.next() else { continue };
        let temp = columns.next().and_then(|value| value.parse::<f64>().ok());
        let power = columns.next().and_then(|value| value.parse::<f64>().ok());
        let power_limit = columns.next().and_then(|value| value.parse::<f64>().ok());
        let graphics_mhz = columns.next().and_then(|value| value.parse::<f64>().ok());
        let memory_mhz = columns.next().and_then(|value| value.parse::<f64>().ok());
        names.push(name.to_string());
        if let Ok(value) = usage.parse::<f64>() {
            utilization += value.clamp(0.0, 100.0);
            usable_utilization += 1;
        }
        if let (Ok(used), Ok(total)) = (used.parse::<u64>(), total.parse::<u64>()) {
            used_mib = used_mib.saturating_add(used);
            total_mib = total_mib.saturating_add(total);
            usable_memory = true;
        }
        if let Some(value) = temp { temperature += value; temperatures += 1; }
        if let (Some(draw), Some(limit)) = (power, power_limit) {
            power_w += draw;
            power_limits_w += limit;
            power_samples += 1;
        }
        if let Some(value) = graphics_mhz { graphics_clock += value; graphics_clocks += 1; }
        if let Some(value) = memory_mhz { memory_clock += value; memory_clocks += 1; }
    }
    if names.is_empty() || usable_utilization == 0 { return None; }
    let name = if names.len() == 1 { names.remove(0) }
        else { format!("{} (+{} {})", names.remove(0), names.len(), tr("more NVIDIA GPUs")) };
    let mut details = Vec::new();
    if usable_memory {
        details.push(format!("VRAM {} / {}", procfs::format_kib(used_mib.saturating_mul(1024)), procfs::format_kib(total_mib.saturating_mul(1024))));
    }
    if temperatures > 0 { details.push(format!("{:.0}°C", temperature / temperatures as f64)); }
    if power_samples > 0 { details.push(format!("{:.0} / {:.0} W", power_w, power_limits_w)); }
    if graphics_clocks > 0 { details.push(format!("{} MHz {}", (graphics_clock / graphics_clocks as f64).round() as u64, tr("graphics clock"))); }
    if memory_clocks > 0 { details.push(format!("{} MHz {}", (memory_clock / memory_clocks as f64).round() as u64, tr("memory clock"))); }
    let memory = details.join(" · ");
    Some(GpuReading {
        key: "nvidia-smi".into(),
        name,
        percent: Some(utilization / usable_utilization as f64),
        busy_us: None,
        memory,
    })
}

fn gpu_reading() -> Option<GpuReading> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut cards: Vec<_> = entries.flatten().filter(|entry| {
        entry.file_name().to_string_lossy().strip_prefix("card").is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
    }).collect();
    cards.sort_by_key(|entry| entry.file_name());
    for card in cards {
        let base = card.path().join("device");
        let key = card.file_name().to_string_lossy().into_owned();
        let percent = std::fs::read_to_string(base.join("gpu_busy_percent")).ok().and_then(|value| value.trim().parse::<f64>().ok());
        let busy_us = if percent.is_some() { None } else {
            std::fs::read_to_string(base.join("gt/gt0/rcs0/busy")).ok().and_then(|value| value.trim().parse::<u64>().ok())
        };
        if percent.is_none() && busy_us.is_none() { continue; }
        let driver = std::fs::read_to_string(base.join("uevent")).ok().and_then(|text| {
            text.lines().find_map(|line| line.strip_prefix("DRIVER=").map(str::to_string))
        }).unwrap_or_else(|| "GPU".into());
        let name = format!("{} {}", driver.to_ascii_uppercase(), key);
        let used = std::fs::read_to_string(base.join("mem_info_vram_used")).ok().and_then(|value| value.trim().parse::<u64>().ok());
        let total = std::fs::read_to_string(base.join("mem_info_vram_total")).ok().and_then(|value| value.trim().parse::<u64>().ok());
        let memory = match (used, total) {
            (Some(used), Some(total)) if total > 0 => format!("{} / {} VRAM", procfs::format_kib(used / 1024), procfs::format_kib(total / 1024)),
            _ => String::new(),
        };
        return Some(GpuReading { key, name, percent, busy_us, memory });
    }
    None
}

fn system_summary() -> (String, String) {
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let load = load.split_whitespace().take(3).collect::<Vec<_>>().join(" · ");
    let uptime = std::fs::read_to_string("/proc/uptime").ok()
        .and_then(|value| value.split_whitespace().next()?.parse::<f64>().ok())
        .map(|seconds| {
            let seconds = seconds as u64;
            let days = seconds / 86_400;
            let hours = seconds % 86_400 / 3600;
            let minutes = seconds % 3600 / 60;
            if days > 0 { format!("{days}d {hours}h {minutes}m") }
            else if hours > 0 { format!("{hours}h {minutes}m") }
            else { format!("{minutes}m") }
        }).unwrap_or_else(|| "—".into());
    (load, uptime)
}

fn cpu_description() -> String {
    static DESCRIPTION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DESCRIPTION.get_or_init(|| {
        let model = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("model name\t:").or_else(|| line.strip_prefix("Hardware\t:")).map(str::trim).map(str::to_string)
            })
        }).unwrap_or_else(|| tr("Processor"));
        let count = procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default()).len().saturating_sub(1);
        format!("{model} · {count} {}", tr("logical processors"))
    }).clone()
}

impl cxx_qt::Initialize for qobject::MonitorModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().read_performance();
        self.as_mut().read_processes();
        self.as_mut().read_disks();
    }
}

impl qobject::MonitorModel {
    fn selected_row(&self) -> Option<(u32, String, bool, String)> {
        let pid = u32::try_from(*self.selected_pid()).ok()?;
        self.rust().rows.iter().find(|r| r.pid == pid)
            .map(|r| (r.pid, r.name.clone(), r.mine, r.state.clone()))
    }

    fn update_buttons(mut self: Pin<&mut Self>) {
        let can = self.selected_row().is_some_and(|(_, name, mine, _)| mine && !PROTECTED.contains(&name.as_str()));
        self.as_mut().set_can_stop(can);
        self.set_can_pause(can);
    }

    fn render_processes(mut self: Pin<&mut Self>) {
        let (wanted, everyone, selected) = {
            let this = self.as_ref();
            let r = this.rust();
            (r.query.to_lowercase(), r.everyone, *this.selected_pid())
        };
        let total_memory = std::fs::read_to_string("/proc/meminfo").ok()
            .and_then(|text| procfs::parse_meminfo(&text))
            .map_or(0, |memory| memory.total_kib);
        let mut shown = 0usize;
        let mut shown_user = 0usize;
        let mut shown_system = 0usize;
        let mut out = Vec::new();
        let mut still_present = false;
        let mut selected_json = "{}".to_string();
        for row in self.as_ref().rust().rows.iter().filter(|r| {
            (everyone || r.mine)
                && (wanted.is_empty()
                    || r.name.to_lowercase().contains(&wanted)
                    || r.command.to_lowercase().contains(&wanted)
                    || r.user.to_lowercase().contains(&wanted)
                    || r.pid.to_string().contains(&wanted))
        }) {
            let group_count = if row.mine {
                shown_user += 1;
                shown_user
            } else {
                shown_system += 1;
                shown_system
            };
            if group_count > MOST_ROWS {
                continue;
            }
            shown += 1;
            if selected == row.pid as i32 {
                still_present = true;
            }
            let cpu_text = if row.cpu < 10.0 {
                format!("{:.1}%", row.cpu)
            } else {
                format!("{:.0}%", row.cpu)
            };
            let (io_read_text, io_write_text) = self
                .as_ref()
                .rust()
                .io_rates
                .get(&row.pid)
                .filter(|rate| rate.start_ticks == row.start_ticks)
                .map(|rate| {
                    (
                        procfs::format_rate(rate.read_bytes_per_second),
                        procfs::format_rate(rate.write_bytes_per_second),
                    )
                })
                .unwrap_or_else(|| ("—".into(), "—".into()));
            let process = ProcessRow {
                pid: row.pid,
                ppid: row.ppid,
                name: row.name.clone(),
                command: row.command.clone(),
                user: row.user.clone(),
                state: match row.state.as_str() {
                    "R" => tr("Running"),
                    "S" | "I" => tr("Sleeping"),
                    "D" => tr("Waiting for I/O"),
                    "T" | "t" => tr("Stopped"),
                    "Z" => tr("Zombie"),
                    _ => row.state.clone(),
                },
                threads: row.threads,
                priority: row.priority,
                nice: row.nice,
                cpu_text,
                mem_text: procfs::format_kib(row.rss_kib),
                mem_percent: if total_memory > 0 { percent(row.rss_kib as f64 / total_memory as f64) } else { "—".into() },
                io_read_text,
                io_write_text,
                mine: row.mine,
            };
            if selected == row.pid as i32 {
                selected_json = serde_json::to_string(&process).unwrap_or_else(|_| "{}".into());
            }
            out.push(process);
        }
        if !still_present && selected >= 0 {
            self.as_mut().set_selected_pid(-1);
        }
        let json = serde_json::to_string(&out).unwrap_or_else(|_| "[]".into());
        let summary = format!("{shown} {}", tr("processes"));
        self.as_mut().set_processes_json(QString::from(&json));
        self.as_mut().set_selected_json(QString::from(&selected_json));
        self.as_mut().set_summary_text(QString::from(&summary));
        self.update_buttons();
    }

    fn read_processes(mut self: Pin<&mut Self>) {
        let now = procfs::read_processes();
        let sampled_at = Instant::now();
        let previous_io = self.as_ref().rust().io_samples.clone();
        let mut io_samples = HashMap::new();
        let mut io_rates = HashMap::new();
        for process in &now {
            let Some((read_bytes, write_bytes)) = process_io(process.pid) else { continue };
            if let Some(before) = previous_io.get(&process.pid).filter(|before| {
                before.start_ticks == process.start_ticks
                    && read_bytes >= before.read_bytes
                    && write_bytes >= before.write_bytes
            }) {
                let seconds = sampled_at.duration_since(before.at).as_secs_f64().max(0.001);
                io_rates.insert(
                    process.pid,
                    ProcessIoRate {
                        start_ticks: process.start_ticks,
                        read_bytes_per_second: (read_bytes - before.read_bytes) as f64 / seconds,
                        write_bytes_per_second: (write_bytes - before.write_bytes) as f64 / seconds,
                    },
                );
            }
            io_samples.insert(
                process.pid,
                ProcessIoSample {
                    start_ticks: process.start_ticks,
                    read_bytes,
                    write_bytes,
                    at: sampled_at,
                },
            );
        }
        let cpus = procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default());
        let total = cpus.first().map_or(0, |c| c.0);
        let cores = cpus.len().saturating_sub(1).max(1);
        {
            let mut rust = self.as_mut().rust_mut();
            let span = total.saturating_sub(rust.before_total);
            let mut rows = procfs::rows(&rust.before, &now, span, cores, rust.uid);
            sort_process_rows(&mut rows, rust.sort, &io_rates);
            rust.before = now.iter().map(|p| (p.pid, p.ticks)).collect();
            rust.before_total = total;
            rust.io_samples = io_samples;
            rust.io_rates = io_rates;
            rust.rows = rows;
        }
        self.render_processes();
    }

    fn read_performance(mut self: Pin<&mut Self>) {
        let cpus = procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default());
        let mem = procfs::parse_meminfo(&std::fs::read_to_string("/proc/meminfo").unwrap_or_default());
        let totals = procfs::parse_net(&std::fs::read_to_string("/proc/net/dev").unwrap_or_default());
        let disk_totals = disk_counters();
        let should_probe_nvidia = {
            let mut state = self.as_mut().rust_mut();
            let delay = if state.nvidia_gpu.is_some() { std::time::Duration::from_secs(3) } else { std::time::Duration::from_secs(30) };
            if !state.nvidia_pending && state.nvidia_last_probe.is_none_or(|last| last.elapsed() >= delay) {
                state.nvidia_pending = true;
                state.nvidia_last_probe = Some(Instant::now());
                true
            } else { false }
        };
        if should_probe_nvidia {
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                let reading = nvidia_reading();
                let _ = thread.queue(move |mut model| {
                    model.as_mut().rust_mut().get_mut().nvidia_pending = false;
                    model.as_mut().rust_mut().get_mut().nvidia_gpu = reading;
                    model.as_mut().read_performance();
                });
            });
        }
        let gpu = self.as_ref().rust().nvidia_gpu.clone().or_else(gpu_reading);
        let (load_detail, uptime_text) = system_summary();
        let cpu_detail = cpu_description();
        let now = Instant::now();

        let json = {
            let mut r = self.as_mut().rust_mut();
            if r.prev_cpus.len() == cpus.len() && !cpus.is_empty() {
                let all = procfs::busy(r.prev_cpus[0], cpus[0]);
                push_point(&mut r.cpu_hist, all);
                r.cpu_value = percent(all);
                r.cores = r
                    .prev_cpus
                    .iter()
                    .skip(1)
                    .zip(cpus.iter().skip(1))
                    .map(|(a, b)| procfs::busy(*a, *b))
                    .collect();
            }
            r.prev_cpus = cpus;

            if let Some(memory) = mem {
                let used = memory.total_kib.saturating_sub(memory.available_kib);
                let fraction = used as f64 / memory.total_kib.max(1) as f64;
                push_point(&mut r.mem_hist, fraction);
                r.mem_value = percent(fraction);
                r.mem_detail = format!(
                    "{} {} {}",
                    procfs::format_kib(used),
                    tr("of"),
                    procfs::format_kib(memory.total_kib)
                );
                r.mem_available = format!("{} {}", procfs::format_kib(memory.available_kib), tr("available"));
                r.swap_detail = if memory.swap_total_kib == 0 {
                    tr("No swap")
                } else {
                    let swap_used = memory.swap_total_kib.saturating_sub(memory.swap_free_kib);
                    format!(
                        "{} {} {} {}",
                        tr("Swap"),
                        procfs::format_kib(swap_used),
                        tr("of"),
                        procfs::format_kib(memory.swap_total_kib)
                    )
                };
            }

            if let Some((before, then)) = r.prev_net {
                let seconds = now.duration_since(then).as_secs_f64().max(0.001);
                let down = totals.0.saturating_sub(before.0) as f64 / seconds;
                let up = totals.1.saturating_sub(before.1) as f64 / seconds;
                push_point(&mut r.down_hist, down);
                push_point(&mut r.up_hist, up);
                r.down_value = procfs::format_rate(down);
                r.up_value = procfs::format_rate(up);
            }
            r.prev_net = Some((totals, now));

            if let Some((before, then)) = r.prev_disk {
                let seconds = now.duration_since(then).as_secs_f64().max(0.001);
                let read_rate = disk_totals.0.saturating_sub(before.0) as f64 / seconds;
                let write_rate = disk_totals.1.saturating_sub(before.1) as f64 / seconds;
                push_point(&mut r.disk_read_hist, read_rate);
                push_point(&mut r.disk_write_hist, write_rate);
                r.disk_read_value = procfs::format_rate(read_rate);
                r.disk_write_value = procfs::format_rate(write_rate);
            }
            r.prev_disk = Some((disk_totals, now));

            if let Some(gpu) = gpu {
                if r.gpu_key != gpu.key {
                    r.gpu_hist.clear();
                    r.prev_gpu.clear();
                    r.gpu_key.clone_from(&gpu.key);
                }
                let gpu_fraction = if let Some(value) = gpu.percent {
                    Some(value.clamp(0.0, 100.0) / 100.0)
                } else if let Some(counter) = gpu.busy_us {
                    let sample = r.prev_gpu.get(&gpu.key).copied();
                    let elapsed = sample.map(|(_, then)| now.duration_since(then).as_secs_f64()).unwrap_or(0.0);
                    r.prev_gpu.insert(gpu.key.clone(), (counter, now));
                    sample.filter(|(before, _)| counter >= *before && elapsed > 0.0)
                        .map(|(before, _)| ((counter - before) as f64 / (elapsed * 1_000_000.0)).clamp(0.0, 1.0))
                } else { None };
                r.gpu_name = gpu.name;
                r.gpu_memory = gpu.memory;
                if let Some(value) = gpu_fraction {
                    push_point(&mut r.gpu_hist, value);
                    r.gpu_value = percent(value);
                } else {
                    r.gpu_value = "—".into();
                }
            } else {
                r.gpu_key.clear();
                r.gpu_hist.clear();
                r.prev_gpu.clear();
                r.gpu_name = tr("GPU metrics unavailable");
                r.gpu_memory.clear();
                r.gpu_value = "—".into();
            }

            let snap = PerfSnapshot {
                cpu_value: r.cpu_value.clone(),
                cpu_points: r.cpu_hist.iter().copied().collect(),
                cores: r.cores.clone(),
                cpu_detail,
                mem_value: r.mem_value.clone(),
                mem_points: r.mem_hist.iter().copied().collect(),
                mem_detail: r.mem_detail.clone(),
                mem_available: r.mem_available.clone(),
                swap_detail: r.swap_detail.clone(),
                down_value: r.down_value.clone(),
                down_points: r.down_hist.iter().copied().collect(),
                up_value: r.up_value.clone(),
                up_points: r.up_hist.iter().copied().collect(),
                disk_read_value: r.disk_read_value.clone(),
                disk_read_points: r.disk_read_hist.iter().copied().collect(),
                disk_write_value: r.disk_write_value.clone(),
                disk_write_points: r.disk_write_hist.iter().copied().collect(),
                load_detail,
                uptime_text,
                gpu_name: r.gpu_name.clone(),
                gpu_value: r.gpu_value.clone(),
                gpu_points: r.gpu_hist.iter().copied().collect(),
                gpu_memory: r.gpu_memory.clone(),
            };
            serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
        };
        self.set_perf_json(QString::from(&json));
    }

    fn read_disks(self: Pin<&mut Self>) {
        let rows: Vec<DiskRow> = run::drives()
            .into_iter()
            .map(|d| {
                let used_kib = (d.size as f64 * d.used) as u64 / 1024;
                DiskRow {
                    name: d.name,
                    mount: d.mount.display().to_string(),
                    used: d.used,
                    full: d.used >= 0.9,
                    detail: format!(
                        "{} {} {} ({})",
                        procfs::format_kib(used_kib),
                        tr("used of"),
                        procfs::format_kib(d.size / 1024),
                        percent(d.used)
                    ),
                }
            })
            .collect();
        let json = serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into());
        self.set_disks_json(QString::from(&json));
    }

    fn signal_process(self: Pin<&mut Self>, kind: &str, pid: u32, program: &str) {
        let flag = match kind { "KILL" => "-KILL", "STOP" => "-STOP", "CONT" => "-CONT", _ => "-TERM" };
        let sent = run::output("kill", &[flag, &pid.to_string()]).is_some();
        let msg = if sent {
            let verb = match kind {
                "KILL" => "Force quit:",
                "STOP" => "Suspended:",
                "CONT" => "Resumed:",
                _ => "Asked to stop:",
            };
            format!("{} {program}", tr(verb))
        } else {
            format!("{} {program}", tr("Could not stop"))
        };
        self.set_status_text(QString::from(&msg));
    }

    pub fn tick(mut self: Pin<&mut Self>) {
        let n = {
            let mut r = self.as_mut().rust_mut();
            let current = r.ticks;
            r.ticks = current.wrapping_add(1);
            current
        };
        self.as_mut().read_performance();
        let current_page = self.page().to_string();
        if current_page == "processes" && n % 2 == 0 {
            self.as_mut().read_processes();
        }
        if current_page == "disks" && n % 15 == 0 {
            self.as_mut().read_disks();
        }
    }

    pub fn choose_page(mut self: Pin<&mut Self>, name: &QString) {
        let target = name.to_string();
        self.as_mut().set_page(QString::from(&target));
        match target.as_str() {
            "processes" => self.read_processes(),
            "disks" => self.read_disks(),
            _ => {}
        }
    }

    pub fn cycle_update_speed(self: Pin<&mut Self>) {
        let next = match *self.refresh_interval_ms() { 1000 => 2000, 2000 => 5000, _ => 1000 };
        self.set_refresh_interval_ms(next);
    }

    pub fn choose_sort(mut self: Pin<&mut Self>, by: &QString) {
        let s = by.to_string();
        let kind = match s.as_str() {
            "name" => ProcessSort::Name,
            "pid" => ProcessSort::Pid,
            "memory" => ProcessSort::Memory,
            "read" => ProcessSort::Read,
            "write" => ProcessSort::Write,
            _ => ProcessSort::Cpu,
        };
        let sort_name = match kind {
            ProcessSort::Name => "name",
            ProcessSort::Pid => "pid",
            ProcessSort::Memory => "memory",
            ProcessSort::Read => "read",
            ProcessSort::Write => "write",
            ProcessSort::Cpu => "cpu",
        };
        {
            let rust = self.as_mut().rust_mut().get_mut();
            rust.sort = kind;
            sort_process_rows(&mut rust.rows, kind, &rust.io_rates);
        }
        self.as_mut().set_sort_by(QString::from(sort_name));
        self.render_processes();
    }

    pub fn update_filter(mut self: Pin<&mut Self>, query: &QString, everyone: bool) {
        {
            let mut r = self.as_mut().rust_mut();
            r.query = query.to_string();
            r.everyone = everyone;
        }
        self.render_processes();
    }

    pub fn select_pid(mut self: Pin<&mut Self>, pid: i32) {
        self.as_mut().set_selected_pid(pid);
        self.update_buttons();
    }

    pub fn end_task(self: Pin<&mut Self>) {
        let Some((pid, name, mine, _)) = self.selected_row() else { return };
        if !mine {
            self.set_status_text(QString::from(&tr("Only your own programs can be stopped")));
        } else if PROTECTED.contains(&name.as_str()) {
            self.set_status_text(QString::from(&tr("That is part of the desktop itself")));
        } else {
            self.signal_process("TERM", pid, &name);
        }
    }

    pub fn check_force_quit(self: Pin<&mut Self>) -> QString {
        let Some((_, name, mine, _)) = self.selected_row() else {
            return QString::default();
        };
        if !mine {
            self.set_status_text(QString::from(&tr("Only your own programs can be stopped")));
            return QString::default();
        }
        if PROTECTED.contains(&name.as_str()) {
            self.set_status_text(QString::from(&tr("That is part of the desktop itself")));
            return QString::default();
        }
        QString::from(&name)
    }

    pub fn confirm_force_quit(self: Pin<&mut Self>) {
        let Some((pid, name, mine, _)) = self.selected_row() else { return };
        if mine && !PROTECTED.contains(&name.as_str()) {
            self.signal_process("KILL", pid, &name);
        }
    }

    pub fn toggle_task(self: Pin<&mut Self>) {
        let Some((pid, name, mine, state)) = self.selected_row() else { return };
        if !mine {
            self.set_status_text(QString::from(&tr("Only your own programs can be suspended or resumed")));
        } else if PROTECTED.contains(&name.as_str()) {
            self.set_status_text(QString::from(&tr("That is part of the desktop itself")));
        } else {
            self.signal_process(if matches!(state.as_str(), "T" | "t") { "CONT" } else { "STOP" }, pid, &name);
        }
    }

    pub fn check_end_process_tree(self: Pin<&mut Self>) -> QString {
        let Some((_, name, mine, _)) = self.selected_row() else { return QString::default() };
        if !mine {
            self.set_status_text(QString::from(&tr("Only your own programs can be ended")));
            return QString::default();
        }
        if PROTECTED.contains(&name.as_str()) {
            self.set_status_text(QString::from(&tr("That is part of the desktop itself")));
            return QString::default();
        }
        QString::from(&name)
    }

    pub fn confirm_end_process_tree(self: Pin<&mut Self>) {
        let Some((pid, name, mine, _)) = self.selected_row() else { return };
        if !mine || PROTECTED.contains(&name.as_str()) { return; }
        let rows: Vec<(u32, u32, bool, String)> = self.as_ref().rust().rows.iter()
            .map(|row| (row.pid, row.ppid, row.mine, row.name.clone()))
            .collect();
        let mut tree = vec![pid];
        let mut included = BTreeSet::from([pid]);
        loop {
            let mut added = Vec::new();
            for (child, parent, child_mine, child_name) in &rows {
                if *child_mine && !PROTECTED.contains(&child_name.as_str())
                    && included.contains(parent) && included.insert(*child)
                {
                    added.push(*child);
                }
            }
            if added.is_empty() { break; }
            tree.extend(added);
        }
        let mut stopped = 0usize;
        for child in tree.iter().rev() {
            if run::output("kill", &["-TERM", &child.to_string()]).is_some() { stopped += 1; }
        }
        self.set_status_text(QString::from(&format!("{} {} {}", tr("Asked to stop"), stopped, tr("processes in tree"))));
    }
}
