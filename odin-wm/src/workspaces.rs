//! Workspaces and window snapping.
//!
//! A workspace is a set of windows that are on screen together. Windows of the other
//! workspaces are taken out of the space and kept in `stash`, the way minimized ones are, so
//! everything that draws or focuses windows only ever sees the current workspace.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Logical, Point, Rectangle},
};

use crate::state::OdinState;

/// How many workspaces there are.
pub const COUNT: usize = 4;

/// A part of the screen a window can be snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// The whole usable area, which is what maximizing is.
    Whole,
    /// Three columns side by side, and two of them together.
    ThirdLeft,
    ThirdMiddle,
    ThirdRight,
    TwoThirdsLeft,
    TwoThirdsRight,
}

/// The part of `area` a snap covers.
pub fn snap_rect(area: Rectangle<i32, Logical>, snap: Snap) -> Rectangle<i32, Logical> {
    let (w, h) = (area.size.w / 2, area.size.h / 2);
    // The right and bottom halves take what the halves of an odd size leave over.
    let (rw, rh) = (area.size.w - w, area.size.h - h);
    let (x, y) = (area.loc.x, area.loc.y);
    // The last column takes what a width that is not divisible by three leaves over.
    let third = area.size.w / 3;
    match snap {
        Snap::ThirdLeft => Rectangle::new((x, y).into(), (third, area.size.h).into()),
        Snap::ThirdMiddle => Rectangle::new((x + third, y).into(), (third, area.size.h).into()),
        Snap::ThirdRight => Rectangle::new((x + 2 * third, y).into(), (area.size.w - 2 * third, area.size.h).into()),
        Snap::TwoThirdsLeft => Rectangle::new((x, y).into(), (2 * third, area.size.h).into()),
        Snap::TwoThirdsRight => Rectangle::new((x + third, y).into(), (area.size.w - third, area.size.h).into()),
        Snap::Left => Rectangle::new((x, y).into(), (w, area.size.h).into()),
        Snap::Right => Rectangle::new((x + w, y).into(), (rw, area.size.h).into()),
        Snap::TopLeft => Rectangle::new((x, y).into(), (w, h).into()),
        Snap::TopRight => Rectangle::new((x + w, y).into(), (rw, h).into()),
        Snap::BottomLeft => Rectangle::new((x, y + h).into(), (w, rh).into()),
        Snap::BottomRight => Rectangle::new((x + w, y + h).into(), (rw, rh).into()),
        Snap::Whole => area,
    }
}

/// What dragging a window to `point` would snap it to: the edges of the screen, within
/// `margin`, and the corners within twice that.
pub fn snap_at(screen: Rectangle<i32, Logical>, point: Point<f64, Logical>, margin: i32) -> Option<Snap> {
    let (x, y) = (point.x - f64::from(screen.loc.x), point.y - f64::from(screen.loc.y));
    let (w, h) = (f64::from(screen.size.w), f64::from(screen.size.h));
    if x < 0.0 || y < 0.0 || x >= w || y >= h {
        return None;
    }
    let m = f64::from(margin);
    let corner = m * 4.0;
    let (left, right, top, bottom) = (x < m, x >= w - m, y < m, y >= h - m);
    let (near_left, near_right) = (x < corner, x >= w - corner);
    let (near_top, near_bottom) = (y < corner, y >= h - corner);
    match (left || right || top || bottom, near_left, near_right, near_top, near_bottom) {
        (false, ..) => None,
        (_, true, _, true, _) => Some(Snap::TopLeft),
        (_, _, true, true, _) => Some(Snap::TopRight),
        (_, true, _, _, true) => Some(Snap::BottomLeft),
        (_, _, true, _, true) => Some(Snap::BottomRight),
        _ if left => Some(Snap::Left),
        _ if right => Some(Snap::Right),
        _ => Some(Snap::Whole),
    }
}

/// A window on another workspace.
pub struct Stashed {
    pub window: Window,
    pub location: Point<i32, Logical>,
    pub workspace: usize,
}

impl OdinState {
    /// The workspace a window is on, `None` if it is not on any (minimized).
    pub fn workspace_of(&self, window: &Window) -> Option<usize> {
        if self.space.elements().any(|w| w == window) {
            Some(self.workspace)
        } else {
            self.stash.iter().find(|s| &s.window == window).map(|s| s.workspace)
        }
    }

