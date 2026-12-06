//! Pratt parser.

use crate::ast::{BinaryOp, ColumnName, ColumnRef, Constant, Expr, ExprKind, UnaryOp};
use crate::error::{ParseError, ParseErrorKind};
use crate::lexer::{Token, TokenKind, tokenize};
use crate::span::Span;

/// Binding power of the operand of a prefix operator. Between `*` (11, 12) and `^` (15, 13),
/// so `-a * b` is `(-a) * b` and `-a^b` is `-(a^b)`.
const PREFIX_BP: u8 = 13;

/// Deepest nesting [`parse`] accepts: parentheses, function calls, unary operators and right
/// operands (including right-associative `^` chains). Evaluating, printing and dropping a tree
/// recurse over this nesting, so deeper input is rejected with [`ParseErrorKind::TooDeep`]
/// instead of overflowing the stack. Left-associative chains such as a sum of many terms
/// (`A + B + C + …`) are processed in loops and may be any length.
pub const MAX_DEPTH: usize = 256;

/// An expression with its nesting depth (1 for a leaf): the left operand of a binary node
/// counts as the same level, every other operand as one level deeper.
type Parsed = (Expr, usize);

/// Parses a complete expression.
///
/// ```
/// use novaplot_expr::parse;
/// let expr = parse("col(B) * 2 + sin(pi * i / 10)").unwrap();
/// assert_eq!(expr.to_string(), "col(B) * 2 + sin(pi * i / 10)");
/// ```
pub fn parse(src: &str) -> Result<Expr, ParseError> {
    let mut parser = Parser {
        src,
        tokens: tokenize(src)?,
        pos: 0,
        nesting: 0,
    };
    let (expr, _) = parser.expr_bp(0)?;
    let next = parser.peek();
    match next.kind {
        TokenKind::Eof => Ok(expr),
        TokenKind::RParen => Err(ParseError::new(ParseErrorKind::UnmatchedClose, next.span)),
        _ => Err(parser.unexpected("an operator or end of input")),
    }
}

impl std::str::FromStr for Expr {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse(s)
    }
}

/// Left and right binding powers of infix operators.
fn infix(kind: &TokenKind) -> Option<(BinaryOp, u8, u8)> {
    let op = match kind {
        TokenKind::OrOr => BinaryOp::Or,
        TokenKind::AndAnd => BinaryOp::And,
        TokenKind::EqEq => BinaryOp::Eq,
        TokenKind::Ne => BinaryOp::Ne,
        TokenKind::Lt => BinaryOp::Lt,
        TokenKind::Le => BinaryOp::Le,
        TokenKind::Gt => BinaryOp::Gt,
        TokenKind::Ge => BinaryOp::Ge,
        TokenKind::Plus => BinaryOp::Add,
        TokenKind::Minus => BinaryOp::Sub,
        TokenKind::Star => BinaryOp::Mul,
        TokenKind::Slash => BinaryOp::Div,
        TokenKind::Caret => return Some((BinaryOp::Pow, 15, PREFIX_BP)),
        _ => return None,
    };
    let left = op.precedence() * 2 - 1;
    Some((op, left, left + 1))
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    /// Current recursion depth of `expr_bp`.
    nesting: usize,
}

