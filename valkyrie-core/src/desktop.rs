//! Installed applications, read from their desktop files (the freedesktop.org Desktop Entry
//! rules), and started the way the files say.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// A shortcut explicitly advertised in the launcher's Actions list. QML only
/// receives the label, icon and ID. The command stays with the installed app.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct DesktopAction {
    pub id: String,
    pub name: String,
    pub icon: String,
    #[serde(skip)]
    exec: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The desktop file's name without `.desktop`, which is also what windows report.
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub exec: String,
    pub terminal: bool,
    /// The folder to start in (`Path=`).
    pub folder: String,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    /// The kinds of file it opens (`MimeType=`).
    pub mime: Vec<String>,
    pub actions: Vec<DesktopAction>,
    pub file: PathBuf,
    /// Whether it belongs in menus.
    pub shown: bool,
}

/// The language codes to look for, best first: "de_DE.UTF-8" gives de_DE, de.
fn languages() -> Vec<String> {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("").to_string();
    let mut out = Vec::new();
    if !lang.is_empty() && lang != "C" && lang != "POSIX" {
        out.push(lang.clone());
        if let Some((short, _)) = lang.split_once('_') {
            out.push(short.to_string());
        }
    }
    out
}

/// Undo the escapes of a desktop-file value: \s \n \t \r \\.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn list(value: &str) -> Vec<String> {
    value.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// Whether a program is on the PATH (or is a path that exists).
fn installed(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

/// Read a desktop file. `desktops` are the names in `$XDG_CURRENT_DESKTOP`, for
/// `OnlyShowIn` and `NotShowIn`.
pub fn parse(id: &str, text: &str, languages: &[String], desktops: &[String]) -> Option<App> {
    let mut values: HashMap<String, String> = HashMap::new();
    let mut groups: HashMap<&str, HashMap<String, String>> = HashMap::new();
    let mut in_entry = false;
    let mut action = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            action = line.strip_prefix("[Desktop Action ").and_then(|s| s.strip_suffix(']'));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let group = if in_entry {
                &mut values
            } else if let Some(name) = action {
                groups.entry(name).or_default()
            } else {
                continue;
            };
            group.entry(key.trim().to_string()).or_insert_with(|| value.trim().to_string());
        }
    }
    if values.get("Type").map(String::as_str) != Some("Application") {
        return None;
    }
    let translation = |group: &HashMap<String, String>, key: &str| {
        languages
            .iter()
            .find_map(|l| group.get(&format!("{key}[{l}]")))
            .or_else(|| group.get(key))
            .map(|v| unescape(v))
            .unwrap_or_default()
    };
    let localised = |key: &str| translation(&values, key);
    let actions = values.get("Actions").into_iter().flat_map(|v| list(v)).filter_map(|id| {
        // Removing the group also discards repeated IDs. A group which was not
        // listed, or which has no executable command, is never offered.
        let group = groups.remove(id.as_str())?;
        let name = translation(&group, "Name");
        let exec = unescape(group.get("Exec")?);
        if name.trim().is_empty() || name.chars().any(char::is_control) || exec.trim().is_empty() {
            return None;
        }
        Some(DesktopAction { id, name, icon: crate::mime::app_icon(&translation(&group, "Icon")), exec })
    }).collect();
    let flag = |key: &str| values.get(key).is_some_and(|v| v == "true");
    let shows_here = |key: &str| values.get(key).map(|v| list(v).iter().any(|d| desktops.contains(d)));
    let try_exec = values.get("TryExec").map(|t| unescape(t));
    let shown = !flag("NoDisplay")
        && !flag("Hidden")
        && shows_here("OnlyShowIn") != Some(false)
        && shows_here("NotShowIn") != Some(true)
        && try_exec.is_none_or(|t| installed(&t));
    let exec = values.get("Exec").map(|e| unescape(e)).unwrap_or_default();
    Some(App {
        id: id.to_string(),
        name: localised("Name"),
        comment: localised("Comment"),
        icon: crate::mime::app_icon(&localised("Icon")),
        exec,
        terminal: flag("Terminal"),
        folder: values.get("Path").map(|p| unescape(p)).unwrap_or_default(),
        keywords: list(&localised("Keywords")),
        categories: values.get("Categories").map(|c| list(c)).unwrap_or_default(),
        mime: values.get("MimeType").map(|c| list(c)).unwrap_or_default(),
        actions,
        file: PathBuf::new(),
        shown,
    })
    .filter(|app| !flag("Hidden") && !app.name.is_empty())
}

