//! Looks after the signed boot files, the Secure Boot key and the TPM unlock. Runs as root: from
//! the installer, pacman and mkinitcpio hooks, a service at start, and the wizard through pkexec.
//!
//!     valkyrie-boot setup            make the key, the signed image and the boot entry
//!     valkyrie-boot install CHOICE   the installer's last step: record the choice, then setup
//!     valkyrie-boot detect           Secure Boot, TPM and Windows, as JSON (changes nothing)
//!     valkyrie-boot new-recovery-key make up a recovery key and print it (changes nothing)
//!     valkyrie-boot add-recovery-key DISK   ("system": the disk in use) passphrase and recovery key on stdin, one per line
//!     valkyrie-boot image K I UKI    mkinitcpio's post hook: sign UKI and put it in place
//!     valkyrie-boot keep-modules     before a kernel update: keep the running kernel's modules
//!     valkyrie-boot after-update     after it: boot loader, new kernels, kept modules
//!     valkyrie-boot refresh          write down what state everything is in
//!     valkyrie-boot request-key      ask shim to trust our key (one-time password on stdin)
//!     valkyrie-boot enroll-keys      Setup Mode only: our keys and Microsoft's into the firmware
//!     valkyrie-boot bind-tpm         let the TPM open the disk (passphrase on stdin)
//!     valkyrie-boot unbind-tpm       stop that
//!
//! The boot chain is the same with Secure Boot off, on, and with the user's own firmware keys:
//! firmware -> shim (signed by Microsoft) -> systemd-boot (ours) -> one image holding kernel,
//! initramfs and command line (ours). The rule for every change: the files that started the
//! computer last stay usable until their replacement is written, signed and read back.

use std::{
    fs,
    io::{Read, Write},
    os::unix::{fs::{DirBuilderExt, MetadataExt, OpenOptionsExt}, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use valkyrie_core::bootsec::{self, Choice, Record, SecureBoot, State};

type Outcome<T = ()> = Result<T, String>;

const HOME: &str = "/var/lib/valkyrie/boot";
const KEY: &str = "/var/lib/valkyrie/boot/keys/valkyrieos.key";
const CERT: &str = "/var/lib/valkyrie/boot/keys/valkyrieos.pem";
const DER: &str = "/var/lib/valkyrie/boot/keys/valkyrieos.cer";
const DB_KEY: &str = "/var/lib/sbctl/keys/db/db.key";
const DB_CERT: &str = "/var/lib/sbctl/keys/db/db.pem";
const SHIM: &str = "/usr/share/shim-signed/shimx64.efi";
const MOK_MANAGER: &str = "/usr/share/shim-signed/mmx64.efi";
const LOADER: &str = "/usr/lib/systemd/boot/efi/systemd-bootx64.efi";
const CMDLINE: &str = "/etc/kernel/cmdline";
/// Space to leave on the boot partition after writing an image.
const SPARE: u64 = 16 << 20;

// Which measurements the TPM key is tied to (systemd-cryptenroll --tpm2-pcrs):
//
//  7   The Secure Boot state: on or off, the firmware's keys, and which certificate vouched for
//      each boot file, shim's included. Turning Secure Boot off, changing its keys or starting
//      through someone else's boot loader changes it, and the passphrase is asked for again.
//      Updates of our own signed files do not change it.
//  15  Must still be all zeros. The initramfs measures the disk's own key here the moment a disk
//      is opened (tpm2-measure-pcr below), so the key can be had once per start, by the initramfs,
//      before any other disk was opened. Without it, someone could swap in a disk of their own,
//      let our signed image start it, and ask the TPM for the real disk's key from there.
//
// Not used: 0 and 2 (firmware and option ROMs: a firmware update or another graphics card would
// ask for the passphrase, and no test on real machines says it is worth that), and 4, 8, 9, 11
// (boot loader, kernel, initramfs: every update would).
const TPM_PCRS: &str = "7+15:sha256=0000000000000000000000000000000000000000000000000000000000000000";
const SPLASH_OPTION: &str = "plymouth.ignore-serial-consoles";
const LUKS_OPTIONS: &str = "tpm2-device=auto,tpm2-measure-pcr=yes";

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let record = Record::load();
    let result = match words.as_slice() {
        ["setup"] => setup(),
        ["install", choice] => install(choice),
        ["detect"] => serde_json::to_string(&detect()).map_err(|e| e.to_string()).map(|j| println!("{j}")),
        ["new-recovery-key"] => new_recovery_key().map(|key| println!("{key}")),
        ["add-recovery-key", device] => add_recovery_key(device),
        ["refresh"] => refresh().map(|_| ()),
        // Systems whose boot files are not ours to touch: the hooks do nothing there.
        ["image" | "keep-modules" | "after-update", ..] if !record.managed => Ok(()),
        ["image", _, initramfs, uki] => promote(Path::new(uki), Path::new(initramfs)),
        // An ordinary initramfs, not one of our images.
        ["image", ..] => Ok(()),
        ["keep-modules"] => keep_modules(),
        ["after-update"] => after_update(),
        [_] if !record.managed => Err("ValkyrieOS does not look after this computer's boot files yet.".into()),
        ["request-key"] => request_key(),
        ["enroll-keys"] => enroll_keys(),
        ["bind-tpm"] => bind_tpm(),
        ["unbind-tpm"] => unbind_tpm(),
        _ => Err("usage: valkyrie-boot setup|refresh|request-key|enroll-keys|bind-tpm|unbind-tpm".into()),
    };
    if let Err(e) = result {
        eprintln!("valkyrie-boot: {e}");
        std::process::exit(1);
    }
}

// ---- Small tools

/// Run a program with a clean environment; its complaint is the error.
fn run(program: &str, args: &[&str]) -> Outcome<String> {
    feed(program, args, b"")
}

fn feed(program: &str, args: &[&str], input: &[u8]) -> Outcome<String> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        // A program that does not read its input closes the pipe: not a failure by itself.
        let _ = pipe.write_all(input);
    }
    let out = child.wait_with_output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("failed");
        Err(format!("{program}: {}", last.trim()))
    }
}

