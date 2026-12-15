//! Small pictures of windows, for the Alt+Tab switcher. Odin draws each window alone into a
//! texture, at a reduced size, and writes it to `$XDG_RUNTIME_DIR/odin-thumbs/ID.thumb`:
//! a first line `WIDTH HEIGHT`, then WIDTH*HEIGHT*4 bytes of BGRX pixels.
//!
//! The windows are drawn from their own surfaces, so it works for windows that are covered, on
//! other workspaces or minimized, as long as they have ever drawn something.

use std::path::PathBuf;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{
                surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
                Kind,
            },
            gles::{GlesRenderer, GlesTexture},
            Bind, ExportMem, Offscreen, Unbind,
        },
    },
    desktop::Window,
    utils::{Buffer, Physical, Point, Rectangle, Size, Transform},
};

/// The widest a picture needs to be.
const WIDEST: i32 = 360;
const TALLEST: i32 = 240;
/// What shows at the corners and behind any see-through part.
const BEHIND: [f32; 4] = [0.11, 0.12, 0.15, 1.0];

pub fn directory() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("odin-thumbs"))
}

/// The taskbar's hover previews: the same pictures, kept apart so Alt+Tab clearing its own
/// pictures never takes them away.
pub fn previews_directory() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("odin-previews"))
}

/// Overview pictures are separate from Alt+Tab and taskbar previews so their cleanup/request
/// lifetimes cannot invalidate another shell component's images.
pub fn overview_directory() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("odin-overview"))
}

/// The most windows one preview request may ask for.
pub const MOST_PREVIEWS: usize = 8;
/// Overview is larger than a taskbar popover; bound its GPU readbacks and runtime files too.
pub const MOST_OVERVIEW_THUMBS: usize = 16;

/// The window numbers in a `previews` request, at most `MOST_PREVIEWS` of them.
pub fn preview_ids(text: &str) -> Vec<u32> {
    bounded_ids(text, MOST_PREVIEWS)
}

/// The window numbers in an `overview-thumbs` request.
pub fn overview_ids(text: &str) -> Vec<u32> {
    bounded_ids(text, MOST_OVERVIEW_THUMBS)
}

fn bounded_ids(text: &str, limit: usize) -> Vec<u32> {
    let mut ids: Vec<u32> = Vec::new();
    for id in text.split_whitespace().filter_map(|w| w.parse().ok()) {
        if !ids.contains(&id) && ids.len() < limit {
            ids.push(id);
        }
    }
    ids
}

/// Before new previews are drawn, the pictures of windows no longer asked for go, so the
/// folder (in memory) never grows with every window ever hovered.
pub fn keep_only(directory: &std::path::Path, ids: &[u32]) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let id = name.to_str().and_then(|n| n.strip_suffix(".thumb")).and_then(|n| n.parse::<u32>().ok());
        if id.is_none_or(|id| !ids.contains(&id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The size a window's picture should have, keeping its shape. Never larger than the window.
pub fn thumb_size(window: (i32, i32)) -> Option<(i32, i32)> {
    let (w, h) = window;
    if w <= 0 || h <= 0 {
        return None;
    }
    let shrink = (WIDEST as f64 / w as f64).min(TALLEST as f64 / h as f64).min(1.0);
    Some((((w as f64 * shrink).round() as i32).max(1), ((h as f64 * shrink).round() as i32).max(1)))
}

/// What goes in the file for a picture.
pub fn encode(size: (i32, i32), pixels: &[u8]) -> Vec<u8> {
    let mut file = format!("{} {}\n", size.0, size.1).into_bytes();
    file.extend_from_slice(pixels);
    file
}

/// Draw one window. `None` if it has nothing to draw yet.
fn draw(renderer: &mut GlesRenderer, window: &Window) -> Option<((i32, i32), Vec<u8>)> {
    let surface = window.toplevel()?.wl_surface().clone();
    let geometry = window.geometry();
    let (w, h) = thumb_size((geometry.size.w, geometry.size.h))?;
    let scale = w as f64 / geometry.size.w as f64;
    // Windows may carry a margin of their own (shadows); only what the shell calls the window.
    let origin: Point<i32, Physical> = (
        (-(geometry.loc.x as f64) * scale).round() as i32,
        (-(geometry.loc.y as f64) * scale).round() as i32,
    )
        .into();
    let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
        render_elements_from_surface_tree(renderer, &surface, origin, scale, 1.0, Kind::Unspecified);
    if elements.is_empty() {
        return None;
    }
    let texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, Size::<i32, Buffer>::from((w, h))).ok()?;
    renderer.bind(texture).ok()?;
    // The elements' sizes come from the tracker's scale (their own only places subsurfaces), so
    // the tracker must shrink too; at 1.0 the window was drawn full size and cut off.
    let mut tracker = OutputDamageTracker::new((w, h), scale, Transform::Normal);
    let result = tracker
        .render_output(renderer, 0, &elements, BEHIND)
        .ok()
        .and_then(|_| renderer.copy_framebuffer(Rectangle::from_size((w, h).into()), Fourcc::Xrgb8888).ok())
        .and_then(|mapping| renderer.map_texture(&mapping).ok().map(|pixels| pixels.to_vec()));
    let _ = renderer.unbind();
    result.filter(|pixels| pixels.len() == (w * h * 4) as usize).map(|pixels| ((w, h), pixels))
}

/// Write a picture of each of `windows`, named by their numbers, into `directory`.
pub fn write_all(renderer: &mut GlesRenderer, windows: &[(u32, Window)], directory: Option<PathBuf>) {
    let Some(directory) = directory else { return };
    let _ = std::fs::create_dir_all(&directory);
    for (id, window) in windows {
        let Some((size, pixels)) = draw(renderer, window) else { continue };
        let name = directory.join(format!("{id}.thumb"));
        let temporary = directory.join(format!("{id}.tmp"));
        if let Err(e) = std::fs::write(&temporary, encode(size, &pixels)).and_then(|()| std::fs::rename(&temporary, name)) {
            tracing::warn!("could not write a window picture: {e}");
        }
    }
}

/// Remove the pictures of an earlier switch.
pub fn clear() {
    if let Some(directory) = directory() {
        let _ = std::fs::remove_dir_all(directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_the_shape_and_never_grow() {
        assert_eq!(thumb_size((1280, 800)), Some((360, 225)));
        assert_eq!(thumb_size((600, 1200)), Some((120, 240)));
        assert_eq!(thumb_size((200, 100)), Some((200, 100)));
        assert_eq!(thumb_size((0, 100)), None);
        assert_eq!(thumb_size((100, -1)), None);
        let (w, h) = thumb_size((10000, 1)).unwrap();
        assert!(w == 360 && h >= 1);
    }

    #[test]
    fn preview_requests_are_bounded() {
        assert_eq!(preview_ids("3 x 5 3 7"), vec![3, 5, 7]);
        assert_eq!(preview_ids(&(1..40).map(|n| n.to_string()).collect::<Vec<_>>().join(" ")).len(), MOST_PREVIEWS);
        assert!(preview_ids("").is_empty());
    }

    #[test]
    fn the_file_starts_with_the_size() {
        let file = encode((2, 1), &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&file[..4], b"2 1\n");
        assert_eq!(file.len(), 4 + 8);
    }
}
