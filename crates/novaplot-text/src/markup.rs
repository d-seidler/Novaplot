//! Label markup: syntax tree and parser.
//!
//! | Markup                       | Meaning                                         |
//! |------------------------------|-------------------------------------------------|
//! | `x^{2}`, `x^2`               | superscript (group or a single character)       |
//! | `x_{i}`, `x_i`               | subscript (group or a single character)         |
//! | `**bold**`                   | bold                                            |
//! | `*italic*`                   | italic                                          |
//! | `{color=#rrggbb}…{/color}`   | colour (`#rrggbbaa` also accepted)              |
//! | `\alpha` … `\omega`          | Greek lower case, `\Alpha` … `\Omega` upper case |
//! | `\mu`, `\deg`                | μ, °                                            |
//! | `\\ \^ \_ \{ \} \*`          | the literal character                           |
//! | `\newline` (or a real `\n`)  | line break                                      |
//! | `$…$`, `\$`                  | LaTeX-style math (see [`crate::math`]), a literal `$` |
//!
//! `\\` already stands for a literal backslash, so the line break command is `\newline` rather
//! than LaTeX's `\\`. A line break inside a script or style group ends the line; the group
//! continues on the next line.
//!
//! Scripts, bold, italic and colour nest freely. One space directly after a named command is
//! swallowed, as in LaTeX, so `\mu m` gives `μm` and `\deg C` gives `°C`. Any other Unicode text
//! passes through unchanged. Error positions are byte offsets into the input.

use std::fmt;

use crate::math;
pub use crate::math::MathNode;

/// A node of the parsed label markup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// Literal text (escapes and symbol commands already resolved).
    Text(String),
    /// Styled group.
    Group {
        /// What the group does to its contents.
        kind: GroupKind,
        /// Contents of the group.
        children: Vec<Node>,
    },
    /// A formula written between `$…$`.
    Math(Vec<MathNode>),
}

/// The effect of a [`Node::Group`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    /// Smaller, raised text (`^{…}`).
    Superscript,
    /// Smaller, lowered text (`_{…}`).
    Subscript,
    /// Bold text (`**…**`).
    Bold,
    /// Italic text (`*…*`).
    Italic,
    /// Coloured text (`{color=#rrggbb}…{/color}`), RGBA.
    Color([u8; 4]),
}

/// A delimiter that opens or closes a group, used in error messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    /// `{` … `}` of a script group.
    Brace,
    /// `**`.
    Bold,
    /// `*`.
    Italic,
    /// `{color=…}` … `{/color}`.
    Color,
    /// `$` … `$` around a formula.
    Dollar,
    /// `\left` … `\right` in a formula.
    Left,
    /// `[` … `]` of `\sqrt[n]{…}`.
    Bracket,
}

impl fmt::Display for Delimiter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Delimiter::Brace => "'{'",
            Delimiter::Bold => "'**'",
            Delimiter::Italic => "'*'",
            Delimiter::Color => "'{color=…}'",
            Delimiter::Dollar => "'$'",
            Delimiter::Left => "'\\left'",
            Delimiter::Bracket => "'['",
        })
    }
}