/// One line from stdin, without its line break. The caller's secrets travel only this way.
fn secret() -> Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    std::io::stdin().take(4097).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&b'\n') {
        return Err("expected one line on standard input".into());
    }
    Ok(bytes)
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn say<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Write next to the target, flush, read back, then rename over it. The FAT boot partition has
/// no journal: a half-written file must never carry the name the firmware looks for.
fn place(bytes: &[u8], target: &Path, mode: u32) -> Outcome {
    let folder = target.parent().ok_or("no folder")?;
    fs::create_dir_all(folder).map_err(say(folder))?;
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".new"); // not .efi or .conf: boot loaders do not list it
    let fresh = folder.join(name);
    let write = || -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&fresh)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if fs::read(&fresh)? != bytes {
            return Err(std::io::Error::other("the copy does not match"));
        }
        fs::rename(&fresh, target)?;
        fs::File::open(folder)?.sync_all()
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&fresh);
        format!("{}: {e}", target.display())
    })
}

/// The boot partition as the system mounts it.
fn esp() -> Outcome<PathBuf> {
    let mounts = text("/proc/self/mounts");
    ["/boot", "/efi", "/boot/efi"]
        .into_iter()
        .find(|place| mounts.lines().any(|l| {
            let mut words = l.split(' ');
            words.nth(1) == Some(place) && words.next() == Some("vfat")
        }))
        .map(PathBuf::from)
        .ok_or_else(|| "the EFI boot partition is not mounted".into())
}

fn free_space(path: &Path) -> u64 {
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) else { return 0 };
    let mut info: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut info) } != 0 {
        return 0;
    }
    info.f_bavail as u64 * info.f_frsize as u64
}

/// A kernel package's name, which becomes part of file names.
fn check_base(base: &str) -> Outcome {
    let fine = !base.is_empty() && base.len() <= 64 && !base.starts_with(['.', '-'])
        && base.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b));
    if fine { Ok(()) } else { Err(format!("not a kernel package name: {base:?}")) }
}

/// Installed kernels: (package, version).
fn kernels() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = fs::read_dir("/usr/lib/modules").into_iter().flatten().flatten()
        .filter(|e| e.path().join("vmlinuz").exists())
        .filter_map(|e| {
            let base = text(e.path().join("pkgbase")).trim().to_string();
            check_base(&base).ok()?;
            Some((base, e.file_name().to_string_lossy().into_owned()))
        })
        .collect();
    found.sort();
    found
}

// ---- Keys and signing

fn make_key() -> Outcome {
    if Path::new(KEY).exists() && Path::new(CERT).exists() && Path::new(DER).exists() {
        return Ok(());
    }
    let folder = Path::new(KEY).parent().unwrap();
    fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(say(folder))?;
    // One key per computer, made here and never leaving it. 2048-bit RSA: what every firmware
    // and shim accept.
    run("openssl", &["req", "-new", "-x509", "-newkey", "rsa:2048", "-sha256", "-nodes", "-days", "7300",
        "-subj", "/CN=ValkyrieOS on this computer/", "-addext", "extendedKeyUsage=codeSigning",
        "-keyout", KEY, "-out", CERT])?;
    run("openssl", &["x509", "-in", CERT, "-outform", "DER", "-out", DER])?;
    run("chmod", &["600", KEY]).map(|_| ())
}

/// Sign with our key, and with the firmware's db key when the user enrolled their own. An image
/// with both signatures is right for either way of trusting it, so there is no "active" key to
/// get wrong.
fn signed(source: &Path) -> Outcome<Vec<u8>> {
    let work = Path::new(HOME).join("work");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&work).map_err(say(&work))?;
    let out = work.join(format!("signed-{}.efi", std::process::id()));
    let name = out.to_string_lossy().into_owned();
    let result = (|| {
        run("sbsign", &["--key", KEY, "--cert", CERT, "--output", &name, &source.to_string_lossy()])?;
        run("sbverify", &["--cert", CERT, &name])?;
        if Path::new(DB_KEY).exists() {
            run("sbsign", &["--key", DB_KEY, "--cert", DB_CERT, "--output", &name, &name])?;
            run("sbverify", &["--cert", DB_CERT, &name])?;
            run("sbverify", &["--cert", CERT, &name])?;
        }
        fs::read(&out).map_err(say(&out))
    })();
    let _ = fs::remove_file(&out);
    result
}

// ---- The boot image

fn image_name(base: &str) -> String {
    format!("valkyrieos-{base}.efi")
}

fn previous_name(base: &str) -> String {
    format!("valkyrieos-{base}-previous.efi")
}

fn staged(base: &str) -> PathBuf {
    Path::new(HOME).join("staging").join(image_name(base))
}

/// One section of an EFI program. Read here rather than with objcopy, which as root deletes its
/// output file when it fails, /dev/stdout and /dev/null included.
fn section<'a>(image: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let word = |at: usize, len: usize| -> Option<usize> {
        let bytes = image.get(at..at.checked_add(len)?)?;
        Some(bytes.iter().rev().fold(0, |sum, b| sum << 8 | *b as usize))
    };
    if image.get(..2)? != b"MZ" {
        return None;
    }
    let header = word(0x3c, 4)?;
    if image.get(header..header.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let table = header + 24 + word(header + 20, 2)?;
    (0..word(header + 6, 2)?).map(|i| table + i * 40).find_map(|at| {
        let label = image.get(at..at + 8)?;
        if label.split(|b| *b == 0).next()? != name.as_bytes() {
            return None;
        }
        // The size in memory is the real one; on disk it is padded.
        let size = word(at + 8, 4)?.min(word(at + 16, 4)?);
        let start = word(at + 20, 4)?;
        image.get(start..start.checked_add(size)?)
    })
}

