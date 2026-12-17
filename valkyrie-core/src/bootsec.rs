//! Disk encryption, Secure Boot and TPM unlocking: what state the computer is in, and what the
//! user should do next. Nothing here changes anything; `valkyrie-boot` (root) does the work.
//!
//! The order is fixed, because each layer rests on the one before:
//! encrypt at install, get our signing key trusted, turn Secure Boot on, and only then let the
//! TPM unlock the disk. A TPM bound while anyone's boot loader is accepted protects nothing.

use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub const RECORD: &str = "/etc/valkyrie/security.json";
pub const STATE: &str = "/var/lib/valkyrie/boot/state.json";
pub const WRONG_PASSPHRASE: &str = "That passphrase does not open the disk.";
const EFIVARS: &str = "/sys/firmware/efi/efivars";
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
const IMAGE_SECURITY: &str = "d719b2cb-3d3a-4596-a3bc-dad00e67656f";
const SHIM: &str = "605dab50-e046-4300-abb6-3dd810dd8b23";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecureBoot {
    On,
    Off,
    /// The firmware holds no platform key and accepts new ones: the user cleared it on purpose.
    SetupMode,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Choice {
    #[default]
    None,
    Passphrase,
    Tpm,
}

/// What the installer found and what the user picked there. Holds states only, never a secret.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// `valkyrie-boot` looks after the boot files. False on systems installed before this
    /// existed: their boot setup is left alone until the user asks.
    pub managed: bool,
    pub encryption: Choice,
    pub secure_boot: SecureBoot,
    pub tpm_present: bool,
    pub tpm_usable: bool,
    pub windows: bool,
}

impl Record {
    pub fn load() -> Self {
        fs::read_to_string(RECORD)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
}

/// What `valkyrie-boot refresh` (root, at every start and after every change) found out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub managed: bool,
    pub choice: Choice,
    pub secure_boot: SecureBoot,
    pub tpm_usable: bool,
    pub windows: bool,
    /// The system disk is encrypted with LUKS2.
    pub encrypted: bool,
    pub passphrase: bool,
    pub recovery_key: bool,
    /// The firmware or shim accepts images signed with this computer's key.
    pub key_trusted: bool,
    /// A request to trust the key waits for the user on the blue MokManager screen.
    pub key_waiting: bool,
    /// This start went through our signed image (not some other entry).
    pub signed_start: bool,
    pub tpm_bound: bool,
    /// The TPM has opened the disk at a start since it was bound.
    pub tpm_worked: bool,
    /// It used to, but this start needed the passphrase: something it is bound to has changed.
    pub tpm_missed: bool,
    /// The start (boot id) the TPM key was made in. Still untested in a later one: it failed.
    pub tpm_bound_in: String,
    /// The firmware's list lacks the Microsoft certificate that shim is signed with. With Secure
    /// Boot on it would refuse to start this system until the owner allows it there.
    pub shim_refused: bool,
}

impl State {
    pub fn load() -> Self {
        fs::read_to_string(STATE)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
}

/// What the wizard shows. Every one has a way forward and a way to leave it for later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    /// Installed before this existed, or not started by UEFI.
    NotManaged,
    /// The firmware waits for keys: put ours (and Microsoft's) in.
    EnrollKeys,
    /// The key is not trusted and nothing is waiting: ask again.
    RequestKey,
    /// Restart and say yes on the blue screen.
    ConfirmKey,
    /// The key is trusted, but the firmware is not checking anything yet.
    TurnOnSecureBoot,
    /// Secure Boot is on, but this start came from another boot entry.
    RestartSigned,
    BindTpm,
    /// Bound: restart once to see it work.
    TestTpm,
    Done,
}

