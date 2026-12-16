//! `valkyrie-music` — Bragi, the local music player of ValkyrieOS.
//!
//! This file is what it does; `view.rs` is how it looks.

mod audio;
mod db;
mod view;
mod waveform;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iced::{event, keyboard, mouse, widget::{scrollable, text_input}, window, Color, Point, Size, Subscription, Task};
use tokio::sync::mpsc;
use valkyrie_theme::{
    mpris::{self, MprisCommand, MprisHandle, MprisState},
    portal, Icon, Look,
};

use crate::{
    audio::AudioEngine,
    db::{LibrarySnapshot, Track},
    waveform::WAVEFORM_BARS,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    Now,
    Songs,
    Albums,
    /// Its name and artist.
    Album(String, String),
    Artists,
    Artist(String),
    Favorites,
    Playlist(i64),
    Setup,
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
    Go(Page),
    Back,
    Scrolled(f32),
    Hover(Option<usize>),
    HoverEnded(usize),
    LibraryLoaded(Result<LibrarySnapshot, String>),
    RescanLibrary,
    WaveformReady(i64, Vec<f32>),
    PlayTrackInQueue(usize),
    /// Play the songs on the page, from this one.
    PlayShown(usize),
    ShuffleShown,
    PlayEverything,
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
    AskDeletePlaylist(i64),
    DeletePlaylist(i64),
    /// Name a new playlist, or choose one for this song.
    OpenDialog(Option<i64>),
    CloseDialog,
    AddToPlaylist(i64, i64),
    RemoveFromPlaylist(i64, i64),
    AddFolderClicked,
    FolderPicked(Option<PathBuf>),
    RemoveFolder(PathBuf),
    OpenFilesClicked,
    FilesPicked(Vec<PathBuf>),
    KeyPressed(keyboard::Key, keyboard::Modifiers),
}

struct MusicApp {
    look: Look,
    page: Page,
    /// Where Back goes.
    history: Vec<Page>,
    /// The songs on the page, in order.
    shown: Vec<i64>,
    by_id: HashMap<i64, usize>,
    scroll_y: f32,
    hovered: Option<usize>,
    dialog: Option<Option<i64>>,
    confirm_delete: Option<i64>,
    /// The main colour of the current cover.
    tint: Option<Color>,
    tint_of: Option<PathBuf>,
    titlebar_pressed: Option<Instant>,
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
    /// The queue in its own order, while shuffle is on.
    unshuffled: Option<Vec<i64>>,
    repeat: RepeatMode,
    shuffle_seed: u64,

    // Waveform state for active track
    wave_track_id: Option<i64>,
    peaks: Vec<f32>,

