//! The real screens: finding them, setting them up as Settings asks, and drawing on them.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use calloop::{generic::Generic, EventLoop, Interest, PostAction};
use smithay::{
    backend::{
        input::InputEvent,
        allocator::{
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{
            compositor::{DrmCompositor, FrameFlags},
            DrmDevice, DrmDeviceFd, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode, NodeType, VrrSupport,
        },
        egl::{EGLContext, EGLDevice, EGLDisplay},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::{
                solid::{SolidColorBuffer, SolidColorRenderElement},
                Kind,
            },
            gles::GlesRenderer,
            utils::with_renderer_surface_state,
            Color32F, ImportDma,
        },
        session::{libseat::LibSeatSession, Event as SessionEvent, Session},
        udev::{primary_gpu, UdevBackend, UdevEvent},
    },
    desktop::{
        layer_map_for_output,
        utils::{send_frames_surface_tree, OutputPresentationFeedback},
        PopupManager, Window,
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
        drm::control::{connector, crtc, Device, Mode as DrmMode, ModeFlags, ModeTypeFlags},
        input::Libinput,
        rustix::fs::OFlags,
        wayland_server::{backend::GlobalId, protocol::wl_surface::WlSurface, Display, Resource},
    },
    utils::{Clock, DeviceFd, Logical, Monotonic, Point, Rectangle, Transform},
    wayland::{dmabuf::DmabufFeedbackBuilder, presentation::Refresh, shell::wlr_layer::Layer},
};
use tracing::{error, info, warn};

use crate::{
    anim::{Animator, Band, OdinElement, Part, Role},
    cursor::{cursor_elements, drag_icon_elements},
    display::{self, ModeId},
    hdr,
    input,
    screencopy,
    state::OdinState,
};

type OdinDrmComp =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmDevice<DrmDeviceFd>, OutputPresentationFeedback, DrmDeviceFd>;

/// The colour behind everything.
const BACKGROUND: [f32; 4] = [0.051, 0.059, 0.078, 1.0];

/// One connected screen.
struct Screen {
    name: String,
    connector: connector::Handle,
    crtc: crtc::Handle,
    modes: Vec<DrmMode>,
    ids: Vec<ModeId>,
    preferred: usize,
    physical: (u32, u32),
    output: Output,
    /// Present while programs may see the screen.
    global: Option<GlobalId>,
    /// Present while the screen is switched on.
    compositor: Option<OdinDrmComp>,
    /// The mode in use.
    current: usize,
    vrr_capable: bool,
    /// What switches this screen into HDR, if it can do it.
    hdr_link: Option<hdr::Link>,
    /// The same, for switching HDR off even where it cannot be switched on.
    sdr_link: hdr::Link,
    /// Present while the screen is driven in HDR.
    hdr: Option<hdr::Picture>,
    /// What the screen was last told: HDR white, or SDR. `None` before the first time.
    told: Option<Option<u32>>,
    /// Entries in the colour ramp; 0 when the hardware has none.
    gamma_length: usize,
    /// Night light is drawn as a tint because the colour ramp could not be set.
    tint: Option<u32>,
    /// Persistent offscreen target used while one or more screen-copy streams are active.
    copy_cache: Option<crate::screencopy::RenderCache>,
    tint_buffer: SolidColorBuffer,
    /// The shape a window would snap to while it is being dragged to an edge.
    snap_buffer: SolidColorBuffer,
    pending: Option<Instant>,
    /// True once a frame showing only the lock has been put on this screen.
    lock_drawn: bool,
    first_frame: bool,
    /// When programs were last told to draw their next frame.
    callbacks_at: Instant,
    /// Counts the changes to the picture, for programs copying it only when it changes.
    serial: u64,
    animator: Animator,
}

/// A mode's refresh rate in thousandths of a hertz.
fn refresh_of(mode: &DrmMode) -> u32 {
    let (htotal, vtotal) = (u64::from(mode.hsync().2), u64::from(mode.vsync().2));
    if htotal == 0 || vtotal == 0 {
        return mode.vrefresh() * 1000;
    }
    let mut rate = u64::from(mode.clock()) * 1_000_000 / (htotal * vtotal);
    if mode.flags().contains(ModeFlags::INTERLACE) {
        rate *= 2;
    }
    if mode.flags().contains(ModeFlags::DBLSCAN) {
        rate /= 2;
    }
    rate as u32
}

fn wayland_mode(mode: ModeId) -> Mode {
    Mode { size: (mode.width.into(), mode.height.into()).into(), refresh: mode.refresh as i32 }
}

/// The resolutions a connector offers now, and which of them it prefers.
fn modes_of(info: &connector::Info) -> (Vec<DrmMode>, Vec<ModeId>, usize) {
    let modes: Vec<DrmMode> = info.modes().to_vec();
    let ids = modes
        .iter()
        .map(|m| ModeId { width: m.size().0, height: m.size().1, refresh: refresh_of(m) })
        .collect();
    let preferred = modes.iter().position(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED)).unwrap_or(0);
    (modes, ids, preferred)
}

