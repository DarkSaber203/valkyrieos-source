//! Network places for Files without gvfs. sftp:// is opened with sshfs, which is OpenSSH
//! underneath: it follows ~/.ssh/config, the ssh agent and known_hosts as `ssh` does. Before
//! the first connection to a computer, Files shows its key's fingerprint and asks whether to
//! trust it; a password, when one is needed, is asked by Files and handed to sshfs on its input,
//! never on a command line. Everything else (smb://, ftp://, dav://, nfs://) goes through KDE's
//! kio-fuse, which asks for passwords itself (KDE's password dialog, kept in KWallet). Machines
//! nearby are found with avahi-browse.
//!
//! Why not kio-fuse for sftp too: it has no window to ask "trust this computer?" in, so a first
//! connection is always refused, and the libssh it uses (0.12) reads a known_hosts file holding
//! one of OpenSSH 10's ssh-mldsa44-ed25519 keys as if every computer were unknown.

use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const SERVICE: &str = "org.kde.KIOFuse";
const PATH: &str = "/org/kde/KIOFuse";
const VFS: &str = "org.kde.KIOFuse.VFS";

/// Why a place did not open, and what Files can do about it.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The computer has not been seen before: ask whether to trust it, showing `fingerprints`;
    /// `trust(keys)` then remembers it.
    Unknown { fingerprints: Vec<String>, keys: Vec<String> },
    /// A password is needed; `wrong` when one was given and refused.
    Password { wrong: bool },
    /// The person canceled the connection attempt.
    Cancelled,
    Failed(String),
}

fn explain(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, _, _) if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" => {
            "kio-fuse is not installed, which Files needs to open network places.".into()
        }
        zbus::Error::MethodError(_, Some(text), _) => text,
        other => other.to_string(),
    }
}

/// Open an address as a folder; returns the folder. Waits while kio-fuse asks for a password.
/// `password` is for sftp, after `Problem::Password`.
pub fn mount(address: &str, password: Option<&str>) -> Result<PathBuf, Problem> {
    mount_cancellable(address, password, &AtomicBool::new(false))
}

/// Open an address while checking cancellation during SFTP subprocesses.
/// KIO-Fuse calls are bounded by a 15 second D-Bus timeout; they cannot be interrupted.
pub fn mount_cancellable(address: &str, password: Option<&str>, cancel: &AtomicBool) -> Result<PathBuf, Problem> {
    if cancel.load(Ordering::Relaxed) { return Err(Problem::Cancelled); }
    if let Some(ssh) = Ssh::parse(address) {
        return ssh.mount(password, cancel);
    }
    let bus = zbus::blocking::connection::Builder::session()
        .map_err(|e| Problem::Failed(explain(e)))?
        .method_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| Problem::Failed(explain(e)))?;
    let reply = bus
        .call_method(Some(SERVICE), PATH, Some(VFS), "mountUrl", &(address,))
        .map_err(|e| Problem::Failed(explain(e)))?;
    let path: String = reply.body().deserialize().map_err(|e| Problem::Failed(explain(e)))?;
    if cancel.load(Ordering::Relaxed) { return Err(Problem::Cancelled); }
    Ok(PathBuf::from(path))
}

fn wait_cancellable(mut child: Child, cancel: &AtomicBool) -> Result<Output, Problem> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait_with_output();
            return Err(Problem::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map_err(|e| Problem::Failed(e.to_string())),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(Problem::Failed(e.to_string())),
        }
    }
}

/// An sftp:// address taken apart. `sftp://me@pi:2222/` is the home folder on pi;
/// `sftp://pi/etc` is /etc there.
#[derive(Debug, PartialEq)]
struct Ssh {
    user: Option<String>,
    host: String,
    port: Option<u16>,
    path: String,
}

