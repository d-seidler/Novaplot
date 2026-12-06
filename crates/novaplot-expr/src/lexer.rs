//! Hand-written lexer.

use crate::error::{ParseError, ParseErrorKind};
use crate::span::Span;
use unicode_normalization::char::is_combining_mark;

/// Kind of a lexical token.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// Numeric literal such as `1.5e-3`.
    Number(f64),
    /// String literal with escapes resolved.
    Str(String),
    /// Identifier, including names with special meaning (`col`, `i`, `pi`, `e`).
    Ident(String),
    /// Workbook qualifier `[Book1]`; holds the text between the brackets.
    Book(String),
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `^`
    Caret,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `==`
    EqEq,
    /// `!=`
    Ne,
    /// `&&`
    AndAnd,
    /// `||`
    OrOr,
    /// `!`
    Bang,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `,`
    Comma,
    /// End of input (always the last token, with an empty span).
    Eof,
}

/// A token with its source span.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What kind of token.
    pub kind: TokenKind,
    /// Byte range in the source.
    pub span: Span,
}

/// Splits `src` into tokens, ending with a [`TokenKind::Eof`] token.
///
/// Useful on its own for syntax highlighting. Stops at the first lexical error.
pub fn tokenize(src: &str) -> Result<Vec<Token>, ParseError> {
    let mut lexer = Lexer { src, pos: 0 };
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token()?;
        let eof = token.kind == TokenKind::Eof;
        tokens.push(token);
        if eof {
            return Ok(tokens);
        }
    }
}

pub(crate) fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

pub(crate) fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_combining_mark(c)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn eat_while(&mut self, pred: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&pred) {
            self.bump();
        }
    }

    fn error(&self, kind: ParseErrorKind, start: usize) -> ParseError {
        ParseError::new(kind, Span::new(start, self.pos))
    }

    fn next_token(&mut self) -> Result<Token, ParseError> {
        use TokenKind::*;
        self.eat_while(char::is_whitespace);
        let start = self.pos;
        let Some(c) = self.bump() else {
            return Ok(Token {
                kind: Eof,
                span: Span::new(start, start),
            });
        };
        let unexpected = |hint| ParseErrorKind::UnexpectedChar { ch: c, hint };
        let kind = match c {
            '+' => Plus,
            '-' => Minus,
            '*' => Star,
            '/' => Slash,
            '^' => Caret,
            '(' => LParen,
            ')' => RParen,
            ',' => Comma,
            '<' if self.eat('=') => Le,
            '<' => Lt,
            '>' if self.eat('=') => Ge,
            '>' => Gt,
            '!' if self.eat('=') => Ne,
            '!' => Bang,
            '=' if self.eat('=') => EqEq,
            '=' => return Err(self.error(unexpected(Some("==")), start)),
            '&' if self.eat('&') => AndAnd,
            '&' => return Err(self.error(unexpected(Some("&&")), start)),
            '|' if self.eat('|') => OrOr,
            '|' => return Err(self.error(unexpected(Some("||")), start)),
            '"' => self.string(start)?,
            '[' => self.book(start)?,
            '0'..='9' => self.number(start, false)?,
            '.' if self.peek().is_some_and(|d| d.is_ascii_digit()) => self.number(start, true)?,
            c if is_ident_start(c) => {
                self.eat_while(is_ident_continue);
                Ident(self.src[start..self.pos].to_owned())
            }
            _ => return Err(self.error(unexpected(None), start)),
        };
        Ok(Token {
            kind,
            span: Span::new(start, self.pos),
        })
    }

    /// Lexes the rest of a number whose first character (a digit, or `.` if `in_fraction`)
    /// has been consumed.
    fn number(&mut self, start: usize, in_fraction: bool) -> Result<TokenKind, ParseError> {
        self.eat_while(|c| c.is_ascii_digit());
        if !in_fraction && self.eat('.') {
            self.eat_while(|c| c.is_ascii_digit());
        }
        if self.eat('e') || self.eat('E') {
            if !self.eat('+') {
                self.eat('-');
            }
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return Err(self.error(ParseErrorKind::InvalidNumber, start));
            }
            self.eat_while(|c| c.is_ascii_digit());
        }
        match self.src[start..self.pos].parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(TokenKind::Number(v)),
            Ok(_) => Err(self.error(ParseErrorKind::NumberOutOfRange, start)),
            Err(_) => Err(self.error(ParseErrorKind::InvalidNumber, start)),
        }
    }

    /// Lexes a string literal after its opening quote.
    fn string(&mut self, start: usize) -> Result<TokenKind, ParseError> {
        let unterminated = ParseError::new(
            ParseErrorKind::UnterminatedString,
            Span::new(start, start + 1),
        );
        let mut value = String::new();
        loop {
            let escape_start = self.pos;
            match self.bump() {
                None => return Err(unterminated),
                Some('"') => return Ok(TokenKind::Str(value)),
                Some('\\') => match self.bump() {
                    None => return Err(unterminated),
                    Some('"') => value.push('"'),
                    Some('\\') => value.push('\\'),
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some('r') => value.push('\r'),
                    Some(c) => {
                        return Err(self.error(ParseErrorKind::InvalidEscape(c), escape_start));
                    }
                },
                Some(c) => value.push(c),
            }
        }
    }

    /// Lexes a `[Book]` qualifier after its opening bracket.
    fn book(&mut self, start: usize) -> Result<TokenKind, ParseError> {
        let name_start = self.pos;
        self.eat_while(|c| c != ']' && c != '\n');
        if !self.eat(']') {
            return Err(ParseError::new(
                ParseErrorKind::UnterminatedBookName,
                Span::new(start, start + 1),
            ));
        }
        let name = &self.src[name_start..self.pos - 1];
        if name.is_empty() {
            return Err(self.error(ParseErrorKind::EmptyBookName, start));
        }
        Ok(TokenKind::Book(name.to_owned()))
    }
}