/// The kernel version an image holds.
fn version_of(image: &[u8]) -> Option<String> {
    let version = std::str::from_utf8(section(image, ".uname")?).ok()?.trim_matches(['\0', '\n', ' ']).to_string();
    (!version.is_empty() && !version.contains('/') && !version.starts_with('.')).then_some(version)
}

fn print_of(bytes: &[u8]) -> String {
    // Only to recognise our own file again, not a security check.
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}-{}", hasher.finish(), bytes.len())
}

fn good_mark(base: &str) -> PathBuf {
    Path::new(HOME).join(format!("good-{base}"))
}

/// What an initramfs lacks to start this system. mkinitcpio hands over an incomplete one after
/// errors (a hook that does not exist, say), and only warns.
fn missing_part(contents: &str, command_line: &str) -> Option<&'static str> {
    let has = |wanted: &str| contents.lines().any(|l| l.trim().trim_start_matches('/') == wanted);
    if !command_line.contains("root=") {
        Some("it does not say which disk to start")
    } else if !has("init") {
        Some("no init program")
    } else if command_line.contains("rd.luks.") && !has("usr/lib/systemd/systemd-cryptsetup") {
        Some("nothing to open the encrypted disk with")
    } else if !has("usr/lib/systemd/systemd") && !has("usr/lib/initcpio/busybox") && !has("usr/bin/busybox") {
        Some("no startup programs")
    } else {
        None
    }
}

/// mkinitcpio built an image in the staging folder: check it, sign it and swap it in. Whatever
/// goes wrong here, the image on the boot partition is untouched.
fn promote(uki: &Path, initramfs: &Path) -> Outcome {
    let staging = Path::new(HOME).join("staging");
    if uki.parent() != Some(&staging) {
        return Ok(()); // someone's own image, built elsewhere
    }
    let file = uki.file_name().unwrap_or_default().to_string_lossy();
    let base = file.strip_prefix("valkyrieos-").and_then(|f| f.strip_suffix(".efi")).ok_or("unexpected image name")?;
    check_base(base)?;
    let fresh = fs::read(uki).map_err(say(uki))?;
    let version = version_of(&fresh).ok_or("the new boot image is damaged: the one in use stays")?;
    for part in [".linux", ".initrd", ".cmdline"] {
        if section(&fresh, part).is_none_or(<[u8]>::is_empty) {
            return Err(format!("the new boot image has no {part}: the one in use stays"));
        }
    }
    let contents = run("lsinitcpio", &["-l", &initramfs.to_string_lossy()])?;
    let command_line = String::from_utf8_lossy(section(&fresh, ".cmdline").unwrap_or_default()).into_owned();
    if let Some(gone) = missing_part(&contents, &command_line) {
        return Err(format!("the new boot image could not start this computer ({gone}): the one in use stays"));
    }
    let bytes = signed(uki)?;
    let folder = esp()?.join("EFI/Linux");
    fs::create_dir_all(&folder).map_err(say(&folder))?;
    let current = folder.join(image_name(base));
    let previous = folder.join(previous_name(base));
    let need = bytes.len() as u64 + SPARE;
    // The image in use becomes the spare only if it has started this computer. Building twice
    // without restarting must not push out the last one known to work.
    let proven = fs::read(&current).is_ok_and(|b| print_of(&b) == text(good_mark(base)));
    if free_space(&folder) < need && proven {
        let _ = fs::remove_file(&previous);
    }
    if free_space(&folder) < need {
        return Err("the boot partition is full: the image in use stays".into());
    }
    if proven {
        fs::rename(&current, &previous).map_err(say(&current))?;
    }
    if let Err(e) = place(&bytes, &current, 0o600) {
        if proven {
            let _ = fs::rename(&previous, &current);
        }
        return Err(e);
    }
    let _ = fs::remove_file(uki);
    println!("valkyrie-boot: {base} {version} signed and in place");
    Ok(())
}

/// Have mkinitcpio build one image in our staging folder instead of loose files on the boot
/// partition. Any run of mkinitcpio, by a hook or by hand, then ends in `promote`.
fn write_preset(base: &str) -> Outcome<bool> {
    let preset = PathBuf::from(format!("/etc/mkinitcpio.d/{base}.preset"));
    let wanted = format!(
        "# Written by valkyrie-boot: one signed image with the kernel, initramfs and command line.\n\
         ALL_kver=\"{HOME}/vmlinuz-{base}\"\nPRESETS=('default')\ndefault_uki=\"{}\"\n", staged(base).display());
    if text(&preset) == wanted {
        return Ok(false);
    }
    place(wanted.as_bytes(), &preset, 0o644)?;
    Ok(true)
}

fn build(base: &str, version: &str) -> Outcome {
    let staging = Path::new(HOME).join("staging");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&staging).map_err(say(&staging))?;
    let kernel = format!("{HOME}/vmlinuz-{base}");
    fs::copy(format!("/usr/lib/modules/{version}/vmlinuz"), &kernel).map_err(|e| format!("{kernel}: {e}"))?;
    let _ = fs::remove_file(staged(base));
    // It prints warnings about firmware for hardware nobody has, and fails for those that matter.
    run("mkinitcpio", &["-p", base]).map(|_| ())
}

// ---- The boot loader