/// Look at what is plugged in. New screens are added to `screens`, unplugged ones removed,
/// and the others get their list of resolutions again.
fn scan(drm: &DrmDevice, state: &mut OdinState, screens: &mut Vec<Screen>) -> Result<(), Box<dyn std::error::Error>> {
    let resources = drm.resource_handles()?;
    let mut connected = Vec::new();
    for handle in resources.connectors() {
        let Ok(info) = drm.get_connector(*handle, true) else { continue };
        if info.state() == connector::State::Connected && !info.modes().is_empty() {
            connected.push(info);
        }
    }

    // Gone ones first, which frees their drivers for new ones.
    let mut index = 0;
    while index < screens.len() {
        if connected.iter().any(|info| info.handle() == screens[index].connector) {
            index += 1;
            continue;
        }
        let mut gone = screens.remove(index);
        info!("screen {} unplugged", gone.name);
        switch_off(state, &mut gone);
    }

    for info in connected {
        if let Some(screen) = screens.iter_mut().find(|s| s.connector == info.handle()) {
            // A virtual machine's window being resized shows up as the same screen
            // preferring another resolution. A television switching inputs can too.
            let (modes, ids, preferred) = modes_of(&info);
            if modes != screen.modes {
                info!("screen {} offers new resolutions; preferred {}", screen.name, ids[preferred].text());
                (screen.modes, screen.ids, screen.preferred) = (modes, ids, preferred);
                screen.current = preferred;
            }
            continue;
        }
        let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
        // A display driver (CRTC) that can feed this connector and is not in use.
        let crtc = info
            .encoders()
            .iter()
            .filter_map(|e| drm.get_encoder(*e).ok())
            .flat_map(|e| resources.filter_crtcs(e.possible_crtcs()))
            .find(|c| screens.iter().all(|s| s.crtc != *c));
        let Some(crtc) = crtc else {
            warn!("no free display driver for {name}");
            continue;
        };

        let (modes, ids, preferred) = modes_of(&info);
        let physical = info.size().unwrap_or((0, 0));
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (physical.0 as i32, physical.1 as i32).into(),
                subpixel: Subpixel::Unknown,
                make: "ValkyrieOS".into(),
                model: name.clone(),
            },
        );
        let vrr_capable = drm
            .get_properties(info.handle())
            .ok()
            .map(|properties| {
                properties.into_iter().any(|(property, value)| {
                    value != 0
                        && drm.get_property(property).is_ok_and(|p| p.name().to_bytes() == b"vrr_capable")
                })
            })
            .unwrap_or(false);
        let (hdr_link, sdr_link) = hdr::Link::find(drm, info.handle());
        let gamma_length = drm.get_crtc(crtc).map_or(0, |c| c.gamma_length() as usize);
        info!("screen {name} connected");
        screens.push(Screen {
            name,
            connector: info.handle(),
            crtc,
            modes,
            ids,
            preferred,
            physical,
            output,
            global: None,
            compositor: None,
            current: preferred,
            vrr_capable,
            hdr_link,
            sdr_link,
            hdr: None,
            told: None,
            gamma_length,
            tint: None,
            copy_cache: None,
            tint_buffer: SolidColorBuffer::default(),
            snap_buffer: SolidColorBuffer::default(),
            pending: None,
            lock_drawn: false,
            first_frame: true,
            callbacks_at: Instant::now(),
            serial: 0,
            animator: Animator::new(),
        });
    }
    Ok(())
}

/// Stop driving a screen and take it away from programs.
fn switch_off(state: &mut OdinState, screen: &mut Screen) {
    state.remove_output(&screen.output);
    if let Some(global) = screen.global.take() {
        state.display_handle.disable_global::<OdinState>(global);
    }
    if let Some(mut compositor) = screen.compositor.take() {
        if let Err(e) = compositor.clear() {
            warn!("could not switch off {}: {e}", screen.name);
        }
    }
    screen.pending = None;
}

/// What the layout came out as, for Settings.
#[derive(Default)]
struct Layout {
    primary: String,
    mirrored: bool,
    can_mirror: bool,
}

struct Gpu {
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
}

