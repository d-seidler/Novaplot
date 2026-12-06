//! User-defined fit functions (FIT-05): a model typed as a formula, e.g.
//! `y = A*exp(-x/t1) + y0`, fitted like a library function.
//!
//! The formula is in Novaplot formula syntax (`novaplot-expr`) with the independent variable
//! `x` and the declared parameter names; any other name is an error. Values come from
//! [`novaplot_expr::eval`] and the Jacobian from [`novaplot_expr::eval_gradient`]
//! (forward-mode automatic differentiation), so the derivatives are exact.
//!
//! ```
//! use novaplot_analysis::fit::{FitOptions, UserFunction, UserModel, UserParam, Weights, fit};
//!
//! let f = UserFunction::new(
//!     "decay",
//!     "y = A*exp(-x/t1) + y0",
//!     vec![UserParam::new("A", 1.0), UserParam::new("t1", 1.0), UserParam::new("y0", 0.0)],
//! );
//! let compiled = f.compile().unwrap();
//! let x: Vec<f64> = (0..40).map(|i| i as f64 * 0.25).collect();
//! let y: Vec<f64> = x.iter().map(|x| 3.0 * (-x / 2.0).exp() + 1.0).collect();
//! let r = fit(&UserModel::new(&compiled, &x), &y, &Weights::None, &f.specs(), &FitOptions::default())
//!     .unwrap();
//! assert!((r.params[1] - 2.0).abs() < 1e-8);
//! ```
//!
//! # Rules
//!
//! - The formula must use `x`. An optional leading `y =` is ignored.
//! - Parameter names are identifiers, unique, and not `x`, `y`, `i`, `pi`, `e` or the name of
//!   a built-in function.
//! - Only point-wise built-ins are allowed: reductions (`sum`, `mean`, …) and row operations
//!   (`diff`, `cumsum`, `shift`) would make a point's value depend on the other points.
//!   Column references, the row index `i` and text are not allowed either.

use std::fmt;
use std::sync::Arc;

use novaplot_expr::{ColumnRef, Context, Expr, ExprKind, Value, builtin, is_identifier};

use super::{Model, ParamSpec};

/// Built-ins whose value at one point depends on other points.
const NOT_POINTWISE: [&str; 10] = [
    "sum", "mean", "std", "var", "min_of", "max_of", "count", "diff", "cumsum", "shift",
];

/// Names a parameter cannot have besides the built-in function names.
const RESERVED: [&str; 5] = ["x", "y", "i", "pi", "e"];

/// One parameter of a [`UserFunction`].
#[derive(Clone, Debug, PartialEq)]
pub struct UserParam {
    /// Name as used in the formula.
    pub name: String,
    /// Start value (or the value of a fixed parameter).
    pub initial: f64,
    /// Lower bound.
    pub lower: Option<f64>,
    /// Upper bound.
    pub upper: Option<f64>,
    /// Keep the parameter at `initial`.
    pub fixed: bool,
    /// What the parameter means (optional).
    pub description: String,
}

impl UserParam {
    /// A free, unbounded parameter with start value `initial`.
    pub fn new(name: &str, initial: f64) -> Self {
        Self {
            name: name.into(),
            initial,
            lower: None,
            upper: None,
            fixed: false,
            description: String::new(),
        }
    }

    /// The start value and constraints for [`fit`](super::fit).
    pub fn spec(&self) -> ParamSpec {
        ParamSpec {
            initial: self.initial,
            fixed: self.fixed,
            lower: self.lower,
            upper: self.upper,
        }
    }
}

/// A fit function defined by the user as a formula in `x` and named parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct UserFunction {
    /// Identifier, unique within a project (e.g. `"decay"`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// The model, e.g. `y = A*exp(-x/t1) + y0` (the `y =` is optional).
    pub formula: String,
    /// Parameters in order.
    pub params: Vec<UserParam>,
    /// Free-text description (optional).
    pub description: String,
}

/// Why a [`UserFunction`] cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFunctionError {
    /// The message for the user, naming the offending identifier or parameter.
    pub message: String,
    /// Byte range in [`UserFunction::formula`] the error refers to, if any.
    pub span: Option<(usize, usize)>,
}

impl UserFunctionError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span: None,
        }
    }

    fn at(message: impl Into<String>, start: usize, end: usize) -> Self {
        Self {
            message: message.into(),
            span: Some((start, end)),
        }
    }
}

impl fmt::Display for UserFunctionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UserFunctionError {}

