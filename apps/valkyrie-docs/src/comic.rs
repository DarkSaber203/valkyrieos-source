//! Comic books (`.cbz`: pictures in a zip file), and unpacking archives for EPUB books too.
//!
//! The archive is unpacked once with `bsdtar` (as valkyrie-core does for archives) into a
//! private folder under `$XDG_RUNTIME_DIR` that goes away when the book is closed. bsdtar
//! refuses absolute paths and `..` unless told otherwise.

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use image::{imageops::FilterType, DynamicImage};

/// A folder that is removed when dropped.
pub struct Unpacked {
    pub dir: PathBuf,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

static NEXT: AtomicU32 = AtomicU32::new(0);

/// Unpacks `archive` into a new private folder. Uses `bsdtar` first (handles `.cbz` and most
/// `.cbr`), and falls back to `unrar` or `7z` for solid/newer RAR5 `.cbr` comic books.
pub fn unpack(archive: &Path) -> Result<Unpacked, String> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("forseti-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let unpacked = Unpacked { dir };
    let out = Command::new("bsdtar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&unpacked.dir)
        .output()
        .map_err(|e| format!("bsdtar: {e}"))?;
    if out.status.success() {
        return Ok(unpacked);
    }
    let is_rar = archive
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cbr"));
    if is_rar {
        let mut dest = unpacked.dir.as_os_str().to_os_string();
        dest.push("/");
        if let Ok(r) = Command::new("unrar")
            .args(["x", "-o+", "-inul", "--"])
            .arg(archive)
            .arg(&dest)
            .output()
        {
            if r.status.success() {
                return Ok(unpacked);
            }
        }
        let mut out_arg = std::ffi::OsString::from("-o");
        out_arg.push(&unpacked.dir);
        if let Ok(r) = Command::new("7z")
            .args(["x", "-y"])
            .arg(&out_arg)
            .arg("--")
            .arg(archive)
            .output()
        {
            if r.status.success() {
                return Ok(unpacked);
            }
        }
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Compares names the way people count: "page2" before "page10".
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn pieces(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((d, piece)) if *d == digit => piece.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    }
    let (pa, pb) = (pieces(&a.to_lowercase()), pieces(&b.to_lowercase()));
    for ((da, xa), (db, xb)) in pa.iter().zip(pb.iter()) {
        let order = if *da && *db {
            let (ta, tb) = (xa.trim_start_matches('0'), xb.trim_start_matches('0'));
            ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb))
        } else {
            xa.cmp(xb)
        };
        if order != std::cmp::Ordering::Equal {
            return order;
        }
    }
    pa.len().cmp(&pb.len()).then_with(|| a.cmp(b))
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            files_under(&path, out);
        } else if kind.is_file() {
            out.push(path);
        }
    }
}

pub struct Comic {
    _unpacked: Unpacked,
    pages: Vec<(PathBuf, (f32, f32))>,
}

impl Comic {
    pub fn open(path: &Path) -> Result<Self, String> {
        let unpacked = unpack(path)?;
        let mut files = Vec::new();
        files_under(&unpacked.dir, &mut files);
        let picture = |p: &PathBuf| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            !name.starts_with('.') && matches!(ext.as_deref(), Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"))
        };
        let mut pictures: Vec<PathBuf> = files.into_iter().filter(picture).collect();
        pictures.sort_by(|a, b| {
            let ra = a.strip_prefix(&unpacked.dir).unwrap_or(a).to_string_lossy().into_owned();
            let rb = b.strip_prefix(&unpacked.dir).unwrap_or(b).to_string_lossy().into_owned();
            natural(&ra, &rb)
        });
        let pages: Vec<(PathBuf, (f32, f32))> = pictures
            .into_iter()
            .filter_map(|p| {
                let (w, h) = image::ImageReader::open(&p).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
                // A picture's pixels count as points at 96 per inch, so 100 % is its own size.
                Some((p, (w as f32 * 0.75, h as f32 * 0.75)))
            })
            .collect();
        if pages.is_empty() {
            return Err("There are no pictures in this comic book.".into());
        }
        Ok(Self { _unpacked: unpacked, pages })
    }

    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    pub fn size(&self, page: usize) -> (f32, f32) {
        self.pages.get(page).map(|p| p.1).unwrap_or((600.0, 900.0))
    }

    pub fn render(&self, page: usize, scale: f32, degrees: u16) -> Option<(u32, u32, Vec<u8>)> {
        let (path, (w, h)) = self.pages.get(page)?;
        let picture = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let (tw, th) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
        let sized = if (tw, th) == (picture.width(), picture.height()) {
            picture
        } else {
            DynamicImage::ImageRgba8(image::imageops::resize(&picture.to_rgba8(), tw, th, FilterType::Triangle))
        };
        let turned = match degrees % 360 {
            90 => sized.rotate90(),
            180 => sized.rotate180(),
            270 => sized.rotate270(),
            _ => sized,
        };
        let rgba = turned.to_rgba8();
        Some((rgba.width(), rgba.height(), rgba.into_raw()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_counted_the_way_people_count() {
        let mut names = vec!["p10.jpg", "p2.jpg", "P1.jpg", "cover.jpg", "p02b.jpg"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, vec!["cover.jpg", "P1.jpg", "p2.jpg", "p02b.jpg", "p10.jpg"]);
    }

    #[test]
    fn a_comic_book_opens_in_page_order() {
        let dir = std::env::temp_dir().join(format!("forseti-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in/chapter")).unwrap();
        for (name, w) in [("chapter/10.png", 30u32), ("chapter/2.png", 20), ("chapter/1.png", 10)] {
            image::RgbaImage::from_pixel(w, 40, image::Rgba([200, 10, 10, 255])).save(dir.join("in").join(name)).unwrap();
        }
        std::fs::write(dir.join("in/notes.txt"), "not a page").unwrap();
        let cbz = dir.join("book.cbz");
        let made = Command::new("bsdtar")
            .args(["--format", "zip", "-cf"])
            .arg(&cbz)
            .arg("-C")
            .arg(dir.join("in"))
            .args(["chapter", "notes.txt"])
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("skipped: bsdtar is missing");
            return;
        }
        let comic = Comic::open(&cbz).expect("opens");
        assert_eq!(comic.pages(), 3);
        assert_eq!(comic.size(0), (7.5, 30.0));
        assert_eq!(comic.size(2), (22.5, 30.0));
        let (w, h, px) = comic.render(1, 1.0 / 0.75, 90).unwrap();
        assert_eq!((w, h), (40, 20));
        assert_eq!(&px[0..3], &[200, 10, 10]);
        let folder = comic._unpacked.dir.clone();
        drop(comic);
        assert!(!folder.exists(), "the unpacked pages are removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
