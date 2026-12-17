//! The desktop: the Trash can and what is in ~/Desktop (files, folders and app shortcuts), as
//! icons on the wallpaper. Clicking a folder shows a glance of what is inside; clicking anything
//! else opens it. Icons can be dragged to another place in the grid, onto a folder to move them
//! into it, or onto the Trash. Right-click for more.

use std::{
    cmp::Ordering,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    pin::Pin,
    time::{Duration, UNIX_EPOCH},
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde::Serialize;
use valkyrie_core::{
    desktop,
    desktop_layout::{self, TRASH},
    config, dirs, fileops, odin, wallpaper,
    i18n::tr,
    mime, run, sound,
    watch::{self, Watcher},
};

/// The size of one place in the grid, and the space around the grid.
pub const CELL_WIDTH: i32 = 104;
pub const CELL_HEIGHT: i32 = 100;
pub const MARGIN: i32 = 16;
const MOST_ICONS: usize = 120;
const MOST_IN_GLANCE: usize = 8;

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
        #[qproperty(QString, icons_json)]
        #[qproperty(QString, glance_json)]
        #[qproperty(QString, apps_json)]
        #[qproperty(QString, props_json)]
        #[qproperty(QString, error_text)]
        #[qproperty(bool, trash_empty)]
        #[qproperty(bool, can_paste)]
        type DesktopModel = super::DesktopRust;

        #[qinvokable]
        fn set_size(self: Pin<&mut DesktopModel>, width: i32, height: i32);

        #[qinvokable]
        fn refresh(self: Pin<&mut DesktopModel>);

        #[qinvokable]
        fn click_icon(self: Pin<&mut DesktopModel>, index: i32);

        #[qinvokable]
        fn open_item(self: &DesktopModel, path: &QString, folder: bool, launcher: bool);

        #[qinvokable]
        fn close_glance(self: Pin<&mut DesktopModel>);

        #[qinvokable]
        fn drop_icon(self: Pin<&mut DesktopModel>, index: i32, mid_x: f64, mid_y: f64);

        #[qinvokable]
        fn drop_icons(self: Pin<&mut DesktopModel>, paths_json: &QString, lead: &QString, mid_x: f64, mid_y: f64);

        #[qinvokable]
        fn item_action(self: Pin<&mut DesktopModel>, action: &QString, path: &QString, extra: &QString) -> QString;

        #[qinvokable]
        fn trash_action(self: Pin<&mut DesktopModel>, action: &QString);

        #[qinvokable]
        fn bg_action(self: Pin<&mut DesktopModel>, action: &QString, extra: &QString);

        #[qinvokable]
        fn wallpaper_state(self: &DesktopModel) -> QString;

        #[qinvokable]
        fn load_apps(self: Pin<&mut DesktopModel>);

        #[qinvokable]
        fn add_app(self: Pin<&mut DesktopModel>, id: &QString);

        #[qinvokable]
        fn load_properties(self: Pin<&mut DesktopModel>, path: &QString);

        #[qinvokable]
        fn set_runnable(self: Pin<&mut DesktopModel>, path: &QString, on: bool);

        #[qinvokable]
        fn clear_error(self: Pin<&mut DesktopModel>);
    }

    impl cxx_qt::Initialize for DesktopModel {}
    impl cxx_qt::Threading for DesktopModel {}
}

#[derive(Clone)]
struct Item {
    path: PathBuf,
    name: String,
    icon: String,
    folder: bool,
    launcher: bool,
}

#[derive(Clone, Serialize)]
struct IconEntry {
    key: String,
    name: String,
    icon: String,
    path: String,
    folder: bool,
    launcher: bool,
    col: i32,
    row: i32,
    x: i32,
    y: i32,
    is_trash: bool,
}

#[derive(Serialize)]
struct GlanceItem {
    name: String,
    icon: String,
    path: String,
    folder: bool,
    launcher: bool,
}

#[derive(Serialize)]
struct GlanceCard {
    visible: bool,
    title: String,
    icon: String,
    path: String,
    count_text: String,
    items: Vec<GlanceItem>,
    x: i32,
    y: i32,
}