impl Ssh {
    fn parse(address: &str) -> Option<Self> {
        let rest = address.strip_prefix("sftp://")?;
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, host_port) = match authority.rsplit_once('@') {
            Some((user, host)) => (Some(user.split(':').next().unwrap_or_default().to_string()), host),
            None => (None, authority),
        };
        let (host, port) = if let Some(inner) = host_port.strip_prefix('[') {
            let (host, after) = inner.split_once(']')?;
            (host.to_string(), after.strip_prefix(':').and_then(|p| p.parse().ok()))
        } else {
            match host_port.rsplit_once(':') {
                Some((host, port)) => (host.to_string(), Some(port.parse().ok()?)),
                None => (host_port.to_string(), None),
            }
        };
        // A name starting with "-" would reach ssh and sshfs as an option (-oProxyCommand=...).
        if host.is_empty() || host.starts_with('-') || user.as_ref().is_some_and(|u| u.starts_with('-')) {
            return None;
        }
        let path = path.trim_end_matches('/');
        let path = if path.is_empty() { String::new() } else { format!("/{path}") };
        Some(Self { user: user.filter(|u| !u.is_empty()), host, port: port.filter(|p| *p != 22), path })
    }

    /// user@host[:port], as the folder is named and the address written.
    fn label(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let host = match self.port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        };
        match &self.user {
            Some(user) => format!("{user}@{host}"),
            None => host,
        }
    }

    fn folder(&self) -> PathBuf {
        let name = format!("{}{}", self.label(), self.path.replace('/', "_"));
        crate::dirs::runtime().join("valkyrie-remote").join("sftp").join(name)
    }

    /// What OpenSSH will really connect to, after ~/.ssh/config: (host, port).
    fn resolved(&self) -> (String, u16) {
        let mut host = self.host.clone();
        let mut port = self.port.unwrap_or(22);
        let mut command = Command::new("ssh");
        command.arg("-G");
        if let Some(port) = self.port {
            command.args(["-p", &port.to_string()]);
        }
        if let Ok(output) = command.arg(&self.host).stderr(Stdio::null()).output() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                match line.split_once(' ') {
                    Some(("hostname", value)) => host = value.to_string(),
                    Some(("port", value)) => port = value.parse().unwrap_or(port),
                    _ => {}
                }
            }
        }
        (host, port)
    }

    fn known(&self) -> bool {
        let (host, port) = self.resolved();
        let name = if port == 22 { host } else { format!("[{host}]:{port}") };
        let files = [crate::dirs::home().join(".ssh/known_hosts"), PathBuf::from("/etc/ssh/ssh_known_hosts")];
        files.iter().filter(|f| f.exists()).any(|file| {
            Command::new("ssh-keygen")
                .arg("-F")
                .arg(&name)
                .arg("-f")
                .arg(file)
                .stderr(Stdio::null())
                .output()
                .is_ok_and(|o| o.status.success() && !o.stdout.is_empty())
        })
    }

    /// The computer's keys, for the question whether to trust it.
    fn scan(&self, cancel: &AtomicBool) -> Result<Vec<String>, Problem> {
        let (host, port) = self.resolved();
        let output = Command::new("ssh-keyscan")
            .args(["-T", "8", "-p", &port.to_string()])
            .arg(&host)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| Problem::Failed(format!("ssh-keyscan: {e}")))?;
        let output = wait_cancellable(output, cancel)?;
        let keys: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(str::to_string)
            .collect();
        if keys.is_empty() {
            return Err(Problem::Failed(format!("{host} did not answer on port {port}.")));
        }
        Ok(keys)
    }

    fn mount(&self, password: Option<&str>, cancel: &AtomicBool) -> Result<PathBuf, Problem> {
        if cancel.load(Ordering::Relaxed) { return Err(Problem::Cancelled); }
        let folder = self.folder();
        if mounts().iter().any(|m| m.point == folder) {
            return Ok(folder);
        }
        if !self.known() {
            let keys = self.scan(cancel)?;
            return Err(Problem::Unknown { fingerprints: fingerprints(&keys), keys });
        }
        // sshfs throws away what ssh says when it fails, so ssh is asked first whether keys (or
        // the agent) are enough; its own words say what is wrong when it cannot get in at all.
        if password.is_none() {
            self.try_keys(cancel)?;
        }
        if cancel.load(Ordering::Relaxed) { return Err(Problem::Cancelled); }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .map_err(|e| Problem::Failed(format!("{}: {e}", folder.display())))?;
        let mut command = Command::new("sshfs");
        command
            .arg(format!("{}:{}", self.label_without_port(), self.path))
            .arg(&folder)
            .args(["-o", "reconnect,ServerAliveInterval=15,ServerAliveCountMax=3,ConnectTimeout=10"])
            .args(["-o", "StrictHostKeyChecking=yes,idmap=user"])
            .env("SSH_ASKPASS_REQUIRE", "never")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(port) = self.port {
            command.args(["-p", &port.to_string()]);
        }
        if password.is_some() {
            command.args(["-o", "password_stdin,PubkeyAuthentication=no,NumberOfPasswordPrompts=1"]);
        } else {
            command.args(["-o", "BatchMode=yes"]);
        }
        let mut child = command.spawn().map_err(|e| {
            let _ = fs::remove_dir(&folder);
            Problem::Failed(if e.kind() == std::io::ErrorKind::NotFound {
                "sshfs is not installed, which Files needs to open sftp:// places.".into()
            } else {
                format!("sshfs: {e}")
            })
        })?;
        if let (Some(password), Some(mut input)) = (password, child.stdin.take()) {
            let _ = writeln!(input, "{password}");
        }
        // sshfs goes into the background once the folder is open; this waits for that.
        let output = match wait_cancellable(child, cancel) {
            Ok(output) => output,
            Err(Problem::Cancelled) => {
                let _ = Command::new("fusermount3").arg("-u").arg(&folder).output();
                let _ = fs::remove_dir(&folder);
                return Err(Problem::Cancelled);
            }
            Err(error) => { let _ = fs::remove_dir(&folder); return Err(error); }
        };
        if output.status.success() {
            return Ok(folder);
        }
        let _ = fs::remove_dir(&folder);
        let error = String::from_utf8_lossy(&output.stderr);
        // ssh got in a moment ago without one, so what failed now is the password.
        Err(if password.is_some() || error.contains("Permission denied") {
            Problem::Password { wrong: password.is_some() }
        } else {
            Problem::Failed(error.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("sshfs failed").to_string())
        })
    }

    /// Log in with keys only, asking for nothing, and start sftp the way sshfs will.
    fn try_keys(&self, cancel: &AtomicBool) -> Result<(), Problem> {
        let mut command = Command::new("ssh");
        command.args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=10"]);
        if let Some(port) = self.port {
            command.args(["-p", &port.to_string()]);
        }
        let child = command
            .args(["-s", "--"])
            .arg(self.label_without_port())
            .arg("sftp")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Problem::Failed(format!("ssh: {e}")))?;
        let output = wait_cancellable(child, cancel)?;
        if output.status.success() {
            return Ok(());
        }
        let error = String::from_utf8_lossy(&output.stderr);
        Err(if error.contains("Permission denied") {
            Problem::Password { wrong: false }
        } else if error.contains("Host key verification failed") || error.contains("HOST IDENTIFICATION HAS CHANGED") {
            Problem::Failed(
                "This computer's key is not the one remembered for it. It may have been set up again, \
                 or something may be pretending to be it. Ask whoever looks after it; ssh in a terminal \
                 explains more."
                    .into(),
            )
        } else {
            let line = error.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("**")).last();
            Problem::Failed(line.unwrap_or("ssh could not connect").to_string())
        })
    }

    /// For sshfs, which takes the port as -p.
    fn label_without_port(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        match &self.user {
            Some(user) => format!("{user}@{host}"),
            None => host,
        }
    }
}

