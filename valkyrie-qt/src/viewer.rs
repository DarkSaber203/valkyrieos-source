//! `ViewerModel`: picture viewer behind `Viewer.qml`. Opens a picture with the others in its
//! folder a key press away, handles zoom math, rotation, launching the picture editor, and moving
//! files to the Trash via `valkyrie_core::fileops::trash`.

use std::{
    path::{Path, PathBuf},
    pin::Pin,
    sync::OnceLock,
};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use valkyrie_core::{fileops, i18n::tr, run};

const EXTENSIONS: [&str; 12] =
    ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "tif", "tiff", "ico", "avif", "jxl"];

/// Each zoom step is this much bigger than the last.
pub const STEP: f64 = 1.25;
pub const LEAST: f64 = 0.05;
pub const MOST: f64 = 32.0;

static INITIAL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn set_path(path: Option<PathBuf>) {
    let _ = INITIAL_PATH.set(path);
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// The pictures in the same folder as `path`, in name order, and where `path` is among them.
pub fn neighbours(path: &Path) -> (Vec<PathBuf>, usize) {
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| is_image(p)).collect())
        .unwrap_or_default();
    all.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    match all.iter().position(|p| p.file_name() == path.file_name()) {
        Some(at) => (all, at),
        None => {
            all.insert(0, path.to_path_buf());
            (all, 0)
        }
    }
}

/// The place `delta` along, wrapping round at either end.
pub fn wrapped(at: usize, count: usize, delta: i32) -> usize {
    if count == 0 {
        0
    } else {
        (at as i64 + i64::from(delta)).rem_euclid(count as i64) as usize
    }
}

/// One zoom step in or out, kept within sensible limits.
pub fn zoomed(zoom: f64, in_: bool) -> f64 {
    (if in_ { zoom * STEP } else { zoom / STEP }).clamp(LEAST, MOST)
}

/// How big a picture is shown at a zoom: whole pixels, never nothing.
pub fn scaled(size: i32, zoom: f64) -> i32 {
    ((f64::from(size) * zoom).round() as i32).max(1)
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
        #[qproperty(QString, name)]
        #[qproperty(QString, count)]
        #[qproperty(QString, source)]
        /// 0 fits the window; anything else is the zoom factor relative to the picture's pixels.
        #[qproperty(f64, zoom)]
        /// Rotation in degrees (0, 90, 180, 270).
        #[qproperty(i32, angle)]
        #[qproperty(bool, has_image)]
        #[qproperty(bool, closing)]
        type ViewerModel = super::ViewerRust;

        #[qinvokable]
        fn step(self: Pin<&mut ViewerModel>, delta: i32);

        /// Zoom one step in (`in_ = true`) or out (`in_ = false`). When currently fitted (`zoom == 0`),
        /// starts from `fitted_scale`.
        #[qinvokable]
        fn zoom_by(self: Pin<&mut ViewerModel>, in_: bool, fitted_scale: f64);

        #[qinvokable]
        fn fit(self: Pin<&mut ViewerModel>);

        /// Turn by `delta_degrees` (+90 clockwise, -90 counterclockwise).
        #[qinvokable]
        fn rotate(self: Pin<&mut ViewerModel>, delta_degrees: i32);

        /// Open the current picture in the picture editor (`valkyrie-snip`).
        #[qinvokable]
        fn edit(self: &ViewerModel);

        /// Move the current picture to the Trash, then advance or close if none remain.
        #[qinvokable]
        fn trash(self: Pin<&mut ViewerModel>);
    }

    impl cxx_qt::Initialize for ViewerModel {}
}

#[derive(Default)]
pub struct ViewerRust {
    name: QString,
    count: QString,
    source: QString,
    zoom: f64,
    angle: i32,
    has_image: bool,
    closing: bool,
    files: Vec<PathBuf>,
    at: usize,
}

impl cxx_qt::Initialize for qobject::ViewerModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let path = INITIAL_PATH.get().cloned().flatten().or_else(|| {
            std::env::args().skip(1).map(PathBuf::from).find(|p| p.is_file())
        });
        let (files, at) = path.as_deref().map(neighbours).unwrap_or_default();
        {
            let state = self.as_mut().rust_mut().get_mut();
            state.files = files;
            state.at = at;
        }
        self.show();
    }
}

