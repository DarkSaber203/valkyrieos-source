//! `StoreModel`: the Store's pages (picks, sections, search, My Apps, updates), the app page,
//! and the work of installing, removing and updating. Repository packages go through
//! `pkexec valkyrie-store-helper` (polkit asks for the password); Flathub apps are installed for
//! the person alone; AUR packages, only when the person has turned the AUR on, are built with yay.
//! Everything slow happens on other threads; the pages get JSON.

use std::{
    io::{BufRead, BufReader},
    pin::Pin,
    process::{Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::{json, Value};
use valkyrie_core::{
    config::Settings,
    desktop,
    i18n::tr,
    run,
    store::{self, Installed, Listing, Source, Update},
};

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
        /// The page: JSON {view, title, hero, items: [cards]}.
        #[qproperty(QString, listings)]
        /// The app page: JSON, or empty when none is open.
        #[qproperty(QString, detail)]
        /// JSON [{key, name, old, new, source}].
        #[qproperty(QString, updates)]
        #[qproperty(i32, update_count)]
        /// The catalogue is being read.
        #[qproperty(bool, loading)]
        /// Updates are being looked for.
        #[qproperty(bool, checking)]
        /// What is being done or waits its turn: JSON {key: "install" | "remove" | "update"}.
        #[qproperty(QString, working)]
        /// Per-item transaction status: JSON {key: {action, phase, percent}}.
        #[qproperty(QString, progress)]
        /// The last line the running job printed.
        #[qproperty(QString, job_line)]
        /// The result of the last job, or an error, for a moment.
        #[qproperty(QString, message)]
        #[qproperty(bool, aur)]
        #[qproperty(bool, flathub)]
        /// This is the live system: no updates, and installs last until it is turned off.
        #[qproperty(bool, live)]
        /// The page asked for on the command line: "updates" or empty.
        #[qproperty(QString, start_page)]
        /// The sidebar's sections: JSON [{id, name, icon}].
        #[qproperty(QString, sections)]
        type StoreModel = super::StoreRust;

        /// Show "picks", "mine" or a section's id.
        #[qinvokable]
        fn show(self: Pin<&mut StoreModel>, view: &QString);
        #[qinvokable]
        fn search(self: Pin<&mut StoreModel>, query: &QString);
        /// Open an app's page ("repo:gimp"); an empty key closes it.
        #[qinvokable]
        fn open(self: Pin<&mut StoreModel>, key: &QString);
        #[qinvokable]
        fn install(self: Pin<&mut StoreModel>, key: &QString);
        #[qinvokable]
        fn remove(self: Pin<&mut StoreModel>, key: &QString);
        #[qinvokable]
        fn launch(self: &StoreModel, key: &QString);
        #[qinvokable]
        fn check_updates(self: Pin<&mut StoreModel>);
        #[qinvokable]
        fn update_all(self: Pin<&mut StoreModel>);
        /// Turn the AUR on (after the warning was accepted) or off.
        #[qinvokable]
        fn set_aur_enabled(self: Pin<&mut StoreModel>, on: bool);
        #[qinvokable]
        fn enable_flathub(self: Pin<&mut StoreModel>);
        /// Open a web page or the AUR's page for a package.
        #[qinvokable]
        fn open_link(self: &StoreModel, link: &QString);
    }

    impl cxx_qt::Threading for StoreModel {}
    impl cxx_qt::Initialize for StoreModel {}
}

use qobject::StoreModel;

/// The administrator part; the polkit action names this exact path.
const HELPER: &str = "/usr/bin/valkyrie-store-helper";
const FLATHUB_REPO: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Everything the threads share.
#[derive(Default)]
struct Data {
    catalogue: Vec<Listing>,
    installed: Installed,
    /// Search results from outside the catalogue: other repository packages and the AUR.
    extra: Vec<Listing>,
    view: String,
    query: String,
    detail: String,
    updates: Vec<Update>,
    aur: bool,
    /// Counts searches, so a slow answer to an old one is dropped.
    round: u64,
    /// Jobs queued or running: key and action.
    working: Vec<(String, String)>,
    progress: std::collections::HashMap<String, JobProgress>,
}

#[derive(Clone, Default)]
struct JobProgress { action: String, phase: String, percent: Option<u8> }

/// A piece of work: commands run one after another, stopping at the first that fails.
struct Job {
    key: String,
    action: String,
    /// Shown until the job prints something: "Installing GIMP…".
    title: String,
    /// "GIMP was installed." / "GIMP could not be installed".
    done: String,
    failed: String,
    steps: Vec<Vec<String>>,
    /// Read the catalogue again afterwards (after Flathub was set up).
    reload: bool,
    /// Say nothing when it worked (a refresh nobody asked for).
    quiet: bool,
}

