//! Vectorized evaluator: walks the tree once and operates on whole columns at each node.

use std::sync::Arc;

use crate::ast::{BinaryOp, ColumnName, ColumnRef, Expr, ExprKind, UnaryOp};
use crate::builtins::{Builtin, builtin, builtin_names, suggest};
use crate::eval_error::{EvalError, EvalErrorKind};
use crate::span::Span;
use crate::value::{Context, Value};

/// Evaluates `expr` column-wise against `ctx`.
///
/// Each node is evaluated once over whole vectors; there is no per-row tree walking.
///
/// # Semantics
///
/// - Scalars broadcast against vectors; vectors of different lengths are an error.
/// - Missing values are `NaN` and propagate through arithmetic. All comparisons involving
///   `NaN` are false, including `!=`.
/// - Booleans used as numbers are `1`/`0`; numbers used as booleans are true when non-zero
///   and not `NaN`.
/// - Text supports only comparisons (`==`, `!=`, and lexicographic `<` etc.) and `if`.
/// - `i` is the 1-based row index `1..=row_count`; `pi` and `e` are constants.
/// - A bare identifier is looked up with [`Context::variable`] first, then as a column short
///   name with [`Context::column`]. If neither knows it, `NaN` (any case) is a missing value.
/// - Division follows IEEE 754 (`1/0 = inf`, `0/0 = NaN`); `^` is `powf`.
/// - Function names are case-insensitive; see [`builtins`](crate::builtins).
pub fn eval(expr: &Expr, ctx: &dyn Context) -> Result<Value, EvalError> {
    Evaluator { ctx }.eval(expr)
}

/// A scalar or a vector of `T`, the typed form of a [`Value`] that kernels operate on.
#[derive(Debug, Clone)]
pub(crate) enum Sv<T> {
    S(T),
    V(Arc<[T]>),
}

impl<T: Clone> Sv<T> {
    pub(crate) fn get(&self, k: usize) -> T {
        match self {
            Sv::S(x) => x.clone(),
            Sv::V(v) => v[k].clone(),
        }
    }

    /// Scalars become a vector of `n` copies.
    pub(crate) fn into_vec(self, n: usize) -> Arc<[T]> {
        match self {
            Sv::S(x) => vec![x; n].into(),
            Sv::V(v) => v,
        }
    }
}

/// Applies `f` elementwise.
pub(crate) fn map<A, R>(a: &Sv<A>, f: impl Fn(&A) -> R) -> Sv<R> {
    match a {
        Sv::S(x) => Sv::S(f(x)),
        Sv::V(v) => Sv::V(v.iter().map(f).collect()),
    }
}

/// Applies `f` elementwise with broadcasting. Vector lengths must already be checked.
fn zip<A, B, R>(a: &Sv<A>, b: &Sv<B>, f: impl Fn(&A, &B) -> R) -> Sv<R> {
    match (a, b) {
        (Sv::S(x), Sv::S(y)) => Sv::S(f(x, y)),
        (Sv::S(x), Sv::V(v)) => Sv::V(v.iter().map(|y| f(x, y)).collect()),
        (Sv::V(u), Sv::S(y)) => Sv::V(u.iter().map(|x| f(x, y)).collect()),
        (Sv::V(u), Sv::V(v)) => Sv::V(u.iter().zip(v.iter()).map(|(x, y)| f(x, y)).collect()),
    }
}

impl From<Sv<f64>> for Value {
    fn from(v: Sv<f64>) -> Self {
        match v {
            Sv::S(x) => Value::Number(x),
            Sv::V(v) => Value::Numbers(v),
        }
    }
}

impl From<Sv<bool>> for Value {
    fn from(v: Sv<bool>) -> Self {
        match v {
            Sv::S(b) => Value::Bool(b),
            Sv::V(v) => Value::Bools(v),
        }
    }
}

impl From<Sv<Arc<str>>> for Value {
    fn from(v: Sv<Arc<str>>) -> Self {
        match v {
            Sv::S(s) => Value::Text(s.to_string()),
            Sv::V(v) => Value::Texts(v),
        }
    }
}