/// A markup syntax error. `pos` is a byte offset into the input.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MarkupError {
    /// `\name` is not a known command.
    #[error("unknown command '\\{name}' at {pos}")]
    UnknownCommand {
        /// Offset of the backslash.
        pos: usize,
        /// The command name without the backslash.
        name: String,
    },
    /// The input ends with a single backslash.
    #[error("backslash at end of text at {pos}")]
    TrailingBackslash {
        /// Offset of the backslash.
        pos: usize,
    },
    /// `^` or `_` is not followed by a group or a character.
    #[error("'^' or '_' at {pos} needs an argument, e.g. x^{{2}}")]
    MissingScriptArgument {
        /// Offset of the `^` or `_`.
        pos: usize,
    },
    /// A group was opened but never closed.
    #[error("{delimiter} opened at {pos} is never closed")]
    Unclosed {
        /// Offset of the opening delimiter.
        pos: usize,
        /// The opening delimiter.
        delimiter: Delimiter,
    },
    /// A closing delimiter without a matching open group.
    #[error("closing {delimiter} at {pos} has no matching opening")]
    UnexpectedClose {
        /// Offset of the closing delimiter.
        pos: usize,
        /// The delimiter that was closed.
        delimiter: Delimiter,
    },
    /// A group is closed while an inner group is still open, or a style is opened twice.
    #[error("{found} at {pos} overlaps {open}, which must be closed first")]
    Misnested {
        /// Offset of the offending delimiter.
        pos: usize,
        /// The offending delimiter.
        found: Delimiter,
        /// The innermost open group.
        open: Delimiter,
    },
    /// `{…}` that is neither a script group, `{color=…}` nor `{/color}`.
    #[error("unknown tag '{{{tag}}}' at {pos}; write \\{{ for a literal brace")]
    UnknownTag {
        /// Offset of the `{`.
        pos: usize,
        /// Tag contents between the braces (up to the end of the text if unterminated).
        tag: String,
    },
    /// `{color=…}` with a value that is not `#rrggbb` or `#rrggbbaa`.
    #[error("invalid colour '{value}' at {pos}, expected #rrggbb")]
    InvalidColor {
        /// Offset of the `{`.
        pos: usize,
        /// The colour value as written.
        value: String,
    },
    /// A second superscript or subscript on the same base (`x^2^3`).
    #[error("double script at {pos}; use braces, e.g. {{x^2}}^3")]
    DoubleScript {
        /// Offset of the second `^` or `_`.
        pos: usize,
    },
    /// A math command such as `\frac` lacks an argument.
    #[error("'\\{command}' at {pos} needs an argument in braces")]
    MissingArgument {
        /// Offset of the command's backslash.
        pos: usize,
        /// The command name without the backslash.
        command: String,
    },
    /// `\left` or `\right` is not followed by a delimiter such as `(` or `.`.
    #[error("invalid delimiter at {pos}; use ( ) [ ] | \\{{ \\}} or .")]
    InvalidDelimiter {
        /// Offset of the delimiter (or of `\left`/`\right` at the end of the text).
        pos: usize,
    },
    /// Groups or formula parts are nested deeper than [`MAX_NESTING`].
    #[error("nesting deeper than {MAX_NESTING} levels at {pos}")]
    TooDeep {
        /// Offset of the group or command that is one level too deep.
        pos: usize,
    },
}

/// Deepest nesting of groups in markup and of parts of a formula; deeper input is an error
/// rather than exhausting the stack while it is laid out.
pub const MAX_NESTING: usize = 64;

impl MarkupError {
    /// Byte offset of the error in the input.
    pub fn pos(&self) -> usize {
        match self {
            MarkupError::UnknownCommand { pos, .. }
            | MarkupError::TrailingBackslash { pos }
            | MarkupError::MissingScriptArgument { pos }
            | MarkupError::DoubleScript { pos }
            | MarkupError::MissingArgument { pos, .. }
            | MarkupError::InvalidDelimiter { pos }
            | MarkupError::TooDeep { pos }
            | MarkupError::Unclosed { pos, .. }
            | MarkupError::UnexpectedClose { pos, .. }
            | MarkupError::Misnested { pos, .. }
            | MarkupError::UnknownTag { pos, .. }
            | MarkupError::InvalidColor { pos, .. } => *pos,
        }
    }
}

/// Greek letter names in alphabetical order. Upper case is the same name capitalised.
const GREEK: [&str; 24] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
    "lambda", "mu", "nu", "xi", "omicron", "pi", "rho", "sigma", "tau", "upsilon", "phi", "chi",
    "psi", "omega",
];

