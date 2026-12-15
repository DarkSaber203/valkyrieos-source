//! `QuickModel`: Quick Settings' switches and sliders. Stays resident in memory so opening from
//! the taskbar is instant: probes run in parallel off the interface thread, and a click shows its
//! guess at once and the truth a moment later.

use std::{
    collections::HashMap,
    fs,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{
    audio,
    config::{self, Settings},
    odin, once,
    quick::{self, Readings},
    run, taskbar,
    wifi::{self, Outcome, Security},
};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
static MPRIS_REFRESHING: AtomicBool = AtomicBool::new(false);

/// Set by the program before the window starts: start hidden in the background.
pub static DAEMON: AtomicBool = AtomicBool::new(false);

static START_MODE: Mutex<&'static str> = Mutex::new("quick");

pub fn set_start_mode(mode: &'static str) {
    if let Ok(mut guard) = START_MODE.lock() {
        *guard = mode;
    }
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
        /// The tiles, as JSON: for wifi, bluetooth, night, quiet and power,
        /// {on: true|false|null (not available), text, icon}.
        #[qproperty(QString, tiles)]
        /// User-selected tile IDs in display order.
        #[qproperty(QString, tile_config)]
        /// "80%" or "80% ⚡", empty without a battery.
        #[qproperty(QString, battery)]
        /// Current MPRIS player and track, or an empty object when no player is available.
        #[qproperty(QString, mpris_json)]
        #[qproperty(i32, volume)]
        #[qproperty(bool, muted)]
        /// -1 without a backlight.
        #[qproperty(i32, brightness)]
        #[qproperty(QString, spot)]
        /// True while the panel should be shown.
        #[qproperty(bool, open)]
        /// Active popup mode: "quick", "networks", "bluetooth", "audio", or "battery".
        #[qproperty(QString, mode)]
        /// JSON list of Wi-Fi networks for the expandable Quick Settings / Networks drawer.
        #[qproperty(QString, wifi_list)]
        /// JSON list of active wired & Wi-Fi connections with live throughput and details.
        #[qproperty(QString, net_connected)]
        #[qproperty(bool, airplane)]
        /// JSON list of Bluetooth devices for the Bluetooth popup / Quick Settings drawer.
        #[qproperty(QString, bt_list)]
        #[qproperty(bool, bt_discoverable)]
        /// JSON list of sound outputs, {name, text, current}, for the drawer under the volume.
        #[qproperty(QString, sound_list)]
        /// JSON snapshot for the Plasma-style Audio Volume popup ({outputs, inputs, streams, overamplification}).
        #[qproperty(QString, audio_json)]
        /// JSON for the battery popup: {level, status, time, health, watts, profile, profiles}.
        #[qproperty(QString, battery_json)]
        #[qproperty(bool, drawer_busy)]
        #[qproperty(QString, drawer_status)]
        type QuickModel = super::QuickRust;

        /// Switch "wifi", "bluetooth", "night", "quiet" or "power" (to the next mode).
        #[qinvokable]
        fn toggle(self: Pin<&mut QuickModel>, which: &QString);
        #[qinvokable]
        fn change_volume(self: Pin<&mut QuickModel>, level: i32);
        #[qinvokable]
        fn toggle_mute(self: &QuickModel);
        #[qinvokable]
        fn change_brightness(self: Pin<&mut QuickModel>, level: i32);
        /// Load Wi-Fi networks for the Quick Settings drawer (optionally rescanning first).
        #[qinvokable]
        fn load_wifi(self: Pin<&mut QuickModel>, rescan: bool);
        /// Connect to a saved, open, or password-protected Wi-Fi network.
        #[qinvokable]
        fn wifi_connect(
            self: Pin<&mut QuickModel>,
            ssid: &QString,
            uuid: &QString,
            security: &QString,
            password: &QString,
        );
        /// Disconnect a currently active Wi-Fi connection by UUID or SSID.
        #[qinvokable]
        fn wifi_disconnect(self: Pin<&mut QuickModel>, uuid: &QString, ssid: &QString);
        /// Enable or disable auto-connect on a saved Wi-Fi connection.
        #[qinvokable]
        fn wifi_set_autoconnect(self: Pin<&mut QuickModel>, uuid: &QString, ssid: &QString, enabled: bool);
        /// Forget (delete) a saved Wi-Fi connection profile.
        #[qinvokable]
        fn wifi_forget(self: Pin<&mut QuickModel>, uuid: &QString, ssid: &QString);
        /// Load Bluetooth devices for the Quick Settings drawer (optionally scanning briefly).
        #[qinvokable]
        fn load_bluetooth(self: Pin<&mut QuickModel>, scan: bool);
        /// Connect, pair+connect, or disconnect a Bluetooth device by MAC address.
        #[qinvokable]
        fn bt_toggle(self: Pin<&mut QuickModel>, address: &QString, connect: bool, paired: bool);
        /// Remove / forget a paired Bluetooth device by MAC address.
        #[qinvokable]
        fn bt_remove(self: Pin<&mut QuickModel>, address: &QString);
        /// Toggle whether the local Bluetooth adapter is discoverable to nearby devices.
        #[qinvokable]
        fn bt_set_discoverable(self: Pin<&mut QuickModel>, on: bool);
        /// Load the sound outputs for the drawer under the volume.
        #[qinvokable]
        fn load_outputs(self: Pin<&mut QuickModel>);
        /// Send sound to another output, by its pactl name.
        #[qinvokable]
        fn set_output(self: Pin<&mut QuickModel>, name: &QString);
        #[qinvokable]
        fn clear_drawer_status(self: Pin<&mut QuickModel>);
        /// Switch active popup view ("quick", "networks", or "audio").
        #[qinvokable]
        fn switch_mode(self: Pin<&mut QuickModel>, mode: &QString);
        /// Load active wired/Wi-Fi connections (with live throughput) and available Wi-Fi networks.
        #[qinvokable]
        fn load_networks(self: Pin<&mut QuickModel>, rescan: bool);
        #[qinvokable]
        fn toggle_airplane(self: Pin<&mut QuickModel>);
        #[qinvokable]
        fn toggle_hotspot(self: Pin<&mut QuickModel>);
        /// Load full Audio Volume snapshot (outputs, inputs, per-app streams).
        #[qinvokable]
        fn load_audio(self: Pin<&mut QuickModel>);
        /// Read the battery and the power modes for the battery popup.
        #[qinvokable]
        fn load_battery(self: Pin<&mut QuickModel>);
        /// Send one MPRIS transport action to the currently displayed player.
        #[qinvokable]
        fn mpris_action(self: &QuickModel, player: &QString, action: &QString);
        /// Choose a power mode ("power-saver", "balanced" or "performance").
        #[qinvokable]
        fn set_profile(self: Pin<&mut QuickModel>, profile: &QString);
        #[qinvokable]
        fn set_audio_default(self: Pin<&mut QuickModel>, is_input: bool, name: &QString);
        #[qinvokable]
        fn set_audio_volume(self: Pin<&mut QuickModel>, is_input: bool, name: &QString, level: i32);
        #[qinvokable]
        fn set_audio_mute(self: Pin<&mut QuickModel>, is_input: bool, name: &QString, muted: bool);
        #[qinvokable]
        fn set_audio_port(self: Pin<&mut QuickModel>, is_input: bool, name: &QString, port: &QString);
        #[qinvokable]
        fn set_stream_volume(self: Pin<&mut QuickModel>, recording: bool, index: i32, level: i32);
        #[qinvokable]
        fn set_stream_mute(self: Pin<&mut QuickModel>, recording: bool, index: i32, muted: bool);
        #[qinvokable]
        fn move_stream(self: Pin<&mut QuickModel>, recording: bool, index: i32, device: &QString);
        #[qinvokable]
        fn test_audio(self: &QuickModel, name: &QString);
        #[qinvokable]
        fn set_overamplification(self: Pin<&mut QuickModel>, on: bool);
        /// Read everything again.
        #[qinvokable]
        fn refresh(self: &QuickModel);
        #[qinvokable]
        fn close_panel(self: Pin<&mut QuickModel>);
        #[qinvokable]
        fn lock(self: &QuickModel);
    }

    impl cxx_qt::Threading for QuickModel {}
    impl cxx_qt::Initialize for QuickModel {}
}

