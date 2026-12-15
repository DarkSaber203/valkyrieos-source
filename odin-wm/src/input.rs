//! Keyboard and pointer input, focus rules and keybinds.


use std::time::Duration;

use smithay::{
    input::pointer::CursorImageStatus,
    utils::{Clock, IsAlive, Monotonic},
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent, GestureSwipeUpdateEvent,
        InputBackend, InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
        PointerMotionEvent,
    },
    desktop::{layer_map_for_output, utils::under_from_surface_tree, PopupManager, Window, WindowSurfaceType},
    input::{
        keyboard::{FilterResult, Keysym},
        pointer::{AxisFrame, ButtonEvent, Focus, GrabStartData, MotionEvent, RelativeMotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::get_parent,
        shell::wlr_layer::{KeyboardInteractivity, Layer},
    },
};

use crate::{
    grabs::{Edges, GrabKind, WindowGrab},
    protocols::Hold,
    state::OdinState,
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

/// Wake a resident panel over its Unix socket, falling back to spawning it if not running yet.
fn wake_panel(socket: &str, message: &str, program: &str, args: &[&str]) {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let path = std::path::PathBuf::from(dir).join(format!("valkyrie-{socket}.sock"));
        if let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&path) {
            use std::io::Write;
            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = stream.write_all(message.as_bytes());
            return;
        }
    }
    crate::spawn(program, args);
}

