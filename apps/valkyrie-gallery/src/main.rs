//! `valkyrie-gallery` (Baldr): a pure-local frosted-glass photo gallery for ValkyrieOS.
//!
//! Shows the pictures in `~/Pictures` and any other folders added in Setup, newest first and
//! grouped by month, with favourites, albums and a lightbox. Thumbnails go in the freedesktop
//! cache that other file managers read too. Opened with a file (`baldr
//! picture.jpg`), it starts in the lightbox with the other pictures of that folder.
//!
//! Nothing is uploaded and no picture is ever rewritten: turning a picture only changes how it
//! is shown.

mod library;
mod meta;
mod pictures;

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use iced::{
    alignment, event, keyboard, mouse,
    widget::{
        button, canvas, column, container, image, mouse_area, row, scrollable, slider, stack, text, text_input,
        tooltip, Column, Row, Space,
    },
    window, Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Point, Rectangle,
    Size, Subscription, Task, Vector,
};
use valkyrie_core::{config, fileops, theme, wallpaper};
use valkyrie_theme::{icon, portal, title_bar, with_alpha, Icon, Look};

use crate::{
    library::{Album, Library, Photo},
    meta::Meta,
    pictures::View,
};

const APP_ID: &str = "org.valkyrieos.Gallery";
const RAIL_W: f32 = 60.0;
const DRAWER_W: f32 = 290.0;
const GAP: f32 = 8.0;
const HEADER_H: f32 = 46.0;
const SLIDE_EVERY: Duration = Duration::from_secs(4);
/// Pictures whose details are read in one go, before the grid catches up.
const DETAILS_BATCH: usize = 150;

fn grid_id() -> scrollable::Id {
    scrollable::Id::new("grid")
}

/// The box around the grid, measured to lay rows out for its real width.
fn grid_box_id() -> container::Id {
    container::Id::new("grid-box")
}

fn measure_grid() -> Task<Message> {
    container::visible_bounds(grid_box_id()).map(Message::GridMeasured)
}

#[derive(Clone, Debug, PartialEq)]
enum Page {
    Photos,
    Favorites,
    Folders,
    Folder(PathBuf),
    Albums,
    Album(i64),
    Setup,
}

#[derive(Clone, Debug)]
enum Thumb {
    Loading,
    Ready(image::Handle),
    Failed,
}

/// A run of the grid: a month's heading, or a row of tiles (`shown[start..end]`), its height,
/// and whether it fills the width.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Heading(String, usize),
    Tiles(usize, usize, f32, bool),
}

struct Lightbox {
    list: Vec<PathBuf>,
    index: usize,
    /// The picture's size and pixels, once decoded.
    picture: Option<(Size, image::Handle)>,
    meta: Option<Meta>,
    error: Option<String>,
    turns: u8,
    full_res: bool,
    full_requested: bool,
    view: View,
    stage: Size,
    slideshow: Option<Instant>,
    info: bool,
    wallpaper_menu: bool,
    /// Opened with a file rather than from the grid.
    outside: bool,
}

impl Lightbox {
    fn path(&self) -> &Path {
        &self.list[self.index]
    }
}

#[derive(Clone, Debug)]
enum Message {
    Tick,
    GridMeasured(Option<Rectangle>),
    ReloadLook,
    PointerMoved(Point),
    PointerReleased,
    WindowResized(Size),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
    Modifiers(keyboard::Modifiers),
    Key(keyboard::Key, keyboard::Modifiers),
    // The library
    FilesScanned(Vec<PathBuf>),
    DetailsRead(Vec<PathBuf>),
    Rescan,
    ThumbsMade(Vec<(PathBuf, Option<image::Handle>)>),
    // Browsing
    Go(Page),
    Search(String),
    TileSize(f32),
    Scrolled(scrollable::Viewport),
    TileClicked(usize),
    SelectAll,
    ClearSelection,
    ToggleDetails,
    FavoriteSelected,
    TrashSelected,
    Trashed(Vec<PathBuf>, Result<(), String>),
    ToggleAlbumPicker,
    NewAlbumName(String),
    AddToAlbum(Option<i64>),
    RemoveFromAlbum,
    DeleteAlbum(i64),
    AddFolder,
    FolderPicked(Option<PathBuf>),
    RemoveFolder(PathBuf),
    // The lightbox
    Open(usize),
    CloseLightbox,
    Step(i32),
    ShowAt(usize),
    Shown(u64, Result<(Size, image::Handle, Meta, bool), String>),
    FullResLoaded(u64, Result<(Size, image::Handle), String>),
    Zoom(f32, Vector, Size),
    Pan(Vector, Size),
    Fit,
    Rotate,
    ToggleSlideshow,
    ToggleInfo,
    FavoriteCurrent,
    TrashCurrent,
    EditCurrent,
    ToggleWallpaperMenu,
    SetWallpaper(bool),
}

struct Baldr {
    look: Look,
    frame_parity: bool,
    window_size: Size,
    /// The grid's real width, asked from the layout (`container::visible_bounds`) on every
    /// tick. Rows are laid out for it: a width guessed from the window size could be off.
    measured_grid: Option<f32>,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    modifiers: keyboard::Modifiers,

    library: Option<Library>,
    photos: Vec<Photo>,
    by_path: HashMap<PathBuf, usize>,
    albums: Vec<Album>,
    folders: Vec<PathBuf>,
    /// Folders holding pictures: (folder, how many, newest picture).
    folder_list: Vec<(PathBuf, usize, PathBuf)>,
    album_members: BTreeSet<PathBuf>,

    page: Page,
    search: String,
    tile: f32,
    shown: Vec<usize>,
    scroll_y: f32,
    viewport_h: Option<f32>,
    selected: BTreeSet<PathBuf>,
    anchor: Option<usize>,
    last_click: Option<(usize, Instant)>,
    details_open: bool,
    album_picker: bool,
    new_album: String,
    thumbs: HashMap<PathBuf, Thumb>,

    scanning: Option<String>,
    status: String,
    status_until: Option<Instant>,

    lightbox: Option<Lightbox>,
    request: u64,
    can_edit: bool,
    in_session: bool,
}

impl Baldr {
    fn new(opened: Option<PathBuf>) -> (Self, Task<Message>) {
        let library = Library::open(&library::database_file()).ok();
        if let Some(library) = &library {
            library.ensure_default_folder();
        }
        let mut app = Self {
            look: Look::load(),
            frame_parity: false,
            window_size: Size::new(1180.0, 760.0),
            measured_grid: None,
            cursor_pos: Point::ORIGIN,
            resizing: None,
            modifiers: keyboard::Modifiers::default(),
            library,
            photos: Vec::new(),
            by_path: HashMap::new(),
            albums: Vec::new(),
            folders: Vec::new(),
            folder_list: Vec::new(),
            album_members: BTreeSet::new(),
            page: Page::Photos,
            search: String::new(),
            tile: 150.0,
            shown: Vec::new(),
            scroll_y: 0.0,
            viewport_h: None,
            selected: BTreeSet::new(),
            anchor: None,
            last_click: None,
            details_open: false,
            album_picker: false,
            new_album: String::new(),
            thumbs: HashMap::new(),
            scanning: Some("Looking for pictures…".into()),
            status: String::new(),
            status_until: None,
            lightbox: None,
            request: 0,
            can_edit: on_path("valkyrie-snip"),
            in_session: theme::in_valkyrie_session(),
        };
        if app.library.is_none() {
            app.scanning = None;
            app.say("Could not open the photo index; nothing will be remembered.");
        }
        app.reload();
        let mut tasks = vec![app.scan()];
        if let Some(path) = opened {
            let list = library::siblings(&path);
            let index = list.iter().position(|p| p == &path).unwrap_or(0);
            tasks.push(app.open_lightbox(list, index, true));
        }
        tasks.push(app.request_thumbs());
        (app, Task::batch(tasks))
    }

