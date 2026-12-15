//! A small control channel for the dock.
//!
//! Odin writes the open windows to `$XDG_RUNTIME_DIR/odin-windows` (one `state<TAB>app_id` per
//! line) and takes commands on the socket `$XDG_RUNTIME_DIR/odin.sock`:
//! `activate <app_id>`, `close <app_id>`, `workspace N`, `focus ID`, `send ID N`, `close-window ID`, `display …` (see `display.rs`), `reload` (see
//! `prefs.rs`), `keys-capture on|off` (see `binds.rs`), `switcher commit ID|cancel` (see `switcher.rs`), `paste`, `lock` and `quit`.
//! `odin-workspaces` lists the windows of every workspace for the overview.
//! The runtime directory is private to the user.

use std::{
    io::{BufRead, BufReader, Read},
    os::unix::net::UnixListener,
    path::PathBuf,
    time::Duration,
};

use smithay::{
    desktop::Window,
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use crate::state::OdinState;

fn runtime_file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name))
}

pub fn listen() -> Option<UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    let path = runtime_file("odin.sock")?;
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).and_then(|l| {
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        l.set_nonblocking(true).map(|()| l)
    });
    listener.map_err(|e| tracing::warn!("no control socket: {e}")).ok()
}

pub(crate) fn app_id(window: &Window) -> String {
    let id = window.toplevel().and_then(|toplevel| {
        with_states(toplevel.wl_surface(), |states| {
            states.data_map.get::<XdgToplevelSurfaceData>()?.lock().ok()?.app_id.clone()
        })
    });
    id.unwrap_or_default().replace(['\t', '\n'], " ")
}

/// Rewrite the window list if it has changed.
pub fn publish(state: &mut OdinState) {
    let focused = state.focused_window();
    let mut lines: Vec<(String, &str)> = state
        .space
        .elements()
        .filter(|w| OdinState::is_listed(w))
        .map(|w| {
            let status = if focused.as_ref() == Some(w) && state.is_fullscreen(w) {
                "fullscreen"
            } else if focused.as_ref() == Some(w) {
                "focused"
            } else {
                "open"
            };
            (app_id(w), status)
        })
        .chain(state.stash.iter().filter(|s| OdinState::is_listed(&s.window)).map(|s| (app_id(&s.window), "open")))
        .chain(state.minimized.iter().map(|(w, _)| (app_id(w), "minimized")))
        .collect();
    // A steady order, so raising a window does not move icons in the dock.
    lines.sort();
    let text: String = lines.iter().map(|(id, status)| format!("{status}\t{id}\n")).collect();

    if state.published.as_ref() == Some(&text) {
        return;
    }
    let (Some(path), Some(temporary)) = (runtime_file("odin-windows"), runtime_file("odin-windows.tmp")) else {
        return;
    };
    if let Err(e) = std::fs::write(&temporary, &text).and_then(|()| std::fs::rename(temporary, path)) {
        tracing::warn!("could not publish the window list: {e}");
    }
    state.published = Some(text);
}

pub(crate) fn title(window: &Window) -> String {
    let title = window.toplevel().and_then(|toplevel| {
        with_states(toplevel.wl_surface(), |states| {
            states.data_map.get::<XdgToplevelSurfaceData>()?.lock().ok()?.title.clone()
        })
    });
    title.unwrap_or_default().replace(['\t', '\n'], " ")
}

/// The number that names a window on the control socket, for as long as it lives. Wayland's own
/// object numbers repeat between programs, so each window is given one of its own the first time
/// it is asked about.
fn window_id(window: &Window) -> Option<u32> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    struct Number(u32);
    let surface = window.toplevel()?.wl_surface();
    Some(with_states(surface, |states| {
        states.data_map.get_or_insert_threadsafe(|| Number(NEXT.fetch_add(1, Ordering::Relaxed))).0
    }))
}

/// Bring a window forward, wherever it is.
fn focus_id(state: &mut OdinState, wanted: u32) {
    let minimized = state.minimized.iter().position(|(w, _)| window_id(w) == Some(wanted));
    if let Some(index) = minimized {
        state.restore(index);
    } else if let Some(window) = window_with_id(state, wanted) {
        state.reveal(&window);
    }
}

