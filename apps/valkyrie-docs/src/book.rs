//! Reflowed books: EPUB chapters and Markdown files, as the headings, paragraphs, lists, quotes
//! and code blocks of `valkyrie_core::markdown`. Pictures, tables and the book's own styles are
//! not shown; the text flows in the reader's own column.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use quick_xml::{events::Event, Reader};
use valkyrie_core::markdown::{self, Block, Span};

use crate::{comic::unpack, doc::Entry};

#[derive(Clone, Debug, Default)]
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    pub title: Option<String>,
    pub chapters: Vec<Chapter>,
}

impl Book {
    /// Chapters, and the headings inside a single-chapter book (a Markdown file).
    pub fn outline(&self) -> Vec<Entry> {
        if self.chapters.len() > 1 {
            return self
                .chapters
                .iter()
                .enumerate()
                .map(|(i, c)| Entry { title: c.title.clone(), page: i, depth: 0, block: 0 })
                .collect();
        }
        let Some(only) = self.chapters.first() else { return Vec::new() };
        only.blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                Block::Heading(level, spans) => Some(Entry {
                    title: plain(spans),
                    page: 0,
                    depth: (*level as usize).saturating_sub(1).min(3),
                    block: i,
                }),
                _ => None,
            })
            .collect()
    }

    /// Every block holding `query` (case ignored unless it has capitals): chapter and block.
    pub fn find(&self, query: &str) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        if query.is_empty() {
            return found;
        }
        for (c, chapter) in self.chapters.iter().enumerate() {
            for (b, block) in chapter.blocks.iter().enumerate() {
                if matches(&block_text(block), query) {
                    found.push((c, b));
                }
            }
        }
        found
    }
}

pub fn matches(text: &str, query: &str) -> bool {
    if query.chars().any(char::is_uppercase) {
        text.contains(query)
    } else {
        text.to_lowercase().contains(&query.to_lowercase())
    }
}

pub fn plain(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| match s {
            Span::Text(t) | Span::Bold(t) | Span::Italic(t) | Span::Code(t) => t.as_str(),
            Span::Link { text, .. } => text.as_str(),
        })
        .collect()
}

pub fn block_text(block: &Block) -> String {
    match block {
        Block::Heading(_, s) | Block::Paragraph(s) | Block::Quote(s) | Block::Numbered(_, s) => plain(s),
        Block::Bullet { spans, .. } => plain(spans),
        Block::Code(c) => c.clone(),
        Block::Rule | Block::Blank => String::new(),
    }
}

pub fn open_markdown(path: &Path) -> Result<Book, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let blocks = markdown::parse(&text);
    let title = blocks.iter().find_map(|b| match b {
        Block::Heading(_, s) => Some(plain(s)),
        _ => None,
    });
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Book { title: title.clone().or(Some(name.clone())), chapters: vec![Chapter { title: title.unwrap_or(name), blocks }] })
}

fn attr(e: &quick_xml::events::BytesStart, name: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
}

/// `%20` and friends in a book's links to its own files.
fn unpercent(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&href[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Stays inside `root`: a book's file names come from the book.
fn inside(root: &Path, base: &Path, href: &str) -> Option<PathBuf> {
    let href = unpercent(href.split('#').next().unwrap_or(""));
    let mut path = base.to_path_buf();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if !path.pop() {
                    return None;
                }
            }
            p => path.push(p),
        }
    }
    let full = root.join(&path);
    full.starts_with(root).then_some(full)
}