/// Resolves a named command (without backslash) to its character.
pub fn command_char(name: &str) -> Option<char> {
    match name {
        "deg" => return Some('°'),
        "newline" => return Some('\n'),
        _ => {}
    }
    let mut chars = name.chars();
    let first = chars.next()?;
    let upper = first.is_ascii_uppercase();
    let lower: String = first.to_ascii_lowercase().to_string() + chars.as_str();
    let index = GREEK.iter().position(|g| *g == lower)? as u32;
    // Skip U+03C2 / U+03A2 (final sigma / unassigned) between rho and sigma.
    let offset = index + u32::from(index >= 17);
    let base = if upper { 0x391 } else { 0x3B1 };
    char::from_u32(base + offset)
}

/// Characters that have a meaning in markup and must be escaped with `\` to appear literally.
const SPECIAL: [char; 7] = ['\\', '^', '_', '{', '}', '*', '$'];

/// An open group on the parser stack.
struct Frame {
    kind: GroupKind,
    delimiter: Delimiter,
    pos: usize,
    children: Vec<Node>,
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    root: Vec<Node>,
    stack: Vec<Frame>,
}

/// Parses label markup into a syntax tree.
pub fn parse(src: &str) -> Result<Vec<Node>, MarkupError> {
    let mut p = Parser {
        src,
        pos: 0,
        root: Vec::new(),
        stack: Vec::new(),
    };
    p.run()?;
    Ok(p.root)
}

