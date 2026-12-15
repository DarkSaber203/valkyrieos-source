//! One shell (or command) in a pseudo-terminal, and the terminal state it draws into.
//!
//! `alacritty_terminal` does the work: it starts the program on a new pseudo-terminal, reads
//! its output on a thread of its own and keeps the screen and the scrollback. A session only
//! passes on what the window has to know (`Note`), and answers on the spot the questions a
//! program asks the terminal (where the cursor is, what colour something is), so a program
//! that asks never waits for the window.

use std::{
    borrow::Cow,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::Dimensions,
    sync::FairMutex,
    term::{Config, Term},
    tty,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::palette;

pub type Id = u64;

/// What a session tells the window.
#[derive(Debug, Clone)]
pub enum Note {
    /// Something on the screen changed. Sent once until the window has drawn it (`seen`).
    Changed,
    /// The program named itself (OSC 0 or 2); `None` when it asked for the name to go back.
    Title(Option<String>),
    /// The program ended (its exit code, when it has one; read by the tests).
    Exited(#[cfg_attr(not(test), allow(dead_code))] Option<i32>),
    /// The program asked to put text on the clipboard (OSC 52).
    Copy(String),
}

/// What to start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Start {
    /// A program and its arguments; `None` starts the person's shell.
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
}

/// The size of the screen, in cells and pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cells {
    pub columns: u16,
    pub lines: u16,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Cells {
    fn window_size(self) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.columns,
            cell_width: self.cell_width.round() as u16,
            cell_height: self.cell_height.round() as u16,
        }
    }
}

impl Dimensions for Cells {
    fn total_lines(&self) -> usize {
        self.lines as usize
    }

    fn screen_lines(&self) -> usize {
        self.lines as usize
    }

    fn columns(&self) -> usize {
        self.columns as usize
    }
}

/// What the terminal thread and the window share.
struct Shared {
    id: Id,
    notes: UnboundedSender<(Id, Note)>,
    /// A `Changed` is on its way and not yet drawn.
    pending: AtomicBool,
    exited: AtomicBool,
    /// Where to write answers; set as soon as the terminal thread exists.
    sender: Mutex<Option<EventLoopSender>>,
    cells: Mutex<Cells>,
}

impl Shared {
    fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(sender) = self.sender.lock().unwrap().as_ref() {
            let _ = sender.send(Msg::Input(Cow::Owned(bytes)));
        }
    }

    fn note(&self, note: Note) {
        let _ = self.notes.send((self.id, note));
    }
}

#[derive(Clone)]
pub struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let shared = &self.0;
        match event {
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => {
                if !shared.pending.swap(true, Ordering::AcqRel) {
                    shared.note(Note::Changed);
                }
            }
            // Answers to the program's questions go straight back to it.
            Event::PtyWrite(text) => shared.write(text.into_bytes()),
            Event::ColorRequest(index, format) => shared.write(format(palette::answer(index)).into_bytes()),
            Event::TextAreaSizeRequest(format) => {
                let size = shared.cells.lock().unwrap().window_size();
                shared.write(format(size).into_bytes());
            }
            Event::Title(title) => shared.note(Note::Title(Some(title))),
            Event::ResetTitle => shared.note(Note::Title(None)),
            Event::ClipboardStore(_, text) => shared.note(Note::Copy(text)),
            // Programs do not get to read the clipboard (OSC 52 reads are a way to steal it).
            Event::ClipboardLoad(..) => {}
            Event::ChildExit(status) => {
                if !shared.exited.swap(true, Ordering::AcqRel) {
                    shared.note(Note::Exited(status.code()));
                }
            }
            Event::Exit => {
                if !shared.exited.swap(true, Ordering::AcqRel) {
                    shared.note(Note::Exited(None));
                }
            }
            Event::Bell => {}
        }
    }
}