pub fn next_step(s: &State) -> Step {
    if s.secure_boot == SecureBoot::Unknown {
        // No UEFI variables to read: nothing here can be set up, and nothing is broken.
        return Step::Done;
    }
    if !s.managed {
        return Step::NotManaged;
    }
    if s.secure_boot == SecureBoot::SetupMode {
        return Step::EnrollKeys;
    }
    // The key comes before Secure Boot: turned on the other way round, the firmware would
    // refuse our own system.
    if !s.key_trusted {
        return if s.key_waiting { Step::ConfirmKey } else { Step::RequestKey };
    }
    if s.secure_boot == SecureBoot::Off {
        return Step::TurnOnSecureBoot;
    }
    if s.encrypted && s.choice == Choice::Tpm && s.tpm_usable {
        if !s.tpm_bound || s.tpm_missed {
            return if s.signed_start { Step::BindTpm } else { Step::RestartSigned };
        }
        if !s.tpm_worked {
            return Step::TestTpm;
        }
    }
    Step::Done
}

/// Why the TPM may not be bound now; None when it may. The helper asks this again itself: the
/// wizard's word is not enough.
pub fn tpm_refusal(s: &State) -> Option<&'static str> {
    if !s.encrypted {
        Some("The system disk is not encrypted, so there is nothing for the TPM to unlock.")
    } else if !s.tpm_usable {
        Some("This computer has no TPM 2.0 that can be used.")
    } else if s.secure_boot != SecureBoot::On {
        Some("Secure Boot is off. Turn it on first: without it the TPM would unlock the disk for anyone's boot loader.")
    } else if !s.key_trusted || !s.signed_start {
        Some("This start did not come through ValkyrieOS's signed boot image. Restart and try again.")
    } else if !s.passphrase || !s.recovery_key {
        Some("The disk must have both a passphrase and a recovery key before the TPM is added.")
    } else {
        None
    }
}

/// The contents of a UEFI variable, without the four attribute bytes in front.
fn variable(name: &str, vendor: &str) -> Option<Vec<u8>> {
    let bytes = fs::read(Path::new(EFIVARS).join(format!("{name}-{vendor}"))).ok()?;
    bytes.get(4..).map(<[u8]>::to_vec)
}

pub fn secure_boot() -> SecureBoot {
    let flag = |name| variable(name, GLOBAL).and_then(|v| v.first().copied());
    classify(flag("SecureBoot"), flag("SetupMode"), Path::new(EFIVARS).join("..").exists())
}

fn classify(secure: Option<u8>, setup: Option<u8>, uefi: bool) -> SecureBoot {
    match (secure, setup) {
        (_, Some(1)) => SecureBoot::SetupMode,
        (Some(1), _) => SecureBoot::On,
        (Some(0), _) => SecureBoot::Off,
        // UEFI firmware without the variable has no Secure Boot to turn on.
        _ if uefi => SecureBoot::Unknown,
        _ => SecureBoot::Unknown,
    }
}

fn holds(variable: Option<Vec<u8>>, certificate: &[u8]) -> bool {
    !certificate.is_empty()
        && variable.is_some_and(|v| v.windows(certificate.len()).any(|w| w == certificate))
}

/// shim's list of trusted keys, as it handed it to this start, or the request waiting for the
/// next one. `certificate` is the DER form.
pub fn shim_trusts(certificate: &[u8]) -> bool {
    holds(variable("MokListRT", SHIM), certificate)
}

pub fn shim_asked(certificate: &[u8]) -> bool {
    holds(variable("MokNew", SHIM), certificate)
}

pub fn firmware_trusts(certificate: &[u8]) -> bool {
    holds(variable("db", IMAGE_SECURITY), certificate)
}

/// Whether the firmware's list of trusted signers has neither of the two certificates Microsoft
/// signs shim with. "Secured-core" computers leave them out or switched off. False when the list
/// cannot be read, or is empty as in Setup Mode.
pub fn shim_refused() -> bool {
    variable("db", IMAGE_SECURITY).is_some_and(|db| lacks_shim_signer(&db))
}

