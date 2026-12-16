//! `Tray`: the notification area. Icons that programs such as Steam, Discord or Nextcloud put on
//! the taskbar while they run (the StatusNotifierItem standard): the taskbar owns the "watcher"
//! name that programs look for, shows each icon, passes clicks on and shows the menu the
//! program describes (the `dbusmenu` standard) in the ValkyrieOS style.
//!
//! All D-Bus work happens on one thread of its own; QML sees a JSON list of icons.

use std::{
    collections::HashMap,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Deserialize;
use serde_json::json;
use zbus::{
    blocking::{fdo::DBusProxy, fdo::PropertiesProxy, Connection, MessageIterator},
    message::Header,
    names::InterfaceName,
    zvariant::{OwnedValue, Type, Value},
    MatchRule,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// The icons, as JSON: key, iconName or iconSource, title.
        #[qproperty(QString, items)]
        type Tray = super::TrayRust;

        /// A left click: the program's own action, or its menu.
        #[qinvokable]
        fn activate(self: &Tray, key: &QString);
        /// A right click: fetch the program's menu; `menu_ready` follows.
        #[qinvokable]
        fn open_menu(self: &Tray, key: &QString);
        /// A line of the program's menu was chosen.
        #[qinvokable]
        fn choose(self: &Tray, key: &QString, id: i32);

        /// The menu of `key`, as JSON lines: id, label, enabled, depth, heading, or separator.
        #[qsignal]
        fn menu_ready(self: Pin<&mut Tray>, key: QString, lines: QString);
    }

    impl cxx_qt::Threading for Tray {}
    impl cxx_qt::Initialize for Tray {}
}

enum Event {
    Register { sender: String, service: String },
    Changed { sender: String, path: String },
    Gone { name: String },
    Activate(String),
    Menu(String),
    Choose(String, i32),
}

#[derive(Default)]
pub struct TrayRust {
    items: QString,
    events: Option<Sender<Event>>,
}

impl TrayRust {
    fn send(&self, event: Event) {
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }
}

impl qobject::Tray {
    fn activate(&self, key: &QString) {
        self.rust().send(Event::Activate(key.to_string()));
    }

    fn open_menu(&self, key: &QString) {
        self.rust().send(Event::Menu(key.to_string()));
    }

    fn choose(&self, key: &QString, id: i32) {
        self.rust().send(Event::Choose(key.to_string(), id));
    }
}

impl cxx_qt::Initialize for qobject::Tray {
    fn initialize(mut self: Pin<&mut Self>) {
        let (events, inbox) = channel();
        self.as_mut().rust_mut().get_mut().events = Some(events.clone());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            if let Err(e) = serve(events, inbox, thread) {
                eprintln!("the tray is not available: {e}");
            }
        });
    }
}

// ---- What a program says about its icon

/// What a program says about its icon.
#[derive(Default, Debug, PartialEq)]
pub struct Look {
    /// The program's own name for the icon, the same each time it runs.
    pub id: String,
    pub icon: String,
    pub attention_icon: String,
    pub theme_path: String,
    pub title: String,
    pub status: String,
    pub menu: Option<String>,
    pub is_menu: bool,
    /// Width, height and pixels as red, green, blue, alpha.
    pub pixmap: Option<(i32, i32, Vec<u8>)>,
}

/// The largest picture of a list of `(width, height, ARGB bytes)`, as RGBA.
pub fn best_pixmap(pictures: &[(i32, i32, Vec<u8>)]) -> Option<(i32, i32, Vec<u8>)> {
    let (w, h, argb) = pictures
        .iter()
        .filter(|(w, h, data)| *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4)
        .max_by_key(|(w, _, _)| *w)?;
    let rgba = argb.chunks_exact(4).flat_map(|p| [p[1], p[2], p[3], p[0]]).collect();
    Some((*w, *h, rgba))
}