/// Every window, in the order Alt+Tab goes through them: the front one, then the rest of this
/// workspace from the top, then the other workspaces nearest first, then the minimized.
fn switch_order(state: &OdinState) -> Vec<(u32, Window, usize)> {
    let focused = state.focused_window();
    let mut order: Vec<(Window, usize)> = Vec::new();
    if let Some(front) = &focused {
        if OdinState::is_listed(front) && state.space.elements().any(|w| w == front) {
            order.push((front.clone(), state.workspace + 1));
        }
    }
    for window in state.space.elements().rev().filter(|w| OdinState::is_listed(w)) {
        if !order.iter().any(|(w, _)| w == window) {
            order.push((window.clone(), state.workspace + 1));
        }
    }
    let count = crate::workspaces::COUNT;
    let mut elsewhere: Vec<&crate::workspaces::Stashed> = state.stash.iter().filter(|s| OdinState::is_listed(&s.window)).collect();
    elsewhere.sort_by_key(|s| (s.workspace + count - state.workspace) % count);
    order.extend(elsewhere.into_iter().map(|s| (s.window.clone(), s.workspace + 1)));
    order.extend(state.minimized.iter().map(|(w, _)| (w.clone(), 0)));
    order.into_iter().filter_map(|(w, n)| Some((window_id(&w)?, w, n))).collect()
}

/// Begin Alt+Tab, if there is more than one window.
pub fn start_switcher(state: &mut OdinState, backwards: bool) {
    let all = switch_order(state);
    let rows = all
        .iter()
        .map(|(id, window, workspace)| crate::switcher::Row {
            id: *id,
            workspace: *workspace,
            app_id: app_id(window),
            title: title(window),
        })
        .collect();
    let Some(switcher) = crate::switcher::Switcher::begin(rows, backwards) else { return };
    crate::thumbs::clear();
    *state.thumbs_wanted.borrow_mut() = Some(all.into_iter().map(|(id, window, _)| (id, window)).collect());
    state.switcher = Some(switcher);
    publish_switcher(state);
    crate::spawn("valkyrie-switcher", &[]);
}

pub fn step_switcher(state: &mut OdinState, forwards: bool) {
    if let Some(switcher) = state.switcher.as_mut() {
        switcher.step(forwards);
        publish_switcher(state);
    }
}

fn publish_switcher(state: &OdinState) {
    let (Some(switcher), Some(path), Some(temporary)) =
        (state.switcher.as_ref(), runtime_file("odin-switcher"), runtime_file("odin-switcher.tmp"))
    else {
        return;
    };
    if let Err(e) = std::fs::write(&temporary, switcher.text()).and_then(|()| std::fs::rename(temporary, path)) {
        tracing::warn!("could not publish the window switcher: {e}");
    }
}

/// Finish Alt+Tab, going to the chosen window or staying where we were.
pub fn end_switcher(state: &mut OdinState, commit: bool) {
    let Some(switcher) = state.switcher.take() else { return };
    state.thumbs_wanted.borrow_mut().take();
    if let Some(path) = runtime_file("odin-switcher") {
        let _ = std::fs::remove_file(path);
    }
    crate::thumbs::clear();
    if commit && !state.is_locked() {
        focus_id(state, switcher.selected());
    }
}

fn window_with_id(state: &OdinState, wanted: u32) -> Option<Window> {
    state.all_windows().into_iter().map(|(w, _)| w).find(|w| window_id(w) == Some(wanted))
}

/// Any window, minimized ones too: for what may be done to a window that is not showing
/// (closing it, drawing its picture).
fn any_window_with_id(state: &OdinState, wanted: u32) -> Option<Window> {
    window_with_id(state, wanted)
        .or_else(|| state.minimized.iter().map(|(w, _)| w).find(|w| window_id(w) == Some(wanted)).cloned())
}

