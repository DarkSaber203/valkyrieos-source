//! Users, lock screen and privacy, date and time, language and region.

use std::{cell::RefCell, fs, rc::Rc};

use serde_json::{json, Value};
use valkyrie_core::{
    accounts, avatar,
    config::{self, Settings},
    dirs, fileops,
    odin, run,
    session::{self, Session},
};

use super::{
    system_pages::plain,
    ui::{as_admin, button, confirm, entry, in_terminal, notify, open_page, pick, refresh, refresh_page, searchable, toggle, value, Control, Ui},
};

pub fn user_name() -> String {
    // SAFETY: getpwuid returns a pointer into static storage or null; it is read at once.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if entry.is_null() {
            return std::env::var("USER").unwrap_or_default();
        }
        std::ffi::CStr::from_ptr((*entry).pw_name).to_string_lossy().into_owned()
    }
}

// ---- Users

struct User {
    name: String,
    full_name: String,
    home: String,
}

/// The people (not system accounts) in `/etc/passwd`.
fn people(passwd: &str) -> Vec<User> {
    passwd
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let [name, _, uid, _, gecos, home, shell] = fields[..] else { return None };
            let uid: u32 = uid.parse().ok()?;
            // Accounts nobody can log in to belong to programs, whatever their number.
            let person = (1000..60000).contains(&uid) && !shell.ends_with("/nologin") && !shell.ends_with("/false");
            person.then(|| User {
                name: name.to_string(),
                full_name: gecos.split(',').next().unwrap_or_default().to_string(),
                home: home.to_string(),
            })
        })
        .collect()
}

/// A name `useradd` accepts.
fn good_user_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Whether this account has a password that unlocking could ask for. Only a user allowed
/// to use `sudo` freely (the live user) can be told for certain; others have one.
pub fn has_password() -> bool {
    let me = user_name();
    run::output("sudo", &["-n", "passwd", "-S", &me])
        .is_none_or(|status| !matches!(status.split_whitespace().nth(1), Some("NP" | "L" | "LK")))
}

fn change_password() {
    in_terminal("Change your password", "echo 'Choose a new password.'; passwd || sudo passwd \"$1\"", &[&user_name()], |_| {
        refresh_page("privacy")
    });
}

/// The members of the group that may administer the computer.
fn administrators(group: &str) -> Vec<String> {
    group
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let [name, _, _, members] = fields[..] else { return None };
            (name == "wheel").then(|| members.split(',').filter(|m| !m.is_empty()).map(String::from).collect())
        })
        .next()
        .unwrap_or_default()
}

/// One or two capital letters for a picture-less avatar.
fn initials(full_name: &str, name: &str) -> String {
    let words: Vec<&str> = full_name.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [] => name.chars().next().into_iter().collect(),
        [one] => one.chars().next().into_iter().collect(),
        [first, .., last] => first.chars().next().into_iter().chain(last.chars().next()).collect(),
    };
    letters.to_uppercase()
}

/// A full name that fits in the password file.
fn good_full_name(name: &str) -> bool {
    !name.contains([':', ',', '\n']) && name.len() <= 100
}

/// Run each command as administrator, one after the other, then `done`.
fn run_in_order(mut steps: Vec<Vec<String>>, done: Rc<dyn Fn()>) {
    if steps.is_empty() {
        return done();
    }
    let step = steps.remove(0);
    let words: Vec<&str> = step.iter().map(String::as_str).collect();
    as_admin("Change an account", words[0], &words[1..], move |worked| {
        if worked {
            run_in_order(steps, done);
        } else {
            done();
        }
    });
}

