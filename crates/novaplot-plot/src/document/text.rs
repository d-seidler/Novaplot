//! Paragraph text: greedy line breaking on top of `novaplot_text::measure`, and drawing lines.

use novaplot_render::kurbo::{Affine, RoundedRect, Shape};
use novaplot_render::peniko::Color;
use novaplot_render::{FillPath, Primitive};
use novaplot_text::TextStyle;

use super::parse::Inline;

/// Text colour of inline code.
pub(super) const CODE_TEXT: [u8; 4] = [0x9A, 0x3D, 0x00, 0xFF];
/// Background of inline code.
pub(super) const CODE_BG: [u8; 4] = [0xF1, 0xF3, 0xF5, 0xFF];

/// Horizontal placement of the lines of a text block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
    /// Both edges flush, except for the last line of the block.
    Justify,
}

/// A run of one style within a word, as label markup.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    markup: String,
    code: bool,
    width: f64,
}

/// Text between two break opportunities.
#[derive(Clone, Debug, PartialEq)]
struct Word {
    pieces: Vec<Piece>,
    width: f64,
}

/// One broken line of a text block.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    words: Vec<Word>,
    /// Natural width (words plus single spaces).
    pub width: f64,
    /// Last line of its block (never justified).
    pub last: bool,
}

/// Escapes characters that have a meaning in label markup.
pub(super) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '^' | '_' | '{' | '}' | '*' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
}

/// Label markup for `text` in the given inline style on top of the base `style`.
fn piece_markup(text: &str, run: &Inline, style: &TextStyle) -> String {
    let body = escape(text);
    if run.code {
        return format!("{{color={}}}{body}{{/color}}", hex(CODE_TEXT));
    }
    let b = if run.bold && !style.bold { "**" } else { "" };
    let i = if run.italic && !style.italic { "*" } else { "" };
    format!("{b}{i}{body}{i}{b}")
}

/// Width of a space in `style`.
pub(super) fn space_width(style: &TextStyle) -> f64 {
    novaplot_text::measure("x x", style).width - novaplot_text::measure("xx", style).width
}

/// Splits styled runs into words. Spaces inside code spans do not break.
fn words(runs: &[Inline], style: &TextStyle) -> Vec<Word> {
    let mut out = Vec::new();
    let mut cur: Vec<Piece> = Vec::new();
    let push = |cur: &mut Vec<Piece>, text: &str, run: &Inline| {
        if !text.is_empty() {
            let markup = piece_markup(text, run, style);
            let width = novaplot_text::measure(&markup, style).width;
            cur.push(Piece {
                markup,
                code: run.code,
                width,
            });
        }
    };
    let finish = |cur: &mut Vec<Piece>, out: &mut Vec<Word>| {
        if !cur.is_empty() {
            let pieces = std::mem::take(cur);
            let width = pieces.iter().map(|p| p.width).sum();
            out.push(Word { pieces, width });
        }
    };
    for run in runs {
        if run.code {
            push(&mut cur, &run.text, run);
            continue;
        }
        let mut parts = run.text.split(char::is_whitespace).peekable();
        while let Some(part) = parts.next() {
            push(&mut cur, part, run);
            if parts.peek().is_some() {
                finish(&mut cur, &mut out);
            }
        }
    }
    finish(&mut cur, &mut out);
    out
}

/// Breaks styled runs into lines of at most `max_width` (a single over-long word gets a line
/// of its own). Empty text gives no lines.
pub(super) fn wrap(runs: &[Inline], style: &TextStyle, max_width: f64) -> Vec<Line> {
    let space = space_width(style);
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Vec<Word> = Vec::new();
    let mut width = 0.0;
    for word in words(runs, style) {
        // The tolerance keeps text measured to fit exactly (table columns) on one line.
        if !cur.is_empty() && width + space + word.width > max_width + 1e-6 {
            lines.push(Line {
                words: std::mem::take(&mut cur),
                width,
                last: false,
            });
            width = 0.0;
        }
        width += if cur.is_empty() { 0.0 } else { space } + word.width;
        cur.push(word);
    }
    if !cur.is_empty() {
        lines.push(Line {
            words: cur,
            width,
            last: true,
        });
    }
    lines
}