impl qobject::ViewerModel {
    fn show(mut self: Pin<&mut Self>) {
        let count_total = self.files.len();
        let Some(path) = self.files.get(self.at).cloned() else {
            self.as_mut().set_name(q(&tr("No pictures")));
            self.as_mut().set_count(q(""));
            self.as_mut().set_source(q(""));
            self.as_mut().set_has_image(false);
            self.as_mut().set_zoom(0.0);
            self.as_mut().set_angle(0);
            return;
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let count_text = format!("{} / {}", self.at + 1, count_total);
        let uri = fileops::file_uri(&path);
        self.as_mut().set_name(q(&name));
        self.as_mut().set_count(q(&count_text));
        self.as_mut().set_source(q(&uri));
        self.as_mut().set_has_image(true);
        self.as_mut().set_zoom(0.0);
        self.as_mut().set_angle(0);
    }

    fn step(mut self: Pin<&mut Self>, delta: i32) {
        let count = self.files.len();
        if count == 0 {
            return;
        }
        let next = wrapped(self.at, count, delta);
        self.as_mut().rust_mut().get_mut().at = next;
        self.show();
    }

    fn zoom_by(mut self: Pin<&mut Self>, in_: bool, fitted_scale: f64) {
        if !self.has_image {
            return;
        }
        let current = if self.zoom == 0.0 {
            if fitted_scale > 0.0 { fitted_scale.clamp(LEAST, MOST) } else { 1.0 }
        } else {
            self.zoom
        };
        self.as_mut().set_zoom(zoomed(current, in_));
    }

    fn fit(mut self: Pin<&mut Self>) {
        self.as_mut().set_zoom(0.0);
    }

    fn rotate(mut self: Pin<&mut Self>, delta_degrees: i32) {
        if !self.has_image {
            return;
        }
        let next = (self.angle + delta_degrees).rem_euclid(360);
        self.as_mut().set_angle(next);
    }

    fn edit(&self) {
        if let Some(path) = self.files.get(self.at) {
            run::start("valkyrie-snip", &[&path.to_string_lossy()]);
        }
    }

    fn trash(mut self: Pin<&mut Self>) {
        let Some(path) = self.files.get(self.at).cloned() else {
            return;
        };
        if let Err(e) = fileops::trash(std::slice::from_ref(&path)) {
            eprintln!("valkyrie-viewer: could not move to trash: {e}");
            return;
        }
        let empty = {
            let state = self.as_mut().rust_mut().get_mut();
            state.files.remove(state.at);
            if !state.files.is_empty() {
                state.at = state.at.min(state.files.len() - 1);
            }
            state.files.is_empty()
        };
        if empty {
            self.as_mut().set_closing(true);
        } else {
            self.show();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_pictures_by_their_ending() {
        assert!(is_image(Path::new("/a/b/Holiday.JPG")) && is_image(Path::new("x.webp")));
        assert!(!is_image(Path::new("notes.txt")) && !is_image(Path::new("png")));
    }

    #[test]
    fn next_and_previous_wrap_round() {
        assert_eq!(wrapped(0, 5, -1), 4);
        assert_eq!(wrapped(4, 5, 1), 0);
        assert_eq!(wrapped(2, 5, 1), 3);
        assert_eq!(wrapped(0, 0, 1), 0);
    }

    #[test]
    fn zoom_stays_within_limits() {
        assert!((zoomed(1.0, true) - 1.25).abs() < 1e-9);
        assert_eq!(zoomed(MOST, true), MOST);
        assert_eq!(zoomed(LEAST, false), LEAST);
        assert_eq!(scaled(100, 0.001), 1);
        assert_eq!(scaled(100, 1.5), 150);
    }

    #[test]
    fn finds_the_pictures_beside_one() {
        let folder = std::env::temp_dir().join(format!("viewer-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["b.png", "A.jpg", "c.txt", "d.gif"] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let (all, at) = neighbours(&folder.join("b.png"));
        let names: Vec<_> = all.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["A.jpg", "b.png", "d.gif"]);
        assert_eq!(at, 1);
        let _ = std::fs::remove_dir_all(folder);
    }
}