/// Appends text to a node list, merging with a preceding text node.
fn push_text(nodes: &mut Vec<Node>, s: &str) {
    if let Some(Node::Text(t)) = nodes.last_mut() {
        t.push_str(s);
    } else {
        nodes.push(Node::Text(s.to_owned()));
    }
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn current(&mut self) -> &mut Vec<Node> {
        match self.stack.last_mut() {
            Some(frame) => &mut frame.children,
            None => &mut self.root,
        }
    }

    fn run(&mut self) -> Result<(), MarkupError> {
        while let Some(c) = self.peek() {
            let start = self.pos;
            match c {
                '\\' => {
                    let ch = self.escape()?;
                    push_text(self.current(), ch.encode_utf8(&mut [0; 4]));
                }
                '^' | '_' => {
                    let kind = if c == '^' {
                        GroupKind::Superscript
                    } else {
                        GroupKind::Subscript
                    };
                    self.pos += 1;
                    self.script(kind, start)?;
                }
                '*' => self.star(start)?,
                '$' => {
                    let (nodes, end) = math::parse_math(self.src, start)?;
                    self.pos = end;
                    self.current().push(Node::Math(nodes));
                }
                '{' => self.open_brace(start)?,
                '}' => {
                    self.pos += 1;
                    self.close(Delimiter::Brace, start)?;
                }
                _ => {
                    self.pos += c.len_utf8();
                    let s = &self.src[start..self.pos];
                    push_text(self.current(), s);
                }
            }
        }
        match self.stack.pop() {
            Some(frame) => Err(MarkupError::Unclosed {
                pos: frame.pos,
                delimiter: frame.delimiter,
            }),
            None => Ok(()),
        }
    }

    /// Parses `\x` or `\name` at the current position and returns the character it stands for.
    fn escape(&mut self) -> Result<char, MarkupError> {
        let start = self.pos;
        self.pos += 1;
        let Some(c) = self.peek() else {
            return Err(MarkupError::TrailingBackslash { pos: start });
        };
        if SPECIAL.contains(&c) {
            self.pos += 1;
            return Ok(c);
        }
        let len = self
            .rest()
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(self.rest().len());
        if len == 0 {
            return Err(MarkupError::UnknownCommand {
                pos: start,
                name: c.to_string(),
            });
        }
        let name = &self.src[self.pos..self.pos + len];
        let ch = command_char(name).ok_or_else(|| MarkupError::UnknownCommand {
            pos: start,
            name: name.to_owned(),
        })?;
        self.pos += len;
        if self.peek() == Some(' ') {
            self.pos += 1;
        }
        Ok(ch)
    }

    /// Parses the argument after `^` or `_` (already consumed; `start` is its offset).
    fn script(&mut self, kind: GroupKind, start: usize) -> Result<(), MarkupError> {
        match self.peek() {
            Some('{') => {
                self.pos += 1;
                self.open(Frame {
                    kind,
                    delimiter: Delimiter::Brace,
                    pos: start + 1,
                    children: Vec::new(),
                })
            }
            Some('\\') => {
                let mut s = self.escape()?.to_string();
                self.combining_marks(&mut s);
                self.current().push(Node::Group {
                    kind,
                    children: vec![Node::Text(s)],
                });
                Ok(())
            }
            Some(c) if !c.is_whitespace() && !SPECIAL.contains(&c) => {
                self.pos += c.len_utf8();
                let mut s = c.to_string();
                self.combining_marks(&mut s);
                self.current().push(Node::Group {
                    kind,
                    children: vec![Node::Text(s)],
                });
                Ok(())
            }
            _ => Err(MarkupError::MissingScriptArgument { pos: start }),
        }
    }

    /// Moves combining marks and variation selectors that follow into `s`, so a one-character
    /// script argument keeps the accents of its character.
    fn combining_marks(&mut self, s: &mut String) {
        while let Some(c) = self.peek().filter(|&c| is_combining(c)) {
            s.push(c);
            self.pos += c.len_utf8();
        }
    }

    /// Handles `*` or `**`: closes the innermost group if it matches, else opens a new one.
    ///
    /// `**` means bold, except that it closes an inner italic group when bold is already open
    /// (so `***x***` is bold italic).
    fn star(&mut self, start: usize) -> Result<(), MarkupError> {
        let is_open = |p: &Self, d| p.stack.iter().any(|f: &Frame| f.delimiter == d);
        let innermost = self.stack.last().map(|f| f.delimiter);
        let delimiter = if !self.rest().starts_with("**")
            || (innermost == Some(Delimiter::Italic) && is_open(self, Delimiter::Bold))
        {
            Delimiter::Italic
        } else {
            Delimiter::Bold
        };
        self.pos += if delimiter == Delimiter::Bold { 2 } else { 1 };
        if innermost == Some(delimiter) {
            return self.close(delimiter, start);
        }
        if let Some(open) = innermost.filter(|_| is_open(self, delimiter)) {
            return Err(MarkupError::Misnested {
                pos: start,
                found: delimiter,
                open,
            });
        }
        let kind = if delimiter == Delimiter::Bold {
            GroupKind::Bold
        } else {
            GroupKind::Italic
        };
        self.open(Frame {
            kind,
            delimiter,
            pos: start,
            children: Vec::new(),
        })
    }

    /// Handles `{color=…}` and `{/color}` (a bare `{` is an error).
    fn open_brace(&mut self, start: usize) -> Result<(), MarkupError> {
        let Some(len) = self.rest().find('}') else {
            return Err(MarkupError::UnknownTag {
                pos: start,
                tag: self.rest()[1..].to_owned(),
            });
        };
        let tag = &self.src[start + 1..start + len];
        self.pos = start + len + 1;
        if tag == "/color" {
            return self.close(Delimiter::Color, start);
        }
        let Some(value) = tag.strip_prefix("color=") else {
            return Err(MarkupError::UnknownTag {
                pos: start,
                tag: tag.to_owned(),
            });
        };
        let color = parse_color(value).ok_or_else(|| MarkupError::InvalidColor {
            pos: start,
            value: value.to_owned(),
        })?;
        self.open(Frame {
            kind: GroupKind::Color(color),
            delimiter: Delimiter::Color,
            pos: start,
            children: Vec::new(),
        })
    }

    /// Opens a group, failing when that nests too deep.
    fn open(&mut self, frame: Frame) -> Result<(), MarkupError> {
        if self.stack.len() >= MAX_NESTING {
            return Err(MarkupError::TooDeep { pos: frame.pos });
        }
        self.stack.push(frame);
        Ok(())
    }

    /// Closes the innermost group, which must have been opened with `delimiter`.
    fn close(&mut self, delimiter: Delimiter, pos: usize) -> Result<(), MarkupError> {
        let Some(frame) = self.stack.pop() else {
            return Err(MarkupError::UnexpectedClose { pos, delimiter });
        };
        if frame.delimiter != delimiter {
            return Err(MarkupError::Misnested {
                pos,
                found: delimiter,
                open: frame.delimiter,
            });
        }
        let node = Node::Group {
            kind: frame.kind,
            children: frame.children,
        };
        self.current().push(node);
        Ok(())
    }
}