    /// Every window with the workspace it is on, bottom to top.
    pub fn all_windows(&self) -> Vec<(Window, usize)> {
        let here = self.space.elements().map(|w| (w.clone(), self.workspace));
        here.chain(self.stash.iter().map(|s| (s.window.clone(), s.workspace))).collect()
    }

    fn focus_top(&mut self) {
        let top = self.space.elements().rev().find(|w| Self::is_listed(w)).cloned();
        match top {
            Some(window) => self.focus_window(&window),
            None => self.focus_surface(None),
        }
    }

    pub fn switch_workspace(&mut self, wanted: usize) {
        if wanted >= COUNT || wanted == self.workspace {
            return;
        }
        self.dismiss_popups();
        self.snap_preview = None;
        self.drag_icon = None;
        // A drag in progress cannot follow its window to another workspace.
        if let Some(pointer) = self.seat.get_pointer() {
            if pointer.is_grabbed() {
                pointer.unset_grab(self, smithay::utils::SERIAL_COUNTER.next_serial(), 0);
            }
        }
        let leaving: Vec<Window> = self.space.elements().cloned().collect();
        for window in leaving {
            if self.is_on_all_workspaces(&window) {
                window.set_activated(false);
                if let Some(toplevel) = window.toplevel() {
                    if toplevel.is_initial_configure_sent() {
                        toplevel.send_pending_configure();
                    }
                }
                continue;
            }
            let location = self.space.element_location(&window).unwrap_or_default();
            window.set_activated(false);
            if let Some(toplevel) = window.toplevel() {
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
            self.space.unmap_elem(&window);
            self.stash.push(Stashed { window, location, workspace: self.workspace });
        }
        self.workspace = wanted;
        let (arriving, staying): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.stash).into_iter().partition(|s| s.workspace == wanted);
        self.stash = staying;
        for stashed in arriving {
            self.space.map_element(stashed.window.clone(), stashed.location, false);
            stashed.window.on_commit();
        }
        self.focus_top();
    }