/// The sound outputs as JSON for the drawer: the one in use is marked.
fn outputs_json() -> String {
    let (all, current) = run::sound_outputs();
    outputs_list(&all, &current).to_string()
}

fn outputs_list(all: &[(String, String)], current: &str) -> serde_json::Value {
    all.iter()
        .map(|(name, text)| json!({ "name": name, "text": text, "current": name == current }))
        .collect()
}

/// Single background worker that always applies only the latest queued value in order,
/// preventing subprocess storms and out-of-order races during smooth slider drags.
struct LatestWorker<T: Send + 'static> {
    state: Arc<(Mutex<Option<T>>, Condvar)>,
}

impl<T: Send + 'static> LatestWorker<T> {
    fn spawn(mut apply: impl FnMut(T) + Send + 'static) -> Self {
        let state = Arc::new((Mutex::new(None), Condvar::new()));
        let worker = Arc::clone(&state);
        std::thread::spawn(move || loop {
            let item = {
                let mut guard = worker.0.lock().unwrap_or_else(|e| e.into_inner());
                while guard.is_none() {
                    guard = worker.1.wait(guard).unwrap_or_else(|e| e.into_inner());
                }
                guard.take().unwrap()
            };
            apply(item);
        });
        Self { state }
    }

    fn send(&self, item: T) {
        let mut guard = self.state.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(item);
        self.state.1.notify_one();
    }
}

fn volume_worker() -> &'static LatestWorker<(i32, bool)> {
    static WORKER: OnceLock<LatestWorker<(i32, bool)>> = OnceLock::new();
    WORKER.get_or_init(|| {
        LatestWorker::spawn(|(level, unmute)| {
            if unmute {
                run::output("wpctl", &["set-mute", SINK, "0"]);
            }
            run::output("wpctl", &["set-volume", SINK, &format!("{level}%")]);
        })
    })
}

fn brightness_worker() -> &'static LatestWorker<i32> {
    static WORKER: OnceLock<LatestWorker<i32>> = OnceLock::new();
    WORKER.get_or_init(|| {
        LatestWorker::spawn(|level| {
            run::output("brightnessctl", &["-q", "-c", "backlight", "set", &format!("{level}%")]);
        })
    })
}

const SLIDER_SETTLE: Duration = Duration::from_millis(800);

#[derive(Default)]
pub struct QuickRust {
    tiles: QString,
    tile_config: QString,
    battery: QString,
    mpris_json: QString,
    volume: i32,
    muted: bool,
    brightness: i32,
    spot: QString,
    open: bool,
    mode: QString,
    wifi_list: QString,
    net_connected: QString,
    airplane: bool,
    bt_list: QString,
    bt_discoverable: bool,
    sound_list: QString,
    audio_json: QString,
    battery_json: QString,
    drawer_busy: bool,
    drawer_status: QString,
    seen: Readings,
    last_volume_edit: Option<Instant>,
    last_brightness_edit: Option<Instant>,
}

/// Split an `nmcli -t` line on unescaped `:` separators.
fn nmcli_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    out.push(cur);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WifiEntry {
    ssid: String,
    uuid: String,
    connected: bool,
    known: bool,
    autoconnect: bool,
    in_range: bool,
    signal: i32,
    security: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BtEntry {
    address: String,
    name: String,
    connected: bool,
    paired: bool,
    icon: &'static str,
    battery: Option<u32>,
}

struct SavedWifi {
    uuid: String,
    active: bool,
    autoconnect: bool,
    name: String,
}

fn parse_wifi_entries(saved_text: &str, scan_text: &str) -> Vec<WifiEntry> {
    let mut saved: Vec<SavedWifi> = Vec::new();
    for line in saved_text.lines() {
        let f = nmcli_fields(line);
        if f.len() >= 5 && (f[1] == "802-11-wireless" || f[1] == "wifi") {
            saved.push(SavedWifi {
                uuid: f[0].clone(),
                active: f[2] == "yes",
                autoconnect: f[3] == "yes",
                name: f[4].clone(),
            });
        } else if f.len() == 4 && (f[1] == "802-11-wireless" || f[1] == "wifi") {
            saved.push(SavedWifi {
                uuid: f[0].clone(),
                active: f[2] == "yes",
                autoconnect: true,
                name: f[3].clone(),
            });
        }
    }

    let mut entries: Vec<WifiEntry> = Vec::new();
    for line in scan_text.lines() {
        let f = nmcli_fields(line);
        if f.len() < 4 {
            continue;
        }
        let in_use = f[0] == "*";
        let signal = f[1].trim().parse::<i32>().unwrap_or(0);
        let sec = f[2].trim().to_string();
        let ssid = f[3].trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let saved_match = saved.iter().find(|s| s.name == ssid);
        if let Some(existing) = entries.iter_mut().find(|e| e.ssid == ssid) {
            if in_use {
                existing.connected = true;
            }
            if signal > existing.signal {
                existing.signal = signal;
            }
            continue;
        }
        entries.push(WifiEntry {
            uuid: saved_match.map_or_else(String::new, |s| s.uuid.clone()),
            connected: in_use || saved_match.is_some_and(|s| s.active),
            known: saved_match.is_some(),
            autoconnect: saved_match.is_some_and(|s| s.autoconnect),
            in_range: true,
            signal,
            security: sec,
            ssid,
        });
    }

    // Include connected/saved networks even if temporarily absent from the scan cache.
    for s in saved {
        if !s.name.is_empty() && !entries.iter().any(|e| e.ssid == s.name) {
            entries.push(WifiEntry {
                ssid: s.name,
                uuid: s.uuid,
                connected: s.active,
                known: true,
                autoconnect: s.autoconnect,
                in_range: false,
                signal: 0,
                security: String::new(),
            });
        }
    }

    entries.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.known.cmp(&a.known))
            .then_with(|| b.in_range.cmp(&a.in_range))
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    entries
}

