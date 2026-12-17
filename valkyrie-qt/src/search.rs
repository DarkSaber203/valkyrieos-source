//! `SearchModel`: Quick Search (Super+K) behind `Search.qml`.
//! Searches installed apps, open windows, Settings pages, files (off the main thread), recent
//! files, calculator expressions, unit/currency conversions, `>` commands, web addresses and
//! DuckDuckGo fallback.

use std::{
    collections::{HashMap, VecDeque},
    io::Write,
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::json;
use valkyrie_core::{convert, desktop, dirs, fileops, i18n::tr, mime, mime_apps, odin, once, run};

// Use the same pages and search words as Settings, including its subpages.
pub use crate::settings::PAGES as SETTINGS;

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    All,
    Apps,
    Actions,
    Files,
    Windows,
    Settings,
    Type,
}

fn split_query(text: &str) -> (Scope, &str) {
    let Some((prefix, value)) = text.split_once(':') else { return (Scope::All, text) };
    let scope = match prefix.to_ascii_lowercase().as_str() {
        "app" => Scope::Apps,
        "action" => Scope::Actions,
        "file" => Scope::Files,
        "window" => Scope::Windows,
        "settings" => Scope::Settings,
        "type" => Scope::Type,
        _ => return (Scope::All, text),
    };
    (scope, value.trim())
}

pub fn score(query: &str, text: &str) -> u32 {
    let (query, text) = (query.to_lowercase(), text.to_lowercase());
    if query.is_empty() || text.is_empty() {
        return 0;
    }
    if text == query {
        return 100;
    }
    if text.starts_with(&query) {
        return 80;
    }
    if text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&query)) {
        return 60;
    }
    if text.contains(&query) {
        return 40;
    }
    if query.chars().count() >= 2 && !query.contains(' ') && text.starts_with(query.chars().next().unwrap_or(' ')) {
        let mut letters = text.chars();
        if query.chars().all(|q| letters.any(|c| c == q)) {
            return 10;
        }
    }
    0
}

// ---- Small calculator

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        if self.text.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.eat(b'+') {
                value += self.product()?;
            } else if self.eat(b'-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.eat(b'*') || self.eat(b'x') {
                value *= self.power()?;
            } else if self.eat(b'/') {
                value /= self.power()?;
            } else if self.eat(b'%') {
                value %= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.eat(b'^') {
            Some(base.powf(self.power()?))
        } else {
            Some(base)
        }
    }

    fn unary(&mut self) -> Option<f64> {
        if self.eat(b'-') {
            return Some(-self.unary()?);
        }
        if self.eat(b'(') {
            let value = self.sum()?;
            return self.eat(b')').then_some(value);
        }
        self.skip();
        let start = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            self.at += 1;
        }
        std::str::from_utf8(&self.text[start..self.at]).ok()?.parse().ok()
    }
}

pub fn calculate(text: &str) -> Option<String> {
    if !text.contains(['+', '-', '*', '/', '%', '^', 'x', '(']) || !text.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut parser = Parser { text: text.as_bytes(), at: 0 };
    let value = parser.sum()?;
    parser.skip();
    if parser.at != text.len() || !value.is_finite() {
        return None;
    }
    let rounded = (value * 1e9).round() / 1e9;
    Some(if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    })
}

