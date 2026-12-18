//! Vefr: Ratatoskr's deliberately small, original HTML/CSS engine.
//! This is a bounded first milestone, not a conforming HTML5/CSS browser.

mod script;

#[derive(Clone, Debug, Default)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
    pub scripts_handled: usize,
    pub scripts_skipped: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Block {
    pub kind: BlockKind,
    pub runs: Vec<Run>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BlockKind {
    #[default]
    Paragraph,
    Heading(u8),
    ListItem,
    Quote,
    Pre,
    Image(ImageSpec),
    Form(FormSpec),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageSpec {
    pub src: String,
    pub alt: String,
    pub href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormMethod {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Email,
    Password,
    Search,
    Number,
    Hidden,
    Checkbox,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    pub name: String,
    pub label: String,
    pub value: String,
    pub kind: FieldKind,
    pub required: bool,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormSpec {
    pub id: usize,
    pub action: String,
    pub method: FormMethod,
    pub enctype: String,
    pub fields: Vec<FieldSpec>,
    pub submit_label: String,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub href: Option<String>,
    pub color: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, Default)]
struct Style {
    color: Option<[u8; 3]>,
    bold: bool,
    italic: bool,
}

#[derive(Clone, Debug)]
struct Frame {
    tag: String,
    style: Style,
    href: Option<String>,
    hidden: bool,
}

#[derive(Clone, Debug)]
struct Rule {
    selector: String,
    color: Option<[u8; 3]>,
    bold: bool,
    italic: bool,
}

pub fn parse(html: &str, base_url: &str) -> Document {
    let expanded = crate::script::expand(html);
    let html = expanded.html.as_str();
    let mut doc = Document {
        scripts_handled: expanded.handled,
        scripts_skipped: expanded.skipped,
        ..Document::default()
    };
    let rules = stylesheet_rules(html);
    let mut frames = vec![Frame {
        tag: String::new(),
        style: Style::default(),
        href: None,
        hidden: false,
    }];
    let mut current = Block::default();
    let mut pos = 0;
    let mut title = String::new();
    let mut active_form: Option<FormSpec> = None;
    let mut textarea_field: Option<usize> = None;
    let mut button_text: Option<String> = None;
    let mut form_count = 0;
    while pos < html.len() && doc.blocks.len() < 10_000 {
        if html.as_bytes()[pos] != b'<' {
            let end = html[pos..].find('<').map_or(html.len(), |n| pos + n);
            let raw = decode_entities(&html[pos..end]);
            let frame = frames.last().unwrap();
            if frames.iter().any(|f| f.tag == "title") {
                title.push_str(&raw);
            } else if let (Some(form), Some(field_index)) = (&mut active_form, textarea_field) {
                if let Some(field) = form.fields.get_mut(field_index) {
                    field.value.push_str(&raw);
                }
            } else if let Some(label) = &mut button_text {
                label.push_str(&raw);
            } else if !frame.hidden {
                let pre = frames.iter().any(|f| f.tag == "pre");
                let value = if pre { raw } else { collapse_space(&raw) };
                if !value.is_empty() {
                    let mut value = value;
                    if !pre && current.runs.is_empty() {
                        value = value.trim_start().to_string();
                    }
                    if !value.is_empty() {
                        current.runs.push(Run {
                            text: value,
                            href: frame.href.clone(),
                            color: frame.style.color,
                            bold: frame.style.bold,
                            italic: frame.style.italic,
                        });
                    }
                }
            }
            pos = end;
            continue;
        }
        if html[pos..].starts_with("<!--") {
            pos = html[pos + 4..]
                .find("-->")
                .map_or(html.len(), |n| pos + 4 + n + 3);
            continue;
        }
        let Some(end) = tag_end(html, pos) else { break };
        let tag_text = html[pos + 1..end].trim();
        pos = end + 1;
        if tag_text.starts_with('!') || tag_text.starts_with('?') {
            continue;
        }
        if let Some(rest) = tag_text.strip_prefix('/') {
            let tag = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_block(&tag) {
                flush(&mut doc, &mut current);
            }
            if tag == "textarea" {
                textarea_field = None;
            }
            if tag == "button" {
                if let (Some(form), Some(label)) = (&mut active_form, button_text.take()) {
                    if !label.trim().is_empty() {
                        form.submit_label = label.trim().to_string();
                    }
                }
            }
            if tag == "form" {
                flush(&mut doc, &mut current);
                if let Some(form) = active_form.take() {
                    doc.blocks.push(Block {
                        kind: BlockKind::Form(form),
                        runs: Vec::new(),
                    });
                }
            }
            if let Some(index) = frames.iter().rposition(|f| f.tag == tag) {
                if index > 0 {
                    frames.truncate(index);
                }
            }
            continue;
        }
        let tag = tag_text
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if tag.is_empty() {
            continue;
        }
        if tag == "br" {
            current.runs.push(Run {
                text: "\n".into(),
                href: None,
                color: None,
                bold: false,
                italic: false,
            });
            continue;
        }
        if tag == "hr" {
            flush(&mut doc, &mut current);
            doc.blocks.push(Block {
                kind: BlockKind::Paragraph,
                runs: vec![Run {
                    text: "────────────────────────".into(),
                    href: None,
                    color: None,
                    bold: false,
                    italic: false,
                }],
            });
            continue;
        }
        if tag == "form" && active_form.is_none() {
            flush(&mut doc, &mut current);
            let action = attribute(tag_text, "action")
                .filter(|v| !v.is_empty())
                .and_then(|v| resolve_url(base_url, &v))
                .unwrap_or_else(|| base_url.to_string());
            let method =
                if attribute(tag_text, "method").is_some_and(|v| v.eq_ignore_ascii_case("post")) {
                    FormMethod::Post
                } else {
                    FormMethod::Get
                };
            active_form = Some(FormSpec {
                id: form_count,
                action,
                method,
                enctype: attribute(tag_text, "enctype")
                    .unwrap_or_else(|| "application/x-www-form-urlencoded".into())
                    .to_ascii_lowercase(),
                fields: Vec::new(),
                submit_label: "Submit".into(),
            });
            form_count += 1;
        }
        if tag == "input" {
            if let Some(form) = &mut active_form {
                let input_type = attribute(tag_text, "type")
                    .unwrap_or_else(|| "text".into())
                    .to_ascii_lowercase();
                if input_type == "submit" {
                    form.submit_label =
                        attribute(tag_text, "value").unwrap_or_else(|| "Submit".into());
                } else if !has_boolean_attribute(tag_text, "disabled") {
                    let kind = match input_type.as_str() {
                        "email" => Some(FieldKind::Email),
                        "password" => Some(FieldKind::Password),
                        "search" => Some(FieldKind::Search),
                        "number" => Some(FieldKind::Number),
                        "hidden" => Some(FieldKind::Hidden),
                        "checkbox" => Some(FieldKind::Checkbox),
                        "text" => Some(FieldKind::Text),
                        _ => None,
                    };
                    if let (Some(kind), Some(name)) = (kind, attribute(tag_text, "name")) {
                        if !name.is_empty() && form.fields.len() < 100 {
                            form.fields.push(FieldSpec {
                                label: attribute(tag_text, "placeholder")
                                    .unwrap_or_else(|| name.clone()),
                                name,
                                value: attribute(tag_text, "value").unwrap_or_default(),
                                kind,
                                required: has_boolean_attribute(tag_text, "required"),
                                checked: has_boolean_attribute(tag_text, "checked"),
                            });
                        }
                    }
                }
            }
        }
        if tag == "textarea" {
            if let (Some(form), Some(name)) = (&mut active_form, attribute(tag_text, "name")) {
                if !name.is_empty() && form.fields.len() < 100 {
                    textarea_field = Some(form.fields.len());
                    form.fields.push(FieldSpec {
                        label: attribute(tag_text, "placeholder").unwrap_or_else(|| name.clone()),
                        name,
                        value: String::new(),
                        kind: FieldKind::Text,
                        required: has_boolean_attribute(tag_text, "required"),
                        checked: false,
                    });
                }
            }
        }
        if is_block(&tag) {
            flush(&mut doc, &mut current);
            current.kind = block_kind(&tag);
            if tag == "li" {
                current.runs.push(Run {
                    text: "•  ".into(),
                    href: None,
                    color: None,
                    bold: false,
                    italic: false,
                });
            }
        }
        let parent = frames.last().unwrap();
        let mut frame = Frame {
            tag: tag.clone(),
            style: parent.style.clone(),
            href: parent.href.clone(),
            hidden: parent.hidden
                || matches!(
                    tag.as_str(),
                    "head" | "script" | "style" | "svg" | "template" | "noscript"
                ),
        };
        if tag == "button"
            && active_form.is_some()
            && attribute(tag_text, "type").is_none_or(|v| v.eq_ignore_ascii_case("submit"))
        {
            button_text = Some(String::new());
            frame.hidden = true;
        }
        let id = attribute(tag_text, "id");
        let class = attribute(tag_text, "class");
        if !frame.hidden {
            if let Some(replacement) = id.as_ref().and_then(|id| expanded.text_updates.get(id)) {
                current.runs.push(Run {
                    text: replacement.clone(),
                    href: frame.href.clone(),
                    color: frame.style.color,
                    bold: frame.style.bold,
                    italic: frame.style.italic,
                });
                frame.hidden = true;
            }
        }
        for rule in &rules {
            if selector_matches(&rule.selector, &tag, id.as_deref(), class.as_deref()) {
                if rule.color.is_some() {
                    frame.style.color = rule.color;
                }
                frame.style.bold |= rule.bold;
                frame.style.italic |= rule.italic;
            }
        }
        if let Some(inline) = attribute(tag_text, "style") {
            let rule = parse_declarations(&inline);
            if rule.color.is_some() {
                frame.style.color = rule.color;
            }
            frame.style.bold |= rule.bold;
            frame.style.italic |= rule.italic;
        }
        if matches!(tag.as_str(), "b" | "strong") {
            frame.style.bold = true;
        }
        if matches!(tag.as_str(), "i" | "em") {
            frame.style.italic = true;
        }
        if tag == "a" {
            frame.href = attribute(tag_text, "href").and_then(|h| resolve_url(base_url, &h));
        }
        if tag == "img" && !frame.hidden {
            if let Some(src) = attribute(tag_text, "src").and_then(|v| resolve_url(base_url, &v)) {
                flush(&mut doc, &mut current);
                doc.blocks.push(Block {
                    kind: BlockKind::Image(ImageSpec {
                        src,
                        alt: attribute(tag_text, "alt").unwrap_or_else(|| "Image".into()),
                        href: frame.href.clone(),
                    }),
                    runs: Vec::new(),
                });
            }
        }
        if !is_void(&tag) && !tag_text.ends_with('/') && frames.len() < 256 {
            frames.push(frame);
        }
    }
    flush(&mut doc, &mut current);
    if let Some(form) = active_form {
        doc.blocks.push(Block {
            kind: BlockKind::Form(form),
            runs: Vec::new(),
        });
    }
    doc.title = expanded.title.unwrap_or_else(|| title.trim().to_string());
    doc
}

fn flush(doc: &mut Document, current: &mut Block) {
    while current
        .runs
        .last()
        .is_some_and(|r| r.text.trim().is_empty())
    {
        current.runs.pop();
    }
    if !current.runs.is_empty() {
        doc.blocks.push(std::mem::take(current));
    }
    current.kind = BlockKind::Paragraph;
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "blockquote"
            | "pre"
            | "header"
            | "footer"
    )
}
fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn has_boolean_attribute(tag: &str, key: &str) -> bool {
    tag.split_whitespace().skip(1).any(|part| {
        part.split('=')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(key))
    })
}
fn block_kind(tag: &str) -> BlockKind {
    match tag {
        "h1" => BlockKind::Heading(1),
        "h2" => BlockKind::Heading(2),
        "h3" => BlockKind::Heading(3),
        "h4" | "h5" | "h6" => BlockKind::Heading(4),
        "li" => BlockKind::ListItem,
        "blockquote" => BlockKind::Quote,
        "pre" => BlockKind::Pre,
        _ => BlockKind::Paragraph,
    }
}

fn tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, ch) in html[start + 1..].char_indices() {
        if Some(ch) == quote {
            quote = None;
        } else if quote.is_none() && (ch == '\'' || ch == '"') {
            quote = Some(ch);
        } else if quote.is_none() && ch == '>' {
            return Some(start + 1 + offset);
        }
    }
    None
}

