//! `NotifyModel`: the notification service. It owns `org.freedesktop.Notifications` on the
//! session bus (through zbus, on zbus's own thread) and tells the page what to show: the
//! pop-ups in the corner and, while it is open, the notification centre.
//!
//! Everything the bus and the page can change is in one `State` behind a mutex; after each
//! change `publish` sends a fresh picture of it to the interface thread.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{mpsc, Arc, Mutex},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{
    config::{self, Settings},
    notices::{self, Closed, Hints, History, Incoming, BUS_NAME, CONTROL, OBJECT_PATH, SHOWN},
    odin, once, run, sound, taskbar,
};
use zbus::zvariant::OwnedValue;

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
        /// The pop-ups on screen, oldest first, as JSON: id, sender, icon, title, body,
        /// critical, actions [[key, words]], clickable, timeout (milliseconds, 0 to stay).
        #[qproperty(QString, popups)]
        /// The history, newest first, as JSON: id, sender, app, icon, title, body, critical, when.
        #[qproperty(QString, history)]
        /// The centre should be open.
        #[qproperty(bool, centre)]
        #[qproperty(bool, quiet)]
        /// "top-right", "top-left", "bottom-right" or "bottom-left".
        #[qproperty(QString, corner)]
        /// Where the taskbar's clock is, as JSON {left, right, above}.
        #[qproperty(QString, spot)]
        /// Optional calendar clock: an IANA zone and its current, localized time.
        #[qproperty(QString, secondary_timezone)]
        #[qproperty(QString, secondary_time)]
        type NotifyModel = super::NotifyRust;

        /// The person closed a pop-up.
        #[qinvokable]
        fn dismiss(self: &NotifyModel, id: u32);
        /// A pop-up's time ran out.
        #[qinvokable]
        fn expire(self: &NotifyModel, id: u32);
        /// A button, or "default" for a click on the notification itself.
        #[qinvokable]
        fn invoke(self: &NotifyModel, id: u32, action: &QString);
        /// Take one out of the history.
        #[qinvokable]
        fn remove(self: &NotifyModel, id: u32);
        #[qinvokable]
        fn remove_app(self: &NotifyModel, app: &QString);
        #[qinvokable]
        fn block_app(self: &NotifyModel, id: u32, blocked: bool);
        #[qinvokable]
        fn keep_app(self: &NotifyModel, id: u32, keep: bool);
        #[qinvokable]
        fn clear(self: &NotifyModel);
        #[qinvokable]
        fn set_do_not_disturb(self: &NotifyModel, on: bool);
        #[qinvokable]
        fn open_centre(self: &NotifyModel);
        #[qinvokable]
        fn close_centre(self: &NotifyModel);
        /// Say "5 min ago" afresh.
        #[qinvokable]
        fn refresh(self: &NotifyModel);
        #[qinvokable]
        fn copy(self: &NotifyModel, text: &QString);
    }

    impl cxx_qt::Threading for NotifyModel {}
    impl cxx_qt::Initialize for NotifyModel {}
}

#[derive(Default)]
pub struct NotifyRust {
    popups: QString,
    history: QString,
    centre: bool,
    quiet: bool,
    corner: QString,
    spot: QString,
    secondary_timezone: QString,
    secondary_time: QString,
    /// In an Arc: the thread handle inside cannot be moved, the model must be.
    service: Option<Arc<Service>>,
}

/// What goes out on the bus, sent by a thread of its own so no handler ever waits on the bus.
enum Signal {
    Closed(u32, Closed),
    Action(u32, String),
}

struct Popup {
    incoming: Incoming,
}

struct State {
    history: History,
    popups: Vec<Popup>,
    centre: bool,
    quiet: bool,
}

#[derive(Clone)]
pub struct Service {
    state: Arc<Mutex<State>>,
    signals: mpsc::Sender<Signal>,
    thread: CxxQtThread<qobject::NotifyModel>,
}

