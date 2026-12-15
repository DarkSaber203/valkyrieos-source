//! Animations.
//!
//! Odin compares what is about to be drawn with the frame before and eases the differences.
//! Anything that appears moves into place. Anything that vanishes is drawn from its last picture
//! while it leaves, so a window can animate away even after its program has exited. No
//! application has to do anything for this.
//!
//! While the screen is locked only the lock surface is ever drawn: nothing kept here from the
//! desktop is shown until it is unlocked.
//!
//! `ODIN_ANIMATION_SLOWDOWN` stretches every duration (useful to look closely); 0 turns
//! animations off.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        element::{
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement, WaylandSurfaceTexture},
            texture::TextureRenderElement,
            utils::{Relocate, RelocateRenderElement, RescaleRenderElement},
            Element, Id, Kind,
        },
        gles::{GlesRenderer, GlesTexture},
        utils::with_renderer_surface_state,
        Renderer,
    },
    reexports::wayland_server::{backend::ObjectId, protocol::wl_surface::WlSurface, Resource},
    utils::{Buffer, Logical, Physical, Point, Rectangle, Size, Transform},
};

use crate::cursor::CursorElement;

smithay::backend::renderer::element::render_elements! {
    pub OdinElement<=GlesRenderer>;
    Cursor=CursorElement,
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Moving=RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>>,
    Ghost=RelocateRenderElement<RescaleRenderElement<TextureRenderElement<GlesTexture>>>,
    Veil=SolidColorRenderElement,
}

/// How long a maximized window waits for its program to redraw before moving anyway.
const REDRAW_PATIENCE: Duration = Duration::from_millis(300);

/// Where something is drawn, and how solid it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    alpha: f64,
}

impl Pose {
    fn at(rect: Rectangle<i32, Physical>) -> Pose {
        Pose {
            x: rect.loc.x.into(),
            y: rect.loc.y.into(),
            w: rect.size.w.into(),
            h: rect.size.h.into(),
            alpha: 1.0,
        }
    }

    /// Grown or shrunk about its middle.
    fn scaled(self, by: f64) -> Pose {
        let (w, h) = (self.w * by, self.h * by);
        Pose { x: self.x + (self.w - w) / 2.0, y: self.y + (self.h - h) / 2.0, w, h, ..self }
    }

    fn moved(self, dx: f64, dy: f64) -> Pose {
        Pose { x: self.x + dx, y: self.y + dy, ..self }
    }

    fn faded(self) -> Pose {
        Pose { alpha: 0.0, ..self }
    }

    /// A small copy sitting on `point`, where minimized windows go.
    fn tucked_into(self, point: (f64, f64)) -> Pose {
        let w = 96.0_f64.min(self.w);
        let h = self.h * w / self.w.max(1.0);
        Pose { x: point.0 - w / 2.0, y: point.1 - h / 2.0, w, h, alpha: 0.0 }
    }

