//! `valkyrie-editor` (Saga): the ValkyrieOS text editor. Tabs, find and replace, undo, syntax
//! colours, and files saved the way they were (line endings, permissions). Quick notes live in
//! Mímir; Saga is for files.

mod doc;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    event, keyboard, mouse,
    widget::{
        button, column, container, mouse_area, row, scrollable, stack, text, text_editor,
        text_input, Row, Space,
    },
    window, Alignment, Color, Element, Font, Length, Padding, Point, Size, Subscription, Task,
};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Action, Binding, Edit, Motion};
use valkyrie_theme::{icon, portal, title_bar, with_alpha, Icon, Look};

use crate::doc::{History, Snapshot};

const APP_ID: &str = "org.valkyrieos.Editor";

fn find_id() -> text_input::Id {
    text_input::Id::new("saga-find")
}

/// One open file (or a new one not saved yet).
struct Tab {
    path: Option<PathBuf>,
    content: text_editor::Content,
    history: History,
    dirty: bool,
    crlf: bool,
    trailing_newline: bool,
    syntax: String,
    monospace: bool,
}

impl Tab {
    fn empty() -> Self {
        Self {
            path: None,
            content: text_editor::Content::new(),
            history: History::default(),
            dirty: false,
            crlf: false,
            trailing_newline: true,
            syntax: "txt".into(),
            monospace: false,
        }
    }

    fn open(path: PathBuf) -> Result<Self, String> {
        let loaded = if path.exists() { doc::load(&path)? } else { doc::from_bytes(b"")? };
        Ok(Self {
            content: text_editor::Content::with_text(&loaded.text),
            history: History::default(),
            dirty: false,
            crlf: loaded.crlf,
            trailing_newline: loaded.trailing_newline,
            syntax: doc::syntax_for(Some(&path)),
            monospace: doc::looks_like_code(&path),
            path: Some(path),
        })
    }

    fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| "Untitled".to_string(), |n| n.to_string_lossy().into_owned())
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { text: self.content.text(), cursor: self.content.cursor_position() }
    }

    /// Replaces the text and puts the cursor at `offset` (a byte offset into `text`).
    fn set_text(&mut self, text: &str, offset: usize) {
        let mut at = offset.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let (before, after) = text.split_at(at);
        // The editor has no "put the cursor here": make the text after the cursor, then paste
        // the text before it at the start, which leaves the cursor just where it should be.
        self.content = text_editor::Content::with_text(after);
        if !before.is_empty() {
            self.content.perform(Action::Edit(Edit::Paste(Arc::new(before.to_string()))));
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        let offset = doc::offset_of(&snapshot.text, snapshot.cursor.0, snapshot.cursor.1);
        self.set_text(&snapshot.text, offset);
        self.dirty = true;
    }
}

/// What waits for an answer about unsaved changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    CloseTab(usize),
    Quit,
}

#[derive(Debug, Clone)]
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
    NewTab,
    Open,
    Opened(Vec<PathBuf>),
    Select(usize),
    CloseTab(usize),
    Save,
    SaveAs,
    SavedAs(Option<PathBuf>),
    Edit(Action),
    Undo,
    Redo,
    ShowFind(bool),
    HideFind,
    FindChanged(String),
    ReplaceChanged(String),
    FindNext,
    FindPrevious,
    ToggleCase,
    ReplaceOne,
    ReplaceAll,
    ToggleMono,
    FontSmaller,
    FontLarger,
    AnswerSave,
    AnswerDiscard,
    AnswerCancel,
    Key(keyboard::Key, keyboard::Modifiers),
}

struct Saga {
    look: Look,
    tabs: Vec<Tab>,
    active: usize,
    find_open: bool,
    replace_open: bool,
    find: String,
    replace: String,
    match_case: bool,
    /// The match last selected by Find, until the text changes.
    found: Option<usize>,
    /// A match was just selected: Enter goes on to the next one until the cursor moves or
    /// something is typed.
    finding: bool,
    font_size: f32,
    status: String,
    status_until: Option<Instant>,
    asking: Option<Pending>,
    /// What to carry on with once a Save As dialog for it is answered.
    after_save_as: Option<Pending>,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,
}

