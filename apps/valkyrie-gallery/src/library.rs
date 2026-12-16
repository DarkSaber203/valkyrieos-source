//! Baldr's photo library: the folders it watches, an SQLite index of their pictures
//! (`~/.local/share/valkyrie/gallery.db`), favourites and albums, and the scan that keeps the
//! index in step with the disk. Nothing here touches the pictures themselves.

use std::{
    collections::HashMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rusqlite::{params, Connection, OptionalExtension};

use crate::meta::{self, Meta};

/// File endings Baldr shows (standard raster, AVIF/HEIC, SVG, and camera RAW).
pub const PICTURE_ENDINGS: [&str; 26] = [
    "jpg", "jpeg", "jpe", "png", "webp", "gif", "bmp", "tif", "tiff", "jfif",
    "avif", "heic", "heif",
    "svg", "svgz",
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "raf", "orf", "rw2", "pef", "srw",
];

/// Common local video formats. Baldr renders playback in its own video viewer through shared libmpv.
pub const VIDEO_ENDINGS: [&str; 18] = [
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "mpeg", "mpg", "m2v", "mts", "m2ts", "wmv", "flv", "3gp", "3g2", "ogv", "ts", "vob",
];

pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURE_ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_media(path: &Path) -> bool {
    is_picture(path) || is_video(path)
}

/// One picture in the index.
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    pub path: PathBuf,
    /// The file's change time and size, to tell when it needs reading again.
    pub mtime: i64,
    pub size: u64,
    pub meta: Meta,
    /// When it was taken (from EXIF), else when the file last changed.
    pub taken: i64,
    pub favorite: bool,
    /// Hidden from the main timeline but kept in the separate Archive view.
    pub archived: bool,
    /// Persistent clockwise quarter turns (0..=3) saved in the gallery database.
    pub rotation: u8,
    /// Videos appear in the gallery timeline and play in Baldr's in-app viewer.
    pub video: bool,
}

impl Photo {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn folder(&self) -> PathBuf {
        self.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation % 2 == 1 {
            (self.meta.height, self.meta.width)
        } else {
            (self.meta.width, self.meta.height)
        }
    }
}

pub struct Album {
    pub id: i64,
    pub name: String,
    pub count: usize,
    /// The newest picture in it, for its cover.
    pub cover: Option<PathBuf>,
}

/// `~/Pictures`, or wherever user-dirs.dirs puts pictures.
pub fn pictures_folder() -> PathBuf {
    valkyrie_core::dirs::user_dir("PICTURES").unwrap_or_else(|| valkyrie_core::dirs::home().join("Pictures"))
}

pub fn database_file() -> PathBuf {
    valkyrie_core::dirs::data().join("valkyrie").join("gallery.db")
}

pub struct Library {
    db: Connection,
}

impl Library {
    pub fn open(file: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::with(Connection::open(file)?)
    }

    #[cfg(test)]
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> rusqlite::Result<Self> {
        // The window and the scan each have a connection; one waits while the other writes.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA secure_delete=ON;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS photos (
                 path TEXT PRIMARY KEY,
                 mtime INTEGER NOT NULL,
                 size INTEGER NOT NULL,
                 width INTEGER NOT NULL DEFAULT 0,
                 height INTEGER NOT NULL DEFAULT 0,
                 taken INTEGER NOT NULL,
                 exif_taken INTEGER,
                 camera TEXT NOT NULL DEFAULT '',
                 lens TEXT NOT NULL DEFAULT '',
                 exposure TEXT NOT NULL DEFAULT '',
                 aperture TEXT NOT NULL DEFAULT '',
                 iso TEXT NOT NULL DEFAULT '',
                 focal TEXT NOT NULL DEFAULT '',
                 favorite INTEGER NOT NULL DEFAULT 0,
                 rotation INTEGER NOT NULL DEFAULT 0,
                 video INTEGER NOT NULL DEFAULT 0,
                 archived INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS albums (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS album_photos (
                 album INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
                 path TEXT NOT NULL,
                 PRIMARY KEY (album, path)
             );",
        )?;
        // Upgrade existing databases that lack the `rotation` column.
        let _ = db.execute("ALTER TABLE photos ADD COLUMN rotation INTEGER NOT NULL DEFAULT 0", []);
        let _ = db.execute("ALTER TABLE photos ADD COLUMN video INTEGER NOT NULL DEFAULT 0", []);
        let _ = db.execute("ALTER TABLE photos ADD COLUMN archived INTEGER NOT NULL DEFAULT 0", []);
        Ok(Self { db })
    }