/// shim and our systemd-boot, both under our own name and as the disk's fallback. shim starts
/// the file called grubx64.efi next to it, whatever that really is.
fn install_loader() -> Outcome {
    let esp = esp()?;
    let loader = signed(Path::new(LOADER))?;
    let shim = fs::read(SHIM).map_err(say(Path::new(SHIM)))?;
    let manager = fs::read(MOK_MANAGER).map_err(say(Path::new(MOK_MANAGER)))?;
    let certificate = fs::read(DER).map_err(say(Path::new(DER)))?;
    let put = |bytes: &[u8], target: PathBuf| {
        if fs::read(&target).is_ok_and(|old| old == bytes) { Ok(()) } else { place(bytes, &target, 0o600) }
    };
    for (folder, first) in [("EFI/valkyrieos", "shimx64.efi"), ("EFI/BOOT", "BOOTX64.EFI")] {
        let folder = esp.join(folder);
        // What shim starts goes first: shim without it would stop the computer there.
        put(&loader, folder.join("grubx64.efi"))?;
        put(&manager, folder.join("mmx64.efi"))?;
        put(&shim, folder.join(first))?;
    }
    // For "Enroll key from disk" on the blue screen, when the request was skipped or lost and
    // Secure Boot refuses to go on. At the top, where that screen's file list starts.
    put(&certificate, esp.join("valkyrieos-key.cer"))
}

/// Change only the settings that matter in loader.conf; the rest is the user's.
fn loader_settings(old: &str, default: &str) -> String {
    let mut out = String::new();
    for line in old.lines() {
        if !matches!(line.split_whitespace().next(), Some("default" | "editor")) {
            out.push_str(line);
            out.push('\n');
        }
    }
    // No editor: it would let anyone at the keyboard add to the command line of other entries.
    out.push_str(&format!("default {default}\neditor no\n"));
    out
}

fn boot_entry(esp: &Path) -> Outcome {
    let entries = run("efibootmgr", &[])?;
    let source = run("findmnt", &["-no", "SOURCE", &esp.to_string_lossy()])?;
    let device = fs::canonicalize(source.trim()).map_err(|e| e.to_string())?;
    let name = device.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let part = text(format!("/sys/class/block/{name}/partition")).trim().to_string();
    let disk = fs::canonicalize(format!("/sys/class/block/{name}")).ok()
        .and_then(|p| p.parent().and_then(Path::file_name).map(|n| format!("/dev/{}", n.to_string_lossy())))
        .ok_or("cannot tell which disk the boot partition is on")?;
    // Replace entries of ours from an earlier install, then go first in the order.
    for line in entries.lines().filter(|l| l.to_lowercase().contains("\\efi\\valkyrieos\\shimx64.efi")) {
        if let Some(number) = line.get(4..8).filter(|n| n.bytes().all(|b| b.is_ascii_hexdigit())) {
            let _ = run("efibootmgr", &["-q", "-b", number, "-B"]);
        }
    }
    run("efibootmgr", &["-q", "--create", "--disk", &disk, "--part", &part,
        "--label", "ValkyrieOS", "--loader", "\\EFI\\valkyrieos\\shimx64.efi"]).map(|_| ())
}

// ---- The encrypted disk

/// The partition under the root file system, when that is LUKS2, and its UUID.
fn root_disk() -> Option<(String, String)> {
    let source = run("findmnt", &["-nvo", "SOURCE", "/"]).ok()?;
    let name = fs::canonicalize(source.trim()).ok()?.file_name()?.to_string_lossy().into_owned();
    let uuid = text(format!("/sys/class/block/{name}/dm/uuid"));
    uuid.starts_with("CRYPT-LUKS2-").then_some(())?;
    let under = fs::read_dir(format!("/sys/class/block/{name}/slaves")).ok()?.flatten().next()?;
    let device = format!("/dev/{}", under.file_name().to_string_lossy());
    let uuid = run("cryptsetup", &["luksUUID", &device]).ok()?.trim().to_string();
    Some((device, uuid))
}

fn slots(device: &str) -> (bool, bool, bool) {
    run("cryptsetup", &["luksDump", "--dump-json-metadata", device]).ok()
        .and_then(|json| bootsec::key_slots(&json)).unwrap_or_default()
}

/// Add the options an early start needs. With the UUID of an encrypted disk, also those that let
/// the TPM open it; they do no harm before it has a key: the passphrase is asked for as usual.
fn with_options(cmdline: &str, uuid: Option<&str>) -> String {
    let ours = uuid.map(|uuid| format!("rd.luks.options={uuid}="));
    let wanted = ours.as_ref().map(|start| format!("{start}{LUKS_OPTIONS}"));
    let mut words: Vec<&str> = cmdline.split_whitespace()
        .filter(|w| !ours.as_ref().is_some_and(|o| w.starts_with(o)) && *w != SPLASH_OPTION).collect();
    words.extend(wanted.as_deref());
    // systemd-stub adds console=uart... where the firmware uses a serial port, and Plymouth then
    // shows text instead of the splash and its passphrase box.
    if words.contains(&"splash") {
        words.push(SPLASH_OPTION);
    }
    words.join(" ")
}

/// `tpm`: also let the TPM open the system disk.
fn set_options(tpm: bool) -> Outcome<bool> {
    let disk = if tpm { root_disk() } else { None };
    let old = text(CMDLINE);
    if !old.contains("root=") {
        return Err(format!("{CMDLINE} does not say which disk to start"));
    }
    let new = with_options(&old, disk.as_ref().map(|(_, uuid)| uuid.as_str()));
    if new == old.trim() {
        return Ok(false);
    }
    place(format!("{new}\n").as_bytes(), Path::new(CMDLINE), 0o644)?;
    Ok(true)
}

// ---- What the installer, hooks and wizard ask for

