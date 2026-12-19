//! Pages that read and change the system through its own command line tools.

use std::{cell::RefCell, collections::HashSet, fs, io::{Read, Seek, SeekFrom}, os::unix::fs::MetadataExt, path::{Path, PathBuf}, process::Command, time::Duration};
use serde_json::{json, Value};

use valkyrie_core::{
    config::{self, Settings},
    fileops,
    i18n::tr,
    printers::{self as printing, Device},
    run::{self, output},
    session::{self, Session},
    sound::{self, Group},
    wifi::{self, Outcome, Security},
};

use super::ui::{
    ask, background, button, choice, close_dialog, confirm, copyable, entry, every, forget, in_terminal, labelled_toggle, later,
    notify, open_page, pick, refresh, refresh_page, scale, toggle, value, Control, Question, Ui,
};

/// A command's output in English, so that it can be read by this program.
pub fn plain(program: &str, args: &[&str]) -> Option<String> {
    let mut all = vec!["LC_ALL=C", "timeout", "8", program];
    all.extend_from_slice(args);
    output("env", &all)
}

fn start(program: &str, args: &[&str]) {
    run::start(program, args);
}

// ---- Network

/// Splits one line of `nmcli -t` output, where ':' inside a value is written as "\:".
fn nmcli_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut characters = line.chars();
    while let Some(c) = characters.next() {
        match c {
            '\\' => fields.last_mut().unwrap().extend(characters.next()),
            ':' => fields.push(String::new()),
            _ => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

/// `nmcli -t device show`: one list of (key, value) for each device.
fn devices(text: &str) -> Vec<Vec<(String, String)>> {
    let mut all: Vec<Vec<(String, String)>> = Vec::new();
    for line in text.lines() {
        // Only the first ':' separates; addresses are full of them.
        let Some((key, value)) = line.split_once(':') else { continue };
        if key == "GENERAL.DEVICE" || all.is_empty() {
            all.push(Vec::new());
        }
        if let Some(device) = all.last_mut() {
            device.push((key.to_string(), value.replace("\\:", ":")));
        }
    }
    all
}

fn connection_details(page: &mut Ui) {
    let Some(text) = plain("nmcli", &["-t", "device", "show"]) else { return };
    for device in devices(&text) {
        let get = |start: &str| -> String {
            let found: Vec<&str> = device
                .iter()
                .filter(|(key, value)| key.starts_with(start) && !value.is_empty() && value != "--")
                .map(|(_, value)| value.as_str())
                .collect();
            found.join(", ")
        };
        let (name, kind) = (get("GENERAL.DEVICE"), get("GENERAL.TYPE"));
        if !matches!(kind.as_str(), "wifi" | "ethernet" | "wireguard" | "tun") {
            continue;
        }
        let title = match kind.as_str() {
            "wifi" => "Wireless",
            "ethernet" => "Wired",
            _ => "VPN",
        };
        page.section(&format!("{} · {name}", tr(title)));
        for (label, text) in [
            ("State", get("GENERAL.STATE")),
            ("Connection", get("GENERAL.CONNECTION")),
            ("IPv4 address", get("IP4.ADDRESS")),
            ("IPv6 address", get("IP6.ADDRESS")),
            ("Gateway", get("IP4.GATEWAY")),
            ("DNS servers", get("IP4.DNS")),
            ("Hardware address", get("GENERAL.HWADDR")),
        ] {
            if !text.is_empty() {
                page.row(label, copyable(&text));
            }
        }
    }
}

fn nmcli(args: &[&str]) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    background(
        move || {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            plain("nmcli", &args).is_some()
        },
        |worked| {
            if !worked {
                notify("Network", "That did not work. The advanced network setup has more detail.");
            }
            forget("nearby");
            refresh_page("network");
        },
    );
}

struct SavedConnection {
    uuid: String,
    kind: String,
    active: bool,
    autoconnect: bool,
    name: String,
}

/// Saved connections, excluding loopback.
fn saved() -> Vec<SavedConnection> {
    let text = plain("nmcli", &["-t", "-f", "UUID,TYPE,ACTIVE,AUTOCONNECT,NAME", "connection", "show"]).unwrap_or_default();
    text.lines()
        .map(nmcli_fields)
        .filter(|f| f.len() >= 5 && f[1] != "loopback")
        .map(|f| SavedConnection {
            uuid: f[0].clone(),
            kind: f[1].clone(),
            active: f[2] == "yes",
            autoconnect: f[3] == "yes",
            name: f[4].clone(),
        })
        .collect()
}

fn is_wifi(kind: &str) -> bool {
    kind == "802-11-wireless"
}

/// Wired connections, VPNs and the rest: Wi-Fi has its own list.
fn other_connections(page: &mut Ui, saved: &[SavedConnection]) {
    let others: Vec<_> = saved.iter().filter(|c| !is_wifi(&c.kind)).collect();
    if others.is_empty() {
        return;
    }
    page.section("Other saved connections");
    for entry in others {
        let (uuid, active) = (entry.uuid.clone(), entry.active);
        let kind = match entry.kind.as_str() {
            "802-3-ethernet" => tr("wired"),
            "vpn" | "wireguard" => "VPN".to_string(),
            other => other.to_string(),
        };
        let id = uuid.clone();
        let switch = button(if active { "Disconnect" } else { "Connect" }, move || {
            nmcli(&["connection", if active { "down" } else { "up" }, "uuid", &id]);
        });
        let forget_it = button("Forget", move || nmcli(&["connection", "delete", "uuid", &uuid]));
        page.row_with(&format!("{}   ({kind})", entry.name), vec![switch, forget_it]);
    }
}

thread_local! {
    /// The networks being connected to now, by name.
    static CONNECTING: RefCell<HashSet<String>> = RefCell::default();
}

fn connecting(ssid: &str) -> bool {
    CONNECTING.with(|c| c.borrow().contains(ssid))
}

fn set_connecting(ssid: &str, on: bool) {
    CONNECTING.with(|c| {
        if on {
            c.borrow_mut().insert(ssid.to_string());
        } else {
            c.borrow_mut().remove(ssid);
        }
    });
    forget("nearby");
    refresh_page("network");
}

/// Ask for a Wi-Fi password and join the network. `ssid` is `None` for a hidden network, whose
/// name is asked for too (with no password it is taken to be open). `replaces` is a saved
/// connection whose password no longer works.
fn password(ssid: Option<String>, security: Security, replaces: Option<String>, error: String) {
    let text = match &ssid {
        Some(ssid) => format!("{} \u{201C}{ssid}\u{201D}.", tr("Type the password for")),
        None => tr("Type the name of the hidden network and its password (none for an open network)."),
    };
    let question = Question {
        title: "Wi-Fi".into(),
        text,
        accept: "Connect".into(),
        field: "Password".into(),
        password: true,
        error,
        name: if ssid.is_none() { "Network name".into() } else { String::new() },
        ..Question::default()
    };
    let again = question.clone();
    ask(question, move |ok, typed| {
        if !ok {
            return;
        }
        let complain = |words: String| password(ssid.clone(), security, replaces.clone(), words);
        let name = ssid.clone().unwrap_or_else(|| typed.name.trim().to_string());
        if name.is_empty() {
            return complain(tr("Type the network's name."));
        }
        // A hidden network's kind cannot be seen: a password means WPA/WPA2.
        let kind = match (security, ssid.is_some()) {
            (_, false) if typed.text.is_empty() => Security::Open,
            (_, false) => Security::Psk,
            (kind, true) => kind,
        };
        if let Err(e) = wifi::check_password(kind, &typed.text) {
            return complain(tr(e));
        }
        // The question stays, greyed out, until NetworkManager has answered.
        ask(Question { busy: true, error: String::new(), ..again.clone() }, |_, _| {});
        let (hidden, replaces_now, ssid_kept, shown) = (ssid.is_none(), replaces.clone(), ssid.clone(), name.clone());
        let secret = typed.text.clone();
        let replaces = replaces.clone();
        background(
            move || wifi::join(&name, kind, &secret, hidden, replaces_now.as_deref()),
            move |outcome| match outcome {
                Outcome::Connected => {
                    close_dialog();
                    notify("Wi-Fi", &format!("{} {shown}", tr("Connected to")));
                    forget("nearby");
                    refresh_page("network");
                }
                Outcome::WrongPassword => {
                    password(ssid_kept, security, replaces, tr("That password did not work. Check it and try again."))
                }
                Outcome::Failed(why) => password(ssid_kept, security, replaces, format!("{} {why}", tr("Could not connect:"))),
            },
        );
    });
}

/// Connect to a Wi-Fi network: a saved one with its saved password, an open one at once, and
/// any other after asking for the password.
fn join(ssid: &str, security: Security, saved: Option<String>) {
    if saved.is_none() && matches!(security, Security::Psk | Security::Sae) {
        return password(Some(ssid.to_string()), security, None, String::new());
    }
    if security == Security::Other && saved.is_none() {
        return notify("Wi-Fi", "This network needs a user name or a certificate. Set it up with Advanced network setup.");
    }
    set_connecting(ssid, true);
    let owned = ssid.to_string();
    background(
        {
            let (ssid, saved) = (owned.clone(), saved.clone());
            move || match &saved {
                Some(uuid) => wifi::connect_saved(uuid),
                None => wifi::connect_open(&ssid),
            }
        },
        move |outcome| {
            set_connecting(&owned, false);
            match outcome {
                Outcome::Connected => {}
                // The saved password stopped working (it was changed on the router, say).
                Outcome::WrongPassword if security != Security::Open => password(
                    Some(owned.clone()),
                    security,
                    saved,
                    tr("The saved password did not work. Type the new one."),
                ),
                Outcome::WrongPassword | Outcome::Failed(_) => {
                    notify("Wi-Fi", &format!("{} {owned}.", tr("Could not connect to")));
                }
            }
        },
    );
}

fn connect_button(ssid: &str, security: Security, saved: Option<String>) -> Control {
    if connecting(ssid) {
        return button("Connecting…", || {}).enabled(false);
    }
    let ssid = ssid.to_string();
    button("Connect", move || join(&ssid, security, saved.clone()))
}

pub fn network(page: &mut Ui) {
    if plain("nmcli", &["radio", "wifi"]).is_none() {
        page.note("NetworkManager is not running, so network settings are unavailable.");
        return;
    }
    if valkyrie_core::connectivity::now().is_some_and(|(state, ..)| state == valkyrie_core::connectivity::State::Portal) {
        page.section("Sign in to the network");
        page.note("This network needs you to sign in on a web page.");
        page.line(vec![button("Open sign-in page", valkyrie_core::connectivity::open_sign_in).style("primary")]);
    }
    page.section("Wi-Fi");
    let has_wifi = run::wifi();
    match has_wifi {
        Some(on) => page.row("Wi-Fi", toggle(on, |on| {
            start("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]);
        })),
        None => page.note("This computer has no Wi-Fi hardware."),
    }
    let all_off = plain("nmcli", &["networking"]).is_some_and(|s| s.trim() == "disabled");
    page.row("Offline (all networking off)", toggle(all_off, |on| {
        start("nmcli", &["networking", if on { "off" } else { "on" }]);
    }));

    // Networks joined before: their passwords are kept, so they connect with one click.
    let saved = saved();
    let known: Vec<&SavedConnection> = saved.iter().filter(|c| is_wifi(&c.kind)).collect();
    if !known.is_empty() {
        page.section("Known networks");
        for entry in &known {
            let uuid = entry.uuid.clone();
            let forget_id = uuid.clone();
            let auto_id = uuid.clone();
            let auto_label = value(&tr("Auto-connect"));
            let auto_switch = labelled_toggle(&format!("{} – {}", entry.name, tr("Auto-connect")), entry.autoconnect, move |on| {
                let id = auto_id.clone();
                background(
                    move || wifi::set_autoconnect(&id, on) == wifi::Outcome::Connected,
                    |worked| {
                        if !worked {
                            notify("Network", "That did not work. The advanced network setup has more detail.");
                        }
                        refresh_page("network");
                    },
                );
            });
            let forget_it = button("Forget", move || nmcli(&["connection", "delete", "uuid", &forget_id]));
            let first = if entry.active {
                let id = uuid.clone();
                button("Disconnect", move || nmcli(&["connection", "down", "uuid", &id]))
            } else {
                connect_button(&entry.name, Security::Psk, Some(uuid.clone()))
            };
            let title = if entry.active { format!("{}   ({})", entry.name, tr("connected")) } else { entry.name.clone() };
            page.row_with(&title, vec![auto_label, auto_switch, first, forget_it]);
        }
    }

    if has_wifi == Some(true) {
        page.section("Networks nearby");
        let nearby = later("nearby", || plain("nmcli", &["-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list"]));
        match nearby {
            None => page.note("Looking for networks…"),
            Some(result) => {
                let known_names: Vec<&str> = known.iter().map(|c| c.name.as_str()).collect();
                let (mut seen, mut shown) = (Vec::new(), 0);
                for fields in result.unwrap_or_default().lines().map(nmcli_fields) {
                    let [in_use, signal, security, ssid] = &fields[..] else { continue };
                    if ssid.is_empty() || seen.contains(ssid) {
                        continue;
                    }
                    seen.push(ssid.clone());
                    // Known ones are in the list above.
                    if known_names.contains(&ssid.as_str()) {
                        continue;
                    }
                    shown += 1;
                    let kind = wifi::security(security);
                    let detail = if kind == Security::Open { tr("open") } else { security.clone() };
                    let title = format!("{ssid}   ({signal}%, {detail})");
                    let control = if in_use == "*" { value(&tr("Connected")) } else { connect_button(ssid, kind, None) };
                    page.row(&title, control);
                }
                if seen.is_empty() {
                    page.note("No Wi-Fi networks found.");
                } else if shown == 0 {
                    page.note("No other networks nearby.");
                }
            }
        }
    }
    page.line(vec![
        button("Look again", || {
            start("nmcli", &["device", "wifi", "rescan"]);
            forget("nearby");
            refresh();
        }),
        button("Join a hidden network", || password(None, Security::Psk, None, String::new())),
        button("Advanced network setup", || start("valkyrie-terminal", &["--", "nmtui"])),
    ]);

    connection_details(page);
    other_connections(page, &saved);

    page.section("Import a VPN");
    page.row(
        "WireGuard (.conf) or OpenVPN (.ovpn) file",
        entry("/home/you/Downloads/office.conf", "Import", ".", |path| {
            let kind = if path.ends_with(".ovpn") { "openvpn" } else { "wireguard" };
            if let Ok(canon) = std::fs::canonicalize(&path) {
                if canon.is_file() {
                    if let Some(s) = canon.to_str() {
                        nmcli(&["connection", "import", "type", kind, "file", s]);
                        return;
                    }
                }
            }
            notify("Import a VPN", "There is no file at that place.");
        }),
    );
}

// ---- Firewall (UFW)

thread_local! {
    /// Rules are loaded only after someone asks to view them, because UFW status needs admin rights.
    static FIREWALL_RULES: RefCell<Option<Result<String, String>>> = const { RefCell::new(None) };
}

fn ufw_installed() -> bool {
    Path::new("/usr/bin/ufw").is_file()
}

/// UFW keeps its startup preference in a readable config file, so opening Settings does not prompt
/// for an administrator password just to see the switch state.
fn ufw_enabled_config() -> Option<bool> {
    fs::read_to_string("/etc/ufw/ufw.conf").ok()?.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        if key.trim() != "ENABLED" {
            return None;
        }
        match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "yes" | "true" | "1" => Some(true),
            "no" | "false" | "0" => Some(false),
            _ => None,
        }
    })
}

