//! `HudModel`: performance overlay (Super+H) behind `Hud.qml`.
//! Reads CPU and memory straight from `/proc`, runs slow commands (GPU temperature, Wi-Fi,
//! Bluetooth, PipeWire volume/sink, Instant Replay, Game Mode) on a background thread.

use std::{
    collections::VecDeque,
    fs,
    os::unix::process::CommandExt,
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
    time::Duration,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use valkyrie_core::{config, dirs, once, run, sound};

const HISTORY: usize = 30;
const RECORDER: &str = "gpu-screen-recorder";

/// Total and idle time from the first line of /proc/stat.
pub fn cpu_times(stat: &str) -> Option<(u64, u64)> {
    let mut fields = stat.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let values: Vec<u64> = fields.take(8).filter_map(|v| v.parse().ok()).collect();
    let idle = values.get(3)? + values.get(4).copied().unwrap_or(0);
    Some((values.iter().sum(), idle))
}

/// Percent busy between two readings.
pub fn cpu_percent(before: (u64, u64), after: (u64, u64)) -> u32 {
    let total = after.0.saturating_sub(before.0);
    let idle = after.1.saturating_sub(before.1).min(total);
    (100 * (total - idle)).checked_div(total).unwrap_or(0) as u32
}

fn cpu_now() -> Option<(u64, u64)> {
    cpu_times(&fs::read_to_string("/proc/stat").ok()?)
}

/// Used and total memory in GiB from /proc/meminfo.
pub fn memory(meminfo: &str) -> Option<(f64, f64)> {
    let kib = |name: &str| -> Option<f64> {
        let line = meminfo.lines().find(|l| l.starts_with(name))?;
        line.split_whitespace().nth(1)?.parse().ok()
    };
    let total = kib("MemTotal:")?;
    let used = total - kib("MemAvailable:")?;
    Some((used / 1_048_576.0, total / 1_048_576.0))
}

fn gpu_temperature() -> Option<u32> {
    let nvidia = run::output(
        "timeout",
        &["2", "nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"],
    );
    if let Some(value) = nvidia.and_then(|t| t.lines().next()?.trim().parse().ok()) {
        return Some(value);
    }
    fs::read_dir("/sys/class/drm").ok()?.flatten().find_map(|card| {
        fs::read_dir(card.path().join("device/hwmon")).ok()?.flatten().find_map(|sensor| {
            let raw: u32 = fs::read_to_string(sensor.path().join("temp1_input")).ok()?.trim().parse().ok()?;
            Some(raw / 1000)
        })
    })
}

fn recorder() -> Option<u32> {
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        let command = fs::read(entry.path().join("cmdline")).ok()?;
        let program = command.split(|&b| b == 0).next()?;
        let name = program.rsplit(|&b| b == b'/').next()?;
        (name == RECORDER.as_bytes()).then_some(pid)
    })
}

fn replay_folder() -> PathBuf {
    dirs::user_dir("VIDEOS")
        .unwrap_or_else(|| dirs::home().join("Videos"))
        .join("Valkyrie-Replays")
}

fn toggle_replay_work() {
    if let Some(pid) = recorder() {
        run::start("kill", &["-INT", &pid.to_string()]);
        run::notify("Instant Replay", "Stopped");
        return;
    }
    let folder = replay_folder();
    let started = fs::create_dir_all(&folder).and_then(|()| {
        Command::new(RECORDER)
            .args(["-w", "screen", "-f", "60", "-a", "default_output", "-r", "60", "-c", "mp4", "-o"])
            .arg(&folder)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
    });
    let running = started.is_ok_and(|mut child| {
        std::thread::sleep(Duration::from_millis(1500));
        let alive = matches!(child.try_wait(), Ok(None));
        std::thread::spawn(move || child.wait());
        alive
    });
    if running {
        run::notify("Instant Replay", "Keeping the last 60 seconds");
    } else {
        run::notify("Instant Replay", "The screen recorder could not start on this computer");
    }
}

fn game_mode_file() -> PathBuf {
    dirs::runtime().join("valkyrie-gamemode")
}

fn toggle_game_mode_work() {
    let file = game_mode_file();
    if let Ok(previous) = fs::read_to_string(&file) {
        if !previous.trim().is_empty() {
            run::output("powerprofilesctl", &["set", previous.trim()]);
        }
        let _ = fs::remove_file(file);
        sound::play("gamemode-off");
        run::notify_quietly("Game Mode", "Off");
        return;
    }
    let previous = run::output("powerprofilesctl", &["get"]).unwrap_or_default();
    let faster = run::output("powerprofilesctl", &["set", "performance"]).is_some();
    if fs::write(file, if faster { previous.trim() } else { "" }).is_ok() {
        sound::play("gamemode-on");
        let detail = if faster {
            "On: performance power mode"
        } else {
            "On. This computer has no performance power mode to switch to."
        };
        run::notify_quietly("Game Mode", detail);
    }
}