fn setup() -> Outcome {
    for needed in [SHIM, MOK_MANAGER, LOADER, "/usr/bin/sbsign", "/usr/bin/mokutil", "/usr/bin/efibootmgr"] {
        if !Path::new(needed).exists() {
            return Err(format!("{needed} is missing"));
        }
    }
    let esp = esp()?;
    if !text(CMDLINE).contains("root=") {
        return Err(format!("{CMDLINE} does not say which disk to start"));
    }
    let kernels = kernels();
    if kernels.is_empty() {
        return Err("no kernel is installed".into());
    }
    fs::create_dir_all(HOME).map_err(say(Path::new(HOME)))?;
    make_key()?;
    set_options(bootsec::tpm_present())?;
    // The hooks act only once this is written, and `build` needs them to.
    let mut record = Record::load();
    let was = record.managed;
    if !Path::new(bootsec::RECORD).exists() {
        // Installed before the installer kept a record, and set up from Settings.
        record = detect();
    }
    if record.encryption == Choice::None && root_disk().is_some() {
        record.encryption = Choice::Passphrase;
    }
    record.managed = true;
    save_record(&record)?;
    let all = || -> Outcome {
        for (base, version) in &kernels {
            write_preset(base)?;
            build(base, version)?;
            if !esp.join("EFI/Linux").join(image_name(base)).exists() {
                return Err(format!("no boot image was made for {base}"));
            }
        }
        install_loader()?;
        let settings = esp.join("loader/loader.conf");
        let first = kernels.iter().find(|(b, _)| b == "linux-cachyos").unwrap_or(&kernels[0]);
        place(loader_settings(&text(&settings), &image_name(&first.0)).as_bytes(), &settings, 0o600)?;
        // Our hooks keep the entries now. The old ones stay until our image has started once.
        place(b"# valkyrie-boot looks after the boot images.\nNO_AUTOGEN=\"yes\"\n",
            Path::new("/etc/sdboot-manage.conf.d/90-valkyrie.conf"), 0o644)
    };
    if let Err(e) = all() {
        // The old entries and files are all still there: go back to them.
        if !was {
            record.managed = false;
            save_record(&record)?;
            for (base, _) in &kernels {
                let _ = fs::remove_file(format!("/etc/mkinitcpio.d/{base}.preset"));
            }
            let _ = fs::remove_file("/etc/sdboot-manage.conf.d/90-valkyrie.conf");
        }
        return Err(e);
    }
    // The fallback path already leads to shim, so a firmware that takes no new entry still starts.
    if let Err(e) = boot_entry(&esp) {
        eprintln!("valkyrie-boot: no boot menu entry was added ({e}); the disk's default one is used");
    }
    refresh().map(|_| ())
}

fn save_record(record: &Record) -> Outcome {
    let json = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
    place(&json, Path::new(bootsec::RECORD), 0o644)
}

/// pacman deletes the old kernel's modules. The spare image needs them to be of any use.
fn keep_modules() -> Outcome {
    let store = Path::new(HOME).join("modules");
    fs::create_dir_all(&store).map_err(say(&store))?;
    for (_, version) in kernels() {
        let target = store.join(&version);
        if !target.exists() {
            // On btrfs this shares the blocks and takes no space. A failure only costs the spare.
            let copied = run("cp", &["-a", "--reflink=auto", &format!("/usr/lib/modules/{version}"), &target.to_string_lossy()]);
            if let Err(e) = copied {
                let _ = fs::remove_dir_all(&target);
                eprintln!("valkyrie-boot: {e}");
            }
        }
        // Without these two it is not taken for an installed kernel.
        let _ = fs::remove_file(target.join("vmlinuz"));
        let _ = fs::remove_file(target.join("pkgbase"));
    }
    Ok(())
}

fn after_update() -> Outcome {
    let mut problems = Vec::new();
    let installed = kernels();
    for (base, version) in &installed {
        // A kernel installed later: mkinitcpio made it ordinary files, which nothing would start.
        match write_preset(base) {
            Ok(true) => problems.extend(build(base, version).err()),
            Ok(false) => (),
            Err(e) => problems.push(e),
        }
    }
    problems.extend(install_loader().err());
    let folder = esp()?.join("EFI/Linux");
    let mut wanted: Vec<String> = installed.iter().map(|(_, v)| v.clone()).collect();
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(base) = name.strip_prefix("valkyrieos-").and_then(|n| n.strip_suffix(".efi")) else { continue };
        let base = base.strip_suffix("-previous").unwrap_or(base);
        if !installed.is_empty() && !installed.iter().any(|(b, _)| b == base) {
            let _ = fs::remove_file(entry.path()); // that kernel was removed
            continue;
        }
        wanted.extend(fs::read(entry.path()).ok().and_then(|image| version_of(&image)));
    }
    restore_modules(&wanted);
    problems.extend(refresh().err());
    if problems.is_empty() { Ok(()) } else { Err(problems.join("; ")) }
}

const KEPT: &str = ".kept-by-valkyrie-boot";