fn lacks_shim_signer(db: &[u8]) -> bool {
    let has = |name: &str| db.windows(name.len()).any(|w| w == name.as_bytes());
    !db.is_empty() && !has("Microsoft Corporation UEFI CA 2011") && !has("Microsoft UEFI CA 2023")
}

/// The keys that open the firmware settings on this maker's computers, in case "Restart into the
/// firmware settings" does not. `vendor` is /sys/class/dmi/id/sys_vendor.
pub fn firmware_keys(vendor: &str) -> &'static str {
    let vendor = vendor.to_lowercase();
    let known: [(&str, &str); 17] = [
        ("dell", "F2"), ("alienware", "F2"), ("hewlett", "Esc, then F10"), ("hp", "Esc, then F10"),
        ("lenovo", "F2 or F1 (or Enter, then F1)"), ("asus", "F2 or Del"), ("acer", "F2"), ("micro-star", "Del"),
        ("gigabyte", "Del"), ("asrock", "F2 or Del"), ("framework", "F2"), ("samsung", "F2"), ("razer", "F1 or Del"),
        ("microsoft", "the Volume Up button, held while pressing Power"), ("system76", "F2"), ("toshiba", "F2"), ("lg", "F2"),
    ];
    known.iter().find(|(name, _)| vendor.starts_with(name)).map_or("Del, F2, F10, F12 or Esc", |(_, keys)| keys)
}

/// What the wizard remembers between starts, per user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminder {
    /// The step last shown.
    pub step: String,
    /// The start (kernel boot id) it was shown in.
    pub boot: String,
    /// Not before this time, in seconds since 1970, unless something has changed.
    pub until: u64,
}

/// Whether the wizard should open by itself at sign-in: the first time, when the last restart
/// moved things on (or a test failed), and after the time the user put it off for.
pub fn reminder_due(step: &str, boot: &str, last: Option<&Reminder>, now: u64) -> bool {
    match last {
        None => step != "done",
        Some(last) if last.step != step => true,
        // Restarted to test the TPM, and the passphrase was asked for all the same.
        Some(last) if step == "test-tpm" && last.boot != boot && last.until != u64::MAX => true,
        Some(last) => step != "done" && now >= last.until,
    }
}

/// One line of the security view: what it is about, how it stands, and whether that is good
/// (None: nothing to judge).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub label: &'static str,
    pub value: &'static str,
    pub good: Option<bool>,
}

/// The summary the wizard ends with and Settings always shows.
pub fn summary(s: &State) -> Vec<Line> {
    let line = |label, value, good| Line { label, value, good };
    let mut lines = vec![if s.encrypted {
        line("Disk encryption", "On", Some(true))
    } else {
        line("Disk encryption", "Off", Some(false))
    }];
    if s.encrypted {
        lines.push(if s.recovery_key {
            line("Recovery key", "Set", Some(true))
        } else {
            line("Recovery key", "None", Some(false))
        });
        lines.push(match (s.tpm_bound, s.tpm_worked, s.tpm_usable) {
            (true, ..) if s.tpm_missed => line("Disk unlocking", "Automatic, but the passphrase was needed this time", Some(false)),
            (true, true, _) => line("Disk unlocking", "Automatic, with this computer's TPM", Some(true)),
            (true, false, _) => line("Disk unlocking", "Automatic, not tested yet", None),
            (false, _, true) => line("Disk unlocking", "Passphrase at every start", Some(true)),
            (false, _, false) => line("Disk unlocking", "Passphrase at every start (no usable TPM 2.0)", Some(true)),
        });
    }
    lines.push(match s.secure_boot {
        SecureBoot::On if s.key_trusted => line("Secure Boot", "On", Some(true)),
        SecureBoot::On => line("Secure Boot", "On, without this system's key", Some(false)),
        SecureBoot::Off => line("Secure Boot", "Off", Some(false)),
        SecureBoot::SetupMode => line("Secure Boot", "Waiting for keys (Setup Mode)", Some(false)),
        SecureBoot::Unknown => line("Secure Boot", "Not available on this computer", None),
    });
    if s.secure_boot != SecureBoot::Unknown {
        lines.push(match (s.managed, s.key_trusted, s.key_waiting) {
            (false, ..) => line("Signed boot files", "Not set up", Some(false)),
            (true, true, _) => line("Signed boot files", "Set up, and trusted by this computer", Some(true)),
            (true, false, true) => line("Signed boot files", "Waiting for you at the next restart", None),
            (true, false, false) => line("Signed boot files", "Set up, but not trusted by this computer yet", Some(false)),
        });
    }
    lines
}