    /// Put a window on another workspace; it goes out of sight unless that is this one.
    pub fn send_to_workspace(&mut self, window: &Window, wanted: usize) {
        if wanted >= COUNT {
            return;
        }
        // Moving a shared window explicitly makes it a member of the requested workspace only.
        self.all_workspaces.retain(|shared| shared != window);
        if let Some(stashed) = self.stash.iter_mut().find(|s| &s.window == window) {
            stashed.workspace = wanted;
            return;
        }
        if wanted == self.workspace {
            return;
        }
        let Some(location) = self.space.element_location(window) else { return };
        window.set_activated(false);
        if let Some(toplevel) = window.toplevel() {
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        self.space.unmap_elem(window);
        self.stash.push(Stashed { window: window.clone(), location, workspace: wanted });
        self.focus_top();
    }

    /// Show a window, changing workspace if that is where it is.
    pub fn reveal(&mut self, window: &Window) {
        if let Some(workspace) = self.stash.iter().find(|s| &s.window == window).map(|s| s.workspace) {
            self.switch_workspace(workspace);
        }
        self.focus_window(window);
    }

    pub fn forget_stashed(&mut self, window: &Window) {
        self.stash.retain(|s| &s.window != window);
        self.tiled.retain(|(w, _)| w != window);
    }

    pub fn is_tiled(&self, window: &Window) -> bool {
        self.tiled.iter().any(|(w, _)| w == window)
    }

    /// Snap a window to a part of its screen, remembering how big it was.
    pub fn snap_window(&mut self, window: &Window, snap: Snap, output: Option<Output>) {
        let Some(toplevel) = window.toplevel().cloned() else { return };
        if self.is_fullscreen(window) {
            return;
        }
        if snap == Snap::Whole {
            // Maximizing is its own state, which also drops the rounded corners.
            if self.is_tiled(window) {
                self.untile(window);
            }
            if !self.maximized.iter().any(|(w, _)| w == window) {
                self.toggle_maximize(window);
            }
            return;
        }
        // Leaving maximized first, so the size to go back to is the one from before it.
        if self.maximized.iter().any(|(w, _)| w == window) {
            self.toggle_maximize(window);
        }
        let Some(output) = output.or_else(|| self.output_of_window(window)) else { return };
        let Some(area) = self.usable_area(&output) else { return };
        let target = snap_rect(area, snap);
        if !self.is_tiled(window) {
            let location = self.space.element_location(window).unwrap_or_default();
            self.tiled.push((window.clone(), Rectangle::new(location, window.geometry().size)));
        }
        toplevel.with_pending_state(|state| state.size = Some(target.size));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.space.map_element(window.clone(), target.loc, true);
    }

    /// Give a snapped window its old size and place back. Returns where that was.
    pub fn untile(&mut self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let index = self.tiled.iter().position(|(w, _)| w == window)?;
        let (_, previous) = self.tiled.remove(index);
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.size = Some(previous.size);
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        Some(previous)
    }

    /// Super+Down: undo a snap or maximize, and with nothing to undo, minimize.
    pub fn lower_window(&mut self, window: &Window) {
        if self.is_tiled(window) {
            if let Some(previous) = self.untile(window) {
                self.space.map_element(window.clone(), previous.loc, true);
            }
        } else if self.maximized.iter().any(|(w, _)| w == window) {
            self.toggle_maximize(window);
        } else {
            self.minimize(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new((10, 20).into(), (1001, 601).into())
    }

    #[test]
    fn thirds_tile_the_screen_with_nothing_over_or_missing() {
        for width in [1920, 1921, 1922, 2560, 1366] {
            let a = Rectangle::<i32, Logical>::new((10, 20).into(), (width, 1000).into());
            let [l, m, r] = [Snap::ThirdLeft, Snap::ThirdMiddle, Snap::ThirdRight].map(|s| snap_rect(a, s));
            assert_eq!(l.loc.x, a.loc.x);
            assert_eq!(l.loc.x + l.size.w, m.loc.x);
            assert_eq!(m.loc.x + m.size.w, r.loc.x);
            assert_eq!(r.loc.x + r.size.w, a.loc.x + a.size.w);
            assert!(l.size.w == m.size.w && r.size.w >= l.size.w && r.size.w - l.size.w < 3);
            assert!([l, m, r].iter().all(|p| p.loc.y == a.loc.y && p.size.h == a.size.h));
            // Two thirds are two columns, and with the third left over they make the whole.
            let (two_l, two_r) = (snap_rect(a, Snap::TwoThirdsLeft), snap_rect(a, Snap::TwoThirdsRight));
            assert_eq!(two_l.loc.x + two_l.size.w, r.loc.x);
            assert_eq!(two_r.loc.x, m.loc.x);
            assert_eq!(two_r.loc.x + two_r.size.w, a.loc.x + a.size.w);
        }
    }

    #[test]
    fn halves_and_quarters_cover_the_area_exactly() {
        let a = area();
        let (l, r) = (snap_rect(a, Snap::Left), snap_rect(a, Snap::Right));
        assert_eq!(l.loc, a.loc);
        assert_eq!(l.size.w + r.size.w, a.size.w);
        assert_eq!(r.loc.x, l.loc.x + l.size.w);
        let quarters = [Snap::TopLeft, Snap::TopRight, Snap::BottomLeft, Snap::BottomRight].map(|s| snap_rect(a, s));
        assert_eq!(quarters.iter().map(|q| q.size.w * q.size.h).sum::<i32>(), a.size.w * a.size.h);
        assert_eq!(snap_rect(a, Snap::Whole), a);
    }

    #[test]
    fn dragging_to_an_edge_or_corner_picks_a_snap() {
        let screen = Rectangle::new((0, 0).into(), (1920, 1080).into());
        let at = |x: f64, y: f64| snap_at(screen, (x, y).into(), 8);
        assert_eq!(at(960.0, 540.0), None);
        assert_eq!(at(2.0, 540.0), Some(Snap::Left));
        assert_eq!(at(1918.0, 540.0), Some(Snap::Right));
        assert_eq!(at(960.0, 1.0), Some(Snap::Whole));
        assert_eq!(at(3.0, 3.0), Some(Snap::TopLeft));
        assert_eq!(at(1917.0, 1078.0), Some(Snap::BottomRight));
        // Near an edge but along a corner's reach: still the corner.
        assert_eq!(at(1.0, 1070.0), Some(Snap::BottomLeft));
        // Outside the screen is not an edge of it.
        assert_eq!(at(-1.0, 540.0), None);
    }

    #[test]
    fn a_second_screen_has_its_own_edges() {
        let screen = Rectangle::new((1920, 0).into(), (1280, 720).into());
        assert_eq!(snap_at(screen, (1921.0, 300.0).into(), 8), Some(Snap::Left));
        assert_eq!(snap_at(screen, (1919.0, 300.0).into(), 8), None);
    }
}