/// Combining diacritical marks and variation selectors, which belong to the preceding character.
pub(crate) fn is_combining(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Parses `#rrggbb` or `#rrggbbaa`.
fn parse_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Node {
        Node::Text(s.to_owned())
    }

    fn group(kind: GroupKind, children: Vec<Node>) -> Node {
        Node::Group { kind, children }
    }

    #[test]
    fn plain_and_unicode_pass_through() {
        assert_eq!(parse("").unwrap(), vec![]);
        assert_eq!(parse("Hällo µ → 1").unwrap(), vec![text("Hällo µ → 1")]);
    }

    #[test]
    fn scripts_nest() {
        use GroupKind::*;
        assert_eq!(
            parse("x^{2}").unwrap(),
            vec![text("x"), group(Superscript, vec![text("2")])]
        );
        assert_eq!(
            parse("x_i^2").unwrap(),
            vec![
                text("x"),
                group(Subscript, vec![text("i")]),
                group(Superscript, vec![text("2")])
            ]
        );
        assert_eq!(
            parse("e^{-x_{0}^{2}}").unwrap(),
            vec![
                text("e"),
                group(
                    Superscript,
                    vec![
                        text("-x"),
                        group(Subscript, vec![text("0")]),
                        group(Superscript, vec![text("2")])
                    ]
                )
            ]
        );
        assert_eq!(
            parse(r"x^\alpha").unwrap(),
            vec![text("x"), group(Superscript, vec![text("α")])]
        );
    }

    #[test]
    fn single_character_script_keeps_its_combining_marks() {
        use GroupKind::*;
        assert_eq!(
            parse("x^e\u{301}\u{302}y").unwrap(),
            vec![
                text("x"),
                group(Superscript, vec![text("e\u{301}\u{302}")]),
                text("y")
            ]
        );
        assert_eq!(
            parse("x_\\alpha\u{303}").unwrap(),
            vec![text("x"), group(Subscript, vec![text("α\u{303}")])]
        );
    }

    #[test]
    fn bold_italic_color() {
        use GroupKind::*;
        assert_eq!(
            parse("a **b** *c*").unwrap(),
            vec![
                text("a "),
                group(Bold, vec![text("b")]),
                text(" "),
                group(Italic, vec![text("c")])
            ]
        );
        assert_eq!(
            parse("***x***").unwrap(),
            vec![group(Bold, vec![group(Italic, vec![text("x")])])]
        );
        assert_eq!(
            parse("**a *b* c**").unwrap(),
            vec![group(
                Bold,
                vec![text("a "), group(Italic, vec![text("b")]), text(" c")]
            )]
        );
        assert_eq!(
            parse("{color=#ff0080}r{/color}{color=#00000080}k{/color}").unwrap(),
            vec![
                group(Color([255, 0, 128, 255]), vec![text("r")]),
                group(Color([0, 0, 0, 128]), vec![text("k")])
            ]
        );
    }

    #[test]
    fn escapes_and_commands() {
        assert_eq!(
            parse(r"\\ \^ \_ \{ \} \*").unwrap(),
            vec![text(r"\ ^ _ { } *")]
        );
        assert_eq!(
            parse(r"25 \deg C, 3 \mu m").unwrap(),
            vec![text("25 °C, 3 μm")]
        );
        assert_eq!(
            parse(r"\alpha{color=#000000}x{/color}").unwrap()[0],
            text("α")
        );
    }

    #[test]
    fn greek_code_points() {
        let lower: String = GREEK.iter().map(|g| command_char(g).unwrap()).collect();
        assert_eq!(lower, "αβγδεζηθικλμνξοπρστυφχψω");
        let upper: String = GREEK
            .iter()
            .map(|g| {
                let name = g[..1].to_uppercase() + &g[1..];
                command_char(&name).unwrap()
            })
            .collect();
        assert_eq!(upper, "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ");
        assert_eq!(command_char("mu"), Some('\u{03BC}'));
        assert_eq!(command_char("Omega"), Some('\u{03A9}'));
        assert_eq!(command_char("deg"), Some('\u{00B0}'));
        assert_eq!(command_char("newline"), Some('\n'));
        assert_eq!(parse(r"a\newline b").unwrap(), vec![text("a\nb")]);
        assert_eq!(command_char("aLPHA"), None);
    }

    #[test]
    fn errors() {
        use Delimiter as D;
        use MarkupError as E;
        let cases: Vec<(&str, MarkupError)> = vec![
            (
                r"a \foo",
                E::UnknownCommand {
                    pos: 2,
                    name: "foo".into(),
                },
            ),
            (
                r"\1",
                E::UnknownCommand {
                    pos: 0,
                    name: "1".into(),
                },
            ),
            (r"ab\", E::TrailingBackslash { pos: 2 }),
            ("x^", E::MissingScriptArgument { pos: 1 }),
            ("x_ i", E::MissingScriptArgument { pos: 1 }),
            ("x^}", E::MissingScriptArgument { pos: 1 }),
            (
                "x^{2",
                E::Unclosed {
                    pos: 2,
                    delimiter: D::Brace,
                },
            ),
            (
                "a **b",
                E::Unclosed {
                    pos: 2,
                    delimiter: D::Bold,
                },
            ),
            (
                "*b",
                E::Unclosed {
                    pos: 0,
                    delimiter: D::Italic,
                },
            ),
            (
                "{color=#ff0000}red",
                E::Unclosed {
                    pos: 0,
                    delimiter: D::Color,
                },
            ),
            (
                "a}",
                E::UnexpectedClose {
                    pos: 1,
                    delimiter: D::Brace,
                },
            ),
            (
                "a{/color}",
                E::UnexpectedClose {
                    pos: 1,
                    delimiter: D::Color,
                },
            ),
            (
                "x^{**2}**",
                E::Misnested {
                    pos: 6,
                    found: D::Brace,
                    open: D::Bold,
                },
            ),
            (
                "*a **b* c**",
                E::Misnested {
                    pos: 6,
                    found: D::Italic,
                    open: D::Bold,
                },
            ),
            (
                "{color=#ff0000}**a{/color}**",
                E::Misnested {
                    pos: 18,
                    found: D::Color,
                    open: D::Bold,
                },
            ),
            (
                "{b}",
                E::UnknownTag {
                    pos: 0,
                    tag: "b".into(),
                },
            ),
            (
                "a{b",
                E::UnknownTag {
                    pos: 1,
                    tag: "b".into(),
                },
            ),
            (
                "{color=red}x{/color}",
                E::InvalidColor {
                    pos: 0,
                    value: "red".into(),
                },
            ),
            (
                "{color=#12345}x{/color}",
                E::InvalidColor {
                    pos: 0,
                    value: "#12345".into(),
                },
            ),
        ];
        for (src, expected) in cases {
            let err = parse(src).unwrap_err();
            assert_eq!(err, expected, "input {src:?}");
            assert!(!err.to_string().is_empty());
        }
    }
}