fn bool_to_f64(b: bool) -> f64 {
    f64::from(u8::from(b))
}

fn f64_to_bool(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

pub(crate) fn is_text(v: &Value) -> bool {
    matches!(v, Value::Text(_) | Value::Texts(_))
}

fn is_boolean(v: &Value) -> bool {
    matches!(v, Value::Bool(_) | Value::Bools(_))
}

/// An evaluated subexpression with its span, for error reporting.
pub(crate) struct Operand {
    pub(crate) value: Value,
    pub(crate) span: Span,
}

impl Operand {
    fn type_error(&self, context: impl FnOnce() -> String, expected: &'static str) -> EvalError {
        EvalError::new(
            EvalErrorKind::TypeMismatch {
                context: context(),
                expected,
                found: self.value.type_name(),
            },
            self.span,
        )
    }

    pub(crate) fn num(&self, context: impl FnOnce() -> String) -> Result<Sv<f64>, EvalError> {
        Ok(match &self.value {
            Value::Number(x) => Sv::S(*x),
            Value::Bool(b) => Sv::S(bool_to_f64(*b)),
            Value::Numbers(v) => Sv::V(v.clone()),
            Value::Bools(v) => Sv::V(v.iter().map(|&b| bool_to_f64(b)).collect()),
            Value::Text(_) | Value::Texts(_) => return Err(self.type_error(context, "numbers")),
        })
    }

    pub(crate) fn boolean(&self, context: impl FnOnce() -> String) -> Result<Sv<bool>, EvalError> {
        Ok(match &self.value {
            Value::Bool(b) => Sv::S(*b),
            Value::Number(x) => Sv::S(f64_to_bool(*x)),
            Value::Bools(v) => Sv::V(v.clone()),
            Value::Numbers(v) => Sv::V(v.iter().map(|&x| f64_to_bool(x)).collect()),
            Value::Text(_) | Value::Texts(_) => {
                return Err(self.type_error(context, "booleans or numbers"));
            }
        })
    }

    fn text(&self, context: impl FnOnce() -> String) -> Result<Sv<Arc<str>>, EvalError> {
        match &self.value {
            Value::Text(s) => Ok(Sv::S(s.as_str().into())),
            Value::Texts(v) => Ok(Sv::V(v.clone())),
            _ => Err(self.type_error(context, "text")),
        }
    }
}

/// Checks that all vector operands have the same length; returns it (`None` if all scalar).
pub(crate) fn common_len(ops: &[&Operand]) -> Result<Option<usize>, EvalError> {
    let mut first: Option<(usize, Span)> = None;
    for op in ops {
        let Some(len) = op.value.len() else { continue };
        match first {
            None => first = Some((len, op.span)),
            Some((left_len, left)) if left_len != len => {
                return Err(EvalError::new(
                    EvalErrorKind::LengthMismatch {
                        left_len,
                        right_len: len,
                        left,
                    },
                    op.span,
                ));
            }
            Some(_) => {}
        }
    }
    Ok(first.map(|(len, _)| len))
}

pub(crate) struct Evaluator<'a> {
    pub(crate) ctx: &'a dyn Context,
}

