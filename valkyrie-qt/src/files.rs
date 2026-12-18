//! `FilesModel`: the file browser behind `Files.qml`. Tabs, where each is, what is in it (read on
//! a thread of its own, so a slow network folder never freezes the window), the sidebar, the
//! menus and the work they do. The file work itself is in `valkyrie_core` (`fileops`, `files`,
//! `mime`, `udisks`, `remote`).
//!
//! The menus are lists of actions; QML shows them and sends the chosen one back to `act`, with
//! the answer to its question when it has one (a new name, "yes, delete").

use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::Read,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::{json, Value};
use valkyrie_core::{
    config::{self, FilesFolderView, Settings},
    desktop, dirs,
    fileops::{self, Trashed},
    files::{self, Category, Location},
    i18n::tr,
    mime, remote, run, thumbnails, udisks, vaults, watch,
};
use std::os::unix::fs::{MetadataExt, PermissionsExt};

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
        /// The tabs, as JSON: [{name, icon}].
        #[qproperty(QString, tabs)]
        #[qproperty(i32, current)]
        /// Where the current tab is, as JSON: {kind, path, name, crumbs, back}.
        #[qproperty(QString, place)]
        /// What is there, as JSON: [{path, name, kind, icon, thumb, dir, minis}].
        #[qproperty(QString, items)]
        /// A place is being read: what is shown is still the one before.
        #[qproperty(bool, loading)]
        /// Goes up each time `items` is read again.
        #[qproperty(i32, revision)]
        /// What to select once `items` arrives, as JSON: [path].
        #[qproperty(QString, chosen)]
        #[qproperty(QString, status)]
        #[qproperty(QString, empty_text)]
        #[qproperty(QString, sidebar)]
        #[qproperty(QString, network)]
        #[qproperty(bool, show_hidden)]
        #[qproperty(QString, files_sort)]
        #[qproperty(bool, files_sort_reverse)]
        #[qproperty(bool, files_folders_first)]
        #[qproperty(i32, files_icon_size)]
        #[qproperty(bool, files_thumbnails)]
        #[qproperty(bool, files_sidebar_visible)]
        #[qproperty(i32, files_sidebar_width)]
        #[qproperty(bool, files_details_visible)]
        #[qproperty(i32, files_details_width)]
        #[qproperty(bool, files_new_tab_home)]
        #[qproperty(bool, files_single_click)]
        #[qproperty(QString, files_view_mode)]
        #[qproperty(bool, files_restore_tabs)]
        #[qproperty(bool, files_search_recursive)]
        #[qproperty(bool, files_search_contents)]
        #[qproperty(bool, files_search_case_sensitive)]
        #[qproperty(bool, files_show_places)]
        #[qproperty(bool, files_show_favorites)]
        #[qproperty(bool, files_show_network)]
        #[qproperty(bool, files_show_drives)]
        #[qproperty(bool, files_start_last_location)]
        #[qproperty(QString, files_search_kind)]
        #[qproperty(QString, files_search_date)]
        #[qproperty(QString, files_search_size)]
        #[qproperty(bool, files_show_tooltips)]
        #[qproperty(bool, files_confirm_trash)]
        #[qproperty(bool, files_confirm_delete)]
        #[qproperty(bool, files_confirm_empty_trash)]
        #[qproperty(bool, files_service_terminal)]
        #[qproperty(bool, files_service_shortcut)]
        #[qproperty(bool, files_service_wallpaper)]
        #[qproperty(bool, files_service_archives)]
        #[qproperty(bool, files_remember_view)]
        #[qproperty(bool, files_show_size)]
        #[qproperty(bool, files_show_modified)]
        #[qproperty(bool, files_show_permissions)]
        #[qproperty(QString, files_date_style)]
        #[qproperty(QString, files_permissions_style)]
        #[qproperty(QString, files_new_tab_position)]
        #[qproperty(QString, files_split_close)]
        #[qproperty(i32, files_trash_retention_days)]
        #[qproperty(bool, files_preview_images)]
        #[qproperty(bool, files_preview_videos)]
        #[qproperty(bool, files_preview_folders)]
        #[qproperty(i32, files_preview_max_local_mb)]
        #[qproperty(bool, files_preview_remote)]
        #[qproperty(i32, files_preview_max_remote_mb)]
        #[qproperty(bool, files_preview_vaults)]
        #[qproperty(i32, files_preview_max_vault_mb)]
        #[qproperty(QString, files_preview_mimes)]
        #[qproperty(bool, transfer_running)]
        #[qproperty(QString, transfer_progress)]
        #[qproperty(i32, transfer_queue_count)]
        #[qproperty(QString, transfer_conflicts)]
        #[qproperty(bool, connection_running)]
        #[qproperty(bool, can_undo)]
        /// Something went wrong, as JSON {title, text}; QML shows it.
        #[qproperty(QString, message)]
        /// A folder's size, counted on a thread for Properties: JSON {path, text}.
        #[qproperty(QString, sized)]
        /// A question before connecting, as JSON {kind: trust or password, address, title, text};
        /// QML answers with `trust` or `connect_with`.
        #[qproperty(QString, question)]
        type FilesModel = super::FilesRust;

        #[qinvokable]
        fn go(self: Pin<&mut FilesModel>, path: &QString);
        #[qinvokable]
        fn go_trash(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn go_network(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn back(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn forward(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn up(self: Pin<&mut FilesModel>);
        /// A new tab: "" for the place the current tab is in, or a path.
        #[qinvokable]
        fn new_tab(self: Pin<&mut FilesModel>, path: &QString);
        #[qinvokable]
        fn duplicate_tab(self: Pin<&mut FilesModel>, index: i32);
        #[qinvokable]
        fn switch_tab(self: Pin<&mut FilesModel>, index: i32);
        /// False when it was the last tab, and the window should close.
        #[qinvokable]
        fn close_tab(self: Pin<&mut FilesModel>, index: i32) -> bool;
        #[qinvokable]
        fn keep_only(self: Pin<&mut FilesModel>, index: i32);
        #[qinvokable]
        fn filter(self: Pin<&mut FilesModel>, text: &QString);
        #[qinvokable]
        fn search_progress(self: &FilesModel) -> i32;
        #[qinvokable]
        fn set_preference(self: Pin<&mut FilesModel>, key: &QString, value: &QString);
        #[qinvokable]
        fn reset_preferences(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn clear_thumbnail_cache(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn save_session(self: &FilesModel);
        #[qinvokable]
        fn cancel_transfer(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn cancel_connection(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn clear_transfer_queue(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn resolve_transfer_conflict(self: Pin<&mut FilesModel>, choice: &QString);
        #[qinvokable]
        fn undo(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn reload(self: Pin<&mut FilesModel>);
        /// The sidebar and the Trash icon again (drives come and go).
        #[qinvokable]
        fn poll(self: Pin<&mut FilesModel>);
        /// Drop stale vault locations from both tabs and navigation history after locking.
        #[qinvokable]
        fn check_vaults(self: Pin<&mut FilesModel>);
        /// Double-click or Enter.
        #[qinvokable]
        fn open(self: Pin<&mut FilesModel>, path: &QString);
        /// The right-hand panel for the selection (JSON list of paths), as JSON.
        #[qinvokable]
        fn details(self: &FilesModel, paths: &QString) -> QString;
        /// Menus, as JSON lists of {text, icon, action, danger, enabled, ask} or {separator}.
        #[qinvokable]
        fn item_menu(self: &FilesModel, paths: &QString) -> QString;
        #[qinvokable]
        fn background_menu(self: &FilesModel) -> QString;
        /// The menu of a sidebar entry: kind is folder, trash, network, server or drive.
        #[qinvokable]
        fn place_menu(self: &FilesModel, kind: &QString, value: &QString) -> QString;
        /// Do an action from a menu or a key on `paths` (JSON), with `answer` to its question.
        /// Returns JSON: {copy} when there is text for the clipboard.
        #[qinvokable]
        fn act(self: Pin<&mut FilesModel>, action: &QString, paths: &QString, answer: &QString) -> QString;
        /// The apps that open the first of `paths`, as JSON [{id, name, icon}], the default first.
        #[qinvokable]
        fn apps_for(self: &FilesModel, paths: &QString) -> QString;
        #[qinvokable]
        fn open_with(self: Pin<&mut FilesModel>, app: &QString, paths: &QString, always: bool);
        /// Properties of one thing, as JSON {name, kind, folder, changed, link, size, runnable, file}.
        #[qinvokable]
        fn properties(self: Pin<&mut FilesModel>, path: &QString) -> QString;
        #[qinvokable]
        fn set_runnable(self: Pin<&mut FilesModel>, path: &QString, on: bool);
        /// Open a drive that is plugged in but not open yet.
        #[qinvokable]
        fn mount(self: Pin<&mut FilesModel>, object: &QString);
        /// Unlock an encrypted drive and open the cleartext file system. The passphrase is never stored.
        #[qinvokable]
        fn unlock(self: Pin<&mut FilesModel>, object: &QString, passphrase: &QString);
        #[qinvokable]
        fn connect(self: Pin<&mut FilesModel>, address: &QString);
        #[qinvokable]
        fn connect_with(self: Pin<&mut FilesModel>, address: &QString, password: &QString);
        /// Remember the keys shown in the trust question for this address, then connect.
        #[qinvokable]
        fn trust(self: Pin<&mut FilesModel>, address: &QString);
        #[qinvokable]
        fn look_nearby(self: Pin<&mut FilesModel>);
        #[qinvokable]
        fn tr(self: &FilesModel, text: &QString) -> QString;
        /// A video tile is on screen: make its thumbnail, then say `thumb_ready`. The newest asked
        /// is made first; what is still waiting is dropped when the folder is read again.
        #[qinvokable]
        fn want_thumb(self: Pin<&mut FilesModel>, path: &QString);
        /// A thumbnail asked for with `want_thumb` is there: `file` is its picture.
        #[qsignal]
        fn thumb_ready(self: Pin<&mut FilesModel>, path: &QString, file: &QString);
    }

    impl cxx_qt::Threading for FilesModel {}
    impl cxx_qt::Initialize for FilesModel {}
}

struct Tab {
    location: Location,
    history: Vec<Location>,
    /// Where Back came from, for Forward; cleared on going somewhere new.
    ahead: Vec<Location>,
}

enum UndoAction {
    Remove(Vec<PathBuf>),
    Rename(Vec<(PathBuf, PathBuf)>),
    Restore(Vec<Trashed>),
    Transfer { made: Vec<PathBuf>, moved: Vec<(PathBuf, PathBuf)>, replaced: Vec<Trashed> },
}

struct TransferJob {
    sources: Vec<PathBuf>,
    target: PathBuf,
    copy: bool,
    clear_cut: bool,
    doing: &'static str,
    conflict_policy: Option<fileops::ConflictPolicy>,
}

const MAX_QUEUED_TRANSFERS: usize = 20;
const MAX_REMEMBERED_FOLDER_VIEWS: usize = 500;

#[derive(Default)]
pub struct FilesRust {
    tabs: QString,
    current: i32,
    place: QString,
    items: QString,
    loading: bool,
    revision: i32,
    chosen: QString,
    status: QString,
    empty_text: QString,
    sidebar: QString,
    network: QString,
    show_hidden: bool,
    files_sort: QString,
    files_sort_reverse: bool,
    files_folders_first: bool,
    files_icon_size: i32,
    files_thumbnails: bool,
    files_sidebar_visible: bool,
    files_sidebar_width: i32,
    files_details_visible: bool,
    files_details_width: i32,
    files_new_tab_home: bool,
    files_single_click: bool,
    files_view_mode: QString,
    files_restore_tabs: bool,
    files_search_recursive: bool,
    files_search_contents: bool,
    files_search_case_sensitive: bool,
    files_show_places: bool,
    files_show_favorites: bool,
    files_show_network: bool,
    files_show_drives: bool,
    files_start_last_location: bool,
    files_search_kind: QString,
    files_search_date: QString,
    files_search_size: QString,
    files_show_tooltips: bool,
    files_confirm_trash: bool,
    files_confirm_delete: bool,
    files_confirm_empty_trash: bool,
    files_service_terminal: bool,
    files_service_shortcut: bool,
    files_service_wallpaper: bool,
    files_service_archives: bool,
    files_remember_view: bool,
    files_show_size: bool,
    files_show_modified: bool,
    files_show_permissions: bool,
    files_date_style: QString,
    files_permissions_style: QString,
    files_new_tab_position: QString,
    files_split_close: QString,
    files_trash_retention_days: i32,
    files_preview_images: bool,
    files_preview_videos: bool,
    files_preview_folders: bool,
    files_preview_max_local_mb: i32,
    files_preview_remote: bool,
    files_preview_max_remote_mb: i32,
    files_preview_vaults: bool,
    files_preview_max_vault_mb: i32,
    files_preview_mimes: QString,
    transfer_running: bool,
    transfer_progress: QString,
    transfer_queue_count: i32,
    transfer_conflicts: QString,
    connection_running: bool,
    can_undo: bool,
    message: QString,
    sized: QString,
    question: QString,

    open_tabs: Vec<Tab>,
    search: String,
    /// What is in the Trash view, by where each thing is now.
    trashed: HashMap<PathBuf, Trashed>,
    watcher: Option<watch::Watcher>,
    /// Each reading of a place gets a number; an answer for an older one is dropped.
    reading: Arc<AtomicU64>,
    search_scanned: Arc<AtomicU64>,
    /// File jobs still running.
    busy: u32,
    transfer_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    connection_generation: Arc<AtomicU64>,
    connection_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    transfer_queue: VecDeque<TransferJob>,
    pending_transfer: Option<TransferJob>,
    undo_stack: Vec<UndoAction>,
    /// None: not looked yet; Some(Err): could not look.
    nearby: Option<Result<Vec<remote::Found>, String>>,
    looking: bool,
    /// Keys of computers asked about, by address, until the person answers.
    unknown_keys: HashMap<String, Vec<String>>,
    /// What the open folder holds, by kind, counted when it was read (not on the UI thread).
    folder_counts: Option<(PathBuf, Vec<(Category, usize)>)>,
    /// Video thumbnails waiting to be made; started with the first one asked for.
    thumbs: Option<Arc<ThumbQueue>>,
}

impl FilesRust {
    fn remember_undo(&mut self, action: UndoAction) {
        self.undo_stack.push(action);
        if self.undo_stack.len() > 50 { self.undo_stack.remove(0); }
    }
}

/// Thumbnails asked for, made by two threads: the newest first, at most one at a time from a
/// network drive (each is a trip there), and none twice after it failed.
#[derive(Default)]
struct ThumbQueue {
    state: std::sync::Mutex<ThumbState>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct ThumbState {
    /// (video, on a network drive), oldest first.
    waiting: Vec<(PathBuf, bool)>,
    remote_busy: usize,
    failed: std::collections::HashSet<PathBuf>,
}

/// The most thumbnails kept waiting: tiles scrolled past long ago are dropped.
const MOST_WAITING: usize = 64;

impl ThumbQueue {
    fn ask(&self, path: PathBuf, remote: bool) {
        let mut state = self.state.lock().unwrap();
        if state.failed.contains(&path) {
            return;
        }
        state.waiting.retain(|(p, _)| *p != path);
        state.waiting.push((path, remote));
        if state.waiting.len() > MOST_WAITING {
            state.waiting.remove(0);
        }
        self.changed.notify_one();
    }

    fn clear(&self) {
        self.state.lock().unwrap().waiting.clear();
    }

    /// Wait for the next thumbnail this thread may make.
    fn next(&self) -> (PathBuf, bool) {
        let mut state = self.state.lock().unwrap();
        loop {
            let busy = state.remote_busy;
            if let Some(at) = state.waiting.iter().rposition(|(_, remote)| !remote || busy == 0) {
                let job = state.waiting.remove(at);
                if job.1 {
                    state.remote_busy += 1;
                }
                return job;
            }
            state = self.changed.wait(state).unwrap();
        }
    }

    fn finished(&self, path: &Path, remote: bool, worked: bool) {
        let mut state = self.state.lock().unwrap();
        if remote {
            state.remote_busy -= 1;
        }
        if !worked {
            state.failed.insert(path.to_path_buf());
        }
        self.changed.notify_all();
    }
}

fn q(text: &str) -> QString {
    QString::from(text)
}

fn update_file_settings(change: impl FnOnce(&mut Settings)) {
    let mut settings = Settings::load();
    change(&mut settings);
    if let Err(error) = settings.save() {
        eprintln!("could not save Files preferences: {error}");
    }
}

fn set_folder_view_option(settings: &mut Settings, folder: &Path, key: &str, value: &str) {
    let mut view = settings.files_folder_views.get(folder).cloned()
        .unwrap_or_else(|| FilesFolderView::from_settings(settings));
    match key {
        "show_hidden" => view.show_hidden = value == "true",
        "sort" if matches!(value, "name" | "type" | "size" | "modified") => view.sort = value.into(),
        "sort_reverse" => view.reverse = value == "true",
        "folders_first" => view.folders_first = value == "true",
        "icon_size" => view.icon_size = value.parse().map_or(96, |n: u32| n.clamp(64, 160)),
        "thumbnails" => view.thumbnails = value == "true",
        "view_mode" if matches!(value, "grid" | "list" | "compact") => view.mode = value.into(),
        "show_size" => view.show_size = value == "true",
        "show_modified" => view.show_modified = value == "true",
        "show_permissions" => view.show_permissions = value == "true",
        "date_style" if matches!(value, "long" | "short" | "relative") => view.date_style = value.into(),
        "permissions_style" if matches!(value, "symbolic" | "octal" | "combined") => view.permissions_style = value.into(),
        _ => return,
    }
    settings.files_folder_views.insert(folder.to_path_buf(), view);
    if settings.files_folder_views.len() > MAX_REMEMBERED_FOLDER_VIEWS {
        settings.files_folder_views.pop_first();
    }
}

fn paths_of(json: &QString) -> Vec<PathBuf> {
    serde_json::from_str::<Vec<String>>(&json.to_string()).unwrap_or_default().into_iter().map(PathBuf::from).collect()
}

fn counted(number: usize) -> String {
    if number == 1 {
        tr("1 item")
    } else {
        format!("{number} {}", tr("items"))
    }
}

fn entry(text: &str, icon: &str, action: &str) -> Value {
    json!({ "text": tr(text), "icon": icon, "action": action })
}

fn separator() -> Value {
    json!({ "separator": true })
}

/// A question asked before the action runs: a name to type, or "are you sure".
fn ask(mut entry: Value, title: &str, text: &str, value: Option<&str>, accept: &str, danger: bool) -> Value {
    entry["ask"] = json!({
        "title": tr(title), "text": text, "value": value, "accept": tr(accept), "danger": danger,
    });
    if danger {
        entry["danger"] = json!(true);
    }
    entry
}

/// One tile in the grid. On another computer (`remote`) folders show no previews and pictures
/// no thumbnails: each would be a trip over the network.
///
/// `listed` is what the folder listing said about it (folder, link); with it, a remote tile is
/// made without asking the other computer anything more: its type comes from its name.
fn item(path: &Path, trashed: Option<&Trashed>, remote: bool, listed: Option<&files::Entry>, date_style: &str, permissions_style: &str, previews: &Settings, thumbnails_enabled: bool) -> Value {
    let in_vault = !remote && vaults::is_private_path(path);
    let vault_allowed = in_vault && previews.files_preview_vaults && vaults::id_of(path).is_some();
    let thumbnails_enabled = thumbnails_enabled && (!in_vault || vault_allowed);
    let known_dir = listed.map(|e| e.dir);
    let dir = known_dir.unwrap_or_else(|| path.is_dir());
    let category = Category::of_entry(path, dir, !remote);
    let kind = match listed {
        Some(_) if dir => mime::FOLDER.to_string(),
        Some(_) if remote => mime::type_of_name(&files::file_name(path)).unwrap_or("application/octet-stream").to_string(),
        _ => mime::type_of(path),
    };
    let mime_allowed = preview_mime_allowed(&kind, &previews.files_preview_mimes);
    let remote_preview = previews.files_preview_remote && !dir
        && mime_allowed
        && ((category == Category::Image && previews.files_preview_images) || (category == Category::Video && previews.files_preview_videos));
    // Avoid per-entry network metadata calls unless remote previews were explicitly enabled.
    let meta = if remote && listed.is_some() && !remote_preview { None } else { fs::metadata(path).ok() };
    let dir = known_dir.unwrap_or_else(|| meta.as_ref().is_some_and(|m| m.is_dir()));
    let category = Category::of_entry(path, dir, !remote);
    let display_path = trashed.map_or(path, |t| &t.original);
    let parent = display_path.parent().map(files::file_name).unwrap_or_default();
    let size = meta.as_ref().filter(|m| m.is_file()).map(|m| run::size_text(m.len())).unwrap_or_default();
    let modified = meta.as_ref().and_then(|m| m.modified().ok()).map(|time| date_text_style(time, date_style)).unwrap_or_default();
    let permissions = meta.as_ref().map(|m| permission_text(m, dir, permissions_style)).unwrap_or_default();
    let name = files::file_name(trashed.map_or(path, |t| &t.original));
    // Pictures show themselves, unless big enough to slow scrolling. QML loads them in the background and only
    // for the tiles on screen, so remote pictures show too (their size is not asked: that is a trip per file).
    // Folder mosaics below read every folder, so remote folders go without.
    let video = category == Category::Video;
    let max_bytes = if remote {
        previews.files_preview_max_remote_mb
    } else if in_vault {
        previews.files_preview_max_vault_mb
    } else {
        previews.files_preview_max_local_mb
    } as u64 * 1024 * 1024;
    let within_preview_limit = meta.as_ref().is_some_and(|m| m.len() <= max_bytes);
    let thumb = if video && mime_allowed && previews.files_preview_videos && thumbnails_enabled && within_preview_limit {
        // A video's thumbnail is made on a thread when its tile shows (`want_thumb`); one made
        // before shows at once. Vault videos use RAM-only runtime thumbnails, never `~/.cache/thumbnails`.
        if in_vault {
            thumbnails::cached_in_vault(path, meta.as_ref().map(|m| m.mtime())).map(|p| p.to_string_lossy().into_owned())
        } else {
            thumbnails::cached(path, meta.as_ref().map(|m| m.mtime())).map(|p| p.to_string_lossy().into_owned())
        }
    } else {
        (category == Category::Image && mime_allowed && previews.files_preview_images && thumbnails_enabled && within_preview_limit)
            .then(|| path.to_string_lossy().into_owned())
    };
    let mut minis = Vec::new();
    if dir && !remote && previews.files_preview_folders && thumbnails_enabled {
        let children = fs::read_dir(path).into_iter().flatten().flatten();
        for child in children.filter(|e| !e.file_name().to_string_lossy().starts_with('.')).take(4) {
            let child = child.path();
            let child_in_vault = vaults::is_private_path(&child);
            if child_in_vault && (!previews.files_preview_vaults || vaults::id_of(&child).is_none()) { continue; }
            let child_max_bytes = if child_in_vault { previews.files_preview_max_vault_mb as u64 * 1024 * 1024 } else { max_bytes };
            let kind = mime::type_of(&child);
            let category = Category::of(&child);
            let mime_allowed = preview_mime_allowed(&kind, &previews.files_preview_mimes);
            let thumb = match category {
                Category::Image if mime_allowed && previews.files_preview_images => fs::metadata(&child)
                    .is_ok_and(|m| m.len() <= child_max_bytes)
                    .then(|| child.to_string_lossy().into_owned()),
                // Videos inside show the thumbnail made when they were last on screen.
                Category::Video if mime_allowed && previews.files_preview_videos => fs::metadata(&child)
                    .ok().filter(|m| m.len() <= child_max_bytes)
                    .and_then(|m| if child_in_vault { thumbnails::cached_in_vault(&child, Some(m.mtime())) } else { thumbnails::cached(&child, Some(m.mtime())) })
                    .map(|p| p.to_string_lossy().into_owned()),
                _ => None,
            };
            let icon = if child.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("desktop")) {
                desktop::icon_for_file(&child).unwrap_or_else(|| mime::icon(&kind))
            } else {
                mime::icon(&kind)
            };
            minis.push(json!({ "icon": icon, "thumb": thumb, "video": category == Category::Video }));
        }
    }
    let icon = if dir {
        "folder".to_string()
    } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("desktop")) {
        desktop::icon_for_file(path).unwrap_or_else(|| mime::icon(&kind))
    } else {
        mime::icon(&kind)
    };
    json!({
        "path": path.to_string_lossy(),
        "name": name,
        "parent": parent,
        "size": size,
        "modified": modified,
        "permissions": permissions,
        "kind": if trashed.is_some() { tr("In Trash") } else { tr(category.singular()) },
        "icon": icon,
        "image": category == Category::Image,
        "thumb": thumb,
        "video": video && trashed.is_none(),
        "videoPreview": video && trashed.is_none() && previews.files_preview_videos && thumbnails_enabled && mime_allowed && within_preview_limit,
        "dir": dir,
        "minis": minis,
        "link": listed.map_or_else(|| path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()), |e| e.link),
    })
}

/// What is in a place, read on a worker thread: the tiles and the line under them.
struct Listing {
    items: Vec<Value>,
    /// What the folder holds, by kind, for the details panel.
    counts: Vec<(Category, usize)>,
    trashed: HashMap<PathBuf, Trashed>,
    status: String,
    empty: String,
    failed: bool,
}

/// How far a search inside subfolders goes, so a huge tree cannot keep a worker busy for long.
const SEARCH_MOST_SCANNED: usize = 50_000;
const SEARCH_MOST_FOUND: usize = 5_000;
const SEARCH_CONTENT_FILE_BYTES: u64 = 512 * 1024;
const SEARCH_CONTENT_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

enum ContentProbe {
    Match(usize),
    Miss(usize),
    Skip,
    Limit,
}

fn text_matches(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

fn size_matches(path: &Path, is_dir: bool, filter: &str) -> bool {
    if filter == "any" {
        return true;
    }
    if is_dir {
        return false;
    }
    let Ok(metadata) = fs::symlink_metadata(path) else { return false };
    let size = metadata.len();
    match filter {
        "empty" => size == 0,
        "small" => (1..1024 * 1024).contains(&size),
        "medium" => (1024 * 1024..100 * 1024 * 1024).contains(&size),
        "large" => (100 * 1024 * 1024..1024 * 1024 * 1024).contains(&size),
        "huge" => size >= 1024 * 1024 * 1024,
        _ => true,
    }
}

/// Search only known text-like categories, regular files and bounded UTF-8 data. Never follow a
/// symlink; callers search local trees only. Reading at most one extra byte detects a file that
/// grew past the per-file cap after its metadata was checked.
fn content_probe(path: &Path, needle: &str, case_sensitive: bool, remaining: u64) -> ContentProbe {
    let Ok(metadata) = fs::symlink_metadata(path) else { return ContentProbe::Skip };
    if !metadata.file_type().is_file()
        || !matches!(Category::of_entry(path, false, false), Category::Document | Category::Code)
        || metadata.len() > SEARCH_CONTENT_FILE_BYTES
    {
        return ContentProbe::Skip;
    }
    if metadata.len() > remaining {
        return ContentProbe::Limit;
    }
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    else {
        return ContentProbe::Skip;
    };
    let Ok(opened) = file.metadata() else { return ContentProbe::Skip };
    if !opened.file_type().is_file() || opened.dev() != metadata.dev() || opened.ino() != metadata.ino() {
        return ContentProbe::Skip;
    }
    let read_limit = SEARCH_CONTENT_FILE_BYTES.min(remaining);
    let mut bytes = Vec::with_capacity(metadata.len().min(read_limit) as usize);
    if file.take(read_limit + 1).read_to_end(&mut bytes).is_err() {
        return ContentProbe::Skip;
    }
    if bytes.len() as u64 > remaining {
        return ContentProbe::Limit;
    }
    if bytes.len() as u64 > SEARCH_CONTENT_FILE_BYTES {
        return ContentProbe::Skip;
    }
    if bytes.contains(&0) {
        return ContentProbe::Miss(bytes.len());
    }
    let Ok(text) = std::str::from_utf8(&bytes) else { return ContentProbe::Miss(bytes.len()) };
    if text_matches(text, needle, case_sensitive) {
        ContentProbe::Match(bytes.len())
    } else {
        ContentProbe::Miss(bytes.len())
    }
}

struct RecursiveResults {
    found: Vec<files::Entry>,
    stopped_early: bool,
    content_limited: bool,
    content_matches: std::collections::HashSet<PathBuf>,
}

/// Local recursive search never follows directory symlinks and stops after `SEARCH_MOST_SCANNED`
/// entries or `SEARCH_MOST_FOUND` matches. The flag says whether it stopped early, so Files can
/// say the search did not look everywhere.
fn recursive_entries(root: &Path, show_hidden: bool, search: &str, search_date: &str, search_contents: bool, case_sensitive: bool, search_size: &str, reading: &AtomicU64, generation: u64, scanned_count: &AtomicU64) -> std::io::Result<RecursiveResults> {
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    let mut visited = std::collections::HashSet::new();
    let mut found = Vec::new();
    let mut content_matches = std::collections::HashSet::new();
    let mut scanned = 0usize;
    let mut content_bytes = 0u64;
    let mut content_limited = false;
    let needle = if case_sensitive { search.to_string() } else { search.to_lowercase() };
    let age = match search_date {
        "day" => Some(Duration::from_secs(86_400)),
        "week" => Some(Duration::from_secs(7 * 86_400)),
        "month" => Some(Duration::from_secs(30 * 86_400)),
        "year" => Some(Duration::from_secs(365 * 86_400)),
        _ => None,
    };
    let cutoff = age.and_then(|age| std::time::SystemTime::now().checked_sub(age));
    while let Some((folder, depth)) = pending.pop() {
        if reading.load(Ordering::Relaxed) != generation { return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "Search cancelled")); }
        if remote::is_remote(&folder) && !remote::is_remote(root) { continue; }
        let Ok(canonical) = folder.canonicalize() else { continue };
        if !visited.insert(canonical) { continue }
        // An unreadable subfolder is passed over; only the folder searched from must be readable.
        let entries = match files::read_entries(&folder, show_hidden, "") {
            Ok(entries) => entries,
            Err(e) if depth == 0 => return Err(e),
            Err(_) => continue,
        };
        for entry in entries {
            if reading.load(Ordering::Relaxed) != generation { return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "Search cancelled")); }
            scanned += 1;
            scanned_count.store(scanned as u64, Ordering::Relaxed);
            let name = files::file_name(&entry.path);
            let date_matches = cutoff.is_none_or(|cutoff| {
                fs::metadata(&entry.path).and_then(|metadata| metadata.modified()).is_ok_and(|modified| modified >= cutoff)
            });
            let name_matches = text_matches(&name, &needle, case_sensitive);
            let content_match = if search_contents && !entry.dir && !entry.link && !name_matches && date_matches
                && size_matches(&entry.path, entry.dir, search_size) && !content_limited {
                match content_probe(&entry.path, &needle, case_sensitive, SEARCH_CONTENT_TOTAL_BYTES.saturating_sub(content_bytes)) {
                    ContentProbe::Match(bytes) => {
                        content_bytes += bytes as u64;
                        true
                    }
                    ContentProbe::Miss(bytes) => {
                        content_bytes += bytes as u64;
                        false
                    }
                    ContentProbe::Skip => false,
                    ContentProbe::Limit => {
                        content_limited = true;
                        false
                    }
                }
            } else {
                false
            };
            if (name_matches || content_match) && date_matches && size_matches(&entry.path, entry.dir, search_size) {
                found.push(entry.clone());
                if content_match {
                    content_matches.insert(entry.path.clone());
                }
                if found.len() >= SEARCH_MOST_FOUND {
                    return Ok(RecursiveResults { found, stopped_early: true, content_limited, content_matches });
                }
            }
            if entry.dir && !entry.link && depth < 32 && scanned < SEARCH_MOST_SCANNED {
                pending.push((entry.path, depth + 1));
            }
            if scanned >= SEARCH_MOST_SCANNED {
                return Ok(RecursiveResults { found, stopped_early: true, content_limited, content_matches });
            }
        }
    }
    Ok(RecursiveResults { found, stopped_early: false, content_limited, content_matches })
}

fn read_place(location: &Location, show_hidden: bool, search: &str, recursive: bool, search_contents: bool, case_sensitive: bool, search_kind: &str, search_date: &str, search_size: &str, sort: &str, reverse: bool, folders_first: bool, date_style: &str, permissions_style: &str, previews: &Settings, thumbnails_enabled: bool, reading: &AtomicU64, generation: u64, scanned_count: &AtomicU64) -> Listing {
    let mut trashed = HashMap::new();
    let mut stopped_early = false;
    let mut content_limited = false;
    let mut content_matches = std::collections::HashSet::new();
    let local_folder = matches!(location, Location::Folder(path) if !remote::is_remote(path));
    let entries: std::io::Result<Vec<files::Entry>> = match location {
        Location::Folder(path) if recursive && !search.is_empty() && !remote::is_remote(path) => {
            recursive_entries(path, show_hidden, search, search_date, search_contents, case_sensitive, search_size, reading, generation, scanned_count).map(|results| {
                stopped_early = results.stopped_early;
                content_limited = results.content_limited;
                content_matches = results.content_matches;
                results.found
            })
        }
        Location::Folder(path) => files::read_entries(path, show_hidden, if case_sensitive { "" } else { search }),
        Location::Trash => {
            let items: Vec<Trashed> = fileops::trashed()
                .into_iter()
                .filter(|t| text_matches(&files::file_name(&t.original), search, case_sensitive))
                .collect();
            let entries = items
                .iter()
                .map(|t| files::Entry {
                    path: t.file.clone(),
                    dir: t.file.is_dir(),
                    link: t.file.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()),
                })
                .collect();
            trashed.extend(items.into_iter().map(|t| (t.file.clone(), t)));
            Ok(entries)
        }
        Location::Network => Ok(Vec::new()),
    };
    let remote = matches!(location, Location::Folder(path) if remote::is_remote(path));
    match entries {
        Ok(mut entries) => {
            if case_sensitive && !search.is_empty() {
                entries.retain(|entry| {
                    content_matches.contains(&entry.path) || text_matches(&files::file_name(&entry.path), search, true)
                });
            }
            if !search.is_empty() && search_size != "any" && local_folder {
                entries.retain(|entry| size_matches(&entry.path, entry.dir, search_size));
            }
            if search_kind != "all" && !search.is_empty() {
                entries.retain(|entry| match (search_kind, Category::of_entry(&entry.path, entry.dir, false)) {
                    ("folders", Category::Folder) | ("images", Category::Image) | ("videos", Category::Video)
                    | ("audio", Category::Audio) | ("documents", Category::Document) | ("code", Category::Code) => true,
                    _ => false,
                });
            }
            entries.sort_by(|a, b| {
                if folders_first && a.dir != b.dir {
                    return b.dir.cmp(&a.dir);
                }
                let an = files::file_name(&a.path);
                let bn = files::file_name(&b.path);
                let by_name = || files::natural_order(&an.to_lowercase(), &bn.to_lowercase());
                let order = match sort {
                    "type" => a.path.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase())
                        .cmp(&b.path.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase()))
                        .then_with(|| by_name()),
                    "size" if !remote => fs::metadata(&a.path).map(|m| m.len()).unwrap_or(0)
                        .cmp(&fs::metadata(&b.path).map(|m| m.len()).unwrap_or(0)).then_with(|| by_name()),
                    "modified" if !remote => fs::metadata(&a.path).and_then(|m| m.modified()).ok()
                        .cmp(&fs::metadata(&b.path).and_then(|m| m.modified()).ok()).then_with(|| by_name()),
                    _ => by_name(),
                };
                if reverse { order.reverse() } else { order }
            });
            let folders = entries.iter().filter(|e| e.dir).count();
            let empty = match location {
                _ if content_limited && entries.is_empty() => tr("Content search reached its read limit; narrow the folder and try again"),
                _ if stopped_early => tr("No matches in the part searched. This folder holds too much to search all of it; search from a folder further down."),
                _ if !search.is_empty() => tr("No matches"),
                Location::Trash => tr("The Trash is empty"),
                _ => tr("This folder is empty"),
            };
            let items: Vec<Value> = entries.iter().map(|e| {
                let mut value = item(&e.path, trashed.get(&e.path), remote, Some(e), date_style, permissions_style, previews, thumbnails_enabled);
                value["content_match"] = json!(content_matches.contains(&e.path));
                value
            }).collect();
            let status = if stopped_early {
                format!("{} {}, {} {} · {}", entries.len() - folders, tr("files"), folders, tr("folders"), tr("search stopped early: too many items"))
            } else if content_limited {
                format!("{} {}, {} {} · {}", entries.len() - folders, tr("files"), folders, tr("folders"), tr("content search reached 32 MiB read limit"))
            } else {
                format!("{} {}, {} {}", entries.len() - folders, tr("files"), folders, tr("folders"))
            };
            Listing {
                items,
                counts: files::count_entries(&entries, !remote),
                trashed,
                status,
                empty,
                failed: false,
            }
        }
        Err(e) => Listing {
            items: Vec::new(),
            counts: Vec::new(),
            trashed,
            status: String::new(),
            empty: format!("{}: {e}", tr("Cannot open this folder")),
            failed: true,
        },
    }
}

