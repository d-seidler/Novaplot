//! Forward-mode automatic differentiation: an expression's value together with its exact
//! partial derivatives with respect to named parameters, e.g. the Jacobian of a fit function.

use std::f64::consts::{LN_2, LN_10};
use std::sync::Arc;

use crate::ast::{BinaryOp, Expr, ExprKind, UnaryOp};
use crate::builtins::Builtin;
use crate::eval::{
    Evaluator, Operand, Sv, binary, common_len, diff, if_select, is_text, lookup_builtin, map,
    mean, select, shift, shift_amount, sign, unary,
};
use crate::eval_error::{EvalError, EvalErrorKind};
use crate::span::Span;
use crate::value::{Context, Value};

/// The value of an expression and its partial derivatives, see [`eval_gradient`].
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// The value, equal to [`eval`](crate::eval) as numbers (booleans become `1`/`0`); a
    /// scalar result is broadcast to [`Context::row_count`].
    pub value: Arc<[f64]>,
    /// One partial derivative per `wrt` name, in the same order, each as long as `value`.
    pub partials: Vec<Arc<[f64]>>,
}

/// Evaluates `expr` like [`eval`](crate::eval) and, in the same pass, its partial derivatives
/// with respect to the variables named in `wrt` (forward-mode AD over whole columns, all
/// parameters at once).
///
/// Each `wrt` name must be a numeric variable of `ctx` ([`Context::variable`]); otherwise the
/// result is [`EvalErrorKind::UnknownParameter`]. A parameter that does not occur in `expr`
/// gets an all-zero partial. Text anywhere in the evaluated expression is a
/// [`EvalErrorKind::TypeMismatch`].
///
/// # Derivative rules
///
/// - Arithmetic, unary minus, `^` with variable base and exponent
///   (`d(a^b) = b·a^(b-1)·da + a^b·ln(a)·db`; the `da` term is `0` for `b = 0` and the `db`
///   term is `0` where `a^b = 0`), and all elementary functions use their exact derivatives.
/// - `abs` uses the subgradient `0` at `0` (its derivative is `sign(x)`).
/// - `min`/`max` and `if` take the derivative of the selected branch; on a tie `min` and
///   `max` select their first argument. If either argument of `min`/`max` is `NaN` the
///   derivative is `NaN`.
/// - Piecewise-constant functions (`floor`, `ceil`, `round`, `sign`, `isnan`, `count`),
///   comparisons and logical operators have zero derivative.
/// - Reductions are differentiated exactly over the non-`NaN` values: `sum`, `mean`, `var`,
///   `std`, and `min_of`/`max_of` (the derivative of the first extreme element). Row
///   operations `diff`, `cumsum` and `shift` are linear and are applied to the partials
///   (`shift` amount is a constant).
/// - A partial that is identically zero stays exactly zero: zero tangents are not multiplied
///   by infinite or `NaN` local derivatives (so `x*0`-style seeds never become `NaN`).
pub fn eval_gradient(expr: &Expr, ctx: &dyn Context, wrt: &[&str]) -> Result<Gradient, EvalError> {
    for &name in wrt {
        if !matches!(
            ctx.variable(name),
            Some(Value::Number(_) | Value::Numbers(_))
        ) {
            return Err(EvalError::new(
                EvalErrorKind::UnknownParameter {
                    name: name.to_string(),
                },
                expr.span,
            ));
        }
    }
    let r = Grad {
        ev: Evaluator { ctx },
        wrt,
    }
    .eval(expr)?;
    let n = r.value.len().unwrap_or_else(|| ctx.row_count());
    let value = r.num().into_vec(n);
    let partials =
        r.d.into_iter()
            .map(|g| g.unwrap_or(Sv::S(0.0)).into_vec(n))
            .collect();
    Ok(Gradient { value, partials })
}

/// A partial derivative; `None` is identically zero.
type Partial = Option<Sv<f64>>;

/// A value with one partial derivative per parameter.
struct Dual {
    value: Value,
    span: Span,
    d: Vec<Partial>,
}

impl Dual {
    fn operand(&self) -> Operand {
        Operand {
            value: self.value.clone(),
            span: self.span,
        }
    }

    fn num(&self) -> Sv<f64> {
        numbers(&self.value)
    }
}

/// Numeric view of a value; text never enters a [`Dual`].
fn numbers(v: &Value) -> Sv<f64> {
    let b = |b: bool| f64::from(u8::from(b));
    match v {
        Value::Number(x) => Sv::S(*x),
        Value::Bool(x) => Sv::S(b(*x)),
        Value::Numbers(v) => Sv::V(v.clone()),
        Value::Bools(v) => Sv::V(v.iter().map(|&x| b(x)).collect()),
        Value::Text(_) | Value::Texts(_) => unreachable!("text is rejected at the leaves"),
    }
}