fn ufw_running() -> bool {
    plain("systemctl", &["is-active", "ufw.service"]).is_some_and(|state| state.trim() == "active")
}

/// UFW changes are passed as separate, fixed arguments to pkexec. User text is accepted only after
/// it has been reduced to a numeric port plus an optional tcp/udp protocol.
fn ufw_command(args: Vec<String>) -> Result<String, String> {
    let result = Command::new("pkexec")
        .arg("/usr/bin/ufw")
        .args(args)
        .output()
        .map_err(|error| format!("Could not start UFW: {error}"))?;
    if result.status.success() {
        Ok(String::from_utf8_lossy(&result.stdout).trim().to_string())
    } else {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_string();
        Err(if detail.is_empty() { "Authentication was cancelled or UFW could not apply the change.".into() } else { detail })
    }
}

fn ufw_changed(args: Vec<String>) {
    background(move || ufw_command(args), |result| {
        FIREWALL_RULES.with(|rules| *rules.borrow_mut() = None);
        match result {
            Ok(_) => notify("Firewall", "UFW was updated."),
            Err(error) => notify("Firewall", &format!("UFW could not be updated: {error}")),
        }
        refresh_page("firewall");
    });
}

fn set_firewall_enabled(enabled: bool) {
    if enabled {
        confirm(
            "Enable the firewall?",
            "UFW blocks unsolicited incoming connections by default. Add rules for services you need, such as remote access or file sharing, before enabling it. Existing incoming connections may be interrupted.",
            "Enable",
            || ufw_changed(vec!["--force".into(), "enable".into()]),
        );
    } else {
        confirm(
            "Disable the firewall?",
            "This stops UFW filtering network traffic now and at startup.",
            "Disable",
            || ufw_changed(vec!["disable".into()]),
        );
    }
}