    fn say(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(4));
    }

    // ---- The library

    fn scan(&self) -> Task<Message> {
        if self.library.is_none() {
            return Task::none();
        }
        Task::perform(
            blocking(|| {
                Library::open(&library::database_file()).map(|l| l.scan_files().0).unwrap_or_default()
            }),
            Message::FilesScanned,
        )
    }

    fn read_some_details(&mut self, mut left: Vec<PathBuf>) -> Task<Message> {
        if left.is_empty() {
            self.scanning = None;
            return Task::none();
        }
        let now: Vec<PathBuf> = left.drain(..left.len().min(DETAILS_BATCH)).collect();
        self.scanning = Some(format!("Reading picture details… {} to go", left.len() + now.len()));
        Task::perform(
            blocking(move || {
                if let Ok(library) = Library::open(&library::database_file()) {
                    library.read_details(&now);
                }
                left
            }),
            Message::DetailsRead,
        )
    }

    /// Read the index again and redo the lists that come from it.
    fn reload(&mut self) {
        let Some(library) = &self.library else { return };
        self.photos = library.photos();
        self.albums = library.albums();
        self.folders = library.folders();
        self.by_path = self.photos.iter().enumerate().map(|(i, p)| (p.path.clone(), i)).collect();
        let mut folders: HashMap<PathBuf, (usize, PathBuf)> = HashMap::new();
        for photo in &self.photos {
            // Photos come newest first, so the first one seen is the cover.
            folders.entry(photo.folder()).or_insert((0, photo.path.clone())).0 += 1;
        }
        let mut folder_list: Vec<(PathBuf, usize, PathBuf)> =
            folders.into_iter().map(|(folder, (count, cover))| (folder, count, cover)).collect();
        folder_list.sort_by(|a, b| {
            valkyrie_core::files::natural_order(&a.0.to_string_lossy(), &b.0.to_string_lossy())
        });
        self.folder_list = folder_list;
        if let Page::Album(id) = self.page {
            self.album_members = library.album_paths(id).into_iter().collect();
        }
        self.refilter();
    }

    /// Which pictures the page shows, after the search.
    fn refilter(&mut self) {
        let wanted = |photo: &Photo| match &self.page {
            Page::Photos => true,
            Page::Favorites => photo.favorite,
            Page::Folder(folder) => &photo.folder() == folder,
            Page::Album(_) => self.album_members.contains(&photo.path),
            Page::Folders | Page::Albums | Page::Setup => false,
        };
        self.shown = self
            .photos
            .iter()
            .enumerate()
            .filter(|(_, p)| wanted(p) && library::matches(p, &self.search))
            .map(|(i, _)| i)
            .collect();
        let by_path = &self.by_path;
        self.selected.retain(|p| by_path.contains_key(p));
        self.anchor = self.anchor.filter(|a| *a < self.shown.len());
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected.iter().cloned().collect()
    }

    // ---- The grid's shape

    fn drawer_shown(&self) -> bool {
        self.details_open && self.selected.len() == 1 && self.page_has_grid()
    }

    fn page_has_grid(&self) -> bool {
        matches!(self.page, Page::Photos | Page::Favorites | Page::Folder(_) | Page::Album(_))
    }

    fn grid_width(&self) -> f32 {
        if let Some(measured) = self.measured_grid {
            // Less the scrollbar and its spacing (the grid's scrollable embeds it).
            return (measured - 14.0).max(120.0);
        }
        let mut width = self.window_size.width - 24.0 - RAIL_W - 10.0 - 14.0;
        if self.drawer_shown() {
            width -= DRAWER_W + 10.0;
        }
        width.max(120.0)
    }

    /// A picture's shape (width / height) after saved rotation; 3:2 until its size is known.
    fn aspect(&self, i: usize) -> f32 {
        let (width, height) = self.photos[self.shown[i]].display_size();
        if width > 0 && height > 0 {
            (width as f32 / height as f32).clamp(0.4, 4.0)
        } else {
            1.5
        }
    }

    fn rotation_for(&self, path: &Path) -> u8 {
        self.by_path.get(path).and_then(|&i| self.photos.get(i)).map_or(0, |p| p.rotation % 4)
    }

    fn lines(&self) -> Vec<Line> {
        let times: Vec<i64> = self.shown.iter().map(|&i| self.photos[i].taken).collect();
        let width = self.grid_width();
        let mut lines = Vec::new();
        for (month, first, count) in library::months(&times, library::month_of) {
            lines.push(Line::Heading(library::month_label(month), count));
            let aspects: Vec<f32> = (first..first + count).map(|i| self.aspect(i)).collect();
            for (start, end, height, full) in pictures::justify(&aspects, width, self.tile, GAP) {
                lines.push(Line::Tiles(first + start, first + end, height, full));
            }
        }
        lines
    }

    fn line_height(&self, line: &Line) -> f32 {
        match line {
            Line::Heading(..) => HEADER_H,
            Line::Tiles(_, _, height, _) => height + GAP,
        }
    }

    /// The lines near the visible part of the grid: (lines, height above them, height below).
    fn visible_lines(&self) -> (Vec<Line>, f32, f32) {
        let lines = self.lines();
        let view_h = self.viewport_h.unwrap_or(self.window_size.height);
        let (from, to) = (self.scroll_y - 600.0, self.scroll_y + view_h + 600.0);
        let mut y = 0.0;
        let (mut above, mut below) = (0.0, 0.0);
        let mut shown = Vec::new();
        for line in lines {
            let h = self.line_height(&line);
            if y + h < from {
                above += h;
            } else if y > to {
                below += h;
            } else {
                shown.push(line);
            }
            y += h;
        }
        (shown, above, below)
    }

    // ---- Thumbnails

    /// Pictures on screen (or about to be) whose thumbnails are not known yet.
    fn wanted_thumbs(&self) -> Vec<PathBuf> {
        let mut wanted: Vec<PathBuf> = Vec::new();
        if let Some(lb) = &self.lightbox {
            let (from, to) = filmstrip_range(lb.index, lb.list.len());
            wanted.extend(lb.list[from..to].iter().cloned());
        } else {
            match &self.page {
                Page::Folders => wanted.extend(self.folder_list.iter().map(|f| f.2.clone())),
                Page::Albums => wanted.extend(self.albums.iter().filter_map(|a| a.cover.clone())),
                Page::Setup => {}
                _ => {
                    for line in self.visible_lines().0 {
                        if let Line::Tiles(start, end, ..) = line {
                            wanted.extend(self.shown[start..end].iter().map(|&i| self.photos[i].path.clone()));
                        }
                    }
                }
            }
        }
        wanted.retain(|p| !self.thumbs.contains_key(p));
        wanted.dedup();
        wanted
    }

    fn request_thumbs(&mut self) -> Task<Message> {
        let wanted = self.wanted_thumbs();
        if wanted.is_empty() {
            return Task::none();
        }
        let mut jobs = Vec::with_capacity(wanted.len());
        for path in wanted {
            let turns = self.rotation_for(&path);
            self.thumbs.insert(path.clone(), Thumb::Loading);
            jobs.push((path, turns));
        }
        Task::perform(blocking(move || make_thumbs(jobs)), Message::ThumbsMade)
    }

    // ---- The lightbox

    fn open_lightbox(&mut self, list: Vec<PathBuf>, index: usize, outside: bool) -> Task<Message> {
        if list.is_empty() {
            return Task::none();
        }
        let index = index.min(list.len() - 1);
        let turns = self.rotation_for(&list[index]);
        let stage = Size::new(self.window_size.width - 40.0, self.window_size.height - 200.0);
        self.lightbox = Some(Lightbox {
            index,
            list,
            picture: None,
            meta: None,
            error: None,
            turns,
            full_res: false,
            full_requested: false,
            view: View::default(),
            stage,
            slideshow: None,
            info: false,
            wallpaper_menu: false,
            outside,
        });
        Task::batch([self.load_picture(), self.request_thumbs()])
    }

    fn load_picture(&mut self) -> Task<Message> {
        let Some(lb) = &mut self.lightbox else { return Task::none() };
        self.request += 1;
        let request = self.request;
        lb.picture = None;
        lb.error = None;
        lb.full_res = false;
        lb.full_requested = false;
        lb.view = View::default();
        lb.wallpaper_menu = false;
        let path = lb.path().to_path_buf();
        let turns = lb.turns;
        Task::perform(
            blocking(move || {
                let shown = pictures::for_screen(&path, turns, Some(pictures::SHOWN_SIDE))?;
                let size = Size::new(shown.width as f32, shown.height as f32);
                let handle = image::Handle::from_rgba(shown.width, shown.height, shown.pixels);
                Ok((size, handle, meta::read(&path), shown.full_res))
            }),
            move |result| Message::Shown(request, result),
        )
    }

    fn load_full_res(&mut self) -> Task<Message> {
        let Some(lb) = &mut self.lightbox else { return Task::none() };
        if lb.full_res || lb.full_requested {
            return Task::none();
        }
        lb.full_requested = true;
        let request = self.request;
        let path = lb.path().to_path_buf();
        let turns = lb.turns;
        Task::perform(
            blocking(move || {
                let shown = pictures::for_screen(&path, turns, None)?;
                let size = Size::new(shown.width as f32, shown.height as f32);
                let handle = image::Handle::from_rgba(shown.width, shown.height, shown.pixels);
                Ok((size, handle))
            }),
            move |result| Message::FullResLoaded(request, result),
        )
    }

    fn step(&mut self, by: i32) -> Task<Message> {
        let next_path = {
            let Some(lb) = &mut self.lightbox else { return Task::none() };
            let count = lb.list.len() as i32;
            let next = (lb.index as i32 + by).rem_euclid(count) as usize;
            if next == lb.index {
                return Task::none();
            }
            lb.index = next;
            lb.path().to_path_buf()
        };
        let turns = self.rotation_for(&next_path);
        if let Some(lb) = &mut self.lightbox {
            lb.turns = turns;
        }
        Task::batch([self.load_picture(), self.request_thumbs()])
    }

    /// Take pictures that went to the Trash out of everything.
    fn forget(&mut self, gone: &[PathBuf]) -> Task<Message> {
        if let Some(library) = &self.library {
            library.forget(gone);
        }
        for path in gone {
            self.thumbs.remove(path);
            self.selected.remove(path);
        }
        self.reload();
        let mut task = Task::none();
        if let Some(lb) = &mut self.lightbox {
            let before = lb.list.len();
            let current = lb.path().to_path_buf();
            lb.list.retain(|p| !gone.contains(p));
            if lb.list.is_empty() {
                self.lightbox = None;
            } else if lb.list.len() != before {
                let at = lb.list.iter().position(|p| p == &current);
                match at {
                    Some(i) => lb.index = i,
                    None => {
                        lb.index = lb.index.min(lb.list.len() - 1);
                        let next_path = lb.path().to_path_buf();
                        let turns = self.by_path.get(&next_path).and_then(|&i| self.photos.get(i)).map_or(0, |p| p.rotation % 4);
                        lb.turns = turns;
                        task = self.load_picture();
                    }
                }
            }
        }
        Task::batch([task, self.request_thumbs()])
    }

    fn trash(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        if paths.is_empty() {
            return Task::none();
        }
        let sent = paths.clone();
        Task::perform(blocking(move || fileops::trash(&sent)), move |result| Message::Trashed(paths.clone(), result))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.frame_parity = !self.frame_parity;
        match message {
            Message::Tick => {
                if self.status_until.is_some_and(|t| Instant::now() >= t) {
                    self.status.clear();
                    self.status_until = None;
                }
                let due = self.lightbox.as_ref().and_then(|lb| lb.slideshow).is_some_and(|t| Instant::now() >= t);
                if due {
                    if let Some(lb) = &mut self.lightbox {
                        lb.slideshow = Some(Instant::now() + SLIDE_EVERY);
                    }
                    return self.step(1);
                }
                measure_grid()
            }
            Message::GridMeasured(bounds) => {
                let width = bounds.map(|b| b.width).filter(|w| *w > 0.0);
                if width.is_some() && width.zip(self.measured_grid).is_none_or(|(new, old)| (new - old).abs() > 0.5) {
                    self.measured_grid = width;
                    return self.request_thumbs();
                }
                Task::none()
            }
            Message::ReloadLook => {
                self.look = Look::load();
                Task::none()
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start_p, start_size)) = self.resizing {
                    let new_w = (start_size.width + (p.x - start_p.x)).max(720.0);
                    let new_h = (start_size.height + (p.y - start_p.y)).max(480.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(new_w, new_h)));
                }
                Task::none()
            }
            Message::PointerReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                Task::batch([self.request_thumbs(), measure_grid()])
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => {
                self.resizing = Some((self.cursor_pos, self.window_size));
                Task::none()
            }
            Message::WindowClose => window::get_latest().and_then(window::close),
            Message::Modifiers(m) => {
                self.modifiers = m;
                Task::none()
            }
            Message::Key(key, modifiers) => self.key(key, modifiers),

            Message::FilesScanned(fresh) => {
                self.reload();
                let task = self.read_some_details(fresh);
                Task::batch([task, self.request_thumbs()])
            }
            Message::DetailsRead(left) => {
                self.reload();
                let task = self.read_some_details(left);
                Task::batch([task, self.request_thumbs()])
            }
            Message::Rescan => {
                self.scanning = Some("Looking for pictures…".into());
                self.scan()
            }
            Message::ThumbsMade(made) => {
                for (path, thumb) in made {
                    let thumb = thumb.map_or(Thumb::Failed, Thumb::Ready);
                    self.thumbs.insert(path, thumb);
                }
                Task::none()
            }

            Message::Go(page) => {
                if let (Page::Album(id), Some(library)) = (&page, &self.library) {
                    self.album_members = library.album_paths(*id).into_iter().collect();
                }
                if page != self.page {
                    self.selected.clear();
                    self.anchor = None;
                    self.album_picker = false;
                }
                self.page = page;
                self.lightbox = None;
                self.scroll_y = 0.0;
                self.refilter();
                Task::batch([scrollable::scroll_to(grid_id(), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 }), self.request_thumbs()])
            }
            Message::Search(query) => {
                self.search = query;
                self.scroll_y = 0.0;
                self.refilter();
                Task::batch([scrollable::scroll_to(grid_id(), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 }), self.request_thumbs()])
            }
            Message::TileSize(size) => {
                self.tile = size;
                self.request_thumbs()
            }
            Message::Scrolled(viewport) => {
                self.scroll_y = viewport.absolute_offset().y;
                self.viewport_h = Some(viewport.bounds().height);
                self.request_thumbs()
            }
            Message::TileClicked(i) => {
                let Some(path) = self.shown.get(i).map(|&p| self.photos[p].path.clone()) else { return Task::none() };
                let double = self.last_click.is_some_and(|(at, when)| at == i && when.elapsed() < Duration::from_millis(450));
                self.last_click = Some((i, Instant::now()));
                if double && !self.modifiers.control() && !self.modifiers.shift() {
                    return self.update(Message::Open(i));
                }
                if self.modifiers.shift() {
                    let from = self.anchor.unwrap_or(i);
                    let (a, b) = (from.min(i), from.max(i));
                    if !self.modifiers.control() {
                        self.selected.clear();
                    }
                    for &p in &self.shown[a..=b] {
                        self.selected.insert(self.photos[p].path.clone());
                    }
                } else if self.modifiers.control() {
                    if !self.selected.remove(&path) {
                        self.selected.insert(path);
                    }
                    self.anchor = Some(i);
                } else {
                    self.selected.clear();
                    self.selected.insert(path);
                    self.anchor = Some(i);
                }
                self.request_thumbs()
            }
            Message::SelectAll => {
                self.selected = self.shown.iter().map(|&i| self.photos[i].path.clone()).collect();
                Task::none()
            }
            Message::ClearSelection => {
                self.selected.clear();
                self.album_picker = false;
                self.request_thumbs()
            }
            Message::ToggleDetails => {
                self.details_open = !self.details_open;
                self.request_thumbs()
            }
            Message::FavoriteSelected => {
                let paths = self.selected_paths();
                // A mix becomes all favourites; all favourites become none.
                let all = paths.iter().all(|p| self.by_path.get(p).is_some_and(|&i| self.photos[i].favorite));
                if let Some(library) = &self.library {
                    library.set_favorite(&paths, !all);
                }
                self.reload();
                Task::none()
            }
            Message::TrashSelected => {
                let paths = self.selected_paths();
                self.trash(paths)
            }
            Message::Trashed(paths, result) => match result {
                Ok(()) => {
                    let count = paths.len();
                    self.say(if count == 1 { "Moved to the Trash".to_string() } else { format!("{count} pictures moved to the Trash") });
                    self.forget(&paths)
                }
                Err(e) => {
                    self.say(format!("Could not move to the Trash: {e}"));
                    Task::none()
                }
            },
            Message::ToggleAlbumPicker => {
                self.album_picker = !self.album_picker;
                Task::none()
            }
            Message::NewAlbumName(name) => {
                self.new_album = name;
                Task::none()
            }
            Message::AddToAlbum(album) => {
                let paths = self.selected_paths();
                let Some(library) = &self.library else { return Task::none() };
                let album = album.or_else(|| library.album_named(&self.new_album));
                if let Some(album) = album {
                    library.add_to_album(album, &paths);
                    let name = self.albums.iter().find(|a| a.id == album).map_or(self.new_album.trim().to_string(), |a| a.name.clone());
                    self.say(format!("Added to “{name}”"));
                    self.new_album.clear();
                    self.album_picker = false;
                }
                self.reload();
                self.request_thumbs()
            }
            Message::RemoveFromAlbum => {
                if let (Page::Album(id), Some(library)) = (&self.page, &self.library) {
                    library.remove_from_album(*id, &self.selected_paths());
                }
                self.selected.clear();
                self.reload();
                self.request_thumbs()
            }
            Message::DeleteAlbum(id) => {
                if let Some(library) = &self.library {
                    library.delete_album(id);
                }
                self.reload();
                self.update(Message::Go(Page::Albums))
            }
            Message::AddFolder => Task::perform(portal::pick_folder("Add a folder of pictures".into()), Message::FolderPicked),
            Message::FolderPicked(Some(folder)) => {
                if let Some(library) = &self.library {
                    library.add_folder(&folder);
                }
                self.reload();
                self.update(Message::Rescan)
            }
            Message::FolderPicked(None) => Task::none(),
            Message::RemoveFolder(folder) => {
                if let Some(library) = &self.library {
                    library.remove_folder(&folder);
                }
                self.reload();
                Task::none()
            }

            Message::Open(i) => {
                let list: Vec<PathBuf> = self.shown.iter().map(|&p| self.photos[p].path.clone()).collect();
                self.open_lightbox(list, i, false)
            }
            Message::CloseLightbox => {
                let at = self.lightbox.take().map(|lb| lb.path().to_path_buf());
                // Leave the grid with the last picture seen selected.
                if let Some(path) = at.filter(|p| self.by_path.contains_key(p)) {
                    self.selected.clear();
                    self.anchor = self.shown.iter().position(|&i| self.photos[i].path == path);
                    self.selected.insert(path);
                }
                self.request_thumbs()
            }
            Message::Step(by) => self.step(by),
            Message::ShowAt(index) => {
                let next_path = {
                    let Some(lb) = &mut self.lightbox else { return Task::none() };
                    if index == lb.index || index >= lb.list.len() {
                        return Task::none();
                    }
                    lb.index = index;
                    lb.path().to_path_buf()
                };
                let turns = self.rotation_for(&next_path);
                if let Some(lb) = &mut self.lightbox {
                    lb.turns = turns;
                }
                Task::batch([self.load_picture(), self.request_thumbs()])
            }
            Message::Shown(request, result) => {
                if request != self.request {
                    return Task::none();
                }
                if let Some(lb) = &mut self.lightbox {
                    match result {
                        Ok((size, handle, meta, full_res)) => {
                            lb.picture = Some((size, handle));
                            lb.meta = Some(meta);
                            lb.full_res = full_res;
                        }
                        Err(e) => lb.error = Some(e),
                    }
                }
                Task::none()
            }
            Message::FullResLoaded(request, result) => {
                if request != self.request {
                    return Task::none();
                }
                if let Some(lb) = &mut self.lightbox {
                    if let Ok((size, handle)) = result {
                        lb.picture = Some((size, handle));
                        lb.full_res = true;
                    }
                }
                Task::none()
            }
            Message::Zoom(factor, at, stage) => {
                let mut need_full = false;
                if let Some(lb) = &mut self.lightbox {
                    lb.stage = stage;
                    if let Some((size, _)) = &lb.picture {
                        lb.view = pictures::zoom_at(lb.view, factor, at, *size, stage);
                        need_full = lb.view.zoom > 1.25 && !lb.full_res && !lb.full_requested;
                    }
                }
                if need_full {
                    self.load_full_res()
                } else {
                    Task::none()
                }
            }
            Message::Pan(by, stage) => {
                if let Some(lb) = &mut self.lightbox {
                    lb.stage = stage;
                    if let Some((size, _)) = &lb.picture {
                        lb.view = pictures::pan_by(lb.view, by, *size, stage);
                    }
                }
                Task::none()
            }
            Message::Fit => {
                if let Some(lb) = &mut self.lightbox {
                    lb.view = View::default();
                }
                Task::none()
            }
            Message::Rotate => {
                let Some(lb) = &mut self.lightbox else { return Task::none() };
                lb.turns = (lb.turns + 1) % 4;
                let turns = lb.turns;
                let path = lb.path().to_path_buf();
                if let Some(&i) = self.by_path.get(&path) {
                    self.photos[i].rotation = turns;
                    if let Some(library) = &self.library {
                        library.set_rotation(&path, turns);
                    }
                    self.thumbs.remove(&path);
                }
                Task::batch([self.load_picture(), self.request_thumbs()])
            }
            Message::ToggleSlideshow => {
                if let Some(lb) = &mut self.lightbox {
                    lb.slideshow = match lb.slideshow {
                        Some(_) => None,
                        None => Some(Instant::now() + SLIDE_EVERY),
                    };
                }
                Task::none()
            }
            Message::ToggleInfo => {
                if let Some(lb) = &mut self.lightbox {
                    lb.info = !lb.info;
                }
                Task::none()
            }
            Message::FavoriteCurrent => {
                let Some(path) = self.lightbox.as_ref().map(|lb| lb.path().to_path_buf()) else { return Task::none() };
                if let (Some(&i), Some(library)) = (self.by_path.get(&path), &self.library) {
                    library.set_favorite(&[path], !self.photos[i].favorite);
                    self.reload();
                }
                Task::none()
            }
            Message::TrashCurrent => {
                let Some(path) = self.lightbox.as_ref().map(|lb| lb.path().to_path_buf()) else { return Task::none() };
                self.trash(vec![path])
            }
            Message::EditCurrent => {
                if let Some(lb) = &self.lightbox {
                    match std::process::Command::new("valkyrie-snip").arg(lb.path()).spawn() {
                        Ok(mut child) => {
                            std::thread::spawn(move || child.wait());
                        }
                        Err(e) => self.say(format!("Could not start Ullr: {e}")),
                    }
                }
                Task::none()
            }
            Message::ToggleWallpaperMenu => {
                if let Some(lb) = &mut self.lightbox {
                    lb.wallpaper_menu = !lb.wallpaper_menu;
                }
                Task::none()
            }
            Message::SetWallpaper(this_desktop) => {
                let Some(lb) = &mut self.lightbox else { return Task::none() };
                lb.wallpaper_menu = false;
                let picture = wallpaper::Source::Picture(lb.path().to_path_buf());
                let desktop = valkyrie_core::odin::workspaces().0;
                config::update(|s| {
                    if this_desktop {
                        wallpaper::set(s, Some(desktop), &picture);
                    } else {
                        wallpaper::set(s, None, &picture);
                        for number in 1..=wallpaper::DESKTOPS as u32 {
                            wallpaper::use_all(s, number);
                        }
                    }
                });
                self.say(if this_desktop { "Wallpaper set for this desktop" } else { "Wallpaper set for every desktop" });
                Task::none()
            }
        }
    }

    fn key(&mut self, key: keyboard::Key, modifiers: keyboard::Modifiers) -> Task<Message> {
        use keyboard::key::Named;
        if self.lightbox.is_some() {
            return match key.as_ref() {
                keyboard::Key::Named(Named::ArrowLeft) => self.update(Message::Step(-1)),
                keyboard::Key::Named(Named::ArrowRight) => self.update(Message::Step(1)),
                keyboard::Key::Named(Named::Escape) => self.update(Message::CloseLightbox),
                keyboard::Key::Named(Named::Space) => self.update(Message::ToggleSlideshow),
                keyboard::Key::Named(Named::Delete) => self.update(Message::TrashCurrent),
                keyboard::Key::Character("0") => self.update(Message::Fit),
                keyboard::Key::Character("r") | keyboard::Key::Character("R") => self.update(Message::Rotate),
                keyboard::Key::Character("i") => self.update(Message::ToggleInfo),
                keyboard::Key::Character("f") => self.update(Message::FavoriteCurrent),
                keyboard::Key::Character("+") | keyboard::Key::Character("=") => {
                    let stage = self.lightbox.as_ref().map_or(Size::ZERO, |lb| lb.stage);
                    self.update(Message::Zoom(1.25, Vector::new(0.0, 0.0), stage))
                }
                keyboard::Key::Character("-") => {
                    let stage = self.lightbox.as_ref().map_or(Size::ZERO, |lb| lb.stage);
                    self.update(Message::Zoom(0.8, Vector::new(0.0, 0.0), stage))
                }
                _ => Task::none(),
            };
        }
        match key.as_ref() {
            keyboard::Key::Character("a") if modifiers.control() => self.update(Message::SelectAll),
            keyboard::Key::Named(Named::Escape) => self.update(Message::ClearSelection),
            keyboard::Key::Named(Named::Delete) if !self.selected.is_empty() => self.update(Message::TrashSelected),
            keyboard::Key::Named(Named::Enter) => match self.anchor {
                Some(i) if !self.selected.is_empty() => self.update(Message::Open(i)),
                _ => Task::none(),
            },
            _ => Task::none(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let tick = iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick);
        let look = iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let events = event::listen_with(|ev, status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::PointerReleased),
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
            // Keys typed into the search box stay there.
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if status == event::Status::Ignored =>
            {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        });
        let close = window::close_requests().map(|_| Message::WindowClose);
        Subscription::batch([tick, look, events, close])
    }

    // ---- Views

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let subtitle = match &self.lightbox {
            Some(lb) => library::name_of(lb.path()),
            None => self.page_title(),
        };
        let header = title_bar(
            look,
            Icon::Photo,
            "Baldr",
            Some(&subtitle),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let body: Element<'_, Message> = match &self.lightbox {
            Some(lb) => self.lightbox_view(lb),
            None => {
                let mut body = row![self.rail(), self.page_view()].spacing(10).height(Length::Fill);
                if self.drawer_shown() {
                    if let Some(photo) = self.selected.iter().next().and_then(|p| self.by_path.get(p)).map(|&i| &self.photos[i]) {
                        body = body.push(self.details(&photo.path, &photo.meta, Some(photo)));
                    }
                }
                body.into()
            }
        };

        let main = column![
            header,
            container(body).padding(Padding { top: 0.0, right: 12.0, bottom: 8.0, left: 12.0 }).height(Length::Fill),
            self.status_bar(),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        let grip = container(
            mouse_area(container(icon(Icon::ResizeGrip, 14.0, with_alpha(look.dim, 0.55))).padding(4))
                .on_press(Message::WindowStartResize)
                .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        let frame_look = look.clone();
        container(stack![main, grip])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| frame_look.window_frame(16.0))
            .into()
    }

    fn page_title(&self) -> String {
        match &self.page {
            Page::Photos => "All photos".into(),
            Page::Favorites => "Favourites".into(),
            Page::Folders => "Folders".into(),
            Page::Folder(folder) => library::name_of(folder),
            Page::Albums => "Albums".into(),
            Page::Album(id) => self.albums.iter().find(|a| a.id == *id).map_or("Album".into(), |a| a.name.clone()),
            Page::Setup => "Setup".into(),
        }
    }

    fn rail(&self) -> Element<'_, Message> {
        let look = &self.look;
        let item = |kind: Icon, tip: &'static str, page: Page, active: bool| -> Element<'_, Message> {
            let l = look.clone();
            hint(
                look,
                button(container(icon(kind, 20.0, if active { look.accent } else { look.text })).center(Length::Fixed(40.0)))
                    .padding(0)
                    .style(move |_, s| l.ghost_button(active, s))
                    .on_press(Message::Go(page)),
                tip,
                tooltip::Position::Right,
            )
        };
        let p = &self.page;
        let rail = column![
            item(Icon::Photo, "All photos", Page::Photos, *p == Page::Photos),
            item(Icon::Heart, "Favourites", Page::Favorites, *p == Page::Favorites),
            item(Icon::Folder, "Folders", Page::Folders, matches!(p, Page::Folders | Page::Folder(_))),
            item(Icon::Albums, "Albums", Page::Albums, matches!(p, Page::Albums | Page::Album(_))),
            Space::with_height(Length::Fill),
            item(Icon::Settings, "Setup", Page::Setup, *p == Page::Setup),
        ]
        .spacing(6)
        .align_x(Alignment::Center);
        let l = look.clone();
        container(rail).padding(Padding::from([10, 0])).width(RAIL_W).height(Length::Fill).align_x(Alignment::Center).style(move |_| l.glass_rail()).into()
    }

    fn page_view(&self) -> Element<'_, Message> {
        match &self.page {
            Page::Folders => self.folders_view(),
            Page::Albums => self.albums_view(),
            Page::Setup => self.setup_view(),
            _ => column![self.toolbar(), self.grid()].spacing(8).width(Length::Fill).height(Length::Fill).into(),
        }
    }

    fn toolbar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut bar = Row::new().spacing(8).align_y(Alignment::Center);
        if let Page::Folder(_) | Page::Album(_) = self.page {
            let back = if matches!(self.page, Page::Folder(_)) { Page::Folders } else { Page::Albums };
            bar = bar.push(icon_button(look, Icon::Back, false, Some(Message::Go(back)), "Back"));
        }
        bar = bar.push(text(self.page_title()).size(look.sz(18.0)));
        bar = bar.push(Space::with_width(Length::Fill));

        if self.selected.is_empty() {
            let l = look.clone();
            bar = bar.push(
                text_input("Search names, folders, cameras, months…", &self.search)
                    .on_input(Message::Search)
                    .padding(Padding::from([7, 12]))
                    .size(look.sz(13.0))
                    .width(Length::Fixed(300.0))
                    .style(move |_, s| l.input_style(s)),
            );
            let l = look.clone();
            bar = bar.push(hint(
                look,
                row![
                    icon(Icon::Grid, 15.0, look.dim),
                    slider(96.0..=260.0, self.tile, Message::TileSize).width(Length::Fixed(110.0)).style(move |_, s| l.slider_style(s)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                "Thumbnail size",
                tooltip::Position::Bottom,
            ));
        } else {
            let count = self.selected.len();
            bar = bar.push(text(format!("{count} selected")).size(look.sz(13.0)).color(look.dim));
            bar = bar.push(icon_button(look, Icon::Heart, false, Some(Message::FavoriteSelected), "Favourite (F)"));
            bar = bar.push(icon_button(look, Icon::AlbumAdd, self.album_picker, Some(Message::ToggleAlbumPicker), "Add to album"));
            if matches!(self.page, Page::Album(_)) {
                bar = bar.push(text_button(look, "Remove from album", Some(Message::RemoveFromAlbum)));
            }
            bar = bar.push(icon_button(look, Icon::Trash, false, Some(Message::TrashSelected), "Move to the Trash (Delete)"));
            bar = bar.push(icon_button(look, Icon::Info, self.details_open, Some(Message::ToggleDetails), "Details"));
            bar = bar.push(icon_button(look, Icon::Close, false, Some(Message::ClearSelection), "Clear the selection (Esc)"));
        }
        if let Page::Album(id) = self.page {
            if self.selected.is_empty() {
                bar = bar.push(text_button(look, "Delete album", Some(Message::DeleteAlbum(id))));
            }
        }

        let mut toolbar = column![bar].spacing(8);
        if self.album_picker && !self.selected.is_empty() {
            toolbar = toolbar.push(self.album_picker_view());
        }
        toolbar.into()
    }

    fn album_picker_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut albums = Row::new().spacing(6).align_y(Alignment::Center);
        for album in &self.albums {
            albums = albums.push(text_button(look, &album.name, Some(Message::AddToAlbum(Some(album.id)))));
        }
        let l = look.clone();
        let new_name = text_input("New album…", &self.new_album)
            .on_input(Message::NewAlbumName)
            .on_submit(Message::AddToAlbum(None))
            .padding(Padding::from([6, 10]))
            .size(look.sz(13.0))
            .width(Length::Fixed(200.0))
            .style(move |_, s| l.input_style(s));
        let create = text_button(look, "Make and add", (!self.new_album.trim().is_empty()).then_some(Message::AddToAlbum(None)));
        let l = look.clone();
        container(
            row![text("Add to").size(look.sz(13.0)).color(look.dim), scrollable(albums).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4))).width(Length::Fill), new_name, create]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .padding(10)
        .style(move |_| l.glass_card(12.0, 0.6))
        .into()
    }

    fn grid(&self) -> Element<'_, Message> {
        container(self.grid_for_width()).id(grid_box_id()).width(Length::Fill).height(Length::Fill).into()
    }

    fn grid_for_width(&self) -> Element<'_, Message> {
        let look = &self.look;
        if self.shown.is_empty() {
            let words = if !self.search.trim().is_empty() {
                "No pictures match the search."
            } else if self.scanning.is_some() {
                "Looking for pictures…"
            } else {
                match self.page {
                    Page::Favorites => "No favourites yet. Select pictures and press ♥ to keep them here.",
                    Page::Album(_) => "This album is empty. Select pictures and add them with the album button.",
                    _ => "No pictures yet. Put some in Pictures, or add a folder in Setup.",
                }
            };
            return container(text(words).size(look.sz(14.0)).color(look.dim)).center(Length::Fill).into();
        }

        let (lines, above, below) = self.visible_lines();
        let mut content = Column::new().push(Space::with_height(above)).width(Length::Fill);
        for line in lines {
            content = content.push(match line {
                Line::Heading(label, count) => Element::from(
                    container(
                        row![
                            text(label).size(look.sz(15.0)),
                            text(if count == 1 { "1 picture".into() } else { format!("{count} pictures") }).size(look.sz(12.0)).color(look.dim),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .height(HEADER_H)
                    .align_y(alignment::Vertical::Center),
                ),
                Line::Tiles(start, end, height, _) => {
                    let mut tiles = Row::new().spacing(GAP).height(height);
                    for i in start..end {
                        // Always the picture's own shape at this height, never stretched. A full
                        // row's height was chosen so these widths add up to the grid's width.
                        let width = Length::Fixed(self.aspect(i) * height);
                        tiles = tiles.push(self.tile_view(i, width, height));
                    }
                    container(tiles).padding(Padding { top: 0.0, right: 0.0, bottom: GAP, left: 0.0 }).into()
                }
            });
        }
        content = content.push(Space::with_height(below));
        let l = look.clone();
        scrollable(content)
            .id(grid_id())
            .on_scroll(Message::Scrolled)
            .spacing(4)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_, s| l.scrollable_style(s))
            .into()
    }

    fn tile_view(&self, i: usize, width: Length, height: f32) -> Element<'_, Message> {
        let look = &self.look;
        let photo = &self.photos[self.shown[i]];
        let selected = self.selected.contains(&photo.path);
        let picture: Element<'_, Message> = match self.thumbs.get(&photo.path) {
            // Shown whole and stretched to the tile, which already has its shape: a cropped
            // picture (ContentFit::Cover) would draw outside the scrolling grid in iced 0.13.
            Some(Thumb::Ready(handle)) => image(handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Fill).into(),
            Some(Thumb::Failed) => container(icon(Icon::Photo, 26.0, with_alpha(look.danger, 0.7))).center(Length::Fill).into(),
            _ => container(icon(Icon::Photo, 26.0, with_alpha(look.dim, 0.35))).center(Length::Fill).into(),
        };
        let mut layers = stack![picture];
        if photo.favorite {
            layers = layers.push(
                container(container(icon(Icon::HeartFilled, 14.0, look.danger)).padding(5).style(badge(look)))
                    .padding(6)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(Alignment::End),
            );
        }
        if selected {
            let l = look.clone();
            layers = layers.push(
                container(container(icon(Icon::Check, 13.0, look.accent_ink)).padding(4).style(move |_| container::Style {
                    background: Some(Background::Color(l.accent)),
                    border: Border { radius: 20.0.into(), ..Border::default() },
                    ..container::Style::default()
                }))
                .padding(6)
                .width(Length::Fill)
                .align_x(Alignment::End),
            );
        }
        let l = look.clone();
        // Inset a little when selected, so the accent frame shows around the picture.
        let tile = container(layers).padding(if selected { 4 } else { 0 }).width(width).height(height).style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(l.raised, 0.5))),
            border: Border {
                color: if selected { l.accent } else { l.glass_rim(0.08) },
                width: if selected { 3.0 } else { 1.0 },
                radius: 8.0.into(),
            },
            ..container::Style::default()
        });
        mouse_area(tile).on_press(Message::TileClicked(i)).interaction(mouse::Interaction::Pointer).into()
    }

    /// A card with a cover picture, for folders and albums.
    fn cover_card<'a>(&'a self, cover: Option<&PathBuf>, title: String, detail: String, on_press: Message) -> Element<'a, Message> {
        let look = &self.look;
        let picture: Element<'a, Message> = match cover.and_then(|c| self.thumbs.get(c)) {
            // Whole, not cropped: see `tile_view`.
            Some(Thumb::Ready(handle)) => image(handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Contain).into(),
            _ => container(icon(Icon::Photo, 30.0, with_alpha(look.dim, 0.35))).center(Length::Fill).into(),
        };
        let l = look.clone();
        let l2 = look.clone();
        button(
            column![
                container(picture).width(Length::Fill).height(150).style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(l.raised, 0.5))),
                    border: Border { radius: 8.0.into(), ..Border::default() },
                    ..container::Style::default()
                }),
                text(title).size(look.sz(13.5)),
                text(detail).size(look.sz(11.5)).color(look.dim),
            ]
            .spacing(6),
        )
        .padding(8)
        .width(Length::Fixed(210.0))
        .style(move |_, s| l2.glass_button(false, s))
        .on_press(on_press)
        .into()
    }

    fn cards<'a>(&self, cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
        let per_row = (((self.window_size.width - 24.0 - RAIL_W - 24.0) / 220.0).floor() as usize).max(1);
        let mut grid = Column::new().spacing(10);
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            let mut line = Row::new().spacing(10);
            for card in cards.by_ref().take(per_row) {
                line = line.push(card);
            }
            grid = grid.push(line);
        }
        let l = self.look.clone();
        scrollable(grid).spacing(4).width(Length::Fill).height(Length::Fill).style(move |_, s| l.scrollable_style(s)).into()
    }

    fn folders_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let cards: Vec<Element<'_, Message>> = self
            .folder_list
            .iter()
            .map(|(folder, count, cover)| {
                self.cover_card(
                    Some(cover),
                    library::name_of(folder),
                    format!("{count} · {}", short_folder(folder)),
                    Message::Go(Page::Folder(folder.clone())),
                )
            })
            .collect();
        let body = if cards.is_empty() {
            container(text("No folders with pictures yet.").size(look.sz(14.0)).color(look.dim)).center(Length::Fill).into()
        } else {
            self.cards(cards)
        };
        column![heading(look, "Folders"), body].spacing(12).width(Length::Fill).into()
    }

    fn albums_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let cards: Vec<Element<'_, Message>> = self
            .albums
            .iter()
            .map(|album| {
                let count = if album.count == 1 { "1 picture".to_string() } else { format!("{} pictures", album.count) };
                self.cover_card(album.cover.as_ref(), album.name.clone(), count, Message::Go(Page::Album(album.id)))
            })
            .collect();
        let body = if cards.is_empty() {
            container(
                text("No albums yet. Select pictures in All photos, then use the album button to make one.")
                    .size(look.sz(14.0))
                    .color(look.dim),
            )
            .center(Length::Fill)
            .into()
        } else {
            self.cards(cards)
        };
        column![heading(look, "Albums"), body].spacing(12).width(Length::Fill).into()
    }

    fn setup_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut list = Column::new().spacing(6);
        for folder in &self.folders {
            let l = look.clone();
            list = list.push(
                container(
                    row![
                        icon(Icon::Folder, 16.0, look.accent),
                        text(folder.display().to_string()).size(look.sz(13.0)).width(Length::Fill),
                        icon_button(look, Icon::Close, false, Some(Message::RemoveFolder(folder.clone())), "Stop showing this folder"),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6, 12]))
                .style(move |_| l.glass_card(10.0, 0.5)),
            );
        }
        if self.folders.is_empty() {
            list = list.push(text("No folders. Add one to see its pictures.").size(look.sz(13.0)).color(look.dim));
        }
        let buttons = row![
            primary_button(look, Icon::Plus, "Add folder…", Message::AddFolder),
            text_button(look, "Look for new pictures", self.scanning.is_none().then_some(Message::Rescan)),
        ]
        .spacing(10);
        let note = text(
            "Baldr shows the pictures in these folders and the ones inside them. Removing a folder only stops \
             showing it; nothing is deleted. Thumbnails are kept in ~/.cache/thumbnails, where other file managers find them too. \
             Formats: JPEG, PNG, WebP, GIF (first frame), BMP and TIFF.",
        )
        .size(look.sz(12.0))
        .color(look.dim);
        column![heading(look, "Folders shown"), list, buttons, note].spacing(14).width(Length::Fill).into()
    }

    /// The details of one picture.
    fn details<'a>(&'a self, path: &Path, meta: &Meta, photo: Option<&Photo>) -> Element<'a, Message> {
        let look = &self.look;
        let mut facts: Vec<(&str, String)> = Vec::new();
        let mut add = |label: &'static str, value: String| facts.push((label, value));
        add("Name", library::name_of(path));
        let taken = meta.taken.or(photo.map(|p| p.taken));
        add(if meta.taken.is_some() { "Taken" } else { "Changed" }, taken.map(library::date_text).unwrap_or_default());
        if meta.width > 0 {
            let megapixels = f64::from(meta.width) * f64::from(meta.height) / 1e6;
            add("Size", format!("{} × {} ({megapixels:.1} MP)", meta.width, meta.height));
        }
        let bytes = photo.map(|p| p.size).or_else(|| std::fs::metadata(path).ok().map(|m| m.len()));
        add("File", bytes.map(library::size_text).unwrap_or_default());
        add("Camera", meta.camera.clone());
        add("Lens", meta.lens.clone());
        let exposure: Vec<&str> = [&meta.exposure, &meta.aperture, &meta.iso, &meta.focal]
            .into_iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();
        add("Exposure", exposure.join(" · "));
        add("Folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default());
        let mut rows = Column::new().spacing(10);
        for (label, value) in facts.into_iter().filter(|f| !f.1.trim().is_empty()) {
            rows = rows.push(column![text(label).size(look.sz(11.0)).color(look.dim), text(value).size(look.sz(13.0))].spacing(2));
        }
        let l = look.clone();
        let ls = look.clone();
        container(
            column![
                text("Details").size(look.sz(15.0)),
                scrollable(rows).height(Length::Fill).style(move |_, s| ls.scrollable_style(s)),
            ]
            .spacing(12),
        )
        .padding(14)
        .width(DRAWER_W)
        .height(Length::Fill)
        .style(move |_| l.glass_card(14.0, 0.55))
        .into()
    }

    fn lightbox_view<'a>(&'a self, lb: &'a Lightbox) -> Element<'a, Message> {
        let look = &self.look;
        let indexed = self.by_path.get(lb.path()).map(|&i| &self.photos[i]);

        // The bar above the picture.
        let mut bar = Row::new().spacing(6).align_y(Alignment::Center);
        bar = bar.push(icon_button(look, Icon::Back, false, Some(Message::CloseLightbox), if lb.outside { "All photos (Esc)" } else { "Back (Esc)" }));
        bar = bar.push(text(format!("{} of {}", lb.index + 1, lb.list.len())).size(look.sz(12.5)).color(look.dim));
        bar = bar.push(Space::with_width(Length::Fill));
        if let Some(photo) = indexed {
            let heart = if photo.favorite { Icon::HeartFilled } else { Icon::Heart };
            bar = bar.push(icon_button(look, heart, photo.favorite, Some(Message::FavoriteCurrent), "Favourite (F)"));
        }
        bar = bar.push(icon_button(look, Icon::Rotate, lb.turns != 0, Some(Message::Rotate), "Turn (R); the file is not changed"));
        let slideshow = if lb.slideshow.is_some() { Icon::Pause } else { Icon::Play };
        bar = bar.push(icon_button(look, slideshow, lb.slideshow.is_some(), Some(Message::ToggleSlideshow), "Slideshow (Space)"));
        bar = bar.push(icon_button(look, Icon::Info, lb.info, Some(Message::ToggleInfo), "Details (I)"));
        if self.can_edit {
            bar = bar.push(icon_button(look, Icon::Pencil, false, Some(Message::EditCurrent), "Edit in Ullr"));
        }
        if self.in_session {
            bar = bar.push(icon_button(look, Icon::Wallpaper, lb.wallpaper_menu, Some(Message::ToggleWallpaperMenu), "Set as wallpaper"));
        }
        bar = bar.push(icon_button(look, Icon::Trash, false, Some(Message::TrashCurrent), "Move to the Trash (Delete)"));

        // The picture.
        let stage: Element<'a, Message> = match (&lb.picture, &lb.error) {
            (Some((size, handle)), _) => canvas(Stage { handle, size: *size, view: lb.view, ctrl: self.modifiers.control() })
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            (None, Some(error)) => container(
                column![icon(Icon::Photo, 40.0, look.danger), text("This picture could not be opened.").size(look.sz(14.0)), text(error.clone()).size(look.sz(11.5)).color(look.dim)]
                    .spacing(8)
                    .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into(),
            (None, None) => container(text("Opening…").size(look.sz(13.0)).color(look.dim)).center(Length::Fill).into(),
        };
        let arrow = |kind: Icon, message: Message, side: Alignment| -> Element<'a, Message> {
            let l = look.clone();
            container(
                button(icon(kind, 22.0, look.text)).padding(10).style(move |_, s| {
                    let mut style = l.glass_button(false, s);
                    style.border.radius = 30.0.into();
                    style
                })
                .on_press(message),
            )
            .padding(10)
            .height(Length::Fill)
            .align_x(side)
            .align_y(Alignment::Center)
            .into()
        };
        let mut layers = stack![Space::new(Length::Fill, Length::Fill), stage];
        if lb.list.len() > 1 {
            layers = layers.push(row![arrow(Icon::Back, Message::Step(-1), Alignment::Start), Space::with_width(Length::Fill), arrow(Icon::Forward, Message::Step(1), Alignment::End)]);
        }
        if lb.wallpaper_menu {
            let l = look.clone();
            layers = layers.push(
                container(
                    container(
                        column![
                            text_button(look, "This desktop", Some(Message::SetWallpaper(true))),
                            text_button(look, "Every desktop", Some(Message::SetWallpaper(false))),
                        ]
                        .spacing(6),
                    )
                    .padding(10)
                    .style(move |_| l.glass_osd(12.0)),
                )
                .width(Length::Fill)
                .align_x(Alignment::End)
                .padding(Padding { top: 6.0, right: 40.0, bottom: 0.0, left: 0.0 }),
            );
        }
        let l = look.clone();
        let mut middle = row![container(layers).width(Length::Fill).height(Length::Fill).clip(true).style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(Color::BLACK, if l.light { 0.08 } else { 0.25 }))),
            border: Border { radius: 12.0.into(), ..Border::default() },
            ..container::Style::default()
        })]
        .spacing(10)
        .height(Length::Fill);
        if lb.info {
            let meta = lb.meta.clone().unwrap_or_default();
            middle = middle.push(self.details_owned(lb.path().to_path_buf(), meta, indexed));
        }

        column![bar, middle, self.filmstrip(lb)].spacing(8).height(Length::Fill).into()
    }

    /// `details`, for a picture whose details belong to the lightbox.
    fn details_owned<'a>(&'a self, path: PathBuf, meta: Meta, photo: Option<&'a Photo>) -> Element<'a, Message> {
        self.details(&path, &meta, photo)
    }

    fn filmstrip<'a>(&'a self, lb: &'a Lightbox) -> Element<'a, Message> {
        let look = &self.look;
        if lb.list.len() < 2 {
            return Space::with_height(0).into();
        }
        let (from, to) = filmstrip_range(lb.index, lb.list.len());
        let mut strip = Row::new().spacing(6).align_y(Alignment::Center);
        for (i, path) in lb.list.iter().enumerate().take(to).skip(from) {
            let current = i == lb.index;
            let picture: Element<'a, Message> = match self.thumbs.get(path) {
                Some(Thumb::Ready(handle)) => image(handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Cover).into(),
                _ => container(icon(Icon::Photo, 16.0, with_alpha(look.dim, 0.4))).center(Length::Fill).into(),
            };
            let l = look.clone();
            strip = strip.push(
                mouse_area(container(picture).padding(3).width(64).height(48).style(move |_| container::Style {
                    background: Some(Background::Color(with_alpha(l.raised, 0.5))),
                    border: Border {
                        color: if current { l.accent } else { Color::TRANSPARENT },
                        width: if current { 2.0 } else { 0.0 },
                        radius: 6.0.into(),
                    },
                    ..container::Style::default()
                }))
                .on_press(Message::ShowAt(i))
                .interaction(mouse::Interaction::Pointer),
            );
        }
        container(strip).width(Length::Fill).align_x(Alignment::Center).into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let left = if !self.status.is_empty() {
            self.status.clone()
        } else if let Some(scanning) = &self.scanning {
            scanning.clone()
        } else if self.lightbox.is_some() {
            "Left/Right: next · wheel or +/- zoom · drag to move · 0 fit · R turn · Space slideshow".into()
        } else if self.page_has_grid() {
            let count = self.shown.len();
            let total = if count == 1 { "1 picture".into() } else { format!("{count} pictures") };
            format!("{total} · click to select, Ctrl or Shift for more · double-click to open")
        } else {
            format!("{} pictures in {} folders", self.photos.len(), self.folder_list.len())
        };
        container(text(left).size(look.sz(11.5)).color(look.dim))
            .padding(Padding { top: 0.0, right: 30.0, bottom: 8.0, left: 18.0 })
            .width(Length::Fill)
            .into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        // Alternate transparent background alpha to prevent tiny-skia wl_shm damage ghosting.
        let alpha = if self.frame_parity { 0.0001 } else { 0.0 };
        iced::application::Appearance { background_color: Color::from_rgba(0.0, 0.0, 0.0, alpha), text_color: self.look.text }
    }
}