#[derive(Clone)]
pub enum Action {
    App(desktop::App),
    Shortcut(desktop::App, String),
    Window { workspace: u32, id: u32 },
    Setting(&'static str),
    File(PathBuf),
    Copy(String),
    Run(String),
    RunInTerminal(String),
    Web(String),
    Nothing,
}

pub fn command_of(query: &str) -> Option<&str> {
    let rest = query.strip_prefix('>')?.trim();
    (!rest.is_empty()).then_some(rest)
}

pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn web_url(query: &str) -> String {
    format!("https://duckduckgo.com/?q={}", encode(query))
}

pub fn address_of(query: &str) -> Option<String> {
    if query.contains(char::is_whitespace) {
        return None;
    }
    let lower = query.to_lowercase();
    if (lower.starts_with("https://") || lower.starts_with("http://")) && query.len() > 8 {
        Some(query.to_string())
    } else if lower.starts_with("www.") && query[4..].contains('.') {
        Some(format!("https://{query}"))
    } else {
        None
    }
}

pub struct Hit {
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub kind: &'static str,
    pub action: Action,
}

pub fn conversion_hit(query: &str, rates: &HashMap<String, f64>, rates_failed: bool) -> Option<Hit> {
    let hit = |answer: String, asked: String, action: Action, detail: String| Hit {
        title: answer,
        detail: if asked.is_empty() { detail } else { format!("{asked} · {detail}") },
        icon: "accessories-calculator-symbolic".into(),
        kind: "Conversion",
        action,
    };
    if let Some(request) = convert::parse_request(query, convert::is_unit) {
        let (answer, asked) = convert::convert_units(&request)?;
        return Some(hit(format!("= {answer}"), asked, Action::Copy(answer), tr("Press Enter to copy")));
    }
    let request = convert::parse_request(query, convert::is_currency)?;
    if let Some((answer, asked)) = convert::convert_currency(&request, rates) {
        return Some(hit(format!("= {answer}"), asked, Action::Copy(answer), tr("Press Enter to copy")));
    }
    let note = if rates_failed {
        tr("Exchange rates are not available right now")
    } else {
        tr("Getting exchange rates…")
    };
    Some(hit("…".into(), String::new(), Action::Nothing, note))
}

pub fn parse_recent(xml: &str) -> Vec<(String, String)> {
    fn attribute(tag: &str, name: &str) -> Option<String> {
        let key = format!(" {name}=\"");
        let start = tag.find(&key)? + key.len();
        let value = &tag[start..start + tag[start..].find('"')?];
        Some(
            value
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&"),
        )
    }
    let mut found: Vec<(String, String)> = xml
        .split("<bookmark ")
        .skip(1)
        .filter_map(|chunk| {
            let tag = format!(" {}", &chunk[..chunk.find('>')?]);
            Some((attribute(&tag, "href")?, attribute(&tag, "modified").unwrap_or_default()))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found
}

fn recent_files() -> Vec<PathBuf> {
    let Ok(xml) = std::fs::read_to_string(dirs::data().join("recently-used.xbel")) else { return Vec::new() };
    let mut files: Vec<PathBuf> = Vec::new();
    for (uri, _) in parse_recent(&xml) {
        let Some(path) = fileops::path_of_uri(&uri) else { continue };
        if path.exists() && !files.contains(&path) {
            files.push(path);
        }
        if files.len() == 6 {
            break;
        }
    }
    files
}

fn action_hits(query: &str, entries: &[desktop::App], scoped: bool) -> Vec<Hit> {
    let mut found = Vec::new();
    for app in entries {
        for action in &app.actions {
            let title = tr(&action.name);
            let direct = score(query, &title).max(score(query, &action.name));
            let together = format!("{} {} {}", app.name, app.id, title).to_lowercase();
            let terms = query.split_whitespace().count();
            let combined = (scoped || terms > 1)
                && query.split_whitespace().all(|word| together.contains(&word.to_lowercase()));
            if direct < 40 && !combined {
                continue;
            }
            found.push((direct, app, action, title));
        }
    }
    found.sort_by_key(|(rank, _, _, _)| std::cmp::Reverse(*rank));
    found.into_iter().take(if scoped { 100 } else { 4 }).map(|(_, app, action, title)| Hit {
        title,
        detail: app.name.clone(),
        icon: if action.icon.is_empty() { app.icon.clone() } else { action.icon.clone() },
        kind: "App actions",
        action: Action::Shortcut(app.clone(), action.id.clone()),
    }).collect()
}

fn type_hits(query: &str, entries: &[desktop::App]) -> Vec<Hit> {
    let lower = query.to_lowercase();
    let extension = lower.trim_start_matches("*.").trim_start_matches('.');
    let mime_type = if mime_apps::valid_mime(&lower) {
        lower.as_str()
    } else if !extension.is_empty() && extension.len() <= 32
        && extension.bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
    {
        let Some(mime) = mime::type_of_name(&format!("document.{extension}")) else { return Vec::new() };
        mime
    } else {
        return Vec::new();
    };
    let family = mime::family(mime_type);
    let mut found: Vec<_> = entries.iter().filter_map(|app| {
        family.iter().position(|m| app.mime.contains(m)).map(|score| (score, app))
    }).collect();
    found.sort_by_key(|(score, _)| *score);
    found.into_iter().take(40).map(|(_, app)| Hit {
        title: app.name.clone(),
        detail: format!("{} {mime_type}", tr("Opens")),
        icon: app.icon.clone(),
        kind: "File type",
        action: Action::App(app.clone()),
    }).collect()
}

fn window_hits(query: &str, apps: &[desktop::App], scoped: bool) -> Vec<Hit> {
    let (_, windows) = odin::workspaces();
    let mut open: Vec<_> = windows.into_iter().filter_map(|w| {
        let app = desktop::find_in(apps, &w.app_id);
        let best = score(query, &w.title).max(score(query, &w.app_id))
            .max(app.map_or(0, |a| score(query, &a.name)));
        (best > 0 || query.is_empty()).then(|| {
            let icon = app.map(|a| a.icon.clone()).filter(|i| !i.is_empty()).unwrap_or_else(|| "window-symbolic".into());
            let place = if w.workspace == 0 { tr("Minimized") } else { format!("{} {}", tr("Workspace"), w.workspace) };
            (best, Hit {
                title: if w.title.is_empty() { w.app_id } else { w.title },
                detail: place,
                icon,
                kind: "Windows",
                action: Action::Window { workspace: w.workspace, id: w.id },
            })
        })
    }).collect();
    open.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    open.into_iter().take(if scoped { 100 } else { 4 }).map(|(_, h)| h).collect()
}

fn settings_hits(query: &str, scoped: bool) -> Vec<Hit> {
    let mut pages: Vec<_> = SETTINGS.iter().filter_map(|page| {
        if page.id == "battery" && !valkyrie_core::battery::present() {
            return None;
        }
        let title = tr(page.name);
        let words = format!("{} {} {} {}", title, page.name, page.id, page.words).to_lowercase();
        let described = score(query, page.words);
        let best = score(query, &title).max(score(query, page.name)).max(score(query, page.id))
            .max(if described >= 40 { described / 2 } else { 0 });
        let combined = query.split_whitespace().all(|w| words.contains(&w.to_lowercase()));
        (best > 0 || combined).then(|| (best, Hit {
            title,
            detail: tr("Settings"),
            icon: page.icon.into(),
            kind: "Settings",
            action: Action::Setting(page.id),
        }))
    }).collect();
    pages.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    pages.into_iter().take(if scoped { SETTINGS.len() } else { 4 }).map(|(_, h)| h).collect()
}

fn gather(
    scope: Scope,
    query: &str,
    entries: &[desktop::App],
    all_apps: &[desktop::App],
    rates: &HashMap<String, f64>,
    rates_failed: bool,
) -> Vec<Hit> {
    match scope {
        Scope::Type => return type_hits(query, entries),
        Scope::Actions => return action_hits(query, entries, true),
        Scope::Windows => return window_hits(query, all_apps, true),
        Scope::Settings => return settings_hits(query, true),
        Scope::Files => return Vec::new(),
        _ => {}
    }
    let mut hits = Vec::new();
    if scope == Scope::All && query.starts_with('>') {
        if let Some(command) = command_of(query) {
            hits.push(Hit {
                title: format!("{}: {command}", tr("Run")),
                detail: tr("In the background"),
                icon: "utilities-terminal-symbolic".into(),
                kind: "Command",
                action: Action::Run(command.to_string()),
            });
            hits.push(Hit {
                title: format!("{}: {command}", tr("Run in terminal")),
                detail: tr("Shows the output and waits"),
                icon: "utilities-terminal-symbolic".into(),
                kind: "Command",
                action: Action::RunInTerminal(command.to_string()),
            });
        }
        return hits;
    }
    if scope == Scope::All {
        if let Some(address) = address_of(query) {
            hits.push(Hit {
                title: format!("{} {address}", tr("Open")),
                detail: tr("In your web browser"),
                icon: "web-browser-symbolic".into(),
                kind: "Web",
                action: Action::Web(address),
            });
        }
        if let Some(answer) = calculate(query) {
            hits.push(Hit {
                title: format!("= {answer}"),
                detail: tr("Press Enter to copy"),
                icon: "accessories-calculator-symbolic".into(),
                kind: "Calculator",
                action: Action::Copy(answer),
            });
        }

        hits.extend(conversion_hit(query, rates, rates_failed));
    }

    let mut found: Vec<(u32, Hit)> = entries
        .iter()
        .filter_map(|app| {
            let words = format!("{} {}", app.comment, app.keywords.join(" "));
            let described = score(query, &words);
            let best = score(query, &app.name).max(if described >= 40 { described / 2 } else { 0 });
            (best > 0 || query.is_empty()).then(|| {
                let icon = if app.icon.is_empty() { "application-x-executable".into() } else { app.icon.clone() };
                (
                    best,
                    Hit {
                        title: app.name.clone(),
                        detail: app.comment.clone(),
                        icon,
                        kind: "Applications",
                        action: Action::App(app.clone()),
                    },
                )
            })
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.title.to_lowercase().cmp(&b.1.title.to_lowercase())));
    hits.extend(found.into_iter().take(if scope == Scope::Apps { 100 } else { 6 }).map(|(_, h)| h));
    if scope == Scope::All {
        hits.extend(settings_hits(query, false));
        hits.extend(window_hits(query, all_apps, false));
        if query.chars().count() >= 3 {
            hits.extend(action_hits(query, entries, false));
        }
        if query.starts_with('.') || query.starts_with("*.") {
            hits.extend(type_hits(query, entries).into_iter().take(4));
        }
    }
    hits
}

pub fn find_files(query: &str) -> Vec<PathBuf> {
    scan_files(query, 6, || false)
}

/// Walk breadth first so shallow matches arrive first. Do not start a subprocess
/// per edit, follow directory symlinks, or descend into a network mount.
fn scan_files(query: &str, limit: usize, cancelled: impl Fn() -> bool) -> Vec<PathBuf> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let home = dirs::home();
    if words.is_empty() || home.parent().is_none() {
        return Vec::new();
    }
    let remote = valkyrie_core::remote::network_roots();
    let mut pending = VecDeque::from([(home, 1_u8)]);
    let mut files = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    'scan: while let Some((dir, depth)) = pending.pop_front() {
        if cancelled() || std::time::Instant::now() >= deadline {
            break;
        }
        if remote.iter().any(|p| dir.starts_with(p)) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if cancelled() || std::time::Instant::now() >= deadline {
                break 'scan;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') || matches!(name, "target" | "node_modules") {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if !kind.is_file() && !kind.is_dir() && !kind.is_symlink() {
                continue;
            }
            if kind.is_dir() && depth < 6 && pending.len() < 16_384 {
                pending.push_back((entry.path(), depth + 1));
            }
            let lower = name.to_lowercase();
            if words.iter().all(|w| lower.contains(w)) {
                files.push(entry.path());
                if files.len() >= limit {
                    break 'scan;
                }
            }
        }
    }
    files.sort_by_cached_key(|p| (p.components().count(), p.clone()));
    files
}

fn file_hit(path: PathBuf) -> Hit {
    let home = dirs::home();
    let shown = path
        .parent()
        .map(|p| p.strip_prefix(&home).map_or_else(|_| p.display().to_string(), |r| format!("~/{}", r.display())))
        .unwrap_or_default();
    let icon = if path.is_dir() {
        "folder-symbolic".to_string()
    } else {
        path.file_name().and_then(|n| n.to_str()).and_then(mime::type_of_name).map(mime::icon)
            .unwrap_or_else(|| "text-x-generic-symbolic".into())
    };
    Hit {
        title: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        detail: shown,
        icon,
        kind: "Files",
        action: Action::File(path),
    }
}

fn recent_hit(path: PathBuf) -> Hit {
    Hit { kind: "Recent", ..file_hit(path) }
}

fn web_hit(query: &str) -> Hit {
    Hit {
        title: format!("{} “{query}”", tr("Search the web for")),
        detail: "DuckDuckGo".into(),
        icon: "web-browser-symbolic".into(),
        kind: "Web",
        action: Action::Web(web_url(query)),
    }
}

fn execute(action: &Action) {
    match action {
        Action::App(app) => desktop::launch(app),
        Action::Shortcut(app, id) => desktop::launch_action(app, id),
        Action::Window { workspace, id } => {
            if *workspace > 0 {
                odin::go_to_workspace(*workspace);
            }
            odin::focus_window(*id);
        }
        Action::Setting(id) => run::start("valkyrie-settings", &[id]),
        Action::File(path) => {
            let _ = desktop::open_file(path);
        }
        Action::Run(command) => run::start("sh", &["-c", command]),
        Action::RunInTerminal(command) => {
            let script = format!("{command}\necho\nread -r -p 'Press Enter to close ' _");
            run::start("valkyrie-terminal", &["--", "bash", "-c", &script]);
        }
        Action::Web(url) => run::start("xdg-open", &[url]),
        Action::Nothing => {}
        Action::Copy(text) => {
            if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
                if let Some(mut input) = child.stdin.take() {
                    let _ = input.write_all(text.as_bytes());
                }
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
        }
    }
}

fn q(text: &str) -> QString {
    QString::from(text)
}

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
        /// JSON list of hits: [{title, detail, icon, group}].
        #[qproperty(QString, hits)]
        #[qproperty(bool, searching)]
        #[qproperty(bool, closing)]
        type SearchModel = super::SearchRust;

