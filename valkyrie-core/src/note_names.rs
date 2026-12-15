//! How a note in `Documents/Notes` gets its file name, shared by Notes (`valkyrie-notes`) and
//! Mímir so the two agree: a new note is a `.txt` file named after its first words.

use std::path::{Path, PathBuf};

/// The first line with something on it, which is what a note is called.
pub fn title_of(text: &str) -> String {
    text.lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(60)
        .collect()
}

/// A file name made from a title: letters, digits, spaces, `-` and `_` only.
pub fn file_stem(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.chars().take(40).collect();
    if clean.is_empty() { "Note".into() } else { clean }
}

/// A `.txt` name in `folder` for a note with this title that is not taken.
pub fn free_path(folder: &Path, title: &str) -> PathBuf {
    free_path_with(folder, title, "txt")
}

fn free_path_with(folder: &Path, title: &str, extension: &str) -> PathBuf {
    let stem = file_stem(title);
    let first = folder.join(format!("{stem}.{extension}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| folder.join(format!("{stem} {n}.{extension}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Whether a file name is one given to a brand-new, still empty note (`Note.txt`, `Note 3.txt`,
/// or Mímir's older `note-1765…md`): such a note takes its title's name when first saved.
pub fn is_placeholder(path: &Path) -> bool {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let numbered = |rest: &str| rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-');
    stem.strip_prefix("Note").is_some_and(numbered) || stem.strip_prefix("note-").is_some_and(numbered)
}

/// A note is named when it is first saved, which may be after only half a title was typed. This
/// is the better name once the whole title is there, or None to leave it. Names that do not start
/// the title (renamed in Files, or numbered) are left alone; a placeholder name always takes the
/// title. The note keeps its extension (older notes are `.md`).
pub fn settled_path(path: &Path, text: &str) -> Option<PathBuf> {
    let title = title_of(text);
    if title.is_empty() {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let want = file_stem(&title);
    let extension = path.extension().map_or("txt".into(), |e| e.to_string_lossy().into_owned());
    let half_typed = want.len() > stem.len() && want.starts_with(&stem);
    let folder = path.parent()?;
    (half_typed || (is_placeholder(path) && want != stem)).then(|| free_path_with(folder, &title, &extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_called_by_its_first_line() {
        assert_eq!(title_of("\n\n# Shopping list\neggs\nmilk"), "Shopping list");
        assert_eq!(title_of("   "), "");
        assert_eq!(title_of(&"x".repeat(100)).len(), 60);
    }

    #[test]
    fn file_names_are_plain_txt_and_never_reused() {
        assert_eq!(file_stem("Plan: Q1 / Q2?"), "Plan Q1 Q2");
        assert_eq!(file_stem("///"), "Note");
        assert_eq!(file_stem(""), "Note");
        let dir = std::env::temp_dir().join(format!("valkyrie-note-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "Plan");
        assert_eq!(first.file_name().unwrap(), "Plan.txt");
        std::fs::write(&first, "Plan").unwrap();
        assert_eq!(free_path(&dir, "Plan").file_name().unwrap(), "Plan 2.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_settle_once_the_title_is_typed() {
        let dir = std::env::temp_dir().join(format!("valkyrie-note-settle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let half = dir.join("call the.txt");
        let better = settled_path(&half, "call the dentist tomorrow").unwrap();
        assert_eq!(better.file_name().unwrap(), "call the dentist tomorrow.txt");
        assert_eq!(settled_path(&better, "call the dentist tomorrow"), None);
        assert_eq!(settled_path(&dir.join("Dentist.txt"), "call the dentist"), None);
        assert_eq!(settled_path(&dir.join("Plan 2.txt"), "Plan"), None);
        // Older Markdown notes keep their extension.
        assert_eq!(settled_path(&dir.join("call.md"), "call mum").unwrap().file_name().unwrap(), "call mum.md");
        // Placeholders take the title, empty notes keep theirs.
        assert_eq!(settled_path(&dir.join("Note.txt"), "Ideas for the trip").unwrap().file_name().unwrap(), "Ideas for the trip.txt");
        assert_eq!(settled_path(&dir.join("note-1765432100.md"), "Ideas").unwrap().file_name().unwrap(), "Ideas.md");
        assert_eq!(settled_path(&dir.join("Note 3.txt"), "   "), None);
        assert!(!is_placeholder(&dir.join("Notes about cats.txt")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
