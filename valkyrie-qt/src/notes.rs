//! Notes. Each note is a plain text file in `Documents/Notes`, saved as you type, so other
//! programs (and a backup) can use them too. Ctrl+N makes a new one, Ctrl+F searches, Ctrl+P
//! switches between writing and the Markdown preview, Ctrl+D pins the note to the top of the list.
//! Pins are kept in `Documents/Notes/.pinned`, one file name a line.
//!
//! `valkyrie-notes --quick` is a small window for a thought that cannot wait (Super+N): type, and
//! Esc or Ctrl+Enter saves it as a new note and closes. Run again while open, it closes.

use std::{
    path::{Path, PathBuf},
    pin::Pin,
    time::SystemTime,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Serialize;
use valkyrie_core::{
    dirs, fileops,
    i18n::tr,
    markdown::{self, Block, Span},
    note_names::{free_path, settled_path, title_of},
    once, run,
};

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
        #[qproperty(bool, quick_mode)]
        #[qproperty(QString, notes_json)]
        #[qproperty(QString, current_path)]
        #[qproperty(QString, editor_text)]
        #[qproperty(QString, preview_html)]
        #[qproperty(bool, previewing)]
        #[qproperty(bool, current_pinned)]
        #[qproperty(bool, has_current)]
        #[qproperty(i32, load_seq)]
        #[qproperty(bool, closing)]
        type NotesModel = super::NotesRust;

        #[qinvokable]
        fn set_query(self: Pin<&mut NotesModel>, query: &QString);

        #[qinvokable]
        fn open_note(self: Pin<&mut NotesModel>, path: &QString);

        #[qinvokable]
        fn new_note(self: Pin<&mut NotesModel>);

        #[qinvokable]
        fn save_text(self: Pin<&mut NotesModel>, text: &QString, settle_name: bool);

        #[qinvokable]
        fn toggle_pin(self: Pin<&mut NotesModel>);

        #[qinvokable]
        fn trash_current(self: Pin<&mut NotesModel>);

        #[qinvokable]
        fn toggle_preview(self: Pin<&mut NotesModel>, text: &QString, accent: &QString);

        #[qinvokable]
        fn open_link(self: &NotesModel, url: &QString);

        #[qinvokable]
        fn poll_folder(self: Pin<&mut NotesModel>, pending_save: bool);
    }

    impl cxx_qt::Initialize for NotesModel {}
    impl cxx_qt::Threading for NotesModel {}
}

#[derive(Clone, Debug, PartialEq)]
struct Note {
    path: PathBuf,
    text: String,
    modified: SystemTime,
}

#[derive(Serialize)]
struct NoteRow {
    path: String,
    title: String,
    snippet: String,
    pinned: bool,
}

pub struct NotesRust {
    quick_mode: bool,
    notes_json: QString,
    current_path: QString,
    editor_text: QString,
    preview_html: QString,
    previewing: bool,
    current_pinned: bool,
    has_current: bool,
    load_seq: i32,
    closing: bool,

    query: String,
    current: Option<PathBuf>,
    notes: Vec<Note>,
    pins: Vec<String>,
    stamp: Option<SystemTime>,
}

impl Default for NotesRust {
    fn default() -> Self {
        let quick = std::env::args().skip(1).any(|a| a == "--quick");
        Self {
            quick_mode: quick,
            notes_json: QString::from("[]"),
            current_path: QString::default(),
            editor_text: QString::default(),
            preview_html: QString::default(),
            previewing: false,
            current_pinned: false,
            has_current: false,
            load_seq: 0,
            closing: false,

            query: String::new(),
            current: None,
            notes: Vec::new(),
            pins: Vec::new(),
            stamp: None,
        }
    }
}

fn folder() -> PathBuf {
    dirs::user_dir("DOCUMENTS").unwrap_or_else(|| dirs::home().join("Documents")).join("Notes")
}

/// The line after the title, shortened, for the list.
fn snippet_of(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.next();
    lines.next().unwrap_or("").chars().take(80).collect()
}

/// Every note, the most recently changed first.
fn read_all(folder: &Path) -> Vec<Note> {
    let mut notes: Vec<Note> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && matches!(p.extension().and_then(|e| e.to_str()), Some("md" | "txt")))
                .filter_map(|path| {
                    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
                    Some(Note { text: std::fs::read_to_string(&path).ok()?, path, modified })
                })
                .collect()
        })
        .unwrap_or_default();
    notes.sort_by(|a, b| b.modified.cmp(&a.modified));
    notes
}

