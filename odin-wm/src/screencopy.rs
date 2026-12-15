//! Copying what is on a screen for another program: screenshots (grim) and screen sharing
//! (xdg-desktop-portal-wlr). This is the `zwlr_screencopy` protocol, which Smithay does not
//! provide itself.
//!
//! A request only says what is wanted. The picture is drawn the next time its screen is
//! drawn, from the same elements, so it is exactly what is showing, minus the night light.

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker, gles::{GlesRenderer, GlesTexture}, Bind, ExportMem, Offscreen, Unbind,
        },
    },
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
            zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
        },
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_shm},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        },
    },
    utils::{Buffer, Clock, Logical, Monotonic, Physical, Rectangle, Size, Transform},
    wayland::shm::{with_buffer_contents, with_buffer_contents_mut},
};

use crate::{anim::OdinElement, state::OdinState};

/// How far each screen had changed when a program last copied it.
type Seen = Arc<Mutex<HashMap<String, u64>>>;

/// What one frame object is a picture of.
#[derive(Clone)]
pub struct Shot {
    pub output: Output,
    /// The part of the screen, in the pixels of its mode.
    region: Rectangle<i32, Buffer>,
    /// Whether the mouse pointer belongs in the picture.
    pub cursor: bool,
    seen: Seen,
}

pub struct FrameData {
    shot: Option<Shot>,
    used: AtomicBool,
}

/// A buffer waiting to be filled.
pub struct Copy {
    frame: ZwlrScreencopyFrameV1,
    buffer: WlBuffer,
    pub shot: Shot,
    /// Only once the screen differs from what this program copied before.
    on_change: bool,
}

/// Offscreen render target retained per screen while screencopy is active.
/// Reusing the texture avoids a GPU allocation for every captured frame.
pub struct RenderCache {
    mode: Size<i32, Physical>,
    scale: f64,
    transform: Transform,
    texture: GlesTexture,
    tracker: OutputDamageTracker,
}

impl Copy {
    /// Whether there is still anyone to answer.
    pub fn wanted(&self) -> bool {
        self.frame.is_alive() && self.buffer.is_alive()
    }

    /// Whether to answer now, `serial` counting the changes to the screen.
    pub fn due(&self, serial: u64) -> bool {
        !self.on_change || self.shot.seen.lock().unwrap().get(&self.shot.output.name()) != Some(&serial)
    }

    pub fn fail(self) {
        self.frame.failed();
    }

    /// Draw `elements` off screen and hand the wanted part to the program.
    pub fn answer(
        self,
        renderer: &mut GlesRenderer,
        cache: &mut Option<RenderCache>,
        elements: &[OdinElement],
        background: [f32; 4],
        serial: u64,
    ) {
        match self.draw(renderer, cache, elements, background) {
            Ok(()) => {
                let size = self.shot.region.size;
                self.frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                if self.on_change && self.frame.version() >= 2 {
                    self.frame.damage(0, 0, size.w as u32, size.h as u32);
                }
                let now = std::time::Duration::from(Clock::<Monotonic>::new().now());
                let seconds = now.as_secs();
                self.frame.ready((seconds >> 32) as u32, seconds as u32, now.subsec_nanos());
                self.shot.seen.lock().unwrap().insert(self.shot.output.name(), serial);
            }
            Err(e) => {
                tracing::warn!("could not copy the screen: {e}");
                self.frame.failed();
            }
        }
    }

    fn draw(
        &self,
        renderer: &mut GlesRenderer,
        cache: &mut Option<RenderCache>,
        elements: &[OdinElement],
        background: [f32; 4],
    ) -> Result<(), String> {
        draw_screen(renderer, cache, &self.shot.output, self.shot.region, elements, background, &self.buffer)
    }
}

/// Draw `elements` off screen as `output` shows them and put `region` (in the pixels of its
/// mode) into a program's buffer. Shared with `imagecopy`.
pub fn draw_screen(
    renderer: &mut GlesRenderer,
    cache: &mut Option<RenderCache>,
    output: &Output,
    region: Rectangle<i32, Buffer>,
    elements: &[OdinElement],
    background: [f32; 4],
    buffer: &WlBuffer,
) -> Result<(), String> {
    let mode = output.current_mode().ok_or("the screen is off")?.size;
    if !Rectangle::from_size(Size::<i32, Buffer>::from((mode.w, mode.h))).contains_rect(region) {
        return Err("the screen changed size".into());
    }
    let scale = output.current_scale().fractional_scale();
    let transform = output.current_transform();
    let stale = cache
        .as_ref()
        .is_none_or(|cached| cached.mode != mode || cached.scale != scale || cached.transform != transform);
    if stale {
        let texture =
            renderer.create_buffer(Fourcc::Abgr8888, Size::from((mode.w, mode.h))).map_err(|e| e.to_string())?;
        *cache = Some(RenderCache { mode, scale, transform, texture, tracker: OutputDamageTracker::new(mode, scale, transform) });
    }
    let cached = cache.as_mut().expect("screencopy render cache initialized");
    renderer.bind(cached.texture.clone()).map_err(|e| e.to_string())?;
    let result = cached
        .tracker
        .render_output(renderer, 0, elements, background)
        .map_err(|e| format!("{e:?}"))
        .and_then(|_| renderer.copy_framebuffer(region, Fourcc::Xrgb8888).map_err(|e| e.to_string()))
        .and_then(|mapping| {
            let pixels = renderer.map_texture(&mapping).map_err(|e| e.to_string())?;
            fill(buffer, region.size, pixels)
        });
    renderer.unbind().map_err(|e| e.to_string())?;
    result
}

