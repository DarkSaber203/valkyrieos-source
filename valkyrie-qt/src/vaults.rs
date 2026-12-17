//! Asynchronous Qt bridge for Yggdrasil's encrypted folders.
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use valkyrie_core::vaults::{Secret, Store};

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
        #[qproperty(QString, entries)]
        #[qproperty(QString, error)]
        #[qproperty(QString, notice)]
        #[qproperty(bool, busy)]
        type VaultModel = super::VaultRust;

        #[qinvokable]
        fn refresh(self: Pin<&mut VaultModel>);
        #[qinvokable]
        fn create(self: Pin<&mut VaultModel>, name: &QString, passphrase: &QString);
        #[qinvokable]
        fn unlock(self: Pin<&mut VaultModel>, id: &QString, passphrase: &QString);
        #[qinvokable]
        fn lock(self: Pin<&mut VaultModel>, id: &QString);
        #[qinvokable]
        fn open(self: Pin<&mut VaultModel>, id: &QString);
        #[qsignal]
        fn opened(self: Pin<&mut VaultModel>, path: &QString);
        #[qsignal]
        fn changed(self: Pin<&mut VaultModel>);
        #[qsignal]
        fn created(self: Pin<&mut VaultModel>);
    }
    impl cxx_qt::Threading for VaultModel {}
    impl cxx_qt::Initialize for VaultModel {}
}

#[derive(Default)]
pub struct VaultRust {
    entries: QString,
    error: QString,
    notice: QString,
    busy: bool,
    refreshing: bool,
    generation: u64,
}

enum Action {
    Create(String, Secret),
    Unlock(String, Secret),
    Lock(String),
    Open(String),
}

fn listing() -> Result<String, String> {
    serde_json::to_string(&Store::user()?.list()?).map_err(|e| e.to_string())
}

impl qobject::VaultModel {
    fn refresh(mut self: Pin<&mut Self>) {
        if self.busy || self.refreshing {
            return;
        }
        self.as_mut().rust_mut().get_mut().refreshing = true;
        let generation = self.generation;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = listing();
            let _ = thread.queue(move |mut model| {
                model.as_mut().rust_mut().get_mut().refreshing = false;
                if model.generation != generation || model.busy {
                    return;
                }
                match result {
                    Ok(entries) if model.entries.to_string() != entries => {
                        model.as_mut().set_entries(QString::from(entries));
                        model.as_mut().changed();
                    }
                    Ok(_) => (),
                    Err(error) => model.as_mut().set_error(QString::from(error)),
                }
            });
        });
    }

    fn perform(mut self: Pin<&mut Self>, action: Action) {
        if self.busy {
            return;
        }
        self.as_mut().rust_mut().get_mut().generation += 1;
        self.as_mut().set_busy(true);
        self.as_mut().set_error(QString::from(""));
        self.as_mut().set_notice(QString::from(""));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let creating = matches!(&action, Action::Create(_, _));
            let result = (|| {
                let store = Store::user()?;
                match action {
                    Action::Create(name, secret) => {
                        store.create(&name, secret)?;
                        Ok(None)
                    }
                    Action::Unlock(id, secret) => store.unlock(&id, secret).map(Some),
                    Action::Lock(id) => store.lock(&id).map(|()| None),
                    Action::Open(id) => {
                        let vault = store
                            .list()?
                            .into_iter()
                            .find(|v| v.id == id && v.unlocked)
                            .ok_or_else(|| valkyrie_core::i18n::tr("Unlock this vault first."))?;
                        Ok(Some(vault.mount))
                    }
                }
            })();
            let entries = listing();
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_busy(false);
                if let Ok(entries) = entries {
                    model.as_mut().set_entries(QString::from(entries));
                }
                model.as_mut().changed();
                match result {
                    Ok(Some(path)) => model
                        .as_mut()
                        .opened(&QString::from(path.to_string_lossy().as_ref())),
                    Ok(None) if creating => {
                        model
                            .as_mut()
                            .set_notice(QString::from(valkyrie_core::i18n::tr(
                                "Vault created and locked. Unlock it to add files.",
                            )));
                        model.as_mut().created();
                    }
                    Ok(None) => (),
                    Err(error) => model.as_mut().set_error(QString::from(error)),
                }
            });
        });
    }

    fn create(self: Pin<&mut Self>, name: &QString, passphrase: &QString) {
        self.perform(Action::Create(
            name.to_string(),
            Secret::new(passphrase.to_string()),
        ));
    }
    fn unlock(self: Pin<&mut Self>, id: &QString, passphrase: &QString) {
        self.perform(Action::Unlock(
            id.to_string(),
            Secret::new(passphrase.to_string()),
        ));
    }
    fn lock(self: Pin<&mut Self>, id: &QString) {
        self.perform(Action::Lock(id.to_string()));
    }
    fn open(self: Pin<&mut Self>, id: &QString) {
        self.perform(Action::Open(id.to_string()));
    }
}

impl cxx_qt::Initialize for qobject::VaultModel {
    fn initialize(self: Pin<&mut Self>) {
        self.refresh();
    }
}