/// Set every screen up the way the settings ask.
fn apply(gpu: &mut Gpu, state: &mut OdinState, screens: &mut [Screen]) -> Result<Layout, String> {
    let prefs = state.displays.prefs.clone();
    let mut on: Vec<usize> = (0..screens.len()).filter(|i| prefs.screen(&screens[*i].name).enabled).collect();
    // Never leave every screen off, whatever the settings say.
    if on.is_empty() && !screens.is_empty() {
        on.push(0);
    }
    let named = |name: &str| on.iter().copied().find(|i| screens[*i].name == name);
    let primary = prefs
        .primary
        .as_deref()
        .and_then(named)
        // A laptop's own panel, else whatever comes first.
        .or_else(|| on.iter().copied().find(|i| screens[*i].name.starts_with("eDP")))
        .or_else(|| on.first().copied());
    let Some(primary) = primary else { return Ok(Layout::default()) };
    // The primary first.
    on.sort_by_key(|i| *i != primary);

    let shared = if on.len() > 1 {
        let modes: Vec<(&[display::ModeId], usize)> =
            on.iter().map(|i| (screens[*i].ids.as_slice(), screens[*i].preferred)).collect();
        display::common_size(&modes)
    } else {
        None
    };
    let mirrored = prefs.mirror && shared.is_some();

    let windows = state.remember_windows();
    for (index, screen) in screens.iter_mut().enumerate() {
        if !on.contains(&index) && (screen.compositor.is_some() || screen.global.is_some()) {
            switch_off(state, screen);
        }
    }

    let primary_prefs = prefs.screen(&screens[primary].name);
    let mut sizes = Vec::new();
    for &index in &on {
        let screen = &mut screens[index];
        let own = prefs.screen(&screen.name);
        // A mirror shows the same picture, so it takes the primary's scale and rotation.
        let look = if mirrored { &primary_prefs } else { &own };
        let wanted = match shared {
            Some((width, height)) if mirrored => {
                Some(ModeId { width, height, refresh: own.mode.map_or(60_000, |m| m.refresh) })
            }
            _ => own.mode,
        };
        let chosen = display::pick_mode(&screen.ids, wanted, screen.preferred);
        let mode = screen.ids[chosen];
        let transform = match look.rotate {
            // Wayland counts counter-clockwise.
            90 => Transform::_270,
            180 => Transform::_180,
            270 => Transform::_90,
            _ => Transform::Normal,
        };
        let scale = if look.scale % 100 == 0 {
            Scale::Integer((look.scale / 100) as i32)
        } else {
            Scale::Fractional(f64::from(look.scale) / 100.0)
        };
        screen.output.change_current_state(Some(wayland_mode(mode)), Some(transform), Some(scale), None);
        screen.output.set_preferred(wayland_mode(screen.ids[screen.preferred]));

        let deep = own.hdr && screen.hdr_link.is_some() && !mirrored;
        if deep != screen.hdr.is_some() {
            // Going into or out of HDR needs buffers of another depth, so start again.
            if let Some(mut compositor) = screen.compositor.take() {
                if let Err(e) = compositor.clear() {
                    warn!("could not switch off {}: {e}", screen.name);
                }
            }
            screen.hdr = None;
        }
        match &mut screen.compositor {
            Some(compositor) => {
                if screen.current != chosen || compositor.pending_mode() != screen.modes[chosen] {
                    compositor
                        .use_mode(screen.modes[chosen])
                        .map_err(|e| format!("{} cannot use {}: {e}", screen.name, mode.text()))?;
                }
                compositor.reset_buffers();
            }
            None => {
                let surface = gpu
                    .drm
                    .create_surface(screen.crtc, screen.modes[chosen], &[screen.connector])
                    .map_err(|e| format!("{} could not be switched on: {e}", screen.name))?;
                let allocator =
                    GbmAllocator::new(gpu.gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
                let formats =
                    gpu.renderer.egl_context().dmabuf_render_formats().iter().copied().collect::<Vec<_>>();
                let colours: &[Fourcc] = if deep {
                    &[Fourcc::Xrgb2101010, Fourcc::Argb2101010, Fourcc::Argb8888, Fourcc::Xrgb8888]
                } else {
                    &[Fourcc::Argb8888, Fourcc::Xrgb8888]
                };
                let compositor = DrmCompositor::new(
                    &screen.output,
                    surface,
                    None,
                    allocator,
                    gpu.gbm.clone(),
                    colours.iter().copied(),
                    formats,
                    gpu.drm.cursor_size(),
                    None,
                )
                .map_err(|e| format!("{} could not be switched on: {e}", screen.name))?;
                screen.compositor = Some(compositor);
            }
        }
        screen.current = chosen;
        match &mut screen.hdr {
            Some(picture) => picture.set_white(own.white),
            None if deep => {
                let picture = hdr::Picture::new(&mut gpu.renderer, own.white)
                    .map_err(|e| format!("{}: HDR could not be prepared: {e}", screen.name))?;
                screen.hdr = Some(picture);
            }
            None => {}
        }
        tell_hdr(&gpu.drm, screen)?;
        if let Some(compositor) = &mut screen.compositor {
            let vrr = own.vrr && screen.vrr_capable;
            if vrr != compositor.vrr_enabled()
                && !matches!(compositor.vrr_supported(screen.connector), Ok(VrrSupport::NotSupported) | Err(_))
            {
                if let Err(e) = compositor.use_vrr(vrr) {
                    warn!("adaptive sync on {}: {e}", screen.name);
                }
            }
        }
        screen.pending = None;
        screen.first_frame = true;
        screen.lock_drawn = false;

        let turned = transform.transform_size(wayland_mode(mode).size);
        let logical = turned.to_f64().to_logical(f64::from(look.scale) / 100.0).to_i32_round::<i32>();
        sizes.push(((logical.w, logical.h), own.place, own.pos));
        info!("{}: {} at {}%, rotated {}", screen.name, mode.text(), look.scale, look.rotate);
    }

    let positions = if mirrored { vec![(0, 0); on.len()] } else { display::arrange_with_pos(&sizes) };
    for (&index, position) in on.iter().zip(positions) {
        let screen = &mut screens[index];
        screen.output.change_current_state(None, None, None, Some(position.into()));
        if screen.global.is_none() {
            screen.global = Some(screen.output.create_global::<OdinState>(&state.display_handle));
        }
        state.space.map_output(&screen.output, position);
    }
    state.primary = Some(screens[primary].output.clone());
    state.outputs_changed(windows);

    Ok(Layout { primary: screens[primary].name.clone(), mirrored, can_mirror: shared.is_some() })
}

/// Tell the screen whether HDR or SDR is coming, when that is news to it.
fn tell_hdr(drm: &DrmDevice, screen: &mut Screen) -> Result<(), String> {
    let wanted = screen.hdr.as_ref().map(|picture| picture.white);
    if screen.told == Some(wanted) {
        return Ok(());
    }
    let link = screen.hdr_link.unwrap_or(screen.sdr_link);
    match link.set(drm, wanted) {
        Ok(()) => {
            screen.told = Some(wanted);
            Ok(())
        }
        Err(e) if wanted.is_some() => Err(format!("{} would not switch to HDR: {e}", screen.name)),
        // Leaving a screen in SDR must not stop anything.
        Err(e) => {
            warn!("could not switch {} to SDR: {e}", screen.name);
            Ok(())
        }
    }
}

/// Warm the colours, or put them back. Where the hardware cannot, remember to tint instead.
fn night_light(drm: &DrmDevice, screen: &mut Screen, warmth: Option<u32>) {
    screen.tint = None;
    let mut done = false;
    if screen.gamma_length > 1 {
        // A colour ramp would bend the HDR curve, so in HDR the ramp stays straight.
        let ramp = if screen.hdr.is_some() { 0 } else { warmth.unwrap_or(0) };
        let [red, green, blue] = display::warm_ramps(ramp, screen.gamma_length);
        match drm.set_gamma(screen.crtc, &red, &green, &blue) {
            Ok(()) => done = screen.hdr.is_none(),
            Err(e) => warn!("colour ramp on {}: {e}", screen.name),
        }
    }
    if !done {
        screen.tint = warmth;
    }
}

/// Which graphics card drives the screens, as `card0`. Set once at start-up.
static PRIMARY_CARD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Screens plugged into other graphics cards than the one in use. `entries` are the names of
/// folders in `/sys/class/drm` (such as `card1-HDMI-A-1`) with what their `status` file says.
fn unused_outputs(primary_card: &str, entries: &[(String, String)]) -> Vec<String> {
    let mine = format!("{primary_card}-");
    let mut found: Vec<String> = entries
        .iter()
        .filter(|(folder, status)| status.trim() == "connected" && folder.starts_with("card") && !folder.starts_with(&mine))
        .filter_map(|(folder, _)| folder.split_once('-').map(|(_, port)| port.to_string()))
        .collect();
    found.sort();
    found
}

fn other_card_outputs() -> Vec<String> {
    let Some(primary) = PRIMARY_CARD.get() else { return Vec::new() };
    let entries: Vec<(String, String)> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let status = std::fs::read_to_string(entry.path().join("status")).ok()?;
            Some((entry.file_name().to_string_lossy().into_owned(), status))
        })
        .collect();
    unused_outputs(primary, &entries)
}

