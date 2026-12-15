//! `QuickLookModel`: fast preview of files picked in Files, behind `QuickLook.qml`.
//! Pictures, text (the start of the file), the first page of a PDF (through `pdftoppm` on a
//! background thread), folders, video and sound (via QtMultimedia in QML), and for anything else
//! the name, kind, size and date.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, OnceLock,
    },
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{desktop, fileops, i18n::tr, mime, once, run};

/// How much of a text file is shown.
const TEXT_BYTES: usize = 48 * 1024;

const TEXT_EXTENSIONS: [&str; 34] = [
    "md", "txt", "log", "rs", "py", "js", "ts", "c", "h", "cpp", "hpp", "java", "go", "sh", "toml", "yaml", "yml",
    "json", "xml", "html", "css", "ini", "conf", "cfg", "csv", "tsv", "desktop", "service", "rst", "tex", "lua",
    "nix", "sql", "diff",
];

static INITIAL_FILES: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Pass the existing files from `main` before starting Qt.
pub fn set_files(files: Vec<PathBuf>) {
    let _ = INITIAL_FILES.set(files);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
    Pdf,
    Video,
    Audio,
    Folder,
    Other,
}

pub fn kind_of(path: &Path, mime_type: &str) -> Kind {
    if path.is_dir() {
        return Kind::Folder;
    }
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    if mime_type.starts_with("image/") {
        Kind::Image
    } else if mime_type == "application/pdf" {
        Kind::Pdf
    } else if mime_type.starts_with("video/") {
        Kind::Video
    } else if mime_type.starts_with("audio/") {
        Kind::Audio
    } else if mime_type.starts_with("text/")
        || TEXT_EXTENSIONS.contains(&extension.as_str())
        || mime_type == "application/json"
    {
        Kind::Text
    } else {
        Kind::Other
    }
}

/// The start of a file, cut at a character boundary, and whether there was more.
pub fn read_head(path: &Path, limit: usize) -> Option<(String, bool)> {
    let mut bytes = Vec::with_capacity(limit + 1);
    fs::File::open(path).ok()?.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    let more = bytes.len() > limit;
    bytes.truncate(limit);
    if !mime::looks_like_text(&bytes) {
        return None;
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    // The lossy cut may have turned half a character into a replacement mark.
    if more && text.ends_with('\u{FFFD}') {
        text.pop();
    }
    Some((text, more))
}

/// How many pixels the long side of a PDF page gets: the window's height on screen, times the
/// screen's scale, kept between a size that stays sharp in a small window and one that is quick
/// to make on a large high-resolution screen. A window not yet drawn counts as 900 high.
pub fn pdf_pixels(window_height: i32, scale: i32) -> i32 {
    let height = if window_height > 0 { window_height } else { 900 };
    (height * scale.max(1)).clamp(1200, 3200)
}

fn date_text(time: std::time::SystemTime) -> String {
    let Ok(since) = time.duration_since(std::time::UNIX_EPOCH) else { return String::new() };
    let seconds = since.as_secs() as libc::time_t;
    // SAFETY: localtime_r only writes into the tm it is given, which is plain data.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return String::new();
        }
        tm
    };
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
        "December",
    ];
    format!(
        "{} {} {}, {:02}:{:02}",
        tm.tm_mday,
        tr(MONTHS[tm.tm_mon as usize % 12]),
        tm.tm_year + 1900,
        tm.tm_hour,
        tm.tm_min
    )
}

fn details(path: &Path, mime_type: &str, kind: Kind) -> String {
    let Ok(meta) = fs::metadata(path) else { return String::new() };
    let mut parts = Vec::new();
    parts.push(if kind == Kind::Folder { tr("Folder") } else { mime::describe(mime_type) });
    if kind == Kind::Folder {
        let count = fs::read_dir(path).map(|d| d.count()).unwrap_or(0);
        parts.push(format!("{count} {}", if count == 1 { tr("item") } else { tr("items") }));
    } else {
        parts.push(run::size_text(meta.len()));
    }
    if let Some(when) = meta.modified().ok().map(date_text).filter(|s| !s.is_empty()) {
        parts.push(when);
    }
    parts.join("  ·  ")
}

