//! Per-application window sizes, saved when the user finishes a manual resize.

use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
};

const MAX_APPS: usize = 256;
const MAX_DIMENSION: i32 = 16_384;

fn path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("odin/window-sizes.conf"))
}

fn valid_app_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 255 && !id.chars().any(char::is_control)
}

pub fn load() -> HashMap<String, (i32, i32)> {
    let Some(path) = path() else { return HashMap::new() };
    let Ok(text) = fs::read_to_string(path) else { return HashMap::new() };
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next()?;
            let width = fields.next()?.parse::<i32>().ok()?;
            let height = fields.next()?.parse::<i32>().ok()?;
            if fields.next().is_some() || !valid_app_id(id) || !(160..=MAX_DIMENSION).contains(&width)
                || !(100..=MAX_DIMENSION).contains(&height)
            {
                return None;
            }
            Some((id.to_string(), (width, height)))
        })
        .take(MAX_APPS)
        .collect()
}

pub fn save(sizes: &HashMap<String, (i32, i32)>) -> std::io::Result<()> {
    let Some(path) = path() else {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no user config directory"));
    };
    let parent = path.parent().expect("window size path has a parent");
    fs::create_dir_all(parent)?;

    let mut entries: Vec<_> = sizes.iter()
        .filter(|(id, (width, height))| valid_app_id(id)
            && (160..=MAX_DIMENSION).contains(width)
            && (100..=MAX_DIMENSION).contains(height))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries.truncate(MAX_APPS);

    let temporary = path.with_extension(format!("conf.{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&temporary)?;
        for (id, (width, height)) in entries {
            writeln!(file, "{id}\t{width}\t{height}")?;
        }
        file.sync_all()?;
        fs::rename(&temporary, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