pub struct StoreRust {
    listings: QString,
    detail: QString,
    updates: QString,
    update_count: i32,
    loading: bool,
    checking: bool,
    working: QString,
    progress: QString,
    job_line: QString,
    message: QString,
    aur: bool,
    flathub: bool,
    live: bool,
    start_page: QString,
    sections: QString,
    data: Arc<Mutex<Data>>,
    jobs: Option<mpsc::Sender<Job>>,
}

impl Default for StoreRust {
    fn default() -> Self {
        StoreRust {
            listings: QString::from("{}"),
            detail: QString::default(),
            updates: QString::from("[]"),
            update_count: 0,
            loading: true,
            checking: false,
            working: QString::from("{}"),
            progress: QString::from("{}"),
            job_line: QString::default(),
            message: QString::default(),
            aur: false,
            flathub: false,
            live: false,
            start_page: QString::default(),
            sections: QString::from("[]"),
            data: Arc::default(),
            jobs: None,
        }
    }
}

// ---- Turning data into JSON for the pages

fn source_name(source: Option<Source>) -> String {
    match source {
        Some(Source::Repo) => "Arch & CachyOS".into(),
        Some(Source::Flathub) => "Flathub".into(),
        Some(Source::Aur) => "AUR".into(),
        None => String::new(),
    }
}

/// A picture file as a link, else an icon name from the theme.
fn icon_of(listing: &Listing) -> String {
    if let Some(file) = &listing.icon_file {
        return format!("file://{}", file.display());
    }
    if !listing.icon_name.is_empty() {
        return listing.icon_name.clone();
    }
    match listing.source {
        Some(Source::Flathub) => "application-x-executable".into(),
        _ => "package-x-generic".into(),
    }
}

fn card(listing: &Listing, data: &Data) -> Value {
    let key = listing.key();
    let doing = data.working.iter().find(|(k, _)| *k == key).map_or("", |(_, a)| a.as_str());
    json!({
        "key": key,
        "name": listing.name,
        "summary": listing.summary,
        "icon": icon_of(listing),
        "source": listing.source.map_or("", Source::word),
        "sourceName": source_name(listing.source),
        "installed": listing.source.is_some_and(|s| data.installed.has(s, &listing.package)),
        // Terminal programs and plain packages have no window to open.
        "canOpen": !listing.console && (listing.source == Some(Source::Flathub) || !listing.desktop_id.is_empty()),
        // Shown when the name does not say which package it is ("Calculator").
        "package": if listing.source == Some(Source::Flathub) || listing.name.eq_ignore_ascii_case(&listing.package) {
            String::new()
        } else {
            listing.package.clone()
        },
        "version": listing.version,
        "votes": listing.votes,
        "outOfDate": listing.out_of_date,
        "working": doing,
    })
}

/// The listing for a key: from the catalogue, the last search, or made from the key alone.
fn find(data: &Data, key: &str) -> Option<Listing> {
    data.catalogue.iter().chain(data.extra.iter()).find(|l| l.key() == key).cloned().or_else(|| {
        let (source, package) = store::parse_key(key)?;
        Some(Listing { source: Some(source), name: package.clone(), package, ..Listing::default() })
    })
}

/// What is installed, as listings: apps from the catalogue, then AUR packages and Flatpaks the
/// catalogue does not know.
fn mine(data: &Data) -> Vec<Listing> {
    let mut out: Vec<Listing> = data
        .catalogue
        .iter()
        .filter(|l| l.source.is_some_and(|s| data.installed.has(s, &l.package)))
        // An app from the repositories that the AUR package of the same name replaced.
        .filter(|l| !(l.source == Some(Source::Repo) && data.installed.foreign.contains(&l.package)))
        // Terminal tools that came with the system are not "my apps".
        .filter(|l| !l.console)
        .cloned()
        .collect();
    let known = |source: Source, package: &str| out.iter().any(|l| l.source == Some(source) && l.package == package);
    let mut more = Vec::new();
    for package in &data.installed.foreign {
        if !known(Source::Aur, package) && store::valid_package(package) {
            more.push(Listing {
                source: Some(Source::Aur),
                name: package.clone(),
                package: package.clone(),
                summary: tr("From the AUR, or built on this computer"),
                ..Listing::default()
            });
        }
    }
    for id in &data.installed.flatpaks {
        if !known(Source::Flathub, id) && store::valid_flatpak(id) {
            more.push(Listing { source: Some(Source::Flathub), name: id.clone(), package: id.clone(), ..Listing::default() });
        }
    }
    out.extend(more);
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

fn day_number() -> usize {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as usize)
}

