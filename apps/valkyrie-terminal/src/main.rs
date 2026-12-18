//! `valkyrie-term` (Týr): the ValkyrieOS terminal. Tabs, split panes, a 10,000-line scrollback
//! with search, copy and paste, font zoom, and the ValkyrieOS colours on frosted glass.
//!
//! Each window is its own process and ends when its last program does: callers such as
//! `valkyrie_core::run::in_terminal` start `valkyrie-terminal -- …` and wait for it.

mod keys;
mod palette;
mod screen;
mod session;
mod settings;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Boundary, Column as GridColumn, Direction, Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    term::{search::RegexSearch, TermMode},
};
use iced::{
    event, keyboard, mouse,
    widget::{button, canvas, column, container, mouse_area, pane_grid, row, stack, text, text_input, Column, Row, Space},
    window, Alignment, Color, Element, Length, Padding, Point, Size, Subscription, Task,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use valkyrie_theme::{icon, title_bar, with_alpha, Icon, Look};

use crate::{
    palette::Scheme,
    screen::{Metrics, Mouse, Screen},
    session::{Cells, Id, Note, Session, Start},
    settings::{PaletteChoice, Preferences},
};

const APP_ID: &str = "org.valkyrieos.Terminal";
const FONT_SIZE: f32 = 14.0;
const MENU_WIDTH: f32 = 220.0;

fn search_id() -> text_input::Id {
    text_input::Id::new("tyr-search")
}

fn rename_tab_id() -> text_input::Id {
    text_input::Id::new("tyr-rename-tab")
}

/// The channel sessions report on; the window's subscription takes the receiving end once.
type Notes = (UnboundedSender<(Id, Note)>, Mutex<Option<UnboundedReceiver<(Id, Note)>>>);

fn notes() -> &'static Notes {
    static NOTES: OnceLock<Notes> = OnceLock::new();
    NOTES.get_or_init(|| {
        let (tx, rx) = unbounded_channel();
        (tx, Mutex::new(Some(rx)))
    })
}

fn note_stream() -> impl iced::futures::Stream<Item = Message> {
    let receiver = notes().1.lock().unwrap().take();
    iced::futures::stream::unfold(receiver, |receiver| async move {
        let mut receiver = receiver?;
        let (id, note) = receiver.recv().await?;
        Some((Message::Note(id, note), Some(receiver)))
    })
}

/// A program on screen.
struct Pane {
    session: Session,
    cache: canvas::Cache,
}

/// A tab: one or more panes.
struct Tab {
    grid: pane_grid::State<Id>,
    focus: pane_grid::Pane,
    title: Option<String>,
}

struct Search {
    query: String,
    /// The match shown now.
    found: Option<std::ops::RangeInclusive<GridPoint>>,
    missing: bool,
    invalid: bool,
}

struct Menu {
    id: Id,
    position: Point,
    link: Option<String>,
}

