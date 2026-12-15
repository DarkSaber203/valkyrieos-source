//! What games, video and X11 programs need on top of the basic window protocols:
//! pictures drawn on the graphics card, cropping and stretching, exact frame timing,
//! a pointer that can be held still or fenced in, and asking for attention, and the exact
//! (fractional) scale of the screen a surface is on.

use std::time::Duration;

use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    delegate_dmabuf, delegate_pointer_constraints, delegate_presentation, delegate_relative_pointer,
    delegate_input_method_manager, delegate_text_input_manager, delegate_viewporter,
    delegate_fractional_scale, delegate_virtual_keyboard_manager, delegate_xdg_activation,
    desktop::{layer_map_for_output, PopupManager},
    input::pointer::PointerHandle,
    output::Output,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Client, DisplayHandle},
    utils::{Logical, Point, Rectangle},
    wayland::{
        compositor::{with_states, with_surface_tree_downward, TraversalAction},
        fractional_scale::{with_fractional_scale, FractionalScaleHandler, FractionalScaleManagerState},
        input_method::{InputMethodHandler, InputMethodManagerState, PopupSurface},
        text_input::TextInputManagerState,
        virtual_keyboard::VirtualKeyboardManagerState,
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        pointer_constraints::{
            with_pointer_constraint, PointerConstraint, PointerConstraintsHandler, PointerConstraintsState,
        },
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        viewporter::ViewporterState,
        xdg_activation::{XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData},
    },
};

use crate::state::OdinState;

/// How old a request for attention may be and still bring a window forward.
const ACTIVATION_PATIENCE: Duration = Duration::from_secs(10);

#[allow(dead_code)] // some protocol states only need to be kept alive
pub struct Protocols {
    pub dmabuf: DmabufState,
    /// Buffers a program wants to share, waiting for the renderer, which the main loop owns.
    pub imports: Vec<(Dmabuf, ImportNotifier)>,
    viewporter: ViewporterState,
    presentation: PresentationState,
    relative_pointer: RelativePointerManagerState,
    pointer_constraints: PointerConstraintsState,
    activation: XdgActivationState,
    input_method: InputMethodManagerState,
    text_input: TextInputManagerState,
    virtual_keyboard: VirtualKeyboardManagerState,
    fractional_scale: FractionalScaleManagerState,
    /// The candidate list an input method (fcitx5) shows beside the text cursor.
    pub im_popups: Vec<PopupSurface>,
    /// Pictures of a screen that programs are waiting for.
    pub copies: Vec<crate::screencopy::Copy>,
    /// Screen and window sharing (`ext-image-copy-capture`): open sessions and waiting frames.
    pub capture_sessions: Vec<std::sync::Arc<std::sync::Mutex<crate::imagecopy::Session>>>,
    pub captures: Vec<crate::imagecopy::Capture>,
    /// Graphics-card buffers screen sharing may draw into (None until the card is known, or when
    /// it cannot share buffers).
    pub capture_dmabuf: Option<crate::imagecopy::DmabufTarget>,
    /// The window list for sharing a single window, and each listed window's surface.
    pub toplevel_list: smithay::wayland::foreign_toplevel_list::ForeignToplevelListState,
    pub toplevels: Vec<(WlSurface, smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle)>,
}

impl Protocols {
    /// Everything except buffer sharing, which is only offered once the graphics card is known.
    pub fn new(display: &DisplayHandle) -> Self {
        Self {
            dmabuf: DmabufState::new(),
            imports: Vec::new(),
            copies: Vec::new(),
            capture_sessions: Vec::new(),
            captures: Vec::new(),
            capture_dmabuf: None,
            toplevel_list: smithay::wayland::foreign_toplevel_list::ForeignToplevelListState::new::<OdinState>(display),
            toplevels: Vec::new(),
            viewporter: ViewporterState::new::<OdinState>(display),
            presentation: PresentationState::new::<OdinState>(display, libc::CLOCK_MONOTONIC as u32),
            relative_pointer: RelativePointerManagerState::new::<OdinState>(display),
            pointer_constraints: PointerConstraintsState::new::<OdinState>(display),
            activation: XdgActivationState::new::<OdinState>(display),
            // Anything that is an input method can read every key typed, so only the
            // programs below are offered the protocols that let it.
            input_method: InputMethodManagerState::new::<OdinState, _>(display, is_input_method),
            text_input: TextInputManagerState::new::<OdinState>(display),
            virtual_keyboard: VirtualKeyboardManagerState::new::<OdinState, _>(display, is_input_method),
            fractional_scale: FractionalScaleManagerState::new::<OdinState>(display),
            im_popups: Vec::new(),
        }
    }
}