    // ---- Folders

    /// The folders watched; `~/Pictures` the first time.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut statement = match self.db.prepare("SELECT path FROM folders ORDER BY path") {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let found: Vec<PathBuf> = statement
            .query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().map(PathBuf::from).collect())
            .unwrap_or_default();
        found
    }

    /// The first time only: watch `~/Pictures`. (Someone who later removes it keeps it removed.)
    pub fn ensure_default_folder(&self) {
        let set_up = self.db.query_row("SELECT value FROM settings WHERE key = 'set_up'", [], |r| r.get::<_, String>(0)).optional();
        if matches!(set_up, Ok(None)) {
            self.add_folder(&pictures_folder());
            let _ = self.db.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('set_up', '1')", []);
        }
    }

    pub fn add_folder(&self, folder: &Path) {
        let _ = self.db.execute("INSERT OR IGNORE INTO folders (path) VALUES (?1)", [folder.to_string_lossy()]);
    }

    /// Stop watching `folder`; its pictures leave the index unless another watched folder holds them.
    pub fn remove_folder(&self, folder: &Path) {
        let _ = self.db.execute("DELETE FROM folders WHERE path = ?1", [folder.to_string_lossy()]);
        let others = self.folders();
        let gone: Vec<PathBuf> = self
            .photos()
            .into_iter()
            .map(|p| p.path)
            .filter(|p| p.starts_with(folder) && !others.iter().any(|o| p.starts_with(o)))
            .collect();
        self.forget(&gone);
    }

    // ---- Pictures

    pub fn photos(&self) -> Vec<Photo> {
        let Ok(mut statement) = self.db.prepare(
            "SELECT path, mtime, size, width, height, taken, exif_taken, camera, lens, exposure, aperture, iso, focal, favorite, rotation, video, archived
             FROM photos ORDER BY taken DESC, path",
        ) else {
            return Vec::new();
        };
        let rows = statement.query_map([], |r| {
            Ok(Photo {
                path: PathBuf::from(r.get::<_, String>(0)?),
                mtime: r.get(1)?,
                size: r.get::<_, i64>(2)?.max(0) as u64,
                meta: Meta {
                    width: r.get::<_, i64>(3)?.max(0) as u32,
                    height: r.get::<_, i64>(4)?.max(0) as u32,
                    taken: r.get(6)?,
                    camera: r.get(7)?,
                    lens: r.get(8)?,
                    exposure: r.get(9)?,
                    aperture: r.get(10)?,
                    iso: r.get(11)?,
                    focal: r.get(12)?,
                },
                taken: r.get(5)?,
                favorite: r.get::<_, i64>(13)? != 0,
                rotation: r.get::<_, i64>(14)?.rem_euclid(4) as u8,
                video: r.get::<_, i64>(15)? != 0,
                archived: r.get::<_, i64>(16)? != 0,
            })
        });
        let found: Vec<Photo> = rows.map(|rows| rows.flatten().collect()).unwrap_or_default();
        found
    }

    /// Add or refresh a gallery item. Its favourite mark and albums stay as they were.
    pub fn put_media(&self, path: &Path, mtime: i64, size: u64, meta: &Meta, video: bool) {
        let taken = meta.taken.unwrap_or(mtime);
        let _ = self.db.execute(
            "INSERT INTO photos (path, mtime, size, width, height, taken, exif_taken, camera, lens, exposure, aperture, iso, focal, video)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(path) DO UPDATE SET mtime = ?2, size = ?3, width = ?4, height = ?5, taken = ?6, exif_taken = ?7,
                 camera = ?8, lens = ?9, exposure = ?10, aperture = ?11, iso = ?12, focal = ?13, video = ?14",
            params![
                path.to_string_lossy(),
                mtime,
                size as i64,
                i64::from(meta.width),
                i64::from(meta.height),
                taken,
                meta.taken,
                meta.camera,
                meta.lens,
                meta.exposure,
                meta.aperture,
                meta.iso,
                meta.focal,
                i64::from(video)
            ],
        );
    }

    /// Drop pictures from the index (and their albums), as when they were deleted.
    pub fn forget(&self, paths: &[PathBuf]) {
        for path in paths {
            let path = path.to_string_lossy();
            let _ = self.db.execute("DELETE FROM photos WHERE path = ?1", [&path]);
            let _ = self.db.execute("DELETE FROM album_photos WHERE path = ?1", [&path]);
        }
        // Reclaim deleted sensitive paths/EXIF when possible. secure_delete is enabled for
        // connections in `with`; checkpointing also removes old WAL frames when no reader blocks it.
        let _ = self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
    }

    pub fn set_favorite(&self, paths: &[PathBuf], favorite: bool) {
        for path in paths {
            let _ = self.db.execute(
                "UPDATE photos SET favorite = ?2 WHERE path = ?1",
                params![path.to_string_lossy(), i64::from(favorite)],
            );
        }
    }

    pub fn set_archived(&self, paths: &[PathBuf], archived: bool) {
        for path in paths {
            let _ = self.db.execute(
                "UPDATE photos SET archived = ?2 WHERE path = ?1",
                params![path.to_string_lossy(), i64::from(archived)],
            );
        }
    }

    pub fn set_rotation(&self, path: &Path, turns: u8) {
        let _ = self.db.execute(
            "UPDATE photos SET rotation = ?2 WHERE path = ?1",
            params![path.to_string_lossy(), i64::from(turns % 4)],
        );
    }

    // ---- Albums

    pub fn albums(&self) -> Vec<Album> {
        let Ok(mut statement) = self.db.prepare(
            "SELECT a.id, a.name, COUNT(p.path),
                    (SELECT p2.path FROM album_photos ap2 JOIN photos p2 ON p2.path = ap2.path
                     WHERE ap2.album = a.id ORDER BY p2.taken DESC LIMIT 1)
             FROM albums a
             LEFT JOIN album_photos ap ON ap.album = a.id
             LEFT JOIN photos p ON p.path = ap.path
             GROUP BY a.id ORDER BY a.name COLLATE NOCASE",
        ) else {
            return Vec::new();
        };
        let rows = statement.query_map([], |r| {
            Ok(Album {
                id: r.get(0)?,
                name: r.get(1)?,
                count: r.get::<_, i64>(2)?.max(0) as usize,
                cover: r.get::<_, Option<String>>(3)?.map(PathBuf::from),
            })
        });
        let found: Vec<Album> = rows.map(|rows| rows.flatten().collect()).unwrap_or_default();
        found
    }

    /// Make an album (or find the one of that name) and say its id.
    pub fn album_named(&self, name: &str) -> Option<i64> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let _ = self.db.execute("INSERT OR IGNORE INTO albums (name) VALUES (?1)", [name]);
        self.db.query_row("SELECT id FROM albums WHERE name = ?1", [name], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn delete_album(&self, album: i64) {
        let _ = self.db.execute("DELETE FROM album_photos WHERE album = ?1", [album]);
        let _ = self.db.execute("DELETE FROM albums WHERE id = ?1", [album]);
    }

    pub fn add_to_album(&self, album: i64, paths: &[PathBuf]) {
        for path in paths {
            let _ = self.db.execute(
                "INSERT OR IGNORE INTO album_photos (album, path) VALUES (?1, ?2)",
                params![album, path.to_string_lossy()],
            );
        }
    }

    pub fn remove_from_album(&self, album: i64, paths: &[PathBuf]) {
        for path in paths {
            let _ = self.db.execute(
                "DELETE FROM album_photos WHERE album = ?1 AND path = ?2",
                params![album, path.to_string_lossy()],
            );
        }
    }

    pub fn album_paths(&self, album: i64) -> Vec<PathBuf> {
        let Ok(mut statement) = self.db.prepare("SELECT path FROM album_photos WHERE album = ?1") else {
            return Vec::new();
        };
        let found: Vec<PathBuf> = statement
            .query_map([album], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().map(PathBuf::from).collect())
            .unwrap_or_default();
        found
    }

    /// Bring the index in step with the disk: read what is new or changed, drop what is gone.
    /// Says how many pictures changed.
    #[cfg(test)]
    pub fn scan(&self) -> usize {
        let (fresh, gone) = self.scan_files();
        self.read_details(&fresh);
        fresh.len() + gone
    }

    /// The quick half of a scan: new and changed pictures go in with only their file details,
    /// and pictures that are gone come out. Says which need their own details read, and how
    /// many went.
    pub fn scan_files(&self) -> (Vec<PathBuf>, usize) {
        let folders = self.folders();
        let known: HashMap<PathBuf, (i64, u64)> =
            self.photos().into_iter().map(|p| (p.path, (p.mtime, p.size))).collect();
        let found = find_media(&folders);
        let mut fresh = Vec::new();
        // One transaction: a first scan of thousands of pictures is otherwise thousands of syncs.
        let _ = self.db.execute_batch("BEGIN");
        for (path, (mtime, size)) in &found {
            match known.get(path) {
                Some(same) if same == &(*mtime, *size) => {}
                // Changed: keep what was known until its details are read again.
                Some(_) => fresh.push(path.clone()),
                None => {
                    self.put_media(path, *mtime, *size, &Meta::default(), is_video(path));
                    fresh.push(path.clone());
                }
            }
        }
        let gone: Vec<PathBuf> = known.into_keys().filter(|p| !found.contains_key(p)).collect();
        self.forget(&gone);
        let _ = self.db.execute_batch("COMMIT");
        fresh.sort();
        (fresh, gone.len())
    }

    /// The slow half: each picture's size and camera details.
    pub fn read_details(&self, paths: &[PathBuf]) {
        // Read the files first and write after, so the index is locked only for the writing
        // (the window keeps writing favourites and albums meanwhile).
        let read: Vec<(&PathBuf, std::fs::Metadata, Meta)> = paths
            .iter()
            .filter_map(|path| {
                std::fs::metadata(path).ok().map(|m| {
                    let details = if is_video(path) { Meta::default() } else { meta::read(path) };
                    (path, m, details)
                })
            })
            .collect();
        let _ = self.db.execute_batch("BEGIN");
        for (path, m, meta) in &read {
            self.put_media(path, m.mtime(), m.size(), meta, is_video(path));
        }
        let _ = self.db.execute_batch("COMMIT");
    }
}

