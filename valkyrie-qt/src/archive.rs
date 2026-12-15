//! `ArchiveModel`: list, unpack and create archives behind `Archive.qml`.
//! The `bsdtar` work runs on a background thread; the toolkit-free logic is in `valkyrie_core::archive`.

use std::{
    path::PathBuf,
    pin::Pin,
    sync::OnceLock,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use valkyrie_core::{archive, i18n::tr, run};

#[derive(Clone)]
pub enum Request {
    Open(PathBuf),
    Extract(Vec<PathBuf>),
    Compress(Vec<PathBuf>),
}

static REQUEST: OnceLock<Request> = OnceLock::new();

pub fn set_request(request: Request) {
    let _ = REQUEST.set(request);
}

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
        /// "open", "extract", or "compress".
        #[qproperty(QString, mode)]
        #[qproperty(QString, title)]
        #[qproperty(QString, status)]
        /// For "open": JSON list of member names (up to 500).
        #[qproperty(QString, entries)]
        #[qproperty(i32, more_count)]
        /// For "compress": JSON list of format display names.
        #[qproperty(QString, formats)]
        #[qproperty(QString, initial_name)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, ready)]
        #[qproperty(bool, done)]
        #[qproperty(QString, open_target)]
        #[qproperty(bool, closing)]
        type ArchiveModel = super::ArchiveRust;

        /// In "open" mode, unpack the shown archive next to itself.
        #[qinvokable]
        fn unpack(self: Pin<&mut ArchiveModel>);

        /// In "compress" mode, pack the input paths with the chosen format index and name.
        #[qinvokable]
        fn pack(self: Pin<&mut ArchiveModel>, format_index: i32, name: &QString);

        /// Open the unpacked folder in Files.
        #[qinvokable]
        fn show_in_files(self: &ArchiveModel);
    }

    impl cxx_qt::Threading for ArchiveModel {}
    impl cxx_qt::Initialize for ArchiveModel {}
}

#[derive(Default)]
pub struct ArchiveRust {
    mode: QString,
    title: QString,
    status: QString,
    entries: QString,
    more_count: i32,
    formats: QString,
    initial_name: QString,
    busy: bool,
    ready: bool,
    done: bool,
    open_target: QString,
    closing: bool,
    paths: Vec<PathBuf>,
}

impl cxx_qt::Initialize for qobject::ArchiveModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let formats: Vec<String> = archive::FORMATS.iter().map(|(_, label)| tr(label)).collect();
        self.as_mut().set_formats(q(&serde_json::to_string(&formats).unwrap_or_default()));
        self.as_mut().set_entries(q("[]"));

        let Some(request) = REQUEST.get().cloned() else {
            self.as_mut().set_closing(true);
            return;
        };

        match request {
            Request::Open(archive_path) => {
                let name = archive_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.as_mut().rust_mut().get_mut().paths = vec![archive_path.clone()];
                self.as_mut().set_mode(q("open"));
                self.as_mut().set_title(q(&name));
                self.as_mut().set_status(q(&format!("{}…", tr("Looking"))));
                self.as_mut().set_busy(true);

                let thread = self.qt_thread();
                std::thread::spawn(move || {
                    let answer = archive::list(&archive_path);
                    let _ = thread.queue(move |mut model| {
                        model.as_mut().set_busy(false);
                        match answer {
                            Ok(names) => {
                                let count = names.len();
                                let unit = if count == 1 { tr("item") } else { tr("items") };
                                model.as_mut().set_status(q(&format!("{count} {unit}")));
                                let more = count.saturating_sub(500) as i32;
                                let shown: Vec<String> = names.into_iter().take(500).collect();
                                model.as_mut().set_entries(q(&serde_json::to_string(&shown).unwrap_or_default()));
                                model.as_mut().set_more_count(more);
                                model.as_mut().set_ready(true);
                            }
                            Err(e) => {
                                model.as_mut().set_status(q(&e));
                            }
                        }
                    });
                });
            }
            Request::Extract(archives) => {
                self.as_mut().start_extract(archives);
            }
            Request::Compress(paths) => {
                let count = paths.len();
                let unit = if count == 1 { tr("item") } else { tr("items") };
                let initial = archive::archive_name(&paths);
                self.as_mut().rust_mut().get_mut().paths = paths;
                self.as_mut().set_mode(q("compress"));
                self.as_mut().set_title(q(&tr("Compress")));
                self.as_mut().set_status(q(&format!("{count} {unit}")));
                self.as_mut().set_initial_name(q(&initial));
            }
        }
    }
}

impl qobject::ArchiveModel {
    fn start_extract(mut self: Pin<&mut Self>, archives: Vec<PathBuf>) {
        self.as_mut().rust_mut().get_mut().paths = archives.clone();
        self.as_mut().set_mode(q("extract"));
        self.as_mut().set_title(q(&tr("Unpacking")));
        self.as_mut().set_status(q(&format!("{}…", tr("Unpacking"))));
        self.as_mut().set_busy(true);
        self.as_mut().set_done(false);
        self.as_mut().set_open_target(q(""));

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let results: Vec<(PathBuf, Result<PathBuf, String>)> =
                archives.iter().map(|a| (a.clone(), archive::extract(a))).collect();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_busy(false);
                model.as_mut().set_done(true);
                let failed: Vec<String> = results
                    .iter()
                    .filter_map(|(a, r)| r.as_ref().err().map(|e| format!("{}: {e}", a.display())))
                    .collect();
                if failed.is_empty() {
                    model.as_mut().set_status(q(&tr("Done.")));
                    if let Some(Ok(folder)) = results.first().map(|(_, r)| r) {
                        model.as_mut().set_open_target(q(&folder.to_string_lossy()));
                    }
                } else {
                    model.as_mut().set_status(q(&failed.join("\n")));
                }
            });
        });
    }

    fn unpack(self: Pin<&mut Self>) {
        let archives = self.paths.clone();
        if archives.is_empty() {
            return;
        }
        self.start_extract(archives);
    }

    fn pack(mut self: Pin<&mut Self>, format_index: i32, name: &QString) {
        if self.busy {
            return;
        }
        let cleaned: String = name.to_string().chars().filter(|c| !matches!(c, '/' | '\0')).collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            self.as_mut().set_status(q(&tr("Give it a name.")));
            return;
        }
        let ending = archive::FORMATS.get(format_index.max(0) as usize).map_or(".zip", |f| f.0);
        let paths = self.paths.clone();
        let Some(parent) = paths.first().and_then(|p| p.parent()) else {
            return;
        };
        let target = archive::unique(&parent.join(format!("{trimmed}{ending}")));
        self.as_mut().set_busy(true);
        self.as_mut().set_status(q(&format!("{}…", tr("Compress"))));

        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = archive::compress(&paths, &target);
            let _ = thread.queue(move |mut model| match result {
                Ok(()) => {
                    run::start("valkyrie-files", &[&target.to_string_lossy()]);
                    model.as_mut().set_busy(false);
                    model.as_mut().set_closing(true);
                }
                Err(e) => {
                    model.as_mut().set_status(q(&e));
                    model.as_mut().set_busy(false);
                }
            });
        });
    }

    fn show_in_files(&self) {
        let target = self.open_target.to_string();
        if !target.is_empty() {
            run::start("valkyrie-files", &[&target]);
        }
    }
}
