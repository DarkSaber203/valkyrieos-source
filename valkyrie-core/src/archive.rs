//! Archive operations (list, unpack, pack) using `bsdtar`, with no toolkit dependencies.
//!
//! `bsdtar` refuses member names starting with `/` or climbing out with `..`, so unpacking an
//! archive cannot write outside the target folder.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::fileops::archive_ending;

/// What can be made, as (ending, name shown).
pub const FORMATS: [(&str, &str); 4] = [
    (".zip", "Zip (opens anywhere)"),
    (".tar.gz", "Tar + Gzip"),
    (".tar.xz", "Tar + XZ (smaller)"),
    (".7z", "7-Zip"),
];

/// The name of the folder an archive unpacks into: its name without the ending.
pub fn folder_name(archive: &Path) -> String {
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match archive_ending(&name) {
        Some(ending) => name[..name.len() - ending.len()].to_string(),
        None => name,
    }
}

/// A path that does not exist yet: this one, or with " 2", " 3" and so on after the name.
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{name} {n}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// What to call the archive made from these: the one thing's name, else the folder's.
pub fn archive_name(paths: &[PathBuf]) -> String {
    let one = |p: &PathBuf| p.file_stem().map(|n| n.to_string_lossy().into_owned());
    match paths {
        [only] => one(only).unwrap_or_else(|| "Archive".into()),
        [first, ..] => first
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive".into()),
        [] => "Archive".into(),
    }
}

/// The names `bsdtar -tf` printed, without blank lines.
pub fn listing(output: &str) -> Vec<String> {
    output.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).map(String::from).collect()
}

pub fn absolute(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(path))
}

fn safe_archive_arg(path: &Path) -> PathBuf {
    if path == Path::new("-") {
        PathBuf::from("./-")
    } else {
        path.to_path_buf()
    }
}

/// List what is inside an archive using `bsdtar -tf`.
pub fn list(archive: &Path) -> Result<Vec<String>, String> {
    let result = Command::new("bsdtar")
        .arg("-tf")
        .arg(safe_archive_arg(archive))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("bsdtar could not be started: {e}"))?;
    if result.status.success() {
        Ok(listing(&String::from_utf8_lossy(&result.stdout)))
    } else {
        Err(String::from_utf8_lossy(&result.stderr).trim().to_string())
    }
}

/// Unpack into a new folder beside the archive. Gives the folder, or what went wrong.
pub fn extract(archive: &Path) -> Result<PathBuf, String> {
    let folder = unique(&archive.with_file_name(folder_name(archive)));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    // bsdtar refuses names that start with "/" or climb out with "..", so an archive cannot
    // write outside the folder; --no-same-owner avoids preserving foreign ownership.
    let result = Command::new("bsdtar")
        .args(["--no-same-owner", "-xf"])
        .arg(safe_archive_arg(archive))
        .arg("-C")
        .arg(&folder)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("bsdtar could not be started: {e}"))?;
    if result.status.success() {
        Ok(folder)
    } else {
        let _ = std::fs::remove_dir(&folder);
        Err(String::from_utf8_lossy(&result.stderr).trim().to_string())
    }
}

/// Pack paths into `target`, whose ending picks the format.
pub fn compress(paths: &[PathBuf], target: &Path) -> Result<(), String> {
    let Some(parent) = paths.first().and_then(|p| p.parent()) else {
        return Err("Nothing to pack.".into());
    };
    let mut command = Command::new("bsdtar");
    command.arg("-a").arg("-cf").arg(target).arg("-C").arg(parent);
    for path in paths {
        // Names are given relative to the folder. "./" keeps one that starts with "-" a name and
        // not an option, and is left off otherwise so the archive's own names stay plain.
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        command.arg(if name.starts_with('-') { format!("./{name}") } else { name });
    }
    let result = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("bsdtar could not be started: {e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(target);
        Err(String::from_utf8_lossy(&result.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fileops::is_archive;

    #[test]
    fn knows_archives_and_their_folder_names() {
        assert!(is_archive(Path::new("/a/Photos.zip")) && is_archive(Path::new("x.TAR.GZ")));
        assert!(!is_archive(Path::new("notes.txt")) && !is_archive(Path::new(".zip")));
        assert_eq!(folder_name(Path::new("/a/backup.tar.xz")), "backup");
        assert_eq!(folder_name(Path::new("/a/my.photos.zip")), "my.photos");
    }

    #[test]
    fn names_the_new_archive_from_what_is_in_it() {
        assert_eq!(archive_name(&[PathBuf::from("/home/me/Report.odt")]), "Report");
        assert_eq!(
            archive_name(&[PathBuf::from("/home/me/Trip/a.jpg"), PathBuf::from("/home/me/Trip/b.jpg")]),
            "Trip"
        );
        assert_eq!(archive_name(&[]), "Archive");
    }

    #[test]
    fn listing_skips_blank_lines() {
        assert_eq!(listing("a/\na/b.txt\r\n\n"), ["a/", "a/b.txt"]);
    }

    #[test]
    fn a_name_is_never_reused() {
        let folder = std::env::temp_dir().join(format!("archive-test-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("data")).unwrap();
        std::fs::create_dir_all(folder.join("data 2")).unwrap();
        assert_eq!(unique(&folder.join("data")), folder.join("data 3"));
        assert_eq!(unique(&folder.join("fresh")), folder.join("fresh"));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// The real thing, when `bsdtar` is on this computer.
    #[test]
    fn packs_and_unpacks_a_folder() {
        if Command::new("bsdtar").arg("--version").output().is_err() {
            return;
        }
        let root = std::env::temp_dir().join(format!("archive-round-{}", std::process::id()));
        let source = root.join("stuff");
        std::fs::create_dir_all(source.join("inner")).unwrap();
        std::fs::write(source.join("inner/-odd name.txt"), b"hello").unwrap();
        for ending in [".zip", ".tar.gz", ".7z"] {
            let target = root.join(format!("stuff{ending}"));
            compress(std::slice::from_ref(&source), &target).unwrap_or_else(|e| panic!("{ending}: {e}"));
            let out = extract(&target).unwrap();
            assert_eq!(std::fs::read(out.join("stuff/inner/-odd name.txt")).unwrap(), b"hello", "{ending}");
        }
        // A name that looks like an option still counts as a name, and the archive's own names
        // carry no "./".
        let odd = root.join("-rf");
        std::fs::write(&odd, b"x").unwrap();
        let target = root.join("odd.zip");
        compress(std::slice::from_ref(&odd), &target).unwrap();
        assert_eq!(list(&target).unwrap(), ["./-rf"]);
        let target = root.join("plain.zip");
        compress(std::slice::from_ref(&source), &target).unwrap();
        assert!(list(&target).unwrap().iter().all(|n| n.starts_with("stuff")));
        let _ = std::fs::remove_dir_all(root);
    }
}