enum Action {
    Terminal,
    Files,
    Settings,
    Minimize,
    Lock,
    Hud,
    Monitor,
    Picker,
    Osd(&'static str, &'static str),
    /// Tell whatever is playing to play, pause or skip.
    Media(&'static str),
    Shell(&'static str),
    Close,
    Maximize,
    Fullscreen,
    /// "screen", "area" or "window".
    Screenshot(&'static str),
    Clipboard,
    /// Switch Orca on or off.
    ScreenReader,
    /// Quick Search.
    Search,
    /// A new note in a small window.
    Note,
    Emoji,
    /// Start or stop recording the screen: `toggle-area` or `toggle-screen`.
    Record(&'static str),
    Overview,
    /// Go to workspace N (from 0), or send the front window there.
    Workspace(usize),
    SendTo(usize),
    /// One workspace along, wrapping at the ends.
    WorkspaceStep(i32),
    Snap(crate::workspaces::Snap),
    Lower,
    NextWindow,
    /// Alt+Tab: begin (going backwards or not), move on, or give up.
    SwitcherStart(bool),
    SwitcherStep(bool),
    SwitcherCancel,
    SwitchVt(i32),
    Quit,
}

pub fn handle_input<B: InputBackend>(state: &mut OdinState, event: InputEvent<B>) {
    if !matches!(event, InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }) {
        state.last_input = std::time::Instant::now();
    }
    match event {
        InputEvent::Keyboard { event } => keyboard::<B>(state, event),
        InputEvent::PointerMotion { event } => {
            let Some(pointer) = state.seat.get_pointer() else { return };
            let hold = state.pointer_hold(&pointer);
            let location = state.clamp_to_outputs(pointer.current_location() + event.delta());
            // How far the mouse moved goes to whatever has the pointer now.
            let under = state.surface_under(pointer.current_location());
            pointer.relative_motion(
                state,
                under.clone(),
                &RelativeMotionEvent {
                    delta: event.delta(),
                    delta_unaccel: event.delta_unaccel(),
                    utime: event.time(),
                },
            );
            let held = match hold {
                Hold::Free => false,
                Hold::Locked => true,
                Hold::Confined { surface, origin, region } => {
                    state.surface_under(location).is_none_or(|(s, _)| s != surface)
                        || region.is_some_and(|r| !r.contains((location - origin).to_i32_round::<i32>()))
                }
            };
            if held {
                pointer.frame(state);
            } else {
                move_pointer(state, location, event.time_msec());
                state.engage_pointer_hold(&pointer);
            }
        }
        // Tablets, touchscreens and QEMU's usb-tablet report absolute positions.
        InputEvent::PointerMotionAbsolute { event } => {
            let Some(output) = state.primary_output() else { return };
            let Some(geo) = state.space.output_geometry(&output) else { return };
            // The device reports a place on the panel, which may be turned.
            let transform = output.current_transform();
            let panel = transform.invert().transform_size(geo.size);
            let on_panel = event.position_transformed(panel);
            let location = transform.transform_point_in(on_panel, &panel.to_f64()) + geo.loc.to_f64();
            let location = state.clamp_to_outputs(location);
            let Some(pointer) = state.seat.get_pointer() else { return };
            if !matches!(state.pointer_hold(&pointer), Hold::Locked) {
                move_pointer(state, location, event.time_msec());
                state.engage_pointer_hold(&pointer);
            }
        }
        // Three or four fingers belong to Odin: workspaces and the overview.
        InputEvent::GestureSwipeBegin { event } => state.gesture.begin(event.fingers()),
        InputEvent::GestureSwipeUpdate { event } => {
            if let Some(swipe) = state.gesture.update(event.delta_x(), event.delta_y()) {
                if state.prefs.touchpad_gestures && !state.is_locked() {
                    swiped(state, swipe);
                }
            }
        }
        InputEvent::GestureSwipeEnd { .. } => state.gesture.end(),
        InputEvent::PointerButton { event } => button::<B>(state, event),
        InputEvent::PointerAxis { event } => axis::<B>(state, event),
        _ => {}
    }
}

/// What a three-finger swipe does.
fn swiped(state: &mut OdinState, swipe: crate::gestures::Swipe) {
    use crate::gestures::Swipe;
    let step = match swipe {
        // Content moves with the fingers, so a swipe to the left brings the workspace on the right.
        Swipe::Left => 1,
        Swipe::Right => -1,
        Swipe::Up => {
            crate::spawn("valkyrie-overview", &[]);
            return;
        }
        Swipe::Down => return,
    };
    let n = (state.workspace as i32 + step).rem_euclid(crate::workspaces::COUNT as i32) as usize;
    state.switch_workspace(n);
    crate::spawn("valkyrie-osd", &["workspace", &(n + 1).to_string()]);
}

fn move_pointer(state: &mut OdinState, location: Point<f64, Logical>, time: u32) {
    let Some(pointer) = state.seat.get_pointer() else { return };
    let under = state.surface_under(location);
    state.pointer_told = under.as_ref().map(|(_, origin)| location - *origin);
    pointer.motion(
        state,
        under,
        &MotionEvent {
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time,
        },
    );
    pointer.frame(state);
}

fn keyboard<B: InputBackend>(state: &mut OdinState, event: B::KeyboardKeyEvent) {
    let Some(keyboard) = state.seat.get_keyboard() else { return };
    let serial = SERIAL_COUNTER.next_serial();
    let time = event.time_msec();
    let code = event.key_code();
    let pressed = event.state() == KeyState::Pressed;
    let key = u32::from(code);

    // Ignore a bounced physical key as a whole press/release pair before XKB sees it.
    if pressed
        && state.prefs.bounce_keys
        && state.bounce_key_releases.get(&key).is_some_and(|last| last.elapsed() < Duration::from_millis(300))
    {
        state.suppressed_keys.insert(key);
        return;
    }

    let action = keyboard.input::<Option<Action>, _>(
        state,
        code,
        event.state(),
        serial,
        time,
        |state, modifiers, handle| {
            if !pressed {
                // Releases for keybinds or bounced presses have no matching XKB press.
                if state.suppressed_keys.remove(&key) {
                    return FilterResult::Intercept(None);
                }
                if state.prefs.bounce_keys {
                    state.bounce_key_releases.insert(key, std::time::Instant::now());
                    if state.bounce_key_releases.len() > 1024 {
                        state.bounce_key_releases.retain(|_, released| released.elapsed() < Duration::from_secs(1));
                    }
                }
                // Letting go of Alt is what chooses the window in Alt+Tab. The release still goes on
                // to the program, which saw Alt go down.
                if state.switcher.is_some()
                    && (matches!(handle.modified_sym(), Keysym::Alt_L | Keysym::Alt_R) || !modifiers.alt)
                {
                    state.switcher_commit = true;
                }
                return FilterResult::Forward;
            }

            let sym = handle.modified_sym();
            let vt_first = Keysym::XF86_Switch_VT_1.raw();
            let vt_last = Keysym::XF86_Switch_VT_12.raw();

            let action = if (vt_first..=vt_last).contains(&sym.raw()) {
                Some(Action::SwitchVt((sym.raw() - vt_first + 1) as i32))
            } else if state.is_locked() {
                // No shortcuts while locked, not even logging out: that would skip the password.
                // Pausing music is the exception.
                media_key(sym).filter(|action| matches!(action, Action::Media(_)))
            } else if let Some(media) = media_key(sym) {
                Some(media)
            } else if modifiers.ctrl && modifiers.alt && sym == Keysym::BackSpace {
                Some(Action::Quit)
            } else if state.capturing_keys() {
                None
            } else if state.switcher.is_some() && sym == Keysym::Escape {
                Some(Action::SwitcherCancel)
            } else if state.switcher.is_some() && matches!(sym, Keysym::Left | Keysym::Right) {
                Some(Action::SwitcherStep(sym == Keysym::Right))
            } else if modifiers.alt && !modifiers.logo && !modifiers.ctrl && matches!(sym, Keysym::Tab | Keysym::ISO_Left_Tab) {
                let backwards = modifiers.shift || sym == Keysym::ISO_Left_Tab;
                Some(if state.switcher.is_some() {
                    Action::SwitcherStep(!backwards)
                } else {
                    Action::SwitcherStart(backwards)
                })
            } else if sym == Keysym::Print || sym == Keysym::Sys_Req {
                // Alt turns Print into SysRq on most keyboards.
                Some(Action::Screenshot(if modifiers.alt {
                    "window"
                } else if modifiers.shift {
                    "area"
                } else {
                    "screen"
                }))
            } else if modifiers.logo && modifiers.ctrl && matches!(sym, Keysym::Left | Keysym::Right) {
                Some(Action::WorkspaceStep(if sym == Keysym::Left { -1 } else { 1 }))
            } else if let Some(action) = {
                // The keys are named by what is printed on them, whatever the layout.
                let key = handle.raw_latin_sym_or_raw_current_sym().unwrap_or(sym).raw();
                state.binds.find(modifiers.logo, modifiers.ctrl, modifiers.alt, modifiers.shift, key).and_then(bound_action)
            } {
                Some(action)
            } else if modifiers.logo {
                match sym {
                    Keysym::_1 | Keysym::_2 | Keysym::_3 | Keysym::_4 => {
                        Some(Action::Workspace((sym.raw() - Keysym::_1.raw()) as usize))
                    }
                    // The same keys with Shift held.
                    Keysym::exclam => Some(Action::SendTo(0)),
                    Keysym::at => Some(Action::SendTo(1)),
                    Keysym::numbersign => Some(Action::SendTo(2)),
                    Keysym::dollar => Some(Action::SendTo(3)),
                    _ => None,
                }
            } else {
                None
            };

            match action {
                Some(action) => {
                    state.suppressed_keys.insert(key);
                    FilterResult::Intercept(Some(action))
                }
                None => FilterResult::Forward,
            }
        },
    );

    // Alt was let go during Alt+Tab.
    if std::mem::take(&mut state.switcher_commit) {
        crate::ipc::end_switcher(state, true);
    }

    // Actions run after the keyboard handler returns, because some of them change keyboard focus.
    match action.flatten() {
        Some(Action::SwitcherStart(backwards)) => crate::ipc::start_switcher(state, backwards),
        Some(Action::SwitcherStep(forwards)) => crate::ipc::step_switcher(state, forwards),
        Some(Action::SwitcherCancel) => crate::ipc::end_switcher(state, false),
        Some(Action::Terminal) => crate::spawn("valkyrie-terminal", &[]),
        Some(Action::Files) => crate::spawn("valkyrie-files", &[]),
        Some(Action::Shell(message)) if state.legacy_shell => {
            let script = format!("{}/scripts/ipc-send.sh", state.shell_dir);
            crate::spawn(&script, &[message]);
        }
        Some(Action::Shell("launcher")) => wake_panel("launcher", "apps", "valkyrie-launcher", &[]),
        Some(Action::Shell("power")) => wake_panel("launcher", "power", "valkyrie-launcher", &["--power"]),
        Some(Action::Lock) => state.start_locker(),
        Some(Action::Hud) => crate::spawn("valkyrie-hud", &[]),
        Some(Action::Monitor) => crate::spawn("valkyrie-monitor", &[]),
        Some(Action::Picker) => crate::spawn("valkyrie-picker", &[]),
        Some(Action::Osd(what, change)) => crate::spawn("valkyrie-osd", &[what, change]),
        Some(Action::Media(command)) => crate::spawn("playerctl", &[command]),
        Some(Action::Shell(other)) => tracing::warn!("{other} is not available"),
        Some(Action::Settings) => crate::spawn("valkyrie-settings", &[]),
        Some(Action::Minimize) => {
            if let Some(window) = state.focused_window() {
                state.minimize(&window);
            }
        }
        Some(Action::Close) => {
            if let Some(toplevel) = state.focused_window().and_then(|w| w.toplevel().cloned()) {
                toplevel.send_close();
            }
        }
        Some(Action::Maximize) => {
            if let Some(window) = state.focused_window() {
                state.toggle_maximize(&window);
            }
        }
        Some(Action::Fullscreen) => {
            if let Some(window) = state.focused_window() {
                state.toggle_fullscreen(&window);
            }
        }
        Some(Action::Screenshot("window")) => {
            let place = state.focused_window().and_then(|w| {
                let corner = state.space.element_location(&w)?;
                let size = w.geometry().size;
                Some(format!("{},{} {}x{}", corner.x, corner.y, size.w, size.h))
            });
            match place {
                Some(place) => crate::spawn("valkyrie-screenshot", &["window", &place]),
                None => crate::spawn("valkyrie-screenshot", &["screen"]),
            }
        }
        Some(Action::Screenshot(what)) => crate::spawn("valkyrie-screenshot", &[what]),
        Some(Action::Clipboard) => crate::spawn("valkyrie-clipboard", &[]),
        Some(Action::ScreenReader) => crate::spawn("valkyrie-accessibility", &["toggle"]),
        Some(Action::Search) => crate::spawn("valkyrie-search", &[]),
        Some(Action::Note) => crate::spawn("valkyrie-notes", &["--quick"]),
        Some(Action::Emoji) => crate::spawn("valkyrie-emoji", &[]),
        Some(Action::Record(how)) => crate::spawn("valkyrie-record", &[how]),
        Some(Action::Overview) => crate::spawn("valkyrie-overview", &[]),
        Some(Action::Workspace(n)) => {
            state.switch_workspace(n);
            crate::spawn("valkyrie-osd", &["workspace", &(n + 1).to_string()]);
        }
        Some(Action::WorkspaceStep(step)) => {
            let n = (state.workspace as i32 + step).rem_euclid(crate::workspaces::COUNT as i32) as usize;
            state.switch_workspace(n);
            crate::spawn("valkyrie-osd", &["workspace", &(n + 1).to_string()]);
        }
        Some(Action::SendTo(n)) => {
            if let Some(window) = state.focused_window() {
                state.send_to_workspace(&window, n);
            }
        }
        Some(Action::Snap(snap)) => {
            if let Some(window) = state.focused_window() {
                state.snap_window(&window, snap, None);
            }
        }
        Some(Action::Lower) => {
            if let Some(window) = state.focused_window() {
                state.lower_window(&window);
            }
        }
        Some(Action::NextWindow) => {
            // The first listed element is the bottom of the stack; bring it to the top.
            let bottom = state.space.elements().find(|w| OdinState::is_listed(w)).cloned();
            if let Some(window) = bottom {
                state.focus_window(&window);
            }
        }
        Some(Action::SwitchVt(vt)) => state.pending_vt = Some(vt),
        Some(Action::Quit) => state.running = false,
        None => {}
    }
}

/// What a shortcut from `binds.rs` does.
fn bound_action(id: &str) -> Option<Action> {
    use crate::workspaces::Snap;
    Some(match id {
        "terminal" => Action::Terminal,
        "files" => Action::Files,
        "settings" => Action::Settings,
        "launcher" => Action::Shell("launcher"),
        "search" => Action::Search,
        "note" => Action::Note,
        "emoji" => Action::Emoji,
        "record_area" => Action::Record("toggle-area"),
        "record_screen" => Action::Record("toggle-screen"),
        "clipboard" => Action::Clipboard,
        "overview" => Action::Overview,
        "power" => Action::Shell("power"),
        "lock" => Action::Lock,
        "close" => Action::Close,
        "maximize" => Action::Maximize,
        "fullscreen" => Action::Fullscreen,
        "minimize" => Action::Minimize,
        "next_window" => Action::NextWindow,
        "snap_left" => Action::Snap(Snap::Left),
        "snap_right" => Action::Snap(Snap::Right),
        "snap_whole" => Action::Snap(Snap::Whole),
        "snap_third_left" => Action::Snap(Snap::ThirdLeft),
        "snap_third_middle" => Action::Snap(Snap::ThirdMiddle),
        "snap_third_right" => Action::Snap(Snap::ThirdRight),
        "snap_two_left" => Action::Snap(Snap::TwoThirdsLeft),
        "snap_two_right" => Action::Snap(Snap::TwoThirdsRight),
        "lower" => Action::Lower,
        "screenshot_area" => Action::Screenshot("area"),
        "screenshot_edit" => Action::Screenshot("edit"),
        "colour_picker" => Action::Picker,
        "hud" => Action::Hud,
        "monitor" => Action::Monitor,
        "screen_reader" => Action::ScreenReader,
        _ => return None,
    })
}

fn media_key(sym: Keysym) -> Option<Action> {
    Some(match sym {
        Keysym::XF86_AudioRaiseVolume => Action::Osd("volume", "up"),
        Keysym::XF86_AudioLowerVolume => Action::Osd("volume", "down"),
        Keysym::XF86_AudioMute => Action::Osd("volume", "mute"),
        Keysym::XF86_MonBrightnessUp => Action::Osd("brightness", "up"),
        Keysym::XF86_MonBrightnessDown => Action::Osd("brightness", "down"),
        Keysym::XF86_AudioPlay | Keysym::XF86_AudioPause => Action::Media("play-pause"),
        Keysym::XF86_AudioStop => Action::Media("stop"),
        Keysym::XF86_AudioNext => Action::Media("next"),
        Keysym::XF86_AudioPrev => Action::Media("previous"),
        _ => return None,
    })
}

fn button<B: InputBackend>(state: &mut OdinState, event: B::PointerButtonEvent) {
    let Some(pointer) = state.seat.get_pointer() else { return };
    let serial = SERIAL_COUNTER.next_serial();
    let button = event.button_code();
    let pressed = event.state() == ButtonState::Pressed;
    let location = pointer.current_location();
    if pressed {
        log_click(state, &pointer, location);
    }

    if pressed && !pointer.is_grabbed() && !state.is_locked() {
        // A click anywhere outside a menu closes it.
        let on_popup = state.surface_under(location).is_some_and(|(mut surface, _)| {
            while let Some(parent) = get_parent(&surface) {
                surface = parent;
            }
            state.popups.find_popup(&surface).is_some()
        });
        if !on_popup {
            state.dismiss_popups();
        }

        let logo = state.seat.get_keyboard().is_some_and(|k| k.modifier_state().logo);
        // A click in a menu is for the menu, not for a window behind it.
        let window = if on_popup { None } else { state.window_under(location) };

        // The desktop (bottom layer) takes the keyboard when clicked too, for F2 and Delete.
        let lower = if window.is_none() && !on_popup { state.lower_layer_under(location) } else { None };
        if let Some(layer) = state.upper_layer_under(location).or(lower) {
            if layer.1 != KeyboardInteractivity::None {
                state.focus_surface(Some(layer.0));
            }
        } else if let Some(window) = window {
            if OdinState::is_toast_window(&window) {
                // Toasts receive pointer clicks (e.g. close/action) without stealing keyboard focus.
            } else {
                state.focus_window(&window);

                if logo && (button == BTN_LEFT || button == BTN_RIGHT) && !state.is_fullscreen(&window) {
                    let start_data = GrabStartData { focus: None, button, location };
                    let kind = if button == BTN_LEFT {
                        GrabKind::Move {
                            window_start: state.space.element_location(&window).unwrap_or_default(),
                        }
                    } else {
                        GrabKind::Resize {
                            size_start: window.geometry().size,
                            edges: Edges { left: false, right: true, top: false, bottom: true },
                        }
                    };
                    // Register the press first so the grab knows a button is held.
                    pointer.button(state, &ButtonEvent { button, state: event.state(), serial, time: event.time_msec() });
                    pointer.set_grab(state, WindowGrab { start_data, window, kind, resized_to: None }, serial, Focus::Clear);
                    pointer.frame(state);
                    return;
                }
            }
        }
    }

    pointer.button(state, &ButtonEvent { button, state: event.state(), serial, time: event.time_msec() });
    pointer.frame(state);
}

/// One line in the log for every click: where the pointer was, which surface Odin finds there and
/// which one the click is sent to, and where the window under it is. For tracking down clicks that
/// a program receives somewhere other than where it was drawn.
fn log_click(state: &OdinState, pointer: &smithay::input::pointer::PointerHandle<OdinState>, location: Point<f64, Logical>) {
    let found = state.surface_under(location);
    let focus = pointer.current_focus();
    let same = match (&found, &focus) {
        (Some((surface, _)), Some(focused)) => surface == focused,
        (None, None) => true,
        _ => false,
    };
    let window = state.window_under(location).map(|window| {
        let at = state.space.element_location(&window).unwrap_or_default();
        let geometry = window.geometry();
        let surface_local = found.as_ref().map(|(_, origin)| location - *origin);
        format!(
            "window {:?} at {:?} geometry {:?} bbox {:?} surface-local {:?}",
            crate::ipc::app_id(&window),
            (at.x, at.y),
            (geometry.loc.x, geometry.loc.y, geometry.size.w, geometry.size.h),
            {
                let b = window.bbox();
                (b.loc.x, b.loc.y, b.size.w, b.size.h)
            },
            surface_local.map(|p| (p.x.round() as i32, p.y.round() as i32)),
        )
    });
    let cursor = match &state.cursor_status {
        CursorImageStatus::Hidden => "hidden".to_string(),
        CursorImageStatus::Named(icon) => format!("named {icon:?}"),
        CursorImageStatus::Surface(surface) => {
            let hotspot = smithay::wayland::compositor::with_states(surface, |states| {
                states
                    .data_map
                    .get::<std::sync::Mutex<smithay::input::pointer::CursorImageAttributes>>()
                    .map(|a| a.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
            format!("program's picture, hotspot {:?}", (hotspot.x, hotspot.y))
        }
    };
    let told = state.pointer_told.map(|p| (p.x.round() as i32, p.y.round() as i32));
    let grabbed = pointer.is_grabbed();
    tracing::info!(
        "click at {:?}: found {:?}, sent to {:?}{} {}; program last told {told:?}; grabbed {grabbed}; cursor {cursor}",
        (location.x.round() as i32, location.y.round() as i32),
        found.as_ref().map(|(s, o)| (smithay::reexports::wayland_server::Resource::id(s).protocol_id(), (o.x.round() as i32, o.y.round() as i32))),
        focus.as_ref().map(|s| smithay::reexports::wayland_server::Resource::id(s).protocol_id()),
        if same { "" } else { " (DIFFERENT)" },
        window.unwrap_or_else(|| "no window".into()),
    );
}

fn axis<B: InputBackend>(state: &mut OdinState, event: B::PointerAxisEvent) {
    let Some(pointer) = state.seat.get_pointer() else { return };
    let mut frame = AxisFrame::new(event.time_msec()).source(event.source());

    for axis in [Axis::Horizontal, Axis::Vertical] {
        let v120 = event.amount_v120(axis);
        let amount = event
            .amount(axis)
            .unwrap_or_else(|| v120.unwrap_or(0.0) * 15.0 / 120.0);
        if amount != 0.0 {
            frame = frame.value(axis, amount);
            if let Some(steps) = v120 {
                frame = frame.v120(axis, steps as i32);
            }
        }
        if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
            frame = frame.stop(axis);
        }
    }

    pointer.axis(state, frame);
    pointer.frame(state);
}

impl OdinState {
    pub fn dismiss_popups(&mut self) {
        let mut roots: Vec<WlSurface> = self
            .space
            .elements()
            .filter_map(|w| w.toplevel().map(|t| t.wl_surface().clone()))
            .collect();
        for output in self.space.outputs() {
            roots.extend(layer_map_for_output(output).layers().map(|l| l.wl_surface().clone()));
        }
        for root in roots {
            for (popup, _) in PopupManager::popups_for_surface(&root) {
                let _ = PopupManager::dismiss_popup(&root, &popup);
            }
        }
    }

    /// The surface under the pointer and where that surface starts, front to back.
    /// Windows can appear, close or change under a pointer that is not moving. Tell the
    /// right client, and drop a cursor image whose application has gone.
    pub fn refresh_pointer(&mut self) {
        if matches!(&self.cursor_status, CursorImageStatus::Surface(surface) if !surface.alive()) {
            self.cursor_status = CursorImageStatus::default_named();
        }
        let Some(pointer) = self.seat.get_pointer() else { return };
        if pointer.is_grabbed() {
            return;
        }
        let location = pointer.current_location();
        let under = self.surface_under(location);
        // The same surface, and it has not moved under the pointer either.
        let told = under.as_ref().map(|(_, origin)| location - *origin);
        let unmoved = match (told, self.pointer_told) {
            (Some(now), Some(before)) => (now.x - before.x).abs() < 0.5 && (now.y - before.y).abs() < 0.5,
            (None, None) => true,
            _ => false,
        };
        if under.as_ref().map(|(surface, _)| surface) == pointer.current_focus().as_ref() && unmoved {
            return;
        }
        if under.is_none() {
            self.cursor_status = CursorImageStatus::default_named();
        }
        let time = Duration::from(Clock::<Monotonic>::new().now()).as_millis() as u32;
        self.pointer_told = under.as_ref().map(|(_, origin)| location - *origin);
        pointer.motion(self, under, &MotionEvent { location, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    pub fn surface_under(&self, point: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_at(point)?;
        let origin = self.space.output_geometry(&output)?.loc;
        if self.is_locked() {
            let surface = self.lock_surface_for(&output)?;
            return under_from_surface_tree(&surface, point - origin.to_f64(), (0, 0), WindowSurfaceType::ALL)
                .map(|(surface, location)| (surface, (location + origin).to_f64()));
        }
        let layers = layer_map_for_output(&output);

        let in_layers = |kinds: &[Layer]| {
            let local = point - origin.to_f64();
            kinds.iter().find_map(|&kind| {
                let layer = layers.layer_under(kind, local)?;
                let geo = layers.layer_geometry(layer)?;
                layer
                    .surface_under(local - geo.loc.to_f64(), WindowSurfaceType::ALL)
                    .map(|(surface, loc)| (surface, (loc + geo.loc + origin).to_f64()))
            })
        };

        // Menus of the desktop are drawn above windows, so they are clicked first.
        let desktop_menu = || {
            let local = point - origin.to_f64();
            [Layer::Bottom, Layer::Background].into_iter().find_map(|kind| {
                layers.layers_on(kind).rev().find_map(|layer| {
                    let geo = layers.layer_geometry(layer)?;
                    layer
                        .surface_under(local - geo.loc.to_f64(), WindowSurfaceType::POPUP | WindowSurfaceType::SUBSURFACE)
                        .map(|(surface, loc)| (surface, (loc + geo.loc + origin).to_f64()))
                })
            })
        };

        let in_window = |window: &Window, location: Point<i32, Logical>| {
            window
                .surface_under(point - location.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, loc)| (surface, (loc + location).to_f64()))
        };
        // A fullscreen window in front covers the top panels, so it is asked before them.
        let covering = self.covering_window(&output);
        let cover = || {
            let window = covering.as_ref()?;
            let location = self.space.element_location(window)? - window.geometry().loc;
            in_window(window, location)
        };

        in_layers(&[Layer::Overlay])
            .or_else(cover)
            .or_else(|| in_layers(&[Layer::Top]))
            .or_else(desktop_menu)
            .or_else(|| {
                let (window, location) = self.space.element_under(point)?;
                in_window(window, location)
            })
            .or_else(|| in_layers(&[Layer::Bottom, Layer::Background]))
    }

    /// A panel/overlay surface under the pointer, with its keyboard mode.
    fn upper_layer_under(&self, point: Point<f64, Logical>) -> Option<(WlSurface, KeyboardInteractivity)> {
        let output = self.output_at(point)?;
        let local = point - self.space.output_geometry(&output)?.loc.to_f64();
        let covered = self.covering_window(&output).is_some();
        let layers = layer_map_for_output(&output);
        let kinds = [Some(Layer::Overlay), (!covered).then_some(Layer::Top)];
        kinds.into_iter().flatten().find_map(|kind| {
            let layer = layers.layer_under(kind, local)?;
            let geo = layers.layer_geometry(layer)?;
            layer.surface_under(local - geo.loc.to_f64(), WindowSurfaceType::ALL)?;
            Some((layer.wl_surface().clone(), layer.cached_state().keyboard_interactivity))
        })
    }

    /// The desktop or wallpaper surface under the pointer, with its keyboard mode.
    fn lower_layer_under(&self, point: Point<f64, Logical>) -> Option<(WlSurface, KeyboardInteractivity)> {
        let output = self.output_at(point)?;
        let local = point - self.space.output_geometry(&output)?.loc.to_f64();
        let layers = layer_map_for_output(&output);
        [Layer::Bottom, Layer::Background].into_iter().find_map(|kind| {
            let layer = layers.layer_under(kind, local)?;
            let geo = layers.layer_geometry(layer)?;
            layer.surface_under(local - geo.loc.to_f64(), WindowSurfaceType::ALL)?;
            Some((layer.wl_surface().clone(), layer.cached_state().keyboard_interactivity))
        })
    }

    pub fn window_under(&self, point: Point<f64, Logical>) -> Option<Window> {
        self.space.element_under(point).map(|(window, _)| window.clone())
    }

    /// The nearest point that is on a screen.
    pub fn clamp_to_outputs(&self, point: Point<f64, Logical>) -> Point<f64, Logical> {
        if self.output_at(point).is_some() {
            return point;
        }
        self.space
            .outputs()
            .filter_map(|o| self.space.output_geometry(o))
            .map(|geo| {
                Point::<f64, Logical>::from((
                    point.x.clamp(geo.loc.x as f64, (geo.loc.x + geo.size.w - 1) as f64),
                    point.y.clamp(geo.loc.y as f64, (geo.loc.y + geo.size.h - 1) as f64),
                ))
            })
            .min_by(|a, b| {
                let far = |p: &Point<f64, Logical>| (p.x - point.x).powi(2) + (p.y - point.y).powi(2);
                far(a).total_cmp(&far(b))
            })
            .unwrap_or(point)
    }

    pub fn move_pointer_to(&mut self, location: Point<f64, Logical>) {
        let time = Duration::from(Clock::<Monotonic>::new().now()).as_millis() as u32;
        move_pointer(self, location, time);
    }
}

#[cfg(test)]
mod binds_tests {
    use super::*;

    /// Every shortcut in the table does something.
    #[test]
    fn every_shortcut_has_an_action() {
        for (id, _, _) in crate::binds::ACTIONS {
            assert!(bound_action(id).is_some(), "{id}");
        }
    }
}
