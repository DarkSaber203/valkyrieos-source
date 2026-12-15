//! `EmojiModel`: emoji and symbol picker (Super+.) behind `Emoji.qml`.
//! Searches in English and the desktop's language, remembers skin tone and recent emoji in
//! `~/.config/valkyrie/emoji.conf`, copies and asks Odin to paste into the previous window, then
//! restores the old clipboard.

use std::{
    io::Write,
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
    time::Duration,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{config, i18n, odin, once, run};

const DATA: &str = include_str!("../data/emoji.tsv");
pub const RECENT: usize = 24;
pub const RESULTS: usize = 240;
pub const RECENT_TAB: i32 = 99;

pub const GROUPS: [(&str, &str); 9] = [
    ("Smileys", "😀"),
    ("People", "🧑"),
    ("Animals & nature", "🐻"),
    ("Food & drink", "🍔"),
    ("Travel & places", "✈️"),
    ("Activities", "⚽"),
    ("Objects", "💡"),
    ("Symbols", "♥️"),
    ("Flags", "🏁"),
];

pub struct Emoji {
    pub glyph: &'static str,
    pub group: usize,
    pub skins: Vec<&'static str>,
    pub words: [&'static str; 5],
}

pub fn load() -> Vec<Emoji> {
    DATA.lines()
        .filter_map(|line| {
            let f: Vec<&'static str> = line.split('\t').collect();
            if f.len() != 8 {
                return None;
            }
            Some(Emoji {
                glyph: f[0],
                group: f[1].parse().ok()?,
                skins: f[2].split_whitespace().collect(),
                words: [f[3], f[4], f[5], f[6], f[7]],
            })
        })
        .collect()
}

pub fn score(query: &str, emoji: &Emoji, language: Option<usize>) -> u32 {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return 1;
    }
    let mut texts = vec![emoji.words[0]];
    if let Some(i) = language {
        texts.push(emoji.words[i + 1]);
    }
    let mut best = 0;
    for text in texts {
        let words: Vec<&str> = text.split_whitespace().collect();
        let all = query.split_whitespace().all(|q| words.iter().any(|w| w.starts_with(q)));
        if !all {
            continue;
        }
        let s = if text.starts_with(&query) {
            4
        } else if words.first().is_some_and(|w| query.split_whitespace().next().is_some_and(|q| w.starts_with(q))) {
            3
        } else {
            2
        };
        best = best.max(s);
    }
    best
}

pub fn search<'a>(all: &'a [Emoji], query: &str, language: Option<usize>) -> Vec<&'a Emoji> {
    let mut found: Vec<(u32, usize, &Emoji)> = all
        .iter()
        .enumerate()
        .filter_map(|(at, e)| Some((score(query, e, language), at, e)).filter(|(s, _, _)| *s > 0))
        .collect();
    found.sort_by_key(|(s, at, _)| (std::cmp::Reverse(*s), *at));
    found.into_iter().take(RESULTS).map(|(_, _, e)| e).collect()
}

fn state_file() -> PathBuf {
    config::directory().join("emoji.conf")
}

pub fn parse_state(text: &str) -> (usize, Vec<String>) {
    let mut tone = 0;
    let mut recent = Vec::new();
    for line in text.lines() {
        match line.split_once('\t') {
            Some(("tone", n)) => tone = n.trim().parse().ok().filter(|n| *n <= 5).unwrap_or(0),
            Some(("recent", list)) => {
                recent = list.split_whitespace().take(RECENT).map(String::from).collect();
            }
            _ => {}
        }
    }
    (tone, recent)
}

pub fn serialize_state(tone: usize, recent: &[String]) -> String {
    format!("tone\t{tone}\nrecent\t{}\n", recent.join(" "))
}

pub fn remembered(mut recent: Vec<String>, glyph: &str) -> Vec<String> {
    recent.retain(|g| g != glyph);
    recent.insert(0, glyph.to_string());
    recent.truncate(RECENT);
    recent
}

pub fn with_tone(emoji: &Emoji, tone: usize) -> &'static str {
    if tone > 0 && emoji.skins.len() == 5 {
        emoji.skins[tone - 1]
    } else {
        emoji.glyph
    }
}