impl UserFunction {
    /// A function with id and name `id`, the given formula and parameters.
    pub fn new(id: &str, formula: &str, params: Vec<UserParam>) -> Self {
        Self {
            id: id.into(),
            name: id.into(),
            formula: formula.into(),
            params,
            description: String::new(),
        }
    }

    /// Parameter names in order.
    pub fn param_names(&self) -> Vec<&str> {
        self.params.iter().map(|p| p.name.as_str()).collect()
    }

    /// Start values and constraints of all parameters, for [`fit`](super::fit).
    pub fn specs(&self) -> Vec<ParamSpec> {
        self.params.iter().map(UserParam::spec).collect()
    }

    /// The formula without a leading `y =`, and the byte offset of the rest in
    /// [`formula`](Self::formula).
    pub fn expression(&self) -> (&str, usize) {
        let src = self.formula.as_str();
        let lead = src.len() - src.trim_start().len();
        let rest = &src[lead..];
        if let Some(after_y) = rest.strip_prefix('y') {
            let ws = after_y.len() - after_y.trim_start().len();
            let after_ws = &after_y[ws..];
            if after_ws.starts_with('=') && !after_ws.starts_with("==") {
                let body = &after_ws[1..];
                let offset = lead + 1 + ws + 1 + (body.len() - body.trim_start().len());
                return (&src[offset..], offset);
            }
        }
        (src, 0)
    }

    /// All problems of the definition (empty if it can be fitted), in the order: parameters,
    /// formula syntax, names in the formula, trial evaluation.
    pub fn check(&self) -> Vec<UserFunctionError> {
        let mut errors = self.check_params();
        match self.parse() {
            Ok(expr) => {
                let (_, offset) = self.expression();
                let found = self.check_names(&expr, offset);
                let names_ok = found.is_empty();
                errors.extend(found);
                if names_ok && errors.is_empty() {
                    let compiled = CompiledFunction {
                        expr,
                        names: self.params.iter().map(|p| p.name.clone()).collect(),
                    };
                    let p: Vec<f64> = self.params.iter().map(|p| p.initial).collect();
                    if let Err(e) = compiled.try_gradient(&[0.5, 1.0, 2.0], &p) {
                        errors.push(UserFunctionError::new(e));
                    }
                }
            }
            Err(e) => errors.push(e),
        }
        errors
    }

    /// Names in the formula that could be parameters but are not declared (not `x` or `X`,
    /// not a reserved name), in order of first use; empty if the formula does not parse.
    pub fn undeclared_names(&self) -> Vec<String> {
        let Ok(expr) = self.parse() else {
            return Vec::new();
        };
        expr.free_identifiers()
            .into_iter()
            .filter(|n| {
                !RESERVED.contains(n)
                    && !n.eq_ignore_ascii_case("x")
                    && builtin(n).is_none()
                    && !self.params.iter().any(|p| p.name == *n)
            })
            .map(str::to_owned)
            .collect()
    }

    /// Checks the definition and returns the model ready for evaluation, or the first error
    /// of [`check`](Self::check).
    pub fn compile(&self) -> Result<CompiledFunction, UserFunctionError> {
        if let Some(e) = self.check().into_iter().next() {
            return Err(e);
        }
        Ok(CompiledFunction {
            expr: self.parse()?,
            names: self.params.iter().map(|p| p.name.clone()).collect(),
        })
    }

    fn parse(&self) -> Result<Expr, UserFunctionError> {
        let (src, offset) = self.expression();
        if src.trim().is_empty() {
            return Err(UserFunctionError::new("The formula is empty."));
        }
        novaplot_expr::parse(src).map_err(|e| {
            UserFunctionError::at(
                format!("Syntax error in the formula: {}.", e.kind),
                offset + e.span.start,
                offset + e.span.end,
            )
        })
    }

    fn check_params(&self) -> Vec<UserFunctionError> {
        let mut errors = Vec::new();
        if self.id.trim().is_empty() {
            errors.push(UserFunctionError::new("The function needs a name."));
        }
        for (k, p) in self.params.iter().enumerate() {
            let n = &p.name;
            if !is_identifier(n) {
                errors.push(UserFunctionError::new(format!(
                    "'{n}' is not a valid parameter name (use letters, digits and _, starting with a letter)."
                )));
            } else if RESERVED.contains(&n.as_str()) {
                errors.push(UserFunctionError::new(format!(
                    "'{n}' cannot be a parameter name: it is reserved (x is the variable; y, i, pi and e have other meanings)."
                )));
            } else if builtin(n).is_some() {
                errors.push(UserFunctionError::new(format!(
                    "'{n}' cannot be a parameter name: it is a built-in function."
                )));
            }
            if self.params[..k].iter().any(|q| &q.name == n) {
                errors.push(UserFunctionError::new(format!(
                    "The parameter '{n}' is declared twice."
                )));
            }
            if !p.initial.is_finite() {
                errors.push(UserFunctionError::new(format!(
                    "The start value of '{n}' is not a finite number."
                )));
            }
            let nan = |b: Option<f64>| b.is_some_and(f64::is_nan);
            if nan(p.lower) || nan(p.upper) {
                errors.push(UserFunctionError::new(format!(
                    "A bound of '{n}' is not a number."
                )));
            } else if let (Some(l), Some(u)) = (p.lower, p.upper)
                && l >= u
            {
                errors.push(UserFunctionError::new(format!(
                    "The lower bound of '{n}' ({l}) must be below its upper bound ({u})."
                )));
            }
        }
        errors
    }

