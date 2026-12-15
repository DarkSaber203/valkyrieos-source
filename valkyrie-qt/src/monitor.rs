//! System monitor: what the processor, memory, network and disks are doing, and which programs
//! are using them. Select a program and press Delete (or End task) to ask it to stop.

use std::{
    collections::{HashMap, VecDeque},
    pin::Pin,
    time::Instant,
};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde::Serialize;
use valkyrie_core::{
    i18n::tr,
    procfs::{self, SortBy},
    run,
};

/// Readings kept for each graph: a minute at one a second.
const HISTORY: usize = 60;
/// More rows than this are not drawn: the list is for finding the busy ones.
const MOST_ROWS: usize = 120;
/// Programs that must not be ended from here: the session goes with them.
const PROTECTED: [&str; 2] = ["odin-wm", "valkyrie-dock"];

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
        #[qproperty(i32, selected_pid)]
        #[qproperty(bool, can_stop)]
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
        fn end_task(self: Pin<&mut MonitorModel>);

        /// Returns the selected program's name if it may be force-quit, else sets `status_text` and returns "".
        #[qinvokable]
        fn check_force_quit(self: Pin<&mut MonitorModel>) -> QString;

        #[qinvokable]
        fn confirm_force_quit(self: Pin<&mut MonitorModel>);
    }

    impl cxx_qt::Initialize for MonitorModel {}
}

#[derive(Serialize)]
struct ProcessRow {
    pid: u32,
    name: String,
    command: String,
    cpu_text: String,
    mem_text: String,
    mine: bool,
}

#[derive(Serialize)]
struct PerfSnapshot {
    cpu_value: String,
    cpu_points: Vec<f64>,
    cores: Vec<f64>,
    mem_value: String,
    mem_points: Vec<f64>,
    mem_detail: String,
    swap_detail: String,
    down_value: String,
    down_points: Vec<f64>,
    up_value: String,
    up_points: Vec<f64>,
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
    selected_pid: i32,
    can_stop: bool,
    summary_text: QString,
    status_text: QString,
    processes_json: QString,
    perf_json: QString,
    disks_json: QString,

    query: String,
    everyone: bool,
    sort: SortBy,
    rows: Vec<procfs::Row>,
    before: HashMap<u32, u64>,
    before_total: u64,
    uid: u32,
    ticks: u32,

    cpu_hist: VecDeque<f64>,
    mem_hist: VecDeque<f64>,
    down_hist: VecDeque<f64>,
    up_hist: VecDeque<f64>,
    cpu_value: String,
    cores: Vec<f64>,
    mem_value: String,
    mem_detail: String,
    swap_detail: String,
    down_value: String,
    up_value: String,
    prev_cpus: Vec<(u64, u64)>,
    prev_net: Option<((u64, u64), Instant)>,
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
            selected_pid: -1,
            can_stop: false,
            summary_text: QString::default(),
            status_text: QString::default(),
            processes_json: QString::from("[]"),
            perf_json: QString::from("{}"),
            disks_json: QString::from("[]"),

            query: String::new(),
            everyone: false,
            sort: SortBy::Cpu,
            rows: Vec::new(),
            before: HashMap::new(),
            before_total: 0,
            uid: procfs::my_uid(),
            ticks: 0,

            cpu_hist: VecDeque::with_capacity(HISTORY),
            mem_hist: VecDeque::with_capacity(HISTORY),
            down_hist: VecDeque::with_capacity(HISTORY),
            up_hist: VecDeque::with_capacity(HISTORY),
            cpu_value: "—".into(),
            cores: vec![0.0; core_count],
            mem_value: "—".into(),
            mem_detail: String::new(),
            swap_detail: String::new(),
            down_value: "—".into(),
            up_value: "—".into(),
            prev_cpus: Vec::new(),
            prev_net: None,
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

impl cxx_qt::Initialize for qobject::MonitorModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().read_performance();
        self.as_mut().read_processes();
        self.as_mut().read_disks();
    }
}

impl qobject::MonitorModel {
    fn selected_row(&self) -> Option<(u32, String, bool)> {
        let pid = u32::try_from(*self.selected_pid()).ok()?;
        self.rust().rows.iter().find(|r| r.pid == pid).map(|r| (r.pid, r.name.clone(), r.mine))
    }

    fn update_buttons(self: Pin<&mut Self>) {
        let can = self.selected_row().is_some_and(|(_, name, mine)| mine && !PROTECTED.contains(&name.as_str()));
        self.set_can_stop(can);
    }

