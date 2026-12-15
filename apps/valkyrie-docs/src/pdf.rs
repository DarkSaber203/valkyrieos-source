//! PDF files through poppler-cpp (`shim.cpp`), and their outline through poppler's `pdftohtml`.
//!
//! A [`Pdf`] is not shared between threads: the reader keeps it on its own worker thread.

use std::{
    ffi::{c_char, c_int, c_uchar, c_void, CStr, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::Command,
};

use crate::doc::{Entry, Rect, Word};

#[repr(C)]
struct RawDoc {
    _private: [u8; 0],
}

extern "C" {
    fn forseti_open(path: *const c_char, password: *const c_char, out: *mut *mut RawDoc) -> c_int;
    fn forseti_close(doc: *mut RawDoc);
    fn forseti_free(p: *mut c_void);
    fn forseti_pages(doc: *mut RawDoc) -> c_int;
    fn forseti_title(doc: *mut RawDoc, len: *mut usize) -> *mut c_char;
    fn forseti_page_size(doc: *mut RawDoc, index: c_int, width: *mut f64, height: *mut f64) -> c_int;
    fn forseti_label(doc: *mut RawDoc, index: c_int, len: *mut usize) -> *mut c_char;
    fn forseti_render(doc: *mut RawDoc, index: c_int, dpi: f64, degrees: c_int, width: *mut c_int, height: *mut c_int) -> *mut c_uchar;
    fn forseti_words(doc: *mut RawDoc, index: c_int, len: *mut usize) -> *mut c_char;
    fn forseti_search(doc: *mut RawDoc, index: c_int, query: *const c_char, match_case: c_int, len: *mut usize) -> *mut c_char;
}

#[derive(Debug, PartialEq)]
pub enum OpenError {
    /// Encrypted: ask for the password (again).
    Password,
    Unreadable,
}

pub struct Pdf {
    raw: *mut RawDoc,
}

// The document moves to the worker thread once and is only used there.
unsafe impl Send for Pdf {}

impl Drop for Pdf {
    fn drop(&mut self) {
        // SAFETY: raw came from forseti_open and is closed once.
        unsafe { forseti_close(self.raw) }
    }
}

/// Takes a string the shim allocated.
fn take(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the shim hands out NUL-terminated strings from malloc.
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { forseti_free(ptr.cast()) };
    Some(s)
}

fn rects(lines: &str) -> impl Iterator<Item = (Rect, Option<&str>)> {
    lines.lines().filter_map(|line| {
        let mut parts = line.splitn(5, '\t');
        let mut num = || parts.next()?.trim().parse::<f32>().ok();
        let rect = Rect { x: num()?, y: num()?, w: num()?, h: num()? };
        Some((rect, parts.next()))
    })
}

fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

impl Pdf {
    pub fn open(path: &Path, password: Option<&str>) -> Result<Self, OpenError> {
        let path = c_path(path).ok_or(OpenError::Unreadable)?;
        let password = CString::new(password.unwrap_or("")).map_err(|_| OpenError::Password)?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: both strings live through the call; raw is written on success.
        match unsafe { forseti_open(path.as_ptr(), password.as_ptr(), &mut raw) } {
            0 if !raw.is_null() => Ok(Self { raw }),
            1 => Err(OpenError::Password),
            _ => Err(OpenError::Unreadable),
        }
    }

    pub fn pages(&self) -> usize {
        // SAFETY: a live document.
        unsafe { forseti_pages(self.raw) }.max(0) as usize
    }

    pub fn title(&self) -> Option<String> {
        let mut len = 0;
        take(unsafe { forseti_title(self.raw, &mut len) }).filter(|t| !t.trim().is_empty())
    }

    /// Width and height in points, as the page is shown.
    pub fn size(&self, page: usize) -> (f32, f32) {
        let (mut w, mut h) = (0.0, 0.0);
        // SAFETY: a live document; the shim checks the index.
        if unsafe { forseti_page_size(self.raw, page as c_int, &mut w, &mut h) } == 1 && w > 0.0 && h > 0.0 {
            (w as f32, h as f32)
        } else {
            (612.0, 792.0)
        }
    }

    pub fn label(&self, page: usize) -> Option<String> {
        let mut len = 0;
        take(unsafe { forseti_label(self.raw, page as c_int, &mut len) }).filter(|l| !l.is_empty())
    }

    /// The page drawn at `dpi` and turned by `degrees`: width, height and RGBA bytes.
    pub fn render(&self, page: usize, dpi: f32, degrees: u16) -> Option<(u32, u32, Vec<u8>)> {
        let (mut w, mut h) = (0, 0);
        // SAFETY: a live document; the result is w * h * 4 bytes from malloc.
        let ptr = unsafe { forseti_render(self.raw, page as c_int, dpi as f64, degrees as c_int, &mut w, &mut h) };
        if ptr.is_null() || w <= 0 || h <= 0 {
            return None;
        }
        let len = w as usize * h as usize * 4;
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        unsafe { forseti_free(ptr.cast()) };
        Some((w as u32, h as u32, bytes))
    }

    /// The words of a page, in reading order, in points from its top left.
    pub fn words(&self, page: usize) -> Vec<Word> {
        let mut len = 0;
        let Some(lines) = take(unsafe { forseti_words(self.raw, page as c_int, &mut len) }) else {
            return Vec::new();
        };
        rects(&lines)
            .filter_map(|(rect, text)| Some(Word { rect, text: text?.to_string() }))
            .filter(|w| !w.text.trim().is_empty())
            .collect()
    }

    /// Where `query` is on a page. Case is ignored unless the query has capitals.
    pub fn search(&self, page: usize, query: &str) -> Vec<Rect> {
        let Ok(q) = CString::new(query) else { return Vec::new() };
        let match_case = query.chars().any(char::is_uppercase) as c_int;
        let mut len = 0;
        let Some(lines) = take(unsafe { forseti_search(self.raw, page as c_int, q.as_ptr(), match_case, &mut len) }) else {
            return Vec::new();
        };
        rects(&lines).map(|(rect, _)| rect).collect()
    }
}

/// The document's outline (bookmarks the author made), read with poppler's `pdftohtml`, which
/// gives each entry's page. Empty when there is none or the tool is missing.
pub fn outline(path: &Path, password: Option<&str>) -> Vec<Entry> {
    let mut command = Command::new("pdftohtml");
    command.args(["-xml", "-i", "-q", "-stdout", "-f", "1", "-l", "1", "-nodrm"]);
    if let Some(pw) = password {
        command.args(["-upw", pw]);
    }
    command.arg("--").arg(path);
    match command.stderr(std::process::Stdio::null()).output() {
        Ok(out) if out.status.success() => parse_outline(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

/// Reads `<outline><item page="3">Title</item><outline>…</outline></outline>`.
pub fn parse_outline(xml: &str) -> Vec<Entry> {
    use quick_xml::{events::Event, Reader};
    let Some(start) = xml.find("<outline") else { return Vec::new() };
    let mut reader = Reader::from_str(&xml[start..]);
    let mut entries = Vec::new();
    let mut depth = 0usize;
    let mut page: Option<usize> = None;
    let mut title = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"outline" => depth += 1,
            Ok(Event::End(e)) if e.name().as_ref() == b"outline" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Start(e)) if e.name().as_ref() == b"item" => {
                title.clear();
                page = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"page")
                    .and_then(|a| String::from_utf8_lossy(&a.value).parse::<usize>().ok());
            }
            Ok(Event::Text(t)) => {
                if let Ok(s) = t.decode() {
                    title.push_str(&quick_xml::escape::unescape(&s).map(|c| c.into_owned()).unwrap_or(s.into_owned()));
                }
            }
            Ok(Event::GeneralRef(r)) => {
                // &amp; and friends inside a title.
                let name = String::from_utf8_lossy(r.as_ref()).into_owned();
                title.push_str(match name.as_str() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                });
            }
            Ok(Event::End(e)) if e.name().as_ref() == b"item" => {
                let text = title.split_whitespace().collect::<Vec<_>>().join(" ");
                if let Some(p) = page.filter(|p| *p >= 1) {
                    if !text.is_empty() {
                        entries.push(Entry { title: text, page: p - 1, depth: depth.saturating_sub(1), block: 0 });
                    }
                }
                page = None;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "/usr/share/doc/ghostscript/GS9_Color_Management.pdf";

    #[test]
    fn outlines_keep_their_pages_and_nesting() {
        let xml = r#"<?xml version="1.0"?><pdf2xml><page number="1"></page>
<outline><item page="2">Introduction</item><item page="6">Usage &amp; more</item>
<outline><item page="11">Output Intents</item></outline><item page="22">Details</item></outline></pdf2xml>"#;
        let entries = parse_outline(xml);
        let got: Vec<(&str, usize, usize)> = entries.iter().map(|e| (e.title.as_str(), e.page, e.depth)).collect();
        assert_eq!(
            got,
            vec![("Introduction", 1, 0), ("Usage & more", 5, 0), ("Output Intents", 10, 1), ("Details", 21, 0)]
        );
    }

    #[test]
    fn a_pdf_opens_draws_and_finds_its_words() {
        let path = Path::new(SAMPLE);
        if !path.exists() {
            eprintln!("skipped: {SAMPLE} is not installed");
            return;
        }
        let pdf = Pdf::open(path, None).expect("the sample opens");
        assert_eq!(pdf.pages(), 42);
        let (w, h) = pdf.size(0);
        assert!(w > 500.0 && h > 700.0, "a letter or A4 page: {w}×{h}");
        let (pw, ph, pixels) = pdf.render(0, 72.0, 0).expect("page 1 draws");
        assert_eq!((pw, ph), (w.round() as u32, h.round() as u32));
        assert_eq!(pixels.len(), (pw * ph * 4) as usize);
        let (tw, th, _) = pdf.render(0, 72.0, 90).unwrap();
        assert_eq!((tw, th), (ph, pw), "turned a quarter");

        let words = pdf.words(1);
        assert!(words.len() > 50);
        // A word's box is in points from the top left: the pixels under it are not all white.
        let word = words.iter().find(|w| w.text.len() > 4).unwrap();
        let (_, _, page2) = pdf.render(1, 72.0, 0).unwrap();
        let dark = (word.rect.y as u32..(word.rect.y + word.rect.h) as u32)
            .flat_map(|y| (word.rect.x as u32..(word.rect.x + word.rect.w) as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| page2[((y * pw + x) * 4) as usize] < 128)
            .count();
        assert!(dark > 5, "ink under {:?}", word);

        // Turned a quarter, the word is where Rect::turned says.
        let (rw, _, turned) = pdf.render(1, 72.0, 90).unwrap();
        let t = word.rect.turned(90, w, h);
        let dark_turned = (t.y as u32..(t.y + t.h) as u32)
            .flat_map(|y| (t.x as u32..(t.x + t.w) as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| turned[((y * rw + x) * 4) as usize] < 128)
            .count();
        assert!(dark_turned > 5, "ink under the turned {:?}", t);

        let found = pdf.search(1, &word.text.to_lowercase());
        assert!(found.iter().any(|r| (r.x - word.rect.x).abs() < 3.0 && (r.y - word.rect.y).abs() < 3.0), "{found:?} {word:?}");
        assert_eq!(Pdf::open(Path::new("/nonexistent.pdf"), None).err(), Some(OpenError::Unreadable));
        assert!(outline(path, None).len() > 10);
    }
}