impl Service {
    /// Follow changes to quiet hours and history limits, even while the service is idle.
    fn sync_quiet(&self) {
        let settings = Settings::load();
        let quiet = settings.do_not_disturb_active(odin::fullscreen_focused());
        let changed = {
            let mut state = self.state.lock().unwrap();
            let mut pruned = false;
            if settings.notification_history_days > 0 {
                let cutoff = notices::now() - i64::from(settings.notification_history_days) * 86_400;
                if state.history.notices.iter().any(|n| n.time < cutoff) {
                    state.history.remove(|n| n.time < cutoff);
                    state.history.save();
                    pruned = true;
                }
            }
            if state.quiet == quiet {
                pruned
            } else {
                state.quiet = quiet;
                if quiet {
                    let mut visible = Vec::new();
                    for popup in state.popups.drain(..) {
                        if popup.incoming.notice.urgency >= 2 {
                            visible.push(popup);
                        } else {
                            self.signal(Signal::Closed(popup.incoming.notice.id, Closed::Expired));
                        }
                    }
                    state.popups = visible;
                }
                true
            }
        };
        if changed {
            self.publish();
        }
    }

    /// Send the page what it should show now.
    fn publish(&self) {
        let settings = Settings::load();
        let (popups, history, centre, quiet) = {
            let state = self.state.lock().unwrap();
            let now = notices::now();
            let popups: Vec<_> = state
                .popups
                .iter()
                .map(|p| {
                    let n = &p.incoming.notice;
                    json!({
                        "id": n.id, "sender": n.sender(), "icon": n.icon, "title": n.title, "body": n.body,
                        "critical": n.urgency >= 2,
                        "actions": p.incoming.actions.iter().filter(|(k, _)| k != "default").collect::<Vec<_>>(),
                        "clickable": p.incoming.actions.iter().any(|(k, _)| k == "default"),
                        "timeout": p.incoming.timeout.unwrap_or(0),
                    })
                })
                .collect();
            let history: Vec<_> = state
                .history
                .notices
                .iter()
                .map(|n| {
                    let key = notification_app_key(&n.app_id, &n.app);
                    json!({
                        "id": n.id, "sender": n.sender(), "app": n.app, "icon": n.icon, "title": n.title,
                        "appKey": key, "blocked": settings.notification_blocked_apps.contains(&key),
                        "keeping": !settings.notification_history_off_apps.contains(&key),
                        "body": n.body, "critical": n.urgency >= 2, "when": notices::when(n.time, now),
                    })
                })
                .collect();
            (json!(popups).to_string(), json!(history).to_string(), state.centre, state.quiet)
        };
        let corner = settings.popup_corner;
        let configured_zone = if centre { settings.calendar_second_timezone } else { String::new() };
        let secondary_time = if configured_zone.is_empty() {
            String::new()
        } else {
            run::time_in_zone(&configured_zone, settings.clock_24h).unwrap_or_default()
        };
        let secondary_timezone = if secondary_time.is_empty() { String::new() } else { configured_zone };
        let _ = self.thread.queue(move |mut model| {
            model.as_mut().set_corner(QString::from(corner.as_str()));
            model.as_mut().set_quiet(quiet);
            model.as_mut().set_popups(QString::from(popups.as_str()));
            model.as_mut().set_history(QString::from(history.as_str()));
            model.as_mut().set_secondary_timezone(QString::from(secondary_timezone.as_str()));
            model.as_mut().set_secondary_time(QString::from(secondary_time.as_str()));
            model.as_mut().set_centre(centre);
        });
    }

    fn signal(&self, signal: Signal) {
        let _ = self.signals.send(signal);
    }

    /// Take a pop-up off the screen; true if it was there.
    fn close_popup(state: &mut State, id: u32) -> bool {
        let before = state.popups.len();
        state.popups.retain(|p| p.incoming.notice.id != id);
        state.popups.len() != before
    }