/// Every picture under `folders` (not in hidden folders), with its change time and size.
pub fn find_pictures(folders: &[PathBuf]) -> HashMap<PathBuf, (i64, u64)> {
    find_matching(folders, is_picture)
}

pub fn find_media(folders: &[PathBuf]) -> HashMap<PathBuf, (i64, u64)> {
    find_matching(folders, is_media)
}

fn find_matching(folders: &[PathBuf], matches: fn(&Path) -> bool) -> HashMap<PathBuf, (i64, u64)> {
    let mut found = HashMap::new();
    for folder in folders {
        let walker = walkdir::WalkDir::new(folder).follow_links(false).into_iter().filter_entry(|e| {
            e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.')
        });
        for entry in walker.flatten() {
            if entry.file_type().is_file() && matches(entry.path()) {
                if let Ok(m) = entry.metadata() {
                    found.insert(entry.path().to_path_buf(), (m.mtime(), m.size()));
                }
            }
        }
    }
    found
}

/// A file's or folder's own name ("/" for the top).
pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The pictures in the same folder as `path`, in the order Files shows them.
pub fn siblings(path: &Path) -> Vec<PathBuf> {
    let Some(folder) = path.parent() else { return vec![path.to_path_buf()] };
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_picture(p) && !valkyrie_core::files::file_name(p).starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    sort_naturally(&mut found);
    if !found.iter().any(|p| p == path) {
        found.insert(0, path.to_path_buf());
    }
    found
}

