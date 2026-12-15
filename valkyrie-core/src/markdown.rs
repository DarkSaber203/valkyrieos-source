//! A small reader for the Markdown people use in notes: headings, bold, italic, `code`, links,
//! lists, to-do items, quotes, code blocks and rules. Tables, pictures, HTML and nested emphasis
//! are not read; they show as the text that was typed. Every line stays a line of its own, as
//! people expect in a note, instead of being joined into a paragraph.

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { text: String, url: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// 1 to 6.
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Bullet { depth: usize, task: Option<bool>, spans: Vec<Span> },
    Numbered(u32, Vec<Span>),
    Quote(Vec<Span>),
    Code(String),
    Rule,
    Blank,
}

fn find_from(chars: &[char], from: usize, pattern: &[char]) -> Option<usize> {
    (from..chars.len().saturating_sub(pattern.len() - 1)).find(|&i| chars[i..].starts_with(pattern))
}

/// Bold, italic, code and links inside one line.
pub fn inline(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut plain = String::new();
    let flush = |plain: &mut String, spans: &mut Vec<Span>| {
        if !plain.is_empty() {
            spans.push(Span::Text(std::mem::take(plain)));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let word_before = i > 0 && chars[i - 1].is_alphanumeric();
        // **bold**
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if let Some(end) = find_from(&chars, i + 2, &['*', '*']).filter(|&e| e > i + 2) {
                flush(&mut plain, &mut spans);
                spans.push(Span::Bold(chars[i + 2..end].iter().collect()));
                i = end + 2;
                continue;
            }
        }
        // *italic*, and _italic_ only at the edge of a word so that snake_case is left alone.
        if (c == '*' || (c == '_' && !word_before)) && chars.get(i + 1).is_some_and(|n| !n.is_whitespace() && *n != c) {
            let close = (i + 2..chars.len()).find(|&e| {
                chars[e] == c
                    && !chars[e - 1].is_whitespace()
                    && (c == '*' || chars.get(e + 1).is_none_or(|n| !n.is_alphanumeric()))
            });
            if let Some(end) = close {
                flush(&mut plain, &mut spans);
                spans.push(Span::Italic(chars[i + 1..end].iter().collect()));
                i = end + 1;
                continue;
            }
        }
        // `code`
        if c == '`' {
            if let Some(end) = find_from(&chars, i + 1, &['`']).filter(|&e| e > i + 1) {
                flush(&mut plain, &mut spans);
                spans.push(Span::Code(chars[i + 1..end].iter().collect()));
                i = end + 1;
                continue;
            }
        }
        // [text](url)
        if c == '[' {
            if let Some(mid) = find_from(&chars, i + 1, &[']', '(']) {
                if let Some(end) = find_from(&chars, mid + 2, &[')']) {
                    let (label, url): (String, String) = (chars[i + 1..mid].iter().collect(), chars[mid + 2..end].iter().collect());
                    if !label.is_empty() && !url.contains(char::is_whitespace) && !url.is_empty() {
                        flush(&mut plain, &mut spans);
                        spans.push(Span::Link { text: label, url });
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        plain.push(c);
        i += 1;
    }
    flush(&mut plain, &mut spans);
    spans
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && ["-", "*", "_"].iter().any(|m| t.chars().all(|c| m.starts_with(c) || c == ' ')) && t.chars().filter(|c| *c != ' ').count() >= 3
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut code: Option<String> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(done) => blocks.push(Block::Code(done)),
                None => code = Some(String::new()),
            }
            continue;
        }
        if let Some(body) = code.as_mut() {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(line);
            continue;
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if line.trim().is_empty() {
            blocks.push(Block::Blank);
        } else if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            blocks.push(Block::Heading(hashes as u8, inline(trimmed[hashes..].trim())));
        } else if is_rule(line) {
            blocks.push(Block::Rule);
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            blocks.push(Block::Quote(inline(rest.trim_start())));
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| trimmed.strip_prefix(m)) {
            let (task, rest) = if let Some(r) = rest.strip_prefix("[ ] ") {
                (Some(false), r)
            } else if let Some(r) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
                (Some(true), r)
            } else {
                (None, rest)
            };
            blocks.push(Block::Bullet { depth: indent / 2, task, spans: inline(rest) });
        } else if let Some((number, rest)) = trimmed.split_once(". ").filter(|(n, _)| !n.is_empty() && n.len() < 6 && n.chars().all(|c| c.is_ascii_digit())) {
            blocks.push(Block::Numbered(number.parse().unwrap_or(1), inline(rest)));
        } else {
            blocks.push(Block::Paragraph(inline(line.trim_end())));
        }
    }
    // A fence nobody closed still shows what was typed.
    if let Some(body) = code {
        blocks.push(Block::Code(body));
    }
    blocks
}