/// Which workspace is showing and what is on each, for the overview.
pub fn publish_workspaces(state: &mut OdinState) {
    let focused = state.focused_window();
    let mut text = format!("current\t{}\n", state.workspace + 1);
    for (window, workspace) in state.all_windows() {
        if !OdinState::is_listed(&window) {
            continue;
        }
        let Some(id) = window_id(&window) else { continue };
        let workspaces: Vec<usize> = if state.is_on_all_workspaces(&window) {
            (1..=crate::workspaces::COUNT).collect()
        } else {
            vec![workspace + 1]
        };
        for shown_on in workspaces {
            let status = if shown_on == state.workspace + 1 && focused.as_ref() == Some(&window) {
                "focused"
            } else {
                "open"
            };
            text.push_str(&format!("window\t{shown_on}\t{id}\t{status}\t{}\t{}\n", app_id(&window), title(&window)));
            if state.is_always_on_top(&window) {
                text.push_str(&format!("above\t{id}\n"));
            }
            if state.is_on_all_workspaces(&window) {
                text.push_str(&format!("all\t{id}\n"));
            }
        }
    }
    for (window, _) in &state.minimized {
        let Some(id) = window_id(window) else { continue };
        text.push_str(&format!("window\t0\t{id}\tminimized\t{}\t{}\n", app_id(window), title(window)));
        if state.is_always_on_top(window) {
            text.push_str(&format!("above\t{id}\n"));
        }
        if state.is_on_all_workspaces(window) {
            text.push_str(&format!("all\t{id}\n"));
        }
    }
    if state.published_workspaces.as_ref() == Some(&text) {
        return;
    }
    let (Some(path), Some(temporary)) = (runtime_file("odin-workspaces"), runtime_file("odin-workspaces.tmp")) else {
        return;
    };
    if let Err(e) = std::fs::write(&temporary, &text).and_then(|()| std::fs::rename(temporary, path)) {
        tracing::warn!("could not publish the workspace list: {e}");
    }
    state.published_workspaces = Some(text);
}

fn activate(state: &mut OdinState, wanted: &str) {
    // Already in front: put it away.
    if let Some(window) = state.focused_window().filter(|w| app_id(w) == wanted) {
        state.minimize(&window);
        return;
    }
    let visible = state.space.elements().rev().find(|w| OdinState::is_listed(w) && app_id(w) == wanted).cloned();
    let elsewhere = state.stash.iter().rev().find(|s| OdinState::is_listed(&s.window) && app_id(&s.window) == wanted).map(|s| s.window.clone());
    if let Some(window) = visible.or(elsewhere) {
        state.reveal(&window);
    } else if let Some(index) = state.minimized.iter().position(|(w, _)| app_id(w) == wanted) {
        state.restore(index);
    }
}

/// Ask every window of an application to close; each may still ask to save first.
fn close(state: &mut OdinState, wanted: &str) {
    let windows = state
        .space
        .elements()
        .chain(state.stash.iter().map(|s| &s.window))
        .chain(state.minimized.iter().map(|(w, _)| w));
    for window in windows.filter(|w| app_id(w) == wanted) {
        if let Some(toplevel) = window.toplevel() {
            toplevel.send_close();
        }
    }
}

/// Press Shift+Insert for the program in front. Unlike Ctrl+V it pastes in terminals too.
fn paste(state: &mut OdinState) {
    use smithay::{
        backend::input::KeyState,
        input::keyboard::{FilterResult, Keycode},
        utils::{Clock, Monotonic, SERIAL_COUNTER},
    };
    const LEFT_SHIFT: u32 = 42;
    const INSERT: u32 = 110;
    let Some(keyboard) = state.seat.get_keyboard() else { return };
    let time = Duration::from(Clock::<Monotonic>::new().now()).as_millis() as u32;
    for (key, key_state) in [
        (LEFT_SHIFT, KeyState::Pressed),
        (INSERT, KeyState::Pressed),
        (INSERT, KeyState::Released),
        (LEFT_SHIFT, KeyState::Released),
    ] {
        // Evdev's numbers start 8 below the ones X and Wayland programs use.
        keyboard.input::<(), _>(
            state,
            Keycode::new(key + 8),
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| FilterResult::Forward,
        );
    }
}