fn restore_modules(wanted: &[String]) {
    let store = Path::new(HOME).join("modules");
    for entry in fs::read_dir(&store).into_iter().flatten().flatten() {
        let version = entry.file_name().to_string_lossy().into_owned();
        let home = Path::new("/usr/lib/modules").join(&version);
        if wanted.contains(&version) && !home.join("kernel").exists() {
            let _ = fs::remove_dir_all(&home); // pacman may leave an empty shell
            if run("cp", &["-a", "--reflink=auto", &entry.path().to_string_lossy(), &home.to_string_lossy()]).is_ok() {
                let _ = fs::write(home.join(KEPT), "");
            }
        }
        let _ = fs::remove_dir_all(entry.path());
    }
    for entry in fs::read_dir("/usr/lib/modules").into_iter().flatten().flatten() {
        if entry.path().join(KEPT).exists() && !wanted.contains(&entry.file_name().to_string_lossy().into_owned()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn trusted() -> bool {
    let ours = fs::read(DER).unwrap_or_default();
    let db = Path::new(DB_CERT).exists()
        .then(|| Command::new("openssl").args(["x509", "-in", DB_CERT, "-outform", "DER"]).output().ok()).flatten()
        .map(|o| o.stdout).unwrap_or_default();
    bootsec::shim_trusts(&ours) || bootsec::firmware_trusts(&ours) || bootsec::firmware_trusts(&db)
}

/// What the hardware offers, for the installer's page and the record.
fn detect() -> Record {
    let tpm_present = bootsec::tpm_present();
    let partitions = run("lsblk", &["-nro", "PARTUUID"]).unwrap_or_default();
    Record {
        secure_boot: bootsec::secure_boot(),
        tpm_present,
        tpm_usable: tpm_present && run("systemd-analyze", &["has-tpm2"]).is_ok(),
        windows: run("efibootmgr", &[]).is_ok_and(|entries| windows_entry(&entries, &partitions)),
        ..Record::load()
    }
}

/// Windows' boot entry, if the partition it points to is still there: firmware keeps entries of
/// systems that were erased.
fn windows_entry(entries: &str, partitions: &str) -> bool {
    entries.lines().filter(|l| l.to_lowercase().contains("\\efi\\microsoft\\boot\\bootmgfw.efi")).any(|line| {
        line.split("GPT,").nth(1).and_then(|rest| rest.split(',').next())
            .is_some_and(|id| partitions.lines().any(|p| p.eq_ignore_ascii_case(id)))
    })
}

/// In the new system, after everything else. A failure here leaves the ordinary boot files in
/// charge, and the wizard offers to try again.
fn install(choice: &str) -> Outcome {
    let choice = match choice {
        "none" => Choice::None,
        "passphrase" => Choice::Passphrase,
        "tpm" => Choice::Tpm,
        _ => return Err("the choice is none, passphrase or tpm".into()),
    };
    save_record(&Record { encryption: choice, ..detect() })?;
    setup()
}

fn new_recovery_key() -> Outcome<String> {
    let mut random = [0u8; 32];
    fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut random)).map_err(|e| e.to_string())?;
    Ok(bootsec::recovery_key(&random))
}

/// Gives a disk its recovery key, beside the passphrase it was made with, and makes sure both
/// open it. The key reaches cryptsetup through memory only.
fn add_recovery_key(device: &str) -> Outcome {
    let system = if device == "system" { Some(root_disk().ok_or("the system disk is not encrypted")?.0) } else { None };
    let device = system.as_deref().unwrap_or(device);
    if !device.starts_with("/dev/") {
        return Err("expected a disk partition".into());
    }
    let mut input = String::new();
    std::io::stdin().take(8192).read_to_string(&mut input).map_err(|e| e.to_string())?;
    let mut lines = input.lines();
    let (Some(passphrase), Some(key), None) = (lines.next(), lines.next(), lines.next()) else {
        return Err("expected the passphrase and the recovery key".into());
    };
    if passphrase.is_empty() || !bootsec::is_recovery_key(key) {
        return Err("that is not a recovery key".into());
    }
    let opens = |secret: &str| feed("cryptsetup", &["open", "--test-passphrase", "--key-file=-", device], secret.as_bytes()).is_ok();
    if !opens(passphrase) {
        return Err(bootsec::WRONG_PASSPHRASE.into());
    }
    if !opens(key) {
        let used = |json: &str| -> Vec<String> {
            serde_json::from_str::<serde_json::Value>(json).ok()
                .and_then(|h| h["keyslots"].as_object().map(|s| s.keys().cloned().collect())).unwrap_or_default()
        };
        let header = || run("cryptsetup", &["luksDump", "--dump-json-metadata", device]);
        let before = used(&header()?);
        // Both secrets in one stream: the old one by its exact length, the new one after it.
        feed("cryptsetup", &["luksAddKey", "--batch-mode", "--key-file=-",
            &format!("--keyfile-size={}", passphrase.len()), &format!("--new-keyfile-size={}", key.len()),
            device, "/dev/stdin"], format!("{passphrase}{key}").as_bytes())?;
        let slot = used(&header()?).into_iter().find(|s| !before.contains(s)).ok_or("the disk took no recovery key")?;
        feed("cryptsetup", &["token", "import", device],
            format!("{{\"type\":\"systemd-recovery\",\"keyslots\":[\"{slot}\"]}}").as_bytes())?;
    }
    match slots(device) {
        (true, true, _) if opens(passphrase) && opens(key) => {
            if system.is_some() { refresh().map(|_| ()) } else { Ok(()) }
        }
        _ => Err("the recovery key does not open the disk".into()),
    }
}

fn refresh() -> Outcome<State> {
    let record = Record::load();
    let disk = root_disk();
    let (passphrase, recovery_key, tpm_bound) = disk.as_ref().map(|(d, _)| slots(d)).unwrap_or_default();
    let entry = bootsec::started_entry().unwrap_or_default();
    let before = State::load();
    let opened = tpm_bound && opened_by_tpm();
    let state = State {
        managed: record.managed,
        choice: record.encryption,
        secure_boot: bootsec::secure_boot(),
        // systemd's own verdict: firmware, driver and libraries all there.
        tpm_usable: bootsec::tpm_present() && run("systemd-analyze", &["has-tpm2"]).is_ok(),
        windows: record.windows,
        encrypted: disk.is_some(),
        passphrase,
        recovery_key,
        key_trusted: trusted(),
        key_waiting: bootsec::shim_asked(&fs::read(DER).unwrap_or_default()),
        signed_start: entry.starts_with("valkyrieos-"),
        tpm_bound,
        tpm_worked: tpm_bound && (before.tpm_worked || opened),
        tpm_missed: tpm_bound && before.tpm_worked && !opened,
        tpm_bound_in: before.tpm_bound_in.clone(),
        shim_refused: bootsec::shim_refused(),
    };
    if record.managed && state.signed_start {
        note_good_start(&entry);
        retire_old_entries();
    }
    fs::create_dir_all(HOME).map_err(say(Path::new(HOME)))?;
    place(&serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?, Path::new(bootsec::STATE), 0o644)?;
    Ok(state)
}

/// Whether the TPM opened the disk at this start, from what systemd-cryptsetup wrote.
fn opened_by_tpm() -> bool {
    run("journalctl", &["-b", "-o", "cat", "--no-pager", "-t", "systemd-cryptsetup"])
        .is_ok_and(|log| tpm_opened(&log))
}

/// "unlocks volume" is said before trying, so it also stands in front of every failure.
fn tpm_opened(log: &str) -> bool {
    log.contains("TPM2 token unlocks volume")
        && !["falling back to traditional unlocking", "does not match current system state", "No valid TPM2 token"]
            .iter().any(|trouble| log.contains(trouble))
}

/// This image started the computer, so it may serve as the spare after the next update.
fn note_good_start(entry: &str) {
    let Some(base) = entry.strip_prefix("valkyrieos-").and_then(|n| n.strip_suffix(".efi")) else { return };
    if base.ends_with("-previous") || check_base(base).is_err() {
        return;
    }
    let Ok(folder) = esp() else { return };
    let image = folder.join("EFI/Linux").join(entry);
    // Written since this start: not the one that ran.
    let started = text("/proc/stat").lines().find_map(|l| l.strip_prefix("btime ").and_then(|t| t.parse::<i64>().ok()));
    let Ok(meta) = image.metadata() else { return };
    if started.is_some_and(|s| meta.mtime() < s) {
        if let Ok(bytes) = fs::read(&image) {
            let _ = fs::write(good_mark(base), print_of(&bytes));
        }
    }
}

/// The loose kernel and initramfs entries from before. Secure Boot would refuse them, and
/// without it they are a way round the signed image.
fn retire_old_entries() {
    let Ok(esp) = esp() else { return };
    for (base, _) in kernels() {
        if !esp.join("EFI/Linux").join(image_name(&base)).exists() {
            continue;
        }
        for entry in fs::read_dir(esp.join("loader/entries")).into_iter().flatten().flatten() {
            if text(entry.path()).lines().any(|l| l.split_whitespace().eq(["linux", &format!("/vmlinuz-{base}")])) {
                let _ = fs::remove_file(entry.path());
            }
        }
        for file in [format!("vmlinuz-{base}"), format!("initramfs-{base}.img"), format!("initramfs-{base}-fallback.img")] {
            let _ = fs::remove_file(esp.join(file));
        }
    }
}

fn request_key() -> Outcome {
    let password = secret()?;
    let password = std::str::from_utf8(&password).map_err(|_| "not text")?;
    bootsec::check_one_time_password(password)?;
    if trusted() {
        return refresh().map(|_| ());
    }
    // mokutil asks twice on its input. The blue screen asks for the same word at the restart:
    // that is the user's confirmation, and nothing here can or should give it for them.
    feed("mokutil", &["--import", DER], format!("{password}\n{password}\n").as_bytes())?;
    if !bootsec::shim_asked(&fs::read(DER).unwrap_or_default()) {
        return Err("the firmware did not keep the request".into());
    }
    refresh().map(|_| ())
}

fn enroll_keys() -> Outcome {
    if bootsec::secure_boot() != SecureBoot::SetupMode {
        return Err("The firmware is not in Setup Mode.".into());
    }
    if !Path::new(DB_KEY).exists() {
        run("sbctl", &["create-keys"])?;
    }
    // Sign everything with the new key while nothing is being checked yet.
    let folder = esp()?.join("EFI/Linux");
    for entry in fs::read_dir(&folder).map_err(say(&folder))?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("valkyrieos-") && name.ends_with(".efi")
            && run("sbverify", &["--cert", DB_CERT, &entry.path().to_string_lossy()]).is_err()
        {
            let good = name.strip_prefix("valkyrieos-").and_then(|n| n.strip_suffix(".efi")).map(good_mark);
            let was_good = good.as_ref().is_some_and(|g| fs::read(entry.path()).is_ok_and(|b| print_of(&b) == text(g)));
            let bytes = signed(&entry.path())?;
            place(&bytes, &entry.path(), 0o600)?;
            if let (true, Some(good)) = (was_good, good) {
                let _ = fs::write(good, print_of(&bytes));
            }
        }
    }
    install_loader()?;
    // Microsoft's certificates always go in too, Windows or not: graphics and network cards
    // carry firmware signed with them, and so does shim. Without them a computer can be left
    // with no picture.
    run("sbctl", &["enroll-keys", "--microsoft"])?;
    refresh().map(|_| ())
}

