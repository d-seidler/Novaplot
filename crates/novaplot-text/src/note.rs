//! Borrowed Markdown blocks and inline runs for notes. Source slices allow an editor or
//! document rename to change one range without reserializing the rest of the document.

use std::ops::Range;

/// Horizontal alignment of a paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Flush left.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Flush right.
    Right,
}

/// The role of one block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// An ordinary text line.
    Paragraph,
    /// Empty line.
    Blank,
    /// ATX heading level (1–6).
    Heading(usize),
    /// List marker and indentation in spaces.
    Item(&'a str, usize),
    /// Task marker, indentation and checked state.
    Task(&'a str, usize, bool),
    /// Block quotation.
    Quote,
    /// Fenced code block.
    Code,
    /// Display equation.
    Equation,
    /// Horizontal rule.
    Rule,
    /// Header, separator and rows of a pipe table.
    Table,
}

/// One block, including its original range in bytes and the content inside its markers.
#[derive(Clone, Debug)]
pub struct Block<'a> {
    /// Markdown block type.
    pub kind: Kind<'a>,
    /// Source bytes, excluding the final line ending.
    pub range: Range<usize>,
    /// Content with the block markers removed.
    pub body: &'a str,
    /// Alignment specified on the following line.
    pub align: Align,
}

fn classify(line: &str) -> (Kind<'_>, &str) {
    let t = line.trim();
    let indent = line.len() - line.trim_start().len();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if t.is_empty() {
        return (Kind::Blank, t);
    }
    if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
        return (Kind::Heading(hashes), t[hashes..].trim_start());
    }
    if let Some(first @ (b'-' | b'*' | b'_')) = t.bytes().next()
        && t.bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .all(|b| b == first)
        && t.bytes().filter(|&b| b == first).count() >= 3
    {
        return (Kind::Rule, "");
    }
    if let Some(body) = t.strip_prefix('>') {
        return (Kind::Quote, body.trim_start());
    }
    if let Some((marker, body)) = t.split_once(' ') {
        if matches!(marker, "-" | "*" | "+") {
            for (prefix, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if let Some(rest) = body.strip_prefix(prefix)
                    && (rest.is_empty() || rest.starts_with(' '))
                {
                    return (Kind::Task(&body[..3], indent, checked), rest.trim_start());
                }
            }
            return (Kind::Item(marker, indent), body);
        }
        if let Some(n) = marker.strip_suffix(['.', ')'])
            && !n.is_empty()
            && n.len() <= 9
            && n.bytes().all(|b| b.is_ascii_digit())
        {
            return (Kind::Item(marker, indent), body);
        }
    }
    (Kind::Paragraph, line)
}

/// Byte range of a source slice returned by this parser within its original text.
pub fn source_range(text: &str, part: &str) -> Range<usize> {
    let offset = part.as_ptr() as usize - text.as_ptr() as usize;
    offset..offset + part.len()
}

/// Cells of a simple pipe table row.
pub fn cells(line: &str) -> impl Iterator<Item = &str> {
    let mut remaining = Some(line.trim().trim_matches('|'));
    std::iter::from_fn(move || {
        let line = remaining.take()?;
        let mut i = 0;
        while i < line.len() {
            let rest = &line[i..];
            if let Some(after) = rest.strip_prefix("[[")
                && let Some(n) = close(after, "]]")
            {
                i += n + 4;
            } else if let Some(after) = rest.strip_prefix('\\') {
                i += 1 + after.chars().next().map_or(0, char::len_utf8);
            } else if let Some(after) = rest.strip_prefix('|') {
                remaining = Some(after);
                return Some(line[..i].trim());
            } else {
                i += rest.chars().next()?.len_utf8();
            }
        }
        Some(line.trim())
    })
}

