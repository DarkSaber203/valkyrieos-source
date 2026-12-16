//! Local SQLite music library scanner, metadata extractor (`lofty`), and cover-art cache.
//! Strictly local folders only — no online lookups or streaming APIs.

use std::{
    collections::{hash_map::DefaultHasher, HashMap, HashSet},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use lofty::{
    file::{AudioFile, TaggedFileExt},
    prelude::Accessor,
    probe::Probe,
};
use rusqlite::{params, Connection};
use valkyrie_core::dirs;
use walkdir::WalkDir;

pub const AUDIO_EXTENSIONS: &[&str] = &["flac", "mp3", "ogg", "oga", "wav", "aac", "m4a"];

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_no: u32,
    pub duration: f64,
    pub cover_path: Option<PathBuf>,
    pub blur_path: Option<PathBuf>,
    pub favorite: bool,
    pub play_count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlbumSummary {
    pub name: String,
    pub artist: String,
    pub track_count: usize,
    pub cover_path: Option<PathBuf>,
    pub track_ids: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtistSummary {
    pub name: String,
    pub track_count: usize,
    pub album_count: usize,
    pub cover_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_ids: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct LibrarySnapshot {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub playlists: Vec<Playlist>,
    pub folders: Vec<PathBuf>,
}

pub fn default_db_path() -> PathBuf {
    dirs::data().join("valkyrie").join("music.db")
}

pub fn cover_cache_dir() -> PathBuf {
    dirs::cache().join("valkyrie").join("music-covers")
}

pub fn waveform_cache_dir() -> PathBuf {
    dirs::cache().join("valkyrie").join("music-waveforms")
}

pub fn is_audio_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| AUDIO_EXTENSIONS.iter().any(|a| a.eq_ignore_ascii_case(ext)))
}

fn open_db(db_path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = db_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let conn = Connection::open(db_path)?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS folders (
            path TEXT PRIMARY KEY
        );
        CREATE TABLE IF NOT EXISTS tracks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            path TEXT NOT NULL UNIQUE,
            mtime INTEGER NOT NULL,
            title TEXT NOT NULL,
            artist TEXT NOT NULL,
            album TEXT NOT NULL,
            track_no INTEGER NOT NULL DEFAULT 0,
            duration REAL NOT NULL DEFAULT 0.0,
            cover_hash TEXT NOT NULL DEFAULT '',
            favorite INTEGER NOT NULL DEFAULT 0,
            play_count INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS playlists (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE
        );
        CREATE TABLE IF NOT EXISTS playlist_tracks (
            playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            PRIMARY KEY (playlist_id, position)
        );
        ",
    )?;
    // Seed ~/Music on first launch if no folders are configured yet (not in tests, which must
    // not pick up the real ~/Music).
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM folders", [], |r| r.get(0))?;
    if count == 0 && !cfg!(test) {
        let music_dir = dirs::home().join("Music");
        let _ = conn.execute(
            "INSERT OR IGNORE INTO folders (path) VALUES (?1)",
            params![music_dir.to_string_lossy().as_ref()],
        );
    }
    Ok(conn)
}

fn hash_bytes(data: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// How round the corners of a cover are, as a part of its width.
pub const COVER_ROUNDING: f32 = 0.08;

/// The picture with round corners made from the cover at `cover`: 96 pixels wide, or 512.
pub fn rounded_cover(cover: &Path, small: bool) -> PathBuf {
    let name = cover.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    cover.with_file_name(format!("{name}_{}.png", if small { "small" } else { "large" }))
}

/// A square of `size` pixels with round, smooth corners.
fn round_corners(img: &image::DynamicImage, size: u32) -> image::RgbaImage {
    let mut out = img.resize_to_fill(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
    let radius = size as f32 * COVER_ROUNDING;
    let middle = size as f32 / 2.0;
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let past = |at: u32| ((at as f32 + 0.5 - middle).abs() - (middle - radius)).max(0.0);
        let distance = past(x).hypot(past(y));
        let cover = (radius + 0.5 - distance).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * cover).round() as u8;
    }
    out
}