// ---- The lightbox's stage

struct Stage<'a> {
    handle: &'a image::Handle,
    size: Size,
    view: View,
    ctrl: bool,
}

#[derive(Default)]
struct Drag {
    from: Option<Point>,
}

impl canvas::Program<Message> for Stage<'_> {
    type State = Drag;

    fn update(&self, state: &mut Drag, event: canvas::Event, bounds: Rectangle, cursor: mouse::Cursor) -> (event::Status, Option<Message>) {
        let stage = bounds.size();
        match event {
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(p) = cursor.position_in(bounds) else { return (event::Status::Ignored, None) };
                let at = Vector::new(p.x - stage.width / 2.0, p.y - stage.height / 2.0);
                let message = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => Message::Zoom(1.25_f32.powf(y), at, stage),
                    mouse::ScrollDelta::Pixels { y, .. } if self.ctrl => Message::Zoom((1.0 + y / 200.0).clamp(0.5, 2.0), at, stage),
                    mouse::ScrollDelta::Pixels { x, y } => Message::Pan(Vector::new(x, y), stage),
                };
                (event::Status::Captured, Some(message))
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => match cursor.position_in(bounds) {
                Some(p) => {
                    state.from = Some(p);
                    (event::Status::Captured, None)
                }
                None => (event::Status::Ignored, None),
            },
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => match (state.from, cursor.position_in(bounds)) {
                (Some(from), Some(p)) => {
                    state.from = Some(p);
                    (event::Status::Captured, Some(Message::Pan(p - from, stage)))
                }
                _ => (event::Status::Ignored, None),
            },
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.from = None;
                (event::Status::Ignored, None)
            }
            _ => (event::Status::Ignored, None),
        }
    }

    fn draw(&self, _state: &Drag, renderer: &iced::Renderer, _theme: &iced::Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let place = pictures::placed(self.view, self.size, bounds.size());
        let sharp = pictures::fit_scale(self.size, bounds.size()) * self.view.zoom >= 2.0;
        let filter = if sharp { image::FilterMethod::Nearest } else { image::FilterMethod::Linear };
        // A zoomed picture is bigger than the stage. The canvas does not clip it (and a clipped
        // frame loses its pictures in iced 0.13), so `lightbox_view` puts the canvas in a stack
        // above a backdrop: a stack clips every layer but the first.
        frame.draw_image(place, canvas::Image::new(self.handle.clone()).filter_method(filter));
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Drag, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if state.from.is_some() {
            mouse::Interaction::Grabbing
        } else if self.view.zoom > 1.0 && cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

// ---- Small pieces

/// Run `work` on a thread meant for slow work, so the window stays smooth.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.expect("background work panicked")
}

