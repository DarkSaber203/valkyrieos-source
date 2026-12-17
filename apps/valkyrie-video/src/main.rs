//! `valkyrie-video` — Pure-local frosted-glass Rust video player for ValkyrieOS.
//!
//! Powered by `libmpv` (`hwdec=auto-copy` for VA-API/NVDEC hardware acceleration with
//! software fallback in VMs), rendered inside `iced` with auto-hiding floating glass OSD,
//! chapter-aware scrubber, audio/subtitle track popover, playback speed toggle, and slide-out
//! glass playlist sidebar.

mod mpv;
mod scrubber;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iced::{
    event, keyboard, mouse,
    widget::{
        button, column, container, image as iced_image, mouse_area, row, scrollable, slider, stack,
        text, Column, Space,
    },
    window, Alignment, Background, Color, ContentFit, Element, Length, Padding, Point, Size,
    Subscription, Task,
};
use tokio::sync::mpsc;
use valkyrie_theme::{
    format_time, icon,
    mpris::{self, MprisCommand, MprisHandle, MprisState},
    portal, title_bar, with_alpha, Icon, Look,
};

use crate::{
    mpv::{MpvPlayer, PlaybackInfo},
    scrubber::{current_chapter, scrubber_view},
};

const APP_ID: &str = "org.valkyrieos.Video";
const MIME_TYPES: &[&str] = &[
    "video/x-matroska",
    "video/mp4",
    "video/webm",
    "video/x-msvideo",
    "video/quicktime",
];
const VIDEO_EXTS: &[&str] = &["mkv", "mp4", "webm", "avi", "mov", "m4v", "ts", "flv", "ogv"];
const SPEEDS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const OSD_IDLE_SECS: u64 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RepeatMode {
    #[default]
    Off,
    Playlist,
    One,
}

impl RepeatMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::Playlist,
            Self::Playlist => Self::One,
            Self::One => Self::Off,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Playlist => "Playlist",
            Self::One => "One",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::One => Icon::RepeatOne,
            Self::Off | Self::Playlist => Icon::Repeat,
        }
    }
}

fn next_video_at_end(current: usize, count: usize, repeat: RepeatMode) -> Option<usize> {
    if count == 0 || current >= count {
        return None;
    }
    match repeat {
        RepeatMode::Off => None,
        RepeatMode::Playlist => Some((current + 1) % count),
        RepeatMode::One => Some(current),
    }
}

pub fn is_video_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| VIDEO_EXTS.iter().any(|v| v.eq_ignore_ascii_case(ext)))
}

/// What to play when started with `files`: those, or, for one video, every video in its folder in
/// the order Files shows them ("Episode 2" before "Episode 10"), starting at the one opened.
pub fn starting_playlist(files: Vec<PathBuf>) -> (Vec<PathBuf>, usize) {
    let mut playlist: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| p.is_file())
        // "ep4.mkv" from a terminal has no folder of its own; with the full path it has.
        .map(|p| std::path::absolute(&p).unwrap_or(p))
        .collect();
    if playlist.len() != 1 {
        return (playlist, 0);
    }
    let chosen = playlist.remove(0);
    let Some(entries) = chosen.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return (vec![chosen], 0);
    };
    let mut siblings: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| *p == chosen || is_video_file(p)).collect();
    if !siblings.contains(&chosen) {
        siblings.push(chosen.clone());
    }
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    siblings.sort_by(|a, b| valkyrie_core::files::natural_order(&name(a), &name(b)));
    let start = siblings.iter().position(|p| *p == chosen).unwrap_or(0);
    (siblings, start)
}

#[derive(Clone, Debug)]
enum Message {
    Tick,
    ReloadLook,
    PointerMoved(Point),
    PointerPressed,
    PointerReleased,
    WindowResized(Size),
    WindowModeSynced(window::Mode),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowToggleFullscreen,
    WindowStartResize,
    WindowClose,
    OpenFiles,
    FilesPicked(Vec<PathBuf>),
    PlayIndex(usize),
    TogglePlayPause,
    NextVideo,
    PrevVideo,
    SeekFraction(f32),
    VolumeChanged(f32),
    ToggleMute,
    CycleSpeed,
    CycleRepeat,
    ToggleTracksPopover,
    SelectAudioTrack(Option<i64>),
    SelectSubTrack(Option<i64>),
    TogglePlaylist,
    JumpChapter(f64),
    KeyPressed(keyboard::Key, keyboard::Modifiers),
}