#[derive(Serialize)]
struct AppRow {
    id: String,
    name: String,
    icon: String,
}

#[derive(Serialize)]
struct PropertiesInfo {
    path: String,
    name: String,
    kind: String,
    folder: String,
    size: String,
    changed: String,
    link: String,
    file: bool,
    runnable: bool,
}

pub struct DesktopRust {
    icons_json: QString,
    glance_json: QString,
    apps_json: QString,
    props_json: QString,
    error_text: QString,
    trash_empty: bool,
    can_paste: bool,
    size: (i32, i32),
    icons: Vec<IconEntry>,
    desktop_watch: Option<Watcher>,
    trash_watch: Option<Watcher>,
}

impl Default for DesktopRust {
    fn default() -> Self {
        Self {
            icons_json: QString::from("[]"),
            glance_json: QString::from(r#"{"visible":false,"title":"","icon":"","path":"","count_text":"","items":[],"x":0,"y":0}"#),
            apps_json: QString::from("[]"),
            props_json: QString::from("{}"),
            error_text: QString::default(),
            trash_empty: true,
            can_paste: false,
            size: (1280, 720),
            icons: Vec::new(),
            desktop_watch: None,
            trash_watch: None,
        }
    }
}

/// Folders first, then by name ignoring capitals.
fn order(a_folder: bool, a: &str, b_folder: bool, b: &str) -> Ordering {
    b_folder.cmp(&a_folder).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
}

fn grid_size(size: (i32, i32)) -> (i32, i32) {
    (((size.0 - MARGIN) / CELL_WIDTH).max(1), ((size.1 - MARGIN) / CELL_HEIGHT).max(1))
}

/// The top left corner of a place in the grid.
fn corner(cell: (i32, i32)) -> (f64, f64) {
    (f64::from(MARGIN + cell.0 * CELL_WIDTH), f64::from(MARGIN + cell.1 * CELL_HEIGHT))
}

/// The place in the grid that holds a point.
fn cell_at(x: f64, y: f64, size: (i32, i32)) -> (i32, i32) {
    let (columns, rows) = grid_size(size);
    let column = ((x - f64::from(MARGIN)) / f64::from(CELL_WIDTH)).floor() as i32;
    let row = ((y - f64::from(MARGIN)) / f64::from(CELL_HEIGHT)).floor() as i32;
    (column.clamp(0, columns - 1), row.clamp(0, rows - 1))
}

/// Where icons moved together by `shift` cells land: each keeps its place relative to the rest
/// where it can, or takes the nearest free place. `cells` are every icon's place; `moving` are
/// the indices that move.
fn shifted(cells: &[(i32, i32)], moving: &[usize], shift: (i32, i32), grid: (i32, i32)) -> Vec<(i32, i32)> {
    let mut taken: std::collections::HashSet<(i32, i32)> =
        cells.iter().enumerate().filter(|(i, _)| !moving.contains(i)).map(|(_, c)| *c).collect();
    let mut placed = Vec::with_capacity(moving.len());
    for &i in moving {
        let (column, row) = cells[i];
        let want = ((column + shift.0).clamp(0, grid.0 - 1), (row + shift.1).clamp(0, grid.1 - 1));
        let spot = (0..grid.0)
            .flat_map(|c| (0..grid.1).map(move |r| (c, r)))
            .filter(|place| !taken.contains(place))
            .min_by_key(|&(c, r)| ((c - want.0).pow(2) + (r - want.1).pow(2), c, r))
            .unwrap_or(cells[i]);
        taken.insert(spot);
        placed.push(spot);
    }
    placed
}

fn parse_desktop_file(path: &Path) -> Option<desktop::App> {
    let text = fs::read_to_string(path).ok()?;
    let id = path.file_stem()?.to_string_lossy().into_owned();
    let langs: Vec<String> = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .map(|l| {
            let l = l.split(['.', '@']).next().unwrap_or("");
            let mut out = Vec::new();
            if !l.is_empty() && l != "C" && l != "POSIX" {
                out.push(l.to_string());
                if let Some((short, _)) = l.split_once('_') {
                    out.push(short.to_string());
                }
            }
            out
        })
        .unwrap_or_default();
    let desktops: Vec<String> =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(String::from).collect();
    desktop::parse(&id, &text, &langs, &desktops).map(|a| desktop::App { file: path.to_path_buf(), ..a })
}

fn list(folder: &Path) -> Vec<Item> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut items: Vec<Item> = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if file_name.starts_with('.') {
                return None;
            }
            let path = entry.path();
            let is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
            let mut item = Item {
                name: file_name,
                icon: if is_dir { "folder".into() } else { mime::icon(&mime::type_of(&path)) },
                folder: is_dir,
                launcher: false,
                path,
            };
            if item.path.extension().is_some_and(|e| e == "desktop") {
                if let Some(app) = parse_desktop_file(&item.path) {
                    item.name = app.name;
                    if !app.icon.is_empty() {
                        item.icon = app.icon;
                    }
                    item.launcher = true;
                }
            }
            Some(item)
        })
        .collect();
    items.sort_by(|a, b| order(a.folder, &a.name, b.folder, &b.name));
    items
}