pub fn sort_naturally(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        valkyrie_core::files::natural_order(&valkyrie_core::files::file_name(a), &valkyrie_core::files::file_name(b))
    });
}

// ---- Dates

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// The local (year, month 1–12) of a time.
pub fn month_of(time: i64) -> (i32, u32) {
    local(time).map_or((1970, 1), |tm| (tm.tm_year + 1900, (tm.tm_mon + 1) as u32))
}

/// The local (year, month 1–12, day) of a time.
pub fn day_of(time: i64) -> (i32, u32, u32) {
    local(time).map_or((1970, 1, 1), |tm| (tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32))
}

pub fn day_label((year, month, day): (i32, u32, u32)) -> String {
    format!("{day} {} {year}", MONTHS[(month.clamp(1, 12) - 1) as usize])
}

pub fn is_prior_year_anniversary(date: (i32, u32, u32), today: (i32, u32, u32)) -> bool {
    date.0 < today.0 && date.1 == today.1 && date.2 == today.2
}

pub fn month_label((year, month): (i32, u32)) -> String {
    format!("{} {year}", MONTHS[(month.clamp(1, 12) - 1) as usize])
}

/// "14 March 2025, 18:02".
pub fn date_text(time: i64) -> String {
    match local(time) {
        Some(tm) => format!(
            "{} {} {}, {:02}:{:02}",
            tm.tm_mday,
            MONTHS[tm.tm_mon.clamp(0, 11) as usize],
            tm.tm_year + 1900,
            tm.tm_hour,
            tm.tm_min
        ),
        None => String::new(),
    }
}