pub fn open_epub(path: &Path) -> Result<Book, String> {
    let unpacked = unpack(path)?;
    let root = unpacked.dir.clone();
    let container = std::fs::read_to_string(root.join("META-INF/container.xml"))
        .map_err(|_| "This is not an EPUB book (it has no META-INF/container.xml).".to_string())?;
    let mut reader = Reader::from_str(&container);
    let mut opf_href = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.local_name().as_ref() == b"rootfile" => {
                opf_href = attr(&e, b"full-path");
                break;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let opf_href = opf_href.ok_or("The book does not say where its contents are.")?;
    let opf_path = inside(&root, Path::new(""), &opf_href).ok_or("The book's contents are outside it.")?;
    let opf = std::fs::read_to_string(&opf_path).map_err(|e| e.to_string())?;
    let opf_dir = opf_path.parent().unwrap_or(&root).strip_prefix(&root).unwrap_or(Path::new("")).to_path_buf();

    let mut manifest: HashMap<String, String> = HashMap::new();
    let mut spine: Vec<String> = Vec::new();
    let mut title: Option<String> = None;
    let mut in_title = false;
    let mut reader = Reader::from_str(&opf);
    reader.config_mut().check_end_names = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"item" => {
                    if let (Some(id), Some(href)) = (attr(&e, b"id"), attr(&e, b"href")) {
                        manifest.insert(id, href);
                    }
                }
                b"itemref" => {
                    if attr(&e, b"linear").as_deref() != Some("no") {
                        if let Some(id) = attr(&e, b"idref") {
                            spine.push(id);
                        }
                    }
                }
                b"title" if title.is_none() => in_title = true,
                _ => {}
            },
            Ok(Event::Text(t)) if in_title => {
                let s = t.decode().map(|c| c.into_owned()).unwrap_or_default();
                title = Some(s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty());
            }
            Ok(Event::End(_)) => in_title = false,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let mut chapters = Vec::new();
    for id in &spine {
        let Some(href) = manifest.get(id) else { continue };
        let Some(file) = inside(&root, &opf_dir, href) else { continue };
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let blocks = xhtml_blocks(&String::from_utf8_lossy(&bytes));
        if blocks.iter().all(|b| matches!(b, Block::Blank | Block::Rule)) {
            continue;
        }
        let heading = blocks.iter().find_map(|b| match b {
            Block::Heading(_, s) => Some(plain(s)).filter(|t| !t.trim().is_empty()),
            _ => None,
        });
        let title = heading.unwrap_or_else(|| format!("Part {}", chapters.len() + 1));
        chapters.push(Chapter { title, blocks });
    }
    if chapters.is_empty() {
        return Err("The book has no text this reader can show.".into());
    }
    Ok(Book { title, chapters })
}

fn entity(name: &str) -> Option<String> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => num.parse().ok(),
        }?;
        return char::from_u32(code).map(String::from);
    }
    Some(
        match name {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" | "rsquo" => "’",
            "lsquo" => "‘",
            "ldquo" => "“",
            "rdquo" => "”",
            "nbsp" => "\u{a0}",
            "mdash" => "—",
            "ndash" => "–",
            "hellip" => "…",
            "copy" => "©",
            "shy" => "",
            _ => return None,
        }
        .to_string(),
    )
}

