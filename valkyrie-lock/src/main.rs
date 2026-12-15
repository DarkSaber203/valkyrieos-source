//! The lock screen. Odin starts it (Super+L) and gives it a private connection; nothing else
//! can lock or unlock the session. If it dies, Odin keeps the screen locked and starts it again.

mod draw;
mod pam;

use std::{
    ffi::{CStr, CString},
    io::Read,
    process::ExitCode,
    time::{Duration, Instant},
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            channel,
            timer::{TimeoutAction, Timer},
            EventLoop,
        },
        calloop_wayland_source::WaylandSource,
        client::{
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_seat, wl_shm, wl_surface},
            Connection, QueueHandle,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        Capability, SeatHandler, SeatState,
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use valkyrie_core::{run as core_run, session::Session, sound};

const PASSWORD_SERVICE: &str = "valkyrie-lock";
const FINGERPRINT_SERVICE: &str = "valkyrie-lock-fingerprint";
const LONGEST_PASSWORD: usize = 256;
const SHAKE: Duration = Duration::from_millis(450);

/// Sideways offset this far into a shake: three swings, each smaller than the last.
fn shake_offset(elapsed: Duration) -> f64 {
    let t = elapsed.as_secs_f64() / SHAKE.as_secs_f64();
    if t >= 1.0 {
        return 0.0;
    }
    (t * 3.0 * std::f64::consts::TAU).sin() * 18.0 * (1.0 - t)
}

/// Login name for the current UID, reading passwd directly rather than through GLib.
fn current_user() -> String {
    // SAFETY: getuid() is always safe; getpwuid() returns either null or a valid passwd pointer
    // owned by libc (called once on the main thread before spawning worker threads).
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_name.is_null() {
            return CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned();
        }
    }
    std::env::var("USER").unwrap_or_else(|_| "user".into())
}

enum Answer {
    Password(bool),
    Fingerprint,
    Media(String),
}

struct Screen {
    output: wl_output::WlOutput,
    surface: SessionLockSurface,
    size: Option<(u32, u32)>,
}

struct Locker {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    seats: SeatState,
    shm: Shm,
    pool: SlotPool,
    lock: Option<SessionLock>,
    screens: Vec<Screen>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    painter: draw::Painter,
    answers: channel::Sender<Answer>,
    user: String,
    password: String,
    message: &'static str,
    media: String,
    failed: bool,
    checking: bool,
    caps_lock: bool,
    control: bool,
    fingerprint: bool,
    confirmed: bool,
    shaking: Option<Instant>,
    authenticated: bool,
    finished: Option<bool>,
}

/// Overwrite a password before forgetting it.
fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: a valid, exclusive reference to one byte.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

impl Drop for Locker {
    fn drop(&mut self) {
        self.clear_password();
    }
}

impl Locker {
    fn clear_password(&mut self) {
        // Zero the full allocated buffer (including any spare capacity from BackSpace).
        let cap = self.password.capacity();
        // SAFETY: zeroing bytes within 0..cap and clearing len to 0 leaves valid UTF-8.
        unsafe {
            let vec = self.password.as_mut_vec();
            let ptr = vec.as_mut_ptr();
            for i in 0..cap {
                std::ptr::write_volatile(ptr.add(i), 0);
            }
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
            vec.clear();
        }
    }

    fn check_password(&mut self) {
        if self.checking || self.password.is_empty() {
            return;
        }
        let secret = CString::new(self.password.as_bytes());
        self.clear_password();
        let Ok(secret) = secret else { return };
        self.checking = true;
        self.failed = false;
        self.message = "Checking…";
        let (user, answers) = (self.user.clone(), self.answers.clone());
        std::thread::spawn(move || {
            let right = pam::authenticate(PASSWORD_SERVICE, &user, &secret);
            wipe(&mut secret.into_bytes());
            let _ = answers.send(Answer::Password(right));
        });
    }

    fn answered(&mut self, answer: Answer) {
        match answer {
            Answer::Media(media) => {
                if self.media != media {
                    self.media = media;
                    self.redraw();
                }
                return;
            }
            Answer::Fingerprint | Answer::Password(true) => self.authenticated = true,
            Answer::Password(false) => {
                self.checking = false;
                self.failed = true;
                self.message = "Wrong password. Try again.";
                self.shaking = Some(Instant::now());
                sound::play("dialog-error");
                self.redraw();
            }
        }
        self.unlock_if_ready();
    }

