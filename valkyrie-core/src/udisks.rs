//! Drives through UDisks2 (D-Bus): what can be opened, opening it, and unplugging it safely.
//! What gvfs's volume monitor did for Files, including safe unlock of removable encrypted volumes.

use std::{collections::HashMap, path::PathBuf};

use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const SERVICE: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";

type Properties = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

/// A file system on a drive.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    /// UDisks' name for it.
    pub object: String,
    pub name: String,
    pub size: u64,
    /// Where it is open now; empty if it is not.
    pub mounts: Vec<PathBuf>,
    /// Part of the computer (UDisks' HintSystem), not a stick or a card.
    pub system: bool,
    /// Its drive can be ejected or switched off before unplugging.
    pub can_unplug: bool,
    /// A locked encrypted partition, shown so Files can ask for its passphrase.
    pub encrypted: bool,
}

fn flag(properties: &Properties, key: &str) -> bool {
    properties.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false)
}

fn text(properties: &Properties, key: &str) -> String {
    properties.get(key).and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_string)).unwrap_or_default()
}

fn number(properties: &Properties, key: &str) -> u64 {
    properties.get(key).and_then(|v| v.downcast_ref::<u64>().ok()).unwrap_or(0)
}

fn object(properties: &Properties, key: &str) -> String {
    properties
        .get(key)
        .and_then(|v| v.downcast_ref::<zbus::zvariant::ObjectPath>().ok().map(|p| p.to_string()))
        .unwrap_or_default()
}

/// The mount points, sent as zero-ended byte strings.
fn mount_points(properties: &Properties) -> Vec<PathBuf> {
    let Some(value) = properties.get("MountPoints") else { return Vec::new() };
    let Ok(value) = value.try_clone() else { return Vec::new() };
    let lists: Vec<Vec<u8>> = Vec::try_from(value).unwrap_or_default();
    lists
        .into_iter()
        .map(|mut bytes| {
            if bytes.last() == Some(&0) {
                bytes.pop();
            }
            PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes))
        })
        .collect()
}

fn objects(bus: &zbus::blocking::Connection) -> zbus::Result<Objects> {
    let reply = bus.call_method(
        Some(SERVICE),
        "/org/freedesktop/UDisks2",
        Some("org.freedesktop.DBus.ObjectManager"),
        "GetManagedObjects",
        &(),
    )?;
    reply.body().deserialize()
}

