//! Parse errors and their rendering.

use std::collections::BTreeMap;
use std::fmt;

use crate::span::Span;

/// What went wrong while lexing or parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// A character that cannot start any token, with an optional suggested replacement.
    UnexpectedChar {
        /// The offending character.
        ch: char,
        /// Suggested operator, e.g. `==` for a single `=`.
        hint: Option<&'static str>,
    },
    /// A string literal without a closing quote. The span points at the opening quote.
    UnterminatedString,
    /// An unknown escape sequence `\c` in a string literal.
    InvalidEscape(char),
    /// A malformed number, e.g. an exponent without digits (`1e`).
    InvalidNumber,
    /// A number literal too large to represent as `f64`.
    NumberOutOfRange,
    /// A `[Book` qualifier without a closing `]` on the same line.
    UnterminatedBookName,
    /// An empty workbook qualifier `[]`.
    EmptyBookName,
    /// An operand was required but something else was found.
    ExpectedExpression {
        /// Description of what was found.
        found: String,
    },
    /// A specific token was required but something else was found.
    UnexpectedToken {
        /// Description of what was expected.
        expected: &'static str,
        /// Description of what was found.
        found: String,
    },
    /// A `(` was never closed. The error span is where `)` was expected.
    UnclosedDelimiter {
        /// Span of the opening `(`.
        open: Span,
    },
    /// A `)` without a matching `(`.
    UnmatchedClose,
    /// Comparisons chained without `&&`, e.g. `a < b < c`. The span is the second operator.
    ChainedComparison,
    /// The expression is nested more deeply than [`MAX_DEPTH`](crate::MAX_DEPTH) levels
    /// (parentheses, operators or calls), which could overflow the stack when it is evaluated.
    /// The span is where the limit was exceeded.
    TooDeep,
}

impl ParseErrorKind {
    /// A secondary location that [`ParseError::render`] marks with `-`.
    fn related(&self) -> Option<Span> {
        match self {
            ParseErrorKind::UnclosedDelimiter { open } => Some(*open),
            _ => None,
        }
    }
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseErrorKind::UnexpectedChar { ch, hint } => {
                write!(f, "unexpected character '{}'", ch.escape_debug())?;
                if let Some(hint) = hint {
                    write!(f, "; did you mean '{hint}'?")?;
                }
                Ok(())
            }
            ParseErrorKind::UnterminatedString => {
                f.write_str("unterminated string literal: missing closing '\"'")
            }
            ParseErrorKind::InvalidEscape(c) => write!(
                f,
                "invalid escape sequence '\\{}' in string literal; \
                 valid escapes are \\\" \\\\ \\n \\t \\r",
                c.escape_debug()
            ),
            ParseErrorKind::InvalidNumber => {
                f.write_str("invalid number literal: the exponent needs digits, e.g. '1e-3'")
            }
            ParseErrorKind::NumberOutOfRange => f.write_str("number literal is too large"),
            ParseErrorKind::UnterminatedBookName => {
                f.write_str("unterminated workbook name: missing closing ']'")
            }
            ParseErrorKind::EmptyBookName => f.write_str("workbook name in '[]' is empty"),
            ParseErrorKind::ExpectedExpression { found } => {
                write!(f, "expected an expression, found {found}")
            }
            ParseErrorKind::UnexpectedToken { expected, found } => {
                write!(f, "expected {expected}, found {found}")
            }
            ParseErrorKind::UnclosedDelimiter { .. } => {
                f.write_str("expected ')' to close '(' opened here")
            }
            ParseErrorKind::UnmatchedClose => f.write_str("unmatched ')' without an opening '('"),
            ParseErrorKind::ChainedComparison => f.write_str(
                "comparison operators cannot be chained; combine them with '&&', \
                 e.g. 'a < b && b < c'",
            ),
            ParseErrorKind::TooDeep => write!(
                f,
                "the expression is nested too deeply (more than {} levels of parentheses, \
                 operators or function calls)",
                crate::MAX_DEPTH
            ),
        }
    }
}

/// A lexing or parsing error with the location it refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// What went wrong.
    pub kind: ParseErrorKind,
    /// Where it went wrong (may be empty, e.g. at end of input).
    pub span: Span,
}

impl ParseError {
    /// Creates an error.
    pub fn new(kind: ParseErrorKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Renders the error with the affected source line(s) and carets, for example:
    ///
    /// ```text
    /// error: expected ')' to close '(' opened here
    ///  --> line 1, column 7
    ///   |
    /// 1 | f(a, b
    ///   |  -    ^
    /// ```
    ///
    /// `^` marks the error location, `-` a related location (such as the unclosed `(`).
    /// Columns count characters, not bytes; tabs are shown as single spaces.
    pub fn render(&self, source: &str) -> String {
        render_diagnostic(&self.to_string(), self.span, self.kind.related(), source)
    }
}

/// Renders `message` with the affected source line(s), `^` under `span` and `-` under
/// `related`. Shared by [`ParseError::render`] and [`crate::EvalError::render`].
pub(crate) fn render_diagnostic(
    message: &str,
    span: Span,
    related: Option<Span>,
    source: &str,
) -> String {
    let (line, col) = line_col(source, span.start);
    let mut out = format!(
        "error: {}\n --> line {}, column {}\n",
        message,
        line + 1,
        col + 1
    );

    // line index -> marker row (one char per source char)
    let mut rows: BTreeMap<usize, Vec<char>> = BTreeMap::new();
    let mut marks = Vec::new();
    if let Some(related) = related {
        marks.push((related, '-'));
    }
    marks.push((span, '^'));
    for (span, marker) in marks {
        let (line, col) = line_col(source, span.start);
        let text = line_text(source, line);
        let line_len = text.chars().count();
        let end = clamp(source, span.end.max(span.start));
        let width = source[clamp(source, span.start)..end]
            .chars()
            .take_while(|&c| c != '\n')
            .count()
            .max(1);
        let row = rows.entry(line).or_default();
        let needed = (col + width).max(line_len);
        if row.len() < needed {
            row.resize(needed, ' ');
        }
        row[col..col + width].fill(marker);
    }

    let gutter = rows.keys().last().map_or(1, |l| (l + 1).to_string().len());
    out.push_str(&format!("{:gutter$} |\n", ""));
    for (line, row) in rows {
        let text = line_text(source, line).replace('\t', " ");
        let markers: String = row.into_iter().collect();
        out.push_str(&format!("{:>gutter$} | {}\n", line + 1, text));
        out.push_str(&format!("{:gutter$} | {}\n", "", markers.trim_end()));
    }
    out
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl std::error::Error for ParseError {}

/// Clamps a byte offset to the source length and back to a char boundary.
fn clamp(source: &str, pos: usize) -> usize {
    let mut pos = pos.min(source.len());
    while !source.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// Zero-based line and character column of a byte offset.
fn line_col(source: &str, pos: usize) -> (usize, usize) {
    let before = &source[..clamp(source, pos)];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[line_start..].chars().count())
}

/// Text of a zero-based line, without the line terminator.
fn line_text(source: &str, line: usize) -> &str {
    let text = source.split('\n').nth(line).unwrap_or("");
    text.strip_suffix('\r').unwrap_or(text)
}