/// Parse blocks, preserving the original line endings and byte offsets.
pub fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut lines = text.lines().peekable();
    let mut out: Vec<Block<'_>> = Vec::new();
    while let Some(line) = lines.next() {
        let mut range = source_range(text, line);
        let t = line.trim();
        let (mut kind, mut body) = classify(line);
        let fence = t
            .bytes()
            .next()
            .filter(|c| matches!(c, b'~' | b'\x60'))
            .map(|c| t.bytes().take_while(|b| *b == c).count())
            .unwrap_or(0);
        if fence >= 3 || t == "$$" {
            let marker = if fence >= 3 { &t[..fence] } else { "$$" };
            kind = if fence >= 3 {
                Kind::Code
            } else {
                Kind::Equation
            };
            let mut inside = None;
            for next in lines.by_ref() {
                let r = source_range(text, next);
                range.end = r.end;
                let end = next.trim();
                if end == marker
                    || (fence >= 3
                        && end.starts_with(marker)
                        && end.bytes().all(|b| b == marker.as_bytes()[0]))
                {
                    break;
                }
                inside.get_or_insert(r.start..r.end).end = r.end;
            }
            body = &text[inside.unwrap_or(range.end..range.end)];
        } else if let Some(math) = t.strip_prefix("$$").and_then(|v| v.strip_suffix("$$")) {
            kind = Kind::Equation;
            body = math.trim();
        } else if line.contains('|')
            && lines.peek().is_some_and(|s| {
                s.contains('|')
                    && cells(s).all(|c| {
                        let d = c.trim_matches(':');
                        d.len() >= 3 && d.bytes().all(|b| b == b'-')
                    })
            })
        {
            kind = Kind::Table;
            while let Some(row) = lines.next_if(|s| s.contains('|')) {
                range.end = source_range(text, row).end;
            }
            body = &text[range.clone()];
        }
        let mut align = Align::Left;
        if let Some(attr) = lines.next_if(|line| {
            matches!(
                line.trim(),
                "{align=left}" | "{align=center}" | "{align=right}"
            )
        }) {
            if kind == Kind::Paragraph {
                while let Some(previous) = out.last()
                    && previous.kind == Kind::Paragraph
                    && source_range(text, previous.body).end == previous.range.end
                {
                    range.start = previous.range.start;
                    out.pop();
                }
                body = &text[range.clone()];
            }
            range.end = source_range(text, attr).end;
            align = match attr.trim() {
                "{align=center}" => Align::Center,
                "{align=right}" => Align::Right,
                _ => Align::Left,
            };
        }
        out.push(Block {
            kind,
            range,
            body,
            align,
        });
    }
    out
}

/// Inline presentation accumulated from enclosing markup.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Style<'a> {
    /// Strong emphasis.
    pub bold: bool,
    /// Emphasis.
    pub italic: bool,
    /// Strikethrough.
    pub strike: bool,
    /// Foreground colour attribute.
    pub color: Option<&'a str>,
    /// Highlight colour attribute.
    pub bg: Option<&'a str>,
    /// Relative font size.
    pub size: Option<f32>,
}

/// Meaning of an inline run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Inline<'a> {
    /// Text with optional emphasis and attributes.
    Text,
    /// Literal code.
    Code,
    /// An inline equation.
    Equation,
    /// Internal link with target name.
    Document(&'a str),
    /// External web link with destination URL.
    Url(&'a str),
}

/// Inline content and its original source.
#[derive(Clone, Debug, PartialEq)]
pub struct Run<'a> {
    /// The text to display.
    pub text: &'a str,
    /// Source, including markers specific to this run.
    pub source: &'a str,
    /// Run type.
    pub kind: Inline<'a>,
    /// Accumulated style.
    pub style: Style<'a>,
}

fn close(s: &str, marker: &str) -> Option<usize> {
    s.match_indices(marker)
        .find(|(i, _)| s[..*i].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 0)
        .map(|p| p.0)
}

/// Inline runs of a block body. Markers in code and math are literal.
pub fn runs(s: &str) -> Vec<Run<'_>> {
    let mut out = Vec::new();
    scan(s, Style::default(), &mut Output::Runs(&mut out), 0);
    out
}

/// Clear known inline formatting, preserving links, escapes and unknown attributes.
pub fn clear_inline(s: &str) -> String {
    let mut out = String::new();
    scan(s, Style::default(), &mut Output::Markdown(&mut out), 0);
    out
}

enum Output<'a, 'b> {
    Runs(&'a mut Vec<Run<'b>>),
    Markdown(&'a mut String),
}

impl<'b> Output<'_, 'b> {
    fn push(&mut self, run: Run<'b>) {
        match self {
            Self::Runs(v) => v.push(run),
            Self::Markdown(s) => s.push_str(match run.kind {
                Inline::Code | Inline::Equation => run.text,
                _ => run.source,
            }),
        }
    }
}

