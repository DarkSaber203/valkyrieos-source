//! `ClipboardModel`: clipboard history from `cliphist`, behind `Clipboard.qml`.
//! Lists recent items (text and picture thumbnails decoded off the main thread), filters, copies
//! back to Wayland via `wl-copy`, deletes single entries, or wipes history.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{fileops, once, run, taskbar};

/// As many as are worth scrolling through.
const SHOWN: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The whole line, which is how `cliphist` is told which one is meant.
    pub line: String,
    pub preview: String,
    /// The kind of picture, when it is one.
    pub picture: Option<&'static str>,
    /// Temp file path once decoded for QML Image preview.
    pub thumb: Option<String>,
}

pub fn parse(line: &str) -> Option<Entry> {
    let (id, preview) = line.split_once('\t')?;
    id.parse::<u64>().ok()?;
    // Pictures are listed as "[[ binary data 12 KiB png 640x480 ]]", or by older
    // versions as "binary data image/png".
    let binary = preview.starts_with("[[ binary data") || preview.starts_with("binary data");
    let picture = binary.then(|| {
        preview.split_whitespace().find_map(|word| match word.trim_start_matches("image/") {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "bmp" => Some("image/bmp"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            _ => None,
        })
    });
    Some(Entry {
        line: line.to_string(),
        preview: preview.trim().to_string(),
        picture: picture.flatten(),
        thumb: None,
    })
}

fn ext_for(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/bmp" => "bmp",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "img",
    }
}

/// Run `cliphist` with a line on its input and hand back what it printed.
fn cliphist(verb: &str, line: &str) -> Option<Vec<u8>> {
    let mut child = Command::new("cliphist").arg(verb).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
    child.stdin.take()?.write_all(line.as_bytes()).ok()?;
    let result = child.wait_with_output().ok()?;
    result.status.success().then_some(result.stdout)
}

fn copy_entry(entry: &Entry) {
    let Some(content) = cliphist("decode", &entry.line) else { return };
    let mut command = Command::new("wl-copy");
    if let Some(kind) = entry.picture {
        command.args(["--type", kind]);
    }
    // wl-copy leaves a copy of itself behind to serve the clipboard, so this ends at once.
    if let Ok(mut child) = command.stdin(Stdio::piped()).spawn() {
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(&content);
        }
        let _ = child.wait();
    }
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
        /// JSON list of entries: [{index, preview, picture, thumb}].
        #[qproperty(QString, items)]
        #[qproperty(QString, spot)]
        #[qproperty(bool, closing)]
        type ClipboardModel = super::ClipboardRust;

        #[qinvokable]
        fn choose(self: &ClipboardModel, index: i32);

        #[qinvokable]
        fn forget(self: Pin<&mut ClipboardModel>, index: i32);

        #[qinvokable]
        fn wipe(self: Pin<&mut ClipboardModel>);

        #[qinvokable]
        fn cleanup(self: Pin<&mut ClipboardModel>);
    }

    impl cxx_qt::Threading for ClipboardModel {}
    impl cxx_qt::Initialize for ClipboardModel {}
}

#[derive(Default)]
pub struct ClipboardRust {
    items: QString,
    spot: QString,
    closing: bool,
    entries: Vec<Entry>,
    temp_files: Vec<PathBuf>,
}

impl Drop for ClipboardRust {
    fn drop(&mut self) {
        for file in self.temp_files.drain(..) {
            let _ = fs::remove_file(file);
        }
    }
}

