//! Autocompletion for formulas being typed: functions, constants, columns and other sheets.

use crate::builtins::builtins;
use crate::display::is_identifier;
use crate::lexer::{is_ident_continue, is_ident_start};

/// A column that completion can offer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompletionColumn {
    /// Short name, e.g. `B`.
    pub short_name: String,
    /// Long name, e.g. `Time (s)`; empty if none.
    pub long_name: String,
}

/// Another sheet whose columns can be referenced as `[Book]Sheet!col(…)`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompletionSheet {
    /// Workbook name (inside the brackets).
    pub book: String,
    /// Sheet name (before the `!`).
    pub sheet: String,
    /// Columns of the sheet.
    pub columns: Vec<CompletionColumn>,
}

impl CompletionSheet {
    /// The qualifier written before `col(`, e.g. `[Book2]Sheet1!` or `[Book2]"My sheet"!`.
    pub fn qualifier(&self) -> String {
        let sheet = if is_identifier(&self.sheet) {
            self.sheet.clone()
        } else {
            quote(&self.sheet)
        };
        format!("[{}]{sheet}!", self.book)
    }
}

/// What is known where the formula is written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompletionContext {
    /// Columns of the formula's own sheet.
    pub columns: Vec<CompletionColumn>,
    /// Other sheets of the project.
    pub sheets: Vec<CompletionSheet>,
}

/// What a completion inserts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    /// A built-in function; inserts `name(`.
    Function,
    /// A constant or the row index (`pi`, `e`, `i`).
    Constant,
    /// A column of the formula's sheet (short name or `col("Long name")`).
    Column,
    /// Another sheet; inserts `[Book]Sheet!col(`.
    Sheet,
}

/// One proposal for the text being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// What kind of thing it is.
    pub kind: CompletionKind,
    /// Text shown in the list, e.g. `round(x[, digits])` or `col("Time (s)")`.
    pub label: String,
    /// One-line help shown next to the label.
    pub detail: String,
    /// Byte offset in the typed prefix where the replaced fragment starts.
    pub start: usize,
    /// Text that replaces `prefix[start..]`.
    pub insert: String,
}

impl Completion {
    /// Applies the completion to `prefix` (the text before the cursor it was computed for).
    pub fn apply(&self, prefix: &str) -> String {
        format!("{}{}", &prefix[..self.start.min(prefix.len())], self.insert)
    }
}

/// Proposals for the end of `prefix`, the formula text before the cursor.
///
/// - An identifier being typed (`si`) gets columns of the sheet (by short name, and by long
///   name as `col("Long name")`), the constants and the functions starting with it, matched
///   case-insensitively. Nothing is proposed for an empty fragment, inside a number such as
///   `1e`, or when the fragment already is a column's short name.
/// - Directly after `col(` (also with a fragment, or an open `"` for long names) the columns
///   of that sheet are proposed, those of `[Book]Sheet!col(` from the named sheet.
/// - After an open `[` the other sheets are proposed as `[Book]Sheet!col(`.
///
/// Columns come first, then constants, then functions (in the order of [`builtins`]).
pub fn completions(prefix: &str, context: &CompletionContext) -> Vec<Completion> {
    let (string, bracket) = open_string_or_bracket(prefix);
    if let Some(q) = string {
        return match column_target(&prefix[..q], context) {
            Some(columns) => long_names(columns, &prefix[q + 1..], q, true),
            None => Vec::new(),
        };
    }
    if let Some(b) = bracket {
        let fragment = prefix[b + 1..].to_lowercase();
        return context
            .sheets
            .iter()
            .filter(|s| s.book.to_lowercase().starts_with(&fragment))
            .map(|s| {
                let insert = format!("{}col(", s.qualifier());
                Completion {
                    kind: CompletionKind::Sheet,
                    label: insert.clone(),
                    detail: format!("{} columns of sheet {}", s.columns.len(), s.sheet),
                    start: b,
                    insert,
                }
            })
            .collect();
    }
    let start = prefix
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_ident_continue(c))
        .last()
        .map_or(prefix.len(), |(i, _)| i);
    let fragment = &prefix[start..];
    let before = &prefix[..start];
    if before
        .chars()
        .next_back()
        .is_some_and(|c| c.is_ascii_digit() || c == '.')
        || fragment.chars().next().is_some_and(|c| !is_ident_start(c))
    {
        return Vec::new();
    }
    if let Some(columns) = column_target(before, context) {
        let lower = fragment.to_lowercase();
        let mut out: Vec<Completion> = columns
            .iter()
            .filter(|c| c.short_name.to_lowercase().starts_with(&lower))
            .map(|c| Completion {
                kind: CompletionKind::Column,
                label: c.short_name.clone(),
                detail: column_detail(c),
                start,
                insert: format!("{})", c.short_name),
            })
            .collect();
        if fragment.is_empty() {
            out.extend(long_names(columns, "", start, true));
        }
        return out;
    }
    if fragment.is_empty() || context.columns.iter().any(|c| c.short_name == fragment) {
        return Vec::new();
    }
    let lower = fragment.to_lowercase();
    let mut out: Vec<Completion> = context
        .columns
        .iter()
        .filter(|c| c.short_name.to_lowercase().starts_with(&lower))
        .map(|c| Completion {
            kind: CompletionKind::Column,
            label: c.short_name.clone(),
            detail: column_detail(c),
            start,
            insert: c.short_name.clone(),
        })
        .collect();
    let by_long_name: Vec<Completion> = long_names(&context.columns, fragment, start, false)
        .into_iter()
        .filter(|c| !out.iter().any(|o| o.detail == c.detail))
        .collect();
    out.extend(by_long_name);
    for (name, detail) in CONSTANTS {
        if name.starts_with(&lower) {
            out.push(Completion {
                kind: CompletionKind::Constant,
                label: (*name).to_owned(),
                detail: (*detail).to_owned(),
                start,
                insert: (*name).to_owned(),
            });
        }
    }
    for b in builtins().iter().filter(|b| b.name.starts_with(&lower)) {
        out.push(Completion {
            kind: CompletionKind::Function,
            label: b.signature.to_owned(),
            detail: b.doc.to_owned(),
            start,
            insert: format!("{}(", b.name),
        });
    }
    out
}

