//! For panels that open and close with the same key or button: running one again closes the
//! copy that is open, or wakes a resident panel daemon over a Unix socket in microseconds.

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    time::Duration,
};

fn socket(name: &str) -> PathBuf {
    crate::dirs::runtime().join(format!("valkyrie-{name}.sock"))
}

/// True if a copy was open and has now been told to close.
pub fn closed_other(name: &str) -> bool {
    UnixStream::connect(socket(name)).is_ok()
}

/// Send a short command to a running panel, returning true if one was listening.
pub fn send(name: &str, message: &str) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket(name)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
    let _ = stream.write_all(message.as_bytes());
    true
}

/// Listen for the next copy: `close` runs, on another thread, each time one starts.
pub fn close_when_run_again(name: &str, close: impl Fn() + Send + 'static) {
    listen(name, move |_| close());
}

/// Maximum bytes read from a single IPC command on a panel socket.
const MAX_MESSAGE: u64 = 4096;

/// Listen for short commands on `name`: `handle` runs, on another thread, for each message.
pub fn listen(name: &str, handle: impl Fn(String) + Send + 'static) {
    use std::os::unix::fs::PermissionsExt;
    let path = socket(name);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
            let mut msg = String::new();
            let _ = stream.take(MAX_MESSAGE).read_to_string(&mut msg);
            handle(msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn send_reaches_a_listener() {
        let name = format!("test-once-{}", std::process::id());
        let (tx, rx) = mpsc::channel();
        listen(&name, move |msg| {
            let _ = tx.send(msg);
        });
        // `listen` binds on its worker thread; wait for the socket before sending so the test
        // checks delivery rather than racing thread startup.
        let path = socket(&name);
        let ready = (0..100).any(|_| {
            if path.exists() {
                true
            } else {
                std::thread::sleep(Duration::from_millis(5));
                false
            }
        });
        assert!(ready, "listener socket was not created");
        assert!(send(&name, "apps"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).as_deref(), Ok("apps"));
        let _ = std::fs::remove_file(socket(&name));
    }
}