fn place_json(location: &Location, can_go_back: bool, can_go_forward: bool) -> Value {
    let crumbs: Vec<Value> = match location {
        Location::Folder(path) => {
            // On another computer the bar starts at the computer, not at the folder it is shown in.
            let server = remote::place_of(path);
            // Likewise in a vault: where it is mounted means nothing to anyone.
            let vault = vaults::root_of(path);
            let mut parts: Vec<&Path> = path.ancestors()
                .take_while(|p| server.as_ref().is_none_or(|(_, top)| p.starts_with(top)))
                .take_while(|p| vault.as_ref().is_none_or(|top| p.starts_with(top)))
                .collect();
            parts.reverse();
            // Deep paths keep their last steps, so the bar need not grow.
            let skip = parts.len().saturating_sub(5);
            parts
                .into_iter()
                .skip(skip)
                .map(|p| {
                    let name = match &server {
                        Some((address, top)) if p == top => files::server_name(address),
                        _ if p == Path::new("/") => tr("System"),
                        _ => files::file_name(p),
                    };
                    json!({ "name": name, "path": p.to_string_lossy() })
                })
                .collect()
        }
        other => vec![json!({ "name": tr(&other.name()), "path": "" })],
    };
    let (kind, path) = match location {
        Location::Folder(path) => ("folder", path.to_string_lossy().into_owned()),
        Location::Trash => ("trash", String::new()),
        Location::Network => ("network", String::new()),
    };
    json!({
        "kind": kind,
        "path": path,
        "name": tr(&location.name()),
        "crumbs": crumbs,
        "back": can_go_back,
        "forward": can_go_forward,
        "up": matches!(location, Location::Folder(p) if p.parent().is_some()),
        "desktop": matches!(location, Location::Folder(p) if *p == dirs::desktop()),
        "remote": matches!(location, Location::Folder(p) if remote::is_remote(p)),
    })
}