fn local(time: i64) -> Option<libc::tm> {
    // SAFETY: localtime_r writes only into the tm it is given; all zeroes is a valid tm.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let time: libc::time_t = time;
        (!libc::localtime_r(&time, &mut tm).is_null()).then_some(tm)
    }
}

/// Runs of pictures (newest first, as they are given) that share a month: (month, first, count).
pub fn months(times: &[i64], month: impl Fn(i64) -> (i32, u32)) -> Vec<((i32, u32), usize, usize)> {
    let mut runs: Vec<((i32, u32), usize, usize)> = Vec::new();
    for (i, &time) in times.iter().enumerate() {
        let key = month(time);
        match runs.last_mut() {
            Some((last, _, count)) if *last == key => *count += 1,
            _ => runs.push((key, i, 1)),
        }
    }
    runs
}

/// Runs of media (newest first, as given) taken on the same local calendar day.
pub fn dates(times: &[i64], date: impl Fn(i64) -> (i32, u32, u32)) -> Vec<((i32, u32, u32), usize, usize)> {
    let mut runs: Vec<((i32, u32, u32), usize, usize)> = Vec::new();
    for (i, &time) in times.iter().enumerate() {
        let key = date(time);
        match runs.last_mut() {
            Some((last, _, count)) if *last == key => *count += 1,
            _ => runs.push((key, i, 1)),
        }
    }
    runs
}

/// Whether a picture fits what was typed: its name, folder, camera or date.
pub fn matches(photo: &Photo, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let month = month_label(month_of(photo.taken)).to_lowercase();
    let date = date_text(photo.taken).to_lowercase();
    query.split_whitespace().all(|word| {
        photo.name().to_lowercase().contains(word)
            || photo.folder().to_string_lossy().to_lowercase().contains(word)
            || photo.meta.camera.to_lowercase().contains(word)
            || month.contains(word)
            || date.contains(word)
    })
}

