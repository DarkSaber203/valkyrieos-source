//! Copying, moving, renaming and the trash. Used by Files, the desktop, Notes and the viewer.
//!
//! Transfers keep both names by default; Files can explicitly skip or replace (through Trash).

use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::dirs;

/// A name a file can be given: not empty, no path in it.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0') && name.len() <= 255
}

fn exists(path: &Path) -> bool {
    // A broken link still occupies its name.
    path.symlink_metadata().is_ok()
}

/// "notes.txt", then "notes (2).txt", "notes (3).txt"…
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    (1..)
        .map(|n| folder.join(numbered(name, n)))
        .find(|p| !exists(p))
        .expect("there is always a free number")
}

/// "a.txt", then "a (2).txt", "a (3).txt"... The extension stays at the end; a leading dot is
/// part of the name.
fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    format!("{stem} ({n}){extension}")
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, meta.permissions())
    } else if meta.is_file() {
        // create_new: never write over something that appeared in the meantime.
        let mut source = fs::File::open(from)?;
        let mut target = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
        io::copy(&mut source, &mut target)?;
        target.set_permissions(meta.permissions())
    } else {
        Err(io::Error::other("not a file or folder"))
    }
}

/// Copy a tree in cancellable chunks. `copied` counts file bytes and reports cumulative progress.
fn copy_tree_cancellable(
    from: &Path,
    to: &Path,
    cancelled: &std::sync::atomic::AtomicBool,
    copied: &mut u64,
    progress: &mut impl FnMut(u64),
) -> io::Result<()> {
    use std::io::{Read, Write};
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Transfer cancelled"));
    }
    let meta = from.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree_cancellable(&entry.path(), &to.join(entry.file_name()), cancelled, copied, progress)?;
        }
        fs::set_permissions(to, meta.permissions())
    } else if meta.is_file() {
        let mut source = fs::File::open(from)?;
        let mut target = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Transfer cancelled"));
            }
            let count = source.read(&mut buffer)?;
            if count == 0 { break; }
            target.write_all(&buffer[..count])?;
            *copied = copied.saturating_add(count as u64);
            progress(*copied);
        }
        target.set_permissions(meta.permissions())
    } else {
        Err(io::Error::other("not a file or folder"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    KeepBoth,
    Skip,
    Replace,
}

#[derive(Debug, Default)]
pub struct TransferReport {
    pub completed: Vec<(PathBuf, PathBuf)>,
    pub replaced: Vec<Trashed>,
    pub skipped: usize,
    pub errors: Vec<String>,
}

/// Find destination-name clashes before a transfer starts. A move to its current folder is a no-op.
pub fn transfer_conflicts(sources: &[PathBuf], folder: &Path, remove_source: bool) -> Vec<(PathBuf, PathBuf)> {
    sources
        .iter()
        .filter_map(|source| {
            if remove_source && source.parent().and_then(|parent| parent.canonicalize().ok()) == folder.canonicalize().ok() {
                return None;
            }
            let destination = folder.join(source.file_name()?);
            exists(&destination).then(|| (source.clone(), destination))
        })
        .collect()
}

fn transfer_cancellable_with_policy(
    from: &Path,
    folder: &Path,
    remove_source: bool,
    policy: ConflictPolicy,
    reserved: &HashSet<PathBuf>,
    cancelled: &std::sync::atomic::AtomicBool,
    copied: &mut u64,
    progress: &mut impl FnMut(u64),
) -> io::Result<Option<(PathBuf, Option<Trashed>)>> {
    let name = from.file_name().ok_or_else(|| io::Error::other("this cannot be copied"))?;
    let real_folder = folder.canonicalize()?;
    if from.symlink_metadata()?.is_dir() && real_folder.starts_with(from.canonicalize()?) {
        return Err(io::Error::other("a folder cannot go inside itself"));
    }
    if remove_source && from.parent().and_then(|parent| parent.canonicalize().ok()) == Some(real_folder) {
        return Ok(Some((from.to_path_buf(), None)));
    }

    let wanted = folder.join(name);
    let mut replaced = None;
    let to = if reserved.contains(&wanted) {
        // Two selected items can share a basename. Never let a later item in this same batch
        // replace an earlier result; unique destinations keep the batch undoable.
        free_name(folder, &name.to_string_lossy())
    } else if exists(&wanted) {
        // Replacing the source itself (copied into its own folder), or a folder the source is
        // inside, would put what is being copied into the Trash: keep both instead.
        let real_wanted = wanted.canonicalize().ok();
        let real_from = from.canonicalize().ok();
        let replaces_source = matches!((&real_wanted, &real_from), (Some(w), Some(f)) if f.starts_with(w));
        let policy = if replaces_source && policy == ConflictPolicy::Replace { ConflictPolicy::KeepBoth } else { policy };
        match policy {
            ConflictPolicy::KeepBoth => free_name(folder, &name.to_string_lossy()),
            ConflictPolicy::Skip => return Ok(None),
            ConflictPolicy::Replace => {
                replaced = trash_recorded(std::slice::from_ref(&wanted))
                    .map_err(io::Error::other)?
                    .into_iter()
                    .next();
                // If another process claimed the name after it was moved to Trash, preserve that
                // newcomer and use a numbered name rather than overwrite it.
                if exists(&wanted) { free_name(folder, &name.to_string_lossy()) } else { wanted }
            }
        }
    } else {
        wanted
    };

    if remove_source {
        match fs::rename(from, &to) {
            Ok(()) => {
                *copied = copied.saturating_add(folder_size(&to));
                progress(*copied);
                return Ok(Some((to, replaced)));
            }
            Err(e) if e.raw_os_error() == Some(18) => {}
            Err(e) => {
                if let Some(old) = replaced.take() { let _ = restore(&old); }
                return Err(e);
            }
        }
    }
    if let Err(e) = copy_tree_cancellable(from, &to, cancelled, copied, progress) {
        let _ = remove_tree(&to);
        if let Some(old) = replaced.take() { let _ = restore(&old); }
        return Err(e);
    }
    if remove_source {
        remove_source_after_copy(from, &to)?;
    }
    Ok(Some((to, replaced)))
}

/// Cancellable transfer with explicit conflict handling. Successful items and replaced Trash
/// records remain available to Undo even when another item in the batch fails.
pub fn transfer_all_cancellable_with_policy(
    sources: &[PathBuf],
    folder: &Path,
    remove_source: bool,
    policy: ConflictPolicy,
    cancelled: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(u64),
) -> TransferReport {
    let mut report = TransferReport::default();
    let _vault_guard = match crate::vaults::hold_for_transfer(sources, folder) {
        Ok(guard) => guard,
        Err(error) => { report.errors.push(error); return report; }
    };
    let mut copied = 0u64;
    let mut reserved = HashSet::new();
    for source in sources {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) { break; }
        match transfer_cancellable_with_policy(source, folder, remove_source, policy, &reserved, cancelled, &mut copied, &mut progress) {
            Ok(Some((to, replaced))) => {
                if to != *source || !remove_source { reserved.insert(to.clone()); }
                if let Some(replaced) = replaced { report.replaced.push(replaced); }
                report.completed.push((source.clone(), to));
            }
            Ok(None) => report.skipped += 1,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => break,
            Err(e) => report.errors.push(describe(source, &e)),
        }
    }
    report
}

/// Cancellable copy/move used by the Files operation panel. Name collisions retain the existing
/// safe "keep both" behavior; the callback receives cumulative bytes copied or moved. Each finished
/// item is returned with the source it came from, so an Undo puts every item back where it was.
pub fn transfer_all_cancellable(
    sources: &[PathBuf],
    folder: &Path,
    remove_source: bool,
    cancelled: &std::sync::atomic::AtomicBool,
    progress: impl FnMut(u64),
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let report = transfer_all_cancellable_with_policy(sources, folder, remove_source, ConflictPolicy::KeepBoth, cancelled, progress);
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        Ok(report.completed)
    } else if report.errors.is_empty() {
        Ok(report.completed)
    } else {
        Err(report.errors.join("\n"))
    }
}