/// The large, full-colour picture of a drive in the sidebar's Mounted Drives (ValkyrieOS's own,
/// installed with Files: the icon themes' drive pictures are small grey boxes). Empty when it
/// is not installed (Files built by hand), so the sidebar falls back to the theme's drive icon.
pub fn drive_picture(removable: bool) -> &'static str {
    let name = drive_picture_name(removable);
    let installed = valkyrie_core::dirs::system_data()
        .into_iter()
        .any(|d| d.join("icons/hicolor/scalable/devices").join(format!("{name}.svg")).is_file());
    if installed {
        name
    } else {
        ""
    }
}

fn drive_picture_name(removable: bool) -> &'static str {
    if removable {
        "valkyrie-drive-usb"
    } else {
        "valkyrie-drive-internal"
    }
}

/// How full a drive is, for its bar's colour: "plenty" (green) under 75 %, "filling" (amber)
/// under 90 %, then "full" (red).
pub fn fullness(used: f64) -> &'static str {
    if used < 0.75 {
        "plenty"
    } else if used < 0.90 {
        "filling"
    } else {
        "full"
    }
}

/// The drives for the sidebar: those open (with how full they are), then those that can be
/// opened. Removable ones can be unplugged safely from their menu.
fn drives_json() -> Vec<Value> {
    let volumes = udisks::volumes();
    let mut out: Vec<Value> = run::drives()
        .into_iter()
        .map(|drive| {
            let volume = volumes.iter().find(|v| v.mounts.contains(&drive.mount));
            let free = ((1.0 - drive.used) * drive.size as f64) as u64;
            json!({
                "name": if drive.mount == Path::new("/") { tr("File System") } else { volume.map_or(drive.name.clone(), |v| v.name.clone()) },
                "path": drive.mount.to_string_lossy(),
                "used": drive.used,
                "free": format!("{} {}", run::size_text(free), tr("free")),
                "tip": format!("{:.0}% of {} used", drive.used * 100.0, run::size_text(drive.size)),
                "object": volume.filter(|v| v.can_unplug && drive.mount != Path::new("/")).map(|v| v.object.clone()),
                "icon": if volume.is_some_and(|v| v.can_unplug) { "drive-removable-media-symbolic" } else { "drive-harddisk-symbolic" },
                "picture": drive_picture(volume.is_some_and(|v| v.can_unplug)),
                "fullness": fullness(drive.used),
            })
        })
        .collect();
    for volume in volumes.iter().filter(|v| {
        v.mounts.is_empty() && !v.system && (!v.encrypted || v.can_unplug)
    }) {
        out.push(json!({
            "name": volume.name, "path": "", "object": volume.object, "icon": "drive-removable-media-symbolic",
            "encrypted": volume.encrypted,
            "picture": drive_picture(volume.can_unplug),
            "tip": if volume.encrypted { tr("Click to unlock") } else { tr("Click to open") },
        }));
    }
    out
}

fn sidebar_json() -> Value {
    let places: Vec<Value> = files::home_places()
        .into_iter()
        .map(|(name, icon, path)| json!({ "name": tr(name), "icon": icon, "path": path.to_string_lossy() }))
        .collect();
    // A folder that has gone is left out but stays in the settings, in case a drive comes back.
    let favorites: Vec<Value> = Settings::load()
        .favorites
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| json!({ "name": files::file_name(&p), "path": p.to_string_lossy() }))
        .collect();
    let servers: Vec<Value> = files::saved_servers()
        .into_iter()
        .map(|a| json!({ "name": files::server_name(&a), "address": a }))
        .collect();
    json!({
        "places": places,
        "trashFull": !fileops::trash_is_empty(),
        "favorites": favorites,
        "servers": servers,
        "drives": drives_json(),
        "shares": files::network_shares()
            .into_iter()
            .map(|s| json!({ "name": s.name, "path": s.path.to_string_lossy(), "tip": s.source }))
            .collect::<Vec<_>>(),
    })
}

fn is_favorite(path: &Path) -> bool {
    Settings::load().favorites.iter().any(|f| f == path)
}

fn toggle_favorite(path: &Path) {
    config::update(|s| {
        if let Some(at) = s.favorites.iter().position(|f| f == path) {
            s.favorites.remove(at);
        } else {
            s.favorites.push(path.to_path_buf());
        }
    });
}

fn favorite_entry(path: &Path) -> Value {
    if is_favorite(path) {
        entry("Remove from favorites", "starred-symbolic", "favorite")
    } else {
        entry("Add to favorites", "non-starred-symbolic", "favorite")
    }
}

/// ValkyrieOS's terminal, or on another desktop the one it prefers (xdg-terminal-exec), or Konsole.
fn terminal(folder: &Path) {
    if run::on_path("valkyrie-terminal") {
        run::start("valkyrie-terminal", &["--cwd", &folder.to_string_lossy()]);
    } else if run::on_path("xdg-terminal-exec") {
        let _ = std::process::Command::new("xdg-terminal-exec").current_dir(folder).spawn();
    } else {
        run::start("konsole", &["--workdir", &folder.to_string_lossy()]);
    }
}

/// A date and time for Properties: "9 December 2026, 18:00".
fn date_text(time: std::time::SystemTime) -> String {
    let Ok(since) = time.duration_since(std::time::UNIX_EPOCH) else { return String::new() };
    let seconds = since.as_secs() as libc::time_t;
    // SAFETY: localtime_r only writes into the tm it is given, which is plain data.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return String::new();
        }
        tm
    };
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{} {} {}, {:02}:{:02}", tm.tm_mday, tr(MONTHS[tm.tm_mon as usize % 12]), tm.tm_year + 1900, tm.tm_hour, tm.tm_min)
}

fn date_text_style(time: std::time::SystemTime, style: &str) -> String {
    if style == "relative" {
        let age = std::time::SystemTime::now().duration_since(time).unwrap_or_default();
        let seconds = age.as_secs();
        if seconds < 60 { return tr("Just now"); }
        if seconds < 3600 { return format!("{} {}", seconds / 60, tr("minutes ago")); }
        if seconds < 86_400 { return format!("{} {}", seconds / 3600, tr("hours ago")); }
        if seconds < 604_800 { return format!("{} {}", seconds / 86_400, tr("days ago")); }
    }
    if style == "short" {
        let Ok(since) = time.duration_since(std::time::UNIX_EPOCH) else { return String::new() };
        let seconds = since.as_secs() as libc::time_t;
        // SAFETY: localtime_r writes a plain `tm` value supplied by the caller.
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&seconds, &mut tm).is_null() { return String::new(); }
            tm
        };
        return format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min);
    }
    date_text(time)
}

fn permission_text(meta: &fs::Metadata, directory: bool, style: &str) -> String {
    let mode = meta.permissions().mode() & 0o7777;
    let octal = format!("{:04o}", mode);
    let mut symbolic = String::with_capacity(10);
    symbolic.push(if directory { 'd' } else { '-' });
    for (mask, on, off) in [
        (0o400, 'r', '-'), (0o200, 'w', '-'), (0o100, 'x', '-'),
        (0o040, 'r', '-'), (0o020, 'w', '-'), (0o010, 'x', '-'),
        (0o004, 'r', '-'), (0o002, 'w', '-'), (0o001, 'x', '-'),
    ] {
        symbolic.push(if mode & mask != 0 { on } else { off });
    }
    match style {
        "octal" => octal,
        "combined" => format!("{symbolic} ({octal})"),
        _ => symbolic,
    }
}

fn valid_preview_mime(value: &str) -> bool {
    let Some((major, minor)) = value.split_once('/') else { return false };
    let token = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'));
    token(major) && (minor == "*" || token(minor))
}

fn preview_mime_allowed(mime: &str, allowed: &[String]) -> bool {
    allowed.iter().any(|pattern| {
        pattern == mime || pattern.strip_suffix("/*").is_some_and(|major| mime.starts_with(&format!("{major}/")))
    })
}

impl qobject::FilesModel {
    fn location(&self) -> Location {
        let index = self.current.max(0) as usize;
        self.open_tabs.get(index).map_or_else(|| Location::Folder(dirs::home()), |t| t.location.clone())
    }

    fn folder(&self) -> Option<PathBuf> {
        match self.location() {
            Location::Folder(path) if vaults::require_unlocked(&path).is_ok() => Some(path),
            _ => None,
        }
    }

    fn tabs_json(&self) -> String {
        let tabs: Vec<Value> = self
            .open_tabs
            .iter()
            .map(|t| json!({ "name": tr(&t.location.name()), "icon": t.location.icon() }))
            .collect();
        Value::Array(tabs).to_string()
    }

    /// Everything that follows from where the current tab is.
    fn show(mut self: Pin<&mut Self>) {
        if let Location::Folder(path) = self.location() {
            if vaults::require_unlocked(&path).is_err() {
                let current = self.current.max(0) as usize;
                if let Some(tab) = self.as_mut().rust_mut().get_mut().open_tabs.get_mut(current) {
                    tab.location = Location::Folder(dirs::home());
                }
            }
        }
        let location = self.location();
        let settings = Settings::load();
        self.as_mut().apply_view_preferences(&settings, &location);
        self.as_mut().sync_extra_preferences(&settings);
        let tab = self.open_tabs.get(self.current as usize);
        let back = tab.is_some_and(|t| !t.history.is_empty());
        let ahead = tab.is_some_and(|t| !t.ahead.is_empty());
        let tabs = self.tabs_json();
        self.as_mut().set_tabs(q(&tabs));
        self.as_mut().set_place(q(&place_json(&location, back, ahead).to_string()));
        // Watch the folder on screen for changes made by others.
        let folder = match &location {
            Location::Folder(path) => Some(path.clone()),
            Location::Trash => Some(fileops::home_trash().join("files")),
            Location::Network => None,
        };
        let thread = self.qt_thread();
        let watcher = folder.and_then(|f| {
            watch::watch(&f, Duration::from_millis(300), move || {
                let _ = thread.queue(|model| model.reload());
            })
        });
        self.as_mut().rust_mut().get_mut().watcher = watcher;
        if location == Location::Network {
            self.as_mut().network_page();
            if self.nearby.is_none() {
                self.as_mut().look_nearby();
            }
        }
        self.reload();
    }

    fn network_page(mut self: Pin<&mut Self>) {
        let connected: Vec<Value> = remote::connected()
            .into_iter()
            .map(|(address, path)| json!({ "name": files::server_name(&address), "address": address, "path": path.to_string_lossy() }))
            .collect();
        let saved: Vec<Value> = files::saved_servers().into_iter().map(|a| json!({ "name": files::server_name(&a), "address": a })).collect();
        let nearby = match &self.nearby {
            None => json!(null),
            Some(Ok(found)) => json!(found
                .iter()
                .map(|f| json!({ "name": f.name, "kind": tr(f.kind), "address": f.address }))
                .collect::<Vec<_>>()),
            Some(Err(e)) => json!(e),
        };
        let page = json!({ "connected": connected, "saved": saved, "nearby": nearby, "looking": self.looking });
        self.as_mut().set_network(q(&page.to_string()));
    }

    fn move_to(mut self: Pin<&mut Self>, location: Location) {
        let index = self.current as usize;
        {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            this.search.clear();
            let Some(tab) = this.open_tabs.get_mut(index) else { return };
            if tab.location == location {
                return;
            }
            let previous = std::mem::replace(&mut tab.location, location);
            tab.history.push(previous);
            tab.ahead.clear();
        }
        self.show();
    }

