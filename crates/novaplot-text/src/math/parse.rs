//! Parser for the math markup between `$…$`.

use super::{
    Accent, AtomClass, BIG_OPS, FracStyle, MathFont, MathNode, OPERATORS, char_class, symbol_char,
};
use crate::markup::{Delimiter, MAX_NESTING, MarkupError, is_combining};

/// Parses the formula whose opening `$` is at byte `start` of `src`.
///
/// Returns the formula and the offset just after the closing `$`.
pub(crate) fn parse_math(src: &str, start: usize) -> Result<(Vec<MathNode>, usize), MarkupError> {
    let mut p = Parser {
        src,
        pos: start + 1,
        depth: 0,
    };
    let nodes = p.list(None)?;
    match p.peek() {
        Some('$') => Ok((nodes, p.pos + 1)),
        Some('}') => Err(MarkupError::UnexpectedClose {
            pos: p.pos,
            delimiter: Delimiter::Brace,
        }),
        Some(_) => Err(MarkupError::UnexpectedClose {
            pos: p.pos,
            delimiter: Delimiter::Left,
        }),
        None => Err(MarkupError::Unclosed {
            pos: start,
            delimiter: Delimiter::Dollar,
        }),
    }
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    /// Atoms currently being parsed, one inside the other.
    depth: usize,
}