        #[qinvokable]
        fn query(self: Pin<&mut SearchModel>, text: &QString);

        /// Run the hit at `index`. Returns true when the window should close.
        #[qinvokable]
        fn open(self: &SearchModel, index: i32) -> bool;
    }

    impl cxx_qt::Threading for SearchModel {}
    impl cxx_qt::Initialize for SearchModel {}
}

pub struct SearchRust {
    hits: QString,
    searching: bool,
    closing: bool,
    current_query: String,
    items: Vec<Hit>,
    entries: Vec<desktop::App>,
    all_apps: Vec<desktop::App>,
    rates: HashMap<String, f64>,
    rates_old: bool,
    rates_failed: bool,
    fetching: bool,
    generation: Arc<AtomicU64>,
}

impl Default for SearchRust {
    fn default() -> Self {
        Self {
            hits: QString::default(),
            searching: false,
            closing: false,
            current_query: String::new(),
            items: Vec::new(),
            entries: Vec::new(),
            all_apps: Vec::new(),
            rates: HashMap::new(),
            rates_old: true,
            rates_failed: false,
            fetching: false,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl cxx_qt::Initialize for qobject::SearchModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let all_apps = desktop::everything();
        let entries: Vec<desktop::App> = all_apps.iter().filter(|a| a.shown).cloned().collect();
        let (rates, rates_old) = convert::cached_rates();
        {
            let state = self.as_mut().rust_mut().get_mut();
            state.all_apps = all_apps;
            state.entries = entries;
            state.rates = rates;
            state.rates_old = rates_old;
        }
        let thread = self.qt_thread();
        once::close_when_run_again("search", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
        self.query(&q(""));
    }
}

impl qobject::SearchModel {
    fn publish(mut self: Pin<&mut Self>) {
        let mut last = "";
        let list: Vec<_> = self
            .items
            .iter()
            .map(|h| {
                let group = if h.kind != last {
                    last = h.kind;
                    tr(h.kind)
                } else {
                    String::new()
                };
                json!({
                    "title": h.title,
                    "detail": h.detail,
                    "icon": h.icon,
                    "group": group,
                    "file": match &h.action { Action::File(path) => Some(path), _ => None },
                    "app": match &h.action {
                        Action::App(app) => Some(json!({"id": app.id, "actions": app.actions})),
                        _ => None,
                    },
                })
            })
            .collect();
        self.as_mut().set_hits(q(&serde_json::to_string(&list).unwrap_or_default()));
    }

    fn fetch_rates(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().fetching = true;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let ok = convert::fetch_rates();
            let fresh = ok.then(|| convert::cached_rates().0);
            let _ = thread.queue(move |mut model| {
                let current_query = {
                    let state = model.as_mut().rust_mut().get_mut();
                    state.fetching = false;
                    state.rates_failed = !ok;
                    if let Some(rates) = fresh {
                        state.rates = rates;
                        state.rates_old = false;
                    }
                    state.current_query.clone()
                };
                model.query(&q(&current_query));
            });
        });
    }