/// Turns a chapter's XHTML into blocks.
pub fn xhtml_blocks(xhtml: &str) -> Vec<Block> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Para,
        Heading(u8),
        Item(usize),
        Quote,
    }
    struct State {
        blocks: Vec<Block>,
        spans: Vec<Span>,
        kind: Kind,
        bold: usize,
        italic: usize,
        code: usize,
        pre: Option<String>,
        lists: usize,
        quotes: usize,
        skip: usize,
    }
    impl State {
        fn text(&mut self, s: &str) {
            if self.skip > 0 {
                return;
            }
            if let Some(pre) = &mut self.pre {
                pre.push_str(s);
                return;
            }
            let mut t: String = s.chars().map(|c| if c.is_whitespace() && c != '\u{a0}' { ' ' } else { c }).collect();
            while t.contains("  ") {
                t = t.replace("  ", " ");
            }
            if t.is_empty() {
                return;
            }
            let span = if self.code > 0 {
                Span::Code(t)
            } else if self.bold > 0 {
                Span::Bold(t)
            } else if self.italic > 0 {
                Span::Italic(t)
            } else {
                Span::Text(t)
            };
            match (self.spans.last_mut(), &span) {
                (Some(Span::Text(a)), Span::Text(b)) | (Some(Span::Bold(a)), Span::Bold(b)) | (Some(Span::Italic(a)), Span::Italic(b)) => {
                    a.push_str(b)
                }
                _ => self.spans.push(span),
            }
        }
        fn flush(&mut self) {
            if self.skip > 0 {
                return;
            }
            let mut spans = std::mem::take(&mut self.spans);
            // Trim the paragraph's ends.
            if let Some(Span::Text(t) | Span::Bold(t) | Span::Italic(t)) = spans.first_mut() {
                *t = t.trim_start().to_string();
            }
            if let Some(Span::Text(t) | Span::Bold(t) | Span::Italic(t)) = spans.last_mut() {
                *t = t.trim_end().to_string();
            }
            spans.retain(|s| !matches!(s, Span::Text(t) | Span::Bold(t) | Span::Italic(t) if t.is_empty()));
            if spans.is_empty() || plain(&spans).trim().is_empty() {
                return;
            }
            let kind = if self.quotes > 0 && self.kind == Kind::Para { Kind::Quote } else { self.kind };
            self.blocks.push(match kind {
                Kind::Heading(n) => Block::Heading(n, spans),
                Kind::Item(depth) => Block::Bullet { depth, task: None, spans },
                Kind::Quote => Block::Quote(spans),
                Kind::Para => Block::Paragraph(spans),
            });
        }
    }
    let mut st = State {
        blocks: Vec::new(),
        spans: Vec::new(),
        kind: Kind::Para,
        bold: 0,
        italic: 0,
        code: 0,
        pre: None,
        lists: 0,
        quotes: 0,
        skip: 0,
    };
    let mut reader = Reader::from_str(xhtml);
    reader.config_mut().check_end_names = false;
    let block_tag = |n: &[u8]| {
        matches!(
            n,
            b"p" | b"div" | b"section" | b"article" | b"body" | b"tr" | b"dt" | b"dd" | b"figcaption" | b"header" | b"footer" | b"aside" | b"table" | b"td" | b"th"
        )
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                match name.as_slice() {
                    b"head" | b"script" | b"style" | b"svg" => st.skip += 1,
                    b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" => {
                        st.flush();
                        st.kind = Kind::Heading(name[1] - b'0');
                    }
                    b"li" => {
                        st.flush();
                        st.kind = Kind::Item(st.lists.saturating_sub(1));
                    }
                    b"ul" | b"ol" => {
                        st.flush();
                        st.lists += 1;
                    }
                    b"blockquote" => {
                        st.flush();
                        st.quotes += 1;
                    }
                    b"pre" => {
                        st.flush();
                        st.pre = Some(String::new());
                    }
                    b"b" | b"strong" => st.bold += 1,
                    b"i" | b"em" | b"cite" => st.italic += 1,
                    b"code" | b"tt" | b"kbd" => st.code += 1,
                    n if block_tag(n) => {
                        st.flush();
                        st.kind = Kind::Para;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => match e.local_name().as_ref().to_ascii_lowercase().as_slice() {
                b"br" => st.flush(),
                b"hr" => {
                    st.flush();
                    if st.skip == 0 {
                        st.blocks.push(Block::Rule);
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                match name.as_slice() {
                    b"head" | b"script" | b"style" | b"svg" => st.skip = st.skip.saturating_sub(1),
                    b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" | b"li" => {
                        st.flush();
                        st.kind = Kind::Para;
                    }
                    b"ul" | b"ol" => {
                        st.flush();
                        st.lists = st.lists.saturating_sub(1);
                    }
                    b"blockquote" => {
                        st.flush();
                        st.quotes = st.quotes.saturating_sub(1);
                    }
                    b"pre" => {
                        if let Some(code) = st.pre.take() {
                            if st.skip == 0 && !code.trim().is_empty() {
                                st.blocks.push(Block::Code(code.trim_matches('\n').to_string()));
                            }
                        }
                    }
                    b"b" | b"strong" => st.bold = st.bold.saturating_sub(1),
                    b"i" | b"em" | b"cite" => st.italic = st.italic.saturating_sub(1),
                    b"code" | b"tt" | b"kbd" => st.code = st.code.saturating_sub(1),
                    n if block_tag(n) => st.flush(),
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                let s = t.decode().map(|c| c.into_owned()).unwrap_or_default();
                st.text(&s);
            }
            Ok(Event::CData(t)) => st.text(&String::from_utf8_lossy(&t)),
            Ok(Event::GeneralRef(r)) => {
                let name = String::from_utf8_lossy(r.as_ref()).into_owned();
                if let Some(s) = entity(&name) {
                    st.text(&s);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    st.flush();
    st.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters_become_headings_paragraphs_and_lists() {
        let xhtml = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Ignored</title><style>p{}</style></head>
<body><h1>Chapter&#160;One</h1>
<p>It was a <em>dark</em> and <b>stormy</b>   night&hellip; &amp; then</p>
<ul><li>first</li><li>second <code>x()</code></li></ul>
<blockquote><p>Quoted.</p></blockquote><hr/><pre>let a = 1;
let b = 2;</pre><p>Line one<br/>line two</p></body></html>"#;
        let blocks = xhtml_blocks(xhtml);
        assert_eq!(blocks[0], Block::Heading(1, vec![Span::Text("Chapter\u{a0}One".into())]));
        assert_eq!(
            blocks[1],
            Block::Paragraph(vec![
                Span::Text("It was a ".into()),
                Span::Italic("dark".into()),
                Span::Text(" and ".into()),
                Span::Bold("stormy".into()),
                Span::Text(" night… & then".into()),
            ])
        );
        assert_eq!(blocks[2], Block::Bullet { depth: 0, task: None, spans: vec![Span::Text("first".into())] });
        assert_eq!(
            blocks[3],
            Block::Bullet { depth: 0, task: None, spans: vec![Span::Text("second ".into()), Span::Code("x()".into())] }
        );
        assert_eq!(blocks[4], Block::Quote(vec![Span::Text("Quoted.".into())]));
        assert_eq!(blocks[5], Block::Rule);
        assert_eq!(blocks[6], Block::Code("let a = 1;\nlet b = 2;".into()));
        assert_eq!(blocks[7], Block::Paragraph(vec![Span::Text("Line one".into())]));
        assert_eq!(blocks[8], Block::Paragraph(vec![Span::Text("line two".into())]));
        assert_eq!(blocks.len(), 9);
    }

    #[test]
    fn an_epub_opens_in_spine_order() {
        let dir = std::env::temp_dir().join(format!("forseti-epub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in/META-INF")).unwrap();
        std::fs::create_dir_all(dir.join("in/OEBPS/text")).unwrap();
        std::fs::write(dir.join("in/mimetype"), "application/epub+zip").unwrap();
        std::fs::write(
            dir.join("in/META-INF/container.xml"),
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("in/OEBPS/content.opf"),
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>The   Test Book</dc:title></metadata>
<manifest><item id="b" href="text/two%20words.xhtml" media-type="application/xhtml+xml"/><item id="a" href="text/one.xhtml" media-type="application/xhtml+xml"/><item id="bad" href="../../../etc/passwd" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="bad"/><itemref idref="b"/></spine></package>"#,
        )
        .unwrap();
        std::fs::write(dir.join("in/OEBPS/text/one.xhtml"), "<html><body><h2>Beginning</h2><p>Once upon a time.</p></body></html>").unwrap();
        std::fs::write(dir.join("in/OEBPS/text/two words.xhtml"), "<html><body><p>No heading here, the end.</p></body></html>").unwrap();
        let epub = dir.join("book.epub");
        let made = std::process::Command::new("bsdtar")
            .args(["--format", "zip", "-cf"])
            .arg(&epub)
            .arg("-C")
            .arg(dir.join("in"))
            .args(["mimetype", "META-INF", "OEBPS"])
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("skipped: bsdtar is missing");
            return;
        }
        let book = open_epub(&epub).expect("opens");
        assert_eq!(book.title.as_deref(), Some("The Test Book"));
        let titles: Vec<&str> = book.chapters.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec!["Beginning", "Part 2"]);
        assert_eq!(book.find("the end"), vec![(1, 0)]);
        assert_eq!(book.find("Once"), vec![(0, 1)]);
        assert!(book.find("once upon").len() == 1 && book.find("ONCE").is_empty());
        assert_eq!(book.outline().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_markdown_file_lists_its_headings() {
        let dir = std::env::temp_dir().join(format!("forseti-md-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.md");
        std::fs::write(&file, "# Title\n\nSome **bold** text.\n\n## Part\n\n- a\n- b\n").unwrap();
        let book = open_markdown(&file).unwrap();
        assert_eq!(book.title.as_deref(), Some("Title"));
        let outline: Vec<(String, usize, usize)> = book.outline().into_iter().map(|e| (e.title, e.depth, e.block)).collect();
        assert_eq!(outline, vec![("Title".to_string(), 0, 0), ("Part".to_string(), 1, 4)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