fn page_json(data: &Data) -> Value {
    let cards = |list: &mut dyn Iterator<Item = &Listing>| -> Vec<Value> { list.map(|l| card(l, data)).collect() };
    let (title, hero, items): (String, Value, Vec<Value>) = match data.view.as_str() {
        "picks" | "" => {
            let picks: Vec<&Listing> =
                store::PICKS.iter().filter_map(|k| data.catalogue.iter().find(|l| l.key() == *k)).collect();
            // The app of the day: not a game, so the front page looks the same for everyone at work.
            let calm: Vec<&&Listing> = picks.iter().filter(|l| !store::in_section(l, "games")).collect();
            let hero = if calm.is_empty() { Value::Null } else { card(calm[day_number() % calm.len()], data) };
            (tr("Picks"), hero, cards(&mut picks.into_iter()))
        }
        "mine" => (tr("My Apps"), Value::Null, cards(&mut mine(data).iter())),
        "search" => {
            let mut found: Vec<&Listing> = store::search(&data.catalogue, &data.query, 80);
            for extra in &data.extra {
                if !found.iter().any(|l| l.key() == extra.key()) {
                    found.push(extra);
                }
            }
            (tr("Results for “{}”").replace("{}", data.query.trim()), Value::Null, cards(&mut found.into_iter()))
        }
        section => {
            let name = store::SECTIONS.iter().find(|(id, ..)| *id == section).map_or("", |(_, name, ..)| name);
            let mut list: Vec<&Listing> = data.catalogue.iter().filter(|l| store::in_section(l, section)).collect();
            list.sort_by_key(|l| l.name.to_lowercase());
            (tr(name), Value::Null, cards(&mut list.into_iter()))
        }
    };
    json!({ "view": data.view, "title": title, "hero": hero, "items": items })
}

fn detail_json(data: &Data) -> String {
    if data.detail.is_empty() {
        return String::new();
    }
    let Some(listing) = find(data, &data.detail) else { return String::new() };
    let mut value = card(&listing, data);
    let also: Vec<Value> = data
        .catalogue
        .iter()
        .filter(|l| l.key() != listing.key() && l.name.eq_ignore_ascii_case(&listing.name))
        .map(|l| json!({ "key": l.key(), "sourceName": source_name(l.source) }))
        .collect();
    let extra = json!({
        "description": listing.description,
        "homepage": listing.homepage,
        "license": listing.license,
        "developer": listing.developer,
        "also": also,
        "aurPage": if listing.source == Some(Source::Aur) {
            format!("https://aur.archlinux.org/packages/{}", listing.package)
        } else {
            String::new()
        },
    });
    if let (Value::Object(card), Value::Object(more)) = (&mut value, extra) {
        card.extend(more);
    }
    value.to_string()
}

fn working_json(data: &Data) -> String {
    let map: serde_json::Map<String, Value> =
        data.working.iter().map(|(k, a)| (k.clone(), Value::String(a.clone()))).collect();
    Value::Object(map).to_string()
}

fn progress_json(data: &Data) -> String {
    let map: serde_json::Map<String, Value> = data.progress.iter()
        .map(|(key, p)| (key.clone(), json!({"action":p.action,"phase":p.phase,"percent":p.percent,"displayPercent":p.percent.unwrap_or(0)})))
        .collect();
    Value::Object(map).to_string()
}

fn update_source(step: &[String]) -> Option<Source> {
    match step.first().map(String::as_str) {
        Some("pkexec") => Some(Source::Repo),
        Some("flatpak") => Some(Source::Flathub),
        Some("yay") => Some(Source::Aur),
        _ => None,
    }
}

fn package_action(line: &str) -> Option<String> {
    let words: Vec<_> = line.split_whitespace().collect();
    let action = words.iter().position(|word| {
        matches!(word.trim_matches([':', '(', '[']), "installing" | "upgrading" | "downgrading" | "reinstalling" | "removing" | "updating")
    })?;
    let package = words.get(action + 1)?.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !"@._+-".contains(c));
    (!package.is_empty()).then(|| package.to_string())
}

fn update_key_for_line(data: &Data, source: Source, line: &str, active: &Mutex<Option<String>>) -> Option<String> {
    let explicit = package_action(line);
    let mut current = active.lock().ok()?;
    let mut updates: Vec<_> = data.updates.iter().filter(|u| u.source == source).collect();
    updates.sort_by_key(|u| std::cmp::Reverse(u.package.len()));
    let update = updates.iter().find(|u| {
        let name = u.package.as_str();
        line.split(|c: char| !(c.is_ascii_alphanumeric() || "@._+-".contains(c)))
            .any(|word| word == name || word.strip_prefix(name).is_some_and(|tail| tail.starts_with('-')))
    }).or_else(|| explicit.as_deref().and_then(|package| {
        updates.iter().find(|u| package == u.package || package.strip_prefix(&u.package).is_some_and(|tail| tail.starts_with('-')))
    }));
    if let Some(update) = update {
        *current = Some(update.package.clone());
        Some(format!("{}:{}", source.word(), update.package))
    } else {
        current.as_deref().and_then(|name| {
            updates.iter().find(|u| u.package == name).map(|_| format!("{}:{name}", source.word()))
        })
    }
}