/// Only addresses a person would expect a click to open.
pub fn safe_link(url: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.to_lowercase().starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Span {
        Span::Text(s.into())
    }

    #[test]
    fn emphasis_code_and_links() {
        assert_eq!(
            inline("a **b** *c* `d` [e](https://x.org) f"),
            vec![
                text("a "),
                Span::Bold("b".into()),
                text(" "),
                Span::Italic("c".into()),
                text(" "),
                Span::Code("d".into()),
                text(" "),
                Span::Link { text: "e".into(), url: "https://x.org".into() },
                text(" f"),
            ]
        );
        assert_eq!(inline("_it_ and snake_case_name"), vec![Span::Italic("it".into()), text(" and snake_case_name")]);
    }

    #[test]
    fn unfinished_marks_stay_as_typed() {
        for s in ["**open", "*open", "`open", "[a](", "[a] (b)", "2 * 3 * 4", "[](x)", "[a](b c)"] {
            let joined: String = inline(s)
                .iter()
                .map(|sp| match sp {
                    Span::Text(t) | Span::Bold(t) | Span::Italic(t) | Span::Code(t) => t.clone(),
                    Span::Link { text, .. } => text.clone(),
                })
                .collect();
            if s == "2 * 3 * 4" {
                assert_eq!(inline(s), vec![text("2 * 3 * 4")], "{s}");
            } else {
                assert!(!joined.is_empty(), "{s}");
            }
        }
        assert_eq!(inline("**open"), vec![text("**open")]);
        assert_eq!(inline("a `b"), vec![text("a `b")]);
    }

    #[test]
    fn blocks() {
        let blocks = parse("# Title\n\ntext\n- one\n  - two\n- [ ] todo\n- [x] done\n1. first\n> quoted\n---\n```\ncode here\n  more\n```\nafter");
        assert_eq!(blocks[0], Block::Heading(1, vec![text("Title")]));
        assert_eq!(blocks[1], Block::Blank);
        assert_eq!(blocks[2], Block::Paragraph(vec![text("text")]));
        assert_eq!(blocks[3], Block::Bullet { depth: 0, task: None, spans: vec![text("one")] });
        assert_eq!(blocks[4], Block::Bullet { depth: 1, task: None, spans: vec![text("two")] });
        assert_eq!(blocks[5], Block::Bullet { depth: 0, task: Some(false), spans: vec![text("todo")] });
        assert_eq!(blocks[6], Block::Bullet { depth: 0, task: Some(true), spans: vec![text("done")] });
        assert_eq!(blocks[7], Block::Numbered(1, vec![text("first")]));
        assert_eq!(blocks[8], Block::Quote(vec![text("quoted")]));
        assert_eq!(blocks[9], Block::Rule);
        assert_eq!(blocks[10], Block::Code("code here\n  more".into()));
        assert_eq!(blocks[11], Block::Paragraph(vec![text("after")]));
    }

    #[test]
    fn near_misses_are_plain_text() {
        assert_eq!(parse("#nospace")[0], Block::Paragraph(vec![text("#nospace")]));
        assert_eq!(parse("-dash")[0], Block::Paragraph(vec![text("-dash")]));
        assert_eq!(parse("2024. was a year")[0], Block::Numbered(2024, vec![text("was a year")]));
        assert_eq!(parse("a. b")[0], Block::Paragraph(vec![text("a. b")]));
        assert_eq!(parse("```\nunclosed")[0], Block::Code("unclosed".into()));
        assert_eq!(parse("**bold** line")[0], Block::Paragraph(vec![Span::Bold("bold".into()), text(" line")]));
    }

    #[test]
    fn only_ordinary_links_open() {
        assert!(safe_link("https://example.com"));
        assert!(safe_link("MAILTO:a@b.c"));
        assert!(!safe_link("file:///etc/passwd"));
        assert!(!safe_link("javascript:alert(1)"));
    }
}