/// Write tightly packed rows into a program's buffer, which may pad its rows.
fn fill(buffer: &WlBuffer, size: Size<i32, Buffer>, pixels: &[u8]) -> Result<(), String> {
    with_buffer_contents_mut(buffer, |memory, length, data| {
        let row = size.w as usize * 4;
        let (offset, stride, rows) = (data.offset as usize, data.stride as usize, size.h as usize);
        if data.width != size.w || data.height != size.h || stride < row || pixels.len() < row * rows {
            return Err("the buffer is the wrong size".to_string());
        }
        if offset + stride * (rows - 1) + row > length {
            return Err("the buffer is too small".to_string());
        }
        for y in 0..rows {
            // SAFETY: every row was just checked to lie inside the program's memory, which
            // Smithay keeps mapped for as long as this closure runs.
            unsafe {
                std::ptr::copy_nonoverlapping(pixels.as_ptr().add(y * row), memory.add(offset + y * stride), row);
            }
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?
}

/// The wanted part of a screen in the pixels of its mode. `wanted` is in the screen's own
/// logical coordinates, which is after rotation; the mode's pixels are before it.
fn region_of(
    mode: Size<i32, Physical>,
    transform: Transform,
    scale: f64,
    wanted: Option<Rectangle<i32, Logical>>,
) -> Option<Rectangle<i32, Buffer>> {
    let upright: Size<i32, Physical> = transform.transform_size(mode);
    let whole = Rectangle::<i32, Physical>::from_size(upright);
    let part = match wanted {
        Some(rect) => rect.to_f64().to_physical(scale).to_i32_round().intersection(whole)?,
        None => whole,
    };
    if part.size.w <= 0 || part.size.h <= 0 {
        return None;
    }
    let part = transform.transform_rect_in(part, &upright);
    Some(Rectangle::new((part.loc.x, part.loc.y).into(), (part.size.w, part.size.h).into()))
}

pub fn create_global(display: &DisplayHandle) {
    display.create_global::<OdinState, ZwlrScreencopyManagerV1, ()>(3, ());
}

impl GlobalDispatch<ZwlrScreencopyManagerV1, ()> for OdinState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, Seen::default());
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, Seen> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        seen: &Seen,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_screencopy_manager_v1::Request;
        let (frame, cursor, output, wanted) = match request {
            Request::CaptureOutput { frame, overlay_cursor, output } => (frame, overlay_cursor, output, None),
            Request::CaptureOutputRegion { frame, overlay_cursor, output, x, y, width, height } => {
                let rect = Rectangle::new((x, y).into(), (width.max(0), height.max(0)).into());
                (frame, overlay_cursor, output, Some(rect))
            }
            _ => return,
        };
        let shot = Output::from_resource(&output).and_then(|output| {
            let mode = output.current_mode()?.size;
            let scale = output.current_scale().fractional_scale();
            let region = region_of(mode, output.current_transform(), scale, wanted)?;
            Some(Shot { output, region, cursor: cursor != 0, seen: seen.clone() })
        });
        let size = shot.as_ref().map(|s| s.region.size);
        let frame = data_init.init(frame, FrameData { shot, used: AtomicBool::new(false) });
        match size {
            Some(size) => {
                let (w, h) = (size.w as u32, size.h as u32);
                frame.buffer(wl_shm::Format::Xrgb8888, w, h, w * 4);
                if frame.version() >= 3 {
                    frame.buffer_done();
                }
            }
            None => frame.failed(),
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, FrameData> for OdinState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        data: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_screencopy_frame_v1::{Error, Request};
        let (buffer, on_change) = match request {
            Request::Copy { buffer } => (buffer, false),
            Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        if data.used.swap(true, Ordering::SeqCst) {
            frame.post_error(Error::AlreadyUsed, "this frame was already copied");
            return;
        }
        let Some(shot) = &data.shot else {
            frame.failed();
            return;
        };
        let size = shot.region.size;
        let suits = with_buffer_contents(&buffer, |_, _, buffer| {
            buffer.format == wl_shm::Format::Xrgb8888
                && buffer.width == size.w
                && buffer.height == size.h
                && buffer.stride >= size.w * 4
        });
        if !matches!(suits, Ok(true)) {
            frame.post_error(Error::InvalidBuffer, "the buffer does not match what was asked for");
            return;
        }
        state.protocols.copies.push(Copy { frame: frame.clone(), buffer, shot: shot.clone(), on_change });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_region_is_scaled_and_kept_on_the_screen() {
        let mode = Size::from((2560, 1440));
        let whole = region_of(mode, Transform::Normal, 2.0, None).unwrap();
        assert_eq!((whole.size.w, whole.size.h), (2560, 1440));
        let part = region_of(mode, Transform::Normal, 2.0, Some(rect(10, 20, 100, 50))).unwrap();
        assert_eq!((part.loc.x, part.loc.y, part.size.w, part.size.h), (20, 40, 200, 100));
        let edge = region_of(mode, Transform::Normal, 2.0, Some(rect(1200, 700, 500, 500))).unwrap();
        assert_eq!((edge.size.w, edge.size.h), (160, 40));
        assert!(region_of(mode, Transform::Normal, 2.0, Some(rect(5000, 0, 10, 10))).is_none());
    }

    #[test]
    fn a_rotated_screen_gives_a_region_inside_its_mode() {
        let mode = Size::from((1920, 1080));
        for transform in [Transform::_90, Transform::_180, Transform::_270] {
            let part = region_of(mode, transform, 1.0, Some(rect(0, 0, 100, 200))).unwrap();
            assert!(part.loc.x >= 0 && part.loc.y >= 0, "{transform:?}");
            assert!(part.loc.x + part.size.w <= 1920 && part.loc.y + part.size.h <= 1080, "{transform:?}");
            assert_eq!(part.size.w * part.size.h, 20_000, "{transform:?}");
        }
    }
}