    fn receive(&self, mut incoming: Incoming) -> u32 {
        self.sync_quiet();
        let settings = Settings::load();
        let app_key = notification_app_key(&incoming.notice.app_id, &incoming.notice.app);
        incoming.notice.urgency = effective_urgency(
            incoming.notice.urgency,
            settings.notification_priority.get(&app_key).copied(),
        );
        let critical = incoming.notice.urgency >= 2;
        let popups_enabled = !settings.notification_popup_off_apps.contains(&app_key);
        let sounds_enabled = !settings.notification_sound_off_apps.contains(&app_key);
        let app_blocked = settings.notification_blocked_apps.contains(&app_key);
        let id = {
            let mut state = self.state.lock().unwrap();
            let centre = state.centre;
            let quiet = state.quiet;
            let keep = settings.keep_notifications && !settings.notification_history_off_apps.contains(&app_key);
            let stored = keep && !incoming.transient;
            let id = state.history.receive(&mut incoming, keep, centre);
            // A replacement takes the old one's place without a "closed" message.
            Service::close_popup(&mut state, id);
            if should_play_sound(quiet, sounds_enabled, critical, incoming.quiet, app_blocked) {
                sound::play(notices::sound_for(incoming.notice.urgency));
            }
            if should_show_popup(quiet, popups_enabled, critical, app_blocked) {
                // Transient and history-excluded messages never appear in the centre.
                if !centre || !stored {
                    if incoming.timeout == Some(0) {
                        incoming.timeout = (!critical).then(|| u64::from(settings.popup_seconds) * 1000);
                    }
                    while state.popups.len() >= SHOWN {
                        let oldest = state.popups.remove(0).incoming.notice.id;
                        self.signal(Signal::Closed(oldest, Closed::Expired));
                    }
                    state.popups.push(Popup { incoming });
                }
            }
            state.history.save();
            id
        };
        self.publish();
        id
    }

    fn closed(&self, id: u32, reason: Closed) {
        let shown = {
            let mut state = self.state.lock().unwrap();
            let shown = Service::close_popup(&mut state, id);
            if reason == Closed::Dismissed && state.history.mark_read(|n| n.id == id) {
                state.history.save();
            }
            shown
        };
        if shown {
            self.signal(Signal::Closed(id, reason));
        }
        self.publish();
    }

    fn invoke(&self, id: u32, action: &str) {
        let entry = {
            let state = self.state.lock().unwrap();
            state.popups.iter().find(|p| p.incoming.notice.id == id).map(|p| p.incoming.desktop_entry.clone())
        };
        self.signal(Signal::Action(id, action.to_string()));
        // Bring up the window it came from, if it is waiting behind others.
        if let Some(entry) = entry.filter(|e| action == "default" && !e.is_empty()) {
            let waiting = odin::windows().into_iter().any(|w| w.app_id.eq_ignore_ascii_case(&entry) && !w.focused);
            if waiting {
                odin::activate(&entry);
            }
        }
    }

    /// Resolve the sender from the service's own data. Never take arbitrary rule keys from QML.
    fn edit_app(&self, id: u32, edit: impl FnOnce(&mut Settings, String)) {
        let key = {
            let state = self.state.lock().unwrap();
            state.history.notices.iter()
                .chain(state.popups.iter().map(|p| &p.incoming.notice))
                .find(|n| n.id == id)
                .map(|n| notification_app_key(&n.app_id, &n.app))
        };
        if let Some(key) = key {
            config::update(|settings| edit(settings, key));
            self.publish();
        }
    }

    fn remove(&self, wanted: impl Fn(&notices::Notice) -> bool) {
        let gone = {
            let mut state = self.state.lock().unwrap();
            let gone = state.history.remove(wanted);
            let shown: Vec<u32> = gone.iter().copied().filter(|id| Service::close_popup(&mut state, *id)).collect();
            state.history.save();
            shown
        };
        for id in gone {
            self.signal(Signal::Closed(id, Closed::Dismissed));
        }
        self.publish();
    }

    fn close_all_popups(&self, state: &mut State, reason: Closed) {
        for popup in state.popups.drain(..) {
            self.signal(Signal::Closed(popup.incoming.notice.id, reason));
        }
    }