    fn mix(self, to: Pose, t: f64) -> Pose {
        let blend = |a: f64, b: f64| a + (b - a) * t;
        Pose {
            x: blend(self.x, to.x),
            y: blend(self.y, to.y),
            w: blend(self.w, to.w),
            h: blend(self.h, to.h),
            alpha: blend(self.alpha, to.alpha).clamp(0.0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Ease {
    /// Quick to start, gentle to stop.
    Out,
    InOut,
    /// Goes a little past the end and settles back.
    Spring,
}

impl Ease {
    fn apply(self, t: f64) -> f64 {
        match self {
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut if t < 0.5 => 4.0 * t * t * t,
            Ease::InOut => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
            Ease::Spring => {
                let overshoot = 1.3;
                1.0 + (overshoot + 1.0) * (t - 1.0).powi(3) + overshoot * (t - 1.0).powi(2)
            }
        }
    }
}

/// What a thing on screen is, which decides how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Window,
    /// Menus and tooltips.
    Popup,
    Dock,
    /// Panels opened from the taskbar (apps, power, Quick Settings, notifications). They grow
    /// out of their button and go back into it themselves, so Odin leaves them be.
    Launcher,
    Hud,
    Osd,
    Notification,
    Desktop,
    Wallpaper,
    Panel,
}

impl Role {
    pub fn of_layer(namespace: &str) -> Role {
        match namespace {
            "valkyrie-dock" => Role::Dock,
            "valkyrie-launcher" | "valkyrie-quick-settings" | "valkyrie-notification-centre" => Role::Launcher,
            "valkyrie-hud" => Role::Hud,
            "valkyrie-osd" => Role::Osd,
            "notifications" | "valkyrie-notify" => Role::Notification,
            "valkyrie-desktop" => Role::Desktop,
            "wallpaper" => Role::Wallpaper,
            _ => Role::Panel,
        }
    }
}

/// Front to back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Band {
    Panels,
    Windows,
    Desktop,
    Wallpaper,
}

/// One thing to draw this frame.
pub struct Part {
    pub surface: WlSurface,
    pub role: Role,
    pub band: Band,
    /// Where the surface itself is placed.
    pub origin: Point<i32, Physical>,
    /// The area it visibly covers (programs may draw shadows outside it).
    pub rect: Rectangle<i32, Physical>,
    pub maximized: bool,
}

/// Where an arriving thing starts from, and how it gets to its place.
fn entrance(role: Role, rest: Pose, restored_from: Option<(f64, f64)>) -> (Pose, u64, Ease) {
    if let Some(dock) = restored_from {
        return (rest.tucked_into(dock), 340, Ease::InOut);
    }
    match role {
        Role::Window => (rest.scaled(0.9).moved(0.0, 18.0).faded(), 260, Ease::Out),
        Role::Popup => (rest.scaled(0.94).moved(0.0, 4.0).faded(), 140, Ease::Out),
        Role::Dock => (rest.moved(0.0, rest.h + 24.0).faded(), 520, Ease::Spring),
        Role::Launcher => (rest, 0, Ease::Out),
        Role::Hud => (rest.moved(90.0, 0.0).faded(), 340, Ease::Spring),
        Role::Notification => (rest.moved(70.0, 0.0).faded(), 320, Ease::Spring),
        Role::Osd => (rest.scaled(0.9).moved(0.0, 28.0).faded(), 260, Ease::Spring),
        Role::Desktop => (rest.moved(0.0, 12.0).faded(), 500, Ease::Out),
        Role::Wallpaper => (rest.faded(), 600, Ease::InOut),
        Role::Panel => (rest.faded(), 200, Ease::Out),
    }
}

/// Where a leaving thing goes: the end pose, how long it waits first, and how long it takes.
fn departure(role: Role, from: Pose, minimized_to: Option<(f64, f64)>) -> (Pose, u64, u64, Ease) {
    if let Some(dock) = minimized_to {
        return (from.tucked_into(dock), 0, 340, Ease::InOut);
    }
    match role {
        Role::Window => (from.scaled(0.92).moved(0.0, 14.0).faded(), 0, 200, Ease::Out),
        Role::Popup => (from.scaled(0.97).faded(), 0, 110, Ease::Out),
        Role::Dock => (from.moved(0.0, from.h + 24.0).faded(), 0, 280, Ease::InOut),
        Role::Launcher => (from, 0, 0, Ease::Out),
        Role::Hud | Role::Notification => (from.moved(70.0, 0.0).faded(), 0, 220, Ease::InOut),
        Role::Osd => (from.moved(0.0, 18.0).faded(), 0, 240, Ease::InOut),
        // The old picture stays put underneath until its replacement has faded in.
        Role::Wallpaper => (from.faded(), 900, 300, Ease::InOut),
        Role::Desktop | Role::Panel => (from.faded(), 0, 200, Ease::Out),
    }
}

/// A timed change, from 0 to 1.
#[derive(Clone, Copy)]
struct Timer {
    start: Instant,
    length: Duration,
}

impl Timer {
    fn progress(self, now: Instant) -> f64 {
        if self.length.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.start).as_secs_f64() / self.length.as_secs_f64()).min(1.0)
    }
}

struct Entrance {
    /// Relative to the resting place, so it follows a window that moves while arriving.
    from: Pose,
    rest: Pose,
    timer: Timer,
    ease: Ease,
}