struct Slow {
    gpu: Option<u32>,
    wifi: Option<bool>,
    network: Option<String>,
    bluetooth: Option<bool>,
    volume: Option<(u32, bool)>,
    sink: Option<String>,
}

fn read_slow() -> Slow {
    Slow {
        gpu: gpu_temperature(),
        wifi: run::wifi(),
        network: run::output("timeout", &["2", "nmcli", "-t", "-f", "ACTIVE,SSID", "device", "wifi"])
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("yes:").map(str::to_string))),
        bluetooth: run::bluetooth(),
        volume: run::volume(),
        sink: run::output("wpctl", &["inspect", "@DEFAULT_AUDIO_SINK@"]).and_then(|t| {
            let line = t.lines().find(|l| l.contains("node.description"))?;
            line.split('"').nth(1).map(str::to_string)
        }),
    }
}

fn record(history: &mut VecDeque<u32>, value: u32) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

fn q(text: &str) -> QString {
    QString::from(text)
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
        #[qproperty(QString, accent_name)]
        #[qproperty(QString, cpu_text)]
        #[qproperty(QString, cpu_points)]
        #[qproperty(QString, gpu_text)]
        #[qproperty(QString, gpu_points)]
        #[qproperty(QString, mem_text)]
        #[qproperty(f64, mem_fraction)]
        #[qproperty(bool, wifi_available)]
        #[qproperty(bool, wifi_on)]
        #[qproperty(QString, wifi_label)]
        #[qproperty(bool, bt_available)]
        #[qproperty(bool, bt_on)]
        #[qproperty(QString, bt_label)]
        #[qproperty(bool, volume_available)]
        #[qproperty(i32, volume_level)]
        #[qproperty(QString, sink_label)]
        #[qproperty(bool, replay_on)]
        #[qproperty(bool, replay_busy)]
        #[qproperty(bool, game_mode_on)]
        #[qproperty(bool, closing)]
        type HudModel = super::HudRust;

        #[qinvokable]
        fn tick(self: Pin<&mut HudModel>);

        #[qinvokable]
        fn set_mood(self: Pin<&mut HudModel>, mood: &QString);

        #[qinvokable]
        fn toggle_wifi(self: &HudModel);

        #[qinvokable]
        fn toggle_bluetooth(self: &HudModel);

        #[qinvokable]
        fn change_volume(self: &HudModel, level: i32);

        #[qinvokable]
        fn toggle_replay(self: Pin<&mut HudModel>);

        #[qinvokable]
        fn save_replay(self: &HudModel);

        #[qinvokable]
        fn toggle_game_mode(self: Pin<&mut HudModel>);
    }

    impl cxx_qt::Threading for HudModel {}
    impl cxx_qt::Initialize for HudModel {}
}

#[derive(Default)]
pub struct HudRust {
    accent_name: QString,
    cpu_text: QString,
    cpu_points: QString,
    gpu_text: QString,
    gpu_points: QString,
    mem_text: QString,
    mem_fraction: f64,
    wifi_available: bool,
    wifi_on: bool,
    wifi_label: QString,
    bt_available: bool,
    bt_on: bool,
    bt_label: QString,
    volume_available: bool,
    volume_level: i32,
    sink_label: QString,
    replay_on: bool,
    replay_busy: bool,
    game_mode_on: bool,
    closing: bool,
    before_cpu: Option<(u64, u64)>,
    cpu_hist: VecDeque<u32>,
    gpu_hist: VecDeque<u32>,
    slow_running: bool,
}

impl cxx_qt::Initialize for qobject::HudModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let settings = config::Settings::load();
        self.as_mut().set_accent_name(q(&settings.accent));
        self.as_mut().set_cpu_text(q("—"));
        self.as_mut().set_gpu_text(q("—"));
        self.as_mut().set_mem_text(q("—"));
        self.as_mut().set_cpu_points(q("[]"));
        self.as_mut().set_gpu_points(q("[]"));
        self.as_mut().set_wifi_label(q("Wi-Fi"));
        self.as_mut().set_bt_label(q("Bluetooth"));
        self.as_mut().rust_mut().get_mut().before_cpu = cpu_now();

        let thread = self.qt_thread();
        once::close_when_run_again("hud", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
        self.tick();
    }
}

impl qobject::HudModel {
    fn refresh_switches(mut self: Pin<&mut Self>) {
        self.as_mut().set_replay_on(recorder().is_some());
        self.as_mut().set_game_mode_on(game_mode_file().exists());
    }

