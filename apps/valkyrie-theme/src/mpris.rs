//! Wayland-native MPRIS2 D-Bus server (`org.mpris.MediaPlayer2`) built directly on `zbus 5`.
//! Shared by `valkyrie-music` and `valkyrie-video` so media keys, `playerctl`, and taskbar controls
//! work seamlessly without any X11 or GTK dependency.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use tokio::sync::mpsc;
use zbus::{
    interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedValue, Value},
};

#[derive(Clone, Debug, PartialEq)]
pub enum MprisCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekOffsetUs(i64),
    SetPositionUs(i64),
    SetVolume(f64),
    Raise,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MprisState {
    pub identity: String,
    pub desktop_entry: String,
    pub playback_status: String, // "Playing" | "Paused" | "Stopped"
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub track_id: String,
    pub duration_us: i64,
    pub position_us: i64,
    pub volume: f64,
    pub rate: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub mime_types: Vec<String>,
}

impl MprisState {
    pub fn new(identity: &str, desktop_entry: &str, mime_types: &[&str]) -> Self {
        Self {
            identity: identity.into(),
            desktop_entry: desktop_entry.into(),
            playback_status: "Stopped".into(),
            track_id: "/org/valkyrieos/Media/Track/0".into(),
            volume: 1.0,
            rate: 1.0,
            mime_types: mime_types.iter().map(|s| (*s).to_string()).collect(),
            ..Default::default()
        }
    }

    fn metadata_map(&self) -> HashMap<String, OwnedValue> {
        let mut map: HashMap<String, OwnedValue> = HashMap::new();
        let path = ObjectPath::try_from(self.track_id.as_str())
            .unwrap_or_else(|_| ObjectPath::from_static_str_unchecked("/org/valkyrieos/Media/Track/0"));
        if let Ok(v) = OwnedValue::try_from(Value::from(path)) {
            map.insert("mpris:trackid".into(), v);
        }
        if self.duration_us > 0 {
            map.insert("mpris:length".into(), OwnedValue::from(self.duration_us));
        }
        if !self.title.is_empty() {
            if let Ok(v) = OwnedValue::try_from(Value::from(self.title.as_str())) {
                map.insert("xesam:title".into(), v);
            }
        }
        if !self.artist.is_empty() {
            let artists = vec![self.artist.clone()];
            if let Ok(v) = OwnedValue::try_from(Value::from(artists)) {
                map.insert("xesam:artist".into(), v);
            }
        }
        if !self.album.is_empty() {
            if let Ok(v) = OwnedValue::try_from(Value::from(self.album.as_str())) {
                map.insert("xesam:album".into(), v);
            }
        }
        if !self.art_url.is_empty() {
            if let Ok(v) = OwnedValue::try_from(Value::from(self.art_url.as_str())) {
                map.insert("mpris:artUrl".into(), v);
            }
        }
        map
    }
}

