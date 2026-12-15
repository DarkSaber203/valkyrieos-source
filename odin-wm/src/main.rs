use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use calloop::EventLoop;
use smithay::{
    backend::winit::{self, WinitEvent},
    desktop::{PopupManager, Space},
    input::{pointer::CursorImageStatus, Seat, SeatState},
    reexports::wayland_server::Display,
    utils::Rectangle,
    wayland::{
        compositor::CompositorState,
        idle_inhibit::IdleInhibitManagerState,
        output::OutputManagerState,
        selection::{
            data_device::DataDeviceState, primary_selection::PrimarySelectionState, wlr_data_control::DataControlState,
        },
        session_lock::SessionLockManagerState,
        shell::{
            wlr_layer::WlrLayerShellState,
            xdg::{decoration::XdgDecorationState, XdgShellState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};
use tracing::info;

mod anim;
mod binds;
mod children;
mod cursor;
mod display;
mod gestures;
mod grabs;
mod handlers;
mod hdr;
mod imagecopy;
mod input;
mod ipc;
mod lock;
mod prefs;
mod protocols;
mod screencopy;
mod state;
mod switcher;
mod thumbs;
mod udev;
mod window_sizes;
mod workspaces;

use handlers::ClientState;
use state::OdinState;

pub fn spawn(program: &str, args: &[&str]) {
    match Command::new(program).args(args).spawn() {
        // Collect the exit status in the background so closed apps do not linger as zombies.
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!("could not start {program}: {e}"),
    }
}

/// Start the desktop: the Rust shell, or the old Quickshell one if VALKYRIE_SHELL=quickshell.
pub fn spawn_desktop(state: &OdinState) {
    use children::{supervise, Restart::AfterCrash};

    // First, so everything started after it knows where X11 programs connect.
    let x11 = children::start_x11();
    children::join_session();
    // Remember what is copied, and keep it after the program it came from closes.
    for kind in ["text", "image"] {
        supervise("wl-paste", &["--type", kind, "--watch", "cliphist", "store"], AfterCrash);
    }
    supervise("wl-clip-persist", &["--clipboard", "regular"], AfterCrash);
    if state.legacy_shell {
        spawn("swaybg", &["-i", "/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg", "-m", "fill"]);
        spawn("quickshell", &["-p", &format!("{}/quickshell/shell.qml", state.shell_dir)]);
    } else {
        // These come back if they crash. The dock also draws the wallpaper.
        supervise("valkyrie-dock", &[], AfterCrash);
        supervise("valkyrie-desktop", &[], AfterCrash);
        spawn("valkyrie-welcome", &["--startup"]);
        // Plays the log-in sound, then watches for things worth a sound.
        spawn("valkyrie-sounds", &["watch"]);
        supervise("valkyrie-notify", &[], AfterCrash);
        // Keep the launcher/power menu and Quick Settings warm so taskbar buttons open immediately.
        supervise("valkyrie-launcher", &["--daemon"], AfterCrash);
        supervise("valkyrie-quick", &["--daemon"], AfterCrash);
        // What the person chose under Settings > Startup apps, which may include X11 programs.
        children::spawn_once_ready(x11, "valkyrie-settings", &["--startup-apps"]);
        // Asks for a password when a program needs more rights.
        // KDE's (Qt) first; GNOME's while it is still on the system.
        let agents = [
            "/usr/lib/polkit-kde-authentication-agent-1",
            "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1",
        ];
        if let Some(agent) = agents.into_iter().find(|a| std::path::Path::new(a).exists()) {
            supervise(agent, &[], AfterCrash);
        }
        // Hands the login password to KWallet (kwallet-pam), which opens the saved-passwords wallet with it.
        let wallet = "/usr/lib/pam_kwallet_init";
        if std::path::Path::new(wallet).exists() {
            spawn(wallet, &[]);
        }
        // Orca, when it was left switched on.
        spawn("valkyrie-accessibility", &["apply"]);
        // fcitx5, when a Chinese, Japanese or Korean input method is switched on.
        spawn("valkyrie-input-methods", &["apply"]);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().init();

    let args: Vec<String> = std::env::args().collect();
    let nested = args.iter().any(|a| a == "--nested") || std::env::var("WAYLAND_DISPLAY").is_ok();

    info!("Starting Odin Pure-Wayland Compositor (nested={nested})");

    let mut event_loop: EventLoop<OdinState> = EventLoop::try_new()?;
    let mut display: Display<OdinState> = Display::new()?;
    let dh = display.handle();

    let listening_socket = ListeningSocketSource::new_auto()?;
    let socket_name = listening_socket.socket_name().to_os_string().into_string().unwrap_or_else(|_| "wayland-1".to_string());

    // Anything inherited from before is wrong; spawn_desktop sets DISPLAY for XWayland.
    std::env::set_var("WAYLAND_DISPLAY", &socket_name);
    std::env::set_var("XDG_SESSION_TYPE", "wayland");
    // Wayland first, X11 where a program can do nothing else.
    std::env::set_var("QT_QPA_PLATFORM", "wayland;xcb");
    std::env::set_var("GDK_BACKEND", "wayland,x11");
    // Left to itself: forcing it breaks games that ship an SDL without Wayland.
    std::env::remove_var("SDL_VIDEODRIVER");
    std::env::set_var("MOZ_ENABLE_WAYLAND", "1");
    std::env::remove_var("DISPLAY");

    info!("Listening on WAYLAND_DISPLAY={socket_name}");

    // For Settings > About.
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let file = std::path::Path::new(&runtime).join("odin-version");
        if let Err(e) = std::fs::write(file, env!("CARGO_PKG_VERSION")) {
            tracing::warn!("could not write the version: {e}");
        }
    }

    event_loop.handle().insert_source(listening_socket, |client_stream, _, state| {
        let client = ClientState::for_stream(&client_stream);
        if let Err(err) = state.display_handle.insert_client(client_stream, Arc::new(client)) {
            tracing::warn!("Error adding wayland client: {err}");
        }
    })?;

    let compositor_state = CompositorState::new::<OdinState>(&dh);
    let xdg_shell_state = XdgShellState::new::<OdinState>(&dh);
    let layer_shell_state = WlrLayerShellState::new::<OdinState>(&dh);
    let xdg_decoration_state = XdgDecorationState::new::<OdinState>(&dh);
    let shm_state = ShmState::new::<OdinState>(&dh, vec![]);
    let output_manager_state = OutputManagerState::new_with_xdg_output::<OdinState>(&dh);
    let mut seat_state = SeatState::new();
    let mut seat: Seat<OdinState> = seat_state.new_wl_seat(&dh, "odin-seat-0");
    let _ = seat.add_keyboard(Default::default(), 500, 25);
    let _ = seat.add_pointer();

    let lock_manager = SessionLockManagerState::new::<OdinState, _>(&dh, |client| {
        client.get_data::<ClientState>().is_some_and(|data| data.locker)
    });
    let idle_inhibit_state = IdleInhibitManagerState::new::<OdinState>(&dh);
    let data_device_state = DataDeviceState::new::<OdinState>(&dh);
    let primary_selection_state = PrimarySelectionState::new::<OdinState>(&dh);
    let data_control_state = DataControlState::new::<OdinState, _>(&dh, Some(&primary_selection_state), |_| true);
    screencopy::create_global(&dh);
    imagecopy::create_globals(&dh);

    let mut state = OdinState {
        lock: lock::Lock::new(lock_manager),
        displays: display::Control::load(),
        night_changed: false,
        primary: None,
        floating_layers: Vec::new(),
        fitted: Vec::new(),
        last_input: std::time::Instant::now(),
        idle_inhibitors: Vec::new(),
        idle_inhibit_state,
        popups: PopupManager::default(),
        data_device_state,
        primary_selection_state,
        data_control_state,
        protocols: protocols::Protocols::new(&dh),
        cursor_status: CursorImageStatus::default_named(),
        drag_icon: None,
        pointer_told: None,
        default_cursor: cursor::default_cursor(1),
        prefs: prefs::Prefs::default(),
        binds: binds::Binds::defaults(),
        keys_capture: None,
        gesture: Default::default(),
        switcher: None,
        switcher_commit: false,
        thumbs_wanted: Default::default(),
        previews_wanted: Default::default(),
        overview_thumbs_wanted: Default::default(),
        devices: Vec::new(),
        suppressed_keys: Default::default(),
        bounce_key_releases: Default::default(),
        pending_vt: None,
        maximized: Vec::new(),
        fullscreen: Vec::new(),
        resize_anchor: None,
        minimized: Vec::new(),
        window_sizes: window_sizes::load(),
        always_on_top: Vec::new(),
        all_workspaces: Vec::new(),
        unplaced: Vec::new(),
        published: None,
        legacy_shell: std::env::var("VALKYRIE_SHELL").is_ok_and(|v| v == "quickshell"),
        display_handle: dh.clone(),
        loop_handle: event_loop.handle(),
        space: Space::default(),
        compositor_state,
        xdg_shell_state,
        layer_shell_state,
        xdg_decoration_state,
        shm_state,
        output_manager_state,
        seat_state,
        seat,
        shell_dir: std::env::var("VALKYRIE_SHELL_DIR")
            .unwrap_or_else(|_| "/opt/valkyrie-shell".to_string()),
        workspace: 0,
        stash: Vec::new(),
        tiled: Vec::new(),
        snap_preview: None,
        published_workspaces: None,
        running: true,
    };

    // The saved keyboard, pointer and idle choices.
    state.reload_prefs();

    if nested {
        spawn_desktop(&state);
        let (mut backend, winit_evt_loop) = winit::init::<smithay::backend::renderer::gles::GlesRenderer>()?;
        let output_size = backend.window_size();
        info!("Winit nested Wayland window initialized: {:?}", output_size);

        event_loop.handle().insert_source(winit_evt_loop, move |event, _, state| {
            match event {
                WinitEvent::CloseRequested => state.running = false,
                WinitEvent::Resized { size, .. } => {
                    let _ = Rectangle::from_size(size);
                }
                WinitEvent::Input(ev) => input::handle_input(state, ev),
                WinitEvent::Redraw => {
                    let _ = backend.bind();
                    let _ = backend.submit(None);
                }
                _ => {}
            }
        })?;

        while state.running {
            event_loop.dispatch(Some(Duration::from_millis(16)), &mut state)?;
            let _ = display.dispatch_clients(&mut state);
            display.flush_clients()?;
        }
    } else {
        let ran = udev::run_udev(event_loop, display, state);
        children::leave_session();
        ran?;
    }

    Ok(())
}
