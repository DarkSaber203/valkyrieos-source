//! Odin's small control channel: which windows are open, and requests to switch to one.

use std::{fs, io::Write, os::unix::net::UnixStream, path::PathBuf};


#[derive(Clone, Debug, PartialEq)]
pub struct OpenWindow {
    pub app_id: String,
    pub focused: bool,
    pub minimized: bool,
    pub fullscreen: bool,
}

fn parse(text: &str) -> Vec<OpenWindow> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(state, app_id)| OpenWindow {
            app_id: app_id.to_string(),
            focused: state == "focused" || state == "fullscreen",
            minimized: state == "minimized",
            fullscreen: state == "fullscreen",
        })
        .collect()
}

fn runtime(file: &str) -> PathBuf {
    crate::dirs::runtime().join(file)
}

pub fn windows() -> Vec<OpenWindow> {
    parse(&fs::read_to_string(runtime("odin-windows")).unwrap_or_default())
}

/// True when Odin reports a focused fullscreen window.
pub fn fullscreen_focused() -> bool {
    windows().iter().any(|window| window.focused && window.fullscreen)
}

fn send(command: &str) {
    let result = UnixStream::connect(runtime("odin.sock")).and_then(|mut s| writeln!(s, "{command}"));
    if let Err(e) = result {
        eprintln!("could not reach Odin: {e}");
    }
}

/// Bring an application's window forward, or minimize it if it is already in front.
pub fn activate(app_id: &str) {
    send(&format!("activate {app_id}"));
}

/// A window as the overview shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Which workspace, from 1; 0 for minimized ones, which are on none.
    pub workspace: u32,
    pub id: u32,
    pub focused: bool,
    pub always_on_top: bool,
    pub all_workspaces: bool,
    pub app_id: String,
    pub title: String,
}

/// The workspace in front (from 1) and every window, from Odin's `odin-workspaces` file.
pub fn parse_workspaces(text: &str) -> (u32, Vec<Placed>) {
    let mut current = 1;
    let mut windows = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["current", n] => current = n.parse().unwrap_or(1),
            ["window", workspace, id, status, app_id, title] => {
                if let (Ok(workspace), Ok(id)) = (workspace.parse(), id.parse()) {
                    windows.push(Placed {
                        workspace,
                        id,
                        focused: *status == "focused",
                        always_on_top: false,
                        all_workspaces: false,
                        app_id: app_id.to_string(),
                        title: title.to_string(),
                    });
                }
            }
            ["above", id] => {
                if let Ok(id) = id.parse::<u32>() {
                    for window in windows.iter_mut().filter(|window| window.id == id) {
                        window.always_on_top = true;
                    }
                }
            }
            ["all", id] => {
                if let Ok(id) = id.parse::<u32>() {
                    for window in windows.iter_mut().filter(|window| window.id == id) {
                        window.all_workspaces = true;
                    }
                }
            }
            _ => {}
        }
    }
    (current, windows)
}

pub fn workspaces() -> (u32, Vec<Placed>) {
    parse_workspaces(&fs::read_to_string(runtime("odin-workspaces")).unwrap_or_default())
}

pub fn go_to_workspace(number: u32) {
    send(&format!("workspace {number}"));
}

pub fn focus_window(id: u32) {
    send(&format!("focus {id}"));
}

pub fn send_to_workspace(id: u32, number: u32) {
    send(&format!("send {id} {number}"));
}

pub fn toggle_always_on_top(id: u32) {
    send(&format!("above {id}"));
}

pub fn toggle_all_workspaces(id: u32) {
    send(&format!("all-workspaces {id}"));
}

/// Ask Odin to draw up to 16 workspace overview thumbnails into `$XDG_RUNTIME_DIR/odin-overview/`.
pub fn request_overview_thumbnails(ids: &[u32]) {
    let ids: Vec<String> = ids.iter().take(16).map(u32::to_string).collect();
    send(&format!("overview-thumbs {}", ids.join(" ")));
}

/// Ask Odin to draw small pictures of these windows (at most 8) into
/// `$XDG_RUNTIME_DIR/odin-previews/ID.thumb`, for the taskbar's hover previews.
pub fn request_previews(ids: &[u32]) {
    let ids: Vec<String> = ids.iter().take(8).map(u32::to_string).collect();
    send(&format!("previews {}", ids.join(" ")));
}

pub fn close_window(id: u32) {
    send(&format!("close-window {id}"));
}

/// Ask an application's windows to close.
pub fn close(app_id: &str) {
    send(&format!("close {app_id}"));
}

/// Ask for a change to the screens; see Odin's `display.rs` for the words.
pub fn display(command: &str) {
    send(&format!("display {command}"));
}

/// Have Odin read session.conf again.
pub fn reload() {
    send("reload");
}

/// Let keyboard shortcuts through to the program in front for a few seconds, so Settings can read them.
pub fn keys_capture(on: bool) {
    send(if on { "keys-capture on" } else { "keys-capture off" });
}

/// Alt+Tab: go to this window now (a click), or give up.
pub fn switcher_commit(id: u32) {
    send(&format!("switcher commit {id}"));
}

pub fn switcher_cancel() {
    send("switcher cancel");
}

/// Press Shift+Insert for the window in front, to paste what is on the clipboard.
pub fn paste() {
    send("paste");
}

/// Odin starts the lock screen itself.
pub fn lock() {
    send("lock");
}

pub fn log_out() {
    send("quit");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_workspace_list() {
        let (current, windows) = parse_workspaces(
            "current\t2\nwindow\t1\t7\topen\tfirefox\tA page\nwindow\t2\t9\tfocused\tkitty\t\nwindow\t0\t11\tminimized\tgimp\tImage\nbad\tline\n",
        );
        assert_eq!(current, 2);
        assert_eq!(windows.len(), 3);
        assert_eq!((windows[0].workspace, windows[0].id, windows[0].title.as_str()), (1, 7, "A page"));
        assert!(windows[1].focused && windows[1].title.is_empty());
        assert_eq!(windows[2].workspace, 0);
        assert_eq!(parse_workspaces("").0, 1);
    }

    #[test]
    fn reads_the_window_list() {
        let windows = parse("fullscreen\tkitty\nminimized\torg.valkyrieos.Files\nbroken line\n");
        assert_eq!(windows.len(), 2);
        assert!(windows[0].focused && !windows[0].minimized && windows[0].fullscreen);
        assert!(windows[1].minimized);
        assert_eq!(windows[1].app_id, "org.valkyrieos.Files");
    }
}
