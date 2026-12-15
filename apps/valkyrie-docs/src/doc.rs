//! What the reader shows, whatever the file: pages (PDF, comic books) drawn on a worker thread
//! that owns the document, and the shared types for words, boxes and outline entries.

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::{comic::Comic, pdf::Pdf};

/// A box in points from the top left of a page as the file shows it (before the reader turns it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.x + other.w && other.x < self.x + self.w && self.y < other.y + other.h && other.y < self.y + self.h
    }

    /// The box on the page turned clockwise by `degrees`; `width` and `height` are the page's
    /// size before turning.
    pub fn turned(&self, degrees: u16, width: f32, height: f32) -> Rect {
        let Rect { x, y, w, h } = *self;
        match degrees % 360 {
            90 => Rect { x: height - y - h, y: x, w: h, h: w },
            180 => Rect { x: width - x - w, y: height - y - h, w, h },
            270 => Rect { x: y, y: width - x - w, w: h, h: w },
            _ => *self,
        }
    }

    /// The other way: a box on the turned page back on the page as the file shows it.
    pub fn unturned(&self, degrees: u16, width: f32, height: f32) -> Rect {
        match degrees % 360 {
            90 => self.turned(270, height, width),
            270 => self.turned(90, height, width),
            d => self.turned(d, width, height),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub rect: Rect,
    pub text: String,
}

/// An outline (table of contents) entry. `page` counts from 0 (a chapter in a book); `block`
/// is the heading's place in a book's chapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub page: usize,
    pub depth: usize,
    pub block: usize,
}

/// A paged document: a PDF or a comic book.
pub enum Source {
    Pdf(Pdf),
    Comic(Comic),
}

impl Source {
    pub fn pages(&self) -> usize {
        match self {
            Source::Pdf(p) => p.pages(),
            Source::Comic(c) => c.pages(),
        }
    }

    pub fn size(&self, page: usize) -> (f32, f32) {
        match self {
            Source::Pdf(p) => p.size(page),
            Source::Comic(c) => c.size(page),
        }
    }

    /// `scale` is pixels per point.
    pub fn render(&self, page: usize, scale: f32, degrees: u16) -> Option<(u32, u32, Vec<u8>)> {
        match self {
            Source::Pdf(p) => p.render(page, scale * 72.0, degrees),
            Source::Comic(c) => c.render(page, scale, degrees),
        }
    }

    pub fn words(&self, page: usize) -> Vec<Word> {
        match self {
            Source::Pdf(p) => p.words(page),
            Source::Comic(_) => Vec::new(),
        }
    }

    pub fn search(&self, page: usize, query: &str) -> Vec<Rect> {
        match self {
            Source::Pdf(p) => p.search(page, query),
            Source::Comic(_) => Vec::new(),
        }
    }
}

/// How a page is drawn; a picture is reused only for the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    /// Pixels per point × 1000.
    pub scale: u32,
    pub degrees: u16,
    pub recolor: bool,
}

pub enum Job {
    Render { page: usize, key: Key },
    Thumb { page: usize, recolor: bool },
    Words { page: usize },
    Search { query: String, generation: u64 },
}

pub enum Done {
    Rendered { doc: u64, page: usize, key: Key, width: u32, height: u32, pixels: Vec<u8> },
    Thumb { doc: u64, page: usize, recolor: bool, width: u32, height: u32, pixels: Vec<u8> },
    Words { doc: u64, page: usize, words: Vec<Word> },
    Found { doc: u64, generation: u64, page: usize, boxes: Vec<Rect> },
    Searched { doc: u64, generation: u64 },
}

/// The width of a thumbnail in the sidebar, in pixels.
pub const THUMB_W: f32 = 132.0;

/// Colours of the "dark paper" reading mode: paper and ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recolor {
    pub paper: [u8; 3],
    pub ink: [u8; 3],
}

/// Swaps light and dark: white paper becomes `paper`, black ink becomes `ink`, and colours keep
/// their hue roughly (by mixing in what is left of them).
pub fn recolor(pixels: &mut [u8], colors: Recolor) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let light = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        let grey = (r - g).abs().max((g - b).abs()).max((r - b).abs()) < 24.0;
        for c in 0..3 {
            let swapped = colors.paper[c] as f32 * light + colors.ink[c] as f32 * (1.0 - light);
            px[c] = if grey {
                swapped
            } else {
                // Coloured parts (links, pictures, charts) are dimmed, not turned inside out.
                (px[c] as f32 * 0.78 + colors.paper[c] as f32 * 0.22).min(255.0)
            } as u8;
        }
    }
}

/// The thread that owns the open document, and what it is asked for.
pub struct Worker {
    jobs: mpsc::Sender<Job>,
    /// Pages still worth drawing: scrolled past ones are skipped.
    pub wanted: Arc<Mutex<HashSet<(usize, Key)>>>,
    /// The search being done; older ones stop.
    pub search: Arc<AtomicU64>,
}