#[derive(Debug, Clone)]
enum Message {
    Note(Id, Note),
    Key { key: keyboard::Key, physical: keyboard::key::Physical, text: Option<String>, modifiers: keyboard::Modifiers },
    Modifiers(keyboard::Modifiers),
    Mouse(Id, Mouse),
    FocusPane(pane_grid::Pane),
    ResizeSplit(pane_grid::ResizeEvent),
    NewTab,
    CloseTab(usize),
    SelectTab(usize),
    RenameTab(usize),
    RenameChanged(String),
    ConfirmRenameTab,
    CancelRenameTab,
    Split(pane_grid::Axis),
    ClosePane,
    Copy,
    SelectAll,
    CopyAll,
    Paste,
    PastePrimary,
    Pasted(Option<String>),
    Zoom(i8),
    ShowSearch,
    SearchChanged(String),
    /// Search again: `true` for older (further up), `false` for newer.
    SearchStep(bool),
    HideSearch,
    CloseMenu,
    OpenLink(String),
    ReloadLook,
    PointerMoved(Point),
    PointerReleased,
    WindowResized(Size),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
    ConfirmClose,
    CancelClose,
    ShowSettings,
    CloseSettings,
    FontStep(i8),
    PaletteStep,
    ScrollbackStep,
    ResetSettings,
    ToggleSetting(&'static str),
    WheelStep,
    CycleSetting(&'static str),
}

struct Tyr {
    look: Look,
    scheme: Scheme,
    preferences: Preferences,
    metrics: Metrics,
    font_size: f32,
    panes: HashMap<Id, Pane>,
    tabs: Vec<Tab>,
    active: usize,
    modifiers: keyboard::Modifiers,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    frame_parity: bool,
    search: Option<Search>,
    menu: Option<Menu>,
    rename_tab: Option<usize>,
    rename_value: String,
    settings_open: bool,
    confirm_close: bool,
    /// A program that could not start.
    error: Option<String>,
    /// Mouse buttons held down that the program is being told about.
    reporting: Option<keys::Button>,
}

fn scheme_for(look: &Look) -> Scheme {
    if look.contrast {
        palette::CONTRAST
    } else if look.light {
        palette::LIGHT
    } else {
        palette::DARK
    }
}

fn preferred_scheme(look: &Look, choice: PaletteChoice) -> Scheme {
    match choice {
        PaletteChoice::System => scheme_for(look),
        PaletteChoice::Dark => palette::DARK,
        PaletteChoice::Light => palette::LIGHT,
        PaletteChoice::HighContrast => palette::CONTRAST,
    }
}

impl Tyr {
    fn new(start: Start) -> (Self, Task<Message>) {
        let look = Look::load();
        let preferences = settings::load();
        let font_size = preferences.font_size.unwrap_or(FONT_SIZE * look.text_scale.clamp(0.75, 2.0));
        let metrics = Metrics::new(font_size, preferences.system_font, preferences.line_spacing);
        let mut tyr = Self {
            scheme: preferred_scheme(&look, preferences.palette),
            preferences,
            metrics,
            font_size,
            look,
            panes: HashMap::new(),
            tabs: Vec::new(),
            active: 0,
            modifiers: keyboard::Modifiers::empty(),
            window_size: Size::new(900.0, 580.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            frame_parity: false,
            search: None,
            menu: None,
            rename_tab: None,
            rename_value: String::new(),
            settings_open: false,
            confirm_close: false,
            error: None,
            reporting: None,
        };
        let cells = tyr.window_cells(false);
        if let Some(id) = tyr.spawn(&start, cells) {
            let (grid, focus) = pane_grid::State::new(id);
            tyr.tabs.push(Tab { grid, focus, title: None });
        }
        (tyr, Task::none())
    }

    /// Starts a program; its id, or `None` (and the reason shown) when it could not start.
    /// The cells a pane filling the window gets (`strip`: with the tab strip shown). Programs
    /// start at the size they will have, so the first thing they print (fastfetch) fits.
    fn window_cells(&self, strip: bool) -> Cells {
        let chrome = 46.0 + 8.0 + if strip { 38.0 } else { 0.0 } + if self.search.is_some() { 38.0 } else { 0.0 };
        self.metrics.cells_for(Size::new(self.window_size.width - 16.0, self.window_size.height - chrome))
    }

    /// The cells of each half when the focused pane is split.
    fn half_cells(&self, axis: pane_grid::Axis) -> Cells {
        let m = self.metrics;
        let Some(now) = self.focused().map(|p| p.session.cells()) else { return self.window_cells(false) };
        let width = now.columns as f32 * m.cell_width + 2.0 * screen::PAD;
        let height = now.lines as f32 * m.cell_height + 2.0 * screen::PAD;
        let half = match axis {
            pane_grid::Axis::Vertical => Size::new((width - 6.0) / 2.0, height),
            pane_grid::Axis::Horizontal => Size::new(width, (height - 6.0) / 2.0),
        };
        m.cells_for(half)
    }

    fn spawn(&mut self, start: &Start, cells: Cells) -> Option<Id> {
        match Session::spawn(start, cells, self.preferences.scrollback_lines, notes().0.clone()) {
            Ok(session) => {
                let id = session.id;
                self.panes.insert(id, Pane { session, cache: canvas::Cache::new() });
                Some(id)
            }
            Err(e) => {
                eprintln!("valkyrie-term: {e}");
                self.error = Some(e.to_string());
                None
            }
        }
    }

    fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_name(&self, index: usize) -> String {
        let Some(tab) = self.tabs.get(index) else { return String::new() };
        tab.title.clone().unwrap_or_else(|| {
            tab.grid.get(tab.focus).and_then(|id| self.panes.get(id))
                .map(|pane| pane.session.name()).unwrap_or_default()
        })
    }

    /// The program the keyboard goes to.
    fn focused(&self) -> Option<&Pane> {
        let tab = self.tab()?;
        self.panes.get(tab.grid.get(tab.focus)?)
    }

    fn focused_id(&self) -> Option<Id> {
        self.focused().map(|p| p.session.id)
    }

    /// Where a new tab or pane starts: where the focused program is now.
    fn here(&self, inherit_cwd: bool) -> Start {
        Start { command: None, cwd: if inherit_cwd { self.focused().and_then(|p| p.session.cwd()) } else { std::env::var_os("HOME").map(PathBuf::from) } }
    }

    fn redraw_all(&self) {
        for pane in self.panes.values() {
            pane.cache.clear();
        }
    }

    fn write(&self, id: Id, bytes: Vec<u8>) {
        if let Some(pane) = self.panes.get(&id) {
            if bytes.is_empty() {
                return;
            }
            // Typing brings the view back to the bottom.
            let mut term = pane.session.term.lock();
            if self.preferences.scroll_on_input && term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
                drop(term);
                pane.cache.clear();
            }
            pane.session.write(bytes);
        }
    }

    /// A program ended: its pane goes, then its tab, then the window.
    fn remove(&mut self, id: Id) -> Task<Message> {
        self.panes.remove(&id);
        if let Some(index) = self.tabs.iter().position(|t| t.grid.iter().any(|(_, &pane_id)| pane_id == id)) {
            let tab = &mut self.tabs[index];
            let pane = tab.grid.iter().find(|(_, &pane_id)| pane_id == id).map(|(p, _)| *p);
            if let Some(pane) = pane {
                if tab.grid.len() > 1 {
                    if let Some((_, sibling)) = tab.grid.close(pane) {
                        if tab.focus == pane {
                            tab.focus = sibling;
                        }
                    }
                } else {
                    self.tabs.remove(index);
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len().saturating_sub(1);
                    } else if index < self.active {
                        self.active -= 1;
                    }
                }
            }
        }
        self.menu = self.menu.take().filter(|m| m.id != id);
        if self.tabs.is_empty() && self.error.is_none() {
            return iced::exit();
        }
        Task::none()
    }

    fn close_all(&mut self) -> Task<Message> {
        self.tabs.clear();
        self.panes.clear();
        iced::exit()
    }

    fn selection_text(&self) -> Option<String> {
        let pane = self.focused()?;
        pane.session.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.frame_parity = !self.frame_parity;
        match message {
            Message::Note(id, note) => match note {
                Note::Changed => {
                    if let Some(pane) = self.panes.get(&id) {
                        pane.session.seen();
                        pane.cache.clear();
                    }
                }
                Note::Title(title) => {
                    if let Some(pane) = self.panes.get_mut(&id) {
                        pane.session.set_title(title);
                    }
                }
                Note::Copy(text) => {
                    if self.preferences.application_clipboard { return iced::clipboard::write(text); }
                }
                Note::Exited(_) => return self.remove(id),
            },
            Message::Key { key, physical, text, modifiers } => return self.key(key, physical, text, modifiers),
            Message::Modifiers(modifiers) => self.modifiers = modifiers,
            Message::Mouse(id, event) => return self.mouse(id, event),
            Message::FocusPane(pane) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.focus = pane;
                }
                self.menu = None;
                self.redraw_all();
            }
            Message::ResizeSplit(pane_grid::ResizeEvent { split, ratio }) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.grid.resize(split, ratio.clamp(0.1, 0.9));
                }
            }
            Message::NewTab => {
                self.menu = None;
                let start = self.here(self.preferences.inherit_cwd);
                let cells = self.window_cells(true);
                if let Some(id) = self.spawn(&start, cells) {
                    let (grid, focus) = pane_grid::State::new(id);
                    let index = if self.preferences.tabs_next_to_active {
                        (self.active + 1).min(self.tabs.len())
                    } else { self.tabs.len() };
                    if let Some(rename) = self.rename_tab.as_mut() {
                        if *rename >= index { *rename += 1; }
                    }
                    self.tabs.insert(index, Tab { grid, focus, title: None });
                    self.active = index;
                }
            }
            Message::CloseTab(index) => {
                if self.rename_tab == Some(index) {
                    self.rename_tab = None;
                }
                if index < self.tabs.len() {
                    let ids: Vec<Id> = self.tabs[index].grid.iter().map(|(_, &id)| id).collect();
                    let mut task = Task::none();
                    for id in ids {
                        task = self.remove(id);
                    }
                    return task;
                }
            }
            Message::SelectTab(index) => {
                if index < self.tabs.len() {
                    self.active = index;
                    self.menu = None;
                    self.redraw_all();
                }
            }
            Message::RenameTab(index) => {
                if index < self.tabs.len() {
                    self.rename_value = self.tab_name(index);
                    self.rename_tab = Some(index);
                    self.menu = None;
                    return Task::batch([text_input::focus(rename_tab_id()), text_input::select_all(rename_tab_id())]);
                }
            }
            Message::RenameChanged(value) => self.rename_value = value,
            Message::ConfirmRenameTab => {
                if let Some(index) = self.rename_tab.take() {
                    let title: String = self.rename_value.chars().filter(|ch| !ch.is_control()).take(60).collect();
                    let title = title.trim().to_string();
                    if let Some(tab) = self.tabs.get_mut(index) {
                        tab.title = (!title.is_empty()).then_some(title);
                    }
                    self.rename_value.clear();
                }
            }
            Message::CancelRenameTab => {
                self.rename_tab = None;
                self.rename_value.clear();
            }
            Message::Split(axis) => {
                self.menu = None;
                let start = self.here(self.preferences.split_inherit_cwd);
                let cells = self.half_cells(axis);
                if self.tab().is_some() {
                    if let Some(id) = self.spawn(&start, cells) {
                        let tab = &mut self.tabs[self.active];
                        if let Some((pane, _)) = tab.grid.split(axis, tab.focus, id) {
                            tab.focus = pane;
                        }
                        self.redraw_all();
                    }
                }
            }
            Message::ClosePane => {
                self.menu = None;
                if let Some(id) = self.focused_id() {
                    return self.remove(id);
                }
            }
            Message::SelectAll | Message::CopyAll => {
                let copy = matches!(message, Message::CopyAll);
                self.menu = None;
                if let Some(pane) = self.focused() {
                    let mut term = pane.session.term.lock();
                    let mut selection = Selection::new(
                        SelectionType::Simple,
                        GridPoint::new(term.topmost_line(), GridColumn(0)),
                        Side::Left,
                    );
                    selection.update(
                        GridPoint::new(term.bottommost_line(), GridColumn(term.columns() - 1)),
                        Side::Right,
                    );
                    let previous = term.selection.replace(selection);
                    let content = if copy { term.selection_to_string() } else { None };
                    if copy {
                        term.selection = previous;
                    }
                    drop(term);
                    pane.cache.clear();
                    if let Some(content) = content {
                        return iced::clipboard::write(content);
                    }
                }
            }
            Message::Copy => {
                self.menu = None;
                if let Some(text) = self.selection_text() {
                    return iced::clipboard::write(text);
                }
            }
            Message::Paste => {
                self.menu = None;
                return iced::clipboard::read().map(Message::Pasted);
            }
            Message::PastePrimary => return iced::clipboard::read_primary().map(Message::Pasted),
            Message::Pasted(Some(content)) => {
                if let Some(pane) = self.focused() {
                    let bracketed = pane.session.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                    let id = pane.session.id;
                    self.write(id, keys::paste(&content, bracketed));
                }
            }
            Message::Pasted(None) => {}
            Message::Zoom(step) => {
                self.font_size = match step {
                    0 => FONT_SIZE * self.look.text_scale.clamp(0.75, 2.0),
                    s => (self.font_size + s as f32).clamp(8.0, 40.0),
                };
                self.preferences.font_size = if step == 0 { None } else { Some(self.font_size) };
                let _ = settings::save(&self.preferences);
                self.metrics = Metrics::new(self.font_size, self.preferences.system_font, self.preferences.line_spacing);
                self.redraw_all();
            }
            Message::ShowSettings => {
                self.menu = None;
                self.settings_open = true;
            }
            Message::CloseSettings => self.settings_open = false,
            Message::ConfirmClose => return self.close_all(),
            Message::CancelClose => self.confirm_close = false,
            Message::FontStep(step) => {
                self.font_size = (self.font_size + step as f32).clamp(8.0, 40.0);
                self.preferences.font_size = Some(self.font_size);
                let _ = settings::save(&self.preferences);
                self.metrics = Metrics::new(self.font_size, self.preferences.system_font, self.preferences.line_spacing);
                self.redraw_all();
            }
            Message::PaletteStep => {
                self.preferences.palette = match self.preferences.palette {
                    PaletteChoice::System => PaletteChoice::Dark,
                    PaletteChoice::Dark => PaletteChoice::Light,
                    PaletteChoice::Light => PaletteChoice::HighContrast,
                    PaletteChoice::HighContrast => PaletteChoice::System,
                };
                self.scheme = preferred_scheme(&self.look, self.preferences.palette);
                let _ = settings::save(&self.preferences);
                self.redraw_all();
            }
            Message::ScrollbackStep => {
                self.preferences.scrollback_lines = match self.preferences.scrollback_lines {
                    1_000 => 5_000,
                    5_000 => 10_000,
                    10_000 => 25_000,
                    25_000 => 50_000,
                    _ => 1_000,
                };
                let _ = settings::save(&self.preferences);
            }
            Message::CycleSetting(name) => {
                match name {
                    "cursor_style" => self.preferences.cursor_style = (self.preferences.cursor_style + 1) % 5,
                    "search_case" => self.preferences.search_case = (self.preferences.search_case + 1) % 3,
                    "line_spacing" => self.preferences.line_spacing = match self.preferences.line_spacing {
                        115 => 132, 132 => 145, 145 => 160, _ => 115,
                    },
                    _ => return Task::none(),
                }
                self.metrics = Metrics::new(self.font_size, self.preferences.system_font, self.preferences.line_spacing);
                if let Some(search) = self.search.as_mut() { search.found = None; }
                self.redraw_all();
                let _ = settings::save(&self.preferences);
            }
            Message::ToggleSetting(name) => {
                match name {
                    "tabs_next_to_active" => self.preferences.tabs_next_to_active = !self.preferences.tabs_next_to_active,
                    "split_inherit_cwd" => self.preferences.split_inherit_cwd = !self.preferences.split_inherit_cwd,
                    "number_tabs" => self.preferences.number_tabs = !self.preferences.number_tabs,
                    "alternate_scroll" => self.preferences.alternate_scroll = !self.preferences.alternate_scroll,
                    "application_clipboard" => self.preferences.application_clipboard = !self.preferences.application_clipboard,
                    "system_font" => self.preferences.system_font = !self.preferences.system_font,
                    "show_scrollbar" => self.preferences.show_scrollbar = !self.preferences.show_scrollbar,
                    "regex_search" => self.preferences.regex_search = !self.preferences.regex_search,
                    "inherit_cwd" => self.preferences.inherit_cwd = !self.preferences.inherit_cwd,
                    "copy_on_select" => self.preferences.copy_on_select = !self.preferences.copy_on_select,
                    "primary_selection" => self.preferences.primary_selection = !self.preferences.primary_selection,
                    "middle_paste" => self.preferences.middle_paste = !self.preferences.middle_paste,
                    "ctrl_links" => self.preferences.ctrl_links = !self.preferences.ctrl_links,
                    "scroll_on_input" => self.preferences.scroll_on_input = !self.preferences.scroll_on_input,
                    "confirm_close" => self.preferences.confirm_close = !self.preferences.confirm_close,
                    "search_selection" => self.preferences.search_selection = !self.preferences.search_selection,
                    _ => return Task::none(),
                }
                self.metrics = Metrics::new(self.font_size, self.preferences.system_font, self.preferences.line_spacing);
                if let Some(search) = self.search.as_mut() { search.found = None; }
                self.redraw_all();
                let _ = settings::save(&self.preferences);
            }
            Message::WheelStep => {
                self.preferences.wheel_multiplier = self.preferences.wheel_multiplier % 5 + 1;
                let _ = settings::save(&self.preferences);
            }
            Message::ResetSettings => {
                self.preferences = Preferences::default();
                self.font_size = FONT_SIZE * self.look.text_scale.clamp(0.75, 2.0);
                self.metrics = Metrics::new(self.font_size, self.preferences.system_font, self.preferences.line_spacing);
                self.scheme = preferred_scheme(&self.look, self.preferences.palette);
                let _ = settings::save(&self.preferences);
                self.redraw_all();
            }
            Message::ShowSearch => {
                self.menu = None;
                if self.search.is_none() {
                    self.search = Some(Search { query: if self.preferences.search_selection { self.selection_text().unwrap_or_default() } else { String::new() }, found: None, missing: false, invalid: false });
                }
                // The words already there are selected, so typing replaces them.
                return Task::batch([text_input::focus(search_id()), text_input::select_all(search_id())]);
            }
            Message::SearchChanged(query) => {
                if let Some(search) = self.search.as_mut() {
                    search.query = query;
                    search.found = None;
                }
                self.find(true);
            }
            Message::SearchStep(older) => self.find(older),
            Message::HideSearch => {
                self.search = None;
                if let Some(pane) = self.focused() {
                    pane.session.term.lock().selection = None;
                    pane.cache.clear();
                }
            }
            Message::CloseMenu => self.menu = None,
            Message::OpenLink(link) => {
                self.menu = None;
                let _ = std::process::Command::new("xdg-open")
                    .arg(link)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map(|mut child| std::thread::spawn(move || child.wait()));
            }
            Message::ReloadLook => {
                let look = Look::load();
                let scheme = preferred_scheme(&look, self.preferences.palette);
                let changed = scheme != self.scheme || look.accent != self.look.accent;
                self.look = look;
                self.scheme = scheme;
                if changed {
                    self.redraw_all();
                }
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start, size)) = self.resizing {
                    let next = Size::new(
                        (size.width + p.x - start.x).max(420.0),
                        (size.height + p.y - start.y).max(260.0),
                    );
                    self.window_size = next;
                    return window::get_latest().and_then(move |id| window::resize(id, next));
                }
            }
            Message::PointerReleased => self.resizing = None,
            Message::WindowResized(size) => self.window_size = size,
            Message::WindowDrag => return window::get_latest().and_then(window::drag),
            Message::WindowMinimize => return window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => return window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => self.resizing = Some((self.cursor_pos, self.window_size)),
            Message::WindowClose => {
                if self.preferences.confirm_close && self.panes.values().any(|pane| pane.session.has_active_program()) {
                    self.confirm_close = true;
                } else {
                    return self.close_all();
                }
            }
        }
        Task::none()
    }

    fn key(
        &mut self,
        key: keyboard::Key,
        physical: keyboard::key::Physical,
        text: Option<String>,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        use keyboard::key::Named as K;
        self.modifiers = modifiers;
        let ctrl = modifiers.control();
        let shift = modifiers.shift();
        let alt = modifiers.alt();
        // The letter of the key itself, whatever the layout (Ctrl+C on a Cyrillic layout too).
        let ch = match &key {
            keyboard::Key::Character(c) => {
                let c = c.chars().next().map(|c| c.to_ascii_lowercase());
                match c {
                    Some(c) if c.is_ascii() => Some(c),
                    _ => latin_of(physical).or(c),
                }
            }
            keyboard::Key::Named(K::Space) => Some(' '),
            _ => None,
        };

        if self.menu.is_some() && key == keyboard::Key::Named(K::Escape) {
            self.menu = None;
            return Task::none();
        }
        if self.confirm_close {
            if key == keyboard::Key::Named(K::Escape) {
                self.confirm_close = false;
            }
            return Task::none();
        }
        if self.rename_tab.is_some() {
            if key == keyboard::Key::Named(K::Escape) {
                self.rename_tab = None;
                self.rename_value.clear();
            }
            return Task::none();
        }
        if self.settings_open {
            if key == keyboard::Key::Named(K::Escape) {
                self.settings_open = false;
            }
            return Task::none();
        }
        if ctrl && shift && !alt {
            let action = match ch {
                Some('t') => Some(Message::NewTab),
                Some('w') => Some(Message::CloseTab(self.active)),
                Some('c') => Some(Message::Copy),
                Some('a') => Some(Message::SelectAll),
                Some('v') => Some(Message::Paste),
                Some('f') => Some(Message::ShowSearch),
                Some('e') => Some(Message::Split(pane_grid::Axis::Vertical)),
                Some('o') => Some(Message::Split(pane_grid::Axis::Horizontal)),
                Some('x') => Some(Message::ClosePane),
                Some('+') | Some('=') => Some(Message::Zoom(1)),
                _ => None,
            };
            if let Some(action) = action {
                return self.update(action);
            }
        }
        if ctrl && !alt && key == keyboard::Key::Named(K::Tab) && self.tabs.len() > 1 {
            let n = self.tabs.len();
            let index = if shift { (self.active + n - 1) % n } else { (self.active + 1) % n };
            return self.update(Message::SelectTab(index));
        }
        if ctrl && !shift && !alt {
            match ch {
                Some('=') | Some('+') => return self.update(Message::Zoom(1)),
                Some('-') => return self.update(Message::Zoom(-1)),
                Some('0') => return self.update(Message::Zoom(0)),
                Some(',') => return self.update(Message::ShowSettings),
                _ => {}
            }
        }
        if shift && !ctrl && !alt {
            let scroll = match key {
                keyboard::Key::Named(K::PageUp) => Some(Scroll::PageUp),
                keyboard::Key::Named(K::PageDown) => Some(Scroll::PageDown),
                keyboard::Key::Named(K::Home) => Some(Scroll::Top),
                keyboard::Key::Named(K::End) => Some(Scroll::Bottom),
                _ => None,
            };
            if let (Some(scroll), Some(pane)) = (scroll, self.focused()) {
                if !pane.session.term.lock().mode().contains(TermMode::ALT_SCREEN) {
                    pane.session.term.lock().scroll_display(scroll);
                    pane.cache.clear();
                    return Task::none();
                }
            }
        }
        if key == keyboard::Key::Named(K::Escape) && self.search.is_some() && !ctrl && !shift && !alt {
            return self.update(Message::HideSearch);
        }

        let Some(pane) = self.focused() else { return Task::none() };
        let id = pane.session.id;
        let term_mode = *pane.session.term.lock().mode();
        let app_cursor = term_mode.contains(TermMode::APP_CURSOR);
        let mods = keys::Mods { shift, alt, ctrl };
        let named = match &key {
            keyboard::Key::Named(k) => named_key(*k),
            _ => None,
        };
        // Event types alone change nothing here: only presses are reported, which is their default.
        if term_mode.intersects(TermMode::DISAMBIGUATE_ESC_CODES | TermMode::REPORT_ALL_KEYS_AS_ESC) {
            let kitty_key = named.map(keys::KittyKey::Named).or_else(|| {
                let c = match &key {
                    keyboard::Key::Character(chars) => chars.chars().next(),
                    keyboard::Key::Named(K::Space) => Some(' '),
                    _ => None,
                };
                c.map(keys::KittyKey::Char)
            });
            let wants = keys::Kitty {
                all_keys: term_mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC),
                alternate_keys: term_mode.contains(TermMode::REPORT_ALTERNATE_KEYS),
                associated_text: term_mode.contains(TermMode::REPORT_ASSOCIATED_TEXT),
            };
            let typed = text.as_deref().unwrap_or("");
            if let Some(bytes) = kitty_key.and_then(|k| keys::kitty(k, typed, mods, modifiers.logo(), wants)) {
                self.write(id, bytes);
                return Task::none();
            }
        }
        let bytes = match (&key, named) {
            (_, Some(named)) => Some(keys::named(named, mods, app_cursor)),
            (keyboard::Key::Named(K::Space), _) => Some(keys::character(Some(' '), " ", mods)),
            (keyboard::Key::Character(_), _) => Some(keys::character(ch, text.as_deref().unwrap_or(""), mods)),
            _ => text.as_deref().map(|t| keys::character(None, t, mods)),
        };
        if let Some(bytes) = bytes.filter(|b| !b.is_empty()) {
            self.write(id, bytes);
        }
        Task::none()
    }

    fn mouse(&mut self, id: Id, event: Mouse) -> Task<Message> {
        // A click in a pane gives it the keyboard.
        if let Mouse::Press { .. } = event {
            let mut moved = false;
            if let Some(tab) = self.tabs.get_mut(self.active) {
                let pane = tab.grid.iter().find(|(_, &pane_id)| pane_id == id).map(|(p, _)| *p);
                if let Some(pane) = pane.filter(|p| *p != tab.focus) {
                    tab.focus = pane;
                    moved = true;
                }
            }
            if moved {
                self.redraw_all();
            }
            self.menu = None;
        }
        let Some(pane) = self.panes.get(&id) else { return Task::none() };
        let mode = *pane.session.term.lock().mode();
        let mods = keys::Mods { shift: self.modifiers.shift(), alt: self.modifiers.alt(), ctrl: self.modifiers.control() };
        // Programs that take the mouse (htop, vim with the mouse on) get it, unless Shift is held.
        let reporting = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift;
        let sgr = mode.contains(TermMode::SGR_MOUSE);
        let report_mods = keys::Mods { shift: false, ..mods };

        match event {
            Mouse::Press { at, button, clicks } => {
                if reporting {
                    self.reporting = Some(button);
                    self.write(id, keys::mouse(button, true, false, at.column, at.line, report_mods, sgr));
                    return Task::none();
                }
                match button {
                    keys::Button::Left => {
                        let mut term = pane.session.term.lock();
                        let point = at.point(term.grid().display_offset());
                        if mods.ctrl && self.preferences.ctrl_links {
                            if let Some(link) = link_at(&term, point) {
                                drop(term);
                                return self.update(Message::OpenLink(link));
                            }
                        }
                        let kind = match clicks {
                            2 => SelectionType::Semantic,
                            3 => SelectionType::Lines,
                            _ => SelectionType::Simple,
                        };
                        match term.selection.as_mut() {
                            Some(selection) if mods.shift => selection.update(point, at.side),
                            _ => term.selection = Some(Selection::new(kind, point, at.side)),
                        }
                        drop(term);
                        pane.cache.clear();
                    }
                    keys::Button::Middle if self.preferences.middle_paste => return self.update(Message::PastePrimary),
                    keys::Button::Right => {
                        let term = pane.session.term.lock();
                        let link = link_at(&term, at.point(term.grid().display_offset()));
                        drop(term);
                        self.menu = Some(Menu { id, position: self.cursor_pos, link });
                    }
                    _ => {}
                }
            }
            Mouse::Drag(at) => {
                if let Some(button) = self.reporting {
                    if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                        self.write(id, keys::mouse(button, true, true, at.column, at.line, report_mods, sgr));
                    }
                    return Task::none();
                }
                let mut term = pane.session.term.lock();
                let point = at.point(term.grid().display_offset());
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point, at.side);
                    drop(term);
                    pane.cache.clear();
                }
            }
            Mouse::Release { at, button } => {
                if self.reporting.take().is_some() {
                    self.write(id, keys::mouse(button, false, false, at.column, at.line, report_mods, sgr));
                    return Task::none();
                }
                if button == keys::Button::Left {
                    let mut term = pane.session.term.lock();
                    if term.selection.as_ref().is_some_and(|s| s.is_empty()) {
                        term.selection = None;
                    }
                    let selected = term.selection_to_string().filter(|s| !s.is_empty());
                    drop(term);
                    pane.cache.clear();
                    if let Some(selected) = selected {
                        let mut tasks = Vec::new();
                        if self.preferences.primary_selection {
                            tasks.push(iced::clipboard::write_primary(selected.clone()));
                        }
                        if self.preferences.copy_on_select {
                            tasks.push(iced::clipboard::write(selected));
                        }
                        return Task::batch(tasks);
                    }
                }
            }
            Mouse::Wheel { at, lines } => {
                if reporting {
                    let button = if lines > 0 { keys::Button::WheelUp } else { keys::Button::WheelDown };
                    let bytes: Vec<u8> = (0..lines.unsigned_abs().min(10))
                        .flat_map(|_| keys::mouse(button, true, false, at.column, at.line, report_mods, sgr))
                        .collect();
                    self.write(id, bytes);
                } else if self.preferences.alternate_scroll && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                    // less, man and the like on the alternate screen: the wheel moves by lines.
                    let named = if lines > 0 { keys::Named::Up } else { keys::Named::Down };
                    let one = keys::named(named, keys::Mods::default(), mode.contains(TermMode::APP_CURSOR));
                    let bytes: Vec<u8> = (0..lines.unsigned_abs()).flat_map(|_| one.clone()).collect();
                    pane.session.write(bytes);
                } else {
                    pane.session.term.lock().scroll_display(Scroll::Delta(lines.saturating_mul(self.preferences.wheel_multiplier as i32)));
                    pane.cache.clear();
                }
            }
        }
        Task::none()
    }

    /// Finds the search text again from the match shown (or from the bottom), older or newer.
    fn find(&mut self, older: bool) {
        let Some(search) = self.search.as_mut() else { return };
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = tab.grid.get(tab.focus).and_then(|id| self.panes.get(id)) else { return };
        let mut term = pane.session.term.lock();
        search.invalid = false;
        if search.query.is_empty() {
            term.selection = None;
            search.missing = false;
            drop(term);
            pane.cache.clear();
            return;
        }
        let Ok(mut regex) = RegexSearch::new(&search_pattern(&search.query, self.preferences.search_case, self.preferences.regex_search)) else {
            search.invalid = true;
            search.missing = false;
            term.selection = None;
            pane.cache.clear();
            return;
        };
        let last_line = term.screen_lines() as i32 - 1;
        let last_column = GridColumn(term.columns() - 1);
        let (origin, direction, side) = match (&search.found, older) {
            (Some(found), true) => (*found.start(), Direction::Left, Side::Left),
            (Some(found), false) => (*found.end(), Direction::Right, Side::Right),
            (None, _) => (GridPoint::new(alacritty_terminal::index::Line(last_line), last_column), Direction::Left, Side::Right),
        };
        // Step one cell off the current match, so the same one is not found again.
        let origin = match (&search.found, direction) {
            (Some(_), Direction::Left) => origin.sub(&*term, Boundary::None, 1),
            (Some(_), Direction::Right) => origin.add(&*term, Boundary::None, 1),
            _ => origin,
        };
        match term.search_next(&mut regex, origin, direction, side, None) {
            Some(found) => {
                term.scroll_to_point(*found.start());
                let mut selection = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
                selection.update(*found.end(), Side::Right);
                term.selection = Some(selection);
                search.found = Some(found);
                search.missing = false;
            }
            None => {
                if search.found.is_none() {
                    term.selection = None;
                }
                search.missing = search.found.is_none();
            }
        }
        drop(term);
        pane.cache.clear();
    }

    fn title(&self) -> String {
        match self.focused() {
            Some(pane) => format!("{} — Týr", pane.session.name()),
            None => "Týr — ValkyrieOS Terminal".into(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let look = iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let close = window::close_requests().map(|_| Message::WindowClose);
        let events = event::listen_with(|ev, status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::PointerReleased),
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
            // Keys a widget (the search box) took are not for the program.
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modified_key, physical_key, location, text, modifiers })
                if status == event::Status::Ignored =>
            {
                let key = keypad_key(key, modified_key, location);
                Some(Message::Key { key, physical: physical_key, text: text.map(|t| t.to_string()), modifiers })
            }
            _ => None,
        });
        Subscription::batch([Subscription::run(note_stream), look, close, events])
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let subtitle = self.focused().map(|p| p.session.name()).unwrap_or_default();
        let header = title_bar(
            look,
            Icon::Terminal,
            "Týr",
            Some(&subtitle),
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let mut body = Column::new().spacing(6).height(Length::Fill);
        // Keep the strip visible with one tab so the + affordance is discoverable.
        body = body.push(self.tab_strip());
        if self.search.is_some() {
            body = body.push(self.search_bar());
        }
        body = body.push(match (self.tab(), &self.error) {
            (Some(tab), _) => self.panes_view(tab),
            (None, Some(error)) => container(
                column![
                    text("The program could not start").size(look.sz(15.0)).color(look.text),
                    text(error.clone()).size(look.sz(12.5)).color(look.dim),
                ]
                .spacing(6),
            )
            .padding(20)
            .into(),
            (None, None) => Space::new(Length::Fill, Length::Fill).into(),
        });

        let main = column![
            header,
            container(body)
                .padding(Padding { top: 0.0, right: 8.0, bottom: 8.0, left: 8.0 })
                .width(Length::Fill)
                .height(Length::Fill),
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

        let mut layers = stack![main, grip];
        if let Some(menu) = &self.menu {
            layers = layers.push(self.menu_view(menu));
        }
        if self.settings_open {
            layers = layers.push(self.settings_view());
        }
        if self.confirm_close {
            layers = layers.push(self.close_confirmation_view());
        }
        if self.rename_tab.is_some() {
            layers = layers.push(self.rename_tab_view());
        }
        let frame = look.clone();
        container(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| frame.window_frame(16.0))
            .into()
    }

    fn panes_view<'a>(&'a self, tab: &'a Tab) -> Element<'a, Message> {
        let several = tab.grid.len() > 1;
        let grid = pane_grid(&tab.grid, move |pane, id, _maximized| {
            let focused = pane == tab.focus;
            let content: Element<'_, Message> = match self.panes.get(id) {
                Some(p) => {
                    let screen = Screen {
                        session: &p.session,
                        cache: &p.cache,
                        metrics: self.metrics,
                        scheme: self.scheme,
                        cursor: self.look.accent,
                        selection: with_alpha(self.look.accent, 0.38),
                        focused,
                        cursor_style: self.preferences.cursor_style,
                        show_scrollbar: self.preferences.show_scrollbar,
                    };
                    // Not wrapped in a clipping stack (as Baldr's canvas is): every cell is drawn inside
                    // the pane, and a nested clip layer lost the rectangles of the second pane.
                    canvas(screen).width(Length::Fill).height(Length::Fill).into()
                }
                None => Space::new(Length::Fill, Length::Fill).into(),
            };
            let look = self.look.clone();
            pane_grid::Content::new(container(content).width(Length::Fill).height(Length::Fill).style(move |_| {
                let mut style = container::Style::default();
                if several {
                    style.border = iced::Border {
                        color: if focused { with_alpha(look.accent, 0.55) } else { with_alpha(look.border, 0.6) },
                        width: 1.0,
                        radius: 8.0.into(),
                    };
                }
                style
            }))
        })
        .spacing(6)
        .on_click(Message::FocusPane)
        .on_resize(8, Message::ResizeSplit);
        grid.into()
    }

    fn tab_strip(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut tabs = Row::new().spacing(4).align_y(Alignment::Center);
        for i in 0..self.tabs.len() {
            let active = i == self.active;
            let name = self.tab_name(i);
            let name = if self.preferences.number_tabs { format!("{}: {}", i + 1, name) } else { name };
            let label: String = if name.chars().count() > 28 { name.chars().take(27).chain(['…']).collect() } else { name };
            let l_tab = look.clone();
            let l_rename = look.clone();
            let l_close = look.clone();
            let chip = row![
                button(text(label).size(look.sz(12.0)).color(if active { look.text } else { look.dim }))
                    .padding(Padding::from([5, 10]))
                    .style(move |_, s| l_tab.ghost_button(active, s))
                    .on_press(Message::SelectTab(i)),
                button(icon(Icon::Pencil, 10.0, look.dim))
                    .padding(Padding::from([6, 5]))
                    .style(move |_, s| l_rename.ghost_button(false, s))
                    .on_press(Message::RenameTab(i)),
                button(icon(Icon::Close, 10.0, look.dim))
                    .padding(Padding::from([6, 6]))
                    .style(move |_, s| l_close.ghost_button(false, s))
                    .on_press(Message::CloseTab(i)),
            ]
            .align_y(Alignment::Center);
            let l_chip = look.clone();
            tabs = tabs.push(container(chip).style(move |_| {
                if active {
                    l_chip.glass_card(10.0, 0.75)
                } else {
                    container::Style::default()
                }
            }));
        }
        let l_new = look.clone();
        tabs.push(
            button(icon(Icon::Plus, 13.0, look.dim))
                .padding(Padding::from([6, 8]))
                .style(move |_, s| l_new.ghost_button(false, s))
                .on_press(Message::NewTab),
        )
        .into()
    }

    fn rename_tab_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let cancel = look.clone();
        let save = look.clone();
        let input = look.clone();
        let controls = column![
            text("Rename tab").size(look.sz(17.0)).color(look.text),
            text("Leave blank to use the shell or running program’s title.")
                .size(look.sz(12.0)).color(look.dim),
            text_input("Tab name", &self.rename_value)
                .id(rename_tab_id())
                .on_input(Message::RenameChanged)
                .on_submit(Message::ConfirmRenameTab)
                .size(look.sz(13.0))
                .style(move |_, status| input.input_style(status)),
            row![
                Space::with_width(Length::Fill),
                button(text("Cancel").size(look.sz(12.0))).padding(Padding::from([6, 10]))
                    .style(move |_, s| cancel.ghost_button(false, s)).on_press(Message::CancelRenameTab),
                button(text("Save").size(look.sz(12.0))).padding(Padding::from([6, 12]))
                    .style(move |_, s| save.glass_button(true, s)).on_press(Message::ConfirmRenameTab),
            ].spacing(8).align_y(Alignment::Center),
        ].spacing(12).width(Length::Fill);
        let backdrop = mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(Message::CancelRenameTab);
        let card_look = look.clone();
        let card = container(controls).padding(18).width(Length::Fixed(420.0))
            .style(move |_| card_look.glass_card(14.0, 0.98));
        stack![backdrop, container(card).width(Length::Fill).height(Length::Fill)
            .center_x(Length::Fill).center_y(Length::Fill)].into()
    }

    fn search_bar(&self) -> Element<'_, Message> {
        let look = &self.look;
        let Some(search) = &self.search else { return Space::new(0, 0).into() };
        let l_in = look.clone();
        let small = |label: &'static str, message: Message| {
            let l = look.clone();
            button(text(label).size(look.sz(12.0)))
                .padding(Padding::from([6, 10]))
                .style(move |_, s| l.glass_button(false, s))
                .on_press(message)
        };
        let l_close = look.clone();
        let mut bar = row![
            icon(Icon::Search, 14.0, look.dim),
            text_input("Find in the scrollback", &search.query)
                .id(search_id())
                .on_input(Message::SearchChanged)
                .on_submit(Message::SearchStep(true))
                .size(look.sz(12.5))
                .padding(Padding::from([6, 10]))
                .width(Length::Fixed(260.0))
                .style(move |_, s| l_in.input_style(s)),
            small("Older", Message::SearchStep(true)),
            small("Newer", Message::SearchStep(false)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if search.invalid {
            bar = bar.push(text("Invalid expression").size(look.sz(12.0)).color(look.warning));
        } else if search.missing {
            bar = bar.push(text("Not found").size(look.sz(12.0)).color(look.warning));
        }
        bar = bar.push(Space::with_width(Length::Fill)).push(
            button(icon(Icon::Close, 11.0, look.dim))
                .padding(Padding::from([6, 7]))
                .style(move |_, s| l_close.ghost_button(false, s))
                .on_press(Message::HideSearch),
        );
        container(bar).padding(Padding::from([0, 4])).into()
    }

    fn menu_view(&self, menu: &Menu) -> Element<'_, Message> {
        let look = &self.look;
        let has_selection = self.panes.get(&menu.id).is_some_and(|p| p.session.term.lock().selection.is_some());
        let item = |glyph: Icon, label: &'static str, message: Option<Message>| {
            let l = look.clone();
            let color = if message.is_some() { look.text } else { with_alpha(look.dim, 0.6) };
            let mut b = button(
                row![icon(glyph, 14.0, color), text(label).size(look.sz(12.5)).color(color)]
                    .spacing(10)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([6, 10]))
            .style(move |_, s| l.ghost_button(false, s));
            if let Some(message) = message {
                b = b.on_press(message);
            }
            b
        };
        let mut items = Column::new().spacing(2);
        if let Some(link) = &menu.link {
            items = items.push(item(Icon::Forward, "Open link", Some(Message::OpenLink(link.clone()))));
        }
        items = items
            .push(item(Icon::Copy, "Copy", has_selection.then_some(Message::Copy)))
            .push(item(Icon::Copy, "Select all · Ctrl+Shift+A", Some(Message::SelectAll)))
            .push(item(Icon::Copy, "Copy all output", Some(Message::CopyAll)))
            .push(item(Icon::Paste, "Paste", Some(Message::Paste)))
            .push(item(Icon::Search, "Find…", Some(Message::ShowSearch)))
            .push(item(Icon::Settings, "Terminal settings…", Some(Message::ShowSettings)))
            .push(item(Icon::Pencil, "Rename active tab…", Some(Message::RenameTab(self.active))))
            .push(item(Icon::Plus, "New tab", Some(Message::NewTab)))
            .push(item(Icon::SplitRight, "Split side by side", Some(Message::Split(pane_grid::Axis::Vertical))))
            .push(item(Icon::SplitDown, "Split top and bottom", Some(Message::Split(pane_grid::Axis::Horizontal))))
            .push(item(Icon::Close, "Close pane", Some(Message::ClosePane)));
        let rows = 11.0 + menu.link.is_some() as u8 as f32;
        let height = rows * 32.0 + 12.0;
        let x = menu.position.x.min(self.window_size.width - MENU_WIDTH - 12.0).max(0.0);
        let y = menu.position.y.min(self.window_size.height - height - 12.0).max(0.0);
        let l_card = look.clone();
        let card = container(items).padding(6).width(Length::Fixed(MENU_WIDTH)).style(move |_| l_card.glass_card(12.0, 0.96));
        let backdrop = mouse_area(Space::new(Length::Fill, Length::Fill))
            .on_press(Message::CloseMenu)
            .on_right_press(Message::CloseMenu);
        stack![backdrop, container(card).padding(Padding { top: y, left: x, right: 0.0, bottom: 0.0 })].into()
    }

    fn settings_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let font_controls = {
            let less = look.clone();
            let more = look.clone();
            row![
                text("Font size").size(look.sz(12.5)).color(look.dim).width(Length::Fill),
                Space::with_width(Length::Fill),
                button(text("−").size(look.sz(15.0))).padding(Padding::from([4, 10]))
                    .style(move |_, s| less.glass_button(false, s)).on_press(Message::FontStep(-1)),
                text(format!("{:.0} px", self.font_size)).size(look.sz(12.5)).color(look.text),
                button(text("+").size(look.sz(15.0))).padding(Padding::from([4, 10]))
                    .style(move |_, s| more.glass_button(false, s)).on_press(Message::FontStep(1)),
            ].spacing(10).align_y(Alignment::Center)
        };
        let palette_name = match self.preferences.palette {
            PaletteChoice::System => "System theme",
            PaletteChoice::Dark => "Dark",
            PaletteChoice::Light => "Light",
            PaletteChoice::HighContrast => "High contrast",
        };
        let palette_button = {
            let l = look.clone();
            button(text(palette_name).size(look.sz(12.5)).color(look.text)).padding(Padding::from([5, 9]))
                .style(move |_, s| l.glass_button(false, s)).on_press(Message::PaletteStep)
        };
        let scrollback_button = {
            let l = look.clone();
            button(text(format!("{} lines", self.preferences.scrollback_lines)).size(look.sz(12.5)).color(look.text))
                .padding(Padding::from([5, 9])).style(move |_, s| l.glass_button(false, s))
                .on_press(Message::ScrollbackStep)
        };
        let toggle = |label: &'static str, key: &'static str, enabled: bool| {
            let l = look.clone();
            row![
                text(label).size(look.sz(12.5)).color(look.text)
                    .width(Length::Fill).wrapping(iced::widget::text::Wrapping::Word),
                Space::with_width(Length::Fill),
                button(text(if enabled { "On" } else { "Off" }))
                    .width(Length::Fixed(92.0)).padding([5, 9])
                    .style(move |_, s| l.glass_button(enabled, s))
                    .on_press(Message::ToggleSetting(key)),
            ].align_y(Alignment::Center)
        };
        let choice = |label: &'static str, value: String, key: &'static str| {
            row![text(label).size(look.sz(12.5)).color(look.text)
                    .width(Length::Fill).wrapping(iced::widget::text::Wrapping::Word),
                Space::with_width(Length::Fill),
                button(text(value).width(Length::Fill).wrapping(iced::widget::text::Wrapping::Word))
                    .width(Length::Fixed(176.0)).padding([5, 9]).on_press(Message::CycleSetting(key))]
                .align_y(Alignment::Center)
        };
        let reset = look.clone();
        let close = look.clone();
        let controls = column![
            text("Terminal settings").size(look.sz(17.0)).color(look.text),
            text("Appearance").size(look.sz(14.0)).color(look.text),
            font_controls,
            toggle("Use system monospace font", "system_font", self.preferences.system_font),
            toggle("Show scrollback position indicator", "show_scrollbar", self.preferences.show_scrollbar),
            choice("Line spacing", format!("{}%", self.preferences.line_spacing), "line_spacing"),
            choice("Cursor shape", ["Application", "Block", "Beam", "Underline", "Hollow block"][self.preferences.cursor_style as usize].into(), "cursor_style"),
            toggle("Regular expression search", "regex_search", self.preferences.regex_search),
            choice("Search case matching", ["Smart case", "Case sensitive", "Ignore case"][self.preferences.search_case as usize].into(), "search_case"),
            row![text("Palette").size(look.sz(12.5)).color(look.dim).width(Length::Fill),
                Space::with_width(Length::Fill), palette_button.width(Length::Fixed(176.0))]
                .align_y(Alignment::Center),
            row![text("Scrollback").size(look.sz(12.5)).color(look.dim).width(Length::Fill),
                Space::with_width(Length::Fill), scrollback_button.width(Length::Fixed(176.0))]
                .align_y(Alignment::Center),
            text("Tabs and splits").size(look.sz(14.0)).color(look.text),
            toggle("New tabs use current folder", "inherit_cwd", self.preferences.inherit_cwd),
            toggle("Splits use current folder", "split_inherit_cwd", self.preferences.split_inherit_cwd),
            toggle("Insert new tab beside active tab", "tabs_next_to_active", self.preferences.tabs_next_to_active),
            toggle("Number tab labels", "number_tabs", self.preferences.number_tabs),
            text("Clipboard and mouse").size(look.sz(14.0)).color(look.text),
            toggle("Applications may write the clipboard (OSC 52)", "application_clipboard", self.preferences.application_clipboard),
            toggle("Wheel sends arrow keys in full-screen apps", "alternate_scroll", self.preferences.alternate_scroll),
            toggle("Copy selected text to clipboard", "copy_on_select", self.preferences.copy_on_select),
            toggle("Copy selected text to primary selection", "primary_selection", self.preferences.primary_selection),
            toggle("Middle click pastes primary selection", "middle_paste", self.preferences.middle_paste),
            toggle("Ctrl+click opens links", "ctrl_links", self.preferences.ctrl_links),
            toggle("Typing returns to latest output", "scroll_on_input", self.preferences.scroll_on_input),
            toggle("Confirm window close with running programs", "confirm_close", self.preferences.confirm_close),
            toggle("Start search with selected text", "search_selection", self.preferences.search_selection),
            row![
                text("Scrollback wheel speed").size(look.sz(12.5)).color(look.text).width(Length::Fill),
                Space::with_width(Length::Fill),
                button(text(format!("{}×", self.preferences.wheel_multiplier)))
                    .width(Length::Fixed(92.0)).on_press(Message::WheelStep),
            ].align_y(Alignment::Center),
            text("Font size and palette apply immediately. Scrollback applies to new panes. Ctrl+, opens these settings.")
                .size(look.sz(11.0)).color(look.dim),
            row![
                button(text("Reset").size(look.sz(12.0))).padding(Padding::from([6, 10]))
                    .style(move |_, s| reset.ghost_button(false, s)).on_press(Message::ResetSettings),
                Space::with_width(Length::Fill),
                button(text("Done").size(look.sz(12.0))).padding(Padding::from([6, 12]))
                    .style(move |_, s| close.glass_button(true, s)).on_press(Message::CloseSettings),
            ].align_y(Alignment::Center),
        ].spacing(12).width(Length::Fill);
        let backdrop = mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(Message::CloseSettings);
        // Custom scrollbar width for better visibility (default is 4px, we use 12px for visual clarity)
        let scrollbar_width = 12.0;
        let card_look = look.clone();
        let scrollable_widget = iced::widget::scrollable(controls);
        let card = container(scrollable_widget.direction(iced::widget::scrollable::Direction::Vertical(iced::widget::scrollable::Scrollbar::new().width(scrollbar_width).scroller_width(scrollbar_width))))
            .height(Length::Fixed((self.window_size.height - 90.0).clamp(180.0, 650.0)))
            .padding(18)
            .width(Length::Fixed((self.window_size.width - 64.0).clamp(320.0, 760.0)))
            .style(move |_| card_look.glass_card(14.0, 1.0));
        stack![backdrop, container(card).width(Length::Fill).height(Length::Fill)
            .center_x(Length::Fill).center_y(Length::Fill)].into()
    }

    fn close_confirmation_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let keep = look.clone();
        let close = look.clone();
        let controls = column![
            text("A program is still running").size(look.sz(16.0)).color(look.text),
            text("Closing Týr may interrupt the program and lose work that has not been saved.")
                .size(look.sz(12.5)).color(look.dim),
            row![
                Space::with_width(Length::Fill),
                button(text("Keep open").size(look.sz(12.0))).padding(Padding::from([6, 10]))
                    .style(move |_, s| keep.ghost_button(false, s)).on_press(Message::CancelClose),
                button(text("Close anyway").size(look.sz(12.0))).padding(Padding::from([6, 12]))
                    .style(move |_, s| close.glass_button(true, s)).on_press(Message::ConfirmClose),
            ].spacing(8).align_y(Alignment::Center),
        ].spacing(12).width(Length::Fill);
        let backdrop = mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(Message::CancelClose);
        let card_look = look.clone();
        let card = container(controls).padding(18).width(Length::Fixed(440.0))
            .style(move |_| card_look.glass_card(14.0, 0.98));
        stack![backdrop, container(card).width(Length::Fill).height(Length::Fill)
            .center_x(Length::Fill).center_y(Length::Fill)].into()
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