/// The state of the screens, for Settings. Tab separated, one fact per line.
fn describe(state: &OdinState, screens: &[Screen], layout: &Layout, night: bool) -> String {
    let prefs = &state.displays.prefs;
    let mut text = format!(
        "primary\t{}\nmirror\t{}\t{}\nnight\t{}\t{}\t{}\t{}\t{}\t{}\nblank\t{}\n",
        layout.primary,
        display::switch(layout.mirrored),
        if layout.can_mirror { "available" } else { "unavailable" },
        prefs.night.text(),
        prefs.warmth,
        display::clock_text(prefs.from),
        display::clock_text(prefs.to),
        if night { "active" } else { "inactive" },
        if screens.iter().any(|s| s.compositor.is_some() && s.gamma_length > 1) { "ramp" } else { "tint" },
        prefs.blank,
    );
    if let Some(seconds) = state.displays.seconds_left(Instant::now()) {
        text += &format!("trial\t{seconds}\n");
    }
    // Screens on a second graphics card are not driven yet; Settings says so.
    for port in other_card_outputs() {
        text += &format!("unused\t{port}\n");
    }
    for screen in screens {
        let own = prefs.screen(&screen.name);
        let position = state.space.output_geometry(&screen.output).map(|g| g.loc).unwrap_or_default();
        text += &format!(
            "output\t{}\t{}\t{}\t{}\t{}\t{}\t{},{}\t{}\t{}x{}\n",
            screen.name,
            display::switch(screen.compositor.is_some()),
            screen.ids[screen.current].text(),
            own.scale,
            own.rotate,
            own.place.text(),
            position.x,
            position.y,
            if screen.vrr_capable { display::switch(own.vrr) } else { "unsupported" },
            screen.physical.0,
            screen.physical.1,
        );
        let hdr = if screen.hdr_link.is_none() { "unsupported" } else { display::switch(own.hdr) };
        text += &format!(
            "hdr\t{}\t{hdr}\t{}\t{}\n",
            screen.name,
            own.white,
            screen.hdr_link.and_then(|link| link.peak).unwrap_or(0),
        );
        for (index, mode) in screen.ids.iter().enumerate() {
            let preferred = if index == screen.preferred { "preferred" } else { "" };
            text += &format!("mode\t{}\t{}\t{preferred}\n", screen.name, mode.text());
        }
    }
    text
}

fn publish(text: &str) {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else { return };
    let path = Path::new(&runtime).join("odin-displays");
    let temporary = Path::new(&runtime).join("odin-displays.tmp");
    if let Err(e) = std::fs::write(&temporary, text).and_then(|()| std::fs::rename(temporary, path)) {
        warn!("could not publish the screen list: {e}");
    }
}

/// Add a surface's menus and tooltips, each of which animates on its own.
fn push_popups(
    parts: &mut Vec<Part>,
    surface: &WlSurface,
    band: Band,
    // The top left corner of what the surface visibly covers.
    corner: Point<i32, Logical>,
    scale: f64,
) {
    for (popup, offset) in PopupManager::popups_for_surface(surface) {
        let geometry = popup.geometry();
        let size = if geometry.size.w > 0 && geometry.size.h > 0 {
            geometry.size
        } else {
            with_renderer_surface_state(popup.wl_surface(), |s| s.surface_size())
                .flatten()
                .unwrap_or_default()
        };
        parts.push(Part {
            surface: popup.wl_surface().clone(),
            role: Role::Popup,
            band,
            origin: (corner + offset - geometry.loc).to_physical_precise_round(scale),
            rect: Rectangle::new(corner + offset, size).to_physical_precise_round(scale),
            maximized: false,
        });
    }
}

/// The candidate list of an input method, just under the text cursor (above it near the bottom
/// of the screen), in front of everything.
fn push_input_popups(parts: &mut Vec<Part>, state: &OdinState, output: &Output, screen: Point<i32, Logical>, scale: f64) {
    let Some(bounds) = state.space.output_geometry(output) else { return };
    for popup in &state.protocols.im_popups {
        let Some(parent) = popup.get_parent().filter(|_| popup.alive()) else { continue };
        let Some(window) = state.window_for_surface(&crate::protocols::root_surface(&parent.surface)) else { continue };
        if state.output_of_window(&window).as_ref() != Some(output) {
            continue;
        }
        let Some(size) = with_renderer_surface_state(popup.wl_surface(), |s| s.surface_size()).flatten() else {
            continue;
        };
        let cursor = popup.text_input_rectangle();
        let mut corner = parent.location.loc + cursor.loc + Point::from((0, cursor.size.h)) - screen;
        if corner.y + size.h > bounds.size.h {
            corner.y = (corner.y - cursor.size.h - size.h).max(0);
        }
        corner.x = corner.x.clamp(0, (bounds.size.w - size.w).max(0));
        parts.push(Part {
            surface: popup.wl_surface().clone(),
            role: Role::Popup,
            band: Band::Panels,
            origin: corner.to_physical_precise_round(scale),
            rect: Rectangle::new(corner, size).to_physical_precise_round(scale),
            maximized: false,
        });
    }
}

/// Everything on one screen, front to back: overlay and top panels, windows, then the desktop
/// and the wallpaper. (Smithay's own helper stacks the two lowest layers in the order they were
/// created, which lets a restarted wallpaper cover the desktop icons.)
fn scene_parts(state: &OdinState, output: &Output, scale: f64) -> Vec<Part> {
    let layers = layer_map_for_output(output);
    let screen = state.space.output_geometry(output).map(|g| g.loc).unwrap_or_default();
    let mut parts = Vec::new();
    push_input_popups(&mut parts, state, output, screen, scale);
    let panels = |parts: &mut Vec<Part>, kind: Layer, band: Band| {
        for layer in layers.layers_on(kind).rev() {
            let Some(geometry) = layers.layer_geometry(layer) else { continue };
            if matches!(kind, Layer::Overlay | Layer::Top) {
                push_popups(parts, layer.wl_surface(), band, geometry.loc, scale);
            }
            parts.push(Part {
                surface: layer.wl_surface().clone(),
                role: Role::of_layer(layer.namespace()),
                band,
                origin: geometry.loc.to_physical_precise_round(scale),
                rect: geometry.to_physical_precise_round(scale),
                maximized: false,
            });
        }
    };

    // The desktop's right-click menu belongs in front of everything, not behind windows.
    for kind in [Layer::Bottom, Layer::Background] {
        for layer in layers.layers_on(kind).rev() {
            let Some(geometry) = layers.layer_geometry(layer) else { continue };
            push_popups(&mut parts, layer.wl_surface(), Band::Panels, geometry.loc, scale);
        }
    }
    panels(&mut parts, Layer::Overlay, Band::Panels);
    let add_window = |parts: &mut Vec<Part>, window: &Window, band: Band| {
        let Some(location) = state.space.element_location(window) else { return };
        let Some(toplevel) = window.toplevel() else { return };
        let geometry = window.geometry();
        let corner = location - screen;
        push_popups(parts, toplevel.wl_surface(), band, corner, scale);
        parts.push(Part {
            surface: toplevel.wl_surface().clone(),
            role: Role::Window,
            band,
            origin: (corner - geometry.loc).to_physical_precise_round(scale),
            rect: Rectangle::new(corner, geometry.size).to_physical_precise_round(scale),
            maximized: state.is_fullscreen(window) || state.maximized.iter().any(|(w, _)| w == window),
        });
    };
    // A fullscreen window in front goes over the dock and other top panels. Bands are
    // drawn one over another, so it joins the panels' band, just ahead of them.
    let covering = state.covering_window(output);
    if let Some(window) = &covering {
        add_window(&mut parts, window, Band::Panels);
    }
    panels(&mut parts, Layer::Top, Band::Panels);
    for window in state.space.elements().rev().filter(|w| covering.as_ref() != Some(*w)) {
        add_window(&mut parts, window, Band::Windows);
    }
    panels(&mut parts, Layer::Bottom, Band::Desktop);
    panels(&mut parts, Layer::Background, Band::Wallpaper);
    parts
}

