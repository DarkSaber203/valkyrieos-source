//! `WelcomeModel`: the Welcome app's texts in the chosen language, its links and what its
//! buttons do. What it says is in `valkyrie_core::welcome`.

use std::{path::Path, pin::Pin};

use cxx_qt_lib::QString;
use serde_json::Value;
use valkyrie_core::{
    run,
    welcome::{self, LANGUAGES, SCRIPTS},
};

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
        /// The languages' own names, as JSON.
        #[qproperty(QString, languages)]
        #[qproperty(i32, chosen)]
        /// Every text on the page in the chosen language, as JSON (see `Words::to_json`).
        #[qproperty(QString, words)]
        /// The web addresses from welcome-links.conf, as JSON: {name: address}.
        #[qproperty(QString, links)]
        /// Running from the live ISO, where there is something to install.
        #[qproperty(bool, live)]
        /// Opens when you log in.
        #[qproperty(bool, at_start)]
        #[qproperty(QString, readme)]
        type WelcomeModel = super::WelcomeRust;

        /// Show the page in another language, and remember it.
        #[qinvokable]
        fn choose(self: Pin<&mut WelcomeModel>, index: i32);
        #[qinvokable]
        fn open_at_start(self: Pin<&mut WelcomeModel>, on: bool);
        /// The set-up step `index` in a terminal.
        #[qinvokable]
        fn set_up(self: &WelcomeModel, index: i32);
        #[qinvokable]
        fn release_info(self: &WelcomeModel) -> QString;
        /// A web address from `links`.
        #[qinvokable]
        fn visit(self: &WelcomeModel, name: &QString);
        /// "store" or "installer".
        #[qinvokable]
        fn launch(self: &WelcomeModel, what: &QString);
    }

    impl cxx_qt::Initialize for WelcomeModel {}
}

#[derive(Default)]
pub struct WelcomeRust {
    languages: QString,
    chosen: i32,
    words: QString,
    links: QString,
    live: bool,
    at_start: bool,
    readme: QString,
}

fn words(index: usize) -> QString {
    QString::from(LANGUAGES[index.min(LANGUAGES.len() - 1)].to_json().to_string().as_str())
}

impl qobject::WelcomeModel {
    fn choose(mut self: Pin<&mut Self>, index: i32) {
        let Some(words_now) = usize::try_from(index).ok().and_then(|i| LANGUAGES.get(i)) else { return };
        welcome::remember(&welcome::language_file(), Some(words_now.code));
        self.as_mut().set_chosen(index);
        self.as_mut().set_words(words(index as usize));
    }

    fn open_at_start(mut self: Pin<&mut Self>, on: bool) {
        welcome::remember(&welcome::off_file(), (!on).then_some(""));
        self.as_mut().set_at_start(on);
    }

    fn set_up(&self, index: i32) {
        let Some(script) = usize::try_from(index).ok().and_then(|i| SCRIPTS.get(i)) else { return };
        // A window of its own, not a script.
        if *script == "valkyrie-security" {
            return run::start(script, &[]);
        }
        let title = LANGUAGES[(*self.chosen()).max(0) as usize].to_json()["steps"][index as usize].as_str().unwrap_or_default().to_string();
        // The terminal is waited for, so not on the interface thread.
        std::thread::spawn(move || run::in_terminal(&title, script, &[]));
    }

    fn release_info(&self) -> QString {
        QString::from(welcome::release_info().as_str())
    }

    fn visit(&self, name: &QString) {
        let links: Value = serde_json::from_str(&self.links().to_string()).unwrap_or(Value::Null);
        if let Some(address) = links.get(name.to_string()).and_then(Value::as_str) {
            run::start("xdg-open", &[address]);
        }
    }

    fn launch(&self, what: &QString) {
        match what.to_string().as_str() {
            "store" => run::start("valkyrie-store", &[]),
            "installer" => run::start("valkyrie-install", &[]),
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for qobject::WelcomeModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let names: Vec<&str> = LANGUAGES.iter().map(|w| w.language).collect();
        self.as_mut().set_languages(QString::from(serde_json::to_string(&names).unwrap_or_default().as_str()));
        let chosen = welcome::saved_language();
        self.as_mut().set_chosen(chosen as i32);
        self.as_mut().set_words(words(chosen));
        let links = welcome::links(&std::fs::read_to_string(welcome::LINKS).unwrap_or_default());
        self.as_mut().set_links(QString::from(serde_json::to_string(&links).unwrap_or_default().as_str()));
        self.as_mut().set_live(Path::new("/run/archiso/bootmnt").exists());
        self.as_mut().set_at_start(!welcome::off_file().exists());
        self.as_mut().set_readme(QString::from(welcome::README));
    }
}