    /// Identifiers, functions and constructs of the formula that are not allowed.
    fn check_names(&self, expr: &Expr, offset: usize) -> Vec<UserFunctionError> {
        let mut errors = Vec::new();
        let mut uses_x = false;
        let mut seen: Vec<String> = Vec::new();
        expr.walk(&mut |e| {
            let (s, t) = (offset + e.span.start, offset + e.span.end);
            let mut push = |key: String, err: UserFunctionError| {
                if !seen.contains(&key) {
                    seen.push(key);
                    errors.push(err);
                }
            };
            match &e.kind {
                ExprKind::Ident(name) if name == "x" => uses_x = true,
                ExprKind::Ident(name) if self.params.iter().any(|p| &p.name == name) => {}
                ExprKind::Ident(name) => {
                    let hint = if name.eq_ignore_ascii_case("x") {
                        " (the variable is lower-case x)"
                    } else {
                        " (declare it as a parameter)"
                    };
                    push(
                        format!("id:{name}"),
                        UserFunctionError::at(format!("Unknown name '{name}'{hint}."), s, t),
                    );
                }
                ExprKind::Call {
                    name, name_span, ..
                } => {
                    let (s, t) = (offset + name_span.start, offset + name_span.end);
                    match builtin(name) {
                        None => push(
                            format!("fn:{name}"),
                            UserFunctionError::at(format!("Unknown function '{name}'."), s, t),
                        ),
                        Some(b) if NOT_POINTWISE.contains(&b.name) => push(
                            format!("fn:{name}"),
                            UserFunctionError::at(
                                format!(
                                    "The function '{}' combines several points and cannot be used in a fit function.",
                                    b.name
                                ),
                                s,
                                t,
                            ),
                        ),
                        Some(_) => {}
                    }
                }
                ExprKind::ColumnRef(_) => push(
                    "col".into(),
                    UserFunctionError::at(
                        "Column references cannot be used in a fit function; use x and parameters.",
                        s,
                        t,
                    ),
                ),
                ExprKind::RowIndex => push(
                    "i".into(),
                    UserFunctionError::at(
                        "The row index i cannot be used in a fit function.",
                        s,
                        t,
                    ),
                ),
                ExprKind::String(_) => push(
                    "text".into(),
                    UserFunctionError::at("Text cannot be used in a fit function.", s, t),
                ),
                _ => {}
            }
        });
        if !uses_x && errors.is_empty() {
            errors.push(UserFunctionError::new(
                "The formula must use the variable x.",
            ));
        }
        errors
    }
}

/// A checked [`UserFunction`]: the parsed formula and its parameter names.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledFunction {
    expr: Expr,
    names: Vec<String>,
}

impl CompiledFunction {
    /// Number of parameters.
    pub fn n_params(&self) -> usize {
        self.names.len()
    }

    /// Model values at the points `x` for parameters `p`; NaN everywhere if the formula
    /// cannot be evaluated (e.g. a wrong number of arguments to a function).
    pub fn values(&self, x: &[f64], p: &[f64]) -> Vec<f64> {
        let x: Arc<[f64]> = x.into();
        self.values_arc(&x, p)
    }

    /// Model value at one point.
    pub fn eval(&self, x: f64, p: &[f64]) -> f64 {
        self.values(&[x], p)[0]
    }

    fn values_arc(&self, x: &Arc<[f64]>, p: &[f64]) -> Vec<f64> {
        let ctx = Ctx {
            x: x.clone(),
            names: &self.names,
            p,
        };
        novaplot_expr::eval(&self.expr, &ctx)
            .ok()
            .and_then(|v| v.to_numbers(x.len()))
            .map_or_else(|| vec![f64::NAN; x.len()], |v| v.to_vec())
    }