pub fn handle_commands(state: &mut OdinState, listener: &UnixListener) {
    // Cap accepted clients per frame so a local flood cannot starve rendering/input.
    for _ in 0..16 {
        let Ok((stream, _)) = listener.accept() else { break };
        // Never let a slow sender stall the screen.
        if stream.set_nonblocking(false).is_err() || stream.set_read_timeout(Some(Duration::from_millis(20))).is_err() {
            continue;
        }
        let mut line = String::new();
        if BufReader::new(stream.take(512)).read_line(&mut line).is_err() {
            continue;
        }
        if line.trim() == "lock" {
            state.start_locker();
            continue;
        }
        // While locked nothing else may be changed from outside.
        if state.is_locked() {
            continue;
        }
        match line.trim().split_once(' ') {
            Some(("activate", id)) => activate(state, id),
            Some(("close", id)) => close(state, id),
            // Workspaces are numbered from 1 here, as they are everywhere a person sees them.
            Some(("workspace", n)) => {
                if let Some(n) = n.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1)) {
                    state.switch_workspace(n);
                }
            }
            Some(("focus", id)) => {
                if let Ok(id) = id.trim().parse() {
                    focus_id(state, id);
                }
            }
            // The switcher window was clicked, or gave up.
            Some(("switcher", "cancel")) => end_switcher(state, false),
            Some(("switcher", rest)) => {
                if let Some(id) = rest.strip_prefix("commit ").and_then(|n| n.trim().parse().ok()) {
                    if let Some(switcher) = state.switcher.as_mut() {
                        if let Some(at) = switcher.rows.iter().position(|r| r.id == id) {
                            switcher.index = at;
                        }
                    }
                    end_switcher(state, true);
                }
            }
            Some(("send", rest)) => {
                let mut words = rest.split_whitespace();
                let id = words.next().and_then(|w| w.parse::<u32>().ok());
                let n = words.next().and_then(|w| w.parse::<usize>().ok());
                if let (Some(id), Some(n)) = (id, n) {
                    if let (Some(window), Some(n)) = (window_with_id(state, id), n.checked_sub(1)) {
                        state.send_to_workspace(&window, n);
                    }
                }
            }
            Some(("above", id)) => {
                if let Some(window) = id.trim().parse::<u32>().ok().and_then(|id| any_window_with_id(state, id)) {
                    state.toggle_always_on_top(&window);
                }
            }
            Some(("all-workspaces", id)) => {
                if let Some(window) = id.trim().parse::<u32>().ok().and_then(|id| any_window_with_id(state, id)) {
                    state.toggle_all_workspaces(&window);
                }
            }
            // The taskbar's hover previews: draw these windows with the next frame.
            Some(("previews", ids)) => {
                let ids = crate::thumbs::preview_ids(ids);
                if let Some(directory) = crate::thumbs::previews_directory() {
                    crate::thumbs::keep_only(&directory, &ids);
                }
                // Minimized windows too: they are the ones people look for on the taskbar.
                let windows: Vec<_> = ids.into_iter().filter_map(|id| Some((id, any_window_with_id(state, id)?))).collect();
                *state.previews_wanted.borrow_mut() = (!windows.is_empty()).then_some(windows);
            }
            Some(("overview-thumbs", ids)) => {
                let ids = crate::thumbs::overview_ids(ids);
                if let Some(directory) = crate::thumbs::overview_directory() {
                    crate::thumbs::keep_only(&directory, &ids);
                }
                let windows: Vec<_> = ids
                    .into_iter()
                    .filter_map(|id| Some((id, any_window_with_id(state, id)?)))
                    .collect();
                *state.overview_thumbs_wanted.borrow_mut() = (!windows.is_empty()).then_some(windows);
            }
            Some(("close-window", id)) => {
                let window = id.trim().parse().ok().and_then(|id| any_window_with_id(state, id));
                if let Some(toplevel) = window.as_ref().and_then(|w| w.toplevel()) {
                    toplevel.send_close();
                }
            }
            _ if line.trim() == "reload" => state.reload_prefs(),
            // The emoji picker has put something on the clipboard: paste it into the front window.
            _ if line.trim() == "paste" => paste(state),
            // Settings is waiting for new shortcut keys: let them through for the next 20 seconds.
            _ if line.trim() == "keys-capture on" => {
                state.keys_capture = Some(std::time::Instant::now() + Duration::from_secs(20));
            }
            _ if line.trim() == "keys-capture off" => state.keys_capture = None,
            Some(("display", rest)) => match crate::display::Command::parse(rest) {
                Some(command) => {
                    state.displays.run(command, std::time::Instant::now());
                    state.night_changed = true;
                    state.last_input = std::time::Instant::now();
                }
                None => tracing::warn!("unknown display command: {rest}"),
            },
            _ if line.trim() == "quit" => state.running = false,
            _ => tracing::warn!("unknown command: {}", line.trim()),
        }
    }
}
