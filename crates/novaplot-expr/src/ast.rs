//! Abstract syntax tree.

use crate::span::Span;

/// An expression node with its source span.
///
/// Spans of parenthesized expressions include the parentheses, so `(a + b)` in `(a + b) * c`
/// covers bytes `0..7`. Equality compares spans too; use [`Expr::strip_spans`] to compare
/// structure only.
///
/// Long left-associative chains such as `A + B + C + …` form a deep left spine of
/// [`ExprKind::Binary`] nodes. Cloning, comparing, dropping, walking, printing and evaluating
/// follow such spines in a loop, so their recursion depth is the nesting depth that
/// [`parse`](crate::parse) limits, not the length of the chain. (`Debug` is derived and does
/// recurse.)
#[derive(Debug)]
pub struct Expr {
    /// What kind of expression this is.
    pub kind: ExprKind,
    /// Byte range in the source text.
    pub span: Span,
}

/// The different kinds of expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// Numeric literal. The parser only produces finite, non-negative values; a leading minus
    /// is a [`UnaryOp::Neg`] node.
    Number(f64),
    /// String literal with escape sequences already resolved.
    String(String),
    /// A bare identifier such as `x` or `A`. Whether it names a column (by short name), a
    /// variable or a fit parameter is decided later, by whoever resolves the expression.
    Ident(String),
    /// The row index `i`.
    RowIndex,
    /// A built-in constant (`pi`, `e`).
    Constant(Constant),
    /// An explicit column reference, e.g. `col(A)` or `[Book1]Sheet1!col("Time")`.
    ColumnRef(ColumnRef),
    /// Function call `name(args…)`.
    Call {
        /// Function name.
        name: String,
        /// Span of the function name alone.
        name_span: Span,
        /// Arguments in source order.
        args: Vec<Expr>,
    },
    /// Prefix operator application.
    Unary {
        /// The operator.
        op: UnaryOp,
        /// The operand.
        operand: Box<Expr>,
    },
    /// Binary operator application.
    Binary {
        /// The operator.
        op: BinaryOp,
        /// Left operand.
        lhs: Box<Expr>,
        /// Right operand.
        rhs: Box<Expr>,
    },
}

/// Built-in named constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Constant {
    /// π, written `pi`.
    Pi,
    /// Euler's number, written `e`.
    E,
}

impl Constant {
    /// The source spelling of the constant.
    pub const fn name(self) -> &'static str {
        match self {
            Constant::Pi => "pi",
            Constant::E => "e",
        }
    }

    /// The numeric value of the constant.
    pub const fn value(self) -> f64 {
        match self {
            Constant::Pi => std::f64::consts::PI,
            Constant::E => std::f64::consts::E,
        }
    }
}

/// Prefix operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    /// Arithmetic negation `-x`.
    Neg,
    /// Logical not `!x`.
    Not,
}

impl UnaryOp {
    /// The source spelling of the operator.
    pub const fn symbol(self) -> &'static str {
        match self {
            UnaryOp::Neg => "-",
            UnaryOp::Not => "!",
        }
    }
}

/// Infix operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `^` (right-associative)
    Pow,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `&&`
    And,
    /// `||`
    Or,
}

/// Precedence level of unary operators (see the table in the crate docs).
pub(crate) const UNARY_PRECEDENCE: u8 = 7;
/// Precedence level of atoms (literals, names, calls, column references).
pub(crate) const ATOM_PRECEDENCE: u8 = 9;

impl BinaryOp {
    /// The source spelling of the operator.
    pub const fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Pow => "^",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::Eq => "==",
            BinaryOp::Ne => "!=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
        }
    }

    /// Precedence level, 1 (loosest, `||`) to 8 (tightest, `^`), as in the crate docs table.
    pub const fn precedence(self) -> u8 {
        match self {
            BinaryOp::Or => 1,
            BinaryOp::And => 2,
            BinaryOp::Eq | BinaryOp::Ne => 3,
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => 4,
            BinaryOp::Add | BinaryOp::Sub => 5,
            BinaryOp::Mul | BinaryOp::Div => 6,
            BinaryOp::Pow => 8,
        }
    }

    /// Whether this is a comparison or equality operator (these do not chain).
    pub const fn is_comparison(self) -> bool {
        matches!(self.precedence(), 3 | 4)
    }
}

/// An explicit reference to a worksheet column.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ColumnRef {
    /// Workbook name from a `[Book]` qualifier, if any.
    pub book: Option<String>,
    /// Sheet name from a `Sheet!` qualifier, if any.
    pub sheet: Option<String>,
    /// The column itself.
    pub column: ColumnName,
}

/// How a column is named inside `col(…)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ColumnName {
    /// Short name, written as an identifier: `col(B)`.
    Short(String),
    /// Long name, written as a string: `col("Time (s)")`.
    Long(String),
}

impl Expr {
    /// Creates a node.
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Takes the node's kind. (`Expr` implements `Drop`, so its fields cannot be moved out.)
    pub fn into_kind(mut self) -> ExprKind {
        std::mem::replace(&mut self.kind, ExprKind::RowIndex)
    }