struct VideoApp {
    look: Look,
    player: Option<MpvPlayer>,
    init_error: Option<String>,
    info: PlaybackInfo,
    frame_handle: Option<iced_image::Handle>,
    frame_seq: u64,

    playlist: Vec<PathBuf>,
    current_idx: Option<usize>,

    volume: f32,
    muted_prev: Option<f32>,
    speed_idx: usize,
    repeat: RepeatMode,

    osd_visible: bool,
    last_activity: Instant,
    show_tracks: bool,
    show_playlist: bool,
    maximized: bool,
    fullscreen: bool,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,

    mpris: MprisHandle,
    mpris_rx: Arc<Mutex<mpsc::UnboundedReceiver<MprisCommand>>>,
}

impl VideoApp {
    fn new(cli_files: Vec<PathBuf>) -> (Self, Task<Message>) {
        let (mpris_handle, mpris_rx) = mpris::spawn(
            "valkyrie_video",
            MprisState::new("Valkyrie Video", APP_ID, MIME_TYPES),
        );

        let (player, init_error) = match MpvPlayer::new() {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };

        let (playlist, start_idx) = starting_playlist(cli_files);

        let mut app = Self {
            look: Look::load(),
            player,
            init_error,
            info: PlaybackInfo { volume: 85.0, speed: 1.0, ..Default::default() },
            frame_handle: None,
            frame_seq: 0,
            playlist,
            current_idx: None,
            volume: 85.0,
            muted_prev: None,
            speed_idx: 2, // 1.0x
            repeat: RepeatMode::Off,
            osd_visible: true,
            last_activity: Instant::now(),
            show_tracks: false,
            show_playlist: false,
            maximized: false,
            fullscreen: false,
            window_size: Size::new(1120.0, 680.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
            mpris: mpris_handle,
            mpris_rx: Arc::new(Mutex::new(mpris_rx)),
        };

        if !app.playlist.is_empty() {
            app.play_index(start_idx.min(app.playlist.len() - 1));
        }

        (app, Task::none())
    }

    fn current_title(&self) -> String {
        if !self.info.media_title.is_empty() {
            return self.info.media_title.clone();
        }
        self.current_idx
            .and_then(|i| self.playlist.get(i))
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("Valkyrie Video")
            .to_string()
    }

    fn play_index(&mut self, idx: usize) {
        if idx >= self.playlist.len() {
            return;
        }
        self.current_idx = Some(idx);
        let path = self.playlist[idx].clone();
        if let Some(p) = &self.player {
            p.load(&path);
            p.set_volume(f64::from(self.volume));
            p.set_speed(SPEEDS[self.speed_idx]);
        }
        self.wake_osd();
        self.sync_mpris();
    }

    fn wake_osd(&mut self) {
        self.osd_visible = true;
        self.last_activity = Instant::now();
        self.sync_cursor();
    }

    fn sync_cursor(&self) {
        iced_winit::set_cursor_hidden(should_hide_cursor(self.fullscreen, self.osd_visible));
    }

    fn sync_mpris(&self) {
        let status = if self.info.eof {
            "Stopped"
        } else if self.info.playing {
            "Playing"
        } else if self.current_idx.is_some() {
            "Paused"
        } else {
            "Stopped"
        }
        .to_string();
        let title = self.current_title();
        let pos_us = (self.info.position * 1_000_000.0) as i64;
        let dur_us = (self.info.duration * 1_000_000.0) as i64;
        let vol = f64::from(self.volume) / 100.0;
        let rate = SPEEDS[self.speed_idx];
        let can_next = self.current_idx.is_some_and(|i| i + 1 < self.playlist.len());
        let can_prev = self.current_idx.is_some_and(|i| i > 0);
        let track_num = self.current_idx.unwrap_or(0);

        self.mpris.update(|s| {
            s.playback_status = status;
            s.title = title;
            s.artist.clear();
            s.album = "Local Video".into();
            s.track_id = format!("/org/valkyrieos/Video/Item/{track_num}");
            s.position_us = pos_us;
            s.duration_us = dur_us;
            s.volume = vol;
            s.rate = rate;
            s.can_next = can_next;
            s.can_prev = can_prev;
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
                    if let Some(p) = &self.player {
                        p.set_paused(false);
                    }
                }
                MprisCommand::Pause => {
                    if let Some(p) = &self.player {
                        p.set_paused(true);
                    }
                }
                MprisCommand::PlayPause => {
                    if let Some(p) = &self.player {
                        p.toggle_pause();
                    }
                }
                MprisCommand::Stop => {
                    if let Some(p) = &self.player {
                        p.stop();
                    }
                }
                MprisCommand::Next => tasks.push(self.update(Message::NextVideo)),
                MprisCommand::Previous => tasks.push(self.update(Message::PrevVideo)),
                MprisCommand::SeekOffsetUs(us) => {
                    if let Some(p) = &self.player {
                        p.seek_rel(us as f64 / 1_000_000.0);
                    }
                }
                MprisCommand::SetPositionUs(us) => {
                    if let Some(p) = &self.player {
                        p.seek_abs(us as f64 / 1_000_000.0);
                    }
                }
                MprisCommand::SetVolume(v) => {
                    tasks.push(self.update(Message::VolumeChanged((v * 100.0) as f32)));
                }
                MprisCommand::Raise => {
                    tasks.push(window::get_latest().and_then(window::gain_focus));
                }
                MprisCommand::Quit => tasks.push(iced::exit()),
            }
        }
        Task::batch(tasks)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if !matches!(message, Message::Tick) || self.info.playing {
            self.frame_parity = !self.frame_parity;
        }
        match message {
            Message::Tick => {
                if let Some(p) = &self.player {
                    self.info = p.info();
                    if let Some(frame) = p.latest_frame_if_newer(self.frame_seq) {
                        self.frame_seq = frame.seq;
                        self.frame_handle = Some(iced_image::Handle::from_rgba(
                            frame.width,
                            frame.height,
                            frame.rgba,
                        ));
                    }
                    if p.take_eof() {
                        if let Some(idx) = self.current_idx {
                            if let Some(next) = next_video_at_end(idx, self.playlist.len(), self.repeat) {
                                self.play_index(next);
                            }
                            self.osd_visible = true;
                        }
                    }
                }
                // Auto-hide floating OSD (and fullscreen pointer) after idle while playing.
                let was_visible = self.osd_visible;
                if self.info.playing
                    && !self.show_tracks
                    && !self.show_playlist
                    && self.last_activity.elapsed() >= Duration::from_secs(OSD_IDLE_SECS)
                {
                    self.osd_visible = false;
                } else if !self.info.playing {
                    self.osd_visible = true;
                }
                if self.osd_visible != was_visible {
                    self.frame_parity = !self.frame_parity;
                }
                self.sync_cursor();
                self.sync_mpris();
                self.drain_mpris()
            }
            Message::ReloadLook => {
                self.look = Look::load();
                Task::none()
            }
            Message::PointerMoved(pos) => {
                let moved = (pos.x - self.cursor_pos.x).abs() >= 0.5 || (pos.y - self.cursor_pos.y).abs() >= 0.5;
                self.cursor_pos = pos;
                if moved {
                    self.wake_osd();
                }
                if let Some((origin, start_sz)) = self.resizing {
                    let w = (start_sz.width + (pos.x - origin.x)).max(640.0);
                    let h = (start_sz.height + (pos.y - origin.y)).max(400.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
                Task::none()
            }
            Message::PointerPressed => {
                self.wake_osd();
                Task::none()
            }
            Message::PointerReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                if let Some(p) = &self.player {
                    p.resize_target(size.width.round() as u32, size.height.round() as u32);
                }
                window::get_latest().and_then(window::get_mode).map(Message::WindowModeSynced)
            }
            Message::WindowModeSynced(mode) => {
                let fs = mode == window::Mode::Fullscreen;
                if self.fullscreen != fs {
                    self.fullscreen = fs;
                    self.sync_cursor();
                }
                Task::none()
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => {
                self.maximized = !self.maximized;
                let max = self.maximized;
                window::get_latest().and_then(move |id| window::maximize(id, max))
            }
            Message::WindowToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                self.sync_cursor();
                let mode = if self.fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                window::get_latest().and_then(move |id| window::change_mode(id, mode))
            }
            Message::WindowStartResize => {
                self.resizing = Some((self.cursor_pos, self.window_size));
                Task::none()
            }
            Message::WindowClose => iced::exit(),
            Message::OpenFiles => {
                self.wake_osd();
                Task::perform(
                    portal::pick_files("Open local video files".into()),
                    Message::FilesPicked,
                )
            }
            Message::FilesPicked(files) => {
                let valid: Vec<PathBuf> = files.into_iter().filter(|p| p.is_file()).collect();
                if !valid.is_empty() {
                    let start = self.playlist.len();
                    for f in valid {
                        if !self.playlist.contains(&f) {
                            self.playlist.push(f);
                        }
                    }
                    if start < self.playlist.len() {
                        self.play_index(start);
                    } else {
                        self.play_index(0);
                    }
                }
                Task::none()
            }
            Message::PlayIndex(idx) => {
                self.play_index(idx);
                Task::none()
            }
            Message::TogglePlayPause => {
                self.wake_osd();
                if let Some(p) = &self.player {
                    if self.current_idx.is_none() && !self.playlist.is_empty() {
                        self.play_index(0);
                    } else {
                        p.toggle_pause();
                    }
                }
                Task::none()
            }
            Message::NextVideo => {
                self.wake_osd();
                if let Some(idx) = self.current_idx {
                    if idx + 1 < self.playlist.len() {
                        self.play_index(idx + 1);
                    }
                }
                Task::none()
            }
            Message::PrevVideo => {
                self.wake_osd();
                if self.info.position > 4.0 {
                    if let Some(p) = &self.player {
                        p.seek_abs(0.0);
                    }
                } else if let Some(idx) = self.current_idx {
                    if idx > 0 {
                        self.play_index(idx - 1);
                    }
                }
                Task::none()
            }
            Message::SeekFraction(frac) => {
                self.wake_osd();
                if self.info.duration > 0.0 {
                    if let Some(p) = &self.player {
                        p.seek_abs(f64::from(frac.clamp(0.0, 1.0)) * self.info.duration);
                    }
                }
                Task::none()
            }
            Message::VolumeChanged(v) => {
                if !v.is_finite() {
                    return Task::none();
                }
                self.wake_osd();
                self.volume = v.clamp(0.0, 150.0);
                if self.volume > 1.0 {
                    self.muted_prev = None;
                }
                if let Some(p) = &self.player {
                    p.set_volume(f64::from(self.volume));
                }
                Task::none()
            }
            Message::ToggleMute => {
                self.wake_osd();
                if let Some(prev) = self.muted_prev.take() {
                    self.volume = prev;
                } else {
                    self.muted_prev = Some(self.volume.max(50.0));
                    self.volume = 0.0;
                }
                if let Some(p) = &self.player {
                    p.set_volume(f64::from(self.volume));
                }
                Task::none()
            }
            Message::CycleSpeed => {
                self.wake_osd();
                self.speed_idx = (self.speed_idx + 1) % SPEEDS.len();
                if let Some(p) = &self.player {
                    p.set_speed(SPEEDS[self.speed_idx]);
                }
                Task::none()
            }
            Message::CycleRepeat => {
                self.wake_osd();
                self.repeat = self.repeat.next();
                Task::none()
            }
            Message::ToggleTracksPopover => {
                self.wake_osd();
                self.show_tracks = !self.show_tracks;
                Task::none()
            }
            Message::SelectAudioTrack(id) => {
                self.wake_osd();
                if let Some(p) = &self.player {
                    p.set_audio_track(id);
                }
                Task::none()
            }
            Message::SelectSubTrack(id) => {
                self.wake_osd();
                if let Some(p) = &self.player {
                    p.set_sub_track(id);
                }
                Task::none()
            }
            Message::TogglePlaylist => {
                self.wake_osd();
                self.show_playlist = !self.show_playlist;
                Task::none()
            }
            Message::JumpChapter(time) => {
                self.wake_osd();
                if let Some(p) = &self.player {
                    p.seek_abs(time);
                }
                Task::none()
            }
            Message::KeyPressed(key, mods) => {
                self.wake_osd();
                match key {
                    keyboard::Key::Named(keyboard::key::Named::Space) => self.update(Message::TogglePlayPause),
                    keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
                        if let Some(p) = &self.player {
                            p.seek_rel(if mods.shift() { 30.0 } else { 5.0 });
                        }
                        Task::none()
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
                        if let Some(p) = &self.player {
                            p.seek_rel(if mods.shift() { -30.0 } else { -5.0 });
                        }
                        Task::none()
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
                        self.update(Message::VolumeChanged(self.volume + 5.0))
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
                        self.update(Message::VolumeChanged(self.volume - 5.0))
                    }
                    keyboard::Key::Named(keyboard::key::Named::Escape) => {
                        if self.show_tracks {
                            self.show_tracks = false;
                            Task::none()
                        } else if self.show_playlist {
                            self.show_playlist = false;
                            Task::none()
                        } else if self.fullscreen {
                            self.update(Message::WindowToggleFullscreen)
                        } else {
                            Task::none()
                        }
                    }
                    keyboard::Key::Named(keyboard::key::Named::F11) => {
                        self.update(Message::WindowToggleFullscreen)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("f") => {
                        self.update(Message::WindowToggleFullscreen)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("m") => {
                        self.update(Message::ToggleMute)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("l") => {
                        self.update(Message::TogglePlaylist)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("t") => {
                        self.update(Message::ToggleTracksPopover)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("r") => {
                        self.update(Message::CycleRepeat)
                    }
                    keyboard::Key::Character(ref c) if c.eq_ignore_ascii_case("o") => {
                        self.update(Message::OpenFiles)
                    }
                    keyboard::Key::Character(ref c) if c == "]" => {
                        self.speed_idx = (self.speed_idx + 1).min(SPEEDS.len() - 1);
                        if let Some(p) = &self.player {
                            p.set_speed(SPEEDS[self.speed_idx]);
                        }
                        Task::none()
                    }
                    keyboard::Key::Character(ref c) if c == "[" => {
                        self.speed_idx = self.speed_idx.saturating_sub(1);
                        if let Some(p) = &self.player {
                            p.set_speed(SPEEDS[self.speed_idx]);
                        }
                        Task::none()
                    }
                    _ => Task::none(),
                }
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(Duration::from_millis(33)).map(|_| Message::Tick),
            iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook),
            event::listen_with(|ev, _, _| match ev {
                event::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::PointerMoved(position))
                }
                event::Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                    Some(Message::PointerPressed)
                }
                event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::PointerReleased)
                }
                event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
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
        let eps = if self.frame_parity { 0.0 } else { 0.0001 };
        iced::application::Appearance {
            background_color: Color::from_rgba(0.0, 0.0, 0.0, eps),
            text_color: self.look.text,
        }
    }

    fn view_tracks_popover(&self) -> Element<'_, Message> {
        let mut audio_col = Column::new().spacing(4);
        audio_col = audio_col.push(
            text("AUDIO TRACKS")
                .size(self.look.sz(10.0))
                .color(self.look.accent),
        );
        if self.info.audio_tracks.is_empty() {
            audio_col = audio_col.push(text("No audio tracks").size(self.look.sz(11.5)).color(self.look.dim));
        } else {
            for t in &self.info.audio_tracks {
                let l = self.look.clone();
                audio_col = audio_col.push(
                    button(text(&t.label).size(self.look.sz(11.5)))
                        .width(Length::Fill)
                        .padding(Padding::from([5, 10]))
                        .style(move |_, s| l.ghost_button(t.selected, s))
                        .on_press(Message::SelectAudioTrack(Some(t.id))),
                );
            }
        }

        let mut sub_col = Column::new().spacing(4);
        sub_col = sub_col.push(
            text("SUBTITLES")
                .size(self.look.sz(10.0))
                .color(self.look.accent),
        );
        let any_sub = self.info.sub_tracks.iter().any(|t| t.selected);
        let l_off = self.look.clone();
        sub_col = sub_col.push(
            button(text("Off").size(self.look.sz(11.5)))
                .width(Length::Fill)
                .padding(Padding::from([5, 10]))
                .style(move |_, s| l_off.ghost_button(!any_sub, s))
                .on_press(Message::SelectSubTrack(None)),
        );
        for t in &self.info.sub_tracks {
            let l = self.look.clone();
            sub_col = sub_col.push(
                button(text(&t.label).size(self.look.sz(11.5)))
                    .width(Length::Fill)
                    .padding(Padding::from([5, 10]))
                    .style(move |_, s| l.ghost_button(t.selected, s))
                    .on_press(Message::SelectSubTrack(Some(t.id))),
            );
        }

        let mut content = column![audio_col, Space::with_height(8), sub_col].spacing(4);
        if !self.info.chapters.is_empty() {
            let mut ch_col = Column::new().spacing(4);
            ch_col = ch_col.push(
                text("CHAPTERS")
                    .size(self.look.sz(10.0))
                    .color(self.look.accent),
            );
            for ch in &self.info.chapters {
                let l = self.look.clone();
                ch_col = ch_col.push(
                    button(
                        row![
                            text(&ch.title).size(self.look.sz(11.5)).width(Length::Fill),
                            text(format_time(ch.time)).size(self.look.sz(10.5)).color(self.look.dim),
                        ]
                        .spacing(8),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([4, 10]))
                    .style(move |_, s| l.ghost_button(false, s))
                    .on_press(Message::JumpChapter(ch.time)),
                );
            }
            content = content.push(Space::with_height(8)).push(ch_col);
        }

        let sc_look = self.look.clone();
        let pop_look = self.look.clone();
        container(
            scrollable(content)
                .height(Length::Shrink)
                .style(move |_, s| sc_look.scrollable_style(s)),
        )
        .width(Length::Fixed(270.0))
        .max_height(340.0)
        .padding(14)
        .style(move |_| pop_look.glass_osd(16.0))
        .into()
    }

    fn view_playlist_sidebar(&self) -> Element<'_, Message> {
        let open_look = self.look.clone();
        let close_look = self.look.clone();
        let mut list = Column::new().spacing(4);
        if self.playlist.is_empty() {
            list = list.push(
                text("No videos queued.\nClick Open to add MKV, MP4, WebM, or AVI files.")
                    .size(self.look.sz(12.0))
                    .color(self.look.dim),
            );
        } else {
            for (idx, path) in self.playlist.iter().enumerate() {
                let active = self.current_idx == Some(idx);
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Video")
                    .to_string();
                let row_look = self.look.clone();
                let indicator: Element<'_, Message> = if active && self.info.playing {
                    icon(Icon::Play, 11.0, self.look.accent).into()
                } else {
                    text("•")
                        .size(12)
                        .color(if active { self.look.accent } else { self.look.dim })
                        .into()
                };
                list = list.push(
                    button(
                        row![
                            indicator,
                            text(name)
                                .size(self.look.sz(12.0))
                                .color(if active { self.look.accent } else { self.look.text }),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([8, 10]))
                    .style(move |_, s| row_look.ghost_button(active, s))
                    .on_press(Message::PlayIndex(idx)),
                );
            }
        }

        let sc_look = self.look.clone();
        let bar_look = self.look.clone();
        container(
            column![
                row![
                    text("PLAYLIST")
                        .size(self.look.sz(11.0))
                        .color(self.look.accent),
                    Space::with_width(Length::Fill),
                    button(text("+ Open").size(self.look.sz(11.0)))
                        .padding(Padding::from([4, 10]))
                        .style(move |_, s| open_look.glass_button(false, s))
                        .on_press(Message::OpenFiles),
                    button(icon(Icon::Close, 12.0, self.look.dim))
                        .padding(Padding::from([5, 8]))
                        .style(move |_, s| close_look.ghost_button(false, s))
                        .on_press(Message::TogglePlaylist),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                scrollable(list)
                    .height(Length::Fill)
                    .style(move |_, s| sc_look.scrollable_style(s)),
            ]
            .spacing(10)
            .height(Length::Fill),
        )
        .width(Length::Fixed(290.0))
        .height(Length::Fill)
        .padding(14)
        .style(move |_| bar_look.glass_osd(16.0))
        .into()
    }

    fn view_bottom_osd(&self) -> Element<'_, Message> {
        let progress = if self.info.duration > 0.0 {
            (self.info.position / self.info.duration) as f32
        } else {
            0.0
        };
        let chapter_label = current_chapter(&self.info.chapters, self.info.position)
            .map(|c| c.title.as_str())
            .unwrap_or("");

        let l_prev = self.look.clone();
        let l_play = self.look.clone();
        let l_next = self.look.clone();
        let l_mute = self.look.clone();
        let l_vol = self.look.clone();
        let l_speed = self.look.clone();
        let l_repeat = self.look.clone();
        let l_tracks = self.look.clone();
        let l_list = self.look.clone();
        let l_fs = self.look.clone();

        let prev_btn = button(icon(Icon::Prev, 15.0, self.look.text))
            .padding(Padding::from([7, 10]))
            .style(move |_, s| l_prev.ghost_button(false, s))
            .on_press(Message::PrevVideo);

        let play_btn = button(icon(
            if self.info.playing { Icon::Pause } else { Icon::Play },
            16.0,
            self.look.accent_ink,
        ))
        .padding(Padding::from([8, 16]))
        .style(move |_, s| l_play.primary_button(s))
        .on_press(Message::TogglePlayPause);

        let next_btn = button(icon(Icon::Next, 15.0, self.look.text))
            .padding(Padding::from([7, 10]))
            .style(move |_, s| l_next.ghost_button(false, s))
            .on_press(Message::NextVideo);

        let mute_btn = button(icon(
            if self.volume <= 1.0 { Icon::VolumeMute } else { Icon::Volume },
            15.0,
            self.look.dim,
        ))
        .padding(Padding::from([6, 8]))
        .style(move |_, s| l_mute.ghost_button(false, s))
        .on_press(Message::ToggleMute);

        let vol_slider = slider(0.0..=150.0, self.volume, Message::VolumeChanged)
            .step(1.0_f32)
            .width(Length::Fixed(92.0))
            .style(move |_, s| l_vol.slider_style(s));

        let speed_text = format!("{}×", SPEEDS[self.speed_idx]);
        let speed_btn = button(text(speed_text).size(self.look.sz(11.5)))
            .padding(Padding::from([6, 10]))
            .style(move |_, s| l_speed.glass_button(self.speed_idx != 2, s))
            .on_press(Message::CycleSpeed);

        let repeat_btn = button(
            row![
                icon(
                    self.repeat.icon(),
                    13.0,
                    if self.repeat == RepeatMode::Off { self.look.dim } else { self.look.accent },
                ),
                text(self.repeat.label()).size(self.look.sz(11.0)),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 8]))
        .style(move |_, s| l_repeat.glass_button(self.repeat != RepeatMode::Off, s))
        .on_press(Message::CycleRepeat);

        let tracks_btn = button(
            row![
                icon(Icon::Sliders, 13.0, if self.show_tracks { self.look.accent } else { self.look.text }),
                text("Tracks").size(self.look.sz(11.5)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 10]))
        .style(move |_, s| l_tracks.glass_button(self.show_tracks, s))
        .on_press(Message::ToggleTracksPopover);

        let list_btn = button(
            row![
                icon(Icon::Sidebar, 13.0, if self.show_playlist { self.look.accent } else { self.look.text }),
                text("Playlist").size(self.look.sz(11.5)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 10]))
        .style(move |_, s| l_list.glass_button(self.show_playlist, s))
        .on_press(Message::TogglePlaylist);

        let fs_btn = button(icon(
            if self.fullscreen { Icon::ExitFullscreen } else { Icon::Fullscreen },
            15.0,
            if self.fullscreen { self.look.accent } else { self.look.text },
        ))
        .padding(Padding::from([7, 10]))
        .style(move |_, s| l_fs.ghost_button(self.fullscreen, s))
        .on_press(Message::WindowToggleFullscreen);

        let time_row = row![
            text(format_time(self.info.position))
                .size(self.look.sz(11.0))
                .color(self.look.accent),
            Space::with_width(10),
            text(chapter_label)
                .size(self.look.sz(11.0))
                .color(self.look.dim),
            Space::with_width(Length::Fill),
            text(format_time(self.info.duration))
                .size(self.look.sz(11.0))
                .color(self.look.dim),
        ]
        .align_y(Alignment::Center);

        let controls_row = row![
            prev_btn,
            play_btn,
            next_btn,
            Space::with_width(8),
            mute_btn,
            vol_slider,
            Space::with_width(Length::Fill),
            speed_btn,
            repeat_btn,
            tracks_btn,
            list_btn,
            fs_btn,
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let osd_look = self.look.clone();
        container(
            column![
                scrubber_view(
                    progress,
                    self.info.duration,
                    &self.info.chapters,
                    self.look.clone(),
                    Message::SeekFraction,
                ),
                time_row,
                controls_row,
            ]
            .spacing(6),
        )
        .width(Length::Fill)
        .padding(Padding::from([10, 16]))
        .style(move |_| osd_look.glass_osd(16.0))
        .into()
    }

    fn view(&self) -> Element<'_, Message> {
        self.sync_cursor();
        let viewport: Element<'_, Message> = if let Some(handle) = &self.frame_handle {
            mouse_area(
                container(
                    iced_image(handle.clone())
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .content_fit(ContentFit::Contain),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::BLACK)),
                    ..Default::default()
                }),
            )
            .on_press(Message::TogglePlayPause)
            .into()
        } else {
            let open_look = self.look.clone();
            let err_msg = self
                .init_error
                .as_deref()
                .unwrap_or("Local hardware-accelerated video playback powered by libmpv (MKV, MP4, WebM, AVI).");
            let empty_card_look = self.look.clone();
            container(
                container(
                    column![
                        icon(Icon::Film, 44.0, self.look.accent),
                        text("Valkyrie Video").size(self.look.sz(22.0)).color(self.look.text),
                        text(err_msg).size(self.look.sz(12.5)).color(self.look.dim),
                        Space::with_height(8),
                        button(text("Open local video…").size(self.look.sz(13.0)))
                            .padding(Padding::from([10, 20]))
                            .style(move |_, s| open_look.primary_button(s))
                            .on_press(Message::OpenFiles),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .padding(32)
                .style(move |_| empty_card_look.glass_card(20.0, 0.72)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
        };

        let mut layers: Vec<Element<'_, Message>> = vec![viewport];

        if self.osd_visible {
            let title_str = self.current_title();
            let top_osd = title_bar(
                &self.look,
                Icon::Film,
                "Freyja",
                if title_str != "Valkyrie Video" && title_str != "Freyja" {
                    Some(title_str.as_str())
                } else {
                    Some("Video")
                },
                Message::WindowDrag,
                Message::WindowMinimize,
                Message::WindowToggleMaximize,
                Message::WindowClose,
            );

            let middle_right: Element<'_, Message> = if self.show_playlist {
                row![Space::with_width(Length::Fill), self.view_playlist_sidebar()]
                    .padding(Padding::from([6, 14]))
                    .height(Length::Fill)
                    .into()
            } else {
                Space::new(Length::Fill, Length::Fill).into()
            };

            let mut bottom_stack = Column::new().spacing(8).width(Length::Fill);
            if self.show_tracks {
                bottom_stack = bottom_stack.push(
                    row![Space::with_width(Length::Fill), self.view_tracks_popover()]
                        .padding(Padding::from([0, 14])),
                );
            }
            let resize_grip = mouse_area(
                container(icon(Icon::ResizeGrip, 13.0, with_alpha(self.look.dim, 0.55)))
                    .width(Length::Fixed(16.0))
                    .height(Length::Fixed(16.0))
                    .align_x(Alignment::End)
                    .align_y(Alignment::End),
            )
            .on_press(Message::WindowStartResize)
            .interaction(mouse::Interaction::ResizingDiagonallyDown);

            bottom_stack = bottom_stack.push(
                container(self.view_bottom_osd()).padding(Padding::from([0, 14])),
            );
            bottom_stack = bottom_stack.push(row![Space::with_width(Length::Fill), resize_grip].padding(Padding::from([0, 4])));

            let overlay = column![top_osd, middle_right, bottom_stack]
                .width(Length::Fill)
                .height(Length::Fill);
            layers.push(overlay.into());
        }

        let frame_look = self.look.clone();
        let radius = if self.maximized || self.fullscreen { 0.0 } else { 18.0 };
        container(stack(layers))
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| frame_look.window_frame(radius))
            .into()
    }
}

