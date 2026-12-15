//! `OsdModel`: what the volume, brightness and workspace pop-up shows. The program
//! (`src/bin/valkyrie-osd.rs`) makes the first change and claims the socket before the window
//! opens; later key presses arrive on it and update the pop-up.

use std::{
    io::Read,
    os::unix::net::UnixListener,
    pin::Pin,
    sync::Mutex,
    time::Duration,
};

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use valkyrie_core::osd::Level;

/// Handed over by the program before the window starts.
pub static FIRST: Mutex<Option<Level>> = Mutex::new(None);
pub static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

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
        #[qproperty(QString, icon)]
        /// 0 to 1.
        #[qproperty(f64, fraction)]
        /// "40%" or "2/4".
        #[qproperty(QString, label)]
        /// Goes up with every change, so the page knows to stay a little longer.
        #[qproperty(i32, changes)]
        type OsdModel = super::OsdRust;
    }

    impl cxx_qt::Threading for OsdModel {}
    impl cxx_qt::Initialize for OsdModel {}
}

#[derive(Default)]
pub struct OsdRust {
    icon: QString,
    fraction: f64,
    label: QString,
    changes: i32,
}

fn show(model: Pin<&mut qobject::OsdModel>, level: Level) {
    let mut model = model;
    model.as_mut().set_icon(QString::from(level.icon()));
    model.as_mut().set_fraction(f64::from(level.percent.min(100)) / 100.0);
    model.as_mut().set_label(QString::from(level.text().as_str()));
    let changes = *model.changes() + 1;
    model.as_mut().set_changes(changes);
}

impl cxx_qt::Initialize for qobject::OsdModel {
    fn initialize(mut self: Pin<&mut Self>) {
        if let Some(level) = FIRST.lock().unwrap().take() {
            show(self.as_mut(), level);
        }
        let Some(listener) = LISTENER.lock().unwrap().take() else { return };
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                let mut text = String::new();
                let _ = stream.read_to_string(&mut text);
                if let Some(level) = Level::decode(&text) {
                    if thread.queue(move |model| show(model, level)).is_err() {
                        return;
                    }
                }
            }
        });
    }
}