impl Parser<'_> {
    /// Fails with [`ParseErrorKind::TooDeep`] at `span` if `depth` exceeds [`MAX_DEPTH`].
    fn check_depth(depth: usize, span: Span) -> Result<usize, ParseError> {
        if depth > MAX_DEPTH {
            Err(ParseError::new(ParseErrorKind::TooDeep, span))
        } else {
            Ok(depth)
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind_at(&self, offset: usize) -> &TokenKind {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.pos + offset).min(last)].kind
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    /// Human-readable description of a token for error messages.
    fn describe(&self, token: &Token) -> String {
        let text = token.span.slice(self.src).unwrap_or("");
        match token.kind {
            TokenKind::Eof => "end of input".to_owned(),
            TokenKind::Number(_) => format!("number '{text}'"),
            TokenKind::Str(_) => "a string literal".to_owned(),
            TokenKind::Ident(_) => format!("identifier '{text}'"),
            TokenKind::Book(_) => format!("workbook name '{text}'"),
            _ => format!("'{text}'"),
        }
    }

    fn unexpected(&self, expected: &'static str) -> ParseError {
        let next = self.peek();
        ParseError::new(
            ParseErrorKind::UnexpectedToken {
                expected,
                found: self.describe(next),
            },
            next.span,
        )
    }

    /// Consumes a `)` closing the `(` at `open`, returning its span.
    fn expect_close(&mut self, open: Span) -> Result<Span, ParseError> {
        if self.peek().kind == TokenKind::RParen {
            Ok(self.bump().span)
        } else {
            Err(ParseError::new(
                ParseErrorKind::UnclosedDelimiter { open },
                self.peek().span,
            ))
        }
    }

    fn expr_bp(&mut self, min_bp: u8) -> Result<Parsed, ParseError> {
        self.nesting += 1;
        let result = Self::check_depth(self.nesting, self.peek().span)
            .and_then(|_| self.expr_bp_inner(min_bp));
        self.nesting -= 1;
        result
    }

    fn expr_bp_inner(&mut self, min_bp: u8) -> Result<Parsed, ParseError> {
        let (mut lhs, mut height) = self.prefix()?;
        // The comparison applied by the previous iteration, to reject `a < b < c`.
        let mut last_comparison: Option<BinaryOp> = None;
        while let Some((op, left_bp, right_bp)) = infix(&self.peek().kind) {
            if left_bp < min_bp {
                break;
            }
            if last_comparison.is_some_and(|prev| prev.precedence() == op.precedence()) {
                return Err(ParseError::new(
                    ParseErrorKind::ChainedComparison,
                    self.peek().span,
                ));
            }
            let op_span = self.bump().span;
            let (rhs, rhs_height) = self.expr_bp(right_bp)?;
            // The left operand continues the chain and adds no depth (see `Parsed`).
            height = Self::check_depth(height.max(rhs_height + 1), op_span)?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr::new(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
            last_comparison = op.is_comparison().then_some(op);
        }
        Ok((lhs, height))
    }

    /// An operand. The recursive cases have functions of their own so that the frames on the
    /// recursion path stay small (deep nesting must not overflow the stack in debug builds).
    fn prefix(&mut self) -> Result<Parsed, ParseError> {
        match (&self.peek().kind, self.peek_kind_at(1)) {
            (TokenKind::Minus | TokenKind::Bang, _) => self.unary(),
            (TokenKind::LParen, _) => self.paren(),
            (TokenKind::Ident(name), TokenKind::LParen) if name != "col" => self.call(),
            _ => self.atom(),
        }
    }

    /// `-x` or `!x`.
    fn unary(&mut self) -> Result<Parsed, ParseError> {
        let token = self.bump();
        let op = if token.kind == TokenKind::Minus {
            UnaryOp::Neg
        } else {
            UnaryOp::Not
        };
        let (operand, height) = self.expr_bp(PREFIX_BP)?;
        let height = Self::check_depth(height + 1, token.span)?;
        let span = token.span.to(operand.span);
        let operand = Box::new(operand);
        Ok((Expr::new(ExprKind::Unary { op, operand }, span), height))
    }

    /// `( expr )`.
    fn paren(&mut self) -> Result<Parsed, ParseError> {
        let open = self.bump().span;
        let (mut inner, height) = self.expr_bp(0)?;
        let close = self.expect_close(open)?;
        inner.span = open.to(close);
        Ok((inner, height))
    }

    /// Operands without subexpressions: literals, names and column references.
    fn atom(&mut self) -> Result<Parsed, ParseError> {
        let token = self.bump();
        let span = token.span;
        let kind = match token.kind {
            TokenKind::Number(v) => ExprKind::Number(v),
            TokenKind::Str(s) if *self.peek_kind_at(0) == TokenKind::Bang => {
                self.bump();
                return self.column_ref(span, None, Some(s)).map(|e| (e, 1));
            }
            TokenKind::Str(s) => ExprKind::String(s),
            TokenKind::Book(book) => {
                let sheet = self.sheet_qualifier();
                return self.column_ref(span, Some(book), sheet).map(|e| (e, 1));
            }
            TokenKind::Ident(name) => match self.peek_kind_at(0) {
                TokenKind::Bang => {
                    self.bump();
                    return self.column_ref(span, None, Some(name)).map(|e| (e, 1));
                }
                TokenKind::LParen if name == "col" => {
                    // Re-enter column_ref at the `col` token.
                    self.pos -= 1;
                    return self.column_ref(span, None, None).map(|e| (e, 1));
                }
                _ => match name.as_str() {
                    "col" => return Err(self.unexpected("'(' after 'col'")),
                    "i" => ExprKind::RowIndex,
                    "pi" => ExprKind::Constant(Constant::Pi),
                    "e" => ExprKind::Constant(Constant::E),
                    _ => ExprKind::Ident(name),
                },
            },
            _ => {
                return Err(ParseError::new(
                    ParseErrorKind::ExpectedExpression {
                        found: self.describe(&token),
                    },
                    span,
                ));
            }
        };
        Ok((Expr::new(kind, span), 1))
    }

    /// After `[Book]`: consumes an optional `Sheet!` or `"Sheet"!`.
    fn sheet_qualifier(&mut self) -> Option<String> {
        if *self.peek_kind_at(1) != TokenKind::Bang {
            return None;
        }
        let name = match self.peek_kind_at(0) {
            TokenKind::Ident(name) | TokenKind::Str(name) => name.clone(),
            _ => return None,
        };
        self.bump();
        self.bump();
        Some(name)
    }

    /// Parses `col(Name)` or `col("Long name")` after any qualifiers; `start` is the span of
    /// the first token of the reference.
    fn column_ref(
        &mut self,
        start: Span,
        book: Option<String>,
        sheet: Option<String>,
    ) -> Result<Expr, ParseError> {
        let is_col = matches!(&self.peek().kind, TokenKind::Ident(n) if n == "col");
        if !is_col || *self.peek_kind_at(1) != TokenKind::LParen {
            return Err(self.unexpected(if sheet.is_some() {
                "'col(...)' after sheet qualifier"
            } else {
                "'col(...)' or a sheet name after workbook qualifier"
            }));
        }
        self.bump();
        let open = self.bump().span;
        let column = match &self.peek().kind {
            TokenKind::Ident(name) => ColumnName::Short(name.clone()),
            TokenKind::Str(name) => ColumnName::Long(name.clone()),
            _ => {
                return Err(self.unexpected("a column short name or \"long name\" in col(...)"));
            }
        };
        self.bump();
        let close = self.expect_close(open)?;
        Ok(Expr::new(
            ExprKind::ColumnRef(ColumnRef {
                book,
                sheet,
                column,
            }),
            start.to(close),
        ))
    }

    /// Parses a call `name(args…)`.
    fn call(&mut self) -> Result<Parsed, ParseError> {
        let token = self.bump();
        let (TokenKind::Ident(name), name_span) = (token.kind, token.span) else {
            unreachable!("prefix checked for an identifier");
        };
        let open = self.bump().span;
        let mut args = Vec::new();
        let mut height = 1;
        if self.peek().kind != TokenKind::RParen {
            loop {
                let (arg, arg_height) = self.expr_bp(0)?;
                height = Self::check_depth(height.max(arg_height + 1), arg.span)?;
                args.push(arg);
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        let close = self.expect_close(open)?;
        Ok((
            Expr::new(
                ExprKind::Call {
                    name,
                    name_span,
                    args,
                },
                name_span.to(close),
            ),
            height,
        ))
    }
}