    /// Visits this node and all descendants in pre-order (parent before children, children
    /// left to right).
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Expr)) {
        let (spine, bottom) = self.left_spine();
        spine.iter().for_each(|node| f(node));
        f(bottom);
        match &bottom.kind {
            ExprKind::Call { args, .. } => args.iter().for_each(|a| a.walk(f)),
            ExprKind::Unary { operand, .. } => operand.walk(f),
            ExprKind::Binary { .. } => unreachable!("the spine ends at a non-binary node"),
            ExprKind::Number(_)
            | ExprKind::String(_)
            | ExprKind::Ident(_)
            | ExprKind::RowIndex
            | ExprKind::Constant(_)
            | ExprKind::ColumnRef(_) => {}
        }
        for node in spine.iter().rev() {
            if let ExprKind::Binary { rhs, .. } = &node.kind {
                rhs.walk(f);
            }
        }
    }

    /// The chain of binary nodes reached from `self` through left operands (outermost first,
    /// empty if `self` is not binary) and the first non-binary node at its end.
    pub(crate) fn left_spine(&self) -> (Vec<&Expr>, &Expr) {
        let mut spine = Vec::new();
        let mut node = self;
        while let ExprKind::Binary { lhs, .. } = &node.kind {
            spine.push(node);
            node = lhs;
        }
        (spine, node)
    }

    /// All explicit column references (`col(…)` forms), deduplicated, in order of first
    /// appearance. Bare identifiers that may name columns are in [`Expr::free_identifiers`].
    pub fn column_refs(&self) -> Vec<&ColumnRef> {
        let mut out: Vec<&ColumnRef> = Vec::new();
        self.walk(&mut |e| {
            if let ExprKind::ColumnRef(c) = &e.kind
                && !out.contains(&c)
            {
                out.push(c);
            }
        });
        out
    }

    /// All bare identifiers (`ExprKind::Ident`), deduplicated, in order of first appearance.
    ///
    /// Function names, `i`, `pi` and `e` are not included. The caller resolves the rest, e.g.
    /// as column short names, variables or fit parameters.
    pub fn free_identifiers(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        self.walk(&mut |e| {
            if let ExprKind::Ident(name) = &e.kind
                && !out.contains(&name.as_str())
            {
                out.push(name);
            }
        });
        out
    }

    /// Returns the tree with every span (including call name spans) reset to
    /// [`Span::default`], so that trees can be compared by structure alone.
    pub fn strip_spans(mut self) -> Self {
        self.clear_spans();
        self
    }

    fn clear_spans(&mut self) {
        let mut stack = vec![self];
        while let Some(e) = stack.pop() {
            e.span = Span::default();
            match &mut e.kind {
                ExprKind::Call {
                    name_span, args, ..
                } => {
                    *name_span = Span::default();
                    stack.extend(args.iter_mut());
                }
                ExprKind::Unary { operand, .. } => stack.push(operand),
                ExprKind::Binary { lhs, rhs, .. } => {
                    stack.push(lhs);
                    stack.push(rhs);
                }
                ExprKind::Number(_)
                | ExprKind::String(_)
                | ExprKind::Ident(_)
                | ExprKind::RowIndex
                | ExprKind::Constant(_)
                | ExprKind::ColumnRef(_) => {}
            }
        }
    }

    /// Precedence level used for printing; atoms bind tightest.
    pub(crate) fn precedence(&self) -> u8 {
        match &self.kind {
            ExprKind::Binary { op, .. } => op.precedence(),
            ExprKind::Unary { .. } => UNARY_PRECEDENCE,
            _ => ATOM_PRECEDENCE,
        }
    }
}

impl Clone for Expr {
    fn clone(&self) -> Self {
        let (spine, bottom) = self.left_spine();
        let mut out = Expr::new(bottom.kind.clone(), bottom.span);
        for node in spine.iter().rev() {
            if let ExprKind::Binary { op, rhs, .. } = &node.kind {
                let kind = ExprKind::Binary {
                    op: *op,
                    lhs: Box::new(out),
                    rhs: rhs.clone(),
                };
                out = Expr::new(kind, node.span);
            }
        }
        out
    }
}

impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        let (mut a, mut b) = (self, other);
        let mut right = Vec::new();
        loop {
            if a.span != b.span {
                return false;
            }
            match (&a.kind, &b.kind) {
                (
                    ExprKind::Binary {
                        op: p,
                        lhs: l1,
                        rhs: r1,
                    },
                    ExprKind::Binary {
                        op: q,
                        lhs: l2,
                        rhs: r2,
                    },
                ) => {
                    if p != q {
                        return false;
                    }
                    right.push((r1, r2));
                    (a, b) = (l1, l2);
                }
                (x, y) => {
                    if x != y {
                        return false;
                    }
                    break;
                }
            }
        }
        right.iter().all(|(x, y)| x == y)
    }
}

impl Drop for Expr {
    fn drop(&mut self) {
        // Children are detached onto a heap stack, so dropping never recurses.
        fn detach(kind: &mut ExprKind, out: &mut Vec<Expr>) {
            let take = |e: &mut Box<Expr>| {
                std::mem::replace(&mut **e, Expr::new(ExprKind::RowIndex, Span::default()))
            };
            match kind {
                ExprKind::Unary { operand, .. } => out.push(take(operand)),
                ExprKind::Binary { lhs, rhs, .. } => {
                    out.push(take(lhs));
                    out.push(take(rhs));
                }
                ExprKind::Call { args, .. } => out.append(args),
                _ => {}
            }
        }
        if !matches!(
            self.kind,
            ExprKind::Unary { .. } | ExprKind::Binary { .. } | ExprKind::Call { .. }
        ) {
            return;
        }
        let mut stack = Vec::new();
        detach(&mut self.kind, &mut stack);
        while let Some(mut e) = stack.pop() {
            detach(&mut e.kind, &mut stack);
        }
    }
}
