//! Screen locking (ext-session-lock).
//!
//! The rules, which everything else in Odin follows:
//! * Only the locker Odin starts itself, over a private connection, can see the lock protocol.
//!   Other programs cannot lock, and cannot unlock.
//! * From the moment a lock is requested, only the lock surface is drawn or given input.
//! * Only an unlock request from the locker ends it. If the locker crashes the screen stays
//!   locked and Odin starts a new one.

use std::{
    os::{fd::AsRawFd, unix::net::UnixStream, unix::process::CommandExt},
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    delegate_session_lock,
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::{
        rustix::io::{fcntl_setfd, FdFlags},
        wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    },
    utils::SERIAL_COUNTER,
    wayland::session_lock::{
        LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker,
    },
};

use crate::{handlers::ClientState, state::OdinState};

const RESTART_DELAY: Duration = Duration::from_secs(2);

pub enum Phase {
    Unlocked,
    /// Locked, but the locker has not been told yet: first the screen has to be covered.
    Locking(SessionLocker),
    Locked,
}

pub struct Lock {
    pub manager: SessionLockManagerState,
    pub phase: Phase,
    /// One for each screen.
    pub surfaces: Vec<(Output, LockSurface)>,
    locker: Option<Child>,
    started: Instant,
}

impl Lock {
    pub fn new(manager: SessionLockManagerState) -> Self {
        Lock { manager, phase: Phase::Unlocked, surfaces: Vec::new(), locker: None, started: Instant::now() }
    }
}

impl OdinState {
    pub fn is_locked(&self) -> bool {
        !matches!(self.lock.phase, Phase::Unlocked)
    }

    /// The lock surface of one screen.
    pub fn lock_surface_for(&self, output: &Output) -> Option<WlSurface> {
        self.lock
            .surfaces
            .iter()
            .find(|(o, s)| o == output && s.alive())
            .map(|(_, s)| s.wl_surface().clone())
    }

    /// The surface that has the keyboard while locked: the primary screen's, or any there is.
    /// Only lock surfaces can receive input then.
    pub fn lock_surface(&self) -> Option<WlSurface> {
        self.primary_output().and_then(|o| self.lock_surface_for(&o)).or_else(|| {
            self.lock.surfaces.iter().find(|(_, s)| s.alive()).map(|(_, s)| s.wl_surface().clone())
        })
    }

    /// Keep each lock surface the size of its screen.
    pub fn configure_lock_surfaces(&mut self) {
        for (output, surface) in &self.lock.surfaces {
            let Some(geometry) = self.space.output_geometry(output) else { continue };
            surface.with_pending_state(|state| {
                state.size = Some((geometry.size.w as u32, geometry.size.h as u32).into());
            });
            surface.send_configure();
        }
    }

    fn locker_running(&mut self) -> bool {
        match &mut self.lock.locker {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Start the lock screen. It asks for the lock itself, so it can decline when the user
    /// has no password and could never get back in.
    pub fn start_locker(&mut self) {
        if self.locker_running() {
            return;
        }
        match self.spawn_locker() {
            Ok(child) => self.lock.locker = Some(child),
            Err(e) => tracing::error!("could not start the lock screen: {e}"),
        }
        self.lock.started = Instant::now();
    }

    fn spawn_locker(&mut self) -> std::io::Result<Child> {
        let (ours, theirs) = UnixStream::pair()?;
        let client = ClientState { locker: true, ..Default::default() };
        self.display_handle.insert_client(ours, Arc::new(client))?;

        let mut command = Command::new("valkyrie-lock");
        if self.is_locked() {
            command.arg("--relock");
        }
        command.env("WAYLAND_SOCKET", theirs.as_raw_fd().to_string());
        let fd = theirs.as_raw_fd();
        // SAFETY: only an async-signal-safe fcntl runs between fork and exec, on a descriptor
        // that stays open until spawn() returns.
        unsafe {
            command.pre_exec(move || {
                let fd = std::os::fd::BorrowedFd::borrow_raw(fd);
                fcntl_setfd(fd, FdFlags::empty())?;
                Ok(())
            });
        }
        command.spawn()
    }

    /// Called every turn of the main loop. `covered` means the screen no longer shows
    /// anything but the lock.
    pub fn update_lock(&mut self, covered: bool) {
        if covered && matches!(self.lock.phase, Phase::Locking(_)) {
            if let Phase::Locking(confirmation) = std::mem::replace(&mut self.lock.phase, Phase::Locked) {
                confirmation.lock();
            }
        }
        let running = self.locker_running();
        if self.is_locked() && !running && self.lock.started.elapsed() > RESTART_DELAY {
            tracing::warn!("the lock screen stopped while locked; starting it again");
            self.start_locker();
        }
    }
}

impl SessionLockHandler for OdinState {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.lock.manager
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.lock_surface().is_some() {
            return; // Already locked; dropping the request refuses it.
        }
        self.lock.phase = Phase::Locking(confirmation);
        self.lock.surfaces.clear();
        self.resize_anchor = None;
        self.drag_icon = None;
        self.cursor_status = CursorImageStatus::default_named();
        self.dismiss_popups();
        if let Some(pointer) = self.seat.get_pointer() {
            // Ends any window drag or drag-and-drop in progress.
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), 0);
        }
        self.focus_surface(None);
    }

    fn unlock(&mut self) {
        if !matches!(self.lock.phase, Phase::Locked) {
            return;
        }
        self.lock.phase = Phase::Unlocked;
        self.lock.surfaces.clear();
        let top = self.space.elements().rev().find(|w| Self::is_listed(w)).cloned();
        match top {
            Some(window) => self.focus_window(&window),
            None => self.focus_surface(None),
        }
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        if !self.is_locked() {
            return;
        }
        let Some(output) = Output::from_resource(&output) else { return };
        if let Some(geometry) = self.space.output_geometry(&output) {
            surface.with_pending_state(|state| {
                state.size = Some((geometry.size.w as u32, geometry.size.h as u32).into());
            });
            // A screen plugged in while locked gets its size this way.
            surface.send_configure();
        }
        self.lock.surfaces.retain(|(o, _)| o != &output);
        self.lock.surfaces.push((output, surface));
    }
}

delegate_session_lock!(OdinState);