    fn say(mut self: Pin<&mut Self>, title: &str, text: &str) {
        valkyrie_core::sound::play("dialog-error");
        self.as_mut().set_message(q(&json!({ "title": tr(title), "text": text }).to_string()));
    }

    /// Slow file work on a thread; then the place is read again with what arrived selected.
    fn work(mut self: Pin<&mut Self>, doing: &str, job: impl FnOnce() -> Result<Vec<PathBuf>, String> + Send + 'static) {
        self.as_mut().rust_mut().get_mut().busy += 1;
        self.as_mut().set_status(q(&tr(doing)));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = job();
            let _ = thread.queue(move |mut model| {
                {
                    let mut this = model.as_mut().rust_mut();
                    let this = this.as_mut().get_mut();
                    this.busy = this.busy.saturating_sub(1);
                }
                match result {
                    Ok(made) => {
                        let chosen: Vec<String> = made.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        model.as_mut().set_chosen(q(&json!(chosen).to_string()));
                    }
                    Err(e) => model.as_mut().say("Something went wrong", &e),
                }
                model.as_mut().poll();
                model.reload();
            });
        });
    }

    fn trashed_of(&self, paths: &[PathBuf]) -> Vec<Trashed> {
        paths.iter().filter_map(|p| self.trashed.get(p).cloned()).collect()
    }
}

impl qobject::FilesModel {
    fn go(self: Pin<&mut Self>, path: &QString) {
        let path = PathBuf::from(path.to_string());
        if path.is_dir() {
            self.move_to(Location::Folder(path));
        }
    }

    fn go_trash(self: Pin<&mut Self>) {
        self.move_to(Location::Trash);
    }

    fn go_network(self: Pin<&mut Self>) {
        self.move_to(Location::Network);
    }

    fn back(mut self: Pin<&mut Self>) {
        let index = self.current as usize;
        {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            this.search.clear();
            let Some(tab) = this.open_tabs.get_mut(index) else { return };
            let Some(previous) = tab.history.pop() else { return };
            let here = std::mem::replace(&mut tab.location, previous);
            tab.ahead.push(here);
        }
        self.show();
    }

    fn forward(mut self: Pin<&mut Self>) {
        let index = self.current as usize;
        {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            this.search.clear();
            let Some(tab) = this.open_tabs.get_mut(index) else { return };
            let Some(next) = tab.ahead.pop() else { return };
            let here = std::mem::replace(&mut tab.location, next);
            tab.history.push(here);
        }
        self.show();
    }

    fn up(self: Pin<&mut Self>) {
        if let Some(parent) = self.folder().and_then(|p| p.parent().map(Path::to_path_buf)) {
            self.move_to(Location::Folder(parent));
        }
    }

    fn new_tab(mut self: Pin<&mut Self>, path: &QString) {
        let path = path.to_string();
        let settings = Settings::load();
        let location = if path.is_empty() {
            if settings.files_new_tab_home { Location::Folder(dirs::home()) } else { self.location() }
        } else { Location::Folder(PathBuf::from(path)) };
        let index = {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            this.search.clear();
            let at = if settings.files_new_tab_position == "after_current" {
                (this.current.max(0) as usize + 1).min(this.open_tabs.len())
            } else { this.open_tabs.len() };
            this.open_tabs.insert(at, Tab { location, history: Vec::new(), ahead: Vec::new() });
            at
        };
        self.as_mut().set_current(index as i32);
        self.show();
    }

    fn duplicate_tab(mut self: Pin<&mut Self>, index: i32) {
        let Some(tab) = self.open_tabs.get(index.max(0) as usize) else { return; };
        let duplicate = Tab { location: tab.location.clone(), history: tab.history.clone(), ahead: tab.ahead.clone() };
        let settings = Settings::load();
        let at = {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            let at = if settings.files_new_tab_position == "after_current" {
                (index.max(0) as usize + 1).min(this.open_tabs.len())
            } else { this.open_tabs.len() };
            this.open_tabs.insert(at, duplicate);
            at
        };
        self.as_mut().set_current(at as i32);
        self.show();
    }

    fn save_session(&self) {
        let settings = Settings::load();
        let encode = |location: &Location| match location {
            Location::Folder(path) if vaults::is_private_path(path) => dirs::home().to_string_lossy().into_owned(),
            Location::Folder(path) => path.to_string_lossy().into_owned(),
            Location::Trash => "trash:".into(),
            Location::Network => "network:".into(),
        };
        if let Some(tab) = self.open_tabs.get(self.current.max(0) as usize) {
            let last = json!(encode(&tab.location)).to_string();
            let path = config::directory().join("files-last-location.json");
            if fs::create_dir_all(config::directory()).and_then(|()| fs::write(path.with_extension("json.tmp"), last)).is_ok() {
                let _ = fs::rename(path.with_extension("json.tmp"), path);
            }
        }
        if !settings.files_restore_tabs { return; }
        let locations: Vec<String> = self.open_tabs.iter().map(|tab| encode(&tab.location)).collect();
        let text = json!({"current": self.current, "locations": locations}).to_string();
        let path = config::directory().join("files-session.json");
        if fs::create_dir_all(config::directory()).and_then(|()| fs::write(path.with_extension("json.tmp"), text)).is_ok() {
            let _ = fs::rename(path.with_extension("json.tmp"), path);
        }
    }

    fn start_transfer(mut self: Pin<&mut Self>, sources: Vec<PathBuf>, target: PathBuf, copy: bool, clear_cut: bool, doing: &'static str) {
        if sources.is_empty() || !target.is_dir() { return; }
        let job = TransferJob { sources, target, copy, clear_cut, doing, conflict_policy: None };
        if *self.transfer_running() || !self.transfer_conflicts().is_empty() {
            let queue_full = self.as_ref().rust().transfer_queue.len() >= MAX_QUEUED_TRANSFERS;
            if queue_full {
                self.as_mut().say("Transfer queue is full", &tr("Finish or clear queued transfers before adding more."));
                return;
            }
            let count = {
                let mut rust = self.as_mut().rust_mut();
                let rust = rust.as_mut().get_mut();
                rust.transfer_queue.push_back(job);
                rust.transfer_queue.len() as i32
            };
            self.as_mut().set_transfer_queue_count(count);
            self.as_mut().set_status(q(&tr("Transfer added to queue")));
            return;
        }
        self.as_mut().run_transfer_job(job);
    }