impl Evaluator<'_> {
    fn operand(&self, expr: &Expr) -> Result<Operand, EvalError> {
        Ok(Operand {
            value: self.eval(expr)?,
            span: expr.span,
        })
    }

    pub(crate) fn eval(&self, expr: &Expr) -> Result<Value, EvalError> {
        match &expr.kind {
            ExprKind::Number(x) => Ok(Value::Number(*x)),
            ExprKind::String(s) => Ok(Value::Text(s.clone())),
            ExprKind::Constant(c) => Ok(Value::Number(c.value())),
            ExprKind::RowIndex => Ok(Value::Numbers(
                (1..=self.ctx.row_count()).map(|k| k as f64).collect(),
            )),
            ExprKind::Ident(name) => self.ident(name, expr.span),
            ExprKind::ColumnRef(r) => self
                .ctx
                .column(r)
                .map_err(|m| EvalError::new(EvalErrorKind::Column(m), expr.span)),
            ExprKind::Unary { op, operand } => unary(*op, &self.operand(operand)?),
            ExprKind::Binary { .. } => self.binary_chain(expr),
            ExprKind::Call {
                name,
                name_span,
                args,
            } => self.call(name, *name_span, args, expr.span),
        }
    }

    /// A binary node. The left spine (`A + B + C + …`) is evaluated in a loop, so the
    /// recursion depth does not grow with the length of a chain.
    fn binary_chain(&self, expr: &Expr) -> Result<Value, EvalError> {
        let (spine, bottom) = expr.left_spine();
        let mut acc = self.operand(bottom)?;
        for node in spine.iter().rev() {
            let ExprKind::Binary { op, rhs, .. } = &node.kind else {
                unreachable!("the spine holds binary nodes")
            };
            let b = self.operand(rhs)?;
            common_len(&[&acc, &b])?;
            acc = Operand {
                value: binary(*op, &acc, &b)?,
                span: node.span,
            };
        }
        Ok(acc.value)
    }

    fn ident(&self, name: &str, span: Span) -> Result<Value, EvalError> {
        if let Some(v) = self.ctx.variable(name) {
            return Ok(v);
        }
        let r = ColumnRef {
            book: None,
            sheet: None,
            column: ColumnName::Short(name.to_string()),
        };
        let column = self.ctx.column(&r);
        if column.is_err() && name.eq_ignore_ascii_case("nan") {
            return Ok(Value::Number(f64::NAN));
        }
        column.map_err(|message| {
            let suggestion = if builtin(name).is_some() {
                Some(format!("{name}(…)"))
            } else {
                let names = self.ctx.identifier_names();
                suggest(
                    name,
                    names
                        .iter()
                        .map(String::as_str)
                        .chain(["i", "pi", "e"].iter().copied()),
                )
            };
            EvalError::new(
                EvalErrorKind::UnknownIdentifier {
                    name: name.to_string(),
                    message,
                    suggestion,
                },
                span,
            )
        })
    }

    fn call(
        &self,
        name: &str,
        name_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Value, EvalError> {
        let b = lookup_builtin(name, name_span, args.len(), span)?;
        if b.name == "if" {
            return self.if_(args);
        }
        let ops = args
            .iter()
            .map(|a| self.operand(a))
            .collect::<Result<Vec<_>, _>>()?;
        self.apply(b, &ops)
    }

    /// `if(cond, a, b)`. A scalar condition evaluates only the chosen branch.
    fn if_(&self, args: &[Expr]) -> Result<Value, EvalError> {
        let context = || "function 'if'".to_string();
        let cond = self.operand(&args[0])?;
        let c = cond.boolean(context)?;
        let c = match c {
            Sv::S(c) => return self.eval(&args[if c { 1 } else { 2 }]),
            Sv::V(c) => c,
        };
        let a = self.operand(&args[1])?;
        let b = self.operand(&args[2])?;
        common_len(&[&cond, &a, &b])?;
        if_select(&c, &a, &b)
    }

    pub(crate) fn apply(&self, b: &Builtin, ops: &[Operand]) -> Result<Value, EvalError> {
        let context = || format!("function '{}'", b.name);
        let x = || ops[0].num(context);
        let math =
            |f: fn(f64) -> f64| -> Result<Value, EvalError> { Ok(map(&x()?, |&v| f(v)).into()) };
        let math2 = |f: fn(f64, f64) -> f64| -> Result<Value, EvalError> {
            let (p, q) = (ops[0].num(context)?, ops[1].num(context)?);
            common_len(&[&ops[0], &ops[1]])?;
            Ok(zip(&p, &q, |&a, &b| f(a, b)).into())
        };
        let stat = |f: fn(&[f64]) -> f64| -> Result<Value, EvalError> {
            Ok(Value::Number(match x()? {
                Sv::S(v) => f(&[v]),
                Sv::V(v) => f(&v),
            }))
        };
        let rows = || x().map(|v| v.into_vec(self.ctx.row_count()));
        match b.name {
            "abs" => math(f64::abs),
            "sqrt" => math(f64::sqrt),
            "exp" => math(f64::exp),
            "ln" => math(f64::ln),
            "log10" => math(f64::log10),
            "log2" => math(f64::log2),
            "sin" => math(f64::sin),
            "cos" => math(f64::cos),
            "tan" => math(f64::tan),
            "asin" => math(f64::asin),
            "acos" => math(f64::acos),
            "atan" => math(f64::atan),
            // `+ 0.0` turns -0 into +0, so `atan2(-0, -1)` is pi as documented, not -pi.
            "atan2" => math2(|y, x| (y + 0.0).atan2(x)),
            "sinh" => math(f64::sinh),
            "cosh" => math(f64::cosh),
            "tanh" => math(f64::tanh),
            "floor" => math(f64::floor),
            "ceil" => math(f64::ceil),
            "round" if ops.len() == 1 => math(f64::round),
            "round" => math2(round_to),
            "sign" => math(sign),
            "min" => math2(|a, b| {
                if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else {
                    a.min(b)
                }
            }),
            "max" => math2(|a, b| {
                if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else {
                    a.max(b)
                }
            }),
            "isnan" => Ok(map(&x()?, |v| v.is_nan()).into()),
            "sum" => stat(sum),
            "mean" => stat(mean),
            "std" => stat(|v| var(v).sqrt()),
            "var" => stat(var),
            "min_of" => stat(|v| extreme(v, f64::min)),
            "max_of" => stat(|v| extreme(v, f64::max)),
            "count" => stat(|v| v.iter().filter(|x| !x.is_nan()).count() as f64),
            "diff" => Ok(Value::Numbers(diff(&rows()?))),
            "cumsum" => Ok(Value::Numbers(cumsum(&rows()?))),
            "shift" => {
                let n = shift_amount(&ops[1])?;
                Ok(Value::Numbers(shift(&rows()?, n)))
            }
            other => unreachable!("built-in '{other}' has no implementation"),
        }
    }
}

