//! `valkyrie-mimir` (Mímir) — Pure-local frosted-glass Rust notes & text editor for ValkyrieOS.
//!
//! Works as both a personal Markdown notebook (`~/Documents/Notes/`, `.pinned`-compatible with
//! `valkyrie-notes --quick`) and the default `.txt` / `.md` / plain-text file editor when opening
//! files from Files or the terminal (`mimir path/to/file.txt`).

mod notes;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use iced::{
    border::Radius,
    event, keyboard, mouse,
    widget::{
        button, column, container, mouse_area, row, scrollable, stack, text, text_editor,
        text_input, Column, Space,
    },
    window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Point, Size,
    Subscription, Task,
};
use valkyrie_core::{fileops, note_names};
use valkyrie_theme::{icon, portal, title_bar, with_alpha, Icon, Look};

use crate::notes::{
    create_note, filter_notes, notebook_dir, parse_cli_path, parse_markdown, read_pins,
    scan_notebook, stats, write_pins, MdBlock, NoteMeta,
};

const APP_ID: &str = "org.valkyrieos.Mimir";
const AUTOSAVE_DELAY: Duration = Duration::from_millis(800);

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenDoc {
    path: PathBuf,
    is_notebook: bool,
    dirty: bool,
}

#[derive(Clone, Debug)]
enum Message {
    Tick,
    ReloadLook,
    PointerMoved(Point),
    PointerReleased,
    WindowResized(Size),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
    SearchChanged(String),
    ToggleSidebar,
    TogglePreview,
    ToggleMono,
    FontSmaller,
    FontLarger,
    NewNote,
    OpenFileDialog,
    FilesPicked(Vec<PathBuf>),
    SelectPath(PathBuf, bool),
    CloseExternal(PathBuf),
    EditorAction(text_editor::Action),
    SaveNow,
    SaveAsDialog,
    SaveAsPicked(Option<PathBuf>),
    TogglePin(String),
    TrashCurrent,
    KeyPressed(keyboard::Key, keyboard::Modifiers),
}

struct MimirApp {
    look: Look,
    notebook_root: PathBuf,
    notes: Vec<NoteMeta>,
    external_files: Vec<PathBuf>,
    active: Option<OpenDoc>,
    content: text_editor::Content,
    search: String,
    sidebar_open: bool,
    preview_open: bool,
    monospace: bool,
    font_size: f32,
    status_msg: String,
    status_until: Option<Instant>,
    autosave_at: Option<Instant>,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,
}

