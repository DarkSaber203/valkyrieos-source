//! `OverviewModel`: workspaces and windows behind `Overview.qml`.
//! Reads Odin's `odin-workspaces` file, resolves app names/icons, and sends workspace/window
//! actions back through Odin's socket.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    pin::Pin,
    time::SystemTime,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{desktop, dirs, fileops, odin, once};

const WORKSPACES: u32 = 4;

fn q(text: &str) -> QString {
    QString::from(text)
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, current)]
        /// JSON list of 4 workspaces: [{number, windows: [{id, workspace, focused, name, icon}]}].
        #[qproperty(QString, workspaces)]
        /// JSON list of minimized windows: [{id, workspace, focused, name, icon}].
        #[qproperty(QString, minimized)]
        #[qproperty(bool, closing)]
        #[qproperty(bool, thumbnails_ready)]
        type OverviewModel = super::OverviewRust;

        #[qinvokable]
        fn go_to(self: &OverviewModel, number: i32);

        #[qinvokable]
        fn focus(self: &OverviewModel, id: i32);

        #[qinvokable]
        fn send_to(self: Pin<&mut OverviewModel>, id: i32, number: i32);

        #[qinvokable]
        fn close_window(self: &OverviewModel, id: i32);

        #[qinvokable]
        fn toggle_always_on_top(self: &OverviewModel, id: i32);

        #[qinvokable]
        fn toggle_all_workspaces(self: &OverviewModel, id: i32);

        #[qinvokable]
        fn poll(self: Pin<&mut OverviewModel>);
    }

    impl cxx_qt::Threading for OverviewModel {}
    impl cxx_qt::Initialize for OverviewModel {}
}

#[derive(Default)]
pub struct OverviewRust {
    current: i32,
    workspaces: QString,
    minimized: QString,
    closing: bool,
    thumbnails_ready: bool,
    requested: Vec<u32>,
    tries: u8,
    thumb_dir: PathBuf,
    thumbs: HashMap<u32, (SystemTime, PathBuf)>,
}

impl Drop for OverviewRust {
    fn drop(&mut self) {
        if !self.thumb_dir.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.thumb_dir);
        }
    }
}

impl cxx_qt::Initialize for qobject::OverviewModel {
    fn initialize(mut self: Pin<&mut Self>) {
        {
            let state = self.as_mut().rust_mut().get_mut();
            state.thumb_dir = dirs::runtime().join(format!("valkyrie-overview-{}", std::process::id()));
            let _ = fs::create_dir_all(&state.thumb_dir);
        }
        let (_, windows) = odin::workspaces();
        let mut ids = Vec::new();
        for window in windows {
            if !ids.contains(&window.id) && ids.len() < 16 {
                ids.push(window.id);
            }
        }
        {
            let state = self.as_mut().rust_mut().get_mut();
            state.requested = ids.clone();
            state.thumbnails_ready = ids.is_empty();
        }
        odin::request_overview_thumbnails(&ids);
        self.as_mut().refresh();
        let thread = self.qt_thread();
        once::close_when_run_again("overview", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
    }
}

impl qobject::OverviewModel {
    fn refresh(mut self: Pin<&mut Self>) {
        let (current, windows) = odin::workspaces();
        let (thumb_dir, requested, mut thumbs, mut tries) = {
            let state = self.as_mut().rust_mut().get_mut();
            (state.thumb_dir.clone(), state.requested.clone(), state.thumbs.clone(), state.tries)
        };
        tries = tries.saturating_add(1);
        for id in requested.iter().copied() {
            let source = dirs::runtime().join("odin-overview").join(format!("{id}.thumb"));
            let Ok(modified) = fs::metadata(&source).and_then(|metadata| metadata.modified()) else { continue };
            if thumbs.get(&id).is_some_and(|(stamp, _)| *stamp == modified) {
                continue;
            }
            let Ok(bytes) = fs::read(&source) else { continue };
            let Some((width, height, mut pixels)) = crate::switcher::parse_thumb(&bytes) else { continue };
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            let Some(png) = crate::png::encode(width as u32, height as u32, &pixels) else { continue };
            let nanos = modified.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
            let path = thumb_dir.join(format!("{id}-{nanos}.png"));
            let temporary = thumb_dir.join(format!("{id}-{nanos}.tmp"));
            if fs::write(&temporary, png).and_then(|()| fs::rename(&temporary, &path)).is_err() {
                continue;
            }
            if let Some((_, old)) = thumbs.insert(id, (modified, path)) {
                let _ = fs::remove_file(old);
            }
        }
        let ready = requested.iter().all(|id| thumbs.contains_key(id)) || tries >= 20;
        let state = self.as_mut().rust_mut().get_mut();
        state.thumbs = thumbs;
        state.tries = tries;
        state.thumbnails_ready = ready;
        self.as_mut().set_thumbnails_ready(ready);
        let thumbs = self.as_mut().rust_mut().get_mut().thumbs.clone();
        let apps = desktop::everything();
        let describe = |w: &odin::Placed| {
            let app = desktop::find_in(&apps, &w.app_id);
            let name = match (w.title.is_empty(), app) {
                (false, _) => w.title.clone(),
                (true, Some(app)) => app.name.clone(),
                (true, None) => w.app_id.clone(),
            };
            let icon = app.map(|a| a.icon.clone()).filter(|i| !i.is_empty()).unwrap_or_else(|| "application-x-executable".into());
            json!({
                "id": w.id,
                "workspace": w.workspace,
                "focused": w.focused,
                "alwaysOnTop": w.always_on_top,
                "allWorkspaces": w.all_workspaces,
                "thumb": thumbs.get(&w.id).map(|(_, path)| fileops::file_uri(path)).unwrap_or_default(),
                "name": name,
                "icon": icon,
            })
        };
        let cards: Vec<_> = (1..=WORKSPACES)
            .map(|n| {
                let mine: Vec<_> = windows.iter().filter(|w| w.workspace == n).map(describe).collect();
                json!({ "number": n, "windows": mine })
            })
            .collect();
        let minimized: Vec<_> = windows.iter().filter(|w| w.workspace == 0).map(describe).collect();
        self.as_mut().set_current(current as i32);
        self.as_mut().set_workspaces(q(&serde_json::to_string(&cards).unwrap_or_default()));
        self.as_mut().set_minimized(q(&serde_json::to_string(&minimized).unwrap_or_default()));
    }

    fn poll(mut self: Pin<&mut Self>) {
        self.as_mut().refresh();
    }

    fn go_to(&self, number: i32) {
        if number >= 1 {
            odin::go_to_workspace(number as u32);
        }
    }

    fn focus(&self, id: i32) {
        if id >= 0 {
            odin::focus_window(id as u32);
        }
    }

    fn send_to(self: Pin<&mut Self>, id: i32, number: i32) {
        if id >= 0 && number >= 1 {
            odin::send_to_workspace(id as u32, number as u32);
            self.refresh();
        }
    }

    fn close_window(&self, id: i32) {
        if id >= 0 {
            odin::close_window(id as u32);
        }
    }

    fn toggle_always_on_top(&self, id: i32) {
        if id >= 0 {
            odin::toggle_always_on_top(id as u32);
        }
    }

    fn toggle_all_workspaces(&self, id: i32) {
        if id >= 0 {
            odin::toggle_all_workspaces(id as u32);
        }
    }
}
