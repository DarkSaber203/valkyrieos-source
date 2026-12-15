//! Sharing a screen or a single window: the `ext-image-copy-capture` protocol with its two
//! sources (`ext-output-image-capture-source`, `ext-foreign-toplevel-image-capture-source`), and
//! the window list those sources name windows from (`ext-foreign-toplevel-list`). This is what
//! xdg-desktop-portal-wlr needs before it offers windows as well as screens. Smithay 0.4 provides
//! only the window list; the rest is here, in the style of `screencopy.rs`.
//!
//! A screen is copied when it is next drawn and has changed, from the same elements, like
//! screencopy. A window is drawn on its own, off screen, at full size, whenever it has drawn
//! something new; it is the same picture whether the window is covered or not.

use std::sync::{Arc, Mutex};

use smithay::{
    backend::{
        allocator::{dmabuf::Dmabuf, Buffer as _, Fourcc},
        renderer::{
            damage::OutputDamageTracker,
            element::{
                surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
                Kind, RenderElement,
            },
            gles::{GlesRenderer, GlesTexture},
            Bind, ExportMem, Offscreen, Unbind,
        },
    },
    delegate_foreign_toplevel_list,
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols::ext::{
            foreign_toplevel_list::v1::server::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
            image_capture_source::v1::server::{
                ext_foreign_toplevel_image_capture_source_manager_v1::{
                    self, ExtForeignToplevelImageCaptureSourceManagerV1,
                },
                ext_image_capture_source_v1::{self, ExtImageCaptureSourceV1},
                ext_output_image_capture_source_manager_v1::{self, ExtOutputImageCaptureSourceManagerV1},
            },
            image_copy_capture::v1::server::{
                ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
                ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
                ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1},
                ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
            },
        },
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_shm, wl_surface::WlSurface},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        },
    },
    utils::{Buffer, Clock, IsAlive, Monotonic, Physical, Point, Rectangle, Size, Transform},
    wayland::{
        compositor::with_states,
        dmabuf::get_dmabuf,
        foreign_toplevel_list::{ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState},
        shm::{with_buffer_contents, with_buffer_contents_mut},
    },
};

use crate::{anim::OdinElement, state::OdinState};

/// What shows behind see-through parts of a shared window.
const BEHIND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// What a capture source is a picture of. A window is kept by its surface, which can be held
/// on any thread, and looked up again when it is drawn.
#[derive(Clone)]
pub enum Source {
    Output(Output),
    Window(WlSurface),
    /// The screen or window was already gone when the source was made.
    Gone,
}

/// How many times a window's surfaces have been committed: a window is copied again only after
/// it has drawn something new.
#[derive(Default)]
struct Commits(std::sync::atomic::AtomicU64);