/// The folders desktop files are installed in, most important first.
pub fn folders() -> Vec<PathBuf> {
    std::iter::once(crate::dirs::data())
        .chain(crate::dirs::system_data())
        .map(|d| d.join("applications"))
        .collect()
}

/// Every application, including the ones hidden from menus, by id. A file in an earlier folder
/// replaces one with the same id in a later folder, as the standard says.
pub fn everything() -> Vec<App> {
    let languages = languages();
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(String::from).collect();
    let mut found: HashMap<String, Option<App>> = HashMap::new();
    for folder in folders() {
        let mut stack = vec![(folder.clone(), String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    stack.push((path, format!("{prefix}{name}-")));
                    continue;
                }
                let Some(stem) = name.strip_suffix(".desktop") else { continue };
                let id = format!("{prefix}{stem}");
                if found.contains_key(&id) {
                    continue;
                }
                // A file that cannot be read or is Hidden still hides the ones after it.
                let app = fs::read_to_string(&path).ok().and_then(|text| parse(&id, &text, &languages, &desktops));
                found.insert(id, app.map(|a| App { file: path, ..a }));
            }
        }
    }
    let mut apps: Vec<App> = found.into_values().flatten().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Everything that should appear in a menu, by name.
pub fn all() -> Vec<App> {
    everything().into_iter().filter(|a| a.shown).collect()
}

/// The app whose id is `id`, ignoring capitals. Windows sometimes report a short id such as
/// "gimp" for "org.gimp.GIMP", so a last part that matches counts too.
pub fn find_in<'a>(apps: &'a [App], id: &str) -> Option<&'a App> {
    let wanted = id.to_lowercase();
    let suffix = format!(".{wanted}");
    apps.iter()
        .find(|a| a.id.to_lowercase() == wanted)
        .or_else(|| apps.iter().find(|a| a.id.to_lowercase().ends_with(&suffix)))
}

pub fn find(id: &str) -> Option<App> {
    find_in(&everything(), id).cloned()
}

/// The icon declared by a local `.desktop` launcher, resolved to an icon-theme image when it is
/// available. A name is retained as a fallback so clients with their own theme lookup still work.
pub fn icon_for_file(path: &Path) -> Option<String> {
    let id = path.file_name()?.to_string_lossy().strip_suffix(".desktop")?.to_string();
    let text = fs::read_to_string(path).ok()?;
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|desktop| !desktop.is_empty())
        .map(str::to_string)
        .collect();
    let app = parse(&id, &text, &languages(), &desktops)?;
    if app.icon.is_empty() {
        return None;
    }
    Some(crate::mime::theme_icon_file(&app.icon)
        .map(|icon| icon.to_string_lossy().into_owned())
        .unwrap_or(app.icon))
}

/// Split an `Exec` line into words, following its quoting rules, and drop the % codes for
/// files and links (nothing is opened with it here).
pub fn command(app: &App) -> Vec<String> {
    command_for(app, &app.exec)
}

fn command_for(app: &App, exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in exec_words(exec) {
        match word.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" if !app.icon.is_empty() => out.extend(["--icon".to_string(), app.icon.clone()]),
            "%i" => {}
            _ => out.push(
                word.replace("%c", &app.name)
                    .replace("%k", &app.file.to_string_lossy())
                    .replace("%%", "%"),
            ),
        }
    }
    out
}

/// The words of an `Exec` line, following its quoting rules ("..." with backslashes inside, and
/// '...' as a shell has it, which hand-written files use). The % codes are left in.
pub fn exec_words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quote, mut started) = (None::<char>, false);
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            ('"' | '\'', None) => {
                quote = Some(c);
                started = true;
            }
            (c, Some(q)) if c == q => quote = None,
            ('\\', Some('"')) => word.extend(chars.next()),
            (' ' | '\t', None) => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Put a link to the app's launcher file on the desktop (nothing if one is there already).
