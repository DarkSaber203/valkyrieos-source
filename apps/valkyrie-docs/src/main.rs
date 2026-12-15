//! `valkyrie-docs` (Forseti): a pure-local frosted-glass document reader for ValkyrieOS.
//!
//! PDF files (through poppler-cpp), comic books (`.cbz`), EPUB books and Markdown files. Pages
//! are drawn on a worker thread only when they come near the screen. Text search, selecting and
//! copying text (PDF), the author's contents list, page thumbnails, bookmarks, turning pages, two
//! pages side by side, a dark-paper mode for bright documents, printing through CUPS (`lp`).
//! Each document's page, zoom and bookmarks are remembered in
//! `~/.local/state/valkyrie/docs.json`. Nothing leaves the computer.

mod book;
mod comic;
mod doc;
mod pdf;
mod print;
mod state;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use iced::{
    event, keyboard, mouse,
    widget::{
        button, column, container, horizontal_rule, image, mouse_area, rich_text, row, scrollable, span, stack, text,
        text_input, tooltip, Column, Row, Space,
    },
    window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Point, Size, Subscription, Task,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use valkyrie_core::markdown::{Block, Span as MdSpan};
use valkyrie_theme::{icon, portal, title_bar, with_alpha, Icon, Look};

use crate::{
    book::Book,
    doc::{Done, Entry, Job, Key, Kind, Rect, Recolor, Source, Word, Worker, THUMB_W},
    print::{PageRangeMode, PrintDialogState, PrintOrientation, TwoSided},
    state::{Annotation, HighlightColor, Remembered, State, Zoom},
};

const APP_ID: &str = "org.valkyrieos.Docs";
/// Space around and between pages, in pixels.
const MARGIN: f32 = 24.0;
const GAP: f32 = 14.0;
const SIDEBAR_W: f32 = 236.0;
/// The title bar and the toolbar, for the room the pages get before the first scroll.
const CHROME_H: f32 = 46.0 + 48.0;
const DARK_PAPER: Recolor = Recolor { paper: [0x24, 0x29, 0x33], ink: [0xd8, 0xde, 0xe9] };
const ZOOM_STEPS: [f32; 12] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

const HELP: &str = "Forseti — the ValkyrieOS document reader

Usage: valkyrie-docs [FILE]

Reads PDF files, comic books (.cbz, .cbr), EPUB books and Markdown files.

Keys: Ctrl+O open · Ctrl+F find · Ctrl+C copy · Ctrl+H highlight · Ctrl+P print
      Ctrl+= / Ctrl+- / Ctrl+0 zoom · Ctrl+R turn · Ctrl+D bookmark · F9 sidebar
      Left/Right previous/next page · Home/End first/last page";

fn pages_id() -> scrollable::Id {
    scrollable::Id::new("pages")
}

fn thumbs_id() -> scrollable::Id {
    scrollable::Id::new("thumbs")
}

fn search_id() -> text_input::Id {
    text_input::Id::new("search")
}

fn page_box_id() -> text_input::Id {
    text_input::Id::new("page")
}

fn password_id() -> text_input::Id {
    text_input::Id::new("password")
}

/// Results from the page worker, taken once by the window's subscription.
type Results = (UnboundedSender<Done>, Mutex<Option<UnboundedReceiver<Done>>>);

fn results() -> &'static Results {
    static RESULTS: OnceLock<Results> = OnceLock::new();
    RESULTS.get_or_init(|| {
        let (tx, rx) = unbounded_channel();
        (tx, Mutex::new(Some(rx)))
    })
}

fn result_stream() -> impl iced::futures::Stream<Item = Message> {
    let receiver = results().1.lock().unwrap().take();
    iced::futures::stream::unfold(receiver, |receiver| async move {
        let mut receiver = receiver?;
        let done = receiver.recv().await?;
        Some((Message::Done(Carry::new(done)), Some(receiver)))
    })
}

/// Hands a value that cannot be cloned through a message.
struct Carry<T>(Arc<Mutex<Option<T>>>);

impl<T> Clone for Carry<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Carry<T> {
    fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(Some(value))))
    }
    fn take(&self) -> Option<T> {
        self.0.lock().ok()?.take()
    }
}

impl<T> std::fmt::Debug for Carry<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Carry")
    }
}

/// What opening a file gave.
enum Loaded {
    Paged { source: Source, sizes: Vec<(f32, f32)>, labels: Vec<Option<String>>, outline: Vec<Entry>, title: Option<String> },
    Book(Book),
    Password { wrong: bool },
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SideTab {
    Thumbs,
    Contents,
    Bookmarks,
    Annotations,
}

#[derive(Clone, Debug)]
enum Message {
    Done(Carry<Done>),
    Opened(u64, PathBuf, Carry<Loaded>),
    OpenDialog,
    Picked(Vec<PathBuf>),
    Scrolled(scrollable::Viewport),
    ThumbsScrolled(scrollable::Viewport),
    Hover(usize, Point),
    PagePress(usize),
    Released,
    GoTo(usize),
    GoToEntry(Entry),
    PageBox(String),
    PageBoxSubmit,
    Step(i32),
    ZoomTo(Zoom),
    ZoomStep(i32),
    ToggleFacing,
    ToggleCoverFirst,
    Rotate,
    ToggleDark,
    ToggleSidebar,
    SideTab(SideTab),
    ToggleBookmark,
    SetHighlightColor(HighlightColor),
    HighlightSelection,
    NoteDraftChanged(String),
    AddPageNote,
    DeleteAnnotation(u64),
    ShowSearch,
    SearchChanged(String),
    SearchStep(i32),
    HideSearch,
    Copy,
    Print,
    PrintCyclePrinter,
    PrintRangeMode(PageRangeMode),
    PrintCustomRange(String),
    PrintCopies(i32),
    PrintTwoSided(TwoSided),
    PrintOrientation(PrintOrientation),
    PrintSubmit,
    PrintCancel,
    PasswordChanged(String),
    PasswordSubmit,
    Key(keyboard::Key, keyboard::Modifiers),
    Tick,
    ReloadLook,
    PointerMoved(Point),
    WindowResized(Size),
    ScaleFactor(f32),
    FileDropped(PathBuf),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
}

/// A page as drawn, and the picture shown (with highlights painted in).
struct Drawn {
    key: Key,
    width: u32,
    height: u32,
    pixels: Arc<Vec<u8>>,
    shown: image::Handle,
}

struct Paged {
    worker: Worker,
    sizes: Vec<(f32, f32)>,
    labels: Vec<Option<String>>,
    outline: Vec<Entry>,
    drawn: HashMap<usize, Drawn>,
    asked: HashSet<(usize, Key)>,
    thumbs: HashMap<usize, image::Handle>,
    thumbs_asked: HashSet<usize>,
    thumbs_recolor: bool,
    words: HashMap<usize, Vec<Word>>,
    words_asked: HashSet<usize>,
    comic: bool,
}

struct Open {
    id: u64,
    path: PathBuf,
    kind: Kind,
    title: String,
    body: Body,
    bookmarks: Vec<usize>,
    annotations: Vec<Annotation>,
    /// Where to go once laid out: the remembered page and how far down it.
    restore: Option<(usize, f32)>,
}

enum Body {
    Paged(Box<Paged>),
    Book { book: Book, chapter: usize },
}

struct Search {
    query: String,
    generation: u64,
    /// Page (or chapter) and box (or block) of every match, in order.
    hits: Vec<(usize, Rect, usize)>,
    current: Option<usize>,
    finished: bool,
}

/// A rectangle of text being selected on a page, in points of the page as the file shows it.
#[derive(Clone, Copy, Debug)]
struct Selection {
    page: usize,
    from: Point,
    to: Point,
}

struct PasswordPrompt {
    path: PathBuf,
    text: String,
    wrong: bool,
}

struct Forseti {
    look: Look,
    state: State,
    open: Option<Open>,
    loading: Option<PathBuf>,
    error: Option<String>,
    password: Option<PasswordPrompt>,
    next_id: u64,
    zoom: Zoom,
    facing: bool,
    cover_first: bool,
    degrees: u16,
    sidebar: bool,
    side_tab: SideTab,
    search: Option<Search>,
    next_search: u64,
    page_box: String,
    page_box_editing: bool,
    /// The page area: how far it is scrolled and how big it is.
    offset: Point,
    viewport: Option<Size>,
    thumbs_offset: f32,
    /// How far down the chapter a book is scrolled, 0 to 1.
    book_fraction: f32,
    hover: Option<(usize, Point)>,
    selection: Option<Selection>,
    selecting: bool,
    highlight_color: HighlightColor,
    note_draft: String,
    next_ann_id: u64,
    print_dialog: Option<PrintDialogState>,
    toast: Option<(String, Instant)>,
    window_size: Size,
    scale_factor: f32,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,
}

/// Opens a file away from the window's thread.
async fn load(path: PathBuf, password: Option<String>) -> Loaded {
    tokio::task::spawn_blocking(move || match doc::kind_of(&path) {
        Some(Kind::Pdf) => match pdf::Pdf::open(&path, password.as_deref()) {
            Ok(pdf) => {
                let pages = pdf.pages();
                if pages == 0 {
                    return Loaded::Failed("This PDF has no pages.".into());
                }
                let sizes = (0..pages).map(|p| pdf.size(p)).collect();
                let labels = (0..pages).map(|p| pdf.label(p)).collect();
                let title = pdf.title();
                let outline = pdf::outline(&path, password.as_deref());
                Loaded::Paged { source: Source::Pdf(pdf), sizes, labels, outline, title }
            }
            Err(pdf::OpenError::Password) => Loaded::Password { wrong: password.is_some() },
            Err(pdf::OpenError::Unreadable) => Loaded::Failed("This PDF could not be read. It may be damaged.".into()),
        },
        Some(Kind::Comic) => match comic::Comic::open(&path) {
            Ok(comic) => {
                let sizes = (0..comic.pages()).map(|p| comic.size(p)).collect::<Vec<_>>();
                let labels = vec![None; sizes.len()];
                Loaded::Paged { source: Source::Comic(comic), sizes, labels, outline: Vec::new(), title: None }
            }
            Err(e) => Loaded::Failed(e),
        },
        Some(Kind::Epub) => book::open_epub(&path).map(Loaded::Book).unwrap_or_else(Loaded::Failed),
        Some(Kind::Markdown) => book::open_markdown(&path).map(Loaded::Book).unwrap_or_else(Loaded::Failed),
        None => Loaded::Failed("Forseti reads PDF files, comic books (.cbz, .cbr), EPUB books and Markdown files.".into()),
    })
    .await
    .unwrap_or_else(|e| Loaded::Failed(e.to_string()))
}

impl Forseti {
    fn new(file: Option<PathBuf>) -> (Self, Task<Message>) {
        let state = State::load();
        let mut app = Self {
            look: Look::load(),
            sidebar: state.sidebar,
            state,
            open: None,
            loading: None,
            error: None,
            password: None,
            next_id: 1,
            zoom: Zoom::FitWidth,
            facing: false,
            cover_first: true,
            degrees: 0,
            side_tab: SideTab::Thumbs,
            search: None,
            next_search: 1,
            page_box: String::new(),
            page_box_editing: false,
            offset: Point::ORIGIN,
            viewport: None,
            thumbs_offset: 0.0,
            book_fraction: 0.0,
            hover: None,
            selection: None,
            selecting: false,
            highlight_color: HighlightColor::Yellow,
            note_draft: String::new(),
            next_ann_id: 1,
            print_dialog: None,
            toast: None,
            window_size: Size::new(1000.0, 720.0),
            scale_factor: 1.0,
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
        };
        let scale_task = window::get_latest().and_then(window::get_scale_factor).map(Message::ScaleFactor);
        let task = match file {
            Some(path) => Task::batch([scale_task, app.start_open(path, None)]),
            None => scale_task,
        };
        (app, task)
    }

    fn start_open(&mut self, path: PathBuf, password: Option<String>) -> Task<Message> {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        self.remember();
        self.loading = Some(path.clone());
        self.error = None;
        let id = self.next_id;
        self.next_id += 1;
        Task::perform(load(path.clone(), password), move |loaded| Message::Opened(id, path.clone(), Carry::new(loaded)))
    }

