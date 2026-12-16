//! Turning files into things to show: thumbnails in the freedesktop cache (`~/.cache/thumbnails`,
//! which other file managers read too, and where Files keeps its video thumbnails), screen-sized
//! pictures for the lightbox, and the zoom and pan maths.
//!
//! Pictures are always turned the way the camera says (EXIF orientation). Baldr's own "turn"
//! only changes how a picture is shown; the file is never written.

use std::{io::Cursor, os::unix::fs::MetadataExt, path::Path, process::Command};

use iced::{Size, Vector};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader};
use valkyrie_core::thumbnails;

/// The largest side of a picture decoded initially for the lightbox: plenty for a 4K screen,
/// and zooming deeper upgrades to full native resolution on demand.
pub const SHOWN_SIDE: u32 = 3200;

const RAW_ENDINGS: [&str; 11] = ["dng", "cr2", "cr3", "nef", "nrw", "arw", "raf", "orf", "rw2", "pef", "srw"];
const HEIF_ENDINGS: [&str; 3] = ["avif", "heic", "heif"];

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

fn decode_svg(path: &Path, target_max: Option<u32>) -> Result<DynamicImage, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&bytes, &opt).map_err(|e| format!("SVG: {e}"))?;
    let sz = tree.size();
    let (sw, sh) = (sz.width().max(1.0), sz.height().max(1.0));
    let scale = match target_max {
        Some(limit) => (limit as f32 / sw.max(sh)).min(4.0).max(0.1),
        None => (SHOWN_SIDE as f32 / sw.max(sh)).min(2.0).max(1.0),
    };
    let w = (sw * scale).round().max(1.0) as u32;
    let h = (sh * scale).round().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or_else(|| "SVG too large".to_string())?;
    let xf = resvg::tiny_skia::Transform::from_scale(w as f32 / sw, h as f32 / sh);
    resvg::render(&tree, xf, &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    // tiny-skia outputs premultiplied RGBA; un-premultiply for standard RGBA8.
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = 255.0 / f32::from(a);
            px[0] = (f32::from(px[0]) * af).min(255.0) as u8;
            px[1] = (f32::from(px[1]) * af).min(255.0) as u8;
            px[2] = (f32::from(px[2]) * af).min(255.0) as u8;
        }
    }
    let buf = image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| "SVG buffer".to_string())?;
    Ok(DynamicImage::ImageRgba8(buf))
}

fn decode_via_ffmpeg(path: &Path) -> Option<DynamicImage> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Png).ok()
}

fn decode_via_heif(path: &Path, ext: &str) -> Option<DynamicImage> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let tmp = base.join(format!("baldr-heif-{}-{:?}.png", std::process::id(), std::thread::current().id()));
    let bin = if ext == "avif" { "avifdec" } else { "heif-dec" };
    let ok = Command::new(bin)
        .arg("--")
        .arg(path)
        .arg(&tmp)
        .output()
        .is_ok_and(|o| o.status.success());
    let res = if ok { image::open(&tmp).ok() } else { None };
    let _ = std::fs::remove_file(&tmp);
    res
}

fn decode_raw(path: &Path) -> Result<DynamicImage, String> {
    let out = Command::new("dcraw_emu")
        // -T: TIFF on stdout. The default is PPM, which Baldr's image decoders do not read.
        .args(["-w", "-T", "-Z", "-"])
        .arg(path)
        .output()
        .map_err(|e| format!("RAW needs libraw (dcraw_emu): {e}"))?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("Could not decode RAW photo".into());
    }
    image::load_from_memory(&out.stdout).map_err(|e| e.to_string())
}

/// Fast native dimensions for formats `image::ImageReader` doesn't probe directly (SVG, AVIF, HEIC, RAW).
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let ext = ext_lower(path);
    if matches!(ext.as_str(), "svg" | "svgz") {
        let bytes = std::fs::read(path).ok()?;
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).ok()?;
        let sz = tree.size();
        return Some((sz.width().round().max(1.0) as u32, sz.height().round().max(1.0) as u32));
    }
    if HEIF_ENDINGS.contains(&ext.as_str()) || RAW_ENDINGS.contains(&ext.as_str()) {
        let img = decode(path).ok()?;
        return Some((img.width(), img.height()));
    }
    None
}