/// The file systems that can be shown, from UDisks' objects.
fn volumes_in(objects: &Objects) -> Vec<Volume> {
    let mut found: Vec<Volume> = objects
        .iter()
        .filter_map(|(path, interfaces)| {
            let block = interfaces.get(BLOCK)?;
            if flag(block, "HintIgnore") {
                return None;
            }
            let usage = text(block, "IdUsage");
            let encrypted_interface = interfaces.get(ENCRYPTED);
            let encrypted = usage == "crypto" && encrypted_interface.is_some();
            let filesystem = interfaces.get(FILESYSTEM);
            if (usage != "filesystem" || filesystem.is_none()) && !encrypted {
                return None;
            }
            // Once unlocked, UDisks keeps the encrypted block object and adds a cleartext block.
            // Do not list both as separate locked volumes.
            if encrypted && encrypted_interface.is_some_and(|e| {
                let clear = object(e, "CleartextDevice");
                !clear.is_empty() && clear != "/"
            }) {
                return None;
            }
            let drive_path = drive_of(objects, block);
            let drive = objects.iter().find(|(p, _)| p.as_str() == drive_path).and_then(|(_, i)| i.get(DRIVE));
            let size = number(block, "Size");
            let name = [text(block, "IdLabel"), text(block, "HintName")]
                .into_iter()
                .find(|n| !n.is_empty())
                .or_else(|| drive.map(|d| text(d, "Model")).filter(|m| !m.is_empty()))
                .unwrap_or_else(|| format!("{} Volume", crate::run::size_text(size)));
            let can_unplug = drive.is_some_and(|d| flag(d, "Ejectable") || flag(d, "CanPowerOff") || flag(d, "Removable"));
            Some(Volume {
                object: path.to_string(),
                name,
                size,
                mounts: filesystem.map(mount_points).unwrap_or_default(),
                system: flag(block, "HintSystem"),
                can_unplug,
                encrypted,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

/// The file systems UDisks knows of, other than those it says to hide.
pub fn volumes() -> Vec<Volume> {
    zbus::blocking::Connection::system().and_then(|bus| objects(&bus)).map(|o| volumes_in(&o)).unwrap_or_default()
}

fn explain(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(_, Some(text), _) => text,
        other => other.to_string(),
    }
}

/// Open a file system; returns where.
pub fn mount(object: &str) -> Result<PathBuf, String> {
    let bus = zbus::blocking::Connection::system().map_err(explain)?;
    let options: HashMap<&str, OwnedValue> = HashMap::new();
    let reply = bus.call_method(Some(SERVICE), object, Some(FILESYSTEM), "Mount", &(options,)).map_err(explain)?;
    let path: String = reply.body().deserialize().map_err(explain)?;
    Ok(PathBuf::from(path))
}

/// Unlock a locked encrypted volume through UDisks, then mount the cleartext file system. The
/// object path is revalidated against UDisks so arbitrary D-Bus method targets are never accepted.
pub fn unlock_and_mount(object_path: &str, passphrase: &str) -> Result<PathBuf, String> {
    if passphrase.is_empty() || passphrase.len() > 4096 {
        return Err("The passphrase is empty or too long".into());
    }
    let bus = zbus::blocking::Connection::system().map_err(explain)?;
    let all = objects(&bus).map_err(explain)?;
    let (path, interfaces) = all
        .iter()
        .find(|(path, _)| path.as_str() == object_path)
        .ok_or("the encrypted drive has gone")?;
    let block = interfaces.get(BLOCK).ok_or("the encrypted drive has gone")?;
    let encrypted = interfaces.get(ENCRYPTED).ok_or("this is not an encrypted volume")?;
    if text(block, "IdUsage") != "crypto" {
        return Err("this is not a locked encrypted volume".into());
    }
    if flag(block, "HintSystem") {
        return Err("system encrypted volumes cannot be unlocked from Files".into());
    }
    let drive_path = object(block, "Drive");
    let drive = all
        .iter()
        .find(|(path, _)| path.as_str() == drive_path)
        .and_then(|(_, interfaces)| interfaces.get(DRIVE))
        .ok_or("the drive is not removable")?;
    if !(flag(drive, "Ejectable") || flag(drive, "CanPowerOff") || flag(drive, "Removable")) {
        return Err("Files only unlocks removable encrypted drives".into());
    }
    let cleartext = object(encrypted, "CleartextDevice");
    if !cleartext.is_empty() && cleartext != "/" {
        return Err("this encrypted volume is already unlocked".into());
    }

    let options: HashMap<&str, OwnedValue> = HashMap::new();
    let reply = bus
        .call_method(Some(SERVICE), path.as_str(), Some(ENCRYPTED), "Unlock", &(passphrase, options))
        .map_err(explain)?;
    let cleartext: OwnedObjectPath = reply.body().deserialize().map_err(explain)?;
    mount(cleartext.as_str()).map_err(|error| format!("The drive was unlocked, but could not be opened: {error}"))
}

/// Close a file system, and switch its drive off if it can be, so it can be pulled out.
pub fn unplug(object: &str) -> Result<(), String> {
    let bus = zbus::blocking::Connection::system().map_err(explain)?;
    let all = objects(&bus).map_err(explain)?;
    let block = all.iter().find(|(p, _)| p.as_str() == object).and_then(|(_, i)| i.get(BLOCK)).ok_or("the drive has gone")?;
    let drive_path = drive_of(&all, block);
    let options = || -> HashMap<&str, OwnedValue> { HashMap::new() };
    // Every file system on the same drive is closed first, unlocked encrypted ones included.
    for (path, interfaces) in &all {
        let (Some(other), Some(filesystem)) = (interfaces.get(BLOCK), interfaces.get(FILESYSTEM)) else { continue };
        if (path.as_str() == object || (!drive_path.is_empty() && drive_of(&all, other) == drive_path))
            && !mount_points(filesystem).is_empty()
        {
            bus.call_method(Some(SERVICE), path.as_str(), Some(FILESYSTEM), "Unmount", &(options(),)).map_err(explain)?;
        }
    }
    // Then every unlocked encrypted partition on it is locked again, so the drive is not left open.
    for path in to_lock(&all, object, &drive_path) {
        bus.call_method(Some(SERVICE), path.as_str(), Some(ENCRYPTED), "Lock", &(options(),)).map_err(explain)?;
    }
    let Some(drive) = all.iter().find(|(p, _)| p.as_str() == drive_path).and_then(|(_, i)| i.get(DRIVE)) else {
        return Ok(());
    };
    if flag(drive, "Ejectable") {
        bus.call_method(Some(SERVICE), drive_path.as_str(), Some(DRIVE), "Eject", &(options(),)).map_err(explain)?;
    }
    if flag(drive, "CanPowerOff") {
        // Some card readers refuse; the drive is safe to pull out once closed anyway.
        let _ = bus.call_method(Some(SERVICE), drive_path.as_str(), Some(DRIVE), "PowerOff", &(options(),));
    }
    Ok(())
}

/// The drive a block lives on. An unlocked encrypted partition's cleartext block has no drive
/// of its own ("/"): its drive is the one of the encrypted partition behind it.
fn drive_of(objects: &Objects, block: &Properties) -> String {
    let drive = object(block, "Drive");
    if !drive.is_empty() && drive != "/" {
        return drive;
    }
    let backing = object(block, "CryptoBackingDevice");
    objects
        .iter()
        .find(|(path, _)| !backing.is_empty() && backing != "/" && path.as_str() == backing)
        .and_then(|(_, interfaces)| interfaces.get(BLOCK))
        .map(|backing| object(backing, "Drive"))
        .filter(|drive| drive != "/")
        .unwrap_or_default()
}

/// The unlocked encrypted partitions to lock when `object` (a block) is unplugged: those on its
/// drive, or, with no drive known, the one behind `object` itself.
fn to_lock(objects: &Objects, object: &str, drive_path: &str) -> Vec<String> {
    let backing_of_object = objects
        .iter()
        .find(|(path, _)| path.as_str() == object)
        .and_then(|(_, interfaces)| interfaces.get(BLOCK))
        .map(|block| self::object(block, "CryptoBackingDevice"))
        .unwrap_or_default();
    let mut found: Vec<String> = objects
        .iter()
        .filter(|(path, interfaces)| {
            let (Some(block), Some(encrypted)) = (interfaces.get(BLOCK), interfaces.get(ENCRYPTED)) else { return false };
            let clear = self::object(encrypted, "CleartextDevice");
            let unlocked = !clear.is_empty() && clear != "/";
            let on_drive = !drive_path.is_empty() && self::object(block, "Drive") == drive_path;
            unlocked && (on_drive || path.as_str() == backing_of_object)
        })
        .map(|(path, _)| path.to_string())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{ObjectPath, Value};

    fn value<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
        v.into().try_to_owned().unwrap()
    }

    #[test]
    fn what_is_shown_and_what_it_is_called() {
        let drive = OwnedObjectPath::try_from("/org/freedesktop/UDisks2/drives/stick").unwrap();
        let block = |label: &str, ignore: bool, mounted: &[&str]| {
            let points: Vec<Vec<u8>> = mounted.iter().map(|m| [m.as_bytes(), &[0]].concat()).collect();
            HashMap::from([
                (
                    BLOCK.to_string(),
                    HashMap::from([
                        ("HintIgnore".to_string(), value(ignore)),
                        ("HintSystem".to_string(), value(false)),
                        ("IdUsage".to_string(), value("filesystem")),
                        ("IdLabel".to_string(), value(label)),
                        ("Size".to_string(), value(16_000_000_000u64)),
                        ("Drive".to_string(), value(ObjectPath::try_from("/org/freedesktop/UDisks2/drives/stick").unwrap())),
                    ]),
                ),
                (FILESYSTEM.to_string(), HashMap::from([("MountPoints".to_string(), value(points))])),
            ])
        };
        let objects: Objects = HashMap::from([
            (OwnedObjectPath::try_from("/b/sda1").unwrap(), block("PHOTOS", false, &["/run/media/me/PHOTOS"])),
            (OwnedObjectPath::try_from("/b/sda2").unwrap(), block("", false, &[])),
            (OwnedObjectPath::try_from("/b/sda3").unwrap(), block("EFI", true, &[])),
            (drive, HashMap::from([(DRIVE.to_string(), HashMap::from([("Removable".to_string(), value(true))]))])),
        ]);
        let found = volumes_in(&objects);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "16.0 GB Volume");
        assert!(found[0].mounts.is_empty());
        assert_eq!(found[1].name, "PHOTOS");
        assert_eq!(found[1].mounts, [PathBuf::from("/run/media/me/PHOTOS")]);
        assert!(found.iter().all(|v| v.can_unplug));
    }

    #[test]
    fn an_unlocked_encrypted_partition_belongs_to_its_stick_and_is_locked_when_unplugged() {
        let path = |p: &str| value(ObjectPath::try_from(p).unwrap());
        let stick = "/org/freedesktop/UDisks2/drives/stick";
        let objects: Objects = HashMap::from([
            // The encrypted partition on the stick, unlocked.
            (
                OwnedObjectPath::try_from("/b/sdb1").unwrap(),
                HashMap::from([
                    (
                        BLOCK.to_string(),
                        HashMap::from([
                            ("IdUsage".to_string(), value("crypto")),
                            ("Size".to_string(), value(8_000_000_000u64)),
                            ("Drive".to_string(), path(stick)),
                        ]),
                    ),
                    (ENCRYPTED.to_string(), HashMap::from([("CleartextDevice".to_string(), path("/b/dm_2d0"))])),
                ]),
            ),
            // What it opens to: no drive of its own.
            (
                OwnedObjectPath::try_from("/b/dm_2d0").unwrap(),
                HashMap::from([
                    (
                        BLOCK.to_string(),
                        HashMap::from([
                            ("IdUsage".to_string(), value("filesystem")),
                            ("IdLabel".to_string(), value("SECRET")),
                            ("Size".to_string(), value(7_900_000_000u64)),
                            ("Drive".to_string(), path("/")),
                            ("CryptoBackingDevice".to_string(), path("/b/sdb1")),
                        ]),
                    ),
                    (
                        FILESYSTEM.to_string(),
                        HashMap::from([("MountPoints".to_string(), value(vec![b"/run/media/me/SECRET\0".to_vec()]))]),
                    ),
                ]),
            ),
            (
                OwnedObjectPath::try_from(stick).unwrap(),
                HashMap::from([(DRIVE.to_string(), HashMap::from([("Removable".to_string(), value(true))]))]),
            ),
        ]);
        let found = volumes_in(&objects);
        assert_eq!(found.len(), 1, "only the opened file system, not the encrypted partition too");
        assert_eq!(found[0].name, "SECRET");
        assert!(found[0].can_unplug);
        let clear = &objects[&OwnedObjectPath::try_from("/b/dm_2d0").unwrap()][BLOCK];
        assert_eq!(drive_of(&objects, clear), stick);
        assert_eq!(to_lock(&objects, "/b/dm_2d0", stick), ["/b/sdb1"]);
        assert_eq!(to_lock(&objects, "/b/dm_2d0", ""), ["/b/sdb1"]);
    }
}