/// Characters that cannot start an atom or an argument.
const STOP: [char; 5] = ['}', '$', '^', '_', '\''];

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn skip_ws(&mut self) {
        let trimmed = self.rest().trim_start();
        self.pos = self.src.len() - trimmed.len();
    }

    /// Whether the input continues with `\name` (not followed by another letter).
    fn at_command(&self, name: &str) -> bool {
        self.rest()
            .strip_prefix('\\')
            .and_then(|r| r.strip_prefix(name))
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
    }

    /// Runs `f` one nesting level deeper, failing when that is too deep.
    fn nested<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, MarkupError>,
    ) -> Result<T, MarkupError> {
        if self.depth >= MAX_NESTING {
            return Err(MarkupError::TooDeep { pos: self.pos });
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    /// Parses items up to `}`, `$`, `\right`, the end of input or `close`.
    fn list(&mut self, close: Option<char>) -> Result<Vec<MathNode>, MarkupError> {
        self.nested(|p| p.list_inner(close))
    }

    fn list_inner(&mut self, close: Option<char>) -> Result<Vec<MathNode>, MarkupError> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            let Some(c) = self.peek() else { break };
            if matches!(c, '}' | '$') || Some(c) == close || self.at_command("right") {
                break;
            }
            let start = self.pos;
            match c {
                '^' | '_' => {
                    self.pos += 1;
                    let arg = self.argument(start, None)?;
                    attach(&mut out, c == '^', arg, start)?;
                }
                // The font's prime is already a raised, small glyph, so it follows the base
                // instead of becoming a superscript; `f'^2` puts the 2 after the prime.
                '\'' => {
                    self.pos += 1;
                    out.push(MathNode::Char {
                        ch: '′',
                        class: AtomClass::Ord,
                    });
                }
                _ if self.at_command("limits") || self.at_command("nolimits") => {
                    let on = self.at_command("limits");
                    self.pos += if on { 7 } else { 9 };
                    set_limits(out.last_mut(), on);
                }
                _ => {
                    let node = self.atom()?;
                    out.push(node);
                }
            }
        }
        Ok(out)
    }

    /// Parses one atom: a character, a group or a command with its arguments.
    ///
    /// Every chain of nested atoms and lists passes through `atom` or `list`, so both count
    /// towards the depth limit.
    fn atom(&mut self) -> Result<MathNode, MarkupError> {
        self.nested(Self::atom_inner)
    }

    fn atom_inner(&mut self) -> Result<MathNode, MarkupError> {
        let c = self.peek().expect("atom() called at end");
        match c {
            '{' => Ok(MathNode::Group(self.group()?)),
            '\\' => self.command(),
            _ => {
                self.pos += c.len_utf8();
                // A character with combining marks stays one atom, so `x^e\u{301}` keeps the
                // accent on the superscript.
                if self.peek().is_some_and(is_combining) {
                    let mut chars = vec![MathNode::Char {
                        ch: c,
                        class: char_class(c),
                    }];
                    while let Some(m) = self.peek().filter(|&m| is_combining(m)) {
                        self.pos += m.len_utf8();
                        chars.push(MathNode::Char {
                            ch: m,
                            class: AtomClass::Ord,
                        });
                    }
                    return Ok(MathNode::Group(chars));
                }
                Ok(match c {
                    '~' => MathNode::Space(6),
                    '-' => MathNode::Char {
                        ch: '−',
                        class: AtomClass::Bin,
                    },
                    '*' => MathNode::Char {
                        ch: '∗',
                        class: AtomClass::Bin,
                    },
                    _ => MathNode::Char {
                        ch: c,
                        class: char_class(c),
                    },
                })
            }
        }
    }

    /// Parses `{…}` at the current position.
    fn group(&mut self) -> Result<Vec<MathNode>, MarkupError> {
        let open = self.pos;
        self.pos += 1;
        let nodes = self.list(None)?;
        match self.peek() {
            Some('}') => {
                self.pos += 1;
                Ok(nodes)
            }
            Some('\\') => Err(MarkupError::Misnested {
                pos: self.pos,
                found: Delimiter::Left,
                open: Delimiter::Brace,
            }),
            _ => Err(MarkupError::Unclosed {
                pos: open,
                delimiter: Delimiter::Brace,
            }),
        }
    }

    /// Parses the argument of a script or command: a group or a single atom.
    ///
    /// `owner` is the offset of `^`/`_` or of the command's backslash; `command` its name.
    fn argument(
        &mut self,
        owner: usize,
        command: Option<&str>,
    ) -> Result<Vec<MathNode>, MarkupError> {
        self.skip_ws();
        let missing = || match command {
            Some(name) => MarkupError::MissingArgument {
                pos: owner,
                command: name.to_owned(),
            },
            None => MarkupError::MissingScriptArgument { pos: owner },
        };
        match self.peek() {
            Some('{') => self.group(),
            Some(c) if STOP.contains(&c) || self.at_command("right") => Err(missing()),
            Some(_) => Ok(vec![self.atom()?]),
            None => Err(missing()),
        }
    }

    /// Parses `\…` at the current position.
    fn command(&mut self) -> Result<MathNode, MarkupError> {
        let start = self.pos;
        self.pos += 1;
        let Some(c) = self.peek() else {
            return Err(MarkupError::TrailingBackslash { pos: start });
        };
        if !c.is_ascii_alphabetic() {
            self.pos += c.len_utf8();
            let ch = |ch, class| Ok(MathNode::Char { ch, class });
            return match c {
                ',' => Ok(MathNode::Space(3)),
                ':' | '>' => Ok(MathNode::Space(4)),
                ';' => Ok(MathNode::Space(5)),
                '!' => Ok(MathNode::Space(-3)),
                ' ' => Ok(MathNode::Space(6)),
                '{' => ch('{', AtomClass::Open),
                '}' => ch('}', AtomClass::Close),
                '|' => ch('‖', AtomClass::Ord),
                '\\' | '$' | '%' | '#' | '&' | '_' | '^' | '*' => ch(c, AtomClass::Ord),
                _ => Err(MarkupError::UnknownCommand {
                    pos: start,
                    name: c.to_string(),
                }),
            };
        }
        let len = self
            .rest()
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(self.rest().len());
        let name = &self.src[self.pos..self.pos + len];
        self.pos += len;
        let accent = match name {
            "hat" | "widehat" => Some(Accent::Hat),
            "bar" => Some(Accent::Bar),
            "vec" => Some(Accent::Vec),
            "dot" => Some(Accent::Dot),
            "ddot" => Some(Accent::Ddot),
            "tilde" | "widetilde" => Some(Accent::Tilde),
            "overline" => Some(Accent::Overline),
            _ => None,
        };
        if let Some(accent) = accent {
            let body = self.argument(start, Some(name))?;
            return Ok(MathNode::Accent { accent, body });
        }
        let font = match name {
            "mathrm" | "mathsf" | "mathup" => Some(MathFont::Roman),
            "mathbf" | "boldsymbol" => Some(MathFont::Bold),
            "mathit" => Some(MathFont::Italic),
            _ => None,
        };
        if let Some(font) = font {
            let body = self.argument(start, Some(name))?;
            return Ok(MathNode::Font { font, body });
        }
        let frac = match name {
            "frac" => Some(FracStyle::Auto),
            "dfrac" => Some(FracStyle::Display),
            "tfrac" => Some(FracStyle::Text),
            _ => None,
        };
        if let Some(style) = frac {
            let num = self.argument(start, Some(name))?;
            let den = self.argument(start, Some(name))?;
            return Ok(MathNode::Frac { num, den, style });
        }
        match name {
            "sqrt" => {
                self.skip_ws();
                let index = if self.peek() == Some('[') {
                    let open = self.pos;
                    self.pos += 1;
                    let index = self.list(Some(']'))?;
                    if self.peek() != Some(']') {
                        return Err(MarkupError::Unclosed {
                            pos: open,
                            delimiter: Delimiter::Bracket,
                        });
                    }
                    self.pos += 1;
                    Some(index)
                } else {
                    None
                };
                let body = self.argument(start, Some(name))?;
                return Ok(MathNode::Sqrt { index, body });
            }
            "left" => {
                let left = self.delimiter(start)?;
                let body = self.list(None)?;
                if !self.at_command("right") {
                    return Err(match self.peek() {
                        Some('}') => MarkupError::Misnested {
                            pos: self.pos,
                            found: Delimiter::Brace,
                            open: Delimiter::Left,
                        },
                        _ => MarkupError::Unclosed {
                            pos: start,
                            delimiter: Delimiter::Left,
                        },
                    });
                }
                let right_pos = self.pos;
                self.pos += "\\right".len();
                let right = self.delimiter(right_pos)?;
                return Ok(MathNode::Delimited { left, right, body });
            }
            "text" | "textrm" | "mbox" | "mathtext" => {
                return Ok(MathNode::Text(self.text_argument(start, name)?));
            }
            "operatorname" => {
                return Ok(MathNode::Operator {
                    name: self.text_argument(start, name)?,
                    limits: false,
                });
            }
            _ => {}
        }
        if let Some(mu) = match name {
            "quad" => Some(18),
            "qquad" => Some(36),
            "thinspace" => Some(3),
            "medspace" => Some(4),
            "thickspace" => Some(5),
            "negthinspace" => Some(-3),
            _ => None,
        } {
            return Ok(MathNode::Space(mu));
        }
        if let Some((_, symbol, limits)) = BIG_OPS.iter().find(|(n, ..)| *n == name) {
            return Ok(MathNode::BigOp {
                symbol: *symbol,
                limits: *limits,
            });
        }
        if let Some((op, limits)) = OPERATORS.iter().find(|(n, _)| *n == name) {
            return Ok(MathNode::Operator {
                name: (*op).to_owned(),
                limits: *limits,
            });
        }
        let ch = symbol_char(name).ok_or_else(|| MarkupError::UnknownCommand {
            pos: start,
            name: name.to_owned(),
        })?;
        Ok(MathNode::Char {
            ch,
            class: char_class(ch),
        })
    }

    /// Parses the delimiter after `\left` or `\right` (at `owner`); `None` for `.`.
    fn delimiter(&mut self, owner: usize) -> Result<Option<char>, MarkupError> {
        self.skip_ws();
        let invalid = |pos| MarkupError::InvalidDelimiter { pos };
        let pos = self.pos;
        let Some(c) = self.peek() else {
            return Err(invalid(owner));
        };
        self.pos += c.len_utf8();
        match c {
            '.' => Ok(None),
            '(' | ')' | '[' | ']' | '|' | '/' => Ok(Some(c)),
            '<' => Ok(Some('⟨')),
            '>' => Ok(Some('⟩')),
            '\\' => {
                let Some(c) = self.peek() else {
                    return Err(invalid(pos));
                };
                if !c.is_ascii_alphabetic() {
                    self.pos += c.len_utf8();
                    return match c {
                        '{' | '}' => Ok(Some(c)),
                        '|' => Ok(Some('‖')),
                        _ => Err(invalid(pos)),
                    };
                }
                let len = self
                    .rest()
                    .find(|ch: char| !ch.is_ascii_alphabetic())
                    .unwrap_or(self.rest().len());
                let name = &self.src[self.pos..self.pos + len];
                self.pos += len;
                match symbol_char(name) {
                    Some(
                        ch @ ('{' | '}' | '|' | '‖' | '⟨' | '⟩' | '⌊' | '⌋' | '⌈' | '⌉' | '\\'),
                    ) => Ok(Some(ch)),
                    _ => Err(invalid(pos)),
                }
            }
            _ => Err(invalid(pos)),
        }
    }

    /// Parses the braced text argument of `\text`, keeping spaces; `\x` escapes and named
    /// symbols work as in math mode.
    fn text_argument(&mut self, owner: usize, command: &str) -> Result<String, MarkupError> {
        self.skip_ws();
        if self.peek() != Some('{') {
            return Err(MarkupError::MissingArgument {
                pos: owner,
                command: command.to_owned(),
            });
        }
        let open = self.pos;
        self.pos += 1;
        let mut text = String::new();
        let mut depth = 0;
        while let Some(c) = self.peek() {
            match c {
                '}' if depth == 0 => {
                    self.pos += 1;
                    return Ok(text);
                }
                '{' | '}' => {
                    depth += if c == '{' { 1 } else { -1 };
                    self.pos += 1;
                }
                '\\' => {
                    let start = self.pos;
                    self.pos += 1;
                    let Some(e) = self.peek() else { break };
                    if e.is_ascii_alphabetic() {
                        let len = self
                            .rest()
                            .find(|ch: char| !ch.is_ascii_alphabetic())
                            .unwrap_or(self.rest().len());
                        let name = &self.src[self.pos..self.pos + len];
                        let ch = symbol_char(name).ok_or_else(|| MarkupError::UnknownCommand {
                            pos: start,
                            name: name.to_owned(),
                        })?;
                        text.push(ch);
                        self.pos += len;
                        if self.peek() == Some(' ') {
                            self.pos += 1;
                        }
                    } else {
                        text.push(e);
                        self.pos += e.len_utf8();
                    }
                }
                _ => {
                    text.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
        Err(MarkupError::Unclosed {
            pos: open,
            delimiter: Delimiter::Brace,
        })
    }
}

/// Attaches a sub- or superscript to the last node of `out` (or to an empty base).
fn attach(
    out: &mut Vec<MathNode>,
    sup: bool,
    arg: Vec<MathNode>,
    pos: usize,
) -> Result<(), MarkupError> {
    if let Some(MathNode::Scripts { sub: s, sup: p, .. }) = out.last_mut() {
        let slot = if sup { p } else { s };
        if slot.is_some() {
            return Err(MarkupError::DoubleScript { pos });
        }
        *slot = Some(arg);
        return Ok(());
    }
    let base = match out.last() {
        None | Some(MathNode::Space(_)) => MathNode::Group(Vec::new()),
        Some(_) => out.pop().expect("checked"),
    };
    let (sub, sup) = if sup {
        (None, Some(arg))
    } else {
        (Some(arg), None)
    };
    out.push(MathNode::Scripts {
        base: Box::new(base),
        sub,
        sup,
    });
    Ok(())
}

/// Applies `\limits`/`\nolimits` to an operator (possibly already carrying scripts).
fn set_limits(node: Option<&mut MathNode>, on: bool) {
    match node {
        Some(MathNode::BigOp { limits, .. } | MathNode::Operator { limits, .. }) => *limits = on,
        Some(MathNode::Scripts { base, .. }) => set_limits(Some(base), on),
        _ => {}
    }
}