/// The picture, turned the way the camera meant.
pub fn decode(path: &Path) -> Result<DynamicImage, String> {
    let ext = ext_lower(path);
    if matches!(ext.as_str(), "svg" | "svgz") {
        return decode_svg(path, None);
    }
    if RAW_ENDINGS.contains(&ext.as_str()) {
        return decode_raw(path);
    }
    if HEIF_ENDINGS.contains(&ext.as_str()) {
        if let Some(img) = decode_via_ffmpeg(path).or_else(|| decode_via_heif(path, &ext)) {
            return Ok(img);
        }
        return Err(format!("Could not decode .{ext} (needs ffmpeg or libheif/libavif)"));
    }
    let reader = ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// Decode vault photos without writing plaintext decoder output or thumbnails to disk.
/// HEIF/AVIF uses ffmpeg's stdout stream instead of the normal temporary-file fallback.
pub fn decode_private(path: &Path) -> Result<DynamicImage, String> {
    let ext = ext_lower(path);
    if matches!(ext.as_str(), "svg" | "svgz") {
        return decode_svg(path, None);
    }
    if RAW_ENDINGS.contains(&ext.as_str()) {
        return decode_raw(path);
    }
    if HEIF_ENDINGS.contains(&ext.as_str()) {
        return decode_via_ffmpeg(path).ok_or_else(|| format!("Could not decode private .{ext} without a temporary file (needs ffmpeg)"));
    }
    let reader = ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The thumbnail of `path` in the shared cache, made now if there is none or the file changed.
pub fn thumbnail(path: &Path) -> Result<std::path::PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if let Some(place) = thumbnails::cached(path, Some(meta.mtime())) {
        return Ok(place);
    }
    let ext = ext_lower(path);
    let picture = if matches!(ext.as_str(), "svg" | "svgz") {
        decode_svg(path, Some(thumbnails::SIZE))?
    } else {
        decode(path)?
    };
    let small = if picture.width() > thumbnails::SIZE || picture.height() > thumbnails::SIZE {
        picture.thumbnail(thumbnails::SIZE, thumbnails::SIZE)
    } else {
        picture
    };
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(small.to_rgba8())
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    thumbnails::store(path, &meta, &png)
}

pub fn rotate_image(picture: DynamicImage, turns: u8) -> DynamicImage {
    match turns % 4 {
        1 => picture.rotate90(),
        2 => picture.rotate180(),
        3 => picture.rotate270(),
        _ => picture,
    }
}

/// A thumbnail `Handle` for `path`, rotated `turns` quarter turns clockwise without altering the shared cache.
pub fn thumbnail_handle(path: &Path, turns: u8) -> Result<iced::widget::image::Handle, String> {
    let cached = thumbnail(path)?;
    if turns.is_multiple_of(4) {
        return Ok(iced::widget::image::Handle::from_path(cached));
    }
    let img = image::open(&cached).map_err(|e| e.to_string())?;
    let rgba = rotate_image(img, turns).to_rgba8();
    Ok(iced::widget::image::Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()))
}

/// A vault thumbnail kept in memory only; never use the shared freedesktop thumbnail cache.
pub fn private_thumbnail_handle(path: &Path, turns: u8) -> Result<iced::widget::image::Handle, String> {
    let mut picture = decode_private(path)?;
    if picture.width() > thumbnails::SIZE || picture.height() > thumbnails::SIZE {
        picture = picture.thumbnail(thumbnails::SIZE, thumbnails::SIZE);
    }
    let picture = rotate_image(picture, turns).to_rgba8();
    Ok(iced::widget::image::Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()))
}

/// A picture ready for the screen: its size, RGBA pixels, and whether it is full native resolution.
pub struct Shown {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub full_res: bool,
}

/// `path` optionally capped at `max_side` across, turned `turns` quarter turns clockwise.
pub fn for_screen(path: &Path, turns: u8, max_side: Option<u32>) -> Result<Shown, String> {
    for_screen_with(path, turns, max_side, false)
}

pub fn for_screen_private(path: &Path, turns: u8, max_side: Option<u32>) -> Result<Shown, String> {
    for_screen_with(path, turns, max_side, true)
}

fn for_screen_with(path: &Path, turns: u8, max_side: Option<u32>, private: bool) -> Result<Shown, String> {
    let mut picture = if private { decode_private(path)? } else { decode(path)? };
    let mut full_res = true;
    if let Some(limit) = max_side {
        if picture.width() > limit || picture.height() > limit {
            picture = picture.resize(limit, limit, FilterType::Triangle);
            full_res = false;
        }
    }
    picture = rotate_image(picture, turns);
    let rgba = picture.to_rgba8();
    Ok(Shown { width: rgba.width(), height: rgba.height(), pixels: rgba.into_raw(), full_res })
}