fn attribute(tag: &str, key: &str) -> Option<String> {
    let mut chars = tag.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if !ch.is_whitespace() {
            continue;
        }
        while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
            chars.next();
        }
        let start = chars.peek()?.0;
        let mut end = start;
        while let Some(&(j, c)) = chars.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':') {
                end = j + c.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        if end == start {
            continue;
        }
        let name = &tag[start..end];
        while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().map(|(_, c)| *c) != Some('=') {
            continue;
        }
        chars.next();
        while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
            chars.next();
        }
        let &(value_start, first) = chars.peek()?;
        let value = if first == '\'' || first == '"' {
            chars.next();
            let begin = value_start + 1;
            let mut end = tag.len();
            while let Some((j, c)) = chars.next() {
                if c == first {
                    end = j;
                    break;
                }
            }
            &tag[begin..end]
        } else {
            let begin = value_start;
            let mut end = tag.len();
            while let Some(&(j, c)) = chars.peek() {
                if c.is_whitespace() || c == '>' {
                    end = j;
                    break;
                }
                chars.next();
            }
            &tag[begin..end]
        };
        if name.eq_ignore_ascii_case(key) {
            return Some(decode_entities(value));
        }
    }
    None
}

fn stylesheet_rules(html: &str) -> Vec<Rule> {
    let lower = html.to_ascii_lowercase();
    let mut rules = Vec::new();
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("<style") {
        let start = pos + start;
        let Some(open_end) = tag_end(html, start) else {
            break;
        };
        let Some(close) = lower[open_end + 1..].find("</style") else {
            break;
        };
        let css = &html[open_end + 1..open_end + 1 + close];
        for chunk in css.split('}') {
            let Some((selector, body)) = chunk.split_once('{') else {
                continue;
            };
            let declaration = parse_declarations(body);
            for simple in selector.split(',').take(8) {
                let simple = simple.trim().to_ascii_lowercase();
                if !simple.is_empty() && !simple.contains([' ', '>', '+', '~', ':', '[']) {
                    rules.push(Rule {
                        selector: simple,
                        color: declaration.color,
                        bold: declaration.bold,
                        italic: declaration.italic,
                    });
                }
            }
            if rules.len() >= 1000 {
                return rules;
            }
        }
        pos = open_end + 1 + close + 8;
    }
    rules
}

