//! Video thumbnails, kept the freedesktop way (`~/.cache/thumbnails/large/<md5 of the file's URI>.png`,
//! with `Thumb::URI` and `Thumb::MTime` written into the picture), so Files, Quick Look and other
//! desktops' file managers share them, and a video that changed gets a new one.
//!
//! A frame is taken about a tenth of the way in (the first is often black) with `ffprobe` and
//! `ffmpeg`, which mpv already brings. ffmpeg seeks, so on a network drive it reads only what that
//! frame needs, not the whole file.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The size of "large" thumbnails.
pub const SIZE: u32 = 256;

/// `file://` and the path, escaped the way GLib's `g_filename_to_uri` does, so the name matches
/// what other programs use for the same file.
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        let plain = byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte);
        if plain {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Where the thumbnails live.
pub fn folder() -> PathBuf {
    crate::dirs::cache().join("thumbnails").join("large")
}

/// Where RAM-only runtime video thumbnails for an unlocked vault live.
fn vault_thumbs_root() -> PathBuf {
    crate::dirs::runtime().join("valkyrie").join("vault-thumbs")
}

fn vault_folder(id: &str) -> PathBuf {
    vault_thumbs_root().join(id)
}

fn vault_place_of(id: &str, path: &Path) -> PathBuf {
    vault_folder(id).join(format!("{}.png", md5_hex(file_uri(path).as_bytes())))
}

/// Remove generated thumbnail PNGs and interrupted writes from the shared large-thumbnail cache
/// and any temporary runtime vault thumbnails.
/// Never follow links or recurse into subdirectories in the user's cache.
pub fn clear_cache() -> std::io::Result<usize> {
    let persistent = clear_directory_files(&folder())?;
    let runtime = clear_vault_cache(None).unwrap_or(0);
    Ok(persistent + runtime)
}

/// Clear temporary runtime video thumbnails for one vault (`Some(id)`) or all vaults (`None`).
pub fn clear_vault_cache(vault_id: Option<&str>) -> std::io::Result<usize> {
    if let Some(id) = vault_id {
        let dir = vault_folder(id);
        let removed = clear_directory_files(&dir)?;
        let _ = fs::remove_dir(&dir);
        return Ok(removed);
    }
    let root = vault_thumbs_root();
    let metadata = match fs::symlink_metadata(&root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_dir() {
        return Ok(0);
    }
    let mut removed = 0;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        removed += clear_directory_files(&dir).unwrap_or(0);
        let _ = fs::remove_dir(&dir);
    }
    Ok(removed)
}

fn clear_directory_files(directory: &Path) -> std::io::Result<usize> {
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "thumbnail cache is not a directory"));
    }
    let mut removed = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".png") || name.starts_with('.') && name.ends_with(".part") {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Where the thumbnail of `path` is (made or not).
pub fn place_of(path: &Path) -> PathBuf {
    folder().join(format!("{}.png", md5_hex(file_uri(path).as_bytes())))
}

/// Remove one cached thumbnail. Used when a picture moves into Baldr's encrypted vault so the
/// old, plaintext thumbnail does not remain in the shared cache.
pub fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(place_of(path)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn read_cached(place: &Path, mtime: Option<i64>) -> Option<PathBuf> {
    // The texts come right after the header: the start of the picture is enough.
    let mut bytes = vec![0; 4096];
    let mut file = fs::File::open(place).ok()?;
    let read = file.read(&mut bytes).ok()?;
    bytes.truncate(read);
    match mtime {
        None => Some(place.to_path_buf()),
        Some(mtime) => {
            let texts = png_texts(&bytes);
            let fresh = texts.iter().any(|(k, v)| k == "Thumb::MTime" && v.parse::<i64>().ok() == Some(mtime));
            fresh.then(|| place.to_path_buf())
        }
    }
}

/// The thumbnail of `path`, when one was made since the file last changed. `mtime` is the file's
/// change time in seconds; None to trust whatever is there (no trip to a slow drive to ask).
pub fn cached(path: &Path, mtime: Option<i64>) -> Option<PathBuf> {
    if crate::vaults::is_private_path(path) { return None; }
    read_cached(&place_of(path), mtime)
}

/// The runtime-only thumbnail of a video inside an unlocked Yggdrasil vault.
pub fn cached_in_vault(path: &Path, mtime: Option<i64>) -> Option<PathBuf> {
    let id = crate::vaults::id_of(path)?;
    if crate::vaults::require_unlocked(path).is_err() {
        return None;
    }
    read_cached(&vault_place_of(&id, path), mtime)
}

fn render_video_frame(path: &Path, limit: Duration) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let length = run(
        Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"]).arg(path),
        limit,
    )
    .ok()
    .and_then(|out| String::from_utf8_lossy(&out).trim().parse::<f64>().ok())
    .filter(|s| s.is_finite() && *s > 0.0);
    let at = length.map_or(0.0, |s| (s * 0.1).min(300.0));
    let left = limit.saturating_sub(started.elapsed()).max(Duration::from_secs(2));
    let scale = format!("scale={SIZE}:{SIZE}:force_original_aspect_ratio=decrease");
    run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss", &format!("{at:.2}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-an", "-sn", "-vf", &scale, "-f", "image2pipe", "-c:v", "png", "-"]),
        left,
    )
}