impl Entrance {
    fn pose(&self, rest: Pose, now: Instant) -> Pose {
        let from = Pose {
            x: rest.x + (self.from.x - self.rest.x),
            y: rest.y + (self.from.y - self.rest.y),
            w: rest.w * self.from.w / self.rest.w.max(1.0),
            h: rest.h * self.from.h / self.rest.h.max(1.0),
            alpha: self.from.alpha,
        };
        from.mix(rest, self.ease.apply(self.timer.progress(now)))
    }
}

/// A window changing size because it was maximized or restored.
struct Morph {
    from: Pose,
    old_size: Size<i32, Physical>,
    asked: Instant,
    timer: Option<Timer>,
}

/// One texture of a surface tree, kept in case the surface vanishes.
#[derive(Clone)]
struct Piece {
    texture: GlesTexture,
    /// Relative to the part's rectangle.
    at: Rectangle<i32, Physical>,
    src: Rectangle<f64, Buffer>,
    transform: Transform,
}

struct Track {
    role: Role,
    band: Band,
    rect: Rectangle<i32, Physical>,
    pose: Pose,
    maximized: bool,
    entrance: Option<Entrance>,
    morph: Option<Morph>,
    pieces: Vec<Piece>,
    /// What was directly behind it, so a leaving picture keeps its place in the stack.
    below: Option<ObjectId>,
}

struct Ghost {
    band: Band,
    below: Option<ObjectId>,
    pieces: Vec<(Id, Piece)>,
    rect: Rectangle<i32, Physical>,
    from: Pose,
    to: Pose,
    timer: Timer,
    ease: Ease,
}

pub struct Animator {
    tracks: HashMap<ObjectId, Track>,
    ghosts: Vec<Ghost>,
    minimized: HashSet<ObjectId>,
    slowdown: f64,
    /// What `slowdown` is while animations are switched on.
    chosen_slowdown: f64,
    /// Set while locked, so unlocking does not replay everything that is already there.
    was_locked: bool,
    lock: Option<(ObjectId, Timer)>,
    veil: Option<Timer>,
    veil_buffer: SolidColorBuffer,
}

pub fn has_picture(surface: &WlSurface) -> bool {
    surface.is_alive() && with_renderer_surface_state(surface, |s| s.buffer().is_some()).unwrap_or(false)
}

/// Draw one element at `pose` instead of where it was laid out (`rect`).
fn place<E: Element>(
    element: E,
    rect: Rectangle<i32, Physical>,
    pose: Pose,
) -> RelocateRenderElement<RescaleRenderElement<E>> {
    let scale = (pose.w / f64::from(rect.size.w.max(1)), pose.h / f64::from(rect.size.h.max(1)));
    let offset: Point<i32, Physical> = (
        (pose.x - f64::from(rect.loc.x)).round() as i32,
        (pose.y - f64::from(rect.loc.y)).round() as i32,
    )
        .into();
    let scaled = RescaleRenderElement::from_element(element, rect.loc, scale);
    RelocateRenderElement::from_element(scaled, offset, Relocate::Relative)
}

fn is_at_rest(rect: Rectangle<i32, Physical>, pose: Pose) -> bool {
    let rest = Pose::at(rect);
    [(pose.x, rest.x), (pose.y, rest.y), (pose.w, rest.w), (pose.h, rest.h)]
        .iter()
        .all(|(a, b)| (a - b).abs() < 0.5)
}