fn read_look(properties: &HashMap<String, OwnedValue>) -> Look {
    let text = |key: &str| {
        properties.get(key).and_then(|v| v.downcast_ref::<&str>().ok().map(String::from)).unwrap_or_default()
    };
    let path = properties
        .get("Menu")
        .and_then(|v| v.downcast_ref::<zbus::zvariant::ObjectPath>().ok().map(|p| p.to_string()))
        .or_else(|| Some(text("Menu")))
        .filter(|m| !m.is_empty() && m != "/");
    let pictures: Vec<(i32, i32, Vec<u8>)> = properties
        .get("IconPixmap")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<(i32, i32, Vec<u8>)>::try_from(v).ok())
        .unwrap_or_default();
    Look {
        id: text("Id"),
        icon: text("IconName"),
        attention_icon: text("AttentionIconName"),
        theme_path: text("IconThemePath"),
        title: text("Title"),
        status: text("Status"),
        menu: path,
        is_menu: properties.get("ItemIsMenu").and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false),
        pixmap: best_pixmap(&pictures),
    }
}

/// A file named `name` (with a picture extension) somewhere under `folder`, a few levels deep.
fn find_icon_file(folder: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    for extension in ["svg", "png"] {
        let file = folder.join(format!("{name}.{extension}"));
        if file.is_file() {
            return Some(file);
        }
    }
    if depth == 0 {
        return None;
    }
    let mut folders: Vec<PathBuf> =
        std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    // The largest pictures first: "64x64" sorts after "22x22" when compared as numbers.
    folders.sort_by_key(|p| {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        std::cmp::Reverse(name.split('x').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0))
    });
    folders.iter().find_map(|f| find_icon_file(f, name, depth - 1))
}

// ---- Menus

/// One line of a program's menu, as `GetLayout` sends it: id, properties, children.
#[derive(Debug, Deserialize, Type, Value)]
pub struct Layout {
    id: i32,
    properties: HashMap<String, OwnedValue>,
    children: Vec<OwnedValue>,
}

/// A menu line from one of the `av` children. Below the first level the line comes still
/// wrapped in its variant, so unwrap it first.
fn layout_of(value: Value<'static>) -> Option<Layout> {
    match value {
        Value::Value(inner) => layout_of(*inner),
        value => Layout::try_from(value).ok(),
    }
}