    // UI filters & inputs
    search: String,
    new_playlist_name: String,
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
            MprisState::new("Bragi", APP_ID, MIME_TYPES),
        );

        let initial_snap = db::load_snapshot(&db_path, &cover_dir).unwrap_or_default();
        let audio = AudioEngine::new();
        audio.set_volume(0.85);

        let mut app = Self {
            look: Look::load(),
            page: Page::Now,
            history: Vec::new(),
            shown: Vec::new(),
            by_id: HashMap::new(),
            scroll_y: 0.0,
            hovered: None,
            dialog: None,
            confirm_delete: None,
            tint: None,
            tint_of: None,
            titlebar_pressed: None,
            db_path: db_path.clone(),
            cover_dir: cover_dir.clone(),
            wave_dir,
            library: LibrarySnapshot::default(),
            scanning: true,
            status: String::new(),
            audio,
            queue: Vec::new(),
            queue_pos: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            volume: 0.85,
            muted_prev: None,
            unshuffled: None,
            repeat: RepeatMode::Off,
            shuffle_seed: 0x9E37_79B9_7F4A_7C15,
            wave_track_id: None,
            peaks: waveform::fallback_peaks(WAVEFORM_BARS),
            search: String::new(),
            new_playlist_name: String::new(),
            maximized: false,
            window_size: Size::new(1140.0, 690.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
            mpris: mpris_handle,
            mpris_rx: Arc::new(Mutex::new(mpris_rx)),
        };

        app.set_library(initial_snap);
        // If tracks already exist in DB, prime the queue immediately.
        if !app.library.tracks.is_empty() {
            app.queue = app.library.tracks.iter().map(|t| t.id).collect();
            app.queue_pos = Some(0);
            if let Some(t) = app.current_track().cloned() {
                app.duration = t.duration;
            }
            app.refresh_tint();
        }

        let start_play_task = if !cli_files.is_empty() {
            if let Ok(ids) = db::ingest_files(&db_path, &cover_dir, &cli_files) {
                if let Ok(snap) = db::load_snapshot(&db_path, &cover_dir) {
                    app.set_library(snap);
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
        self.by_id.get(&id).and_then(|&at| self.library.tracks.get(at))
    }

    fn set_library(&mut self, library: LibrarySnapshot) {
        self.by_id = library.tracks.iter().enumerate().map(|(at, t)| (t.id, at)).collect();
        self.library = library;
        // Songs whose files are gone leave the queue too.
        let current = self.queue_pos.and_then(|at| self.queue.get(at).copied());
        let by_id = &self.by_id;
        self.queue.retain(|id| by_id.contains_key(id));
        if let Some(order) = &mut self.unshuffled {
            order.retain(|id| by_id.contains_key(id));
        }
        self.queue_pos = current
            .and_then(|id| self.queue.iter().position(|q| *q == id))
            .or_else(|| (!self.queue.is_empty()).then_some(0));
        if !self.playing && self.current_track().map(|t| t.id) != current {
            self.position = 0.0;
            self.duration = self.current_track().map_or(0.0, |t| t.duration);
            self.refresh_tint();
        }
        self.list_page();
    }

    fn reload_library(&mut self) {
        if let Ok(snap) = db::load_snapshot(&self.db_path, &self.cover_dir) {
            self.set_library(snap);
        }
    }

    /// Work out which songs are on the page. Kept until something changes: the window is drawn
    /// many times a second while music plays.
    fn list_page(&mut self) {
        let query = self.search.trim().to_lowercase();
        let has = |words: &str| words.to_lowercase().contains(&query);
        let tracks = &self.library.tracks;
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        self.shown = if !query.is_empty() {
            tracks.iter().filter(|t| has(&t.title) || has(&t.artist) || has(&t.album)).map(|t| t.id).collect()
        } else {
            match &self.page {
                Page::Songs => tracks.iter().map(|t| t.id).collect(),
                Page::Favorites => tracks.iter().filter(|t| t.favorite).map(|t| t.id).collect(),
                Page::Album(name, artist) => {
                    tracks.iter().filter(|t| same(&t.album, name) && same(&t.artist, artist)).map(|t| t.id).collect()
                }
                Page::Artist(name) => tracks.iter().filter(|t| same(&t.artist, name)).map(|t| t.id).collect(),
                Page::Playlist(id) => self
                    .library
                    .playlists
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.track_ids.iter().copied().filter(|id| self.by_id.contains_key(id)).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            }
        };
        self.hovered = None;
    }

    fn to_top(&mut self) -> Task<Message> {
        self.scroll_y = 0.0;
        self.hovered = None;
        scrollable::scroll_to(view::page_scroll(), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    fn open_page(&mut self, page: Page) -> Task<Message> {
        self.page = page;
        self.search.clear();
        self.confirm_delete = None;
        self.list_page();
        self.to_top()
    }

    fn refresh_tint(&mut self) {
        let blur = self.current_track().and_then(|t| t.blur_path.clone());
        if blur != self.tint_of {
            self.tint = blur.as_deref().and_then(db::main_color).map(|[r, g, b]| Color::from_rgb8(r, g, b));
            self.tint_of = blur;
        }
    }

    /// Play `ids` from the one at `at`. With shuffle on, the rest follow in a random order.
    fn play_list(&mut self, ids: Vec<i64>, at: usize) -> Task<Message> {
        if at >= ids.len() {
            return Task::none();
        }
        self.queue = ids;
        self.queue_pos = Some(at);
        if self.unshuffled.is_some() {
            self.unshuffled = Some(self.queue.clone());
            self.queue.swap(0, at);
            self.shuffle_after(0);
            return self.start_queue_index(0);
        }
        self.start_queue_index(at)
    }

    /// A number below `below`. Simple xorshift64, so no dependency is needed.
    fn random(&mut self, below: usize) -> usize {
        let mut x = self.shuffle_seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.shuffle_seed = x;
        ((x >> 16) as usize) % below.max(1)
    }

    /// Mix the queue after `at`, so "Up next" shows the order the songs will really come in.
    fn shuffle_after(&mut self, at: usize) {
        for i in (at + 2..self.queue.len()).rev() {
            let j = at + 1 + self.random(i - at);
            self.queue.swap(i, j);
        }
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
        self.hovered = None;
        self.refresh_tint();
        let _ = db::increment_play_count(&self.db_path, track.id);
        if let Some(t) = self.library.tracks.iter_mut().find(|t| t.id == track.id) {
            t.play_count += 1;
        }
        self.sync_mpris();
        self.request_waveform(track.id, track.path)
    }

    /// What comes next. `ended`: the song played out, rather than being skipped.
    fn next_index(&self, ended: bool) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        let cur = self.queue_pos.unwrap_or(0);
        if ended && self.repeat == RepeatMode::One {
            return Some(cur);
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
                    if let Some(next) = self.next_index(true) {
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
            Message::WindowDrag => {
                // Twice quickly: maximise, like every other window.
                if self.titlebar_pressed.take().is_some_and(|at| at.elapsed() < Duration::from_millis(400)) {
                    return self.update(Message::WindowToggleMaximize);
                }
                self.titlebar_pressed = Some(Instant::now());
                window::get_latest().and_then(window::drag)
            }
            Message::WindowMinimize => window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => {
                self.maximized = !self.maximized;
                let max = self.maximized;
                window::get_latest().and_then(move |id| window::maximize(id, max))
            }
            Message::WindowStartResize => {
                // The press can arrive before the last movement: the pointer is at the corner anyway.
                let size = self.window_size;
                let origin = Point::new(
                    self.cursor_pos.x.clamp(size.width - 24.0, size.width),
                    self.cursor_pos.y.clamp(size.height - 24.0, size.height),
                );
                self.resizing = Some((origin, size));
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
                    // No Resized event comes for a size the program asks for itself.
                    self.window_size = Size::new(w, h);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
                Task::none()
            }
            Message::MouseReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowClose => iced::exit(),
            Message::Go(page) => {
                if page != self.page {
                    let old = std::mem::replace(&mut self.page, page.clone());
                    self.history.push(old);
                    if self.history.len() > 50 {
                        self.history.remove(0);
                    }
                }
                self.open_page(page)
            }
            Message::Back => {
                let page = self.history.pop().unwrap_or(Page::Songs);
                self.open_page(page)
            }
            Message::Scrolled(y) => {
                self.scroll_y = y;
                Task::none()
            }
            Message::Hover(row) => {
                self.hovered = row;
                Task::none()
            }
            Message::HoverEnded(row) => {
                // The next row may have been entered first.
                if self.hovered == Some(row) {
                    self.hovered = None;
                }
                Task::none()
            }
            Message::RescanLibrary => {
                self.scanning = true;
                self.status = "Looking for music…".into();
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
                        self.set_library(snap);
                        self.status = format!("{} in {}", view::count(count, "song"), view::count(albums, "album"));
                        if self.queue.is_empty() && !self.library.tracks.is_empty() {
                            self.queue = self.library.tracks.iter().map(|t| t.id).collect();
                            self.queue_pos = Some(0);
                            if let Some(t) = self.current_track().cloned() {
                                self.duration = t.duration;
                                self.refresh_tint();
                                return self.request_waveform(t.id, t.path);
                            }
                        }
                    }
                    Err(e) => {
                        self.status = format!("The folders could not be read: {e}");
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
            Message::PlayShown(at) => self.play_list(self.shown.clone(), at),
            Message::ShuffleShown => {
                if self.shown.is_empty() {
                    return Task::none();
                }
                self.unshuffled.get_or_insert_with(Vec::new);
                let at = self.random(self.shown.len());
                self.play_list(self.shown.clone(), at)
            }
            Message::PlayEverything => self.play_list(self.library.tracks.iter().map(|t| t.id).collect(), 0),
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
                if let Some(next) = self.next_index(false) {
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
                if let Some(order) = self.unshuffled.take() {
                    let current = self.queue_pos.and_then(|at| self.queue.get(at).copied());
                    self.queue = order;
                    self.queue_pos = current.and_then(|id| self.queue.iter().position(|q| *q == id));
                } else {
                    self.unshuffled = Some(self.queue.clone());
                    self.shuffle_after(self.queue_pos.unwrap_or(0));
                }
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
                    if self.page == Page::Favorites {
                        self.list_page();
                    }
                }
                Task::none()
            }
            Message::SearchChanged(q) => {
                self.search = q;
                self.list_page();
                self.to_top()
            }
            Message::NewPlaylistNameChanged(name) => {
                self.new_playlist_name = name;
                Task::none()
            }
            Message::CreatePlaylist => {
                if let Ok(pid) = db::create_playlist(&self.db_path, &self.new_playlist_name) {
                    self.new_playlist_name.clear();
                    let track = self.dialog.take().flatten();
                    if let Some(track) = track {
                        let _ = db::add_to_playlist(&self.db_path, pid, track);
                    }
                    self.reload_library();
                    if track.is_none() {
                        return self.update(Message::Go(Page::Playlist(pid)));
                    }
                }
                Task::none()
            }
            Message::AskDeletePlaylist(pid) => {
                self.confirm_delete = Some(pid);
                Task::none()
            }
            Message::DeletePlaylist(pid) => {
                let _ = db::delete_playlist(&self.db_path, pid);
                self.history.retain(|page| *page != Page::Playlist(pid));
                self.reload_library();
                self.open_page(Page::Songs)
            }
            Message::OpenDialog(track) => {
                self.new_playlist_name.clear();
                self.dialog = Some(track);
                if track.is_none() || self.library.playlists.is_empty() {
                    return text_input::focus(view::playlist_name_id());
                }
                Task::none()
            }
            Message::CloseDialog => {
                self.dialog = None;
                Task::none()
            }
            Message::AddToPlaylist(pid, track) => {
                let _ = db::add_to_playlist(&self.db_path, pid, track);
                self.dialog = None;
                self.reload_library();
                Task::none()
            }
            Message::RemoveFromPlaylist(pid, track) => {
                let _ = db::remove_from_playlist(&self.db_path, pid, track);
                self.reload_library();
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
                    self.reload_library();
                    if !ids.is_empty() {
                        let start = self.play_list(ids, 0);
                        return Task::batch([start, self.update(Message::Go(Page::Now))]);
                    }
                }
                Task::none()
            }
            // Only keys no text field took.
            Message::KeyPressed(key, mods) => {
                use keyboard::key::Named;
                if self.dialog.is_some() {
                    if key == keyboard::Key::Named(Named::Escape) {
                        self.dialog = None;
                    }
                    return Task::none();
                }
                if mods.control() {
                    return match key {
                        keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("f") => text_input::focus(view::search_id()),
                        _ => Task::none(),
                    };
                }
                match key {
                    keyboard::Key::Named(Named::Escape) if !self.search.is_empty() => {
                        self.update(Message::SearchChanged(String::new()))
                    }
                    keyboard::Key::Named(Named::Escape) => match self.page {
                        Page::Album(..) | Page::Artist(_) => self.update(Message::Back),
                        _ => Task::none(),
                    },
                    keyboard::Key::Named(Named::ArrowRight) if mods.shift() => self.update(Message::NextTrack),
                    keyboard::Key::Named(Named::ArrowLeft) if mods.shift() => self.update(Message::PrevTrack),
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("s") => self.update(Message::ToggleShuffle),
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("r") => self.update(Message::CycleRepeat),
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
            iced::time::every(Duration::from_millis(if self.playing { 80 } else { 250 })).map(|_| Message::Tick),
            iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook),
            event::listen_with(|ev, status, _| match ev {
                event::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::CursorMoved(position))
                }
                event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::MouseReleased)
                }
                event::Event::Window(window::Event::Resized(size)) => {
                    Some(Message::WindowResized(size))
                }
                event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                    if status == event::Status::Ignored =>
                {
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
