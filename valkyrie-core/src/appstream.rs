//! Reading AppStream catalogues: the lists of applications, with names, summaries, icons and
//! categories, that Arch (the `archlinux-appstream-data` package) and Flathub publish. The Store
//! is built on them.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use quick_xml::{events::Event, Reader};

/// One application from a catalogue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Component {
    /// The AppStream id, such as "org.gimp.GIMP" or "firefox.desktop".
    pub id: String,
    pub name: String,
    pub summary: String,
    /// Paragraphs and list items, one per line.
    pub description: String,
    /// The Arch package (`<pkgname>`), empty for Flathub.
    pub package: String,
    /// The Flatpak application id from `<bundle type="flatpak">`, empty for Arch.
    pub flatpak: String,
    /// An icon theme name (`<icon type="stock">`).
    pub icon_name: String,
    /// A picture shipped with the catalogue (`<icon type="cached">`), the largest up to 128 px.
    pub icon_file: Option<PathBuf>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    /// The desktop file it installs, without ".desktop", to open it afterwards.
    pub desktop_id: String,
    pub homepage: String,
    pub license: String,
    pub developer: String,
    /// A program for the terminal (`type="console-application"`), not one with a window.
    pub console: bool,
}

/// Read a catalogue file, plain or gzip-compressed.
pub fn read_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = String::new();
        flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_string(&mut text).ok()?;
        Some(text)
    } else {
        String::from_utf8(bytes).ok()
    }
}

/// Whether a component is an application a person would look for.
fn wanted_kind(kind: &str) -> bool {
    matches!(kind, "desktop-application" | "desktop" | "console-application")
}

/// Runs of spaces and line breaks inside a paragraph become one space.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An element that is open: its name and attributes.
struct Open {
    name: String,
    attrs: Vec<(String, String)>,
}

impl Open {
    fn attr(&self, key: &str) -> &str {
        self.attrs.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str())
    }
}

