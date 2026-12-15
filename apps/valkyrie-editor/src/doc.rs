//! What Saga does to text, apart from drawing it: reading and writing files the way they were
//! (line endings, last newline), find and replace, undo, and which colours a file gets.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// A file as read from disk, ready for the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The text with `\n` line endings.
    pub text: String,
    /// The file used Windows line endings (`\r\n`); saving keeps them.
    pub crlf: bool,
    /// The file ended with a newline; saving keeps it that way.
    pub trailing_newline: bool,
}

/// Reads a text file. Pictures, programs and other files that are not text are refused rather
/// than opened as gibberish (and saved back broken).
pub fn load(path: &Path) -> Result<Loaded, String> {
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Only regular files can be opened.".into());
    }
    if meta.len() > MAX_BYTES {
        return Err("This file is too large to open in Saga (limit 32 MiB).".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    from_bytes(&bytes)
}

pub fn from_bytes(bytes: &[u8]) -> Result<Loaded, String> {
    if bytes.contains(&0) {
        return Err("This is not a text file.".into());
    }
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| "This file is not UTF-8 text.".to_string())?;
    let crlf = text.contains("\r\n");
    let trailing_newline = text.is_empty() || text.ends_with('\n');
    let text = if crlf { text.replace("\r\n", "\n") } else { text };
    Ok(Loaded { text, crlf, trailing_newline })
}

/// What goes back on disk for the editor's text. The editor always hands over text ending in
/// one `\n`; a file that had none gets none.
pub fn to_disk(edited: &str, crlf: bool, trailing_newline: bool) -> String {
    let mut text = edited.to_string();
    if !trailing_newline && text.ends_with('\n') {
        text.pop();
    }
    if crlf { text.replace('\n', "\r\n") } else { text }
}

/// Writes the file through a newly-created `0600` temporary file in the same folder, so a full
/// disk or a crash never leaves half a file and pre-existing symlinks cannot be followed.
pub fn save(path: &Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());

    let mut created = None;
    for attempt in 0u32..32 {
        let candidate = folder.join(format!(".{name}.saga-{pid}-{nanos}-{attempt}"));
        match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&candidate) {
            Ok(file) => {
                created = Some((candidate, file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let Some((temporary, mut file)) = created else {
        return Err("Could not create temporary file.".into());
    };
    let result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            match fs::metadata(&target) {
                Ok(meta) => fs::set_permissions(&temporary, meta.permissions()),
                Err(_) => Ok(()),
            }
        })
        .and_then(|()| fs::rename(&temporary, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|e| e.to_string())
}

/// One place `find` matched: its line, where in the line it starts (in bytes, as the editor
/// counts its cursor), and how many characters long it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub column: usize,
    pub length: usize,
}

/// Every place `needle` occurs, line by line (a match never spans lines).
pub fn find_all(text: &str, needle: &str, match_case: bool) -> Vec<Match> {
    if needle.is_empty() || needle.contains('\n') {
        return Vec::new();
    }
    let needle_chars: Vec<char> = fold(needle, match_case).chars().collect();
    let mut found = Vec::new();
    for (line_number, line) in text.split('\n').enumerate() {
        let chars: Vec<char> = fold(line, match_case).chars().collect();
        let bytes: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
        let mut column = 0;
        while column + needle_chars.len() <= chars.len() {
            if chars[column..column + needle_chars.len()] == needle_chars[..] {
                found.push(Match { line: line_number, column: bytes[column], length: needle_chars.len() });
                column += needle_chars.len();
            } else {
                column += 1;
            }
        }
    }
    found
}

/// Where (`line`, `column` in bytes) is in the whole text, in bytes.
pub fn offset_of(text: &str, line: usize, column: usize) -> usize {
    let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
    (start + column).min(text.len())
}

/// Lower-cases character by character, so columns stay the same.
fn fold(text: &str, match_case: bool) -> String {
    if match_case {
        text.to_string()
    } else {
        text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
    }
}

/// The first match at or after (`line`, `column`), wrapping around to the start; or the last
/// one before it when going backwards.
pub fn next_match(matches: &[Match], line: usize, column: usize, forwards: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let here = (line, column);
    if forwards {
        Some(matches.iter().position(|m| (m.line, m.column) >= here).unwrap_or(0))
    } else {
        Some(matches.iter().rposition(|m| (m.line, m.column) < here).unwrap_or(matches.len() - 1))
    }
}

/// The text with every match replaced, and how many there were.
pub fn replace_all(text: &str, needle: &str, replacement: &str, match_case: bool) -> (String, usize) {
    let matches = find_all(text, needle, match_case);
    if matches.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = Vec::new();
    for (line_number, line) in text.split('\n').enumerate() {
        let mut new_line = String::new();
        let mut at = 0;
        for m in matches.iter().filter(|m| m.line == line_number) {
            new_line.push_str(&line[at..m.column]);
            new_line.push_str(replacement);
            at = m.column + line[m.column..].chars().take(m.length).map(char::len_utf8).sum::<usize>();
        }
        new_line.push_str(&line[at..]);
        out.push(new_line);
    }
    (out.join("\n"), matches.len())
}

/// A state to go back to: the text and where the cursor was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    pub cursor: (usize, usize),
}

/// Undo and redo. Typing is grouped: one undo takes back a burst of typing, not a letter.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<Instant>,
}

const GROUP: Duration = Duration::from_millis(900);
const KEEP: usize = 400;