thread_local! {
    /// The account shown on the right ("" for the form for a new one).
    static SELECTED: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn text_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn act_on_account(v: &Value, me: &str, admins: &[String]) {
    if let Some(who) = v.get("select") {
        SELECTED.with(|s| *s.borrow_mut() = Some(who.as_str().unwrap_or_default().to_string()));
        return refresh();
    }
    if let Some(who) = v.get("password").and_then(Value::as_str) {
        if who == me {
            change_password();
        } else {
            if !good_user_name(who) {
                return;
            }
            in_terminal("Change a password", "sudo passwd -- \"$1\"", &[who], |_| {});
        }
        return;
    }
    if v.get("fingerprint").is_some() {
        return in_terminal("Fingerprint", "valkyrie-fingerprint", &[], |_| {});
    }
    if let Some(who) = v.get("delete").and_then(Value::as_str) {
        if who == me || !good_user_name(who) {
            return;
        }
        let script = "echo \"This removes the account $1. Its files in /home are kept.\"\n\
                      read -rp 'Type the account name to confirm: ' typed\n\
                      [ \"$typed\" = \"$1\" ] && sudo userdel -- \"$1\"";
        return in_terminal("Remove an account", script, &[who], |_| refresh_page("users"));
    }
    if let Some(change) = v.get("apply") {
        let (who, full, admin) = (text_of(change, "name"), text_of(change, "full"), change.get("admin").and_then(Value::as_bool));
        if !good_full_name(&full) || !good_user_name(&who) {
            return;
        }
        // Your own name and email need no password: AccountsService lets you change them.
        if who == me {
            let email = text_of(change, "email");
            if !accounts::good_email(&email) {
                return notify("Email", "That is not an email address.");
            }
            let full_done = change.get("full").is_none() || accounts::set_full_name(&who, &full).is_ok();
            let email_done = change.get("email").is_none() || accounts::set_email(&who, &email).is_ok();
            if !full_done || !email_done {
                notify("Users", "AccountsService did not take the change.");
            }
            return refresh_page("users");
        }
        let mut steps = vec![vec!["usermod".to_string(), "-c".into(), full, "--".into(), who.clone()]];
        let was = admins.contains(&who);
        // Taking administration away from yourself could lock you out of everything.
        if let Some(admin) = admin.filter(|a| *a != was && who != me) {
            steps.push(vec!["gpasswd".into(), (if admin { "-a" } else { "-d" }).into(), who.clone(), "wheel".into()]);
        }
        return run_in_order(steps, Rc::new(|| refresh_page("users")));
    }
    if let Some(pic) = v.get("setAvatar") {
        let (who, src) = (text_of(pic, "name"), text_of(pic, "path"));
        if !good_user_name(&who) || src.is_empty() {
            return;
        }
        let src_path = std::path::PathBuf::from(&src);
        // Verify the calling user can actually read the source file before any privileged copy.
        if !src_path.is_file() || fs::File::open(&src_path).is_err() {
            return notify("Profile picture", "That picture could not be read.");
        }
        let scratch = dirs::cache().join("valkyrie-avatar.png");
        if who == me {
            let home = dirs::home();
            let _ = fs::copy(&src_path, home.join(".face"));
            let _ = fs::copy(&src_path, home.join(".face.icon"));
            // Through AccountsService: no password, and the log-in screen gets it too.
            let done = match accounts::small_picture(&src_path, &scratch) {
                Some(small) => accounts::set_picture(&who, &small),
                None => Err("too big".into()),
            };
            if let Err(e) = done {
                notify("Profile picture", &format!("The picture could not be set ({e})."));
            }
            return refresh_page("users");
        }
        let Some(staged) = accounts::small_picture(&src_path, &scratch) else {
            return notify("Profile picture", "That picture could not be prepared.");
        };
        let staged_str = staged.to_string_lossy().into_owned();
        let dest = avatar::system_path(&who).to_string_lossy().into_owned();
        return as_admin("Set profile picture", "install", &["-Dm644", "--", &staged_str, &dest], |_| {
            refresh_page("users");
        });
    }
    if let Some(who) = v.get("clearAvatar").and_then(Value::as_str) {
        if !good_user_name(who) {
            return;
        }
        if who == me {
            let home = dirs::home();
            let _ = fs::remove_file(home.join(".face"));
            let _ = fs::remove_file(home.join(".face.icon"));
            if accounts::clear_picture(who).is_ok() {
                return refresh_page("users");
            }
        }
        let dest = avatar::system_path(who).to_string_lossy().into_owned();
        return as_admin("Remove profile picture", "rm", &["-f", "--", &dest], |_| {
            refresh_page("users");
        });
    }
    if let Some(new) = v.get("create") {
        let (name, full) = (text_of(new, "name"), text_of(new, "full"));
        if !good_user_name(&name) || !good_full_name(&full) {
            return notify("Add an account", "That name cannot be used for an account.");
        }
        let admin = new.get("admin").and_then(Value::as_bool).unwrap_or(false);
        let groups = if admin { "video,audio,input,seat,wheel" } else { "video,audio,input,seat" };
        let script = "sudo useradd -m -c \"$3\" -G \"$2\" -- \"$1\" && echo \"Choose a password for $1.\" && sudo passwd -- \"$1\"";
        let chosen = name.clone();
        in_terminal("Add an account", script, &[&name, groups, &full], move |worked| {
            if worked {
                SELECTED.with(|s| *s.borrow_mut() = Some(chosen));
            }
            refresh_page("users");
        });
    }
}

pub fn users(page: &mut Ui) {
    let me = user_name();
    let people = people(&fs::read_to_string("/etc/passwd").unwrap_or_default());
    let admins = administrators(&fs::read_to_string("/etc/group").unwrap_or_default());
    // Someone who is not in the list (root, say) starts on the first person that is.
    let first = people.iter().find(|u| u.name == me).or_else(|| people.first()).map(|u| u.name.clone()).unwrap_or_default();
    let selected = SELECTED.with(|s| s.borrow().clone()).filter(|s| s.is_empty() || people.iter().any(|u| u.name == *s)).unwrap_or(first);
    let shown: Vec<Value> = people
        .iter()
        .map(|u| {
            json!({
                "name": u.name, "full": u.full_name, "initials": initials(&u.full_name, &u.name),
                "avatar": avatar::url_for(&u.name),
                "email": accounts::email(&u.name),
                "admin": admins.contains(&u.name), "home": u.home, "mine": u.name == me,
            })
        })
        .collect();
    let stock_avatars: Vec<Value> = avatar::stock()
        .into_iter()
        .map(|a| {
            json!({
                "name": a.name,
                "path": a.path.to_string_lossy(),
                "url": avatar::file_url_with_stamp(&a.path),
            })
        })
        .collect();
    let data = json!({
        "people": shown,
        "selected": selected,
        "stockAvatars": stock_avatars,
        "fingerprint": fs::metadata("/usr/bin/valkyrie-fingerprint").is_ok()
            || fs::metadata("/usr/local/bin/valkyrie-fingerprint").is_ok(),
    });
    page.special("users", data, move |v| act_on_account(v, &me, &admins));
}

// ---- Lock screen and privacy

const LOCK_AFTER: [(&str, u32); 7] = [
    ("Never", 0),
    ("After 1 minute", 60),
    ("After 3 minutes", 180),
    ("After 5 minutes", 300),
    ("After 10 minutes", 600),
    ("After 15 minutes", 900),
    ("After 30 minutes", 1800),
];

const NO_PASSWORD: &str = "This account has no password, so a locked screen could never be unlocked. \
                           Set a password first; the locking choices appear afterwards.";

thread_local! {
    static RECENT_CLEARED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Forget the recently used files that programs list (GTK's and Qt's file dialogs read this).
fn clear_recent() -> std::io::Result<()> {
    let file = dirs::data().join("recently-used.xbel");
    if !file.exists() {
        return Ok(());
    }
    fs::write(
        file,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n></xbel>\n",
    )
}

pub fn privacy(page: &mut Ui) {
    let session = Session::load();
    page.section("Lock screen");
    if has_password() {
        page.row("Lock when idle", pick(&LOCK_AFTER, session.lock_after, |v| session::update(|s| s.lock_after = v)));
        page.row("Lock before sleeping", toggle(session.lock_before_suspend, |on| session::update(|s| s.lock_before_suspend = on)));
        page.row("Show media on the lock screen", toggle(session.lock_media_card, |on| session::update(|s| s.lock_media_card = on)));
        page.line(vec![button("Lock now", odin::lock), button("Change password", change_password)]);
    } else {
        page.note(NO_PASSWORD);
        page.line(vec![button("Set a password", change_password), button("Check again", refresh)]);
        // Anything chosen earlier must not lock the person out.
        if session.lock_after != 0 || session.lock_before_suspend {
            session::update(|s| {
                s.lock_after = 0;
                s.lock_before_suspend = false;
            });
        }
    }

    page.section("History");
    let settings = Settings::load();
    page.row("Keep past notifications", toggle(settings.keep_notifications, |on| config::update(|s| s.keep_notifications = on)));
    page.row("Notification history", button("Clear", || {
        std::thread::spawn(|| crate::notify::control("Clear"));
    }));
    let cleared = RECENT_CLEARED.with(std::cell::Cell::get);
    let recent: Control = if cleared {
        button("Cleared", || {}).enabled(false)
    } else {
        button("Clear", || match clear_recent() {
            Ok(()) => {
                RECENT_CLEARED.with(|c| c.set(true));
                refresh();
            }
            Err(e) => notify("Could not clear recent files", &e.to_string()),
        })
    };
    page.row("Recently used files", recent);
    let empty = fileops::trash_is_empty();
    let trash = button(if empty { "Already empty" } else { "Empty Trash" }, || {
        confirm("Empty Trash", "Delete everything in the Trash for good?", "Empty Trash", || {
            if let Err(e) = fileops::empty_trash() {
                notify("Could not empty the Trash", &e);
            }
            refresh_page("privacy");
        });
    });
    page.row("Trash", trash.enabled(!empty));

    // The same lines the security setup ends with, always here.
    if !std::path::Path::new("/run/archiso/bootmnt").exists() {
        let state = crate::security::current();
        page.section("Disk and startup security");
        for line in valkyrie_core::bootsec::summary(&state) {
            page.row(line.label, value(line.value));
        }
        let open = if crate::security::unfinished(&state) { "Continue the security setup" } else { "Open security" };
        page.line(vec![
            button(open, || run::start("valkyrie-security", &[])),
            button("Check again", || refresh_page("privacy")),
        ]);
    }
}

// ---- Date and time

/// A date and time the way `timedatectl set-time` reads it: "2026-01-31 14:30".
fn good_time(text: &str) -> bool {
    let number = |range: std::ops::Range<usize>| text.get(range).filter(|t| t.chars().all(|c| c.is_ascii_digit()))?.parse::<u32>().ok();
    if text.len() != 16 || &text[4..5] != "-" || &text[7..8] != "-" || &text[10..11] != " " || &text[13..14] != ":" {
        return false;
    }
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) =
        (number(0..4), number(5..7), number(8..10), number(11..13), number(14..16))
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day) && hour < 24 && minute < 60
}