/// Constants and the row index, with their help.
const CONSTANTS: &[(&str, &str)] = &[
    ("i", "Row number (0, 1, 2, …)"),
    ("pi", "π = 3.14159…"),
    ("e", "Euler's number e = 2.71828…"),
];

/// Byte offsets of an unclosed string's opening `"` and of an unclosed `[`, if the prefix
/// ends inside one.
fn open_string_or_bracket(prefix: &str) -> (Option<usize>, Option<usize>) {
    let (mut string, mut bracket) = (None, None);
    let mut escaped = false;
    for (i, c) in prefix.char_indices() {
        if string.is_some() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => string = None,
                _ => {}
            }
        } else if bracket.is_some() {
            if c == ']' {
                bracket = None;
            }
        } else if c == '"' {
            string = Some(i);
        } else if c == '[' {
            bracket = Some(i);
        }
    }
    (string, bracket)
}

/// If `before` ends with `col(` (optionally followed by spaces), the columns it refers to:
/// those of the sheet named by a `[Book]Sheet!` qualifier in front of it, else the own ones.
fn column_target<'a>(
    before: &str,
    context: &'a CompletionContext,
) -> Option<&'a [CompletionColumn]> {
    let head = before.trim_end().strip_suffix('(')?.trim_end();
    if head.len() < 3 || !head.is_char_boundary(head.len() - 3) {
        return None;
    }
    let (qualifier, name) = head.split_at(head.len() - 3);
    if !name.eq_ignore_ascii_case("col")
        || qualifier.chars().next_back().is_some_and(is_ident_continue)
    {
        return None;
    }
    if !qualifier.ends_with('!') {
        return Some(&context.columns);
    }
    context
        .sheets
        .iter()
        .find(|s| qualifier.ends_with(&s.qualifier()))
        .map(|s| s.columns.as_slice())
}

/// Columns whose long name contains `fragment` (case-insensitively), written as
/// `col("Long name")`, or only as `"Long name")` after `col(` when `in_col`.
fn long_names(
    columns: &[CompletionColumn],
    fragment: &str,
    start: usize,
    in_col: bool,
) -> Vec<Completion> {
    let lower = fragment.to_lowercase();
    columns
        .iter()
        .filter(|c| !c.long_name.is_empty() && c.long_name.to_lowercase().contains(&lower))
        .map(|c| {
            let quoted = quote(&c.long_name);
            Completion {
                kind: CompletionKind::Column,
                label: format!("col({quoted})"),
                detail: column_detail(c),
                start,
                insert: if in_col {
                    format!("{quoted})")
                } else {
                    format!("col({quoted})")
                },
            }
        })
        .collect()
}

fn column_detail(c: &CompletionColumn) -> String {
    if c.long_name.is_empty() {
        format!("Column {}", c.short_name)
    } else {
        format!("Column {}: {}", c.short_name, c.long_name)
    }
}

/// `s` as a string literal.
fn quote(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Where in `source` an error message rendered by [`ParseError::render`](crate::ParseError::render)
/// or [`EvalError::render`](crate::EvalError::render) points, as a byte offset; `None` if the
/// message carries no position.
pub fn rendered_error_offset(rendered: &str, source: &str) -> Option<usize> {
    let rest = rendered.split_once(" --> line ")?.1;
    let (line, rest) = rest.split_once(", column ")?;
    let line: usize = line.trim().parse().ok()?;
    let column: usize = rest
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()?;
    let start = source
        .split_inclusive('\n')
        .take(line.checked_sub(1)?)
        .map(str::len)
        .sum::<usize>();
    let text = source.get(start..)?;
    let offset = text
        .char_indices()
        .nth(column.checked_sub(1)?)
        .map_or(text.len(), |(i, _)| i);
    Some(start + offset)
}