/// Thumbnails for `paths`, four at a time.
fn make_thumbs(paths: Vec<(PathBuf, u8)>) -> Vec<(PathBuf, Option<image::Handle>)> {
    let chunk = paths.len().div_ceil(4).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = paths
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(|(p, turns)| (p.clone(), pictures::thumbnail_handle(p, *turns).ok())).collect::<Vec<_>>()))
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    })
}

/// The filmstrip shows up to 15 pictures around the current one.
fn filmstrip_range(index: usize, count: usize) -> (usize, usize) {
    const AROUND: usize = 7;
    let from = index.saturating_sub(AROUND).min(count.saturating_sub(2 * AROUND + 1));
    (from, (from + 2 * AROUND + 1).min(count))
}

fn short_folder(folder: &Path) -> String {
    let home = valkyrie_core::dirs::home();
    match folder.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    }
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

fn heading<'a>(look: &Look, words: &'a str) -> Element<'a, Message> {
    text(words).size(look.sz(18.0)).into()
}

fn badge(look: &Look) -> impl Fn(&iced::Theme) -> container::Style {
    let l = look.clone();
    move |_| container::Style {
        background: Some(Background::Color(with_alpha(l.bg, 0.75))),
        border: Border { radius: 20.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

fn hint<'a>(look: &Look, content: impl Into<Element<'a, Message>>, words: &'a str, side: tooltip::Position) -> Element<'a, Message> {
    let l = look.clone();
    tooltip(content, container(text(words).size(look.sz(12.0))).padding(Padding::from([5, 9])).style(move |_| l.glass_osd(8.0)), side)
        .gap(6)
        .into()
}

fn icon_button<'a>(look: &Look, kind: Icon, active: bool, on_press: Option<Message>, words: &'a str) -> Element<'a, Message> {
    let l = look.clone();
    let color = if active { look.accent } else { look.text };
    let mut b = button(icon(kind, 17.0, color)).padding(Padding::from([7, 9])).style(move |_, s| l.glass_button(active, s));
    if let Some(m) = on_press {
        b = b.on_press(m);
    }
    hint(look, b, words, tooltip::Position::Bottom)
}

fn text_button<'a>(look: &Look, words: &str, on_press: Option<Message>) -> Element<'a, Message> {
    let l = look.clone();
    let mut b = button(text(words.to_string()).size(look.sz(13.0))).padding(Padding::from([7, 12])).style(move |_, s| l.glass_button(false, s));
    if let Some(m) = on_press {
        b = b.on_press(m);
    }
    b.into()
}

fn primary_button<'a>(look: &Look, kind: Icon, words: &str, on_press: Message) -> Element<'a, Message> {
    let l = look.clone();
    button(row![icon(kind, 15.0, look.accent_ink), text(words.to_string()).size(look.sz(13.0))].spacing(8).align_y(Alignment::Center))
        .padding(Padding::from([8, 14]))
        .style(move |_, s| l.primary_button(s))
        .on_press(on_press)
        .into()
}

fn main() -> iced::Result {
    let opened = std::env::args()
        .skip(1)
        .find(|a| !a.starts_with('-'))
        .and_then(|a| if a.starts_with("file://") { fileops::path_of_uri(&a) } else { Some(PathBuf::from(a)) })
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
        .filter(|p| p.is_file());

    iced::application("Baldr — ValkyrieOS Photos", Baldr::update, Baldr::view)
        .subscription(Baldr::subscription)
        .theme(Baldr::theme)
        .style(Baldr::app_style)
        .antialiasing(true)
        .window(window::Settings {
            size: Size::new(1180.0, 760.0),
            min_size: Some(Size::new(720.0, 480.0)),
            decorations: false,
            transparent: true,
            exit_on_close_request: false,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || Baldr::new(opened))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filmstrip_keeps_the_current_picture_in_view() {
        assert_eq!(filmstrip_range(0, 3), (0, 3));
        assert_eq!(filmstrip_range(0, 40), (0, 15));
        assert_eq!(filmstrip_range(20, 40), (13, 28));
        assert_eq!(filmstrip_range(39, 40), (25, 40));
    }
}