    fn run_transfer_job(mut self: Pin<&mut Self>, job: TransferJob) {
        if job.conflict_policy.is_some() {
            self.execute_transfer_job(job);
            return;
        }
        self.as_mut().set_transfer_running(true);
        self.as_mut().set_transfer_progress(q(&tr("Checking for name conflicts…")));
        self.as_mut().set_status(q(&tr("Checking for name conflicts…")));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let conflicts = fileops::transfer_conflicts(&job.sources, &job.target, !job.copy);
            let _ = thread.queue(move |mut model| {
                if conflicts.is_empty() {
                    let mut job = job;
                    job.conflict_policy = Some(fileops::ConflictPolicy::KeepBoth);
                    model.as_mut().execute_transfer_job(job);
                } else {
                    let names: Vec<String> = conflicts.iter().filter_map(|(_, to)| to.file_name().map(|n| n.to_string_lossy().into_owned())).take(6).collect();
                    let info = json!({"count": conflicts.len(), "names": names, "canReplace": !vaults::is_private_path(&job.target)}).to_string();
                    {
                        let mut rust = model.as_mut().rust_mut();
                        rust.as_mut().get_mut().pending_transfer = Some(job);
                    }
                    model.as_mut().set_transfer_progress(q(""));
                    model.as_mut().set_transfer_conflicts(q(&info));
                    model.as_mut().set_transfer_running(false);
                    model.as_mut().set_status(q("Some destination names already exist"));
                }
            });
        });
    }

    fn execute_transfer_job(mut self: Pin<&mut Self>, job: TransferJob) {
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.as_mut().rust_mut().get_mut().transfer_cancel = Some(cancelled.clone());
        self.as_mut().set_transfer_running(true);
        self.as_mut().set_transfer_progress(q(&tr(job.doing)));
        self.as_mut().set_status(q(&tr(job.doing)));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let total = job.sources.iter().map(|source| fileops::folder_size(source)).sum::<u64>().max(1);
            let mut last_report = std::time::Instant::now() - Duration::from_secs(1);
            let report = fileops::transfer_all_cancellable_with_policy(&job.sources, &job.target, !job.copy,
                job.conflict_policy.unwrap_or(fileops::ConflictPolicy::KeepBoth), &cancelled, |done| {
                if last_report.elapsed() < Duration::from_millis(120) && done < total { return; }
                last_report = std::time::Instant::now();
                let progress = format!("{} / {}", run::size_text(done), run::size_text(total));
                let _ = thread.queue(move |mut model| model.as_mut().set_transfer_progress(q(&progress)));
            });
            let was_cancelled = cancelled.load(Ordering::Relaxed);
            let _ = thread.queue(move |mut model| {
                model.as_mut().rust_mut().get_mut().transfer_cancel = None;
                if job.clear_cut && !was_cancelled && report.errors.is_empty() { fileops::clear_clipboard(); }
                let made: Vec<PathBuf> = report.completed.iter().map(|(_, to)| to.clone()).collect();
                // Keep both destination and source pairs: replacement Undo restores the displaced
                // destination from Trash after moving the new item back or removing its copy.
                let moved: Vec<(PathBuf, PathBuf)> = report.completed.iter().filter(|(from, to)| from != to).cloned().collect();
                if !made.is_empty() || !report.replaced.is_empty() {
                    let undo = UndoAction::Transfer {
                        made: if job.copy { made.clone() } else { Vec::new() },
                        moved: if job.copy { Vec::new() } else { moved },
                        replaced: report.replaced,
                    };
                    model.as_mut().rust_mut().get_mut().remember_undo(undo);
                    model.as_mut().set_can_undo(true);
                }
                let chosen: Vec<String> = made.iter().map(|path| path.to_string_lossy().into_owned()).collect();
                model.as_mut().set_chosen(q(&json!(chosen).to_string()));
                if !report.errors.is_empty() {
                    model.as_mut().say("Some items could not be transferred", &report.errors.join("\n"));
                }
                let summary = if was_cancelled { tr("Transfer cancelled") }
                    else if report.skipped > 0 { format!("{} · {} skipped", tr("Transfer complete"), report.skipped) }
                    else { tr("Transfer complete") };
                model.as_mut().set_status(q(&summary));
                model.as_mut().poll();
                model.as_mut().reload();
                let (next, count) = {
                    let mut rust = model.as_mut().rust_mut();
                    let rust = rust.as_mut().get_mut();
                    let next = rust.transfer_queue.pop_front();
                    (next, rust.transfer_queue.len() as i32)
                };
                model.as_mut().set_transfer_queue_count(count);
                if let Some(next) = next {
                    model.as_mut().run_transfer_job(next);
                } else {
                    model.as_mut().set_transfer_progress(q(""));
                    model.as_mut().set_transfer_running(false);
                }
            });
        });
    }

    fn start_trash(mut self: Pin<&mut Self>, paths: Vec<PathBuf>) {
        if paths.is_empty() { return; }
        self.as_mut().rust_mut().get_mut().busy += 1;
        self.as_mut().set_status(q(&tr("Moving to Trash…")));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            // What was in the Trash before, so Undo brings back only what this moved there (an
            // older thing of the same name from the same folder stays in the Trash).
            let before: std::collections::HashSet<PathBuf> = fileops::trashed().into_iter().map(|item| item.info).collect();
            let result = fileops::trash(&paths)
                .map_err(|e| format!("{e}\n\n{}", tr("Shift+Delete deletes for good where there is no Trash.")));
            let wanted: std::collections::HashSet<PathBuf> = paths.iter().cloned().collect();
            let trashed: Vec<Trashed> = fileops::trashed()
                .into_iter()
                .filter(|item| wanted.contains(&item.original) && !before.contains(&item.info))
                .collect();
            let _ = thread.queue(move |mut model| {
                {
                    let mut rust = model.as_mut().rust_mut();
                    let rust = rust.as_mut().get_mut();
                    rust.busy = rust.busy.saturating_sub(1);
                }
                match result {
                    Ok(()) => {
                        if !trashed.is_empty() {
                            model.as_mut().rust_mut().get_mut().remember_undo(UndoAction::Restore(trashed));
                            model.as_mut().set_can_undo(true);
                        }
                        model.as_mut().set_status(q("Moved to Trash"));
                    }
                    Err(error) => {
                        if !trashed.is_empty() {
                            model.as_mut().rust_mut().get_mut().remember_undo(UndoAction::Restore(trashed));
                            model.as_mut().set_can_undo(true);
                        }
                        model.as_mut().say("Could not move to Trash", &error);
                    }
                }
                model.as_mut().poll();
                model.reload();
            });
        });
    }

    fn start_restore(mut self: Pin<&mut Self>, items: Vec<Trashed>) {
        if items.is_empty() { return; }
        self.as_mut().rust_mut().get_mut().busy += 1;
        self.as_mut().set_status(q(&tr("Restoring…")));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            // Keep successes even if a later item fails so Undo can still put those back in Trash.
            let mut restored = Vec::new();
            let mut errors = Vec::new();
            for item in items {
                match fileops::restore(&item) {
                    Ok(path) => restored.push(path),
                    Err(error) => errors.push(error),
                }
            }
            let _ = thread.queue(move |mut model| {
                {
                    let mut rust = model.as_mut().rust_mut();
                    let rust = rust.as_mut().get_mut();
                    rust.busy = rust.busy.saturating_sub(1);
                    if !restored.is_empty() {
                        rust.remember_undo(UndoAction::Remove(restored.clone()));
                    }
                }
                if !restored.is_empty() { model.as_mut().set_can_undo(true); }
                if errors.is_empty() {
                    model.as_mut().set_status(q("Restored from Trash"));
                } else {
                    model.as_mut().say("Some items could not be restored", &errors.join("\n"));
                }
                let chosen: Vec<String> = restored.iter().map(|path| path.to_string_lossy().into_owned()).collect();
                model.as_mut().set_chosen(q(&json!(chosen).to_string()));
                model.as_mut().poll();
                model.reload();
            });
        });
    }

    fn clean_old_trash(mut self: Pin<&mut Self>, days: u32) {
        if days == 0 { return; }
        self.as_mut().rust_mut().get_mut().busy += 1;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = fileops::empty_trash_older_than(days);
            let _ = thread.queue(move |mut model| {
                {
                    let mut rust = model.as_mut().rust_mut();
                    let rust = rust.as_mut().get_mut();
                    rust.busy = rust.busy.saturating_sub(1);
                }
                match result {
                    Ok(removed) if removed > 0 => model.as_mut().set_status(q(&format!("Removed {removed} old Trash items"))),
                    Err(error) => model.as_mut().say("Could not clean old Trash items", &error),
                    _ => {}
                }
                model.as_mut().poll();
                model.reload();
            });
        });
    }

    fn cancel_transfer(self: Pin<&mut Self>) {
        if let Some(cancel) = &self.transfer_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn cancel_connection(mut self: Pin<&mut Self>) {
        let cancel = self.as_mut().rust_mut().get_mut().connection_cancel.take();
        if let Some(cancel) = cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.connection_generation.fetch_add(1, Ordering::SeqCst);
        self.as_mut().set_connection_running(false);
        self.as_mut().set_status(q(&tr("Connection cancelled")));
    }

    fn resolve_transfer_conflict(mut self: Pin<&mut Self>, choice: &QString) {
        let choice = choice.to_string();
        let pending = self.as_mut().rust_mut().get_mut().pending_transfer.take();
        self.as_mut().set_transfer_conflicts(q(""));
        let Some(mut job) = pending else { return };
        job.conflict_policy = Some(match choice.as_str() {
            "replace" => fileops::ConflictPolicy::Replace,
            "skip" => fileops::ConflictPolicy::Skip,
            _ => fileops::ConflictPolicy::KeepBoth,
        });
        if choice == "cancel" {
            self.as_mut().set_status(q("Transfer cancelled"));
            let (next, count) = {
                let mut rust = self.as_mut().rust_mut();
                let rust = rust.as_mut().get_mut();
                (rust.transfer_queue.pop_front(), rust.transfer_queue.len() as i32)
            };
            self.as_mut().set_transfer_queue_count(count);
            if let Some(next) = next {
                self.as_mut().run_transfer_job(next);
            } else {
                self.as_mut().set_transfer_progress(q(""));
                self.as_mut().set_transfer_running(false);
            }
        } else {
            self.as_mut().run_transfer_job(job);
        }
    }

    fn clear_transfer_queue(mut self: Pin<&mut Self>) {
        let had_jobs = {
            let mut rust = self.as_mut().rust_mut();
            let rust = rust.as_mut().get_mut();
            let had_jobs = !rust.transfer_queue.is_empty();
            rust.transfer_queue.clear();
            had_jobs
        };
        if !had_jobs { return; }
        self.as_mut().set_transfer_queue_count(0);
        self.as_mut().set_status(q(&tr("Queued transfers cleared")));
    }

    fn undo(mut self: Pin<&mut Self>) {
        let action = self.as_mut().rust_mut().get_mut().undo_stack.pop();
        let Some(action) = action else { return; };
        let can_undo = !self.as_mut().rust_mut().get_mut().undo_stack.is_empty();
        self.as_mut().set_can_undo(can_undo);
        self.as_mut().work("Undoing…", move || match action {
            UndoAction::Remove(paths) => fileops::trash(&paths).map(|()| Vec::new()),
            UndoAction::Rename(pairs) => {
                let mut restored = Vec::new();
                for (original, renamed) in pairs {
                    let Some(name) = original.file_name().and_then(|name| name.to_str()) else { continue };
                    restored.push(fileops::rename(&renamed, name)?);
                }
                Ok(restored)
            }
            UndoAction::Restore(items) => {
                let mut restored = Vec::new();
                for item in items { restored.push(fileops::restore(&item)?); }
                Ok(restored)
            }
            UndoAction::Transfer { made, moved, replaced } => {
                let mut restored = Vec::new();
                if !made.is_empty() { fileops::trash(&made)?; }
                for (original, destination) in moved {
                    let Some(parent) = original.parent() else { continue };
                    restored.extend(fileops::transfer_all(&[destination], parent, true)?);
                }
                for item in replaced { restored.push(fileops::restore(&item)?); }
                Ok(restored)
            }
        });
    }

    fn switch_tab(mut self: Pin<&mut Self>, index: i32) {
        if index >= 0 && (index as usize) < self.open_tabs.len() && index != self.current {
            self.as_mut().rust_mut().get_mut().search.clear();
            self.as_mut().set_current(index);
            self.show();
        }
    }

    fn close_tab(mut self: Pin<&mut Self>, index: i32) -> bool {
        let count = self.open_tabs.len();
        let index = index.max(0) as usize;
        if index >= count {
            return true;
        }
        if count == 1 {
            return false;
        }
        self.as_mut().rust_mut().get_mut().open_tabs.remove(index);
        let current = self.current as usize;
        if current > index || current == count - 1 {
            self.as_mut().set_current(current.saturating_sub(1) as i32);
        }
        self.show();
        true
    }

    fn keep_only(mut self: Pin<&mut Self>, index: i32) {
        {
            let mut this = self.as_mut().rust_mut();
            let this = this.as_mut().get_mut();
            if index < 0 || index as usize >= this.open_tabs.len() {
                return;
            }
            let kept = this.open_tabs.swap_remove(index as usize);
            this.open_tabs = vec![kept];
        }
        self.as_mut().set_current(0);
        self.show();
    }

    fn filter(mut self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        if text != self.search {
            self.as_mut().rust_mut().get_mut().search = text;
            self.as_mut().reload();
        }
    }

    fn search_progress(&self) -> i32 {
        self.search_scanned.load(Ordering::Relaxed).min(i32::MAX as u64) as i32
    }

    fn apply_view_preferences(mut self: Pin<&mut Self>, settings: &Settings, location: &Location) {
        let view = match location {
            Location::Folder(path) if settings.files_remember_view && !remote::is_remote(path) => settings.files_view_for(path),
            _ => FilesFolderView::from_settings(settings),
        };
        self.as_mut().set_show_hidden(view.show_hidden);
        self.as_mut().set_files_sort(q(&view.sort));
        self.as_mut().set_files_sort_reverse(view.reverse);
        self.as_mut().set_files_folders_first(view.folders_first);
        self.as_mut().set_files_icon_size(view.icon_size as i32);
        self.as_mut().set_files_thumbnails(view.thumbnails);
        self.as_mut().set_files_view_mode(q(&view.mode));
        self.as_mut().set_files_remember_view(settings.files_remember_view);
        self.as_mut().set_files_show_size(view.show_size);
        self.as_mut().set_files_show_modified(view.show_modified);
        self.as_mut().set_files_show_permissions(view.show_permissions);
        self.as_mut().set_files_date_style(q(&view.date_style));
        self.as_mut().set_files_permissions_style(q(&view.permissions_style));
    }

    fn sync_extra_preferences(mut self: Pin<&mut Self>, settings: &Settings) {
        self.as_mut().set_files_new_tab_position(q(&settings.files_new_tab_position));
        self.as_mut().set_files_split_close(q(&settings.files_split_close));
        self.as_mut().set_files_trash_retention_days(settings.files_trash_retention_days as i32);
        self.as_mut().set_files_preview_images(settings.files_preview_images);
        self.as_mut().set_files_preview_videos(settings.files_preview_videos);
        self.as_mut().set_files_preview_folders(settings.files_preview_folders);
        self.as_mut().set_files_preview_max_local_mb(settings.files_preview_max_local_mb as i32);
        self.as_mut().set_files_preview_remote(settings.files_preview_remote);
        self.as_mut().set_files_preview_max_remote_mb(settings.files_preview_max_remote_mb as i32);
        self.as_mut().set_files_preview_vaults(settings.files_preview_vaults);
        self.as_mut().set_files_preview_max_vault_mb(settings.files_preview_max_vault_mb as i32);
        self.as_mut().set_files_preview_mimes(q(&settings.files_preview_mimes.join(", ")));
    }

    fn set_preference(mut self: Pin<&mut Self>, key: &QString, value: &QString) {
        let key = key.to_string();
        let value = value.to_string();
        let folder = self.folder();
        update_file_settings(|settings| {
            if key == "remember_view" {
                settings.files_remember_view = value == "true";
                if settings.files_remember_view {
                    if let Some(folder) = folder.as_ref().filter(|path| !remote::is_remote(path) && !vaults::is_private_path(path)) {
                        let initial = FilesFolderView::from_settings(settings);
                        settings.files_folder_views.entry(folder.clone()).or_insert(initial);
                    }
                }
                return;
            }
            if settings.files_remember_view && matches!(key.as_str(), "show_hidden" | "sort" | "sort_reverse" | "folders_first" | "icon_size" | "thumbnails" | "view_mode" | "show_size" | "show_modified" | "show_permissions" | "date_style" | "permissions_style") {
                if let Some(folder) = folder.as_ref().filter(|path| !remote::is_remote(path) && !vaults::is_private_path(path)) {
                    set_folder_view_option(settings, folder, &key, &value);
                    return;
                }
            }
            match key.as_str() {
            "show_hidden" => settings.files_show_hidden = value == "true",
            "sort" if matches!(value.as_str(), "name" | "type" | "size" | "modified") => settings.files_sort = value.clone(),
            "sort_reverse" => settings.files_sort_reverse = value == "true",
            "folders_first" => settings.files_folders_first = value == "true",
            "icon_size" => settings.files_icon_size = value.parse().map_or(96, |n: u32| n.clamp(64, 160)),
            "thumbnails" => settings.files_thumbnails = value == "true",
            "sidebar_visible" => settings.files_sidebar_visible = value == "true",
            "sidebar_width" => settings.files_sidebar_width = value.parse().map_or(220, |n: u32| n.clamp(160, 420)),
            "details_visible" => settings.files_details_visible = value == "true",
            "details_width" => settings.files_details_width = value.parse().map_or(240, |n: u32| n.clamp(180, 480)),
            "new_tab_home" => settings.files_new_tab_home = value == "true",
            "single_click" => settings.files_single_click = value == "true",
            "view_mode" if matches!(value.as_str(), "grid" | "list" | "compact") => settings.files_view_mode = value.clone(),
            "restore_tabs" => settings.files_restore_tabs = value == "true",
            "search_recursive" => settings.files_search_recursive = value == "true",
            "search_contents" => settings.files_search_contents = value == "true",
            "search_case_sensitive" => settings.files_search_case_sensitive = value == "true",
            "show_places" => settings.files_show_places = value == "true",
            "show_favorites" => settings.files_show_favorites = value == "true",
            "show_network" => settings.files_show_network = value == "true",
            "show_drives" => settings.files_show_drives = value == "true",
            "start_last_location" => settings.files_start_last_location = value == "true",
            "search_kind" if matches!(value.as_str(), "all" | "folders" | "images" | "videos" | "audio" | "documents" | "code") => settings.files_search_kind = value.clone(),
            "search_date" if matches!(value.as_str(), "any" | "day" | "week" | "month" | "year") => settings.files_search_date = value.clone(),
            "search_size" if matches!(value.as_str(), "any" | "empty" | "small" | "medium" | "large" | "huge") => settings.files_search_size = value.clone(),
            "show_tooltips" => settings.files_show_tooltips = value == "true",
            "confirm_trash" => settings.files_confirm_trash = value == "true",
            "confirm_delete" => settings.files_confirm_delete = value == "true",
            "confirm_empty_trash" => settings.files_confirm_empty_trash = value == "true",
            "service_terminal" => settings.files_service_terminal = value == "true",
            "service_shortcut" => settings.files_service_shortcut = value == "true",
            "service_wallpaper" => settings.files_service_wallpaper = value == "true",
            "service_archives" => settings.files_service_archives = value == "true",
            "show_size" => settings.files_show_size = value == "true",
            "show_modified" => settings.files_show_modified = value == "true",
            "show_permissions" => settings.files_show_permissions = value == "true",
            "date_style" if matches!(value.as_str(), "long" | "short" | "relative") => settings.files_date_style = value.clone(),
            "permissions_style" if matches!(value.as_str(), "symbolic" | "octal" | "combined") => settings.files_permissions_style = value.clone(),
            "new_tab_position" if matches!(value.as_str(), "after_current" | "end") => settings.files_new_tab_position = value.clone(),
            "split_close" if matches!(value.as_str(), "active" | "left" | "right") => settings.files_split_close = value.clone(),
            "trash_retention_days" => settings.files_trash_retention_days = value.parse().map_or(0, |v: u32| if [0, 7, 30, 90].contains(&v) { v } else { 0 }),
            "preview_images" => settings.files_preview_images = value == "true",
            "preview_videos" => settings.files_preview_videos = value == "true",
            "preview_folders" => settings.files_preview_folders = value == "true",
            "preview_max_local_mb" => settings.files_preview_max_local_mb = value.parse().map_or(12, |v: u32| v.clamp(1, 1024)),
            "preview_remote" => settings.files_preview_remote = value == "true",
            "preview_max_remote_mb" => settings.files_preview_max_remote_mb = value.parse().map_or(8, |v: u32| v.clamp(1, 1024)),
            "preview_vaults" => settings.files_preview_vaults = value == "true",
            "preview_max_vault_mb" => settings.files_preview_max_vault_mb = value.parse().map_or(12, |v: u32| v.clamp(1, 1024)),
            "preview_mimes" => settings.files_preview_mimes = value.split(',').map(str::trim)
                .filter(|mime| valid_preview_mime(mime)).map(str::to_string).collect(),
            _ => {}
            }
        });
        let settings = Settings::load();
        let location = self.location();
        self.as_mut().apply_view_preferences(&settings, &location);
        self.as_mut().sync_extra_preferences(&settings);
        self.as_mut().set_files_sidebar_visible(settings.files_sidebar_visible);
        self.as_mut().set_files_sidebar_width(settings.files_sidebar_width as i32);
        self.as_mut().set_files_details_visible(settings.files_details_visible);
        self.as_mut().set_files_details_width(settings.files_details_width as i32);
        self.as_mut().set_files_new_tab_home(settings.files_new_tab_home);
        self.as_mut().set_files_single_click(settings.files_single_click);
        self.as_mut().set_files_restore_tabs(settings.files_restore_tabs);
        self.as_mut().set_files_search_recursive(settings.files_search_recursive);
        self.as_mut().set_files_search_contents(settings.files_search_contents);
        self.as_mut().set_files_search_case_sensitive(settings.files_search_case_sensitive);
        self.as_mut().set_files_show_places(settings.files_show_places);
        self.as_mut().set_files_show_favorites(settings.files_show_favorites);
        self.as_mut().set_files_show_network(settings.files_show_network);
        self.as_mut().set_files_show_drives(settings.files_show_drives);
        self.as_mut().set_files_start_last_location(settings.files_start_last_location);
        self.as_mut().set_files_search_kind(q(&settings.files_search_kind));
        self.as_mut().set_files_search_date(q(&settings.files_search_date));
        self.as_mut().set_files_search_size(q(&settings.files_search_size));
        self.as_mut().set_files_show_tooltips(settings.files_show_tooltips);
        self.as_mut().set_files_confirm_trash(settings.files_confirm_trash);
        self.as_mut().set_files_confirm_delete(settings.files_confirm_delete);
        self.as_mut().set_files_confirm_empty_trash(settings.files_confirm_empty_trash);
        self.as_mut().set_files_service_terminal(settings.files_service_terminal);
        self.as_mut().set_files_service_shortcut(settings.files_service_shortcut);
        self.as_mut().set_files_service_wallpaper(settings.files_service_wallpaper);
        self.as_mut().set_files_service_archives(settings.files_service_archives);
        if matches!(key.as_str(), "show_hidden" | "sort" | "sort_reverse" | "folders_first" | "thumbnails" | "search_recursive" | "search_contents" | "search_case_sensitive" | "search_kind" | "search_date" | "search_size" | "view_mode" | "remember_view" | "show_size" | "show_modified" | "show_permissions" | "date_style" | "permissions_style" | "preview_images" | "preview_videos" | "preview_folders" | "preview_max_local_mb" | "preview_remote" | "preview_max_remote_mb" | "preview_vaults" | "preview_max_vault_mb" | "preview_mimes") {
            self.as_mut().reload();
        }
        if key == "trash_retention_days" {
            self.as_mut().clean_old_trash(Settings::load().files_trash_retention_days);
        }
    }

    fn reset_preferences(mut self: Pin<&mut Self>) {
        update_file_settings(|settings| {
            settings.files_show_hidden = false;
            settings.files_sort = "name".into();
            settings.files_sort_reverse = false;
            settings.files_folders_first = true;
            settings.files_icon_size = 96;
            settings.files_thumbnails = true;
            settings.files_sidebar_visible = true;
            settings.files_sidebar_width = 220;
            settings.files_details_visible = true;
            settings.files_details_width = 240;
            settings.files_new_tab_home = false;
            settings.files_single_click = false;
            settings.files_view_mode = "grid".into();
            settings.files_restore_tabs = false;
            settings.files_search_recursive = false;
            settings.files_search_contents = false;
            settings.files_search_case_sensitive = false;
            settings.files_show_places = true;
            settings.files_show_favorites = true;
            settings.files_show_network = true;
            settings.files_show_drives = true;
            settings.files_start_last_location = false;
            settings.files_search_kind = "all".into();
            settings.files_search_date = "any".into();
            settings.files_search_size = "any".into();
            settings.files_show_tooltips = true;
            settings.files_confirm_trash = false;
            settings.files_confirm_delete = true;
            settings.files_confirm_empty_trash = true;
            settings.files_service_terminal = true;
            settings.files_service_shortcut = true;
            settings.files_service_wallpaper = true;
            settings.files_service_archives = true;
            settings.files_remember_view = false;
            settings.files_folder_views.clear();
            settings.files_show_size = true;
            settings.files_show_modified = true;
            settings.files_show_permissions = false;
            settings.files_date_style = "long".into();
            settings.files_permissions_style = "symbolic".into();
            settings.files_new_tab_position = "end".into();
            settings.files_split_close = "right".into();
            settings.files_trash_retention_days = 0;
            settings.files_preview_images = true;
            settings.files_preview_videos = true;
            settings.files_preview_folders = true;
            settings.files_preview_max_local_mb = 12;
            settings.files_preview_remote = false;
            settings.files_preview_max_remote_mb = 8;
            settings.files_preview_vaults = false;
            settings.files_preview_max_vault_mb = 12;
            settings.files_preview_mimes = vec!["image/*".into(), "video/*".into()];
        });
        let settings = Settings::load();
        let location = self.location();
        self.as_mut().apply_view_preferences(&settings, &location);
        self.as_mut().sync_extra_preferences(&settings);
        self.as_mut().set_files_sidebar_visible(settings.files_sidebar_visible);
        self.as_mut().set_files_sidebar_width(settings.files_sidebar_width as i32);
        self.as_mut().set_files_details_visible(settings.files_details_visible);
        self.as_mut().set_files_details_width(settings.files_details_width as i32);
        self.as_mut().set_files_new_tab_home(settings.files_new_tab_home);
        self.as_mut().set_files_single_click(settings.files_single_click);
        self.as_mut().set_files_restore_tabs(settings.files_restore_tabs);
        self.as_mut().set_files_search_recursive(settings.files_search_recursive);
        self.as_mut().set_files_search_contents(settings.files_search_contents);
        self.as_mut().set_files_search_case_sensitive(settings.files_search_case_sensitive);
        self.as_mut().set_files_show_places(settings.files_show_places);
        self.as_mut().set_files_show_favorites(settings.files_show_favorites);
        self.as_mut().set_files_show_network(settings.files_show_network);
        self.as_mut().set_files_show_drives(settings.files_show_drives);
        self.as_mut().set_files_start_last_location(settings.files_start_last_location);
        self.as_mut().set_files_search_kind(q(&settings.files_search_kind));
        self.as_mut().set_files_search_date(q(&settings.files_search_date));
        self.as_mut().set_files_search_size(q(&settings.files_search_size));
        self.as_mut().set_files_show_tooltips(settings.files_show_tooltips);
        self.as_mut().set_files_confirm_trash(settings.files_confirm_trash);
        self.as_mut().set_files_confirm_delete(settings.files_confirm_delete);
        self.as_mut().set_files_confirm_empty_trash(settings.files_confirm_empty_trash);
        self.as_mut().set_files_service_terminal(settings.files_service_terminal);
        self.as_mut().set_files_service_shortcut(settings.files_service_shortcut);
        self.as_mut().set_files_service_wallpaper(settings.files_service_wallpaper);
        self.as_mut().set_files_service_archives(settings.files_service_archives);
        self.reload();
    }

    fn reload(mut self: Pin<&mut Self>) {
        let location = self.location();
        if let Location::Folder(path) = &location {
            if vaults::require_unlocked(path).is_err() { self.check_vaults(); return; }
        }
        if location == Location::Network {
            self.as_mut().set_items(q("[]"));
            self.as_mut().set_status(q(""));
            self.network_page();
            return;
        }
        let number = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        self.as_mut().set_loading(true);
        // The tiles are made again and ask again for what they still show.
        if let Some(queue) = &self.thumbs {
            queue.clear();
        }
        let reading = self.reading.clone();
        let search_scanned = self.search_scanned.clone();
        search_scanned.store(0, Ordering::Relaxed);
        let (hidden, search) = (self.show_hidden, self.search.clone());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let settings = Settings::load();
            let view = match &location {
                Location::Folder(path) if settings.files_remember_view && !remote::is_remote(path) => settings.files_view_for(path),
                _ => FilesFolderView::from_settings(&settings),
            };
            let listing = read_place(&location, hidden, &search, settings.files_search_recursive, settings.files_search_contents, settings.files_search_case_sensitive, &settings.files_search_kind, &settings.files_search_date, &settings.files_search_size, &view.sort, view.reverse, view.folders_first, &view.date_style, &view.permissions_style, &settings, view.thumbnails, &reading, number, &search_scanned);
            if reading.load(Ordering::SeqCst) != number {
                return;
            }
            let items = Value::Array(listing.items).to_string();
            let _ = thread.queue(move |mut model| {
                if model.reading.load(Ordering::SeqCst) != number {
                    return;
                }
                {
                    let mut this = model.as_mut().rust_mut();
                    let this = this.as_mut().get_mut();
                    this.trashed = listing.trashed;
                    this.folder_counts = match &location {
                        Location::Folder(path) => Some((path.clone(), listing.counts)),
                        _ => None,
                    };
                }
                model.as_mut().set_items(QString::from(items.as_str()));
                model.as_mut().set_loading(false);
                if model.busy == 0 {
                    model.as_mut().set_status(q(&listing.status));
                }
                model.as_mut().set_empty_text(q(&listing.empty));
                if listing.failed {
                    valkyrie_core::sound::play("dialog-error");
                }
                let next = model.revision + 1;
                model.as_mut().set_revision(next);
            });
        });
    }

    fn want_thumb(mut self: Pin<&mut Self>, path: &QString) {
        let path = PathBuf::from(path.to_string());
        if vaults::is_private_path(&path) {
            if !self.files_preview_vaults || vaults::id_of(&path).is_none() || vaults::require_unlocked(&path).is_err() {
                return;
            }
        }
        if self.thumbs.is_none() {
            let queue = Arc::new(ThumbQueue::default());
            for _ in 0..2 {
                let (queue, thread) = (queue.clone(), self.qt_thread());
                std::thread::spawn(move || loop {
                    let (path, remote) = queue.next();
                    let limit = std::time::Duration::from_secs(if remote { 30 } else { 15 });
                    let made = if vaults::is_private_path(&path) {
                        valkyrie_core::thumbnails::make_video_in_vault(&path, limit)
                    } else {
                        valkyrie_core::thumbnails::make_video(&path, limit)
                    };
                    queue.finished(&path, remote, made.is_ok());
                    if let Ok(file) = made {
                        let (path, file) = (path.to_string_lossy().into_owned(), file.to_string_lossy().into_owned());
                        let _ = thread.queue(move |model| model.thumb_ready(&q(&path), &q(&file)));
                    }
                });
            }
            self.as_mut().rust_mut().get_mut().thumbs = Some(queue);
        }
        let remote = remote::is_remote(&path);
        if let Some(queue) = &self.thumbs {
            queue.ask(path, remote);
        }
    }

    fn check_vaults(mut self: Pin<&mut Self>) {
        let locked = |location: &Location| match location {
            Location::Folder(path) => vaults::require_unlocked(path).is_err(),
            _ => false,
        };
        let mut changed = false;
        {
            let mut rust = self.as_mut().rust_mut();
            let rust = rust.as_mut().get_mut();
            for tab in &mut rust.open_tabs {
                if locked(&tab.location) {
                    tab.location = Location::Folder(dirs::home());
                    changed = true;
                }
                let before = tab.history.len() + tab.ahead.len();
                tab.history.retain(|location| !locked(location));
                tab.ahead.retain(|location| !locked(location));
                changed |= before != tab.history.len() + tab.ahead.len();
            }
            if changed { rust.undo_stack.clear(); }
        }
        if changed {
            self.as_mut().set_can_undo(false);
            self.as_mut().set_chosen(q("[]"));
            self.as_mut().set_items(q("[]"));
            self.as_mut().show();
        }
    }

    fn poll(mut self: Pin<&mut Self>) {
        self.as_mut().check_vaults();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let text = sidebar_json().to_string();
            let _ = thread.queue(move |mut model| {
                if model.sidebar.to_string() != text {
                    model.as_mut().set_sidebar(QString::from(text.as_str()));
                }
            });
        });
        if self.location() == Location::Network {
            self.network_page();
        }
    }

    fn open(self: Pin<&mut Self>, path: &QString) {
        let path = PathBuf::from(path.to_string());
        if let Err(error) = vaults::require_unlocked(&path) {
            self.say("Cannot open", &error);
            return;
        }
        if self.location() == Location::Trash {
            self.set_status(q(&tr("Restore it first to open it.")));
            return;
        }
        if path.is_dir() {
            self.move_to(Location::Folder(path));
            return;
        }
        if let Err(e) = desktop::open_file(&path) {
            self.say("Cannot open", &e);
        }
    }

    fn details(&self, paths: &QString) -> QString {
        let chosen = paths_of(paths);
        let location = self.location();
        let settings = Settings::load();
        let view = match &location {
            Location::Folder(path) if settings.files_remember_view => settings.files_view_for(path),
            _ => FilesFolderView::from_settings(&settings),
        };
        let note = |icon: &str, title: &str, text: &str| json!({ "kind": "note", "icon": icon, "name": title, "note": text });
        let folder = |path: &Path| {
            let remote = remote::is_remote(path);
            // The open folder was counted when it was read; another computer's folders are not
            // read here, on the UI thread, just to draw the ring.
            let (counts, counting) = match &self.folder_counts {
                Some((counted, counts)) if counted == path => (counts.clone(), false),
                // The open folder is still being read; it is counted then.
                _ if remote => (Vec::new(), *self.loading()),
                _ => (files::count_contents(path), false),
            };
            let total: usize = counts.iter().map(|c| c.1).sum();
            let rows: Vec<Value> = counts
                .iter()
                .map(|(c, n)| {
                    let (r, g, b) = c.color();
                    json!({ "label": tr(c.label()), "count": n, "colour": format!("#{r:02x}{g:02x}{b:02x}"),
                            "percent": (n * 100 + total / 2) / total.max(1) })
                })
                .collect();
            json!({ "kind": "folder", "item": item(path, None, remote, None, &view.date_style, &view.permissions_style, &settings, view.thumbnails), "name": files::file_name(path), "total": total,
                    "counts": rows, "counting": counting })
        };
        let value = match (chosen.as_slice(), &location) {
            ([], Location::Folder(path)) => folder(path),
            ([], _) => note("user-trash", &tr("Trash"), &counted(self.trashed.len())),
            ([one], Location::Trash) => {
                let gone = self.trashed.get(one);
                let text = gone.map(|t| {
                    let from = t.original.parent().map(|p| p.display().to_string()).unwrap_or_default();
                    format!("{} {from}\n{} {}", tr("Was in"), tr("Deleted"), t.deleted.replace('T', " "))
                });
                let name = gone.map_or_else(|| files::file_name(one), |t| files::file_name(&t.original));
                let size = fs::metadata(one).ok().filter(|m| m.is_file()).map(|m| run::size_text(m.len()));
                json!({ "kind": "file", "item": item(one, gone, false, None, &view.date_style, &view.permissions_style, &settings, view.thumbnails), "name": name,
                        "what": mime::describe(&mime::type_of(one)), "size": size.unwrap_or_default(),
                        "note": text.unwrap_or_default() })
            }
            ([one], _) if one.is_dir() => folder(one),
            ([one], _) => {
                let size = fs::metadata(one).map(|m| m.len()).unwrap_or(0);
                json!({ "kind": "file", "item": item(one, None, remote::is_remote(one), None, &view.date_style, &view.permissions_style, &settings, view.thumbnails), "name": files::file_name(one),
                        "what": mime::describe(&mime::type_of(one)), "size": run::size_text(size) })
            }
            (many, _) => {
                let size: u64 = many.iter().filter_map(|p| p.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
                note(
                    "edit-select-all",
                    &format!("{} {}", many.len(), tr("selected")),
                    &format!("{} {}", run::size_text(size), tr("of files")),
                )
            }
        };
        q(&value.to_string())
    }

    fn item_menu(&self, paths: &QString) -> QString {
        let paths = paths_of(paths);
        let Some(first) = paths.first().cloned() else { return q("[]") };
        let single = paths.len() == 1;
        let mut menu: Vec<Value> = Vec::new();
        let settings = Settings::load();

        if self.location() == Location::Trash {
            menu.push(entry("Restore", "edit-undo-symbolic", "restore"));
            if single {
                menu.push(entry("Copy original location", "edit-copy-symbolic", "copy_original"));
            }
            menu.push(separator());
            menu.push(self.delete_entry(&paths));
            menu.push(empty_trash_entry());
            return q(&Value::Array(menu).to_string());
        }

        if single {
            menu.push(entry("Open", "document-open-symbolic", "open"));
            if first.is_dir() {
                menu.push(entry("Open in new tab", "tab-new-symbolic", "open_tab"));
                if settings.files_service_terminal { menu.push(entry("Open terminal here", "utilities-terminal-symbolic", "terminal")); }
                menu.push(favorite_entry(&first));
            }
        }
        if !first.is_dir() {
            menu.push(entry("Open with…", "system-run-symbolic", "open_with"));
        }
        // Archives are ValkyrieOS's archive app's job; Yggdrasil alone leaves them out.
        let archives = run::on_path("valkyrie-archive");
        if settings.files_service_archives && archives && single && fileops::is_archive(&first) {
            menu.push(entry("Extract here", "package-x-generic-symbolic", "extract"));
        }
        if settings.files_service_archives && archives {
            menu.push(entry("Compress…", "package-x-generic-symbolic", "compress"));
        }
        menu.push(separator());
        menu.push(entry("Cut", "edit-cut-symbolic", "cut"));
        menu.push(entry("Copy", "edit-copy-symbolic", "copy"));
        if single && first.is_dir() {
            let mut paste = entry("Paste into folder", "edit-paste-symbolic", "paste_into");
            paste["enabled"] = json!(fileops::can_paste());
            menu.push(paste);
        }
        menu.push(entry("Duplicate", "edit-copy-symbolic", "duplicate"));
        if !paths.iter().any(|path| vaults::is_private_path(path)) {
            menu.push(entry("Move to vault…", "changes-prevent-symbolic", "move_to_vault"));
        }
        if single {
            let name = files::file_name(&first);
            menu.push(ask(entry("Rename…", "document-edit-symbolic", "rename"), "Rename", "", Some(&name), "Rename", false));
        }
        menu.push(separator());
        menu.push(entry("Copy path", "edit-copy-symbolic", "copy_path"));
        if settings.files_service_shortcut && single && self.folder() != Some(dirs::desktop()) {
            menu.push(entry("Shortcut on desktop", "user-desktop-symbolic", "shortcut"));
        }
        if settings.files_service_wallpaper && single && Category::of(&first) == Category::Image {
            menu.push(entry("Set as wallpaper", "preferences-desktop-wallpaper-symbolic", "wallpaper"));
        }
        menu.push(separator());
        menu.push(entry("Move to Trash", "user-trash-symbolic", "trash"));
        menu.push(self.delete_entry(&paths));
        if single {
            menu.push(separator());
            menu.push(entry("Properties", "document-properties-symbolic", "properties"));
        }
        if paths.iter().any(|path| vaults::is_private_path(path)) {
            menu.retain(|item| !matches!(item["action"].as_str(), Some("trash" | "favorite" | "wallpaper" | "shortcut" | "compress" | "extract")));
            for item in &mut menu {
                if item["action"] == "delete" { item["forceConfirm"] = json!(true); }
            }
        }
        q(&Value::Array(menu).to_string())
    }

    fn background_menu(&self) -> QString {
        let menu = match self.location() {
            Location::Trash => vec![entry("Refresh", "view-refresh-symbolic", "refresh"), separator(), empty_trash_entry()],
            Location::Network => vec![entry("Refresh", "view-refresh-symbolic", "refresh")],
            Location::Folder(_) => {
                let mut paste = entry("Paste", "edit-paste-symbolic", "paste");
                paste["enabled"] = json!(fileops::can_paste());
                vec![
                    ask(entry("New folder…", "folder-new-symbolic", "new_folder"), "New folder", "", Some(&tr("New folder")), "Create", false),
                    entry("Vaults…", "changes-prevent-symbolic", "vaults"),
                    ask(entry("New text file…", "document-new-symbolic", "new_file"), "New text file", "", Some(&tr("New file.txt")), "Create", false),
                    separator(),
                    paste,
                    entry("Select all", "edit-select-all-symbolic", "select_all"),
                    separator(),
                    entry(if self.show_hidden { "Hide hidden files" } else { "Show hidden files" }, "view-reveal-symbolic", "toggle_hidden"),
                    entry("Refresh", "view-refresh-symbolic", "refresh"),
                    separator(),
                    if Settings::load().files_service_terminal { entry("Open terminal here", "utilities-terminal-symbolic", "terminal_here") } else { Value::Null },
                    entry("Open in new tab", "tab-new-symbolic", "tab_here"),
                    entry("Properties", "document-properties-symbolic", "properties_here"),
                ].into_iter().filter(|entry| !entry.is_null()).collect()
            }
        };
        q(&Value::Array(menu).to_string())
    }

    fn place_menu(&self, kind: &QString, value: &QString) -> QString {
        let value = value.to_string();
        let menu = match kind.to_string().as_str() {
            "folder" => {
                let path = PathBuf::from(&value);
                let settings = Settings::load();
                let mut menu = vec![
                    entry("Open", "folder-open-symbolic", "open"),
                    entry("Open in new tab", "tab-new-symbolic", "open_tab"),
                    separator(),
                    favorite_entry(&path),
                    entry("Properties", "document-properties-symbolic", "properties"),
                ];
                if settings.files_service_terminal { menu.push(entry("Open terminal here", "utilities-terminal-symbolic", "terminal")); }
                let favorites = Settings::load().favorites;
                if let Some(index) = favorites.iter().position(|favorite| favorite == &path) {
                    menu.push(separator());
                    if index > 0 { menu.push(entry("Move favorite up", "go-up-symbolic", "favorite_up")); }
                    if index + 1 < favorites.len() { menu.push(entry("Move favorite down", "go-down-symbolic", "favorite_down")); }
                }
                menu
            }
            "drive" => vec![
                entry("Open", "folder-open-symbolic", "open"),
                entry("Open in new tab", "tab-new-symbolic", "open_tab"),
                separator(),
                entry("Eject", "media-eject-symbolic", "unplug"),
            ],
            // Files.qml asks for the passphrase itself (hidden) and calls `unlock`.
            "encrypted" => vec![
                entry("Unlock", "changes-allow-symbolic", "unlock"),
                separator(),
                entry("Eject", "media-eject-symbolic", "unplug"),
            ],
            "trash" => vec![entry("Open", "folder-open-symbolic", "go_trash"), separator(), empty_trash_entry()],
            "server" => {
                let connected = remote::connected().iter().any(|(a, _)| *a == value);
                let open = connected && value.starts_with("sftp://");
                let mut menu = vec![
                    entry(if connected { "Open" } else { "Connect" }, "network-server-symbolic", "connect"),
                    entry("Copy address", "edit-copy-symbolic", "copy_address"),
                ];
                if open {
                    menu.push(entry("Disconnect", "network-offline-symbolic", "disconnect"));
                }
                menu.push(separator());
                menu.push(json!({ "text": tr("Forget"), "icon": "edit-delete-symbolic", "action": "forget", "danger": true }));
                menu
            }
            _ => vec![entry("Open", "folder-open-symbolic", "go_network")],
        };
        q(&Value::Array(menu).to_string())
    }

    fn act(mut self: Pin<&mut Self>, action: &QString, paths: &QString, answer: &QString) -> QString {
        let paths = paths_of(paths);
        for path in &paths {
            if let Err(error) = vaults::require_unlocked(path) {
                self.as_mut().say("Vault is locked", &error);
                return q("{}");
            }
        }
        if matches!(action.to_string().as_str(), "trash" | "favorite" | "wallpaper" | "shortcut" | "quicklook" | "compress" | "extract")
            && paths.iter().any(|path| vaults::is_private_path(path)) {
            self.as_mut().say("Vault privacy", &tr("This action can save data outside the vault and is unavailable here. Open the file in an app, or move it out of the vault first."));
            return q("{}");
        }
        let answer = answer.to_string();
        let first = paths.first().cloned();
        let here = self.folder();
        let mut copy = None;
        match action.to_string().as_str() {
            "open" => {
                if let Some(path) = first {
                    self.as_mut().open(&q(&path.to_string_lossy()));
                }
            }
            "open_tab" => {
                if let Some(path) = first {
                    self.as_mut().new_tab(&q(&path.to_string_lossy()));
                }
            }
            "tab_here" => self.as_mut().new_tab(&q("")),
            "go_trash" => self.as_mut().go_trash(),
            "go_network" => self.as_mut().go_network(),
            "terminal" => {
                if let Some(path) = first {
                    terminal(&path);
                }
            }
            "terminal_here" => {
                if let Some(path) = here {
                    terminal(&path);
                }
            }
            "favorite" => {
                if let Some(path) = first {
                    toggle_favorite(&path);
                    self.as_mut().poll();
                }
            }
            "favorite_up" | "favorite_down" => {
                if let Some(path) = first {
                    let up = action.to_string() == "favorite_up";
                    update_file_settings(|settings| {
                        if let Some(index) = settings.favorites.iter().position(|favorite| favorite == &path) {
                            let other = if up { index.checked_sub(1) } else { (index + 1 < settings.favorites.len()).then_some(index + 1) };
                            if let Some(other) = other { settings.favorites.swap(index, other); }
                        }
                    });
                    self.as_mut().poll();
                }
            }
            "extract" => {
                if let Some(path) = first {
                    let _ = std::process::Command::new("valkyrie-archive").arg("--extract").arg(path).spawn();
                }
            }
            "compress" => {
                let _ = std::process::Command::new("valkyrie-archive").arg("--compress").args(&paths).spawn();
            }
            "cut" | "copy" if !paths.is_empty() && here.is_some() => {
                let cut = action.to_string() == "cut";
                fileops::set_clipboard(&paths, cut);
                let verb = if cut { tr("Cut") } else { tr("Copied") };
                self.as_mut().set_status(q(&format!("{verb} {}", counted(paths.len()))));
            }
            "paste" => {
                if let Some(target) = here.filter(|_| fileops::can_paste()) {
                    let (sources, cut) = fileops::clipboard();
                    self.as_mut().start_transfer(sources, target, !cut, cut, "Pasting…");
                }
            }
            // Dragged and dropped: answer is {"to": folder, "copy": bool}.
            "drop" if !paths.is_empty() => {
                let wanted: Value = serde_json::from_str(&answer).unwrap_or_default();
                let to = PathBuf::from(wanted["to"].as_str().unwrap_or_default());
                let copy = wanted["copy"].as_bool().unwrap_or(false);
                if to.is_dir() {
                    let doing = if copy { "Copying…" } else { "Moving…" };
                    self.as_mut().start_transfer(paths, to, copy, false, doing);
                }
            }
            "paste_into" => {
                if let Some(target) = first.filter(|_| fileops::can_paste()) {
                    let (sources, cut) = fileops::clipboard();
                    self.as_mut().start_transfer(sources, target, !cut, cut, "Pasting…");
                }
            }
            "duplicate" => {
                let parent = first.as_ref().and_then(|path| path.parent()).map(Path::to_path_buf);
                match parent {
                    // All in one folder (the usual case): one transfer with progress, Cancel and Undo.
                    Some(target) if paths.iter().all(|path| path.parent() == Some(target.as_path())) => {
                        self.as_mut().start_transfer(paths, target, true, false, "Copying…");
                    }
                    // From several folders (search results): each beside its own original.
                    _ => {
                        let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
                        for path in paths {
                            if let Some(parent) = path.parent().map(Path::to_path_buf) {
                                if let Some((_, group)) = groups.iter_mut().find(|(folder, _)| folder == &parent) {
                                    group.push(path);
                                } else {
                                    groups.push((parent, vec![path]));
                                }
                            }
                        }
                        for (target, sources) in groups {
                            self.as_mut().start_transfer(sources, target, true, false, "Copying…");
                        }
                    }
                }
            }
            "rename" => {
                if let Some(path) = first {
                    match fileops::rename(&path, answer.trim()) {
                        Ok(renamed) => {
                            self.as_mut().rust_mut().get_mut().remember_undo(UndoAction::Rename(vec![(path, renamed.clone())]));
                            self.as_mut().set_can_undo(true);
                            self.as_mut().chose(&[renamed]);
                        }
                        Err(e) => self.as_mut().say("Could not rename", &e),
                    }
                }
            }
            "new_folder" | "new_file" => {
                if let Some(parent) = here {
                    let made = if action.to_string() == "new_folder" {
                        fileops::new_folder(&parent, answer.trim())
                    } else {
                        fileops::new_file(&parent, answer.trim())
                    };
                    match made {
                        Ok(made) => {
                            self.as_mut().rust_mut().get_mut().remember_undo(UndoAction::Remove(vec![made.clone()]));
                            self.as_mut().set_can_undo(true);
                            self.as_mut().chose(&[made]);
                        }
                        Err(e) => self.as_mut().say("Could not create it", &e),
                    }
                }
            }
            "copy_path" => copy = Some(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")),
            "copy_original" => {
                copy = self.trashed_of(&paths).first().map(|t| t.original.display().to_string());
            }
            "shortcut" => {
                if let Some(path) = first {
                    let desktop = dirs::desktop();
                    let link = fileops::free_name(&desktop, &files::file_name(&path));
                    if let Err(e) = fs::create_dir_all(&desktop).and_then(|()| std::os::unix::fs::symlink(&path, link)) {
                        self.as_mut().say("Could not make a shortcut", &e.to_string());
                    }
                }
            }
            "wallpaper" => {
                if let Some(path) = first {
                    // The desktop showing, if it has a wallpaper of its own; otherwise every desktop.
                    let desktop = valkyrie_core::odin::workspaces().0;
                    config::update(|s| {
                        let which = valkyrie_core::wallpaper::own(s, desktop).map(|_| desktop);
                        valkyrie_core::wallpaper::set(s, which, &valkyrie_core::wallpaper::Source::Picture(path.clone()));
                    });
                }
            }
            "trash" if !paths.is_empty() && here.is_some() => {
                self.as_mut().start_trash(paths);
            }
            "delete" if !paths.is_empty() => {
                if self.location() == Location::Trash {
                    let items = self.trashed_of(&paths);
                    self.as_mut().work("Deleting…", move || {
                        items.iter().try_for_each(fileops::remove_from_trash).map(|()| Vec::new())
                    });
                } else {
                    self.as_mut().work("Deleting…", move || fileops::delete_forever(&paths).map(|()| Vec::new()));
                }
            }
            "restore" => {
                let items = self.trashed_of(&paths);
                if !items.is_empty() {
                    self.as_mut().start_restore(items);
                }
            }
            "empty_trash" => {
                if !fileops::trash_is_empty() {
                    valkyrie_core::sound::play("trash-empty");
                    self.as_mut().work("Emptying…", || fileops::empty_trash().map(|()| Vec::new()));
                }
            }
            "toggle_hidden" => {
                let hidden = !self.show_hidden;
                self.as_mut().set_preference(&q("show_hidden"), &q(if hidden { "true" } else { "false" }));
            }
            "refresh" => {
                self.as_mut().poll();
                self.as_mut().reload();
            }
            "quicklook" => {
                let words: Vec<&str> = paths.iter().filter_map(|p| p.to_str()).collect();
                if !words.is_empty() && run::on_path("valkyrie-quicklook") {
                    run::start("valkyrie-quicklook", &words);
                }
            }
            "unplug" => {
                let object = answer;
                let thread = self.qt_thread();
                self.as_mut().set_status(q(&tr("Making it safe to remove…")));
                std::thread::spawn(move || {
                    let result = udisks::unplug(&object);
                    let _ = thread.queue(move |mut model| {
                        match result {
                            Ok(()) => model.as_mut().set_status(q(&tr("It can be removed now."))),
                            Err(e) => model.as_mut().say("Could not remove the drive", &e),
                        }
                        // Out of a folder that is no longer there.
                        if model.folder().is_some_and(|f| !f.is_dir()) {
                            model.as_mut().move_to(Location::Folder(dirs::home()));
                        }
                        model.poll();
                    });
                });
            }
            "connect" => self.as_mut().connect(&q(&answer)),
            "copy_address" => copy = Some(answer),
            "forget" => {
                files::save_server(&answer, false);
                self.as_mut().poll();
            }
            "disconnect" => {
                // Out of the place first, or it would be busy.
                if self.folder().is_some_and(|f| remote::place_of(&f).is_some_and(|(a, _)| a == answer)) {
                    self.as_mut().move_to(Location::Network);
                }
                self.as_mut().rust_mut().get_mut().watcher = None;
                if let Err(e) = remote::disconnect(&answer) {
                    self.as_mut().say("Could not disconnect", &e);
                }
                self.as_mut().poll();
            }
            _ => {}
        }
        q(&json!({ "copy": copy }).to_string())
    }

    fn apps_for(&self, paths: &QString) -> QString {
        let Some(first) = paths_of(paths).into_iter().next() else { return q("[]") };
        let list: Vec<Value> = desktop::apps_for(&mime::type_of(&first))
            .into_iter()
            .chain(desktop::all().into_iter().filter(|a| !a.mime.is_empty()))
            .fold(Vec::<desktop::App>::new(), |mut seen, app| {
                if !seen.iter().any(|a| a.id == app.id) {
                    seen.push(app);
                }
                seen
            })
            .into_iter()
            .map(|a| json!({ "id": a.id, "name": a.name, "icon": a.icon }))
            .collect();
        q(&Value::Array(list).to_string())
    }

    fn open_with(mut self: Pin<&mut Self>, app: &QString, paths: &QString, always: bool) {
        let paths = paths_of(paths);
        for path in &paths {
            if let Err(error) = vaults::require_unlocked(path) {
                self.as_mut().say("Cannot open", &error);
                return;
            }
        }
        let Some(found) = desktop::find(&app.to_string()) else { return };
        desktop::open_with(&found, &paths);
        if let Some(first) = paths.first() {
            let kind = mime::type_of(first);
            valkyrie_core::recent::add(first, &kind);
            if always {
                if let Err(e) = valkyrie_core::mime_apps::set_default(&[&kind], &found.id) {
                    self.as_mut().say("Could not remember the choice", &e.to_string());
                }
            }
        }
    }

    fn properties(mut self: Pin<&mut Self>, path: &QString) -> QString {
        let text = path.to_string();
        let path = PathBuf::from(&text);
        let link = path.symlink_metadata().ok().filter(|m| m.file_type().is_symlink()).and_then(|_| fs::read_link(&path).ok());
        let meta = fs::metadata(&path).ok();
        let changed = meta.as_ref().and_then(|m| m.modified().ok()).map(date_text).unwrap_or_default();
        let thread = self.qt_thread();
        let counted_path = path.clone();
        self.as_mut().set_sized(q(""));
        std::thread::spawn(move || {
            let size = run::size_text(fileops::folder_size(&counted_path));
            let _ = thread.queue(move |mut model| model.as_mut().set_sized(q(&json!({ "path": text, "text": size }).to_string())));
        });
        let value = json!({
            "name": files::file_name(&path),
            "kind": mime::describe(&mime::type_of(&path)),
            "folder": path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
            "changed": changed,
            "link": link.map(|l| l.display().to_string()),
            "file": meta.as_ref().is_some_and(|m| m.is_file()),
            "runnable": meta.as_ref().is_some_and(|m| { use std::os::unix::fs::PermissionsExt; m.permissions().mode() & 0o111 != 0 }),
        });
        q(&value.to_string())
    }

    fn set_runnable(mut self: Pin<&mut Self>, path: &QString, on: bool) {
        use std::os::unix::fs::PermissionsExt;
        let path = PathBuf::from(path.to_string());
        let Ok(meta) = fs::metadata(&path) else { return };
        let mode = meta.permissions().mode();
        // Run permission only for those who may already read it.
        let mode = if on { mode | ((mode & 0o444) >> 2) } else { mode & !0o111 };
        if let Err(e) = fs::set_permissions(&path, fs::Permissions::from_mode(mode)) {
            self.as_mut().say("Could not change", &e.to_string());
        }
    }

    fn mount(mut self: Pin<&mut Self>, object: &QString) {
        let object = object.to_string();
        let thread = self.qt_thread();
        self.as_mut().set_status(q(&tr("Opening the drive…")));
        std::thread::spawn(move || {
            let result = udisks::mount(&object);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_status(q(""));
                match result {
                    Ok(path) => model.as_mut().move_to(Location::Folder(path)),
                    Err(e) => model.as_mut().say("Could not open the drive", &e),
                }
                model.poll();
            });
        });
    }

    fn unlock(mut self: Pin<&mut Self>, object: &QString, passphrase: &QString) {
        let object = object.to_string();
        let passphrase = passphrase.to_string();
        let thread = self.qt_thread();
        self.as_mut().set_status(q(&tr("Unlocking the drive…")));
        std::thread::spawn(move || {
            let result = udisks::unlock_and_mount(&object, &passphrase);
            drop(passphrase);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_status(q(""));
                match result {
                    Ok(path) => model.as_mut().move_to(Location::Folder(path)),
                    Err(error) => model.as_mut().say("Could not unlock the drive", &error),
                }
                model.poll();
            });
        });
    }

    fn connect(self: Pin<&mut Self>, address: &QString) {
        self.connect_to(address.to_string(), None);
    }

    fn connect_with(self: Pin<&mut Self>, address: &QString, password: &QString) {
        self.connect_to(address.to_string(), Some(password.to_string()));
    }

    fn trust(mut self: Pin<&mut Self>, address: &QString) {
        let address = address.to_string();
        let Some(keys) = self.as_mut().rust_mut().get_mut().unknown_keys.remove(&address) else { return };
        match remote::trust(&keys) {
            Ok(()) => self.connect_to(address, None),
            Err(e) => self.say("Could not remember this computer", &e),
        }
    }

    fn look_nearby(mut self: Pin<&mut Self>) {
        if self.looking {
            return;
        }
        self.as_mut().rust_mut().get_mut().looking = true;
        self.as_mut().network_page();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let found = remote::nearby();
            let _ = thread.queue(move |mut model| {
                {
                    let mut this = model.as_mut().rust_mut();
                    let this = this.as_mut().get_mut();
                    this.nearby = Some(found);
                    this.looking = false;
                }
                model.network_page();
            });
        });
    }

    fn tr(&self, text: &QString) -> QString {
        q(&tr(&text.to_string()))
    }
}

