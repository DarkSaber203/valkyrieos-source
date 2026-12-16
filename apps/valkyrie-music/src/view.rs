//! How Bragi looks. The same bones as the rest of the desktop (Sindri, Yggdrasil): a sidebar with
//! names, one open page without boxes around it, and the player along the bottom of every page.

use std::path::Path;

use iced::{
    alignment, border::Radius, gradient, mouse,
    widget::{
        button, column, container, horizontal_space, image as iced_image, mouse_area, opaque, row, scrollable, slider,
        stack, text,
        text::{Shaping, Wrapping}, text_input, tooltip, vertical_space, Column, Row,
    },
    Alignment, Background, Border, Color, Element, Font, Length, Padding, Radians, Shadow,
};
use valkyrie_theme::{format_time, icon, with_alpha, Icon, Look};

use crate::{
    db::{self, Track},
    waveform::waveform_view,
    Message, MusicApp, Page, RepeatMode,
};

const PAD: f32 = 16.0;
const TILE_MIN: f32 = 150.0;
const TILE_GAP: f32 = 10.0;
const PLAYER_H: f32 = 92.0;

pub fn page_scroll() -> scrollable::Id {
    scrollable::Id::new("page")
}

pub fn search_id() -> text_input::Id {
    text_input::Id::new("search")
}

pub fn playlist_name_id() -> text_input::Id {
    text_input::Id::new("playlist-name")
}

/// Headings and buttons. Bold, not half-bold: Noto Sans comes without one here, and iced would then
/// take the terminal's font (Qt takes Bold too, so this is what the other programs show).
fn bold() -> Font {
    Font { weight: iced::font::Weight::Bold, ..Font::DEFAULT }
}

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// `words` cut to about `width` pixels, with an ellipsis: iced 0.13 can only cut letters in half.
pub fn fit(words: &str, width: f32, size: f32) -> String {
    let wide = |c: char| if (c as u32) >= 0x1100 { 1.05 } else if c.is_uppercase() { 0.68 } else { 0.55 };
    let room = width / size.max(1.0);
    let total: f32 = words.chars().map(wide).sum();
    if total <= room {
        return words.to_string();
    }
    let mut used = 1.0;
    let mut out = String::new();
    for c in words.chars() {
        used += wide(c);
        if used > room {
            break;
        }
        out.push(c);
    }
    format!("{}…", out.trim_end())
}

/// The accent for icons and words: darker on the light theme, where it would be too pale to read.
pub fn accent_ink(look: &Look) -> Color {
    let a = look.accent;
    if look.light { Color::from_rgb(a.r * 0.5, a.g * 0.55, a.b * 0.6) } else { a }
}

/// One line of words that may be in any script: only advanced shaping looks in other fonts.
fn line<'a>(words: String, size: f32, color: Color) -> iced::widget::Text<'a> {
    text(words).size(size).color(color).wrapping(Wrapping::None).shaping(Shaping::Advanced)
}

fn flat(background: Option<Color>, radius: f32, ink: Color) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color: ink,
        border: Border { radius: Radius::from(radius), ..Border::default() },
        shadow: Shadow::default(),
    }
}

/// Clear until the pointer is over it; tinted with the accent when it is the one in use.
fn quiet(look: &Look, active: bool, radius: f32) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    let look = look.clone();
    move |_, status| {
        let fill = match status {
            button::Status::Hovered => Some(with_alpha(look.accent, if active { 0.26 } else { 0.12 })),
            button::Status::Pressed => Some(with_alpha(look.accent, 0.30)),
            _ if active => Some(with_alpha(look.accent, 0.20)),
            _ => None,
        };
        let mut style = flat(fill, radius, look.text);
        if look.contrast && (active || status == button::Status::Hovered) {
            style.border.width = 2.0;
            style.border.color = look.text;
        }
        style
    }
}

fn hint<'a>(look: &Look, what: impl Into<Element<'a, Message>>, words: &'a str) -> Element<'a, Message> {
    let l = look.clone();
    tooltip(
        what,
        container(text(words).size(look.sz(12.0)).color(look.text)).padding(Padding::from([4, 8])).style(move |_| {
            container::Style {
                background: Some(Background::Color(l.panel)),
                border: Border { color: with_alpha(l.accent, 0.35), width: 1.0, radius: Radius::from(8.0) },
                ..container::Style::default()
            }
        }),
        tooltip::Position::Top,
    )
    .gap(4)
    .into()
}

/// A round button with only an icon.
fn round<'a>(
    look: &Look, kind: Icon, size: f32, active: bool, message: Option<Message>, tip: &'a str,
) -> Element<'a, Message> {
    let ink = if active {
        accent_ink(look)
    } else if message.is_none() {
        with_alpha(look.dim, 0.5)
    } else {
        look.text
    };
    let wide = size + 16.0;
    hint(
        look,
        button(container(icon(kind, size, ink)).center(Length::Fixed(wide)))
            .padding(0)
            .style(quiet(look, false, wide / 2.0))
            .on_press_maybe(message),
        tip,
    )
}

