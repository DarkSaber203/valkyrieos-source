//! Wayland protocol handlers.

use std::sync::atomic::{AtomicBool, Ordering};

use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_compositor, delegate_data_device, delegate_idle_inhibit, delegate_layer_shell, delegate_output,
    delegate_primary_selection, delegate_seat, delegate_shm, delegate_xdg_decoration, delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output, LayerSurface, PopupKind,
        Window, WindowSurfaceType,
    },
    input::{pointer::CursorImageStatus, pointer::Focus, pointer::GrabStartData, Seat, SeatHandler, SeatState},
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_data_source::WlDataSource, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
            Client, Resource,
        },
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{
            add_pre_commit_hook, get_parent, is_sync_subsurface, with_states, CompositorClientState,
            CompositorHandler, CompositorState,
        },
        idle_inhibit::IdleInhibitHandler,
        output::OutputHandler,
        selection::{
            data_device::{
                set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
                ServerDndGrabHandler,
            },
            primary_selection::{set_primary_focus, PrimarySelectionHandler, PrimarySelectionState},
            wlr_data_control::{DataControlHandler, DataControlState},
            SelectionHandler,
        },
        shell::{
            wlr_layer::{
                Anchor, Layer, LayerSurface as WlrSurface, LayerSurfaceCachedState, LayerSurfaceData,
                WlrLayerShellHandler, WlrLayerShellState,
            },
            xdg::{
                decoration::XdgDecorationHandler, PopupSurface, PositionerState, ToplevelSurface,
                XdgShellHandler, XdgShellState,
            },
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::{
    grabs::{Edges, GrabKind, WindowGrab},
    state::OdinState,
};

#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
    /// Set only for the lock screen that Odin started itself.
    pub locker: bool,
    /// The program on the other end, read when it connected.
    pub pid: Option<i32>,
}

impl ClientState {
    /// For a program that has just connected on `stream`.
    pub fn for_stream(stream: &std::os::unix::net::UnixStream) -> Self {
        ClientState { pid: peer_pid(stream), ..Default::default() }
    }
}

/// The process on the other end of a socket, as the kernel recorded when it connected.
fn peer_pid(stream: &std::os::unix::net::UnixStream) -> Option<i32> {
    use std::os::fd::AsRawFd;
    let mut credentials = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the descriptor is open for the whole call, and `credentials` is as big as `size` says.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::addr_of_mut!(credentials).cast(),
            &mut size,
        )
    };
    (result == 0 && credentials.pid > 0).then_some(credentials.pid)
}

impl smithay::reexports::wayland_server::backend::ClientData for ClientState {}

/// Marks a surface whose panel role has been destroyed.
#[derive(Default)]
struct PanelGone(AtomicBool);

fn set_panel_gone(surface: &WlSurface, gone: bool) {
    with_states(surface, |states| {
        states.data_map.insert_if_missing_threadsafe(PanelGone::default);
        if let Some(mark) = states.data_map.get::<PanelGone>() {
            mark.0.store(gone, Ordering::Relaxed);
        }
    });
}

impl CompositorHandler for OdinState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        // Smithay 0.4 disconnects a program that commits a surface after closing its panel,
        // which every GTK panel and pop-up does: it clears the panel's settings and then
        // rejects the empty ones. This hook is added before Smithay's, so it runs first and
        // gives the check settings it accepts. Nothing is drawn from them.
        add_pre_commit_hook::<Self, _>(surface, |_, _, surface| {
            with_states(surface, |states| {
                if states.data_map.get::<PanelGone>().is_some_and(|mark| mark.0.load(Ordering::Relaxed)) {
                    states.cached_state.get::<LayerSurfaceCachedState>().pending().anchor = Anchor::all();
                }
            });
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.move_cursor_hotspot(surface);

        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            // Counted for window sharing, which copies a window again only once it has changed.
            crate::imagecopy::count_commit(&root);
            // Tell the window its contents changed, otherwise its size stays 0x0.
            if let Some(window) = self.window_for_surface(&root) {
                window.on_commit();
                self.apply_resize_anchor(&window);
                self.place_new_window(&window);
            }
        }

        // xdg-shell: the first configure is sent in reply to the first commit.
        if let Some(window) = self.window_for_surface(surface) {
            if let Some(toplevel) = window.toplevel() {
                if !toplevel.is_initial_configure_sent() {
                    toplevel.send_configure();
                }
            }
        }

        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let _ = popup.send_configure();
            }
        }

        // Panels, launcher, wallpaper: arrange now that anchors and size are known.
        for output in self.space.outputs().cloned().collect::<Vec<_>>() {
            let mut map = layer_map_for_output(&output);
            map.arrange();
            if let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL) {
                let sent = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<LayerSurfaceData>()
                        .is_some_and(|d| d.lock().unwrap().initial_configure_sent)
                });
                if !sent {
                    layer.layer_surface().send_configure();
                }
            }
        }

        self.refresh_focus();
    }
}