    /// Writes down where the open document was left.
    fn remember(&mut self) {
        let Some(open) = &self.open else { return };
        let (page, within) = self.position();
        let remembered = Remembered {
            page,
            within,
            zoom: self.zoom,
            facing: self.facing,
            cover_first: self.cover_first,
            degrees: self.degrees,
            bookmarks: open.bookmarks.clone(),
            annotations: open.annotations.clone(),
            seen: 0,
        };
        let path = open.path.clone();
        self.state.put(&path, remembered);
        self.state.sidebar = self.sidebar;
        self.state.save();
    }

    fn opened(&mut self, id: u64, path: PathBuf, loaded: Loaded) -> Task<Message> {
        if self.loading.as_ref() != Some(&path) || id + 1 != self.next_id {
            return Task::none();
        }
        self.loading = None;
        let remembered = self.state.get(&path).cloned().unwrap_or_default();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (body, kind, title) = match loaded {
            Loaded::Failed(e) => {
                self.error = Some(e);
                return Task::none();
            }
            Loaded::Password { wrong } => {
                self.password = Some(PasswordPrompt { path, text: String::new(), wrong });
                return text_input::focus(password_id());
            }
            Loaded::Paged { source, sizes, labels, outline, title } => {
                let comic = matches!(source, Source::Comic(_));
                let worker = Worker::start(id, source, DARK_PAPER, results().0.clone());
                let paged = Paged {
                    worker,
                    sizes,
                    labels,
                    outline,
                    drawn: HashMap::new(),
                    asked: HashSet::new(),
                    thumbs: HashMap::new(),
                    thumbs_asked: HashSet::new(),
                    thumbs_recolor: self.state.dark_paper,
                    words: HashMap::new(),
                    words_asked: HashSet::new(),
                    comic,
                };
                (Body::Paged(Box::new(paged)), if comic { Kind::Comic } else { Kind::Pdf }, title)
            }
            Loaded::Book(book) => {
                let kind = doc::kind_of(&path).unwrap_or(Kind::Markdown);
                let title = book.title.clone();
                (Body::Book { book, chapter: 0 }, kind, title)
            }
        };
        self.password = None;
        self.search = None;
        self.selection = None;
        self.hover = None;
        self.print_dialog = None;
        self.note_draft.clear();
        self.zoom = remembered.zoom;
        self.facing = remembered.facing;
        self.cover_first = remembered.cover_first;
        self.degrees = remembered.degrees;
        let pages = match &body {
            Body::Paged(p) => p.sizes.len(),
            Body::Book { book, .. } => book.chapters.len(),
        };
        let start = remembered.page.min(pages.saturating_sub(1));
        let title = title.filter(|t| t.chars().count() > 2).unwrap_or(name);
        let annotations: Vec<Annotation> = remembered.annotations.into_iter().filter(|a| a.page < pages).collect();
        self.next_ann_id = annotations.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        self.open = Some(Open {
            id,
            path,
            kind,
            title,
            body,
            bookmarks: remembered.bookmarks.into_iter().filter(|b| *b < pages).collect(),
            annotations,
            restore: Some((start, remembered.within)),
        });
        if let Some(Open { body: Body::Book { chapter, .. }, .. }) = &mut self.open {
            *chapter = start;
        }
        self.offset = Point::ORIGIN;
        self.thumbs_offset = 0.0;
        self.page_box = (start + 1).to_string();
        self.restore()
    }

    /// Scrolls to the remembered place.
    fn restore(&mut self) -> Task<Message> {
        let Some(open) = &mut self.open else { return Task::none() };
        let Some((page, within)) = open.restore.take() else { return Task::none() };
        match &open.body {
            Body::Paged(_) => {
                let y = self.page_top(page) + within * self.page_height(page);
                self.offset.y = y;
                self.ask_pages();
                scrollable::scroll_to(pages_id(), scrollable::AbsoluteOffset { x: self.offset.x, y })
            }
            Body::Book { .. } => scrollable::snap_to(pages_id(), scrollable::RelativeOffset { x: 0.0, y: within }),
        }
    }

    // --- Layout of paged documents ------------------------------------------------------------

    fn paged(&self) -> Option<&Paged> {
        match &self.open.as_ref()?.body {
            Body::Paged(p) => Some(p),
            Body::Book { .. } => None,
        }
    }

    fn paged_mut(&mut self) -> Option<&mut Paged> {
        match &mut self.open.as_mut()?.body {
            Body::Paged(p) => Some(p),
            Body::Book { .. } => None,
        }
    }

    /// The page's size in points as shown (turned).
    fn shown_size(&self, page: usize) -> (f32, f32) {
        let (w, h) = self.paged().and_then(|p| p.sizes.get(page).copied()).unwrap_or((612.0, 792.0));
        if self.degrees % 180 == 90 {
            (h, w)
        } else {
            (w, h)
        }
    }

    fn viewport(&self) -> Size {
        self.viewport.unwrap_or_else(|| {
            let side = if self.sidebar { SIDEBAR_W + 8.0 } else { 0.0 };
            Size::new((self.window_size.width - 16.0 - side).max(200.0), (self.window_size.height - CHROME_H - 8.0).max(200.0))
        })
    }

    /// Pixels per point.
    fn scale(&self) -> f32 {
        let Some(paged) = self.paged() else { return 1.0 };
        let view = self.viewport();
        let (mut widest, mut tallest) = (1.0f32, 1.0f32);
        for page in 0..paged.sizes.len() {
            let (w, h) = self.shown_size(page);
            widest = widest.max(w);
            tallest = tallest.max(h);
        }
        let row_w = if self.facing && paged.sizes.len() > 1 { widest * 2.0 + GAP } else { widest };
        let fit_w = (view.width - 2.0 * MARGIN - 12.0) / row_w;
        let s = match self.zoom {
            Zoom::FitWidth => fit_w,
            Zoom::FitPage => fit_w.min((view.height - 2.0 * MARGIN) / tallest),
            Zoom::Percent(p) => p * 96.0 / 72.0,
        };
        s.clamp(0.05, 10.0)
    }

    fn key(&self) -> Key {
        let render_scale = (self.scale() * self.scale_factor).clamp(0.05, 16.0);
        Key { scale: (render_scale * 1000.0).round() as u32, degrees: self.degrees, recolor: self.state.dark_paper }
    }

    /// Pages in rows: one by one, or two side by side (optionally keeping page 1 as a cover).
    fn rows(&self) -> Vec<Vec<usize>> {
        let n = self.paged().map_or(0, |p| p.sizes.len());
        layout_rows(n, self.facing, self.cover_first)
    }

    fn row_of(&self, page: usize) -> usize {
        row_of_page(page, self.facing, self.cover_first)
    }

    /// The top of each row in pixels, and the whole height.
    fn row_tops(&self) -> (Vec<f32>, f32) {
        let s = self.scale();
        let mut tops = Vec::new();
        let mut y = MARGIN;
        for row in self.rows() {
            tops.push(y);
            let h = row.iter().map(|&p| self.shown_size(p).1).fold(0.0, f32::max) * s;
            y += h.round() + GAP;
        }
        (tops, y - GAP + MARGIN)
    }

    fn page_top(&self, page: usize) -> f32 {
        let (tops, _) = self.row_tops();
        tops.get(self.row_of(page)).copied().unwrap_or(0.0)
    }

    fn page_height(&self, page: usize) -> f32 {
        (self.shown_size(page).1 * self.scale()).round()
    }

    /// The page being read and how far down it, 0 to 1 (a chapter, for books).
    fn position(&self) -> (usize, f32) {
        match self.open.as_ref().map(|o| &o.body) {
            Some(Body::Book { chapter, .. }) => (*chapter, self.book_fraction.clamp(0.0, 1.0)),
            Some(Body::Paged(_)) => {
                let (tops, _) = self.row_tops();
                let probe = self.offset.y + self.viewport().height * 0.3;
                let row = tops.iter().rposition(|&t| t <= probe).unwrap_or(0);
                let page = self.rows().get(row).and_then(|r| r.first().copied()).unwrap_or(0);
                let h = self.page_height(page).max(1.0);
                (page, ((self.offset.y - tops.get(row).copied().unwrap_or(0.0)) / h).clamp(0.0, 1.0))
            }
            None => (0, 0.0),
        }
    }

    /// Asks the worker for the pages near the screen, and forgets far ones.
    fn ask_pages(&mut self) {
        let Some(paged) = self.paged() else { return };
        let count = paged.sizes.len();
        let view = self.viewport();
        let (tops, _) = self.row_tops();
        let rows = self.rows();
        let key = self.key();
        let (from, to) = (self.offset.y - view.height * 0.6, self.offset.y + view.height * 1.6);
        let mut near: Vec<usize> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let top = tops[r];
            let h = row.iter().map(|&p| self.page_height(p)).fold(0.0, f32::max);
            if top + h >= from && top <= to {
                near.extend(row.iter().copied());
            }
        }
        // The page in the middle first.
        let middle = self.position().0;
        near.sort_by_key(|p| p.abs_diff(middle));
        let keep_from = near.iter().min().copied().unwrap_or(0).saturating_sub(6);
        let keep_to = (near.iter().max().copied().unwrap_or(0) + 6).min(count);
        let Some(paged) = self.paged_mut() else { return };
        if let Ok(mut wanted) = paged.worker.wanted.lock() {
            wanted.clear();
            wanted.extend(near.iter().map(|&p| (p, key)));
        }
        paged.drawn.retain(|p, _| (keep_from..keep_to).contains(p));
        paged.asked.retain(|(p, k)| *k == key && near.contains(p));
        // Furthest first: the worker takes the newest wish first.
        for &page in near.iter().rev() {
            let fresh = paged.drawn.get(&page).is_some_and(|d| d.key == key);
            if !fresh && paged.asked.insert((page, key)) {
                paged.worker.send(Job::Render { page, key });
            }
        }
    }

    /// Thumbnails near the sidebar's view.
    fn ask_thumbs(&mut self) {
        if !self.sidebar || self.side_tab != SideTab::Thumbs {
            return;
        }
        let dark = self.state.dark_paper;
        let height = self.viewport().height;
        let offset = self.thumbs_offset;
        let Some(paged) = self.paged_mut() else { return };
        if paged.thumbs_recolor != dark {
            paged.thumbs.clear();
            paged.thumbs_asked.clear();
            paged.thumbs_recolor = dark;
        }
        let mut y = 0.0;
        let mut wanted = Vec::new();
        for (page, (w, h)) in paged.sizes.iter().enumerate() {
            let item = THUMB_W * h / w.max(1.0) + 34.0;
            if y + item >= offset - 200.0 && y <= offset + height + 400.0 {
                wanted.push(page);
            }
            y += item;
        }
        for page in wanted {
            if paged.thumbs_asked.insert(page) {
                paged.worker.send(Job::Thumb { page, recolor: dark });
            }
        }
    }

    /// Keeps the page's thumbnail in view in the sidebar.
    fn follow_thumbs(&mut self, page: usize) -> Task<Message> {
        if !self.sidebar || self.side_tab != SideTab::Thumbs {
            return Task::none();
        }
        let Some(paged) = self.paged() else { return Task::none() };
        let item = |(w, h): &(f32, f32)| THUMB_W * h / w.max(1.0) + 34.0;
        let top: f32 = paged.sizes.iter().take(page).map(item).sum();
        let bottom = top + paged.sizes.get(page).map(item).unwrap_or(0.0);
        let height = self.viewport().height - 40.0;
        if top >= self.thumbs_offset && bottom <= self.thumbs_offset + height {
            return Task::none();
        }
        self.thumbs_offset = (top - height * 0.3).max(0.0);
        self.ask_thumbs();
        scrollable::scroll_to(thumbs_id(), scrollable::AbsoluteOffset { x: 0.0, y: self.thumbs_offset })
    }