/// Programs trusted to act as an input method or an on-screen keyboard.
const INPUT_METHODS: [&str; 7] =
    ["fcitx5", "ibus-daemon", "ibus-ui-gtk3", "ibus-ui-wayland", "wvkbd-mobintl", "squeekboard", "maliit-keyboard"];

/// Whether the name of a program (as in /proc/<pid>/comm) is one of those.
fn trusted_input_method(name: &str) -> bool {
    INPUT_METHODS.contains(&name.trim())
}

/// Asked while the display is locked, so this must not call back into it: the program's process
/// number was noted when it connected.
fn is_input_method(client: &Client) -> bool {
    let Some(pid) = client.get_data::<crate::handlers::ClientState>().and_then(|state| state.pid) else {
        return false;
    };
    std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| trusted_input_method(&name))
}

/// The window's own surface, for a text field that sits in a sub-surface of it.
pub fn root_surface(surface: &WlSurface) -> WlSurface {
    let mut root = surface.clone();
    while let Some(parent) = smithay::wayland::compositor::get_parent(&root) {
        root = parent;
    }
    root
}

impl InputMethodHandler for OdinState {
    fn new_popup(&mut self, surface: PopupSurface) {
        self.protocols.im_popups.push(surface);
    }

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        self.protocols.im_popups.retain(|p| *p != surface);
    }

    fn popup_repositioned(&mut self, _surface: PopupSurface) {}

    /// Where the window a text field is in sits, measured from its surface's top left corner.
    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        self.window_for_surface(&root_surface(parent))
            .and_then(|window| {
                let location = self.space.element_location(&window)?;
                let geometry = window.geometry();
                Some(Rectangle::new(location - geometry.loc, geometry.size))
            })
            .unwrap_or_default()
    }
}

impl DmabufHandler for OdinState {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.protocols.dmabuf
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        self.protocols.imports.push((dmabuf, notifier));
    }
}

impl PointerConstraintsHandler for OdinState {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        // A program may only hold the pointer while the pointer is already on it.
        if pointer.current_focus().as_ref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |constraint| {
                if let Some(constraint) = constraint {
                    constraint.activate();
                }
            });
        }
    }

    fn cursor_position_hint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>, location: Point<f64, Logical>) {
        // Where the program would like the pointer to reappear once it lets go.
        let locked = with_pointer_constraint(surface, pointer, |constraint| {
            constraint.is_some_and(|c| c.is_active() && matches!(&*c, PointerConstraint::Locked(_)))
        });
        if !locked {
            return;
        }
        if let Some((under, origin)) = self.surface_under(pointer.current_location()) {
            if &under == surface {
                pointer.set_location(self.clamp_to_outputs(origin + location));
            }
        }
    }
}

impl XdgActivationHandler for OdinState {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    fn request_activation(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData, surface: WlSurface) {
        if data.timestamp.elapsed() > ACTIVATION_PATIENCE || self.is_locked() {
            return;
        }
        let hidden = self
            .minimized
            .iter()
            .position(|(w, _)| w.toplevel().is_some_and(|t| t.wl_surface() == &surface));
        if let Some(index) = hidden {
            self.restore(index);
        } else if let Some(window) = self.window_for_surface(&surface) {
            self.focus_window(&window);
        }
    }
}

/// What a held or fenced-in pointer is allowed to do.
pub enum Hold {
    Free,
    /// The pointer stays where it is; the program still hears how far the mouse moved.
    Locked,
    /// The pointer may move, but not off this surface.
    Confined { surface: WlSurface, origin: Point<f64, Logical>, region: Option<smithay::wayland::compositor::RegionAttributes> },
}