pub struct Session {
    pub id: Id,
    pub term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    sender: EventLoopSender,
    pid: u32,
    /// The pseudo-terminal, to ask which program is in front (`foreground`).
    master: Option<std::os::fd::OwnedFd>,
    /// The program's own name for itself (OSC 0/2), and the process group in front when it
    /// gave it: once another group is in front (the program ended), the name is stale.
    title: Option<(String, i32)>,
    /// What was started, for the tab's name when the program gives none.
    pub program: String,
    /// A command supplied by the caller is itself user work, even if it is a shell command.
    started_command: bool,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl Session {
    pub fn spawn(start: &Start, cells: Cells, scrollback_lines: usize, notes: UnboundedSender<(Id, Note)>) -> std::io::Result<Self> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(Shared {
            id,
            notes,
            pending: AtomicBool::new(false),
            exited: AtomicBool::new(false),
            sender: Mutex::new(None),
            cells: Mutex::new(cells),
        });
        let listener = Listener(shared.clone());

        let shell = start.command.as_ref().and_then(|words| {
            let (program, args) = words.split_first()?;
            Some(tty::Shell::new(program.clone(), args.to_vec()))
        });
        let program = match &start.command {
            Some(words) => words.first().cloned().unwrap_or_default(),
            None => std::env::var("SHELL").unwrap_or_else(|_| "sh".into()),
        };
        let program = program.rsplit('/').next().unwrap_or_default().to_string();
        let options = tty::Options {
            shell,
            working_directory: start.cwd.clone().filter(|dir| dir.is_dir()),
            drain_on_exit: true,
            env: [
                // Known everywhere, over ssh too; programs ask for colours by these names.
                ("TERM".to_string(), "xterm-256color".to_string()),
                ("COLORTERM".to_string(), "truecolor".to_string()),
                ("TERM_PROGRAM".to_string(), "tyr".to_string()),
            ]
            .into_iter()
            .collect(),
        };
        let pty = tty::new(&options, cells.window_size(), id)?;
        let pid = pty.child().id();
        let master = {
            use std::os::fd::AsFd;
            pty.file().as_fd().try_clone_to_owned().ok()
        };

        let config = Config { scrolling_history: scrollback_lines, kitty_keyboard: true, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &cells, listener.clone())));
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let sender = event_loop.channel();
        *shared.sender.lock().unwrap() = Some(sender.clone());
        event_loop.spawn();

        Ok(Self { id, term, shared, sender, pid, master, title: None, program, started_command: start.command.is_some() })
    }

    /// Sends what was typed or pasted to the program.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.sender.send(Msg::Input(bytes));
        }
    }

    /// The window has drawn the latest change: the next one gets a `Changed` again.
    pub fn seen(&self) {
        self.shared.pending.store(false, Ordering::Release);
    }

    pub fn cells(&self) -> Cells {
        *self.shared.cells.lock().unwrap()
    }

    /// Makes the screen `cells` big, if it is not already. Whether it changed.
    pub fn resize(&self, cells: Cells) -> bool {
        let mut now = self.shared.cells.lock().unwrap();
        if *now == cells {
            return false;
        }
        if std::env::var_os("TYR_DEBUG").is_some() {
            eprintln!("session {}: {}x{} -> {}x{}", self.id, now.columns, now.lines, cells.columns, cells.lines);
        }
        *now = cells;
        drop(now);
        self.term.lock().resize(cells);
        let _ = self.sender.send(Msg::Resize(cells.window_size()));
        true
    }

    /// Whether closing this pane would interrupt a foreground program rather than an idle shell.
    pub fn has_active_program(&self) -> bool {
        if self.shared.exited.load(Ordering::Acquire) {
            return false;
        }
        self.started_command || self.group().is_some_and(|group| group as u32 != self.pid)
    }

    /// The folder the program is in now (the shell's, for a new tab beside it).
    pub fn cwd(&self) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{}/cwd", self.pid)).ok()
    }

    #[cfg(test)]
    pub fn has_exited(&self) -> bool {
        self.shared.exited.load(Ordering::Acquire)
    }

    /// The name of the program in front (`btop` while the shell runs it), when it is not the
    /// one that was started.
    fn foreground(&self) -> Option<String> {
        let group = self.group()?;
        if group as u32 == self.pid {
            return None;
        }
        let name = std::fs::read_to_string(format!("/proc/{group}/comm")).ok()?;
        Some(name.trim().to_string()).filter(|n| !n.is_empty())
    }

    /// The process group in front.
    fn group(&self) -> Option<i32> {
        use std::os::fd::AsRawFd;
        let fd = self.master.as_ref()?.as_raw_fd();
        // SAFETY: tcgetpgrp only reads the terminal's foreground process group.
        let group = unsafe { libc::tcgetpgrp(fd) };
        (group > 0).then_some(group)
    }

    /// Takes the name a program gives itself (`None` when it resets it).
    pub fn set_title(&mut self, title: Option<String>) {
        let group = self.group().unwrap_or(self.pid as i32);
        self.title = title.filter(|t| !t.trim().is_empty()).map(|t| (t, group));
    }

    /// What to call this session: the program's own name for itself while it is in front, else
    /// the program in front, else what was started.
    pub fn name(&self) -> String {
        if let Some((title, group)) = &self.title {
            if self.group().is_none_or(|now| now == *group) {
                return title.clone();
            }
        }
        self.foreground().unwrap_or_else(|| self.program.clone())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Stops the terminal thread, which closes the pseudo-terminal: the program gets a hangup.
        let _ = self.sender.send(Msg::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{
        index::{Column, Line, Point},
        vte::ansi::{Color, NamedColor},
    };
    use std::time::{Duration, Instant};

    fn cells() -> Cells {
        Cells { columns: 40, lines: 10, cell_width: 8.0, cell_height: 16.0 }
    }

    /// Runs `script` in `sh` on a pseudo-terminal until it ends; its exit code and the session.
    fn run(script: &str) -> (Option<i32>, Session) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let start = Start { command: Some(vec!["sh".into(), "-c".into(), script.into()]), cwd: None };
        let session = Session::spawn(&start, cells(), 10_000, tx).expect("a pseudo-terminal");
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            match rx.try_recv() {
                Ok((_, Note::Exited(code))) => return (code, session),
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("the program did not end");
    }

    fn row(session: &Session, line: i32) -> String {
        let term = session.term.lock();
        let grid = term.grid();
        (0..grid.columns()).map(|c| grid[Point::new(Line(line), Column(c))].c).collect::<String>().trim_end().to_string()
    }

    #[test]
    fn a_program_writes_to_the_screen_and_its_ending_is_seen() {
        let (code, session) = run("printf 'hello\\r\\n\\033[31mred\\033[0m'; exit 3");
        assert_eq!(code, Some(3));
        assert!(session.has_exited());
        assert_eq!(row(&session, 0), "hello");
        assert_eq!(row(&session, 1), "red");
        let term = session.term.lock();
        assert_eq!(term.grid()[Point::new(Line(1), Column(0))].fg, Color::Named(NamedColor::Red));
    }

    #[test]
    fn the_program_sees_the_terminal_size_and_name() {
        let (_, session) = run("stty size; printf '%s %s' \"$TERM\" \"$COLORTERM\"");
        assert_eq!(row(&session, 0), "10 40");
        assert_eq!(row(&session, 1), "xterm-256color truecolor");
    }

    #[test]
    fn a_session_is_named_after_the_program_in_front() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let start = Start { command: Some(vec!["sh".into(), "-c".into(), "sleep 5 & wait".into()]), cwd: None };
        let mut session = Session::spawn(&start, cells(), 10_000, tx).expect("a pseudo-terminal");
        assert_eq!(session.name(), "sh");
        session.set_title(Some("Installing updates".into()));
        assert_eq!(session.name(), "Installing updates");
    }

    #[test]
    fn a_program_asking_where_the_cursor_is_gets_an_answer() {
        // Ask for the cursor position (CSI 6 n) and print the reply's length: it only arrives
        // when the session answers on its own.
        let script = "stty raw -echo; printf 'ab\\033[6n'; reply=$(dd bs=1 count=6 2>/dev/null); stty sane; \
                      printf '\\r\\n%s' \"$(printf '%s' \"$reply\" | tr -d '\\033')\"";
        let (_, session) = run(script);
        assert_eq!(row(&session, 1), "[1;3R");
    }
}