/// Resolves a function call to its built-in and checks the argument count.
pub(crate) fn lookup_builtin(
    name: &str,
    name_span: Span,
    arg_count: usize,
    span: Span,
) -> Result<&'static Builtin, EvalError> {
    let Some(b) = builtin(name) else {
        return Err(EvalError::new(
            EvalErrorKind::UnknownFunction {
                name: name.to_string(),
                suggestion: suggest(name, builtin_names().iter().copied()),
            },
            name_span,
        ));
    };
    if arg_count < b.min_args || arg_count > b.max_args {
        return Err(EvalError::new(
            EvalErrorKind::Arity {
                name: b.name,
                expected: b.arity_text(),
                found: arg_count,
            },
            span,
        ));
    }
    Ok(b)
}

/// Unary minus or logical not.
pub(crate) fn unary(op: UnaryOp, a: &Operand) -> Result<Value, EvalError> {
    let context = || format!("'{}'", op.symbol());
    Ok(match op {
        UnaryOp::Neg => map(&a.num(context)?, |x| -x).into(),
        UnaryOp::Not => map(&a.boolean(context)?, |b| !b).into(),
    })
}

/// The value of `if(cond, a, b)` for a vector condition; lengths must already be checked.
pub(crate) fn if_select(c: &[bool], a: &Operand, b: &Operand) -> Result<Value, EvalError> {
    let context = || "function 'if'".to_string();
    Ok(if is_text(&a.value) || is_text(&b.value) {
        let (x, y) = (a.text(context)?, b.text(context)?);
        Value::Texts(select(c, &x, &y))
    } else if is_boolean(&a.value) && is_boolean(&b.value) {
        let (x, y) = (a.boolean(context)?, b.boolean(context)?);
        Value::Bools(select(c, &x, &y))
    } else {
        let (x, y) = (a.num(context)?, b.num(context)?);
        Value::Numbers(select(c, &x, &y))
    })
}