fn folder_json(path: &Path) -> String {
    let mut names: Vec<(bool, String)> = fs::read_dir(path)
        .map(|d| {
            d.flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|(dir, name)| (!*dir, name.to_lowercase()));
    let more = names.len().saturating_sub(40);
    let items: Vec<_> = names
        .into_iter()
        .take(40)
        .map(|(dir, name)| json!({ "dir": dir, "name": name }))
        .collect();
    json!({ "items": items, "more": more }).to_string()
}

fn q(text: &str) -> QString {
    QString::from(text)
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, title)]
        #[qproperty(QString, info)]
        #[qproperty(QString, position)]
        #[qproperty(i32, count)]
        /// One of: "image", "text", "video", "audio", "folder", "loading", "other".
        #[qproperty(QString, kind)]
        /// file:// address for image, rendered PDF page, video or audio.
        #[qproperty(QString, source)]
        #[qproperty(QString, text)]
        #[qproperty(QString, icon)]
        #[qproperty(QString, message)]
        /// For folders: JSON {items: [{dir, name}], more: n}.
        #[qproperty(QString, entries)]
        /// Set when Quick Look was run again (Space toggle), to close it.
        #[qproperty(bool, closing)]
        type QuickLookModel = super::QuickLookRust;

        /// Show the first file using the screen's height and scale (for sharp PDF pages).
        #[qinvokable]
        fn start(self: Pin<&mut QuickLookModel>, window_height: i32, scale: i32);

        /// Move by `delta` files (-1 or +1), wrapping around.
        #[qinvokable]
        fn step(self: Pin<&mut QuickLookModel>, delta: i32, window_height: i32, scale: i32);

        /// Open the current file with its default application.
        #[qinvokable]
        fn open_current(self: &QuickLookModel);

        /// Remove any temporary rendered PDF image before closing.
        #[qinvokable]
        fn cleanup(self: Pin<&mut QuickLookModel>);
    }

    impl cxx_qt::Threading for QuickLookModel {}
    impl cxx_qt::Initialize for QuickLookModel {}
}

pub struct QuickLookRust {
    title: QString,
    info: QString,
    position: QString,
    count: i32,
    kind: QString,
    source: QString,
    text: QString,
    icon: QString,
    message: QString,
    entries: QString,
    closing: bool,
    files: Vec<PathBuf>,
    at: usize,
    token: Arc<AtomicU64>,
    temp_png: Option<PathBuf>,
}

impl Default for QuickLookRust {
    fn default() -> Self {
        Self {
            title: QString::default(),
            info: QString::default(),
            position: QString::default(),
            count: 0,
            kind: QString::default(),
            source: QString::default(),
            text: QString::default(),
            icon: QString::default(),
            message: QString::default(),
            entries: QString::default(),
            closing: false,
            files: Vec::new(),
            at: 0,
            token: Arc::new(AtomicU64::new(0)),
            temp_png: None,
        }
    }
}

impl Drop for QuickLookRust {
    fn drop(&mut self) {
        if let Some(png) = self.temp_png.take() {
            let _ = fs::remove_file(png);
        }
    }
}

impl cxx_qt::Initialize for qobject::QuickLookModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let files = INITIAL_FILES
            .get()
            .cloned()
            .unwrap_or_else(|| std::env::args().skip(1).map(PathBuf::from).filter(|p| p.exists()).collect());
        let count = files.len() as i32;
        self.as_mut().rust_mut().get_mut().files = files;
        self.as_mut().set_count(count);
        let thread = self.qt_thread();
        once::close_when_run_again("quicklook", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
    }
}

impl qobject::QuickLookModel {
    fn clear_temp(mut self: Pin<&mut Self>) {
        if let Some(png) = self.as_mut().rust_mut().get_mut().temp_png.take() {
            let _ = fs::remove_file(png);
        }
    }

    fn show(mut self: Pin<&mut Self>, window_height: i32, scale: i32) {
        let Some(path) = self.files.get(self.at).cloned() else {
            self.as_mut().set_closing(true);
            return;
        };
        let mine = self.token.fetch_add(1, Ordering::SeqCst) + 1;
        self.as_mut().clear_temp();

        let title = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mime_type = mime::type_of(&path);
        let kind = kind_of(&path, &mime_type);
        let icon = mime::icon(&mime_type);
        let info = details(&path, &mime_type, kind);
        let position = if self.files.len() > 1 {
            format!("{} / {}", self.at + 1, self.files.len())
        } else {
            String::new()
        };

        self.as_mut().set_title(q(&title));
        self.as_mut().set_info(q(&info));
        self.as_mut().set_position(q(&position));
        self.as_mut().set_icon(q(&icon));
        self.as_mut().set_source(q(""));
        self.as_mut().set_text(q(""));
        self.as_mut().set_message(q(""));
        self.as_mut().set_entries(q("{}"));

        match kind {
            Kind::Image => {
                self.as_mut().set_source(q(&fileops::file_uri(&path)));
                self.as_mut().set_kind(q("image"));
            }
            Kind::Text => match read_head(&path, TEXT_BYTES) {
                Some((mut text, more)) => {
                    if more {
                        text.push_str(&format!("\n\n… {}", tr("Only the start is shown.")));
                    }
                    self.as_mut().set_text(q(&text));
                    self.as_mut().set_kind(q("text"));
                }
                None => {
                    self.as_mut().set_message(q(&tr("No preview for this file.")));
                    self.as_mut().set_kind(q("other"));
                }
            },
            Kind::Pdf => {
                self.as_mut().set_message(q(&tr("Making the preview…")));
                self.as_mut().set_kind(q("loading"));
                let long_side = pdf_pixels(window_height, scale).to_string();
                let token = self.token.clone();
                let thread = self.qt_thread();
                std::thread::spawn(move || {
                    let out = std::env::temp_dir().join(format!("valkyrie-quicklook-{}-{mine}", std::process::id()));
                    let base = out.to_string_lossy().into_owned();
                    let ok = run::output(
                        "pdftoppm",
                        &[
                            "-png",
                            "-scale-to",
                            &long_side,
                            "-f",
                            "1",
                            "-l",
                            "1",
                            "-singlefile",
                            &path.to_string_lossy(),
                            &base,
                        ],
                    )
                    .is_some();
                    let png = PathBuf::from(format!("{base}.png"));
                    let ready = (ok && png.exists()).then_some(png);
                    let _ = thread.queue(move |mut model| {
                        // Moved on to another file while it was being made.
                        if token.load(Ordering::SeqCst) != mine {
                            if let Some(png) = ready {
                                let _ = fs::remove_file(png);
                            }
                            return;
                        }
                        match ready {
                            Some(png) => {
                                let uri = fileops::file_uri(&png);
                                model.as_mut().clear_temp();
                                model.as_mut().rust_mut().get_mut().temp_png = Some(png);
                                model.as_mut().set_source(q(&uri));
                                model.as_mut().set_kind(q("image"));
                            }
                            None => {
                                model
                                    .as_mut()
                                    .set_message(q(&tr("No preview. Install poppler to see the first page.")));
                                model.as_mut().set_kind(q("other"));
                            }
                        }
                    });
                });
            }
            Kind::Video => {
                self.as_mut().set_source(q(&fileops::file_uri(&path)));
                self.as_mut().set_kind(q("video"));
            }
            Kind::Audio => {
                self.as_mut().set_source(q(&fileops::file_uri(&path)));
                self.as_mut().set_kind(q("audio"));
            }
            Kind::Folder => {
                self.as_mut().set_entries(q(&folder_json(&path)));
                self.as_mut().set_kind(q("folder"));
            }
            Kind::Other => {
                self.as_mut().set_message(q(&tr("No preview for this kind of file.")));
                self.as_mut().set_kind(q("other"));
            }
        }
    }

