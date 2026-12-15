//! Networks that want you to sign in on a web page first (hotels, airports, cafés): a "captive
//! portal". NetworkManager already checks for one (its `[connectivity]` check, on in Arch's
//! package) and says `Portal`; this reads that and opens the page.

use zbus::blocking::{Connection, Proxy};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const PATH: &str = "/org/freedesktop/NetworkManager";
/// The page opened for signing in. It must be plain HTTP on a site browsers never force to HTTPS:
/// the network can only redirect an http:// page to its sign-in page. NetworkManager's own check
/// address (ping.archlinux.org) is no good for this: archlinux.org is on the browsers' HSTS
/// preload list, so Chrome turns it into https:// and shows "can't be reached" (seen at a
/// Starbucks). neverssl.com exists for exactly this and has no HTTPS at all.
const SIGN_IN_PAGE: &str = "http://neverssl.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Unknown,
    Offline,
    /// Connected, but a sign-in page stands between you and the internet.
    Portal,
    Limited,
    Online,
}

impl State {
    /// NetworkManager's `NMConnectivityState`.
    pub fn from_nm(value: u32) -> State {
        match value {
            1 => State::Offline,
            2 => State::Portal,
            3 => State::Limited,
            4 => State::Online,
            _ => State::Unknown,
        }
    }
}

fn manager(bus: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(bus, SERVICE, PATH, SERVICE)
}

/// The state now, and the network in front (its name and NetworkManager's object for this
/// connection, which is new each time it connects). `None` without NetworkManager.
pub fn now() -> Option<(State, String, String)> {
    let bus = Connection::system().ok()?;
    let nm = manager(&bus).ok()?;
    let state = State::from_nm(nm.get_property::<u32>("Connectivity").ok()?);
    let primary: zbus::zvariant::OwnedObjectPath = nm.get_property("PrimaryConnection").ok()?;
    let name = Proxy::new(&bus, SERVICE, primary.as_str(), "org.freedesktop.NetworkManager.Connection.Active")
        .and_then(|active| active.get_property::<String>("Id"))
        .unwrap_or_default();
    Some((state, name, primary.to_string()))
}

/// Ask NetworkManager to check again now (it otherwise waits up to five minutes).
pub fn check_again() {
    if let Ok(bus) = Connection::system() {
        if let Ok(nm) = manager(&bus) {
            let _: zbus::Result<u32> = nm.call("CheckConnectivity", &());
        }
    }
}

/// The address to open for signing in.
pub fn sign_in_page() -> String {
    SIGN_IN_PAGE.to_string()
}

/// Open the sign-in page in the default browser.
pub fn open_sign_in() {
    crate::run::start("xdg-open", &[&sign_in_page()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_and_pages() {
        assert_eq!(State::from_nm(2), State::Portal);
        assert_eq!(State::from_nm(4), State::Online);
        assert_eq!(State::from_nm(9), State::Unknown);
        // Plain HTTP, and never a domain browsers force to HTTPS.
        assert!(sign_in_page().starts_with("http://") && !sign_in_page().contains("archlinux.org"));
    }
}