fn remove_tree(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Removing a directory can fail after deleting some of its children. Keep the
/// completed destination copy: deleting it now could lose those children's data.
fn remove_source_after_copy(from: &Path, to: &Path) -> io::Result<()> {
    remove_tree(from).map_err(|error| io::Error::other(format!("{} {}: {error}",
        crate::i18n::tr("The copy was kept, but the original could not be fully removed. Copy location:"), to.display())))
}

fn describe(path: &Path, error: &io::Error) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    format!("{name}: {error}")
}

/// Put one file or folder into `folder`, copying or moving it. Returns where it went.
fn transfer(from: &Path, folder: &Path, remove_source: bool) -> io::Result<PathBuf> {
    let name = from.file_name().ok_or_else(|| io::Error::other("this cannot be copied"))?;
    let real_folder = folder.canonicalize()?;
    if from.symlink_metadata()?.is_dir() && real_folder.starts_with(from.canonicalize()?) {
        return Err(io::Error::other("a folder cannot go inside itself"));
    }
    // Moving something to where it already is does nothing.
    if remove_source && from.parent().and_then(|p| p.canonicalize().ok()) == Some(real_folder) {
        return Ok(from.to_path_buf());
    }
    let to = free_name(folder, &name.to_string_lossy());
    if remove_source {
        match fs::rename(from, &to) {
            Ok(()) => return Ok(to),
            // Another disk: copy, and delete only once the copy is complete.
            Err(e) if e.raw_os_error() == Some(18) => {}
            Err(e) => return Err(e),
        }
    }
    if let Err(e) = copy_tree(from, &to) {
        let _ = remove_tree(&to);
        return Err(e);
    }
    if remove_source {
        remove_source_after_copy(from, &to)?;
    }
    Ok(to)
}

