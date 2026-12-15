//! Interactive window move and resize.

use smithay::{
    desktop::Window,
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent, GrabStartData, MotionEvent, PointerGrab, PointerInnerHandle,
        RelativeMotionEvent,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
    utils::{Logical, Point, Size},
};

use crate::state::OdinState;

#[derive(Clone, Copy)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

pub enum GrabKind {
    Move { window_start: Point<i32, Logical> },
    Resize { size_start: Size<i32, Logical>, edges: Edges },
}

pub struct WindowGrab {
    pub start_data: GrabStartData<OdinState>,
    pub window: Window,
    pub kind: GrabKind,
    /// Last requested size, saved on release rather than waiting for the client commit.
    pub resized_to: Option<Size<i32, Logical>>,
}

impl PointerGrab<OdinState> for WindowGrab {
    fn motion(
        &mut self,
        data: &mut OdinState,
        handle: &mut PointerInnerHandle<'_, OdinState>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // No application gets pointer focus while a window is being dragged.
        handle.motion(data, None, event);
        let delta = event.location - self.start_data.location;

        match self.kind {
            GrabKind::Move { mut window_start } => {
                // Pulling a snapped window away gives it back its size, under the pointer.
                let maximized = data.maximized.iter().any(|(w, _)| w == &self.window);
                if (data.is_tiled(&self.window) || maximized) && !data.is_fullscreen(&self.window) {
                    let here = data.space.element_location(&self.window).unwrap_or_default();
                    let snapped = self.window.geometry().size;
                    let previous = if maximized { data.unmaximize_for_drag(&self.window) } else { data.untile(&self.window) };
                    if let Some(previous) = previous {
                        let across = ((event.location.x - f64::from(here.x)) / f64::from(snapped.w.max(1))).clamp(0.0, 1.0);
                        let down = (event.location.y - f64::from(here.y)).clamp(0.0, 40.0);
                        let origin = Point::<f64, Logical>::from((
                            event.location.x - across * f64::from(previous.size.w),
                            event.location.y - down,
                        ));
                        window_start = (origin - delta).to_i32_round();
                        self.kind = GrabKind::Move { window_start };
                    }
                }
                let location = (window_start.to_f64() + delta).to_i32_round();
                data.space.map_element(self.window.clone(), location, true);
                // Near an edge of the screen, show where the window would land.
                data.snap_preview = data.output_at(event.location).and_then(|output| {
                    let screen = data.space.output_geometry(&output)?;
                    crate::workspaces::snap_at(screen, event.location, 8).map(|snap| (snap, output))
                });
            }
            GrabKind::Resize { size_start, edges } => {
                data.tiled.retain(|(w, _)| w != &self.window);
                let mut width = size_start.w;
                let mut height = size_start.h;
                if edges.right {
                    width = width.saturating_add(delta.x.round() as i32);
                } else if edges.left {
                    width = width.saturating_sub(delta.x.round() as i32);
                }
                if edges.bottom {
                    height = height.saturating_add(delta.y.round() as i32);
                } else if edges.top {
                    height = height.saturating_sub(delta.y.round() as i32);
                }
                if let Some(toplevel) = self.window.toplevel() {
                    // Honor the client's xdg-toplevel min/max hints. Without this, clients that
                    // set a minimum (or maximum) size can refuse our configure while the pointer
                    // keeps moving, which feels like the window is stuck and then jumps.
                    let constraints = with_states(toplevel.wl_surface(), |states| {
                        let mut cached = states.cached_state.get::<SurfaceCachedState>();
                        let current = cached.current();
                        (current.min_size, current.max_size)
                    });
                    let wanted = constrained_size(width, height, constraints.0, constraints.1);
                    self.resized_to = Some(wanted);
                    toplevel.with_pending_state(|state| {
                        state.states.set(xdg_toplevel::State::Resizing);
                        state.size = Some(wanted);
                    });
                    toplevel.send_pending_configure();
                }
            }
        }
    }

    fn button(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &ButtonEvent) {
        handle.button(data, event);
        if handle.current_pressed().is_empty() {
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn unset(&mut self, data: &mut OdinState) {
        if let Some((snap, output)) = data.snap_preview.take() {
            data.snap_window(&self.window, snap, Some(output));
        }
        if let (GrabKind::Resize { .. }, Some(toplevel)) = (&self.kind, self.window.toplevel()) {
            toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Resizing);
            });
            toplevel.send_pending_configure();
        }
        if let Some(size) = self.resized_to.take() {
            data.remember_window_size(&self.window, size);
        }
    }

    fn start_data(&self) -> &GrabStartData<OdinState> {
        &self.start_data
    }

    fn relative_motion(
        &mut self,
        data: &mut OdinState,
        handle: &mut PointerInnerHandle<'_, OdinState>,
        focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }
    fn axis(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, details: AxisFrame) {
        handle.axis(data, details);
    }
    fn frame(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>) {
        handle.frame(data);
    }
    fn gesture_swipe_begin(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GestureSwipeBeginEvent) {
        handle.gesture_swipe_begin(data, event);
    }
    fn gesture_swipe_update(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GestureSwipeUpdateEvent) {
        handle.gesture_swipe_update(data, event);
    }
    fn gesture_swipe_end(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GestureSwipeEndEvent) {
        handle.gesture_swipe_end(data, event);
    }
    fn gesture_pinch_begin(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GesturePinchBeginEvent) {
        handle.gesture_pinch_begin(data, event);
    }
    fn gesture_pinch_update(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GesturePinchUpdateEvent) {
        handle.gesture_pinch_update(data, event);
    }
    fn gesture_pinch_end(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GesturePinchEndEvent) {
        handle.gesture_pinch_end(data, event);
    }
    fn gesture_hold_begin(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GestureHoldBeginEvent) {
        handle.gesture_hold_begin(data, event);
    }
    fn gesture_hold_end(&mut self, data: &mut OdinState, handle: &mut PointerInnerHandle<'_, OdinState>, event: &GestureHoldEndEvent) {
        handle.gesture_hold_end(data, event);
    }
}

fn constrained_size(
    width: i32,
    height: i32,
    min: Size<i32, Logical>,
    max: Size<i32, Logical>,
) -> Size<i32, Logical> {
    fn axis(value: i32, requested_min: i32, requested_max: i32, fallback_min: i32) -> i32 {
        let maximum = if requested_max > 0 {
            requested_max
        } else {
            i32::MAX
        };
        let minimum = if requested_min > 0 {
            requested_min
        } else {
            fallback_min
        }
        .min(maximum);
        value.clamp(minimum, maximum)
    }

    Size::from((
        axis(width, min.w, max.w, 160),
        axis(height, min.h, max.h, 100),
    ))
}
