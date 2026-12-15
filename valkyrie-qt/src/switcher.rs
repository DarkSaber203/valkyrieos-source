//! `SwitcherModel`: the Alt+Tab window list behind `Switcher.qml`.
//! Odin owns the keys and writes `$XDG_RUNTIME_DIR/odin-switcher` plus raw BGRX thumbnails in
//! `odin-thumbs/`; this polls those files, encodes thumbnails as PNGs via `crate::png`, and closes
//! when `odin-switcher` disappears.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    pin::Pin,
};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{desktop, dirs, fileops, i18n::tr, odin};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u32,
    pub workspace: usize,
    pub app_id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub selected: u32,
    pub rows: Vec<Row>,
}

pub fn parse(text: &str) -> Option<Choice> {
    let mut selected = None;
    let mut rows = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.splitn(5, '\t').collect();
        match fields.as_slice() {
            ["selected", id] => selected = id.parse().ok(),
            ["window", id, workspace, app_id, title] => rows.push(Row {
                id: id.parse().ok()?,
                workspace: workspace.parse().ok()?,
                app_id: app_id.to_string(),
                title: title.to_string(),
            }),
            _ => {}
        }
    }
    (!rows.is_empty()).then(|| Choice { selected: selected.unwrap_or(rows[0].id), rows })
}

/// Odin's picture file: "WIDTH HEIGHT\n" and then BGRX pixels. Alpha is made opaque, because
/// the fourth byte of an X format is not defined.
pub fn parse_thumb(bytes: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let end = bytes.iter().position(|b| *b == b'\n')?;
    let head = std::str::from_utf8(&bytes[..end]).ok()?;
    let (w, h) = head.split_once(' ')?;
    let (w, h): (i32, i32) = (w.parse().ok()?, h.parse().ok()?);
    let pixels = &bytes[end + 1..];
    if w <= 0 || h <= 0 || w > 2000 || h > 2000 || pixels.len() != (w * h * 4) as usize {
        return None;
    }
    let mut opaque = pixels.to_vec();
    for pixel in opaque.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    Some((w, h, opaque))
}

pub fn read_choice() -> Option<Choice> {
    parse(&fs::read_to_string(dirs::runtime().join("odin-switcher")).ok()?)
}

fn write_thumb_png(id: u32) -> Option<(PathBuf, String)> {
    let bytes = fs::read(dirs::runtime().join("odin-thumbs").join(format!("{id}.thumb"))).ok()?;
    let (w, h, mut pixels) = parse_thumb(&bytes)?;
    // BGRX (alpha already 255) -> RGBA for PNG encoding.
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let png = crate::png::encode(w as u32, h as u32, &pixels)?;
    let path = std::env::temp_dir().join(format!("valkyrie-switch-{}-{id}.png", std::process::id()));
    fs::write(&path, png).ok()?;
    let uri = fileops::file_uri(&path);
    Some((path, uri))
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
        /// JSON list of cards: [{id, name, icon, note, thumb}].
        #[qproperty(QString, cards)]
        #[qproperty(i32, selected_id)]
        #[qproperty(i32, selected_index)]
        #[qproperty(bool, closing)]
        type SwitcherModel = super::SwitcherRust;

        #[qinvokable]
        fn poll(self: Pin<&mut SwitcherModel>);

        #[qinvokable]
        fn commit(self: &SwitcherModel, id: i32);

        #[qinvokable]
        fn cancel(self: &SwitcherModel);

        #[qinvokable]
        fn cleanup(self: Pin<&mut SwitcherModel>);
    }

    impl cxx_qt::Initialize for SwitcherModel {}
}

#[derive(Default)]
pub struct SwitcherRust {
    cards: QString,
    selected_id: i32,
    selected_index: i32,
    closing: bool,
    shown: Option<Choice>,
    apps: Vec<desktop::App>,
    thumbs: HashMap<u32, String>,
    temp_files: Vec<PathBuf>,
    tries: u32,
}

impl Drop for SwitcherRust {
    fn drop(&mut self) {
        for file in self.temp_files.drain(..) {
            let _ = fs::remove_file(file);
        }
    }
}

impl cxx_qt::Initialize for qobject::SwitcherModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().apps = desktop::everything();
        self.as_mut().set_cards(q("[]"));
        self.poll();
    }
}