    /// The only way out: the right password or finger, after the compositor confirmed the lock.
    fn unlock_if_ready(&mut self) {
        if self.authenticated && self.confirmed {
            if let Some(lock) = self.lock.take() {
                lock.unlock();
                self.finished = Some(true);
                sound::play("screen-unlock");
            }
        }
    }

    fn add_screen(&mut self, qh: &QueueHandle<Self>, output: &wl_output::WlOutput) {
        let Some(lock) = &self.lock else { return };
        let surface = self.compositor.create_surface(qh);
        let surface = lock.create_lock_surface(surface, output, qh);
        self.screens.push(Screen { output: output.clone(), surface, size: None });
    }

    fn redraw(&mut self) {
        let view = draw::View {
            user: &self.user,
            length: self.password.chars().count(),
            message: self.message,
            failed: self.failed,
            caps_lock: self.caps_lock,
            fingerprint: self.fingerprint,
            media: &self.media,
            shift: self.shaking.map_or(0.0, |start| shake_offset(start.elapsed())),
        };
        for screen in &self.screens {
            let Some((width, height)) = screen.size else { continue };
            let Some(data) = self.painter.paint(width, height, &view) else { continue };
            let (width, height) = (width as i32, height as i32);
            let Ok((buffer, canvas)) = self.pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)
            else {
                continue;
            };
            canvas.copy_from_slice(&data);
            let surface = screen.surface.wl_surface();
            if buffer.attach_to(surface).is_ok() {
                surface.damage_buffer(0, 0, width, height);
                surface.commit();
            }
        }
    }
}

impl SessionLockHandler for Locker {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.confirmed = true;
        sound::play("screen-lock");
        self.unlock_if_ready();
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        // Refused, for instance because another lock screen is already showing.
        self.finished = Some(false);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        for screen in &mut self.screens {
            if screen.surface.wl_surface() == surface.wl_surface() {
                screen.size = Some(configure.new_size);
            }
        }
        self.redraw();
    }
}

impl KeyboardHandler for Locker {
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, event: KeyEvent) {
        match event.keysym {
            Keysym::Return | Keysym::KP_Enter => self.check_password(),
            Keysym::Escape => self.clear_password(),
            Keysym::u if self.control => self.clear_password(),
            Keysym::BackSpace if self.control => self.clear_password(),
            Keysym::BackSpace => {
                if let Some(ch) = self.password.pop() {
                    let old_len = self.password.len();
                    let removed = ch.len_utf8();
                    // SAFETY: bytes in old_len..old_len+removed are within allocated capacity.
                    unsafe {
                        let ptr = self.password.as_mut_vec().as_mut_ptr();
                        for i in 0..removed {
                            std::ptr::write_volatile(ptr.add(old_len + i), 0);
                        }
                        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
                    }
                }
            }
            _ => {
                let typed = event.utf8.unwrap_or_default();
                for character in typed.chars().filter(|c| !c.is_control()) {
                    // Staying within the reserved space avoids leaving copies behind.
                    if self.password.len() + character.len_utf8() <= LONGEST_PASSWORD {
                        self.password.push(character);
                    }
                }
            }
        }
        if !self.checking && !self.password.is_empty() {
            self.message = "";
            self.failed = false;
        }
        self.redraw();
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: u32,
    ) {
        self.control = modifiers.ctrl;
        if self.caps_lock != modifiers.caps_lock {
            self.caps_lock = modifiers.caps_lock;
            self.redraw();
        }
    }

    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32) {}
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
}

