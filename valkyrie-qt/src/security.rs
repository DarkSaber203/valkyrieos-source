//! `SecurityModel`: the security setup wizard and status page (`valkyrie-security`). What to do
//! next is decided in `valkyrie_core::bootsec`; the work is done by `valkyrie-boot`, started
//! through `pkexec` (polkit asks for the password). Passphrases go to it through a pipe.

use std::{
    io::Write,
    pin::Pin,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use valkyrie_core::{
    bootsec::{self, Reminder, SecureBoot, State, Step},
    dirs,
    i18n::tr,
    run,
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
        /// What to show: a `Step` in kebab-case.
        #[qproperty(QString, step)]
        /// The whole `State`, as JSON.
        #[qproperty(QString, state)]
        /// The summary's lines, as JSON: [{label, value, good}], already translated.
        #[qproperty(QString, summary)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, error)]
        /// The blue screen was shown at the last restart, and the key is still not trusted.
        #[qproperty(bool, skipped)]
        /// Restarted to test the TPM, and it did not open the disk.
        #[qproperty(bool, test_failed)]
        /// The TPM can be added although a passphrase was picked in the installer.
        #[qproperty(bool, can_bind)]
        /// The keys that open this computer's firmware settings.
        #[qproperty(QString, firmware_keys)]
        /// Running from the live ISO: nothing here applies.
        #[qproperty(bool, live)]
        /// A recovery key just made up, not on the disk yet.
        #[qproperty(QString, new_key)]
        type SecurityModel = super::SecurityRust;

        #[qinvokable]
        fn reload(self: Pin<&mut SecurityModel>);
        /// Runs one `valkyrie-boot` command; `secret` goes to its standard input.
        #[qinvokable]
        fn act(self: Pin<&mut SecurityModel>, action: &QString, secret: &QString);
        /// Do not open at sign-in for this many days (below 0: never again), unless something changes.
        #[qinvokable]
        fn later(self: &SecurityModel, days: i32);
        #[qinvokable]
        fn restart(self: &SecurityModel, into_firmware: bool);
        /// Makes up a recovery key and shows it in `new_key`.
        #[qinvokable]
        fn make_key(self: Pin<&mut SecurityModel>);
        #[qinvokable]
        fn forget_key(self: Pin<&mut SecurityModel>);
        /// Why this one-time password cannot be used, or nothing.
        #[qinvokable]
        fn password_problem(self: &SecurityModel, text: &QString) -> QString;
        /// An action finished without an error.
        #[qsignal]
        fn finished(self: Pin<&mut SecurityModel>, action: &QString);
    }

    impl cxx_qt::Threading for SecurityModel {}
    impl cxx_qt::Initialize for SecurityModel {}
}

const HELPER: &str = "/usr/bin/valkyrie-boot";

#[derive(Default)]
pub struct SecurityRust {
    step: QString,
    state: QString,
    summary: QString,
    busy: bool,
    error: QString,
    skipped: bool,
    test_failed: bool,
    can_bind: bool,
    firmware_keys: QString,
    live: bool,
    new_key: QString,
    /// What was shown the last time, before this window wrote itself down.
    before: Option<Reminder>,
}

fn reminder_file() -> std::path::PathBuf {
    dirs::state().join("valkyrie-security.json")
}

fn last_reminder() -> Option<Reminder> {
    serde_json::from_str(&std::fs::read_to_string(reminder_file()).ok()?).ok()
}

fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_string()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn remember(step: &str, until: u64) {
    let file = reminder_file();
    let reminder = Reminder { step: step.into(), boot: boot_id(), until };
    if let (Some(folder), Ok(json)) = (file.parent(), serde_json::to_string(&reminder)) {
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::write(file, json);
    }
}

fn name(step: Step) -> String {
    serde_json::to_value(step).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// The state the root service wrote, with what anyone may read looked up again.
pub fn current() -> State {
    let mut state = State::load();
    state.secure_boot = bootsec::secure_boot();
    if state.secure_boot == SecureBoot::Unknown {
        state.managed = false;
    }
    state
}

fn live() -> bool {
    std::path::Path::new("/run/archiso/bootmnt").exists()
}

/// Whether to open at sign-in: only on systems whose installer set this up, only for someone
/// who may change it, and only when there is something new to say.
pub fn due() -> bool {
    !live()
        && std::path::Path::new(bootsec::RECORD).exists()
        && run::output("id", &["-nG"]).is_some_and(|groups| groups.split_whitespace().any(|g| g == "wheel"))
        && bootsec::reminder_due(&name(bootsec::next_step(&current())), &boot_id(), last_reminder().as_ref(), now())
}

/// The actions the page may ask for, and whether each needs a secret.
fn arguments(action: &str) -> Option<(&'static [&'static str], bool)> {
    Some(match action {
        "setup" => (&["setup"], false),
        "enroll-keys" => (&["enroll-keys"], false),
        "request-key" => (&["request-key"], true),
        "bind-tpm" => (&["bind-tpm"], true),
        "unbind-tpm" => (&["unbind-tpm"], false),
        "add-recovery-key" => (&["add-recovery-key", "system"], true),
        _ => return None,
    })
}

