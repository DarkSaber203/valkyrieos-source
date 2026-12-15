//! `valkyrie-music` — Pure-local, frosted-glass Rust music player for ValkyrieOS.
//!
//! Styled after eXtern OS's layered translucent glassmorphism aesthetic and adapted to
//! ValkyrieOS's live theme (`valkyrie-core`), with zero GTK, Electron, or cloud features.

mod audio;
mod db;
mod waveform;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use iced::{
    border::Radius,
    event, keyboard, mouse,
    widget::{
        button, column, container, image as iced_image, mouse_area, row, scrollable, slider, stack,
        text, text_input, Column, Row, Space,
    },
    window, Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Point,
    Shadow, Size, Subscription, Task, Vector,
};
use tokio::sync::mpsc;
use valkyrie_theme::{
    format_time, icon,
    mpris::{self, MprisCommand, MprisHandle, MprisState},
    portal, title_bar, with_alpha, Icon, Look,
};

use crate::{
    audio::AudioEngine,
    db::{AlbumSummary, LibrarySnapshot, Track},
    waveform::{waveform_view, WAVEFORM_BARS},
};

const APP_ID: &str = "org.valkyrieos.Music";
const MIME_TYPES: &[&str] = &[
    "audio/flac",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "audio/aac",
    "audio/mp4",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavTab {
    NowPlaying,
    Library,
    Artists,
    Albums,
    Playlists,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    fn icon_kind(self) -> Icon {
        match self {
            Self::One => Icon::RepeatOne,
            Self::Off | Self::All => Icon::Repeat,
        }
    }
}

#[derive(Clone, Debug)]
enum Message {
    Tick,
    ReloadLook,
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowResized(Size),
    CursorMoved(Point),
    MouseReleased,
    WindowClose,
    SelectTab(NavTab),
    LibraryLoaded(Result<LibrarySnapshot, String>),
    RescanLibrary,
    WaveformReady(i64, Vec<f32>),
    PlayTrackInQueue(usize),
    PlayTrackById(i64),
    PlayAlbum(String, String),
    PlayArtist(String),
    PlayPlaylist(i64),
    TogglePlayPause,
    NextTrack,
    PrevTrack,
    SeekFraction(f32),
    VolumeChanged(f32),
    ToggleMute,
    ToggleShuffle,
    CycleRepeat,
    ToggleFavorite(i64),
    SearchChanged(String),
    NewPlaylistNameChanged(String),
    CreatePlaylist,
    DeletePlaylist(i64),
    AddCurrentToPlaylist(i64),
    AddFolderClicked,
    FolderPicked(Option<PathBuf>),
    RemoveFolder(PathBuf),
    OpenFilesClicked,
    FilesPicked(Vec<PathBuf>),
    KeyPressed(keyboard::Key, keyboard::Modifiers),
}

struct MusicApp {
    look: Look,
    tab: NavTab,
    db_path: PathBuf,
    cover_dir: PathBuf,
    wave_dir: PathBuf,
    library: LibrarySnapshot,
    scanning: bool,
    status: String,

    // Playback state
    audio: AudioEngine,
    queue: Vec<i64>,
    queue_pos: Option<usize>,
    playing: bool,
    position: f64,
    duration: f64,
    volume: f32,
    muted_prev: Option<f32>,
    shuffle: bool,
    repeat: RepeatMode,
    shuffle_seed: u64,

    // Waveform state for active track
    wave_track_id: Option<i64>,
    peaks: Vec<f32>,

    // UI filters & inputs
    search: String,
    new_playlist_name: String,
    selected_playlist: Option<i64>,
    maximized: bool,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,

    // MPRIS2 bridge
    mpris: MprisHandle,
    mpris_rx: Arc<Mutex<mpsc::UnboundedReceiver<MprisCommand>>>,
}

impl MusicApp {
    fn new(cli_files: Vec<PathBuf>) -> (Self, Task<Message>) {
        let db_path = db::default_db_path();
        let cover_dir = db::cover_cache_dir();
        let wave_dir = db::waveform_cache_dir();

        let (mpris_handle, mpris_rx) = mpris::spawn(
            "valkyrie_music",
            MprisState::new("Valkyrie Music", APP_ID, MIME_TYPES),
        );

        let initial_snap = db::load_snapshot(&db_path, &cover_dir).unwrap_or_default();
        let audio = AudioEngine::new();
        audio.set_volume(0.85);

        let mut app = Self {
            look: Look::load(),
            tab: NavTab::NowPlaying,
            db_path: db_path.clone(),
            cover_dir: cover_dir.clone(),
            wave_dir,
            library: initial_snap,
            scanning: true,
            status: "Scanning local music library…".into(),
            audio,
            queue: Vec::new(),
            queue_pos: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            volume: 0.85,
            muted_prev: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            shuffle_seed: 0x9E37_79B9_7F4A_7C15,
            wave_track_id: None,
            peaks: waveform::fallback_peaks(WAVEFORM_BARS),
            search: String::new(),
            new_playlist_name: String::new(),
            selected_playlist: None,
            maximized: false,
            window_size: Size::new(1140.0, 690.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
            mpris: mpris_handle,
            mpris_rx: Arc::new(Mutex::new(mpris_rx)),
        };

        // If tracks already exist in DB, prime the queue immediately.
        if !app.library.tracks.is_empty() {
            app.queue = app.library.tracks.iter().map(|t| t.id).collect();
            app.queue_pos = Some(0);
            if let Some(t) = app.current_track().cloned() {
                app.duration = t.duration;
            }
        }

        let start_play_task = if !cli_files.is_empty() {
            if let Ok(ids) = db::ingest_files(&db_path, &cover_dir, &cli_files) {
                if let Ok(snap) = db::load_snapshot(&db_path, &cover_dir) {
                    app.library = snap;
                }
                if !ids.is_empty() {
                    app.queue = ids;
                    app.start_queue_index(0)
                } else {
                    Task::none()
                }
            } else {
                Task::none()
            }
        } else if let Some(track) = app.current_track().cloned() {
            app.request_waveform(track.id, track.path)
        } else {
            Task::none()
        };

        let cli_task = {
            let dbp = db_path.clone();
            let cov = cover_dir.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || db::scan_library(&dbp, &cov))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                },
                Message::LibraryLoaded,
            )
        };

        (app, Task::batch([cli_task, start_play_task]))
    }

    fn track_by_id(&self, id: i64) -> Option<&Track> {
        self.library.tracks.iter().find(|t| t.id == id)
    }

    fn current_track(&self) -> Option<&Track> {
        let idx = self.queue_pos?;
        let id = *self.queue.get(idx)?;
        self.track_by_id(id)
    }

    fn request_waveform(&mut self, track_id: i64, path: PathBuf) -> Task<Message> {
        if self.wave_track_id == Some(track_id) {
            return Task::none();
        }
        self.wave_track_id = Some(track_id);
        let cache = self.wave_dir.clone();
        Task::perform(
            async move {
                let peaks = tokio::task::spawn_blocking(move || {
                    waveform::extract_peaks(&path, &cache, WAVEFORM_BARS)
                })
                .await
                .unwrap_or_else(|_| waveform::fallback_peaks(WAVEFORM_BARS));
                (track_id, peaks)
            },
            |(id, peaks)| Message::WaveformReady(id, peaks),
        )
    }

    fn start_queue_index(&mut self, idx: usize) -> Task<Message> {
        if idx >= self.queue.len() {
            return Task::none();
        }
        self.queue_pos = Some(idx);
        let track_id = self.queue[idx];
        let Some(track) = self.track_by_id(track_id).cloned() else {
            return Task::none();
        };
        self.audio.play_file(track.path.clone());
        self.playing = true;
        self.position = 0.0;
        self.duration = track.duration;
        let _ = db::increment_play_count(&self.db_path, track.id);
        if let Some(t) = self.library.tracks.iter_mut().find(|t| t.id == track.id) {
            t.play_count += 1;
        }
        self.sync_mpris();
        self.request_waveform(track.id, track.path)
    }

    fn next_index(&mut self) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        let cur = self.queue_pos.unwrap_or(0);
        if self.repeat == RepeatMode::One {
            return Some(cur);
        }
        if self.shuffle && self.queue.len() > 1 {
            // Simple xorshift64 so we need no rand dependency.
            let mut x = self.shuffle_seed;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.shuffle_seed = x;
            let mut pick = (x as usize) % self.queue.len();
            if pick == cur {
                pick = (pick + 1) % self.queue.len();
            }
            return Some(pick);
        }
        if cur + 1 < self.queue.len() {
            Some(cur + 1)
        } else if self.repeat == RepeatMode::All {
            Some(0)
        } else {
            None
        }
    }

    fn prev_index(&self) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        let cur = self.queue_pos.unwrap_or(0);
        if cur > 0 {
            Some(cur - 1)
        } else if self.repeat == RepeatMode::All {
            Some(self.queue.len() - 1)
        } else {
            Some(0)
        }
    }

    fn sync_mpris(&self) {
        let track = self.current_track().cloned();
        let status = if self.playing {
            "Playing"
        } else if track.is_some() {
            "Paused"
        } else {
            "Stopped"
        }
        .to_string();
        let pos_us = (self.position * 1_000_000.0) as i64;
        let dur_us = (self.duration * 1_000_000.0) as i64;
        let vol = f64::from(self.volume);
        let can_next = !self.queue.is_empty();
        let can_prev = !self.queue.is_empty();

        self.mpris.update(|s| {
            s.playback_status = status;
            s.position_us = pos_us;
            s.duration_us = dur_us;
            s.volume = vol;
            s.can_next = can_next;
            s.can_prev = can_prev;
            if let Some(t) = track {
                s.track_id = format!("/org/valkyrieos/Music/Track/{}", t.id);
                s.title = t.title;
                s.artist = t.artist;
                s.album = t.album;
                s.art_url = t
                    .cover_path
                    .map(|p| format!("file://{}", p.to_string_lossy()))
                    .unwrap_or_default();
            } else {
                s.title.clear();
                s.artist.clear();
                s.album.clear();
                s.art_url.clear();
            }
        });
    }

    fn drain_mpris(&mut self) -> Task<Message> {
        let mut cmds = Vec::new();
        if let Ok(mut rx) = self.mpris_rx.try_lock() {
            while let Ok(cmd) = rx.try_recv() {
                cmds.push(cmd);
            }
        }
        let mut tasks = Vec::new();
        for cmd in cmds {
            match cmd {
                MprisCommand::Play => {
                    if self.queue_pos.is_some() {
                        self.audio.set_playing(true);
                        self.playing = true;
                        self.sync_mpris();
                    } else if !self.queue.is_empty() {
                        tasks.push(self.start_queue_index(0));
                    }
                }
                MprisCommand::Pause => {
                    self.audio.set_playing(false);
                    self.playing = false;
                    self.sync_mpris();
                }
                MprisCommand::PlayPause => {
                    tasks.push(self.update(Message::TogglePlayPause));
                }
                MprisCommand::Stop => {
                    self.audio.stop();
                    self.playing = false;
                    self.position = 0.0;
                    self.sync_mpris();
                }
                MprisCommand::Next => tasks.push(self.update(Message::NextTrack)),
                MprisCommand::Previous => tasks.push(self.update(Message::PrevTrack)),
                MprisCommand::SeekOffsetUs(delta_us) => {
                    let next = (self.position + delta_us as f64 / 1_000_000.0).max(0.0);
                    self.audio.seek(next);
                    self.position = next;
                    self.sync_mpris();
                }
                MprisCommand::SetPositionUs(pos_us) => {
                    let next = (pos_us as f64 / 1_000_000.0).max(0.0);
                    self.audio.seek(next);
                    self.position = next;
                    self.sync_mpris();
                }
                MprisCommand::SetVolume(v) => {
                    tasks.push(self.update(Message::VolumeChanged(v as f32)));
                }
                MprisCommand::Raise => {
                    tasks.push(window::get_latest().and_then(window::gain_focus));
                }
                MprisCommand::Quit => {
                    tasks.push(iced::exit());
                }
            }
        }
        Task::batch(tasks)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if !matches!(message, Message::Tick) || self.playing {
            self.frame_parity = !self.frame_parity;
        }
        match message {
            Message::Tick => {
                self.position = self.audio.position();
                let d = self.audio.duration();
                if d > 0.0 {
                    self.duration = d;
                }
                self.playing = self.audio.is_playing();
                let mpris_task = self.drain_mpris();
                if self.audio.take_finished() {
                    if let Some(next) = self.next_index() {
                        return Task::batch([mpris_task, self.start_queue_index(next)]);
                    } else {
                        self.playing = false;
                        self.sync_mpris();
                    }
                }
                mpris_task
            }
            Message::ReloadLook => {
                self.look = Look::load();
                Task::none()
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => {
                self.maximized = !self.maximized;
                let max = self.maximized;
                window::get_latest().and_then(move |id| window::maximize(id, max))
            }
            Message::WindowStartResize => {
                self.resizing = Some((self.cursor_pos, self.window_size));
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                Task::none()
            }
            Message::CursorMoved(pos) => {
                self.cursor_pos = pos;
                if let Some((origin, start_sz)) = self.resizing {
                    let w = (start_sz.width + (pos.x - origin.x)).max(920.0);
                    let h = (start_sz.height + (pos.y - origin.y)).max(600.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
                Task::none()
            }
            Message::MouseReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowClose => iced::exit(),
            Message::SelectTab(tab) => {
                self.tab = tab;
                Task::none()
            }
            Message::RescanLibrary => {
                self.scanning = true;
                self.status = "Scanning local music folders…".into();
                let dbp = self.db_path.clone();
                let cov = self.cover_dir.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || db::scan_library(&dbp, &cov))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LibraryLoaded,
                )
            }
            Message::LibraryLoaded(res) => {
                self.scanning = false;
                match res {
                    Ok(snap) => {
                        let count = snap.tracks.len();
                        let albums = snap.albums.len();
                        self.library = snap;
                        self.status = format!("{count} tracks · {albums} albums indexed locally");
                        if self.queue.is_empty() && !self.library.tracks.is_empty() {
                            self.queue = self.library.tracks.iter().map(|t| t.id).collect();
                            self.queue_pos = Some(0);
                            if let Some(t) = self.current_track().cloned() {
                                self.duration = t.duration;
                                return self.request_waveform(t.id, t.path);
                            }
                        }
                    }
                    Err(e) => {
                        self.status = format!("Library scan error: {e}");
                    }
                }
                Task::none()
            }
            Message::WaveformReady(id, peaks) => {
                if self.wave_track_id == Some(id) {
                    self.peaks = peaks;
                }
                Task::none()
            }
            Message::PlayTrackInQueue(idx) => self.start_queue_index(idx),
            Message::PlayTrackById(id) => {
                if let Some(pos) = self.queue.iter().position(|&q| q == id) {
                    self.start_queue_index(pos)
                } else {
                    self.queue = self.library.tracks.iter().map(|t| t.id).collect();
                    if let Some(pos) = self.queue.iter().position(|&q| q == id) {
                        self.start_queue_index(pos)
                    } else {
                        self.queue.push(id);
                        self.start_queue_index(self.queue.len() - 1)
                    }
                }
            }
            Message::PlayAlbum(album, artist) => {
                let ids: Vec<i64> = self
                    .library
                    .tracks
                    .iter()
                    .filter(|t| t.album == album && t.artist == artist)
                    .map(|t| t.id)
                    .collect();
                if !ids.is_empty() {
                    self.queue = ids;
                    self.tab = NavTab::NowPlaying;
                    return self.start_queue_index(0);
                }
                Task::none()
            }
            Message::PlayArtist(artist) => {
                let ids: Vec<i64> = self
                    .library
                    .tracks
                    .iter()
                    .filter(|t| t.artist == artist)
                    .map(|t| t.id)
                    .collect();
                if !ids.is_empty() {
                    self.queue = ids;
                    self.tab = NavTab::NowPlaying;
                    return self.start_queue_index(0);
                }
                Task::none()
            }
            Message::PlayPlaylist(pid) => {
                if let Some(pl) = self.library.playlists.iter().find(|p| p.id == pid) {
                    if !pl.track_ids.is_empty() {
                        self.queue = pl.track_ids.clone();
                        self.tab = NavTab::NowPlaying;
                        return self.start_queue_index(0);
                    }
                }
                Task::none()
            }
            Message::TogglePlayPause => {
                if self.current_track().is_some() {
                    if !self.playing && self.position == 0.0 && self.audio.duration() == 0.0 {
                        if let Some(idx) = self.queue_pos {
                            return self.start_queue_index(idx);
                        }
                    }
                    self.playing = self.audio.toggle_pause();
                    self.sync_mpris();
                } else if !self.queue.is_empty() {
                    return self.start_queue_index(0);
                }
                Task::none()
            }
            Message::NextTrack => {
                if let Some(next) = self.next_index() {
                    self.start_queue_index(next)
                } else {
                    Task::none()
                }
            }
            Message::PrevTrack => {
                if self.position > 3.0 {
                    self.audio.seek(0.0);
                    self.position = 0.0;
                    self.sync_mpris();
                    Task::none()
                } else if let Some(prev) = self.prev_index() {
                    self.start_queue_index(prev)
                } else {
                    Task::none()
                }
            }
            Message::SeekFraction(frac) => {
                if self.duration > 0.0 {
                    let target = f64::from(frac.clamp(0.0, 1.0)) * self.duration;
                    self.audio.seek(target);
                    self.position = target;
                    self.sync_mpris();
                }
                Task::none()
            }
            Message::VolumeChanged(v) => {
                if !v.is_finite() {
                    return Task::none();
                }
                self.volume = v.clamp(0.0, 1.25);
                if self.volume > 0.01 {
                    self.muted_prev = None;
                }
                self.audio.set_volume(f64::from(self.volume));
                self.sync_mpris();
                Task::none()
            }
            Message::ToggleMute => {
                if let Some(prev) = self.muted_prev.take() {
                    self.volume = prev;
                } else {
                    self.muted_prev = Some(self.volume.max(0.5));
                    self.volume = 0.0;
                }
                self.audio.set_volume(f64::from(self.volume));
                self.sync_mpris();
                Task::none()
            }
            Message::ToggleShuffle => {
                self.shuffle = !self.shuffle;
                Task::none()
            }
            Message::CycleRepeat => {
                self.repeat = self.repeat.next();
                Task::none()
            }
            Message::ToggleFavorite(id) => {
                if let Ok(fav) = db::toggle_favorite(&self.db_path, id) {
                    if let Some(t) = self.library.tracks.iter_mut().find(|t| t.id == id) {
                        t.favorite = fav;
                    }
                }
                Task::none()
            }
            Message::SearchChanged(q) => {
                self.search = q;
                Task::none()
            }
            Message::NewPlaylistNameChanged(name) => {
                self.new_playlist_name = name;
                Task::none()
            }
            Message::CreatePlaylist => {
                if let Ok(pid) = db::create_playlist(&self.db_path, &self.new_playlist_name) {
                    self.new_playlist_name.clear();
                    self.selected_playlist = Some(pid);
                    if let Ok(snap) = db::load_snapshot(&self.db_path, &self.cover_dir) {
                        self.library = snap;
                    }
                }
                Task::none()
            }
            Message::DeletePlaylist(pid) => {
                let _ = db::delete_playlist(&self.db_path, pid);
                if self.selected_playlist == Some(pid) {
                    self.selected_playlist = None;
                }
                if let Ok(snap) = db::load_snapshot(&self.db_path, &self.cover_dir) {
                    self.library = snap;
                }
                Task::none()
            }
            Message::AddCurrentToPlaylist(pid) => {
                if let Some(t) = self.current_track() {
                    let _ = db::add_to_playlist(&self.db_path, pid, t.id);
                    if let Ok(snap) = db::load_snapshot(&self.db_path, &self.cover_dir) {
                        self.library = snap;
                    }
                }
                Task::none()
            }
            Message::AddFolderClicked => Task::perform(
                portal::pick_folder("Choose a local music folder".into()),
                Message::FolderPicked,
            ),
            Message::FolderPicked(Some(folder)) => {
                let _ = db::add_folder(&self.db_path, &folder);
                self.update(Message::RescanLibrary)
            }
            Message::FolderPicked(None) => Task::none(),
            Message::RemoveFolder(folder) => {
                let _ = db::remove_folder(&self.db_path, &folder);
                self.update(Message::RescanLibrary)
            }
            Message::OpenFilesClicked => Task::perform(
                portal::pick_files("Open local audio files".into()),
                Message::FilesPicked,
            ),
            Message::FilesPicked(files) => {
                if files.is_empty() {
                    return Task::none();
                }
                if let Ok(ids) = db::ingest_files(&self.db_path, &self.cover_dir, &files) {
                    if let Ok(snap) = db::load_snapshot(&self.db_path, &self.cover_dir) {
                        self.library = snap;
                    }
                    if !ids.is_empty() {
                        self.queue = ids;
                        self.tab = NavTab::NowPlaying;
                        return self.start_queue_index(0);
                    }
                }
                Task::none()
            }
            Message::KeyPressed(key, _mods) => {
                if !self.search.is_empty() || !self.new_playlist_name.is_empty() {
                    if key == keyboard::Key::Named(keyboard::key::Named::Escape) {
                        self.search.clear();
                        self.new_playlist_name.clear();
                    }
                    return Task::none();
                }
                match key {
                    keyboard::Key::Named(keyboard::key::Named::Space) => self.update(Message::TogglePlayPause),
                    keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
                        let target = (self.position + 5.0).min(self.duration.max(0.0));
                        self.audio.seek(target);
                        self.position = target;
                        Task::none()
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
                        let target = (self.position - 5.0).max(0.0);
                        self.audio.seek(target);
                        self.position = target;
                        Task::none()
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
                        self.update(Message::VolumeChanged(self.volume + 0.05))
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
                        self.update(Message::VolumeChanged(self.volume - 0.05))
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("m") => {
                        self.update(Message::ToggleMute)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("n") => {
                        self.update(Message::NextTrack)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("p") => {
                        self.update(Message::PrevTrack)
                    }
                    _ => Task::none(),
                }
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(Duration::from_millis(80)).map(|_| Message::Tick),
            iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook),
            event::listen_with(|ev, _, _| match ev {
                event::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::CursorMoved(position))
                }
                event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::MouseReleased)
                }
                event::Event::Window(window::Event::Resized(size)) => {
                    Some(Message::WindowResized(size))
                }
                event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    Some(Message::KeyPressed(key, modifiers))
                }
                _ => None,
            }),
        ])
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        // Alternate an invisible 1e-4 alpha (rounds to 0x00 in RGBA8) so
        // iced_tiny_skia software rendering performs a clean full-surface redraw
        // instead of partial-damage double-buffer ghosting on Wayland wl_shm.
        let eps = if self.frame_parity { 0.0 } else { 0.0001 };
        iced::application::Appearance {
            background_color: Color::from_rgba(0.0, 0.0, 0.0, eps),
            text_color: self.look.text,
        }
    }

    fn cover_widget<'a>(&'a self, cover: Option<&PathBuf>, size: f32, fallback_icon: Icon) -> Element<'a, Message> {
        let look = self.look.clone();
        if let Some(p) = cover {
            container(
                iced_image(iced_image::Handle::from_path(p))
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(ContentFit::Cover),
            )
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .clip(true)
            .style(move |_| container::Style {
                border: Border {
                    color: look.glass_rim(0.18),
                    width: 1.0,
                    radius: Radius::from(12.0),
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 12.0,
                },
                ..Default::default()
            })
            .into()
        } else {
            container(icon(fallback_icon, (size * 0.42).max(16.0), with_alpha(self.look.accent, 0.85)))
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(look.raised, 0.80))),
                    border: Border {
                        color: with_alpha(look.accent, 0.35),
                        width: 1.0,
                        radius: Radius::from(12.0),
                    },
                    ..Default::default()
                })
                .into()
        }
    }

    fn view_icon_rail(&self) -> Element<'_, Message> {
        let look = self.look.clone();
        let items = [
            (NavTab::NowPlaying, Icon::Waveform, "Now"),
            (NavTab::Library, Icon::Tracks, "Tracks"),
            (NavTab::Artists, Icon::Artists, "Artists"),
            (NavTab::Albums, Icon::Albums, "Albums"),
            (NavTab::Playlists, Icon::Playlists, "Lists"),
            (NavTab::Settings, Icon::Settings, "Setup"),
        ];

        let mut col = Column::new().spacing(8).align_x(Alignment::Center);
        for (tab, kind, label) in items {
            let active = self.tab == tab;
            let l = self.look.clone();
            let col_icon = if active { self.look.accent } else { self.look.dim };
            let btn = button(
                column![
                    icon(kind, 18.0, col_icon),
                    text(label).size(self.look.sz(9.5)).color(col_icon),
                ]
                .spacing(4)
                .align_x(Alignment::Center),
            )
            .width(Length::Fixed(52.0))
            .padding(Padding::from([8, 4]))
            .style(move |_, s| l.ghost_button(active, s))
            .on_press(Message::SelectTab(tab));
            col = col.push(btn);
        }

        let open_look = self.look.clone();
        let open_btn = button(
            column![
                icon(Icon::Plus, 18.0, self.look.dim),
                text("Open").size(self.look.sz(9.5)).color(self.look.dim),
            ]
            .spacing(3)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(52.0))
        .padding(Padding::from([6, 4]))
        .style(move |_, s| open_look.ghost_button(false, s))
        .on_press(Message::OpenFilesClicked);

        col = col.push(Space::with_height(Length::Fill)).push(open_btn);

        container(col)
            .width(Length::Fixed(66.0))
            .height(Length::Fill)
            .padding(Padding::from([10, 6]))
            .style(move |_| look.glass_rail())
            .into()
    }

    /// Left column in eXtern OS layout: Spotlight Card on top + stacked PLAYLIST queue panel below.
    fn view_left_column(&self) -> Element<'_, Message> {
        let current = self.current_track();
        let artist_name = current.map_or("Local Library", |t| t.artist.as_str());
        let album_name = current.map_or("No track selected", |t| t.album.as_str());
        let cover = current.and_then(|t| t.cover_path.as_ref());
        let is_fav = current.is_some_and(|t| t.favorite);
        let cur_id = current.map(|t| t.id);

        let stats_line = format!(
            "{} tracks · {} albums · {} artists",
            self.library.tracks.len(),
            self.library.albums.len(),
            self.library.artists.len()
        );

        let l_shuf = self.look.clone();
        let l_rep = self.look.clone();
        let l_fav = self.look.clone();

        let shuf_btn = button(icon(
            Icon::Shuffle,
            15.0,
            if self.shuffle { self.look.accent } else { self.look.text },
        ))
        .padding(Padding::from([7, 11]))
        .style(move |_, s| l_shuf.glass_button(self.shuffle, s))
        .on_press(Message::ToggleShuffle);

        let rep_active = self.repeat != RepeatMode::Off;
        let rep_btn = button(icon(
            self.repeat.icon_kind(),
            15.0,
            if rep_active { self.look.accent } else { self.look.text },
        ))
        .padding(Padding::from([7, 11]))
        .style(move |_, s| l_rep.glass_button(rep_active, s))
        .on_press(Message::CycleRepeat);

        let mut fav_btn = button(icon(
            if is_fav { Icon::HeartFilled } else { Icon::Heart },
            15.0,
            if is_fav { self.look.accent } else { self.look.text },
        ))
        .padding(Padding::from([7, 11]))
        .style(move |_, s| l_fav.glass_button(is_fav, s));
        if let Some(id) = cur_id {
            fav_btn = fav_btn.on_press(Message::ToggleFavorite(id));
        }

        let spotlight_look = self.look.clone();
        let spotlight = container(
            column![
                row![
                    self.cover_widget(cover, 72.0, Icon::MusicNote),
                    column![
                        text("SPOTLIGHT")
                            .size(self.look.sz(9.5))
                            .color(self.look.accent),
                        text(artist_name)
                            .size(self.look.sz(15.5))
                            .color(self.look.text),
                        text(album_name)
                            .size(self.look.sz(11.5))
                            .color(self.look.dim),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                text(stats_line).size(self.look.sz(11.0)).color(self.look.dim),
                row![shuf_btn, rep_btn, fav_btn].spacing(8),
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(14)
        .style(move |_| spotlight_look.glass_card(16.0, 0.72));

        // Stacked PLAYLIST queue panel
        let mut queue_col = Column::new().spacing(4);
        if self.queue.is_empty() {
            queue_col = queue_col.push(
                container(
                    text("Queue is empty.\nAdd local music folders in Setup or click Open (+).")
                        .size(self.look.sz(12.0))
                        .color(self.look.dim),
                )
                .padding(12),
            );
        } else {
            for (idx, &tid) in self.queue.iter().enumerate() {
                let Some(track) = self.track_by_id(tid) else { continue };
                let active = self.queue_pos == Some(idx);
                let row_look = self.look.clone();
                let indicator: Element<'_, Message> = if active && self.playing {
                    icon(Icon::Play, 11.0, self.look.accent).into()
                } else {
                    text("•")
                        .size(12)
                        .color(if active { self.look.accent } else { self.look.dim })
                        .into()
                };
                let item = button(
                    row![
                        indicator,
                        column![
                            text(&track.title)
                                .size(self.look.sz(12.0))
                                .color(if active { self.look.accent } else { self.look.text }),
                            text(&track.artist)
                                .size(self.look.sz(10.5))
                                .color(self.look.dim),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        text(format_time(track.duration))
                            .size(self.look.sz(10.5))
                            .color(self.look.dim),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([7, 10]))
                .style(move |_, s| row_look.ghost_button(active, s))
                .on_press(Message::PlayTrackInQueue(idx));
                queue_col = queue_col.push(item);
            }
        }

        let scroll_look = self.look.clone();
        let queue_card_look = self.look.clone();
        let queue_panel = container(
            column![
                row![
                    text("PLAYLIST")
                        .size(self.look.sz(10.5))
                        .color(self.look.accent),
                    Space::with_width(Length::Fill),
                    text(format!("{} tracks", self.queue.len()))
                        .size(self.look.sz(10.5))
                        .color(self.look.dim),
                ]
                .align_y(Alignment::Center),
                scrollable(queue_col)
                    .height(Length::Fill)
                    .style(move |_, s| scroll_look.scrollable_style(s)),
            ]
            .spacing(10)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(14)
        .style(move |_| queue_card_look.glass_card(16.0, 0.68));

        column![spotlight, queue_panel]
            .spacing(12)
            .width(Length::Fixed(295.0))
            .height(Length::Fill)
            .into()
    }

    /// Main right stage (Now Playing): blurred backdrop, top-right floating album-art badge,
    /// wide interactive waveform seekbar, centered title/artist + `<` play `>` controls,
    /// and horizontal album cover carousel along the bottom.
    fn view_now_playing_stage(&self) -> Element<'_, Message> {
        let current = self.current_track();
        let title = current.map_or("Valkyrie Music", |t| t.title.as_str());
        let artist = current.map_or("Drop local FLAC, MP3, OGG, WAV, or AAC into ~/Music", |t| t.artist.as_str());
        let album = current.map_or("", |t| t.album.as_str());
        let cover = current.and_then(|t| t.cover_path.as_ref());
        let blur_bg = current.and_then(|t| t.blur_path.as_ref());
        let progress = if self.duration > 0.0 {
            (self.position / self.duration) as f32
        } else {
            0.0
        };

        // Top row: track format / status chip on left, floating album-art badge on top-right
        let badge_look = self.look.clone();
        let floating_badge = container(
            row![
                self.cover_widget(cover, 64.0, Icon::MusicNote),
                column![
                    text(if album.is_empty() { "Local Audio" } else { album })
                        .size(self.look.sz(12.0))
                        .color(self.look.text),
                    text(if self.playing { "Playing" } else { "Ready" })
                        .size(self.look.sz(10.5))
                        .color(self.look.accent),
                ]
                .spacing(3),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8, 12]))
        .style(move |_| badge_look.glass_osd(16.0));

        let top_bar = row![
            column![
                text("NOW PLAYING")
                    .size(self.look.sz(10.0))
                    .color(self.look.accent),
                text(&self.status).size(self.look.sz(11.0)).color(self.look.dim),
            ]
            .spacing(2),
            Space::with_width(Length::Fill),
            floating_badge,
        ]
        .align_y(Alignment::Start);

        // Wide interactive waveform seekbar
        let wave_card_look = self.look.clone();
        let wave_section = container(
            column![
                waveform_view(&self.peaks, progress, self.look.clone(), Message::SeekFraction),
                row![
                    text(format_time(self.position))
                        .size(self.look.sz(11.5))
                        .color(self.look.accent),
                    Space::with_width(Length::Fill),
                    text(format_time(self.duration))
                        .size(self.look.sz(11.5))
                        .color(self.look.dim),
                ],
            ]
            .spacing(6),
        )
        .width(Length::Fill)
        .padding(Padding::from([12, 16]))
        .style(move |_| wave_card_look.glass_card(16.0, 0.52));

        // Centered track title & artist + `<` Play/Pause `>` transport + volume
        let l_prev = self.look.clone();
        let l_play = self.look.clone();
        let l_next = self.look.clone();
        let l_vol = self.look.clone();
        let l_mute = self.look.clone();

        let prev_btn = button(icon(Icon::Prev, 18.0, self.look.text))
            .padding(Padding::from([10, 14]))
            .style(move |_, s| l_prev.glass_button(false, s))
            .on_press(Message::PrevTrack);

        let play_btn = button(icon(
            if self.playing { Icon::Pause } else { Icon::Play },
            20.0,
            self.look.accent_ink,
        ))
        .padding(Padding::from([12, 24]))
        .style(move |_, s| l_play.primary_button(s))
        .on_press(Message::TogglePlayPause);

        let next_btn = button(icon(Icon::Next, 18.0, self.look.text))
            .padding(Padding::from([10, 14]))
            .style(move |_, s| l_next.glass_button(false, s))
            .on_press(Message::NextTrack);

        let mute_btn = button(icon(
            if self.volume <= 0.01 { Icon::VolumeMute } else { Icon::Volume },
            15.0,
            self.look.dim,
        ))
        .padding(Padding::from([5, 8]))
        .style(move |_, s| l_mute.ghost_button(false, s))
        .on_press(Message::ToggleMute);

        let vol_slider = slider(0.0..=1.25, self.volume, Message::VolumeChanged)
            .step(0.01_f32)
            .width(Length::Fixed(110.0))
            .style(move |_, s| l_vol.slider_style(s));

        let center_stage = column![
            text(title).size(self.look.sz(24.0)).color(self.look.text),
            text(artist).size(self.look.sz(13.5)).color(self.look.dim),
            Space::with_height(8),
            row![prev_btn, play_btn, next_btn]
                .spacing(14)
                .align_y(Alignment::Center),
            Space::with_height(6),
            row![
                mute_btn,
                vol_slider,
                text(format!("{}%", (self.volume * 100.0).round() as u32))
                    .size(self.look.sz(11.0))
                    .color(self.look.dim),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .width(Length::Fill);

        // Horizontal album cover carousel along the bottom
        let mut carousel_row = Row::new().spacing(12);
        if self.library.albums.is_empty() {
            carousel_row = carousel_row.push(
                text("Albums from your local folders will appear here.")
                    .size(self.look.sz(12.0))
                    .color(self.look.dim),
            );
        } else {
            for album_item in &self.library.albums {
                carousel_row = carousel_row.push(self.album_carousel_card(album_item));
            }
        }
        let sc_look = self.look.clone();
        let carousel = column![
            text("ALBUMS")
                .size(self.look.sz(10.0))
                .color(self.look.accent),
            scrollable(carousel_row)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(6).scroller_width(6),
                ))
                .width(Length::Fill)
                .style(move |_, s| sc_look.scrollable_style(s)),
        ]
        .spacing(8)
        .width(Length::Fill);

        let content = container(
            column![
                top_bar,
                wave_section,
                Space::with_height(Length::Fill),
                center_stage,
                Space::with_height(Length::Fill),
                carousel,
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18);

        let stage_look = self.look.clone();
        if let Some(blur_path) = blur_bg.filter(|_| !self.look.contrast) {
            let backdrop = iced_image(iced_image::Handle::from_path(blur_path))
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(ContentFit::Cover);
            let veil_look = self.look.clone();
            let veil = container(Space::new(Length::Fill, Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(veil_look.bg, 0.72))),
                    ..Default::default()
                });
            container(stack![backdrop, veil, content])
                .width(Length::Fill)
                .height(Length::Fill)
                .clip(true)
                .style(move |_| stage_look.glass_card(18.0, 0.64))
                .into()
        } else {
            container(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| stage_look.glass_card(18.0, 0.64))
                .into()
        }
    }

    fn album_carousel_card<'a>(&'a self, album: &'a AlbumSummary) -> Element<'a, Message> {
        let look = self.look.clone();
        let active = self
            .current_track()
            .is_some_and(|t| t.album == album.name && t.artist == album.artist);
        button(
            column![
                self.cover_widget(album.cover_path.as_ref(), 92.0, Icon::Albums),
                text(&album.name)
                    .size(self.look.sz(11.5))
                    .color(if active { self.look.accent } else { self.look.text }),
                text(&album.artist)
                    .size(self.look.sz(10.0))
                    .color(self.look.dim),
            ]
            .spacing(4)
            .align_x(Alignment::Center)
            .width(Length::Fixed(104.0)),
        )
        .padding(8)
        .style(move |_, s| look.glass_button(active, s))
        .on_press(Message::PlayAlbum(album.name.clone(), album.artist.clone()))
        .into()
    }

    fn view_library(&self) -> Element<'_, Message> {
        let q = self.search.trim().to_lowercase();
        let in_look = self.look.clone();
        let search_box = text_input("Search local tracks, artists, albums…", &self.search)
            .on_input(Message::SearchChanged)
            .padding(10)
            .style(move |_, s| in_look.input_style(s));

        let open_look = self.look.clone();
        let open_btn = button(text("Open files…").size(self.look.sz(12.0)))
            .padding(Padding::from([8, 14]))
            .style(move |_, s| open_look.glass_button(false, s))
            .on_press(Message::OpenFilesClicked);

        let mut list = Column::new().spacing(4);
        let cur_id = self.current_track().map(|t| t.id);
        for track in &self.library.tracks {
            if !q.is_empty()
                && !track.title.to_lowercase().contains(&q)
                && !track.artist.to_lowercase().contains(&q)
                && !track.album.to_lowercase().contains(&q)
            {
                continue;
            }
            let active = cur_id == Some(track.id);
            let row_look = self.look.clone();
            let fav_look = self.look.clone();
            let fav_btn = button(icon(
                if track.favorite { Icon::HeartFilled } else { Icon::Heart },
                14.0,
                if track.favorite { self.look.accent } else { self.look.dim },
            ))
            .padding(Padding::from([6, 8]))
            .style(move |_, s| fav_look.ghost_button(track.favorite, s))
            .on_press(Message::ToggleFavorite(track.id));
            let play_btn = button(
                row![
                    self.cover_widget(track.cover_path.as_ref(), 34.0, Icon::MusicNote),
                    column![
                        text(&track.title)
                            .size(self.look.sz(12.5))
                            .color(if active { self.look.accent } else { self.look.text }),
                        text(format!("{} · {}", track.artist, track.album))
                            .size(self.look.sz(10.5))
                            .color(self.look.dim),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    text(format_time(track.duration))
                        .size(self.look.sz(11.0))
                        .color(self.look.dim),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([6, 10]))
            .style(move |_, s| row_look.ghost_button(active, s))
            .on_press(Message::PlayTrackById(track.id));
            list = list.push(row![play_btn, fav_btn].spacing(6).align_y(Alignment::Center));
        }

        let sc_look = self.look.clone();
        let card_look = self.look.clone();
        container(
            column![
                row![
                    text("LOCAL LIBRARY").size(self.look.sz(12.0)).color(self.look.accent),
                    Space::with_width(Length::Fill),
                    open_btn,
                ]
                .align_y(Alignment::Center),
                search_box,
                scrollable(list)
                    .height(Length::Fill)
                    .style(move |_, s| sc_look.scrollable_style(s)),
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18)
        .style(move |_| card_look.glass_card(18.0, 0.68))
        .into()
    }

    fn view_artists(&self) -> Element<'_, Message> {
        let mut grid = Column::new().spacing(10);
        for chunk in self.library.artists.chunks(3) {
            let mut r = Row::new().spacing(12);
            for artist in chunk {
                let look = self.look.clone();
                let card = button(
                    row![
                        self.cover_widget(artist.cover_path.as_ref(), 56.0, Icon::Artists),
                        column![
                            text(&artist.name).size(self.look.sz(13.5)).color(self.look.text),
                            text(format!("{} albums · {} tracks", artist.album_count, artist.track_count))
                                .size(self.look.sz(11.0))
                                .color(self.look.dim),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .width(Length::FillPortion(1))
                .padding(12)
                .style(move |_, s| look.glass_button(false, s))
                .on_press(Message::PlayArtist(artist.name.clone()));
                r = r.push(card);
            }
            grid = grid.push(r);
        }
        let sc_look = self.look.clone();
        let card_look = self.look.clone();
        container(
            column![
                text("ARTISTS").size(self.look.sz(12.0)).color(self.look.accent),
                scrollable(grid)
                    .height(Length::Fill)
                    .style(move |_, s| sc_look.scrollable_style(s)),
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18)
        .style(move |_| card_look.glass_card(18.0, 0.68))
        .into()
    }

    fn view_albums(&self) -> Element<'_, Message> {
        let mut grid = Column::new().spacing(12);
        for chunk in self.library.albums.chunks(4) {
            let mut r = Row::new().spacing(12);
            for album in chunk {
                r = r.push(self.album_carousel_card(album));
            }
            grid = grid.push(r);
        }
        let sc_look = self.look.clone();
        let card_look = self.look.clone();
        container(
            column![
                text("ALBUMS").size(self.look.sz(12.0)).color(self.look.accent),
                scrollable(grid)
                    .height(Length::Fill)
                    .style(move |_, s| sc_look.scrollable_style(s)),
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18)
        .style(move |_| card_look.glass_card(18.0, 0.68))
        .into()
    }

    fn view_playlists(&self) -> Element<'_, Message> {
        let in_look = self.look.clone();
        let create_look = self.look.clone();
        let input = text_input("New playlist name…", &self.new_playlist_name)
            .on_input(Message::NewPlaylistNameChanged)
            .on_submit(Message::CreatePlaylist)
            .padding(10)
            .style(move |_, s| in_look.input_style(s));
        let create_btn = button(text("Create").size(self.look.sz(12.0)))
            .padding(Padding::from([8, 16]))
            .style(move |_, s| create_look.primary_button(s))
            .on_press(Message::CreatePlaylist);

        let mut list = Column::new().spacing(8);
        for pl in &self.library.playlists {
            let l1 = self.look.clone();
            let l2 = self.look.clone();
            let l3 = self.look.clone();
            let play_btn = button(
                row![
                    text(&pl.name).size(self.look.sz(13.5)).color(self.look.text),
                    Space::with_width(Length::Fill),
                    text(format!("{} tracks", pl.track_ids.len()))
                        .size(self.look.sz(11.5))
                        .color(self.look.dim),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(12)
            .style(move |_, s| l1.glass_button(false, s))
            .on_press(Message::PlayPlaylist(pl.id));

            let add_btn = button(text("+ Current").size(self.look.sz(11.5)))
                .padding(Padding::from([8, 12]))
                .style(move |_, s| l2.glass_button(false, s))
                .on_press(Message::AddCurrentToPlaylist(pl.id));

            let del_btn = button(icon(Icon::Close, 13.0, self.look.text))
                .padding(Padding::from([8, 10]))
                .style(move |_, s| l3.danger_button(s))
                .on_press(Message::DeletePlaylist(pl.id));

            list = list.push(row![play_btn, add_btn, del_btn].spacing(8).align_y(Alignment::Center));
        }

        let sc_look = self.look.clone();
        let card_look = self.look.clone();
        container(
            column![
                text("LOCAL PLAYLISTS").size(self.look.sz(12.0)).color(self.look.accent),
                row![input, create_btn].spacing(8),
                scrollable(list)
                    .height(Length::Fill)
                    .style(move |_, s| sc_look.scrollable_style(s)),
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18)
        .style(move |_| card_look.glass_card(18.0, 0.68))
        .into()
    }

    fn view_settings(&self) -> Element<'_, Message> {
        let add_look = self.look.clone();
        let scan_look = self.look.clone();

        let add_btn = button(text("Add music folder…").size(self.look.sz(12.0)))
            .padding(Padding::from([8, 16]))
            .style(move |_, s| add_look.primary_button(s))
            .on_press(Message::AddFolderClicked);

        let scan_btn = button(text(if self.scanning { "Scanning…" } else { "Rescan library" }).size(self.look.sz(12.0)))
            .padding(Padding::from([8, 16]))
            .style(move |_, s| scan_look.glass_button(false, s))
            .on_press(Message::RescanLibrary);

        let mut folders_col = Column::new().spacing(8);
        for f in &self.library.folders {
            let row_look = self.look.clone();
            let del_look = self.look.clone();
            let item = container(
                row![
                    text(f.to_string_lossy().into_owned())
                        .size(self.look.sz(12.5))
                        .color(self.look.text),
                    Space::with_width(Length::Fill),
                    button(text("Remove").size(self.look.sz(11.5)))
                        .padding(Padding::from([5, 10]))
                        .style(move |_, s| del_look.danger_button(s))
                        .on_press(Message::RemoveFolder(f.clone())),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([10, 14]))
            .style(move |_| row_look.glass_card(12.0, 0.55));
            folders_col = folders_col.push(item);
        }

        let card_look = self.look.clone();
        container(
            column![
                text("LIBRARY SETTINGS").size(self.look.sz(12.0)).color(self.look.accent),
                text("Valkyrie Music indexes strictly local audio folders (FLAC, MP3, OGG, WAV, AAC/M4A) with zero network access.")
                    .size(self.look.sz(12.0))
                    .color(self.look.dim),
                row![add_btn, scan_btn].spacing(10),
                text(&self.status).size(self.look.sz(11.5)).color(self.look.dim),
                folders_col,
            ]
            .spacing(12),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(18)
        .style(move |_| card_look.glass_card(18.0, 0.68))
        .into()
    }

    fn view(&self) -> Element<'_, Message> {
        let header = title_bar(
            &self.look,
            Icon::MusicNote,
            "Bragi",
            self.current_track().map(|t| t.title.as_str()).or(Some("Music")),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let body: Element<'_, Message> = match self.tab {
            NavTab::NowPlaying => row![
                self.view_icon_rail(),
                self.view_left_column(),
                self.view_now_playing_stage(),
            ]
            .spacing(12)
            .height(Length::Fill)
            .into(),
            NavTab::Library => row![self.view_icon_rail(), self.view_library()]
                .spacing(12)
                .height(Length::Fill)
                .into(),
            NavTab::Artists => row![self.view_icon_rail(), self.view_artists()]
                .spacing(12)
                .height(Length::Fill)
                .into(),
            NavTab::Albums => row![self.view_icon_rail(), self.view_albums()]
                .spacing(12)
                .height(Length::Fill)
                .into(),
            NavTab::Playlists => row![self.view_icon_rail(), self.view_playlists()]
                .spacing(12)
                .height(Length::Fill)
                .into(),
            NavTab::Settings => row![self.view_icon_rail(), self.view_settings()]
                .spacing(12)
                .height(Length::Fill)
                .into(),
        };

        let resize_grip = mouse_area(
            container(icon(Icon::ResizeGrip, 13.0, with_alpha(self.look.dim, 0.55)))
                .width(Length::Fixed(18.0))
                .height(Length::Fixed(18.0))
                .align_x(Alignment::End)
                .align_y(Alignment::End),
        )
        .on_press(Message::WindowStartResize)
        .interaction(mouse::Interaction::ResizingDiagonallyDown);

        let footer = row![Space::with_width(Length::Fill), resize_grip].padding(Padding::from([0, 4]));

        let frame_look = self.look.clone();
        let radius = if self.maximized { 0.0 } else { 18.0 };
        container(
            column![
                header,
                container(body)
                    .padding(Padding::from([0, 12]))
                    .width(Length::Fill)
                    .height(Length::Fill),
                footer,
            ]
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| frame_look.window_frame(radius))
        .into()
    }
}

fn main() -> iced::Result {
    let cli_files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    iced::application("Bragi — ValkyrieOS Music", MusicApp::update, MusicApp::view)
        .subscription(MusicApp::subscription)
        .theme(MusicApp::theme)
        .style(MusicApp::app_style)
        .window(window::Settings {
            size: iced::Size::new(1140.0, 690.0),
            min_size: Some(iced::Size::new(860.0, 560.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(move || MusicApp::new(cli_files))
}