/// Count a commit on a window's main surface (called from the compositor's commit handler).
pub fn count_commit(root: &WlSurface) {
    with_states(root, |states| {
        states
            .data_map
            .get_or_insert_threadsafe(Commits::default)
            .0
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
}

fn commits(surface: &WlSurface) -> u64 {
    with_states(surface, |states| {
        states.data_map.get::<Commits>().map_or(0, |c| c.0.load(std::sync::atomic::Ordering::Relaxed))
    })
}

/// Graphics-card buffers a capture may be drawn straight into, with no copy through memory: the
/// device programs must allocate them on and, for each colour format, the layouts (modifiers)
/// Odin can draw into. Known once the graphics card is set up (`udev.rs` `offer_dmabuf`).
#[derive(Clone, Debug, Default)]
pub struct DmabufTarget {
    pub device: u64,
    pub formats: Vec<(Fourcc, Vec<u64>)>,
}

impl DmabufTarget {
    /// From the formats the renderer can draw into: only the 8-bit RGB ones screen sharing uses.
    pub fn new(device: u64, renderable: impl IntoIterator<Item = smithay::backend::allocator::Format>) -> Option<Self> {
        let mut formats: Vec<(Fourcc, Vec<u64>)> = Vec::new();
        for format in renderable {
            if !matches!(format.code, Fourcc::Xrgb8888 | Fourcc::Argb8888) {
                continue;
            }
            let modifier: u64 = format.modifier.into();
            match formats.iter_mut().find(|(code, _)| *code == format.code) {
                Some((_, modifiers)) => modifiers.push(modifier),
                None => formats.push((format.code, vec![modifier])),
            }
        }
        (!formats.is_empty()).then_some(Self { device, formats })
    }

    fn allows(&self, dmabuf: &Dmabuf) -> bool {
        let format = dmabuf.format();
        let modifier: u64 = format.modifier.into();
        self.formats.iter().any(|(code, modifiers)| *code == format.code && modifiers.contains(&modifier))
    }
}

/// One program's capture of one source.
pub struct Session {
    resource: ExtImageCopyCaptureSessionV1,
    source: Source,
    cursor: bool,
    /// The buffer size last announced; frames must match it.
    size: Size<i32, Buffer>,
    /// What was copied last: the screen's change counter, or the window's commit count.
    last: Option<u64>,
    stopped: bool,
    /// Graphics-card buffers offered to this session; dropped for good if drawing into one fails,
    /// so the share goes on through memory instead of ending.
    dmabuf: Option<DmabufTarget>,
}

type SharedSession = Arc<Mutex<Session>>;

impl Session {
    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            if self.resource.is_alive() {
                self.resource.stopped();
            }
        }
    }

    /// Tell the program what to allocate: memory (wl_shm) always, graphics-card buffers when
    /// the graphics card can take them.
    fn announce(&mut self, size: Size<i32, Buffer>) {
        self.size = size;
        self.resource.buffer_size(size.w as u32, size.h as u32);
        self.resource.shm_format(wl_shm::Format::Xrgb8888);
        if let Some(target) = &self.dmabuf {
            self.resource.dmabuf_device(target.device.to_ne_bytes().to_vec());
            for (code, modifiers) in &target.formats {
                let bytes = modifiers.iter().flat_map(|m| m.to_ne_bytes()).collect();
                self.resource.dmabuf_format(*code as u32, bytes);
            }
        }
        self.resource.done();
    }

    /// Whether a program's buffer fits what was announced.
    fn suits(&self, buffer: &WlBuffer) -> bool {
        let size = self.size;
        if let Ok(dmabuf) = get_dmabuf(buffer) {
            return dmabuf.size() == size && self.dmabuf.as_ref().is_some_and(|target| target.allows(dmabuf));
        }
        let shm = with_buffer_contents(buffer, |_, _, b| {
            b.format == wl_shm::Format::Xrgb8888 && b.width == size.w && b.height == size.h && b.stride >= size.w * 4
        });
        matches!(shm, Ok(true))
    }
}

pub struct FrameData {
    session: SharedSession,
    buffer: Mutex<Option<WlBuffer>>,
    captured: std::sync::atomic::AtomicBool,
}

/// A frame waiting to be filled.
pub struct Capture {
    frame: ExtImageCopyCaptureFrameV1,
    buffer: WlBuffer,
    session: SharedSession,
}

impl Capture {
    fn wanted(&self) -> bool {
        self.frame.is_alive() && self.buffer.is_alive()
    }

    fn fail(self, reason: FailureReason) {
        if self.frame.is_alive() {
            self.frame.failed(reason);
        }
    }

    /// The screen this frame is a picture of, if it is one of a screen.
    pub fn output(&self) -> Option<Output> {
        match &self.session.lock().unwrap().source {
            Source::Output(output) => Some(output.clone()),
            _ => None,
        }
    }

    /// Whether the mouse pointer belongs in the picture.
    pub fn cursor(&self) -> bool {
        self.session.lock().unwrap().cursor
    }

    /// Whether a screen frame should be answered now, `serial` counting the screen's changes.
    pub fn due(&self, serial: u64) -> bool {
        self.session.lock().unwrap().last != Some(serial)
    }

