//! Audio devices (outputs & inputs) and per-application streams via PipeWire/PulseAudio
//! (`pactl -f json`). Shared by Quick Settings, the Audio Volume tray popup, and Settings > Sound.

use serde::Serialize;
use serde_json::Value;

use crate::{config::Settings, run};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioPort {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioDevice {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub volume: u32,
    pub muted: bool,
    pub default: bool,
    pub active_port: String,
    pub ports: Vec<AudioPort>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioStream {
    pub index: u32,
    pub name: String,
    pub media: String,
    pub icon: String,
    pub volume: u32,
    pub muted: bool,
    pub device_index: u32,
    pub recording: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AudioSnapshot {
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub streams: Vec<AudioStream>,
    pub overamplification: bool,
}

fn safe_token(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('-') && !text.chars().any(char::is_control)
}

/// Average channel volume percent from a `pactl -f json` `volume` object.
fn volume_percent(value: &Value) -> u32 {
    let Some(map) = value.as_object() else { return 0 };
    let mut total: u64 = 0;
    let mut count: u64 = 0;
    for ch in map.values() {
        if let Some(pct) = ch
            .get("value_percent")
            .and_then(Value::as_str)
            .and_then(|s| s.trim().trim_end_matches('%').parse::<u64>().ok())
        {
            total = total.saturating_add(pct.min(1000));
            count += 1;
        }
    }
    (total + count / 2).checked_div(count).map_or(0, |v| v.min(150) as u32)
}

/// Parse `pactl -f json list sinks` or `list sources`.
pub fn parse_devices_json(text: &str, default_name: &str, skip_monitors: bool) -> Vec<AudioDevice> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for item in items {
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
        if name.is_empty() {
            continue;
        }
        let class = item.get("properties").and_then(|p| p.get("device.class")).and_then(Value::as_str);
        let is_monitor = name.ends_with(".monitor")
            || class == Some("monitor")
            || (skip_monitors && item.get("monitor_of_sink").is_some_and(|sink| !sink.is_null()));
        if is_monitor {
            continue;
        }
        // PipeWire/PulseAudio can expose placeholder sinks when no usable output exists and
        // stale card ports after their device has disconnected. Do not present those as real
        // selectable devices. Keep the default if the server reports it anyway, so the current
        // route can still be controlled and diagnosed.
        let is_default = name == default_name;
        let placeholder = name == "auto_null"
            || item.get("description").and_then(Value::as_str).is_some_and(|description| {
                matches!(description.trim().to_ascii_lowercase().as_str(), "dummy output" | "null output" | "auto null")
            });
        if !is_default && placeholder {
            continue;
        }
        let ports = item.get("ports").and_then(Value::as_array);
        let all_ports_unavailable = ports.is_some_and(|ports| {
            !ports.is_empty() && ports.iter().all(|port| port.get("availability").and_then(Value::as_str) == Some("not available"))
        });
        if !is_default && all_ports_unavailable {
            continue;
        }
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as u32;
        let muted = item.get("mute").and_then(Value::as_bool).unwrap_or(false);
        let volume = item.get("volume").map_or(0, volume_percent);
        let active_port = item.get("active_port").and_then(Value::as_str).unwrap_or_default().to_string();
        let ports = ports
            .map(|list| {
                list.iter()
                    .filter(|p| p.get("availability").and_then(Value::as_str) != Some("not available"))
                    .filter_map(|p| {
                        let pname = p.get("name").and_then(Value::as_str)?;
                        let pdesc = p.get("description").and_then(Value::as_str).unwrap_or(pname);
                        Some(AudioPort { name: pname.to_string(), description: pdesc.to_string() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        devices.push(AudioDevice {
            index,
            default: is_default,
            name,
            description,
            volume,
            muted,
            active_port,
            ports,
        });
    }
    // Keep the active default device first for quick scanning, then alphabetical.
    devices.sort_by(|a, b| b.default.cmp(&a.default).then_with(|| a.description.to_lowercase().cmp(&b.description.to_lowercase())));
    devices
}

/// Parse `pactl -f json list sink-inputs` or `list source-outputs`.
pub fn parse_streams_json(text: &str, recording: bool) -> Vec<AudioStream> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut streams = Vec::new();
    for item in items {
        let Some(index) = item.get("index").and_then(Value::as_u64).map(|n| n as u32) else {
            continue;
        };
        let props = item.get("properties");
        let prop = |key: &str| {
            props.and_then(|p| p.get(key)).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        };
        // Skip internal monitor / peak-detect streams.
        if prop("media.role") == Some("event") && prop("application.id") == Some("org.valkyrieos.sounds") {
            continue;
        }
        let name = prop("application.name")
            .or_else(|| prop("node.name"))
            .or_else(|| prop("media.name"))
            .unwrap_or("Application")
            .to_string();
        let media = prop("media.name").filter(|m| *m != name).unwrap_or_default().to_string();
        let icon = prop("application.icon_name")
            .unwrap_or(if recording { "audio-input-microphone-symbolic" } else { "multimedia-volume-control-symbolic" })
            .to_string();
        let device_index = item
            .get(if recording { "source" } else { "sink" })
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        streams.push(AudioStream {
            index,
            name,
            media,
            icon,
            volume: item.get("volume").map_or(100, volume_percent),
            muted: item.get("mute").and_then(Value::as_bool).unwrap_or(false),
            device_index,
            recording,
        });
    }
    streams
}

/// Read all outputs, inputs, and active application audio streams in parallel.
pub fn snapshot() -> AudioSnapshot {
    let overamplification = Settings::load().audio_overamplification;
    let (def_sink, def_source, sinks_raw, sources_raw, inputs_raw, outputs_raw) = std::thread::scope(|s| {
        let ds = s.spawn(|| run::output("pactl", &["get-default-sink"]).unwrap_or_default().trim().to_string());
        let dsrc = s.spawn(|| run::output("pactl", &["get-default-source"]).unwrap_or_default().trim().to_string());
        let sinks = s.spawn(|| run::output("pactl", &["-f", "json", "list", "sinks"]).unwrap_or_default());
        let sources = s.spawn(|| run::output("pactl", &["-f", "json", "list", "sources"]).unwrap_or_default());
        let si = s.spawn(|| run::output("pactl", &["-f", "json", "list", "sink-inputs"]).unwrap_or_default());
        let so = s.spawn(|| run::output("pactl", &["-f", "json", "list", "source-outputs"]).unwrap_or_default());
        (
            ds.join().unwrap_or_default(),
            dsrc.join().unwrap_or_default(),
            sinks.join().unwrap_or_default(),
            sources.join().unwrap_or_default(),
            si.join().unwrap_or_default(),
            so.join().unwrap_or_default(),
        )
    });
    let outputs = parse_devices_json(&sinks_raw, &def_sink, false);
    let inputs = parse_devices_json(&sources_raw, &def_source, true);
    let mut streams = parse_streams_json(&inputs_raw, false);
    streams.extend(parse_streams_json(&outputs_raw, true));
    AudioSnapshot { outputs, inputs, streams, overamplification }
}

pub fn set_default_output(name: &str) -> bool {
    safe_token(name) && run::set_sound_output(name)
}

pub fn set_default_input(name: &str) -> bool {
    if !safe_token(name) {
        return false;
    }
    run::output("pactl", &["set-default-source", "--", name]).is_some()
}

pub fn set_device_volume(is_input: bool, name: &str, percent: u32) -> bool {
    if !safe_token(name) {
        return false;
    }
    let pct = format!("{}%", percent.min(150));
    let verb = if is_input { "set-source-volume" } else { "set-sink-volume" };
    run::output("pactl", &[verb, "--", name, &pct]).is_some()
}

pub fn set_device_mute(is_input: bool, name: &str, muted: bool) -> bool {
    if !safe_token(name) {
        return false;
    }
    let verb = if is_input { "set-source-mute" } else { "set-sink-mute" };
    run::output("pactl", &[verb, "--", name, if muted { "1" } else { "0" }]).is_some()
}

pub fn set_device_port(is_input: bool, name: &str, port: &str) -> bool {
    if !safe_token(name) || !safe_token(port) {
        return false;
    }
    let verb = if is_input { "set-source-port" } else { "set-sink-port" };
    run::output("pactl", &[verb, "--", name, port]).is_some()
}

pub fn set_stream_volume(recording: bool, index: u32, percent: u32) -> bool {
    let idx = index.to_string();
    let pct = format!("{}%", percent.min(150));
    let verb = if recording { "set-source-output-volume" } else { "set-sink-input-volume" };
    run::output("pactl", &[verb, &idx, &pct]).is_some()
}

pub fn set_stream_mute(recording: bool, index: u32, muted: bool) -> bool {
    let idx = index.to_string();
    let verb = if recording { "set-source-output-mute" } else { "set-sink-input-mute" };
    run::output("pactl", &[verb, &idx, if muted { "1" } else { "0" }]).is_some()
}

pub fn move_stream(recording: bool, index: u32, device_name: &str) -> bool {
    if !safe_token(device_name) {
        return false;
    }
    let idx = index.to_string();
    let verb = if recording { "move-source-output" } else { "move-sink-input" };
    run::output("pactl", &[verb, "--", &idx, device_name]).is_some()
}

/// Play a short test chime on a specific output sink.
pub fn test_output(name: &str) {
    if !safe_token(name) {
        return;
    }
    let file = "/usr/share/sounds/valkyrieos/stereo/audio-volume-change.wav";
    if std::path::Path::new(file).exists() {
        run::start("pw-play", &[&format!("--target={name}"), "--volume=0.7", file]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_devices_and_skips_monitors() {
        let raw = r#"[
            {"index": 42, "name": "alsa_output.pci.analog", "description": "Built-in Audio", "mute": false,
             "volume": {"front-left": {"value_percent": "60%"}, "front-right": {"value_percent": "64%"}},
             "active_port": "analog-output-speaker",
             "ports": [
               {"name": "analog-output-speaker", "description": "Speakers", "availability": "available"},
               {"name": "analog-output-headphones", "description": "Headphones", "availability": "not available"}
             ]},
            {"index": 43, "name": "alsa_output.pci.analog.monitor", "description": "Monitor of Built-in", "mute": false,
             "volume": {"front-left": {"value_percent": "100%"}}},
            {"index": 44, "name": "alsa_input.usb.hyperx", "description": "HyperX QuadCast S", "mute": true,
             "volume": {"mono": {"value_percent": "71%"}}}
        ]"#;
        let sinks = parse_devices_json(raw, "alsa_output.pci.analog", false);
        assert_eq!(sinks.len(), 2);
        assert!(sinks[0].default);
        assert_eq!(sinks[0].volume, 62);
        assert_eq!(sinks[0].ports.len(), 1);

        let mics = parse_devices_json(raw, "alsa_input.usb.hyperx", true);
        assert_eq!(mics.len(), 2);
        assert!(mics.iter().all(|m| !m.name.ends_with(".monitor")));
        assert_eq!(mics[0].description, "HyperX QuadCast S");
        assert!(mics[0].default && mics[0].muted && mics[0].volume == 71);
    }

    #[test]
    fn hides_audio_placeholders_and_devices_with_only_unavailable_ports() {
        let raw = r#"[
            {"index": 1, "name": "auto_null", "description": "Dummy Output"},
            {"index": 2, "name": "alsa_output.usb.gone", "description": "USB Headset",
             "ports": [{"name": "headphones", "availability": "not available"}]},
            {"index": 3, "name": "alsa_output.pci.current", "description": "Built-in Audio",
             "ports": [{"name": "speaker", "availability": "not available"}]}
        ]"#;
        let outputs = parse_devices_json(raw, "alsa_output.pci.current", false);
        assert_eq!(outputs.len(), 1);
        assert!(outputs[0].default);
        assert_eq!(outputs[0].name, "alsa_output.pci.current");
    }

    #[test]
    fn parses_application_streams() {
        let raw = r#"[
            {"index": 77, "sink": 42, "mute": false,
             "volume": {"front-left": {"value_percent": "85%"}, "front-right": {"value_percent": "85%"}},
             "properties": {"application.name": "Firefox", "media.name": "YouTube", "application.icon_name": "firefox"}}
        ]"#;
        let streams = parse_streams_json(raw, false);
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].name, "Firefox");
        assert_eq!(streams[0].media, "YouTube");
        assert_eq!(streams[0].icon, "firefox");
        assert_eq!(streams[0].volume, 85);
        assert_eq!(streams[0].device_index, 42);
    }
}