/// "ED25519 SHA256:..." for each key.
fn fingerprints(keys: &[String]) -> Vec<String> {
    let Ok(mut child) = Command::new("ssh-keygen")
        .args(["-l", "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(keys.join("\n").as_bytes());
    }
    let output = child.wait_with_output().map(|o| o.stdout).unwrap_or_default();
    // "256 SHA256:abc host (ED25519)"
    String::from_utf8_lossy(&output)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let print = words.nth(1)?;
            let kind = line.rsplit_once('(')?.1.trim_end_matches(')');
            Some(format!("{kind} {print}"))
        })
        .collect()
}

/// Remember a computer's keys (after the person said to trust it).
pub fn trust(keys: &[String]) -> Result<(), String> {
    let folder = crate::dirs::home().join(".ssh");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(folder.join("known_hosts"))
        .map_err(|e| e.to_string())?;
    for key in keys.iter().filter(|k| !k.contains('\n')) {
        writeln!(file, "{key}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Close an sftp place opened with sshfs. kio-fuse places close when kio-fuse stops.
pub fn disconnect(address: &str) -> Result<(), String> {
    let Some(ssh) = Ssh::parse(address) else { return Ok(()) };
    let folder = ssh.folder();
    let output = Command::new("fusermount3").arg("-u").arg(&folder).output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.contains("busy") {
            "Something still has a file open there. Close it and try again.".into()
        } else {
            error
        });
    }
    let _ = fs::remove_dir(&folder);
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Kind {
    Kio,
    Sshfs,
}

struct Mount {
    point: PathBuf,
    kind: Kind,
    /// For sshfs: user@host:path.
    source: String,
}

fn unescape_mount(text: &str) -> String {
    text.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\")
}

/// kio-fuse's and sshfs's folders, from /proc/self/mounts.
fn mounts() -> Vec<Mount> {
    let ours = crate::dirs::runtime().join("valkyrie-remote");
    fs::read_to_string("/proc/self/mounts")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (device, point, kind) = (fields.next()?, fields.next()?, fields.next()?);
            let point = PathBuf::from(unescape_mount(point));
            let kind = if device == "kio-fuse" || kind.contains("kio-fuse") {
                Kind::Kio
            } else if kind == "fuse.sshfs" && point.starts_with(&ours) {
                Kind::Sshfs
            } else {
                return None;
            };
            Some(Mount { point, kind, source: unescape_mount(device) })
        })
        .collect()
}