/// Send the pages' JSON to the interface thread.
fn publish(thread: &CxxQtThread<StoreModel>, data: &Data) {
    let listings = QString::from(page_json(data).to_string().as_str());
    let detail = QString::from(detail_json(data).as_str());
    let working = QString::from(working_json(data).as_str());
    let progress = QString::from(progress_json(data).as_str());
    let updates = QString::from(updates_json(data).as_str());
    let update_count = data.updates.len() as i32;
    let _ = thread.queue(move |mut model| {
        model.as_mut().set_listings(listings);
        model.as_mut().set_detail(detail);
        model.as_mut().set_working(working);
        model.as_mut().set_progress(progress);
        model.as_mut().set_updates(updates);
        model.as_mut().set_update_count(update_count);
    });
}

fn publish_progress(thread: &CxxQtThread<StoreModel>, data: &Data) {
    let progress = QString::from(progress_json(data).as_str());
    let updates = QString::from(updates_json(data).as_str());
    let update_count = data.updates.len() as i32;
    let _ = thread.queue(move |mut model| {
        model.as_mut().set_progress(progress);
        model.as_mut().set_updates(updates);
        model.as_mut().set_update_count(update_count);
    });
}

fn updates_json(data: &Data) -> String {
    let list: Vec<Value> = data
        .updates
        .iter()
        .map(|u| {
            let key = format!("{}:{}", u.source.word(), u.package);
            let name = data.catalogue.iter().find(|l| l.key() == key).map_or(u.package.clone(), |l| l.name.clone());
            let progress = data.progress.get(&key);
            json!({ "key": key, "name": name, "package": u.package, "old": u.old, "new": u.new,
                    "sourceName": source_name(Some(u.source)),
                    "working": progress.is_some(),
                    "phase": progress.map(|p| p.phase.as_str()).unwrap_or(""),
                    "percent": progress.and_then(|p| p.percent),
                    "displayPercent": progress.map(|p| p.percent.unwrap_or(0)) })
        })
        .collect();
    Value::Array(list).to_string()
}

// ---- Running jobs

/// Remove terminal colour codes from a line of output.
pub fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // Parameters, then one final letter.
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\r' {
            out.clear();
            continue;
        }
        if !c.is_control() {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Turn package-manager output into a readable stage and, when emitted, a real percent.
/// Most of the time here is solving dependencies/configuring files, so keep the bar
/// indeterminate instead of inventing a percent.
fn parse_progress(line: &str) -> (String, Option<u8>) {
    let text = plain(line);
    let lower = text.to_ascii_lowercase();
    let percent = lower.split('%').filter_map(|part| {
        let digits: String = part.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
        digits.parse::<u8>().ok()
    }).find(|n| *n <= 100);
    let phase = if lower.contains("downloading") || lower.contains("download") || lower.contains(".pkg.tar") { tr("Downloading") }
        else if lower.contains("installing") { tr("Installing packages") }
        else if lower.contains("upgrading") { tr("Updating packages") }
        else if lower.contains("checking keys") || lower.contains("checking keyring") { tr("Checking package signatures") }
        else if lower.contains("checking conflicts") || lower.contains("checking package integrity") { tr("Checking packages") }
        else if lower.contains("resolving dependencies") || lower.contains("calculating upgrades") { tr("Resolving dependencies") }
        else if lower.contains("building") || lower.contains("makepkg") || lower.contains("compiling") { tr("Building from source") }
        else if lower.contains("removing") || lower.contains("uninstall") { tr("Removing packages") }
        else if lower.contains("fetching") || lower.contains("updating appstream") { tr("Refreshing app data") }
        else if percent.is_some() { tr("Working") }
        else { text.clone() };
    (phase, percent)
}

/// Run one command, passing each line it prints to `line`. On failure, the reason.
fn run_step(args: &[String], line: &dyn Fn(String)) -> Result<(), String> {
    let (program, rest) = args.split_first().ok_or("nothing to run")?;
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let mut child = {
        // The command keeps copies of the pipe's writing end: drop it before reading, so the
        // reading stops when the program ends.
        let mut command = Command::new(program);
        command
            .args(rest)
            .stdin(Stdio::null())
            .stdout(writer.try_clone().map_err(|e| e.to_string())?)
            .stderr(writer)
            .env("LC_ALL", "C.UTF-8")
            .env("NO_COLOR", "1");
        command.spawn().map_err(|e| format!("{program}: {e}"))?
    };
    let mut last = String::new();
    let mut reader = BufReader::new(reader);
    let mut pending = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|e| e.to_string())?;
        if available.is_empty() { break; }
        let boundary = available.iter().position(|byte| matches!(byte, b'\r' | b'\n'));
        let count = boundary.map_or(available.len(), |index| index + 1);
        pending.extend_from_slice(&available[..boundary.unwrap_or(count)]);
        reader.consume(count);
        if boundary.is_some() {
            let text = plain(&String::from_utf8_lossy(&pending));
            pending.clear();
            if !text.is_empty() {
                last.clone_from(&text);
                line(text);
            }
        }
    }
    if !pending.is_empty() {
        let text = plain(&String::from_utf8_lossy(&pending));
        if !text.is_empty() {
            last.clone_from(&text);
            line(text);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        // pkexec: the password window was closed. (127 is any other refusal: its reason is the
        // last line, such as "No authentication agent found".)
        Some(126) if program == "pkexec" => Err(tr("The password was not given.")),
        Some(127) if program == "pkexec" && last.is_empty() => Err(tr("The password was not given.")),
        _ if last.is_empty() => Err(tr("It stopped with an error.")),
        _ => Err(last),
    }
}