fn wifi_entries_json(entries: &[WifiEntry]) -> String {
    let items: Vec<_> = entries
        .iter()
        .map(|e| {
            let sec_kind = match wifi::security(&e.security) {
                Security::Open => "open",
                Security::Psk => "psk",
                Security::Sae => "sae",
                Security::Other => "other",
            };
            json!({
                "ssid": e.ssid,
                "uuid": e.uuid,
                "connected": e.connected,
                "known": e.known,
                "autoconnect": e.autoconnect,
                "inRange": e.in_range,
                "signal": e.signal,
                "security": sec_kind,
                "securityLabel": if sec_kind == "open" { "Open" } else if e.security.is_empty() { "Saved" } else { e.security.as_str() },
            })
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

fn read_wifi_entries(rescan: bool) -> Vec<WifiEntry> {
    if rescan {
        let _ = run::output("nmcli", &["device", "wifi", "rescan"]);
    }
    let saved = run::output("nmcli", &["-t", "-f", "UUID,TYPE,ACTIVE,AUTOCONNECT,NAME", "connection", "show"]).unwrap_or_default();
    let scan = run::output("nmcli", &["-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list"]).unwrap_or_default();
    parse_wifi_entries(&saved, &scan)
}

fn read_wifi_json(rescan: bool) -> String {
    wifi_entries_json(&read_wifi_entries(rescan))
}

/// True when NetworkManager has Wi-Fi hardware turned on and we should trigger a background
/// `nmcli device wifi rescan` automatically (first login or empty available scan cache, subject
/// to a 20 s cooldown so open popups never spam rescans when no APs exist nearby).
fn should_auto_rescan_wifi(entries: &[WifiEntry]) -> bool {
    let any_available = entries.iter().any(|e| !e.connected && e.signal > 0);
    if any_available && WIFI_SCANNED_ONCE.load(Ordering::Relaxed) {
        return false;
    }
    let radio = run::output("nmcli", &["radio", "wifi"]).unwrap_or_default();
    if !radio.trim().eq_ignore_ascii_case("enabled") {
        return false;
    }
    let devs = run::output("nmcli", &["-t", "-f", "TYPE", "device"]).unwrap_or_default();
    if !devs.lines().any(|l| l.trim() == "wifi") {
        return false;
    }
    let mut last = LAST_WIFI_AUTOSCAN.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
        return false;
    }
    *last = Some(Instant::now());
    WIFI_SCANNED_ONCE.store(true, Ordering::Relaxed);
    true
}

static WIFI_SCANNED_ONCE: AtomicBool = AtomicBool::new(false);
static LAST_WIFI_AUTOSCAN: Mutex<Option<Instant>> = Mutex::new(None);

fn reset_wifi_autoscan_cooldown() {
    WIFI_SCANNED_ONCE.store(false, Ordering::Relaxed);
    if let Ok(mut last) = LAST_WIFI_AUTOSCAN.lock() {
        *last = None;
    }
}

fn valid_bt_mac(addr: &str) -> bool {
    addr.len() == 17
        && addr.as_bytes().iter().enumerate().all(|(i, &b)| {
            if i % 3 == 2 { b == b':' } else { b.is_ascii_hexdigit() }
        })
}

fn valid_iface(dev: &str) -> bool {
    !dev.is_empty()
        && dev.len() <= 15
        && !dev.starts_with('-')
        && !dev.starts_with('.')
        && dev.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn finish_wifi_action(thread: CxxQtThread<qobject::QuickModel>, msg: String) {
    let json = read_wifi_json(false);
    let (connected, airplane) = read_connected_networks();
    let thread2 = thread.clone();
    let _ = thread.queue(move |mut model| {
        model.as_mut().set_wifi_list(QString::from(json.as_str()));
        model.as_mut().set_net_connected(QString::from(connected.as_str()));
        model.as_mut().set_airplane(airplane);
        model.as_mut().set_drawer_busy(false);
        model.as_mut().set_drawer_status(QString::from(msg.as_str()));
    });
    read(thread2);
}

fn parse_bt_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, ' ');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("Device"), Some(addr), Some(name)) if valid_bt_mac(addr) => {
                    Some((addr.to_string(), name.to_string()))
                }
                _ => None,
            }
        })
        .collect()
}

fn bt_icon_for(raw: &str) -> &'static str {
    match raw.trim() {
        "audio-headphones" | "audio-headset" => "audio-headphones-symbolic",
        "audio-card" | "audio-speakers" => "audio-speakers-symbolic",
        "input-gaming" => "input-gaming-symbolic",
        "input-keyboard" => "input-keyboard-symbolic",
        "input-mouse" | "input-tablet" => "input-mouse-symbolic",
        "phone" | "multimedia-player" => "phone-symbolic",
        "computer" => "computer-symbolic",
        _ => "bluetooth-active-symbolic",
    }
}

/// Extract `(connected, paired, icon, battery_pct)` from `bluetoothctl info -- <MAC>`.
fn parse_bt_info(info: &str) -> (bool, bool, &'static str, Option<u32>) {
    let mut connected = false;
    let mut paired = false;
    let mut icon = "bluetooth-active-symbolic";
    let mut battery = None;
    for line in info.lines() {
        let trimmed = line.trim();
        if trimmed == "Connected: yes" {
            connected = true;
        } else if trimmed == "Paired: yes" {
            paired = true;
        } else if let Some(rest) = trimmed.strip_prefix("Icon:") {
            icon = bt_icon_for(rest);
        } else if let Some(rest) = trimmed.strip_prefix("Battery Percentage:") {
            // Format: `0x55 (85)` or `85`
            let pct = if let Some((_, inside)) = rest.split_once('(') {
                inside.trim_end_matches(')').trim().parse::<u32>().ok()
            } else {
                let s = rest.trim();
                s.strip_prefix("0x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| s.parse::<u32>().ok())
            };
            battery = pct.map(|p| p.min(100));
        }
    }
    (connected, paired, icon, battery)
}

fn read_bt_snapshot(scan: bool) -> (String, bool) {
    if scan {
        let _ = run::output("timeout", &["8", "bluetoothctl", "--timeout", "6", "scan", "on"]);
    }
    let show_text = run::output("bluetoothctl", &["show"]).unwrap_or_default();
    let discoverable = show_text.lines().any(|l| l.trim() == "Discoverable: yes");
    let list_text = run::output("bluetoothctl", &["devices"]).unwrap_or_default();
    let mut entries: Vec<BtEntry> = parse_bt_devices(&list_text)
        .into_iter()
        .map(|(address, name)| {
            let info = run::output("bluetoothctl", &["info", "--", &address]).unwrap_or_default();
            let (connected, paired, icon, battery) = parse_bt_info(&info);
            BtEntry {
                address,
                name,
                connected,
                paired,
                icon,
                battery,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.cmp(&b.name))
    });
    let items: Vec<_> = entries
        .iter()
        .map(|e| {
            json!({
                "address": e.address,
                "name": e.name,
                "connected": e.connected,
                "paired": e.paired,
                "icon": e.icon,
                "battery": e.battery,
            })
        })
        .collect();
    (serde_json::Value::Array(items).to_string(), discoverable)
}

/// The tiles' JSON for `r`.
pub fn tiles(r: &Readings, quiet: bool) -> String {
    let word = |on: bool| if on { "On" } else { "Off" };
    let switch = |on: Option<bool>, icon: &str| json!({ "on": on, "text": on.map_or("Not available", word), "icon": icon });
    let power = match r.power() {
        Some(p) => json!({ "on": p != "power-saver", "text": quick::profile_name(p), "icon": format!("power-profile-{p}-symbolic") }),
        None => json!({ "on": null, "text": "Not available", "icon": "power-profile-balanced-symbolic" }),
    };
    json!({
        "wifi": switch(r.wifi, "network-wireless-symbolic"),
        "bluetooth": switch(r.bluetooth, "bluetooth-active-symbolic"),
        "night": { "on": r.night.as_ref().map(|n| n.1), "text": r.night_text(), "icon": "weather-clear-night-symbolic" },
        "quiet": { "on": quiet, "text": word(quiet), "icon": "valkyrie-bell-off-symbolic" },
        "power": power,
    })
    .to_string()
}

fn spot_json() -> QString {
    match taskbar::spot("quick") {
        Some(spot) => QString::from(json!({ "left": spot.left, "right": spot.right, "above": spot.above }).to_string().as_str()),
        None => QString::default(),
    }
}

fn show(mut model: Pin<&mut qobject::QuickModel>, r: Readings) {
    let settings = Settings::load();
    let quiet = settings.do_not_disturb_active(odin::fullscreen_focused());
    model.as_mut().set_tiles(QString::from(tiles(&r, quiet).as_str()));
    let tile_config = json!({ "order": settings.quick_tiles }).to_string();
    model.as_mut().set_tile_config(QString::from(tile_config.as_str()));
    let battery = r.battery.map(|(level, charging)| format!("{level}%{}", if charging { " ⚡" } else { "" }));
    model.as_mut().set_battery(QString::from(battery.unwrap_or_default().as_str()));
    model.as_mut().rust_mut().get_mut().seen = r;
}

fn show_levels(mut model: Pin<&mut qobject::QuickModel>, volume: Option<(u32, bool)>, brightness: Option<u32>) {
    let volume_fresh = model.as_ref().rust().last_volume_edit.is_some_and(|t| t.elapsed() < SLIDER_SETTLE);
    if !volume_fresh {
        if let Some((level, muted)) = volume {
            model.as_mut().set_volume(level.min(100) as i32);
            model.as_mut().set_muted(muted);
        }
    }
    let brightness_fresh = model.as_ref().rust().last_brightness_edit.is_some_and(|t| t.elapsed() < SLIDER_SETTLE);
    if !brightness_fresh {
        model.as_mut().set_brightness(brightness.map_or(-1, |b| b as i32));
    }
}

/// Read everything off the interface thread, then show it.
fn read(thread: CxxQtThread<qobject::QuickModel>) {
    std::thread::spawn(move || {
        let (r, volume, brightness) = std::thread::scope(|s| {
            let r = s.spawn(quick::read_all);
            let vol = s.spawn(run::volume);
            let bri = s.spawn(quick::brightness);
            (
                r.join().unwrap_or_default(),
                vol.join().ok().flatten(),
                bri.join().ok().flatten(),
            )
        });
        let _ = thread.queue(move |mut model| {
            show(model.as_mut(), r);
            show_levels(model, volume, brightness);
        });
    });
}

fn format_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec < 1024.0 {
        format!("{:.0} B/s", bytes_per_sec.max(0.0))
    } else if bytes_per_sec < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    }
}