    fn query(mut self: Pin<&mut Self>, text: &QString) {
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let input = text.to_string().trim().to_string();
        let (scope, query) = split_query(&input);
        self.as_mut().rust_mut().get_mut().current_query = input.clone();
        let all = scope == Scope::All;
        let recent = query.is_empty() && (all || scope == Scope::Files);
        let money = all && convert::parse_request(query, convert::is_currency).is_some();
        let should_fetch = money && self.rates_old && !self.fetching && !self.rates_failed;
        let mut items = if recent {
            Vec::new()
        } else {
            gather(scope, query, &self.entries, &self.all_apps, &self.rates, self.rates_failed)
        };
        if all && !recent && !query.starts_with('>') {
            items.push(web_hit(query));
        }
        self.as_mut().rust_mut().get_mut().items = items;
        self.as_mut().publish();

        if should_fetch {
            self.as_mut().fetch_rates();
        }
        let scan = scope == Scope::Files || (all && !query.starts_with('>') && query.chars().count() >= 2);
        self.as_mut().set_searching(recent || scan);
        if !recent && !scan {
            return;
        }

        let generation = self.generation.clone();
        let thread = self.qt_thread();
        let query = query.to_string();
        std::thread::spawn(move || {
            let stale = || generation.load(Ordering::Relaxed) != gen;
            let results: Vec<Hit> = if recent {
                recent_files().into_iter().map(recent_hit).collect()
            } else {
                std::thread::sleep(std::time::Duration::from_millis(180));
                if stale() {
                    return;
                }
                let limit = if scope == Scope::Files { 40 } else { 6 };
                scan_files(&query, limit, stale).into_iter().take_while(|_| !stale()).map(file_hit).collect()
            };
            if stale() {
                return;
            }
            let _ = thread.queue(move |mut model| {
                if generation.load(Ordering::Relaxed) != gen {
                    return;
                }
                model.as_mut().set_searching(false);
                if !results.is_empty() {
                    let items = &mut model.as_mut().rust_mut().get_mut().items;
                    // Leave the web fallback last. Scoped searches have no fallback.
                    let insert = if all && !recent { items.len().saturating_sub(1) } else { items.len() };
                    items.splice(insert..insert, results);
                    model.publish();
                }
            });
        });
    }

