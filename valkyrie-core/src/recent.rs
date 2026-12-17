//! The recently used files list (`recently-used.xbel`), which GTK and KDE programs share and
//! Quick Search shows. Files adds what it opens.

use std::{fs, path::PathBuf};

use crate::fileops;

fn list_file() -> PathBuf {
    crate::dirs::data().join("recently-used.xbel")
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\" \
    xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" \
    xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n";

/// How many entries are kept.
const KEEP: usize = 300;

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn utc_now() -> String {
    // SAFETY: time() with a null pointer only returns the time; gmtime_r writes only into the
    // tm it is given, which is plain data.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&now, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// The list with `href` put first (taken out of where it was), at most `KEEP` long.
pub fn with_entry(xml: &str, href: &str, mime: &str, app: &str, exec: &str, now: &str) -> String {
    let wanted = format!("href=\"{}\"", xml_escape(href));
    let mut entries: Vec<&str> = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<bookmark ") {
        let Some(end) = rest[start..].find("</bookmark>") else { break };
        let entry = &rest[start..start + end + "</bookmark>".len()];
        if !entry.contains(&wanted) {
            entries.push(entry);
        }
        rest = &rest[start + end..];
    }
    let new = format!(
        "<bookmark {wanted} added=\"{now}\" modified=\"{now}\" visited=\"{now}\">\n    <info>\n      \
         <metadata owner=\"http://freedesktop.org\">\n        <mime:mime-type type=\"{}\"/>\n        \
         <bookmark:applications>\n          <bookmark:application name=\"{}\" exec=\"{}\" modified=\"{now}\" count=\"1\"/>\n        \
         </bookmark:applications>\n      </metadata>\n    </info>\n  </bookmark>",
        xml_escape(mime),
        xml_escape(app),
        xml_escape(exec)
    );
    let mut out = String::from(HEAD);
    // The newest entries are the last ones, as GTK writes them.
    let skip = (entries.len() + 1).saturating_sub(KEEP);
    for entry in entries.iter().skip(skip) {
        out.push_str("  ");
        out.push_str(entry);
        out.push('\n');
    }
    out.push_str("  ");
    out.push_str(&new);
    out.push_str("\n</xbel>\n");
    out
}

/// Note that a file was opened.
pub fn add(path: &std::path::Path, mime: &str) {
    if crate::vaults::is_private_path(path) { return; }
    let file = list_file();
    let xml = fs::read_to_string(&file).unwrap_or_default();
    let text = with_entry(&xml, &fileops::file_uri(path), mime, "Files", "'valkyrie-files %u'", &utc_now());
    let temporary = file.with_extension("xbel.new");
    let result = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, &file));
    if let Err(e) = result {
        eprintln!("could not add to the recent files: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_moves_to_the_end_and_others_stay() {
        let first = with_entry("", "file:///a", "text/plain", "Files", "x", "T1");
        let second = with_entry(&first, "file:///b&c", "text/plain", "Files", "x", "T2");
        let third = with_entry(&second, "file:///a", "text/plain", "Files", "x", "T3");
        assert_eq!(third.matches("<bookmark ").count(), 2);
        assert!(third.find("file:///b&amp;c").unwrap() < third.find("file:///a").unwrap());
        assert!(third.contains("modified=\"T3\""));
        assert!(third.ends_with("</xbel>\n"));
    }
}
