//! Your own account through AccountsService: picture, email and full name. Its polkit rule lets
//! a signed-in person change their own details with no password; other accounts still go
//! through an administrator.

use std::path::{Path, PathBuf};

use zbus::blocking::{Connection, Proxy};

const SERVICE: &str = "org.freedesktop.Accounts";
const USER: &str = "org.freedesktop.Accounts.User";
/// AccountsService refuses pictures bigger than this.
pub const MAX_PICTURE: u64 = 1024 * 1024;

fn user(bus: &Connection, name: &str) -> zbus::Result<Proxy<'static>> {
    let accounts = Proxy::new(bus, SERVICE, "/org/freedesktop/Accounts", SERVICE)?;
    let path: zbus::zvariant::OwnedObjectPath = accounts.call("FindUserByName", &(name,))?;
    Proxy::new_owned(bus.clone(), SERVICE, path, USER)
}

fn call(name: &str, method: &str, value: &str) -> Result<(), String> {
    let bus = Connection::system().map_err(|e| e.to_string())?;
    let user = user(&bus, name).map_err(|e| e.to_string())?;
    user.call_method(method, &(value,)).map(|_| ()).map_err(|e| e.to_string())
}

/// What AccountsService knows of `name`'s email; empty if nothing or no AccountsService.
pub fn email(name: &str) -> String {
    Connection::system()
        .and_then(|bus| user(&bus, name)?.get_property::<String>("Email").map_err(Into::into))
        .unwrap_or_default()
}

/// An email that is fine to keep: short, one line, and looking like an address (or empty).
pub fn good_email(email: &str) -> bool {
    email.is_empty()
        || (email.len() <= 254
            && !email.contains(char::is_whitespace)
            && email.split_once('@').is_some_and(|(who, at)| !who.is_empty() && at.contains('.') && !at.starts_with('.') && !at.ends_with('.')))
}

pub fn set_email(name: &str, email: &str) -> Result<(), String> {
    if !good_email(email) {
        return Err("not an email address".into());
    }
    call(name, "SetEmail", email)
}

pub fn set_full_name(name: &str, full: &str) -> Result<(), String> {
    call(name, "SetRealName", full)
}

/// A copy of `picture` at `scratch` that AccountsService accepts: as it is, or a 512-pixel square
/// made with ffmpeg when it is too big. Always a copy in your own folders: AccountsService only
/// copies a picture into /var/lib/AccountsService/icons (where the log-in screen looks) when it is
/// not one of the system's; a system picture it would just point at.
pub fn small_picture(picture: &Path, scratch: &Path) -> Option<PathBuf> {
    let size = std::fs::metadata(picture).ok()?.len();
    if let Some(folder) = scratch.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::remove_file(scratch);
    if size <= MAX_PICTURE {
        return std::fs::copy(picture, scratch).ok().map(|_| scratch.to_path_buf());
    }
    let shrunk = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-i"])
        .arg(picture)
        .args(["-vf", "scale=512:512:force_original_aspect_ratio=increase,crop=512:512", "-frames:v", "1"])
        .arg(scratch)
        .status()
        .is_ok_and(|s| s.success());
    (shrunk && std::fs::metadata(scratch).is_ok_and(|m| m.len() > 0 && m.len() <= MAX_PICTURE)).then(|| scratch.to_path_buf())
}

/// Your picture, for the log-in screen and everything else: AccountsService copies it to
/// /var/lib/AccountsService/icons/NAME.
pub fn set_picture(name: &str, picture: &Path) -> Result<(), String> {
    call(name, "SetIconFile", &picture.to_string_lossy())
}

/// No picture: AccountsService takes an empty path to mean that.
pub fn clear_picture(name: &str) -> Result<(), String> {
    call(name, "SetIconFile", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_that_may_be_kept() {
        assert!(good_email(""));
        assert!(good_email("freya@example.org"));
        assert!(!good_email("freya example@x.org"));
        assert!(!good_email("@example.org"));
        assert!(!good_email("freya@localhost"));
        assert!(!good_email("freya@x.org\nEvil=1"));
    }

    #[test]
    fn small_pictures_are_used_as_they_are() {
        let dir = std::env::temp_dir().join(format!("valkyrie-accounts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pic = dir.join("me.png");
        std::fs::write(&pic, [0u8; 100]).unwrap();
        assert_eq!(small_picture(&pic, &dir.join("small.png")), Some(dir.join("small.png")));
        assert_eq!(std::fs::read(dir.join("small.png")).unwrap().len(), 100);
        assert_eq!(small_picture(&dir.join("missing.png"), &dir.join("small.png")), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