impl Saga {
    fn new(paths: Vec<PathBuf>) -> (Self, Task<Message>) {
        let mut app = Self {
            look: Look::load(),
            tabs: Vec::new(),
            active: 0,
            find_open: false,
            replace_open: false,
            find: String::new(),
            replace: String::new(),
            match_case: false,
            found: None,
            finding: false,
            font_size: 14.0,
            status: String::new(),
            status_until: None,
            asking: None,
            after_save_as: None,
            window_size: Size::new(1000.0, 700.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
        };
        app.open_paths(paths);
        if app.tabs.is_empty() {
            app.tabs.push(Tab::empty());
        }
        (app, Task::none())
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn say(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(4));
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if let Some(i) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&path)) {
                self.active = i;
                continue;
            }
            match Tab::open(path.clone()) {
                Ok(tab) => {
                    // An untouched empty tab gives way to the file.
                    if self.tabs.len() == 1 && self.tabs[0].path.is_none() && !self.tabs[0].dirty {
                        self.tabs.clear();
                    }
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                }
                Err(e) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.say(format!("Could not open {name}: {e}"));
                }
            }
        }
        self.found = None;
    }

    /// Saves tab `i`. False when it has no file yet (Save As is needed) or saving failed.
    fn save_tab(&mut self, i: usize) -> bool {
        let tab = &self.tabs[i];
        let Some(path) = tab.path.clone() else { return false };
        let body = doc::to_disk(&tab.content.text(), tab.crlf, tab.trailing_newline);
        match doc::save(&path, &body) {
            Ok(()) => {
                let name = self.tabs[i].name();
                self.tabs[i].dirty = false;
                self.say(format!("Saved {name}"));
                true
            }
            Err(e) => {
                self.say(format!("Could not save: {e}"));
                false
            }
        }
    }

    fn save_as_dialog(&self) -> Task<Message> {
        Task::perform(portal::save_file("Save as".to_string(), self.tab().name()), Message::SavedAs)
    }

    fn close_tab(&mut self, i: usize) -> Task<Message> {
        if i >= self.tabs.len() {
            return Task::none();
        }
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            return window::get_latest().and_then(window::close);
        }
        if self.active > i {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        self.found = None;
        Task::none()
    }

    /// Closes the window, first asking about the first tab with unsaved changes.
    fn quit(&mut self) -> Task<Message> {
        match self.tabs.iter().position(|t| t.dirty) {
            Some(i) => {
                self.active = i;
                self.asking = Some(Pending::Quit);
                Task::none()
            }
            None => window::get_latest().and_then(window::close),
        }
    }

    /// Carries on with what was asked about once its tab is saved or let go.
    fn carry_on(&mut self, pending: Pending) -> Task<Message> {
        match pending {
            Pending::CloseTab(i) => self.close_tab(i),
            Pending::Quit => self.quit(),
        }
    }

    fn matches(&self) -> Vec<doc::Match> {
        doc::find_all(&self.tab().content.text(), &self.find, self.match_case)
    }

    /// Selects match `index` of `matches` in the current tab.
    fn select_match(&mut self, matches: &[doc::Match], index: usize) {
        let m = matches[index];
        let tab = &mut self.tabs[self.active];
        let text = tab.content.text();
        tab.set_text(&text, doc::offset_of(&text, m.line, m.column));
        for _ in 0..m.length {
            tab.content.perform(Action::Select(Motion::Right));
        }
        self.found = Some(index);
        self.say(format!("{} of {}", index + 1, matches.len()));
    }

    /// Selects the next (or previous) match and gives the editor the focus, since iced only
    /// draws a selection in a focused editor.
    fn find_step(&mut self, forwards: bool) -> Task<Message> {
        let matches = self.matches();
        if matches.is_empty() {
            self.found = None;
            if !self.find.is_empty() {
                self.say("Not found");
            }
            return Task::none();
        }
        let index = match self.found.filter(|i| *i < matches.len()) {
            Some(i) if forwards => (i + 1) % matches.len(),
            Some(i) => (i + matches.len() - 1) % matches.len(),
            None => {
                let (line, column) = self.tab().content.cursor_position();
                doc::next_match(&matches, line, column, forwards).unwrap_or(0)
            }
        };
        self.select_match(&matches, index);
        self.finding = true;
        iced::advanced::widget::operate(FocusEditor)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.frame_parity = !self.frame_parity;
        match message {
            Message::Tick => {
                if self.status_until.is_some_and(|t| Instant::now() >= t) {
                    self.status.clear();
                    self.status_until = None;
                }
            }
            Message::ReloadLook => self.look = Look::load(),
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start, size)) = self.resizing {
                    let w = (size.width + p.x - start.x).max(560.0);
                    let h = (size.height + p.y - start.y).max(380.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
            }
            Message::PointerReleased => self.resizing = None,
            Message::WindowResized(size) => self.window_size = size,
            Message::WindowDrag => return window::get_latest().and_then(window::drag),
            Message::WindowMinimize => return window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => return window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => self.resizing = Some((self.cursor_pos, self.window_size)),
            Message::WindowClose => return self.quit(),
            Message::NewTab => {
                self.tabs.push(Tab::empty());
                self.active = self.tabs.len() - 1;
                self.found = None;
            }
            Message::Open => {
                return Task::perform(portal::pick_files("Open".to_string()), Message::Opened);
            }
            Message::Opened(paths) => self.open_paths(paths),
            Message::Select(i) => {
                if i < self.tabs.len() {
                    self.asking = None;
                    self.after_save_as = None;
                    self.active = i;
                    self.found = None;
                }
            }
            Message::CloseTab(i) => {
                if i >= self.tabs.len() {
                    return Task::none();
                }
                self.asking = None;
                self.after_save_as = None;
                if self.tabs[i].dirty {
                    self.active = i;
                    self.asking = Some(Pending::CloseTab(i));
                    return Task::none();
                }
                return self.close_tab(i);
            }
            Message::Save => {
                if !self.save_tab(self.active) && self.tab().path.is_none() {
                    return self.save_as_dialog();
                }
            }
            Message::SaveAs => return self.save_as_dialog(),
            Message::SavedAs(Some(path)) => {
                let syntax = doc::syntax_for(Some(&path));
                let tab = self.tab_mut();
                tab.path = Some(path);
                tab.syntax = syntax;
                if self.save_tab(self.active) {
                    if let Some(pending) = self.after_save_as.take() {
                        return self.carry_on(pending);
                    }
                }
                self.after_save_as = None;
            }
            Message::SavedAs(None) => self.after_save_as = None,
            Message::Edit(action) => {
                self.finding = false;
                let tab = &mut self.tabs[self.active];
                if action.is_edit() {
                    let breaks = matches!(action, Action::Edit(Edit::Enter | Edit::Paste(_)));
                    let content = &tab.content;
                    tab.history.before_edit(
                        || Snapshot { text: content.text(), cursor: content.cursor_position() },
                        Instant::now(),
                        breaks,
                    );
                    tab.dirty = true;
                    self.found = None;
                }
                perform_edit(&mut tab.content, action);
            }
            Message::Undo | Message::Redo => {
                let tab = &mut self.tabs[self.active];
                let now = tab.snapshot();
                let back = if matches!(message, Message::Undo) { tab.history.undo(now) } else { tab.history.redo(now) };
                match back {
                    Some(snapshot) => {
                        tab.restore(snapshot);
                        self.found = None;
                    }
                    None => self.say(if matches!(message, Message::Undo) { "Nothing to undo" } else { "Nothing to redo" }),
                }
            }
            Message::ShowFind(replace) => {
                self.find_open = true;
                self.replace_open = replace;
                if let Some(selected) = self.tab().content.selection().filter(|s| !s.contains('\n') && !s.is_empty()) {
                    self.find = selected;
                }
                return Task::batch([text_input::focus(find_id()), text_input::select_all(find_id())]);
            }
            Message::HideFind => {
                self.find_open = false;
                self.replace_open = false;
            }
            Message::FindChanged(query) => {
                self.find = query;
                self.found = None;
                let count = self.matches().len();
                if self.find.is_empty() {
                    self.status.clear();
                } else {
                    self.say(if count == 0 { "Not found".to_string() } else { format!("{count} found") });
                }
            }
            Message::ReplaceChanged(with) => self.replace = with,
            Message::FindNext => return self.find_step(true),
            Message::FindPrevious => return self.find_step(false),
            Message::ToggleCase => {
                self.match_case = !self.match_case;
                self.found = None;
            }
            Message::ReplaceOne => {
                let selected_match = self.found.is_some()
                    && self.tab().content.selection().is_some_and(|s| {
                        if self.match_case { s == self.find } else { s.to_lowercase() == self.find.to_lowercase() }
                    });
                if selected_match {
                    let with = self.replace.clone();
                    let tab = self.tab_mut();
                    let snapshot = tab.snapshot();
                    tab.history.before_edit(|| snapshot, Instant::now(), true);
                    tab.content.perform(Action::Edit(Edit::Paste(Arc::new(with))));
                    tab.dirty = true;
                    // The next match is the first after the one just replaced.
                    self.found = None;
                }
                return self.find_step(true);
            }
            Message::ReplaceAll => {
                let (find, with, case) = (self.find.clone(), self.replace.clone(), self.match_case);
                let tab = self.tab_mut();
                let snapshot = tab.snapshot();
                let (changed, count) = doc::replace_all(&snapshot.text, &find, &with, case);
                if count > 0 {
                    let offset = doc::offset_of(&changed, snapshot.cursor.0, 0);
                    tab.history.before_edit(|| snapshot, Instant::now(), true);
                    tab.set_text(&changed, offset);
                    tab.dirty = true;
                }
                self.found = None;
                self.say(match count {
                    0 => "Not found".to_string(),
                    1 => "Replaced 1".to_string(),
                    n => format!("Replaced {n}"),
                });
            }
            Message::ToggleMono => {
                let tab = self.tab_mut();
                tab.monospace = !tab.monospace;
            }
            Message::FontSmaller => self.font_size = (self.font_size - 1.0).max(9.0),
            Message::FontLarger => self.font_size = (self.font_size + 1.0).min(32.0),
            Message::AnswerSave => {
                let Some(pending) = self.asking.take() else { return Task::none() };
                if self.save_tab(self.active) {
                    return self.carry_on(pending);
                }
                if self.tab().path.is_none() {
                    self.after_save_as = Some(pending);
                    return self.save_as_dialog();
                }
            }
            Message::AnswerDiscard => {
                let Some(pending) = self.asking.take() else { return Task::none() };
                self.tab_mut().dirty = false;
                return self.carry_on(pending);
            }
            Message::AnswerCancel => self.asking = None,
            Message::Key(key, mods) => return self.key(key, mods),
        }
        Task::none()
    }

    fn key(&mut self, key: keyboard::Key, mods: keyboard::Modifiers) -> Task<Message> {
        use keyboard::key::Named;
        if let keyboard::Key::Named(named) = key.as_ref() {
            return match named {
                Named::Escape if self.asking.is_some() => self.update(Message::AnswerCancel),
                Named::Escape if self.find_open => self.update(Message::HideFind),
                Named::F3 if mods.shift() => self.update(Message::FindPrevious),
                Named::F3 => self.update(Message::FindNext),
                Named::Tab if mods.control() && !self.tabs.is_empty() => {
                    let n = self.tabs.len();
                    let next = if mods.shift() { (self.active + n - 1) % n } else { (self.active + 1) % n };
                    self.update(Message::Select(next))
                }
                _ => Task::none(),
            };
        }
        if !mods.control() {
            return Task::none();
        }
        let keyboard::Key::Character(c) = key.as_ref() else { return Task::none() };
        let message = match (c.to_lowercase().as_str(), mods.shift()) {
            ("s", true) => Message::SaveAs,
            ("s", false) => Message::Save,
            ("o", _) => Message::Open,
            ("n", _) | ("t", _) => Message::NewTab,
            ("w", _) => Message::CloseTab(self.active),
            ("q", _) => Message::WindowClose,
            ("z", true) | ("y", _) => Message::Redo,
            ("z", false) => Message::Undo,
            ("f", _) => Message::ShowFind(false),
            ("h", _) | ("r", _) => Message::ShowFind(true),
            ("g", true) => Message::FindPrevious,
            ("g", false) => Message::FindNext,
            ("=", _) | ("+", _) => Message::FontLarger,
            ("-", _) => Message::FontSmaller,
            _ => return Task::none(),
        };
        self.update(message)
    }

    fn subscription(&self) -> Subscription<Message> {
        let tick = iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick);
        let look = iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let close = window::close_requests().map(|_| Message::WindowClose);
        let events = event::listen_with(|ev, _status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::PointerReleased),
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => Some(Message::Key(key, modifiers)),
            _ => None,
        });
        Subscription::batch([tick, look, close, events])
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let tab = self.tab();
        let subtitle = match &tab.path {
            Some(path) => path.parent().map(|p| shorten_home(p)).unwrap_or_default(),
            None => String::new(),
        };
        let header = title_bar(
            look,
            Icon::FileText,
            "Saga",
            Some(&subtitle),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let mut body = column![self.tab_strip(), self.toolbar()].spacing(8).height(Length::Fill);
        if let Some(pending) = self.asking {
            body = body.push(self.question(pending));
        }
        if self.find_open {
            body = body.push(self.find_bar());
        }
        body = body.push(self.editor());

        let main = column![
            header,
            container(body)
                .padding(Padding { top: 0.0, right: 12.0, bottom: 6.0, left: 12.0 })
                .width(Length::Fill)
                .height(Length::Fill),
            self.status_bar(),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        let grip = container(
            mouse_area(container(icon(Icon::ResizeGrip, 14.0, with_alpha(look.dim, 0.55))).padding(4))
                .on_press(Message::WindowStartResize)
                .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        let frame = look.clone();
        container(stack![main, grip])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| frame.window_frame(16.0))
            .into()
    }

    fn tab_strip(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut tabs = Row::new().spacing(4).align_y(Alignment::Center);
        for (i, tab) in self.tabs.iter().enumerate() {
            let active = i == self.active;
            let label = if tab.dirty { format!("{} •", tab.name()) } else { tab.name() };
            let l_tab = look.clone();
            let l_close = look.clone();
            let chip = row![
                button(text(label).size(look.sz(12.0)).color(if active { look.text } else { look.dim }))
                    .padding(Padding::from([5, 10]))
                    .style(move |_, s| l_tab.ghost_button(active, s))
                    .on_press(Message::Select(i)),
                button(icon(Icon::Close, 10.0, look.dim))
                    .padding(Padding::from([6, 6]))
                    .style(move |_, s| l_close.ghost_button(false, s))
                    .on_press(Message::CloseTab(i)),
            ]
            .spacing(0)
            .align_y(Alignment::Center);
            let l_chip = look.clone();
            tabs = tabs.push(container(chip).style(move |_| {
                if active { l_chip.glass_card(10.0, 0.75) } else { container::Style::default() }
            }));
        }
        let l_new = look.clone();
        tabs = tabs.push(
            button(icon(Icon::Plus, 13.0, look.dim))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_new.ghost_button(false, s))
                .on_press(Message::NewTab),
        );
        let l_scroll = look.clone();
        scrollable(tabs)
            .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3)))
            .style(move |_, s| l_scroll.scrollable_style(s))
            .width(Length::Fill)
            .into()
    }

    fn toolbar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let tab = self.tab();
        let dirty = tab.dirty;
        let mono = tab.monospace;
        let glass = |label: &'static str, message: Message| {
            let l = look.clone();
            button(text(label).size(look.sz(12.0)))
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l.glass_button(false, s))
                .on_press(message)
        };
        let l_save = look.clone();
        let l_find = look.clone();
        let l_mono = look.clone();
        let l_minus = look.clone();
        let l_plus = look.clone();
        let l_bar = look.clone();
        let find_open = self.find_open;
        let bar = row![
            glass("Open", Message::Open),
            button(
                row![
                    icon(Icon::Save, 13.0, if dirty { look.accent_ink } else { look.text }),
                    text("Save").size(look.sz(12.0)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([6, 11]))
            .style(move |_, s| if dirty { l_save.primary_button(s) } else { l_save.glass_button(false, s) })
            .on_press(Message::Save),
            glass("Save As", Message::SaveAs),
            glass("Undo", Message::Undo),
            glass("Redo", Message::Redo),
            Space::with_width(Length::Fill),
            button(
                row![icon(Icon::Search, 13.0, if find_open { look.accent } else { look.dim }), text("Find").size(look.sz(12.0))]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .padding(Padding::from([6, 10]))
            .style(move |_, s| l_find.glass_button(find_open, s))
            .on_press(if find_open { Message::HideFind } else { Message::ShowFind(false) }),
            button(icon(Icon::Code, 14.0, if mono { look.accent } else { look.dim }))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_mono.ghost_button(mono, s))
                .on_press(Message::ToggleMono),
            button(text("A-").size(look.sz(11.5)))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_minus.ghost_button(false, s))
                .on_press(Message::FontSmaller),
            button(text("A+").size(look.sz(11.5)))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_plus.ghost_button(false, s))
                .on_press(Message::FontLarger),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        container(bar)
            .padding(Padding::from([7, 10]))
            .width(Length::Fill)
            .style(move |_| l_bar.glass_card(12.0, 0.66))
            .into()
    }

    fn question(&self, pending: Pending) -> Element<'_, Message> {
        let look = &self.look;
        let name = self.tab().name();
        let what = match pending {
            Pending::CloseTab(_) => format!("Save the changes to “{name}” before closing it?"),
            Pending::Quit => format!("“{name}” has changes that are not saved. Save them before quitting?"),
        };
        let l_save = look.clone();
        let l_drop = look.clone();
        let l_cancel = look.clone();
        let l_card = look.clone();
        container(
            row![
                text(what).size(look.sz(12.5)).color(look.text),
                Space::with_width(Length::Fill),
                button(text("Save").size(look.sz(12.0)))
                    .padding(Padding::from([6, 12]))
                    .style(move |_, s| l_save.primary_button(s))
                    .on_press(Message::AnswerSave),
                button(text("Don't save").size(look.sz(12.0)))
                    .padding(Padding::from([6, 12]))
                    .style(move |_, s| l_drop.danger_button(s))
                    .on_press(Message::AnswerDiscard),
                button(text("Cancel").size(look.sz(12.0)))
                    .padding(Padding::from([6, 12]))
                    .style(move |_, s| l_cancel.glass_button(false, s))
                    .on_press(Message::AnswerCancel),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8, 12]))
        .width(Length::Fill)
        .style(move |_| l_card.glass_osd(12.0))
        .into()
    }

    fn find_bar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let l_in = look.clone();
        let l_in2 = look.clone();
        let l_prev = look.clone();
        let l_next = look.clone();
        let l_case = look.clone();
        let l_one = look.clone();
        let l_all = look.clone();
        let l_close = look.clone();
        let l_card = look.clone();
        let case = self.match_case;
        let mut bar = row![
            text_input("Find", &self.find)
                .id(find_id())
                .on_input(Message::FindChanged)
                .on_submit(Message::FindNext)
                .size(look.sz(12.5))
                .padding(Padding::from([6, 10]))
                .width(Length::Fixed(240.0))
                .style(move |_, s| l_in.input_style(s)),
            button(text("Previous").size(look.sz(12.0)))
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l_prev.glass_button(false, s))
                .on_press(Message::FindPrevious),
            button(text("Next").size(look.sz(12.0)))
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l_next.glass_button(false, s))
                .on_press(Message::FindNext),
            button(text("Aa").size(look.sz(12.0)))
                .padding(Padding::from([6, 9]))
                .style(move |_, s| l_case.ghost_button(case, s))
                .on_press(Message::ToggleCase),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if self.replace_open {
            bar = bar
                .push(Space::with_width(10))
                .push(
                    text_input("Replace with", &self.replace)
                        .id(text_input::Id::new("saga-replace"))
                        .on_input(Message::ReplaceChanged)
                        .on_submit(Message::ReplaceOne)
                        .size(look.sz(12.5))
                        .padding(Padding::from([6, 10]))
                        .width(Length::Fixed(200.0))
                        .style(move |_, s| l_in2.input_style(s)),
                )
                .push(
                    button(text("Replace").size(look.sz(12.0)))
                        .padding(Padding::from([6, 10]))
                        .style(move |_, s| l_one.glass_button(false, s))
                        .on_press(Message::ReplaceOne),
                )
                .push(
                    button(text("Replace all").size(look.sz(12.0)))
                        .padding(Padding::from([6, 10]))
                        .style(move |_, s| l_all.glass_button(false, s))
                        .on_press(Message::ReplaceAll),
                );
        } else {
            let l_more = look.clone();
            bar = bar.push(
                button(text("Replace…").size(look.sz(12.0)))
                    .padding(Padding::from([6, 10]))
                    .style(move |_, s| l_more.ghost_button(false, s))
                    .on_press(Message::ShowFind(true)),
            );
        }
        bar = bar.push(Space::with_width(Length::Fill)).push(
            button(icon(Icon::Close, 11.0, look.dim))
                .padding(Padding::from([6, 7]))
                .style(move |_, s| l_close.ghost_button(false, s))
                .on_press(Message::HideFind),
        );
        container(bar)
            .padding(Padding::from([6, 10]))
            .width(Length::Fill)
            .style(move |_| l_card.glass_card(12.0, 0.66))
            .into()
    }

    fn editor(&self) -> Element<'_, Message> {
        let look = &self.look;
        let tab = self.tab();
        let l_editor = look.clone();
        let finding = self.finding;
        let theme = if look.light { iced::highlighter::Theme::InspiredGitHub } else { iced::highlighter::Theme::Base16Ocean };
        text_editor(&tab.content)
            .placeholder("Start typing, or open a file with Ctrl+O")
            .on_action(Message::Edit)
            .font(if tab.monospace { Font::MONOSPACE } else { Font::DEFAULT })
            .size(self.font_size * look.text_scale)
            .padding(14)
            .height(Length::Fill)
            .wrapping(Wrapping::WordOrGlyph)
            .key_binding(move |press| {
                // Right after Find, Enter (Shift+Enter) goes to the next (previous) match
                // instead of replacing the selected match with a new line.
                if finding && matches!(press.key.as_ref(), keyboard::Key::Named(keyboard::key::Named::Enter)) {
                    return Some(Binding::Custom(if press.modifiers.shift() { Message::FindPrevious } else { Message::FindNext }));
                }
                // Tab indents (the editor would otherwise drop it).
                if matches!(press.key.as_ref(), keyboard::Key::Named(keyboard::key::Named::Tab))
                    && !press.modifiers.control()
                    && press.status == text_editor::Status::Focused
                {
                    return Some(Binding::Insert('\t'));
                }
                Binding::from_key_press(press)
            })
            .style(move |_, s| l_editor.editor_style(s))
            .highlight(&tab.syntax, theme)
            .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let tab = self.tab();
        let (line, column) = tab.content.cursor_position();
        let line_text = tab.content.line(line).map(|l| l.to_string()).unwrap_or_default();
        let column_chars = line_text.get(..column).map_or(column, |s| s.chars().count());
        let where_ = match &tab.path {
            Some(path) => path.display().to_string(),
            None => "Not saved yet".to_string(),
        };
        let kind = match tab.syntax.as_str() {
            "txt" => "Plain text".to_string(),
            other => other.to_uppercase(),
        };
        let ending = if tab.crlf { "CRLF" } else { "LF" };
        container(
            row![
                text(where_).size(look.sz(11.0)).color(look.dim),
                Space::with_width(Length::Fill),
                text(self.status.clone()).size(look.sz(11.0)).color(look.accent),
                text(format!("Ln {}, Col {}", line + 1, column_chars + 1)).size(look.sz(11.0)).color(look.dim),
                text(kind).size(look.sz(11.0)).color(look.dim),
                text(ending).size(look.sz(11.0)).color(look.dim),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding(Padding { top: 2.0, right: 24.0, bottom: 8.0, left: 16.0 })
        .width(Length::Fill)
        .into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        // Alternate a tiny alpha so tiny-skia redraws fully (as in Mímir and Bragi).
        let alpha = if self.frame_parity { 0.0001 } else { 0.0 };
        iced::application::Appearance { background_color: Color::from_rgba(0.0, 0.0, 0.0, alpha), text_color: self.look.text }
    }
}