impl SeatHandler for Locker {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl CompositorHandler for Locker {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for Locker {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_screen(qh, &output);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.screens.retain(|s| s.output != output);
    }
}

impl ShmHandler for Locker {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Locker {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_compositor!(Locker);
smithay_client_toolkit::delegate_output!(Locker);
smithay_client_toolkit::delegate_session_lock!(Locker);
smithay_client_toolkit::delegate_shm!(Locker);
smithay_client_toolkit::delegate_seat!(Locker);
smithay_client_toolkit::delegate_keyboard!(Locker);
smithay_client_toolkit::delegate_registry!(Locker);

/// False when `passwd -S` says no password could ever unlock this account.
fn can_unlock(status: &str) -> bool {
    !matches!(status.split_whitespace().nth(1), Some("L" | "LK" | "NP"))
}

fn service_installed(name: &str) -> bool {
    ["/etc/pam.d", "/usr/lib/pam.d"].iter().any(|dir| std::path::Path::new(dir).join(name).exists())
}

fn has_fingerprint(user: &str) -> bool {
    core_run::output("fprintd-list", &[user]).is_some_and(|list| list.contains(" - #"))
}

/// Read only a bounded, single-line MPRIS label. Player metadata is untrusted input and is only
/// queried when the owner has opted in to showing it on the lock screen.
fn player_label() -> String {
    let Ok(mut child) = std::process::Command::new("playerctl")
        .args(["metadata", "--format", "{{artist}} — {{title}}"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let Some(stdout) = child.stdout.take() else { return String::new() };
    let mut bytes = Vec::with_capacity(512);
    if stdout.take(4096).read_to_end(&mut bytes).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return String::new();
    }
    if bytes.len() >= 4096 {
        let _ = child.kill();
    }
    let _ = child.wait();
    String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| !c.is_control())
        .take(72)
        .collect::<String>()
        .trim()
        .to_string()
}

fn run(user: String) -> Result<bool, Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&connection)?;
    let qh: QueueHandle<Locker> = queue.handle();
    let mut event_loop: EventLoop<Locker> = EventLoop::try_new()?;
    let (answers, answered) = channel::channel();
    let media_card = Session::load().lock_media_card;

    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new(1280 * 800 * 4, &shm)?;
    let lock_state = SessionLockState::new(&globals, &qh);
    // Never fall back to PAM's default rules for the fingerprint check.
    let fingerprint = service_installed(FINGERPRINT_SERVICE) && has_fingerprint(&user);
    let mut locker = Locker {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)?,
        seats: SeatState::new(&globals, &qh),
        shm,
        pool,
        lock: Some(lock_state.lock(&qh)?),
        screens: Vec::new(),
        keyboard: None,
        painter: draw::Painter::new(&user),
        answers: answers.clone(),
        user: user.clone(),
        password: String::with_capacity(LONGEST_PASSWORD),
        message: "",
        media: String::new(),
        failed: false,
        checking: false,
        caps_lock: false,
        control: false,
        fingerprint,
        confirmed: false,
        shaking: None,
        authenticated: false,
        finished: None,
    };

