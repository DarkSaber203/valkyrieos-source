use std::{collections::{HashMap, HashSet}, time::Instant};

use calloop::LoopHandle;
use smithay::{
    input::keyboard::XkbConfig,
    backend::renderer::element::memory::MemoryRenderBuffer,
    desktop::{layer_map_for_output, LayerSurface, PopupManager, Space, Window, WindowSurfaceType},
    input::{pointer::CursorImageStatus, Seat, SeatState},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{protocol::wl_surface::WlSurface, DisplayHandle},
    },
    output::Output,
    utils::{IsAlive, Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{
        compositor::{get_parent, CompositorState},
        idle_inhibit::IdleInhibitManagerState,
        output::OutputManagerState,
        selection::{
            data_device::DataDeviceState, primary_selection::PrimarySelectionState, wlr_data_control::DataControlState,
        },
        shell::{
            wlr_layer::{KeyboardInteractivity, Layer, WlrLayerShellState},
            xdg::{decoration::XdgDecorationState, XdgShellState},
        },
        shm::ShmState,
    },
};

#[allow(dead_code)] // some protocol states only need to be kept alive
/// What a program is dragging, drawn under the pointer until the drop.
pub struct DragIcon {
    pub surface: WlSurface,
    /// From the pointer to the picture's top left corner: the program's attach offsets, added up.
    pub offset: Point<i32, Logical>,
}

pub struct OdinState {
    pub lock: crate::lock::Lock,
    pub displays: crate::display::Control,
    /// Set when the night light settings change, so they apply at once.
    pub night_changed: bool,
    /// The screen with the dock, where new things appear by default.
    pub primary: Option<Output>,
    /// Panels that did not ask for a particular screen; they follow the primary one.
    pub floating_layers: Vec<LayerSurface>,
    /// Windows squeezed to fit a smaller screen: where they were and where they were put.
    pub fitted: Vec<(Window, Rectangle<i32, Logical>, Rectangle<i32, Logical>)>,
    pub last_input: Instant,
    /// Surfaces (such as a playing video) that ask for the screen to stay on.
    pub idle_inhibitors: Vec<WlSurface>,
    pub idle_inhibit_state: IdleInhibitManagerState,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, OdinState>,
    pub space: Space<Window>,
    pub popups: PopupManager,
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub layer_shell_state: WlrLayerShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub shm_state: ShmState,
    pub output_manager_state: OutputManagerState,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    /// Lets clipboard tools read and set what has been copied.
    pub data_control_state: DataControlState,
    pub seat_state: SeatState<OdinState>,
    pub seat: Seat<OdinState>,
    pub cursor_status: CursorImageStatus,
    /// The picture of a drag in progress, if the program gave one.
    pub drag_icon: Option<DragIcon>,
    /// Where the program under the pointer was last told the pointer is, in its own coordinates.
    pub pointer_told: Option<Point<f64, Logical>>,
    pub default_cursor: MemoryRenderBuffer,
    pub prefs: crate::prefs::Prefs,
    pub binds: crate::binds::Binds,
    /// Until when shortcuts are passed on to the program, so Settings can see them being pressed.
    pub keys_capture: Option<std::time::Instant>,
    /// Three-finger swipes on the touchpad.
    pub gesture: crate::gestures::Tracker,
    /// Alt+Tab in progress.
    pub switcher: Option<crate::switcher::Switcher>,
    /// Alt was let go while the switcher was open: choose now.
    pub switcher_commit: bool,
    /// Windows to draw small pictures of, at the next frame.
    pub thumbs_wanted: std::cell::RefCell<Option<Vec<(u32, smithay::desktop::Window)>>>,
    /// Windows the taskbar wants hover previews of, drawn with the next frame.
    pub previews_wanted: std::cell::RefCell<Option<Vec<(u32, smithay::desktop::Window)>>>,
    /// Windows Overview wants a one-time picture of, drawn with the next frame.
    pub overview_thumbs_wanted: std::cell::RefCell<Option<Vec<(u32, smithay::desktop::Window)>>>,
    /// Mice and touchpads, kept so new choices can be applied to them.
    pub devices: Vec<smithay::reexports::input::Device>,
    pub suppressed_keys: HashSet<u32>,
    /// Last release times used by Bounce Keys; entries older than the debounce window are harmless.
    pub bounce_key_releases: HashMap<u32, Instant>,
    pub pending_vt: Option<i32>,
    /// Maximized windows and where to put them back.
    pub maximized: Vec<(Window, Rectangle<i32, Logical>)>,
    /// Fullscreen windows and where to put them back. An empty size means the window
    /// was fullscreen from the start.
    pub fullscreen: Vec<(Window, Rectangle<i32, Logical>)>,
    pub protocols: crate::protocols::Protocols,
    /// Keeps the right/bottom edge still while resizing from the left/top.
    pub resize_anchor: Option<(Window, Option<i32>, Option<i32>)>,
    /// Windows hidden from the screen, with the place to put them back.
    pub minimized: Vec<(Window, Point<i32, Logical>)>,
    /// Last user-resized dimensions, keyed by Wayland app_id.
    pub window_sizes: std::collections::HashMap<String, (i32, i32)>,
    /// Windows kept above ordinary application windows, on their current workspace.
    pub always_on_top: Vec<Window>,
    /// Windows that stay mapped when changing workspaces. Minimized shared windows retain this
    /// preference so restoring them makes them visible on every workspace again.
    pub all_workspaces: Vec<Window>,
    /// New windows waiting for their first picture, so they can be centred.
    pub unplaced: Vec<Window>,
    /// The window list last written for the dock.
    pub published: Option<String>,
    /// Run the old Quickshell desktop instead of the Rust one.
    pub legacy_shell: bool,
    pub shell_dir: String,
    /// The workspace on screen, and the windows of the others.
    pub workspace: usize,
    pub stash: Vec<crate::workspaces::Stashed>,
    /// Windows snapped to part of the screen, with their size and place from before.
    pub tiled: Vec<(Window, Rectangle<i32, Logical>)>,
    /// Where the window being dragged would snap to, if it were let go now.
    pub snap_preview: Option<(crate::workspaces::Snap, Output)>,
    /// The last workspace list written for the overview.
    pub published_workspaces: Option<String>,
    pub running: bool,
}