impl qobject::FilesModel {
    fn delete_entry(&self, paths: &[PathBuf]) -> Value {
        let what = match paths {
            [one] => {
                let name = self.trashed.get(one).map_or_else(|| files::file_name(one), |t| files::file_name(&t.original));
                format!("“{name}”")
            }
            many => counted(many.len()),
        };
        let question = format!("{} {what} {}", tr("Delete"), tr("for good? This cannot be undone."));
        ask(entry("Delete for good", "edit-delete-symbolic", "delete"), "Delete for good", &question, None, "Delete", true)
    }

    fn connect_to(mut self: Pin<&mut Self>, typed: String, password: Option<String>) {
        let Some(address) = files::server_address(&typed) else {
            self.say(
                "Not a server address",
                &tr("Use smb://, sftp://, ftp://, nfs://, dav:// or davs:// followed by the computer's name."),
            );
            return;
        };
        let old_cancel = self.as_mut().rust_mut().get_mut().connection_cancel.take();
        if let Some(cancel) = old_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        let generation = self.connection_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.as_mut().rust_mut().get_mut().connection_cancel = Some(cancel.clone());
        self.as_mut().set_connection_running(true);
        self.as_mut().set_status(q(&format!("{} {address}…", tr("Connecting to"))));
        let thread = self.qt_thread();
        let connection_generation = self.connection_generation.clone();
        std::thread::spawn(move || {
            let result = remote::mount_cancellable(&address, password.as_deref(), &cancel);
            let _ = thread.queue(move |mut model| {
                if connection_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                {
                    let mut rust = model.as_mut().rust_mut();
                    rust.as_mut().get_mut().connection_cancel = None;
                }
                model.as_mut().set_connection_running(false);
                model.as_mut().set_status(q(""));
                let ask = |kind: &str, title: &str, text: String| {
                    json!({ "kind": kind, "address": address, "title": tr(title), "text": text }).to_string()
                };
                match result {
                    Ok(path) => {
                        files::save_server(&address, true);
                        model.as_mut().poll();
                        model.as_mut().move_to(Location::Folder(path));
                    }
                    Err(remote::Problem::Unknown { fingerprints, keys }) => {
                        let text = tr("Files has not connected to this computer before. If you can, check that its key matches one of these (the person who looks after it can tell you). Trust it and connect?");
                        let mut question: Value = serde_json::from_str(&ask("trust", "A computer not seen before", text)).unwrap_or_default();
                        question["detail"] = json!(fingerprints.join("\n"));
                        let question = question.to_string();
                        model.as_mut().rust_mut().get_mut().unknown_keys.insert(address.clone(), keys);
                        model.as_mut().set_question(q(&question));
                    }
                    Err(remote::Problem::Password { wrong }) => {
                        let user = address.split_once("://").and_then(|(_, r)| r.split_once('@')).map(|(u, _)| u.to_string());
                        let who = match user {
                            Some(user) => format!("{} {user} {} {}", tr("Password for"), tr("on"), files::server_name(&address)),
                            None => format!("{} {}", tr("Password for"), files::server_name(&address)),
                        };
                        let text = if wrong { format!("{}\n\n{who}", tr("That password was not accepted.")) } else { who };
                        model.as_mut().set_question(q(&ask("password", "Password needed", text)));
                    }
                    Err(remote::Problem::Failed(e)) => model.as_mut().say("Could not connect", &format!("{address}\n\n{e}")),
                    Err(remote::Problem::Cancelled) => model.as_mut().set_status(q(&tr("Connection cancelled"))),
                }
            });
        });
    }