/// Parse a catalogue. Cached icons are looked for in `icons` (in folders such as "64x64");
/// `{origin}` in it is replaced with the catalogue's origin. Names and summaries are taken in
/// the first of `languages` that has them, else untranslated.
pub fn parse(xml: &str, icons: &Path, languages: &[String]) -> Vec<Component> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut origin = String::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut current: Option<Component> = None;
    // How good the language of the name and summary kept so far is (lower is better).
    let (mut name_rank, mut summary_rank) = (usize::MAX, usize::MAX);
    let mut cached: Vec<(u32, String)> = Vec::new();
    let mut text = String::new();

    let rank = |lang: &str| -> usize {
        if lang.is_empty() {
            languages.len()
        } else {
            languages.iter().position(|l| l == lang).unwrap_or(usize::MAX)
        }
    };

    loop {
        let event = match reader.read_event() {
            Ok(e) => e,
            Err(e) => {
                eprintln!("could not read the catalogue: {e}");
                break;
            }
        };
        match event {
            Event::Eof => break,
            Event::Start(start) => {
                let open = Open {
                    name: String::from_utf8_lossy(start.name().as_ref()).into_owned(),
                    attrs: start
                        .attributes()
                        .flatten()
                        .map(|a| {
                            (String::from_utf8_lossy(a.key.as_ref()).into_owned(), String::from_utf8_lossy(&a.value).into_owned())
                        })
                        .collect(),
                };
                if open.name == "components" {
                    origin = open.attr("origin").to_string();
                }
                if open.name == "component" && stack.len() == 1 {
                    let kind = open.attr("type");
                    current = wanted_kind(kind).then(|| Component { console: kind == "console-application", ..Component::default() });
                    name_rank = usize::MAX;
                    summary_rank = usize::MAX;
                    cached.clear();
                }
                stack.push(open);
                text.clear();
            }
            Event::Text(t) => {
                if let Ok(t) = t.decode() {
                    text.push_str(&t);
                }
            }
            Event::CData(t) => text.push_str(&String::from_utf8_lossy(&t)),
            Event::GeneralRef(r) => {
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    text.push(c);
                } else if let Ok(name) = r.decode() {
                    text.push_str(match name.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    });
                }
            }
            Event::End(_) => {
                let Some(open) = stack.pop() else { continue };
                let value = text.trim().to_string();
                text.clear();
                let depth = stack.len();
                if open.name == "component" && depth == 1 {
                    if let Some(mut component) = current.take() {
                        component.icon_file = best_icon(&cached, icons, &origin);
                        if !component.name.is_empty() && (!component.package.is_empty() || !component.flatpak.is_empty()) {
                            out.push(component);
                        }
                    }
                    continue;
                }
                let Some(component) = current.as_mut() else { continue };
                // Anything inside a translated element (other than names and summaries) is skipped.
                if stack.iter().any(|o| !o.attr("xml:lang").is_empty()) {
                    continue;
                }
                let lang = open.attr("xml:lang");
                let parent = stack.last().map_or("", |o| o.name.as_str());
                let in_component = depth == 2;
                let in_description = stack.iter().any(|o| o.name == "description");
                match open.name.as_str() {
                    "id" if in_component => component.id = value,
                    "name" if in_component => {
                        let r = rank(lang);
                        if r != usize::MAX && r <= name_rank {
                            component.name = value;
                            name_rank = r;
                        }
                    }
                    "summary" if in_component => {
                        let r = rank(lang);
                        if r != usize::MAX && r <= summary_rank {
                            component.summary = value;
                            summary_rank = r;
                        }
                    }
                    "pkgname" if in_component => component.package = value,
                    // app/org.example.App/x86_64/stable
                    "bundle" if in_component && open.attr("type") == "flatpak" => {
                        component.flatpak = value.split('/').nth(1).unwrap_or("").to_string();
                    }
                    "launchable" if in_component && component.desktop_id.is_empty() => {
                        component.desktop_id = value.trim_end_matches(".desktop").to_string();
                    }
                    "icon" if in_component => match open.attr("type") {
                        "stock" => component.icon_name = value,
                        "cached" => cached.push((open.attr("width").parse().unwrap_or(64), value)),
                        _ => {}
                    },
                    "category" if parent == "categories" => component.categories.push(value),
                    "keyword" if parent == "keywords" && lang.is_empty() => component.keywords.push(value),
                    "url" if in_component && open.attr("type") == "homepage" => component.homepage = value,
                    "project_license" if in_component => component.license = value,
                    "developer_name" if in_component && lang.is_empty() => component.developer = value,
                    "name" if parent == "developer" && lang.is_empty() => component.developer = value,
                    "p" | "li" if in_description && lang.is_empty() && !value.is_empty() => {
                        // A blank line between paragraphs; list items one under the other.
                        if !component.description.is_empty() {
                            component.description.push_str(if open.name == "li" { "\n" } else { "\n\n" });
                        }
                        if open.name == "li" {
                            component.description.push_str("• ");
                        }
                        component.description.push_str(&collapse(&value));
                    }
                    _ => {}
                }
            }
            // `<x/>` has no text: nothing in it is needed.
            _ => {}
        }
    }
    out
}