/// Applies `f` elementwise over scalars and vectors of equal length.
fn ew<const N: usize>(args: [&Sv<f64>; N], f: impl Fn([f64; N]) -> f64) -> Sv<f64> {
    let len = args.iter().find_map(|a| match a {
        Sv::V(v) => Some(v.len()),
        Sv::S(_) => None,
    });
    match len {
        None => Sv::S(f(args.map(|a| a.get(0)))),
        Some(n) => Sv::V((0..n).map(|k| f(args.map(|a| a.get(k)))).collect()),
    }
}

/// Local derivative times tangent, where a zero tangent stays zero.
fn scale(df: f64, g: f64) -> f64 {
    if g == 0.0 { 0.0 } else { df * g }
}

/// Chain rule for `z = f(x)` with `df(x, z) = f'(x)`.
fn chain1(a: &Dual, z: &Sv<f64>, df: impl Fn(f64, f64) -> f64) -> Vec<Partial> {
    let x = a.num();
    a.d.iter()
        .map(|g| {
            g.as_ref()
                .map(|g| ew([&x, z, g], |[x, z, g]| scale(df(x, z), g)))
        })
        .collect()
}

/// Chain rule for `z = f(x, y)` with `df(x, y, z) = (∂f/∂x, ∂f/∂y)`.
fn chain2(
    a: &Dual,
    b: &Dual,
    z: &Sv<f64>,
    df: impl Fn(f64, f64, f64) -> (f64, f64),
) -> Vec<Partial> {
    let (x, y) = (a.num(), b.num());
    let zero = Sv::S(0.0);
    a.d.iter()
        .zip(&b.d)
        .map(|(ga, gb)| {
            if ga.is_none() && gb.is_none() {
                return None;
            }
            let (ga, gb) = (ga.as_ref().unwrap_or(&zero), gb.as_ref().unwrap_or(&zero));
            Some(ew([&x, &y, z, ga, gb], |[x, y, z, ga, gb]| {
                let (p, q) = df(x, y, z);
                scale(p, ga) + scale(q, gb)
            }))
        })
        .collect()
}

/// Partials of a reduction to a scalar. `f` gets the non-NaN values and their tangents.
fn reduce(a: &Dual, f: impl Fn(&[f64], &[f64]) -> f64) -> Vec<Partial> {
    let x = a.num();
    let n = match &x {
        Sv::S(_) => 1,
        Sv::V(v) => v.len(),
    };
    let x = x.into_vec(n);
    a.d.iter()
        .map(|g| {
            let g = g.clone()?.into_vec(n);
            let (xs, gs): (Vec<f64>, Vec<f64>) =
                x.iter().zip(g.iter()).filter(|(x, _)| !x.is_nan()).unzip();
            Some(Sv::S(f(&xs, &gs)))
        })
        .collect()
}

/// `d(a^b)`, see [`eval_gradient`].
fn pow_partials(a: f64, b: f64, z: f64) -> (f64, f64) {
    let da = if b == 0.0 { 0.0 } else { b * a.powf(b - 1.0) };
    let db = if z == 0.0 { 0.0 } else { z * a.ln() };
    (da, db)
}

/// Derivative of the selected argument of `min`/`max`; `first` says whether it is `x`.
fn pick(x: f64, y: f64, first: bool) -> (f64, f64) {
    if x.is_nan() || y.is_nan() {
        (f64::NAN, f64::NAN)
    } else if first {
        (1.0, 0.0)
    } else {
        (0.0, 1.0)
    }
}

struct Grad<'a> {
    ev: Evaluator<'a>,
    wrt: &'a [&'a str],
}

