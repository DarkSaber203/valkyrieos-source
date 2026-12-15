//! Notice when a folder's contents change (inotify), so Files can show it at once.

use std::{
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

/// Watches one folder until dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Call `changed` (on a thread of its own) when things appear in, leave or change in `folder`.
/// Many changes close together are told once, after they settle for `settle`.
pub fn watch(folder: &Path, settle: Duration, changed: impl Fn() + Send + 'static) -> Option<Watcher> {
    let name = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: plain system calls with a valid C string; the descriptor is closed by the thread.
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if fd < 0 {
        return None;
    }
    let mask = libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_CLOSE_WRITE
        | libc::IN_ATTRIB
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF;
    // SAFETY: fd is ours and name is a valid C string.
    if unsafe { libc::inotify_add_watch(fd, name.as_ptr(), mask) } < 0 {
        // SAFETY: fd is ours.
        unsafe { libc::close(fd) };
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        let mut pending = false;
        while !stopped.load(Ordering::Relaxed) {
            let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // While changes are pending, wait only as long as they need to settle.
            let wait = if pending { settle.as_millis() as i32 } else { 400 };
            // SAFETY: one valid pollfd.
            let ready = unsafe { libc::poll(&mut poll, 1, wait) };
            if ready > 0 {
                // SAFETY: reading into a buffer we own, of the size given.
                while unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) } > 0 {}
                pending = true;
            } else if ready == 0 && pending {
                pending = false;
                if !stopped.load(Ordering::Relaxed) {
                    changed();
                }
            }
        }
        // SAFETY: fd is ours and no longer used.
        unsafe { libc::close(fd) };
    });
    Some(Watcher { stop })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn changes_are_told_once_they_settle() {
        let root = std::env::temp_dir().join(format!("vk-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let watcher = watch(&root, Duration::from_millis(100), move || {
            seen.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        for n in 0..5 {
            std::fs::write(root.join(format!("{n}")), "x").unwrap();
        }
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(count.load(Ordering::Relaxed), 1);
        drop(watcher);
        let _ = std::fs::remove_dir_all(root);
    }
}
