//! Parser for the markdown subset of the guide: blocks and inline styles.

/// Horizontal alignment of a table column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    /// Left-aligned (`---` or `:---`).
    #[default]
    Left,
    /// Centred (`:---:`).
    Center,
    /// Right-aligned (`---:`).
    Right,
}

/// A block of the document. Text fields hold inline markdown (see [`parse_inline`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// `#`, `##` or `###` heading; `level` is 1 to 3.
    Heading {
        /// 1 = chapter, 2 = section, 3 = subsection.
        level: u8,
        /// Heading text.
        text: String,
    },
    /// A paragraph; its source lines are joined with spaces.
    Paragraph(String),
    /// A bulleted (`- item`) or numbered (`1. item`) list without nesting.
    List {
        /// Numbered list; `start` is the number of the first item.
        ordered: bool,
        /// Number of the first item of a numbered list (1 for bullets).
        start: u32,
        /// Item texts.
        items: Vec<String>,
    },
    /// A GFM pipe table.
    Table {
        /// Header cells.
        header: Vec<String>,
        /// Alignment per column (as many as header cells).
        align: Vec<ColumnAlign>,
        /// Body rows, each padded or cut to the number of header cells.
        rows: Vec<Vec<String>>,
    },
    /// `![caption](path)` on its own line.
    Image {
        /// Caption text (inline markdown), without the "Figure N:" prefix.
        caption: String,
        /// Path as written, e.g. `fig/fit.png`.
        path: String,
    },
    /// Consecutive `> ` lines, joined with spaces.
    Callout(String),
    /// A fenced code block; lines are kept as written.
    Code(Vec<String>),
}

/// Parses the guide's markdown subset into blocks. Never fails: anything unrecognised is
/// paragraph text.
pub fn parse_markdown(md: &str) -> Vec<Block> {
    let lines: Vec<&str> = md.lines().collect();
    let mut blocks = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !para.is_empty() {
            blocks.push(Block::Paragraph(join(para)));
            para.clear();
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            flush(&mut para, &mut blocks);
            i += 1;
            continue;
        }
        if t.starts_with("```") {
            flush(&mut para, &mut blocks);
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i].replace('\t', "    ").trim_end().to_owned());
                i += 1;
            }
            blocks.push(Block::Code(code));
            i += 1;
            continue;
        }
        if let Some((level, text)) = heading(t) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Heading {
                level,
                text: text.to_owned(),
            });
            i += 1;
            continue;
        }
        if t.starts_with('>') {
            flush(&mut para, &mut blocks);
            let mut parts = Vec::new();
            while i < lines.len() {
                let Some(rest) = lines[i].trim().strip_prefix('>') else {
                    break;
                };
                parts.push(rest.trim());
                i += 1;
            }
            blocks.push(Block::Callout(join(&parts)));
            continue;
        }
        if let Some((caption, path)) = image(t) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Image {
                caption: caption.to_owned(),
                path: path.to_owned(),
            });
            i += 1;
            continue;
        }
        if t.starts_with('|') && lines.get(i + 1).is_some_and(|l| separator(l).is_some()) {
            flush(&mut para, &mut blocks);
            let header = cells(t);
            let mut align = separator(lines[i + 1]).unwrap_or_default();
            align.resize(header.len(), ColumnAlign::Left);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let mut row = cells(lines[i].trim());
                row.resize(header.len(), String::new());
                rows.push(row);
                i += 1;
            }
            blocks.push(Block::Table {
                header,
                align,
                rows,
            });
            continue;
        }
        if let Some((ordered, number, _)) = list_item(t) {
            flush(&mut para, &mut blocks);
            let mut items: Vec<Vec<&str>> = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                match list_item(t) {
                    Some((o, _, text)) if o == ordered => items.push(vec![text]),
                    // A continuation line of the last item.
                    None if !t.is_empty() && lines[i].starts_with([' ', '\t']) => {
                        if let Some(last) = items.last_mut() {
                            last.push(t);
                        }
                    }
                    _ => break,
                }
                i += 1;
            }
            blocks.push(Block::List {
                ordered,
                start: number,
                items: items.iter().map(|parts| join(parts)).collect(),
            });
            continue;
        }
        para.push(t);
        i += 1;
    }
    flush(&mut para, &mut blocks);
    blocks
}

fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn heading(t: &str) -> Option<(u8, &str)> {
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    let rest = &t[hashes..];
    ((1..=3).contains(&hashes) && rest.starts_with(' '))
        .then(|| (hashes as u8, rest.trim().trim_end_matches('#').trim_end()))
}

/// `![caption](path)` filling the whole line.
fn image(t: &str) -> Option<(&str, &str)> {
    let rest = t.strip_prefix("![")?;
    let close = rest.find("](")?;
    let path = rest[close + 2..].strip_suffix(')')?;
    (!path.contains(')')).then(|| (&rest[..close], path.trim()))
}

/// `- item`, `* item` or `12. item`: (ordered, number, text).
fn list_item(t: &str) -> Option<(bool, u32, &str)> {
    if let Some(text) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((false, 1, text.trim()));
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let text = t[digits..].strip_prefix(". ")?;
    (digits > 0 && digits < 10).then(|| (true, t[..digits].parse().unwrap_or(1), text.trim()))
}

/// Cells of a table row `| a | b |`; `\|` is a literal bar.
fn cells(row: &str) -> Vec<String> {
    let inner = row.trim().strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                out.last_mut().unwrap().push('|');
                chars.next();
            }
            '|' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out.iter().map(|c| c.trim().to_owned()).collect()
}