    /// The graphics-card buffer to draw into, if the program sent one.
    fn dmabuf(&self) -> Option<Dmabuf> {
        get_dmabuf(&self.buffer).ok().cloned()
    }

    /// Drawing into a graphics-card buffer failed: stop offering them to this session and ask
    /// the program for a memory buffer instead, so the share carries on.
    fn fall_back_to_memory(self, error: &str) {
        tracing::warn!("sharing through graphics-card buffers failed ({error}); using memory instead");
        {
            let mut session = self.session.lock().unwrap();
            session.dmabuf = None;
            let size = session.size;
            if session.resource.is_alive() {
                session.announce(size);
            }
        }
        self.fail(FailureReason::BufferConstraints);
    }

    fn ready(self, transform: Transform, size: Size<i32, Buffer>, last: u64) {
        self.session.lock().unwrap().last = Some(last);
        self.frame.transform(transform.into());
        self.frame.damage(0, 0, size.w, size.h);
        let now = std::time::Duration::from(Clock::<Monotonic>::new().now());
        let seconds = now.as_secs();
        self.frame.presentation_time((seconds >> 32) as u32, seconds as u32, now.subsec_nanos());
        self.frame.ready();
    }

    /// Answer a screen frame from the elements just drawn on that screen.
    pub fn answer_output(
        self,
        renderer: &mut GlesRenderer,
        cache: &mut Option<crate::screencopy::RenderCache>,
        elements: &[OdinElement],
        background: [f32; 4],
        serial: u64,
    ) {
        let Some(output) = self.output() else { return self.fail(FailureReason::Unknown) };
        let Some(mode) = output.current_mode().map(|m| m.size) else { return self.fail(FailureReason::Unknown) };
        let size = Size::<i32, Buffer>::from((mode.w, mode.h));
        if size != self.session.lock().unwrap().size {
            return self.fail(FailureReason::BufferConstraints);
        }
        if let Some(dmabuf) = self.dmabuf() {
            let scale = output.current_scale().fractional_scale();
            let drawn = draw_into_dmabuf(renderer, dmabuf, (mode.w, mode.h).into(), scale, output.current_transform(), elements, background);
            return match drawn {
                Ok(()) => self.ready(output.current_transform(), size, serial),
                Err(e) => self.fall_back_to_memory(&e),
            };
        }
        let region = Rectangle::from_size(size);
        let drawn = crate::screencopy::draw_screen(renderer, cache, &output, region, elements, background, &self.buffer);
        match drawn {
            Ok(()) => self.ready(output.current_transform(), size, serial),
            Err(e) => {
                tracing::warn!("could not share the screen: {e}");
                self.fail(FailureReason::Unknown);
            }
        }
    }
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

/// Every window Odin knows, on any workspace or minimized, but not notification toasts or ones that never drew.
fn all_windows(state: &OdinState) -> Vec<Window> {
    state
        .space
        .elements()
        .cloned()
        .chain(state.stash.iter().map(|s| s.window.clone()))
        .chain(state.minimized.iter().map(|(w, _)| w.clone()))
        .filter(OdinState::is_listed)
        .collect()
}

fn find_window(state: &OdinState, surface: &WlSurface) -> Option<Window> {
    all_windows(state).into_iter().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface))
}

/// The scale a window is shared at: that of the screen it is on, so it is as sharp as it looks.
fn window_scale(state: &OdinState, window: &Window) -> f64 {
    state
        .space
        .outputs_for_element(window)
        .first()
        .map_or(1.0, |o| o.current_scale().fractional_scale())
}

/// The size of a window's picture, in buffer pixels.
pub fn window_size(logical: (i32, i32), scale: f64) -> Option<Size<i32, Buffer>> {
    let (w, h) = logical;
    if w <= 0 || h <= 0 || scale <= 0.0 {
        return None;
    }
    Some(Size::from((((w as f64) * scale).round().max(1.0) as i32, ((h as f64) * scale).round().max(1.0) as i32)))
}