    fn clear(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.history.remove(|_| true);
            self.close_all_popups(&mut state, Closed::Dismissed);
            state.history.save();
        }
        self.publish();
    }

    fn set_do_not_disturb(&self, on: bool) {
        let fullscreen = odin::fullscreen_focused();
        config::update(|s| {
            // Turning it off also stops whichever rule holds it on (fullscreen or the schedule).
            if on != s.do_not_disturb_active(fullscreen) {
                s.toggle_do_not_disturb(fullscreen);
            }
        });
        self.sync_quiet();
        self.publish();
    }

    fn toggle_do_not_disturb(&self) {
        let fullscreen = odin::fullscreen_focused();
        config::update(|s| s.toggle_do_not_disturb(fullscreen));
        self.sync_quiet();
        self.publish();
    }

    fn set_centre(&self, open: bool) {
        {
            let mut state = self.state.lock().unwrap();
            if state.centre == open {
                return;
            }
            state.centre = open;
            if open {
                // Only hide pop-ups that are also in history.
                let saved: Vec<_> = state.history.notices.iter().map(|n| n.id).collect();
                state.popups.retain(|popup| {
                    let id = popup.incoming.notice.id;
                    let keep = !saved.contains(&id);
                    if !keep {
                        self.signal(Signal::Closed(id, Closed::Expired));
                    }
                    keep
                });
                // Only one taskbar panel at a time.
                once::send("quick", "close");
                once::send("launcher", "close");
                if state.history.mark_read(|_| true) {
                    state.history.save();
                }
            }
        }
        self.publish();
    }

    fn toggle_centre(&self) {
        let open = self.state.lock().unwrap().centre;
        self.set_centre(!open);
    }
}

/// Stable key shared by the service and the notification settings page.
pub fn notification_app_key(app_id: &str, app_name: &str) -> String {
    let candidate = if app_id.is_empty() { app_name } else { app_id };
    let safe: String = candidate
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        .map(char::from)
        .take(128)
        .collect();
    if safe.is_empty() { "unknown".into() } else { safe }
}

fn should_show_popup(do_not_disturb: bool, app_popups: bool, critical: bool, app_blocked: bool) -> bool {
    !app_blocked && ((!do_not_disturb && app_popups) || critical)
}

fn should_play_sound(
    do_not_disturb: bool,
    app_sounds: bool,
    critical: bool,
    notification_quiet: bool,
    app_blocked: bool,
) -> bool {
    !app_blocked && !notification_quiet && app_sounds && (!do_not_disturb || critical)
}

fn effective_urgency(original: u8, override_value: Option<u8>) -> u8 {
    override_value.unwrap_or(original).min(2)
}

#[cfg(test)]
mod tests {
    use super::{effective_urgency, notification_app_key, should_play_sound, should_show_popup};

    #[test]
    fn notification_preferences_use_safe_stable_keys() {
        assert_eq!(notification_app_key("org.example.Mail", "Mail"), "org.example.Mail");
        assert_eq!(notification_app_key("", "Calendar app"), "Calendarapp");
        assert_eq!(notification_app_key("", ""), "unknown");
    }

    #[test]
    fn per_app_popup_and_sound_preferences_are_independent() {
        // Turning off an app's pop-ups must not silence its sound.
        assert!(!should_show_popup(false, false, false, false));
        assert!(should_play_sound(false, true, false, false, false));
        // Muting only sound must leave the pop-up visible.
        assert!(should_show_popup(false, true, false, false));
        assert!(!should_play_sound(false, false, false, false, false));
        // DND suppresses ordinary notifications, while critical alerts still pass through.
        assert!(!should_show_popup(true, true, false, false));
        assert!(should_show_popup(true, false, true, false));
        assert!(!should_play_sound(true, true, false, false, false));
        assert!(should_play_sound(true, true, true, false, false));
        assert!(!should_play_sound(false, true, true, true, false));
        // A master block suppresses even critical presentation and sound, without dropping history.
        assert!(!should_show_popup(false, true, true, true));
        assert!(!should_play_sound(false, true, true, false, true));
    }