fn property(text: &str, key: &str) -> String {
    text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().to_string()
}

/// "+0100" as seconds east of UTC.
fn offset(zone: &str) -> i64 {
    let zone = zone.trim();
    let (sign, digits) = match zone.split_at_checked(1) {
        Some(("-", rest)) => (-1, rest),
        Some(("+", rest)) => (1, rest),
        _ => return 0,
    };
    let hours = digits.get(0..2).and_then(|h| h.parse::<i64>().ok()).unwrap_or(0);
    let minutes = digits.get(2..4).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0);
    sign * (hours * 3600 + minutes * 60)
}

const WEEK_STARTS: [(&str, u8); 3] = [
    ("Use system locale", 0),
    ("Sunday", 1),
    ("Monday", 2),
];

pub fn date_time(page: &mut Ui) {
    page.section("Now");
    // The time zone is read afresh each time the page is drawn, so a change shows at once.
    let zone = run::output("date", &["+%z"]).unwrap_or_default();
    page.row("Date and time", Control::Clock { offset: offset(&zone), h24: Settings::load().clock_24h });
    page.row("24-hour clock", toggle(Settings::load().clock_24h, |on| {
        config::update(|s| s.clock_24h = on);
        refresh();
    }));
    page.row("Show seconds in the taskbar clock", toggle(Settings::load().clock_seconds, |on| {
        config::update(|s| s.clock_seconds = on);
        refresh();
    }));
    let settings = Settings::load();
    page.row("First day of the week", pick(&WEEK_STARTS, settings.calendar_week_start, |day| {
        config::update(|s| s.calendar_week_start = day);
        refresh();
    }));

    let state = plain("timedatectl", &["show"]).unwrap_or_default();
    let zones: Vec<String> = plain("timedatectl", &["list-timezones"]).unwrap_or_default().lines().map(String::from).collect();
    if zones.is_empty() {
        page.note("The system's time service did not answer, so the time zone cannot be changed here.");
        return;
    }

    page.section("Time zone");
    let current = property(&state, "Timezone");
    let selected = zones.iter().position(|z| *z == current).unwrap_or(0);
    let all = zones.clone();
    page.row("Time zone", searchable(&zones, selected, move |i| {
        if let Some(zone) = all.get(i) {
            as_admin("Set the time zone", "timedatectl", &["set-timezone", zone], |_| refresh_page("datetime"));
        }
    }));
    let mut second_zones = vec![valkyrie_core::i18n::tr("Off")];
    second_zones.extend(zones.iter().cloned());
    let selected_second = zones
        .iter()
        .position(|zone| zone == &settings.calendar_second_timezone)
        .map_or(0, |index| index + 1);
    let all_second = second_zones.clone();
    page.row("Second time zone in calendar", searchable(&second_zones, selected_second, move |i| {
        if let Some(zone) = all_second.get(i) {
            config::update(|s| s.calendar_second_timezone = if i == 0 { String::new() } else { zone.clone() });
            refresh();
        }
    }));

    page.section("Clock");
    let automatic = property(&state, "NTP") == "yes";
    page.row("Set the time from the internet", toggle(automatic, |on| {
        let on = if on { "true" } else { "false" };
        as_admin("Automatic time", "timedatectl", &["set-ntp", on], |_| refresh_page("datetime"));
    }));
    if !automatic {
        let pattern = r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$";
        page.row("Set the time by hand", entry("2026-01-31 14:30", "Set", pattern, |text| {
            if !good_time(&text) {
                return notify("Set the time", "That is not a date and time this calendar has.");
            }
            let time = format!("{text}:00");
            as_admin("Set the time", "timedatectl", &["set-time", &time], |_| refresh_page("datetime"));
        }));
    }
}