fn bind_tpm() -> Outcome {
    let passphrase = secret()?;
    let state = refresh()?;
    if let Some(reason) = bootsec::tpm_refusal(&state) {
        return Err(reason.into());
    }
    let (device, uuid) = root_disk().ok_or("the system disk is not encrypted")?;
    if !text("/proc/cmdline").contains(&format!("rd.luks.options={uuid}={LUKS_OPTIONS}")) {
        // Needed in the signed command line before the key is worth having.
        set_options(true)?;
        for (base, version) in kernels() {
            build(&base, &version)?;
        }
        return Err("The boot image was made ready for the TPM. Restart, then try again.".into());
    }
    feed("cryptsetup", &["open", "--test-passphrase", "--key-file=-", &device], &passphrase)
        .map_err(|_| bootsec::WRONG_PASSPHRASE)?;
    // An old TPM key goes first, in a step of its own. Asked to do both at once,
    // systemd-cryptenroll sees the same PCR values, says "already enrolled" and keeps the old
    // key, which is useless when the TPM itself was replaced or cleared. The passphrase was
    // checked just above, so there is always a way in.
    if slots(&device).2 {
        run("systemd-cryptenroll", &["--wipe-slot=tpm2", &device])?;
    }
    // Adds a key slot of its own: the passphrase and recovery key are not touched.
    feed("systemd-cryptenroll", &["--unlock-key-file=/dev/stdin", "--tpm2-device=auto",
        &format!("--tpm2-pcrs={TPM_PCRS}"), &device], &passphrase)?;
    let mut state = refresh()?;
    if !state.tpm_bound || !state.passphrase || !state.recovery_key {
        return Err("the disk does not show the TPM key".into());
    }
    // A key bound again has to prove itself again.
    state.tpm_worked = false;
    state.tpm_missed = false;
    state.tpm_bound_in = text("/proc/sys/kernel/random/boot_id").trim().to_string();
    place(&serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?, Path::new(bootsec::STATE), 0o644)?;
    let mut record = Record::load();
    record.encryption = Choice::Tpm;
    save_record(&record)
}