/// The entry systemd-boot started, such as `valkyrieos-linux-cachyos.efi`.
pub fn started_entry() -> Option<String> {
    let raw = variable("LoaderEntrySelected", "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f")?;
    let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
    String::from_utf16(&units).ok()
}

pub fn tpm_present() -> bool {
    fs::read_to_string("/sys/class/tpm/tpm0/tpm_version_major").is_ok_and(|v| v.trim() == "2")
}

/// systemd's recovery key alphabet: the letters that sit on the same keys on most keyboard
/// layouts, as the early boot prompt may not have the user's.
const MODHEX: &[u8; 16] = b"cbdefghijklnrtuv";

/// 256 random bits as eight dashed groups, the form `systemd-cryptenroll --recovery-key` uses
/// and the boot prompt expects. The dashes are part of it: typed without them it is refused.
pub fn recovery_key(random: &[u8; 32]) -> String {
    let mut out = String::with_capacity(71);
    for (i, byte) in random.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        out.push(MODHEX[(byte >> 4) as usize] as char);
        out.push(MODHEX[(byte & 15) as usize] as char);
    }
    out
}

pub fn is_recovery_key(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 8 && groups.iter().all(|g| g.len() == 8 && g.bytes().all(|b| MODHEX.contains(&b)))
}

/// The one-time password for the blue screen: typed on a US layout, whatever the keyboard is.
pub fn check_one_time_password(text: &str) -> Result<(), &'static str> {
    if !(8..=64).contains(&text.len()) {
        Err("Use 8 to 64 characters.")
    } else if !text.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()) {
        Err("Use only small letters a to z and digits: the blue screen may not know your keyboard layout.")
    } else {
        Ok(())
    }
}