// ---- Zoom and pan

/// How the lightbox shows a picture: `zoom` 1 is "fit", and `pan` is how far the picture's middle
/// sits from the middle of the stage, in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub pan: Vector,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1.0, pan: Vector::new(0.0, 0.0) }
    }
}

/// The scale that fits the whole picture on the stage (never enlarging a small one).
pub fn fit_scale(picture: Size, stage: Size) -> f32 {
    if picture.width <= 0.0 || picture.height <= 0.0 || stage.width <= 0.0 || stage.height <= 0.0 {
        return 1.0;
    }
    (stage.width / picture.width).min(stage.height / picture.height).min(1.0)
}

/// The deepest zoom: eight screen pixels to a picture pixel.
pub fn max_zoom(picture: Size, stage: Size) -> f32 {
    (8.0 / fit_scale(picture, stage)).max(1.0)
}

/// Keep the picture from sliding off: a side smaller than the stage stays centred, and a larger
/// one can move only until its edge meets the stage's.
pub fn clamp(view: View, picture: Size, stage: Size) -> View {
    let scale = fit_scale(picture, stage) * view.zoom;
    let room = |shown: f32, space: f32| ((shown - space) / 2.0).max(0.0);
    let (rx, ry) = (room(picture.width * scale, stage.width), room(picture.height * scale, stage.height));
    View { zoom: view.zoom, pan: Vector::new(view.pan.x.clamp(-rx, rx), view.pan.y.clamp(-ry, ry)) }
}

/// Zoom by `factor`, keeping the point under the pointer (`at`, from the stage's middle) still.
pub fn zoom_at(view: View, factor: f32, at: Vector, picture: Size, stage: Size) -> View {
    let zoom = (view.zoom * factor).clamp(1.0, max_zoom(picture, stage));
    let ratio = zoom / view.zoom;
    let pan = at - (at - view.pan) * ratio;
    clamp(View { zoom, pan }, picture, stage)
}

pub fn pan_by(view: View, by: Vector, picture: Size, stage: Size) -> View {
    clamp(View { zoom: view.zoom, pan: view.pan + by }, picture, stage)
}

/// The rectangle the picture covers on a stage of `stage` size.
pub fn placed(view: View, picture: Size, stage: Size) -> iced::Rectangle {
    let scale = fit_scale(picture, stage) * view.zoom;
    let (w, h) = (picture.width * scale, picture.height * scale);
    iced::Rectangle {
        x: (stage.width - w) / 2.0 + view.pan.x,
        y: (stage.height - h) / 2.0 + view.pan.y,
        width: w,
        height: h,
    }
}

// ---- The grid