fn valid_ufw_port(input: &str) -> Option<String> {
    let input = input.trim();
    let (port, protocol) = match input.split_once('/') {
        Some((port, protocol)) if !protocol.is_empty() && !protocol.contains('/') => (port, protocol),
        Some(_) => return None,
        None => (input, ""),
    };
    let Ok(number) = port.parse::<u16>() else { return None };
    if input.len() > 10 || !port.bytes().all(|byte| byte.is_ascii_digit()) || number == 0 {
        return None;
    }
    if !protocol.is_empty() && !matches!(protocol, "tcp" | "udp") {
        return None;
    }
    Some(if protocol.is_empty() { port.to_string() } else { format!("{port}/{protocol}") })
}

fn edit_ufw_port(allow: bool) {
    let title = if allow { "Allow an incoming port" } else { "Block an incoming port" };
    let action = if allow { "Allow" } else { "Block" };
    ask(
        Question {
            title: title.into(),
            text: "Enter a port such as 443, 22/tcp, or 53/udp. Leaving off the protocol applies the rule to both TCP and UDP.".into(),
            accept: action.into(),
            field: "Port/protocol".into(),
            ..Question::default()
        },
        move |ok, answer| {
            if !ok {
                return;
            }
            let Some(port) = valid_ufw_port(&answer.text) else {
                return notify("Firewall", "Enter a port from 1 to 65535, optionally followed by /tcp or /udp.");
            };
            ufw_changed(vec![if allow { "allow" } else { "deny" }.into(), "in".into(), port]);
        },
    );
}

fn refresh_ufw_rules() {
    FIREWALL_RULES.with(|rules| *rules.borrow_mut() = Some(Err("Loading UFW rules…".into())));
    refresh_page("firewall");
    background(
        || ufw_command(vec!["status".into(), "numbered".into()]),
        |result| {
            FIREWALL_RULES.with(|rules| *rules.borrow_mut() = Some(result));
            refresh_page("firewall");
        },
    );
}

fn numbered_ufw_rules(status: &str) -> Vec<(u32, String)> {
    status.lines().filter_map(|line| {
        let line = line.trim();
        let body = line.strip_prefix('[')?.split_once(']')?;
        let number = body.0.trim().parse().ok()?;
        let rule = body.1.trim();
        (!rule.is_empty()).then(|| (number, rule.to_string()))
    }).collect()
}

fn remove_ufw_rule(number: u32, rule: String) {
    confirm(
        "Remove firewall rule?",
        &format!("Remove rule #{number}: {rule}?"),
        "Remove",
        move || ufw_changed(vec!["--force".into(), "delete".into(), number.to_string()]),
    );
}

pub fn firewall(page: &mut Ui) {
    page.section("UFW firewall");
    if !ufw_installed() {
        page.note("UFW is not installed. Install the ValkyrieOS system update to add firewall support.");
        return;
    }

    let configured = ufw_enabled_config();
    let running = ufw_running();
    let state = match (configured, running) {
        (Some(true), true) => "On",
        (Some(true), false) => "Enabled for startup, but not active now",
        (Some(false), true) => "Active now, but disabled for startup",
        (Some(false), false) => "Off",
        (None, true) => "Active now",
        (None, false) => "Unknown",
    };
    page.row("Current status", value(&tr(state)));
    if configured.is_some() {
        page.row("Enable UFW now and at startup", toggle(running, set_firewall_enabled));
    } else {
        page.note("The UFW startup setting could not be read.");
    }
    page.note("A new UFW setup denies incoming traffic by default. Review existing rules and add any service ports you need before enabling it.");

    page.section("Incoming rules");
    page.line(vec![
        button("Allow port…", || edit_ufw_port(true)),
        button("Block port…", || edit_ufw_port(false)),
        button("Refresh rules", refresh_ufw_rules),
    ]);
    let rules = FIREWALL_RULES.with(|rules| rules.borrow().clone());
    match rules {
        None => page.note("Choose Refresh rules to view UFW’s current numbered rules. Viewing them asks for administrator authentication."),
        Some(Err(error)) => page.note(&error),
        Some(Ok(status)) => {
            if let Some(state) = status.lines().find_map(|line| line.trim().strip_prefix("Status:")) {
                page.row("Live UFW status", value(&tr(state.trim())));
            }
            let rules = numbered_ufw_rules(&status);
            if rules.is_empty() {
                page.note("No UFW rules are listed.");
            }
            for (number, rule) in rules {
                let shown = rule.clone();
                page.row_with(&format!("#{number}  {rule}"), vec![button("Remove", move || remove_ufw_rule(number, shown.clone()))]);
            }
        }
    }
}

// ---- Bluetooth

fn valid_bt_mac(addr: &str) -> bool {
    addr.len() == 17
        && addr.as_bytes().iter().enumerate().all(|(i, &b)| {
            if i % 3 == 2 { b == b':' } else { b.is_ascii_hexdigit() }
        })
}

/// Lines like "Device AA:BB:CC:DD:EE:FF Name": address and name.
fn bluetooth_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, ' ');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("Device"), Some(address), Some(name)) if valid_bt_mac(address) => {
                    Some((address.to_string(), name.to_string()))
                }
                _ => None,
            }
        })
        .collect()
}

/// Run `bluetoothctl` away from the interface, then show the new state.
fn bluetooth_do(args: [String; 2]) {
    if !valid_bt_mac(&args[1]) {
        return;
    }
    background(
        move || output("timeout", &["20", "bluetoothctl", &args[0], "--", &args[1]]).is_some(),
        |worked| {
            if !worked {
                notify("Bluetooth", "The device did not answer.");
            }
            refresh_page("bluetooth");
        },
    );
}