/// "3.2 MB".
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["bytes", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(camera: &str, taken: Option<i64>) -> Meta {
        Meta { width: 4000, height: 3000, camera: camera.into(), taken, ..Default::default() }
    }

    #[test]
    fn a_rescan_keeps_favourites_and_albums() {
        let dir = std::env::temp_dir().join(format!("baldr-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        let pixel = image::RgbImage::from_pixel(4, 3, image::Rgb([200, 40, 40]));
        for name in ["a.png", "b.png", ".hidden/c.png"] {
            pixel.save(dir.join(name)).unwrap();
        }
        std::fs::write(dir.join("clip.mp4"), b"video placeholder").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a picture").unwrap();

        let library = Library::in_memory().unwrap();
        library.add_folder(&dir);
        assert_eq!(library.scan(), 3, "the hidden folder and the text file are left out");
        assert!(library.photos().iter().any(|item| item.video && item.path.ends_with("clip.mp4")));
        let a = dir.join("a.png");
        library.set_favorite(std::slice::from_ref(&a), true);
        library.set_archived(std::slice::from_ref(&a), true);
        let album = library.album_named("Trip").unwrap();
        assert_eq!(library.album_named(" Trip "), Some(album));
        library.add_to_album(album, std::slice::from_ref(&a));

        // a.png changes on disk: it is read again, and keeps its heart, archive status and album.
        image::RgbImage::from_pixel(8, 6, image::Rgb([1, 2, 3])).save(&a).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&a).unwrap().set_modified(later).unwrap();
        std::fs::remove_file(dir.join("b.png")).unwrap();
        assert_eq!(library.scan(), 2);
        let photos = library.photos();
        assert_eq!(photos.len(), 2);
        assert!(photos.iter().any(|item| !item.video && item.meta.width == 8 && item.favorite && item.archived));
        assert!(photos.iter().any(|item| item.video && item.path.ends_with("clip.mp4")));
        assert_eq!(library.album_paths(album), [a.clone()]);
        assert_eq!(library.albums()[0].count, 1);
        assert_eq!(library.scan(), 0, "nothing changed");

        library.remove_folder(&dir);
        assert!(library.photos().is_empty());
        assert!(library.album_paths(album).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pictures_is_watched_the_first_time_only() {
        let library = Library::in_memory().unwrap();
        library.ensure_default_folder();
        assert_eq!(library.folders(), [pictures_folder()]);
        library.remove_folder(&pictures_folder());
        library.ensure_default_folder();
        assert!(library.folders().is_empty(), "a folder taken away stays away");
    }

    #[test]
    fn pictures_are_grouped_by_month_newest_first() {
        // A month is 100 "seconds" long here.
        let by_hundred = |t: i64| (2025, (t / 100) as u32);
        let runs = months(&[950, 910, 905, 420, 410, 130], by_hundred);
        assert_eq!(runs, [((2025, 9), 0, 3), ((2025, 4), 3, 2), ((2025, 1), 5, 1)]);
        assert_eq!(month_label((2025, 3)), "March 2025");
        assert!(months(&[], by_hundred).is_empty());
    }

    #[test]
    fn timeline_can_group_media_by_local_day() {
        let by_hundred = |t: i64| (2025, 3, (t / 100) as u32);
        let runs = dates(&[350, 320, 220, 210, 105], by_hundred);
        assert_eq!(runs, [((2025, 3, 3), 0, 2), ((2025, 3, 2), 2, 2), ((2025, 3, 1), 4, 1)]);
        assert_eq!(day_label((2025, 3, 14)), "14 March 2025");
        assert!(dates(&[], by_hundred).is_empty());
    }

    #[test]
    fn memories_match_the_same_calendar_day_in_prior_years_only() {
        let today = (2026, 12, 16);
        assert!(is_prior_year_anniversary((2025, 12, 16), today));
        assert!(!is_prior_year_anniversary((2026, 12, 16), today));
        assert!(!is_prior_year_anniversary((2025, 12, 15), today));
        assert!(!is_prior_year_anniversary((2027, 12, 16), today));
    }

    #[test]
    fn search_looks_at_names_folders_and_cameras() {
        let photo = Photo {
            path: "/home/u/Pictures/Iceland/IMG_0042.JPG".into(),
            mtime: 0,
            size: 0,
            meta: meta("Fujifilm X-T5", None),
            taken: 0,
            favorite: false,
            archived: false,
            rotation: 0,
            video: false,
        };
        assert!(matches(&photo, ""));
        assert!(matches(&photo, "img_00"));
        assert!(matches(&photo, "iceland fuji"));
        assert!(!matches(&photo, "iceland canon"));
        assert!(is_picture(Path::new("x.JPeG"))
            && is_picture(Path::new("x.heic"))
            && is_picture(Path::new("x.avif"))
            && is_picture(Path::new("x.svg"))
            && is_picture(Path::new("x.dng"))
            && !is_picture(Path::new("x.txt"))
            && is_video(Path::new("x.MP4"))
            && is_video(Path::new("x.mkv"))
            && is_video(Path::new("x.3gp"))
            && is_video(Path::new("x.ts"))
            && !is_video(Path::new("x.txt"))
            && !is_picture(Path::new("jpg")));
        assert_eq!(size_text(999), "999 bytes");
        assert_eq!(size_text(3_250_000), "3.2 MB");
    }

    #[test]
    fn rotation_persists_across_scans() {
        let dir = std::env::temp_dir().join(format!("baldr-rot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.png");
        image::RgbaImage::new(8, 4).save(&a).unwrap();

        let library = Library::in_memory().unwrap();
        library.add_folder(&dir);
        assert_eq!(library.scan(), 1);
        library.set_rotation(&a, 5);

        let photos = library.photos();
        assert_eq!(photos[0].rotation, 1);
        assert_eq!(photos[0].display_size(), (4, 8));

        // Re-putting the same path keeps its saved rotation.
        library.set_rotation(&a, 3);
        let photos = library.photos();
        assert_eq!(photos[0].rotation, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn siblings_follow_the_files_order() {
        let dir = std::env::temp_dir().join(format!("baldr-sib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["img10.png", "img2.png", "img1.png", "readme.md", ".secret.png"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = siblings(&dir.join("img2.png")).iter().map(|p| valkyrie_core::files::file_name(p)).collect();
        assert_eq!(names, ["img1.png", "img2.png", "img10.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