fn net_rates(device: &str) -> (String, String) {
    static SAMPLES: OnceLock<Mutex<HashMap<String, (u64, u64, Instant)>>> = OnceLock::new();
    let rx: u64 = fs::read_to_string(format!("/sys/class/net/{device}/statistics/rx_bytes"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let tx: u64 = fs::read_to_string(format!("/sys/class/net/{device}/statistics/tx_bytes"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let now = Instant::now();
    let map = SAMPLES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let (rx_bps, tx_bps) = match guard.insert(device.to_string(), (rx, tx, now)) {
        Some((prev_rx, prev_tx, prev_t)) => {
            let dt = now.duration_since(prev_t).as_secs_f64().max(0.1);
            (rx.saturating_sub(prev_rx) as f64 / dt, tx.saturating_sub(prev_tx) as f64 / dt)
        }
        None => (0.0, 0.0),
    };
    (format_rate(rx_bps), format_rate(tx_bps))
}

fn read_connected_networks() -> (String, bool) {
    let active = run::output("nmcli", &["-t", "-f", "NAME,UUID,TYPE,DEVICE,AUTOCONNECT", "connection", "show", "--active"])
        .unwrap_or_default();
    let mut items = Vec::new();
    for line in active.lines() {
        let fields = nmcli_fields(line);
        if fields.len() < 4 {
            continue;
        }
        let (name, uuid, kind, device) = (&fields[0], &fields[1], &fields[2], &fields[3]);
        let autoconnect = fields.get(4).is_some_and(|v| v == "yes");
        if !matches!(kind.as_str(), "802-3-ethernet" | "802-11-wireless") || !valid_iface(device) {
            continue;
        }
        let is_wifi = kind == "802-11-wireless";
        let (rx_rate, tx_rate) = net_rates(device);
        let detail = run::output("nmcli", &["-t", "device", "show", "--", device]).unwrap_or_default();
        let mut ip = String::new();
        let mut mac = std::fs::read_to_string(format!("/sys/class/net/{device}/address"))
            .map(|s| s.trim().to_uppercase())
            .unwrap_or_default();
        let mut speed = std::fs::read_to_string(format!("/sys/class/net/{device}/speed"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .filter(|&mb| mb > 0)
            .map(|mb| format!("{mb} Mb/s"))
            .unwrap_or_default();
        for dline in detail.lines() {
            if ip.is_empty() {
                if let Some(v) = dline.strip_prefix("IP4.ADDRESS[1]:") {
                    ip = v.split('/').next().unwrap_or(v).trim().to_string();
                }
            }
            if mac.is_empty() {
                if let Some(v) = dline.strip_prefix("GENERAL.HWADDR:") {
                    mac = v.replace("\\:", ":").trim().to_string();
                }
            }
            if speed.is_empty() {
                if let Some(v) = dline.strip_prefix("WIRED-PROPERTIES.SPEED:") {
                    speed = v.trim().to_string();
                }
            }
        }
        items.push(json!({
            "name": name,
            "uuid": uuid,
            "kind": if is_wifi { "wifi" } else { "wired" },
            "autoconnect": autoconnect,
            "device": device,
            "rx": rx_rate,
            "tx": tx_rate,
            "ip": ip,
            "mac": mac,
            "speed": speed,
        }));
    }
    let radio = run::output("nmcli", &["-t", "-f", "WIFI,WWAN-HW,WWAN", "radio"]).unwrap_or_default();
    let rfields: Vec<&str> = radio.trim().split(':').collect();
    let airplane = rfields.len() >= 3
        && rfields[0].eq_ignore_ascii_case("disabled")
        && (rfields[2].eq_ignore_ascii_case("disabled") || rfields[1].eq_ignore_ascii_case("missing"));
    (serde_json::Value::Array(items).to_string(), airplane)
}

/// What the battery popup shows. Power modes come in the order saver, balanced, performance.
pub fn battery_json(details: Option<&quick::BatteryDetails>, profile: Option<&str>, profiles: &[String]) -> String {
    let modes: Vec<_> = ["power-saver", "balanced", "performance"]
        .into_iter()
        .filter(|p| profiles.iter().any(|a| a == p))
        .map(|p| json!({ "id": p, "name": quick::profile_name(p), "icon": format!("power-profile-{p}-symbolic") }))
        .collect();
    let time = details.and_then(|d| {
        let left = quick::duration_text(d.minutes?);
        match d.status.as_str() {
            "Charging" => Some(format!("{left} until full")),
            "Discharging" => Some(format!("{left} left")),
            _ => None,
        }
    });
    let status = details.map(|d| match d.status.as_str() {
        "Charging" => "Charging",
        "Discharging" => "On battery",
        "Full" => "Fully charged",
        "Not charging" => "Plugged in, not charging",
        _ => "Plugged in",
    });
    json!({
        "present": details.is_some(),
        "level": details.map(|d| d.level),
        "status": status,
        "time": time,
        "health": details.and_then(|d| d.health),
        "watts": details.and_then(|d| d.watts),
        "profile": if modes.is_empty() { None } else { profile },
        "profiles": modes,
    })
    .to_string()
}

fn read_audio_json() -> String {
    serde_json::to_string(&audio::snapshot()).unwrap_or_else(|_| "{}".into())
}

impl cxx_qt::Initialize for qobject::QuickModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let daemon = DAEMON.load(Ordering::Relaxed);
        let start = *START_MODE.lock().unwrap_or_else(|e| e.into_inner());
        self.as_mut().set_mode(QString::from(start));
        self.as_mut().set_brightness(-1);
        show(self.as_mut(), Readings::default());
        self.as_mut().set_spot(spot_json());

        // Pre-warm readings (and network scan cache on daemon start) in the background so the first open shows real values.
        read(self.qt_thread());
        if daemon {
            let prewarm_thread = self.qt_thread();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1800));
                let (connected, airplane) = read_connected_networks();
                let mut entries = read_wifi_entries(false);
                if !airplane && should_auto_rescan_wifi(&entries) {
                    let _ = run::output("nmcli", &["device", "wifi", "rescan"]);
                    std::thread::sleep(Duration::from_millis(1500));
                    entries = read_wifi_entries(false);
                }
                let wifi = wifi_entries_json(&entries);
                let _ = prewarm_thread.queue(move |mut model| {
                    model.as_mut().set_net_connected(QString::from(connected.as_str()));
                    model.as_mut().set_airplane(airplane);
                    model.as_mut().set_wifi_list(QString::from(wifi.as_str()));
                });
            });
        }

        if !daemon {
            once::send("launcher", "close");
            if !once::send("notify", "close") {
                crate::taskbar::ask_notifications("CloseCentre".into());
            }
            if start == "audio" {
                self.as_mut().load_audio();
            } else if start == "networks" {
                self.as_mut().load_networks(false);
            } else if start == "bluetooth" {
                self.as_mut().load_bluetooth(false);
            } else if start == "battery" {
                self.as_mut().load_battery();
            }
            self.as_mut().set_open(true);
        }

        let thread = self.qt_thread();
        once::listen("quick", move |cmd| {
            let _ = thread.queue(move |model| model.handle_command(cmd.trim()));
        });
    }
}