fn worker(thread: CxxQtThread<StoreModel>, data: Arc<Mutex<Data>>, jobs: mpsc::Receiver<Job>) {
    for job in jobs {
        let title = QString::from(job.title.as_str());
        let _ = thread.queue(move |model| model.set_job_line(title));
        {
            let mut d = data.lock().unwrap();
            d.progress.insert(job.key.clone(), JobProgress { action: job.action.clone(), phase: job.title.clone(), percent: None });
            if job.key == "all" {
                let keys: Vec<_> = d.updates.iter().map(|update| format!("{}:{}", update.source.word(), update.package)).collect();
                for key in keys {
                    d.progress.insert(
                        key,
                        JobProgress { action: job.action.clone(), phase: job.title.clone(), percent: None },
                    );
                }
            }
            publish(&thread, &d);
        }
        let result = job.steps.iter().try_for_each(|step| {
            let line_thread = thread.clone();
            let data_progress = data.clone();
            let progress_key = job.key.clone();
            let progress_action = job.action.clone();
            let source = (job.key == "all").then(|| update_source(step)).flatten();
            let active_package = Mutex::new(None);
            let show_line = |text: String| {
                let parsed = parse_progress(&text);
                if let Ok(mut d) = data_progress.lock() {
                    if let Some(source) = source {
                        d.progress.insert("all".into(), JobProgress {
                            action: progress_action.clone(), phase: parsed.0.clone(), percent: parsed.1,
                        });
                        if let Some(key) = update_key_for_line(&d, source, &text, &active_package) {
                            d.progress.insert(key, JobProgress {
                                action: progress_action.clone(), phase: parsed.0.clone(), percent: parsed.1,
                            });
                        }
                    } else {
                        d.progress.insert(progress_key.clone(), JobProgress {
                            action: progress_action.clone(), phase: parsed.0.clone(), percent: parsed.1,
                        });
                    }
                    publish_progress(&line_thread, &d);
                }
                let text = QString::from(parsed.0.as_str());
                let _ = line_thread.queue(move |model| model.set_job_line(text));
            };
            let result = run_step(step, &show_line);
            if result.is_ok() {
                if let Some(source) = source {
                    let mut d = data.lock().unwrap();
                    let keys: Vec<_> = d.updates.iter().filter(|u| u.source == source)
                        .map(|update| format!("{}:{}", source.word(), update.package)).collect();
                    for key in keys {
                        d.progress.insert(
                            key,
                            JobProgress { action: job.action.clone(), phase: tr("Complete"), percent: Some(100) },
                        );
                    }
                    publish_progress(&thread, &d);
                }
            }
            result
        });
        let installed = Installed::read();
        let reloaded = job.reload.then(|| (store::catalogue(), store::flathub_catalogue_age().is_some()));
        let message = match &result {
            Ok(()) if job.quiet => String::new(),
            Ok(()) => job.done.clone(),
            Err(reason) => format!("{} {}", job.failed, reason),
        };
        let mut d = data.lock().unwrap();
        d.installed = installed;
        if let Some(position) = d.working.iter().position(|(k, a)| *k == job.key && *a == job.action) {
            d.working.remove(position);
        }
        if job.key == "all" {
            let keys: Vec<_> = d.updates.iter().map(|u| format!("{}:{}", u.source.word(), u.package)).collect();
            for key in keys { d.progress.remove(&key); }
        }
        d.progress.remove(&job.key);
        if job.action == "update" && result.is_ok() {
            d.updates.retain(|u| format!("{}:{}", u.source.word(), u.package) != job.key && job.key != "all");
            if job.key == "all" {
                d.updates.clear();
            }
        }
        let flathub = reloaded.as_ref().map(|(_, on)| *on);
        if let Some((catalogue, _)) = reloaded {
            d.catalogue = catalogue;
        }
        publish(&thread, &d);
        let updates = QString::from(updates_json(&d).as_str());
        let count = d.updates.len() as i32;
        drop(d);
        let message = QString::from(message.as_str());
        let _ = thread.queue(move |mut model| {
            model.as_mut().set_message(message);
            model.as_mut().set_job_line(QString::default());
            model.as_mut().set_updates(updates);
            model.as_mut().set_update_count(count);
            if let Some(on) = flathub {
                model.as_mut().set_flathub(on);
            }
        });
    }
}