fn open_path(path: &Path, folder: bool, launcher: bool) {
    if launcher {
        if let Some(app) = parse_desktop_file(path) {
            desktop::launch(&app);
        }
        return;
    }
    if folder {
        run::start("valkyrie-files", &[&path.to_string_lossy()]);
        return;
    }
    let kind = mime::type_of(path);
    if let Some(app) = desktop::opener_for(&kind) {
        desktop::open_with(&app, &[path.to_path_buf()]);
    } else {
        run::start("xdg-open", &[&path.to_string_lossy()]);
    }
}

fn open_trash() {
    run::start("valkyrie-files", &["trash:"]);
}

fn terminal(folder: &Path) {
    run::start("valkyrie-terminal", &["--cwd", &folder.to_string_lossy()]);
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1000.0 && unit + 1 < UNITS.len() {
        size /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

fn format_time(secs: u64) -> String {
    let secs = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return String::new();
    }
    let mut buf = [0u8; 64];
    let fmt = b"%Y-%m-%d %H:%M\0";
    let len = unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), fmt.as_ptr().cast(), &tm) };
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

fn directory_size(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 50_000 {
                return total;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

impl cxx_qt::Initialize for qobject::DesktopModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let folder = dirs::desktop();
        let _ = fs::create_dir_all(&folder);
        let trash = fileops::home_trash().join("files");
        let _ = fs::create_dir_all(&trash);

        let qt_a = self.qt_thread();
        let desktop_watch = watch::watch(&folder, Duration::from_millis(150), move || {
            let _ = qt_a.queue(|model| model.refresh());
        });
        let qt_b = self.qt_thread();
        let trash_watch = watch::watch(&trash, Duration::from_millis(150), move || {
            let _ = qt_b.queue(|model| model.refresh());
        });
        {
            let mut rust = self.as_mut().rust_mut();
            rust.desktop_watch = desktop_watch;
            rust.trash_watch = trash_watch;
        }
        self.refresh();
    }
}