/// Copy or move several things. Carries on past failures and reports them.
pub fn transfer_all(sources: &[PathBuf], folder: &Path, remove_source: bool) -> Result<Vec<PathBuf>, String> {
    let _vault_guard = crate::vaults::hold_for_transfer(sources, folder)?;
    let mut done = Vec::new();
    let mut failed = Vec::new();
    for source in sources {
        match transfer(source, folder, remove_source) {
            Ok(to) => done.push(to),
            Err(e) => failed.push(describe(source, &e)),
        }
    }
    if failed.is_empty() {
        Ok(done)
    } else {
        Err(failed.join("\n"))
    }
}

/// The size of a file, or of everything in a folder (links not followed). Very large trees stop
/// being counted after 200,000 entries rather than keep a thread busy for minutes.
pub fn folder_size(path: &Path) -> u64 {
    fn add(path: &Path, seen: &mut u32) -> u64 {
        let Ok(meta) = path.symlink_metadata() else { return 0 };
        *seen += 1;
        if !meta.is_dir() || *seen > 200_000 {
            return meta.len();
        }
        fs::read_dir(path).map(|entries| entries.flatten().map(|e| add(&e.path(), seen)).sum()).unwrap_or(0)
    }
    add(path, &mut 0)
}

/// A copy beside the original.
pub fn duplicate(path: &Path) -> Result<Vec<PathBuf>, String> {
    let folder = path.parent().ok_or("this cannot be copied")?;
    transfer_all(&[path.to_path_buf()], folder, false)
}

pub fn rename(path: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("That name cannot be used.".into());
    }
    let to = path.with_file_name(name);
    if to == path {
        return Ok(to);
    }
    if exists(&to) {
        return Err(format!("There is already something called “{name}” here."));
    }
    fs::rename(path, &to).map_err(|e| describe(path, &e))?;
    Ok(to)
}

pub fn new_folder(folder: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("That name cannot be used.".into());
    }
    let path = free_name(folder, name);
    fs::create_dir(&path).map_err(|e| describe(&path, &e))?;
    Ok(path)
}

pub fn new_file(folder: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("That name cannot be used.".into());
    }
    let path = free_name(folder, name);
    fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| describe(&path, &e))?;
    Ok(path)
}

pub fn delete_forever(paths: &[PathBuf]) -> Result<(), String> {
    let failed: Vec<String> =
        paths.iter().filter_map(|p| remove_tree(p).err().map(|e| describe(p, &e))).collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Endings that mean an archive, longest first so ".tar.gz" wins over ".gz".
pub const ARCHIVE_ENDINGS: [&str; 17] = [
    ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4", ".tgz", ".txz", ".tbz2", ".tar", ".zip", ".7z", ".rar",
    ".iso", ".cpio", ".jar", ".cab", ".xar",
];

pub fn archive_ending(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    ARCHIVE_ENDINGS.iter().copied().find(|e| lower.ends_with(e) && lower.len() > e.len())
}

pub fn is_archive(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| archive_ending(n).is_some())
}