impl OdinState {
    /// Whether a program is holding the pointer where it is now.
    pub fn pointer_hold(&self, pointer: &PointerHandle<OdinState>) -> Hold {
        let location = pointer.current_location();
        // Anything drawn over the program (the launcher, say) ends the hold.
        let Some((surface, origin)) = self.surface_under(location) else { return Hold::Free };
        if pointer.current_focus().as_ref() != Some(&surface) {
            return Hold::Free;
        }
        with_pointer_constraint(&surface, pointer, |constraint| {
            let Some(constraint) = constraint else { return Hold::Free };
            if !constraint.is_active() {
                return Hold::Free;
            }
            if constraint.region().is_some_and(|r| !r.contains((location - origin).to_i32_round::<i32>())) {
                return Hold::Free;
            }
            match &*constraint {
                PointerConstraint::Locked(_) => Hold::Locked,
                PointerConstraint::Confined(_) => {
                    Hold::Confined { surface: surface.clone(), origin, region: constraint.region().cloned() }
                }
            }
        })
    }

    /// Start a hold that was waiting for the pointer to arrive.
    pub fn engage_pointer_hold(&self, pointer: &PointerHandle<OdinState>) {
        let location = pointer.current_location();
        let Some((surface, origin)) = self.surface_under(location) else { return };
        if pointer.current_focus().as_ref() != Some(&surface) {
            return;
        }
        with_pointer_constraint(&surface, pointer, |constraint| {
            let Some(constraint) = constraint else { return };
            let inside = constraint.region().is_none_or(|r| r.contains((location - origin).to_i32_round::<i32>()));
            if !constraint.is_active() && inside {
                constraint.activate();
            }
        });
    }
}

/// Programs that ask learn the scale of the main screen at once; the screen they turn out to be
/// on corrects it before they are drawn (see `tell_scales`).
impl FractionalScaleHandler for OdinState {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self.primary.as_ref().map_or(1.0, |o| o.current_scale().fractional_scale());
        with_states(&surface, |states| with_fractional_scale(states, |f| f.set_preferred_scale(scale)));
    }
}

/// Tell the surfaces on a screen its exact scale, 1.25 at 125%. Without this, programs only learn
/// it rounded up (2), draw twice the size and are shrunk, and Qt does not follow a change of scale
/// while a window is open: it draws for the new scale but labels the picture with the old one.
/// Only a change is sent, so this is cheap to do for every frame.
pub fn tell_scales(state: &OdinState, output: &Output) {
    let scale = output.current_scale().fractional_scale();
    let tell = |surface: &WlSurface| {
        let popups = PopupManager::popups_for_surface(surface).map(|(popup, _)| popup.wl_surface().clone());
        for surface in std::iter::once(surface.clone()).chain(popups) {
            with_surface_tree_downward(
                &surface,
                (),
                |_, _, _| TraversalAction::DoChildren(()),
                |_, states, _| with_fractional_scale(states, |f| f.set_preferred_scale(scale)),
                |_, _, _| true,
            );
        }
    };
    for layer in layer_map_for_output(output).layers() {
        tell(layer.wl_surface());
    }
    for window in state.space.elements() {
        if state.output_of_window(window).as_ref() == Some(output) {
            if let Some(toplevel) = window.toplevel() {
                tell(toplevel.wl_surface());
            }
        }
    }
    if let Some(lock) = state.lock_surface_for(output) {
        tell(&lock);
    }
}

delegate_dmabuf!(OdinState);
delegate_fractional_scale!(OdinState);
delegate_viewporter!(OdinState);
delegate_presentation!(OdinState);
delegate_relative_pointer!(OdinState);
delegate_pointer_constraints!(OdinState);
delegate_xdg_activation!(OdinState);
delegate_input_method_manager!(OdinState);
delegate_text_input_manager!(OdinState);
delegate_virtual_keyboard_manager!(OdinState);

#[cfg(test)]
mod tests {
    use super::trusted_input_method;

    #[test]
    fn only_known_input_methods_are_trusted() {
        assert!(trusted_input_method("fcitx5\n"));
        assert!(trusted_input_method("squeekboard"));
        assert!(!trusted_input_method("firefox"));
        assert!(!trusted_input_method(""));
    }
}