thread_local! {
    static SEARCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn bluetooth(page: &mut Ui) {
    let state = plain("bluetoothctl", &["show"]).filter(|t| t.contains("Powered:"));
    let Some(state) = state else {
        page.note("No Bluetooth adapter was found.");
        return;
    };
    page.section("Adapter");
    page.row("Bluetooth", toggle(state.contains("Powered: yes"), |on| {
        start("bluetoothctl", &["power", if on { "on" } else { "off" }]);
    }));
    page.row("Visible to other devices", toggle(state.contains("Discoverable: yes"), |on| {
        start("bluetoothctl", &["discoverable", if on { "on" } else { "off" }]);
    }));

    page.section("Devices");
    let known = bluetooth_devices(&plain("bluetoothctl", &["devices"]).unwrap_or_default());
    if known.is_empty() {
        page.note("No devices yet. Put one in pairing mode and search.");
    }
    for (address, name) in known {
        let info = plain("bluetoothctl", &["info", "--", &address]).unwrap_or_default();
        let (paired, connected) = (info.contains("Paired: yes"), info.contains("Connected: yes"));
        let mut buttons = Vec::new();
        let target = address.clone();
        if paired {
            let verb = if connected { "disconnect" } else { "connect" };
            buttons.push(button(if connected { "Disconnect" } else { "Connect" }, move || {
                bluetooth_do([verb.to_string(), target.clone()]);
            }));
        } else {
            buttons.push(button("Pair", move || {
                let script = "bluetoothctl pair \"$1\" && bluetoothctl trust \"$1\" && bluetoothctl connect \"$1\"";
                in_terminal("Pair a Bluetooth device", script, &[&target], |_| refresh_page("bluetooth"));
            }));
        }
        buttons.push(button("Remove", move || bluetooth_do(["remove".to_string(), address.clone()])));
        let title = if connected { format!("{name}   ({})", tr("connected")) } else { name };
        page.row_with(&title, buttons);
    }
    let searching = SEARCHING.with(std::cell::Cell::get);
    let search = if searching {
        button("Searching for 12 seconds…", || {}).enabled(false)
    } else {
        button("Search for devices", || {
            SEARCHING.with(|s| s.set(true));
            refresh();
            background(
                || output("timeout", &["15", "bluetoothctl", "--timeout", "12", "scan", "on"]),
                |_| {
                    SEARCHING.with(|s| s.set(false));
                    refresh_page("bluetooth");
                },
            );
        })
    };
    page.line(vec![search]);
}

// ---- Sound

/// From `pactl list sinks` (or sources): each device's name and description.
fn sound_devices(text: &str) -> Vec<(String, String)> {
    run::parse_sound_devices(text)
}

/// One program that is playing sound.
#[derive(Clone, Debug, PartialEq)]
struct Playing {
    number: String,
    name: String,
    /// Percent, as the program's own stream has it.
    volume: u32,
    muted: bool,
    icon: String,
}

/// From `pactl list sink-inputs`: each program that is playing, with its volume and whether it is muted.
fn playing(text: &str) -> Vec<Playing> {
    let mut found: Vec<Playing> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(number) = line.strip_prefix("Sink Input #") {
            found.push(Playing { number: number.to_string(), name: "Unknown program".into(), volume: 100, muted: false, icon: String::new() });
        } else if let Some(last) = found.last_mut() {
            if let Some(name) = line.strip_prefix("application.name = ") {
                last.name = name.trim_matches('"').to_string();
            } else if let Some(icon) = line.strip_prefix("application.icon_name = ") {
                last.icon = icon.trim_matches('"').to_string();
            } else if let Some(mute) = line.strip_prefix("Mute: ") {
                last.muted = mute.trim() == "yes";
            } else if let Some(volume) = line.strip_prefix("Volume: ") {
                if let Some(percent) = volume.split('%').next().and_then(|s| s.split_whitespace().last()) {
                    last.volume = percent.parse().unwrap_or(100);
                }
            }
        }
    }
    found
}

/// What decides whether the list of programs has to be drawn again: who is playing, not how loud.
fn who_is_playing(apps: &[Playing]) -> Vec<(String, String)> {
    apps.iter().map(|a| (a.number.clone(), a.name.clone())).collect()
}

/// Draw the page again when a program starts or stops playing.
fn watch_programs(known: Vec<(String, String)>) {
    every(Duration::from_secs(2), move || {
        let known = known.clone();
        background(
            || plain("pactl", &["list", "sink-inputs"]).unwrap_or_default(),
            move |text| {
                if who_is_playing(&playing(&text)) != known {
                    refresh_page("sound");
                }
            },
        );
    });
}

/// The default output or input: which one, how loud, muted.
fn sound_device(page: &mut Ui, title: &str, device: &'static str, many: &str, default: &str, set: &'static str) {
    let Some(state) = output("wpctl", &["get-volume", device]) else { return };
    let Some(level) = state.split_whitespace().nth(1).and_then(|v| v.parse::<f64>().ok()) else { return };
    page.section(title);
    let all = sound_devices(&plain("pactl", &["list", many]).unwrap_or_default());
    if !all.is_empty() {
        let current = plain("pactl", &[default]).unwrap_or_default();
        let selected = all.iter().position(|d| d.0 == current.trim()).unwrap_or(0);
        let names: Vec<&str> = all.iter().map(|d| d.1.as_str()).collect();
        let ids: Vec<String> = all.iter().map(|d| d.0.clone()).collect();
        page.row("Device", choice(&names, selected, move |i| {
            if let Some(id) = ids.get(i) {
                if !id.is_empty() && !id.starts_with('-') && !id.chars().any(char::is_control) {
                    start("pactl", &[set, "--", id]);
                }
            }
        }));
    }
    page.row("Volume", scale(0.0, 100.0, (level * 100.0).min(100.0), move |percent| {
        let _ = output("wpctl", &["set-volume", device, &format!("{percent}%")]);
        if device == "@DEFAULT_AUDIO_SINK@" {
            sound::play_spaced("audio-volume-change");
        }
    }));
    page.row("Mute", toggle(state.contains("[MUTED]"), move |on| {
        start("wpctl", &["set-mute", device, if on { "1" } else { "0" }]);
    }));
}

/// The system sounds: on or off, how loud, which kinds, and a button to hear each one.
fn system_sounds(page: &mut Ui) {
    let settings = Settings::load();
    page.section("System sounds");
    page.row("Play system sounds", toggle(settings.sounds, |on| config::update(|s| s.sounds = on)));
    page.row("Record sound in screen recordings", toggle(settings.record_sound, |on| config::update(|s| s.record_sound = on)));
    page.row("Sound volume", scale(0.0, 100.0, settings.sound_volume.into(), |percent| {
        config::update(|s| s.sound_volume = percent as u32);
        sound::play_spaced("audio-volume-change");
    }));
    for group in Group::ALL {
        page.row(group.title(), toggle(settings.group_on(group), move |on| config::update(|s| s.set_group(group, on))));
    }

    page.section("Hear them");
    page.line(sound::SOUNDS.iter().map(|&(name, title, _)| button(title, move || sound::preview(name))).collect());
}

pub fn sound(page: &mut Ui) {
    sound_device(page, "Output", "@DEFAULT_AUDIO_SINK@", "sinks", "get-default-sink", "set-default-sink");
    sound_device(page, "Microphone", "@DEFAULT_AUDIO_SOURCE@", "sources", "get-default-source", "set-default-source");
    if output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).is_none() {
        page.note("No sound device is available.");
    }
    let apps = playing(&plain("pactl", &["list", "sink-inputs"]).unwrap_or_default());
    page.section("Programs");
    if apps.is_empty() {
        page.note("Programs that are playing sound appear here, each with its own volume.");
    }
    for app in &apps {
        let (volume, mute) = (app.number.clone(), app.number.clone());
        let slider = scale(0.0, 100.0, app.volume.min(100).into(), move |percent| {
            let _ = output("pactl", &["set-sink-input-volume", &volume, &format!("{percent}%")]);
        });
        let muted = labelled_toggle(&format!("{} – {}", app.name, tr("Mute")), app.muted, move |on| {
            start("pactl", &["set-sink-input-mute", &mute, if on { "1" } else { "0" }]);
        });
        page.row_with(&app.name, vec![slider, muted]);
    }
    watch_programs(who_is_playing(&apps));
    system_sounds(page);
}

// ---- Power

/// How full the battery may get, for laptops that can stop charging early.
const CHARGE_LIMITS: [(&str, u32); 5] = [
    ("No limit (100%)", 100),
    ("Stop at 90%", 90),
    ("Stop at 80%", 80),
    ("Stop at 70%", 70),
    ("Stop at 60%", 60),
];

/// The listed limit nearest to what the battery reports.
fn nearest_limit(current: u32) -> u32 {
    CHARGE_LIMITS.iter().map(|l| l.1).min_by_key(|l| l.abs_diff(current)).unwrap_or(100)
}

const SLEEP_AFTER: [(&str, u32); 6] = [
    ("Never", 0),
    ("After 5 minutes", 300),
    ("After 15 minutes", 900),
    ("After 30 minutes", 1800),
    ("After 1 hour", 3600),
    ("After 2 hours", 7200),
];

/// The last 24 hours from UPower: how full the battery was, and how much power was used.
fn battery_history(page: &mut Ui) {
    const DAY: u32 = 24 * 60 * 60;
    let points = |kind| -> Vec<Value> {
        valkyrie_core::battery::history(kind, DAY).iter().map(|r| json!([r.time, r.value, r.charging])).collect()
    };
    let (charge, rate) = (points("charge"), points("rate"));
    if charge.is_empty() && rate.is_empty() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    page.section("Battery history");
    page.special("batteryHistory", json!({ "now": now, "span": DAY, "charge": charge, "rate": rate }), |_| {});
}