impl BufferHandler for OdinState {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for OdinState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for OdinState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<OdinState> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        // Clipboard follows keyboard focus.
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
    }
}

impl SelectionHandler for OdinState {
    type SelectionUserData = ();
}
impl DataDeviceHandler for OdinState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}
impl ClientDndGrabHandler for OdinState {
    // Without these the picture of what is being dragged was never drawn: files dragged out of
    // Files (or links out of a browser) moved invisibly.
    fn started(&mut self, _source: Option<WlDataSource>, icon: Option<WlSurface>, _seat: Seat<Self>) {
        // An offset the program gave with the picture's first buffer, before the drag began,
        // counts too (Qt holds the picture by the point that was pressed).
        self.drag_icon = icon.map(|surface| {
            let offset = smithay::wayland::compositor::with_states(&surface, |states| {
                states
                    .cached_state
                    .get::<smithay::wayland::compositor::SurfaceAttributes>()
                    .current()
                    .buffer_delta
                    .take()
                    .unwrap_or_default()
            });
            crate::state::DragIcon { surface, offset }
        });
    }

    fn dropped(&mut self, _target: Option<WlSurface>, _validated: bool, _seat: Seat<Self>) {
        self.drag_icon = None;
    }
}
impl ServerDndGrabHandler for OdinState {}
impl PrimarySelectionHandler for OdinState {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl DataControlHandler for OdinState {
    fn data_control_state(&self) -> &DataControlState {
        &self.data_control_state
    }
}

impl OutputHandler for OdinState {}

impl IdleInhibitHandler for OdinState {
    fn inhibit(&mut self, surface: WlSurface) {
        self.idle_inhibitors.push(surface);
    }
    fn uninhibit(&mut self, surface: WlSurface) {
        if let Some(index) = self.idle_inhibitors.iter().position(|s| s == &surface) {
            self.idle_inhibitors.remove(index);
        }
        // The countdown starts again from here.
        self.last_input = std::time::Instant::now();
    }
}

impl XdgShellHandler for OdinState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface);
        let location = self.next_window_location();
        self.space.map_element(window.clone(), location, true);
        self.focus_window(&window);
        self.unplaced.push(window);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            if OdinState::is_toast_window(&window) {
                let size = window.geometry().size;
                if size.w > 0 && size.h > 0 {
                    self.unplaced.retain(|w| w != &window);
                    self.place_toast_window(&window);
                } else {
                    // Title arrived before the first buffer: keep it in `unplaced` so
                    // `place_new_window()` places it once sized, and drop focus right away.
                    window.set_activated(false);
                    let previous = self.next_focus();
                    match previous {
                        Some(prev) => self.focus_window(&prev),
                        None => self.focus_surface(None),
                    }
                }
            }
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.minimize(&window);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let mut was_toast = false;
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            was_toast = OdinState::is_toast_window(&window);
            self.space.unmap_elem(&window);
        }
        if was_toast {
            self.reflow_toasts();
        }
        self.maximized.retain(|(w, _)| w.toplevel() != Some(&surface));
        self.fullscreen.retain(|(w, _)| w.toplevel() != Some(&surface));
        self.minimized.retain(|(w, _)| w.toplevel() != Some(&surface));
        self.stash.retain(|s| s.window.toplevel() != Some(&surface));
        self.tiled.retain(|(w, _)| w.toplevel() != Some(&surface));
        self.always_on_top.retain(|w| w.toplevel() != Some(&surface));
        self.all_workspaces.retain(|w| w.toplevel() != Some(&surface));
        self.unplaced.retain(|w| w.toplevel() != Some(&surface));
        let top = self.next_focus();
        match top {
            Some(window) => self.focus_window(&window),
            None => self.focus_surface(None),
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain(&surface);
        if let Err(e) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!("could not track popup: {e}");
        }
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain(&surface);
        surface.send_repositioned(token);
    }

    // No exclusive popup grab yet; clicking outside a menu closes it (see input.rs).
    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    // Dragging a title bar drawn by the application.
    fn move_request(&mut self, surface: ToplevelSurface, _seat: WlSeat, serial: Serial) {
        let Some((start_data, window)) = self.client_grab_start(&surface, serial) else { return };
        let window_start = self.space.element_location(&window).unwrap_or_default();
        self.start_window_grab(start_data, window, GrabKind::Move { window_start }, serial);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: WlSeat,
        serial: Serial,
        edge: xdg_toplevel::ResizeEdge,
    ) {
        use xdg_toplevel::ResizeEdge as E;
        let Some((start_data, window)) = self.client_grab_start(&surface, serial) else { return };
        let edges = Edges {
            left: matches!(edge, E::Left | E::TopLeft | E::BottomLeft),
            right: matches!(edge, E::Right | E::TopRight | E::BottomRight),
            top: matches!(edge, E::Top | E::TopLeft | E::TopRight),
            bottom: matches!(edge, E::Bottom | E::BottomLeft | E::BottomRight),
        };
        let size_start = window.geometry().size;
        if let Some(location) = self.space.element_location(&window) {
            self.resize_anchor = Some((
                window.clone(),
                edges.left.then(|| location.x + size_start.w),
                edges.top.then(|| location.y + size_start.h),
            ));
        }
        self.start_window_grab(start_data, window, GrabKind::Resize { size_start, edges }, serial);
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        match self.window_for_surface(surface.wl_surface()) {
            Some(window) if !self.maximized.iter().any(|(w, _)| w == &window) => self.toggle_maximize(&window),
            _ => {
                surface.send_configure();
            }
        }
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, output: Option<WlOutput>) {
        let output = output.as_ref().and_then(smithay::output::Output::from_resource);
        match self.window_for_surface(surface.wl_surface()) {
            Some(window) => self.set_fullscreen(&window, output),
            None => {
                surface.send_configure();
            }
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.unset_fullscreen(&window);
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            if self.maximized.iter().any(|(w, _)| w == &window) {
                self.toggle_maximize(&window);
            }
        }
    }
}