    /// Select these once the place has been read again.
    fn chose(mut self: Pin<&mut Self>, made: &[PathBuf]) {
        let chosen: Vec<String> = made.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.as_mut().set_chosen(q(&json!(chosen).to_string()));
        self.reload();
    }

    fn clear_thumbnail_cache(mut self: Pin<&mut Self>) {
        self.as_mut().set_status(q(&tr("Clearing thumbnail cache…")));
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result = valkyrie_core::thumbnails::clear_cache();
            let _ = thread.queue(move |mut model| match result {
                Ok(count) => {
                    model.as_mut().set_status(q(&format!("{} {count}", tr("Removed cached thumbnails:"))));
                    model.as_mut().reload();
                }
                Err(error) => model.as_mut().say("Could not clear thumbnail cache", &error.to_string()),
            });
        });
    }
}

fn empty_trash_entry() -> Value {
    ask(
        entry("Empty Trash", "user-trash-symbolic", "empty_trash"),
        "Empty Trash",
        &tr("Delete everything in the Trash for good? This cannot be undone."),
        None,
        "Empty Trash",
        true,
    )
}

/// Where Files starts: a folder, trash:, network:, a file:// address, or a file (its folder,
/// with the file selected).
fn start_place() -> (Location, Option<PathBuf>) {
    let Some(argument) = std::env::args().nth(1) else { return (Location::Folder(dirs::home()), None) };
    let argument = fileops::path_of_uri(&argument).map_or(argument, |p| p.to_string_lossy().into_owned());
    if let Some(location) = Location::from_argument(&argument) {
        return (location, None);
    }
    let path = PathBuf::from(&argument);
    match path.canonicalize() {
        Ok(file) if file.is_file() => match file.parent() {
            Some(parent) => (Location::Folder(parent.to_path_buf()), Some(file)),
            None => (Location::Folder(dirs::home()), None),
        },
        _ => (Location::Folder(dirs::home()), None),
    }
}