// ---- The trash, laid out as freedesktop.org describes it

#[derive(Clone, Debug, PartialEq)]
pub struct Trashed {
    /// Where the thing is now.
    pub file: PathBuf,
    /// The note about where it came from.
    pub info: PathBuf,
    pub original: PathBuf,
    /// As written in the note: 2026-12-08T18:00:00
    pub deleted: String,
}

pub fn home_trash() -> PathBuf {
    dirs::data().join("Trash")
}

fn user_id() -> u32 {
    fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0)
}

/// The home trash, and the ones GIO makes at the top of other disks.
fn trash_folders() -> Vec<(PathBuf, PathBuf)> {
    let uid = user_id();
    let mut folders = vec![(home_trash(), PathBuf::from("/"))];
    for drive in crate::run::drives() {
        for trash in [drive.mount.join(format!(".Trash-{uid}")), drive.mount.join(".Trash").join(uid.to_string())] {
            if trash != folders[0].0 && trash.is_dir() {
                folders.push((trash, drive.mount.clone()));
            }
        }
    }
    folders
}

/// Undo the %XX escaping used in the Path line of a trash note.
fn unescape(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(value)) => {
                out.push(value);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

fn read_note(text: &str, top: &Path) -> Option<(PathBuf, String)> {
    use std::path::Component;
    let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key));
    let bytes = unescape(value("Path=")?);
    if bytes.is_empty() || bytes.contains(&0) {
        return None;
    }
    let raw = PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes));
    // Never allow `..` components in a .trashinfo note (e.g. crafted USB drive trying to restore into ~/.bashrc).
    if raw.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    // Notes on other disks must stay relative to that disk's mount point, never absolute paths elsewhere.
    let path = if top == Path::new("/") {
        if raw.is_absolute() { raw } else { top.join(raw) }
    } else {
        if raw.is_absolute() {
            return None;
        }
        top.join(raw)
    };
    Some((path, value("DeletionDate=").unwrap_or_default().to_string()))
}

fn listed(trash: &Path, top: &Path) -> Vec<Trashed> {
    fs::read_dir(trash.join("files"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let mut name = entry.file_name();
            name.push(".trashinfo");
            let info = trash.join("info").join(name);
            let note = fs::read_to_string(&info).ok().and_then(|t| read_note(&t, top));
            let (original, deleted) =
                note.unwrap_or_else(|| (dirs::home().join(entry.file_name()), String::new()));
            Trashed { file: entry.path(), info, original, deleted }
        })
        .collect()
}

/// Percent-escape a path for a trash note or a file:// address: bytes other than letters, digits,
/// `/` and `-_.~` become %XX.
pub fn escape(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A file's address, as other programs (and the recent files list) want it.
pub fn file_uri(path: &Path) -> String {
    format!("file://{}", escape(path))
}

/// The path of a file:// address.
pub fn path_of_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = unescape(rest);
    Some(PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes)))
}