/// Elementwise `cond ? a : b`; `cond` is a vector, `a`/`b` broadcast.
pub(crate) fn select<T: Clone>(cond: &[bool], a: &Sv<T>, b: &Sv<T>) -> Arc<[T]> {
    cond.iter()
        .enumerate()
        .map(|(k, &c)| if c { a.get(k) } else { b.get(k) })
        .collect()
}

pub(crate) fn binary(op: BinaryOp, a: &Operand, b: &Operand) -> Result<Value, EvalError> {
    use BinaryOp::*;
    let context = || format!("'{}'", op.symbol());
    let nums =
        || -> Result<(Sv<f64>, Sv<f64>), EvalError> { Ok((a.num(context)?, b.num(context)?)) };
    // Text compares as text; mixing text with anything else is a type error.
    type TextPair = (Sv<Arc<str>>, Sv<Arc<str>>);
    let texts = || -> Result<Option<TextPair>, EvalError> {
        match (is_text(&a.value), is_text(&b.value)) {
            (false, false) => Ok(None),
            _ => Ok(Some((a.text(context)?, b.text(context)?))),
        }
    };
    Ok(match op {
        Add | Sub | Mul | Div | Pow => {
            let (x, y) = nums()?;
            match op {
                Add => zip(&x, &y, |p, q| p + q),
                Sub => zip(&x, &y, |p, q| p - q),
                Mul => zip(&x, &y, |p, q| p * q),
                Div => zip(&x, &y, |p, q| p / q),
                _ => zip(&x, &y, |p, q| p.powf(*q)),
            }
            .into()
        }
        Lt | Le | Gt | Ge => {
            if let Some((x, y)) = texts()? {
                match op {
                    Lt => zip(&x, &y, |p, q| p < q),
                    Le => zip(&x, &y, |p, q| p <= q),
                    Gt => zip(&x, &y, |p, q| p > q),
                    _ => zip(&x, &y, |p, q| p >= q),
                }
                .into()
            } else {
                // IEEE comparisons are already false for NaN.
                let (x, y) = nums()?;
                match op {
                    Lt => zip(&x, &y, |p, q| p < q),
                    Le => zip(&x, &y, |p, q| p <= q),
                    Gt => zip(&x, &y, |p, q| p > q),
                    _ => zip(&x, &y, |p, q| p >= q),
                }
                .into()
            }
        }
        Eq | Ne => {
            let ne = op == Ne;
            if let Some((x, y)) = texts()? {
                zip(&x, &y, |p, q| (p == q) != ne).into()
            } else if is_boolean(&a.value) && is_boolean(&b.value) {
                let (x, y) = (a.boolean(context)?, b.boolean(context)?);
                zip(&x, &y, |p, q| (p == q) != ne).into()
            } else {
                // Any comparison involving NaN is false, `!=` included.
                let (x, y) = nums()?;
                zip(&x, &y, |p, q| {
                    !p.is_nan() && !q.is_nan() && ((p == q) != ne)
                })
                .into()
            }
        }
        And | Or => {
            let (x, y) = (a.boolean(context)?, b.boolean(context)?);
            if op == And {
                zip(&x, &y, |p, q| *p && *q).into()
            } else {
                zip(&x, &y, |p, q| *p || *q).into()
            }
        }
    })
}

pub(crate) fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x // ±0 and NaN
    }
}

/// Rounds half away from zero to `digits` decimal places (rounded to an integer). Halves are
/// judged by the number as written in decimal: `round(1.005, 2)` is `1.01`, although the
/// binary value of `1.005` is slightly below.
fn round_to(x: f64, digits: f64) -> f64 {
    if digits.is_nan() || !x.is_finite() {
        return x + digits; // NaN or ±inf
    }
    let d = digits.round().clamp(-400.0, 400.0) as i32;
    // Near a half, `x * 10^d` may land on the wrong side; decide on the decimal digits.
    let y = x * 10f64.powi(d);
    if y.is_finite() && ((y - y.trunc()).abs() - 0.5).abs() <= y.abs() * 1e-15 {
        return round_decimal(x, d);
    }
    if d >= 0 {
        let p = 10f64.powi(d);
        let r = (x * p).round() / p;
        // Beyond f64 precision rounding is a no-op (and `x * p` may overflow).
        if r.is_finite() { r } else { x }
    } else {
        // Dividing by an exact power of ten avoids the inexact 10^-k.
        let p = 10f64.powi(-d);
        if p.is_finite() {
            (x / p).round() * p
        } else {
            0.0 * x
        }
    }
}