/// What a source needs now: its buffer size, or `None` once it is gone.
fn current_size(state: &OdinState, source: &Source) -> Option<Size<i32, Buffer>> {
    match source {
        Source::Output(output) => {
            if !state.space.outputs().any(|o| o == output) {
                return None;
            }
            let mode = output.current_mode()?.size;
            Some(Size::from((mode.w, mode.h)))
        }
        Source::Window(surface) => {
            let window = find_window(state, surface)?;
            let geometry = window.geometry();
            // A window that has not drawn yet is shared at 1×1 until it does.
            Some(window_size((geometry.size.w, geometry.size.h), window_scale(state, &window)).unwrap_or(Size::from((1, 1))))
        }
        Source::Gone => None,
    }
}

/// Draw `elements` straight into a program's graphics-card buffer, and wait until the graphics
/// card has finished, since the program reads the buffer as soon as it hears `ready`.
fn draw_into_dmabuf<E: RenderElement<GlesRenderer>>(
    renderer: &mut GlesRenderer,
    dmabuf: Dmabuf,
    size: Size<i32, Physical>,
    scale: f64,
    transform: Transform,
    elements: &[E],
    background: [f32; 4],
) -> Result<(), String> {
    renderer.bind(dmabuf).map_err(|e| e.to_string())?;
    let mut tracker = OutputDamageTracker::new(size, scale, transform);
    let result = tracker
        .render_output(renderer, 0, elements, background)
        .map_err(|e| format!("{e:?}"))
        .and_then(|done| done.sync.wait().map_err(|_| "the graphics card did not finish".to_string()));
    let _ = renderer.unbind();
    result
}

/// One window's surfaces, placed so that what the shell calls the window starts at 0,0.
fn window_elements(renderer: &mut GlesRenderer, window: &Window, scale: f64) -> Result<Vec<WaylandSurfaceRenderElement<GlesRenderer>>, String> {
    let surface = window.toplevel().ok_or("not a window")?.wl_surface().clone();
    let geometry = window.geometry();
    // Windows may carry a margin of their own (shadows); only what the shell calls the window.
    let origin: Point<i32, Physical> = (
        (-(geometry.loc.x as f64) * scale).round() as i32,
        (-(geometry.loc.y as f64) * scale).round() as i32,
    )
        .into();
    Ok(render_elements_from_surface_tree(renderer, &surface, origin, scale, 1.0, Kind::Unspecified))
}

/// Draw one window alone at `size`.
fn draw_window(renderer: &mut GlesRenderer, window: &Window, size: Size<i32, Buffer>, scale: f64) -> Result<Vec<u8>, String> {
    let surface = window.toplevel().ok_or("not a window")?.wl_surface().clone();
    let geometry = window.geometry();
    // Windows may carry a margin of their own (shadows); only what the shell calls the window.
    let origin: Point<i32, Physical> = (
        (-(geometry.loc.x as f64) * scale).round() as i32,
        (-(geometry.loc.y as f64) * scale).round() as i32,
    )
        .into();
    let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
        render_elements_from_surface_tree(renderer, &surface, origin, scale, 1.0, Kind::Unspecified);
    let texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, size).map_err(|e| e.to_string())?;
    renderer.bind(texture).map_err(|e| e.to_string())?;
    let mut tracker = OutputDamageTracker::new((size.w, size.h), scale, Transform::Normal);
    let result = tracker
        .render_output(renderer, 0, &elements, BEHIND)
        .map_err(|e| format!("{e:?}"))
        .and_then(|_| renderer.copy_framebuffer(Rectangle::from_size(size), Fourcc::Xrgb8888).map_err(|e| e.to_string()))
        .and_then(|mapping| renderer.map_texture(&mapping).map(<[u8]>::to_vec).map_err(|e| e.to_string()));
    let _ = renderer.unbind();
    result
}