fn pill<'a>(look: &Look, kind: Option<Icon>, words: &'a str, main: bool, message: Option<Message>) -> Element<'a, Message> {
    let l = look.clone();
    let ink = if main { look.accent_ink } else { look.text };
    let mut inside = Row::new().spacing(8).align_y(Alignment::Center);
    if let Some(kind) = kind {
        inside = inside.push(icon(kind, 14.0, ink));
    }
    inside = inside.push(text(words).size(look.sz(13.0)).font(bold()).color(ink));
    button(inside)
        .padding(Padding::from([8, 16]))
        .style(move |_, status| {
            if main {
                l.primary_button(status)
            } else {
                let mut style = flat(
                    Some(with_alpha(l.raised, if status == button::Status::Hovered { 0.95 } else { 0.6 })), 10.0, l.text,
                );
                style.border.width = if l.contrast { 2.0 } else { 1.0 };
                style.border.color = l.glass_rim(0.10);
                style
            }
        })
        .on_press_maybe(message)
        .into()
}

fn cover<'a>(look: &Look, art: Option<&Path>, size: f32, fallback: Icon) -> Element<'a, Message> {
    if let Some(path) = art {
        // The corners are already round in the file: iced cannot round a picture.
        let file = db::rounded_cover(path, size <= 60.0);
        return iced_image(iced_image::Handle::from_path(file))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into();
    }
    let l = look.clone();
    container(icon(fallback, (size * 0.38).max(14.0), with_alpha(accent_ink(look), 0.8)))
        .center(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(l.raised, 0.75))),
            border: Border { radius: Radius::from(size * db::COVER_ROUNDING), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn rule<'a>(look: &Look, across: bool) -> Element<'a, Message> {
    let color = if look.contrast { look.text } else { with_alpha(look.border, 0.7) };
    let (w, h) = if across { (Length::Fill, Length::Fixed(1.0)) } else { (Length::Fixed(1.0), Length::Fill) };
    container(text("")).width(w).height(h).style(move |_| container::Style {
        background: Some(Background::Color(color)),
        ..container::Style::default()
    }).into()
}

impl MusicApp {
    // Both grow with the text size chosen in Settings.
    fn sidebar_width(&self) -> f32 {
        (196.0 * self.look.text_scale).clamp(196.0, 290.0)
    }

    fn row_height(&self) -> f32 {
        (50.0 * self.look.text_scale).max(50.0).round()
    }

    /// How wide a page is inside its margins.
    fn page_width(&self) -> f32 {
        (self.window_size.width - self.sidebar_width() - 1.0 - 2.0 * PAD).max(320.0)
    }

    /// The rows to make, of `rows` that are `height` tall, and the empty space above and below:
    /// a library of thousands stays as quick as one of ten.
    fn visible(&self, rows: usize, height: f32) -> (usize, usize, f32, f32) {
        let first = ((self.scroll_y / height).floor() as usize).saturating_sub(2).min(rows);
        let last = (first + (self.window_size.height / height).ceil() as usize + 4).min(rows);
        (first, last, first as f32 * height, (rows - last) as f32 * height)
    }

    fn scroller<'a>(&self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let l = self.look.clone();
        scrollable(container(content).padding(Padding { right: 12.0, ..Padding::ZERO }).width(Length::Fill))
            .id(page_scroll())
            .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(6).scroller_width(6)))
            .on_scroll(|view| Message::Scrolled(view.absolute_offset().y))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_, s| l.scrollable_style(s))
            .into()
    }

    // ---- The window

    pub fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let page = container(self.page_view())
            .padding(Padding { top: 4.0, right: PAD - 12.0, bottom: 0.0, left: PAD })
            .width(Length::Fill)
            .height(Length::Fill);
        let main = column![
            self.header(),
            row![self.sidebar(), rule(look, false), page].height(Length::Fill),
            rule(look, true),
            self.player(),
        ];
        let grip = container(
            mouse_area(container(icon(Icon::ResizeGrip, 14.0, with_alpha(look.dim, 0.55))).padding(4))
                .on_press(Message::WindowStartResize)
                .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        let mut layers = stack![main, grip];
        if self.dialog.is_some() {
            layers = layers.push(self.playlist_dialog());
        }
        let l = look.clone();
        let radius = if self.maximized { 0.0 } else { 18.0 };
        container(layers).width(Length::Fill).height(Length::Fill).style(move |_| l.window_frame(radius)).into()
    }

    /// The title, search and window buttons, laid out as in the Store.
    fn header(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l = look.clone();
        let title = container(
            row![icon(Icon::MusicNote, 16.0, accent_ink(look)), text("Bragi — Music").size(look.sz(13.0)).font(bold())]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .padding(Padding::from([0, 14]))
        .center_y(Length::Fixed(34.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(l.raised, 0.9))),
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            ..container::Style::default()
        });

        let l = look.clone();
        let mut field = row![
            icon(Icon::Search, 15.0, look.dim),
            text_input("Search your music", &self.search)
                .id(search_id())
                .on_input(Message::SearchChanged)
                .padding(Padding::from([7, 8]))
                .size(look.sz(13.0))
                .style(move |_, status| text_input::Style {
                    background: Background::Color(Color::TRANSPARENT),
                    border: Border::default(),
                    ..l.input_style(status)
                }),
        ]
        .align_y(Alignment::Center);
        if !self.search.is_empty() {
            field = field.push(
                button(icon(Icon::Close, 11.0, look.dim))
                    .padding(5)
                    .style(quiet(look, false, 10.0))
                    .on_press(Message::SearchChanged(String::new())),
            );
        }
        let l = look.clone();
        let search = container(field)
            .padding(Padding { left: 12.0, right: 8.0, ..Padding::ZERO })
            .width(Length::Fixed((self.window_size.width * 0.36).clamp(240.0, 460.0)))
            .center_y(Length::Fixed(34.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(with_alpha(l.raised, 0.55))),
                border: Border { color: l.glass_rim(0.10), width: 1.0, radius: Radius::from(10.0) },
                ..container::Style::default()
            });

        let window_button = |kind: Icon, message: Message, close: bool| {
            let l = look.clone();
            button(container(icon(kind, 13.0, look.text)).center(Length::Fixed(26.0)))
                .padding(0)
                .style(move |_, status| {
                    let fill = match status {
                        button::Status::Hovered | button::Status::Pressed if close => Some(l.danger),
                        button::Status::Hovered | button::Status::Pressed => Some(with_alpha(l.accent, 0.16)),
                        _ => None,
                    };
                    flat(fill, 13.0, l.text)
                })
                .on_press(message)
        };
        let drag = || mouse_area(horizontal_space().height(Length::Fixed(34.0))).on_press(Message::WindowDrag);
        container(
            row![
                mouse_area(title).on_press(Message::WindowDrag),
                drag(),
                search,
                drag(),
                window_button(Icon::Minimize, Message::WindowMinimize, false),
                window_button(Icon::Maximize, Message::WindowToggleMaximize, false),
                window_button(Icon::Close, Message::WindowClose, true),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding { top: 10.0, right: 12.0, bottom: 8.0, left: 12.0 })
        .into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let item = |kind: Icon, words: String, active: bool, message: Message| -> Element<'_, Message> {
            button(
                row![
                    icon(kind, 16.0, if active { accent_ink(look) } else { look.text }),
                    line(fit(&words, self.sidebar_width() - 78.0, look.sz(13.0)), look.sz(13.0), look.text),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([8, 12]))
            .style(quiet(look, active, 10.0))
            .on_press(message)
            .into()
        };
        let searching = !self.search.trim().is_empty();
        let page = &self.page;
        let pages = [
            (Icon::Waveform, "Now playing", Page::Now, *page == Page::Now && !searching),
            (Icon::Tracks, "Songs", Page::Songs, *page == Page::Songs || searching && !matches!(page, Page::Albums | Page::Artists)),
            (Icon::Albums, "Albums", Page::Albums, matches!(page, Page::Albums) || !searching && matches!(page, Page::Album(..))),
            (Icon::Artists, "Artists", Page::Artists, matches!(page, Page::Artists) || !searching && matches!(page, Page::Artist(_))),
            (Icon::Heart, "Favourites", Page::Favorites, *page == Page::Favorites && !searching),
        ];
        let mut top = Column::new().spacing(2);
        for (kind, words, to, active) in pages {
            top = top.push(item(kind, words.into(), active, Message::Go(to)));
        }

        let mut lists = Column::new().spacing(2);
        for list in &self.library.playlists {
            let active = *page == Page::Playlist(list.id) && !searching;
            lists = lists.push(item(Icon::Playlists, list.name.clone(), active, Message::Go(Page::Playlist(list.id))));
        }
        if self.library.playlists.is_empty() {
            lists = lists.push(
                container(text("Your playlists go here.").size(look.sz(12.0)).color(look.dim)).padding(Padding::from([4, 12])),
            );
        }
        let l = look.clone();
        column![
            top,
            container(
                row![
                    text("Playlists").size(look.sz(12.0)).color(look.dim),
                    horizontal_space(),
                    round(look, Icon::Plus, 12.0, false, Some(Message::OpenDialog(None)), "New playlist"),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding { top: 10.0, right: 4.0, bottom: 2.0, left: 12.0 }),
            scrollable(lists)
                .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4)))
                .height(Length::Fill)
                .style(move |_, s| l.scrollable_style(s)),
            item(Icon::Folder, "Open files…".into(), false, Message::OpenFilesClicked),
            item(Icon::Settings, "Music folders".into(), *page == Page::Setup && !searching, Message::Go(Page::Setup)),
        ]
        .spacing(2)
        .padding(Padding { top: 4.0, right: 10.0, bottom: 10.0, left: 12.0 })
        .width(Length::Fixed(self.sidebar_width()))
        .height(Length::Fill)
        .into()
    }

    // ---- The player, on every page

    fn player(&self) -> Element<'_, Message> {
        let look = &self.look;
        let current = self.current_track();
        let side = (self.window_size.width * 0.25).clamp(210.0, 320.0);

        let mut left = Row::new().spacing(12).align_y(Alignment::Center).width(Length::Fixed(side));
        if let Some(track) = current {
            let words = side - 56.0 - 12.0 - 36.0 - 12.0;
            let names = column![
                line(fit(&track.title, words, look.sz(13.5)), look.sz(13.5), look.text).font(bold()),
                line(fit(&track.artist, words, look.sz(12.0)), look.sz(12.0), look.dim),
            ]
            .spacing(2);
            left = left
                .push(
                    button(
                        row![cover(look, track.cover_path.as_deref(), 56.0, Icon::MusicNote), names]
                            .spacing(12)
                            .align_y(Alignment::Center),
                    )
                    .padding(0)
                    .style(|_, _| button::Style::default())
                    .on_press(Message::Go(Page::Now)),
                )
                .push(round(
                    look,
                    if track.favorite { Icon::HeartFilled } else { Icon::Heart },
                    15.0,
                    track.favorite,
                    Some(Message::ToggleFavorite(track.id)),
                    "Favourite",
                ));
        }

        let have = !self.queue.is_empty();
        let l = look.clone();
        let play = button(
            container(icon(if self.playing { Icon::Pause } else { Icon::Play }, 17.0, look.accent_ink)).center(Length::Fixed(38.0)),
        )
        .padding(0)
        .style(move |_, s| {
            let mut style = l.primary_button(s);
            style.border.radius = Radius::from(19.0);
            style
        })
        .on_press_maybe(have.then_some(Message::TogglePlayPause));
        let repeat_tip = match self.repeat {
            RepeatMode::Off => "Repeat: off",
            RepeatMode::All => "Repeat: all",
            RepeatMode::One => "Repeat: this song",
        };
        let buttons = row![
            round(look, Icon::Shuffle, 15.0, self.unshuffled.is_some(), Some(Message::ToggleShuffle), "Shuffle"),
            round(look, Icon::Prev, 17.0, false, have.then_some(Message::PrevTrack), "Previous"),
            play,
            round(look, Icon::Next, 17.0, false, have.then_some(Message::NextTrack), "Next"),
            round(look, self.repeat.icon_kind(), 15.0, self.repeat != RepeatMode::Off, Some(Message::CycleRepeat), repeat_tip),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let progress = if self.duration > 0.0 { (self.position / self.duration) as f32 } else { 0.0 };
        let time = |seconds: f64, end: bool| {
            container(text(format_time(seconds)).size(look.sz(11.0)).color(look.dim))
                .width(Length::Fixed(look.sz(44.0)))
                .align_x(if end { Alignment::Start } else { Alignment::End })
        };
        let middle = column![
            buttons,
            row![
                time(self.position, false),
                waveform_view(&self.peaks, progress, look.clone(), Message::SeekFraction),
                time(self.duration, true),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(2)
        .align_x(Alignment::Center)
        .width(Length::Fill);

        let l = look.clone();
        let right = container(
            row![
                round(
                    look,
                    if self.volume <= 0.01 { Icon::VolumeMute } else { Icon::Volume },
                    16.0, false, Some(Message::ToggleMute), "Mute",
                ),
                slider(0.0..=1.25, self.volume, Message::VolumeChanged)
                    .step(0.01_f32)
                    .width(Length::Fixed(96.0))
                    .style(move |_, s| l.slider_style(s)),
                container(text(format!("{}%", (self.volume * 100.0).round() as u32)).size(look.sz(11.0)).color(look.dim))
                    .width(Length::Fixed(look.sz(36.0))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(side))
        .align_x(Alignment::End);

        container(row![left, middle, right].spacing(16).align_y(Alignment::Center))
            .padding(Padding::from([0, 18]))
            .center_y(Length::Fixed(PLAYER_H))
            .into()
    }

    // ---- The pages

    fn page_view(&self) -> Element<'_, Message> {
        let query = self.search.trim();
        if self.library.tracks.is_empty() && self.page != Page::Setup {
            return self.empty_library();
        }
        match &self.page {
            Page::Albums => self.albums_page(),
            Page::Artists => self.artists_page(),
            _ if !query.is_empty() => self.songs_page(format!("Songs matching “{query}”"), "No song matches that."),
            Page::Now => self.now_page(),
            Page::Songs => self.songs_page("Songs".into(), "No songs yet."),
            Page::Favorites => self.songs_page("Favourites".into(), "Press the heart on a song to keep it here."),
            Page::Album(name, artist) => self.album_page(name, artist),
            Page::Artist(name) => self.artist_page(name),
            Page::Playlist(id) => self.playlist_page(*id),
            Page::Setup => self.setup_page(),
        }
    }

    fn heading<'a>(&self, words: String, below: Option<String>) -> Row<'a, Message> {
        let look = &self.look;
        let mut names = row![line(words, look.sz(20.0), look.text).font(bold())].spacing(10).align_y(Alignment::Center);
        if let Some(below) = below {
            names = names.push(line(below, look.sz(12.0), look.dim));
        }
        Row::new().push(names).push(horizontal_space()).spacing(8).height(Length::Fixed(40.0)).align_y(Alignment::Center)
    }

    fn message_page<'a>(&self, kind: Icon, title: &'a str, words: &'a str, buttons: Row<'a, Message>) -> Element<'a, Message> {
        let look = &self.look;
        container(
            column![
                icon(kind, 46.0, with_alpha(accent_ink(look), 0.8)),
                text(title).size(look.sz(20.0)).font(bold()),
                text(words).size(look.sz(13.0)).color(look.dim),
                vertical_space().height(4),
                buttons,
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .into()
    }

    fn empty_library(&self) -> Element<'_, Message> {
        let look = &self.look;
        if self.scanning {
            return self.message_page(Icon::MusicNote, "Looking for music…", "This takes longer the first time.", Row::new());
        }
        self.message_page(
            Icon::MusicNote,
            "No music yet",
            "Put songs in your Music folder, or choose another folder.",
            row![
                pill(look, None, "Choose a folder…", true, Some(Message::AddFolderClicked)),
                pill(look, None, "Look again", false, Some(Message::RescanLibrary)),
            ]
            .spacing(10),
        )
    }

    fn songs_page(&self, title: String, empty: &'static str) -> Element<'_, Message> {
        let look = &self.look;
        if self.shown.is_empty() {
            return column![
                self.heading(title, None),
                container(text(empty).size(look.sz(13.0)).color(look.dim)).center(Length::Fill),
            ]
            .into();
        }
        let head = self
            .heading(title, Some(count(self.shown.len(), "song")))
            .push(pill(look, Some(Icon::Shuffle), "Shuffle", false, Some(Message::ShuffleShown)))
            .push(pill(look, Some(Icon::Play), "Play", true, Some(Message::PlayShown(0))));
        column![container(head).padding(Padding { right: 12.0, ..Padding::ZERO }), self.song_list(&self.shown, 0, true, false)]
            .spacing(10)
            .into()
    }

    /// Rows for `ids`. `base` is where the list starts in the queue (the "up next" list), else 0.
    fn song_list<'a>(&'a self, ids: &'a [i64], base: usize, covers: bool, queue: bool) -> Element<'a, Message> {
        let (first, last, above, below) = self.visible(ids.len(), self.row_height());
        let mut list = Column::new().push(vertical_space().height(above)).width(Length::Fill);
        for (n, id) in ids.iter().enumerate().take(last).skip(first) {
            if let Some(track) = self.track_by_id(*id) {
                let press = if queue { Message::PlayTrackInQueue(base + n) } else { Message::PlayShown(n) };
                list = list.push(self.song_row(track, n, covers, queue, press));
            }
        }
        self.scroller(list.push(vertical_space().height(below)))
    }

    fn song_row<'a>(&'a self, track: &'a Track, n: usize, covers: bool, queue: bool, press: Message) -> Element<'a, Message> {
        let look = &self.look;
        let current = !queue && self.current_track().is_some_and(|t| t.id == track.id);
        let hovered = self.hovered == Some(n);
        let width = self.page_width() - 12.0;
        // What is left for the words, after the picture, the two buttons, the time and the gaps.
        let words = width - 24.0 - 38.0 - 12.0 - 72.0 - 12.0 - look.sz(48.0) - 12.0;
        let with_album = covers && words > 420.0;
        let album_w = if with_album { words * 0.38 } else { 0.0 };
        let name_w = words - album_w - if with_album { 12.0 } else { 0.0 };

        let first: Element<'_, Message> = if covers {
            let art = cover(look, track.cover_path.as_deref(), 38.0, Icon::MusicNote);
            if current || hovered {
                // What a click does, or what is playing, over the picture.
                let l = look.clone();
                let kind = if current && self.playing { Icon::Waveform } else { Icon::Play };
                stack![
                    art,
                    container(icon(kind, 16.0, if current { accent_ink(look) } else { look.text }))
                        .center(Length::Fixed(38.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(with_alpha(l.bg, 0.68))),
                            border: Border { radius: Radius::from(38.0 * db::COVER_ROUNDING), ..Border::default() },
                            ..container::Style::default()
                        }),
                ]
                .into()
            } else {
                art
            }
        } else {
            let mark: Element<'_, Message> = if current && self.playing {
                icon(Icon::Waveform, 15.0, accent_ink(look)).into()
            } else if hovered || current {
                icon(Icon::Play, 14.0, if current { accent_ink(look) } else { look.text }).into()
            } else {
                let number = if track.track_no > 0 { track.track_no as usize } else { n + 1 };
                text(number.to_string()).size(look.sz(12.5)).color(look.dim).into()
            };
            container(mark).center(Length::Fixed(38.0)).into()
        };

        let ink = if current { accent_ink(look) } else { look.text };
        let mut names = Column::new()
            .push(line(fit(&track.title, name_w, look.sz(13.0)), look.sz(13.0), ink))
            .spacing(1)
            .width(Length::Fixed(name_w))
            .clip(true);
        // An album says who it is by at the top.
        if covers {
            names = names.push(line(fit(&track.artist, name_w, look.sz(11.5)), look.sz(11.5), look.dim));
        }

        let mut cells = row![first, names].spacing(12).align_y(Alignment::Center);
        if with_album {
            cells = cells.push(
                container(line(fit(&track.album, album_w, look.sz(12.0)), look.sz(12.0), look.dim))
                    .width(Length::Fixed(album_w))
                    .clip(true),
            );
        }
        // Out of the way until the pointer is on the row; a favourite keeps its heart.
        let mut actions = Row::new().spacing(0).align_y(Alignment::Center);
        if hovered {
            actions = match &self.page {
                Page::Playlist(id) if !queue && self.search.trim().is_empty() => actions.push(round(
                    look, Icon::Close, 13.0, false, Some(Message::RemoveFromPlaylist(*id, track.id)), "Remove from this playlist",
                )),
                _ => actions.push(round(look, Icon::Plus, 14.0, false, Some(Message::OpenDialog(Some(track.id))), "Add to a playlist")),
            };
        }
        if hovered || track.favorite {
            actions = actions.push(round(
                look,
                if track.favorite { Icon::HeartFilled } else { Icon::Heart },
                14.0,
                track.favorite,
                Some(Message::ToggleFavorite(track.id)),
                "Favourite",
            ));
        }
        cells = cells
            .push(container(actions).width(Length::Fixed(72.0)).align_x(Alignment::End))
            .push(
                container(text(format_time(track.duration)).size(look.sz(12.0)).color(look.dim))
                    .width(Length::Fixed(look.sz(48.0)))
                    .align_x(Alignment::End),
            );
        mouse_area(
            button(cells)
                .width(Length::Fill)
                .height(Length::Fixed(self.row_height()))
                .padding(Padding::from([6, 12]))
                .style(quiet(look, current, 10.0))
                .on_press(press),
        )
        .on_enter(Message::Hover(Some(n)))
        .on_exit(Message::HoverEnded(n))
        .into()
    }

    /// What is playing, large, and what comes next.
    fn now_page(&self) -> Element<'_, Message> {
        let look = &self.look;
        let Some(track) = self.current_track() else {
            return self.message_page(
                Icon::MusicNote,
                "Nothing is playing",
                "Pick a song or an album, or play everything.",
                row![pill(look, Some(Icon::Play), "Play everything", true, Some(Message::PlayEverything))],
            );
        };
        let next = self.queue_pos.map_or(0, |at| at + 1).min(self.queue.len());
        let size = (self.window_size.height * 0.32).clamp(150.0, 340.0);
        let words = self.page_width() - 12.0 - size - 24.0 - 40.0;
        let names = column![
            line(if self.playing { "Now playing" } else { "Paused" }.into(), look.sz(12.0), look.dim),
            line(fit(&track.title, words, look.sz(28.0)), look.sz(28.0), look.text).font(bold()),
            vertical_space().height(2),
            self.link(&track.artist, words, 15.0, look.text, Message::Go(Page::Artist(track.artist.clone()))),
            self.link(&track.album, words, 13.0, look.dim, Message::Go(Page::Album(track.album.clone(), track.artist.clone()))),
            vertical_space().height(8),
            row![
                pill(
                    look,
                    Some(if track.favorite { Icon::HeartFilled } else { Icon::Heart }),
                    if track.favorite { "In favourites" } else { "Favourite" },
                    false,
                    Some(Message::ToggleFavorite(track.id)),
                ),
                pill(look, Some(Icon::Plus), "Add to playlist", false, Some(Message::OpenDialog(Some(track.id)))),
            ]
            .spacing(8),
        ]
        .spacing(3);
        // Lit by the colour of the cover, as the Store's app of the day is by the accent.
        let tint = self.tint.unwrap_or(look.accent);
        let (l, strong) = (look.clone(), if look.light { 0.30 } else { 0.42 });
        let card = container(
            row![cover(look, track.cover_path.as_deref(), size, Icon::MusicNote), names].spacing(24).align_y(Alignment::Center),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(if l.contrast {
                Background::Color(l.panel)
            } else {
                gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
                    .add_stop(0.0, with_alpha(tint, strong))
                    .add_stop(1.0, with_alpha(l.raised, 0.45))
                    .into()
            }),
            border: Border {
                color: l.glass_rim(0.08),
                width: if l.contrast { 2.0 } else { 1.0 },
                radius: Radius::from(18.0),
            },
            ..container::Style::default()
        });

        let rest = &self.queue[next..];
        let below: Element<'_, Message> = if rest.is_empty() {
            container(text("This is the last song.").size(look.sz(13.0)).color(look.dim)).padding(Padding::from([4, 0])).into()
        } else {
            self.song_list(rest, next, true, true)
        };
        column![
            container(card).padding(Padding { right: 12.0, ..Padding::ZERO }),
            self.heading("Up next".into(), (!rest.is_empty()).then(|| count(rest.len(), "song"))),
            below,
        ]
        .spacing(6)
        .into()
    }

    /// Words that go somewhere.
    fn link<'a>(&self, words: &str, width: f32, size: f32, ink: Color, to: Message) -> Element<'a, Message> {
        let accent = accent_ink(&self.look);
        button(text(fit(words, width, self.look.sz(size))).size(self.look.sz(size)).wrapping(Wrapping::None).shaping(Shaping::Advanced))
            .padding(0)
            .style(move |_, status| flat(None, 0.0, if status == button::Status::Active { ink } else { accent }))
            .on_press(to)
            .into()
    }

    /// Covers in rows that fill the page: as many as fit, all the same size.
    fn tiles<'a>(&self, tiles: Vec<(Option<&'a Path>, &'a str, String, Message)>, kind: Icon) -> Element<'a, Message> {
        let look = &self.look;
        let width = self.page_width() - 12.0;
        let across = ((width + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor().max(1.0) as usize;
        let tile_w = ((width + TILE_GAP) / across as f32 - TILE_GAP).floor();
        let art = tile_w - 20.0;
        let height = art + 20.0 + 8.0 + look.sz(13.0) * 1.4 + look.sz(11.5) * 1.4 + TILE_GAP;
        let (first, last, above, below) = self.visible(tiles.len().div_ceil(across), height);
        let mut grid = Column::new().push(vertical_space().height(above));
        for chunk in tiles.chunks(across).take(last).skip(first) {
            let mut line_of = Row::new().spacing(TILE_GAP).height(Length::Fixed(height));
            for (path, name, under, message) in chunk {
                line_of = line_of.push(
                    button(
                        column![
                            cover(look, *path, art, kind),
                            vertical_space().height(8),
                            line(fit(name, art, look.sz(13.0)), look.sz(13.0), look.text),
                            line(fit(under, art, look.sz(11.5)), look.sz(11.5), look.dim),
                        ]
                        .width(Length::Fixed(art))
                        .clip(true),
                    )
                    .padding(10)
                    .style(quiet(look, false, 14.0))
                    .on_press(message.clone()),
                );
            }
            grid = grid.push(line_of);
        }
        self.scroller(grid.push(vertical_space().height(below)))
    }

    fn matches(&self, words: &str) -> bool {
        let query = self.search.trim().to_lowercase();
        query.is_empty() || words.to_lowercase().contains(&query)
    }

    fn albums_page(&self) -> Element<'_, Message> {
        let tiles: Vec<_> = self
            .library
            .albums
            .iter()
            .filter(|a| self.matches(&a.name) || self.matches(&a.artist))
            .map(|a| {
                (a.cover_path.as_deref(), a.name.as_str(), a.artist.clone(), Message::Go(Page::Album(a.name.clone(), a.artist.clone())))
            })
            .collect();
        self.tiles_page("Albums", "album", tiles, Icon::Albums)
    }

    fn artists_page(&self) -> Element<'_, Message> {
        let tiles: Vec<_> = self
            .library
            .artists
            .iter()
            .filter(|a| self.matches(&a.name))
            .map(|a| {
                let under = format!("{}, {}", count(a.album_count, "album"), count(a.track_count, "song"));
                (a.cover_path.as_deref(), a.name.as_str(), under, Message::Go(Page::Artist(a.name.clone())))
            })
            .collect();
        self.tiles_page("Artists", "artist", tiles, Icon::Artists)
    }

    fn tiles_page<'a>(
        &self, title: &str, what: &str, tiles: Vec<(Option<&'a Path>, &'a str, String, Message)>, kind: Icon,
    ) -> Element<'a, Message> {
        let look = &self.look;
        let head = self.heading(title.into(), Some(count(tiles.len(), what)));
        if tiles.is_empty() {
            return column![head, container(text("Nothing matches that.").size(look.sz(13.0)).color(look.dim)).center(Length::Fill)]
                .into();
        }
        column![head, self.tiles(tiles, kind)].spacing(8).into()
    }

    /// The top of an album, an artist or a playlist.
    fn banner<'a>(
        &self, art: Option<&Path>, kind: Icon, title: &str, under: Element<'a, Message>, more: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let look = &self.look;
        let words = self.page_width() - 132.0 - 20.0 - 60.0;
        let some = !self.shown.is_empty();
        let mut buttons = row![
            pill(look, Some(Icon::Play), "Play", true, some.then_some(Message::PlayShown(0))),
            pill(look, Some(Icon::Shuffle), "Shuffle", false, some.then_some(Message::ShuffleShown)),
        ]
        .spacing(8);
        if let Some(more) = more {
            buttons = buttons.push(more);
        }
        container(
            row![
                container(round(look, Icon::Back, 16.0, false, Some(Message::Back), "Back")).align_top(Length::Fixed(132.0)),
                cover(look, art, 132.0, kind),
                column![
                    line(fit(title, words, look.sz(24.0)), look.sz(24.0), look.text).font(bold()),
                    under,
                    vertical_space().height(8),
                    buttons,
                ]
                .spacing(3)
                .width(Length::Fill),
            ]
            .spacing(14)
            .align_y(alignment::Vertical::Center),
        )
        .padding(Padding { top: 4.0, right: 12.0, bottom: 6.0, left: 0.0 })
        .into()
    }

    fn length_of_shown(&self) -> String {
        let minutes = (self.shown.iter().filter_map(|id| self.track_by_id(*id)).map(|t| t.duration).sum::<f64>() / 60.0).round() as u64;
        let songs = count(self.shown.len(), "song");
        match minutes {
            0 => songs,
            1..=59 => format!("{songs}, {minutes} min"),
            _ => format!("{songs}, {} h {} min", minutes / 60, minutes % 60),
        }
    }

    fn album_page<'a>(&'a self, name: &'a str, artist: &'a str) -> Element<'a, Message> {
        let look = &self.look;
        let art = self.shown.iter().filter_map(|id| self.track_by_id(*id)).find_map(|t| t.cover_path.as_deref());
        let under = column![
            self.link(artist, 400.0, 14.0, look.text, Message::Go(Page::Artist(artist.into()))),
            line(self.length_of_shown(), look.sz(12.0), look.dim),
        ]
        .spacing(3);
        column![self.banner(art, Icon::Albums, name, under.into(), None), self.song_list(&self.shown, 0, false, false)].spacing(8).into()
    }

    fn artist_page<'a>(&'a self, name: &'a str) -> Element<'a, Message> {
        let look = &self.look;
        let art = self.shown.iter().filter_map(|id| self.track_by_id(*id)).find_map(|t| t.cover_path.as_deref());
        let under = line(self.length_of_shown(), look.sz(12.0), look.dim);
        column![self.banner(art, Icon::Artists, name, under.into(), None), self.song_list(&self.shown, 0, true, false)].spacing(8).into()
    }

    fn playlist_page(&self, id: i64) -> Element<'_, Message> {
        let look = &self.look;
        let Some(list) = self.library.playlists.iter().find(|p| p.id == id) else { return text("").into() };
        let art = self.shown.iter().filter_map(|id| self.track_by_id(*id)).find_map(|t| t.cover_path.as_deref());
        let sure = self.confirm_delete == Some(id);
        let delete = pill(
            look,
            Some(Icon::Trash),
            if sure { "Click again to delete" } else { "Delete" },
            false,
            Some(if sure { Message::DeletePlaylist(id) } else { Message::AskDeletePlaylist(id) }),
        );
        let under = line(self.length_of_shown(), look.sz(12.0), look.dim);
        let songs: Element<'_, Message> = if self.shown.is_empty() {
            container(text("Point at any song and press + to add it here.").size(look.sz(13.0)).color(look.dim)).center(Length::Fill).into()
        } else {
            self.song_list(&self.shown, 0, true, false)
        };
        column![self.banner(art, Icon::Playlists, &list.name, under.into(), Some(delete)), songs].spacing(8).into()
    }

    fn setup_page(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut folders = Column::new().spacing(8);
        for folder in &self.library.folders {
            let l = look.clone();
            folders = folders.push(
                container(
                    row![
                        icon(Icon::Folder, 17.0, accent_ink(look)),
                        line(folder.to_string_lossy().into_owned(), look.sz(13.0), look.text),
                        horizontal_space(),
                        pill(look, None, "Remove", false, Some(Message::RemoveFolder(folder.clone()))),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(Padding { top: 8.0, right: 8.0, bottom: 8.0, left: 16.0 })
                .style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(l.raised, 0.45))),
                    border: Border { color: l.glass_rim(0.06), width: 1.0, radius: Radius::from(14.0) },
                    ..container::Style::default()
                }),
            );
        }
        let head = self
            .heading("Music folders".into(), None)
            .push(pill(
                look, Some(Icon::Refresh), if self.scanning { "Looking…" } else { "Look again" }, false,
                (!self.scanning).then_some(Message::RescanLibrary),
            ))
            .push(pill(look, Some(Icon::Plus), "Add a folder…", true, Some(Message::AddFolderClicked)));
        column![
            container(head).padding(Padding { right: 12.0, ..Padding::ZERO }),
            text("Bragi plays the music in these folders. Nothing leaves this computer.").size(look.sz(13.0)).color(look.dim),
            text(&self.status).size(look.sz(12.0)).color(look.dim),
            self.scroller(folders),
        ]
        .spacing(10)
        .into()
    }

    /// Name a new playlist, or choose one for a song.
    fn playlist_dialog(&self) -> Element<'_, Message> {
        let look = &self.look;
        let track = self.dialog.flatten().and_then(|id| self.track_by_id(id));
        let mut content = Column::new().spacing(12);
        if let Some(track) = track {
            content = content.push(
                column![
                    text("Add to a playlist").size(look.sz(17.0)).font(bold()),
                    line(fit(&track.title, 300.0, look.sz(12.5)), look.sz(12.5), look.dim),
                ]
                .spacing(2),
            );
            if !self.library.playlists.is_empty() {
                let mut lists = Column::new().spacing(2);
                for list in &self.library.playlists {
                    let inside = list.track_ids.contains(&track.id);
                    lists = lists.push(
                        button(
                            row![
                                icon(if inside { Icon::Check } else { Icon::Playlists }, 15.0, accent_ink(look)),
                                line(fit(&list.name, 250.0, look.sz(13.0)), look.sz(13.0), look.text),
                            ]
                            .spacing(12)
                            .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .padding(Padding::from([8, 12]))
                        .style(quiet(look, false, 10.0))
                        .on_press_maybe((!inside).then_some(Message::AddToPlaylist(list.id, track.id))),
                    );
                }
                let l = look.clone();
                content = content.push(
                    container(scrollable(lists).style(move |_, s| l.scrollable_style(s))).max_height(220.0),
                );
            }
        } else {
            content = content.push(text("New playlist").size(look.sz(17.0)).font(bold()));
        }
        let l = look.clone();
        let named = !self.new_playlist_name.trim().is_empty();
        content = content.push(
            row![
                text_input("Name of a new playlist", &self.new_playlist_name)
                    .id(playlist_name_id())
                    .on_input(Message::NewPlaylistNameChanged)
                    .on_submit(Message::CreatePlaylist)
                    .padding(Padding::from([8, 12]))
                    .size(look.sz(13.0))
                    .style(move |_, s| l.input_style(s)),
                pill(look, None, "Create", true, named.then_some(Message::CreatePlaylist)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        let l = look.clone();
        let card = container(content).padding(20).width(Length::Fixed(380.0)).style(move |_| container::Style {
            background: Some(Background::Color(l.panel)),
            border: Border { color: with_alpha(l.accent, 0.30), width: 1.0, radius: Radius::from(16.0) },
            text_color: Some(l.text),
            ..container::Style::default()
        });
        let radius = if self.maximized { 0.0 } else { 18.0 };
        opaque(
            mouse_area(container(opaque(card)).center(Length::Fill).style(move |_| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.5))),
                border: Border { radius: Radius::from(radius), ..Border::default() },
                ..container::Style::default()
            }))
            .on_press(Message::CloseDialog),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_end_in_an_ellipsis() {
        assert_eq!(fit("Aurora", 200.0, 13.0), "Aurora");
        let cut = fit("A very long song title that does not fit", 100.0, 13.0);
        assert!(cut.ends_with('…') && cut.chars().count() < 18);
        assert_eq!(count(1, "song"), "1 song");
        assert_eq!(count(2, "album"), "2 albums");
    }
}