/// The open places: (address, folder), one per computer (per folder, for sftp).
pub fn connected() -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    for mount in mounts() {
        match mount.kind {
            Kind::Sshfs => {
                let Some(name) = mount.point.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
                let path = mount.source.split_once(':').map_or("", |(_, p)| p).trim_start_matches('/');
                // The folder's name keeps the port, which the mount's source does not.
                let label = name.split('_').next().unwrap_or(&name);
                found.push((format!("sftp://{label}/{path}"), mount.point));
            }
            Kind::Kio => {
                for scheme in fs::read_dir(&mount.point).into_iter().flatten().flatten() {
                    for host in fs::read_dir(scheme.path()).into_iter().flatten().flatten() {
                        let address =
                            format!("{}://{}/", scheme.file_name().to_string_lossy(), host.file_name().to_string_lossy());
                        found.push((address, host.path()));
                    }
                }
            }
        }
    }
    found
}

/// The network place a folder is in: (its address, the folder it starts at).
pub fn place_of(path: &Path) -> Option<(String, PathBuf)> {
    connected().into_iter().filter(|(_, top)| path.starts_with(top)).max_by_key(|(_, top)| top.as_os_str().len())
}

/// Whether a folder is on another computer, where reading is slow: one opened by Files, or on
/// any network file system mounted some other way (a NAS in /etc/fstab, sshfs or rclone run in
/// a terminal).
pub fn is_remote(path: &Path) -> bool {
    mounts().iter().any(|m| path.starts_with(&m.point))
        || on_network_file_system(&fs::read_to_string("/proc/self/mounts").unwrap_or_default(), path)
}

/// Snapshot network mount points once before a folder walk. Reading the mount
/// table per directory would dominate a recursive search of a large home folder.
pub fn network_roots() -> Vec<PathBuf> {
    fs::read_to_string("/proc/self/mounts").unwrap_or_default().lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let point = fields.nth(1)?;
        network_kind(fields.next()?).then(|| PathBuf::from(unescape_mount(point)))
    }).collect()
}

/// File systems whose files live on another computer.
fn network_kind(kind: &str) -> bool {
    matches!(kind, "cifs" | "smb3" | "smbfs" | "nfs" | "nfs4" | "9p" | "afs" | "ceph" | "davfs" | "ncpfs")
        || ["fuse.sshfs", "fuse.rclone", "fuse.kio-fuse", "fuse.gvfsd-fuse", "fuse.davfs", "fuse.s3fs"].contains(&kind)
}

/// Whether `path` is on a network file system, by the mount (in /proc/self/mounts' words) that
/// holds it: the one with the longest mount point that `path` starts with.
fn on_network_file_system(mounts: &str, path: &Path) -> bool {
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (_, point, kind) = (fields.next()?, fields.next()?, fields.next()?);
            let point = PathBuf::from(unescape_mount(point));
            path.starts_with(&point).then(|| (point.as_os_str().len(), network_kind(kind)))
        })
        .max_by_key(|(length, _)| *length)
        .is_some_and(|(_, network)| network)
}

/// Something offered on the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// "Windows share", "SSH"...
    pub kind: &'static str,
    pub address: String,
}

/// Lines from `avahi-browse -ptr`: `=;eth0;IPv4;Name;_smb._tcp;local;host.local;192.168.1.2;445;...`
pub fn parse_avahi(output: &str) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for line in output.lines().filter(|l| l.starts_with('=')) {
        let fields: Vec<&str> = line.split(';').collect();
        let [_, _, _, name, service, _, host, _, port, ..] = fields.as_slice() else { continue };
        let (kind, scheme, usual) = match *service {
            "_smb._tcp" => ("Windows share", "smb", "445"),
            "_sftp-ssh._tcp" | "_ssh._tcp" => ("SSH", "sftp", "22"),
            "_webdav._tcp" => ("WebDAV", "dav", "80"),
            "_webdavs._tcp" => ("WebDAV", "davs", "443"),
            "_ftp._tcp" => ("FTP", "ftp", "21"),
            "_nfs._tcp" => ("NFS", "nfs", "2049"),
            _ => continue,
        };
        let host = if *port == usual || port.is_empty() { host.to_string() } else { format!("{host}:{port}") };
        let address = format!("{scheme}://{host}/");
        // avahi escapes some characters in names as \DDD.
        let name = unescape_avahi(name);
        if !found.iter().any(|f| f.address == address) {
            found.push(Found { name, kind, address });
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.kind.cmp(b.kind)));
    found
}