/// What the LUKS2 header says: (passphrase, recovery key, TPM). `json` is
/// `cryptsetup luksDump --dump-json-metadata`.
pub fn key_slots(json: &str) -> Option<(bool, bool, bool)> {
    let header: serde_json::Value = serde_json::from_str(json).ok()?;
    let slots = header["keyslots"].as_object()?;
    let mut claimed: Vec<&str> = Vec::new();
    let (mut recovery, mut tpm) = (false, false);
    for token in header["tokens"].as_object().into_iter().flat_map(|t| t.values()) {
        let held: Vec<&str> = token["keyslots"].as_array().into_iter().flatten()
            .filter_map(|s| s.as_str()).filter(|s| slots.contains_key(*s)).collect();
        if held.is_empty() {
            continue;
        }
        recovery |= token["type"] == "systemd-recovery";
        tpm |= token["type"] == "systemd-tpm2";
        claimed.extend(held);
    }
    let passphrase = slots.keys().any(|s| !claimed.contains(&s.as_str()));
    Some((passphrase, recovery, tpm))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> State {
        State {
            managed: true, choice: Choice::Tpm, secure_boot: SecureBoot::On, tpm_usable: true,
            windows: false, encrypted: true, passphrase: true, recovery_key: true, key_trusted: true,
            key_waiting: false, signed_start: true, tpm_bound: false, tpm_worked: false,
            tpm_missed: false, tpm_bound_in: String::new(), shim_refused: false,
        }
    }

    #[test]
    fn steps_come_in_order() {
        let mut s = State { secure_boot: SecureBoot::Off, key_trusted: false, signed_start: true, ..ready() };
        assert_eq!(next_step(&s), Step::RequestKey);
        s.key_waiting = true;
        assert_eq!(next_step(&s), Step::ConfirmKey);
        // Skipped on the blue screen: shim drops the request, so we ask again.
        s.key_waiting = false;
        assert_eq!(next_step(&s), Step::RequestKey);
        s.key_trusted = true;
        assert_eq!(next_step(&s), Step::TurnOnSecureBoot);
        s.secure_boot = SecureBoot::On;
        assert_eq!(next_step(&s), Step::BindTpm);
        s.tpm_bound = true;
        assert_eq!(next_step(&s), Step::TestTpm);
        s.tpm_worked = true;
        assert_eq!(next_step(&s), Step::Done);
        // A firmware update changed what the TPM key is bound to.
        s.tpm_missed = true;
        assert_eq!(next_step(&s), Step::BindTpm);
        // With Secure Boot off that comes first.
        s.secure_boot = SecureBoot::Off;
        assert_eq!(next_step(&s), Step::TurnOnSecureBoot);
    }

    #[test]
    fn other_choices_and_missing_hardware_end_well() {
        assert_eq!(next_step(&State { managed: false, ..ready() }), Step::NotManaged);
        // Started the old BIOS way: nothing to set up, so nothing is offered.
        assert_eq!(next_step(&State::default()), Step::Done);
        assert_eq!(next_step(&State { secure_boot: SecureBoot::SetupMode, key_trusted: false, ..ready() }), Step::EnrollKeys);
        assert_eq!(next_step(&State { choice: Choice::Passphrase, ..ready() }), Step::Done);
        assert_eq!(next_step(&State { encrypted: false, choice: Choice::None, ..ready() }), Step::Done);
        assert_eq!(next_step(&State { tpm_usable: false, ..ready() }), Step::Done);
        assert_eq!(next_step(&State { signed_start: false, ..ready() }), Step::RestartSigned);
        assert_eq!(next_step(&State { secure_boot: SecureBoot::Unknown, ..ready() }), Step::Done);
    }

    #[test]
    fn the_tpm_is_refused_until_everything_under_it_stands() {
        assert_eq!(tpm_refusal(&ready()), None);
        for broken in [
            State { encrypted: false, ..ready() },
            State { tpm_usable: false, ..ready() },
            State { secure_boot: SecureBoot::Off, ..ready() },
            State { secure_boot: SecureBoot::SetupMode, ..ready() },
            State { key_trusted: false, ..ready() },
            State { signed_start: false, ..ready() },
            State { passphrase: false, ..ready() },
            State { recovery_key: false, ..ready() },
        ] {
            assert!(tpm_refusal(&broken).is_some(), "{broken:?}");
        }
    }

    #[test]
    fn the_wizard_comes_back_only_when_it_should() {
        let seen = |step: &str, until| Reminder { step: step.into(), boot: "a".into(), until };
        assert!(reminder_due("request-key", "a", None, 10));
        assert!(!reminder_due("done", "a", None, 10));
        // Put off: quiet until then, whatever number of restarts.
        assert!(!reminder_due("request-key", "b", Some(&seen("request-key", 100)), 10));
        assert!(reminder_due("request-key", "b", Some(&seen("request-key", 100)), 100));
        // Something moved on, the end included.
        assert!(reminder_due("turn-on-secure-boot", "b", Some(&seen("confirm-key", 100)), 10));
        assert!(reminder_due("done", "b", Some(&seen("test-tpm", 100)), 10));
        assert!(!reminder_due("done", "b", Some(&seen("done", 0)), 10));
        // The test restart did not unlock by itself.
        assert!(!reminder_due("test-tpm", "a", Some(&seen("test-tpm", 100)), 10));
        assert!(reminder_due("test-tpm", "b", Some(&seen("test-tpm", 100)), 10));
        assert!(!reminder_due("request-key", "b", Some(&seen("request-key", u64::MAX)), 10));
    }

    #[test]
    fn the_summary_does_not_flatter() {
        let value = |s: &State, label: &str| summary(s).into_iter().find(|l| l.label == label).map(|l| (l.value, l.good));
        assert_eq!(value(&State { encrypted: false, ..ready() }, "Disk encryption"), Some(("Off", Some(false))));
        assert_eq!(value(&State { encrypted: false, ..ready() }, "Disk unlocking"), None);
        assert_eq!(value(&State { tpm_bound: true, ..ready() }, "Disk unlocking").unwrap().1, None);
        assert_eq!(value(&State { key_trusted: false, ..ready() }, "Secure Boot").unwrap().1, Some(false));
        assert_eq!(value(&ready(), "Secure Boot"), Some(("On", Some(true))));
    }

    #[test]
    fn firmware_that_would_refuse_shim_is_noticed() {
        assert!(!lacks_shim_signer(b""));
        assert!(lacks_shim_signer(b"..Microsoft Windows Production PCA 2011.."));
        assert!(!lacks_shim_signer(b"..Microsoft Corporation UEFI CA 2011.."));
        assert!(!lacks_shim_signer(b"..Microsoft UEFI CA 2023.."));
        assert_eq!(firmware_keys("Dell Inc."), "F2");
        assert_eq!(firmware_keys("QEMU"), "Del, F2, F10, F12 or Esc");
    }

    #[test]
    fn recovery_keys_are_recognised() {
        let key = recovery_key(&[0x5a; 32]);
        assert!(is_recovery_key(&key));
        for bad in ["", "cbdefghi", &key[1..], &key.replace('-', ""), &key.replace('-', "a")] {
            assert!(!is_recovery_key(bad), "{bad}");
        }
    }

    #[test]
    fn firmware_flags() {
        assert_eq!(classify(Some(0), Some(1), true), SecureBoot::SetupMode);
        assert_eq!(classify(Some(1), Some(0), true), SecureBoot::On);
        assert_eq!(classify(Some(0), Some(0), true), SecureBoot::Off);
        assert_eq!(classify(None, None, false), SecureBoot::Unknown);
    }

    #[test]
    fn recovery_keys_have_systemds_form() {
        let key = recovery_key(&[0u8; 32]);
        assert_eq!(key, ["cccccccc"; 8].join("-"));
        let key = recovery_key(&std::array::from_fn(|i| i as u8 * 7));
        assert_eq!(key.len(), 71);
        assert!(key.bytes().all(|b| b == b'-' || MODHEX.contains(&b)));
    }

    #[test]
    fn one_time_passwords_can_be_typed_on_any_keyboard() {
        assert!(check_one_time_password("fjord4711").is_ok());
        for bad in ["short1", "Capital2026", "with space", "ümlaut2026", "semi;colon9"] {
            assert!(check_one_time_password(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn slots_are_told_apart_by_their_tokens() {
        let dump = r#"{"keyslots":{"0":{},"1":{},"2":{}},"tokens":{
            "0":{"type":"systemd-recovery","keyslots":["1"]},"1":{"type":"systemd-tpm2","keyslots":["2"]}}}"#;
        assert_eq!(key_slots(dump), Some((true, true, true)));
        // A token whose slot was wiped does not count, and a TPM alone is no passphrase.
        let dump = r#"{"keyslots":{"2":{}},"tokens":{
            "0":{"type":"systemd-recovery","keyslots":["1"]},"1":{"type":"systemd-tpm2","keyslots":["2"]}}}"#;
        assert_eq!(key_slots(dump), Some((false, false, true)));
        assert_eq!(key_slots("not json"), None);
    }

    #[test]
    fn a_certificate_is_found_inside_a_signature_list() {
        assert!(holds(Some(vec![9, 9, 1, 2, 3, 9]), &[1, 2, 3]));
        assert!(!holds(Some(vec![1, 2]), &[1, 2, 3]));
        assert!(!holds(Some(vec![1, 2]), &[]));
        assert!(!holds(None, &[1]));
    }
}