    fn render_processes(mut self: Pin<&mut Self>) {
        let (wanted, everyone, selected) = {
            let this = self.as_ref();
            let r = this.rust();
            (r.query.to_lowercase(), r.everyone, *this.selected_pid())
        };
        let mut shown = 0usize;
        let mut out = Vec::new();
        let mut still_present = false;
        for row in self.as_ref().rust().rows.iter().filter(|r| {
            (everyone || r.mine)
                && (wanted.is_empty()
                    || r.name.to_lowercase().contains(&wanted)
                    || r.command.to_lowercase().contains(&wanted))
        }) {
            shown += 1;
            if shown > MOST_ROWS {
                continue;
            }
            if selected == row.pid as i32 {
                still_present = true;
            }
            let cpu_text = if row.cpu < 10.0 {
                format!("{:.1}%", row.cpu)
            } else {
                format!("{:.0}%", row.cpu)
            };
            out.push(ProcessRow {
                pid: row.pid,
                name: row.name.clone(),
                command: row.command.clone(),
                cpu_text,
                mem_text: procfs::format_kib(row.rss_kib),
                mine: row.mine,
            });
        }
        if !still_present && selected >= 0 {
            self.as_mut().set_selected_pid(-1);
        }
        let json = serde_json::to_string(&out).unwrap_or_else(|_| "[]".into());
        let summary = format!("{shown} {}", tr("programs"));
        self.as_mut().set_processes_json(QString::from(&json));
        self.as_mut().set_summary_text(QString::from(&summary));
        self.update_buttons();
    }

    fn read_processes(mut self: Pin<&mut Self>) {
        let now = procfs::read_processes();
        let cpus = procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default());
        let total = cpus.first().map_or(0, |c| c.0);
        let cores = cpus.len().saturating_sub(1).max(1);
        {
            let mut rust = self.as_mut().rust_mut();
            let span = total.saturating_sub(rust.before_total);
            let mut rows = procfs::rows(&rust.before, &now, span, cores, rust.uid);
            procfs::sort_rows(&mut rows, rust.sort);
            rust.before = now.iter().map(|p| (p.pid, p.ticks)).collect();
            rust.before_total = total;
            rust.rows = rows;
        }
        self.render_processes();
    }

    fn read_performance(mut self: Pin<&mut Self>) {
        let cpus = procfs::parse_cpus(&std::fs::read_to_string("/proc/stat").unwrap_or_default());
        let mem = procfs::parse_meminfo(&std::fs::read_to_string("/proc/meminfo").unwrap_or_default());
        let totals = procfs::parse_net(&std::fs::read_to_string("/proc/net/dev").unwrap_or_default());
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

            let snap = PerfSnapshot {
                cpu_value: r.cpu_value.clone(),
                cpu_points: r.cpu_hist.iter().copied().collect(),
                cores: r.cores.clone(),
                mem_value: r.mem_value.clone(),
                mem_points: r.mem_hist.iter().copied().collect(),
                mem_detail: r.mem_detail.clone(),
                swap_detail: r.swap_detail.clone(),
                down_value: r.down_value.clone(),
                down_points: r.down_hist.iter().copied().collect(),
                up_value: r.up_value.clone(),
                up_points: r.up_hist.iter().copied().collect(),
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
        let flag = if kind == "KILL" { "-KILL" } else { "-TERM" };
        let sent = run::output("kill", &[flag, &pid.to_string()]).is_some();
        let msg = if sent {
            format!("{} {program}", tr(if kind == "KILL" { "Forced to quit:" } else { "Asked to stop:" }))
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

    pub fn choose_sort(mut self: Pin<&mut Self>, by: &QString) {
        let s = by.to_string();
        let kind = match s.as_str() {
            "name" => SortBy::Name,
            "memory" => SortBy::Memory,
            _ => SortBy::Cpu,
        };
        {
            let mut r = self.as_mut().rust_mut();
            r.sort = kind;
            procfs::sort_rows(&mut r.rows, kind);
        }
        self.as_mut().set_sort_by(QString::from(match kind {
            SortBy::Name => "name",
            SortBy::Memory => "memory",
            SortBy::Cpu => "cpu",
        }));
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
        let Some((pid, name, mine)) = self.selected_row() else { return };
        if !mine {
            self.set_status_text(QString::from(&tr("Only your own programs can be stopped")));
        } else if PROTECTED.contains(&name.as_str()) {
            self.set_status_text(QString::from(&tr("That is part of the desktop itself")));
        } else {
            self.signal_process("TERM", pid, &name);
        }
    }

    pub fn check_force_quit(self: Pin<&mut Self>) -> QString {
        let Some((_, name, mine)) = self.selected_row() else {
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
        let Some((pid, name, mine)) = self.selected_row() else { return };
        if mine && !PROTECTED.contains(&name.as_str()) {
            self.signal_process("KILL", pid, &name);
        }
    }
}