struct RootInterface {
    state: Arc<RwLock<MprisState>>,
    tx: mpsc::UnboundedSender<MprisCommand>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl RootInterface {
    fn raise(&self) {
        let _ = self.tx.send(MprisCommand::Raise);
    }

    fn quit(&self) {
        let _ = self.tx.send(MprisCommand::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        self.state.read().map(|s| s.identity.clone()).unwrap_or_default()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        self.state.read().map(|s| s.desktop_entry.clone()).unwrap_or_default()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["file".into()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        self.state.read().map(|s| s.mime_types.clone()).unwrap_or_default()
    }
}

struct PlayerInterface {
    state: Arc<RwLock<MprisState>>,
    tx: mpsc::UnboundedSender<MprisCommand>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    fn next(&self) {
        let _ = self.tx.send(MprisCommand::Next);
    }

    fn previous(&self) {
        let _ = self.tx.send(MprisCommand::Previous);
    }

    fn pause(&self) {
        let _ = self.tx.send(MprisCommand::Pause);
    }

    fn play_pause(&self) {
        let _ = self.tx.send(MprisCommand::PlayPause);
    }

    fn stop(&self) {
        let _ = self.tx.send(MprisCommand::Stop);
    }

    fn play(&self) {
        let _ = self.tx.send(MprisCommand::Play);
    }

    fn seek(&self, offset: i64) {
        let _ = self.tx.send(MprisCommand::SeekOffsetUs(offset));
    }

    fn set_position(&self, _track_id: ObjectPath<'_>, position: i64) {
        let _ = self.tx.send(MprisCommand::SetPositionUs(position));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state
            .read()
            .map(|s| s.playback_status.clone())
            .unwrap_or_else(|_| "Stopped".into())
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.state.read().map(|s| s.rate).unwrap_or(1.0)
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.state.read().map(|s| s.metadata_map()).unwrap_or_default()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.read().map(|s| s.volume).unwrap_or(1.0)
    }

    #[zbus(property)]
    fn set_volume(&self, v: f64) {
        if !v.is_finite() {
            return;
        }
        let _ = self.tx.send(MprisCommand::SetVolume(v.clamp(0.0, 1.5)));
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.state.read().map(|s| s.position_us).unwrap_or(0)
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.25
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        4.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.read().map(|s| s.can_next).unwrap_or(false)
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state.read().map(|s| s.can_prev).unwrap_or(false)
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

/// Handle held by the application to push playback/metadata changes to D-Bus.
#[derive(Clone)]
pub struct MprisHandle {
    state: Arc<RwLock<MprisState>>,
    notify: mpsc::UnboundedSender<()>,
}

impl MprisHandle {
    pub fn update(&self, f: impl FnOnce(&mut MprisState)) {
        if let Ok(mut guard) = self.state.write() {
            f(&mut guard);
        }
        let _ = self.notify.send(());
    }
}

/// Start a background MPRIS2 service on the session D-Bus under
/// `org.mpris.MediaPlayer2.<bus_suffix>` (e.g. `valkyrie_music`).
pub fn spawn(
    bus_suffix: &'static str,
    initial: MprisState,
) -> (MprisHandle, mpsc::UnboundedReceiver<MprisCommand>) {
    let state = Arc::new(RwLock::new(initial));
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (notify_tx, mut notify_rx) = mpsc::unbounded_channel::<()>();

    let state_bg = state.clone();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return;
        };
        rt.block_on(async move {
            let bus_name = format!("org.mpris.MediaPlayer2.{bus_suffix}");
            let root = RootInterface { state: state_bg.clone(), tx: cmd_tx.clone() };
            let player = PlayerInterface { state: state_bg.clone(), tx: cmd_tx };
            let Ok(conn) = zbus::connection::Builder::session()
                .and_then(|b| b.name(bus_name.as_str()))
                .and_then(|b| b.serve_at("/org/mpris/MediaPlayer2", root))
                .and_then(|b| b.serve_at("/org/mpris/MediaPlayer2", player))
            else {
                return;
            };
            let Ok(conn) = conn.build().await else { return };
            let Ok(iface_ref) = conn
                .object_server()
                .interface::<_, PlayerInterface>("/org/mpris/MediaPlayer2")
                .await
            else {
                return;
            };
            while notify_rx.recv().await.is_some() {
                // Drain burst updates so PropertiesChanged isn't spammed.
                while notify_rx.try_recv().is_ok() {}
                let ctxt = SignalEmitter::new(&conn, "/org/mpris/MediaPlayer2").ok();
                if let Some(ctxt) = ctxt {
                    let iface = iface_ref.get().await;
                    let _ = iface.playback_status_changed(&ctxt).await;
                    let _ = iface.metadata_changed(&ctxt).await;
                    let _ = iface.volume_changed(&ctxt).await;
                    let _ = iface.can_go_next_changed(&ctxt).await;
                    let _ = iface.can_go_previous_changed(&ctxt).await;
                }
            }
        });
    });

    (MprisHandle { state, notify: notify_tx }, cmd_rx)
}