/// The average colour of a (blurred) cover.
pub fn main_color(path: &Path) -> Option<[u8; 3]> {
    let picture = image::open(path).ok()?.to_rgb8();
    let count = u64::from(picture.width()) * u64::from(picture.height());
    let mut sum = [0u64; 3];
    for pixel in picture.pixels() {
        for (total, part) in sum.iter_mut().zip(pixel.0) {
            *total += u64::from(part);
        }
    }
    (count > 0).then(|| sum.map(|total| (total / count) as u8))
}

fn cache_cover_art(raw: &[u8], cache_dir: &Path) -> Option<String> {
    let key = hash_bytes(raw);
    let art_file = cache_dir.join(format!("{key}.jpg"));
    let blur_file = cache_dir.join(format!("{key}_blur.jpg"));
    let (small, large) = (rounded_cover(&art_file, true), rounded_cover(&art_file, false));
    if [&art_file, &blur_file, &small, &large].iter().all(|f| f.is_file()) {
        return Some(key);
    }
    let img = image::load_from_memory(raw).ok()?;
    let _ = fs::create_dir_all(cache_dir);
    let square = img.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3);
    let _ = square.to_rgb8().save(&art_file);
    let blurred = img
        .resize_to_fill(120, 120, image::imageops::FilterType::Triangle)
        .blur(9.0);
    let _ = blurred.to_rgb8().save(&blur_file);
    let _ = round_corners(&img, 96).save(&small);
    let _ = round_corners(&img, 512).save(&large);
    Some(key)
}

fn has_covers(cache_dir: &Path, key: &str) -> bool {
    let art = cache_dir.join(format!("{key}.jpg"));
    art.is_file() && rounded_cover(&art, true).is_file() && rounded_cover(&art, false).is_file()
}

fn find_folder_cover(dir: &Path) -> Option<Vec<u8>> {
    for name in [
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
        "folder.jpg",
        "folder.png",
        "front.jpg",
        "front.png",
        "album.jpg",
        "album.png",
        "Cover.jpg",
        "Folder.jpg",
    ] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            if let Ok(bytes) = fs::read(&candidate) {
                return Some(bytes);
            }
        }
    }
    None
}

fn file_mtime(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .and_then(|t| t.duration_since(UNIX_EPOCH).map_err(|e| std::io::Error::other(e.to_string())))
        .map_or(0, |d| d.as_secs() as i64)
}

fn read_metadata(path: &Path, cache_dir: &Path) -> (String, String, String, u32, f64, String) {
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    let fallback_album = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Local Music")
        .to_string();

    let mut title = fallback_title;
    let mut artist = "Unknown Artist".to_string();
    let mut album = fallback_album;
    let mut track_no = 0u32;
    let mut duration = 0.0f64;
    let mut cover_hash = String::new();

    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        duration = tagged.properties().duration().as_secs_f64();
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(t) = tag.title().filter(|s| !s.trim().is_empty()) {
                title = t.into_owned();
            }
            if let Some(a) = tag.artist().filter(|s| !s.trim().is_empty()) {
                artist = a.into_owned();
            }
            if let Some(al) = tag.album().filter(|s| !s.trim().is_empty()) {
                album = al.into_owned();
            }
            if let Some(n) = tag.track() {
                track_no = n;
            }
            if let Some(pic) = tag.pictures().first() {
                if let Some(key) = cache_cover_art(pic.data(), cache_dir) {
                    cover_hash = key;
                }
            }
        }
    }
    if cover_hash.is_empty() {
        if let Some(bytes) = path.parent().and_then(find_folder_cover) {
            if let Some(key) = cache_cover_art(&bytes, cache_dir) {
                cover_hash = key;
            }
        }
    }
    (title, artist, album, track_no, duration, cover_hash)
}