/// The programs on a screen that asked to be told when their picture appears.
fn awaiting_feedback(state: &OdinState, output: &Output) -> OutputPresentationFeedback {
    let mut feedback = OutputPresentationFeedback::new(output);
    if state.is_locked() {
        return feedback;
    }
    for window in state.space.elements() {
        if state.output_of_window(window).as_ref() == Some(output) {
            window.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| wp_presentation_feedback::Kind::empty(),
            );
        }
    }
    for layer in layer_map_for_output(output).layers() {
        layer.take_presentation_feedback(
            &mut feedback,
            |_, _| Some(output.clone()),
            |_, _| wp_presentation_feedback::Kind::empty(),
        );
    }
    feedback
}

/// A frame reached the screen: pass the exact moment on.
fn shown(mut feedback: OutputPresentationFeedback, output: &Output, metadata: Option<DrmEventMetadata>) {
    let (time, sequence, flags) = match metadata {
        Some(DrmEventMetadata { time: DrmEventTime::Monotonic(time), sequence }) => (
            time,
            sequence,
            wp_presentation_feedback::Kind::Vsync
                | wp_presentation_feedback::Kind::HwClock
                | wp_presentation_feedback::Kind::HwCompletion,
        ),
        _ => (Duration::from(Clock::<Monotonic>::new().now()), 0, wp_presentation_feedback::Kind::Vsync),
    };
    let refresh = output
        .current_mode()
        .filter(|m| m.refresh > 0)
        .map_or(Refresh::Unknown, |m| Refresh::Fixed(Duration::from_secs_f64(1000.0 / f64::from(m.refresh))));
    feedback.presented::<_, Monotonic>(time, refresh, u64::from(sequence), flags);
}