impl XdgDecorationHandler for OdinState {
    // Odin does not draw title bars yet, so ask applications to draw their own.
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        toplevel.with_pending_state(|state| state.decoration_mode = Some(DecorationMode::ClientSide));
    }
    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        self.new_decoration(toplevel.clone());
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }
    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, DecorationMode::ClientSide);
    }
}

impl WlrLayerShellHandler for OdinState {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(&mut self, surface: WlrSurface, output: Option<WlOutput>, _layer: Layer, namespace: String) {
        set_panel_gone(surface.wl_surface(), false);
        let asked = output.as_ref().and_then(smithay::output::Output::from_resource);
        let layer = LayerSurface::new(surface, namespace);
        if asked.is_none() {
            self.floating_layers.push(layer.clone());
        }
        if let Some(out) = asked.or_else(|| self.primary_output()) {
            let mut map = layer_map_for_output(&out);
            if let Err(e) = map.map_layer(&layer) {
                tracing::warn!("could not map layer surface: {e}");
            }
        }
    }

    // Menus and tooltips that belong to the dock or another panel.
    fn new_popup(&mut self, _parent: WlrSurface, popup: PopupSurface) {
        // The panel is only known as the popup's parent from this point on.
        self.unconstrain(&popup);
        if let Err(e) = self.popups.track_popup(PopupKind::Xdg(popup)) {
            tracing::warn!("could not track panel popup: {e}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrSurface) {
        set_panel_gone(surface.wl_surface(), true);
        self.floating_layers.retain(|l| l.layer_surface() != &surface);
        for output in self.space.outputs().cloned().collect::<Vec<_>>() {
            let mut map = layer_map_for_output(&output);
            let layer = map.layers().find(|l| l.layer_surface() == &surface).cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
            }
        }
        self.refresh_focus();
    }
}

impl OdinState {
    /// Keep a menu or tooltip on the screen: flip or slide it as far as its client allows.
    fn unconstrain(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else { return };
        let window = self
            .space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &root));
        // The parent's place, and the screen it is on.
        let found = match window {
            Some(window) => self
                .space
                .element_location(window)
                .zip(self.output_of_window(window).and_then(|o| self.space.output_geometry(&o))),
            None => self.space.outputs().find_map(|output| {
                let screen = self.space.output_geometry(output)?;
                let map = layer_map_for_output(output);
                let layer = map.layers().find(|l| l.wl_surface() == &root)?;
                Some((map.layer_geometry(layer)?.loc + screen.loc, screen))
            }),
        };
        let Some((root_location, screen)) = found else { return };

        // The screen, measured from the popup's parent.
        let mut target = screen;
        target.loc -= root_location + get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// Check that a client asking for a drag really has a button held on that window.
    fn client_grab_start(&self, surface: &ToplevelSurface, serial: Serial) -> Option<(GrabStartData<OdinState>, Window)> {
        let pointer = self.seat.get_pointer()?;
        if !pointer.has_grab(serial) {
            return None;
        }
        let start_data = pointer.grab_start_data()?;
        let (focus, _) = start_data.focus.as_ref()?;
        if !focus.id().same_client_as(&surface.wl_surface().id()) {
            return None;
        }
        let window = self.window_for_surface(surface.wl_surface())?;
        // A fullscreen window is not for dragging.
        (!self.is_fullscreen(&window)).then_some((start_data, window))
    }

    fn start_window_grab(&mut self, start_data: GrabStartData<OdinState>, window: Window, kind: GrabKind, serial: Serial) {
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.set_grab(self, WindowGrab { start_data, window, kind, resized_to: None }, serial, Focus::Clear);
        }
    }
}

delegate_compositor!(OdinState);
delegate_shm!(OdinState);
delegate_seat!(OdinState);
delegate_data_device!(OdinState);
delegate_primary_selection!(OdinState);
smithay::delegate_data_control!(OdinState);
delegate_output!(OdinState);
delegate_xdg_shell!(OdinState);
delegate_xdg_decoration!(OdinState);
delegate_layer_shell!(OdinState);
delegate_idle_inhibit!(OdinState);