fn parse_declarations(input: &str) -> Rule {
    let mut rule = Rule {
        selector: String::new(),
        color: None,
        bold: false,
        italic: false,
    };
    for part in input.split(';') {
        let Some((name, value)) = part.split_once(':') else {
            continue;
        };
        let value = value.trim().to_ascii_lowercase();
        match name.trim().to_ascii_lowercase().as_str() {
            "color" => rule.color = parse_color(&value),
            "font-weight" => {
                rule.bold = value == "bold" || value.parse::<u16>().is_ok_and(|n| n >= 600)
            }
            "font-style" => rule.italic = value == "italic" || value == "oblique",
            _ => {}
        }
    }
    rule
}

fn parse_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() == 3 {
        let mut out = [0; 3];
        for (i, c) in hex.chars().enumerate() {
            out[i] = c.to_digit(16)? as u8 * 17;
        }
        Some(out)
    } else if hex.len() == 6 {
        let mut out = [0; 3];
        for i in 0..3 {
            out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(out)
    } else {
        None
    }
}

fn selector_matches(selector: &str, tag: &str, id: Option<&str>, class: Option<&str>) -> bool {
    if let Some(want) = selector.strip_prefix('#') {
        id.is_some_and(|actual| actual.eq_ignore_ascii_case(want))
    } else if let Some(want) = selector.strip_prefix('.') {
        class.is_some_and(|actual| {
            actual
                .split_whitespace()
                .any(|part| part.eq_ignore_ascii_case(want))
        })
    } else {
        selector == tag
    }
}