/// Scan all configured local music folders and synchronize SQLite with files on disk.
pub fn scan_library(db_path: &Path, cache_dir: &Path) -> Result<LibrarySnapshot, String> {
    let mut conn = open_db(db_path).map_err(|e| e.to_string())?;
    let folders = list_folders(&conn).map_err(|e| e.to_string())?;

    let mut existing: HashMap<String, (i64, String)> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT path, mtime, cover_hash FROM tracks")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))
            .map_err(|e| e.to_string())?;
        for (path, mtime, cover) in rows.flatten() {
            existing.insert(path, (mtime, cover));
        }
    }

    let mut seen: HashSet<String> = HashSet::new();
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    for folder in &folders {
        if !folder.is_dir() {
            continue;
        }
        for entry in WalkDir::new(folder).follow_links(true).into_iter().flatten() {
            let path = entry.path();
            if !is_audio_file(path) {
                continue;
            }
            let key = path.to_string_lossy().into_owned();
            seen.insert(key.clone());
            let mtime = file_mtime(path);
            // Unchanged, and its cover pictures are still there (the cache may have been emptied,
            // or be from a Bragi that made fewer of them).
            if existing.get(&key).is_some_and(|(then, cover)| {
                *then == mtime && (cover.is_empty() || has_covers(cache_dir, cover))
            }) {
                continue;
            }
            let (title, artist, album, track_no, duration, cover_hash) = read_metadata(path, cache_dir);
            let _ = tx.execute(
                "INSERT INTO tracks (path, mtime, title, artist, album, track_no, duration, cover_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(path) DO UPDATE SET
                   mtime = excluded.mtime,
                   title = excluded.title,
                   artist = excluded.artist,
                   album = excluded.album,
                   track_no = excluded.track_no,
                   duration = excluded.duration,
                   cover_hash = excluded.cover_hash",
                params![key, mtime, title, artist, album, track_no, duration, cover_hash],
            );
        }
    }

    // Remove tracks whose files no longer exist on disk.
    for path_str in existing.keys() {
        if !seen.contains(path_str) && !Path::new(path_str).is_file() {
            let _ = tx.execute("DELETE FROM tracks WHERE path = ?1", params![path_str]);
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    load_snapshot_from_conn(&conn, cache_dir).map_err(|e| e.to_string())
}

/// Add standalone audio files (e.g. opened via CLI / file manager) to the library if not present.
pub fn ingest_files(db_path: &Path, cache_dir: &Path, files: &[PathBuf]) -> Result<Vec<i64>, String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    for path in files {
        let abs = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !abs.is_file() {
            continue;
        }
        let key = abs.to_string_lossy().into_owned();
        if let Ok(id) = conn.query_row("SELECT id FROM tracks WHERE path = ?1", params![key], |r| r.get(0)) {
            ids.push(id);
            continue;
        }
        let mtime = file_mtime(&abs);
        let (title, artist, album, track_no, duration, cover_hash) = read_metadata(&abs, cache_dir);
        conn.execute(
            "INSERT INTO tracks (path, mtime, title, artist, album, track_no, duration, cover_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![key, mtime, title, artist, album, track_no, duration, cover_hash],
        )
        .map_err(|e| e.to_string())?;
        ids.push(conn.last_insert_rowid());
    }
    Ok(ids)
}

pub fn load_snapshot(db_path: &Path, cache_dir: &Path) -> Result<LibrarySnapshot, String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    load_snapshot_from_conn(&conn, cache_dir).map_err(|e| e.to_string())
}

fn list_folders(conn: &Connection) -> rusqlite::Result<Vec<PathBuf>> {
    let mut stmt = conn.prepare("SELECT path FROM folders ORDER BY path")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.flatten().map(PathBuf::from).collect())
}

