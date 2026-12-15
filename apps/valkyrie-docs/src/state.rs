//! What the reader remembers per document, in `~/.local/state/valkyrie/docs.json` (mode 0600):
//! the page, the zoom, how pages are laid out and turned, and bookmarks. The 300 most recently
//! read documents are kept.

use std::{
    collections::HashMap,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::doc::Rect;

const KEEP: usize = 300;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zoom {
    #[default]
    FitWidth,
    FitPage,
    /// 1.0 is 100 %.
    Percent(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
    #[default]
    Yellow,
    Cyan,
    Green,
    Coral,
}

impl HighlightColor {
    pub const ALL: [Self; 4] = [Self::Yellow, Self::Cyan, Self::Green, Self::Coral];

    pub fn rgb8(self) -> [u8; 3] {
        match self {
            Self::Yellow => [0xeb, 0xcb, 0x8b],
            Self::Cyan => [0x88, 0xc0, 0xd0],
            Self::Green => [0xa3, 0xbe, 0x8c],
            Self::Coral => [0xbf, 0x61, 0x6a],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Annotation {
    pub id: u64,
    /// Zero-based page index.
    pub page: usize,
    /// Highlight boxes in document points (empty for page-level notes).
    pub rects: Vec<Rect>,
    /// Selected text excerpt (if any).
    pub excerpt: String,
    /// Optional user note attached to the highlight or page.
    pub note: String,
    pub color: HighlightColor,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remembered {
    /// Page (or chapter), counting from 0.
    pub page: usize,
    /// How far down the page (or chapter) the reader was, 0 to 1.
    pub within: f32,
    pub zoom: Zoom,
    pub facing: bool,
    #[serde(default = "default_true")]
    pub cover_first: bool,
    pub degrees: u16,
    pub bookmarks: Vec<usize>,
    pub annotations: Vec<Annotation>,
    /// When it was last read (seconds since 1970), to forget the oldest.
    pub seen: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub documents: HashMap<String, Remembered>,
    /// Dark paper for bright documents.
    pub dark_paper: bool,
    pub sidebar: bool,
}

pub fn file() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| valkyrie_core::dirs::home().join(".local/state"));
    base.join("valkyrie/docs.json")
}

impl State {
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from(&file())
    }

    pub fn get(&self, doc: &Path) -> Option<&Remembered> {
        self.documents.get(&doc.to_string_lossy().into_owned())
    }

    pub fn put(&mut self, doc: &Path, mut remembered: Remembered) {
        remembered.seen = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        self.documents.insert(doc.to_string_lossy().into_owned(), remembered);
        if self.documents.len() > KEEP {
            let mut by_age: Vec<(String, u64)> = self.documents.iter().map(|(k, v)| (k.clone(), v.seen)).collect();
            by_age.sort_by_key(|(_, seen)| *seen);
            for (k, _) in by_age.into_iter().take(self.documents.len() - KEEP) {
                self.documents.remove(&k);
            }
        }
    }

    /// Writes the file through a private temporary file, then moves it into place.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("json.{}", std::process::id()));
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(self).unwrap_or_default().as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&tmp, path)
    }

    pub fn save(&self) {
        if let Err(e) = self.save_to(&file()) {
            eprintln!("valkyrie-docs: could not save the reading positions: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_kept_privately_and_old_ones_forgotten() {
        let dir = std::env::temp_dir().join(format!("forseti-state-{}", std::process::id()));
        let path = dir.join("valkyrie/docs.json");
        let mut state = State { dark_paper: true, ..Default::default() };
        let doc = Path::new("/home/someone/book.pdf");
        state.put(doc, Remembered { page: 41, zoom: Zoom::Percent(1.5), bookmarks: vec![3, 9], ..Default::default() });
        state.save_to(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let back = State::load_from(&path);
        assert!(back.dark_paper);
        let r = back.get(doc).unwrap();
        assert_eq!((r.page, r.zoom, r.bookmarks.clone()), (41, Zoom::Percent(1.5), vec![3, 9]));

        for i in 0..KEEP + 5 {
            state.put(Path::new(&format!("/d/{i}.pdf")), Remembered { page: i, ..Default::default() });
        }
        assert_eq!(state.documents.len(), KEEP);
        assert_eq!(State::load_from(&dir.join("missing.json")).documents.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