/// Make the thumbnail of a video (or find a fresh one), waiting at most `limit` for ffmpeg.
pub fn make_video(path: &Path, limit: Duration) -> Result<PathBuf, String> {
    if crate::vaults::is_private_path(path) {
        return Err(crate::i18n::tr("Vault previews are not saved to the thumbnail cache."));
    }
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if let Some(place) = cached(path, Some(meta.mtime())) {
        return Ok(place);
    }
    let picture = render_video_frame(path, limit)?;
    store(path, &meta, &picture)
}

/// Make a runtime-only thumbnail for a video inside an unlocked Yggdrasil vault.
/// Stored under `$XDG_RUNTIME_DIR/valkyrie/vault-thumbs/<id>` (never in `~/.cache/thumbnails`)
/// and removed automatically when the vault is locked.
pub fn make_video_in_vault(path: &Path, limit: Duration) -> Result<PathBuf, String> {
    let id = crate::vaults::id_of(path).ok_or_else(|| "not a vault path".to_string())?;
    crate::vaults::require_unlocked(path)?;
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if let Some(place) = cached_in_vault(path, Some(meta.mtime())) {
        return Ok(place);
    }
    let picture = render_video_frame(path, limit)?;
    store_in(&vault_folder(&id), &vault_place_of(&id, path), path, &meta, &picture)
}

/// Keep `picture` (a PNG at most `SIZE` across) as the thumbnail of `path`, whose details are
/// `meta`, and say where it went.
pub fn store(path: &Path, meta: &fs::Metadata, picture: &[u8]) -> Result<PathBuf, String> {
    store_in(&folder(), &place_of(path), path, meta, picture)
}

fn store_in(dir: &Path, place: &Path, path: &Path, meta: &fs::Metadata, picture: &[u8]) -> Result<PathBuf, String> {
    if !picture.starts_with(PNG_SIGNATURE) {
        return Err("no picture".into());
    }
    let texts = [
        ("Thumb::URI", file_uri(path)),
        ("Thumb::MTime", meta.mtime().to_string()),
        ("Thumb::Size", meta.len().to_string()),
        ("Software", "ValkyrieOS".to_string()),
    ];
    let picture = with_texts(picture, &texts);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let _ = fs::set_permissions(dir.parent().unwrap_or(dir), fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    // Written aside and moved in, so nobody reads half a picture.
    let part = dir.join(format!(".{}.{}.part", place.file_name().unwrap().to_string_lossy(), std::process::id()));
    {
        let mut file = fs::File::create(&part).map_err(|e| e.to_string())?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        file.write_all(&picture).map_err(|e| e.to_string())?;
    }
    fs::rename(&part, place).map_err(|e| e.to_string())?;
    Ok(place.to_path_buf())
}

/// Run a command for its output, killing it after `limit`.
fn run(command: &mut Command, limit: Duration) -> Result<Vec<u8>, String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = out.read_to_end(&mut bytes);
        bytes
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().unwrap_or_default();
                return if status.success() { Ok(bytes) } else { Err(format!("failed: {status}")) };
            }
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("took too long".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The tEXt entries of a PNG.
pub fn png_texts(png: &[u8]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if !png.starts_with(PNG_SIGNATURE) {
        return found;
    }
    let mut at = PNG_SIGNATURE.len();
    while at + 8 <= png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let Some(data) = png.get(at + 8..at + 8 + length) else { break };
        if kind == b"tEXt" {
            if let Some(zero) = data.iter().position(|&b| b == 0) {
                let key = String::from_utf8_lossy(&data[..zero]).into_owned();
                let value = String::from_utf8_lossy(&data[zero + 1..]).into_owned();
                found.push((key, value));
            }
        }
        if kind == b"IEND" {
            break;
        }
        at += 12 + length;
    }
    found
}