impl Worker {
    pub fn start(doc: u64, source: Source, recolors: Recolor, done: UnboundedSender<Done>) -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let wanted: Arc<Mutex<HashSet<(usize, Key)>>> = Arc::default();
        let search = Arc::new(AtomicU64::new(0));
        let (w, s) = (wanted.clone(), search.clone());
        std::thread::Builder::new()
            .name("forseti-pages".into())
            .spawn(move || run(doc, source, recolors, inbox, done, w, s))
            .expect("a thread for the document");
        Self { jobs, wanted, search }
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

fn run(
    doc: u64,
    source: Source,
    colors: Recolor,
    inbox: mpsc::Receiver<Job>,
    done: UnboundedSender<Done>,
    wanted: Arc<Mutex<HashSet<(usize, Key)>>>,
    current_search: Arc<AtomicU64>,
) {
    let mut renders: VecDeque<(usize, Key)> = VecDeque::new();
    let mut thumbs: VecDeque<(usize, bool)> = VecDeque::new();
    let mut words: VecDeque<usize> = VecDeque::new();
    let mut search: Option<(String, u64, usize)> = None;
    loop {
        let idle = renders.is_empty() && thumbs.is_empty() && words.is_empty() && search.is_none();
        let first = if idle {
            match inbox.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        } else {
            None
        };
        for job in first.into_iter().chain(inbox.try_iter()) {
            match job {
                // The newest wish first: it is what is on screen now.
                Job::Render { page, key } => renders.push_front((page, key)),
                Job::Thumb { page, recolor } => thumbs.push_back((page, recolor)),
                Job::Words { page } => words.push_front(page),
                Job::Search { query, generation } => search = Some((query, generation, 0)),
            }
        }
        if done.is_closed() {
            return;
        }
        if let Some((page, key)) = renders.pop_front() {
            let still = wanted.lock().map(|w| w.contains(&(page, key))).unwrap_or(true);
            if !still {
                continue;
            }
            if let Some((width, height, mut pixels)) = source.render(page, key.scale as f32 / 1000.0, key.degrees) {
                if key.recolor {
                    recolor(&mut pixels, colors);
                }
                let _ = done.send(Done::Rendered { doc, page, key, width, height, pixels });
            }
        } else if let Some(page) = words.pop_front() {
            let _ = done.send(Done::Words { doc, page, words: source.words(page) });
        } else if let Some((query, generation, page)) = search.take() {
            if current_search.load(Ordering::Relaxed) != generation {
                continue;
            }
            if page >= source.pages() {
                let _ = done.send(Done::Searched { doc, generation });
                continue;
            }
            let boxes = source.search(page, &query);
            if !boxes.is_empty() {
                let _ = done.send(Done::Found { doc, generation, page, boxes });
            }
            search = Some((query, generation, page + 1));
        } else if let Some((page, do_recolor)) = thumbs.pop_front() {
            let (w, _) = source.size(page);
            if let Some((width, height, mut pixels)) = source.render(page, THUMB_W / w.max(1.0), 0) {
                if do_recolor {
                    recolor(&mut pixels, colors);
                }
                let _ = done.send(Done::Thumb { doc, page, recolor: do_recolor, width, height, pixels });
            }
        }
    }
}

/// What a file is, by its name (and, for files without a known ending, its first bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Comic,
    Epub,
    Markdown,
}

pub fn kind_of(path: &std::path::Path) -> Option<Kind> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("pdf") => Some(Kind::Pdf),
        Some("cbz" | "cbr") => Some(Kind::Comic),
        Some("epub") => Some(Kind::Epub),
        Some("md" | "markdown" | "mkd") => Some(Kind::Markdown),
        _ => {
            let mut head = [0u8; 5];
            use std::io::Read;
            let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).ok()?;
            (n == 5 && &head == b"%PDF-").then_some(Kind::Pdf)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_follow_the_page_when_it_turns() {
        let r = Rect { x: 10.0, y: 20.0, w: 30.0, h: 5.0 };
        let (w, h) = (100.0, 200.0);
        assert_eq!(r.turned(0, w, h), r);
        assert_eq!(r.turned(90, w, h), Rect { x: 175.0, y: 10.0, w: 5.0, h: 30.0 });
        assert_eq!(r.turned(180, w, h), Rect { x: 60.0, y: 175.0, w: 30.0, h: 5.0 });
        assert_eq!(r.turned(270, w, h), Rect { x: 20.0, y: 60.0, w: 5.0, h: 30.0 });
        for d in [0, 90, 180, 270] {
            assert_eq!(r.turned(d, w, h).unturned(d, w, h), r, "{d}°");
        }
    }

    #[test]
    fn dark_paper_swaps_black_and_white_but_keeps_colours() {
        let colors = Recolor { paper: [20, 22, 28], ink: [220, 225, 232] };
        let mut px = vec![255, 255, 255, 255, 0, 0, 0, 255, 200, 30, 30, 255];
        recolor(&mut px, colors);
        assert_eq!(&px[0..3], &[20, 22, 28]);
        assert_eq!(&px[4..7], &[220, 225, 232]);
        assert!(px[8] > 150 && px[9] < 60, "red stays red: {:?}", &px[8..11]);
    }

    #[test]
    fn recognizes_cbz_and_cbr_comics() {
        assert_eq!(kind_of(std::path::Path::new("issue1.cbz")), Some(Kind::Comic));
        assert_eq!(kind_of(std::path::Path::new("issue2.CBR")), Some(Kind::Comic));
    }
}
