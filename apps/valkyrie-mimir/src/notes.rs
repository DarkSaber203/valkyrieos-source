//! Notebook persistence (`~/Documents/Notes/`), `.pinned` compatibility with `valkyrie-notes`,
//! external text file helpers, document stats, and lightweight Markdown block parsing for Mímir.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use valkyrie_core::dirs;

/// An entry in Mímir's notebook (`~/Documents/Notes/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteMeta {
    pub path: PathBuf,
    pub file_name: String,
    pub title: String,
    pub snippet: String,
    pub pinned: bool,
    pub modified: u64,
}

/// Live counts displayed in Mímir's bottom status bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocStats {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
}

/// Lightweight parsed Markdown block for Mímir's frosted-glass preview pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading(u8, String),
    Quote(String),
    Bullet(String),
    Code(String),
    Rule,
    Paragraph(String),
}

/// Default notebook folder (`~/Documents/Notes`, compatible with `valkyrie-notes --quick`).
pub fn notebook_dir() -> PathBuf {
    let docs = dirs::user_dir("DOCUMENTS").unwrap_or_else(|| dirs::home().join("Documents"));
    let dir = docs.join("Notes");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Decode a CLI argument that may be either a plain path or a `file://` URI.
pub fn parse_cli_path(arg: &str) -> Option<PathBuf> {
    if arg.is_empty() || arg.starts_with('-') {
        return None;
    }
    if let Some(raw) = arg.strip_prefix("file://localhost").or_else(|| arg.strip_prefix("file://")) {
        let bytes = raw.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        let decoded = String::from_utf8(out).ok()?;
        decoded.starts_with('/').then(|| PathBuf::from(decoded))
    } else {
        Some(PathBuf::from(arg))
    }
}

/// Read the `.pinned` file inside `dir` (same format as `valkyrie-notes`).
pub fn read_pins(dir: &Path) -> HashSet<String> {
    fs::read_to_string(dir.join(".pinned"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// Persist `.pinned` in `dir`, sorted deterministically.
pub fn write_pins(dir: &Path, pins: &HashSet<String>) {
    let mut names: Vec<&str> = pins.iter().map(String::as_str).collect();
    names.sort_unstable();
    let content = if names.is_empty() {
        String::new()
    } else {
        format!("{}\n", names.join("\n"))
    };
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(dir.join(".pinned"), content);
}

/// Extract a human title (first non-empty line without leading `#`) and one-line preview snippet.
pub fn title_and_snippet(text: &str, fallback: &str) -> (String, String) {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let title = match lines.next() {
        Some(first) => {
            let cleaned = first.trim_start_matches('#').trim();
            if cleaned.is_empty() {
                fallback.to_string()
            } else {
                truncate(cleaned, 44)
            }
        }
        None => fallback.to_string(),
    };
    let snippet = lines.next().map(|l| truncate(l, 64)).unwrap_or_default();
    (title, snippet)
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Scan `dir` for `.md` / `.txt` notes, ordered pinned-first then newest-modified.
pub fn scan_notebook(dir: &Path) -> Vec<NoteMeta> {
    let pins = read_pins(dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(String::from) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext.to_ascii_lowercase().as_str(), "md" | "txt" | "markdown") {
            continue;
        }
        let body = {
            use std::io::Read;
            let mut buf = Vec::new();
            if let Ok(file) = fs::File::open(&path) {
                let _ = file.take(4096).read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&file_name);
        let (title, snippet) = title_and_snippet(&body, stem);
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let pinned = pins.contains(&file_name);
        notes.push(NoteMeta { path, file_name, title, snippet, pinned, modified });
    }
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.modified.cmp(&a.modified))
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    notes
}

/// Create a fresh, empty note in `dir` ("Note.txt", "Note 2.txt"...) without overwriting any
/// existing one. It takes its title's name when first saved.
pub fn create_note(dir: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    for _ in 0..64 {
        let candidate = valkyrie_core::note_names::free_path(dir, "");
        match fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "could not allocate note file"))
}

/// Filter notebook entries case-insensitively across title, file name, and snippet.
pub fn filter_notes<'a>(notes: &'a [NoteMeta], query: &str) -> Vec<&'a NoteMeta> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return notes.iter().collect();
    }
    notes
        .iter()
        .filter(|n| {
            n.title.to_lowercase().contains(&q)
                || n.file_name.to_lowercase().contains(&q)
                || n.snippet.to_lowercase().contains(&q)
        })
        .collect()
}