fn load_snapshot_from_conn(conn: &Connection, cache_dir: &Path) -> rusqlite::Result<LibrarySnapshot> {
    let folders = list_folders(conn)?;
    let mut tracks = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, path, title, artist, album, track_no, duration, cover_hash, favorite, play_count
             FROM tracks
             ORDER BY LOWER(artist), LOWER(album), track_no, LOWER(title)",
        )?;
        let rows = stmt.query_map([], |r| {
            let cover_hash: String = r.get(7)?;
            let cover_path = if !cover_hash.is_empty() {
                let p = cache_dir.join(format!("{cover_hash}.jpg"));
                has_covers(cache_dir, &cover_hash).then_some(p)
            } else {
                None
            };
            let blur_path = if !cover_hash.is_empty() {
                let p = cache_dir.join(format!("{cover_hash}_blur.jpg"));
                p.is_file().then_some(p)
            } else {
                None
            };
            Ok(Track {
                id: r.get(0)?,
                path: PathBuf::from(r.get::<_, String>(1)?),
                title: r.get(2)?,
                artist: r.get(3)?,
                album: r.get(4)?,
                track_no: r.get::<_, u32>(5)?,
                duration: r.get(6)?,
                cover_path,
                blur_path,
                favorite: r.get::<_, i64>(8)? != 0,
                play_count: r.get::<_, u32>(9)?,
            })
        })?;
        for t in rows.flatten() {
            tracks.push(t);
        }
    }

    // Build album summaries
    let mut album_map: HashMap<(String, String), AlbumSummary> = HashMap::new();
    for t in &tracks {
        let key = (t.album.to_lowercase(), t.artist.to_lowercase());
        let entry = album_map.entry(key).or_insert_with(|| AlbumSummary {
            name: t.album.clone(),
            artist: t.artist.clone(),
            track_count: 0,
            cover_path: t.cover_path.clone(),
            track_ids: Vec::new(),
        });
        entry.track_count += 1;
        if entry.cover_path.is_none() {
            entry.cover_path = t.cover_path.clone();
        }
        entry.track_ids.push(t.id);
    }
    let mut albums: Vec<AlbumSummary> = album_map.into_values().collect();
    albums.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    // Build artist summaries
    let mut artist_albums: HashMap<String, HashSet<String>> = HashMap::new();
    let mut artist_map: HashMap<String, ArtistSummary> = HashMap::new();
    for t in &tracks {
        let key = t.artist.to_lowercase();
        artist_albums.entry(key.clone()).or_default().insert(t.album.to_lowercase());
        let entry = artist_map.entry(key).or_insert_with(|| ArtistSummary {
            name: t.artist.clone(),
            track_count: 0,
            album_count: 0,
            cover_path: t.cover_path.clone(),
        });
        entry.track_count += 1;
        if entry.cover_path.is_none() {
            entry.cover_path = t.cover_path.clone();
        }
    }
    let mut artists: Vec<ArtistSummary> = artist_map
        .into_iter()
        .map(|(k, mut v)| {
            v.album_count = artist_albums.get(&k).map_or(0, HashSet::len);
            v
        })
        .collect();
    artists.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    // Load playlists
    let mut playlists = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT id, name FROM playlists ORDER BY LOWER(name)")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for (pid, name) in rows.flatten() {
            let mut tstmt = conn
                .prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
            let tids: Vec<i64> = tstmt
                .query_map(params![pid], |r| r.get::<_, i64>(0))?
                .flatten()
                .collect();
            playlists.push(Playlist { id: pid, name, track_ids: tids });
        }
    }

    Ok(LibrarySnapshot { tracks, albums, artists, playlists, folders })
}