fn helper(action: &str, package: &str) -> Vec<String> {
    let mut args = vec!["pkexec".to_string(), HELPER.to_string(), action.to_string()];
    if !package.is_empty() {
        args.push(package.to_string());
    }
    args
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// yay, building as the person and asking for the password through polkit when it installs.
fn yay(args: &[&str]) -> Vec<String> {
    let mut out = words(&["yay", "--noconfirm", "--answerdiff", "None", "--answerclean", "None", "--answeredit", "None", "--sudo", "pkexec"]);
    out.extend(words(args));
    out
}

fn have(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The commands that install (or remove) a listing.
pub fn steps_for(source: Source, package: &str, install: bool) -> Vec<Vec<String>> {
    match (source, install) {
        (Source::Repo, true) => vec![helper("install", package)],
        (Source::Repo | Source::Aur, false) => vec![helper("remove", package)],
        // Apps are installed for the person, from their own Flathub remote: add it first (it
        // does nothing when it is there), as Flathub may be set up only for the whole system.
        (Source::Flathub, true) => vec![
            words(&["flatpak", "remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_REPO]),
            words(&["flatpak", "install", "--user", "--noninteractive", "-y", "flathub", package]),
        ],
        (Source::Flathub, false) => vec![words(&["flatpak", "uninstall", "--noninteractive", "-y", package])],
        (Source::Aur, true) => vec![yay(&["-S", "--aur", package])],
    }
}

impl StoreRust {
    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }
}

impl cxx_qt::Initialize for StoreModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let settings = Settings::load();
        let start = std::env::args().nth(1).unwrap_or_default();
        let sections: Vec<Value> =
            store::SECTIONS.iter().map(|(id, name, icon, _)| json!({ "id": id, "name": tr(name), "icon": icon })).collect();
        self.as_mut().set_aur(settings.store_aur);
        self.as_mut().set_live(store::live_system());
        self.as_mut().set_start_page(QString::from(start.as_str()));
        self.as_mut().set_sections(QString::from(Value::Array(sections).to_string().as_str()));
        {
            let mut d = self.rust().data.lock().unwrap();
            d.aur = settings.store_aur;
            d.view = "picks".into();
        }

        // The worker: one job at a time, in the order asked.
        let (sender, receiver) = mpsc::channel();
        self.as_mut().rust_mut().get_mut().jobs = Some(sender);
        let thread = self.qt_thread();
        let data = self.rust().data.clone();
        std::thread::spawn(move || worker(thread, data, receiver));

        // The catalogue and what is installed: a second or two.
        let thread = self.qt_thread();
        let data = self.rust().data.clone();
        std::thread::spawn(move || {
            let catalogue = store::catalogue();
            let installed = Installed::read();
            // Flathub may be set up without its list of apps fetched yet, or with an old one.
            let age = store::flathub_catalogue_age();
            let fetch = store::flathub_enabled() && age.is_none_or(|a| a > std::time::Duration::from_secs(3 * 86_400));
            let flathub = age.is_some();
            let mut d = data.lock().unwrap();
            d.catalogue = catalogue;
            d.installed = installed;
            publish(&thread, &d);
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_flathub(flathub);
                model.as_mut().set_loading(false);
                if fetch {
                    model.fetch_flathub(true);
                }
            });
        });
    }
}

impl qobject::StoreModel {
    fn show(self: Pin<&mut Self>, view: &QString) {
        let mut d = self.rust().data.lock().unwrap();
        d.view = view.to_string();
        d.detail.clear();
        d.round += 1;
        publish(&self.qt_thread(), &d);
    }

    fn search(self: Pin<&mut Self>, query: &QString) {
        let query = query.to_string();
        let thread = self.qt_thread();
        let data = self.rust().data.clone();
        let (round, aur) = {
            let mut d = data.lock().unwrap();
            d.round += 1;
            d.view = "search".into();
            d.query.clone_from(&query);
            d.detail.clear();
            d.extra.clear();
            publish(&thread, &d);
            (d.round, d.aur)
        };
        // Repository packages that are not apps, and the AUR: slower, so they come after.
        std::thread::spawn(move || {
            let mut extra = Vec::new();
            let terms: Vec<String> = query
                .to_lowercase()
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .filter(|w| w.len() >= 2)
                .map(String::from)
                .collect();
            if !terms.is_empty() {
                let mut args = vec!["-Ss".to_string(), "--".to_string()];
                args.extend(terms.iter().cloned());
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let mut found = store::parse_pacman_search(&run::output("pacman", &args).unwrap_or_default());
                found.sort_by_key(|l| std::cmp::Reverse(store::score(l, &query).unwrap_or(0)));
                extra.extend(found.into_iter().take(40));
            }
            let mut error = None;
            if aur {
                match store::search_aur(&query) {
                    Ok(found) => extra.extend(found.into_iter().take(60)),
                    Err(e) => error = Some(e),
                }
            }
            let mut d = data.lock().unwrap();
            if d.round != round {
                return;
            }
            // pacman's own results already in the catalogue add nothing.
            extra.retain(|l| !d.catalogue.iter().any(|c| c.key() == l.key()));
            d.extra = extra;
            publish(&thread, &d);
            if let Some(error) = error {
                let message = QString::from(format!("{} {error}", tr("The AUR could not be searched.")).as_str());
                let _ = thread.queue(move |model| model.set_message(message));
            }
        });
    }