fn unbind_tpm() -> Outcome {
    let (device, _) = root_disk().ok_or("the system disk is not encrypted")?;
    let (passphrase, recovery, _) = slots(&device);
    if !passphrase && !recovery {
        return Err("The TPM is the only way into this disk. Add a passphrase first.".into());
    }
    run("systemd-cryptenroll", &["--wipe-slot=tpm2", &device])?;
    let mut record = Record::load();
    record.encryption = Choice::Passphrase;
    save_record(&record)?;
    refresh().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tpm_that_failed_did_not_open_the_disk() {
        // Both from systemd 262 in a VM.
        assert!(tpm_opened("Set cipher aes\nAutomatically discovered security TPM2 token unlocks volume.\n"));
        assert!(!tpm_opened("Automatically discovered security TPM2 token unlocks volume.\nNo TPM2 metadata matching the \
            current system state found in LUKS2 header, falling back to traditional unlocking.\n"));
        assert!(!tpm_opened("No valid TPM2 token data found.\n"));
    }

    #[test]
    fn sections_are_read_and_damage_is_noticed() {
        let mut image = vec![0u8; 0x200];
        image[..2].copy_from_slice(b"MZ");
        image[0x3c] = 0x40;
        image[0x40..0x44].copy_from_slice(b"PE\0\0");
        image[0x46] = 1; // one section, no optional header
        image[0x58..0x5e].copy_from_slice(b".uname");
        image[0x60] = 5; // size in memory
        image[0x68] = 16; // size on disk
        image[0x6d] = 1; // at 0x100
        image[0x100..0x105].copy_from_slice(b"7.3.9");
        assert_eq!(version_of(&image).as_deref(), Some("7.3.9"));
        assert!(section(&image, ".linux").is_none());
        for cut in [0, 1, 0x3d, 0x43, 0x60, 0x102] {
            assert!(version_of(&image[..cut]).is_none(), "{cut}");
        }
        image[0x6f] = 0xff; // points far outside
        assert!(version_of(&image).is_none());
    }

    #[test]
    fn an_initramfs_that_cannot_open_the_disk_is_refused() {
        let whole = "init\nusr/lib/systemd/systemd\nusr/lib/systemd/systemd-cryptsetup\n";
        assert_eq!(missing_part(whole, "root=/dev/mapper/x rd.luks.uuid=1"), None);
        assert!(missing_part("init\nusr/lib/systemd/systemd\n", "root=/dev/mapper/x rd.luks.uuid=1").is_some());
        assert_eq!(missing_part("init\nusr/lib/systemd/systemd\n", "root=UUID=1"), None);
        assert!(missing_part(whole, "quiet").is_some());
        assert!(missing_part("", "root=UUID=1").is_some());
    }

    #[test]
    fn windows_is_found_by_its_boot_entry() {
        let entries = "Boot0001* Windows Boot Manager\tHD(1,GPT,AB12-cd,0x800,0x32000)/File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\n\
                       Boot0002* ValkyrieOS\tHD(1,GPT,ffff,0x800,0x32000)/\\EFI\\valkyrieos\\shimx64.efi\n";
        assert!(windows_entry(entries, "\nffff\nab12-cd\n"));
        // Erased since.
        assert!(!windows_entry(entries, "\nffff\n"));
        assert!(!windows_entry("Boot0002* ValkyrieOS\tHD(1,GPT,ffff,0x800)/x.efi", "ffff\n"));
    }

    #[test]
    fn luks_options_are_added_once() {
        let old = "quiet splash rw rd.luks.uuid=abc root=/dev/mapper/luks-abc";
        let new = with_options(old, Some("abc"));
        assert_eq!(new, format!("{old} rd.luks.options=abc={LUKS_OPTIONS} {SPLASH_OPTION}"));
        assert_eq!(with_options(&new, Some("abc")), new);
        // Without a TPM only the splash is looked after, and what is there stays.
        assert_eq!(with_options(&new, None), new);
        assert_eq!(with_options("root=x splash", None), format!("root=x splash {SPLASH_OPTION}"));
        assert_eq!(with_options("root=x", None), "root=x");
        // Another disk's options are kept.
        assert!(with_options("root=x rd.luks.options=def=discard", Some("abc")).contains("rd.luks.options=def=discard"));
    }

    #[test]
    fn loader_settings_keep_the_users_own() {
        let new = loader_settings("timeout 5\ndefault @saved\nconsole-mode max\neditor yes\n", "valkyrieos-linux-cachyos.efi");
        assert_eq!(new, "timeout 5\nconsole-mode max\ndefault valkyrieos-linux-cachyos.efi\neditor no\n");
        assert_eq!(loader_settings(&new, "valkyrieos-linux-cachyos.efi"), new);
    }

    #[test]
    fn kernel_names_cannot_leave_the_folder() {
        for good in ["linux-cachyos", "linux", "linux-lts", "linux_6.1+x"] {
            assert!(check_base(good).is_ok());
        }
        for bad in ["", "../x", "a/b", "-p", ".hidden", "a b", "a\"b"] {
            assert!(check_base(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn files_are_replaced_whole() {
        let folder = std::env::temp_dir().join(format!("valkyrie-boot-test-{}", std::process::id()));
        let file = folder.join("a/image.efi");
        place(b"one", &file, 0o600).unwrap();
        place(b"two", &file, 0o600).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        // A target that cannot be written leaves the old file as it was.
        fs::create_dir(file.parent().unwrap().join("image.efi.new")).unwrap();
        assert!(place(b"three", &file, 0o600).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"two");
        fs::remove_dir_all(folder).unwrap();
    }
}