/// Column alignments of a `|---|:---:|---:|` separator row.
fn separator(line: &str) -> Option<Vec<ColumnAlign>> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    cells(t)
        .iter()
        .map(|c| {
            let dashes = c.trim_matches(':');
            if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => ColumnAlign::Center,
                (false, true) => ColumnAlign::Right,
                _ => ColumnAlign::Left,
            })
        })
        .collect()
}

/// A run of text with one inline style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    /// The text, without markdown delimiters.
    pub text: String,
    /// Inside `**…**`.
    pub bold: bool,
    /// Inside `*…*`.
    pub italic: bool,
    /// Inside `` `…` `` (bold and italic do not apply).
    pub code: bool,
}

/// Splits inline markdown into styled runs: `**bold**`, `*italic*`, `` `code` ``; a backslash
/// makes the next character literal. A delimiter without a matching closing one is literal.
pub fn parse_inline(s: &str) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let (mut bold, mut italic) = (false, false);
    let mut text = String::new();
    let flush = |text: &mut String, out: &mut Vec<Inline>, bold, italic| {
        if !text.is_empty() {
            out.push(Inline {
                text: std::mem::take(text),
                bold,
                italic,
                code: false,
            });
        }
    };
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap_or(' ');
        if c == '\\' {
            if let Some(next) = rest[1..]
                .chars()
                .next()
                .filter(|c| c.is_ascii_punctuation())
            {
                text.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
        } else if c == '`' {
            if let Some(end) = rest[1..].find('`') {
                flush(&mut text, &mut out, bold, italic);
                out.push(Inline {
                    text: rest[1..1 + end].to_owned(),
                    code: true,
                    ..Inline::default()
                });
                i += end + 2;
                continue;
            }
        } else if let Some(after) = rest.strip_prefix("**") {
            // Opens only if it is followed by text and closed later.
            let opens =
                !bold && after.starts_with(|c: char| !c.is_whitespace()) && after.contains("**");
            if bold || opens {
                flush(&mut text, &mut out, bold, italic);
                bold = !bold;
                i += 2;
                continue;
            }
        } else if c == '*' {
            let opens = !italic
                && rest[1..].starts_with(|c: char| !c.is_whitespace() && c != '*')
                && rest[1..].contains('*');
            if italic || opens {
                flush(&mut text, &mut out, bold, italic);
                italic = !italic;
                i += 1;
                continue;
            }
        }
        text.push(c);
        i += c.len_utf8();
    }
    flush(&mut text, &mut out, bold, italic);
    out
}

/// The text of inline markdown without its markup (for bookmarks and running headers).
pub fn plain_text(s: &str) -> String {
    parse_inline(s).into_iter().map(|r| r.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, bold: bool, italic: bool, code: bool) -> Inline {
        Inline {
            text: text.into(),
            bold,
            italic,
            code,
        }
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            parse_inline("a **b** *c* `d*e` ***f***"),
            vec![
                run("a ", false, false, false),
                run("b", true, false, false),
                run(" ", false, false, false),
                run("c", false, true, false),
                run(" ", false, false, false),
                run("d*e", false, false, true),
                run(" ", false, false, false),
                run("f", true, true, false),
            ]
        );
        // Unmatched or spaced delimiters and escapes stay literal.
        assert_eq!(
            parse_inline(r"2 * 3 = 6, \*x\*, **open, `tick"),
            vec![run(r"2 * 3 = 6, *x*, **open, `tick", false, false, false)]
        );
        assert_eq!(plain_text("Fit **`FIT-03`** now"), "Fit FIT-03 now");
    }

    #[test]
    fn every_block_kind() {
        let md = "# Chapter one\n\nFirst line\nsecond line.\n\n## Section `A`\n### Sub\n\
                  - one\n- two\n  continued\n\n3. three\n4. four\n\n\
                  | Name | Value |\n|---|---:|\n| **a** | `1` |\n| b \\| c |\n\n\
                  ![A demo figure](fig/demo.png)\n\n> **Menu coming:** soon\n> really.\n\n\
                  ```\nlet x = 1;\n\tindented\n```\nAfter";
        let blocks = parse_markdown(md);
        assert_eq!(
            blocks,
            vec![
                Block::Heading {
                    level: 1,
                    text: "Chapter one".into()
                },
                Block::Paragraph("First line second line.".into()),
                Block::Heading {
                    level: 2,
                    text: "Section `A`".into()
                },
                Block::Heading {
                    level: 3,
                    text: "Sub".into()
                },
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec!["one".into(), "two continued".into()]
                },
                Block::List {
                    ordered: true,
                    start: 3,
                    items: vec!["three".into(), "four".into()]
                },
                Block::Table {
                    header: vec!["Name".into(), "Value".into()],
                    align: vec![ColumnAlign::Left, ColumnAlign::Right],
                    rows: vec![
                        vec!["**a**".into(), "`1`".into()],
                        vec!["b | c".into(), String::new()],
                    ],
                },
                Block::Image {
                    caption: "A demo figure".into(),
                    path: "fig/demo.png".into()
                },
                Block::Callout("**Menu coming:** soon really.".into()),
                Block::Code(vec!["let x = 1;".into(), "    indented".into()]),
                Block::Paragraph("After".into()),
            ]
        );
    }

    #[test]
    fn near_misses_are_paragraphs() {
        assert_eq!(
            parse_markdown("#nospace\n| not a table |\n####### deep"),
            vec![Block::Paragraph(
                "#nospace | not a table | ####### deep".into()
            )]
        );
        assert_eq!(
            parse_markdown("| a |\n|:-:|"),
            vec![Block::Table {
                header: vec!["a".into()],
                align: vec![ColumnAlign::Center],
                rows: vec![]
            }]
        );
    }
}