/// Once each pass of the main loop: stop sessions whose screen or window has gone, tell the
/// others about a new size, and drop frames nobody waits for. Window frames whose window has
/// drawn something new are answered here.
pub fn upkeep(state: &mut OdinState, renderer: &mut GlesRenderer) {
    for session in std::mem::take(&mut state.protocols.capture_sessions) {
        let size = {
            let source = session.lock().unwrap().source.clone();
            current_size(state, &source)
        };
        let mut s = session.lock().unwrap();
        if !s.resource.is_alive() {
            continue;
        }
        match size {
            None => s.stop(),
            Some(size) if size != s.size => s.announce(size),
            Some(_) => {}
        }
        drop(s);
        state.protocols.capture_sessions.push(session);
    }

    let mut waiting = Vec::new();
    for capture in std::mem::take(&mut state.protocols.captures) {
        if !capture.wanted() {
            continue;
        }
        let (source, size, stopped, last) = {
            let s = capture.session.lock().unwrap();
            (s.source.clone(), s.size, s.stopped, s.last)
        };
        if stopped {
            capture.fail(FailureReason::Stopped);
            continue;
        }
        // The size may have changed since the frame was asked for.
        if !capture.session.lock().unwrap().suits(&capture.buffer) {
            capture.fail(FailureReason::BufferConstraints);
            continue;
        }
        let Source::Window(surface) = &source else {
            waiting.push(capture);
            continue;
        };
        // Nothing of a window is given out while the screen is locked.
        let count = commits(surface);
        if state.is_locked() || last == Some(count) {
            waiting.push(capture);
            continue;
        }
        let Some(window) = find_window(state, surface) else {
            capture.fail(FailureReason::Stopped);
            continue;
        };
        let scale = window_scale(state, &window);
        if let Some(dmabuf) = capture.dmabuf() {
            let drawn = window_elements(renderer, &window, scale)
                .and_then(|elements| draw_into_dmabuf(renderer, dmabuf, (size.w, size.h).into(), scale, Transform::Normal, &elements, BEHIND));
            match drawn {
                Ok(()) => capture.ready(Transform::Normal, size, count),
                Err(e) => capture.fall_back_to_memory(&e),
            }
            continue;
        }
        match draw_window(renderer, &window, size, scale).and_then(|pixels| fill(&capture.buffer, size, &pixels)) {
            Ok(()) => capture.ready(Transform::Normal, size, count),
            Err(e) => {
                tracing::warn!("could not share a window: {e}");
                capture.fail(FailureReason::Unknown);
            }
        }
    }
    state.protocols.captures = waiting;
}

/// Keep the window list (`ext-foreign-toplevel-list`) in step with Odin's windows.
pub fn sync_toplevels(state: &mut OdinState) {
    let windows = all_windows(state);
    let mut listed = std::mem::take(&mut state.protocols.toplevels);
    listed.retain(|(surface, handle)| {
        let open = windows.iter().any(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface)) && surface.alive();
        if !open {
            handle.send_closed();
            state.protocols.toplevel_list.remove_toplevel(handle);
        }
        open
    });
    for window in &windows {
        let Some(toplevel) = window.toplevel() else { continue };
        let surface = toplevel.wl_surface().clone();
        let title = crate::ipc::title(window);
        let app_id = crate::ipc::app_id(window);
        match listed.iter().find(|(s, _)| *s == surface) {
            Some((_, handle)) => {
                if handle.title() != title || handle.app_id() != app_id {
                    handle.send_title(&title);
                    handle.send_app_id(&app_id);
                    handle.send_done();
                }
            }
            None => {
                let handle = state.protocols.toplevel_list.new_toplevel::<OdinState>(title, app_id);
                handle.user_data().insert_if_missing_threadsafe(|| surface.clone());
                listed.push((surface, handle));
            }
        }
    }
    state.protocols.toplevels = listed;
    state.protocols.toplevel_list.cleanup_closed_handles();
}

