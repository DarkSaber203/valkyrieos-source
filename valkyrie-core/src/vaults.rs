//! Named, local encrypted folders for Yggdrasil. gocryptfs owns the cryptography;
//! we store only a display name and manage its mount. Passwords travel over stdin.

use crate::{dirs, i18n::tr};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
struct Record {
    name: String,
}

#[derive(Serialize)]
pub struct Vault {
    pub id: String,
    pub name: String,
    pub cipher: PathBuf,
    pub mount: PathBuf,
    pub unlocked: bool,
    pub initialized: bool,
}

pub struct Store {
    data: PathBuf,
    runtime: PathBuf,
}

/// Explicitly release the flock before closing the descriptor. A concurrently
/// forked child can briefly inherit the open file description before exec closes
/// it; relying on close alone would let that child extend the lock's lifetime.
pub struct OperationGuard(File);

impl Drop for OperationGuard {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

/// Own and best-effort erase the Rust copy, including on early returns. Qt's input
/// system can have prior copies; this is not a promise of locked or unswappable memory.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(text: String) -> Self {
        Self(text.into_bytes())
    }

    fn validate(&self, creating: bool) -> Result<(), String> {
        let text = std::str::from_utf8(&self.0).map_err(|_| tr("Invalid passphrase."))?;
        if text.is_empty()
            || text.len() > 4096
            || text.chars().any(|c| matches!(c, '\n' | '\r' | '\0'))
        {
            return Err(tr(
                "Enter a passphrase without line breaks (at most 4096 bytes).",
            ));
        }
        if creating && text.chars().count() < 12 {
            return Err(tr("Use at least 12 characters for a new vault passphrase."));
        }
        Ok(())
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        unsafe { libc::explicit_bzero(self.0.as_mut_ptr().cast(), self.0.len()) };
    }
}