/// What the lid and the power button can do; the values are systemd-logind's.
const LID_ACTIONS: [(&str, &str); 3] = [("Sleep", "suspend"), ("Shut down", "poweroff"), ("Do nothing", "ignore")];
const POWER_KEY_ACTIONS: [(&str, &str); 3] = [("Shut down", "poweroff"), ("Sleep", "suspend"), ("Do nothing", "ignore")];

fn button_action(which: &'static str, action: &str) {
    super::ui::as_admin("Change what the power button does", "valkyrie-power-keys", &["set", which, action], |worked| {
        if !worked {
            notify("Power", "The setting could not be changed.");
        }
        refresh_page("power");
    });
}

pub fn power(page: &mut Ui) {
    page.section("Power mode");
    match plain("powerprofilesctl", &["get"]) {
        Some(current) => {
            let list = plain("powerprofilesctl", &["list"]).unwrap_or_default();
            let mut modes = Vec::new();
            for (id, name) in [("power-saver", "Power saver"), ("balanced", "Balanced"), ("performance", "Performance")] {
                if !list.contains(&format!("{id}:")) {
                    continue;
                }
                let mode = button(name, move || {
                    start("powerprofilesctl", &["set", id]);
                    // powerprofilesctl takes a moment; the page shows what it says afterwards.
                    background(|| std::thread::sleep(Duration::from_millis(500)), |_| refresh_page("power"));
                });
                modes.push(if current.trim() == id { mode.style("primary") } else { mode });
            }
            page.line(modes);
        }
        None => page.note("Power profiles are not available on this computer."),
    }

    page.section("When idle");
    page.row("Sleep", pick(&SLEEP_AFTER, Session::load().suspend_after, |v| session::update(|s| s.suspend_after = v)));
    page.note("Video players that ask the screen to stay awake also stop this.");
    page.line(vec![button("Screen blanking", || open_page("display")), button("Lock screen", || open_page("privacy"))]);

    if let Some((lid, power_key)) = valkyrie_core::battery::button_actions() {
        page.section("Buttons and lid");
        if valkyrie_core::battery::has_lid() {
            let lid = LID_ACTIONS.iter().map(|a| a.1).find(|a| *a == lid).unwrap_or("");
            page.row("When the lid is closed", pick(&LID_ACTIONS, lid, |v| button_action("lid", v)));
        }
        let power_key = POWER_KEY_ACTIONS.iter().map(|a| a.1).find(|a| *a == power_key).unwrap_or("");
        page.row("When the power button is pressed", pick(&POWER_KEY_ACTIONS, power_key, |v| button_action("power", v)));
        page.note("These apply on the sign-in screen too. Changing them asks for your password.");
    }

    if valkyrie_core::battery::present() {
        page.line(vec![button("Battery", || open_page("battery"))]);
    }

    page.section("Now");
    let ask_first = |text: &'static str, question: &'static str, verb: &'static str| {
        button(text, move || confirm(text, question, text, move || start("systemctl", &[verb])))
    };
    page.line(vec![
        button("Sleep", || start("systemctl", &["suspend"])),
        ask_first("Restart", "Restart the computer now?", "reboot"),
        ask_first("Shut down", "Shut down the computer now?", "poweroff"),
    ]);
}

/// The Battery page: shown only when there is one.
pub fn battery(page: &mut Ui) {
    let Some(details) = valkyrie_core::quick::battery_details() else {
        page.note("This computer has no battery.");
        return;
    };
    page.section("Battery");
    let mut state = format!("{}% · {}", details.level, tr(&details.status));
    if let Some(minutes) = details.minutes {
        let left = valkyrie_core::quick::duration_text(minutes);
        state += &if details.status == "Charging" { format!(" · {} {left}", tr("full in")) } else { format!(" · {left} {}", tr("left")) };
    }
    page.row("Charge", value(&state));
    if let Some(health) = details.health {
        page.row("Health (what it still holds)", value(&format!("{health}%")));
    }
    page.row(
        "Show percentage on taskbar",
        toggle(valkyrie_core::config::Settings::load().dock_battery_percent, |on| {
            valkyrie_core::config::update(|s| s.dock_battery_percent = on);
        }),
    );
    // Only laptops whose firmware allows it have this.
    let limit = fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().find_map(|entry| {
        fs::read_to_string(entry.path().join("charge_control_end_threshold")).ok().and_then(|v| v.trim().parse::<u32>().ok())
    });
    if let Some(limit) = limit {
        page.row("Charge limit", pick(&CHARGE_LIMITS, nearest_limit(limit), |v| {
            let percent = v.to_string();
            super::ui::as_admin("Set the charge limit", "valkyrie-charge-limit", &["set", &percent], |worked| {
                if !worked {
                    notify("Charge limit", "The battery did not accept that limit.");
                }
                refresh_page("battery");
            });
        }));
        page.note("Stopping short of 100% helps the battery last more years. Plug in and it keeps to the limit.");
    }
    battery_history(page);
    battery_use(page);
    page.line(vec![button("Power mode and sleep", || open_page("power"))]);
}

/// Which programs used the battery in the last day (an estimate kept by valkyrie-sounds).
fn battery_use(page: &mut Ui) {
    let record = valkyrie_core::battery_use::load(&valkyrie_core::battery_use::record_file());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let summary = valkyrie_core::battery_use::summary(&record, now);
    page.section("Battery use by app");
    page.special("batteryUse", battery_use_json(&summary, &valkyrie_core::desktop::everything()), |_| {});
    page.note("Estimates from the last 24 hours on battery: what the battery used above its quietest rate is shared out by each app's processor and graphics time.");
}

/// The list for the page: each program with its app's name and icon where one is installed.
pub fn battery_use_json(summary: &valkyrie_core::battery_use::Summary, apps: &[valkyrie_core::desktop::App]) -> Value {
    let percent = |used: f64| (used * 1000.0).round() / 10.0;
    let mut rows: Vec<(String, String, f64)> = Vec::new();
    let mut desktop = 0.0;
    for (program, used) in &summary.programs {
        match app_for_program(program, apps) {
            Some(app) => match rows.iter_mut().find(|r| r.0 == app.name) {
                Some(row) => row.2 += used,
                None => rows.push((app.name.clone(), app.icon.clone(), *used)),
            },
            None if is_desktop_program(program) => desktop += used,
            None => rows.push((program.clone(), "application-x-executable".into(), *used)),
        }
    }
    if desktop > 0.0 {
        rows.push((tr("ValkyrieOS desktop"), "org.valkyrieos.Welcome".into(), desktop));
    }
    rows.push((tr("System and screen"), "video-display-symbolic".into(), summary.system));
    rows.sort_by(|a, b| b.2.total_cmp(&a.2));
    let shown: Vec<Value> = rows
        .into_iter()
        .filter(|r| percent(r.2) >= 0.1)
        .map(|(name, icon, used)| json!({ "name": name, "icon": icon, "percent": percent(used) }))
        .collect();
    let hours = summary.seconds / 3600.0;
    json!({
        "rows": shown,
        "used": percent(summary.used),
        "time": if hours >= 1.0 { format!("{:.1} h", hours) } else { format!("{} min", (summary.seconds / 60.0).round()) },
        "empty": summary.seconds < 60.0,
    })
}

/// Odin and the desktop's own programs, which have no app of their own to show.
fn is_desktop_program(program: &str) -> bool {
    program == "odin-wm"
        || program.starts_with("valkyrie-")
        || ["Xwayland", "xwayland-satellite", "swaybg", "wl-paste", "wl-copy", "wl-clip-persist"].contains(&program)
        || program.starts_with("polkit-")
}

/// The installed app a program belongs to: by its desktop file's command, id or window class.
fn app_for_program<'a>(program: &str, apps: &'a [valkyrie_core::desktop::App]) -> Option<&'a valkyrie_core::desktop::App> {
    let lower = program.to_lowercase();
    let command = |app: &valkyrie_core::desktop::App| {
        let first = app.exec.split_whitespace().find(|w| !w.contains('=') && *w != "env").unwrap_or("").trim_matches('"');
        Path::new(first).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
    };
    let shown = || apps.iter().filter(|a| a.shown);
    shown()
        .find(|a| command(a) == lower)
        .or_else(|| shown().find(|a| a.id.to_lowercase() == lower))
        .or_else(|| shown().find(|a| a.id.rsplit('.').next().is_some_and(|last| last.to_lowercase() == lower)))
}