impl Animator {
    pub fn new() -> Self {
        let slowdown = std::env::var("ODIN_ANIMATION_SLOWDOWN")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .map_or(1.0, |v| v.clamp(0.0, 100.0));
        Animator {
            tracks: HashMap::new(),
            ghosts: Vec::new(),
            minimized: HashSet::new(),
            slowdown,
            chosen_slowdown: slowdown,
            was_locked: false,
            lock: None,
            veil: None,
            veil_buffer: SolidColorBuffer::default(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.slowdown = if enabled { self.chosen_slowdown } else { 0.0 };
    }

    fn timer(&self, now: Instant, wait_ms: u64, length_ms: u64) -> Timer {
        let stretch = |ms: u64| Duration::from_millis(ms).mul_f64(self.slowdown);
        Timer { start: now + stretch(wait_ms), length: stretch(length_ms) }
    }

    /// The desktop, front to back. `minimized` holds the surfaces of minimized windows.
    pub fn desktop(
        &mut self,
        renderer: &mut GlesRenderer,
        parts: &[Part],
        minimized: HashSet<ObjectId>,
        screen: Size<i32, Physical>,
        scale: f64,
        now: Instant,
    ) -> Vec<OdinElement> {
        let quiet = std::mem::take(&mut self.was_locked);
        if quiet {
            self.lock = None;
            self.veil = Some(self.timer(now, 0, 420));
        }
        // Minimized windows fly to and from the dock, or the bottom edge without one.
        let dock = parts
            .iter()
            .find(|p| p.role == Role::Dock)
            .map(|p| {
                let r = p.rect;
                (f64::from(r.loc.x + r.size.w / 2), f64::from(r.loc.y + r.size.h / 2))
            })
            .unwrap_or((f64::from(screen.w / 2), f64::from(screen.h)));

        let present: Vec<(ObjectId, &Part)> = parts
            .iter()
            .filter(|p| has_picture(&p.surface))
            .map(|p| (p.surface.id(), p))
            .collect();

        // Whatever was there and is not now leaves as a picture.
        let gone: Vec<ObjectId> = self
            .tracks
            .keys()
            .filter(|key| !present.iter().any(|(k, _)| k == *key))
            .cloned()
            .collect();
        for key in gone {
            let Some(track) = self.tracks.remove(&key) else { continue };
            if quiet || self.slowdown == 0.0 || track.pieces.is_empty() {
                continue;
            }
            let to_dock = minimized.contains(&key).then_some(dock);
            let (to, wait, length, ease) = departure(track.role, track.pose, to_dock);
            self.ghosts.push(Ghost {
                band: track.band,
                below: if to_dock.is_some() { None } else { track.below },
                pieces: track.pieces.into_iter().map(|p| (Id::new(), p)).collect(),
                rect: track.rect,
                from: track.pose,
                to,
                timer: self.timer(now, wait, length),
                ease,
            });
        }
        self.ghosts.retain(|g| g.timer.progress(now) < 1.0);

        // Arrivals and changes.
        let mut live: Vec<(ObjectId, Band, Vec<OdinElement>)> = Vec::with_capacity(present.len());
        for (index, (key, part)) in present.iter().enumerate() {
            let rest = Pose::at(part.rect);
            let below = present.get(index + 1).filter(|(_, p)| p.band == part.band).map(|(k, _)| k.clone());

            if !self.tracks.contains_key(key) {
                let restored = self.minimized.contains(key).then_some(dock);
                let arriving = (!quiet && self.slowdown != 0.0).then(|| {
                    let (from, length, ease) = entrance(part.role, rest, restored);
                    Entrance { from, rest, timer: self.timer(now, 0, length), ease }
                });
                self.tracks.insert(
                    key.clone(),
                    Track {
                        role: part.role,
                        band: part.band,
                        rect: part.rect,
                        pose: rest,
                        maximized: part.maximized,
                        entrance: arriving,
                        morph: None,
                        pieces: Vec::new(),
                        below: None,
                    },
                );
            }
            let (patience, morph_timer) = (REDRAW_PATIENCE.mul_f64(self.slowdown), self.timer(now, 0, 280));
            let Some(track) = self.tracks.get_mut(key) else { continue };

            if track.maximized != part.maximized {
                track.maximized = part.maximized;
                if !quiet && self.slowdown != 0.0 {
                    track.entrance = None;
                    track.morph =
                        Some(Morph { from: track.pose, old_size: track.rect.size, asked: now, timer: None });
                }
            }

            let mut pose = rest;
            if let Some(morph) = &mut track.morph {
                // Hold the old place until the program has drawn at its new size.
                if morph.timer.is_none()
                    && (part.rect.size != morph.old_size || now.duration_since(morph.asked) >= patience)
                {
                    morph.timer = Some(morph_timer);
                }
                match morph.timer {
                    None => pose = morph.from,
                    Some(timer) if timer.progress(now) < 1.0 => {
                        pose = morph.from.mix(rest, Ease::InOut.apply(timer.progress(now)));
                    }
                    Some(_) => track.morph = None,
                }
            } else if let Some(arriving) = &track.entrance {
                if arriving.timer.progress(now) < 1.0 {
                    pose = arriving.pose(rest, now);
                } else {
                    track.entrance = None;
                }
            }

            let surfaces: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = render_elements_from_surface_tree(
                renderer,
                &part.surface,
                part.origin,
                scale,
                pose.alpha as f32,
                Kind::Unspecified,
            );
            track.role = part.role;
            track.band = part.band;
            track.rect = part.rect;
            track.pose = pose;
            track.below = below;
            track.pieces = surfaces
                .iter()
                .filter_map(|element| {
                    let WaylandSurfaceTexture::Texture(texture) = element.texture() else { return None };
                    let mut at = element.geometry(scale.into());
                    at.loc -= part.rect.loc;
                    Some(Piece { texture: texture.clone(), at, src: element.src(), transform: element.transform() })
                })
                .collect();

            let moving = !is_at_rest(part.rect, pose);
            let elements = surfaces
                .into_iter()
                .map(|element| {
                    if moving {
                        OdinElement::Moving(place(element, part.rect, pose))
                    } else {
                        OdinElement::Surface(element)
                    }
                })
                .collect();
            live.push((key.clone(), part.band, elements));
        }
        self.minimized = minimized;

        // Stack live things and leaving pictures together.
        let renderer_id = renderer.id();
        let mut frame = Vec::new();
        for band in [Band::Panels, Band::Windows, Band::Desktop, Band::Wallpaper] {
            let keys: Vec<ObjectId> = live.iter().filter(|(_, b, _)| *b == band).map(|(k, _, _)| k.clone()).collect();
            // Pictures whose neighbour has also gone are drawn in front.
            for ghost in self.ghosts.iter().rev().filter(|g| g.band == band) {
                if ghost.below.as_ref().is_some_and(|below| !keys.contains(below)) {
                    draw_ghost(&mut frame, ghost, renderer_id, now);
                }
            }
            for (key, _, elements) in live.iter_mut().filter(|(_, b, _)| *b == band) {
                for ghost in self.ghosts.iter().rev().filter(|g| g.band == band) {
                    if ghost.below.as_ref() == Some(key) {
                        draw_ghost(&mut frame, ghost, renderer_id, now);
                    }
                }
                frame.append(elements);
            }
            for ghost in self.ghosts.iter().rev().filter(|g| g.band == band && g.below.is_none()) {
                draw_ghost(&mut frame, ghost, renderer_id, now);
            }
        }
        frame
    }

    /// The lock screen, easing in over the plain background. Nothing else is drawn with it.
    pub fn locked(
        &mut self,
        renderer: &mut GlesRenderer,
        surface: Option<&WlSurface>,
        screen: Size<i32, Physical>,
        scale: f64,
        now: Instant,
    ) -> Vec<OdinElement> {
        if !self.was_locked {
            self.was_locked = true;
            self.ghosts.clear();
            self.veil = None;
            self.lock = None;
        }
        let Some(surface) = surface.filter(|s| has_picture(s)) else { return Vec::new() };
        let key = surface.id();
        if self.lock.as_ref().map_or(true, |(known, _)| *known != key) {
            self.lock = Some((key, self.timer(now, 0, 380)));
        }
        let t = self.lock.as_ref().map_or(1.0, |(_, timer)| Ease::Out.apply(timer.progress(now)));
        let rect = Rectangle::new((0, 0).into(), screen);
        let rest = Pose::at(rect);
        let pose = rest.scaled(1.04).faded().mix(rest, t);
        let surfaces: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            render_elements_from_surface_tree(renderer, surface, (0, 0), scale, pose.alpha as f32, Kind::Unspecified);
        surfaces
            .into_iter()
            .map(|element| {
                if is_at_rest(rect, pose) {
                    OdinElement::Surface(element)
                } else {
                    OdinElement::Moving(place(element, rect, pose))
                }
            })
            .collect()
    }

    /// Just after unlocking, a sheet of the background colour that fades off the desktop.
    pub fn veil(&mut self, screen: Size<i32, Physical>, colour: [f32; 4], now: Instant) -> Option<OdinElement> {
        let progress = self.veil?.progress(now);
        if progress >= 1.0 {
            self.veil = None;
            return None;
        }
        let size: Size<i32, Logical> = (screen.w, screen.h).into();
        self.veil_buffer.update(size, colour);
        let alpha = 1.0 - Ease::InOut.apply(progress) as f32;
        let element = SolidColorRenderElement::from_buffer(
            &self.veil_buffer,
            (0, 0),
            1.0,
            alpha,
            Kind::Unspecified,
        );
        Some(OdinElement::Veil(element))
    }
}

fn draw_ghost(frame: &mut Vec<OdinElement>, ghost: &Ghost, renderer_id: usize, now: Instant) {
    let pose = ghost.from.mix(ghost.to, ghost.ease.apply(ghost.timer.progress(now)));
    for (id, piece) in &ghost.pieces {
        let at = ghost.rect.loc + piece.at.loc;
        let src: Rectangle<f64, Logical> =
            Rectangle::new((piece.src.loc.x, piece.src.loc.y).into(), (piece.src.size.w, piece.src.size.h).into());
        let element = TextureRenderElement::from_static_texture(
            id.clone(),
            renderer_id,
            at.to_f64(),
            piece.texture.clone(),
            1,
            piece.transform,
            Some(pose.alpha as f32),
            Some(src),
            Some((piece.at.size.w, piece.at.size.h).into()),
            None,
            Kind::Unspecified,
        );
        frame.push(OdinElement::Ghost(place(element, ghost.rect, pose)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rectangle<i32, Physical> {
        Rectangle::new((100, 200).into(), (400, 300).into())
    }

    #[test]
    fn easing_starts_and_ends_exactly() {
        for ease in [Ease::Out, Ease::InOut, Ease::Spring] {
            assert!(ease.apply(0.0).abs() < 1e-9, "{ease:?}");
            assert!((ease.apply(1.0) - 1.0).abs() < 1e-9, "{ease:?}");
        }
        assert!(Ease::Spring.apply(0.7) > 1.0, "the spring overshoots");
    }

    #[test]
    fn arrivals_end_where_they_belong() {
        let rest = Pose::at(rect());
        for role in [Role::Window, Role::Dock, Role::Hud, Role::Launcher, Role::Wallpaper] {
            let (from, length, ease) = entrance(role, rest, None);
            let timer = Timer { start: Instant::now(), length: Duration::from_millis(length) };
            let arriving = Entrance { from, rest, timer, ease };
            let start = arriving.pose(rest, timer.start);
            assert!((start.y - from.y).abs() < 1e-6 && (start.alpha - from.alpha).abs() < 1e-6, "{role:?}");
            let end = arriving.pose(rest, timer.start + timer.length);
            assert!(is_at_rest(rect(), end) && (end.alpha - 1.0).abs() < 1e-9, "{role:?}");
        }
    }

    #[test]
    fn minimizing_goes_to_the_dock_and_vanishes() {
        let (to, ..) = departure(Role::Window, Pose::at(rect()), Some((640.0, 760.0)));
        assert_eq!(to.x + to.w / 2.0, 640.0);
        assert_eq!(to.y + to.h / 2.0, 760.0);
        assert_eq!(to.alpha, 0.0);
        assert!((to.w / to.h - 400.0 / 300.0).abs() < 1e-9, "keeps its shape");
    }

    #[test]
    fn timers_finish_even_when_switched_off() {
        let now = Instant::now();
        assert_eq!(Timer { start: now, length: Duration::ZERO }.progress(now), 1.0);
        // Not started yet: still at the beginning.
        let later = Timer { start: now + Duration::from_secs(1), length: Duration::from_secs(1) };
        assert_eq!(later.progress(now), 0.0);
    }
}