// ---- Language and region

/// Names like "de_DE" or "ast_ES".
fn good_locale(name: &str) -> bool {
    name.split_once('_').is_some_and(|(language, country)| {
        (2..=3).contains(&language.len())
            && language.chars().all(|c| c.is_ascii_lowercase())
            && country.len() == 2
            && country.chars().all(|c| c.is_ascii_uppercase())
    })
}

pub fn region(page: &mut Ui) {
    let status = plain("localectl", &["status"]).unwrap_or_default();
    let current = status
        .split_whitespace()
        .find_map(|word| word.strip_prefix("LANG="))
        .map(String::from)
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let locales: Vec<String> = plain("localectl", &["list-locales"]).unwrap_or_default().lines().map(String::from).collect();

    page.section("Language and formats");
    if locales.is_empty() {
        page.row("Language", value(&current));
    } else {
        let selected = locales.iter().position(|l| *l == current).unwrap_or(0);
        let all = locales.clone();
        page.row("Language, dates and numbers", searchable(&locales, selected, move |i| {
            if let Some(locale) = all.get(i) {
                let setting = format!("LANG={locale}");
                as_admin("Set the language", "localectl", &["set-locale", &setting], |_| refresh_page("region"));
            }
        }));
    }
    page.note("A new language applies after you log out. Only languages the system has generated are listed.");

    page.section("Add a language");
    page.row("Language and country code", entry("de_DE", "Add", "^[a-z]{2,3}_[A-Z]{2}$", |name| {
        if !good_locale(&name) {
            return;
        }
        let script = "grep -q \"^#\\?$1.UTF-8 UTF-8\" /etc/locale.gen || { echo \"There is no language called $1.\"; false; } &&\n\
                      sudo sed -i \"s/^#\\($1\\.UTF-8 UTF-8\\)/\\1/\" /etc/locale.gen && sudo locale-gen";
        in_terminal("Add a language", script, &[&name], |_| refresh_page("region"));
    }));

    page.section("Keyboard");
    page.line(vec![button("Choose the keyboard layout", || open_page("keyboard"))]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_are_listed() {
        let text = "root:x:0:0::/root:/bin/bash\nsam:x:1000:1000:Sam Doe,,,:/home/sam:/bin/zsh\nnobody:x:65534:65534::/:/bin/false\nbuild:x:30001:30000::/var/empty:/usr/sbin/nologin\n";
        let found = people(text);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].full_name.as_str()), ("sam", "Sam Doe"));
    }

    #[test]
    fn what_may_be_typed() {
        assert!(good_user_name("sam-2") && !good_user_name("Sam") && !good_user_name("2sam") && !good_user_name("a b"));
        assert!(good_locale("de_DE") && !good_locale("de_DE; rm") && !good_locale("german"));
        assert!(good_time("2026-01-31 14:30") && !good_time("2026-13-31 14:30") && !good_time("tomorrow"));
        assert!(good_time("2028-02-29 00:00") && !good_time("2026-02-29 00:00") && !good_time("2026-01-31 24:00"));
        assert_eq!(property("Timezone=Europe/Oslo\nNTP=yes\nNTPSynchronized=no", "NTP"), "yes");
        assert_eq!((offset("+0100\n"), offset("-0530"), offset("")), (3600, -19800, 0));
    }

    #[test]
    fn administrators_and_avatars() {
        assert_eq!(administrators("root:x:0:\nwheel:x:998:ann,bob\n"), vec!["ann", "bob"]);
        assert!(administrators("wheel:x:998:\n").is_empty());
        assert_eq!(initials("Astrid Berg", "astrid"), "AB");
        assert_eq!(initials("", "astrid"), "A");
        assert_eq!(initials("Cher", "c"), "C");
        assert!(good_full_name("Astrid Berg") && !good_full_name("a:b"));
    }
}
