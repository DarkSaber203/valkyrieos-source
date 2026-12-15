//! Notifications without a toolkit: what arrives, the history the centre shows (kept in
//! `~/.local/state/valkyrie/notifications.json`, readable only by its owner), and the number of
//! unread ones for the taskbar's bell.

use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf};

use serde::{Deserialize, Serialize};

pub const BUS_NAME: &str = "org.freedesktop.Notifications";
pub const OBJECT_PATH: &str = "/org/freedesktop/Notifications";
/// Our own extras, beside the standard interface.
pub const CONTROL: &str = "org.valkyrieos.Notifications";

/// How many past notifications are kept.
pub const KEPT: usize = 100;
/// More pop-ups than this and the oldest makes room; it stays in the centre.
pub const SHOWN: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub id: u32,
    /// Seconds since 1970.
    pub time: i64,
    pub read: bool,
    /// 0 low, 1 normal, 2 critical.
    pub urgency: u8,
    pub app: String,
    /// Stable application id when the sender provided one, used for per-app preferences.
    #[serde(default)]
    pub app_id: String,
    pub icon: String,
    pub title: String,
    pub body: String,
}

impl Notice {
    /// Who sent it, as the card says it.
    pub fn sender(&self) -> &str {
        if self.app.is_empty() || self.app == "notify-send" {
            "System"
        } else {
            &self.app
        }
    }
}

/// Why a pop-up closed, in the numbers the standard uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Closed {
    Expired = 1,
    Dismissed = 2,
    Withdrawn = 3,
}

/// A notification as it arrived.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Incoming {
    pub notice: Notice,
    pub replaces: u32,
    /// Button name and words, in pairs.
    pub actions: Vec<(String, String)>,
    /// How long to show the pop-up, in milliseconds; None keeps it until dismissed, Some(0)
    /// means the usual time.
    pub timeout: Option<u64>,
    /// Not worth keeping once seen.
    pub transient: bool,
    /// The sender has made its own sound.
    pub quiet: bool,
    /// The id of the sending program's window, if it said.
    pub desktop_entry: String,
}

/// What the hints of a Notify call said, already picked out of the D-Bus values.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    pub urgency: Option<u8>,
    pub desktop_entry: Option<String>,
    pub image_path: Option<String>,
    pub category: Option<String>,
    pub suppress_sound: bool,
    pub transient: bool,
}

/// Keep one sender from filling the screen or the disk.
pub fn shortened(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

/// The arguments of `Notify`, made into an `Incoming`.
#[allow(clippy::too_many_arguments)]
pub fn incoming(
    app: &str,
    replaces: u32,
    app_icon: &str,
    title: &str,
    body: &str,
    actions: &[String],
    hints: Hints,
    expire: i32,
    now: i64,
) -> Incoming {
    let desktop_entry = hints.desktop_entry.unwrap_or_default();
    let icon = hints
        .image_path
        .filter(|p| !p.is_empty())
        .or_else(|| (!app_icon.is_empty()).then(|| app_icon.to_string()))
        .unwrap_or_else(|| desktop_entry.clone());
    let quiet = hints.category.as_deref() == Some("valkyrie.quiet") || hints.suppress_sound;
    let timeout = match expire {
        t if t < 0 => Some(0),
        0 => None,
        t => Some(t as u64),
    };
    Incoming {
        notice: Notice {
            id: 0,
            time: now,
            read: false,
            urgency: hints.urgency.unwrap_or(1).min(2),
            app: shortened(app, 80),
            app_id: desktop_entry
                .bytes()
                .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                .map(char::from)
                .take(128)
                .collect(),
            icon,
            title: shortened(title, 200),
            body: shortened(body, 2000),
        },
        replaces,
        actions: actions.chunks_exact(2).take(4).map(|a| (a[0].clone(), a[1].clone())).collect(),
        timeout,
        transient: hints.transient,
        quiet,
        desktop_entry,
    }
}

/// The sound for a notification of this urgency.
pub fn sound_for(urgency: u8) -> &'static str {
    match urgency {
        0 => "message",
        1 => "message-new-instant",
        _ => "dialog-warning",
    }
}

