//! Wi-Fi that wants you to sign in on a web page (hotels, airports, cafés). The taskbar watches
//! NetworkManager; when a network you join has a sign-in page it opens that page in the browser,
//! once per connection, and leaves a notification with a Sign in button until you are online.

use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use valkyrie_core::{
    connectivity::{self, State},
    i18n::tr,
};

/// How often to look at NetworkManager.
const LOOK: Duration = Duration::from_secs(3);
/// While waiting for the sign-in, how often to ask NetworkManager to check again, so that being
/// online is noticed soon after signing in.
const RECHECK: Duration = Duration::from_secs(20);

/// The notification left on screen, by its id, so it can be closed once you are online.
type Shown = Arc<Mutex<Option<u32>>>;

fn show_notice(network: &str, shown: Shown) {
    let title = tr("Sign in to the network");
    let body = if network.is_empty() {
        tr("This network asks you to sign in on a web page before you can use the internet.")
    } else {
        format!("{network}: {}", tr("this network asks you to sign in on a web page before you can use the internet."))
    };
    let button = format!("signin={}", tr("Sign in"));
    std::thread::spawn(move || {
        let child = Command::new("notify-send")
            .args(["--app-name=Wi-Fi", "--icon=network-wireless-symbolic", "--urgency=normal", "--expire-time=0", "--print-id"])
            .arg(format!("--action={button}"))
            .args([&title, &body])
            .stdout(Stdio::piped())
            .spawn();
        let Ok(mut child) = child else { return };
        let Some(out) = child.stdout.take() else { return };
        // The first line is the id, then the button chosen, if any.
        for (number, line) in BufReader::new(out).lines().map_while(Result::ok).enumerate() {
            if number == 0 {
                *shown.lock().unwrap() = line.trim().parse().ok();
            } else if line.trim() == "signin" {
                connectivity::open_sign_in();
            }
        }
        let _ = child.wait();
    });
}

fn close_notice(shown: &Shown) {
    let Some(id) = shown.lock().unwrap().take() else { return };
    if let Ok(bus) = zbus::blocking::Connection::session() {
        let _ = bus.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "CloseNotification",
            &(id,),
        );
    }
}

pub fn keep_watching() {
    std::thread::spawn(|| {
        // The connection whose sign-in page was opened, so it opens once per connection.
        let mut handled = String::new();
        let mut last_check = Instant::now();
        let shown: Shown = Arc::new(Mutex::new(None));
        loop {
            match connectivity::now() {
                Some((State::Portal, network, connection)) => {
                    if handled != connection {
                        handled = connection;
                        close_notice(&shown);
                        connectivity::open_sign_in();
                        show_notice(&network, shown.clone());
                        last_check = Instant::now();
                    } else if last_check.elapsed() >= RECHECK {
                        connectivity::check_again();
                        last_check = Instant::now();
                    }
                }
                Some((State::Online, ..)) => close_notice(&shown),
                _ => {}
            }
            std::thread::sleep(LOOK);
        }
    });
}
