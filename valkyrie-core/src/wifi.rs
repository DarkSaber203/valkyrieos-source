//! Joining Wi-Fi networks without a terminal.
//!
//! The password goes to NetworkManager over D-Bus inside a new saved connection, so it is never
//! on a command line where other programs could read it. The connection is then started with a
//! plain `nmcli connection up`, which offers no way to ask for a password: a wrong one fails at
//! once ("Secrets were required") instead of NetworkManager asking again and again. A
//! connection that did not work is deleted again, so a wrong password is never kept.
//! Everything here blocks; call it from another thread.

use std::{collections::HashMap, process::Command};

use zbus::zvariant::{OwnedValue, Value};

/// How a network is protected, from the SECURITY column of `nmcli device wifi list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// No password (including OWE, "enhanced open", which needs none either).
    Open,
    /// WPA or WPA2 with a password ("WPA-PSK").
    Psk,
    /// WPA3 only ("SAE").
    Sae,
    /// WEP or a company network (802.1X) that needs a user name or certificate: the advanced
    /// network setup handles those.
    Other,
}

pub fn security(column: &str) -> Security {
    let column = column.trim();
    if column.is_empty() || column == "--" || column == "OWE" {
        Security::Open
    } else if column.contains("802.1X") || column.contains("WEP") {
        Security::Other
    } else if column.contains("WPA3") && !column.contains("WPA2") && !column.contains("WPA1") {
        Security::Sae
    } else if column.contains("WPA") {
        Security::Psk
    } else {
        Security::Other
    }
}

/// Whether NetworkManager would take this password, and why not.
pub fn check_password(security: Security, password: &str) -> Result<(), &'static str> {
    match security {
        Security::Psk => {
            let hex = password.len() == 64 && password.chars().all(|c| c.is_ascii_hexdigit());
            let length = password.chars().count();
            if hex || ((8..=63).contains(&length) && password.chars().all(|c| (' '..='~').contains(&c))) {
                Ok(())
            } else {
                Err("A Wi-Fi password has 8 to 63 characters.")
            }
        }
        Security::Sae if password.is_empty() => Err("Type the network's password."),
        _ => Ok(()),
    }
}

/// How a try to connect ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Connected,
    WrongPassword,
    Failed(String),
}

/// Reads how `nmcli ... up` or `nmcli device wifi connect` ended.
pub fn outcome(succeeded: bool, errors: &str) -> Outcome {
    if succeeded {
        return Outcome::Connected;
    }
    let lower = errors.to_lowercase();
    if lower.contains("secrets were required") || lower.contains("no-secrets") || lower.contains("password") {
        return Outcome::WrongPassword;
    }
    let message = errors
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("NetworkManager did not say why.")
        .trim_start_matches("Error: ")
        .to_string();
    Outcome::Failed(message)
}

fn nmcli(args: &[&str]) -> Outcome {
    let result = Command::new("nmcli").args(args).env("LC_ALL", "C").output();
    match result {
        Ok(out) => outcome(out.status.success(), &String::from_utf8_lossy(&out.stderr)),
        Err(e) => Outcome::Failed(format!("nmcli did not start: {e}")),
    }
}

pub fn valid_uuid(uuid: &str) -> bool {
    !uuid.is_empty()
        && uuid.len() <= 64
        && !uuid.starts_with('-')
        && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Start a connection that is already saved, with the password it already has.
pub fn connect_saved(uuid: &str) -> Outcome {
    if !valid_uuid(uuid) {
        return Outcome::Failed("Invalid connection identifier.".into());
    }
    nmcli(&["--wait", "45", "connection", "up", "uuid", uuid])
}

/// Enable or disable NetworkManager auto-connect on a saved connection.
pub fn set_autoconnect(uuid: &str, enabled: bool) -> Outcome {
    if !valid_uuid(uuid) {
        return Outcome::Failed("Invalid connection identifier.".into());
    }
    let flag = if enabled { "yes" } else { "no" };
    nmcli(&["connection", "modify", "uuid", uuid, "connection.autoconnect", flag])
}

/// Remove a saved NetworkManager connection by UUID.
pub fn forget_saved(uuid: &str) -> Outcome {
    if !valid_uuid(uuid) {
        return Outcome::Failed("Invalid connection identifier.".into());
    }
    nmcli(&["connection", "delete", "uuid", uuid])
}

/// Join a network that needs no password. Uses NetworkManager's D-Bus API so an SSID starting
/// with `-` or matching an `nmcli` keyword cannot be misinterpreted as an option.
pub fn connect_open(ssid: &str) -> Outcome {
    join(ssid, Security::Open, "", false, None)
}

type Settings = HashMap<&'static str, HashMap<&'static str, OwnedValue>>;

fn value<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
    v.into().try_to_owned().expect("plain values can be owned")
}