/// The words of a menu label without the underline that marks its shortcut letter.
pub fn plain_label(label: &str) -> String {
    let mut out = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Turn the menu tree into a flat list; submenus become a heading followed by their items,
/// indented.
pub fn flatten(node: &Layout, depth: usize, out: &mut Vec<serde_json::Value>) {
    for child in &node.children {
        let Some(child) = child.try_clone().ok().and_then(|c| layout_of(Value::from(c))) else { continue };
        let text = |key: &str| {
            child.properties.get(key).and_then(|v| v.downcast_ref::<&str>().ok().map(String::from)).unwrap_or_default()
        };
        let flag = |key: &str, default: bool| {
            child.properties.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(default)
        };
        if !flag("visible", true) {
            continue;
        }
        if text("type") == "separator" {
            out.push(json!({ "separator": true }));
            continue;
        }
        let heading = !child.children.is_empty();
        out.push(json!({
            "id": child.id,
            "label": plain_label(&text("label")),
            "enabled": flag("enabled", true) && !heading,
            "depth": depth,
            "heading": heading,
        }));
        if heading {
            flatten(&child, depth + 1, out);
        }
    }
}

// ---- The watcher

struct Watcher {
    events: Mutex<Sender<Event>>,
    registered: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let _ = self.events.lock().unwrap().send(Event::Register { sender, service });
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.registered.lock().unwrap().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

struct Item {
    key: String,
    /// The name it registered with, and its unique name (":1.42"), which signals come from.
    name: String,
    owner: String,
    path: String,
    look: Look,
    /// The picture file made from its pixels, if any.
    picture: Option<PathBuf>,
}

impl Item {
    /// What its visibility is saved under. Not `key`: that has the bus name, which changes each
    /// time the program starts.
    fn setting(&self) -> &str {
        [&self.look.id, &self.look.title].into_iter().find(|name| !name.is_empty()).unwrap_or(&self.key)
    }
}

struct State {
    bus: Connection,
    items: Vec<Item>,
    registered: Arc<Mutex<Vec<String>>>,
    thread: CxxQtThread<qobject::Tray>,
    pictures: PathBuf,
    made: u64,
}

impl State {
    fn publish(&self) {
        *self.registered.lock().unwrap() = self.items.iter().map(|i| i.key.clone()).collect();
        let known: Vec<_> = self.items.iter().map(|item| json!({
            "key": item.setting(),
            "title": if item.look.title.is_empty() { item.key.clone() } else { item.look.title.clone() },
            "status": item.look.status,
        })).collect();
        let runtime = valkyrie_core::dirs::runtime();
        let snapshot = runtime.join("valkyrie-tray-items");
        let temporary = runtime.join("valkyrie-tray-items.tmp");
        if std::fs::create_dir_all(&runtime).is_ok() {
            let result = (|| -> std::io::Result<()> {
                let mut file = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&temporary)?;
                file.write_all(serde_json::Value::Array(known).to_string().as_bytes())?;
                file.sync_all()?;
                std::fs::rename(&temporary, &snapshot)
            })();
            if let Err(error) = result { eprintln!("could not save tray entries: {error}"); }
        }
        let list: Vec<_> = self
            .items
            .iter()
            .map(|item| {
                let look = &item.look;
                let name = if look.status == "NeedsAttention" && !look.attention_icon.is_empty() {
                    &look.attention_icon
                } else {
                    &look.icon
                };
                let file = if name.starts_with('/') {
                    Some(PathBuf::from(name))
                } else if !name.is_empty() && !look.theme_path.is_empty() {
                    find_icon_file(Path::new(&look.theme_path), name, 3)
                } else {
                    None
                };
                let file = file.or_else(|| item.picture.clone().filter(|_| name.is_empty()));
                let (icon_name, source) = match file {
                    Some(file) => (String::new(), format!("file://{}", file.display())),
                    None if !name.is_empty() => (name.clone(), String::new()),
                    None => ("application-x-executable".to_string(), String::new()),
                };
                // For a name the icon theme turns out not to have.
                let fallback = item.picture.as_ref().map(|file| format!("file://{}", file.display())).unwrap_or_default();
                json!({ "key": item.key, "setting": item.setting(), "iconName": icon_name, "iconSource": source,
                    "fallback": fallback, "title": look.title, "status": look.status, "isMenu": look.is_menu })
            })
            .collect();
        let text = QString::from(serde_json::Value::Array(list).to_string().as_str());
        let _ = self.thread.queue(move |tray| tray.set_items(text));
    }

    fn properties(&self, name: &str, path: &str) -> zbus::Result<HashMap<String, OwnedValue>> {
        let proxy = PropertiesProxy::builder(&self.bus).destination(name.to_string())?.path(path.to_string())?.build()?;
        Ok(proxy.get_all(InterfaceName::try_from(ITEM)?)?)
    }

    fn refresh(&mut self, index: usize) {
        let (name, path) = (self.items[index].name.clone(), self.items[index].path.clone());
        let look = match self.properties(&name, &path) {
            Ok(properties) => read_look(&properties),
            Err(e) => {
                eprintln!("could not read the tray icon of {name}: {e}");
                return;
            }
        };
        // Pixels become a file QML can show; a new name each time, so it is read again.
        if let Some(old) = self.items[index].picture.take() {
            let _ = std::fs::remove_file(old);
        }
        if let Some((w, h, rgba)) = &look.pixmap {
            if let Some(png) = crate::png::encode(*w as u32, *h as u32, rgba) {
                self.made += 1;
                let file = self.pictures.join(format!("{}-{}.png", std::process::id(), self.made));
                if std::fs::create_dir_all(&self.pictures).and_then(|_| std::fs::write(&file, png)).is_ok() {
                    self.items[index].picture = Some(file);
                }
            }
        }
        self.items[index].look = look;
        self.publish();
    }

    fn add(&mut self, sender: &str, service: &str) {
        let (name, path) = match service.strip_prefix('/') {
            Some(_) => (sender.to_string(), service.to_string()),
            None => (service.to_string(), "/StatusNotifierItem".to_string()),
        };
        let key = format!("{name}{path}");
        if self.items.iter().any(|i| i.key == key) {
            return;
        }
        let owner = if name.starts_with(':') {
            name.clone()
        } else {
            DBusProxy::new(&self.bus)
                .ok()
                .and_then(|p| p.get_name_owner(name.as_str().try_into().ok()?).ok())
                .map(|o| o.to_string())
                .unwrap_or_else(|| sender.to_string())
        };
        self.items.push(Item { key: key.clone(), name, owner, path, look: Look::default(), picture: None });
        self.refresh(self.items.len() - 1);
        let _ = self.bus.emit_signal(None::<()>, WATCHER_PATH, WATCHER, "StatusNotifierItemRegistered", &(key,));
    }

    fn remove(&mut self, gone: &str) {
        let (leaving, staying): (Vec<Item>, Vec<Item>) =
            std::mem::take(&mut self.items).into_iter().partition(|i| i.name == gone || i.owner == gone);
        self.items = staying;
        if leaving.is_empty() {
            return;
        }
        for item in leaving {
            if let Some(picture) = item.picture {
                let _ = std::fs::remove_file(picture);
            }
            let _ = self.bus.emit_signal(None::<()>, WATCHER_PATH, WATCHER, "StatusNotifierItemUnregistered", &(item.key,));
        }
        self.publish();
    }

    fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.key == key)
    }

    fn show_menu(&self, key: &str) {
        let Some(item) = self.item(key) else { return };
        let Some(menu) = item.look.menu.clone() else {
            // No menu of its own to describe: ask the program to show one.
            let _ = self.bus.call_method(Some(item.name.as_str()), item.path.as_str(), Some(ITEM), "ContextMenu", &(0i32, 0i32));
            return;
        };
        // Programs may rebuild the menu when told it is about to open.
        let _ = self.bus.call_method(Some(item.name.as_str()), menu.as_str(), Some(MENU), "AboutToShow", &(0i32,));
        let reply = self.bus.call_method(
            Some(item.name.as_str()),
            menu.as_str(),
            Some(MENU),
            "GetLayout",
            &(0i32, -1i32, Vec::<String>::new()),
        );
        let layout = reply.and_then(|r| r.body().deserialize::<(u32, Layout)>());
        let root = match layout {
            Ok((_, root)) => root,
            Err(e) => {
                eprintln!("could not read the menu of {}: {e}", item.name);
                return;
            }
        };
        let mut lines = Vec::new();
        flatten(&root, 0, &mut lines);
        let (key, lines) = (QString::from(key), QString::from(serde_json::Value::Array(lines).to_string().as_str()));
        let _ = self.thread.queue(move |tray| tray.menu_ready(key, lines));
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Register { sender, service } => self.add(&sender, &service),
            Event::Changed { sender, path } => {
                if let Some(index) = self.items.iter().position(|i| i.owner == sender && i.path == path) {
                    self.refresh(index);
                }
            }
            Event::Gone { name } => self.remove(&name),
            Event::Activate(key) => {
                let Some(item) = self.item(&key) else { return };
                if item.look.is_menu {
                    return self.show_menu(&key);
                }
                let done = self.bus.call_method(Some(item.name.as_str()), item.path.as_str(), Some(ITEM), "Activate", &(0i32, 0i32));
                // Some programs have no Activate; show the menu instead.
                if done.is_err() {
                    self.show_menu(&key);
                }
            }
            Event::Menu(key) => self.show_menu(&key),
            Event::Choose(key, id) => {
                let Some(item) = self.item(&key) else { return };
                let Some(menu) = &item.look.menu else { return };
                let _ = self.bus.call_method(
                    Some(item.name.as_str()),
                    menu.as_str(),
                    Some(MENU),
                    "Event",
                    &(id, "clicked", Value::from(0i32), 0u32),
                );
            }
        }
    }
}