/// Lay pictures of these shapes (width / height) out in rows `width` wide, each about `target`
/// high, keeping every picture's shape: (first, end, row height, whether the row fills the
/// width). A row grows while that brings its height nearer the target; the last row of a run
/// keeps the target height and does not stretch.
pub fn justify(aspects: &[f32], width: f32, target: f32, gap: f32) -> Vec<(usize, usize, f32, bool)> {
    let height_of = |sum: f32, count: usize| (width - gap * (count as f32 - 1.0)) / sum;
    let mut rows = Vec::new();
    let mut start = 0;
    while start < aspects.len() {
        let mut end = start;
        let mut sum = 0.0;
        let mut full = false;
        while end < aspects.len() {
            let with = height_of(sum + aspects[end], end - start + 1);
            if with > target {
                sum += aspects[end];
                end += 1;
                continue;
            }
            // One more would make the row lower than the target: take it only if that is nearer.
            let without = if end > start { height_of(sum, end - start) } else { f32::INFINITY };
            if (with / target).ln().abs() <= (without / target).ln().abs() {
                sum += aspects[end];
                end += 1;
            }
            full = true;
            break;
        }
        let height = if full { height_of(sum, end - start) } else { target };
        rows.push((start, end, height, full));
        start = end;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::tests::camera_jpeg;

    #[test]
    fn raw_photos_decode_through_dcraw_emu() {
        if Command::new("dcraw_emu").output().is_err() {
            eprintln!("dcraw_emu (libraw) is not installed; skipped");
            return;
        }
        // A 64×48 linear DNG with a red ramp across and a green ramp down.
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/linear-64x48.dng");
        let picture = decode_raw(&path).unwrap();
        assert_eq!((picture.width(), picture.height()), (64, 48));
    }

    #[test]
    fn thumbnails_are_turned_upright_and_shared_with_files() {
        let home = std::env::temp_dir().join(format!("baldr-thumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
        let path = home.join("sideways.jpg");
        // Stored 40 wide and 20 high with its top quarter red; orientation 6 means "turn clockwise".
        std::fs::write(&path, camera_jpeg(40, 20, 6)).unwrap();

        let place = thumbnail(&path).unwrap();
        assert!(place.starts_with(home.join("cache/thumbnails/large")));
        let thumb = image::open(&place).unwrap().to_rgb8();
        assert_eq!(thumb.dimensions(), (20, 40));
        // The stored top ends up on the right.
        let right = thumb.get_pixel(19, 20);
        let left = thumb.get_pixel(0, 20);
        assert!(right[0] > 150 && left[2] > 150, "right {right:?} left {left:?}");
        let mtime = std::fs::metadata(&path).unwrap().mtime();
        assert_eq!(thumbnails::cached(&path, Some(mtime)), Some(place));

        let shown = for_screen(&path, 1, Some(SHOWN_SIDE)).unwrap();
        assert_eq!((shown.width, shown.height), (40, 20), "a further quarter turn lies it down again");
        assert!(shown.full_res);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn decodes_svg_and_reports_dimensions() {
        let dir = std::env::temp_dir().join(format!("baldr-svg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let svg_path = dir.join("mark.svg");
        std::fs::write(&svg_path, r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="#88c0d0"/></svg>"##).unwrap();
        assert_eq!(dimensions(&svg_path), Some((120, 60)));
        let shown = for_screen(&svg_path, 1, Some(SHOWN_SIDE)).unwrap();
        assert_eq!((shown.width, shown.height), (120, 240));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_keep_each_pictures_shape_and_fill_the_width() {
        // Four 3:2 pictures fit a 1000-wide row 160 high at about 162: one row of four.
        let rows = justify(&[1.5, 1.5, 1.5, 1.5, 1.5], 1000.0, 160.0, 8.0);
        assert_eq!(rows.len(), 2);
        let (first, end, height, full) = rows[0];
        assert_eq!((first, end, full), (0, 4, true));
        assert!((height * 1.5 * 4.0 + 8.0 * 3.0 - 1000.0).abs() < 0.01, "the row is exactly as wide as the grid");
        assert_eq!(rows[1], (4, 5, 160.0, false), "the last row is not stretched");

        // A panorama wider than the grid gets a row of its own.
        let rows = justify(&[8.0, 1.0], 1000.0, 160.0, 8.0);
        assert_eq!((rows[0].0, rows[0].1), (0, 1));
        assert!((rows[0].2 - 125.0).abs() < 0.01);
        assert!(justify(&[], 1000.0, 160.0, 8.0).is_empty());
    }

    #[test]
    fn fit_zoom_and_pan_stay_in_bounds() {
        let picture = Size::new(4000.0, 3000.0);
        let stage = Size::new(800.0, 600.0);
        assert_eq!(fit_scale(picture, stage), 0.2);
        assert_eq!(fit_scale(Size::new(100.0, 50.0), stage), 1.0, "small pictures are not blown up");
        assert_eq!(max_zoom(picture, stage), 40.0);

        // At "fit" nothing can move.
        let fitted = pan_by(View::default(), Vector::new(50.0, 50.0), picture, stage);
        assert_eq!(fitted.pan, Vector::new(0.0, 0.0));

        // Doubling around the right edge keeps that point under the pointer.
        let at = Vector::new(400.0, 0.0);
        let zoomed = zoom_at(View::default(), 2.0, at, picture, stage);
        assert_eq!(zoomed.zoom, 2.0);
        assert_eq!(zoomed.pan, Vector::new(-400.0, 0.0));
        let rect = placed(zoomed, picture, stage);
        assert_eq!((rect.x + rect.width, rect.width), (800.0, 1600.0));

        // Panning stops where the edge meets the stage, and zoom never goes below "fit".
        let far = pan_by(zoomed, Vector::new(5000.0, 5000.0), picture, stage);
        assert_eq!(far.pan, Vector::new(400.0, 300.0));
        let out = zoom_at(far, 0.1, Vector::new(0.0, 0.0), picture, stage);
        assert_eq!(out, View::default());
    }
}