/// The settings of a new saved Wi-Fi connection, as NetworkManager's `AddConnection` takes them.
fn settings(uuid: &str, ssid: &str, security: Security, password: &str, hidden: bool) -> Settings {
    let mut all = Settings::new();
    all.insert(
        "connection",
        HashMap::from([
            ("id", value(ssid)),
            ("uuid", value(uuid)),
            ("type", value("802-11-wireless")),
            ("autoconnect", value(true)),
        ]),
    );
    let mut wireless = HashMap::from([("ssid", value(ssid.as_bytes().to_vec())), ("mode", value("infrastructure"))]);
    if hidden {
        wireless.insert("hidden", value(true));
    }
    let key_management = match security {
        Security::Psk => Some("wpa-psk"),
        Security::Sae => Some("sae"),
        Security::Open | Security::Other => None,
    };
    if let Some(key_management) = key_management {
        wireless.insert("security", value("802-11-wireless-security"));
        all.insert("802-11-wireless-security", HashMap::from([("key-mgmt", value(key_management)), ("psk", value(password))]));
    }
    all.insert("802-11-wireless", wireless);
    all.insert("ipv4", HashMap::from([("method", value("auto"))]));
    all.insert("ipv6", HashMap::from([("method", value("auto"))]));
    all
}

fn add(settings: &Settings) -> zbus::Result<()> {
    let bus = zbus::blocking::Connection::system()?;
    bus.call_method(
        Some("org.freedesktop.NetworkManager"),
        "/org/freedesktop/NetworkManager/Settings",
        Some("org.freedesktop.NetworkManager.Settings"),
        "AddConnection",
        &(settings,),
    )?;
    Ok(())
}

/// Save a network with its password and connect to it. `replaces` is a saved connection for the
/// same network whose password no longer works: it goes once the new one is saved.
pub fn join(ssid: &str, security: Security, password: &str, hidden: bool, replaces: Option<&str>) -> Outcome {
    let uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid").unwrap_or_default().trim().to_string();
    if let Err(e) = add(&settings(&uuid, ssid, security, password, hidden)) {
        return Outcome::Failed(format!("NetworkManager did not save the network: {e}"));
    }
    if let Some(old) = replaces.filter(|u| valid_uuid(u)) {
        let _ = nmcli(&["connection", "delete", "uuid", old]);
    }
    let result = connect_saved(&uuid);
    if result != Outcome::Connected && valid_uuid(&uuid) {
        let _ = nmcli(&["connection", "delete", "uuid", &uuid]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_from_nmcli() {
        assert_eq!(security(""), Security::Open);
        assert_eq!(security("--"), Security::Open);
        assert_eq!(security("OWE"), Security::Open);
        assert_eq!(security("WPA2"), Security::Psk);
        assert_eq!(security("WPA1 WPA2"), Security::Psk);
        assert_eq!(security("WPA2 WPA3"), Security::Psk);
        assert_eq!(security("WPA3"), Security::Sae);
        assert_eq!(security("WPA2 802.1X"), Security::Other);
        assert_eq!(security("WEP"), Security::Other);
    }

    #[test]
    fn passwords_are_checked_before_trying() {
        assert!(check_password(Security::Psk, "correcthorse").is_ok());
        assert!(check_password(Security::Psk, "short").is_err());
        assert!(check_password(Security::Psk, &"a".repeat(64)).is_ok());
        assert!(check_password(Security::Psk, &"g".repeat(64)).is_err());
        assert!(check_password(Security::Psk, "naïve password").is_err());
        assert!(check_password(Security::Sae, "").is_err());
        assert!(check_password(Security::Sae, "x").is_ok());
        assert!(check_password(Security::Open, "").is_ok());
    }

    #[test]
    fn how_a_try_ended() {
        assert_eq!(outcome(true, ""), Outcome::Connected);
        assert_eq!(
            outcome(false, "Error: Connection activation failed: Secrets were required, but not provided.\n"),
            Outcome::WrongPassword
        );
        assert_eq!(
            outcome(false, "Error: Timeout expired (45 seconds)\n"),
            Outcome::Failed("Timeout expired (45 seconds)".into())
        );
        assert_eq!(outcome(false, ""), Outcome::Failed("NetworkManager did not say why.".into()));
    }

    #[test]
    fn the_saved_settings_have_the_right_shape() {
        use zbus::zvariant::Type;
        assert_eq!(Settings::SIGNATURE.to_string(), "a{sa{sv}}");
        let all = settings("u", "Cafe", Security::Psk, "secret123", true);
        assert_eq!(bool::try_from(&all["connection"]["autoconnect"]).unwrap(), true);
        let secrets = &all["802-11-wireless-security"];
        assert_eq!(<&str>::try_from(&secrets["key-mgmt"]).unwrap(), "wpa-psk");
        assert_eq!(<&str>::try_from(&secrets["psk"]).unwrap(), "secret123");
        assert_eq!(bool::try_from(&all["802-11-wireless"]["hidden"]).unwrap(), true);
        let open = settings("u", "Cafe", Security::Open, "", false);
        assert!(!open.contains_key("802-11-wireless-security"));
        assert_eq!(bool::try_from(&open["connection"]["autoconnect"]).unwrap(), true);
    }

    #[test]
    fn invalid_uuid_is_rejected_before_running_nmcli() {
        assert_eq!(set_autoconnect("--evil", true), Outcome::Failed("Invalid connection identifier.".into()));
        assert_eq!(forget_saved("bad uuid!"), Outcome::Failed("Invalid connection identifier.".into()));
        assert!(valid_uuid("ca3beb25-14c1-4c42-a85e-07e9f60b6fdc"));
    }
}