impl qobject::DesktopModel {
    fn rebuild(mut self: Pin<&mut Self>) {
        let size = self.as_ref().rust().size;
        let empty = fileops::trash_is_empty();
        let can_paste = fileops::can_paste();

        let mut items = list(&dirs::desktop());
        items.truncate(MOST_ICONS);
        let mut keys = vec![TRASH.to_string()];
        keys.extend(items.iter().map(|i| {
            i.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        }));
        let (columns, rows) = grid_size(size);
        let cells = desktop_layout::arrange(&keys, &desktop_layout::load(), columns, rows);

        let trash_icon = if empty { "org.valkyrieos.Trash" } else { "org.valkyrieos.Trash-full" };
        let (tx, ty) = corner(cells[0]);
        let mut entries = vec![IconEntry {
            key: keys[0].clone(),
            name: tr("Trash"),
            icon: trash_icon.into(),
            path: String::new(),
            folder: false,
            launcher: false,
            col: cells[0].0,
            row: cells[0].1,
            x: tx as i32,
            y: ty as i32,
            is_trash: true,
        }];
        for (i, item) in items.into_iter().enumerate() {
            let cell = cells[i + 1];
            let (ix, iy) = corner(cell);
            entries.push(IconEntry {
                key: keys[i + 1].clone(),
                name: item.name,
                icon: item.icon,
                path: item.path.to_string_lossy().into_owned(),
                folder: item.folder,
                launcher: item.launcher,
                col: cell.0,
                row: cell.1,
                x: ix as i32,
                y: iy as i32,
                is_trash: false,
            });
        }
        let json = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into());
        self.as_mut().rust_mut().icons = entries;
        self.as_mut().set_trash_empty(empty);
        self.as_mut().set_can_paste(can_paste);
        self.as_mut().set_icons_json(QString::from(&json));
    }

    fn spawn_job(self: Pin<&mut Self>, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let result = job();
            let _ = qt.queue(move |mut model| {
                if let Err(err) = result {
                    sound::play("dialog-error");
                    model.as_mut().set_error_text(QString::from(&err));
                }
                model.refresh();
            });
        });
    }

    pub fn set_size(mut self: Pin<&mut Self>, width: i32, height: i32) {
        let next = (width.max(CELL_WIDTH + MARGIN), height.max(CELL_HEIGHT + MARGIN));
        if self.as_ref().rust().size != next {
            self.as_mut().rust_mut().size = next;
            self.as_mut().close_glance();
            self.rebuild();
        }
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        self.as_mut().close_glance();
        self.rebuild();
    }

    pub fn click_icon(self: Pin<&mut Self>, index: i32) {
        let Some(entry) = self.as_ref().rust().icons.get(index as usize).cloned() else {
            return;
        };
        if entry.is_trash {
            self.close_glance();
            open_trash();
            return;
        }
        if entry.folder {
            let folder_path = PathBuf::from(&entry.path);
            let inside = list(&folder_path);
            let count_text = match inside.len() {
                1 => tr("1 item inside"),
                n => tr("{n} items inside").replace("{n}", &n.to_string()),
            };
            let items: Vec<GlanceItem> = inside
                .into_iter()
                .take(MOST_IN_GLANCE)
                .map(|it| GlanceItem {
                    name: it.name,
                    icon: it.icon,
                    path: it.path.to_string_lossy().into_owned(),
                    folder: it.folder,
                    launcher: it.launcher,
                })
                .collect();
            let (width, height) = self.as_ref().rust().size;
            let (cx, cy) = corner((entry.col, entry.row));
            let wide = 300.0;
            let beside = cx + f64::from(CELL_WIDTH) + 8.0;
            let x = if beside + wide > f64::from(width) { (cx - wide - 8.0).max(8.0) } else { beside };
            let est_tall = 128.0 + (items.len() as f64) * 34.0;
            let y = cy.min(f64::from(height) - est_tall - f64::from(MARGIN)).max(f64::from(MARGIN));
            let card = GlanceCard {
                visible: true,
                title: entry.name,
                icon: entry.icon,
                path: entry.path,
                count_text,
                items,
                x: x as i32,
                y: y as i32,
            };
            let json = serde_json::to_string(&card).unwrap_or_else(|_| r#"{"visible":false}"#.into());
            self.set_glance_json(QString::from(&json));
        } else {
            self.close_glance();
            open_path(Path::new(&entry.path), false, entry.launcher);
        }
    }

    pub fn open_item(&self, path: &QString, folder: bool, launcher: bool) {
        let p = path.to_string();
        if !p.is_empty() {
            open_path(Path::new(&p), folder, launcher);
        }
    }

    pub fn close_glance(self: Pin<&mut Self>) {
        self.set_glance_json(QString::from(
            r#"{"visible":false,"title":"","icon":"","path":"","count_text":"","items":[],"x":0,"y":0}"#,
        ));
    }

    pub fn drop_icon(mut self: Pin<&mut Self>, index: i32, mid_x: f64, mid_y: f64) {
        let icons = self.as_ref().rust().icons.clone();
        let size = self.as_ref().rust().size;
        let Some(icon) = icons.get(index as usize).cloned() else {
            return;
        };
        let target = cell_at(mid_x, mid_y, size);
        let there = icons
            .iter()
            .enumerate()
            .find(|(at, other)| *at != index as usize && (other.col, other.row) == target);

        if !icon.is_trash {
            let path = PathBuf::from(&icon.path);
            if let Some((_, other)) = there {
                if other.is_trash {
                    self.as_mut().spawn_job(move || fileops::trash(&[path]));
                    self.rebuild();
                    return;
                }
                if other.folder {
                    let folder = PathBuf::from(&other.path);
                    self.as_mut().spawn_job(move || fileops::transfer_all(&[path], &folder, true).map(drop));
                    self.rebuild();
                    return;
                }
            }
        }

        let mut places = desktop_layout::load();
        for other in &icons {
            places.insert(other.key.clone(), (other.col, other.row));
        }
        if let Some((_, other)) = there {
            places.insert(other.key.clone(), (icon.col, icon.row));
        }
        places.insert(icon.key, target);
        desktop_layout::save(&places);
        self.rebuild();
    }

    /// Several selected icons dragged together, `lead` being the one under the pointer. Dropped on
    /// the Trash or a folder that is not among them, they all go there; otherwise they move.
    pub fn drop_icons(mut self: Pin<&mut Self>, paths_json: &QString, lead: &QString, mid_x: f64, mid_y: f64) {
        let paths: Vec<String> = serde_json::from_str(&paths_json.to_string()).unwrap_or_default();
        let lead = lead.to_string();
        let icons = self.as_ref().rust().icons.clone();
        let size = self.as_ref().rust().size;
        let moving: Vec<usize> =
            icons.iter().enumerate().filter(|(_, i)| !i.is_trash && paths.contains(&i.path)).map(|(n, _)| n).collect();
        let Some(&lead_at) = moving.iter().find(|&&n| icons[n].path == lead) else { return };
        let target = cell_at(mid_x, mid_y, size);
        let there = icons.iter().enumerate().find(|(n, other)| !moving.contains(n) && (other.col, other.row) == target);
        if let Some((_, other)) = there {
            let files: Vec<PathBuf> = moving.iter().map(|&n| PathBuf::from(&icons[n].path)).collect();
            if other.is_trash {
                self.as_mut().spawn_job(move || fileops::trash(&files));
                self.rebuild();
                return;
            }
            if other.folder {
                let folder = PathBuf::from(&other.path);
                self.as_mut().spawn_job(move || fileops::transfer_all(&files, &folder, true).map(drop));
                self.rebuild();
                return;
            }
        }
        let cells: Vec<(i32, i32)> = icons.iter().map(|i| (i.col, i.row)).collect();
        let shift = (target.0 - icons[lead_at].col, target.1 - icons[lead_at].row);
        let placed = shifted(&cells, &moving, shift, grid_size(size));
        let mut places = desktop_layout::load();
        for other in &icons {
            places.insert(other.key.clone(), (other.col, other.row));
        }
        for (&n, spot) in moving.iter().zip(placed) {
            places.insert(icons[n].key.clone(), spot);
        }
        desktop_layout::save(&places);
        self.rebuild();
    }

    pub fn item_action(self: Pin<&mut Self>, action: &QString, path: &QString, extra: &QString) -> QString {
        let act = action.to_string();
        let p_str = path.to_string();
        let p = PathBuf::from(&p_str);
        let arg = extra.to_string();
        match act.as_str() {
            "open" => {
                if let Some(icon) = self.as_ref().rust().icons.iter().find(|i| i.path == p_str) {
                    open_path(&p, icon.folder, icon.launcher);
                }
            }
            "terminal" => terminal(&p),
            "paste" => self.spawn_job(move || fileops::paste(&p).map(drop)),
            "cut" => {
                fileops::set_clipboard(&[p], true);
                self.set_can_paste(fileops::can_paste());
            }
            "copy" => {
                fileops::set_clipboard(&[p], false);
                self.set_can_paste(fileops::can_paste());
            }
            "duplicate" => self.spawn_job(move || fileops::duplicate(&p).map(drop)),
            "rename" => {
                let old = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let new_name = arg.trim().to_string();
                if !new_name.is_empty() && new_name != old {
                    self.spawn_job(move || {
                        fileops::rename(&p, &new_name)?;
                        desktop_layout::renamed(&old, &new_name);
                        Ok(())
                    });
                }
            }
            "copy_path" => return QString::from(&p_str),
            "trash" => self.spawn_job(move || fileops::trash(&[p])),
            "delete_forever" => self.spawn_job(move || fileops::delete_forever(&[p])),
            _ => {}
        }
        QString::default()
    }

    pub fn trash_action(self: Pin<&mut Self>, action: &QString) {
        match action.to_string().as_str() {
            "open" => open_trash(),
            "empty" => {
                sound::play("trash-empty");
                self.spawn_job(fileops::empty_trash);
            }
            _ => {}
        }
    }

    pub fn wallpaper_state(&self) -> QString {
        let settings = config::Settings::load();
        let source = wallpaper::for_desktop(&settings, odin::workspaces().0);
        QString::from(match source {
            wallpaper::Source::Slideshow(slides) if slides.paused() => "slides-paused",
            wallpaper::Source::Slideshow(_) => "slides",
            s if s.animated() && settings.wallpaper_options.paused => "live-paused",
            s if s.animated() => "live",
            _ => "",
        })
    }

    pub fn bg_action(self: Pin<&mut Self>, action: &QString, extra: &QString) {
        let arg = extra.to_string();
        match action.to_string().as_str() {
            "new_folder" => {
                let name = arg.trim().to_string();
                if !name.is_empty() {
                    self.spawn_job(move || fileops::new_folder(&dirs::desktop(), &name).map(drop));
                }
            }
            "new_file" => {
                let name = arg.trim().to_string();
                if !name.is_empty() {
                    self.spawn_job(move || fileops::new_file(&dirs::desktop(), &name).map(drop));
                }
            }
            "paste" => self.spawn_job(|| fileops::paste(&dirs::desktop()).map(drop)),
            "tidy" => {
                desktop_layout::save(&Default::default());
                self.rebuild();
            }
            "open_folder" => run::start("valkyrie-files", &[&dirs::desktop().to_string_lossy()]),
            "terminal" => terminal(&dirs::desktop()),
            "wallpaper" => run::start("valkyrie-settings", &["wallpaper"]),
            "wallpaper-next" | "wallpaper-previous" | "wallpaper-pause" | "wallpaper-retry" => {
                let desktop = odin::workspaces().0;
                let action = action.to_string();
                config::update(|settings| {
                    let scope = wallpaper::own(settings, desktop).map(|_| desktop);
                    match wallpaper::for_desktop(settings, desktop) {
                        wallpaper::Source::Slideshow(mut slides) => {
                            match action.as_str() {
                                "wallpaper-next" => slides.step(1),
                                "wallpaper-previous" => slides.step(-1),
                                "wallpaper-pause" => slides.toggle_pause(),
                                _ => return,
                            }
                            wallpaper::set(settings, scope, &wallpaper::Source::Slideshow(slides));
                        }
                        s if s.animated() => {
                            let options = &mut settings.wallpaper_options;
                            if action == "wallpaper-pause" {
                                options.paused = !options.paused;
                            } else if action == "wallpaper-retry" {
                                options.retry = options.retry.wrapping_add(1);
                            }
                        }
                        _ => {}
                    }
                });
            }
            "display" => run::start("valkyrie-settings", &["display"]),
            "settings" => run::start("valkyrie-settings", &[]),
            _ => {}
        }
    }

    pub fn load_apps(self: Pin<&mut Self>) {
        let list: Vec<AppRow> = desktop::all()
            .into_iter()
            .map(|a| AppRow { id: a.id, name: a.name, icon: a.icon })
            .collect();
        let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        self.set_apps_json(QString::from(&json));
    }

    pub fn add_app(self: Pin<&mut Self>, id: &QString) {
        if let Some(app) = desktop::find(&id.to_string()) {
            let _ = desktop::add_to_desktop(&app);
            self.refresh();
        }
    }

    pub fn load_properties(mut self: Pin<&mut Self>, path: &QString) {
        let p_str = path.to_string();
        let p = PathBuf::from(&p_str);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p_str.clone());
        let folder = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let kind = mime::describe(&mime::type_of(&p));
        let link = fs::read_link(&p).map(|t| t.display().to_string()).unwrap_or_default();
        let meta = fs::metadata(&p).ok();
        let file = meta.as_ref().is_some_and(|m| m.is_file());
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let runnable = meta.as_ref().is_some_and(|m| file && (m.permissions().mode() & 0o111 != 0));
        let changed = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| format_time(d.as_secs()))
            .unwrap_or_default();
        let size = if is_dir {
            tr("Counting…")
        } else {
            meta.as_ref().map(|m| format_size(m.len())).unwrap_or_default()
        };
        let info = PropertiesInfo {
            path: p_str.clone(),
            name,
            kind,
            folder,
            size,
            changed,
            link,
            file,
            runnable,
        };
        let json = serde_json::to_string(&info).unwrap_or_else(|_| "{}".into());
        self.as_mut().set_props_json(QString::from(&json));

        if is_dir {
            let qt = self.qt_thread();
            std::thread::spawn(move || {
                let bytes = directory_size(&p);
                let text = format_size(bytes);
                let _ = qt.queue(move |model| {
                    if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&model.props_json().to_string()) {
                        if v.get("path").and_then(|x| x.as_str()) == Some(p_str.as_str()) {
                            v["size"] = serde_json::Value::String(text);
                            model.set_props_json(QString::from(&v.to_string()));
                        }
                    }
                });
            });
        }
    }

    pub fn set_runnable(self: Pin<&mut Self>, path: &QString, on: bool) {
        let p = PathBuf::from(path.to_string());
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if meta.file_type().is_symlink() {
                return;
            }
            let mut perms = meta.permissions();
            let mode = perms.mode();
            let next = if on { mode | ((mode & 0o444) >> 2) } else { mode & !0o111 };
            perms.set_mode(next);
            let _ = fs::set_permissions(&p, perms);
        }
    }

    pub fn clear_error(self: Pin<&mut Self>) {
        self.set_error_text(QString::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_find_their_place_in_the_grid() {
        let screen = (1280, 720);
        assert_eq!(grid_size(screen), (12, 7));
        assert_eq!(cell_at(0.0, 0.0, screen), (0, 0));
        let (x, y) = corner((3, 2));
        assert_eq!(cell_at(x + 50.0, y + 50.0, screen), (3, 2));
        assert_eq!(cell_at(5000.0, 5000.0, screen), (11, 6));
    }

    #[test]
    fn icons_dragged_together_keep_their_shape() {
        // Trash at (0,0); two picked icons at (0,1) and (0,2); another at (2,1).
        let cells = [(0, 0), (0, 1), (0, 2), (2, 1)];
        // One column right: both move, the one in front is not disturbed.
        assert_eq!(shifted(&cells, &[1, 2], (1, 0), (12, 7)), vec![(1, 1), (1, 2)]);
        // Two right lands the first on the other icon: it takes the nearest free place instead.
        let placed = shifted(&cells, &[1, 2], (2, 0), (12, 7));
        assert_eq!(placed[1], (2, 2));
        assert_ne!(placed[0], (2, 1));
        assert_eq!(placed[0], (1, 1));
        // Off the edge of the screen: kept on it, and never on top of each other.
        let placed = shifted(&cells, &[1, 2], (-5, 9), (12, 7));
        assert_eq!(placed.len(), 2);
        assert_ne!(placed[0], placed[1]);
        assert!(placed.iter().all(|&(c, r)| (0..12).contains(&c) && (0..7).contains(&r)));
        assert!(!placed.contains(&(0, 0)));
    }

    #[test]
    fn folders_come_first() {
        assert_eq!(order(true, "zeta", false, "alpha"), Ordering::Less);
        assert_eq!(order(false, "Beta", false, "alpha"), Ordering::Greater);
    }
}