// ---- Printers

/// Names from `lpstat -p`, whose lines start "printer NAME is …" or "printer NAME disabled …".
fn printer_names(text: &str) -> Vec<(String, bool)> {
    text.lines()
        .filter_map(|line| {
            let name = line.strip_prefix("printer ")?.split_whitespace().next()?;
            Some((name.to_string(), !line.contains(" disabled ")))
        })
        .collect()
}

thread_local! {
    /// The Add a printer steps are open.
    static ADDING_PRINTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What CUPS can find: USB, the network (Bonjour/IPP) and the PDF printer. Slow: it listens on
/// the network for a while.
fn find_printers() -> Option<Vec<Device>> {
    output("env", &["LC_ALL=C", "timeout", "30", "lpinfo", "-l", "-v"]).map(|text| printing::parse_devices(&text))
}

/// Add `uri` as a printer called after `label`: no driver for network and IPP-over-USB printers,
/// otherwise the one CUPS has for the model.
fn add_printer(device: Device, label: String) {
    background(
        move || {
            let drivers = output("env", &["LC_ALL=C", "timeout", "30", "lpinfo", "-m"]).unwrap_or_default();
            printing::driver_for(&device, &drivers).map(|driver| (device, driver))
        },
        move |found| {
            let Some((device, driver)) = found else {
                return notify("Add a printer", "There is no driver for this printer. Printers made in the last ten years usually work over the network without one.");
            };
            let name = printing::queue_name(&label);
            if !printing::valid_device_uri(&device.uri) || !printing::valid_driver(&driver) || !printing::valid_queue_name(&name) {
                return notify("Add a printer", "That printer address or driver could not be verified.");
            }
            let added = name.clone();
            super::ui::as_admin(
                "Add a printer",
                "lpadmin",
                &["-p", &name, "-E", "-v", &device.uri, "-m", &driver],
                move |worked| {
                    if worked {
                        ADDING_PRINTER.with(|a| a.set(false));
                        notify("Add a printer", &format!("{added} {}", tr("is ready.")));
                    } else {
                        notify("Add a printer", "The printer could not be added. Is it switched on and connected?");
                    }
                    refresh_page("printers");
                },
            );
        },
    );
}

fn printer_wizard(page: &mut Ui) {
    page.section("Add a printer");
    match later("printer-search", find_printers) {
        None => page.note("Looking for printers on the network and USB…"),
        Some(None) => page.note("The printing service is not running."),
        Some(Some(found)) if found.is_empty() => page.note("No printers were found. Check that it is on and connected, or type its address below."),
        Some(Some(found)) => {
            for device in found {
                let kind = match device.class.as_str() {
                    "network" => tr("Network"),
                    "direct" => tr("USB"),
                    "file" => tr("Saves PDF files"),
                    other => other.to_string(),
                };
                let label = if device.info.is_empty() { device.model.clone() } else { device.info.clone() };
                let title = if device.model.is_empty() || device.model == "Unknown" || device.model == label {
                    format!("{label}   ({kind})")
                } else {
                    format!("{label} — {}   ({kind})", device.model)
                };
                page.row(&title, button("Add", move || add_printer(device.clone(), label.clone())));
            }
        }
    }
    page.row(
        "Printer address",
        entry("192.168.1.20 or printer.local", "Add", "", |typed| match printing::address_uri(&typed) {
            Some(uri) => {
                let label = typed.trim().to_string();
                add_printer(Device { uri, class: "network".into(), ..Device::default() }, label);
            }
            None => notify("Add a printer", "That is not a printer address."),
        }),
    );
    page.note("Most printers made in the last ten years print over the network or USB with no driver.");
    page.line(vec![
        button("Search again", || {
            forget("printer-search");
            refresh();
        }),
        button("Close", || {
            ADDING_PRINTER.with(|a| a.set(false));
            refresh();
        }),
    ]);
}

pub fn printers(page: &mut Ui) {
    if ADDING_PRINTER.with(std::cell::Cell::get) {
        printer_wizard(page);
    }
    page.section("Printers");
    match plain("lpstat", &["-p"]) {
        None => page.note("No printers are set up, or the printing service is not running."),
        Some(text) => {
            let default = plain("lpstat", &["-d"]).unwrap_or_default();
            let default = default.rsplit(": ").next().unwrap_or_default().trim().to_string();
            for (name, ready) in printer_names(&text) {
                if !printing::valid_queue_name(&name) {
                    continue;
                }
                let mut buttons = Vec::new();
                let target = name.clone();
                buttons.push(
                    button("Make default", move || {
                        start("lpoptions", &["-d", &target]);
                        background(|| std::thread::sleep(Duration::from_millis(600)), |_| refresh_page("printers"));
                    })
                    .enabled(name != default),
                );
                let target = name.clone();
                if Path::new("/usr/share/cups/data/default-testpage.pdf").exists() {
                    buttons.push(button("Print a test page", move || {
                        start("lp", &["-d", &target, "/usr/share/cups/data/default-testpage.pdf"]);
                    }));
                }
                let mut title = name.clone();
                if name == default {
                    title.push_str(&format!("   ({})", tr("default")));
                }
                if !ready {
                    title.push_str(&format!("   ({})", tr("paused")));
                }
                let target = name.clone();
                buttons.push(button("Remove", move || {
                    let target = target.clone();
                    confirm("Remove printer", "Remove this printer? Documents waiting for it are cancelled.", "Remove", move || {
                        super::ui::as_admin("Remove printer", "lpadmin", &["-x", &target], |_| refresh_page("printers"));
                    });
                }));
                page.row_with(&title, buttons);
            }
        }
    }
    page.line(vec![
        button("Add a printer", || {
            ADDING_PRINTER.with(|a| a.set(true));
            forget("printer-search");
            refresh();
        })
        .style("primary"),
        button("Cancel all my print jobs", || start("cancel", &["-a"])),
        button("Refresh", refresh),
    ]);
}

// ---- Updates

/// Read only the tail of the active pacman log so a long-lived install cannot stall Settings.
fn package_log_tail() -> Option<String> {
    const LIMIT: u64 = 1024 * 1024;
    let mut file = fs::File::open("/var/log/pacman.log").ok()?;
    let size = file.metadata().ok()?.len();
    let start = size.saturating_sub(LIMIT);
    if start > 0 {
        file.seek(SeekFrom::Start(start)).ok()?;
    }
    let mut bytes = Vec::with_capacity(size.saturating_sub(start) as usize);
    file.take(LIMIT).read_to_end(&mut bytes).ok()?;
    if start > 0 {
        if let Some(first_line) = bytes.iter().position(|byte| *byte == b'\n') {
            bytes.drain(..=first_line);
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The latest completed package transactions, with a compact list of package changes.
fn parse_package_transactions(log: &str) -> Vec<(String, Vec<String>)> {
    let mut transactions: Vec<(String, Vec<String>)> = Vec::new();
    let mut current: Option<(String, Vec<String>)> = None;
    for line in log.lines() {
        let Some((timestamp, event)) = line.strip_prefix('[').and_then(|rest| rest.split_once("] [ALPM] ")) else {
            continue;
        };
        if event == "transaction started" {
            let (date, time) = timestamp.split_once('T').unwrap_or((timestamp, ""));
            let minute = time.split(':').take(2).collect::<Vec<_>>().join(":");
            current = Some((if minute.is_empty() { date.to_string() } else { format!("{date} {minute}") }, Vec::new()));
            continue;
        }
        if event == "transaction completed" {
            if let Some((when, changes)) = current.take().filter(|(_, changes)| !changes.is_empty()) {
                transactions.push((when, changes));
            }
            continue;
        }
        let Some((action, rest)) = ["installed", "upgraded", "downgraded", "reinstalled", "removed"]
            .iter()
            .find_map(|action| event.strip_prefix(&format!("{action} ")).map(|rest| (*action, rest)))
        else {
            continue;
        };
        let Some((_, changes)) = current.as_mut() else { continue };
        if let Some(package) = rest.split_ascii_whitespace().next() {
            changes.push(format!("{action} {package}"));
        }
    }
    transactions.into_iter().rev().take(10).collect()
}

fn package_history() -> Option<Vec<(String, Vec<String>)>> {
    Some(parse_package_transactions(&package_log_tail()?))
}

/// Recent local Flatpak changes, rendered as (time, operation and application/ref).
fn parse_flatpak_history(text: &str) -> Vec<(String, String)> {
    let Ok(entries) = serde_json::from_str::<Vec<Value>>(text) else { return Vec::new() };
    entries
        .into_iter()
        .filter_map(|entry| {
            let when = entry.get("time")?.as_str()?.trim();
            let change = entry.get("change")?.as_str()?.trim();
            let app = entry
                .get("application")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .or_else(|| entry.get("ref").and_then(Value::as_str).filter(|name| !name.trim().is_empty()))?;
            let remote = entry.get("remote").and_then(Value::as_str).filter(|name| !name.trim().is_empty());
            let summary = remote.map_or_else(|| format!("{change} {app}"), |remote| format!("{change} {app} · {remote}"));
            Some((when.to_string(), summary))
        })
        .take(10)
        .collect()
}

fn flatpak_history(scope: &'static str) -> Option<Vec<(String, String)>> {
    const LIMIT: usize = 1024 * 1024;
    let since = plain("date", &["--date=90 days ago", "+%Y-%m-%d"])?;
    let since_arg = format!("--since={}", since.trim());
    let text = plain("flatpak", &["history", scope, "--json", "--reverse", &since_arg])?;
    (text.len() <= LIMIT).then(|| parse_flatpak_history(&text))
}

pub fn updates(page: &mut Ui) {
    page.section("System packages");
    // `checkupdates` ends with 2 when there is nothing new.
    let found = later("packages", || {
        let result = std::process::Command::new("timeout").args(["60", "checkupdates"]).output().ok()?;
        match result.status.code() {
            Some(0) => Some(String::from_utf8_lossy(&result.stdout).into_owned()),
            Some(2) => Some(String::new()),
            _ => None,
        }
    });
    match found {
        None => page.note("Checking…"),
        Some(None) => page.note("Could not check. Is the computer online?"),
        Some(Some(text)) if text.trim().is_empty() => page.note("The system is up to date."),
        Some(Some(text)) => {
            let all: Vec<&str> = text.lines().collect();
            page.note(&format!("{} {}", all.len(), tr("updates are waiting.")));
            for update in all.iter().take(40) {
                page.row(update, value(""));
            }
            if all.len() > 40 {
                page.note(&format!("{} {} {}", tr("…and"), all.len() - 40, tr("more.")));
            }
        }
    }
    page.line(vec![
        button("Check again", || {
            forget("packages");
            forget("flatpak");
            forget("package-history");
            refresh();
        }),
        button("Install updates", || {
            in_terminal("Update the system", "sudo pacman -Syu", &[], |_| {
                forget("packages");
                forget("package-history");
                forget("flatpak-history-system");
                forget("flatpak-history-user");
                refresh_page("updates");
            });
        }),
    ]);

    page.section("Flatpak apps");
    match later("flatpak", || plain("flatpak", &["remote-ls", "--updates", "--columns=application"])) {
        None => page.note("Checking…"),
        Some(None) => page.note("Flatpak could not be asked."),
        Some(Some(text)) if text.trim().is_empty() => page.note("Nothing to update."),
        Some(Some(text)) => page.note(&format!("{} {}", text.lines().count(), tr("updates are waiting."))),
    }
    page.line(vec![button("Update Flatpak apps", || {
        in_terminal("Update Flatpak apps", "flatpak update", &[], |_| {
            forget("flatpak");
            forget("flatpak-history-system");
            forget("flatpak-history-user");
            refresh_page("updates");
        });
    })]);

    page.section("Recent Flatpak history");
    page.note("Changes from the last 90 days in each Flatpak installation.");
    for (label, scope, key) in [
        ("System installation", "--system", "flatpak-history-system"),
        ("User installation", "--user", "flatpak-history-user"),
    ] {
        match later(key, move || flatpak_history(scope)) {
            None => page.note(&format!("{}: {}", tr(label), tr("Reading history…"))),
            Some(None) => page.note(&format!("{}: {}", tr(label), tr("History is unavailable."))),
            Some(Some(history)) if history.is_empty() => page.note(&format!("{}: {}", tr(label), tr("No recent changes."))),
            Some(Some(history)) => {
                for (when, summary) in history {
                    page.row(&format!("{} · {}", tr(label), when), value(&summary));
                }
            }
        }
    }

    page.section("Recent package history");
    match later("package-history", package_history) {
        None => page.note("Reading the package log…"),
        Some(None) => page.note("Package history is not available on this system."),
        Some(Some(history)) if history.is_empty() => page.note("No completed package transactions were found."),
        Some(Some(history)) => {
            page.note("Recent installs, upgrades, downgrades, reinstalls and removals from the pacman log.");
            for (when, changes) in history {
                let mut shown: Vec<String> = changes.iter().take(5).cloned().collect();
                if changes.len() > 5 {
                    shown.push(format!("+{} more", changes.len() - 5));
                }
                page.row(&format!("{} · {} {}", when, changes.len(), tr("package changes")), value(&shown.join(", ")));
            }
        }
    }
}

// ---- Storage

const LARGE_FILE_MIN: u64 = 100 * 1024 * 1024;
const LARGE_FILE_SCAN_LIMIT: usize = 30_000;

/// Scan common personal folders without following symlinks or crossing into other filesystems.
/// The entry limit bounds work even if a folder contains millions of files.
fn scan_large_files(roots: &[PathBuf]) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    let mut examined = 0;
    for root in roots {
        let Ok(root_meta) = fs::symlink_metadata(root) else { continue };
        if !root_meta.is_dir() {
            continue;
        }
        let device = root_meta.dev();
        let mut pending = vec![root.clone()];
        while let Some(folder) = pending.pop() {
            let Ok(entries) = fs::read_dir(folder) else { continue };
            for entry in entries.flatten() {
                examined += 1;
                if examined > LARGE_FILE_SCAN_LIMIT {
                    break;
                }
                let path = entry.path();
                let Ok(kind) = entry.file_type() else { continue };
                let name = entry.file_name();
                if name.to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(metadata) = fs::symlink_metadata(&path) else { continue };
                if metadata.dev() != device {
                    continue;
                }
                if kind.is_dir() {
                    pending.push(path);
                } else if kind.is_file() && metadata.len() >= LARGE_FILE_MIN {
                    found.push((path, metadata.len()));
                }
            }
            if examined >= LARGE_FILE_SCAN_LIMIT {
                break;
            }
        }
        if examined >= LARGE_FILE_SCAN_LIMIT {
            break;
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found.truncate(10);
    found
}

fn personal_large_files() -> Vec<(PathBuf, u64)> {
    let home = valkyrie_core::dirs::home();
    let roots: Vec<_> = ["Downloads", "Documents", "Desktop", "Pictures", "Videos", "Music", "Public"]
        .into_iter()
        .map(|folder| home.join(folder))
        .collect();
    scan_large_files(&roots)
}

pub fn storage(page: &mut Ui) {
    page.section("Drives");
    for drive in run::drives() {
        let mount = drive.mount.clone();
        let open = button("Open", move || {
            if let Some(path) = mount.to_str() {
                start("valkyrie-files", &[path]);
            }
        });
        let title = format!("{} — {:.0}% {} {} {}", drive.name, drive.used * 100.0, tr("of"), run::size_text(drive.size), tr("used"));
        page.row(&title, open);
        page.level(drive.used);
    }

    page.section("Make room");
    let empty = fileops::trash_is_empty();
    page.row(if empty { "The Trash is empty" } else { "The Trash has files in it" }, button("Open Trash", || {
        start("valkyrie-files", &["trash:///"]);
    }));
    page.row("Old downloaded packages", button("Clean up…", || {
        in_terminal("Clean up packages", "sudo paccache -rk2", &[], |_| refresh_page("storage"));
    }));
    page.row("Unused Flatpak runtimes", button("Clean up…", || {
        in_terminal("Clean up Flatpak", "flatpak uninstall --unused", &[], |_| refresh_page("storage"));
    }));

    page.section("Large personal files");
    page.note("Looking through common folders for files at least 100 MiB. This scan stops after 30,000 entries and skips hidden files, symlinks and other filesystems.");
    page.line(vec![button("Scan again", || {
        forget("large-files");
        refresh_page("storage");
    })]);
    match later("large-files", personal_large_files) {
        None => page.note("Scanning…"),
        Some(files) if files.is_empty() => page.note("No large files were found in those folders."),
        Some(files) => {
            for (path, bytes) in files {
                let path_text = path.display().to_string();
                let selected = path.to_str().map(str::to_string);
                let open = button("Show in Files", move || {
                    if let Some(selected) = selected.as_deref() {
                        start("valkyrie-files", &[selected]);
                    }
                })
                .enabled(path.to_str().is_some());
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("File");
                page.row_with(&format!("{} · {}", name, run::size_text(bytes)), vec![copyable(&path_text), open]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_history_groups_completed_transactions_newest_first() {
        let log = concat!(
            "[2026-12-15T10:02:03-0600] [ALPM] transaction started\n",
            "[2026-12-15T10:02:03-0600] [ALPM] installed demo (1.0-1)\n",
            "[2026-12-15T10:02:04-0600] [ALPM] transaction completed\n",
            "[2026-12-15T11:12:13-0600] [ALPM] transaction started\n",
            "[2026-12-15T11:12:13-0600] [ALPM] upgraded demo (1.0-1 -> 1.1-1)\n",
            "[2026-12-15T11:12:13-0600] [ALPM] removed old-demo (2-1)\n",
            "[2026-12-15T11:12:14-0600] [ALPM] transaction completed\n",
        );
        assert_eq!(
            parse_package_transactions(log),
            vec![
                ("2026-12-15 11:12".into(), vec!["upgraded demo".into(), "removed old-demo".into()]),
                ("2026-12-15 10:02".into(), vec!["installed demo".into()]),
            ]
        );
    }

    #[test]
    fn package_history_ignores_unfinished_and_hook_lines() {
        let log = concat!(
            "[2026-12-15T10:02:03-0600] [ALPM] transaction started\n",
            "[2026-12-15T10:02:03-0600] [ALPM] upgraded unfinished (1 -> 2)\n",
            "[2026-12-15T10:02:03-0600] [ALPM] running 'some-hook.hook'...\n",
        );
        assert!(parse_package_transactions(log).is_empty());
    }

    #[test]
    fn flatpak_history_skips_remote_only_changes_and_keeps_recent_refs() {
        let history = r#"[
            {"time":"Dec 10 10:00:00","change":"add remote","application":"","remote":"flathub"},
            {"time":"Dec 11 11:00:00","change":"install","application":"org.example.App","remote":"flathub"},
            {"time":"Dec 12 12:00:00","change":"uninstall","application":"","ref":"runtime/org.example.Platform/x86_64/stable","remote":"flathub"}
        ]"#;
        assert_eq!(
            parse_flatpak_history(history),
            vec![
                ("Dec 11 11:00:00".into(), "install org.example.App · flathub".into()),
                ("Dec 12 12:00:00".into(), "uninstall runtime/org.example.Platform/x86_64/stable · flathub".into()),
            ]
        );
    }

    #[test]
    fn large_file_scan_sorts_and_skips_hidden_files_and_symlinks() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("valkyrie-large-files-{}-{unique}", std::process::id()));
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        for (name, size) in [("small.bin", LARGE_FILE_MIN - 1), ("nested/large.bin", LARGE_FILE_MIN + 1), ("largest.bin", LARGE_FILE_MIN + 20)] {
            fs::File::create(root.join(name)).unwrap().set_len(size).unwrap();
        }
        std::os::unix::fs::symlink(root.join("largest.bin"), root.join("linked.bin")).unwrap();
        fs::File::create(root.join(".hidden/hidden.bin")).unwrap().set_len(LARGE_FILE_MIN * 2).unwrap();

        let result = scan_large_files(std::slice::from_ref(&root));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].0.file_name().unwrap(), "largest.bin");
        assert_eq!(result[1].0.file_name().unwrap(), "large.bin");
    }

    #[test]
    fn battery_use_names_apps_and_folds_the_desktop_together() {
        let app = |id: &str, name: &str, exec: &str| valkyrie_core::desktop::App {
            id: id.into(),
            name: name.into(),
            icon: id.into(),
            exec: exec.into(),
            shown: true,
            ..Default::default()
        };
        let apps = [app("firefox", "Firefox", "/usr/lib/firefox/firefox %u"), app("org.kde.konsole", "Konsole", "env A=1 konsole")];
        let summary = valkyrie_core::battery_use::Summary {
            seconds: 5400.0,
            used: 0.5,
            programs: vec![
                ("firefox".into(), 0.2),
                ("konsole".into(), 0.1),
                ("odin-wm".into(), 0.05),
                ("valkyrie-dock".into(), 0.02),
                ("yes".into(), 0.0004),
            ],
            system: 0.1296,
        };
        let shown = battery_use_json(&summary, &apps);
        let rows: Vec<(String, f64)> =
            shown["rows"].as_array().unwrap().iter().map(|r| (r["name"].as_str().unwrap().into(), r["percent"].as_f64().unwrap())).collect();
        assert_eq!(
            rows,
            [("Firefox".into(), 20.0), ("System and screen".into(), 13.0), ("Konsole".into(), 10.0), ("ValkyrieOS desktop".into(), 7.0)]
        );
        assert_eq!((shown["used"].as_f64(), shown["time"].as_str(), shown["empty"].as_bool()), (Some(50.0), Some("1.5 h"), Some(false)));
    }

    #[test]
    fn network_names_with_colons() {
        assert_eq!(nmcli_fields("*:80:WPA2:Cafe\\: Free"), ["*", "80", "WPA2", "Cafe: Free"]);
        assert_eq!(nmcli_fields(" :40::open net"), [" ", "40", "", "open net"]);
    }

    #[test]
    fn reads_what_the_tools_print() {
        let found = devices("GENERAL.DEVICE:enp1s0\nIP6.ADDRESS[1]:fe80::1/64\nGENERAL.DEVICE:lo\n");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0][1].1, "fe80::1/64");
        assert_eq!(
            bluetooth_devices("Device AA:BB:CC:DD:EE:FF Big Speaker\nDevice --flag Evil\nnoise\n"),
            [("AA:BB:CC:DD:EE:FF".to_string(), "Big Speaker".to_string())]
        );
        let sinks = "Sink #1\n\tName: alsa_output.a\n\tDescription: Speakers\nSource #2\n\tName: x.monitor\n\tDescription: Monitor\n";
        assert_eq!(sound_devices(sinks), [("alsa_output.a".to_string(), "Speakers".to_string())]);
        let inputs = "Sink Input #7\n\tMute: yes\n\tVolume: front-left: 32768 /  50% / -18 dB\n\tapplication.name = \"Firefox\"\n\tapplication.icon_name = \"firefox\"\nSink Input #9\n\tMute: no\n\tVolume: mono: 65536 / 100% / 0.00 dB\n";
        let apps = playing(inputs);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0], Playing { number: "7".into(), name: "Firefox".into(), volume: 50, muted: true, icon: "firefox".into() });
        assert_eq!((apps[1].name.as_str(), apps[1].volume, apps[1].muted), ("Unknown program", 100, false));
        // Louder or quieter does not count as someone else playing.
        let mut louder = apps.clone();
        louder[0].volume = 80;
        assert_eq!(who_is_playing(&apps), who_is_playing(&louder));
        let printers = "printer Office is idle.  enabled since x\nprinter Old disabled since y\n";
        assert_eq!(printer_names(printers), [("Office".to_string(), true), ("Old".to_string(), false)]);
    }

    #[test]
    fn the_nearest_charge_limit_is_chosen() {
        assert_eq!(nearest_limit(100), 100);
        assert_eq!(nearest_limit(80), 80);
        assert_eq!(nearest_limit(77), 80);
        assert_eq!(nearest_limit(40), 60);
    }
}