impl MimirApp {
    fn new(cli_paths: Vec<PathBuf>) -> (Self, Task<Message>) {
        let look = Look::load();
        let notebook_root = notebook_dir();
        let notes = scan_notebook(&notebook_root);

        let mut app = Self {
            look,
            notebook_root,
            notes,
            external_files: Vec::new(),
            active: None,
            content: text_editor::Content::new(),
            search: String::new(),
            sidebar_open: true,
            preview_open: false,
            monospace: false,
            font_size: 14.5,
            status_msg: String::new(),
            status_until: None,
            autosave_at: None,
            window_size: Size::new(1080.0, 720.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
        };

        if !cli_paths.is_empty() {
            for p in &cli_paths {
                app.register_external(p);
            }
            let first = cli_paths[0].clone();
            let is_nb = app.is_in_notebook(&first);
            app.open_path(first, is_nb);
            // When double-clicking a text file from Files, default to clean monospace if code/config.
            if let Some(doc) = &app.active {
                app.monospace = looks_like_code(&doc.path);
            }
        } else if let Some(first) = app.notes.first().cloned() {
            app.open_path(first.path, true);
        } else if let Ok(path) = create_note(&app.notebook_root) {
            app.notes = scan_notebook(&app.notebook_root);
            app.open_path(path, true);
        }

        (app, Task::none())
    }

    fn is_in_notebook(&self, path: &Path) -> bool {
        let root = fs::canonicalize(&self.notebook_root).unwrap_or_else(|_| self.notebook_root.clone());
        let resolved = fs::canonicalize(path).or_else(|_| {
            path.parent()
                .and_then(|p| fs::canonicalize(p).ok())
                .and_then(|p| path.file_name().map(|n| p.join(n)))
                .ok_or(())
        });
        match resolved {
            Ok(p) => p.starts_with(&root),
            Err(()) => false,
        }
    }

    fn register_external(&mut self, path: &Path) {
        if !self.is_in_notebook(path) && !self.external_files.iter().any(|p| p == path) {
            self.external_files.push(path.to_path_buf());
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn open_path(&mut self, path: PathBuf, is_notebook: bool) {
        self.flush_autosave_if_notebook();
        let body = if path.exists() {
            const MAX_BYTES: u64 = 32 * 1024 * 1024;
            match fs::metadata(&path) {
                Ok(m) if !m.is_file() => {
                    self.set_status("Only regular files can be opened.");
                    return;
                }
                Ok(m) if m.len() > MAX_BYTES => {
                    self.set_status("File is too large (limit 32 MiB).");
                    return;
                }
                Err(e) => {
                    self.set_status(format!("Could not read file: {e}"));
                    return;
                }
                _ => {}
            }
            match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) => {
                    self.set_status(format!("Could not read file: {e}"));
                    return;
                }
            }
        } else {
            String::new()
        };
        if !is_notebook {
            self.register_external(&path);
        }
        self.content = text_editor::Content::with_text(&body);
        self.active = Some(OpenDoc { path, is_notebook, dirty: false });
        self.autosave_at = None;
    }

    fn flush_autosave_if_notebook(&mut self) {
        if let Some(doc) = &self.active {
            if doc.is_notebook && doc.dirty {
                self.save_current(false);
            }
        }
    }

    fn save_current(&mut self, announce: bool) {
        let Some(doc) = self.active.clone() else { return };
        let body = self.content.text();
        if let Some(parent) = doc.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::write(&doc.path, body) {
            Ok(()) => {
                if let Some(cur) = &mut self.active {
                    cur.dirty = false;
                }
                self.autosave_at = None;
                if doc.is_notebook {
                    self.settle_name(&doc.path);
                    self.notes = scan_notebook(&self.notebook_root);
                }
                if announce {
                    let name = doc
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    self.set_status(format!("Saved {name}"));
                }
            }
            Err(e) => self.set_status(format!("Save failed: {e}")),
        }
    }

    /// A new note is called "Note.txt" until it has a title; then it takes the title's name (shared
    /// with Notes: `valkyrie_core::note_names`). A pin follows the note to its new name.
    fn settle_name(&mut self, path: &Path) {
        let Some(better) = note_names::settled_path(path, &self.content.text()) else { return };
        if fs::rename(path, &better).is_err() {
            return;
        }
        let old = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let mut pins = read_pins(&self.notebook_root);
        if pins.remove(&old) {
            if let Some(new) = better.file_name().and_then(|n| n.to_str()) {
                pins.insert(new.to_string());
            }
            write_pins(&self.notebook_root, &pins);
        }
        if let Some(cur) = &mut self.active {
            cur.path = better;
        }
    }

    fn active_file_name(&self) -> String {
        self.active
            .as_ref()
            .and_then(|d| d.path.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string()
    }

    fn active_pinned(&self) -> bool {
        let Some(doc) = &self.active else { return false };
        if !doc.is_notebook {
            return false;
        }
        let name = doc.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        self.notes.iter().any(|n| n.file_name == name && n.pinned)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.frame_parity = !self.frame_parity;
        match message {
            Message::Tick => {
                if let Some(until) = self.status_until {
                    if Instant::now() >= until {
                        self.status_msg.clear();
                        self.status_until = None;
                    }
                }
                if let Some(when) = self.autosave_at {
                    if Instant::now() >= when {
                        self.save_current(false);
                    }
                }
                Task::none()
            }
            Message::ReloadLook => {
                self.look = Look::load();
                Task::none()
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start_p, start_size)) = self.resizing {
                    let new_w = (start_size.width + (p.x - start_p.x)).max(640.0);
                    let new_h = (start_size.height + (p.y - start_p.y)).max(440.0);
                    return window::get_latest()
                        .and_then(move |id| window::resize(id, Size::new(new_w, new_h)));
                }
                Task::none()
            }
            Message::PointerReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                Task::none()
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => {
                window::get_latest().and_then(|id| window::minimize(id, true))
            }
            Message::WindowToggleMaximize => {
                window::get_latest().and_then(window::toggle_maximize)
            }
            Message::WindowStartResize => {
                self.resizing = Some((self.cursor_pos, self.window_size));
                Task::none()
            }
            Message::WindowClose => {
                self.flush_autosave_if_notebook();
                window::get_latest().and_then(window::close)
            }
            Message::SearchChanged(q) => {
                self.search = q;
                Task::none()
            }
            Message::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                Task::none()
            }
            Message::TogglePreview => {
                self.preview_open = !self.preview_open;
                Task::none()
            }
            Message::ToggleMono => {
                self.monospace = !self.monospace;
                Task::none()
            }
            Message::FontSmaller => {
                self.font_size = (self.font_size - 1.0).max(11.0);
                Task::none()
            }
            Message::FontLarger => {
                self.font_size = (self.font_size + 1.0).min(24.0);
                Task::none()
            }
            Message::NewNote => {
                self.flush_autosave_if_notebook();
                match create_note(&self.notebook_root) {
                    Ok(path) => {
                        self.notes = scan_notebook(&self.notebook_root);
                        self.open_path(path, true);
                        self.set_status("New note created");
                    }
                    Err(e) => self.set_status(format!("Could not create note: {e}")),
                }
                Task::none()
            }
            Message::OpenFileDialog => Task::perform(
                portal::pick_files("Open text or Markdown file".to_string()),
                Message::FilesPicked,
            ),
            Message::FilesPicked(paths) => {
                if let Some(first) = paths.first().cloned() {
                    for p in &paths {
                        self.register_external(p);
                    }
                    let is_nb = self.is_in_notebook(&first);
                    self.open_path(first, is_nb);
                    if let Some(doc) = &self.active {
                        self.monospace = looks_like_code(&doc.path);
                    }
                }
                Task::none()
            }
            Message::SelectPath(path, is_notebook) => {
                self.open_path(path, is_notebook);
                Task::none()
            }
            Message::CloseExternal(path) => {
                self.external_files.retain(|p| p != &path);
                if self.active.as_ref().is_some_and(|d| d.path == path) {
                    if let Some(next_ext) = self.external_files.first().cloned() {
                        self.open_path(next_ext, false);
                    } else if let Some(first_nb) = self.notes.first().cloned() {
                        self.open_path(first_nb.path, true);
                    } else {
                        self.active = None;
                        self.content = text_editor::Content::new();
                    }
                }
                Task::none()
            }
            Message::EditorAction(action) => {
                let is_edit = action.is_edit();
                self.content.perform(action);
                if is_edit {
                    if let Some(doc) = &mut self.active {
                        doc.dirty = true;
                        if doc.is_notebook {
                            self.autosave_at = Some(Instant::now() + AUTOSAVE_DELAY);
                        }
                    }
                }
                Task::none()
            }
            Message::SaveNow => {
                self.save_current(true);
                Task::none()
            }
            Message::SaveAsDialog => {
                let suggested = self.active_file_name();
                Task::perform(
                    portal::save_file("Save file as".to_string(), suggested),
                    Message::SaveAsPicked,
                )
            }
            Message::SaveAsPicked(Some(dest)) => {
                let is_nb = self.is_in_notebook(&dest);
                if !is_nb {
                    self.register_external(&dest);
                }
                self.active = Some(OpenDoc { path: dest, is_notebook: is_nb, dirty: true });
                self.save_current(true);
                Task::none()
            }
            Message::SaveAsPicked(None) => Task::none(),
            Message::TogglePin(file_name) => {
                let mut pins = read_pins(&self.notebook_root);
                if !pins.remove(&file_name) {
                    pins.insert(file_name);
                }
                write_pins(&self.notebook_root, &pins);
                self.notes = scan_notebook(&self.notebook_root);
                Task::none()
            }
            Message::TrashCurrent => {
                let Some(doc) = self.active.clone() else { return Task::none() };
                match fileops::trash(std::slice::from_ref(&doc.path)) {
                    Ok(_) => {
                        let name = doc
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        if doc.is_notebook {
                            let mut pins = read_pins(&self.notebook_root);
                            if pins.remove(&name) {
                                write_pins(&self.notebook_root, &pins);
                            }
                            self.notes = scan_notebook(&self.notebook_root);
                        } else {
                            self.external_files.retain(|p| p != &doc.path);
                        }
                        self.active = None;
                        self.content = text_editor::Content::new();
                        if let Some(next) = self.notes.first().cloned() {
                            self.open_path(next.path, true);
                        } else if let Some(ext) = self.external_files.first().cloned() {
                            self.open_path(ext, false);
                        }
                        self.set_status(format!("Moved {name} to Trash"));
                    }
                    Err(e) => self.set_status(format!("Could not trash file: {e}")),
                }
                Task::none()
            }
            Message::KeyPressed(key, mods) => {
                if mods.control() {
                    match key.as_ref() {
                        keyboard::Key::Character("s") | keyboard::Key::Character("S") => {
                            if mods.shift() {
                                return self.update(Message::SaveAsDialog);
                            }
                            return self.update(Message::SaveNow);
                        }
                        keyboard::Key::Character("n") | keyboard::Key::Character("N") => {
                            return self.update(Message::NewNote);
                        }
                        keyboard::Key::Character("o") | keyboard::Key::Character("O") => {
                            return self.update(Message::OpenFileDialog);
                        }
                        keyboard::Key::Character("p") | keyboard::Key::Character("P") => {
                            return self.update(Message::TogglePreview);
                        }
                        keyboard::Key::Character("b") | keyboard::Key::Character("B") => {
                            return self.update(Message::ToggleSidebar);
                        }
                        keyboard::Key::Character("=") | keyboard::Key::Character("+") => {
                            return self.update(Message::FontLarger);
                        }
                        keyboard::Key::Character("-") => {
                            return self.update(Message::FontSmaller);
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let tick = iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick);
        let look = iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let events = event::listen_with(|ev, _status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(Message::PointerMoved(position))
            }
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                Some(Message::PointerReleased)
            }
            event::Event::Window(window::Event::Resized(size)) => {
                Some(Message::WindowResized(size))
            }
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                Some(Message::KeyPressed(key, modifiers))
            }
            _ => None,
        });
        let close = window::close_requests().map(|_| Message::WindowClose);
        Subscription::batch([tick, look, events, close])
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;