/// Draw one screen if it is ready for another frame.
fn draw(
    gpu: &mut Gpu,
    state: &OdinState,
    screen: &mut Screen,
    mirrored: bool,
    start_time: Instant,
    copies: &mut Vec<screencopy::Copy>,
    captures: &mut Vec<crate::imagecopy::Capture>,
) {
    // Clear a stale frame after 100ms if its VBlank didn't arrive.
    if screen.pending.is_some_and(|t| t.elapsed() <= Duration::from_millis(100)) {
        return;
    }
    let Some(compositor) = screen.compositor.as_mut() else { return };
    let output = &screen.output;
    let Some(geometry) = state.space.output_geometry(output) else { return };
    let scale = output.current_scale().fractional_scale();
    let size = output.current_mode().map(|m| m.size).unwrap_or_default();
    let size = output.current_transform().transform_size(size);

    // The pointer goes first, which means it is drawn on top.
    let location = state.seat.get_pointer().map(|p| p.current_location()).unwrap_or_default();
    let mut frame: Vec<OdinElement> = cursor_elements(
        &mut gpu.renderer,
        &state.cursor_status,
        &state.default_cursor,
        location - geometry.loc.to_f64(),
        scale,
        state.prefs.pointer_size,
    )
    .into_iter()
    .map(OdinElement::Cursor)
    .collect();
    // What is being dragged: under the pointer, over everything else (the night light too), and
    // left out of screen pictures that leave out the pointer. Never drawn over the lock screen.
    if !state.is_locked() {
        if let Some(icon) = &state.drag_icon {
            let at = location - geometry.loc.to_f64();
            frame.extend(drag_icon_elements(&mut gpu.renderer, icon, at, scale).into_iter().map(OdinElement::Cursor));
        }
    }
    let pointer_parts = frame.len();

    // Night light without hardware help: an amber sheet over everything.
    if let Some(warmth) = screen.tint {
        let alpha = 0.22 * warmth as f32 / 100.0;
        screen.tint_buffer.update((size.w, size.h), [alpha, alpha * 0.45, 0.0, alpha]);
        frame.push(OdinElement::Veil(SolidColorRenderElement::from_buffer(
            &screen.tint_buffer,
            (0, 0),
            1.0,
            1.0,
            Kind::Unspecified,
        )));
    }

    // Where a dragged window would land. Goes over the windows, under the pointer.
    if let Some((snap, target)) = state.snap_preview.as_ref().filter(|(_, o)| *o == screen.output) {
        if let Some(area) = state.usable_area(target) {
            let rect = crate::workspaces::snap_rect(area, *snap);
            let rect: Rectangle<i32, smithay::utils::Physical> =
                Rectangle::new(rect.loc - geometry.loc, rect.size).to_f64().to_physical(scale).to_i32_round();
            screen.snap_buffer.update((rect.size.w, rect.size.h), [0.533 * 0.28, 0.753 * 0.28, 0.816 * 0.28, 0.28]);
            frame.push(OdinElement::Veil(SolidColorRenderElement::from_buffer(
                &screen.snap_buffer,
                (rect.loc.x, rect.loc.y),
                1.0,
                1.0,
                Kind::Unspecified,
            )));
        }
    }

    crate::protocols::tell_scales(state, output);
    let now = Instant::now();
    if state.is_locked() {
        // Nothing but this screen's lock surface is drawn: no windows, no panels.
        let surface = state.lock_surface_for(output);
        frame.extend(screen.animator.locked(&mut gpu.renderer, surface.as_ref(), size, scale, now));
    } else {
        // A mirror shows the primary screen's panels and windows.
        let source = match &state.primary {
            Some(primary) if mirrored => primary,
            _ => output,
        };
        let parts = scene_parts(state, source, scale);
        let minimized = state
            .minimized
            .iter()
            .filter_map(|(w, _)| w.toplevel().map(|t| t.wl_surface().id()))
            .collect();
        let desktop = screen.animator.desktop(&mut gpu.renderer, &parts, minimized, size, scale, now);
        // Asked after the desktop, which is what notices an unlock: the sheet has to
        // be on the very first unlocked frame, or the desktop flashes before fading.
        frame.extend(screen.animator.veil(size, BACKGROUND, now));
        frame.extend(desktop);
    }

    let mut queued = false;
    // In HDR everything, the pointer too, goes through the shader, so no hardware planes.
    let drawn = match &mut screen.hdr {
        Some(picture) => picture.draw(&mut gpu.renderer, &frame, size, scale, BACKGROUND).and_then(|signal| {
            compositor
                .render_frame::<_, _>(&mut gpu.renderer, &[signal], Color32F::from(BACKGROUND), FrameFlags::empty())
                .map(|result| result.is_empty)
                .map_err(|e| format!("{e:?}"))
        }),
        None => compositor
            // Overlay planes are left alone: with programs now handing over graphics card
            // buffers, some drivers show them wrongly.
            .render_frame::<_, _>(
                &mut gpu.renderer,
                &frame,
                Color32F::from(BACKGROUND),
                FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT | FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT,
            )
            .map(|result| result.is_empty)
            .map_err(|e| format!("{e:?}")),
    };
    match drawn {
        Ok(unchanged) => {
            if !unchanged {
                screen.serial += 1;
            }
            // An unchanged picture means the lock is already what is on screen.
            screen.lock_drawn = state.is_locked();
            if screen.first_frame || !unchanged {
                if let Err(e) = compositor.queue_frame(awaiting_feedback(state, output)) {
                    screen.lock_drawn = false;
                    error!("queue_frame failed on {}: {e:?}", screen.name);
                } else {
                    screen.first_frame = false;
                    queued = true;
                    screen.pending = Some(Instant::now());
                }
            }
        }
        Err(e) => error!("render_frame failed on {}: {e}", screen.name),
    }

    // Pictures for screenshots and screen sharing, without the night light's amber.
    if screen.tint.is_some() {
        frame.remove(pointer_parts);
    }
    let serial = screen.serial;
    let (ready, waiting): (Vec<_>, Vec<_>) =
        std::mem::take(copies).into_iter().partition(|c| c.shot.output == screen.output && c.due(serial));
    *copies = waiting;
    for copy in ready {
        let from = if copy.shot.cursor { 0 } else { pointer_parts };
        copy.answer(&mut gpu.renderer, &mut screen.copy_cache, &frame[from..], BACKGROUND, serial);
    }
    // The same for screen sharing through ext-image-copy-capture.
    let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(captures)
        .into_iter()
        .partition(|c| c.output().as_ref() == Some(&screen.output) && c.due(serial));
    *captures = waiting;
    for capture in ready {
        let from = if capture.cursor() { 0 } else { pointer_parts };
        capture.answer_output(&mut gpu.renderer, &mut screen.copy_cache, &frame[from..], BACKGROUND, serial);
    }

    // Small pictures of the windows, for Alt+Tab. Once, whichever screen is drawn first.
    let wanted = state.thumbs_wanted.borrow_mut().take();
    if let Some(windows) = wanted {
        crate::thumbs::write_all(&mut gpu.renderer, &windows, crate::thumbs::directory());
    }
    // And for the taskbar's hover previews; never while locked.
    let wanted = state.previews_wanted.borrow_mut().take();
    if let Some(windows) = wanted.filter(|_| !state.is_locked()) {
        crate::thumbs::write_all(&mut gpu.renderer, &windows, crate::thumbs::previews_directory());
    }
    // Overview's window cards use their own bounded, one-shot thumbnail set.
    let wanted = state.overview_thumbs_wanted.borrow_mut().take();
    if let Some(windows) = wanted.filter(|_| !state.is_locked()) {
        crate::thumbs::write_all(&mut gpu.renderer, &windows, crate::thumbs::overview_directory());
    }

    // Ask programs for their next frame: once per frame shown, or at screen rate
    // while nothing changes, so a program that redraws nothing cannot spin the loop.
    if queued || screen.callbacks_at.elapsed() >= Duration::from_millis(15) {
        screen.callbacks_at = Instant::now();
        let elapsed = start_time.elapsed();
        if state.is_locked() {
            if let Some(surface) = state.lock_surface_for(output) {
                send_frames_surface_tree(&surface, output, elapsed, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
        } else {
            let layer_map = layer_map_for_output(output);
            for ls in layer_map.layers() {
                ls.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
            if let Some(icon) = &state.drag_icon {
                send_frames_surface_tree(&icon.surface, output, elapsed, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
            for popup in &state.protocols.im_popups {
                send_frames_surface_tree(popup.wl_surface(), output, elapsed, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
            for win in state.space.elements() {
                if state.output_of_window(win).as_ref() == Some(output) {
                    win.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| Some(output.clone()));
                }
            }
        }
    }
}

fn offer_dmabuf(
    display: &EGLDisplay,
    card: &Path,
    renderer: &GlesRenderer,
    state: &mut OdinState,
) -> Result<(), Box<dyn std::error::Error>> {
    let formats = renderer.dmabuf_formats();
    if formats.iter().next().is_none() {
        return Err("the driver cannot share buffers".into());
    }
    // The node programs open to draw with.
    let node = EGLDevice::device_for_display(display)
        .ok()
        .and_then(|device| device.try_get_render_node().ok().flatten());
    let node = match node {
        Some(node) => node,
        None => {
            let card = DrmNode::from_path(card)?;
            card.node_with_type(NodeType::Render).and_then(Result::ok).unwrap_or(card)
        }
    };
    let feedback = DmabufFeedbackBuilder::new(node.dev_id(), formats.iter().copied()).build()?;
    state.protocols.dmabuf.create_global_with_default_feedback::<OdinState>(&state.display_handle, &feedback);
    info!("sharing graphics buffers through {node}");
    // Screen sharing may draw straight into buffers on this node, in formats Odin can draw into.
    state.protocols.capture_dmabuf = crate::imagecopy::DmabufTarget::new(
        node.dev_id(),
        renderer.egl_context().dmabuf_render_formats().iter().copied(),
    );
    match &state.protocols.capture_dmabuf {
        Some(target) => info!("screen sharing may use graphics-card buffers ({} formats)", target.formats.len()),
        None => info!("screen sharing uses memory buffers: no shareable format to draw into"),
    }
    Ok(())
}

pub fn run_udev(
    mut event_loop: EventLoop<'static, OdinState>,
    mut display: Display<OdinState>,
    mut state: OdinState,
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut session, notifier) = LibSeatSession::new()?;
    let seat_name = session.seat();
    info!("LibSeat session initialized on seat: {seat_name}");

    let primary = primary_gpu(&seat_name)?
        .unwrap_or_else(|| Path::new("/dev/dri/card0").to_path_buf());
    info!("Using primary GPU: {}", primary.display());
    if let Some(card) = primary.file_name() {
        let _ = PRIMARY_CARD.set(card.to_string_lossy().into_owned());
    }

    let fd = session.open(
        &primary,
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
    )?;
    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_notifier) = DrmDevice::new(drm_fd.clone(), true)?;
    let gbm = GbmDevice::new(drm_fd)?;

    let egl_display = unsafe { EGLDisplay::new(gbm.clone())? };
    let egl_context = EGLContext::new(&egl_display)?;
    let renderer = unsafe { GlesRenderer::new(egl_context)? };
    let mut gpu = Gpu { drm, gbm, renderer };
    // Lets programs draw on the graphics card and hand the picture over without copying it.
    if let Err(e) = offer_dmabuf(&egl_display, &primary, &gpu.renderer, &mut state) {
        warn!("programs cannot use the graphics card: {e}");
    }

    let mut libinput_ctx = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(
        session.clone().into(),
    );
    libinput_ctx.udev_assign_seat(&seat_name).map_err(|_| "Failed to assign libinput seat")?;
    let libinput_backend = LibinputInputBackend::new(libinput_ctx.clone());

    event_loop.handle().insert_source(libinput_backend, move |mut event, _, state| {
        match &mut event {
            InputEvent::DeviceAdded { device } => {
                state.prefs.apply_to(device);
                state.devices.push(device.clone());
            }
            InputEvent::DeviceRemoved { device } => state.devices.retain(|d| d != device),
            _ => {}
        }
        input::handle_input(state, event);
    })?;

    // Set by the session notifier; handled in the main loop where the DRM objects live.
    let session_change: Rc<RefCell<Option<bool>>> = Rc::new(RefCell::new(None));
    let notify_change = session_change.clone();
    event_loop.handle().insert_source(notifier, move |event, _, _state| {
        info!("Session event: {:?}", event);
        *notify_change.borrow_mut() = Some(matches!(event, SessionEvent::ActivateSession));
    })?;
    let mut session_active = true;

    // Screens that have finished showing a frame.
    let flipped: Rc<RefCell<Vec<(crtc::Handle, Option<DrmEventMetadata>)>>> = Rc::default();
    let flips = flipped.clone();
    event_loop.handle().insert_source(drm_notifier, move |event, metadata, _state| {
        if let DrmEvent::VBlank(crtc) = event {
            flips.borrow_mut().push((crtc, metadata.take()));
        }
    })?;

    // Set when something is plugged in or pulled out.
    let rescan = Rc::new(RefCell::new(false));
    let plugged = rescan.clone();
    let udev_backend = UdevBackend::new(&seat_name)?;
    event_loop.handle().insert_source(udev_backend, move |event, _, _state| match event {
        UdevEvent::Added { device_id, .. } => {
            if let Ok(node) = DrmNode::from_dev_id(device_id) {
                if node.ty() == NodeType::Render {
                    info!("DRM render node added: {node}");
                }
            }
        }
        UdevEvent::Changed { .. } => *plugged.borrow_mut() = true,
        UdevEvent::Removed { .. } => {}
    })?;

    let mut screens: Vec<Screen> = Vec::new();
    scan(&gpu.drm, &mut state, &mut screens)?;
    if screens.is_empty() {
        warn!("No connected DRM display found on {}", primary.display());
    }
    let mut layout = apply(&mut gpu, &mut state, &mut screens).unwrap_or_else(|e| {
        // Saved settings that no longer work: fall back to the defaults.
        error!("{e}");
        state.displays.prefs.screens.clear();
        state.displays.prefs.mirror = false;
        apply(&mut gpu, &mut state, &mut screens).unwrap_or_default()
    });

    let control = crate::ipc::listen();
    crate::spawn_desktop(&state);

    // Wake as soon as a program sends something, not at the next timer tick, so that programs'
    // own animations are not held back.
    let requests = display.backend().poll_fd().try_clone_to_owned()?;
    event_loop.handle().insert_source(
        Generic::new(requests, Interest::READ, calloop::Mode::Level),
        |_, _, _| Ok(PostAction::Continue),
    )?;

    let start_time = Instant::now();
    let mut blanked = false;
    // Whether this stretch of being away has already locked or put the computer to sleep.
    let (mut locked_for_idle, mut slept_for_idle, mut sleep_when_covered) = (false, false, false);
    // The warmth applied to the screens, and when the clock was last looked at.
    let mut warmth: Option<Option<u32>> = None;
    let mut looked_at_clock = Instant::now();
    let mut published = String::new();

    while state.running {
        event_loop.dispatch(Some(Duration::from_millis(16)), &mut state)?;
        for (crtc, metadata) in flipped.borrow_mut().drain(..) {
            if let Some(screen) = screens.iter_mut().find(|s| s.crtc == crtc) {
                if let Some(compositor) = &mut screen.compositor {
                    if let Ok(Some(feedback)) = compositor.frame_submitted() {
                        shown(feedback, &screen.output, metadata);
                    }
                }
                screen.pending = None;
            }
        }
        let _ = display.dispatch_clients(&mut state);
        // Buffers programs have offered: take the ones the graphics card can read.
        for (dmabuf, notifier) in std::mem::take(&mut state.protocols.imports) {
            if gpu.renderer.import_dmabuf(&dmabuf, None).is_ok() {
                let _ = notifier.successful::<OdinState>();
            } else {
                notifier.failed();
            }
        }

        // Ctrl+Alt+F1..F12
        if let Some(vt) = state.pending_vt.take() {
            if let Err(e) = session.change_vt(vt) {
                warn!("could not switch to VT {vt}: {e}");
            }
        }
        if let Some(active) = session_change.borrow_mut().take() {
            session_active = active;
            if active {
                if libinput_ctx.resume().is_err() {
                    error!("could not resume input");
                }
                if let Err(e) = gpu.drm.activate(false) {
                    error!("could not reactivate DRM: {e}");
                }
                for screen in &mut screens {
                    if let Some(compositor) = &mut screen.compositor {
                        if let Err(e) = compositor.reset_state() {
                            error!("could not reset display state: {e}");
                        }
                    }
                    screen.pending = None;
                    screen.first_frame = true;
                    // Whatever used the screen meanwhile may have changed its mode of colour.
                    screen.told = None;
                    if let Err(e) = tell_hdr(&gpu.drm, screen) {
                        error!("{e}");
                    }
                }
                // Something may have been plugged in while we were away.
                *rescan.borrow_mut() = true;
                warmth = None;
                state.last_input = Instant::now();
            } else {
                libinput_ctx.suspend();
                gpu.drm.pause();
                // Key releases are not delivered while we are away.
                state.suppressed_keys.clear();
            }
        }

        // Screens plugged in or out, and changes asked for in Settings.
        state.displays.tick(Instant::now());
        let replug = session_active && std::mem::take(&mut *rescan.borrow_mut());
        if replug {
            if let Err(e) = scan(&gpu.drm, &mut state, &mut screens) {
                error!("could not look for screens: {e}");
            }
        }
        if session_active && (replug || state.displays.changed) {
            state.displays.changed = false;
            match apply(&mut gpu, &mut state, &mut screens) {
                Ok(new) => layout = new,
                Err(e) => {
                    error!("{e}");
                    state.displays.revert();
                }
            }
            warmth = None;
        }

        // Night light follows the clock.
        if warmth.is_none() || looked_at_clock.elapsed() >= Duration::from_secs(1) || state.night_changed {
            looked_at_clock = Instant::now();
            state.night_changed = false;
            let prefs = &state.displays.prefs;
            let wanted = prefs.night_active(display::minutes_now()).then_some(prefs.warmth);
            if session_active && warmth != Some(wanted) {
                for screen in screens.iter_mut().filter(|s| s.compositor.is_some()) {
                    night_light(&gpu.drm, screen, wanted);
                }
                warmth = Some(wanted);
            }
        }

        // Turn the screens off when nobody is there, and on again at the first touch.
        let timeout = u64::from(state.displays.prefs.blank);
        let idle = timeout > 0
            && state.last_input.elapsed() >= Duration::from_secs(timeout)
            && !state.idle_inhibited();
        if session_active && idle != blanked {
            blanked = idle;
            for screen in &mut screens {
                if let Some(compositor) = &mut screen.compositor {
                    let result = if blanked {
                        compositor.clear().map_err(|e| e.to_string())
                    } else {
                        compositor.reset_buffers();
                        compositor.reset_state().map_err(|e| e.to_string())
                    };
                    if let Err(e) = result {
                        warn!("screen power on {}: {e}", screen.name);
                    }
                }
                screen.pending = None;
                screen.first_frame = true;
            }
            warmth = None;
        }

        if !state.is_locked() {
            screens.iter_mut().for_each(|s| s.lock_drawn = false);
        }
        // Covered: the locked frame has reached every screen, or there is no screen to show.
        let covered = !session_active
            || blanked
            || screens.iter().filter(|s| s.compositor.is_some()).all(|s| {
                s.lock_drawn && !s.pending.is_some_and(|t| t.elapsed() < Duration::from_millis(100))
            });
        state.update_lock(covered);

        // Lock, or sleep, after nobody has touched anything for a while.
        let away = if state.idle_inhibited() { 0 } else { state.last_input.elapsed().as_secs() };
        let due = |after: u32| session_active && after > 0 && away >= u64::from(after);
        if !due(state.prefs.lock_after) {
            locked_for_idle = false;
        } else if !std::mem::replace(&mut locked_for_idle, true) && !state.is_locked() {
            state.start_locker();
        }
        if !due(state.prefs.suspend_after) {
            slept_for_idle = false;
            sleep_when_covered = false;
        } else if !std::mem::replace(&mut slept_for_idle, true) {
            if state.prefs.lock_before_suspend && !state.is_locked() {
                state.start_locker();
            }
            sleep_when_covered = true;
        }
        // Not before the lock screen is up, or the desktop would show on waking.
        if sleep_when_covered && (!state.prefs.lock_before_suspend || (state.is_locked() && covered)) {
            sleep_when_covered = false;
            crate::spawn("systemctl", &["suspend"]);
        }

        // Nobody can be given a picture of a screen that is not being drawn.
        let mut copies = std::mem::take(&mut state.protocols.copies);
        copies.retain(|c| c.wanted());
        let (showing, gone): (Vec<_>, Vec<_>) = copies.into_iter().partition(|c| {
            session_active && !blanked && screens.iter().any(|s| s.compositor.is_some() && s.output == c.shot.output)
        });
        gone.into_iter().for_each(screencopy::Copy::fail);
        let mut copies = showing;
        let mut captures = std::mem::take(&mut state.protocols.captures);
        if session_active && !blanked {
            for screen in &mut screens {
                screen.animator.set_enabled(state.prefs.animations);
                draw(&mut gpu, &state, screen, layout.mirrored, start_time, &mut copies, &mut captures);
            }
        }
        state.protocols.copies = copies;
        state.protocols.captures = captures;
        // Window sharing, and the window list it names windows from.
        if session_active && !blanked {
            crate::imagecopy::upkeep(&mut state, &mut gpu.renderer);
        }
        crate::imagecopy::sync_toplevels(&mut state);

        let description = describe(&state, &screens, &layout, warmth.flatten().is_some());
        if description != published {
            publish(&description);
            published = description;
        }

        state.space.refresh();
        state.popups.cleanup();
        state.refresh_pointer();
        if let Some(control) = &control {
            crate::ipc::handle_commands(&mut state, control);
        }
        crate::ipc::publish(&mut state);
        crate::ipc::publish_workspaces(&mut state);
        display.flush_clients()?;
    }

    // Leave the colours as they were for whatever comes next.
    for screen in &mut screens {
        if screen.compositor.is_some() {
            night_light(&gpu.drm, screen, None);
        }
        screen.hdr = None;
        let _ = tell_hdr(&gpu.drm, screen);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_on_the_other_card_are_found() {
        let entries = vec![
            ("card0-eDP-1".to_string(), "connected\n".to_string()),
            ("card1-HDMI-A-1".to_string(), "connected\n".to_string()),
            ("card1-DP-2".to_string(), "disconnected\n".to_string()),
            ("card10-DP-1".to_string(), "connected\n".to_string()),
            ("renderD128".to_string(), "connected\n".to_string()),
        ];
        assert_eq!(unused_outputs("card0", &entries), vec!["DP-1", "HDMI-A-1"]);
        assert_eq!(unused_outputs("card1", &entries), vec!["DP-1", "eDP-1"]);
    }
}