/// The largest cached picture up to 128 px (else the smallest larger one) that exists.
fn best_icon(cached: &[(u32, String)], icons: &Path, origin: &str) -> Option<PathBuf> {
    let base = PathBuf::from(icons.to_string_lossy().replace("{origin}", origin));
    let mut sizes = cached.to_vec();
    sizes.sort();
    let small = sizes.iter().rev().filter(|(s, _)| *s <= 128);
    let large = sizes.iter().filter(|(s, _)| *s > 128);
    small.chain(large).map(|(s, file)| base.join(format!("{s}x{s}")).join(file)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<components version="1.0" origin="archlinux-arch-extra">
<component type="desktop-application">
  <id>org.gimp.GIMP</id>
  <name>GNU Image Manipulation Program</name>
  <name xml:lang="de">GNU-Bildbearbeitung</name>
  <summary>Create images &amp; edit photographs</summary>
  <summary xml:lang="fr">Créer des images</summary>
  <description>
    <p>GIMP is an
      image editor.</p>
    <p xml:lang="de">GIMP ist ein Bildeditor.</p>
    <ul><li>Layers</li><li xml:lang="de">Ebenen</li></ul>
  </description>
  <pkgname>gimp</pkgname>
  <launchable type="desktop-id">gimp.desktop</launchable>
  <icon type="cached" width="64" height="64">gimp_gimp.png</icon>
  <icon type="stock">gimp</icon>
  <categories><category>Graphics</category><category>2DGraphics</category></categories>
  <keywords><keyword>photo</keyword><keyword xml:lang="de">Foto</keyword></keywords>
  <url type="homepage">https://www.gimp.org/</url>
  <developer><name>The GIMP Team</name></developer>
  <project_license>GPL-3.0+</project_license>
</component>
<component type="addon"><id>plugin</id><name>Plugin</name><pkgname>x</pkgname></component>
<component type="desktop-application">
  <id>com.spotify.Client</id>
  <name>Spotify</name>
  <summary>Online music streaming service</summary>
  <bundle type="flatpak" runtime="org.freedesktop.Platform/x86_64/24.08">app/com.spotify.Client/x86_64/stable</bundle>
</component>
<component type="desktop-application"><id>nothing.to.install</id><name>No package</name></component>
</components>"#;

    #[test]
    fn reads_applications_and_skips_the_rest() {
        let found = parse(XML, Path::new("/nonexistent/{origin}"), &[]);
        assert_eq!(found.len(), 2);
        let gimp = &found[0];
        assert_eq!(gimp.name, "GNU Image Manipulation Program");
        assert_eq!(gimp.summary, "Create images & edit photographs");
        assert_eq!(gimp.description, "GIMP is an image editor.\n• Layers");
        assert!(!gimp.console);
        assert_eq!(gimp.package, "gimp");
        assert_eq!(gimp.desktop_id, "gimp");
        assert_eq!(gimp.icon_name, "gimp");
        assert_eq!(gimp.categories, ["Graphics", "2DGraphics"]);
        assert_eq!(gimp.keywords, ["photo"]);
        assert_eq!(gimp.homepage, "https://www.gimp.org/");
        assert_eq!(gimp.developer, "The GIMP Team");
        assert_eq!(gimp.license, "GPL-3.0+");
        assert_eq!(found[1].flatpak, "com.spotify.Client");
        assert!(found[1].package.is_empty());
    }

    #[test]
    fn names_follow_the_language() {
        let found = parse(XML, Path::new("/nonexistent"), &["de".to_string()]);
        assert_eq!(found[0].name, "GNU-Bildbearbeitung");
        // No German summary: the untranslated one.
        assert_eq!(found[0].summary, "Create images & edit photographs");
        assert_eq!(found[0].description, "GIMP is an image editor.\n• Layers");
    }

    #[test]
    fn cached_icons_are_found_by_size() {
        let dir = std::env::temp_dir().join(format!("valkyrie-appstream-{}", std::process::id()));
        let folder = dir.join("archlinux-arch-extra/64x64");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("gimp_gimp.png"), b"x").unwrap();
        let found = parse(XML, &dir.join("{origin}"), &[]);
        assert_eq!(found[0].icon_file.as_deref(), Some(folder.join("gimp_gimp.png").as_path()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn gzip_files_are_read() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("valkyrie-appstream-{}.xml.gz", std::process::id()));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(XML.as_bytes()).unwrap();
        std::fs::write(&path, gz.finish().unwrap()).unwrap();
        assert_eq!(read_file(&path).as_deref(), Some(XML));
        let _ = std::fs::remove_file(path);
    }
}