pub fn create_globals(display: &DisplayHandle) {
    display.create_global::<OdinState, ExtOutputImageCaptureSourceManagerV1, ()>(1, ());
    display.create_global::<OdinState, ExtForeignToplevelImageCaptureSourceManagerV1, ()>(1, ());
    display.create_global::<OdinState, ExtImageCopyCaptureManagerV1, ()>(1, ());
}

impl ForeignToplevelListHandler for OdinState {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.protocols.toplevel_list
    }
}
delegate_foreign_toplevel_list!(OdinState);

macro_rules! bind_with_unit {
    ($($manager:ty),*) => {$(
        impl GlobalDispatch<$manager, ()> for OdinState {
            fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, resource: New<$manager>, _: &(), data_init: &mut DataInit<'_, Self>) {
                data_init.init(resource, ());
            }
        }
    )*};
}
bind_with_unit!(
    ExtOutputImageCaptureSourceManagerV1,
    ExtForeignToplevelImageCaptureSourceManagerV1,
    ExtImageCopyCaptureManagerV1
);

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: ext_output_image_capture_source_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let ext_output_image_capture_source_manager_v1::Request::CreateSource { source, output } = request {
            let wanted = Output::from_resource(&output).map_or(Source::Gone, Source::Output);
            data_init.init(source, wanted);
        }
    }
}

impl Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, ()> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtForeignToplevelImageCaptureSourceManagerV1,
        request: ext_foreign_toplevel_image_capture_source_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let ext_foreign_toplevel_image_capture_source_manager_v1::Request::CreateSource { source, toplevel_handle } =
            request
        {
            let wanted = toplevel_surface(&toplevel_handle).map_or(Source::Gone, Source::Window);
            data_init.init(source, wanted);
        }
    }
}

fn toplevel_surface(handle: &ExtForeignToplevelHandleV1) -> Option<WlSurface> {
    let handle = ForeignToplevelHandle::from_resource(handle)?;
    if handle.is_closed() {
        return None;
    }
    handle.user_data().get::<WlSurface>().cloned()
}

impl Dispatch<ExtImageCaptureSourceV1, Source> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCaptureSourceV1,
        _: ext_image_capture_source_v1::Request,
        _: &Source,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for OdinState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureManagerV1,
        request: ext_image_copy_capture_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        use ext_image_copy_capture_manager_v1::{Options, Request};
        match request {
            Request::CreateSession { session, source, options } => {
                let source = source.data::<Source>().cloned().unwrap_or(Source::Gone);
                let cursor = options.into_result().is_ok_and(|o| o.contains(Options::PaintCursors));
                let shared: SharedSession = Arc::new(Mutex::new(Session {
                    // Replaced at once below; a session needs its resource to exist first.
                    resource: data_init.init(session, Arc::new(Mutex::new(None))),
                    source: source.clone(),
                    cursor,
                    size: Size::from((0, 0)),
                    last: None,
                    stopped: false,
                    dmabuf: state.protocols.capture_dmabuf.clone(),
                }));
                let resource = shared.lock().unwrap().resource.clone();
                if let Some(slot) = resource.data::<Arc<SessionSlot>>() {
                    *slot.lock().unwrap() = Some(shared.clone());
                }
                match current_size(state, &source) {
                    Some(size) => {
                        shared.lock().unwrap().announce(size);
                        state.protocols.capture_sessions.push(shared);
                    }
                    None => shared.lock().unwrap().stop(),
                }
            }
            Request::CreatePointerCursorSession { session, .. } => {
                // Not offered: the pointer is painted into the picture instead (`paint_cursors`).
                data_init.init(session, ());
            }
            _ => {}
        }
    }
}

/// A session's data: filled in right after the resource is made.
type SessionSlot = Mutex<Option<SharedSession>>;