/// Where a window was before the screens changed, relative to its screen.
pub struct Remembered {
    window: Window,
    screen: String,
    offset: Point<i32, Logical>,
    /// The part of that screen windows could use.
    area: Rectangle<i32, Logical>,
}

fn resize(window: &Window, size: Size<i32, Logical>) {
    if let Some(toplevel) = window.toplevel() {
        toplevel.with_pending_state(|state| state.size = Some(size));
        toplevel.send_pending_configure();
    }
}

impl OdinState {
    pub fn primary_output(&self) -> Option<Output> {
        self.primary.clone().or_else(|| self.space.outputs().next().cloned())
    }

    /// The primary screen's place and size.
    pub fn output_geometry(&self) -> Option<Rectangle<i32, Logical>> {
        self.space.output_geometry(&self.primary_output()?)
    }

    /// The screen showing this point. The primary wins where screens mirror each other.
    pub fn output_at(&self, point: Point<f64, Logical>) -> Option<Output> {
        let holds = |output: &Output| {
            self.space.output_geometry(output).is_some_and(|g| g.to_f64().contains(point))
        };
        self.primary_output()
            .filter(|o| holds(o))
            .or_else(|| self.space.outputs().find(|o| holds(o)).cloned())
    }

    fn pointer_output(&self) -> Option<Output> {
        self.seat
            .get_pointer()
            .and_then(|p| self.output_at(p.current_location()))
            .or_else(|| self.primary_output())
    }

    /// The screen showing most of a rectangle.
    pub fn output_for(&self, area: Rectangle<i32, Logical>) -> Option<Output> {
        let shared = |output: &Output| {
            let overlap = self.space.output_geometry(output).and_then(|g| g.intersection(area));
            overlap.map_or(0, |o| i64::from(o.size.w) * i64::from(o.size.h))
        };
        let primary = self.primary_output();
        let best = self.space.outputs().max_by_key(|o| (shared(o), primary.as_ref() == Some(*o)))?;
        if shared(best) > 0 {
            Some(best.clone())
        } else {
            primary
        }
    }

    pub fn output_of_window(&self, window: &Window) -> Option<Output> {
        let location = self.space.element_location(window)?;
        self.output_for(Rectangle::new(location, window.geometry().size))
    }

    /// Screen area not reserved by panels or docks.
    pub fn usable_area(&self, output: &Output) -> Option<Rectangle<i32, Logical>> {
        let geo = self.space.output_geometry(output)?;
        let mut zone = layer_map_for_output(output).non_exclusive_zone();
        zone.loc += geo.loc;
        Some(zone)
    }