fn should_hide_cursor(fullscreen: bool, osd_visible: bool) -> bool {
    fullscreen && !osd_visible
}

fn main() -> iced::Result {
    let cli_files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    iced::application("Freyja — ValkyrieOS Video", VideoApp::update, VideoApp::view)
        .subscription(VideoApp::subscription)
        .theme(VideoApp::theme)
        .style(VideoApp::app_style)
        .window(window::Settings {
            size: iced::Size::new(1100.0, 660.0),
            min_size: Some(iced::Size::new(680.0, 420.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(move || VideoApp::new(cli_files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_the_opened_episode_in_natural_order() {
        let dir = std::env::temp_dir().join(format!("valkyrie-vid-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["Show 1.mkv", "Show 2.mkv", "Show 3.mkv", "Show 4.mkv", "Show 10.mkv", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let (list, start) = starting_playlist(vec![dir.join("Show 4.mkv")]);
        let names: Vec<_> = list.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Show 1.mkv", "Show 2.mkv", "Show 3.mkv", "Show 4.mkv", "Show 10.mkv"]);
        assert_eq!(start, 3);
        // A relative path still finds its folder.
        let here = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let (list, start) = starting_playlist(vec![PathBuf::from("Show 10.mkv")]);
        std::env::set_current_dir(here).unwrap();
        assert_eq!((list.len(), start), (5, 4));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognizes_local_video_extensions() {
        let dir = std::env::temp_dir().join(format!("valkyrie-vid-ext-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mkv = dir.join("clip.mkv");
        let txt = dir.join("readme.txt");
        std::fs::write(&mkv, b"x").unwrap();
        std::fs::write(&txt, b"x").unwrap();
        assert!(is_video_file(&mkv));
        assert!(!is_video_file(&txt));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hides_cursor_only_when_fullscreen_and_osd_hidden() {
        assert!(!should_hide_cursor(false, true));
        assert!(!should_hide_cursor(false, false));
        assert!(!should_hide_cursor(true, true));
        assert!(should_hide_cursor(true, false));
        iced_winit::set_cursor_hidden(true);
        assert!(iced_winit::is_cursor_hidden());
        iced_winit::set_cursor_hidden(false);
        assert!(!iced_winit::is_cursor_hidden());
    }
}