fn collapse_space(value: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in value.chars() {
        if ch.is_whitespace() {
            if !space {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(ch);
            space = false;
        }
    }
    out
}

fn decode_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some(end) = rest.find(';').filter(|n| *n <= 12) {
            let entity = &rest[1..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|v| u32::from_str_radix(v, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|v| v.parse().ok()))
                    .and_then(char::from_u32),
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub fn normalize_url(input: &str) -> Option<String> {
    let value = input.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return None;
    }
    let value = if value.starts_with("http://") || value.starts_with("https://") {
        value.to_string()
    } else if value.contains("://")
        || value.starts_with("javascript:")
        || value.starts_with("data:")
    {
        return None;
    } else {
        format!("https://{value}")
    };
    let authority = value.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') || authority.contains(' ') {
        return None;
    }
    Some(value)
}

pub fn resolve_url(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    if href.starts_with("http://") || href.starts_with("https://") {
        return normalize_url(href);
    }
    if href.starts_with("//") {
        return normalize_url(&format!("{}:{href}", base.split_once(':')?.0));
    }
    if href.contains(':')
        && !href.starts_with('/')
        && !href.starts_with('?')
        && !href.starts_with('#')
    {
        return None;
    }
    let (scheme, tail) = base.split_once("://")?;
    let origin_end = tail.find(['/', '?', '#']).unwrap_or(tail.len());
    let origin = format!("{scheme}://{}", &tail[..origin_end]);
    if href.starts_with('#') {
        return Some(format!("{}{}", base.split('#').next()?, href));
    }
    if href.starts_with('?') {
        return Some(format!("{}{}", base.split(['?', '#']).next()?, href));
    }
    let path = if href.starts_with('/') {
        href.to_string()
    } else {
        let base_path = &tail[origin_end..];
        let path = base_path.split(['?', '#']).next().unwrap_or("");
        let parent = path.rsplit_once('/').map_or("/", |(p, _)| p);
        format!("{}/{}", parent.trim_end_matches('/'), href)
    };
    let (bare, suffix) = path
        .find(['?', '#'])
        .map_or((path.as_str(), ""), |i| (&path[..i], &path[i..]));
    let mut parts = Vec::new();
    for part in bare.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    Some(format!("{origin}/{}{}", parts.join("/"), suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_blocks_links_and_style() {
        let html = "<head><title>A &amp; B</title><style>.hot{color:#f00;font-weight:bold}</style></head><h1>Hello</h1><p class='hot'>See <a href='../next?q=1'>next</a>.</p><script>hidden()</script>";
        let doc = parse(html, "https://example.org/a/page");
        assert_eq!(doc.title, "A & B");
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(doc.blocks[1].runs[0].color, Some([255, 0, 0]));
        assert_eq!(
            doc.blocks[1].runs[1].href.as_deref(),
            Some("https://example.org/next?q=1")
        );
    }
    #[test]
    fn rejects_active_and_cross_scheme_urls() {
        assert_eq!(
            resolve_url("https://example.org/a", "javascript:alert(1)"),
            None
        );
        assert_eq!(normalize_url("file:///etc/passwd"), None);
        assert_eq!(
            resolve_url("https://example.org/a", "#top").as_deref(),
            Some("https://example.org/a#top")
        );
    }

    #[test]
    fn parses_images_and_login_style_forms() {
        let html = "<img src='/logo.png' alt='Logo'><form method='post' action='/login'><input name='user' placeholder='User' required><input type='password' name='pass' required><input type='hidden' name='token' value='abc'><textarea name='note'>Hi</textarea><input type='submit' value='Sign in'></form>";
        let doc = parse(html, "https://example.org/home");
        assert!(
            matches!(&doc.blocks[0].kind, BlockKind::Image(img) if img.src == "https://example.org/logo.png" && img.alt == "Logo")
        );
        let form = doc
            .blocks
            .iter()
            .find_map(|b| match &b.kind {
                BlockKind::Form(f) => Some(f),
                _ => None,
            })
            .unwrap();
        assert_eq!(form.action, "https://example.org/login");
        assert_eq!(form.method, FormMethod::Post);
        assert_eq!(form.fields.len(), 4);
        assert_eq!(form.fields[1].kind, FieldKind::Password);
        assert_eq!(form.fields[3].value, "Hi");
        assert_eq!(form.submit_label, "Sign in");
    }

    #[test]
    fn applies_literal_script_updates_and_reports_other_scripts() {
        let doc = parse("<h1 id='name'>Old</h1><script>document.getElementById('name').textContent='New';document.title='Updated';unknown()</script>", "https://example.org/");
        assert_eq!(doc.title, "Updated");
        assert_eq!(doc.blocks[0].runs[0].text, "New");
        assert_eq!(doc.scripts_handled, 2);
        assert_eq!(doc.scripts_skipped, 1);
    }
}