impl Store {
    pub fn user() -> Result<Self, String> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| {
                tr("Vaults need a signed-in desktop session (XDG_RUNTIME_DIR is missing).")
            })?;
        check_private_directory(&runtime)?;
        Ok(Self {
            data: dirs::data().join("valkyrie/vaults"),
            runtime: runtime.join("valkyrie/vaults"),
        })
    }

    fn prepare(&self) -> Result<OperationGuard, String> {
        for root in [&self.data, &self.runtime] {
            // Do not follow a substituted valkyrie/vaults directory or change its permissions.
            let parent = root
                .parent()
                .ok_or_else(|| tr("Invalid vault directory."))?;
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let meta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
            if !meta.file_type().is_dir() || meta.uid() != unsafe { libc::geteuid() } {
                return Err(tr(
                    "The vault parent must be a folder owned by you, not a symbolic link.",
                ));
            }
            private_directory(root)?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(self.runtime.join("operations.lock"))
            .map_err(|e| e.to_string())?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(tr(
                "Another vault operation is running. Try again when it finishes.",
            ));
        }
        Ok(OperationGuard(lock))
    }

    fn vault(&self, id: &str) -> Result<Vault, String> {
        validate_id(id)?;
        let directory = self.data.join(id);
        check_private_directory(&directory)?;
        // The record holds only the display name. Losing it must not hide the files, or the
        // user's other vaults: fall back to a name made from the folder's.
        let name = read_name(&directory.join("vault.json"))
            .unwrap_or_else(|| format!("{} {}", tr("Unnamed vault"), &id[..8]));
        let cipher = directory.join("encrypted");
        let mount = self.runtime.join(id);
        let initialized = fs::symlink_metadata(cipher.join("gocryptfs.conf"))
            .is_ok_and(|m| m.file_type().is_file());
        let unlocked = mount_state(&mount, id)?;
        Ok(Vault {
            id: id.into(),
            name,
            cipher,
            mount,
            initialized,
            unlocked,
        })
    }

    pub fn list(&self) -> Result<Vec<Vault>, String> {
        if !self.data.exists() {
            return Ok(Vec::new());
        }
        check_private_directory(&self.data)?;
        let mut vaults = Vec::new();
        for entry in fs::read_dir(&self.data).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if validate_id(&id).is_err() {
                continue;
            }
            // Creation was cut off before anything was stored: there is nothing to show.
            let folder = self.data.join(&id);
            if !folder.join("vault.json").exists() && !folder.join("encrypted").exists() {
                continue;
            }
            vaults.push(self.vault(&id)?);
        }
        vaults.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        Ok(vaults)
    }

    /// A new empty vault, initially locked. Never encrypt/delete an existing folder in place.
    pub fn create(&self, name: &str, passphrase: Secret) -> Result<Vault, String> {
        let name = name.trim();
        validate_name(name)?;
        passphrase.validate(true)?;
        let _lock = self.prepare()?;
        if self
            .list()?
            .iter()
            .any(|v| v.name.to_lowercase() == name.to_lowercase())
        {
            return Err(tr("A vault already has that name. Choose another name."));
        }
        let mut bytes = [0u8; 16];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| e.to_string())?;
        let id = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let directory = self.data.join(&id);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(|e| e.to_string())?;
        let record =
            serde_json::to_vec(&Record { name: name.into() }).map_err(|e| e.to_string())?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join("vault.json"))
            .map_err(|e| e.to_string())?;
        file.write_all(&record)
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        // Keep the record on failure so an interrupted setup is visible and retryable.
        let vault = self.vault(&id)?;
        self.initialize(&vault, &passphrase)?;
        self.vault(&id)
    }

    fn initialize(&self, vault: &Vault, secret: &Secret) -> Result<(), String> {
        secret.validate(true)?;
        private_directory(&vault.cipher)?;
        if fs::read_dir(&vault.cipher)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err(tr("Vault setup is incomplete and its encrypted directory is not empty. Keep it for recovery; nothing was overwritten."));
        }
        run(
            Command::new("gocryptfs")
                .args(["-init", "-q", "-passfile", "/dev/stdin"])
                .arg(&vault.cipher),
            Some(secret),
        )?;
        if !vault.cipher.join("gocryptfs.conf").is_file() {
            return Err(tr(
                "Vault creation did not produce an encryption configuration.",
            ));
        }
        Ok(())
    }

    pub fn unlock(&self, id: &str, passphrase: Secret) -> Result<PathBuf, String> {
        passphrase.validate(false)?;
        let _lock = self.prepare()?;
        let vault = self.vault(id)?;
        if vault.unlocked {
            return Ok(vault.mount);
        }
        if vault.initialized {
            check_private_directory(&vault.cipher)?;
        } else {
            self.initialize(&vault, &passphrase)?;
        }
        if !Path::new("/dev/fuse").exists() {
            return Err(tr(
                "FUSE is unavailable (/dev/fuse is missing). The vault remains locked.",
            ));
        }
        private_directory(&vault.mount)?;
        fs::set_permissions(&vault.mount, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        if fs::read_dir(&vault.mount)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err(tr(
                "The vault's mount folder is not empty. Nothing was hidden or overwritten.",
            ));
        }
        let result = run(
            Command::new("gocryptfs")
                .args(["-q", "-nosyslog", "-passfile", "/dev/stdin", "-fsname"])
                .arg(format!("valkyrie-vault-{id}"))
                .arg(&vault.cipher)
                .arg(&vault.mount),
            Some(&passphrase),
        );
        // Query the kernel even on failure: never present a live plaintext mount as locked.
        if mount_state(&vault.mount, id)? {
            return Ok(vault.mount);
        }
        let _ = fs::set_permissions(&vault.mount, fs::Permissions::from_mode(0o000));
        result?;
        Err(tr(
            "The vault did not mount. Its encrypted files were not changed.",
        ))
    }

    pub fn lock(&self, id: &str) -> Result<(), String> {
        let _lock = self.prepare()?;
        let vault = self.vault(id)?;
        if !vault.unlocked {
            return Ok(());
        }
        // No lazy/force unmount: open files must cause a visible failure.
        let program = if crate::run::on_path("fusermount3") {
            "fusermount3"
        } else {
            "fusermount"
        };
        run(Command::new(program).args(["-u", "--"]).arg(&vault.mount), None)
            .map_err(|_| tr("Could not lock the vault. Close files and terminals using it, finish transfers, then try again."))?;
        if mount_state(&vault.mount, id)? {
            return Err(tr(
                "The vault is still unlocked. Close files using it and try again.",
            ));
        }
        // Prevent ordinary writes into the now-empty mountpoint while it is locked.
        fs::set_permissions(&vault.mount, fs::Permissions::from_mode(0o000))
            .map_err(|e| e.to_string())?;
        let _ = crate::thumbnails::clear_vault_cache(Some(id));
        Ok(())
    }
}