/// The notifications kept, newest first, and the number the next one gets.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub notices: Vec<Notice>,
    next_id: u32,
}

impl History {
    pub fn new(notices: Vec<Notice>) -> History {
        let next_id = notices.iter().map(|n| n.id).max().unwrap_or(0).wrapping_add(1).max(1);
        History { notices, next_id }
    }

    pub fn load() -> History {
        let text = fs::read_to_string(history_file()).unwrap_or_default();
        History::new(serde_json::from_str(&text).unwrap_or_default())
    }

    /// Only this user may read it: notifications can hold private things.
    pub fn save(&self) {
        let file = history_file();
        let result = (|| {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            let temporary = file.with_extension("tmp");
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temporary)?
                .write_all(serde_json::to_string(&self.notices).unwrap_or_default().as_bytes())?;
            fs::rename(temporary, &file)
        })();
        if let Err(e) = result {
            eprintln!("could not save notifications: {e}");
        }
        publish_unread(self.unread());
    }

    pub fn unread(&self) -> usize {
        self.notices.iter().filter(|n| !n.read).count()
    }

    /// Give `incoming` its number (the one it replaces, or a new one) and keep it unless it is
    /// transient or keeping is turned off. `seen` marks it read (the centre is open).
    pub fn receive(&mut self, incoming: &mut Incoming, keep: bool, seen: bool) -> u32 {
        let id = if incoming.replaces != 0 {
            incoming.replaces
        } else {
            let id = self.next_id;
            self.next_id = id.checked_add(1).unwrap_or(1);
            id
        };
        incoming.notice.id = id;
        self.notices.retain(|n| n.id != id);
        if !incoming.transient && keep {
            incoming.notice.read = seen;
            self.notices.insert(0, incoming.notice.clone());
            self.notices.truncate(KEPT);
        }
        id
    }

    /// True if anything changed.
    pub fn mark_read(&mut self, wanted: impl Fn(&Notice) -> bool) -> bool {
        let mut any = false;
        for notice in self.notices.iter_mut().filter(|n| !n.read && wanted(n)) {
            notice.read = true;
            any = true;
        }
        any
    }

    /// Take out the ones `wanted` picks; returns their numbers.
    pub fn remove(&mut self, wanted: impl Fn(&Notice) -> bool) -> Vec<u32> {
        let gone: Vec<u32> = self.notices.iter().filter(|n| wanted(n)).map(|n| n.id).collect();
        self.notices.retain(|n| !gone.contains(&n.id));
        gone
    }
}

fn history_file() -> PathBuf {
    crate::dirs::state().join("valkyrie/notifications.json")
}

fn unread_file() -> PathBuf {
    crate::dirs::runtime().join("valkyrie-notifications")
}

/// For the taskbar's bell.
pub fn publish_unread(unread: usize) {
    let _ = fs::write(unread_file(), unread.to_string());
}