    #[test]
    fn per_app_priority_overrides_the_sender_urgency() {
        assert_eq!(effective_urgency(1, None), 1);
        assert_eq!(effective_urgency(2, Some(0)), 0);
        assert_eq!(effective_urgency(0, Some(2)), 2);
        assert_eq!(effective_urgency(1, Some(9)), 2);
    }
}

fn hint_string(hints: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    hints.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).map(String::from)
}

fn hints(hints: &HashMap<String, OwnedValue>) -> Hints {
    let flag = |key: &str| hints.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false);
    Hints {
        // The standard says a byte; some programs send another kind of number.
        urgency: hints.get("urgency").and_then(|v| {
            v.downcast_ref::<u8>().ok().or_else(|| v.downcast_ref::<i32>().ok().and_then(|n| u8::try_from(n).ok()))
                .or_else(|| v.downcast_ref::<u32>().ok().and_then(|n| u8::try_from(n).ok()))
        }),
        desktop_entry: hint_string(hints, "desktop-entry"),
        image_path: hint_string(hints, "image-path").or_else(|| hint_string(hints, "image_path")),
        category: hint_string(hints, "category"),
        suppress_sound: flag("suppress-sound"),
        transient: flag("transient"),
    }
}

/// The standard interface.
struct Freedesktop {
    service: Service,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Freedesktop {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let incoming = notices::incoming(
            &app_name,
            replaces_id,
            &app_icon,
            &summary,
            &body,
            &actions,
            self::hints(&hints),
            expire_timeout,
            notices::now(),
        );
        self.service.receive(incoming)
    }

    fn close_notification(&self, id: u32) {
        let shown = Service::close_popup(&mut self.service.state.lock().unwrap(), id);
        if shown {
            self.service.signal(Signal::Closed(id, Closed::Withdrawn));
            self.service.publish();
        }
    }

    fn get_capabilities(&self) -> Vec<String> {
        ["body", "actions", "persistence"].map(String::from).to_vec()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        ("valkyrie-notify".into(), "ValkyrieOS".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &zbus::object_server::SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &zbus::object_server::SignalEmitter<'_>, id: u32, action: &str) -> zbus::Result<()>;
}

/// Our own: for the taskbar's clock, Quick Settings, Settings and `valkyrie-notify toggle`.
struct Control {
    service: Service,
}

#[zbus::interface(name = "org.valkyrieos.Notifications")]
impl Control {
    fn toggle(&self) {
        self.service.toggle_centre();
    }

    fn close_centre(&self) {
        self.service.set_centre(false);
    }

    fn clear(&self) {
        self.service.clear();
    }

    fn toggle_do_not_disturb(&self) {
        self.service.toggle_do_not_disturb();
    }
}

/// Own the name and answer on the bus. Ends the program if another service has the name.
fn serve(service: Service, outbox: mpsc::Receiver<Signal>) {
    let built = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(OBJECT_PATH, Freedesktop { service: service.clone() }))
        .and_then(|b| b.serve_at(OBJECT_PATH, Control { service: service.clone() }))
        .and_then(|b| b.build());
    let bus = match built {
        Ok(bus) => bus,
        Err(e) => {
            eprintln!("could not reach the session bus: {e}");
            run::leave(1);
        }
    };
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    match bus.request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        _ => {
            eprintln!("another notification service is already running");
            run::leave(0);
        }
    }
    for signal in outbox {
        let sent = match signal {
            Signal::Closed(id, reason) => {
                bus.emit_signal(None::<()>, OBJECT_PATH, BUS_NAME, "NotificationClosed", &(id, reason as u32))
            }
            Signal::Action(id, action) => bus.emit_signal(None::<()>, OBJECT_PATH, BUS_NAME, "ActionInvoked", &(id, action)),
        };
        if let Err(e) = sent {
            eprintln!("could not send a notification signal: {e}");
        }
    }
}