/// The address of the link (OSC 8) at `point`, if any.
fn link_at<T>(term: &alacritty_terminal::Term<T>, point: GridPoint) -> Option<String> {
    let grid = term.grid();
    if point.line.0 >= grid.screen_lines() as i32 || point.line.0 < -(grid.history_size() as i32) {
        return None;
    }
    grid[point].hyperlink().map(|link| link.uri().to_string())
}

/// The keys that send a sequence of their own rather than text.
fn named_key(key: keyboard::key::Named) -> Option<keys::Named> {
    use keyboard::key::Named as K;
    Some(match key {
        K::ArrowUp => keys::Named::Up,
        K::ArrowDown => keys::Named::Down,
        K::ArrowRight => keys::Named::Right,
        K::ArrowLeft => keys::Named::Left,
        K::Home => keys::Named::Home,
        K::End => keys::Named::End,
        K::PageUp => keys::Named::PageUp,
        K::PageDown => keys::Named::PageDown,
        K::Insert => keys::Named::Insert,
        K::Delete => keys::Named::Delete,
        K::Backspace => keys::Named::Backspace,
        K::Tab => keys::Named::Tab,
        K::Enter => keys::Named::Enter,
        K::Escape => keys::Named::Escape,
        K::F1 => keys::Named::F(1),
        K::F2 => keys::Named::F(2),
        K::F3 => keys::Named::F(3),
        K::F4 => keys::Named::F(4),
        K::F5 => keys::Named::F(5),
        K::F6 => keys::Named::F(6),
        K::F7 => keys::Named::F(7),
        K::F8 => keys::Named::F(8),
        K::F9 => keys::Named::F(9),
        K::F10 => keys::Named::F(10),
        K::F11 => keys::Named::F(11),
        K::F12 => keys::Named::F(12),
        _ => return None,
    })
}