/// Rounds finite `x` half away from zero to `d` decimal places, using the shortest decimal
/// representation of `x` (the digits that print and parse back to `x`).
fn round_decimal(x: f64, d: i32) -> f64 {
    let s = format!("{:e}", x.abs());
    let (mantissa, exp) = s.split_once('e').expect("`{:e}` has an exponent");
    let exp: i32 = exp.parse().expect("`{:e}` exponent is an integer");
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    // Number of digits before the rounding position.
    let keep = exp + 1 + d;
    if keep >= digits.len() as i32 {
        return x;
    }
    let mut kept: u64 = 0;
    for &c in &digits[..keep.max(0) as usize] {
        kept = kept * 10 + u64::from(c - b'0');
    }
    if keep >= 0 && digits[keep as usize] >= b'5' {
        kept += 1;
    }
    let r: f64 = format!("{kept}e{}", -d).parse().unwrap_or(0.0);
    r.copysign(x)
}

/// Neumaier-compensated sum of the non-NaN values.
fn sum(v: &[f64]) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for &x in v.iter().filter(|x| !x.is_nan()) {
        let t = s + x;
        c += if s.abs() >= x.abs() {
            (s - t) + x
        } else {
            (x - t) + s
        };
        s = t;
    }
    // With an infinite term the compensation is `inf - inf = NaN`; the plain sum is right.
    if s.is_finite() { s + c } else { s }
}

pub(crate) fn mean(v: &[f64]) -> f64 {
    let n = v.iter().filter(|x| !x.is_nan()).count();
    if n == 0 { f64::NAN } else { sum(v) / n as f64 }
}

/// Sample variance (two-pass), NaN for fewer than two values.
fn var(v: &[f64]) -> f64 {
    let n = v.iter().filter(|x| !x.is_nan()).count();
    if n < 2 {
        return f64::NAN;
    }
    let m = mean(v);
    let ss: f64 = v
        .iter()
        .filter(|x| !x.is_nan())
        .map(|x| (x - m) * (x - m))
        .sum();
    ss / (n - 1) as f64
}

/// Minimum or maximum of the non-NaN values, NaN if there are none.
fn extreme(v: &[f64], pick: fn(f64, f64) -> f64) -> f64 {
    v.iter()
        .copied()
        .filter(|x| !x.is_nan())
        .reduce(pick)
        .unwrap_or(f64::NAN)
}

pub(crate) fn diff(v: &[f64]) -> Arc<[f64]> {
    (0..v.len())
        .map(|k| if k == 0 { f64::NAN } else { v[k] - v[k - 1] })
        .collect()
}

fn cumsum(v: &[f64]) -> Arc<[f64]> {
    let mut acc = 0.0;
    v.iter()
        .map(|&x| {
            if x.is_nan() {
                x
            } else {
                acc += x;
                acc
            }
        })
        .collect()
}

pub(crate) fn shift_amount(op: &Operand) -> Result<i64, EvalError> {
    let invalid = || {
        EvalError::new(
            EvalErrorKind::InvalidArgument(
                "the shift amount of 'shift' must be a single whole number".into(),
            ),
            op.span,
        )
    };
    match op.num(|| "function 'shift'".into())? {
        Sv::S(n) if n.is_finite() && n.fract() == 0.0 => Ok(n.clamp(-1e18, 1e18) as i64),
        _ => Err(invalid()),
    }
}

/// `out[k] = v[k - n]`, NaN where out of range.
pub(crate) fn shift(v: &[f64], n: i64) -> Arc<[f64]> {
    (0..v.len())
        .map(|k| {
            let src = k as i64 - n;
            usize::try_from(src)
                .ok()
                .and_then(|s| v.get(s).copied())
                .unwrap_or(f64::NAN)
        })
        .collect()
}