/// Ask the running service to do something: "Toggle", "Clear" or "ToggleDoNotDisturb".
pub fn control(method: &str) -> zbus::Result<()> {
    let bus = zbus::blocking::Connection::session()?;
    bus.call_method(Some(BUS_NAME), OBJECT_PATH, Some(CONTROL), method, &())?;
    Ok(())
}

impl cxx_qt::Initialize for qobject::NotifyModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let history = History::load();
        notices::publish_unread(history.unread());
        let (signals, outbox) = mpsc::channel();
        let service = Service {
            state: Arc::new(Mutex::new(State {
                history,
                popups: Vec::new(),
                centre: false,
                quiet: Settings::load().do_not_disturb_active(odin::fullscreen_focused()),
            })),
            signals,
            thread: self.qt_thread(),
        };
        let settings = Settings::load();
        self.as_mut().set_corner(QString::from(settings.popup_corner.as_str()));
        self.as_mut().set_quiet(settings.do_not_disturb_active(odin::fullscreen_focused()));
        let bus = service.clone();
        std::thread::spawn(move || serve(bus, outbox));
        let fullscreen_watch = service.clone();
        std::thread::spawn(move || loop {
            fullscreen_watch.sync_quiet();
            std::thread::sleep(std::time::Duration::from_millis(500));
        });
        let sock = service.clone();
        once::listen("notify", move |cmd| match cmd.trim() {
            "close" => sock.set_centre(false),
            "clear" => sock.clear(),
            "toggle" | "" => {
                if let Some(spot) = taskbar::spot("clock") {
                    let spot = json!({ "left": spot.left, "right": spot.right, "above": spot.above }).to_string();
                    let _ = sock.thread.queue(move |model| model.set_spot(QString::from(spot.as_str())));
                }
                sock.toggle_centre();
            }
            _ => {}
        });
        service.publish();
        self.as_mut().rust_mut().get_mut().service = Some(Arc::new(service));
        self.refresh();
    }
}

impl qobject::NotifyModel {
    fn with(&self, act: impl FnOnce(&Service)) {
        if let Some(service) = &self.service {
            act(service);
        }
    }

    fn dismiss(&self, id: u32) {
        self.with(|s| s.closed(id, Closed::Dismissed));
    }

    fn expire(&self, id: u32) {
        self.with(|s| s.closed(id, Closed::Expired));
    }

    fn invoke(&self, id: u32, action: &QString) {
        let action = action.to_string();
        self.with(|s| s.invoke(id, &action));
    }

    fn remove(&self, id: u32) {
        self.with(|s| s.remove(|n| n.id == id));
    }

    fn remove_app(&self, app: &QString) {
        let app = app.to_string();
        self.with(|s| s.remove(|n| notification_app_key(&n.app_id, &n.app) == app));
    }

    fn block_app(&self, id: u32, blocked: bool) {
        self.with(|s| s.edit_app(id, |settings, key| {
            settings.notification_blocked_apps.retain(|k| k != &key);
            if blocked { settings.notification_blocked_apps.push(key); }
        }));
    }

    fn keep_app(&self, id: u32, keep: bool) {
        self.with(|s| s.edit_app(id, |settings, key| {
            settings.notification_history_off_apps.retain(|k| k != &key);
            if !keep { settings.notification_history_off_apps.push(key); }
        }));
    }

    fn clear(&self) {
        self.with(Service::clear);
    }

    fn set_do_not_disturb(&self, on: bool) {
        self.with(|s| s.set_do_not_disturb(on));
    }

    fn open_centre(&self) {
        self.with(|s| s.set_centre(true));
    }

    fn close_centre(&self) {
        self.with(|s| s.set_centre(false));
    }

    fn refresh(&self) {
        self.with(Service::publish);
        // The clock may have moved (another screen, another size).
        if let Some(spot) = taskbar::spot("clock") {
            let spot = json!({ "left": spot.left, "right": spot.right, "above": spot.above }).to_string();
            let _ = self.qt_thread().queue(move |model| model.set_spot(QString::from(spot.as_str())));
        }
    }

    fn copy(&self, text: &QString) {
        run::start("wl-copy", &["--", text.to_string().trim()]);
    }
}