impl History {
    /// Call before an edit with the state it changes (only asked for when a new group starts, as
    /// copying a big file on every key would be slow). `breaks` starts a new group anyway (a new
    /// line, a paste, a replace).
    pub fn before_edit(&mut self, state: impl FnOnce() -> Snapshot, now: Instant, breaks: bool) {
        let grouped = !breaks && self.last_edit.is_some_and(|t| now.duration_since(t) < GROUP);
        self.last_edit = Some(now);
        self.redo.clear();
        if grouped {
            return;
        }
        let state = state();
        if self.undo.last().is_some_and(|s| s.text == state.text) {
            return;
        }
        self.undo.push(state);
        if self.undo.len() > KEEP {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let back = self.undo.pop()?;
        self.redo.push(current);
        self.last_edit = None;
        Some(back)
    }

    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let again = self.redo.pop()?;
        self.undo.push(current);
        self.last_edit = None;
        Some(again)
    }
}

/// The syntax-colour set for a file, by its extension (or name), as iced's highlighter knows
/// them; anything else is plain text.
pub fn syntax_for(path: Option<&Path>) -> String {
    let Some(path) = path else { return "txt".into() };
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(name.as_str(), "makefile" | "gnumakefile") {
        return "make".into();
    }
    if matches!(name.as_str(), "pkgbuild" | ".bashrc" | ".zshrc" | ".profile" | ".bash_profile") {
        return "sh".into();
    }
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "bash" | "zsh" | "fish" | "install" => "sh".into(),
        "qml" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" => "js".into(),
        "markdown" => "md".into(),
        "htm" | "xhtml" => "html".into(),
        "yml" => "yaml".into(),
        "hpp" | "cc" | "cxx" | "hh" => "cpp".into(),
        "" => "txt".into(),
        other => other.into(),
    }
}

/// Whether a file is more likely code or settings than prose: such files open without line
/// wrapping.
pub fn looks_like_code(path: &Path) -> bool {
    syntax_for(Some(path)) != "txt"
        && !matches!(syntax_for(Some(path)).as_str(), "md" | "log" | "csv")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_back_the_way_they_were() {
        let unix = from_bytes(b"one\ntwo\n").unwrap();
        assert_eq!((unix.crlf, unix.trailing_newline), (false, true));
        assert_eq!(to_disk("one\ntwo\n", unix.crlf, unix.trailing_newline), "one\ntwo\n");
        let windows = from_bytes(b"one\r\ntwo").unwrap();
        assert_eq!(windows.text, "one\ntwo");
        assert_eq!(to_disk("one\ntwo\n", windows.crlf, windows.trailing_newline), "one\r\ntwo");
        assert!(from_bytes(b"\x89PNG\r\n\x1a\n\0\0").is_err());
        assert!(from_bytes(&[0xff, 0xfe, 0x41]).is_err());
        assert_eq!(from_bytes(b"").unwrap().text, "");
    }

    #[test]
    fn saving_keeps_permissions_and_leaves_no_scraps() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("saga-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("run.sh");
        fs::write(&script, "echo old\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        save(&script, "echo new\n").unwrap();
        assert_eq!(fs::read_to_string(&script).unwrap(), "echo new\n");
        assert_eq!(fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_and_replace() {
        let text = "Odin and odin\nno match\nODIN";
        let all = find_all(text, "odin", false);
        assert_eq!(all.len(), 3);
        assert_eq!(all[1], Match { line: 0, column: 9, length: 4 });
        // Columns are bytes, as the editor's cursor counts them.
        assert_eq!(find_all("ää odin", "odin", true)[0].column, 5);
        assert_eq!(offset_of(text, 2, 1), "Odin and odin\nno match\n".len() + 1);
        assert_eq!(find_all(text, "odin", true).len(), 1);
        assert_eq!(find_all("ääää", "ää", true).len(), 2);
        assert_eq!(next_match(&all, 0, 1, true), Some(1));
        assert_eq!(next_match(&all, 2, 4, true), Some(0));
        assert_eq!(next_match(&all, 0, 0, false), Some(2));
        assert_eq!(replace_all(text, "odin", "Thor", false), ("Thor and Thor\nno match\nThor".into(), 3));
        assert_eq!(replace_all("née née!", "née", "x", true).0, "x x!");
    }

    #[test]
    fn undo_groups_typing() {
        let snap = |t: &str| Snapshot { text: t.into(), cursor: (0, t.len()) };
        let mut history = History::default();
        let t0 = Instant::now();
        history.before_edit(|| snap(""), t0, false);
        history.before_edit(|| panic!("grouped: no copy needed"), t0 + Duration::from_millis(100), false);
        history.before_edit(|| snap("ab"), t0 + Duration::from_secs(3), false);
        assert_eq!(history.undo(snap("abc")).unwrap().text, "ab");
        assert_eq!(history.undo(snap("ab")).unwrap().text, "");
        assert!(history.undo(snap("")).is_none());
        assert_eq!(history.redo(snap("")).unwrap().text, "ab");
    }

    #[test]
    fn colours_follow_the_file_type() {
        assert_eq!(syntax_for(Some(Path::new("/x/main.rs"))), "rs");
        assert_eq!(syntax_for(Some(Path::new("/x/PKGBUILD"))), "sh");
        assert_eq!(syntax_for(Some(Path::new("/x/notes"))), "txt");
        assert_eq!(syntax_for(None), "txt");
        assert!(looks_like_code(Path::new("a.py")) && !looks_like_code(Path::new("a.md")) && !looks_like_code(Path::new("a.txt")));
    }
}