/// The PNG with tEXt entries put right after its header.
pub fn with_texts(png: &[u8], texts: &[(&str, String)]) -> Vec<u8> {
    let header_end = PNG_SIGNATURE.len() + 8 + 13 + 4;
    if png.len() < header_end || &png[PNG_SIGNATURE.len() + 4..PNG_SIGNATURE.len() + 8] != b"IHDR" {
        return png.to_vec();
    }
    let mut out = png[..header_end].to_vec();
    for (key, value) in texts {
        let mut chunk = b"tEXt".to_vec();
        chunk.extend_from_slice(key.as_bytes());
        chunk.push(0);
        chunk.extend_from_slice(value.as_bytes());
        out.extend_from_slice(&((chunk.len() - 4) as u32).to_be_bytes());
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&crc32(&chunk).to_be_bytes());
    }
    out.extend_from_slice(&png[header_end..]);
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// MD5 (RFC 1321), only for naming thumbnails as the freedesktop rules say.
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let mut message = input.to_vec();
    let bits = (input.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bits.to_le_bytes());
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for block in message.chunks(64) {
        let m: Vec<u32> = block.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    [a0, b0, c0, d0].iter().flat_map(|w| w.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_rfc_1321() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn uris_and_names_match_the_freedesktop_rules() {
        // The example from the Thumbnail Managing Standard.
        assert_eq!(file_uri(Path::new("/home/jens/photos/me.png")), "file:///home/jens/photos/me.png");
        assert_eq!(md5_hex(b"file:///home/jens/photos/me.png"), "c6ee772d9e49320e97ec29a7eb5b1697");
        assert_eq!(file_uri(Path::new("/m/Show (2020)/ép 4#.mkv")), "file:///m/Show%20(2020)/%C3%A9p%204%23.mkv");
    }

    #[test]
    fn png_texts_go_in_and_come_out() {
        // A 1x1 PNG.
        let png: Vec<u8> = [
            &PNG_SIGNATURE[..],
            &[0, 0, 0, 13],
            b"IHDR",
            &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0],
            &crc32(b"IHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0").to_be_bytes(),
            &[0, 0, 0, 0],
            b"IEND",
            &crc32(b"IEND").to_be_bytes(),
        ]
        .concat();
        let marked = with_texts(&png, &[("Thumb::MTime", "1700000000".into()), ("Thumb::URI", "file:///a".into())]);
        assert_eq!(
            png_texts(&marked),
            [("Thumb::MTime".to_string(), "1700000000".to_string()), ("Thumb::URI".to_string(), "file:///a".to_string())]
        );
        assert!(marked.ends_with(&png[png.len() - 12..]));
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn cache_clear_removes_only_regular_thumbnail_outputs() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("vk-thumb-clear-{}", std::process::id()));
        let outside = root.with_extension("outside");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&outside);
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("abc.png"), b"thumbnail").unwrap();
        fs::write(root.join(".abc.png.123.part"), b"partial").unwrap();
        fs::write(root.join("keep.txt"), b"keep").unwrap();
        fs::write(&outside, b"outside").unwrap();
        symlink(&outside, root.join("link.png")).unwrap();

        assert_eq!(clear_directory_files(&root).unwrap(), 2);
        assert!(!root.join("abc.png").exists());
        assert!(!root.join(".abc.png.123.part").exists());
        assert!(root.join("keep.txt").exists());
        assert!(root.join("nested").is_dir());
        assert!(root.join("link.png").symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"outside");
        assert_eq!(clear_directory_files(&root.join("missing")).unwrap(), 0);
        assert!(clear_directory_files(&root.join("link.png")).is_err());

        fs::remove_dir_all(root).unwrap();
        fs::remove_file(outside).unwrap();
    }

    #[test]
    fn vault_thumbnails_stay_in_runtime_and_clear_on_lock() {
        let id = "1234567890abcdef1234567890abcdef";
        let dir = vault_folder(id);
        let _ = clear_vault_cache(Some(id));
        let sample = std::env::temp_dir().join(format!("vk-vault-thumb-src-{}.mp4", std::process::id()));
        fs::write(&sample, b"video").unwrap();
        let meta = fs::metadata(&sample).unwrap();
        let png: Vec<u8> = [
            &PNG_SIGNATURE[..],
            &[0, 0, 0, 13],
            b"IHDR",
            &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0],
            &crc32(b"IHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0").to_be_bytes(),
            &[0, 0, 0, 0],
            b"IEND",
            &crc32(b"IEND").to_be_bytes(),
        ]
        .concat();
        let place = vault_place_of(id, &sample);
        let saved = store_in(&dir, &place, &sample, &meta, &png).unwrap();
        assert!(saved.starts_with(vault_thumbs_root()));
        assert!(!saved.starts_with(folder()));
        assert_eq!(read_cached(&saved, Some(meta.mtime())), Some(saved.clone()));
        assert_eq!(clear_vault_cache(Some(id)).unwrap(), 1);
        assert!(!saved.exists());
        assert!(!dir.exists());
        let _ = fs::remove_file(&sample);
    }
}