/// Applies an editor action. cosmic-text 0.12 strips one control character from the end of
/// every piece of inserted text (meant for a newline), so a typed tab, or pasted text ending
/// in one, would vanish: insert a space after it and take the space away again.
fn perform_edit(content: &mut text_editor::Content, action: Action) {
    let text = match &action {
        Action::Edit(Edit::Insert('\t')) => Some("\t".to_string()),
        Action::Edit(Edit::Paste(t)) if t.ends_with('\t') => Some(t.to_string()),
        _ => None,
    };
    match text {
        Some(text) => {
            content.perform(Action::Edit(Edit::Paste(Arc::new(text + " "))));
            content.perform(Action::Edit(Edit::Backspace));
        }
        None => content.perform(action),
    }
}

/// Gives the keyboard focus to the editor: the one focusable widget without an id (the find and
/// replace boxes have ids).
struct FocusEditor;

impl<T> iced::advanced::widget::Operation<T> for FocusEditor {
    fn container(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: iced::Rectangle,
        operate_on_children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>),
    ) {
        operate_on_children(self);
    }

    fn focusable(&mut self, state: &mut dyn iced::advanced::widget::operation::Focusable, id: Option<&iced::advanced::widget::Id>) {
        if id.is_none() {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

/// `/home/me/Documents` → `~/Documents`.
fn shorten_home(path: &Path) -> String {
    let home = valkyrie_core::dirs::home();
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// A command-line argument as a path (`file://` addresses from Files included).
fn cli_path(arg: &str) -> Option<PathBuf> {
    if arg.is_empty() || arg.starts_with('-') {
        return None;
    }
    let Some(raw) = arg.strip_prefix("file://localhost").or_else(|| arg.strip_prefix("file://")) else {
        return Some(PathBuf::from(arg));
    };
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let decoded = String::from_utf8(out).ok()?;
    decoded.starts_with('/').then(|| PathBuf::from(decoded))
}

fn main() -> iced::Result {
    let paths: Vec<PathBuf> = std::env::args().skip(1).filter_map(|a| cli_path(&a)).collect();
    iced::application("Saga — ValkyrieOS Text Editor", Saga::update, Saga::view)
        .subscription(Saga::subscription)
        .theme(Saga::theme)
        .style(Saga::app_style)
        .antialiasing(true)
        .window(window::Settings {
            // Here, not with `.exit_on_close_request()`: `.window()` replaces all the window
            // settings, so Odin's close (Super+Q) would quit without asking about unsaved work.
            exit_on_close_request: false,
            size: Size::new(1000.0, 700.0),
            min_size: Some(Size::new(560.0, 380.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(move || Saga::new(paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_from_files_become_paths() {
        assert_eq!(cli_path("file:///home/a/My%20Notes.txt"), Some(PathBuf::from("/home/a/My Notes.txt")));
        assert_eq!(cli_path("/etc/hosts"), Some(PathBuf::from("/etc/hosts")));
        assert_eq!(cli_path("--help"), None);
    }
}

#[cfg(test)]
mod tab_tests {
    use super::*;

    #[test]
    fn tabs_are_kept() {
        let mut c: text_editor::Content = text_editor::Content::with_text("ab");
        c.perform(Action::Move(Motion::End));
        perform_edit(&mut c, Action::Edit(Edit::Insert('\t')));
        perform_edit(&mut c, Action::Edit(Edit::Insert('c')));
        perform_edit(&mut c, Action::Edit(Edit::Paste(Arc::new("x\t".into()))));
        assert_eq!(c.text(), "ab\tcx\t\n");
        assert_eq!(c.cursor_position(), (0, 6));
    }
}