/// The deepest mount point above a path.
fn mount_top(path: &Path) -> PathBuf {
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    mounts
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(|m| PathBuf::from(String::from_utf8_lossy(&unescape_octal(m)).into_owned()))
        .filter(|m| path.starts_with(m))
        .max_by_key(|m| m.as_os_str().len())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// /proc/mounts writes a space as \040.
fn unescape_octal(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let digits = bytes.get(i + 1..i + 4).and_then(|d| std::str::from_utf8(d).ok());
        match (bytes[i], digits.and_then(|d| u8::from_str_radix(d, 8).ok())) {
            (b'\\', Some(value)) => {
                out.push(value);
                i += 4;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

/// Where something on another disk goes: that disk's shared `.Trash/<uid>` if it is set up
/// safely (a sticky folder, not a link), else its `.Trash-<uid>`.
fn other_disk_trash(top: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let uid = user_id();
    let shared = top.join(".Trash");
    if let Ok(meta) = shared.symlink_metadata() {
        if meta.is_dir() && meta.permissions().mode() & 0o1000 != 0 {
            let own = shared.join(uid.to_string());
            if fs::DirBuilder::new().recursive(true).mode(0o700).create(&own).is_ok() {
                return Ok(own);
            }
        }
    }
    let own = top.join(format!(".Trash-{uid}"));
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&own)?;
    Ok(own)
}

fn now_text() -> String {
    match crate::run::local_time() {
        Some(t) => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            t.tm_year + 1900,
            t.tm_mon + 1,
            t.tm_mday,
            t.tm_hour,
            t.tm_min,
            t.tm_sec
        ),
        None => String::new(),
    }
}

/// Move one thing to the trash of the disk it is on; `home` is the home trash.
fn trash_one(path: &Path, home: &Path) -> io::Result<Trashed> {
    if crate::vaults::is_private_path(path) {
        return Err(io::Error::other(crate::i18n::tr("Vault items cannot go to Trash. Move them out of the vault or use Delete permanently.")));
    }
    let meta = path.symlink_metadata()?;
    // The folder it is in, with links resolved, but not the thing itself (it may be a link).
    let parent = path.parent().ok_or_else(|| io::Error::other("this cannot be moved to the trash"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("this cannot be moved to the trash"))?;
    let path = parent.canonicalize()?.join(name);
    let name = name.to_string_lossy().into_owned();
    fs::create_dir_all(home.join("files"))?;
    fs::create_dir_all(home.join("info"))?;
    let (trash, noted) = if fs::metadata(home.join("files"))?.dev() == meta.dev() {
        (home.to_path_buf(), path.clone())
    } else {
        let top = mount_top(&path);
        let trash = other_disk_trash(&top)?;
        fs::create_dir_all(trash.join("files"))?;
        fs::create_dir_all(trash.join("info"))?;
        // Notes on other disks hold paths from the top of the disk, so it can be mounted elsewhere.
        let relative = path.strip_prefix(&top).map(Path::to_path_buf).unwrap_or_else(|_| path.clone());
        (trash, relative)
    };
    let deleted = now_text();
    let note = format!("[Trash Info]\nPath={}\nDeletionDate={deleted}\n", escape(&noted));
    // A name free in both halves. The note is made first, with create_new, which claims the name.
    for n in 1.. {
        let candidate = numbered(&name, n);
        let target = trash.join("files").join(&candidate);
        let info = trash.join("info").join(format!("{candidate}.trashinfo"));
        if exists(&target) {
            continue;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(note.as_bytes())?;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        fs::rename(&path, &target).inspect_err(|_| {
            let _ = fs::remove_file(&info);
        })?;
        return Ok(Trashed { file: target, info, original: path, deleted });
    }
    unreachable!("there is always a free number")
}

/// Move things to the trash. Carries on past failures and reports them.
pub fn trash_recorded(paths: &[PathBuf]) -> Result<Vec<Trashed>, String> {
    let mut moved = Vec::new();
    let failed: Vec<String> = paths.iter().filter_map(|p| match trash_one(p, &home_trash()) {
        Ok(item) => { moved.push(item); None }
        Err(e) => Some(describe(p, &e)),
    }).collect();
    if failed.is_empty() {
        Ok(moved)
    } else {
        Err(failed.join("\n"))
    }
}

pub fn trash(paths: &[PathBuf]) -> Result<(), String> {
    trash_recorded(paths).map(|_| ())
}

/// Everything in the trash, most recently deleted first.
pub fn trashed() -> Vec<Trashed> {
    let mut all: Vec<Trashed> = trash_folders().iter().flat_map(|(t, top)| listed(t, top)).collect();
    all.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.original.cmp(&b.original)));
    all
}

pub fn trash_is_empty() -> bool {
    trash_folders()
        .iter()
        .all(|(t, _)| fs::read_dir(t.join("files")).map_or(true, |mut d| d.next().is_none()))
}

/// Put something back where it was, under a new name if that one is taken.
pub fn restore(item: &Trashed) -> Result<PathBuf, String> {
    let folder = item.original.parent().ok_or("the original place is unknown")?;
    fs::create_dir_all(folder).map_err(|e| describe(folder, &e))?;
    let name = item.original.file_name().ok_or("the original name is unknown")?;
    let to = free_name(folder, &name.to_string_lossy());
    if fs::rename(&item.file, &to).is_err() {
        // Across disks.
        copy_tree(&item.file, &to).map_err(|e| describe(&item.original, &e))?;
        remove_tree(&item.file).map_err(|e| describe(&item.file, &e))?;
    }
    let _ = fs::remove_file(&item.info);
    Ok(to)
}

pub fn remove_from_trash(item: &Trashed) -> Result<(), String> {
    remove_tree(&item.file).map_err(|e| describe(&item.original, &e))?;
    let _ = fs::remove_file(&item.info);
    Ok(())
}

pub fn empty_trash() -> Result<(), String> {
    let failed: Vec<String> = trashed().iter().filter_map(|item| remove_from_trash(item).err()).collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Permanently remove Trash entries older than the requested number of days.
/// A zero-day limit is deliberately disabled; malformed trash metadata is always left alone.
pub fn empty_trash_older_than(days: u32) -> Result<usize, String> {
    if days == 0 { return Ok(0); }
    let cutoff = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(u64::from(days) * 86_400))
        .unwrap_or(std::time::UNIX_EPOCH);
    let mut removed = 0;
    let mut failures = Vec::new();
    for item in trashed() {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_isdst = -1;
        let Ok(date) = std::ffi::CString::new(item.deleted.as_bytes()) else { continue };
        let Ok(format) = std::ffi::CString::new("%Y-%m-%dT%H:%M:%S") else { continue };
        // SAFETY: both strings are NUL terminated and `tm` is writable plain data.
        let parsed = unsafe { libc::strptime(date.as_ptr(), format.as_ptr(), &mut tm) };
        if parsed.is_null() { continue; }
        // SAFETY: `tm` was initialized above and populated by strptime.
        let epoch = unsafe { libc::mktime(&mut tm) };
        if epoch < 0 { continue; }
        let deleted = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(epoch as u64);
        if deleted < cutoff {
            match remove_from_trash(&item) {
                Ok(()) => removed += 1,
                Err(error) => failures.push(error),
            }
        }
    }
    if failures.is_empty() { Ok(removed) } else { Err(failures.join("\n")) }
}

// ---- Cut and copy

/// What was last cut or copied. A file, not the Wayland clipboard: the desktop never has
/// keyboard focus, which setting the clipboard needs.
fn clipboard_file() -> PathBuf {
    dirs::runtime().join("valkyrie-clipboard")
}

pub fn set_clipboard(paths: &[PathBuf], cut: bool) {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    let mut text = if cut { b"cut\0".to_vec() } else { b"copy\0".to_vec() };
    for path in paths {
        text.extend_from_slice(path.as_os_str().as_bytes());
        text.push(0);
    }
    let path = clipboard_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&path);
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(&text));
    if let Err(e) = written {
        eprintln!("could not remember what was copied: {e}");
    }
}