pub fn add_to_desktop(app: &App) -> std::io::Result<()> {
    let folder = crate::dirs::desktop();
    let name = app.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    std::fs::create_dir_all(&folder)?;
    if folder.join(&name).symlink_metadata().is_ok() {
        return Ok(());
    }
    std::os::unix::fs::symlink(&app.file, folder.join(&name))
}

pub fn launch(app: &App) {
    spawn(app, command(app));
}

/// Keep the app's Path, Terminal and field-code expansion when launching its action.
pub fn launch_action(app: &App, id: &str) {
    if let Some(action) = app.actions.iter().find(|a| a.id == id) {
        spawn(app, command_for(app, &action.exec));
    }
}

/// The commands that open `files` with an app: one for all of them if its `Exec` takes several
/// (%F, %U), else one each (%f, %u). Local files go as paths, which every app understands. An
/// `Exec` with no code for files gets them at the end.
pub fn commands_with(app: &App, files: &[PathBuf]) -> Vec<Vec<String>> {
    let words = exec_words(&app.exec);
    let many = words.iter().any(|w| w == "%F" || w == "%U");
    let one = words.iter().any(|w| w == "%f" || w == "%u");
    let fill = |chosen: &[PathBuf]| -> Vec<String> {
        let mut out = Vec::new();
        for word in &words {
            match word.as_str() {
                "%f" | "%u" | "%F" | "%U" => out.extend(chosen.iter().map(|p| p.to_string_lossy().into_owned())),
                "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
                "%i" if !app.icon.is_empty() => out.extend(["--icon".to_string(), app.icon.clone()]),
                "%i" => {}
                _ => out.push(word.replace("%c", &app.name).replace("%k", &app.file.to_string_lossy()).replace("%%", "%")),
            }
        }
        if !many && !one {
            out.extend(chosen.iter().map(|p| p.to_string_lossy().into_owned()));
        }
        out
    };
    if one && !many && files.len() > 1 {
        files.iter().map(|f| fill(std::slice::from_ref(f))).collect()
    } else {
        vec![fill(files)]
    }
}

/// Open files with an app.
pub fn open_with(app: &App, files: &[PathBuf]) {
    for words in commands_with(app, files) {
        spawn(app, words);
    }
}

/// The app that opens a kind of file: the one chosen for it or for a kind it belongs to (a Rust
/// file is also text), else the first installed app that says it opens one of those.
pub fn opener_for(mime: &str) -> Option<App> {
    let family = crate::mime::family(mime);
    if let Some(id) = family.iter().find_map(|m| crate::mime_apps::default_for(m)) {
        return find(&id);
    }
    let all = everything();
    family.iter().find_map(|m| all.iter().find(|a| a.mime.iter().any(|x| x == m)).cloned())
}

/// The apps that open a kind of file or a kind it belongs to, by name, the default first.
pub fn apps_for(mime: &str) -> Vec<App> {
    let family = crate::mime::family(mime);
    let mut found: Vec<App> =
        everything().into_iter().filter(|a| a.shown && a.mime.iter().any(|m| family.contains(m))).collect();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if let Some(chosen) = opener_for(mime) {
        if let Some(at) = found.iter().position(|a| a.id == chosen.id) {
            let first = found.remove(at);
            found.insert(0, first);
        }
    }
    found
}

/// Open a file with the app for its kind, and note it in the recent files.
pub fn open_file(path: &Path) -> Result<(), String> {
    let mime = crate::mime::type_of(path);
    let Some(app) = opener_for(&mime) else {
        return Err(format!("No app is set to open {}.", crate::mime::describe(&mime)));
    };
    open_with(&app, &[path.to_path_buf()]);
    crate::recent::add(path, &mime);
    Ok(())
}