pub fn unread() -> usize {
    fs::read_to_string(unread_file()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

fn local(time: i64) -> Option<libc::tm> {
    // SAFETY: localtime_r writes only into the tm it is given; all zeroes is a valid tm.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let time: libc::time_t = time;
        (!libc::localtime_r(&time, &mut tm).is_null()).then_some(tm)
    }
}

fn format(tm: &libc::tm, pattern: &str) -> String {
    let Ok(pattern) = std::ffi::CString::new(pattern) else { return String::new() };
    let mut buffer = [0u8; 64];
    // SAFETY: strftime writes at most buffer.len() bytes and returns how many it wrote.
    let written = unsafe { libc::strftime(buffer.as_mut_ptr().cast(), buffer.len(), pattern.as_ptr(), tm) };
    String::from_utf8_lossy(&buffer[..written]).trim().to_string()
}

/// How long ago, in words: "now", "10 min ago", "14:05", or "3 Dec, 14:05" for another day.
pub fn when(then: i64, now: i64) -> String {
    let age = now - then;
    if age < 60 {
        return "now".into();
    }
    if age < 3600 {
        return format!("{} min ago", age / 60);
    }
    let (Some(date), Some(today)) = (local(then), local(now)) else { return String::new() };
    let same_day = date.tm_year == today.tm_year && date.tm_yday == today.tm_yday;
    format(&date, if same_day { "%H:%M" } else { "%e %b, %H:%M" })
}

/// Seconds since 1970.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrives(replaces: u32, transient: bool) -> Incoming {
        let hints = Hints { transient, ..Hints::default() };
        incoming("Mail", replaces, "", "Title", "Body", &[], hints, -1, 1_800_000_000)
    }

    #[test]
    fn reads_a_notify_call() {
        let hints = Hints {
            urgency: Some(2),
            category: Some("valkyrie.quiet".into()),
            desktop_entry: Some("kitty".into()),
            ..Hints::default()
        };
        let actions: Vec<String> = ["default", "Open", "odd"].map(String::from).to_vec();
        let got = incoming("app", 0, "", "Title", "Body", &actions, hints, -1, 5);
        assert_eq!(got.notice.urgency, 2);
        assert_eq!(got.notice.icon, "kitty");
        assert_eq!(got.notice.app_id, "kitty");
        assert!(got.quiet && !got.transient);
        assert_eq!(got.actions, [("default".to_string(), "Open".to_string())]);
        assert_eq!(got.timeout, Some(0));
        assert_eq!(shortened("héllo", 2), "hé…");
        let image = Hints { image_path: Some("/tmp/a.png".into()), ..Hints::default() };
        assert_eq!(incoming("a", 0, "icon", "", "", &[], image, 0, 5).notice.icon, "/tmp/a.png");
        assert_eq!(incoming("a", 0, "icon", "", "", &[], Hints::default(), 0, 5).timeout, None);
    }

    #[test]
    fn the_history_numbers_keeps_and_replaces() {
        let mut history = History::new(vec![Notice { id: 7, ..Notice::default() }]);
        let mut first = arrives(0, false);
        assert_eq!(history.receive(&mut first, true, false), 8);
        assert_eq!(history.notices.len(), 2);
        assert_eq!(history.unread(), 2);
        // A replacement takes the old one's place.
        let mut again = arrives(8, false);
        assert_eq!(history.receive(&mut again, true, true), 8);
        assert_eq!(history.notices.len(), 2);
        assert!(history.notices[0].read);
        // Transient ones are shown, not kept.
        let mut passing = arrives(0, true);
        assert_eq!(history.receive(&mut passing, true, false), 9);
        assert_eq!(history.notices.len(), 2);
        assert!(history.mark_read(|_| true));
        assert!(!history.mark_read(|_| true));
        assert_eq!(history.remove(|n| n.id == 7), [7]);
        assert_eq!(history.notices.len(), 1);
    }

    #[test]
    fn history_survives_odd_text() {
        let notice = Notice {
            id: 7,
            time: 1_800_000_000,
            read: false,
            urgency: 2,
            app: "Mail".into(),
            app_id: "org.example.Mail".into(),
            icon: "mail-unread".into(),
            title: "He said \"hi\" ' \\ \n there".into(),
            body: "<b>ünïcode</b> 🔔".into(),
        };
        let text = serde_json::to_string(std::slice::from_ref(&notice)).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Notice>>(&text).unwrap(), [notice]);
        let older = r#"[{"id":8,"time":1,"read":false,"urgency":1,"app":"Mail","icon":"","title":"","body":""}]"#;
        assert_eq!(serde_json::from_str::<Vec<Notice>>(older).unwrap()[0].app_id, "");
        assert!(serde_json::from_str::<Vec<Notice>>("garbage").is_err());
    }

    #[test]
    fn ages() {
        let now = now();
        assert_eq!(when(now - 5, now), "now");
        assert_eq!(when(now - 600, now), "10 min ago");
        assert!(when(now - 100_000, now).contains(':'));
    }
}
