//! The Store's administrator part, run through `pkexec` (polkit asks for the password):
//!
//!     valkyrie-store-helper install PACKAGE...
//!     valkyrie-store-helper remove PACKAGE...
//!     valkyrie-store-helper upgrade
//!
//! It runs pacman and nothing else, with fixed options, after checking every package name. It
//! never removes the packages that make up the system. pacman's output is passed through, so the
//! Store can show it.

use std::{os::unix::process::CommandExt, process::Command};

use valkyrie_core::store::{live_system, valid_package};

/// Packages that are never removed from here: without them the computer does not start or the
/// Store stops working.
const PROTECTED: &[&str] = &[
    "base", "linux", "linux-cachyos", "linux-firmware", "systemd", "glibc", "pacman", "sudo", "polkit", "sddm",
    "mesa", "networkmanager", "grub", "mkinitcpio", "filesystem", "bash", "coreutils",
    "shadow", "pam", "util-linux", "libarchive", "openssl", "dbus", "dbus-broker",
    "odin-wm", "valkyrie-shell", "valkyrie-lock", "valkyrie-keyring", "valkyrie-themes",
];

fn arguments(action: &str, packages: &[String]) -> Result<Vec<String>, String> {
    if let Some(bad) = packages.iter().find(|p| !valid_package(p)) {
        return Err(format!("not a package name: {bad:?}"));
    }
    let mut args: Vec<String> = match action {
        "install" if !packages.is_empty() => {
            // Arch needs a full upgrade with any install. The live system only fetches the
            // package lists: upgrading everything would fill its memory.
            let sync = if live_system() { "-Sy" } else { "-Syu" };
            vec![sync.into(), "--needed".into()]
        }
        "remove" if !packages.is_empty() => {
            if let Some(kept) = packages.iter().find(|p| PROTECTED.contains(&p.as_str())) {
                return Err(format!("{kept} is part of the system and is not removed from the Store"));
            }
            vec!["-Rns".into()]
        }
        // The live system runs from memory: a full upgrade would fill it.
        "upgrade" if live_system() => return Err("the live system is not updated".into()),
        "upgrade" if packages.is_empty() => vec!["-Syu".into()],
        _ => return Err("usage: valkyrie-store-helper install|remove PACKAGE... | upgrade".into()),
    };
    args.extend(["--noconfirm".to_string(), "--noprogressbar".to_string(), "--".to_string()]);
    args.extend(packages.iter().cloned());
    if action == "upgrade" {
        args.pop(); // no "--" without packages
    }
    Ok(args)
}

fn main() {
    let mut words = std::env::args().skip(1);
    let action = words.next().unwrap_or_default();
    let packages: Vec<String> = words.collect();
    let args = match arguments(&action, &packages) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("valkyrie-store-helper: {e}");
            std::process::exit(2);
        }
    };
    let error = Command::new("/usr/bin/pacman")
        .args(&args)
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin")
        .env("LANG", std::env::var("LANG").unwrap_or_else(|_| "C.UTF-8".into()))
        .exec();
    eprintln!("valkyrie-store-helper: could not run pacman: {error}");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_checked_packages_reach_pacman() {
        let args = arguments("install", &names(&["firefox", "vlc"])).unwrap();
        assert!(args[0] == "-Syu" || args[0] == "-Sy");
        assert_eq!(args[1..], names(&["--needed", "--noconfirm", "--noprogressbar", "--", "firefox", "vlc"]));
        assert_eq!(arguments("remove", &names(&["gimp"])).unwrap(), names(&["-Rns", "--noconfirm", "--noprogressbar", "--", "gimp"]));
        assert_eq!(arguments("upgrade", &[]).unwrap(), names(&["-Syu", "--noconfirm", "--noprogressbar"]));
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(arguments("install", &names(&["--overwrite=*"])).is_err());
        assert!(arguments("install", &names(&["firefox; rm -rf /"])).is_err());
        assert!(arguments("install", &[]).is_err());
        assert!(arguments("remove", &names(&["linux-cachyos"])).is_err());
        assert!(arguments("remove", &names(&["pacman"])).is_err());
        assert!(arguments("remove", &names(&["odin-wm"])).is_err());
        assert!(arguments("remove", &names(&["valkyrie-shell"])).is_err());
        assert!(arguments("remove", &names(&["valkyrie-keyring"])).is_err());
        assert!(arguments("upgrade", &names(&["firefox"])).is_err());
        assert!(arguments("shell", &names(&["bash"])).is_err());
    }
}