/// A place remembered from last time (restored tabs, the last folder), if it can be opened now.
/// Network folders are left out: checking one that has gone away can hang, and Files would open
/// frozen; folders that are gone (an unplugged drive) are left out by `from_argument`.
fn remembered_place(text: &str) -> Option<Location> {
    if vaults::is_private_path(Path::new(text)) { return None; }
    if text.starts_with('/') && remote::is_remote(Path::new(text)) {
        return None;
    }
    Location::from_argument(text)
}

impl cxx_qt::Initialize for qobject::FilesModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let settings = Settings::load();
        self.as_mut().set_show_hidden(settings.files_show_hidden);
        self.as_mut().set_files_sort(q(&settings.files_sort));
        self.as_mut().set_files_sort_reverse(settings.files_sort_reverse);
        self.as_mut().set_files_folders_first(settings.files_folders_first);
        self.as_mut().set_files_icon_size(settings.files_icon_size as i32);
        self.as_mut().set_files_thumbnails(settings.files_thumbnails);
        self.as_mut().set_files_sidebar_visible(settings.files_sidebar_visible);
        self.as_mut().set_files_sidebar_width(settings.files_sidebar_width as i32);
        self.as_mut().set_files_details_visible(settings.files_details_visible);
        self.as_mut().set_files_details_width(settings.files_details_width as i32);
        self.as_mut().set_files_new_tab_home(settings.files_new_tab_home);
        self.as_mut().set_files_single_click(settings.files_single_click);
        self.as_mut().set_files_view_mode(q(&settings.files_view_mode));
        self.as_mut().set_files_restore_tabs(settings.files_restore_tabs);
        self.as_mut().set_files_search_recursive(settings.files_search_recursive);
        self.as_mut().set_files_search_contents(settings.files_search_contents);
        self.as_mut().set_files_search_case_sensitive(settings.files_search_case_sensitive);
        self.as_mut().set_files_show_places(settings.files_show_places);
        self.as_mut().set_files_show_favorites(settings.files_show_favorites);
        self.as_mut().set_files_show_network(settings.files_show_network);
        self.as_mut().set_files_show_drives(settings.files_show_drives);
        self.as_mut().set_files_start_last_location(settings.files_start_last_location);
        self.as_mut().set_files_search_kind(q(&settings.files_search_kind));
        self.as_mut().set_files_search_date(q(&settings.files_search_date));
        self.as_mut().set_files_search_size(q(&settings.files_search_size));
        self.as_mut().set_files_show_tooltips(settings.files_show_tooltips);
        self.as_mut().set_files_confirm_trash(settings.files_confirm_trash);
        self.as_mut().set_files_confirm_delete(settings.files_confirm_delete);
        self.as_mut().set_files_confirm_empty_trash(settings.files_confirm_empty_trash);
        self.as_mut().set_files_service_terminal(settings.files_service_terminal);
        self.as_mut().set_files_service_shortcut(settings.files_service_shortcut);
        self.as_mut().set_files_service_wallpaper(settings.files_service_wallpaper);
        self.as_mut().set_files_service_archives(settings.files_service_archives);
        let (mut location, file) = start_place();
        let has_argument = std::env::args().nth(1).is_some();
        let session: Value = if settings.files_restore_tabs && !has_argument {
            fs::read_to_string(config::directory().join("files-session.json"))
                .ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
        } else { Value::Null };
        let locations: Vec<Location> = session["locations"].as_array().into_iter().flatten()
            .filter_map(Value::as_str).filter_map(remembered_place).collect();
        if locations.is_empty() && settings.files_start_last_location && !has_argument {
            if let Ok(text) = fs::read_to_string(config::directory().join("files-last-location.json")) {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if let Some(last) = value.as_str().and_then(remembered_place) { location = last; }
                }
            }
        }
        let tabs = if locations.is_empty() {
            vec![Tab { location, history: Vec::new(), ahead: Vec::new() }]
        } else {
            locations.into_iter().map(|location| Tab { location, history: Vec::new(), ahead: Vec::new() }).collect()
        };
        let restored_current = session["current"].as_i64().unwrap_or(0).clamp(0, tabs.len().saturating_sub(1) as i64) as i32;
        self.as_mut().rust_mut().get_mut().open_tabs = tabs;
        self.as_mut().set_current(restored_current);
        if let Some(file) = file {
            self.as_mut().set_chosen(q(&json!([file.to_string_lossy()]).to_string()));
        }
        self.as_mut().poll();
        self.as_mut().show();
        self.as_mut().clean_old_trash(settings.files_trash_retention_days);
    }

}

#[cfg(test)]
mod tests {

    #[test]
    fn thumbnails_are_made_newest_first_and_one_remote_at_a_time() {
        let queue = ThumbQueue::default();
        queue.ask("/a.mkv".into(), false);
        queue.ask("/net/b.mkv".into(), true);
        queue.ask("/net/c.mkv".into(), true);
        queue.ask("/a.mkv".into(), false); // asked again: now the newest
        assert_eq!(queue.next(), (PathBuf::from("/a.mkv"), false));
        assert_eq!(queue.next(), (PathBuf::from("/net/c.mkv"), true));
        // One remote is being made, so b waits; a local one may still go.
        queue.ask("/d.mkv".into(), false);
        assert_eq!(queue.next(), (PathBuf::from("/d.mkv"), false));
        queue.finished(Path::new("/net/c.mkv"), true, false);
        assert_eq!(queue.next(), (PathBuf::from("/net/b.mkv"), true));
        // What failed is not asked for again; the waiting list stays short.
        queue.ask("/net/c.mkv".into(), true);
        for n in 0..MOST_WAITING + 10 {
            queue.ask(PathBuf::from(format!("/{n}.mkv")), false);
        }
        let state = queue.state.lock().unwrap();
        assert_eq!(state.waiting.len(), MOST_WAITING);
        assert!(!state.waiting.iter().any(|(p, _)| p == Path::new("/net/c.mkv")));
        assert_eq!(state.waiting.last().unwrap().0, PathBuf::from(format!("/{}.mkv", MOST_WAITING + 9)));
    }

    #[test]
    fn drives_get_pictures_and_bar_colours() {
        assert_eq!(drive_picture_name(false), "valkyrie-drive-internal");
        assert_eq!(drive_picture_name(true), "valkyrie-drive-usb");
        assert!(["", "valkyrie-drive-usb"].contains(&drive_picture(true)));
        assert_eq!(fullness(0.10), "plenty");
        assert_eq!(fullness(0.80), "filling");
        assert_eq!(fullness(0.95), "full");
    }

    use super::*;

    #[test]
    fn crumbs_keep_the_last_steps() {
        let place = place_json(&Location::Folder(PathBuf::from("/a/b/c/d/e/f")), false, false);
        let names: Vec<&str> = place["crumbs"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["b", "c", "d", "e", "f"]);
        let root = place_json(&Location::Folder(PathBuf::from("/")), true, false);
        assert_eq!(root["crumbs"][0]["path"], "/");
        assert_eq!(root["back"], true);
    }

    #[test]
    fn tiles_say_what_things_are() {
        let root = std::env::temp_dir().join(format!("vk-qt-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("album")).unwrap();
        fs::write(root.join("album/one.png"), b"\x89PNG").unwrap();
        fs::write(root.join("notes.txt"), "x").unwrap();
        let reading = AtomicU64::new(1);
        let scanned = AtomicU64::new(0);
        let listing = read_place(&Location::Folder(root.clone()), false, "", false, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 1, &scanned);
        assert_eq!(listing.items.len(), 2);
        assert_eq!(listing.items[0]["name"], "album");
        assert_eq!(listing.items[0]["dir"], true);
        assert_eq!(listing.items[0]["minis"].as_array().unwrap().len(), 1);
        assert!(listing.items[0]["minis"][0]["thumb"].is_string());
        assert_eq!(listing.items[1]["kind"], "Document");
        assert!(listing.items[1]["thumb"].is_null());
        assert!(!listing.failed);
        let missing = read_place(&Location::Folder(root.join("gone")), false, "", false, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 1, &scanned);
        assert!(missing.failed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn subfolder_search_filters_by_type_and_stops_when_superseded() {
        let root = std::env::temp_dir().join(format!("vk-files-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("trip/day one")).unwrap();
        fs::write(root.join("trip/day one/beach.png"), b"\x89PNG").unwrap();
        fs::write(root.join("trip/beach notes.txt"), "x").unwrap();
        let place = Location::Folder(root.clone());
        let (reading, scanned) = (AtomicU64::new(7), AtomicU64::new(0));

        let all = read_place(&place, false, "beach", true, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 7, &scanned);
        assert_eq!(all.items.len(), 2);
        assert!(scanned.load(Ordering::Relaxed) >= 4);
        let images = read_place(&place, false, "beach", true, false, false, "images", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 7, &scanned);
        assert_eq!(images.items.len(), 1);
        assert_eq!(images.items[0]["name"], "beach.png");
        assert_eq!(images.items[0]["parent"], "day one");

        // A newer reading (another search, or Cancel) makes this one give up.
        let stale = read_place(&place, false, "beach", true, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 6, &scanned);
        assert!(stale.failed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn search_can_match_case_and_filter_file_size() {
        let root = std::env::temp_dir().join(format!("vk-files-search-filters-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Beach.txt"), "x").unwrap();
        fs::write(root.join("beach.txt"), "x").unwrap();
        fs::write(root.join("empty.txt"), b"").unwrap();
        let medium = fs::File::create(root.join("medium.bin")).unwrap();
        medium.set_len(2 * 1024 * 1024).unwrap();

        let place = Location::Folder(root.clone());
        let (reading, scanned) = (AtomicU64::new(2), AtomicU64::new(0));
        let insensitive = read_place(&place, false, "beach", false, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 2, &scanned);
        assert_eq!(insensitive.items.len(), 2);
        let sensitive = read_place(&place, false, "Beach", false, false, true, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 2, &scanned);
        assert_eq!(sensitive.items.len(), 1);
        assert_eq!(sensitive.items[0]["name"], "Beach.txt");

        let empty_only = read_place(&place, false, ".", false, false, false, "all", "any", "empty", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 2, &scanned);
        assert_eq!(empty_only.items.len(), 1);
        assert_eq!(empty_only.items[0]["name"], "empty.txt");
        let medium_only = read_place(&place, false, ".", false, false, false, "all", "any", "medium", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 2, &scanned);
        assert_eq!(medium_only.items.len(), 1);
        assert_eq!(medium_only.items[0]["name"], "medium.bin");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn content_search_finds_utf8_text_and_skips_binary_large_and_symlink_files() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("vk-files-content-{}", std::process::id()));
        let outside = root.with_extension("outside.txt");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&outside);
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("nested/guide.txt"), "The hidden KEYWORD is case-insensitive.").unwrap();
        fs::write(root.join("nested/binary.txt"), b"\0KEYWORD").unwrap();
        fs::write(root.join("nested/large.txt"), vec![b'x'; SEARCH_CONTENT_FILE_BYTES as usize + 1]).unwrap();
        fs::write(&outside, "KEYWORD outside the search root").unwrap();
        symlink(&outside, root.join("nested/linked.txt")).unwrap();

        let place = Location::Folder(root.clone());
        let (reading, scanned) = (AtomicU64::new(4), AtomicU64::new(0));
        let names = read_place(&place, false, "keyword", true, false, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 4, &scanned);
        assert!(names.items.is_empty());

        let contents = read_place(&place, false, "keyword", true, true, false, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 4, &scanned);
        assert_eq!(contents.items.len(), 1);
        assert_eq!(contents.items[0]["name"], "guide.txt");
        assert_eq!(contents.items[0]["content_match"], true);
        let wrong_case = read_place(&place, false, "keyword", true, true, true, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 4, &scanned);
        assert!(wrong_case.items.is_empty());
        let exact_case = read_place(&place, false, "KEYWORD", true, true, true, "all", "any", "any", "name", false, true, "long", "symbolic", &Settings::default(), true, &reading, 4, &scanned);
        assert_eq!(exact_case.items.len(), 1);
        assert_eq!(exact_case.items[0]["content_match"], true);
        assert!(matches!(content_probe(&root.join("nested/large.txt"), "keyword", false, SEARCH_CONTENT_TOTAL_BYTES), ContentProbe::Skip));
        assert!(matches!(content_probe(&root.join("nested/linked.txt"), "keyword", false, SEARCH_CONTENT_TOTAL_BYTES), ContentProbe::Skip));

        fs::remove_dir_all(root).unwrap();
        fs::remove_file(outside).unwrap();
    }

    #[test]
    fn menus_ask_before_what_cannot_be_undone() {
        let entry = empty_trash_entry();
        assert_eq!(entry["danger"], true);
        assert!(entry["ask"]["text"].as_str().unwrap().contains("cannot be undone"));
    }
}