impl cxx_qt::Initialize for qobject::ClipboardModel {
    fn initialize(mut self: Pin<&mut Self>) {
        once::send("quick", "close");
        once::send("launcher", "close");
        if let Some(spot) = taskbar::spot("quick") {
            let s = json!({ "left": spot.left, "right": spot.right, "above": spot.above }).to_string();
            self.as_mut().set_spot(q(&s));
        }
        let entries: Vec<Entry> = run::output("cliphist", &["list"])
            .unwrap_or_default()
            .lines()
            .filter_map(parse)
            .take(SHOWN)
            .collect();

        let pictures: Vec<(usize, String, &'static str)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.picture.map(|kind| (i, e.line.clone(), kind)))
            .collect();

        self.as_mut().rust_mut().get_mut().entries = entries;
        self.as_mut().publish();

        let thread = self.qt_thread();
        once::close_when_run_again("clipboard", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });

        if !pictures.is_empty() {
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                use std::io::Write;
                use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
                let base = valkyrie_core::dirs::runtime().join("valkyrie-clip");
                let _ = fs::DirBuilder::new().recursive(true).mode(0o700).create(&base);
                let pid = std::process::id();
                let mut decoded = Vec::new();
                for (index, line, mime) in pictures {
                    if let Some(bytes) = cliphist("decode", &line) {
                        let path = base.join(format!("clip-{pid}-{index}.{}", ext_for(mime)));
                        let _ = fs::remove_file(&path);
                        let written = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .mode(0o600)
                            .open(&path)
                            .and_then(|mut f| f.write_all(&bytes));
                        if written.is_ok() {
                            decoded.push((line, path));
                        }
                    }
                }
                let cleanup_paths: Vec<PathBuf> = decoded.iter().map(|(_, p)| p.clone()).collect();
                if thread
                    .queue(move |mut model| {
                        {
                            let state = model.as_mut().rust_mut().get_mut();
                            for (line, path) in decoded {
                                if let Some(entry) = state.entries.iter_mut().find(|e| e.line == line) {
                                    entry.thumb = Some(fileops::file_uri(&path));
                                }
                                state.temp_files.push(path);
                            }
                        }
                        model.publish();
                    })
                    .is_err()
                {
                    for path in cleanup_paths {
                        let _ = fs::remove_file(path);
                    }
                }
            });
        }
    }
}

impl qobject::ClipboardModel {
    fn publish(mut self: Pin<&mut Self>) {
        let list: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                json!({
                    "index": i,
                    "preview": e.preview,
                    "picture": e.picture.is_some(),
                    "thumb": e.thumb.as_deref().unwrap_or(""),
                })
            })
            .collect();
        self.as_mut().set_items(q(&serde_json::to_string(&list).unwrap_or_default()));
    }

    fn choose(&self, index: i32) {
        let Ok(idx) = usize::try_from(index) else { return };
        if let Some(entry) = self.entries.get(idx) {
            copy_entry(entry);
        }
    }

    fn forget(mut self: Pin<&mut Self>, index: i32) {
        let Ok(idx) = usize::try_from(index) else { return };
        let line = {
            let state = self.as_mut().rust_mut().get_mut();
            if idx >= state.entries.len() {
                return;
            }
            state.entries.remove(idx).line
        };
        std::thread::spawn(move || {
            let _ = cliphist("delete", &line);
        });
        self.publish();
    }

    fn wipe(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().entries.clear();
        std::thread::spawn(|| {
            let _ = run::output("cliphist", &["wipe"]);
        });
        self.publish();
    }

    fn cleanup(mut self: Pin<&mut Self>) {
        for file in self.as_mut().rust_mut().get_mut().temp_files.drain(..) {
            let _ = fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_history_listing() {
        let text = parse("42\thello there").unwrap();
        assert_eq!((text.preview.as_str(), text.picture), ("hello there", None));
        let picture = parse("43\t[[ binary data 12 KiB png 640x480 ]]").unwrap();
        assert_eq!(picture.picture, Some("image/png"));
        assert_eq!(parse("44\tbinary data image/png").unwrap().picture, Some("image/png"));
        assert_eq!(parse("45\tpng is a file format").unwrap().picture, None);
        // The line is kept whole: cliphist reads the number from it.
        assert_eq!(picture.line, "43\t[[ binary data 12 KiB png 640x480 ]]");
        assert_eq!(parse("no tab here"), None);
        assert_eq!(parse("abc\tnot a number"), None);
    }
}