impl Grad<'_> {
    fn zeros(&self) -> Vec<Partial> {
        vec![None; self.wrt.len()]
    }

    /// A value with zero derivative; text is rejected.
    fn constant(&self, value: Value, span: Span) -> Result<Dual, EvalError> {
        if is_text(&value) {
            return Err(EvalError::new(
                EvalErrorKind::TypeMismatch {
                    context: "a differentiated expression".into(),
                    expected: "numbers",
                    found: value.type_name(),
                },
                span,
            ));
        }
        Ok(Dual {
            value,
            span,
            d: self.zeros(),
        })
    }

    fn eval(&self, expr: &Expr) -> Result<Dual, EvalError> {
        let span = expr.span;
        match &expr.kind {
            ExprKind::Ident(name) => {
                // Parameters are variables, and variables shadow columns, so a `wrt` name
                // always refers to the parameter here.
                let mut x = self.constant(self.ev.eval(expr)?, span)?;
                for (d, w) in x.d.iter_mut().zip(self.wrt) {
                    if w == name {
                        *d = Some(Sv::S(1.0));
                    }
                }
                Ok(x)
            }
            ExprKind::Unary { op, operand } => self.unary(*op, self.eval(operand)?, span),
            ExprKind::Binary { .. } => self.binary_chain(expr),
            ExprKind::Call {
                name,
                name_span,
                args,
            } => self.call(name, *name_span, args, span),
            _ => self.constant(self.ev.eval(expr)?, span),
        }
    }

    // `unary` and `binary` are separate functions so that the frame of the recursive `eval`
    // stays small.

    fn unary(&self, op: UnaryOp, a: Dual, span: Span) -> Result<Dual, EvalError> {
        let value = unary(op, &a.operand())?;
        let d = match op {
            UnaryOp::Neg => {
                a.d.iter()
                    .map(|g| g.as_ref().map(|g| map(g, |x| -x)))
                    .collect()
            }
            UnaryOp::Not => self.zeros(),
        };
        Ok(Dual { value, span, d })
    }

    /// A binary node; the left spine (`A + B + C + …`) is followed in a loop.
    fn binary_chain(&self, expr: &Expr) -> Result<Dual, EvalError> {
        let (spine, bottom) = expr.left_spine();
        let mut acc = self.eval(bottom)?;
        for node in spine.iter().rev() {
            let ExprKind::Binary { op, rhs, .. } = &node.kind else {
                unreachable!("the spine holds binary nodes")
            };
            let b = self.eval(rhs)?;
            acc = self.binary(*op, &acc, &b, node.span)?;
        }
        Ok(acc)
    }

    fn binary(&self, op: BinaryOp, a: &Dual, b: &Dual, span: Span) -> Result<Dual, EvalError> {
        let (ao, bo) = (a.operand(), b.operand());
        common_len(&[&ao, &bo])?;
        let value = binary(op, &ao, &bo)?;
        let z = numbers(&value);
        let d = match op {
            BinaryOp::Add => chain2(a, b, &z, |_, _, _| (1.0, 1.0)),
            BinaryOp::Sub => chain2(a, b, &z, |_, _, _| (1.0, -1.0)),
            BinaryOp::Mul => chain2(a, b, &z, |x, y, _| (y, x)),
            BinaryOp::Div => chain2(a, b, &z, |_, y, z| (1.0 / y, -z / y)),
            BinaryOp::Pow => chain2(a, b, &z, pow_partials),
            _ => self.zeros(),
        };
        Ok(Dual { value, span, d })
    }

    fn call(
        &self,
        name: &str,
        name_span: Span,
        args: &[Expr],
        span: Span,
    ) -> Result<Dual, EvalError> {
        let b = lookup_builtin(name, name_span, args.len(), span)?;
        if b.name == "if" {
            return self.if_(args, span);
        }
        let ds = args
            .iter()
            .map(|a| self.eval(a))
            .collect::<Result<Vec<_>, _>>()?;
        // A function of its own keeps this (recursive) frame small.
        self.apply(b, &ds, span)
    }

    /// Value and partials of built-in `b` applied to the evaluated arguments `ds`.
    fn apply(&self, b: &Builtin, ds: &[Dual], span: Span) -> Result<Dual, EvalError> {
        let ops: Vec<Operand> = ds.iter().map(Dual::operand).collect();
        let value = self.ev.apply(b, &ops)?;
        let z = numbers(&value);
        let a = &ds[0];
        let d = match b.name {
            "abs" => chain1(a, &z, |x, _| sign(x)),
            "sqrt" => chain1(a, &z, |_, z| 0.5 / z),
            "exp" => chain1(a, &z, |_, z| z),
            "ln" => chain1(a, &z, |x, _| 1.0 / x),
            "log10" => chain1(a, &z, |x, _| 1.0 / (x * LN_10)),
            "log2" => chain1(a, &z, |x, _| 1.0 / (x * LN_2)),
            "sin" => chain1(a, &z, |x, _| x.cos()),
            "cos" => chain1(a, &z, |x, _| -x.sin()),
            "tan" => chain1(a, &z, |_, z| 1.0 + z * z),
            "asin" => chain1(a, &z, |x, _| 1.0 / (1.0 - x * x).sqrt()),
            "acos" => chain1(a, &z, |x, _| -1.0 / (1.0 - x * x).sqrt()),
            "atan" => chain1(a, &z, |x, _| 1.0 / (1.0 + x * x)),
            "atan2" => chain2(a, &ds[1], &z, |y, x, _| {
                let r = x * x + y * y;
                (x / r, -y / r)
            }),
            "sinh" => chain1(a, &z, |x, _| x.cosh()),
            "cosh" => chain1(a, &z, |x, _| x.sinh()),
            "tanh" => chain1(a, &z, |_, z| 1.0 - z * z),
            "min" => chain2(a, &ds[1], &z, |x, y, _| pick(x, y, x <= y)),
            "max" => chain2(a, &ds[1], &z, |x, y, _| pick(x, y, x >= y)),
            "floor" | "ceil" | "round" | "sign" | "isnan" | "count" => self.zeros(),
            "sum" => reduce(a, |_, g| g.iter().sum()),
            "mean" => reduce(a, |_, g| g.iter().sum::<f64>() / g.len() as f64),
            "var" => reduce(a, var_partial),
            "std" => {
                let s = z.get(0);
                reduce(a, |x, g| var_partial(x, g) / (2.0 * s))
            }
            "min_of" | "max_of" => {
                let m = z.get(0);
                reduce(a, |x, g| {
                    x.iter().position(|&x| x == m).map_or(f64::NAN, |k| g[k])
                })
            }
            "diff" | "cumsum" | "shift" => {
                let x = a.num();
                let n = match &x {
                    Sv::S(_) => self.ev.ctx.row_count(),
                    Sv::V(v) => v.len(),
                };
                let x = x.into_vec(n);
                let k = if b.name == "shift" {
                    shift_amount(&ops[1])?
                } else {
                    0
                };
                a.d.iter()
                    .map(|g| {
                        let g = g.clone()?.into_vec(n);
                        Some(Sv::V(match b.name {
                            "diff" => diff(&g),
                            "cumsum" => cumsum_partial(&x, &g),
                            _ => shift(&g, k),
                        }))
                    })
                    .collect()
            }
            // A safety net for built-ins added without a derivative rule.
            _ => {
                return Err(EvalError::new(
                    EvalErrorKind::NotDifferentiable { name: b.name },
                    span,
                ));
            }
        };
        Ok(Dual { value, span, d })
    }

    /// `if(cond, a, b)`: the derivative of the selected branch.
    fn if_(&self, args: &[Expr], span: Span) -> Result<Dual, EvalError> {
        let cond = self.eval(&args[0])?;
        let co = cond.operand();
        let c = match co.boolean(|| "function 'if'".to_string())? {
            Sv::S(c) => {
                let mut r = self.eval(&args[if c { 1 } else { 2 }])?;
                r.span = span;
                return Ok(r);
            }
            Sv::V(c) => c,
        };
        let (a, b) = (self.eval(&args[1])?, self.eval(&args[2])?);
        let (ao, bo) = (a.operand(), b.operand());
        common_len(&[&co, &ao, &bo])?;
        let value = if_select(&c, &ao, &bo)?;
        let zero = Sv::S(0.0);
        let d =
            a.d.iter()
                .zip(&b.d)
                .map(|(ga, gb)| match (ga, gb) {
                    (None, None) => None,
                    _ => Some(Sv::V(select(
                        &c,
                        ga.as_ref().unwrap_or(&zero),
                        gb.as_ref().unwrap_or(&zero),
                    ))),
                })
                .collect();
        Ok(Dual { value, span, d })
    }
}