fn serve(events: Sender<Event>, inbox: Receiver<Event>, thread: CxxQtThread<qobject::Tray>) -> zbus::Result<()> {
    let registered = Arc::new(Mutex::new(Vec::new()));
    let watcher = Watcher { events: Mutex::new(events.clone()), registered: registered.clone() };
    let bus = zbus::blocking::connection::Builder::session()?.serve_at(WATCHER_PATH, watcher)?.build()?;
    // Take the name over from an older taskbar that is still quitting, or wait in line for it:
    // programs register again when the name changes hands.
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let flags = RequestNameFlags::ReplaceExisting | RequestNameFlags::AllowReplacement;
    if let RequestNameReply::InQueue = bus.request_name_with_flags(WATCHER, flags)? {
        eprintln!("another tray has {WATCHER}; the icons show once it quits");
    }
    let _ = bus.emit_signal(None::<()>, WATCHER_PATH, WATCHER, "StatusNotifierHostRegistered", &());

    // Programs say their icon changed with a signal (NewIcon, NewStatus, NewTitle...).
    let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(ITEM)?.build();
    let changes = MessageIterator::for_match_rule(rule, &bus, None)?;
    let sender = events.clone();
    std::thread::spawn(move || {
        for message in changes.flatten() {
            let header = message.header();
            let (Some(from), Some(path)) = (header.sender(), header.path()) else { continue };
            if sender.send(Event::Changed { sender: from.to_string(), path: path.to_string() }).is_err() {
                return;
            }
        }
    });
    // Forget an icon when its program quits.
    let names = DBusProxy::new(&bus)?;
    let quits = names.receive_name_owner_changed()?;
    let sender = events;
    std::thread::spawn(move || {
        for change in quits {
            let Ok(args) = change.args() else { continue };
            if args.new_owner().is_none() && sender.send(Event::Gone { name: args.name().to_string() }).is_err() {
                return;
            }
        }
    });

    let pictures = valkyrie_core::dirs::runtime().join("valkyrie-tray");
    let _ = std::fs::remove_dir_all(&pictures);
    let mut state = State { bus, items: Vec::new(), registered, thread, pictures, made: 0 };
    state.publish();
    for event in inbox {
        state.handle(event);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largest_picture_becomes_rgba() {
        let small = (1, 1, vec![255, 1, 2, 3]);
        let big = (2, 1, vec![128, 10, 20, 30, 255, 40, 50, 60]);
        let broken = (9, 9, vec![0; 4]);
        assert_eq!(best_pixmap(&[small, big, broken]), Some((2, 1, vec![10, 20, 30, 128, 40, 50, 60, 255])));
        assert_eq!(best_pixmap(&[]), None);
    }

    #[test]
    fn labels_lose_their_shortcut_underline() {
        assert_eq!(plain_label("_Quit"), "Quit");
        assert_eq!(plain_label("Save__as"), "Save_as");
    }

    #[test]
    fn menus_are_flattened() {
        fn node(id: i32, props: &[(&str, Value<'static>)], kids: Vec<Layout>) -> Layout {
            Layout {
                id,
                properties: props.iter().map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.clone()).unwrap())).collect(),
                // As they arrive from D-Bus below the first level: each wrapped in a variant.
                children: kids
                    .into_iter()
                    .map(|k| OwnedValue::try_from(Value::Value(Box::new(Value::from(k)))).unwrap())
                    .collect(),
            }
        }
        let sub = node(5, &[("label", Value::from("Online"))], vec![]);
        let root = node(
            0,
            &[],
            vec![
                node(1, &[("label", Value::from("_Library"))], vec![]),
                node(2, &[("type", Value::from("separator"))], vec![]),
                node(3, &[("label", Value::from("Friends"))], vec![sub]),
                node(4, &[("label", Value::from("Quit")), ("enabled", Value::from(false))], vec![]),
                node(6, &[("label", Value::from("Hidden")), ("visible", Value::from(false))], vec![]),
            ],
        );
        let mut lines = Vec::new();
        flatten(&root, 0, &mut lines);
        assert_eq!(
            serde_json::Value::Array(lines),
            json!([
                { "id": 1, "label": "Library", "enabled": true, "depth": 0, "heading": false },
                { "separator": true },
                { "id": 3, "label": "Friends", "enabled": false, "depth": 0, "heading": true },
                { "id": 5, "label": "Online", "enabled": true, "depth": 1, "heading": false },
                { "id": 4, "label": "Quit", "enabled": false, "depth": 0, "heading": false },
            ])
        );
    }
}