        let subtitle = match &self.active {
            Some(doc) => {
                let name = doc
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Untitled");
                if doc.dirty {
                    format!("{name} •")
                } else {
                    name.to_string()
                }
            }
            None => "Notes & Text".to_string(),
        };

        let header = title_bar(
            look,
            Icon::Feather,
            "Mímir",
            Some(&subtitle),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let mut body_row = row![].spacing(10).height(Length::Fill);
        if self.sidebar_open {
            body_row = body_row.push(self.sidebar_view());
        }
        body_row = body_row.push(self.editor_stage_view());

        let main_col = column![
            header,
            container(body_row)
                .padding(Padding { top: 0.0, right: 12.0, bottom: 8.0, left: 12.0 })
                .width(Length::Fill)
                .height(Length::Fill),
            self.status_bar_view(),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        // Interactive bottom-right corner resize grip.
        let grip = container(
            mouse_area(
                container(icon(Icon::ResizeGrip, 14.0, with_alpha(look.dim, 0.55)))
                    .padding(Padding::from([4, 4])),
            )
            .on_press(Message::WindowStartResize)
            .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        let shell_look = look.clone();
        container(stack![main_col, grip])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| shell_look.window_frame(16.0))
            .into()
    }

    fn sidebar_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l_new = look.clone();
        let l_open = look.clone();
        let l_search = look.clone();
        let l_scroll = look.clone();
        let l_panel = look.clone();

        let actions = row![
            button(
                row![icon(Icon::Plus, 13.0, look.accent_ink), text("New").size(look.sz(12.0))]
                    .spacing(6)
                    .align_y(Alignment::Center)
            )
            .padding(Padding::from([7, 12]))
            .width(Length::Fill)
            .style(move |_, s| l_new.primary_button(s))
            .on_press(Message::NewNote),
            button(
                row![icon(Icon::Folder, 13.0, look.text), text("Open").size(look.sz(12.0))]
                    .spacing(6)
                    .align_y(Alignment::Center)
            )
            .padding(Padding::from([7, 12]))
            .width(Length::Fill)
            .style(move |_, s| l_open.glass_button(false, s))
            .on_press(Message::OpenFileDialog),
        ]
        .spacing(8);

        let search_box = text_input("Search notes…", &self.search)
            .on_input(Message::SearchChanged)
            .padding(Padding::from([7, 10]))
            .size(look.sz(12.5))
            .style(move |_, s| l_search.input_style(s));

        let mut list = Column::new().spacing(5).width(Length::Fill);

        if !self.external_files.is_empty() {
            list = list.push(
                text("OPEN FILES")
                    .size(look.sz(10.0))
                    .color(with_alpha(look.dim, 0.85)),
            );
            for path in &self.external_files {
                let is_active = self.active.as_ref().is_some_and(|d| d.path == *path);
                let is_dirty = is_active && self.active.as_ref().is_some_and(|d| d.dirty);
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_string();
                let label = if is_dirty { format!("{name} •") } else { name };
                let l_row = look.clone();
                let l_x = look.clone();
                let p_open = path.clone();
                let p_close = path.clone();
                let item = row![
                    button(
                        row![
                            icon(Icon::FileText, 13.0, if is_active { look.accent } else { look.dim }),
                            text(label)
                                .size(look.sz(12.5))
                                .color(if is_active { look.text } else { look.dim })
                                .width(Length::Fill),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                    )
                    .padding(Padding::from([7, 8]))
                    .width(Length::Fill)
                    .style(move |_, s| l_row.ghost_button(is_active, s))
                    .on_press(Message::SelectPath(p_open, false)),
                    button(icon(Icon::Close, 11.0, look.dim))
                        .padding(Padding::from([6, 6]))
                        .style(move |_, s| l_x.ghost_button(false, s))
                        .on_press(Message::CloseExternal(p_close)),
                ]
                .spacing(2)
                .align_y(Alignment::Center);
                list = list.push(item);
            }
            list = list.push(Space::with_height(6));
        }

        list = list.push(
            text("NOTEBOOK")
                .size(look.sz(10.0))
                .color(with_alpha(look.dim, 0.85)),
        );

        let filtered = filter_notes(&self.notes, &self.search);
        if filtered.is_empty() {
            list = list.push(
                container(
                    text(if self.search.trim().is_empty() {
                        "No notes yet — press New or Ctrl+N."
                    } else {
                        "No matching notes."
                    })
                    .size(look.sz(12.0))
                    .color(look.dim),
                )
                .padding(Padding::from([10, 6])),
            );
        } else {
            for note in filtered {
                let is_active = self.active.as_ref().is_some_and(|d| d.path == note.path);
                let l_card = look.clone();
                let l_pin = look.clone();
                let path = note.path.clone();
                let pin_name = note.file_name.clone();

                let mut text_col = column![
                    text(note.title.clone())
                        .size(look.sz(12.5))
                        .color(if is_active { look.text } else { with_alpha(look.text, 0.9) }),
                ]
                .spacing(2)
                .width(Length::Fill);

                if !note.snippet.is_empty() {
                    text_col = text_col.push(
                        text(note.snippet.clone())
                            .size(look.sz(11.0))
                            .color(look.dim),
                    );
                }

                let row_btn = row![
                    button(text_col)
                        .padding(Padding::from([8, 9]))
                        .width(Length::Fill)
                        .style(move |_, s| l_card.ghost_button(is_active, s))
                        .on_press(Message::SelectPath(path, true)),
                    button(icon(
                        if note.pinned { Icon::PinFilled } else { Icon::Pin },
                        12.0,
                        if note.pinned { look.accent } else { with_alpha(look.dim, 0.65) },
                    ))
                    .padding(Padding::from([6, 6]))
                    .style(move |_, s| l_pin.ghost_button(false, s))
                    .on_press(Message::TogglePin(pin_name)),
                ]
                .spacing(2)
                .align_y(Alignment::Center);

                list = list.push(row_btn);
            }
        }

        let scroll = scrollable(list)
            .height(Length::Fill)
            .style(move |_, s| l_scroll.scrollable_style(s));

        container(
            column![actions, search_box, scroll]
                .spacing(10)
                .height(Length::Fill),
        )
        .width(Length::Fixed(264.0))
        .height(Length::Fill)
        .padding(12)
        .style(move |_| l_panel.glass_card(14.0, 0.66))
        .into()
    }

    fn editor_stage_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l_bar = look.clone();
        let l_side = look.clone();
        let l_save = look.clone();
        let l_saveas = look.clone();
        let l_pin = look.clone();
        let l_prev = look.clone();
        let l_mono = look.clone();
        let l_minus = look.clone();
        let l_plus = look.clone();
        let l_trash = look.clone();
        let l_editor = look.clone();

        let is_dirty = self.active.as_ref().is_some_and(|d| d.dirty);
        let is_notebook = self.active.as_ref().is_some_and(|d| d.is_notebook);
        let pinned = self.active_pinned();
        let active_name = self.active_file_name();

        let mut toolbar = row![
            button(icon(Icon::Sidebar, 14.0, if self.sidebar_open { look.accent } else { look.dim }))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_side.ghost_button(self.sidebar_open, s))
                .on_press(Message::ToggleSidebar),
            button(
                row![
                    icon(Icon::Save, 13.0, if is_dirty { look.accent_ink } else { look.text }),
                    text(if is_dirty { "Save •" } else { "Save" }).size(look.sz(12.0)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
            )
            .padding(Padding::from([6, 11]))
            .style(move |_, s| {
                if is_dirty {
                    l_save.primary_button(s)
                } else {
                    l_save.glass_button(false, s)
                }
            })
            .on_press(Message::SaveNow),
            button(text("Save As").size(look.sz(12.0)))
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l_saveas.glass_button(false, s))
                .on_press(Message::SaveAsDialog),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if is_notebook {
            toolbar = toolbar.push(
                button(icon(
                    if pinned { Icon::PinFilled } else { Icon::Pin },
                    14.0,
                    if pinned { look.accent } else { look.dim },
                ))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_pin.ghost_button(pinned, s))
                .on_press(Message::TogglePin(active_name)),
            );
        }

        toolbar = toolbar
            .push(Space::with_width(Length::Fill))
            .push(
                button(
                    row![
                        icon(Icon::Eye, 13.0, if self.preview_open { look.accent } else { look.dim }),
                        text("Preview").size(look.sz(12.0)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l_prev.glass_button(self.preview_open, s))
                .on_press(Message::TogglePreview),
            )
            .push(
                button(icon(Icon::Code, 14.0, if self.monospace { look.accent } else { look.dim }))
                    .padding(Padding::from([6, 8]))
                    .style(move |_, s| l_mono.ghost_button(self.monospace, s))
                    .on_press(Message::ToggleMono),
            )
            .push(
                button(text("A-").size(look.sz(11.5)))
                    .padding(Padding::from([6, 8]))
                    .style(move |_, s| l_minus.ghost_button(false, s))
                    .on_press(Message::FontSmaller),
            )
            .push(
                button(text("A+").size(look.sz(11.5)))
                    .padding(Padding::from([6, 8]))
                    .style(move |_, s| l_plus.ghost_button(false, s))
                    .on_press(Message::FontLarger),
            )
            .push(
                button(icon(Icon::Trash, 14.0, look.danger))
                    .padding(Padding::from([6, 8]))
                    .style(move |_, s| l_trash.danger_button(s))
                    .on_press(Message::TrashCurrent),
            );

        let toolbar_card = container(toolbar)
            .padding(Padding::from([8, 10]))
            .width(Length::Fill)
            .style(move |_| l_bar.glass_card(12.0, 0.66));

        let editor_font = if self.monospace { Font::MONOSPACE } else { Font::DEFAULT };
        let editor = text_editor(&self.content)
            .placeholder("Start writing… (Ctrl+S to save, Ctrl+P for Markdown preview, Ctrl+O to open a file)")
            .on_action(Message::EditorAction)
            .font(editor_font)
            .size(self.font_size * look.text_scale)
            .padding(14)
            .height(Length::Fill)
            .style(move |_, s| l_editor.editor_style(s));

        let workspace: Element<'_, Message> = if self.preview_open {
            row![
                container(editor).width(Length::FillPortion(1)).height(Length::Fill),
                self.preview_pane_view(),
            ]
            .spacing(10)
            .height(Length::Fill)
            .into()
        } else {
            editor.into()
        };

        column![toolbar_card, workspace]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn preview_pane_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l_card = look.clone();
        let l_scroll = look.clone();
        let src = self.content.text();
        let blocks = parse_markdown(&src);

        let mut col = Column::new().spacing(10).width(Length::Fill);
        if blocks.is_empty() {
            col = col.push(
                text("Nothing to preview yet.")
                    .size(look.sz(13.0))
                    .color(look.dim),
            );
        } else {
            for block in blocks {
                match block {
                    MdBlock::Heading(level, body) => {
                        let px = match level {
                            1 => 22.0,
                            2 => 18.0,
                            _ => 15.5,
                        };
                        col = col.push(
                            text(body)
                                .size(look.sz(px))
                                .color(if level == 1 { look.accent } else { look.text }),
                        );
                    }
                    MdBlock::Quote(body) => {
                        let accent = look.accent;
                        let bg = with_alpha(look.raised, 0.55);
                        col = col.push(
                            container(text(body).size(look.sz(13.5)).color(look.dim))
                                .padding(Padding::from([8, 12]))
                                .width(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(bg)),
                                    border: Border {
                                        color: with_alpha(accent, 0.7),
                                        width: 1.5,
                                        radius: Radius::from(8.0),
                                    },
                                    ..Default::default()
                                }),
                        );
                    }
                    MdBlock::Bullet(body) => {
                        col = col.push(
                            row![
                                text("•").size(look.sz(14.0)).color(look.accent),
                                text(body).size(look.sz(13.5)).color(look.text),
                            ]
                            .spacing(8),
                        );
                    }
                    MdBlock::Code(body) => {
                        let bg = with_alpha(look.bg, 0.85);
                        let rim = look.glass_rim(0.14);
                        col = col.push(
                            container(
                                text(body)
                                    .font(Font::MONOSPACE)
                                    .size(look.sz(12.5))
                                    .color(look.text),
                            )
                            .padding(10)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg)),
                                border: Border {
                                    color: rim,
                                    width: 1.0,
                                    radius: Radius::from(8.0),
                                },
                                ..Default::default()
                            }),
                        );
                    }
                    MdBlock::Rule => {
                        let rim = look.glass_rim(0.2);
                        col = col.push(
                            container(Space::with_height(1))
                                .width(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(rim)),
                                    ..Default::default()
                                }),
                        );
                    }
                    MdBlock::Paragraph(body) => {
                        col = col.push(text(body).size(look.sz(13.5)).color(look.text));
                    }
                }
            }
        }

        container(
            scrollable(col)
                .height(Length::Fill)
                .style(move |_, s| l_scroll.scrollable_style(s)),
        )
        .padding(14)
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .style(move |_| l_card.glass_card(12.0, 0.58))
        .into()
    }

    fn status_bar_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let body = self.content.text();
        let st = stats(&body);
        let path_text = match &self.active {
            Some(doc) if doc.is_notebook => format!("Notes / {}", self.active_file_name()),
            Some(doc) => doc.path.display().to_string(),
            None => "No file open".to_string(),
        };
        let right_note = if !self.status_msg.is_empty() {
            self.status_msg.clone()
        } else if self.active.as_ref().is_some_and(|d| d.dirty) {
            if self.active.as_ref().is_some_and(|d| d.is_notebook) {
                "Auto-saving…".to_string()
            } else {
                "Unsaved changes (Ctrl+S)".to_string()
            }
        } else {
            "Saved".to_string()
        };

        container(
            row![
                text(path_text).size(look.sz(11.0)).color(look.dim),
                Space::with_width(Length::Fill),
                text(right_note)
                    .size(look.sz(11.0))
                    .color(if !self.status_msg.is_empty() { look.accent } else { look.dim }),
                text(format!("{} ln · {} words · {} ch", st.lines, st.words, st.chars))
                    .size(look.sz(11.0))
                    .color(look.dim),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding(Padding { top: 4.0, right: 24.0, bottom: 8.0, left: 16.0 })
        .width(Length::Fill)
        .into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        // Alternate transparent background alpha to prevent tiny-skia wl_shm damage ghosting.
        let alpha = if self.frame_parity { 0.0001 } else { 0.0 };
        iced::application::Appearance {
            background_color: Color::from_rgba(0.0, 0.0, 0.0, alpha),
            text_color: self.look.text,
        }
    }
}

fn looks_like_code(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "rs" | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "conf"
            | "cfg"
            | "ini"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "py"
            | "js"
            | "ts"
            | "c"
            | "h"
            | "cpp"
            | "qml"
            | "css"
            | "html"
            | "xml"
            | "log"
            | "service"
            | "hook"
    )
}

fn main() -> iced::Result {
    let cli_paths: Vec<PathBuf> = std::env::args()
        .skip(1)
        .filter_map(|arg| parse_cli_path(&arg))
        .collect();

    iced::application("Mímir — ValkyrieOS Notes", MimirApp::update, MimirApp::view)
        .subscription(MimirApp::subscription)
        .theme(MimirApp::theme)
        .style(MimirApp::app_style)
        .antialiasing(true)
        .window(window::Settings {
            size: Size::new(1080.0, 720.0),
            min_size: Some(Size::new(640.0, 440.0)),
            decorations: false,
            transparent: true,
            exit_on_close_request: false,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(move || MimirApp::new(cli_paths))
}