impl qobject::SwitcherModel {
    fn load_thumbs(mut self: Pin<&mut Self>) -> bool {
        let missing_ids: Vec<u32> = self
            .shown
            .as_ref()
            .map(|c| c.rows.iter().map(|r| r.id).filter(|id| !self.thumbs.contains_key(id)).collect())
            .unwrap_or_default();
        let mut added = false;
        for id in missing_ids {
            if let Some((path, uri)) = write_thumb_png(id) {
                let state = self.as_mut().rust_mut().get_mut();
                state.thumbs.insert(id, uri);
                state.temp_files.push(path);
                added = true;
            }
        }
        added
    }

    fn publish(mut self: Pin<&mut Self>) {
        let Some(choice) = self.shown.clone() else { return };
        let first_ws = choice.rows.first().map_or(1, |r| r.workspace.max(1));
        let selected_index = choice.rows.iter().position(|r| r.id == choice.selected).unwrap_or(0) as i32;
        let list: Vec<_> = choice
            .rows
            .iter()
            .map(|r| {
                let app = desktop::find_in(&self.apps, &r.app_id);
                let name = match (r.title.is_empty(), app) {
                    (false, _) => r.title.clone(),
                    (true, Some(app)) => app.name.clone(),
                    (true, None) => r.app_id.clone(),
                };
                let icon = app
                    .map(|a| a.icon.clone())
                    .filter(|i| !i.is_empty())
                    .unwrap_or_else(|| "application-x-executable".into());
                let note = match r.workspace {
                    0 => tr("Minimized"),
                    n if n != first_ws => format!("{} {n}", tr("Workspace")),
                    _ => String::new(),
                };
                let thumb = self.thumbs.get(&r.id).cloned().unwrap_or_default();
                json!({
                    "id": r.id,
                    "name": name,
                    "icon": icon,
                    "note": note,
                    "thumb": thumb,
                })
            })
            .collect();
        self.as_mut().set_cards(q(&serde_json::to_string(&list).unwrap_or_default()));
        self.as_mut().set_selected_id(choice.selected as i32);
        self.as_mut().set_selected_index(selected_index);
    }

    fn poll(mut self: Pin<&mut Self>) {
        let Some(choice) = read_choice() else {
            self.as_mut().set_closing(true);
            return;
        };
        let changed = self.shown.as_ref() != Some(&choice);
        if changed {
            self.as_mut().rust_mut().get_mut().shown = Some(choice);
        }
        let tries = {
            let state = self.as_mut().rust_mut().get_mut();
            state.tries += 1;
            state.tries
        };
        let new_thumbs = if changed || (tries % 3 == 0 && tries < 100) {
            self.as_mut().load_thumbs()
        } else {
            false
        };
        if changed || new_thumbs {
            self.publish();
        }
    }

    fn commit(&self, id: i32) {
        if id >= 0 {
            odin::switcher_commit(id as u32);
        }
    }

    fn cancel(&self) {
        odin::switcher_cancel();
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
    fn reads_the_choice_and_the_windows() {
        let c = parse("selected\t2\nwindow\t1\t1\tfirefox\tHome\nwindow\t2\t0\torg.valkyrieos.Files\tFiles — tab\there\n").unwrap();
        assert_eq!(c.selected, 2);
        assert_eq!(c.rows.len(), 2);
        assert_eq!(c.rows[1].workspace, 0);
        assert_eq!(c.rows[1].title, "Files — tab\there");
        assert_eq!(parse(""), None);
        assert_eq!(parse("selected\t1\n"), None);
    }

    #[test]
    fn without_a_choice_the_first_window_is_chosen() {
        let c = parse("window\t7\t1\ta\tb\n").unwrap();
        assert_eq!(c.selected, 7);
    }

    #[test]
    fn pictures_must_match_their_header() {
        let mut file = b"2 1\n".to_vec();
        file.extend_from_slice(&[9, 8, 7, 0, 6, 5, 4, 0]);
        let (w, h, pixels) = parse_thumb(&file).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(pixels, [9, 8, 7, 255, 6, 5, 4, 255]);
        assert_eq!(parse_thumb(b"2 1\n123"), None);
        assert_eq!(parse_thumb(b"x y\n"), None);
        assert_eq!(parse_thumb(b"0 5\n"), None);
        assert_eq!(parse_thumb(b"no newline"), None);
        assert_eq!(parse_thumb(b"99999 1\n"), None);
    }
}