    /// Values and partial derivatives (one vector per parameter), or the evaluation error.
    fn try_gradient(&self, x: &[f64], p: &[f64]) -> Result<(Vec<f64>, Vec<Vec<f64>>), String> {
        self.gradient_arc(&x.into(), p)
    }

    fn gradient_arc(&self, x: &Arc<[f64]>, p: &[f64]) -> Result<(Vec<f64>, Vec<Vec<f64>>), String> {
        let ctx = Ctx {
            x: x.clone(),
            names: &self.names,
            p,
        };
        let wrt: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let g = novaplot_expr::eval_gradient(&self.expr, &ctx, &wrt)
            .map_err(|e| format!("The formula cannot be evaluated: {}.", e.kind))?;
        if g.value.len() != x.len() {
            return Err("The formula does not give one value per point.".into());
        }
        Ok((
            g.value.to_vec(),
            g.partials.iter().map(|d| d.to_vec()).collect(),
        ))
    }

    /// Exact Jacobian ∂f(xᵢ)/∂pⱼ at the points `x`, row-major (`x.len()` × n_params); NaN if
    /// the formula cannot be evaluated.
    pub fn jacobian(&self, x: &[f64], p: &[f64]) -> Vec<f64> {
        let x: Arc<[f64]> = x.into();
        let mut jac = vec![0.0; x.len() * self.n_params()];
        self.jacobian_arc(&x, p, &mut jac);
        jac
    }

    fn jacobian_arc(&self, x: &Arc<[f64]>, p: &[f64], jac: &mut [f64]) {
        let np = self.n_params();
        match self.gradient_arc(x, p) {
            Ok((_, partials)) => {
                for (j, d) in partials.iter().enumerate() {
                    for (i, v) in d.iter().enumerate() {
                        jac[i * np + j] = *v;
                    }
                }
            }
            Err(_) => jac.fill(f64::NAN),
        }
    }
}

/// Evaluation context: `x` as a column-valued variable, the parameters as scalars.
struct Ctx<'a> {
    x: Arc<[f64]>,
    names: &'a [String],
    p: &'a [f64],
}

impl Context for Ctx<'_> {
    fn row_count(&self) -> usize {
        self.x.len()
    }

    fn column(&self, _: &ColumnRef) -> Result<Value, String> {
        Err("a fit function cannot refer to columns".into())
    }

    fn variable(&self, name: &str) -> Option<Value> {
        if name == "x" {
            return Some(Value::Numbers(self.x.clone()));
        }
        let j = self.names.iter().position(|n| n == name)?;
        self.p.get(j).map(|&v| Value::Number(v))
    }
}

/// A user function evaluated at fixed x values, for [`fit`](super::fit) and
/// [`bands`](super::bands).
#[derive(Clone, Debug)]
pub struct UserModel<'a> {
    f: &'a CompiledFunction,
    x: Arc<[f64]>,
}

impl<'a> UserModel<'a> {
    /// The model `f` at the points `x`.
    pub fn new(f: &'a CompiledFunction, x: &[f64]) -> Self {
        Self { f, x: x.into() }
    }
}

impl Model for UserModel<'_> {
    fn n_params(&self) -> usize {
        self.f.n_params()
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        out.copy_from_slice(&self.f.values_arc(&self.x, p));
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        self.f.jacobian_arc(&self.x, p, jac);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(formula: &str, names: &[&str]) -> UserFunction {
        UserFunction::new(
            "f",
            formula,
            names.iter().map(|n| UserParam::new(n, 1.0)).collect(),
        )
    }

    #[test]
    fn leading_y_is_stripped_with_offset() {
        let u = f("  y = a*x", &["a"]);
        assert_eq!(u.expression(), ("a*x", 6));
        assert_eq!(f("y == x", &[]).expression(), ("y == x", 0));
        assert_eq!(f("a*x", &["a"]).expression(), ("a*x", 0));
    }

    #[test]
    fn spans_point_into_the_formula() {
        let u = f("y = a*x + q", &["a"]);
        let e = u.check();
        assert_eq!(e.len(), 1, "{e:?}");
        let (s, t) = e[0].span.unwrap();
        assert_eq!(&u.formula[s..t], "q");
    }

    #[test]
    fn undeclared_names_are_parameter_candidates() {
        let u = f("y = A*exp(-x/t1) + y0 + A + sin(pi*x)", &["y0"]);
        assert_eq!(u.undeclared_names(), ["A", "t1"]);
        assert!(f("A*(", &[]).undeclared_names().is_empty());
    }
}