fn read_name(path: &Path) -> Option<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut text = String::new();
    file.take(4096).read_to_string(&mut text).ok()?;
    let record: Record = serde_json::from_str(&text).ok()?;
    validate_name(&record.name).ok()?;
    Some(record.name)
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(tr("Invalid vault identifier."))
    }
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty()
        || name.chars().count() > 60
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        Err(tr(
            "Use a vault name of 1–60 characters without slashes or control characters.",
        ))
    } else {
        Ok(())
    }
}

fn private_directory(path: &Path) -> Result<(), String> {
    match fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
    {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.to_string()),
    }
    check_private_directory(path)
}

fn check_private_directory(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_dir()
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.mode() & 0o077 != 0
    {
        return Err(tr(
            "Vault directories must be private folders owned by you, not symbolic links.",
        ));
    }
    Ok(())
}

/// Run without capturing stdout (initialization can print a recovery key) or diagnostics
/// containing private filenames. The finite stdin write is smaller than a Linux pipe.
fn run(command: &mut Command, secret: Option<&Secret>) -> Result<(), String> {
    let mut child = command.stdin(if secret.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        .map_err(|_| tr("Could not start the vault helper. Install the Yggdrasil update with gocryptfs and FUSE."))?;
    if let Some(secret) = secret {
        let result = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("missing pipe"))
            .and_then(|mut stdin| {
                stdin
                    .write_all(&secret.0)
                    .and_then(|()| stdin.write_all(b"\n"))
            });
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(tr("Could not send the passphrase to the vault helper."));
        }
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            // gocryptfs's own code for a wrong password (its internal/exitcodes).
            Ok(Some(status)) if secret.is_some() && status.code() == Some(12) => {
                return Err(tr("That passphrase is not right. Try again."));
            }
            Ok(Some(status)) => return Err(format!("{} ({})", tr("Vault operation failed. Check the passphrase and that gocryptfs and FUSE are available."), status)),
            Ok(None) if start.elapsed() < Duration::from_secs(30) => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill(); let _ = child.wait();
                return Err(tr("The vault operation timed out. Check the vault status before trying again."));
            }
        }
    }
}

fn mount_state(path: &Path, id: &str) -> Result<bool, String> {
    let mounts = fs::read_to_string("/proc/self/mountinfo").map_err(|e| e.to_string())?;
    parse_mount_state(&mounts, path, id)
}

fn parse_mount_state(mounts: &str, path: &Path, id: &str) -> Result<bool, String> {
    use std::os::unix::ffi::OsStrExt;
    for line in mounts.lines() {
        let Some((before, after)) = line.split_once(" - ") else {
            continue;
        };
        let Some(point) = before.split_whitespace().nth(4) else {
            continue;
        };
        if unescape_mount(point) != path.as_os_str().as_bytes() {
            continue;
        }
        let mut fields = after.split_whitespace();
        if fields.next() == Some("fuse.gocryptfs")
            && fields.next() == Some(format!("valkyrie-vault-{id}").as_str())
        {
            return Ok(true);
        }
        return Err(tr(
            "Another filesystem is mounted at this vault's location. Nothing was unmounted.",
        ));
    }
    Ok(false)
}