    /// Cascade new windows so they do not stack exactly on top of each other.
    pub fn next_window_location(&self) -> Point<i32, Logical> {
        let area = self.pointer_output().and_then(|o| self.usable_area(&o));
        let origin = area.map(|a| a.loc).unwrap_or_default();
        let step = (self.space.elements().filter(|w| Self::is_listed(w)).count() % 8) as i32 * 36;
        (origin.x + 120 + step, origin.y + 80 + step).into()
    }

    /// Where each window is, relative to its screen, before the screens change.
    pub fn remember_windows(&self) -> Vec<Remembered> {
        let shown = self.space.elements().filter_map(|w| Some((w, self.space.element_location(w)?)));
        let hidden = self.minimized.iter().map(|(w, at)| (w, *at));
        shown
            .chain(hidden)
            .filter_map(|(window, location)| {
                let output = self.output_for(Rectangle::new(location, window.geometry().size))?;
                let origin = self.space.output_geometry(&output)?.loc;
                let area = self.usable_area(&output)?;
                Some(Remembered {
                    window: window.clone(),
                    screen: output.name(),
                    offset: location - origin,
                    area: Rectangle::new(area.loc - origin, area.size),
                })
            })
            .collect()
    }

    /// Take a screen out of use, moving its panels elsewhere or closing them.
    pub fn remove_output(&mut self, output: &Output) {
        let layers: Vec<LayerSurface> = layer_map_for_output(output).layers().cloned().collect();
        for layer in layers {
            layer_map_for_output(output).unmap_layer(&layer);
            // Ones that follow the primary are mapped again by outputs_changed.
            if !self.floating_layers.contains(&layer) {
                layer.layer_surface().send_close();
            }
        }
        self.space.unmap_output(output);
        if self.primary.as_ref() == Some(output) {
            self.primary = None;
        }
        self.lock.surfaces.retain(|(o, _)| o != output);
    }

    /// Screens were added, removed, resized or moved: put panels, windows, the lock and the
    /// pointer where they now belong.
    pub fn outputs_changed(&mut self, windows: Vec<Remembered>) {
        let Some(primary) = self.primary_output() else { return };
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();

        self.floating_layers.retain(|l| l.alive());
        for layer in self.floating_layers.clone() {
            let here = |o: &Output| layer_map_for_output(o).layers().any(|l| l == &layer);
            if here(&primary) {
                continue;
            }
            for output in outputs.iter().filter(|o| here(o)) {
                layer_map_for_output(output).unmap_layer(&layer);
            }
            if let Err(e) = layer_map_for_output(&primary).map_layer(&layer) {
                tracing::warn!("could not move a panel: {e}");
            }
        }
        for output in &outputs {
            layer_map_for_output(output).arrange();
        }

        self.fitted.retain(|(w, _, _)| w.alive());
        for Remembered { window, screen: name, offset, area: old_area } in windows {
            let output = outputs.iter().find(|o| o.name() == name).unwrap_or(&primary);
            let (Some(screen), Some(area)) = (self.space.output_geometry(output), self.usable_area(output)) else {
                continue;
            };
            let location = if self.is_fullscreen(&window) {
                resize(&window, screen.size);
                screen.loc
            } else if self.maximized.iter().any(|(w, _)| w == &window) {
                resize(&window, area.size);
                area.loc
            } else {
                let space = Rectangle::new(area.loc - screen.loc, area.size);
                let size = window.geometry().size;
                let mut wanted = Rectangle::new(offset, size);
                if space != old_area || output.name() != name {
                    // Undo an earlier squeeze, unless the window has been moved since.
                    if let Some(i) = self.fitted.iter().position(|(w, _, _)| w == &window) {
                        let (_, before, after) = self.fitted.remove(i);
                        if after.loc == offset {
                            wanted = before;
                        }
                    }
                    let fitted = crate::display::fit(wanted, space);
                    if fitted != wanted {
                        self.fitted.push((window.clone(), wanted, fitted));
                    }
                    if fitted.size != size {
                        resize(&window, fitted.size);
                    }
                    wanted = fitted;
                }
                screen.loc + wanted.loc
            };
            if let Some(hidden) = self.minimized.iter_mut().find(|(w, _)| w == &window) {
                hidden.1 = location;
            } else {
                self.space.map_element(window, location, false);
            }
        }
        // Where to go back to may be off the new screen; put restored windows near its middle.
        let reachable: Vec<Rectangle<i32, Logical>> =
            outputs.iter().filter_map(|o| self.space.output_geometry(o)).collect();
        let fallback = self.usable_area(&primary).map(|a| a.loc + Point::from((60, 40))).unwrap_or_default();
        for (_, previous) in self.maximized.iter_mut().chain(&mut self.fullscreen) {
            if !reachable.iter().any(|r| r.contains(previous.loc)) {
                previous.loc = fallback;
            }
        }

        self.configure_lock_surfaces();
        if let Some(pointer) = self.seat.get_pointer() {
            let location = self.clamp_to_outputs(pointer.current_location());
            self.move_pointer_to(location);
        }
        self.refresh_focus();
    }