    // The fingerprint reader runs alongside the password box in a helper subprocess so libpam
    // is never invoked concurrently across two threads in the same address space.
    let fp_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fp_child: std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    if fingerprint {
        let fingerprint_answers = answers.clone();
        let stop = std::sync::Arc::clone(&fp_stop);
        let child_slot = std::sync::Arc::clone(&fp_child);
        if let Ok(exe) = std::env::current_exe() {
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let spawned = std::process::Command::new(&exe)
                        .arg("--fingerprint-helper")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                    if let Ok(child) = spawned {
                        let pid = child.id();
                        if let Ok(mut slot) = child_slot.lock() {
                            *slot = Some(child);
                        }
                        // Wait on the child outside the lock via polling/wait by taking it back.
                        let ok = loop {
                            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                                if let Ok(mut slot) = child_slot.lock() {
                                    if let Some(mut c) = slot.take() {
                                        let _ = c.kill();
                                        let _ = c.wait();
                                    }
                                }
                                return;
                            }
                            let done = if let Ok(mut slot) = child_slot.lock() {
                                match slot.as_mut() {
                                    Some(c) if c.id() == pid => match c.try_wait() {
                                        Ok(Some(status)) => {
                                            slot.take();
                                            Some(status.success())
                                        }
                                        Ok(None) => None,
                                        Err(_) => {
                                            slot.take();
                                            Some(false)
                                        }
                                    },
                                    _ => Some(false),
                                }
                            } else {
                                Some(false)
                            };
                            if let Some(matched) = done {
                                break matched;
                            }
                            std::thread::sleep(Duration::from_millis(120));
                        };
                        if ok {
                            let _ = fingerprint_answers.send(Answer::Fingerprint);
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
    }

    event_loop.handle().insert_source(answered, |event, _, locker| {
        if let channel::Event::Msg(answer) = event {
            locker.answered(answer);
        }
    })?;
    if media_card {
        let media_answers = answers.clone();
        std::thread::spawn(move || {
            let mut previous = String::new();
            loop {
                let current = player_label();
                if current != previous {
                    previous.clone_from(&current);
                    if media_answers.send(Answer::Media(current)).is_err() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    // Redraws the shake; otherwise it only looks now and then.
    event_loop.handle().insert_source(Timer::immediate(), |_, _, locker| {
        let Some(start) = locker.shaking else {
            return TimeoutAction::ToDuration(Duration::from_millis(50));
        };
        if start.elapsed() >= SHAKE {
            locker.shaking = None;
        }
        locker.redraw();
        TimeoutAction::ToDuration(Duration::from_millis(16))
    })?;
    // Keeps the clock current.
    event_loop.handle().insert_source(Timer::from_duration(Duration::from_secs(5)), |_, _, locker| {
        locker.redraw();
        TimeoutAction::ToDuration(Duration::from_secs(5))
    })?;
    WaylandSource::new(connection.clone(), queue).insert(event_loop.handle())?;

    loop {
        event_loop.dispatch(None, &mut locker)?;
        if let Some(unlocked) = locker.finished {
            fp_stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut slot) = fp_child.lock() {
                if let Some(mut child) = slot.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            // Make sure the unlock reaches Odin before the connection closes.
            connection.roundtrip()?;
            return Ok(unlocked);
        }
    }
}

fn main() -> ExitCode {
    let user = current_user();
    if std::env::args().any(|a| a == "--fingerprint-helper") {
        if service_installed(FINGERPRINT_SERVICE) && pam::authenticate(FINGERPRINT_SERVICE, &user, c"") {
            return ExitCode::SUCCESS;
        }
        return ExitCode::FAILURE;
    }
    // "--relock": the screen is already locked, so there is nothing to refuse.
    let relock = std::env::args().any(|a| a == "--relock");
    if !relock && !service_installed(PASSWORD_SERVICE) {
        // Without its rules PAM would refuse every password.
        core_run::notify("Screen not locked", "The lock screen's password rules are not installed.");
        return ExitCode::FAILURE;
    }
    if !relock && core_run::output("passwd", &["-S", &user]).is_some_and(|status| !can_unlock(&status)) {
        let help = format!("Your account has no password, so you could not unlock it. Set one with: sudo passwd {user}");
        core_run::start("notify-send", &["-t", "15000", "Screen not locked", &help]);
        std::thread::sleep(Duration::from_millis(500));
        return ExitCode::FAILURE;
    }
    match run(user) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("lock screen failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_refuses_accounts_that_cannot_unlock() {
        assert!(can_unlock("thor P 2026-01-01 0 99999 7 -1"));
        assert!(can_unlock("thor PS 2026-01-01 0 99999 7 -1"));
        assert!(!can_unlock("liveuser L 2026-01-01 0 99999 7 -1"));
        assert!(!can_unlock("liveuser NP 2026-01-01 0 99999 7 -1"));
    }

    #[test]
    fn shake_swings_and_comes_to_rest() {
        assert_eq!(shake_offset(Duration::ZERO), 0.0);
        assert!(shake_offset(Duration::from_millis(37)) > 10.0);
        assert_eq!(shake_offset(SHAKE), 0.0);
        assert_eq!(shake_offset(Duration::from_secs(60)), 0.0);
    }

    #[test]
    fn wiping_leaves_only_zeros() {
        let mut secret = *b"hunter2";
        wipe(&mut secret);
        assert_eq!(secret, [0; 7]);
    }

    #[test]
    fn unknown_service_never_authenticates() {
        assert!(!pam::authenticate("valkyrie-no-such-service", "nobody", c"wrong"));
    }
}