    fn open(&self, index: i32) -> bool {
        let Some(hit) = self.items.get(index as usize) else {
            return false;
        };
        if matches!(hit.action, Action::Nothing) {
            return false;
        }
        execute(&hit.action);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_matches_score_higher() {
        assert!(score("fire", "Firefox") > score("fox", "Firefox"));
        assert!(score("fox", "Firefox") > score("ff", "Firefox"));
        assert!(score("web", "Visual Web Browser") > score("browser", "Webbrowser"));
        assert_eq!(score("zzz", "Firefox"), 0);
        assert_eq!(score("", "Firefox"), 0);
        assert_eq!(score("firefox", "Firefox"), 100);
        assert_eq!(score("ff", "Firefox"), 10);
        assert_eq!(score("a b", "xaxbx"), 0);
        assert_eq!(score("set", "Mouse & Touchpad"), 0);
        assert_eq!(score("mt", "Mouse & Touchpad"), 10);
    }

    #[test]
    fn sums_are_worked_out() {
        assert_eq!(calculate("2+3*4").as_deref(), Some("14"));
        assert_eq!(calculate("(2+3)*4").as_deref(), Some("20"));
        assert_eq!(calculate("10/4").as_deref(), Some("2.5"));
        assert_eq!(calculate("2^10").as_deref(), Some("1024"));
        assert_eq!(calculate("-3 + 5").as_deref(), Some("2"));
        assert_eq!(calculate("7 % 4").as_deref(), Some("3"));
        assert_eq!(calculate("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(calculate("3 x 4").as_deref(), Some("12"));
    }

    #[test]
    fn words_and_bad_sums_are_not_sums() {
        for text in ["firefox", "42", "", "2+", "(1+2", "1/0", "5 5", "abc+1", "x"] {
            assert_eq!(calculate(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_greater_than_sign_means_a_command() {
        assert_eq!(command_of(">  ls -l "), Some("ls -l"));
        assert_eq!(command_of(">"), None);
        assert_eq!(command_of(">   "), None);
        assert_eq!(command_of("ls"), None);
    }

    #[test]
    fn web_searches_are_encoded() {
        assert_eq!(web_url("rust & gtk 4"), "https://duckduckgo.com/?q=rust+%26+gtk+4");
        assert_eq!(encode("café"), "caf%C3%A9");
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
    }

    #[test]
    fn addresses_are_told_from_words() {
        assert_eq!(address_of("https://example.org/a?b=1").as_deref(), Some("https://example.org/a?b=1"));
        assert_eq!(address_of("www.example.org").as_deref(), Some("https://www.example.org"));
        for text in ["https://", "www.", "www", "example.org", "firefox", "open https://x.org", "main.rs"] {
            assert_eq!(address_of(text), None, "{text:?}");
        }
    }

    #[test]
    fn conversions_become_results() {
        let rates = convert::parse_rates(r#"{"rates":{"USD":1.25,"JPY":160.0}}"#);
        let units = conversion_hit("5 km in miles", &rates, false).unwrap();
        assert_eq!(units.title, "= 3.10686 mi");
        assert!(matches!(&units.action, Action::Copy(t) if t == "3.10686 mi"));
        let money = conversion_hit("125 usd to jpy", &rates, false).unwrap();
        assert_eq!(money.title, "= 16,000.00 JPY");
        let waiting = conversion_hit("5 usd in eur", &HashMap::new(), false).unwrap();
        assert!(matches!(waiting.action, Action::Nothing));
        assert!(conversion_hit("firefox", &rates, false).is_none());
        assert!(conversion_hit("5 km in kg", &rates, false).is_none());
    }

    #[test]
    fn recent_files_come_newest_first() {
        let xml = r#"<?xml version="1.0"?>
<xbel version="1.0">
  <bookmark href="file:///home/a/old%20one.txt" added="2026-01-01T10:00:00Z" modified="2026-01-02T10:00:00Z" visited="2026-01-02T10:00:00Z">
    <info/>
  </bookmark>
  <bookmark href="file:///home/a/new&amp;best.txt" added="2026-03-01T10:00:00Z" modified="2026-03-05T10:00:00Z" visited="2026-03-05T10:00:00Z"/>
  <bookmark href="file:///home/a/middle.txt" modified="2026-02-01T10:00:00Z"/>
</xbel>"#;
        let found: Vec<String> = parse_recent(xml).into_iter().map(|(uri, _)| uri).collect();
        assert_eq!(found, ["file:///home/a/new&best.txt", "file:///home/a/middle.txt", "file:///home/a/old%20one.txt"]);
        assert_eq!(fileops::path_of_uri(&found[2]).unwrap(), PathBuf::from("/home/a/old one.txt"));
        assert!(parse_recent("").is_empty());
        assert!(parse_recent("<xbel></xbel>").is_empty());
    }

    #[test]
    fn every_settings_page_is_listed() {
        let ids: Vec<&str> = SETTINGS.iter().map(|s| s.id).collect();
        for id in ["appearance", "accessibility", "keyboard", "users", "storage", "about"] {
            assert!(ids.contains(&id), "{id}");
        }
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
    }

    #[test]
    fn finds_files_by_all_the_words() {
        let home = std::env::temp_dir().join(format!("search-test-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Docs")).unwrap();
        for name in ["Docs/Tax Return 2025.pdf", "Docs/tax notes.txt", "Docs/.hidden tax"] {
            std::fs::write(home.join(name), b"").unwrap();
        }
        std::env::set_var("HOME", &home);
        let found = find_files("tax return");
        let names: Vec<_> = found.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Tax Return 2025.pdf"]);
        assert_eq!(find_files("tax").len(), 2);
        let _ = std::fs::remove_dir_all(home);
    }
}
