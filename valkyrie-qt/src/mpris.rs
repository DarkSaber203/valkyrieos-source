//! Small MPRIS2 client for the Quick Settings media card. All D-Bus work is called from worker
//! threads by QuickModel; failures (including players disappearing) simply hide/disable controls.

use std::collections::HashMap;

use serde_json::json;
use zbus::{blocking::{Connection, Proxy}, zvariant::OwnedValue};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn proxy<'a>(bus: &'a Connection, name: &'a str) -> zbus::Result<Proxy<'a>> {
    Proxy::new(bus, name, PATH, PLAYER)
}

fn string(value: &OwnedValue) -> Option<String> {
    String::try_from(value.try_clone().ok()?).ok()
}

/// The cover a player names, if it is of a kind the card may load: a picture on this computer, one
/// sent along in the address itself, or one on the web over https (Spotify's are).
fn cover(url: &str) -> Option<&str> {
    let url = url.trim();
    ["file:///", "data:image/", "https://"].iter().any(|start| url.starts_with(start)).then_some(url)
}

fn player_snapshot(bus: &Connection, name: &str) -> Option<serde_json::Value> {
    let player = proxy(bus, name).ok()?;
    let status: String = player.get_property("PlaybackStatus").ok()?;
    let metadata: HashMap<String, OwnedValue> = player.get_property("Metadata").ok()?;
    let title = metadata.get("xesam:title").and_then(string).filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown track".into());
    let artist = metadata.get("xesam:artist")
        .and_then(|value| Vec::<String>::try_from(value.try_clone().ok()?).ok())
        .map(|artists| artists.into_iter().filter(|a| !a.trim().is_empty()).collect::<Vec<_>>().join(", "))
        .filter(|artists| !artists.is_empty())
        .unwrap_or_default();
    let art = metadata.get("mpris:artUrl").and_then(string).unwrap_or_default();
    let can_go_previous = player.get_property::<bool>("CanGoPrevious").unwrap_or(false);
    let can_play = player.get_property::<bool>("CanPlay").unwrap_or(false);
    let can_pause = player.get_property::<bool>("CanPause").unwrap_or(false);
    let can_go_next = player.get_property::<bool>("CanGoNext").unwrap_or(false);

    Some(json!({
        "available": true,
        "player": name,
        "title": title,
        "artist": artist,
        "art": cover(&art).unwrap_or_default(),
        "status": status,
        "playing": status == "Playing",
        "canPrevious": can_go_previous,
        "canPlayPause": can_play || can_pause,
        "canNext": can_go_next,
    }))
}

/// Return the currently playing player, or the first paused/stopped player if nothing is playing.
/// Asking each player for its metadata can fail independently (e.g. a process is exiting).
pub fn snapshot() -> String {
    let Ok(bus) = Connection::session() else { return "{}".into() };
    let Ok(reply) = bus.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "ListNames",
        &(),
    ) else { return "{}".into() };
    let Ok(names) = reply.body().deserialize::<Vec<String>>() else { return "{}".into() };

    let mut candidates: Vec<_> = names.into_iter()
        .filter(|name| name.starts_with(PREFIX))
        .filter_map(|name| player_snapshot(&bus, &name))
        .collect();
    candidates.sort_by_key(|candidate| if candidate["playing"] == true { 0 } else { 1 });
    candidates.into_iter().next().unwrap_or_else(|| json!({})).to_string()
}

/// Call only the three transport actions offered in the UI, and only on MPRIS-owned names.
pub fn action(name: &str, action: &str) {
    if !name.starts_with(PREFIX) { return; }
    let method = match action {
        "Previous" => "Previous",
        "PlayPause" => "PlayPause",
        "Next" => "Next",
        _ => return,
    };
    let Ok(bus) = Connection::session() else { return };
    if let Ok(player) = proxy(&bus, name) {
        if let Err(error) = player.call_method(method, &()) {
            eprintln!("could not send MPRIS {method} to {name}: {error}");
        }
    };
}

#[cfg(test)]
mod tests {
    use super::cover;

    #[test]
    fn only_covers_that_may_be_loaded_are_passed_on() {
        assert_eq!(cover("file:///home/a/My%20Cover.jpg"), Some("file:///home/a/My%20Cover.jpg"));
        assert_eq!(cover(" https://i.example/cover "), Some("https://i.example/cover"));
        assert!(cover("data:image/png;base64,AAAA").is_some());
        for bad in ["", "http://i.example/cover", "qrc:/x.qml", "/home/a/cover.jpg", "data:text/html,x"] {
            assert_eq!(cover(bad), None, "{bad}");
        }
    }
}