pub fn add_folder(db_path: &Path, folder: &Path) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO folders (path) VALUES (?1)",
        params![folder.to_string_lossy().as_ref()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn remove_folder(db_path: &Path, folder: &Path) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM folders WHERE path = ?1",
        params![folder.to_string_lossy().as_ref()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn toggle_favorite(db_path: &Path, track_id: i64) -> Result<bool, String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE tracks SET favorite = CASE WHEN favorite = 0 THEN 1 ELSE 0 END WHERE id = ?1",
        params![track_id],
    )
    .map_err(|e| e.to_string())?;
    let fav: i64 = conn
        .query_row("SELECT favorite FROM tracks WHERE id = ?1", params![track_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok(fav != 0)
}

pub fn increment_play_count(db_path: &Path, track_id: i64) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE tracks SET play_count = play_count + 1 WHERE id = ?1",
        params![track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn create_playlist(db_path: &Path, name: &str) -> Result<i64, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Playlist name cannot be empty".into());
    }
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute("INSERT OR IGNORE INTO playlists (name) VALUES (?1)", params![trimmed])
        .map_err(|e| e.to_string())?;
    conn.query_row("SELECT id FROM playlists WHERE name = ?1", params![trimmed], |r| r.get(0))
        .map_err(|e| e.to_string())
}

pub fn delete_playlist(db_path: &Path, playlist_id: i64) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM playlists WHERE id = ?1", params![playlist_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn remove_from_playlist(db_path: &Path, playlist_id: i64, track_id: i64) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
        params![playlist_id, track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn add_to_playlist(db_path: &Path, playlist_id: i64, track_id: i64) -> Result<(), String> {
    let conn = open_db(db_path).map_err(|e| e.to_string())?;
    let next_pos: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO playlist_tracks (playlist_id, position, track_id) VALUES (?1, ?2, ?3)",
        params![playlist_id, next_pos, track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn write_test_wav(path: &Path, sample_rate: u32, seconds: f32) {
        let num_samples = (sample_rate as f32 * seconds) as usize;
        let data_size = (num_samples * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_size as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_size).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..num_samples {
            let t = i as f32 / sample_rate as f32;
            let s = ((t * 440.0 * std::f32::consts::TAU).sin() * 16000.0) as i16;
            buf.extend_from_slice(&s.to_le_bytes());
        }
        fs::write(path, buf).unwrap();
    }

    #[test]
    fn scans_local_folder_favorites_and_playlists() {
        let base = std::env::temp_dir().join(format!("valkyrie-music-db-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let music = base.join("music/Nordic");
        let cache = base.join("cache");
        let db = base.join("music.db");
        fs::create_dir_all(&music).unwrap();
        write_test_wav(&music.join("01-aurora.wav"), 22050, 0.5);
        write_test_wav(&music.join("02-fjord.wav"), 22050, 0.5);

        add_folder(&db, &base.join("music")).unwrap();
        let snap = scan_library(&db, &cache).unwrap();
        assert_eq!(snap.tracks.len(), 2);
        assert_eq!(snap.albums.len(), 1);
        assert_eq!(snap.albums[0].name, "Nordic");

        let tid = snap.tracks[0].id;
        assert!(toggle_favorite(&db, tid).unwrap());
        increment_play_count(&db, tid).unwrap();
        let pid = create_playlist(&db, "Chill").unwrap();
        add_to_playlist(&db, pid, tid).unwrap();

        let snap2 = load_snapshot(&db, &cache).unwrap();
        assert!(snap2.tracks.iter().find(|t| t.id == tid).unwrap().favorite);
        assert_eq!(snap2.tracks.iter().find(|t| t.id == tid).unwrap().play_count, 1);
        assert_eq!(snap2.playlists.len(), 1);
        assert_eq!(snap2.playlists[0].track_ids, vec![tid]);
        remove_from_playlist(&db, pid, tid).unwrap();
        assert!(load_snapshot(&db, &cache).unwrap().playlists[0].track_ids.is_empty());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn covers_get_round_corners_and_come_back_when_the_cache_is_emptied() {
        let base = std::env::temp_dir().join(format!("valkyrie-music-cover-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (music, cache, db) = (base.join("music/Album"), base.join("cache"), base.join("music.db"));
        fs::create_dir_all(&music).unwrap();
        write_test_wav(&music.join("one.wav"), 22050, 0.2);
        image::RgbImage::from_pixel(64, 64, image::Rgb([200, 40, 40])).save(music.join("cover.png")).unwrap();
        add_folder(&db, &base.join("music")).unwrap();

        let art = scan_library(&db, &cache).unwrap().tracks[0].cover_path.clone().unwrap();
        let large = image::open(rounded_cover(&art, false)).unwrap().to_rgba8();
        assert_eq!((large.width(), large.get_pixel(0, 0)[3], large.get_pixel(256, 256)[3]), (512, 0, 255));
        let [r, g, _] = main_color(&art).unwrap();
        assert!(r > 180 && g < 70);

        fs::remove_dir_all(&cache).unwrap();
        assert!(load_snapshot(&db, &cache).unwrap().tracks[0].cover_path.is_none());
        assert!(scan_library(&db, &cache).unwrap().tracks[0].cover_path.is_some());
        let _ = fs::remove_dir_all(&base);
    }
}