    fn open(self: Pin<&mut Self>, key: &QString) {
        let mut d = self.rust().data.lock().unwrap();
        d.detail = key.to_string();
        publish(&self.qt_thread(), &d);
    }

    fn change(mut self: Pin<&mut Self>, key: &QString, install: bool) {
        let key = key.to_string();
        let Some((source, package)) = store::parse_key(&key) else { return };
        if source == Source::Aur && install && !self.rust().aur {
            return;
        }
        let action = if install { "install" } else { "remove" };
        let job = {
            let mut d = self.rust().data.lock().unwrap();
            if d.working.iter().any(|(k, _)| *k == key) {
                return;
            }
            let name = find(&d, &key).map_or(package.clone(), |l| l.name);
            d.working.push((key.clone(), action.into()));
            publish(&self.qt_thread(), &d);
            let (done, failed) = if install {
                (tr("{} was installed."), tr("{} could not be installed:"))
            } else {
                (tr("{} was removed."), tr("{} could not be removed:"))
            };
            let title = if install { tr("Installing {}…") } else { tr("Removing {}…") };
            Job {
                title: title.replace("{}", &name),
                key,
                action: action.into(),
                done: done.replace("{}", &name),
                failed: failed.replace("{}", &name),
                steps: steps_for(source, &package, install),
                reload: false,
                quiet: false,
            }
        };
        self.as_mut().set_message(QString::default());
        self.rust().send(job);
    }

    fn install(self: Pin<&mut Self>, key: &QString) {
        self.change(key, true);
    }

    fn remove(self: Pin<&mut Self>, key: &QString) {
        self.change(key, false);
    }

    fn launch(&self, key: &QString) {
        let Some((source, package)) = store::parse_key(&key.to_string()) else { return };
        let desktop_id = {
            let d = self.rust().data.lock().unwrap();
            find(&d, &key.to_string()).map(|l| l.desktop_id).unwrap_or_default()
        };
        let id = if desktop_id.is_empty() { package.as_str() } else { desktop_id.as_str() };
        // Through the app's desktop file when there is one: it knows the right command, and
        // whether the app needs a terminal.
        match (desktop::find(id), source) {
            (Some(app), _) => desktop::launch(&app),
            (None, Source::Flathub) => run::start("flatpak", &["run", &package]),
            (None, _) => run::start(&package, &[]),
        }
    }

    fn check_updates(mut self: Pin<&mut Self>) {
        if self.rust().checking {
            return;
        }
        self.as_mut().set_checking(true);
        let thread = self.qt_thread();
        let data = self.rust().data.clone();
        let aur = self.rust().aur && have("yay");
        std::thread::spawn(move || {
            let found = store::pending_updates(aur);
            let mut d = data.lock().unwrap();
            let error = match found {
                Ok(list) => {
                    d.updates = list;
                    String::new()
                }
                Err(e) => format!("{} {e}", tr("Updates could not be checked:")),
            };
            let updates = QString::from(updates_json(&d).as_str());
            let count = d.updates.len() as i32;
            drop(d);
            let error = QString::from(error.as_str());
            let _ = thread.queue(move |mut model| {
                model.as_mut().set_updates(updates);
                model.as_mut().set_update_count(count);
                model.as_mut().set_checking(false);
                if !error.is_empty() {
                    model.as_mut().set_message(error);
                }
            });
        });
    }

    fn update_all(mut self: Pin<&mut Self>) {
        if self.rust().live {
            self.as_mut().set_message(QString::from(tr("Updates are for the installed system, not the live one.").as_str()));
            return;
        }
        let job = {
            let mut d = self.rust().data.lock().unwrap();
            if d.updates.is_empty() || d.working.iter().any(|(k, _)| k == "all") {
                return;
            }
            let has = |source: Source| d.updates.iter().any(|u| u.source == source);
            let mut steps = Vec::new();
            if has(Source::Repo) {
                steps.push(helper("upgrade", ""));
            }
            if has(Source::Flathub) {
                steps.push(words(&["flatpak", "update", "--user", "--noninteractive", "-y"]));
                // System-wide Flatpaks too, if there are any (polkit asks for the password).
                let system = run::output("flatpak", &["list", "--system", "--app", "--columns=application"]);
                if system.is_some_and(|t| !t.trim().is_empty()) {
                    steps.push(words(&["flatpak", "update", "--system", "--noninteractive", "-y"]));
                }
            }
            if has(Source::Aur) {
                steps.push(yay(&["-Sua"]));
            }
            d.working.push(("all".into(), "update".into()));
            publish(&self.qt_thread(), &d);
            Job {
                title: tr("Updating…"),
                key: "all".into(),
                action: "update".into(),
                done: tr("Everything is up to date."),
                failed: tr("Updating stopped:"),
                steps,
                reload: false,
                quiet: false,
            }
        };
        self.as_mut().set_message(QString::default());
        self.rust().send(job);
    }

