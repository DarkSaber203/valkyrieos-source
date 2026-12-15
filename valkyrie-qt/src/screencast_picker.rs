//! A visible, keyboard-operable chooser for xdg-desktop-portal-wlr's dmenu source contract.
//! The portal supplies one exact source label per line; selecting one prints that unchanged.

use std::{io::Write, pin::Pin};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::i18n::tr;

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
        #[qproperty(QString, sources)]
        #[qproperty(QString, title)]
        #[qproperty(QString, subtitle)]
        #[qproperty(QString, cancel_label)]
        #[qproperty(QString, share_label)]
        #[qproperty(QString, empty_label)]
        type ScreencastPickerModel = super::ScreencastPickerRust;

        #[qinvokable]
        fn choose(self: Pin<&mut ScreencastPickerModel>, index: i32);
    }

    impl cxx_qt::Initialize for ScreencastPickerModel {}
}

#[derive(Default)]
pub struct ScreencastPickerRust {
    sources: QString,
    title: QString,
    subtitle: QString,
    cancel_label: QString,
    share_label: QString,
    empty_label: QString,
    raw_sources: Vec<String>,
}

impl cxx_qt::Initialize for qobject::ScreencastPickerModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let input = std::env::var("VALKYRIE_SCREENCAST_SOURCES").unwrap_or_default();
        let raw_sources: Vec<String> = input
            .lines()
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .filter(|line| !line.is_empty())
            .take(128)
            .map(str::to_string)
            .collect();
        let items: Vec<_> = raw_sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let (kind, label) = shown_as(source);
                json!({ "index": index, "kind": kind, "label": label, "source": source })
            })
            .collect();

        self.as_mut().rust_mut().get_mut().raw_sources = raw_sources;
        self.as_mut()
            .set_sources(q(&serde_json::to_string(&items).unwrap_or_default()));
        self.as_mut().set_title(q(&tr("Share your screen")));
        self.as_mut()
            .set_subtitle(q(&tr("Choose a screen or application window to share.")));
        self.as_mut().set_cancel_label(q(&tr("Cancel")));
        self.as_mut().set_share_label(q(&tr("Share")));
        self.as_mut()
            .set_empty_label(q(&tr("No screens or windows are available to share.")));
    }
}

/// How a portal source line is shown: its kind and a readable label. xdpw writes a screen as
/// "Monitor: NAME DESCRIPTION" (Odin's description repeats the name) and a window as
/// "Window: TITLE (ID)" with an internal ID; neither extra is useful to read. What is printed
/// back to the portal is always the line exactly as it came.
fn shown_as(source: &str) -> (&'static str, String) {
    if let Some(rest) = source.strip_prefix("Monitor: ") {
        let name = rest.split_whitespace().next().unwrap_or(rest);
        ("monitor", name.to_string())
    } else if let Some(rest) = source.strip_prefix("Window: ") {
        let title = rest
            .strip_suffix(')')
            .and_then(|r| r.rsplit_once(" ("))
            .filter(|(_, id)| id.len() >= 16 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .map_or(rest, |(title, _)| title);
        let title = if title.trim().is_empty() { rest } else { title };
        ("window", title.to_string())
    } else {
        ("source", source.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::shown_as;

    #[test]
    fn portal_lines_read_as_names_without_ids() {
        assert_eq!(shown_as("Monitor: Virtual-1 ValkyrieOS - Virtual-1 - Virtual-1"), ("monitor", "Virtual-1".into()));
        assert_eq!(shown_as("Window: zsh — Týr (MYxzCd1EOgwRoE55hLRm79JtZie2sj48)"), ("window", "zsh — Týr".into()));
        // A title that itself ends in brackets keeps them.
        assert_eq!(shown_as("Window: Notes (draft)"), ("window", "Notes (draft)".into()));
        assert_eq!(shown_as("Window: (MYxzCd1EOgwRoE55hLRm79JtZie2sj48)"), ("window", "(MYxzCd1EOgwRoE55hLRm79JtZie2sj48)".into()));
        assert_eq!(shown_as("Something else"), ("source", "Something else".into()));
    }
}

impl qobject::ScreencastPickerModel {
    fn choose(mut self: Pin<&mut Self>, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let source = self
            .as_mut()
            .rust_mut()
            .get_mut()
            .raw_sources
            .get(index)
            .cloned();
        if let Some(source) = source {
            let mut stdout = std::io::stdout().lock();
            let _ = writeln!(stdout, "{source}");
            let _ = stdout.flush();
        }
    }
}
