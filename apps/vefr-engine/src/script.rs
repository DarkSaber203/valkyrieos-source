//! A tiny, bounded interpreter for literal DOM script statements.
//! It is intentionally not an ECMAScript implementation.
use std::collections::HashMap;

pub struct Expanded {
    pub html: String,
    pub title: Option<String>,
    pub text_updates: HashMap<String, String>,
    pub handled: usize,
    pub skipped: usize,
}

pub fn expand(html: &str) -> Expanded {
    let mut result = Expanded {
        html: String::with_capacity(html.len()),
        title: None,
        text_updates: HashMap::new(),
        handled: 0,
        skipped: 0,
    };
    let lower = html.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("<script") {
        let start = pos + start;
        result.html.push_str(&html[pos..start]);
        let Some(open_end) = html[start..].find('>').map(|n| start + n) else {
            pos = start;
            break;
        };
        let Some(close) = lower[open_end + 1..]
            .find("</script>")
            .map(|n| open_end + 1 + n)
        else {
            pos = start;
            break;
        };
        let open_tag = &lower[start..=open_end];
        let body = &html[open_end + 1..close];
        if open_tag.contains("src=")
            || open_tag.contains("type=\"module\"")
            || body.len() > 64 * 1024
        {
            result.skipped += 1;
        } else {
            for statement in statements(body).into_iter().take(128) {
                let statement = statement.trim();
                if statement.is_empty() {
                    continue;
                }
                if let Some(value) = parse_call(statement, "document.write") {
                    if result.html.len() + value.len() < 4 * 1024 * 1024 {
                        result.html.push_str(&value);
                        result.handled += 1;
                    } else {
                        result.skipped += 1;
                    }
                } else if let Some(rhs) = statement
                    .strip_prefix("document.title")
                    .and_then(|s| s.trim_start().strip_prefix('='))
                {
                    if let Some((value, rest)) = literal(rhs.trim()) {
                        if rest.trim().is_empty() {
                            result.title = Some(value);
                            result.handled += 1;
                        } else {
                            result.skipped += 1;
                        }
                    } else {
                        result.skipped += 1;
                    }
                } else if let Some(rest) = statement.strip_prefix("document.getElementById(") {
                    if let Some((id, rest)) = literal(rest.trim_start()) {
                        if let Some(rhs) = rest
                            .trim_start()
                            .strip_prefix(')')
                            .and_then(|s| s.trim_start().strip_prefix(".textContent"))
                            .and_then(|s| s.trim_start().strip_prefix('='))
                        {
                            if let Some((value, tail)) = literal(rhs.trim_start()) {
                                if tail.trim().is_empty() && !id.is_empty() {
                                    result.text_updates.insert(id, value);
                                    result.handled += 1;
                                    continue;
                                }
                            }
                        }
                    }
                    result.skipped += 1;
                } else {
                    result.skipped += 1;
                }
            }
        }
        pos = close + "</script>".len();
        if result.handled + result.skipped >= 512 {
            break;
        }
    }
    result.html.push_str(&html[pos..]);
    result
}

fn parse_call(statement: &str, name: &str) -> Option<String> {
    let rest = statement
        .strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .trim_start();
    let (value, tail) = literal(rest)?;
    if tail.trim_start().strip_prefix(')')?.trim().is_empty() {
        Some(value)
    } else {
        None
    }
}

fn statements(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escape = false;
    for (index, ch) in input.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' && quote.is_some() {
            escape = true;
            continue;
        }
        if Some(ch) == quote {
            quote = None;
            continue;
        }
        if quote.is_none() && (ch == '"' || ch == '\'') {
            quote = Some(ch);
            continue;
        }
        if quote.is_none() && ch == ';' {
            out.push(&input[start..index]);
            start = index + 1;
        }
    }
    if start < input.len() {
        out.push(&input[start..]);
    }
    out
}

fn literal(input: &str) -> Option<(String, &str)> {
    let quote = input.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut out = String::new();
    let mut chars = input[1..].char_indices();
    while let Some((index, ch)) = chars.next() {
        if ch == quote {
            return Some((out, &input[index + 2..]));
        }
        if ch == '\\' {
            let (_, next) = chars.next()?;
            out.push(match next {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
        } else {
            out.push(ch);
        }
        if out.len() > 64 * 1024 {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expands_only_literal_dom_statements() {
        let result = expand("<div id='x'>Old</div><script>document.write('<p>New</p>');document.title='Hello';document.getElementById('x').textContent='Changed';fetch('/secret')</script>");
        assert!(result.html.contains("<p>New</p>"));
        assert_eq!(result.title.as_deref(), Some("Hello"));
        assert_eq!(
            result.text_updates.get("x").map(String::as_str),
            Some("Changed")
        );
        assert_eq!(result.handled, 3);
        assert_eq!(result.skipped, 1);
    }
}