fn unescape_mount(text: &str) -> Vec<u8> {
    let mut result = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let value = ((bytes[i + 1] - b'0') as u16) * 64
                + ((bytes[i + 2] - b'0') as u16) * 8
                + (bytes[i + 3] - b'0') as u16;
            if value <= 255 {
                result.push(value as u8);
                i += 4;
                continue;
            }
        }
        result.push(bytes[i]);
        i += 1;
    }
    result
}

/// Exclude plaintext vault paths from persistent previews, recents and folder state.
/// Canonicalization also covers links into a vault; never resolve a network path here.
pub fn is_private_path(path: &Path) -> bool {
    let roots = [
        dirs::runtime().join("valkyrie/vaults"),
        dirs::runtime().join("valkyrie/gallery-vault"),
    ];
    if roots.iter().any(|root| path.starts_with(root)) {
        return true;
    }
    if !roots.iter().any(|root| root.exists()) {
        return false;
    }
    if crate::remote::is_remote(path) {
        return false;
    }
    path.canonicalize()
        .is_ok_and(|p| roots.iter().any(|root| p.starts_with(root)))
}

/// The validated vault ID that `path` is in (or is), by its place alone.
pub fn id_of(path: &Path) -> Option<String> {
    let root = dirs::runtime().join("valkyrie/vaults");
    let id = path.strip_prefix(&root).ok()?.components().next()?;
    let id = id.as_os_str().to_str()?;
    validate_id(id).ok()?;
    Some(id.to_string())
}

/// The vault folder that `path` is in (or is), by its place alone.
pub fn root_of(path: &Path) -> Option<PathBuf> {
    let id = id_of(path)?;
    Some(dirs::runtime().join("valkyrie/vaults").join(id))
}

/// The name the user gave a vault, when `path` is the folder it opens in.
pub fn name_of_root(path: &Path) -> Option<String> {
    if root_of(path)? != path {
        return None;
    }
    let id = path.file_name()?.to_str()?;
    read_name(&dirs::data().join("valkyrie/vaults").join(id).join("vault.json"))
}

/// Reject stale paths before file operations, including destinations that no longer exist.
pub fn require_unlocked(path: &Path) -> Result<(), String> {
    let root = dirs::runtime().join("valkyrie/vaults");
    if !path.starts_with(&root) && (!root.exists() || crate::remote::is_remote(path)) {
        return Ok(());
    }
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let candidate = if path.starts_with(&root) {
        path
    } else {
        &canonical
    };
    let Ok(relative) = candidate.strip_prefix(&root) else {
        return Ok(());
    };
    if relative
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(tr("Invalid vault path."));
    }
    let id = relative
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .unwrap_or_default();
    validate_id(id)?;
    if mount_state(&root.join(id), id)? {
        Ok(())
    } else {
        Err(tr("This vault is locked. Unlock it from Vaults first."))
    }
}

/// Hold a shared inter-process operation lock during a transfer. A second Files
/// window cannot unmount a vault between individual items of the transfer.
pub fn hold_for_transfer(
    sources: &[PathBuf],
    target: &Path,
) -> Result<Option<OperationGuard>, String> {
    let paths = sources
        .iter()
        .map(PathBuf::as_path)
        .chain(std::iter::once(target));
    let root = dirs::runtime().join("valkyrie/vaults");
    let managed = |path: &Path| {
        path.starts_with(&root)
            || (root.exists()
                && is_private_path(path)
                && path.canonicalize().is_ok_and(|p| p.starts_with(&root)))
    };
    if !paths.clone().any(managed) {
        return Ok(None);
    }
    let store = Store::user()?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(store.runtime.join("operations.lock"))
        .map_err(|e| e.to_string())?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } != 0 {
        return Err(tr(
            "A vault is being locked or unlocked. Try the transfer again when it finishes.",
        ));
    }
    let guard = OperationGuard(file);
    for path in paths {
        require_unlocked(path)?;
    }
    if managed(target) {
        let resolved = target.canonicalize().map_err(|e| e.to_string())?;
        let relative = resolved.strip_prefix(&root).map_err(|e| e.to_string())?;
        let id = relative
            .components()
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .unwrap_or_default();
        let cipher = store
            .vault(id)?
            .cipher
            .canonicalize()
            .map_err(|e| e.to_string())?;
        for source in sources {
            reject_backing_store_copy(source, &cipher)?;
        }
    }
    Ok(Some(guard))
}