/// The letter of a key on a US layout, for Ctrl shortcuts on other layouts.
fn latin_of(physical: keyboard::key::Physical) -> Option<char> {
    use keyboard::key::Code as C;
    let keyboard::key::Physical::Code(code) = physical else { return None };
    let letters = [
        (C::KeyA, 'a'), (C::KeyB, 'b'), (C::KeyC, 'c'), (C::KeyD, 'd'), (C::KeyE, 'e'), (C::KeyF, 'f'), (C::KeyG, 'g'),
        (C::KeyH, 'h'), (C::KeyI, 'i'), (C::KeyJ, 'j'), (C::KeyK, 'k'), (C::KeyL, 'l'), (C::KeyM, 'm'), (C::KeyN, 'n'),
        (C::KeyO, 'o'), (C::KeyP, 'p'), (C::KeyQ, 'q'), (C::KeyR, 'r'), (C::KeyS, 's'), (C::KeyT, 't'), (C::KeyU, 'u'),
        (C::KeyV, 'v'), (C::KeyW, 'w'), (C::KeyX, 'x'), (C::KeyY, 'y'), (C::KeyZ, 'z'),
    ];
    letters.iter().find(|(c, _)| *c == code).map(|(_, l)| *l)
}

/// The search text as a pattern: taken literally, and ignoring case unless it has capitals.
#[cfg(test)]
fn pattern_for(query: &str) -> String { search_pattern(query, 0, false) }

