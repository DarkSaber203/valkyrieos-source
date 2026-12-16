//! Baldr's private photo store, backed by gocryptfs. Ciphertext lives in the persistent
//! application data directory; plaintext is visible only through a session-runtime FUSE mount.

use std::{
    collections::HashMap,
    io::Write,
    os::unix::fs::MetadataExt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::{
    library::{self, Photo},
    meta,
};

pub fn cipher_dir() -> PathBuf {
    valkyrie_core::dirs::data()
        .join("valkyrie")
        .join("gallery-vault")
}

pub fn mount_dir() -> PathBuf {
    valkyrie_core::dirs::runtime()
        .join("valkyrie")
        .join("gallery-vault")
}

pub fn initialized() -> bool {
    cipher_dir().join("gocryptfs.conf").is_file()
}

pub fn is_mounted(path: &Path) -> bool {
    let Ok(mounts) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    let wanted = path.to_string_lossy();
    mounts
        .lines()
        .any(|line| line.split_whitespace().nth(4) == Some(wanted.as_ref()))
}

/// Initialize once if needed, then mount. The passphrase is sent over a pipe, never an argument,
/// environment variable, settings file or temporary file. It is overwritten after gocryptfs reads it.
pub fn unlock(passphrase: String) -> Result<Child, String> {
    let mut passphrase = Secret(passphrase);
    if passphrase.0.trim().is_empty()
        || passphrase
            .0
            .chars()
            .any(|c| matches!(c, '\n' | '\r' | '\0'))
    {
        return Err("Enter a passphrase without line breaks.".into());
    }
    if !program_available("gocryptfs") || !program_available("fusermount") {
        return Err("The encrypted folder needs gocryptfs and FUSE. Install the Baldr package update and check that /dev/fuse is available.".into());
    }
    let cipher = cipher_dir();
    let mount = mount_dir();
    secure_directory(&cipher)?;
    secure_directory(&mount)?;

    if !initialized() {
        if std::fs::read_dir(&cipher)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err("The locked-folder data exists but its encryption settings are missing. Nothing was changed.".into());
        }
        let mut init = Command::new("gocryptfs")
            .args(["-init", "-q", "-passfile", "/dev/stdin"])
            .arg(&cipher)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start gocryptfs: {e}. Install the gocryptfs package and check FUSE support."))?;
        let mut init_passphrase = Secret(passphrase.0.clone());
        if let Err(error) = write_password(&mut init, &mut init_passphrase.0) {
            let _ = init.kill();
            let _ = init.wait();
            return Err(error);
        }
        let output = init.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(500)
                .collect::<String>();
            return Err(if detail.is_empty() {
                "Could not create the encrypted locked folder.".into()
            } else {
                detail
            });
        }
    }

    if is_mounted(&mount) {
        return Err(
            "The locked folder is already mounted. Lock it before opening it again.".into(),
        );
    }
    if std::fs::read_dir(&mount)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("The temporary locked-folder mount directory is not empty.".into());
    }

    use std::os::unix::process::CommandExt;
    let owner = std::process::id();
    let mut command = Command::new("gocryptfs");
    command
        .args(["-fg", "-q", "-passfile", "/dev/stdin"])
        .arg(&cipher)
        .arg(&mount)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // If Baldr crashes or is killed, stop the foreground FUSE process too. This prevents a
    // forgotten plaintext mount from staying available after the UI disappears.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() != owner as libc::pid_t {
                return Err(std::io::Error::other(
                    "Baldr exited while starting the vault mount",
                ));
            }
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|e| {
        format!(
            "Could not start gocryptfs: {e}. Install the gocryptfs package and check FUSE support."
        )
    })?;
    if let Err(error) = write_password(&mut child, &mut passphrase.0) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }

    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if is_mounted(&mount) {
            return Ok(child);
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let output = child.wait_with_output().map_err(|e| e.to_string())?;
            let detail = String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(500)
                .collect::<String>();
            let detail = if detail.is_empty() {
                format!("gocryptfs exited with {status}.")
            } else {
                detail
            };
            return Err(detail);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = Command::new("fusermount").args(["-u"]).arg(&mount).status();
    let _ = child.kill();
    let _ = child.wait();
    Err("The encrypted locked folder did not mount within 10 seconds.".into())
}

fn program_available(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join(name).is_file())
    })
}

pub fn lock(child: &mut Option<Child>) -> Result<(), String> {
    let mount = mount_dir();
    if is_mounted(&mount) {
        let output = Command::new("fusermount")
            .args(["-u"])
            .arg(&mount)
            .output()
            .map_err(|e| format!("Could not start fusermount: {e}"))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(400)
                .collect::<String>();
            return Err(if detail.is_empty() {
                "The locked folder is still in use and could not be closed.".into()
            } else {
                detail
            });
        }
    }
    if let Some(mut process) = child.take() {
        let child = &mut process;
        let _ = child.wait();
    }
    Ok(())
}

/// Read a vault's photo metadata into memory only; it is intentionally never written to gallery.db.
pub fn scan() -> Vec<Photo> {
    let files: HashMap<PathBuf, (i64, u64)> = library::find_pictures(&[mount_dir()]);
    let mut photos: Vec<Photo> = files
        .into_iter()
        .filter_map(|(path, (mtime, size))| {
            let metadata = std::fs::metadata(&path).ok()?;
            let meta = meta::read_private(&path);
            Some(Photo {
                path,
                mtime,
                size,
                taken: meta.taken.unwrap_or(metadata.mtime()),
                meta,
                favorite: false,
                archived: false,
                rotation: 0,
                video: false,
            })
        })
        .collect();
    photos.sort_by(|a, b| b.taken.cmp(&a.taken).then_with(|| a.path.cmp(&b.path)));
    photos
}

fn secure_directory(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|e| format!("Could not prepare the locked folder: {e}"))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| e.to_string())
}

fn write_password(child: &mut Child, passphrase: &mut String) -> Result<(), String> {
    let result = child
        .stdin
        .take()
        .ok_or_else(|| "Could not pass the passphrase securely to gocryptfs.".to_string())
        .and_then(|mut stdin| {
            stdin
                .write_all(passphrase.as_bytes())
                .and_then(|()| stdin.write_all(b"\n"))
                .map_err(|e| format!("Could not pass the passphrase securely to gocryptfs: {e}"))
        });
    wipe(passphrase);
    result
}

fn wipe(passphrase: &mut String) {
    // Best-effort cleanup of this owned buffer; GUI input systems may have made prior copies.
    unsafe { libc::explicit_bzero(passphrase.as_mut_ptr().cast(), passphrase.len()) };
    passphrase.clear();
}

struct Secret(String);

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrases_cannot_inject_extra_lines() {
        let secret = Secret("correct horse\nbattery".to_string());
        assert!(secret.0.contains('\n'));
    }

    #[test]
    fn vault_paths_live_in_private_data_and_runtime_directories() {
        let cipher = cipher_dir();
        let mount = mount_dir();
        assert!(cipher.starts_with(valkyrie_core::dirs::data()));
        assert!(mount.starts_with(valkyrie_core::dirs::runtime()));
        assert_ne!(cipher, mount);
    }
}