    fn tick(mut self: Pin<&mut Self>) {
        let now = cpu_now();
        let before = self.before_cpu;
        self.as_mut().rust_mut().get_mut().before_cpu = now;
        if let (Some(before), Some(now)) = (before, now) {
            if now.0 > before.0 {
                let pct = cpu_percent(before, now);
                let json = {
                    let h = &mut self.as_mut().rust_mut().get_mut().cpu_hist;
                    record(h, pct);
                    serde_json::to_string(h).unwrap_or_default()
                };
                self.as_mut().set_cpu_text(q(&format!("{pct}%")));
                self.as_mut().set_cpu_points(q(&json));
            }
        }
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        if let Some((used, total)) = memory(&meminfo) {
            self.as_mut().set_mem_text(q(&format!("{used:.1} of {total:.1} GiB")));
            self.as_mut().set_mem_fraction((used / total).clamp(0.0, 1.0));
        }
        self.as_mut().refresh_switches();

        if self.slow_running {
            return;
        }
        self.as_mut().rust_mut().get_mut().slow_running = true;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let status = read_slow();
            let _ = thread.queue(move |mut model| {
                model.as_mut().rust_mut().get_mut().slow_running = false;
                match status.gpu {
                    Some(temp) => {
                        let json = {
                            let h = &mut model.as_mut().rust_mut().get_mut().gpu_hist;
                            record(h, temp);
                            serde_json::to_string(h).unwrap_or_default()
                        };
                        model.as_mut().set_gpu_text(q(&format!("{temp}°C")));
                        model.as_mut().set_gpu_points(q(&json));
                    }
                    None => model.as_mut().set_gpu_text(q("not reported")),
                }
                model.as_mut().set_wifi_available(status.wifi.is_some());
                model.as_mut().set_wifi_on(status.wifi == Some(true));
                let wifi_text = match (status.wifi, status.network) {
                    (None, _) => "No Wi-Fi".to_string(),
                    (Some(false), _) => "Wi-Fi off".to_string(),
                    (Some(true), Some(name)) => name,
                    (Some(true), None) => "Wi-Fi on".to_string(),
                };
                model.as_mut().set_wifi_label(q(&wifi_text));

                model.as_mut().set_bt_available(status.bluetooth.is_some());
                model.as_mut().set_bt_on(status.bluetooth == Some(true));
                let bt_text = match status.bluetooth {
                    None => "No Bluetooth",
                    Some(false) => "Bluetooth off",
                    Some(true) => "Bluetooth on",
                };
                model.as_mut().set_bt_label(q(bt_text));

                model.as_mut().set_volume_available(status.volume.is_some());
                match status.volume {
                    Some((level, muted)) => {
                        model.as_mut().set_volume_level(level as i32);
                        let name = status.sink.unwrap_or_else(|| "Volume".to_string());
                        model.as_mut().set_sink_label(q(&if muted { format!("{name} (muted)") } else { name }));
                    }
                    None => model.as_mut().set_sink_label(q("No sound device")),
                }
            });
        });
    }

    fn set_mood(mut self: Pin<&mut Self>, mood: &QString) {
        let mood = mood.to_string();
        config::update(|s| s.accent = mood.clone());
        self.as_mut().set_accent_name(q(&mood));
    }

    fn toggle_wifi(&self) {
        run::start("nmcli", &["radio", "wifi", if self.wifi_on { "off" } else { "on" }]);
    }

    fn toggle_bluetooth(&self) {
        run::start("bluetoothctl", &["power", if self.bt_on { "off" } else { "on" }]);
    }

    fn change_volume(&self, level: i32) {
        let pct = format!("{}%", level.clamp(0, 100));
        run::start("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &pct]);
        sound::play_spaced("audio-volume-change");
    }

    fn toggle_replay(mut self: Pin<&mut Self>) {
        if self.replay_busy {
            return;
        }
        self.as_mut().set_replay_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            toggle_replay_work();
            let _ = thread.queue(|mut model| {
                model.as_mut().set_replay_busy(false);
                model.refresh_switches();
            });
        });
    }

    fn save_replay(&self) {
        match recorder() {
            Some(pid) => {
                run::start("kill", &["-USR1", &pid.to_string()]);
                run::notify("Instant Replay", &format!("Saved to {}", replay_folder().display()));
            }
            None => run::notify("Instant Replay", "Turn it on first"),
        }
    }

    fn toggle_game_mode(self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            toggle_game_mode_work();
            let _ = thread.queue(|model| model.refresh_switches());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_and_memory() {
        let before = cpu_times("cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 1 2").unwrap();
        let after = cpu_times("cpu  150 0 150 900 0 0 0 0 0 0").unwrap();
        assert_eq!(cpu_percent(before, after), 50);
        assert_eq!(cpu_percent(after, after), 0);
        let (used, total) = memory("MemTotal: 8388608 kB\nMemFree: 1 kB\nMemAvailable: 6291456 kB\n").unwrap();
        assert_eq!((used, total), (2.0, 8.0));
    }
}