fn matches(note: &Note, query: &str) -> bool {
    query.is_empty() || note.text.to_lowercase().contains(&query.to_lowercase())
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read_pins(folder: &Path) -> Vec<String> {
    std::fs::read_to_string(folder.join(".pinned"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

fn write_pins(folder: &Path, pins: &[String]) {
    let _ = std::fs::create_dir_all(folder);
    let temporary = folder.join(".pinned.tmp");
    let text: String = pins.iter().map(|p| format!("{p}\n")).collect();
    let _ = std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, folder.join(".pinned")));
}

/// The pins with `name` added, or taken away if it was there.
fn toggled(pins: &[String], name: &str) -> Vec<String> {
    if pins.iter().any(|p| p == name) {
        pins.iter().filter(|p| *p != name).cloned().collect()
    } else {
        pins.iter().cloned().chain(std::iter::once(name.to_string())).collect()
    }
}

/// Pinned notes first, each group keeping its order (newest first).
fn ordered(notes: Vec<Note>, pins: &[String]) -> Vec<Note> {
    let (mut pinned, rest): (Vec<Note>, Vec<Note>) =
        notes.into_iter().partition(|n| pins.contains(&name_of(&n.path)));
    pinned.extend(rest);
    pinned
}

fn folder_stamp() -> Option<SystemTime> {
    std::fs::metadata(folder()).and_then(|m| m.modified()).ok()
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn render_spans_html(spans: &[Span], accent: &str) -> String {
    let mut out = String::new();
    for span in spans {
        match span {
            Span::Text(t) => out.push_str(&html_escape(t)),
            Span::Bold(t) => {
                out.push_str("<b>");
                out.push_str(&html_escape(t));
                out.push_str("</b>");
            }
            Span::Italic(t) => {
                out.push_str("<i>");
                out.push_str(&html_escape(t));
                out.push_str("</i>");
            }
            Span::Code(t) => {
                out.push_str(r#"<code style="font-family:monospace; background-color:rgba(255,255,255,0.12);">"#);
                out.push_str(&html_escape(t));
                out.push_str("</code>");
            }
            Span::Link { text, url } => {
                if markdown::safe_link(url) {
                    out.push_str(&format!(
                        r#"<a href="{}" style="color:{};">{}</a>"#,
                        html_escape(url),
                        html_escape(accent),
                        html_escape(text)
                    ));
                } else {
                    out.push_str(&html_escape(text));
                }
            }
        }
    }
    out
}

/// Convert Markdown blocks to RichText HTML for QML `TextEdit`.
pub fn render_html(text: &str, accent: &str) -> String {
    let accent = if accent.is_empty() { "#88C0D0" } else { accent };
    let mut out = String::from("<div>");
    for block in markdown::parse(text) {
        match block {
            Block::Heading(level, content) => {
                let tag = match level.clamp(1, 3) {
                    1 => "h1",
                    2 => "h2",
                    _ => "h3",
                };
                out.push_str(&format!("<{tag} style=\"margin-top:8px; margin-bottom:4px;\">"));
                out.push_str(&render_spans_html(&content, accent));
                out.push_str(&format!("</{tag}>"));
            }
            Block::Paragraph(content) => {
                out.push_str("<p style=\"margin-top:2px; margin-bottom:6px;\">");
                out.push_str(&render_spans_html(&content, accent));
                out.push_str("</p>");
            }
            Block::Bullet { depth, task, spans: content } => {
                let indent = 16 + depth.min(4) * 18;
                let (mark, done) = match task {
                    None => ("•  ", false),
                    Some(false) => ("☐  ", false),
                    Some(true) => ("☑  ", true),
                };
                out.push_str(&format!("<p style=\"margin-left:{indent}px; margin-top:2px; margin-bottom:4px;\">"));
                out.push_str(mark);
                if done {
                    out.push_str("<span style=\"text-decoration:line-through; color:#999999;\">");
                    out.push_str(&render_spans_html(&content, accent));
                    out.push_str("</span>");
                } else {
                    out.push_str(&render_spans_html(&content, accent));
                }
                out.push_str("</p>");
            }
            Block::Numbered(number, content) => {
                out.push_str("<p style=\"margin-left:16px; margin-top:2px; margin-bottom:4px;\">");
                out.push_str(&format!("{number}.  "));
                out.push_str(&render_spans_html(&content, accent));
                out.push_str("</p>");
            }
            Block::Quote(content) => {
                out.push_str(&format!(
                    "<p style=\"margin-left:14px; font-style:italic; color:{};\">▎ ",
                    html_escape(accent)
                ));
                out.push_str(&render_spans_html(&content, accent));
                out.push_str("</p>");
            }
            Block::Code(code) => {
                out.push_str(
                    r#"<pre style="font-family:monospace; background-color:rgba(255,255,255,0.08); margin-left:10px; padding:6px;">"#,
                );
                out.push_str(&html_escape(&code));
                out.push_str("</pre>");
            }
            Block::Rule => {
                out.push_str("<p style=\"color:#888888;\">────────────────────────</p>");
            }
            Block::Blank => {
                out.push_str("<p style=\"margin:2px;\">&nbsp;</p>");
            }
        }
    }
    out.push_str("</div>");
    out
}

impl cxx_qt::Initialize for qobject::NotesModel {
    fn initialize(mut self: Pin<&mut Self>) {
        if *self.quick_mode() {
            let thread = self.qt_thread();
            once::close_when_run_again("quicknote", move || {
                let _ = thread.queue(|model| model.set_closing(true));
            });
            return;
        }
        self.as_mut().refresh();
        let first = self.as_ref().rust().notes.first().map(|n| n.path.clone());
        if let Some(path) = first {
            self.as_mut().load_path(Some(path));
        }
    }
}

impl qobject::NotesModel {
    fn sync_current_flags(mut self: Pin<&mut Self>) {
        let (path_str, pinned, has) = {
            let this = self.as_ref();
            let r = this.rust();
            match &r.current {
                Some(p) => (
                    p.to_string_lossy().into_owned(),
                    r.pins.contains(&name_of(p)),
                    true,
                ),
                None => (String::new(), false, false),
            }
        };
        self.as_mut().set_current_path(QString::from(&path_str));
        self.as_mut().set_current_pinned(pinned);
        self.as_mut().set_has_current(has);
    }

    fn refresh(mut self: Pin<&mut Self>) {
        let dir = folder();
        let pins = read_pins(&dir);
        let notes = ordered(read_all(&dir), &pins);
        let stamp = folder_stamp();
        let query = self.as_ref().rust().query.clone();

        let rows: Vec<NoteRow> = notes
            .iter()
            .filter(|n| matches(n, &query))
            .map(|n| {
                let title = title_of(&n.text);
                NoteRow {
                    path: n.path.to_string_lossy().into_owned(),
                    title: if title.is_empty() { tr("Untitled") } else { title },
                    snippet: snippet_of(&n.text),
                    pinned: pins.contains(&name_of(&n.path)),
                }
            })
            .collect();
        let json = serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into());
        {
            let mut r = self.as_mut().rust_mut();
            r.pins = pins;
            r.notes = notes;
            r.stamp = stamp;
        }
        self.as_mut().set_notes_json(QString::from(&json));
        self.sync_current_flags();
    }

    fn load_path(mut self: Pin<&mut Self>, path: Option<PathBuf>) {
        let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        self.as_mut().rust_mut().current = path;
        self.as_mut().set_previewing(false);
        self.as_mut().set_editor_text(QString::from(&text));
        let next_seq = *self.load_seq() + 1;
        self.as_mut().set_load_seq(next_seq);
        self.sync_current_flags();
    }

    fn settle_current(mut self: Pin<&mut Self>, text: &str) {
        let current = self.as_ref().rust().current.clone();
        let Some(path) = current else { return };
        let Some(better) = settled_path(&path, text) else { return };
        if std::fs::rename(&path, &better).is_ok() {
            let old_name = name_of(&path);
            let new_name = name_of(&better);
            let mut pins = self.as_ref().rust().pins.clone();
            if let Some(slot) = pins.iter_mut().find(|p| **p == old_name) {
                *slot = new_name;
                write_pins(&folder(), &pins);
                self.as_mut().rust_mut().pins = pins;
            }
            self.as_mut().rust_mut().current = Some(better);
        }
    }

    pub fn set_query(mut self: Pin<&mut Self>, query: &QString) {
        self.as_mut().rust_mut().query = query.to_string();
        self.refresh();
    }

    pub fn open_note(mut self: Pin<&mut Self>, path: &QString) {
        let p = PathBuf::from(path.to_string());
        if self.as_ref().rust().current.as_ref() == Some(&p) {
            return;
        }
        let text = self.editor_text().to_string();
        self.as_mut().save_text(&QString::from(&text), true);
        self.load_path(Some(p));
    }

    pub fn new_note(mut self: Pin<&mut Self>) {
        let text = self.editor_text().to_string();
        self.as_mut().save_text(&QString::from(&text), true);
        self.load_path(None);
    }

    pub fn save_text(mut self: Pin<&mut Self>, text: &QString, settle_name: bool) {
        let body = text.to_string();
        self.as_mut().set_editor_text(QString::from(&body));
        let current = self.as_ref().rust().current.clone();
        match current {
            Some(path) => {
                if !std::fs::read_to_string(&path).is_ok_and(|old| old == body) {
                    let _ = std::fs::write(&path, &body);
                }
                if settle_name {
                    self.as_mut().settle_current(&body);
                }
            }
            None if body.trim().is_empty() => return,
            None => {
                let dir = folder();
                let _ = std::fs::create_dir_all(&dir);
                let path = free_path(&dir, &title_of(&body));
                if std::fs::write(&path, &body).is_ok() {
                    self.as_mut().rust_mut().current = Some(path);
                }
            }
        }
        if !*self.quick_mode() {
            self.refresh();
        }
    }

    pub fn toggle_pin(mut self: Pin<&mut Self>) {
        let text = self.editor_text().to_string();
        self.as_mut().save_text(&QString::from(&text), false);
        let Some(path) = self.as_ref().rust().current.clone() else { return };
        let name = name_of(&path);
        let next = toggled(&self.as_ref().rust().pins, &name);
        write_pins(&folder(), &next);
        self.refresh();
    }

    pub fn trash_current(mut self: Pin<&mut Self>) {
        let Some(path) = self.as_ref().rust().current.clone() else {
            self.load_path(None);
            return;
        };
        let name = name_of(&path);
        let pins = self.as_ref().rust().pins.clone();
        if pins.iter().any(|p| p == &name) {
            let next: Vec<String> = pins.into_iter().filter(|p| p != &name).collect();
            write_pins(&folder(), &next);
        }
        let _ = fileops::trash(&[path]);
        self.as_mut().rust_mut().current = None;
        self.as_mut().refresh();
        let next = self.as_ref().rust().notes.first().map(|n| n.path.clone());
        self.load_path(next);
    }

    pub fn toggle_preview(mut self: Pin<&mut Self>, text: &QString, accent: &QString) {
        let next = !*self.previewing();
        if next {
            let body = text.to_string();
            self.as_mut().save_text(&QString::from(&body), false);
            let html = render_html(&body, &accent.to_string());
            self.as_mut().set_preview_html(QString::from(&html));
        }
        self.set_previewing(next);
    }

    pub fn open_link(&self, url: &QString) {
        let u = url.to_string();
        if markdown::safe_link(&u) {
            run::start("xdg-open", &[&u]);
        }
    }

    pub fn poll_folder(self: Pin<&mut Self>, pending_save: bool) {
        if *self.quick_mode() || pending_save {
            return;
        }
        if folder_stamp() != self.as_ref().rust().stamp {
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_note_is_called_by_its_first_line() {
        assert_eq!(snippet_of("Title\n\n  eggs and milk  \nmore"), "eggs and milk");
        assert_eq!(snippet_of("Only a title"), "");
    }

    #[test]
    fn new_notes_are_txt_and_both_kinds_are_listed() {
        let dir = std::env::temp_dir().join(format!("notes-qt-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "Plan");
        assert_eq!(first.file_name().unwrap(), "Plan.txt");
        std::fs::write(&first, "Plan\ntaxes later").unwrap();
        std::fs::write(dir.join("Older.md"), "Older").unwrap();
        std::fs::write(dir.join("ignored.png"), "").unwrap();
        let all = read_all(&dir);
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|n| matches(n, "plan")) && !all.iter().any(|n| matches(n, "nothing here")));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn note(name: &str, age: u64) -> Note {
        Note {
            path: PathBuf::from(format!("/n/{name}")),
            text: name.into(),
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(age),
        }
    }

    #[test]
    fn pins_go_first_and_keep_their_order() {
        let notes = vec![note("c.md", 3), note("b.md", 2), note("a.md", 1)];
        let pins = vec!["a.md".to_string(), "c.md".to_string()];
        let names: Vec<_> = ordered(notes, &pins).iter().map(|n| name_of(&n.path)).collect();
        assert_eq!(names, ["c.md", "a.md", "b.md"]);
    }

    #[test]
    fn a_pin_is_added_then_removed() {
        let once = toggled(&[], "a.md");
        assert_eq!(once, ["a.md"]);
        assert_eq!(toggled(&once, "b.md"), ["a.md", "b.md"]);
        assert!(toggled(&once, "a.md").is_empty());
    }

    #[test]
    fn pins_are_kept_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("pins-qt-test-{}", std::process::id()));
        assert!(read_pins(&dir).is_empty());
        write_pins(&dir, &["a.md".into(), "b c.md".into()]);
        assert_eq!(read_pins(&dir), ["a.md", "b c.md"]);
        std::fs::write(dir.join("a.md"), "A").unwrap();
        assert_eq!(read_all(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