/// Draws `markup` with its first baseline at (`x`, `baseline`); returns its advance width.
pub(super) fn draw_text(
    out: &mut Vec<Primitive>,
    markup: &str,
    style: &TextStyle,
    x: f64,
    baseline: f64,
) -> f64 {
    let layout = novaplot_text::layout(markup, style);
    let at = Affine::translate((x, baseline - layout.metrics.baseline));
    for run in layout.runs {
        let [r, g, b, a] = run.color;
        out.push(FillPath::new(at * run.path, Color::from_rgba8(r, g, b, a)).into());
    }
    layout.metrics.width
}

/// Draws `line` in a box from `x` of width `width` with its baseline at `baseline`.
pub(super) fn draw_line(
    out: &mut Vec<Primitive>,
    line: &Line,
    style: &TextStyle,
    x: f64,
    width: f64,
    baseline: f64,
    align: Align,
) {
    let space = space_width(style);
    let slack = (width - line.width).max(0.0);
    let n = line.words.len();
    let mut gap = space;
    let mut pos = match align {
        Align::Left | Align::Justify => x,
        Align::Center => x + slack / 2.0,
        Align::Right => x + slack,
    };
    if align == Align::Justify && !line.last && n > 1 {
        let stretched = space + slack / (n - 1) as f64;
        // Very loose lines (a long unbreakable word follows) stay ragged.
        if stretched <= space * 3.5 {
            gap = stretched;
        }
    }
    for word in &line.words {
        for piece in &word.pieces {
            if piece.code {
                let s = style.size;
                let bg = RoundedRect::new(
                    pos - 1.5,
                    baseline - 0.8 * s,
                    pos + piece.width + 1.5,
                    baseline + 0.27 * s,
                    1.5,
                );
                let [r, g, b, a] = CODE_BG;
                out.push(FillPath::new(bg.to_path(0.05), Color::from_rgba8(r, g, b, a)).into());
            }
            draw_text(out, &piece.markup, style, pos, baseline);
            pos += piece.width;
        }
        pos += gap;
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse_inline;
    use super::*;

    #[test]
    fn greedy_breaking_respects_the_width() {
        let style = TextStyle {
            size: 10.0,
            ..TextStyle::default()
        };
        let text = "The quick brown fox jumps over the lazy dog. ".repeat(8);
        let lines = wrap(&parse_inline(&text), &style, 200.0);
        assert!(lines.len() > 3, "{} lines", lines.len());
        assert!(lines.iter().all(|l| l.width <= 200.0));
        assert!(lines.iter().filter(|l| l.last).count() == 1 && lines[lines.len() - 1].last);
        // Greedy: the first word of the next line would not have fitted.
        let space = space_width(&style);
        for pair in lines.windows(2) {
            assert!(pair[0].width + space + pair[1].words[0].width > 200.0);
        }
        // Each word appears once and in order.
        let n: usize = lines.iter().map(|l| l.words.len()).sum();
        assert_eq!(n, 9 * 8);
        assert!(wrap(&[], &style, 100.0).is_empty());
    }

    #[test]
    fn code_spans_do_not_break_and_markup_is_escaped() {
        let style = TextStyle::default();
        let lines = wrap(&parse_inline("a `b c d` x_1 **y**"), &style, 1000.0);
        assert_eq!(lines.len(), 1);
        let words = &lines[0].words;
        assert_eq!(words.len(), 4);
        assert!(words[1].pieces[0].code && words[1].pieces[0].markup.contains("b c d"));
        assert_eq!(words[2].pieces[0].markup, r"x\_1");
        assert_eq!(words[3].pieces[0].markup, "**y**");
        // Bold inside a bold base style is not opened again.
        let bold = TextStyle {
            bold: true,
            ..style
        };
        let lines = wrap(&parse_inline("**y**"), &bold, 1000.0);
        assert_eq!(lines[0].words[0].pieces[0].markup, "y");
    }
}