    fn start(self: Pin<&mut Self>, window_height: i32, scale: i32) {
        self.show(window_height, scale);
    }

    fn step(mut self: Pin<&mut Self>, delta: i32, window_height: i32, scale: i32) {
        let n = self.files.len() as i32;
        if n <= 1 {
            return;
        }
        let next = (self.at as i32 + delta).rem_euclid(n) as usize;
        self.as_mut().rust_mut().get_mut().at = next;
        self.show(window_height, scale);
    }

    fn open_current(&self) {
        if let Some(path) = self.files.get(self.at) {
            if let Err(e) = desktop::open_file(path) {
                eprintln!("valkyrie-quicklook: could not open {}: {e}", path.display());
            }
        }
    }

    fn cleanup(self: Pin<&mut Self>) {
        self.clear_temp();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_pages_are_made_at_the_size_they_are_shown() {
        // A 1000 px high window on a 2x screen needs 2000 real pixels.
        assert_eq!(pdf_pixels(1000, 2), 2000);
        // Never so small that it blurs, never so big that it is slow.
        assert_eq!(pdf_pixels(500, 1), 1200);
        assert_eq!(pdf_pixels(2160, 2), 3200);
        // Not drawn yet: as if 900 high.
        assert_eq!(pdf_pixels(0, 0), 1200);
        assert_eq!(pdf_pixels(0, 2), 1800);
    }

    #[test]
    fn kinds_follow_the_content_type_then_the_extension() {
        let k = |name: &str, m: &str| kind_of(Path::new(name), m);
        assert_eq!(k("/nonexistent/a.png", "image/png"), Kind::Image);
        assert_eq!(k("/nonexistent/a.pdf", "application/pdf"), Kind::Pdf);
        assert_eq!(k("/nonexistent/a.mkv", "video/x-matroska"), Kind::Video);
        assert_eq!(k("/nonexistent/a.flac", "audio/flac"), Kind::Audio);
        assert_eq!(k("/nonexistent/a.rs", "application/octet-stream"), Kind::Text);
        assert_eq!(k("/nonexistent/README", "text/plain"), Kind::Text);
        assert_eq!(k("/nonexistent/a.zip", "application/zip"), Kind::Other);
        assert_eq!(k("/tmp", "inode/directory"), Kind::Folder);
    }

    #[test]
    fn only_the_start_of_a_big_file_is_read() {
        let path = std::env::temp_dir().join(format!("vk-ql-{}.txt", std::process::id()));
        fs::write(&path, "é".repeat(100)).unwrap();
        // 7 bytes cuts the fourth "é" in half.
        let (text, more) = read_head(&path, 7).unwrap();
        assert_eq!(text, "ééé");
        assert!(more);
        let (whole, more) = read_head(&path, 1000).unwrap();
        assert_eq!(whole.chars().count(), 100);
        assert!(!more);
        fs::write(&path, [0u8, 1, 2]).unwrap();
        assert!(read_head(&path, 10).is_none());
        let _ = fs::remove_file(path);
    }
}