fn unescape_avahi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let digits = bytes.get(i + 1..i + 4).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| d.parse::<u8>().ok());
        match (bytes[i], digits) {
            (b'\\', Some(value)) => {
                out.push(value);
                i += 4;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Look for shares and servers nearby. Takes a few seconds.
pub fn nearby() -> Result<Vec<Found>, String> {
    let output = Command::new("timeout")
        .args(["6", "avahi-browse", "--all", "--parsable", "--resolve", "--terminate"])
        .output()
        .map_err(|e| format!("avahi-browse: {e}"))?;
    if !output.status.success() && output.stdout.is_empty() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if error.is_empty() { "the network could not be searched".into() } else { error });
    }
    Ok(parse_avahi(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canceled_child_is_stopped() {
        let cancel = AtomicBool::new(true);
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(matches!(wait_cancellable(child, &cancel), Err(Problem::Cancelled)));
    }

    #[test]
    fn network_file_systems_count_as_remote() {
        let mounts = "/dev/nvme0n1p2 / btrfs rw 0 0\n\
                      //nas/Movies /mnt/Nas/Movies cifs rw 0 0\n\
                      me@box:big /tmp/mnt fuse.sshfs rw 0 0\n\
                      /dev/sdb1 /mnt/Nas/Movies/usb ext4 rw 0 0\n\
                      server:/srv /mnt/My\\040Share nfs4 rw 0 0\n";
        let remote = |p: &str| on_network_file_system(mounts, Path::new(p));
        assert!(remote("/mnt/Nas/Movies/Show/ep4.mkv"));
        assert!(remote("/tmp/mnt/photo1.jpg"));
        assert!(remote("/mnt/My Share/a"));
        // A local disk mounted inside a share is local again; the root is local.
        assert!(!remote("/mnt/Nas/Movies/usb/file"));
        assert!(!remote("/home/me"));
    }

    #[test]
    fn sftp_addresses() {
        let me = Ssh::parse("sftp://me@pi:2222/").unwrap();
        assert_eq!(me, Ssh { user: Some("me".into()), host: "pi".into(), port: Some(2222), path: String::new() });
        assert_eq!(me.label(), "me@pi:2222");
        assert_eq!(me.label_without_port(), "me@pi");
        assert!(me.folder().ends_with("valkyrie-remote/sftp/me@pi:2222"));
        let etc = Ssh::parse("sftp://nas:22/etc/").unwrap();
        assert_eq!((etc.port, etc.path.as_str(), etc.label()), (None, "/etc", "nas".to_string()));
        assert!(etc.folder().ends_with("sftp/nas_etc"));
        let six = Ssh::parse("sftp://[fe80::1]:2200/").unwrap();
        assert_eq!((six.host.as_str(), six.label()), ("fe80::1", "[fe80::1]:2200".to_string()));
        assert_eq!(Ssh::parse("sftp:///"), None);
        assert_eq!(Ssh::parse("smb://nas/"), None);
        assert_eq!(Ssh::parse("sftp://pi:x/"), None);
        assert_eq!(Ssh::parse("sftp://-oProxyCommand=x/"), None);
        assert_eq!(Ssh::parse("sftp://-oProxyCommand=x@pi/"), None);
    }

    #[test]
    fn avahi_answers() {
        let text = "+;eth0;IPv4;nas;_smb._tcp;local\n\
            =;eth0;IPv4;nas;_smb._tcp;local;nas.local;192.168.1.2;445;\n\
            =;eth0;IPv6;nas;_smb._tcp;local;nas.local;fe80::1;445;\n\
            =;eth0;IPv4;My\\032Pi;_sftp-ssh._tcp;local;pi.local;192.168.1.3;2222;\n\
            =;eth0;IPv4;printer;_ipp._tcp;local;printer.local;192.168.1.4;631;\n";
        let found = parse_avahi(text);
        assert_eq!(
            found,
            [
                Found { name: "My Pi".into(), kind: "SSH", address: "sftp://pi.local:2222/".into() },
                Found { name: "nas".into(), kind: "Windows share", address: "smb://nas.local/".into() },
            ]
        );
    }
}