    fn scroll_to_page(&mut self, page: usize, within: f32) -> Task<Message> {
        match self.open.as_mut().map(|o| &mut o.body) {
            Some(Body::Paged(paged)) => {
                let page = page.min(paged.sizes.len().saturating_sub(1));
                let y = (self.page_top(page) + within * self.page_height(page) - 8.0).max(0.0);
                self.offset.y = y;
                self.page_box = (page + 1).to_string();
                self.ask_pages();
                let thumbs = self.follow_thumbs(page);
                Task::batch([scrollable::scroll_to(pages_id(), scrollable::AbsoluteOffset { x: self.offset.x, y }), thumbs])
            }
            Some(Body::Book { book, chapter }) => {
                let target = page.min(book.chapters.len().saturating_sub(1));
                *chapter = target;
                self.page_box = (target + 1).to_string();
                self.book_fraction = within;
                scrollable::snap_to(pages_id(), scrollable::RelativeOffset { x: 0.0, y: within })
            }
            None => Task::none(),
        }
    }

    // --- Highlights ----------------------------------------------------------------------------

    /// Paints saved annotations, search matches and the selection into a page's picture.
    fn repaint(&mut self, page: usize) {
        let degrees = self.degrees;
        let accent = self.look.accent;
        let current = self.search.as_ref().and_then(|s| s.current.and_then(|i| s.hits.get(i))).filter(|h| h.0 == page).map(|h| h.1);
        let hits: Vec<Rect> = self
            .search
            .as_ref()
            .map(|s| s.hits.iter().filter(|h| h.0 == page).map(|h| h.1).collect())
            .unwrap_or_default();
        let selected: Vec<Rect> = self.selected_words(page).into_iter().map(|w| w.rect).collect();
        let saved: Vec<(Rect, Color)> = self
            .open
            .as_ref()
            .map(|o| {
                o.annotations
                    .iter()
                    .filter(|a| a.page == page)
                    .flat_map(|a| {
                        let [r, g, b] = a.color.rgb8();
                        let col = Color::from_rgb8(r, g, b);
                        a.rects.iter().copied().map(move |rect| (rect, col))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let Some(paged) = self.paged_mut() else { return };
        let Some((w, h)) = paged.sizes.get(page).copied() else { return };
        let Some(drawn) = paged.drawn.get_mut(&page) else { return };
        if hits.is_empty() && selected.is_empty() && saved.is_empty() {
            drawn.shown = image::Handle::from_rgba(drawn.width, drawn.height, drawn.pixels.as_ref().clone());
            return;
        }
        let mut px = drawn.pixels.as_ref().clone();
        let (tw, _) = if degrees % 180 == 90 { (h, w) } else { (w, h) };
        let scale = drawn.width as f32 / tw.max(1.0);
        let mut paint = |rect: Rect, color: Color, alpha: f32| {
            let r = rect.turned(degrees, w, h);
            let x0 = ((r.x - 1.0) * scale).max(0.0) as u32;
            let y0 = ((r.y - 1.0) * scale).max(0.0) as u32;
            let x1 = (((r.x + r.w + 1.0) * scale) as u32).min(drawn.width);
            let y1 = (((r.y + r.h + 1.0) * scale) as u32).min(drawn.height);
            let c = [color.r * 255.0, color.g * 255.0, color.b * 255.0];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * drawn.width + x) * 4) as usize;
                    for k in 0..3 {
                        px[i + k] = (px[i + k] as f32 * (1.0 - alpha) + c[k] * alpha) as u8;
                    }
                }
            }
        };
        for (r, col) in &saved {
            paint(*r, *col, 0.34);
        }
        for r in &selected {
            paint(*r, accent, 0.38);
        }
        for r in &hits {
            paint(*r, Color::from_rgb8(0xeb, 0xcb, 0x8b), 0.42);
        }
        if let Some(r) = current {
            paint(r, Color::from_rgb8(0xd0, 0x87, 0x70), 0.55);
        }
        drawn.shown = image::Handle::from_rgba(drawn.width, drawn.height, px);
    }

    fn repaint_all(&mut self) {
        let pages: Vec<usize> = self.paged().map(|p| p.drawn.keys().copied().collect()).unwrap_or_default();
        for page in pages {
            self.repaint(page);
        }
    }

    /// The words inside the drag selection, in reading order (stream selection across lines).
    fn selected_words(&self, page: usize) -> Vec<Word> {
        let Some(sel) = self.selection.filter(|s| s.page == page) else { return Vec::new() };
        let Some(words) = self.paged().and_then(|p| p.words.get(&page)) else { return Vec::new() };
        stream_select(words, sel.from, sel.to)
    }

    fn selected_text(&self) -> String {
        let Some(sel) = self.selection else { return String::new() };
        join_words(&self.selected_words(sel.page))
    }

    /// A point on a page in the window's pixels, as points on the page as the file shows it.
    fn page_point(&self, page: usize, at: Point) -> Point {
        let s = self.scale();
        let (w, h) = self.paged().and_then(|p| p.sizes.get(page).copied()).unwrap_or((612.0, 792.0));
        let r = Rect { x: at.x / s, y: at.y / s, w: 0.0, h: 0.0 }.unturned(self.degrees, w, h);
        Point::new(r.x, r.y)
    }

    // --- Search --------------------------------------------------------------------------------

    fn start_search(&mut self) -> Task<Message> {
        let Some(search) = &mut self.search else { return Task::none() };
        let query = search.query.trim().to_string();
        search.hits.clear();
        search.current = None;
        search.finished = false;
        search.generation = self.next_search;
        self.next_search += 1;
        let generation = search.generation;
        match self.open.as_mut().map(|o| &mut o.body) {
            Some(Body::Paged(paged)) => {
                paged.worker.search.store(generation, std::sync::atomic::Ordering::Relaxed);
                if query.chars().count() >= 2 && !paged.comic {
                    paged.worker.send(Job::Search { query, generation });
                } else if let Some(s) = &mut self.search {
                    s.finished = true;
                }
                self.repaint_all();
                Task::none()
            }
            Some(Body::Book { book, chapter }) => {
                let found = book.find(&query);
                let here = *chapter;
                if let Some(s) = &mut self.search {
                    s.hits = found.into_iter().map(|(c, b)| (c, Rect::default(), b)).collect();
                    s.finished = true;
                    s.current = s.hits.iter().position(|h| h.0 >= here).or(if s.hits.is_empty() { None } else { Some(0) });
                }
                self.show_hit()
            }
            None => Task::none(),
        }
    }

    fn show_hit(&mut self) -> Task<Message> {
        let Some(hit) = self.search.as_ref().and_then(|s| s.current.and_then(|i| s.hits.get(i).copied())) else {
            return Task::none();
        };
        match self.open.as_ref().map(|o| &o.body) {
            Some(Body::Paged(_)) => {
                self.repaint_all();
                let (page, rect, _) = hit;
                let s = self.scale();
                let (w, h) = self.paged().and_then(|p| p.sizes.get(page).copied()).unwrap_or((612.0, 792.0));
                let r = rect.turned(self.degrees, w, h);
                let y = (self.page_top(page) + r.y * s - self.viewport().height * 0.35).max(0.0);
                let left = self.row_left(page) + r.x * s;
                let view_w = self.viewport().width;
                let x = if left > self.offset.x + view_w - 40.0 || left < self.offset.x { (left - view_w * 0.4).max(0.0) } else { self.offset.x };
                self.offset = Point::new(x, y);
                self.page_box = (page + 1).to_string();
                self.ask_pages();
                scrollable::scroll_to(pages_id(), scrollable::AbsoluteOffset { x, y })
            }
            Some(Body::Book { book, .. }) => {
                let (chapter, _, block) = hit;
                let blocks = book.chapters.get(chapter).map_or(1, |c| c.blocks.len().max(1));
                let fraction = (block as f32 / blocks as f32 - 0.05).clamp(0.0, 1.0);
                self.scroll_to_page(chapter, fraction)
            }
            None => Task::none(),
        }
    }

    /// The left edge of a page in the page area, in pixels.
    fn row_left(&self, page: usize) -> f32 {
        let s = self.scale();
        let content_w = self.content_width();
        let row = &self.rows()[self.row_of(page).min(self.rows().len().saturating_sub(1))];
        let row_w: f32 = row.iter().map(|&p| (self.shown_size(p).0 * s).round()).sum::<f32>() + GAP * (row.len() as f32 - 1.0);
        let mut x = ((content_w - row_w) / 2.0).max(MARGIN);
        for &p in row {
            if p == page {
                break;
            }
            x += (self.shown_size(p).0 * s).round() + GAP;
        }
        x
    }

    fn content_width(&self) -> f32 {
        let s = self.scale();
        let widest_row = self
            .rows()
            .iter()
            .map(|row| row.iter().map(|&p| (self.shown_size(p).0 * s).round()).sum::<f32>() + GAP * (row.len() as f32 - 1.0))
            .fold(0.0, f32::max);
        (widest_row + 2.0 * MARGIN).max(self.viewport().width - 2.0)
    }

    fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }

    // --- Update --------------------------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        self.frame_parity = !self.frame_parity;
        match message {
            Message::Done(done) => {
                let Some(done) = done.take() else { return Task::none() };
                return self.done(done);
            }
            Message::Opened(id, path, loaded) => {
                if let Some(loaded) = loaded.take() {
                    return self.opened(id, path, loaded);
                }
            }
            Message::OpenDialog => {
                return Task::perform(portal::pick_files("Open a document".into()), Message::Picked);
            }
            Message::Picked(paths) => {
                if let Some(path) = paths.into_iter().next() {
                    return self.start_open(path, None);
                }
            }
            Message::FileDropped(path) => return self.start_open(path, None),
            Message::Scrolled(viewport) => {
                let offset = viewport.absolute_offset();
                self.offset = Point::new(offset.x, offset.y);
                let bounds = viewport.bounds();
                self.viewport = Some(Size::new(bounds.width, bounds.height));
                if let Some(Open { body: Body::Book { .. }, .. }) = &self.open {
                    self.book_fraction = viewport.relative_offset().y;
                    return Task::none();
                }
                self.ask_pages();
                if !self.page_box_editing {
                    self.page_box = (self.position().0 + 1).to_string();
                }
            }
            Message::ThumbsScrolled(viewport) => {
                self.thumbs_offset = viewport.absolute_offset().y;
                self.ask_thumbs();
            }
            Message::Hover(page, at) => {
                self.hover = Some((page, at));
                if self.selecting {
                    let point = self.page_point(page, at);
                    if let Some(sel) = &mut self.selection {
                        if sel.page == page {
                            sel.to = point;
                            self.repaint(page);
                        }
                    }
                }
            }
            Message::PagePress(page) => {
                let Some((hp, at)) = self.hover.filter(|h| h.0 == page) else { return Task::none() };
                let old = self.selection.take();
                if let Some(old) = old {
                    self.repaint(old.page);
                }
                let comic = self.paged().is_none_or(|p| p.comic);
                if comic {
                    return Task::none();
                }
                let point = self.page_point(hp, at);
                self.selection = Some(Selection { page, from: point, to: point });
                self.selecting = true;
                if let Some(paged) = self.paged_mut() {
                    if paged.words_asked.insert(page) {
                        paged.worker.send(Job::Words { page });
                    }
                }
            }
            Message::Released => {
                if self.selecting {
                    self.selecting = false;
                    let text = self.selected_text();
                    if text.is_empty() {
                        if let Some(sel) = self.selection.take() {
                            self.repaint(sel.page);
                        }
                    } else {
                        return iced::clipboard::write_primary(text);
                    }
                }
                self.resizing = None;
            }
            Message::GoTo(page) => {
                self.page_box_editing = false;
                return self.scroll_to_page(page, 0.0);
            }
            Message::GoToEntry(entry) => {
                self.page_box_editing = false;
                if let Some(Open { body: Body::Book { book, .. }, .. }) = &self.open {
                    let blocks = book.chapters.get(entry.page).map_or(1, |c| c.blocks.len().max(1));
                    let fraction = if entry.block == 0 { 0.0 } else { (entry.block as f32 / blocks as f32).clamp(0.0, 1.0) };
                    return self.scroll_to_page(entry.page, fraction);
                }
                return self.scroll_to_page(entry.page, 0.0);
            }
            Message::PageBox(text) => {
                self.page_box_editing = true;
                self.page_box = text.chars().filter(|c| c.is_alphanumeric()).take(8).collect();
            }
            Message::PageBoxSubmit => {
                self.page_box_editing = false;
                let wanted = self.page_box.trim().to_string();
                // A number, or a page label such as "iv".
                let page = wanted.parse::<usize>().ok().map(|n| n.saturating_sub(1)).or_else(|| {
                    self.paged().and_then(|p| p.labels.iter().position(|l| l.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&wanted))))
                });
                if let Some(page) = page {
                    return self.scroll_to_page(page, 0.0);
                }
                self.page_box = (self.position().0 + 1).to_string();
            }
            Message::Step(by) => {
                let (page, _) = self.position();
                let step = if self.facing && self.paged().is_some() { 2 } else { 1 };
                let target = (page as i64 + by as i64 * step).max(0) as usize;
                return self.scroll_to_page(target, 0.0);
            }
            Message::ZoomTo(zoom) => return self.set_zoom(zoom),
            Message::ZoomStep(by) => {
                let now = match self.zoom {
                    Zoom::Percent(p) => p,
                    // A book's text is at 100 % unless zoomed.
                    _ if self.paged().is_none() => 1.0,
                    _ => self.scale() * 72.0 / 96.0,
                };
                let next = if by > 0 {
                    ZOOM_STEPS.iter().copied().find(|z| *z > now + 0.01).unwrap_or(4.0)
                } else if by < 0 {
                    ZOOM_STEPS.iter().rev().copied().find(|z| *z < now - 0.01).unwrap_or(0.25)
                } else {
                    1.0
                };
                return self.set_zoom(Zoom::Percent(next));
            }
            Message::ToggleFacing => {
                let (page, within) = self.position();
                self.facing = !self.facing;
                return self.relayout(page, within);
            }
            Message::ToggleCoverFirst => {
                let (page, within) = self.position();
                self.cover_first = !self.cover_first;
                self.remember();
                return self.relayout(page, within);
            }
            Message::Rotate => {
                let (page, _) = self.position();
                self.degrees = (self.degrees + 90) % 360;
                return self.relayout(page, 0.0);
            }
            Message::ToggleDark => {
                self.state.dark_paper = !self.state.dark_paper;
                self.state.save();
                self.ask_pages();
                self.ask_thumbs();
            }
            Message::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                self.viewport = None;
                let (page, within) = self.position();
                self.ask_thumbs();
                return self.relayout(page, within);
            }
            Message::SideTab(tab) => {
                self.side_tab = tab;
                self.ask_thumbs();
            }
            Message::ToggleBookmark => {
                let (page, _) = self.position();
                if let Some(open) = &mut self.open {
                    if let Some(i) = open.bookmarks.iter().position(|b| *b == page) {
                        open.bookmarks.remove(i);
                    } else {
                        open.bookmarks.push(page);
                        open.bookmarks.sort_unstable();
                    }
                }
                self.remember();
            }
            Message::SetHighlightColor(color) => {
                self.highlight_color = color;
            }
            Message::HighlightSelection => {
                let Some(sel) = self.selection.take() else { return Task::none() };
                let words = self.paged().and_then(|p| p.words.get(&sel.page)).map(|w| stream_select(w, sel.from, sel.to)).unwrap_or_default();
                if words.is_empty() {
                    self.repaint(sel.page);
                    return Task::none();
                }
                let excerpt = join_words(&words);
                let rects: Vec<Rect> = words.into_iter().map(|w| w.rect).collect();
                let ann = Annotation {
                    id: self.next_ann_id,
                    page: sel.page,
                    rects,
                    excerpt,
                    note: String::new(),
                    color: self.highlight_color,
                };
                self.next_ann_id += 1;
                if let Some(open) = &mut self.open {
                    open.annotations.push(ann);
                }
                self.repaint(sel.page);
                self.remember();
                self.toast("Highlighted");
            }
            Message::NoteDraftChanged(text) => {
                self.note_draft = text;
            }
            Message::AddPageNote => {
                let text = self.note_draft.trim().to_string();
                if text.is_empty() {
                    return Task::none();
                }
                let (page, _) = self.position();
                let ann = Annotation {
                    id: self.next_ann_id,
                    page,
                    rects: Vec::new(),
                    excerpt: String::new(),
                    note: text,
                    color: self.highlight_color,
                };
                self.next_ann_id += 1;
                self.note_draft.clear();
                if let Some(open) = &mut self.open {
                    open.annotations.push(ann);
                }
                self.remember();
                self.toast("Note added");
            }
            Message::DeleteAnnotation(id) => {
                let mut page_to_repaint = None;
                if let Some(open) = &mut self.open {
                    if let Some(pos) = open.annotations.iter().position(|a| a.id == id) {
                        let removed = open.annotations.remove(pos);
                        if !removed.rects.is_empty() {
                            page_to_repaint = Some(removed.page);
                        }
                    }
                }
                if let Some(p) = page_to_repaint {
                    self.repaint(p);
                }
                self.remember();
            }
            Message::ShowSearch => {
                let selected = self.selected_text();
                let search = self.search.get_or_insert(Search {
                    query: String::new(),
                    generation: 0,
                    hits: Vec::new(),
                    current: None,
                    finished: true,
                });
                let mut task = Task::none();
                if !selected.is_empty() && selected.chars().count() < 80 {
                    search.query = selected.split_whitespace().collect::<Vec<_>>().join(" ");
                    task = self.start_search();
                }
                return Task::batch([task, text_input::focus(search_id()), text_input::select_all(search_id())]);
            }
            Message::SearchChanged(query) => {
                if let Some(search) = &mut self.search {
                    search.query = query;
                }
                return self.start_search();
            }
            Message::SearchStep(by) => {
                if let Some(search) = &mut self.search {
                    let n = search.hits.len();
                    if n == 0 {
                        return Task::none();
                    }
                    search.current = Some(match search.current {
                        Some(i) => (i as i64 + by as i64).rem_euclid(n as i64) as usize,
                        None => 0,
                    });
                }
                return self.show_hit();
            }
            Message::HideSearch => {
                if let Some(Open { body: Body::Paged(p), .. }) = &self.open {
                    p.worker.search.store(0, std::sync::atomic::Ordering::Relaxed);
                }
                self.search = None;
                self.repaint_all();
            }
            Message::Copy => {
                let text = self.selected_text();
                if !text.is_empty() {
                    self.toast("Copied");
                    return iced::clipboard::write(text);
                }
            }
            Message::Print => return self.open_print_dialog(),
            Message::PrintCyclePrinter => {
                if let Some(dlg) = &mut self.print_dialog {
                    if !dlg.printers.is_empty() {
                        dlg.printer_idx = (dlg.printer_idx + 1) % dlg.printers.len();
                    }
                    dlg.error = None;
                }
            }
            Message::PrintRangeMode(mode) => {
                if let Some(dlg) = &mut self.print_dialog {
                    dlg.range_mode = mode;
                    dlg.error = None;
                }
            }
            Message::PrintCustomRange(text) => {
                if let Some(dlg) = &mut self.print_dialog {
                    dlg.custom_range = text;
                    dlg.error = None;
                }
            }
            Message::PrintCopies(delta) => {
                if let Some(dlg) = &mut self.print_dialog {
                    dlg.copies = (dlg.copies as i32 + delta).clamp(1, 99) as u32;
                }
            }
            Message::PrintTwoSided(mode) => {
                if let Some(dlg) = &mut self.print_dialog {
                    dlg.two_sided = mode;
                }
            }
            Message::PrintOrientation(orient) => {
                if let Some(dlg) = &mut self.print_dialog {
                    dlg.orientation = orient;
                }
            }
            Message::PrintSubmit => return self.submit_print_dialog(),
            Message::PrintCancel => self.print_dialog = None,
            Message::PasswordChanged(text) => {
                if let Some(p) = &mut self.password {
                    p.text = text;
                }
            }
            Message::PasswordSubmit => {
                if let Some(p) = self.password.take() {
                    let task = self.start_open(p.path.clone(), Some(p.text.clone()));
                    self.password = Some(PasswordPrompt { text: String::new(), ..p });
                    return task;
                }
            }
            Message::Key(key, modifiers) => return self.key_pressed(key, modifiers),
            Message::Tick => {
                if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(3)) {
                    self.toast = None;
                }
            }
            Message::ReloadLook => {
                let look = Look::load();
                if look.accent != self.look.accent || look.theme_id != self.look.theme_id || look.text_scale != self.look.text_scale {
                    self.look = look;
                    self.repaint_all();
                } else {
                    self.look = look;
                }
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start, size)) = self.resizing {
                    let w = (size.width + p.x - start.x).max(520.0);
                    let h = (size.height + p.y - start.y).max(360.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
            }
            Message::WindowResized(size) => {
                let (page, within) = self.position();
                self.window_size = size;
                self.viewport = None;
                let scale_task = window::get_latest().and_then(window::get_scale_factor).map(Message::ScaleFactor);
                if matches!(self.zoom, Zoom::FitWidth | Zoom::FitPage) && self.paged().is_some() {
                    return Task::batch([scale_task, self.relayout(page, within)]);
                }
                self.ask_pages();
                return scale_task;
            }
            Message::ScaleFactor(factor) => {
                let factor = factor.clamp(1.0, 4.0);
                if (self.scale_factor - factor).abs() > 0.01 {
                    self.scale_factor = factor;
                    self.ask_pages();
                }
            }
            Message::WindowDrag => return window::get_latest().and_then(window::drag),
            Message::WindowMinimize => return window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => return window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => self.resizing = Some((self.cursor_pos, self.window_size)),
            Message::WindowClose => {
                self.remember();
                return iced::exit();
            }
        }
        Task::none()
    }

    fn set_zoom(&mut self, zoom: Zoom) -> Task<Message> {
        let (page, within) = self.position();
        self.zoom = zoom;
        if let Some(Open { body: Body::Book { .. }, .. }) = &self.open {
            return Task::none();
        }
        self.relayout(page, within)
    }

    /// After the size of pages changed: stay on the same place, draw again.
    fn relayout(&mut self, page: usize, within: f32) -> Task<Message> {
        if self.paged().is_none() {
            return Task::none();
        }
        self.scroll_to_page(page, within)
    }

    fn done(&mut self, done: Done) -> Task<Message> {
        let open_id = self.open.as_ref().map(|o| o.id);
        let key = self.key();
        match done {
            Done::Rendered { doc, page, key: k, width, height, pixels } if Some(doc) == open_id => {
                let Some(paged) = self.paged_mut() else { return Task::none() };
                paged.asked.remove(&(page, k));
                // An older drawing at another size is still better than nothing.
                if k != key && paged.drawn.contains_key(&page) {
                    return Task::none();
                }
                let pixels = Arc::new(pixels);
                let shown = image::Handle::from_rgba(width, height, pixels.as_ref().clone());
                paged.drawn.insert(page, Drawn { key: k, width, height, pixels, shown });
                let marked = self.search.as_ref().is_some_and(|s| s.hits.iter().any(|h| h.0 == page))
                    || self.selection.is_some_and(|s| s.page == page)
                    || self.open.as_ref().is_some_and(|o| o.annotations.iter().any(|a| a.page == page && !a.rects.is_empty()));
                if marked {
                    self.repaint(page);
                }
            }
            Done::Thumb { doc, page, recolor, width, height, pixels } if Some(doc) == open_id => {
                let dark = self.state.dark_paper;
                if let Some(paged) = self.paged_mut() {
                    if recolor == dark {
                        paged.thumbs.insert(page, image::Handle::from_rgba(width, height, pixels));
                    }
                }
            }
            Done::Words { doc, page, words } if Some(doc) == open_id => {
                if let Some(paged) = self.paged_mut() {
                    paged.words.insert(page, words);
                }
                if self.selection.is_some_and(|s| s.page == page) {
                    self.repaint(page);
                }
            }
            Done::Found { doc, generation, page, boxes } if Some(doc) == open_id => {
                let here = self.position().0;
                let Some(search) = self.search.as_mut().filter(|s| s.generation == generation) else { return Task::none() };
                let first_near = search.current.is_none() && page >= here;
                search.hits.extend(boxes.into_iter().map(|r| (page, r, 0)));
                if first_near {
                    search.current = search.hits.iter().position(|h| h.0 >= here);
                    return self.show_hit();
                }
                if self.paged().is_some_and(|p| p.drawn.contains_key(&page)) {
                    self.repaint(page);
                }
            }
            Done::Searched { doc, generation } if Some(doc) == open_id => {
                if let Some(search) = self.search.as_mut().filter(|s| s.generation == generation) {
                    search.finished = true;
                    if search.current.is_none() && !search.hits.is_empty() {
                        search.current = Some(0);
                        return self.show_hit();
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn open_print_dialog(&mut self) -> Task<Message> {
        let Some(open) = &self.open else { return Task::none() };
        if open.kind != Kind::Pdf {
            self.toast("Only PDF files can be printed from here.");
            return Task::none();
        }
        let total = match &open.body {
            Body::Paged(p) => p.sizes.len(),
            Body::Book { .. } => 0,
        };
        let (page, _) = self.position();
        self.print_dialog = Some(PrintDialogState::open(page, total));
        Task::none()
    }

    fn submit_print_dialog(&mut self) -> Task<Message> {
        let Some(open) = &self.open else { return Task::none() };
        let Some(dlg) = &mut self.print_dialog else { return Task::none() };
        match print::submit_print(dlg, &open.path) {
            Ok(()) => {
                self.print_dialog = None;
                self.toast("Sent to the printer");
            }
            Err(e) => {
                dlg.error = Some(e);
            }
        }
        Task::none()
    }

    fn key_pressed(&mut self, key: keyboard::Key, modifiers: keyboard::Modifiers) -> Task<Message> {
        use keyboard::key::Named;
        if self.password.is_some() {
            return Task::none();
        }
        if self.print_dialog.is_some() {
            if matches!(key.as_ref(), keyboard::Key::Named(Named::Escape)) {
                self.print_dialog = None;
            }
            return Task::none();
        }
        let ctrl = modifiers.command();
        let view_h = self.viewport().height;
        let book = matches!(self.open.as_ref().map(|o| &o.body), Some(Body::Book { .. }));
        match key.as_ref() {
            keyboard::Key::Character(c) if ctrl => match c.to_lowercase().as_str() {
                "o" => return self.update(Message::OpenDialog),
                "f" => return self.update(Message::ShowSearch),
                "c" => return self.update(Message::Copy),
                "h" => return self.update(Message::HighlightSelection),
                "p" => return self.update(Message::Print),
                "d" => return self.update(Message::ToggleBookmark),
                "r" => return self.update(Message::Rotate),
                "=" | "+" => return self.update(Message::ZoomStep(1)),
                "-" => return self.update(Message::ZoomStep(-1)),
                "0" => return self.update(Message::ZoomStep(0)),
                "g" => return Task::batch([text_input::focus(page_box_id()), text_input::select_all(page_box_id())]),
                _ => {}
            },
            keyboard::Key::Named(Named::Escape) => {
                if self.search.is_some() {
                    return self.update(Message::HideSearch);
                }
                if let Some(sel) = self.selection.take() {
                    self.repaint(sel.page);
                }
            }
            keyboard::Key::Named(Named::F9) => return self.update(Message::ToggleSidebar),
            keyboard::Key::Named(Named::F3) => return self.update(Message::SearchStep(if modifiers.shift() { -1 } else { 1 })),
            keyboard::Key::Named(Named::ArrowLeft) if !ctrl => return self.update(Message::Step(-1)),
            keyboard::Key::Named(Named::ArrowRight) if !ctrl => return self.update(Message::Step(1)),
            keyboard::Key::Named(Named::Home) if ctrl || !book => return self.scroll_to_page(0, 0.0),
            keyboard::Key::Named(Named::End) if ctrl || !book => {
                let last = match self.open.as_ref().map(|o| &o.body) {
                    Some(Body::Paged(p)) => p.sizes.len().saturating_sub(1),
                    Some(Body::Book { book, .. }) => book.chapters.len().saturating_sub(1),
                    None => 0,
                };
                return self.scroll_to_page(last, 0.0);
            }
            keyboard::Key::Named(Named::ArrowDown) => return scrollable::scroll_by(pages_id(), scrollable::AbsoluteOffset { x: 0.0, y: 60.0 }),
            keyboard::Key::Named(Named::ArrowUp) => return scrollable::scroll_by(pages_id(), scrollable::AbsoluteOffset { x: 0.0, y: -60.0 }),
            keyboard::Key::Named(Named::PageDown | Named::Space) => {
                let by = if modifiers.shift() { -1.0 } else { 1.0 };
                return scrollable::scroll_by(pages_id(), scrollable::AbsoluteOffset { x: 0.0, y: by * view_h * 0.9 });
            }
            keyboard::Key::Named(Named::PageUp) => {
                return scrollable::scroll_by(pages_id(), scrollable::AbsoluteOffset { x: 0.0, y: -view_h * 0.9 })
            }
            _ => {}
        }
        Task::none()
    }

    // --- View ----------------------------------------------------------------------------------

    fn title(&self) -> String {
        match &self.open {
            Some(open) => format!("{} — Forseti", open.title),
            None => "Forseti — Documents".into(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let look = iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let tick = if self.toast.is_some() {
            iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        let close = window::close_requests().map(|_| Message::WindowClose);
        let events = event::listen_with(|ev, status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::Released),
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Window(window::Event::FileDropped(path)) => Some(Message::FileDropped(path)),
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                let named = matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape));
                (status == event::Status::Ignored || named || modifiers.command()).then_some(Message::Key(key, modifiers))
            }
            _ => None,
        });
        Subscription::batch([Subscription::run(result_stream), look, tick, close, events])
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let subtitle = self.open.as_ref().map(|o| o.title.clone());
        let header = title_bar(
            look,
            Icon::Document,
            "Forseti",
            subtitle.as_deref(),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let body: Element<'_, Message> = if let Some(prompt) = &self.password {
            self.password_view(prompt)
        } else if let Some(open) = &self.open {
            let pages = match &open.body {
                Body::Paged(paged) => self.pages_view(paged),
                Body::Book { book, chapter } => self.book_view(book, *chapter),
            };
            // The search bar and the sidebar keep their places in the widget tree even when
            // hidden: moving the page view in the tree would give it new state, scrolled to the top.
            let search: Element<'_, Message> = match &self.search {
                Some(search) => self.search_bar(search),
                None => Space::new(Length::Fill, 0).into(),
            };
            let side: Element<'_, Message> = if self.sidebar { self.sidebar_view(open) } else { Space::new(0, Length::Fill).into() };
            let content = row![side, container(pages).width(Length::Fill).height(Length::Fill)]
                .spacing(if self.sidebar { 8 } else { 0 })
                .height(Length::Fill);
            column![self.toolbar(open), search, content].spacing(6).height(Length::Fill).into()
        } else {
            self.welcome()
        };

        let main = column![
            header,
            container(body).padding(Padding { top: 0.0, right: 8.0, bottom: 8.0, left: 8.0 }).width(Length::Fill).height(Length::Fill),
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

        let mut layers = stack![main, grip];
        if self.selection.is_some() && !self.selecting && self.paged().is_some_and(|p| !p.comic) && !self.selected_text().is_empty() {
            layers = layers.push(self.selection_bar());
        }
        if let Some(dlg) = &self.print_dialog {
            layers = layers.push(self.print_modal(dlg));
        }
        if let Some((message, _)) = &self.toast {
            let l = look.clone();
            layers = layers.push(
                container(container(text(message.clone()).size(look.sz(13.0)).color(look.text)).padding([8, 16]).style(move |_| l.glass_osd(12.0)))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::End)
                    .padding(28),
            );
        }
        let frame = look.clone();
        container(layers).width(Length::Fill).height(Length::Fill).style(move |_| frame.window_frame(16.0)).into()
    }

    fn tool<'a>(&'a self, glyph: Icon, tip: &'a str, message: Option<Message>, active: bool) -> Element<'a, Message> {
        let look = self.look.clone();
        let color = if active { self.look.accent } else { self.look.text };
        let b = button(icon(glyph, 16.0, color)).padding([6, 8]).style(move |_, s| look.ghost_button(active, s)).on_press_maybe(message);
        tooltip(b, container(text(tip).size(self.look.sz(11.5)).color(self.look.text)).padding([4, 8]).style({
            let l = self.look.clone();
            move |_| l.glass_osd(8.0)
        }), tooltip::Position::Bottom)
        .into()
    }

    fn toolbar<'a>(&'a self, open: &'a Open) -> Element<'a, Message> {
        let look = &self.look;
        let paged = matches!(open.body, Body::Paged(_));
        let comic = matches!(&open.body, Body::Paged(p) if p.comic);
        let (page, _) = self.position();
        let total = match &open.body {
            Body::Paged(p) => p.sizes.len(),
            Body::Book { book, .. } => book.chapters.len(),
        };
        let label = match &open.body {
            Body::Paged(p) => p.labels.get(page).cloned().flatten().filter(|l| *l != (page + 1).to_string()),
            Body::Book { .. } => None,
        };
        let box_look = look.clone();
        let page_box = text_input("", &self.page_box)
            .id(page_box_id())
            .on_input(Message::PageBox)
            .on_submit(Message::PageBoxSubmit)
            .width(52)
            .size(look.sz(13.0))
            .padding([4, 8])
            .style(move |_, s| box_look.input_style(s));
        let of = match label {
            Some(l) => format!("({l})  of {total}"),
            None => format!("of {total}"),
        };
        let zoom_label = match self.zoom {
            Zoom::Percent(p) => format!("{:.0} %", p * 100.0),
            _ => "100 %".to_string(),
        };
        let bookmarked = open.bookmarks.contains(&page);
        let chip = |label: String, zoom: Zoom, active: bool| {
            let l = look.clone();
            button(text(label).size(look.sz(12.0)))
                .padding([5, 10])
                .style(move |_, s| l.glass_button(active, s))
                .on_press(Message::ZoomTo(zoom))
        };
        let divider = || container(Space::new(1, 20)).style({
            let l = look.clone();
            move |_| container::Style { background: Some(Background::Color(with_alpha(l.text, 0.12))), ..Default::default() }
        });
        let mut bar = Row::new().spacing(4).align_y(Alignment::Center);
        bar = bar.push(self.tool(Icon::Sidebar, "Sidebar (F9)", Some(Message::ToggleSidebar), self.sidebar));
        bar = bar.push(self.tool(Icon::Folder, "Open (Ctrl+O)", Some(Message::OpenDialog), false));
        bar = bar.push(divider());
        bar = bar.push(self.tool(Icon::Back, if paged { "Previous page" } else { "Previous chapter" }, Some(Message::Step(-1)), false));
        bar = bar.push(page_box);
        bar = bar.push(text(of).size(look.sz(12.5)).color(look.dim));
        bar = bar.push(self.tool(Icon::Forward, if paged { "Next page" } else { "Next chapter" }, Some(Message::Step(1)), false));
        bar = bar.push(divider());
        bar = bar.push(self.tool(Icon::ZoomOut, "Smaller (Ctrl+-)", Some(Message::ZoomStep(-1)), false));
        if paged {
            bar = bar.push(chip("Width".into(), Zoom::FitWidth, self.zoom == Zoom::FitWidth));
            bar = bar.push(chip("Page".into(), Zoom::FitPage, self.zoom == Zoom::FitPage));
        }
        let percent = matches!(self.zoom, Zoom::Percent(_)) || !paged;
        bar = bar.push(chip(if percent { zoom_label } else { "100 %".into() }, Zoom::Percent(1.0), percent && paged));
        bar = bar.push(self.tool(Icon::ZoomIn, "Larger (Ctrl+=)", Some(Message::ZoomStep(1)), false));
        if paged {
            bar = bar.push(divider());
            bar = bar.push(self.tool(Icon::TwoPages, "Two pages side by side", Some(Message::ToggleFacing), self.facing));
            if self.facing {
                let l = look.clone();
                let active = self.cover_first;
                bar = bar.push(
                    button(text("Cover").size(look.sz(12.0)))
                        .padding([5, 10])
                        .style(move |_, s| l.glass_button(active, s))
                        .on_press(Message::ToggleCoverFirst),
                );
            }
            bar = bar.push(self.tool(Icon::Rotate, "Turn (Ctrl+R)", Some(Message::Rotate), self.degrees != 0));
            bar = bar.push(self.tool(Icon::Moon, "Dark paper", Some(Message::ToggleDark), self.state.dark_paper));
        }
        bar = bar.push(Space::with_width(Length::Fill));
        bar = bar.push(self.tool(
            if bookmarked { Icon::BookmarkFilled } else { Icon::Bookmark },
            "Bookmark this page (Ctrl+D)",
            Some(Message::ToggleBookmark),
            bookmarked,
        ));
        if !comic {
            bar = bar.push(self.tool(Icon::Search, "Find (Ctrl+F)", Some(Message::ShowSearch), self.search.is_some()));
        }
        if open.kind == Kind::Pdf {
            bar = bar.push(self.tool(Icon::Printer, "Print (Ctrl+P)", Some(Message::Print), false));
        }
        let l = look.clone();
        container(bar).padding([4, 8]).width(Length::Fill).style(move |_| l.glass_card(12.0, 0.55)).into()
    }

    fn search_bar<'a>(&'a self, search: &'a Search) -> Element<'a, Message> {
        let look = &self.look;
        let l = look.clone();
        let input = text_input("Find in the document", &search.query)
            .id(search_id())
            .on_input(Message::SearchChanged)
            .on_submit(Message::SearchStep(1))
            .size(look.sz(13.0))
            .padding([5, 10])
            .width(Length::FillPortion(3))
            .style(move |_, s| l.input_style(s));
        let count = if search.query.trim().chars().count() < 2 && self.paged().is_some() {
            String::new()
        } else if search.hits.is_empty() {
            if search.finished { "Not found".into() } else { "Searching…".into() }
        } else {
            let at = search.current.map(|i| i + 1).unwrap_or(0);
            let more = if search.finished { "" } else { "+" };
            format!("{at} of {}{more}", search.hits.len())
        };
        let l = look.clone();
        container(
            row![
                icon(Icon::Search, 15.0, look.dim),
                input,
                text(count).size(look.sz(12.0)).color(look.dim).width(Length::FillPortion(1)),
                self.tool(Icon::Back, "Previous (Shift+F3)", Some(Message::SearchStep(-1)), false),
                self.tool(Icon::Forward, "Next (Enter)", Some(Message::SearchStep(1)), false),
                self.tool(Icon::Close, "Close (Esc)", Some(Message::HideSearch), false),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 10])
        .style(move |_| l.glass_card(12.0, 0.55))
        .into()
    }

    fn pages_view<'a>(&'a self, paged: &'a Paged) -> Element<'a, Message> {
        let look = &self.look;
        let s = self.scale();
        let (tops, total) = self.row_tops();
        let view = self.viewport();
        let (from, to) = (self.offset.y - view.height * 1.5, self.offset.y + view.height * 2.5);
        let content_w = self.content_width();
        let dark = self.state.dark_paper;
        let paper = if dark { Color::from_rgb8(0x24, 0x29, 0x33) } else { Color::WHITE };
        let mut list = Column::new().width(content_w);
        let mut y = 0.0;
        for (r, row_pages) in self.rows().into_iter().enumerate() {
            let top = tops[r];
            let h = row_pages.iter().map(|&p| self.page_height(p)).fold(0.0, f32::max);
            if top + h < from || top > to {
                continue;
            }
            // Space for the rows above that are not built.
            if top - y > 0.5 {
                list = list.push(Space::with_height(top - y));
            }
            let mut line = Row::new().spacing(GAP).align_y(Alignment::Start);
            for page in row_pages {
                let (pw, ph) = self.shown_size(page);
                let (dw, dh) = ((pw * s).round(), (ph * s).round());
                let picture: Element<'_, Message> = match paged.drawn.get(&page) {
                    Some(d) => image(d.shown.clone()).width(dw).height(dh).filter_method(image::FilterMethod::Linear).into(),
                    None => container(text(format!("{}", page + 1)).size(look.sz(13.0)).color(with_alpha(look.dim, 0.6)))
                        .width(dw)
                        .height(dh)
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .into(),
                };
                let rim = look.glass_rim(0.18);
                let framed = container(picture).style(move |_| container::Style {
                    background: Some(Background::Color(paper)),
                    border: Border { color: rim, width: 1.0, radius: 2.0.into() },
                    shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.35), offset: iced::Vector::new(0.0, 3.0), blur_radius: 12.0 },
                    ..Default::default()
                });
                let interaction = if paged.comic { mouse::Interaction::Idle } else { mouse::Interaction::Text };
                line = line.push(
                    mouse_area(framed)
                        .on_move(move |at| Message::Hover(page, at))
                        .on_press(Message::PagePress(page))
                        .interaction(interaction),
                );
            }
            list = list.push(container(line).width(content_w).align_x(Alignment::Center));
            y = top + h;
        }
        if total - y > 0.5 {
            list = list.push(Space::with_height(total - y));
        }
        let l = look.clone();
        scrollable(list)
            .id(pages_id())
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::new().width(8).scroller_width(6),
                horizontal: scrollable::Scrollbar::new().width(8).scroller_width(6),
            })
            .on_scroll(Message::Scrolled)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_, s| l.scrollable_style(s))
            .into()
    }

    fn book_view<'a>(&'a self, book: &'a Book, chapter: usize) -> Element<'a, Message> {
        let look = &self.look;
        let size = 16.0 * look.text_scale * match self.zoom {
            Zoom::Percent(p) => p,
            _ => 1.0,
        };
        let query = self.search.as_ref().map(|s| s.query.trim().to_string()).filter(|q| !q.is_empty());
        let current_block = self
            .search
            .as_ref()
            .and_then(|s| s.current.and_then(|i| s.hits.get(i)))
            .filter(|h| h.0 == chapter)
            .map(|h| h.2);
        let mut col = Column::new().spacing(size * 0.75).padding([MARGIN, MARGIN]).max_width(760.0 * size / 16.0);
        let Some(ch) = book.chapters.get(chapter) else { return Space::new(Length::Fill, Length::Fill).into() };
        for (i, block) in ch.blocks.iter().enumerate() {
            let mark = query.as_deref().filter(|q| book::matches(&book::block_text(block), q));
            let strong = current_block == Some(i);
            col = col.push(self.block_view(block, size, mark, strong));
        }
        let l = look.clone();
        let nav_button = |label: &'a str, glyph: Icon, before: bool, target: Option<usize>| {
            let l = l.clone();
            let glyph = icon(glyph, 14.0, look.accent);
            let label = text(label).size(look.sz(13.0));
            let inner = if before { row![glyph, label] } else { row![label, glyph] };
            button(inner.spacing(8).align_y(Alignment::Center))
                .padding([8, 16])
                .style(move |_, s| l.glass_button(false, s))
                .on_press_maybe(target.map(Message::GoTo))
        };
        let prev = chapter.checked_sub(1);
        let next = (chapter + 1 < book.chapters.len()).then_some(chapter + 1);
        if book.chapters.len() > 1 {
            col = col.push(
                row![nav_button("Previous", Icon::Back, true, prev), Space::with_width(Length::Fill), nav_button("Next", Icon::Forward, false, next)]
                    .align_y(Alignment::Center),
            );
        }
        let l = look.clone();
        let paper = look.clone();
        scrollable(container(container(col).style(move |_| container::Style {
            background: Some(Background::Color(with_alpha(paper.panel, 0.55))),
            border: Border { color: paper.glass_rim(0.1), width: 1.0, radius: 14.0.into() },
            ..Default::default()
        }))
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .padding([8, 0]))
        .id(pages_id())
        .on_scroll(Message::Scrolled)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_, s| l.scrollable_style(s))
        .into()
    }

    fn spans<'a>(&self, spans: &[MdSpan], size: f32, color: Color, mark: Option<&str>, strong: bool, base: Font) -> Element<'a, Message> {
        let look = &self.look;
        let highlight = if strong { Color::from_rgba8(0xd0, 0x87, 0x70, 0.55) } else { Color::from_rgba8(0xeb, 0xcb, 0x8b, 0.35) };
        let mut out: Vec<iced::widget::text::Span<'a, Message>> = Vec::new();
        for s in spans {
            let (t, font, col, bg): (&str, Font, Color, Option<Color>) = match s {
                MdSpan::Text(t) => (t, base, color, None),
                MdSpan::Bold(t) => (t, Font { weight: iced::font::Weight::Bold, ..Font::DEFAULT }, color, None),
                MdSpan::Italic(t) => (t, Font { style: iced::font::Style::Italic, ..Font::DEFAULT }, color, None),
                MdSpan::Code(t) => (t, Font::MONOSPACE, color, Some(with_alpha(look.raised, 0.9))),
                MdSpan::Link { text, .. } => (text, Font::DEFAULT, look.accent, None),
            };
            for (piece, hit) in split_matches(t, mark) {
                let mut sp = span(piece).font(font).size(size).color(col);
                if hit {
                    sp = sp.background(highlight);
                } else if let Some(bg) = bg {
                    sp = sp.background(bg);
                }
                out.push(sp);
            }
        }
        rich_text(out).width(Length::Fill).into()
    }

    fn block_view<'a>(&self, block: &Block, size: f32, mark: Option<&str>, strong: bool) -> Element<'a, Message> {
        let look = &self.look;
        match block {
            Block::Heading(level, spans) => {
                let scale = match level {
                    1 => 1.7,
                    2 => 1.4,
                    3 => 1.2,
                    _ => 1.05,
                };
                let bold: Vec<MdSpan> = spans
                    .iter()
                    .map(|s| match s {
                        MdSpan::Text(t) | MdSpan::Italic(t) => MdSpan::Bold(t.clone()),
                        other => other.clone(),
                    })
                    .collect();
                container(self.spans(&bold, size * scale, look.text, mark, strong, Font::DEFAULT)).padding(Padding { top: size * 0.5, ..Padding::ZERO }).into()
            }
            Block::Paragraph(spans) => self.spans(spans, size, look.text, mark, strong, Font::DEFAULT),
            Block::Bullet { depth, spans, .. } => row![
                Space::with_width(*depth as f32 * size * 1.2),
                text("•").size(size).color(look.accent),
                self.spans(spans, size, look.text, mark, strong, Font::DEFAULT)
            ]
            .spacing(size * 0.5)
            .into(),
            Block::Numbered(n, spans) => row![text(format!("{n}.")).size(size).color(look.accent), self.spans(spans, size, look.text, mark, strong, Font::DEFAULT)]
                .spacing(size * 0.5)
                .into(),
            Block::Quote(spans) => {
                // No bar of Length::Fill height here: inside the scrolled column that is infinite.
                let l = look.clone();
                container(self.spans(spans, size, look.dim, mark, strong, Font::DEFAULT))
                    .padding(Padding { top: size * 0.5, bottom: size * 0.5, left: size, right: size * 0.5 })
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(with_alpha(l.accent, 0.08))),
                        border: Border { color: with_alpha(l.accent, 0.45), width: 1.0, radius: 8.0.into() },
                        ..Default::default()
                    })
                    .into()
            }
            Block::Code(code) => {
                let l = look.clone();
                container(self.spans(&[MdSpan::Text(code.clone())], size * 0.88, look.text, mark, strong, Font::MONOSPACE))
                    .padding(size * 0.75)
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(with_alpha(l.raised, 0.85))),
                        border: Border { radius: 8.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .into()
            }
            Block::Rule => horizontal_rule(1).into(),
            Block::Blank => Space::with_height(2).into(),
        }
    }

    fn sidebar_view<'a>(&'a self, open: &'a Open) -> Element<'a, Message> {
        let look = &self.look;
        let paged = match &open.body {
            Body::Paged(p) => Some(p),
            Body::Book { .. } => None,
        };
        let tab = |label: &'a str, which: SideTab| {
            let l = look.clone();
            let active = self.side_tab == which;
            button(text(label).size(look.sz(11.5)).width(Length::Fill).align_x(Alignment::Center))
                .width(Length::Fill)
                .padding([5, 2])
                .style(move |_, s| l.glass_button(active, s))
                .on_press(Message::SideTab(which))
        };
        let mut tabs = Row::new().spacing(4);
        if paged.is_some() {
            tabs = tabs.push(tab("Pages", SideTab::Thumbs));
        }
        tabs = tabs.push(tab("Contents", SideTab::Contents)).push(tab("Bookmarks", SideTab::Bookmarks));
        if paged.is_some_and(|p| !p.comic) {
            tabs = tabs.push(tab("Notes", SideTab::Annotations));
        }
        let side_tab = if paged.is_none() && (self.side_tab == SideTab::Thumbs || self.side_tab == SideTab::Annotations) {
            SideTab::Contents
        } else {
            self.side_tab
        };
        let (current, _) = self.position();
        let content: Element<'_, Message> = match side_tab {
            SideTab::Thumbs => {
                let paged = paged.expect("pages");
                let mut col = Column::new().spacing(0).align_x(Alignment::Center).width(Length::Fill);
                for (page, (w, h)) in paged.sizes.iter().enumerate() {
                    let th = (THUMB_W * h / w.max(1.0)).round();
                    let picture: Element<'_, Message> = match paged.thumbs.get(&page) {
                        Some(handle) => image(handle.clone()).width(THUMB_W).height(th).into(),
                        None => Space::new(THUMB_W, th).into(),
                    };
                    let active = page == current;
                    let l = look.clone();
                    let rim = if active { look.accent } else { look.glass_rim(0.15) };
                    let thumb_paper = if self.state.dark_paper { Color::from_rgb8(0x24, 0x29, 0x33) } else { Color::WHITE };
                    let framed = container(picture).style(move |_| container::Style {
                        background: Some(Background::Color(thumb_paper)),
                        border: Border { color: rim, width: if active { 2.0 } else { 1.0 }, radius: 2.0.into() },
                        ..Default::default()
                    });
                    let label = paged.labels.get(page).cloned().flatten().unwrap_or_else(|| (page + 1).to_string());
                    col = col.push(
                        button(column![framed, text(label).size(look.sz(11.0)).color(if active { look.accent } else { look.dim })].spacing(4).align_x(Alignment::Center))
                            .padding([5, 6])
                            .style(move |_, s| l.ghost_button(false, s))
                            .on_press(Message::GoTo(page)),
                    );
                }
                let l = look.clone();
                scrollable(col)
                    .id(thumbs_id())
                    .on_scroll(Message::ThumbsScrolled)
                    .height(Length::Fill)
                    .style(move |_, s| l.scrollable_style(s))
                    .into()
            }
            SideTab::Contents => {
                let entries: Vec<Entry> = match &open.body {
                    Body::Paged(p) => p.outline.clone(),
                    Body::Book { book, .. } => book.outline(),
                };
                if entries.is_empty() {
                    text("This document has no contents list.").size(look.sz(12.5)).color(look.dim).into()
                } else {
                    let mut col = Column::new().spacing(1);
                    // Within a single chapter (a Markdown file) there is no "current" heading to show.
                    let by_page = paged.is_some() || entries.iter().any(|e| e.page > 0);
                    let here = if by_page { entries.iter().rposition(|e| e.page <= current) } else { None };
                    for (i, entry) in entries.into_iter().enumerate() {
                        let l = look.clone();
                        let active = Some(i) == here;
                        let page_label = if paged.is_some() { (entry.page + 1).to_string() } else { String::new() };
                        col = col.push(
                            button(
                                row![
                                    Space::with_width(entry.depth as f32 * 12.0),
                                    text(entry.title.clone()).size(look.sz(12.5)).color(if active { look.accent } else { look.text }).width(Length::Fill),
                                    text(page_label).size(look.sz(11.0)).color(look.dim),
                                ]
                                .spacing(6),
                            )
                            .width(Length::Fill)
                            .padding([5, 8])
                            .style(move |_, s| l.ghost_button(active, s))
                            .on_press(Message::GoToEntry(entry)),
                        );
                    }
                    let l = look.clone();
                    scrollable(col).height(Length::Fill).style(move |_, s| l.scrollable_style(s)).into()
                }
            }
            SideTab::Bookmarks => {
                let mut col = Column::new().spacing(2);
                let here_marked = open.bookmarks.contains(&current);
                let l = look.clone();
                col = col.push(
                    button(
                        row![
                            icon(if here_marked { Icon::BookmarkFilled } else { Icon::Bookmark }, 14.0, look.accent),
                            text(if here_marked { "Remove this page's bookmark" } else { "Bookmark this page" }).size(look.sz(12.5)),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([6, 8])
                    .style(move |_, s| l.glass_button(false, s))
                    .on_press(Message::ToggleBookmark),
                );
                if open.bookmarks.is_empty() {
                    col = col.push(text("No bookmarks yet.").size(look.sz(12.5)).color(look.dim));
                }
                for &page in &open.bookmarks {
                    let l = look.clone();
                    let name = match &open.body {
                        Body::Paged(p) => {
                            let label = p.labels.get(page).cloned().flatten().unwrap_or_else(|| (page + 1).to_string());
                            let section = p.outline.iter().rev().find(|e| e.page <= page).map(|e| format!(" — {}", e.title)).unwrap_or_default();
                            format!("Page {label}{section}")
                        }
                        Body::Book { book, .. } => book.chapters.get(page).map(|c| c.title.clone()).unwrap_or_default(),
                    };
                    col = col.push(
                        button(text(name).size(look.sz(12.5)).color(look.text))
                            .width(Length::Fill)
                            .padding([5, 8])
                            .style(move |_, s| l.ghost_button(page == current, s))
                            .on_press(Message::GoTo(page)),
                    );
                }
                let l = look.clone();
                scrollable(col).height(Length::Fill).style(move |_, s| l.scrollable_style(s)).into()
            }
            SideTab::Annotations => {
                let mut col = Column::new().spacing(8);
                let mut swatches = Row::new().spacing(6).align_y(Alignment::Center);
                swatches = swatches.push(text("Colour").size(look.sz(11.5)).color(look.dim));
                for c in HighlightColor::ALL {
                    let [r, g, b] = c.rgb8();
                    let active = self.highlight_color == c;
                    let rim = if active { look.text } else { look.glass_rim(0.3) };
                    swatches = swatches.push(
                        button(Space::new(14, 14))
                            .padding(0)
                            .style(move |_, _| button::Style {
                                background: Some(Background::Color(Color::from_rgb8(r, g, b))),
                                border: Border { color: rim, width: if active { 2.0 } else { 1.0 }, radius: 7.0.into() },
                                ..Default::default()
                            })
                            .on_press(Message::SetHighlightColor(c)),
                    );
                }
                col = col.push(swatches);
                let l_in = look.clone();
                let l_btn = look.clone();
                col = col.push(
                    text_input("Write a note for this page…", &self.note_draft)
                        .on_input(Message::NoteDraftChanged)
                        .on_submit(Message::AddPageNote)
                        .size(look.sz(12.0))
                        .padding([6, 8])
                        .style(move |_, s| l_in.input_style(s)),
                );
                col = col.push(
                    button(
                        row![
                            icon(Icon::Pencil, 13.0, look.accent),
                            text(format!("Add note on page {}", current + 1)).size(look.sz(12.0)),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([6, 8])
                    .style(move |_, s| l_btn.glass_button(false, s))
                    .on_press(Message::AddPageNote),
                );
                if open.annotations.is_empty() {
                    col = col.push(text("Select text and press Ctrl+H to highlight, or add a note above.").size(look.sz(12.0)).color(look.dim));
                }
                let mut sorted: Vec<&Annotation> = open.annotations.iter().collect();
                sorted.sort_by_key(|a| (a.page, a.id));
                for ann in sorted {
                    let [r, g, b] = ann.color.rgb8();
                    let dot = container(Space::new(8, 8)).style(move |_| container::Style {
                        background: Some(Background::Color(Color::from_rgb8(r, g, b))),
                        border: Border { radius: 4.0.into(), ..Default::default() },
                        ..Default::default()
                    });
                    let summary = if !ann.note.is_empty() { ann.note.clone() } else { ann.excerpt.clone() };
                    let p_label = format!("p. {}", ann.page + 1);
                    let l_go = look.clone();
                    let l_del = look.clone();
                    let card_look = look.clone();
                    let ann_id = ann.id;
                    let ann_page = ann.page;
                    let card = row![
                        button(
                            column![
                                row![dot, text(p_label).size(look.sz(11.0)).color(look.dim)].spacing(6).align_y(Alignment::Center),
                                text(summary).size(look.sz(12.0)).color(look.text),
                            ]
                            .spacing(3),
                        )
                        .width(Length::Fill)
                        .padding([4, 6])
                        .style(move |_, s| l_go.ghost_button(ann_page == current, s))
                        .on_press(Message::GoTo(ann_page)),
                        button(icon(Icon::Trash, 13.0, look.dim))
                            .padding([4, 6])
                            .style(move |_, s| l_del.ghost_button(false, s))
                            .on_press(Message::DeleteAnnotation(ann_id)),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center);
                    col = col.push(container(card).padding(2).style(move |_| card_look.glass_card(8.0, 0.35)));
                }
                let l = look.clone();
                scrollable(col).height(Length::Fill).style(move |_, s| l.scrollable_style(s)).into()
            }
        };
        let l = look.clone();
        container(column![tabs, content].spacing(8))
            .width(SIDEBAR_W)
            .height(Length::Fill)
            .padding(8)
            .style(move |_| l.glass_card(12.0, 0.5))
            .into()
    }

    fn password_view<'a>(&'a self, prompt: &'a PasswordPrompt) -> Element<'a, Message> {
        let look = &self.look;
        let l = look.clone();
        let input = text_input("Password", &prompt.text)
            .id(password_id())
            .secure(true)
            .on_input(Message::PasswordChanged)
            .on_submit(Message::PasswordSubmit)
            .padding([8, 12])
            .size(look.sz(14.0))
            .style(move |_, s| l.input_style(s));
        let l = look.clone();
        let name = prompt.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut col = column![
            icon(Icon::Document, 36.0, look.accent),
            text(name).size(look.sz(16.0)).color(look.text),
            text("This document is protected with a password.").size(look.sz(13.0)).color(look.dim),
            input,
        ]
        .spacing(12)
        .align_x(Alignment::Center)
        .width(340);
        if prompt.wrong {
            col = col.push(text("That password is not right.").size(look.sz(12.5)).color(look.danger));
        }
        let l2 = l.clone();
        col = col.push(button(text("Open").size(look.sz(13.0))).padding([7, 22]).style(move |_, s| l2.primary_button(s)).on_press(Message::PasswordSubmit));
        container(container(col).padding(28).style(move |_| l.glass_card(16.0, 0.6)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
    }

    fn welcome(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l = look.clone();
        let mut col = column![
            icon(Icon::Document, 52.0, look.accent),
            text("Forseti").size(look.sz(24.0)).color(look.text),
            text("PDF files, comic books (.cbz, .cbr), EPUB books and Markdown files.").size(look.sz(13.5)).color(look.dim),
        ]
        .spacing(12)
        .align_x(Alignment::Center);
        if let Some(path) = &self.loading {
            col = col.push(text(format!("Opening {}…", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())).size(look.sz(13.0)).color(look.dim));
        } else {
            col = col.push(
                button(row![icon(Icon::Folder, 15.0, look.accent_ink), text("Open a document").size(look.sz(13.5))].spacing(8).align_y(Alignment::Center))
                    .padding([9, 20])
                    .style(move |_, s| l.primary_button(s))
                    .on_press(Message::OpenDialog),
            );
            col = col.push(text("or drop a file here · Ctrl+O").size(look.sz(12.0)).color(with_alpha(look.dim, 0.8)));
        }
        if let Some(e) = &self.error {
            col = col.push(text(e.clone()).size(look.sz(13.0)).color(look.danger));
        }
        container(col).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center).into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        // Alternate a tiny alpha so tiny-skia redraws fully (as in the other apps).
        let alpha = if self.frame_parity { 0.0001 } else { 0.0 };
        iced::application::Appearance { background_color: Color::from_rgba(0.0, 0.0, 0.0, alpha), text_color: self.look.text }
    }

    fn selection_bar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut row_ui = Row::new().spacing(6).align_y(Alignment::Center);
        for c in HighlightColor::ALL {
            let [r, g, b] = c.rgb8();
            let active = self.highlight_color == c;
            let rim = if active { look.text } else { look.glass_rim(0.35) };
            row_ui = row_ui.push(
                button(Space::new(14, 14))
                    .padding(0)
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(Color::from_rgb8(r, g, b))),
                        border: Border { color: rim, width: if active { 2.0 } else { 1.0 }, radius: 7.0.into() },
                        ..Default::default()
                    })
                    .on_press(Message::SetHighlightColor(c)),
            );
        }
        let l_hi = look.clone();
        let l_cp = look.clone();
        row_ui = row_ui.push(
            button(text("Highlight (Ctrl+H)").size(look.sz(12.0)))
                .padding([5, 10])
                .style(move |_, s| l_hi.glass_button(true, s))
                .on_press(Message::HighlightSelection),
        );
        row_ui = row_ui.push(
            button(text("Copy (Ctrl+C)").size(look.sz(12.0)))
                .padding([5, 10])
                .style(move |_, s| l_cp.glass_button(false, s))
                .on_press(Message::Copy),
        );
        let l = look.clone();
        container(container(row_ui).padding([6, 12]).style(move |_| l.glass_osd(12.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::End)
            .padding(24)
            .into()
    }

    fn print_modal<'a>(&'a self, dlg: &'a PrintDialogState) -> Element<'a, Message> {
        let look = &self.look;
        let printer_name = dlg
            .selected_printer()
            .map(str::to_string)
            .unwrap_or_else(|| "System default printer".into());
        let l_pr = look.clone();
        let printer_btn = button(text(printer_name).size(look.sz(12.5)))
            .padding([6, 12])
            .style(move |_, s| l_pr.glass_button(false, s))
            .on_press_maybe((dlg.printers.len() > 1).then_some(Message::PrintCyclePrinter));

        let range_chip = |label: &'a str, mode: PageRangeMode| {
            let l = look.clone();
            let active = dlg.range_mode == mode;
            button(text(label).size(look.sz(12.0)))
                .padding([5, 10])
                .style(move |_, s| l.glass_button(active, s))
                .on_press(Message::PrintRangeMode(mode))
        };
        let mut range_row = row![
            range_chip("All", PageRangeMode::All),
            range_chip("Current", PageRangeMode::Current),
            range_chip("Pages", PageRangeMode::Custom),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if dlg.range_mode == PageRangeMode::Custom {
            let l_in = look.clone();
            range_row = range_row.push(
                text_input("e.g. 1-3, 5", &dlg.custom_range)
                    .on_input(Message::PrintCustomRange)
                    .on_submit(Message::PrintSubmit)
                    .width(140)
                    .size(look.sz(12.5))
                    .padding([5, 8])
                    .style(move |_, s| l_in.input_style(s)),
            );
        }

        let l_m = look.clone();
        let l_p = look.clone();
        let copies_row = row![
            button(text("−").size(look.sz(13.0)))
                .padding([4, 10])
                .style(move |_, s| l_m.glass_button(false, s))
                .on_press_maybe((dlg.copies > 1).then_some(Message::PrintCopies(-1))),
            text(format!("{}", dlg.copies)).size(look.sz(13.0)).color(look.text),
            button(text("+").size(look.sz(13.0)))
                .padding([4, 10])
                .style(move |_, s| l_p.glass_button(false, s))
                .on_press_maybe((dlg.copies < 99).then_some(Message::PrintCopies(1))),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut sides_row = Row::new().spacing(6).align_y(Alignment::Center);
        for mode in TwoSided::ALL {
            let l = look.clone();
            let active = dlg.two_sided == mode;
            sides_row = sides_row.push(
                button(text(mode.label()).size(look.sz(12.0)))
                    .padding([5, 10])
                    .style(move |_, s| l.glass_button(active, s))
                    .on_press(Message::PrintTwoSided(mode)),
            );
        }

        let mut orient_row = Row::new().spacing(6).align_y(Alignment::Center);
        for orient in PrintOrientation::ALL {
            let l = look.clone();
            let active = dlg.orientation == orient;
            orient_row = orient_row.push(
                button(text(orient.label()).size(look.sz(12.0)))
                    .padding([5, 10])
                    .style(move |_, s| l.glass_button(active, s))
                    .on_press(Message::PrintOrientation(orient)),
            );
        }

        let form_row = |label: &'a str, ctrl: Element<'a, Message>| {
            row![text(label).size(look.sz(12.5)).color(look.dim).width(110), ctrl]
                .spacing(10)
                .align_y(Alignment::Center)
        };
        let mut body = column![
            row![icon(Icon::Printer, 18.0, look.accent), text("Print Document").size(look.sz(16.0)).color(look.text)]
                .spacing(8)
                .align_y(Alignment::Center),
            horizontal_rule(1),
            form_row("Printer", printer_btn.into()),
            form_row("Pages", range_row.into()),
            form_row("Copies", copies_row.into()),
            form_row("Two-sided", sides_row.into()),
            form_row("Orientation", orient_row.into()),
        ]
        .spacing(10)
        .width(440);
        if let Some(err) = &dlg.error {
            body = body.push(text(err.clone()).size(look.sz(12.0)).color(look.danger));
        }
        let l_c = look.clone();
        let l_ok = look.clone();
        body = body.push(
            row![
                Space::with_width(Length::Fill),
                button(text("Cancel").size(look.sz(13.0)))
                    .padding([7, 16])
                    .style(move |_, s| l_c.glass_button(false, s))
                    .on_press(Message::PrintCancel),
                button(text("Print").size(look.sz(13.0)))
                    .padding([7, 20])
                    .style(move |_, s| l_ok.primary_button(s))
                    .on_press(Message::PrintSubmit),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        let l_card = look.clone();
        container(container(body).padding(22).style(move |_| l_card.glass_osd(16.0)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                ..Default::default()
            })
            .into()
    }
}

fn layout_rows(n: usize, facing: bool, cover_first: bool) -> Vec<Vec<usize>> {
    if !facing {
        return (0..n).map(|i| vec![i]).collect();
    }
    if cover_first && n > 1 {
        let mut out = vec![vec![0]];
        out.extend((1..n).step_by(2).map(|i| (i..(i + 2).min(n)).collect()));
        out
    } else {
        (0..n).step_by(2).map(|i| (i..(i + 2).min(n)).collect()).collect()
    }
}

fn row_of_page(page: usize, facing: bool, cover_first: bool) -> usize {
    if !facing {
        page
    } else if cover_first {
        if page == 0 { 0 } else { (page + 1) / 2 }
    } else {
        page / 2
    }
}

/// Reading-order stream selection between `from` and `to` on a page's word list.
fn stream_select(words: &[Word], from: Point, to: Point) -> Vec<Word> {
    if words.is_empty() {
        return Vec::new();
    }
    let area = Rect {
        x: from.x.min(to.x),
        y: from.y.min(to.y),
        w: (from.x - to.x).abs(),
        h: (from.y - to.y).abs(),
    };
    if area.w < 2.0 && area.h < 2.0 {
        return Vec::new();
    }
    let nearest = |pt: Point| -> Option<(usize, f32)> {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let dx = if pt.x < w.rect.x {
                    w.rect.x - pt.x
                } else if pt.x > w.rect.x + w.rect.w {
                    pt.x - (w.rect.x + w.rect.w)
                } else {
                    0.0
                };
                let dy = if pt.y < w.rect.y {
                    w.rect.y - pt.y
                } else if pt.y > w.rect.y + w.rect.h {
                    pt.y - (w.rect.y + w.rect.h)
                } else {
                    0.0
                };
                (i, dx * dx + dy * dy)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    };
    if let (Some((a, da)), Some((b, db))) = (nearest(from), nearest(to)) {
        if da <= 900.0 && db <= 900.0 {
            let (lo, hi) = (a.min(b), a.max(b));
            return words[lo..=hi].to_vec();
        }
    }
    words.iter().filter(|w| w.rect.intersects(&area)).cloned().collect()
}

/// Joins words into lines: a new line where the next word starts lower down.
fn join_words(words: &[Word]) -> String {
    let mut out = String::new();
    let mut last: Option<Rect> = None;
    for w in words {
        if let Some(prev) = last {
            let new_line = w.rect.y > prev.y + prev.h * 0.6 || w.rect.y + w.rect.h < prev.y;
            out.push(if new_line { '\n' } else { ' ' });
        }
        out.push_str(&w.text);
        last = Some(w.rect);
    }
    out
}

/// Splits `text` into pieces, marking those that match `query` (case ignored unless it has
/// capitals).
fn split_matches(text: &str, query: Option<&str>) -> Vec<(String, bool)> {
    let Some(q) = query.filter(|q| !q.is_empty()) else { return vec![(text.to_string(), false)] };
    let fold = !q.chars().any(char::is_uppercase);
    let (hay, needle) = if fold { (text.to_lowercase(), q.to_lowercase()) } else { (text.to_string(), q.to_string()) };
    // Lowercasing can change lengths outside ASCII: then do not mark.
    if hay.len() != text.len() {
        return vec![(text.to_string(), false)];
    }
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = hay[at..].find(&needle) {
        let start = at + found;
        let end = start + needle.len();
        if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            break;
        }
        if start > at {
            out.push((text[at..start].to_string(), false));
        }
        out.push((text[start..end].to_string(), true));
        at = end;
    }
    if at < text.len() {
        out.push((text[at..].to_string(), false));
    }
    out
}

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version") {
        println!("valkyrie-docs {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let file = args.iter().find(|a| !a.starts_with("--")).map(|a| {
        // `Open with` may pass a file:// address.
        match a.strip_prefix("file://") {
            Some(rest) => PathBuf::from(percent_decode(rest)),
            None => PathBuf::from(a),
        }
    });
    iced::application(Forseti::title, Forseti::update, Forseti::view)
        .subscription(Forseti::subscription)
        .theme(Forseti::theme)
        .style(Forseti::app_style)
        .antialiasing(true)
        .window(window::Settings {
            exit_on_close_request: false,
            size: Size::new(1000.0, 720.0),
            min_size: Some(Size::new(520.0, 360.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || Forseti::new(file))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_words_become_lines() {
        let w = |x: f32, y: f32, t: &str| Word { rect: Rect { x, y, w: 20.0, h: 10.0 }, text: t.into() };
        let words = vec![w(10.0, 10.0, "Hello"), w(35.0, 10.5, "there,"), w(10.0, 24.0, "reader.")];
        assert_eq!(join_words(&words), "Hello there,\nreader.");
    }

    #[test]
    fn matches_are_marked_in_running_text() {
        assert_eq!(
            split_matches("Odin and odin", Some("odin")),
            vec![("Odin".into(), true), (" and ".into(), false), ("odin".into(), true)]
        );
        assert_eq!(split_matches("Odin and odin", Some("Odin")), vec![("Odin".into(), true), (" and odin".into(), false)]);
        assert_eq!(split_matches("nothing", None), vec![("nothing".into(), false)]);
        assert_eq!(percent_decode("/home/a%20b/x.pdf"), "/home/a b/x.pdf");
    }

    #[test]
    fn facing_cover_mode_keeps_page_one_alone() {
        assert_eq!(layout_rows(5, true, true), vec![vec![0], vec![1, 2], vec![3, 4]]);
        assert_eq!(layout_rows(5, true, false), vec![vec![0, 1], vec![2, 3], vec![4]]);
        assert_eq!(row_of_page(0, true, true), 0);
        assert_eq!(row_of_page(1, true, true), 1);
        assert_eq!(row_of_page(2, true, true), 1);
        assert_eq!(row_of_page(3, true, true), 2);
    }

    #[test]
    fn stream_select_follows_reading_order_across_lines() {
        let w = |x: f32, y: f32, t: &str| Word { rect: Rect { x, y, w: 20.0, h: 10.0 }, text: t.into() };
        let words = vec![
            w(10.0, 10.0, "first"),
            w(40.0, 10.0, "second"),
            w(10.0, 30.0, "third"),
            w(40.0, 30.0, "fourth"),
        ];
        // Dragging from "second" on line 1 to "third" on line 2 selects in reading order
        // (excluding "first" and "fourth" even though a bounding box would touch all 4).
        let picked = stream_select(&words, Point::new(45.0, 15.0), Point::new(15.0, 35.0));
        let texts: Vec<&str> = picked.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["second", "third"]);
    }
}