fn clipboard_text() -> Option<String> {
    let out = Command::new("timeout")
        .args(["1", "wl-paste", "--no-newline", "--type", "text/plain"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn put_on_clipboard(text: &str) -> bool {
    let mut ok = true;
    for primary in [false, true] {
        let mut command = Command::new("wl-copy");
        if primary {
            command.arg("--primary");
        }
        match command.stdin(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => {
                eprintln!("could not run wl-copy: {e}");
                ok = false;
            }
        }
    }
    ok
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
        /// JSON list of groups: [{id, name, glyph}].
        #[qproperty(QString, groups)]
        /// JSON list of cells: [{glyph, name}].
        #[qproperty(QString, cells)]
        #[qproperty(i32, active_group)]
        #[qproperty(i32, tone)]
        #[qproperty(bool, closing)]
        type EmojiModel = super::EmojiRust;

        #[qinvokable]
        fn query(self: Pin<&mut EmojiModel>, text: &QString);

        #[qinvokable]
        fn choose_group(self: Pin<&mut EmojiModel>, group: i32);

        #[qinvokable]
        fn choose_tone(self: Pin<&mut EmojiModel>, tone: i32);

        /// Remember the emoji, copy it, ask Odin to paste it, restore the previous clipboard and exit.
        #[qinvokable]
        fn insert(self: Pin<&mut EmojiModel>, glyph: &QString);
    }

    impl cxx_qt::Threading for EmojiModel {}
    impl cxx_qt::Initialize for EmojiModel {}
}

#[derive(Default)]
pub struct EmojiRust {
    groups: QString,
    cells: QString,
    active_group: i32,
    tone: i32,
    closing: bool,
    all: Vec<Emoji>,
    language: Option<usize>,
    recent: Vec<String>,
    current_query: String,
}

impl cxx_qt::Initialize for qobject::EmojiModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let all = load();
        let language = i18n::current();
        let (tone, recent) = parse_state(&std::fs::read_to_string(state_file()).unwrap_or_default());
        let start_group = if recent.is_empty() { 0 } else { RECENT_TAB };
        let tabs: Vec<_> = GROUPS
            .iter()
            .enumerate()
            .map(|(i, (name, glyph))| json!({ "id": i as i32, "name": i18n::tr(name), "glyph": glyph }))
            .chain(std::iter::once(json!({ "id": RECENT_TAB, "name": i18n::tr("Recent"), "glyph": "🕘" })))
            .collect();
        {
            let state = self.as_mut().rust_mut().get_mut();
            state.all = all;
            state.language = language;
            state.recent = recent;
        }
        self.as_mut().set_groups(q(&serde_json::to_string(&tabs).unwrap_or_default()));
        self.as_mut().set_tone(tone as i32);
        self.as_mut().set_active_group(start_group);
        self.as_mut().refill();

        let thread = self.qt_thread();
        once::close_when_run_again("emoji", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
    }
}

impl qobject::EmojiModel {
    fn name_of(&self, e: &Emoji) -> String {
        let words = match self.language {
            Some(i) if !e.words[i + 1].is_empty() => e.words[i + 1],
            _ => e.words[0],
        };
        words.split_whitespace().take(5).collect::<Vec<_>>().join(" ")
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(config::directory());
        let _ = std::fs::write(state_file(), serialize_state(self.tone.max(0) as usize, &self.recent));
    }

    fn refill(mut self: Pin<&mut Self>) {
        let tone = self.tone.clamp(0, 5) as usize;
        let query = self.current_query.trim().to_string();
        let cells: Vec<_> = if !query.is_empty() {
            search(&self.all, &query, self.language)
                .into_iter()
                .map(|e| json!({ "glyph": with_tone(e, tone), "name": self.name_of(e) }))
                .collect()
        } else if self.active_group == RECENT_TAB {
            self.recent
                .iter()
                .map(|glyph| {
                    let e = self.all.iter().find(|e| e.glyph == glyph || e.skins.contains(&glyph.as_str()));
                    json!({ "glyph": glyph, "name": e.map(|e| self.name_of(e)).unwrap_or_default() })
                })
                .collect()
        } else {
            let group = self.active_group.max(0) as usize;
            self.all
                .iter()
                .filter(|e| e.group == group)
                .map(|e| json!({ "glyph": with_tone(e, tone), "name": self.name_of(e) }))
                .collect()
        };
        self.as_mut().set_cells(q(&serde_json::to_string(&cells).unwrap_or_default()));
    }

    fn query(mut self: Pin<&mut Self>, text: &QString) {
        self.as_mut().rust_mut().get_mut().current_query = text.to_string();
        self.refill();
    }

    fn choose_group(mut self: Pin<&mut Self>, group: i32) {
        self.as_mut().rust_mut().get_mut().current_query.clear();
        self.as_mut().set_active_group(group);
        self.refill();
    }

    fn choose_tone(mut self: Pin<&mut Self>, tone: i32) {
        self.as_mut().set_tone(tone.clamp(0, 5));
        self.save();
        self.refill();
    }

    fn insert(mut self: Pin<&mut Self>, glyph: &QString) {
        let glyph = glyph.to_string();
        if glyph.is_empty() {
            return;
        }
        let updated = remembered(self.recent.clone(), &glyph);
        self.as_mut().rust_mut().get_mut().recent = updated;
        self.save();
        // Window is hidden by QML right before calling insert; wait for focus to return, paste,
        // restore the old clipboard, then exit cleanly via _exit.
        std::thread::spawn(move || {
            let before = clipboard_text();
            let copied = put_on_clipboard(&glyph);
            std::thread::sleep(Duration::from_millis(220));
            if copied {
                odin::paste();
            }
            std::thread::sleep(Duration::from_millis(500));
            if let Some(old) = before {
                put_on_clipboard(&old);
            }
            std::thread::sleep(Duration::from_millis(150));
            run::leave(0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_list_loads() {
        let all = load();
        assert!(all.len() > 1500, "only {}", all.len());
        assert!(all.iter().all(|e| e.group < GROUPS.len()));
        assert!(all.iter().all(|e| !e.glyph.is_empty() && !e.words[0].is_empty()));
        assert!(all.iter().all(|e| e.skins.is_empty() || e.skins.len() == 5));
        assert!(all.iter().any(|e| e.skins.len() == 5));
    }

    #[test]
    fn searching_finds_the_obvious() {
        let all = load();
        let first = |q: &str| search(&all, q, None).first().map(|e| e.glyph);
        assert_eq!(first("thumbs up"), Some("👍"));
        assert_eq!(first("grinning"), Some("😀"));
        assert!(search(&all, "pizza", None).iter().any(|e| e.glyph == "🍕"));
        assert!(search(&all, "zzzzqqq", None).is_empty());
        assert!(search(&all, "red heart", None).iter().any(|e| e.glyph == "❤️"));
        assert!(search(&all, "", None).len() == RESULTS);
    }

    #[test]
    fn it_searches_in_other_languages_too() {
        let all = load();
        assert!(search(&all, "corazón", Some(0)).iter().any(|e| e.glyph == "❤️"));
        assert!(search(&all, "herz", Some(2)).iter().any(|e| e.glyph == "❤️"));
        assert!(search(&all, "heart", Some(2)).iter().any(|e| e.glyph == "❤️"));
    }

    #[test]
    fn the_skin_tone_picks_a_variant() {
        let all = load();
        let wave = all.iter().find(|e| e.glyph == "👋").unwrap();
        assert_eq!(with_tone(wave, 0), "👋");
        assert_eq!(with_tone(wave, 1), "👋🏻");
        assert_eq!(with_tone(wave, 5), "👋🏿");
        let pizza = all.iter().find(|e| e.glyph == "🍕").unwrap();
        assert_eq!(with_tone(pizza, 3), "🍕");
    }

    #[test]
    fn recent_ones_come_first_once_each_and_are_capped() {
        let mut list = Vec::new();
        for g in ["a", "b", "c", "a"] {
            list = remembered(list, g);
        }
        assert_eq!(list, ["a", "c", "b"]);
        for i in 0..40 {
            list = remembered(list, &format!("e{i}"));
        }
        assert_eq!(list.len(), RECENT);
        assert_eq!(list[0], "e39");
    }

    #[test]
    fn the_state_file_round_trips_and_survives_nonsense() {
        let text = serialize_state(3, &["😀".to_string(), "👍".to_string()]);
        assert_eq!(parse_state(&text), (3, vec!["😀".to_string(), "👍".to_string()]));
        assert_eq!(parse_state("tone\t9\n"), (0, vec![]));
        assert_eq!(parse_state("garbage"), (0, vec![]));
        assert_eq!(parse_state(""), (0, vec![]));
    }
}