    fn set_aur_enabled(mut self: Pin<&mut Self>, on: bool) {
        let mut settings = Settings::load();
        settings.store_aur = on;
        if let Err(e) = settings.save() {
            eprintln!("could not save the settings: {e}");
        }
        self.as_mut().set_aur(on);
        self.rust().data.lock().unwrap().aur = on;
        // yay builds AUR packages; it and the build tools come from the repositories.
        if on && !have("yay") {
            {
                let mut d = self.rust().data.lock().unwrap();
                d.working.push(("aur-tools".into(), "install".into()));
                publish(&self.qt_thread(), &d);
            }
            let mut steps = helper("install", "yay");
            steps.extend(words(&["base-devel", "git"]));
            self.rust().send(Job {
                title: tr("Installing the AUR tools…"),
                key: "aur-tools".into(),
                action: "install".into(),
                done: tr("The AUR is ready."),
                failed: tr("The AUR tools could not be installed:"),
                steps: vec![steps],
                reload: false,
                quiet: false,
            });
        }
    }

    fn enable_flathub(self: Pin<&mut Self>) {
        self.fetch_flathub(false);
    }

    /// Set up Flathub for the person and fetch its list of apps.
    fn fetch_flathub(mut self: Pin<&mut Self>, quiet: bool) {
        {
            let mut d = self.rust().data.lock().unwrap();
            if d.working.iter().any(|(k, _)| k == "flathub") {
                return;
            }
            d.working.push(("flathub".into(), "install".into()));
            publish(&self.qt_thread(), &d);
        }
        self.as_mut().set_message(QString::default());
        self.rust().send(Job {
            title: tr("Getting Flathub's list of apps…"),
            key: "flathub".into(),
            action: "install".into(),
            done: tr("Flathub's apps are in the Store now."),
            failed: tr("Flathub could not be set up:"),
            steps: vec![
                words(&["flatpak", "remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_REPO]),
                words(&["flatpak", "update", "--user", "--appstream", "flathub"]),
            ],
            reload: true,
            quiet,
        });
    }

    fn open_link(&self, link: &QString) {
        let link = link.to_string();
        if link.starts_with("https://") || link.starts_with("http://") {
            run::start("xdg-open", &[&link]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_are_removed() {
        assert_eq!(plain("\u{1b}[1;32m::\u{1b}[0m Synchronizing"), ":: Synchronizing");
        assert_eq!(plain("downloading 10%\rdownloading 100%"), "downloading 100%");
        assert_eq!(plain("  plain  "), "plain");
    }

    #[test]
    fn each_source_has_its_commands() {
        assert_eq!(steps_for(Source::Repo, "gimp", true), [helper("install", "gimp")]);
        assert_eq!(steps_for(Source::Aur, "yay", false), [helper("remove", "yay")]);
        let flathub = steps_for(Source::Flathub, "com.spotify.Client", true);
        assert_eq!(flathub.len(), 2);
        assert_eq!(flathub[0][..3], words(&["flatpak", "remote-add", "--user"]));
        assert_eq!(flathub[1].last().map(String::as_str), Some("com.spotify.Client"));
        let aur = steps_for(Source::Aur, "yay", true);
        assert_eq!(aur[0][0], "yay");
        assert!(aur[0].ends_with(&words(&["--sudo", "pkexec", "-S", "--aur", "yay"])));
    }

    #[test]
    fn my_apps_include_what_the_catalogue_does_not_know() {
        let mut data = Data::default();
        data.catalogue = vec![Listing {
            source: Some(Source::Repo),
            package: "gimp".into(),
            name: "GIMP".into(),
            ..Listing::default()
        }];
        data.installed.packages = ["gimp", "yay", "glibc"].map(String::from).into();
        data.installed.foreign = ["yay"].map(String::from).into();
        data.installed.flatpaks = ["com.spotify.Client"].map(String::from).into();
        let keys: Vec<String> = mine(&data).iter().map(Listing::key).collect();
        assert_eq!(keys, ["flathub:com.spotify.Client", "repo:gimp", "aur:yay"]);
        // A key the catalogue does not have still opens a page.
        assert_eq!(find(&data, "aur:yay").map(|l| l.name), Some("yay".into()));
        assert!(find(&data, "aur:--bad").is_none());
    }
}