fn reject_backing_store_copy(source: &Path, cipher: &Path) -> Result<(), String> {
    // Copying Home into a runtime-mounted vault would otherwise recursively copy
    // the vault's growing ciphertext back into itself. Symlinks are not traversed.
    let meta = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    let source = source.canonicalize().map_err(|e| e.to_string())?;
    if source.starts_with(cipher) || (meta.is_dir() && cipher.starts_with(&source)) {
        return Err(tr("A vault's encrypted storage, or a folder containing it, cannot be copied or moved into that vault. Choose individual files or folders instead."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_paths_and_multiline_passwords() {
        for id in ["../escape", "/tmp", "", "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"] {
            assert!(validate_id(id).is_err());
        }
        assert!(validate_id("0123456789abcdef0123456789abcdef").is_ok());
        for name in ["", "a/b", "a\\b", "a\nb"] {
            assert!(validate_name(name).is_err());
        }
        assert!(validate_name("Personal documents 🔒").is_ok());
        for text in ["", "password\nsecond", "password\r", "password\0"] {
            assert!(Secret::new(text.into()).validate(false).is_err());
        }
        assert!(Secret::new("short".into()).validate(true).is_err());
        assert!(Secret::new("a long passphrase".into())
            .validate(true)
            .is_ok());
    }

    #[test]
    fn mount_identity_and_escaped_paths_are_checked() {
        let path = Path::new("/run/user/1000/a b\\c");
        let line =
            "1 2 0:3 / /run/user/1000/a\\040b\\134c rw - fuse.gocryptfs valkyrie-vault-abc rw";
        assert_eq!(parse_mount_state(line, path, "abc"), Ok(true));
        assert!(parse_mount_state(line, path, "other").is_err());
        assert!(parse_mount_state(&line.replace("fuse.gocryptfs", "tmpfs"), path, "abc").is_err());
        assert_eq!(
            parse_mount_state(line, Path::new("/somewhere/else"), "abc"),
            Ok(false)
        );
    }

    #[test]
    fn private_directory_rejects_links_and_shared_permissions() {
        let root =
            std::env::temp_dir().join(format!("valkyrie-vault-path-test-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        private_directory(&root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        assert!(private_directory(&root.join("link")).is_err());
        fs::set_permissions(root.join("real"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_directory(&root.join("real")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn locked_vault_paths_cannot_be_cached_trashed_or_transferred() {
        let path =
            dirs::runtime().join("valkyrie/vaults/ffffffffffffffffffffffffffffffff/private.mp4");
        assert!(is_private_path(&path));
        assert!(require_unlocked(&path).is_err());
        assert!(crate::thumbnails::cached(&path, None).is_none());
        assert!(crate::thumbnails::make_video(&path, Duration::from_secs(1)).is_err());
        assert!(crate::fileops::trash_recorded(std::slice::from_ref(&path)).is_err());
        assert!(hold_for_transfer(&[], path.parent().unwrap()).is_err());
    }

    #[test]
    fn a_damaged_record_hides_no_vaults() {
        let root =
            std::env::temp_dir().join(format!("valkyrie-vault-record-test-{}", std::process::id()));
        let store = Store {
            data: root.join("data/valkyrie/vaults"),
            runtime: root.join("runtime/valkyrie/vaults"),
        };
        drop(store.prepare().unwrap());
        for (c, record) in [("a", Some(r#"{"name":"Good"}"#)), ("b", Some("{broken")), ("c", None)] {
            let folder = store.data.join(c.repeat(32));
            private_directory(&folder).unwrap();
            if let Some(record) = record {
                fs::write(folder.join("vault.json"), record).unwrap();
            }
        }
        let names: Vec<_> = store.list().unwrap().into_iter().map(|v| v.name).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Good".to_string()));
        assert!(names.iter().any(|n| n.ends_with("bbbbbbbb")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn operations_are_exclusive_across_store_instances() {
        let root =
            std::env::temp_dir().join(format!("valkyrie-vault-lock-test-{}", std::process::id()));
        let store = Store {
            data: root.join("data/valkyrie/vaults"),
            runtime: root.join("runtime/valkyrie/vaults"),
        };
        let first = store.prepare().unwrap();
        let other = Store {
            data: store.data.clone(),
            runtime: store.runtime.clone(),
        };
        assert!(other.prepare().is_err());
        drop(first);
        let shared = File::open(store.runtime.join("operations.lock")).unwrap();
        assert_eq!(
            unsafe { libc::flock(shared.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
            0
        );
        assert!(other.prepare().is_err());
        drop(OperationGuard(shared));
        drop(other.prepare().unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    /// Requires gocryptfs but not FUSE: verifies a real encrypted configuration, no
    /// plaintext passphrase, duplicate-name refusal and private store permissions.
    #[test]
    #[ignore = "integration test; requires the gocryptfs executable"]
    fn creates_real_gocryptfs_vault() {
        let root =
            std::env::temp_dir().join(format!("valkyrie-vault-create-test-{}", std::process::id()));
        let store = Store {
            data: root.join("data/valkyrie/vaults"),
            runtime: root.join("runtime/valkyrie/vaults"),
        };
        let password = "disposable integration passphrase";
        let vault = store
            .create("Test documents", Secret::new(password.into()))
            .unwrap();
        assert!(vault.initialized);
        assert!(!vault.unlocked);
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store
            .create("Test documents", Secret::new(password.into()))
            .is_err());
        let config = fs::read_to_string(vault.cipher.join("gocryptfs.conf")).unwrap();
        assert!(config.contains("EncryptedKey"));
        assert!(!config.contains(password));
        assert!(reject_backing_store_copy(&root, &vault.cipher).is_err());
        assert!(reject_backing_store_copy(&vault.cipher, &vault.cipher).is_err());
        assert!(
            reject_backing_store_copy(&vault.cipher.join("gocryptfs.conf"), &vault.cipher).is_err()
        );
        // Authenticate the real config without FUSE. All helper output, including the
        // disposable recovery key from xray, goes to /dev/null in run().
        assert!(run(
            Command::new("gocryptfs-xray")
                .arg("-dumpmasterkey")
                .arg(vault.cipher.join("gocryptfs.conf")),
            Some(&Secret::new(password.into()))
        )
        .is_ok());
        assert!(run(
            Command::new("gocryptfs-xray")
                .arg("-dumpmasterkey")
                .arg(vault.cipher.join("gocryptfs.conf")),
            Some(&Secret::new("wrong disposable passphrase".into()))
        )
        .is_err());
        assert_eq!(fs::metadata(&store.data).unwrap().mode() & 0o777, 0o700);
        fs::remove_dir_all(root).unwrap();
    }

    /// Run in a child with an isolated HOME/XDG environment so no other parallel
    /// test sees changed environment variables or the user's actual vaults.
    #[test]
    #[ignore = "integration test; requires gocryptfs and access to /dev/fuse"]
    fn mounts_moves_and_locks_real_vault() {
        const MARKER: &str = "VALKYRIE_VAULT_LIFECYCLE_TEST";
        if std::env::var_os(MARKER).is_none() {
            assert!(
                Path::new("/dev/fuse").exists(),
                "this test needs /dev/fuse outside the sandbox"
            );
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "valkyrie-vault-lifecycle-{}-{nonce}",
                std::process::id()
            ));
            for name in ["home", "data", "config", "cache", "state", "runtime"] {
                private_directory(&root.join(name)).unwrap();
            }
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "vaults::tests::mounts_moves_and_locks_real_vault",
                    "--ignored",
                    "--nocapture",
                ])
                .env(MARKER, "1")
                .env("HOME", root.join("home"))
                .env("XDG_DATA_HOME", root.join("data"))
                .env("XDG_CONFIG_HOME", root.join("config"))
                .env("XDG_CACHE_HOME", root.join("cache"))
                .env("XDG_STATE_HOME", root.join("state"))
                .env("XDG_RUNTIME_DIR", root.join("runtime"))
                .output()
                .unwrap();
            // Cleanup also runs after a failed child test. Never remove backing
            // data until every disposable mount is confirmed unmounted.
            let store = Store {
                data: root.join("data/valkyrie/vaults"),
                runtime: root.join("runtime/valkyrie/vaults"),
            };
            for vault in store.list().unwrap() {
                store.lock(&vault.id).unwrap();
                if vault.mount.exists() {
                    fs::set_permissions(&vault.mount, fs::Permissions::from_mode(0o700)).unwrap();
                }
            }
            fs::remove_dir_all(root).unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let store = Store::user().unwrap();
        let password = "temporary lifecycle test passphrase";
        let vault = store
            .create("Disposable documents", Secret::new(password.into()))
            .unwrap();
        assert!(store
            .unlock(&vault.id, Secret::new("wrong disposable passphrase".into()))
            .is_err());
        assert!(!store.list().unwrap()[0].unlocked);
        let mount = store
            .unlock(&vault.id, Secret::new(password.into()))
            .unwrap();
        assert!(store.list().unwrap()[0].unlocked);
        assert_eq!(crate::files::file_name(&mount), "Disposable documents");
        assert_eq!(root_of(&mount.join("a/b")).as_deref(), Some(mount.as_path()));
        assert_eq!(name_of_root(&mount.join("a")), None);

        let source = dirs::home().join("Documents");
        fs::create_dir_all(source.join("nested")).unwrap();
        let contents = b"Disposable vault content: full mount/lock/restore round trip.";
        fs::write(source.join("nested/private.txt"), contents).unwrap();
        let report = crate::fileops::transfer_all_cancellable_with_policy(
            std::slice::from_ref(&source),
            &mount,
            true,
            crate::fileops::ConflictPolicy::KeepBoth,
            &std::sync::atomic::AtomicBool::new(false),
            |_| {},
        );
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(!source.exists());
        let private = mount.join("Documents/nested/private.txt");
        assert_eq!(fs::read(&private).unwrap(), contents);
        assert!(hold_for_transfer(std::slice::from_ref(&store.data), &mount).is_err());

        // An in-progress transfer in another Files window prevents locking.
        let transfer = hold_for_transfer(&[], &mount).unwrap();
        assert!(store.lock(&vault.id).is_err());
        drop(transfer);
        // An external application's open file also prevents a normal unmount.
        let opened = File::open(&private).unwrap();
        assert!(store.lock(&vault.id).is_err());
        assert!(store.list().unwrap()[0].unlocked);
        drop(opened);
        store.lock(&vault.id).unwrap();
        assert!(!store.list().unwrap()[0].unlocked);
        assert!(fs::read(&private).is_err());
        assert!(require_unlocked(&private).is_err());
        assert!(crate::fileops::new_file(&mount, "must-not-be-plaintext.txt").is_err());

        fn check_cipher(path: &Path, plaintext: &[u8]) {
            for entry in fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                assert_ne!(entry.file_name(), "private.txt");
                if entry.file_type().unwrap().is_dir() {
                    check_cipher(&entry.path(), plaintext);
                } else {
                    assert!(!fs::read(entry.path())
                        .unwrap()
                        .windows(plaintext.len())
                        .any(|bytes| bytes == plaintext));
                }
            }
        }
        check_cipher(&vault.cipher, contents);
        store
            .unlock(&vault.id, Secret::new(password.into()))
            .unwrap();
        assert_eq!(fs::read(&private).unwrap(), contents);
        store.lock(&vault.id).unwrap();
    }
}