impl qobject::QuickModel {
    fn handle_command(mut self: Pin<&mut Self>, cmd: &str) {
        let target = match cmd {
            "close" => {
                self.set_open(false);
                return;
            }
            "audio" => "audio",
            "networks" => "networks",
            "bluetooth" => "bluetooth",
            "battery" => "battery",
            _ => "quick",
        };
        if *self.open() && (cmd == "toggle" || self.mode().to_string() == target) {
            self.set_open(false);
            return;
        }
        once::send("launcher", "close");
        if !once::send("notify", "close") {
            crate::taskbar::ask_notifications("CloseCentre".into());
        }
        self.as_mut().set_spot(spot_json());
        self.as_mut().set_mode(QString::from(target));
        self.as_mut().set_drawer_status(QString::default());
        let seen = self.as_ref().rust().seen.clone();
        show(self.as_mut(), seen);
        read(self.qt_thread());
        if target == "audio" {
            self.as_mut().load_audio();
        } else if target == "networks" {
            self.as_mut().load_networks(false);
        } else if target == "bluetooth" {
            self.as_mut().load_bluetooth(false);
        } else if target == "battery" {
            self.as_mut().load_battery();
        }
        self.set_open(true);
    }

    fn toggle(mut self: Pin<&mut Self>, which: &QString) {
        let mut guess = self.seen.clone();
        match which.to_string().as_str() {
            "wifi" => {
                let on = guess.wifi == Some(true);
                run::start("nmcli", &["radio", "wifi", if on { "off" } else { "on" }]);
                guess.wifi = Some(!on);
                if !on {
                    reset_wifi_autoscan_cooldown();
                    let t = self.qt_thread();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1600));
                        let _ = t.queue(|model| model.load_networks(true));
                    });
                }
            }
            "bluetooth" => {
                let on = guess.bluetooth == Some(true);
                run::start("bluetoothctl", &["power", if on { "off" } else { "on" }]);
                guess.bluetooth = Some(!on);
                if !on {
                    let t = self.qt_thread();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1200));
                        let _ = t.queue(|model| model.load_bluetooth(false));
                    });
                }
            }
            "night" => {
                let warm = guess.night.as_ref().is_some_and(|(_, warm)| *warm);
                odin::display(if warm { "night off" } else { "night on" });
                guess.night = Some((if warm { "off" } else { "on" }.to_string(), !warm));
            }
            "quiet" => {
                let fullscreen = odin::fullscreen_focused();
                config::update(|s| s.toggle_do_not_disturb(fullscreen));
            }
            "power" => {
                let current = guess.profile.clone().unwrap_or_default();
                let Some(next) = quick::next_profile(&current, &guess.profiles) else { return };
                run::start("powerprofilesctl", &["set", &next]);
                guess.profile = Some(next);
            }
            _ => return,
        }
        show(self.as_mut(), guess);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            read(thread);
        });
    }

    fn change_volume(mut self: Pin<&mut Self>, level: i32) {
        let level = level.clamp(0, 100);
        let unmute = *self.muted();
        self.as_mut().rust_mut().get_mut().last_volume_edit = Some(Instant::now());
        self.as_mut().set_volume(level);
        if unmute {
            self.as_mut().set_muted(false);
        }
        volume_worker().send((level, unmute));
    }

    fn toggle_mute(&self) {
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            run::output("wpctl", &["set-mute", SINK, "toggle"]);
            let volume = run::volume();
            let _ = thread.queue(move |mut model| {
                model.as_mut().rust_mut().get_mut().last_volume_edit = None;
                let brightness = *model.brightness();
                show_levels(model, volume, u32::try_from(brightness).ok());
            });
        });
    }

    fn change_brightness(mut self: Pin<&mut Self>, level: i32) {
        let level = level.clamp(1, 100);
        self.as_mut().rust_mut().get_mut().last_brightness_edit = Some(Instant::now());
        self.as_mut().set_brightness(level);
        brightness_worker().send(level);
    }

    fn load_wifi(mut self: Pin<&mut Self>, rescan: bool) {
        self.as_mut().set_drawer_busy(true);
        if rescan {
            self.as_mut().set_drawer_status(QString::from("Scanning for Wi-Fi networks…"));
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let mut entries = read_wifi_entries(rescan);
            let auto_scan = !rescan && should_auto_rescan_wifi(&entries);
            if auto_scan {
                let t_status = thread.clone();
                let _ = t_status.queue(|mut model| {
                    model.as_mut().set_drawer_status(QString::from("Scanning for Wi-Fi networks…"));
                });
                let _ = run::output("nmcli", &["device", "wifi", "rescan"]);
                std::thread::sleep(Duration::from_millis(1500));
                entries = read_wifi_entries(false);
            }
            let json = wifi_entries_json(&entries);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_wifi_list(QString::from(json.as_str()));
                model.as_mut().set_drawer_busy(false);
                if rescan || auto_scan {
                    model.as_mut().set_drawer_status(QString::default());
                }
            });
        });
    }

    fn wifi_connect(
        mut self: Pin<&mut Self>,
        ssid: &QString,
        uuid: &QString,
        security: &QString,
        password: &QString,
    ) {
        let ssid = ssid.to_string();
        let uuid = uuid.to_string();
        let sec = match security.to_string().as_str() {
            "open" => Security::Open,
            "sae" => Security::Sae,
            "other" => Security::Other,
            _ => Security::Psk,
        };
        let password = password.to_string();
        if uuid.is_empty() && sec != Security::Open {
            if let Err(msg) = wifi::check_password(sec, &password) {
                self.as_mut().set_drawer_status(QString::from(msg));
                return;
            }
        }
        self.as_mut().set_drawer_busy(true);
        self.as_mut().set_drawer_status(QString::from(format!("Connecting to {ssid}…").as_str()));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = if !uuid.is_empty() {
                wifi::connect_saved(&uuid)
            } else if sec == Security::Open {
                wifi::connect_open(&ssid)
            } else {
                wifi::join(&ssid, sec, &password, false, None)
            };
            let msg = match res {
                Outcome::Connected => format!("Connected to {ssid}"),
                Outcome::WrongPassword => "Wrong Wi-Fi password".to_string(),
                Outcome::Failed(e) => e,
            };
            finish_wifi_action(thread, msg);
        });
    }

    fn wifi_disconnect(mut self: Pin<&mut Self>, uuid: &QString, ssid: &QString) {
        let uuid = uuid.to_string();
        let ssid = ssid.to_string();
        self.as_mut().set_drawer_busy(true);
        self.as_mut().set_drawer_status(QString::from(format!("Disconnecting {ssid}…").as_str()));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ok = if wifi::valid_uuid(&uuid) {
                run::output("nmcli", &["connection", "down", "uuid", &uuid]).is_some()
            } else if !ssid.is_empty() && !ssid.starts_with('-') && !ssid.chars().any(char::is_control) {
                run::output("nmcli", &["connection", "down", "id", &ssid]).is_some()
            } else {
                false
            };
            let msg = if ok { format!("Disconnected {ssid}") } else { format!("Could not disconnect {ssid}") };
            finish_wifi_action(thread, msg);
        });
    }

    fn wifi_set_autoconnect(mut self: Pin<&mut Self>, uuid: &QString, ssid: &QString, enabled: bool) {
        let uuid = uuid.to_string();
        let ssid = ssid.to_string();
        self.as_mut().set_drawer_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let msg = match wifi::set_autoconnect(&uuid, enabled) {
                Outcome::Connected => {
                    if enabled {
                        format!("Auto-connect enabled for {ssid}")
                    } else {
                        format!("Auto-connect disabled for {ssid}")
                    }
                }
                Outcome::WrongPassword => "Could not change auto-connect".to_string(),
                Outcome::Failed(e) => e,
            };
            finish_wifi_action(thread, msg);
        });
    }

    fn wifi_forget(mut self: Pin<&mut Self>, uuid: &QString, ssid: &QString) {
        let uuid = uuid.to_string();
        let ssid = ssid.to_string();
        self.as_mut().set_drawer_busy(true);
        self.as_mut().set_drawer_status(QString::from(format!("Forgetting {ssid}…").as_str()));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let msg = match wifi::forget_saved(&uuid) {
                Outcome::Connected => format!("Forgot {ssid}"),
                Outcome::WrongPassword => format!("Could not forget {ssid}"),
                Outcome::Failed(e) => e,
            };
            finish_wifi_action(thread, msg);
        });
    }

    fn load_bluetooth(mut self: Pin<&mut Self>, scan: bool) {
        static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
        if !scan && IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        if scan {
            IN_FLIGHT.store(true, Ordering::Release);
            self.as_mut().set_drawer_busy(true);
            self.as_mut().set_drawer_status(QString::from("Scanning for Bluetooth devices…"));
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let (json, discoverable) = read_bt_snapshot(scan);
            IN_FLIGHT.store(false, Ordering::Release);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_bt_list(QString::from(json.as_str()));
                model.as_mut().set_bt_discoverable(discoverable);
                if scan {
                    model.as_mut().set_drawer_busy(false);
                    model.as_mut().set_drawer_status(QString::default());
                }
            });
        });
    }

    fn bt_toggle(mut self: Pin<&mut Self>, address: &QString, connect: bool, paired: bool) {
        let addr = address.to_string();
        if !valid_bt_mac(&addr) {
            self.as_mut().set_drawer_status(QString::from("Invalid Bluetooth address"));
            return;
        }
        self.as_mut().set_drawer_busy(true);
        self.as_mut().set_drawer_status(QString::from(if connect { "Connecting…" } else { "Disconnecting…" }));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ok = if !connect {
                run::output("timeout", &["15", "bluetoothctl", "disconnect", "--", &addr]).is_some()
            } else if paired {
                run::output("timeout", &["15", "bluetoothctl", "connect", "--", &addr]).is_some()
            } else {
                let _ = run::output("timeout", &["15", "bluetoothctl", "pair", "--", &addr]);
                let _ = run::output("timeout", &["10", "bluetoothctl", "trust", "--", &addr]);
                run::output("timeout", &["15", "bluetoothctl", "connect", "--", &addr]).is_some()
            };
            let msg = if ok {
                if connect { "Connected" } else { "Disconnected" }
            } else {
                "Bluetooth device did not answer"
            };
            let (json, discoverable) = read_bt_snapshot(false);
            let thread2 = thread.clone();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_bt_list(QString::from(json.as_str()));
                model.as_mut().set_bt_discoverable(discoverable);
                model.as_mut().set_drawer_busy(false);
                model.as_mut().set_drawer_status(QString::from(msg));
            });
            read(thread2);
        });
    }

    fn bt_remove(mut self: Pin<&mut Self>, address: &QString) {
        let addr = address.to_string();
        if !valid_bt_mac(&addr) {
            self.as_mut().set_drawer_status(QString::from("Invalid Bluetooth address"));
            return;
        }
        self.as_mut().set_drawer_busy(true);
        self.as_mut().set_drawer_status(QString::from("Removing device…"));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ok = run::output("timeout", &["15", "bluetoothctl", "remove", "--", &addr]).is_some();
            let msg = if ok { "Device removed" } else { "Could not remove device" };
            let (json, discoverable) = read_bt_snapshot(false);
            let thread2 = thread.clone();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_bt_list(QString::from(json.as_str()));
                model.as_mut().set_bt_discoverable(discoverable);
                model.as_mut().set_drawer_busy(false);
                model.as_mut().set_drawer_status(QString::from(msg));
            });
            read(thread2);
        });
    }

    fn bt_set_discoverable(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().set_bt_discoverable(on);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let _ = run::output("bluetoothctl", &["discoverable", if on { "on" } else { "off" }]);
            let show_text = run::output("bluetoothctl", &["show"]).unwrap_or_default();
            let actual = show_text.lines().any(|l| l.trim() == "Discoverable: yes");
            let _ = thread.queue(move |mut model| model.as_mut().set_bt_discoverable(actual));
        });
    }

    fn load_outputs(self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let json = outputs_json();
            let _ = thread.queue(move |mut model| model.as_mut().set_sound_list(QString::from(json.as_str())));
        });
    }

    fn set_output(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        self.as_mut().set_drawer_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ok = run::set_sound_output(&name);
            let json = outputs_json();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_sound_list(QString::from(json.as_str()));
                model.as_mut().set_drawer_busy(false);
                if !ok {
                    model.as_mut().set_drawer_status(QString::from("Could not switch the sound output"));
                }
                // The new output has its own volume.
                model.as_mut().rust_mut().get_mut().last_volume_edit = None;
                read(model.qt_thread());
            });
        });
    }

    fn clear_drawer_status(mut self: Pin<&mut Self>) {
        self.as_mut().set_drawer_status(QString::default());
    }

    fn switch_mode(mut self: Pin<&mut Self>, mode: &QString) {
        let target = mode.to_string();
        self.as_mut().set_mode(QString::from(target.as_str()));
        self.as_mut().set_drawer_status(QString::default());
        if target == "audio" {
            self.as_mut().load_audio();
        } else if target == "networks" {
            self.as_mut().load_networks(false);
        } else if target == "bluetooth" {
            self.as_mut().load_bluetooth(false);
        } else if target == "battery" {
            self.as_mut().load_battery();
        }
    }

    fn load_networks(mut self: Pin<&mut Self>, rescan: bool) {
        static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
        if !rescan && IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        if rescan {
            IN_FLIGHT.store(true, Ordering::Release);
            self.as_mut().set_drawer_busy(true);
            self.as_mut().set_drawer_status(QString::from("Scanning for Wi-Fi networks…"));
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ((connected, airplane), entries) = std::thread::scope(|s| {
                let c = s.spawn(read_connected_networks);
                let w = s.spawn(|| read_wifi_entries(rescan));
                (c.join().unwrap_or_else(|_| ("[]".into(), false)), w.join().unwrap_or_default())
            });
            let wifi = wifi_entries_json(&entries);
            let auto_scan = !rescan && !airplane && should_auto_rescan_wifi(&entries);
            let t_initial = thread.clone();
            let _ = t_initial.queue(move |mut model| {
                model.as_mut().set_net_connected(QString::from(connected.as_str()));
                model.as_mut().set_airplane(airplane);
                model.as_mut().set_wifi_list(QString::from(wifi.as_str()));
                if auto_scan {
                    model.as_mut().set_drawer_busy(true);
                    model.as_mut().set_drawer_status(QString::from("Scanning for Wi-Fi networks…"));
                } else if rescan {
                    model.as_mut().set_drawer_busy(false);
                    model.as_mut().set_drawer_status(QString::default());
                }
            });
            if auto_scan {
                let _ = run::output("nmcli", &["device", "wifi", "rescan"]);
                std::thread::sleep(Duration::from_millis(1500));
                let fresh_wifi = read_wifi_json(false);
                IN_FLIGHT.store(false, Ordering::Release);
                let _ = thread.queue(move |mut model| {
                    model.as_mut().set_wifi_list(QString::from(fresh_wifi.as_str()));
                    model.as_mut().set_drawer_busy(false);
                    model.as_mut().set_drawer_status(QString::default());
                });
            } else {
                IN_FLIGHT.store(false, Ordering::Release);
            }
        });
    }

    fn toggle_airplane(mut self: Pin<&mut Self>) {
        let next = !*self.airplane();
        self.as_mut().set_airplane(next);
        if !next {
            reset_wifi_autoscan_cooldown();
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let _ = run::output("nmcli", &["radio", "all", if next { "off" } else { "on" }]);
            std::thread::sleep(Duration::from_millis(if next { 500 } else { 1500 }));
            let (connected, airplane) = read_connected_networks();
            let wifi = read_wifi_json(!next);
            let t2 = thread.clone();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_net_connected(QString::from(connected.as_str()));
                model.as_mut().set_airplane(airplane);
                model.as_mut().set_wifi_list(QString::from(wifi.as_str()));
            });
            read(t2);
        });
    }

    fn toggle_hotspot(mut self: Pin<&mut Self>) {
        self.as_mut().set_drawer_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let active = run::output("nmcli", &["-t", "-f", "NAME", "connection", "show", "--active"]).unwrap_or_default();
            let msg = if active.lines().any(|l| l.trim() == "Hotspot") {
                let _ = run::output("nmcli", &["connection", "down", "id", "Hotspot"]);
                "Hotspot stopped".to_string()
            } else {
                match run::output("nmcli", &["device", "wifi", "hotspot"]) {
                    Some(_) => "Hotspot started".to_string(),
                    None => "This Wi-Fi adapter could not start a hotspot".to_string(),
                }
            };
            let (connected, airplane) = read_connected_networks();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_net_connected(QString::from(connected.as_str()));
                model.as_mut().set_airplane(airplane);
                model.as_mut().set_drawer_busy(false);
                model.as_mut().set_drawer_status(QString::from(msg.as_str()));
            });
        });
    }

    fn load_battery(self: Pin<&mut Self>) {
        static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
        if IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let (details, profile, profiles) = std::thread::scope(|s| {
                let profile = s.spawn(|| run::output("powerprofilesctl", &["get"]).map(|t| t.trim().to_string()));
                let profiles = s.spawn(|| {
                    run::output("powerprofilesctl", &["list"]).map(|t| quick::parse_profiles(&t)).unwrap_or_default()
                });
                (quick::battery_details(), profile.join().ok().flatten(), profiles.join().unwrap_or_default())
            });
            let json = battery_json(details.as_ref(), profile.as_deref(), &profiles);
            IN_FLIGHT.store(false, Ordering::Release);
            let _ = thread.queue(move |mut model| model.as_mut().set_battery_json(QString::from(json.as_str())));
        });
    }

    fn set_profile(mut self: Pin<&mut Self>, profile: &QString) {
        let profile = profile.to_string();
        if !["power-saver", "balanced", "performance"].contains(&profile.as_str()) {
            return;
        }
        run::start("powerprofilesctl", &["set", &profile]);
        // Show the choice at once; the next reading confirms it.
        let mut guess = self.seen.clone();
        guess.profile = Some(profile.clone());
        show(self.as_mut(), guess);
        let mut shown: serde_json::Value = serde_json::from_str(&self.battery_json().to_string()).unwrap_or_default();
        if shown.is_object() {
            shown["profile"] = json!(profile);
            self.as_mut().set_battery_json(QString::from(shown.to_string().as_str()));
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            let _ = thread.queue(|model| model.load_battery());
        });
    }

    fn load_audio(self: Pin<&mut Self>) {
        static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
        if IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let json = read_audio_json();
            IN_FLIGHT.store(false, Ordering::Release);
            let _ = thread.queue(move |mut model| model.as_mut().set_audio_json(QString::from(json.as_str())));
        });
    }

    fn set_audio_default(self: Pin<&mut Self>, is_input: bool, name: &QString) {
        let name = name.to_string();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            if is_input {
                audio::set_default_input(&name);
            } else {
                audio::set_default_output(&name);
            }
            let json = read_audio_json();
            let out_json = outputs_json();
            let t2 = thread.clone();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_audio_json(QString::from(json.as_str()));
                model.as_mut().set_sound_list(QString::from(out_json.as_str()));
                model.as_mut().rust_mut().get_mut().last_volume_edit = None;
            });
            read(t2);
        });
    }

    fn set_audio_volume(self: Pin<&mut Self>, is_input: bool, name: &QString, level: i32) {
        static DEV_VOL: OnceLock<LatestWorker<(bool, String, u32)>> = OnceLock::new();
        let name = name.to_string();
        let level = level.clamp(0, 150) as u32;
        DEV_VOL
            .get_or_init(|| {
                LatestWorker::spawn(|(is_in, dev, pct): (bool, String, u32)| {
                    audio::set_device_volume(is_in, &dev, pct);
                })
            })
            .send((is_input, name, level));
    }

    fn set_audio_mute(self: Pin<&mut Self>, is_input: bool, name: &QString, muted: bool) {
        let name = name.to_string();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            audio::set_device_mute(is_input, &name, muted);
            let json = read_audio_json();
            let t2 = thread.clone();
            let _ = thread.queue(move |mut model| model.as_mut().set_audio_json(QString::from(json.as_str())));
            read(t2);
        });
    }

    fn set_audio_port(self: Pin<&mut Self>, is_input: bool, name: &QString, port: &QString) {
        let (name, port) = (name.to_string(), port.to_string());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            audio::set_device_port(is_input, &name, &port);
            let json = read_audio_json();
            let _ = thread.queue(move |mut model| model.as_mut().set_audio_json(QString::from(json.as_str())));
        });
    }

    fn set_stream_volume(self: Pin<&mut Self>, recording: bool, index: i32, level: i32) {
        static STREAM_VOL: OnceLock<LatestWorker<(bool, u32, u32)>> = OnceLock::new();
        let level = level.clamp(0, 150) as u32;
        if let Ok(idx) = u32::try_from(index) {
            STREAM_VOL
                .get_or_init(|| {
                    LatestWorker::spawn(|(rec, i, pct)| {
                        audio::set_stream_volume(rec, i, pct);
                    })
                })
                .send((recording, idx, level));
        }
    }

    fn set_stream_mute(self: Pin<&mut Self>, recording: bool, index: i32, muted: bool) {
        let Ok(idx) = u32::try_from(index) else { return };
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            audio::set_stream_mute(recording, idx, muted);
            let json = read_audio_json();
            let _ = thread.queue(move |mut model| model.as_mut().set_audio_json(QString::from(json.as_str())));
        });
    }

    fn move_stream(self: Pin<&mut Self>, recording: bool, index: i32, device: &QString) {
        let Ok(idx) = u32::try_from(index) else { return };
        let device = device.to_string();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            audio::move_stream(recording, idx, &device);
            let json = read_audio_json();
            let _ = thread.queue(move |mut model| model.as_mut().set_audio_json(QString::from(json.as_str())));
        });
    }

    fn test_audio(&self, name: &QString) {
        let name = name.to_string();
        std::thread::spawn(move || audio::test_output(&name));
    }

    fn set_overamplification(self: Pin<&mut Self>, on: bool) {
        config::update(|s| s.audio_overamplification = on);
        self.load_audio();
    }

    fn refresh(&self) {
        read(self.qt_thread());
        if !MPRIS_REFRESHING.swap(true, Ordering::Relaxed) {
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                let snapshot = crate::mpris::snapshot();
                let _ = thread.queue(move |model| model.set_mpris_json(QString::from(snapshot.as_str())));
                MPRIS_REFRESHING.store(false, Ordering::Relaxed);
            });
        }
    }

    fn mpris_action(&self, player: &QString, action: &QString) {
        let player = player.to_string();
        let action = action.to_string();
        std::thread::spawn(move || crate::mpris::action(&player, &action));
    }

    fn close_panel(self: Pin<&mut Self>) {
        self.set_open(false);
    }

    fn lock(&self) {
        odin::lock();
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_output_in_use_is_marked() {
        let all = [("alsa_output.speakers".to_string(), "Speakers".to_string()), ("bluez_output.aa".to_string(), "Headphones".to_string())];
        let list = super::outputs_list(&all, "bluez_output.aa");
        assert_eq!(list[0]["current"], false);
        assert_eq!(list[1]["current"], true);
        assert_eq!(list[1]["text"], "Headphones");
        assert_eq!(super::outputs_list(&[], "x").as_array().map(Vec::len), Some(0));
    }

    use super::*;

    #[test]
    fn tiles_say_what_is_missing() {
        let r = Readings {
            wifi: Some(true),
            profile: Some("performance".into()),
            profiles: vec!["performance".into()],
            ..Readings::default()
        };
        let t: serde_json::Value = serde_json::from_str(&tiles(&r, true)).unwrap();
        assert_eq!(t["wifi"]["on"], true);
        assert_eq!(t["bluetooth"]["on"], serde_json::Value::Null);
        assert_eq!(t["bluetooth"]["text"], "Not available");
        assert_eq!(t["quiet"]["text"], "On");
        assert_eq!(t["power"]["icon"], "power-profile-performance-symbolic");
    }

    #[test]
    fn battery_popup_lists_only_the_modes_there_are() {
        let details = quick::BatteryDetails {
            level: 64,
            status: "Discharging".into(),
            minutes: Some(125),
            health: Some(92),
            watts: Some(8.4),
        };
        let profiles = vec!["performance".to_string(), "balanced".to_string(), "power-saver".to_string()];
        let v: serde_json::Value = serde_json::from_str(&battery_json(Some(&details), Some("balanced"), &profiles)).unwrap();
        assert_eq!(v["level"], 64);
        assert_eq!(v["status"], "On battery");
        assert_eq!(v["time"], "2 h 05 min left");
        assert_eq!(v["profile"], "balanced");
        let ids: Vec<_> = v["profiles"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["power-saver", "balanced", "performance"]);
        // Without power-profiles-daemon: no modes, and no mode claimed.
        let v: serde_json::Value = serde_json::from_str(&battery_json(None, Some("balanced"), &[])).unwrap();
        assert_eq!(v["present"], false);
        assert!(v["profile"].is_null() && v["profiles"].as_array().unwrap().is_empty());
    }

    #[test]
    fn latest_worker_coalesces_burst_to_final_value() {
        let (tx, rx) = std::sync::mpsc::channel();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_worker = Arc::clone(&gate);
        let worker = LatestWorker::spawn(move |v: i32| {
            // Pause on the first item so subsequent sends coalesce while busy.
            if v == 1 {
                let mut ready = gate_worker.0.lock().unwrap();
                while !*ready {
                    ready = gate_worker.1.wait(ready).unwrap();
                }
            }
            let _ = tx.send(v);
        });
        worker.send(1);
        std::thread::sleep(Duration::from_millis(15));
        for v in 2..=50 {
            worker.send(v);
        }
        {
            let mut ready = gate.0.lock().unwrap();
            *ready = true;
            gate.1.notify_all();
        }
        let first = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let last = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(first, 1);
        assert_eq!(last, 50);
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
    }

    #[test]
    fn parses_wifi_and_bt_quick_lists() {
        let saved = "u1:802-11-wireless:yes:yes:HomeWiFi\nu2:802-11-wireless:no:no:CafeNet\nu3:ethernet:yes:yes:Wired\nu4:802-11-wireless:no:yes:Cabin\n";
        let scan = "*:82:WPA2:HomeWiFi\n :64:WPA2:Neighbor\n :90::OpenHotspot\n :50:WPA2:HomeWiFi\n :70:WPA2:CafeNet\n";
        let list = parse_wifi_entries(saved, scan);
        assert_eq!(list[0].ssid, "HomeWiFi");
        assert!(list[0].connected && list[0].known && list[0].autoconnect && list[0].in_range);
        assert_eq!(list[0].signal, 82);
        assert_eq!(list[1].ssid, "CafeNet");
        assert!(list[1].known && !list[1].connected && !list[1].autoconnect && list[1].in_range);
        assert_eq!(list[2].ssid, "Cabin");
        assert!(list[2].known && !list[2].connected && list[2].autoconnect && !list[2].in_range);
        assert_eq!(list[3].ssid, "OpenHotspot");
        assert!(!list[3].known && !list[3].autoconnect && list[3].in_range);
        assert_eq!(list[4].ssid, "Neighbor");

        let bt = parse_bt_devices("Device AA:BB:CC:DD:EE:FF Nordic Buds\nbad line\n");
        assert_eq!(bt, vec![("AA:BB:CC:DD:EE:FF".into(), "Nordic Buds".into())]);

        let info = "\
Device AA:BB:CC:DD:EE:FF (public)
\tName: Nordic Buds
\tIcon: audio-headphones
\tPaired: yes
\tConnected: yes
\tBattery Percentage: 0x55 (85)
";
        assert_eq!(parse_bt_info(info), (true, true, "audio-headphones-symbolic", Some(85)));
        assert_eq!(parse_bt_info("\tIcon: input-gaming\n\tBattery Percentage: 0x64\n"), (false, false, "input-gaming-symbolic", Some(100)));
    }
}