fn scan<'a>(s: &'a str, style: Style<'a>, out: &mut Output<'_, 'a>, depth: usize) {
    let mut plain = 0;
    let mut pos = 0;
    while pos < s.len() && depth < 32 {
        let rest = &s[pos..];
        let mut inner = style;
        let mut nested = false;
        let mut unknown = Vec::new();
        let matched = if rest.starts_with('\\')
            && rest.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation)
        {
            Some((2, &rest[1..2], Inline::Text))
        } else if let Some(after) = rest.strip_prefix("[[") {
            close(after, "]]").and_then(|end| {
                let (name, label) = after[..end]
                    .split_once('|')
                    .unwrap_or((&after[..end], after[..end].trim()));
                let name = name.trim();
                (!name.is_empty()).then_some((end + 4, label, Inline::Document(name)))
            })
        } else if let Some(after) = rest.strip_prefix('[') {
            close(after, "]").and_then(|end| {
                let tail = &after[end + 1..];
                if let Some(attrs) = tail.strip_prefix('{') {
                    let n = attrs.find('}')?;
                    for attr in attrs[..n].split_whitespace() {
                        match attr.split_once('=') {
                            Some(("size", v)) => {
                                inner.size =
                                    v.parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0)
                            }
                            Some(("color", v)) => inner.color = Some(v),
                            Some(("bg", v)) => inner.bg = Some(v),
                            _ if matches!(out, Output::Markdown(_)) => unknown.push(attr),
                            _ => {}
                        }
                    }
                    nested = true;
                    Some((end + n + 4, &after[..end], Inline::Text))
                } else {
                    let url = tail.strip_prefix('(')?;
                    let n = url.find(')')?;
                    (url.starts_with("https://") || url.starts_with("http://")).then_some((
                        end + n + 4,
                        &after[..end],
                        Inline::Url(&url[..n]),
                    ))
                }
            })
        } else {
            let marker = ["***", "___", "**", "__", "~~", "*", "_", "$"]
                .into_iter()
                .find(|m| rest.starts_with(m));
            let ticks = rest.bytes().take_while(|&b| b == b'\x60').count();
            let marker = if ticks > 0 {
                Some(&rest[..ticks])
            } else {
                marker
            };
            marker.and_then(|m| {
                let after = &rest[m.len()..];
                if m.starts_with('_') && pos > 0 && s[..pos].ends_with(char::is_alphanumeric) {
                    return None;
                }
                let n = if ticks > 0 {
                    after.find(m)?
                } else {
                    close(after, m)?
                };
                if n == 0 {
                    return None;
                }
                let kind = match m {
                    "$" => Inline::Equation,
                    _ if ticks > 0 => Inline::Code,
                    _ => {
                        if after.starts_with(char::is_whitespace)
                            || after[..n].ends_with(char::is_whitespace)
                        {
                            return None;
                        }
                        inner.bold |= matches!(m, "**" | "__" | "***" | "___");
                        inner.italic |= matches!(m, "*" | "_" | "***" | "___");
                        inner.strike |= m == "~~";
                        nested = true;
                        Inline::Text
                    }
                };
                Some((2 * m.len() + n, &after[..n], kind))
            })
        };
        if let Some((len, text, kind)) = matched {
            if plain < pos {
                out.push(Run {
                    text: &s[plain..pos],
                    source: &s[plain..pos],
                    kind: Inline::Text,
                    style,
                });
            }
            if nested {
                if !unknown.is_empty()
                    && let Output::Markdown(s) = out
                {
                    s.push('[');
                }
                scan(text, inner, out, depth + 1);
                if !unknown.is_empty()
                    && let Output::Markdown(s) = out
                {
                    s.push_str("]{");
                    s.push_str(&unknown.join(" "));
                    s.push('}');
                }
            } else {
                out.push(Run {
                    text,
                    source: &rest[..len],
                    kind,
                    style,
                });
            }
            pos += len;
            plain = pos;
        } else {
            pos += rest.chars().next().unwrap().len_utf8();
        }
    }
    if plain < s.len() {
        out.push(Run {
            text: &s[plain..],
            source: &s[plain..],
            kind: Inline::Text,
            style,
        });
    }
}