fn spawn(app: &App, mut words: Vec<String>) {
    if words.is_empty() {
        eprintln!("{} has no command to run", app.id);
        return;
    }
    if app.terminal {
        words.splice(0..0, ["valkyrie-terminal".to_string(), "--".to_string()]);
    }
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).stdin(Stdio::null());
    if !app.folder.is_empty() && Path::new(&app.folder).is_dir() {
        command.current_dir(&app.folder);
    }
    // Its own process group, so signals sent to the shell program do not reach it.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    match command.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("could not start {}: {e}", app.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nIcon=folder\n\
        Exec=\"/opt/my app/run\" --new-window %U\nKeywords=browse;folders;\n\n[Desktop Action New]\nName=Other\n";

    #[test]
    fn files_go_where_the_exec_line_says() {
        let app = |exec: &str| App { exec: exec.into(), name: "Viewer".into(), ..App::default() };
        let files = [PathBuf::from("/a b.png"), PathBuf::from("/c.png")];
        assert_eq!(commands_with(&app("view %F"), &files), [vec!["view", "/a b.png", "/c.png"]]);
        assert_eq!(commands_with(&app("view --one %u"), &files), [vec!["view", "--one", "/a b.png"], vec!["view", "--one", "/c.png"]]);
        assert_eq!(commands_with(&app("view"), &files[..1]), [vec!["view", "/a b.png"]]);
        assert_eq!(commands_with(&app("view --name %c %U"), &files[1..]), [vec!["view", "--name", "Viewer", "/c.png"]]);
    }

    #[test]
    fn reads_names_in_the_right_language() {
        let app = parse("files", FILE, &["de_DE".into(), "de".into()], &[]).unwrap();
        assert_eq!(app.name, "Dateien");
        assert_eq!(parse("files", FILE, &[], &[]).unwrap().name, "Files");
        assert_eq!(app.keywords, ["browse", "folders"]);
        assert!(app.shown);
    }

    #[test]
    fn the_command_follows_the_quoting_rules() {
        let app = parse("files", FILE, &[], &[]).unwrap();
        assert_eq!(command(&app), ["/opt/my app/run", "--new-window"]);
        let app = App { exec: r#"sh -c "echo \"hi\" 100%%" %i"#.into(), icon: "x".into(), ..App::default() };
        assert_eq!(command(&app), ["sh", "-c", "echo \"hi\" 100%", "--icon", "x"]);
    }

    #[test]
    fn hidden_and_other_desktops_are_left_out_of_menus() {
        let hidden = FILE.replace("Icon=folder", "NoDisplay=true");
        assert!(!parse("a", &hidden, &[], &[]).unwrap().shown);
        let only = FILE.replace("Icon=folder", "OnlyShowIn=KDE;");
        assert!(!parse("a", &only, &[], &["Valkyrie".into()]).unwrap().shown);
        assert!(parse("a", &only, &[], &["KDE".into()]).unwrap().shown);
        let not = FILE.replace("Icon=folder", "NotShowIn=Valkyrie;");
        assert!(!parse("a", &not, &[], &["Valkyrie".into()]).unwrap().shown);
        assert!(parse("a", &FILE.replace("Type=Application", "Type=Link"), &[], &[]).is_none());
    }

    #[test]
    fn launcher_icon_uses_its_desktop_entry_icon_file() {
        let dir = std::env::temp_dir().join(format!("valkyrie-desktop-icon-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let icon = dir.join("custom.svg");
        fs::write(&icon, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        let launcher = dir.join("example.desktop");
        fs::write(
            &launcher,
            format!("[Desktop Entry]\nType=Application\nName=Example\nIcon={}\nExec=true\n", icon.display()),
        )
        .unwrap();
        assert_eq!(icon_for_file(&launcher).as_deref(), Some(icon.to_string_lossy().as_ref()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_window_ids_find_their_app() {
        let apps = [App { id: "org.gimp.GIMP".into(), ..App::default() }, App { id: "kitty".into(), ..App::default() }];
        assert_eq!(find_in(&apps, "Kitty").unwrap().id, "kitty");
        assert_eq!(find_in(&apps, "gimp").unwrap().id, "org.gimp.GIMP");
        assert!(find_in(&apps, "imp").is_none());
    }
}
