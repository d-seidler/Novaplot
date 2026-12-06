//! Convert the HTML flavour of a clipboard item to note Markdown.
use super::{decode_entity, parse_tag};

fn decoded(raw: &str) -> String {
    let mut result = String::new();
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('&') {
        result.push_str(before);
        rest = &rest[before.len()..];
        if let Some((ch, n)) = decode_entity(rest) {
            result.push(ch);
            rest = &rest[n..];
        } else {
            result.push('&');
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

fn newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn code(out: &mut String, body: &str, block: bool) {
    let ticks = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((ticks + 1).max(if block { 3 } else { 1 }));
    if block {
        newline(out);
    }
    out.push_str(&fence);
    if block {
        out.push('\n');
    }
    out.push_str(body);
    if block {
        newline(out);
    }
    out.push_str(&fence);
    if block {
        out.push('\n');
    }
}

struct Span {
    tag: String,
    start: usize,
    opening: String,
    closing: String,
}

impl Span {
    fn finish(self, out: &mut String) {
        let body = &out[self.start..];
        let content = body.trim();
        if content.is_empty() || self.opening.is_empty() {
            return;
        }
        // Markdown emphasis delimiters must touch the text they format.
        let end = self.start + body.trim_end().len();
        let start = self.start + body.len() - body.trim_start().len();
        out.insert_str(end, &self.closing);
        out.insert_str(start, &self.opening);
    }
}

/// Markdown-expressible content from a clipboard HTML fragment.
pub fn note_markdown(html: &str) -> String {
    let html = html
        .split_once("<!--StartFragment-->")
        .map_or(html, |(_, s)| {
            s.split_once("<!--EndFragment-->").map_or(s, |(s, _)| s)
        });
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut lists = Vec::<Option<usize>>::new();
    let mut spans = Vec::<Span>::new();
    let mut literal = None::<(String, String)>;
    let mut i = 0;
    while i < html.len() {
        if html[i..].starts_with("<!--") {
            i = html[i + 4..].find("-->").map_or(html.len(), |n| i + 7 + n);
            continue;
        }
        if html[i..].starts_with("<!") {
            i = html[i..].find('>').map_or(html.len(), |n| i + n + 1);
            continue;
        }
        let tag = (html.as_bytes()[i] == b'<')
            .then(|| parse_tag(html, i))
            .flatten();
        let Some((tag, end)) = tag else {
            let next = i + html[i..].chars().next().unwrap().len_utf8();
            let end = html[next..].find('<').map_or(html.len(), |n| next + n);
            let value = decoded(&html[i..end]);
            if let Some((_, raw)) = &mut literal {
                raw.push_str(&value);
            } else {
                for c in value.chars() {
                    if c.is_ascii_whitespace() {
                        if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                            out.push(' ');
                        }
                    } else {
                        if "\\*`_$[]{}~#>|".contains(c) {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                }
            }
            i = end;
            continue;
        };
        i = end;
        let name = tag.name.as_str();
        if let Some((kind, raw)) = &mut literal {
            if tag.close && name == kind {
                code(&mut out, raw, name == "pre");
                literal = None;
            } else if name == "br" {
                raw.push('\n');
            }
            continue;
        }
        let attr = |key| {
            tag.attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|p| p.1.as_str())
        };
        match (name, tag.close) {
            ("head" | "script" | "style", false) if !tag.self_closing => {
                i = lower[i..]
                    .find(&format!("</{name}"))
                    .map_or(html.len(), |n| i + n);
            }
            ("pre" | "code", false) => literal = Some((tag.name, String::new())),
            ("br", false) => out.push('\n'),
            ("ol" | "ul", false) => {
                newline(&mut out);
                lists.push(
                    (name == "ol").then(|| attr("start").and_then(|v| v.parse().ok()).unwrap_or(1)),
                );
            }
            ("ol" | "ul", true) => {
                lists.pop();
                newline(&mut out);
            }
            ("li", false) => {
                newline(&mut out);
                out.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                if let Some(Some(n)) = lists.last_mut() {
                    out.push_str(&format!("{n}. "));
                    *n = n.saturating_add(1);
                } else {
                    out.push_str("- ");
                }
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                newline(&mut out);
                out.push_str(&"#".repeat((name.as_bytes()[1] - b'0') as usize));
                out.push(' ');
            }
            ("p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6", _) => newline(&mut out),
            ("b" | "strong" | "em" | "i" | "span" | "a", false) => {
                let style = attr("style").unwrap_or_default();
                let mut bold = matches!(name, "b" | "strong");
                let mut italic = matches!(name, "i" | "em");
                for (key, value) in style.split(';').filter_map(|s| s.split_once(':')) {
                    match key.trim() {
                        "font-weight" => {
                            bold = value.trim().eq_ignore_ascii_case("bold")
                                || value.trim().parse::<u16>().is_ok_and(|v| v >= 600)
                        }
                        "font-style" => italic = value.trim().eq_ignore_ascii_case("italic"),
                        _ => {}
                    }
                }
                let mut opening = "*".repeat(2 * usize::from(bold) + usize::from(italic));
                let mut closing = opening.clone();
                if name == "a"
                    && let Some(url) = attr("href")
                        .map(decoded)
                        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
                {
                    opening.insert(0, '[');
                    closing.push_str(&format!("]({})", url.replace(')', "%29")));
                }
                if !tag.self_closing {
                    spans.push(Span {
                        tag: tag.name,
                        start: out.len(),
                        opening,
                        closing,
                    });
                }
            }
            (_, true) if spans.last().is_some_and(|s| s.tag == name) => {
                spans.pop().unwrap().finish(&mut out);
            }
            _ => {}
        }
    }
    if let Some((kind, raw)) = literal {
        code(&mut out, &raw, kind == "pre");
    }
    for span in spans.into_iter().rev() {
        span.finish(&mut out);
    }
    out.trim_end_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_fragment_to_note() {
        let html = r#"<h2>Plan</h2><ol><li><b>One</b><ul><li><em>two</em></li></ul></li></ol><p><a href="https://test.org">link</a> <span style="color:red">x &amp; $y</span> <code>*z*</code></p><pre><code> x
y</code></pre>"#;
        assert_eq!(
            note_markdown(html),
            "## Plan\n1. **One**\n  - *two*\n[link](https://test.org) x & \\$y `*z*`\n```\n x\ny\n```"
        );
        assert_eq!(
            note_markdown("a<strong> bold </strong>end"),
            "a **bold** end"
        );
        assert_eq!(
            note_markdown("<b style='font-weight:normal'><p>Plain</p></b>"),
            "Plain"
        );
    }
}