fn perform(action: &str, input: &str) -> Result<(), String> {
    let (args, secret) = arguments(action).ok_or("unknown action")?;
    if secret && input.trim_end_matches('\n').is_empty() {
        return Err(tr("Type it in first."));
    }
    let mut child = Command::new("pkexec")
        .arg(HELPER)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("pkexec: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let last = err.lines().rev().find_map(|l| l.strip_prefix("valkyrie-boot: "));
    Err(match (out.status.code(), last) {
        (_, Some(reason)) => tr(reason),
        (Some(126 | 127), None) => tr("Your password was not given, so nothing was changed."),
        _ => tr("That did not work. Nothing was changed; you can try again."),
    })
}

impl qobject::SecurityModel {
    fn reload(mut self: Pin<&mut Self>) {
        let state = current();
        let step = bootsec::next_step(&state);
        let shown = name(step);
        let before = self.before.clone();
        let same_boot = before.as_ref().is_none_or(|b| b.boot == boot_id());
        let was = before.as_ref().map(|b| b.step.as_str()).unwrap_or_default();
        self.as_mut().set_skipped(step == Step::RequestKey && was == "confirm-key" && !same_boot);
        self.as_mut().set_test_failed(step == Step::TestTpm && state.tpm_bound_in != boot_id());
        self.as_mut().set_can_bind(!state.tpm_bound && bootsec::tpm_refusal(&state).is_none());
        let lines: Vec<_> = bootsec::summary(&state).into_iter()
            .map(|l| serde_json::json!({ "label": tr(l.label), "value": tr(l.value), "good": l.good }))
            .collect();
        self.as_mut().set_summary(QString::from(serde_json::to_string(&lines).unwrap_or_default()));
        self.as_mut().set_state(QString::from(serde_json::to_string(&state).unwrap_or_default()));
        if self.step.to_string() != shown {
            self.as_mut().set_step(QString::from(shown));
        }
    }

    fn act(mut self: Pin<&mut Self>, action: &QString, secret: &QString) {
        if self.busy {
            return;
        }
        self.as_mut().set_busy(true);
        self.as_mut().set_error(QString::default());
        let action = action.to_string();
        let mut input = secret.to_string();
        if action == "add-recovery-key" {
            input = format!("{input}\n{}\n", self.new_key);
        }
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = perform(&action, &input);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_busy(false);
                match result {
                    Ok(()) => {
                        // Shown in this start: what comes next must not look like a failed one.
                        model.as_mut().rust_mut().get_mut().before = None;
                        model.as_mut().reload();
                        let step = model.step.to_string();
                        remember(&step, now() + 7 * 86_400);
                        model.as_mut().finished(&QString::from(action));
                    }
                    Err(reason) => model.as_mut().set_error(QString::from(reason)),
                }
            });
        });
    }

    fn later(&self, days: i32) {
        let until = if days < 0 { u64::MAX } else { now() + days as u64 * 86_400 };
        remember(&self.step().to_string(), until);
    }

    fn restart(&self, into_firmware: bool) {
        std::thread::spawn(move || {
            let args: &[&str] = if into_firmware { &["reboot", "--firmware-setup"] } else { &["reboot"] };
            run::start("systemctl", args);
        });
    }

    fn make_key(mut self: Pin<&mut Self>) {
        match run::output(HELPER, &["new-recovery-key"]) {
            Some(key) if bootsec::is_recovery_key(key.trim()) => self.as_mut().set_new_key(QString::from(key.trim())),
            _ => self.as_mut().set_error(QString::from(tr("That did not work. Nothing was changed; you can try again."))),
        }
    }

    fn forget_key(mut self: Pin<&mut Self>) {
        self.as_mut().set_new_key(QString::default());
    }

    fn password_problem(&self, text: &QString) -> QString {
        QString::from(bootsec::check_one_time_password(&text.to_string()).err().map(tr).unwrap_or_default())
    }
}

impl cxx_qt::Initialize for qobject::SecurityModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().before = last_reminder();
        self.as_mut().set_live(live());
        let vendor = std::fs::read_to_string("/sys/class/dmi/id/sys_vendor").unwrap_or_default();
        self.as_mut().set_firmware_keys(QString::from(bootsec::firmware_keys(vendor.trim())));
        self.as_mut().reload();
        if !self.live {
            // Closing the window counts as "later".
            let last = self.before.clone().filter(|b| b.step == self.step.to_string()).map_or(0, |b| b.until);
            remember(&self.step.to_string(), last.max(now() + 7 * 86_400));
        }
    }
}

/// For Settings: whether the wizard still has something to offer.
pub fn unfinished(state: &State) -> bool {
    bootsec::next_step(state) != Step::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_have_the_names_the_page_uses() {
        let page = include_str!("../qml/Security.qml");
        for step in [
            Step::NotManaged, Step::EnrollKeys, Step::RequestKey, Step::ConfirmKey, Step::TurnOnSecureBoot,
            Step::RestartSigned, Step::BindTpm, Step::TestTpm, Step::Done,
        ] {
            assert!(page.contains(&format!("\"{}\"", name(step))), "{step:?}");
        }
    }

    #[test]
    fn only_known_actions_run_and_secrets_are_needed() {
        assert!(arguments("image").is_none());
        assert!(perform("nonsense", "").is_err());
        assert!(perform("bind-tpm", "\n").is_err());
    }
}