/// Derivative of the sample variance of the (non-NaN) `x` along `g`.
fn var_partial(x: &[f64], g: &[f64]) -> f64 {
    if x.len() < 2 {
        return f64::NAN;
    }
    let m = mean(x);
    let s: f64 = x.iter().zip(g).map(|(x, g)| (x - m) * g).sum();
    2.0 * s / (x.len() - 1) as f64
}

/// Derivative of `cumsum`: running sum of the tangents of non-NaN values, NaN elsewhere.
fn cumsum_partial(x: &[f64], g: &[f64]) -> Arc<[f64]> {
    let mut acc = 0.0;
    x.iter()
        .zip(g)
        .map(|(x, g)| {
            if x.is_nan() {
                f64::NAN
            } else {
                acc += g;
                acc
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn var_partial_matches_closed_form() {
        // var = ((x1-m)^2 + (x2-m)^2) / 1 with x = [1, 3]; d/dx1 = 2(x1 - m) = -2.
        assert_eq!(var_partial(&[1.0, 3.0], &[1.0, 0.0]), -2.0);
        assert!(var_partial(&[1.0], &[1.0]).is_nan());
    }

    #[test]
    fn zero_tangent_stays_zero() {
        assert_eq!(scale(f64::INFINITY, 0.0), 0.0);
        assert_eq!(scale(2.0, 3.0), 6.0);
    }
}