fn parse_clipboard(data: &[u8]) -> (Vec<PathBuf>, bool) {
    use std::os::unix::ffi::OsStrExt;
    let mut parts = data.split(|b| *b == 0).filter(|p| !p.is_empty());
    let cut = parts.next() == Some(b"cut");
    (parts.map(|p| PathBuf::from(std::ffi::OsStr::from_bytes(p))).collect(), cut)
}

/// The cut or copied things that still exist, and whether they were cut.
pub fn clipboard() -> (Vec<PathBuf>, bool) {
    let (mut paths, cut) = parse_clipboard(&fs::read(clipboard_file()).unwrap_or_default());
    paths.retain(|p| exists(p));
    (paths, cut)
}

pub fn can_paste() -> bool {
    !clipboard().0.is_empty()
}

/// Clear the private clipboard record after a successful cut-paste.
pub fn clear_clipboard() {
    let _ = fs::remove_file(clipboard_file());
}

/// Paste into a folder. A cut can only be pasted once.
pub fn paste(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let (paths, cut) = clipboard();
    let result = transfer_all(&paths, folder, cut);
    if cut && result.is_ok() {
        let _ = fs::remove_file(clipboard_file());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_original_cleanup_keeps_the_completed_copy() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("move-cleanup");
        let original = root.join("original");
        let kept = original.join("protected");
        fs::create_dir_all(&kept).unwrap();
        fs::write(kept.join("document"), "only surviving copy must stay").unwrap();
        let copy = root.join("copy");
        copy_tree(&original, &copy).unwrap();
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o500)).unwrap();
        let error = if unsafe { libc::geteuid() } == 0 {
            // Root can unlink read-only children; a vanished source still exercises
            // a cleanup failure without depending on root's permission bypass.
            remove_source_after_copy(&root.join("vanished"), &copy).unwrap_err()
        } else {
            remove_source_after_copy(&original, &copy).unwrap_err()
        };
        assert_eq!(fs::read_to_string(copy.join("protected/document")).unwrap(), "only surviving copy must stay");
        assert!(error.to_string().contains(&copy.display().to_string()));
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o700)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn skip_leaves_clashes_and_replace_never_trashes_what_is_being_copied() {
        use std::sync::atomic::AtomicBool;
        let root = scratch("policy");
        let go = AtomicBool::new(false);
        fs::write(root.join("a.txt"), "aaaa").unwrap();
        fs::create_dir_all(root.join("x")).unwrap();
        fs::write(root.join("x/x"), "inner").unwrap();
        let to = root.join("to");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("a.txt"), "old").unwrap();

        // Skip: the clash is left alone and counted.
        let report = transfer_all_cancellable_with_policy(&[root.join("a.txt")], &to, false, ConflictPolicy::Skip, &go, |_| {});
        assert_eq!((report.skipped, report.completed.len()), (1, 0));
        assert_eq!(fs::read_to_string(to.join("a.txt")).unwrap(), "old");

        // Replace a file with itself (copied into its own folder): both kept, nothing trashed.
        let report = transfer_all_cancellable_with_policy(&[root.join("a.txt")], &root, false, ConflictPolicy::Replace, &go, |_| {});
        assert!(report.replaced.is_empty() && report.errors.is_empty());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "aaaa");
        assert_ne!(report.completed[0].1, root.join("a.txt"));

        // Replace the folder the source is in (x/x moved up beside x): both kept, nothing trashed.
        let report = transfer_all_cancellable_with_policy(&[root.join("x/x")], &root, true, ConflictPolicy::Replace, &go, |_| {});
        assert!(report.replaced.is_empty() && report.errors.is_empty(), "{report:?}");
        assert!(root.join("x").is_dir());
        assert_eq!(fs::read_to_string(&report.completed[0].1).unwrap(), "inner");
        let _ = fs::remove_dir_all(&root);
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vk-fileops-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn cancellable_transfers_pair_each_item_with_its_source() {
        use std::sync::atomic::AtomicBool;
        let root = scratch("cancellable");
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(from.join("album")).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("a.txt"), "aaaa").unwrap();
        fs::write(from.join("album/b.txt"), "bb").unwrap();
        fs::write(to.join("a.txt"), "old").unwrap();
        let sources = [from.join("a.txt"), from.join("missing.txt"), from.join("album")];
        let go = AtomicBool::new(false);
        let mut seen = 0;

        // Copy: a clash keeps both, a missing item fails alone, and the bytes are counted.
        let error = transfer_all_cancellable(&sources, &to, false, &go, |done| seen = done).unwrap_err();
        assert!(error.contains("missing.txt"));
        assert_eq!(seen, 6);
        assert_eq!(fs::read_to_string(to.join("a.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(to.join("album/b.txt")).unwrap(), "bb");

        // Move: each result names its own source, even with a failure between them.
        fs::remove_dir_all(&to).unwrap();
        fs::create_dir_all(&to).unwrap();
        let moved = transfer_all_cancellable(&[from.join("a.txt"), from.join("album")], &to, true, &go, |_| {}).unwrap();
        assert_eq!(moved, vec![(from.join("a.txt"), to.join("a.txt")), (from.join("album"), to.join("album"))]);
        assert!(!from.join("a.txt").exists() && !from.join("album").exists());

        // Cancelled before it starts: nothing is copied and the originals stay.
        let stop = AtomicBool::new(true);
        let none = transfer_all_cancellable(&[to.join("a.txt")], &from, false, &stop, |_| {}).unwrap();
        assert!(none.is_empty());
        assert!(to.join("a.txt").exists() && !from.join("a.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn addresses_and_trash_notes() {
        let path = Path::new("/home/me/My file #1.txt");
        assert_eq!(file_uri(path), "file:///home/me/My%20file%20%231.txt");
        assert_eq!(path_of_uri(&file_uri(path)).as_deref(), Some(path));
        assert_eq!(unescape_octal("/run/media/me/My\\040Disk"), b"/run/media/me/My Disk");
    }

    #[test]
    fn trashing_and_restoring() {
        // A trash of its own, so the real one is never touched.
        let root = scratch("trashing");
        let home = root.join("Trash");
        for _ in 0..2 {
            fs::write(root.join("note.txt"), "x").unwrap();
            trash_one(&root.join("note.txt"), &home).unwrap();
        }
        let mut found = listed(&home, Path::new("/"));
        found.sort_by(|a, b| a.file.cmp(&b.file));
        let names: Vec<String> = found.iter().map(|t| t.file.file_name().unwrap().to_string_lossy().into()).collect();
        assert_eq!(names, ["note (2).txt", "note.txt"]);
        let file = root.canonicalize().unwrap().join("note.txt");
        assert!(found.iter().all(|t| t.original == file && !t.deleted.is_empty()));
        assert_eq!(restore(&found[1]).unwrap(), file);
        assert_eq!(restore(&found[0]).unwrap(), file.with_file_name("note (2).txt"));
        assert!(listed(&home, Path::new("/")).is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn taken_names_get_numbers() {
        let root = scratch("names");
        for name in ["a.txt", ".hidden", "folder"] {
            fs::write(root.join(name), "x").unwrap();
        }
        assert_eq!(free_name(&root, "b.txt"), root.join("b.txt"));
        assert_eq!(free_name(&root, "a.txt"), root.join("a (2).txt"));
        assert_eq!(free_name(&root, ".hidden"), root.join(".hidden (2)"));
        assert_eq!(free_name(&root, "folder"), root.join("folder (2)"));
        assert!(!valid_name("a/b") && !valid_name("..") && !valid_name("") && valid_name("a b.txt"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn copy_and_move_never_overwrite() {
        let root = scratch("copy");
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(from.join("inner")).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("inner/note"), "new").unwrap();
        fs::write(to.join("from"), "keep me").unwrap();

        let done = transfer_all(std::slice::from_ref(&from), &to, false).unwrap();
        assert_eq!(done, [to.join("from (2)")]);
        assert_eq!(fs::read_to_string(to.join("from")).unwrap(), "keep me");
        assert_eq!(fs::read_to_string(to.join("from (2)/inner/note")).unwrap(), "new");
        assert!(from.exists());

        let done = transfer_all(std::slice::from_ref(&from), &to, true).unwrap();
        assert_eq!(done, [to.join("from (3)")]);
        assert!(!from.exists());

        let folder = to.join("from (3)");
        assert!(transfer_all(std::slice::from_ref(&folder), &folder.join("inner"), false).is_err());
        // Moving to the same folder changes nothing.
        assert_eq!(transfer_all(std::slice::from_ref(&folder), &to, true).unwrap(), [folder.clone()]);
        assert!(rename(&folder, "from").is_err());
        assert_eq!(rename(&folder, "renamed").unwrap(), to.join("renamed"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_notes_and_restore() {
        let root = scratch("trash");
        let trash = root.join("Trash");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        let original = root.join("home/My file%.txt");
        fs::write(trash.join("files/My file%.txt"), "data").unwrap();
        let escaped = original.to_string_lossy().replace('%', "%25").replace(' ', "%20");
        fs::write(
            trash.join("info/My file%.txt.trashinfo"),
            format!("[Trash Info]\nPath={escaped}\nDeletionDate=2026-12-08T10:00:00\n"),
        )
        .unwrap();
        let items = listed(&trash, Path::new("/"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original, original);
        assert_eq!(restore(&items[0]).unwrap(), original);
        assert_eq!(fs::read_to_string(&original).unwrap(), "data");
        assert!(listed(&trash, Path::new("/")).is_empty() && !items[0].info.exists());
        assert_eq!(read_note("Path=a/b", Path::new("/mnt/usb")).unwrap().0, Path::new("/mnt/usb/a/b"));
        assert!(read_note("Path=../escape", Path::new("/mnt/usb")).is_none());
        assert!(read_note("Path=/home/user/.bashrc", Path::new("/mnt/usb")).is_none());
        assert!(read_note("Path=/home/user/../etc/passwd", Path::new("/")).is_none());
        assert!(read_note("Path=a%00b", Path::new("/mnt/usb")).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn clipboard_text() {
        let (paths, cut) = parse_clipboard(b"cut\0/a b\0/c\nd\0");
        assert!(cut);
        assert_eq!(paths, [PathBuf::from("/a b"), PathBuf::from("/c\nd")]);
        assert_eq!(parse_clipboard(b""), (Vec::new(), false));
    }
}