/// Targets in document links in reading order. Literals, code and equations are excluded.
pub fn links(text: &str) -> Vec<&str> {
    blocks(text)
        .into_iter()
        .filter(|b| !matches!(b.kind, Kind::Code | Kind::Equation))
        .flat_map(|b| b.body.lines().flat_map(runs))
        .filter_map(|run| match run.kind {
            Inline::Document(target) => Some(target),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_markers_ranges_and_alignment() {
        let text = "# A\r\n\r\n  - one\r\n    2. two\r\n- [x] done\r\n> quote\r\n---\r\n~~~rs\r\n[[literal]]\r\n~~~\r\n$$\r\nx^2\r\n$$\r\nP\r\n{align=center}\r\n|A|B|\r\n|---|:---:|\r\n|1|2|";
        let b = blocks(text);
        assert_eq!(
            b.iter().map(|b| b.kind).collect::<Vec<_>>(),
            [
                Kind::Heading(1),
                Kind::Blank,
                Kind::Item("-", 2),
                Kind::Item("2.", 4),
                Kind::Task("[x]", 0, true),
                Kind::Quote,
                Kind::Rule,
                Kind::Code,
                Kind::Equation,
                Kind::Paragraph,
                Kind::Table
            ]
        );
        assert_eq!(b[7].body, "[[literal]]");
        assert_eq!(b[8].body, "x^2");
        assert_eq!(b[9].align, Align::Center);
        assert_eq!(&text[b[9].range.clone()], "P\r\n{align=center}");
        assert_eq!(
            cells(b[10].body.lines().last().unwrap()).collect::<Vec<_>>(),
            ["1", "2"]
        );
        assert!(links(text).is_empty());
        assert_eq!(blocks("$$x^2$$")[0].body, "x^2");
    }

    #[test]
    fn inline_styles_math_and_links() {
        let s = r"[*a* **b** ~~c~~]{color=#abcd00 size=1.4 bg=#ffffff future=on} $x_i$ \$5 [[Book/Sheet|label]] [site](https://example.org)";
        let v = runs(s);
        let style = |s| v.iter().find(|r| r.text == s).unwrap().style;
        assert!(style("a").italic && style("b").bold && style("c").strike);
        assert_eq!(
            (style("b").color, style("b").size, style("b").bg),
            (Some("#abcd00"), Some(1.4), Some("#ffffff"))
        );
        assert!(
            v.iter()
                .any(|r| r.kind == Inline::Equation && r.text == "x_i")
        );
        assert!(v.iter().any(|r| r.kind == Inline::Text && r.text == "$"));
        assert!(
            v.iter()
                .any(|r| r.kind == Inline::Document("Book/Sheet") && r.text == "label")
        );
        assert!(
            v.iter()
                .any(|r| r.kind == Inline::Url("https://example.org") && r.text == "site")
        );
        assert_eq!(
            links(r"\[[escaped]] [[target|shown]] $[[math]]$"),
            ["target"]
        );
        assert_eq!(
            links(concat!(
                "\x60[[example]]\x60",
                "\n~~~\n[[code]]\n~~~\n[[x]]"
            )),
            ["x"]
        );
    }

    #[test]
    fn three_level_mixed_lists_keep_marker_and_indent() {
        let kinds = blocks("1. A\n   - B\n     1. C\n- D\n  1. E\n     - F");
        assert_eq!(
            kinds.iter().map(|b| b.kind).collect::<Vec<_>>(),
            [
                Kind::Item("1.", 0),
                Kind::Item("-", 3),
                Kind::Item("1.", 5),
                Kind::Item("-", 0),
                Kind::Item("1.", 2),
                Kind::Item("-", 5)
            ]
        );
    }

    #[test]
    fn alignment_and_inline_attributes_on_paragraph_heading_and_item() {
        let soft = blocks("first line\r\ncontinues on another\r\n{align=center}");
        assert_eq!(soft.len(), 1);
        assert_eq!(soft[0].body, "first line\r\ncontinues on another");
        assert_eq!(soft[0].align, Align::Center);
        let b = blocks(
            "Some long words that wrap in a narrow frame\n{align=center}\n## [Title]{size=2}\n{align=right}\n- [Item]{bg=#ffffff}\n{align=center}",
        );
        assert_eq!((b[0].kind, b[0].align), (Kind::Paragraph, Align::Center));
        assert_eq!(
            (b[1].kind, b[1].align, runs(b[1].body)[0].style.size),
            (Kind::Heading(2), Align::Right, Some(2.0))
        );
        assert_eq!(
            (b[2].kind, b[2].align, runs(b[2].body)[0].style.bg),
            (Kind::Item("-", 0), Align::Center, Some("#ffffff"))
        );
    }

    #[test]
    fn escaped_delimiters_stay_literal() {
        let s = r"\$5 \[literal] \{size=2}";
        let parsed = runs(s);
        assert!(parsed.iter().all(|r| r.kind == Inline::Text));
        assert_eq!(
            parsed.iter().map(|r| r.text).collect::<String>(),
            "$5 [literal] {size=2}"
        );
        assert_eq!(clear_inline(s), s);
    }

    #[test]
    fn pipes_in_document_link_labels_survive_in_tables() {
        let row: Vec<_> = cells("| [[Graph|a | b]] | c |").collect();
        assert_eq!(row, ["[[Graph|a | b]]", "c"]);
        let link = &runs(row[0])[0];
        assert_eq!((link.kind, link.text), (Inline::Document("Graph"), "a | b"));
    }
}