/// Count lines, words, and Unicode characters for the status bar.
pub fn stats(text: &str) -> DocStats {
    let lines = if text.is_empty() { 1 } else { text.lines().count().max(1) };
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    DocStats { lines, words, chars }
}

/// Parse Markdown into clean renderable blocks for Mímir's live preview pane.
pub fn parse_markdown(src: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_buf = String::new();
    let mut para_buf = String::new();

    let flush_para = |para: &mut String, out: &mut Vec<MdBlock>| {
        let trimmed = para.trim();
        if !trimmed.is_empty() {
            out.push(MdBlock::Paragraph(trimmed.to_string()));
        }
        para.clear();
    };

    for raw in src.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            flush_para(&mut para_buf, &mut blocks);
            if in_code {
                blocks.push(MdBlock::Code(code_buf.trim_end_matches('\n').to_string()));
                code_buf.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }
        if in_code {
            code_buf.push_str(raw);
            code_buf.push('\n');
            continue;
        }
        if trimmed.is_empty() {
            flush_para(&mut para_buf, &mut blocks);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Rule);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Heading(3, rest.trim().to_string()));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Heading(2, rest.trim().to_string()));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Heading(1, rest.trim().to_string()));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Quote(rest.trim().to_string()));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            flush_para(&mut para_buf, &mut blocks);
            blocks.push(MdBlock::Bullet(rest.trim().to_string()));
            continue;
        }
        if !para_buf.is_empty() {
            para_buf.push(' ');
        }
        para_buf.push_str(trimmed);
    }

    if in_code && !code_buf.is_empty() {
        blocks.push(MdBlock::Code(code_buf.trim_end_matches('\n').to_string()));
    }
    flush_para(&mut para_buf, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_notebook_orders_pins_first_and_filters() {
        let dir = std::env::temp_dir().join(format!("mimir-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("alpha.md"), "# First Heading\nBody snippet here").unwrap();
        fs::write(dir.join("beta.txt"), "Plain text note\nSecond line").unwrap();
        fs::write(dir.join("ignored.png"), "binary").unwrap();

        let mut pins = HashSet::new();
        pins.insert("beta.txt".to_string());
        write_pins(&dir, &pins);

        let notes = scan_notebook(&dir);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].file_name, "beta.txt");
        assert!(notes[0].pinned);
        assert_eq!(notes[1].title, "First Heading");
        assert_eq!(notes[1].snippet, "Body snippet here");

        assert_eq!(filter_notes(&notes, "heading").len(), 1);
        assert_eq!(filter_notes(&notes, "plain").len(), 1);
        assert_eq!(filter_notes(&notes, "missing").len(), 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_notes_are_plain_text() {
        let dir = std::env::temp_dir().join(format!("mimir-new-note-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let first = create_note(&dir).unwrap();
        let second = create_note(&dir).unwrap();
        assert_eq!(first.file_name().unwrap(), "Note.txt");
        assert_eq!(second.file_name().unwrap(), "Note 2.txt");
        assert!(valkyrie_core::note_names::is_placeholder(&second));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_cli_paths_and_file_uris() {
        assert_eq!(
            parse_cli_path("file:///home/astrid/My%20Notes/todo.txt"),
            Some(PathBuf::from("/home/astrid/My Notes/todo.txt"))
        );
        assert_eq!(parse_cli_path("/etc/hosts"), Some(PathBuf::from("/etc/hosts")));
        assert_eq!(parse_cli_path("--help"), None);
    }

    #[test]
    fn computes_stats_and_markdown_blocks() {
        let doc = "# Mímir\n\n> Wisdom from the well\n\n- Runes\n- Stories\n\n```rust\nfn main() {}\n```\n\n---\nFinal line.";
        let s = stats(doc);
        assert_eq!(s.lines, 13);
        assert!(s.words >= 12);
        let blocks = parse_markdown(doc);
        assert_eq!(blocks[0], MdBlock::Heading(1, "Mímir".into()));
        assert_eq!(blocks[1], MdBlock::Quote("Wisdom from the well".into()));
        assert_eq!(blocks[2], MdBlock::Bullet("Runes".into()));
        assert_eq!(blocks[4], MdBlock::Code("fn main() {}".into()));
        assert_eq!(blocks[5], MdBlock::Rule);
        assert_eq!(blocks[6], MdBlock::Paragraph("Final line.".into()));
    }
}