impl Dispatch<ExtImageCopyCaptureSessionV1, Arc<SessionSlot>> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureSessionV1,
        request: ext_image_copy_capture_session_v1::Request,
        data: &Arc<SessionSlot>,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let ext_image_copy_capture_session_v1::Request::CreateFrame { frame } = request {
            let Some(session) = data.lock().unwrap().clone() else { return };
            data_init.init(
                frame,
                FrameData { session, buffer: Mutex::new(None), captured: std::sync::atomic::AtomicBool::new(false) },
            );
        }
    }

    fn destroyed(state: &mut Self, _: smithay::reexports::wayland_server::backend::ClientId, _: &ExtImageCopyCaptureSessionV1, data: &Arc<SessionSlot>) {
        if let Some(session) = data.lock().unwrap().take() {
            session.lock().unwrap().stopped = true;
            state.protocols.capture_sessions.retain(|s| !Arc::ptr_eq(s, &session));
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, ()> for OdinState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureCursorSessionV1,
        request: ext_image_copy_capture_cursor_session_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let ext_image_copy_capture_cursor_session_v1::Request::GetCaptureSession { session } = request {
            let resource = data_init.init(session, Arc::new(Mutex::new(None)));
            resource.stopped();
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, FrameData> for OdinState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ExtImageCopyCaptureFrameV1,
        request: ext_image_copy_capture_frame_v1::Request,
        data: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use ext_image_copy_capture_frame_v1::{Error, Request};
        match request {
            Request::AttachBuffer { buffer } => *data.buffer.lock().unwrap() = Some(buffer),
            Request::DamageBuffer { x, y, width, height } => {
                if x < 0 || y < 0 || width <= 0 || height <= 0 {
                    frame.post_error(Error::InvalidBufferDamage, "damage must be inside the buffer");
                }
            }
            Request::Capture => {
                if data.captured.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    frame.post_error(Error::AlreadyCaptured, "this frame was already captured");
                    return;
                }
                let Some(buffer) = data.buffer.lock().unwrap().clone() else {
                    frame.post_error(Error::NoBuffer, "no buffer was attached");
                    return;
                };
                let (suits, stopped) = {
                    let s = data.session.lock().unwrap();
                    (s.suits(&buffer), s.stopped)
                };
                if stopped {
                    frame.failed(FailureReason::Stopped);
                    return;
                }
                if !suits {
                    frame.failed(FailureReason::BufferConstraints);
                    return;
                }
                state.protocols.captures.push(Capture { frame: frame.clone(), buffer, session: data.session.clone() });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_card_buffers_offer_only_sharing_formats_grouped_by_format() {
        use smithay::backend::allocator::{Format, Modifier};
        let renderable = [
            Format { code: Fourcc::Xrgb8888, modifier: Modifier::Linear },
            Format { code: Fourcc::Nv12, modifier: Modifier::Linear },
            Format { code: Fourcc::Xrgb8888, modifier: Modifier::Invalid },
            Format { code: Fourcc::Argb8888, modifier: Modifier::Linear },
        ];
        let target = DmabufTarget::new(226 << 8 | 128, renderable).unwrap();
        assert_eq!(target.formats.len(), 2);
        assert_eq!(target.formats[0], (Fourcc::Xrgb8888, vec![u64::from(Modifier::Linear), u64::from(Modifier::Invalid)]));
        assert_eq!(target.formats[1].0, Fourcc::Argb8888);
        assert!(DmabufTarget::new(1, [Format { code: Fourcc::Nv12, modifier: Modifier::Linear }]).is_none());
    }

    #[test]
    fn a_window_is_shared_at_its_screen_scale() {
        assert_eq!(window_size((800, 600), 1.0), Some(Size::from((800, 600))));
        assert_eq!(window_size((800, 600), 1.5), Some(Size::from((1200, 900))));
        assert_eq!(window_size((333, 201), 1.25), Some(Size::from((416, 251))));
        assert_eq!(window_size((0, 600), 1.0), None);
        assert_eq!(window_size((800, 600), 0.0), None);
    }
}