    /// Read the saved choices again and put them into force.
    pub fn capturing_keys(&self) -> bool {
        self.keys_capture.is_some_and(|until| std::time::Instant::now() < until)
    }

    pub fn reload_prefs(&mut self) {
        let prefs = crate::prefs::Prefs::load();
        if let Some(keyboard) = self.seat.get_keyboard() {
            let config = XkbConfig {
                layout: &prefs.layout,
                variant: &prefs.variant,
                options: (!prefs.options.is_empty()).then(|| prefs.options.clone()),
                ..Default::default()
            };
            // A layout the system does not have leaves the old one in place.
            if let Err(e) = keyboard.set_xkb_config(self, config) {
                tracing::warn!("could not use that keyboard layout: {e:?}");
            }
            keyboard.change_repeat_info(prefs.repeat_rate, prefs.repeat_delay);
        }
        for device in &mut self.devices {
            prefs.apply_to(device);
        }
        if !prefs.bounce_keys {
            self.bounce_key_releases.clear();
        }
        self.default_cursor = crate::cursor::default_cursor(prefs.pointer_size);
        self.prefs = prefs;
        self.binds = crate::binds::Binds::load();
        self.binds.publish();
    }

    pub fn idle_inhibited(&self) -> bool {
        // A game played with a controller sends no key presses, so a fullscreen window in
        // front keeps the screen on as well.
        if self.focused_window().is_some_and(|w| self.is_fullscreen(&w)) {
            return true;
        }
        self.idle_inhibitors.iter().any(|surface| {
            if !surface.alive() {
                return false;
            }
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            self.window_for_surface(&root).is_some()
                || self
                    .space
                    .outputs()
                    .any(|o| layer_map_for_output(o).layer_for_surface(&root, WindowSurfaceType::TOPLEVEL).is_some())
        })
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface))
            .cloned()
    }

    pub fn focused_window(&self) -> Option<Window> {
        let focus = self.seat.get_keyboard()?.current_focus()?;
        self.window_for_surface(&focus)
    }

    pub fn focus_surface(&mut self, surface: Option<WlSurface>) {
        let surface = if self.is_locked() { self.lock_surface() } else { surface };
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
    }

    /// Whether a toplevel is an application-drawn notification toast (e.g. Steam's X11
    /// `notificationtoasts_*_desktop` popups) that belongs in the bottom-right corner above the
    /// taskbar, on top of regular windows, without stealing keyboard focus or cluttering the dock.
    /// Who has the keyboard after some other window went away: the window that has it, even one
    /// that has not drawn yet (a program whose splash screen just closed), or else the top one.
    pub fn next_focus(&self) -> Option<Window> {
        self.focused_window()
            .filter(|w| !Self::is_toast_window(w) && self.space.elements().any(|other| other == w))
            .or_else(|| self.space.elements().rev().find(|w| Self::is_listed(w)).cloned())
    }

    /// Whether a window counts for Alt+Tab, the overview, sharing and who gets the keyboard next.
    /// Notification toasts do not, and neither does a window that has not drawn anything: iced
    /// and winit programs keep an empty "winit window" open behind their real one.
    pub fn is_listed(window: &Window) -> bool {
        !Self::is_toast_window(window) && window.toplevel().is_some_and(|t| crate::anim::has_picture(t.wl_surface()))
    }

    pub fn is_toast_window(window: &Window) -> bool {
        let Some(toplevel) = window.toplevel() else { return false };
        let (title, app_id) = smithay::wayland::compositor::with_states(toplevel.wl_surface(), |states| {
            let guard = states
                .data_map
                .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
                .and_then(|d| d.lock().ok());
            match guard {
                Some(data) => (data.title.clone().unwrap_or_default(), data.app_id.clone().unwrap_or_default()),
                None => (String::new(), String::new()),
            }
        });
        is_toast_identity(&title, &app_id)
    }

    /// Re-raise any visible notification toast windows above ordinary windows without focusing them.
    fn keep_toasts_above(&mut self) {
        let above: Vec<Window> = self.space.elements()
            .filter(|window| !Self::is_toast_window(window) && self.always_on_top.contains(window))
            .cloned()
            .collect();
        for window in above {
            self.space.raise_element(&window, false);
        }
        let toasts: Vec<Window> = self.space.elements().filter(|w| Self::is_toast_window(w)).cloned().collect();
        for toast in toasts {
            self.space.raise_element(&toast, false);
        }
    }

    pub fn is_always_on_top(&self, window: &Window) -> bool {
        self.always_on_top.contains(window)
    }

    pub fn toggle_always_on_top(&mut self, window: &Window) {
        if let Some(index) = self.always_on_top.iter().position(|above| above == window) {
            self.always_on_top.remove(index);
        } else {
            self.always_on_top.push(window.clone());
        }
        self.keep_toasts_above();
    }

    pub fn is_on_all_workspaces(&self, window: &Window) -> bool {
        self.all_workspaces.contains(window)
    }

    /// Keep a window mapped across workspace changes. If it was stashed elsewhere, show it now;
    /// disabling the option leaves it on the workspace currently in front.
    pub fn toggle_all_workspaces(&mut self, window: &Window) {
        if let Some(index) = self.all_workspaces.iter().position(|shared| shared == window) {
            self.all_workspaces.remove(index);
            return;
        }
        let was_stashed = if let Some(index) = self.stash.iter().position(|stashed| &stashed.window == window) {
            let stashed = self.stash.remove(index);
            self.space.map_element(stashed.window.clone(), stashed.location, false);
            stashed.window.on_commit();
            true
        } else {
            false
        };
        self.all_workspaces.push(window.clone());
        if was_stashed {
            self.focus_window(window);
        } else {
            self.keep_toasts_above();
        }
    }

    /// Raise a window, mark it active and give it the keyboard.
    pub fn focus_window(&mut self, window: &Window) {
        self.space.raise_element(window, true);
        self.keep_toasts_above();
        for other in self.space.elements() {
            other.set_activated(other == window);
            if let Some(toplevel) = other.toplevel() {
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
        }
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        self.focus_surface(surface);
    }

    /// Give the keyboard to launchers/dialogs that demand it, and take it back when they go.
    pub fn refresh_focus(&mut self) {
        if self.is_locked() {
            let wanted = self.lock_surface();
            if self.seat.get_keyboard().and_then(|k| k.current_focus()) != wanted {
                self.focus_surface(wanted);
            }
            return;
        }
        let Some(output) = self.primary_output() else { return };
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let current = keyboard.current_focus();

        let (exclusive, current_is_valid) = {
            let layers = layer_map_for_output(&output);
            let exclusive = layers
                .layers()
                .rev()
                .find(|l| {
                    matches!(l.layer(), Layer::Overlay | Layer::Top)
                        && l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                })
                .map(|l| l.wl_surface().clone());
            drop(layers);
            let valid = current.as_ref().is_some_and(|s| {
                self.window_for_surface(s).is_some()
                    || self.space.outputs().any(|o| {
                        layer_map_for_output(o).layers().any(|l| {
                            l.wl_surface() == s
                                && l.cached_state().keyboard_interactivity != KeyboardInteractivity::None
                        })
                    })
            });
            (exclusive, valid)
        };

        if let Some(surface) = exclusive {
            if current.as_ref() != Some(&surface) {
                self.focus_surface(Some(surface));
            }
        } else if !current_is_valid {
            let top = self.space.elements().rev().find(|w| Self::is_listed(w)).cloned();
            match top {
                Some(window) => self.focus_window(&window),
                None if current.is_some() => self.focus_surface(None),
                None => {}
            }
        }
    }

    pub fn is_fullscreen(&self, window: &Window) -> bool {
        self.fullscreen.iter().any(|(w, _)| w == window)
    }

    /// The fullscreen window in front on a screen, which goes over the panels there.
    pub fn covering_window(&self, output: &Output) -> Option<Window> {
        self.space
            .elements()
            .rev()
            .find(|w| !Self::is_toast_window(w) && self.output_of_window(w).as_ref() == Some(output))
            .filter(|w| self.is_fullscreen(w))
            .cloned()
    }

    pub fn set_fullscreen(&mut self, window: &Window, output: Option<Output>) {
        let Some(toplevel) = window.toplevel().cloned() else { return };
        let output = output.or_else(|| self.output_of_window(window)).or_else(|| self.primary_output());
        let Some(screen) = output.and_then(|o| self.space.output_geometry(&o)) else { return };
        if !self.is_fullscreen(window) {
            let location = self.space.element_location(window).unwrap_or_default();
            self.fullscreen.push((window.clone(), Rectangle::new(location, window.geometry().size)));
        }
        toplevel.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Fullscreen);
            state.size = Some(screen.size);
        });
        self.space.map_element(window.clone(), screen.loc, true);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    pub fn unset_fullscreen(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel().cloned() else { return };
        let Some(index) = self.fullscreen.iter().position(|(w, _)| w == window) else {
            return;
        };
        let (_, previous) = self.fullscreen.remove(index);
        let sized = !previous.size.is_empty();
        toplevel.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Fullscreen);
            state.size = sized.then_some(previous.size);
        });
        let location = if sized { previous.loc } else { self.next_window_location() };
        self.space.map_element(window.clone(), location, true);
        if !sized && !self.unplaced.contains(window) {
            self.unplaced.push(window.clone());
        }
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    pub fn toggle_fullscreen(&mut self, window: &Window) {
        if self.is_fullscreen(window) {
            self.unset_fullscreen(window);
        } else {
            self.set_fullscreen(window, None);
        }
    }

    pub fn toggle_maximize(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel().cloned() else { return };
        // A fullscreen window has to leave that first.
        if self.is_fullscreen(window) {
            return;
        }

        if let Some(index) = self.maximized.iter().position(|(w, _)| w == window) {
            let (_, previous) = self.maximized.remove(index);
            toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.size = Some(previous.size);
            });
            self.space.map_element(window.clone(), previous.loc, true);
        } else {
            let Some(area) = self.output_of_window(window).and_then(|o| self.usable_area(&o)) else { return };
            let location = self.space.element_location(window).unwrap_or_default();
            self.maximized
                .push((window.clone(), Rectangle::new(location, window.geometry().size)));
            toplevel.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Maximized);
                state.size = Some(area.size);
            });
            self.space.map_element(window.clone(), area.loc, true);
        }
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    /// Leave maximized because the window is being dragged away: back to its old size, but
    /// staying where the drag puts it. Returns the size and place it had before.
    pub fn unmaximize_for_drag(&mut self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let index = self.maximized.iter().position(|(w, _)| w == window)?;
        let (_, previous) = self.maximized.remove(index);
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.size = Some(previous.size);
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_configure();
            }
        }
        Some(previous)
    }

    /// Position an application-drawn notification toast at bottom-right above the taskbar,
    /// keep it above regular windows, and restore keyboard focus to the previous real window.
    pub fn place_toast_window(&mut self, window: &Window) {
        let size = window.geometry().size;
        if size.w == 0 || size.h == 0 || !Self::is_toast_window(window) {
            return;
        }
        let Some(area) = self.output_of_window(window).and_then(|o| self.usable_area(&o)) else { return };
        let existing: Vec<i32> = self
            .space
            .elements()
            .filter(|w| *w != window && Self::is_toast_window(w))
            .map(|w| w.geometry().size.h)
            .collect();
        let loc = toast_location(area, size, &existing);
        self.space.map_element(window.clone(), loc, false);
        self.space.raise_element(window, false);
        window.set_activated(false);
        if let Some(toplevel) = window.toplevel() {
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        let previous = self.next_focus();
        if let Some(previous) = previous {
            self.focus_window(&previous);
        } else {
            self.focus_surface(None);
        }
    }

    /// Re-stack remaining toast windows cleanly from the bottom-right when one closes.
    pub fn reflow_toasts(&mut self) {
        let toasts: Vec<Window> = self
            .space
            .elements()
            .filter(|w| Self::is_toast_window(w))
            .cloned()
            .collect();
        let mut stacked_heights: Vec<i32> = Vec::new();
        for toast in toasts {
            let size = toast.geometry().size;
            if size.w == 0 || size.h == 0 {
                continue;
            }
            let Some(area) = self.output_of_window(&toast).and_then(|o| self.usable_area(&o)) else {
                continue;
            };
            let loc = toast_location(area, size, &stacked_heights);
            self.space.map_element(toast.clone(), loc, false);
            self.space.raise_element(&toast, false);
            stacked_heights.push(size.h);
        }
    }

    /// Centre a new window in the space above the dock, a little offset from the last one.
    pub fn place_new_window(&mut self, window: &Window) {
        let size = window.geometry().size;
        if size.w == 0 || size.h == 0 {
            return;
        }
        let Some(index) = self.unplaced.iter().position(|w| w == window) else { return };
        self.unplaced.remove(index);
        if self.maximized.iter().any(|(w, _)| w == window) || self.is_fullscreen(window) {
            return;
        }
        if Self::is_toast_window(window) {
            self.place_toast_window(window);
            return;
        }
        let Some(area) = self.output_of_window(window).and_then(|o| self.usable_area(&o)) else { return };
        // A window too big for a small or scaled-up screen is asked to shrink.
        let app_id = crate::ipc::app_id(window);
        let wanted = self.window_sizes.get(&app_id)
            .filter(|_| remembers_size(window))
            .map(|(width, height)| Size::<i32, Logical>::from((*width, *height)))
            .unwrap_or(size);
        let size = crate::display::fit(Rectangle::new(area.loc, wanted), area).size;
        if size != window.geometry().size {
            resize(window, size);
        }
        let step = (self.space.elements().filter(|w| Self::is_listed(w)).count().saturating_sub(1) % 6) as i32 * 28;
        let x = area.loc.x + ((area.size.w - size.w) / 2 + step).clamp(0, area.size.w - size.w);
        let y = area.loc.y + ((area.size.h - size.h) / 2 + step).clamp(0, area.size.h - size.h);
        self.space.map_element(window.clone(), (x, y), false);
        self.keep_toasts_above();
    }

    pub fn remember_window_size(&mut self, window: &Window, size: Size<i32, Logical>) {
        if Self::is_toast_window(window)
            || self.maximized.iter().any(|(current, _)| current == window)
            || self.is_fullscreen(window)
        {
            return;
        }
        let app_id = crate::ipc::app_id(window);
        if !remembers_size(window) || app_id.is_empty() || !(160..=16_384).contains(&size.w) || !(100..=16_384).contains(&size.h) {
            return;
        }
        if self.window_sizes.len() >= 256 && !self.window_sizes.contains_key(&app_id) {
            return;
        }
        self.window_sizes.insert(app_id, (size.w, size.h));
        if let Err(error) = crate::window_sizes::save(&self.window_sizes) {
            tracing::warn!("could not save remembered window size: {error}");
        }
    }

    pub fn minimize(&mut self, window: &Window) {
        let Some(location) = self.space.element_location(window) else { return };
        window.set_activated(false);
        if let Some(toplevel) = window.toplevel() {
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        self.space.unmap_elem(window);
        self.minimized.push((window.clone(), location));
        let top = self.space.elements().rev().find(|w| Self::is_listed(w)).cloned();
        match top {
            Some(next) => self.focus_window(&next),
            None => self.focus_surface(None),
        }
    }

    pub fn restore(&mut self, index: usize) {
        if index >= self.minimized.len() {
            return;
        }
        let (window, location) = self.minimized.remove(index);
        self.space.map_element(window.clone(), location, true);
        window.on_commit();
        self.focus_window(&window);
    }

    /// A program that moves its cursor picture with an offset (`wl_surface.offset`, or `attach`
    /// with x and y) moves the cursor's tip by that much the other way: the protocol says the
    /// hotspot is lowered by the offset. GTK does this when it changes one cursor for another.
    /// Without it, the arrow was drawn away from where clicks land, by up to a few dozen pixels.
    pub fn move_cursor_hotspot(&mut self, surface: &WlSurface) {
        // A drag's picture moves the same way, but from where it was: the offsets add up.
        if let Some(icon) = self.drag_icon.as_mut().filter(|icon| &icon.surface == surface) {
            smithay::wayland::compositor::with_states(surface, |states| {
                let delta = states
                    .cached_state
                    .get::<smithay::wayland::compositor::SurfaceAttributes>()
                    .current()
                    .buffer_delta
                    .take();
                if let Some(delta) = delta {
                    icon.offset.x = icon.offset.x.saturating_add(delta.x).clamp(-4096, 4096);
                    icon.offset.y = icon.offset.y.saturating_add(delta.y).clamp(-4096, 4096);
                }
            });
            return;
        }
        let CursorImageStatus::Surface(cursor) = &self.cursor_status else { return };
        if cursor != surface {
            return;
        }
        smithay::wayland::compositor::with_states(surface, |states| {
            let delta = states
                .cached_state
                .get::<smithay::wayland::compositor::SurfaceAttributes>()
                .current()
                .buffer_delta
                .take();
            let Some(delta) = delta else { return };
            if let Some(attributes) = states.data_map.get::<std::sync::Mutex<smithay::input::pointer::CursorImageAttributes>>() {
                let mut attrs = attributes.lock().unwrap();
                attrs.hotspot.x = attrs.hotspot.x.saturating_sub(delta.x).clamp(-4096, 4096);
                attrs.hotspot.y = attrs.hotspot.y.saturating_sub(delta.y).clamp(-4096, 4096);
            }
        });
    }

    pub fn apply_resize_anchor(&mut self, window: &Window) {
        let Some((anchored, right, bottom)) = self.resize_anchor.clone() else { return };
        if &anchored != window {
            return;
        }
        if let Some(mut location) = self.space.element_location(window) {
            let size = window.geometry().size;
            if let Some(right) = right {
                location.x = right - size.w;
            }
            if let Some(bottom) = bottom {
                location.y = bottom - size.h;
            }
            self.space.map_element(window.clone(), location, false);
        }
        let grabbed = self.seat.get_pointer().is_some_and(|p| p.is_grabbed());
        if !grabbed {
            self.resize_anchor = None;
        }
    }
}

/// Identifies application-drawn notification popup windows (such as Steam's X11
/// `notificationtoasts_*_desktop` windows) that should sit in the bottom-right corner.
pub fn is_toast_identity(title: &str, app_id: &str) -> bool {
    let title_low = title.trim().to_ascii_lowercase();
    let app_low = app_id.trim().to_ascii_lowercase();
    title_low.starts_with("notificationtoasts_") || app_low.starts_with("notificationtoasts_")
}

/// Bottom-right placement inside `area` (already above the taskbar), stacking above existing toasts.
pub fn toast_location(
    area: Rectangle<i32, Logical>,
    size: Size<i32, Logical>,
    existing_heights: &[i32],
) -> Point<i32, Logical> {
    const MARGIN: i32 = 10;
    const GAP: i32 = 8;
    let stack: i32 = existing_heights.iter().map(|h| (*h).max(0) + GAP).sum();
    let x = (area.loc.x + area.size.w - size.w - MARGIN).max(area.loc.x);
    let y = (area.loc.y + area.size.h - size.h - MARGIN - stack).max(area.loc.y);
    (x, y).into()
}

#[cfg(test)]
mod toast_tests {
    use super::*;

    #[test]
    fn steam_toast_identity_and_bottom_right_stack() {
        assert!(is_toast_identity("notificationtoasts_1_desktop", "steam"));
        assert!(is_toast_identity("NotificationToasts_42_desktop", ""));
        assert!(!is_toast_identity("Steam", "steam"));
        assert!(!is_toast_identity("Friends List", "steam"));

        let area = Rectangle::new((0, 0).into(), (1920, 1020).into());
        let first = toast_location(area, (320, 88).into(), &[]);
        assert_eq!(first, (1590, 922).into());
        let second = toast_location(area, (320, 88).into(), &[88]);
        assert_eq!(second, (1590, 826).into());
    }
}

/// Only an app's main windows share a remembered size: not its dialogs (a window with a
/// parent, which would otherwise open at the main window's size and overwrite it when resized),
/// and not a window whose client fixes its size (min = max).
fn remembers_size(window: &Window) -> bool {
    let Some(toplevel) = window.toplevel() else { return false };
    if toplevel.parent().is_some() {
        return false;
    }
    smithay::wayland::compositor::with_states(toplevel.wl_surface(), |states| {
        let mut cached = states.cached_state.get::<smithay::wayland::shell::xdg::SurfaceCachedState>();
        let current = cached.current();
        let fixed = current.min_size.w > 0 && current.min_size == current.max_size;
        !fixed
    })
}