fn search_pattern(query: &str, case: u8, regex: bool) -> String {
    let mut pattern = String::new();
    if case == 2 || (case == 0 && !query.chars().any(char::is_uppercase)) {
        pattern.push_str("(?i)");
    }
    if regex { pattern.push_str(query); return pattern; }
    for c in query.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

/// What to start, from the command line: `--workdir DIR` (also `--cwd`, `-d`), then `-e`
/// or `--` and a command with its arguments. One `-e` argument with spaces in it is run by `sh`.
fn parse_args(args: &[String]) -> Result<Start, String> {
    let mut start = Start::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-d" | "--workdir" | "--cwd" | "--working-directory" => {
                let dir = args.get(i + 1).ok_or(format!("{arg} needs a folder"))?;
                start.cwd = Some(PathBuf::from(dir));
                i += 2;
                continue;
            }
            "-e" | "-x" | "--command" | "--" => {
                let rest: Vec<String> = args[i + 1..].to_vec();
                if rest.is_empty() {
                    if arg == "--" {
                        break;
                    }
                    return Err(format!("{arg} needs a command"));
                }
                start.command = Some(if rest.len() == 1 && rest[0].contains(' ') && arg != "--" {
                    vec!["sh".into(), "-c".into(), rest[0].clone()]
                } else {
                    rest
                });
                break;
            }
            other => {
                if let Some(dir) = other.strip_prefix("--workdir=").or_else(|| other.strip_prefix("--cwd=")) {
                    start.cwd = Some(PathBuf::from(dir));
                } else {
                    return Err(format!("unknown option {other}"));
                }
            }
        }
        i += 1;
    }
    if start.cwd.is_none() {
        // Started from the dock or the menu, the folder is whatever the launcher had (often /):
        // home is better then.
        let here = std::env::current_dir().ok().filter(|d| d != std::path::Path::new("/"));
        start.cwd = Some(here.unwrap_or_else(valkyrie_core::dirs::home));
    }
    Ok(start)
}

const HELP: &str = "Týr — the ValkyrieOS terminal

Usage: valkyrie-term [--workdir FOLDER] [-e COMMAND [ARGUMENTS…]]

  -d, --workdir FOLDER   start in FOLDER
  -e, --command, --      run COMMAND instead of your shell; the window closes when it ends

Keys: Ctrl+Shift+T new tab, Ctrl+Shift+W close tab, Ctrl+Tab next tab,
Ctrl+Shift+E / Ctrl+Shift+O split side by side / top and bottom, Ctrl+Shift+X close pane,
Ctrl+Shift+C / V copy / paste, Ctrl+Shift+F find, Ctrl+= / Ctrl+- / Ctrl+0 text size,
Shift+PageUp / PageDown scroll back.";

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--version") {
        println!("valkyrie-term {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let start = match parse_args(&args) {
        Ok(start) => start,
        Err(e) => {
            eprintln!("valkyrie-term: {e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    iced::application(Tyr::title, Tyr::update, Tyr::view)
        .subscription(Tyr::subscription)
        .theme(Tyr::theme)
        .style(Tyr::app_style)
        .antialiasing(true)
        .window(window::Settings {
            exit_on_close_request: false,
            size: Size::new(900.0, 580.0),
            min_size: Some(Size::new(420.0, 260.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || Tyr::new(start))
}

/// iced gives the key as if no modifier were on, and Num Lock counts as one: with it on, keypad 1
/// still came as End and 8 as Up. On the keypad the key with modifiers applied is the right one.
fn keypad_key(key: keyboard::Key, modified: keyboard::Key, location: keyboard::Location) -> keyboard::Key {
    match (location, &modified) {
        (keyboard::Location::Numpad, keyboard::Key::Character(_)) => modified,
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keypad_numbers_follow_num_lock() {
        use iced::keyboard::{key::Named, Key, Location};
        let one = Key::Character("1".into());
        // Num Lock on: the keypad types its number.
        assert_eq!(super::keypad_key(Key::Named(Named::End), one.clone(), Location::Numpad), one);
        // Num Lock off: it stays End.
        assert_eq!(super::keypad_key(Key::Named(Named::End), Key::Named(Named::End), Location::Numpad), Key::Named(Named::End));
        // Elsewhere nothing changes (Shift+1 stays the 1 key for shortcuts).
        assert_eq!(super::keypad_key(one.clone(), Key::Character("!".into()), Location::Standard), one);
    }

    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn command_lines_from_the_shell_and_other_programs() {
        let start = parse_args(&args(&["--workdir", "/tmp", "-e", "htop", "-d", "5"])).unwrap();
        assert_eq!(start.cwd, Some(PathBuf::from("/tmp")));
        assert_eq!(start.command, Some(args(&["htop", "-d", "5"])));
        // What valkyrie-terminal and run::in_terminal pass.
        let start = parse_args(&args(&["--cwd", "/srv", "--", "bash", "-c", "echo hi; read", "valkyrie"])).unwrap();
        assert_eq!(start.command, Some(args(&["bash", "-c", "echo hi; read", "valkyrie"])));
        assert_eq!(start.cwd, Some(PathBuf::from("/srv")));
        // One argument with spaces, as some programs pass `-e`.
        let start = parse_args(&args(&["-e", "less /etc/hosts"])).unwrap();
        assert_eq!(start.command, Some(args(&["sh", "-c", "less /etc/hosts"])));
        assert_eq!(parse_args(&args(&["--"])).unwrap().command, None);
        // With no folder given: the current one, or home when that is / (as from the dock).
        let here = std::env::current_dir().unwrap();
        let expected = if here == std::path::Path::new("/") { valkyrie_core::dirs::home() } else { here };
        assert_eq!(parse_args(&[]).unwrap().cwd, Some(expected));
        assert!(parse_args(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn explicit_search_modes_preserve_regex_and_case_choices() {
        assert_eq!(search_pattern("Error.*", 2, true), "(?i)Error.*");
        assert_eq!(search_pattern("error", 1, false), "error");
        assert!(RegexSearch::new(&search_pattern("[", 0, true)).is_err());
        assert!(RegexSearch::new(&search_pattern("[", 0, false)).is_ok());
    }

    #[test]
    fn searches_are_literal_and_smart_about_case() {
        assert_eq!(pattern_for("a.b"), "(?i)a\\.b");
        assert_eq!(pattern_for("Error"), "Error");
        assert!(RegexSearch::new(&pattern_for("[x](y)*")).is_ok());
    }
}
